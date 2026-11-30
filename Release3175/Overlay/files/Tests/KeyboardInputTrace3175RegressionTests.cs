using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using WindowsInput.Native;

// Synthetic timestamps and fake senders only. These checks never send native
// input and cannot establish when a game received or sounded a note.
internal static class KeyboardInputTrace3175RegressionTests
{
    private sealed class Clock : IPlaybackClock
    {
        public double ElapsedMilliseconds { get; private set; }
        public void Restart() { ElapsedMilliseconds = 0; }
        public Task DelayAsync(int milliseconds, CancellationToken token)
        { token.ThrowIfCancellationRequested(); ElapsedMilliseconds += milliseconds; return Task.CompletedTask; }
    }

    private class Sink : IKeyboardSink
    {
        internal int NoteDowns, FailAt, SuccessfulEvents;
        internal CancellationTokenSource CancelAfterDown;
        public void KeyDown(VirtualKeyCode key)
        {
            if (key != VirtualKeyCode.LSHIFT && ++NoteDowns == FailAt)
                throw new InvalidOperationException("Owned partial dispatch fixture");
            SuccessfulEvents++;
            if (key != VirtualKeyCode.LSHIFT && CancelAfterDown != null) CancelAfterDown.Cancel();
        }
        public void KeyUp(VirtualKeyCode key) { SuccessfulEvents++; }
    }

    private sealed class BatchSink : Sink, IKeyboardBatchSink
    {
        internal bool Partial;
        internal readonly List<int> SuccessfulBatchSizes = new List<int>();
        public void SendBatch(IReadOnlyList<KeyboardInput> inputs)
        {
            if (Partial) throw new InvalidOperationException("Owned possibly partial native batch fixture");
            foreach (var input in inputs)
            {
                if (input.Down) KeyDown(input.Key); else KeyUp(input.Key);
            }
            SuccessfulBatchSizes.Add(inputs.Count);
        }
    }

