using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class RecognitionPackage3170
    {
        public string id { get; set; }
        public string url { get; set; }
        public string sha256 { get; set; }
        public long bytes { get; set; }
        public long maxBytes { get; set; }
        public string archive { get; set; }
        public string zipTarget { get; set; }
        public string fileTarget { get; set; }
        public long? maxExpandedBytes { get; set; }
        public long? maxEntryBytes { get; set; }
    }
    internal sealed class RecognitionManifest3170
    {
        public int schemaVersion { get; set; }
        public string id { get; set; }
        public string pthFile { get; set; }
        public string pthContents { get; set; }
        public string modelRelativePath { get; set; }
        public string ffmpegRelativePath { get; set; }
        public List<RecognitionPackage3170> packages { get; set; }
    }
    internal sealed class RecognitionRuntimePaths3170
    { internal string Directory, Python, Model, Ffmpeg, YouTube, Deno; }

    internal sealed class SongRecognitionRuntime3170
    {
        internal const long DefaultMaximumExpandedBytes = 1024L * 1024 * 1024;
        internal const long DefaultMaximumEntryBytes = 512L * 1024 * 1024;
        private const long MaximumDeclaredExpandedBytes = 2L * 1024 * 1024 * 1024;
        private const long MaximumDeclaredEntryBytes = 1024L * 1024 * 1024;
        private readonly string root, workerDirectory;
        internal SongRecognitionRuntime3170(string profileRoot, string workerDirectory)
        { root = Path.Combine(profileRoot, "runtime"); this.workerDirectory = workerDirectory; }
        internal void Invalidate(string directory)
        {
            string expected = SongRecognitionFiles3170.SafePath(root, Path.GetFileName(directory));
            if (!string.Equals(Path.GetFullPath(directory), expected, StringComparison.OrdinalIgnoreCase)) throw new IOException("Некорректная папка компонентов.");
            string marker = LongPathFileSystem312.ForIo(Path.Combine(expected, "complete.sha256"));
            if (File.Exists(marker)) File.Delete(marker);
        }
        internal async Task<RecognitionRuntimePaths3170> EnsureAsync(bool youtube, Action<string, int?> progress, CancellationToken token)
        {
            return await EnsureForEngineAsync(SongRecognitionEngines3171.BasicPitch, youtube, progress, token).ConfigureAwait(false);
        }
        internal async Task<RecognitionRuntimePaths3170> EnsureForEngineAsync(string engine, bool youtube, Action<string, int?> progress, CancellationToken token)
        {
            if (Environment.OSVersion.Platform != PlatformID.Win32NT || !Environment.Is64BitOperatingSystem)
                throw new PlatformNotSupportedException("Для модуля распознавания требуется Windows 10/11 x64.");
            string manifestPath = Path.Combine(workerDirectory, SongRecognitionEngines3171.ManifestFile(engine));
            RecognitionManifest3170 manifest = ReadManifest(manifestPath);
            string directory = await InstallAsync(manifestPath, manifest, progress, token).ConfigureAwait(false);
            var result = new RecognitionRuntimePaths3170 { Directory = directory,
                Python = Path.Combine(directory, "python.exe"), Model = SongRecognitionFiles3170.SafePath(directory, manifest.modelRelativePath),
                Ffmpeg = SongRecognitionFiles3170.SafePath(directory, manifest.ffmpegRelativePath) };
            if (youtube)
            {
                string toolsPath = Path.Combine(workerDirectory, "youtube-tools.lock.json");
                string tools = await InstallAsync(toolsPath, ReadManifest(toolsPath), progress, token).ConfigureAwait(false);
                result.YouTube = Path.Combine(tools, "yt-dlp.exe"); result.Deno = Path.Combine(tools, "deno", "deno.exe");
            }
            return result;
        }
        private async Task<string> InstallAsync(string manifestPath, RecognitionManifest3170 manifest, Action<string, int?> progress, CancellationToken token)
        {
            string identity = SongRecognitionFiles3170.HashFile(manifestPath), name = manifest.id + "-" + identity.Substring(0, 12);
            string target = SongRecognitionFiles3170.SafePath(root, name);
            if (Installed(target, identity, manifest)) return target;
            ApplicationCacheStorage311.EnsureDirectory(root);
            string lockPath = Path.Combine(root, "installation.lock");
            using (var exclusive = await AcquireInstallLockAsync(lockPath, token).ConfigureAwait(false))
            {
                if (Installed(target, identity, manifest)) return target;
                string stagingName = "install-" + Guid.NewGuid().ToString("N");
                string staging = Path.Combine(root, stagingName); Directory.CreateDirectory(LongPathFileSystem312.ForIo(staging));
                try
                {
                    long total = manifest.packages.Sum(item => item.bytes), done = 0;
                    foreach (var package in manifest.packages)
                    {
                        token.ThrowIfCancellationRequested(); string archive = Path.Combine(staging, "package.download");
                        long previous = done;
                        await DownloadAsync(package, archive, received => progress("Подготовка компонентов распознавания", total > 0 ? (int?)(100 * (previous + received) / total) : null), token).ConfigureAwait(false);
                        if (package.archive == "zip")
                            await Task.Run(() => ExtractPackageZip3175(archive,
                                SongRecognitionFiles3170.SafePath(staging, package.zipTarget ?? "", true), package, token), token).ConfigureAwait(false);
                        else
                        {
                            string destination = SongRecognitionFiles3170.SafePath(staging, package.fileTarget);
                            Directory.CreateDirectory(LongPathFileSystem312.ForIo(Path.GetDirectoryName(destination)));
                            File.Move(LongPathFileSystem312.ForIo(archive), LongPathFileSystem312.ForIo(destination));
                        }
                        if (File.Exists(LongPathFileSystem312.ForIo(archive))) File.Delete(LongPathFileSystem312.ForIo(archive));
                        done += package.bytes; progress("Подготовка компонентов распознавания", total > 0 ? (int?)(100 * done / total) : null);
                    }
                    if (!string.IsNullOrEmpty(manifest.pthFile))
                        File.WriteAllText(LongPathFileSystem312.ForIo(SongRecognitionFiles3170.SafePath(staging, manifest.pthFile)), manifest.pthContents, new UTF8Encoding(false));
                    File.WriteAllText(LongPathFileSystem312.ForIo(Path.Combine(staging, "complete.sha256")), identity, Encoding.ASCII);
                    token.ThrowIfCancellationRequested();
                    if (Directory.Exists(LongPathFileSystem312.ForIo(target)))
                    {
                        // A failed previous installation is isolated before replacing it.
                        string brokenName = "incomplete-" + Guid.NewGuid().ToString("N");
                        Directory.Move(LongPathFileSystem312.ForIo(target), LongPathFileSystem312.ForIo(Path.Combine(root, brokenName)));
                        SongRecognitionFiles3170.TryDeleteOwnedDirectory(root, brokenName);
                    }
                    Directory.Move(LongPathFileSystem312.ForIo(staging), LongPathFileSystem312.ForIo(target));
                    return target;
                }
                finally { SongRecognitionFiles3170.TryDeleteOwnedDirectory(root, stagingName); }
            }
        }
        internal static bool IsInstalledForMaintenance3176(string directory, string hash, RecognitionManifest3170 manifest)
        { return Installed(directory, hash, manifest); }
        private static bool Installed(string directory, string hash, RecognitionManifest3170 manifest)
        {
            string marker = LongPathFileSystem312.ForIo(Path.Combine(directory, "complete.sha256"));
            if (ApplicationCacheStorage311.HasReparseAncestor(directory) || !File.Exists(marker)) return false;
            try
            {
                if (new FileInfo(marker).Length != 64 || File.ReadAllText(marker, Encoding.ASCII) != hash) return false;
                if (!string.IsNullOrEmpty(manifest.pthFile) && !File.Exists(LongPathFileSystem312.ForIo(Path.Combine(directory, "python.exe")))) return false;
                if (!string.IsNullOrEmpty(manifest.pthFile) && (!File.Exists(LongPathFileSystem312.ForIo(SongRecognitionFiles3170.SafePath(directory, manifest.pthFile)))
                    || File.ReadAllText(LongPathFileSystem312.ForIo(SongRecognitionFiles3170.SafePath(directory, manifest.pthFile)), Encoding.UTF8) != manifest.pthContents)) return false;
                if (!string.IsNullOrEmpty(manifest.ffmpegRelativePath) && !File.Exists(LongPathFileSystem312.ForIo(SongRecognitionFiles3170.SafePath(directory, manifest.ffmpegRelativePath)))) return false;
                foreach (var file in manifest.packages.Where(item => item.archive == "file"))
                {
                    string path = LongPathFileSystem312.ForIo(SongRecognitionFiles3170.SafePath(directory, file.fileTarget));
                    if (!File.Exists(path) || new FileInfo(path).Length != file.bytes || SongRecognitionFiles3170.HashFile(path) != file.sha256) return false;
                }
                // The marker describes a completed extraction, but the executable
                // can later disappear. Unlike the core runtime, YouTube's ZIP has
                // no separate probe that would invalidate this fast path on retry.
                foreach (var tool in manifest.packages.Where(item => item.archive == "zip"
                    && item.id != null && item.id.StartsWith("deno-", StringComparison.Ordinal)))
                {
                    string toolDirectory = SongRecognitionFiles3170.SafePath(directory, tool.zipTarget ?? "", true);
                    string executable = LongPathFileSystem312.ForIo(SongRecognitionFiles3170.SafePath(toolDirectory, "deno.exe"));
                    if (!File.Exists(executable) || new FileInfo(executable).Length == 0) return false;
                }
                return true;
            }
            catch (IOException) { return false; } catch (UnauthorizedAccessException) { return false; }
        }
        internal static RecognitionManifest3170 ReadManifest(string path)
        {
            path = LongPathFileSystem312.ForIo(path);
            if (!File.Exists(path) || new FileInfo(path).Length > 256 * 1024) throw new InvalidDataException("Не найден список компонентов распознавания. Переустановите обновление приложения.");
            var manifest = new JavaScriptSerializer { MaxJsonLength = 256 * 1024 }.Deserialize<RecognitionManifest3170>(File.ReadAllText(path, Encoding.UTF8));
            if (manifest == null || manifest.schemaVersion != 1 || manifest.packages == null || manifest.packages.Count == 0 || manifest.packages.Count > 32
                || string.IsNullOrEmpty(manifest.id) || !System.Text.RegularExpressions.Regex.IsMatch(manifest.id, "^[a-z0-9-]{1,80}$"))
                throw new InvalidDataException("Некорректный список компонентов распознавания.");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var item in manifest.packages)
            {
                Uri address;
                if (item == null || string.IsNullOrEmpty(item.id) || !ids.Add(item.id) || !Uri.TryCreate(item.url, UriKind.Absolute, out address)
                    || address.Scheme != "https" || !string.IsNullOrEmpty(address.UserInfo) || !OriginalMidiArchive.IsValidHash(item.sha256)
                    || item.bytes <= 0 || item.bytes > 256L * 1024 * 1024 || item.maxBytes < item.bytes || item.maxBytes > 300L * 1024 * 1024
                    || (item.archive != "zip" && item.archive != "file")) throw new InvalidDataException("Некорректный компонент распознавания.");
                SongRecognitionFiles3170.SafePath(Path.GetTempPath(), item.archive == "zip" ? item.zipTarget ?? "" : item.fileTarget, item.archive == "zip");
                if (item.archive == "zip") ValidateExtractionBounds(item.maxExpandedBytes ?? DefaultMaximumExpandedBytes,
                    item.maxEntryBytes ?? DefaultMaximumEntryBytes);
                else if (item.maxExpandedBytes.HasValue || item.maxEntryBytes.HasValue)
                    throw new InvalidDataException("Ограничения распаковки допустимы только для ZIP-компонента.");
            }
            return manifest;
        }
        internal static async Task DownloadAsync(RecognitionPackage3170 package, string destination, Action<long> progress, CancellationToken token)
        {
            CancellationToken requested = token;
            using (var deadline = CancellationTokenSource.CreateLinkedTokenSource(requested))
            {
            deadline.CancelAfter(TimeSpan.FromMinutes(10)); token = deadline.Token;
            try
            {
            using (var client = new HttpClient(new HttpClientHandler { AllowAutoRedirect = true, UseCookies = false }) { Timeout = Timeout.InfiniteTimeSpan })
            using (var response = await client.GetAsync(package.url, HttpCompletionOption.ResponseHeadersRead, token).ConfigureAwait(false))
            using (token.Register(() => response.Dispose()))
            {
                response.EnsureSuccessStatusCode();
                if (response.RequestMessage.RequestUri.Scheme != "https") throw new InvalidDataException("Компонент перенаправлен на незащищённый адрес.");
                if (response.Content.Headers.ContentLength.HasValue && response.Content.Headers.ContentLength.Value > package.maxBytes)
                    throw new InvalidDataException("Размер компонента превышает разрешённый.");
                using (var source = await response.Content.ReadAsStreamAsync().ConfigureAwait(false))
                using (var target = new FileStream(LongPathFileSystem312.ForIo(destination), FileMode.CreateNew, FileAccess.Write, FileShare.None, 65536, true))
                {
                    byte[] buffer = new byte[65536]; long total = 0; int count; DateTime next = DateTime.MinValue;
                    while ((count = await source.ReadAsync(buffer, 0, buffer.Length, token).ConfigureAwait(false)) > 0)
                    {
                        total += count; if (total > package.maxBytes) throw new InvalidDataException("Компонент слишком большой.");
                        await target.WriteAsync(buffer, 0, count, token).ConfigureAwait(false);
                        if (DateTime.UtcNow >= next) { progress?.Invoke(total); next = DateTime.UtcNow.AddMilliseconds(250); }
                    }
                    if (total != package.bytes) throw new InvalidDataException("Компонент скачан не полностью или его размер изменился.");
                    await target.FlushAsync(token).ConfigureAwait(false);
                }
            }
            token.ThrowIfCancellationRequested();
            if (SongRecognitionFiles3170.HashFile(destination) != package.sha256) throw new InvalidDataException("Контрольная сумма компонента не совпала. Повторите загрузку.");
            }
            catch (Exception) when (deadline.IsCancellationRequested)
            {
                if (requested.IsCancellationRequested) throw new OperationCanceledException(requested);
                throw new TimeoutException("Загрузка компонента не завершилась за 10 минут. Проверьте соединение и повторите задачу.");
            }
            }
        }
        internal static void ExtractZip(string path, string destination, CancellationToken token)
        {
            ExtractZip(path, destination, token, DefaultMaximumExpandedBytes, DefaultMaximumEntryBytes);
        }
        // These are link-time archives from the exact pinned Windows CPU wheel.
        // Dettato uses its prebuilt DLLs and never builds C++ extensions. Keep
        // every DLL/PYD, Python module, header, license and model unchanged.
        // This only affects new staging directories: existing runtimes and
        // user-owned files are neither cleaned nor invalidated.
        private static readonly HashSet<string> TorchBuildArchives3175 = new HashSet<string>(StringComparer.Ordinal)
        {
            "torch/lib/XNNPACK.lib", "torch/lib/_C.lib", "torch/lib/asmjit.lib",
            "torch/lib/c10.lib", "torch/lib/cpuinfo.lib", "torch/lib/dnnl.lib",
            "torch/lib/fbgemm.lib", "torch/lib/fmt.lib", "torch/lib/kineto.lib",
            "torch/lib/libprotobuf-lite.lib", "torch/lib/libprotobuf.lib", "torch/lib/libprotoc.lib",
            "torch/lib/pthreadpool.lib", "torch/lib/shm.lib", "torch/lib/sleef.lib",
            "torch/lib/torch.lib", "torch/lib/torch_cpu.lib", "torch/lib/torch_python.lib"
        };
        internal static void ExtractPackageZip3175(string path, string destination, RecognitionPackage3170 package, CancellationToken token)
        {
            if (package == null) throw new ArgumentNullException(nameof(package));
            // InstallAsync reaches this only after DownloadAsync verified the
            // complete archive size and SHA-256. Unknown packages keep the
            // original extraction behavior, including future PyTorch versions.
            bool runtimeOnly = package.id == "torch-2.5.1-cpu" && package.archive == "zip"
                && package.zipTarget == "Lib/site-packages" && package.bytes == 205462169
                && package.sha256 == "81531d4d5ca74163dc9574b87396531e546a60cceb6253303c7db6a21e867fdf";
            ExtractZip(path, destination, token, package.maxExpandedBytes ?? DefaultMaximumExpandedBytes,
                package.maxEntryBytes ?? DefaultMaximumEntryBytes, runtimeOnly ? TorchBuildArchives3175 : null);
        }
        private static void ValidateExtractionBounds(long maximumExpandedBytes, long maximumEntryBytes)
        {
            if (maximumExpandedBytes <= 0 || maximumExpandedBytes > MaximumDeclaredExpandedBytes
                || maximumEntryBytes <= 0 || maximumEntryBytes > MaximumDeclaredEntryBytes || maximumEntryBytes > maximumExpandedBytes)
                throw new InvalidDataException("Некорректные ограничения распаковки компонента.");
        }
        internal static void ExtractZip(string path, string destination, CancellationToken token, long maximumExpandedBytes, long maximumEntryBytes)
        {
            ExtractZip(path, destination, token, maximumExpandedBytes, maximumEntryBytes, null);
        }
        private static void ExtractZip(string path, string destination, CancellationToken token, long maximumExpandedBytes, long maximumEntryBytes,
            HashSet<string> omittedBuildArchives)
        {
            // Optional larger bounds are declared by the exact embedded package
            // manifest. All pre-existing callers retain their original limits.
            ValidateExtractionBounds(maximumExpandedBytes, maximumEntryBytes);
            ApplicationCacheStorage311.EnsureDirectory(destination);
            // Logical paths remain normalized and checked for traversal/reparse
            // points. The existing Windows I/O adapter adds the extended prefix
            // only at the filesystem boundary, including deep wheel members.
            using (var archive = ZipFile.OpenRead(LongPathFileSystem312.ForIo(path)))
            {
                if (archive.Entries.Count > 50000) throw new InvalidDataException("Слишком много файлов в компоненте.");
                long total = 0; var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (var entry in archive.Entries)
                {
                    token.ThrowIfCancellationRequested(); string name = entry.FullName.Replace('\\', '/');
                    if ((entry.ExternalAttributes >> 16 & 0xf000) == 0xa000) throw new InvalidDataException("Ссылки в компонентах не поддерживаются.");
                    string output = SongRecognitionFiles3170.SafePath(destination, name.TrimEnd('/'));
                    if (!names.Add(output)) throw new InvalidDataException("Повторяющийся путь в компоненте.");
                    if (name.EndsWith("/", StringComparison.Ordinal)) { Directory.CreateDirectory(LongPathFileSystem312.ForIo(output)); continue; }
                    total = checked(total + entry.Length);
                    if (total > maximumExpandedBytes || entry.Length > maximumEntryBytes) throw new InvalidDataException("Распакованный компонент слишком большой.");
                    // Validate omitted members too: their paths, duplicates,
                    // links and declared expansion still count toward limits.
                    if (omittedBuildArchives != null && omittedBuildArchives.Contains(name)) continue;
                    Directory.CreateDirectory(LongPathFileSystem312.ForIo(Path.GetDirectoryName(output)));
                    using (var input = entry.Open()) using (var file = new FileStream(LongPathFileSystem312.ForIo(output), FileMode.Create, FileAccess.Write, FileShare.None))
                    {
                        byte[] buffer = new byte[65536]; long copied = 0; int count;
                        while ((count = input.Read(buffer, 0, buffer.Length)) > 0)
                        { token.ThrowIfCancellationRequested(); copied += count; if (copied > entry.Length) throw new InvalidDataException("Некорректная длина файла компонента."); file.Write(buffer, 0, count); }
                        if (copied != entry.Length) throw new InvalidDataException("Неполный файл компонента.");
                    }
                }
            }
        }
        private static async Task<FileStream> AcquireInstallLockAsync(string path, CancellationToken token)
        {
            DateTime deadline = DateTime.UtcNow.AddMinutes(15);
            while (true)
            {
                token.ThrowIfCancellationRequested();
                if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Папка компонентов является ссылкой.");
                try { return new FileStream(LongPathFileSystem312.ForIo(path), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None); }
                catch (IOException) { if (DateTime.UtcNow >= deadline) throw new IOException("Компоненты устанавливаются другим экземпляром приложения. Повторите позже."); }
                await Task.Delay(250, token).ConfigureAwait(false);
            }
        }
    }

    internal static class SongRecognitionFiles3170
    {
        internal static string SafePath(string root, string relative, bool allowRoot = false)
        {
            if (relative == null) throw new InvalidDataException("Отсутствует путь компонента.");
            if (relative.Length == 0 && allowRoot) return LongPathFileSystem312.FullPath(root);
            string normalized = relative.Replace('\\', '/');
            if (normalized.Length == 0 || normalized.StartsWith("/", StringComparison.Ordinal) || normalized.IndexOf(':') >= 0
                || normalized.Split('/').Any(part => part.Length == 0 || part == "." || part == ".." || part.EndsWith(".", StringComparison.Ordinal) || part.EndsWith(" ", StringComparison.Ordinal)))
                throw new InvalidDataException("Недопустимый путь компонента.");
            string parent = LongPathFileSystem312.FullPath(root).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            string result = LongPathFileSystem312.FullPath(Path.Combine(parent, normalized.Replace('/', Path.DirectorySeparatorChar)));
            if (!result.StartsWith(parent + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase) || ApplicationCacheStorage311.HasReparseAncestor(result))
                throw new InvalidDataException("Компонент выходит за свою папку.");
            return result;
        }
        internal static string HashFile(string path)
        { using (var file = File.OpenRead(LongPathFileSystem312.ForIo(path))) using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(file)).Replace("-", "").ToLowerInvariant(); }
        internal static void DeleteOwnedDirectory(string root, string name)
        {
            if (string.IsNullOrEmpty(name) || !System.Text.RegularExpressions.Regex.IsMatch(name, "^[a-zA-Z0-9-]{1,120}$")) throw new IOException("Недопустимая папка задания.");
            string path = SafePath(root, name); if (!Directory.Exists(LongPathFileSystem312.ForIo(path))) return;
            DeleteTree(path);
        }
        private static void DeleteTree(string directory)
        {
            if (ApplicationCacheStorage311.HasReparseAncestor(directory)) throw new IOException("Папка содержит ссылку.");
            foreach (string file in LongPathFileSystem312.EnumerateFiles(directory))
            { if ((File.GetAttributes(LongPathFileSystem312.ForIo(file)) & FileAttributes.ReparsePoint) != 0) throw new IOException("Файл является ссылкой."); File.Delete(LongPathFileSystem312.ForIo(file)); }
            foreach (string child in LongPathFileSystem312.EnumerateDirectories(directory)) DeleteTree(child);
            Directory.Delete(LongPathFileSystem312.ForIo(directory));
        }
        internal static void TryDeleteOwnedDirectory(string root, string name)
        { try { DeleteOwnedDirectory(root, name); } catch (IOException) { } catch (UnauthorizedAccessException) { } }
    }
}
