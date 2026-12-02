using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class WorkspaceStoragePaths
    {
        internal string Application, CommonProfile, Settings, Playlist, Browser, LegacyBrowser, Logs, CacheError, LegacyDownloads, MigrationWarning;
        internal bool Portable, ExplicitProfile;
        internal string Workspace { get { return Path.Combine(Settings, "workspace"); } }
        internal string Catalog { get { return Path.Combine(Playlist, "catalog"); } }
        internal string Metadata { get { return Path.Combine(Workspace, "metadata"); } }
        internal string Originals { get { return Path.Combine(Workspace, "original-midi"); } }
        internal string Updates { get { return Path.Combine(Settings, "updates"); } }
        internal string Diagnostics { get { return Path.Combine(CommonProfile ?? Settings, "diagnostics"); } }
        internal string GameAudioRecordings { get { return Path.Combine(Diagnostics, "game-audio"); } }
        internal string AnalysisReports { get { return Path.Combine(Diagnostics, "analysis"); } }
        internal string Exports { get { return Path.Combine(CommonProfile ?? Settings, "exports"); } }
        internal string Recognition { get { return Path.Combine(Workspace, "song-recognition"); } }
        internal string CacheRoot { get { return Path.Combine(Application ?? AppDomain.CurrentDomain.BaseDirectory, "Cache"); } }
        internal string CacheProfile { get { return Path.Combine(CacheRoot, "profiles", WorkspaceStorage.CacheScope(Application ?? AppDomain.CurrentDomain.BaseDirectory, Settings, Playlist)); } }
        internal string CatalogCache { get { return Path.Combine(CacheProfile, "catalog"); } }
        internal string AutomaticCovers { get { return Path.Combine(CacheProfile, "covers"); } }
        internal string PreviewCache { get { return Path.Combine(CacheProfile, "preview"); } }
        internal string DownloadCache { get { return Path.Combine(CacheProfile, "downloads"); } }
        internal string LegacyDownloadCache { get { return LegacyDownloads ?? Path.Combine(Path.GetTempPath(), "PianinoStudio"); } }
        internal string TemporaryCache { get { return Path.Combine(CacheProfile, "temporary"); } }
        internal string UpdateCache { get { return Path.Combine(CacheProfile, "updates"); } }
    }

    internal sealed class StorageUsageItem
    {
        internal string Id, Name, Path, Description, Error;
        internal long Bytes;
        internal int Files, Skipped;
        internal bool CanClear, Estimated;
        internal long? LimitBytes;
    }

    internal sealed class StorageCleanupResult
    {
        internal int Files, Skipped;
        internal long Bytes;
        internal int InUse, LinksSkipped;
        internal int ProtectedRecognitionJobs;
        internal bool Cancelled;
        internal string[] Errors = new string[0];
    }

    /// <summary>All application-owned data defaults beside the executable. Explicit profiles remain isolated.</summary>
    internal static class WorkspaceStorage
    {
        internal const string PortableMarker = "portable.mode";
        private static WorkspaceStoragePaths current;
        private static readonly Regex PageCacheName = new Regex(@"^[0-9a-f]{64}\.page\.json(?:\.bak)?$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex AutoCoverName = new Regex(@"^auto-[0-9a-f]{64}-[0-9a-f]{16}\.image(?:\.bak)?$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex CatalogSongName = new Regex(@"^os-[1-9][0-9]{0,9}\.song\.json(?:\.card)?(?:\.bak)?$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex DownloadName = new Regex(@"^[0-9a-f]{32}\.sequence$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex UpdateDownloadName = new Regex(@"^[0-9a-f]{32}\.(?:zip|partial)$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex TemporaryDirectoryName = new Regex(@"^library-(?:import|retry)-[0-9a-f]{32}$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex TemporaryFileName = new Regex(@"^(?:[0-9a-f]{32}\.autoplay|[0-9a-f]{64}\.mid)$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        internal static WorkspaceStoragePaths Current
        { get { return current ?? Resolve(AppDomain.CurrentDomain.BaseDirectory, Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)); } }
        internal static string BrowserDirectory { get { return Current.Browser; } }

        internal static void Initialize(string applicationDirectory)
        {
            Initialize(applicationDirectory, CancellationToken.None, null);
        }

        internal static void Initialize(string applicationDirectory, CancellationToken token, Action<int> copiedFiles)
        { Initialize(applicationDirectory, Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), token, copiedFiles); }

        internal static void Initialize(string applicationDirectory, string localApplicationData, CancellationToken token)
        { Initialize(applicationDirectory, localApplicationData, token, null); }

        internal static void Initialize(string applicationDirectory, string localApplicationData, CancellationToken token, Action<int> copiedFiles)
        {
            var paths = Resolve(applicationDirectory, localApplicationData);
            // Capture the authenticated original updater attempt before exporting local paths.
            // This is the only bounded transition which may acknowledge the old state directory.
            UpdateStartup.CaptureLegacyHealthHandoff(applicationDirectory);
            int completed = 0;
            WorkspaceMigration3174.Prepare(paths, localApplicationData, token,
                copiedFiles == null ? (Action<string>)null : ignored => copiedFiles(++completed));
            current = paths;
            paths.CacheError = CheckCacheWritable(paths);
            if (!string.IsNullOrEmpty(paths.CommonProfile)) Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", paths.CommonProfile);
            ExportSelected("PIANINO_SETTINGS_PROFILE", paths.Settings, paths.CommonProfile != null);
            ExportSelected("PIANINO_PLAYLIST_PROFILE", paths.Playlist, paths.CommonProfile != null);
            ExportSelected("PIANINO_BROWSER_PROFILE", paths.Browser, paths.CommonProfile != null);
            ExportSelected("PIANINO_LOGS_PROFILE", paths.Logs, paths.CommonProfile != null);
        }

        private static void ExportSelected(string variable, string path, bool commonProfile)
        {
            if (commonProfile || !string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(variable)))
                Environment.SetEnvironmentVariable(variable, path);
        }

        internal static WorkspaceStoragePaths Resolve(string applicationDirectory, string localApplicationData)
        {
            string app = LongPathFileSystem312.FullPath(applicationDirectory), local = LongPathFileSystem312.FullPath(localApplicationData);
            bool explicitProfile = new[] { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE" }
                .Any(name => !string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(name)));
            string common = Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT");
            if (string.IsNullOrWhiteSpace(common)) common = Path.Combine(app, "UserData");
            else common = LongPathFileSystem312.FullPath(common);
            var paths = new WorkspaceStoragePaths {
                Application = app, Portable = !explicitProfile || UpdateDownloadCache.Contains(app, common), CommonProfile = common, ExplicitProfile = explicitProfile,
                Settings = Selected("PIANINO_SETTINGS_PROFILE", common),
                Playlist = Selected("PIANINO_PLAYLIST_PROFILE", Path.Combine(common, "playlist")),
                LegacyBrowser = explicitProfile ? Path.Combine(common, "browser") : Path.Combine(local, "PianinoStudio", "WebView2"),
                Logs = Selected("PIANINO_LOGS_PROFILE", Path.Combine(common, "logs"))
            };
            paths.Browser = Selected("PIANINO_BROWSER_PROFILE", Path.Combine(paths.CacheProfile, "WebView2"));
            return paths;
        }
        private static string Selected(string variable, string fallback)
        { string value = Environment.GetEnvironmentVariable(variable); return LongPathFileSystem312.FullPath(string.IsNullOrWhiteSpace(value) ? fallback : value); }

        internal static void ConfigureOwnedProcessStorage3174(System.Diagnostics.ProcessStartInfo process)
        {
            if (process == null) throw new ArgumentNullException(nameof(process));
            string root = Path.Combine(Current.CacheProfile, "worker-environment");
            var directories = new Dictionary<string, string> {
                { "TEMP", "temporary" }, { "TMP", "temporary" }, { "XDG_CACHE_HOME", "cache" },
                { "TORCH_HOME", "torch" }, { "HF_HOME", "huggingface" }, { "MPLCONFIGDIR", "matplotlib" },
                { "NUMBA_CACHE_DIR", "numba" }, { "DENO_DIR", "deno" },
                { "LOCALAPPDATA", "local-app-data" }, { "APPDATA", "app-data" }
            };
            foreach (var item in directories)
            {
                string directory = Path.Combine(root, item.Value);
                ApplicationCacheStorage311.EnsureDirectory(directory);
                // Child-only environment: never modify the user's process profile.
                process.EnvironmentVariables[item.Key] = directory;
            }
        }

        internal static string CacheScope(string application, string settings, string playlist)
        { return UpdateDownloadCache.ProfileScope(application, settings, playlist); }

        internal static string CheckCacheWritable(WorkspaceStoragePaths paths)
        {
            string probe = null;
            try
            {
                using (ApplicationCacheStorage311.AcquireLease(paths.CacheProfile))
                {
                    probe = Path.Combine(paths.CacheProfile, ".write-probe-" + Guid.NewGuid().ToString("N"));
                    using (var stream = new FileStream(LongPathFileSystem312.ForIo(probe), FileMode.CreateNew, FileAccess.Write, FileShare.None)) stream.WriteByte(0);
                    File.Delete(LongPathFileSystem312.ForIo(probe)); probe = null;
                }
                return null;
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { return "Файловый кэш рядом с приложением недоступен: " + paths.CacheRoot + ". Проверьте доступ на запись. Автоматического переноса в AppData нет. " + error.Message; }
            finally { if (probe != null) try { File.Delete(LongPathFileSystem312.ForIo(probe)); } catch (IOException) { } catch (UnauthorizedAccessException) { } }
        }

        internal static StorageUsageItem[] Measure(WorkspaceStoragePaths paths, long preparationBytes, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            paths.CacheError = CheckCacheWritable(paths);
            var items = new List<StorageUsageItem>();
            items.Add(MeasureDirectory("library", "Композиции и подборки", paths.Playlist, false, token,
                skipDirectory: directory => Same(directory, paths.Catalog)));
            items.Add(MeasureDirectory("originals", "Исходные файлы MIDI", paths.Originals, false, token));
            items.Add(MeasureDirectory("metadata", "Названия и ручные обложки", paths.Metadata, false, token,
                includeFile: file => !AutoCoverName.IsMatch(System.IO.Path.GetFileName(file)) || !Same(System.IO.Path.GetDirectoryName(file), Path.Combine(paths.Metadata, "covers"))));
            foreach (var location in CacheLocations(paths))
            {
                if (location.Id == "updates-cache")
                {
                    MeasureUpdateCache(paths, location, items, token); continue;
                }
                DateTime? cutoff = location.MinimumAge.HasValue ? (DateTime?)DateTime.UtcNow.Subtract(location.MinimumAge.Value) : null;
                var measured = location.Temporary ? MeasureTemporary(location, token)
                    : MeasureDirectory(location.Id, location.Name, location.Directory, true, token,
                        file => location.Pattern.IsMatch(Path.GetFileName(file)) && (!cutoff.HasValue || File.GetLastWriteTimeUtc(LongPathFileSystem312.ForIo(file)) <= cutoff.Value), directory => true);
                measured.Description = location.Description; measured.LimitBytes = location.LimitBytes;
                if (!location.Legacy && paths.CacheError != null) measured.Error = paths.CacheError;
                items.Add(measured);
            }
            items.Add(MeasureDirectory("saved-catalog", "Состояние каталога и сохранённые данные", paths.Catalog, false, token,
                includeFile: file => !Same(System.IO.Path.GetDirectoryName(file), paths.Catalog)
                    || !PageCacheName.IsMatch(System.IO.Path.GetFileName(file)) && !CatalogSongName.IsMatch(System.IO.Path.GetFileName(file))));
            var settings = MeasureDirectory("settings", "Настройки, профили и история", paths.Workspace, false, token,
                skipDirectory: directory => Same(directory, paths.Metadata) || Same(directory, paths.Originals) || Same(directory, paths.Recognition));
            var topSettings = MeasureDirectory("settings-top", "", paths.Settings, false, token,
                includeFile: file => System.IO.Path.GetDirectoryName(file) == paths.Settings,
                skipDirectory: directory => true);
            settings.Bytes += topSettings.Bytes; settings.Files += topSettings.Files; settings.Skipped += topSettings.Skipped;
            items.Add(settings);
            var recognition = RecognitionStorage3175.Scan(paths, token);
            foreach (var group in recognition.Groups)
            {
                bool completedScratch = group.Id == RecognitionStorage3175.CompletedCacheId;
                bool obsoleteRuntime = group.Id == RecognitionRuntimeMaintenance3176.CategoryId;
                items.Add(new StorageUsageItem { Id = group.Id, Name = group.Name, Bytes = group.Bytes, Files = group.Files,
                    CanClear = completedScratch || obsoleteRuntime, Skipped = group.SkippedEntries,
                    Path = group.Id == "recognition-recordings" ? paths.GameAudioRecordings
                        : group.Id == "recognition-reusable-cache" ? Path.Combine(paths.CacheProfile, "worker-environment")
                        : completedScratch || group.Id == "recognition-resumable-cache" ? Path.Combine(paths.CacheProfile, "song-recognition") : paths.Recognition,
                    Description = obsoleteRuntime
                        ? "Удаляются проверенные сборочные архивы PyTorch и дублирующие старые копии компонентов. Действующие модели, быстрый анализ и незавершённые задачи сохраняются."
                        : completedScratch
                        ? "Удаляются только известные временные файлы задач с проверенным готовым MIDI. Состояние повторно проверяется непосредственно перед очисткой."
                        : group.Id == "recognition-shared-models" || group.Id == "recognition-shared-runtime"
                            ? "Общие компоненты используются для разных песен. Их размер не относится к анализу одной композиции; очистка сохраняет их для дальнейшей работы."
                            : "Готовые результаты, записи и данные продолжения сохраняются. Размеры отдельных задач включены в полный отчёт.",
                    Error = group.Incomplete ? "Часть размера не удалось прочитать. Неизвестные файлы сохраняются." : null });
            }
            items.Add(MeasureDirectory("diagnostics", "Диагностические отчёты", paths.Diagnostics, false, token,
                skipDirectory: directory => Same(directory, paths.GameAudioRecordings)));
            items.Add(MeasureDirectory("exports", "Экспортированные файлы", paths.Exports, false, token));
            var browser = MeasureDirectory("browser", "Сеанс браузера, cookies и входы", paths.Browser, false, token,
                includeFile: file => !BrowserCacheMaintenance311.IsCachePath(paths.Browser, file));
            if (!string.IsNullOrEmpty(paths.LegacyBrowser) && !Same(paths.Browser, paths.LegacyBrowser))
            {
                var legacy = MeasureDirectory("legacy-browser", "", paths.LegacyBrowser, false, token,
                    includeFile: file => !BrowserCacheMaintenance311.IsCachePath(paths.LegacyBrowser, file));
                browser.Bytes += legacy.Bytes; browser.Files += legacy.Files; browser.Skipped += legacy.Skipped;
                browser.Path += Environment.NewLine + "Предыдущее расположение: " + paths.LegacyBrowser;
            }
            browser.Description = "Профиль браузера содержит данные входа. Целиком через очистку не удаляется.";
            items.Add(browser);
            items.Add(MeasureDirectory("updates", "Подготовленные обновления", paths.Updates, false, token));
            items.Add(MeasureDirectory("logs", "Журналы", paths.Logs, false, token));
            items.Add(new StorageUsageItem { Id = "preparation", Name = "Подготовка MIDI в памяти", Path = "Оперативная память · без удаления исходников", Bytes = Math.Max(0, preparationBytes), CanClear = true, Estimated = true });
            return items.ToArray();
        }

        internal static StorageCleanupResult ClearCaches(WorkspaceStoragePaths paths, IEnumerable<string> selected, CancellationToken token)
        {
            var ids = new HashSet<string>(selected ?? Enumerable.Empty<string>(), StringComparer.Ordinal);
            var locations = CacheLocations(paths).ToArray();
            var allowed = new HashSet<string>(locations.Select(location => location.Id), StringComparer.Ordinal)
                { "preparation", RecognitionStorage3175.CompletedCacheId, RecognitionRuntimeMaintenance3176.CategoryId };
            if (ids.Any(id => !allowed.Contains(id)))
                throw new InvalidOperationException("Удаление пользовательских данных через очистку кэша запрещено.");
            token.ThrowIfCancellationRequested();
            var result = new StorageCleanupResult();
            if (locations.Any(location => ids.Contains(location.Id) && !location.Legacy))
            {
                paths.CacheError = CheckCacheWritable(paths);
                if (paths.CacheError != null) AddError(result, paths.CacheError);
            }
            try
            {
                foreach (var location in locations.Where(item => ids.Contains(item.Id)))
                {
                    token.ThrowIfCancellationRequested();
                    if (location.Temporary) DeleteTemporary(location.Directory, result, token);
                    else if (location.Id == "updates-cache") DeleteUpdateCache(paths, location, result, token);
                    else DeleteCacheFiles(location.Directory, location.Pattern, result, token,
                        location.MinimumAge.HasValue ? (DateTime?)DateTime.UtcNow.Subtract(location.MinimumAge.Value) : null);
                }
                token.ThrowIfCancellationRequested();
                if (ids.Contains("preparation")) MidiImporter.ClearPreparationCaches();
                if (ids.Contains(RecognitionRuntimeMaintenance3176.CategoryId))
                {
                    var cleanup = RecognitionRuntimeMaintenance3176.Clean(paths, token);
                    result.Files += cleanup.Files; result.Bytes += cleanup.Bytes; result.Skipped += cleanup.Skipped;
                    result.InUse += cleanup.InUse; result.Cancelled |= cleanup.Cancelled;
                    foreach (string error in cleanup.Errors) AddError(result, error);
                }
                if (ids.Contains(RecognitionStorage3175.CompletedCacheId))
                {
                    var cleanup = RecognitionStorage3175.Clean(paths, token);
                    result.Files += cleanup.FilesDeleted; result.Bytes += cleanup.BytesFreed;
                    result.ProtectedRecognitionJobs += cleanup.JobsSkipped; result.Cancelled |= cleanup.Cancelled;
                    foreach (string error in cleanup.Errors) AddError(result, error);
                }
            }
            catch (OperationCanceledException) { result.Cancelled = true; }
            finally { if (ids.Contains("covers") || ids.Contains("legacy-covers")) AlbumArtClient.ClearCache(); }
            return result;
        }

        private sealed class CacheLocation
        {
            internal string Id, Name, Directory, Description;
            internal Regex Pattern;
            internal bool Legacy, Temporary;
            internal long? LimitBytes;
            internal TimeSpan? MinimumAge;
        }
        private static IEnumerable<CacheLocation> CacheLocations(WorkspaceStoragePaths paths)
        {
            yield return new CacheLocation { Id = "pages", Name = "Страницы каталога", Directory = paths.CatalogCache, Pattern = PageCacheName,
                LimitBytes = OnlineCatalogDiskStore.MaximumPageFiles * (long)OnlineCatalogDiskStore.MaximumPageBytes,
                Description = "Результаты поиска создаются снова при обращении к каталогу. Сохранённый вид и подборки не удаляются." };
            yield return new CacheLocation { Id = "catalog-songs", Name = "Загрузки каталога для повторного открытия", Directory = paths.CatalogCache, Pattern = CatalogSongName,
                LimitBytes = OnlineCatalogDiskStore.MaximumSongCacheBytes,
                Description = "Временные локальные копии сайта. Добавленная в библиотеку музыка хранится отдельно и сохраняется. Повторное открытие потребует сети." };
            yield return new CacheLocation { Id = "covers", Name = "Автоматические обложки", Directory = paths.AutomaticCovers, Pattern = AutoCoverName,
                LimitBytes = 64L * 1024 * 1024, Description = "Только автоматически найденные картинки. Ручные обложки, названия и скрытие обложек сохраняются." };
            yield return new CacheLocation { Id = "downloads", Name = "Временные загрузки браузера", Directory = paths.DownloadCache, Pattern = DownloadName,
                Description = "Только служебные .sequence-файлы загрузки. Файлы активной операции пропускаются." };
            yield return new CacheLocation { Id = "temporary", Name = "Остатки импорта библиотеки", Directory = paths.TemporaryCache, Temporary = true,
                Description = "Только служебные папки проверки ZIP с распознаваемыми копиями музыки. Незнакомые вложения и активный импорт пропускаются." };
            yield return new CacheLocation { Id = "updates-cache", Name = "Незавершённые и прежние загрузки обновлений", Directory = paths.UpdateCache, Pattern = UpdateDownloadName,
                Description = "Подготовленный к установке ZIP защищён состоянием обновления. Во время загрузки или ожидания установки активный кэш пропускается." };
            yield return new CacheLocation { Id = "legacy-pages", Name = "Прежний кэш страниц", Directory = paths.Catalog, Pattern = PageCacheName, Legacy = true,
                Description = "Старое расположение. Удаляются только точные служебные имена *.page.json; прочие файлы профиля сохраняются." };
            yield return new CacheLocation { Id = "legacy-catalog-songs", Name = "Прежние загрузки каталога", Directory = paths.Catalog, Pattern = CatalogSongName, Legacy = true,
                Description = "Повторяемые копии сайта из прежнего расположения. Библиотека, очередь и сохранённый вид каталога сохраняются." };
            yield return new CacheLocation { Id = "legacy-covers", Name = "Прежние автоматические обложки", Directory = Path.Combine(paths.Metadata, "covers"), Pattern = AutoCoverName, Legacy = true,
                Description = "В прежней папке удаляются только auto-обложки. Ручные user-обложки и JSON пользовательских правок сохраняются." };
            yield return new CacheLocation { Id = "legacy-downloads", Name = "Прежние временные загрузки старше суток", Directory = paths.LegacyDownloadCache,
                Pattern = DownloadName, Legacy = true, MinimumAge = TimeSpan.FromDays(1),
                Description = "Только GUID.sequence из прежней общей временной папки PianinoStudio. Файлы моложе 24 часов, занятые файлы, ссылки и подпапки сохраняются." };
        }

        private static StorageUsageItem MeasureTemporary(CacheLocation location, CancellationToken token)
        {
            var item = new StorageUsageItem { Id = location.Id, Name = location.Name, Path = location.Directory, CanClear = true };
            try
            {
                if (!Directory.Exists(LongPathFileSystem312.ForIo(location.Directory))) return item;
                if (HasReparseAncestor(location.Directory)) { item.Skipped++; return item; }
                foreach (string directory in LongPathFileSystem312.EnumerateDirectories(location.Directory))
                {
                    token.ThrowIfCancellationRequested();
                    if (!TemporaryDirectoryName.IsMatch(Path.GetFileName(directory))) continue;
                    var child = MeasureCache(location.Id, "", directory, TemporaryFileName, token);
                    item.Bytes += child.Bytes; item.Files += child.Files; item.Skipped += child.Skipped;
                }
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { item.Skipped++; item.Error = error.Message; }
            return item;
        }

        private static StorageUsageItem MeasureCache(string id, string name, string path, Regex pattern, CancellationToken token)
        { return MeasureDirectory(id, name, path, true, token, file => pattern.IsMatch(System.IO.Path.GetFileName(file)), directory => true); }

        private static void MeasureUpdateCache(WorkspaceStoragePaths paths, CacheLocation location, List<StorageUsageItem> items, CancellationToken token)
        {
            StorageUsageItem measured;
            try
            {
                string pending = new AutomaticUpdateStore(paths.Updates, paths.UpdateCache).ReadPendingPackagePath();
                measured = MeasureDirectory(location.Id, location.Name, location.Directory, true, token,
                    file => location.Pattern.IsMatch(Path.GetFileName(file)) && (pending == null || !Same(file, pending)), directory => true);
                if (pending != null && File.Exists(LongPathFileSystem312.ForIo(pending)) && !HasReparseAncestor(pending))
                    items.Add(new StorageUsageItem { Id = "pending-update", Name = "Подготовленный пакет обновления", Path = pending,
                        Bytes = new FileInfo(LongPathFileSystem312.ForIo(pending)).Length, Files = 1, Description = "Сохраняется до установки или явного сброса подготовленного обновления." });
            }
            catch (Exception error) when (error is IOException || error is InvalidDataException || error is UnauthorizedAccessException
                || error is ArgumentException || error is InvalidOperationException || error is FormatException || error is OverflowException)
            {
                measured = MeasureCache(location.Id, location.Name, location.Directory, location.Pattern, token);
                measured.CanClear = false; measured.Error = "Состояние обновления не удалось проверить. Пакеты сохранены: " + error.Message;
            }
            measured.Description = location.Description;
            if (measured.Error == null && paths.CacheError != null) measured.Error = paths.CacheError;
            items.Add(measured);
        }

        private static void DeleteUpdateCache(WorkspaceStoragePaths paths, CacheLocation location, StorageCleanupResult result, CancellationToken token)
        {
            IDisposable lease;
            if (!TryCleanupLease(location.Directory, result, out lease)) return;
            using (lease)
            try
            {
                token.ThrowIfCancellationRequested();
                string pending = new AutomaticUpdateStore(paths.Updates, paths.UpdateCache).ReadPendingPackagePath();
                DeleteAllowedFiles(location.Directory, location.Pattern, result, token, pending);
            }
            catch (Exception error) when (error is IOException || error is InvalidDataException || error is UnauthorizedAccessException
                || error is ArgumentException || error is InvalidOperationException || error is FormatException || error is OverflowException)
            { result.Skipped++; AddError(result, "Кэш обновлений сохранён: состояние подготовленного пакета недоступно. " + error.Message); }
        }

        private static StorageUsageItem MeasureDirectory(string id, string name, string root, bool canClear, CancellationToken token,
            Func<string, bool> includeFile = null, Func<string, bool> skipDirectory = null)
        {
            var result = new StorageUsageItem { Id = id, Name = name, Path = root, CanClear = canClear };
            var pending = new Stack<string>(); pending.Push(root); int visited = 0;
            while (pending.Count > 0)
            {
                token.ThrowIfCancellationRequested(); string directory = pending.Pop();
                try
                {
                    if (!Directory.Exists(LongPathFileSystem312.ForIo(directory)))
                    {
                        if (File.Exists(LongPathFileSystem312.ForIo(directory))) { result.Skipped++; result.Error = "Вместо папки данных находится файл: " + directory; }
                        continue;
                    }
                    if (HasReparseAncestor(directory)) { result.Skipped++; continue; }
                    foreach (string entry in LongPathFileSystem312.EnumerateFileSystemEntries(directory))
                    {
                        token.ThrowIfCancellationRequested();
                        if (++visited > 250000) { result.Skipped++; return result; }
                        var attributes = File.GetAttributes(LongPathFileSystem312.ForIo(entry));
                        if ((attributes & FileAttributes.ReparsePoint) != 0) { result.Skipped++; continue; }
                        if ((attributes & FileAttributes.Directory) != 0)
                        { if (skipDirectory == null || !skipDirectory(entry)) pending.Push(entry); }
                        else if (includeFile == null || includeFile(entry))
                        { result.Bytes += new FileInfo(LongPathFileSystem312.ForIo(entry)).Length; result.Files++; }
                    }
                }
                catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
                { result.Skipped++; result.Error = error.Message; }
            }
            return result;
        }

        private static void DeleteCacheFiles(string root, Regex pattern, StorageCleanupResult result, CancellationToken token, DateTime? writtenBefore = null)
        {
            IDisposable lease;
            if (!TryCleanupLease(root, result, out lease)) return;
            using (lease) DeleteAllowedFiles(root, pattern, result, token, writtenBefore: writtenBefore);
        }
        private static bool TryCleanupLease(string root, StorageCleanupResult result, out IDisposable lease)
        {
            lease = null;
            try
            {
                if (HasReparseAncestor(root))
                { result.Skipped++; result.LinksSkipped++; AddError(result, "Ссылка пропущена: " + root); return false; }
                if (!Directory.Exists(LongPathFileSystem312.ForIo(root)))
                {
                    if (File.Exists(LongPathFileSystem312.ForIo(root))) { result.Skipped++; AddError(result, "Вместо папки кэша находится файл: " + root); }
                    return false;
                }
                string reason;
                if (!ApplicationCacheStorage311.TryAcquireCleanupLease(root, out lease, out reason))
                {
                    result.Skipped++;
                    if ((reason ?? "").StartsWith("Кэш используется", StringComparison.Ordinal)) result.InUse++;
                    else if ((reason ?? "").StartsWith("Ссылка", StringComparison.Ordinal)) result.LinksSkipped++;
                    AddError(result, reason); return false;
                }
                return true;
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { result.Skipped++; AddError(result, root + " · " + error.Message); return false; }
        }
        private static void DeleteAllowedFiles(string root, Regex pattern, StorageCleanupResult result, CancellationToken token, string protectedPath = null, DateTime? writtenBefore = null)
        {
            try
            {
                if (!Directory.Exists(LongPathFileSystem312.ForIo(root))) return;
                if (HasReparseAncestor(root)) { result.Skipped++; result.LinksSkipped++; return; }
                foreach (string path in LongPathFileSystem312.EnumerateFiles(root))
                {
                    token.ThrowIfCancellationRequested();
                    if (!pattern.IsMatch(Path.GetFileName(path))) continue;
                    if (protectedPath != null && Same(path, protectedPath)) continue;
                    try
                    {
                        if (HasReparseAncestor(path)) { result.Skipped++; result.LinksSkipped++; continue; }
                        if (writtenBefore.HasValue && File.GetLastWriteTimeUtc(LongPathFileSystem312.ForIo(path)) > writtenBefore.Value) { result.Skipped++; continue; }
                        if ((File.GetAttributes(LongPathFileSystem312.ForIo(path)) & FileAttributes.ReadOnly) != 0)
                            throw new UnauthorizedAccessException("Файл кэша доступен только для чтения; атрибуты сохранены.");
                        // Existing readers or writers make this open fail. The
                        // delete share permits removal through our own handle,
                        // without truncating a file that another operation uses.
                        using (var stream = new FileStream(LongPathFileSystem312.ForIo(path), FileMode.Open, FileAccess.Read, FileShare.Delete))
                        {
                            long length = stream.Length;
                            File.Delete(LongPathFileSystem312.ForIo(path)); result.Bytes += length; result.Files++;
                        }
                    }
                    catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
                    {
                        result.Skipped++; if (ApplicationCacheStorage311.IsSharingViolation(error)) result.InUse++;
                        AddError(result, path + " · " + error.Message);
                    }
                }
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { result.Skipped++; AddError(result, root + " · " + error.Message); }
        }
        private static void DeleteTemporary(string root, StorageCleanupResult result, CancellationToken token)
        {
            IDisposable lease;
            if (!TryCleanupLease(root, result, out lease)) return;
            using (lease)
            try
            {
                foreach (string directory in LongPathFileSystem312.EnumerateDirectories(root))
                {
                    token.ThrowIfCancellationRequested();
                    if (!TemporaryDirectoryName.IsMatch(Path.GetFileName(directory))) continue;
                    if (HasReparseAncestor(directory)) { result.Skipped++; result.LinksSkipped++; continue; }
                    DeleteAllowedFiles(directory, TemporaryFileName, result, token);
                    if (!LongPathFileSystem312.EnumerateFileSystemEntries(directory).Any()) Directory.Delete(LongPathFileSystem312.ForIo(directory), false);
                    else { result.Skipped++; AddError(result, "Незнакомые или занятые файлы сохранены: " + directory); }
                }
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { result.Skipped++; AddError(result, root + " · " + error.Message); }
        }
        private static void AddError(StorageCleanupResult result, string message)
        {
            if (string.IsNullOrEmpty(message) || result.Errors.Length >= 24 || result.Errors.Contains(message)) return;
            result.Errors = result.Errors.Concat(new[] { message }).ToArray();
        }
        private static bool HasReparseAncestor(string path)
        { return ApplicationCacheStorage311.HasReparseAncestor(path); }
        private static bool Same(string a, string b) { return string.Equals(LongPathFileSystem312.FullPath(a).TrimEnd(Path.DirectorySeparatorChar), LongPathFileSystem312.FullPath(b).TrimEnd(Path.DirectorySeparatorChar), StringComparison.OrdinalIgnoreCase); }
        internal static string SizeText(long bytes)
        {
            if (bytes < 1024) return bytes + " Б";
            if (bytes < 1024L * 1024) return (bytes / 1024d).ToString("0.0") + " КБ";
            if (bytes < 1024L * 1024 * 1024) return (bytes / (1024d * 1024)).ToString("0.0") + " МБ";
            return (bytes / (1024d * 1024 * 1024)).ToString("0.00") + " ГБ";
        }
    }
}
