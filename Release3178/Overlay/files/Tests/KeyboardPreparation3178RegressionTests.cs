using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using WindowsInput.Native;

internal static class KeyboardPreparation3178RegressionTests
{
    private sealed class Clock : IPlaybackClock
    {
        internal int Jitter;
        public double ElapsedMilliseconds { get; private set; }
        public void Restart() { ElapsedMilliseconds = 0; }
        public Task DelayAsync(int milliseconds, CancellationToken token)
        { token.ThrowIfCancellationRequested(); ElapsedMilliseconds += milliseconds + Jitter; return Task.FromResult(0); }
    }
    private sealed class Keys : IKeyboardSink
    {
        internal readonly List<double> Attacks = new List<double>();
        internal readonly Dictionary<VirtualKeyCode, double> Held = new Dictionary<VirtualKeyCode, double>();
        internal double MinimumHold = double.PositiveInfinity, MinimumGap = double.PositiveInfinity;
        private readonly Dictionary<VirtualKeyCode, double> released = new Dictionary<VirtualKeyCode, double>();
        private readonly Clock clock;
        internal Keys(Clock clock) { this.clock = clock; }
        public void KeyDown(VirtualKeyCode key)
        {
            if (key == VirtualKeyCode.LSHIFT) throw new InvalidOperationException("The synthetic C-only score cannot press Shift.");
            if (Held.ContainsKey(key)) throw new InvalidOperationException("Duplicate note down.");
            double previous;
            if (released.TryGetValue(key, out previous)) MinimumGap = Math.Min(MinimumGap, clock.ElapsedMilliseconds - previous);
            Held.Add(key, clock.ElapsedMilliseconds); Attacks.Add(clock.ElapsedMilliseconds);
        }
        public void KeyUp(VirtualKeyCode key)
        {
            double started;
            if (Held.TryGetValue(key, out started))
            { MinimumHold = Math.Min(MinimumHold, clock.ElapsedMilliseconds - started); Held.Remove(key); released[key] = clock.ElapsedMilliseconds; }
        }
    }

