using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

internal static class PreviousVersionCleanup3163RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        using (var f = new Fixture(3))
        {
            byte[] pointer = File.ReadAllBytes(Path.Combine(f.Target, ".pianino-last-update.json"));
            var result = f.Clean();
            check(result.HealthVerified && result.RemovedVersions == 2 && result.FreedBytes > 0 && result.SkippedVersions == 0,
                "confirmed healthy upgrade removes two obsolete, independently hashed installations");
            check(!Directory.Exists(f.Backups[0].BackupDirectory) && !Directory.Exists(f.Backups[1].BackupDirectory) && Directory.Exists(f.Active.BackupDirectory),
                "exactly the active rollback copy remains");
            check(pointer.SequenceEqual(File.ReadAllBytes(Path.Combine(f.Target, ".pianino-last-update.json"))) && f.UserDataIntact(),
                "cleanup leaves active pointer, music, settings and unlisted installation files unchanged");
            check(f.Clean().RemovedVersions == 0 && UpdatePackageService.CanRollback(f.Target), "cleanup is idempotent and rollback remains available");
            UpdatePackageService.Rollback(f.Target);
            check(File.ReadAllText(Path.Combine(f.Target, UpdatePackageService.EntryPoint)) == "app-2" && f.UserDataIntact(),
                "a real rollback after cleanup restores the preceding application and preserves user data");
        }

        foreach (string scenario in new[] { "unconfirmed", "wrong-version", "missing-receipt", "wrong-receipt-token", "wrong-receipt-version" })
            using (var f = new Fixture(2))
            {
                var state = f.Store.Read();
                if (scenario == "unconfirmed") state.HealthConfirmed = false;
                if (scenario == "wrong-version") state.HealthVersion = "1.0.0.0";
                f.Store.Write(state);
                string receipt = Path.Combine(f.Store.WorkDirectory, "health-" + state.HealthToken + ".json");
                if (scenario == "missing-receipt") File.Delete(receipt);
                if (scenario == "wrong-receipt-token") UpdatePackageService.WriteJsonAtomic(receipt, new UpdateHealthConfirmation { Token = Guid.NewGuid().ToString("N"), Version = f.Version.ToString() });
                if (scenario == "wrong-receipt-version") UpdatePackageService.WriteJsonAtomic(receipt, new UpdateHealthConfirmation { Token = state.HealthToken, Version = "1.0.0.0" });
                var result = f.Clean();
                check(!result.HealthVerified && result.RemovedVersions == 0 && f.AllBackupsExist(), "no cleanup without exact successful-start proof: " + scenario);
            }

        using (var f = new Fixture(2))
        {
            using (var held = new FileStream(Path.Combine(f.StateRoot, "update.lock"), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
                check(f.Clean().Deferred && f.AllBackupsExist(), "cleanup defers while install or rollback owns the transaction lock");
            check(f.Clean().RemovedVersions == 1, "deferred maintenance succeeds after the transaction lock is released");
        }
        using (var f = new Fixture(2))
        using (var cancelled = new CancellationTokenSource())
        {
            cancelled.Cancel(); bool observed = false;
            try { UpdatePackageService.CleanupPreviousVersions(f.Target, f.Version, f.Store, cancelled.Token); }
            catch (OperationCanceledException) { observed = true; }
            check(observed && f.AllBackupsExist(), "cancellation before cleanup changes no installation backup");
        }

        foreach (string scenario in new[] { "preparing", "installing", "rollback-pending", "unknown-state", "schema", "product", "target", "future-version", "newer-time", "null-file", "traversal", "missing-file", "modified-file", "extra-file", "extra-directory", "bad-json" })
            using (var f = new Fixture(2))
            {
                string journalPath = f.Backups[0].JournalPath;
                var journal = UpdatePackageService.ReadJsonFile<UpdateJournal>(journalPath);
                if (new[] { "preparing", "installing", "rollback-pending", "unknown-state" }.Contains(scenario)) journal.State = scenario;
                if (scenario == "schema") journal.SchemaVersion = 99;
                if (scenario == "product") journal.Product = "AnotherProduct";
                if (scenario == "target") journal.TargetDirectory = Path.Combine(f.Work, "another-installation");
                if (scenario == "future-version") journal.Version = "99.0.0.0";
                if (scenario == "newer-time") journal.CreatedUtc = DateTime.UtcNow.ToString("O");
                if (scenario == "null-file") journal.Files.Add(null);
                if (scenario == "traversal") journal.Files[0].Path = "../personal.dll";
                UpdatePackageService.WriteJsonAtomic(journalPath, journal);
                string backupFile = Path.Combine(f.Backups[0].BackupDirectory, "files", UpdatePackageService.EntryPoint);
                if (scenario == "missing-file") File.Delete(backupFile);
                if (scenario == "modified-file") File.WriteAllText(backupFile, "personal replacement");
                if (scenario == "extra-file") File.WriteAllText(Path.Combine(f.Backups[0].BackupDirectory, "my-notes.txt"), "private music");
                if (scenario == "extra-directory") Directory.CreateDirectory(Path.Combine(f.Backups[0].BackupDirectory, "my-files"));
                if (scenario == "bad-json") File.WriteAllText(journalPath, "{ broken");
                var result = f.Clean();
                check(result.RemovedVersions == 0 && result.SkippedVersions == 1 && f.AllBackupsExist() && f.UserDataIntact(),
                    "unknown, changed or recovery data is preserved: " + scenario);
            }
        foreach (string scenario in new[] { "active-modified", "active-installing", "active-null-file", "active-backup-modified", "active-backup-missing", "outside-pointer", "unowned-directory" })
            using (var f = new Fixture(2))
            {
                var journal = UpdatePackageService.ReadJsonFile<UpdateJournal>(f.Active.JournalPath);
                if (scenario == "active-modified") File.WriteAllText(Path.Combine(f.Target, UpdatePackageService.EntryPoint), "manual modification");
                if (scenario == "active-installing") journal.State = "installing";
                if (scenario == "active-null-file") journal.Files.Add(null);
                if (scenario == "active-backup-modified") File.WriteAllText(Path.Combine(f.Active.BackupDirectory, "files", UpdatePackageService.EntryPoint), "damaged rollback");
                if (scenario == "active-backup-missing") File.Delete(Path.Combine(f.Active.BackupDirectory, "files", UpdatePackageService.EntryPoint));
                UpdatePackageService.WriteJsonAtomic(f.Active.JournalPath, journal);
                if (scenario == "outside-pointer") UpdatePackageService.WriteJsonAtomic(Path.Combine(f.Target, ".pianino-last-update.json"), new { JournalPath = Path.Combine(f.Work, "outside", "journal.json") });
                if (scenario == "unowned-directory")
                {
                    string unowned = Path.Combine(f.StateRoot, "my-manual-backup"); Directory.CreateDirectory(unowned);
                    File.Copy(f.Active.JournalPath, Path.Combine(unowned, "journal.json"));
                    UpdatePackageService.WriteJsonAtomic(Path.Combine(f.Target, ".pianino-last-update.json"), new { JournalPath = Path.Combine(unowned, "journal.json") });
                }
                check(f.Clean().RemovedVersions == 0 && f.AllBackupsExist(), "invalid active installation or ownership proof protects all backups: " + scenario);
            }

        using (var f = new Fixture(2))
        {
            using (var held = new FileStream(Path.Combine(f.Backups[0].BackupDirectory, "files", UpdatePackageService.EntryPoint), FileMode.Open, FileAccess.Read, FileShare.None))
                check(f.Clean().RemovedVersions == 0 && f.AllBackupsExist(), "a locked backup file is preserved without affecting current application or rollback");
            check(f.Clean().RemovedVersions == 1, "cleanup succeeds after a historical backup file is unlocked");
        }

        using (var f = new Fixture(2))
        {
            int calls = 0;
            var partial = UpdatePackageService.CleanupPreviousVersionsCore(f.Target, f.Version, f.Store, CancellationToken.None,
                path => { if (++calls == 2) throw new IOException("simulated storage interruption after one real deletion"); });
            check(partial.RemovedVersions == 0 && partial.FreedBytes > 0 && UpdatePackageService.ReadJsonFile<UpdateJournal>(f.Backups[0].JournalPath).State == "cleanup-pending",
                "interrupted deletion retains a resumable journal and never touches active rollback");
            check(f.Clean().RemovedVersions == 1 && Directory.Exists(f.Active.BackupDirectory) && f.UserDataIntact(),
                "next cleanup safely resumes a partially deleted old version");
        }
        using (var f = new Fixture(2))
        using (var cancellation = new CancellationTokenSource())
        {
            int calls = 0; bool observed = false;
            try { UpdatePackageService.CleanupPreviousVersionsCore(f.Target, f.Version, f.Store, cancellation.Token, p => { if (++calls == 2) cancellation.Cancel(); }); }
            catch (OperationCanceledException) { observed = true; }
            check(observed && Directory.Exists(f.Active.BackupDirectory) && f.Clean().RemovedVersions == 1,
                "cancellation during deletion releases the lock and permits safe later completion");
        }
        using (var f = new Fixture(2))
        {
            string extra = Path.Combine(f.Backups[0].BackupDirectory, "late-user-file.txt"); bool injected = false;
            var result = UpdatePackageService.CleanupPreviousVersionsCore(f.Target, f.Version, f.Store, CancellationToken.None,
                p => { if (!injected) { injected = true; File.WriteAllText(extra, "keep this"); } });
            check(result.RemovedVersions == 0 && File.ReadAllText(extra) == "keep this" && File.Exists(f.Backups[0].JournalPath),
                "a user file appearing after preflight survives nonrecursive deletion");
            check(f.Clean().RemovedVersions == 0 && File.ReadAllText(extra) == "keep this", "resuming cleanup still preserves a newly added user file");
        }
        using (var f = new Fixture(2))
        {
            var journal = UpdatePackageService.ReadJsonFile<UpdateJournal>(f.Backups[0].JournalPath); journal.State = "rolled-back";
            UpdatePackageService.WriteJsonAtomic(f.Backups[0].JournalPath, journal);
            string unknown = Path.Combine(f.StateRoot, "old-version-manual"); Directory.CreateDirectory(unknown); File.WriteAllText(Path.Combine(unknown, "mine.txt"), "mine");
            check(f.Clean().RemovedVersions == 1 && File.ReadAllText(Path.Combine(unknown, "mine.txt")) == "mine",
                "completed obsolete rollback can be reclaimed while manually named version folders remain untouched");
        }
        if (Environment.OSVersion.Platform != PlatformID.Win32NT)
            using (var f = new Fixture(2))
            {
                string external = Path.Combine(f.Work, "outside.txt"); File.WriteAllText(external, "outside personal data");
                string link = Path.Combine(f.Backups[0].BackupDirectory, "files", "linked.dll");
                if (symlink(external, link) != 0) throw new IOException("Could not create the filesystem-link fixture.");
                check(f.Clean().RemovedVersions == 0 && File.ReadAllText(external) == "outside personal data" && f.AllBackupsExist(),
                    "filesystem link inside an old backup is rejected without following or deleting its target");
                File.Delete(link);
            }
        else
            using (var f = new Fixture(2))
            {
                string link = Path.Combine(f.Backups[0].BackupDirectory, "files", "lib");
                string external = Path.Combine(f.Work, "outside-backup-library");
                string protectedFile = Path.Combine(external, "deep", "support.dll");
                Directory.Move(link, external);
                byte[] protectedBytes = File.ReadAllBytes(protectedFile);
                try
                {
                    CreateOwnedJunction(f.Work, link, external);
                    if ((File.GetAttributes(link) & FileAttributes.ReparsePoint) == 0
                        || !File.ReadAllBytes(Path.Combine(link, "deep", "support.dll")).SequenceEqual(protectedBytes))
                        throw new IOException("The Windows junction fixture did not preserve the known backup bytes.");
                    var result = f.Clean();
                    check(result.RemovedVersions == 0 && result.SkippedVersions == 1
                        && Directory.Exists(link) && (File.GetAttributes(link) & FileAttributes.ReparsePoint) != 0
                        && File.Exists(protectedFile) && File.ReadAllBytes(protectedFile).SequenceEqual(protectedBytes)
                        && f.AllBackupsExist() && f.UserDataIntact(),
                        "NTFS junction in a known backup directory is rejected without following or deleting its target");
                }
                finally
                {
                    if (Directory.Exists(link))
                    {
                        if ((File.GetAttributes(link) & FileAttributes.ReparsePoint) == 0)
                            throw new IOException("Refusing to remove a junction fixture that became a regular directory.");
                        Directory.Delete(link, false);
                    }
                    if (Directory.Exists(external)) Directory.Move(external, link);
                }
            }
        using (var f = new Fixture(2))
        {
            using (var coordinator = new AutomaticUpdateCoordinator(f.Target, f.Store.WorkDirectory, f.Version))
            {
                coordinator.Settings.Mode = AutomaticUpdateMode.Off;
                coordinator.CleanupOldFiles();
            }
            var state = f.Store.Read();
            check(state.LastVersionCleanupCount == 1 && state.LastVersionCleanupBytes > 0 && !string.IsNullOrEmpty(state.LastVersionCleanupUtc) && f.UserDataIntact(),
                "coordinator integrates automatic version retention and records reclaimed space independently of update-check mode");
        }
        using (var f = new Fixture(2))
        using (var cancellation = new CancellationTokenSource())
        using (var coordinator = new AutomaticUpdateCoordinator(f.Target, f.Store.WorkDirectory, f.Version))
        {
            coordinator.Settings.Mode = AutomaticUpdateMode.Off;
            int idleChecks = 0;
            var background = Task.Run(() => coordinator.RunBackgroundAsync(() => Interlocked.Increment(ref idleChecks) > 1, cancellation.Token));
            var elapsed = Stopwatch.StartNew();
            try
            {
                while (Directory.Exists(f.Backups[0].BackupDirectory) && elapsed.Elapsed < TimeSpan.FromSeconds(38)) Thread.Sleep(50);
                check(!Directory.Exists(f.Backups[0].BackupDirectory) && idleChecks >= 2 && Directory.Exists(f.Active.BackupDirectory),
                    "background maintenance retries after busy startup and cleans on idle without waiting six hours or checking the network");
            }
            finally { cancellation.Cancel(); if (!background.Wait(TimeSpan.FromSeconds(5))) throw new TimeoutException("Cleanup worker did not stop."); }
        }
        using (var entered = new ManualResetEventSlim(false))
        {
            int workerThread = 0, idleThread = 0; bool cancelled = false;
            var maintenance = Task.Run(() => AutomaticUpdateCoordinator.RunIdleMaintenanceAsync(token => {
                workerThread = Thread.CurrentThread.ManagedThreadId; entered.Set();
                try { token.WaitHandle.WaitOne(5000); token.ThrowIfCancellationRequested(); return true; }
                catch (OperationCanceledException) { cancelled = true; throw; }
            }, () => { idleThread = Thread.CurrentThread.ManagedThreadId; return false; }, CancellationToken.None));
            check(entered.Wait(5000) && maintenance.Wait(5000) && !maintenance.Result && cancelled && idleThread != workerThread,
                "new activity cancels in-progress idle maintenance and keeps UI availability checks off the file worker");
        }
    }

    [DllImport("libc", SetLastError = true)] private static extern int symlink(string target, string linkpath);

    private static void CreateOwnedJunction(string fixtureRoot, string link, string target)
    {
        string prefix = Path.GetFullPath(fixtureRoot).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        foreach (string path in new[] { link, target })
            if (!Path.GetFullPath(path).StartsWith(prefix, StringComparison.OrdinalIgnoreCase)
                || path.IndexOfAny(new[] { '"', '%', '!', '\r', '\n', '\0' }) >= 0)
                throw new IOException("Junction fixture paths must remain within the fresh owned test directory.");
        var start = new ProcessStartInfo
        {
            FileName = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "cmd.exe"),
            Arguments = "/d /c mklink /J \"" + link + "\" \"" + target + "\"",
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true
        };
        using (var process = Process.Start(start))
        {
            if (process == null) throw new IOException("The Windows junction fixture process did not start.");
            Task<string> output = process.StandardOutput.ReadToEndAsync();
            Task<string> error = process.StandardError.ReadToEndAsync();
            if (!process.WaitForExit(5000))
            {
                try { process.Kill(); } catch (InvalidOperationException) { }
                if (!process.WaitForExit(5000)) throw new TimeoutException("The junction fixture process did not retire after termination.");
                throw new TimeoutException("The junction fixture exceeded its five-second deadline.");
            }
            if (!Task.WaitAll(new Task[] { output, error }, 5000))
                throw new TimeoutException("The junction fixture output did not close after process exit.");
            if (process.ExitCode != 0)
                throw new IOException("The Windows junction fixture failed with exit " + process.ExitCode + ": " + output.Result + error.Result);
        }
    }

    private sealed class Fixture : IDisposable
    {
        internal readonly string Work, Target, StateRoot;
        internal readonly AutomaticUpdateStore Store;
        internal readonly Version Version;
        internal readonly List<UpdateInstallResult> Backups = new List<UpdateInstallResult>();
        internal UpdateInstallResult Active { get { return Backups.Last(); } }
        internal Fixture(int upgrades)
        {
            Work = Path.Combine(Path.GetTempPath(), "pianino-retention3163-" + Guid.NewGuid().ToString("N"));
            Target = Path.Combine(Work, "App"); StateRoot = UpdatePackageService.LocalStateRoot3174(Target);
            Directory.CreateDirectory(Target); Store = new AutomaticUpdateStore(Path.Combine(Work, "auto"));
            foreach (string folder in new[] { "playlist", "profiles", "logs" })
            { Directory.CreateDirectory(Path.Combine(Target, folder)); File.WriteAllText(Path.Combine(Target, folder, "mine.txt"), "keep-" + folder); }
            File.WriteAllText(Path.Combine(Target, "unlisted.dll"), "keep manual file");
            File.WriteAllText(Path.Combine(Target, UpdatePackageService.EntryPoint), "app-0");
            File.WriteAllText(Path.Combine(Target, UpdatePackageService.EntryPoint + ".config"), "config-0");
            File.WriteAllText(Path.Combine(Target, "Pianino.Updater.exe"), "helper-0");
            Directory.CreateDirectory(Path.Combine(Target, "lib", "deep"));
            File.WriteAllText(Path.Combine(Target, "lib", "deep", "support.dll"), "support-0");
            File.WriteAllText(Path.Combine(Target, "empty.dll"), "");
            for (int index = 1; index <= upgrades; index++)
            {
                string stage = Path.Combine(Work, "stage-" + index); Directory.CreateDirectory(Path.Combine(stage, "files", "lib", "deep"));
                var payload = new Dictionary<string, string> { [UpdatePackageService.EntryPoint] = "app-" + index,
                    [UpdatePackageService.EntryPoint + ".config"] = "config-" + index, ["Pianino.Updater.exe"] = "helper-" + index,
                    ["lib/deep/support.dll"] = "support-" + index, ["empty.dll"] = "" };
                var manifest = new UpdatePackageManifest { SchemaVersion = 1, Product = UpdatePackageService.Product,
                    EntryPoint = UpdatePackageService.EntryPoint, Version = "3.16." + index + ".0", Files = new List<UpdateFile>() };
                foreach (var item in payload)
                {
                    string path = Path.Combine(stage, "files", item.Key.Replace('/', Path.DirectorySeparatorChar));
                    File.WriteAllText(path, item.Value, new UTF8Encoding(false));
                    manifest.Files.Add(new UpdateFile { Path = item.Key, Length = new FileInfo(path).Length, Sha256 = UpdatePackageService.HashFile(path) });
                }
                UpdatePackageService.WriteJsonAtomic(Path.Combine(stage, "manifest.json"), manifest);
                var installed = UpdatePackageService.Install(stage, Target); Backups.Add(installed);
                var journal = UpdatePackageService.ReadJsonFile<UpdateJournal>(installed.JournalPath);
                journal.CreatedUtc = DateTime.UtcNow.AddMinutes(-10 + index).ToString("O"); UpdatePackageService.WriteJsonAtomic(installed.JournalPath, journal);
            }
            Version = new Version(3, 16, upgrades, 0);
            string healthToken = Guid.NewGuid().ToString("N");
            Store.Write(new AutomaticUpdateState { HealthToken = healthToken, HealthVersion = Version.ToString(), HealthConfirmed = true });
            UpdatePackageService.WriteJsonAtomic(Path.Combine(Store.WorkDirectory, "health-" + healthToken + ".json"),
                new UpdateHealthConfirmation { Token = healthToken, Version = Version.ToString(), ConfirmedUtc = DateTime.UtcNow.ToString("O") });
        }
        internal PreviousVersionCleanupResult Clean() { return UpdatePackageService.CleanupPreviousVersions(Target, Version, Store, CancellationToken.None); }
        internal bool AllBackupsExist() { return Backups.All(b => Directory.Exists(b.BackupDirectory)); }
        internal bool UserDataIntact() { return new[] { "playlist", "profiles", "logs" }.All(p => File.ReadAllText(Path.Combine(Target, p, "mine.txt")) == "keep-" + p) && File.ReadAllText(Path.Combine(Target, "unlisted.dll")) == "keep manual file"; }
        public void Dispose() { try { Directory.Delete(Work, true); } catch { } }
    }
}
