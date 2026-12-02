using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

internal static class WorkspaceStorageRegressionTests
{
    private static readonly string[] Variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE" };

    public static void Run(Action<bool, string> check)
    {
        var previous = Variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var currentField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object previousCurrent = currentField.GetValue(null);
        string work = Path.Combine(Path.GetTempPath(), "PianinoStorage-" + Guid.NewGuid().ToString("N"));
        try
        {
            foreach (string name in Variables) Environment.SetEnvironmentVariable(name, null);
            string app = Path.Combine(work, "App"), local = Path.Combine(work, "Local"); Directory.CreateDirectory(app);
            var paths = WorkspaceStorage.Resolve(app, local);
            check(paths.Portable && paths.CommonProfile == Path.Combine(app, "UserData") && paths.Settings == paths.CommonProfile &&
                paths.Playlist == Path.Combine(paths.CommonProfile, "playlist") && paths.Browser == Path.Combine(paths.CacheProfile, "WebView2")
                && paths.LegacyBrowser == Path.Combine(local, "PianinoStudio", "WebView2"),
                "ordinary startup selects application-local user data and retains the old browser location only as a migration source");
            check(!Directory.Exists(local), "resolving storage paths does not create or mutate a profile");
            WorkspaceStorage.Initialize(app, local, CancellationToken.None);
            check(Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE") == paths.Settings
                && Variables.All(name => !string.IsNullOrEmpty(Environment.GetEnvironmentVariable(name))),
                "normal startup exports verified local paths for isolated settings and inherited helpers");
            File.WriteAllText(Path.Combine(app, WorkspaceStorage.PortableMarker), "");
            paths = WorkspaceStorage.Resolve(app, local); string profile = Path.Combine(app, "UserData");
            check(paths.Portable && paths.CommonProfile == profile && paths.Settings == profile && paths.Playlist == Path.Combine(profile, "playlist") &&
                paths.Browser == Path.Combine(paths.CacheProfile, "WebView2") && paths.LegacyBrowser == Path.Combine(profile, "browser") && paths.Logs == Path.Combine(profile, "logs") &&
                paths.Updates == Path.Combine(profile, "updates") && paths.Originals == Path.Combine(profile, "workspace", "original-midi"),
                "portable mode keeps user data in UserData and uses a separate Cache profile beside the executable");
            WorkspaceStorage.Initialize(app, local, CancellationToken.None);
            check(Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT") == profile &&
                Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE") == paths.Settings &&
                Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE") == paths.Playlist &&
                Environment.GetEnvironmentVariable("PIANINO_BROWSER_PROFILE") == paths.Browser &&
                Environment.GetEnvironmentVariable("PIANINO_LOGS_PROFILE") == paths.Logs && WorkspaceStorage.Current.Portable,
                "portable startup exports resolved component roots for inherited updater and browser processes");
            check(Directory.Exists(profile) && Directory.GetFiles(profile, ".write-probe-*").Length == 0,
                "portable startup checks profile writability and removes its temporary probe");
            foreach (string name in Variables) Environment.SetEnvironmentVariable(name, null);
            string explicitProfile = Path.Combine(work, "Explicit");
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", explicitProfile);
            Environment.SetEnvironmentVariable("PIANINO_BROWSER_PROFILE", Path.Combine(work, "BrowserOverride"));
            var selected = WorkspaceStorage.Resolve(app, local);
            check(selected.Settings == explicitProfile && selected.Playlist == Path.Combine(explicitProfile, "playlist") &&
                selected.Browser == Path.Combine(work, "BrowserOverride"), "explicit common profile and narrower component overrides retain their priority");
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", null); Environment.SetEnvironmentVariable("PIANINO_BROWSER_PROFILE", null);

            string hash = new string('a', 64), shortHash = new string('b', 16);
            string page = Path.Combine(paths.CatalogCache, hash + ".page.json");
            string cover = Path.Combine(paths.AutomaticCovers, "auto-" + hash + "-" + shortHash + ".image");
            Write(page, "12345"); Write(page + ".bak", "123"); Write(cover, "1234567"); Write(cover + ".bak", "1234");
            var protectedFiles = new[] {
                Path.Combine(paths.Playlist, "songs", "my-song.autoplay"),
                Path.Combine(paths.Playlist, "collections.json"),
                Path.Combine(paths.Catalog, "os-123.song.json"), Path.Combine(paths.Catalog, "os-123.song.json.card"),
                Path.Combine(paths.Catalog, "view.json"), Path.Combine(paths.Catalog, "nested", hash + ".page.json"),
                Path.Combine(paths.Metadata, hash + ".json"),
                Path.Combine(paths.Metadata, "covers", "user-" + hash + "-" + shortHash + ".image"),
                Path.Combine(paths.Metadata, "covers", "auto-unknown.image"),
                Path.Combine(paths.Originals, "original.mid"), Path.Combine(paths.Workspace, "history.json"),
                Path.Combine(paths.Settings, "settings.json"), Path.Combine(paths.Browser, "Cookies"),
                Path.Combine(paths.Logs, "playback.log"), Path.Combine(paths.Updates, "downloads", "pending.zip")
            };
            foreach (string path in protectedFiles) Write(path, "user-data:" + Path.GetFileName(path));
            var before = protectedFiles.ToDictionary(path => path, File.ReadAllBytes);
            var measured = WorkspaceStorage.Measure(paths, 4096, CancellationToken.None);
            check(measured.Single(item => item.Id == "pages").Bytes == 8 && measured.Single(item => item.Id == "pages").Files == 2 &&
                measured.Single(item => item.Id == "covers").Bytes == 11,
                "storage totals use actual allowlisted cache file sizes and exclude nested or manual files from cleanup estimates");
            check(measured.Single(item => item.Id == "preparation").Estimated && measured.Single(item => item.Id == "preparation").Bytes == 4096 &&
                measured.Where(item => item.CanClear).Select(item => item.Id).OrderBy(id => id).SequenceEqual(new[] {
                    "catalog-songs", "covers", "downloads", "legacy-catalog-songs", "legacy-covers", "legacy-downloads", "legacy-pages", "pages", "preparation", "recognition-completed-cache", "recognition-obsolete-runtime", "temporary", "updates-cache" }),
                "only explicitly listed regenerated current/legacy caches, verified completed recognition scratch, redundant runtime files and preparation memory can be selected for cleanup; actual: "
                    + string.Join(", ", measured.Where(item => item.CanClear).Select(item => item.Id).OrderBy(id => id)));
            check(Rejects(() => WorkspaceStorage.ClearCaches(paths, new[] { "pages", "originals" }, CancellationToken.None)) && File.Exists(page),
                "an invalid protected cleanup category is rejected before any cache deletion");
            using (var cancellation = new CancellationTokenSource())
            {
                cancellation.Cancel();
                check(Rejects(() => WorkspaceStorage.ClearCaches(paths, new[] { "pages" }, cancellation.Token)) && File.Exists(page),
                    "canceling cleanup before it starts preserves all files");
            }
            var cleaned = WorkspaceStorage.ClearCaches(paths, new[] { "pages", "covers", "preparation" }, CancellationToken.None);
            check(cleaned.Files == 4 && cleaned.Bytes == 19 && !File.Exists(page) && !File.Exists(cover),
                "cache cleanup reports only the four removed allowlisted files and their actual bytes");
            check(protectedFiles.All(path => File.Exists(path) && before[path].SequenceEqual(File.ReadAllBytes(path))),
                "cleanup preserves compositions, collections, downloaded catalog songs, nested files, original MIDI, manual artwork, metadata, history, settings, cookies, logs and updates byte for byte");
            check(WorkspaceStorage.Measure(paths, 0, CancellationToken.None).Where(item => item.Id == "pages" || item.Id == "covers").All(item => item.Bytes == 0),
                "recount reflects cleared disk caches without claiming protected metadata is removable");

            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", paths.Settings);
            string stage = UpdateLauncher.StagingRoot(app);
            check(UpdateLauncher.WorkDirectory == paths.Updates && stage == Path.Combine(app, "Cache", "UpdateStaging") && stage == UpdateLauncher.StagingRoot(app),
                "portable pending state stays in UserData and verified extraction uses the protected local Cache subtree");
            string regularWork = Path.Combine(work, "ExternalUpdates");
            check(UpdateLauncher.StagingRoot(app, regularWork) == stage,
                "explicit state-profile isolation does not move extraction outside the application");

            var manifest = new UpdatePackageManifest { SchemaVersion = 1, Product = UpdatePackageService.Product, Version = typeof(Autoplayer).Assembly.GetName().Version.ToString(),
                EntryPoint = UpdatePackageService.EntryPoint,
                Files = new[] { UpdatePackageService.EntryPoint, UpdatePackageService.EntryPoint + ".config", "Pianino.Updater.exe", "update-channel.json" }
                    .Select(name => new UpdateFile { Path = name, Length = 1, Sha256 = hash }).ToList() };
            UpdatePackageService.ValidateManifest(manifest);
            check(true, "a public author channel configuration can be included in an authenticated application package");
            manifest.Files.Last().Path = "portable.mode";
            check(Rejects(() => UpdatePackageService.ValidateManifest(manifest)), "update manifests cannot opt users into portable mode or replace their marker");
            manifest.Files.Last().Path = "UserData/settings.json";
            check(Rejects(() => UpdatePackageService.ValidateManifest(manifest)), "update manifests cannot replace portable profile data");

            if (Environment.OSVersion.Platform == PlatformID.Unix || Environment.OSVersion.Platform == PlatformID.MacOSX
                || Environment.OSVersion.Platform == PlatformID.Win32NT)
            {
                string outside = Path.Combine(work, "Outside"), linkedProfile = Path.Combine(work, "LinkedProfile");
                Write(Path.Combine(outside, hash + ".page.json"), "external sentinel"); Directory.CreateDirectory(linkedProfile);
                var linked = new WorkspaceStoragePaths { Application = Path.Combine(work, "LinkedApp"), Settings = paths.Settings, Playlist = linkedProfile };
                Directory.CreateDirectory(linked.CacheProfile); string link = linked.CatalogCache;
                using (OwnedFileSystemLink3170.Create(work, outside, link, true))
                {
                    var linkedResult = WorkspaceStorage.ClearCaches(linked, new[] { "pages" }, CancellationToken.None);
                    check(linkedResult.Skipped == 1 && File.ReadAllText(Path.Combine(outside, hash + ".page.json")) == "external sentinel",
                        "cache cleanup refuses a catalog directory symlink and preserves external matching files");
                }
            }
        }
        finally
        {
            foreach (var pair in previous) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            currentField.SetValue(null, previousCurrent);
            try { Directory.Delete(work, true); } catch { }
        }
    }

    private static bool Inside(string root, string path)
    { return path.StartsWith(root.TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase); }
    private static void Write(string path, string value) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path, value); }
    private static bool Rejects(Action action) { try { action(); return false; } catch { return true; } }
}