    public static void Run(Action<bool, string> check)
    {
        var source = DenseFixture(); string original = Json(source);
        var before = KeyboardArrangement3175.Prepare(source, CancellationToken.None);
        check(before.Analysis.IsOverloaded && Math.Abs(before.Analysis.MaxOnsetLatenessMs - 386.2) < .000001
            && before.Analysis.HoldMs == 20 && before.Analysis.KeyGapMs == 8 && before.Analysis.ModifierLeadMs == 2,
            "3178 controlled dense score reproduces the logged 386.2 ms refusal with the same 20/2/8 ms thresholds");
        check(before.MergedAttacks == 0 && before.ShiftedAttacks == 0 && !before.ProfileChanged,
            "3178 the old preparation has no grouping change to offer and remains overloaded");
        foreach (bool automatic in new[] { true, false })
        {
            var result = KeyboardArrangement3175.PrepareForReview(source, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, automatic);
            check(!result.Analysis.IsOverloaded && result.Analysis.DispatchFeasibilityVerified && result.TempoChanged
                && result.Analysis.EffectiveTempoPercent < result.OriginalTempoPercent && result.HasChanges,
                "3178 reviewed " + (automatic ? "automatic" : "manual") + " preparation proposes an actually verified document tempo");
            check(result.ResultNoteCount == 21 && result.MergedAttacks == 0 && result.ShiftedAttacks == 0
                && Json(result.Prepared.Document.TimedNotes) == Json(source.TimedNotes)
                && Json(result.Prepared.Document.MidiEvents) == Json(source.MidiEvents)
                && result.Prepared.Document.SingleKeyHoldMs == source.SingleKeyHoldMs
                && result.Prepared.Document.ChordInternalDelayMs == source.ChordInternalDelayMs
                && Json(source) == original,
                "3178 tempo recovery retains every pitch/attack, the original MIDI, selected manual timings and the untouched source");
            foreach (int jitter in new[] { 0, 1, 2 })
            {
                var clock = new Clock { Jitter = jitter }; var sink = new Keys(clock);
                // Rebuild the production plan, as a later Play does; do not inject
                // the preparation's analysis or substitute the playback engine.
                var engine = new PlaybackEngine(result.Prepared, sink, true, () => true, CancellationToken.None,
                    _ => { }, _ => { }, _ => { }, clock, autoTuneKeyboard: automatic);
                engine.RunAsync(false).GetAwaiter().GetResult();
                double scale = (double)result.Prepared.Document.NormalDelayMs / result.Prepared.Document.TimingReferenceNormalMs;
                double maximum = sink.Attacks.Select((time, index) => time - source.TimedNotes[index].StartMs * scale).Max();
                check(sink.Attacks.Count == 21 && sink.Held.Count == 0 && sink.MinimumHold >= 20 && sink.MinimumGap >= 8
                    && maximum <= KeyboardPlaybackPlan.MaximumAcceptedLatenessMs,
                    "3178 all 21 attacks execute and release within the unchanged lateness bound at jitter " + jitter + " ms, automatic=" + automatic);
            }
            string directory = Path.Combine(Path.GetTempPath(), "pianino-reviewed-tempo3178-" + Guid.NewGuid().ToString("N"));
            try
            {
                Directory.CreateDirectory(directory); string file = Path.Combine(directory, "prepared.autoplay");
                SongDocumentCodec.SaveAtomic(file, result.Prepared.Document);
                var reopened = SongFileImport3173.Prepare(file, null, CancellationToken.None, true);
                var plan = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(reopened, false), reopened.Document, automatic);
                double serializationDelta = reopened.Document.MidiEvents.Count == source.MidiEvents.Count
                    ? reopened.Document.MidiEvents.Zip(source.MidiEvents, (a, b) => Math.Abs(a.TimeMs - b.TimeMs)).Max()
                    : double.PositiveInfinity;
                Console.WriteLine("PREPARATION_SAVE_ROUNDTRIP automatic=" + automatic + " playable=" + !plan.Analysis.IsOverloaded
                    + " delay_preserved=" + (reopened.Document.NormalDelayMs == result.Prepared.Document.NormalDelayMs)
                    + " maximum_midi_time_roundtrip_ms=" + serializationDelta.ToString("R", System.Globalization.CultureInfo.InvariantCulture));
                check(!plan.Analysis.IsOverloaded && reopened.Document.NormalDelayMs == result.Prepared.Document.NormalDelayMs
                    && reopened.Document.MidiEvents.Count == source.MidiEvents.Count
                    && reopened.Document.MidiEvents.Zip(source.MidiEvents, (a, b) => a.Status == b.Status && a.Data1 == b.Data1
                        && a.Data2 == b.Data2 && a.TrackIndex == b.TrackIndex && Math.Abs(a.TimeMs - b.TimeMs) < .000000001).All(value => value),
                    "3178 the reviewed playable tempo survives saving/reopening without changing the source MIDI");
                check(Json(reopened.Document.TimedNotes) == Json(SongDocumentCodec.Load(file).TimedNotes)
                    && reopened.Document.KeyboardAdaptationVersion == 1,
                    "3178 the actual playlist/file importer preserves the reviewed keyboard projection instead of regenerating the original overload");
            }
            finally { if (Directory.Exists(directory)) Directory.Delete(directory, true); }
        }
        var sparse = DenseFixture();
        for (int i = 0; i < sparse.TimedNotes.Count; i++) sparse.TimedNotes[i].StartMs = 100 + i * 100;
        sparse.DurationMs = 2500; sparse.Notes = SongDocumentCodec.BuildTimedNotation(sparse.TimedNotes);
        var unchanged = KeyboardArrangement3175.PrepareForReview(sparse, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
        check(!unchanged.Analysis.IsOverloaded && !unchanged.TempoChanged && unchanged.Analysis.EffectiveTempoPercent == 100,
            "3178 a feasible score keeps its existing tempo without an unsolicited slowdown");
        using (var cancelled = new CancellationTokenSource())
        {
            cancelled.Cancel(); bool stopped = false;
            try { KeyboardArrangement3175.PrepareForReview(source, cancelled.Token, KeyboardPlaybackMode.PreserveTempo, true); }
            catch (OperationCanceledException) { stopped = true; }
            check(stopped && Json(source) == original, "3178 cancelled preparation leaves no partial change in the source");
        }
    }

    internal static SongDocument DenseFixture()
    {
        char key; PianoKeyboardLayout.TryGetCharacter(60, out key);
        var notes = Enumerable.Range(0, 21).Select(i => new TimedNoteEvent { StartMs = 100 + i * 12.69,
            DurationMs = 5, MidiNoteNumber = 60, Character = key, Velocity = 90 }).ToList();
        var midi = notes.SelectMany(n => new[] {
            new TimedMidiEvent { TimeMs = n.StartMs, Status = 0x90, Data1 = 60, Data2 = 90 },
            new TimedMidiEvent { TimeMs = n.StartMs + n.DurationMs, Status = 0x80, Data1 = 60, Data2 = 0 } }).OrderBy(n => n.TimeMs).ToList();
        return new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes, MidiEvents = midi,
            NormalDelayMs = 200, FastDelayMs = 100, TimingReferenceNormalMs = 200, DurationMs = 1000,
            SingleKeyHoldMs = 20, ChordInternalDelayMs = 2,
            ExecutionProfile = new KeyboardExecutionProfile { Name = "Synthetic log thresholds", MinimumHoldMs = 20,
                MinimumKeyGapMs = 8, MinimumModifierLeadMs = 2 } };
    }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 20000000 }.Serialize(value); }
}
