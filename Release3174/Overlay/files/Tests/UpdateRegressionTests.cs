using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

public static class UpdateRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string work = Path.Combine(Path.GetTempPath(), "pianino-update-tests-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(work);
        try
        {
            var fixture = new PackageFixture();
            string package = fixture.Write(work, "valid.zip");
            StagedUpdate staged = UpdatePackageService.Stage(package, Path.Combine(work, "staging"), new Version(1, 0), CancellationToken.None);
            check(staged.Manifest.Files.Count == 4 && staged.PackageSha256 == Hash(File.ReadAllBytes(package)) &&
                File.ReadAllBytes(Path.Combine(staged.Directory, "files", "support.dll")).SequenceEqual(fixture.Files["support.dll"]),
                "update staging verifies every payload file and complete package hash before publishing");
            check(!Directory.Exists(Path.Combine(staged.Directory, "files", "playlist")) && !Directory.Exists(Path.Combine(staged.Directory, "files", "Source")),
                "update staging never imports bundled playlist or source material into the installation");
            check(Rejects(() => UpdatePackageService.Stage(package, Path.Combine(work, "same-version"), fixture.Version, CancellationToken.None)),
                "an equal or older package cannot silently replace an installed version");

            foreach (string invalid in new[] { "../escape.dll", "/absolute.dll", "C:/absolute.dll", "x\\escape.dll", "a/../../outside.dll", "a//b.dll", "CON.dll", "x/NUL", "trailing./bad.dll", "a:stream.dll", "lpt1.dll" })
                check(Rejects(() => UpdatePackageService.ValidateRelativePath(invalid)), "updater rejects nonportable or escaping path " + invalid);
            foreach (string protectedPath in new[] { "playlist/user.dll", "profiles/game.dll", "catalog/cache.dll", "collections/list.dll", "settings/settings.dll", "logs/error.dll", "drafts/song.dll", "UserRuns/test.dll" })
            {
                var altered = fixture.Copy(); altered.Manifest.Files.Add(new UpdateFile { Path = protectedPath, Length = 1, Sha256 = Hash(new byte[] { 1 }) });
                check(Rejects(() => UpdatePackageService.ValidateManifest(altered.Manifest)), "updater protects user-data path " + protectedPath);
            }
            string slip = fixture.Write(work, "slip.zip", extraEntry: "../outside.exe");
            check(Rejects(() => UpdatePackageService.Stage(slip, Path.Combine(work, "bad-staging"), null, CancellationToken.None)) && !File.Exists(Path.Combine(work, "outside.exe")),
                "a zip-slip entry is rejected before anything can escape the staging directory");
            string duplicate = fixture.Write(work, "duplicate.zip", extraEntry: "Release/App/SUPPORT.dll");
            check(Rejects(() => UpdatePackageService.Stage(duplicate, Path.Combine(work, "bad-staging"), null, CancellationToken.None)),
                "case-insensitive duplicate archive entries are rejected for Windows installations");
            string unlisted = fixture.Write(work, "unlisted.zip", extraEntry: "Release/App/unlisted.dll");
            check(Rejects(() => UpdatePackageService.Stage(unlisted, Path.Combine(work, "bad-staging"), null, CancellationToken.None)),
                "an unlisted executable dependency cannot enter a complete update package");
            string symlink = fixture.Write(work, "symlink.zip", extraEntry: "Release/App/link.dll", symlink: true);
            check(Rejects(() => UpdatePackageService.Stage(symlink, Path.Combine(work, "bad-staging"), null, CancellationToken.None)),
                "archive symbolic links are rejected before extraction");
            byte[] oversizedDirectory = File.ReadAllBytes(package);
            Array.Copy(BitConverter.GetBytes((ushort)20001), 0, oversizedDirectory, oversizedDirectory.Length - 22 + 8, 2);
            Array.Copy(BitConverter.GetBytes((ushort)20001), 0, oversizedDirectory, oversizedDirectory.Length - 22 + 10, 2);
            string directoryBomb = Path.Combine(work, "directory-bomb.zip"); File.WriteAllBytes(directoryBomb, oversizedDirectory);
            check(Rejects(() => UpdatePackageService.Stage(directoryBomb, Path.Combine(work, "bad-staging"), null, CancellationToken.None)),
                "ZIP directory count is bounded before ZipArchive allocates entry objects");
            string truncatedZip = Path.Combine(work, "truncated.zip"); File.WriteAllBytes(truncatedZip, File.ReadAllBytes(package).Take(100).ToArray());
            check(Rejects(() => UpdatePackageService.Stage(truncatedZip, Path.Combine(work, "bad-staging"), null, CancellationToken.None)),
                "a package without a complete ZIP directory cannot be staged");
            var badHash = fixture.Copy(); badHash.Manifest.Files.Last().Sha256 = new string('0', 64);
            string corrupt = badHash.Write(work, "corrupt.zip"); string failedStages = Path.Combine(work, "failed-stages");
            check(Rejects(() => UpdatePackageService.Stage(corrupt, failedStages, null, CancellationToken.None)) &&
                (!Directory.Exists(failedStages) || Directory.GetDirectories(failedStages).Length == 0),
                "hash mismatch removes only the failed staging transaction and never publishes it");
            var badProduct = fixture.Copy(); badProduct.Manifest.Product = "AnotherApp";
            check(Rejects(() => UpdatePackageService.ValidateManifest(badProduct.Manifest)), "updater rejects a different product identity");
            var badSchema = fixture.Copy(); badSchema.Manifest.SchemaVersion = 99;
            check(Rejects(() => UpdatePackageService.ValidateManifest(badSchema.Manifest)), "unknown manifest schema is rejected");
            var missingHelper = fixture.Copy(); missingHelper.Manifest.Files.RemoveAll(f => f.Path == "Pianino.Updater.exe");
            check(Rejects(() => UpdatePackageService.ValidateManifest(missingHelper.Manifest)), "a complete update requires the independent updater executable");
            var huge = fixture.Copy(); huge.Manifest.Files[0].Length = UpdatePackageService.MaximumPackageBytes + 1;
            check(Rejects(() => UpdatePackageService.ValidateManifest(huge.Manifest)), "declared expanded file size is bounded before allocation");
            var versionMismatch = fixture.Copy(); versionMismatch.Manifest.Version = "99.0.0.0";
            string wrongVersion = versionMismatch.Write(work, "version.zip");
            check(Rejects(() => UpdatePackageService.Stage(wrongVersion, failedStages, null, CancellationToken.None)),
                "the managed executable identity and version must match the manifest");
            using (var cancelled = new CancellationTokenSource())
            {
                cancelled.Cancel();
                check(Cancelled(() => UpdatePackageService.Stage(package, failedStages, null, cancelled.Token)), "canceled update preparation publishes no new stage");
            }

            byte[] download = Encoding.UTF8.GetBytes("complete release payload");
            string partial = Path.Combine(work, "partial.download");
            check(Rejects(() => UpdatePackageService.CopyBoundedVerified(new MemoryStream(download.Take(4).ToArray()), partial, download.Length, Hash(download), CancellationToken.None)) && !File.Exists(partial),
                "synchronous truncated payload is removed instead of accepted as an update");
            check(Rejects(() => UpdateClient.CopyVerifiedAsync(new MemoryStream(download.Take(4).ToArray()), partial, download.Length, Hash(download), CancellationToken.None).GetAwaiter().GetResult()) && !File.Exists(partial),
                "asynchronous truncated download never leaves an accepted partial file");
            check(Rejects(() => UpdateClient.CopyVerifiedAsync(new MemoryStream(download), partial, download.Length - 1, Hash(download), CancellationToken.None).GetAwaiter().GetResult()) && !File.Exists(partial),
                "a download larger than the trusted descriptor is stopped and removed");
            check(Rejects(() => UpdateClient.CopyVerifiedAsync(new MemoryStream(download), partial, download.Length, new string('0', 64), CancellationToken.None).GetAwaiter().GetResult()) && !File.Exists(partial),
                "a full-length download with incorrect SHA256 cannot be installed");
            using (var cancelled = new CancellationTokenSource())
            {
                cancelled.Cancel();
                check(Cancelled(() => UpdateClient.CopyVerifiedAsync(new MemoryStream(download), partial, download.Length, Hash(download), cancelled.Token).GetAwaiter().GetResult()) && !File.Exists(partial),
                    "canceling a download removes its owned partial file");
            }
            File.WriteAllText(partial, "existing user file");
            check(Rejects(() => UpdateClient.CopyVerifiedAsync(new MemoryStream(download), partial, download.Length, Hash(download), CancellationToken.None).GetAwaiter().GetResult()) && File.ReadAllText(partial) == "existing user file",
                "failed CreateNew does not delete an existing destination file");
            check(Rejects(() => UpdatePackageService.CopyBoundedVerified(new MemoryStream(download), partial, download.Length, Hash(download), CancellationToken.None)) && File.ReadAllText(partial) == "existing user file",
                "synchronous failed CreateNew also preserves an existing destination");
            File.Delete(partial);
            UpdateClient.CopyVerifiedAsync(new MemoryStream(download), partial, download.Length, Hash(download), CancellationToken.None).GetAwaiter().GetResult();
            check(File.ReadAllBytes(partial).SequenceEqual(download), "a complete independently hashed download is published unchanged");

            string target = CreateInstallation(work, "installed");
            var originals = Snapshot(target);
            bool lockRejected;
            using (var locked = new FileStream(Path.Combine(target, "support.dll"), FileMode.Open, FileAccess.ReadWrite, FileShare.None))
                lockRejected = Rejects(() => UpdatePackageService.Install(staged.Directory, target));
            check(lockRejected && EqualSnapshot(target, originals),
                "a genuinely locked application file rejects the update before any binary is changed");
            string readOnly = Path.Combine(target, "support.dll"); File.SetAttributes(readOnly, FileAttributes.ReadOnly);
            try { check(Rejects(() => UpdatePackageService.Install(staged.Directory, target)) && EqualSnapshot(target, originals), "read-only application files reject installation without partial changes"); }
            finally { File.SetAttributes(readOnly, FileAttributes.Normal); }
            check(Rejects(() => UpdatePackageService.Install(staged.Directory, target,
                new UpdateInstallOptions { BeforeReplace = (index, path) => { if (index == 3) throw new IOException("simulated storage failure after real replacements"); } })) && EqualSnapshot(target, originals),
                "a failure after several real replacements restores old binaries and removes newly created binaries");
            check(!UpdatePackageService.CanRollback(target), "an automatically rolled-back failed transaction is not advertised as an installed update");
            UpdateInstallResult installed = UpdatePackageService.Install(staged.Directory, target);
            check(fixture.Files.All(item => File.ReadAllBytes(Path.Combine(target, item.Key)).SequenceEqual(item.Value)) && UpdatePackageService.CanRollback(target),
                "a complete payload is installed with a discoverable rollback journal");
            check(File.ReadAllText(Path.Combine(target, "playlist", "mine.txt")) == "my music" &&
                File.ReadAllText(Path.Combine(target, "profiles", "game.json")) == "my settings" &&
                File.ReadAllText(Path.Combine(target, "unknown.dll")) == "unlisted original" &&
                File.ReadAllText(Path.Combine(target, "logs", "error.txt")) == "my log", "update preserves playlist, profiles, logs and every unlisted existing file");
            check(File.Exists(Path.Combine(installed.BackupDirectory, "files", UpdatePackageService.EntryPoint)) &&
                File.ReadAllText(Path.Combine(installed.BackupDirectory, "files", UpdatePackageService.EntryPoint)) == "old executable",
                "backup retains independently verified original bytes after successful installation");
            File.WriteAllText(Path.Combine(target, "support.dll"), "changed after update");
            byte[] installedMain = File.ReadAllBytes(Path.Combine(target, UpdatePackageService.EntryPoint));
            check(Rejects(() => UpdatePackageService.Rollback(target)) && File.ReadAllBytes(Path.Combine(target, UpdatePackageService.EntryPoint)).SequenceEqual(installedMain),
                "rollback preflights all files and preserves later user modifications without partial rollback");
            File.WriteAllBytes(Path.Combine(target, "support.dll"), fixture.Files["support.dll"]);
            UpdatePackageService.Rollback(target);
            check(EqualSnapshot(target, originals, ignorePointer: true) && !UpdatePackageService.CanRollback(target), "explicit rollback restores the old complete installation and retains all user data");

            string damagedTarget = CreateInstallation(work, "damaged-backup");
            UpdateInstallResult damagedInstall = UpdatePackageService.Install(staged.Directory, damagedTarget);
            File.WriteAllText(Path.Combine(damagedInstall.BackupDirectory, "files", "support.dll"), "corrupt backup");
            var beforeRejectedRollback = Snapshot(damagedTarget);
            check(Rejects(() => UpdatePackageService.Rollback(damagedTarget)) && EqualSnapshot(damagedTarget, beforeRejectedRollback), "corrupted backup blocks rollback before changing any installed file");
            string editedStage = Path.Combine(staged.Directory, "files", "support.dll"); File.WriteAllText(editedStage, "tampered after staging");
            string freshTarget = CreateInstallation(work, "fresh"); var freshBefore = Snapshot(freshTarget);
            check(Rejects(() => UpdatePackageService.Install(staged.Directory, freshTarget)) && EqualSnapshot(freshTarget, freshBefore), "helper revalidates staged files before installation and rejects post-staging corruption");
            File.WriteAllBytes(editedStage, fixture.Files["support.dll"]);

            string interrupted = CreateInstallation(work, "interrupted"); var beforeInterrupted = Snapshot(interrupted);
            UpdateInstallResult interruptedInstall = UpdatePackageService.Install(staged.Directory, interrupted);
            var journal = new JavaScriptSerializer().DeserializeObject(File.ReadAllText(interruptedInstall.JournalPath)) as Dictionary<string, object>;
            journal["State"] = "installing"; File.WriteAllText(interruptedInstall.JournalPath, new JavaScriptSerializer().Serialize(journal));
            File.WriteAllText(Path.Combine(interrupted, UpdatePackageService.EntryPoint + ".config"), "old config");
            check(UpdatePackageService.CanRollback(interrupted), "an interrupted transaction remains discoverable through its prepublished recovery journal");
            UpdatePackageService.Rollback(interrupted);
            check(EqualSnapshot(interrupted, beforeInterrupted, ignorePointer: true), "recovery accepts mixed old/new transaction files and restores all original bytes");

            foreach (string invalid in new[] { "http://example.test/feed.json", "file:///tmp/feed.json", "https://user:pass@example.test/feed.json", "https://example.test/feed.json#fragment", "relative/feed.json" })
                check(Rejects(() => UpdateClient.ValidateHttpsUri(invalid)), "update feed rejects unsafe or ambiguous URL " + invalid);
            var feed = new UpdateFeed { SchemaVersion = 1, Product = UpdatePackageService.Product, Version = "3.8.0.0", PackageUrl = "https://example.test/releases/pianino.zip", Length = download.Length, Sha256 = Hash(download) };
            UpdateClient.ValidateFeed(feed); check(true, "an explicit complete HTTPS feed descriptor is accepted without assuming a hosted release channel");
            feed.Length = UpdatePackageService.MaximumPackageBytes + 1;
            check(Rejects(() => UpdateClient.ValidateFeed(feed)), "remote package descriptor enforces the same bounded package size");

            using (var current = Process.GetCurrentProcess())
            {
                var job = new UpdateJob { SchemaVersion = 1, Mode = "install", ParentProcessId = current.Id, ParentStartTimeUtcTicks = current.StartTime.ToUniversalTime().Ticks };
                var timer = Stopwatch.StartNew(); bool stopped = UpdateLauncher.WaitForParent(job, 20, CancellationToken.None);
                check(!stopped && timer.ElapsedMilliseconds < 1500, "helper wait for a running owner has a finite deadline and never changes files while waiting");
                job.ParentStartTimeUtcTicks--;
                check(UpdateLauncher.WaitForParent(job, 20, CancellationToken.None), "a recycled process identifier is distinguished by its start time");
                job.ParentStartTimeUtcTicks++;
                using (var cancelled = new CancellationTokenSource()) { cancelled.Cancel(); check(Cancelled(() => UpdateLauncher.WaitForParent(job, 100, cancelled.Token)), "helper owner wait remains cancellable"); }
                check(Rejects(() => UpdateLauncher.WaitForParent(job, 120001, CancellationToken.None)), "helper rejects an unbounded owner-wait request");
            }
            check(UpdateLauncher.QuoteArgument("C:\\Music Files\\job.json") == "\"C:\\Music Files\\job.json\"" &&
                UpdateLauncher.QuoteArgument("C:\\Folder\\") == "\"C:\\Folder\\\\\"", "updater argument quoting preserves spaces and trailing backslashes");
        }
        finally { try { Directory.Delete(work, true); } catch { } }
    }

    private static string CreateInstallation(string work, string name)
    {
        string path = Path.Combine(work, name); Directory.CreateDirectory(path);
        File.WriteAllText(Path.Combine(path, UpdatePackageService.EntryPoint), "old executable");
        File.WriteAllText(Path.Combine(path, UpdatePackageService.EntryPoint + ".config"), "old config");
        File.WriteAllText(Path.Combine(path, "support.dll"), "old dependency");
        File.WriteAllText(Path.Combine(path, "unknown.dll"), "unlisted original");
        foreach (string sub in new[] { "playlist", "profiles", "logs", "UserData/diagnostics", "UserData/updates/custom-data" }) Directory.CreateDirectory(Path.Combine(path, sub));
        File.WriteAllText(Path.Combine(path, "UserData", "settings.json"), "local selected settings");
        File.WriteAllText(Path.Combine(path, "UserData", "diagnostics", "mine.wav"), "local recording");
        File.WriteAllText(Path.Combine(path, "UserData", "updates", "custom-data", "mine.txt"), "not a reserved backup");
        File.WriteAllText(Path.Combine(path, "playlist", "mine.txt"), "my music");
        File.WriteAllText(Path.Combine(path, "profiles", "game.json"), "my settings");
        File.WriteAllText(Path.Combine(path, "logs", "error.txt"), "my log"); return path;
    }

    private static Dictionary<string, byte[]> Snapshot(string root)
    {
        // Transaction journals/backups now live inside the installation. Only
        // that exact reserved subtree is excluded; all other UserData bytes,
        // including neighboring update data, remain part of every comparison.
        string backups = UpdatePackageService.LocalStateRoot3174(root) + Path.DirectorySeparatorChar;
        return Directory.GetFiles(root, "*", SearchOption.AllDirectories)
            .Where(file => !file.StartsWith(backups, StringComparison.OrdinalIgnoreCase))
            .ToDictionary(f => f.Substring(root.Length + 1), File.ReadAllBytes, StringComparer.OrdinalIgnoreCase);
    }
    private static bool EqualSnapshot(string root, Dictionary<string, byte[]> before, bool ignorePointer = false)
    { var after = Snapshot(root); if (ignorePointer) after.Remove(".pianino-last-update.json"); return before.Count == after.Count && before.All(p => after.ContainsKey(p.Key) && p.Value.SequenceEqual(after[p.Key])); }
    private static string Hash(byte[] bytes) { using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant(); }
    private static bool Rejects(Action action) { try { action(); return false; } catch (OperationCanceledException) { return false; } catch (Exception) { return true; } }
    private static bool Cancelled(Action action) { try { action(); return false; } catch (OperationCanceledException) { return true; } }

    private sealed class PackageFixture
    {
        public readonly Dictionary<string, byte[]> Files;
        public readonly Version Version;
        public UpdatePackageManifest Manifest;
        public PackageFixture()
        {
            Version = typeof(Autoplayer).Assembly.GetName().Version;
            Files = new Dictionary<string, byte[]> {
                { UpdatePackageService.EntryPoint, File.ReadAllBytes(typeof(Autoplayer).Assembly.Location) },
                { UpdatePackageService.EntryPoint + ".config", Encoding.UTF8.GetBytes("<configuration/>") },
                { "Pianino.Updater.exe", Encoding.UTF8.GetBytes("new updater fixture") },
                { "support.dll", Encoding.UTF8.GetBytes("new dependency fixture") }
            };
            Manifest = new UpdatePackageManifest { SchemaVersion = 1, Product = UpdatePackageService.Product, Version = Version.ToString(), EntryPoint = UpdatePackageService.EntryPoint,
                Files = Files.Select(f => new UpdateFile { Path = f.Key, Length = f.Value.Length, Sha256 = Hash(f.Value) }).ToList() };
        }
        public PackageFixture Copy() { var next = new PackageFixture(); next.Manifest = new JavaScriptSerializer().Deserialize<UpdatePackageManifest>(new JavaScriptSerializer().Serialize(Manifest)); return next; }
        public string Write(string root, string name, string extraEntry = null, bool symlink = false)
        {
            string path = Path.Combine(root, name);
            using (var output = File.Create(path)) using (var archive = new ZipArchive(output, ZipArchiveMode.Create))
            {
                WriteEntry(archive, "Release/update-manifest.json", Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(Manifest)));
                foreach (var pair in Files) WriteEntry(archive, "Release/App/" + pair.Key, pair.Value);
                WriteEntry(archive, "Release/App/playlist/bundled.txt", Encoding.UTF8.GetBytes("bundled music"));
                WriteEntry(archive, "Release/Source/example.cs", Encoding.UTF8.GetBytes("source"));
                if (extraEntry != null) { var entry = WriteEntry(archive, extraEntry, Encoding.UTF8.GetBytes("extra")); if (symlink) entry.ExternalAttributes = unchecked((int)0xA1FF0000); }
            }
            return path;
        }
        private static ZipArchiveEntry WriteEntry(ZipArchive archive, string name, byte[] bytes)
        { var entry = archive.CreateEntry(name, CompressionLevel.Fastest); using (var stream = entry.Open()) stream.Write(bytes, 0, bytes.Length); return entry; }
    }
}
