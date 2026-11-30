using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

// Synthetic synchronization and real queue semantics. No model, download,
// keyboard input, user recording or game process is used by these checks.
internal static class RecognitionPreparation3175RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-preparation3175-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            LeaseWaitAndCancel(Path.Combine(root, "lease"), check).GetAwaiter().GetResult();
            NonBusyFailures(Path.Combine(root, "errors"), check).GetAwaiter().GetResult();
            QueueWaitsOnce(Path.Combine(root, "queue"), check).GetAwaiter().GetResult();
            if (Environment.OSVersion.Platform == PlatformID.Win32NT)
            {
                ExternalExclusiveHandle(Path.Combine(root, "external"), check).GetAwaiter().GetResult();
                ActualEngineWaitsBeforePreparation(Path.Combine(root, "engine"), check).GetAwaiter().GetResult();
            }
        }
        finally { try { Directory.Delete(root, true); } catch (IOException) { } }
    }

    private static async Task LeaseWaitAndCancel(string cache, Action<bool, string> check)
    {
        ApplicationCacheStorage311.EnsureDirectory(cache);
        string checkpoint = Path.Combine(cache, "owned-checkpoint.pchk"); File.WriteAllText(checkpoint, "saved expensive inference");
        IDisposable cleanup; string reason;
        if (!ApplicationCacheStorage311.TryAcquireCleanupLease(cache, out cleanup, out reason)) throw new InvalidOperationException("Synthetic cleanup was not acquired.");
        using (var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(4)))
        using (var cancelled = new CancellationTokenSource())
        {
            Task<IDisposable> pending = null;
            try
            {
                pending = ApplicationCacheStorage311.AcquireLeaseAsync(cache, timeout.Token);
                Task<IDisposable> other = ApplicationCacheStorage311.AcquireLeaseAsync(cache, cancelled.Token);
                check(!pending.IsCompleted && !other.IsCompleted,
                    "3175 a recognition preparation lease waits asynchronously for an existing cleanup instead of failing the job");
                cancelled.Cancel(); bool sawCancellation = false;
                try { using (await other.ConfigureAwait(false)) { } } catch (OperationCanceledException) { sawCancellation = true; }
                check(sawCancellation && other.IsCanceled && !pending.IsCompleted && File.ReadAllText(checkpoint) == "saved expensive inference",
                    "3175 cancelling one waiting preparation neither consumes saved inference nor releases another operation's cleanup lease");
                cleanup.Dispose(); cleanup = null;
                using (await pending.ConfigureAwait(false))
                using (await ApplicationCacheStorage311.AcquireLeaseAsync(cache, timeout.Token).ConfigureAwait(false))
                {
                    IDisposable rejected;
                    bool acquired = ApplicationCacheStorage311.TryAcquireCleanupLease(cache, out rejected, out reason);
                    if (rejected != null) rejected.Dispose();
                    check(!acquired && File.ReadAllText(checkpoint) == "saved expensive inference",
                        "3175 waiting jobs acquire normal shared active leases after cleanup and block subsequent cleanup while in use");
                }
                IDisposable after;
                bool free = ApplicationCacheStorage311.TryAcquireCleanupLease(cache, out after, out reason);
                if (after != null) after.Dispose();
                check(free, "3175 completion and cancellation leave no leaked active or cleanup lease");
            }
            finally
            {
                cancelled.Cancel(); timeout.Cancel();
                if (cleanup != null) cleanup.Dispose();
                if (pending != null && pending.Status == TaskStatus.RanToCompletion) pending.Result.Dispose();
            }
        }
        string untouched = Path.Combine(cache, "cancelled-before-start");
        using (var token = new CancellationTokenSource())
        {
            token.Cancel(); bool cancelled = false;
            try { using (await ApplicationCacheStorage311.AcquireLeaseAsync(untouched, token.Token).ConfigureAwait(false)) { } }
            catch (OperationCanceledException) { cancelled = true; }
            check(cancelled && !Directory.Exists(untouched), "3175 an already cancelled preparation creates no cache directory or lock file");
        }
    }

    private static async Task NonBusyFailures(string root, Action<bool, string> check)
    {
        Directory.CreateDirectory(root); string file = Path.Combine(root, "not-a-directory"); File.WriteAllText(file, "owned sentinel");
        using (var token = new CancellationTokenSource(TimeSpan.FromSeconds(3)))
        {
            bool failed = false;
            try { using (await ApplicationCacheStorage311.AcquireLeaseAsync(file, token.Token).ConfigureAwait(false)) { } }
            catch (IOException) { failed = true; }
            check(failed && !token.IsCancellationRequested && File.ReadAllText(file) == "owned sentinel",
                "3175 a genuine path failure remains an immediate I/O error rather than being retried as cleanup contention");
        }
        string cache = Path.Combine(root, "read-only-lock"); Directory.CreateDirectory(cache);
        string locked = Path.Combine(cache, ApplicationCacheStorage311.LeaseFileName); File.WriteAllText(locked, "owned lock");
        File.SetAttributes(locked, FileAttributes.ReadOnly);
        try
        {
            using (var token = new CancellationTokenSource(TimeSpan.FromSeconds(3)))
            {
                bool failed = false;
                try { using (await ApplicationCacheStorage311.AcquireLeaseAsync(cache, token.Token).ConfigureAwait(false)) { } }
                catch (UnauthorizedAccessException) { failed = true; }
                check(failed && !token.IsCancellationRequested, "3175 a read-only lock fails promptly and cannot masquerade as temporary cleanup contention");
            }
        }
        finally { File.SetAttributes(locked, FileAttributes.Normal); }
        string outside = Path.Combine(root, "outside"), link = Path.Combine(root, "linked-cache"); Directory.CreateDirectory(outside);
        using (OwnedFileSystemLink3170.Create(root, outside, link, true))
        using (var token = new CancellationTokenSource(TimeSpan.FromSeconds(3)))
        {
            bool failed = false;
            try { using (await ApplicationCacheStorage311.AcquireLeaseAsync(link, token.Token).ConfigureAwait(false)) { } }
            catch (IOException) { failed = true; }
            check(failed && !token.IsCancellationRequested && !File.Exists(Path.Combine(outside, ApplicationCacheStorage311.LeaseFileName)),
                "3175 a reparse path is rejected without creating a lock outside the selected cache");
        }
    }

    private static async Task QueueWaitsOnce(string root, Action<bool, string> check)
    {
        string cache = Path.Combine(root, "cache"), queueRoot = Path.Combine(root, "jobs"); Directory.CreateDirectory(cache);
        IDisposable cleanup; string reason;
        if (!ApplicationCacheStorage311.TryAcquireCleanupLease(cache, out cleanup, out reason)) throw new InvalidOperationException("Synthetic cleanup was not acquired.");
        int calls = 0; var entered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        using (var queue = new SongRecognitionQueue3170(queueRoot, async (job, progress, token) =>
        {
            Interlocked.Increment(ref calls); entered.TrySetResult(true);
            using (await ApplicationCacheStorage311.AcquireLeaseAsync(cache, token).ConfigureAwait(false))
            {
                token.ThrowIfCancellationRequested();
                string midi = Path.Combine(queueRoot, "results", job.Id, "transcription.mid"); Directory.CreateDirectory(Path.GetDirectoryName(midi));
                File.WriteAllBytes(midi, new byte[] { 0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0,
                    0x4d, 0x54, 0x72, 0x6b, 0, 0, 0, 13, 0, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 0, 0, 0xff, 0x2f, 0 });
                return new SongRecognitionResult3170 { MidiPath = midi, NoteCount = 1, DurationSeconds = 0.5 };
            }
        }))
        {
            try
            {
                string id = await queue.EnqueueAsync("https://www.youtube.com/watch?v=abcdefghijk").ConfigureAwait(false);
                await Within(entered.Task).ConfigureAwait(false);
                await Task.Delay(80).ConfigureAwait(false);
                var preparing = queue.GetSnapshot().Single(job => job.Id == id);
                check(preparing.State == SongRecognitionState3170.Preparing && preparing.Attempt == 1 && calls == 1,
                    "3175 a queued job started during cleanup remains Preparing with one attempt and no false Failed state");
                cleanup.Dispose(); cleanup = null;
                var watch = Stopwatch.StartNew();
                while (queue.GetSnapshot().Single(job => job.Id == id).State == SongRecognitionState3170.Preparing)
                { if (watch.ElapsedMilliseconds > 3000) throw new TimeoutException("Synthetic queue did not resume."); await Task.Delay(10).ConfigureAwait(false); }
                var completed = queue.GetSnapshot().Single(job => job.Id == id);
                check(completed.State == SongRecognitionState3170.Ready && completed.Attempt == 1 && calls == 1
                    && File.Exists(completed.SourceMidiPath), "3175 releasing cleanup continues the same queued attempt through a durable result without restarting recognition");
            }
            finally { if (cleanup != null) cleanup.Dispose(); await Within(queue.StopAsync()).ConfigureAwait(false); }
        }
    }

    private static async Task ExternalExclusiveHandle(string cache, Action<bool, string> check)
    {
        Directory.CreateDirectory(cache);
        using (var token = new CancellationTokenSource(TimeSpan.FromSeconds(4)))
        {
            Task<IDisposable> pending;
            using (var handle = new FileStream(Path.Combine(cache, ApplicationCacheStorage311.LeaseFileName), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                pending = ApplicationCacheStorage311.AcquireLeaseAsync(cache, token.Token);
                check(!pending.IsCompleted, "3175 a real Windows exclusive cache handle outside the managed lease registry is treated as busy");
            }
            using (await pending.ConfigureAwait(false))
                check(true, "3175 releasing the real Windows exclusive handle wakes the same preparation lease");
        }
    }

    private static async Task ActualEngineWaitsBeforePreparation(string root, Action<bool, string> check)
    {
        string[] variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE" };
        var previous = variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var field = typeof(WorkspaceStorage).GetField("current", BindingFlags.NonPublic | BindingFlags.Static); object before = field.GetValue(null);
        IDisposable cleanup = null;
        try
        {
            foreach (string variable in variables) Environment.SetEnvironmentVariable(variable, null);
            var paths = WorkspaceStorage.Resolve(Path.Combine(root, "App"), Path.Combine(root, "Local")); field.SetValue(null, paths);
            string cache = Path.Combine(paths.CacheProfile, "song-recognition"); Directory.CreateDirectory(cache);
            string reason;
            if (!ApplicationCacheStorage311.TryAcquireCleanupLease(cache, out cleanup, out reason)) throw new InvalidOperationException("Synthetic engine cleanup was not acquired.");
            var entered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            var engine = new SongRecognitionEngine3170(paths.Recognition);
            using (var queue = new SongRecognitionQueue3170(paths.Recognition, (job, progress, token) =>
            { entered.TrySetResult(true); return engine.RunAsync(job, progress, token); }))
            {
                try
                {
                    string id = await queue.EnqueueAsync("https://www.youtube.com/watch?v=abcdefghijk").ConfigureAwait(false);
                    await Within(entered.Task).ConfigureAwait(false);
                    string checkpoint = Path.Combine(cache, id, "inference-checkpoints", "chunk-000000.pchk");
                    Directory.CreateDirectory(Path.GetDirectoryName(checkpoint)); File.WriteAllText(checkpoint, "owned resumable inference");
                    await Task.Delay(120).ConfigureAwait(false);
                    var preparing = queue.GetSnapshot().Single(job => job.Id == id);
                    check(preparing.State == SongRecognitionState3170.Preparing && preparing.Attempt == 1
                        && !Directory.Exists(Path.Combine(paths.Recognition, "workers")) && !Directory.Exists(Path.Combine(paths.Recognition, "runtime")),
                        "3175 the actual engine waits before worker materialization, runtime preparation or network work while cleanup owns the cache");
                    await Within(queue.StopAsync()).ConfigureAwait(false);
                    var stopped = queue.GetSnapshot().Single(job => job.Id == id);
                    check(stopped.State == SongRecognitionState3170.Interrupted && stopped.Attempt == 1
                        && File.ReadAllText(checkpoint) == "owned resumable inference"
                        && !Directory.Exists(Path.Combine(paths.Recognition, "workers")),
                        "3175 stopping the actual engine during preparation wait promptly preserves its interrupted checkpoint without a failed attempt or restart");
                }
                finally { await Within(queue.StopAsync()).ConfigureAwait(false); }
            }
        }
        finally
        {
            if (cleanup != null) cleanup.Dispose(); field.SetValue(null, before);
            foreach (var pair in previous) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
        }
    }

    private static async Task Within(Task task)
    {
        if (await Task.WhenAny(task, Task.Delay(4000)).ConfigureAwait(false) != task) throw new TimeoutException("Synthetic synchronization exceeded four seconds.");
        await task.ConfigureAwait(false);
    }
}
