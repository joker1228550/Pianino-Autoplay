using System;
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

// Compile against the exact published 3.17.2 EXE. This distinct probe starts its
// actual application and original updater in a fresh, owned installation copy.
// It must observe the real 3.17.3 main-window health acknowledgement; creating
// that acknowledgement in the driver is deliberately not possible here.
internal static class VerifyNativeUpgrade3173
{
    private const string App = "Tower Unite Instrument Autoplayer.exe";
    private const string OriginalAppSha = "1b791df1f4b1f1e818dd4d922a51d690e0123fd56e0524856e7ef5e3d6430a17";
    private const string OriginalUpdaterSha = "918d972062bc7e5d7899150656eadfb3af2a35bc4e25487d263f2935aabb14ef";
    private const string ChannelSha = "0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9";
    private const string Version = "3.17.3.0";
    private const string NewerProfileGuardTitle = "Сохранение сеанса";
    private const string NewerProfileGuardText = "Не удалось сохранить последний сеанс: Настройки более новой версии сохранены отдельно.";
    private static readonly List<object> Checks = new List<object>();
    private static readonly Dictionary<int, long> OwnedPids = new Dictionary<int, long>();
    private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);
    private static string DiagnosticStage = "INITIALIZE", FailedCheck = null;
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
            { "schema", "pianino-native-update-handoff3173-v1" }, { "passed", false }, { "status", "FAIL" },
            { "target_version", Version }, { "baseline_version", "3.17.2.0" },
            { "native_windows", Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null },
            { "checks", Checks }, { "original_app_entrypoint_launched", false },
            { "original_updater_helper_launched", false }, { "new_app_health_acknowledged", false },
            { "original_feed_transport_executed", false }, { "original_package_transport_executed", false },
            { "native_rollback_process", "NOT_RUN" },
            { "failure_stage", "INITIALIZE" }, { "failure_reason_code", "NOT_COMPLETED" },
            { "real_user_installation_modified", false }, { "owned_processes_retired", false }
        };
        string target = Path.Combine(output, "private-owned", "App"), profile = Path.Combine(output, "private-owned", "profile");
        string work = Path.Combine(profile, "settings", "updates");
        var env = new Dictionary<string, string> {
            { "PIANINO_PROFILE_ROOT", profile }, { "PIANINO_SETTINGS_PROFILE", Path.Combine(profile, "settings") },
            { "PIANINO_PLAYLIST_PROFILE", Path.Combine(profile, "playlist") }, { "PIANINO_BROWSER_PROFILE", Path.Combine(profile, "browser") },
            { "PIANINO_LOGS_PROFILE", Path.Combine(profile, "logs") }, { "PIANINO_OFFLINE_METADATA", "1" }
        };
        var previous = env.Keys.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var watch = Stopwatch.StartNew();
        Process parent = null, helper = null, updated = null;
        RecognitionFixture recognitionFixture = null;
        PreservationFixture preservationFixture = null;
        try
        {
            DiagnosticStage = "HOST_AND_BASELINE";
            Check("native_windows_host", (bool)result["native_windows"] && Environment.UserInteractive);
            Check("exact_published_baseline_loaded", Path.GetFullPath(typeof(UpdateTrust).Assembly.Location) == Path.Combine(baseline, App)
                && Hash(Path.Combine(baseline, App)) == OriginalAppSha && Hash(Path.Combine(baseline, "Pianino.Updater.exe")) == OriginalUpdaterSha
                && Hash(Path.Combine(baseline, "update-channel.json")) == ChannelSha);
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
            recognitionFixture = CreateRecognitionFixture(output, result);
            preservationFixture = CreatePreservationFixture(target, profile);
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
            Check("author_usage_warning_observed_and_dismissed", noticeClicks > 0);
            result["author_usage_warning_preserved"] = noticeClicks > 0;
            DiagnosticStage = "VERIFY_INSTALLATION";
            Check("independent_helper_completes_successfully", helper.WaitForExit(30000) && helper.ExitCode == 0);
            Check("installed_target_exe_exact", Hash(Path.Combine(target, App)) == expectedAppSha && AssemblyName.GetAssemblyName(Path.Combine(target, App)).Version.ToString() == Version);
            Check("original_channel_retained", Hash(Path.Combine(target, "update-channel.json")) == ChannelSha);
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
            DiagnosticStage = "VERIFY_NEW_WINDOW";
            updated = FindOwnedProcess(Path.Combine(target, App), Path.GetFileNameWithoutExtension(App));
            Check("new_application_remains_running", updated != null && !updated.HasExited);
            updated.Refresh(); IntPtr window = updated.MainWindowHandle; NativeRectangle bounds;
            Check("new_application_window_visible", window != IntPtr.Zero && IsWindowVisible(window) && GetWindowRect(window, out bounds));
            GetWindowRect(window, out bounds); SetForegroundWindow(window); DwmFlush();
            using (var bitmap = new Bitmap(bounds.Right - bounds.Left, bounds.Bottom - bounds.Top))
            { using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(bounds.Left, bounds.Top, 0, 0, bitmap.Size); bitmap.Save(Path.Combine(output, "updated-3173-main-window.png"), ImageFormat.Png); }
            DiagnosticStage = "CLOSE_NEW_APPLICATION";
            Check("new_app_closes_normally", updated.CloseMainWindow() && updated.WaitForExit(30000));
            DiagnosticStage = "VERIFY_SHUTDOWN_PRESERVATION";
            result["user_data_preserved"] = VerifyRecognitionFixture(recognitionFixture, result)
                && sentinels.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value);
            Require((bool)result["user_data_preserved"], "Recognition or other owned user data changed during target shutdown.");
            Check("selected_values_preserved_after_shutdown", VerifyPreservationFixture(preservationFixture, result));
            RunNativeRollback(target, output, work, recognitionFixture, preservationFixture, sentinels, originalPlaylist, result);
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
                CollectOwnedProcesses(target, Path.Combine(work, "helpers"));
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
            result["boundary"] = "Exact published3172 runtime24 with the original128-file playlist fixture: signed HTTPS feed/package transport, actual3172 app -> its published updater -> exact3173 app and genuine main-window health acknowledgment in an owned installation. Valid synthetic3172 Ready/Interrupted queue, MIDI and metadata are checked for preservation without a model-inference claim. The staged public feed uses the unchanged author key; permanent publication is separate. Actual3173 helper rollback restores3172 and opens its real main window; selected settings, execution profile, synthetic key, model cache and recognition fixtures are preserved after both directions. No service fault-injection proof is claimed here.";
            File.WriteAllText(Path.Combine(output, "native-upgrade3173.json"), new JavaScriptSerializer { MaxJsonLength = 4194304 }.Serialize(result) + "\n", Utf8);
        }
        return (bool)result["passed"] ? 0 : 1;
    }

    private sealed class PreservationFixture
    {
        internal readonly Dictionary<string, string> Files = new Dictionary<string, string>();
        internal string ProfileFile, ProjectFile;
    }

    private static PreservationFixture CreatePreservationFixture(string target, string profileRoot)
    {
        var settings = new Tower_Unite_Instrument_Autoplayer.Properties.Settings();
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
        var result = new PreservationFixture();
        var execution = new KeyboardExecutionProfile {
            Id = "owned-upgrade-profile3173", Name = "Owned preserved keyboard profile",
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
        bool settingsPreserved = settings.KeyboardMode == "PreserveTempo" && !settings.TempoChangesExplicitlyAllowed
            && !settings.AutoTuneKeyboard && settings.SpeedMultiplier == 1
            && settings.SingleKeyHoldMs == 27 && settings.ChordInternalDelayMs == 9
            && settings.MaxNotesPerBurst == 7 && settings.BurstGapMs == 17;
        bool keyPreserved = settings.GetSongBpmApiKey == "owned-fixture-invalid-api-key";
        bool filesPreserved = fixture.Files.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value);
        var collection = new KeyboardProfileStore(fixture.ProfileFile).Load();
        var profile = collection.Profiles.Single();
        bool profilePreserved = collection.SelectedId == "owned-upgrade-profile3173" && profile.Id == collection.SelectedId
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
    }

    private static int RunRollbackParent(string[] args)
    {
        string target = Path.GetFullPath(args[1]), receipt = Path.GetFullPath(args[2]);
        Require(Path.GetFileName(target) == "App" && File.Exists(Path.Combine(target, App))
            && !File.Exists(receipt) && Directory.Exists(Path.GetDirectoryName(receipt)), "Invalid owned rollback fixture.");
        using (Process helper = UpdateLauncher.Start(target, null, true))
        {
            Require(helper != null && helper.Handle != IntPtr.Zero, "Rollback helper did not start.");
            var identity = new RollbackReceipt { ProcessId = helper.Id,
                StartTicks = helper.StartTime.ToUniversalTime().Ticks, Executable = helper.StartInfo.FileName };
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
        Dictionary<string, object> result)
    {
        DiagnosticStage = "ROLLBACK_START";
        // The exact target has saved this owned profile as 3.17.3. Its published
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
                    && Hash(helperPath) == newHelperHash);
                var job = UpdatePackageService.ReadJsonFile<UpdateJob>(Path.Combine(Path.GetDirectoryName(helperPath), "job.json"));
                Check("native_rollback_job_binds_owned_parent_and_target", job.Mode == "rollback"
                    && job.TargetDirectory == target && job.ParentProcessId == launcher.Id
                    && job.ParentStartTimeUtcTicks == launcher.StartTime.ToUniversalTime().Ticks);
                File.WriteAllText(receiptPath + ".observed", "owned helper handle observed", Utf8);
                DiagnosticStage = "ROLLBACK_WAIT_HELPER";
                Check("native_rollback_parent_exits_normally", launcher.WaitForExit(15000) && launcher.ExitCode == 0);
                Check("native_rollback_helper_exits_successfully", helper.WaitForExit(60000) && helper.ExitCode == 0);
                string rollbackLog = Path.Combine(Path.GetDirectoryName(helperPath), "update-result.log");
                Check("native_rollback_log_confirms_completion", File.ReadAllText(rollbackLog).Contains("rollback completed"));
            }
        }
        DiagnosticStage = "ROLLBACK_VERIFY_BYTES";
        Check("native_rollback_restores_exact_published3172", Hash(Path.Combine(target, App)) == OriginalAppSha
            && Hash(Path.Combine(target, "Pianino.Updater.exe")) == OriginalUpdaterSha
            && AssemblyName.GetAssemblyName(Path.Combine(target, App)).Version.ToString() == "3.17.2.0"
            && Hash(Path.Combine(target, "update-channel.json")) == ChannelSha && !UpdatePackageService.CanRollback(target));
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
                var kind = new StringBuilder(128);
                GetClassName(restored.MainWindowHandle, kind, kind.Capacity);
                mainVisible = restored.MainWindowHandle != IntPtr.Zero && IsWindowVisible(restored.MainWindowHandle)
                    && kind.ToString().StartsWith("WindowsForms10.Window", StringComparison.Ordinal);
                IntPtr mainWindow = restored.MainWindowHandle;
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
    }

    // These are owned synthetic user-data fixtures, created and persisted by the
    // exact published3.17.2 queue/result-store APIs. No model inference is claimed.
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
                        { "device", "NO_INFERENCE" }, { "applicationVersion", "3.17.2.0" } } }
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
                && jobs.All(job => job.Attempt == 1), "Published3.17.2 did not persist the required real states.");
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
            { "scope", "OWNED_SYNTHETIC_3172_QUEUE_PRESERVATION" }, { "created_by_version", "3.17.2.0" },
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
