using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class StudioGuide39GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("The guide cannot inject input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class Windows : IPlaybackWindowEnvironment
    {
        internal IntPtr Main, Game = new IntPtr(8099);
        public IntPtr ForegroundWindow { get; set; }
        public uint CurrentProcessId { get { return 101; } }
        public uint GetProcessId(IntPtr window) { return window == Game ? 202u : window == Main ? 101u : 0; }
        public bool IsUsableWindow(IntPtr window) { return window == Game || window == Main; }
        public string GetTitle(IntPtr window) { return window == Game ? "Guide fixture game" : "Pianino"; }
    }
    private sealed class ShortcutNativeState : IStudioShortcutNativeState
    {
        public bool IsEnabled(IntPtr window) { return window != IntPtr.Zero; }
        public bool TryGetFocusedWindow(IntPtr owner, out IntPtr focus) { focus = owner; return true; }
        public bool IsDescendant(IntPtr ancestor, IntPtr descendant) { return false; }
    }

    internal static void Run(Action<bool, string> check, string output)
    {
        string folder = Path.Combine(Path.GetTempPath(), "pianino-guide39-" + Guid.NewGuid().ToString("N"));
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE"), oldPlaylist = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        var document = Autoplayer.CaptureDocument(); var oldSink = Autoplayer.KeyboardSink;
        var input = new NoInput(); GraphicalUserInterface form = null; int previewStarts = 0, manualAudioStarts = 0;
        try
        {
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(folder, "settings"));
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", Path.Combine(folder, "playlist"));
            settings.DraftNotation = ""; Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = input;
            form = NewForm();
            form.PreviewSessionFactory = () => { previewStarts++; throw new InvalidOperationException("Opening the monitor is not a preview command."); };
            form.ManualPianoAudioFactory31710 = () => { manualAudioStarts++; throw new InvalidOperationException("Opening the monitor is not a manual-play command."); };
            var guide = Field<Panel>(form, "studioGuidePanel39");
            var tabs = Field<TabControl>(form, "tabControl1");
            check(!guide.Visible && !Field<bool>(form, "studioGuideExpanded39")
                && tabs.SelectedTab == Field<TabPage>(form, "MainTabPage")
                && NeonUiTestRoutes3180.FullyVisible(Field<Control>(form, "studioContinueCard3130"))
                && NeonUiTestRoutes3180.FullyVisible(Field<Label>(form, "studioSaveStatus3130")),
                "a fresh profile starts with the approved empty welcome card and persistent save state without automatic playback");
            Save(form, output, "studio-first-start");
            OpenGuide(form);
            check(guide.Visible && Field<bool>(form, "studioGuideExpanded39")
                && Field<Label>(form, "studioGuideIntro39").Text.Contains("Откройте композицию")
                && Field<Label>(form, "studioGuideIntro39").Text.Contains("автоматически")
                && Field<Label>(form, "studioGuideIntro39").Text.Contains("ждать ваши ноты")
                && Field<Label[]>(form, "studioGuideStepHints39")[0].Text.Contains("MIDI")
                && Field<Button>(form, "studioGuideOpen39").Enabled && Field<Button>(form, "studioGuideWindow39").Enabled
                && !Field<Button>(form, "studioGuidePlay39").Enabled && !Field<LinkLabel>(form, "studioGuideMonitor39").Enabled
                && Field<ToolStripMenuItem>(form, "studioGuideManualMenu39").Enabled && input.Calls == 0 && !Autoplayer.IsPlaying,
                "the actual Tools help action reveals all three next steps and cannot offer playback before music exists");
            var libraryMenu = NeonUiTestRoutes3180.OpenLibraryMenu(form);
            var shuffle = libraryMenu.Items.OfType<ToolStripMenuItem>().Single(item => item.Name == "NeonShuffle3180");
            bool shuffleReachable = shuffle.Visible && shuffle.Enabled == Field<CheckBox>(form, "playlistShuffle").Enabled
                && shuffle.Checked == Field<CheckBox>(form, "playlistShuffle").Checked;
            libraryMenu.Close();
            var libraryTabs = NeonUiTestRoutes3180.Named<StudioSegment3180>(form, "NeonLibraryTabs3180");
            int priorLibraryTab = libraryTabs.SelectedIndex;
            libraryTabs.SelectItem(2); Application.DoEvents();
            bool queueReachable = NeonUiTestRoutes3180.FullyVisible(libraryTabs)
                && Field<ListBox>(form, "neonQueueList3180").Visible;
            libraryTabs.SelectItem(priorLibraryTab); Application.DoEvents();
            var libraryToggle = NeonUiTestRoutes3180.Named<Button>(form, "NeonLibraryToggle3180");
            if (libraryToggle.Visible) libraryToggle.PerformClick();
            var guideSave = Field<Label>(form, "studioGuideSaveStatus3130");
            check(shuffleReachable && queueReachable && guide.Visible
                && NeonUiTestRoutes3180.FullyVisible(guideSave)
                && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180")),
                "help keeps its save state and shared player visible, while the compact library exposes real Queue and Shuffle actions");
            Save(form, output, "studio-guide-opened");

            ClickGuideButton(form, "studioGuideHide39"); Pump(Field<Task>(form, "layoutPreferenceWrite"));
            string path = Path.Combine(folder, "settings", "workspace", "interface.json");
            check(!guide.Visible && Field<Control>(form, "neonScoreHost3180").Visible
                && NeonUiTestRoutes3180.FullyVisible(Field<Label>(form, "studioSaveStatus3130"))
                && new JavaScriptSerializer().Deserialize<StudioLayoutPreference>(File.ReadAllText(path)).GuideDismissed,
                "Hide restores the composition card and persists the guide preference without starting music");
            OpenGuide(form);
            check(guide.Visible, "the visible Tools / How to start action reopens a dismissed guide");

            ClickGuideChoice(form, "studioGuideManualMenu39");
            var editor = Field<NotationEditor>(form, "NoteTextBox"); editor.Text = "123 [tu]";
            Pump((Task)Call(form, "FlushEditorAsync")); Call(form, "RefreshStudioOverview39");
            check(!guide.Visible && editor.Visible && Autoplayer.CurrentNotation.Contains("123") && !Autoplayer.IsPlaying,
                "the guide manual-entry command uses the real editor and folds away after notes are entered");
            string notation = Autoplayer.CurrentNotation; long revision = Autoplayer.CurrentDocumentRevision;
            OpenGuide(form);
            ClickGuideChoice(form, "studioGuideCatalogMenu39"); Pump(Field<Task>(form, "studioTabTransitionTask"));
            check(tabs.SelectedTab == Field<TabPage>(form, "MidiFilesTabPage") && Autoplayer.CurrentNotation == notation
                && Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying,
                "the guide catalog command opens the actual MIDI catalog without replacing or starting the Studio document");

            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Pump(Field<Task>(form, "studioTabTransitionTask"));
            OpenGuide(form);
            var windows = new Windows { Main = form.Handle, ForegroundWindow = form.Handle }; form.PlaybackWindows = windows;
            form.ShortcutNativeState = new ShortcutNativeState();
            int countdown = 0;
            form.StudioCountdownDelay = (milliseconds, token) => { token.ThrowIfCancellationRequested(); countdown++; windows.ForegroundWindow = windows.Game; return Task.CompletedTask; };
            ClickGuideButton(form, "studioGuideWindow39"); Pump(Field<Task>(form, "targetSelectionTask"));
            Call(form, "RefreshStudioGuide39");
            check(countdown == 3 && Field<IntPtr>(form, "selectedKeyboardTarget") == windows.Game
                && Field<Label>(form, "studioGuideWindowHint39").Text.Contains("Окно выбрано") && input.Calls == 0 && !Autoplayer.IsPlaying,
                "step two runs the real three-second target-selection flow without sending notes or launching playback");
            windows.ForegroundWindow = form.Handle;
            ClickGuideButton(form, "studioGuidePlay39"); Application.DoEvents();
            check(!guide.Visible && NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Focused && input.Calls == 0 && !Autoplayer.IsPlaying,
                "step three focuses the single existing Play button and requires a separate explicit playback click");

            OpenGuide(form);
            var monitor = Field<LinkLabel>(form, "studioGuideMonitor39");
            CatalogUi3180Fixture.Reach(monitor);
            if (!NeonUiTestRoutes3180.FullyVisible(monitor)) throw new InvalidOperationException("The guide preview link is clipped.");
            typeof(LinkLabel).GetMethod("OnLinkClicked", Private).Invoke(monitor, new object[] { new LinkLabelLinkClickedEventArgs(monitor.Links[0]) });
            Pump(Field<Task>(form, "studioTabTransitionTask"));
            check(tabs.SelectedTab == Field<TabPage>(form, "PianoOnlineTabPage") && previewStarts == 0
                && manualAudioStarts == 0 && input.Calls == 0 && !Autoplayer.IsPlaying,
                "opening the monitor from the guide never starts preview sound, manual sound or external playback");
            var startKey = Field<Keys>(form, "startKey"); var pauseKey = Field<Keys>(form, "pauseKey");
            var stopKey = Field<Keys>(form, "stopKey");
            var hooked = Field<GlobalKeyboardHook>(form, "gkh").HookedKeys;
            check(Field<bool>(form, "studioTransportAllowed") && hooked.Count == 3
                && hooked.Contains(startKey) && hooked.Contains(pauseKey) && hooked.Contains(stopKey),
                "Preview registers Start/Pause/Stop for the actual shared transport without starting an output merely by opening the page");
            foreach (IntPtr foreground in new[] { form.Handle, windows.Game })
            {
                windows.ForegroundWindow = foreground;
                IntPtr ignored;
                var snapshot = Field<StudioShortcutSnapshot>(form, "studioShortcutSnapshot");
                check(CanRouteShortcut(form, startKey, foreground) && CanRouteShortcut(form, stopKey, foreground)
                    && snapshot.TryRoute(startKey, false, out ignored) && snapshot.TryRoute(stopKey, false, out ignored)
                    && snapshot.TryRoute(pauseKey, false, out ignored),
                    "idle Preview routes the configured shared transport shortcuts in both UI and native snapshots from "
                    + (foreground == form.Handle ? "Studio" : "the selected game"));
            }
            windows.ForegroundWindow = form.Handle;
            object pauseOwner = Call(form, "CapturePauseOwner31710");
            Pump((Task)Call(form, "ToggleActivePause31710Async", pauseOwner));
            Pump((Task)Call(form, "ToggleActivePause31710Async", pauseOwner));
            check(pauseOwner == null && Call(form, "CapturePauseOwner31710") == null
                && !NeonUiTestRoutes3180.Named<Button>(form, "NeonPause3180").Enabled
                && previewStarts == 0 && manualAudioStarts == 0 && input.Calls == 0 && !Autoplayer.IsPlaying,
                "repeated idle Pause commands after guide navigation cannot start sound or create a playback session");

            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Pump(Field<Task>(form, "studioTabTransitionTask"));
            OpenGuide(form);
            foreach (bool compact in new[] { false, true })
            {
                Pump((Task)Call(form, "ChangeStudioDensity39Async", compact)); form.PerformLayout(); Application.DoEvents();
                Button[] steps = { Field<Button>(form, "studioGuideOpen39"), Field<Button>(form, "studioGuideWindow39"), Field<Button>(form, "studioGuidePlay39") };
                var hints = Field<Label[]>(form, "studioGuideStepHints39");
                bool reachable = true;
                foreach (Control control in steps.Cast<Control>().Concat(hints).Concat(new Control[] {
                    Field<Label>(form, "studioGuidePreviewHint39"), monitor }))
                {
                    CatalogUi3180Fixture.Reach(control);
                    reachable &= NeonUiTestRoutes3180.FullyVisible(control);
                }
                check(steps.All(button => button.Visible && button.Height == steps[0].Height && button.Top == steps[0].Top
                    && button.Left >= 0 && button.Right <= button.Parent.ClientSize.Width)
                    && hints.All(label => label.Height >= label.GetPreferredSize(new Size(label.Width, 0)).Height)
                    && reachable && !guide.HorizontalScroll.Visible
                    && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180")),
                    (compact ? "compact" : "comfortable") + " help steps retain complete wrapped hints, reachable vertical scrolling and an uncovered shared player");
                guide.AutoScrollPosition = Point.Empty; Application.DoEvents();
                Save(form, output, compact ? "studio-guide-compact" : "studio-guide-comfortable");
            }
            check(Autoplayer.CurrentNotation == notation && Autoplayer.CurrentDocumentRevision == revision
                && input.Calls == 0 && previewStarts == 0 && manualAudioStarts == 0,
                "guide navigation, layout changes and target selection preserve the entire song and produce no keyboard or audio events");
            ClickGuideButton(form, "studioGuideHide39"); Pump(Field<Task>(form, "layoutPreferenceWrite"));
            DisposeForm(form); form = null;
            Autoplayer.RestoreDocument(new SongDocument()); settings.DraftNotation = "";
            form = NewForm();
            check(Field<StudioLayoutPreference>(form, "studioLayoutPreference").GuideDismissed && !Field<Panel>(form, "studioGuidePanel39").Visible,
                "a new application instance restores the dismissed guide preference for the same profile");
            OpenGuide(form);
            check(Field<Panel>(form, "studioGuidePanel39").Visible && input.Calls == 0 && !Autoplayer.IsPlaying,
                "the stored preference never prevents manually reopening help and never launches playback on restart");
        }
        finally
        {
            if (form != null) DisposeForm(form);
            Autoplayer.RestoreDocument(document); Autoplayer.KeyboardSink = oldSink;
            foreach (var pair in savedSettings) pair.Key.SetValue(settings, pair.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", oldProfile); Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldPlaylist);
            try { if (Directory.Exists(folder)) Directory.Delete(folder, true); } catch (IOException) { }
        }
    }

    private static void OpenGuide(GraphicalUserInterface form)
    {
        var menu = NeonUiTestRoutes3180.OpenToolsMenu(form);
        menu.Items.Cast<ToolStripItem>().Single(item => item.Text == "Как начать").PerformClick();
        menu.Close(); Pump(Field<Task>(form, "studioTabTransitionTask")); Application.DoEvents();
    }
    private static void ClickGuideButton(GraphicalUserInterface form, string field)
    {
        var button = Field<Button>(form, field); CatalogUi3180Fixture.Reach(button);
        if (!NeonUiTestRoutes3180.FullyVisible(button) || !button.Enabled)
            throw new InvalidOperationException("The guide button is not reachable: " + field);
        button.PerformClick(); Application.DoEvents();
    }
    private static void ClickGuideChoice(GraphicalUserInterface form, string field)
    {
        var button = Field<Button>(form, "studioGuideOpen39"); CatalogUi3180Fixture.Reach(button); button.PerformClick();
        var item = Field<ToolStripMenuItem>(form, field);
        if (!item.Visible || !item.Enabled || item.Owner == null || !item.Owner.Visible)
            throw new InvalidOperationException("The real guide choice is not exposed: " + field);
        item.PerformClick(); ((ToolStripDropDown)item.Owner).Close(); Application.DoEvents();
    }

    private static GraphicalUserInterface NewForm()
    {
        var form = new GraphicalUserInterface(); Set(form, "onlineAutomaticEnabled", false); Field<IDisposable>(form, "gkh").Dispose();
        form.Show(); form.MinimumSize = Size.Empty; form.ClientSize = new Size(1008, 601); Application.DoEvents();
        Call(form, "RefreshStudioOverview39"); return form;
    }
    private static void DisposeForm(GraphicalUserInterface form)
    {
        Pump((Task)Call(form, "StopManagedPlaybackAsync")); Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
        Pump(Field<Task>(form, "layoutPreferenceWrite"));
        Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
        Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
        Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); form.Hide(); form.Dispose(); Application.DoEvents();
    }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args) { return target.GetType().GetMethod(name, Private).Invoke(target, args); }
    private static bool CanRouteShortcut(GraphicalUserInterface form, Keys key, IntPtr foreground)
    { return (bool)Call(form, "CanRouteStudioShortcut", key, foreground, IntPtr.Zero); }
    private static void Pump(Task task)
    {
        var clock = Stopwatch.StartNew();
        while (!task.IsCompleted) { if (clock.ElapsedMilliseconds > 15000) throw new TimeoutException("Guide GUI operation did not finish."); Application.DoEvents(); Thread.Sleep(5); }
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
    private static void Save(Form form, string folder, string name)
    {
        if (string.IsNullOrEmpty(folder)) return;
        form.Refresh(); Application.DoEvents(); Directory.CreateDirectory(folder);
        using (var image = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        { using (var graphics = Graphics.FromImage(image)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize); image.Save(Path.Combine(folder, name + ".png"), ImageFormat.Png); }
    }

    private static bool FitsIn(Control child, Control parent)
    { return parent.ClientRectangle.Contains(new Rectangle(parent.PointToClient(child.PointToScreen(Point.Empty)), child.Size)); }
}
