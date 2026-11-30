using System;
using System.IO;
using System.Linq;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class RecognitionProfile3173RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string folder = Path.Combine(Path.GetTempPath(), "PianinoRecognitionProfile3173-" + Guid.NewGuid().ToString("N"));
        string previousSettingsProfile = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        SongDocument previous = Autoplayer.CaptureDocument();
        bool previousAutomatic = Autoplayer.AutoTuneKeyboard;
        KeyboardPlaybackMode previousMode = Autoplayer.KeyboardMode;
        Directory.CreateDirectory(folder);
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(folder, "profile"));
        try
        {
            string midi = Path.Combine(folder, "recognition-piano.mid");
            WriteMidi(midi);
            CheckRawMidi(midi, check);
            string alternate = Path.Combine(folder, "recognition-piano.MiDi");
            File.Copy(midi, alternate);
            CheckRawMidi(alternate, check);
            CheckProjects(folder, check);
            CheckCommitAndOwnership(midi, check);
        }
        finally
        {
            Autoplayer.RestoreDocument(previous);
            Autoplayer.AutoTuneKeyboard = previousAutomatic;
            Autoplayer.KeyboardMode = previousMode;
            MidiImporter.ClearPreparationCaches();
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", previousSettingsProfile);
            Directory.Delete(folder, true);
        }
    }

    private static void CheckRawMidi(string path, Action<bool, string> check)
    {
        var profile = Profile("selected", 20);
        string profileBefore = Json(profile);
        string currentBefore = Json(Autoplayer.CaptureDocument());
        long revisionBefore = Autoplayer.CurrentDocumentRevision;
        PreparedSongDocument plain = PlaylistDocumentImporter.Prepare(path, CancellationToken.None, true);
        PreparedSongDocument imported = SongFileImport3173.Prepare(path, profile, CancellationToken.None, true);
        check(imported.Document.ExecutionProfile != null && Json(imported.Document.ExecutionProfile) == profileBefore,
            "opening recognized raw MIDI retains the selected execution profile (" + Path.GetExtension(path) + ")");
        check(WithoutProfile(imported.Document) == WithoutProfile(plain.Document),
            "profile inheritance leaves all incoming notes, MIDI events, tracks, tempo, musical durations and metadata unchanged (" + Path.GetExtension(path) + ")");
        check(Json(profile) == profileBefore && !ReferenceEquals(profile, imported.Document.ExecutionProfile)
            && Autoplayer.CurrentDocumentRevision == revisionBefore && Json(Autoplayer.CaptureDocument()) == currentBefore,
            "raw MIDI preparation owns its profile copy and does not mutate the captured profile or active document");

        var plan = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(imported), imported.Document, true, KeyboardPlaybackMode.PreserveTempo);
        check(plan.Analysis.HoldMs >= 20 && plan.Analysis.KeyGapMs >= 20 && plan.Analysis.ModifierLeadMs >= 2
            && plan.Analysis.AutomaticTempoScale == 1 && plan.Timeline.DurationMs == plain.Document.DurationMs,
            "recognized MIDI keeps the selected physical input minima while preserving its exact source tempo");
        imported.Document.ExecutionProfile.MinimumHoldMs = 39;
        check(profile.MinimumHoldMs == 20,
            "editing an imported profile cannot change the previous document's captured profile");
        var withoutSelection = SongFileImport3173.Prepare(path, null, CancellationToken.None, true);
        check(withoutSelection.Document.ExecutionProfile == null,
            "raw MIDI without a selected profile does not invent calibration or change global defaults");
    }

    private static void CheckProjects(string folder, Action<bool, string> check)
    {
        var selected = Profile("selected", 20);
        foreach (string extension in new[] { ".autoplay", ".txt" })
        {
            string path = Path.Combine(folder, "saved-project" + extension);
            foreach (KeyboardExecutionProfile embedded in new[] { Profile("embedded", 31), null })
            {
                var document = new SongDocument { Notes = "aB[qs]", NormalDelayMs = 317, FastDelayMs = 97,
                    SingleKeyHoldMs = 43, ChordInternalDelayMs = 9, ExecutionProfile = embedded };
                SongDocumentCodec.SaveAtomic(path, document);
                PreparedSongDocument plain = PlaylistDocumentImporter.Prepare(path, CancellationToken.None, true);
                PreparedSongDocument imported = SongFileImport3173.Prepare(path, selected, CancellationToken.None, true);
                check(Json(imported.Document) == Json(plain.Document)
                    && (embedded == null ? imported.Document.ExecutionProfile == null
                        : imported.Document.ExecutionProfile.Id == embedded.Id && imported.Document.ExecutionProfile.MinimumHoldMs == 31),
                    "saved project retains its own " + (embedded == null ? "null" : "embedded")
                        + " profile and complete document instead of inheriting the previous song's (" + extension + ")");
            }
        }
        string notation = Path.Combine(folder, "plain-notation.txt");
        File.WriteAllText(notation, "abc");
        check(SongFileImport3173.Prepare(notation, selected, CancellationToken.None, true).Document.ExecutionProfile == null,
            "raw-MIDI inheritance does not change plain-text import semantics");
    }

    private static void CheckCommitAndOwnership(string path, Action<bool, string> check)
    {
        foreach (KeyboardPlaybackMode mode in new[] { KeyboardPlaybackMode.PreserveTempo, KeyboardPlaybackMode.ReliableInput })
            foreach (bool automatic in new[] { false, true })
            {
                Autoplayer.RestoreDocument(CurrentSong());
                Autoplayer.KeyboardMode = mode;
                Autoplayer.AutoTuneKeyboard = automatic;
                long revision;
                SongDocument snapshot = Autoplayer.CaptureImportSnapshot(out revision);
                PreparedSongDocument prepared = SongFileImport3173.Prepare(path, snapshot.ExecutionProfile, CancellationToken.None, true);
                Autoplayer.RestorePreparedDocument(prepared, revision);
                check(Autoplayer.CaptureExecutionProfile().Id == snapshot.ExecutionProfile.Id
                    && Autoplayer.KeyboardMode == mode && Autoplayer.AutoTuneKeyboard == automatic
                    && Json(Autoplayer.CaptureDocument()) == Json(prepared.Document),
                    "successful recognized MIDI commit retains the chosen profile without changing keyboard mode or automatic/manual preference ("
                        + mode + ", auto=" + automatic + ")");
            }

        Autoplayer.RestoreDocument(CurrentSong());
        long staleRevision;
        SongDocument staleSnapshot = Autoplayer.CaptureImportSnapshot(out staleRevision);
        PreparedSongDocument stale = SongFileImport3173.Prepare(path, staleSnapshot.ExecutionProfile, CancellationToken.None, true);
        Autoplayer.SetExecutionProfile(Profile("newer-selection", 35));
        string newerDocument = Json(Autoplayer.CaptureDocument());
        bool rejected = false;
        try { Autoplayer.RestorePreparedDocument(stale, staleRevision); }
        catch (OperationCanceledException) { rejected = true; }
        check(rejected && Json(Autoplayer.CaptureDocument()) == newerDocument,
            "a profile selected after the import snapshot invalidates its commit and cannot be replaced by the stale inherited profile");

        long rollbackRevision;
        SongDocument rollbackSnapshot = Autoplayer.CaptureImportSnapshot(out rollbackRevision);
        PreparedSongDocument incoming = SongFileImport3173.Prepare(path, rollbackSnapshot.ExecutionProfile, CancellationToken.None, true);
        Autoplayer.RestorePreparedDocument(incoming, rollbackRevision);
        Autoplayer.RestorePreparedDocument(SongDocumentCodec.Prepare(rollbackSnapshot), rollbackRevision + 1);
        check(Json(Autoplayer.CaptureDocument()) == Json(rollbackSnapshot),
            "an owned import rollback restores the complete preceding song and its selected execution profile");

        long cancelledRevision = Autoplayer.CurrentDocumentRevision;
        string cancelledDocument = Json(Autoplayer.CaptureDocument());
        bool cancelled = false;
        try { SongFileImport3173.Prepare(path, Profile("unused", 40), new CancellationToken(true), true); }
        catch (OperationCanceledException) { cancelled = true; }
        check(cancelled && Autoplayer.CurrentDocumentRevision == cancelledRevision && Json(Autoplayer.CaptureDocument()) == cancelledDocument,
            "cancelled recognized MIDI preparation never changes the active document or its profile");
    }

    private static SongDocument CurrentSong()
    {
        return new SongDocument { Notes = "qwe", NormalDelayMs = 347, FastDelayMs = 131,
            SingleKeyHoldMs = 45, ChordInternalDelayMs = 11, ExecutionProfile = Profile("selected", 20) };
    }

    private static KeyboardExecutionProfile Profile(string id, int hold)
    {
        return new KeyboardExecutionProfile { Id = id, Name = "Selected profile " + id,
            MinimumHoldMs = hold, MinimumKeyGapMs = 20, MinimumModifierLeadMs = 2,
            MinimumBurstGapMs = 4, MaximumChordKeys = 128, MeasuredTimerP99Ms = 0, MeasuredTimerMaxMs = 0 };
    }

    private static string WithoutProfile(SongDocument document)
    {
        var copy = SongDocumentCodec.Prepare(document).Document;
        copy.ExecutionProfile = null;
        return Json(copy);
    }

    private static string Json(object value)
    { return new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024, RecursionLimit = 64 }.Serialize(value); }

    private static void WriteMidi(string path)
    {
        byte[] track = {
            0, 0xff, 0x51, 3, 7, 0xa1, 0x20,
            0, 0xc0, 0,
            120, 0x90, 60, 90,
            0x81, 0x70, 0x80, 60, 0,
            120, 0x90, 64, 80,
            0x81, 0x70, 0x80, 64, 0,
            120, 0xff, 0x2f, 0
        };
        byte[] header = { 77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 1, 224,
            77, 84, 114, 107, 0, 0, 0, (byte)track.Length };
        File.WriteAllBytes(path, header.Concat(track).ToArray());
    }
}
