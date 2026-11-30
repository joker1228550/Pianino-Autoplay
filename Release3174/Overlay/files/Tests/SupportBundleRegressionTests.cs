using System;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class SupportBundleRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-support-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            string app = Path.Combine(root, "App"), user = Path.Combine(root, "User");
            string appLogs = Path.Combine(app, "logs"), userLogs = Path.Combine(user, "PianinoAutoplay", "logs");
            Directory.CreateDirectory(appLogs); Directory.CreateDirectory(userLogs);
            string first = Log(appLogs, false, "first log с описанием");
            string fallback = Log(userLogs, true, "{\"state\":\"fallback\"}");
            File.WriteAllText(Path.Combine(appLogs, "settings.json"), "private settings must not be included");
            File.WriteAllText(Path.Combine(appLogs, "error-my-notes.txt"), "user file with a similar name");
            Directory.CreateDirectory(Path.Combine(appLogs, "nested"));
            Log(Path.Combine(appLogs, "nested"), false, "nested log must not be included");
            var report = new { Status = "stopped", Reason = "User requested stop" };
            var snapshot = DiagnosticSupportBundle.Create("  Выбор перескакивает после обновления.  ", report, app, user, CancellationToken.None);
            check(snapshot.Description == "Выбор перескакивает после обновления."
                && snapshot.Files.Single(item => item.Name == "problem.txt").Text == snapshot.Description
                && snapshot.Files.Single(item => item.Name == "current-report.json").Text.Contains("User requested stop"),
                "support snapshot includes the explicit problem description and current report for preview");
            check(snapshot.Files.Count(item => item.Name.StartsWith("logs/", StringComparison.Ordinal)) == 2
                && snapshot.Files.Any(item => item.Name.StartsWith("logs/application/", StringComparison.Ordinal))
                && snapshot.Files.Any(item => item.Name.StartsWith("logs/user/", StringComparison.Ordinal))
                && snapshot.Files.All(item => !item.Text.Contains("private settings") && !item.Text.Contains("nested log") && !item.Text.Contains("user file with")),
                "support collection includes portable and fallback logs but excludes unrelated and nested files");
            check(snapshot.Files.Single(item => item.Name == "environment.txt").Text.Contains(typeof(Autoplayer).Assembly.GetName().Version.ToString())
                && snapshot.Files.Single(item => item.Name == "contents.txt").Text.Contains(Path.GetFileName(first)),
                "support preview reports the actual build version and complete included-file inventory");

            // Saving uses an immutable snapshot, even after live logs changed.
            File.WriteAllText(first, "later mutation must not enter the reviewed snapshot");
            string zip = Path.Combine(root, "diagnostics.zip");
            DiagnosticSupportBundle.Save(snapshot, zip, CancellationToken.None);
            using (var archive = ZipFile.OpenRead(zip))
            {
                check(archive.Entries.Count == snapshot.Files.Count && snapshot.Files.All(file =>
                {
                    var entry = archive.GetEntry(file.Name);
                    using (var reader = new StreamReader(entry.Open(), Encoding.UTF8)) return reader.ReadToEnd() == file.Text;
                }), "export writes exactly the previewed entries and bytes, without rereading changed logs");
                check(archive.Entries.All(entry => !entry.FullName.StartsWith("/", StringComparison.Ordinal) && !entry.FullName.Contains("..")),
                    "support archive names are relative paths within the archive");
            }
            var updated = DiagnosticSupportBundle.Create("updated description", null, app, user, CancellationToken.None);
            DiagnosticSupportBundle.Save(updated, zip, CancellationToken.None);
            using (var archive = ZipFile.OpenRead(zip))
            using (var reader = new StreamReader(archive.GetEntry("problem.txt").Open()))
                check(reader.ReadToEnd() == "updated description", "explicit replacement atomically publishes a complete new support ZIP");
            byte[] before = File.ReadAllBytes(zip);
            var cancelled = new CancellationTokenSource(); cancelled.Cancel();
            bool saveCancelled = false;
            try { DiagnosticSupportBundle.Save(snapshot, zip, cancelled.Token); } catch (OperationCanceledException) { saveCancelled = true; }
            check(saveCancelled && File.ReadAllBytes(zip).SequenceEqual(before) && Directory.GetFiles(root, "*.tmp").Length == 0,
                "cancelled support export preserves an existing archive and leaves no temporary file");
            bool collectCancelled = false;
            try { DiagnosticSupportBundle.Create("", null, app, user, cancelled.Token); } catch (OperationCanceledException) { collectCancelled = true; }
            check(collectCancelled, "cancelled support collection stops before touching the snapshot");
            bool badExtension = false;
            try { DiagnosticSupportBundle.Save(snapshot, Path.Combine(root, "settings.json"), CancellationToken.None); } catch (ArgumentException) { badExtension = true; }
            check(badExtension && !File.Exists(Path.Combine(root, "settings.json")), "support export rejects an unintended non-ZIP destination");

            string boundedApp = Path.Combine(root, "Bounded"), boundedLogs = Path.Combine(boundedApp, "logs"); Directory.CreateDirectory(boundedLogs);
            for (int i = 0; i < 22; i++) Log(boundedLogs, false, new string('x', DiagnosticSupportBundle.MaximumLogBytes + 2048) + "LAST-LINE");
            var bounded = DiagnosticSupportBundle.Create("large logs", null, boundedApp, "", CancellationToken.None);
            var logEntries = bounded.Files.Where(file => file.Name.StartsWith("logs/", StringComparison.Ordinal)).ToList();
            check(logEntries.Count <= DiagnosticSupportBundle.MaximumLogFiles && logEntries.All(file => file.Length <= DiagnosticSupportBundle.MaximumLogBytes)
                && bounded.TotalBytes <= DiagnosticSupportBundle.MaximumTotalBytes,
                "support snapshot enforces entry count, per-log byte, and total uncompressed byte limits");
            check(logEntries.All(file => file.Name.EndsWith(".truncated.txt", StringComparison.Ordinal) && file.Text.Contains("LAST-LINE"))
                && bounded.Summary.Contains("сокращено"),
                "oversized logs keep their newest tail and are explicitly labelled as shortened text");

            string blockedApp = Path.Combine(root, "Blocked"); Directory.CreateDirectory(blockedApp);
            File.WriteAllText(Path.Combine(blockedApp, "UserData"), "user-owned blocker");
            bool unavailable = false;
            try { DiagnosticSupportBundle.ResolveLogDirectory(blockedApp, user, fallback); }
            catch (IOException) { unavailable = true; }
            check(unavailable && File.ReadAllText(Path.Combine(blockedApp, "UserData")) == "user-owned blocker",
                "folder action reports blocked local data instead of reopening a legacy AppData fallback");
            string emptyUser = Path.Combine(root, "EmptyUser");
            bool stillUnavailable = false;
            try { DiagnosticSupportBundle.ResolveLogDirectory(blockedApp, emptyUser, null); }
            catch (IOException) { stillUnavailable = true; }
            check(stillUnavailable && !Directory.Exists(emptyUser),
                "blocked local storage never creates an unintended external user folder");

            string retention = Path.Combine(root, "Retention"); Directory.CreateDirectory(retention);
            for (int i = 0; i < 70; i++) Log(retention, false, "retained log " + i);
            string protectedLog = Log(retention, true, "{\"protected\":true}"); File.SetLastWriteTimeUtc(protectedLog, DateTime.UtcNow.AddDays(-50));
            string expired = Log(retention, false, "expired"); File.SetLastWriteTimeUtc(expired, DateTime.UtcNow.AddDays(-40));
            string unrelated = Path.Combine(retention, "error-personal-notes.txt"); File.WriteAllText(unrelated, "keep");
            DiagnosticLogRetention.Prune(retention, protectedLog);
            check(Directory.GetFiles(retention).Count(DiagnosticSupportBundle.IsApplicationLog) <= DiagnosticLogRetention.MaximumFiles
                && File.Exists(protectedLog) && !File.Exists(expired) && File.ReadAllText(unrelated) == "keep",
                "log retention bounds generated-file count, expires old logs, and preserves the just-written report and unrelated files");
            check(Directory.GetFiles(appLogs, "*.tmp").Length == 0 && Directory.GetFiles(userLogs, "*.tmp").Length == 0,
                "support preview and folder resolution leave no temporary probes in log directories");
        }
        finally { Directory.Delete(root, true); }
    }

    private static string Log(string directory, bool diagnostic, string content)
    {
        string name = (diagnostic ? "diagnostic-" : "error-") + DateTime.UtcNow.ToString("yyyyMMdd-HHmmss-fff", CultureInfo.InvariantCulture)
            + "Z-" + Guid.NewGuid().ToString("N") + (diagnostic ? ".json" : ".txt");
        string path = Path.Combine(directory, name); File.WriteAllText(path, content, new UTF8Encoding(false)); return path;
    }
}
