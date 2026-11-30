using System;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // The common window owns only its export/test operation. Recording,
    // recognition and Studio playback remain owned by the main application.
    internal sealed class DiagnosticHubActions3174
    {
        internal Func<object, string, CancellationToken, Task<string>> SaveFullReportAsync;
        internal Action OpenDataFolder;
        internal Func<Task> ClearCacheAsync;
        internal Func<Task> ToggleProblemRecordingAsync;
        internal Func<Task> AudioActionAsync;
        internal Func<Task> OpenAudioResultAsync;
        internal Func<string> StatusText;
        internal Func<string> AudioActionText;
        internal Func<bool> IsRecordingProblem;
        internal Func<bool> IsAudioCaptureRunning;
        internal Func<bool> CanRunChecks;
        internal Func<PlaybackRunReport> LatestPlaybackReport;
    }
}
