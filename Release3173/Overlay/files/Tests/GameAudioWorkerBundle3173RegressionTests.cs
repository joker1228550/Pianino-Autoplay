using System;
using System.IO;
using System.Linq;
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

            SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected);
            bool called = false;
            SongRecognitionWorkerBundle3170.PublishVerifiedFile3173(path, expected, (destination, bytes) => { called = true; });
            check(!called && File.ReadAllBytes(path).SequenceEqual(expected),
                "a verified immutable worker file is reused without rewriting another running recognizer's code");

            string workers = Path.Combine(directory, "workers");
            using (var start = new ManualResetEventSlim(false))
            {
                var readers = Enumerable.Range(0, 8).Select(index => Task.Factory.StartNew(() =>
                { start.Wait(); return SongRecognitionWorkerBundle3170.Ensure(workers); },
                    CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default)).ToArray();
                start.Set(); Task.WaitAll(readers);
                string materialized = readers[0].Result;
                check(readers.All(reader => reader.Result == materialized) && File.Exists(Path.Combine(materialized, "worker.py"))
                    && File.Exists(Path.Combine(materialized, "dettato_worker.py"))
                    && Directory.GetFiles(materialized, "*.tmp", SearchOption.AllDirectories).Length == 0,
                    "parallel first-start YouTube and acoustic workers converge on one complete embedded bundle without temporary files");
                check(SongRecognitionWorkerBundle3170.Ensure(workers) == materialized,
                    "the shared content-addressed recognition bundle remains reusable after concurrent preparation");
            }
        }
        finally { Directory.Delete(directory, true); }
    }
}
