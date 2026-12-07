using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

/// <summary>Real WinForms integration tests using local authored music and a recording HTTP handler.</summary>
public static class OnlineCatalogGuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        string previousOutput = settings.OutputChoice, previousRoute = settings.LastExternalOutputRoute,
            previousPort = settings.MidiOutputDeviceName, previousMode = settings.KeyboardMode,
            previousDraft = settings.DraftNotation;
        SongDocument previousDocument = Autoplayer.CaptureDocument();
        KeyboardPlaybackMode previousKeyboardMode = Autoplayer.KeyboardMode;
        IKeyboardSink previousSink = Autoplayer.KeyboardSink;
        var previousBrowser = VirtualPianoImporter.BrowserHtmlFetcher;
        var keyboard = new NeverPlayKeyboard();
        string directory = Path.Combine(Path.GetTempPath(), "PianinoCatalogGui_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        string title = "Pianino authored GUI fixture " + Guid.NewGuid().ToString("N");
        string file = Path.Combine(directory, title + ".sequence");
        string badFile = Path.Combine(directory, "broken.sequence");
        File.WriteAllBytes(file, Fixture()); File.WriteAllBytes(badFile, new byte[] { 0x12, 0x40, 0x08 });
        // Resolve this test title's optional cover request from an explicit empty local cache entry.
        // No web lookup, audio playback, keyboard injection or WebView2 initialization is permitted.
        string cacheKey = title.ToUpperInvariant() + "\n";
        typeof(AlbumArtClient).GetMethod("StoreCache", BindingFlags.NonPublic | BindingFlags.Static)
            .Invoke(null, new object[] { cacheKey, null });
        settings.DraftNotation = ""; settings.KeyboardMode = "PreserveTempo";
        Autoplayer.KeyboardSink = keyboard;
        GraphicalUserInterface form = null;
        OnlineSequencerWebClient originalClient = null;
        OnlineSequencerWebClient fakeClient = null;
        bool browserCallbackRemoved = false;
        try
        {
            form = new GraphicalUserInterface(); SetField(form, "onlineAutomaticEnabled", false); form.Show(); Application.DoEvents();
            var tabs = Field<TabControl>(form, "tabControl1");
            TabPage page = Field<TabPage>(form, "MidiFilesTabPage"); tabs.SelectedTab = page; Application.DoEvents();
            ComboBox sort = Field<ComboBox>(form, "onlineSort"), period = Field<ComboBox>(form, "onlinePeriod"), filter = Field<ComboBox>(form, "onlineFilter");
            var list = Field<ListView>(form, "onlineSongs");
            var query = Field<TextBox>(form, "onlineSearch");
            var previous = Field<Button>(form, "onlinePrevious"); var next = Field<Button>(form, "onlineNext");
            Button cancel = Field<Button>(form, "onlineCancel");
            check(sort.Items.Count == 5 && period.Items.Count == 4 && filter.Items.Count == 3
                && period.SelectedIndex == 3 && filter.SelectedIndex == 2 && list.Columns.Count == 5,
                "Online catalog exposes five sorts, four periods, three filters and metadata columns");
            check(!previous.Enabled && !next.Enabled && !Field<Button>(form, "onlineLoad").Enabled,
                "Online catalog starts without stale pages or an enabled empty selection");
            var url = Field<TextBox>(form, "onlineUrl");
            check(url.Text.Length == 0 && !Field<Button>(form, "onlineUrlLoad").Enabled && !Field<Button>(form, "onlineRetry").Enabled
                && !cancel.Enabled && Field<Label>(form, "onlineEmpty").Visible,
                "catalog starts with an empty URL, useful discovery help and no misleading active import or cancel");
            CatalogUi3180Fixture.Import(form); CatalogUi3180Fixture.Reach(url);
            check(NeonUiTestRoutes3180.FullyVisible(url), "the actual catalog Import command exposes the editable URL field");
            url.Text = "https://onlinesequencer.net/";
            check(Field<Button>(form, "onlineUrlLoad").Enabled && Field<Button>(form, "onlineUrlLoad").Text == "Открыть каталог",
                "a site home URL offers a catalog action instead of pretending to be a playable composition");
            url.Text = "https://other.example/123";
            check(!Field<Button>(form, "onlineUrlLoad").Enabled, "unrelated URL input cannot start an import");
            url.Text = "onlinesequencer.net/123";
            check(Field<Button>(form, "onlineUrlLoad").Enabled && Field<Label>(form, "onlineUrlHint").Text.Contains("готова"),
                "a valid composition link enables a ready-to-load state");
            url.Clear(); CatalogUi3180Fixture.Back(form);
            check(Field<object>(Field<object>(form, "websiteSession"), "active") == null
                && VirtualPianoImporter.BrowserHtmlFetcher != null,
                "website browser is bound to this form but remains uninitialized until requested");

            originalClient = Field<OnlineSequencerWebClient>(form, "onlineClient");
            var reply = new TaskCompletionSource<HttpResponseMessage>(TaskCreationOptions.RunContinuationsAsynchronously);
            fakeClient = new OnlineSequencerWebClient(new Handler((request, token) => reply.Task));
            SetField(form, "onlineClient", fakeClient);
            Task requestTask = (Task)Call(form, "LoadOnlineCatalogAsync", 1);
            check(query.Enabled && sort.Enabled && list.Enabled && Field<TextBox>(form, "onlineUrl").Enabled
                && Field<CheckBox>(form, "onlineAppend").Enabled && cancel.Enabled && !Field<bool>(form, "importBusy"),
                "catalog page reads leave browsing and Studio input independent while allowing cancellation");
            reply.SetResult(Response(CatalogHtml())); Pump(requestTask);
            check(list.Items.Count == 2 && list.Items[0].Text == "A & B" && list.Items[0].SubItems[1].Text == "Author"
                && next.Enabled && !previous.Enabled && query.Enabled,
                "catalog response fills the real native list and enables the valid next page");
            check(list.Items[0].SubItems[2].Text == "1:00" && list.Items[0].SubItems[3].Text == "20"
                && list.Items[0].SubItems[4].Text == "3",
                "parsed duration, notes and plays reach the canonical model used by cards, details and numeric sorting");
            CheckMetadataPresentation(form, list, check);
            list.Items[0].Selected = true; Application.DoEvents();
            check(Field<Button>(form, "onlineLoad").Enabled, "a real selected catalog row enables opening in Studio");

            SetField(form, "onlinePage", 2); SetField(form, "onlineHasMore", true); Call(form, "SetOnlineBusy", false);
            query.Text = "new query";
            check(Field<int>(form, "onlinePage") == 1 && !Field<bool>(form, "onlineHasMore") && !previous.Enabled && !next.Enabled,
                "editing search invalidates pagination rather than requesting another query's page two");
            foreach (ComboBox choice in new[] { sort, period, filter })
            {
                SetField(form, "onlinePage", 3); SetField(form, "onlineHasMore", true); Call(form, "SetOnlineBusy", false);
                choice.SelectedIndex = (choice.SelectedIndex + 1) % choice.Items.Count;
                check(Field<int>(form, "onlinePage") == 1 && !next.Enabled && !previous.Enabled,
                    "changing " + (choice == sort ? "sort" : choice == period ? "period" : "filter") + " resets catalog pagination");
            }
            SetField(form, "importBusy", true); Call(form, "SetDocumentBusyControls");
            check(!Field<Button>(form, "onlineSearchButton").Enabled && !Field<Button>(form, "onlineUrlLoad").Enabled
                && !Field<Button>(form, "onlineOpenFile").Enabled && !Field<Button>(form, "onlineBrowser").Enabled
                && !query.Enabled && !list.Enabled && !cancel.Enabled,
                "global busy state disables catalog mutations and does not offer cancellation without a live token");
            SetField(form, "importBusy", false); Call(form, "SetDocumentBusyControls");
            check(query.Enabled && list.Enabled && Field<Button>(form, "onlineOpenFile").Enabled,
                "catalog controls recover after the global operation ends");

            // The file route exercises the actual background parser and transactional GUI import.
            Pump((Task)Call(form, "ImportSequenceFileAsync", file, false));
            SongDocument imported = Autoplayer.CaptureDocument();
            check(tabs.SelectedTab == Field<TabPage>(form, "MainTabPage") && Autoplayer.IsTimedSong
                && Field<NotationEditor>(form, "NoteTextBox").ReadOnly && Field<NotationEditor>(form, "NoteTextBox").TextLength > 0,
                "opening a local sequence commits a protected timed document and selects Studio");
            check(imported.MidiEvents.Count == 4 && imported.TimedNotes.Count == 2
                && imported.MidiEvents[0].TimeMs == 0 && imported.MidiEvents[2].TimeMs == 500
                && imported.NormalDelayMs == imported.TimingReferenceNormalMs,
                "sequence file import preserves all authored events and starts at 100 percent tempo");
            check(keyboard.Calls == 0 && Field<Task>(form, "playbackTask").IsCompleted && !(bool)Call(form, "IsAnythingPlaying")
                && Autoplayer.OutputRoute == PlaybackOutputRoute.Keyboard,
                "opening a sequence does not autoplay, inject keys or select a MIDI output port");

            // A real browser result uses the same transactional import, without another HTTP attempt.
            int browserImports = 0;
            SetField(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((address, token) =>
            {
                browserImports++; return Task.FromResult(new OnlineBrowserSelection { Address = new Uri("https://onlinesequencer.net/123"), Title = title, Sequence = Fixture() });
            }));
            tabs.SelectedTab = page;
            Pump((Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/sequences")));
            imported = Autoplayer.CaptureDocument();
            check(browserImports == 1 && tabs.SelectedTab == Field<TabPage>(form, "MainTabPage") && imported.MidiEvents.Count == 4
                && imported.TimedNotes.Count == 2 && keyboard.Calls == 0,
                "a composition chosen in the visible-browser route opens Studio without HTTP retry or autoplay");

            string beforeError = Fingerprint(imported); tabs.SelectedTab = page;
            Pump((Task)Call(form, "ImportSequenceFileAsync", badFile, false));
            check(Fingerprint(Autoplayer.CaptureDocument()) == beforeError && tabs.SelectedTab == page
                && Field<Label>(form, "onlineStatus").Text.Contains("Не удалось загрузить"),
                "malformed local sequence reports an error without replacing the current composition");

            var gate = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
            CancellationToken requestToken = CancellationToken.None;
            Func<CancellationToken, Task> importAction = async token =>
            { requestToken = token; await gate.Task; token.ThrowIfCancellationRequested(); throw new InvalidOperationException("Canceled import unexpectedly continued"); };
            Action<string, bool> status = (message, error) => Call(form, "SetOnlineStatus", message, error);
            Task cancelTask = (Task)Call(form, "RunImportActionAsync", importAction, status);
            cancel.PerformClick(); gate.SetResult(0); Pump(cancelTask);
            check(requestToken.IsCancellationRequested && Fingerprint(Autoplayer.CaptureDocument()) == beforeError
                && Field<Label>(form, "onlineStatus").Text.Contains("отменена") && query.Enabled,
                "native catalog Cancel cancels the active import and preserves its previous document");

            fakeClient.Dispose(); int attempts = 0;
            fakeClient = new OnlineSequencerWebClient(new Handler((request, token) => ++attempts == 1
                ? Task.FromException<HttpResponseMessage>(new HttpRequestException("Authored connection reset"))
                : Task.FromResult(Response(CatalogHtml()))));
            SetField(form, "onlineClient", fakeClient);
            Pump((Task)Call(form, "LoadOnlineCatalogAsync", 1));
            check(attempts == 2 && !Field<Button>(form, "onlineRetry").Enabled && Field<Button>(form, "onlineBrowser").Enabled
                && Fingerprint(Autoplayer.CaptureDocument()) == beforeError && list.Items.Count == 2,
                "a transient network failure automatically retries once and preserves the Studio composition");
            check(attempts == 2 && list.Items.Count == 2 && !Field<Button>(form, "onlineRetry").Enabled && !cancel.Enabled,
                "a successful automatic retry leaves no redundant retry or cancellation action");
            Pump((Task)Call(form, "ImportOnlineUrlAsync", "https://onlinesequencer.net/", null));
            check(list.Items.Count == 2 && Field<Label>(form, "onlineStatus").Text.Contains("На странице") && attempts == 3
                && Fingerprint(Autoplayer.CaptureDocument()) == beforeError,
                "pasting the site home loads a public catalog without the old specific-composition error");

            SetField(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((address, token) => Task.FromResult(
                new OnlineBrowserSelection { Address = new Uri("https://onlinesequencer.net/sequences?search=browser&sort=5&date=2&type=3&page=3"), Html = CatalogHtml(3) })));
            Pump((Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/sequences")));
            check(query.Text == "browser" && sort.SelectedIndex == 4 && period.SelectedIndex == 1 && filter.SelectedIndex == 2
                && Field<int>(form, "onlinePage") == 3 && previous.Enabled && next.Enabled && list.Items.Count == 2,
                "a catalog returned from normal website discovery restores its actual filters and page");

            string fullStatus = "Не удалось загрузить: Online Sequencer не ответил за 15 секунд. Нажмите «Повторить» или «Через браузер». Текущая композиция сохранена.";
            foreach (int width in new[] { 1024, 1180 })
            {
                form.Width = width; form.Height = 740; Call(form, "SetOnlineStatus", fullStatus, true); Application.DoEvents();
                string expectedFullStatus = Field<string>(form, "onlineFullStatus");
                Label message = Field<Label>(form, "onlineStatus");
                var actions = CatalogUi3180Fixture.OpenMore(form);
                bool refreshReachable = CatalogUi3180Fixture.Item(actions, "catalog.reload").Enabled;
                actions.Close();
                bool opened = false, complete = false;
                // Exercise the actual visible action. Its modal loop is closed
                // by a UI timer after inspecting the real dialog contents.
                using (var inspect = new System.Windows.Forms.Timer { Interval = 50 })
                {
                    inspect.Tick += (sender, args) =>
                    {
                        Form dialog = Application.OpenForms.Cast<Form>().FirstOrDefault(candidate => candidate != form && candidate.Modal);
                        if (dialog == null) return;
                        opened = true; var text = dialog.Controls.OfType<TextBox>().SingleOrDefault();
                        complete = text != null && text.Visible && text.Multiline && text.ReadOnly && text.ScrollBars == ScrollBars.Vertical
                            && text.Text == expectedFullStatus && text.Text.StartsWith(fullStatus, StringComparison.Ordinal)
                            && dialog.ClientRectangle.Contains(text.Bounds);
                        inspect.Stop(); dialog.Close();
                    };
                    inspect.Start(); CatalogUi3180Fixture.More(form, "catalog.status"); inspect.Stop();
                }
                CatalogUi3180Fixture.Reach(message);
                bool footerFits = opened && complete && message.AutoEllipsis && refreshReachable
                    && NeonUiTestRoutes3180.FullyVisible(message);
                if (!footerFits) Console.WriteLine("CATALOG DETAILS DIAGNOSTIC width=" + width + " opened=" + opened
                    + " complete=" + complete + " ellipsis=" + message.AutoEllipsis + " reload=" + refreshReachable
                    + " status=" + message.RectangleToScreen(message.ClientRectangle));
                check(footerFits,
                    "catalog exposes the complete recovery text through its actual status menu and reachable reload at width " + width);
            }

            fakeClient.Dispose();
            var staleReply = new TaskCompletionSource<HttpResponseMessage>(TaskCreationOptions.RunContinuationsAsynchronously);
            fakeClient = new OnlineSequencerWebClient(new Handler((request, token) => staleReply.Task));
            SetField(form, "onlineClient", fakeClient);
            string firstTitle = list.Items[0].Text;
            Task staleTask = (Task)Call(form, "LoadOnlineCatalogAsync", 1);
            // Simulate a programmatic selection change while the asynchronous response is pending.
            query.Text = "superseded query";
            staleReply.SetResult(Response(CatalogHtml().Replace("A &amp; B", "Stale result"))); Pump(staleTask);
            check(list.Items.Count == 2 && list.Items[0].Text == firstTitle && !next.Enabled,
                "a superseded catalog response cannot overwrite the visible result or pagination");

            // A malformed manual draft must block replacement, not unrelated catalog discovery.
            Call(form, "ToggleManualNotation");
            Pump(Field<Task>(form, "importTask"));
            var draft = Field<NotationEditor>(form, "NoteTextBox"); draft.Text = "["; Call(form, "MakeSong");
            string manualDocument = Fingerprint(Autoplayer.CaptureDocument());
            fakeClient.Dispose(); int readOnlyRequests = 0;
            fakeClient = new OnlineSequencerWebClient(new Handler((request, token) =>
            { readOnlyRequests++; return Task.FromResult(Response(CatalogHtml())); }));
            SetField(form, "onlineClient", fakeClient);
            Pump((Task)Call(form, "LoadOnlineCatalogAsync", 1));
            check(Field<bool>(form, "editorHasError") && draft.Text == "[" && readOnlyRequests == 1 && list.Items.Count == 2
                && Fingerprint(Autoplayer.CaptureDocument()) == manualDocument && Field<Label>(form, "onlineStatus").Text.Contains("На странице"),
                "an invalid manual draft does not block read-only Online discovery or change the draft and composition");
            string discoveryStatus = Field<Label>(form, "onlineStatus").Text;
            Pump((Task)Call(form, "ImportOnlineUrlAsync", "https://onlinesequencer.net/123", title));
            check(readOnlyRequests == 1 && draft.Text == "[" && Fingerprint(Autoplayer.CaptureDocument()) == manualDocument
                && Field<Label>(form, "onlineStatus").Text != discoveryStatus
                && Field<Label>(form, "onlineStatus").ForeColor == StudioTheme.Error,
                "a music import with an invalid manual draft is blocked with a visible catalog error and no request");
            check(keyboard.Calls == 0, "all catalog success/error/cancel scenarios remain free of key injection");
        }
        finally
        {
            if (form != null)
            {
                if (originalClient != null) SetField(form, "onlineClient", originalClient);
                if (fakeClient != null) fakeClient.Dispose();
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                form.Hide(); form.Dispose();
            }
            Autoplayer.RestoreDocument(previousDocument); Autoplayer.KeyboardMode = previousKeyboardMode; Autoplayer.KeyboardSink = previousSink;
            settings.OutputChoice = previousOutput; settings.LastExternalOutputRoute = previousRoute; settings.MidiOutputDeviceName = previousPort;
            settings.KeyboardMode = previousMode; settings.DraftNotation = previousDraft;
            typeof(AlbumArtClient).GetMethod("RemoveCache", BindingFlags.NonPublic | BindingFlags.Static).Invoke(null, new object[] { cacheKey });
            try { Directory.Delete(directory, true); } catch (IOException) { }
            browserCallbackRemoved = VirtualPianoImporter.BrowserHtmlFetcher == null;
            VirtualPianoImporter.BrowserHtmlFetcher = previousBrowser;
        }
        check(browserCallbackRemoved, "disposing the form removes its browser callback");
    }

    private static void Pump(Task task)
    {
        var timer = Stopwatch.StartNew();
        while (!task.IsCompleted)
        {
            if (timer.Elapsed > TimeSpan.FromSeconds(15)) throw new TimeoutException("GUI test operation failed to complete.");
            Application.DoEvents(); Thread.Sleep(1);
        }
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
    private static string Fingerprint(SongDocument document) { return new JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024 }.Serialize(document); }
    private static object Call(object value, string name, params object[] arguments)
    {
        try { return value.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(value, arguments); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(value); }
    private static void SetField(object value, string name, object field) { value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, field); }
    private static IEnumerable<Control> Descendants(Control root)
    { foreach (Control child in root.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
    private static HttpResponseMessage Response(string html) { return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(html) }; }
    private static void CheckMetadataPresentation(GraphicalUserInterface form, ListView list, Action<bool, string> check)
    {
        var query = (OnlineSequencerCatalogQuery)Call(form, "CurrentOnlineQuery", 1);
        var page = new OnlineSequencerCatalogPage { Page = 1 };
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 900, Title = "Unknown", Author = "Fixture" });
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 902, Title = "Known", Author = "Fixture", Duration = "1:23", Notes = 23, Plays = 45 });
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 901, Title = "Zero", Author = "Fixture", Duration = "0:00", Notes = 0, Plays = 0 });
        Call(form, "ApplyOnlineCatalogPage", page, query);
        check(list.Items[0].SubItems[2].Text == "—" && list.Items[0].SubItems[3].Text == "—" && list.Items[0].SubItems[4].Text == "—"
            && list.Items[2].SubItems[2].Text == "0:00" && list.Items[2].SubItems[3].Text == "0" && list.Items[2].SubItems[4].Text == "0",
            "missing catalog metadata is displayed as a dash while real numeric zero remains visible");
        CatalogUi3180Fixture.More(form, "catalog.loaded.order.3");
        check(list.Items[0].Text == "Zero" && list.Items[1].Text == "Known" && list.Items[2].Text == "Unknown",
            "ascending note sort uses real numbers and places missing metadata last");
        CatalogUi3180Fixture.More(form, "catalog.loaded.order.3");
        check(list.Items[0].Text == "Known" && list.Items[1].Text == "Zero" && list.Items[2].Text == "Unknown",
            "descending note sort also keeps unknown values below real zero");
        CatalogUi3180Fixture.More(form, "catalog.loaded.order.2");
        check(list.Items[0].Text == "Zero" && list.Items[1].Text == "Known" && list.Items[2].Text == "Unknown",
            "duration sorting handles zero length separately from a missing duration");
        Call(form, "ApplyOnlineCatalogPage", OnlineSequencerCatalog.Parse(CatalogHtml(), 1), query);
        check(list.ListViewItemSorter == null && list.Items[0].Text == "A & B" && list.Items[1].Text == "Second",
            "a new server page resets local header sorting and preserves the site's requested result order");
    }

    private static string CatalogHtml(int page = 1)
    {
        return "<div class='sequences-list'><div class='sequence-card'><div class='sequence-title'><a href='/123'>A &amp; B</a></div>"
            + "<div class='sequence-author'>by <a href='/members/4'>Author</a></div><div title='Duration'>1:00</div><div title='Notes'>20</div><div title='Plays'>3</div></div>"
            + "<div class='sequence-card'><div class='sequence-title'><a href='/124'>Second</a></div><div class='sequence-author'>by <a href='/members/5'>Other</a></div>"
            + "<div title='Duration'>2:00</div><div title='Notes'>1,000</div><div title='Plays'>5</div></div><a class='page-next' href='?page="
            + (page + 1) + "'>Next</a></div>";
    }
    private static byte[] Fixture()
    {
        // Authored two-note source: BPM120; C4 at column0 length1; E4 at column4 length2.
        return Join(Message(1, new byte[] { 8, 120 }), Note(48, 0, 1), Note(52, 4, 2));
    }
    private static byte[] Note(byte pitch, float time, float length)
    { return Message(2, Join(new byte[] { 8, pitch, 21 }, BitConverter.GetBytes(time), new byte[] { 29 }, BitConverter.GetBytes(length), new byte[] { 45 }, BitConverter.GetBytes(1f))); }
    private static byte[] Message(int field, byte[] value)
    { return Join(new byte[] { (byte)((field << 3) | 2), (byte)value.Length }, value); }
    private static byte[] Join(params byte[][] parts)
    { using (var stream = new MemoryStream()) { foreach (byte[] part in parts) stream.Write(part, 0, part.Length); return stream.ToArray(); } }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action) { this.action = action; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) { return action(request, cancellationToken); }
    }
    private sealed class NeverPlayKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Catalog GUI must not play automatically."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
}
