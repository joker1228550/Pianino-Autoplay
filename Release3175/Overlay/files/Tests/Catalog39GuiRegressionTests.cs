using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

internal static class Catalog39GuiRegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        string directory = Path.Combine(Path.GetTempPath(), "pianino-catalog39-ui-" + Guid.NewGuid().ToString("N"));
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE"), oldOffline = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA");
        bool oldCache = GraphicalUserInterface.CatalogPersistenceDefault;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        SongDocument oldDocument = Autoplayer.CaptureDocument(); IKeyboardSink oldSink = Autoplayer.KeyboardSink; var sink = new NoInput();
        GraphicalUserInterface form = null; OnlineSequencerWebClient originalClient = null, fakeClient = null;
        try
        {
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", directory); Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            GraphicalUserInterface.CatalogPersistenceDefault = false; settings.DraftNotation = ""; Autoplayer.KeyboardSink = sink;
            form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose(); Set(form, "onlineAutomaticEnabled", false); form.onlinePrefetchEnabled = false;
            form.Show(); Pump(Field<Task>(form, "onlineRestoreTask")); Pump((Task)Call(form, "EnsureOnlineQueueAsync"));
            Field<System.Windows.Forms.Timer>(form, "onlineQueueTimer").Stop();
            var tabs = Field<TabControl>(form, "tabControl1"); var page = Field<TabPage>(form, "MidiFilesTabPage"); tabs.SelectedTab = page; Application.DoEvents();
            var list = Field<ListView>(form, "onlineSongs");
            check(Field<Panel>(form, "onlineSiteHost").Parent == Field<Panel>(form, "onlineViewHost")
                && new[] { "onlineNativeView", "onlineSiteView", "onlineLocalView" }.All(name => Field<Button>(form, name).Visible),
                "catalog39 native, embedded-site and local views share one in-page host");
            var query = new OnlineSequencerCatalogQuery { Search = "retained query", Sort = 2, Period = 4, Filter = 3 };
            var result = new OnlineSequencerCatalogPage { Page = 1, HasMore = true };
            result.Items.Add(new OnlineSequencerCatalogItem { Id = 42, Title = "A very long selected title with additional words", Author = "Fixture author", Duration = "0:01", HasDuration = true, Notes = 1, HasNotes = true });
            result.Items.Add(new OnlineSequencerCatalogItem { Id = 43, Title = "Second fixture", Author = "Writer" });
            Call(form, "ApplyOnlineCatalogPage", result, query);
            foreach (ListViewItem row in list.Items) row.Selected = true; Call(form, "SetOnlineBusy", false); Application.DoEvents();
            check(list.MultiSelect && Field<Button>(form, "onlineQueueAddButton").Enabled && Field<Button>(form, "onlineAddToPlaylist").Enabled
                && !Field<Button>(form, "onlineLoad").Enabled && !Field<Button>(form, "onlinePreviewButton").Enabled,
                "catalog39 multi-selection enables batch queue actions and prevents ambiguous single-song playback");
            foreach (Size size in new[] { new Size(1008, 601), new Size(1180, 720) })
            {
                form.ClientSize = size; Application.DoEvents(); Call(form, "ArrangeOnlineDetailCard"); Application.DoEvents();
                check(ControlsFit(form, page, size.Height < 700 || page.VerticalScroll.Visible), "catalog39 essential actions and transport remain reachable without horizontal clipping at " + size.Width + "x" + size.Height);
                check(Field<Button>(form, "onlineLoad").Height == Field<Button>(form, "onlineAddToPlaylist").Height,
                    "catalog39 primary and secondary song actions share one height at " + size.Width);
                var previewButton = Field<Button>(form, "onlinePreviewButton");
                var player = (PreviewPlayerBar315)form.Controls.Find("OnlinePreviewPlayerBar", true).Single();
                var cardButton = Field<Button>(form, "onlineCardPreviewButton");
                check(previewButton.Visible && cardButton.Visible && !ReferenceEquals(previewButton, cardButton)
                    && player.Contains(previewButton) && !player.Contains(cardButton),
                    "catalog39 selected-song audition and current-session transport keep separate visible actions at " + size.Width);
                bool playerFits = player.Height >= player.GetPreferredSize(new Size(player.Width, 0)).Height
                    && PlayerContentsFit(player) && list.ClientSize.Height >= Math.Max(list.Font.Height, list.SmallImageList.ImageSize.Height) * 3 + list.Font.Height;
                check(playerFits, "catalog39 player fits title, timeline and wrapping actions while keeping usable result rows at " + size.Width
                    + (playerFits ? "" : "; player=" + player.ClientRectangle
                        + "; preferred=" + player.GetPreferredSize(new Size(player.Width, 0))
                        + "; list=" + list.ClientSize + "; row=" + list.SmallImageList.ImageSize + "; font=" + list.Font.Height
                        + "; children=" + string.Join(" | ", Descendants(player).Where(control => control.Visible)
                            .Select(control => control.Name + ":" + control.GetType().Name + "="
                                + player.RectangleToClient(control.RectangleToScreen(control.ClientRectangle))))));
            }
            var cover = Field<PictureBox>(form, "onlineSelectedCover");
            check(cover.Width == cover.Height && cover.SizeMode == PictureBoxSizeMode.Zoom,
                "catalog39 source cover and fallback occupy a stable square with preserved image proportions");

            string longError = "Причина первого способа\r\n" + new string('Ж', 3000) + "\r\nПричина резервного способа";
            Call(form, "SetOnlineStatus", longError, true);
            string completeError = Field<string>(form, "onlineFullStatus");
            using (var details = (Form)Call(form, "CreateOnlineStatusDetails39"))
            {
                var text = details.Controls.OfType<TextBox>().Single();
                check(text.Text == completeError && completeError.StartsWith(longError, StringComparison.Ordinal)
                    && text.ReadOnly && text.Multiline && text.ScrollBars == ScrollBars.Vertical,
                    "catalog39 the details window preserves the entire error in a scrollable readable control");
            }
            var inlineStatus = Field<Label>(form, "onlineStatus");
            var issue = Field<UserFacingIssue3130>(form, "onlineIssue3130");
            check(issue != null && issue.Code.Length > 0 && inlineStatus.Text == issue.DisplayText
                && inlineStatus.Text.Length < longError.Length && inlineStatus.AccessibleName == inlineStatus.Text
                && issue.Details == completeError && StatusInkFitsOneLine(inlineStatus),
                "catalog39 multiline errors paint one centered accessible summary with a diagnostic code while Details retains the complete cause");
            CheckStatusTruncation(check);
            CaptureCatalog39(form, result, query);
            VerifyDeferredSiteSurface314(form, check);
            var browser = Field<WebsiteBrowserSession>(form, "websiteSession");
            Set(browser, "busy", true);
            tabs.SelectedIndex = 0; Application.DoEvents(); Call(form, "HandleOnlineSiteRequest39");
            check(tabs.SelectedIndex == 0 && Field<bool>(form, "onlineChallengePending39") && !Field<Panel>(form, "onlineSiteHost").Visible,
                "catalog39 a background site challenge waits without taking the Studio tab");
            tabs.SelectedTab = page; Application.DoEvents();
            check(Field<Panel>(form, "onlineSiteHost").Visible,
                "catalog39 entering the catalog reveals its already pending site verification");
            Set(browser, "busy", false); Call(form, "CompleteOnlineSiteRequest39");
            check(!Field<bool>(form, "onlineChallengePending39") && !Field<Panel>(form, "onlineSiteHost").Visible,
                "catalog39 completing site verification restores the native results view");

            var disk = new OnlineCatalogDiskStore(Path.Combine(directory, "catalog")); disk.StoreSong(new Uri("https://onlinesequencer.net/42"), Music(42), CancellationToken.None); Set(form, "onlineDiskCache", disk);
            Pump((Task)Call(form, "SelectOnlineViewAsync", 2));
            Field<TextBox>(form, "onlineSearch").Clear(); Pump((Task)Call(form, "ShowLocalOnlineSongsAsync"));
            check(list.Items.Count == 1 && ((OnlineSequencerCatalogItem)list.Items[0].Tag).Id == 42 && !Field<Button>(form, "onlineNext").Enabled,
                "catalog39 local view lists saved music without a network request or server pagination");
            Pump((Task)Call(form, "SelectOnlineViewAsync", 0));
            check(list.Items.Count == 2 && list.SelectedItems.Count == 2 && Field<TextBox>(form, "onlineSearch").Text == query.Search,
                "catalog39 returning from local view restores the original query, results and multiple selection");
            CheckInlinePublicationCancellation(form, check);
            CheckCatalogCleanupResume(form, check);

            var staleQuery = new OnlineSequencerCatalogQuery { Search = "stale fixture", Period = 4, Filter = 3 };
            var stale = new OnlineCatalogDiskStore(Path.Combine(directory, "stale"), () => DateTime.UtcNow.AddDays(-1)); stale.StorePage(staleQuery, result, CancellationToken.None);
            Set(form, "onlineDiskCache", stale); originalClient = Field<OnlineSequencerWebClient>(form, "onlineClient");
            var response = new TaskCompletionSource<HttpResponseMessage>(TaskCreationOptions.RunContinuationsAsynchronously); int requests = 0;
            fakeClient = new OnlineSequencerWebClient(new Handler((r, t) => { requests++; return response.Task; })); Set(form, "onlineClient", fakeClient);
            Set(form, "onlineCatalogSessionReady", new Func<bool>(() => false));
            Task pending = (Task)Call(form, "LoadOnlineCatalogWithPolicyAsync", staleQuery, true);
            Wait(() => requests > 0 && list.Items.Count == 2 && Field<TextBox>(form, "onlineSearch").Text == staleQuery.Search, "stale cache publication");
            check(!pending.IsCompleted && list.Items.Count == 2, "catalog39 stale saved results appear before the refresh response arrives");
            Field<Button>(form, "onlineCancel").PerformClick(); response.SetResult(new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent("<div class='sequences-list'></div>") }); Pump(pending);
            check(list.Items.Count == 2 && Field<TextBox>(form, "onlineSearch").Text == staleQuery.Search,
                "catalog39 canceling the refresh retains the already displayed stale results and query");
            Set(form, "onlineClient", originalClient); fakeClient.Dispose(); fakeClient = null; Set(form, "onlineDiskCache", disk);

            var queue = Field<CatalogDownloadQueue>(form, "onlineDownloadQueue"); var workspace = Field<PlaylistWorkspace>(form, "playlistWorkspace");
            string target = workspace.Create("Captured target", new string[0]);
            Autoplayer.RestoreDocument(new SongDocument { Notes = "qwerty" }); string before = Autoplayer.CurrentNotation;
            int downloads = 0;
            Set(form, "onlineQueueImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((u, title, token) =>
            { downloads++; return Task.FromResult(Music(OnlineSequencerCatalog.ParseSequenceId(u.ToString()))); }));
            queue.Enqueue(new[] { new OnlineSequencerCatalogItem { Id = 91, Title = "Queued music" } }, target, "Captured target", CancellationToken.None);
            workspace.Select(""); Pump((Task)Call(form, "RunOnlineQueueAsync"));
            var completed = queue.Snapshot.Single();
            check(completed.State == CatalogDownloadState.Complete && downloads == 1
                && workspace.Snapshot.Collections.Single(c => c.Id == target).EntryIds.Contains(completed.EntryId)
                && Autoplayer.CurrentNotation == before && tabs.SelectedTab == page && sink.Calls == 0,
                "catalog39 queued music enters the captured collection without replacing Studio, switching tabs or sending keyboard input");
            CancellationToken downloadToken = CancellationToken.None;
            Set(form, "onlineQueueImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>(async (u, title, token) =>
            { downloadToken = token; await Task.Delay(Timeout.Infinite, token); return null; }));
            queue.Enqueue(new[] { new OnlineSequencerCatalogItem { Id = 92, Title = "Canceled music" } }, target, "Captured target", CancellationToken.None);
            pending = (Task)Call(form, "RunOnlineQueueAsync"); Wait(() => downloadToken.CanBeCanceled, "queue download start");
            var active = queue.Snapshot.Single(j => j.State == CatalogDownloadState.Downloading); queue.Cancel(new[] { active.Id }, CancellationToken.None);
            Field<CancellationTokenSource>(form, "onlineQueueJobCancellation").Cancel(); Pump(pending);
            check(queue.Snapshot.Single(j => j.Id == active.Id).State == CatalogDownloadState.Canceled
                && Field<PlaylistLibrary>(form, "playlistLibrary").Entries.All(e => e.Source != "https://onlinesequencer.net/92")
                && Autoplayer.CurrentNotation == before && sink.Calls == 0,
                "catalog39 cancel interrupts an active queued fetch before playlist publication and preserves Studio");
            CheckQueueRefreshInPlace(form, queue, target, check);
        }
        finally
        {
            if (form != null)
            {
                Set(form, "isClosing", true); Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                Pump((Task)Call(form, "StopPlaylistMetadataAsync")); Pump(form.FlushCatalogPersistenceAsync());
                form.Hide(); form.Dispose();
            }
            fakeClient?.Dispose(); Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink;
            foreach (var value in savedSettings) value.Key.SetValue(settings, value.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile); Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", oldOffline);
            GraphicalUserInterface.CatalogPersistenceDefault = oldCache;
            try { Directory.Delete(directory, true); } catch (IOException) { }
        }
    }

    private static void CheckQueueRefreshInPlace(GraphicalUserInterface form, CatalogDownloadQueue queue, string target,
        Action<bool, string> check)
    {
        queue.Enqueue(Enumerable.Range(200, 36)
            .Select(id => new OnlineSequencerCatalogItem { Id = id, Title = "Queue fixture " + id }),
            target, "Captured target", CancellationToken.None);
        Call(form, "ShowOnlineQueueWindow"); Application.DoEvents();
        var window = Field<Form>(form, "onlineQueueWindow");
        var rows = Field<ListView>(form, "onlineQueueRows");
        var counter = Field<Button>(form, "onlineQueueButton");
        Size counterSize = counter.Size;
        try
        {
            var first = rows.Items[8]; var second = rows.Items[9];
            first.Selected = true; second.Selected = true; second.Focused = true;
            rows.TopItem = first; var anchor = rows.TopItem;
            int selectionChanges = 0;
            rows.ItemSelectionChanged += (sender, args) => selectionChanges++;
            Call(form, "RefreshOnlineQueueDisplay");
            check(ReferenceEquals(rows.Items[8], first) && ReferenceEquals(rows.Items[9], second)
                && first.Selected && second.Selected && second.Focused && selectionChanges == 0
                && ReferenceEquals(rows.TopItem, anchor), "catalog39 unchanged queue refresh preserves row identity, selection, focus and scroll");

            string id = (string)second.Tag;
            queue.Cancel(new[] { id }, CancellationToken.None);
            Call(form, "RefreshOnlineQueueDisplay");
            check(ReferenceEquals(rows.Items[9], second) && second.SubItems[2].Text == "Отменено"
                && second.ToolTipText.EndsWith("\nОтменено", StringComparison.Ordinal) && first.Selected && second.Selected
                && second.Focused && selectionChanges == 0 && ReferenceEquals(rows.TopItem, anchor),
                "catalog39 changing a queue status updates only its existing row and tooltip");
            queue.Retry(new[] { id }, CancellationToken.None);
            Call(form, "RefreshOnlineQueueDisplay");
            check(ReferenceEquals(rows.Items[9], second) && second.SubItems[2].Text == "Ожидает" && second.Selected,
                "catalog39 queue retry updates the same selected row");

            queue.RemoveFinished(CancellationToken.None);
            queue.Enqueue(new[] { new OnlineSequencerCatalogItem { Id = 300, Title = "Appended queue fixture" } },
                target, "Captured target", CancellationToken.None);
            Call(form, "RefreshOnlineQueueDisplay");
            check(rows.Items.Cast<ListViewItem>().Select(row => (string)row.Tag).SequenceEqual(queue.Snapshot.Select(job => job.Id))
                && first.ListView == rows && second.ListView == rows && first.Selected && second.Selected
                && second.Focused && ReferenceEquals(rows.TopItem, anchor),
                "catalog39 removing finished items and appending jobs keeps queue order and the visible surviving rows");

            queue.Cancel(new[] { (string)rows.Items[2].Tag, (string)anchor.Tag }, CancellationToken.None);
            queue.RemoveFinished(CancellationToken.None);
            Call(form, "RefreshOnlineQueueDisplay");
            check(ReferenceEquals(rows.TopItem, second) && second.ListView == rows && second.Selected && second.Focused,
                "catalog39 clearing the top visible job and earlier jobs retains its next visible neighbour, selection and focus");
            queue.Cancel(queue.Snapshot.Select(job => job.Id).ToArray(), CancellationToken.None);
            queue.RemoveFinished(CancellationToken.None);
            Call(form, "RefreshOnlineQueueDisplay");
            check(rows.Items.Count == 0 && counter.Size == counterSize,
                "catalog39 clearing the whole queue removes stale rows without moving the downloads action");
            queue.Enqueue(new[] { new OnlineSequencerCatalogItem { Id = 301, Title = "After clear fixture" } },
                target, "Captured target", CancellationToken.None);
            Call(form, "RefreshOnlineQueueDisplay");
            check(rows.Items.Count == 1 && (string)rows.Items[0].Tag == queue.Snapshot[0].Id && counter.Size == counterSize,
                "catalog39 appending after a full clear restores the queue and keeps the counter button size stable");
        }
        finally { window.Close(); }
    }

    private static void CheckCatalogCleanupResume(GraphicalUserInterface form, Action<bool, string> check)
    {
        var fetcher = Field<Func<string, int, CancellationToken, Task<VirtualPianoCatalogPage>>>(form, "genreCatalogPageFetcher");
        CancellationToken readToken = CancellationToken.None;
        try
        {
            Set(form, "genreCatalogPageFetcher", new Func<string, int, CancellationToken, Task<VirtualPianoCatalogPage>>(async (genre, page, token) =>
            { readToken = token; await Task.Delay(Timeout.Infinite, token); return null; }));
            Task reading = (Task)Call(form, "LoadGenrePageAsync", false);
            Wait(() => readToken.CanBeCanceled, "genre read before cache cleanup");
            Pump((Task)Call(form, "PrepareCatalogCacheCleanup311Async"));
            check(readToken.IsCancellationRequested && reading.IsCompleted
                && !Field<ComboBox>(form, "GenreComboBox").Enabled && !Field<Button>(form, "LoadGenreButton").Enabled,
                "cache cleanup waits for the sheet-catalog read and keeps its controls blocked while storage is changing");
            Call(form, "ResumeCatalogAfterCacheCleanup311");
            check(!Field<bool>(form, "catalogCacheCleanup311") && Field<ComboBox>(form, "GenreComboBox").Enabled
                && Field<Button>(form, "LoadGenreButton").Enabled,
                "resuming after cache cleanup immediately restores sheet-catalog controls without reopening the app");
        }
        finally
        {
            Set(form, "genreCatalogPageFetcher", fetcher);
            Call(form, "ResumeCatalogAfterCacheCleanup311");
        }
    }

    private static void CheckInlinePublicationCancellation(GraphicalUserInterface form, Action<bool, string> check)
    {
        var originalFetcher = Field<Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>>(form, "onlineBrowserFetcher");
        var originalCache = Field<OnlineCatalogDiskStore>(form, "onlineDiskCache");
        var originalContext = SynchronizationContext.Current;
        var list = Field<ListView>(form, "onlineSongs");
        string[] beforeRows = list.Items.Cast<ListViewItem>().Select(row => row.Text).ToArray();
        string beforeQuery = Field<TextBox>(form, "onlineSearch").Text;
        int beforeMode = Field<int>(form, "onlineViewMode");
        SongDocument beforeDocument = Autoplayer.CaptureDocument();
        try
        {
            Set(form, "onlineDiskCache", null);
            // Queue the real worker's UI continuation so cancellation occurs
            // after parsing has completed, rather than during the fake fetch.
            string cards = string.Concat(Enumerable.Range(1000, 500).Select(id =>
                "<div class='sequence-card'><a href='/" + id + "'>Pending " + id + "</a></div>"));
            foreach (bool changedQuery in new[] { false, true })
            {
                using (var context = new QueuedContext())
                {
                    SynchronizationContext.SetSynchronizationContext(context);
                    var cancel = new CancellationTokenSource(); Set(form, "onlineSiteCancellation", cancel);
                    var address = new Uri("https://onlinesequencer.net/sequences?search=old-inline&date=4&type=3");
                    Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((uri, token) =>
                        Task.FromResult(new OnlineBrowserSelection { Address = address, Html = "<div class='sequences-list'>" + cards + "</div>" })));
                    Task pending = (Task)Call(form, "BrowseOnlineInlineAsync", address, cancel);
                    context.WaitForPost();
                    if (changedQuery) Field<TextBox>(form, "onlineSearch").Text = "newer native query";
                    else { cancel.Cancel(); Set(form, "onlineViewMode", 2); }
                    context.Drain(pending);
                    check(list.Items.Cast<ListViewItem>().Select(row => row.Text).SequenceEqual(beforeRows)
                        && (changedQuery ? Field<TextBox>(form, "onlineSearch").Text == "newer native query" : Field<int>(form, "onlineViewMode") == 2),
                        changedQuery ? "inline browser parsing cannot overwrite a newer native search and its rows"
                            : "Cancel after inline catalog parsing preserves the Saved view and its rows");
                    Set(form, "onlineViewMode", beforeMode);
                    Field<TextBox>(form, "onlineSearch").Text = beforeQuery;
                    SynchronizationContext.SetSynchronizationContext(originalContext);
                }
            }
            using (var context = new QueuedContext())
            {
                SynchronizationContext.SetSynchronizationContext(context);
                var cancel = new CancellationTokenSource(); Set(form, "onlineSiteCancellation", cancel);
                var address = new Uri("https://onlinesequencer.net/123");
                byte[] note = { 0x12, 0x13, 0x08, 0x30, 0x15, 0, 0, 0, 0, 0x1d, 0, 0, 0x80, 0x3f, 0x20, 0, 0x2d, 0, 0, 0x80, 0x3f };
                byte[] sequence = new byte[] { 0x0a, 0x02, 0x08, 0x78 }.Concat(Enumerable.Range(0, 10000).SelectMany(index => note)).ToArray();
                var serializer = new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 40 * 1024 * 1024 };
                string document = serializer.Serialize(Autoplayer.CaptureDocument());
                Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((uri, token) =>
                    Task.FromResult(new OnlineBrowserSelection { Address = address, Sequence = sequence, Title = "Canceled inline music" })));
                Task pending = (Task)Call(form, "BrowseOnlineInlineAsync", address, cancel);
                context.WaitForPost(); cancel.Cancel(); context.Drain(pending);
                check(serializer.Serialize(Autoplayer.CaptureDocument()) == document,
                    "Cancel after inline music conversion cannot publish the song into the current Studio document");
                SynchronizationContext.SetSynchronizationContext(originalContext);
            }
        }
        finally
        {
            SynchronizationContext.SetSynchronizationContext(originalContext);
            Set(form, "onlineBrowserFetcher", originalFetcher); Set(form, "onlineDiskCache", originalCache);
            Set(form, "onlineViewMode", beforeMode); Field<TextBox>(form, "onlineSearch").Text = beforeQuery;
            Autoplayer.RestoreDocument(beforeDocument); Call(form, "SetOnlineBusy", false);
        }
    }

    private sealed class QueuedContext : SynchronizationContext, IDisposable
    {
        private readonly System.Collections.Concurrent.ConcurrentQueue<Action> work = new System.Collections.Concurrent.ConcurrentQueue<Action>();
        private readonly ManualResetEventSlim posted = new ManualResetEventSlim();
        public override void Post(SendOrPostCallback callback, object state) { work.Enqueue(() => callback(state)); posted.Set(); }
        internal void WaitForPost()
        { if (!posted.Wait(TimeSpan.FromSeconds(20))) throw new TimeoutException("inline worker continuation"); }
        internal void Drain(Task pending)
        {
            var timer = Stopwatch.StartNew();
            while (!pending.IsCompleted)
            {
                Action callback;
                while (work.TryDequeue(out callback)) callback();
                if (timer.Elapsed.TotalSeconds > 20) throw new TimeoutException("inline publication after cancellation");
                if (!pending.IsCompleted) Thread.Sleep(1);
            }
            pending.GetAwaiter().GetResult();
        }
        public void Dispose() { posted.Dispose(); }
    }

    private static bool StatusInkFitsOneLine(Label label)
    {
        using (var bitmap = new Bitmap(label.Width, label.Height))
        {
            label.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
            // Label.BackColor may be Transparent: DrawToBitmap already
            // contains the composited parent surface, not that ARGB sentinel.
            int top = bitmap.Height, bottom = -1, background = bitmap.GetPixel(0, 0).ToArgb();
            for (int y = 0; y < bitmap.Height; y++)
                for (int x = 0; x < bitmap.Width; x++)
                    if (bitmap.GetPixel(x, y).ToArgb() != background)
                    { top = Math.Min(top, y); bottom = Math.Max(bottom, y); }
            return bottom >= top && bottom - top + 1 <= label.Font.Height + 2
                && Math.Abs((top + bottom) - (label.Height - 1)) <= 6;
        }
    }

    private static void CheckStatusTruncation(Action<bool, string> check)
    {
        string content = string.Concat(Enumerable.Repeat("А\u0301😀Б\u0327 ", 100));
        int[] boundaries = System.Globalization.StringInfo.ParseCombiningCharacters(content);
        bool valid = true, reused = true;
        using (var label = new CatalogStatusLabel { Font = StudioTheme.BodyFont, Text = content, BackColor = StudioTheme.Panel })
        {
            foreach (int width in new[] { 67, 83, 104, 137 })
            {
                label.Size = new Size(width, 28);
                using (var bitmap = new Bitmap(width, 28)) label.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
                string displayed = Field<string>(label, "displayedSummary");
                string prefix = displayed.EndsWith("…", StringComparison.Ordinal) ? displayed.Substring(0, displayed.Length - 1) : "";
                valid &= prefix.Length > 0 && content.StartsWith(prefix, StringComparison.Ordinal) && boundaries.Contains(prefix.Length)
                    && !char.IsHighSurrogate(prefix[prefix.Length - 1]) && label.Text == content && label.AccessibleName == content;
                using (var bitmap = new Bitmap(width, 28)) label.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
                reused &= ReferenceEquals(displayed, Field<string>(label, "displayedSummary"));
            }
        }
        check(valid, "catalog39 explicit ellipsis retains complete surrogate pairs and combining text elements while preserving source text");
        check(reused, "catalog39 unchanged repaint reuses its fitted summary instead of reprocessing a long message");
    }

    private static void CaptureCatalog39(GraphicalUserInterface form, OnlineSequencerCatalogPage originalPage, OnlineSequencerCatalogQuery query)
    {
        string directory = Environment.GetEnvironmentVariable("PIANINO_CATALOG39_EVIDENCE");
        if (string.IsNullOrEmpty(directory)) directory = Environment.GetEnvironmentVariable("PIANINO_COLLECTION_EVIDENCE");
        if (string.IsNullOrEmpty(directory)) return;
        Directory.CreateDirectory(directory);
        var list = Field<ListView>(form, "onlineSongs");
        Size beforeSize = form.ClientSize; bool? beforeDetails = Field<bool?>(form, "onlineDetailsOverride39");
        string beforeStatus = Field<string>(form, "onlineFullStatus");
        Color beforeColor = Field<Label>(form, "onlineStatus").ForeColor;
        bool[] selected = list.Items.Cast<ListViewItem>().Select(row => row.Selected).ToArray();
        string oldTitle = originalPage.Items[0].Title;
        try
        {
            // This is an actual app screenshot with authored test data, no
            // rendered mockup, external site request or playback is involved.
            foreach (ListViewItem row in list.Items) row.Selected = false;
            list.Items[0].Selected = true;
            Pump((Task)Call(form, "RefreshOnlineDetailCardAsync", false));
            Call(form, "ApplyOnlineMetadataCard", originalPage.Items[0], new SongMetadataRecord {
                Title = "[Тест] Очень длинное русское название композиции — фортепианная аранжировка для проверки карточки и текста" });
            string error = "Не удалось обновить каталог. Сохранённые композиции доступны."
                + "\r\nПрямое подключение: сервер не ответил за установленное время."
                + "\r\nВстроенный сайт: соединение завершилось до получения страницы."
                + "\r\nПовторите запрос кнопкой «Обновить» или откройте «Сохранённые»."
                + "\r\nТекущая композиция в Студии сохранена без изменений.";
            Call(form, "SetOnlineStatus", error, true);
            foreach (Size size in new[] { new Size(1180, 720), new Size(1008, 601) })
            {
                Set(form, "onlineDetailsOverride39", size.Width >= 1180 ? (bool?)true : null);
                form.ClientSize = size; Application.DoEvents(); Call(form, "ArrangeOnlineDetailCard"); Application.DoEvents();
                CaptureWindow(form, Path.Combine(directory, size.Width >= 1180
                    ? "catalog39-long-title-error-wide.png" : "catalog39-long-title-error-minimum.png"));
            }
            form.ClientSize = new Size(1180, 720); Set(form, "onlineDetailsOverride39", (bool?)true);
            Call(form, "ArrangeOnlineDetailCard"); Application.DoEvents();
            using (var inspect = new System.Windows.Forms.Timer { Interval = 50 })
            {
                inspect.Tick += (sender, args) =>
                {
                    Form dialog = Application.OpenForms.Cast<Form>().FirstOrDefault(candidate => candidate != form && candidate.Modal);
                    if (dialog == null) return;
                    inspect.Stop(); CaptureWindow(dialog, Path.Combine(directory, "catalog39-error-details.png")); dialog.Close();
                };
                inspect.Start(); Field<Button>(form, "onlineStatusDetails").PerformClick(); inspect.Stop();
            }
        }
        finally
        {
            originalPage.Items[0].Title = oldTitle; Set(form, "onlineDetailsOverride39", beforeDetails);
            form.ClientSize = beforeSize; Call(form, "ApplyOnlineCatalogPage", originalPage, query);
            for (int i = 0; i < selected.Length; i++) list.Items[i].Selected = selected[i];
            Call(form, "SetOnlineStatus", beforeStatus, beforeColor == StudioTheme.Error);
            Call(form, "SetOnlineBusy", false); Application.DoEvents();
        }
    }

    private static void CaptureWindow(Form form, string path)
    {
        form.Refresh(); Application.DoEvents();
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap))
                graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            bitmap.Save(path, System.Drawing.Imaging.ImageFormat.Png);
        }
        Console.WriteLine("RENDER " + path + " | actual application; authored test data; no live site");
    }

    private static bool ControlsFit(GraphicalUserInterface form, TabPage page, bool allowVerticalScroll)
    {
        var controls = new[] { "onlineSearch", "onlineSearchButton", "onlineSongs", "onlineLoad", "onlineAddToPlaylist", "onlineUrlLoad", "onlineOpenFile",
            "onlinePreviewStop", "onlinePreviewSourceMode", "onlineStatus", "onlineStatusDetails", "onlineMetadataRefresh" }
            .Select(name => Field<Control>(form, name)).Where(control => control.Visible).ToArray();
        var inner = Field<Panel>(form, "onlineCatalogViewport3163");
        Point previous = inner.AutoScrollPosition;
        try
        {
            foreach (Control control in controls)
            {
                ScrollableControl owner = inner.Contains(control) ? inner : (ScrollableControl)page;
                if (inner.Contains(control) && (allowVerticalScroll || owner.VerticalScroll.Visible))
                    CatalogViewport3163GuiFixture.Reach(owner, control);
                Rectangle viewport = owner.RectangleToScreen(owner.ClientRectangle);
                Rectangle actual = control.RectangleToScreen(control.ClientRectangle);
                if (!viewport.Contains(actual))
                {
                    var footer = Field<TableLayoutPanel>(form, "onlineFooter312");
                    var status = Field<TableLayoutPanel>(form, "onlineStatusRow312");
                    Console.WriteLine("CATALOG39 REACHABILITY " + control.Name + " viewport=" + viewport + " control=" + actual
                        + " parent=" + control.Parent.Name + ":" + control.Parent.RectangleToScreen(control.Parent.ClientRectangle)
                        + " footer=" + footer.RectangleToScreen(footer.ClientRectangle)
                        + " footer_rows=" + string.Join(",", footer.GetRowHeights())
                        + " footer_styles=" + string.Join(",", footer.RowStyles.Cast<RowStyle>().Select(row => row.Height))
                        + " status_rows=" + string.Join(",", status.GetRowHeights()));
                    return false;
                }
            }
            return !page.HorizontalScroll.Visible && !inner.HorizontalScroll.Visible;
        }
        finally { inner.AutoScrollPosition = new Point(-previous.X, -previous.Y); Application.DoEvents(); }
    }
    private static bool PlayerContentsFit(Control player)
    {
        Rectangle viewport = player.RectangleToScreen(player.ClientRectangle);
        return Descendants(player).Where(control => control.Visible && (control is Button || control is ComboBox || control is Label || control is TrackBar || control is StudioSeekBar315))
            .All(control => viewport.Contains(control.RectangleToScreen(control.ClientRectangle)));
    }
    private static IEnumerable<Control> Descendants(Control parent)
    {
        foreach (Control child in parent.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; }
    }
    private static VirtualPianoImportResult Music(int id)
    {
        char key; PianoKeyboardLayout.TryGetCharacter(60, out key);
        return new VirtualPianoImportResult { Title = "Saved music " + id, SourceUrl = "https://onlinesequencer.net/" + id, DurationMs = 500,
            TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { StartMs = 0, DurationMs = 500, Character = key, MidiNoteNumber = 60, Velocity = 100 } },
            MidiEvents = new List<TimedMidiEvent> { new TimedMidiEvent { TimeMs = 0, Status = 144, Data1 = 60, Data2 = 100 }, new TimedMidiEvent { TimeMs = 500, Status = 128, Data1 = 60 } } };
    }
    private static void VerifyDeferredSiteSurface314(GraphicalUserInterface form, Action<bool, string> check)
    {
        var browser = Field<WebsiteBrowserSession>(form, "websiteSession");
        var host = Field<Panel>(form, "onlineSiteHost");
        var native = Field<Control>(form, "onlineNativeBody");
        var siteButton = Field<Button>(form, "onlineSiteView");
        var originalFetcher = Field<Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>>(form, "onlineBrowserFetcher");
        var pending = new TaskCompletionSource<OnlineBrowserSelection>();
        var list = Field<ListView>(form, "onlineSongs");
        string[] beforeRows = list.Items.Cast<ListViewItem>().Select(row => row.Text).ToArray();
        int manualStarts = 0;
        try
        {
            Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((address, token) =>
            { manualStarts++; return pending.Task; }));
            Set(browser, "busy", true);
            Pump((Task)Call(form, "SelectOnlineViewAsync", 1));
            check(!host.Visible && native.Visible && siteButton.Enabled && manualStarts == 0
                && !Field<bool>(form, "onlineChallengePending39") && Field<CancellationTokenSource>(form, "onlineSiteCancellation") == null,
                "site click during a hidden automatic fallback preserves the list and retry control instead of exposing an empty host");
            // Reproduce an early browser failure before it has announced a challenge.
            Set(browser, "busy", false); Call(form, "SetOnlineBusy", false);
            check(!host.Visible && native.Visible && siteButton.Enabled,
                "an unannounced fallback failure leaves the site action usable without a manual view reset");

            Pump((Task)Call(form, "SelectOnlineViewAsync", 1));
            check(manualStarts == 1 && Field<CancellationTokenSource>(form, "onlineSiteCancellation") != null
                && !host.Visible && native.Visible,
                "an explicit manual retry starts normally and retains results until its browser surface exists");
            Set(browser, "busy", true); Call(form, "HandleOnlineSiteRequest39");
            var manualOwner = Field<CancellationTokenSource>(form, "onlineSiteCancellation");
            siteButton.PerformClick(); Application.DoEvents();
            check(host.Visible && siteButton.Enabled && ((StudioButton)siteButton).Selected
                && manualStarts == 1 && ReferenceEquals(manualOwner, Field<CancellationTokenSource>(form, "onlineSiteCancellation"))
                && !Field<bool>(form, "onlineChallengePending39"),
                "the ready manual browser callback selects the enabled site tab without a duplicate request or a background-challenge state");
            Pump((Task)Call(form, "SelectOnlineViewAsync", 0));
            Set(browser, "busy", false); pending.SetCanceled();
            Wait(() => Field<CancellationTokenSource>(form, "onlineSiteCancellation") == null, "manual browser cancellation");
            check(!host.Visible && native.Visible && siteButton.Enabled,
                "canceling an announced manual browser restores the list and permits another site request");

            Set(browser, "busy", true); Call(form, "HandleOnlineSiteRequest39");
            host.Visible = false;
            Pump((Task)Call(form, "SelectOnlineViewAsync", 1));
            check(Field<bool>(form, "onlineChallengePending39") && host.Visible && manualStarts == 1,
                "an already announced automatic verification remains revealable while its browser request is busy");
            Set(browser, "busy", false); Call(form, "CompleteOnlineSiteRequest39");
            check(!host.Visible && siteButton.Enabled && list.Items.Cast<ListViewItem>().Select(row => row.Text).SequenceEqual(beforeRows),
                "completion of the pending verification restores the original list and site control");
        }
        finally
        {
            Field<CancellationTokenSource>(form, "onlineSiteCancellation")?.Cancel();
            Set(browser, "busy", false); pending.TrySetCanceled();
            Wait(() => Field<CancellationTokenSource>(form, "onlineSiteCancellation") == null, "site fixture cleanup");
            Set(form, "onlineBrowserFetcher", originalFetcher);
            Call(form, "CompleteOnlineSiteRequest39"); Call(form, "SetOnlineBusy", false);
        }
    }

    private static void Pump(Task task) { if (task == null) return; Wait(() => task.IsCompleted, "operation"); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> predicate, string name)
    { var timer = Stopwatch.StartNew(); while (!predicate()) { if (timer.Elapsed.TotalSeconds > 20) throw new TimeoutException(name); Application.DoEvents(); Thread.Sleep(1); } Application.DoEvents(); }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args) { return target.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(target, args); }
    private sealed class NoInput : IKeyboardSink
    { internal int Calls; public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Catalog test cannot send input."); } public void KeyUp(VirtualKeyCode key) { Calls++; } }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> handler;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> handler) { this.handler = handler; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token) { return handler(request, token); }
    }
}
