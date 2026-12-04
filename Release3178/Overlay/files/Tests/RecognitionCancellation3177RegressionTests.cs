using System;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class RecognitionCancellation3177RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-cancel-claim3177-" + Guid.NewGuid().ToString("N"));
        SongRecognitionQueue3170 queue = null;
        var cancellation = new CancellationTokenSource();
        SemaphoreSlim writer = null;
        bool held = false;
        try
        {
            Directory.CreateDirectory(root);
            string input = Path.Combine(root, "isolated.wav"); File.WriteAllBytes(input, new byte[] { 1 });
            queue = new SongRecognitionQueue3170(Path.Combine(root, "queue"), (job, progress, token) =>
                Task.FromException<SongRecognitionResult3170>(new InvalidOperationException("Paused fixture must not start a real worker")));
            queue.SetPaused(true);
            queue.InitializeAsync().GetAwaiter().GetResult();
            string id = queue.EnqueueAsync(input).GetAwaiter().GetResult();
            writer = Field<SemaphoreSlim>(queue, "writer"); writer.Wait(); held = true;
            Task request = queue.CancelAsync(id);
            check(!request.IsCompleted && !cancellation.IsCancellationRequested,
                "cancellation passed its initial idle-worker check and is waiting at the real queue writer");

            // Precisely model the pump's claim in the interval before the writer
            // resumes. This controls the interleaving rather than relying on sleep.
            Field<SongRecognitionJob3170[]>(queue, "committed")[0].State = SongRecognitionState3170.Preparing;
            Set(queue, "activeId", id); Set(queue, "activeCancellation", cancellation);
            Task worker = Task.Delay(Timeout.Infinite, cancellation.Token);
            writer.Release(); held = false;
            check(request.Wait(3000), "cancellation completes after the serialized state update");
            check(cancellation.IsCancellationRequested && worker.IsCanceled,
                "a worker claimed after the initial check receives cancellation without finishing the analysis first");
            check(queue.GetSnapshot()[0].StageText == "Отменяется…",
                "the active cancellation remains visible until worker completion is committed");
        }
        finally
        {
            if (held) writer.Release();
            cancellation.Cancel();
            if (queue != null)
            {
                Set(queue, "activeId", null); Set(queue, "activeCancellation", null);
                queue.StopAsync().GetAwaiter().GetResult(); queue.Dispose();
            }
            cancellation.Dispose();
            if (Directory.Exists(root)) Directory.Delete(root, true);
        }
    }

    private static T Field<T>(object value, string name)
    { return (T)value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(value); }
    private static void Set(object value, string name, object field)
    { value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, field); }
}
