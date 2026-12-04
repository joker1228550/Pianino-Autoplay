using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class MeasureRecognitionGrowth3177
{
    private static int Main(string[] args)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || args.Length != 3)
            throw new ArgumentException("Native Windows required: owned-profile synthetic-wav output.");
        string profile = Path.GetFullPath(args[0]), input = Path.GetFullPath(args[1]), output = Path.GetFullPath(args[2]);
        if (Directory.Exists(output)) throw new IOException("Use a new report directory.");
        Directory.CreateDirectory(output);
        Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
        // The integration installer was explicitly given this profile's
        // workspace/song-recognition root. Reuse that same settings root,
        // rather than measuring an accidental second installation below it.
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", profile);
        Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", Path.Combine(profile, "playlist"));
        Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", Path.Combine(profile, "logs"));
        Environment.SetEnvironmentVariable("PIANINO_BROWSER_PROFILE", Path.Combine(profile, "browser"));
        Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
        WorkspaceStorage.Initialize(AppDomain.CurrentDomain.BaseDirectory);
        var paths = WorkspaceStorage.Current;
        if (!Directory.Exists(LongPathFileSystem312.ForIo(paths.Recognition))
            || Directory.EnumerateFiles(LongPathFileSystem312.ForIo(paths.Recognition), "model.safetensors", SearchOption.AllDirectories).Count() != 4)
            throw new InvalidDataException("The previously installed owned recognition runtime was not selected.");
        string inputHash = Hash(input);
        var snapshots = new List<object>(); var elapsed = new List<double>(); var saved = new Dictionary<string, string>();
        snapshots.Add(Snapshot("before", paths, profile));
        using (var queue = new SongRecognitionQueue3170())
        {
            queue.InitializeAsync().GetAwaiter().GetResult();
            for (int i = 1; i <= 11; i++)
            {
                var clock = Stopwatch.StartNew();
                string id = queue.EnqueueAsync(input, new SongRecognitionOptions3170 { AnalysisEngine = SongRecognitionEngines3171.Dettato }).GetAwaiter().GetResult();
                SongRecognitionJob3170 job;
                while (true)
                {
                    job = queue.GetSnapshot().Single(x => x.Id == id);
                    if (job.State == SongRecognitionState3170.Ready) break;
                    if (job.State == SongRecognitionState3170.Failed || job.State == SongRecognitionState3170.NoNotes)
                        throw new InvalidOperationException("Synthetic analysis failed: " + job.Error);
                    if (clock.Elapsed.TotalMinutes > 8) throw new TimeoutException("Owned analysis exceeded its deadline.");
                    Thread.Sleep(100);
                }
                elapsed.Add(clock.Elapsed.TotalSeconds);
                saved[job.SourceMidiPath] = Hash(job.SourceMidiPath);
                if (!string.IsNullOrEmpty(job.PianoMidiPath)) saved[job.PianoMidiPath] = Hash(job.PianoMidiPath);
                if (i == 1 || i == 5 || i == 10 || i == 11) snapshots.Add(Snapshot("after_" + i, paths, profile));
            }
            queue.StopAsync().GetAwaiter().GetResult();
        }
        var cleaned = RecognitionStorage3175.Clean(paths);
        snapshots.Add(Snapshot("after_cleanup", paths, profile));
        bool preserved = inputHash == Hash(input) && saved.All(x => File.Exists(x.Key) && Hash(x.Key) == x.Value);
        var repeat = RecognitionStorage3175.Clean(paths);
        var report = new { passed = preserved && !cleaned.Cancelled && cleaned.Errors.Count == 0 && repeat.FilesDeleted == 0,
            native_windows = true, synthetic_input_sha256 = inputHash, full_dettato_engine = true,
            completed_jobs = 11, seconds = elapsed, snapshots = snapshots, cleanup = cleaned, repeated_cleanup = repeat,
            protected_output_files = saved.Count, inputs_and_midi_preserved = preserved,
            scope = "Production queue and full installed Dettato; 11 repeated analyses of the same synthetic 8-second fixture. This measures per-job disk growth and shared runtime reuse, not long user songs or fresh live game audio." };
        File.WriteAllText(Path.Combine(output, "recognition-growth.json"), new JavaScriptSerializer { MaxJsonLength = 16000000 }.Serialize(report));
        return report.passed ? 0 : 1;
    }
    private static object Snapshot(string phase, WorkspaceStoragePaths paths, string profile)
    {
        using (var process = Process.GetCurrentProcess())
        {
            process.Refresh();
            return new { phase = phase, total_profile_bytes = Directory.GetFiles(LongPathFileSystem312.ForIo(profile), "*", SearchOption.AllDirectories)
                    .Sum(p => new FileInfo(LongPathFileSystem312.ForIo(p)).Length),
                working_set_bytes = process.WorkingSet64, private_bytes = process.PrivateMemorySize64,
                handles = process.HandleCount, threads = process.Threads.Count, process_cpu_ms = process.TotalProcessorTime.TotalMilliseconds,
                recognition = RecognitionStorage3175.Scan(paths) };
        }
    }
    private static string Hash(string path)
    { using (var sha = SHA256.Create()) using (var stream = File.OpenRead(path)) return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
}
