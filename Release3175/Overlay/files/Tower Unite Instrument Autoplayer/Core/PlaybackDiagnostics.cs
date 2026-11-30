using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    public sealed class PlaybackRunReport
    {
        public int Schema { get; set; } = 1;
        public string Version { get; set; } = typeof(Autoplayer).Assembly.GetName().Version.ToString(3);
        public string StartedUtc { get; set; }
        public string FinishedUtc { get; set; }
        public string Environment { get; set; }
        public string SourceName { get; set; }
        public long DocumentRevision { get; set; }
        public string Status { get; set; }
        public string Reason { get; set; }
        public string StopCause { get; set; }
        public KeyboardInputTrace3175 InputTrace { get; set; }
        public double PositionMs { get; set; }
        public double DurationMs { get; set; }
        public double PreparationMs { get; set; }
        public double MaximumLatenessMs { get; set; }
        public double MaximumKeyboardLatenessMs { get; set; }
        public string TimingBackend { get; set; }
        public bool UsesPreciseWaits { get; set; }
        public bool KeepsTimerResolutionWhenOccluded { get; set; }
        public PlaybackSchedulingReport Scheduling { get; set; }
        public int PlannedAttacksPerPass { get; set; }
        public long SentAttacks { get; set; }
        public int CompletedPasses { get; set; }
        public int Recoveries { get; set; }
        public int CompletedRecoveries { get; set; }
        // These are pauses in the application's sender timeline, not measured
        // game latency or network RTT. They remain separate from fixed tempo.
        public int StableInputPauseCount { get; set; }
        public double StableInputTotalPauseMs { get; set; }
        public double StableInputMaxPauseMs { get; set; }
        public bool UsedPreparedCache { get; set; }
        public string Evidence { get; set; } = "Учтены отправки клавиш из приложения. Приём нот и звук игры не измерены.";
        public KeyboardExecutionProfile Profile { get; set; }
        public KeyboardTimingAnalysis Timing { get; set; }
        public List<DiagnosticUiSample> UiSamples { get; set; } = new List<DiagnosticUiSample>();
        public List<PlaybackDelaySample> AttackDelays { get; set; } = new List<PlaybackDelaySample>();
        public int RecordedDelayCount { get; set; }
        public GameAudioEvidenceReport3173 AudioEvidence { get; set; }
    }

    public sealed class PlaybackDelaySample
    {
        public double PositionMs { get; set; }
        public double LatenessMs { get; set; }
        public int PhysicalKey { get; set; }
        public int Pass { get; set; }
    }

    // Written only by the dedicated playback worker. No allocation or locking per
    // attack; DTOs are created once after playback for the report/UI.
    internal sealed class PlaybackDelayTrace
    {
        private struct Sample { internal double At, Late; internal int Key, Pass; }
        private readonly Sample[] values = new Sample[1024];
        private int next, count;
        internal int RecordedCount { get; private set; }
        internal void Record(double at, double late, int key, int pass)
        {
            if (late < 5 || !SongDocumentCodec.Finite(at) || !SongDocumentCodec.Finite(late)) return;
            values[next] = new Sample { At = Math.Max(0, at), Late = late, Key = key, Pass = pass };
            next = (next + 1) % values.Length; count = Math.Min(count + 1, values.Length); RecordedCount++;
        }
        internal List<PlaybackDelaySample> Snapshot()
        {
            var result = new List<PlaybackDelaySample>(count);
            for (int i = 0; i < count; i++)
            {
                Sample value = values[(next - count + i + values.Length) % values.Length];
                result.Add(new PlaybackDelaySample { PositionMs = value.At, LatenessMs = value.Late, PhysicalKey = value.Key, Pass = value.Pass });
            }
            return result;
        }
    }

    public sealed class DiagnosticUiSample
    {
        public double ElapsedMs { get; set; }
        public double GapMs { get; set; }
        public double PlaybackPositionMs { get; set; }
        public long ManagedBytes { get; set; }
        public int Gen0 { get; set; }
        public int Gen2 { get; set; }
    }

    internal sealed class DiagnosticRing
    {
        private readonly object gate = new object();
        private readonly DiagnosticUiSample[] samples;
        private int next, count;
        internal DiagnosticRing(int capacity = 600)
        { if (capacity < 1 || capacity > 10000) throw new ArgumentOutOfRangeException(nameof(capacity)); samples = new DiagnosticUiSample[capacity]; }
        internal void Add(DiagnosticUiSample sample)
        { if (sample == null) return; lock (gate) { samples[next] = sample; next = (next + 1) % samples.Length; count = Math.Min(count + 1, samples.Length); } }
        internal List<DiagnosticUiSample> Snapshot()
        {
            lock (gate)
            {
                var result = new List<DiagnosticUiSample>(count);
                for (int i = 0; i < count; i++)
                {
                    var s = samples[(next - count + i + samples.Length) % samples.Length];
                    result.Add(new DiagnosticUiSample { ElapsedMs = s.ElapsedMs, GapMs = s.GapMs,
                        PlaybackPositionMs = s.PlaybackPositionMs, ManagedBytes = s.ManagedBytes, Gen0 = s.Gen0, Gen2 = s.Gen2 });
                }
                return result;
            }
        }
        internal void Clear() { lock (gate) { Array.Clear(samples, 0, samples.Length); next = count = 0; } }
    }

    internal static class PlaybackDiagnosticFiles
    {
        internal static string Save(object report, string applicationDirectory, string localApplicationData)
        {
            string text = new JavaScriptSerializer { MaxJsonLength = GameAudioDiagnosticStore3173.MaxTakeJsonBytes }.Serialize(report);
            if (Encoding.UTF8.GetByteCount(text) > GameAudioDiagnosticStore3173.MaxTakeJsonBytes)
                throw new IOException("Журнал слишком велик для отдельного файла. Попробуйте сохранить полный отчёт.");
            try { return Write(DiagnosticSupportBundle.WriteLogDirectory(applicationDirectory), text); }
            catch (Exception error)
            { throw new IOException("Не удалось сохранить отчёт в папке данных рядом с программой. Проверьте доступ к папке программы и свободное место.", error); }
        }
        private static string Write(string directory, string text)
        {
            Directory.CreateDirectory(directory);
            string path = Path.Combine(directory, "diagnostic-" + DateTime.UtcNow.ToString("yyyyMMdd-HHmmss-fff") + "Z-" + Guid.NewGuid().ToString("N") + ".json");
            string temporary = path + ".tmp";
            try
            {
                File.WriteAllText(temporary, text, new UTF8Encoding(false)); File.Move(temporary, path);
                DiagnosticLogRetention.Prune(directory, path);
                return path;
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }
    }

    internal sealed class PlaybackDiagnosticProbe
    {
        public string Kind { get; set; } = "Built-in recording sink; no external keyboard input";
        public string Environment { get; set; }
        public double PreparationMs { get; set; }
        public double PlaybackMs { get; set; }
        public double MaximumLatenessMs { get; set; }
        public int ExpectedAttacks { get; set; }
        public int RecordedAttacks { get; set; }
        public bool AllKeysReleased { get; set; }
        public bool Passed { get; set; }
        public string Error { get; set; }
    }

    internal static class PlaybackDiagnosticRunner
    {
        private sealed class RecordingSink : IKeyboardSink
        {
            internal int Attacks;
            internal readonly HashSet<VirtualKeyCode> Held = new HashSet<VirtualKeyCode>();
            public void KeyDown(VirtualKeyCode key) { if (!Held.Add(key)) throw new InvalidOperationException("Повторный KeyDown."); if (key != VirtualKeyCode.LSHIFT) Attacks++; }
            public void KeyUp(VirtualKeyCode key) { Held.Remove(key); }
        }
        internal static Task<PlaybackDiagnosticProbe> RunAsync(CancellationToken token)
        {
            return Task.Factory.StartNew(() =>
            {
                var result = new PlaybackDiagnosticProbe { Environment = System.Environment.OSVersion + "; " + System.Environment.Version };
                var sink = new RecordingSink();
                PlaybackEngine engine = null;
                var elapsed = Stopwatch.StartNew();
                try
                {
                    var source = new SongDocument { Notes = "aAaAaA[adg][ADG]aAaA", NormalDelayMs = 80, FastDelayMs = 40 };
                    var prepared = SongDocumentCodec.Prepare(source);
                    engine = new PlaybackEngine(prepared, sink, true, () => true, token, _ => { }, _ => { }, _ => { });
                    result.PreparationMs = elapsed.Elapsed.TotalMilliseconds;
                    result.ExpectedAttacks = engine.TimingAnalysis.PhysicalNoteCount;
                    elapsed.Restart();
                    engine.RunAsync(false).GetAwaiter().GetResult();
                    result.PlaybackMs = elapsed.Elapsed.TotalMilliseconds;
                    result.MaximumLatenessMs = engine.MaximumObservedLatenessMs;
                    result.RecordedAttacks = sink.Attacks;
                    result.AllKeysReleased = sink.Held.Count == 0;
                    result.Passed = result.ExpectedAttacks == result.RecordedAttacks && result.AllKeysReleased;
                }
                catch (OperationCanceledException) { throw; }
                catch (Exception error) { result.Error = error.Message; }
                finally { if (engine != null) engine.ReleaseAll(); }
                return result;
            }, token, TaskCreationOptions.LongRunning, TaskScheduler.Default);
        }
    }
}
