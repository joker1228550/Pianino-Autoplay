using System;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

internal static class PlaybackStopReason3175RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        SongDocument previous = Autoplayer.CaptureDocument();
        var previousSink = Autoplayer.KeyboardSink; var previousFocus = Autoplayer.FocusValidator;
        bool automatic = Autoplayer.AutoTuneKeyboard, loop = Autoplayer.Loop;
        var mode = Autoplayer.KeyboardMode;
        try
        {
            Autoplayer.AutoTuneKeyboard = true; Autoplayer.KeyboardMode = KeyboardPlaybackMode.PreserveTempo;
            Autoplayer.FocusValidator = () => true; Autoplayer.Loop = false;
            foreach (var cause in new[] { PlaybackStopCause3175.StopButton, PlaybackStopCause3175.TabChanged,
                PlaybackStopCause3175.ApplicationClosing, PlaybackStopCause3175.PlaylistNavigation })
            using (var sink = new BlockingSink())
            {
                Autoplayer.KeyboardSink = sink;
                Autoplayer.RestoreDocument(new SongDocument { Notes = "a a a", NormalDelayMs = 70 });
                Task run = Autoplayer.StartPlaybackAsync();
                try
                {
                    if (!sink.Entered.Wait(5000)) throw new TimeoutException("Synthetic dispatch did not start");
                    Autoplayer.StopSong(cause);
                    Autoplayer.StopSong(PlaybackStopCause3175.Shortcut);
                    Autoplayer.StopSong();
                }
                finally { sink.Release.Set(); run.GetAwaiter().GetResult(); }
                var report = Autoplayer.LastPlaybackReport;
                check(report.Status == "stopped" && report.StopCause == PlaybackStopSignal3175.Code(cause)
                    && !report.Reason.Contains("фокус") && sink.Held.Count == 0,
                    "first " + cause + " cancellation survives later requests and releases successfully sent keys");
                string json = new JavaScriptSerializer().Serialize(report);
                check(new JavaScriptSerializer().Deserialize<PlaybackRunReport>(json).StopCause == report.StopCause,
                    "the concrete cancellation cause survives the exported playback report");
            }

            using (var sink = new BlockingSink())
            using (var cancellation = new CancellationTokenSource())
            using (var replacement = new CancellationTokenSource())
            {
                var ownerSignal = new PlaybackStopSignal3175();
                var replacementSignal = new PlaybackStopSignal3175();
                Autoplayer.KeyboardSink = sink;
                Autoplayer.RestoreDocument(new SongDocument { Notes = "a a", NormalDelayMs = 70 });
                using (cancellation.Token.Register(() => Autoplayer.StopSong(ownerSignal.CancellationCause)))
                {
                    Task run = Autoplayer.StartPlaybackAsync();
                    try
                    {
                        if (!sink.Entered.Wait(5000)) throw new TimeoutException("Synthetic shortcut run did not start");
                        var request = new StudioShortcutStopRequest3123(cancellation, null, null, ownerSignal);
                        check(request.Queue() && !request.Queue(), "one accepted shortcut queues one owner cancellation");
                        if (!SpinWait.SpinUntil(() => cancellation.IsCancellationRequested, 5000))
                            throw new TimeoutException("Synthetic shortcut cancellation did not run");
                        check(!replacement.IsCancellationRequested && replacementSignal.Cause == PlaybackStopCause3175.None,
                            "the queued shortcut cannot mark or cancel a replacement session");
                    }
                    finally { sink.Release.Set(); run.GetAwaiter().GetResult(); }
                }
                check(Autoplayer.LastPlaybackReport.StopCause == "stop_shortcut" && sink.Held.Count == 0,
                    "the background shortcut records its cause before its cancellation callback and key cleanup");
            }

            using (var sink = new BlockingSink())
            {
                Autoplayer.KeyboardSink = sink;
                Autoplayer.RestoreDocument(new SongDocument { Notes = "a a", NormalDelayMs = 70 });
                Task run = Autoplayer.StartPlaybackAsync();
                try
                {
                    if (!sink.Entered.Wait(5000)) throw new TimeoutException("Synthetic legacy stop did not start");
                    Autoplayer.StopSong();
                }
                finally { sink.Release.Set(); run.GetAwaiter().GetResult(); }
                check(Autoplayer.LastPlaybackReport.StopCause == "unspecified_cancellation"
                    && !Autoplayer.LastPlaybackReport.Reason.Contains("фокус"),
                    "a legacy cancellation is honestly unspecified instead of being called focus loss");

                Autoplayer.RestoreDocument(new SongDocument { Notes = "a", NormalDelayMs = 40 });
                Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
                check(Autoplayer.LastPlaybackReport.StopCause == "completed" && Autoplayer.LastPlaybackReport.Status == "completed",
                    "a completed replacement run never inherits the preceding stop request");
                Autoplayer.FocusValidator = () => false;
                Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
                check(Autoplayer.LastPlaybackReport.StopCause == "target_focus_lost" && Autoplayer.LastPlaybackReport.Status == "error",
                    "actual target loss uses the existing focus exception and its distinct diagnostic cause");
            }
        }
        finally
        {
            Autoplayer.StopPlaybackAsync().GetAwaiter().GetResult();
            Autoplayer.KeyboardSink = previousSink; Autoplayer.FocusValidator = previousFocus;
            Autoplayer.RestoreDocument(previous); Autoplayer.AutoTuneKeyboard = automatic;
            Autoplayer.KeyboardMode = mode; Autoplayer.Loop = loop;
        }
    }

    private sealed class BlockingSink : IKeyboardSink, IDisposable
    {
        internal readonly ManualResetEventSlim Entered = new ManualResetEventSlim();
        internal readonly ManualResetEventSlim Release = new ManualResetEventSlim();
        internal readonly HashSet<VirtualKeyCode> Held = new HashSet<VirtualKeyCode>();
        public void KeyDown(VirtualKeyCode key)
        {
            Held.Add(key); Entered.Set();
            if (!Release.Wait(5000)) throw new TimeoutException("Synthetic sink was not released");
        }
        public void KeyUp(VirtualKeyCode key) { Held.Remove(key); }
        public void Dispose() { Entered.Dispose(); Release.Dispose(); }
    }
}
