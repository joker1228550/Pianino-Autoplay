using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal static class Storage311GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.NonPublic | BindingFlags.Instance;

    internal static void Run(Action<bool, string> check, string output)
    {
        // Fixture data needs a short owned path; the evidence directory may
        // already be deeply nested. Screenshots still use the supplied output.
        string root = Path.Combine(Path.GetTempPath(), "pianino-storage-ui-" + Guid.NewGuid().ToString("N"));
        var paths = new WorkspaceStoragePaths { Application = Path.Combine(root, "App"), Settings = Path.Combine(root, "Profile"),
            Playlist = Path.Combine(root, "Profile", "playlist"), Browser = Path.Combine(root, "Profile", "browser"),
            LegacyBrowser = Path.Combine(root, "LegacyBrowser"), Logs = Path.Combine(root, "Profile", "logs") };
        string page = Path.Combine(paths.CatalogCache, new string('a', 64) + ".page.json");
        string original = Path.Combine(paths.Originals, "keep.mid");
        bool busy = true; int browserCalls = 0;
        string[] changed = new string[0];
        long browserBytes = 3L * 1024 * 1024 * 1024;
        Func<CancellationToken, Task<StorageUsageItem>> measure = token => Task.FromResult(new StorageUsageItem {
            Id = StorageForm.BrowserCacheId, Name = "Кэш браузера", Path = Path.Combine(paths.CacheProfile, "browser-cache"),
            Bytes = browserBytes, Files = browserBytes == 0 ? 0 : 42, CanClear = true, Estimated = false, LimitBytes = 256L * 1024 * 1024,
            Description = "Автоочистка при 256 МБ. Вход на сайты сохраняется." });
        Func<CancellationToken, Task<StorageCleanupResult>> clear = token => {
            browserCalls++;
            if (busy) return Task.FromResult(new StorageCleanupResult { InUse = 1, Skipped = 1, Errors = new[] { "Идёт загрузка страницы." } });
            long deleted = browserBytes; browserBytes = 0;
            return Task.FromResult(new StorageCleanupResult { Files = deleted == 0 ? 0 : 42, Bytes = deleted });
        };
        try
        {
            Write(page, "page-cache"); Write(original, "original must remain");
            using (var form = new StorageForm(paths, measure, clear, ids => { changed = ids; return Task.CompletedTask; }))
            {
                form.Show(); Field<Button>(form, "detailsToggle3174").PerformClick(); Wait(() => Field<CancellationTokenSource>(form, "cancellation") == null && Field<ListView>(form, "usage").Items.Count > 0);
                var cache = Field<ListView>(form, "usage"); var saved = Field<ListView>(form, "protectedUsage");
                check(cache.Items.Cast<ListViewItem>().All(row => ((StorageUsageItem)row.Tag).CanClear)
                    && !saved.CheckBoxes && saved.Items.Cast<ListViewItem>().All(row => !((StorageUsageItem)row.Tag).CanClear),
                    "storage UI keeps clearable cache separate from protected user data");
                var browser = cache.Items.Cast<ListViewItem>().Single(row => ((StorageUsageItem)row.Tag).Id == StorageForm.BrowserCacheId);
                check(browser.SubItems[1].Text.Contains("3") && browser.SubItems[2].Text.Contains("256"),
                    "browser row exposes its measured size and automatic-cleanup threshold");
                string summary = Field<Label>(form, "totals").Text;
                string[] summaryParts = summary.Split(new[] { " · подготовка в памяти:" }, StringSplitOptions.None);
                check(summaryParts.Length == 2 && summaryParts[0].Contains(WorkspaceStorage.SizeText(browserBytes + new FileInfo(page).Length))
                    && summaryParts[1].Trim() == "≈ " + WorkspaceStorage.SizeText(MidiImporter.PreparationCacheEstimatedBytes),
                    "the browser's three gigabytes are counted as disk cache, never as prepared MIDI memory");
                foreach (ListViewItem row in cache.Items) row.Checked = row == browser;
                Field<Button>(form, "clearButton").PerformClick(); Wait(() => Field<CancellationTokenSource>(form, "cancellation") == null);
                check(browserCalls == 1 && Field<TextBox>(form, "resultDetails").Text.Contains("заняты: 1")
                    && Field<TextBox>(form, "resultDetails").Text.Contains("частично") && File.Exists(page) && changed.Length == 0,
                    "selected browser cleanup reports an occupied cache without deleting other categories or claiming success");
                Save(form, output, "storage-browser-in-use");
                busy = false; Field<Button>(form, "clearAllButton").PerformClick();
                Wait(() => Field<CancellationTokenSource>(form, "cancellation") == null);
                check(browserCalls == 2 && !File.Exists(page) && File.ReadAllText(original) == "original must remain"
                    && changed.Contains("pages") && changed.Contains(StorageForm.BrowserCacheId),
                    "clear-all combines file and async browser cleanup while preserving the original MIDI");
                check(Field<TextBox>(form, "resultDetails").Text.Contains("Очистка завершена")
                    && Field<ListView>(form, "usage").Items.Cast<ListViewItem>().Single(row => ((StorageUsageItem)row.Tag).Id == StorageForm.BrowserCacheId).SubItems[1].Text == "0 Б",
                    "storage UI recounts actual remaining cache and retains the cleanup result");
                form.ClientSize = new Size(800, 620); form.PerformLayout(); Application.DoEvents();
                var action = Field<Button>(form, "clearAllButton"); Rectangle visible = form.RectangleToClient(action.RectangleToScreen(action.ClientRectangle));
                check(visible.Left >= 0 && visible.Right <= form.ClientSize.Width && visible.Bottom <= form.ClientSize.Height,
                    "cleanup actions remain inside the minimum-width storage window");
                Save(form, output, "storage-cleaned-minimum"); form.Close();
            }

            browserBytes = 1024;
            int measurementCalls = 0;
            var recountStarted = new TaskCompletionSource<bool>();
            Func<CancellationToken, Task<StorageUsageItem>> cancelableRecount = async token => {
                if (++measurementCalls > 1)
                {
                    var gate = new TaskCompletionSource<bool>();
                    using (token.Register(() => gate.TrySetCanceled()))
                    { recountStarted.TrySetResult(true); await gate.Task; }
                }
                return await measure(token);
            };
            using (var form = new StorageForm(paths, cancelableRecount, clear))
            {
                form.Show(); Field<Button>(form, "detailsToggle3174").PerformClick(); Wait(() => Field<CancellationTokenSource>(form, "cancellation") == null && Field<ListView>(form, "usage").Items.Count > 0);
                foreach (ListViewItem row in Field<ListView>(form, "usage").Items)
                    row.Checked = ((StorageUsageItem)row.Tag).Id == StorageForm.BrowserCacheId;
                Field<Button>(form, "clearButton").PerformClick(); Wait(() => recountStarted.Task.IsCompleted);
                Field<Button>(form, "stopButton").PerformClick(); Wait(() => Field<CancellationTokenSource>(form, "cancellation") == null);
                check(browserBytes == 0 && Field<TextBox>(form, "resultDetails").Text.Contains("Удалено файлов: 42")
                    && Field<TextBox>(form, "resultDetails").Text.Contains("Очистка остановлена")
                    && Field<Label>(form, "totals").Text.Contains("Для актуальных размеров"),
                    "cancelling the final recount preserves deleted-file totals and marks the previous size measurement as stale");
                form.Close();
            }

            var operationStarted = new TaskCompletionSource<bool>();
            Func<CancellationToken, Task<StorageCleanupResult>> cancelable = async token => {
                var gate = new TaskCompletionSource<bool>();
                using (token.Register(() => gate.TrySetCanceled()))
                { operationStarted.TrySetResult(true); await gate.Task; }
                return new StorageCleanupResult();
            };
            using (var form = new StorageForm(paths, measure, cancelable))
            {
                form.Show(); Field<Button>(form, "detailsToggle3174").PerformClick(); Wait(() => Field<CancellationTokenSource>(form, "cancellation") == null && Field<ListView>(form, "usage").Items.Count > 0);
                foreach (ListViewItem row in Field<ListView>(form, "usage").Items)
                    row.Checked = ((StorageUsageItem)row.Tag).Id == StorageForm.BrowserCacheId;
                Field<Button>(form, "clearButton").PerformClick(); Wait(() => operationStarted.Task.IsCompleted);
                form.Close(); Wait(() => form.IsDisposed);
                check(operationStarted.Task.IsCompleted && form.IsDisposed,
                    "closing storage cancels and awaits an active asynchronous browser cleanup");
            }
        }
        finally { try { Directory.Delete(root, true); } catch { } }
    }

    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Write(string path, string text) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path, text); }
    private static void Wait(Func<bool> completed)
    {
        var timer = Stopwatch.StartNew();
        while (!completed()) { if (timer.ElapsedMilliseconds > 20000) throw new TimeoutException("Storage UI operation did not finish."); Application.DoEvents(); Thread.Sleep(5); }
        Application.DoEvents();
    }
    private static void Save(Form form, string output, string name)
    {
        form.Refresh(); Application.DoEvents();
        using (var image = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(image)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            image.Save(Path.Combine(output, name + ".png"), ImageFormat.Png);
        }
    }
}
