using System;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal interface IManualPianoAudio31710 : IDisposable
    {
        Task Ready { get; }
        Task RunAsync(CancellationToken cancellation);
        void NoteOn(int key, int pitch);
        void NoteOff(int key);
        void Silence();
        float Volume { get; set; }
    }

    /// <summary>One live recorded-piano stream, with no keyboard/MIDI-output side effects.</summary>
    internal sealed class ManualPianoAudio31710 : IManualPianoAudio31710
    {
        // Three 20 ms native buffers provide a 60 ms scheduling reserve.
        internal const int FramesPerBuffer = 882;
        private readonly object lifecycle = new object();
        private readonly Func<IPreviewAudioDevice> deviceFactory;
        private readonly Func<CancellationToken, PianoSampleBank315> bankFactory;
        private readonly CancellationTokenSource lifetime = new CancellationTokenSource();
        private readonly TaskCompletionSource<bool> ready = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private ManualPianoMixer31710 mixer;
        private bool started, finished, disposed;
        private int resetRequested;
        private float volume = .65f;

        internal ManualPianoAudio31710() : this(() => new WaveOutPreviewAudioDevice(), PianoSampleBank315.GetShared) { }
        internal ManualPianoAudio31710(Func<IPreviewAudioDevice> devices, Func<CancellationToken, PianoSampleBank315> banks)
        { deviceFactory = devices ?? throw new ArgumentNullException(nameof(devices)); bankFactory = banks ?? throw new ArgumentNullException(nameof(banks)); }

        public Task Ready { get { return ready.Task; } }
        public float Volume
        {
            get { return Volatile.Read(ref volume); }
            set { PianoPcmRenderer.ValidateVolume(value); Volatile.Write(ref volume, value); }
        }

        public void NoteOn(int key, int pitch) { Volatile.Read(ref mixer)?.NoteOn(key, pitch); }
        public void NoteOff(int key) { Volatile.Read(ref mixer)?.NoteOff(key); }
        public void Silence()
        { Volatile.Read(ref mixer)?.Silence(); Interlocked.Exchange(ref resetRequested, 1); }

        public Task RunAsync(CancellationToken cancellation)
        {
            lock (lifecycle)
            {
                if (disposed || started) throw new InvalidOperationException("Сеанс ручного пианино уже завершён или запущен.");
                started = true;
                return Task.Factory.StartNew(() => Run(cancellation), CancellationToken.None,
                    TaskCreationOptions.LongRunning, TaskScheduler.Default);
            }
        }

        private void Run(CancellationToken cancellation)
        {
            IPreviewAudioDevice device = null;
            ThreadPriority previousPriority = Thread.CurrentThread.Priority;
            try
            {
                using (var linked = CancellationTokenSource.CreateLinkedTokenSource(cancellation, lifetime.Token))
                {
                    CancellationToken token = linked.Token;
                    var renderer = new ManualPianoMixer31710(bankFactory(token));
                    token.ThrowIfCancellationRequested();
                    device = deviceFactory();
                    if (device == null) throw new InvalidOperationException("Не удалось открыть ручное пианино.");
                    device.Open(PianoPcmRenderer.SampleRate, FramesPerBuffer);
                    // This is a dedicated audio thread, not the UI or shared pool.
                    if (Environment.OSVersion.Platform == PlatformID.Win32NT)
                    {
                        try { Thread.CurrentThread.Priority = ThreadPriority.AboveNormal; }
                        catch (System.Security.SecurityException) { }
                        catch (ThreadStateException) { }
                    }
                    Volatile.Write(ref mixer, renderer);
                    token.ThrowIfCancellationRequested();
                    ready.TrySetResult(true);
                    var buffer = new short[FramesPerBuffer];
                    while (true)
                    {
                        token.ThrowIfCancellationRequested();
                        if (Interlocked.Exchange(ref resetRequested, 0) != 0) device.Reset();
                        renderer.Read(buffer, Volume);
                        device.Write(buffer, buffer.Length, token);
                    }
                }
            }
            catch (OperationCanceledException) { ready.TrySetCanceled(); throw; }
            catch (Exception error) { ready.TrySetException(error); throw; }
            finally
            {
                Volatile.Read(ref mixer)?.Silence();
                Volatile.Write(ref mixer, null);
                try { device?.Reset(); }
                finally
                {
                    try { device?.Dispose(); }
                    finally
                    {
                        try { Thread.CurrentThread.Priority = previousPriority; } catch (System.Security.SecurityException) { } catch (ThreadStateException) { }
                        finally { lock (lifecycle) { finished = true; lifetime.Dispose(); } }
                    }
                }
            }
        }

        public void Dispose()
        {
            lock (lifecycle)
            {
                if (disposed) return;
                disposed = true;
                if (!finished) lifetime.Cancel();
                if (!started) { lifetime.Dispose(); finished = true; ready.TrySetCanceled(); }
            }
        }
    }

    /// <summary>Bounded voices sharing the same embedded samples as ordinary preview.</summary>
    internal sealed class ManualPianoMixer31710
    {
        internal const int MaximumVoices = 128;
        private readonly object sync = new object();
        private readonly PianoSampleBank315 bank;
        private readonly List<Voice> voices = new List<Voice>();
        private readonly double[] mix = new double[ManualPianoAudio31710.FramesPerBuffer];
        private float previousVolume = -1;
        private const int AttackFrames3182 = 132, RetirementFrames3182 = 220;
        private readonly double[] retiredTail3182 = new double[RetirementFrames3182];
        private double polyphonyGain3182 = 1, limiterGain3182 = 1;

        private sealed class Voice
        {
            internal int Key;
            internal PianoSampleBank315.Region Sample;
            internal double Position, Step, Amplitude;
            internal int ReleaseRemaining = -1, ReleaseFrames, AttackPosition3182;
        }

        internal ManualPianoMixer31710(PianoSampleBank315 bank)
        { this.bank = bank ?? throw new ArgumentNullException(nameof(bank)); }
        internal int ActiveVoices { get { lock (sync) return voices.Count; } }

        internal void NoteOn(int key, int pitch)
        {
            if (pitch < 0 || pitch > 127) throw new ArgumentOutOfRangeException(nameof(pitch));
            lock (sync)
            {
                foreach (Voice voice in voices)
                    if (voice.Key == key && voice.ReleaseRemaining < 0) return;
                if (voices.Count >= MaximumVoices)
                {
                    int release = voices.FindIndex(voice => voice.ReleaseRemaining >= 0);
                    int victim = release >= 0 ? release : 0;
                    RetireVoice3182(voices[victim]); voices.RemoveAt(victim);
                }
                const int velocity = 100;
                PianoSampleBank315.Region sample = bank.Select(pitch, velocity);
                voices.Add(new Voice { Key = key, Sample = sample,
                    Step = bank.SampleRate / (double)PianoPcmRenderer.SampleRate * Math.Pow(2, (pitch - sample.RootKey + sample.TuneCents / 100.0) / 12.0),
                    Amplitude = .32 * Math.Pow(velocity / 127.0, 1.55) * sample.Gain,
                    ReleaseFrames = Math.Max(1, (int)Math.Ceiling(bank.ReleaseSeconds * PianoPcmRenderer.SampleRate)) });
            }
        }

        internal void NoteOff(int key)
        {
            lock (sync)
                foreach (Voice voice in voices)
                    if (voice.Key == key && voice.ReleaseRemaining < 0) voice.ReleaseRemaining = voice.ReleaseFrames;
        }

        internal void Silence()
        {
            lock (sync)
            {
                voices.Clear(); Array.Clear(retiredTail3182, 0, retiredTail3182.Length);
                previousVolume = -1; polyphonyGain3182 = limiterGain3182 = 1;
            }
        }

        private static bool VoiceEnded3182(Voice voice)
        { return voice.ReleaseRemaining == 0 || (!voice.Sample.Looped && voice.Position >= voice.Sample.FrameCount); }

        private static double NextVoiceSample3182(Voice voice, bool unwrapped)
        {
            double envelope = 1;
            if (voice.ReleaseRemaining > 0)
            { double release = voice.ReleaseRemaining-- / (double)voice.ReleaseFrames; envelope = release * release; }
            if (voice.AttackPosition3182 < AttackFrames3182)
                envelope *= voice.AttackPosition3182++ / (double)AttackFrames3182;
            double sample = unwrapped ? voice.Sample.SampleAtUnwrappedPosition(voice.Position) : voice.Sample.SampleAtValidatedPosition(voice.Position);
            voice.Position += voice.Step;
            return sample * voice.Amplitude * envelope;
        }

        private void RetireVoice3182(Voice voice)
        {
            // Voice stealing is bounded and click-free. The old voice's next
            // samples retain their phase and fade out instead of jumping to zero.
            for (int i = 0; i < retiredTail3182.Length && !VoiceEnded3182(voice); i++)
                retiredTail3182[i] += NextVoiceSample3182(voice, false) * (1 - i / (double)(retiredTail3182.Length - 1));
        }

        internal void Read(short[] destination, float volume)
        {
            if (destination == null || destination.Length < 1 || destination.Length > mix.Length)
                throw new ArgumentException("Недопустимый звуковой буфер.", nameof(destination));
            PianoPcmRenderer.ValidateVolume(volume);
            lock (sync)
            {
                int count = destination.Length;
                Array.Clear(mix, 0, count);
                int tail = Math.Min(count, retiredTail3182.Length);
                Array.Copy(retiredTail3182, mix, tail);
                Array.Copy(retiredTail3182, tail, retiredTail3182, 0, retiredTail3182.Length - tail);
                Array.Clear(retiredTail3182, retiredTail3182.Length - tail, tail);
                int kept = 0;
                int soundingVoices = voices.Count;
                for (int index = 0; index < voices.Count; index++)
                {
                    Voice voice = voices[index];
                    bool ended = false;
                    bool unwrapped = voice.Sample.ContainsUnwrappedSpan(voice.Position, voice.Position + (count - 1) * voice.Step);
                    for (int frame = 0; frame < count; frame++)
                    {
                        if (VoiceEnded3182(voice)) { ended = true; break; }
                        mix[frame] += NextVoiceSample3182(voice, unwrapped);
                    }
                    if (!ended) voices[kept++] = voice;
                }
                if (kept < voices.Count) voices.RemoveRange(kept, voices.Count - kept);
                if (previousVolume < 0) previousVolume = volume;
                double targetHeadroom = Math.Min(1, Math.Sqrt(4.0 / Math.Max(1, soundingVoices)));
                // A shared smooth gain maintains chord headroom before the
                // safety limiter. Do not hard-clip a sum of recorded voices.
                for (int frame = 0; frame < count; frame++)
                {
                    double gain = previousVolume + (volume - previousVolume) * (frame + 1.0) / count;
                    polyphonyGain3182 += (targetHeadroom - polyphonyGain3182) * (targetHeadroom < polyphonyGain3182 ? .009 : .00022);
                    double raw = mix[frame] * polyphonyGain3182 * gain;
                    double magnitude = Math.Abs(raw);
                    double targetLimiter = magnitude > .90 ? .90 / magnitude : 1;
                    if (targetLimiter < limiterGain3182) limiterGain3182 = targetLimiter;
                    else limiterGain3182 += (targetLimiter - limiterGain3182) * .00022;
                    destination[frame] = (short)Math.Round(raw * limiterGain3182 * 32767);
                }
                previousVolume = volume;
            }
        }
    }
}
