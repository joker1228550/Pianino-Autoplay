using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class SongMetadataRequest
    {
        internal string Source { get; set; }
        // This field is only a legacy local-cache key. It is never opened or fetched.
        internal string LegacySource { get; set; }
        internal string EntryId { get; set; }
        internal string Title { get; set; }
        internal string Artist { get; set; }
        internal string FilePath { get; set; }
        internal string EmbeddedTitle { get; set; }
        internal string CoverUrl { get; set; }
        internal string ContentHash { get; set; }
        internal bool TitleIsFileName { get; set; }
        internal string Identity { get { return SongTitleResolver.Identity(Source, EntryId, FilePath, ContentHash); } }

        internal static SongMetadataRequest ForLibraryEntry(PlaylistEntry entry, string libraryDirectory)
        {
            if (entry == null || string.IsNullOrEmpty(entry.Id) || entry.Id.Length != 32 || !entry.Id.All(Uri.IsHexDigit)
                || entry.FileName != entry.Id + ".autoplay") throw new InvalidDataException("Некорректная запись библиотеки.");
            Uri address;
            bool web = Uri.TryCreate(entry.Source, UriKind.Absolute, out address) && address.Scheme == "https"
                && address.IsDefaultPort && address.UserInfo.Length == 0
                && new[] { "onlinesequencer.net", "www.onlinesequencer.net", "virtualpiano.net", "www.virtualpiano.net" }
                    .Contains(address.Host, StringComparer.OrdinalIgnoreCase);
            // A foreign machine's path is provenance, never a path to open on this machine.
            string file = OriginalMidiArchive.IsValidHash(entry.OriginalMidiSha256)
                ? Path.Combine(OriginalMidiArchive.DirectoryPath, entry.OriginalMidiSha256 + ".mid")
                : Path.Combine(Path.GetFullPath(libraryDirectory), entry.FileName);
            return new SongMetadataRequest { Source = web ? entry.Source : null, LegacySource = entry.Source,
                EntryId = entry.Id, Title = entry.Title, FilePath = web ? null : file,
                ContentHash = web ? null : entry.OriginalMidiSha256, TitleIsFileName = false };
        }
    }

    internal sealed class SongMetadataRecord : SongMetadata
    {
        internal string Identity { get; set; }
        internal string TitleOrigin { get; set; }
        internal bool IsUserTitle { get; set; }
        internal bool IsUserCover { get; set; }
        internal bool CoverHidden { get; set; }
        internal bool HasCover { get { return CoverBytes != null && CoverBytes.Length > 0 && !CoverHidden; } }
        internal long Revision { get; set; }
        internal string CacheWarning { get; set; }
    }

    internal sealed class StoredSongMetadata
    {
        public int Version { get; set; } = 1;
        public string Identity { get; set; }
        public long Revision { get; set; }
        public string UserTitle { get; set; }
        public string KnownTitle { get; set; }
        public string TitleOrigin { get; set; }
        public string Artist { get; set; }
        public string Album { get; set; }
        public string Year { get; set; }
        public string AutoCoverFile { get; set; }
        public string UserCoverFile { get; set; }
        public bool CoverHidden { get; set; }
        public DateTime UpdatedUtc { get; set; }
        internal bool RecoveredFromBackup;
    }

    /// <summary>Display metadata is keyed by source identity, independently from mutable song titles.</summary>
    internal sealed class SongMetadataStore
    {
        internal const int MaximumCoverBytes = 2 * 1024 * 1024;
        private const int MaximumMetadataBytes = 32768, MaximumAutoCovers = 128;
        private const long MaximumAutoCoverBytes = 64L * 1024 * 1024;
        private readonly object gate = new object();
        private readonly string directory, automaticCoverDirectory;
        private readonly Action beforeWrite;
        internal string CacheWarning { get; private set; }
        internal SongMetadataStore(string directory, Action beforeWrite = null, string automaticCoverDirectory = null)
        {
            this.directory = Path.GetFullPath(directory); this.beforeWrite = beforeWrite;
            this.automaticCoverDirectory = Path.GetFullPath(automaticCoverDirectory ?? Path.Combine(this.directory, "covers"));
        }

        internal SongMetadataRecord Read(SongMetadataRequest request)
        {
            lock (gate) return Project(ReadStoredForRequest(request), request);
        }

        internal SongMetadataRecord Remember(SongMetadataRequest request, SongMetadata source, SongMetadata lookup, bool refresh)
        {
            lock (gate)
            {
                var value = ReadStoredForRequest(request);
                string proposed = SongTitleResolver.Meaningful(source?.Title);
                string origin = "страница композиции";
                if (proposed == null && !request.TitleIsFileName)
                { proposed = SongTitleResolver.Meaningful(request.Title); origin = "каталог"; }
                if (proposed == null)
                { proposed = SongTitleResolver.Meaningful(request.EmbeddedTitle); origin = "MIDI"; }
                if (proposed != null && (refresh || SongTitleResolver.Meaningful(value.KnownTitle) == null))
                { value.KnownTitle = proposed; value.TitleOrigin = origin; }
                value.Artist = Limited(source?.Artist, 512) ?? Limited(lookup?.Artist, 512) ?? value.Artist ?? Limited(request.Artist, 512);
                value.Album = Limited(source?.Album, 512) ?? Limited(lookup?.Album, 512) ?? value.Album;
                value.Year = Limited(source?.Year, 32) ?? Limited(lookup?.Year, 32) ?? value.Year;
                byte[] bytes = source?.CoverBytes ?? lookup?.CoverBytes;
                // A late network response may refresh the automatic cache, but can
                // neither unhide an explicitly removed cover nor replace a user cover.
                if (ValidCover(bytes)) value.AutoCoverFile = TryWriteAutomaticCover(request.Identity, bytes);
                Commit(value);
                PruneAutomaticCovers();
                var projected = Project(value, request);
                if (!projected.CoverHidden && !projected.IsUserCover && !projected.HasCover && ValidCover(bytes))
                    projected.CoverBytes = (byte[])bytes.Clone();
                return projected;
            }
        }

        internal SongMetadataRecord SetUserTitle(SongMetadataRequest request, string title)
        {
            if (string.IsNullOrWhiteSpace(title) || title.Trim().Length > 512)
                throw new ArgumentException("Название должно содержать от 1 до 512 символов.");
            lock (gate)
            {
                var value = ReadStoredForRequest(request); value.UserTitle = title.Trim(); Commit(value); return Project(value, request);
            }
        }

        internal SongMetadataRecord SetUserCover(SongMetadataRequest request, byte[] bytes)
        {
            if (!ValidCover(bytes)) throw new InvalidDataException("Нужна картинка PNG, JPEG, GIF или BMP не более 2 МБ.");
            lock (gate)
            {
                var value = ReadStoredForRequest(request);
                string saved = WriteCover(request.Identity, bytes, true);
                value.UserCoverFile = saved; value.CoverHidden = false;
                try { Commit(value); }
                finally { PruneUserCovers(request.Identity); }
                return Project(value, request);
            }
        }

        internal SongMetadataRecord SetCoverHidden(SongMetadataRequest request, bool hidden)
        {
            lock (gate)
            {
                var value = ReadStoredForRequest(request);
                value.UserCoverFile = null; value.CoverHidden = hidden; Commit(value); PruneUserCovers(request.Identity); return Project(value, request);
            }
        }

        private StoredSongMetadata ReadStoredForRequest(SongMetadataRequest request)
        {
            var current = ReadStored(request.Identity);
            if (current.Revision > 0) return current;
            string legacySource = request.LegacySource ?? request.Source;
            if (string.IsNullOrWhiteSpace(legacySource) && string.IsNullOrWhiteSpace(request.FilePath)) return current;
            string legacy = SongTitleResolver.Identity(legacySource, null, request.FilePath);
            if (legacy == request.Identity) return current;
            var previous = ReadStored(legacy);
            if (previous.Revision == 0) return current;
            // Copy once to the stable content/entry identity. Never remove the old record,
            // and never replace a newer manual edit already stored under the new identity.
            previous.Identity = request.Identity;
            byte[] automatic = ReadCover(previous.AutoCoverFile), manual = ReadCover(previous.UserCoverFile);
            previous.AutoCoverFile = ValidCover(automatic) ? TryWriteAutomaticCover(request.Identity, automatic) : null;
            previous.UserCoverFile = ValidCover(manual) ? WriteCover(request.Identity, manual, true) : null;
            previous.RecoveredFromBackup = false;
            Commit(previous);
            return previous;
        }

        private StoredSongMetadata ReadStored(string identity)
        {
            string path = MetadataPath(identity);
            foreach (string candidate in new[] { path, path + ".bak" })
            {
                string ioCandidate = LongPathFileSystem312.ForIo(candidate);
                if (!File.Exists(ioCandidate)) continue;
                try
                {
                    if (new FileInfo(ioCandidate).Length > MaximumMetadataBytes) continue;
                    var value = Serializer().Deserialize<StoredSongMetadata>(File.ReadAllText(ioCandidate, Encoding.UTF8));
                    if (value != null && value.Version == 1 && value.Identity == identity && value.Revision >= 0
                        && (value.UserTitle ?? "").Length <= 512 && (value.KnownTitle ?? "").Length <= 512
                        && (value.Artist ?? "").Length <= 512 && (value.Album ?? "").Length <= 512
                        && (value.Year ?? "").Length <= 32 && SafeCoverName(value.AutoCoverFile) && SafeCoverName(value.UserCoverFile))
                    { value.RecoveredFromBackup = candidate != path; return value; }
                }
                catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException) { }
            }
            return new StoredSongMetadata { Identity = identity };
        }

        private SongMetadataRecord Project(StoredSongMetadata value, SongMetadataRequest request)
        {
            string title, origin;
            if (!string.IsNullOrWhiteSpace(value.UserTitle)) { title = value.UserTitle; origin = "ваше название"; }
            else if (SongTitleResolver.Meaningful(value.KnownTitle) != null) { title = value.KnownTitle; origin = value.TitleOrigin ?? "сохранённые сведения"; }
            else { title = SongTitleResolver.Resolve(request, out origin); }
            byte[] cover = value.CoverHidden ? null : ReadCover(value.UserCoverFile) ?? ReadCover(value.AutoCoverFile);
            return new SongMetadataRecord { Identity = request.Identity, Revision = value.Revision, Title = title, TitleOrigin = origin,
                Artist = value.Artist ?? request.Artist, Album = value.Album, Year = value.Year, CoverBytes = cover,
                IsUserTitle = !string.IsNullOrEmpty(value.UserTitle), IsUserCover = !string.IsNullOrEmpty(value.UserCoverFile), CoverHidden = value.CoverHidden,
                CacheWarning = CacheWarning };
        }

        private void Commit(StoredSongMetadata value)
        {
            value.Revision++; value.UpdatedUtc = DateTime.UtcNow;
            byte[] bytes = Encoding.UTF8.GetBytes(Serializer().Serialize(value));
            if (bytes.Length > MaximumMetadataBytes) throw new IOException("Сведения о композиции превышают допустимый размер.");
            beforeWrite?.Invoke(); PlaylistWorkspace.AtomicWrite(MetadataPath(value.Identity), bytes, value.RecoveredFromBackup);
            value.RecoveredFromBackup = false;
        }
        private string MetadataPath(string identity) { return Path.Combine(directory, Hash(identity) + ".json"); }
        private string WriteCover(string identity, byte[] bytes, bool user)
        {
            bytes = PrepareCover(bytes);
            string name = (user ? "user-" : "auto-") + Hash(identity) + "-" + HashBytes(bytes).Substring(0, 16) + ".image";
            string path = CoverPath(name);
            if (user) { if (!File.Exists(LongPathFileSystem312.ForIo(path))) PlaylistWorkspace.AtomicWrite(path, bytes); }
            else using (ApplicationCacheStorage311.AcquireLease(automaticCoverDirectory))
            {
                if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Обложка кэша является ссылкой: " + path);
                string ioPath = LongPathFileSystem312.ForIo(path);
                if (!File.Exists(ioPath)) PlaylistWorkspace.AtomicWrite(ioPath, bytes);
            }
            return name;
        }
        private string CoverPath(string name)
        { return Path.Combine(name.StartsWith("auto-", StringComparison.Ordinal) ? automaticCoverDirectory : Path.Combine(directory, "covers"), name); }
        private string TryWriteAutomaticCover(string identity, byte[] bytes)
        {
            try { string name = WriteCover(identity, bytes, false); CacheWarning = null; return name; }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { CacheWarning = "Кэш обложек недоступен: " + automaticCoverDirectory + ". Картинка доступна только в памяти. " + error.Message; return null; }
        }
        private static byte[] PrepareCover(byte[] bytes)
        {
            // This method runs under a background store operation. Persist a
            // small display asset so switching songs cannot decode a very large
            // source image on the Windows Forms thread.
            using (var input = new MemoryStream(bytes))
            using (var source = System.Drawing.Image.FromStream(input, true, true))
            {
                if (Math.Max(source.Width, source.Height) <= 768) return bytes;
                for (int limit = 768; limit >= 512; limit -= 256)
                {
                    double scale = (double)limit / Math.Max(source.Width, source.Height);
                    using (var bitmap = new System.Drawing.Bitmap(Math.Max(1, (int)(source.Width * scale)), Math.Max(1, (int)(source.Height * scale))))
                    using (var graphics = System.Drawing.Graphics.FromImage(bitmap))
                    using (var output = new MemoryStream())
                    {
                        graphics.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
                        graphics.DrawImage(source, new System.Drawing.Rectangle(System.Drawing.Point.Empty, bitmap.Size));
                        bitmap.Save(output, System.Drawing.Imaging.ImageFormat.Png);
                        if (output.Length <= MaximumCoverBytes) return output.ToArray();
                    }
                }
            }
            throw new InvalidDataException("Не удалось подготовить обложку допустимого размера.");
        }
        private byte[] ReadCover(string name)
        {
            if (string.IsNullOrEmpty(name) || !SafeCoverName(name)) return null;
            try
            {
                string path = CoverPath(name);
                if (name.StartsWith("auto-", StringComparison.Ordinal) && ApplicationCacheStorage311.HasReparseAncestor(path)) return null;
                string ioPath = LongPathFileSystem312.ForIo(path);
                if (!File.Exists(ioPath) || new FileInfo(ioPath).Length > MaximumCoverBytes) return null;
                byte[] bytes = File.ReadAllBytes(ioPath); return ValidCover(bytes) ? bytes : null;
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { return null; }
        }
        private void DeleteCover(string name)
        {
            if (string.IsNullOrEmpty(name) || !SafeCoverName(name)) return;
            try { File.Delete(LongPathFileSystem312.ForIo(CoverPath(name))); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { }
        }
        private void PruneUserCovers(string identity)
        {
            // Keep the selected artwork and the artwork referenced by the last
            // committed backup. Recovery must never restore a broken file link.
            string folder = Path.Combine(directory, "covers"); if (!Directory.Exists(LongPathFileSystem312.ForIo(folder))) return;
            try
            {
                string[] covers = Directory.GetFiles(LongPathFileSystem312.ForIo(folder), "user-" + Hash(identity) + "-*.image");
                if (covers.Length == 0) return;
                var keep = new HashSet<string>(StringComparer.Ordinal);
                string metadata = MetadataPath(identity);
                foreach (string path in new[] { metadata, metadata + ".bak" })
                {
                    string ioPath = LongPathFileSystem312.ForIo(path);
                    if (!File.Exists(ioPath)) continue;
                    if (new FileInfo(ioPath).Length > MaximumMetadataBytes) return;
                    var record = Serializer().Deserialize<StoredSongMetadata>(File.ReadAllText(ioPath, Encoding.UTF8));
                    if (record == null || record.Identity != identity) return;
                    if (SafeCoverName(record.UserCoverFile) && !string.IsNullOrEmpty(record.UserCoverFile)) keep.Add(record.UserCoverFile);
                }
                foreach (string cover in covers) if (!keep.Contains(Path.GetFileName(cover))) DeleteCover(Path.GetFileName(cover));
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException) { }
        }
        private void PruneAutomaticCovers()
        {
            string folder = automaticCoverDirectory; if (!Directory.Exists(LongPathFileSystem312.ForIo(folder))) return;
            try
            {
                using (ApplicationCacheStorage311.AcquireLease(folder))
                {
                    var files = new DirectoryInfo(LongPathFileSystem312.ForIo(folder)).GetFiles("auto-*.image").Where(file => SafeCoverName(file.Name)
                        && !ApplicationCacheStorage311.HasReparseAncestor(file.FullName)).OrderByDescending(f => f.LastWriteTimeUtc).ToArray();
                    long total = 0;
                    for (int i = 0; i < files.Length; i++)
                    {
                        total += files[i].Length;
                        if (i >= MaximumAutoCovers || total > MaximumAutoCoverBytes) files[i].Delete();
                    }
                }
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { }
        }
        private static bool SafeCoverName(string name)
        { return string.IsNullOrEmpty(name) || Regex.IsMatch(name, @"^(auto|user)-[0-9a-f]{64}-[0-9a-f]{16}\.image$"); }
        internal static bool ValidCover(byte[] bytes) { return bytes != null && bytes.Length <= MaximumCoverBytes && AlbumArtClient.IsDecodableImage(bytes); }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumMetadataBytes, RecursionLimit = 8 }; }
        private static string Limited(string value, int length) { return string.IsNullOrWhiteSpace(value) ? null : value.Trim().Substring(0, Math.Min(length, value.Trim().Length)); }
        internal static string Hash(string value) { return HashBytes(Encoding.UTF8.GetBytes(value ?? "")); }
        private static string HashBytes(byte[] bytes) { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant(); }
    }

    internal sealed class SongMetadataService
    {
        private readonly SongMetadataStore store;
        private readonly Func<string, string, CancellationToken, Task<SongMetadata>> lookup;
        private readonly Func<SongMetadataRequest, CancellationToken, Task<SongMetadata>> sourceLookup;
        private readonly Func<string, CancellationToken, Task<byte[]>> sourceCoverLookup;
        internal event Action<string> MetadataChanged;
        internal SongMetadataService(string directory,
            Func<string, string, CancellationToken, Task<SongMetadata>> lookup = null,
            Func<SongMetadataRequest, CancellationToken, Task<SongMetadata>> sourceLookup = null,
            Func<string, CancellationToken, Task<byte[]>> sourceCoverLookup = null, string automaticCoverDirectory = null)
        {
            store = new SongMetadataStore(directory, automaticCoverDirectory: automaticCoverDirectory);
            this.lookup = lookup ?? ((title, artist, token) => AlbumArtClient.TryGetSongMetadataAsync(title, artist, token));
            this.sourceLookup = sourceLookup ?? SongSourceMetadataClient.TryGetAsync;
            this.sourceCoverLookup = sourceCoverLookup ?? SongSourceMetadataClient.TryGetCoverAsync;
        }
        internal Task<SongMetadataRecord> ReadAsync(SongMetadataRequest request, CancellationToken token)
        {
            return Task.Run(() =>
            {
                token.ThrowIfCancellationRequested(); var cached = store.Read(request);
                if ((cached.TitleOrigin == "имя файла" || cached.TitleOrigin == "идентификатор")
                    && string.IsNullOrEmpty(request.EmbeddedTitle) && !string.IsNullOrEmpty(request.FilePath))
                {
                    request.EmbeddedTitle = SongTitleResolver.ReadMidiTitle(request.FilePath, token);
                    if (SongTitleResolver.Meaningful(request.EmbeddedTitle) != null) cached = store.Read(request);
                }
                return cached;
            }, token);
        }
        internal async Task<SongMetadataRecord> GetAsync(SongMetadataRequest request, CancellationToken token, bool refresh = false)
        {
            if (request == null) throw new ArgumentNullException(nameof(request));
            token.ThrowIfCancellationRequested();
            var cached = await ReadAsync(request, token).ConfigureAwait(false);
            if (!refresh && (cached.HasCover || cached.CoverHidden) && cached.TitleOrigin != "идентификатор") return cached;
            // A meaningful saved/catalog title is already trusted metadata. Keep
            // it before a later page request (which may contain a generic title).
            if (!request.TitleIsFileName && SongTitleResolver.Meaningful(request.Title) != null && !refresh)
                cached = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.Remember(request, null, null, false); }, token).ConfigureAwait(false);
            // MIDI metadata reading remains outside the UI path and is bounded to
            // a small amount of event data; it never converts/reparses the song.
            if (string.IsNullOrEmpty(request.EmbeddedTitle) && !string.IsNullOrEmpty(request.FilePath))
                request.EmbeddedTitle = await Task.Run(() => SongTitleResolver.ReadMidiTitle(request.FilePath, token), token).ConfigureAwait(false);
            SongMetadata source = null, found = null;
            try { source = await sourceLookup(request, token).ConfigureAwait(false); }
            catch (OperationCanceledException) { token.ThrowIfCancellationRequested(); }
            catch (Exception error) when (OptionalFailure(error)) { }
            token.ThrowIfCancellationRequested();

            // Publish the independently obtained title before waiting for an
            // optional image. Remember merges against the latest user choices.
            cached = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.Remember(request, source, null, refresh); }, token).ConfigureAwait(false);
            MetadataChanged?.Invoke(cached.Identity);
            if (!cached.CoverHidden && !cached.IsUserCover && source?.CoverBytes == null && !string.IsNullOrEmpty(source?.SourceCoverUrl))
            {
                try { source.CoverBytes = await sourceCoverLookup(source.SourceCoverUrl, token).ConfigureAwait(false); }
                catch (OperationCanceledException) { token.ThrowIfCancellationRequested(); }
                catch (Exception error) when (OptionalFailure(error)) { }
            }
            token.ThrowIfCancellationRequested();
            if (!cached.CoverHidden && !cached.IsUserCover && source?.CoverBytes == null && SongTitleResolver.Meaningful(cached.Title) != null)
            {
                string artist = source?.Artist ?? cached.Artist ?? request.Artist;
                if (refresh) AlbumArtClient.Forget(cached.Title, artist);
                try { found = await lookup(cached.Title, artist, token).ConfigureAwait(false); }
                catch (OperationCanceledException) { token.ThrowIfCancellationRequested(); }
                catch (Exception error) when (OptionalFailure(error)) { }
            }
            token.ThrowIfCancellationRequested();
            var result = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.Remember(request, source, found, refresh); }, token).ConfigureAwait(false);
            MetadataChanged?.Invoke(result.Identity); return result;
        }
        private static bool OptionalFailure(Exception error)
        { return error is IOException || error is InvalidDataException || error is HttpRequestException || error is TimeoutException || error is InvalidOperationException || error is ArgumentException; }
        internal async Task<SongMetadataRecord> SetTitleAsync(SongMetadataRequest request, string title, CancellationToken token)
        { var result = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.SetUserTitle(request, title); }, token).ConfigureAwait(false); MetadataChanged?.Invoke(result.Identity); return result; }
        internal async Task<SongMetadataRecord> SetCoverAsync(SongMetadataRequest request, byte[] bytes, CancellationToken token)
        { var copy = bytes == null ? null : (byte[])bytes.Clone(); var result = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.SetUserCover(request, copy); }, token).ConfigureAwait(false); MetadataChanged?.Invoke(result.Identity); return result; }
        internal async Task<SongMetadataRecord> HideCoverAsync(SongMetadataRequest request, bool hidden, CancellationToken token)
        { var result = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.SetCoverHidden(request, hidden); }, token).ConfigureAwait(false); MetadataChanged?.Invoke(result.Identity); return result; }
        internal async Task<SongMetadataRecord> ImportAppearanceAsync(SongMetadataRequest target, SongMetadataRecord appearance, CancellationToken token)
        {
            await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.Remember(target, appearance, null, false); }, token).ConfigureAwait(false);
            return await AdoptAsync(target, appearance, token).ConfigureAwait(false);
        }
        internal async Task<SongMetadataRecord> AdoptAsync(SongMetadataRequest target, SongMetadataRecord appearance, CancellationToken token)
        {
            var existing = await ReadAsync(target, token).ConfigureAwait(false);
            var result = await Task.Run(() => { token.ThrowIfCancellationRequested(); return store.Remember(target, appearance, null, false); }, token).ConfigureAwait(false);
            if (appearance.IsUserTitle && !existing.IsUserTitle) result = await SetTitleAsync(target, appearance.Title, token).ConfigureAwait(false);
            if (!existing.IsUserCover && !existing.CoverHidden)
            {
                if (appearance.CoverHidden) result = await HideCoverAsync(target, true, token).ConfigureAwait(false);
                else if (appearance.IsUserCover && appearance.HasCover) result = await SetCoverAsync(target, appearance.CoverBytes, token).ConfigureAwait(false);
            }
            return result;
        }
    }

    internal static class SongTitleResolver
    {
        internal static string Identity(string source, string entryId = null, string filePath = null, string contentHash = null)
        {
            Uri uri;
            if (!string.IsNullOrWhiteSpace(source) && Uri.TryCreate(source, UriKind.Absolute, out uri)
                && (uri.Scheme == "https" || uri.Scheme == "http") && string.IsNullOrEmpty(uri.UserInfo))
            {
                string host = uri.Host.ToLowerInvariant();
                if (host == "www.onlinesequencer.net") host = "onlinesequencer.net";
                if (host == "onlinesequencer.net")
                {
                    var match = Regex.Match(uri.AbsolutePath, @"^/(\d+)(?:/|$)");
                    if (match.Success) return "url:https://onlinesequencer.net/" + match.Groups[1].Value;
                }
                return "url:" + new UriBuilder(uri) { Host = host, Fragment = "" }.Uri.AbsoluteUri;
            }
            if (!string.IsNullOrEmpty(contentHash) && contentHash.Length == 64 && contentHash.All(Uri.IsHexDigit))
                return "content:sha256:" + contentHash.ToLowerInvariant();
            if (!string.IsNullOrEmpty(entryId)) return "entry:" + entryId;
            string path = !string.IsNullOrWhiteSpace(source) ? source : filePath;
            if (!string.IsNullOrWhiteSpace(path))
            {
                try { return "file:" + Path.GetFullPath(path).Replace('\\', '/').ToUpperInvariant(); }
                catch (Exception error) when (error is ArgumentException || error is NotSupportedException || error is PathTooLongException) { }
            }
            if (!string.IsNullOrEmpty(entryId)) return "entry:" + entryId;
            throw new ArgumentException("Для сведений нужен источник или идентификатор композиции.");
        }
        internal static string Resolve(SongMetadataRequest request, out string origin)
        {
            string title = !request.TitleIsFileName ? Meaningful(request.Title) : null;
            if (title != null) { origin = "каталог"; return title; }
            title = Meaningful(request.EmbeddedTitle);
            if (title != null) { origin = "MIDI"; return title; }
            title = CleanFileName(request.FilePath);
            if (title == null) title = Meaningful(request.Title);
            if (title != null) { origin = "имя файла"; return title; }
            var id = Regex.Match(request.Source ?? "", @"onlinesequencer\.net/(\d+)", RegexOptions.IgnoreCase);
            origin = "идентификатор";
            return id.Success ? "Композиция №" + id.Groups[1].Value : "Композиция " + SongMetadataStore.Hash(request.Identity).Substring(0, 8);
        }
        internal static string Meaningful(string value)
        {
            if (string.IsNullOrWhiteSpace(value)) return null;
            string title = WebUtility.HtmlDecode(value).Replace('\r', ' ').Replace('\n', ' ').Trim();
            title = Regex.Replace(title, @"\s+(?:[-–—|]\s*)?(Online Sequencer|Virtual Piano)\s*$", "", RegexOptions.IgnoreCase).Trim();
            if (title.Length == 0 || Regex.IsMatch(title, @"^(Online Sequencer|Virtual Piano|MIDI|Untitled|Без названия|Композиция(?:\s*[№#]?\d+)?|Track\s*\d*|Дорожка\s*\d*|Piano|Grand Piano|Conductor|Tempo Track|Just a moment.*|Access denied.*|Please wait.*)$", RegexOptions.IgnoreCase)) return null;
            return title.Length <= 512 ? title : title.Substring(0, 512);
        }
        internal static string CleanFileName(string path)
        {
            if (string.IsNullOrWhiteSpace(path)) return null;
            try
            {
                string title = Path.GetFileNameWithoutExtension(path).Replace('_', ' ');
                if (Regex.IsMatch(title, @"^[0-9a-f]{32,64}$", RegexOptions.IgnoreCase)) return null;
                title = Regex.Replace(title, @"\s+MIDIfind\s*\.?\s*com\s*$", "", RegexOptions.IgnoreCase);
                return Meaningful(Regex.Replace(title, @"\s{2,}", " "));
            }
            catch (ArgumentException) { return null; }
        }
        internal static string ReadMidiTitle(string path, CancellationToken token)
        {
            string extension = Path.GetExtension(path ?? "").ToLowerInvariant();
            if (extension != ".mid" && extension != ".midi") return null;
            try
            {
                using (var stream = File.OpenRead(path)) using (var reader = new BinaryReader(stream))
                {
                    if (Encoding.ASCII.GetString(reader.ReadBytes(4)) != "MThd") return null;
                    uint header = ReadBigEndian(reader); if (header < 6 || header > 1024 || stream.Position + header > stream.Length) return null;
                    stream.Position += header;
                    int budget = 256 * 1024;
                    for (int track = 0; track < 16 && stream.Position + 8 <= stream.Length && budget > 0; track++)
                    {
                        token.ThrowIfCancellationRequested();
                        string chunk = Encoding.ASCII.GetString(reader.ReadBytes(4)); long length = ReadBigEndian(reader), end = stream.Position + length;
                        if (end > stream.Length || length < 0) return null;
                        if (chunk != "MTrk") { stream.Position = end; continue; }
                        int running = 0;
                        while (stream.Position < end && budget-- > 0)
                        {
                            token.ThrowIfCancellationRequested(); ReadVariable(reader); int status = reader.ReadByte();
                            if (status < 128) { if (running == 0) break; stream.Position--; status = running; }
                            if (status == 255)
                            {
                                int type = reader.ReadByte(), size = ReadVariable(reader);
                                if (size < 0 || stream.Position + size > end) break;
                                if (type == 3 && size <= 4096)
                                {
                                    byte[] bytes = reader.ReadBytes(size); budget -= size;
                                    string title = Meaningful(Encoding.UTF8.GetString(bytes).Trim('\0'));
                                    if (title != null) return title;
                                }
                                else { stream.Position += size; budget -= Math.Min(size, budget); }
                                if (type == 47) break;
                            }
                            else if (status == 240 || status == 247)
                            { int size = ReadVariable(reader); if (size < 0 || stream.Position + size > end) break; stream.Position += size; budget -= Math.Min(size, budget); running = 0; }
                            else if (status >= 128 && status < 240)
                            { running = status; int count = (status & 240) == 192 || (status & 240) == 208 ? 1 : 2; if (stream.Position + count > end) break; stream.Position += count; budget -= count; }
                            else break;
                        }
                        stream.Position = end;
                    }
                }
            }
            catch (OperationCanceledException) { throw; }
            catch (Exception error) when (error is IOException || error is InvalidDataException || error is UnauthorizedAccessException || error is ArgumentException || error is OverflowException) { }
            return null;
        }
        private static uint ReadBigEndian(BinaryReader reader) { byte[] b = reader.ReadBytes(4); if (b.Length != 4) throw new EndOfStreamException(); return (uint)b[0] << 24 | (uint)b[1] << 16 | (uint)b[2] << 8 | b[3]; }
        private static int ReadVariable(BinaryReader reader) { int value = 0; for (int i = 0; i < 4; i++) { int b = reader.ReadByte(); value = (value << 7) | (b & 127); if ((b & 128) == 0) return value; } throw new InvalidDataException("Некорректный MIDI VLQ."); }
    }

    internal static class SongSourceMetadataClient
    {
        private static readonly HttpClient client = new HttpClient { Timeout = TimeSpan.FromSeconds(6) };
        internal static Task<SongMetadata> TryGetAsync(SongMetadataRequest request, CancellationToken token)
        { return TryGetAsync(request, token, client, TimeSpan.FromSeconds(6)); }
        internal static async Task<SongMetadata> TryGetAsync(SongMetadataRequest request, CancellationToken token, HttpClient transport, TimeSpan timeout)
        {
            token.ThrowIfCancellationRequested();
            var result = new SongMetadata();
            string cover = request.CoverUrl;
            Uri uri;
            bool site = Uri.TryCreate(request.Source, UriKind.Absolute, out uri) && uri.Scheme == "https" && uri.IsDefaultPort && uri.UserInfo.Length == 0
                && (uri.Host.Equals("onlinesequencer.net", StringComparison.OrdinalIgnoreCase) || uri.Host.Equals("www.onlinesequencer.net", StringComparison.OrdinalIgnoreCase)
                    || uri.Host.Equals("virtualpiano.net", StringComparison.OrdinalIgnoreCase) || uri.Host.Equals("www.virtualpiano.net", StringComparison.OrdinalIgnoreCase));
            if (site && (SongTitleResolver.Meaningful(request.Title) == null || string.IsNullOrWhiteSpace(cover)))
            {
                try
                {
                    byte[] bytes = await MetadataHttp.ReadAsync(transport, uri, 2 * 1024 * 1024, timeout, token).ConfigureAwait(false);
                    string html = Encoding.UTF8.GetString(bytes);
                    if (!VirtualPianoWebClient.IsChallenge(html))
                    {
                        result.Title = SongTitleResolver.Meaningful(Meta(html, "og:title")) ?? SongTitleResolver.Meaningful(Title(html));
                        if (string.IsNullOrWhiteSpace(cover)) cover = Meta(html, "og:image");
                    }
                }
                catch (OperationCanceledException) { token.ThrowIfCancellationRequested(); }
                catch (Exception error) when (error is HttpRequestException || error is IOException || error is InvalidDataException || error is ArgumentException || error is RegexMatchTimeoutException) { }
            }
            Uri image;
            if (!string.IsNullOrWhiteSpace(cover) && Uri.TryCreate(cover, UriKind.Absolute, out image) && SafeImageUri(image))
                result.SourceCoverUrl = image.AbsoluteUri;
            return result;
        }
        internal static Task<byte[]> TryGetCoverAsync(string address, CancellationToken token)
        { return TryGetCoverAsync(address, token, client, TimeSpan.FromSeconds(6)); }
        internal static async Task<byte[]> TryGetCoverAsync(string address, CancellationToken token, HttpClient transport, TimeSpan timeout)
        {
            token.ThrowIfCancellationRequested();
            Uri uri; if (!Uri.TryCreate(address, UriKind.Absolute, out uri) || !SafeImageUri(uri)) return null;
            try
            {
                byte[] bytes = await MetadataHttp.ReadAsync(transport, uri, SongMetadataStore.MaximumCoverBytes, timeout, token).ConfigureAwait(false);
                return AlbumArtClient.IsDecodableImage(bytes) ? bytes : null;
            }
            catch (OperationCanceledException) { token.ThrowIfCancellationRequested(); return null; }
            catch (Exception error) when (error is HttpRequestException || error is IOException || error is InvalidDataException || error is ArgumentException) { return null; }
        }
        private static bool SafeImageUri(Uri uri)
        {
            if (uri.Scheme != "https" || !uri.IsDefaultPort || uri.UserInfo.Length != 0 || uri.IsLoopback) return false;
            // Source artwork stays on public hostnames; local paths/IP endpoints
            // from a malformed page are never used as artwork requests.
            IPAddress address; return !IPAddress.TryParse(uri.Host, out address) && uri.Host.Contains(".") && !uri.Host.EndsWith(".local", StringComparison.OrdinalIgnoreCase);
        }
        internal static string Meta(string html, string key)
        {
            foreach (Match tag in Regex.Matches(html ?? "", @"<meta\b[^>]*>", RegexOptions.IgnoreCase, TimeSpan.FromMilliseconds(150)))
            {
                string name = Attribute(tag.Value, "property") ?? Attribute(tag.Value, "name");
                if (string.Equals(name, key, StringComparison.OrdinalIgnoreCase)) return Attribute(tag.Value, "content");
            }
            return null;
        }
        private static string Attribute(string html, string name)
        {
            Match match = Regex.Match(html, "\\b" + Regex.Escape(name) + "\\s*=\\s*([\"'])(.*?)\\1", RegexOptions.IgnoreCase | RegexOptions.Singleline, TimeSpan.FromMilliseconds(100));
            return match.Success ? WebUtility.HtmlDecode(match.Groups[2].Value) : null;
        }
        private static string Title(string html)
        { var match = Regex.Match(html ?? "", @"<title\b[^>]*>(.*?)</title>", RegexOptions.IgnoreCase | RegexOptions.Singleline, TimeSpan.FromMilliseconds(150)); return match.Success ? WebUtility.HtmlDecode(match.Groups[1].Value) : null; }
    }

    internal static class MetadataHttp
    {
        // ResponseHeadersRead completes before the response body. Keep one
        // deadline through both phases, close the response on timeout, and
        // observe late failures from a stream which ignores cancellation.
        internal static async Task<byte[]> ReadAsync(HttpClient client, Uri address, int limit, TimeSpan timeout, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (timeout <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(timeout));
            using (var deadline = CancellationTokenSource.CreateLinkedTokenSource(token))
            {
                deadline.CancelAfter(timeout);
                var interrupted = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
                using (deadline.Token.Register(() => interrupted.TrySetResult(true)))
                {
                    var headers = client.GetAsync(address, HttpCompletionOption.ResponseHeadersRead, deadline.Token);
                    if (await Task.WhenAny(headers, interrupted.Task).ConfigureAwait(false) != headers)
                    {
                        _ = headers.ContinueWith(done =>
                        {
                            if (done.Status == TaskStatus.RanToCompletion) done.Result.Dispose();
                            else if (done.IsFaulted) { var ignored = done.Exception; }
                        }, CancellationToken.None, TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
                        throw new OperationCanceledException(deadline.Token);
                    }
                    using (var response = await headers.ConfigureAwait(false))
                    {
                        deadline.Token.ThrowIfCancellationRequested(); response.EnsureSuccessStatusCode();
                        var body = GetSongBpmClient.ReadLimitedContentAsync(response.Content, limit, deadline.Token);
                        if (await Task.WhenAny(body, interrupted.Task).ConfigureAwait(false) != body)
                        {
                            response.Dispose();
                            _ = body.ContinueWith(done => { if (done.IsFaulted) { var ignored = done.Exception; } },
                                CancellationToken.None, TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
                            throw new OperationCanceledException(deadline.Token);
                        }
                        deadline.Token.ThrowIfCancellationRequested(); return await body.ConfigureAwait(false);
                    }
                }
            }
        }
    }
}
