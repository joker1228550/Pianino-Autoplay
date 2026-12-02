using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Maintenance of application-owned, immutable runtime components. Never
    // searches a user's music folders or treats an engine as obsolete merely
    // because another engine is selected. Basic Pitch remains a supported mode.
    internal static class RecognitionRuntimeMaintenance3176
    {
        internal const string CategoryId = "recognition-obsolete-runtime";
        private const string TorchHash = "81531d4d5ca74163dc9574b87396531e546a60cceb6253303c7db6a21e867fdf";
        private const int MaximumEntries = 50000;
        internal sealed class Definition
        {
            internal string Hash;
            internal RecognitionManifest3170 Manifest;
            internal string Name { get { return Manifest.id + "-" + Hash.Substring(0, 12); } }
        }
        internal sealed class FilePin
        {
            internal string Path, Hash;
            internal long Bytes;
            internal FilePin(string path, long bytes, string hash) { Path = path; Bytes = bytes; Hash = hash; }
        }
        internal sealed class Group
        {
            internal string Directory;
            internal Definition Replacement;
            internal readonly List<FilePin> Files = new List<FilePin>();
            internal readonly List<string> Directories = new List<string>();
        }
        internal sealed class Plan
        {
            internal readonly List<Group> Groups = new List<Group>();
            internal IEnumerable<FilePin> Files { get { return Groups.SelectMany(group => group.Files); } }
            internal int Skipped;
        }

        // Generated from the SHA-256 verified Windows CPU 2.5.1 wheel above.
        // Exact per-file hashes also protect an already installed runtime.
        internal static readonly FilePin[] BuildArchives = {
            new FilePin("torch/lib/XNNPACK.lib", 3703446L, "28394d4028a7b9c5cbff0da1867f90ab902cfe11e795e8518510d5ce4f3c65b4"),
            new FilePin("torch/lib/_C.lib", 1924L, "eccc122bd793676c2caed43028802176f6ed2b885dca837757a59dd557d78786"),
            new FilePin("torch/lib/asmjit.lib", 125788L, "b26d7de0bdcdbe0469745a72640b9991fc528c56af7297faa3ec959361e14cf1"),
            new FilePin("torch/lib/c10.lib", 753338L, "e5d1eaa90b1f1ce1d193a680433f6e0e0b17f1e440405a4339b9a91bf945b13c"),
            new FilePin("torch/lib/cpuinfo.lib", 116642L, "3101196a336f2be7828c1109e8ef99c3e661a38796212358f3fd74c9759ff76b"),
            new FilePin("torch/lib/dnnl.lib", 653548548L, "2f495e6f4260d8084767cf197298986b3dd6234b4bf9053fc117ac83bd9f196c"),
            new FilePin("torch/lib/fbgemm.lib", 1409606L, "ae577ab45b45d9957c19571823b80bb922a1d0cb50064aa8c306506615241c43"),
            new FilePin("torch/lib/fmt.lib", 1497908L, "97f04dff3f9b834b795ecc07600e7e8b86f3a1ce56933dbe507d77a0c72ec9a5"),
            new FilePin("torch/lib/kineto.lib", 21732956L, "eb08ffdbe47c39ffe2020509054ed31264abdf6eaf6e8f25a718ace7cd7e8543"),
            new FilePin("torch/lib/libprotobuf-lite.lib", 5168828L, "5972950b2b9d674d304b37524276088771e74fd104575fb51480edbebcd47459"),
            new FilePin("torch/lib/libprotobuf.lib", 37795440L, "1d68302a1a0cfde978c603625da81580e0603d7403fb3f14e61d7db4a0a47fc0"),
            new FilePin("torch/lib/libprotoc.lib", 39643582L, "5596b0d13328f61bbbf0ce39d2eef2f6eee4ca7e64ec453a1d8db560ac5fa837"),
            new FilePin("torch/lib/pthreadpool.lib", 189444L, "64db03dffa91e0060efe514c26c3aba9818955e10da44f5f9a1c6d35187caf11"),
            new FilePin("torch/lib/shm.lib", 3790L, "56a59d84932f43bc96938260f808b997c81ac05403b9986d520af31b5000fa42"),
            new FilePin("torch/lib/sleef.lib", 8862502L, "0321dbdf1f37ee5f2f20d8bfb751a7f52be2dc3a83d0ecdbb25700a6c8b1105c"),
            new FilePin("torch/lib/torch.lib", 1832L, "af53929f816d545ac85d6df865667be6f419371da65659317722059ed6c6c677"),
            new FilePin("torch/lib/torch_cpu.lib", 28452306L, "e40d287589e705475ed6e95fc5d671e0ef41898651c2966f8f0602b34149ab8c"),
            new FilePin("torch/lib/torch_python.lib", 219498L, "5ffc63b99792c0ce58d4a79a42dfe1806a396b717f9c5ed7c51fbc3e45026738"),
        };

        internal static Definition[] Definitions()
        {
            var assembly = typeof(RecognitionRuntimeMaintenance3176).Assembly;
            return new[] { "dependencies.lock.json", "advanced-runtime.lock.json", "youtube-tools.lock.json" }.Select(name =>
            {
                using (var stream = assembly.GetManifestResourceStream("Pianino.Recognition." + name))
                using (var output = new MemoryStream())
                {
                    if (stream == null) throw new InvalidDataException("Нет встроенного списка компонентов.");
                    stream.CopyTo(output); byte[] bytes = output.ToArray();
                    if (bytes.Length > 256 * 1024) throw new InvalidDataException("Слишком большой список компонентов.");
                    return new Definition { Hash = OriginalMidiArchive.Hash(bytes),
                        Manifest = new JavaScriptSerializer().Deserialize<RecognitionManifest3170>(Encoding.UTF8.GetString(bytes)) };
                }
            }).ToArray();
        }

        internal static Plan Inspect(WorkspaceStoragePaths paths, CancellationToken token)
        { return Inspect(paths, Definitions(), token); }

        internal static Plan Inspect(WorkspaceStoragePaths paths, Definition[] definitions, CancellationToken token)
        {
            var result = new Plan(); token.ThrowIfCancellationRequested();
            string root = SongRecognitionFiles3170.SafePath(paths.Recognition, "runtime");
            if (!Directory.Exists(Io(root))) return result;
            bool retire = CanRetire(paths);
            string[] installed = Directory.EnumerateDirectories(Io(root)).Take(65).Select(LongPathFileSystem312.FullPath).ToArray();
            if (installed.Length > 64) { result.Skipped++; return result; }
            foreach (var definition in definitions)
            {
                token.ThrowIfCancellationRequested();
                string current = SongRecognitionFiles3170.SafePath(root, definition.Name);
                if (!Marker(current, definition.Hash)) continue;
                var compact = new Group();
                var torch = definition.Manifest.packages.SingleOrDefault(package => package.id == "torch-2.5.1-cpu");
                if (torch != null && torch.sha256 == TorchHash && torch.bytes == 205462169
                    && torch.archive == "zip" && torch.zipTarget == "Lib/site-packages")
                    foreach (var pin in BuildArchives)
                    {
                        string file = SongRecognitionFiles3170.SafePath(current, "Lib/site-packages/" + pin.Path);
                        if (Matches(file, pin.Bytes, pin.Hash, token)) compact.Files.Add(new FilePin(file, pin.Bytes, pin.Hash));
                    }
                // A successfully committed installation has no use for its
                // downloaded archive. A name alone never authorizes removal.
                string download = SongRecognitionFiles3170.SafePath(current, "package.download");
                foreach (var package in definition.Manifest.packages)
                    if (Matches(download, package.bytes, package.sha256, token))
                    { compact.Files.Add(new FilePin(download, package.bytes, package.sha256)); break; }
                if (compact.Files.Count > 0) result.Groups.Add(compact);
                if (!retire) continue;
                bool replacementVerified = false;
                foreach (string previous in installed)
                {
                    token.ThrowIfCancellationRequested();
                    if (Same(previous, current) || !PreviousName(previous, definition)) continue;
                    try
                    {
                        if (!replacementVerified)
                        {
                            if (!SongRecognitionRuntime3170.IsInstalledForMaintenance3176(current, definition.Hash, definition.Manifest)) break;
                            replacementVerified = true;
                        }
                        var group = Duplicate(previous, current, definition, token);
                        if (group != null) result.Groups.Add(group); else result.Skipped++;
                    }
                    catch (Exception error) when (FileError(error)) { result.Skipped++; }
                }
            }
            return result;
        }

        internal static StorageCleanupResult Clean(WorkspaceStoragePaths paths, CancellationToken token)
        { return CleanCore(paths, Definitions(), token, null); }

        // Synthetic fixtures use their own immutable definitions and inject I/O
        // faults here. Production always supplies the embedded definitions.
        internal static StorageCleanupResult CleanCore(WorkspaceStoragePaths paths, Definition[] definitions,
            CancellationToken token, Action<string> beforeDelete)
        {
            var result = new StorageCleanupResult();
            try
            {
                token.ThrowIfCancellationRequested();
                string root = SongRecognitionFiles3170.SafePath(paths.Recognition, "runtime");
                if (!Directory.Exists(Io(root))) return result;
                string cache = SongRecognitionFiles3170.SafePath(paths.CacheProfile, "song-recognition");
                // An absent lock directory is created before taking its lease,
                // so a simultaneously starting worker cannot bypass this lock.
                ApplicationCacheStorage311.EnsureDirectory(cache);
                IDisposable lease; string reason;
                if (!ApplicationCacheStorage311.TryAcquireCleanupLease(cache, out lease, out reason))
                { result.InUse++; return result; }
                using (lease)
                {
                    string lockPath = SongRecognitionFiles3170.SafePath(root, "installation.lock");
                    FileStream installation;
                    try { installation = new FileStream(Io(lockPath), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None); }
                    catch (IOException) { result.InUse++; return result; }
                    using (installation)
                    {
                        var plan = Inspect(paths, definitions, token); result.Skipped += plan.Skipped;
                        foreach (var group in plan.Groups)
                        {
                            token.ThrowIfCancellationRequested();
                            if (group.Directory != null && (!CanRetire(paths)
                                || !SongRecognitionRuntime3170.IsInstalledForMaintenance3176(
                                    SongRecognitionFiles3170.SafePath(root, group.Replacement.Name), group.Replacement.Hash, group.Replacement.Manifest)
                                || RuntimeInUse(group.Directory)))
                            { result.InUse++; continue; }
                            bool complete = true;
                            // Keep the ownership marker until every other file
                            // has gone. A partial failure is safely retryable.
                            foreach (var file in group.Files.OrderBy(file => Path.GetFileName(file.Path) == "complete.sha256" ? 1 : 0))
                            {
                                token.ThrowIfCancellationRequested();
                                try
                                {
                                    beforeDelete?.Invoke(file.Path);
                                    if (!Matches(file.Path, file.Bytes, file.Hash, token))
                                        throw new IOException("Компонент изменился после проверки.");
                                    File.Delete(Io(file.Path));
                                    if (File.Exists(Io(file.Path))) throw new IOException("Файл остался после удаления.");
                                    result.Files++; result.Bytes = checked(result.Bytes + file.Bytes);
                                }
                                catch (Exception error) when (FileError(error))
                                { result.Skipped++; complete = false; break; }
                            }
                            if (complete && group.Directory != null)
                                foreach (string directory in group.Directories.OrderByDescending(path => path.Length))
                                {
                                    token.ThrowIfCancellationRequested();
                                    try
                                    {
                                        if (ApplicationCacheStorage311.HasReparseAncestor(directory)) throw new IOException("Папка стала ссылкой.");
                                        Directory.Delete(Io(directory), false);
                                    }
                                    catch (Exception error) when (FileError(error)) { result.Skipped++; }
                                }
                        }
                    }
                }
            }
            catch (OperationCanceledException) { result.Cancelled = true; }
            catch (Exception error) when (FileError(error))
            { result.Skipped++; result.Errors = new[] { "Часть компонентов сохранена: расположение недоступно или изменилось." }; }
            return result;
        }

        private static Group Duplicate(string previous, string current, Definition replacement, CancellationToken token)
        {
            if (ApplicationCacheStorage311.HasReparseAncestor(previous)) return null;
            var group = new Group { Directory = previous, Replacement = replacement };
            var pending = new Stack<string>(); pending.Push(previous); int count = 0;
            while (pending.Count > 0)
            {
                token.ThrowIfCancellationRequested(); string directory = pending.Pop(); group.Directories.Add(directory);
                foreach (string raw in Directory.EnumerateFileSystemEntries(Io(directory)))
                {
                    if (++count > MaximumEntries) return null;
                    token.ThrowIfCancellationRequested(); string file = LongPathFileSystem312.FullPath(raw);
                    if (ApplicationCacheStorage311.HasReparseAncestor(file)) return null;
                    string relative = file.Substring(previous.Length + 1).Replace('\\', '/');
                    string counterpart = SongRecognitionFiles3170.SafePath(current, relative);
                    if ((File.GetAttributes(Io(file)) & FileAttributes.Directory) != 0)
                    {
                        if (!Directory.Exists(Io(counterpart))) return null;
                        pending.Push(file); continue;
                    }
                    long bytes = new FileInfo(Io(file)).Length;
                    if (bytes > 1024L * 1024 * 1024) return null;
                    string hash = Hash(file, token);
                    bool marker = relative == "complete.sha256";
                    bool archive = BuildArchives.Any(pin => "Lib/site-packages/" + pin.Path == relative && pin.Bytes == bytes && pin.Hash == hash);
                    // User documents cannot become cleanup targets even if they
                    // were accidentally copied into both runtime directories.
                    if (Regex.IsMatch(relative, @"\.(?:mid|midi|autoplay|mp3|flac|ogg|m4a|mp4)$", RegexOptions.IgnoreCase)
                        || relative.EndsWith(".wav", StringComparison.OrdinalIgnoreCase)
                            && !relative.StartsWith("Lib/site-packages/scipy/io/tests/data/", StringComparison.Ordinal)) return null;
                    if (!marker && !archive && !Matches(counterpart, bytes, hash, token)
                        && !PythonCache(file, counterpart, bytes, token)) return null;
                    group.Files.Add(new FilePin(file, bytes, hash));
                }
            }
            return group.Files.Any(file => Path.GetFileName(file.Path) == "complete.sha256") ? group : null;
        }

        private static bool PythonCache(string file, string counterpart, long bytes, CancellationToken token)
        {
            if (bytes > 16 * 1024 * 1024 || Path.GetFileName(Path.GetDirectoryName(file)) != "__pycache__") return false;
            var match = Regex.Match(Path.GetFileName(file), @"^([A-Za-z0-9_]+)\.cpython-311(?:\.opt-[12])?\.pyc$");
            if (!match.Success) return false;
            string source = Path.Combine(Path.GetDirectoryName(Path.GetDirectoryName(file)), match.Groups[1].Value + ".py");
            string current = Path.Combine(Path.GetDirectoryName(Path.GetDirectoryName(counterpart)), match.Groups[1].Value + ".py");
            if (ApplicationCacheStorage311.HasReparseAncestor(source) || !File.Exists(Io(source))) return false;
            return Matches(current, new FileInfo(Io(source)).Length, Hash(source, token), token);
        }

        private static bool PreviousName(string directory, Definition current)
        {
            string name = Path.GetFileName(directory);
            string prefix = current.Manifest.id.StartsWith("youtube-win-x64-", StringComparison.Ordinal)
                ? @"youtube-win-x64-[0-9]{4}-[0-9]{2}-[0-9]{2}" : Regex.Escape(current.Manifest.id);
            var match = Regex.Match(name, "^" + prefix + "-([0-9a-f]{12})$");
            if (!match.Success || name == current.Name) return false;
            string marker = Path.Combine(directory, "complete.sha256");
            if (ApplicationCacheStorage311.HasReparseAncestor(marker) || !File.Exists(Io(marker)) || new FileInfo(Io(marker)).Length != 64) return false;
            string hash = File.ReadAllText(Io(marker), Encoding.ASCII);
            return OriginalMidiArchive.IsValidHash(hash) && hash.StartsWith(match.Groups[1].Value, StringComparison.Ordinal) && hash != current.Hash;
        }

        private static bool CanRetire(WorkspaceStoragePaths paths)
        {
            try
            {
                string queue = SongRecognitionFiles3170.SafePath(paths.Recognition, "queue.json");
                var completed = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                if (File.Exists(Io(queue)))
                {
                    if (new FileInfo(Io(queue)).Length > 4 * 1024 * 1024) return false;
                    string json = File.ReadAllText(Io(queue), Encoding.UTF8);
                    var serializer = new JavaScriptSerializer { MaxJsonLength = 4 * 1024 * 1024 };
                    // Some serializers accept a truncated empty object and use
                    // property initializers. Missing fields are not an empty queue.
                    var fields = serializer.DeserializeObject(json) as Dictionary<string, object>;
                    if (fields == null || !fields.ContainsKey("Version") || !fields.ContainsKey("Jobs")
                        || !json.TrimEnd().EndsWith("}", StringComparison.Ordinal)) return false;
                    var state = serializer.Deserialize<SongRecognitionQueueData3170>(json);
                    if (state == null || state.Version != 1 || state.Jobs == null || state.Jobs.Count > 128) return false;
                    foreach (var job in state.Jobs)
                    {
                        if (job == null || !SongRecognitionSource3170.IsJobId(job.Id) || !completed.Add(job.Id)
                            || job.State != SongRecognitionState3170.Ready && job.State != SongRecognitionState3170.NoNotes) return false;
                    }
                }
                else if (File.Exists(Io(queue + ".bak")) || Directory.Exists(Io(Path.Combine(paths.Recognition, "jobs")))) return false;
                string cache = SongRecognitionFiles3170.SafePath(paths.CacheProfile, "song-recognition");
                if (Directory.Exists(Io(cache)))
                    foreach (string path in Directory.EnumerateDirectories(Io(cache)))
                        if (ApplicationCacheStorage311.HasReparseAncestor(path) || !completed.Contains(Path.GetFileName(path))) return false;
                return true;
            }
            catch (Exception error) when (FileError(error)) { return false; }
        }

        private static bool RuntimeInUse(string directory)
        {
            foreach (string name in new[] { "python.exe", "pythonw.exe", "yt-dlp.exe", "deno/deno.exe" })
            {
                string file = SongRecognitionFiles3170.SafePath(directory, name);
                if (!File.Exists(Io(file))) continue;
                try { using (new FileStream(Io(file), FileMode.Open, FileAccess.Read, FileShare.None)) { } }
                catch (IOException) { return true; } catch (UnauthorizedAccessException) { return true; }
            }
            return false;
        }
        private static bool Marker(string directory, string hash)
        {
            string marker = Path.Combine(directory, "complete.sha256");
            return !ApplicationCacheStorage311.HasReparseAncestor(marker) && File.Exists(Io(marker))
                && new FileInfo(Io(marker)).Length == 64 && File.ReadAllText(Io(marker), Encoding.ASCII) == hash;
        }
        private static bool Matches(string path, long bytes, string hash, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            return !ApplicationCacheStorage311.HasReparseAncestor(path) && File.Exists(Io(path))
                && new FileInfo(Io(path)).Length == bytes && Hash(path, token) == hash;
        }
        private static string Hash(string path, CancellationToken token)
        {
            if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Компонент является ссылкой.");
            using (var stream = new FileStream(Io(path), FileMode.Open, FileAccess.Read, FileShare.Read))
            using (var hash = SHA256.Create())
            {
                var buffer = new byte[65536]; int read;
                while ((read = stream.Read(buffer, 0, buffer.Length)) != 0)
                { token.ThrowIfCancellationRequested(); hash.TransformBlock(buffer, 0, read, buffer, 0); }
                hash.TransformFinalBlock(new byte[0], 0, 0);
                return BitConverter.ToString(hash.Hash).Replace("-", "").ToLowerInvariant();
            }
        }
        private static string Io(string path) { return LongPathFileSystem312.ForIo(path); }
        private static bool Same(string a, string b) { return string.Equals(a, b, StringComparison.OrdinalIgnoreCase); }
        private static bool FileError(Exception error)
        { return error is IOException || error is InvalidDataException || error is UnauthorizedAccessException
                || error is ArgumentException || error is InvalidOperationException || error is NotSupportedException; }
    }
}
