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
        VisibilityAndPersistence(check);
    }

    private static void FullKeyboardAndPlacement(Action<bool, string> check)
    {
        foreach (var size in new[] { new Size(1280, 720), new Size(1366, 768), new Size(1920, 1080),
            new Size(2560, 1440), new Size(3840, 2160), new Size(3440, 1440) })
        {
            var viewport = new Rectangle(-size.Width, 37, size.Width, size.Height);
            var placed = PianoManualOverlayLayout31710.Place(viewport, new PianoManualOverlaySettings31710());
            var layout = new PianoManualOverlayLayout31710(placed.Size);
            check(viewport.Contains(placed) && Math.Abs(placed.Left + placed.Width / 2.0 - (viewport.Left + viewport.Width * .45)) <= 1,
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
            if (actual != null && score.Match(actual.MidiNote, session.PositionMs, played) != null) matches++;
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
        check(score.Match(61, 1000, played) == null && !played.Any(value => value),
            "an incorrect physical pitch cannot mark another lane as played");
        var first = score.Match(60, 1005, played); var second = score.Match(60, 1251, played);
        check(first != null && second != null && first.SourceId == 1 && second.SourceId == 2,
            "separate repeated notes match distinct nearest onsets");
        check(score.Match(67, 1001, played) != null && score.Match(64, 999, played) != null,
            "a chord accepts physical attacks in either order");
        check(score.Match(60, 1300, played) == null && score.Match(60, double.NaN, played) == null,
            "already matched and invalid-timestamp attacks do not create duplicate history");
        var boundary = new PianoManualOverlayScore31710(new[] { new PianoManualOverlayNote31710(1, 60, 1000, 50, 't', false) });
        check(boundary.Match(60, 819, new bool[1]) == null && boundary.Match(60, 820, new bool[1]) != null,
            "the local 180 ms onset window has an explicit, deterministic boundary");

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
        check(bad.CenterX == .45 && bad.Top == .085 && bad.Scale == 1.6 && bad.Opacity == .35 && bad.LookAheadMs == 1500,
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
            check(PianoManualOverlaySettings31710.Load(path).CenterX == .45,
                "invalid saved JSON recovers to a visible default without changing music data");
        }
        finally { if (Directory.Exists(folder)) Directory.Delete(folder, true); }
    }

    private static void CountInAndCanonicalPhysicalKeys(Action<bool, string> check)
    {
        double now = 0;
        var session = new ManualPianoSession31710("Count in", 4, 5000, () => now, 3000);
        check(session.GuidePositionMs == -3000 && session.PositionMs == 0 && session.IsCountingIn,
            "one manual clock starts the HUD at minus three seconds while public song position remains zero");
        now = 1000; session.SetPaused(true); now += 300000;
        check(session.GuidePositionMs == -2000 && session.PositionMs == 0 && session.IsCountingIn,
            "F3-style pause freezes the remaining intro for five minutes without a separate countdown clock");
        session.SetPaused(false); now += 1750;
        var firstScore = new PianoManualOverlayScore31710(new[] { new PianoManualOverlayNote31710(1, 60, 0, 100, 't', false) });
        var played = new bool[1]; var early = session.KeyDown(0x54, false, false);
        check(early != null && session.ActiveCount == 1 && firstScore.Match(early.MidiNote, session.GuidePositionMs, played) == null,
            "physical input is still visible red during intro, while an attack 250 ms early cannot falsely mark the first note");
        session.KeyUp(0x54); now += 100;
        var inWindow = session.KeyDown(0x54, false, false);
        var inputEvent = new ManualPianoKeyEventArgs31710(session, inWindow, true);
        check(inputEvent.PositionMs == -150 && firstScore.Match(inWindow.MidiNote, inputEvent.PositionMs, played) != null,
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
        check(firstScore.Match(60, -181, new bool[1]) == null && firstScore.Match(60, -180, new bool[1]) != null,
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
