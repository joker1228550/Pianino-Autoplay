using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal static class PianoManualOverlay31710RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        FullKeyboardAndPlacement(check);
        CompleteTimelineAndPhysicalMatching(check);
        TimingAndMatchingEdges(check);
        CountInAndCanonicalPhysicalKeys(check);
        WaitForExpectedGroups(check);
        VisibilityAndPersistence(check);
    }

    private static void FullKeyboardAndPlacement(Action<bool, string> check)
    {
        foreach (var size in new[] { new Size(1280, 720), new Size(1366, 768), new Size(1920, 1080),
            new Size(2560, 1440), new Size(3840, 2160), new Size(3440, 1440) })
        {
            var viewport = new Rectangle(-size.Width, 37, size.Width, size.Height);
            // R2 keeps the full-keyboard scenario explicit and widens it before fitting.
            var placed = PianoManualOverlayLayout31710.Place(viewport, new PianoManualOverlaySettings31710 { AllKeys = true });
            var layout = new PianoManualOverlayLayout31710(placed.Size);
            check(viewport.Contains(placed) && Math.Abs(placed.Left + placed.Width / 2.0 - (viewport.Left + viewport.Width * PianoManualOverlaySettings31710.DefaultCenterX)) <= 1,
                "HUD remains inside a negative-coordinate client area with its normalized anchor at " + size);
            check(placed.Bottom < viewport.Top + viewport.Height * .49,
                "default HUD stays above the reference character head at " + size);
            check(layout.Keys.Length == 61 && layout.Keys.Count(key => !key.IsBlack) == 36
                && layout.Keys.Count(key => key.IsBlack) == 25
                && layout.Keys.Select(key => key.MidiNote).SequenceEqual(Enumerable.Range(36, 61)),
                "all 61 pitches / 36 white / 25 black keys remain present at " + size);
            check(layout.Keys.All(key => Inside(layout.Keyboard, key.Bounds))
                && layout.Keys.Zip(layout.Keys.Skip(1), (left, right) => left.CenterX < right.CenterX).All(value => value),
                "all chord lanes remain distinct and both C2 and C7 remain visible at " + size);
            check(layout.Keys.Zip(layout.Keys.Skip(1), (left, right) =>
                left.CenterX + layout.NoteHeadWidth(left.MidiNote) / 2 + layout.Scale
                    <= right.CenterX - layout.NoteHeadWidth(right.MidiNote) / 2).All(value => value),
                "all 61 simultaneous note heads retain a visible gap, including adjacent white/black semitones, at " + size);
            check(new string(layout.Keys.Where(key => !key.IsBlack).Select(key => key.PhysicalKey).ToArray()) == PianoKeyboardLayout.WhiteKeys,
                "physical white-key order uses the authoritative existing mapping at " + size);
        }
        foreach (double dpiScale in new[] { 1.0, 1.25, 1.5, 2.0 })
        {
            var client = new Rectangle((int)(-1366 * dpiScale), (int)(-80 * dpiScale), (int)(1366 * dpiScale), (int)(768 * dpiScale));
            var placed = PianoManualOverlayLayout31710.Place(client,
                new PianoManualOverlaySettings31710 { CenterX = .95, Top = .8, Scale = 1.6, Width = .9, Height = .65 });
            check(client.Contains(placed) && new PianoManualOverlayLayout31710(placed.Size).Keys.Length == 61,
                "large user placement clamps once in physical coordinates at DPI scale " + dpiScale);
        }
        check(PianoManualOverlayLayout31710.Place(Rectangle.Empty, new PianoManualOverlaySettings31710()) == Rectangle.Empty,
            "a minimized/empty viewport never invents screen geometry");
    }

    private static void CompleteTimelineAndPhysicalMatching(Action<bool, string> check)
    {
        var timeline = CompleteTimeline();
        var score = PianoManualOverlayScore31710.FromTimeline(timeline);
        bool dense; var notes = score.Visible(0, 4000, 4096, out dense);
        check(score.Count == 61 && notes.Select(note => note.MidiNote).SequenceEqual(Enumerable.Range(36, 61)) && !dense,
            "the prepared timeline carries every one of the 61 notes into the same overlay chord without dropping or merging lanes");
        check(notes.Where(note => note.High).All(note => PianoKeyboardLayout.WhiteKeys.Contains(note.PhysicalKey)),
            "black-note labels preserve Shift plus a physical base key, independent of legacy shifted punctuation");
        double now = 0;
        var session = new ManualPianoSession31710(timeline, "Все 61 нота", 73, "fixture", () => now);
        now = 1000;
        var played = new bool[score.Count];
        int matches = 0;
        foreach (var voice in timeline.Voices)
        {
            var actual = session.KeyDown((int)voice.Key.NoteToPlay, voice.Key.IsHighNote, false);
            if (actual != null && actual.AcceptedStartMs.HasValue
                && score.MarkAccepted(actual.MidiNote, actual.AcceptedStartMs.Value, played) > 0) matches++;
            session.KeyUp((int)voice.Key.NoteToPlay);
        }
        check(matches == 61 && played.All(value => value) && session.ActiveCount == 0,
            "physical events can mark every white, black and terminal C7 note locally, with no keyboard sink or audio output");
        check(timeline.Voices.Count == 61 && timeline.Voices[0].Event.StartMs == 1000 && timeline.DurationMs == 3000,
            "HUD preparation and matching leave the authoritative timeline unchanged");
        var oldSharp = SongNotationParser.CreateNote(PianoKeyboardLayout.GetHighCharacter('3'));
        var oldTop = SongNotationParser.CreateNote(PianoKeyboardLayout.GetHighCharacter('m'));
        var oldTimeline = new PlaybackTimeline { DurationMs = 1000 };
        oldTimeline.Voices.Add(new PlaybackVoice { Id = 1, Key = oldSharp,
            Event = new TimedNoteEvent { StartMs = 0, DurationMs = 100, MidiNoteNumber = 0 } });
        oldTimeline.Voices.Add(new PlaybackVoice { Id = 2, Key = oldTop,
            Event = new TimedNoteEvent { StartMs = 0, DurationMs = 100, MidiNoteNumber = 96 } });
        var canonical = PianoManualOverlayScore31710.FromTimeline(oldTimeline).Visible(0, 1000, 100, out dense);
        check(canonical.Length == 2 && canonical[0].MidiNote == 41 && canonical[0].PhysicalKey == '4' && !canonical[0].High
            && canonical[1].MidiNote == 96 && canonical[1].PhysicalKey == 'm' && !canonical[1].High,
            "legacy Shift3/ShiftM display as playable F2/4 and C7/m, including a text voice with no stored MIDI pitch");
        check(oldSharp.IsHighNote && (int)oldSharp.NoteToPlay == '3' && oldTop.IsHighNote
            && oldTimeline.Voices[0].Event.MidiNoteNumber == 0 && ReferenceEquals(oldTimeline.Voices[0].Key, oldSharp),
            "canonical HUD labels never rewrite saved legacy keys, metadata or prepared timeline events");
    }

    private static void TimingAndMatchingEdges(Action<bool, string> check)
    {
        var score = new PianoManualOverlayScore31710(new[] {
            new PianoManualOverlayNote31710(1, 60, 1000, 100, 't', false),
            new PianoManualOverlayNote31710(2, 60, 1250, 100, 't', false),
            new PianoManualOverlayNote31710(3, 64, 1000, 600, 'u', false),
            new PianoManualOverlayNote31710(4, 67, 1000, 600, 'o', false)
        });
        var played = new bool[score.Count];
        check(score.MarkAccepted(61, 1000, played) == 0 && !played.Any(value => value),
            "an incorrect physical pitch cannot mark another lane as played");
        check(score.MarkAccepted(60, 1005, played) == 0 && score.MarkAccepted(60, 1000, played) == 1
            && score.MarkAccepted(60, 1250, played) == 1,
            "HUD marks only the session's exact accepted onset and cannot choose a nearby future repeat");
        check(score.MarkAccepted(67, 1000, played) == 1 && score.MarkAccepted(64, 1000, played) == 1,
            "accepted members of the same chord can be painted in either order");
        check(score.MarkAccepted(60, 1000, played) == 0 && score.MarkAccepted(60, double.NaN, played) == 0,
            "already matched and invalid-timestamp attacks do not create duplicate history");

        double now = 500;
        var session = new ManualPianoSession31710("Pause", 1, 1000000, () => now);
        now = 1500; var down = session.KeyDown(0x54, false, false);
        session.SetPaused(true); double paused = session.PositionMs; now += 300000;
        check(session.PositionMs == paused && session.ActiveCount == 0,
            "a five-minute pause freezes the exact manual playhead and clears only local held state");
        session.SetPaused(false);
        check(session.KeyDown(0x54, false, false) == null,
            "a held key's autorepeat after resume is not a fresh attack or HUD match");
        session.KeyUp(0x54); now += 15;
        check(session.KeyDown(0x54, false, false) != null && session.PositionMs == paused + 15,
            "a real release/down after resume creates the next physical attack without pause-time drift");
        session.End(); now += 1000;
        check(session.PositionMs == paused + 15 && session.ActiveKeys().Length == 0 && session.KeyDown(0x54, false, false) == null,
            "an ended session cannot animate further or acquire new held keys");

        var many = Enumerable.Range(1, 10000).Select(index => new PianoManualOverlayNote31710(index, 60,
            index * 10, 4, 't', false)).ToList();
        many.Add(new PianoManualOverlayNote31710(0, 36, 0, 200000, '1', false));
        var indexed = new PianoManualOverlayScore31710(many); bool dense;
        var visible = indexed.Visible(90000, 4000, 4096, out dense);
        check(visible.Any(note => note.SourceId == 0) && visible.All(note => note.StartMs <= 94000 && note.EndMs >= 89640) && !dense,
            "interval queries keep an old long sustain visible without scanning or dropping its tail");
        var crowded = new PianoManualOverlayScore31710(Enumerable.Range(0, 5000)
            .Select(index => new PianoManualOverlayNote31710(index, 36 + index % 61, 1000, 200, '1', false)));
        check(crowded.Visible(1000, 4000, 4096, out dense).Length == 4096 && dense,
            "an extreme overlapping source has a bounded render batch and explicit dense flag");
        var invalid = new PianoManualOverlayScore31710(new[] {
            new PianoManualOverlayNote31710(1, 60, double.NaN, 30, 't', false),
            new PianoManualOverlayNote31710(2, 127, 0, 30, 't', false),
            new PianoManualOverlayNote31710(3, 60, 0, double.PositiveInfinity, 't', false),
            new PianoManualOverlayNote31710(4, 60, 0, 30, 't', false)
        });
        check(invalid.Count == 1, "invalid geometry-producing note values are rejected before rendering");
        using (var cancellation = new CancellationTokenSource())
        {
            int enumerated = 0; bool canceled = false;
            try { new PianoManualOverlayScore31710(CancelingSource(cancellation, count => enumerated = count), cancellation.Token); }
            catch (OperationCanceledException) { canceled = true; }
            check(canceled && enumerated < 3000,
                "Stop cancels a large background score build within a bounded input batch rather than retaining the whole source");
        }
    }

    private static void VisibilityAndPersistence(Action<bool, string> check)
    {
        IntPtr target = new IntPtr(10), foreign = new IntPtr(20); var client = new Rectangle(0, 0, 1920, 1080);
        check(PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, target, target, true, true, false, client),
            "only a live manual game session with the selected foreground target can show the HUD");
        check(!PianoManualOverlayVisibility31710.ShouldShow(false, true, false, false, target, target, true, true, false, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, false, false, false, target, target, true, true, false, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, true, true, false, target, target, true, true, false, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, true, false, true, target, target, true, true, false, client),
            "disabled, preparing, preview and ended sessions cannot show an external HUD");
        check(!PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, target, foreign, true, true, false, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, target, target, false, true, false, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, target, target, true, false, false, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, target, target, true, true, true, client)
            && !PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, IntPtr.Zero, IntPtr.Zero, true, true, false, client),
            "Alt+Tab, target destruction, invisibility, minimization and missing handles all hide the HUD");
        var bad = new PianoManualOverlaySettings31710 { CenterX = double.NaN, Top = double.PositiveInfinity,
            Scale = 9999, Opacity = -10, LookAheadMs = 0 }.ValidatedCopy();
        check(bad.CenterX == PianoManualOverlaySettings31710.DefaultCenterX && bad.Top == PianoManualOverlaySettings31710.DefaultTop && bad.Scale == 1.4 && bad.Opacity == .25 && bad.LookAheadMs == 2000,
            "corrupt or old settings cannot create off-screen, invisible or unbounded geometry");
        string folder = Path.Combine(Path.GetTempPath(), "pianino-overlay-model-" + Guid.NewGuid().ToString("N"));
        string path = Path.Combine(folder, "overlay.json");
        try
        {
            var expected = new PianoManualOverlaySettings31710 { CenterX = .37, Top = .16, Scale = 1.2, Opacity = .75, Enabled = false };
            expected.Save(path); var loaded = PianoManualOverlaySettings31710.Load(path);
            check(loaded.CenterX == .37 && loaded.Top == .16 && loaded.Scale == 1.2 && loaded.Opacity == .75 && !loaded.Enabled,
                "placement, scale, opacity and enabled choice survive a real settings round trip");
            expected.CenterX = .42; expected.Save(path);
            check(PianoManualOverlaySettings31710.Load(path).CenterX == .42 && Directory.GetFiles(folder).Length == 1,
                "atomic settings replacement leaves no temporary files");
            File.WriteAllText(path, "not valid JSON");
            check(PianoManualOverlaySettings31710.Load(path).CenterX == PianoManualOverlaySettings31710.DefaultCenterX,
                "invalid saved JSON recovers to a visible default without changing music data");
        }
        finally { if (Directory.Exists(folder)) Directory.Delete(folder, true); }
    }

    private static void CountInAndCanonicalPhysicalKeys(Action<bool, string> check)
    {
        double now = 0;
        var timeline = StepTimeline(5000, StepNote(60, 0));
        var session = new ManualPianoSession31710(timeline, "Count in", 4, "fixture", () => now, 3000);
        check(session.GuidePositionMs == -3000 && session.PositionMs == 0 && session.IsCountingIn,
            "one manual clock starts the HUD at minus three seconds while public song position remains zero");
        now = 1000; session.SetPaused(true); now += 300000;
        check(session.GuidePositionMs == -2000 && session.PositionMs == 0 && session.IsCountingIn,
            "F3-style pause freezes the remaining intro for five minutes without a separate countdown clock");
        session.SetPaused(false); now += 1750;
        var firstScore = new PianoManualOverlayScore31710(new[] { new PianoManualOverlayNote31710(1, 60, 0, 100, 't', false) });
        var played = new bool[1]; var early = session.KeyDown(0x54, false, false);
        check(early != null && session.ActiveCount == 1 && !early.AcceptedStartMs.HasValue,
            "physical input is still visible red during intro, while an attack 250 ms early cannot falsely mark the first note");
        session.KeyUp(0x54); now += 100;
        var inWindow = session.KeyDown(0x54, false, false);
        var inputEvent = new ManualPianoKeyEventArgs31710(session, inWindow, true);
        check(inputEvent.PositionMs == -150 && inputEvent.AcceptedStartMs == 0
            && firstScore.MarkAccepted(inWindow.MidiNote, inputEvent.AcceptedStartMs.Value, played) == 1,
            "the existing physical event carries signed guide time so an intentional early first-note attack matches within 180 ms");
        session.SetPaused(true); now += 10000; session.SetPaused(false); now += 150;
        check(session.GuidePositionMs == 0 && session.PositionMs == 0 && !session.IsCountingIn && session.ActiveCount == 0,
            "resuming a paused intro reaches exactly t=0 once and never revives a held key");
        now += 800;
        check(session.GuidePositionMs == 800 && session.PositionMs == 800,
            "the same clock continues directly into the composition after intro");
        now += 10000; session.End(); now += 10000;
        check(session.PositionMs == 5000 && session.GuidePositionMs == 5000 && session.IsEnded,
            "duration clamping and end preserve musical time after the intro offset");
        var canceled = new ManualPianoSession31710("Cancel intro", 5, 4000, () => now, 3000);
        now += 500; canceled.End(); double stoppedGuide = canceled.GuidePositionMs; now += 8000;
        check(stoppedGuide == -2500 && canceled.GuidePositionMs == stoppedGuide && canceled.PositionMs == 0,
            "Stop during intro freezes and ends that session without scheduling its first note later");
        double boundaryClock = 0;
        var boundary = new ManualPianoSession31710(timeline, "Boundary", 0, "", () => boundaryClock, 3000);
        boundaryClock = 2819; var beforeBoundary = boundary.KeyDown(0x54, false, false); boundary.KeyUp(0x54);
        boundaryClock = 2820; var atBoundary = boundary.KeyDown(0x54, false, false);
        check(beforeBoundary != null && !beforeBoundary.AcceptedStartMs.HasValue && atBoundary.AcceptedStartMs == 0,
            "signed first-note matching uses the same explicit 180 ms boundary as every later note");

        int rejected = 0; bool clean = true;
        for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
        {
            if (PianoKeyboardLayout.HasBlackKeyAfter(index)) continue;
            var physical = new ManualPianoSession31710();
            int virtualKey = char.ToUpperInvariant(PianoKeyboardLayout.WhiteKeys[index]);
            var wrong = physical.KeyDown(virtualKey, true, false);
            bool noAttack = wrong == null && physical.ActiveCount == 0 && physical.AttackCount == 0;
            bool repeatRejected = physical.KeyDown(virtualKey, false, false) == null;
            physical.KeyUp(virtualKey);
            var natural = physical.KeyDown(virtualKey, false, false);
            clean &= noAttack && repeatRejected && natural != null && natural.MidiNote == PianoKeyboardLayout.GetMidiNote(index, false);
            rejected++;
        }
        check(rejected == 11 && clean,
            "all 11 Shift combinations without a real black key produce no voice, attack or false match; releasing permits the genuine natural key");
        check(PianoKeyboardLayout.GetMidiNote(2, true) == 41 && PianoKeyboardLayout.GetMidiNote(6, true) == 48
            && PianoKeyboardLayout.GetMidiNote(35, true) == 96,
            "legacy shifted-note aliases remain unchanged for existing saved notation and MIDI preparation");
    }

    private static void WaitForExpectedGroups(Action<bool, string> check)
    {
        var timeline = StepTimeline(2400, StepNote(60, 1000), StepNote(64, 1000), StepNote(67, 1000),
            StepNote(60, 1500), StepNote(69, 1500), StepNote(96, 2000));
        double now = 0;
        var session = new ManualPianoSession31710(timeline, "Wait", 12, "fixture", () => now);
        now = 999;
        check(session.PositionMs == 999 && !session.IsWaitingForInput,
            "manual score moves normally until the first required onset");
        now = 600000;
        var gate = session.CaptureStepState();
        check(gate.GuidePositionMs == 1000 && gate.IsWaiting && !session.IsPaused && !session.IsComplete
            && gate.RequiredPitches.SequenceEqual(new[] { 60, 64, 67 }) && gate.CompletedPitches.Length == 0,
            "a late observation stops exactly at the first unsatisfied chord instead of skipping groups or completing by wall time");
        var wrong = session.KeyDown(0x54, true, false); now += 300000;
        check(wrong != null && wrong.MidiNote == 61 && !wrong.AcceptedStartMs.HasValue && session.ActiveKeys().Single().MidiNote == 61
            && session.PositionMs == 1000 && session.CaptureStepState().CompletedPitches.Length == 0,
            "a wrong physical pitch remains visible red but five minutes of waiting do not advance or score it");
        session.KeyUp(0x54);
        var third = session.KeyDown(0x4F, false, false); session.KeyUp(0x4F); now += 9000;
        check(third.AcceptedStartMs == 1000 && session.CaptureStepState().CompletedPitches.SequenceEqual(new[] { 67 })
            && session.PositionMs == 1000 && session.ActiveCount == 0,
            "a released correct chord member remains completed indefinitely in any physical attack order");
        var future = session.KeyDown(0x50, false, false); session.KeyUp(0x50);
        check(!future.AcceptedStartMs.HasValue && !session.HasCompletedPitch(1500, 69),
            "input for a later group cannot bypass an incomplete current chord");
        session.KeyDown(0x54, false, false);
        session.SetPaused(true); var pausedDown = session.KeyDown(0x55, false, false); now += 600000;
        var paused = session.CaptureStepState();
        check(pausedDown == null && paused.GuidePositionMs == 1000 && !paused.IsWaiting && session.IsPaused
            && paused.CompletedPitches.SequenceEqual(new[] { 60, 67 }),
            "explicit F3 pause is distinct from waiting, rejects note-down scoring and preserves partial chord progress");
        session.SetPaused(false);
        check(session.KeyDown(0x55, false, false) == null && session.KeyDown(0x54, false, false) == null,
            "keys held through explicit pause cannot become new accepted edges on resume");
        session.KeyUp(0x55);
        var last = session.KeyDown(0x55, false, false);
        check(last.AcceptedStartMs == 1000 && session.PositionMs == 1000 && !session.IsWaitingForInput
            && session.CaptureStepState().GroupIndex == 1,
            "the last missing chord pitch releases the gate without any waiting-time catch-up");
        now += 499;
        check(session.PositionMs == 1499, "the original 500 ms interval to the next chord is preserved after a long wait");
        now++;
        check(session.PositionMs == 1500 && session.IsWaitingForInput && session.KeyDown(0x54, false, false) == null,
            "the same pitch in the next group still needs a real release and new down");
        session.KeyUp(0x54); var repeat = session.KeyDown(0x54, false, false);
        session.KeyDown(0x50, false, false);
        check(repeat.AcceptedStartMs == 1500 && session.CaptureStepState().GroupIndex == 2 && session.PositionMs == 1500,
            "a genuine repeated attack and the other chord member release exactly the second group");
        now += 300000;
        check(session.PositionMs == 2000 && session.IsWaitingForInput && !session.IsComplete,
            "the terminal pending note blocks natural completion even after minutes beyond the nominal song duration");
        var terminal = session.KeyDown(0x4D, false, false);
        now += 100;
        check(terminal.AcceptedStartMs == 2000 && session.PositionMs == 2100 && !session.IsComplete,
            "the tail resumes from the terminal onset and does not inherit discarded waiting time");
        now += 300;
        check(session.IsComplete && session.PositionMs == 2400 && session.CaptureStepState().AllCompleted,
            "natural completion requires every expected group and the remaining composition duration");

        var close = StepTimeline(1400, StepNote(60, 1000), StepNote(64, 1050), StepNote(67, 1100));
        now = 0; var early = new ManualPianoSession31710(close, "Early", 0, "", () => now);
        now = 819; var tooEarly = early.KeyDown(0x54, false, false); early.KeyUp(0x54);
        now = 820; var onBoundary = early.KeyDown(0x54, false, false); early.KeyUp(0x54);
        now = 950; var nextTooSoon = early.KeyDown(0x55, false, false); early.KeyUp(0x55);
        check(!tooEarly.AcceptedStartMs.HasValue && onBoundary.AcceptedStartMs == 1000 && !nextTooSoon.AcceptedStartMs.HasValue
            && early.CaptureStepState().GroupIndex == 0 && early.PositionMs == 950,
            "180 ms early credit applies only to the current group, which keeps its place until its exact onset");
        now = 1000; var skip = early.KeyDown(0x4F, false, false); early.KeyUp(0x4F);
        var next = early.KeyDown(0x55, false, false);
        check(!skip.AcceptedStartMs.HasValue && next.AcceptedStartMs == 1050 && early.CaptureStepState().GroupIndex == 1,
            "overlapping early windows cannot accept a third group before the second group's onset");
        now = 1050;
        check(early.CaptureStepState().GroupIndex == 2 && early.PositionMs == 1050,
            "an early completed group passes its own onset on the same musical clock without an artificial wait");

        var modifierTimeline = StepTimeline(500, StepNote(60, 0), StepNote(61, 0), StepNote(64, 0), StepNote(64, 0));
        now = 0; var modifiers = new ManualPianoSession31710(modifierTimeline, "Modifier chord", 0, "", () => now);
        var natural = modifiers.KeyDown(0x54, false, false);
        check(modifiers.CaptureStepState().RequiredPitches.Length == 3 && modifiers.KeyDown(0x54, true, false) == null,
            "simultaneous unison is one required pitch while changing Shift on a held physical key is not a new attack");
        modifiers.KeyUp(0x54); var sharp = modifiers.KeyDown(0x54, true, false);
        modifiers.KeyUp(0xA0); var sharpUp = modifiers.KeyUp(0x54); modifiers.KeyDown(0x55, false, false);
        check(natural.AcceptedStartMs == 0 && sharp.AcceptedStartMs == 0 && sharpUp.MidiNote == 61
            && modifiers.CaptureStepState().AllCompleted && modifiers.AttackCount == 3,
            "a white-plus-black chord on one physical key completes sequentially across Shift release without a permanent deadlock");
        var modifierScore = PianoManualOverlayScore31710.FromTimeline(modifierTimeline);
        var restored = new bool[modifierScore.Count]; modifierScore.RestoreProgress(modifiers, restored);
        check(restored.Length == 4 && restored.All(value => value),
            "restoring HUD progress paints every simultaneous unison voice from the one accepted physical pitch");

        var legacy = StepTimeline(1000, StepNote(41, 0), StepNote(96, 0));
        legacy.Voices[0].Key = SongNotationParser.CreateNote(PianoKeyboardLayout.GetHighCharacter('3'));
        legacy.Voices[1].Key = SongNotationParser.CreateNote(PianoKeyboardLayout.GetHighCharacter('m'));
        legacy.Voices[0].Event.MidiNoteNumber = legacy.Voices[1].Event.MidiNoteNumber = 0;
        now = 0; var legacySession = new ManualPianoSession31710(legacy, "Legacy", 0, "", () => now);
        check(legacySession.CaptureStepState().RequiredPitches.SequenceEqual(new[] { 41, 96 }),
            "manual expected pitches use the same legacy MIDI-zero fallback as canonical HUD labels");
        legacySession.KeyDown(0x34, false, false); legacySession.KeyDown(0x4D, false, false);
        check(legacySession.CaptureStepState().AllCompleted && legacy.Voices.All(voice => voice.Key.IsHighNote && voice.Event.MidiNoteNumber == 0),
            "canonical physical F2 and C7 satisfy legacy aliases without rewriting saved voice keys or metadata");

        now = 0; var stopped = new ManualPianoSession31710(timeline, "Stop wait", 0, "", () => now, 3000);
        now = 300000; stopped.End(); double stoppedPosition = stopped.GuidePositionMs; now += 900000;
        check(stoppedPosition == 1000 && stopped.GuidePositionMs == 1000 && stopped.IsEnded
            && stopped.KeyDown(0x54, false, false) == null && !stopped.IsComplete,
            "Stop cancels an incomplete waiting session immediately and no later wall time or input revives it");
        var fresh = new ManualPianoSession31710(timeline, "Fresh", 0, "", () => now);
        check(fresh.PositionMs == 0 && fresh.CaptureStepState().CompletedPitches.Length == 0 && fresh.AttackCount == 0,
            "a new manual session starts with independent clock and chord progress");
        using (var cancellation = new CancellationTokenSource())
        {
            cancellation.Cancel(); bool canceled = false;
            try { ManualPianoStepGuide31710.Create(timeline, cancellation.Token); }
            catch (OperationCanceledException) { canceled = true; }
            check(canceled, "manual guide preparation observes cancellation before it can publish start state");
        }
    }

    internal static TimedNoteEvent StepNote(int pitch, double startMs, double durationMs = 100)
    {
        char character;
        if (!PianoKeyboardLayout.TryGetCharacter(pitch, out character)) throw new ArgumentOutOfRangeException(nameof(pitch));
        return new TimedNoteEvent { StartMs = startMs, DurationMs = durationMs, MidiNoteNumber = pitch, Character = character, Velocity = 100 };
    }

    internal static PlaybackTimeline StepTimeline(double durationMs, params TimedNoteEvent[] notes)
    {
        var timeline = new PlaybackTimeline { DurationMs = durationMs };
        foreach (var note in notes) timeline.Voices.Add(new PlaybackVoice { Id = timeline.Voices.Count + 1,
            Key = SongNotationParser.CreateNote(note.Character), Event = note });
        return timeline;
    }

    internal static PlaybackTimeline CompleteTimeline()
    {
        var timeline = new PlaybackTimeline { DurationMs = 3000 };
        for (int pitch = 36; pitch <= 96; pitch++)
        {
            char character; if (!PianoKeyboardLayout.TryGetCharacter(pitch, out character)) throw new InvalidOperationException("Missing pitch " + pitch);
            var key = SongNotationParser.CreateNote(character);
            timeline.Voices.Add(new PlaybackVoice { Id = pitch - 35, Key = key, SongIndex = 0,
                Event = new TimedNoteEvent { StartMs = 1000, DurationMs = 900, MidiNoteNumber = pitch, Character = character, Velocity = 100 } });
        }
        return timeline;
    }

    private static bool Inside(RectangleF outer, RectangleF inner)
    { return inner.Left >= outer.Left - .02 && inner.Top >= outer.Top - .02 && inner.Right <= outer.Right + .02 && inner.Bottom <= outer.Bottom + .02; }

    private static IEnumerable<PianoManualOverlayNote31710> CancelingSource(CancellationTokenSource cancellation, Action<int> progress)
    {
        for (int index = 0; index < 100000; index++)
        {
            progress(index + 1);
            if (index == 1300) cancellation.Cancel();
            yield return new PianoManualOverlayNote31710(index, 60, index * 10, 50, 't', false);
        }
    }
}
