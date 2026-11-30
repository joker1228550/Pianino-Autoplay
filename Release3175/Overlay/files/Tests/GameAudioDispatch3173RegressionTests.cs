using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;
using WindowsInput.Native;

internal static class GameAudioDispatch3173RegressionTests
{
    private sealed class Clock : IPlaybackClock
    {
        public double ElapsedMilliseconds { get; private set; }
        public void Restart() { ElapsedMilliseconds = 0; }
        public Task DelayAsync(int milliseconds, CancellationToken token) { token.ThrowIfCancellationRequested(); ElapsedMilliseconds += milliseconds; return Task.CompletedTask; }
    }
    private sealed class Sink : IKeyboardSink
    {
        internal int Downs, FailAt;
        public void KeyDown(VirtualKeyCode key) { if (key != VirtualKeyCode.LSHIFT && ++Downs == FailAt) throw new InvalidOperationException("fixture partial dispatch"); }
        public void KeyUp(VirtualKeyCode key) { }
    }
    private sealed class Capture : IGameAudioCapture
    {
        internal readonly TaskCompletionSource<bool> Opening = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        internal readonly TaskCompletionSource<GameAudioCaptureResult3173> Finished = new TaskCompletionSource<GameAudioCaptureResult3173>(TaskCreationOptions.RunContinuationsAsynchronously);
        internal bool Disposed;
        public long StartTimestamp { get; } = Stopwatch.GetTimestamp();
        public Task Ready { get { return Opening.Task; } }
        public Task<GameAudioCaptureResult3173> Completion { get { return Finished.Task; } }
        public Task<GameAudioCaptureResult3173> StopAsync()
        { Finished.TrySetResult(new GameAudioCaptureResult3173 { StartTimestamp = StartTimestamp, FramesWritten = 44100, PacketCount = 1 }); return Finished.Task; }
        public void Dispose() { Disposed = true; Opening.TrySetCanceled(); Finished.TrySetCanceled(); }
    }
    private sealed class HangingCapture : IGameAudioCapture
    {
        private readonly TaskCompletionSource<GameAudioCaptureResult3173> never = new TaskCompletionSource<GameAudioCaptureResult3173>();
        internal bool Disposed;
        public Task Ready { get { return Task.CompletedTask; } }
        public Task<GameAudioCaptureResult3173> Completion { get { return never.Task; } }
        public long StartTimestamp { get; } = Stopwatch.GetTimestamp();
        public Task<GameAudioCaptureResult3173> StopAsync() { return never.Task; }
        public void Dispose() { Disposed = true; }
    }
    internal static void Run(Action<bool, string> check)
    {
        long origin = Stopwatch.GetTimestamp();
        var trace = new GameAudioDispatchTrace3173(origin, 90000);
        trace.RecordAt(VirtualKeyCode.VK_A, true, 100, 1, origin + Stopwatch.Frequency);
        trace.RecordAt(VirtualKeyCode.VK_A, false, 101, 1, origin + Stopwatch.Frequency);
        trace.RecordAt(VirtualKeyCode.LSHIFT, true, 102, 1, origin + Stopwatch.Frequency);
        trace.RecordAt(VirtualKeyCode.VK_A, true, 103, 1, origin + Stopwatch.Frequency * 2);
        trace.RecordAt(VirtualKeyCode.LSHIFT, false, 104, 1, origin + Stopwatch.Frequency * 2);
        trace.RecordAt(VirtualKeyCode.VK_1, true, 105, 2, origin + Stopwatch.Frequency * 3);
        var notes = trace.Snapshot();
        check(notes.Count == 3 && notes[1].MidiNote == notes[0].MidiNote + 1 && notes[1].Shift && !notes[2].Shift,
            "successful attack trace resolves physical key plus Shift and excludes modifiers/releases");
        check(notes[0].CaptureTimeMs == 1000 && notes[1].CaptureTimeMs == 2000 && notes[2].CaptureTimeMs == 3000
            && notes[2].SongTimeMs == 105 && notes[2].Pass == 2 && notes[2].MidiNote == 36,
            "trace uses actual monotonic capture time independently from planned song time and repeat pass");
        notes[0].MidiNote = 1;
        check(trace.Snapshot()[0].MidiNote != 1, "exported trace is an owned immutable snapshot of the worker data");
        for (int i = 3; i < GameAudioDispatchTrace3173.Capacity + 2; i++) trace.RecordAt(VirtualKeyCode.VK_A, true, i, 1, origin + Stopwatch.Frequency * 4);
        check(trace.Truncated && trace.Snapshot().Count == GameAudioDispatchTrace3173.Capacity,
            "diagnostic sender trace has a fixed allocation bound and explicitly reports truncation");
        var outside = new GameAudioDispatchTrace3173(origin, 1000);
        outside.RecordAt(VirtualKeyCode.VK_A, true, 1, 1, origin + Stopwatch.Frequency * 2);
        check(outside.Snapshot().Count == 0 && !outside.Truncated, "attacks after configured recording horizon do not pollute the captured trace");

        foreach (int failAt in new[] { 0, 2 })
        {
            var sink = new Sink { FailAt = failAt };
            var engine = new PlaybackEngine(SongDocumentCodec.Prepare(new SongDocument { Notes = "[adg] A a", NormalDelayMs = 200 }),
                sink, true, () => true, CancellationToken.None, null, null, null, new Clock());
            engine.AcousticTrace = new GameAudioDispatchTrace3173(Stopwatch.GetTimestamp(), 10000);
            bool failed = false;
            try { engine.RunAsync(false).GetAwaiter().GetResult(); } catch (InvalidOperationException) { failed = true; }
            var actual = engine.AcousticTrace.Snapshot();
            check(actual.Count == engine.SentAttackCount && (failAt == 0 ? actual.Count == 5 && !failed : actual.Count == 1 && failed),
                "production engine traces only successfully returned input calls, including a partially failed non-batched chord (failure " + failAt + ")");
        }

        var ready = new Capture(); ready.Opening.TrySetResult(true);
        using (var recording = new GameAudioPlaybackRecording3173(_ => ready, 30, CancellationToken.None))
        {
            recording.BeginAsync().GetAwaiter().GetResult();
            recording.Trace.Record(VirtualKeyCode.VK_A, true, 0, 1);
            recording.StopCaptureAsync().GetAwaiter().GetResult();
            recording.PlaybackFinished(new PlaybackRunReport { SentAttacks = 1 });
            var result = recording.Completion.GetAwaiter().GetResult();
            check(result.Capture != null && result.SentNotes.Count == 1 && result.Error == null && ready.Disposed,
                "normal capture stop preserves WAV metadata and successful-note trace for analysis after playback");
        }
        var pending = new Capture();
        using (var cancellation = new CancellationTokenSource())
        using (var recording = new GameAudioPlaybackRecording3173(_ => pending, 30, CancellationToken.None))
        {
            var waiting = recording.BeginAsync(cancellation.Token); var elapsed = Stopwatch.StartNew(); cancellation.Cancel();
            check(waiting.Wait(1500) && elapsed.ElapsedMilliseconds < 1500 && recording.Trace == null && pending.Disposed,
                "Stop during audio activation retires the waiting playback immediately and creates no false trace");
            recording.PlaybackFinished(new PlaybackRunReport()); recording.Completion.GetAwaiter().GetResult();
        }
        int factoryCalls = 0;
        var live = new Capture(); live.Opening.TrySetResult(true);
        using (var recording = new GameAudioPlaybackRecording3173(_ => live, 30, CancellationToken.None))
        {
            recording.BeginAsync().GetAwaiter().GetResult(); recording.Trace.Record(VirtualKeyCode.VK_A, true, 0, 1);
            recording.Cancel(); recording.Trace.Record(VirtualKeyCode.VK_D, true, 10, 1);
            check(recording.Completion.IsCompleted && recording.Completion.Result.SentNotes.Count == 0 && recording.Trace.Snapshot().Count == 1,
                "cancelled acoustic recording completes independently of a still-running song and never snapshots its concurrent trace");
        }
        var hung = new HangingCapture();
        using (var recording = new GameAudioPlaybackRecording3173(_ => hung, 30, CancellationToken.None))
        {
            recording.BeginAsync().GetAwaiter().GetResult(); recording.PlaybackFinished(new PlaybackRunReport());
            check(recording.Completion.Wait(4000) && recording.Completion.Result.Capture == null
                && recording.Completion.Result.Error.Contains("2 секунды") && hung.Disposed,
                "a hung audio driver cannot hold final diagnostic completion indefinitely or fabricate a complete capture");
        }
        using (var recording = new GameAudioPlaybackRecording3173(_ => { factoryCalls++; return new Capture(); }, 30, CancellationToken.None))
        {
            recording.TargetStillMatches = () => false;
            recording.BeginAsync().GetAwaiter().GetResult(); recording.PlaybackFinished(new PlaybackRunReport());
            check(factoryCalls == 0 && recording.Completion.Result.Error.Contains("окно"),
                "changing the target after arming cannot attribute another game's audio to sent notes");
        }
        using (var recording = new GameAudioPlaybackRecording3173(_ => { throw new InvalidOperationException("no device"); }, 30, CancellationToken.None))
        {
            recording.BeginAsync().GetAwaiter().GetResult(); recording.PlaybackFinished(new PlaybackRunReport());
            check(recording.Completion.Result.Error == "no device" && recording.Trace == null,
                "optional capture failure is reported without throwing a keyboard playback failure");
        }
        var folder = Path.Combine(Path.GetTempPath(), "PianinoAudioStore3173-" + Guid.NewGuid().ToString("N"));
        try
        {
            var store = new GameAudioDiagnosticStore3173(folder);
            var take = new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), Capture = new GameAudioCaptureInfo3173 { CapturedDurationMs = 1000 },
                Playback = new PlaybackRunReport { SourceName = "fixture" } };
            Directory.CreateDirectory(store.DirectoryFor(take.Id)); File.WriteAllBytes(store.AudioPath(take.Id), new byte[100]);
            store.CommitCapturedAudio(take); var saved = store.LoadLatest();
            check(saved.Id == take.Id && saved.AudioBytes == 100 && saved.AudioSha256.Length == 64 && saved.Playback.SourceName == "fixture",
                "captured WAV identity and playback survive an atomic take save and reload");
            File.WriteAllBytes(store.AudioPath(take.Id), new byte[101]);
            bool rejected = false;
            try { store.AnalyzeAsync(take, Path.Combine(folder, "recognition"), (s, p) => { }, CancellationToken.None).GetAwaiter().GetResult(); }
            catch (InvalidDataException) { rejected = true; }
            check(rejected && store.LoadLatest().State == "failed" && store.LoadLatest().Playback.AudioEvidence == null,
                "a changed WAV is rejected before any worker install/inference and cannot reuse a stale success");
            bool unsafeId = false; try { store.DirectoryFor("../outside"); } catch (InvalidDataException) { unsafeId = true; }
            check(unsafeId, "saved diagnostic ids cannot escape their owned recording directory");
        }
        finally { if (Directory.Exists(folder)) Directory.Delete(folder, true); }
    }
}
