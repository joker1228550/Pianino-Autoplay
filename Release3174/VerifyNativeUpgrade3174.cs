using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

// Compile against the exact published 3.17.3 EXE. This distinct probe starts its
// actual application and original updater in a fresh, owned installation copy.
// It must observe the real 3.17.4 main-window health acknowledgement; creating
// that acknowledgement in the driver is deliberately not possible here.
internal static class VerifyNativeUpgrade3174
{
    private const string App = "Tower Unite Instrument Autoplayer.exe";
    private const string OriginalAppSha = "1f751200ba7e3f20be93d40cd345d09c623ad7fafd44aea6372b242c671f6512";
    private const string OriginalUpdaterSha = "25eaa8fc6ceb5727ffe755138162865de969bcf498fbedca6d525deb1de960a5";
    private const string ChannelSha = "0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9";
    private const string Version = "3.17.4.0";
    private const string NewerProfileGuardTitle = "Сохранение сеанса";
    private const string NewerProfileGuardText = "Не удалось сохранить последний сеанс: Настройки более новой версии сохранены отдельно.";
    private static readonly List<object> Checks = new List<object>();
    private static readonly Dictionary<int, long> OwnedPids = new Dictionary<int, long>();
    private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);
    private static string DiagnosticStage = "INITIALIZE", FailedCheck = null;
    private static readonly string[] ProfileVariables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE" };
    private delegate bool EnumWindowsCallback(IntPtr window, IntPtr value);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr value);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumWindowsCallback callback, IntPtr value);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder title, int limit);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder name, int limit);
    [DllImport("user32.dll")] private static extern IntPtr GetDlgItem(IntPtr window, int id);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wParam, IntPtr lParam, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr SendMessageTextTimeout(IntPtr window, uint message, IntPtr wParam, StringBuilder text, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsChild(IntPtr parent, IntPtr child);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] private static extern int GetWindowLong(IntPtr window, int index);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out NativeRectangle rectangle);
    [DllImport("dwmapi.dll")] private static extern int DwmFlush();
    [StructLayout(LayoutKind.Sequential)] private struct NativeRectangle { public int Left, Top, Right, Bottom; }

    [STAThread]
    private static int Main(string[] args)
    {
        Console.OutputEncoding = Utf8;
        if (args.Length == 3 && args[0] == "--rollback-parent") return RunRollbackParent(args);
        if (args.Length != 6) return 2;
        string baseline = Path.GetFullPath(args[0]), feedPath = Path.GetFullPath(args[1]), zip = Path.GetFullPath(args[2]);
        string output = Path.GetFullPath(args[3]), expectedAppSha = args[4];
        if (Directory.Exists(output) || File.Exists(output)) return 2;
        Directory.CreateDirectory(output);
        var result = new Dictionary<string, object> {
            { "schema", "pianino-native-update-handoff3174-v1" }, { "passed", false }, { "status", "FAIL" },
            { "target_version", Version }, { "baseline_version", "3.17.3.0" },
            { "native_windows", Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null },
            { "checks", Checks }, { "original_app_entrypoint_launched", false },
            { "original_updater_helper_launched", false }, { "new_app_health_acknowledged", false },
            { "original_feed_transport_executed", false }, { "original_package_transport_executed", false },
            { "native_rollback_process", "NOT_RUN" },
            { "failure_stage", "INITIALIZE" }, { "failure_reason_code", "NOT_COMPLETED" },
            { "real_user_installation_modified", false }, { "owned_processes_retired", false }
        };
        string target = Path.Combine(output, "private-owned", "App");
        string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        string profile = Path.Combine(local, "PianinoAutoplay"), legacyStudio = Path.Combine(local, "PianinoStudio");
        string work = Path.Combine(profile, "updates"), localWork = Path.Combine(target, "UserData", "updates");
        var env = ProfileVariables.ToDictionary(name => name, name => (string)null);
        env.Add("PIANINO_OFFLINE_METADATA", "1");
        env.Add(UpdateStartup.HealthTokenVariable, null); env.Add(UpdateStartup.HealthDirectoryVariable, null);
        var previous = env.Keys.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var watch = Stopwatch.StartNew();
        Process parent = null, helper = null, updated = null;
        RecognitionFixture recognitionFixture = null;
        PreservationFixture preservationFixture = null;
        MigrationFixture migrationFixture = null;
        bool ownsDefaultRoots = false;
        try
        {
            DiagnosticStage = "HOST_AND_BASELINE";
            Check("native_windows_host", (bool)result["native_windows"] && Environment.UserInteractive);
            Check("exact_published_baseline_loaded", Path.GetFullPath(typeof(UpdateTrust).Assembly.Location) == Path.Combine(baseline, App)
                && Hash(Path.Combine(baseline, App)) == OriginalAppSha && Hash(Path.Combine(baseline, "Pianino.Updater.exe")) == OriginalUpdaterSha
                && Hash(Path.Combine(baseline, "update-channel.json")) == ChannelSha);
            // Only fresh hosted KnownFolder roots are eligible. Existing user data
            // is a hard refusal, never a cleanup or migration fixture candidate.
            Check("default_known_folders_initially_absent", !string.IsNullOrWhiteSpace(local)
                && !Directory.Exists(profile) && !File.Exists(profile)
                && !Directory.Exists(legacyStudio) && !File.Exists(legacyStudio));
            result["default_known_folders_initially_absent"] = true;
            ownsDefaultRoots = true;
            DiagnosticStage = "VERIFY_STAGED_SIGNATURE";
            var channel = AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Automatic);
            var signed = UpdatePackageService.ReadJsonFile<SignedUpdateFeed>(feedPath);
            var feed = UpdateTrust.Verify(signed, channel.PublicKeyXml);
            UpdateStartup.VerifyPackage(zip, feed);
            Check("original_trust_accepts_exact_signed_target", feed.Version == Version && Hash(zip) == feed.Sha256);
            result["signed_feed_sha256"] = Hash(feedPath); result["package_sha256"] = Hash(zip);
            DiagnosticStage = "READ_STAGED_FEED";
            var remotelyReceived = UpdateClient.CheckSignedAsync(args[5], channel.PublicKeyXml, CancellationToken.None).GetAwaiter().GetResult();
            Check("original_client_reads_exact_public_signed_feed", remotelyReceived.SchemaVersion == signed.SchemaVersion
                && remotelyReceived.Algorithm == signed.Algorithm && remotelyReceived.Payload == signed.Payload && remotelyReceived.Signature == signed.Signature);
            result["original_feed_transport_executed"] = true; result["staged_feed_url"] = args[5]; result["signed_package_url"] = feed.PackageUrl;
            result["application_sha256"] = expectedAppSha;
            DiagnosticStage = "PREPARE_OWNED_INSTALLATION";
            Directory.CreateDirectory(target);
            foreach (string original in Directory.GetFiles(baseline, "*", SearchOption.AllDirectories))
            {
                string relative = original.Substring(baseline.TrimEnd(Path.DirectorySeparatorChar).Length + 1);
                if (relative.StartsWith("Pianino.RegressionTests.", StringComparison.OrdinalIgnoreCase)) continue;
                string destination = Path.Combine(target, relative);
                Directory.CreateDirectory(Path.GetDirectoryName(destination)); File.Copy(original, destination, false);
            }
            var originalPlaylist = Directory.GetFiles(Path.Combine(baseline, "playlist"), "*", SearchOption.AllDirectories)
                .ToDictionary(path => path.Substring(baseline.Length + 1), Hash);
            Check("exact_original_playlist_present", originalPlaylist.Count == 128);
            var sentinels = new Dictionary<string, string>();
            foreach (string relative in new[] { "playlist/retained-user-data.sentinel", "UserData/personal.sentinel", "profiles/custom/settings.sentinel", "unlisted-user-file.sentinel" })
            {
                string path = Path.Combine(target, relative.Replace('/', Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path, "Native upgrade user sentinel: " + relative, Utf8); sentinels.Add(path, Hash(path));
            }
            DiagnosticStage = "CREATE_OWNED_FIXTURES";
            foreach (var pair in env) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            WorkspaceStorage.Initialize(target);
            Check("original_application_uses_default_profile", WorkspaceStorage.Current.Settings == profile
                && WorkspaceStorage.Current.Playlist == Path.Combine(legacyStudio, "playlist")
                && WorkspaceStorage.Current.CommonProfile == null && !WorkspaceStorage.Current.Portable
                && ProfileVariables.All(name => string.IsNullOrEmpty(Environment.GetEnvironmentVariable(name))));
            result["default_profile_without_overrides"] = true;
            recognitionFixture = CreateRecognitionFixture(output, result);
            preservationFixture = CreatePreservationFixture(target, profile);
            migrationFixture = CreateMigrationFixture(target, output, profile, legacyStudio, result);
            channel.Save(work);
            var store = new AutomaticUpdateStore(work, UpdateDownloadCache.ForCurrentProcess(target, work));
            Directory.CreateDirectory(store.DownloadDirectory);
            DiagnosticStage = "DOWNLOAD_PACKAGE";
            string pending = UpdateClient.DownloadAsync(feed, store.DownloadDirectory, CancellationToken.None).GetAwaiter().GetResult();
            Check("original_client_downloads_exact_signed_package", File.Exists(pending) && Hash(pending) == feed.Sha256
                && new FileInfo(pending).Length == feed.Length && UpdateDownloadCache.IsOwnedFileName(Path.GetFileName(pending)));
            result["original_package_transport_executed"] = true;
            DiagnosticStage = "PREPARE_PENDING_STATE";
            store.Write(new AutomaticUpdateState { SignedFeed = remotelyReceived, PackagePath = pending, TrustedKeyFingerprint = UpdateTrust.Fingerprint(channel.PublicKeyXml), PreparedUtc = DateTime.UtcNow.ToString("O") });
            Check("pending_package_created_by_original_api", store.ResolvePendingPackage(store.Read().PackagePath) == pending && Hash(pending) == feed.Sha256);
            DiagnosticStage = "START_OLD_APPLICATION";
            parent = Process.Start(new ProcessStartInfo(Path.Combine(target, App)) { WorkingDirectory = target, UseShellExecute = false });
            Check("original_entrypoint_started", parent != null); RememberOwned(parent); result["original_app_entrypoint_launched"] = true; result["old_app_pid"] = parent.Id;
            string helperPath = null, jobPath = null;
            var deadline = Stopwatch.StartNew();
            DiagnosticStage = "WAIT_OLD_HELPER";
            while (deadline.Elapsed < TimeSpan.FromSeconds(45) && helper == null)
            {
                string helpers = Path.Combine(work, "helpers");
                if (Directory.Exists(helpers))
                {
                    var jobs = Directory.GetFiles(helpers, "job.json", SearchOption.AllDirectories);
                    Require(jobs.Length <= 1, "Unexpected duplicate updater handoff.");
                    if (jobs.Length == 1)
                    {
                        jobPath = jobs[0]; helperPath = Path.Combine(Path.GetDirectoryName(jobPath), "Pianino.Updater.exe");
                        helper = FindOwnedProcess(helperPath, "Pianino.Updater");
                    }
                }
                if (helper == null) Thread.Sleep(50);
            }
            Check("exact_original_helper_process_started", helper != null && Hash(helperPath) == OriginalUpdaterSha);
            // Keep this process handle through exit so .NET Framework can read its real exit code.
            Require(helper.Handle != IntPtr.Zero, "The original updater process handle is unavailable.");
            RememberOwned(helper); result["original_updater_helper_launched"] = true; result["updater_pid"] = helper.Id;
            DiagnosticStage = "BIND_OLD_HELPER";
            var job = UpdatePackageService.ReadJsonFile<UpdateJob>(jobPath);
            Check("original_helper_job_binds_parent_target_and_signature", job.ParentProcessId == parent.Id && job.TargetDirectory == target && job.Mode == "install"
                && job.ExpectedVersion == Version && job.SignedFeed != null && UpdateTrust.Verify(job.SignedFeed, channel.PublicKeyXml).Sha256 == feed.Sha256);
            DiagnosticStage = "WAIT_OLD_EXIT";
            Check("old_app_exits_normally_for_handoff", parent.WaitForExit(60000) && parent.ExitCode == 0);
            DiagnosticStage = "WAIT_NEW_HEALTH";
            deadline.Restart(); int noticeClicks = 0; string token = null;
            while (deadline.Elapsed < TimeSpan.FromSeconds(150))
            {
                updated = FindOwnedProcess(Path.Combine(target, App), Path.GetFileNameWithoutExtension(App));
                if (updated != null) RememberOwned(updated);
                if (updated != null) noticeClicks += DismissOwnedUsageNotice(updated.Id);
                var state = store.Read(); token = state.HealthToken;
                if (state.HealthVersion == Version && state.HealthConfirmed && UpdateStartup.IsHealthy(store, token, Version)) break;
                if (helper.HasExited && state.HealthVersion != Version) throw new InvalidDataException("The original updater exited without starting the target version.");
                Thread.Sleep(100);
            }
            var confirmed = store.Read();
            Check("new_main_window_acknowledges_exact_health_token", confirmed.HealthVersion == Version && confirmed.HealthConfirmed
                && UpdateStartup.IsHealthy(store, token, Version));
            result["new_app_health_acknowledged"] = true; result["usage_notice_dismissed"] = noticeClicks;
            var mirroredStore = new AutomaticUpdateStore(localWork);
            var mirroredState = mirroredStore.Read();
            Check("legacy_health_acknowledgement_mirrored_locally", mirroredState.HealthVersion == Version
                && mirroredState.HealthToken == token && mirroredState.HealthConfirmed
                && UpdateStartup.IsHealthy(mirroredStore, token, Version));
            result["legacy_health_acknowledgement_mirrored_locally"] = true;
            Check("author_usage_warning_observed_and_dismissed", noticeClicks > 0);
            result["author_usage_warning_preserved"] = noticeClicks > 0;
            DiagnosticStage = "VERIFY_INSTALLATION";
            Check("independent_helper_completes_successfully", helper.WaitForExit(30000) && helper.ExitCode == 0);
            Check("installed_target_exe_exact", Hash(Path.Combine(target, App)) == expectedAppSha && AssemblyName.GetAssemblyName(Path.Combine(target, App)).Version.ToString() == Version);
            Check("original_channel_retained", Hash(Path.Combine(target, "update-channel.json")) == ChannelSha);
            DiagnosticStage = "VERIFY_DEFAULT_MIGRATION";
            VerifyAndRebindMigration(migrationFixture, recognitionFixture, preservationFixture, result);
            Check("default_user_data_migrated_with_byte_identity", migrationFixture.CopiedImmutableFiles >= 10);
            Check("owned_json_references_rebased_and_originals_retained", migrationFixture.RebasedJsonFiles >= 3);
            Check("legacy_source_user_files_unchanged", VerifySourceUserFiles(migrationFixture));
            Check("local_data_marker_and_migration_completed", VerifyPortableMigration(target));
            result["default_user_data_migrated_with_byte_identity"] = true;
            result["owned_json_references_rebased_and_originals_retained"] = true;
            result["legacy_source_user_files_unchanged"] = true;
            result["local_data_marker_and_migration_completed"] = true;
            migrationFixture.LegacyStableHashes = SnapshotRoots(new[] { profile, legacyStudio });
            result["legacy_default_roots_after_handoff"] = migrationFixture.LegacyStableHashes;
            DiagnosticStage = "VERIFY_PRESERVATION";
            bool recognitionPreserved = VerifyRecognitionFixture(recognitionFixture, result);
            bool userDataPreserved = sentinels.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value) && recognitionPreserved;
            result["user_data_preserved"] = userDataPreserved;
            Check("selected_settings_profiles_keys_models_preserved", VerifyPreservationFixture(preservationFixture, result));
            Check("user_sentinels_preserved", userDataPreserved);
            Check("original_128_playlist_files_preserved", originalPlaylist.All(pair => File.Exists(Path.Combine(target, pair.Key)) && Hash(Path.Combine(target, pair.Key)) == pair.Value));
            result["original_playlist_files_preserved"] = originalPlaylist.Count;
            Check("rollback_available_after_real_handoff", UpdatePackageService.CanRollback(target));
            DiagnosticStage = "VERIFY_HEALTH_EVIDENCE";
            string updateLog = Path.Combine(Path.GetDirectoryName(jobPath), "update-result.log");
            Check("helper_log_confirms_real_health", File.ReadAllText(updateLog).Contains("Main window and profile confirmed healthy."));
            File.Copy(updateLog, Path.Combine(output, "native-update-result.log"));
            File.Copy(Path.Combine(work, "health-" + token + ".json"), Path.Combine(output, "health-confirmation.json"));
            File.Copy(Path.Combine(work, "automatic-state.json"), Path.Combine(output, "health-state.json"));
            File.Copy(Path.Combine(localWork, "health-" + token + ".json"), Path.Combine(output, "local-health-confirmation.json"));
            File.Copy(Path.Combine(localWork, "automatic-state.json"), Path.Combine(output, "local-health-state.json"));
            DiagnosticStage = "VERIFY_NEW_WINDOW";
            updated = FindOwnedProcess(Path.Combine(target, App), Path.GetFileNameWithoutExtension(App));
            Check("new_application_remains_running", updated != null && !updated.HasExited);
            updated.Refresh(); IntPtr window = FindOwnedMainWindow(updated.Id); NativeRectangle bounds;
            Check("new_application_window_visible", window != IntPtr.Zero && IsWindowVisible(window) && GetWindowRect(window, out bounds));
            GetWindowRect(window, out bounds); SetForegroundWindow(window); DwmFlush();
            using (var bitmap = new Bitmap(bounds.Right - bounds.Left, bounds.Bottom - bounds.Top))
            { using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(bounds.Left, bounds.Top, 0, 0, bitmap.Size); bitmap.Save(Path.Combine(output, "updated-3174-main-window.png"), ImageFormat.Png); }
            DiagnosticStage = "CLOSE_NEW_APPLICATION";
            Check("new_app_closes_normally", updated.CloseMainWindow() && updated.WaitForExit(30000));
            DiagnosticStage = "VERIFY_SHUTDOWN_PRESERVATION";
            result["user_data_preserved"] = VerifyRecognitionFixture(recognitionFixture, result)
                && sentinels.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value);
            Require((bool)result["user_data_preserved"], "Recognition or other owned user data changed during target shutdown.");
            Check("selected_values_preserved_after_shutdown", VerifyPreservationFixture(preservationFixture, result));
            Check("new_settings_written_to_local_profile", IsExactSettingsVersion(preservationFixture.SettingsFile, Version));
            Check("legacy_default_roots_unchanged_after_shutdown", SameSnapshot(migrationFixture.LegacyStableHashes,
                SnapshotRoots(new[] { profile, legacyStudio })));
            result["new_settings_written_to_local_profile"] = true;
            result["legacy_default_roots_unchanged_after_shutdown"] = true;
            RunNativeRollback(target, output, localWork, recognitionFixture, preservationFixture, sentinels, originalPlaylist, migrationFixture, result);
            result["passed"] = true; result["status"] = "PASS_NATIVE_HANDOFF_AND_ROLLBACK";
            result["failure_stage"] = "NONE"; result["failure_reason_code"] = "NONE";
        }
        catch (Exception error)
        {
            result["failure_stage"] = DiagnosticStage; result["failure_reason_code"] = FailureReason(error);
            result["error"] = error.ToString(); Console.Error.WriteLine(error);
        }
        finally
        {
            var cleanupErrors = new List<string>();
            for (int pass = 0; pass < 2; pass++)
            {
                if (ownsDefaultRoots) CollectOwnedProcesses(target, Path.Combine(work, "helpers"));
                CollectOwnedProcesses(target, Path.Combine(localWork, "helpers"));
                foreach (var known in OwnedPids.ToArray())
                {
                    try
                    {
                        using (var p = Process.GetProcessById(known.Key))
                        {
                            if (p.StartTime.ToUniversalTime().Ticks != known.Value) continue;
                            if (!p.HasExited) { p.CloseMainWindow(); if (!p.WaitForExit(5000)) { p.Kill(); p.WaitForExit(10000); } }
                        }
                    }
                    catch (ArgumentException) { } catch (InvalidOperationException) { }
                    catch (System.ComponentModel.Win32Exception error) { cleanupErrors.Add(error.Message); }
                }
            }
            bool retired = OwnedPids.All(known => {
                try { using (var p = Process.GetProcessById(known.Key)) return p.StartTime.ToUniversalTime().Ticks != known.Value || p.HasExited; }
                catch (ArgumentException) { return true; } catch (InvalidOperationException) { return true; }
                catch (System.ComponentModel.Win32Exception) { return false; }
            });
            result["cleanup_errors"] = cleanupErrors;
            result["owned_processes_retired"] = retired;
            if (!retired)
            {
                result["passed"] = false; result["status"] = "FAIL";
                result["failure_stage"] = "CLEANUP"; result["failure_reason_code"] = "OWNED_PROCESSES_NOT_RETIRED";
            }
            if (helper != null) helper.Dispose();
            foreach (var pair in previous) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            result["elapsed_seconds"] = watch.Elapsed.TotalSeconds;
            result["driver_sha256"] = Hash(Assembly.GetExecutingAssembly().Location);
            result["checks_count"] = Checks.Count;
            result["boundary"] = "Exact published 3.17.3 client and updater exercise anonymous signed transport, actual handoff to 3.17.4 and genuine main-window health. Initially absent real Windows KnownFolder roots contain only owned synthetic fixtures; the application and original helper receive no profile overrides. The test checks AppData to UserData migration, unchanged source bytes, necessary JSON path rebasing with retained originals, a mirrored signed health acknowledgement, local later settings writes and actual 3.17.4 helper rollback from its local verified backup. The restored 3.17.3 opens local UserData through portable.mode and protects the newer settings. No model inference or real game acceptance is claimed. Private KnownFolder fixtures remain on the ephemeral hosted runner for independent verification and are never exported.";
            File.WriteAllText(Path.Combine(output, "native-upgrade3174.json"), new JavaScriptSerializer { MaxJsonLength = 4194304 }.Serialize(result) + "\n", Utf8);
        }
        return (bool)result["passed"] ? 0 : 1;
    }

    private sealed class MigrationFixture
    {
        internal string Target, LegacySettings, LegacyStudio, NewSettings;
        internal int CopiedImmutableFiles, RebasedJsonFiles;
        internal readonly Dictionary<string, string> Mappings = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        internal readonly List<Dictionary<string, object>> Files = new List<Dictionary<string, object>>();
        internal Dictionary<string, string> LegacyStableHashes;
    }

    private static MigrationFixture CreateMigrationFixture(string target, string output, string settings, string studio,
        Dictionary<string, object> report)
    {
        var fixture = new MigrationFixture { Target = target, LegacySettings = settings, LegacyStudio = studio,
            NewSettings = Path.Combine(target, "UserData") };
        string playlist = Path.Combine(studio, "playlist"), cache = WorkspaceStorage.Current.CacheProfile;
        string newCache = Path.Combine(target, "Cache", "profiles", UpdateDownloadCache.ProfileScope(target,
            fixture.NewSettings, Path.Combine(fixture.NewSettings, "playlist")));
        string oldAudio = Path.Combine(settings, "workspace", "game-audio-diagnostics");
        fixture.Mappings.Add(oldAudio, Path.Combine(fixture.NewSettings, "diagnostics", "game-audio"));
        fixture.Mappings.Add(settings, fixture.NewSettings);
        fixture.Mappings.Add(playlist, Path.Combine(fixture.NewSettings, "playlist"));
        fixture.Mappings.Add(cache, newCache);
        fixture.Mappings.Add(Path.Combine(target, "logs"), Path.Combine(fixture.NewSettings, "logs"));
        foreach (string path in new[] { Path.Combine(settings, "owned-default-profile.sentinel"),
            Path.Combine(playlist, "owned-default-library.sentinel"), Path.Combine(cache, "WebView2", "owned-browser.sentinel"),
            Path.Combine(cache, "preview", "owned-preview.sentinel"), Path.Combine(target, "logs", "owned-old-log.sentinel") })
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            File.WriteAllText(path, "Owned synthetic default storage fixture 3.17.4\n", Utf8);
        }
        string audioId = Guid.NewGuid().ToString("N");
        var audioStore = new GameAudioDiagnosticStore3173(oldAudio);
        Directory.CreateDirectory(audioStore.DirectoryFor(audioId));
        WriteOwnedWave(audioStore.AudioPath(audioId));
        audioStore.CommitCapturedAudio(new GameAudioTake3173 { Id = audioId, State = "captured",
            CreatedUtc = DateTime.UtcNow.ToString("O"),
            Capture = new GameAudioCaptureInfo3173 { CapturedDurationMs = 1000 },
            CaptureDetails = new GameAudioCaptureResult3173 { FilePath = audioStore.AudioPath(audioId), FramesWritten = 44100,
                SampleRate = 44100, Channels = 1, StartTimestamp = 0, StopTimestamp = 44100, StopwatchFrequency = 44100 },
            Playback = new PlaybackRunReport { Status = "owned-fixture", Evidence = "Synthetic silent preservation fixture. No capture or inference." } });
        File.WriteAllBytes(Path.Combine(playlist, "owned-library.mid"), FixtureMidi());
        var before = SnapshotRoots(new[] { settings, playlist, cache, Path.Combine(target, "logs") });
        string beforeDirectory = Path.Combine(output, "private-owned", "migration-before");
        Directory.CreateDirectory(beforeDirectory);
        int index = 0;
        foreach (var file in before.OrderBy(pair => pair.Key, StringComparer.Ordinal))
        {
            string name = Path.GetFileName(file.Key);
            if (name == "queue.lock" || name == ApplicationCacheStorage311.LeaseFileName) continue;
            string destination = MapFixturePath(file.Key, fixture.Mappings, false);
            Require(destination != file.Key && IsUnder(target, destination), "Unmapped default fixture file.");
            string copy = Path.Combine(beforeDirectory, (++index).ToString("D4") + ".before");
            File.Copy(file.Key, copy, false);
            fixture.Files.Add(new Dictionary<string, object> {
                { "source", file.Key }, { "destination", destination }, { "original_copy", copy }, { "sha256", file.Value },
                { "kind", file.Key == Path.Combine(settings, "settings.json") ? "settings" :
                    name.EndsWith(".json", StringComparison.OrdinalIgnoreCase) || name.EndsWith(".json.bak", StringComparison.OrdinalIgnoreCase) ? "json" : "bytes" }
            });
        }
        report["migration_fixture"] = new Dictionary<string, object> {
            { "scope", "OWNED_FRESH_DEFAULT_KNOWNFOLDERS" }, { "legacy_settings", settings }, { "legacy_studio", studio },
            { "local_settings", fixture.NewSettings }, { "mappings", fixture.Mappings }, { "files", fixture.Files },
            { "synthetic_audio_only", true }, { "profile_overrides_absent", true }
        };
        return fixture;
    }

    private static void VerifyAndRebindMigration(MigrationFixture fixture, RecognitionFixture recognition,
        PreservationFixture preservation, Dictionary<string, object> report)
    {
        var serializer = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024, RecursionLimit = 100 };
        foreach (var row in fixture.Files)
        {
            string source = (string)row["source"], destination = (string)row["destination"], digest = (string)row["sha256"];
            Require(File.Exists(source) && Hash(source) == digest && File.Exists(destination), "Default data source or destination differs.");
            if ((string)row["kind"] == "settings") continue; // Selected values and the genuine target release are checked separately.
            if ((string)row["kind"] == "json")
            {
                object expected = serializer.DeserializeObject(File.ReadAllText(source, Utf8));
                bool rebased = RebaseFixtureJson(expected, null, fixture.Mappings);
                object actual = serializer.DeserializeObject(File.ReadAllText(destination, Utf8));
                Require(JsonEqual(expected, actual), "Migrated JSON changed more than owned paths.");
                if (rebased)
                {
                    string preserved = Path.Combine(fixture.NewSettings, "migration-preserved", "references", digest + ".json");
                    Require(File.Exists(preserved) && Hash(preserved) == digest, "Original JSON references were not retained.");
                    fixture.RebasedJsonFiles++;
                }
                else Require(Hash(destination) == digest, "Unchanged JSON was unexpectedly rewritten.");
            }
            else { Require(Hash(destination) == digest, "Migrated binary/user bytes differ."); fixture.CopiedImmutableFiles++; }
        }
        recognition.QueueFile = MapFixturePath(recognition.QueueFile, fixture.Mappings, true);
        recognition.MidiFile = MapFixturePath(recognition.MidiFile, fixture.Mappings, true);
        recognition.MetadataFile = MapFixturePath(recognition.MetadataFile, fixture.Mappings, true);
        recognition.SourceHashes = recognition.SourceHashes.ToDictionary(pair => MapFixturePath(pair.Key, fixture.Mappings, true), pair => pair.Value);
        var facts = (Dictionary<string, object>)report["recognition_fixture"];
        facts["queue_sha256_before_migration"] = recognition.QueueHash;
        facts["metadata_sha256_before_migration"] = recognition.MetadataHash;
        facts["interrupted_job_sha256_before_migration"] = recognition.InterruptedHash;
        recognition.QueueHash = Hash(recognition.QueueFile); recognition.MetadataHash = Hash(recognition.MetadataFile);
        var queue = serializer.Deserialize<SongRecognitionQueueData3170>(File.ReadAllText(recognition.QueueFile, Utf8));
        recognition.InterruptedHash = HashBytes(Utf8.GetBytes(serializer.Serialize(queue.Jobs.Single(job => job.Id == recognition.InterruptedId))));
        facts["queue_file"] = recognition.QueueFile; facts["midi_file"] = recognition.MidiFile; facts["metadata_file"] = recognition.MetadataFile;
        facts["queue_sha256_before"] = recognition.QueueHash; facts["metadata_sha256_before"] = recognition.MetadataHash;
        facts["interrupted_job_sha256_before"] = recognition.InterruptedHash;
        facts["source_files_sha256"] = recognition.SourceHashes;
        facts["post_migration_baseline_after_verified_path_rebase"] = true;
        preservation.SettingsFile = Path.Combine(fixture.NewSettings, "settings.json");
        preservation.ProfileFile = MapFixturePath(preservation.ProfileFile, fixture.Mappings, true);
        preservation.ProjectFile = MapFixturePath(preservation.ProjectFile, fixture.Mappings, true);
        var files = preservation.Files.ToArray(); preservation.Files.Clear();
        foreach (var file in files) preservation.Files.Add(MapFixturePath(file.Key, fixture.Mappings, true), file.Value);
        var migration = (Dictionary<string, object>)report["migration_fixture"];
        migration["byte_identical_files"] = fixture.CopiedImmutableFiles; migration["rebased_json_files"] = fixture.RebasedJsonFiles;
    }

    private static bool VerifySourceUserFiles(MigrationFixture fixture)
    { return fixture.Files.All(row => File.Exists((string)row["source"]) && Hash((string)row["source"]) == (string)row["sha256"]); }

    private static bool VerifyPortableMigration(string target)
    {
        string marker = Path.Combine(target, "portable.mode"), journal = Path.Combine(target, "UserData", "storage-migration3174.json");
        if (!File.Exists(marker) || File.ReadAllText(marker, Utf8) != "Pianino Studio local user data\n" || !File.Exists(journal)) return false;
        var record = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(journal, Utf8));
        return (int)record["SchemaVersion"] == 1 && (bool)record["Completed"] && (string)record["ApplicationDirectory"] == target;
    }

    private static bool IsExactSettingsVersion(string path, string version)
    {
        var record = new JavaScriptSerializer().Deserialize<Tower_Unite_Instrument_Autoplayer.Properties.UserSettingsSnapshot>(File.ReadAllText(path, Utf8));
        return record != null && record.Format == 1 && record.Release == version
            && record.Application == Tower_Unite_Instrument_Autoplayer.Properties.UserSettingsMigration.SectionName;
    }

    private static Dictionary<string, string> SnapshotRoots(IEnumerable<string> roots)
    {
        var files = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (string root in roots)
        {
            UpdatePackageService.AssertNoReparseAncestors(root);
            if (!Directory.Exists(root)) continue;
            foreach (string path in Directory.GetFiles(root, "*", SearchOption.AllDirectories))
            { UpdatePackageService.AssertNoReparseAncestors(path); Require(files.Count < 20000, "Owned snapshot bound exceeded."); files[path] = Hash(path); }
        }
        return files;
    }
    private static bool SameSnapshot(Dictionary<string, string> first, Dictionary<string, string> second)
    { return first.Count == second.Count && first.All(pair => second.ContainsKey(pair.Key) && second[pair.Key] == pair.Value); }
    private static bool IsUnder(string root, string path)
    { return Path.GetFullPath(path).StartsWith(Path.GetFullPath(root).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase); }
    private static string MapFixturePath(string value, Dictionary<string, string> mappings, bool mustExist)
    {
        if (string.IsNullOrEmpty(value) || !Path.IsPathRooted(value)) return value;
        foreach (var pair in mappings.OrderByDescending(item => item.Key.Length))
        {
            string mapped = string.Equals(value, pair.Key, StringComparison.OrdinalIgnoreCase) ? pair.Value
                : IsUnder(pair.Key, value) ? Path.Combine(pair.Value, Path.GetFullPath(value).Substring(pair.Key.Length + 1)) : null;
            if (mapped != null) return !mustExist || File.Exists(mapped) || Directory.Exists(mapped) ? mapped : value;
        }
        return value;
    }
    private static bool IsFixturePathField(string name)
    { return name != null && (name.EndsWith("Path", StringComparison.OrdinalIgnoreCase) || name.EndsWith("Paths", StringComparison.OrdinalIgnoreCase)
        || name.EndsWith("Directory", StringComparison.OrdinalIgnoreCase) || name == "SourceUrl" || name == "LastSongSource" || name == "Source"); }
    private static bool RebaseFixtureJson(object value, string name, Dictionary<string, string> mappings)
    {
        bool changed = false;
        var dictionary = value as Dictionary<string, object>;
        if (dictionary != null)
        {
            foreach (string key in dictionary.Keys.ToArray())
            {
                string text = dictionary[key] as string;
                if (text != null && IsFixturePathField(key))
                { string mapped = MapFixturePath(text, mappings, true); if (mapped != text) { dictionary[key] = mapped; changed = true; } }
                else changed |= RebaseFixtureJson(dictionary[key], key, mappings);
            }
        }
        else
        {
            var list = value as IList;
            if (list != null) for (int index = 0; index < list.Count; index++)
            {
                string text = list[index] as string;
                if (text != null && IsFixturePathField(name))
                { string mapped = MapFixturePath(text, mappings, true); if (mapped != text) { list[index] = mapped; changed = true; } }
                else changed |= RebaseFixtureJson(list[index], name, mappings);
            }
        }
        return changed;
    }
    private static bool JsonEqual(object first, object second)
    {
        if (ReferenceEquals(first, second)) return true;
        if (first == null || second == null) return false;
        var a = first as Dictionary<string, object>; var b = second as Dictionary<string, object>;
        if (a != null || b != null) return a != null && b != null && a.Count == b.Count && a.All(pair => b.ContainsKey(pair.Key) && JsonEqual(pair.Value, b[pair.Key]));
        var aa = first as IList; var bb = second as IList;
        if (aa != null || bb != null) return aa != null && bb != null && aa.Count == bb.Count && Enumerable.Range(0, aa.Count).All(index => JsonEqual(aa[index], bb[index]));
        return first.Equals(second);
    }

    private static IntPtr FindOwnedMainWindow(int process)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, value) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window) || GetWindow(window, 4) != IntPtr.Zero) return true;
            var title = new StringBuilder(256); var kind = new StringBuilder(128);
            GetWindowText(window, title, title.Capacity); GetClassName(window, kind, kind.Capacity);
            // The migration progress dialog and author warning are not the main
            // window and cannot satisfy this exact observed title/class check.
            if (title.ToString() == "Pianino Studio" && kind.ToString().StartsWith("WindowsForms10.Window", StringComparison.Ordinal)) found = window;
            return true;
        }, IntPtr.Zero);
        return found;
    }

    private sealed class PreservationFixture
    {
        internal readonly Dictionary<string, string> Files = new Dictionary<string, string>();
        internal string ProfileFile, ProjectFile, SettingsFile;
    }

    private static PreservationFixture CreatePreservationFixture(string target, string profileRoot)
    {
        var settings = new Tower_Unite_Instrument_Autoplayer.Properties.Settings();
        // Seed the exact old stable default snapshot, without changing the real
        // application's environment or the controller's framework user.config.
        string settingsFile = Path.Combine(profileRoot, "settings.json");
        settings.UseIsolatedProfile(settingsFile, new Version("3.17.3.0"));
        settings.HasRunBefore = true;
        settings.KeyboardMode = "PreserveTempo";
        settings.TempoChangesExplicitlyAllowed = false;
        settings.AutoTuneKeyboard = false;
        // Source tempo belongs to the saved document. The existing application
        // intentionally resets this legacy global multiplier to 1 on startup/save.
        settings.SpeedMultiplier = 1;
        settings.SingleKeyHoldMs = 27;
        settings.ChordInternalDelayMs = 9;
        settings.MaxNotesPerBurst = 7;
        settings.BurstGapMs = 17;
        settings.GetSongBpmApiKey = "owned-fixture-invalid-api-key";
        settings.OutputChoice = "Keyboard";
        settings.Save();
        var result = new PreservationFixture { SettingsFile = settingsFile };
        var execution = new KeyboardExecutionProfile {
            Id = "owned-upgrade-profile3174", Name = "Owned preserved keyboard profile",
            MinimumHoldMs = 20, MinimumKeyGapMs = 20, MinimumModifierLeadMs = 2,
            MaximumChordKeys = 7, MinimumBurstGapMs = 3, Instrument = "Piano",
            ProcessName = "owned-fixture", Layout = "Virtual Piano / Tower Unite"
        };
        result.ProfileFile = Path.Combine(WorkspaceStorage.Current.Workspace, "execution-profiles.json");
        new KeyboardProfileStore(result.ProfileFile).Save(new KeyboardProfileCollection {
            SelectedId = execution.Id, Profiles = new List<KeyboardExecutionProfile> { execution }
        });
        result.ProjectFile = Path.Combine(WorkspaceStorage.Current.Workspace, "owned-preserved-project.autoplay");
        SongDocumentCodec.SaveAtomic(result.ProjectFile, new SongDocument {
            Notes = "qwe", NormalDelayMs = 347, FastDelayMs = 131, ExecutionProfile = execution
        });
        result.Files.Add(result.ProfileFile, Hash(result.ProfileFile));
        result.Files.Add(result.ProjectFile, Hash(result.ProjectFile));
        // Synthetic bytes are never represented as an installed/usable model or credential.
        // The updater must preserve the entire unlisted runtime/model/workspace subtree.
        foreach (string relative in new[] {
            "song-recognition/runtime/owned-update-model-fixture/models/model.onnx",
            "song-recognition/runtime/owned-update-model-fixture/complete.sha256",
            "song-recognition/runtime/owned-update-model-fixture/tools/tool.sentinel",
            "owned-keys/invalid-private-key.sentinel", "original-midi/owned-saved-midi.sentinel"
        })
        {
            string path = Path.Combine(WorkspaceStorage.Current.Workspace, relative.Replace('/', Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            File.WriteAllText(path, "Owned synthetic preservation fixture only; " + relative + "\n", Utf8);
            result.Files.Add(path, Hash(path));
        }
        Require(VerifyPreservationFixture(result, new Dictionary<string, object>()), "Preservation fixture is not internally valid.");
        return result;
    }

    private static bool VerifyPreservationFixture(PreservationFixture fixture, Dictionary<string, object> result)
    {
        Require(fixture != null, "Missing selected settings/profile/model fixture.");
        var settings = new Tower_Unite_Instrument_Autoplayer.Properties.Settings();
        settings.UseIsolatedProfile(fixture.SettingsFile, new Version("3.17.3.0"));
        bool settingsPreserved = settings.KeyboardMode == "PreserveTempo" && !settings.TempoChangesExplicitlyAllowed
            && !settings.AutoTuneKeyboard && settings.SpeedMultiplier == 1
            && settings.SingleKeyHoldMs == 27 && settings.ChordInternalDelayMs == 9
            && settings.MaxNotesPerBurst == 7 && settings.BurstGapMs == 17;
        bool keyPreserved = settings.GetSongBpmApiKey == "owned-fixture-invalid-api-key";
        bool filesPreserved = fixture.Files.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value);
        var collection = new KeyboardProfileStore(fixture.ProfileFile).Load();
        var profile = collection.Profiles.Single();
        bool profilePreserved = collection.SelectedId == "owned-upgrade-profile3174" && profile.Id == collection.SelectedId
            && profile.MinimumHoldMs == 20 && profile.MinimumKeyGapMs == 20 && profile.MinimumModifierLeadMs == 2;
        result["selected_tempo_settings_preserved"] = settingsPreserved;
        result["execution_profile_preserved"] = filesPreserved && profilePreserved;
        result["synthetic_key_preserved"] = keyPreserved && filesPreserved;
        result["model_workspace_files_preserved"] = filesPreserved;
        return settingsPreserved && keyPreserved && filesPreserved && profilePreserved;
    }

    private sealed class RollbackReceipt
    {
        public int ProcessId { get; set; }
        public long StartTicks { get; set; }
        public string Executable { get; set; }
        public string TargetAssemblySha256 { get; set; }
        public string WorkDirectory { get; set; }
        public string LocalJournalPath { get; set; }
    }

    private static int RunRollbackParent(string[] args)
    {
        string target = Path.GetFullPath(args[1]), receipt = Path.GetFullPath(args[2]);
        Require(Path.GetFileName(target) == "App" && File.Exists(Path.Combine(target, App))
            && !File.Exists(receipt) && Directory.Exists(Path.GetDirectoryName(receipt)), "Invalid owned rollback fixture.");
        // The controller references the published predecessor. Load the exact
        // installed target in a separate child and call its actual initializer
        // and rollback API, so the copied helper uses the new local state rules.
        foreach (string variable in ProfileVariables) Environment.SetEnvironmentVariable(variable, null);
        Assembly installed = Assembly.LoadFile(Path.Combine(target, App));
        Require(installed.GetName().Version.ToString() == Version, "Rollback launcher loaded the wrong application.");
        Type workspace = installed.GetType("Tower_Unite_Instrument_Autoplayer.Core.WorkspaceStorage", true);
        workspace.GetMethod("Initialize", BindingFlags.Static | BindingFlags.NonPublic, null, new[] { typeof(string) }, null)
            .Invoke(null, new object[] { target });
        Type launcher = installed.GetType("Tower_Unite_Instrument_Autoplayer.Core.Updates.UpdateLauncher", true);
        Type packages = installed.GetType("Tower_Unite_Instrument_Autoplayer.Core.Updates.UpdatePackageService", true);
        string localWork = (string)launcher.GetProperty("WorkDirectory").GetValue(null, null);
        Require(localWork == Path.Combine(target, "UserData", "updates"), "Target rollback work is not local.");
        object[] journalArguments = { target, null };
        packages.GetMethod("ReadLastJournal", BindingFlags.Static | BindingFlags.NonPublic).Invoke(null, journalArguments);
        string journalPath = (string)journalArguments[1];
        Require(IsUnder(Path.Combine(localWork, "rollback"), journalPath), "Target rollback journal is not local.");
        using (Process helper = (Process)launcher.GetMethod("Start").Invoke(null, new object[] { target, null, true }))
        {
            Require(helper != null && helper.Handle != IntPtr.Zero, "Rollback helper did not start.");
            var identity = new RollbackReceipt { ProcessId = helper.Id,
                StartTicks = helper.StartTime.ToUniversalTime().Ticks, Executable = helper.StartInfo.FileName,
                TargetAssemblySha256 = Hash(installed.Location), WorkDirectory = localWork, LocalJournalPath = journalPath };
            UpdatePackageService.WriteJsonAtomic(receipt, identity);
            var timer = Stopwatch.StartNew();
            // The controller first opens the real process handle, then permits this
            // parent to exit. This prevents an exit-code race with a short-lived helper.
            while (!File.Exists(receipt + ".observed"))
            {
                Require(timer.Elapsed < TimeSpan.FromSeconds(15), "Rollback observer did not bind the helper.");
                Thread.Sleep(20);
            }
        }
        return 0;
    }

    private static void RunNativeRollback(string target, string output, string work, RecognitionFixture recognition,
        PreservationFixture preservation, Dictionary<string, string> sentinels, Dictionary<string, string> playlist,
        MigrationFixture migration, Dictionary<string, object> result)
    {
        DiagnosticStage = "ROLLBACK_START";
        // The exact target has saved this owned profile as 3.17.4. Its published
        // predecessor deliberately refuses to overwrite a newer profile on exit.
        // Keep the complete pre-rollback bytes private and prove that protection.
        string newerSettingsPath = Path.Combine(Path.GetDirectoryName(work), "settings.json");
        Require(File.Exists(newerSettingsPath) && new FileInfo(newerSettingsPath).Length <= 1048576,
            "Owned newer settings are missing or unexpectedly large.");
        byte[] newerSettingsBytes = File.ReadAllBytes(newerSettingsPath);
        var newerSettings = new JavaScriptSerializer { MaxJsonLength = 1048576 }
            .Deserialize<Tower_Unite_Instrument_Autoplayer.Properties.UserSettingsSnapshot>(Utf8.GetString(newerSettingsBytes));
        Require(newerSettings != null && newerSettings.Format == 1 && newerSettings.Release == Version
            && newerSettings.Application == Tower_Unite_Instrument_Autoplayer.Properties.UserSettingsMigration.SectionName
            && newerSettings.Values != null, "The exact target did not persist the owned newer settings.");
        string newerSettingsHash = HashBytes(newerSettingsBytes);
        File.WriteAllBytes(Path.Combine(output, "private-owned", "newer-settings-before-rollback.json"), newerSettingsBytes);
        result["rollback_newer_settings_sha256_before"] = newerSettingsHash;
        result["rollback_newer_profile_guard_observed"] = false;
        result["rollback_newer_profile_guard_acknowledged"] = false;
        result["rollback_newer_profile_protected"] = false;
        string pointerPath = Path.Combine(target, ".pianino-last-update.json");
        var pointer = UpdatePackageService.ReadJsonFile<Dictionary<string, string>>(pointerPath);
        string legacyState = Path.Combine(Path.GetDirectoryName(target), ".pianino-updates", Path.GetFileName(target));
        string legacyJournal = pointer["JournalPath"];
        string localState = Path.Combine(work, "rollback");
        Require(IsUnder(legacyState, legacyJournal) && Path.GetFileName(legacyJournal) == "journal.json",
            "Original handoff pointer no longer protects the original helper.");
        var legacyRollbackHashes = SnapshotRoots(new[] { legacyState });
        string localJournal = Path.Combine(localState, Path.GetFileName(Path.GetDirectoryName(legacyJournal)), "journal.json");
        Check("original_rollback_pointer_and_verified_local_mirror_compatible", UpdatePackageService.CanRollback(target)
            && legacyRollbackHashes.Where(pair => Path.GetFileName(pair.Key) != "update.lock").All(pair => {
                string copy = Path.Combine(localState, pair.Key.Substring(legacyState.Length + 1));
                return File.Exists(copy) && Hash(copy) == pair.Value;
            }) && Hash(localJournal) == Hash(legacyJournal));
        result["original_rollback_pointer_and_verified_local_mirror_compatible"] = true;
        result["legacy_rollback_files_before"] = legacyRollbackHashes;
        result["local_rollback_journal"] = localJournal;
        File.Copy(pointerPath, Path.Combine(output, "private-owned", "original-pointer-before-rollback.json"), false);
        File.Copy(localJournal, Path.Combine(output, "private-owned", "local-journal-before-rollback.json"), false);
        string newHelperHash = Hash(Path.Combine(target, "Pianino.Updater.exe"));
        string receiptPath = Path.Combine(output, "private-owned", "rollback-helper.json");
        string driverPath = Assembly.GetExecutingAssembly().Location;
        using (Process launcher = Process.Start(new ProcessStartInfo(driverPath,
            "--rollback-parent " + UpdateLauncher.QuoteArgument(target) + " " + UpdateLauncher.QuoteArgument(receiptPath)) {
            WorkingDirectory = Path.GetDirectoryName(driverPath), UseShellExecute = false
        }))
        {
            Require(launcher != null, "Owned rollback parent did not start.");
            RememberOwned(launcher);
            DiagnosticStage = "ROLLBACK_WAIT_RECEIPT";
            var timer = Stopwatch.StartNew();
            while (!File.Exists(receiptPath))
            {
                Require(!launcher.HasExited && timer.Elapsed < TimeSpan.FromSeconds(15), "Rollback helper receipt missing.");
                Thread.Sleep(20);
            }
            RollbackReceipt receipt = null;
            while (receipt == null)
            {
                try { receipt = new JavaScriptSerializer().Deserialize<RollbackReceipt>(File.ReadAllText(receiptPath, Utf8)); }
                catch (IOException) { }
                catch (ArgumentException) { }
                Require(timer.Elapsed < TimeSpan.FromSeconds(15), "Rollback helper receipt incomplete.");
                if (receipt == null) Thread.Sleep(20);
            }
            using (Process helper = Process.GetProcessById(receipt.ProcessId))
            {
                DiagnosticStage = "ROLLBACK_BIND_HELPER";
                Require(helper.Handle != IntPtr.Zero && helper.StartTime.ToUniversalTime().Ticks == receipt.StartTicks,
                    "Rollback helper process identity changed.");
                RememberOwned(helper);
                string helperPath = Path.GetFullPath(helper.MainModule.FileName);
                string helpers = Path.GetFullPath(Path.Combine(work, "helpers")) + Path.DirectorySeparatorChar;
                Check("native_rollback_uses_exact_target_helper", helperPath.StartsWith(helpers, StringComparison.OrdinalIgnoreCase)
                    && string.Equals(helperPath, receipt.Executable, StringComparison.OrdinalIgnoreCase)
                    && Hash(helperPath) == newHelperHash && receipt.TargetAssemblySha256 == (string)result["application_sha256"]
                    && receipt.WorkDirectory == work && receipt.LocalJournalPath == localJournal);
                var job = UpdatePackageService.ReadJsonFile<UpdateJob>(Path.Combine(Path.GetDirectoryName(helperPath), "job.json"));
                Check("native_rollback_job_binds_owned_parent_and_target", job.Mode == "rollback"
                    && job.TargetDirectory == target && job.StateDirectory == work && job.ParentProcessId == launcher.Id
                    && job.ParentStartTimeUtcTicks == launcher.StartTime.ToUniversalTime().Ticks);
                File.WriteAllText(receiptPath + ".observed", "owned helper handle observed", Utf8);
                DiagnosticStage = "ROLLBACK_WAIT_HELPER";
                Check("native_rollback_parent_exits_normally", launcher.WaitForExit(15000) && launcher.ExitCode == 0);
                Check("native_rollback_helper_exits_successfully", helper.WaitForExit(60000) && helper.ExitCode == 0);
                string rollbackLog = Path.Combine(Path.GetDirectoryName(helperPath), "update-result.log");
                Check("native_rollback_log_confirms_completion", File.ReadAllText(rollbackLog).Contains("rollback completed"));
                var finalizedPointer = UpdatePackageService.ReadJsonFile<Dictionary<string, string>>(pointerPath);
                Check("native_rollback_finalizes_local_state_only", UpdatePackageService.ReadJsonFile<UpdateJournal>(localJournal).State == "rolled-back"
                    && finalizedPointer != null && finalizedPointer.Count == 1 && finalizedPointer.ContainsKey("JournalPath")
                    && string.Equals(finalizedPointer["JournalPath"], localJournal, StringComparison.OrdinalIgnoreCase)
                    && SameSnapshot(legacyRollbackHashes, SnapshotRoots(new[] { legacyState })));
                result["native_rollback_finalizes_local_state_only"] = true;
            }
        }
        DiagnosticStage = "ROLLBACK_VERIFY_BYTES";
        bool? restoredApp = ObserveRollbackIdentity(result, "rollback_restored_application_bytes_exact",
            () => Hash(Path.Combine(target, App)) == OriginalAppSha);
        bool? restoredHelper = ObserveRollbackIdentity(result, "rollback_restored_updater_bytes_exact",
            () => Hash(Path.Combine(target, "Pianino.Updater.exe")) == OriginalUpdaterSha);
        bool? restoredVersion = ObserveRollbackIdentity(result, "rollback_restored_application_version_exact",
            () => AssemblyName.GetAssemblyName(Path.Combine(target, App)).Version.ToString() == "3.17.3.0");
        bool? restoredChannel = ObserveRollbackIdentity(result, "rollback_restored_channel_bytes_exact",
            () => Hash(Path.Combine(target, "update-channel.json")) == ChannelSha);
        bool? noOldOffer = ObserveRollbackIdentity(result, "rollback_original_client_has_no_rollback_offer",
            () => !UpdatePackageService.CanRollback(target));
        Check("native_rollback_restores_exact_published3173", restoredApp == true && restoredHelper == true
            && restoredVersion == true && restoredChannel == true && noOldOffer == true);
        int notices = 0;
        Process restored = null;
        var watch = Stopwatch.StartNew();
        bool mainVisible = false, mainReady = false;
        DiagnosticStage = "ROLLBACK_WAIT_WINDOW";
        while (watch.Elapsed < TimeSpan.FromSeconds(60))
        {
            if (restored != null) { restored.Dispose(); restored = null; }
            restored = FindOwnedProcess(Path.Combine(target, App), Path.GetFileNameWithoutExtension(App));
            if (restored != null)
            {
                RememberOwned(restored);
                notices += DismissOwnedUsageNotice(restored.Id);
                restored.Refresh();
                IntPtr actualMain = FindOwnedMainWindow(restored.Id);
                var kind = new StringBuilder(128);
                GetClassName(actualMain, kind, kind.Capacity);
                mainVisible = actualMain != IntPtr.Zero && IsWindowVisible(actualMain)
                    && kind.ToString().StartsWith("WindowsForms10.Window", StringComparison.Ordinal);
                IntPtr mainWindow = actualMain;
                string[] dialogs = ObserveOwnedDialogs(restored.Id, mainWindow);
                bool enabled = mainVisible && IsWindowEnabled(mainWindow), idle = false, responsive = false;
                if (enabled && dialogs.Length == 0)
                {
                    try { idle = restored.WaitForInputIdle(100); }
                    catch (InvalidOperationException) { }
                    if (idle)
                    {
                        UIntPtr ignored;
                        // WM_NULL only observes the actual window's message loop;
                        // it never creates a synthetic health acknowledgement.
                        responsive = SendMessageTimeout(mainWindow, 0, IntPtr.Zero, IntPtr.Zero, 0x0002, 100, out ignored) != IntPtr.Zero;
                    }
                }
                mainReady = mainVisible && enabled && idle && responsive && dialogs.Length == 0;
                result["rollback_main_enabled"] = enabled; result["rollback_main_input_idle"] = idle;
                result["rollback_main_responsive"] = responsive; result["rollback_main_ready"] = mainReady;
                result["rollback_dialog_kinds"] = dialogs;
                if (notices > 0 && mainReady) break;
            }
            Thread.Sleep(100);
        }
        try
        {
            Check("native_rollback_reopens_original_main_window_and_warning", restored != null && !restored.HasExited
                && mainVisible && mainReady && notices > 0);
            // This process was discovered by PID, not created with Process.Start
            // in this controller. Retain its handle before exit so CLR4.8 can
            // read the real exit code after the OS has retired the PID.
            Require(restored.Handle != IntPtr.Zero, "Restored application handle unavailable.");
            DiagnosticStage = "ROLLBACK_CLOSE_WINDOW";
            IntPtr restoredMainWindow = restored.MainWindowHandle;
            bool closeAccepted = restored.CloseMainWindow();
            result["rollback_close_request_accepted"] = closeAccepted;
            bool closeExited = false, onlyExpectedDialog = true, guardObserved = false, guardAcknowledged = false;
            var closeWatch = Stopwatch.StartNew();
            while (closeAccepted && closeWatch.ElapsedMilliseconds < 30000)
            {
                long remainingWait = 30000 - closeWatch.ElapsedMilliseconds;
                if (remainingWait <= 0) break;
                if (restored.WaitForExit((int)Math.Min(100, remainingWait)))
                { closeExited = true; break; }
                onlyExpectedDialog = AcknowledgeOwnedNewerProfileGuard(restored.Id, restoredMainWindow,
                    newerSettingsPath, newerSettingsHash, closeWatch, ref guardObserved, ref guardAcknowledged);
                result["rollback_newer_profile_guard_observed"] = guardObserved;
                result["rollback_newer_profile_guard_acknowledged"] = guardAcknowledged;
                if (!onlyExpectedDialog) break;
            }
            result["rollback_close_exited"] = closeExited;
            bool closeExitZero = closeExited && restored.ExitCode == 0;
            result["rollback_close_exit_code_zero"] = closeExitZero;
            bool newerProfileProtected = File.Exists(newerSettingsPath) && Hash(newerSettingsPath) == newerSettingsHash;
            result["rollback_newer_profile_protected"] = newerProfileProtected;
            result["rollback_newer_settings_sha256_after"] = File.Exists(newerSettingsPath) ? Hash(newerSettingsPath) : null;
            if (!closeExited) result["rollback_dialog_kinds"] = ObserveOwnedDialogs(restored.Id, restored.MainWindowHandle);
            Check("native_rollback_closes_original_main_window_normally", closeAccepted && closeExited && closeExitZero
                && onlyExpectedDialog && guardObserved && guardAcknowledged && newerProfileProtected);
        }
        finally { if (restored != null) restored.Dispose(); }
        DiagnosticStage = "ROLLBACK_VERIFY_PRESERVATION";
        Check("native_rollback_preserves_all_selected_and_recognition_data",
            VerifyPreservationFixture(preservation, result) && VerifyRecognitionFixture(recognition, result)
            && Hash(newerSettingsPath) == newerSettingsHash
            && sentinels.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value)
            && playlist.All(pair => File.Exists(Path.Combine(target, pair.Key)) && Hash(Path.Combine(target, pair.Key)) == pair.Value));
        result["native_rollback_process"] = "PASS_ACTUAL_HELPER_AND_RESTORED_MAIN_WINDOW";
        result["rollback_user_data_preserved"] = true;
        DiagnosticStage = "ROLLBACK_VERIFY_PORTABLE_STARTUP";
        Check("native_rollback_portable_relaunch_without_overrides", VerifyRestoredPortableStartup(target, newerSettingsPath, newerSettingsHash));
        result["native_rollback_portable_relaunch_without_overrides"] = true;
        Check("rollback_portable_marker_and_default_sources_preserved", VerifyPortableMigration(target)
            && preservation.SettingsFile == Path.Combine(target, "UserData", "settings.json")
            && SameSnapshot(migration.LegacyStableHashes, SnapshotRoots(new[] { migration.LegacySettings, migration.LegacyStudio })));
        result["rollback_portable_marker_and_default_sources_preserved"] = true;
    }

    private static bool VerifyRestoredPortableStartup(string target, string settingsPath, string settingsHash)
    {
        // The real new helper necessarily gives its child the selected profile.
        // A second normal launch removes those overrides and independently proves
        // that the unchanged predecessor follows portable.mode into local UserData.
        var start = new ProcessStartInfo(Path.Combine(target, App)) { WorkingDirectory = target, UseShellExecute = false };
        foreach (string variable in ProfileVariables) start.EnvironmentVariables.Remove(variable);
        start.EnvironmentVariables.Remove(UpdateStartup.HealthTokenVariable);
        start.EnvironmentVariables.Remove(UpdateStartup.HealthDirectoryVariable);
        using (Process restored = Process.Start(start))
        {
            if (restored == null) return false;
            RememberOwned(restored); if (restored.Handle == IntPtr.Zero) return false;
            int notices = 0; IntPtr main = IntPtr.Zero; var timer = Stopwatch.StartNew(); bool ready = false;
            while (!restored.HasExited && timer.Elapsed < TimeSpan.FromSeconds(60))
            {
                notices += DismissOwnedUsageNotice(restored.Id);
                main = FindOwnedMainWindow(restored.Id);
                if (main != IntPtr.Zero && IsWindowEnabled(main) && ObserveOwnedDialogs(restored.Id, main).Length == 0)
                {
                    bool idle = false; try { idle = restored.WaitForInputIdle(100); } catch (InvalidOperationException) { }
                    UIntPtr ignored;
                    ready = idle && SendMessageTimeout(main, 0, IntPtr.Zero, IntPtr.Zero, 0x0002, 100, out ignored) != IntPtr.Zero;
                    if (ready && notices > 0) break;
                }
                Thread.Sleep(100);
            }
            if (!ready || notices == 0 || !restored.CloseMainWindow()) return false;
            bool observed = false, acknowledged = false, exited = false;
            var close = Stopwatch.StartNew();
            while (close.ElapsedMilliseconds < 30000)
            {
                if (restored.WaitForExit(100)) { exited = true; break; }
                if (!AcknowledgeOwnedNewerProfileGuard(restored.Id, main, settingsPath, settingsHash, close, ref observed, ref acknowledged)) return false;
            }
            return exited && restored.ExitCode == 0 && observed && acknowledged
                && File.Exists(settingsPath) && Hash(settingsPath) == settingsHash;
        }
    }

    private static bool? ObserveRollbackIdentity(Dictionary<string, object> result, string name, Func<bool> observe)
    {
        // Evaluate every conjunct independently. false is an observed mismatch;
        // null means this particular read could not complete. Neither can pass.
        // The public exporter accepts only these fixed booleans/null, never an
        // exception, path, file hash or arbitrary dictionary from this probe.
        try { bool observed = observe(); result[name] = observed; return observed; }
        catch (Exception error)
        { result[name] = null; result[name + "_private_error_type"] = error.GetType().FullName; return null; }
    }

    // These are owned synthetic user-data fixtures, created and persisted by the
    // exact published3.17.3 queue/result-store APIs. No model inference is claimed.
    // Their before/after copies remain private; the exporter emits only booleans.
    private sealed class RecognitionFixture
    {
        internal string QueueFile, MidiFile, MetadataFile, BeforeDirectory, ReadyId, InterruptedId;
        internal string QueueHash, MidiHash, MetadataHash, InterruptedHash;
        internal Dictionary<string, string> SourceHashes;
    }

    private static RecognitionFixture CreateRecognitionFixture(string output, Dictionary<string, object> report)
    {
        var serializer = new JavaScriptSerializer { MaxJsonLength = 4 * 1024 * 1024, RecursionLimit = 60 };
        string root = Path.Combine(WorkspaceStorage.Current.Workspace, "song-recognition");
        string inputs = Path.Combine(WorkspaceStorage.Current.Workspace, "update-fixture-inputs");
        Directory.CreateDirectory(inputs);
        string readySource = Path.Combine(inputs, "ready-source.wav"), interruptedSource = Path.Combine(inputs, "interrupted-source.wav");
        WriteOwnedWave(readySource); WriteOwnedWave(interruptedSource);
        byte[] midi = FixtureMidi();
        int calls = 0;
        var entered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var fixture = new RecognitionFixture { QueueFile = Path.Combine(root, "queue.json"),
            BeforeDirectory = Path.Combine(output, "private-owned", "recognition-before"),
            SourceHashes = new Dictionary<string, string> { { readySource, Hash(readySource) }, { interruptedSource, Hash(interruptedSource) } } };
        using (var queue = new SongRecognitionQueue3170(root, async (job, progress, token) =>
        {
            if (Interlocked.Increment(ref calls) == 1)
            {
                string destination = Path.Combine(root, "results", job.Id, "transcription.mid");
                var analysis = new Dictionary<string, object> {
                    { "status", "completed" }, { "noteCount", 2 }, { "durationSeconds", 1.0 },
                    { "sourceOffsetSeconds", 0.0 }, { "midiPath", destination },
                    { "backend", new Dictionary<string, object> { { "id", "owned-update-preservation-fixture" },
                        { "device", "NO_INFERENCE" }, { "applicationVersion", "3.17.3.0" } } }
                };
                var metadata = new Dictionary<string, object> {
                    { "fixtureOnly", true }, { "source", job.SourceUrl }, { "title", "Owned update preservation fixture" },
                    { "analysis", analysis }, { "startSeconds", 0.0 }, { "endSeconds", 1.0 },
                    { "analysisEngine", "basic-pitch" }, { "melodicNoteCount", 2 }, { "usesPianoProjection", false },
                    { "studioNoteCount", null }, { "studioMidiSha256", null }, { "suppressQuietTailOnsets", true },
                    { "midiSha256", HashBytes(midi) }
                };
                SongRecognitionResultStore3170.Publish(Path.Combine(root, "results"), job.Id, midi,
                    Utf8.GetBytes(serializer.Serialize(metadata)), token);
                var validated = SongRecognitionEngine3170.ValidateMidi3171(destination, token);
                Require(validated.NoteCount == 2 && validated.MelodicNoteCount == 2, "Owned recognition MIDI is not valid.");
                return new SongRecognitionResult3170 { MidiPath = destination, Title = "Owned update preservation fixture",
                    NoteCount = 2, MelodicNoteCount = 2, DurationSeconds = 1.0 };
            }
            progress(SongRecognitionState3170.Recognizing, "Owned interrupted update fixture", 37);
            entered.TrySetResult(true);
            await Task.Delay(Timeout.Infinite, token).ConfigureAwait(false);
            return null;
        }))
        {
            fixture.ReadyId = queue.EnqueueAsync(readySource, new SongRecognitionOptions3170 { StartSeconds = 0, EndSeconds = 1 }).GetAwaiter().GetResult();
            var clock = Stopwatch.StartNew();
            while (queue.GetSnapshot().Single(job => job.Id == fixture.ReadyId).State != SongRecognitionState3170.Ready)
            { Require(clock.Elapsed < TimeSpan.FromSeconds(15), "Owned Ready fixture did not complete."); Thread.Sleep(10); }
            fixture.InterruptedId = queue.EnqueueAsync(interruptedSource, new SongRecognitionOptions3170 { StartSeconds = 0, EndSeconds = 1 }).GetAwaiter().GetResult();
            Require(entered.Task.Wait(15000), "Owned interrupted fixture did not start.");
            Task stop = queue.StopAsync(); Require(stop.Wait(30000), "Owned fixture queue did not stop."); stop.GetAwaiter().GetResult();
            var jobs = queue.GetSnapshot();
            Require(jobs.Length == 2 && jobs.Single(job => job.Id == fixture.ReadyId).State == SongRecognitionState3170.Ready
                && jobs.Single(job => job.Id == fixture.InterruptedId).State == SongRecognitionState3170.Interrupted
                && jobs.All(job => job.Attempt == 1), "Published3.17.3 did not persist the required real states.");
            fixture.MidiFile = jobs.Single(job => job.Id == fixture.ReadyId).SourceMidiPath;
            fixture.MetadataFile = Path.Combine(Path.GetDirectoryName(fixture.MidiFile), "recognition.json");
            fixture.InterruptedHash = HashBytes(Utf8.GetBytes(serializer.Serialize(jobs.Single(job => job.Id == fixture.InterruptedId))));
        }
        fixture.QueueHash = Hash(fixture.QueueFile); fixture.MidiHash = Hash(fixture.MidiFile); fixture.MetadataHash = Hash(fixture.MetadataFile);
        Directory.CreateDirectory(fixture.BeforeDirectory);
        File.Copy(fixture.QueueFile, Path.Combine(fixture.BeforeDirectory, "queue.json"));
        File.Copy(fixture.MidiFile, Path.Combine(fixture.BeforeDirectory, "transcription.mid"));
        File.Copy(fixture.MetadataFile, Path.Combine(fixture.BeforeDirectory, "recognition.json"));
        report["recognition_fixture"] = new Dictionary<string, object> {
            { "scope", "OWNED_SYNTHETIC_3173_QUEUE_PRESERVATION" }, { "created_by_version", "3.17.3.0" },
            { "queue_file", fixture.QueueFile }, { "midi_file", fixture.MidiFile }, { "metadata_file", fixture.MetadataFile },
            { "before_directory", fixture.BeforeDirectory }, { "ready_job_id", fixture.ReadyId }, { "interrupted_job_id", fixture.InterruptedId },
            { "queue_sha256_before", fixture.QueueHash }, { "midi_sha256_before", fixture.MidiHash },
            { "metadata_sha256_before", fixture.MetadataHash }, { "interrupted_job_sha256_before", fixture.InterruptedHash },
            { "source_files_sha256", fixture.SourceHashes }, { "real_model_inference", false }
        };
        return fixture;
    }

    private static bool VerifyRecognitionFixture(RecognitionFixture fixture, Dictionary<string, object> report)
    {
        Require(fixture != null, "Owned recognition preservation fixture is missing.");
        var serializer = new JavaScriptSerializer { MaxJsonLength = 4 * 1024 * 1024, RecursionLimit = 60 };
        var queue = serializer.Deserialize<SongRecognitionQueueData3170>(File.ReadAllText(fixture.QueueFile, Utf8));
        var ready = queue.Jobs.Single(job => job.Id == fixture.ReadyId);
        var interrupted = queue.Jobs.Single(job => job.Id == fixture.InterruptedId);
        var metadata = serializer.Deserialize<Dictionary<string, object>>(File.ReadAllText(fixture.MetadataFile, Utf8));
        var validation = SongRecognitionEngine3170.ValidateMidi3171(fixture.MidiFile, CancellationToken.None);
        bool queuePreserved = Hash(fixture.QueueFile) == fixture.QueueHash && queue.Version == 1 && queue.Jobs.Count == 2
            && ready.State == SongRecognitionState3170.Ready && ready.Attempt == 1 && ready.SourceMidiPath == fixture.MidiFile;
        bool midiPreserved = Hash(fixture.MidiFile) == fixture.MidiHash && validation.NoteCount == 2 && validation.MelodicNoteCount == 2;
        bool metadataPreserved = Hash(fixture.MetadataFile) == fixture.MetadataHash && (string)metadata["midiSha256"] == fixture.MidiHash
            && (bool)metadata["fixtureOnly"] && (string)metadata["analysisEngine"] == "basic-pitch";
        bool interruptedPreserved = interrupted.State == SongRecognitionState3170.Interrupted && interrupted.Attempt == 1
            && HashBytes(Utf8.GetBytes(serializer.Serialize(interrupted))) == fixture.InterruptedHash;
        bool sourcesPreserved = fixture.SourceHashes.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value);
        report["recognition_queue_preserved"] = queuePreserved; report["ready_midi_preserved"] = midiPreserved;
        report["ready_metadata_preserved"] = metadataPreserved; report["interrupted_job_preserved"] = interruptedPreserved;
        var facts = (Dictionary<string, object>)report["recognition_fixture"];
        facts["queue_sha256_after"] = Hash(fixture.QueueFile); facts["midi_sha256_after"] = Hash(fixture.MidiFile);
        facts["metadata_sha256_after"] = Hash(fixture.MetadataFile);
        facts["interrupted_job_sha256_after"] = HashBytes(Utf8.GetBytes(serializer.Serialize(interrupted)));
        facts["source_files_preserved"] = sourcesPreserved;
        return queuePreserved && midiPreserved && metadataPreserved && interruptedPreserved && sourcesPreserved;
    }

    private static byte[] FixtureMidi()
    {
        return new byte[] {
            0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,1,0xe0,
            0x4d,0x54,0x72,0x6b,0,0,0,32,
            0,0xff,0x51,3,7,0xa1,0x20, 0,0xc0,0, 0,0x90,60,100,
            0x83,0x60,0x80,60,0, 0,0x90,64,100, 0x83,0x60,0x80,64,0, 0,0xff,0x2f,0
        };
    }
    private static void WriteOwnedWave(string path)
    {
        using (var file = new BinaryWriter(File.Open(path, FileMode.CreateNew), Utf8))
        {
            file.Write(Encoding.ASCII.GetBytes("RIFF")); file.Write(88236); file.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            file.Write(16); file.Write((short)1); file.Write((short)1); file.Write(44100); file.Write(88200);
            file.Write((short)2); file.Write((short)16); file.Write(Encoding.ASCII.GetBytes("data")); file.Write(88200); file.Write(new byte[88200]);
        }
    }
    private static string HashBytes(byte[] bytes)
    { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant(); }
    private static void RememberOwned(Process process) { OwnedPids[process.Id] = process.StartTime.ToUniversalTime().Ticks; }
    private static void CollectOwnedProcesses(string target, string helpers)
    {
        string main = Path.Combine(target, App), helperPrefix = Path.GetFullPath(helpers).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        foreach (string name in new[] { Path.GetFileNameWithoutExtension(App), "Pianino.Updater" })
            foreach (var process in Process.GetProcessesByName(name))
                using (process)
                    try
                    {
                        if (process.HasExited) continue;
                        string path = Path.GetFullPath(process.MainModule.FileName);
                        if (string.Equals(path, main, StringComparison.OrdinalIgnoreCase)
                            || (path.StartsWith(helperPrefix, StringComparison.OrdinalIgnoreCase)
                                && string.Equals(Path.GetFileName(path), "Pianino.Updater.exe", StringComparison.OrdinalIgnoreCase))) RememberOwned(process);
                    }
                    catch (InvalidOperationException) { } catch (System.ComponentModel.Win32Exception) { }
    }
    private static Process FindOwnedProcess(string path, string name)
    {
        foreach (var p in Process.GetProcessesByName(name))
        {
            try { if (!p.HasExited && string.Equals(Path.GetFullPath(p.MainModule.FileName), path, StringComparison.OrdinalIgnoreCase)) return p; }
            catch (InvalidOperationException) { } catch (System.ComponentModel.Win32Exception) { }
            p.Dispose();
        }
        return null;
    }
    private static int DismissOwnedUsageNotice(int process)
    {
        int count = 0;
        EnumWindows((window, value) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var title = new StringBuilder(512); var kind = new StringBuilder(128); GetWindowText(window, title, title.Capacity); GetClassName(window, kind, kind.Capacity);
            if (kind.ToString() == "#32770" && title.ToString() == "Pianino Studio — предупреждение об использовании")
            {
                IntPtr button = FindOwnedUsageNoticeButton(window, process);
                if (IsOwnedUsageNoticeButton(window, button, process))
                {
                    UIntPtr messageResult;
                    // BM_CLICK on the real button, bounded to 250 ms (SMTO_ABORTIFHUNG).
                    // No activation, WM_COMMAND shortcut or synthetic health acknowledgement.
                    if (SendMessageTimeout(button, 0x00F5, IntPtr.Zero, IntPtr.Zero, 0x0002, 250, out messageResult) != IntPtr.Zero) count++;
                }
            }
            return true;
        }, IntPtr.Zero);
        return count;
    }
    private static string[] ObserveOwnedDialogs(int process, IntPtr mainWindow)
    {
        var kinds = new HashSet<string>();
        EnumWindows((window, value) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var kind = new StringBuilder(128); GetClassName(window, kind, kind.Capacity);
            if (kind.ToString() == "#32770")
            {
                var title = new StringBuilder(512); GetWindowText(window, title, title.Capacity);
                string category;
                switch (title.ToString())
                {
                    case "Pianino Studio — предупреждение об использовании": category = "AUTHOR_USAGE_WARNING"; break;
                    case "Pianino Studio — ошибка приложения": category = "APPLICATION_ERROR"; break;
                    case "Сохранение сеанса": category = "SAVE_SESSION_WARNING"; break;
                    case "Завершить распознавание": category = "RECOGNITION_CLOSE_CONFIRMATION"; break;
                    default: category = "OTHER_DIALOG"; break;
                }
                kinds.Add(category);
            }
            else if (window != mainWindow && GetWindow(window, 4) != IntPtr.Zero) kinds.Add("OWNED_FORM"); // GW_OWNER
            return true;
        }, IntPtr.Zero);
        return kinds.OrderBy(value => value, StringComparer.Ordinal).ToArray();
    }
    private static bool IsExactNewerProfileGuard(string title, string[] body)
    {
        return string.Equals(title, NewerProfileGuardTitle, StringComparison.Ordinal)
            && body != null && body.Length == 1 && string.Equals(body[0], NewerProfileGuardText, StringComparison.Ordinal);
    }
    private static bool AcknowledgeOwnedNewerProfileGuard(int process, IntPtr mainWindow, string settingsPath,
        string expectedSettingsHash, Stopwatch deadline, ref bool observed, ref bool acknowledged)
    {
        var dialogs = new List<IntPtr>();
        EnumWindows((window, value) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window) || window == mainWindow) return true;
            var kind = new StringBuilder(128); GetClassName(window, kind, kind.Capacity);
            if (kind.ToString() == "#32770" || GetWindow(window, 4) != IntPtr.Zero) dialogs.Add(window);
            return true;
        }, IntPtr.Zero);
        if (dialogs.Count == 0) return true;
        if (dialogs.Count != 1) return false;
        IntPtr dialog = dialogs[0];
        var title = new StringBuilder(512); var dialogKind = new StringBuilder(128);
        GetWindowText(dialog, title, title.Capacity); GetClassName(dialog, dialogKind, dialogKind.Capacity);
        if (dialogKind.ToString() != "#32770" || GetWindow(dialog, 4) != mainWindow || !IsWindowEnabled(dialog)) return false;
        var body = new List<string>(); var buttons = new List<IntPtr>(); bool readable = true;
        EnumChildWindows(dialog, (child, value) => {
            uint owner; GetWindowThreadProcessId(child, out owner);
            if (owner != process || !IsChild(dialog, child) || !IsWindowVisible(child)) return true;
            var kind = new StringBuilder(128); GetClassName(child, kind, kind.Capacity);
            if (kind.ToString() == "Button" && IsWindowEnabled(child)) buttons.Add(child);
            if (kind.ToString() != "Static") return true;
            int staticKind = GetWindowLong(child, -16) & 0x1f; // GWL_STYLE / SS_TYPEMASK
            // Icon/image Static controls return an image handle, not a body string.
            if (staticKind != 0 && staticKind != 1 && staticKind != 2 && staticKind != 11 && staticKind != 12) return true;
            long remaining = 30000 - deadline.ElapsedMilliseconds;
            if (remaining <= 0) { readable = false; return false; }
            var text = new StringBuilder(1024); UIntPtr copied;
            // WM_GETTEXT reads the actual static body across processes, bounded.
            if (SendMessageTextTimeout(child, 0x000D, new IntPtr(text.Capacity), text, 0x0002,
                    (uint)Math.Min(100, remaining), out copied) == IntPtr.Zero || copied.ToUInt64() >= 1023)
            { readable = false; return false; }
            if (text.Length != 0) body.Add(text.ToString());
            return true;
        }, IntPtr.Zero);
        if (!readable || !IsExactNewerProfileGuard(title.ToString(), body.ToArray()) || buttons.Count != 1) return false;
        long remainingText = 30000 - deadline.ElapsedMilliseconds;
        if (remainingText <= 0) return false;
        var caption = new StringBuilder(128); UIntPtr captionCopied;
        if (SendMessageTextTimeout(buttons[0], 0x000D, new IntPtr(caption.Capacity), caption, 0x0002,
                (uint)Math.Min(100, remainingText), out captionCopied) == IntPtr.Zero || captionCopied.ToUInt64() >= 127) return false;
        string label = caption.ToString().Replace("&", string.Empty).Trim();
        if (!string.Equals(label, "OK", StringComparison.OrdinalIgnoreCase)
            && !string.Equals(label, "ОК", StringComparison.OrdinalIgnoreCase)) return false;
        observed = true;
        if (!File.Exists(settingsPath) || Hash(settingsPath) != expectedSettingsHash) return false;
        if (acknowledged) return true;
        long remainingClick = 30000 - deadline.ElapsedMilliseconds;
        if (remainingClick <= 0 || !IsOwnedUsageNoticeButton(dialog, buttons[0], process)) return false;
        UIntPtr messageResult;
        acknowledged = SendMessageTimeout(buttons[0], 0x00F5, IntPtr.Zero, IntPtr.Zero, 0x0002,
            (uint)Math.Min(250, remainingClick), out messageResult) != IntPtr.Zero;
        return acknowledged;
    }
    private static IntPtr FindOwnedUsageNoticeButton(IntPtr dialog, int process)
    {
        IntPtr identified = GetDlgItem(dialog, 1);
        if (IsOwnedUsageNoticeButton(dialog, identified, process)) return identified;

        // The observed owned MB_OK dialog had no child with ID1. Enumerate only
        // its own standard, visible, enabled Button descendants and reject ambiguity.
        var buttons = new HashSet<IntPtr>();
        EnumChildWindows(dialog, (child, value) => {
            if (IsOwnedUsageNoticeButton(dialog, child, process)) buttons.Add(child);
            return true;
        }, IntPtr.Zero);
        var labelledOk = new List<IntPtr>();
        foreach (IntPtr button in buttons)
        {
            var caption = new StringBuilder(128); GetWindowText(button, caption, caption.Capacity);
            string normalized = caption.ToString().Replace("&", string.Empty).Trim();
            if (string.Equals(normalized, "OK", StringComparison.OrdinalIgnoreCase)
                || string.Equals(normalized, "ОК", StringComparison.OrdinalIgnoreCase)) labelledOk.Add(button);
        }
        if (labelledOk.Count == 1) return labelledOk[0];
        if (labelledOk.Count == 0 && buttons.Count == 1) return buttons.First();
        return IntPtr.Zero;
    }
    private static bool IsOwnedUsageNoticeButton(IntPtr dialog, IntPtr button, int process)
    {
        if (button == IntPtr.Zero || !IsChild(dialog, button) || !IsWindowVisible(button) || !IsWindowEnabled(button)) return false;
        uint owner; GetWindowThreadProcessId(button, out owner);
        if (owner != process) return false;
        var kind = new StringBuilder(128); GetClassName(button, kind, kind.Capacity);
        return string.Equals(kind.ToString(), "Button", StringComparison.OrdinalIgnoreCase);
    }
    private static string FailureReason(Exception error)
    {
        if (FailedCheck != null) return "CHECK_FAILED";
        for (int depth = 0; error.InnerException != null && depth < 8; depth++) error = error.InnerException;
        if (error is TimeoutException) return "TIMEOUT";
        if (error is OperationCanceledException) return "CANCELLED";
        if (error is System.Net.WebException || error is System.Net.Http.HttpRequestException) return "NETWORK_ERROR";
        if (error is System.Security.Authentication.AuthenticationException) return "TLS_ERROR";
        if (error is CryptographicException) return "CRYPTOGRAPHIC_ERROR";
        if (error is FileNotFoundException || error is DirectoryNotFoundException) return "FILE_NOT_FOUND";
        if (error is UnauthorizedAccessException) return "ACCESS_DENIED";
        if (error is InvalidDataException) return "INVALID_DATA";
        if (error is IOException) return "IO_ERROR";
        if (error is System.ComponentModel.Win32Exception) return "WIN32_ERROR";
        if (error is ArgumentException) return "INVALID_ARGUMENT";
        if (error is InvalidOperationException) return "INVALID_OPERATION";
        return "OTHER_EXCEPTION";
    }
    private static void Check(string name, bool condition) { Checks.Add(new { name, passed = condition }); if (!condition) FailedCheck = name; Console.WriteLine((condition ? "PASS " : "FAIL ") + name); Require(condition, name); }
    private static void Require(bool condition, string message) { if (!condition) throw new InvalidDataException(message); }
    private static string Hash(string path) { using (var stream = File.OpenRead(path)) using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
}
