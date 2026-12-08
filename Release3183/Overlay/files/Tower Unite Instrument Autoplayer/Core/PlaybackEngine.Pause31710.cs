using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed partial class PlaybackEngine
    {
        private readonly object userPauseGate31710 = new object();
        private readonly HashSet<VirtualKeyCode> pauseReleasedKeys31710 = new HashSet<VirtualKeyCode>();
        private readonly PausablePlaybackClock31710 transportClock31710;
        private readonly IPlaybackClock sourceClock31710;
        private readonly Func<bool> pauseForOwnerFocus31710;
        private bool userPauseRequested31710, userPauseAcknowledged31710, transportCompleted31710;
        private bool insideKeyboardDispatch31710;

        internal bool IsPaused31710 { get { lock (userPauseGate31710) return userPauseRequested31710 && !transportCompleted31710; } }
        internal bool IsPauseAcknowledged31710 { get { lock (userPauseGate31710) return userPauseAcknowledged31710; } }
        internal bool RequestPause31710()
        {
            lock (userPauseGate31710)
            {
                if (transportCompleted31710 || cancellation.IsCancellationRequested) return false;
                userPauseRequested31710 = true; return true;
            }
        }
        internal bool Resume31710()
        {
            lock (userPauseGate31710)
            {
                if (transportCompleted31710 || cancellation.IsCancellationRequested || !userPauseRequested31710) return false;
                // A resume request must not unfreeze the musical clock while
                // the same live target is still in the background.
                if (sendExternal && outputRoute == PlaybackOutputRoute.Keyboard && focusValidator != null
                    && !focusValidator() && pauseForOwnerFocus31710 != null && pauseForOwnerFocus31710()) return false;
                userPauseRequested31710 = false; Monitor.PulseAll(userPauseGate31710); return true;
            }
        }

        // Only the playback worker owns keyboard cleanup. Never run SendInput,
        // callbacks, cancellation or a blocking wait on the native hook thread.
        private void ProcessUserPause31710()
        {
            lock (userPauseGate31710)
            {
                if (!userPauseRequested31710) return;
                transportClock31710.Pause();
            }
            foreach (VirtualKeyCode key in pressedKeys) pauseReleasedKeys31710.Add(key);
            var released = pressedKeys.ToArray();
            double position = clock.ElapsedMilliseconds;
            ReleaseAll(false);
            foreach (VirtualKeyCode key in released)
                if (key != VirtualKeyCode.LSHIFT) actualUpTimes[key] = position;
            modifierChangedAt = position;
            try
            {
                lock (userPauseGate31710)
                {
                    userPauseAcknowledged31710 = true;
                    while (userPauseRequested31710)
                    {
                        cancellation.ThrowIfCancellationRequested();
                        if (sendExternal && outputRoute == PlaybackOutputRoute.Keyboard && focusValidator != null
                            && !focusValidator() && (pauseForOwnerFocus31710 == null || !pauseForOwnerFocus31710()))
                            throw new AutoplayerTargetNotFoundException("Целевое окно потеряло фокус во время паузы. Воспроизведение остановлено.");
                        Monitor.Wait(userPauseGate31710, 20);
                    }
                }
                cancellation.ThrowIfCancellationRequested();
            }
            finally
            {
                lock (userPauseGate31710)
                { transportClock31710.Resume(); userPauseAcknowledged31710 = false; }
            }
        }

        private IEnumerable<VirtualKeyCode> PlannedHeldKeys31710()
        { return pauseReleasedKeys31710.Count == 0 ? pressedKeys : pressedKeys.Concat(pauseReleasedKeys31710); }

        // The current note ends at Pause. Its later planned Up is consumed without
        // a second physical Up, and no held note is reattacked on Resume. Shift alone
        // may be restored, with its normal lead time, for a NEW upper-register note.
        private async Task RestoreShiftForNewAttack31710Async(ScheduledAction batch)
        {
            while (pauseReleasedKeys31710.Contains(VirtualKeyCode.LSHIFT))
            {
                bool shift = true, needed = false;
                foreach (PlannedKeyAction action in batch.Keys)
                    if (action.Key == VirtualKeyCode.LSHIFT) shift = action.Down;
                    else if (action.Down && shift) needed = true;
                if (!needed) return;
                CheckRunning(); ProcessUserPause31710(); CheckRunning();
                transportClock31710.BeginModifierAlignment();
                try
                {
                    pressedKeys.Add(VirtualKeyCode.LSHIFT);
                    try { keyboard.KeyDown(VirtualKeyCode.LSHIFT); }
                    catch
                    {
                        DispatchFailed = true;
                        if (inputTrace3175 != null) inputTrace3175.RecordUncertainSendAt(Stopwatch.GetTimestamp(), CompletedPasses + 1, false);
                        throw;
                    }
                    pauseReleasedKeys31710.Remove(VirtualKeyCode.LSHIFT);
                    long timestamp = Stopwatch.GetTimestamp();
                    int traceBatch = inputTrace3175 == null ? 0 : inputTrace3175.BeginSuccessfulSend();
                    if (inputTrace3175 != null) inputTrace3175.RecordAt((int)VirtualKeyCode.LSHIFT, true,
                        batch.TimeMs, CompletedPasses + 1, traceBatch, timestamp, false);
                    if (AcousticTrace != null) AcousticTrace.RecordAt(VirtualKeyCode.LSHIFT, true,
                        batch.TimeMs, CompletedPasses + 1, timestamp);
                    // This is resume preparation, not musical elapsed time. Even
                    // a long explicitly configured Shift lead cannot create a late
                    // note/catch-up burst. A second Pause remains cancellable here.
                    double deadline = sourceClock31710.ElapsedMilliseconds + keyboardPlan.Analysis.ModifierLeadMs;
                    while (sourceClock31710.ElapsedMilliseconds < deadline)
                    {
                        ProcessUserPause31710(); CheckRunning();
                        if (pauseReleasedKeys31710.Contains(VirtualKeyCode.LSHIFT)) break;
                        int delay = Math.Max(1, (int)Math.Ceiling(Math.Min(20, deadline - sourceClock31710.ElapsedMilliseconds)));
                        await sourceClock31710.DelayAsync(delay, cancellation).ConfigureAwait(false);
                    }
                    modifierChangedAt = clock.ElapsedMilliseconds - keyboardPlan.Analysis.ModifierLeadMs;
                }
                finally { transportClock31710.EndModifierAlignment(); }
            }
        }

        private ScheduledAction PauseAdjustedBatch31710(ScheduledAction original)
        {
            if (pauseReleasedKeys31710.Count == 0) return original;
            List<PlannedKeyAction> dispatch = null;
            for (int i = 0; i < original.Keys.Count; i++)
            {
                PlannedKeyAction action = original.Keys[i];
                if (!action.Down && pauseReleasedKeys31710.Remove(action.Key))
                {
                    if (dispatch == null)
                    { dispatch = new List<PlannedKeyAction>(); for (int j = 0; j < i; j++) dispatch.Add(original.Keys[j]); }
                }
                else if (dispatch != null) dispatch.Add(action);
            }
            return dispatch == null ? original : new ScheduledAction { TimeMs = original.TimeMs,
                Kind = original.Kind, Order = original.Order, Keys = new KeyRange(dispatch, 0, dispatch.Count) };
        }
    }
}
