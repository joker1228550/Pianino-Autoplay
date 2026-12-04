using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class MajesticSustain3179RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        foreach (double duration in new[] { 500.0, 1500, 2000, 3000, 4000, 4249 })
        {
            var source = Document(Note(0, duration, 60)); string before = Json(source);
            int added; var result = MajesticSustain3179.Prepare(SongDocumentCodec.Prepare(source), CancellationToken.None, out added);
            check(added == 0 && result.Document.TimedNotes.Count == 1 && Json(source) == before,
                "3179 a " + duration + " ms note receives no extra attack whose full game sound would overrun note-off");
        }
        var exact = Prepare(Document(Note(0, 4250, 60)));
        check(Starts(exact).SequenceEqual(new[] { 0.0, 2000 }) && EndSafe(exact),
            "3179 the exact boundary includes the complete 2000 ms sound and 250 ms sender reserve");
        var five = Prepare(Document(Note(0, 5000, 60)));
        check(Starts(five).SequenceEqual(new[] { 0.0, 2000 }), "3179 five seconds need one optional repeat, never an attack at four seconds");
        var sevenSource = Document(Note(0, 7000, 60)); string original = Json(sevenSource);
        var seven = Prepare(sevenSource);
        check(Starts(seven).SequenceEqual(new[] { 0.0, 2000, 4000 }) && EndSafe(seven),
            "3179 seven seconds need two optional repeats and none near the end");
        check(seven.KeyboardAdaptationVersion == 1,
            "3179 generated keyboard articulation carries the saved-projection marker before file and playlist loading");
        check(Json(sevenSource) == original && Json(seven.MidiEvents) == Json(sevenSource.MidiEvents)
            && seven.DurationMs == sevenSource.DurationMs, "3179 preparation preserves source bytes, MIDI messages, duration and every original attack");
        int againAdded; var again = MajesticSustain3179.Prepare(SongDocumentCodec.Prepare(seven), CancellationToken.None, out againAdded);
        check(Json(again.Document) == Json(seven), "3179 direct preparation is idempotent including its compact provenance");
        var reviewAgain = KeyboardArrangement3175.PrepareForReview(seven, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
        check(!reviewAgain.HasChanges && reviewAgain.AddedSustainAttacks == 0 && reviewAgain.RemovedSustainAttacks == 0
            && MajesticSustain3179.SameNotes(reviewAgain.Prepared.Document.TimedNotes, seven.TimedNotes),
            "3179 reviewing an already prepared score proposes no duplicate or artificial change");
        CheckTempoChanges(check, seven);
        CheckChordsAndOriginalAttacks(check);
        CheckBeatMap(check);
        CheckSavedAndLegacy(check, seven);
        foreach (int normal in new[] { 50, 100, 200, 400, 800 })
            foreach (double duration in new[] { 1500.0, 3999, 4250, 6000, 7000, 12000, 30000 })
            {
                var source = Document(Note(17, duration, 64)); source.NormalDelayMs = normal;
                var result = Prepare(source);
                check(EndSafe(result) && result.TimedNotes[0].StartMs == 17
                    && Json(result.MidiEvents) == Json(source.MidiEvents),
                    "3179 real-time repeat spacing and final tail survive duration " + duration + " at delay " + normal);
            }
        using (var cancellation = new CancellationTokenSource())
        {
            cancellation.Cancel(); bool stopped = false;
            try { int ignored; MajesticSustain3179.Prepare(SongDocumentCodec.Prepare(sevenSource), cancellation.Token, out ignored); }
            catch (OperationCanceledException) { stopped = true; }
            check(stopped && Json(sevenSource) == original, "3179 cancellation leaves the entire source unchanged");
        }
    }

    private static void CheckTempoChanges(Action<bool, string> check, SongDocument seven)
    {
        string before = Json(seven);
        var fast = SongDocumentCodec.Prepare(seven).Document; fast.NormalDelayMs = 100;
        var protectedFast = SongDocumentCodec.Prepare(fast).Document;
        check(protectedFast.TimedNotes.Count == 1 && protectedFast.TimedNotes[0].DurationMs == 7000
            && protectedFast.MajesticSustain == null && Json(protectedFast.MidiEvents) == Json(seven.MidiEvents),
            "3179 speeding a saved score up removes now-unsafe owned repeats before playback/save without cutting its original note");
        var slow = SongDocumentCodec.Prepare(seven).Document; slow.NormalDelayMs = 400;
        var protectedSlow = SongDocumentCodec.Prepare(slow).Document;
        check(protectedSlow.TimedNotes.Count <= seven.TimedNotes.Count && EndSafe(protectedSlow)
            && Json(seven) == before, "3179 an unreviewed tempo edit cannot add repeats or mutate the saved source");
        var voices = Prepare(Document(Note(0, 9000, 60), Note(1000, 3500, 64), Note(3000, 100, 67)));
        check(voices.TimedNotes.Count == 4 && voices.MajesticSustain.Spans.Count == 1
            && voices.MajesticSustain.Spans[0].Pitch == 60,
            "3179 the staggered-voice fixture initially reviews only the long voice at the shared grid time");
        voices.NormalDelayMs = 400;
        var protectedVoices = SongDocumentCodec.Prepare(voices).Document;
        check(protectedVoices.TimedNotes.Count == 4 && MajesticSustain3179.SameNotes(voices.TimedNotes, protectedVoices.TimedNotes)
            && !protectedVoices.TimedNotes.Any(n => n.MidiNoteNumber == 64 && n.StartMs == 3000),
            "3179 slowing a saved score cannot add a newly eligible voice at an already reviewed repeat time");
        var reviewedVoices = KeyboardArrangement3175.PrepareForReview(protectedVoices, CancellationToken.None,
            KeyboardPlaybackMode.PreserveTempo, true).Prepared.Document;
        check(reviewedVoices.TimedNotes.Any(n => n.MidiNoteNumber == 64 && n.StartMs == 3000),
            "3179 only a fresh explicit preparation may propose a newly eligible voice after slowing down");
        var edited = SongDocumentCodec.Prepare(seven).Document; edited.TimedNotes[1].Velocity = 65;
        List<TimedNoteEvent> recovered; int removed;
        check(!MajesticSustain3179.TryRestore(edited, out recovered, out removed),
            "3179 edited user notes invalidate provenance; no original is guessed from spacing");
        var preparedEdit = KeyboardArrangement3175.PrepareForReview(edited, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
        check(MajesticSustain3179.SameNotes(edited.TimedNotes, preparedEdit.Prepared.Document.TimedNotes),
            "3179 re-preparation preserves unverified user edits and their attacks");
    }

    private static void CheckChordsAndOriginalAttacks(Action<bool, string> check)
    {
        var chord = Prepare(Document(Note(0, 7000, 60), Note(0, 7000, 64), Note(0, 7000, 67)));
        check(chord.TimedNotes.Count == 9 && chord.TimedNotes.GroupBy(n => n.StartMs).All(g => g.Count() == 3)
            && EndSafe(chord), "3179 all sounding chord members repeat together on common positions");
        var uneven = Prepare(Document(Note(0, 4500, 60), Note(0, 7000, 64)));
        check(uneven.TimedNotes.Count == 4 && uneven.TimedNotes.Count(n => n.StartMs == 2000) == 2
            && !uneven.TimedNotes.Any(n => n.StartMs == 4000),
            "3179 a still-active chord is not partially retriggered when one member has insufficient tail room");
        var wide = Prepare(Document(Enumerable.Range(60, 7).Select(p => Note(0, 7000, p)).ToArray()));
        check(wide.TimedNotes.Count == 7, "3179 a wide sustained chord is kept without repeated bursts");
        var authored = Document(Enumerable.Range(0, 14).Select(i => Note(i * 500, 300, 60)).ToArray());
        var originalAttacks = Prepare(authored);
        check(MajesticSustain3179.SameNotes(authored.TimedNotes, originalAttacks.TimedNotes),
            "3179 intentional fast source re-attacks remain intact even though automatic repeats are sparse");
        var crowdedNotes = new List<TimedNoteEvent> { Note(0, 7000, 60), Note(4000, 100, 72) };
        crowdedNotes.AddRange(Enumerable.Range(0, 6).Select(i => Note(1960 + i * 10, 100, 64 + i)));
        var crowded = Prepare(Document(crowdedNotes.ToArray()));
        check(crowded.MajesticSustain != null && crowded.MajesticSustain.Spans.Single().RepeatsMs.SequenceEqual(new[] { 4000.0 })
            && EndSafe(crowded), "3179 dense original attacks suppress a repeat while a later source onset can support it");
    }

    private static void CheckBeatMap(Action<bool, string> check)
    {
        string previous = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        string directory = Path.Combine(Path.GetTempPath(), "pianino-tail-beats3179-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(directory); Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", directory);
            byte[] midi = { 77,84,104,100,0,0,0,6,0,0,0,1,1,224,77,84,114,107,0,0,0,11,
                0,255,81,3,11,113,176,0,255,47,0 }; // synthetic 80 BPM
            string hash = OriginalMidiArchive.Hash(midi); OriginalMidiArchive.Store(midi, hash, CancellationToken.None);
            var source = MusicWorkspaceService.EnsureState(Document(Note(0, 9000, 60)));
            source.MusicWorkspace.OriginalMidiSha256 = hash;
            var repeated = Prepare(source);
            check(Starts(repeated).SequenceEqual(new[] { 0.0, 3000, 6000 }) && EndSafe(repeated)
                && Json(repeated.MusicWorkspace) == Json(source.MusicWorkspace),
                "3179 whole-beat positions follow the retained 80 BPM map with no 1.5-second repeats or late final attack");
            var reattack = MusicWorkspaceService.EnsureState(Document(Note(0, 6500, 60), Note(5500, 400, 60)));
            reattack.MusicWorkspace.OriginalMidiSha256 = hash;
            var protectedAttack = Prepare(reattack);
            check(protectedAttack.MajesticSustain != null && protectedAttack.MajesticSustain.Spans.Single().RepeatsMs.SequenceEqual(new[] { 3000.0 })
                && protectedAttack.TimedNotes.Any(n => n.StartMs == 5500 && n.DurationMs == 400),
                "3179 an original same-key re-attack bounds optional sound tails and is itself preserved");
            var aliased = MusicWorkspaceService.EnsureState(Document(Note(0, 9000, 60), Note(5000, 300, 64)));
            aliased.MusicWorkspace.OriginalMidiSha256 = hash;
            var savedBeforeMapping = Prepare(aliased);
            aliased.Mappings.Add(new SongNoteMapping { From = aliased.TimedNotes[0].Character, To = aliased.TimedNotes[1].Character });
            var protectedMapping = Prepare(aliased);
            check(MajesticSustain3179.SameNotes(aliased.TimedNotes, protectedMapping.TimedNotes)
                && Json(aliased.Mappings) == Json(protectedMapping.Mappings) && protectedMapping.MajesticSustain == null,
                "3179 custom mappings respect original attacks on the resolved game key and cannot hide a late optional sound tail");
            savedBeforeMapping.Mappings.Add(new SongNoteMapping { From = aliased.Mappings[0].From, To = aliased.Mappings[0].To });
            var changedMapping = SongDocumentCodec.Prepare(savedBeforeMapping).Document;
            check(MajesticSustain3179.SameNotes(aliased.TimedNotes, changedMapping.TimedNotes)
                && changedMapping.MajesticSustain == null && changedMapping.Mappings.Count == 1,
                "3179 changing mappings after preparation removes now-unsafe owned repeats before playback or saving");
            changedMapping.Mappings.Clear();
            check(SongDocumentCodec.Prepare(changedMapping).Document.TimedNotes.Count == 2,
                "3179 removing a custom mapping cannot silently add new unreviewed repeat positions");
        }
        finally
        {
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", previous);
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }

    private static void CheckSavedAndLegacy(Action<bool, string> check, SongDocument prepared)
    {
        string directory = Path.Combine(Path.GetTempPath(), "pianino-sustain-save3179-" + Guid.NewGuid().ToString("N"));
        var prior = Autoplayer.CaptureDocument();
        try
        {
            Directory.CreateDirectory(directory);
            string path = Path.Combine(directory, "prepared.autoplay"); SongDocumentCodec.SaveAtomic(path, prepared);
            var loaded = SongFileImport3173.Prepare(path, null, CancellationToken.None, true);
            Autoplayer.LoadSong(path);
            check(Json(loaded.Document) == Json(prepared) && Json(Autoplayer.CaptureDocument()) == Json(prepared),
                "3179 real file and playlist loaders retain sparse articulation provenance and exact original MIDI");
            var source = Document(Note(0, 6000, 60));
            var beforeLegacy = KeyboardArrangement3175.Prepare(source, CancellationToken.None).Prepared;
            int added; var legacy = MajesticSustain3178.Prepare(beforeLegacy, CancellationToken.None, out added);
            check(added == 5 && legacy.Document.MajesticSustain == null,
                "3179 migration fixture reproduces the unmarked six-segment 3.17.8 projection");
            var upgraded = KeyboardArrangement3175.PrepareForReview(legacy.Document, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
            check(upgraded.HasChanges && upgraded.RemovedSustainAttacks == 5 && upgraded.AddedSustainAttacks == 1
                && Starts(upgraded.Prepared.Document).SequenceEqual(new[] { 0.0, 2000 }) && EndSafe(upgraded.Prepared.Document)
                && Json(upgraded.Prepared.Document.MidiEvents) == Json(source.MidiEvents),
                "3179 only an exact reproduced legacy projection is migrated, with original attacks and source MIDI preserved");
            var intentional = Document(Enumerable.Range(0, 6).Select(i => Note(i * 1000, 1000, 60)).ToArray());
            intentional.KeyboardAdaptationVersion = 1;
            var preserved = KeyboardArrangement3175.PrepareForReview(intentional, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
            check(preserved.RemovedSustainAttacks == 0 && MajesticSustain3179.SameNotes(intentional.TimedNotes, preserved.Prepared.Document.TimedNotes),
                "3179 genuine one-second source notes are never mistaken for old generated repeats");
            var changedLegacy = SongDocumentCodec.Prepare(legacy.Document).Document; changedLegacy.TimedNotes[2].Velocity = 65;
            var unproven = KeyboardArrangement3175.PrepareForReview(changedLegacy, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
            check(unproven.RemovedSustainAttacks == 0 && MajesticSustain3179.SameNotes(changedLegacy.TimedNotes, unproven.Prepared.Document.TimedNotes),
                "3179 even one changed legacy event prevents automatic removal of user-owned notes");
        }
        finally
        {
            Autoplayer.RestorePreparedDocument(SongDocumentCodec.Prepare(prior));
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }

    private static bool EndSafe(SongDocument document)
    {
        if (document.MajesticSustain == null) return true;
        double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
        foreach (var span in document.MajesticSustain.Spans)
        {
            double previous = span.StartMs;
            foreach (double at in span.RepeatsMs)
            {
                if ((at - previous) * scale < 1999.99999 || (span.EndMs - at) * scale < 2249.99999) return false;
                previous = at;
            }
        }
        return true;
    }
    private static IEnumerable<double> Starts(SongDocument document) { return document.TimedNotes.Select(n => n.StartMs); }
    private static SongDocument Prepare(SongDocument source)
    { int added; return MajesticSustain3179.Prepare(SongDocumentCodec.Prepare(source), CancellationToken.None, out added).Document; }
    private static SongDocument Document(params TimedNoteEvent[] notes)
    {
        var ordered = notes.OrderBy(n => n.StartMs).ThenBy(n => n.MidiNoteNumber).ToList();
        return new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(ordered), TimedNotes = ordered,
            NormalDelayMs = 200, FastDelayMs = 100, TimingReferenceNormalMs = 200,
            DurationMs = ordered.Max(n => n.StartMs + n.DurationMs), SingleKeyHoldMs = 20, ChordInternalDelayMs = 2,
            ExecutionProfile = new KeyboardExecutionProfile { MinimumHoldMs = 20, MinimumKeyGapMs = 8, MinimumModifierLeadMs = 2 },
            MidiEvents = ordered.SelectMany(n => new[] {
                new TimedMidiEvent { TimeMs = n.StartMs, Status = 0x90, Data1 = n.MidiNoteNumber, Data2 = n.Velocity },
                new TimedMidiEvent { TimeMs = n.StartMs + n.DurationMs, Status = 0x80, Data1 = n.MidiNoteNumber, Data2 = 0 }
            }).OrderBy(n => n.TimeMs).ToList() };
    }
    private static TimedNoteEvent Note(double start, double duration, int pitch)
    {
        char key; PianoKeyboardLayout.TryGetCharacter(pitch, out key);
        return new TimedNoteEvent { StartMs = start, DurationMs = duration, MidiNoteNumber = pitch, Character = key, Velocity = 90 };
    }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 20000000 }.Serialize(value); }
}
