using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Melanchall.DryWetMidi.Core;
using Melanchall.DryWetMidi.Interaction;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class RecognitionStorageGroup3175
    {
        public string Id { get; set; }
        public string Name { get; set; }
        public long Bytes { get; set; }
        public int Files { get; set; }
        public long CleanableBytes { get; set; }
        public bool Incomplete { get; set; }
        public int SkippedEntries { get; set; }
    }
    internal sealed class RecognitionStorageJob3175
    {
        public string Id { get; set; }
        public string State { get; set; }
        public long Bytes { get; set; }
        public int Files { get; set; }
        public long CleanableBytes { get; set; }
        public string Reason { get; set; }
    }
    internal sealed class RecognitionStorageSnapshot3175
    {
        public int Schema { get; set; } = 1;
        public string CapturedUtc { get; set; }
        // Logical file lengths, not physical allocation or a promise of free disk space.
        public bool LogicalFileBytes { get; set; } = true;
        public long TotalBytes { get; set; }
        public long CleanableBytes { get; set; }
        public int Files { get; set; }
        public bool Complete { get; set; } = true;
        public List<RecognitionStorageGroup3175> Groups { get; set; } = new List<RecognitionStorageGroup3175>();
        public List<RecognitionStorageJob3175> Jobs { get; set; } = new List<RecognitionStorageJob3175>();
        public int OmittedJobs { get; set; }
        public List<string> Warnings { get; set; } = new List<string>();
    }
    internal sealed class RecognitionStorageCleanup3175
    {
        public long BytesFreed { get; set; }
        public int FilesDeleted { get; set; }
        public int JobsCleaned { get; set; }
        public int JobsSkipped { get; set; }
        public bool Cancelled { get; set; }
        public bool LogicalFileBytes { get; set; } = true;
        public List<string> Errors { get; set; } = new List<string>();
        public List<string> Warnings { get; set; } = new List<string>();
    }

    /// <summary>
    /// Measures reusable components separately from individual task data. Only
    /// known scratch files of a verified completed task may be removed. Saved
    /// MIDI, recordings, current models and resumable jobs are never targets.
    /// Exact redundant runtime files are classified by the separate 3176 policy.
    /// </summary>
    internal static class RecognitionStorage3175
    {
        internal const string CompletedCacheId = "recognition-completed-cache";
        private const int MaximumEntries = 250000, MaximumJobs = 512, MaximumJobDetails = 128, MaximumWarnings = 32;
        private const int MaximumJsonBytes = 8 * 1024 * 1024, MaximumMidiBytes = 32 * 1024 * 1024;
        private static readonly Regex AttemptName = new Regex(@"^attempt-[0-9a-f]{32}$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        private static readonly Regex ChunkName = new Regex(@"^(?:chunk-[0-9]{6}\.pchk|state\.json|\.checkpoint-[A-Za-z0-9_-]+\.tmp)$", RegexOptions.CultureInvariant);
        private static readonly Regex WorkerTemporary = new Regex(@"^pianino-(?:dettato|recognition)-[A-Za-z0-9_-]{1,80}$", RegexOptions.CultureInvariant);
        private static readonly Regex AtomicTemporary = new Regex(@"^\.recognition-[A-Za-z0-9_-]+\.tmp$", RegexOptions.CultureInvariant);

        internal static Task<RecognitionStorageSnapshot3175> ScanAsync(WorkspaceStoragePaths paths, CancellationToken token = default(CancellationToken))
        { return Task.Run(() => Scan(paths, token), token); }
        internal static Task<RecognitionStorageCleanup3175> CleanAsync(WorkspaceStoragePaths paths, CancellationToken token = default(CancellationToken))
        { return Task.Run(() => Clean(paths, token)); }

        internal static RecognitionStorageSnapshot3175 Scan(WorkspaceStoragePaths paths, CancellationToken token = default(CancellationToken))
        {
            var roots = new Roots(paths); token.ThrowIfCancellationRequested();
            var report = new RecognitionStorageSnapshot3175 { CapturedUtc = DateTime.UtcNow.ToString("O", CultureInfo.InvariantCulture) };
            var groups = new Dictionary<string, RecognitionStorageGroup3175>(StringComparer.Ordinal);
            foreach (var pair in new[] {
                new[] { "recognition-shared-models", "Общие модели распознавания" },
                new[] { "recognition-shared-runtime", "Общие компоненты распознавания" },
                new[] { "recognition-results", "Готовые MIDI и отчёты распознавания" },
                new[] { "recognition-recordings", "Записи звуковых проверок" },
                new[] { "recognition-resumable-cache", "Данные продолжения незавершённого анализа" },
                new[] { CompletedCacheId, "Проверенные остатки завершённого анализа" },
                new[] { RecognitionRuntimeMaintenance3176.CategoryId, "Лишние файлы распознавания" },
                new[] { "recognition-reusable-cache", "Общий служебный кэш распознавания" },
                new[] { "recognition-protected", "Другие защищённые данные распознавания" } })
            {
                var group = new RecognitionStorageGroup3175 { Id = pair[0], Name = pair[1] };
                groups.Add(group.Id, group); report.Groups.Add(group);
            }
            var budget = new Budget(); var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            Action<string, long, string> add = (file, length, id) =>
            {
                if (!seen.Add(file)) return;
                var group = groups[id]; group.Bytes = checked(group.Bytes + length); group.Files++;
            };
            Action<string, string> incomplete = (id, reason) =>
            {
                var group = groups[id]; group.Incomplete = true; group.SkippedEntries++; report.Complete = false; Warn(report.Warnings, reason);
            };
            var runtimeFiles = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            try
            {
                var runtimePlan = RecognitionRuntimeMaintenance3176.Inspect(paths, token);
                foreach (var file in runtimePlan.Files) runtimeFiles.Add(file.Path);
            }
            catch (Exception error) when (FileError(error))
            { Warn(report.Warnings, "Проверка старых компонентов не завершена; они сохранены."); }
            Walk(roots.Recognition, budget, token, (file, size) =>
                {
                    bool cleanable = runtimeFiles.Contains(file);
                    add(file, size, cleanable ? RecognitionRuntimeMaintenance3176.CategoryId : RecognitionGroup(roots.Recognition, file));
                    if (cleanable) groups[RecognitionRuntimeMaintenance3176.CategoryId].CleanableBytes += size;
                },
                directory => { }, reason => incomplete("recognition-protected", reason));
            Walk(roots.Recordings, budget, token, (file, size) => add(file, size, "recognition-recordings"),
                directory => { }, reason => incomplete("recognition-recordings", reason));
            Walk(roots.WorkerCache, budget, token, (file, size) => add(file, size, "recognition-reusable-cache"),
                directory => { }, reason => incomplete("recognition-reusable-cache", reason));

            QueueSnapshot queue = ReadQueue(roots, token);
            if (queue.Error != null) Warn(report.Warnings, queue.Error);
            int inspected = 0;
            foreach (string entry in Entries(roots.Cache, budget, token, reason => incomplete("recognition-protected", reason)))
            {
                token.ThrowIfCancellationRequested();
                FileAttributes attributes;
                if (!Attributes(entry, out attributes, reason => incomplete("recognition-protected", reason))) continue;
                if ((attributes & FileAttributes.ReparsePoint) != 0)
                { incomplete("recognition-protected", "Ссылка в кэше распознавания сохранена без обхода."); continue; }
                string id = Path.GetFileName(entry);
                if ((attributes & FileAttributes.Directory) == 0)
                {
                    TrySize(entry, size => add(entry, size, "recognition-protected"), reason => incomplete("recognition-protected", reason)); continue;
                }
                if (!SongRecognitionSource3170.IsJobId(id) || ++inspected > MaximumJobs)
                {
                    if (inspected > MaximumJobs) incomplete("recognition-protected", "Достигнут предел подробной проверки задач; остальные данные сохранены.");
                    Walk(entry, budget, token, (file, size) => add(file, size, "recognition-protected"), directory => { },
                        reason => incomplete("recognition-protected", reason)); continue;
                }
                var tree = InspectCache(entry, budget, token);
                string state, completionReason; bool resumable;
                using (var proof = VerifyCompleted(roots, queue, id, false, token, out state, out completionReason, out resumable))
                {
                    bool eligible = proof != null && tree.Complete && OwnedScratch(tree, proof, token)
                        && !ContainsProtectedSource(roots, queue, entry);
                    string groupId = eligible ? CompletedCacheId : resumable ? "recognition-resumable-cache" : "recognition-protected";
                    if (proof != null && !eligible) completionReason = "Есть неизвестные, связанные или недоступные файлы; вся папка задачи сохранена.";
                    foreach (var file in tree.Files) add(file.Path, file.Bytes, groupId);
                    if (!tree.Complete) incomplete(groupId, "Размер кэша одной из задач прочитан не полностью; очистка этой задачи запрещена.");
                    long bytes = tree.Files.Sum(file => file.Bytes);
                    if (eligible) groups[CompletedCacheId].CleanableBytes += bytes;
                    if (report.Jobs.Count < MaximumJobDetails)
                        report.Jobs.Add(new RecognitionStorageJob3175 { Id = id, State = state, Bytes = bytes, Files = tree.Files.Count,
                            CleanableBytes = eligible ? bytes : 0, Reason = completionReason });
                    else report.OmittedJobs++;
                }
            }
            report.TotalBytes = report.Groups.Sum(group => group.Bytes); report.Files = report.Groups.Sum(group => group.Files);
            report.CleanableBytes = report.Groups.Sum(group => group.CleanableBytes);
            return report;
        }

        internal static RecognitionStorageCleanup3175 Clean(WorkspaceStoragePaths paths, CancellationToken token = default(CancellationToken))
        { return Clean(paths, token, file => File.Delete(LongPathFileSystem312.ForIo(file))); }

        // The injected operation is used by synthetic I/O-failure tests. The
        // application always uses the two-argument overload above.
        internal static RecognitionStorageCleanup3175 Clean(WorkspaceStoragePaths paths, CancellationToken token, Action<string> deleteFile)
        {
            if (deleteFile == null) throw new ArgumentNullException(nameof(deleteFile));
            var roots = new Roots(paths); var result = new RecognitionStorageCleanup3175();
            try
            {
                token.ThrowIfCancellationRequested(); var budget = new Budget();
                var candidates = Entries(roots.Cache, budget, token, message => Warn(result.Errors, message))
                    .Where(path => SongRecognitionSource3170.IsJobId(Path.GetFileName(path))).Take(MaximumJobs + 1).ToArray();
                if (candidates.Length > MaximumJobs) Warn(result.Warnings, "Проверены первые " + MaximumJobs + " задач; остальные сохранены.");
                foreach (string directory in candidates.Take(MaximumJobs))
                {
                    token.ThrowIfCancellationRequested();
                    IDisposable lease; string busy;
                    if (!ApplicationCacheStorage311.TryAcquireCleanupLease(roots.Cache, out lease, out busy))
                    { result.JobsSkipped++; Warn(result.Warnings, "Распознавание или его кэш сейчас используются; задача сохранена."); continue; }
                    using (lease)
                    {
                        string id = Path.GetFileName(directory), state, reason; bool resumable;
                        QueueSnapshot queue = ReadQueue(roots, token);
                        using (var proof = VerifyCompleted(roots, queue, id, true, token, out state, out reason, out resumable))
                        {
                            if (proof == null || ContainsProtectedSource(roots, queue, directory))
                            { result.JobsSkipped++; Warn(result.Warnings, reason ?? "Задача сохранена: источник или состояние не позволяют очистку."); continue; }
                            var tree = InspectCache(directory, budget, token);
                            if (!tree.Complete || !OwnedScratch(tree, proof, token) || !StateStillMatches(proof, token))
                            { result.JobsSkipped++; Warn(result.Warnings, "Задача сохранена: данные, состояние или состав временной папки изменились."); continue; }
                            bool complete = true;
                            foreach (var file in tree.Files.OrderBy(file => file.Path, StringComparer.Ordinal))
                            {
                                token.ThrowIfCancellationRequested();
                                try
                                {
                                    // Recheck links and file identity at the I/O boundary;
                                    // never follow a replacement into a protected tree.
                                    if (ApplicationCacheStorage311.HasReparseAncestor(file.Path)) throw new IOException("Файл стал ссылкой.");
                                    var info = new FileInfo(LongPathFileSystem312.ForIo(file.Path));
                                    if (!info.Exists || info.Length != file.Bytes || info.LastWriteTimeUtc != file.ModifiedUtc)
                                        throw new IOException("Временный файл изменился после проверки.");
                                    deleteFile(file.Path);
                                    if (File.Exists(LongPathFileSystem312.ForIo(file.Path))) throw new IOException("Файл остался после удаления.");
                                    result.BytesFreed = checked(result.BytesFreed + file.Bytes); result.FilesDeleted++;
                                }
                                catch (Exception error) when (FileError(error))
                                { complete = false; Warn(result.Errors, "Часть временных файлов задачи сохранена: " + SafeError(error)); }
                            }
                            foreach (string child in tree.Directories.OrderByDescending(path => path.Length))
                            {
                                token.ThrowIfCancellationRequested();
                                try
                                {
                                    if (ApplicationCacheStorage311.HasReparseAncestor(child)) throw new IOException("Папка стала ссылкой.");
                                    Directory.Delete(LongPathFileSystem312.ForIo(child), false);
                                }
                                catch (Exception error) when (FileError(error))
                                { complete = false; Warn(result.Errors, "Временная папка удалена не полностью: " + SafeError(error)); }
                            }
                            if (complete && !Directory.Exists(LongPathFileSystem312.ForIo(directory))) result.JobsCleaned++;
                            else result.JobsSkipped++;
                        }
                    }
                }
            }
            catch (OperationCanceledException) { result.Cancelled = true; }
            catch (Exception error) when (FileError(error)) { Warn(result.Errors, "Очистка остановлена; оставшиеся данные сохранены: " + SafeError(error)); }
            return result;
        }

        private sealed class Roots
        {
            internal readonly string Recognition, Recordings, Cache, WorkerCache, Originals, Exports;
            internal Roots(WorkspaceStoragePaths paths)
            {
                if (paths == null || string.IsNullOrWhiteSpace(paths.Application) || string.IsNullOrWhiteSpace(paths.Settings)
                    || string.IsNullOrWhiteSpace(paths.Playlist)) throw new ArgumentException("Не определены папки данных приложения.");
                Recognition = Full(paths.Recognition); Recordings = Full(paths.GameAudioRecordings);
                Cache = Full(Path.Combine(paths.CacheProfile, "song-recognition")); WorkerCache = Full(Path.Combine(paths.CacheProfile, "worker-environment"));
                Originals = Full(paths.Originals); Exports = Full(paths.Exports);
                if (!Below(Full(Path.Combine(paths.Application, "Cache", "profiles")), Cache))
                    throw new InvalidDataException("Кэш распознавания находится вне папки приложения.");
            }
        }
        private sealed class Budget { internal int Entries; }
        private sealed class CacheFile { internal string Path, Relative; internal long Bytes; internal DateTime ModifiedUtc; }
        private sealed class CacheTree
        {
            internal readonly List<CacheFile> Files = new List<CacheFile>();
            internal readonly List<string> Directories = new List<string>();
            internal string Root; internal bool Complete = true;
        }
        private sealed class QueueSnapshot
        {
            internal readonly Dictionary<string, SongRecognitionJob3170> Jobs = new Dictionary<string, SongRecognitionJob3170>(StringComparer.OrdinalIgnoreCase);
            internal string Error, Path, Hash;
        }
        private sealed class CompletionProof : IDisposable
        {
            internal string MidiHash, PianoHash, StatePath, StateHash;
            internal int StateMaximumBytes = MaximumJsonBytes;
            internal readonly List<FileStream> Handles = new List<FileStream>();
            public void Dispose() { foreach (var handle in Handles) handle.Dispose(); Handles.Clear(); }
        }

        private static QueueSnapshot ReadQueue(Roots roots, CancellationToken token)
        {
            var result = new QueueSnapshot { Path = Path.Combine(roots.Recognition, "queue.json") };
            try
            {
                byte[] bytes = ReadBytes(result.Path, 4 * 1024 * 1024, token, null, true);
                if (bytes == null)
                {
                    // A backup does not prove the current state. Do not resurrect
                    // a Ready entry over a damaged or missing queued snapshot.
                    if (Exists(Path.Combine(roots.Recognition, "queue.json.bak"))) result.Error = "Текущее состояние очереди отсутствует; данные задач сохранены.";
                    return result;
                }
                var data = Json(4 * 1024 * 1024).Deserialize<SongRecognitionQueueData3170>(Encoding.UTF8.GetString(bytes));
                if (data == null || data.Version != 1 || data.Jobs == null || data.Jobs.Count > 128) throw new InvalidDataException();
                foreach (var job in data.Jobs)
                {
                    token.ThrowIfCancellationRequested();
                    if (job == null || !SongRecognitionSource3170.IsJobId(job.Id) || result.Jobs.ContainsKey(job.Id)
                        || !Enum.IsDefined(typeof(SongRecognitionState3170), job.State) || job.NoteCount < 0 || job.NoteCount > 2000000
                        || job.Options == null || !SongRecognitionEngines3171.IsSupported(job.Options.AnalysisEngine)
                        || string.IsNullOrEmpty(job.SourceUrl) || job.SourceUrl.Length > 4096) throw new InvalidDataException();
                    job.Options.Validate(); result.Jobs.Add(job.Id, job);
                }
                result.Hash = Hash(bytes);
            }
            catch (Exception error) when (FileError(error) || JsonError(error))
            { result.Jobs.Clear(); result.Error = "Состояние очереди не подтверждено; кэш задач сохранён."; }
            return result;
        }

        private static CompletionProof VerifyCompleted(Roots roots, QueueSnapshot queue, string id, bool holdFiles, CancellationToken token,
            out string state, out string reason, out bool resumable)
        {
            state = "unknown"; reason = "Нет подтверждённого завершённого результата; кэш сохранён."; resumable = false;
            if (queue.Error != null) { reason = queue.Error; return null; }
            var proof = new CompletionProof(); bool verified = false;
            try
            {
                SongRecognitionJob3170 job; queue.Jobs.TryGetValue(id, out job);
                string takePath = Path.Combine(roots.Recordings, id, "take.json");
                byte[] takeBytes = ReadBytes(takePath, GameAudioDiagnosticStore3173.MaxTakeJsonBytes, token, null, true);
                GameAudioTake3173 take = takeBytes == null ? null : GameAudioDiagnosticStore3173.DeserializeSnapshot(Encoding.UTF8.GetString(takeBytes), id);
                if (job != null)
                {
                    state = job.State.ToString(); resumable = job.State == SongRecognitionState3170.Queued
                        || SongRecognitionQueue3170.IsRunning(job.State) || job.State == SongRecognitionState3170.Failed || job.State == SongRecognitionState3170.Interrupted;
                    if (job.State != SongRecognitionState3170.Ready || !job.CompletedUtc.HasValue || job.NoteCount <= 0)
                    { reason = "Задача не имеет подтверждённого готового MIDI; данные продолжения сохранены."; return null; }
                    if (take != null) { reason = "Идентификатор одновременно относится к разным видам задач; данные сохранены."; return null; }
                    proof.StatePath = queue.Path; proof.StateHash = queue.Hash; proof.StateMaximumBytes = 4 * 1024 * 1024;
                }
                else if (take != null)
                {
                    state = take.State; resumable = new[] { "captured", "analyzing", "failed", "interrupted" }.Contains(take.State);
                    var evidence = take.Playback == null ? null : take.Playback.AudioEvidence;
                    if (take.State != "completed" || take.Capture == null || evidence == null || evidence.Schema != 1
                        || evidence.Capture == null || evidence.RecognizedNotes <= 0 || take.AudioBytes < 44
                        || take.AudioBytes > 128 * 1024 * 1024 || !OriginalMidiArchive.IsValidHash(take.AudioSha256))
                    { reason = "Звуковая проверка не завершена или её результат не подтверждён; данные продолжения сохранены."; return null; }
                    string wave = Path.Combine(roots.Recordings, id, "capture.wav");
                    if (HashFile(wave, 128 * 1024 * 1024, token, holdFiles ? proof : null, take.AudioBytes) != take.AudioSha256)
                        throw new InvalidDataException("Запись изменилась.");
                    proof.StatePath = takePath; proof.StateHash = Hash(takeBytes); proof.StateMaximumBytes = GameAudioDiagnosticStore3173.MaxTakeJsonBytes;
                }
                else return null;

                string resultRoot = Path.Combine(roots.Recognition, "results", id);
                var metadata = Dictionary(ReadBytes(Path.Combine(resultRoot, "recognition.json"), MaximumJsonBytes, token, holdFiles ? proof : null));
                var analysis = Object(metadata, "analysis");
                string engine = Text(metadata, "analysisEngine"), expectedEngine = job == null ? take.AnalysisEngine : job.Options.AnalysisEngine;
                string source = Text(metadata, "source"), expectedSource = job == null ? Path.Combine(roots.Recordings, id, "capture.wav") : job.SourceUrl;
                if (Text(analysis, "status") != "completed" || engine != expectedEngine || !SameSource(source, expectedSource)) throw new InvalidDataException("Результат относится к другому анализу.");
                if (job != null && (Number(metadata, "startSeconds", -1) != job.Options.StartSeconds
                    || NullableNumber(metadata, "endSeconds") != job.Options.EndSeconds
                    || Boolean(metadata, "suppressQuietTailOnsets", true) != job.Options.SuppressQuietTailOnsets))
                    throw new InvalidDataException("Параметры готового результата отличаются.");
                int count = ExactInt(analysis, "noteCount");
                if (count <= 0 || count > 2000000 || (job != null && count != job.NoteCount)) throw new InvalidDataException("Число нот не совпало.");
                proof.MidiHash = Text(metadata, "midiSha256");
                ValidateMidi(Path.Combine(resultRoot, "transcription.mid"), proof.MidiHash, count, token, holdFiles ? proof : null);
                bool projection = Boolean(metadata, "usesPianoProjection", false);
                if (job != null && projection != job.UsesPianoProjection) throw new InvalidDataException("Не подтверждена партия для Студии.");
                if (projection)
                {
                    proof.PianoHash = Text(metadata, "studioMidiSha256");
                    ValidateMidi(Path.Combine(resultRoot, "studio.mid"), proof.PianoHash, ExactInt(metadata, "studioNoteCount"), token, holdFiles ? proof : null);
                }
                if (take != null && HashFile(Path.Combine(roots.Recordings, id, "heard.mid"), MaximumMidiBytes, token, holdFiles ? proof : null) != proof.MidiHash)
                    throw new InvalidDataException("MIDI звуковой проверки не совпал с результатом.");
                reason = "Готовый MIDI и состояние подтверждены; удаляются только временные копии и промежуточные файлы этой задачи.";
                verified = true;
                return proof;
            }
            catch (Exception error) when (FileError(error) || JsonError(error) || error is Melanchall.DryWetMidi.Common.MidiException)
            { reason = "Готовый результат отсутствует, повреждён или недоступен; промежуточные данные сохранены."; return null; }
            finally
            {
                // A successful proof keeps its read handles until deletion ends.
                if (!verified) proof.Dispose();
            }
        }

        private static bool StateStillMatches(CompletionProof proof, CancellationToken token)
        {
            try { return Hash(ReadBytes(proof.StatePath, proof.StateMaximumBytes, token, null)) == proof.StateHash; }
            catch (Exception error) when (FileError(error) || JsonError(error)) { return false; }
        }
        private static bool ContainsProtectedSource(Roots roots, QueueSnapshot queue, string directory)
        {
            foreach (string protectedRoot in new[] { roots.Recognition, roots.Recordings, roots.Originals, roots.Exports })
                if (Same(directory, protectedRoot) || Below(directory, protectedRoot) || Below(protectedRoot, directory)) return true;
            foreach (var job in queue.Jobs.Values)
            {
                if (SongRecognitionSource3170.IsYouTube(job.SourceUrl)) continue;
                try { if (Same(directory, Full(job.SourceUrl)) || Below(directory, Full(job.SourceUrl))) return true; }
                catch (Exception error) when (FileError(error) || JsonError(error)) { return true; }
            }
            return false;
        }

        private static CacheTree InspectCache(string directory, Budget budget, CancellationToken token)
        {
            var tree = new CacheTree { Root = directory };
            Walk(directory, budget, token, (file, size) => tree.Files.Add(new CacheFile { Path = file,
                Relative = Relative(directory, file), Bytes = size, ModifiedUtc = File.GetLastWriteTimeUtc(LongPathFileSystem312.ForIo(file)) }),
                child => tree.Directories.Add(child), reason => tree.Complete = false);
            return tree;
        }
        private static bool OwnedScratch(CacheTree tree, CompletionProof proof, CancellationToken token)
        {
            foreach (string directory in tree.Directories)
            {
                string rel = Relative(tree.Root, directory); if (rel.Length == 0) continue;
                var parts = rel.Split('/');
                if (parts.Length == 1 && (parts[0] == "inference-checkpoints" || AttemptName.IsMatch(parts[0]))) continue;
                if (parts.Length == 2 && AttemptName.IsMatch(parts[0]) && WorkerTemporary.IsMatch(parts[1])) continue;
                return false;
            }
            foreach (var file in tree.Files)
            {
                token.ThrowIfCancellationRequested(); var parts = file.Relative.Split('/'); string name = parts[parts.Length - 1];
                if (parts.Length == 1 && (name == "audio.complete.json" || name == "source.info.json" || SourceScratch(name))) continue;
                if (parts.Length == 2 && parts[0] == "inference-checkpoints" && ChunkName.IsMatch(name)) continue;
                if (parts.Length == 2 && AttemptName.IsMatch(parts[0]))
                {
                    if (name == "request.json" || name == "analysis.json" || name == "cancel.request" || AtomicTemporary.IsMatch(name)
                        || (name.StartsWith("input.", StringComparison.Ordinal) && SongRecognitionSource3170.IsAudioFile(name))) continue;
                    string hash = name == "recognized.mid" ? proof.MidiHash : name == "studio.mid" ? proof.PianoHash : null;
                    if (hash != null)
                    {
                        try { if (HashFile(file.Path, MaximumMidiBytes, token, null) == hash) continue; }
                        catch (Exception error) when (FileError(error)) { }
                    }
                    return false;
                }
                if (parts.Length == 3 && AttemptName.IsMatch(parts[0]) && WorkerTemporary.IsMatch(parts[1])
                    && (name == "audio.f32" || name == "notes.f32" || name == "onsets.f32")) continue;
                return false;
            }
            return true;
        }
        private static bool SourceScratch(string name)
        {
            if (!name.StartsWith("source.", StringComparison.Ordinal)) return false;
            string value = name;
            if (value.EndsWith(".part", StringComparison.Ordinal)) value = value.Substring(0, value.Length - 5);
            if (value.EndsWith(".ytdl", StringComparison.Ordinal)) value = value.Substring(0, value.Length - 5);
            return value.Count(ch => ch == '.') == 1 && SongRecognitionSource3170.IsAudioFile(value);
        }
        private static string RecognitionGroup(string root, string file)
        {
            var parts = Relative(root, file).Split('/');
            if (parts.Length >= 3 && parts[0] == "runtime" && !parts[1].StartsWith("install-", StringComparison.Ordinal)
                && !parts[1].StartsWith("incomplete-", StringComparison.Ordinal))
                return parts.Length >= 4 && parts[2] == "models" ? "recognition-shared-models" : "recognition-shared-runtime";
            if (parts.Length == 3 && parts[0] == "results" && SongRecognitionSource3170.IsJobId(parts[1])
                && (parts[2] == "transcription.mid" || parts[2] == "studio.mid" || parts[2] == "recognition.json")) return "recognition-results";
            return "recognition-protected";
        }

        private static void Walk(string root, Budget budget, CancellationToken token, Action<string, long> file,
            Action<string> directory, Action<string> error)
        {
            var pending = new Stack<KeyValuePair<string, int>>(); pending.Push(new KeyValuePair<string, int>(root, 0));
            while (pending.Count != 0)
            {
                token.ThrowIfCancellationRequested(); var item = pending.Pop();
                try
                {
                    FileAttributes attributes;
                    if (!ApplicationCacheStorage311.TryGetAttributes(item.Key, out attributes)) continue;
                    if ((attributes & FileAttributes.ReparsePoint) != 0 || ApplicationCacheStorage311.HasReparseAncestor(item.Key))
                    { error("Ссылка в данных распознавания сохранена без обхода."); continue; }
                    if ((attributes & FileAttributes.Directory) == 0) { TrySize(item.Key, size => file(item.Key, size), error); continue; }
                    directory(item.Key);
                    if (item.Value >= 48) { error("Достигнут предел глубины обхода; оставшиеся данные сохранены."); continue; }
                    foreach (string child in Entries(item.Key, budget, token, error))
                    {
                        if (!Attributes(child, out attributes, error)) continue;
                        if ((attributes & FileAttributes.ReparsePoint) != 0) { error("Ссылка в данных распознавания сохранена без обхода."); continue; }
                        if ((attributes & FileAttributes.Directory) != 0) pending.Push(new KeyValuePair<string, int>(child, item.Value + 1));
                        else TrySize(child, size => file(child, size), error);
                    }
                }
                catch (Exception exception) when (FileError(exception)) { error("Часть данных распознавания недоступна для измерения."); }
            }
        }
        private static string[] Entries(string directory, Budget budget, CancellationToken token, Action<string> error)
        {
            try
            {
                if (ApplicationCacheStorage311.HasReparseAncestor(directory)) { error("Ссылка не обходится."); return new string[0]; }
                FileAttributes attributes;
                if (!ApplicationCacheStorage311.TryGetAttributes(directory, out attributes)) return new string[0];
                if ((attributes & FileAttributes.Directory) == 0) { error("Вместо папки найден файл; он сохранён."); return new string[0]; }
                var result = new List<string>();
                foreach (string path in LongPathFileSystem312.EnumerateFileSystemEntries(directory))
                {
                    token.ThrowIfCancellationRequested();
                    if (++budget.Entries > MaximumEntries) { error("Достигнут предел обхода; размер неполный, оставшиеся данные сохранены."); break; }
                    result.Add(Full(path));
                }
                return result.ToArray();
            }
            catch (Exception exception) when (FileError(exception)) { error("Папка распознавания недоступна для измерения."); return new string[0]; }
        }
        private static bool Attributes(string path, out FileAttributes attributes, Action<string> error)
        {
            try { return ApplicationCacheStorage311.TryGetAttributes(path, out attributes); }
            catch (Exception exception) when (FileError(exception)) { attributes = 0; error("Свойства файла недоступны; он сохранён."); return false; }
        }
        private static void TrySize(string path, Action<long> measured, Action<string> error)
        {
            try { measured(new FileInfo(LongPathFileSystem312.ForIo(path)).Length); }
            catch (Exception exception) when (FileError(exception)) { error("Размер файла недоступен; он сохранён."); }
        }
        private static void ValidateMidi(string path, string expectedHash, int expectedCount, CancellationToken token, CompletionProof proof)
        {
            if (!OriginalMidiArchive.IsValidHash(expectedHash) || expectedCount <= 0) throw new InvalidDataException("Нет контрольной суммы MIDI.");
            byte[] bytes = ReadBytes(path, MaximumMidiBytes, token, proof);
            if (bytes.Length < 14 || Hash(bytes) != expectedHash) throw new InvalidDataException("MIDI изменён.");
            using (var stream = new MemoryStream(bytes, false))
            {
                var midi = MidiFile.Read(stream); int count = 0;
                if (midi.OriginalFormat == MidiFileFormat.MultiSequence) throw new InvalidDataException("Не поддерживается независимая временная шкала.");
                foreach (var track in midi.GetTrackChunks()) foreach (var note in track.GetNotes())
                { token.ThrowIfCancellationRequested(); if (++count > 2000000) throw new InvalidDataException("Слишком много нот."); }
                if (count != expectedCount) throw new InvalidDataException("Содержимое MIDI не соответствует отчёту.");
            }
        }
        private static byte[] ReadBytes(string path, int maximum, CancellationToken token, CompletionProof proof, bool optional = false)
        {
            token.ThrowIfCancellationRequested();
            if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Ссылки не читаются.");
            if (optional && !Exists(path)) return null;
            FileStream file = new FileStream(LongPathFileSystem312.ForIo(path), FileMode.Open, FileAccess.Read,
                proof == null ? FileShare.Read | FileShare.Delete : FileShare.Read);
            try
            {
                if (file.Length <= 0 || file.Length > maximum) throw new InvalidDataException("Недопустимый размер файла.");
                byte[] data = new byte[checked((int)file.Length)]; int read = 0;
                while (read < data.Length)
                { token.ThrowIfCancellationRequested(); int size = file.Read(data, read, Math.Min(65536, data.Length - read)); if (size == 0) throw new EndOfStreamException(); read += size; }
                if (file.ReadByte() != -1) throw new InvalidDataException("Размер файла изменился.");
                if (proof != null) { proof.Handles.Add(file); file = null; }
                return data;
            }
            finally { file?.Dispose(); }
        }
        private static string HashFile(string path, int maximum, CancellationToken token, CompletionProof proof, long? length = null)
        {
            if (ApplicationCacheStorage311.HasReparseAncestor(path)) throw new IOException("Ссылки не читаются.");
            FileStream file = new FileStream(LongPathFileSystem312.ForIo(path), FileMode.Open, FileAccess.Read,
                proof == null ? FileShare.Read | FileShare.Delete : FileShare.Read);
            try
            {
                if (file.Length <= 0 || file.Length > maximum || (length.HasValue && file.Length != length.Value)) throw new InvalidDataException("Размер файла не совпал.");
                using (var hash = SHA256.Create())
                {
                    byte[] buffer = new byte[65536]; int size;
                    while ((size = file.Read(buffer, 0, buffer.Length)) > 0) { token.ThrowIfCancellationRequested(); hash.TransformBlock(buffer, 0, size, buffer, 0); }
                    hash.TransformFinalBlock(new byte[0], 0, 0);
                    if (proof != null) { proof.Handles.Add(file); file = null; }
                    return Hex(hash.Hash);
                }
            }
            finally { file?.Dispose(); }
        }
        private static Dictionary<string, object> Dictionary(byte[] bytes)
        { var result = Json(MaximumJsonBytes).DeserializeObject(Encoding.UTF8.GetString(bytes)) as Dictionary<string, object>; if (result == null) throw new InvalidDataException(); return result; }
        private static Dictionary<string, object> Object(Dictionary<string, object> parent, string key)
        { object value; if (!parent.TryGetValue(key, out value) || !(value is Dictionary<string, object>)) throw new InvalidDataException(); return (Dictionary<string, object>)value; }
        private static string Text(Dictionary<string, object> value, string key)
        { object result; return value.TryGetValue(key, out result) ? result as string : null; }
        private static bool Boolean(Dictionary<string, object> value, string key, bool fallback)
        { object result; if (!value.TryGetValue(key, out result)) return fallback; if (!(result is bool)) throw new InvalidDataException(); return (bool)result; }
        private static double Number(Dictionary<string, object> value, string key, double fallback)
        {
            object result; if (!value.TryGetValue(key, out result)) return fallback;
            if (!(result is int) && !(result is long) && !(result is decimal) && !(result is double)) throw new InvalidDataException();
            double number = Convert.ToDouble(result, CultureInfo.InvariantCulture);
            if (double.IsNaN(number) || double.IsInfinity(number)) throw new InvalidDataException(); return number;
        }
        private static double? NullableNumber(Dictionary<string, object> value, string key)
        { object result; return !value.TryGetValue(key, out result) || result == null ? (double?)null : Number(value, key, 0); }
        private static int ExactInt(Dictionary<string, object> value, string key)
        { double number = Number(value, key, -1); if (number < 0 || number > int.MaxValue || number != Math.Floor(number)) throw new InvalidDataException(); return (int)number; }
        private static bool SameSource(string left, string right)
        {
            if (left == right) return true;
            return !string.IsNullOrEmpty(left) && !string.IsNullOrEmpty(right) && Path.IsPathRooted(left) && Path.IsPathRooted(right) && Same(Full(left), Full(right));
        }
        private static bool Exists(string path)
        { FileAttributes attributes; return ApplicationCacheStorage311.TryGetAttributes(path, out attributes); }
        private static string Full(string path) { return LongPathFileSystem312.FullPath(path).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar); }
        private static bool Same(string first, string second) { return string.Equals(first, second, StringComparison.OrdinalIgnoreCase); }
        private static bool Below(string parent, string child) { return child.StartsWith(parent.TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase); }
        private static string Relative(string root, string path)
        { return Same(root, path) ? "" : path.Substring(root.TrimEnd(Path.DirectorySeparatorChar).Length + 1).Replace(Path.DirectorySeparatorChar, '/'); }
        private static string Hash(byte[] bytes) { using (var hash = SHA256.Create()) return Hex(hash.ComputeHash(bytes)); }
        private static string Hex(byte[] hash) { return BitConverter.ToString(hash).Replace("-", "").ToLowerInvariant(); }
        private static JavaScriptSerializer Json(int maximum) { return new JavaScriptSerializer { MaxJsonLength = maximum, RecursionLimit = 64 }; }
        private static bool FileError(Exception error)
        { return error is IOException || error is InvalidDataException || error is UnauthorizedAccessException || error is System.Security.SecurityException; }
        private static bool JsonError(Exception error) { return error is ArgumentException || error is InvalidOperationException || error is FormatException || error is OverflowException; }
        private static string SafeError(Exception error)
        { return error is UnauthorizedAccessException ? "нет доступа" : ApplicationCacheStorage311.IsSharingViolation(error) ? "файл используется" : "ошибка чтения или удаления"; }
        private static void Warn(List<string> warnings, string value)
        { if (warnings.Count < MaximumWarnings && !warnings.Contains(value)) warnings.Add(value == null ? "Данные сохранены." : value.Length <= 500 ? value : value.Substring(0, 500)); }
    }
}
