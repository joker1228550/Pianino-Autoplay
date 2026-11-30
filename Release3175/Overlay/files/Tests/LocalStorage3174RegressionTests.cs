using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.Properties;

internal static class LocalStorage3174RegressionTests
{
    private static readonly string[] Variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", UpdateStartup.HealthTokenVariable, UpdateStartup.HealthDirectoryVariable };
    private static readonly FieldInfo Current = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
    public static void Run(Action<bool, string> check)
    {
        var prior = Variables.ToDictionary(name => name, Environment.GetEnvironmentVariable); object previous = Current.GetValue(null);
        string work = Path.Combine(Path.GetTempPath(), "PianinoLocal3174-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(work);
        try
        {
            Reset(); string app = Path.Combine(work, "clean"), local = Path.Combine(work, "absent-windows-profile"); Directory.CreateDirectory(app);
            var paths = Resolve(app, local);
            check(paths.Settings == Path.Combine(app, "UserData") && paths.CommonProfile == paths.Settings && paths.Portable,
                "3174 default settings are beside the executable without requiring a marker");
            check(new[] { paths.Playlist, paths.Workspace, paths.Logs, paths.Diagnostics, paths.GameAudioRecordings, paths.AnalysisReports,
                paths.Exports, paths.Recognition, paths.Browser, paths.UpdateCache, paths.Updates }.All(path => UpdateDownloadCache.Contains(app, path)),
                "3174 every default owned category and browser profile is application-local");
            check(!Directory.Exists(paths.Settings) && !Directory.Exists(local), "3174 path discovery is read-only and creates no AppData fallback");
            WorkspaceStorage.Initialize(app, local, CancellationToken.None);
            check(File.Exists(Path.Combine(app, WorkspaceStorage.PortableMarker)) && !Directory.Exists(local),
                "3174 verified local initialization creates rollback-compatible marker without Windows-profile writes");
            check(Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE") == paths.Settings && UpdateLauncher.WorkDirectory == paths.Updates,
                "3174 app and independent updater inherit the same local settings directory");
            string hostTemp = Environment.GetEnvironmentVariable("TEMP"), hostAppData = Environment.GetEnvironmentVariable("APPDATA");
            var child = new ProcessStartInfo("owned-worker") { UseShellExecute = false };
            WorkspaceStorage.ConfigureOwnedProcessStorage3174(child);
            check(new[] { "TEMP", "TMP", "LOCALAPPDATA", "APPDATA", "XDG_CACHE_HOME", "TORCH_HOME", "HF_HOME", "DENO_DIR", "MPLCONFIGDIR", "NUMBA_CACHE_DIR" }
                .All(name => UpdateDownloadCache.Contains(paths.CacheRoot, child.EnvironmentVariables[name])),
                "3174 worker libraries, downloader and temporary files stay in the local cache");
            check(Environment.GetEnvironmentVariable("TEMP") == hostTemp && Environment.GetEnvironmentVariable("APPDATA") == hostAppData,
                "3174 worker confinement never changes the host environment");

            Reset(); app = Path.Combine(work, "migration"); Directory.CreateDirectory(app); local = Path.Combine(work, "old-local");
            string legacy = Path.Combine(local, "PianinoAutoplay"), library = Path.Combine(local, "PianinoStudio", "playlist");
            string id = new string('a', 32), audio = Path.Combine(legacy, "workspace", "game-audio-diagnostics", id, "capture.wav");
            string midi = Path.Combine(legacy, "workspace", "song-recognition", "results", id, "transcription.mid");
            string song = Path.Combine(library, "songs", id + ".autoplay");
            Write(audio, "owned-wave"); Write(midi, "owned-midi"); Write(song, "owned-composition");
            Write(Path.Combine(legacy, "workspace", "song-recognition", "runtime", "model.onnx"), "owned-model");
            Write(Path.Combine(app, "logs", "playback.log"), "owned-log");
            var snapshot = new UserSettingsSnapshot { Format = 1, Application = UserSettingsMigration.SectionName, Release = "3.17.3.0",
                Values = new Dictionary<string, string> { { "CurrentPlaylistEntryPath", song }, { "GetSongBpmApiKey", "owned-fixture-key" },
                    { "SingleKeyHoldMs", "27" }, { "KeyboardMode", "PreserveTempo" } } };
            Write(Path.Combine(legacy, "settings.json"), Json(snapshot));
            var queue = new SongRecognitionQueueData3170 { Jobs = new List<SongRecognitionJob3170> {
                new SongRecognitionJob3170 { Id = id, SourceUrl = audio, SourceMidiPath = midi, State = SongRecognitionState3170.Ready,
                    Title = "Owned result", NoteCount = 1, DurationSeconds = 1, Attempt = 1, CreatedUtc = DateTime.UtcNow },
                new SongRecognitionJob3170 { Id = new string('b', 32), SourceUrl = "https://www.youtube.com/watch?v=abcdefghijk",
                    State = SongRecognitionState3170.Interrupted, Title = "Owned interrupted", Attempt = 2, CreatedUtc = DateTime.UtcNow }
            } };
            Write(Path.Combine(legacy, "workspace", "song-recognition", "queue.json"), Json(queue));
            Write(Path.Combine(legacy, "workspace", "song-recognition", "results", id, "recognition.json"),
                Json(new { source = audio, title = "Owned provenance", analysis = new { midiPath = midi, noteCount = 1 }, description = audio }));
            string oldCache = Path.Combine(app, "Cache", "profiles", WorkspaceStorage.CacheScope(app, legacy, library));
            Write(Path.Combine(oldCache, "song-recognition", new string('b', 32), "inference-checkpoints", "chunk.json"), "owned-checkpoint");
            Write(Path.Combine(oldCache, "WebView2", "Cookies"), "owned-cookie-fixture");
            var before = Directory.GetFiles(local, "*", SearchOption.AllDirectories).ToDictionary(file => file, UpdatePackageService.HashFile);
            paths = Resolve(app, local); WorkspaceMigration3174.Prepare(paths, local, CancellationToken.None);
            check(before.All(pair => File.Exists(pair.Key) && UpdatePackageService.HashFile(pair.Key) == pair.Value),
                "3174 migration never changes or removes original settings, credentials, queues, recordings and models");
            check(File.ReadAllText(Path.Combine(paths.Recognition, "runtime", "model.onnx")) == "owned-model"
                && File.ReadAllText(Path.Combine(paths.Logs, "playback.log")) == "owned-log", "3174 existing models and logs move into active local storage");
            check(File.ReadAllText(Path.Combine(paths.CacheProfile, "song-recognition", new string('b', 32), "inference-checkpoints", "chunk.json")) == "owned-checkpoint"
                && File.ReadAllText(Path.Combine(paths.Browser, "Cookies")) == "owned-cookie-fixture", "3174 old cache scope and browser state survive local-profile migration");
            check(File.ReadAllText(Path.Combine(paths.GameAudioRecordings, id, "capture.wav")) == "owned-wave",
                "3174 earlier game-audio recordings are available in the diagnostic category");
            var provenance = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(Path.Combine(paths.Recognition, "results", id, "recognition.json")));
            check((string)provenance["source"] == Path.Combine(paths.GameAudioRecordings, id, "capture.wav") && (string)provenance["description"] == audio,
                "3175 first migration rebases lowercase recognition source while preserving ordinary descriptive strings");
            var migrated = new JavaScriptSerializer().Deserialize<UserSettingsSnapshot>(File.ReadAllText(Path.Combine(paths.Settings, "settings.json")));
            check(migrated.Values["CurrentPlaylistEntryPath"] == Path.Combine(paths.Playlist, "songs", id + ".autoplay")
                && migrated.Values["GetSongBpmApiKey"] == "owned-fixture-key" && migrated.Values["SingleKeyHoldMs"] == "27",
                "3174 only owned path references are rebased while selected settings and opaque keys retain their values");
            using (var restored = new SongRecognitionQueue3170(paths.Recognition, (job, progress, token) => Task.FromResult<SongRecognitionResult3170>(null)))
            {
                restored.InitializeAsync().GetAwaiter().GetResult(); var jobs = restored.GetSnapshot();
                check(jobs[0].State == SongRecognitionState3170.Ready && jobs[0].SourceMidiPath == Path.Combine(paths.Recognition, "results", id, "transcription.mid")
                    && jobs[0].SourceUrl == Path.Combine(paths.GameAudioRecordings, id, "capture.wav"), "3174 migrated ready recognition reopens the existing local MIDI and source recording");
                check(jobs[1].State == SongRecognitionState3170.Interrupted && jobs[1].Attempt == 2, "3174 migration does not restart or recount interrupted analysis");
                restored.StopAsync().GetAwaiter().GetResult();
            }
            var measurements = WorkspaceStorage.Measure(paths, 0, CancellationToken.None);
            check(measurements.Where(item => new[] { "recognition-data", "recognition-cache", "diagnostics", "exports" }.Contains(item.Id)).All(item => !item.CanClear),
                "3174 ordinary cache cleanup cannot select analysis checkpoints, MIDI results, recordings or exports");
            string moved = Path.Combine(work, "moved"); Directory.Move(app, moved); Reset();
            var movedPaths = Resolve(moved, local); WorkspaceMigration3174.Prepare(movedPaths, local, CancellationToken.None);
            var movedQueue = new JavaScriptSerializer().Deserialize<SongRecognitionQueueData3170>(File.ReadAllText(Path.Combine(movedPaths.Recognition, "queue.json")));
            check(movedQueue.Jobs[0].SourceUrl == Path.Combine(movedPaths.GameAudioRecordings, id, "capture.wav")
                && File.Exists(movedQueue.Jobs[0].SourceUrl), "3174 moving the whole application rebases persisted owned recordings without opening the former installation");
            check(movedPaths.CacheProfile.Substring(moved.Length) == paths.CacheProfile.Substring(app.Length)
                && File.Exists(Path.Combine(movedPaths.Recognition, "runtime", "model.onnx")), "3174 relocation retains cache identity and installed models");
            var movedProvenance = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(Path.Combine(movedPaths.Recognition, "results", id, "recognition.json")));
            check((string)movedProvenance["source"] == Path.Combine(movedPaths.GameAudioRecordings, id, "capture.wav"),
                "3175 moving a migrated application also relocates lowercase recognition provenance to the existing recording");

            CompletedRecognitionSourceRepair3175(work, check);

            Reset(); string resumeApp = Path.Combine(work, "resume"); Directory.CreateDirectory(resumeApp);
            var resume = Resolve(resumeApp, local); bool interrupted = false;
            using (var cancel = new CancellationTokenSource())
            {
                try { WorkspaceMigration3174.Prepare(resume, local, cancel.Token, file => cancel.Cancel()); }
                catch (OperationCanceledException) { interrupted = true; }
            }
            check(interrupted && !File.Exists(Path.Combine(resumeApp, WorkspaceStorage.PortableMarker)), "3174 interrupted migration never publishes the rollback marker prematurely");
            WorkspaceMigration3174.Prepare(resume, local, CancellationToken.None);
            check(File.Exists(Path.Combine(resume.Recognition, "results", id, "transcription.mid"))
                && new JavaScriptSerializer().Deserialize<StorageMigrationJournal3174>(File.ReadAllText(Path.Combine(resume.Settings, WorkspaceMigration3174.JournalName))).Completed,
                "3174 interrupted copy resumes from verified destinations and reaches a completed journal");

            Reset(); string conflictApp = Path.Combine(work, "conflicts"); Directory.CreateDirectory(conflictApp);
            var conflictPaths = Resolve(conflictApp, local); Write(Path.Combine(conflictPaths.Settings, "settings.json"), "{\"owned\":\"newer-local\"}");
            WorkspaceMigration3174.Prepare(conflictPaths, local, CancellationToken.None);
            check(File.ReadAllText(Path.Combine(conflictPaths.Settings, "settings.json")) == "{\"owned\":\"newer-local\"}"
                && Directory.GetFiles(Path.Combine(conflictPaths.Settings, "migration-preserved"), "*.preserved", SearchOption.AllDirectories).Length > 0,
                "3174 destination conflicts preserve both versions without overwriting current local data");
            check(!string.IsNullOrEmpty(conflictPaths.MigrationWarning), "3174 preserved migration conflicts are reported instead of silently hidden");

            Reset(); string explicitRoot = Path.Combine(work, "explicit"); Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", explicitRoot);
            string explicitApp = Path.Combine(work, "isolated-app"); Directory.CreateDirectory(explicitApp);
            var isolated = Resolve(explicitApp, local); WorkspaceMigration3174.Prepare(isolated, local, CancellationToken.None);
            check(isolated.Settings == explicitRoot && !File.Exists(Path.Combine(explicitRoot, "settings.json"))
                && !File.Exists(Path.Combine(explicitApp, WorkspaceStorage.PortableMarker)), "3174 explicit test profiles remain isolated from ordinary Windows data");
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(explicitRoot, "specific"));
            check(IsolatedProfileSettingsProvider.SelectedFile() == Path.Combine(explicitRoot, "specific", "settings.json")
                && OriginalMidiArchive.DirectoryPath == Path.Combine(explicitRoot, "specific", "workspace", "original-midi"),
                "3174 explicit component overrides still select settings and original-MIDI storage");

