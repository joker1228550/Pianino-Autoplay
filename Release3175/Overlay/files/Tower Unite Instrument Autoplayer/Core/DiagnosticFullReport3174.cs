using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // All strings are captured before background collection. No UI object or live
    // mutable playback/queue collection is accessed by the exporter.
    internal sealed class DiagnosticReportInput3174
    {
        internal string Description, CurrentReportJson, LastPlaybackJson, UiTraceJson, CurrentSongJson, SessionJson, QueueJson;
        internal string ActiveRecordingId;
        internal DateTime RequestedUtc = DateTime.UtcNow;
    }

    internal sealed class DiagnosticReportResult3174
    {
        internal string Path;
        internal int FileCount, UnavailableCount, AnalysisWarningCount, DuplicateLogCount;
        internal long UncompressedBytes;
        internal bool Complete { get { return UnavailableCount == 0; } }
    }

    internal sealed class DiagnosticReportEntry3174
    {
        public string Name { get; set; }
        public long Bytes { get; set; }
        public string Sha256 { get; set; }
        [ScriptIgnore] public string SnapshotPath { get; set; }
    }

    internal sealed class DiagnosticReportIssue3174
    {
        public string Name { get; set; }
        public string Reason { get; set; }
        public string State { get; set; }
    }

    internal sealed class DiagnosticReportDuplicate3175
    {
        public string Name { get; set; }
        public string IncludedAs { get; set; }
        public long Bytes { get; set; }
        public string Sha256 { get; set; }
    }

    /// <summary>
    /// One portable support archive, streamed through an owned local snapshot.
    /// No model weights, browser cookies, credentials or previous support ZIPs
    /// are collected. WAVs are paired only with the exact stored trace/hash.
    /// </summary>
    internal static class DiagnosticFullReport3174
    {
        internal const long MaximumBytes = 2L * 1024 * 1024 * 1024;
        internal const int MaximumFiles = 10000;
        private const long MaximumFileBytes = 512L * 1024 * 1024;
        private sealed class ReportLimitException : IOException
        { internal ReportLimitException() : base("Отчёт слишком велик: отдельный файл больше 512 МБ, общий объём больше 2 ГБ или более 10 000 файлов. Сохранённые данные не изменены.") { } }

        internal static DiagnosticReportResult3174 Save(WorkspaceStoragePaths paths, DiagnosticReportInput3174 input, CancellationToken token)
        {
            if (paths == null || input == null) throw new ArgumentNullException();
            token.ThrowIfCancellationRequested();
            string reports = Path.Combine(paths.Diagnostics, "reports");
            string staging = Path.Combine(paths.TemporaryCache, "diagnostic-report-" + Guid.NewGuid().ToString("N"));
            EnsureDirectory(reports); EnsureDirectory(staging);
            string destination = Path.Combine(reports, "Pianino_Diagnostics_" + DateTime.Now.ToString("yyyyMMdd_HHmmss", CultureInfo.InvariantCulture)
                + "_" + Guid.NewGuid().ToString("N").Substring(0, 8) + ".zip");
            string pending = destination + ".tmp";
            var collector = new Collector(staging, token);
            try
            {
                string description = (input.Description ?? "").Trim();
                if (description.Length > DiagnosticSupportBundle.MaximumDescriptionCharacters)
                    throw new ArgumentException("Описание проблемы слишком длинное.");
                collector.Text("problem.txt", description.Length == 0 ? "Описание проблемы не добавлено." : description);
                collector.Text("environment.json", Json(new { Version = typeof(Autoplayer).Assembly.GetName().Version.ToString(),
                    RequestedUtc = input.RequestedUtc.ToUniversalTime().ToString("O"), OperatingSystem = Environment.OSVersion.ToString(),
                    Runtime = Environment.Version.ToString(), Environment.Is64BitOperatingSystem, Environment.Is64BitProcess,
                    DataDirectory = paths.CommonProfile ?? paths.Settings, CacheDirectory = paths.CacheRoot }));
                collector.OptionalText("current-report.json", input.CurrentReportJson);
                collector.OptionalText("last-playback.json", input.LastPlaybackJson);
                collector.OptionalText("ui-trace.json", input.UiTraceJson);
                collector.OptionalText("current-song.json", input.CurrentSongJson);
                collector.OptionalText("session.json", input.SessionJson);
                collector.OptionalText("recognition/queue-live.json", input.QueueJson);
                collector.FileIfPresent(Path.Combine(paths.Settings, "storage-migration3174.json"), "storage/migration.json");

                var logRoots = new[] { Tuple.Create(paths.Logs, "logs"),
                    Tuple.Create(Path.Combine(paths.Application, "logs"), "logs/legacy") };
                var seenLogRoots = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (var pair in logRoots)
                {
                    if (!seenLogRoots.Add(Path.GetFullPath(pair.Item1))) continue;
                    collector.Files(pair.Item1, pair.Item2, name => DiagnosticSupportBundle.IsApplicationLog(name)
                        || string.Equals(name, DiagnosticErrorJournal.SummaryFileName, StringComparison.OrdinalIgnoreCase), deduplicateLogs: true);
                }

                var takeIds = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (string root in new[] { paths.GameAudioRecordings, Path.Combine(paths.Workspace, "game-audio-diagnostics") })
                    foreach (string directory in collector.Directories(root))
                    {
                        string id = Path.GetFileName(directory);
                        if (SongRecognitionSource3170.IsJobId(id) && takeIds.Add(id)) CollectTake(collector, directory, id, input.ActiveRecordingId);
                    }
                if (!string.IsNullOrEmpty(input.ActiveRecordingId) && !takeIds.Contains(input.ActiveRecordingId))
                    collector.Issue("recordings/" + input.ActiveRecordingId, "Запись звука ещё идёт. Готовый WAV появится после завершения записи.", "in-progress");

                collector.Text("storage/recognition-usage.json", Json(RecognitionStorage3175.Scan(paths, token)));
                collector.FileIfPresent(Path.Combine(paths.Recognition, "queue.json"), "recognition/queue.json");
                foreach (string directory in collector.Directories(Path.Combine(paths.Recognition, "results")))
                {
                    string id = Path.GetFileName(directory);
                    if (!SongRecognitionSource3170.IsJobId(id)) continue;
                    collector.Files(directory, "recognition/results/" + id,
                        name => name == "transcription.mid" || name == "studio.mid" || name == "recognition.json");
                }
                // Worker attempts and checkpoint summaries explain interrupted
                // analysis without copying multi-gigabyte models/downloaded media.
                foreach (string directory in collector.Directories(Path.Combine(paths.CacheProfile, "song-recognition")))
                {
                    string id = Path.GetFileName(directory);
                    if (!SongRecognitionSource3170.IsJobId(id)) continue;
                    collector.Files(directory, "recognition/progress/" + id,
                        name => name == "audio.complete.json" || name == "analysis.json" || name.EndsWith(".log", StringComparison.OrdinalIgnoreCase));
                    foreach (string attempt in collector.Directories(directory))
                    {
                        string name = Path.GetFileName(attempt);
                        if (name.StartsWith("attempt-", StringComparison.Ordinal))
                            collector.Files(attempt, "recognition/progress/" + id + "/" + name,
                                file => file == "analysis.json" || file == "request.json" || file.EndsWith(".log", StringComparison.OrdinalIgnoreCase));
                        else if (name == "inference-checkpoints")
                            collector.Files(attempt, "recognition/progress/" + id + "/checkpoints",
                                file => file.EndsWith(".json", StringComparison.OrdinalIgnoreCase));
                    }
                }
                collector.Files(paths.AnalysisReports, "analysis", name => SafeReportExtension(name));
                collector.Files(paths.Updates, "updates", name => name.EndsWith(".log", StringComparison.OrdinalIgnoreCase)
                    || name.StartsWith("error-", StringComparison.OrdinalIgnoreCase) && name.EndsWith(".txt", StringComparison.OrdinalIgnoreCase));
                foreach (string directory in collector.Directories(Path.Combine(paths.Updates, "helpers")))
                {
                    string id = Path.GetFileName(directory);
                    if (SongRecognitionSource3170.IsJobId(id))
                        collector.FileIfPresent(Path.Combine(directory, "update-result.log"), "updates/" + id + "/update-result.log");
                }

                string status = collector.Issues.Count == 0 ? "Все найденные готовые данные включены."
                    : "Некоторые данные ещё создаются или недоступны. Подробности перечислены ниже; приложение продолжает работу.";
                collector.Text("README.txt", "Pianino Studio — полный отчёт\n" + status
                    + "\n\nВ архиве: журналы, состояние студии, сохранённые записи звука и журнал отправленных нот, MIDI и результаты анализа."
                    + "\nДля разбора проблемы достаточно передать этот ZIP. Он сохранён локально; автоматической отправки нет."
                    + "\nДанные относятся к моменту сохранения. Работающая запись или анализ не останавливаются."
                    + "\nЗапись capture.wav соответствует размеру и SHA256 в take.json. Файл previous-heard.mid — результат предыдущей попытки, не текущего анализа."
                    + "\nСопоставление с распознанным звуком не является внутренним подтверждением игры о принятии клавиш."
                    + "\n\nСостояние файлов:\n" + (collector.Issues.Count == 0 ? "Недоступных файлов нет." : string.Join("\n", collector.Issues.Select(x => x.Name + ": " + x.Reason)))
                    + "\n\nСостояние анализа записей:\n" + (collector.AnalysisWarnings.Count == 0 ? "Незавершённых анализов среди сохранённых записей нет."
                        : "Состояния анализов перечислены отдельно от полноты сохранённых файлов:\n" + string.Join("\n", collector.AnalysisWarnings.Select(x => x.Name + ": " + x.Reason)))
                    + "\n\nТочные копии журналов:\n" + (collector.DuplicateLogs.Count == 0 ? "Повторяющихся копий нет."
                        : string.Join("\n", collector.DuplicateLogs.Select(x => x.Name + " — включён как " + x.IncludedAs)))
                    + "\n\nСостав:\n" + string.Join("\n", collector.Entries.Select(x => x.Name + " — " + x.Bytes + " байт")));
                collector.Text("package.json", Json(new { Schema = 1, Version = typeof(Autoplayer).Assembly.GetName().Version.ToString(3), CreatedUtc = DateTime.UtcNow.ToString("O"),
                    Complete = collector.Issues.Count == 0, Files = collector.Entries.ToArray(), Issues = collector.Issues.ToArray(),
                    AnalysisWarnings = collector.AnalysisWarnings.ToArray(), DuplicateLogs = collector.DuplicateLogs.ToArray() }));
                using (var output = new FileStream(pending, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
                {
                    using (var archive = new ZipArchive(output, ZipArchiveMode.Create, true))
                        foreach (var file in collector.Entries)
                        {
                            token.ThrowIfCancellationRequested();
                            var entry = archive.CreateEntry(file.Name, file.Name.EndsWith(".wav", StringComparison.OrdinalIgnoreCase)
                                ? CompressionLevel.Fastest : CompressionLevel.Optimal);
                            using (var source = new FileStream(file.SnapshotPath, FileMode.Open, FileAccess.Read, FileShare.Read))
                            using (var target = entry.Open()) Copy(source, target, token, null);
                        }
                    output.Flush(true);
                }
                token.ThrowIfCancellationRequested();
                File.Move(pending, destination);
                return new DiagnosticReportResult3174 { Path = destination, FileCount = collector.Entries.Count,
                    UnavailableCount = collector.Issues.Count, AnalysisWarningCount = collector.AnalysisWarnings.Count,
                    DuplicateLogCount = collector.DuplicateLogs.Count, UncompressedBytes = collector.Entries.Sum(x => x.Bytes) };
            }
            finally
            {
                try { if (File.Exists(pending)) File.Delete(pending); } catch { }
                collector.Dispose();
            }
        }

        private static void CollectTake(Collector collector, string directory, string id, string activeId)
        {
            string prefix = "recordings/" + id;
            try
            {
                string manifest = Path.Combine(directory, "take.json");
                if (!File.Exists(manifest))
                { collector.Issue(prefix, "Запись ещё не завершена: сведения о ней пока не сохранены.", "in-progress"); return; }
                byte[] bytes = ReadSmall(manifest, GameAudioDiagnosticStore3173.MaxTakeJsonBytes, collector.Token);
                collector.Bytes(prefix + "/take.json", bytes);
                var take = GameAudioDiagnosticStore3173.DeserializeSnapshot(Encoding.UTF8.GetString(bytes).TrimStart('\uFEFF'), id);
                if (id == activeId || take.AudioBytes < 44 || string.IsNullOrEmpty(take.AudioSha256))
                    collector.Issue(prefix + "/capture.wav", "Запись звука ещё идёт или не была завершена. Незавершённый WAV не выдаётся за готовую запись.", "in-progress");
                else
                {
                    var audio = collector.File(Path.Combine(directory, "capture.wav"), prefix + "/capture.wav");
                    if (audio != null && (audio.Bytes != take.AudioBytes || !string.Equals(audio.Sha256, take.AudioSha256, StringComparison.OrdinalIgnoreCase)))
                    {
                        collector.Rename(audio, prefix + "/unverified-capture.wav");
                        collector.Issue(prefix + "/capture.wav", "Звук не совпадает с размером или SHA256 сохранённого журнала. Он приложен отдельно как unverified-capture.wav.", "changed");
                    }
                }
                bool completed = take.State == "completed" && take.Playback != null && take.Playback.AudioEvidence != null;
                string heard = Path.Combine(directory, "heard.mid");
                if (completed && take.Playback.AudioEvidence.RecognizedNotes > 0)
                    collector.File(heard, prefix + "/heard.mid");
                else collector.FileIfPresent(heard, prefix + (completed ? "/heard.mid" : "/previous-heard.mid"));
                if (take.State == "analyzing" || take.State == "interrupted" || take.State == "failed")
                    collector.AnalysisWarning(prefix + "/analysis", take.State == "analyzing" ? "Анализ не завершён; сохранены запись, журнал и последний известный этап."
                        : "Анализ не завершён. Запись и текущие сведения сохранены: " + (take.Error ?? take.State), take.State);
            }
            catch (ReportLimitException) { throw; }
            catch (OperationCanceledException) { throw; }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException)
            { collector.Issue(prefix, "Не удалось собрать запись: " + error.Message, "unavailable"); }
        }

        private static bool SafeReportExtension(string name)
        { string extension = Path.GetExtension(name); return extension == ".json" || extension == ".txt" || extension == ".log" || extension == ".mid"; }
        internal static string Json(object value)
        { return new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024, RecursionLimit = 100 }.Serialize(value); }
        private static void EnsureDirectory(string path)
        {
            if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Папка отчёта не должна перенаправлять файлы за пределы папки данных.");
            Directory.CreateDirectory(path);
        }
        private static byte[] ReadSmall(string path, int limit, CancellationToken token)
        {
            if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Ссылка на внешнюю папку пропущена.");
            using (var source = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete))
            {
                if (source.Length > limit) throw new InvalidDataException("Сведения о записи слишком велики.");
                using (var target = new MemoryStream()) { Copy(source, target, token, null); return target.ToArray(); }
            }
        }
        private static void Copy(Stream source, Stream target, CancellationToken token, HashAlgorithm hash)
        {
            var buffer = new byte[65536]; int count;
            while ((count = source.Read(buffer, 0, buffer.Length)) != 0)
            { token.ThrowIfCancellationRequested(); target.Write(buffer, 0, count); if (hash != null) hash.TransformBlock(buffer, 0, count, buffer, 0); }
            if (hash != null) hash.TransformFinalBlock(new byte[0], 0, 0);
        }

        private sealed class Collector : IDisposable
        {
            private readonly string staging;
            internal readonly CancellationToken Token;
            internal readonly List<DiagnosticReportEntry3174> Entries = new List<DiagnosticReportEntry3174>();
            internal readonly List<DiagnosticReportIssue3174> Issues = new List<DiagnosticReportIssue3174>();
            internal readonly List<DiagnosticReportIssue3174> AnalysisWarnings = new List<DiagnosticReportIssue3174>();
            internal readonly List<DiagnosticReportDuplicate3175> DuplicateLogs = new List<DiagnosticReportDuplicate3175>();
            private readonly HashSet<string> names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            private readonly Dictionary<string, List<DiagnosticReportEntry3174>> logs = new Dictionary<string, List<DiagnosticReportEntry3174>>(StringComparer.OrdinalIgnoreCase);
            private long total;
            internal Collector(string directory, CancellationToken token) { staging = directory; Token = token; }
            internal void Issue(string name, string reason, string state)
            { Issues.Add(new DiagnosticReportIssue3174 { Name = name, Reason = reason, State = state }); }
            internal void AnalysisWarning(string name, string reason, string state)
            { AnalysisWarnings.Add(new DiagnosticReportIssue3174 { Name = name, Reason = reason, State = state }); }
            internal void OptionalText(string name, string value) { if (value != null) Text(name, value); }
            internal void Text(string name, string value) { Bytes(name, new UTF8Encoding(false).GetBytes(value ?? "")); }
            internal void Bytes(string name, byte[] bytes)
            { using (var source = new MemoryStream(bytes, false)) Stage(name, source); }
            internal void FileIfPresent(string path, string name) { if (System.IO.File.Exists(path)) File(path, name); }
            internal DiagnosticReportEntry3174 File(string path, string name)
            {
                Token.ThrowIfCancellationRequested();
                try
                {
                    if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Файл через ссылку на другую папку не включён.");
                    using (var source = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete))
                        return Stage(name, source);
                }
                catch (ReportLimitException) { throw; }
                catch (IOException error) { Issue(name, "Файл недоступен или ещё записывается: " + error.Message, "unavailable"); return null; }
                catch (UnauthorizedAccessException error) { Issue(name, "Нет доступа к файлу: " + error.Message, "unavailable"); return null; }
            }
            private DiagnosticReportEntry3174 Stage(string name, Stream source)
            {
                Token.ThrowIfCancellationRequested();
                if (name.StartsWith("/", StringComparison.Ordinal) || name.Contains("..") || name.Contains("\\") || name.Contains(":"))
                    throw new ArgumentException("Недопустимое имя файла в отчёте.");
                long length = source.Length;
                if (length > MaximumFileBytes || total + length > MaximumBytes || Entries.Count >= MaximumFiles) throw new ReportLimitException();
                if (!names.Add(name)) throw new IOException("Повторяющееся имя в отчёте: " + name);
                string snapshot = Path.Combine(staging, Guid.NewGuid().ToString("N") + ".snapshot");
                try
                {
                    string digest;
                    using (var hash = SHA256.Create())
                    using (var target = new FileStream(snapshot, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                    {
                        Copy(source, target, Token, hash);
                        if (target.Position != length) throw new IOException("Файл изменился во время сохранения отчёта.");
                        digest = BitConverter.ToString(hash.Hash).Replace("-", "").ToLowerInvariant();
                    }
                    var result = new DiagnosticReportEntry3174 { Name = name, Bytes = length, Sha256 = digest, SnapshotPath = snapshot };
                    Entries.Add(result); total += length; return result;
                }
                catch { names.Remove(name); try { System.IO.File.Delete(snapshot); } catch { } throw; }
            }
            internal void Rename(DiagnosticReportEntry3174 entry, string name)
            { if (!names.Add(name)) throw new IOException("Повторяющееся имя записи."); names.Remove(entry.Name); entry.Name = name; }
            internal string[] Directories(string path)
            {
                Token.ThrowIfCancellationRequested();
                if (!ReadableDirectory(path, Path.GetFileName(path))) return new string[0];
                try
                {
                    var values = Directory.EnumerateDirectories(path).Take(MaximumFiles + 1).ToArray();
                    if (values.Length > MaximumFiles) throw new ReportLimitException();
                    return values.OrderBy(x => x, StringComparer.Ordinal).ToArray();
                }
                catch (ReportLimitException) { throw; }
                catch (IOException error) { Issue(Path.GetFileName(path), error.Message, "unavailable"); return new string[0]; }
                catch (UnauthorizedAccessException error) { Issue(Path.GetFileName(path), error.Message, "unavailable"); return new string[0]; }
            }
            internal void Files(string directory, string prefix, Func<string, bool> predicate, bool deduplicateLogs = false)
            {
                Token.ThrowIfCancellationRequested();
                if (!ReadableDirectory(directory, prefix)) return;
                try
                {
                    var files = Directory.EnumerateFiles(directory).Where(x => predicate(Path.GetFileName(x))).Take(MaximumFiles + 1).ToArray();
                    if (files.Length > MaximumFiles) throw new ReportLimitException();
                    foreach (string path in files.OrderBy(x => x, StringComparer.Ordinal))
                    {
                        var entry = File(path, prefix + "/" + Path.GetFileName(path));
                        if (deduplicateLogs && entry != null) DeduplicateLog(entry);
                    }
                }
                catch (ReportLimitException) { throw; }
                catch (IOException error) { Issue(prefix, error.Message, "unavailable"); }
                catch (UnauthorizedAccessException error) { Issue(prefix, error.Message, "unavailable"); }
            }
            private void DeduplicateLog(DiagnosticReportEntry3174 entry)
            {
                // Compare committed snapshots, never mutable source logs. Equal
                // basenames with different bytes remain separate evidence.
                string name = entry.Name.Substring(entry.Name.LastIndexOf('/') + 1);
                List<DiagnosticReportEntry3174> previous;
                if (!logs.TryGetValue(name, out previous)) logs.Add(name, previous = new List<DiagnosticReportEntry3174>());
                var same = previous.FirstOrDefault(item => item.Bytes == entry.Bytes && item.Sha256 == entry.Sha256 && SameBytes(item, entry));
                if (same == null) { previous.Add(entry); return; }
                System.IO.File.Delete(entry.SnapshotPath);
                Entries.Remove(entry); names.Remove(entry.Name); total -= entry.Bytes;
                DuplicateLogs.Add(new DiagnosticReportDuplicate3175 { Name = entry.Name, IncludedAs = same.Name,
                    Bytes = entry.Bytes, Sha256 = entry.Sha256 });
            }
            private bool SameBytes(DiagnosticReportEntry3174 left, DiagnosticReportEntry3174 right)
            {
                using (var first = new FileStream(left.SnapshotPath, FileMode.Open, FileAccess.Read, FileShare.Read))
                using (var second = new FileStream(right.SnapshotPath, FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    var a = new byte[65536]; var b = new byte[65536]; int count;
                    while ((count = first.Read(a, 0, a.Length)) != 0)
                    {
                        Token.ThrowIfCancellationRequested(); int received = 0, read;
                        while (received < count && (read = second.Read(b, received, count - received)) != 0) received += read;
                        if (received != count) return false;
                        for (int index = 0; index < count; index++) if (a[index] != b[index]) return false;
                    }
                    return second.ReadByte() == -1;
                }
            }
            private bool ReadableDirectory(string path, string name)
            {
                try
                {
                    var attributes = System.IO.File.GetAttributes(path);
                    if ((attributes & FileAttributes.Directory) == 0) throw new IOException("Вместо папки обнаружен файл; данные не изменены.");
                    if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Внешняя папка по ссылке не включена.");
                    return true;
                }
                catch (FileNotFoundException) { return false; }
                catch (DirectoryNotFoundException) { return false; }
                catch (IOException error) { Issue(name, error.Message, "unavailable"); return false; }
                catch (UnauthorizedAccessException error) { Issue(name, error.Message, "unavailable"); return false; }
            }
            public void Dispose()
            {
                foreach (var entry in Entries) try { System.IO.File.Delete(entry.SnapshotPath); } catch { }
                try { Directory.Delete(staging, false); } catch { }
            }
        }
    }
}
