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

internal static class CollectionCatalog38GuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-collection-catalog-ui38-" + Guid.NewGuid().ToString("N"));
        string profile = Path.Combine(root, "profile"), legacy = Path.Combine(root, "empty-legacy"); Directory.CreateDirectory(legacy);
        var library = new PlaylistLibrary(profile, legacy);
        var a = library.AddDocument(new SongDocument { Notes = "123" }, "A fixture", "", "Ноты", null, CancellationToken.None);
        var b = library.AddDocument(new SongDocument { Notes = "456", NormalDelayMs = 300 }, "B fixture", "", "Ноты", null, CancellationToken.None);
        var c = library.AddDocument(new SongDocument { Notes = "789", NormalDelayMs = 150 }, "C fixture", "", "Ноты", null, CancellationToken.None);
        var workspace = new PlaylistWorkspace(profile); string named = workspace.Create("Моя подборка", new[] { b.Id, c.Id });
        var startupSession = new PlaylistSessionState { Revision = 5, SelectedId = b.Id, OpenedId = a.Id, PositionMs = 1234 };
        workspace.QueueNext(c.Id); workspace.SaveSession(startupSession);
        var query = new OnlineSequencerCatalogQuery { Search = "offline fixture", Sort = 2, Period = 4, Filter = 3, Page = 1 };
        var page = new OnlineSequencerCatalogPage { Page = 1, HasMore = true };
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 42, Title = "Local fixture", Author = "Fixture", Duration = "0:01", Notes = 1, Plays = 20 });
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        var storageField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object oldStorage = storageField.GetValue(null);
        var oldDocument = Autoplayer.CaptureDocument(); var oldSink = Autoplayer.KeyboardSink; var oldFocus = Autoplayer.FocusValidator; var sink = new NoInput();
        bool oldLoop = Autoplayer.Loop, oldAutoTune = Autoplayer.AutoTuneKeyboard; var oldKeyboardMode = Autoplayer.KeyboardMode;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        bool oldPersistence = GraphicalUserInterface.CatalogPersistenceDefault; GraphicalUserInterface.CatalogPersistenceDefault = true;
        GraphicalUserInterface form = null; OnlineSequencerWebClient oldClient = null, fakeClient = null;
        TaskCompletionSource<string> prefetchGate = null;
        try
        {
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", profile);
            // The application keeps disposable catalog pages/songs separately
            // from the durable view state. Seed the actual selected cache path,
            // with all of its files confined to this fixture's temporary root.
            storageField.SetValue(null, WorkspaceStorage.Resolve(Path.Combine(root, "application"), Path.Combine(root, "local-data")));
            var cache = new OnlineCatalogDiskStore(Path.Combine(profile, "catalog"), cacheDirectory: WorkspaceStorage.Current.CatalogCache);
            cache.StorePage(query, page, CancellationToken.None);
            cache.SaveView(new CatalogViewState { QueryUrl = query.Url, FirstPage = 1, SelectedId = 42, TopId = 42, Column = 0, Descending = true });
            cache.StoreSong(new Uri("https://onlinesequencer.net/42"), Music(), CancellationToken.None);
            settings.DraftNotation = ""; Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = sink;
            form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose();
            Set(form, "onlineAutomaticEnabled", false); form.onlinePrefetchEnabled = false;
            form.Show(); Application.DoEvents(); Pump(Field<Task>(form, "onlineRestoreTask"));
            var rows = Field<ListBox>(form, "PlaylistSongsListBox"); var choice = Field<ComboBox>(form, "playlistCollectionChoice");
            check(rows.Items.Count == 2 && ((PlaylistCollection)choice.SelectedItem).Id == named && rows.SelectedItem.ToString().Contains("B fixture"),
                "Studio restores the named collection and stable selected song without opening or playing it");
            var collectionMenu = NeonUiTestRoutes3180.OpenLibraryMenu(form);
            var namedCommands = Enumerable.Range(28, 11).Select(form.NeonPreservedCommand3180).ToArray();
            check(collectionMenu.Visible && namedCommands.All(item => item != null && item.Owner != null && item.Available)
                && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonCollection3180")),
                "named collections are reachable through the actual library menu with all create/rename/membership commands retained");
            collectionMenu.Close();
            Call(form, "RemoveSelectedPlaylistEntry"); Pump(Field<Task>(form, "importTask"));
            check(rows.Items.Count == 1 && Field<PlaylistLibrary>(form, "playlistLibrary").Find(b.Id) != null,
                "removing a row while a named collection is selected changes only membership and retains its owned song");
            NeonUiTestRoutes3180.ClickPreservedCommand(form, 5); Pump(Field<Task>(form, "importTask"));
            check(rows.Items.Count == 2 && new PlaylistWorkspace(profile).Snapshot.Collections.Single().EntryIds.SequenceEqual(new[] { b.Id, c.Id }),
                "the real Undo action restores named collection membership independently from library deletion undo");
            choice.SelectedIndex = 0; Pump(Field<Task>(form, "playlistViewChangeTask"));
            check(rows.Items.Count == 3 && new PlaylistWorkspace(profile).Snapshot.ActiveCollectionId == "",
                "changing the real collection selector shows the full library and persists the new active collection");
            Call(form, "SelectPlaylistId", b.Id); Pump((Task)Call(form, "QueueSelectedSongAsync"));
            check(new PlaylistWorkspace(profile).Snapshot.Queue.SequenceEqual(new[] { b.Id, c.Id })
                && ((string)Call(form, "PlaylistRowState", library.Find(b.Id))) == "Следующая" && sink.Calls == 0,
                "play-next action persists temporary order, displays a distinct row state and sends no input");
            Pump((Task)Call(form, "OpenSelectedPlaylistEntryAsync"));
            check(Autoplayer.CurrentNotation == "456" && Autoplayer.CaptureDocument().NormalDelayMs == 300,
                "opening a collection song restores its own tempo independently of other songs");
            form.PlaylistPositionProvider = () => 3210;
            Pump(form.FlushPlaylistSessionAsync());
            var saved = new PlaylistWorkspace(profile).Snapshot.Session;
            check(saved.OpenedId == b.Id && saved.SelectedId == b.Id && saved.PositionMs == 3210 && saved.Revision > 5,
                "session flush stores current stable IDs and musical position before shutdown");
            double restoredPosition = -1; form.PlaylistPositionRestorer = value => restoredPosition = value;
            Pump((Task)Call(form, "RestorePlaylistSessionAsync"));
            check(Autoplayer.CurrentNotation == "456" && restoredPosition == 3210 && sink.Calls == 0,
                "the session recovery action uses the latest flushed song and position instead of an obsolete startup snapshot");
            Pump((Task)Call(form, "RestorePlaylistSessionAsync", startupSession));
            check(Autoplayer.CurrentNotation == "123" && restoredPosition == 1234 && sink.Calls == 0,
                "an explicitly captured startup recovery choice restores its own song and position without automatic keyboard playback");
            Capture(form, "studio-collections.png");

            var tabs = Field<TabControl>(form, "tabControl1"); tabs.SelectedTab = Field<TabPage>(form, "MidiFilesTabPage"); Application.DoEvents();
            var list = Field<ListView>(form, "onlineSongs");
            check(Field<TextBox>(form, "onlineSearch").Text == "offline fixture" && list.Items.Count == 1
                && list.SelectedItems.Count == 1 && ((OnlineSequencerCatalogItem)list.SelectedItems[0].Tag).Id == 42
                && Field<bool>(form, "onlineDescending") && Field<Label>(form, "onlineLocalState").Text == "Доступна локально",
                "catalog startup restores cached rows, query, stable selection, local sorting and offline availability");
            check(CatalogControlsFit(form), "catalog primary controls fit and real actions reveal the secondary menu and collapsed import strip");
            Size normalSize = form.Size; form.Size = form.MinimumSize; Application.DoEvents();
            check(CatalogControlsFit(form), "catalog actions remain reachable at the minimum supported window size");
            form.Size = normalSize; Application.DoEvents();
            var restoredPageQuery3163 = new OnlineSequencerCatalogQuery { Search = query.Search, Sort = query.Sort,
                Period = query.Period, Filter = query.Filter, Page = 2 };
            var restoredPage3163 = new OnlineSequencerCatalogPage { Page = 2, HasMore = true };
            restoredPage3163.Items.Add(page.Items[0]); // Deduplicate the boundary card shared by cached pages.
            for (int i = 43; i < 83; i++) restoredPage3163.Items.Add(new OnlineSequencerCatalogItem {
                Id = i, Title = "Cached fixture " + i, Author = "Fixture", Duration = "0:01", Notes = 1, Plays = i });
            Pump(form.FlushCatalogPersistenceAsync());
            var actualCache3163 = Field<OnlineCatalogDiskStore>(form, "onlineDiskCache");
            actualCache3163.StorePage(restoredPageQuery3163, restoredPage3163, CancellationToken.None);
            actualCache3163.SaveView(new CatalogViewState { QueryUrl = restoredPageQuery3163.Url, FirstPage = 1,
                SelectedId = 42, TopId = 42, Column = 0, Descending = true });
            var restoredSummaryCounts3163 = new List<int>();
            var pageLabel3163 = Field<Label>(form, "onlinePageLabel"); pageLabel3163.Text = "Восстановление проверочного каталога";
            EventHandler restoredSummary3163 = (sender, args) => restoredSummaryCounts3163.Add(list.Items.Count);
            pageLabel3163.TextChanged += restoredSummary3163;
            try { Pump((Task)Call(form, "RestoreOnlineViewAsync")); }
            finally { pageLabel3163.TextChanged -= restoredSummary3163; }
            check(list.Items.Count == 41 && restoredSummaryCounts3163.SequenceEqual(new[] { 41 })
                && list.SelectedItems.Count == 1 && ((OnlineSequencerCatalogItem)list.SelectedItems[0].Tag).Id == 42
                && ((OnlineSequencerCatalogItem)list.TopItem.Tag).Id == 42 && Field<bool>(form, "onlineDescending")
                && !Field<bool>(form, "onlineCatalogPresentationDeferred3163"),
                "3163 cached pages publish one complete summary, deduplicate rows, and restore sorting, selection and top position after the batch");
            // Return this added multi-page scenario to the original one-page
            // selected view before the independent refresh/prefetch workflow.
            Pump(form.FlushCatalogPersistenceAsync());
            actualCache3163.SaveView(new CatalogViewState { QueryUrl = query.Url, FirstPage = 1,
                SelectedId = 42, TopId = 42, Column = 0, Descending = true });
            Pump((Task)Call(form, "RestoreOnlineViewAsync"));
            Field<OnlineCatalogPageCache>(form, "onlineCatalogCache").Clear();
            oldClient = Field<OnlineSequencerWebClient>(form, "onlineClient"); int requests = 0;
            fakeClient = new OnlineSequencerWebClient(new Handler((request, token) =>
            { requests++; return Task.FromResult(new HttpResponseMessage(HttpStatusCode.NotFound) { Content = new StringContent("missing fixture") }); }));
            Set(form, "onlineClient", fakeClient);
            var localTask = (Task<VirtualPianoImportResult>)Call(form, "ImportOnlineCompositionAsync", new Uri("https://onlinesequencer.net/42"), "Local fixture", CancellationToken.None);
            Pump(localTask);
            check(localTask.Result.TimedNotes.Count == 1 && localTask.Result.MidiEvents.Count == 2 && requests == 0,
                "opening or previewing a downloaded composition can use the exact cached source without a web request");
            Pump((Task)Call(form, "LoadOnlineCatalogWithPolicyAsync", query, true));
            check(requests == 1 && list.Items.Count == 1 && list.Items[0].Text == "Local fixture"
                && Field<Label>(form, "onlineStatus").Text.Contains("сохранённая страница"),
                "a failed foreground refresh keeps a complete saved page visible and reports its age instead of clearing results");

            form.onlinePrefetchEnabled = true; int prefetches = 0; CancellationToken prefetchToken = CancellationToken.None;
            prefetchGate = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
            Set(form, "onlinePrefetchFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
            { prefetches++; prefetchToken = token; return prefetchGate.Task; }));
            var next = new OnlineSequencerCatalogQuery { Search = query.Search, Sort = query.Sort, Period = query.Period, Filter = query.Filter, Page = 2 };
            Task preparing = (Task)Call(form, "PrefetchOnlinePageAsync", next);
            Wait(() => prefetchToken.CanBeCanceled, "prefetch entered");
            check(!(bool)Call(form, "IsDocumentBusy") && Field<TextBox>(form, "onlineSearch").Enabled && list.Items.Count == 1,
                "next-page preparation runs independently of Studio busy state and leaves the visible page usable");
            prefetchGate.SetResult(Html(43, true)); Pump(preparing);
            OnlineSequencerCatalogPage warmed;
            check(prefetches == 1 && list.Items.Count == 1 && Field<OnlineCatalogPageCache>(form, "onlineCatalogCache").TryGet(next, out warmed)
                && warmed.Items.Single().Id == 43 && warmed.HasMore,
                "prefetch warms exactly one next page without changing visible rows or recursively crawling further pages");
            Set(form, "onlineAutomaticEnabled", true);
            Pump((Task)Call(form, "LoadNextOnlinePageAsync"));
            Set(form, "onlineAutomaticEnabled", false); Call(form, "CancelOnlinePrefetch");
            check(list.Items.Count == 2 && requests == 1 && list.SelectedItems.Count == 1 && ((OnlineSequencerCatalogItem)list.SelectedItems[0].Tag).Id == 42,
                "scroll continuation consumes the prefetched page without a second foreground request and preserves selection");
            Capture(form, "catalog-offline.png");
            prefetchGate = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously); prefetchToken = CancellationToken.None;
            var third = new OnlineSequencerCatalogQuery { Search = query.Search, Sort = query.Sort, Period = query.Period, Filter = query.Filter, Page = 3 };
            preparing = (Task)Call(form, "PrefetchOnlinePageAsync", third); Wait(() => prefetchToken.CanBeCanceled, "cancelable prefetch");
            Call(form, "CancelOnlineCatalogRequest", true); prefetchGate.SetResult(Html(44, false)); Pump(preparing);
            check(prefetchToken.IsCancellationRequested && !Field<OnlineCatalogPageCache>(form, "onlineCatalogCache").TryGet(third, out warmed)
                && list.Items.Count == 2 && sink.Calls == 0,
                "cancel rejects late prefetch data and never sends game input from catalog operations");
            Pump(form.FlushCatalogPersistenceAsync());
            var view = new OnlineCatalogDiskStore(Path.Combine(profile, "catalog")).ReadView();
            check(view != null && OnlineSequencerCatalog.ReadCatalogAddress(new Uri(view.QueryUrl)).Page == 2 && view.SelectedId == 42,
                "catalog shutdown persists the actually displayed page range and selected song");
            var actualLibrary = Field<PlaylistLibrary>(form, "playlistLibrary");
            var music = Music(); var owned = Autoplayer.BuildTimedSongDocument(new SongDocument(), music.TimedNotes, false, music.DurationMs, music.MidiEvents);
            actualLibrary.AddDocument(owned, "Owned local copy", music.SourceUrl, "Online Sequencer", null, CancellationToken.None);
            string downloadCopy = Path.Combine(actualCache3163.CacheDirectoryPath, "os-42.song.json");
            bool downloadExisted = File.Exists(downloadCopy); File.Delete(downloadCopy);
            localTask = (Task<VirtualPianoImportResult>)Call(form, "ImportOnlineCompositionAsync", new Uri(music.SourceUrl), music.Title, CancellationToken.None); Pump(localTask);
            check(downloadExisted && !File.Exists(downloadCopy) && localTask.Result.Title == "Owned local copy"
                && requests == 1 && localTask.Result.MidiEvents.Count == 2,
                "an owned playlist song remains available offline after its replaceable download-cache entry is evicted");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Application.DoEvents();
            var actualWorkspace = Field<PlaylistWorkspace>(form, "playlistWorkspace"); actualWorkspace.ClearQueue(); actualWorkspace.SetSkipUnavailable(true);
            actualLibrary.SetPlaybackOptions(PlaylistRepeatMode.All, false);
            var all = actualLibrary.Entries; var paths = all.Select(actualLibrary.ResolvePath).ToArray();
            foreach (string path in paths) File.Move(path, path + ".missing");
            bool stopped = false; int plays = 0; Autoplayer.FocusValidator = () => true; form.PlaylistTrackPlayer = token => { plays++; return Task.CompletedTask; };
            Set(form, "isPlaylistPlaying", true);
            try { Pump((Task)Call(form, "RunPlaylistAsync", paths, CancellationToken.None)); }
            catch (InvalidOperationException error) { stopped = error.Message.Contains("нет доступных"); }
            finally { foreach (string path in paths) File.Move(path + ".missing", path); Set(form, "isPlaylistPlaying", false); form.PlaylistTrackPlayer = null; Autoplayer.FocusValidator = oldFocus; }
            check(stopped && plays == 0 && sink.Calls == 0,
                "repeat-all with every file unavailable terminates with a clear error instead of looping or sending any keys");
        }
        finally
        {
            prefetchGate?.TrySetCanceled();
            if (form != null)
            {
                Set(form, "onlineAutomaticEnabled", false); form.onlinePrefetchEnabled = false;
                try { Field<CancellationTokenSource>(form, "importCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                try { Pump(Field<Task>(form, "importTask")); } catch (OperationCanceledException) { }
                Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
                Pump(form.FlushPlaylistSessionAsync()); Pump(form.FlushCatalogPersistenceAsync());
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); form.Hide(); form.Dispose();
            }
            fakeClient?.Dispose(); oldClient?.Dispose(); Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink; Autoplayer.FocusValidator = oldFocus;
            Autoplayer.Loop = oldLoop; Autoplayer.AutoTuneKeyboard = oldAutoTune; Autoplayer.KeyboardMode = oldKeyboardMode;
            foreach (var value in savedSettings) value.Key.SetValue(settings, value.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile); storageField.SetValue(null, oldStorage);
            GraphicalUserInterface.CatalogPersistenceDefault = oldPersistence; Directory.Delete(root, true);
        }
    }
    private static bool CatalogControlsFit(GraphicalUserInterface form)
    {
        var root = Field<Panel>(form, "onlineCompactRoot3180");
        Point previousScroll = root.AutoScrollPosition;
        bool fits = true;
        try
        {
            foreach (string name in new[] { "onlineSearch", "onlineSearchButton", "onlineCompactFilters3180", "onlineCompactMore3180", "onlineCards3180" })
            {
                Control control = Field<Control>(form, name);
                CatalogUi3180Fixture.Reach(control);
                bool visible = NeonUiTestRoutes3180.FullyVisible(control);
                fits &= visible;
                if (!visible) Console.WriteLine("CATALOG_COLLECTION_ROUTE " + name + " bounds=" + control.Bounds + " owner=" + control.Parent.Name);
            }
            var menu = CatalogUi3180Fixture.OpenMore(form);
            foreach (string name in new[] { "catalog.selection.library", "catalog.selection.metadata", "catalog.selection.refresh", "catalog.selection.workspace" })
                fits &= CatalogUi3180Fixture.ShowItem(menu, name).Available;
            menu.Close();
            CatalogUi3180Fixture.Import(form);
            foreach (string name in new[] { "onlineUrl", "onlineUrlLoad", "onlineOpenFile" })
            {
                Control control = Field<Control>(form, name); CatalogUi3180Fixture.Reach(control);
                fits &= NeonUiTestRoutes3180.FullyVisible(control);
            }
            CatalogUi3180Fixture.Back(form);
            fits &= !root.HorizontalScroll.Visible;
            return fits;
        }
        finally { root.AutoScrollPosition = new Point(-previousScroll.X, -previousScroll.Y); Application.DoEvents(); }
    }
    private static void Capture(Form form, string name)
    {
        string directory = Environment.GetEnvironmentVariable("PIANINO_COLLECTION_EVIDENCE"); if (string.IsNullOrEmpty(directory)) return;
        Directory.CreateDirectory(directory); form.Refresh(); Application.DoEvents();
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        { using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize); bitmap.Save(Path.Combine(directory, name), System.Drawing.Imaging.ImageFormat.Png); }
    }
    private static VirtualPianoImportResult Music()
    {
        char key; PianoKeyboardLayout.TryGetCharacter(60, out key);
        return new VirtualPianoImportResult { Title = "Local fixture", SourceUrl = "https://onlinesequencer.net/42", DurationMs = 1000,
            TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { StartMs = 0, DurationMs = 1000, Character = key, MidiNoteNumber = 60, Velocity = 100 } },
            MidiEvents = new List<TimedMidiEvent> { new TimedMidiEvent { TimeMs = 0, Status = 144, Data1 = 60, Data2 = 100 }, new TimedMidiEvent { TimeMs = 1000, Status = 128, Data1 = 60 } } };
    }
    private static string Html(int id, bool more)
    { return "<div class='sequences-list'><div class='sequence-card'><div class='sequence-title'><a href='/" + id + "'>Prefetched fixture</a></div><div title='Notes'>4</div><div title='Plays'>6</div><div title='Duration'>0:01</div></div>" + (more ? "<a class='page-next' href='?page=3'>Next</a>" : "") + "</div>"; }
    private static void Pump(Task task) { if (task == null) return; Wait(() => task.IsCompleted, "operation"); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> done, string label)
    { var timer = Stopwatch.StartNew(); while (!done()) { if (timer.Elapsed.TotalSeconds > 20) throw new TimeoutException(label); Application.DoEvents(); Thread.Sleep(1); } Application.DoEvents(); }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args)
    {
        var method = target.GetType().GetMethods(BindingFlags.Instance | BindingFlags.NonPublic)
            .Single(candidate => candidate.Name == name && candidate.GetParameters().Length == args.Length);
        try { return method.Invoke(target, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private sealed class NoInput : IKeyboardSink
    { internal int Calls; public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Collection test cannot send input."); } public void KeyUp(VirtualKeyCode key) { Calls++; } }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> handle;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> handle) { this.handle = handle; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token) { return handle(request, token); }
    }
}
