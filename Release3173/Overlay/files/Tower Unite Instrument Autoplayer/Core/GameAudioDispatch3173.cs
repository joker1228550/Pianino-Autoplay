using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
using System.Threading.Tasks;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // One playback worker writes this bounded trace. No allocation, file I/O,
    // audio analysis or UI callback is allowed on the successful-key path.
    internal sealed class GameAudioDispatchTrace3173
    {
        internal const int Capacity = 8192;
        private struct Entry { internal long Timestamp; internal double SongTime; internal int Key, Pitch, Pass; internal bool Shift; }
        private readonly Entry[] entries = new Entry[Capacity];
        private readonly long origin;
        private readonly double maximumMs;
        private int count;
        private bool shift;
        private int disabled;
        internal bool Truncated { get; private set; }

        internal GameAudioDispatchTrace3173(long startTimestamp, double maximumDurationMs)
        {
            if (startTimestamp <= 0 || maximumDurationMs <= 0 || maximumDurationMs > 91000)
                throw new ArgumentOutOfRangeException();
            origin = startTimestamp; maximumMs = maximumDurationMs;
        }
        internal void Record(VirtualKeyCode key, bool down, double songTimeMs, int pass)
        { if (Volatile.Read(ref disabled) == 0) RecordAt(key, down, songTimeMs, pass, Stopwatch.GetTimestamp()); }
        internal void Disable() { Volatile.Write(ref disabled, 1); }
        internal void RecordAt(VirtualKeyCode key, bool down, double songTimeMs, int pass, long timestamp)
        {
            if (Volatile.Read(ref disabled) != 0) return;
            if (key == VirtualKeyCode.LSHIFT || key == VirtualKeyCode.RSHIFT || key == VirtualKeyCode.SHIFT)
            { shift = down; return; }
            if (!down) return;
            double at = (timestamp - origin) * (1000.0 / Stopwatch.Frequency);
            if (at < 0 || at > maximumMs) return;
            int pitch = ResolvePitch(key, shift);
            if (pitch < 0 || !SongDocumentCodec.Finite(songTimeMs)) { Truncated = true; return; }
            if (count == entries.Length) { Truncated = true; return; }
            entries[count++] = new Entry { Timestamp = timestamp, SongTime = songTimeMs, Key = (int)key,
                Pitch = pitch, Pass = pass, Shift = shift };
        }
        internal static int ResolvePitch(VirtualKeyCode key, bool shifted)
        {
            int code = (int)key;
            char character = code >= 0x30 && code <= 0x39 ? (char)code
                : code >= 0x41 && code <= 0x5a ? char.ToLowerInvariant((char)code) : '\0';
            int index = PianoKeyboardLayout.WhiteKeys.IndexOf(character);
            return index < 0 ? -1 : PianoKeyboardLayout.GetMidiNote(index, shifted);
        }
        internal List<GameAudioSentNote3173> Snapshot()
        {
            var result = new List<GameAudioSentNote3173>(count);
            for (int i = 0; i < count; i++)
            {
                Entry entry = entries[i];
                result.Add(new GameAudioSentNote3173 { Sequence = i + 1,
                    CaptureTimeMs = (entry.Timestamp - origin) * (1000.0 / Stopwatch.Frequency),
                    SongTimeMs = entry.SongTime, MidiNote = entry.Pitch, PhysicalKey = entry.Key,
                    Shift = entry.Shift, Pass = entry.Pass });
            }
            return result;
        }
    }

    internal sealed class GameAudioRecordedPlayback3173
    {
        internal PlaybackRunReport Playback;
        internal GameAudioCaptureResult3173 Capture;
        internal List<GameAudioSentNote3173> SentNotes;
        internal bool TraceTruncated;
        internal string Error;
    }

    // A one-shot recording belongs to one keyboard playback, never to a local
    // preview or a transcription job. Stopping playback finalizes its WAV and
    // trace; analysis is owned by the UI's separate diagnostic cancellation.
    internal sealed class GameAudioPlaybackRecording3173 : IDisposable
    {
        private readonly Func<CancellationToken, IGameAudioCapture> factory;
        private readonly CancellationTokenSource lifetime;
        private readonly TaskCompletionSource<GameAudioRecordedPlayback3173> completed =
            new TaskCompletionSource<GameAudioRecordedPlayback3173>(TaskCreationOptions.RunContinuationsAsynchronously);
        private IGameAudioCapture capture;
        private string error;
        private int began, finished, disposed;
        private readonly double maximumMs;
        internal Task<GameAudioRecordedPlayback3173> Completion { get { return completed.Task; } }
        internal GameAudioDispatchTrace3173 Trace { get; private set; }
        internal bool HasStarted { get { return Volatile.Read(ref began) != 0; } }
        internal Action Started;
        internal Func<bool> TargetStillMatches;

        internal GameAudioPlaybackRecording3173(Func<CancellationToken, IGameAudioCapture> captureFactory,
            int maximumSeconds, CancellationToken cancellation)
        {
            factory = captureFactory ?? throw new ArgumentNullException(nameof(captureFactory));
            if (maximumSeconds < 1 || maximumSeconds > 90) throw new ArgumentOutOfRangeException(nameof(maximumSeconds));
            maximumMs = maximumSeconds * 1000.0;
            lifetime = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        }
        internal async Task BeginAsync(CancellationToken playbackCancellation = default(CancellationToken))
        {
            if (Interlocked.Exchange(ref began, 1) != 0) throw new InvalidOperationException("Запись уже используется другим исполнением.");
            try
            {
                lifetime.Token.ThrowIfCancellationRequested();
                playbackCancellation.ThrowIfCancellationRequested();
                if (TargetStillMatches != null && !TargetStillMatches())
                    throw new InvalidOperationException("Выбранное окно игры изменилось после включения звуковой проверки. Включите запись для нового окна.");
                capture = factory(lifetime.Token);
                if (capture == null) throw new InvalidOperationException("Захват звука не создан.");
                using (var waiting = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token, playbackCancellation))
                {
                    var timeout = Task.Delay(10000, waiting.Token);
                    Task first = await Task.WhenAny(capture.Ready, timeout).ConfigureAwait(false);
                    waiting.Token.ThrowIfCancellationRequested();
                    if (first != capture.Ready) throw new TimeoutException("Звуковое устройство не открылось за 10 секунд.");
                    await capture.Ready.ConfigureAwait(false);
                    waiting.Cancel();
                }
                lifetime.Token.ThrowIfCancellationRequested();
                playbackCancellation.ThrowIfCancellationRequested();
                if (TargetStillMatches != null && !TargetStillMatches())
                    throw new InvalidOperationException("Окно игры изменилось во время открытия записи. Звуковое сравнение не выполняется.");
                Trace = new GameAudioDispatchTrace3173(capture.StartTimestamp, maximumMs);
                var started = Started;
                if (started != null) try { started(); } catch (Exception observer) { System.Diagnostics.Trace.TraceWarning(observer.Message); }
            }
            catch (Exception failure)
            {
                // A failed optional recorder must not turn into a playback error.
                error = failure is OperationCanceledException ? "Запись звука отменена." : failure.Message;
                if (capture != null) capture.Dispose();
            }
        }
        internal async Task StopCaptureAsync()
        {
            var current = capture;
            if (current == null) return;
            try { await StopCaptureBoundedAsync(current).ConfigureAwait(false); }
            catch (Exception failure) { error = failure is OperationCanceledException ? "Запись звука отменена." : failure.Message; }
        }
        private async Task<GameAudioCaptureResult3173> StopCaptureBoundedAsync(IGameAudioCapture current)
        {
            Task<GameAudioCaptureResult3173> stopping = current.StopAsync();
            if (await Task.WhenAny(stopping, Task.Delay(2000)).ConfigureAwait(false) != stopping)
            {
                current.Dispose();
                stopping.ContinueWith(task => { var observed = task.Exception; }, CancellationToken.None,
                    TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
                throw new TimeoutException("Звуковое устройство не завершило запись за 2 секунды. Полнота записи не подтверждена.");
            }
            return await stopping.ConfigureAwait(false);
        }
        internal void PlaybackFinished(PlaybackRunReport report)
        {
            if (Interlocked.Exchange(ref finished, 1) != 0) return;
            // Trace snapshot is taken on its sole writing thread after ReleaseAll.
            var snapshot = Trace == null ? new List<GameAudioSentNote3173>() : Trace.Snapshot();
            Task task = FinishAsync(report, snapshot);
        }
        private async Task FinishAsync(PlaybackRunReport report, List<GameAudioSentNote3173> sent)
        {
            GameAudioCaptureResult3173 result = null;
            try
            {
                if (capture != null)
                {
                    // Keep a short acoustic tail after the last successful input.
                    if (!capture.Completion.IsCompleted && !lifetime.IsCancellationRequested)
                        await Task.Delay(350).ConfigureAwait(false);
                    result = await StopCaptureBoundedAsync(capture).ConfigureAwait(false);
                }
            }
            catch (Exception failure) { error = failure is OperationCanceledException ? "Запись звука отменена." : failure.Message; }
            finally
            {
                if (capture != null) capture.Dispose();
                completed.TrySetResult(new GameAudioRecordedPlayback3173 { Playback = report, Capture = result,
                    SentNotes = sent, TraceTruncated = Trace != null && Trace.Truncated, Error = error });
            }
        }
        internal void Cancel()
        {
            Trace?.Disable();
            try { lifetime.Cancel(); } catch (ObjectDisposedException) { }
            // Cancellation may occur while keyboard playback continues. Do not
            // wait for that song or snapshot the trace concurrently with its
            // sole writer; this cancelled take has no acoustic conclusion.
            completed.TrySetResult(new GameAudioRecordedPlayback3173 { SentNotes = new List<GameAudioSentNote3173>(), Error = "Звуковая проверка отменена." });
        }
        public void Dispose()
        {
            if (Interlocked.Exchange(ref disposed, 1) != 0) return;
            Cancel();
            if (capture != null) capture.Dispose();
            Completion.ContinueWith(task => lifetime.Dispose(), CancellationToken.None,
                TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
        }
    }
}
