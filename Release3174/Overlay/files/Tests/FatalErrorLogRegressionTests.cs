using System;
using System.IO;
using System.Linq;
using System.Text.RegularExpressions;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class FatalErrorLogRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-logs-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            string app = Path.Combine(root, "App");
            string user = Path.Combine(root, "UserData");
            Exception error = NestedError();
            FatalErrorReport portable = FatalErrorLog.Create(error, app, user);
            check(portable.Saved && !portable.UsedFallback && File.Exists(portable.SavedPath)
                && Path.GetDirectoryName(portable.SavedPath) == Path.Combine(app, "UserData", "logs") && !Directory.Exists(user),
                "Fatal log prefers logs beside the executable without creating a user-data fallback");
            string content = File.ReadAllText(portable.SavedPath);
            check(content.EndsWith(error.ToString(), StringComparison.Ordinal)
                && content.Contains("System.InvalidOperationException") && content.Contains("System.ArgumentException")
                && content.Contains("NestedError") && content.Contains("Внутренняя причина"),
                "Fatal report preserves full exception, inner exception, Unicode message and stack trace");
            string timestamp = content.Split(new[] { Environment.NewLine }, StringSplitOptions.None)[0];
            DateTime parsed;
            check(Regex.IsMatch(Path.GetFileName(portable.SavedPath), @"^error-\d{8}-\d{6}-\d{3}Z-[0-9a-f]{32}\.txt$")
                && DateTime.TryParse(timestamp, null, System.Globalization.DateTimeStyles.RoundtripKind, out parsed)
                && parsed.Kind == DateTimeKind.Utc && Math.Abs((DateTime.UtcNow - parsed).TotalSeconds) < 60,
                "Fatal log filename and timestamp use UTC with a unique GUID suffix");
            check(portable.Message.StartsWith(error.Message, StringComparison.Ordinal)
                && portable.Message.Contains(portable.SavedPath) && portable.Message.Contains("Подробности сохранены"),
                "Fatal dialog retains the original cause and displays the actual successfully saved path");

            var concurrent = Enumerable.Range(0, 16).Select(index => Task.Run(() =>
                FatalErrorLog.Create(new InvalidOperationException("Independent failure " + index), app, user))).ToArray();
            Task.WaitAll(concurrent);
            check(concurrent.All(task => task.Result.Saved && !task.Result.UsedFallback)
                && concurrent.Select(task => task.Result.SavedPath).Distinct(StringComparer.OrdinalIgnoreCase).Count() == concurrent.Length
                && File.ReadAllText(portable.SavedPath) == content && Directory.GetFiles(Path.Combine(app, "UserData", "logs"), "*.txt").Length == 17,
                "Simultaneous fatal errors create distinct complete reports and never overwrite an earlier report");
            check(Directory.GetFiles(Path.Combine(app, "UserData", "logs"), "*.tmp").Length == 0,
                "Successful atomic log publication leaves no temporary files");

            string blockedApp = Path.Combine(root, "BlockedApp"); Directory.CreateDirectory(blockedApp);
            string blocker = Path.Combine(blockedApp, "UserData"); File.WriteAllText(blocker, "existing user file");
            FatalErrorReport fallback = FatalErrorLog.Create(error, blockedApp, user);
            check(!fallback.Saved && !fallback.UsedFallback && fallback.SavedPath == null
                && !Directory.Exists(user) && File.ReadAllText(blocker) == "existing user file",
                "A blocked application data folder never starts writing to AppData and preserves the blocker");
            check(fallback.Message.StartsWith(error.Message, StringComparison.Ordinal)
                && fallback.Message.Contains("Не удалось сохранить журнал") && !fallback.Message.Contains("Подробности сохранены"),
                "Local storage failure keeps the original error and gives an honest writable-folder instruction");

            string blockedUser = Path.Combine(root, "BlockedUser"); Directory.CreateDirectory(Path.Combine(blockedUser, "PianinoAutoplay"));
            string userBlocker = Path.Combine(blockedUser, "PianinoAutoplay", "logs"); File.WriteAllText(userBlocker, "second existing file");
            FatalErrorReport unsaved = FatalErrorLog.Create(error, blockedApp, blockedUser);
            check(!unsaved.Saved && unsaved.SavedPath == null && !unsaved.UsedFallback
                && unsaved.Message.StartsWith(error.Message, StringComparison.Ordinal)
                && unsaved.Message.Contains("Не удалось сохранить журнал") && !unsaved.Message.Contains("Подробности сохранены")
                && !unsaved.Message.Contains(blockedApp) && !unsaved.Message.Contains(blockedUser),
                "When the local destination fails the dialog honestly reports no saved log and contains no false path");
            check(File.ReadAllText(blocker) == "existing user file" && File.ReadAllText(userBlocker) == "second existing file"
                && Directory.GetFiles(blockedApp, "*.tmp", SearchOption.AllDirectories).Length == 0
                && Directory.GetFiles(blockedUser, "*.tmp", SearchOption.AllDirectories).Length == 0,
                "Failure of local log storage preserves user files and leaves no temporary report");

            FatalErrorReport unknown = FatalErrorLog.Create(null, app, user);
            check(unknown.Saved && unknown.Message.StartsWith("Причина ошибки не определена.", StringComparison.Ordinal)
                && File.ReadAllText(unknown.SavedPath).Contains("Причина ошибки не определена."),
                "A missing exception still produces an honest diagnostic report");
            FatalErrorReport noDirectory = FatalErrorLog.Create(error, "", "");
            check(!noDirectory.Saved && noDirectory.SavedPath == null,
                "Missing directory values never write a fatal report into an unintended working directory");
            FatalErrorReport formattingFailure = FatalErrorLog.Create(new UnformattableException(), app, user);
            check(formattingFailure.Saved && formattingFailure.Message.StartsWith("Original formatting failure", StringComparison.Ordinal)
                && File.ReadAllText(formattingFailure.SavedPath).Contains("Original formatting failure"),
                "A broken custom exception formatter cannot replace the original cause or prevent best-effort logging");
        }
        finally { Directory.Delete(root, true); }
    }

    private static Exception NestedError()
    {
        try
        {
            try { throw new ArgumentException("Внутренняя причина"); }
            catch (Exception inner) { throw new InvalidOperationException("Исходная ошибка запуска", inner); }
        }
        catch (Exception error) { return error; }
    }
    private sealed class UnformattableException : Exception
    {
        internal UnformattableException() : base("Original formatting failure") { }
        public override string ToString() { throw new InvalidOperationException("Formatter failed"); }
    }
}
