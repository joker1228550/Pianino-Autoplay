using System;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>
    /// Stop owns the cancellation sources that existed when the shortcut was
    /// accepted. Neither a delayed worker nor the UI continuation may cancel a
    /// replacement session. Cancellation callbacks never run on the hook thread.
    /// </summary>
    internal sealed class StudioShortcutStopRequest3123
    {
        private readonly CancellationTokenSource playback, selection, calibration, manual, preview, recognition;
        private readonly PlaybackStopSignal3175 stopSignal;
        private int queued;

        internal StudioShortcutStopRequest3123(CancellationTokenSource playback,
            CancellationTokenSource selection, CancellationTokenSource calibration, PlaybackStopSignal3175 stopSignal = null,
            CancellationTokenSource manual = null, CancellationTokenSource preview = null, CancellationTokenSource recognition = null)
        { this.recognition = recognition; this.preview = preview; this.playback = playback; this.selection = selection; this.calibration = calibration; this.stopSignal = stopSignal; this.manual = manual; }

        internal bool Matches(CancellationTokenSource currentPlayback, CancellationTokenSource currentSelection,
            CancellationTokenSource currentCalibration, CancellationTokenSource currentManual = null, CancellationTokenSource currentPreview = null, CancellationTokenSource currentRecognition = null)
        {
            return ReferenceEquals(playback, currentPlayback) && ReferenceEquals(selection, currentSelection)
                && ReferenceEquals(calibration, currentCalibration) && ReferenceEquals(manual, currentManual) && ReferenceEquals(preview, currentPreview) && ReferenceEquals(recognition, currentRecognition);
        }

        internal bool Queue()
        {
            if ((playback == null && selection == null && calibration == null && manual == null && preview == null && recognition == null)
                || Interlocked.CompareExchange(ref queued, 1, 0) != 0) return false;
            if (ThreadPool.QueueUserWorkItem(state =>
            {
                stopSignal?.Record(PlaybackStopCause3175.Shortcut);
                Cancel(playback); Cancel(selection); Cancel(calibration); Cancel(manual); Cancel(preview); Cancel(recognition);
            })) return true;
            Interlocked.Exchange(ref queued, 0);
            return false;
        }

        private static void Cancel(CancellationTokenSource owner)
        {
            if (owner == null) return;
            try { owner.Cancel(false); }
            catch (ObjectDisposedException) { } // Its completed session already released this owner.
            catch (AggregateException error)
            { System.Diagnostics.Trace.TraceWarning("Keyboard shortcut cancellation: " + error.Message); }
        }
    }
}
