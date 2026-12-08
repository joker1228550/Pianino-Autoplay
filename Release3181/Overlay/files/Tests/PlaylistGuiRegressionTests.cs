using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

internal static class PlaylistGuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-playlist-ui-" + Guid.NewGuid().ToString("N"));
        string emptyLegacy = Path.Combine(root, "empty-legacy"), profile = Path.Combine(root, "profile");
        Directory.CreateDirectory(emptyLegacy);
        var initial = new PlaylistLibrary(profile, emptyLegacy);
        var a = initial.AddDocument(new SongDocument { Notes = "123" }, "Alpha fixture", "", "Ноты", null, CancellationToken.None);
        var b = initial.AddDocument(new SongDocument { Notes = "456" }, "Beta fixture", "", "Ноты", null, CancellationToken.None);
        var c = initial.AddDocument(new SongDocument { Notes = "789" }, "Gamma fixture", "", "Ноты", null, CancellationToken.None);
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", profile);
        var savedDocument = Autoplayer.CaptureDocument();
        var savedSink = Autoplayer.KeyboardSink; var keyboard = new RecordingKeyboard();
        var savedFocus = Autoplayer.FocusValidator; bool savedLoop = Autoplayer.Loop;
        bool savedAutoTune = Autoplayer.AutoTuneKeyboard; var savedKeyboardMode = Autoplayer.KeyboardMode;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var oldSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        string[] titles = { a.Title, b.Title, c.Title, "New source" };
        foreach (string title in titles) CacheCover(title, true);
        settings.DraftNotation = "";
        Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = keyboard;
        GraphicalUserInterface form = null;
        try
        {
            form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose();
            form.Show(); Application.DoEvents();
            Autoplayer.RestoreDocument(new SongDocument { Notes = "135" }); form.UpdateEverything();
            Field<CheckBox>(form, "AutoTuneKeyboardCheckBox").Checked = false;
            var library = Field<PlaylistLibrary>(form, "playlistLibrary");
            var list = Field<ListBox>(form, "PlaylistSongsListBox");
            var search = Field<TextBox>(form, "playlistSearch");
            var sort = Field<ComboBox>(form, "playlistSort");
            check(list.Items.Count == 3 && NeonUiTestRoutes3180.FullyVisible(list)
                && NeonUiTestRoutes3180.Named<Button>(form, "NeonAddMusic3180").Enabled
                && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonCollection3180")),
                "Studio exposes the persistent playlist, import menu and management controls");
            Call(form, "SelectPlaylistId", b.Id); Application.DoEvents();
            check(Autoplayer.CurrentNotation == "135" && Field<Label>(form, "playlistDetails").Text.Contains("Beta fixture"),
                "selecting a playlist row shows metadata without replacing the document or starting playback");
            search.Text = "beta"; Application.DoEvents();
            check(list.Items.Count == 1 && list.Items[0].ToString().Contains("Beta fixture") && !Field<Button>(form, "playlistUpButton").Enabled,
                "playlist search filters case-insensitively and disables ambiguous filtered reordering");
            search.Text = ""; sort.SelectedIndex = 1; Call(form, "SelectPlaylistId", b.Id);
            check(!Field<Button>(form, "playlistDownButton").Enabled && list.Items[0].ToString().Contains("Alpha fixture"),
                "title sorting is independent from manual order and blocks drag/button reordering");
            sort.SelectedIndex = 0; Call(form, "SelectPlaylistId", b.Id);
            NeonUiTestRoutes3180.ClickPreservedCommand(form, 12);
            Pump(Field<Task>(form, "importTask"));
            check(library.Entries[0].Id == b.Id && new PlaylistLibrary(profile).Entries[0].Id == b.Id,
                "playlist reorder action persists the selected stable ID at its new position");
            string savedPath = library.ResolvePath(b);
            var workspace = Field<PlaylistWorkspace>(form, "playlistWorkspace");
            workspace.QueueNext(b.Id); workspace.QueueLast(c.Id);
            Call(form, "RemoveSelectedPlaylistEntry");
            Pump(Field<Task>(form, "importTask"));
            check(list.Items.Count == 2 && File.Exists(savedPath) && library.Find(b.Id) == null,
                "playlist Delete removes only the row, retaining its owned music for recovery");
            var queueDisplay = (PlaylistQueueDisplay3140)Call(form, "CapturePlaylistQueueDisplay3140");
            check(queueDisplay.Rows.All(row => row.Row.Id != b.Id) && queueDisplay.Rows.Any(row => row.Row.Id == c.Id),
                "3181 queue drops deleted IDs without losing valid queued songs");
            var restore = NeonUiTestRoutes3180.Named<Button>(form, "NeonRestoreRemoval3181");
            check(NeonUiTestRoutes3180.FullyVisible(restore) && restore.Enabled,
                "3181 footer displays an actionable Restore button for the captured deletion: bounds=" + restore.Bounds
                    + "; parent=" + restore.Parent.ClientRectangle + "; visible=" + restore.Visible + "; enabled=" + restore.Enabled);
            restore.PerformClick(); Pump(Field<Task>(form, "importTask")); Application.DoEvents();
            check(list.Items.Count == 3 && library.Find(b.Id) != null && !restore.Visible,
                "3181 real footer Restore returns the exact removed entry and clears the notice");
            var restoredQueue = (PlaylistQueueDisplay3140)Call(form, "CapturePlaylistQueueDisplay3140");
            check(restoredQueue.Rows.Any(row => row.Row.Id == b.Id) && restoredQueue.Rows.Any(row => row.Row.Id == c.Id),
                "3181 restored library ID resumes its original queued position");
            workspace.ChangeQueued(new[] { b.Id, c.Id }, true);
            Call(form, "SelectPlaylistId", a.Id);
            Pump((Task)Call(form, "OpenSelectedPlaylistEntryAsync"));
            check(Autoplayer.CurrentNotation == "123" && Field<string>(form, "currentPlaylistEntryPath") == library.ResolvePath(a)
                && list.SelectedItem.ToString().StartsWith("● ") && keyboard.Calls == 0,
                "opening a playlist song commits its document, marks it as open and sends no external keys");
            Field<ComboBox>(form, "playlistRepeat").SelectedIndex = 2;
            Pump(Field<Task>(form, "importTask"));
            Field<CheckBox>(form, "playlistShuffle").Checked = true;
            Pump(Field<Task>(form, "importTask"));
            check(new PlaylistLibrary(profile).Repeat == "All" && new PlaylistLibrary(profile).Shuffle,
                "playlist repeat and shuffle UI states survive reloading the index");
            Field<ComboBox>(form, "playlistRepeat").SelectedIndex = 0;
            Pump(Field<Task>(form, "importTask"));
            Field<CheckBox>(form, "playlistShuffle").Checked = false;
            Pump(Field<Task>(form, "importTask"));

            string external = Path.Combine(root, "New source.txt"); File.WriteAllText(external, "2468");
            string sourceHash = PlaylistLibrary.HashFile(external);
            var editor = Field<NotationEditor>(form, "NoteTextBox");
            editor.Text = "["; Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Stop(); Call(form, "MakeSong");
            string before = Autoplayer.CurrentNotation;
            Pump((Task)Call(form, "AddPlaylistFilesAsync", new object[] { new[] { external } }));
            check(library.Entries.Length == 4 && editor.Text == "[" && Autoplayer.CurrentNotation == before
                && PlaylistLibrary.HashFile(external) == sourceHash,
                "adding files to the playlist preserves an invalid unsaved Studio draft and the external input file");
            Pump((Task)Call(form, "AddPlaylistFilesAsync", new object[] { new[] { external } }));
            check(library.Entries.Length == 4, "repeated file import is deduplicated through the real playlist UI workflow");
            Set(form, "editorHasError", false); Set(form, "editorDirty", false);
            Autoplayer.RestoreDocument(new SongDocument { Notes = "135" }); form.UpdateEverything();
            var added = library.Entries.Single(e => e.Source == external);
            Call(form, "SelectPlaylistId", added.Id); Pump((Task)Call(form, "OpenSelectedPlaylistEntryAsync"));
            Autoplayer.ReplaceSongFromString("2469"); form.UpdateEverything();
            NeonUiTestRoutes3180.ClickPreservedCommand(form, 41); Pump(Field<Task>(form, "importTask"));
            check(library.Entries.Length == 4 && SongDocumentCodec.Load(library.ResolvePath(added)).Notes == "2469"
                && PlaylistLibrary.HashFile(external) == sourceHash,
                "saving playlist edits updates the owned document under the same ID and preserves the source file");

            CheckLateImport(form, library, external, check);
            CheckQueue(form, library, check);
            CheckQueueAcrossPages3180(form, library, check);
            check(keyboard.Calls == 0 && Autoplayer.OutputRoute == PlaybackOutputRoute.Keyboard,
                "playlist editing, loading and controlled queue lifecycle tests inject no external keyboard events or MIDI output");
        }
        finally
        {
            if (form != null)
            {
                try { Field<CancellationTokenSource>(form, "importCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                try { Field<CancellationTokenSource>(form, "playbackCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                form.Hide(); form.Dispose();
            }
            Autoplayer.RestoreDocument(savedDocument); Autoplayer.KeyboardSink = savedSink;
            Autoplayer.FocusValidator = savedFocus; Autoplayer.Loop = savedLoop;
            Autoplayer.AutoTuneKeyboard = savedAutoTune; Autoplayer.KeyboardMode = savedKeyboardMode;
            foreach (var item in oldSettings) item.Key.SetValue(settings, item.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile);
            foreach (string title in titles) CacheCover(title, false);
            Directory.Delete(root, true);
        }
    }

    private static void CheckLateImport(GraphicalUserInterface form, PlaylistLibrary library, string path, Action<bool, string> check)
    {
        var original = form.PlaylistFileImporter;
        var gate = new TaskCompletionSource<SongDocument>(TaskCreationOptions.RunContinuationsAsynchronously);
        CancellationToken received = CancellationToken.None;
        form.PlaylistFileImporter = (file, token) => { received = token; return gate.Task; };
        int before = library.Entries.Length; string document = Autoplayer.CurrentNotation;
        Task importing = (Task)Call(form, "AddPlaylistFilesAsync", new object[] { new[] { path } });
        check(Field<bool>(form, "importBusy") && Field<Button>(form, "studioOperationCancelButton").Enabled
            && NeonUiTestRoutes3180.FullyVisible(Field<Button>(form, "studioOperationCancelButton")),
            "playlist batch preparation has a visible enabled cancellation button");
        Field<Button>(form, "studioOperationCancelButton").PerformClick();
        check(received.IsCancellationRequested, "playlist Cancel button reaches the pending batch importer");
        gate.SetResult(new SongDocument { Notes = "98765" }); Pump(importing);
        check(library.Entries.Length == before && Autoplayer.CurrentNotation == document && !Field<bool>(form, "importBusy"),
            "a late cancelled file import cannot add an entry, replace Studio or leave the playlist locked");
        form.PlaylistFileImporter = original;
    }

    private static void CheckQueue(GraphicalUserInterface form, PlaylistLibrary library, Action<bool, string> check)
    {
        var entries = library.Entries.Take(3).ToArray();
        string[] paths = entries.Select(library.ResolvePath).ToArray();
        var played = new List<string>();
        form.PlaylistTrackPlayer = token => { token.ThrowIfCancellationRequested(); played.Add(Field<string>(form, "lastLoadedSongTitle")); return Task.FromResult(0); };
        Autoplayer.FocusValidator = () => true;
        Set(form, "isPlaylistPlaying", true); Set(form, "playlistPendingStartId", entries[1].Id);
        Pump((Task)Call(form, "RunPlaylistAsync", paths, CancellationToken.None));
        Set(form, "isPlaylistPlaying", false); Call(form, "SetDocumentBusyControls");
        check(played.SequenceEqual(entries.Skip(1).Select(e => e.Title)),
            "the production queue starts at the selected ID and advances each remaining track exactly once");

        using (var cancellation = new CancellationTokenSource())
        {
            var gate = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
            int loads = 0, starts = 0;
            form.PlaylistPlaybackLoader = (path, token) => { loads++; return gate.Task; };
            form.PlaylistTrackPlayer = token => { starts++; return Task.FromResult(0); };
            string before = Autoplayer.CurrentNotation;
            Set(form, "isPlaylistPlaying", true);
            Task queue = (Task)Call(form, "RunPlaylistAsync", paths, cancellation.Token);
            cancellation.Cancel(); gate.SetResult(0);
            bool cancelled = false; try { Pump(queue); } catch (OperationCanceledException) { cancelled = true; }
            check(cancelled && loads == 1 && starts == 0 && Autoplayer.CurrentNotation == before,
                "cancelling a pending playlist load prevents a late completion from starting any track or replacing Studio");
            Set(form, "isPlaylistPlaying", false); form.PlaylistPlaybackLoader = null;
        }
        using (var cancellation = new CancellationTokenSource())
        {
            var gate = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
            int starts = 0;
            form.PlaylistTrackPlayer = token => { starts++; return gate.Task; };
            Set(form, "isPlaylistPlaying", true);
            Task queue = (Task)Call(form, "RunPlaylistAsync", paths, cancellation.Token);
            Wait(() => starts == 1);
            cancellation.Cancel(); gate.SetResult(0);
            bool cancelled = false; try { Pump(queue); } catch (OperationCanceledException) { cancelled = true; }
            check(cancelled && starts == 1 && Field<string>(form, "playlistPlayingId") == null,
                "stopping the queue during track completion cancels auto-advance and clears the playing marker");
            Set(form, "isPlaylistPlaying", false);
        }
        int focusStarts = 0;
        form.PlaylistTrackPlayer = token => { focusStarts++; Autoplayer.FocusValidator = () => false; return Task.FromResult(0); };
        Autoplayer.FocusValidator = () => true; Set(form, "isPlaylistPlaying", true);
        bool focusStopped = false;
        try { Pump((Task)Call(form, "RunPlaylistAsync", paths, CancellationToken.None)); }
        catch (OperationCanceledException) { focusStopped = true; }
        check(focusStopped && focusStarts == 1 && string.IsNullOrEmpty(library.Find(entries[0].Id).LastError),
            "lost target focus prevents the next song without mislabelling the valid file as corrupt");
        Set(form, "isPlaylistPlaying", false);

        Autoplayer.FocusValidator = () => true;
        var first = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously); played.Clear();
        form.PlaylistTrackPlayer = token => { played.Add(Field<string>(form, "lastLoadedSongTitle")); return played.Count == 1 ? first.Task : Task.FromResult(0); };
        Set(form, "playlistSingleRequested", true); Set(form, "playlistPendingStartId", entries[0].Id); Set(form, "isPlaylistPlaying", true);
        Task navigating = (Task)Call(form, "RunPlaylistAsync", paths, CancellationToken.None);
        Wait(() => played.Count == 1);
        Pump((Task)Call(form, "NavigatePlaylistAsync", 1));
        Pump((Task)Call(form, "NavigatePlaylistAsync", 1));
        first.SetResult(0); Pump(navigating);
        check(played.SequenceEqual(entries.Take(2).Select(e => e.Title)),
            "explicit Next during single-track playback releases the first track and starts its neighbour once despite repeated clicks");
        Set(form, "isPlaylistPlaying", false); form.PlaylistTrackPlayer = null;
        Autoplayer.FocusValidator = null; Call(form, "SetDocumentBusyControls");
    }

    private static void CheckQueueAcrossPages3180(GraphicalUserInterface form, PlaylistLibrary library, Action<bool, string> check)
    {
        var entries = library.Entries.Take(3).ToArray();
        string[] paths = entries.Select(library.ResolvePath).ToArray();
        var originalWindows = form.PlaybackWindows;
        var originalFocus = Autoplayer.FocusValidator;
        var originalPlayer = form.PlaylistTrackPlayer;
        var originalTask = Field<Task>(form, "playbackTask");
        IntPtr originalTarget = Field<IntPtr>(form, "selectedKeyboardTarget");
        uint originalProcess = Field<uint>(form, "selectedKeyboardTargetProcess");
        var windows = new ShortcutTestWindows { Main = form.Handle };
        windows.ForegroundWindow = windows.Game;
        uint capturedProcess = windows.GameProcess;
        var first = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
        var second = new TaskCompletionSource<int>(TaskCreationOptions.RunContinuationsAsynchronously);
        int starts = 0;
        Task queue = null;
        using (var owner = new CancellationTokenSource())
        {
            try
            {
                form.PlaybackWindows = windows;
                Call(form, "RememberKeyboardTarget", windows.Game);
                Autoplayer.FocusValidator = () => (bool)Call(form, "IsCapturedTargetCurrent", windows.Game, capturedProcess);
                form.PlaylistTrackPlayer = token =>
                {
                    token.ThrowIfCancellationRequested();
                    starts++;
                    return starts == 1 ? first.Task : starts == 2 ? second.Task : Task.FromResult(0);
                };
                Set(form, "playbackCancellation", owner); Set(form, "isPlaylistPlaying", true);
                Set(form, "playlistPendingStartId", entries[0].Id);
                queue = (Task)Call(form, "RunPlaylistAsync", paths, owner.Token);
                Set(form, "playbackTask", queue);
                Wait(() => starts == 1 || queue.IsCompleted);
                if (queue.IsCompleted) Pump(queue);
                bool capturedProgress = form.NeonCaptureSessionProgress3180(owner, 5000, 12000);
                string firstTitle = form.NeonPlaybackTitle3180;
                Call(form, "SelectPlaylistId", entries[2].Id);
                NeonUiTestRoutes3180.Navigate(form, 1);
                check(capturedProgress && Field<double>(form, "neonPlaybackPosition3180") == 5000
                    && Field<double>(form, "neonPlaybackDuration3180") == 12000
                    && firstTitle == entries[0].Title && form.NeonPlaybackTitle3180 == firstTitle
                    && ReferenceEquals(form.NeonActivePlaybackOwner3180, owner)
                    && Field<TabControl>(form, "tabControl1").SelectedTab != Field<TabPage>(form, "MainTabPage")
                    && Autoplayer.FocusValidator() && !owner.IsCancellationRequested,
                    "3180 browsing another row and navigating away preserve the exact queue owner, captured game, playing source title and nonzero progress snapshot");

                first.SetResult(0);
                Wait(() => starts >= 2 || queue.IsCompleted);
                if (queue.IsCompleted) Pump(queue);
                check(starts == 2 && form.NeonPlaybackTitle3180 == entries[1].Title
                    && ReferenceEquals(form.NeonActivePlaybackOwner3180, owner) && form.NeonPlaybackOrigin3180 == 0
                    && Field<TabControl>(form, "tabControl1").SelectedTab != Field<TabPage>(form, "MainTabPage")
                    && Field<double>(form, "neonPlaybackDuration3180") == 0,
                    "3180 the accepted queue advances across pages and resets title/progress only at the actual next-track hand-off");

                windows.ForegroundWindow = windows.Other;
                second.SetResult(0);
                bool focusStopped = false;
                try { Pump(queue); } catch (OperationCanceledException) { focusStopped = true; }
                check(focusStopped && starts == 2 && Field<string>(form, "playlistPlayingId") == null
                    && Field<IntPtr>(form, "selectedKeyboardTarget") == windows.Game
                    && Field<uint>(form, "selectedKeyboardTargetProcess") == capturedProcess
                    && string.IsNullOrEmpty(library.Find(entries[1].Id).LastError),
                    "3180 a foreign foreground window still prevents the next queued track without changing captured HWND/PID or blaming its music file");
            }
            finally
            {
                owner.Cancel(); first.TrySetResult(0); second.TrySetResult(0);
                try { Pump(queue); } catch (OperationCanceledException) { }
                finally
                {
                    form.NeonSessionEnded3180(owner, false, false, "Контроль очереди завершён.");
                    Set(form, "playbackCancellation", null); Set(form, "isPlaylistPlaying", false); Set(form, "playbackTask", originalTask);
                    form.PlaylistTrackPlayer = originalPlayer; Autoplayer.FocusValidator = originalFocus;
                    form.PlaybackWindows = originalWindows;
                    Set(form, "selectedKeyboardTarget", originalTarget); Set(form, "selectedKeyboardTargetProcess", originalProcess);
                    NeonUiTestRoutes3180.Navigate(form, 0); Call(form, "SetDocumentBusyControls");
                }
            }
        }
    }

    private sealed class RecordingKeyboard : IKeyboardSink
    { internal int Calls; public void KeyDown(VirtualKeyCode key) { Calls++; } public void KeyUp(VirtualKeyCode key) { Calls++; } }
    private static void CacheCover(string title, bool add)
    { typeof(AlbumArtClient).GetMethod(add ? "StoreCache" : "RemoveCache", BindingFlags.NonPublic | BindingFlags.Static).Invoke(null,
        add ? new object[] { title.ToUpperInvariant() + "\n", null } : new object[] { title.ToUpperInvariant() + "\n" }); }
    private static void Pump(Task task)
    { if (task == null) return; Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void Wait(Func<bool> ready)
    {
        var timer = Stopwatch.StartNew();
        while (!ready()) { if (timer.Elapsed.TotalSeconds > 20) throw new TimeoutException("Playlist GUI regression timeout"); Application.DoEvents(); Thread.Sleep(1); }
    }
    private static object Call(object value, string name, params object[] args)
    {
        try { return value.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(value, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(value); }
    private static void Set(object value, string name, object data) { value.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(value, data); }
}
