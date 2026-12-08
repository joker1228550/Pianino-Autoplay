using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class StudioHotkeyRegressionTests
{
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Hotkey policy tests cannot inject input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    private sealed class Windows : IPlaybackWindowEnvironment
    {
        internal IntPtr Main, Game = new IntPtr(8001), Other = new IntPtr(8002), Dialog = new IntPtr(8003);
        internal uint GameProcess = 202;
        internal bool GameOpen = true;
        public IntPtr ForegroundWindow { get; set; }
        public uint CurrentProcessId { get { return 101; } }
        public uint GetProcessId(IntPtr window)
        { return window == Game ? GameProcess : window == Main || window == Dialog ? CurrentProcessId : window == Other ? 303u : 0; }
        public bool IsUsableWindow(IntPtr window)
        { return window == Game ? GameOpen : window == Main || window == Other || window == Dialog; }
        public string GetTitle(IntPtr window) { return window == Game ? "Fixture game" : "Fixture window"; }
    }

    internal static void Run(Action<bool, string> check)
    {
        CheckPhysicalEdges(check);
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0)
            .ToDictionary(p => p, p => p.GetValue(settings, null));
        SongDocument oldDocument = Autoplayer.CaptureDocument();
        IKeyboardSink oldSink = Autoplayer.KeyboardSink;
        bool oldAutomatic = Autoplayer.AutoTuneKeyboard, oldLoop = Autoplayer.Loop;
        KeyboardPlaybackMode oldMode = Autoplayer.KeyboardMode;
        var keyboard = new NoKeyboard();
        GraphicalUserInterface form = null;
        settings.DraftNotation = ""; settings.StartHotkey = "F2"; settings.StopHotkey = "F4"; settings.PauseHotkey = "F3"; settings.PauseHotkeyMigrationVersion31710 = 1;
        Autoplayer.KeyboardSink = keyboard;
        Autoplayer.RestoreDocument(new SongDocument());
        try
        {
            form = new GraphicalUserInterface();
            Set(form, "onlineAutomaticEnabled", false);
            Field<IDisposable>(form, "gkh").Dispose();
            form.Show(); Application.DoEvents();
            var windows = new Windows { Main = form.Handle, ForegroundWindow = form.Handle };
            form.PlaybackWindows = windows;
            Autoplayer.RestoreDocument(new SongDocument { Notes = "123" }); form.UpdateEverything();
            // This suite specifically verifies game-keyboard routing. The R2
            // destination/method are real saved preferences, so select them
            // explicitly rather than inheriting another fixture's local mode.
            Field<StudioSegment3180>(form, "neonDestination3180").SelectItem(0, false);
            Field<StudioSegment3180>(form, "neonMode3180").SelectItem(0, false);
            CheckPages(form, windows, keyboard, check);
            PrepareIdleGameShortcutSurface3180(form, windows, keyboard, check);
            CheckWindowPolicy(form, windows, keyboard, check);
            CheckSelectedF2Target3180(form, windows, keyboard, check);
            CheckGlobalCatalogCancellation(form, check);
            CheckTargetSelection(form, windows, keyboard, check);
            CheckCancellationAndRaces(form, windows, keyboard, check);
            check(keyboard.Calls == 0 && !Autoplayer.IsPlaying,
                "all Studio shortcut policy scenarios complete without external key injection or MIDI output");
        }
        finally
        {
            if (form != null)
            {
                Set(form, "playbackCancellation", null); Set(form, "playbackTask", Task.FromResult(0));
                Set(form, "importCancellation", null); Set(form, "importBusy", false);
                Set(form, "localPreviewCancellation", null); Set(form, "localPreviewTask", Task.FromResult(0));
                Pump((Task)Call(form, "StopManagedPlaybackAsync"));
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose();
                Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                form.Hide(); form.Dispose();
            }
            Autoplayer.FocusValidator = null; Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink;
            Autoplayer.AutoTuneKeyboard = oldAutomatic; Autoplayer.KeyboardMode = oldMode; Autoplayer.Loop = oldLoop;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
        }
    }

    private static void CheckPhysicalEdges(Action<bool, string> check)
    {
        using (var hook = new GlobalKeyboardHook(false))
        {
            var data = new GlobalKeyboardHook.KeyboardHookData { VirtualKey = (uint)Keys.F2 };
            int presses = 0;
            hook.KeyDown += (sender, args) => { presses++; args.Handled = true; };
            hook.HookedKeys.Add(Keys.F2);
            bool first = hook.ProcessKeyMessage(0x100, data);
            bool repeat = hook.ProcessKeyMessage(0x100, data);
            bool released = hook.ProcessKeyMessage(0x101, data);
            check(first && repeat && released && presses == 1,
                "one physical shortcut press dispatches once and balances repeats/release");
            hook.HookedKeys.Clear();
            bool inactive = hook.ProcessKeyMessage(0x100, data);
            hook.HookedKeys.Add(Keys.F2);
            bool heldOnReturn = hook.ProcessKeyMessage(0x100, data);
            hook.ProcessKeyMessage(0x101, data);
            check(!inactive && !heldOnReturn && presses == 1,
                "holding a key on another page and returning to Studio cannot synthesize a new Play press");
            hook.ProcessKeyMessage(0x100, data); hook.HookedKeys.Clear();
            bool oldUp = hook.ProcessKeyMessage(0x101, data);
            bool newDown = hook.ProcessKeyMessage(0x100, data); hook.ProcessKeyMessage(0x101, data);
            check(oldUp && !newDown && presses == 2,
                "leaving Studio balances an already accepted key pair but never captures a fresh inactive-page press");
            hook.HookedKeys.Add(Keys.F2); data.Flags = 0x10;
            check(!hook.ProcessKeyMessage(0x100, data) && !hook.ProcessKeyMessage(0x101, data) && presses == 2,
                "synthetic keyboard events cannot recursively trigger Studio shortcuts");
        }
    }

    private static void CheckPages(GraphicalUserInterface form, Windows windows, NoKeyboard keyboard, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        var main = Field<TabPage>(form, "MainTabPage");
        var monitor = Field<TabPage>(form, "PianoOnlineTabPage");
        windows.ForegroundWindow = windows.Main;
        foreach (TabPage page in tabs.TabPages)
        {
            if (page == main) continue;
            tabs.SelectedTab = page; Pump(Field<Task>(form, "studioTabTransitionTask"));
            Call(form, "PublishStudioShortcutSnapshot");
            bool startSurface = page == monitor;
            check(CanRoute(form, Keys.F2, windows.Main) == startSurface
                && CanRoute(form, Keys.F4, windows.Main) == startSurface
                && Field<GlobalKeyboardHook>(form, "gkh").HookedKeys.Count == (startSurface ? 3 : 0),
                "3180 idle routing exposes F2/F3/F4 only on Studio or Preview; current page " + page.Name);
            using (var importing = new CancellationTokenSource())
            using (var previewing = new CancellationTokenSource())
            {
                Set(form, "importCancellation", importing); Set(form, "importBusy", true);
                Set(form, "localPreviewCancellation", previewing);
                Set(form, "localPreviewTask", Task.CompletedTask);
                // Production owners publish before awaiting. The injected owner
                // must obey the same publication boundary in this policy test.
                Call(form, "PublishStudioShortcutSnapshot");
                KeyEventArgs play = Press(form, Keys.F2), stop = Press(form, Keys.F4);
                WaitFor(() => previewing.IsCancellationRequested, "global playback Stop on " + page.Name);
                Application.DoEvents();
                check(play.Handled == startSurface && stop.Handled && !importing.IsCancellationRequested
                    && previewing.IsCancellationRequested && Field<CancellationTokenSource>(form, "playbackCancellation") == null
                    && tabs.SelectedTab == page && CanRoute(form, Keys.F3, windows.Main)
                    && Field<GlobalKeyboardHook>(form, "gkh").HookedKeys.Count == (startSurface ? 3 : 2) && keyboard.Calls == 0,
                    "3180 active music accepts global Pause/Stop on " + page.Name
                    + " without launching a busy score, canceling an independent import or changing the page");
                Set(form, "importCancellation", null); Set(form, "importBusy", false); Set(form, "localPreviewCancellation", null);
                Call(form, "SetDocumentBusyControls");
                Call(form, "PublishStudioShortcutSnapshot");
            }
        }
        tabs.SelectedTab = main;
        for (int i = 0; i < 6; i++) { tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage"); tabs.SelectedTab = main; }
        var keys = Field<GlobalKeyboardHook>(form, "gkh").HookedKeys;
        check(keys.Count == 3 && keys.Distinct().Count() == 3 && keys.Contains(Keys.F2) && keys.Contains(Keys.F3) && keys.Contains(Keys.F4),
            "repeated page switches restore exactly the three Studio bindings without duplicate registrations");
        tabs.SelectedTab = monitor; Pump(Field<Task>(form, "studioTabTransitionTask"));
        check(Field<Button>(form, "neonStart3180").Visible && Field<Button>(form, "neonStart3180").Text.Contains("F2")
            && Field<Button>(form, "neonPause3180").Visible && Field<Button>(form, "neonPause3180").Text.Contains("F3")
            && Field<Button>(form, "neonStop3180").Visible && Field<Button>(form, "neonStop3180").Text.Contains("F4"),
            "3180 Preview exposes the real shared transport with its actual configured shortcuts");
        tabs.SelectedTab = main;
    }

    private static void PrepareIdleGameShortcutSurface3180(GraphicalUserInterface form, Windows windows,
        NoKeyboard keyboard, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
        Pump(Field<Task>(form, "studioTabTransitionTask"));
        windows.ForegroundWindow = windows.Main;
        bool idle = form.NeonActivePlaybackOwner3180 == null && !Autoplayer.IsPlaying
            && !(bool)Call(form, "IsDocumentBusy") && !(bool)Call(form, "IsAnythingPlaying")
            && Field<CancellationTokenSource>(form, "targetSelectionCancellation") == null
            && Field<object>(form, "localPreviewEditorRequest3163") == null
            && !Field<bool>(form, "neonStartPending3180") && keyboard.Calls == 0;
        check(idle, "3180 page-routing fixture retires every injected playback owner before the independent game-shortcut scenarios");
        if (!idle) throw new InvalidOperationException("Game-shortcut fixture still has an active operation after CheckPages.");

        // CheckPages intentionally publishes local-preview owners. The shared
        // transport correctly adopts their Local destination, so this separate
        // game-policy scenario must choose Game/Automatic again through the real
        // segments. Do not change production source tracking to hide this state.
        var destination = Field<StudioSegment3180>(form, "neonDestination3180");
        var mode = Field<StudioSegment3180>(form, "neonMode3180");
        destination.SelectItem(0); mode.SelectItem(0);
        Call(form, "SetDocumentBusyControls");
        Call(form, "PublishStudioShortcutSnapshot");
        bool gameReady = destination.SelectedIndex == 0 && mode.SelectedIndex == 0
            && Field<Button>(form, "neonStart3180").Visible && Field<Button>(form, "neonStart3180").Enabled;
        check(gameReady, "3180 window-policy checks explicitly select the visible idle Game/Automatic transport after local-owner routing");
        if (!gameReady) throw new InvalidOperationException("Game-shortcut fixture cannot select the actual idle Game/Automatic controls.");
    }

    private static void CheckWindowPolicy(GraphicalUserInterface form, Windows windows, NoKeyboard keyboard, Action<bool, string> check)
    {
        Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "MainTabPage");
        windows.ForegroundWindow = windows.Main;
        Set(form, "selectedKeyboardTarget", IntPtr.Zero); Set(form, "selectedKeyboardTargetProcess", 0u);
        KeyEventArgs unselected = Press(form, Keys.F2); Application.DoEvents();
        check(unselected.Handled && Field<CancellationTokenSource>(form, "playbackCancellation") == null
            && Field<Label>(form, "PlaylistStatusLabel").Text == "Сначала выберите игру: нажмите «Выбрать окно» в Студии."
            && Field<CancellationTokenSource>(form, "targetSelectionCancellation") == null
            && !Field<bool>(form, "keyboardTargetCapturePending") && keyboard.Calls == 0,
            "first F2 in Studio gives explicit target-selection guidance instead of starting input into an arbitrary window");
        windows.ForegroundWindow = windows.Other;
        check(!Press(form, Keys.F2).Handled && !Press(form, Keys.F4).Handled,
            "an unselected external window never has transport keys intercepted");
        Call(form, "RememberKeyboardTarget", windows.Game);
        check(CanRoute(form, Keys.F2, windows.Game) && CanRoute(form, Keys.F4, windows.Game)
            && CanRoute(form, Keys.F2, windows.Main) && CanRoute(form, Keys.F4, windows.Main),
            "Studio and its explicitly selected game window authorize both transport commands");
        check(!CanRoute(form, Keys.F2, windows.Other) && !CanRoute(form, Keys.F4, windows.Other)
            && !CanRoute(form, Keys.F2, windows.Dialog) && !CanRoute(form, Keys.F4, windows.Dialog),
            "unrelated windows and same-process modal windows cannot authorize transport commands");
        form.Enabled = false;
        check(!CanRoute(form, Keys.F2, windows.Main) && !CanRoute(form, Keys.F4, windows.Game),
            "a disabled dialog owner cannot consume Studio transport shortcuts");
        form.Enabled = true;
        windows.ForegroundWindow = windows.Main;
        Set(form, "startKey", Keys.A); Set(form, "stopKey", Keys.B); Call(form, "UpdateHotkeyCaptions");
        // Use the same text-entry controller as the visible Add Music action;
        // focus on a hidden/reparented editor is not a typing scenario.
        form.Activate();
        Call(form, "BeginStudioManualEntry39");
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        var nativeEditor = Field<RichTextBox>(editor, "editor");
        bool editorFocused = editor.Visible && editor.Enabled && !editor.ReadOnly && editor.Focus();
        Application.DoEvents();
        // NotationEditor is a UserControl whose Focus() delegates to this
        // real RichTextBox. Wrapper.Focused is false during valid text input.
        bool startRoutedWhileTyping = CanRoute(form, Keys.A, windows.Main);
        bool stopRoutedWhileTyping = CanRoute(form, Keys.B, windows.Main);
        bool typingProtected = editorFocused && editor.ContainsFocus && nativeEditor.Focused
            && nativeEditor.Handle == editor.TextHandle && !editor.ReadOnly && !nativeEditor.ReadOnly
            && !startRoutedWhileTyping && !stopRoutedWhileTyping;
        if (!typingProtected) Console.WriteLine("TYPING DIAGNOSTIC visible=" + editor.Visible + "; enabled=" + editor.Enabled
            + "; focusAccepted=" + editorFocused + "; containsFocus=" + editor.ContainsFocus + "; nativeFocused=" + nativeEditor.Focused
            + "; readOnly=" + nativeEditor.ReadOnly + "; startRouted=" + startRoutedWhileTyping + "; stopRouted=" + stopRoutedWhileTyping);
        check(typingProtected,
            "custom letter shortcuts do not consume normal typing in the editable Studio score");
        Set(form, "startKey", Keys.F2); Set(form, "stopKey", Keys.F4); Call(form, "UpdateHotkeyCaptions");
        windows.GameProcess++;
        check(!CanRoute(form, Keys.F2, windows.Game) && !(bool)Call(form, "IsCapturedTargetCurrent", windows.Game, 202u),
            "a recycled window handle belonging to another process is rejected");
        windows.GameProcess = 202; windows.GameOpen = false;
        check(!CanRoute(form, Keys.F2, windows.Game), "a closed target must be selected again before a shortcut can start input");
        windows.GameOpen = true; windows.ForegroundWindow = windows.Other;
        check(!(bool)Call(form, "IsCapturedTargetCurrent", windows.Game, 202u),
            "the worker focus validator rejects a selected game once another window is foreground");
        windows.ForegroundWindow = windows.Main;
    }

    private static void CheckTargetSelection(GraphicalUserInterface form, Windows windows, NoKeyboard keyboard, Action<bool, string> check)
    {
        int countdowns = 0;
        form.StudioCountdownDelay = (ms, token) =>
        { token.ThrowIfCancellationRequested(); countdowns++; if (countdowns == 3) windows.ForegroundWindow = windows.Game; return Task.FromResult(0); };
        Pump((Task)Call(form, "SelectKeyboardTargetAsync"));
        check(countdowns == 3 && Field<IntPtr>(form, "selectedKeyboardTarget") == windows.Game
            && Field<uint>(form, "selectedKeyboardTargetProcess") == 202 && keyboard.Calls == 0
            && Field<Label>(form, "keyboardTargetLabel").Text.Contains("Fixture game"),
            "explicit target selection captures and names the window after three countdown steps without playing a note");
        form.StudioCountdownDelay = (ms, token) => Task.Delay(Timeout.Infinite, token);
        windows.ForegroundWindow = windows.Main;
        Task selecting = (Task)Call(form, "SelectKeyboardTargetAsync");
        windows.ForegroundWindow = windows.Other;
        KeyEventArgs stop = Press(form, Keys.F4); Pump(selecting);
        check(stop.Handled && Field<CancellationTokenSource>(form, "targetSelectionCancellation") == null
            && Field<IntPtr>(form, "selectedKeyboardTarget") == windows.Game && keyboard.Calls == 0,
            "F4 cancels an explicitly armed target countdown and preserves the previous selection");
        windows.ForegroundWindow = windows.Main;
        selecting = (Task)Call(form, "SelectKeyboardTargetAsync");
        Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        Pump(selecting); Pump(Field<Task>(form, "studioTabTransitionTask"));
        check(Field<CancellationTokenSource>(form, "targetSelectionCancellation") == null
            && !Field<bool>(form, "keyboardTargetCapturePending"),
            "leaving Studio cancels target capture before any later foreground window can be accepted");
        Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "MainTabPage");
    }

    private static void CheckSelectedF2Target3180(GraphicalUserInterface form, Windows windows, NoKeyboard keyboard, Action<bool, string> check)
    {
        var previousDelay = form.StudioCountdownDelay;
        var order = Field<StudioShortcutOrder3123>(form, "studioShortcutOrder3123");
        long acceptedEpoch = order.CaptureStart();
        int steps = 0;
        Call(form, "RememberKeyboardTarget", windows.Game);
        windows.ForegroundWindow = windows.Main;
        // From the owner UI, F2 may offer the normal return countdown, but
        // cannot replace the explicitly selected game with a different HWND.
        form.StudioCountdownDelay = (milliseconds, token) =>
        {
            token.ThrowIfCancellationRequested();
            if (++steps == 3) windows.ForegroundWindow = windows.Other;
            return Task.CompletedTask;
        };
        try
        {
            KeyEventArgs play = Press(form, Keys.F2);
            WaitFor(() => steps == 3 && !Field<bool>(form, "neonStartPending3180")
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null, "selected-target F2 countdown");
            var issue = Field<UserFacingIssue3130>(form, "studioIssue3130");
            var footer = Field<Label>(form, "neonFooter3180");
            // Errors keep a concise visible summary and their exact diagnostic
            // in the existing issue model; raw details are not the label text.
            bool selectedTargetRetained = play.Handled && Field<IntPtr>(form, "selectedKeyboardTarget") == windows.Game
                && Field<uint>(form, "selectedKeyboardTargetProcess") == windows.GameProcess
                && issue != null && issue.Details.Contains("выбранная цель сохранена")
                && (issue.Actions & UserFacingIssueActions3130.SelectGame) != 0
                && footer.Visible && footer.Text == issue.DisplayText
                && order.IsCurrent(acceptedEpoch) && keyboard.Calls == 0 && !Autoplayer.IsPlaying;
            if (!selectedTargetRetained) Console.WriteLine("F2 TARGET DIAGNOSTIC handled=" + play.Handled
                + "; target=" + Field<IntPtr>(form, "selectedKeyboardTarget") + "; process=" + Field<uint>(form, "selectedKeyboardTargetProcess")
                + "; epochCurrent=" + order.IsCurrent(acceptedEpoch) + "; keys=" + keyboard.Calls + "; playing=" + Autoplayer.IsPlaying
                + "; footerVisible=" + footer.Visible + "; footer=" + footer.Text + "; details=" + (issue == null ? "<none>" : issue.Details));
            check(selectedTargetRetained,
                "3180 F2 from Studio retains the exact selected HWND/process and accepted epoch; another window after the countdown cannot receive input");
        }
        finally
        {
            form.StudioCountdownDelay = previousDelay;
            windows.ForegroundWindow = windows.Main;
            Pump((Task)Call(form, "StopStudioPlaybackAsync"));
            Call(form, "SetDocumentBusyControls");
        }
    }

    private static void CheckGlobalCatalogCancellation(GraphicalUserInterface form, Action<bool, string> check)
    {
        var originalFetcher = Field<Func<Uri, CancellationToken, Task<string>>>(form, "onlineCatalogFetcher");
        var originalReady = Field<Func<bool>>(form, "onlineCatalogSessionReady");
        var response = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        int requests = 0;
        CancellationToken transfer = CancellationToken.None;
        var tabs = Field<TabControl>(form, "tabControl1");
        string document = Autoplayer.CurrentNotation;
        // The preceding selected-target scenario leaves its real terminal
        // playback error. Canceling a separate catalog read must restore that
        // exact state, not erase it to manufacture a generic Ready label.
        Call(form, "SetDocumentBusyControls");
        object playbackIdentity = Field<object>(form, "neonPlaybackOwner3180");
        var playbackActivity = form.NeonPlaybackActivity3180;
        int playbackOrigin = form.NeonPlaybackOrigin3180;
        string playbackTitle = form.NeonPlaybackTitle3180;
        bool playbackTerminal = Field<bool>(form, "neonPlaybackTerminal3180");
        string playbackOutcome = Field<string>(form, "neonPlaybackOutcome3180");
        string priorHeader = Field<Label>(form, "studioStateLabel").Text;
        bool baselineIdle = form.NeonActivePlaybackOwner3180 == null && !Field<bool>(form, "importBusy")
            && Field<CancellationTokenSource>(form, "onlineCatalogReadCancellation") == null
            && !Field<bool>(form, "onlineAutomaticPending") && !Field<System.Windows.Forms.Timer>(form, "onlineDebounce").Enabled
            && (playbackActivity == StudioNavigationActivity3180.Error
                ? playbackTerminal && priorHeader.Contains("Ошибка")
                : playbackActivity == StudioNavigationActivity3180.None && priorHeader.Contains("Готово"));
        try
        {
            Set(form, "onlineCatalogSessionReady", (Func<bool>)(() => true));
            Set(form, "onlineCatalogFetcher", (Func<Uri, CancellationToken, Task<string>>)((uri, token) =>
            { requests++; transfer = token; return response.Task; }));
            Pump(Field<Task>(form, "onlineRestoreTask"));
            Pump((Task)Call(form, "SelectOnlineViewAsync", 0));
            Set(form, "onlineAutomaticEnabled", true);
            tabs.SelectedTab = Field<TabPage>(form, "MidiFilesTabPage");
            Field<TextBox>(form, "onlineSearch").Text = "global-cancel-first";
            Task loading = (Task)Call(form, "LoadOnlineCatalogRequestAsync", new OnlineSequencerCatalogQuery
            { Search = "global-cancel-first", Page = 1, Sort = 1, Period = 4, Filter = 3 });
            WaitFor(() => requests == 1, "first catalog request");
            Field<TextBox>(form, "onlineSearch").Text = "global-cancel-newer";
            check(Field<bool>(form, "onlineAutomaticPending") && transfer.IsCancellationRequested && !loading.IsCompleted,
                "a newer automatic search waits behind cancellation of a slow prior catalog read"
                + "; pending=" + Field<bool>(form, "onlineAutomaticPending") + ", canceled=" + transfer.IsCancellationRequested
                + ", completed=" + loading.IsCompleted + ", mode=" + Field<int>(form, "onlineViewMode"));
            Button cancel = Field<Button>(form, "studioOperationCancelButton");
            WaitFor(() => cancel.Visible && cancel.Enabled, "global Cancel visibility");
            cancel.PerformClick(); Application.DoEvents();
            check(!Field<bool>(form, "onlineAutomaticPending") && !Field<System.Windows.Forms.Timer>(form, "onlineDebounce").Enabled
                && transfer.IsCancellationRequested,
                "the visible global Cancel clears the pending search and its timer as well as the active catalog request");
            response.TrySetResult("<html><body>late canceled response</body></html>"); Pump(loading);
            var timer = Stopwatch.StartNew();
            while (timer.ElapsedMilliseconds < 650) { Application.DoEvents(); Thread.Sleep(1); }
            bool importCleared = !Field<bool>(form, "importBusy");
            bool pendingCleared = !Field<bool>(form, "onlineAutomaticPending");
            bool debounceStopped = !Field<System.Windows.Forms.Timer>(form, "onlineDebounce").Enabled;
            bool readRetired = Field<CancellationTokenSource>(form, "onlineCatalogReadCancellation") == null;
            bool cancelHidden = !cancel.Visible, documentUnchanged = Autoplayer.CurrentNotation == document;
            bool noPlaybackOwner = form.NeonActivePlaybackOwner3180 == null;
            bool identityUnchanged = ReferenceEquals(playbackIdentity, Field<object>(form, "neonPlaybackOwner3180"));
            bool activityUnchanged = form.NeonPlaybackActivity3180 == playbackActivity;
            bool originUnchanged = form.NeonPlaybackOrigin3180 == playbackOrigin;
            bool titleUnchanged = form.NeonPlaybackTitle3180 == playbackTitle;
            bool terminalUnchanged = Field<bool>(form, "neonPlaybackTerminal3180") == playbackTerminal;
            bool outcomeUnchanged = Field<string>(form, "neonPlaybackOutcome3180") == playbackOutcome;
            string restoredHeader = Field<Label>(form, "studioStateLabel").Text;
            bool headerRestored = restoredHeader == priorHeader;
            Console.WriteLine("CATALOG CANCEL DIAGNOSTIC baselineIdle=" + baselineIdle + "; requests=" + requests
                + "; importCleared=" + importCleared + "; pendingCleared=" + pendingCleared
                + "; debounceStopped=" + debounceStopped + "; readRetired=" + readRetired
                + "; loadingCompleted=" + loading.IsCompleted + "; cancelHidden=" + cancelHidden
                + "; documentUnchanged=" + documentUnchanged + "; noPlaybackOwner=" + noPlaybackOwner
                + "; identityUnchanged=" + identityUnchanged + "; activityUnchanged=" + activityUnchanged
                + "; activityBefore=" + playbackActivity + "; activityAfter=" + form.NeonPlaybackActivity3180
                + "; originUnchanged=" + originUnchanged + "; titleUnchanged=" + titleUnchanged
                + "; terminalUnchanged=" + terminalUnchanged + "; outcomeUnchanged=" + outcomeUnchanged
                + "; headerRestored=" + headerRestored + "; headerBefore=" + priorHeader + "; headerAfter=" + restoredHeader);
            check(baselineIdle && requests == 1 && importCleared && pendingCleared && debounceStopped
                && readRetired && loading.IsCompleted && cancelHidden && documentUnchanged && noPlaybackOwner
                && identityUnchanged && activityUnchanged && originUnchanged && titleUnchanged
                && terminalUnchanged && outcomeUnchanged && headerRestored,
                "a late read followed by the debounce interval cannot restart a globally canceled search or modify Studio, and restores the exact independent playback state after clearing global loading");
        }
        finally
        {
            response.TrySetCanceled();
            Set(form, "onlineAutomaticEnabled", false);
            Call(form, "CancelOnlineCatalogRequest", true);
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            Set(form, "onlineCatalogFetcher", originalFetcher); Set(form, "onlineCatalogSessionReady", originalReady);
        }
    }

    private static void CheckCancellationAndRaces(GraphicalUserInterface form, Windows windows, NoKeyboard keyboard, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        var main = Field<TabPage>(form, "MainTabPage");
        var monitor = Field<TabPage>(form, "PianoOnlineTabPage");
        windows.ForegroundWindow = windows.Game;
        using (var playback = new CancellationTokenSource())
        using (var import = new CancellationTokenSource())
        {
            Set(form, "playbackCancellation", playback); Set(form, "playbackTask", Task.FromResult(0));
            Set(form, "importCancellation", import);
            KeyEventArgs stop = Press(form, Keys.F4); Application.DoEvents();
            check(stop.Handled && playback.IsCancellationRequested && !import.IsCancellationRequested,
                "F4 in the selected game cancels the Studio session without canceling a separate import");
            Set(form, "playbackCancellation", null); Set(form, "importCancellation", null);
        }
        using (var playback = new CancellationTokenSource())
        {
            Set(form, "playbackCancellation", playback); Set(form, "playbackTask", Task.FromResult(0));
            Set(form, "isPlaylistPlaying", true);
            tabs.SelectedTab = monitor;
            check(!playback.IsCancellationRequested && ReferenceEquals(playback, Field<CancellationTokenSource>(form, "playbackCancellation"))
                && Field<bool>(form, "isPlaylistPlaying"),
                "3180 navigation to Preview preserves the exact keyboard/playlist owner before queued continuations run");
            Pump(Field<Task>(form, "studioTabTransitionTask"));
            KeyEventArgs stopAfterNavigation = Press(form, Keys.F4);
            WaitFor(() => playback.IsCancellationRequested, "global Stop after navigation");
            Application.DoEvents();
            check(stopAfterNavigation.Handled && playback.IsCancellationRequested && tabs.SelectedTab == monitor && keyboard.Calls == 0,
                "3180 an explicit F4 after navigation cancels that retained owner without returning to Studio");
            Set(form, "playbackCancellation", null); Set(form, "isPlaylistPlaying", false);
            Call(form, "PublishStudioShortcutSnapshot");
        }
        tabs.SelectedTab = main; windows.ForegroundWindow = windows.Game;
        KeyEventArgs delayedPlay = Press(form, Keys.F2);
        tabs.SelectedTab = monitor; Application.DoEvents();
        check(delayedPlay.Handled && tabs.SelectedTab == monitor && Field<CancellationTokenSource>(form, "playbackCancellation") == null
            && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null,
            "a Play event queued before a page switch cannot reopen Studio, start preview or begin a keyboard session");
        tabs.SelectedTab = main; windows.ForegroundWindow = windows.Game;
        delayedPlay = Press(form, Keys.F2); windows.ForegroundWindow = windows.Other; Application.DoEvents();
        check(delayedPlay.Handled && Field<CancellationTokenSource>(form, "playbackCancellation") == null && keyboard.Calls == 0,
            "a foreground change between native shortcut and UI dispatch invalidates the queued Play");
        windows.ForegroundWindow = windows.Game;
        KeyEventArgs delayedStop = Press(form, Keys.F4);
        tabs.SelectedTab = monitor; tabs.SelectedTab = main;
        using (var newerSession = new CancellationTokenSource())
        {
            Set(form, "playbackCancellation", newerSession); Set(form, "playbackTask", Task.FromResult(0));
            Application.DoEvents();
            check(delayedStop.Handled && !newerSession.IsCancellationRequested,
                "an old queued Stop cannot cancel a new Studio generation after leaving and returning");
            Set(form, "playbackCancellation", null);
        }
        windows.ForegroundWindow = windows.Main;
        Call(form, "SetDocumentBusyControls");
    }

    private static bool CanRoute(GraphicalUserInterface form, Keys key, IntPtr window)
    {
        object[] arguments = { key, window, IntPtr.Zero };
        return (bool)form.GetType().GetMethod("CanRouteStudioShortcut", BindingFlags.Instance | BindingFlags.NonPublic).Invoke(form, arguments);
    }
    private static KeyEventArgs Press(GraphicalUserInterface form, Keys key)
    { var args = new KeyEventArgs(key); Call(form, "GKS_KeyDown", form, args); return args; }
    private static void Pump(Task task)
    {
        var timer = Stopwatch.StartNew();
        while (!task.IsCompleted && timer.ElapsedMilliseconds < 10000) { Application.DoEvents(); Thread.Sleep(1); }
        if (!task.IsCompleted) throw new TimeoutException("Studio transport test did not finish.");
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
    private static void WaitFor(Func<bool> ready, string description)
    {
        var timer = Stopwatch.StartNew();
        while (!ready() && timer.ElapsedMilliseconds < 10000) { Application.DoEvents(); Thread.Sleep(1); }
        if (!ready()) throw new TimeoutException(description);
    }
    private static object Call(object value, string name, params object[] arguments)
    {
        try { return value.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(value, arguments); }
        catch (TargetInvocationException error) { throw error.InnerException; }
    }
    private static T Field<T>(object value, string name)
    {
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
        FieldInfo field = value.GetType().GetField(name, flags);
        if (field != null) return (T)field.GetValue(value);
        PropertyInfo property = value.GetType().GetProperty(name, flags);
        if (property != null) return (T)property.GetValue(value, null);
        throw new MissingMemberException(value.GetType().FullName, name);
    }
    private static void Set(object value, string name, object data)
    { value.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(value, data); }
}
