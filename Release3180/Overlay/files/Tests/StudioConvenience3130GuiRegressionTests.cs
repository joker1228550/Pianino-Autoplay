using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Invoked only by VisibleLayout3122's native Windows/STA guard. These are live
// controls with controlled transport acknowledgements, never physical output.
internal static class StudioConvenience3130GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void Run(GraphicalUserInterface form, Action<bool, string> check)
    {
        check(Application.MessageLoop && SynchronizationContext.Current is WindowsFormsSynchronizationContext,
            "3179 preview interactions retain the native WinForms message loop and owning synchronization context");
        var saved = Autoplayer.CaptureDocument(); var factory = form.PreviewSessionFactory;
        var tab = Field<TabControl>(form, "tabControl1"); var selectedTab = tab.SelectedTab;
        var sessions = new List<Transport>();
        var timers = new[] { Field<System.Windows.Forms.Timer>(form, "studioHistoryTimer"), Field<System.Windows.Forms.Timer>(form, "playlistSessionTimer") };
        bool[] enabled = timers.Select(timer => timer.Enabled).ToArray();
        string[] sourceFields = { "currentPlaylistEntryPath", "currentPlaylistSource", "currentPlaylistKind", "lastLoadedSongTitle" };
        string[] sources = sourceFields.Select(name => Field<string>(form, name)).ToArray();
        try
        {
            foreach (var timer in timers) timer.Stop();
            tab.SelectedTab = Field<TabPage>(form, "MainTabPage");
            Autoplayer.RestoreDocument(new SongDocument { Notes = "[1!]2 3" });
            Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
            form.UpdateEverything(); Call(form, "SetDocumentBusyControls");
            form.PreviewSessionFactory = () => { var session = new Transport { DurationMs = sessions.Count == 0 ? 0 : 12000 }; sessions.Add(session); return session; };
            CheckTransport(form, sessions, check);
            CheckSavedSelectionState(form, check);
            CheckLastGame(form, sessions, check);
            CheckContinueAndUndo(form, sessions, check);
            CheckCurrentLayout(form, check, "controlled-studio-convenience3130");
        }
        finally
        {
            foreach (var session in sessions) session.Release();
            Pump((Task)Call(form, "StopLocalPreviewAsync"));
            Call(form, "ClearPlaylistPlaybackSnapshot");
            form.PreviewSessionFactory = factory;
            for (int i = 0; i < sourceFields.Length; i++) Set(form, sourceFields[i], sources[i]);
            Autoplayer.RestoreDocument(saved); Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
            form.UpdateEverything(); Call(form, "SetDocumentBusyControls");
            tab.SelectedTab = selectedTab;
            for (int i = 0; i < timers.Length; i++) if (enabled[i]) timers[i].Start();
        }
    }

    private static void CheckTransport(GraphicalUserInterface form, List<Transport> sessions, Action<bool, string> check)
    {
        NeonUiTestRoutes3180.LocalAutomatic(form);
        var play = Field<Button>(form, "neonStart3180"); var pause = Field<Button>(form, "neonPause3180"); var stop = Field<Button>(form, "neonStop3180");
        var seek = Field<StudioSeekBar315>(form, "neonSeek3180"); var time = Field<Label>(form, "neonTime3180");
        string original = new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument());
        IntPtr target = Field<IntPtr>(form, "selectedKeyboardTarget");
        check(play.Visible && play.Enabled && !Autoplayer.IsPlaying, "3130 Studio exposes a local Listen action before a game is selected or started");
        play.PerformClick(); Wait(() => sessions.Count == 1 && sessions[0].Started);
        var first = sessions[0];
        check(!play.Enabled && !pause.Enabled && form.NeonPlaybackActivity3180 == StudioNavigationActivity3180.Analyzing && stop.Enabled && !seek.Enabled,
            "3130 Studio audio preparation keeps Stop usable and rejects duplicate playback or premature seeking");
        play.PerformClick(); check(sessions.Count == 1, "3130 a second Listen click while preparing cannot create another preview");
        first.DurationMs = 12000; first.PositionMs = 3000; Call(form, "UpdateLocalPreviewDisplay");
        Call(form, "RefreshNeonPlayback3180");
        Wait(() => pause.Text.StartsWith("Пауза", StringComparison.Ordinal) && pause.Enabled && seek.Enabled);
        var volume = Field<StudioSeekBar315>(form, "neonVolume3180");
        var sharedVolume = Field<TrackBar>(form, "previewVolume"); int originalVolume = sharedVolume.Value;
        var volumeLabel = Field<Label>(form, "neonVolumeLabel3180");
        var volumeBounds = volume.Bounds; var labelBounds = volumeLabel.Bounds; var volumeFont = volume.Font;
        try
        {
            check(volume.Visible && volume.Enabled && volume.Maximum == 100 && volume.Minimum == 0,
                "3179 the main Studio exposes an enabled local-listening volume slider");
            Call(volume, "OnKeyDown", new KeyEventArgs(Keys.Home));
            check(sharedVolume.Value == 0 && first.Volume == 0 && volumeLabel.Text.EndsWith(" 0%", StringComparison.Ordinal),
                "3179 Home mutes the same running preview immediately without restarting it");
            Call(volume, "OnKeyDown", new KeyEventArgs(Keys.End));
            check(sharedVolume.Value == 100 && first.Volume == 1 && volumeLabel.Text.EndsWith(" 100%", StringComparison.Ordinal),
                "3179 End restores full local volume through the existing common preview control");
            sharedVolume.Value = 35;
            check(volume.Value == 35 && Math.Abs(first.Volume - .35f) < .00001 && volumeLabel.Text.EndsWith(" 35%", StringComparison.Ordinal),
                "3179 volume changes elsewhere remain synchronized with the Studio slider");
            Pump((Task)Call(form, "FlushPreviewAudioPreferences311Async"));
            string warning; var preferences = PreviewAudioPreferencesStore.Current.Load(out warning);
            check(preferences.VolumePercent == 35 && warning == null && sessions.Count == 1 && first.Seeks == 0
                && first.PositionMs == 3000 && !first.IsPaused && !Autoplayer.IsPlaying
                && new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument()) == original,
                "3179 volume persists in the existing settings while position, document and active preview stay unchanged and game input stays idle");
            Call(form, "ArrangeNeonStudio3180");
            check(volume.Bounds == volumeBounds && volumeLabel.Bounds == labelBounds && Equals(volume.Font, volumeFont),
                "3179 0/35/100 percent captions keep fixed geometry and fonts during playback");
        }
        finally { sharedVolume.Value = originalVolume; Pump((Task)Call(form, "FlushPreviewAudioPreferences311Async")); }
        pause.PerformClick(); Wait(() => first.IsPaused && pause.Text.StartsWith("Продолжить", StringComparison.Ordinal));
        Mouse(seek, "OnMouseDown", seek.Width / 4); Mouse(seek, "OnMouseMove", seek.Width / 2);
        double selectedPosition = first.DurationMs * seek.Value / seek.Maximum;
        check(first.Seeks == 0 && seek.IsScrubbing,
            "3130 dragging the Studio timeline previews a target without issuing a stream of renderer seeks");
        Mouse(seek, "OnMouseUp", seek.Width / 2);
        Wait(() => first.Seeks == 1 && !Field<bool>(form, "localPreviewTransportBusy"));
        check(first.IsPaused && Math.Abs(first.PositionMs - selectedPosition) < .001
            && Math.Abs(selectedPosition - 6000) <= first.DurationMs / Math.Max(1, seek.Width - 20)
            && time.Text.StartsWith("0:" + ((int)(selectedPosition / 1000)).ToString("D2") + " /", StringComparison.Ordinal),
            "3130 releasing the Studio timeline seeks the existing paused session and shows its actual selected position");
        Call(seek, "OnKeyDown", new KeyEventArgs(Keys.Home)); Wait(() => first.Seeks == 2);
        check(first.PositionMs == 0 && first.IsPaused, "3130 Home on the Studio timeline preserves pause while seeking to the start; position="
            + first.PositionMs + ", paused=" + first.IsPaused + ", slider=" + seek.Value);
        Call(seek, "OnKeyDown", new KeyEventArgs(Keys.Right)); Wait(() => first.Seeks == 3);
        pause.PerformClick(); Wait(() => !first.IsPaused && pause.Text.StartsWith("Пауза", StringComparison.Ordinal));
        check(first.Resumes == 1 && sessions.Count == 1 && Math.Abs(first.PositionMs - 5000) <= first.DurationMs / seek.Maximum && !Autoplayer.IsPlaying,
            "3130 Continue resumes the same local session from its seeked position without starting keyboard execution; position="
            + first.PositionMs + ", resumes=" + first.Resumes + ", sessions=" + sessions.Count);
        stop.PerformClick(); Wait(() => first.Disposed && play.Enabled
            && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null);
        check(seek.Value == 0 && time.Text.StartsWith("0:00 /", StringComparison.Ordinal)
            && !seek.Enabled && !stop.Enabled && Field<object>(form, "localPreviewSession") == null,
            "3180 main Stop releases the local session, resets its timeline and disables the idle Stop action");

        play.PerformClick(); Wait(() => sessions.Count == 2 && sessions[1].Started && pause.Enabled);
        var late = sessions[1]; late.NextCommand = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        pause.PerformClick(); Wait(() => late.Pauses == 1);
        bool dispatched = false; form.BeginInvoke((Action)(() => dispatched = true)); Wait(() => dispatched);
        check(!play.Enabled && !pause.Enabled && stop.Enabled && !seek.Enabled && !late.IsPaused,
            "3130 an unacknowledged Studio pause keeps UI dispatch and Stop available while blocking conflicting transport commands");
        stop.PerformClick(); Wait(() => late.Disposed && play.Enabled);
        play.PerformClick(); Wait(() => sessions.Count == 3 && sessions[2].Started && pause.Enabled);
        var current = sessions[2]; current.PositionMs = 1500; Call(form, "UpdateLocalPreviewDisplay");
        late.NextCommand.TrySetResult(true); Wait(() => late.CommandFinished);
        Call(form, "RefreshNeonPlayback3180");
        check(pause.Text.StartsWith("Пауза", StringComparison.Ordinal) && pause.Enabled && !play.Enabled && seek.Value == 125 && !current.IsPaused
            && ReferenceEquals(Field<object>(form, "localPreviewSession"), current),
            "3130 a late pause acknowledgement after Stop/restart cannot overwrite the new Studio session's action or position");
        stop.PerformClick(); Wait(() => current.Disposed && play.Enabled);
        check(new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument()) == original
            && target == Field<IntPtr>(form, "selectedKeyboardTarget") && !Autoplayer.IsPlaying,
            "3130 Listen, pause, seek, resume and Stop preserve the composition and game target throughout controlled audio sessions");
    }

    private static void CheckSavedSelectionState(GraphicalUserInterface form, Action<bool, string> check)
    {
        SongDocument full = Autoplayer.CaptureDocument();
        string association = Field<string>(form, "currentPlaylistEntryPath");
        var state = Field<StudioSaveState3130>(form, "studioSaveState3130");
        try
        {
            Set(form, "currentPlaylistEntryPath", ""); Call(form, "NotifyStudioDocumentReplaced3130");
            Pump((Task)Call(form, "RecordStudioHistory39Async", true));
            Wait(() => !Field<bool>(form, "studioSaveWorker3130") && state.Kind != StudioSaveKind3130.Checking);
            check(state.Kind == StudioSaveKind3130.DraftSaved,
                "3130 an actual committed history write marks the full Studio document as a saved draft");
            object checkpoint = Field<object>(form, "currentSaveCheckpoint3130");
            var owner = state.Owner; long observation = state.Observation;
            string caption = Field<Label>(form, "studioSaveStatus3130").Text;
            Set(form, "isSelectionPlaying", true);
            Autoplayer.RestoreDocument(new SongDocument { Notes = "1" });
            for (int i = 0; i < 5; i++) { Call(form, "RefreshStudioSaveStatus3130"); Application.DoEvents(); }
            check(ReferenceEquals(checkpoint, Field<object>(form, "currentSaveCheckpoint3130"))
                && ReferenceEquals(owner, state.Owner) && state.Observation == observation
                && state.Kind == StudioSaveKind3130.DraftSaved && Field<Label>(form, "studioSaveStatus3130").Text == caption,
                "3130 a temporary ordinary selection leaves the protected full-document checkpoint, owner and saved caption unchanged");
            Autoplayer.RestoreDocument(full); Set(form, "isSelectionPlaying", false);
            Call(form, "RefreshStudioSaveStatus3130");
            Wait(() => !Field<bool>(form, "studioSaveWorker3130") && state.Kind != StudioSaveKind3130.Checking);
            check(state.Kind == StudioSaveKind3130.DraftSaved && state.Owner.DocumentRevision == Autoplayer.CurrentDocumentRevision
                && !Autoplayer.IsPlaying,
                "3130 returning from temporary selection retains the saved full snapshot despite its newer core revision and sends no keys");
            bool expanded = Field<bool>(form, "studioGuideExpanded39"), explicitGuide = Field<bool>(form, "studioGuideExplicit39");
            long beforeGuide = Autoplayer.CurrentDocumentRevision;
            try
            {
                Call(form, "ShowStudioGuide39"); Settle(form);
                var original = Field<Label>(form, "studioSaveStatus3130"); var mirror = Field<Label>(form, "studioGuideSaveStatus3130");
                check((original.Visible || mirror.Visible) && mirror.Visible && mirror.Text == original.Text
                    && mirror.Text == "Черновик сохранён" && mirror.Parent.ClientRectangle.Contains(mirror.Bounds)
                    && Autoplayer.CurrentDocumentRevision == beforeGuide && !Autoplayer.IsPlaying && Field<object>(form, "localPreviewSession") == null,
                    "3130 expanded getting-started guidance retains a visible matching save-state footer without changing the document or starting audio");
            }
            finally
            {
                Set(form, "studioGuideExpanded39", expanded); Set(form, "studioGuideExplicit39", explicitGuide);
                Call(form, "ApplyStudioGuideLayout39");
            }
        }
        finally
        {
            Set(form, "isSelectionPlaying", false); Autoplayer.RestoreDocument(full);
            Set(form, "currentPlaylistEntryPath", association);
            form.UpdateEverything(); Call(form, "RefreshStudioSaveStatus3130");
        }
    }

    private static void CheckLastGame(GraphicalUserInterface form, List<Transport> sessions, Action<bool, string> check)
    {
        Pump(Field<Task>(form, "lastGameLoad3130")); Pump(Field<Task>(form, "lastGameWrite3130"));
        var previousEnvironment = form.PlaybackWindows;
        var previous = Field<LastGameSelection3130>(form, "lastGame3130");
        IntPtr target = Field<IntPtr>(form, "selectedKeyboardTarget"); uint process = Field<uint>(form, "selectedKeyboardTargetProcess");
        long revision = Field<long>(form, "lastGameRevision3130");
        var windows = new Windows(); int count = sessions.Count;
        long document = Autoplayer.CurrentDocumentRevision;
        try
        {
            form.PlaybackWindows = windows;
            Set(form, "selectedKeyboardTarget", IntPtr.Zero); Set(form, "selectedKeyboardTargetProcess", 0u);
            Set(form, "lastGame3130", new LastGameSelection3130 { ProcessName = Windows.ProcessName, WindowTitle = Windows.Title });
            Call(form, "RefreshLastGameButton3130");
            var tools = NeonUiTestRoutes3180.OpenToolsMenu(form);
            var composition = tools.Items.OfType<ToolStripMenuItem>().Single(item => item.Name == "CompositionTools3174");
            composition.ShowDropDown(); Application.DoEvents();
            var reconnect = composition.DropDownItems.OfType<ToolStripMenuItem>().Single(item => item.Name == "ReconnectLastGame3180");
            Application.DoEvents();
            check(reconnect.Enabled && Field<IntPtr>(form, "selectedKeyboardTarget") == IntPtr.Zero
                && windows.CatalogReads == 0 && sessions.Count == count && !Autoplayer.IsPlaying,
                "3130 remembered-game display alone neither probes a window catalog nor reconnects or starts playback");
            reconnect.PerformClick(); tools.Close(); Wait(() => !Field<bool>(form, "reconnectGameBusy3130") && windows.CatalogReads > 0);
            check(Field<IntPtr>(form, "selectedKeyboardTarget") == Windows.Game && Field<uint>(form, "selectedKeyboardTargetProcess") == Windows.ProcessId
                && Autoplayer.CurrentDocumentRevision == document && !Autoplayer.IsPlaying && sessions.Count == count,
                "3130 an explicit Last game click resolves and revalidates the current matching HWND/PID without audio, keyboard execution or document replacement");
        }
        finally
        {
            Pump(Field<Task>(form, "lastGameWrite3130"));
            Set(form, "lastGame3130", previous); Set(form, "lastGameRevision3130", revision + 2);
            Set(form, "selectedKeyboardTarget", target); Set(form, "selectedKeyboardTargetProcess", process);
            form.PlaybackWindows = previousEnvironment;
            Call(form, "RefreshKeyboardTargetControls"); Call(form, "RefreshLastGameButton3130");
        }
    }

    private static void CheckContinueAndUndo(GraphicalUserInterface form, List<Transport> sessions, Action<bool, string> check)
    {
        var library = Field<PlaylistLibrary>(form, "playlistLibrary"); var workspace = Field<PlaylistWorkspace>(form, "playlistWorkspace");
        var versions = Field<StudioVersionHistory>(form, "studioVersionHistory");
        int count = sessions.Count; string previousCollection = workspace.ActiveCollectionId;
        var song = new SongDocument { Notes = new string('1', 100) };
        var secondSong = new SongDocument { Notes = "2345" }; var thirdSong = new SongDocument { Notes = "5432" };
        var import = Task.Run(() => new[] {
            library.AddDocument(song, "Последняя сохранённая работа 3130", "fixture:continue3130:first", "Ноты", null, CancellationToken.None),
            library.AddDocument(secondSong, "Вторая недавняя работа 3130", "fixture:continue3130:second", "Ноты", null, CancellationToken.None),
            library.AddDocument(thirdSong, "Третья недавняя работа 3130", "fixture:continue3130:third", "Ноты", null, CancellationToken.None) });
        Pump(import); var entries = import.Result;
        Pump(Task.Run(() =>
        {
            versions.Save(new StudioDraft { Document = secondSong, RawNotation = secondSong.Notes, Title = entries[1].Title,
                Source = entries[1].Source, PlaylistPath = library.ResolvePath(entries[1]) }, "Проверочное состояние", CancellationToken.None);
            versions.Save(new StudioDraft { Document = thirdSong, RawNotation = thirdSong.Notes, Title = entries[2].Title,
                Source = entries[2].Source, PlaylistPath = library.ResolvePath(entries[2]) }, "Проверочное состояние", CancellationToken.None);
            workspace.SaveSession(new PlaylistSessionState { Revision = workspace.Snapshot.Session.Revision + 10,
                OpenedId = entries[0].Id, SelectedId = entries[0].Id, PositionMs = 1000 });
        }));
        Autoplayer.RestoreDocument(new SongDocument()); Set(form, "currentPlaylistEntryPath", "");
        Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
        form.UpdateEverything(); Field<Button>(form, "neonAdd3180").Focus(); Call(form, "RefreshStudioFlow3130");
        Wait(() => Field<bool>(form, "studioContinueLoaded3130") && !Field<bool>(form, "studioContinueLoading3130"));
        var choices = Field<StudioContinueChoice3130[]>(form, "studioContinueChoices3130");
        check(Field<Panel>(form, "studioContinueCard3130").Visible && choices.Length == 3 && choices[0].Id == entries[0].Id
            && choices[0].Details.Contains("0:01") && sessions.Count == count && !Autoplayer.IsPlaying,
            "3130 empty Studio shows the last saved position and distinct recent works without starting any playback");
        Pump(Task.Run(() => workspace.SaveSession(new PlaylistSessionState { Revision = workspace.Snapshot.Session.Revision + 10,
            OpenedId = entries[1].Id, SelectedId = entries[1].Id, PositionMs = 0 })));
        Field<Button[]>(form, "studioContinueOpen3130")[0].PerformClick();
        Wait(() => !Field<bool>(form, "importBusy") && Field<string>(form, "currentPlaylistEntryPath") == library.ResolvePath(entries[0]));
        Call(form, "RefreshStudioFlow3130");
        check(!Field<Panel>(form, "studioContinueCard3130").Visible
            && form.PlaylistPositionProvider != null && Math.Abs(form.PlaylistPositionProvider() - 1000) < 1
            && sessions.Count == count && !Autoplayer.IsPlaying,
            "3130 clicking a displayed Continue row restores that captured composition and position even when a newer global session was saved afterwards; position="
            + (form.PlaylistPositionProvider == null ? -1 : form.PlaylistPositionProvider())
            + ", cardVisible=" + Field<Panel>(form, "studioContinueCard3130").Visible);

        var association = (PlaylistEntry)Call(form, "CurrentPlaylistAssociation39");
        check(association != null && association.Id == entries[0].Id,
            "3180 a restored composition retains its matching descriptive source even when it is neither a URL nor a Windows path");
        string capturedSource = Field<string>(form, "currentPlaylistSource");
        long capturedRevision = Autoplayer.CurrentDocumentRevision;
        try
        {
            Set(form, "currentPlaylistSource", "fixture:continue3130:different-source");
            Call(form, "RefreshNeonDocument3180");
            check(Call(form, "CurrentPlaylistAssociation39") == null
                && Field<string>(form, "currentPlaylistEntryPath") == library.ResolvePath(entries[0])
                && Autoplayer.CurrentDocumentRevision == capturedRevision && sessions.Count == count && !Autoplayer.IsPlaying,
                "3180 an unresolvable different source safely drops only the display association without changing the document, path or playback");
        }
        finally { Set(form, "currentPlaylistSource", capturedSource); Call(form, "RefreshNeonDocument3180"); }

        string original = workspace.Create("Источник удаления 3130", new[] { entries[0].Id, entries[1].Id });
        string other = workspace.Create("Другой открытый список 3130", new[] { entries[2].Id });
        workspace.Select(original); Call(form, "RefreshCollectionChoices"); Call(form, "RefreshPlaylistSongsList"); AwaitView(form);
        Call(form, "SelectPlaylistId", entries[1].Id);
        Pump((Task)Call(form, "RemoveCollectionMembershipAsync")); AwaitView(form);
        var receipt = Field<PlaylistRemovalReceipt3130>(form, "playlistUndoReceipt3130");
        var undoAction = NeonUiTestRoutes3180.OpenPreservedCommand(form, 5);
        check(receipt != null && receipt.CollectionId == original && undoAction.Visible && undoAction.Enabled,
            "3180 committed collection removal exposes the real Undo action in the library menu");
        NeonUiTestRoutes3180.CloseMenus(form);
        CheckVisibleUndoGeometry(form, check);
        var selector = Field<ComboBox>(form, "playlistCollectionChoice");
        int selectedIndex = Enumerable.Range(0, selector.Items.Count).First(i => (selector.Items[i] as PlaylistCollection)?.Id == other);
        var libraryMenu = NeonUiTestRoutes3180.OpenLibraryMenu(form);
        var choose = libraryMenu.Items.OfType<ToolStripMenuItem>().Single(item => item.Name == "NeonSelectCollection3180");
        choose.ShowDropDown(); Application.DoEvents(); choose.DropDownItems[selectedIndex].PerformClick(); libraryMenu.Close();
        Pump(Field<Task>(form, "playlistViewChangeTask")); AwaitView(form);
        NeonUiTestRoutes3180.ClickPreservedCommand(form, 5);
        Wait(() => !Field<bool>(form, "importBusy") && Field<PlaylistRemovalReceipt3130>(form, "playlistUndoReceipt3130") == null);
        AwaitView(form);
        check(workspace.ActiveCollectionId == other
            && workspace.Snapshot.Collections.First(c => c.Id == original).EntryIds.SequenceEqual(new[] { entries[0].Id, entries[1].Id })
            && workspace.Snapshot.Collections.First(c => c.Id == other).EntryIds.SequenceEqual(new[] { entries[2].Id })
            && !NeonUiTestRoutes3180.OpenPreservedCommand(form, 5).Enabled,
            "3180 Undo restores its original collection after a view switch and then becomes unavailable without changing the newly selected collection");
        NeonUiTestRoutes3180.CloseMenus(form);

        workspace.Select(original); Call(form, "RefreshCollectionChoices"); Call(form, "RefreshPlaylistSongsList"); AwaitView(form);
        Call(form, "SelectPlaylistId", entries[0].Id); Call(form, "CapturePlaylistPlaybackSnapshot");
        var queue = Field<PlaylistPlaybackOrder>(form, "activePlaylistOrder"); var remaining = queue.Remaining;
        Field<TextBox>(form, "playlistSearch").Text = entries[1].Title; AwaitView(form); Call(form, "RefreshStudioFlow3130");
        check(ReferenceEquals(queue, Field<PlaylistPlaybackOrder>(form, "activePlaylistOrder")) && queue.Remaining.SequenceEqual(remaining)
            && Field<Label>(form, "studioQueueCaption3130").Text.Contains(entries[1].Title),
            "3130 real library filtering leaves the accepted execution queue and its next-title caption intact");
        Call(form, "ClearPlaylistPlaybackSnapshot"); Field<TextBox>(form, "playlistSearch").Clear();
        workspace.Select(previousCollection); Call(form, "RefreshCollectionChoices"); Call(form, "RefreshPlaylistSongsList"); AwaitView(form);
    }

    private static void CheckVisibleUndoGeometry(GraphicalUserInterface form, Action<bool, string> check)
    {
        var notice = Field<Control>(form, "neonLibrary3180"); var caption = Field<Label>(form, "playlistUndoCaption3130");
        var undo = NeonUiTestRoutes3180.OpenPreservedCommand(form, 5);
        string text = caption.Text;
        Settle(form);
        var controls = new[] { notice, Field<Control>(form, "neonCollection3180"), Field<Control>(form, "neonListHost3180") };
        var bounds = controls.Select(control => control.Bounds).ToArray();
        int changed = 0; EventHandler change = (s, e) => changed++;
        try
        {
            foreach (var control in controls) { control.SizeChanged += change; control.LocationChanged += change; }
            for (int i = 0; i < 100; i++)
            {
                caption.Text = i % 2 == 0 ? "Удалена 1 композиция" : "Убрано из «" + new string('Ш', 150) + "»: 10000";
                Call(form, "RefreshNeonMenus3180");
                notice.PerformLayout();
            }
            check(notice.Visible && changed == 0 && controls.Select((control, i) => control.Bounds == bounds[i]).All(value => value)
                && undo.Visible && undo.Owner.ClientRectangle.Contains(undo.Bounds)
                && TextRenderer.MeasureText(undo.Text, undo.Font, Size.Empty, TextFormatFlags.NoPadding | TextFormatFlags.SingleLine).Width < undo.Width
                && undo.ToolTipText.Contains(caption.Text),
                "3180 the real Undo menu stays readable, exposes its exact receipt and preserves library geometry for short and long collection names");
        }
        finally
        {
            foreach (var control in controls) { control.SizeChanged -= change; control.LocationChanged -= change; }
            caption.Text = text;
            NeonUiTestRoutes3180.CloseMenus(form);
        }
    }

    internal static void CheckCurrentLayout(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var timers = new[] { Field<System.Windows.Forms.Timer>(form, "diagnosticTimer"), Field<System.Windows.Forms.Timer>(form, "studioStateTimer") };
        bool[] enabled = timers.Select(timer => timer.Enabled).ToArray();
        var scope = Field<ComboBox>(form, "studioExecutionScope"); int oldScope = scope.SelectedIndex;
        var page = Field<TabPage>(form, "MainTabPage");
        var play = Field<Button>(form, "neonStart3180"); var pause = Field<Button>(form, "neonPause3180");
        var labels = new[] { Field<Label>(form, "neonVolumeLabel3180"), Field<Label>(form, "neonTime3180"),
            Field<Label>(form, "neonInstruction3180"), Field<Label>(form, "neonFooter3180") };
        string originalPlay = play.Text, originalPause = pause.Text; string[] originalText = labels.Select(label => label.Text).ToArray();
        var controls = new Control[] { play, pause, Field<Control>(form, "neonTransport3180"), Field<Control>(form, "neonSeek3180"),
            Field<Control>(form, "neonVolume3180"), Field<Control>(form, "neonStop3180"),
            Field<Control>(form, "neonNowPlaying3180"), Field<Button>(form, "neonPrevious3180"), Field<Button>(form, "neonNext3180") }
            .Concat(labels).ToArray();
        int geometry = 0, fontsChanged = 0;
        var geometryChanges = new Dictionary<Control, int>();
        EventHandler changed = (s, e) => { geometry++; var control = (Control)s;
            int count; geometryChanges.TryGetValue(control, out count); geometryChanges[control] = count + 1; },
            fontChanged = (s, e) => fontsChanged++;
        try
        {
            foreach (var timer in timers) timer.Stop();
            scope.SelectedIndex = 2; Call(form, "RefreshStudioFlow3130"); Call(form, "ArrangeNeonStudio3180"); Settle(form);
            var bounds = controls.Select(control => control.Bounds).ToArray(); var fonts = controls.Select(control => control.Font).ToArray();
            foreach (var control in controls) { control.LocationChanged += changed; control.SizeChanged += changed; control.FontChanged += fontChanged; }
            string[] captions = { "Играть · F2", "Начать · F2", "Ждём ноты" };
            bool everyCaptionFits = true;
            for (int tick = 0; tick < 180; tick++)
            {
                play.Text = captions[tick % captions.Length];
                pause.Text = tick % 2 == 0 ? "Пауза · F3" : "Продолжить · F3";
                labels[0].Text = tick % 2 == 0 ? "Громкость 0%" : "Громкость 100%";
                labels[1].Text = tick % 2 == 0 ? "0:00 / —" : "12:34:56 / 23:59:59";
                labels[2].Text = "Далее: " + (tick % 2 == 0 ? "Песня" : new string('Ш', 160)) + " · осталось " + tick;
                labels[3].Text = tick % 2 == 0 ? "Удалено: 1" : "Убрано из подборки с очень длинным названием: 10000";
                Call(form, "ArrangeNeonStudio3180"); page.PerformLayout();
                everyCaptionFits &= ButtonTextFits(play) && ButtonTextFits(pause);
            }
            if (geometryChanges.Count > 0)
                Console.WriteLine("PREVIEW_LAYOUT3179 scenario=" + scenario + " events=" + geometry
                    + " controls=" + string.Join(";", geometryChanges.Select(pair => pair.Key.Name + ":" + pair.Value
                        + " before=" + bounds[Array.IndexOf(controls, pair.Key)] + " after=" + pair.Key.Bounds)));
            check(geometry == 0 && controls.Select((control, i) => control.Bounds == bounds[i]).All(value => value)
                && fontsChanged == 0 && controls.Select((control, i) => Equals(control.Font, fonts[i])).All(value => value),
                scenario + ": 180 changing actual start/pause, clock and next-song captions preserve reserved rectangles and fonts");
            var strip = Field<Control>(form, "neonTransport3180");
            var children = strip.Controls.Cast<Control>().Where(control => control.Visible).ToArray();
            Console.WriteLine("PREVIEW_CHILDREN3179 scenario=" + scenario + " strip=" + strip.ClientRectangle
                + " controls=" + string.Join(";", children.Select(child => child.Name + "=" + child.Bounds + " visible=" + child.Visible)));
            check(children.All(child => strip.ClientRectangle.Contains(child.Bounds))
                && !children.SelectMany((left, i) => children.Skip(i + 1).Select(right => left.Bounds.IntersectsWith(right.Bounds))).Any(overlap => overlap),
                scenario + ": the actual shared transport, volume, seek bar, clock and actions fit without overlapping");
            check(play.Parent.ClientRectangle.Contains(play.Bounds) && everyCaptionFits
                && ButtonTextFits(Field<Button>(form, "neonPrevious3180")) && ButtonTextFits(Field<Button>(form, "neonNext3180")),
                scenario + ": reserved start/pause captions and visible Previous/Next glyphs remain readable at the current font and viewport");
        }
        finally
        {
            foreach (var control in controls) { control.LocationChanged -= changed; control.SizeChanged -= changed; control.FontChanged -= fontChanged; }
            play.Text = originalPlay; pause.Text = originalPause;
            for (int i = 0; i < labels.Length; i++) labels[i].Text = originalText[i];
            scope.SelectedIndex = oldScope; Call(form, "RefreshStudioFlow3130");
            for (int i = 0; i < timers.Length; i++) if (enabled[i]) timers[i].Start();
        }
    }

    private static bool ButtonTextFits(Button button)
    {
        var styled = button as StudioButton;
        if (styled != null)
        {
            using (var graphics = styled.CreateGraphics())
            {
                var layout = styled.GetContentLayout3151(graphics);
                if (string.IsNullOrEmpty(styled.Text)) return layout.HasIcon;
                var text = TextRenderer.MeasureText(graphics, styled.Text, styled.Font, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
                return text.Width <= layout.TextBounds.Width && text.Height <= layout.TextBounds.Height;
            }
        }
        return button.Font.Height + button.Padding.Vertical <= button.ClientSize.Height
            && TextRenderer.MeasureText(button.Text, button.Font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Width
                + button.Padding.Horizontal <= button.ClientSize.Width;
    }

    private sealed class Windows : IPlaybackWindowEnvironment, IPlaybackWindowCatalog
    {
        internal static readonly IntPtr Game = new IntPtr(3130);
        internal const uint ProcessId = 2147480000;
        internal const string ProcessName = "pianino_fixture_game", Title = "Controlled game window";
        internal int CatalogReads;
        public IntPtr ForegroundWindow { get { return Game; } }
        public uint CurrentProcessId { get { return 1; } }
        public uint GetProcessId(IntPtr window) { return window == Game ? ProcessId : 0; }
        public bool IsUsableWindow(IntPtr window) { return window == Game; }
        public string GetTitle(IntPtr window) { return window == Game ? Title : ""; }
        public PlaybackWindowChoice[] GetAvailableWindows()
        { Interlocked.Increment(ref CatalogReads); return new[] { new PlaybackWindowChoice { Handle = Game, ProcessId = ProcessId, ProcessName = ProcessName, Title = Title } }; }
    }

    private sealed class Transport : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration cancellation;
        internal bool Started, Disposed, CommandFinished;
        internal int Pauses, Resumes, Seeks;
        internal TaskCompletionSource<bool> NextCommand;
        public double PositionMs { get; set; }
        public double DurationMs { get; set; }
        public bool IsPaused { get; private set; }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument document, CancellationToken token) { return PlayFromAsync(document, 0, false, token); }
        public Task PlayFromAsync(PreparedSongDocument document, double position, CancellationToken token) { return PlayFromAsync(document, position, false, token); }
        public Task PlayFromAsync(PreparedSongDocument document, double position, bool paused, CancellationToken token)
        { Started = true; PositionMs = position; IsPaused = paused; cancellation = token.Register(() => finished.TrySetCanceled()); return finished.Task; }
        public Task PauseAsync() { Pauses++; return Command(() => IsPaused = true); }
        public Task ResumeAsync() { Resumes++; return Command(() => IsPaused = false); }
        public Task SeekAsync(double target) { Seeks++; return Command(() => PositionMs = Math.Max(0, Math.Min(DurationMs, target))); }
        private async Task Command(Action apply)
        { var pending = NextCommand; if (pending != null) await pending.Task; apply(); CommandFinished = true; }
        internal void Release() { NextCommand?.TrySetResult(true); finished.TrySetCanceled(); }
        public void Dispose() { Disposed = true; cancellation.Dispose(); }
    }

    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (var nested in Descendants(child)) yield return nested; } }
    private static void Settle(Control form)
    { for (int i = 0; i < 5; i++) { form.PerformLayout(); Application.DoEvents(); } }
    private static void Mouse(Control control, string method, int x)
    { Call(control, method, new MouseEventArgs(MouseButtons.Left, 1, x, control.Height / 2, 0)); }
    private static void AwaitView(GraphicalUserInterface form)
    { Wait(() => form.PendingPlaylistView311.IsCompleted && !Field<bool>(form, "playlistQueryPending311")); form.PendingPlaylistView311.GetAwaiter().GetResult(); }
    private static T Field<T>(object instance, string name) { return (T)instance.GetType().GetField(name, Private).GetValue(instance); }
    private static void Set(object instance, string name, object value) { instance.GetType().GetField(name, Private).SetValue(instance, value); }
    private static object Call(object instance, string name, params object[] args)
    {
        try { return instance.GetType().GetMethods(Private).Single(method => method.Name == name && method.GetParameters().Length == args.Length).Invoke(instance, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static void Pump(Task task) { if (task == null) return; Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void Wait(Func<bool> condition)
    {
        var clock = Stopwatch.StartNew();
        while (!condition()) { Application.DoEvents(); Thread.Sleep(2); if (clock.ElapsedMilliseconds > 15000) throw new TimeoutException("Studio convenience3130 native operation did not complete."); }
        Application.DoEvents();
    }
}
