using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

internal static class CacheStorage311RegressionTests
{
    private static readonly string[] Variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE" };
    private static readonly string Hash = new string('a', 64), ShortHash = new string('b', 16);

    internal static void Run(Action<bool, string> check)
    {
        var previous = Variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var currentField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object previousCurrent = currentField.GetValue(null);
        string root = Path.Combine(Path.GetTempPath(), "pianino-cache311-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(root);
        try
        {
            foreach (string name in Variables) Environment.SetEnvironmentVariable(name, null);
            CheckPaths(root, check);
            foreach (string name in Variables) Environment.SetEnvironmentVariable(name, null);
            var paths = WorkspaceStorage.Resolve(Path.Combine(root, "Application"), Path.Combine(root, "Local"));
            CheckConsumers(paths, check);
            CheckAtomicCoverPaths(root, check);
            CheckCleanup(paths, check);
            CheckLegacyDownloads(paths, check);
            CheckLeases(paths, check);
            CheckPendingUpdates(paths, check);
            CheckReadOnly(root, paths, check);
            CheckLinks(root, paths, check);
            CheckLongPaths(root, check);
        }
        finally
        {
            foreach (var pair in previous) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            currentField.SetValue(null, previousCurrent);
            try { Directory.Delete(LongPathFileSystem312.ForIo(root), true); } catch { }
        }
    }

    private static void CheckPaths(string root, Action<bool, string> check)
    {
        string app = Path.Combine(root, "PathsApp"), local = Path.Combine(root, "PathsLocal"); Directory.CreateDirectory(app);
        var ordinary = WorkspaceStorage.Resolve(app, local);
        check(ordinary.CacheRoot == Path.Combine(app, "Cache") && Inside(ordinary.CacheRoot, ordinary.CacheProfile)
            && ordinary.Browser == Path.Combine(ordinary.CacheProfile, "WebView2") && !Directory.Exists(ordinary.CacheRoot),
            "normal installation resolves every default file-cache scope beside the executable without creating data while resolving paths");
        File.WriteAllText(Path.Combine(app, WorkspaceStorage.PortableMarker), "");
        var portable = WorkspaceStorage.Resolve(app, local);
        check(portable.Portable && ordinary.Portable && portable.CacheRoot == ordinary.CacheRoot && portable.CacheProfile == ordinary.CacheProfile
            && portable.Settings == Path.Combine(app, "UserData") && portable.Settings == ordinary.Settings
            && portable.Playlist == ordinary.Playlist && portable.Browser == ordinary.Browser && !Inside(portable.CacheRoot, portable.Originals)
            && !Directory.Exists(portable.Settings) && !Directory.Exists(portable.CacheRoot),
            "3174 compatibility marker retains identical app-local data/cache identities without creating data during discovery");
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(root, "OtherSettings"));
        Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", Path.Combine(root, "OtherMusic"));
        var other = WorkspaceStorage.Resolve(app, local);
        check(other.CacheProfile != portable.CacheProfile && other.CacheProfile != ordinary.CacheProfile
            && other.UpdateCache == UpdateDownloadCache.ForProfile(app, other.Settings, other.Playlist),
            "different explicit music/settings profiles cannot share cache content and the independent updater derives the identical scope");
        string explicitBrowser = Path.Combine(root, "ChosenBrowser"); Environment.SetEnvironmentVariable("PIANINO_BROWSER_PROFILE", explicitBrowser);
        var overridden = WorkspaceStorage.Resolve(app, local);
        check(overridden.Browser == explicitBrowser && overridden.CacheProfile == other.CacheProfile,
            "a deliberately selected browser profile remains explicit without relocating the other caches");
    }

