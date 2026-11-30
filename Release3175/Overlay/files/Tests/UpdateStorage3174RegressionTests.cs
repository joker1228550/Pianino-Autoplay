using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

internal static class UpdateStorage3174RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string[] variables = { "PIANINO_SETTINGS_PROFILE", "PIANINO_PROFILE_ROOT", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", UpdateStartup.HealthTokenVariable, UpdateStartup.HealthDirectoryVariable };
        var previous = variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        string root = Path.Combine(Path.GetTempPath(), "PianinoUpdateStorage3174-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(root);
        try
        {
            foreach (string name in variables) Environment.SetEnvironmentVariable(name, null);
            string app = Path.Combine(root, "App"), external = Path.Combine(root, "ExplicitProfile", "updates"); Directory.CreateDirectory(app);
            string stagingRoot = UpdateLauncher.StagingRoot(app);
            check(stagingRoot == Path.Combine(app, "Cache", "UpdateStaging") && stagingRoot == UpdateLauncher.StagingRoot(app, external),
                "3174 all new updater extraction uses the reserved app-local subtree even with explicit profile isolation");
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.GetDirectoryName(external));
            check(UpdateLauncher.WorkDirectory == external, "3174 independent helper retains explicitly inherited state-profile identity");
            string package = AutomaticUpdateRegressionTests.WritePackage(root);
            var staged = UpdatePackageService.Stage(package, stagingRoot, new Version(0, 0), CancellationToken.None);
            check(Path.GetDirectoryName(staged.Directory) == stagingRoot && Guid.TryParseExact(Path.GetFileName(staged.Directory), "N", out _),
                "3174 each local stage is a separate validated GUID child");
            byte[] original = Encoding.UTF8.GetBytes("owned old executable"), protectedData = Encoding.UTF8.GetBytes("owned selected profile");
            File.WriteAllBytes(Path.Combine(app, UpdatePackageService.EntryPoint), original);
            Directory.CreateDirectory(Path.Combine(app, "UserData")); File.WriteAllBytes(Path.Combine(app, "UserData", "settings.json"), protectedData);
            File.WriteAllText(Path.Combine(app, "portable.mode"), "owned marker");
            var installed = UpdatePackageService.Install(staged.Directory, app);
            check(installed != null && UpdatePackageService.HashFile(Path.Combine(app, UpdatePackageService.EntryPoint))
                == UpdatePackageService.HashFile(typeof(UpdateStartup).Assembly.Location), "3174 a verified reserved local stage installs the exact application bytes");
            check(File.ReadAllBytes(Path.Combine(app, "UserData", "settings.json")).SequenceEqual(protectedData)
                && File.ReadAllText(Path.Combine(app, "portable.mode")) == "owned marker", "3174 local staging cannot replace user data or rollback marker");
            UpdatePackageService.Rollback(app);
            check(File.ReadAllBytes(Path.Combine(app, UpdatePackageService.EntryPoint)).SequenceEqual(original)
                && File.ReadAllBytes(Path.Combine(app, "UserData", "settings.json")).SequenceEqual(protectedData),
                "3174 rollback of a local-stage installation restores binaries and preserves the local profile");
            foreach (string unsafeStage in new[] { app, Path.Combine(app, "payload"), Path.Combine(stagingRoot, "not-a-guid"), Path.Combine(staged.Directory, "nested") })
                check(Rejects(() => UpdatePackageService.Install(unsafeStage, app)), "3174 install rejects overlapping or unowned local stage " + Path.GetFileName(unsafeStage));
            foreach (string protectedPath in new[] { "Cache/UpdateStaging/injected.exe", "UserData/injected.exe", "portable.mode" })
            {
                var manifest = new UpdatePackageManifest { SchemaVersion = 1, Product = UpdatePackageService.Product, EntryPoint = UpdatePackageService.EntryPoint,
                    Version = typeof(UpdateStartup).Assembly.GetName().Version.ToString(), Files = staged.Manifest.Files.Select(file => new UpdateFile { Path = file.Path, Length = file.Length, Sha256 = file.Sha256 }).ToList() };
                manifest.Files.Add(new UpdateFile { Path = protectedPath, Length = 1, Sha256 = new string('a', 64) });
                check(Rejects(() => UpdatePackageService.ValidateManifest(manifest)), "3174 the signed manifest cannot overwrite protected local storage " + protectedPath);
            }
            VerifyLegacyRollback(root, staged.Directory, check);

            File.Copy(typeof(UpdateStartup).Assembly.Location, Path.Combine(app, UpdatePackageService.EntryPoint), true);
            string version = typeof(UpdateStartup).Assembly.GetName().Version.ToString();
            using (var key = new RSACryptoServiceProvider(2048))
            {
                key.PersistKeyInCsp = false;
                string oldProfile = Path.Combine(root, "old-profile"), oldWork = Path.Combine(oldProfile, "updates"), localProfile = Path.Combine(app, "UserData");
                string keyXml = key.ToXmlString(false);
                new AutomaticUpdateSettings { ChannelOrigin = "custom", FeedUrl = "https://updates.example.test/latest.json", PublicKeyXml = keyXml }.Save(oldWork);
                var feed = new UpdateFeed { SchemaVersion = 1, Product = UpdatePackageService.Product, Version = version,
                    PackageUrl = "https://updates.example.test/package.zip", Length = 1, Sha256 = new string('a', 64) };
                var signed = Sign(feed, key);
                var job = new UpdateJob { SchemaVersion = 1, Mode = "install", TargetDirectory = app, StateDirectory = oldWork,
                    ExpectedVersion = version, SignedFeed = signed, TrustedPublicKeyXml = keyXml };
                string jobPath = Path.Combine(oldWork, "helpers", Guid.NewGuid().ToString("N"), "job.json");
                UpdatePackageService.WriteJsonAtomic(jobPath, job);
                string token = Guid.NewGuid().ToString("N");
                PrepareHealth(oldProfile, oldWork, version, token);
                UpdateStartup.CaptureLegacyHealthHandoff(app);
                Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", localProfile);
                UpdateStartup.ConfirmHealthy(app);
                check(UpdateStartup.IsHealthy(new AutomaticUpdateStore(oldWork), token, version),
                    "3174 genuine main-window confirmation acknowledges the captured signed original helper attempt");
                check(new AutomaticUpdateStore(Path.Combine(localProfile, "updates")).Read().HealthConfirmed
                    && UpdateStartup.IsHealthy(new AutomaticUpdateStore(Path.Combine(localProfile, "updates")), token, version),
                    "3174 health acknowledgement is retained in local state for all subsequent writes");
                check(Environment.GetEnvironmentVariable(UpdateStartup.HealthTokenVariable) == null
                    && Environment.GetEnvironmentVariable(UpdateStartup.HealthDirectoryVariable) == null, "3174 successful one-time bridge retires inherited health credentials");

                foreach (string defect in new[] { "signature", "target", "state-directory", "version", "nonce", "state-race" })
                {
                    var altered = new JavaScriptSerializer().Deserialize<UpdateJob>(new JavaScriptSerializer().Serialize(job));
                    if (defect == "signature") altered.SignedFeed.Signature = Convert.ToBase64String(new byte[256]);
                    if (defect == "target") altered.TargetDirectory = root;
                    if (defect == "state-directory") altered.StateDirectory = Path.Combine(root, "unrelated");
                    if (defect == "version") altered.ExpectedVersion = "1.0.0.0";
                    UpdatePackageService.WriteJsonAtomic(jobPath, altered);
                    token = Guid.NewGuid().ToString("N"); PrepareHealth(oldProfile, oldWork, version, token);
                    if (defect == "nonce") Environment.SetEnvironmentVariable(UpdateStartup.HealthTokenVariable, Guid.NewGuid().ToString("N"));
                    UpdateStartup.CaptureLegacyHealthHandoff(app);
                    if (defect == "state-race") new AutomaticUpdateStore(oldWork).Write(new AutomaticUpdateState { HealthToken = Guid.NewGuid().ToString("N"), HealthVersion = version });
                    Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", localProfile);
                    UpdateStartup.ConfirmHealthy(app);
                    check(!UpdateStartup.IsHealthy(new AutomaticUpdateStore(oldWork), token, version),
                        "3174 old-state bridge rejects a mismatched " + defect + " without acknowledging foreign or stale state");
                }
            }
        }
        finally
        {
            foreach (var value in previous) Environment.SetEnvironmentVariable(value.Key, value.Value);
            typeof(UpdateStartup).GetField("legacyHandoff", System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic).SetValue(null, null);
            try { Directory.Delete(root, true); } catch { }
        }
    }
    private static void VerifyLegacyRollback(string root, string stage, Action<bool, string> check)
    {
        string selected = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", null);
        try
        {
            string app = Path.Combine(root, "LegacyApp"), fakeLocal = Path.Combine(root, "owned-empty-local"); Directory.CreateDirectory(app);
            byte[] original = Encoding.UTF8.GetBytes("original 3173 owned fixture"), userData = Encoding.UTF8.GetBytes("preserve local user bytes");
            File.WriteAllBytes(Path.Combine(app, UpdatePackageService.EntryPoint), original);
            Directory.CreateDirectory(Path.Combine(app, "UserData")); File.WriteAllBytes(Path.Combine(app, "UserData", "settings.json"), userData);
            File.WriteAllText(Path.Combine(app, "portable.mode"), "owned rollback-compatible marker");
            var installed = UpdatePackageService.Install(stage, app);
            check(Path.GetDirectoryName(installed.BackupDirectory) == UpdatePackageService.LocalStateRoot3174(app),
                "3174 new install journals and original binary backups are entirely inside UserData");
            string legacyRoot = UpdatePackageService.LegacyStateRoot3174(app); Directory.CreateDirectory(legacyRoot);
            string legacyBackup = Path.Combine(legacyRoot, Path.GetFileName(installed.BackupDirectory));
            Directory.Move(installed.BackupDirectory, legacyBackup);
            string pointer = Path.Combine(app, ".pianino-last-update.json");
            UpdatePackageService.WriteJsonAtomic(pointer, new Dictionary<string, string> { { "JournalPath", Path.Combine(legacyBackup, "journal.json") } });
            byte[] pointerBefore = File.ReadAllBytes(pointer); var sourceBefore = HashTree(legacyRoot);
            check(!UpdatePackageService.CanRollback(app), "3174 rollback never reads an unmigrated external backup as a writable fallback");
            var paths = WorkspaceStorage.Resolve(app, fakeLocal); paths.LegacyDownloads = Path.Combine(root, "owned-empty-downloads");
            WorkspaceMigration3174.Prepare(paths, fakeLocal, CancellationToken.None);
            check(UpdatePackageService.CanRollback(app) && pointerBefore.SequenceEqual(File.ReadAllBytes(pointer)) && SameTree(legacyRoot, sourceBefore),
                "3174 verified legacy rollback migration preserves the exact original helper pointer and source bytes");
            object[] arguments = { app, null };
            typeof(UpdatePackageService).GetMethod("ReadLastJournal", System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic).Invoke(null, arguments);
            check(((string)arguments[1]).StartsWith(UpdatePackageService.LocalStateRoot3174(app) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase),
                "3174 legacy pointer resolves only to the verified local journal");

            string appFile = Path.Combine(app, UpdatePackageService.EntryPoint), localJournal = (string)arguments[1];
            byte[] installedBytes = File.ReadAllBytes(appFile);
            File.SetAttributes(pointer, FileAttributes.ReadOnly); bool pointerBlocked = false;
            try { UpdatePackageService.Rollback(app); } catch (IOException) { pointerBlocked = true; }
            finally { File.SetAttributes(pointer, FileAttributes.Normal); }
            check(pointerBlocked && File.ReadAllBytes(appFile).SequenceEqual(installedBytes)
                && pointerBefore.SequenceEqual(File.ReadAllBytes(pointer)) && SameTree(legacyRoot, sourceBefore)
                && UpdatePackageService.ReadJsonFile<UpdateJournal>(localJournal).State == "complete",
                "3174 legacy rollback preflights its pointer publication before changing any installed binary");
            File.WriteAllText(appFile, "later unowned modification");
            bool refused = false;
            try { UpdatePackageService.Rollback(app); } catch (IOException) { refused = true; }
            check(refused && File.ReadAllText(appFile) == "later unowned modification"
                && pointerBefore.SequenceEqual(File.ReadAllBytes(pointer)) && SameTree(legacyRoot, sourceBefore)
                && UpdatePackageService.ReadJsonFile<UpdateJournal>(localJournal).State == "complete",
                "3174 rejected legacy rollback leaves both original fallback and local journal active without claiming completion");
            File.WriteAllBytes(appFile, installedBytes); UpdatePackageService.Rollback(app);
            var completedPointer = UpdatePackageService.ReadJsonFile<Dictionary<string, string>>(pointer);
            check(completedPointer["JournalPath"] == localJournal && !UpdatePackageService.CanRollback(app)
                && UpdatePackageService.ReadJsonFile<UpdateJournal>(localJournal).State == "rolled-back"
                && File.ReadAllBytes(appFile).SequenceEqual(original) && SameTree(legacyRoot, sourceBefore),
                "3174 successful legacy rollback retires its old complete pointer only after restoring bytes and leaves external backup unchanged");
            var repeated = UpdatePackageService.Install(stage, app);
            string laterBackup = Path.Combine(legacyRoot, Path.GetFileName(repeated.BackupDirectory));
            Directory.Move(repeated.BackupDirectory, laterBackup);
            UpdatePackageService.WriteJsonAtomic(pointer, new Dictionary<string, string> { { "JournalPath", Path.Combine(laterBackup, "journal.json") } });
            pointerBefore = File.ReadAllBytes(pointer); sourceBefore = HashTree(legacyRoot);
            WorkspaceMigration3174.Prepare(paths, fakeLocal, CancellationToken.None);
            check(UpdatePackageService.CanRollback(app) && pointerBefore.SequenceEqual(File.ReadAllBytes(pointer)) && SameTree(legacyRoot, sourceBefore),
                "3174 completed profile migration also mirrors a later original-helper attempt without altering its fallback");

            string hiddenSource = Path.Combine(root, "legacy-backup-unavailable"); Directory.Move(legacyRoot, hiddenSource);
            check(UpdatePackageService.CanRollback(app), "3174 rollback discovery stays valid when original external backups are unavailable");
            string moved = Path.Combine(root, "MovedLegacyApp"); Directory.Move(app, moved);
            paths = WorkspaceStorage.Resolve(moved, fakeLocal); paths.LegacyDownloads = Path.Combine(root, "owned-empty-downloads");
            WorkspaceMigration3174.Prepare(paths, fakeLocal, CancellationToken.None);
            var relocatedPointer = UpdatePackageService.ReadJsonFile<Dictionary<string, string>>(Path.Combine(moved, ".pianino-last-update.json"));
            check(UpdatePackageService.CanRollback(moved) && relocatedPointer["JournalPath"].StartsWith(UpdatePackageService.LocalStateRoot3174(moved) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase),
                "3174 moving the complete app rebinds the local rollback journal and pointer to its new directory");
            UpdatePackageService.Rollback(moved);
            check(File.ReadAllBytes(Path.Combine(moved, UpdatePackageService.EntryPoint)).SequenceEqual(original)
                && File.ReadAllBytes(Path.Combine(moved, "UserData", "settings.json")).SequenceEqual(userData)
                && File.Exists(Path.Combine(moved, "portable.mode")) && SameTree(hiddenSource, sourceBefore),
                "3174 real rollback after relocation uses only local verified bytes and preserves user data, marker and original fallback");
        }
        finally { Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", selected); }
    }
    private static Dictionary<string, string> HashTree(string root)
    { return Directory.GetFiles(root, "*", SearchOption.AllDirectories).ToDictionary(file => file.Substring(root.Length + 1), UpdatePackageService.HashFile, StringComparer.OrdinalIgnoreCase); }
    private static bool SameTree(string root, Dictionary<string, string> expected)
    { var actual = HashTree(root); return actual.Count == expected.Count && expected.All(item => actual.ContainsKey(item.Key) && actual[item.Key] == item.Value); }
    private static void PrepareHealth(string profile, string work, string version, string token)
    {
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", profile);
        Environment.SetEnvironmentVariable(UpdateStartup.HealthTokenVariable, token);
        Environment.SetEnvironmentVariable(UpdateStartup.HealthDirectoryVariable, work);
        new AutomaticUpdateStore(work).Write(new AutomaticUpdateState { HealthToken = token, HealthVersion = version, HealthConfirmed = false });
    }
    private static SignedUpdateFeed Sign(UpdateFeed feed, RSACryptoServiceProvider key)
    {
        byte[] payload = Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(feed));
        return new SignedUpdateFeed { SchemaVersion = 1, Algorithm = UpdateTrust.Algorithm, Payload = Convert.ToBase64String(payload),
            Signature = Convert.ToBase64String(key.SignData(payload, CryptoConfig.MapNameToOID("SHA256"))) };
    }
    private static bool Rejects(Action action) { try { action(); return false; } catch (InvalidDataException) { return true; } }
}
