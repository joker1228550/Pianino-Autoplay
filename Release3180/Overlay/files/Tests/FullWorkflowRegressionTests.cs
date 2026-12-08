using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

/// <summary>
/// Integration flows added for 3.6. Exercises the ready browser-session route,
/// cancel/cache boundaries and browser import -> preview -> import continuity.
/// No live website, native WebView2, audio driver or external keyboard is used.
/// </summary>
internal static class FullWorkflowRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        SongDocument savedDocument = Autoplayer.CaptureDocument();
        IKeyboardSink savedSink = Autoplayer.KeyboardSink;
        bool savedAutoTune = Autoplayer.AutoTuneKeyboard, savedLoop = Autoplayer.Loop;
        KeyboardPlaybackMode savedMode = Autoplayer.KeyboardMode;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0)
            .ToDictionary(p => p, p => p.GetValue(settings, null));
        var oldBrowserBinding = VirtualPianoImporter.BrowserHtmlFetcher;
        var keyboard = new RecordingKeyboard();
        var gates = new List<TaskCompletionSource<string>>();
        var browserGates = new List<TaskCompletionSource<OnlineBrowserSelection>>();
        string prefix = "Pianino 3.6 authored workflow " + Guid.NewGuid().ToString("N");
        string[] titles = { prefix + " A", prefix + " B", prefix + " C" };
        foreach (string title in titles) CoverCache(title, true);
        settings.DraftNotation = ""; settings.StartHotkey = "F2"; settings.StopHotkey = "F3";
        Autoplayer.KeyboardSink = keyboard;
        GraphicalUserInterface form = null;
        OnlineSequencerWebClient originalClient = null, forbiddenClient = null;
        int unexpectedHttp = 0;
        try
        {
            form = new GraphicalUserInterface();
            Set(form, "onlineAutomaticEnabled", false);
            Field<IDisposable>(form, "gkh").Dispose();
            form.Show(); Application.DoEvents();
            Autoplayer.RestoreDocument(new SongDocument { Notes = "123" }); form.UpdateEverything();
            var tabs = Field<TabControl>(form, "tabControl1");
            var catalogTab = Field<TabPage>(form, "MidiFilesTabPage");
            tabs.SelectedTab = catalogTab; Application.DoEvents();
            originalClient = Field<OnlineSequencerWebClient>(form, "onlineClient");
            forbiddenClient = new OnlineSequencerWebClient(new Handler((request, token) =>
            {
                unexpectedHttp++;
                return Task.FromException<HttpResponseMessage>(new InvalidOperationException("Ready browser session unexpectedly fell back to HTTP."));
            }));
            Set(form, "onlineClient", forbiddenClient);
            Set(form, "onlineCatalogSessionReady", new Func<bool>(() => true));
            Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((uri, token) =>
                Task.FromException<OnlineBrowserSelection>(new InvalidOperationException("Automatic catalog paging unexpectedly asked for manual selection."))));
            CheckCatalogContinuity(form, gates, check);
            CheckImportPreviewContinuity(form, titles, browserGates, check);
            check(unexpectedHttp == 0 && keyboard.Calls == 0 && Autoplayer.OutputRoute == PlaybackOutputRoute.Keyboard,
                "all 3.6 integrated workflows use neither redundant HTTP, external keyboard injection nor a MIDI output route");
        }
        finally
        {
            foreach (var gate in gates) gate.TrySetCanceled();
            foreach (var gate in browserGates) gate.TrySetCanceled();
            if (form != null)
            {
                try { Field<CancellationTokenSource>(form, "importCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                try { Pump(Field<Task>(form, "importTask")); } catch (OperationCanceledException) { }
                try { Pump((Task)Call(form, "StopManagedPlaybackAsync")); } catch (OperationCanceledException) { }
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                try { Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); } catch (ObjectDisposedException) { }
                form.Hide(); form.Dispose();
            }
            originalClient?.Dispose(); forbiddenClient?.Dispose();
            Autoplayer.RestoreDocument(savedDocument); Autoplayer.KeyboardSink = savedSink;
            Autoplayer.AutoTuneKeyboard = savedAutoTune; Autoplayer.KeyboardMode = savedMode; Autoplayer.Loop = savedLoop;
            foreach (var entry in savedSettings) entry.Key.SetValue(settings, entry.Value, null);
            VirtualPianoImporter.BrowserHtmlFetcher = oldBrowserBinding;
            foreach (string title in titles) CoverCache(title, false);
        }
    }

    private static void CheckCatalogContinuity(GraphicalUserInterface form, List<TaskCompletionSource<string>> gates, Action<bool, string> check)
    {
        var query = Field<TextBox>(form, "onlineSearch");
        var list = Field<ListView>(form, "onlineSongs");
        var cancel = Field<Button>(form, "onlineCancel");
        query.Text = "workflow A";
        string before = Fingerprint(Autoplayer.CaptureDocument());
        int calls = 0;
        CancellationToken firstToken = CancellationToken.None;
        var late = Gate<string>(); gates.Add(late);
        Set(form, "onlineCatalogFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
        { calls++; firstToken = token; return late.Task; }));
        Task canceled = (Task)Call(form, "LoadOnlineCatalogAsync", 1);
        check(calls == 1 && cancel.Enabled && query.Enabled && !Field<Button>(form, "onlineNext").Enabled,
            "ready browser-session catalog request keeps search editable and provides cancellation");
        cancel.PerformClick();
        check(firstToken.IsCancellationRequested && !canceled.IsCompleted && !(bool)Call(form, "IsDocumentBusy")
            && Fingerprint(Autoplayer.CaptureDocument()) == before,
            "cancel marks the pending read-only browser request before late HTML is accepted, without locking or changing the document");
        late.SetResult(Catalog("Canceled response", 1001, 0)); Pump(canceled);
        check(list.Items.Count == 0 && Fingerprint(Autoplayer.CaptureDocument()) == before && query.Enabled
            && Field<Label>(form, "onlineStatus").Text.Contains("отменена"),
            "late browser HTML after cancel cannot populate catalog, change the song or leave controls locked");

        var requested = new List<Uri>();
        Set(form, "onlineCatalogFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
        {
            calls++; requested.Add(uri);
            bool secondPage = uri.Query.Contains("page=2");
            return Task.FromResult(Catalog(secondPage ? "Page two" : "Fresh response " + calls, secondPage ? 1002 : 1001, secondPage ? 20 : 1234));
        }));
        Pump((Task)Call(form, "LoadOnlineCatalogAsync", 1));
        check(calls == 2 && list.Items.Count == 1 && list.Items[0].Text == "Fresh response 2"
            && Digits(list.Items[0].SubItems[3].Text) == "1234" && Digits(list.Items[0].SubItems[4].Text) == "5678"
            && list.Items[0].SubItems[2].Text == "2:34",
            "cancelled browser response is not cached; the next request receives fresh duration, notes and plays");
        Pump((Task)Call(form, "LoadOnlineCatalogAsync", 1));
        check(calls == 2 && list.Items[0].Text == "Fresh response 2",
            "revisiting a ready catalog page uses its bounded cache without another browser confirmation");
        Field<Button>(form, "onlineSearchButton").PerformClick();
        // Catalog reading has its own lifetime since it no longer locks the
        // document import pipeline. Await the actual read and its outer page
        // finalizer; the unrelated, already-completed importTask proves nothing.
        Pump(Field<Task>(form, "onlineCatalogReadTask"));
        WaitFor(() => !Field<bool>(form, "onlineCatalogLoading"), "explicit Find catalog refresh");
        check(calls == 3 && list.Items[0].Text == "Fresh response 3",
            "Find explicitly refreshes the current query instead of trapping the user in cached metadata");
        Pump((Task)Call(form, "LoadOnlineCatalogAsync", 2));
        check(calls == 4 && Field<int>(form, "onlinePage") == 2 && list.Items[0].Text == "Page two",
            "next page keeps the same ready browser route and applies its own page result");
        Pump((Task)Call(form, "LoadOnlineCatalogAsync", 1));
        check(calls == 4 && list.Items[0].Text == "Fresh response 3" && Field<int>(form, "onlinePage") == 1,
            "back navigation restores the cached first page without loading or confirming it again");
        query.Text = "workflow B";
        Pump((Task)Call(form, "LoadOnlineCatalogAsync", 1));
        check(calls == 5 && requested.Last().Query.Contains("workflow%20B") && list.Items[0].Text == "Fresh response 5",
            "a different search query has a separate cache key and cannot reuse the previous search page");

        var stale = Gate<string>(); gates.Add(stale);
        Set(form, "onlineCatalogFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
        { calls++; return stale.Task; }));
        query.Text = "workflow C";
        Task oldQuery = (Task)Call(form, "LoadOnlineCatalogAsync", 1);
        query.Text = "workflow D";
        stale.SetResult(Catalog("Superseded browser response", 1003, 80)); Pump(oldQuery);
        check(query.Text == "workflow D" && list.Items[0].Text == "Fresh response 5" && !Field<Button>(form, "onlineNext").Enabled
            && Fingerprint(Autoplayer.CaptureDocument()) == before,
            "a superseded browser-page completion cannot reset the new query, visible records, pagination or score");
    }

    private static void CheckImportPreviewContinuity(GraphicalUserInterface form, string[] titles,
        List<TaskCompletionSource<OnlineBrowserSelection>> gates, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        var catalog = Field<TabPage>(form, "MidiFilesTabPage");
        var studio = Field<TabPage>(form, "MainTabPage");
        var monitor = Field<TabPage>(form, "PianoOnlineTabPage");
        var append = Field<CheckBox>(form, "onlineAppend");
        append.Checked = false;
        Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((uri, token) =>
            Task.FromResult(Selection(titles[0]))));
        Pump((Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/sequences")));
        check(Autoplayer.CaptureDocument().TimedNotes.Count == 2 && tabs.SelectedTab == studio
            && Field<NotationEditor>(form, "NoteTextBox").ReadOnly && !(bool)Call(form, "IsAnythingPlaying"),
            "explicit browser song selection opens a protected two-note document in Studio without autoplay");

        tabs.SelectedTab = catalog; append.Checked = true;
        var pending = Gate<OnlineBrowserSelection>(); gates.Add(pending);
        int selections = 0;
        Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((uri, token) =>
        { selections++; return pending.Task; }));
        Task first = (Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/123"));
        Task repeated = (Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/123"));
        check(selections == 1 && repeated.IsCompleted && !append.Enabled && Autoplayer.CaptureDocument().TimedNotes.Count == 2,
            "a repeated browser command while append is pending cannot create a second import");
        pending.SetResult(Selection(titles[1])); Pump(first);
        SongDocument appended = Autoplayer.CaptureDocument();
        check(appended.TimedNotes.Count == 4 && appended.MidiEvents.Count(e => (e.Status & 0xF0) == 0x90 && e.Data2 > 0) == 4 && !(bool)Call(form, "IsAnythingPlaying"),
            "browser append commits the selected party exactly once and retains both MIDI parties");

        var preview = new ControlledPreview(); int previewStarts = 0;
        form.PreviewSessionFactory = () => { previewStarts++; return preview; };
        NeonUiTestRoutes3180.Navigate(form, 7);
        NeonUiTestRoutes3180.LocalAutomatic(form);
        var start = NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180");
        var stop = NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180");
        IntPtr gameTarget = Field<IntPtr>(form, "selectedKeyboardTarget");
        check(tabs.SelectedTab == monitor && NeonUiTestRoutes3180.FullyVisible(start) && start.Enabled
            && NeonUiTestRoutes3180.FullyVisible(stop) && !stop.Enabled,
            "3180 the imported MIDI document reaches the visible shared Preview transport through its actual Local/Automatic controls");
        start.PerformClick();
        WaitFor(() => preview.Started, "preview after catalog import");
        Task playing = Field<Task>(form, "localPreviewTask");
        var owner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
        check(previewStarts == 1 && preview.Document.Document.TimedNotes.Count == 4 && tabs.SelectedTab == monitor
            && owner != null && ReferenceEquals(preview, Field<ILocalPreviewSession>(form, "localPreviewSession"))
            && form.NeonPlaybackOrigin3180 == 7 && Field<IntPtr>(form, "selectedKeyboardTarget") == gameTarget,
            "the catalog-append result becomes the full local preview while the monitor stays open");
        string before = Fingerprint(Autoplayer.CaptureDocument());
        Pump((Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/123")));
        check(selections == 1 && Fingerprint(Autoplayer.CaptureDocument()) == before && !playing.IsCompleted
            && previewStarts == 1 && ReferenceEquals(owner, Field<CancellationTokenSource>(form, "localPreviewCancellation"))
            && ReferenceEquals(preview, Field<ILocalPreviewSession>(form, "localPreviewSession")),
            "an import command cannot replace the document while its preview is active");
        stop.PerformClick(); Pump(playing);
        check(preview.Canceled && preview.Disposed && !(bool)Call(form, "IsDocumentBusy")
            && Fingerprint(Autoplayer.CaptureDocument()) == before && Field<NotationEditor>(form, "NoteTextBox").ReadOnly
            && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null
            && Field<IntPtr>(form, "selectedKeyboardTarget") == gameTarget && !stop.Enabled && start.Enabled,
            "stopping preview releases its session and keeps the exact appended MIDI document protected");

        tabs.SelectedTab = catalog; append.Checked = false;
        Set(form, "onlineBrowserFetcher", new Func<Uri, CancellationToken, Task<OnlineBrowserSelection>>((uri, token) =>
            Task.FromResult(Selection(titles[2]))));
        Pump((Task)Call(form, "BrowseOnlineAddressAsync", new Uri("https://onlinesequencer.net/123")));
        check(Autoplayer.CaptureDocument().TimedNotes.Count == 2 && tabs.SelectedTab == studio && previewStarts == 1
            && !(bool)Call(form, "IsAnythingPlaying"),
            "after preview stop a new browser import replaces the song normally and does not restart audio");
    }

    private sealed class ControlledPreview : ILocalPreviewSession
    {
        private readonly TaskCompletionSource<object> finished = Gate<object>();
        private CancellationTokenRegistration cancellation;
        internal PreparedSongDocument Document;
        internal bool Started, Canceled, Disposed;
        public double PositionMs { get; private set; }
        public double DurationMs { get { return 2000; } }
        public int CurrentSongIndex { get { return 0; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new[] { 60 }; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken token)
        {
            Document = prepared; Started = true;
            cancellation = token.Register(() => { Canceled = true; finished.TrySetCanceled(); });
            return finished.Task;
        }
        public void Dispose() { Disposed = true; cancellation.Dispose(); }
    }
    private sealed class RecordingKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action) { this.action = action; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) { return action(request, cancellationToken); }
    }
    private static string Digits(string value) { return new string(value.Where(char.IsDigit).ToArray()); }
    private static string Catalog(string title, int id, int notes)
    {
        return "<div class='sequences-list'><div class='sequence-card'><div class='sequence-title'><a href='/" + id + "'>" + title
            + "</a></div><div class='sequence-author'>by <a href='/members/4'>Authored fixture</a></div>"
            + "<div title='Duration'>2:34</div><div title='Notes'>" + notes + "</div><div title='Plays'>5,678</div></div>"
            + "<a class='page-next' href='?page=2'>Next</a></div>";
    }
    private static OnlineBrowserSelection Selection(string title)
    { return new OnlineBrowserSelection { Address = new Uri("https://onlinesequencer.net/123"), Title = title, Sequence = Fixture() }; }
    private static byte[] Fixture() { return Join(Message(1, new byte[] { 8, 120 }), Note(48, 0, 1), Note(52, 4, 2)); }
    private static byte[] Note(byte pitch, float time, float length)
    { return Message(2, Join(new byte[] { 8, pitch, 21 }, BitConverter.GetBytes(time), new byte[] { 29 }, BitConverter.GetBytes(length), new byte[] { 45 }, BitConverter.GetBytes(1f))); }
    private static byte[] Message(int field, byte[] value) { return Join(new byte[] { (byte)((field << 3) | 2), (byte)value.Length }, value); }
    private static byte[] Join(params byte[][] parts)
    { using (var stream = new MemoryStream()) { foreach (byte[] part in parts) stream.Write(part, 0, part.Length); return stream.ToArray(); } }
    private static TaskCompletionSource<T> Gate<T>() { return new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously); }
    private static void CoverCache(string title, bool add)
    {
        string key = title.ToUpperInvariant() + "\n";
        typeof(AlbumArtClient).GetMethod(add ? "StoreCache" : "RemoveCache", BindingFlags.NonPublic | BindingFlags.Static)
            .Invoke(null, add ? new object[] { key, null } : new object[] { key });
    }
    private static string Fingerprint(SongDocument value) { return new JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024 }.Serialize(value); }
    private static void Pump(Task task) { if (task == null) return; WaitFor(() => task.IsCompleted, "UI workflow"); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void WaitFor(Func<bool> ready, string label)
    {
        Stopwatch watch = Stopwatch.StartNew();
        while (!ready()) { if (watch.Elapsed.TotalSeconds > 15) throw new TimeoutException(label); Application.DoEvents(); Thread.Sleep(1); }
    }
    private static object Call(object value, string name, params object[] args)
    {
        try { return value.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(value, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(value); }
    private static void Set(object value, string name, object data) { value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, data); }
}
