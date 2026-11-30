using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Media;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class GameAudioCapture3173RegressionTests
{
    private const long Origin = 20000000, Frequency = 10000000;

    public static void Run(Action<bool, string> check)
    {
        string folder = Path.Combine(Path.GetTempPath(), "PianinoGameAudio3173-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            Timeline(folder, check);
            FlagsAndSilence(folder, check);
            BoundsAndOwnership(folder, check);
            NativePacketBounds(folder, check);
            StartupCancellation(folder, check);
            check(Marshal.SizeOf(typeof(GameAudioNative3173.WaveFormat)) == 18
                && Marshal.SizeOf(typeof(GameAudioNative3173.PropVariantBlob)) == (IntPtr.Size == 8 ? 24 : 16)
                && Marshal.OffsetOf(typeof(GameAudioNative3173.PropVariantBlob), "Blob").ToInt32() == 8
                && Marshal.OffsetOf(typeof(GameAudioNative3173.Blob), "Data").ToInt32() == (IntPtr.Size == 8 ? 8 : 4),
                "WASAPI PCM and VT_BLOB activation layouts match the native ABI on this process architecture");
        }
        finally { Directory.Delete(folder, true); }
    }

    private static void Timeline(string folder, Action<bool, string> check)
    {
        string path = Path.Combine(folder, "timeline.wav");
        GameAudioCaptureResult3173 result;
        using (var writer = Writer(path))
        {
            writer.AddPacket(Pcm(441, 1000), 441, 1, 0, Qpc(441), Ticks(1323), Ticks(1323));
            writer.AddPacket(Pcm(441, 2000), 441, 1, 882, Qpc(1323), Ticks(2205), Ticks(2205));
            writer.AddPacket(Pcm(441, 3000), 441, 0, 1103, Qpc(1544), Ticks(2426), Ticks(2426));
            result = writer.Complete(Ticks(2646), false);
            check(ReferenceEquals(result, writer.Complete(Ticks(4410), true)),
                "completing a capture twice preserves the original stop boundary and result");
        }
        short[] pcm = ReadPcm(path, check);
        check(result.FramesWritten == 2646 && Near(result.DurationMs, 60) && pcm.Length == 5292
            && result.StartTimestamp == Origin && result.StopTimestamp == Ticks(2646) && result.StopwatchFrequency == Frequency,
            "recorded WAV duration and origin use the shared QPC clock rather than packet arrival or concatenation time");
        check(FramesAre(pcm, 0, 441, 0) && FramesAre(pcm, 441, 441, 1000)
            && FramesAre(pcm, 882, 441, 0) && FramesAre(pcm, 1323, 441, 2000)
            && FramesAre(pcm, 1764, 221, 3000) && FramesAre(pcm, 1985, 661, 0),
            "initial silence, a missing packet interval, an overlapping packet and the stop tail retain their exact PCM positions");
        check(result.InsertedSilenceFrames == 1543 && result.TrimmedOverlapFrames == 220
            && result.PacketCount == 3 && result.ReceivedFrames == 1323
            && result.InitialDiscontinuity && result.Discontinuities == 1 && result.TimestampErrors == 0
            && result.FirstPacketQpc100ns == Qpc(441) && result.LastPacketQpc100ns == Qpc(1544),
            "packet metadata separates startup discontinuity, later loss, QPC timestamps, gaps and duplicate overlap");
        check(result.Scope == GameAudioCaptureScope3173.ProcessTree && result.TargetProcessId == 123
            && result.HasSignal && Near(result.PeakAmplitude, 3000.0 / 32768) && result.ClippedFraction == 0,
            "source attribution and measured signal statistics describe the completed PCM file");
    }

    private static void FlagsAndSilence(string folder, Action<bool, string> check)
    {
        string invalidPath = Path.Combine(folder, "invalid-time.wav");
        GameAudioCaptureResult3173 invalid;
        using (var writer = Writer(invalidPath))
        {
            writer.AddPacket(Pcm(441, 700), 441, 4, 0, Qpc(441000), Ticks(882), Ticks(882));
            invalid = writer.Complete(Ticks(882), false);
        }
        short[] invalidPcm = ReadPcm(invalidPath, check);
        check(invalid.TimestampErrors == 1 && invalid.FramesWritten == 882
            && FramesAre(invalidPcm, 0, 441, 0) && FramesAre(invalidPcm, 441, 441, 700),
            "a flagged invalid QPC timestamp is counted and anchored conservatively to its observed arrival without compressing elapsed time");

        GameAudioCaptureResult3173 silent, empty;
        using (var writer = Writer(Path.Combine(folder, "silent.wav"), GameAudioCaptureScope3173.SystemMix))
        {
            writer.AddPacket(null, 441, 2, 0, Qpc(0), Ticks(441), Ticks(441));
            silent = writer.Complete(Ticks(441), false);
        }
        using (var writer = Writer(Path.Combine(folder, "no-packets.wav"))) empty = writer.Complete(Ticks(441), false);
        check(silent.PacketCount == 1 && silent.SilentPacketCount == 1 && silent.ReceivedFrames == 441
            && empty.PacketCount == 0 && empty.ReceivedFrames == 0
            && !silent.HasSignal && !empty.HasSignal && silent.RmsAmplitude == 0 && empty.RmsAmplitude == 0
            && silent.Scope == GameAudioCaptureScope3173.SystemMix && empty.Scope == GameAudioCaptureScope3173.ProcessTree,
            "explicit system-mix silence and receiving no packets remain distinct evidence and never acquire process-isolation claims");

        GameAudioCaptureResult3173 clipped;
        using (var writer = Writer(Path.Combine(folder, "clipping.wav")))
        {
            byte[] bytes = Samples(32767, -32768, 32605, 0, 32604, 1000, 1, -1);
            writer.AddPacket(bytes, 4, 0, 0, Qpc(0), Ticks(4), Ticks(4));
            clipped = writer.Complete(Ticks(4), false);
        }
        check(clipped.HasSignal && clipped.PeakAmplitude == 1 && Near(clipped.ClippedFraction, 3.0 / 8),
            "clipping counts actual PCM samples at the 99.5 percent threshold including the negative 16-bit extreme");
    }

    private static void BoundsAndOwnership(string folder, Action<bool, string> check)
    {
        string bounded = Path.Combine(folder, "bounded.wav");
        GameAudioCaptureResult3173 result;
        using (var writer = new GameAudioWaveWriter3173(bounded, Origin, Frequency, 90, GameAudioCaptureScope3173.ProcessTree, 123))
            result = writer.Complete(Origin + Frequency * 3600, false);
        check(result.LimitReached && result.FramesWritten == 90L * 44100 && result.StopTimestamp == Origin + 90L * Frequency
            && new FileInfo(bounded).Length == 15876044 && new FileInfo(bounded).Length < 20 * 1024 * 1024,
            "even an excessive requested stop time produces at most 90 seconds and less than 20 MiB of local PCM");

        string cancelled = Path.Combine(folder, "cancelled.wav");
        using (var writer = Writer(cancelled)) writer.AddPacket(Pcm(441, 10), 441, 0, 0, Qpc(0), Ticks(441), Ticks(441));
        check(!File.Exists(cancelled), "disposing unfinished PCM preparation removes only its own incomplete recording");

        string existing = Path.Combine(folder, "existing.wav");
        File.WriteAllText(existing, "KEEP");
        bool refused = false;
        try { using (Writer(existing)) { } } catch (IOException) { refused = true; }
        check(refused && File.ReadAllText(existing) == "KEEP", "a capture destination never overwrites an existing file");
        bool rejected = false;
        try { using (new GameAudioWaveWriter3173(Path.Combine(folder, "too-long.wav"), Origin, Frequency, 91, GameAudioCaptureScope3173.ProcessTree, 123)) { } }
        catch (ArgumentOutOfRangeException) { rejected = true; }
        check(rejected && !File.Exists(Path.Combine(folder, "too-long.wav")), "capture limits are validated before creating a file");
    }

    private static void StartupCancellation(string folder, Action<bool, string> check)
    {
        string path = Path.Combine(folder, "cancel-before-start.wav");
        using (var capture = new GameAudioLoopbackCapture3173(123, path, new CancellationToken(true)))
        {
            bool readyCancelled = false, completionCancelled = false;
            try { Await(capture.Ready, 2000); } catch (OperationCanceledException) { readyCancelled = true; }
            try { Await(capture.Completion, 2000); } catch (OperationCanceledException) { completionCancelled = true; }
            check(readyCancelled && completionCancelled && capture.StartTimestamp == 0 && !File.Exists(path),
                "startup cancellation is observed by Ready and Completion without native activation or a leftover WAV");
        }
        if (Environment.OSVersion.Platform != PlatformID.Win32NT)
            using (var capture = new GameAudioLoopbackCapture3173(123, Path.Combine(folder, "unsupported.wav"), CancellationToken.None))
            {
                bool readyUnavailable = false, completionUnavailable = false;
                try { Await(capture.Ready, 2000); } catch (PlatformNotSupportedException) { readyUnavailable = true; }
                try { Await(capture.Completion, 2000); } catch (PlatformNotSupportedException) { completionUnavailable = true; }
                check(readyUnavailable && completionUnavailable && !File.Exists(Path.Combine(folder, "unsupported.wav")),
                    "unsupported capture faults both observable tasks and does not silently record a different source");
            }
    }

    private static void NativePacketBounds(string folder, Action<bool, string> check)
    {
        var zeroHint = new GameAudioPacketBuffer3173(0);
        var largeHint = new GameAudioPacketBuffer3173(uint.MaxValue);
        check(zeroHint.AdvertisedBufferFrames == 0 && largeHint.AdvertisedBufferFrames == uint.MaxValue
            && zeroHint.CapacityBytes == 0 && largeHint.CapacityBytes == 0,
            "zero or very large virtual-client buffer hints are retained for diagnostics without allocating PCM or rejecting capture");
        byte[] source = Pcm(4096, 1234);
        IntPtr native = Marshal.AllocHGlobal(source.Length);
        try
        {
            Marshal.Copy(source, 0, native, source.Length);
            byte[] copied = zeroHint.CopyPacket(native, 441, 0);
            byte[] fromLargeHint = largeHint.CopyPacket(native, 441, 0);
            check(copied.Take(441 * 4).SequenceEqual(source.Take(441 * 4))
                && fromLargeHint.Take(441 * 4).SequenceEqual(source.Take(441 * 4))
                && zeroHint.CapacityBytes <= GameAudioPacketBuffer3173.MaximumBytes
                && largeHint.CapacityBytes == zeroHint.CapacityBytes,
                "actual PCM packets are copied byte-exactly with both zero and huge advertised buffer hints");
            string path = Path.Combine(folder, "zero-buffer-hint.wav");
            using (var writer = Writer(path))
            {
                writer.AddPacket(copied, 441, 0, 0, Qpc(0), Ticks(441), Ticks(441));
                writer.Complete(Ticks(441), false);
            }
            check(FramesAre(ReadPcm(path, check), 0, 441, 1234),
                "a zero advertised buffer preserves the real packet and its WAV timeline rather than producing a startup error or silence");
            byte[] smaller = zeroHint.CopyPacket(native, 200, 0);
            byte[] grown = zeroHint.CopyPacket(native, 4096, 0);
            byte[] repeated = zeroHint.CopyPacket(native, 4096, 0);
            check(ReferenceEquals(copied, smaller) && ReferenceEquals(grown, repeated)
                && grown.Take(source.Length).SequenceEqual(source) && zeroHint.MaximumPacketFrames == 4096
                && zeroHint.CapacityBytes >= source.Length && zeroHint.CapacityBytes <= GameAudioPacketBuffer3173.MaximumBytes,
                "packet storage is reused for equal or smaller packets and grows within the fixed memory limit when a larger real packet arrives");
        }
        finally { Marshal.FreeHGlobal(native); }

        var silence = new GameAudioPacketBuffer3173(1);
        check(silence.CopyPacket(IntPtr.Zero, (uint)GameAudioPacketBuffer3173.MaximumFrames, 2) == null
            && silence.CapacityBytes == 0 && silence.MaximumPacketFrames == GameAudioPacketBuffer3173.MaximumFrames,
            "an explicit silent packet needs no pointer or PCM allocation and may exceed the advertised hint only within the real packet limit");
        int rejected = 0;
        foreach (uint frames in new[] { 0U, (uint)GameAudioPacketBuffer3173.MaximumFrames + 1, uint.MaxValue })
            try { silence.CopyPacket(IntPtr.Zero, frames, 2); }
            catch (InvalidDataException) { rejected++; }
        check(rejected == 3 && silence.CapacityBytes == 0,
            "zero, oversized and uint-overflow-sized actual packets are rejected before allocation or pointer access, including silent packets");
        bool nullRejected = false;
        try { zeroHint.CopyPacket(IntPtr.Zero, 1, 0); } catch (InvalidDataException) { nullRejected = true; }
        check(nullRejected, "a non-silent actual packet with no native data remains an error even when its advertised buffer hint is zero");
    }

    // Invoked separately on Windows by --audio-capture-native3173. This records a
    // synthetic tone in this test process, not an actual game or the microphone.
    // COM/signature/activation failures on a supported system are failures, not
    // reclassified as a missing output endpoint.
    internal static int RunNativeSmokeCli(string[] args)
    {
        if (args == null || args.Length != 2)
        {
            Console.Error.WriteLine("Usage: --audio-capture-native3173 <new-output-directory>"); return 1;
        }
        string output = Path.GetFullPath(args[1]);
        if (File.Exists(output) || (Directory.Exists(output) && Directory.EnumerateFileSystemEntries(output).Any()))
        {
            Console.Error.WriteLine("Native audio smoke output must be a new or empty directory."); return 1;
        }
        Directory.CreateDirectory(output);
        Dictionary<string, object> report = RunNativeSmoke(output);
        string path = Path.Combine(output, "audio-capture-native3173.json");
        using (var file = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.Read))
        using (var text = new StreamWriter(file, new System.Text.UTF8Encoding(false)))
            text.Write(new JavaScriptSerializer { MaxJsonLength = 1024 * 1024, RecursionLimit = 64 }.Serialize(report));
        Console.WriteLine("Native process audio capture: " + report["Status"] + "; stage=" + report["Stage"]);
        return (bool)report["Passed"] ? 0 : (bool)report["Unavailable"] ? 2 : 1;
    }

    public static Dictionary<string, object> RunNativeSmoke(string outputDirectory)
    {
        var report = new Dictionary<string, object> {
            ["Schema"] = "pianino-game-audio-native-smoke3173-v1", ["Status"] = "fail", ["Passed"] = false,
            ["Unavailable"] = false, ["ActivationPassed"] = false, ["Stage"] = "platform",
            ["Scope"] = "ProcessTree", ["SyntheticAudioOnly"] = true
        };
        string folder = Path.Combine(Path.GetFullPath(outputDirectory), "capture-native-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        GameAudioLoopbackCapture3173 activeCapture = null;
        try
        {
            string reason = GameAudioLoopbackCapture3173.ProcessLoopbackUnavailableReason();
            if (reason != null) { report["Status"] = "unavailable"; report["Unavailable"] = true; report["Error"] = reason; return report; }
            int pid = Process.GetCurrentProcess().Id;
            report["TargetProcessId"] = pid; report["Stage"] = "activation";
            using (var capture = new GameAudioLoopbackCapture3173(pid, Path.Combine(folder, "self-process.wav"), CancellationToken.None,
                GameAudioCaptureScope3173.ProcessTree, 5))
            {
                activeCapture = capture;
                Await(capture.Ready, 18000); report["ActivationPassed"] = true;
                report["Stage"] = "render";
                uint renderEndpoints = waveOutGetNumDevs();
                report["RenderEndpointCount"] = renderEndpoints;
                if (renderEndpoints == 0)
                {
                    Await(capture.StopAsync(), 5000);
                    report["Status"] = "unavailable"; report["Unavailable"] = true;
                    report["Error"] = "Process loopback activation succeeded; no Windows render endpoint is available for the synthetic tone.";
                    return report;
                }
                string tonePath = Path.Combine(folder, "tone.wav");
                WriteTone(tonePath);
                Thread.Sleep(100);
                using (var player = new SoundPlayer(tonePath)) Await(Task.Run(() => player.PlaySync()), 10000);
                Thread.Sleep(200);
                report["Stage"] = "stop";
                Task<GameAudioCaptureResult3173> stopping = capture.StopAsync(); Await(stopping, 5000);
                GameAudioCaptureResult3173 data = stopping.GetAwaiter().GetResult();
                report["Capture"] = new Dictionary<string, object> {
                    ["Scope"] = data.Scope.ToString(), ["TargetProcessId"] = data.TargetProcessId,
                    ["SampleRate"] = data.SampleRate, ["Channels"] = data.Channels, ["BitsPerSample"] = data.BitsPerSample,
                    ["DurationMs"] = data.DurationMs, ["FramesWritten"] = data.FramesWritten,
                    ["StartTimestamp"] = data.StartTimestamp, ["StopTimestamp"] = data.StopTimestamp,
                    ["StopwatchFrequency"] = data.StopwatchFrequency, ["PacketCount"] = data.PacketCount,
                    ["AdvertisedBufferFrames"] = data.AdvertisedBufferFrames,
                    ["MaximumPacketFrames"] = data.MaximumPacketFrames,
                    ["PacketBufferCapacityBytes"] = data.PacketBufferCapacityBytes,
                    ["FirstPacketQpc100ns"] = data.FirstPacketQpc100ns, ["LastPacketQpc100ns"] = data.LastPacketQpc100ns,
                    ["Discontinuities"] = data.Discontinuities, ["TimestampErrors"] = data.TimestampErrors,
                    ["InsertedSilenceFrames"] = data.InsertedSilenceFrames, ["TrimmedOverlapFrames"] = data.TrimmedOverlapFrames,
                    ["HasSignal"] = data.HasSignal, ["PeakAmplitude"] = data.PeakAmplitude,
                    ["RmsAmplitude"] = data.RmsAmplitude, ["ClippedFraction"] = data.ClippedFraction,
                    ["FileBytes"] = new FileInfo(data.FilePath).Length
                };
                bool passed = data.Scope == GameAudioCaptureScope3173.ProcessTree && data.TargetProcessId == pid
                    && data.PacketCount > 0 && data.HasSignal && data.PeakAmplitude > 0.001
                    && data.FirstPacketQpc100ns > 0 && data.LastPacketQpc100ns >= data.FirstPacketQpc100ns
                    && data.StartTimestamp == capture.StartTimestamp && data.StopTimestamp > data.StartTimestamp
                    && data.DurationMs >= 1000 && data.DurationMs <= 5000 && data.ClippedFraction < 0.01
                    && data.MaximumPacketFrames > 0 && data.MaximumPacketFrames <= GameAudioPacketBuffer3173.MaximumFrames
                    && data.PacketBufferCapacityBytes > 0 && data.PacketBufferCapacityBytes <= GameAudioPacketBuffer3173.MaximumBytes
                    && data.TimestampErrors == 0 && new FileInfo(data.FilePath).Length == 44 + data.FramesWritten * 4;
                report["Stage"] = "assertions"; report["Passed"] = passed; report["Status"] = passed ? "pass" : "fail";
                if (!passed) report["Error"] = "Synthetic self-process tone capture did not satisfy signal, clock, format or file-integrity checks.";
            }
        }
        catch (Exception error)
        {
            int hr = NativeError(error);
            // Only explicit absent/disabled Windows audio service conditions are
            // infrastructure-unavailable. E_NOINTERFACE/E_INVALIDARG and generic
            // activation errors stay failed, including on a headless CI runner.
            bool unavailable = hr == unchecked((int)0x88890010) || hr == unchecked((int)0x80070422)
                || hr == unchecked((int)0x80070424) || error is PlatformNotSupportedException;
            report["Status"] = unavailable ? "unavailable" : "fail"; report["Unavailable"] = unavailable;
            report["Error"] = error.ToString(); report["HResult"] = "0x" + hr.ToString("X8");
        }
        finally
        {
            if (activeCapture != null) report["AdvertisedBufferFrames"] = activeCapture.AdvertisedBufferFrames;
            Directory.Delete(folder, true);
        }
        return report;
    }

    private static GameAudioWaveWriter3173 Writer(string path, GameAudioCaptureScope3173 scope = GameAudioCaptureScope3173.ProcessTree)
    { return new GameAudioWaveWriter3173(path, Origin, Frequency, 1, scope, 123); }
    private static long Ticks(long frame) { return Origin + (long)Math.Round(frame * (Frequency / 44100.0)); }
    private static ulong Qpc(long frame) { return (ulong)Ticks(frame); }
    private static bool Near(double left, double right) { return Math.Abs(left - right) < 0.000001; }
    private static byte[] Pcm(int frames, short amplitude)
    {
        var values = new short[frames * 2];
        for (int i = 0; i < frames; i++) { values[i * 2] = amplitude; values[i * 2 + 1] = (short)-amplitude; }
        return Samples(values);
    }
    private static byte[] Samples(params short[] samples)
    {
        var bytes = new byte[samples.Length * 2];
        for (int i = 0; i < samples.Length; i++) { bytes[i * 2] = (byte)samples[i]; bytes[i * 2 + 1] = (byte)(samples[i] >> 8); }
        return bytes;
    }
    private static bool FramesAre(short[] pcm, int start, int count, short value)
    {
        for (int i = start; i < start + count; i++) if (pcm[i * 2] != value || pcm[i * 2 + 1] != -value) return false;
        return true;
    }
    private static short[] ReadPcm(string path, Action<bool, string> check)
    {
        byte[] bytes = File.ReadAllBytes(path);
        check(bytes.Length >= 44 && System.Text.Encoding.ASCII.GetString(bytes, 0, 4) == "RIFF"
            && BitConverter.ToUInt32(bytes, 4) == bytes.Length - 8
            && System.Text.Encoding.ASCII.GetString(bytes, 8, 8) == "WAVEfmt "
            && BitConverter.ToUInt32(bytes, 16) == 16 && BitConverter.ToUInt16(bytes, 20) == 1
            && BitConverter.ToUInt16(bytes, 22) == 2 && BitConverter.ToUInt32(bytes, 24) == 44100
            && BitConverter.ToUInt16(bytes, 32) == 4 && BitConverter.ToUInt16(bytes, 34) == 16
            && System.Text.Encoding.ASCII.GetString(bytes, 36, 4) == "data"
            && BitConverter.ToUInt32(bytes, 40) == bytes.Length - 44,
            "completed capture has an independently checked PCM WAV header and exact chunk lengths");
        var samples = new short[(bytes.Length - 44) / 2];
        for (int i = 0; i < samples.Length; i++) samples[i] = BitConverter.ToInt16(bytes, 44 + i * 2);
        return samples;
    }
    private static void Await(Task task, int timeoutMs)
    {
        if (!ReferenceEquals(Task.WhenAny(task, Task.Delay(timeoutMs)).GetAwaiter().GetResult(), task))
            throw new TimeoutException("Audio capture test exceeded its bounded wait.");
        task.GetAwaiter().GetResult();
    }
    private static int NativeError(Exception error)
    {
        for (Exception current = error; current != null; current = current.InnerException)
            if (current is COMException) return current.HResult;
        return error.HResult;
    }
    private static void WriteTone(string path)
    {
        const int frames = 52920;
        var bytes = new byte[frames * 4];
        for (int frame = 0; frame < frames; frame++)
        {
            double envelope = Math.Min(1, Math.Min(frame / 441.0, (frames - frame - 1) / 441.0));
            short value = (short)Math.Round(10000 * envelope * Math.Sin(frame * 2 * Math.PI * 440 / 44100));
            bytes[frame * 4] = bytes[frame * 4 + 2] = (byte)value;
            bytes[frame * 4 + 1] = bytes[frame * 4 + 3] = (byte)(value >> 8);
        }
        using (var writer = new GameAudioWaveWriter3173(path, Origin, Frequency, 2, GameAudioCaptureScope3173.ProcessTree, Process.GetCurrentProcess().Id))
        {
            writer.AddPacket(bytes, frames, 0, 0, Qpc(0), Ticks(frames), Ticks(frames));
            writer.Complete(Ticks(frames), false);
        }
    }
    [DllImport("winmm.dll")] private static extern uint waveOutGetNumDevs();
}
