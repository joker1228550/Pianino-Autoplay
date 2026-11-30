using System;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private async Task<string> SaveFullDiagnosticReport3174Async(object currentReport, string description, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            // Capture only committed document/queue state. Exporting a report must
            // not flush the editor, pause recognition, or restart an audio job.
            long revision;
            var document = Autoplayer.CaptureViewSnapshot(out revision);
            bool capturing = gameAudioRecording3173 != null && gameAudioRecording3173.HasStarted
                && !gameAudioRecording3173.Completion.IsCompleted;
            var lastPlayback = Autoplayer.LastPlaybackReport;
            object report = currentReport is PlaybackRunReport ? (object)lastPlayback ?? currentReport : currentReport ?? (object)lastPlayback;
            var queue = songRecognitionQueue3170 == null ? null : songRecognitionQueue3170.GetSnapshot();
            var uiTrace = new { CapturedUtc = DateTime.UtcNow.ToString("O"), Recording = recordingProblem, Samples = diagnosticTrace.Snapshot() };
            var session = new { DocumentRevision = revision, PlaybackActive = Autoplayer.IsPlaying,
                ProblemRecording = recordingProblem, AudioRecordingActive = capturing,
                AudioAnalysisActive = !gameAudioOperation3173.IsCompleted, AudioTakeId = gameAudioTake3173?.Id,
                SelectedRecognitionId = songRecognitionSelectedId3170, CapturedUtc = DateTime.UtcNow.ToString("O") };
            var input = new DiagnosticReportInput3174
            {
                Description = description,
                ActiveRecordingId = capturing ? gameAudioTake3173?.Id : null
            };
            Task pendingLogs;
            lock (diagnosticWriteGate) pendingLogs = diagnosticWriteTask;
            var paths = WorkspaceStorage.Current;
            var result = await Task.Run(async () =>
            {
                await AwaitDiagnosticWrites3174Async(pendingLogs, token).ConfigureAwait(false);
                token.ThrowIfCancellationRequested();
                input.CurrentReportJson = DiagnosticFullReport3174.Json(report);
                input.LastPlaybackJson = ReferenceEquals(report, lastPlayback) ? input.CurrentReportJson : DiagnosticFullReport3174.Json(lastPlayback);
                input.UiTraceJson = DiagnosticFullReport3174.Json(uiTrace);
                input.SessionJson = DiagnosticFullReport3174.Json(session);
                input.QueueJson = queue == null ? null : DiagnosticFullReport3174.Json(queue);
                input.CurrentSongJson = DiagnosticFullReport3174.Json(document);
                return DiagnosticFullReport3174.Save(paths, input, token);
            }, token);
            if (!IsDisposed && !isClosing)
                SetPlaylistStatus("Полный отчёт сохранён: " + result.Path
                    + (result.Complete ? "" : " • Некоторые файлы ещё создаются или недоступны; сведения указаны внутри отчёта.")
                    + (result.AnalysisWarningCount > 0 ? " • Состояния прежних анализов перечислены отдельно." : ""), false);
            return result.Path;
        }

        private static async Task AwaitDiagnosticWrites3174Async(Task writer, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (writer == null) return;
            var cancelled = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            using (token.Register(() => cancelled.TrySetResult(true)))
            {
                await Task.WhenAny(writer, cancelled.Task).ConfigureAwait(false);
                token.ThrowIfCancellationRequested();
                // Cancellation abandons only this wait, never the independent
                // writer or playback/recognition operation that produced it.
                await writer.ConfigureAwait(false);
            }
        }
    }
}
