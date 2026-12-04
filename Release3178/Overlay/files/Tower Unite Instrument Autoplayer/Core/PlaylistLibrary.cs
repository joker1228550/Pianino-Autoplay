using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class PlaylistEntry
    {
        public string Id { get; set; }
        public string Title { get; set; }
        public string FileName { get; set; }
        public string Source { get; set; }
        public string Kind { get; set; }
        public string ContentHash { get; set; }
        public string OriginalMidiSha256 { get; set; } = "";
        public double DurationMs { get; set; }
        public int Notes { get; set; }
        public bool HasMetadata { get; set; }
        public int MetadataVersion { get; set; }
        public double TempoPercent { get; set; } = 100;
        public string ExecutionProfileName { get; set; } = "";
        public string LastError { get; set; }
        public bool IsFavourite { get; set; }
        public string[] Tags { get; set; } = new string[0];
        public bool VerifiedInGame { get; set; }
        public DateTime VerifiedAtUtc { get; set; }
        public DateTime AddedUtc { get; set; }
        public bool HasCover { get; set; }
        public bool TitleIsCustom { get; set; }
        internal PlaylistEntry Copy()
        { var copy = (PlaylistEntry)MemberwiseClone(); copy.Tags = (string[])(Tags ?? new string[0]).Clone(); return copy; }
    }

    internal sealed class PlaylistRemovedEntry
    {
        public PlaylistEntry Entry { get; set; }
        public string BeforeId { get; set; }
        public string AfterId { get; set; }
        public int Position { get; set; }
        public string BatchId { get; set; }
        public DateTime RemovedAtUtc { get; set; }
        internal PlaylistRemovedEntry Copy()
        { return new PlaylistRemovedEntry { Entry = Entry.Copy(), BeforeId = BeforeId, AfterId = AfterId,
            Position = Position, BatchId = BatchId, RemovedAtUtc = RemovedAtUtc }; }
    }

    internal sealed class PlaylistIndex
    {
        public int Version { get; set; } = 1;
        public bool LegacyImported { get; set; }
        public List<PlaylistEntry> Entries { get; set; } = new List<PlaylistEntry>();
        public List<PlaylistRemovedEntry> Trash { get; set; } = new List<PlaylistRemovedEntry>();
        // Optional extension ignored by 3.12.4. Its legacy Trash stays within
        // that release's limit so rollback never invalidates active Entries.
        public List<PlaylistRemovedEntry> ExtendedTrash3130 { get; set; }
        public string Repeat { get; set; } = "None";
        public bool Shuffle { get; set; }
    }

    /// <summary>Owns copies of songs and an atomic ordered index. Removing a row never deletes a source or owned song.</summary>
    internal sealed class PlaylistLibrary
    {
        private const int MaximumEntries = 10000, MaximumIndexBytes = 8 * 1024 * 1024;
        private readonly object sync = new object();
        private readonly string directory, indexPath;
        private readonly Action beforeIndexWrite;
        private PlaylistIndex state;
        private sealed class PublishedState
        {
            internal PlaylistEntry[] Entries;
            internal string Repeat;
            internal bool Shuffle, CanUndo;
            internal HashSet<string> UndoBatches;
        }
        // Writers keep their atomic disk transaction, while UI readers see only
        // the last committed immutable snapshot and never wait for disk I/O.
        private PublishedState published;
        private bool recoveredFromBackup;
        internal string Warning { get; private set; }
        internal string DirectoryPath { get { return directory; } }
        internal string Repeat { get { return Volatile.Read(ref published).Repeat; } }
        internal bool Shuffle { get { return Volatile.Read(ref published).Shuffle; } }
        internal bool CanUndo { get { return Volatile.Read(ref published).CanUndo; } }
        internal bool CanUndoRemovalBatch3130(string batchId)
        { return !string.IsNullOrEmpty(batchId) && Volatile.Read(ref published).UndoBatches.Contains(batchId); }

        internal PlaylistLibrary(string directory, string legacyDirectory = null)
            : this(directory, legacyDirectory, null) { }

        internal PlaylistLibrary(string directory, string legacyDirectory, Action beforeIndexWrite)
        {
            this.beforeIndexWrite = beforeIndexWrite;
            this.directory = Path.GetFullPath(directory);
            indexPath = Path.Combine(this.directory, "library.json");
            Directory.CreateDirectory(this.directory);
            state = ReadIndex();
            if (!state.LegacyImported && !string.IsNullOrEmpty(legacyDirectory) && Directory.Exists(legacyDirectory))
            {
                foreach (string path in Directory.GetFiles(legacyDirectory).OrderBy(x => x, StringComparer.OrdinalIgnoreCase))
                {
                    string extension = Path.GetExtension(path).ToLowerInvariant();
                    if (extension != ".txt" && extension != ".autoplay") continue;
                    if (state.Entries.Count >= MaximumEntries) throw new IOException("В плейлисте больше 10 000 композиций.");
                    string hash = HashFile(path);
                    if (state.Entries.Any(e => e.ContentHash == hash)) continue;
                    var entry = new PlaylistEntry { Id = Guid.NewGuid().ToString("N"), Title = Path.GetFileNameWithoutExtension(path),
                        Source = Path.GetFullPath(path), Kind = "Партия", ContentHash = hash, LastError = "" };
                    entry.FileName = entry.Id + ".autoplay";
                    CopyAtomic(path, Path.Combine(this.directory, entry.FileName));
                    state.Entries.Add(entry);
                }
                state.LegacyImported = true;
                Persist();
            }
            PublishCommittedState();
        }

        internal int EntryCount { get { return Volatile.Read(ref published).Entries.Length; } }
        // Identity only: callers can invalidate derived views without receiving
        // or mutating the committed index itself.
        internal object SnapshotIdentity3140 { get { return Volatile.Read(ref published); } }
        internal PlaylistEntry[] Entries { get { return Volatile.Read(ref published).Entries.Select(e => e.Copy()).ToArray(); } }
        internal PlaylistEntry Find(string id) { return Volatile.Read(ref published).Entries.FirstOrDefault(e => e.Id == id)?.Copy(); }
        internal PlaylistEntry FindPath(string path)
        {
            if (string.IsNullOrWhiteSpace(path)) return null;
            string full = Path.GetFullPath(path);
            return Volatile.Read(ref published).Entries.FirstOrDefault(e => string.Equals(ResolvePath(e), full, StringComparison.OrdinalIgnoreCase)
                || string.Equals(e.Source, full, StringComparison.OrdinalIgnoreCase))?.Copy();
        }
        internal string ResolvePath(PlaylistEntry entry)
        {
            if (entry == null || !SafeName(entry.FileName)) throw new InvalidDataException("Некорректный путь записи плейлиста.");
            return Path.Combine(directory, entry.FileName);
        }
        internal bool IsAvailable(PlaylistEntry entry) { return entry != null && File.Exists(ResolvePath(entry)); }

        internal PlaylistEntry AddDocument(SongDocument document, string title, string source, string kind,
            string sourceHash, CancellationToken token, string replaceId = null)
        {
            token.ThrowIfCancellationRequested();
            PreparedSongDocument prepared = SongDocumentCodec.Prepare(document);
            if (!prepared.Parsed.Entries.Any(n => n is Note || n is MultiNote)) throw new InvalidDataException("В композиции нет нот.");
            string temporary = Path.Combine(directory, ".song-" + Guid.NewGuid().ToString("N") + ".tmp");
            try
            {
                SongDocumentCodec.SaveAtomic(temporary, prepared.Document);
                string hash = string.IsNullOrEmpty(sourceHash) ? HashFile(temporary) : sourceHash;
                token.ThrowIfCancellationRequested();
                lock (sync)
                {
                    PlaylistEntry replace = string.IsNullOrEmpty(replaceId) ? null : state.Entries.FirstOrDefault(e => e.Id == replaceId);
                    PlaylistEntry duplicate = replace == null ? state.Entries.FirstOrDefault(e => e.ContentHash == hash) : null;
                    if (duplicate != null) return duplicate.Copy();
                    if (replace == null && state.Entries.Count >= MaximumEntries) throw new IOException("Плейлист ограничен 10 000 композициями.");
                    PlaylistEntry entry = replace == null ? new PlaylistEntry { Id = Guid.NewGuid().ToString("N") } : replace.Copy();
                    entry.Title = replace != null && replace.TitleIsCustom ? replace.Title : CleanTitle(title);
                    if (entry.AddedUtc == default(DateTime)) entry.AddedUtc = DateTime.UtcNow;
                    entry.FileName = entry.Id + ".autoplay";
                    entry.Source = source ?? "";
                    entry.Kind = string.IsNullOrWhiteSpace(kind) ? "Партия" : kind;
                    if (replace != null && replace.ContentHash != hash)
                    { entry.VerifiedInGame = false; entry.VerifiedAtUtc = default(DateTime); }
                    entry.ContentHash = hash;
                    PopulateMetadata(entry, prepared.Document);
                    string target = ResolvePath(entry);
                    token.ThrowIfCancellationRequested();
                    if (File.Exists(target)) File.Replace(temporary, target, target + ".bak", true);
                    else File.Move(temporary, target);
                    // A complete owned song may remain after a crash, but a partial song is never published in the index.
                    if (replace == null) state.Entries.Add(entry);
                    else state.Entries[state.Entries.IndexOf(replace)] = entry;
                    try { Persist(); }
                    catch
                    {
                        if (replace == null) state.Entries.Remove(entry);
                        else
                        {
                            state.Entries[state.Entries.IndexOf(entry)] = replace;
                            if (File.Exists(target + ".bak")) File.Copy(target + ".bak", target, true);
                        }
                        throw;
                    }
                    return entry.Copy();
                }
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }

        internal sealed class PortableImportEntry
        {
            internal string Id;
            internal bool Added;
        }
        internal static void ValidatePortableEntries(IEnumerable<PlaylistEntry> entries)
        { Validate(new PlaylistIndex { Entries = entries.ToList() }); }

        internal Dictionary<string, PortableImportEntry> ImportValidatedCopies(IList<LibraryBundleSong> songs, CancellationToken token)
        {
            ValidatePortableEntries(songs.Select(item => item.Entry));
            lock (sync)
            {
                var before = state.Entries.Select(entry => entry.Copy()).ToList();
                var created = new List<string>();
                var mapping = new Dictionary<string, PortableImportEntry>(StringComparer.Ordinal);
                try
                {
                    foreach (var song in songs)
                    {
                        token.ThrowIfCancellationRequested();
                        if (HashFile(song.StagedPath) != song.FileHash) throw new InvalidDataException("Подготовленная композиция изменилась до сохранения библиотеки.");
                        PlaylistEntry duplicate = null;
                        foreach (var candidate in state.Entries.Where(candidateEntry => string.Equals(candidateEntry.Id, song.Entry.Id, StringComparison.OrdinalIgnoreCase) || candidateEntry.ContentHash == song.Entry.ContentHash))
                            if (File.Exists(ResolvePath(candidate)) && HashFile(ResolvePath(candidate)) == song.FileHash) { duplicate = candidate; break; }
                        if (duplicate != null)
                        { mapping.Add(song.Entry.Id, new PortableImportEntry { Id = duplicate.Id, Added = false }); continue; }
                        if (state.Entries.Count >= MaximumEntries) throw new IOException("Импорт превышает предел в 10 000 композиций.");
                        var entry = song.Entry.Copy();
                        while (state.Entries.Any(existing => string.Equals(existing.Id, entry.Id, StringComparison.OrdinalIgnoreCase)) || File.Exists(Path.Combine(directory, entry.Id + ".autoplay")))
                            entry.Id = Guid.NewGuid().ToString("N");
                        entry.FileName = entry.Id + ".autoplay";
                        string destination = ResolvePath(entry);
                        CopyAtomic(song.StagedPath, destination); created.Add(destination);
                        if (HashFile(destination) != song.FileHash) throw new InvalidDataException("Скопированная композиция не прошла проверку целостности.");
                        state.Entries.Add(entry);
                        mapping.Add(song.Entry.Id, new PortableImportEntry { Id = entry.Id, Added = true });
                    }
                    token.ThrowIfCancellationRequested();
                    Persist();
                    return mapping;
                }
                catch
                {
                    state.Entries = before;
                    foreach (string file in created)
                        try { File.Delete(file); } catch (IOException) { } catch (UnauthorizedAccessException) { }
                    throw;
                }
            }
        }

        internal void SetMetadata(string id, SongDocument document)
        {
            lock (sync)
            {
                PlaylistEntry entry = state.Entries.FirstOrDefault(e => e.Id == id);
                if (entry == null) return;
                var next = entry.Copy(); PopulateMetadata(next, document);
                if (entry.HasMetadata && entry.MetadataVersion == next.MetadataVersion && entry.DurationMs == next.DurationMs
                    && entry.TempoPercent == next.TempoPercent && entry.ExecutionProfileName == next.ExecutionProfileName
                    && entry.Notes == next.Notes && entry.OriginalMidiSha256 == next.OriginalMidiSha256 && string.IsNullOrEmpty(entry.LastError)) return;
                Mutate(() => { state.Entries[state.Entries.IndexOf(entry)] = next; });
            }
        }
        internal void SetError(string id, string message)
        {
            string value = (message ?? "").Substring(0, Math.Min(2048, (message ?? "").Length));
            lock (sync)
            {
                var entry = state.Entries.FirstOrDefault(e => e.Id == id);
                if (entry != null && !string.Equals(entry.LastError ?? "", value, StringComparison.Ordinal))
                    Mutate(() => entry.LastError = value);
            }
        }
        internal void Rename(string id, string title)
        {
            lock (sync)
            {
                var entry = Required(id);
                Mutate(() => { entry.Title = CleanTitle(title); entry.TitleIsCustom = true; });
            }
        }
        internal void RenameMany(IDictionary<string, string> titles)
        {
            if (titles == null || titles.Count == 0) return;
            var names = titles.ToDictionary(p => p.Key, p => CleanTitle(p.Value));
            lock (sync)
            {
                foreach (string id in names.Keys) Required(id);
                Mutate(() => { foreach (var pair in names) { var entry = Required(pair.Key); entry.Title = pair.Value; entry.TitleIsCustom = true; } });
            }
        }
        internal void SetAnnotations(IEnumerable<string> ids, bool? favourite = null, IEnumerable<string> tags = null, bool? verifiedInGame = null)
        {
            string[] selection = (ids ?? Enumerable.Empty<string>()).Distinct(StringComparer.Ordinal).ToArray();
            string[] labels = tags == null ? null : NormalizeTags(tags);
            lock (sync)
            {
                foreach (string id in selection) Required(id);
                if (selection.Length == 0) return;
                Mutate(() =>
                {
                    foreach (string id in selection)
                    {
                        var entry = Required(id);
                        if (favourite.HasValue) entry.IsFavourite = favourite.Value;
                        if (labels != null) entry.Tags = (string[])labels.Clone();
                        if (verifiedInGame.HasValue)
                        {
                            entry.VerifiedInGame = verifiedInGame.Value;
                            entry.VerifiedAtUtc = verifiedInGame.Value ? DateTime.UtcNow : default(DateTime);
                        }
                    }
                });
            }
        }
        internal void UpdateDisplayMetadata(string id, SongMetadataRecord metadata)
        {
            if (metadata == null) return;
            lock (sync)
            {
                var entry = state.Entries.FirstOrDefault(e => e.Id == id); if (entry == null) return;
                string title = entry.TitleIsCustom && !metadata.IsUserTitle ? entry.Title : CleanTitle(metadata.Title);
                bool custom = entry.TitleIsCustom || metadata.IsUserTitle;
                if (entry.Title == title && entry.HasCover == metadata.HasCover && entry.TitleIsCustom == custom) return;
                Mutate(() => { entry.Title = title; entry.HasCover = metadata.HasCover; entry.TitleIsCustom = custom; });
            }
        }
        internal static string[] NormalizeTags(IEnumerable<string> values)
        {
            var result = (values ?? Enumerable.Empty<string>()).Select(t => (t ?? "").Trim()).Where(t => t.Length > 0)
                .Distinct(StringComparer.CurrentCultureIgnoreCase).ToArray();
            if (result.Length > 24 || result.Any(t => t.Length > 40 || t.IndexOfAny(new[] { '\r', '\n', '\0' }) >= 0))
                throw new ArgumentException("Можно сохранить до 24 тегов, каждый не длиннее 40 символов.");
            return result;
        }
        internal bool Move(string id, int destination)
        {
            lock (sync)
            {
                var entry = Required(id);
                int from = state.Entries.IndexOf(entry);
                destination = Math.Max(0, Math.Min(state.Entries.Count - 1, destination));
                if (from == destination) return false;
                Mutate(() => { state.Entries.RemoveAt(from); state.Entries.Insert(destination, entry); });
                return true;
            }
        }
        internal void Remove(IEnumerable<string> ids) { RemoveWithUndo3130(ids); }
        internal PlaylistRemovalReceipt3130 RemoveWithUndo3130(IEnumerable<string> ids)
        {
            var remove = new HashSet<string>(ids ?? new string[0], StringComparer.Ordinal);
            lock (sync)
            {
                if (!state.Entries.Any(e => remove.Contains(e.Id))) return null;
                var prior = state.Entries.Select(e => e.Copy()).ToList();
                string batch = Guid.NewGuid().ToString("N"); DateTime now = DateTime.UtcNow;
                var records = prior.Select((entry, position) => new PlaylistRemovedEntry {
                    Entry = entry, Position = position, BeforeId = position > 0 ? prior[position - 1].Id : "",
                    AfterId = position + 1 < prior.Count ? prior[position + 1].Id : "", BatchId = batch, RemovedAtUtc = now
                }).Where(item => remove.Contains(item.Entry.Id)).ToList();
                Mutate(() =>
                {
                    state.Trash.RemoveAll(item => remove.Contains(item.Entry.Id) || item.RemovedAtUtc < now.AddDays(-30));
                    state.Trash.AddRange(records);
                    // Keep the newest deletion complete, including a whole-library
                    // clear. Drop older groups as groups, never half an undo action.
                    while (state.Trash.Count > MaximumEntries)
                    {
                        string oldest = state.Trash[0].BatchId;
                        if (oldest == batch) break;
                        state.Trash.RemoveAll(item => item.BatchId == oldest);
                    }
                    state.Entries.RemoveAll(e => remove.Contains(e.Id));
                });
                return new PlaylistRemovalReceipt3130("", batch, records.Count);
            }
        }
        internal void Clear() { Remove(Entries.Select(e => e.Id)); }
        internal void UndoRemoval()
        {
            lock (sync)
            {
                if (state.Trash.Count > 0) UndoRemovalBatch3130(state.Trash[state.Trash.Count - 1].BatchId);
            }
        }
        internal bool UndoRemovalBatch3130(string batchId)
        {
            if (string.IsNullOrEmpty(batchId)) return false;
            lock (sync)
            {
                var records = state.Trash.Where(item => item.BatchId == batchId).OrderBy(item => item.Position).ToArray();
                if (records.Length == 0) return false;
                var restored = state.Entries.Select(e => e.Copy()).ToList();
                var removed = state.Trash.ToDictionary(item => item.Entry.Id, StringComparer.Ordinal);
                foreach (var item in records)
                {
                    if (restored.Any(e => e.Id == item.Entry.Id)) continue;
                    int before = FindUndoAnchor3130(restored, removed, item.BeforeId, true);
                    int after = before < 0 ? FindUndoAnchor3130(restored, removed, item.AfterId, false) : -1;
                    int insertion = before >= 0 ? before + 1 : after >= 0 ? after : Math.Min(restored.Count, item.Position);
                    restored.Insert(insertion, item.Entry.Copy());
                }
                if (restored.Count > MaximumEntries) throw new IOException("Восстановление превышает предел плейлиста.");
                var retained = state.Trash.Where(item => item.BatchId != batchId).Select(item => item.Copy()).ToList();
                var retainedById = retained.ToDictionary(item => item.Entry.Id, StringComparer.Ordinal);
                foreach (var returned in records)
                {
                    PlaylistRemovedEntry neighbour;
                    if (!string.IsNullOrEmpty(returned.BeforeId) && retainedById.TryGetValue(returned.BeforeId, out neighbour)
                        && UndoAnchorChain3130(removed, returned.AfterId, neighbour.AfterId, false)) neighbour.AfterId = returned.Entry.Id;
                    if (!string.IsNullOrEmpty(returned.AfterId) && retainedById.TryGetValue(returned.AfterId, out neighbour)
                        && UndoAnchorChain3130(removed, returned.BeforeId, neighbour.BeforeId, true)) neighbour.BeforeId = returned.Entry.Id;
                }
                // Returned neighbours become anchors for groups still in the
                // trash, so undoing those later does not split the restored run.
                Mutate(() => { state.Entries = restored; state.Trash = retained; });
                return true;
            }
        }
        private static int FindUndoAnchor3130(List<PlaylistEntry> current, Dictionary<string, PlaylistRemovedEntry> removed, string id, bool preceding)
        {
            // A neighbouring row can belong to another still-deleted group. Walk
            // retained anchors to a surviving neighbour without restoring that group.
            for (int remaining = removed.Count + 1; remaining > 0 && !string.IsNullOrEmpty(id); remaining--)
            {
                int position = current.FindIndex(entry => entry.Id == id);
                if (position >= 0) return position;
                PlaylistRemovedEntry missing;
                if (!removed.TryGetValue(id, out missing)) return -1;
                id = preceding ? missing.BeforeId : missing.AfterId;
            }
            return -1;
        }
        private static bool UndoAnchorChain3130(Dictionary<string, PlaylistRemovedEntry> removed, string id, string target, bool preceding)
        {
            for (int remaining = removed.Count + 1; remaining > 0; remaining--)
            {
                if (string.Equals(id ?? "", target ?? "", StringComparison.Ordinal)) return true;
                PlaylistRemovedEntry item;
                if (string.IsNullOrEmpty(id) || !removed.TryGetValue(id, out item)) return false;
                id = preceding ? item.BeforeId : item.AfterId;
            }
            return false;
        }
        internal void SetPlaybackOptions(PlaylistRepeatMode repeat, bool shuffle)
        {
            if (!Enum.IsDefined(typeof(PlaylistRepeatMode), repeat)) throw new ArgumentOutOfRangeException(nameof(repeat));
            string value = repeat.ToString();
            lock (sync)
            {
                if (state.Repeat == value && state.Shuffle == shuffle) return;
                Mutate(() => { state.Repeat = value; state.Shuffle = shuffle; });
            }
        }

        private void Mutate(Action mutation)
        {
            var before = state.Entries.Select(e => e.Copy()).ToList();
            var beforeTrash = state.Trash.Select(item => item.Copy()).ToList(); string repeat = state.Repeat; bool shuffle = state.Shuffle;
            try { mutation(); Persist(); }
            catch { state.Entries = before; state.Trash = beforeTrash; state.Repeat = repeat; state.Shuffle = shuffle; throw; }
        }
        private PlaylistEntry Required(string id)
        { return state.Entries.FirstOrDefault(e => e.Id == id) ?? throw new InvalidOperationException("Композиция удалена из плейлиста."); }
        private static void PopulateMetadata(PlaylistEntry entry, SongDocument document)
        {
            entry.OriginalMidiSha256 = document.MusicWorkspace?.OriginalMidiSha256 ?? "";
            double duration = document.DurationMs;
            var notes = document.TimedNotes;
            if (notes.Count == 0) notes = SongDocumentCodec.ToTimedNotes(document, out duration);
            else duration *= document.NormalDelayMs / (double)document.TimingReferenceNormalMs;
            entry.MetadataVersion = 2;
            entry.ExecutionProfileName = document.ExecutionProfile?.Name ?? "";
            entry.TempoPercent = document.TimedNotes.Count > 0 ? 100.0 * document.TimingReferenceNormalMs / document.NormalDelayMs : 100;
            entry.DurationMs = duration; entry.Notes = notes.Count; entry.HasMetadata = true; entry.LastError = "";
            if (entry.Kind == "Партия") entry.Kind = document.MidiEvents.Count > 0 ? "MIDI" : "Ноты";
        }
        private PlaylistIndex ReadIndex()
        {
            if (!File.Exists(indexPath) && !File.Exists(indexPath + ".bak")) return new PlaylistIndex();
            Exception failure = null;
            foreach (string path in new[] { indexPath, indexPath + ".bak" })
            {
                if (!File.Exists(path)) continue;
                try
                {
                    if (new FileInfo(path).Length > MaximumIndexBytes) throw new InvalidDataException("Слишком большой индекс плейлиста.");
                    string json = File.ReadAllText(path, Encoding.UTF8);
                    var fields = Serializer().DeserializeObject(json) as Dictionary<string, object>;
                    if (fields == null || new[] { "Version", "Entries", "LegacyImported", "Repeat", "Shuffle" }.Any(key => !fields.ContainsKey(key)))
                        throw new InvalidDataException("В индексе плейлиста отсутствует обязательное поле.");
                    var value = Serializer().Deserialize<PlaylistIndex>(json);
                    if (value != null && value.ExtendedTrash3130 != null)
                    {
                        if (value.Trash == null) value.Trash = new List<PlaylistRemovedEntry>();
                        if (value.Trash.Count > MaximumEntries || value.ExtendedTrash3130.Count > MaximumEntries - value.Trash.Count)
                            throw new InvalidDataException("Повреждена расширенная история удаления библиотеки.");
                        value.Trash.AddRange(value.ExtendedTrash3130);
                        value.ExtendedTrash3130 = null;
                    }
                    Validate(value);
                    if (path != indexPath)
                    {
                        recoveredFromBackup = true;
                        Warning = "Плейлист восстановлен из резервной копии. Проверьте последние изменения.";
                    }
                    return value;
                }
                catch (Exception error) when (error is IOException || error is InvalidDataException || error is ArgumentException || error is InvalidOperationException
                    || error is FormatException || error is OverflowException)
                { failure = error; }
            }
            throw new IOException("Не удалось прочитать плейлист и его резервную копию. Исходные файлы сохранены.", failure);
        }
        private static void Validate(PlaylistIndex value)
        {
            if (value == null || value.Version != 1 || value.Entries == null || value.Entries.Count > MaximumEntries)
                throw new InvalidDataException("Неизвестный формат плейлиста.");
            if (value.Trash == null) value.Trash = new List<PlaylistRemovedEntry>();
            if (value.Trash.Count > MaximumEntries || value.Trash.Any(item => item == null || item.Entry == null
                || item.Position < 0 || item.Position >= MaximumEntries || string.IsNullOrEmpty(item.BatchId)
                || item.BatchId.Length != 32 || !item.BatchId.All(Uri.IsHexDigit) || item.RemovedAtUtc == default(DateTime)
                || (item.BeforeId ?? "").Length > 32 || (item.AfterId ?? "").Length > 32))
                throw new InvalidDataException("Повреждена корзина библиотеки.");
            // Reuse exactly the same entry validation for retained deleted songs.
            if (value.Trash.Count > 0) Validate(new PlaylistIndex { Entries = value.Trash.Select(item => item.Entry).ToList() });
            var ids = new HashSet<string>(StringComparer.OrdinalIgnoreCase); PlaylistRepeatMode repeat;
            if (!Enum.TryParse(value.Repeat, out repeat) || !Enum.IsDefined(typeof(PlaylistRepeatMode), repeat)) value.Repeat = "None";
            foreach (var entry in value.Entries)
                if (entry == null || string.IsNullOrEmpty(entry.Id) || entry.Id.Length != 32 || !entry.Id.All(Uri.IsHexDigit)
                    || !ids.Add(entry.Id) || !SafeName(entry.FileName) || entry.FileName != entry.Id + ".autoplay"
                    || string.IsNullOrWhiteSpace(entry.Title) || entry.Title.Length > 512 || (entry.Source ?? "").Length > 8192
                    || (entry.Kind ?? "").Length > 64 || (entry.LastError ?? "").Length > 2048
                    || string.IsNullOrEmpty(entry.ContentHash) || entry.ContentHash.Length != 64 || !entry.ContentHash.All(Uri.IsHexDigit)
                    || !string.IsNullOrEmpty(entry.OriginalMidiSha256) && (entry.OriginalMidiSha256.Length != 64 || !entry.OriginalMidiSha256.All(Uri.IsHexDigit))
                    || double.IsNaN(entry.DurationMs) || double.IsInfinity(entry.DurationMs) || entry.DurationMs < 0
                    || entry.DurationMs > 24 * 60 * 60 * 1000 * 1000L || entry.Notes < 0 || entry.MetadataVersion < 0 || entry.MetadataVersion > 2
                    || (entry.Tags ?? new string[0]).Length > 24 || (entry.Tags ?? new string[0]).Any(t => string.IsNullOrWhiteSpace(t) || t.Length > 40)
                    || entry.VerifiedInGame && entry.VerifiedAtUtc == default(DateTime)
                    || double.IsNaN(entry.TempoPercent) || double.IsInfinity(entry.TempoPercent) || entry.TempoPercent <= 0 || (entry.ExecutionProfileName ?? "").Length > 120)
                    throw new InvalidDataException("Повреждённая запись плейлиста.");
        }
        private void Persist()
        {
            Validate(state);
            // One atomic index transaction retains the full newest deletion.
            // A rollback client can still read every active row; when the undo
            // history exceeds its limit, it sees no misleading partial group.
            var stored = new PlaylistIndex { Version = state.Version, LegacyImported = state.LegacyImported,
                Entries = state.Entries, Repeat = state.Repeat, Shuffle = state.Shuffle,
                Trash = state.Trash.Count <= 1000 ? state.Trash : new List<PlaylistRemovedEntry>(),
                ExtendedTrash3130 = state.Trash.Count > 1000 ? state.Trash : null };
            byte[] data = new UTF8Encoding(false).GetBytes(Serializer().Serialize(stored));
            if (data.Length > MaximumIndexBytes) throw new IOException("Слишком большой индекс плейлиста.");
            PublishedState committed = CaptureState();
            string temp = indexPath + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                beforeIndexWrite?.Invoke();
                using (var stream = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                { stream.Write(data, 0, data.Length); stream.Flush(true); }
                if (File.Exists(indexPath)) File.Replace(temp, indexPath, recoveredFromBackup ? null : indexPath + ".bak", true);
                else File.Move(temp, indexPath);
                recoveredFromBackup = false;
                Volatile.Write(ref published, committed);
            }
            finally { if (File.Exists(temp)) File.Delete(temp); }
        }
        private void PublishCommittedState()
        {
            Volatile.Write(ref published, CaptureState());
        }
        private PublishedState CaptureState()
        {
            return new PublishedState {
                Entries = state.Entries.Select(e => e.Copy()).ToArray(), Repeat = state.Repeat,
                Shuffle = state.Shuffle, CanUndo = state.Trash.Count > 0,
                UndoBatches = new HashSet<string>(state.Trash.Select(item => item.BatchId), StringComparer.Ordinal)
            };
        }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumIndexBytes, RecursionLimit = 16 }; }
        private static string CleanTitle(string title)
        {
            string result = string.IsNullOrWhiteSpace(title) ? "Без названия" : title.Trim();
            return result.Length <= 512 ? result : result.Substring(0, 512);
        }
        private static bool SafeName(string name)
        { return !string.IsNullOrEmpty(name) && name == Path.GetFileName(name) && name.IndexOfAny(new[] { '/', '\\', ':' }) < 0 && !name.StartsWith(".", StringComparison.Ordinal); }
        internal static string HashFile(string path)
        {
            using (var hash = SHA256.Create()) using (var stream = File.OpenRead(path))
                return BitConverter.ToString(hash.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
        }
        private static void CopyAtomic(string source, string target)
        {
            string temp = target + ".tmp";
            try
            {
                using (var input = File.OpenRead(source)) using (var output = new FileStream(temp, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                { input.CopyTo(output); output.Flush(true); }
                File.Move(temp, target);
            }
            finally { if (File.Exists(temp)) File.Delete(temp); }
        }
    }
}
