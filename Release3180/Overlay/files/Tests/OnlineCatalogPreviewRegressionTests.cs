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
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

/// <summary>
/// Exercises the catalog preview controls and their real asynchronous handlers.
/// HTTP and the audio-device boundary are controlled; no live site, audio driver,
/// native browser, MIDI port or external keyboard is used by this suite.
/// </summary>
internal static class OnlineCatalogPreviewRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        SongDocument oldDocument = Autoplayer.CaptureDocument();
        IKeyboardSink oldKeyboard = Autoplayer.KeyboardSink;
        IMidiSink oldMidi = Autoplayer.MidiSink;
        bool oldAutomatic = Autoplayer.AutoTuneKeyboard, oldLoop = Autoplayer.Loop;
        KeyboardPlaybackMode oldMode = Autoplayer.KeyboardMode;
        var oldBrowser = VirtualPianoImporter.BrowserHtmlFetcher;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var oldSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0)
            .ToDictionary(p => p, p => p.GetValue(settings, null));
        var keyboard = new NoKeyboard();
        var midi = new NoMidi();
        Autoplayer.KeyboardSink = keyboard; Autoplayer.MidiSink = midi;
        settings.DraftNotation = ""; settings.LastSongTitle = "";
        settings.StartHotkey = "F2"; settings.PauseHotkey = "F3"; settings.StopHotkey = "F4"; settings.PauseHotkeyMigrationVersion31710 = 1;
        try
        {
            using (var harness = new Harness())
            {
                CheckSuccessAndStops(harness, check);
                CheckPendingCancellation(harness, check);
                CheckFailures(harness, check);
                CheckConflictsAndDraft(harness, check);
            }
            using (var browsing = new Harness()) CheckBrowsingDuringPreview(browsing, check);
            CheckClosing(false, check);
            CheckClosing(true, check);
            CheckClosing(true, check, true);
            check(keyboard.Calls == 0 && midi.Calls == 0 && !Autoplayer.IsPlaying
                && Autoplayer.OutputRoute == PlaybackOutputRoute.Keyboard && Autoplayer.MidiOutputDeviceId == -1,
                "all catalog preview flows leave game keyboard and MIDI port output unused");
        }
        finally
        {
            Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldKeyboard; Autoplayer.MidiSink = oldMidi;
            Autoplayer.AutoTuneKeyboard = oldAutomatic; Autoplayer.Loop = oldLoop; Autoplayer.KeyboardMode = oldMode;
            foreach (var entry in oldSettings) entry.Key.SetValue(settings, entry.Value, null);
            VirtualPianoImporter.BrowserHtmlFetcher = oldBrowser;
        }
    }

    private static void CheckSuccessAndStops(Harness h, Action<bool, string> check)
    {
        GraphicalUserInterface form = h.Form;
        var requests = new List<Uri>();
        h.UseHttp((request, token) =>
        {
            lock (requests) requests.Add(request.RequestUri);
            return Task.FromResult(request.RequestUri.AbsolutePath == "/123"
                ? Response("<html><title>Selected fixture - Online Sequencer</title><script src='/app/api/get_proto.php?v=2&amp;id=123&amp;r=7'></script></html>")
                : new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(Sequence()) });
        });
        var baseline = new StudioState(form);
        h.Select(-1);
        Pump((Task)Call(form, "StartOnlinePreviewAsync"));
        check(!Field<Button>(form, "onlinePreviewButton").Enabled && requests.Count == 0 && h.Sessions.Count == 0,
            "catalog preview without a selected row makes no request and opens no audio session");
        h.Select(0);
        Field<CheckBox>(form, "onlineAppend").Checked = true;
        var cards = Field<StudioCatalogCards3180>(form, "onlineCards3180");
        var selectionMenu = CatalogUi3180Fixture.OpenMore(form);
        var audition = CatalogUi3180Fixture.ShowItem(selectionMenu, "catalog.selection.listen");
        check(cards.Visible && audition.Enabled && audition.Owner.Visible
            && NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180").Visible
            && !Field<Control>(form, "onlinePlayerBar312").Visible,
            "actual cards expose selected-song audition while one shared visible transport owns the current session");
        selectionMenu.Close();
        string selectedTitleAtStart = ((OnlineSequencerCatalogItem)h.List.SelectedItems[0].Tag).Title;
        h.ClickPreview();
        ControlledPreview first = h.WaitForSession(1);
        Task firstTask = Field<Task>(form, "localPreviewTask");
        SongDocument prepared = first.Document.Document;
        check(requests.Count == 2 && requests[0].AbsolutePath == "/123"
            && requests[1].AbsolutePath == "/app/api/get_proto.php" && requests[1].Query.Contains("id=123")
            && prepared.TimedNotes.Count == 2 && prepared.MidiEvents.Count == 4
            && prepared.MidiEvents[0].TimeMs == 0 && prepared.MidiEvents[1].TimeMs == 3000
            && prepared.MidiEvents[2].TimeMs == 4000 && prepared.DurationMs == 8000,
            "the actual catalog Preview click fetches the selected HTML and sequence and prepares its complete local audio timeline");
        check(h.Tabs.SelectedTab == h.Catalog && baseline.Same(form)
            && prepared.NormalDelayMs == prepared.TimingReferenceNormalMs
            && prepared.Mappings.Count == 0 && prepared.Delays.Count == 0 && !Autoplayer.IsPlaying,
            "catalog preview stays on its page at the source tempo and leaves Studio text, settings, title and playlist unchanged even with Append checked");
        check(!Field<Button>(form, "onlinePreviewButton").Enabled && Field<Button>(form, "onlinePreviewStop").Enabled
            && !Field<Button>(form, "onlineLoad").Enabled && !Field<Button>(form, "PlayButton").Enabled
            && !Field<Button>(form, "PianoOnlineStartButton").Enabled && h.List.Enabled,
            "catalog preview reserves its audio slot while allowing independent browsing and its Stop action");
        Pump((Task)Call(form, "StartOnlinePreviewAsync"));
        Pump((Task)Call(form, "StartLocalPreviewAsync"));
        Pump((Task)Call(form, "HandlePlayCommandAsync", IntPtr.Zero));
        check(requests.Count == 2 && h.Sessions.Count == 1 && !firstTask.IsCompleted
            && Field<CancellationTokenSource>(form, "playbackCancellation") == null,
            "repeated preview, monitor preview and Studio Play cannot start a second request or output session");

        first.PositionMs = 2000;
        first.CurrentSongIndex = 0; first.ActiveMidiNotes = new[] { 60 };
        Call(form, "UpdateLocalPreviewDisplay");
        check(Field<StudioSeekBar315>(form, "onlinePreviewProgress").Value == 250
            && Field<Label>(form, "onlinePreviewTime").Text == "0:02 / 0:08" && baseline.Same(form),
            "catalog audio position updates its own elapsed time and progress without touching the Studio document");
        var playingItem = (OnlineSequencerCatalogItem)h.List.Items[0].Tag;
        string previousTitle = playingItem.Title, capturedTitle = Field<Label>(form, "onlinePreviewTitle").Text;
        Call(form, "ApplyOnlineMetadataCard", playingItem, new SongMetadataRecord { Title = "Updated display metadata for the same source" });
        check(capturedTitle == selectedTitleAtStart && Field<Label>(form, "onlinePreviewTitle").Text == capturedTitle,
            "metadata refresh for the playing source preserves the captured title of the existing audio session");
        Call(form, "ApplyOnlineMetadataCard", playingItem, new SongMetadataRecord { Title = previousTitle });
        h.Select(1); Call(form, "UpdateLocalPreviewDisplay");
        check(h.Sessions.Count == 1 && !first.Canceled
            && Field<Label>(form, "onlinePreviewTitle").Text == selectedTitleAtStart
            && Field<int>(form, "onlinePreviewSongId") == playingItem.Id,
            "a programmatic selection change during audio keeps the captured playing title and cannot silently switch music");

        first.CompleteOnCancellation = false;
        CatalogUi3180Fixture.Stop(form);
        WaitFor(() => first.Canceled, "catalog Stop request");
        check(!first.Disposed && !firstTask.IsCompleted && !Field<Button>(form, "onlinePreviewButton").Enabled,
            "catalog Stop keeps new playback blocked until the audio session actually finishes cleanup");
        first.FinishCancellation(); Pump(firstTask);
        check(first.Disposed && !IsBusy(form) && Field<Button>(form, "onlinePreviewButton").Enabled
            && !Field<Button>(form, "onlinePreviewStop").Enabled && baseline.Same(form),
            "catalog Stop disposes the audio session and restores controls without importing or appending the previewed song");

        h.UseImporter((uri, title, token) => Task.FromResult(ImportResult()));
        h.Select(0); h.ClickPreview();
        ControlledPreview natural = h.WaitForSession(2);
        Task naturalTask = Field<Task>(form, "localPreviewTask");
        natural.Complete(); Pump(naturalTask);
        check(natural.Disposed && !IsBusy(form) && Field<StudioSeekBar315>(form, "onlinePreviewProgress").Value == 1000
            && Field<Label>(form, "onlinePreviewTime").Text == "0:08 / 0:08" && baseline.Same(form),
            "natural catalog preview completion shows the full duration, releases its session and preserves Studio");
        h.ClickPreview(); ControlledPreview restarted = h.WaitForSession(3);
        Task restartedTask = Field<Task>(form, "localPreviewTask");
        KeyEventArgs stop = PressStop(form); Application.DoEvents();
        WaitFor(() => restarted.Canceled, "shared catalog F4 cancellation");
        check(stop.Handled && restarted.Canceled && baseline.Same(form),
            "catalog preview restarts after natural completion and the shared F4 shortcut stops its actual current session");
        Pump(restartedTask);
        check(restarted.Canceled && restarted.Disposed && !IsBusy(form) && baseline.Same(form),
            "the catalog Stop button ends the restarted preview and preserves Studio");
    }

    private static void CheckBrowsingDuringPreview(Harness h, Action<bool, string> check)
    {
        var form = h.Form;
        var baseline = new StudioState(form);
        var pendingMusic = h.Gate(); CancellationToken audioToken = CancellationToken.None;
        h.UseImporter((uri, title, token) => { audioToken = token; return pendingMusic.Task; });
        string playingTitle = ((OnlineSequencerCatalogItem)h.List.Items[0].Tag).Title;
        h.Select(0); h.ClickPreview();
        WaitFor(() => audioToken.CanBeCanceled, "captured preview request");
        var previewTask = Field<Task>(form, "localPreviewTask");
        var query = new OnlineSequencerCatalogQuery { Search = "next", Sort = 1, Period = 4, Filter = 3, Page = 2 };
        var page = new OnlineSequencerCatalogPage { Page = 2, HasMore = true };
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 125, Title = "Next chosen song", Author = "Fixture" });
        Field<OnlineCatalogPageCache>(form, "onlineCatalogCache").Store(query, page);
        Pump((Task)Call(form, "LoadOnlineCatalogWithPolicyAsync", query, false)); h.Select(0);
        check(h.List.Enabled && Field<TextBox>(form, "onlineSearch").Enabled && !Field<bool>(form, "importBusy")
            && ((OnlineSequencerCatalogItem)h.List.SelectedItems[0].Tag).Id == 125
            && Field<Label>(form, "onlinePreviewTitle").Text == playingTitle && !audioToken.IsCancellationRequested
            && baseline.Same(form), "catalog page changes while preview downloads preserve its captured item and leave Studio untouched");
        pendingMusic.SetResult(ImportResult()); var audio = h.WaitForSession(1);
        check(Field<int>(form, "onlinePreviewSongId") == 123 && !audio.Canceled
            && Field<Label>(form, "onlinePreviewTitle").Text == playingTitle,
            "a late preview download plays exactly the explicitly requested song after later search and selection");
        var button = NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180"); var parent = button.Parent;
        form.Size = form.MinimumSize; Application.DoEvents(); form.Size = new Size(1280, 820); Application.DoEvents();
        check(parent == button.Parent && NeonUiTestRoutes3180.FullyVisible(button) && button.Enabled
            && !Field<Control>(form, "onlinePlayerBar312").Visible,
            "catalog current-session Stop stays in the single responsive transport across compact and expanded layouts");
        var volume = Field<TrackBar>(form, "onlinePreviewVolume"); volume.Value = 43;
        ToggleVisibleMute(form);
        bool muted = volume.Value == 0;
        ToggleVisibleMute(form);
        check(muted && volume.Value == 43 && NeonUiTestRoutes3180.FullyVisible(Field<Control>(form, "neonVolume3180"))
            && Field<StudioSeekBar315>(form, "neonVolume3180").Value == 43 && Math.Abs(audio.Volume - .43f) < .01f,
            "the shared visible volume menu mutes and restores the user's prior level in the actual catalog session");
        CatalogUi3180Fixture.Stop(form); Pump(previewTask);
    }

    private static void CheckPendingCancellation(Harness h, Action<bool, string> check)
    {
        GraphicalUserInterface form = h.Form;
        var baseline = new StudioState(form);
        foreach (string action in new[] { "onlineCancel", "sharedStop", "F4", "selection" })
        {
            var response = h.Gate();
            CancellationToken requested = CancellationToken.None;
            int requests = 0, sessions = h.Sessions.Count;
            h.Select(0);
            h.UseImporter((uri, title, token) => { requests++; requested = token; return response.Task; });
            h.ClickPreview();
            WaitFor(() => requests == 1, "pending catalog preview request");
            Task pending = Field<Task>(form, "localPreviewTask");
            Pump((Task)Call(form, "StartOnlinePreviewAsync"));
            if (action == "selection")
            {
                h.Select(1);
                check(!requested.IsCancellationRequested && !pending.IsCompleted && h.Sessions.Count == sessions,
                    "selecting another row during download retains the explicitly requested preview without starting the new selection");
                CatalogUi3180Fixture.Stop(form);
            }
            else if (action == "F4")
            {
                KeyEventArgs stop = PressStop(form); Application.DoEvents();
                WaitFor(() => requested.IsCancellationRequested, "shared F4 cancels pending preview");
                check(stop.Handled && requested.IsCancellationRequested && h.Sessions.Count == sessions && baseline.Same(form),
                    "F4 cancels the current catalog preparation owner without creating audio or replacing Studio");
            }
            else if (action == "sharedStop") CatalogUi3180Fixture.Stop(form);
            else Field<Button>(form, action).PerformClick();
            WaitFor(() => requested.IsCancellationRequested, "pending preview " + action);
            response.TrySetResult(ImportResult()); Pump(pending);
            check(requests == 1 && requested.IsCancellationRequested && h.Sessions.Count == sessions
                && !IsBusy(form) && baseline.Same(form) && h.Tabs.SelectedTab == h.Catalog,
                "pending preview " + action + " cancels once and a late successful response cannot create audio or replace Studio");
        }
    }

    private static void CheckFailures(Harness h, Action<bool, string> check)
    {
        GraphicalUserInterface form = h.Form;
        var baseline = new StudioState(form);
        h.Select(0);
        Set(form, "onlinePreviewImporter", h.DefaultImporter);
        int sessions = h.Sessions.Count, requests = 0, browserDownloads = 0;
        var originalDownload = Field<Func<Uri, CancellationToken, Task<byte[]>>>(form, "onlineSequenceDownloader");
        Set(form, "onlineSequenceDownloader", new Func<Uri, CancellationToken, Task<byte[]>>((uri, token) =>
        { browserDownloads++; return Task.FromException<byte[]>(new IOException("AUTHORED browser download failure")); }));
        h.UseHttp((request, token) =>
        {
            requests++;
            return Task.FromException<HttpResponseMessage>(new HttpRequestException("AUTHORED catalog preview network failure"));
        });
        h.ClickPreview(); Pump(Field<Task>(form, "localPreviewTask"));
        Set(form, "onlineSequenceDownloader", originalDownload);
        check(requests == 3 && browserDownloads == 1 && h.Sessions.Count == sessions && !IsBusy(form)
            && Field<string>(form, "onlineFullStatus").Contains("Не удалось подключиться к Online Sequencer")
            && Field<string>(form, "onlineFullStatus").Contains("AUTHORED browser download failure")
            && Field<Label>(form, "onlineStatus").ForeColor == StudioTheme.Error && baseline.Same(form),
            "three bounded HTTP attempts and one controlled browser fallback retain both errors, open no audio and preserve Studio");
        check(Field<Label>(form, "onlineStatus").Text.Length < 220
            && !Field<Label>(form, "onlineStatus").Text.Contains("AUTHORED")
            && RecoveryAvailable(form, "catalog.status", "catalog.recovery.saved", "catalog.recovery.site"),
            "a catalog preview download error shows a short reason with Details, saved compositions and normal site recovery");

        h.UseImporter((uri, title, token) => Task.FromResult(ImportResult()));
        form.PreviewSessionFactory = () => { throw new InvalidOperationException("AUTHORED preview device failure"); };
        h.ClickPreview(); Pump(Field<Task>(form, "localPreviewTask"));
        check(!IsBusy(form) && Field<Button>(form, "onlinePreviewButton").Enabled
            && Field<string>(form, "onlineFullStatus").Contains("AUTHORED preview device failure")
            && Field<Label>(form, "onlinePreviewTime").Text == "0:00 / —" && baseline.Same(form),
            "audio-device creation failure clears preparation state and allows retry without changing Studio");
        check(Field<Label>(form, "onlineStatus").Text.Length < 220
            && !Field<Label>(form, "onlineStatus").Text.Contains("AUTHORED")
            && RecoveryAvailable(form, "catalog.recovery.audio", "catalog.reload") && Field<Button>(form, "onlineRefresh").Enabled,
            "an actual preview device fault offers sound settings and retry while retaining the original diagnostic");
        h.UseAudioFactory(); h.ClickPreview();
        ControlledPreview failure = h.WaitForSession(sessions + 1);
        Task failed = Field<Task>(form, "localPreviewTask");
        failure.Fail("AUTHORED preview worker failure"); Pump(failed);
        check(failure.Disposed && !IsBusy(form) && Field<string>(form, "onlineFullStatus").Contains("AUTHORED preview worker failure")
            && Field<Label>(form, "onlineStatus").ForeColor == StudioTheme.Error && baseline.Same(form),
            "an asynchronous audio error is observed and disposes its session without a playback fallback");
        CatalogUi3180Fixture.More(form, "catalog.reload"); ControlledPreview retry = h.WaitForSession(sessions + 2);
        Task retried = Field<Task>(form, "localPreviewTask"); retry.Complete(); Pump(retried);
        check(retry.Disposed && Field<Button>(form, "onlinePreviewButton").Enabled && baseline.Same(form),
            "the visible catalog error Retry action starts preview again after an audio error instead of reloading the catalog page");
    }

    private static void CheckConflictsAndDraft(Harness h, Action<bool, string> check)
    {
        GraphicalUserInterface form = h.Form;
        int imports = 0;
        h.UseImporter((uri, title, token) => { imports++; return Task.FromResult(ImportResult()); });
        var baseline = new StudioState(form);
        h.Tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        int count = h.Sessions.Count;
        NeonUiTestRoutes3180.LocalAutomatic(form); NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").PerformClick();
        ControlledPreview monitor = h.WaitForSession(count + 1);
        Task monitorTask = Field<Task>(form, "localPreviewTask");
        h.Tabs.SelectedTab = h.Catalog;
        Pump((Task)Call(form, "StartOnlinePreviewAsync"));
        check(imports == 0 && h.Sessions.Count == count + 1 && !monitorTask.IsCompleted
            && !Field<Button>(form, "onlinePreviewButton").Enabled && baseline.Same(form),
            "an active monitor preview cannot be replaced by a catalog preview or a second audio session");
        Pump((Task)Call(form, "StopManagedPlaybackAsync")); Pump(monitorTask);

        // Reserve the real managed-playback guard as during the game's countdown.
        // No native foreground window or game input is needed to test this boundary.
        using (var countdown = new CancellationTokenSource())
        {
            Set(form, "playbackCancellation", countdown);
            Call(form, "SetDocumentBusyControls");
            try
            {
                Pump((Task)Call(form, "StartOnlinePreviewAsync"));
                check(imports == 0 && !Field<Button>(form, "onlinePreviewButton").Enabled && baseline.Same(form),
                    "the Studio playback reservation blocks catalog audio before any download begins");
            }
            finally { Set(form, "playbackCancellation", null); Call(form, "SetDocumentBusyControls"); }
        }

        Call(form, "ToggleManualNotation");
        Pump(Field<Task>(form, "importTask"));
        Field<NotationEditor>(form, "NoteTextBox").Text = "["; Call(form, "MakeSong");
        var draft = new StudioState(form);
        h.ClickPreview(); ControlledPreview unrelated = h.WaitForSession(count + 2);
        Task draftPreview = Field<Task>(form, "localPreviewTask");
        check(Field<bool>(form, "editorHasError") && imports == 1 && draft.Same(form)
            && h.Tabs.SelectedTab == h.Catalog && unrelated.Document.Document.TimedNotes.Count == 2,
            "an invalid manual Studio draft does not block independent catalog listening or get parsed, replaced or appended");
        unrelated.Complete(); Pump(draftPreview);
        check(Field<bool>(form, "editorHasError") && draft.Same(form),
            "finishing a catalog preview preserves the invalid draft text and its error state");
    }

    private static void CheckClosing(bool whileLoading, Action<bool, string> check, bool beforePreparation = false)
    {
        using (var h = new Harness())
        {
            GraphicalUserInterface form = h.Form;
            string sessionPath = (string)Call(form, "GetLastSessionPath");
            byte[] oldSession = File.Exists(sessionPath) ? File.ReadAllBytes(sessionPath) : null;
            byte[] oldBackup = File.Exists(sessionPath + ".bak") ? File.ReadAllBytes(sessionPath + ".bak") : null;
            var baseline = new StudioState(form);
            ControlledPreview audio = null;
            var result = h.Gate();
            CancellationToken requested = CancellationToken.None;
            h.UseImporter((uri, title, token) =>
            {
                requested = token;
                return whileLoading ? result.Task : Task.FromResult(ImportResult());
            });
            try
            {
                h.Select(0);
                if (beforePreparation)
                {
                    // Open the actual native route before starting. Pumping
                    // messages after the click would already run the queued
                    // preparation continuation and turn this into the separate
                    // loading-close scenario below.
                    var menu = CatalogUi3180Fixture.OpenMore(form);
                    var audition = CatalogUi3180Fixture.ShowItem(menu, "catalog.selection.listen");
                    if (!audition.Enabled) throw new InvalidOperationException("Catalog audition is disabled before the queued-close fixture.");
                    audition.PerformClick();
                }
                else h.ClickPreview();
                if (whileLoading && !beforePreparation)
                    WaitFor(() => requested.CanBeCanceled, "catalog import entered before closing during loading");
                if (!whileLoading) { audio = h.WaitForSession(1); audio.CompleteOnCancellation = false; }
                Task pending = Field<Task>(form, "localPreviewTask");
                CancellationTokenSource owner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
                form.Close();
                bool canceled = beforePreparation
                    ? owner.IsCancellationRequested && !requested.CanBeCanceled
                    : requested.IsCancellationRequested;
                string phase = beforePreparation ? "queued preparation" : whileLoading ? "loading" : "audio";
                check(canceled && Field<bool>(form, "isClosing")
                    && !form.IsDisposed && !Field<Button>(form, "onlinePreviewButton").Enabled,
                    "closing during catalog " + phase + " cancels immediately and keeps new work disabled until cleanup"
                    + "; importerEntered=" + requested.CanBeCanceled + ", ownerCanceled=" + owner.IsCancellationRequested
                    + ", closing=" + Field<bool>(form, "isClosing") + ", disposed=" + form.IsDisposed);
                if (whileLoading) result.TrySetResult(ImportResult()); else audio.FinishCancellation();
                Pump(pending); WaitFor(() => form.IsDisposed, "catalog preview form close");
                check((whileLoading ? h.Sessions.Count == 0 : audio.Disposed)
                    && Field<bool>(form, "closeReady") && File.Exists(sessionPath)
                    && Json(SongDocumentCodec.Load(sessionPath)) == baseline.DocumentJson,
                    "closing after catalog " + phase + " cleanup saves the original Studio document and never the temporary preview");
            }
            finally
            {
                if (oldSession == null) { if (File.Exists(sessionPath)) File.Delete(sessionPath); }
                else File.WriteAllBytes(sessionPath, oldSession);
                if (oldBackup == null) { if (File.Exists(sessionPath + ".bak")) File.Delete(sessionPath + ".bak"); }
                else File.WriteAllBytes(sessionPath + ".bak", oldBackup);
            }
        }
    }

    private sealed class Harness : IDisposable
    {
        internal readonly GraphicalUserInterface Form;
        internal readonly TabControl Tabs;
        internal readonly TabPage Catalog;
        internal readonly ListView List;
        internal readonly Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>> DefaultImporter;
        internal readonly List<ControlledPreview> Sessions = new List<ControlledPreview>();
        private readonly OnlineSequencerWebClient originalClient;
        private readonly List<OnlineSequencerWebClient> clients = new List<OnlineSequencerWebClient>();
        private readonly List<TaskCompletionSource<VirtualPianoImportResult>> gates = new List<TaskCompletionSource<VirtualPianoImportResult>>();

        internal Harness()
        {
            // Each fixture models a fresh application start. The previous fixture
            // may have left custom pause characters in the process-wide document.
            // Run owns and restores the caller's original document after the suite.
            Autoplayer.RestoreDocument(new SongDocument());
            Form = new GraphicalUserInterface(); Field<IDisposable>(Form, "gkh").Dispose();
            Set(Form, "onlineAutomaticEnabled", false);
            Form.Show(); Form.Location = Point.Empty; Application.DoEvents();
            originalClient = Field<OnlineSequencerWebClient>(Form, "onlineClient");
            DefaultImporter = Field<Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>>(Form, "onlinePreviewImporter");
            SongDocument score = Autoplayer.BuildTimedSongDocument(new SongDocument
            {
                NormalDelayMs = 200, FastDelayMs = 73, SingleKeyHoldMs = 32, ChordInternalDelayMs = 7,
                Mappings = new List<SongNoteMapping> { new SongNoteMapping { From = 'q', To = 'z' } },
                Delays = new List<SongDelay> { new SongDelay { Character = ';', Milliseconds = 321 } }
            }, new[] { new TimedNoteEvent { StartMs = 100, DurationMs = 400, MidiNoteNumber = 60, Character = 't', Velocity = 87 } },
                durationMs: 1000, midiEvents: new[] {
                    new TimedMidiEvent { TimeMs = 100, Status = 0x90, Data1 = 60, Data2 = 87 },
                    new TimedMidiEvent { TimeMs = 500, Status = 0x80, Data1 = 60 }
                });
            score.NormalDelayMs = 400; score.MidiSourceName = "Existing Studio fixture";
            Autoplayer.RestoreDocument(score);
            Set(Form, "lastLoadedSongTitle", "Existing Studio fixture");
            Set(Form, "documentGeneration", Field<int>(Form, "documentGeneration") + 1);
            Form.UpdateEverything(); Call(Form, "SetDocumentBusyControls");
            Tabs = Field<TabControl>(Form, "tabControl1"); Catalog = Field<TabPage>(Form, "MidiFilesTabPage");
            Tabs.SelectedTab = Catalog; List = Field<ListView>(Form, "onlineSongs");
            var page = new OnlineSequencerCatalogPage { Page = 1 };
            page.Items.Add(new OnlineSequencerCatalogItem { Id = 123, Title = "Selected fixture", Author = "Authored", Duration = "0:08", Notes = 2, Plays = 3 });
            page.Items.Add(new OnlineSequencerCatalogItem { Id = 124, Title = "Other fixture", Author = "Authored", Duration = "0:10", Notes = 7, Plays = 1 });
            Call(Form, "ApplyOnlineCatalogPage", page, (OnlineSequencerCatalogQuery)Call(Form, "CurrentOnlineQuery", 1));
            Select(0); UseAudioFactory();
        }

        internal void UseHttp(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action)
        {
            var client = new OnlineSequencerWebClient(new Handler(action)); clients.Add(client);
            Set(Form, "onlineClient", client);
        }
        internal void UseImporter(Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>> importer)
        { Set(Form, "onlinePreviewImporter", importer); }
        internal void UseAudioFactory()
        { Form.PreviewSessionFactory = () => { var audio = new ControlledPreview(); Sessions.Add(audio); return audio; }; }
        internal TaskCompletionSource<VirtualPianoImportResult> Gate()
        { var gate = new TaskCompletionSource<VirtualPianoImportResult>(TaskCreationOptions.RunContinuationsAsynchronously); gates.Add(gate); return gate; }
        internal void Select(int index)
        {
            foreach (ListViewItem item in List.Items) item.Selected = false;
            if (index >= 0) { List.Items[index].Selected = true; List.Items[index].Focused = true; }
            Application.DoEvents();
        }
        internal void ClickPreview() { CatalogUi3180Fixture.PreviewSelection(Form); }
        internal ControlledPreview WaitForSession(int count)
        { WaitFor(() => Sessions.Count >= count && Sessions[count - 1].Started, "catalog audio start"); return Sessions[count - 1]; }
        public void Dispose()
        {
            foreach (var gate in gates) gate.TrySetCanceled();
            foreach (var session in Sessions) { session.CompleteOnCancellation = true; session.FinishCancellation(); }
            if (!Form.IsDisposed)
            {
                Pump((Task)Call(Form, "StopManagedPlaybackAsync"));
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), Form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), Form, "OnNotePlaying");
                Field<IDisposable>(Form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(Form, "editorParseTimer").Dispose();
                try { Field<CancellationTokenSource>(Form, "lifetimeCancellation").Cancel(); } catch (ObjectDisposedException) { }
                Form.Hide(); Form.Dispose();
            }
            originalClient.Dispose(); foreach (var client in clients) client.Dispose();
        }
    }

    private sealed class StudioState
    {
        internal readonly string DocumentJson;
        private readonly string text, title, playlistEntry, playlistItems, playlistFiles;
        private readonly int generation;
        private readonly decimal tempo;
        internal StudioState(GraphicalUserInterface form)
        {
            DocumentJson = Json(Autoplayer.CaptureDocument()); text = Field<NotationEditor>(form, "NoteTextBox").Text;
            title = Field<string>(form, "lastLoadedSongTitle"); generation = Field<int>(form, "documentGeneration");
            playlistEntry = Field<string>(form, "currentPlaylistEntryPath");
            playlistItems = Json(Field<ListBox>(form, "PlaylistSongsListBox").Items.Cast<object>().Select(o => o.ToString()).ToArray());
            playlistFiles = Json((string[])Call(form, "GetPlaylistFiles"));
            tempo = Field<NumericUpDown>(form, "MidiTempoPercentBox").Value;
        }
        internal bool Same(GraphicalUserInterface form)
        {
            var current = new StudioState(form);
            return DocumentJson == current.DocumentJson && text == current.text && title == current.title
                && generation == current.generation && playlistEntry == current.playlistEntry
                && playlistItems == current.playlistItems && playlistFiles == current.playlistFiles && tempo == current.tempo;
        }
    }

    private sealed class ControlledPreview : ILocalPreviewSession
    {
        private readonly TaskCompletionSource<object> completed = new TaskCompletionSource<object>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal PreparedSongDocument Document;
        internal bool Started, Canceled, Disposed;
        internal bool CompleteOnCancellation = true;
        public double PositionMs { get; set; }
        public double DurationMs { get; set; } = 8000;
        public int CurrentSongIndex { get; set; } = -1;
        public IReadOnlyList<int> ActiveMidiNotes { get; set; } = new int[0];
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken token)
        {
            Document = prepared; Started = true;
            registration = token.Register(() => { Canceled = true; if (CompleteOnCancellation) completed.TrySetCanceled(); });
            return completed.Task;
        }
        internal void Complete() { PositionMs = DurationMs; completed.TrySetResult(null); }
        internal void FinishCancellation() { completed.TrySetCanceled(); }
        internal void Fail(string message) { completed.TrySetException(new IOException(message)); }
        public void Dispose() { Disposed = true; registration.Dispose(); }
    }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action) { this.action = action; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token) { return action(request, token); }
    }
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Catalog preview must not press game keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class NoMidi : IMidiSink
    {
        internal int Calls;
        public void Open(int deviceId) { Calls++; throw new InvalidOperationException("Catalog preview must not open a MIDI port."); }
        public void Send(int status, int data1, int data2) { Calls++; }
        public void Close() { Calls++; }
    }
    private static KeyEventArgs PressStop(GraphicalUserInterface form)
    {
        Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "MidiFilesTabPage");
        form.Activate(); Field<StudioCatalogCards3180>(form, "onlineCards3180").Focus(); Application.DoEvents();
        var args = new KeyEventArgs(Field<Keys>(form, "stopKey")); Call(form, "GKS_KeyDown", form, args); return args;
    }
    private static void ToggleVisibleMute(GraphicalUserInterface form)
    {
        var volume = Field<StudioSeekBar315>(form, "neonVolume3180");
        if (!NeonUiTestRoutes3180.FullyVisible(volume)) throw new InvalidOperationException("Actual shared volume is clipped.");
        volume.ContextMenuStrip.Show(volume, new Point(0, volume.Height)); Application.DoEvents();
        var item = volume.ContextMenuStrip.Items["NeonMute3180"];
        if (item == null || !item.Enabled || !item.Owner.Visible) throw new InvalidOperationException("Actual mute command is unavailable.");
        item.PerformClick(); volume.ContextMenuStrip.Close(); Application.DoEvents();
    }

    private static bool RecoveryAvailable(GraphicalUserInterface form, params string[] names)
    {
        var menu = CatalogUi3180Fixture.OpenMore(form);
        try { return names.All(name => { var item = CatalogUi3180Fixture.ShowItem(menu, name); return item.Enabled && item.Owner.Visible; }); }
        finally { menu.Close(); }
    }
    private static bool IsBusy(GraphicalUserInterface form) { return (bool)Call(form, "IsDocumentBusy"); }
    private static VirtualPianoImportResult ImportResult()
    { return OnlineSequencerImporter.Parse(Sequence(), "Selected fixture", "https://onlinesequencer.net/123"); }
    private static byte[] Sequence() { return Join(Message(1, new byte[] { 8, 120 }), Note(60, 0, 24), Note(64, 32, 32)); }
    private static byte[] Note(byte pitch, float time, float length)
    { return Message(2, Join(new byte[] { 8, pitch, 21 }, BitConverter.GetBytes(time), new byte[] { 29 }, BitConverter.GetBytes(length), new byte[] { 45 }, BitConverter.GetBytes(1f))); }
    private static byte[] Message(int field, byte[] value) { return Join(new byte[] { (byte)((field << 3) | 2), (byte)value.Length }, value); }
    private static byte[] Join(params byte[][] parts)
    { using (var stream = new MemoryStream()) { foreach (byte[] part in parts) stream.Write(part, 0, part.Length); return stream.ToArray(); } }
    private static HttpResponseMessage Response(string text)
    { return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(text) }; }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024 }.Serialize(value); }
    private static void Pump(Task task)
    { if (task == null) return; WaitFor(() => task.IsCompleted, "catalog preview task"); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void WaitFor(Func<bool> condition, string description)
    {
        var watch = Stopwatch.StartNew();
        while (!condition())
        { if (watch.Elapsed.TotalSeconds > 15) throw new TimeoutException(description); Application.DoEvents(); Thread.Sleep(1); }
    }
    private static object Call(object value, string name, params object[] arguments)
    {
        MethodInfo method = value.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic);
        if (method == null) throw new MissingMethodException(value.GetType().Name, name);
        try { return method.Invoke(value, arguments); } catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Field<T>(object value, string name)
    {
        FieldInfo field = value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic);
        if (field == null) throw new MissingFieldException(value.GetType().Name, name);
        return (T)field.GetValue(value);
    }
    private static void Set(object value, string name, object data)
    { value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, data); }
}
