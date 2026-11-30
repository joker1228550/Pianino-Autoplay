using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class GameAudioWorkerBundle3173RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        string directory = Path.Combine(Path.GetTempPath(), "piano-worker-race-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        try
        {
            byte[] expected = { 1, 2, 3, 4, 5, 6 };
            string path = Path.Combine(directory, "verified.py");
            var race = new IOException("Another atomic publisher won.");
            SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) =>
            {
                File.WriteAllBytes(destination, bytes);
                throw race;
            });
            check(File.ReadAllBytes(path).SequenceEqual(expected),
                "a competing worker publication succeeds only after the winner's exact embedded bytes are verified");

            File.Delete(path);
            bool mismatchRejected = false;
            try
            {
                SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) =>
                {
                    File.WriteAllBytes(destination, new byte[] { 1, 2, 3, 4, 5, 7 }); // Same length, different hash.
                    throw race;
                });
            }
            catch (IOException error) { mismatchRejected = ReferenceEquals(error, race); }
            check(mismatchRejected, "a same-sized corrupt concurrent worker file never satisfies the verified-winner exception path");

            File.Delete(path);
            bool missingRejected = false;
            try { SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) => { throw race; }); }
            catch (IOException error) { missingRejected = ReferenceEquals(error, race); }
            check(missingRejected, "an I/O failure with no completed worker output remains an error rather than a fabricated successful install");

            bool unverifiedWriteRejected = false;
            try
            {
                SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected,
                    (destination, bytes) => File.WriteAllBytes(destination, new byte[] { 1, 2, 3, 4, 5, 7 }));
            }
            catch (InvalidDataException) { unverifiedWriteRejected = true; }
            check(unverifiedWriteRejected, "a publisher returning normally with same-sized corrupt output is rejected by post-publication verification");

            SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected);
            bool called = false;
            SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) => { called = true; });
            check(!called && File.ReadAllBytes(path).SequenceEqual(expected),
                "a verified immutable worker file is reused without rewriting another running recognizer's code");
            check(!File.Exists(path + ".bak"),
                "repair replaces a corrupt worker atomically without creating a shared backup pathname");

            using (var activeReader = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                called = false;
                SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) => { called = true; });
                check(!called && activeReader.ReadByte() == expected[0],
                    "an existing verified worker remains usable while a recognizer holds a read handle that denies replacement");
            }

            ValidatePublicationIsolation(directory, expected, check);

            string workers = Path.Combine(directory, "workers");
            using (var start = new ManualResetEventSlim(false))
            {
                var readers = Enumerable.Range(0, 8).Select(index => Task.Factory.StartNew(() =>
                { start.Wait(); return SongRecognitionWorkerBundle3170.Ensure(workers); },
                    CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default)).ToArray();
                start.Set(); if (!Task.WaitAll(readers, 30000)) throw new TimeoutException("Concurrent worker preparation did not finish.");
                string materialized = readers[0].Result;
                check(readers.All(reader => reader.Result == materialized) && ExactEmbeddedBundle(materialized)
                    && Directory.GetFiles(materialized, "*.tmp", SearchOption.AllDirectories).Length == 0
                    && Directory.GetFiles(materialized, "*.bak", SearchOption.AllDirectories).Length == 0,
                    "eight parallel first-start workers converge on every exact embedded byte without temporary or shared backup files");
                check(SongRecognitionWorkerBundle3170.Ensure(workers) == materialized,
                    "the shared content-addressed recognition bundle remains reusable after concurrent preparation");
            }
            if (Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null)
                ValidateIndependentProcesses(directory, check);
        }
        finally { Directory.Delete(directory, true); }
    }

    private static void ValidatePublicationIsolation(string directory, byte[] expected, Action<bool, string> check)
    {
        string path = Path.Combine(directory, "paused.py"), independent = Path.Combine(directory, "independent.py");
        using (var entered = new ManualResetEventSlim(false))
        using (var release = new ManualResetEventSlim(false))
        using (var followerEntered = new ManualResetEventSlim(false))
        {
            int publishers = 0;
            var first = Task.Factory.StartNew(() => SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected,
                (destination, bytes) =>
                {
                    Interlocked.Increment(ref publishers);
                    File.WriteAllBytes(destination, new byte[] { 1, 2, 3, 4, 5, 7 });
                    entered.Set();
                    if (!release.Wait(5000)) throw new TimeoutException("Owned paused publisher was not released.");
                    File.WriteAllBytes(destination, bytes);
                }), CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
            Task follower = null, other = null;
            bool followerWaited = false, independentCompleted = false;
            try
            {
                if (!entered.Wait(5000)) throw new TimeoutException("Owned publisher did not start.");
                follower = Task.Factory.StartNew(() =>
                {
                    followerEntered.Set();
                    SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) =>
                    { Interlocked.Increment(ref publishers); File.WriteAllBytes(destination, bytes); });
                }, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                if (!followerEntered.Wait(2000)) throw new TimeoutException("Owned follower did not start.");
                followerWaited = !follower.Wait(150);
                other = Task.Factory.StartNew(() => SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(independent, expected),
                    CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                independentCompleted = other.Wait(2000);
            }
            finally
            {
                release.Set();
                if (!Task.WaitAll(new[] { first, follower, other }.Where(task => task != null).ToArray(), 15000))
                    throw new TimeoutException("Owned publication isolation fixture did not finish.");
            }
            check(followerWaited && publishers == 1 && File.ReadAllBytes(path).SequenceEqual(expected),
                "a concurrent reader waits through another publisher's incomplete write and reuses its verified result without replacing it");
            check(independentCompleted && File.ReadAllBytes(independent).SequenceEqual(expected),
                "a blocked worker file never holds a global publication lock or prevents a different file from being prepared");
        }
    }

    private static bool ExactEmbeddedBundle(string directory)
    {
        const string prefix = "Pianino.Recognition.";
        Assembly assembly = typeof(SongRecognitionWorkerBundle3170).Assembly;
        string[] resources = assembly.GetManifestResourceNames().Where(name => name.StartsWith(prefix, StringComparison.Ordinal)).ToArray();
        if (resources.Length < 7) return false;
        foreach (string resource in resources)
        {
            string relative = resource.Substring(prefix.Length);
            if (relative.StartsWith("LICENSES.", StringComparison.Ordinal)) relative = "LICENSES/" + relative.Substring("LICENSES.".Length);
            string path = Path.Combine(directory, relative.Replace('/', Path.DirectorySeparatorChar));
            using (var source = assembly.GetManifestResourceStream(resource))
            using (var bytes = new MemoryStream())
            {
                source.CopyTo(bytes);
                if (!File.Exists(path) || !File.ReadAllBytes(path).SequenceEqual(bytes.ToArray())) return false;
            }
        }
        return true;
    }

    private static void ValidateIndependentProcesses(string directory, Action<bool, string> check)
    {
        string root = Path.Combine(directory, "independent-processes"), start = Path.Combine(directory, "processes.start");
        string application = typeof(SongRecognitionWorkerBundle3170).Assembly.Location;
        string powershell = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "WindowsPowerShell", "v1.0", "powershell.exe");
        var processes = new List<Process>();
        var output = new List<Task<string>>();
        var errors = new List<Task<string>>();
        try
        {
            for (int index = 0; index < 2; index++)
            {
                string ready = Path.Combine(directory, "process-" + index + ".ready");
                string result = Path.Combine(directory, "process-" + index + ".result");
                string script = "$ErrorActionPreference='Stop'; try { "
                    + "$a=[Reflection.Assembly]::LoadFrom(" + PsQuote(application) + "); "
                    + "$t=$a.GetType('Tower_Unite_Instrument_Autoplayer.Core.SongRecognitionWorkerBundle3170',$true); "
                    + "$m=$t.GetMethod('Ensure',[Reflection.BindingFlags]'NonPublic,Static'); "
                    + "[IO.File]::WriteAllText(" + PsQuote(ready) + ",'ready'); $clock=[Diagnostics.Stopwatch]::StartNew(); "
                    + "while(-not [IO.File]::Exists(" + PsQuote(start) + ")) { if($clock.ElapsedMilliseconds -ge 15000){throw 'Owned start deadline'}; Start-Sleep -Milliseconds 20 }; "
                    + "$p=$m.Invoke($null,[object[]]@(" + PsQuote(root) + ")); "
                    + "[IO.File]::WriteAllText(" + PsQuote(result) + ",[string]$p); exit 0 "
                    + "} catch { [Console]::Error.WriteLine($_.Exception.ToString()); exit 1 }";
                var process = Process.Start(new ProcessStartInfo(powershell,
                    "-NoLogo -NoProfile -NonInteractive -EncodedCommand " + Convert.ToBase64String(Encoding.Unicode.GetBytes(script)))
                { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true });
                if (process == null) throw new IOException("Owned process did not start.");
                processes.Add(process);
                output.Add(process.StandardOutput.ReadToEndAsync()); errors.Add(process.StandardError.ReadToEndAsync());
            }
            var watch = Stopwatch.StartNew();
            while (Directory.GetFiles(directory, "process-*.ready").Length != processes.Count)
            {
                if (watch.ElapsedMilliseconds >= 15000 || processes.Any(process => process.HasExited))
                    throw new TimeoutException("Independent worker processes did not become ready.");
                Thread.Sleep(20);
            }
            File.WriteAllText(start, "start");
            foreach (Process process in processes)
                if (!process.WaitForExit(30000)) throw new TimeoutException("Independent worker process did not finish.");
            for (int index = 0; index < processes.Count; index++)
                if (processes[index].ExitCode != 0)
                    throw new IOException("Independent worker publication failed: " + errors[index].GetAwaiter().GetResult());
            string first = File.ReadAllText(Path.Combine(directory, "process-0.result"));
            check(first == File.ReadAllText(Path.Combine(directory, "process-1.result")) && ExactEmbeddedBundle(first)
                && Directory.GetFiles(first, "*.tmp", SearchOption.AllDirectories).Length == 0
                && Directory.GetFiles(first, "*.bak", SearchOption.AllDirectories).Length == 0,
                "two independent native Windows processes share one exact embedded bundle through the same publication lease");
        }
        finally
        {
            foreach (Process process in processes)
            {
                try { if (!process.HasExited) { process.Kill(); process.WaitForExit(5000); } }
                finally { process.Dispose(); }
            }
        }
    }

    private static string PsQuote(string value) { return "'" + value.Replace("'", "''") + "'"; }
}
