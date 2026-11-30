using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class DiagnosticSupportFile
    {
        private readonly byte[] bytes;
        internal string Name { get; private set; }
        internal string Text { get { return Encoding.UTF8.GetString(bytes); } }
        internal int Length { get { return bytes.Length; } }
        internal DiagnosticSupportFile(string name, string text)
        { Name = name; bytes = new UTF8Encoding(false).GetBytes(text ?? string.Empty); }
        internal void WriteTo(Stream stream) { stream.Write(bytes, 0, bytes.Length); }
        public override string ToString() { return Name + " (" + (Length / 1024d).ToString("0.0", CultureInfo.CurrentCulture) + " КБ)"; }
    }

    internal sealed class DiagnosticSupportSnapshot
    {
        internal ReadOnlyCollection<DiagnosticSupportFile> Files { get; private set; }
        internal string Description { get; private set; }
        internal string Summary { get; private set; }
        internal DateTime CreatedUtc { get; private set; }
        internal int TotalBytes { get { return Files.Sum(item => item.Length); } }
        internal DiagnosticSupportSnapshot(IEnumerable<DiagnosticSupportFile> files, string description, string summary, DateTime createdUtc)
        { Files = new List<DiagnosticSupportFile>(files).AsReadOnly(); Description = description; Summary = summary; CreatedUtc = createdUtc; }
    }

    /// <summary>A bounded immutable snapshot. Export writes exactly the bytes shown in its preview.</summary>
    internal static class DiagnosticSupportBundle
    {
        internal const int MaximumDescriptionCharacters = 12000;
        internal const int MaximumLogFiles = 16;
        internal const int MaximumLogBytes = 256 * 1024;
        internal const int MaximumTotalBytes = 4 * 1024 * 1024;
        private const int MaximumReportCharacters = 384 * 1024;
        private static readonly Regex ApplicationLogName = new Regex(@"\A(error-\d{8}-\d{6}-\d{3}Z-[0-9a-f]{32}\.txt|diagnostic-\d{8}-\d{6}-\d{3}Z-[0-9a-f]{32}\.json)\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

        internal static DiagnosticSupportSnapshot Create(string description, object report, string applicationDirectory,
            string localApplicationData, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            description = (description ?? string.Empty).Trim();
            if (description.Length > MaximumDescriptionCharacters) throw new ArgumentException("Описание слишком длинное.", "description");
            DateTime created = DateTime.UtcNow;
            var files = new List<DiagnosticSupportFile>();
            files.Add(new DiagnosticSupportFile("problem.txt", description.Length == 0 ? "Описание проблемы не добавлено." : description));
            files.Add(new DiagnosticSupportFile("environment.txt", "Pianino Studio " + typeof(Autoplayer).Assembly.GetName().Version
                + "\nUTC: " + created.ToString("O", CultureInfo.InvariantCulture)
                + "\nOS: " + Environment.OSVersion + "\nCLR: " + Environment.Version
                + "\n64-bit OS: " + Environment.Is64BitOperatingSystem + "\n64-bit process: " + Environment.Is64BitProcess
                + "\n\nПакет сохраняется локально. Автоматической отправки нет."
                + "\nОн содержит описание, сведения о среде, текущий отчёт и выбранные журналы приложения."
                + "\nКомпозиции, настройки, профили и записи звука не добавляются отдельными файлами."
                + "\nТекст журналов и отчёта может содержать названия композиций и пути к файлам; проверьте их перед передачей."
                + "\nПакет сам по себе не подтверждает приём нот игрой или исправность звукового устройства."));
            var lastError = DiagnosticErrorJournal.ReadLatest(applicationDirectory, localApplicationData);
            if (lastError != null) files.Add(new DiagnosticSupportFile("last-error.txt", DiagnosticErrorJournal.Format(lastError)));
            if (report != null)
            {
                try
                {
                    string text = new JavaScriptSerializer { MaxJsonLength = MaximumReportCharacters }.Serialize(report);
                    if (text.Length > MaximumReportCharacters) throw new InvalidOperationException("Отчёт превышает допустимый размер.");
                    files.Add(new DiagnosticSupportFile("current-report.json", text));
                }
                catch (Exception error)
                {
                    files.Add(new DiagnosticSupportFile("current-report-unavailable.txt", "Текущий отчёт не включён: "
                        + error.GetType().Name + ". Сохранённые журналы остаются доступны в этом пакете."));
                }
            }

            var candidates = new List<Tuple<FileInfo, string>>();
            var warnings = new List<string>();
            foreach (var directory in LogDirectories(applicationDirectory, localApplicationData))
            {
                token.ThrowIfCancellationRequested();
                try
                {
                    if (!Directory.Exists(directory.Item1) || IsLink(directory.Item1)) continue;
                    foreach (string path in Directory.EnumerateFiles(directory.Item1))
                    {
                        if (!IsApplicationLog(path) || IsLink(path)) continue;
                        candidates.Add(Tuple.Create(new FileInfo(path), directory.Item2));
                    }
                }
                catch (IOException) { warnings.Add("Некоторые журналы недоступны для чтения."); }
                catch (UnauthorizedAccessException) { warnings.Add("Нет доступа к одной из папок журналов."); }
            }

            int included = 0, truncated = 0;
            foreach (var candidate in candidates.OrderByDescending(item => item.Item1.LastWriteTimeUtc).ThenBy(item => item.Item1.Name, StringComparer.Ordinal).Take(MaximumLogFiles))
            {
                token.ThrowIfCancellationRequested();
                try
                {
                    int remaining = MaximumTotalBytes - files.Sum(item => item.Length) - 16384;
                    int limit = Math.Min(MaximumLogBytes, remaining);
                    if (limit < 1024) { warnings.Add("Остальные журналы не включены: достигнут предел размера пакета."); break; }
                    bool shortened;
                    string content = ReadBoundedLog(candidate.Item1.FullName, limit, token, out shortened);
                    string name = "logs/" + candidate.Item2 + "/" + candidate.Item1.Name + (shortened ? ".truncated.txt" : string.Empty);
                    files.Add(new DiagnosticSupportFile(name, content));
                    included++;
                    if (shortened) truncated++;
                }
                catch (IOException) { warnings.Add("Журнал " + candidate.Item1.Name + " не удалось прочитать."); }
                catch (UnauthorizedAccessException) { warnings.Add("Журнал " + candidate.Item1.Name + " недоступен."); }
            }
            if (candidates.Count > MaximumLogFiles) warnings.Add("Включены только последние " + MaximumLogFiles + " журналов.");
            string summary = "Журналов: " + included + "; сокращено: " + truncated + "."
                + (warnings.Count == 0 ? string.Empty : "\n" + string.Join("\n", warnings.Distinct()));
            string manifest = "Состав диагностического пакета\nUTC: " + created.ToString("O", CultureInfo.InvariantCulture)
                + "\n" + summary + "\n\n" + string.Join("\n", files.Select(item => item.Name + " — " + item.Length + " байт"))
                + "\n\nСохранение ZIP использует этот снимок. Новые файлы после предпросмотра в пакет не попадут.";
            files.Insert(0, new DiagnosticSupportFile("contents.txt", manifest));
            if (files.Sum(item => item.Length) > MaximumTotalBytes) throw new IOException("Диагностический пакет превышает допустимый размер.");
            return new DiagnosticSupportSnapshot(files, description, summary, created);
        }

        internal static string Save(DiagnosticSupportSnapshot snapshot, string destination, CancellationToken token)
        {
            if (snapshot == null) throw new ArgumentNullException("snapshot");
            if (string.IsNullOrWhiteSpace(destination)) throw new ArgumentException("Выберите файл ZIP.", "destination");
            string path = Path.GetFullPath(destination);
            if (!string.Equals(Path.GetExtension(path), ".zip", StringComparison.OrdinalIgnoreCase)) throw new ArgumentException("Пакет должен иметь расширение .zip.", "destination");
            token.ThrowIfCancellationRequested();
            string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                using (var output = new FileStream(temporary, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
                {
                    using (var archive = new ZipArchive(output, ZipArchiveMode.Create, true))
                        foreach (DiagnosticSupportFile file in snapshot.Files)
                        {
                            token.ThrowIfCancellationRequested();
                            var entry = archive.CreateEntry(file.Name, CompressionLevel.Optimal);
                            entry.LastWriteTime = new DateTimeOffset(snapshot.CreatedUtc);
                            using (var content = entry.Open()) file.WriteTo(content);
                        }
                    output.Flush(true);
                }
                token.ThrowIfCancellationRequested();
                if (File.Exists(path)) File.Replace(temporary, path, null);
                else File.Move(temporary, path);
                temporary = null;
                return path;
            }
            finally
            {
                if (temporary != null) try { File.Delete(temporary); } catch { }
            }
        }

        internal static string ResolveLogDirectory(string applicationDirectory, string localApplicationData, string lastSavedPath)
        {
            string directory = WriteLogDirectory(applicationDirectory), probe = null;
            try
            {
                if (ApplicationCacheStorage311.HasReparseAncestor(directory))
                    throw new IOException("Папка журналов не должна перенаправлять файлы за пределы папки данных.");
                Directory.CreateDirectory(directory);
                probe = Path.Combine(directory, ".diagnostic-probe-" + Guid.NewGuid().ToString("N") + ".tmp");
                using (new FileStream(probe, FileMode.CreateNew, FileAccess.Write, FileShare.None)) { }
                return directory;
            }
            finally { if (probe != null) try { File.Delete(probe); } catch { } }
        }

        // The old AppData locations below are read-only migration/discovery inputs.
        // No logger or folder action may silently start writing there again.
        internal static string WriteLogDirectory(string applicationDirectory)
        {
            string configured = ConfiguredLogDirectory;
            if (configured == null && string.IsNullOrWhiteSpace(applicationDirectory)) throw new IOException("Не определена папка программы.");
            string path = configured ?? Path.GetFullPath(Path.Combine(applicationDirectory, "UserData", "logs"));
            if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Папка журналов не должна перенаправлять файлы за пределы папки данных.");
            return path;
        }

        internal static string ConfiguredLogDirectory
        {
            get
            {
                try
                {
                    string value = Environment.GetEnvironmentVariable("PIANINO_LOGS_PROFILE");
                    return string.IsNullOrWhiteSpace(value) || !Path.IsPathRooted(value) ? null : Path.GetFullPath(value);
                }
                catch { return null; }
            }
        }

        internal static IEnumerable<Tuple<string, string>> LogDirectories(string applicationDirectory, string localApplicationData)
        {
            var result = new List<Tuple<string, string>>();
            string configured = ConfiguredLogDirectory;
            if (configured != null) result.Add(Tuple.Create(configured, "profile"));
            try
            {
                if (!string.IsNullOrWhiteSpace(applicationDirectory)) result.Add(Tuple.Create(Path.GetFullPath(Path.Combine(applicationDirectory, "UserData", "logs")), "data"));
                if (!string.IsNullOrWhiteSpace(applicationDirectory)) result.Add(Tuple.Create(Path.GetFullPath(Path.Combine(applicationDirectory, "logs")), "application"));
            }
            catch (ArgumentException) { }
            catch (NotSupportedException) { }
            catch (PathTooLongException) { }
            try
            {
                if (!string.IsNullOrWhiteSpace(localApplicationData)) result.Add(Tuple.Create(Path.GetFullPath(Path.Combine(localApplicationData, "PianinoAutoplay", "logs")), "user"));
            }
            catch (ArgumentException) { }
            catch (NotSupportedException) { }
            catch (PathTooLongException) { }
            return result.GroupBy(item => item.Item1, StringComparer.OrdinalIgnoreCase).Select(group => group.First());
        }

        internal static bool IsApplicationLog(string path)
        {
            return ApplicationLogName.IsMatch(Path.GetFileName(path));
        }
        private static bool IsLink(string path) { return (File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0; }

        private static string ReadBoundedLog(string path, int maximumBytes, CancellationToken token, out bool shortened)
        {
            using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                long originalLength = stream.Length;
                int count = (int)Math.Min(originalLength, maximumBytes - 512);
                shortened = originalLength > count;
                if (shortened) stream.Seek(-count, SeekOrigin.End);
                var bytes = new byte[count];
                int offset = 0;
                while (offset < bytes.Length)
                {
                    token.ThrowIfCancellationRequested();
                    int read = stream.Read(bytes, offset, bytes.Length - offset);
                    if (read == 0) break;
                    offset += read;
                }
                string text = Encoding.UTF8.GetString(bytes, 0, offset);
                if (shortened) text = "[Журнал сокращён: показан конец файла; исходный размер " + originalLength + " байт.]\n" + text;
                // Malformed UTF-8 can expand during replacement decoding. Keep the final representation bounded too.
                if (Encoding.UTF8.GetByteCount(text) > maximumBytes)
                {
                    shortened = true;
                    int length = Math.Min(text.Length, maximumBytes / 3 - 100);
                    text = "[Журнал сокращён до допустимого размера.]\n" + text.Substring(text.Length - length);
                }
                return text;
            }
        }
    }

    /// <summary>Best-effort retention touches only application-created log filename families.</summary>
    internal static class DiagnosticLogRetention
    {
        internal const int MaximumFiles = 60;
        internal const long MaximumBytes = 16L * 1024 * 1024;
        private static readonly object gate = new object();

        internal static void Prune(string directory, string protectedPath)
        {
            try
            {
                lock (gate)
                {
                    if (!Directory.Exists(directory) || (File.GetAttributes(directory) & FileAttributes.ReparsePoint) != 0) return;
                    var logs = Directory.EnumerateFiles(directory).Where(DiagnosticSupportBundle.IsApplicationLog)
                        .Where(path => (File.GetAttributes(path) & FileAttributes.ReparsePoint) == 0)
                        .Select(path => new FileInfo(path))
                        .OrderByDescending(file => string.Equals(file.FullName, protectedPath, StringComparison.OrdinalIgnoreCase))
                        .ThenByDescending(file => file.LastWriteTimeUtc).ToList();
                    int kept = 0; long bytes = 0;
                    foreach (FileInfo file in logs)
                    {
                        bool preserve = string.Equals(file.FullName, protectedPath, StringComparison.OrdinalIgnoreCase);
                        bool expire = file.LastWriteTimeUtc < DateTime.UtcNow.AddDays(-30);
                        if (!preserve && (expire || kept >= MaximumFiles || bytes + file.Length > MaximumBytes))
                        { try { file.Delete(); } catch (IOException) { } catch (UnauthorizedAccessException) { } }
                        else { kept++; bytes += file.Length; }
                    }
                }
            }
            catch { /* Retention must never turn a successfully saved report into an application error. */ }
        }
    }
}