    private static void CheckConsumers(WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        var query = new OnlineSequencerCatalogQuery { Search = "cache fixture", Page = 1 };
        var page = new OnlineSequencerCatalogPage { Page = 1, HasMore = false };
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 42, Title = "Cache fixture" });
        var disk = new OnlineCatalogDiskStore(paths.Catalog, cacheDirectory: paths.CatalogCache);
        disk.StorePage(query, page, CancellationToken.None);
        disk.SaveView(new CatalogViewState { QueryUrl = query.Url, FirstPage = 1, SelectedId = 42 });
        var song = new VirtualPianoImportResult { SourceUrl = "https://onlinesequencer.net/42", Title = "Cache fixture", DurationMs = 100,
            TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { StartMs = 0, DurationMs = 100, MidiNoteNumber = 60, Velocity = 90, Character = 't' } } };
        disk.StoreSong(new Uri(song.SourceUrl), song, CancellationToken.None);
        OnlineSequencerCatalogPage restored; DateTime saved;
        check(Directory.GetFiles(paths.CatalogCache, "*.page.json").Length == 1 && File.Exists(Path.Combine(paths.CatalogCache, "os-42.song.json"))
            && File.Exists(Path.Combine(paths.CatalogCache, "os-42.song.json.card")) && File.Exists(Path.Combine(paths.Catalog, "view.json"))
            && Directory.GetFiles(paths.Catalog, "*.page.json").Length == 0 && !File.Exists(Path.Combine(paths.Catalog, "os-42.song.json"))
            && disk.TryPage(query, out restored, out saved) && restored.Items.Single().Id == 42,
            "catalog writer separates regenerated pages/song payloads from the user's durable view and reads the new cache normally");
        string savedView = File.ReadAllText(Path.Combine(paths.Catalog, "view.json"));
        var cleaned = WorkspaceStorage.ClearCaches(paths, new[] { "pages", "catalog-songs" }, CancellationToken.None);
        check(cleaned.Files == 3 && disk.LocalSongUrls().Count == 0 && disk.TrySong(new Uri(song.SourceUrl), CancellationToken.None) == null
            && !disk.TryPage(query, out restored, out saved) && File.ReadAllText(Path.Combine(paths.Catalog, "view.json")) == savedView && disk.ReadView().SelectedId == 42,
            "clearing the new catalog cache invalidates real reads and local availability while retaining the selected catalog view");

        byte[] automatic = Cover(Color.Teal), manual = Cover(Color.Coral);
        var metadata = new SongMetadataStore(paths.Metadata, automaticCoverDirectory: paths.AutomaticCovers);
        var request = new SongMetadataRequest { EntryId = new string('1', 32), Title = "Original title" };
        metadata.Remember(request, new SongMetadata { Title = "Known title", CoverBytes = automatic }, null, false);
        metadata.SetUserTitle(request, "My title"); metadata.SetUserCover(request, manual);
        check(Directory.GetFiles(paths.AutomaticCovers, "auto-*.image").Length == 1
            && Directory.GetFiles(Path.Combine(paths.Metadata, "covers"), "auto-*.image").Length == 0
            && Directory.GetFiles(Path.Combine(paths.Metadata, "covers"), "user-*.image").Length == 1,
            "metadata writer puts automatic artwork beside the app and keeps manually selected artwork in the protected user profile");
        string[] userFiles = Directory.GetFiles(paths.Metadata, "*", SearchOption.AllDirectories); var userBefore = userFiles.ToDictionary(path => path, File.ReadAllBytes);
        WorkspaceStorage.ClearCaches(paths, new[] { "covers" }, CancellationToken.None);
        var record = metadata.Read(request);
        check(record.Title == "My title" && record.IsUserTitle && record.IsUserCover && record.CoverBytes.SequenceEqual(manual)
            && userFiles.All(path => userBefore[path].SequenceEqual(File.ReadAllBytes(path))),
            "clearing automatic covers preserves manual title, original manual image bytes and every metadata JSON/backup");
    }

    private static void CheckAtomicCoverPaths(string root, Action<bool, string> check)
    {
        string directory = Path.Combine(root, "CoverAtomicBoundary");
        directory = Path.Combine(directory, new string('m', Math.Max(1, 144 - directory.Length - 1)));
        string userDirectory = Path.Combine(directory, "covers"), cache = Path.Combine(root, "CoverAtomicCache");
        string expectedCoverShape = Path.Combine(userDirectory, "user-" + new string('a', 64) + "-" + new string('b', 16) + ".image");
        check(expectedCoverShape.Length < 260 && expectedCoverShape.Length + 37 > 260,
            "manual cover fixture keeps the full published name below MAX_PATH while its atomic GUID temporary crosses the Windows limit");
        byte[] automatic = Cover(Color.Teal), manual = Cover(Color.Coral);
        var request = new SongMetadataRequest { EntryId = new string('6', 32), Title = "Atomic cover boundary" };
        var metadata = new SongMetadataStore(directory, automaticCoverDirectory: cache);
        metadata.Remember(request, new SongMetadata { Title = request.Title, CoverBytes = automatic }, null, false);
        metadata.SetUserCover(request, manual);
        var restored = new SongMetadataStore(directory, automaticCoverDirectory: cache).Read(request);
        string[] userCovers = Directory.GetFiles(LongPathFileSystem312.ForIo(userDirectory), "user-*.image");
        check(userCovers.Length == 1 && Path.GetFileName(userCovers[0]).StartsWith("user-" + SongMetadataStore.Hash(request.Identity) + "-", StringComparison.Ordinal)
            && restored.Identity == request.Identity && restored.IsUserCover && restored.HasCover && restored.CoverBytes.SequenceEqual(manual)
            && File.ReadAllBytes(userCovers[0]).SequenceEqual(manual)
            && Directory.GetFiles(LongPathFileSystem312.ForIo(cache), "auto-*.image").Length == 1
            && Directory.GetFiles(LongPathFileSystem312.ForIo(cache), "user-*.image").Length == 0
            && Directory.GetFiles(LongPathFileSystem312.ForIo(userDirectory), "auto-*.image").Length == 0,
            "manual artwork survives an atomic temporary beyond MAX_PATH with its complete identity while automatic artwork remains in the separate cache");

        string target = Path.Combine(userDirectory, new string('t', 88) + ".state");
        byte[] first = { 1, 2, 3 }, second = { 4, 5, 6 }, third = { 7, 8, 9 };
        PlaylistWorkspace.AtomicWrite(target, first);
        PlaylistWorkspace.AtomicWrite(target, second);
        PlaylistWorkspace.AtomicWrite(LongPathFileSystem312.ForIo(target), third, preserveBackup: true);
        check(File.ReadAllBytes(LongPathFileSystem312.ForIo(target)).SequenceEqual(third)
            && File.ReadAllBytes(LongPathFileSystem312.ForIo(target + ".bak")).SequenceEqual(first)
            && !LongPathFileSystem312.EnumerateFiles(userDirectory).Any(path => path.EndsWith(".tmp", StringComparison.Ordinal)),
            "long atomic temporaries publish complete replacements, retain the previous committed backup during recovery and leave no temporary files");
        bool cancelled = false;
        using (var cancellation = new CancellationTokenSource())
        {
            cancellation.Cancel();
            try { PlaylistWorkspace.AtomicWrite(target, first, token: cancellation.Token); }
            catch (OperationCanceledException) { cancelled = true; }
        }
        check(cancelled && File.ReadAllBytes(LongPathFileSystem312.ForIo(target)).SequenceEqual(third)
            && File.ReadAllBytes(LongPathFileSystem312.ForIo(target + ".bak")).SequenceEqual(first)
            && !LongPathFileSystem312.EnumerateFiles(userDirectory).Any(path => path.EndsWith(".tmp", StringComparison.Ordinal)),
            "cancelling a long atomic write preserves the current file and its committed backup without a temporary leak");

        string blocked = target + "-blocked", sentinel = Path.Combine(blocked, "keep.bin");
        Directory.CreateDirectory(LongPathFileSystem312.ForIo(blocked));
        File.WriteAllBytes(LongPathFileSystem312.ForIo(sentinel), first);
        bool rejected = false;
        try { PlaylistWorkspace.AtomicWrite(blocked, second); }
        catch (Exception error) when (error is IOException || error is UnauthorizedAccessException) { rejected = true; }
        check(rejected && File.ReadAllBytes(LongPathFileSystem312.ForIo(sentinel)).SequenceEqual(first)
            && File.ReadAllBytes(LongPathFileSystem312.ForIo(target)).SequenceEqual(third)
            && File.ReadAllBytes(LongPathFileSystem312.ForIo(target + ".bak")).SequenceEqual(first)
            && !LongPathFileSystem312.EnumerateFiles(userDirectory).Any(path => path.EndsWith(".tmp", StringComparison.Ordinal)),
            "a blocked long atomic publication removes only its owned temporary and preserves existing user files and backups");
    }

    private static void CheckCleanup(WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        string page = Path.Combine(paths.CatalogCache, Hash + ".page.json"), cover = Path.Combine(paths.AutomaticCovers, "auto-" + Hash + "-" + ShortHash + ".image");
        string download = Path.Combine(paths.DownloadCache, new string('c', 32) + ".sequence");
        string temp = Path.Combine(paths.TemporaryCache, "library-import-" + new string('d', 32), new string('e', 32) + ".autoplay");
        string legacyPage = Path.Combine(paths.Catalog, new string('f', 64) + ".page.json"), legacySong = Path.Combine(paths.Catalog, "os-99.song.json");
        string legacyCover = Path.Combine(paths.Metadata, "covers", "auto-" + new string('d', 64) + "-" + ShortHash + ".image");
        var disposable = new[] { page, cover, download, temp, legacyPage, legacySong, legacyCover };
        foreach (string file in disposable) Write(file, "derived " + Path.GetFileName(file));
        var protectedFiles = new[] {
            Path.Combine(paths.Playlist, "my-song.autoplay"), Path.Combine(paths.Playlist, "workspace.json"),
            Path.Combine(paths.Originals, Hash + ".mid"), Path.Combine(paths.Metadata, "covers", "user-" + Hash + "-" + ShortHash + ".image"),
            Path.Combine(paths.CatalogCache, "personal-notes.txt"), Path.Combine(paths.CatalogCache, "nested", Hash + ".page.json"),
            Path.Combine(paths.TemporaryCache, "not-an-import", new string('e', 32) + ".autoplay"),
            Path.Combine(paths.TemporaryCache, "library-retry-" + new string('f', 32), "unknown-important.txt"),
            Path.Combine(paths.Catalog, "view.json"), Path.Combine(paths.Workspace, "history.json"), Path.Combine(paths.Browser, "Default", "Cookies")
        };
        foreach (string file in protectedFiles) if (!File.Exists(file)) Write(file, "user data " + Path.GetFileName(file));
        var before = protectedFiles.ToDictionary(path => path, File.ReadAllBytes);
        var measured = WorkspaceStorage.Measure(paths, 1234, CancellationToken.None);
        check(measured.Single(item => item.Id == "pages").Bytes == new FileInfo(page).Length
            && measured.Single(item => item.Id == "legacy-pages").Bytes == new FileInfo(legacyPage).Length
            && measured.Single(item => item.Id == "temporary").Files == 1
            && measured.Single(item => item.Id == "catalog-songs").LimitBytes == OnlineCatalogDiskStore.MaximumSongCacheBytes,
            "cleanup preview counts only eligible files, separates legacy data and reports actual cache limits");
        bool rejected = false;
        try { WorkspaceStorage.ClearCaches(paths, new[] { "pages", "originals" }, CancellationToken.None); } catch (InvalidOperationException) { rejected = true; }
        check(rejected && File.Exists(page), "an attempt to include protected data is rejected before deleting an otherwise valid selected cache");
        using (var cancellation = new CancellationTokenSource())
        {
            cancellation.Cancel(); rejected = false;
            try { WorkspaceStorage.ClearCaches(paths, new[] { "pages", "covers" }, cancellation.Token); } catch (OperationCanceledException) { rejected = true; }
            check(rejected && disposable.All(File.Exists), "pre-cancelled cleanup leaves every selected cache untouched");
        }
        var result = WorkspaceStorage.ClearCaches(paths,
            new[] { "pages", "covers", "downloads", "temporary", "legacy-pages", "legacy-catalog-songs", "legacy-covers" }, CancellationToken.None);
        check(result.Files == disposable.Length && disposable.All(path => !File.Exists(path)) && !Directory.Exists(Path.GetDirectoryName(temp)),
            "current and legacy cleanup removes only recognized derived payloads and removes an emptied owned import folder");
        check(protectedFiles.All(path => File.Exists(path) && File.ReadAllBytes(path).SequenceEqual(before[path]))
            && Directory.Exists(Path.Combine(paths.TemporaryCache, "not-an-import")),
            "cleanup preserves musical source files, originals, collections, history, user images, cookies and unknown/nested cache-folder content byte-for-byte");
    }

    private static void CheckLeases(WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        string page = Path.Combine(paths.CatalogCache, Hash + ".page.json"); Write(page, "active cache");
        using (ApplicationCacheStorage311.AcquireLease(paths.CatalogCache))
        {
            var busy = WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, CancellationToken.None);
            check(busy.Files == 0 && busy.InUse == 1 && busy.Skipped == 1 && busy.Errors.Length > 0 && File.Exists(page),
                "an active shared cache lease prevents cleanup and reports the skipped operation without truncation");
        }
        IDisposable exclusive; string reason;
        bool acquired = ApplicationCacheStorage311.TryAcquireCleanupLease(paths.CatalogCache, out exclusive, out reason);
        try
        {
            bool blocked = false; try { using (ApplicationCacheStorage311.AcquireLease(paths.CatalogCache)) { } } catch (IOException) { blocked = true; }
            check(acquired && blocked, "a cache cleanup lease prevents a concurrent writer from entering its atomic write");
        }
        finally { exclusive?.Dispose(); }
        using (var activeFile = new FileStream(page, FileMode.Open, FileAccess.Read, FileShare.None))
        {
            var busy = WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, CancellationToken.None);
            check(busy.Files == 0 && busy.Skipped >= 1 && File.Exists(page),
                "an externally held payload file is preserved even when it has no application lease");
        }
        check(WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, CancellationToken.None).Files == 1 && !File.Exists(page),
            "releasing the active file permits a later cleanup with accurate deleted-file accounting");
    }

    private static void CheckLegacyDownloads(WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        paths.LegacyDownloads = Path.Combine(Path.GetDirectoryName(paths.Application), "LegacyTempFixture");
        string old = Path.Combine(paths.LegacyDownloadCache, new string('1', 32) + ".sequence");
        string fresh = Path.Combine(paths.LegacyDownloadCache, new string('2', 32) + ".sequence");
        string nested = Path.Combine(paths.LegacyDownloadCache, "nested", new string('3', 32) + ".sequence");
        string unknown = Path.Combine(paths.LegacyDownloadCache, "my-music.sequence");
        foreach (string path in new[] { old, fresh, nested, unknown }) Write(path, "preserved unless old owned payload");
        File.SetLastWriteTimeUtc(old, DateTime.UtcNow.AddDays(-2)); File.SetLastWriteTimeUtc(nested, DateTime.UtcNow.AddDays(-2));
        var preview = WorkspaceStorage.Measure(paths, 0, CancellationToken.None).Single(item => item.Id == "legacy-downloads");
        check(preview.Files == 1 && preview.Bytes == new FileInfo(old).Length && preview.Description.Contains("24"),
            "legacy temporary-download preview includes only old GUID.sequence files in the one exact legacy folder");
        var result = WorkspaceStorage.ClearCaches(paths, new[] { "legacy-downloads" }, CancellationToken.None);
        check(result.Files == 1 && !File.Exists(old) && File.Exists(fresh) && File.Exists(nested) && File.Exists(unknown),
            "legacy temporary cleanup preserves recent possibly active downloads, user filenames and every nested folder");
    }

    private static void CheckPendingUpdates(WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        string pending = Path.Combine(paths.UpdateCache, new string('1', 32) + ".zip");
        string old = Path.Combine(paths.UpdateCache, new string('2', 32) + ".zip"), partial = Path.Combine(paths.UpdateCache, new string('3', 32) + ".partial");
        string unknown = Path.Combine(paths.UpdateCache, "my-backup.zip");
        foreach (string path in new[] { pending, old, partial, unknown }) Write(path, Path.GetFileName(path));
        var store = new AutomaticUpdateStore(paths.Updates, paths.UpdateCache);
        store.Write(new AutomaticUpdateState { PackagePath = pending, SignedFeed = new SignedUpdateFeed { SchemaVersion = 1 } });
        // There is deliberately no coordinator or process-local lease here.
        var cleaned = WorkspaceStorage.ClearCaches(paths, new[] { "updates-cache" }, CancellationToken.None);
        check(cleaned.Files == 2 && File.Exists(pending) && File.Exists(unknown) && !File.Exists(old) && !File.Exists(partial)
            && new AutomaticUpdateStore(paths.Updates, paths.UpdateCache).ReadPendingPackagePath() == pending,
            "durable pending state protects a prepared update without a live coordinator while stale GUID ZIP/partial files are removable");
        Write(old, "must remain"); store.Write(new AutomaticUpdateState { PackagePath = pending, SignedFeed = null });
        cleaned = WorkspaceStorage.ClearCaches(paths, new[] { "updates-cache" }, CancellationToken.None);
        check(cleaned.Files == 0 && cleaned.Errors.Length > 0 && File.Exists(old) && File.Exists(pending),
            "malformed partial pending state blocks update-cache cleanup instead of treating the prepared ZIP as disposable");
        store.Write(new AutomaticUpdateState());
    }

    private static void CheckReadOnly(string root, WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        string page = Path.Combine(paths.CatalogCache, Hash + ".page.json"); Write(page, "read only"); File.SetAttributes(page, File.GetAttributes(page) | FileAttributes.ReadOnly);
        try
        {
            var result = WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, CancellationToken.None);
            check(result.Files == 0 && result.Skipped == 1 && result.Errors.Length > 0 && File.ReadAllText(page) == "read only"
                && (File.GetAttributes(page) & FileAttributes.ReadOnly) != 0,
                "cleanup reports read-only payloads without changing their attributes or claiming to have freed their bytes");
        }
        finally { File.SetAttributes(page, FileAttributes.Normal); }
        string app = Path.Combine(root, "BlockedApp"), local = Path.Combine(root, "BlockedLocal"); Directory.CreateDirectory(app); Write(Path.Combine(app, "Cache"), "blocking sentinel");
        var blocked = WorkspaceStorage.Resolve(app, local); string warning = WorkspaceStorage.CheckCacheWritable(blocked);
        var blockedCleanup = WorkspaceStorage.ClearCaches(blocked, new[] { "pages" }, CancellationToken.None);
        check(warning != null && warning.Contains(blocked.CacheRoot) && !Directory.Exists(local) && File.ReadAllText(blocked.CacheRoot) == "blocking sentinel",
            "unwritable beside-app cache has an explicit location error and never silently creates an AppData fallback");
        check(blockedCleanup.Files == 0 && blockedCleanup.Errors.Length > 0,
            "cleanup reports an unavailable cache root instead of claiming that inaccessible empty-looking categories were successfully cleaned");
        var metadata = new SongMetadataStore(Path.Combine(root, "WritableMetadata"), automaticCoverDirectory: blocked.AutomaticCovers);
        var request = new SongMetadataRequest { EntryId = new string('9', 32), Title = "Still usable" }; byte[] cover = Cover(Color.Green);
        var record = metadata.Remember(request, new SongMetadata { CoverBytes = cover }, null, false);
        metadata.SetUserTitle(request, "Manual title still works");
        check(record.HasCover && record.CacheWarning != null && metadata.Read(request).Title == "Manual title still works"
            && !Directory.Exists(Path.Combine(root, "WritableMetadata", "covers")) && !Directory.Exists(local),
            "automatic-cover cache failure retains the fetched image in memory and leaves manual metadata editing operational without a fallback cache");
    }

    private static void CheckLinks(string root, WorkspaceStoragePaths paths, Action<bool, string> check)
    {
        if (Environment.OSVersion.Platform != PlatformID.Unix && Environment.OSVersion.Platform != PlatformID.MacOSX
            && Environment.OSVersion.Platform != PlatformID.Win32NT) return;
        string outside = Path.Combine(root, "ExternalOriginal"), link = Path.Combine(paths.AutomaticCovers, "auto-" + Hash + "-" + ShortHash + ".image");
        Write(outside, "external original bytes"); Directory.CreateDirectory(paths.AutomaticCovers);
        using (OwnedFileSystemLink3170.Create(root, outside, link, false))
        {
            var result = WorkspaceStorage.ClearCaches(paths, new[] { "covers" }, CancellationToken.None);
            check(result.Files == 0 && result.LinksSkipped == 1 && File.ReadAllText(outside) == "external original bytes",
                "an allowlisted cache filename that is a filesystem link is skipped without touching the linked source");
        }
        string linkedApp = Path.Combine(root, "LinkedApp"); Directory.CreateDirectory(linkedApp);
        string externalCache = Path.Combine(root, "ExternalCache"); Directory.CreateDirectory(externalCache);
        string cacheLink = Path.Combine(linkedApp, "Cache");
        using (OwnedFileSystemLink3170.Create(root, externalCache, cacheLink, true))
        {
            var linked = WorkspaceStorage.Resolve(linkedApp, Path.Combine(root, "LinkedLocal")); bool rejected = false;
            try { using (ApplicationCacheStorage311.AcquireLease(linked.CatalogCache)) { } } catch (IOException) { rejected = true; }
            check(rejected && Directory.GetFileSystemEntries(externalCache).Length == 0,
                "a linked cache ancestor cannot redirect new cache writes into an unrelated directory");
        }
    }

    private static void CheckLongPaths(string root, Action<bool, string> check)
    {
        string app = Path.Combine(root, "LongCacheApplication");
        while (app.Length < 280) app = Path.Combine(app, new string('d', 48));
        var paths = WorkspaceStorage.Resolve(app, Path.Combine(root, "LongCacheLocal"));
        paths.LegacyDownloads = Path.Combine(root, "LongCacheLegacyTemp");
        string warning = WorkspaceStorage.CheckCacheWritable(paths);
        check(paths.CacheProfile.Length > 260 && warning == null
            && Directory.Exists(LongPathFileSystem312.ForIo(paths.CacheProfile))
            && LongPathFileSystem312.EnumerateFileSystemEntries(paths.CacheProfile)
                .All(path => !Path.GetFileName(path).StartsWith(".write-probe-", StringComparison.Ordinal)),
            "startup probes a cache profile beyond MAX_PATH beside the application and removes its long temporary write probe");

        string page = Path.Combine(paths.CatalogCache, Hash + ".page.json"), unknown = Path.Combine(paths.CatalogCache, "personal.page.json");
        foreach (string path in new[] { page, unknown })
        {
            Directory.CreateDirectory(LongPathFileSystem312.ForIo(Path.GetDirectoryName(path)));
            File.WriteAllText(LongPathFileSystem312.ForIo(path), "long-path-cache");
        }
        var measured = WorkspaceStorage.Measure(paths, 0, CancellationToken.None).Single(item => item.Id == "pages");
        check(page.Length > 340 && measured.Files == 1 && measured.Bytes == 15 && measured.Error == null,
            "storage accounting reads allowlisted cache payloads beyond MAX_PATH and excludes unknown personal files");
        using (ApplicationCacheStorage311.AcquireLease(paths.CatalogCache))
        {
            IDisposable cleanup; string reason;
            bool acquired = ApplicationCacheStorage311.TryAcquireCleanupLease(LongPathFileSystem312.ForIo(paths.CatalogCache), out cleanup, out reason);
            cleanup?.Dispose();
            var busy = WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, CancellationToken.None);
            check(!acquired && reason != null && busy.Files == 0 && busy.InUse == 1
                && File.ReadAllText(LongPathFileSystem312.ForIo(page)) == "long-path-cache",
                "logical and extended spellings share a long-path lease and prevent concurrent cleanup without changing file bytes");
        }
        var cleaned = WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, CancellationToken.None);
        check(cleaned.Files == 1 && cleaned.Bytes == 15 && cleaned.Errors.Length == 0
            && !File.Exists(LongPathFileSystem312.ForIo(page))
            && File.ReadAllText(LongPathFileSystem312.ForIo(unknown)) == "long-path-cache",
            "storage cleanup removes only an allowlisted deep cache payload after its lease is released");

        byte[] automatic = Cover(Color.Teal), manual = Cover(Color.Coral);
        var metadata = new SongMetadataStore(paths.Metadata, automaticCoverDirectory: paths.AutomaticCovers);
        var request = new SongMetadataRequest { EntryId = new string('7', 32), Title = "Deep automatic artwork" };
        var remembered = metadata.Remember(request, new SongMetadata { Title = request.Title, CoverBytes = automatic }, null, false);
        var reopened = new SongMetadataStore(paths.Metadata, automaticCoverDirectory: LongPathFileSystem312.ForIo(paths.AutomaticCovers));
        var automaticRecord = reopened.Read(request);
        check(paths.AutomaticCovers.Length > 260 && remembered.CacheWarning == null && remembered.HasCover
            && automaticRecord.HasCover && automaticRecord.CoverBytes.SequenceEqual(automatic)
            && automaticRecord.Revision == remembered.Revision && automaticRecord.Revision > 0 && automaticRecord.Title == request.Title
            && Directory.EnumerateFiles(LongPathFileSystem312.ForIo(paths.AutomaticCovers), "auto-*.image").Count() == 1,
            "automatic artwork is written and reread from a deep beside-application cache without falling back to memory-only artwork");
        metadata.SetUserTitle(request, "My deep artwork title"); metadata.SetUserCover(request, manual);
        string[] userFiles = Directory.GetFiles(LongPathFileSystem312.ForIo(paths.Metadata), "*", SearchOption.AllDirectories);
        var userBefore = userFiles.ToDictionary(path => path, File.ReadAllBytes);
        var clearedArtwork = WorkspaceStorage.ClearCaches(paths, new[] { "covers" }, CancellationToken.None);
        var retained = reopened.Read(request);
        check(clearedArtwork.Files == 1 && clearedArtwork.Errors.Length == 0 && retained.Title == "My deep artwork title"
            && retained.IsUserCover && retained.HasCover && retained.CoverBytes.SequenceEqual(manual)
            && userFiles.All(path => userBefore[path].SequenceEqual(File.ReadAllBytes(path))),
            "clearing deep automatic artwork preserves the manual cover and every durable metadata file byte-for-byte");

        if (Environment.OSVersion.Platform == PlatformID.Unix || Environment.OSVersion.Platform == PlatformID.MacOSX
            || Environment.OSVersion.Platform == PlatformID.Win32NT)
        {
            string outside = Path.Combine(root, "LongCacheOutside"), link = Path.Combine(paths.CatalogCache, "linked-ancestor");
            Directory.CreateDirectory(outside);
            using (OwnedFileSystemLink3170.Create(root, outside, link, true))
            {
                string child = Path.Combine(link, "does-not-exist", "cache");
                bool rejected = false;
                try { using (ApplicationCacheStorage311.AcquireLease(child)) { } } catch (IOException) { rejected = true; }
                check(ApplicationCacheStorage311.HasReparseAncestor(child) && rejected && Directory.GetFileSystemEntries(outside).Length == 0,
                    "long-path ancestor checks reject a deep link even when its requested descendants do not exist");
            }
        }
    }

    private static bool Inside(string root, string path) { return path.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase); }
    private static void Write(string path, string content) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path, content); }
    private static byte[] Cover(Color color)
    { using (var bitmap = new Bitmap(4, 4)) using (var graphics = Graphics.FromImage(bitmap)) using (var output = new MemoryStream())
        { graphics.Clear(color); bitmap.Save(output, ImageFormat.Png); return output.ToArray(); } }
}
