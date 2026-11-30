using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class StoragePathMapping3174
    {
        public string SourceRoot { get; set; }
        public string TargetRelative { get; set; }
    }
    internal sealed class StorageMigrationJournal3174
    {
        public int SchemaVersion { get; set; } = 1;
        public string ApplicationDirectory { get; set; }
        public bool Completed { get; set; }
        public int CopiedFiles { get; set; }
        public int Conflicts { get; set; }
        public int RecognitionSourceReferencesVersion { get; set; }
        public string LegacyRollbackPointerSha256 { get; set; }
        public List<StoragePathMapping3174> Mappings { get; set; } = new List<StoragePathMapping3174>();
    }

    // Copies only the application's known old roots. Sources are never deleted,
    // overwritten or used as fallback write destinations. Each published file is
    // hashed before publication; an interrupted run resumes by verifying copies.
    internal static class WorkspaceMigration3174
    {
        internal const string JournalName = "storage-migration3174.json";
        private const int RecognitionSourceReferencesVersion = 1;
        private const int MaximumFiles = 100000, MaximumJsonBytes = 16 * 1024 * 1024;
        private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);
        private static readonly StringComparison Comparison = Path.DirectorySeparatorChar == '\\' ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
        private sealed class Source { internal string Root, Target, Id; }

        internal static void Prepare(WorkspaceStoragePaths paths, string localApplicationData, CancellationToken token)
        { Prepare(paths, localApplicationData, token, null); }

        internal static void Prepare(WorkspaceStoragePaths paths, string localApplicationData, CancellationToken token, Action<string> copied)
        {
            token.ThrowIfCancellationRequested();
            EnsureWritable(paths.Settings); EnsureWritable(paths.CommonProfile ?? paths.Settings);
            // Explicit external profiles are test/administrative isolation. They
            // must never import the logged-in user's ordinary Windows profile.
            if (paths.ExplicitProfile && (!Inside(paths.Application, paths.Settings)
                || !Inside(paths.Application, paths.CommonProfile ?? paths.Settings)
                || !Inside(paths.Application, paths.Playlist) || !Inside(paths.Application, paths.Browser)
                || !Inside(paths.Application, paths.Logs)))
            { CopyLegacyRollback(paths.Application, token); return; }
            string journalPath = Path.Combine(paths.Settings, JournalName);
            AssertSafe(journalPath);
            using (var lease = new FileStream(Io(Path.Combine(paths.Settings, "storage-migration3174.lock")), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                var journal = ReadJournal(journalPath);
                bool relocated = journal != null && !Same(journal.ApplicationDirectory, paths.Application);
                if (journal != null && journal.Completed && !relocated)
                {
                    // A 3.17.3 rollback followed by another update creates a new
                    // sibling backup even though the profile migration is done.
                    // Mirror that attempt once, retaining the original pointer
                    // for the still-running original helper.
                    string rollbackIdentity = LegacyRollbackPointerIdentity(paths.Application);
                    if (rollbackIdentity != null && rollbackIdentity != journal.LegacyRollbackPointerSha256)
                    {
                        CopyLegacyRollback(paths.Application, token);
                        string previousRoot = UpdatePackageService.LegacyStateRoot3174(paths.Application);
                        if (!journal.Mappings.Any(item => Same(item.SourceRoot, previousRoot)))
                            journal.Mappings.Add(new StoragePathMapping3174 { SourceRoot = previousRoot,
                                TargetRelative = Relative(paths.Application, UpdatePackageService.LocalStateRoot3174(paths.Application)) });
                        journal.LegacyRollbackPointerSha256 = rollbackIdentity;
                        WriteJournal(journalPath, journal);
                    }
                    if (journal.RecognitionSourceReferencesVersion < RecognitionSourceReferencesVersion)
                    {
                        // Completed 3.17.4 profiles need only the missed lowercase
                        // provenance field repaired. Never recopy their old data.
                        RepairRecognitionSources3175(paths, journal.Mappings, token, copied);
                        token.ThrowIfCancellationRequested();
                        journal.RecognitionSourceReferencesVersion = RecognitionSourceReferencesVersion;
                        WriteJournal(journalPath, journal);
                    }
                    if (journal.Conflicts > 0) paths.MigrationWarning = ConflictMessage(journal.Conflicts);
                    EnsurePortableMarker(paths); return;
                }
                bool hadPortableMarker = File.Exists(Io(Path.Combine(paths.Application, WorkspaceStorage.PortableMarker)));
                if (journal == null) journal = new StorageMigrationJournal3174 { ApplicationDirectory = paths.Application };
                var mappings = new List<StoragePathMapping3174>(journal.Mappings ?? new List<StoragePathMapping3174>());
                if (relocated)
                    mappings.Add(new StoragePathMapping3174 { SourceRoot = journal.ApplicationDirectory, TargetRelative = "" });
                journal.Completed = false;
                WriteJournal(journalPath, journal);

                var sources = new List<Source>();
                if (!relocated && !paths.ExplicitProfile && !hadPortableMarker)
                {
                    string legacySettings = Path.Combine(Path.GetFullPath(localApplicationData), "PianinoAutoplay");
                    string legacyPlaylist = Path.Combine(Path.GetFullPath(localApplicationData), "PianinoStudio", "playlist");
                    Add(sources, "settings", legacySettings, paths.Settings);
                    Add(sources, "playlist", legacyPlaylist, paths.Playlist);
                    string cache = Path.Combine(paths.CacheRoot, "profiles", WorkspaceStorage.CacheScope(paths.Application, legacySettings, legacyPlaylist));
                    Add(sources, "cache", cache, paths.CacheProfile);
                    // A prior app-local browser session takes precedence over the older AppData session.
                    paths.LegacyBrowser = Directory.Exists(Io(Path.Combine(cache, "WebView2")))
                        ? Path.Combine(cache, "WebView2") : Path.Combine(Path.GetFullPath(localApplicationData), "PianinoStudio", "WebView2");
                    if (!Directory.Exists(Io(paths.Browser))) Add(sources, "browser", paths.LegacyBrowser, paths.Browser);
                    Add(sources, "legacy-downloads", paths.LegacyDownloadCache, paths.DownloadCache);
                    Add(sources, "game-audio", Path.Combine(legacySettings, "workspace", "game-audio-diagnostics"), paths.GameAudioRecordings);
                }
                else if (hadPortableMarker && !paths.ExplicitProfile)
                    paths.LegacyBrowser = Path.Combine(paths.CommonProfile, "browser");
                Add(sources, "logs", Path.Combine(paths.Application, "logs"), paths.Logs);
                if (!relocated) Add(sources, "update-backups", UpdatePackageService.LegacyStateRoot3174(paths.Application), UpdatePackageService.LocalStateRoot3174(paths.Application));
                Add(sources, "portable-game-audio", Path.Combine(paths.Workspace, "game-audio-diagnostics"), paths.GameAudioRecordings);
                if (hadPortableMarker && !Directory.Exists(Io(paths.Browser)))
                    Add(sources, "portable-browser", Path.Combine(paths.CommonProfile, "browser"), paths.Browser);

                int seen = 0;
                foreach (var source in sources)
                {
                    token.ThrowIfCancellationRequested();
                    if (!Directory.Exists(Io(source.Root))) continue;
                    AssertSafe(source.Root); AssertSafe(source.Target);
                    if (Inside(source.Root, source.Target) || Inside(source.Target, source.Root))
                        throw new IOException("Папки переноса вложены друг в друга. Исходные данные сохранены.");
                    var mapping = new StoragePathMapping3174 { SourceRoot = source.Root, TargetRelative = Relative(paths.Application, source.Target) };
                    if (!mappings.Any(item => Same(item.SourceRoot, mapping.SourceRoot) && item.TargetRelative == mapping.TargetRelative)) mappings.Add(mapping);
                    journal.Mappings = mappings; WriteJournal(journalPath, journal);
                    using (AcquireExistingSourceLocks(source.Root))
                    {
                        foreach (string file in Files(source.Root, token))
                        {
                            token.ThrowIfCancellationRequested();
                            if (++seen > MaximumFiles) throw new IOException("Слишком много файлов для одного переноса. Исходные данные сохранены.");
                            string relative = Relative(source.Root, file);
                            if (IsTransientLock(Path.GetFileName(file)) || relative == JournalName || relative == "storage-migration3174.lock") continue;
                            string target = Combine(source.Target, relative);
                            bool conflict;
                            CopyVerified(file, target, Path.Combine(paths.Settings, "migration-preserved", source.Id), relative, token, out conflict);
                            if (conflict) journal.Conflicts++;
                            journal.CopiedFiles++; copied?.Invoke(relative);
                            if ((journal.CopiedFiles & 31) == 0) WriteJournal(journalPath, journal);
                        }
                    }
                }
                if (!paths.ExplicitProfile && !hadPortableMarker && !relocated
                    && Same(localApplicationData, Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)))
                    Properties.UserSettingsMigration.ImportLegacySnapshot3174(Path.Combine(paths.Settings, "settings.json"));
                RebaseOwnedReferences(paths, mappings, token, relocated);
                journal.ApplicationDirectory = paths.Application; journal.Mappings = mappings;
                journal.LegacyRollbackPointerSha256 = LegacyRollbackPointerIdentity(paths.Application);
                journal.RecognitionSourceReferencesVersion = RecognitionSourceReferencesVersion;
                journal.Completed = true; WriteJournal(journalPath, journal);
                EnsurePortableMarker(paths);
                if (journal.Conflicts > 0) paths.MigrationWarning = ConflictMessage(journal.Conflicts);
            }
        }

        private static void Add(List<Source> sources, string id, string root, string target)
        {
            if (string.IsNullOrWhiteSpace(root) || string.IsNullOrWhiteSpace(target) || Same(root, target)) return;
            sources.Add(new Source { Id = id, Root = Path.GetFullPath(root), Target = Path.GetFullPath(target) });
        }
        private static void CopyLegacyRollback(string application, CancellationToken token)
        {
            string source = UpdatePackageService.LegacyStateRoot3174(application), target = UpdatePackageService.LocalStateRoot3174(application);
            if (!Directory.Exists(Io(source))) return;
            int count = 0;
            using (AcquireExistingSourceLocks(source))
                foreach (string file in Files(source, token))
                {
                    if (++count > MaximumFiles) throw new IOException("Слишком много файлов прежнего отката.");
                    if (Path.GetFileName(file) == "update.lock") continue;
                    bool conflict; string relative = Relative(source, file);
                    CopyVerified(file, Combine(target, relative), Path.Combine(application, "UserData", "migration-preserved", "update-backups"), relative, token, out conflict);
                }
        }
        private static string LegacyRollbackPointerIdentity(string application)
        {
            string pointer = Path.Combine(application, ".pianino-last-update.json"); AssertSafe(pointer);
            if (!File.Exists(Io(pointer))) return null;
            var value = UpdatePackageService.ReadJsonFile<Dictionary<string, string>>(pointer); string journal;
            if (value == null || !value.TryGetValue("JournalPath", out journal) || string.IsNullOrEmpty(journal)
                || !Path.IsPathRooted(journal)) return null;
            string parent = Path.GetDirectoryName(Path.GetFullPath(journal));
            if (string.IsNullOrEmpty(parent) || string.IsNullOrEmpty(Path.GetDirectoryName(parent))
                || !Same(Path.GetDirectoryName(parent), UpdatePackageService.LegacyStateRoot3174(application))
                || !UpdatePackageService.IsStorageBackupName3174(Path.GetFileName(parent)) || Path.GetFileName(journal) != "journal.json") return null;
            AssertSafe(journal);
            return File.Exists(Io(journal)) ? UpdatePackageService.HashFile(Io(pointer)) : null;
        }
        private static string ConflictMessage(int count)
        { return "Данные перенесены в папку программы. Существовавшие местные файлы сохранены; прежние отличающиеся копии (" + count + ") находятся в UserData/migration-preserved."; }
        private static void EnsureWritable(string directory)
        {
            AssertSafe(directory); Directory.CreateDirectory(Io(directory));
            string probe = Path.Combine(directory, ".pianino-write-" + Guid.NewGuid().ToString("N")); bool created = false;
            try { using (var file = new FileStream(Io(probe), FileMode.CreateNew, FileAccess.Write, FileShare.None)) { created = true; file.WriteByte(0); file.Flush(true); } }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { throw new IOException("Папка данных рядом с программой недоступна для записи: " + directory + ". Переместите всю папку программы в доступное место. Другой каталог автоматически не используется.", error); }
            finally { if (created && File.Exists(Io(probe))) File.Delete(Io(probe)); }
        }
        private static void EnsurePortableMarker(WorkspaceStoragePaths paths)
        {
            if (paths.ExplicitProfile || !paths.Portable) return;
            string path = Path.Combine(paths.Application, WorkspaceStorage.PortableMarker); AssertSafe(path);
            if (File.Exists(Io(path))) return;
            // Created only after verified migration, never shipped in a release manifest.
            // The original 3.17.3 understands this marker after rollback.
            using (var file = new FileStream(Io(path), FileMode.CreateNew, FileAccess.Write, FileShare.Read))
            { byte[] bytes = Utf8.GetBytes("Pianino Studio local user data\n"); file.Write(bytes, 0, bytes.Length); file.Flush(true); }
        }
        private static StorageMigrationJournal3174 ReadJournal(string path)
        {
            if (!File.Exists(Io(path))) return null;
            if (new FileInfo(Io(path)).Length > 1024 * 1024) throw new InvalidDataException("Журнал переноса данных слишком велик.");
            var journal = Serializer().Deserialize<StorageMigrationJournal3174>(File.ReadAllText(Io(path), Utf8));
            if (journal == null || journal.SchemaVersion != 1 || string.IsNullOrWhiteSpace(journal.ApplicationDirectory)
                || !Path.IsPathRooted(journal.ApplicationDirectory) || journal.Mappings == null || journal.Mappings.Count > 256
                || journal.Mappings.Any(item => item == null || string.IsNullOrWhiteSpace(item.SourceRoot) || !Path.IsPathRooted(item.SourceRoot) || item.TargetRelative == null))
                throw new InvalidDataException("Некорректный журнал переноса. Исходные данные не изменены.");
            return journal;
        }
        private static void WriteJournal(string path, StorageMigrationJournal3174 journal)
        { UpdatePackageService.WriteJsonAtomic(path, journal); }

        private static IEnumerable<string> Files(string root, CancellationToken token)
        {
            var pending = new Stack<Tuple<string, int>>(); pending.Push(Tuple.Create(root, 0));
            while (pending.Count > 0)
            {
                token.ThrowIfCancellationRequested(); var next = pending.Pop(); AssertSafe(next.Item1);
                if (next.Item2 > 64) throw new IOException("Слишком глубокая папка данных; перенос остановлен.");
                foreach (string entry in LongPathFileSystem312.EnumerateFileSystemEntries(next.Item1).OrderBy(value => value, StringComparer.Ordinal))
                {
                    token.ThrowIfCancellationRequested(); AssertSafe(entry);
                    var attributes = File.GetAttributes(Io(entry));
                    if ((attributes & FileAttributes.Directory) != 0) pending.Push(Tuple.Create(entry, next.Item2 + 1));
                    else yield return entry;
                }
            }
        }
        private static bool IsTransientLock(string name)
        {
            return name == ApplicationCacheStorage311.LeaseFileName || name == "queue.lock" || name == "installation.lock" || name == "update.lock"
                || name == "lockfile" || name == "SingletonLock" || name.EndsWith(".publish.lock", StringComparison.Ordinal);
        }
        private sealed class ExistingLocks : IDisposable
        {
            internal readonly List<FileStream> Streams = new List<FileStream>();
            public void Dispose() { foreach (var stream in Streams) stream.Dispose(); }
        }
        private static IDisposable AcquireExistingSourceLocks(string root)
        {
            var locks = new ExistingLocks();
            try
            {
                foreach (string relative in new[] { ApplicationCacheStorage311.LeaseFileName, "queue.lock", "update.lock", "workspace/song-recognition/queue.lock",
                    "lockfile", "SingletonLock", "EBWebView/lockfile", "EBWebView/SingletonLock", "WebView2/lockfile", "WebView2/EBWebView/lockfile" })
                {
                    string path = Combine(root, relative); AssertSafe(path);
                    if (File.Exists(Io(path))) locks.Streams.Add(new FileStream(Io(path), FileMode.Open, FileAccess.Read, FileShare.None));
                }
                return locks;
            }
            catch { locks.Dispose(); throw new IOException("Прежние данные заняты другим экземпляром программы. Закройте его и повторите запуск; исходные данные сохранены."); }
        }
        private static void CopyVerified(string source, string destination, string conflictRoot, string relative, CancellationToken token, out bool conflict)
        {
            conflict = false; AssertSafe(source); AssertSafe(destination);
            string hash = UpdatePackageService.HashFile(Io(source)); long length = new FileInfo(Io(source)).Length;
            if (File.Exists(Io(destination)))
            {
                if (new FileInfo(Io(destination)).Length == length && UpdatePackageService.HashFile(Io(destination)) == hash) return;
                conflict = true; destination = Combine(conflictRoot, relative + "." + hash + ".preserved");
                if (File.Exists(Io(destination)))
                {
                    if (new FileInfo(Io(destination)).Length == length && UpdatePackageService.HashFile(Io(destination)) == hash) return;
                    throw new IOException("Сохранённая копия переноса повреждена. Файлы не перезаписаны.");
                }
            }
            AssertSafe(destination); Directory.CreateDirectory(Io(Path.GetDirectoryName(destination)));
            string temporary = destination + ".migration-" + Guid.NewGuid().ToString("N") + ".tmp"; bool created = false;
            try
            {
                using (var input = new FileStream(Io(source), FileMode.Open, FileAccess.Read, FileShare.Read, 131072, FileOptions.SequentialScan))
                using (var output = new FileStream(Io(temporary), FileMode.CreateNew, FileAccess.Write, FileShare.None, 131072, FileOptions.SequentialScan))
                {
                    created = true;
                    if (input.Length != length) throw new IOException("Исходный файл изменился во время переноса.");
                    var buffer = new byte[131072]; long done = 0; int count;
                    while ((count = input.Read(buffer, 0, buffer.Length)) > 0)
                    { token.ThrowIfCancellationRequested(); done = checked(done + count); if (done > length) throw new IOException("Исходный файл вырос во время переноса."); output.Write(buffer, 0, count); }
                    if (done != length) throw new IOException("Исходный файл изменился во время переноса.");
                    output.Flush(true);
                }
                token.ThrowIfCancellationRequested();
                if (UpdatePackageService.HashFile(Io(temporary)) != hash || UpdatePackageService.HashFile(Io(source)) != hash)
                    throw new IOException("Проверка копии переноса не пройдена. Исходный файл сохранён.");
                AssertSafe(destination); File.Move(Io(temporary), Io(destination));
                if (UpdatePackageService.HashFile(Io(destination)) != hash) throw new IOException("Опубликованная копия переноса не прошла проверку.");
            }
            finally { if (created && File.Exists(Io(temporary))) File.Delete(Io(temporary)); }
        }

        internal static string RebaseOwnedPath(string value, string application, IEnumerable<StoragePathMapping3174> mappings)
        {
            if (string.IsNullOrEmpty(value) || !Path.IsPathRooted(value)) return value;
            string full;
            try { full = Path.GetFullPath(value); } catch (ArgumentException) { return value; } catch (NotSupportedException) { return value; }
            foreach (var mapping in mappings.OrderByDescending(item => item.SourceRoot.Length))
            {
                if (!Inside(mapping.SourceRoot, full) && !Same(mapping.SourceRoot, full)) continue;
                string target = Combine(application, mapping.TargetRelative);
                string rebased = Same(mapping.SourceRoot, full) ? target : Combine(target, Relative(mapping.SourceRoot, full));
                AssertSafe(rebased);
                // Foreign/user source files are never searched for, copied, or retargeted.
                return File.Exists(Io(rebased)) || Directory.Exists(Io(rebased)) ? rebased : value;
            }
            return value;
        }
        private static void RebaseOwnedReferences(WorkspaceStoragePaths paths, List<StoragePathMapping3174> mappings, CancellationToken token, bool relocated)
        {
            foreach (string root in new[] { paths.Settings, paths.Playlist, paths.Diagnostics }.Distinct(StringComparer.OrdinalIgnoreCase))
            {
                if (!Directory.Exists(Io(root))) continue;
                foreach (string file in Files(root, token).ToArray())
                {
                    string relative = Relative(root, file).Replace('\\', '/');
                    if ((!file.EndsWith(".json", StringComparison.OrdinalIgnoreCase) && !file.EndsWith(".json.bak", StringComparison.OrdinalIgnoreCase))
                        || Path.GetFileName(file).StartsWith(JournalName, StringComparison.OrdinalIgnoreCase)
                        || relative.StartsWith("migration-preserved/", StringComparison.OrdinalIgnoreCase)
                        || relative.IndexOf("/runtime/", StringComparison.OrdinalIgnoreCase) >= 0
                        || relative.IndexOf("/workers/", StringComparison.OrdinalIgnoreCase) >= 0
                        || relative.StartsWith("updates/helpers/", StringComparison.OrdinalIgnoreCase)
                        || new FileInfo(Io(file)).Length > MaximumJsonBytes) continue;
                    object value;
                    try { value = Serializer().DeserializeObject(File.ReadAllText(Io(file), Utf8)); }
                    catch (ArgumentException) { continue; } catch (InvalidOperationException) { continue; }
                    if (!RebaseObject(value, null, paths.Application, mappings)) continue;
                    bool conflict;
                    string before = Path.Combine(paths.Settings, "migration-preserved", "references", UpdatePackageService.HashFile(Io(file)) + ".json");
                    CopyVerified(file, before, Path.Combine(paths.Settings, "migration-preserved", "references"), Path.GetFileName(before), token, out conflict);
                    token.ThrowIfCancellationRequested();
                    WriteMigratedJson(file, value);
                }
            }
            // During the original 3.17.3 handoff this pointer must remain usable
            // by its still-running helper. Once the whole app has moved, its old
            // helper can no longer be active here; only local mirrored journals
            // are rebound to the moved installation.
            string pointer = Path.Combine(paths.Application, ".pianino-last-update.json");
            if (relocated && File.Exists(Io(pointer)))
            {
                AssertSafe(pointer);
                if (new FileInfo(Io(pointer)).Length > 32768) throw new InvalidDataException("Неверный указатель отката.");
                var value = Serializer().DeserializeObject(File.ReadAllText(Io(pointer), Utf8));
                if (RebaseObject(value, null, paths.Application, mappings))
                {
                    bool conflict;
                    string before = Path.Combine(paths.Settings, "migration-preserved", "references", UpdatePackageService.HashFile(Io(pointer)) + ".json");
                    CopyVerified(pointer, before, Path.Combine(paths.Settings, "migration-preserved", "references"), Path.GetFileName(before), token, out conflict);
                    WriteMigratedJson(pointer, value);
                }
            }
        }
        private static bool RebaseObject(object value, string name, string application, List<StoragePathMapping3174> mappings)
        {
            bool changed = false;
            var dictionary = value as Dictionary<string, object>;
            if (dictionary != null)
            {
                foreach (string key in dictionary.Keys.ToArray())
                {
                    string text = dictionary[key] as string;
                    if (text != null && IsPathField(key))
                    { string mapped = RebaseOwnedPath(text, application, mappings); if (mapped != text) { dictionary[key] = mapped; changed = true; } }
                    else changed |= RebaseObject(dictionary[key], key, application, mappings);
                }
            }
            else
            {
                var list = value as IList;
                if (list != null) for (int index = 0; index < list.Count; index++)
                {
                    string text = list[index] as string;
                    if (text != null && IsPathField(name))
                    { string mapped = RebaseOwnedPath(text, application, mappings); if (mapped != text) { list[index] = mapped; changed = true; } }
                    else changed |= RebaseObject(list[index], name, application, mappings);
                }
            }
            return changed;
        }
        private static void RepairRecognitionSources3175(WorkspaceStoragePaths paths, List<StoragePathMapping3174> mappings,
            CancellationToken token, Action<string> changed)
        {
            string root = Path.Combine(paths.Recognition, "results"); AssertSafe(root);
            if (!Directory.Exists(Io(root))) return;
            int count = 0;
            foreach (string directory in LongPathFileSystem312.EnumerateDirectories(root).OrderBy(value => value, StringComparer.Ordinal))
            {
                token.ThrowIfCancellationRequested();
                if (++count > MaximumFiles) throw new IOException("Слишком много результатов распознавания для проверки ссылок.");
                if (!SongRecognitionSource3170.IsJobId(Path.GetFileName(directory))) continue;
                AssertSafe(directory);
                foreach (string name in new[] { "recognition.json", "recognition.json.bak" })
                {
                    token.ThrowIfCancellationRequested();
                    string file = Path.Combine(directory, name); AssertSafe(file);
                    if (!File.Exists(Io(file))) continue;
                    byte[] bytes;
                    using (var source = new FileStream(Io(file), FileMode.Open, FileAccess.Read, FileShare.Read))
                    {
                        if (source.Length > MaximumJsonBytes) continue;
                        bytes = new byte[(int)source.Length]; int received = 0, read;
                        while (received < bytes.Length && (read = source.Read(bytes, received, bytes.Length - received)) != 0)
                        { token.ThrowIfCancellationRequested(); received += read; }
                        if (received != bytes.Length || source.ReadByte() != -1) throw new IOException("Сведения о распознавании изменились во время проверки.");
                    }
                    Dictionary<string, object> value;
                    try { value = Serializer().DeserializeObject(Utf8.GetString(bytes).TrimStart('\uFEFF')) as Dictionary<string, object>; }
                    catch (ArgumentException) { continue; } catch (InvalidOperationException) { continue; }
                    object original;
                    if (value == null || !value.TryGetValue("source", out original) || !(original is string)) continue;
                    string sourcePath = (string)original, rebased = RebaseOwnedPath(sourcePath, paths.Application, mappings);
                    if (rebased == sourcePath || !Inside(paths.Application, rebased) || !File.Exists(Io(rebased))) continue;
                    string hash;
                    using (var digest = SHA256.Create()) hash = BitConverter.ToString(digest.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant();
                    string references = Path.Combine(paths.Settings, "migration-preserved", "references");
                    string before = Path.Combine(references, hash + ".json"); bool conflict;
                    if (UpdatePackageService.HashFile(Io(file)) != hash) throw new IOException("Сведения о распознавании изменились; исходный файл сохранён.");
                    CopyVerified(file, before, references, Path.GetFileName(before), token, out conflict);
                    if (conflict || UpdatePackageService.HashFile(Io(before)) != hash || UpdatePackageService.HashFile(Io(file)) != hash)
                        throw new IOException("Проверка исходных сведений о распознавании не пройдена. Файл не изменён.");
                    token.ThrowIfCancellationRequested();
                    value["source"] = rebased; WriteMigratedJson(file, value);
                    changed?.Invoke(Relative(paths.Application, file));
                }
            }
        }
        private static bool IsPathField(string name)
        {
            return name != null && (name.EndsWith("Path", StringComparison.OrdinalIgnoreCase) || name.EndsWith("Paths", StringComparison.OrdinalIgnoreCase)
                || name.EndsWith("Directory", StringComparison.OrdinalIgnoreCase) || name == "SourceUrl" || name == "LastSongSource"
                || string.Equals(name, "Source", StringComparison.OrdinalIgnoreCase));
        }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumJsonBytes, RecursionLimit = 128 }; }
        private static void WriteMigratedJson(string path, object value)
        {
            string temporary = path + ".relocate-" + Guid.NewGuid().ToString("N") + ".tmp"; bool created = false;
            try
            {
                byte[] bytes = Utf8.GetBytes(Serializer().Serialize(value));
                using (var file = new FileStream(Io(temporary), FileMode.CreateNew, FileAccess.Write, FileShare.None))
                { created = true; file.Write(bytes, 0, bytes.Length); file.Flush(true); }
                AssertSafe(path); File.Replace(Io(temporary), Io(path), null);
            }
            finally { if (created && File.Exists(Io(temporary))) File.Delete(Io(temporary)); }
        }
        private static string Io(string path) { return LongPathFileSystem312.ForIo(path); }
        private static void AssertSafe(string path) { UpdatePackageService.AssertNoReparseAncestors(path); }
        private static bool Same(string a, string b)
        { return string.Equals(Path.GetFullPath(a).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar), Path.GetFullPath(b).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar), Comparison); }
        private static bool Inside(string root, string path)
        { return Path.GetFullPath(path).StartsWith(Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar) + Path.DirectorySeparatorChar, Comparison); }
        private static string Relative(string root, string path)
        {
            if (Same(root, path)) return "";
            if (!Inside(root, path)) throw new IOException("Путь переноса находится вне выбранной папки.");
            return Path.GetFullPath(path).Substring(Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar).Length + 1).Replace('\\', '/');
        }
        private static string Combine(string root, string relative)
        {
            if (relative.Length == 0) return Path.GetFullPath(root);
            if (Path.IsPathRooted(relative) || relative.Split('/', '\\').Any(part => part == ".." || part == "." || part.Length == 0))
                throw new InvalidDataException("Недопустимый относительный путь переноса.");
            string path = Path.GetFullPath(Path.Combine(root, relative.Replace('/', Path.DirectorySeparatorChar)));
            if (!Inside(root, path)) throw new InvalidDataException("Путь переноса выходит за пределы данных приложения.");
            return path;
        }
    }
}
