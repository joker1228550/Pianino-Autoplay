using System;
using System.Globalization;
using System.IO;
using System.Text;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class FatalErrorReport
    {
        internal string SavedPath { get; private set; }
        internal string Message { get; private set; }
        internal bool UsedFallback { get; private set; }
        internal string ErrorId { get; private set; }
        internal bool Saved { get { return SavedPath != null; } }

        internal FatalErrorReport(string originalMessage, string savedPath, bool usedFallback, string errorId)
        {
            SavedPath = savedPath;
            ErrorId = errorId;
            UsedFallback = savedPath != null && usedFallback;
            Message = originalMessage + Environment.NewLine + Environment.NewLine;
            Message += "Код ошибки: " + errorId + Environment.NewLine;
            if (savedPath == null)
                Message += "Не удалось сохранить журнал в папке данных рядом с программой. Проверьте доступ к папке программы и свободное место.";
            else
            {
                if (usedFallback) Message += "В папку приложения записать журнал не удалось." + Environment.NewLine;
                Message += "Подробности сохранены в:" + Environment.NewLine + savedPath;
            }
        }
    }

    /// <summary>Best-effort fatal logging. A successful path is returned only after atomic publication.</summary>
    internal static class FatalErrorLog
    {
        internal static FatalErrorReport Create(Exception error, string applicationDirectory, string localApplicationData)
        { return Create(error, applicationDirectory, localApplicationData, "Ошибка приложения", null); }

        internal static FatalErrorReport Create(Exception error, string applicationDirectory, string localApplicationData, string context, string errorId, DateTime? occurredUtc = null)
        {
            string message = DiagnosticErrorJournal.Limit(error == null ? "Причина ошибки не определена." : error.Message, 4000);
            if (!DiagnosticErrorJournal.IsValidErrorId(errorId)) errorId = DiagnosticErrorJournal.NewErrorId();
            context = DiagnosticErrorJournal.Limit(context, 100);
            DateTime utc = (occurredUtc ?? DateTime.UtcNow).ToUniversalTime();
            string exceptionDetails = message;
            if (error != null)
            {
                try { exceptionDetails = error.ToString() ?? message; }
                catch
                {
                    exceptionDetails = error.GetType().FullName + ": " + message + Environment.NewLine
                        + "Полное представление исключения недоступно.";
                }
            }
            if (exceptionDetails.Length > 512 * 1024)
                exceptionDetails = DiagnosticErrorJournal.Limit(exceptionDetails, 512 * 1024) + Environment.NewLine + "[Слишком длинный журнал сокращён.]";
            string details = utc.ToString("O", CultureInfo.InvariantCulture) + Environment.NewLine
                + "Код ошибки: " + errorId + Environment.NewLine + "Раздел: " + context + Environment.NewLine + exceptionDetails;
            string filename = "error-" + utc.ToString("yyyyMMdd-HHmmss-fff", CultureInfo.InvariantCulture)
                + "Z-" + Guid.NewGuid().ToString("N") + ".txt";
            string logDirectory = null;
            try { logDirectory = DiagnosticSupportBundle.WriteLogDirectory(applicationDirectory); } catch { }
            string path = TryWrite(logDirectory, string.Empty, filename, details);
            if (path != null)
            {
                DiagnosticErrorJournal.Record(path, errorId, context, message, utc);
                return new FatalErrorReport(message, path, false, errorId);
            }
            return new FatalErrorReport(message, null, false, errorId);
        }

        private static string TryWrite(string root, string relativeFolder, string filename, string details)
        {
            string temporary = null;
            try
            {
                if (string.IsNullOrWhiteSpace(root)) return null;
                string folder = Path.GetFullPath(Path.Combine(root, relativeFolder));
                Directory.CreateDirectory(folder);
                string path = Path.Combine(folder, filename);
                temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
                byte[] bytes = new UTF8Encoding(false).GetBytes(details);
                using (var stream = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                {
                    stream.Write(bytes, 0, bytes.Length);
                    stream.Flush(true);
                }
                // File.Move never overwrites an existing report. The completed
                // temporary file is on the same filesystem as its final name.
                File.Move(temporary, path);
                temporary = null;
                DiagnosticLogRetention.Prune(folder, path);
                return path;
            }
            catch
            {
                // Logging must not replace the original startup/playback error.
                return null;
            }
            finally
            {
                if (temporary != null)
                    try { if (File.Exists(temporary)) File.Delete(temporary); }
                    catch { }
            }
        }
    }
}
