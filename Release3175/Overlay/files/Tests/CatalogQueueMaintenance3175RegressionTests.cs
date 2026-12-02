using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal static class CatalogQueueMaintenance3175RegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-queue-maintenance3175-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            CheckViewportAnchors(check);
            int writes = 0;
            var queue = new CatalogDownloadQueue(Path.Combine(root, "queue"), () => writes++);
            queue.Enqueue(Enumerable.Range(1, 200).Select(Song), "", "All", CancellationToken.None);
            string path = Path.Combine(root, "queue", "catalog-download-queue.json");
            byte[] original = File.ReadAllBytes(path);
            string first = queue.Snapshot[0].Id;
            int before = writes;
            var elapsed = Stopwatch.StartNew();
            for (int repeat = 0; repeat < 40; repeat++)
            {
                queue.Cancel(new string[0], CancellationToken.None);
                queue.Retry(new[] { first }, CancellationToken.None);
                queue.RemoveFinished(CancellationToken.None);
                queue.Enqueue(new[] { Song(1) }, "", "All", CancellationToken.None);
            }
            elapsed.Stop();
            Console.WriteLine("MEASURE queue3175 unchanged_commands=160 jobs=200 writes=" + (writes - before)
                + " elapsed_ms=" + elapsed.Elapsed.TotalMilliseconds.ToString("0.000", System.Globalization.CultureInfo.InvariantCulture));
            check(writes == before && original.SequenceEqual(File.ReadAllBytes(path))
                && queue.Snapshot.Length == 200 && queue.Snapshot.All(job => job.State == CatalogDownloadState.Waiting),
                "queue3175 unchanged cancel, retry, clear and duplicate enqueue perform no disk writes and preserve all jobs");

            before = writes;
            queue.Cancel(new[] { first }, CancellationToken.None);
            check(writes == before + 1 && new CatalogDownloadQueue(Path.GetDirectoryName(path)).Snapshot[0].State == CatalogDownloadState.Canceled,
                "queue3175 an effective cancellation is committed once and survives reopening");
            before = writes;
            queue.Cancel(new[] { first, "missing-id" }, CancellationToken.None);
            queue.Retry(new[] { "missing-id" }, CancellationToken.None);
            queue.Enqueue(new OnlineSequencerCatalogItem[0], "", "All", CancellationToken.None);
            check(writes == before, "queue3175 already canceled, missing and empty selections do not rewrite history");

            queue.Retry(new[] { first }, CancellationToken.None);
            var active = queue.TryStartNext(CancellationToken.None);
            queue.Complete(active.Id, "retained-midi", CancellationToken.None);
            before = writes;
            queue.RemoveFinished(CancellationToken.None);
            check(writes == before + 1 && queue.Snapshot.Length == 199
                && new CatalogDownloadQueue(Path.GetDirectoryName(path)).Snapshot.All(job => job.Id != first),
                "queue3175 clearing a finished task still persists the effective removal");

            using (var cancellation = new CancellationTokenSource())
            {
                cancellation.Cancel();
                int canceled = 0;
                Action[] commands = {
                    () => queue.Cancel(new string[0], cancellation.Token),
                    () => queue.Retry(new string[0], cancellation.Token),
                    () => queue.RemoveFinished(cancellation.Token),
                    () => queue.Enqueue(new OnlineSequencerCatalogItem[0], "", "All", cancellation.Token)
                };
                before = writes;
                foreach (var command in commands)
                    try { command(); } catch (OperationCanceledException) { canceled++; }
                check(canceled == commands.Length && writes == before,
                    "queue3175 canceled tokens remain observable even for unchanged commands");
            }

            string empty = Path.Combine(root, "empty");
            var emptyQueue = new CatalogDownloadQueue(empty);
            emptyQueue.Cancel(null, CancellationToken.None); emptyQueue.Retry(null, CancellationToken.None);
            emptyQueue.RemoveFinished(CancellationToken.None);
            emptyQueue.Enqueue(new OnlineSequencerCatalogItem[0], "", "All", CancellationToken.None);
            check(!Directory.Exists(empty), "queue3175 idle commands on an empty queue create no files or directories");
        }
        finally { Directory.Delete(root, true); }
    }

    private static OnlineSequencerCatalogItem Song(int id)
    { return new OnlineSequencerCatalogItem { Id = id, Title = "Queue maintenance fixture " + id }; }

    private static void CheckViewportAnchors(Action<bool, string> check)
    {
        string[] oldOrder = Enumerable.Range(0, 40).Select(value => value.ToString()).ToArray();
        var retained = new HashSet<string>(oldOrder.Where(id => id != "0" && id != "1"), StringComparer.Ordinal);
        check(CatalogQueueViewport39.FindSurvivingAnchor(oldOrder, 8, retained) == "8",
            "queue3175 removing earlier rows retains the same top visible job");
        retained.Remove("8");
        check(CatalogQueueViewport39.FindSurvivingAnchor(oldOrder, 8, retained) == "9",
            "queue3175 removing the visible anchor and earlier rows chooses its nearest surviving successor, not its shifted index");
        retained = new HashSet<string>(new[] { "2", "5", "7" }, StringComparer.Ordinal);
        check(CatalogQueueViewport39.FindSurvivingAnchor(oldOrder, 8, retained) == "7",
            "queue3175 removing the visible tail falls back to the closest surviving predecessor");
        check(CatalogQueueViewport39.FindSurvivingAnchor(oldOrder, 8, new HashSet<string>()) == null,
            "queue3175 removing every row has no stale scroll anchor");
        check(CatalogQueueViewport39.FindSurvivingAnchor(new string[0], 0, retained) == null
            && CatalogQueueViewport39.FindSurvivingAnchor(oldOrder, -1, retained) == null,
            "queue3175 an empty or not-yet-visible list needs no scroll restoration");
    }
}
