using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class RecognitionStorage3175RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        CompletedAndGrouped(check);
        ResumableAndChangedState(check);
        CorruptAndUnknownProtected(check);
        ActiveLeaseAndLinks(check);
        PartialFailureAndCancellation(check);
        AcousticCompletion(check);
    }

    private static void CompletedAndGrouped(Action<bool, string> check)
    {
        using (var fixture = new Fixture())
        {
            string id = fixture.Job(SongRecognitionState3170.Ready);
            string model = fixture.Put("workspace/song-recognition/runtime/test-engine-000000000000/models/model.safetensors", new byte[211]);
            string runtime = fixture.Put("workspace/song-recognition/runtime/test-engine-000000000000/python.exe", new byte[307]);
            string savedWave = fixture.Put("diagnostics/game-audio/saved/capture.wav", Wave());
            string export = fixture.Put("exports/user.mid", Midi());
            string workerCache = Path.Combine(fixture.Paths.CacheProfile, "worker-environment", "cache", "shared.bin"); Write(workerCache, new byte[73]);
            string resultMidi = fixture.Result(id, "transcription.mid"); byte[] before = File.ReadAllBytes(Io(resultMidi));
            long ownedBytes = Total(fixture.Cache(id));
            var scan = RecognitionStorage3175.Scan(fixture.Paths);
            check(scan.Complete && scan.TotalBytes == scan.Groups.Sum(group => group.Bytes) && scan.Files == scan.Groups.Sum(group => group.Files)
                && scan.CleanableBytes == ownedBytes && scan.Jobs.Single().CleanableBytes == ownedBytes,
                "3175 grouped recognition inventory measures committed-task scratch separately and keeps exact logical-byte totals");
            check(scan.Groups.Single(group => group.Id == "recognition-shared-models").Bytes == 211
                && scan.Groups.Single(group => group.Id == "recognition-shared-runtime").Bytes == 307
                && scan.Groups.Single(group => group.Id == "recognition-recordings").Bytes == Wave().Length
                && scan.Groups.Single(group => group.Id == "recognition-reusable-cache").Bytes == 73
                && scan.Groups.Where(group => group.Id != RecognitionStorage3175.CompletedCacheId).All(group => group.CleanableBytes == 0),
                "3175 models, shared runtime, saved audio and shared worker caches are separate protected categories rather than one song's disposable analysis");
            var cleaned = RecognitionStorage3175.Clean(fixture.Paths);
            check(cleaned.JobsCleaned == 1 && cleaned.BytesFreed == ownedBytes && cleaned.FilesDeleted > 0 && cleaned.Errors.Count == 0
                && !Directory.Exists(Io(fixture.Cache(id))) && before.SequenceEqual(File.ReadAllBytes(Io(resultMidi)))
                && File.Exists(Io(model)) && File.Exists(Io(runtime)) && File.Exists(Io(savedWave)) && File.Exists(Io(export)) && File.Exists(Io(workerCache)),
                "3175 cleanup removes only verified completed scratch while preserving result MIDI, models, runtime, recordings and exports");
            var again = RecognitionStorage3175.Clean(fixture.Paths);
            check(again.BytesFreed == 0 && again.FilesDeleted == 0 && again.Errors.Count == 0,
                "3175 completed scratch cleanup is repeatable and does not consume saved results on a second pass");
        }
    }

    private static void ResumableAndChangedState(Action<bool, string> check)
    {
        using (var fixture = new Fixture())
        {
            foreach (var state in new[] { SongRecognitionState3170.Queued, SongRecognitionState3170.Recognizing,
                SongRecognitionState3170.Failed, SongRecognitionState3170.Interrupted }) fixture.Job(state);
            long bytes = fixture.Jobs.Sum(job => Total(fixture.Cache(job.Id)));
            var scan = RecognitionStorage3175.Scan(fixture.Paths); var clean = RecognitionStorage3175.Clean(fixture.Paths);
            check(scan.CleanableBytes == 0 && scan.Groups.Single(group => group.Id == "recognition-resumable-cache").Bytes == bytes
                && clean.BytesFreed == 0 && clean.JobsSkipped == 4 && fixture.Jobs.All(job => Directory.Exists(Io(fixture.Cache(job.Id)))),
                "3175 queued, active, failed and interrupted jobs retain every resumable checkpoint even when an older complete MIDI still exists");
        }
        using (var fixture = new Fixture())
        {
            string id = fixture.Job(SongRecognitionState3170.Ready); var scan = RecognitionStorage3175.Scan(fixture.Paths);
            fixture.Jobs[0].State = SongRecognitionState3170.Queued; fixture.SaveQueue();
            var clean = RecognitionStorage3175.Clean(fixture.Paths);
            check(scan.CleanableBytes > 0 && clean.BytesFreed == 0 && Directory.Exists(Io(fixture.Cache(id))),
                "3175 cleanup rechecks current state instead of trusting a previously displayed cleanable snapshot");
        }
    }

    private static void CorruptAndUnknownProtected(Action<bool, string> check)
    {
        using (var fixture = new Fixture())
        {
            string missing = fixture.Job(SongRecognitionState3170.Ready); File.Delete(Io(fixture.Result(missing, "transcription.mid")));
            string corrupt = fixture.Job(SongRecognitionState3170.Ready); File.WriteAllBytes(Io(fixture.Result(corrupt, "transcription.mid")), new byte[32]);
            string malformed = fixture.Job(SongRecognitionState3170.Ready);
            byte[] invalidMidi = new byte[64]; File.WriteAllBytes(Io(fixture.Result(malformed, "transcription.mid")), invalidMidi);
            fixture.Metadata(malformed, invalidMidi);
            string unknown = fixture.Job(SongRecognitionState3170.Ready); Write(Path.Combine(fixture.Cache(unknown), "my-score.mid"), Midi());
            string orphan = Guid.NewGuid().ToString("N"); Write(Path.Combine(fixture.Cache(orphan), "inference-checkpoints", "chunk-000000.pchk"), new byte[37]);
            var scan = RecognitionStorage3175.Scan(fixture.Paths); var clean = RecognitionStorage3175.Clean(fixture.Paths);
            check(scan.CleanableBytes == 0 && clean.BytesFreed == 0 && clean.JobsSkipped == 5
                && fixture.Jobs.All(job => Directory.Exists(Io(fixture.Cache(job.Id)))) && Directory.Exists(Io(fixture.Cache(orphan))),
                "3175 missing MIDI, hash mismatch, structurally invalid MIDI, unknown scratch contents and orphan tasks are protected rather than inferred complete");
            File.WriteAllText(Io(Path.Combine(fixture.Paths.Recognition, "queue.json")), "{broken");
            check(RecognitionStorage3175.Scan(fixture.Paths).Warnings.Count > 0 && RecognitionStorage3175.Clean(fixture.Paths).BytesFreed == 0,
                "3175 a damaged queue cannot authorize deletion through a stale completion record");
        }
    }

    private static void ActiveLeaseAndLinks(Action<bool, string> check)
    {
        using (var fixture = new Fixture())
        {
            string id = fixture.Job(SongRecognitionState3170.Ready);
            using (ApplicationCacheStorage311.AcquireLease(Path.Combine(fixture.Paths.CacheProfile, "song-recognition")))
            {
                var clean = RecognitionStorage3175.Clean(fixture.Paths);
                check(clean.BytesFreed == 0 && clean.JobsSkipped == 1 && clean.Warnings.Count > 0 && Directory.Exists(Io(fixture.Cache(id))),
                    "3175 an active recognition cache lease blocks completed cleanup without cancelling or disrupting the worker");
            }
            string outside = Path.Combine(fixture.Root, "foreign"), sentinel = Path.Combine(outside, "keep.wav"); Write(sentinel, Wave());
            string link = Path.Combine(fixture.Cache(id), "inference-checkpoints", "foreign-link");
            using (OwnedFileSystemLink3170.Create(fixture.Root, outside, link, true))
            {
                var scan = RecognitionStorage3175.Scan(fixture.Paths); var clean = RecognitionStorage3175.Clean(fixture.Paths);
                check(!scan.Complete && scan.CleanableBytes == 0 && clean.BytesFreed == 0
                    && File.ReadAllBytes(Io(sentinel)).SequenceEqual(Wave()) && Directory.Exists(Io(fixture.Cache(id))),
                    "3175 a reparse point makes the task ineligible and neither measurement nor cleanup follows it to foreign data");
            }
        }
    }

    private static void PartialFailureAndCancellation(Action<bool, string> check)
    {
        using (var fixture = new Fixture())
        {
            string id = fixture.Job(SongRecognitionState3170.Ready); long before = Total(fixture.Cache(id)); int calls = 0;
            var clean = RecognitionStorage3175.Clean(fixture.Paths, CancellationToken.None, path =>
            { if (++calls == 2) throw new IOException("Synthetic single-file failure"); File.Delete(LongPathFileSystem312.ForIo(path)); });
            long remaining = Total(fixture.Cache(id));
            check(clean.Errors.Count > 0 && clean.JobsCleaned == 0 && clean.JobsSkipped == 1 && remaining > 0
                && clean.BytesFreed > 0 && clean.BytesFreed == before - remaining && File.Exists(Io(fixture.Result(id, "transcription.mid"))),
                "3175 partial I/O failure reports only actually removed bytes, keeps the result and does not claim the whole task was cleaned");
            var retry = RecognitionStorage3175.Clean(fixture.Paths);
            check(retry.BytesFreed == remaining && retry.JobsCleaned == 1 && !Directory.Exists(Io(fixture.Cache(id))),
                "3175 a later cleanup can finish an interrupted deletion without treating saved MIDI as scratch");
        }
        using (var fixture = new Fixture()) using (var cancellation = new CancellationTokenSource())
        {
            string id = fixture.Job(SongRecognitionState3170.Ready); long before = Total(fixture.Cache(id));
            var clean = RecognitionStorage3175.Clean(fixture.Paths, cancellation.Token, path =>
            { File.Delete(LongPathFileSystem312.ForIo(path)); cancellation.Cancel(); });
            check(clean.Cancelled && clean.FilesDeleted == 1 && clean.BytesFreed == before - Total(fixture.Cache(id))
                && File.Exists(Io(fixture.Result(id, "transcription.mid"))),
                "3175 cancellation returns honest partial cleanup counters and leaves every untouched file available");
            bool cancelled = false;
            try { RecognitionStorage3175.ScanAsync(fixture.Paths, cancellation.Token).GetAwaiter().GetResult(); }
            catch (OperationCanceledException) { cancelled = true; }
            check(cancelled, "3175 background inventory honors cancellation before filesystem traversal");
        }
    }

    private static void AcousticCompletion(Action<bool, string> check)
    {
        using (var fixture = new Fixture())
        {
            string id = fixture.Acoustic(); string recording = Path.Combine(fixture.Paths.GameAudioRecordings, id);
            byte[] wave = File.ReadAllBytes(Io(Path.Combine(recording, "capture.wav")));
            check(RecognitionStorage3175.Scan(fixture.Paths).CleanableBytes == Total(fixture.Cache(id)),
                "3175 a completed acoustic take can authorize only its own scratch after recording, MIDI and persisted-result checks");
            var clean = RecognitionStorage3175.Clean(fixture.Paths);
            check(clean.JobsCleaned == 1 && wave.SequenceEqual(File.ReadAllBytes(Io(Path.Combine(recording, "capture.wav"))))
                && File.Exists(Io(Path.Combine(recording, "heard.mid"))) && File.Exists(Io(Path.Combine(recording, "take.json"))),
                "3175 completed acoustic cleanup preserves the user's WAV, sender trace and heard MIDI");
        }
        using (var fixture = new Fixture())
        {
            string id = fixture.Acoustic(); string path = Path.Combine(fixture.Paths.GameAudioRecordings, id, "capture.wav");
            byte[] changed = File.ReadAllBytes(Io(path)); changed[changed.Length - 1] ^= 1; File.WriteAllBytes(Io(path), changed);
            check(RecognitionStorage3175.Scan(fixture.Paths).CleanableBytes == 0 && RecognitionStorage3175.Clean(fixture.Paths).BytesFreed == 0,
                "3175 a changed recording binding cannot turn an invalid completed acoustic snapshot into cleanup permission");
        }
    }

    private sealed class Fixture : IDisposable
    {
        internal readonly string Root = Path.Combine(Path.GetTempPath(), "pianino-recognition-storage3175-" + Guid.NewGuid().ToString("N"));
        internal readonly WorkspaceStoragePaths Paths;
        internal readonly List<SongRecognitionJob3170> Jobs = new List<SongRecognitionJob3170>();
        internal Fixture()
        {
            string app = Path.Combine(Root, "App"), data = Path.Combine(app, "UserData");
            Paths = new WorkspaceStoragePaths { Application = app, Settings = data, CommonProfile = data, Playlist = Path.Combine(data, "playlist") };
            Directory.CreateDirectory(Io(data)); SaveQueue();
        }
        internal string Job(SongRecognitionState3170 state)
        {
            string id = Guid.NewGuid().ToString("N");
            Jobs.Add(new SongRecognitionJob3170 { Id = id, Title = "Synthetic fixture", SourceUrl = "https://www.youtube.com/watch?v=abcdefghijk",
                State = state, CreatedUtc = DateTime.UtcNow.AddMinutes(-1), CompletedUtc = DateTime.UtcNow,
                NoteCount = 1, DurationSeconds = 1, Options = new SongRecognitionOptions3170() });
            SaveQueue(); Write(Result(id, "transcription.mid"), Midi()); Metadata(id, Midi()); Scratch(id); return id;
        }
        internal string Acoustic()
        {
            string id = Guid.NewGuid().ToString("N"), directory = Path.Combine(Paths.GameAudioRecordings, id);
            var capture = new GameAudioCaptureInfo3173 { CapturedDurationMs = 1000, AnalysisEngine = SongRecognitionEngines3171.BasicPitch, ProcessIsolated = true };
            var take = new GameAudioTake3173 { Id = id, State = "completed", Capture = capture, AudioBytes = Wave().Length,
                AudioSha256 = OriginalMidiArchive.Hash(Wave()), Playback = new PlaybackRunReport { AudioEvidence = new GameAudioEvidenceReport3173 {
                    Status = "compared", Capture = capture, RecognizedNotes = 1, HeardMatches = 1 } } };
            Write(Path.Combine(directory, "capture.wav"), Wave()); Write(Path.Combine(directory, "heard.mid"), Midi());
            new GameAudioDiagnosticStore3173(Paths.GameAudioRecordings).Save(take);
            Write(Result(id, "transcription.mid"), Midi()); Metadata(id, Midi(), Path.Combine(directory, "capture.wav")); Scratch(id); return id;
        }
        internal void Metadata(string id, byte[] midi, string source = null)
        {
            var metadata = new Dictionary<string, object> {
                { "source", source ?? "https://www.youtube.com/watch?v=abcdefghijk" }, { "analysisEngine", SongRecognitionEngines3171.BasicPitch },
                { "midiSha256", OriginalMidiArchive.Hash(midi) }, { "usesPianoProjection", false },
                { "startSeconds", 0 }, { "endSeconds", source == null ? null : (object)1 }, { "suppressQuietTailOnsets", source == null },
                { "analysis", new Dictionary<string, object> { { "status", "completed" }, { "noteCount", 1 } } } };
            Write(Result(id, "recognition.json"), Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(metadata)));
        }
        internal void SaveQueue()
        { Write(Path.Combine(Paths.Recognition, "queue.json"), Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(new SongRecognitionQueueData3170 { Jobs = Jobs }))); }
        private void Scratch(string id)
        {
            Write(Path.Combine(Cache(id), "source.webm"), new byte[37]);
            Write(Path.Combine(Cache(id), "inference-checkpoints", "chunk-000000.pchk"), new byte[101]);
            Write(Path.Combine(Cache(id), "inference-checkpoints", "state.json"), Encoding.UTF8.GetBytes("{\"schemaVersion\":1}"));
            string attempt = Path.Combine(Cache(id), "attempt-" + Guid.NewGuid().ToString("N"));
            Write(Path.Combine(attempt, "recognized.mid"), Midi()); Write(Path.Combine(attempt, "input.wav"), Wave());
            Write(Path.Combine(attempt, "pianino-dettato-test", "audio.f32"), new byte[257]);
        }
        internal string Put(string relative, byte[] bytes) { string path = Path.Combine(Paths.Settings, relative.Replace('/', Path.DirectorySeparatorChar)); Write(path, bytes); return path; }
        internal string Cache(string id) { return Path.Combine(Paths.CacheProfile, "song-recognition", id); }
        internal string Result(string id, string name) { return Path.Combine(Paths.Recognition, "results", id, name); }
        public void Dispose() { if (Directory.Exists(Io(Root))) Directory.Delete(Io(Root), true); }
    }
    // Keep the naturally deep attempt paths: only adapt the actual filesystem
    // boundary so the fixture reaches production inventory/cleanup on Windows.
    private static string Io(string path) { return LongPathFileSystem312.ForIo(path); }
    private static void Write(string path, byte[] value) { Directory.CreateDirectory(Io(Path.GetDirectoryName(path))); File.WriteAllBytes(Io(path), value); }
    private static long Total(string directory)
    { return Directory.Exists(Io(directory)) ? Directory.GetFiles(Io(directory), "*", SearchOption.AllDirectories).Sum(path => new FileInfo(Io(path)).Length) : 0; }
    private static byte[] Midi()
    { return new byte[] { 77,84,104,100,0,0,0,6,0,0,0,1,1,224,77,84,114,107,0,0,0,13,0,144,60,90,131,96,128,60,0,0,255,47,0 }; }
    private static byte[] Wave()
    {
        using (var memory = new MemoryStream()) using (var writer = new BinaryWriter(memory))
        {
            writer.Write(Encoding.ASCII.GetBytes("RIFF")); writer.Write(88236); writer.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            writer.Write(16); writer.Write((short)1); writer.Write((short)1); writer.Write(44100); writer.Write(88200);
            writer.Write((short)2); writer.Write((short)16); writer.Write(Encoding.ASCII.GetBytes("data")); writer.Write(88200); writer.Write(new byte[88200]);
            return memory.ToArray();
        }
    }
}
