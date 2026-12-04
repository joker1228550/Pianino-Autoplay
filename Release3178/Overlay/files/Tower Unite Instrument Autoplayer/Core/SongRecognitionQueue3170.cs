using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>Durable results and a single cancellable worker, independent of the studio document.</summary>
    internal sealed class SongRecognitionQueue3170 : IDisposable
    {
        private const int MaximumJobs = 128, MaximumQueueBytes = 4 * 1024 * 1024;
        private readonly string root, queuePath;
        private readonly object lifecycle = new object();
        private readonly SemaphoreSlim writer = new SemaphoreSlim(1, 1), wake = new SemaphoreSlim(0, 1);
        private readonly Func<SongRecognitionJob3170, Action<SongRecognitionState3170, string, int?>, CancellationToken, Task<SongRecognitionResult3170>> processor;
        private readonly SongRecognitionEngine3170 engine;
        private readonly ConcurrentDictionary<string, ProgressState> progress = new ConcurrentDictionary<string, ProgressState>();
        private readonly ConcurrentDictionary<string, byte> cancelRequested = new ConcurrentDictionary<string, byte>();
        private SongRecognitionJob3170[] committed = new SongRecognitionJob3170[0];
        private Task initialization, pump, stopTask;
        private FileStream queueLease;
        private CancellationTokenSource activeCancellation;
        private string activeId;
        private volatile bool paused, playbackBusy, stopping, storageBlocked;
        internal event EventHandler Changed;
        internal bool Paused { get { return paused; } }
        internal string RootDirectory { get { return root; } }
        internal Task InstallPrerequisiteAsync(CancellationToken token = default(CancellationToken))
        { return new SongRecognitionEngine3170(root).InstallPrerequisiteAsync(token); }
        private sealed class ProgressState { internal SongRecognitionState3170 State; internal string Text; internal int? Percent; }

        internal SongRecognitionQueue3170() : this(Path.Combine(WorkspaceStorage.Current.Workspace, "song-recognition"), null) { }
        internal SongRecognitionQueue3170(string directory,
            Func<SongRecognitionJob3170, Action<SongRecognitionState3170, string, int?>, CancellationToken, Task<SongRecognitionResult3170>> worker)
        {
            root = Path.GetFullPath(directory); queuePath = Path.Combine(root, "queue.json");
            if (worker == null) { engine = new SongRecognitionEngine3170(root); processor = engine.RunAsync; }
            else processor = worker;
        }
        internal Task InitializeAsync()
        {
            lock (lifecycle)
            {
                if (initialization == null || (initialization.IsFaulted && pump == null && !stopping)) initialization = InitializeCoreAsync();
                return initialization;
            }
        }
        private async Task InitializeCoreAsync()
        {
            try
            {
            await Task.Run(() =>
            {
                ApplicationCacheStorage311.EnsureDirectory(root);
                try { queueLease = new FileStream(Path.Combine(root, "queue.lock"), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None); }
                catch (IOException error) { throw new IOException("Распознавание уже открыто в другом окне приложения или папка истории недоступна. Закройте другой экземпляр и повторите.", error); }
            }).ConfigureAwait(false);
            var loaded = await Task.Run(() => Load()).ConfigureAwait(false);
            foreach (var job in loaded)
            {
                if (IsRunning(job.State)) { job.State = SongRecognitionState3170.Interrupted; job.StageText = "Прервано при закрытии. Можно повторить."; job.CompletedUtc = DateTime.UtcNow; }
                job.SourceMidiPath = job.State == SongRecognitionState3170.Ready ? ResultPath(job.Id) : null;
                // Serialized paths are never trusted. A multiport result opens only
                // its separately verified, canonical piano companion in Studio.
                job.PianoMidiPath = job.State == SongRecognitionState3170.Ready && job.UsesPianoProjection ? PianoResultPath(job.Id) : null;
                if (job.State == SongRecognitionState3170.Ready && (!File.Exists(job.SourceMidiPath)
                    || (job.UsesPianoProjection && !File.Exists(job.PianoMidiPath))))
                { job.State = SongRecognitionState3170.Failed; job.Error = "Файл результата или партии для Студии отсутствует. Повторите распознавание.";
                    job.StageText = job.Error; job.SourceMidiPath = null; job.PianoMidiPath = null; }
            }
            await Task.Run(() => Save(loaded)).ConfigureAwait(false);
            Volatile.Write(ref committed, loaded);
            lock (lifecycle) { if (!stopping) pump = Task.Run((Func<Task>)PumpAsync); }
            RaiseChanged(); Signal();
            }
            catch { queueLease?.Dispose(); queueLease = null; throw; }
        }
        internal SongRecognitionJob3170[] GetSnapshot()
        {
            return Volatile.Read(ref committed).Select(item =>
            {
                var copy = item.Copy(); ProgressState current;
                if (IsRunning(copy.State) && progress.TryGetValue(copy.Id, out current))
                { copy.State = current.State; copy.StageText = current.Text; copy.StageProgressPercent = current.Percent; }
                if (IsRunning(copy.State) && cancelRequested.ContainsKey(copy.Id))
                { copy.StageText = "Отменяется…"; copy.StageProgressPercent = null; }
                if (copy.State == SongRecognitionState3170.Queued && (paused || playbackBusy))
                    copy.StageText = playbackBusy ? "Ожидает окончания проигрывания" : "Очередь приостановлена";
                if (copy.State == SongRecognitionState3170.Queued && storageBlocked) copy.StageText = "Проверьте свободное место и повторите задачу";
                return copy;
            }).ToArray();
        }
        internal async Task<string> EnqueueAsync(string source, SongRecognitionOptions3170 options = null)
        {
            string normalized = SongRecognitionSource3170.Normalize(source);
            options = (options ?? new SongRecognitionOptions3170()).Copy(); options.Validate();
            await InitializeAsync().ConfigureAwait(false);
            string id = null;
            await ChangeAsync(jobs =>
            {
                if (stopping) throw new InvalidOperationException("Приложение завершает работу.");
                var duplicate = jobs.FirstOrDefault(job => job.SourceUrl == normalized && (job.State == SongRecognitionState3170.Queued || IsRunning(job.State))
                    && job.Options.StartSeconds == options.StartSeconds && job.Options.EndSeconds == options.EndSeconds
                    && job.Options.SuppressQuietTailOnsets == options.SuppressQuietTailOnsets && job.Options.AnalysisEngine == options.AnalysisEngine);
                if (duplicate != null) { id = duplicate.Id; return false; }
                if (jobs.Count >= MaximumJobs) throw new InvalidOperationException("История распознавания заполнена (128 задач). Удалите ненужные результаты через список задач.");
                id = Guid.NewGuid().ToString("N");
                jobs.Add(new SongRecognitionJob3170 { Id = id, Title = SongRecognitionSource3170.IsYouTube(normalized) ? "Песня с YouTube" : Path.GetFileNameWithoutExtension(normalized),
                    SourceUrl = normalized, Options = options, State = SongRecognitionState3170.Queued, StageText = "В очереди", CreatedUtc = DateTime.UtcNow });
                return true;
            }).ConfigureAwait(false);
            Signal(); return id;
        }
        internal async Task CancelAsync(string id)
        {
            await InitializeAsync().ConfigureAwait(false);
            lock (lifecycle) { if (activeId == id) { cancelRequested[id] = 1; activeCancellation?.Cancel(); } }
            await ChangeAsync(jobs =>
            {
                var job = jobs.FirstOrDefault(item => item.Id == id);
                if (job == null || (job.State != SongRecognitionState3170.Queued && !IsRunning(job.State))) return false;
                if (IsRunning(job.State)) { cancelRequested[id] = 1; job.StageText = "Отменяется…"; job.StageProgressPercent = null; return true; }
                job.State = SongRecognitionState3170.Cancelled; job.StageText = "Отменено"; job.CompletedUtc = DateTime.UtcNow; job.StageProgressPercent = null; return true;
            }).ConfigureAwait(false);
            // The pump may claim a queued job between the first lifecycle check
            // and the serialized state change. In that case the mutation records
            // the cancellation, but the newly claimed worker still needs its token.
            lock (lifecycle)
            {
                if (activeId == id && cancelRequested.ContainsKey(id)) activeCancellation?.Cancel();
            }
            // A retry can be queued behind playback with checkpoints from an
            // earlier interrupted run. Cancelling that queued task has no active
            // worker/finally block to clean its temporary files.
            if (engine != null && Volatile.Read(ref committed).Any(job => job.Id == id && job.State == SongRecognitionState3170.Cancelled))
                await engine.ClearTemporaryAsync(id).ConfigureAwait(false);
        }
        internal async Task RetryAsync(string id)
        {
            await InitializeAsync().ConfigureAwait(false);
            await ChangeAsync(jobs =>
            {
                var job = jobs.FirstOrDefault(item => item.Id == id);
                if (job == null || job.State == SongRecognitionState3170.Ready || job.State == SongRecognitionState3170.Queued || IsRunning(job.State)) return false;
                job.State = SongRecognitionState3170.Queued; job.StageText = "В очереди"; job.Error = null; job.ErrorCode = null; job.CompletedUtc = null; job.StageProgressPercent = null;
                job.SourceMidiPath = null; job.PianoMidiPath = null; job.UsesPianoProjection = false; job.PianoNoteCount = null; return true;
            }).ConfigureAwait(false);
            Signal();
        }
        // User-requested removal is the only path that deletes a completed MIDI result.
        internal async Task RemoveAsync(string id)
        {
            if (!SongRecognitionSource3170.IsJobId(id)) throw new ArgumentException("Некорректная задача.");
            await InitializeAsync().ConfigureAwait(false);
            await ChangeAsync(jobs =>
            {
                var job = jobs.FirstOrDefault(item => item.Id == id);
                if (job == null) return false;
                if (job.State == SongRecognitionState3170.Queued || IsRunning(job.State)) throw new InvalidOperationException("Сначала отмените задачу.");
                jobs.Remove(job); return true;
            }).ConfigureAwait(false);
            await Task.Run(() => SongRecognitionFiles3170.DeleteOwnedDirectory(Path.Combine(root, "results"), id)).ConfigureAwait(false);
            if (engine != null) await engine.ClearTemporaryAsync(id).ConfigureAwait(false);
        }
        internal void SetPaused(bool value)
        {
            if (paused == value) return; paused = value;
            RaiseChanged(); Signal();
        }
        internal void SetPlaybackBusy(bool value)
        {
            // Playback only delays starting the next job. Cancelling the current
            // worker here discards its inference state and restarts hours of work
            // after preview ends. Its bounded, below-normal process keeps running.
            lock (lifecycle)
            {
                if (playbackBusy == value) return;
                playbackBusy = value;
            }
            RaiseChanged(); Signal();
        }
        internal Task StopAsync()
        {
            lock (lifecycle)
            {
                stopping = true; activeCancellation?.Cancel(); Signal();
                return stopTask ?? (stopTask = StopCoreAsync());
            }
        }
        private async Task StopCoreAsync()
        {
            try
            {
            Task pending; lock (lifecycle) pending = initialization;
            if (pending != null) await pending.ConfigureAwait(false);
            lock (lifecycle) pending = pump;
            if (pending != null) await pending.ConfigureAwait(false);
            }
            finally { queueLease?.Dispose(); queueLease = null; }
        }
        private async Task PumpAsync()
        {
            while (!stopping)
            {
                await wake.WaitAsync().ConfigureAwait(false);
                while (!stopping && !paused && !playbackBusy && !storageBlocked)
                {
                    var job = Volatile.Read(ref committed).FirstOrDefault(item => item.State == SongRecognitionState3170.Queued);
                    if (job == null) break;
                    using (var cancellation = new CancellationTokenSource())
                    {
                        lock (lifecycle)
                        {
                            // Do not claim or count an attempt when playback/pause
                            // won the race with dequeueing. Once claimed, playback
                            // must never cancel an in-progress analysis.
                            if (stopping || paused || playbackBusy) break;
                            activeId = job.Id; activeCancellation = cancellation;
                        }
                        int attempt = job.Attempt + 1;
                        try
                        {
                            bool accepted = await ChangeAsync(jobs =>
                            {
                                var current = jobs.FirstOrDefault(item => item.Id == job.Id);
                                if (current == null || current.State != SongRecognitionState3170.Queued) return false;
                                current.Attempt = attempt; current.State = SongRecognitionState3170.Preparing; current.StageText = "Подготовка распознавания";
                                current.StartedUtc = DateTime.UtcNow; current.CompletedUtc = null; current.Error = null; return true;
                            }).ConfigureAwait(false);
                            if (!accepted) continue;
                            cancellation.Token.ThrowIfCancellationRequested();
                            job = Volatile.Read(ref committed).First(item => item.Id == job.Id).Copy();
                            var result = await processor(job, (state, message, percent) => Report(job.Id, attempt, state, message, percent), cancellation.Token).ConfigureAwait(false);
                            cancellation.Token.ThrowIfCancellationRequested();
                            if (result == null) throw new InvalidDataException("Распознаватель не вернул результат.");
                            if (result.NoteCount > 0 && (Path.GetFullPath(result.MidiPath ?? "") != ResultPath(job.Id) || !File.Exists(result.MidiPath)))
                                throw new InvalidDataException("Результат распознавания не сохранён.");
                            await FinishAsync(job.Id, attempt, result.NoteCount > 0 ? SongRecognitionState3170.Ready : SongRecognitionState3170.NoNotes,
                                result.NoteCount > 0 ? "Готово" : "Ноты не найдены. Попробуйте другой фрагмент или более чистую запись.", result).ConfigureAwait(false);
                        }
                        catch (OperationCanceledException)
                        {
                            bool explicitCancel = cancelRequested.ContainsKey(job.Id);
                            await TryFinishAsync(job.Id, attempt, explicitCancel ? SongRecognitionState3170.Cancelled : stopping ? SongRecognitionState3170.Interrupted : SongRecognitionState3170.Cancelled,
                                explicitCancel ? "Отменено" : stopping ? "Прервано при закрытии. Можно повторить." : "Отменено", null).ConfigureAwait(false);
                        }
                        catch (Exception error)
                        {
                            if (error is SongRecognitionPersistenceException3170) await PublishStorageFailureAsync(job.Id, error).ConfigureAwait(false);
                            else await TryFinishAsync(job.Id, attempt, SongRecognitionState3170.Failed, SongRecognitionSource3170.Limit(error.Message, 1600), null,
                                (error as SongRecognitionWorkerException3170)?.Code).ConfigureAwait(false);
                        }
                        finally
                        {
                            var finalJob = Volatile.Read(ref committed).FirstOrDefault(item => item.Id == job.Id);
                            // Failed/interrupted jobs retain validated inference
                            // checkpoints for Retry. Explicit cancellation and
                            // completed jobs still clean their owned temporary data.
                            if (engine != null && finalJob != null && (finalJob.State == SongRecognitionState3170.Ready
                                || finalJob.State == SongRecognitionState3170.NoNotes || finalJob.State == SongRecognitionState3170.Cancelled))
                                await engine.ClearTemporaryAsync(job.Id).ConfigureAwait(false);
                            ProgressState ignored; progress.TryRemove(job.Id, out ignored);
                            byte ignoredCancel; cancelRequested.TryRemove(job.Id, out ignoredCancel);
                            lock (lifecycle) { activeId = null; activeCancellation = null; }
                            RaiseChanged();
                        }
                    }
                }
            }
        }
        private async Task TryFinishAsync(string id, int attempt, SongRecognitionState3170 state, string message, SongRecognitionResult3170 result, string errorCode = null)
        {
            try { await FinishAsync(id, attempt, state, message, result, errorCode).ConfigureAwait(false); }
            catch (SongRecognitionPersistenceException3170 error) { await PublishStorageFailureAsync(id, error).ConfigureAwait(false); }
        }
        private async Task PublishStorageFailureAsync(string id, Exception error)
        {
            // The durable file remains untouched. Keep a recoverable in-memory failure,
            // rather than a faulted pump that looks busy forever after disk-full.
            await writer.WaitAsync().ConfigureAwait(false);
            try
            {
            var next = Volatile.Read(ref committed).Select(item => item.Copy()).ToArray();
            var job = next.FirstOrDefault(item => item.Id == id);
            if (job != null)
            {
                job.State = SongRecognitionState3170.Failed; job.ErrorCode = "history_write_failed";
                job.Error = job.StageText = "Не удалось сохранить историю. Проверьте свободное место и доступ к папке, затем повторите задачу. Готовые результаты не удалены.";
                job.CompletedUtc = DateTime.UtcNow;
            }
            storageBlocked = true; Volatile.Write(ref committed, next); RaiseChanged();
            System.Diagnostics.Trace.TraceWarning("Recognition history: " + error.Message);
            }
            finally { writer.Release(); }
        }
        private Task<bool> FinishAsync(string id, int attempt, SongRecognitionState3170 state, string message, SongRecognitionResult3170 result, string errorCode = null)
        {
            return ChangeAsync(jobs =>
            {
                var job = jobs.FirstOrDefault(item => item.Id == id);
                if (job == null || job.Attempt != attempt || !IsRunning(job.State)) return false;
                job.State = state; job.StageText = message; job.StageProgressPercent = state == SongRecognitionState3170.Ready ? (int?)100 : null;
                job.CompletedUtc = state == SongRecognitionState3170.Queued ? null : (DateTime?)DateTime.UtcNow;
                job.Error = state == SongRecognitionState3170.Failed ? message : null;
                job.ErrorCode = state == SongRecognitionState3170.Failed ? errorCode : null;
                if (result != null)
                {
                    job.SourceMidiPath = result.NoteCount > 0 ? ResultPath(id) : null;
                    job.NoteCount = result.NoteCount; job.DurationSeconds = result.DurationSeconds;
                    job.MelodicNoteCount = result.MelodicNoteCount;
                    job.UsesPianoProjection = result.UsesPianoProjection; job.PianoNoteCount = result.PianoNoteCount;
                    job.PianoMidiPath = result.NoteCount > 0 && result.UsesPianoProjection ? PianoResultPath(id) : null;
                    job.Warnings = (result.Warnings ?? new string[0]).Take(20).Select(text => SongRecognitionSource3170.Limit(text, 1000)).ToArray();
                    if (!string.IsNullOrWhiteSpace(result.Title)) job.Title = SongRecognitionSource3170.Limit(result.Title, 512);
                }
                return true;
            });
        }
        private void Report(string id, int attempt, SongRecognitionState3170 state, string text, int? percent)
        {
            var current = Volatile.Read(ref committed).FirstOrDefault(item => item.Id == id);
            if (current == null || current.Attempt != attempt || !IsRunning(current.State) || cancelRequested.ContainsKey(id)) return;
            if (!IsRunning(state)) state = SongRecognitionState3170.Recognizing;
            progress[id] = new ProgressState { State = state, Text = SongRecognitionSource3170.Limit(text, 800), Percent = percent.HasValue ? (int?)Math.Max(0, Math.Min(100, percent.Value)) : null };
            RaiseChanged();
        }
        private async Task<bool> ChangeAsync(Func<List<SongRecognitionJob3170>, bool> change)
        {
            await writer.WaitAsync().ConfigureAwait(false);
            try
            {
                var next = Volatile.Read(ref committed).Select(item => item.Copy()).ToList();
                if (!change(next)) return false;
                var array = next.ToArray(); await Task.Run(() => Save(array)).ConfigureAwait(false);
                bool recoveredStorage = storageBlocked; storageBlocked = false;
                Volatile.Write(ref committed, array); RaiseChanged(); if (recoveredStorage) Signal(); return true;
            }
            finally { writer.Release(); }
        }
        private SongRecognitionJob3170[] Load()
        {
            if (!File.Exists(queuePath) && !File.Exists(queuePath + ".bak")) return new SongRecognitionJob3170[0];
            Exception last = null;
            foreach (string path in new[] { queuePath, queuePath + ".bak" })
            {
                if (!File.Exists(path)) continue;
                try
                {
                    if (new FileInfo(path).Length > MaximumQueueBytes) throw new InvalidDataException("Слишком большая история.");
                    var data = Serializer().Deserialize<SongRecognitionQueueData3170>(File.ReadAllText(path, Encoding.UTF8));
                    Validate(data); return data.Jobs.ToArray();
                }
                catch (Exception error) when (error is IOException || error is UnauthorizedAccessException || error is ArgumentException || error is InvalidOperationException) { last = error; }
            }
            throw new InvalidDataException("Не удалось прочитать историю распознавания. Файлы результатов сохранены: " + root, last);
        }
        private void Save(SongRecognitionJob3170[] jobs)
        {
            var data = new SongRecognitionQueueData3170 { Jobs = jobs.ToList() }; Validate(data);
            byte[] bytes = new UTF8Encoding(false).GetBytes(Serializer().Serialize(data));
            if (bytes.Length > MaximumQueueBytes) throw new InvalidDataException("Слишком большая история распознавания.");
            try { Directory.CreateDirectory(root); PlaylistWorkspace.AtomicWrite(queuePath, bytes); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { throw new SongRecognitionPersistenceException3170("Не удалось сохранить историю распознавания.", error); }
        }
        private static void Validate(SongRecognitionQueueData3170 data)
        {
            if (data == null || data.Version != 1 || data.Jobs == null || data.Jobs.Count > MaximumJobs) throw new InvalidDataException("Некорректная история распознавания.");
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var job in data.Jobs)
            {
                if (job == null || !SongRecognitionSource3170.IsJobId(job.Id) || !ids.Add(job.Id) || !Enum.IsDefined(typeof(SongRecognitionState3170), job.State)
                    || job.Attempt < 0 || job.Attempt > 1000000 || (job.Title ?? "").Length > 512 || (job.StageText ?? "").Length > 2000
                    || (job.Error ?? "").Length > 2000 || (job.ErrorCode ?? "").Length > 100 || job.NoteCount < 0 || job.NoteCount > 2000000 || !SongDocumentCodec.Finite(job.DurationSeconds)
                    || (job.MelodicNoteCount.HasValue && (job.MelodicNoteCount.Value < 0 || job.MelodicNoteCount.Value > job.NoteCount))
                    || (job.UsesPianoProjection && (!job.PianoNoteCount.HasValue || job.PianoNoteCount.Value <= 0
                        || !job.MelodicNoteCount.HasValue || job.PianoNoteCount.Value > job.MelodicNoteCount.Value))
                    || (!job.UsesPianoProjection && job.PianoNoteCount.HasValue)
                    || job.DurationSeconds < 0 || job.DurationSeconds > 10860 || job.Warnings == null || job.Warnings.Length > 20
                    || job.Warnings.Any(value => value == null || value.Length > 1000)) throw new InvalidDataException("Некорректное задание распознавания.");
                if (SongRecognitionSource3170.Normalize(job.SourceUrl) != job.SourceUrl) throw new InvalidDataException("Некорректный источник распознавания.");
                (job.Options ?? (job.Options = new SongRecognitionOptions3170())).Validate();
                if (job.UsesPianoProjection && job.Options.AnalysisEngine != SongRecognitionEngines3171.Dettato)
                    throw new InvalidDataException("Отдельная партия для Студии относится к расширенному анализу.");
            }
        }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumQueueBytes, RecursionLimit = 16 }; }
        private string ResultPath(string id) { return Path.Combine(root, "results", id, "transcription.mid"); }
        private string PianoResultPath(string id) { return SongRecognitionFiles3170.SafePath(Path.Combine(root, "results"), id + "/studio.mid"); }
        internal static bool IsRunning(SongRecognitionState3170 state)
        { return state == SongRecognitionState3170.Preparing || state == SongRecognitionState3170.Downloading || state == SongRecognitionState3170.Recognizing || state == SongRecognitionState3170.Finalizing; }
        private void Signal() { try { wake.Release(); } catch (SemaphoreFullException) { } }
        private void RaiseChanged()
        {
            var handler = Changed; if (handler == null) return;
            foreach (EventHandler callback in handler.GetInvocationList()) try { callback(this, EventArgs.Empty); }
                catch (Exception error) { System.Diagnostics.Trace.TraceWarning("Recognition observer: " + error.Message); }
        }
        public void Dispose()
        {
            StopAsync().ContinueWith(task => { var observed = task.Exception; }, CancellationToken.None,
                TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
        }
    }
    internal sealed class SongRecognitionPersistenceException3170 : IOException
    { internal SongRecognitionPersistenceException3170(string message, Exception inner) : base(message, inner) { } }
}