            Reset(); string linkApp = Path.Combine(work, "link-app"), linkLocal = Path.Combine(work, "link-local"), outside = Path.Combine(work, "outside");
            Directory.CreateDirectory(linkApp); Write(Path.Combine(outside, "sentinel.txt"), "foreign"); Directory.CreateDirectory(Path.Combine(linkLocal, "PianinoAutoplay"));
            using (OwnedFileSystemLink3170.Create(work, outside, Path.Combine(linkLocal, "PianinoAutoplay", "linked"), true))
            {
                check(Rejects(() => WorkspaceMigration3174.Prepare(Resolve(linkApp, linkLocal), linkLocal, CancellationToken.None))
                    && File.ReadAllText(Path.Combine(outside, "sentinel.txt")) == "foreign", "3174 migration refuses reparse paths and leaves foreign targets untouched");
            }
            string blockedApp = Path.Combine(work, "blocked"); Directory.CreateDirectory(blockedApp); Write(Path.Combine(blockedApp, "UserData"), "occupied");
            check(Rejects(() => WorkspaceStorage.Initialize(blockedApp, Path.Combine(work, "never-fallback"), CancellationToken.None))
                && !Directory.Exists(Path.Combine(work, "never-fallback")), "3174 an unwritable local data root fails visibly without silently switching to AppData");
            measurements = WorkspaceStorage.Measure(movedPaths, 0, CancellationToken.None);
            WorkspaceStorage.ClearCaches(movedPaths, measurements.Where(item => item.CanClear).Select(item => item.Id), CancellationToken.None);
            check(File.Exists(Path.Combine(movedPaths.CacheProfile, "song-recognition", new string('b', 32), "inference-checkpoints", "chunk.json"))
                && File.Exists(Path.Combine(movedPaths.GameAudioRecordings, id, "capture.wav")), "3174 clearing every allowed cache category preserves interrupted work and recordings");
        }
        finally { foreach (var item in prior) Environment.SetEnvironmentVariable(item.Key, item.Value); Current.SetValue(null, previous); try { Directory.Delete(work, true); } catch { } }
    }
    private static WorkspaceStoragePaths Resolve(string app, string local)
    {
        var paths = WorkspaceStorage.Resolve(app, local);
        paths.LegacyDownloads = Path.Combine(Path.GetDirectoryName(app), "owned-legacy-downloads");
        return paths;
    }
    private static void CompletedRecognitionSourceRepair3175(string work, Action<bool, string> check)
    {
        Reset(); string app = Path.Combine(work, "completed3174"), local = Path.Combine(work, "previous3174"), legacy = Path.Combine(local, "PianinoAutoplay");
        Directory.CreateDirectory(app); var paths = Resolve(app, local);
        string id = new string('a', 32), oldRecordings = Path.Combine(legacy, "workspace", "game-audio-diagnostics");
        string oldAudio = Path.Combine(oldRecordings, id, "capture.wav"), newAudio = Path.Combine(paths.GameAudioRecordings, id, "capture.wav");
        Write(oldAudio, "owned-original-wave"); Write(newAudio, "owned-original-wave");
        Write(Path.Combine(legacy, "never-import-again.txt"), "new old-root file");
        Write(Path.Combine(paths.Recognition, "runtime", "model.onnx"), "retained local model");
        Write(Path.Combine(paths.Recognition, "queue.json"), "retained queue bytes");
        Write(Path.Combine(app, WorkspaceStorage.PortableMarker), "existing marker bytes");
        var journal = new StorageMigrationJournal3174 { ApplicationDirectory = app, Completed = true, CopiedFiles = 17,
            Mappings = new List<StoragePathMapping3174> {
                new StoragePathMapping3174 { SourceRoot = legacy, TargetRelative = "UserData" },
                new StoragePathMapping3174 { SourceRoot = oldRecordings, TargetRelative = "UserData/diagnostics/game-audio" } } };
        string journalPath = Path.Combine(paths.Settings, WorkspaceMigration3174.JournalName); Write(journalPath, Json(journal));
        string metadata = Path.Combine(paths.Recognition, "results", id, "recognition.json");
        var original = new Dictionary<string, object> { { "source", oldAudio }, { "title", "Synthetic historical result" },
            { "analysis", new Dictionary<string, object> { { "noteCount", 3 }, { "source", oldAudio } } }, { "opaqueText", oldAudio } };
        Write(metadata, Json(original)); Write(metadata + ".bak", Json(original));
        byte[] originalBytes = File.ReadAllBytes(metadata); string originalHash = UpdatePackageService.HashFile(metadata);
        string backup = Path.Combine(paths.Settings, "migration-preserved", "references", originalHash + ".json");
        var untouched = new Dictionary<string, byte[]>();
        string foreign = Path.Combine(work, "foreign-audio.wav"); Write(foreign, "foreign source");
        string missing = Path.Combine(legacy, "missing-local-copy.wav"); Write(missing, "not copied again");
        foreach (var row in new[] {
            Tuple.Create(new string('b', 32), "recognition.json", Json(new { source = foreign })),
            Tuple.Create(new string('c', 32), "recognition.json", Json(new { source = missing })),
            Tuple.Create(new string('d', 32), "recognition.json", Json(new { source = "https://example.invalid/owned-synthetic-audio" })),
            Tuple.Create(new string('e', 32), "recognition.json", "{broken"),
            Tuple.Create(new string('f', 32), "recognition.json", Json(new { source = oldRecordings })),
            Tuple.Create("not-a-job", "recognition.json", Json(new { source = oldAudio })),
            Tuple.Create(id, "other.json", Json(new { source = oldAudio })) })
        {
            string file = Path.Combine(paths.Recognition, "results", row.Item1, row.Item2); Write(file, row.Item3); untouched.Add(file, File.ReadAllBytes(file));
        }
        var legacyBytes = Directory.GetFiles(local, "*", SearchOption.AllDirectories).ToDictionary(file => file, UpdatePackageService.HashFile);
        bool cancelled = false;
        using (var cancel = new CancellationTokenSource())
        {
            try { WorkspaceMigration3174.Prepare(paths, local, cancel.Token, file => cancel.Cancel()); }
            catch (OperationCanceledException) { cancelled = true; }
        }
        var partial = new JavaScriptSerializer().Deserialize<StorageMigrationJournal3174>(File.ReadAllText(journalPath));
        check(cancelled && partial.Completed && partial.RecognitionSourceReferencesVersion == 0 && partial.CopiedFiles == 17,
            "3175 cancelling the metadata-only repair preserves completed migration and leaves its separate revision resumable");
        check(File.ReadAllBytes(backup).SequenceEqual(originalBytes) && File.ReadAllBytes(metadata + ".bak").SequenceEqual(originalBytes),
            "3175 a cancelled repair preserves the exact original JSON before publishing the first corrected reference");
        WorkspaceMigration3174.Prepare(paths, local, CancellationToken.None);
        var fixedValue = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(metadata));
        var fixedBackup = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(metadata + ".bak"));
        var expected = new Dictionary<string, object>(original); expected["source"] = newAudio;
        check(Json(fixedValue) == Json(expected) && Json(fixedBackup) == Json(expected),
            "3175 resumed repair changes only top-level source in known result metadata and its JSON backup");
        check(File.ReadAllBytes(backup).SequenceEqual(originalBytes) && legacyBytes.All(pair => UpdatePackageService.HashFile(pair.Key) == pair.Value)
            && !File.Exists(Path.Combine(paths.Settings, "never-import-again.txt")) && !File.Exists(Path.Combine(paths.Settings, "missing-local-copy.wav")),
            "3175 completed-profile repair keeps original bytes and never imports new old-root files or fabricates missing local copies");
        check(untouched.All(pair => File.ReadAllBytes(pair.Key).SequenceEqual(pair.Value)),
            "3175 metadata repair leaves external sources, URLs, directories, absent copies, malformed data and unrelated files unchanged");
        var finished = new JavaScriptSerializer().Deserialize<StorageMigrationJournal3174>(File.ReadAllText(journalPath));
        check(finished.Completed && finished.RecognitionSourceReferencesVersion == 1 && finished.CopiedFiles == 17 && finished.Conflicts == 0
            && File.ReadAllText(Path.Combine(paths.Recognition, "queue.json")) == "retained queue bytes"
            && File.ReadAllText(Path.Combine(paths.Recognition, "runtime", "model.onnx")) == "retained local model"
            && File.ReadAllText(Path.Combine(app, WorkspaceStorage.PortableMarker)) == "existing marker bytes",
            "3175 narrow metadata revision preserves migration accounting, queue, model and rollback-compatible marker");
        byte[] committedJournal = File.ReadAllBytes(journalPath);
        using (var held = new FileStream(metadata, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            WorkspaceMigration3174.Prepare(paths, local, CancellationToken.None);
        check(File.ReadAllBytes(journalPath).SequenceEqual(committedJournal),
            "3175 successful correction runs once and later startup does not rescan locked result metadata");
    }
    private static void Reset() { foreach (string name in Variables) Environment.SetEnvironmentVariable(name, null); Current.SetValue(null, null); }
    private static string Json(object value) { return new JavaScriptSerializer().Serialize(value); }
    private static void Write(string file, string text) { Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllText(file, text); }
    private static bool Rejects(Action action) { try { action(); return false; } catch (IOException) { return true; } catch (UnauthorizedAccessException) { return true; } }
}