    internal static void Run(Action<bool, string> check)
    {
        var collector = KnownFixture();
        var trace = collector.Snapshot();
        check(trace.Transitions.Count == 6 && trace.ObservedEvents == 6 && trace.ObservedSendCalls == 6
            && trace.Transitions[0].CompletionMs == 0 && trace.Transitions[1].CompletionMs == 2
            && trace.Transitions[1].IntendedOnsetMs == 1000,
            "3175 API completion time is monotonic and independent from intended song onset");
        check(trace.Timing.Hold.KnownCount == 2 && trace.Timing.Hold.MinimumMs == 20
            && trace.Timing.Hold.KnownMedianMs == 20 && trace.Timing.Hold.KnownP95Ms == 20,
            "3175 paired synthetic Down/Up calls measure both 20-ms holds");
        check(trace.Timing.SameKeyGap.KnownCount == 1 && trace.Timing.SameKeyGap.MinimumMs == 8
            && trace.Timing.ModifierLead.KnownCount == 2 && trace.Timing.ModifierLead.MinimumMs == 2
            && trace.Timing.RecordedModifierTransitions == 2 && trace.Timing.CompleteObservation,
            "3175 same-key release gap and Shift lead come from actual separate API completions");
        check(!trace.GameReceiptMeasured && trace.TimestampMeaning.Contains("game receipt are not observed"),
            "3175 sender telemetry makes no claim of operating-system insertion time or game receipt");
        trace.Transitions[1].CompletionMs = 9999;
        trace.Timing.Hold.MinimumMs = -1;
        check(collector.Snapshot().Transitions[1].CompletionMs == 2 && collector.Snapshot().Timing.Hold.MinimumMs == 20,
            "3175 exported trace and timing are independent snapshots of bounded worker memory");

        var batched = new KeyboardInputTraceCollector3175(0, 1000, 16);
        int downBatch = batched.BeginSuccessfulSend();
        batched.RecordAt(65, true, 0, 1, downBatch, 10, false);
        batched.RecordAt(68, true, 0, 1, downBatch, 10, false);
        int upBatch = batched.BeginSuccessfulSend();
        batched.RecordAt(65, false, 0, 1, upBatch, 30, false);
        batched.RecordAt(68, false, 0, 1, upBatch, 30, false);
        var chord = batched.Snapshot();
        check(chord.ObservedSendCalls == 2 && chord.Timing.Hold.KnownCount == 2
            && chord.Timing.Hold.MinimumMs == 20 && chord.Transitions.Take(2).Select(e => e.CompletionMs).Distinct().Count() == 1,
            "3175 a successful chord shares one completion timestamp and retains known subsequent release durations");

        var sameCall = new KeyboardInputTraceCollector3175(0, 1000, 16);
        int first = sameCall.BeginSuccessfulSend();
        sameCall.RecordAt(160, true, 0, 1, first, 10, false);
        sameCall.RecordAt(65, true, 0, 1, first, 10, false);
        sameCall.RecordAt(65, false, 0, 1, first, 10, false);
        sameCall.RecordAt(65, true, 0, 1, first, 10, false);
        Add(sameCall, 65, false, 30);
        var collapsed = sameCall.Snapshot();
        check(collapsed.Timing.Hold.UnknownCount == 1 && collapsed.Timing.Hold.KnownCount == 1
            && collapsed.Timing.Hold.MinimumMs == null && collapsed.Timing.Hold.KnownMinimumMs == 20,
            "3175 Down/Up within one API batch cannot invent a measured zero-ms hold");
        check(collapsed.Timing.SameKeyGap.UnknownCount == 1 && collapsed.Timing.SameKeyGap.MinimumMs == null
            && collapsed.Timing.ModifierLead.UnknownCount == 2 && collapsed.Timing.ModifierLead.MinimumMs == null,
            "3175 a same-call release/repress or Shift transition has unknown internal spacing");

        var open = new KeyboardInputTraceCollector3175(0, 1000, 8);
        Add(open, 65, true, 10);
        var incomplete = open.Snapshot();
        check(incomplete.Timing.OpenNotePulses == 1 && incomplete.Timing.Hold.UnknownCount == 1
            && incomplete.Timing.Hold.KnownCount == 0 && incomplete.Timing.Hold.MinimumMs == null
            && !incomplete.Timing.CompleteObservation,
            "3175 an unclosed note is unknown, never a zero-duration or complete observation");
        Add(open, 65, false, 35, true);
        var cleaned = open.Snapshot();
        check(cleaned.Timing.Hold.MinimumMs == 25 && cleaned.Timing.RecordedCleanupReleases == 1
            && cleaned.Timing.OpenNotePulses == 0 && cleaned.Transitions[1].Cleanup,
            "3175 a successful cancellation cleanup Up closes its known Down and is explicitly labelled");

        var partial = new KeyboardInputTraceCollector3175(0, 1000, 12);
        Add(partial, 65, true, 10); Add(partial, 65, false, 30);
        Add(partial, 65, true, 38); partial.RecordUncertainSendAt(40, 1, false);
        Add(partial, 65, false, 50, true);
        var uncertain = partial.Snapshot();
        check(uncertain.UncertainSendCalls == 1 && uncertain.Timing.UncertainDispatches == 1
            && uncertain.Timing.Hold.KnownCount == 1 && uncertain.Timing.Hold.KnownMinimumMs == 20
            && uncertain.Timing.Hold.UnknownCount == 1 && uncertain.Timing.Hold.MinimumMs == null
            && uncertain.Timing.Hold.AdditionalIntervalsUnknown && !uncertain.Timing.CompleteObservation,
            "3175 a possibly partial send invalidates crossing pairs while preserving the explicitly known subset");
        check(uncertain.Timing.SameKeyGap.MinimumMs == null && uncertain.Timing.ModifierLead.MinimumMs == null
            && uncertain.Transitions[3].Kind == "uncertain-send" && uncertain.Transitions[3].PhysicalKey == -1,
            "3175 uncertain input never attributes an unconfirmed individual key or complete minimum gap");

        var repeated = new KeyboardInputTraceCollector3175(0, 1000, 8);
        Add(repeated, 65, true, 10); Add(repeated, 65, true, 20); Add(repeated, 65, false, 40);
        var repeatResult = repeated.Snapshot();
        check(repeatResult.Timing.RepeatedDownsWithoutRelease == 1 && repeatResult.Timing.Hold.UnknownCount == 1
            && repeatResult.Timing.Hold.KnownCount == 0 && repeatResult.Timing.Hold.MinimumMs == null,
            "3175 a repeated Down without an intervening Up cannot manufacture a fresh complete pulse");

        var bounded = new KeyboardInputTraceCollector3175(0, 1000, 3);
        Add(bounded, 65, true, 10); Add(bounded, 65, false, 30);
        Add(bounded, 65, true, 38); Add(bounded, 65, false, 58);
        bounded.RecordUncertainSendAt(60, 1, true);
        var truncated = bounded.Snapshot();
        check(truncated.Capacity == 3 && truncated.Transitions.Count == 3 && truncated.ObservedEvents == 5
            && truncated.DroppedEvents == 2 && truncated.Truncated && truncated.UncertainSendCalls == 1,
            "3175 trace capacity is fixed and retains counts of dropped edges and uncertain sends");
        check(truncated.Timing.Hold.KnownMinimumMs == 20 && truncated.Timing.Hold.MinimumMs == null
            && truncated.Timing.Hold.AdditionalIntervalsUnknown && truncated.Timing.OpenNotePulses == 1,
            "3175 a truncated prefix cannot claim the minimum or completeness of the entire performance");
        CheckValidation(check);
        CheckEngine(check);
        CheckStore(check);
        CheckLargestStore(check);
    }

