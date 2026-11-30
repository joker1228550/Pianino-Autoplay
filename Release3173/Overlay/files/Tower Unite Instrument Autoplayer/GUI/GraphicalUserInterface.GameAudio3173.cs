using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private GameAudioPlaybackRecording3173 gameAudioRecording3173;
        private CancellationTokenSource gameAudioCancellation3173;
        private Task gameAudioOperation3173 = Task.CompletedTask;
        private ToolStripMenuItem gameAudioStartMenu3173, gameAudioStopMenu3173, gameAudioCancelMenu3173;
        private GameAudioTake3173 gameAudioTake3173;
        private bool gameAudioStarting3173, gameAudioCaptureStopped3173;
        internal Func<int, string, CancellationToken, GameAudioCaptureScope3173, int, IGameAudioCapture> GameAudioCaptureFactory3173 =
            (process, path, token, scope, seconds) => new GameAudioLoopbackCapture3173(process, path, token, scope, seconds);
        internal Func<GameAudioTake3173, GameAudioDiagnosticStore3173, Action<string, int?>, CancellationToken, Task<GameAudioEvidenceReport3173>> GameAudioAnalyzer3173;
        private GameAudioDiagnosticStore3173 GameAudioStore3173
        { get { return new GameAudioDiagnosticStore3173(Path.Combine(WorkspaceStorage.Current.Workspace, "game-audio-diagnostics")); } }

        private void InitializeGameAudioDiagnostics3173(ToolStripDropDown menu)
        {
            var audio = new ToolStripMenuItem("Проверить ноты по звуку") { Name = "GameAudioMenu3173" };
            gameAudioStartMenu3173 = new ToolStripMenuItem("Записать исполнение…") { Name = "GameAudioStartMenu3173" };
            gameAudioStopMenu3173 = new ToolStripMenuItem("Завершить запись звука") { Name = "GameAudioStopMenu3173" };
            gameAudioCancelMenu3173 = new ToolStripMenuItem("Отменить проверку") { Name = "GameAudioCancelMenu3173" };
            var latest = new ToolStripMenuItem("Результат последней проверки…") { Name = "GameAudioResultMenu3173" };
            audio.DropDownItems.Add(gameAudioStartMenu3173); audio.DropDownItems.Add(gameAudioStopMenu3173);
            audio.DropDownItems.Add(latest); audio.DropDownItems.Add(gameAudioCancelMenu3173); menu.Items.Add(audio);
            gameAudioStartMenu3173.Click += async (s, e) => await StartGameAudioDiagnostic3173Async();
            gameAudioStopMenu3173.Click += async (s, e) =>
            {
                var recording = gameAudioRecording3173;
                if (recording == null || !recording.HasStarted) return;
                gameAudioCaptureStopped3173 = true; RefreshGameAudioMenu3173();
                await recording.StopCaptureAsync();
                if (!isClosing && !IsDisposed) SetPlaylistStatus("Звуковой фрагмент сохранён. Сравнение начнётся после остановки исполнения.", false);
            };
            gameAudioCancelMenu3173.Click += (s, e) => CancelGameAudioDiagnostic3173();
            latest.Click += async (s, e) => await ShowGameAudioResult3173Async();
            menu.Opening += (s, e) => RefreshGameAudioMenu3173();
            Disposed += (s, e) => { CancelGameAudioDiagnostic3173(); gameAudioRecording3173?.Dispose(); };
            RefreshGameAudioMenu3173();
        }
        private void RefreshGameAudioMenu3173()
        {
            if (gameAudioStartMenu3173 == null || IsDisposed) return;
            bool active = !gameAudioOperation3173.IsCompleted || gameAudioStarting3173;
            gameAudioStartMenu3173.Enabled = !active && !isClosing && !IsDocumentBusy();
            gameAudioStopMenu3173.Enabled = active && gameAudioRecording3173 != null && gameAudioRecording3173.HasStarted
                && !gameAudioRecording3173.Completion.IsCompleted && !gameAudioCaptureStopped3173;
            gameAudioCancelMenu3173.Enabled = active && gameAudioCancellation3173 != null && !gameAudioCancellation3173.IsCancellationRequested;
        }
        private async Task StartGameAudioDiagnostic3173Async()
        {
            if (gameAudioStarting3173 || !gameAudioOperation3173.IsCompleted || isClosing || IsDisposed) return;
            if (IsDocumentBusy()) { SetPlaylistStatus("Остановите исполнение, затем включите запись звука и запустите композицию снова.", false); return; }
            if (selectedKeyboardTarget == IntPtr.Zero || !PlaybackWindows.IsUsableWindow(selectedKeyboardTarget))
            { SetPlaylistStatus("Сначала выберите окно игры, затем включите звуковую проверку.", true); return; }
            if (!Autoplayer.HasPlayableSong) { SetPlaylistStatus("Сначала откройте композицию в студии.", false); return; }
            gameAudioStarting3173 = true; RefreshGameAudioMenu3173();
            try
            {
                int processId = checked((int)PlaybackWindows.GetProcessId(selectedKeyboardTarget));
                string processName = SelectedKeyboardProcessName39();
                using (var options = new GameAudioOptionsForm3173(PlaybackWindows.GetTitle(selectedKeyboardTarget)))
                {
                    if (options.ShowDialog(this) != DialogResult.OK || isClosing || IsDisposed) return;
                    // The modal dialog can pump queued document/target changes.
                    if (IsDocumentBusy() || !Autoplayer.HasPlayableSong || !PlaybackWindows.IsUsableWindow(selectedKeyboardTarget)
                        || processId != checked((int)PlaybackWindows.GetProcessId(selectedKeyboardTarget)))
                        throw new InvalidOperationException("Окно игры или состояние студии изменилось. Включите запись ещё раз.");
                    await ArmGameAudioDiagnostic3173Async(processId, processName, options.Scope, options.DurationSeconds, options.AnalysisEngine);
                }
            }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось включить запись: " + error.Message, true); }
            finally { gameAudioStarting3173 = false; if (!IsDisposed) RefreshGameAudioMenu3173(); }
        }

        internal Task ArmGameAudioDiagnostic3173Async(int processId, string processName, GameAudioCaptureScope3173 scope, int seconds, string engine)
        {
            if (!gameAudioOperation3173.IsCompleted) throw new InvalidOperationException("Звуковая проверка уже выполняется.");
            if (!SongRecognitionEngines3171.IsSupported(engine)) throw new ArgumentException("Неизвестный способ распознавания.");
            var store = GameAudioStore3173;
            var take = new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), CreatedUtc = DateTime.UtcNow.ToString("O"), AnalysisEngine = engine };
            Directory.CreateDirectory(store.DirectoryFor(take.Id));
            var cancellation = new CancellationTokenSource();
            var recording = new GameAudioPlaybackRecording3173(token => GameAudioCaptureFactory3173(processId, store.AudioPath(take.Id), token, scope, seconds), seconds, cancellation.Token);
            IntPtr armedTarget = selectedKeyboardTarget;
            if (armedTarget != IntPtr.Zero)
                recording.TargetStillMatches = () => selectedKeyboardTarget == armedTarget && PlaybackWindows.IsUsableWindow(armedTarget)
                    && PlaybackWindows.GetProcessId(armedTarget) == (uint)processId;
            recording.Started = () => PostToUi(() =>
            {
                if (!ReferenceEquals(gameAudioRecording3173, recording) || isClosing || IsDisposed) return;
                SetPlaylistStatus("Записываю звук исполнения: до " + seconds + " с. После «Стоп» начнётся сравнение нот.", false); RefreshGameAudioMenu3173();
            });
            try { Autoplayer.ArmAudioRecording3173(recording); }
            catch { recording.Dispose(); cancellation.Dispose(); throw; }
            gameAudioRecording3173 = recording; gameAudioCancellation3173 = cancellation; gameAudioTake3173 = take; gameAudioCaptureStopped3173 = false;
            gameAudioOperation3173 = ObserveGameAudioRecording3173Async(recording, cancellation, take, store, processName, scope);
            SetPlaylistStatus("Звуковая проверка включена. Запустите композицию в выбранной игре; запись начнётся вместе с отправкой клавиш.", false);
            return Task.CompletedTask;
        }
        private async Task ObserveGameAudioRecording3173Async(GameAudioPlaybackRecording3173 recording, CancellationTokenSource cancellation,
            GameAudioTake3173 take, GameAudioDiagnosticStore3173 store, string processName, GameAudioCaptureScope3173 scope)
        {
            try
            {
                var recorded = await recording.Completion;
                take.Playback = recorded.Playback;
                take.SentNotes = recorded.SentNotes ?? new System.Collections.Generic.List<GameAudioSentNote3173>();
                if (recorded.Capture == null)
                {
                    if (recorded.Playback == null && cancellation.IsCancellationRequested) return;
                    take.State = "failed"; take.Error = recorded.Error ?? "Звуковое устройство не предоставило запись.";
                    if (take.Playback == null) take.Playback = new PlaybackRunReport();
                    take.Playback.AudioEvidence = GameAudioEvidenceAnalyzer3173.Unavailable(take.Error);
                    await Task.Run(() => store.Save(take));
                    if (!isClosing && !IsDisposed) { await QueueDiagnosticWriteAsync(take.Playback); SetPlaylistStatus("Звуковая проверка недоступна: " + take.Error, true); }
                    return;
                }
                var capture = recorded.Capture;
                take.CaptureDetails = capture;
                if (take.Playback == null) take.Playback = new PlaybackRunReport();
                take.Playback.Evidence = "Учтены успешные отправки клавиш и отдельный захват звука. Результат сравнения указан в AudioEvidence; внутренний приём клавиш игрой не измеряется.";
                take.Capture = new GameAudioCaptureInfo3173 {
                    Source = scope == GameAudioCaptureScope3173.ProcessTree ? "Выбранный процесс " + processName + " и дочерние процессы; WASAPI" : "Общий основной звуковой выход Windows; WASAPI",
                    ProcessIsolated = scope == GameAudioCaptureScope3173.ProcessTree, ProcessId = capture.TargetProcessId, ProcessName = processName,
                    CapturedDurationMs = capture.DurationMs, Discontinuities = capture.Discontinuities + capture.TimestampErrors,
                    ClippedFraction = capture.ClippedFraction, TraceTruncated = recorded.TraceTruncated,
                    PartialCapture = capture.LimitReached || recorded.Playback == null || recorded.Playback.Status != "completed"
                        || capture.DurationMs + 100 < recorded.Playback.DurationMs,
                    TotalSentAttacks = recorded.Playback == null ? take.SentNotes.Count : recorded.Playback.SentAttacks, AnalysisEngine = take.AnalysisEngine };
                take.State = "captured"; take.Error = recorded.Error ?? "";
                await Task.Run(() => store.CommitCapturedAudio(take));
                if (isClosing || IsDisposed || cancellation.IsCancellationRequested) return;
                if (capture.PacketCount == 0 || !capture.HasSignal)
                {
                    string reason = capture.PacketCount == 0 ? "Звуковое устройство не передало ни одного пакета. Проверьте выбранную игру и источник звука."
                        : "В записи тишина. Проверьте звук игры и выбранный источник; по тишине нельзя определить, какие клавиши приняты.";
                    take.Playback.AudioEvidence = GameAudioEvidenceAnalyzer3173.Unavailable(reason, take.Capture);
                    take.State = "completed";
                    await Task.Run(() => store.Save(take)); await QueueDiagnosticWriteAsync(take.Playback);
                    SetPlaylistStatus(reason + " Запись и журнал сохранены.", true); return;
                }
                await AnalyzeGameAudioTake3173Async(take, store, cancellation.Token);
            }
            catch (OperationCanceledException) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Звуковая проверка остановлена. Сохранённый фрагмент можно продолжить анализировать через «Результат последней проверки».", false); }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Звуковая проверка: " + error.Message + ". Запись доступна в результате последней проверки.", true); }
            finally
            {
                Autoplayer.DisarmAudioRecording3173(recording); recording.Dispose();
                if (ReferenceEquals(gameAudioRecording3173, recording)) { gameAudioRecording3173 = null; gameAudioCancellation3173 = null; }
                cancellation.Dispose(); if (!isClosing && !IsDisposed) RefreshGameAudioMenu3173();
            }
        }
        private async Task AnalyzeGameAudioTake3173Async(GameAudioTake3173 take, GameAudioDiagnosticStore3173 store, CancellationToken token)
        {
            Action<string, int?> progress = (text, percent) => PostToUi(() =>
            {
                if (isClosing || IsDisposed || token.IsCancellationRequested || !ReferenceEquals(gameAudioTake3173, take)) return;
                SetPlaylistStatus("Анализ звука игры" + (percent.HasValue ? " · " + percent + "%" : "") + ": " + text, false);
            });
            SetPlaylistStatus("Звуковая запись сохранена. Сравниваю распознанные ноты с отправками клавиш…", false);
            var analysis = GameAudioAnalyzer3173;
            GameAudioEvidenceReport3173 result;
            if (analysis != null) result = await analysis(take, store, progress, token);
            else
            {
                string root = Path.Combine(WorkspaceStorage.Current.Workspace, "song-recognition");
                result = await Task.Run(() => store.AnalyzeAsync(take, root, progress, token), token);
            }
            if (take.Playback != null && result != null)
            {
                take.Playback.AudioEvidence = result;
                await QueueDiagnosticWriteAsync(take.Playback);
            }
            if (!isClosing && !IsDisposed && ReferenceEquals(gameAudioTake3173, take))
                SetPlaylistStatus((result == null ? "Сравнение завершилось без результата." : result.Describe()) + " Инструменты → Проверить ноты по звуку → Результат последней проверки.", result == null);
        }
        private void CancelGameAudioDiagnostic3173()
        {
            var recording = gameAudioRecording3173;
            if (recording != null) { Autoplayer.DisarmAudioRecording3173(recording); recording.Cancel(); }
            try { gameAudioCancellation3173?.Cancel(); } catch (ObjectDisposedException) { }
            if (!isClosing && !IsDisposed) { SetPlaylistStatus("Проверка звука отменена. Управление воспроизведением и анализ YouTube остаются независимыми.", false); RefreshGameAudioMenu3173(); }
        }
        private async Task StopGameAudioDiagnostic3173Async()
        {
            var recording = gameAudioRecording3173;
            if (recording != null)
            {
                Autoplayer.DisarmAudioRecording3173(recording);
                if (recording.HasStarted) await recording.StopCaptureAsync(); else recording.Cancel();
            }
            try { gameAudioCancellation3173?.Cancel(); } catch (ObjectDisposedException) { }
            try { await gameAudioOperation3173; } catch (OperationCanceledException) { }
        }
        private async Task ShowGameAudioResult3173Async()
        {
            if (IsDocumentBusy()) { SetPlaylistStatus("Остановите исполнение перед открытием звукового отчёта.", false); return; }
            try
            {
                var store = GameAudioStore3173;
                var take = await Task.Run(() => store.LoadLatest());
                if (isClosing || IsDisposed) return;
                if (take == null) { SetPlaylistStatus("Звуковых записей пока нет. Выберите «Записать исполнение…».", false); return; }
                using (var form = new GameAudioResultForm3173(take, store.DirectoryFor(take.Id), gameAudioOperation3173.IsCompleted))
                {
                    if (form.ShowDialog(this) != DialogResult.Retry || !gameAudioOperation3173.IsCompleted || isClosing || IsDisposed) return;
                    var cancellation = new CancellationTokenSource(); gameAudioCancellation3173 = cancellation; gameAudioTake3173 = take;
                    gameAudioOperation3173 = RetryGameAudioAnalysis3173Async(take, store, cancellation);
                }
            }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось открыть звуковой отчёт: " + error.Message, true); }
        }
        private async Task RetryGameAudioAnalysis3173Async(GameAudioTake3173 take, GameAudioDiagnosticStore3173 store, CancellationTokenSource cancellation)
        {
            try { await AnalyzeGameAudioTake3173Async(take, store, cancellation.Token); }
            catch (OperationCanceledException) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Анализ записи остановлен. Сохранённый фрагмент можно продолжить позже.", false); }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Анализ записи: " + error.Message, true); }
            finally
            {
                if (ReferenceEquals(gameAudioCancellation3173, cancellation)) gameAudioCancellation3173 = null;
                cancellation.Dispose(); if (!isClosing && !IsDisposed) RefreshGameAudioMenu3173();
            }
        }
    }
}
