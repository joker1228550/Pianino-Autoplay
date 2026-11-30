using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

// Owned synthetic files only. No user recording, input device, model or network.
internal static class GameAudioStore3174RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "PianinoAudioStore3174-" + Guid.NewGuid().ToString("N"));
        try
        {
            var store = new GameAudioDiagnosticStore3173(root);
            var take = Fixture();
            string directory = store.DirectoryFor(take.Id);
            Directory.CreateDirectory(directory);
            WriteWave(store.AudioPath(take.Id));
            // Four short notes at 680/1680/2680/3680 ms, matching the independent
            // fixed comparison. Division 1000 and the default 500-ms quarter.
            byte[] midi = { 77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 3, 232,
                77, 84, 114, 107, 0, 0, 0, 44,
                138, 80, 144, 60, 90, 129, 72, 128, 60, 0,
                142, 8, 144, 64, 90, 129, 72, 128, 64, 0,
                142, 8, 144, 67, 90, 129, 72, 128, 67, 0,
                142, 8, 144, 72, 90, 129, 72, 128, 72, 0, 0, 255, 47, 0 };
            File.WriteAllBytes(store.RecognizedMidiPath(take.Id), midi);
            store.CommitCapturedAudio(take);
            var json = new JavaScriptSerializer { MaxJsonLength = 8 * 1024 * 1024 };
            string timing = json.Serialize(take.Playback.Timing);
            var loaded = store.LoadLatest();
            check(json.Serialize(loaded.Playback.Timing) == timing && !loaded.Playback.Timing.PreservesTempo,
                "3174 saved audio takes restore every timing field, including non-default internal setters and the derived tempo flag");

            // Existing 3.17.3 JSON was produced by the default writer. Reading its
            // original nonzero values must not require a new schema or migration.
            var legacy = GameAudioDiagnosticStore3173.DeserializeSnapshot(json.Serialize(take), take.Id);
            check(json.Serialize(legacy.Playback.Timing) == timing && legacy.AudioSha256 == take.AudioSha256,
                "3174 immutable legacy JSON snapshots preserve original timing and WAV identity without a second disk read");
            store.Save(loaded);
            loaded = store.Load(take.Id);
            check(json.Serialize(loaded.Playback.Timing) == timing && loaded.Playback.AudioEvidence.HeardMatches == 4,
                "3174 reopening and resaving a completed take preserves timing and the completed acoustic result");
            bool wrongId = false;
            try { GameAudioDiagnosticStore3173.DeserializeSnapshot(json.Serialize(take), Guid.NewGuid().ToString("N")); }
            catch (InvalidDataException) { wrongId = true; }
            check(wrongId, "3174 an immutable take snapshot cannot be attributed to a different recording id");

            string takePath = Path.Combine(directory, "take.json");
            byte[] before = File.ReadAllBytes(takePath);
            string forbiddenWorkerRoot = Path.Combine(root, "worker-must-not-run");
            File.WriteAllText(forbiddenWorkerRoot, "Not a directory; no worker may start.");
            int progress = 0;
            var preserved = store.AnalyzeAsync(loaded, forbiddenWorkerRoot, (s, p) => progress++, CancellationToken.None).GetAwaiter().GetResult();
            check(ReferenceEquals(preserved, loaded.Playback.AudioEvidence) && preserved.HeardMatches == 4
                && loaded.State == "completed" && progress == 0 && !preserved.GameConfirmed
                && before.SequenceEqual(File.ReadAllBytes(takePath))
                && midi.SequenceEqual(File.ReadAllBytes(store.RecognizedMidiPath(take.Id))),
                "3174 attempted resume of a completed bound take reuses its result without a worker, state reset or MIDI/report rewrite");

            var missing = store.Load(take.Id); missing.Playback.AudioEvidence = null;
            bool missingRejected = Rejected(() => store.AnalyzeAsync(missing, forbiddenWorkerRoot, (s, p) => progress++, CancellationToken.None).GetAwaiter().GetResult());
            check(missingRejected && missing.State == "completed" && progress == 0 && before.SequenceEqual(File.ReadAllBytes(takePath)),
                "3174 a completed take with missing evidence reports corruption instead of silently starting another model");
            var mismatched = store.Load(take.Id); mismatched.Playback.AudioEvidence.Notes[0].MidiNote++;
            bool mismatchRejected = Rejected(() => store.AnalyzeAsync(mismatched, forbiddenWorkerRoot, (s, p) => progress++, CancellationToken.None).GetAwaiter().GetResult());
            check(mismatchRejected && mismatched.State == "completed" && progress == 0 && before.SequenceEqual(File.ReadAllBytes(takePath)),
                "3174 completed evidence must still describe the same actual sender trace before it can be reused");
            var inconsistent = store.Load(take.Id);
            inconsistent.Playback.AudioEvidence.HeardMatches--; inconsistent.Playback.AudioEvidence.NotDetectedNotes++;
            bool countsRejected = Rejected(() => store.AnalyzeAsync(inconsistent, forbiddenWorkerRoot, (s, p) => progress++, CancellationToken.None).GetAwaiter().GetResult());
            check(countsRejected && inconsistent.State == "completed" && progress == 0 && before.SequenceEqual(File.ReadAllBytes(takePath)),
                "3174 completed totals cannot contradict their per-note evidence even when their overall sum still balances");

            byte[] audio = File.ReadAllBytes(store.AudioPath(take.Id));
            byte[] changed = (byte[])audio.Clone(); changed[changed.Length - 1] ^= 1;
            File.WriteAllBytes(store.AudioPath(take.Id), changed);
            var altered = store.Load(take.Id);
            bool alteredRejected = Rejected(() => store.AnalyzeAsync(altered, forbiddenWorkerRoot, (s, p) => progress++, CancellationToken.None).GetAwaiter().GetResult());
            check(alteredRejected && altered.State == "completed" && altered.Playback.AudioEvidence.HeardMatches == 4
                && before.SequenceEqual(File.ReadAllBytes(takePath)) && progress == 0,
                "3174 completed-result reuse verifies the exact WAV hash, including same-size replacement, without destroying prior evidence");
            File.WriteAllBytes(store.AudioPath(take.Id), audio);

            var unavailable = store.Load(take.Id);
            unavailable.Playback.AudioEvidence = GameAudioEvidenceAnalyzer3173.Unavailable("Owned silence fixture", unavailable.Capture);
            check(store.AnalyzeAsync(unavailable, forbiddenWorkerRoot, (s, p) => progress++, CancellationToken.None).GetAwaiter().GetResult().Status == "unavailable"
                && unavailable.State == "completed" && progress == 0,
                "3174 a completed unavailable diagnosis remains final and does not trigger an unrequested recognition retry");
            using (var cancelled = new CancellationTokenSource())
            {
                cancelled.Cancel(); bool observed = false;
                try { store.AnalyzeAsync(loaded, forbiddenWorkerRoot, (s, p) => progress++, cancelled.Token).GetAwaiter().GetResult(); }
                catch (OperationCanceledException) { observed = true; }
                check(observed && loaded.State == "completed" && loaded.Playback.AudioEvidence.HeardMatches == 4
                    && before.SequenceEqual(File.ReadAllBytes(takePath)) && progress == 0,
                    "3174 cancellation of completed-result access cannot erase or restart the saved diagnosis");
            }
        }
        finally { if (Directory.Exists(root)) Directory.Delete(root, true); }
    }

    private static bool Rejected(Action action)
    {
        try { action(); return false; }
        catch (InvalidDataException error) { return error.Message.Contains("новую звуковую проверку"); }
    }
    private static GameAudioTake3173 Fixture()
    {
        var capture = new GameAudioCaptureInfo3173 { CapturedDurationMs = 5000, ProcessId = 123,
            ProcessIsolated = true, Source = "Owned synthetic fixture", AnalysisEngine = SongRecognitionEngines3171.BasicPitch,
            TotalSentAttacks = 4 };
        var sent = new List<GameAudioSentNote3173>();
        int[] pitches = { 60, 64, 67, 72 };
        for (int i = 0; i < pitches.Length; i++) sent.Add(new GameAudioSentNote3173 { Sequence = i + 1,
            CaptureTimeMs = 500 + i * 1000, SongTimeMs = 500 + i * 1000, MidiNote = pitches[i], PhysicalKey = 65 + i, Pass = 1 });
        var evidence = GameAudioEvidenceAnalyzer3173.Analyze(sent,
            sent.Select(n => new GameAudioObservedNote3173 { StartMs = n.CaptureTimeMs + 180, MidiNote = n.MidiNote, Velocity = 90 }), capture);
        return new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), State = "completed", Capture = capture,
            SentNotes = sent, Playback = new PlaybackRunReport { SentAttacks = 4, AudioEvidence = evidence,
                Evidence = "Completed owned fixture", Timing = new KeyboardTimingAnalysis {
                    PlaybackMode = KeyboardPlaybackMode.ReliableInput, DispatchHeadroomMs = 7.25, TimerJitterBudgetMs = 3,
                    ExecutionProfileName = "Owned timing fixture", EstimatedDispatchLatenessMs = 19.75, DispatchFeasibilityVerified = true,
                    HoldMs = 27, ModifierLeadMs = 3, KeyGapMs = 11, MaxNotesPerBurst = 7, BurstGapMs = 17,
                    MaxOnsetLatenessMs = 12.5, SharedKeyConflictCount = 2, ProjectedNoteCount = 7, PhysicalNoteCount = 6,
                    AutomaticTempoScale = 1.25, EffectiveTempoPercent = 80, IsOverloaded = true, Summary = "Owned non-default timing summary"
                } } };
    }
    private static void WriteWave(string path)
    {
        const int bytes = 44100 * 4 * 5;
        using (var stream = File.Create(path))
        using (var writer = new BinaryWriter(stream))
        {
            writer.Write(Encoding.ASCII.GetBytes("RIFF")); writer.Write(bytes + 36); writer.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            writer.Write(16); writer.Write((short)1); writer.Write((short)2); writer.Write(44100); writer.Write(44100 * 4);
            writer.Write((short)4); writer.Write((short)16); writer.Write(Encoding.ASCII.GetBytes("data")); writer.Write(bytes); writer.Write(new byte[bytes]);
        }
    }
}