    private static void CheckValidation(Action<bool, string> check)
    {
        Action<KeyboardInputTrace3175>[] corruptions = {
            t => t.Transitions[1].Sequence = 3,
            t => t.Transitions[1].CompletionMs = double.NaN,
            t => t.Transitions[1].CompletionMs = -1,
            t => t.Transitions[1].PhysicalKey = 256,
            t => t.Transitions[1].Pass = 0,
            t => t.Transitions[1].Batch = 1,
            t => t.DroppedEvents = 1,
            t => t.Capacity = KeyboardInputTrace3175.MaximumEvents + 1
        };
        foreach (var corrupt in corruptions)
        {
            var invalid = KnownFixture().Snapshot(); corrupt(invalid);
            bool rejected = false;
            try { invalid.ValidateBounded(); } catch (InvalidDataException) { rejected = true; }
            check(rejected, "3175 malformed or contradictory bounded trace is rejected before pairing");
        }
        bool boundRejected = false;
        try { new KeyboardInputTraceCollector3175(0, 1000, KeyboardInputTrace3175.MaximumEvents + 1); }
        catch (ArgumentOutOfRangeException) { boundRejected = true; }
        check(boundRejected, "3175 caller cannot allocate an unbounded input recorder");
    }

    private static void CheckEngine(Action<bool, string> check)
    {
        foreach (bool batch in new[] { false, true })
        {
            Sink sink = batch ? new BatchSink() : new Sink();
            var engine = CreateEngine(sink, CancellationToken.None);
            engine.RunAsync(false).GetAwaiter().GetResult();
            var actual = engine.CaptureInputTrace3175();
            check(actual.Timing.RecordedNoteDowns == engine.SentAttackCount && engine.SentAttackCount == 5
                && actual.Timing.RecordedNoteUps == 5 && actual.Timing.RecordedModifierTransitions >= 2
                && actual.Transitions.Count == sink.SuccessfulEvents && actual.UncertainSendCalls == 0,
                "3175 production executor records successful note releases and Shift as well as attacks (batch " + batch + ")");
            check(actual.Transitions.GroupBy(e => e.Batch).All(group => group.Select(e => e.CompletionMs).Distinct().Count() == 1)
                && !actual.GameReceiptMeasured && actual.Timing.OpenNotePulses == 0,
                "3175 production sender uses one stamp per API call and releases all known notes (batch " + batch + ")");
            if (batch)
                check(actual.Transitions.GroupBy(e => e.Batch).Any(group => group.Count() >= 3),
                    "3175 a real production chord dispatch is retained as one multi-edge API batch");
            int count = actual.Transitions.Count; engine.ReleaseAll();
            check(engine.CaptureInputTrace3175().Transitions.Count == count,
                "3175 repeated final cleanup does not create phantom key releases (batch " + batch + ")");
        }
        foreach (bool batch in new[] { false, true })
        {
            Sink sink = batch ? new BatchSink { Partial = true } : new Sink { FailAt = 2 };
            var engine = CreateEngine(sink, CancellationToken.None);
            bool failed = false;
            try { engine.RunAsync(false).GetAwaiter().GetResult(); }
            catch (InvalidOperationException) { failed = true; }
            var actual = engine.CaptureInputTrace3175();
            check(failed && actual.UncertainSendCalls == 1 && actual.Timing.RecordedNoteDowns == (batch ? 0 : 1)
                && actual.Timing.RecordedCleanupReleases >= 1 && actual.Timing.Hold.MinimumMs == null
                && !actual.Timing.CompleteObservation,
                "3175 partial production sends mark uncertainty and successful cleanup without claiming the entire batch (batch " + batch + ")");
        }
        using (var cancel = new CancellationTokenSource())
        {
            var sink = new Sink { CancelAfterDown = cancel };
            var engine = CreateEngine(sink, cancel.Token);
            bool stopped = false;
            try { engine.RunAsync(false).GetAwaiter().GetResult(); }
            catch (OperationCanceledException) { stopped = true; }
            var actual = engine.CaptureInputTrace3175();
            check(stopped && actual.Timing.RecordedNoteDowns == 1 && actual.Timing.RecordedCleanupReleases >= 1
                && actual.UncertainSendCalls == 0 && actual.Timing.Hold.KnownCount == 1,
                "3175 cancellation between API calls preserves the known successful pulse and is not a partial native-send claim");
        }
        var preview = new PlaybackEngine(SongDocumentCodec.Prepare(new SongDocument { Notes = "a" }),
            new Sink(), false, () => true, CancellationToken.None, null, null, null, new Clock());
        preview.RunAsync(false).GetAwaiter().GetResult();
        check(preview.CaptureInputTrace3175() == null,
            "3175 local preview never fabricates evidence of external keyboard dispatch");
    }

