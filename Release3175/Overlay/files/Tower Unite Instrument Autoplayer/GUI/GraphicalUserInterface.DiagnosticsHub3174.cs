using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        internal const string DiagnosticHubCaption3174 = "Отчёт и данные";
        private DiagnosticsForm diagnosticHub3174;
        internal Action<string> DiagnosticDirectoryLauncher3174 = path =>
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });

        private void ShowDiagnosticHub3174()
        {
            if (isClosing || IsDisposed) return;
            if (diagnosticHub3174 == null || diagnosticHub3174.IsDisposed)
            {
                var actions = new DiagnosticHubActions3174 {
                    SaveFullReportAsync = SaveFullDiagnosticReport3174Async,
                    OpenDataFolder = OpenDiagnosticDirectory,
                    ClearCacheAsync = ShowStorageManagerAsync,
                    ToggleProblemRecordingAsync = ToggleProblemRecordingAsync,
                    AudioActionAsync = PerformGameAudioHubAction3174Async,
                    OpenAudioResultAsync = ShowGameAudioResult3173Async,
                    StatusText = DiagnosticHubState3174,
                    AudioActionText = GameAudioHubActionText3174,
                    IsRecordingProblem = () => recordingProblem,
                    IsAudioCaptureRunning = () => gameAudioRecording3173 != null && gameAudioRecording3173.HasStarted
                        && !gameAudioRecording3173.Completion.IsCompleted && !gameAudioCaptureStopped3173,
                    CanRunChecks = () => !isClosing && !IsDocumentBusy() && !editorPreparationPending,
                    LatestPlaybackReport = () => Autoplayer.LastPlaybackReport
                };
                var window = diagnosticHub3174 = new DiagnosticsForm(Autoplayer.LastPlaybackReport, lastDiagnosticPath, actions);
                window.FormClosed += (s, e) => { if (ReferenceEquals(diagnosticHub3174, window)) diagnosticHub3174 = null; };
                window.Show(this);
            }
            else { diagnosticHub3174.RefreshState3174(); diagnosticHub3174.Show(); diagnosticHub3174.Activate(); }
        }

        private string DiagnosticHubState3174()
        {
            string state = Autoplayer.IsPlaying ? "Композиция исполняется. Отчёт можно сохранить сейчас."
                : IsAnythingPlaying() ? "Идёт прослушивание. Отчёт можно сохранить сейчас." : "Программа готова к работе.";
            int active = songRecognitionSnapshot3170.Count(job => SongRecognitionCanCancel3170(job.State));
            if (active > 0) state += "\nYouTube и аудио: незавершённых задач — " + active + ". Они продолжат работу.";
            if (recordingProblem) state += "\nЗапись проблемы включена. Повторите нужное действие в студии.";
            if (!gameAudioOperation3173.IsCompleted)
                state += gameAudioRecording3173 != null && !gameAudioRecording3173.HasStarted
                    ? "\nЗапись звука включена для следующего исполнения."
                    : gameAudioTake3173?.State == "analyzing" ? "\nСохранённая запись звука анализируется."
                    : "\nЗапись звука ещё идёт; готовый файл будет доступен после остановки.";
            else if (gameAudioTake3173 != null)
                state += gameAudioTake3173.State == "completed" ? "\nЗвуковая проверка завершена. Готовый результат сохранён."
                    : "\nЕсть незавершённая звуковая запись. Её состояние видно в результате проверки.";
            else state += "\nСохранённые звуковые записи доступны в результате проверки.";
            return state;
        }

        private string GameAudioHubActionText3174()
        {
            if (gameAudioOperation3173.IsCompleted) return "Проверить звук в игре";
            if (gameAudioRecording3173 != null && gameAudioRecording3173.HasStarted
                && !gameAudioRecording3173.Completion.IsCompleted && !gameAudioCaptureStopped3173) return "Завершить запись звука";
            return gameAudioTake3173?.State == "analyzing" ? "Отменить анализ звука" : "Отменить проверку звука";
        }

        private async Task PerformGameAudioHubAction3174Async()
        {
            if (gameAudioOperation3173.IsCompleted) { await StartGameAudioDiagnostic3173Async(); return; }
            var recording = gameAudioRecording3173;
            if (recording != null && recording.HasStarted && !recording.Completion.IsCompleted && !gameAudioCaptureStopped3173)
            {
                gameAudioCaptureStopped3173 = true; RefreshGameAudioMenu3173();
                await recording.StopCaptureAsync();
                if (!isClosing && !IsDisposed) SetPlaylistStatus("Звуковой фрагмент сохранён. Сравнение начнётся после остановки исполнения.", false);
            }
            else CancelGameAudioDiagnostic3173();
        }
    }
}
