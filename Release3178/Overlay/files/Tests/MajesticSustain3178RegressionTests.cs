using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class MajesticSustain3178RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        var source = Document(Note(0, 4000, 60)); string original = Json(source);
        var baseSong = SongDocumentCodec.Prepare(source);
        int added;
        var repeated = MajesticSustain3178.Prepare(baseSong, CancellationToken.None, out added);
        check(added == 3 && repeated.Document.TimedNotes.Select(n => n.StartMs).SequenceEqual(new[] { 0.0, 1000, 2000, 3000 })
            && repeated.Document.TimedNotes.All(n => n.DurationMs == 1000 && n.MidiNoteNumber == 60),
            "3178 an unmetered sustained note becomes four sparse articulated segments, not a held key or a tap burst");
        check(Json(source) == original && Json(repeated.Document.MidiEvents) == Json(source.MidiEvents)
            && repeated.Document.DurationMs == source.DurationMs,
            "3178 sustain arrangement retains the exact original MIDI, duration and untouched source");
        var again = MajesticSustain3178.Prepare(repeated, CancellationToken.None, out added);
        check(added == 0 && Json(again.Document) == Json(repeated.Document),
            "3178 preparing the same sustain segments again does not add another layer of repetitions");
        var rearticulated = Document(Note(0, 1500, 60), Note(1500, 1500, 60));
        var protectedAttack = MajesticSustain3178.Prepare(SongDocumentCodec.Prepare(rearticulated), CancellationToken.None, out added);
        check(added == 0 && Json(protectedAttack.Document.TimedNotes) == Json(rearticulated.TimedNotes),
            "3178 an imminent original re-attack takes priority over an optional sustain repeat");
        var crowdedNotes = new List<TimedNoteEvent> { Note(0, 4000, 60) };
        crowdedNotes.AddRange(Enumerable.Range(0, 6).Select(i => Note(950 + i * 10, 100, 64 + i)));
        var crowded = MajesticSustain3178.Prepare(SongDocumentCodec.Prepare(Document(crowdedNotes.ToArray())), CancellationToken.None, out added);
        check(added == 2 && !crowded.Document.TimedNotes.Any(n => n.StartMs == 1000 && n.MidiNoteNumber == 60),
            "3178 a busy passage suppresses the optional repeat while later quiet beats still articulate the held note");
        var seven = MajesticSustain3178.Prepare(SongDocumentCodec.Prepare(Document(Enumerable.Range(60, 7)
            .Select(pitch => Note(0, 4000, pitch)).ToArray())), CancellationToken.None, out added);
        check(added == 0 && seven.Document.TimedNotes.Count == 7,
            "3178 a wide sustained chord is not repeatedly spammed or silently reduced to selected voices");
        var fast = Document(Note(0, 8000, 60)); fast.NormalDelayMs = 100;
        var faster = MajesticSustain3178.Prepare(SongDocumentCodec.Prepare(fast), CancellationToken.None, out added);
        check(added == 3 && faster.Document.TimedNotes.Select(n => n.StartMs).SequenceEqual(new[] { 0.0, 2000, 4000, 6000 }),
            "3178 the minimum real repetition interval survives a faster configured song tempo");
        var dense = KeyboardPreparation3178RegressionTests.DenseFixture();
        foreach (var n in dense.TimedNotes) n.DurationMs = 2000;
        dense.DurationMs = 3000; dense = WithMidi(dense);
        var prepared = KeyboardArrangement3175.PrepareForReview(dense, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
        check(!prepared.Analysis.IsOverloaded && !prepared.TempoChanged && prepared.MergedSustainedUnisons > 0
            && Json(prepared.Prepared.Document.MidiEvents) == Json(dense.MidiEvents),
            "3178 overlapping long orchestral unisons recover the original tempo while native source events remain exact");
        CheckOriginalBeatMap(check);
        CheckSavedProjection(check);
        using (var cancellation = new CancellationTokenSource())
        {
            cancellation.Cancel(); bool stopped = false;
            try { MajesticSustain3178.Prepare(baseSong, cancellation.Token, out added); }
            catch (OperationCanceledException) { stopped = true; }
            check(stopped && Json(source) == original, "3178 cancellation leaves no partial sustain edit in the original document");
        }
    }

    private static void CheckSavedProjection(Action<bool, string> check)
    {
        string directory = Path.Combine(Path.GetTempPath(), "pianino-prepared-project3178-" + Guid.NewGuid().ToString("N"));
        var previous = Autoplayer.CaptureDocument();
        try
        {
            Directory.CreateDirectory(directory);
            var variant = KeyboardArrangement3175.PrepareForReview(LongFixture(), CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
            string path = Path.Combine(directory, "prepared.autoplay");
            SongDocumentCodec.SaveAtomic(path, variant.Prepared.Document);
            var loaded = SongFileImport3173.Prepare(path, null, CancellationToken.None, true);
            check(loaded.Document.TimedNotes.Count == 6 && Json(loaded.Document.TimedNotes) == Json(variant.Prepared.Document.TimedNotes)
                && Json(loaded.Document.MidiEvents) == Json(variant.Prepared.Document.MidiEvents),
                "3178 opening a prepared project through the production playlist importer keeps all reviewed sustain articulations and original MIDI");
            Autoplayer.LoadSong(path);
            check(Json(Autoplayer.CaptureDocument()) == Json(loaded.Document),
                "3178 the public LoadSong/RestoreDocument path also retains the saved prepared projection");
            var invalid = SongDocumentCodec.Prepare(loaded.Document).Document;
            invalid.MidiEvents.RemoveAt(invalid.MidiEvents.Count - 1);
            bool rejected = false;
            try { KeyboardMidiAdapter.PrepareSavedProjection(invalid); }
            catch (AutoplayerLoadFailedException) { rejected = true; }
            check(rejected, "3178 retaining a saved projection never bypasses validation of unbalanced original MIDI events");
        }
        finally
        {
            Autoplayer.RestorePreparedDocument(SongDocumentCodec.Prepare(previous));
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }

    private static void CheckOriginalBeatMap(Action<bool, string> check)
    {
        string previous = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        string directory = Path.Combine(Path.GetTempPath(), "pianino-sustain-beats3178-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(directory); Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", directory);
            // Owned tempo-map fixture: 480 ticks/quarter, 80 BPM; no user MIDI.
            byte[] midi = { 77,84,104,100,0,0,0,6,0,0,0,1,1,224,77,84,114,107,0,0,0,11,
                0,255,81,3,11,113,176,0,255,47,0 };
            string hash = OriginalMidiArchive.Hash(midi); OriginalMidiArchive.Store(midi, hash, CancellationToken.None);
            var source = MusicWorkspaceService.EnsureState(Document(Note(0, 6000, 60)));
            source.MusicWorkspace.OriginalMidiSha256 = hash;
            int added; var repeated = MajesticSustain3178.Prepare(SongDocumentCodec.Prepare(source), CancellationToken.None, out added);
            check(added == 3 && repeated.Document.TimedNotes.Select(n => n.StartMs).SequenceEqual(new[] { 0.0, 1500, 3000, 4500 })
                && Json(repeated.Document.MusicWorkspace) == Json(source.MusicWorkspace)
                && OriginalMidiArchive.Hash(File.ReadAllBytes(Path.Combine(OriginalMidiArchive.DirectoryPath, hash + ".mid"))) == hash,
                "3178 repetitions follow whole beats from the retained original MIDI tempo map without modifying its bytes or workspace");
        }
        finally
        {
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", previous);
            if (Directory.Exists(directory)) Directory.Delete(directory, true);
        }
    }

    internal static SongDocument LongFixture() { return Document(Note(0, 6000, 60)); }
    private static SongDocument Document(params TimedNoteEvent[] notes)
    {
        var ordered = notes.OrderBy(n => n.StartMs).ThenBy(n => n.MidiNoteNumber).ToList();
        return WithMidi(new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(ordered), TimedNotes = ordered,
            NormalDelayMs = 200, FastDelayMs = 100, TimingReferenceNormalMs = 200,
            DurationMs = ordered.Max(n => n.StartMs + n.DurationMs), SingleKeyHoldMs = 20, ChordInternalDelayMs = 2,
            ExecutionProfile = new KeyboardExecutionProfile { MinimumHoldMs = 20, MinimumKeyGapMs = 8, MinimumModifierLeadMs = 2 } });
    }
    private static SongDocument WithMidi(SongDocument document)
    {
        document.MidiEvents = document.TimedNotes.SelectMany(n => new[] {
            new TimedMidiEvent { TimeMs = n.StartMs, Status = 0x90, Data1 = n.MidiNoteNumber, Data2 = n.Velocity },
            new TimedMidiEvent { TimeMs = n.StartMs + n.DurationMs, Status = 0x80, Data1 = n.MidiNoteNumber, Data2 = 0 }
        }).OrderBy(n => n.TimeMs).ToList();
        return document;
    }
    private static TimedNoteEvent Note(double start, double duration, int pitch)
    {
        char key; PianoKeyboardLayout.TryGetCharacter(pitch, out key);
        return new TimedNoteEvent { StartMs = start, DurationMs = duration, MidiNoteNumber = pitch, Character = key, Velocity = 90 };
    }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 20000000 }.Serialize(value); }
}
