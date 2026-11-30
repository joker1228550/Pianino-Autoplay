using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class KeyboardArrangement3175RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        var original = Document(Note(100, 20, 60, 55), Note(104, 16, 64, 60), Note(108, 50, 60, 100),
            Note(110, 15, 67, 80), Note(117, 12, 69, 85), Note(125, 7, 72, 70), Note(128, 11, 74, 90));
        string before = Json(original);
        var result = KeyboardArrangement3175.Prepare(original, CancellationToken.None);
        var prepared = result.Prepared.Document;
        check(result.OriginalNoteCount == 7 && result.ResultNoteCount == 6 && result.MergedAttacks == 1
            && result.ShiftedAttacks == 4 && result.MaximumShiftMs == 10 && result.WindowMs == 10,
            "3175 explicit arrangement reports original attacks, removed unisons and bounded onset shifts");
        check(prepared.TimedNotes.Select(note => note.StartMs).SequenceEqual(new[] { 100.0, 100, 100, 117, 117, 128 })
            && prepared.TimedNotes.Select(note => note.MidiNoteNumber).SequenceEqual(new[] { 60, 64, 67, 69, 72, 74 }),
            "3175 clusters use their first onset, include the ten-millisecond boundary and retain every distinct pitch");
        check(prepared.TimedNotes[0].DurationMs == 58 && prepared.TimedNotes[0].Velocity == 100
            && prepared.TimedNotes[1].StartMs + prepared.TimedNotes[1].DurationMs == 120
            && prepared.TimedNotes[4].StartMs + prepared.TimedNotes[4].DurationMs == 132,
            "3175 merged unisons retain maximum release/velocity and shifted distinct notes retain their original release time");
        check(prepared.DurationMs == original.DurationMs && prepared.NormalDelayMs == original.NormalDelayMs
            && prepared.FastDelayMs == original.FastDelayMs && prepared.TimingReferenceNormalMs == original.TimingReferenceNormalMs
            && prepared.Notes == SongDocumentCodec.BuildTimedNotation(prepared.TimedNotes)
            && result.Analysis.PlaybackMode == KeyboardPlaybackMode.PreserveTempo && result.Analysis.AutomaticTempoScale == 1,
            "3175 preparation preserves configured tempo/duration and validates the derived notation at that same tempo");
        check(Json(original) == before && prepared.MidiEvents.Count == 0 && original.MusicWorkspace == null
            && prepared.MusicWorkspace != null && MusicWorkspaceService.UnpackSource(prepared.MusicWorkspace).Count == 14,
            "3175 timed-only originals are archived in an independent workspace before editing without mutating the supplied document");
        check(prepared.ExecutionProfile.MinimumHoldMs >= 20 && prepared.ExecutionProfile.MinimumKeyGapMs >= 8
            && prepared.ExecutionProfile.MinimumModifierLeadMs >= 2 && !prepared.ExecutionProfile.HasGameConfirmation
            && string.IsNullOrEmpty(prepared.ExecutionProfile.GameConfirmedUtc) && prepared.ExecutionProfile.AudioEvidence == null,
            "3175 a new candidate receives explicit game-preparation minima without a fabricated game confirmation");
        var again = KeyboardArrangement3175.Prepare(prepared, CancellationToken.None);
        check(Json(again.Prepared.Document) == Json(prepared) && again.MergedAttacks == 0 && again.ShiftedAttacks == 0 && again.MaximumShiftMs == 0,
            "3175 reapplying the same preparation is idempotent and retains the immutable original workspace");
        prepared.TimedNotes[0].Velocity = 1; prepared.MusicWorkspace.Tracks[0].Name = "changed candidate";
        check(Json(original) == before && again.Prepared.Document.TimedNotes[0].Velocity == 100
            && again.Prepared.Document.MusicWorkspace.Tracks[0].Name != "changed candidate",
            "3175 returned note lists and workspace editing collections are independent deep copies");

        var repeats = KeyboardArrangement3175.Prepare(Document(Note(0, 200, 60, 40), Note(9, 40, 60, 90), Note(18, 10, 60, 50)), CancellationToken.None);
        check(repeats.ResultNoteCount == 2 && repeats.Prepared.Document.TimedNotes[0].StartMs == 0
            && repeats.Prepared.Document.TimedNotes[0].DurationMs == 200 && repeats.Prepared.Document.TimedNotes[0].Velocity == 90
            && repeats.Prepared.Document.TimedNotes[1].StartMs == 18 && repeats.Prepared.Document.TimedNotes[1].DurationMs == 10,
            "3175 same-pitch coalescing stays inside a bounded cluster and preserves a later distinct attack even when note tails overlap");
        var fast = Document(Note(100, 10, 60), Note(119.5, 10, 64), Note(121, 10, 67)); fast.NormalDelayMs = 100;
        var fastResult = KeyboardArrangement3175.Prepare(fast, CancellationToken.None);
        check(fastResult.Prepared.Document.TimedNotes[1].StartMs == 100 && fastResult.Prepared.Document.TimedNotes[2].StartMs == 121
            && Math.Abs(fastResult.MaximumShiftMs - 9.75) < 0.000001 && fastResult.Analysis.EffectiveTempoPercent == 200,
            "3175 ten milliseconds is measured at the configured faster playback tempo and written back in raw source time");
        var slow = Document(Note(100, 10, 60), Note(104, 10, 64), Note(106, 10, 67)); slow.NormalDelayMs = 400;
        var slowResult = KeyboardArrangement3175.Prepare(slow, CancellationToken.None);
        check(slowResult.Prepared.Document.TimedNotes[1].StartMs == 100 && slowResult.Prepared.Document.TimedNotes[2].StartMs == 106
            && slowResult.MaximumShiftMs == 8 && slowResult.Analysis.EffectiveTempoPercent == 50,
            "3175 slower playback narrows the raw grouping window instead of moving attacks by more than ten audible milliseconds");

        var source = Document(Note(10, 25, 60), Note(18, 30, 64), Note(200, 10, 67));
        source.MidiEvents = new List<TimedMidiEvent> {
            new TimedMidiEvent { TimeMs = 0, Status = 0xC1, Data1 = 7, Data2 = 0, TrackIndex = 2 },
            new TimedMidiEvent { TimeMs = 10, Status = 0x91, Data1 = 60, Data2 = 55, TrackIndex = 2 },
            new TimedMidiEvent { TimeMs = 35, Status = 0x81, Data1 = 60, Data2 = 0, TrackIndex = 2 } };
        source = MusicWorkspaceService.EnsureState(source);
        source.ExecutionProfile = new KeyboardExecutionProfile { Name = "Synthetic confirmed higher minima", MinimumHoldMs = 26,
            MinimumKeyGapMs = 21, MinimumModifierLeadMs = 3, MinimumBurstGapMs = 7, MaximumChordKeys = 8,
            GameConfirmedUtc = "2026-01-01T00:00:00Z", MeasuredEnvironment = "synthetic", MeasuredTimerP99Ms = 3, MeasuredTimerMaxMs = 4 };
        source.ExecutionProfile.GameConfirmedFingerprint = source.ExecutionProfile.ThresholdFingerprint();
        source.ExecutionProfile.AudioEvidence = new AudioCalibrationResult { ExpectedGroups = 1, MatchedGroups = 1, Confidence = 1, TrialCompleted = true };
        before = Json(source); string nativeBefore = Json(source.MidiEvents), workspaceBefore = Json(source.MusicWorkspace), profileBefore = Json(source.ExecutionProfile);
        var stable = KeyboardArrangement3175.Prepare(source, CancellationToken.None, KeyboardPlaybackMode.ReliableInput);
        check(Json(stable.Prepared.Document.MidiEvents) == nativeBefore && Json(stable.Prepared.Document.MusicWorkspace) == workspaceBefore
            && Json(source) == before && !ReferenceEquals(stable.Prepared.Document.MidiEvents[0], source.MidiEvents[0])
            && !ReferenceEquals(stable.Prepared.Document.MusicWorkspace.Tracks[0], source.MusicWorkspace.Tracks[0]),
            "3175 original channel messages and existing workspace state remain exact independent copies");
        check(Json(stable.Prepared.Document.ExecutionProfile) == profileBefore && stable.Prepared.Document.ExecutionProfile.HasGameConfirmation
            && !ReferenceEquals(stable.Prepared.Document.ExecutionProfile.AudioEvidence, source.ExecutionProfile.AudioEvidence),
            "3175 higher existing thresholds and their prior evidence survive without changing or sharing the selected profile");
        var expectedAnalysis = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(stable.Prepared, false), stable.Prepared.Document, true, KeyboardPlaybackMode.ReliableInput).Analysis;
        check(stable.Analysis.PlaybackMode == KeyboardPlaybackMode.ReliableInput && Json(stable.Analysis) == Json(expectedAnalysis)
            && stable.Prepared.Document.DurationMs == source.DurationMs && stable.Prepared.Document.NormalDelayMs == source.NormalDelayMs,
            "3175 candidate analysis uses the requested current keyboard mode and the same production automatic planner");
        source.ExecutionProfile.MinimumHoldMs = 4; source.ExecutionProfile.MinimumKeyGapMs = 2; source.ExecutionProfile.MinimumModifierLeadMs = 1;
        source.ExecutionProfile.GameConfirmedFingerprint = source.ExecutionProfile.ThresholdFingerprint(); before = Json(source);
        var raised = KeyboardArrangement3175.Prepare(source, CancellationToken.None);
        check(!raised.Prepared.Document.ExecutionProfile.HasGameConfirmation && raised.Prepared.Document.ExecutionProfile.GameConfirmedUtc == ""
            && raised.Prepared.Document.ExecutionProfile.GameConfirmedFingerprint == "" && raised.Prepared.Document.ExecutionProfile.AudioEvidence == null
            && Json(source) == before && source.ExecutionProfile.HasGameConfirmation,
            "3175 raising profile thresholds invalidates only the candidate's old confirmation and preserves the untouched original");

        using (var cancel = new CancellationTokenSource())
        {
            cancel.Cancel(); bool cancelled = false;
            try { KeyboardArrangement3175.Prepare(source, cancel.Token); } catch (OperationCanceledException) { cancelled = true; }
            check(cancelled && Json(source) == before, "3175 cancelled preparation publishes no partial document and leaves the original intact");
        }
        check(Rejects(() => KeyboardArrangement3175.Prepare(new SongDocument { Notes = "ab" }, CancellationToken.None))
            && Rejects(() => KeyboardArrangement3175.Prepare(source, CancellationToken.None, (KeyboardPlaybackMode)99)),
            "3175 manual notation without a timed projection and unknown modes are rejected before arrangement");
        var invalid = Document(Note(0, 20, 60)); invalid.TimedNotes[0].StartMs = double.NaN;
        check(Rejects(() => KeyboardArrangement3175.Prepare(invalid, CancellationToken.None)),
            "3175 malformed timing is rejected by the production document validator before grouping");
    }

    private static SongDocument Document(params TimedNoteEvent[] notes)
    {
        var ordered = notes.OrderBy(note => note.StartMs).ThenBy(note => note.MidiNoteNumber).ToList();
        return new SongDocument { TimedNotes = ordered, Notes = SongDocumentCodec.BuildTimedNotation(ordered),
            DurationMs = 1000, NormalDelayMs = 200, TimingReferenceNormalMs = 200 };
    }
    private static TimedNoteEvent Note(double start, double duration, int pitch, int velocity = 80)
    {
        char key; if (!PianoKeyboardLayout.TryGetCharacter(pitch, out key)) throw new InvalidOperationException("Synthetic pitch is outside the keyboard.");
        return new TimedNoteEvent { StartMs = start, DurationMs = duration, MidiNoteNumber = pitch, Velocity = velocity, Character = key };
    }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024 }.Serialize(value); }
    private static bool Rejects(Action action)
    { try { action(); return false; } catch (AutoplayerLoadFailedException) { return true; } catch (ArgumentException) { return true; } catch (InvalidOperationException) { return true; } }
}
