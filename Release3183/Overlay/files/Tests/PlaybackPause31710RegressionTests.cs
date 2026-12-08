using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class PlaybackPause31710RegressionTests
{
    private sealed class Clock : IPlaybackClock
    {
        private readonly object gate = new object();
        private double now;
        public double ElapsedMilliseconds { get { lock (gate) return now; } }
        public void Restart() { lock (gate) now = 0; }
        internal void Advance(double amount) { lock (gate) now += amount; }
        public Task DelayAsync(int milliseconds, CancellationToken token)
        { token.ThrowIfCancellationRequested(); Advance(milliseconds); return Task.CompletedTask; }
    }
    private class Sink : IKeyboardSink
    {
        internal PlaybackEngine Engine;
        internal Action FirstAttack;
        internal readonly List<Tuple<VirtualKeyCode, bool, double>> Events = new List<Tuple<VirtualKeyCode, bool, double>>();
        internal readonly HashSet<VirtualKeyCode> Held = new HashSet<VirtualKeyCode>();
        internal int Duplicates, ShiftUnderNotes, Attacks;
        internal bool FailFirstRelease;
        public void KeyDown(VirtualKeyCode key)
        {
            lock (Events)
            {
                if (key == VirtualKeyCode.LSHIFT && Held.Any(k => k != VirtualKeyCode.LSHIFT)) ShiftUnderNotes++;
                if (!Held.Add(key)) Duplicates++;
                Events.Add(Tuple.Create(key, true, Engine.PositionMs));
                if (key != VirtualKeyCode.LSHIFT && ++Attacks == 1) FirstAttack?.Invoke();
            }
        }
        public void KeyUp(VirtualKeyCode key)
        {
            lock (Events)
            {
                if (FailFirstRelease) { FailFirstRelease = false; throw new InvalidOperationException("Pause release fixture"); }
                if (key == VirtualKeyCode.LSHIFT && Held.Any(k => k != VirtualKeyCode.LSHIFT)) ShiftUnderNotes++;
                if (!Held.Remove(key)) Duplicates++;
                Events.Add(Tuple.Create(key, false, Engine.PositionMs));
            }
        }
        internal int EventCount { get { lock (Events) return Events.Count; } }
        internal int HeldCount { get { lock (Events) return Held.Count; } }
    }
    private sealed class BatchSink : Sink, IKeyboardBatchSink
    {
        public void SendBatch(IReadOnlyList<KeyboardInput> inputs)
        { foreach (var input in inputs) if (input.Down) KeyDown(input.Key); else KeyUp(input.Key); }
    }

    internal static void Run(Action<bool, string> check)
    {
        CheckBindings(check); CheckEdges(check);
        foreach (var mode in new[] { KeyboardPlaybackMode.PreserveTempo, KeyboardPlaybackMode.ReliableInput })
            foreach (bool batching in new[] { false, true }) CheckTransport(check, mode, batching, false, false);
        CheckTransport(check, KeyboardPlaybackMode.PreserveTempo, true, true, false);
        CheckTransport(check, KeyboardPlaybackMode.PreserveTempo, true, false, true);
        CheckOwnerFocus(check);
        foreach (var mode in new[] { KeyboardPlaybackMode.PreserveTempo, KeyboardPlaybackMode.ReliableInput })
        {
            CheckBackgroundPause3183(check, mode, true, false);
            CheckBackgroundPause3183(check, mode, false, false);
            CheckBackgroundPause3183(check, mode, false, true);
        }
        CheckReleaseFailure(check);
        CheckMajestic(check);
    }

    private static void CheckBindings(Action<bool, string> check)
    {
        Keys start, stop, pause;
        StudioHotkeyDefaults31710.Resolve("F2", "F3", "F3", 0, out start, out stop, out pause);
        check(start == Keys.F2 && pause == Keys.F3 && stop == Keys.F4,
            "31710 the historical default pair migrates to F2 start, F3 pause and F4 Stop");
        StudioHotkeyDefaults31710.Resolve("F4", "F3", "F3", 0, out start, out stop, out pause);
        check(start == Keys.F4 && stop == Keys.F3 && pause == Keys.F5,
            "31710 both custom bindings survive and pause chooses the first unoccupied function key");
        StudioHotkeyDefaults31710.Resolve("F8", "F9", "F10", 1, out start, out stop, out pause);
        check(start == Keys.F8 && stop == Keys.F9 && pause == Keys.F10,
            "31710 explicitly saved start/pause/stop assignments remain unchanged");
        StudioHotkeyDefaults31710.Resolve("F2", "F3", "F4", 1, out start, out stop, out pause);
        check(stop == Keys.F3 && pause == Keys.F4, "31710 a post-migration deliberate F3 Stop is not migrated again");
    }

    private static void CheckEdges(Action<bool, string> check)
    {
        using (var hook = new GlobalKeyboardHook(false))
        {
            int toggles = 0; hook.HookedKeys.Add(Keys.F3);
            hook.KeyDown += (sender, args) => { toggles++; args.Handled = true; };
            var data = new GlobalKeyboardHook.KeyboardHookData { VirtualKey = (uint)Keys.F3 };
            hook.ProcessKeyMessage(0x100, data);
            for (int i = 0; i < 20; i++) hook.ProcessKeyMessage(0x100, data);
            check(toggles == 1, "31710 holding F3 cannot repeatedly pause/resume from native autorepeat");
            hook.ProcessKeyMessage(0x101, data); hook.ProcessKeyMessage(0x100, data); hook.ProcessKeyMessage(0x101, data);
            check(toggles == 2, "31710 releasing and pressing F3 again generates exactly one resume command");
        }
    }

    private static PreparedSongDocument Score(bool majestic = false)
    {
        var notes = majestic ? new List<TimedNoteEvent> { Note(0, 7000, 60), Note(7200, 200, 64) }
            : new List<TimedNoteEvent> { Note(0, 500, 61), Note(600, 300, 63), Note(1100, 300, 60) };
        var source = new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes,
            DurationMs = majestic ? 7500 : 1500, NormalDelayMs = 200, FastDelayMs = 100, TimingReferenceNormalMs = 200,
            SingleKeyHoldMs = 25, ChordInternalDelayMs = 2, MaxNotesPerBurst = 5, BurstGapMs = 8, KeyboardAdaptationVersion = 1,
            ExecutionProfile = new KeyboardExecutionProfile { MinimumHoldMs = 20, MinimumKeyGapMs = 8, MinimumModifierLeadMs = 2 } };
        var prepared = SongDocumentCodec.Prepare(source);
        if (majestic) { int added; prepared = MajesticSustain3179.Prepare(prepared, CancellationToken.None, out added); }
        return prepared;
    }
    private static TimedNoteEvent Note(double start, double duration, int pitch)
    {
        char character; PianoKeyboardLayout.TryGetCharacter(pitch, out character);
        return new TimedNoteEvent { StartMs = start, DurationMs = duration, MidiNoteNumber = pitch, Character = character, Velocity = 90 };
    }

    private static void CheckTransport(Action<bool, string> check, KeyboardPlaybackMode mode, bool batching, bool cancel, bool loseFocus)
    {
        var clock = new Clock(); Sink sink = batching ? (Sink)new BatchSink() : new Sink();
        using (var cancellation = new CancellationTokenSource())
        {
            bool focused = true;
            var engine = new PlaybackEngine(Score(), sink, true, () => focused, cancellation.Token,
                null, null, null, clock, keyboardMode: mode);
            sink.Engine = engine; sink.FirstAttack = () => engine.RequestPause31710();
            Task running = Task.Run(() => engine.RunAsync(false));
            try
            {
                AwaitPause(engine, running);
                double position = engine.PositionMs; int events = sink.EventCount;
                check(position < 100 && sink.HeldCount == 0, "31710 " + mode + "/batch=" + batching + " pause releases the current note and Shift before acknowledgement");
                clock.Advance(10000);
                check(engine.PositionMs == position && sink.EventCount == events && !running.IsCompleted,
                    "31710 a ten-second pause freezes the musical position and dispatches no input");
                if (cancel) cancellation.Cancel();
                else { focused = !loseFocus; engine.Resume31710(); }
                Exception error = Finish(running);
                if (cancel) check(error is OperationCanceledException, "31710 Stop cancels a paused worker promptly");
                else if (loseFocus) check(error is AutoplayerTargetNotFoundException && sink.Attacks == 1,
                    "31710 resume into another window fails before sending another note");
                else
                {
                    check(error == null && sink.Attacks == engine.PreparedKeyboardPlan.Analysis.PhysicalNoteCount,
                        "31710 resume keeps the original attack count and completes the same immutable score: " + error);
                    check(engine.MaximumKeyboardLatenessMs < 100 && engine.KeyboardRecoveryCount == 0 && engine.StableInputPauseCount == 0,
                        "31710 user pause adds no catch-up burst, scheduling recovery or stable-input drift");
                    check(sink.Events.Where(e => e.Item2 && e.Item1 != VirtualKeyCode.LSHIFT).Skip(1).All(e => e.Item3 >= 600),
                        "31710 a released current note is never immediately reattacked on resume");
                }
                check(sink.HeldCount == 0 && sink.Duplicates == 0 && sink.ShiftUnderNotes == 0,
                    "31710 pause/resume/stop balances physical input without duplicate Up or Shift changes under held notes");
                check(!engine.RequestPause31710() && !engine.Resume31710(),
                    "31710 a completed session rejects a delayed transport command");
            }
            finally { cancellation.Cancel(); Finish(running); }
        }
    }

    private static void CheckOwnerFocus(Action<bool, string> check)
    {
        var clock = new Clock(); var sink = new BatchSink(); bool inGame = true;
        using (var cancellation = new CancellationTokenSource())
        {
            var engine = new PlaybackEngine(Score(), sink, true, () => inGame, cancellation.Token,
                null, null, null, clock, pauseForOwnerFocus31710: () => !inGame);
            sink.Engine = engine; sink.FirstAttack = () => inGame = false;
            Task running = Task.Run(() => engine.RunAsync(false));
            try
            {
                AwaitPause(engine, running);
                check(sink.HeldCount == 0 && engine.IsPaused31710,
                    "31710 returning to the owner application safely pauses the worker for the main Pause button");
                inGame = true; engine.Resume31710();
                check(Finish(running) == null && sink.Duplicates == 0,
                    "31710 returning to the same captured game resumes the owner-focus pause safely");
            }
            finally { cancellation.Cancel(); Finish(running); }
        }
    }

    private static void CheckBackgroundPause3183(Action<bool, string> check, KeyboardPlaybackMode mode, bool explicitPause, bool closeTarget)
    {
        var clock = new Clock(); var sink = new BatchSink();
        // 0 foreground; 1 alive in background; 2 closed/replaced.
        int target = 0;
        using (var cancellation = new CancellationTokenSource())
        {
            var engine = new PlaybackEngine(Score(), sink, true, () => Volatile.Read(ref target) == 0,
                cancellation.Token, null, null, null, clock, keyboardMode: mode,
                pauseForOwnerFocus31710: () => Volatile.Read(ref target) != 2);
            sink.Engine = engine;
            sink.FirstAttack = () => { if (explicitPause) engine.RequestPause31710(); else Volatile.Write(ref target, 1); };
            Task running = Task.Run(() => engine.RunAsync(false));
            try
            {
                AwaitPause(engine, running);
                Volatile.Write(ref target, 1);
                double position = engine.PositionMs; int events = sink.EventCount;
                clock.Advance(20000); Thread.Sleep(80);
                check(engine.IsPauseAcknowledged31710 && engine.IsPaused31710 && !running.IsCompleted
                    && position == engine.PositionMs && events == sink.EventCount && sink.HeldCount == 0,
                    "3183 " + mode + "/explicit=" + explicitPause + ": live background target retains the same frozen session without input");
                if (closeTarget)
                {
                    Volatile.Write(ref target, 2);
                    check(Finish(running) is AutoplayerTargetNotFoundException && sink.HeldCount == 0 && sink.EventCount == events,
                        "3183 " + mode + ": a closed/replaced paused target terminates safely without more attacks");
                    return;
                }
                check(!engine.Resume31710() && engine.IsPaused31710 && sink.EventCount == events,
                    "3183 " + mode + ": a premature resume cannot send input to another window");
                Volatile.Write(ref target, 0); Thread.Sleep(60);
                check(engine.IsPaused31710 && engine.PositionMs == position && sink.EventCount == events,
                    "3183 " + mode + ": foreground restoration alone never starts playback");
                check(engine.Resume31710() && Finish(running) == null && sink.HeldCount == 0
                    && sink.Attacks == engine.PreparedKeyboardPlan.Analysis.PhysicalNoteCount
                    && sink.Duplicates == 0 && sink.ShiftUnderNotes == 0,
                    "3183 " + mode + ": explicit resume completes the original score once without duplicate attacks");
                check(engine.KeyboardRecoveryCount == 0 && engine.StableInputPauseCount == 0 && engine.MaximumKeyboardLatenessMs < 100,
                    "3183 " + mode + ": long background pause adds no recovery or catch-up burst");
            }
            finally { cancellation.Cancel(); Finish(running); }
        }
    }

    private static void CheckMajestic(Action<bool, string> check)
    {
        var clock = new Clock(); var sink = new BatchSink(); var prepared = Score(true);
        using (var cancellation = new CancellationTokenSource())
        {
            var engine = new PlaybackEngine(prepared, sink, true, () => true, cancellation.Token, null, null, null, clock);
            sink.Engine = engine; sink.FirstAttack = () => engine.RequestPause31710();
            Task running = Task.Run(() => engine.RunAsync(false));
            try
            {
                AwaitPause(engine, running); clock.Advance(15000); engine.Resume31710();
                Exception error = Finish(running);
                var attacks = sink.Events.Where(e => e.Item2 && e.Item1 != VirtualKeyCode.LSHIFT).Select(e => e.Item3).ToArray();
                check(error == null && sink.Attacks == prepared.Document.TimedNotes.Count && attacks.Skip(1).First() >= 2000,
                    "31710 Majestic pause neither restarts a sustained note nor adds automatic repeat attacks");
                check(sink.HeldCount == 0 && sink.Duplicates == 0,
                    "31710 the reviewed Majestic repeat plan remains balanced after a long pause");
            }
            finally { cancellation.Cancel(); Finish(running); }
        }
    }

    private static void CheckReleaseFailure(Action<bool, string> check)
    {
        var clock = new Clock(); var sink = new BatchSink { FailFirstRelease = true };
        using (var cancellation = new CancellationTokenSource())
        {
            var engine = new PlaybackEngine(Score(), sink, true, () => true, cancellation.Token, null, null, null, clock);
            sink.Engine = engine; sink.FirstAttack = () => engine.RequestPause31710();
            Task running = Task.Run(() => engine.RunAsync(false));
            try
            {
                Exception error = Finish(running);
                check(error is AutoplayerException && sink.Attacks == 1 && sink.HeldCount == 0 && !engine.Resume31710(),
                    "31710 an uncertain pause release aborts resume and retries cleanup instead of sending later notes");
            }
            finally { cancellation.Cancel(); Finish(running); }
        }
    }

    private static void AwaitPause(PlaybackEngine engine, Task running)
    {
        if (!SpinWait.SpinUntil(() => engine.IsPauseAcknowledged31710 || running.IsCompleted, 5000))
            throw new TimeoutException("Playback did not acknowledge pause.");
        if (!engine.IsPauseAcknowledged31710) throw new InvalidOperationException("Playback completed before pause.", Finish(running));
    }
    private static Exception Finish(Task running)
    {
        if (!SpinWait.SpinUntil(() => running.IsCompleted, 5000)) throw new TimeoutException("Playback did not complete.");
        try { running.GetAwaiter().GetResult(); return null; } catch (Exception error) { return error; }
    }
}
