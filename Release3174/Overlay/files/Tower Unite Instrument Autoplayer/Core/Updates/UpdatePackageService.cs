using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core.Updates
{
    /// <summary>
    /// Stages a complete application payload without touching the installation. The separate
    /// updater commits it only after the owner exits, retaining verified originals for rollback.
    /// No package may replace a user-data path or an unlisted application file.
    /// </summary>
    public static partial class UpdatePackageService
    {
        public const string Product = "PianinoStudio";
        public const string EntryPoint = "Tower Unite Instrument Autoplayer.exe";
        public const string PackageManifestName = "update-manifest.json";
        public const long MaximumPackageBytes = 536870912;
        public const long MaximumExpandedBytes = 1073741824;
        public const int MaximumFiles = 4096;
        private const string LastPointer = ".pianino-last-update.json";
        private static readonly HashSet<string> UserFolders = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
        { "playlist", "playlists", "logs", "cache", "catalog", "catalogs", "collections", "profiles", "settings", "userdata", "user-data", "userruns", "diagnostics", "updates", "sessions", "drafts", "backups" };

        public static StagedUpdate Stage(string packagePath, string stagingRoot, Version installedVersion,
            CancellationToken cancellationToken, IProgress<UpdateProgress> progress = null)
        {
            if (string.IsNullOrWhiteSpace(packagePath) || !File.Exists(packagePath)) throw new FileNotFoundException("Пакет обновления не найден.", packagePath);
            var info = new FileInfo(packagePath);
            if (info.Length <= 0 || info.Length > MaximumPackageBytes) throw new InvalidDataException("Недопустимый размер пакета обновления.");
            string work = Path.Combine(Path.GetFullPath(stagingRoot), Guid.NewGuid().ToString("N"));
            AssertNoReparseAncestors(work);
            Directory.CreateDirectory(work);
            try
            {
                UpdatePackageManifest manifest;
                using (var input = new FileStream(packagePath, FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    ValidateZipEnvelope(input);
                    using (var archive = new ZipArchive(input, ZipArchiveMode.Read, true))
                    {
                    if (archive.Entries.Count > 20000) throw new InvalidDataException("Слишком много элементов в архиве.");
                    var entries = new Dictionary<string, ZipArchiveEntry>(StringComparer.OrdinalIgnoreCase);
                    foreach (ZipArchiveEntry entry in archive.Entries)
                    {
                        cancellationToken.ThrowIfCancellationRequested();
                        bool directory = entry.FullName.EndsWith("/", StringComparison.Ordinal);
                        string path = directory ? entry.FullName.TrimEnd('/') : entry.FullName;
                        ValidateRelativePath(path);
                        int unixType = (entry.ExternalAttributes >> 16) & 0xF000;
                        if (unixType == 0xA000 || (entry.ExternalAttributes & (int)FileAttributes.ReparsePoint) != 0)
                            throw new InvalidDataException("Ссылки файловой системы в пакете не поддерживаются.");
                        if (!directory && !entries.TryAddCompat(path, entry)) throw new InvalidDataException("Повторяющийся путь в архиве: " + path);
                    }
                    var manifests = entries.Where(p => string.Equals(Path.GetFileName(p.Key), PackageManifestName, StringComparison.OrdinalIgnoreCase)).ToArray();
                    if (manifests.Length != 1) throw new InvalidDataException("В пакете должен быть один update-manifest.json.");
                    string root = manifests[0].Key.Substring(0, manifests[0].Key.Length - PackageManifestName.Length);
                    if (root.Count(c => c == '/') > 1) throw new InvalidDataException("Манифест находится вне корня пакета.");
                    manifest = ReadJson<UpdatePackageManifest>(ReadBounded(manifests[0].Value.Open(), 2097152, cancellationToken));
                    ValidateManifest(manifest);
                    Version release = ParseVersion(manifest.Version);
                    if (installedVersion != null && release <= NormalizeVersion(installedVersion))
                        throw new InvalidDataException("Пакет версии " + manifest.Version + " не новее установленной. Для возврата используйте откат.");
                    var listed = new HashSet<string>(manifest.Files.Select(f => f.Path), StringComparer.OrdinalIgnoreCase);
                    string appPrefix = root + "App/";
                    foreach (var item in entries)
                    {
                        if (!item.Key.StartsWith(appPrefix, StringComparison.OrdinalIgnoreCase)) continue;
                        string relative = item.Key.Substring(appPrefix.Length);
                        if (!IsUserData(relative) && !listed.Contains(relative))
                            throw new InvalidDataException("Файл приложения не указан в манифесте: " + relative);
                    }
                    int index = 0;
                    foreach (UpdateFile file in manifest.Files)
                    {
                        cancellationToken.ThrowIfCancellationRequested();
                        ZipArchiveEntry entry;
                        if (!entries.TryGetValue(appPrefix + file.Path, out entry) || entry.Length != file.Length)
                            throw new InvalidDataException("Отсутствует файл или отличается его размер: " + file.Path);
                        string destination = SafeCombine(Path.Combine(work, "files"), file.Path);
                        Directory.CreateDirectory(Path.GetDirectoryName(destination));
                        using (var source = entry.Open()) CopyBoundedVerified(source, destination, file.Length, file.Sha256, cancellationToken);
                        Report(progress, "Проверка " + file.Path, ++index * 100 / manifest.Files.Count);
                    }
                    }
                }
                string main = SafeCombine(Path.Combine(work, "files"), manifest.EntryPoint);
                AssemblyName identity;
                try { identity = AssemblyName.GetAssemblyName(main); }
                catch (Exception error) { throw new InvalidDataException("Главный EXE не является приложением Pianino.", error); }
                if (identity.Name != "Tower Unite Instrument Autoplayer" || NormalizeVersion(identity.Version) != ParseVersion(manifest.Version))
                    throw new InvalidDataException("Версия или имя приложения не соответствует манифесту.");
                WriteJsonAtomic(Path.Combine(work, "manifest.json"), manifest);
                string sha = HashFile(packagePath);
                File.WriteAllText(Path.Combine(work, "package.sha256"), sha, new UTF8Encoding(false));
                return new StagedUpdate { Directory = work, Manifest = manifest, PackageSha256 = sha };
            }
            catch
            {
                try { Directory.Delete(work, true); } catch { }
                throw;
            }
        }

        public static UpdateInstallResult Install(string stagingDirectory, string targetDirectory,
            UpdateInstallOptions options = null)
        {
            string stage = Path.GetFullPath(stagingDirectory), target = Path.GetFullPath(targetDirectory);
            // Only a direct GUID child of this reserved subtree may live inside
            // the installation. ValidateManifest rejects Cache in every target
            // path, so no replacement can overlap the stage or its ancestors.
            Guid ownedStage;
            string reservedStage = Path.Combine(target, "Cache", "UpdateStaging");
            bool managedStage = string.Equals(Path.GetDirectoryName(stage), reservedStage, StringComparison.OrdinalIgnoreCase)
                && Guid.TryParseExact(Path.GetFileName(stage), "N", out ownedStage);
            if (ContainsPath(stage, target) || (ContainsPath(target, stage) && !managedStage))
                throw new InvalidDataException("Подготовка внутри приложения разрешена только в отдельной служебной папке Cache/UpdateStaging.");
            AssertNoReparseAncestors(stage); AssertNoReparseAncestors(target);
            if (!Directory.Exists(target) || !File.Exists(Path.Combine(target, EntryPoint))) throw new DirectoryNotFoundException("Папка установленного Pianino не найдена.");
            var manifest = ReadJsonFile<UpdatePackageManifest>(Path.Combine(stage, "manifest.json"));
            ValidateManifest(manifest);
            foreach (UpdateFile file in manifest.Files)
            {
                VerifyFile(SafeCombine(Path.Combine(stage, "files"), file.Path), file.Length, file.Sha256);
                CheckWritableTarget(SafeCombine(target, file.Path));
            }
            string backup = Path.Combine(StateRoot(target), "backup-" + DateTime.UtcNow.ToString("yyyyMMddTHHmmssfff") + "-" + Guid.NewGuid().ToString("N"));
            AssertNoReparseAncestors(backup); Directory.CreateDirectory(backup);
            string journalPath = Path.Combine(backup, "journal.json");
            var journal = new UpdateJournal { SchemaVersion = 1, Product = Product, TargetDirectory = target,
                Version = manifest.Version, State = "preparing", CreatedUtc = DateTime.UtcNow.ToString("O"), Files = new List<UpdateJournalFile>() };
            // Back up every original before the first replacement. A failed backup leaves the installation untouched.
            foreach (UpdateFile file in manifest.Files)
            {
                string path = SafeCombine(target, file.Path);
                bool existed = File.Exists(path);
                var record = new UpdateJournalFile { Path = file.Path, Existed = existed,
                    AfterLength = file.Length, AfterSha256 = file.Sha256 };
                if (existed)
                {
                    record.BeforeLength = new FileInfo(path).Length; record.BeforeSha256 = HashFile(path);
                    string copy = SafeCombine(Path.Combine(backup, "files"), file.Path);
                    Directory.CreateDirectory(Path.GetDirectoryName(copy));
                    using (var input = File.OpenRead(path)) CopyBoundedVerified(input, copy, record.BeforeLength, record.BeforeSha256, CancellationToken.None);
                }
                journal.Files.Add(record);
            }
            WriteJsonAtomic(journalPath, journal);
            using (var updateLock = new FileStream(Path.Combine(StateRoot(target), "update.lock"), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                journal.State = "installing"; WriteJsonAtomic(journalPath, journal);
                string pointerPath = Path.Combine(target, LastPointer);
                string previousPointer = Path.Combine(backup, "previous-pointer.json");
                if (File.Exists(pointerPath)) File.Copy(pointerPath, previousPointer, false);
                try
                {
                    // Publish recovery ownership before changing any binary. An interrupted helper can
                    // be resumed through Rollback after a power/process failure, even mid-transaction.
                    WriteJsonAtomic(pointerPath, new Dictionary<string, string> { { "JournalPath", journalPath } });
                    for (int index = 0; index < journal.Files.Count; index++)
                    {
                        UpdateJournalFile file = journal.Files[index];
                        string path = SafeCombine(target, file.Path);
                        CheckWritableTarget(path);
                        if (file.Existed) VerifyFile(path, file.BeforeLength, file.BeforeSha256);
                        else if (File.Exists(path)) throw new IOException("Во время обновления появился новый файл: " + file.Path);
                        options?.BeforeReplace?.Invoke(index, file.Path);
                        // Mark intent before publishing. Recovery also handles a crash between replacement and journal completion.
                        file.Replaced = true; WriteJsonAtomic(journalPath, journal);
                        AtomicCopy(SafeCombine(Path.Combine(stage, "files"), file.Path), path);
                        VerifyFile(path, file.AfterLength, file.AfterSha256);
                        Report(options?.Progress, "Установлен " + file.Path, (index + 1) * 100 / journal.Files.Count);
                    }
                    journal.State = "complete"; WriteJsonAtomic(journalPath, journal);
                    return new UpdateInstallResult { Version = manifest.Version, BackupDirectory = backup, JournalPath = journalPath };
                }
                catch (Exception failure)
                {
                    try
                    {
                        Restore(journal, backup, false); journal.State = "rolled-back"; WriteJsonAtomic(journalPath, journal);
                        if (File.Exists(previousPointer)) AtomicCopy(previousPointer, pointerPath);
                        else if (File.Exists(pointerPath)) File.Delete(pointerPath);
                    }
                    catch (Exception rollbackFailure)
                    {
                        journal.State = "rollback-pending";
                        try { WriteJsonAtomic(journalPath, journal); WriteJsonAtomic(Path.Combine(target, LastPointer), new Dictionary<string, string> { { "JournalPath", journalPath } }); } catch { }
                        throw new AggregateException("Обновление прервано. Сохранённые файлы для восстановления: " + backup, failure, rollbackFailure);
                    }
                    throw new IOException("Обновление отменено; прежние файлы восстановлены. " + failure.Message, failure);
                }
            }
        }

        public static bool CanRollback(string targetDirectory)
        {
            try { string path; var journal = ReadLastJournal(targetDirectory, out path); return journal.State == "complete" || journal.State == "rollback-pending" || journal.State == "installing"; }
            catch { return false; }
        }

        public static UpdateInstallResult Rollback(string targetDirectory)
        {
            string path; UpdateJournal journal = ReadLastJournal(targetDirectory, out path);
            if (journal.State != "complete" && journal.State != "rollback-pending" && journal.State != "installing") throw new InvalidOperationException("Нет установленного обновления для отката.");
            string backup = Path.GetDirectoryName(path);
            using (var updateLock = new FileStream(Path.Combine(StateRoot(journal.TargetDirectory), "update.lock"), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                string pointerPath = Path.Combine(journal.TargetDirectory, LastPointer);
                var pointer = ReadJsonFile<Dictionary<string, string>>(pointerPath);
                string selected = Path.GetFullPath(pointer["JournalPath"]);
                string legacyPath = Path.Combine(LegacyStateRoot3174(journal.TargetDirectory), Path.GetFileName(backup), "journal.json");
                bool legacyRedirect = string.Equals(selected, legacyPath, StringComparison.OrdinalIgnoreCase);
                if (!legacyRedirect && !string.Equals(selected, path, StringComparison.OrdinalIgnoreCase))
                    throw new IOException("Указатель обновления изменился до начала отката; файлы не изменены.");
                if (legacyRedirect) CheckWritableTarget(pointerPath);
                Restore(journal, backup, true);
                journal.State = "rolled-back"; WriteJsonAtomic(path, journal);
                // The original helper needs its legacy pointer during the first
                // handoff. After a successful explicit rollback, retaining that
                // pointer would make restored 3.17.3 advertise the unchanged
                // legacy 'complete' journal as another available rollback.
                // Retire only this redirected attempt, without changing its
                // original backup or publishing success before Restore finishes.
                if (legacyRedirect) WriteJsonAtomic(pointerPath, new Dictionary<string, string> { { "JournalPath", path } });
            }
            return new UpdateInstallResult { Version = journal.Version, BackupDirectory = backup, JournalPath = path };
        }

        private static void Restore(UpdateJournal journal, string backup, bool verifyInstalled)
        {
            foreach (var file in journal.Files.Where(f => f.Replaced))
            {
                string target = SafeCombine(journal.TargetDirectory, file.Path); CheckWritableTarget(target);
                if (file.Existed) VerifyFile(SafeCombine(Path.Combine(backup, "files"), file.Path), file.BeforeLength, file.BeforeSha256);
                if (verifyInstalled && File.Exists(target))
                {
                    string current = HashFile(target);
                    if (!EqualHash(current, file.AfterSha256) && !(file.Existed && EqualHash(current, file.BeforeSha256)))
                        throw new IOException("После обновления файл изменён; автоматический откат не будет его перезаписывать: " + file.Path);
                }
            }
            foreach (var file in journal.Files.Where(f => f.Replaced).Reverse())
            {
                string target = SafeCombine(journal.TargetDirectory, file.Path);
                if (file.Existed) { AtomicCopy(SafeCombine(Path.Combine(backup, "files"), file.Path), target); VerifyFile(target, file.BeforeLength, file.BeforeSha256); }
                else if (File.Exists(target)) File.Delete(target);
            }
        }

        private static UpdateJournal ReadLastJournal(string targetDirectory, out string path)
        {
            string target = Path.GetFullPath(targetDirectory); AssertNoReparseAncestors(target);
            var pointer = ReadJsonFile<Dictionary<string, string>>(Path.Combine(target, LastPointer));
            if (pointer == null || !pointer.TryGetValue("JournalPath", out path)) throw new InvalidDataException("Журнал обновления не найден.");
            path = Path.GetFullPath(path);
            if (!ContainsPath(StateRoot(target), path) && ContainsPath(LegacyStateRoot3174(target), path))
            {
                // 3.17.3 must keep its original pointer for crash recovery during
                // the first handoff. 3.17.4 reads only the verified local mirror;
                // it never opens or writes the old sibling backup directory here.
                string parent = Path.GetDirectoryName(path), legacy = LegacyStateRoot3174(target);
                if (!string.Equals(Path.GetDirectoryName(parent), legacy, StringComparison.OrdinalIgnoreCase)
                    || !IsStorageBackupName3174(Path.GetFileName(parent)) || Path.GetFileName(path) != "journal.json")
                    throw new InvalidDataException("Неверная прежняя папка отката.");
                path = Path.Combine(StateRoot(target), Path.GetFileName(parent), "journal.json");
            }
            if (!ContainsPath(StateRoot(target), path) || Path.GetFileName(path) != "journal.json") throw new InvalidDataException("Неверный путь журнала обновления.");
            AssertNoReparseAncestors(path);
            var journal = ReadJsonFile<UpdateJournal>(path);
            if (journal == null || journal.SchemaVersion != 1 || journal.Product != Product ||
                !string.Equals(Path.GetFullPath(journal.TargetDirectory), target, StringComparison.OrdinalIgnoreCase) ||
                journal.Files == null || journal.Files.Count == 0 || journal.Files.Count > MaximumFiles) throw new InvalidDataException("Неверный журнал обновления.");
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var file in journal.Files)
            {
                if (file == null) throw new InvalidDataException("Пустая запись журнала обновления.");
                ValidateApplicationPath(file.Path);
                if (!seen.Add(file.Path) || !ValidHash(file.AfterSha256) || (file.Existed && !ValidHash(file.BeforeSha256)) ||
                    file.AfterLength < 0 || file.BeforeLength < 0 || file.AfterLength > MaximumPackageBytes || file.BeforeLength > MaximumPackageBytes)
                    throw new InvalidDataException("Повреждён список резервных файлов.");
            }
            return journal;
        }

        public static void ValidateManifest(UpdatePackageManifest manifest)
        {
            if (manifest == null || manifest.SchemaVersion != 1 || manifest.Product != Product || manifest.EntryPoint != EntryPoint)
                throw new InvalidDataException("Этот пакет не предназначен для Pianino Studio или его формат не поддерживается.");
            ParseVersion(manifest.Version);
            if (manifest.Files == null || manifest.Files.Count == 0 || manifest.Files.Count > MaximumFiles) throw new InvalidDataException("Неверное число файлов пакета.");
            var paths = new HashSet<string>(StringComparer.OrdinalIgnoreCase); long total = 0;
            foreach (var file in manifest.Files)
            {
                if (file == null) throw new InvalidDataException("Пустая запись манифеста.");
                ValidateApplicationPath(file.Path);
                if (!paths.Add(file.Path) || file.Length < 0 || file.Length > MaximumPackageBytes || !ValidHash(file.Sha256))
                    throw new InvalidDataException("Неверная запись файла: " + file.Path);
                total = checked(total + file.Length);
                if (total > MaximumExpandedBytes) throw new InvalidDataException("Пакет превышает допустимый размер после распаковки.");
            }
            foreach (string path in paths)
            {
                string prefix = path;
                while (prefix.Contains("/")) { prefix = prefix.Substring(0, prefix.LastIndexOf('/')); if (paths.Contains(prefix)) throw new InvalidDataException("Файл совпадает с именем папки в пакете."); }
            }
            if (!paths.Contains(EntryPoint) || !paths.Contains(EntryPoint + ".config") || !paths.Contains("Pianino.Updater.exe"))
                throw new InvalidDataException("Пакет должен содержать главный EXE, его конфигурацию и отдельный модуль обновления.");
        }

        public static void ValidateRelativePath(string path)
        {
            if (string.IsNullOrWhiteSpace(path) || path.Length > 240 || path.Contains('\\') || Path.IsPathRooted(path)) throw new InvalidDataException("Недопустимый путь в пакете.");
            foreach (string part in path.Split('/'))
            {
                if (part.Length == 0 || part == "." || part == ".." || part.EndsWith(" ", StringComparison.Ordinal) || part.EndsWith(".", StringComparison.Ordinal) ||
                    part.Any(c => c < 32 || ":<>\"|?*".IndexOf(c) >= 0)) throw new InvalidDataException("Недопустимый путь в пакете: " + path);
                string name = part.Split('.')[0].ToUpperInvariant();
                if (name == "CON" || name == "PRN" || name == "AUX" || name == "NUL" ||
                    (name.Length == 4 && (name.StartsWith("COM") || name.StartsWith("LPT")) && name[3] >= '1' && name[3] <= '9'))
                    throw new InvalidDataException("Зарезервированное имя файла: " + path);
            }
        }

        private static void ValidateApplicationPath(string path)
        {
            ValidateRelativePath(path);
            if (IsUserData(path)) throw new InvalidDataException("Обновление не может менять пользовательские данные: " + path);
            string lower = path.ToLowerInvariant();
            if (lower != "update-channel.json" && !lower.EndsWith(".exe") && !lower.EndsWith(".dll") && !lower.EndsWith(".pdb") && !lower.EndsWith(".exe.config") && !lower.EndsWith(".manifest"))
                throw new InvalidDataException("В пакете разрешены только системные файлы приложения: " + path);
        }

        private static bool IsUserData(string path)
        {
            return path.Split('/').Any(p => UserFolders.Contains(p)) ||
                string.Equals(Path.GetFileName(path), "user.config", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(Path.GetFileName(path), "portable.mode", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(Path.GetFileName(path), "settings.config", StringComparison.OrdinalIgnoreCase);
        }

        public static Version ParseVersion(string value)
        {
            Version version;
            if (string.IsNullOrWhiteSpace(value) || value.Length > 40 || !Version.TryParse(value, out version) || version.Major < 1)
                throw new InvalidDataException("Неверная версия обновления.");
            return NormalizeVersion(version);
        }

        private static Version NormalizeVersion(Version value) { return new Version(value.Major, value.Minor, Math.Max(0, value.Build), Math.Max(0, value.Revision)); }
        public static bool ValidHash(string value) { return value != null && value.Length == 64 && value.All(c => (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F')); }
        private static bool EqualHash(string a, string b) { return string.Equals(a, b, StringComparison.OrdinalIgnoreCase); }
        public static string HashFile(string path) { using (var input = File.OpenRead(path)) using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(input)).Replace("-", "").ToLowerInvariant(); }
        private static void VerifyFile(string path, long length, string sha) { AssertNoReparseAncestors(path); if (!File.Exists(path) || new FileInfo(path).Length != length || !EqualHash(HashFile(path), sha)) throw new InvalidDataException("Проверка целостности не пройдена: " + Path.GetFileName(path)); }

        public static string SafeCombine(string root, string relative)
        {
            ValidateRelativePath(relative); string path = Path.GetFullPath(Path.Combine(root, relative.Replace('/', Path.DirectorySeparatorChar)));
            if (!ContainsPath(root, path)) throw new InvalidDataException("Путь выходит за пределы папки.");
            AssertNoReparseAncestors(path); return path;
        }

        private static bool ContainsPath(string root, string path)
        { string normalized = Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar); string full = Path.GetFullPath(path); return string.Equals(normalized, full, StringComparison.OrdinalIgnoreCase) || full.StartsWith(normalized + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase); }

        internal static void AssertNoReparseAncestors(string path)
        {
            string current = LongPathFileSystem312.FullPath(path);
            string root = Path.GetPathRoot(current);
            while (!string.IsNullOrEmpty(current))
            {
                try
                {
                    if ((File.GetAttributes(LongPathFileSystem312.ForIo(current)) & FileAttributes.ReparsePoint) != 0)
                        throw new IOException("Обновление через ссылку файловой системы не поддерживается: " + current);
                }
                catch (FileNotFoundException) { }
                catch (DirectoryNotFoundException) { }
                // Stop at a drive/share root: probing the UNC server or a drive-relative alias
                // would inspect a different namespace and can hide an inaccessible ancestor.
                if (string.Equals(current.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar),
                    root.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar), StringComparison.OrdinalIgnoreCase)) break;
                current = Path.GetDirectoryName(current);
            }
        }

        private static void ValidateZipEnvelope(Stream input)
        {
            // Check the standard ZIP directory count before ZipArchive allocates an entry object
            // for every central-directory row. ZIP64/multivolume packages are outside our bounds.
            if (input.Length < 22) throw new InvalidDataException("Пакет ZIP обрезан.");
            int tailLength = (int)Math.Min(input.Length, 65557);
            byte[] tail = new byte[tailLength]; input.Position = input.Length - tailLength;
            int read = 0;
            while (read < tail.Length) { int next = input.Read(tail, read, tail.Length - read); if (next == 0) throw new EndOfStreamException(); read += next; }
            for (int index = tail.Length - 22; index >= 0; index--)
            {
                if (BitConverter.ToUInt32(tail, index) != 0x06054B50 || index + 22 + BitConverter.ToUInt16(tail, index + 20) != tail.Length) continue;
                ushort disk = BitConverter.ToUInt16(tail, index + 4), directoryDisk = BitConverter.ToUInt16(tail, index + 6);
                ushort onDisk = BitConverter.ToUInt16(tail, index + 8), total = BitConverter.ToUInt16(tail, index + 10);
                uint length = BitConverter.ToUInt32(tail, index + 12), offset = BitConverter.ToUInt32(tail, index + 16);
                long boundary = input.Length - tailLength + index;
                if (disk != 0 || directoryDisk != 0 || onDisk != total || total == 0 || total > 20000 ||
                    length > 32 * 1024 * 1024 || (long)offset + length > boundary)
                    throw new InvalidDataException("Архив имеет неподдерживаемый размер или структуру каталога.");
                input.Position = offset; long end = (long)offset + length; int actualCount = 0; byte[] header = new byte[46];
                while (input.Position < end)
                {
                    if (++actualCount > total || input.Position + header.Length > end) throw new InvalidDataException("Число записей каталога ZIP не соответствует заголовку.");
                    int headerRead = 0;
                    while (headerRead < header.Length) { int count = input.Read(header, headerRead, header.Length - headerRead); if (count == 0) throw new EndOfStreamException(); headerRead += count; }
                    if (BitConverter.ToUInt32(header, 0) != 0x02014B50) throw new InvalidDataException("Повреждён каталог ZIP-пакета.");
                    int variableBytes = BitConverter.ToUInt16(header, 28) + BitConverter.ToUInt16(header, 30) + BitConverter.ToUInt16(header, 32);
                    if (input.Position + variableBytes > end) throw new InvalidDataException("Каталог ZIP-пакета обрезан.");
                    input.Seek(variableBytes, SeekOrigin.Current);
                }
                if (actualCount != total) throw new InvalidDataException("Неверное число файлов в каталоге ZIP.");
                input.Position = 0; return;
            }
            throw new InvalidDataException("Не найден полный каталог ZIP-пакета.");
        }

        public static string LocalStateRoot3174(string target)
        { return Path.Combine(Path.GetFullPath(target), "UserData", "updates", "rollback"); }
        public static string LegacyStateRoot3174(string target)
        { return Path.Combine(Path.GetDirectoryName(Path.GetFullPath(target).TrimEnd(Path.DirectorySeparatorChar)), ".pianino-updates", Path.GetFileName(target.TrimEnd(Path.DirectorySeparatorChar))); }
        private static string StateRoot(string target) { return LocalStateRoot3174(target); }
        internal static bool IsStorageBackupName3174(string name)
        {
            Guid id; DateTime stamp;
            return name != null && name.Length == 58 && name.StartsWith("backup-", StringComparison.Ordinal) && name[25] == '-'
                && DateTime.TryParseExact(name.Substring(7, 18), "yyyyMMddTHHmmssfff", System.Globalization.CultureInfo.InvariantCulture,
                    System.Globalization.DateTimeStyles.None, out stamp) && Guid.TryParseExact(name.Substring(26), "N", out id);
        }
        private static void CheckWritableTarget(string path)
        {
            AssertNoReparseAncestors(path);
            if (Directory.Exists(path)) throw new IOException("Вместо файла существует папка: " + path);
            if (!File.Exists(path)) return;
            if ((File.GetAttributes(path) & FileAttributes.ReadOnly) != 0) throw new IOException("Файл доступен только для чтения: " + path);
            using (new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }
        }

        private static void AtomicCopy(string source, string destination)
        {
            AssertNoReparseAncestors(destination); Directory.CreateDirectory(Path.GetDirectoryName(destination));
            string temporary = destination + ".pianino-new-" + Guid.NewGuid().ToString("N");
            try
            {
                using (var input = File.OpenRead(source)) using (var output = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None)) { input.CopyTo(output, 65536); output.Flush(true); }
                if (File.Exists(destination)) File.Replace(temporary, destination, null); else File.Move(temporary, destination);
            }
            finally { try { if (File.Exists(temporary)) File.Delete(temporary); } catch { } }
        }

        public static void CopyBoundedVerified(Stream input, string destination, long expectedLength, string expectedSha256, CancellationToken token)
        {
            if (expectedLength < 0 || expectedLength > MaximumPackageBytes || !ValidHash(expectedSha256)) throw new InvalidDataException("Неверные параметры загрузки.");
            bool owned = false;
            try
            {
                long total = 0; var bytes = new byte[65536];
                using (var output = new FileStream(destination, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                using (var sha = SHA256.Create())
                {
                    owned = true;
                    while (true)
                    {
                        token.ThrowIfCancellationRequested(); int count = input.Read(bytes, 0, bytes.Length); if (count == 0) break;
                        total += count; if (total > expectedLength) throw new InvalidDataException("Загружено больше данных, чем указано в манифесте.");
                        sha.TransformBlock(bytes, 0, count, bytes, 0); output.Write(bytes, 0, count);
                    }
                    sha.TransformFinalBlock(new byte[0], 0, 0);
                    if (total != expectedLength || !EqualHash(BitConverter.ToString(sha.Hash).Replace("-", ""), expectedSha256)) throw new InvalidDataException("Загрузка неполная или контрольная сумма не совпадает.");
                    output.Flush(true);
                }
            }
            catch { if (owned) try { if (File.Exists(destination)) File.Delete(destination); } catch { } throw; }
        }

        public static byte[] ReadBounded(Stream input, int maximumBytes, CancellationToken token)
        {
            using (input) using (var output = new MemoryStream())
            {
                byte[] bytes = new byte[8192]; int count;
                while ((count = input.Read(bytes, 0, bytes.Length)) != 0) { token.ThrowIfCancellationRequested(); if (output.Length + count > maximumBytes) throw new InvalidDataException("Ответ превышает допустимый размер."); output.Write(bytes, 0, count); }
                return output.ToArray();
            }
        }

        public static T ReadJson<T>(byte[] bytes) { return new JavaScriptSerializer { MaxJsonLength = 2097152, RecursionLimit = 40 }.Deserialize<T>(new UTF8Encoding(false, true).GetString(bytes)); }
        public static T ReadJsonFile<T>(string path) { AssertNoReparseAncestors(path); return ReadJson<T>(ReadBounded(File.OpenRead(LongPathFileSystem312.ForIo(path)), 2097152, CancellationToken.None)); }
        public static void WriteJsonAtomic(string path, object value)
        {
            path = LongPathFileSystem312.FullPath(path);
            AssertNoReparseAncestors(path); Directory.CreateDirectory(LongPathFileSystem312.ForIo(Path.GetDirectoryName(path)));
            string text = new JavaScriptSerializer { MaxJsonLength = 2097152, RecursionLimit = 40 }.Serialize(value);
            if (Encoding.UTF8.GetByteCount(text) > 2097152) throw new InvalidDataException("Слишком большой журнал обновления.");
            string temporary = path + ".tmp-" + Guid.NewGuid().ToString("N");
            try
            {
                byte[] bytes = new UTF8Encoding(false).GetBytes(text);
                using (var output = new FileStream(LongPathFileSystem312.ForIo(temporary), FileMode.CreateNew, FileAccess.Write, FileShare.None)) { output.Write(bytes, 0, bytes.Length); output.Flush(true); }
                if (File.Exists(LongPathFileSystem312.ForIo(path))) File.Replace(LongPathFileSystem312.ForIo(temporary), LongPathFileSystem312.ForIo(path), null);
                else File.Move(LongPathFileSystem312.ForIo(temporary), LongPathFileSystem312.ForIo(path));
            }
            finally { try { if (File.Exists(LongPathFileSystem312.ForIo(temporary))) File.Delete(LongPathFileSystem312.ForIo(temporary)); } catch { } }
        }

        private static void Report(IProgress<UpdateProgress> progress, string message, int percent) { progress?.Report(new UpdateProgress { Message = message, Percent = percent }); }
        private static bool TryAddCompat<T>(this IDictionary<string, T> target, string key, T value) { if (target.ContainsKey(key)) return false; target.Add(key, value); return true; }
    }
}