    private static PlaybackEngine CreateEngine(IKeyboardSink sink, CancellationToken token)
    {
        return new PlaybackEngine(SongDocumentCodec.Prepare(new SongDocument { Notes = "[adg] A a", NormalDelayMs = 200 }),
            sink, true, () => true, token, null, null, null, new Clock());
    }

    private static void CheckStore(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "PianinoInputTrace3175-" + Guid.NewGuid().ToString("N"));
        try
        {
            var store = new GameAudioDiagnosticStore3173(root);
            var take = new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), State = "completed",
                Playback = new PlaybackRunReport { SourceName = "Owned input trace fixture", InputTrace = KnownFixture().Snapshot() } };
            store.Save(take);
            string path = Path.Combine(store.DirectoryFor(take.Id), "take.json");
            byte[] original = File.ReadAllBytes(path);
            var loaded = store.Load(take.Id);
            check(loaded.Playback.InputTrace.Timing.Hold.MinimumMs == 20
                && loaded.Playback.InputTrace.Timing.SameKeyGap.MinimumMs == 8
                && loaded.Playback.InputTrace.Transitions[1].CompletionMs == 2
                && loaded.State == "completed" && original.SequenceEqual(File.ReadAllBytes(path)),
                "3175 complete audio takes round-trip actual input timing without a disk rewrite or analysis restart");
            take.Playback.InputTrace.Timing.Hold.MinimumMs = 0;
            var serializer = new JavaScriptSerializer { MaxJsonLength = 8 * 1024 * 1024 };
            var rebuilt = GameAudioDiagnosticStore3173.DeserializeSnapshot(serializer.Serialize(take), take.Id);
            check(rebuilt.Playback.InputTrace.Timing.Hold.MinimumMs == 20
                && original.SequenceEqual(File.ReadAllBytes(path)),
                "3175 a supplied stale or zero summary cannot override raw completed API events");
            take.Playback.InputTrace = null;
            var legacy = GameAudioDiagnosticStore3173.DeserializeSnapshot(serializer.Serialize(take), take.Id);
            check(legacy.Playback.InputTrace == null && legacy.State == "completed",
                "3175 old saved takes remain readable without inventing measured zero-ms keyboard data");
            take.Playback.InputTrace = KnownFixture().Snapshot();
            take.Playback.InputTrace.Transitions[2].CompletionMs = -1;
            bool rejected = false;
            try { GameAudioDiagnosticStore3173.DeserializeSnapshot(serializer.Serialize(take), take.Id); }
            catch (InvalidDataException) { rejected = true; }
            check(rejected && original.SequenceEqual(File.ReadAllBytes(path)),
                "3175 corrupted input trace is rejected during immutable take load without changing the original recording");
        }
        finally { if (Directory.Exists(root)) Directory.Delete(root, true); }
    }

    private static KeyboardInputTraceCollector3175 KnownFixture()
    {
        var collector = new KeyboardInputTraceCollector3175(100, 1000, 32);
        Add(collector, 160, true, 100); Add(collector, 65, true, 102);
        Add(collector, 65, false, 122); Add(collector, 65, true, 130);
        Add(collector, 65, false, 150); Add(collector, 160, false, 152);
        return collector;
    }

    private static void Add(KeyboardInputTraceCollector3175 collector, int key, bool down, long timestamp, bool cleanup = false)
    { collector.RecordAt(key, down, 1000, 1, collector.BeginSuccessfulSend(), timestamp, cleanup); }

    private static void CheckLargestStore(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "PianinoInputTraceBound3175-" + Guid.NewGuid().ToString("N"));
        try
        {
            var take = new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), State = "completed",
                Playback = new PlaybackRunReport { InputTrace = new KeyboardInputTrace3175 { StopwatchFrequency = 10000000,
                    ObservedEvents = KeyboardInputTrace3175.MaximumEvents, ObservedSendCalls = KeyboardInputTrace3175.MaximumEvents },
                    AudioEvidence = new GameAudioEvidenceReport3173() } };
            const string reason = "Модель не выделила новое начало этой ноты в допустимом окне. Повтор мог слиться с предыдущей нотой или прозвучать позже. Это не доказывает пропуск нажатия игрой.";
            for (int index = 0; index < GameAudioDispatchTrace3173.Capacity; index++)
            {
                double onset = 100.1234567 + index * 10; int pitch = 60 + index % 8, key = 65 + index % 8;
                take.SentNotes.Add(new GameAudioSentNote3173 { Sequence = index + 1, CaptureTimeMs = onset,
                    SongTimeMs = onset, MidiNote = pitch, PhysicalKey = key, Pass = 1 });
                foreach (bool down in new[] { true, false })
                {
                    int sequence = take.Playback.InputTrace.Transitions.Count + 1;
                    take.Playback.InputTrace.Transitions.Add(new KeyboardInputTransition3175 { Sequence = sequence, Batch = sequence,
                        CompletionMs = onset + (down ? 0 : 4), PhysicalKey = key, Down = down, IntendedOnsetMs = onset, Pass = 1 });
                }
                take.Playback.AudioEvidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = index + 1, CaptureTimeMs = onset,
                    SongTimeMs = onset, MidiNote = pitch, PhysicalKey = key, Pass = 1, Outcome = "not_detected", Reason = reason,
                    NearbyObservedPitches = new[] { 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59 } });
            }
            for (int index = 0; index < GameAudioEvidenceAnalyzer3173.MaximumDetailRows; index++)
                take.Playback.AudioEvidence.UnmatchedAudioNotes.Add(new GameAudioUnmatchedNote3173 {
                    StartMs = 100.1234567 + index * 6, MidiNote = 72 + index % 8, Outcome = "not_matched" });
            var store = new GameAudioDiagnosticStore3173(root);
            Directory.CreateDirectory(store.DirectoryFor(take.Id));
            byte[] midi = { 77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 1, 224,
                77, 84, 114, 107, 0, 0, 0, 13, 0, 144, 60, 80, 131, 96, 128, 60, 0, 0, 255, 47, 0 };
            File.WriteAllBytes(store.RecognizedMidiPath(take.Id), midi);
            store.Save(take);
            string path = Path.Combine(store.DirectoryFor(take.Id), "take.json"); byte[] original = File.ReadAllBytes(path);
            var loaded = store.Load(take.Id);
            check(original.Length > 8 * 1024 * 1024 && original.Length < GameAudioDiagnosticStore3173.MaxTakeJsonBytes
                && loaded.Playback.InputTrace.Transitions.Count == KeyboardInputTrace3175.MaximumEvents
                && loaded.SentNotes.Count == GameAudioDispatchTrace3173.Capacity
                && loaded.Playback.AudioEvidence.UnmatchedAudioNotes.Count == GameAudioEvidenceAnalyzer3173.MaximumDetailRows,
                "3175 the largest bounded synthetic sender/acoustic detail fixture saves and reloads beyond the old 8-MiB UTF-8 limit");
            check(loaded.Playback.InputTrace.Timing.Hold.KnownCount == GameAudioDispatchTrace3173.Capacity
                && original.SequenceEqual(File.ReadAllBytes(path)) && midi.SequenceEqual(File.ReadAllBytes(store.RecognizedMidiPath(take.Id))),
                "3175 loading a dense completed snapshot reconstructs timing without rewriting authoritative take or MIDI bytes");
            take.Error = new string('\u0416', GameAudioDiagnosticStore3173.MaxTakeJsonBytes / 3);
            string oversized = new JavaScriptSerializer { MaxJsonLength = GameAudioDiagnosticStore3173.MaxTakeJsonBytes }.Serialize(take);
            check(oversized.Length < GameAudioDiagnosticStore3173.MaxTakeJsonBytes
                && Encoding.UTF8.GetByteCount(oversized) > GameAudioDiagnosticStore3173.MaxTakeJsonBytes,
                "3175 oversized fixture specifically exceeds the byte budget while remaining within the serializer character budget");
            bool saveRejected = false, snapshotRejected = false;
            try { store.Save(take); } catch (InvalidDataException) { saveRejected = true; }
            try { GameAudioDiagnosticStore3173.DeserializeSnapshot(oversized, take.Id); } catch (InvalidDataException) { snapshotRejected = true; }
            check(saveRejected && snapshotRejected && original.SequenceEqual(File.ReadAllBytes(path))
                && midi.SequenceEqual(File.ReadAllBytes(store.RecognizedMidiPath(take.Id)))
                && File.ReadAllText(Path.Combine(root, "latest.txt")) == take.Id,
                "3175 both write and immutable-read enforce the same UTF-8 bound before replacing any completed evidence or latest pointer");
        }
        finally { if (Directory.Exists(root)) Directory.Delete(root, true); }
    }
}
