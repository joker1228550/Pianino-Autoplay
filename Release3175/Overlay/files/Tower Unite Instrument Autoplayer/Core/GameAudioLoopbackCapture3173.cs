using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal enum GameAudioCaptureScope3173 { ProcessTree = 0, SystemMix = 1 }

    internal interface IGameAudioCapture : IDisposable
    {
        Task Ready { get; }
        Task<GameAudioCaptureResult3173> Completion { get; }
        long StartTimestamp { get; }
        Task<GameAudioCaptureResult3173> StopAsync();
    }

    internal sealed class GameAudioCaptureResult3173
    {
        public string Schema { get; set; } = "pianino-game-audio-capture3173-v1";
        public string FilePath { get; set; }
        public GameAudioCaptureScope3173 Scope { get; set; }
        public int TargetProcessId { get; set; }
        // WAV frame zero and its end, in the same QPC units as keyboard dispatch.
        public long StartTimestamp { get; set; }
        public long StopTimestamp { get; set; }
        public long StopwatchFrequency { get; set; }
        public int SampleRate { get; set; } = 44100;
        public int Channels { get; set; } = 2;
        public int BitsPerSample { get; set; } = 16;
        public long FramesWritten { get; set; }
        public double DurationMs { get { return FramesWritten * 1000.0 / SampleRate; } }
        public int PacketCount { get; set; }
        public uint AdvertisedBufferFrames { get; set; }
        public int MaximumPacketFrames { get; set; }
        public int PacketBufferCapacityBytes { get; set; }
        public int SilentPacketCount { get; set; }
        public int Discontinuities { get; set; }
        public bool InitialDiscontinuity { get; set; }
        public int TimestampErrors { get; set; }
        public ulong FirstPacketQpc100ns { get; set; }
        public ulong LastPacketQpc100ns { get; set; }
        public ulong FirstPacketDevicePosition { get; set; }
        public ulong LastPacketDevicePosition { get; set; }
        public long ReceivedFrames { get; set; }
        public long InsertedSilenceFrames { get; set; }
        public long TrimmedOverlapFrames { get; set; }
        public long TruncatedTailFrames { get; set; }
        public bool LimitReached { get; set; }
        public bool HasSignal { get; set; }
        public double PeakAmplitude { get; set; }
        public double RmsAmplitude { get; set; }
        public double ClippedFraction { get; set; }
    }

    /// <summary>
    /// Explicit local-only recording of one selected process tree, or an explicitly
    /// chosen system mix. No microphone, injection or automatic fallback. WASAPI
    /// and the WAV writer live on one MTA worker, except the required MTA activation
    /// callback. The 90-second PCM16 stereo file is at most 15,876,044 bytes.
    /// Sources: Microsoft Windows-classic-samples/Samples/ApplicationLoopback;
    /// learn.microsoft.com/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-activateaudiointerfaceasync;
    /// learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer.
    /// </summary>
    internal sealed class GameAudioLoopbackCapture3173 : IGameAudioCapture
    {
        internal const int MaximumSeconds = 90;
        private readonly int targetProcessId, maximumSeconds;
        private readonly string path;
        private readonly GameAudioCaptureScope3173 scope;
        private readonly CancellationToken external;
        private readonly CancellationTokenSource stop = new CancellationTokenSource();
        private readonly TaskCompletionSource<bool> ready = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly Task<GameAudioCaptureResult3173> completion;
        private long startTimestamp, requestedStopTimestamp, advertisedBufferFrames = -1;
        private int disposed;

        public Task Ready { get { return ready.Task; } }
        public Task<GameAudioCaptureResult3173> Completion { get { return completion; } }
        public long StartTimestamp { get { return Interlocked.Read(ref startTimestamp); } }
        // -1 means GetBufferSize has not succeeded yet; zero is a valid hint for
        // a virtual process-loopback client and is not a packet allocation size.
        internal long AdvertisedBufferFrames { get { return Interlocked.Read(ref advertisedBufferFrames); } }

        internal GameAudioLoopbackCapture3173(int targetProcessId, string destinationPath, CancellationToken token,
            GameAudioCaptureScope3173 scope = GameAudioCaptureScope3173.ProcessTree, int maximumSeconds = MaximumSeconds)
        {
            if (scope != GameAudioCaptureScope3173.ProcessTree && scope != GameAudioCaptureScope3173.SystemMix)
                throw new ArgumentOutOfRangeException(nameof(scope));
            if (targetProcessId < 0 || (scope == GameAudioCaptureScope3173.ProcessTree && targetProcessId == 0))
                throw new ArgumentOutOfRangeException(nameof(targetProcessId));
            if (maximumSeconds < 1 || maximumSeconds > MaximumSeconds) throw new ArgumentOutOfRangeException(nameof(maximumSeconds));
            if (string.IsNullOrWhiteSpace(destinationPath)) throw new ArgumentException("Не задан путь локальной записи.", nameof(destinationPath));
            this.targetProcessId = targetProcessId; this.path = Path.GetFullPath(destinationPath);
            this.scope = scope; this.maximumSeconds = maximumSeconds; external = token;
            completion = Task.Factory.StartNew(Capture, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
            ObserveFault(ready.Task); ObserveFault(completion);
        }

        public async Task<GameAudioCaptureResult3173> StopAsync()
        {
            Interlocked.CompareExchange(ref requestedStopTimestamp, Stopwatch.GetTimestamp(), 0);
            try { stop.Cancel(); } catch (ObjectDisposedException) { }
            return await completion.ConfigureAwait(false);
        }

        private void ThrowIfAborted()
        {
            external.ThrowIfCancellationRequested();
            if (Volatile.Read(ref disposed) != 0) throw new OperationCanceledException("Запись звука закрыта.");
        }

        private GameAudioCaptureResult3173 Capture()
        {
            GameAudioNative3173.IMMDeviceEnumerator enumerator = null;
            GameAudioNative3173.IMMDevice endpoint = null;
            GameAudioNative3173.IAudioClient client = null;
            GameAudioNative3173.IAudioCaptureClient capture = null;
            GameAudioWaveWriter3173 writer = null;
            IntPtr format = IntPtr.Zero;
            bool comInitialized = false, started = false;
            using (var sampleReady = new AutoResetEvent(false))
            try
            {
                ThrowIfAborted();
                if (Environment.OSVersion.Platform != PlatformID.Win32NT)
                    throw new PlatformNotSupportedException("Запись звука игры доступна в Windows через WASAPI.");
                if (scope == GameAudioCaptureScope3173.ProcessTree)
                {
                    string reason = ProcessLoopbackUnavailableReason();
                    if (reason != null) throw new PlatformNotSupportedException(reason);
                }
                GameAudioNative3173.Check(GameAudioNative3173.CoInitializeEx(IntPtr.Zero, 0), "Не удалось открыть поток Windows Audio");
                comInitialized = true;
                if (scope == GameAudioCaptureScope3173.ProcessTree)
                    client = ActivateProcessClient();
                else
                {
                    enumerator = (GameAudioNative3173.IMMDeviceEnumerator)Activator.CreateInstance(
                        Type.GetTypeFromCLSID(new Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")));
                    GameAudioNative3173.Check(enumerator.GetDefaultAudioEndpoint(0, 1, out endpoint), "Основной звуковой выход Windows недоступен");
                    object instance; Guid id = typeof(GameAudioNative3173.IAudioClient).GUID;
                    GameAudioNative3173.Check(endpoint.Activate(ref id, 23, IntPtr.Zero, out instance), "Не удалось открыть выбранную запись общего звука");
                    client = (GameAudioNative3173.IAudioClient)instance;
                }
                ThrowIfAborted();
                if (stop.IsCancellationRequested) throw new OperationCanceledException("Запись остановлена до запуска.");
                // Process loopback does not require/GetMixFormat. Use the fixed
                // PCM format and auto-conversion from Microsoft's process sample.
                var wave = new GameAudioNative3173.WaveFormat { FormatTag = 1, Channels = 2, SampleRate = 44100,
                    BitsPerSample = 16, BlockAlign = 4, AverageBytesPerSecond = 176400, ExtraSize = 0 };
                format = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(GameAudioNative3173.WaveFormat)));
                Marshal.StructureToPtr(wave, format, false);
                Guid session = Guid.Empty;
                GameAudioNative3173.Check(client.Initialize(0, 0x80060000, 0, 0, format, ref session),
                    "Не удалось запустить PCM-запись выбранного источника звука");
                uint bufferFrames;
                GameAudioNative3173.Check(client.GetBufferSize(out bufferFrames), "Не удалось получить размер звукового буфера");
                Interlocked.Exchange(ref advertisedBufferFrames, bufferFrames);
                // Microsoft's ApplicationLoopback sample records this value but
                // drains actual packets via GetNextPacketSize/GetBuffer. Process
                // loopback is not tied to an endpoint: do not require a nonzero
                // endpoint buffer or allocate from this advertised value.
                var packetBuffer = new GameAudioPacketBuffer3173(bufferFrames);
                Guid captureId = typeof(GameAudioNative3173.IAudioCaptureClient).GUID; object captureObject;
                GameAudioNative3173.Check(client.GetService(ref captureId, out captureObject), "Источник не предоставляет поток записи звука");
                capture = (GameAudioNative3173.IAudioCaptureClient)captureObject;
                GameAudioNative3173.Check(client.SetEventHandle(sampleReady.SafeWaitHandle.DangerousGetHandle()), "Не удалось настроить уведомления Windows Audio");
                ThrowIfAborted();
                if (stop.IsCancellationRequested) throw new OperationCanceledException("Запись остановлена до запуска.");
                long origin = Stopwatch.GetTimestamp();
                writer = new GameAudioWaveWriter3173(path, origin, Stopwatch.Frequency, maximumSeconds, scope, targetProcessId);
                Interlocked.Exchange(ref startTimestamp, origin);
                GameAudioNative3173.Check(client.Start(), "Не удалось начать запись звука игры");
                started = true; ready.TrySetResult(true);
                long limit = origin + checked(Stopwatch.Frequency * (long)maximumSeconds);
                WaitHandle[] waits = { sampleReady, stop.Token.WaitHandle, external.WaitHandle };
                while (!stop.IsCancellationRequested && Stopwatch.GetTimestamp() < limit)
                {
                    ThrowIfAborted();
                    Drain(capture, writer, packetBuffer, limit);
                    if (!stop.IsCancellationRequested && Stopwatch.GetTimestamp() < limit) WaitHandle.WaitAny(waits, 20);
                }
                ThrowIfAborted();
                long requested = Interlocked.Read(ref requestedStopTimestamp);
                long ended = Math.Min(limit, requested == 0 ? Stopwatch.GetTimestamp() : requested);
                GameAudioNative3173.Check(client.Stop(), "Не удалось завершить запись звука"); started = false;
                Drain(capture, writer, packetBuffer, ended, true);
                ThrowIfAborted();
                GameAudioCaptureResult3173 result = writer.Complete(ended, ended >= limit);
                result.AdvertisedBufferFrames = bufferFrames;
                result.MaximumPacketFrames = packetBuffer.MaximumPacketFrames;
                result.PacketBufferCapacityBytes = packetBuffer.CapacityBytes;
                return result;
            }
            catch (OperationCanceledException) { ready.TrySetCanceled(); throw; }
            catch (Exception error) { ready.TrySetException(error); throw; }
            finally
            {
                if (started && client != null) try { client.Stop(); } catch { }
                writer?.Dispose();
                GameAudioNative3173.Release(capture); GameAudioNative3173.Release(client);
                GameAudioNative3173.Release(endpoint); GameAudioNative3173.Release(enumerator);
                if (format != IntPtr.Zero) Marshal.FreeHGlobal(format);
                if (comInitialized) GameAudioNative3173.CoUninitialize();
            }
        }

        private GameAudioNative3173.IAudioClient ActivateProcessClient()
        {
            using (var activation = new GameAudioActivationCallback3173(targetProcessId))
            {
                activation.Start();
                var clock = Stopwatch.StartNew();
                while (!activation.Completed.IsCompleted)
                {
                    ThrowIfAborted();
                    if (stop.IsCancellationRequested) throw new OperationCanceledException("Запись остановлена до запуска.");
                    if (clock.Elapsed.TotalSeconds >= 15)
                        throw new TimeoutException("Windows не завершила открытие звука выбранной игры. Общий звук автоматически не записывается.");
                    activation.Completed.Wait(25);
                }
                ThrowIfAborted();
                return (GameAudioNative3173.IAudioClient)activation.TakeClient();
            }
        }

        private void Drain(GameAudioNative3173.IAudioCaptureClient capture, GameAudioWaveWriter3173 writer,
            GameAudioPacketBuffer3173 packetBuffer, long endLimit, bool final = false)
        {
            // Bound one drain even if a faulty driver reports an endless queue.
            for (int packets = 0; packets < 4096; packets++)
            {
                ThrowIfAborted();
                uint pending;
                GameAudioNative3173.Check(capture.GetNextPacketSize(out pending), "Источник звука перестал отвечать");
                if (pending == 0) return;
                IntPtr packet; uint frames, flags; ulong position, qpc;
                GameAudioNative3173.Check(capture.GetBuffer(out packet, out frames, out flags, out position, out qpc), "Не удалось получить пакет звука игры");
                if (frames == 0) return;
                try
                {
                    byte[] bytes = packetBuffer.CopyPacket(packet, frames, flags);
                    long observed = Stopwatch.GetTimestamp();
                    long requested = Interlocked.Read(ref requestedStopTimestamp);
                    long end = endLimit;
                    if (requested != 0) end = Math.Min(end, requested);
                    writer.AddPacket(bytes, (int)frames, flags, position, qpc, observed, end);
                }
                finally { GameAudioNative3173.Check(capture.ReleaseBuffer(frames), "Не удалось освободить звуковой пакет"); }
                if (!final && Stopwatch.GetTimestamp() >= endLimit) return;
            }
        }

        internal static string ProcessLoopbackUnavailableReason()
        {
            if (Environment.OSVersion.Platform != PlatformID.Win32NT) return "Запись звука выбранной игры доступна только в Windows.";
            var version = new GameAudioNative3173.OsVersion { Size = (uint)Marshal.SizeOf(typeof(GameAudioNative3173.OsVersion)) };
            if (GameAudioNative3173.RtlGetVersion(ref version) != 0) return "Не удалось проверить поддержку записи отдельной игры в этой версии Windows.";
            return version.Major < 10 || version.Build < 20348
                ? "Для записи только выбранной игры требуется Windows сборки 20348 или новее. Запись общего звука можно выбрать отдельно; автоматически она не включается."
                : null;
        }

        private static void ObserveFault(Task task)
        { task.ContinueWith(failed => { var observed = failed.Exception; }, CancellationToken.None, TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default); }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref disposed, 1) != 0) return;
            try { stop.Cancel(); } catch (ObjectDisposedException) { }
            completion.ContinueWith(task => { var observed = task.Exception; stop.Dispose(); }, CancellationToken.None,
                TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
        }
    }

    // One reused managed buffer sized by actual packets, never by the virtual
    // client's GetBufferSize hint. Even a malformed uint frame count is checked
    // before allocation, pointer access or an int conversion.
    internal sealed class GameAudioPacketBuffer3173
    {
        internal const int MaximumBytes = 2 * 1024 * 1024;
        internal const int MaximumFrames = MaximumBytes / GameAudioWaveWriter3173.BlockAlign;
        private byte[] bytes;
        internal uint AdvertisedBufferFrames { get; private set; }
        internal int MaximumPacketFrames { get; private set; }
        internal int CapacityBytes { get { return bytes == null ? 0 : bytes.Length; } }

        internal GameAudioPacketBuffer3173(uint advertisedBufferFrames)
        { AdvertisedBufferFrames = advertisedBufferFrames; }

        internal byte[] CopyPacket(IntPtr packet, uint frames, uint flags)
        {
            long count = (long)frames * GameAudioWaveWriter3173.BlockAlign;
            if (frames == 0 || count > MaximumBytes)
                throw new InvalidDataException("Недопустимый пакет Windows Audio: " + frames + " кадров; предел "
                    + MaximumFrames + ", подсказка буфера " + AdvertisedBufferFrames + ".");
            bool silent = (flags & 2) != 0;
            if (!silent && packet == IntPtr.Zero)
                throw new InvalidDataException("Пустой звуковой пакет без признака тишины.");
            MaximumPacketFrames = Math.Max(MaximumPacketFrames, (int)frames);
            if (silent) return null;
            if (bytes == null || bytes.Length < count)
            {
                int capacity = bytes == null ? 4096 : bytes.Length;
                while (capacity < count) capacity = Math.Min(MaximumBytes, capacity * 2);
                bytes = new byte[capacity];
            }
            Marshal.Copy(packet, bytes, 0, (int)count);
            return bytes;
        }
    }

    // Pure bounded packet-to-WAV timeline, independently testable without WASAPI.
    // QPC holes are written as silence and overlaps are trimmed, never concatenated
    // into an artificially shorter song. Invalid timestamps are explicitly counted.
    internal sealed class GameAudioWaveWriter3173 : IDisposable
    {
        internal const int SampleRate = 44100, BlockAlign = 4;
        private readonly FileStream stream;
        private readonly long maximumFrames;
        private readonly byte[] silence = new byte[65536];
        private readonly GameAudioCaptureResult3173 result;
        private bool completed, disposed;
        internal long FramesWritten { get { return result.FramesWritten; } }

        internal GameAudioWaveWriter3173(string path, long origin, long frequency, int maximumSeconds,
            GameAudioCaptureScope3173 scope, int processId)
        {
            if (origin < 0 || frequency <= 0) throw new ArgumentOutOfRangeException(nameof(origin));
            if (maximumSeconds < 1 || maximumSeconds > GameAudioLoopbackCapture3173.MaximumSeconds)
                throw new ArgumentOutOfRangeException(nameof(maximumSeconds));
            maximumFrames = (long)SampleRate * maximumSeconds;
            result = new GameAudioCaptureResult3173 { FilePath = Path.GetFullPath(path), StartTimestamp = origin,
                StopwatchFrequency = frequency, Scope = scope, TargetProcessId = processId };
            Directory.CreateDirectory(Path.GetDirectoryName(result.FilePath));
            stream = new FileStream(result.FilePath, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.Read, 65536, FileOptions.SequentialScan);
            stream.Write(new byte[44], 0, 44);
        }

        internal void AddPacket(byte[] pcm, int frames, uint flags, ulong devicePosition, ulong qpc100ns,
            long observedTimestamp, long endTimestamp)
        {
            if (completed || disposed) throw new ObjectDisposedException(nameof(GameAudioWaveWriter3173));
            if (frames <= 0 || frames > GameAudioPacketBuffer3173.MaximumFrames || ((flags & 2) == 0 && (pcm == null || (long)frames * BlockAlign > pcm.Length)))
                throw new InvalidDataException("Некорректный пакет PCM.");
            if (result.PacketCount == 0)
            {
                result.FirstPacketQpc100ns = qpc100ns; result.FirstPacketDevicePosition = devicePosition;
                result.InitialDiscontinuity = (flags & 1) != 0;
            }
            else if ((flags & 1) != 0) result.Discontinuities++;
            result.PacketCount++; result.ReceivedFrames += frames;
            result.LastPacketQpc100ns = qpc100ns; result.LastPacketDevicePosition = devicePosition;
            bool silent = (flags & 2) != 0;
            if (silent) result.SilentPacketCount++;
            double at = ((double)qpc100ns - result.StartTimestamp * (10000000.0 / result.StopwatchFrequency)) * (SampleRate / 10000000.0);
            long observedEnd = FrameAt(observedTimestamp);
            bool reliable = (flags & 4) == 0 && qpc100ns != 0 && !double.IsNaN(at) && !double.IsInfinity(at)
                && at >= -2.0 * SampleRate && at + frames <= observedEnd + SampleRate / 10;
            if (!reliable) { result.TimestampErrors++; at = observedEnd - frames; }
            long first = (long)Math.Round(at, MidpointRounding.AwayFromZero);
            long end = Math.Max(0, Math.Min(maximumFrames, FrameAt(endTimestamp)));
            long skipped = Math.Min(frames, Math.Max(0, result.FramesWritten - first));
            result.TrimmedOverlapFrames += skipped;
            if (skipped >= frames) return;
            long start = first + skipped;
            if (start > result.FramesWritten) PadTo(Math.Min(start, end));
            int count = (int)Math.Max(0, Math.Min(frames - skipped, end - result.FramesWritten));
            if (count == 0) return;
            if (silent) WriteZeros(count); else stream.Write(pcm, checked((int)skipped * BlockAlign), count * BlockAlign);
            result.FramesWritten += count;
        }

        private long FrameAt(long timestamp)
        { return (long)Math.Round((timestamp - result.StartTimestamp) * (SampleRate / (double)result.StopwatchFrequency), MidpointRounding.AwayFromZero); }

        private void PadTo(long frame)
        {
            long count = frame - result.FramesWritten;
            if (count <= 0) return;
            WriteZeros(count); result.FramesWritten += count; result.InsertedSilenceFrames += count;
        }

        private void WriteZeros(long frames)
        {
            long bytes = frames * BlockAlign;
            while (bytes > 0) { int count = (int)Math.Min(bytes, silence.Length); stream.Write(silence, 0, count); bytes -= count; }
        }

        internal GameAudioCaptureResult3173 Complete(long stopTimestamp, bool limitReached)
        {
            if (disposed) throw new ObjectDisposedException(nameof(GameAudioWaveWriter3173));
            if (completed) return result;
            long frames = Math.Max(0, Math.Min(maximumFrames, FrameAt(stopTimestamp)));
            if (frames < result.FramesWritten)
            {
                result.TruncatedTailFrames = result.FramesWritten - frames;
                stream.SetLength(44 + frames * BlockAlign); result.FramesWritten = frames;
            }
            else PadTo(frames);
            result.StopTimestamp = Math.Max(result.StartTimestamp, Math.Min(stopTimestamp,
                result.StartTimestamp + (long)Math.Round(maximumFrames * (result.StopwatchFrequency / (double)SampleRate))));
            result.LimitReached = limitReached || frames >= maximumFrames;
            stream.Position = 0;
            using (var header = new BinaryWriter(stream, Encoding.ASCII, true))
            {
                header.Write(Encoding.ASCII.GetBytes("RIFF")); header.Write(checked((uint)(36 + frames * BlockAlign)));
                header.Write(Encoding.ASCII.GetBytes("WAVEfmt ")); header.Write((uint)16); header.Write((ushort)1);
                header.Write((ushort)2); header.Write((uint)SampleRate); header.Write((uint)(SampleRate * BlockAlign));
                header.Write((ushort)BlockAlign); header.Write((ushort)16);
                header.Write(Encoding.ASCII.GetBytes("data")); header.Write(checked((uint)(frames * BlockAlign)));
            }
            MeasureFinalPcm(); stream.Flush(true); completed = true;
            return result;
        }

        private void MeasureFinalPcm()
        {
            stream.Position = 44;
            var bytes = new byte[65536]; long samples = 0, clipped = 0; double squares = 0; int peak = 0, low = -1;
            int count;
            while ((count = stream.Read(bytes, 0, bytes.Length)) > 0)
                for (int i = 0; i < count; i++)
                {
                    if (low < 0) { low = bytes[i]; continue; }
                    int sample = (short)(low | bytes[i] << 8); low = -1;
                    int absolute = Math.Abs(sample); peak = Math.Max(peak, absolute);
                    squares += (double)sample * sample; samples++; if (absolute >= 32605) clipped++;
                }
            result.HasSignal = peak > 0; result.PeakAmplitude = peak / 32768.0;
            result.RmsAmplitude = samples == 0 ? 0 : Math.Sqrt(squares / samples) / 32768.0;
            result.ClippedFraction = samples == 0 ? 0 : (double)clipped / samples;
        }

        public void Dispose()
        {
            if (disposed) return; disposed = true;
            stream.Dispose();
            if (!completed) try { File.Delete(result.FilePath); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    // Public COM-visible interfaces are necessary even though the application API
    // is internal. The managed callback is free-threaded and advertises agility.
    [ComVisible(true), Guid("41D949AB-9862-444A-80F6-C261334DA5EB"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IGameAudioActivationCompleted3173
    { [PreserveSig] int ActivateCompleted(IGameAudioActivationOperation3173 operation); }

    [ComVisible(true), ComImport, Guid("72A22D78-CDE4-431D-B8CC-843A71199B6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IGameAudioActivationOperation3173
    { [PreserveSig] int GetActivateResult(out int activationResult, [MarshalAs(UnmanagedType.IUnknown)] out object activatedInterface); }

    [ComVisible(true), Guid("94EA2B94-E9CC-49E0-C0FF-EE64CA8F5B90"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IGameAudioAgile3173 { }

    [ComVisible(true), ClassInterface(ClassInterfaceType.None)]
    public sealed class GameAudioActivationCallback3173 : IGameAudioActivationCompleted3173, IGameAudioAgile3173, IDisposable
    {
        private readonly object gate = new object();
        private readonly TaskCompletionSource<bool> completed = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private IntPtr parameters, variant;
        private IGameAudioActivationOperation3173 operation;
        private object client;
        private Exception error;
        private bool abandoned, finished;
        internal Task Completed { get { return completed.Task; } }

        internal GameAudioActivationCallback3173(int processId)
        {
            parameters = Marshal.AllocHGlobal(12);
            Marshal.WriteInt32(parameters, 0, 1); // AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK
            Marshal.WriteInt32(parameters, 4, processId);
            Marshal.WriteInt32(parameters, 8, 0); // INCLUDE_TARGET_PROCESS_TREE
            var value = new GameAudioNative3173.PropVariantBlob { Type = 65,
                Blob = new GameAudioNative3173.Blob { Size = 12, Data = parameters } };
            variant = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(GameAudioNative3173.PropVariantBlob)));
            Marshal.StructureToPtr(value, variant, false);
        }

        internal void Start()
        {
            try
            {
                Guid id = typeof(GameAudioNative3173.IAudioClient).GUID;
                IGameAudioActivationOperation3173 created;
                int hr = GameAudioNative3173.ActivateAudioInterfaceAsync("VAD\\Process_Loopback", ref id, variant, this, out created);
                lock (gate)
                {
                    if (finished || abandoned) GameAudioNative3173.Release(created); else operation = created;
                }
                GameAudioNative3173.Check(hr, "Windows не открыла звук выбранной игры; запись общего звука автоматически не включается");
            }
            catch (Exception failure) { Finish(null, failure); }
        }

        public int ActivateCompleted(IGameAudioActivationOperation3173 asyncOperation)
        {
            object activated = null;
            try
            {
                int activationResult;
                GameAudioNative3173.Check(asyncOperation.GetActivateResult(out activationResult, out activated), "Не удалось получить результат открытия звука игры");
                GameAudioNative3173.Check(activationResult, "Запись звука выбранной игры недоступна; общий звук автоматически не записывается");
                Finish(activated, null); activated = null;
            }
            catch (Exception failure) { Finish(null, failure); }
            finally { GameAudioNative3173.Release(activated); }
            return 0;
        }

        private void Finish(object activated, Exception failure)
        {
            lock (gate)
            {
                if (finished) { GameAudioNative3173.Release(activated); return; }
                finished = true; error = failure;
                if (abandoned) GameAudioNative3173.Release(activated); else client = activated;
                GameAudioNative3173.Release(operation); operation = null;
                if (variant != IntPtr.Zero) { Marshal.FreeHGlobal(variant); variant = IntPtr.Zero; }
                if (parameters != IntPtr.Zero) { Marshal.FreeHGlobal(parameters); parameters = IntPtr.Zero; }
                completed.TrySetResult(true);
            }
        }

        internal object TakeClient()
        {
            lock (gate)
            {
                if (!finished) throw new InvalidOperationException("Открытие звука ещё не завершено.");
                if (error != null) throw error;
                if (abandoned || client == null) throw new OperationCanceledException("Открытие звука отменено.");
                object result = client; client = null; return result;
            }
        }

        public void Dispose()
        {
            lock (gate)
            {
                abandoned = true; GameAudioNative3173.Release(client); client = null;
                GameAudioNative3173.Release(operation); operation = null;
                // A pending native activation owns its callback and parameter
                // lifetime. Its eventual callback frees both allocations even if
                // the capture worker already returned on cancellation/timeout.
            }
        }
    }

    internal static class GameAudioNative3173
    {
        internal static void Check(int result, string explanation)
        { if (result < 0) throw new InvalidOperationException(explanation + " (0x" + result.ToString("X8") + ").", Marshal.GetExceptionForHR(result)); }
        internal static void Release(object value)
        { if (value != null && Marshal.IsComObject(value)) try { Marshal.ReleaseComObject(value); } catch { } }

        [StructLayout(LayoutKind.Sequential)] internal struct Blob { internal uint Size; internal IntPtr Data; }
        [StructLayout(LayoutKind.Sequential)] internal struct PropVariantBlob { internal ushort Type, Reserved1, Reserved2, Reserved3; internal Blob Blob; }
        [StructLayout(LayoutKind.Sequential, Pack = 2)] internal struct WaveFormat
        { internal ushort FormatTag, Channels; internal uint SampleRate, AverageBytesPerSecond; internal ushort BlockAlign, BitsPerSample, ExtraSize; }
        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] internal struct OsVersion
        { internal uint Size, Major, Minor, Build, Platform; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string ServicePack; }
        [DllImport("ntdll.dll")] internal static extern int RtlGetVersion(ref OsVersion version);
        [DllImport("ole32.dll")] internal static extern int CoInitializeEx(IntPtr reserved, uint mode);
        [DllImport("ole32.dll")] internal static extern void CoUninitialize();
        [DllImport("Mmdevapi.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        internal static extern int ActivateAudioInterfaceAsync([MarshalAs(UnmanagedType.LPWStr)] string path, ref Guid id,
            IntPtr parameters, IGameAudioActivationCompleted3173 callback, out IGameAudioActivationOperation3173 operation);

        [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        internal interface IMMDeviceEnumerator
        {
            [PreserveSig] int EnumAudioEndpoints(int dataFlow, uint state, out IntPtr devices);
            [PreserveSig] int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice device);
            [PreserveSig] int GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out IMMDevice device);
            [PreserveSig] int RegisterEndpointNotificationCallback(IntPtr callback);
            [PreserveSig] int UnregisterEndpointNotificationCallback(IntPtr callback);
        }
        [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        internal interface IMMDevice
        {
            [PreserveSig] int Activate(ref Guid id, uint context, IntPtr parameters, [MarshalAs(UnmanagedType.IUnknown)] out object result);
            [PreserveSig] int OpenPropertyStore(uint access, out IntPtr store);
            [PreserveSig] int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
            [PreserveSig] int GetState(out uint state);
        }
        [ComImport, Guid("1CB9AD4C-DBFA-4C32-B178-C2F568A703B2"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        internal interface IAudioClient
        {
            [PreserveSig] int Initialize(int mode, uint flags, long duration, long period, IntPtr format, ref Guid session);
            [PreserveSig] int GetBufferSize(out uint frames);
            [PreserveSig] int GetStreamLatency(out long latency);
            [PreserveSig] int GetCurrentPadding(out uint frames);
            [PreserveSig] int IsFormatSupported(int mode, IntPtr format, out IntPtr closest);
            [PreserveSig] int GetMixFormat(out IntPtr format);
            [PreserveSig] int GetDevicePeriod(out long normal, out long minimum);
            [PreserveSig] int Start();
            [PreserveSig] int Stop();
            [PreserveSig] int Reset();
            [PreserveSig] int SetEventHandle(IntPtr handle);
            [PreserveSig] int GetService(ref Guid id, [MarshalAs(UnmanagedType.IUnknown)] out object service);
        }
        [ComImport, Guid("C8ADBD64-E71E-48A0-A4DE-185C395CD317"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        internal interface IAudioCaptureClient
        {
            [PreserveSig] int GetBuffer(out IntPtr data, out uint frames, out uint flags, out ulong position, out ulong qpc);
            [PreserveSig] int ReleaseBuffer(uint frames);
            [PreserveSig] int GetNextPacketSize(out uint frames);
        }
    }
}
