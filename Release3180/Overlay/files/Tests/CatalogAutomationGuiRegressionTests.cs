using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Web.Script.Serialization;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal static class CatalogAutomationGuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var saved = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        SongDocument document = Autoplayer.CaptureDocument();
        var binding = VirtualPianoImporter.BrowserHtmlFetcher;
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        string profile = Path.Combine(Path.GetTempPath(), "PianinoCatalogPlaylist_" + Guid.NewGuid().ToString("N"));
        Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", profile);
        GraphicalUserInterface form = null;
        OnlineSequencerWebClient original = null, fake = null;
        var calls = new List<Uri>();
        object sync = new object();
        TaskCompletionSource<HttpResponseMessage> pending = null;
        CancellationToken pendingToken = CancellationToken.None;
        try
        {
            settings.DraftNotation = "";
            Autoplayer.RestoreDocument(new SongDocument());
            form = new GraphicalUserInterface();
            original = Field<OnlineSequencerWebClient>(form, "onlineClient");
            fake = new OnlineSequencerWebClient(new Handler((request, token) =>
            {
                lock (sync) calls.Add(request.RequestUri);
                if (request.RequestUri.Query.Contains("search=slow") || request.RequestUri.Query.Contains("search=cancel"))
                {
                    pendingToken = token;
                    return pending.Task;
                }
                bool second = request.RequestUri.Query.Contains("page=2");
                return Task.FromResult(Response(Catalog(second ? "Second" : "Fresh " + request.RequestUri.Query, second)));
            }));
            Set(form, "onlineClient", fake);
            Set(form, "onlineCatalogSessionReady", new Func<bool>(() => false));
            Set(form, "onlineCatalogFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
                Task.FromException<string>(new InvalidOperationException("Automatic fixture must never open a browser."))));
            form.Show(); Application.DoEvents();
            var tabs = Field<TabControl>(form, "tabControl1");
            var catalog = Field<TabPage>(form, "MidiFilesTabPage");
            var list = Field<ListView>(form, "onlineSongs");
            var query = Field<TextBox>(form, "onlineSearch");
            tabs.SelectedTab = catalog;
            Wait(() => Field<bool>(form, "onlineHasLoaded") && !Field<bool>(form, "onlineCatalogLoading"), "initial catalog load");
            check(Count(calls, sync) == 1 && list.Items.Count == 1 && list.Items[0].Text.Contains("Fresh"),
                "entering MIDI catalog loads results automatically without pressing Find or a browser confirmation");

            var cards = Field<StudioCatalogCards3180>(form, "onlineCards3180");
            var canonical = (CatalogSongListView)list;
            var originalSize = form.ClientSize; var originalMinimum = form.MinimumSize;
            var cardRows = new List<ListViewItem>();
            try
            {
                for (int row = 1; row < 30; row++)
                {
                    var song = new OnlineSequencerCatalogItem { Id = 5000 + row, Title = "Card fixture " + row,
                        Author = "Fixture author", Duration = "1:23", Notes = 123, Plays = 456 };
                    cardRows.Add(new ListViewItem(new[] { song.Title, song.Author, song.Duration, "123", "456" }) { Tag = song });
                }
                list.Items.AddRange(cardRows.ToArray()); cards.RefreshItems3180();
                form.MinimumSize = Size.Empty; form.ClientSize = new Size(1180, 720);
                tabs.SelectedTab = catalog; form.Refresh(); PumpMessages(60);
                list.Items[8].Selected = true; canonical.RestoreTopItem3180(list.Items[6]); PumpMessages(30);
                var preservedTop = canonical.VisibleTopItem3180; var preservedSelection = list.SelectedItems[0]; var preservedSorter = list.ListViewItemSorter;
                int[] wide = VisibleSortOptionPixels3180(form);
                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); form.ClientSize = new Size(1008, 601);
                tabs.SelectedTab = catalog; form.PerformLayout(); PumpMessages(60); form.Refresh(); PumpMessages(30);
                int[] narrow = VisibleSortOptionPixels3180(form);
                Console.WriteLine("CATALOG SORT POPUP PIXELS wide=" + string.Join(",", wide) + " narrow=" + string.Join(",", narrow));
                check(form.ClientSize == new Size(1008, 601) && wide.Length == 5 && narrow.Length == 5
                    && wide.All(count => count >= 16) && narrow.All(count => count >= 16) && Count(calls, sync) == 1,
                    "all five real sorting captions render in native menus after a hidden-tab resize to 1008x601 without a network request");
                check(canonical.CardsActive3180 && ReferenceEquals(canonical.VisibleTopItem3180, preservedTop)
                    && list.SelectedItems.Count == 1 && ReferenceEquals(list.SelectedItems[0], preservedSelection)
                    && ReferenceEquals(list.ListViewItemSorter, preservedSorter),
                    "card resize preserves the selected composition, visible top anchor and canonical sort state");
                check(VisibleCardTextPixels3180(form) >= 32,
                    "the actual scrolled card captions remain visible after a hidden-tab resize");
                form.MinimumSize = originalMinimum; form.Size = originalMinimum;
                form.PerformLayout(); PumpMessages(30); form.Refresh(); PumpMessages(30);
                check(VisibleSortOptionPixels3180(form).All(count => count >= 16) && VisibleCardTextPixels3180(form) >= 32
                    && Count(calls, sync) == 1,
                    "actual card captions and all five sort commands remain reachable at the platform's allowed minimum size");
            }
            finally
            {
                foreach (var item in cardRows) list.Items.Remove(item);
                cards.RefreshItems3180(); form.MinimumSize = originalMinimum; form.ClientSize = originalSize; PumpMessages(30);
            }

            query.Text = "d"; query.Text = "de"; query.Text = "detroit";
            Wait(() => Count(calls, sync) == 2 && !Field<bool>(form, "onlineCatalogLoading"), "debounced search");
            check(Count(calls, sync) == 2 && list.Items[0].Text.Contains("search=detroit"),
                "rapid typing is debounced into exactly one fresh search for the latest text");
            var filter = Field<ComboBox>(form, "onlineFilter");
            filter.SelectedIndex = 1;
            Wait(() => Count(calls, sync) == 3 && !Field<bool>(form, "onlineCatalogLoading"), "automatic filter");
            check(list.Items[0].Text.Contains("type=2") && query.Text == "detroit",
                "changing a catalog filter automatically reloads results while preserving the search");

            list.Items[0].Selected = true;
            CatalogUi3180Fixture.More(form, "catalog.loaded.order.0");
            CatalogUi3180Fixture.More(form, "catalog.loaded.order.0");
            Pump((Task)Call(form, "LoadNextOnlinePageAsync"));
            check(list.Items.Count == 2 && list.Items.Cast<ListViewItem>().Select(i => ((OnlineSequencerCatalogItem)i.Tag).Id).OrderBy(i => i).SequenceEqual(new[] { 1, 2 })
                && list.SelectedItems.Count == 1
                && ((OnlineSequencerCatalogItem)list.SelectedItems[0].Tag).Id == 1,
                "lazy next-page loading appends unique IDs and preserves existing selection");
            check(list.ListViewItemSorter != null && ((OnlineSequencerCatalogItem)list.Items[0].Tag).Id == 2
                && Field<bool>(form, "onlineDescending"),
                "lazy append preserves the user's local descending sort and applies it to newly appended rows");
            int beforeEnd = Count(calls, sync);
            Pump((Task)Call(form, "LoadNextOnlinePageAsync"));
            check(Count(calls, sync) == beforeEnd && !Field<bool>(form, "onlineHasMore"),
                "the last catalog page stops lazy loading without an extra request or an endless crawl");
            check(Field<Label>(form, "onlinePageLabel").Text.Contains("1–2") && query.Text == "detroit" && filter.SelectedIndex == 1,
                "appended page range and original filters remain visible and consistent");

            Set(form, "onlinePage", OnlineSequencerCatalog.MaximumPage); Set(form, "onlineHasMore", true);
            Call(form, "SetOnlineBusy", false);
            Pump((Task)Call(form, "LoadNextOnlinePageAsync"));
            check(!Field<Button>(form, "onlineNext").Enabled && Count(calls, sync) == beforeEnd,
                "a stale cached HasMore flag at page 10000 cannot enable Next or trigger an out-of-range scroll request");
            Set(form, "onlinePage", 2); Set(form, "onlineHasMore", false); Call(form, "SetOnlineBusy", false);

            pending = new TaskCompletionSource<HttpResponseMessage>(TaskCreationOptions.RunContinuationsAsynchronously);
            query.Text = "slow";
            Wait(() => pendingToken.CanBeCanceled && Field<bool>(form, "onlineCatalogLoading"), "slow search start");
            check(query.Enabled && filter.Enabled && Field<Button>(form, "onlineCancel").Enabled && !Field<Button>(form, "onlineRefresh").Enabled,
                "a pending catalog request leaves search and filters editable, exposes Cancel and disables an ignored duplicate Refresh");
            query.Text = "replacement";
            Wait(() => pendingToken.IsCancellationRequested, "superseded search cancellation");
            pending.TrySetResult(Response(Catalog("Stale result", false)));
            Wait(() => list.Items.Count == 1 && list.Items[0].Text.Contains("search=replacement") && !Field<bool>(form, "onlineCatalogLoading"), "replacement search");
            check(!list.Items[0].Text.Contains("Stale") && query.Text == "replacement",
                "a changed query cancels the previous request and a late response cannot overwrite the new result");

            pendingToken = CancellationToken.None;
            pending = new TaskCompletionSource<HttpResponseMessage>(TaskCreationOptions.RunContinuationsAsynchronously);
            query.Text = "cancel";
            Wait(() => pendingToken.CanBeCanceled && Field<bool>(form, "onlineCatalogLoading"), "cancelable search");
            int beforeCancel = Count(calls, sync);
            Field<Button>(form, "onlineCancel").PerformClick();
            pending.TrySetResult(Response(Catalog("Canceled result", false)));
            Wait(() => !Field<bool>(form, "onlineCatalogLoading"), "canceled search cleanup");
            PumpMessages(650);
            check(pendingToken.IsCancellationRequested && Count(calls, sync) == beforeCancel
                && !Field<bool>(form, "onlineAutomaticPending") && !list.Items[0].Text.Contains("Canceled"),
                "manual Cancel terminates loading and does not silently restart the debounced request");

            var volume = Field<TrackBar>(form, "onlinePreviewVolume");
            var monitorVolume = Field<TrackBar>(form, "previewVolume");
            volume.Value = 37;
            check(monitorVolume.Value == 37 && Field<Label>(form, "onlinePreviewVolumeLabel").Text.Contains("37%"),
                "catalog preview provides an accessible local volume control shared with the monitor");
            monitorVolume.Value = 58;
            check(volume.Value == 58, "monitor and catalog volume controls stay synchronized without recursive changes");

            query.Text = "pending while leaving";
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            int beforeLeave = Count(calls, sync); PumpMessages(600);
            check(Count(calls, sync) == beforeLeave,
                "leaving catalog before debounce prevents unnecessary background page requests");
            tabs.SelectedTab = catalog;
            Wait(() => Count(calls, sync) > beforeLeave && !Field<bool>(form, "onlineCatalogLoading"), "return to catalog");
            check(list.Items[0].Text.Contains("pending%20while%20leaving"),
                "returning to catalog resumes the current pending search automatically");

            Autoplayer.RestoreDocument(new SongDocument { Notes = "123", NormalDelayMs = 333 });
            form.UpdateEverything();
            var draft = Field<NotationEditor>(form, "NoteTextBox");
            draft.Text = "["; Call(form, "MakeSong");
            var serializer = new JavaScriptSerializer { MaxJsonLength = 40 * 1024 * 1024 };
            string beforeDocument = serializer.Serialize(Autoplayer.CaptureDocument());
            string beforeTitle = Field<string>(form, "lastLoadedSongTitle");
            var library = Field<PlaylistLibrary>(form, "playlistLibrary");
            int beforeAdd = library.Entries.Length;
            list.Items[0].Selected = true;
            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) => Task.FromResult(Music())));
            CatalogUi3180Fixture.More(form, "catalog.selection.library"); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            check(library.Entries.Length == beforeAdd + 1 && tabs.SelectedTab == catalog && draft.Text == "["
                && serializer.Serialize(Autoplayer.CaptureDocument()) == beforeDocument && Field<string>(form, "lastLoadedSongTitle") == beforeTitle,
                "direct catalog-to-playlist adds a temporary prepared song while preserving invalid Studio draft, document, tempo, title and current tab");
            var added = library.Entries.LastOrDefault();
            if (added == null) throw new InvalidOperationException("Catalog addition produced no playlist entry. Status: "
                + Field<Label>(form, "onlineStatus").Text);
            check(added.Source == "https://onlinesequencer.net/1" && added.HasMetadata && added.Notes == 1
                && File.Exists(library.ResolvePath(added)) && !(bool)Call(form, "IsAnythingPlaying"),
                "catalog playlist addition stores source and playable metadata without automatically playing audio or sending keys");
            CatalogUi3180Fixture.More(form, "catalog.selection.library"); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            check(library.Entries.Length == beforeAdd + 1 && Field<Label>(form, "onlineStatus").Text.Contains("Уже в плейлисте"),
                "adding the same catalog composition twice reuses the playlist's content deduplication");
            var musicGate = new TaskCompletionSource<VirtualPianoImportResult>(TaskCreationOptions.RunContinuationsAsynchronously);
            CancellationToken musicToken = CancellationToken.None;
            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) =>
            { musicToken = token; return musicGate.Task; }));
            CatalogUi3180Fixture.More(form, "catalog.selection.library");
            check(musicToken.CanBeCanceled && !Field<Button>(form, "onlineAddToPlaylist").Enabled && Field<Button>(form, "onlineCancel").Enabled,
                "direct playlist download blocks duplicate actions while keeping its visible Cancel button active");
            Field<Button>(form, "onlineCancel").PerformClick(); musicGate.SetResult(Music()); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            check(musicToken.IsCancellationRequested && library.Entries.Length == beforeAdd + 1
                && serializer.Serialize(Autoplayer.CaptureDocument()) == beforeDocument && draft.Text == "[",
                "canceling direct catalog addition rejects a late song result and preserves playlist and Studio state");

            // An enabled Find/Enter must retain its intent while a separate
            // read-only song download owns the catalog reader. This used to
            // clear the debounce intent and silently return without a search.
            Set(form, "onlineAutomaticEnabled", false);
            var manualGate = new TaskCompletionSource<VirtualPianoImportResult>(TaskCreationOptions.RunContinuationsAsynchronously);
            CancellationToken manualToken = CancellationToken.None;
            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) =>
            { manualToken = token; return manualGate.Task; }));
            CatalogUi3180Fixture.More(form, "catalog.selection.library");
            int beforeManual = Count(calls, sync);
            query.Text = "manual first"; Field<Button>(form, "onlineSearchButton").PerformClick();
            check(manualToken.CanBeCanceled && !manualToken.IsCancellationRequested
                && Field<bool>(form, "onlineAutomaticPending") && Count(calls, sync) == beforeManual,
                "manual Find queues behind a song download without canceling that download or losing the request");
            query.Text = "manual latest";
            var enter = new KeyEventArgs(Keys.Enter);
            typeof(Control).GetMethod("OnKeyDown", BindingFlags.Instance | BindingFlags.NonPublic).Invoke(query, new object[] { enter });
            PumpMessages(550);
            check(enter.SuppressKeyPress && !manualToken.IsCancellationRequested && Count(calls, sync) == beforeManual
                && Field<bool>(form, "onlineAutomaticPending"),
                "Enter follows the Find handler and replaces the waiting search without opening a competing transport");
            manualGate.SetResult(Music()); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            Wait(() => !Field<bool>(form, "onlineCatalogLoading") && list.Items.Count == 1
                && list.Items[0].Text.Contains("search=manual%20latest"), "manual search after independent song download");
            check(Count(calls, sync) == beforeManual + 1 && !Field<bool>(form, "onlineAutomaticPending")
                && !manualToken.IsCancellationRequested && query.Text == "manual latest"
                && serializer.Serialize(Autoplayer.CaptureDocument()) == beforeDocument && draft.Text == "[",
                "the latest explicit search runs exactly once with automatic search off and preserves Studio and the completed download");

            list.Items[0].Selected = true;
            var cancelFindGate = new TaskCompletionSource<VirtualPianoImportResult>(TaskCreationOptions.RunContinuationsAsynchronously);
            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) => cancelFindGate.Task));
            CatalogUi3180Fixture.More(form, "catalog.selection.library");
            query.Text = "canceled manual search"; Field<Button>(form, "onlineSearchButton").PerformClick();
            int beforeCancelFind = Count(calls, sync);
            Field<Button>(form, "onlineCancel").PerformClick();
            cancelFindGate.SetResult(Music()); Pump(Field<Task>(form, "onlineCatalogReadTask")); PumpMessages(550);
            check(!Field<bool>(form, "onlineAutomaticPending") && Count(calls, sync) == beforeCancelFind,
                "explicit catalog Cancel also removes a queued manual Find so completion cannot restart it");
            Set(form, "onlineAutomaticEnabled", true);

            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) =>
                Task.FromException<VirtualPianoImportResult>(new IOException("authored source failure"))));
            CatalogUi3180Fixture.More(form, "catalog.selection.library"); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            check(library.Entries.Length == beforeAdd + 1 && Field<string>(form, "onlineFullStatus").Contains("authored source failure")
                && Field<Button>(form, "onlineAddToPlaylist").Enabled && draft.Text == "[" && tabs.SelectedTab == catalog,
                "failed direct catalog addition reports the source error, preserves data and enables a new attempt");
            check(Field<Label>(form, "onlineStatus").Text.Length < 220
                && !Field<Label>(form, "onlineStatus").Text.Contains("authored source failure")
                && VisibleRecovery3180(form),
                "catalog addition failure keeps its complete diagnostic behind Details and offers visible recovery beside a short summary");

            var workspace = Field<PlaylistWorkspace>(form, "playlistWorkspace");
            string targetA = workspace.Create("Download target A", new string[0]);
            string targetB = workspace.Create("Download target B", new string[0]);
            SelectCollection(form, targetA);
            var targetGate = new TaskCompletionSource<VirtualPianoImportResult>(TaskCreationOptions.RunContinuationsAsynchronously);
            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) => targetGate.Task));
            CatalogUi3180Fixture.More(form, "catalog.selection.library");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); SelectCollection(form, targetB);
            targetGate.SetResult(Music()); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            check(workspace.Snapshot.Collections.Single(c => c.Id == targetA).EntryIds.Contains(added.Id)
                && !workspace.Snapshot.Collections.Single(c => c.Id == targetB).EntryIds.Contains(added.Id)
                && workspace.ActiveCollectionId == targetB && draft.Text == "["
                && serializer.Serialize(Autoplayer.CaptureDocument()) == beforeDocument,
                "a delayed direct catalog addition keeps its original collection after the user switches views and preserves the Studio draft");

            string deletedTarget = workspace.Create("Deleted download target", new string[0]);
            SelectCollection(form, deletedTarget); tabs.SelectedTab = catalog;
            Wait(() => Field<CancellationTokenSource>(form, "onlineCatalogReadCancellation") == null
                && !Field<bool>(form, "onlineCatalogLoading"), "catalog ready after target change");
            list.Items[0].Selected = true;
            var deletedGate = new TaskCompletionSource<VirtualPianoImportResult>(TaskCreationOptions.RunContinuationsAsynchronously);
            Set(form, "onlinePlaylistImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) => deletedGate.Task));
            string[] beforeDeletedIds = library.Entries.Select(entry => entry.Id).ToArray();
            CatalogUi3180Fixture.More(form, "catalog.selection.library");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            workspace.Delete(deletedTarget); SelectCollection(form, targetB);
            var longerMusic = Music(); longerMusic.DurationMs = longerMusic.TimedNotes[0].DurationMs = 500;
            longerMusic.MidiEvents[1].TimeMs = 500;
            deletedGate.SetResult(longerMusic); Pump(Field<Task>(form, "onlineCatalogReadTask"));
            var savedWithoutCollection = library.Entries.SingleOrDefault(entry => !beforeDeletedIds.Contains(entry.Id));
            check(savedWithoutCollection != null && File.Exists(library.ResolvePath(savedWithoutCollection))
                && !workspace.Snapshot.Collections.Single(c => c.Id == targetB).EntryIds.Contains(savedWithoutCollection.Id)
                && Field<Label>(form, "onlineStatus").Text.Contains("Подборка назначения удалена")
                && Field<Label>(form, "onlineStatus").Text.Contains("Все композиции") && draft.Text == "["
                && serializer.Serialize(Autoplayer.CaptureDocument()) == beforeDocument,
                "deleting a download target preserves the completed song in the library, reports the missing collection and does not redirect it or replace Studio");
        }
        finally
        {
            pending?.TrySetCanceled();
            if (form != null)
            {
                Set(form, "onlineAutomaticEnabled", false);
                try { Field<CancellationTokenSource>(form, "onlineCatalogReadCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                try { Pump(Field<Task>(form, "onlineCatalogReadTask")); } catch (OperationCanceledException) { }
                try { Field<CancellationTokenSource>(form, "importCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                try { Pump(Field<Task>(form, "importTask")); } catch (OperationCanceledException) { }
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
                form.Hide(); form.Dispose();
            }
            original?.Dispose(); fake?.Dispose();
            Autoplayer.RestoreDocument(document);
            foreach (var entry in saved) entry.Key.SetValue(settings, entry.Value, null);
            VirtualPianoImporter.BrowserHtmlFetcher = binding;
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile);
            try { if (Directory.Exists(profile)) Directory.Delete(profile, true); } catch (IOException) { }
        }
    }

    private static bool VisibleRecovery3180(GraphicalUserInterface form)
    {
        var menu = CatalogUi3180Fixture.OpenMore(form);
        try { return CatalogUi3180Fixture.ShowItem(menu, "catalog.status").Enabled
            && CatalogUi3180Fixture.ShowItem(menu, "catalog.recovery.saved").Enabled; }
        finally { menu.Close(); }
    }

    private static int[] VisibleSortOptionPixels3180(GraphicalUserInterface form)
    {
        var menu = CatalogUi3180Fixture.OpenMore(form);
        try
        {
            var first = CatalogUi3180Fixture.ShowItem(menu, "catalog.loaded.order.0");
            var popup = (ToolStripDropDown)first.Owner; popup.Refresh(); Application.DoEvents();
            CatalogUi3180Fixture.RecordPopup(popup, "sort-" + form.ClientSize.Width + "x" + form.ClientSize.Height
                + "-" + StudioTheme.TextScalePercent);
            var result = new int[5];
            using (var bitmap = new Bitmap(popup.Width, popup.Height))
            {
                using (var graphics = Graphics.FromImage(bitmap))
                    graphics.CopyFromScreen(popup.Location, Point.Empty, bitmap.Size);
                float scale = StudioTheme.DpiScale(popup);
                for (int index = 0; index < result.Length; index++)
                {
                    var item = CatalogUi3180Fixture.Item(menu, "catalog.loaded.order." + index);
                    Rectangle text = Rectangle.Intersect(new Rectangle(item.Bounds.Left + (int)Math.Round(40 * scale), item.Bounds.Top + 2,
                        Math.Max(1, item.Width - (int)Math.Round(68 * scale)), item.Height - 4), new Rectangle(Point.Empty, bitmap.Size));
                    for (int y = text.Top; y < text.Bottom; y++) for (int x = text.Left; x < text.Right; x++)
                    { Color color = bitmap.GetPixel(x, y); if (color.R >= 150 && color.G >= 150 && color.B >= 150) result[index]++; }
                }
            }
            return result;
        }
        finally { menu.Close(); Application.DoEvents(); }
    }

    private static int VisibleCardTextPixels3180(GraphicalUserInterface form)
    {
        var cards = Field<StudioCatalogCards3180>(form, "onlineCards3180");
        var source = Field<CatalogSongListView>(form, "onlineSongs");
        CatalogUi3180Fixture.Reach(cards); form.Refresh(); Application.DoEvents();
        Rectangle card = cards.GetCardBounds3180(source.VisibleTopItem3180.Index);
        Rectangle visible = Rectangle.Intersect(card, cards.ClientRectangle);
        Rectangle screen = cards.RectangleToScreen(visible);
        for (Control parent = cards.Parent; parent != null; parent = parent.Parent)
            screen = Rectangle.Intersect(screen, parent.RectangleToScreen(parent.ClientRectangle));
        if (screen.Width < 4 || screen.Height < cards.Font.Height * 2) return 0;
        int count = 0;
        using (var bitmap = new Bitmap(screen.Width, screen.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(screen.Location, Point.Empty, bitmap.Size);
            for (int y = 3; y < bitmap.Height - 3; y++) for (int x = 6; x < bitmap.Width - 6; x++)
            { Color color = bitmap.GetPixel(x, y); if (color.R >= 150 && color.G >= 150 && color.B >= 150) count++; }
        }
        string evidence = Environment.GetEnvironmentVariable("PIANINO_CATALOG_HEADER_EVIDENCE");
        if (!string.IsNullOrWhiteSpace(evidence))
        {
            Directory.CreateDirectory(evidence);
            using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
            {
                using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, bitmap.Size);
                bitmap.Save(Path.Combine(evidence, "catalog-" + form.ClientSize.Width + "x" + form.ClientSize.Height + ".png"), System.Drawing.Imaging.ImageFormat.Png);
            }
        }
        return count;
    }

    private static VirtualPianoImportResult Music()
    {
        return new VirtualPianoImportResult {
            Title = "Authored direct playlist fixture", SourceUrl = "https://onlinesequencer.net/1", DurationMs = 250,
            TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { StartMs = 0, DurationMs = 250, MidiNoteNumber = 60, Character = 't', Velocity = 100 } },
            MidiEvents = new List<TimedMidiEvent> {
                new TimedMidiEvent { TimeMs = 0, Status = 0x90, Data1 = 60, Data2 = 100 },
                new TimedMidiEvent { TimeMs = 250, Status = 0x80, Data1 = 60, Data2 = 0 }
            }
        };
    }
    private static int Count(List<Uri> calls, object sync) { lock (sync) return calls.Count; }
    private static void SelectCollection(GraphicalUserInterface form, string id)
    {
        Call(form, "RefreshCollectionChoices");
        var choice = Field<ComboBox>(form, "playlistCollectionChoice");
        choice.SelectedItem = choice.Items.OfType<PlaylistCollection>().Single(collection => collection.Id == id);
        Pump(Field<Task>(form, "playlistViewChangeTask"));
    }
    private static HttpResponseMessage Response(string html) { return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(html) }; }
    private static string Catalog(string title, bool second)
    {
        string one = "<div class='sequence-card'><div class='sequence-title'><a href='/1'>" + WebUtility.HtmlEncode(title) + "</a></div>"
            + "<div title='Notes'>123</div><div title='Plays'>456</div><div title='Duration'>1:23</div></div>";
        string two = "<div class='sequence-card'><div class='sequence-title'><a href='/2'>Second unique</a></div>"
            + "<div title='Notes'>234</div><div title='Plays'>567</div><div title='Duration'>2:34</div></div>";
        return "<div class='sequences-list'>" + one + (second ? two : "<a class='page-next' href='?page=2'>Next</a>") + "</div>";
    }
    private static void Pump(Task task) { if (task == null) return; Wait(() => task.IsCompleted, "async operation"); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> done, string label)
    {
        var watch = Stopwatch.StartNew();
        while (!done()) { if (watch.Elapsed.TotalSeconds > 15) throw new TimeoutException(label); Application.DoEvents(); Thread.Sleep(1); }
        Application.DoEvents();
    }
    private static void PumpMessages(int milliseconds)
    { var watch = Stopwatch.StartNew(); while (watch.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(1); } }
    private static T Field<T>(object target, string name)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
        var field = target.GetType().GetField(name, flags);
        return (T)(field != null ? field.GetValue(target) : target.GetType().GetProperty(name, flags).GetValue(target, null));
    }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args) { return target.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(target, args); }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> handler;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> handler) { this.handler = handler; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token) { return handler(request, token); }
    }
}
