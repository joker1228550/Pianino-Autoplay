using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class ErrorJournalRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-error-journal-" + Guid.NewGuid().ToString("N"));
        string previousProfile = Environment.GetEnvironmentVariable("PIANINO_LOGS_PROFILE");
        Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", null);
        Directory.CreateDirectory(root);
        try
        {
            string app = Path.Combine(root, "App"), user = Path.Combine(root, "User");
            var first = FatalErrorLog.Create(new InvalidOperationException("Ошибка чтения композиции"), app, user);
            var latest = DiagnosticErrorJournal.ReadLatest(app, user);
            check(first.Saved && DiagnosticErrorJournal.IsValidErrorId(first.ErrorId)
                && first.Message.Contains(first.ErrorId) && File.ReadAllText(first.SavedPath).Contains(first.ErrorId)
                && latest != null && latest.ErrorId == first.ErrorId && latest.SchemaVersion == 1,
                "one stable short error ID identifies the dialog, completed log and persistent latest-error summary");
            check(DiagnosticErrorJournal.ReadLatest(app, user).ErrorId == first.ErrorId
                && latest.LogFileName == Path.GetFileName(first.SavedPath)
                && !File.ReadAllText(Path.Combine(app, "UserData", "logs", DiagnosticErrorJournal.SummaryFileName)).Contains(root)
                && !DiagnosticErrorJournal.Format(latest).Contains(root),
                "latest-error summary survives a fresh read and exposes only a log basename, never an added absolute path");
            string supplied = DiagnosticErrorJournal.NewErrorId();
            var operation = FatalErrorLog.Create(new InvalidOperationException("Импорт не завершён"), app, user, "Импорт MIDI", supplied);
            latest = DiagnosticErrorJournal.ReadLatest(app, user);
            check(operation.ErrorId == supplied && supplied != first.ErrorId && latest.ErrorId == supplied && latest.Context == "Импорт MIDI"
                && !DiagnosticErrorJournal.IsValidErrorId(supplied + "\n"),
                "operation context preserves its preassigned ID while distinct failures receive distinct strictly validated IDs");
            var snapshot = DiagnosticSupportBundle.Create("Повторить импорт", null, app, user, CancellationToken.None);
            check(snapshot.Files.Single(file => file.Name == "last-error.txt").Text == DiagnosticErrorJournal.Format(latest),
                "support ZIP preview includes exactly the validated latest-error summary shown for copying");

            string fallbackApp = Path.Combine(root, "BlockedApp"); Directory.CreateDirectory(fallbackApp);
            File.WriteAllText(Path.Combine(fallbackApp, "UserData"), "keep blocker");
            var fallback = FatalErrorLog.Create(new IOException("Недоступна папка приложения"), fallbackApp, user);
            check(!fallback.Saved && !fallback.UsedFallback && !Directory.Exists(user),
                "fatal logging never creates an AppData fallback when application data is blocked");

            // Discovery still reads an old 3.17.3 log without writing new logs there.
            string legacyDirectory = Path.Combine(user, "PianinoAutoplay", "logs"); Directory.CreateDirectory(legacyDirectory);
            string legacyPath = Path.Combine(legacyDirectory, Path.GetFileName(first.SavedPath));
            File.Copy(first.SavedPath, legacyPath); string legacyId = DiagnosticErrorJournal.NewErrorId();
            DateTime orderedTime = DateTime.UtcNow.AddMinutes(-2);
            DiagnosticErrorJournal.Record(first.SavedPath, first.ErrorId, "Portable", "earlier", orderedTime);
            DiagnosticErrorJournal.Record(legacyPath, legacyId, "Legacy user", "later", DateTime.UtcNow.AddMinutes(1));
            check(DiagnosticErrorJournal.ReadLatest(app, user).ErrorId == legacyId,
                "read-only discovery retains the most recent legacy error until local migration has completed");

            string concurrentApp = Path.Combine(root, "Concurrent"); DateTime start = DateTime.UtcNow;
            var concurrent = Enumerable.Range(0, 12).Select(index => Task.Run(() => FatalErrorLog.Create(
                new InvalidOperationException("Concurrent " + index), concurrentApp, "", "Concurrent", null, start.AddSeconds(index)))).ToArray();
            Task.WaitAll(concurrent);
            check(DiagnosticErrorJournal.ReadLatest(concurrentApp, "").ErrorId == concurrent[11].Result.ErrorId
                && concurrent.Select(task => task.Result.ErrorId).Distinct().Count() == concurrent.Length,
                "out-of-order concurrent log writes cannot replace the latest event summary with an older event");

            string validationApp = Path.Combine(root, "Validation");
            var validation = FatalErrorLog.Create(new Exception("Valid summary"), validationApp, "");
            string metadata = Path.Combine(validationApp, "UserData", "logs", DiagnosticErrorJournal.SummaryFileName);
            byte[] validBytes = File.ReadAllBytes(metadata);
            File.WriteAllText(metadata, new string('x', DiagnosticErrorJournal.MaximumSummaryBytes + 1));
            check(DiagnosticErrorJournal.ReadLatest(validationApp, "") == null,
                "oversized latest-error metadata is rejected before deserialization");
            var serializer = new JavaScriptSerializer();
            var tampered = serializer.Deserialize<DiagnosticErrorSummary>(Encoding.UTF8.GetString(validBytes));
            tampered.LogFileName = "../" + tampered.LogFileName; File.WriteAllText(metadata, serializer.Serialize(tampered));
            check(DiagnosticErrorJournal.ReadLatest(validationApp, "") == null,
                "latest-error metadata cannot direct diagnostics to a parent path or unrelated file");
            tampered = serializer.Deserialize<DiagnosticErrorSummary>(Encoding.UTF8.GetString(validBytes));
            tampered.SchemaVersion = 99; File.WriteAllText(metadata, serializer.Serialize(tampered));
            check(DiagnosticErrorJournal.ReadLatest(validationApp, "") == null
                && DiagnosticErrorJournal.ReadLatest("\0", "") == null,
                "unknown summary schemas and invalid log directory arguments fail closed without crashing diagnostics");
            File.WriteAllBytes(metadata, validBytes); File.Delete(validation.SavedPath);
            check(DiagnosticErrorJournal.ReadLatest(validationApp, "") == null,
                "a summary whose retained log is gone is not presented as an available saved error");

            string largeApp = Path.Combine(root, "Large");
            var large = FatalErrorLog.Create(new Exception(new string('x', 2 * 1024 * 1024)), largeApp, "", new string('c', 200), null);
            var largeSummary = DiagnosticErrorJournal.ReadLatest(largeApp, "");
            check(large.Message.Length < 5000 && new FileInfo(large.SavedPath).Length < 530 * 1024
                && largeSummary.Context.Length <= 100 && largeSummary.Message.Length <= 2000
                && new FileInfo(Path.Combine(largeApp, "UserData", "logs", DiagnosticErrorJournal.SummaryFileName)).Length <= DiagnosticErrorJournal.MaximumSummaryBytes,
                "fatal dialog, exception log and persisted error summary remain bounded for unusually large exceptions");

            string queueApp = Path.Combine(root, "Queued"); var reporter = new DiagnosticOperationErrorReporter();
            string[] repeated = Enumerable.Range(0, 80).Select(_ => reporter.Queue("Каталог", "Сеть недоступна", queueApp, "")).ToArray();
            reporter.FlushAsync().GetAwaiter().GetResult();
            check(repeated.Distinct().Count() == 1 && Directory.GetFiles(Path.Combine(queueApp, "UserData", "logs"), "error-*.txt").Length == 1
                && DiagnosticErrorJournal.ReadLatest(queueApp, "").ErrorId == repeated[0],
                "repeated timer/status errors reuse one ID and persist one completed report instead of flooding logs");
            string changed = reporter.Queue("Каталог", "Другой ответ сервера", queueApp, "", new IOException("inner network evidence"));
            reporter.FlushAsync().GetAwaiter().GetResult();
            var changedSummary = DiagnosticErrorJournal.ReadLatest(queueApp, "");
            check(changed != repeated[0] && changedSummary.ErrorId == changed
                && File.ReadAllText(Path.Combine(queueApp, "UserData", "logs", changedSummary.LogFileName)).Contains("inner network evidence"),
                "a different operation failure creates its own ID and retains optional inner-exception evidence");

            string profile = Path.Combine(root, "PortableProfile", "logs");
            Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", profile);
            var profileError = FatalErrorLog.Create(new IOException("Portable profile test"), app, user);
            string playbackPath = PlaybackDiagnosticFiles.Save(new { Result = "profile" }, app, user);
            check(Path.GetDirectoryName(profileError.SavedPath) == profile && Path.GetDirectoryName(playbackPath) == profile
                && DiagnosticErrorJournal.ReadLatest(app, "").ErrorId == profileError.ErrorId
                && DiagnosticSupportBundle.Create("profile", null, app, "", CancellationToken.None).Files.Any(file => file.Name.StartsWith("logs/profile/", StringComparison.Ordinal)),
                "explicit portable/profile log storage is honored by fatal reports, operation discovery and support collection");
            string blockedProfile = Path.Combine(root, "BlockedProfile"); File.WriteAllText(blockedProfile, "profile blocker");
            Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", blockedProfile);
            var configuredFallback = FatalErrorLog.Create(new Exception("Profile fallback"), app, "");
            check(!configuredFallback.Saved && !configuredFallback.UsedFallback
                && File.ReadAllText(blockedProfile) == "profile blocker",
                "an unavailable explicit log folder is reported without secretly changing the selected data location");
            Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", "relative-unintended-location");
            check(DiagnosticSupportBundle.ConfiguredLogDirectory == null,
                "relative profile overrides never create logs in an unintended working directory");
            Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", null);
            check(Directory.GetFiles(root, "*.tmp", SearchOption.AllDirectories).Length == 0,
                "fatal and operation log publication plus latest-error updates leave no temporary files");
        }
        finally
        {
            Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", previousProfile);
            Directory.Delete(root, true);
        }
    }
}
