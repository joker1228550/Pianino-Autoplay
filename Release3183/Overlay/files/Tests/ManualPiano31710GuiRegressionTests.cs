using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

// Real WinForms controls/message loop and the production passive-input path.
// Foreground identities, hook delivery and audio device are controlled fixtures:
// this verifies local input state, never receipt or audible sound in a game.
internal static class ManualPiano31710GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        SongDocument savedDocument = Autoplayer.CaptureDocument(); IKeyboardSink savedSink = Autoplayer.KeyboardSink;
        int savedScale = StudioTheme.TextScalePercent; bool savedCompact = StudioTheme.Compact;
        bool savedCrossThread = Control.CheckForIllegalCrossThreadCalls;
        GraphicalUserInterface form = null; GlobalKeyboardHook hook = null; KeyboardHookTestPlatform platform = null;
        var sink = new NoInput(); var audio = new List<Audio>();
        settings.DraftNotation = ""; settings.StartHotkey = "F2"; settings.PauseHotkey = "F3";
        settings.StopHotkey = "F4"; settings.PauseHotkeyMigrationVersion31710 = 1;
        Autoplayer.KeyboardSink = sink;
        try
        {
            Control.CheckForIllegalCrossThreadCalls = true;
            form = new GraphicalUserInterface(); Set(form, "onlineAutomaticEnabled", false);
            Field<GlobalKeyboardHook>(form, "gkh").Dispose(); form.Show(); Application.DoEvents();
            var windows = new ShortcutTestWindows { Main = form.Handle, ForegroundWindow = form.Handle };
            var native = new ShortcutTestNativeState { Owner = form.Handle, Focus = form.Handle };
            form.PlaybackWindows = windows; form.ShortcutNativeState = native;
            platform = new KeyboardHookTestPlatform(); hook = new GlobalKeyboardHook(platform); Set(form, "gkh", hook);
            hook.KeyDown += (KeyEventHandler)Delegate.CreateDelegate(typeof(KeyEventHandler), form, "GKS_KeyDown");
            hook.PhysicalKeyChanged31710 += (EventHandler<GlobalKeyboardHook.PhysicalKeyEventArgs31710>)Delegate.CreateDelegate(
                typeof(EventHandler<GlobalKeyboardHook.PhysicalKeyEventArgs31710>), form, "ManualPhysicalKeyChanged31710");
            form.ManualPianoAudioFactory31710 = () => { var value = new Audio(); audio.Add(value); return value; };
            form.PreviewSessionFactory = () => { throw new InvalidOperationException("Manual mode must not open automatic preview."); };
            Restore(form, FixtureSong());
            Set(form, "lastLoadedSongTitle", "Ручная практика · выбранная композиция");
            var tabs = Field<TabControl>(form, "tabControl1");
            var preview = Field<PianoKeyboardControl>(form, "PianoKeyboardPreview");
            var mainKeys = Field<PianoKeyboardControl>(form, "manualStudioKeyboard31710");
            form.MinimumSize = Size.Empty;
            // Simulate Stop between the global transport's accepted intent and
            // the child manual starter. This is the real production entry point,
            // not a reimplementation of its epoch comparison.
            var order = Field<StudioShortcutOrder3123>(form, "studioShortcutOrder3123");
            foreach (bool local in new[] { true, false })
            {
                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
                long acceptedStart = order.CaptureStart(); order.RecordStop();
                int audioBefore = audio.Count;
                Pump((Task)Call(form, "StartManualPianoWithOrder3180Async", local, acceptedStart));
                check(Session(form) == null && Field<CancellationTokenSource>(form, "manualPianoCancellation31710") == null
                    && audio.Count == audioBefore && sink.Calls == 0,
                    "3180 stale accepted " + (local ? "local" : "game") + " manual start cannot recapture a new epoch after Stop or create audio/input owners");
            }
            foreach (int percent in new[] { 100, 125 })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Compact = false; StudioTheme.Apply(form);
                Call(form, "ApplyStudioDensity39"); form.ClientSize = new Size(1008, 601); Application.DoEvents();
                tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage"); windows.ForegroundWindow = windows.Main;
                Task local = (Task)Call(form, "StartManualPiano31710Async", true);
                Wait(() => Session(form) != null); var session = Session(form); Audio player = audio.Last();
                check(player.Started && session.SourceNotation == Autoplayer.CurrentNotation && session.Timeline.Voices.Count > 0
                    && !Field<Button>(form, "PianoOnlineStartButton").Enabled && preview.PhysicalKeyLabels31710 && sink.Calls == 0,
                    percent + "%: manual preview owns the selected score, disables automatic Play and opens only its local piano stream");
                Chord(platform); Wait(() => session.ActiveCount == 3);
                for (int repeat = 0; repeat < 100; repeat++) Send(platform, Keys.D2, true);
                Application.DoEvents();
                check(session.AttackCount == 3 && player.OnCount == 3 && player.Held.Count == 3
                    && Low(preview).SetEquals(new[] { '1', 'q' }) && High(preview).SetEquals(new[] { '2' }),
                    percent + "%: real GUI input path shows a red physical chord with latched Shift and no autorepeat attacks");
                CheckPanel(Field<ManualPianoPanel31710>(form, "manualPreviewPanel31710"), check, percent + "% preview");
                CheckPreviewGeometry31710(form, check, percent + "% preview");
                CheckKeyboardMaterial3180(preview, new[] { 36, 39, 53 }, check, percent + "% preview held", "keyboard-preview-" + percent + "-held.png");
                SaveScreenshot(form, "manual-preview-" + percent + "-red.png");
                var volume = Field<TrackBar>(form, "previewVolume"); volume.Value = 23;
                check(Math.Abs(player.Volume - .23f) < .00001 && audio.Last() == player,
                    percent + "%: existing volume slider updates the same live manual preview stream");
                Tap(platform, Keys.F3); Wait(() => session.IsPaused);
                double paused = session.PositionMs; Thread.Sleep(35);
                check(session.PositionMs == paused && session.ActiveCount == 0 && player.Held.Count == 0
                    && Low(preview).Count == 0 && High(preview).Count == 0,
                    percent + "%: F3 pauses the same manual session at its position and clears red keys and local voices");
                SaveScreenshot(form, "manual-preview-" + percent + "-paused.png");
                Tap(platform, Keys.F3); Wait(() => !session.IsPaused);
                Send(platform, Keys.D2, true); Application.DoEvents();
                check(session.AttackCount == 3 && session.ActiveCount == 0,
                    percent + "%: a still-held autorepeating key cannot revive a note after manual resume");
                Send(platform, Keys.W, true); // queued down; deliberately do not pump UI
                Call(form, "ToggleManualPianoPause31710"); Call(form, "ToggleManualPianoPause31710"); Application.DoEvents();
                check(session.AttackCount == 3 && session.ActiveCount == 0,
                    percent + "%: a queued key-down from before Pause cannot attack after the UI has already resumed");
                Send(platform, Keys.W, false); Application.DoEvents();
                Call(form, "ToggleManualPianoPause31710"); Send(platform, Keys.E, true);
                Call(form, "ToggleManualPianoPause31710"); Application.DoEvents();
                check(session.AttackCount == 3 && session.ActiveCount == 0,
                    percent + "%: a key-down queued while paused stays silent if delivery is delayed until after Resume");
                Send(platform, Keys.E, false); Application.DoEvents();
                ReleaseChord(platform); Send(platform, Keys.D2, true); Wait(() => session.ActiveCount == 1); Send(platform, Keys.D2, false);
                object priorOwner = Call(form, "CapturePauseOwner31710");
                int beforeTyping = session.AttackCount;
                var textInput = Field<Control>(form, "PianoOnlineNoteTextBox");
                textInput.Focus(); Call(form, "RefreshManualPianoClock31710");
                Send(platform, Keys.Q, true); Send(platform, Keys.Q, false); Application.DoEvents();
                check(ReferenceEquals(session, Session(form)) && !session.IsEnded && session.AttackCount == beforeTyping
                    && session.ActiveCount == 0 && player.Held.Count == 0,
                    percent + "%: typing in the notation/search surface releases held audio but preserves the manual owner and accepted chord");
                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
                Pump(Field<Task>(form, "studioTabTransitionTask"));
                check(ReferenceEquals(session, Session(form)) && !player.Disposed && session.AttackCount == beforeTyping,
                    percent + "%: switching pages preserves the local manual score and session identity");
                var search = Field<TextBox>(form, "playlistSearch");
                // At this real small viewport the library is a drawer. A user
                // opens it before focusing its genuine search input.
                var libraryToggle = Field<Button>(form, "neonLibraryToggle3180");
                bool openedLibrary = !search.Visible;
                if (openedLibrary) { libraryToggle.PerformClick(); Application.DoEvents(); }
                bool searchFocused = search.Focus();
                var beforeSearch = session.CaptureStepState();
                Tap(platform, Keys.Q); Application.DoEvents();
                check(searchFocused && search.Focused && session.AttackCount == beforeTyping
                    && ReferenceEquals(session, Session(form)) && session.CaptureStepState().GroupIndex == beforeSearch.GroupIndex
                    && session.CaptureStepState().CompletedPitches.SequenceEqual(beforeSearch.CompletedPitches),
                    percent + "%: real playlist search typing after navigation cannot attack or satisfy the retained manual chord"
                    + "; searchVisible=" + search.Visible + ", focused=" + searchFocused + "/" + search.Focused
                    + ", attacks=" + session.AttackCount + "/" + beforeTyping);
                if (openedLibrary) { libraryToggle.PerformClick(); Application.DoEvents(); }
                bool mainFocused = mainKeys.Focus();
                Send(platform, Keys.A, true); Wait(() => session.ActiveCount == 1);
                check(mainFocused && mainKeys.Focused && mainKeys.Visible && Low(mainKeys).Contains('a')
                    && Field<int>(form, "neonPlaybackOrigin3180") == 7 && ReferenceEquals(session, Session(form))
                    && Field<Label>(form, "manualStudioCaption31710").Text == Field<Label>(form, "manualPreviewCaption31710").Text
                    && Field<Label>(form, "manualStudioClock31710").Text == Field<Label>(form, "manualPreviewClock31710").Text,
                    percent + "%: the real Main keyboard accepts local input from a Preview-owned session with synchronized progress and unchanged origin");
                Send(platform, Keys.A, false); Application.DoEvents();
                Pump((Task)Call(form, "StopManualPiano31710Async")); Pump(local);
                check(player.Disposed && session.IsEnded && Low(preview).Count == 0 && High(preview).Count == 0,
                    percent + "%: explicit Stop after navigation retires the captured manual owner and releases all keys");
                check(Field<bool>(form, "neonPlaybackTerminal3180") && Field<string>(form, "neonPlaybackOutcome3180") == "Исполнение остановлено",
                    percent + "%: an explicit manual Stop publishes the stopped outcome for its exact global transport owner");

                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
                Field<Button>(form, "neonStart3180").Focus(); Call(form, "RememberKeyboardTarget", windows.Game);
                windows.ForegroundWindow = windows.Game;
                Task game = (Task)Call(form, "StartManualPiano31710Async", false);
                Wait(() => Session(form) != null); session = Session(form);
                Pump((Task)Call(form, "ToggleActivePause31710Async", priorOwner));
                check(!session.IsPaused && audio.Last() == player && !Autoplayer.IsPlaying && sink.Calls == 0,
                    percent + "%: main manual mode creates no automatic input/audio and a stale prior-session F3 cannot affect it");
                Chord(platform); Wait(() => session.ActiveCount == 3);
                check(Low(mainKeys).SetEquals(new[] { '1', 'q' }) && High(mainKeys).SetEquals(new[] { '2' }) && sink.Calls == 0,
                    percent + "%: main Studio displays actual user-down keys in red while all physical keys pass through unchanged");
                CheckPanel(Field<ManualPianoPanel31710>(form, "manualStudioPanel31710"), check, percent + "% main");
                CheckGuideShortcuts31710(form, check, percent + "% main");
                CheckKeyboardMaterial3180(mainKeys, new[] { 36, 39, 53 }, check, percent + "% main held", "keyboard-main-" + percent + "-held.png");
                SaveScreenshot(form, "manual-main-" + percent + "-red.png");
                windows.ForegroundWindow = windows.Main; Call(form, "RefreshManualPianoClock31710");
                check(session.IsPaused && session.ActiveCount == 0 && ReferenceEquals(session, Session(form)),
                    percent + "%: returning to Studio pauses main manual mode and retains the same score and position");
                SaveScreenshot(form, "manual-main-" + percent + "-paused.png");
                int countdown = 0;
                form.StudioCountdownDelay = (milliseconds, token) =>
                { token.ThrowIfCancellationRequested(); if (++countdown == 3) windows.ForegroundWindow = windows.Game; return Task.CompletedTask; };
                Pump((Task)Call(form, "ToggleActivePause31710Async", Call(form, "CapturePauseOwner31710")));
                check(!session.IsPaused && countdown == 3 && ReferenceEquals(session, Session(form)) && sink.Calls == 0,
                    percent + "%: manual Continue reacquires the same game window and resumes without simulated key presses");
                ReleaseChord(platform); Send(platform, Keys.Q, true); Wait(() => session.ActiveCount == 1);
                int attacksBeforeBackground = session.AttackCount;
                windows.ForegroundWindow = windows.Other; Send(platform, Keys.W, true); Send(platform, Keys.W, false);
                Wait(() => session.IsPaused);
                double frozen = session.GuidePositionMs;
                Send(platform, Keys.E, true); Send(platform, Keys.E, false); Application.DoEvents();
                check(ReferenceEquals(session, Session(form)) && !session.IsEnded && session.ActiveCount == 0
                    && session.AttackCount == attacksBeforeBackground && session.GuidePositionMs == frozen
                    && Low(mainKeys).Count == 0 && High(mainKeys).Count == 0 && sink.Calls == 0,
                    percent + "%: foreign foreground pauses the same manual session and accepts no foreign keys");
                windows.ForegroundWindow = windows.Game; Call(form, "RefreshManualPianoClock31710");
                check(session.IsPaused && session.GuidePositionMs == frozen,
                    percent + "%: returning to the captured window does not automatically resume manual practice");
                Pump((Task)Call(form, "ToggleActivePause31710Async", Call(form, "CapturePauseOwner31710")));
                check(!session.IsPaused && ReferenceEquals(session, Session(form)),
                    percent + "%: manual F3 resumes the original practice session");
                windows.GameOpen = false; Call(form, "RefreshManualPianoClock31710");
                Wait(() => Session(form) == null); Pump(game); Send(platform, Keys.Q, false);
                check(session.IsEnded && Low(mainKeys).Count == 0 && High(mainKeys).Count == 0 && sink.Calls == 0,
                    percent + "%: closing the captured game retires manual practice and clears visual keys");
                windows.GameOpen = true;
                windows.ForegroundWindow = windows.Main;
            }
            foreach (int percent in new[] { 100, 125 })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Compact = false; StudioTheme.Apply(form);
                Call(form, "ApplyStudioDensity39"); form.ClientSize = new Size(1008, 601); Application.DoEvents();
                RunWaitingPractice31710(form, platform, windows, audio, sink, percent, true, check);
                RunWaitingPractice31710(form, platform, windows, audio, sink, percent, false, check);
            }
            Restore(form, WaitingSong31710());
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); windows.ForegroundWindow = windows.Main;
            Task mainLocal = (Task)Call(form, "StartManualPiano31710Async", true);
            Wait(() => Session(form) != null);
            var mainLocalSession = Session(form);
            check(mainKeys.Visible && mainKeys.Focused && Field<int>(form, "neonPlaybackOrigin3180") == 0,
                "3180 local manual start on Main focuses the actual visible keyboard only after the panel has been laid out");
            Tap(platform, Keys.D1); Wait(() => mainLocalSession.CaptureStepState().CompletedPitches.Length == 1);
            check(CompletedLow31710(mainKeys).SetEquals(new[] { '1' }) && mainLocalSession.CaptureStepState().IsWaiting,
                "3180 the focused Main keyboard accepts a fresh physical note into the real waiting manual session");
            Pump((Task)Call(form, "StopManualPiano31710Async")); Pump(mainLocal);
            Restore(form, FixtureSong());
            tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
            Task shifted = (Task)Call(form, "StartManualPiano31710Async", true);
            Wait(() => Session(form) != null); var shiftedSession = Session(form);
            Send(platform, Keys.LShiftKey, true); Send(platform, Keys.D2, true); Wait(() => shiftedSession.ActiveCount == 1);
            Send(platform, Keys.LControlKey, true); Tap(platform, Keys.F3); Application.DoEvents();
            check(!shiftedSession.IsPaused && hook.PhysicalOtherModifiersDown,
                "31710 Ctrl+F3 remains excluded even during manual black-key input");
            Send(platform, Keys.LControlKey, false); Send(platform, Keys.D2, false); Send(platform, Keys.D2, true);
            Wait(() => shiftedSession.ActiveCount == 1); Tap(platform, Keys.F3); Wait(() => shiftedSession.IsPaused);
            check(shiftedSession.ActiveCount == 0 && hook.PhysicalModifiersDown && !hook.PhysicalOtherModifiersDown,
                "31710 Shift+F3 can pause a held black piano key without requiring the user to release Shift first");
            Tap(platform, Keys.F3); Wait(() => !shiftedSession.IsPaused);
            Send(platform, Keys.D2, true); Application.DoEvents();
            check(shiftedSession.ActiveCount == 0,
                "31710 Shift+F3 resumes the session while the still-held black key remains silent until a fresh edge");
            Tap(platform, Keys.F4); Wait(() => Session(form) == null); Pump(shifted);
            Send(platform, Keys.D2, false); Send(platform, Keys.LShiftKey, false);
            check(shiftedSession.IsEnded && Low(preview).Count == 0 && High(preview).Count == 0,
                "31710 Shift+F4 stops manual input and clears black keys through the same captured session owner");
            Task hookLoss = (Task)Call(form, "StartManualPiano31710Async", true);
            Wait(() => Session(form) != null); var lostSession = Session(form); Audio lostAudio = audio.Last();
            Send(platform, Keys.Q, true); Wait(() => lostSession.ActiveCount == 1);
            hook.unhook(); Call(form, "RefreshManualPianoClock31710");
            Wait(() => Session(form) == null); Pump(hookLoss);
            check(lostSession.IsEnded && lostAudio.Disposed && lostAudio.Held.Count == 0 && Low(preview).Count == 0 && High(preview).Count == 0,
                "31710 losing the keyboard observer while a note is held stops the session and releases every manual audio/visual key");
            check(hook.LastFailure == null && sink.Calls == 0 && audio.All(value => value.Disposed),
                "31710 native GUI suite finishes with no hook failure, Windows input simulation, or leaked manual audio owner");
        }
        finally
        {
            if (form != null)
            {
                Pump((Task)Call(form, "StopManualPiano31710Async"));
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose(); form.Hide(); form.Dispose();
            }
            hook?.Dispose(); platform?.Dispose(); Autoplayer.KeyboardSink = savedSink; Autoplayer.RestoreDocument(savedDocument);
            StudioTheme.SetTextScale(savedScale); StudioTheme.Compact = savedCompact; Control.CheckForIllegalCrossThreadCalls = savedCrossThread;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
        }
    }

    private static void RunWaitingPractice31710(GraphicalUserInterface form, KeyboardHookTestPlatform platform,
        ShortcutTestWindows windows, List<Audio> audio, NoInput sink, int percent, bool local, Action<bool, string> check)
    {
        Restore(form, WaitingSong31710());
        var tabs = Field<TabControl>(form, "tabControl1");
        var keys = Field<PianoKeyboardControl>(form, local ? "PianoKeyboardPreview" : "manualStudioKeyboard31710");
        var caption = Field<Label>(form, local ? "manualPreviewCaption31710" : "manualStudioCaption31710");
        tabs.SelectedTab = Field<TabPage>(form, local ? "PianoOnlineTabPage" : "MainTabPage");
        windows.ForegroundWindow = windows.Main;
        if (!local)
        {
            Field<Button>(form, "neonStart3180").Focus();
            Call(form, "RememberKeyboardTarget", windows.Game);
            windows.ForegroundWindow = windows.Game;
            form.StudioCountdownDelay = (milliseconds, token) =>
            { token.ThrowIfCancellationRequested(); windows.ForegroundWindow = windows.Game; return Task.CompletedTask; };
        }
        string label = percent + "% " + (local ? "preview" : "main");
        int audioBefore = audio.Count;
        Send(platform, Keys.W, true); // Held before this session publishes its input owner.
        Task playing = (Task)Call(form, "StartManualPiano31710Async", local);
        Wait(() => Session(form) != null && Session(form).IsWaitingForInput);
        var session = Session(form); Audio player = local ? audio.Last() : null;
        Send(platform, Keys.W, true); Application.DoEvents();
        check(session.AttackCount == 0 && session.ActiveCount == 0 && session.CaptureStepState().CompletedPitches.Length == 0,
            label + ": a key already held before manual start cannot become a fresh practice attack through autorepeat");
        Send(platform, Keys.W, false);
        double gatePosition = session.CaptureStepState().GuidePositionMs;
        PumpFor31710(150);
        var waiting = session.CaptureStepState();
        check(waiting.IsWaiting && waiting.GroupIndex == 0 && waiting.GuidePositionMs == gatePosition && gatePosition == 0
            && !session.IsPaused && caption.Text.Contains("Ожидание") && caption.Text.Contains("сыграно 0 из 4"),
            label + ": the selected composition waits at its first onset without silently becoming an F3 pause");
        var guide = Field<ManualPianoPanel31710>(form, local ? "manualPreviewPanel31710" : "manualStudioPanel31710")
            .Controls.OfType<ManualChordGuide3182>().Single();
        check(guide.Visible && guide.Height >= StudioVisuals312.Scale(60, StudioTheme.DpiScale(form))
            && guide.RemainingLabels3182.SequenceEqual(new[] { "1", "2", "Shift+2", "Q" })
            && Field<HashSet<char>>(keys, "manualExpectedLowKeys3182").SetEquals(new[] { '1', '2', 'q' })
            && Field<HashSet<char>>(keys, "manualExpectedHighKeys3182").SetEquals(new[] { '2' }),
            label + ": exact chord is visible as large keycaps and cyan pending physical keys");
        var fixedCue = Field<ManualNextKeys3182>(form, "neonManualNext3182");
        check(NeonUiTestRoutes3180.FullyVisible(fixedCue) && fixedCue.Height >= StudioVisuals312.Scale(39, StudioTheme.DpiScale(form))
            && fixedCue.RemainingLabels3182.SequenceEqual(guide.RemainingLabels3182)
            && !fixedCue.Bounds.IntersectsWith(Field<StudioNeonNowPlaying3180>(form, "neonNowPlaying3180").Bounds),
            label + ": the large next-key cue stays visible inside the fixed player even when preview content scrolls");

        Send(platform, Keys.W, true); Wait(() => session.ActiveCount == 1); PumpFor31710(100);
        waiting = session.CaptureStepState();
        check(waiting.IsWaiting && waiting.GroupIndex == 0 && waiting.CompletedPitches.Length == 0
            && waiting.GuidePositionMs == gatePosition && Low(keys).Contains('w')
            && CompletedLow31710(keys).Count == 0 && CompletedHigh31710(keys).Count == 0,
            label + ": a wrong physical pitch is red while held and cannot advance or complete the waiting score");
        Send(platform, Keys.W, false); Wait(() => session.ActiveCount == 0);
        Tap(platform, Keys.D1); Wait(() => session.CaptureStepState().CompletedPitches.Length == 1);
        check(Low(keys).Count == 0 && High(keys).Count == 0 && CompletedLow31710(keys).SetEquals(new[] { '1' })
            && session.CaptureStepState().IsWaiting && caption.Text.Contains("сыграно 1 из 4"),
            label + ": an accepted pitch remains red after KeyUp, separately from physically held keys");
        check(!guide.RemainingLabels3182.Contains("1") && !Field<HashSet<char>>(keys, "manualExpectedLowKeys3182").Contains('1'),
            label + ": accepted notes are removed from the large next-key guide");
        check(NeonUiTestRoutes3180.FullyVisible(fixedCue) && fixedCue.RemainingLabels3182.SequenceEqual(guide.RemainingLabels3182),
            label + ": fixed cue follows the same current chord without needing to scroll");
        CheckKeyboardMaterial3180(keys, new[] { 36 }, check, label + " accepted", "keyboard-" + (local ? "preview" : "main") + "-" + percent + "-accepted.png");
        Tap(platform, Keys.F3); Wait(() => session.IsPaused);
        Tap(platform, Keys.Q); Application.DoEvents();
        check(!session.CaptureStepState().IsWaiting && session.CaptureStepState().CompletedPitches.Length == 1
            && CompletedLow31710(keys).Contains('1') && caption.Text.StartsWith("Пауза")
            && (player == null || player.Held.Count == 0),
            label + ": explicit F3 pause preserves chord progress, silences voices and rejects otherwise correct new notes");
        SaveScreenshot(form, "manual-wait-" + (local ? "preview" : "main") + "-" + percent + "-paused.png");
        Tap(platform, Keys.F3); Wait(() => !session.IsPaused);
        check(session.CaptureStepState().IsWaiting && session.CaptureStepState().GuidePositionMs == gatePosition
            && session.CaptureStepState().CompletedPitches.Length == 1,
            label + ": F3 resumes the same unfinished chord without skipping its waiting onset");
        Tap(platform, Keys.D2); Wait(() => session.CaptureStepState().CompletedPitches.Length == 2);
        Send(platform, Keys.LShiftKey, true); Send(platform, Keys.D2, true);
        Send(platform, Keys.LShiftKey, false); Send(platform, Keys.D2, false);
        Wait(() => session.CaptureStepState().CompletedPitches.Length == 3 && session.ActiveCount == 0);
        check(CompletedLow31710(keys).SetEquals(new[] { '1', '2' }) && CompletedHigh31710(keys).SetEquals(new[] { '2' })
            && session.CaptureStepState().RemainingPitches.SequenceEqual(new[] { 53 })
            && session.CaptureStepState().GuidePositionMs == gatePosition && caption.Text.Contains("сыграно 3 из 4"),
            label + ": a white key and its Shift pitch count through real release/down edges and retain only current-chord progress");
        CheckPanel(Field<ManualPianoPanel31710>(form, local ? "manualPreviewPanel31710" : "manualStudioPanel31710"),
            check, label + " waiting");
        if (local) CheckPreviewGeometry31710(form, check, label + " waiting");
        else CheckGuideShortcuts31710(form, check, label + " waiting");
        SaveScreenshot(form, "manual-wait-" + (local ? "preview" : "main") + "-" + percent + "-partial.png");
        Send(platform, Keys.D1, true); Wait(() => session.ActiveCount == 1);
        Tap(platform, Keys.Q);
        Wait(() => session.CaptureStepState().GroupIndex == 1 && session.CaptureStepState().IsWaiting);
        for (int repeat = 0; repeat < 20; repeat++) Send(platform, Keys.D1, true);
        PumpFor31710(150);
        waiting = session.CaptureStepState();
        check(waiting.GuidePositionMs == 300 && waiting.CompletedPitches.Length == 0 && waiting.RemainingPitches.SequenceEqual(new[] { 36 })
            && !session.IsPaused && CompletedLow31710(keys).Count == 0 && CompletedHigh31710(keys).Count == 0
            && Low(keys).Contains('1'),
            label + ": the next onset clears old chord progress and a still-held repeated key cannot satisfy its new note");
        Send(platform, Keys.D1, false); Tap(platform, Keys.D1);
        Wait(() => Session(form) == null); Pump(playing);
        check(session.IsEnded && Low(keys).Count == 0 && High(keys).Count == 0
            && CompletedLow31710(keys).Count == 0 && CompletedHigh31710(keys).Count == 0 && sink.Calls == 0
            && (local ? player.Disposed && player.Held.Count == 0 && player.OnCount > 0 : audio.Count == audioBefore),
            label + ": only the fresh correct final note releases completion; preview uses local sound and main sends no simulated input");
        check(!guide.Visible && Field<HashSet<char>>(keys, "manualExpectedLowKeys3182").Count == 0
            && Field<HashSet<char>>(keys, "manualExpectedHighKeys3182").Count == 0,
            label + ": stopping clears both pending-key material and large guide");
        check(!fixedCue.Visible, label + ": fixed cue disappears at session end");
        check(Field<bool>(form, "neonPlaybackTerminal3180") && Field<string>(form, "neonPlaybackOutcome3180") == "Композиция сыграна",
            label + ": musical completion is captured before End and reaches the same global transport owner as a completed outcome");
        windows.ForegroundWindow = windows.Main;
    }

    private static SongDocument WaitingSong31710()
    {
        var notes = new List<TimedNoteEvent>();
        foreach (int pitch in new[] { 36, 38, 39, 53 })
        {
            char character; PianoKeyboardLayout.TryGetCharacter(pitch, out character);
            notes.Add(new TimedNoteEvent { StartMs = 0, DurationMs = 200, Character = character, MidiNoteNumber = pitch, Velocity = 100 });
        }
        notes.Add(new TimedNoteEvent { StartMs = 300, DurationMs = 200, Character = '1', MidiNoteNumber = 36, Velocity = 100 });
        return new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes, DurationMs = 1000 };
    }

    private static SongDocument FixtureSong()
    {
        var notes = new List<TimedNoteEvent>(); int[] pitches = { 36, 39, 53, 60, 64, 67, 72, 76, 79, 84, 88, 96 };
        for (int i = 0; i < pitches.Length; i++)
        {
            char character; PianoKeyboardLayout.TryGetCharacter(pitches[i], out character);
            notes.Add(new TimedNoteEvent { StartMs = i * 4000, DurationMs = 1000, Character = character, MidiNoteNumber = pitches[i], Velocity = 100 });
        }
        return new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes, DurationMs = 60000 };
    }
    private static void Restore(GraphicalUserInterface form, SongDocument document)
    { Autoplayer.RestoreDocument(document); Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1); form.UpdateEverything(); Call(form, "SetDocumentBusyControls"); }
    private static void Chord(KeyboardHookTestPlatform platform)
    { Send(platform, Keys.D1, true); Send(platform, Keys.LShiftKey, true); Send(platform, Keys.D2, true); Send(platform, Keys.LShiftKey, false); Send(platform, Keys.Q, true); }
    private static void ReleaseChord(KeyboardHookTestPlatform platform)
    { Send(platform, Keys.D1, false); Send(platform, Keys.D2, false); Send(platform, Keys.Q, false); Application.DoEvents(); }
    private static void Tap(KeyboardHookTestPlatform platform, Keys key) { Send(platform, key, true); Send(platform, key, false); }
    private static void Send(KeyboardHookTestPlatform platform, Keys key, bool down)
    { platform.Send(down ? 0x100 : 0x101, key).GetAwaiter().GetResult(); }
    private static HashSet<char> Low(PianoKeyboardControl piano) { return Field<HashSet<char>>(piano, "manualLowKeys31710"); }
    private static HashSet<char> High(PianoKeyboardControl piano) { return Field<HashSet<char>>(piano, "manualHighKeys31710"); }
    private static HashSet<char> CompletedLow31710(PianoKeyboardControl piano) { return Field<HashSet<char>>(piano, "manualCompletedLowKeys31710"); }
    private static HashSet<char> CompletedHigh31710(PianoKeyboardControl piano) { return Field<HashSet<char>>(piano, "manualCompletedHighKeys31710"); }
    private static ManualPianoSession31710 Session(GraphicalUserInterface form) { return Field<ManualPianoSession31710>(form, "manualPianoSession31710"); }
    private static void CheckPanel(Control panel, Action<bool, string> check, string label)
    {
        Control[] controls = panel.Controls.Cast<Control>().Where(control => control.Visible && control.Width > 0 && control.Height > 0).ToArray();
        bool contained = controls.All(control => panel.ClientRectangle.Contains(control.Bounds));
        bool separate = true;
        for (int left = 0; left < controls.Length; left++) for (int right = left + 1; right < controls.Length; right++)
            separate &= !controls[left].Bounds.IntersectsWith(controls[right].Bounds);
        bool buttonsFit = controls.OfType<Button>().All(button => button.Width >= button.GetPreferredSize(Size.Empty).Width);
        check(panel.Visible && controls.Length > 0 && contained && separate && buttonsFit && panel.Height >= panel.GetPreferredSize(new Size(panel.Width, 0)).Height,
            label + ": the visible manual panel, caption, clock and physical keyboard have separate contained bounds at 1008×601"
            + (contained && separate && buttonsFit ? "" : "; " + string.Join("; ", controls.Select(control => control.Name + "=" + control.Bounds))));
    }
    private static void CheckPreviewGeometry31710(GraphicalUserInterface form, Action<bool, string> check, string label)
    {
        var manual = Field<ManualPianoPanel31710>(form, "manualPreviewPanel31710");
        var layout = (TableLayoutPanel)manual.Parent;
        var text = Field<Control>(form, "PianoOnlineNoteTextBox");
        Control notation = text.Parent, keyboard = Field<PianoKeyboardControl>(form, "PianoKeyboardPreview").Parent;
        Control player = layout.GetControlFromPosition(0, 4);
        int measured = manual.GetPreferredSize(new Size(manual.Width, 0)).Height;
        int manualRow = layout.GetRow(manual);
        bool fits = notation.Parent == layout && keyboard.Parent == layout
            && notation.Height >= StudioVisuals312.Scale(112, StudioTheme.DpiScale(form))
            && notation.ClientRectangle.Contains(text.Bounds) && text.ClientSize.Height >= text.Font.Height * 2
            && notation.Bottom <= keyboard.Top && keyboard.Bottom <= manual.Top && manual.Bottom <= player.Top
            && layout.RowStyles[manualRow].SizeType == SizeType.Absolute
            && layout.GetRowHeights()[manualRow] == measured && manual.Height == measured;
        check(fits, label + ": notation keeps two readable lines without overlapping the keyboard; the manual row uses its measured height, not the 150px default"
            + (fits ? "" : "; notation=" + notation.Bounds + ", text=" + text.Bounds + ", keyboard=" + keyboard.Bounds
                + ", manual=" + manual.Bounds + ", measured=" + measured + ", player=" + player.Bounds
                + ", rows=" + string.Join(",", layout.GetRowHeights())));
    }
    private static void CheckGuideShortcuts31710(GraphicalUserInterface form, Action<bool, string> check, string label)
    {
        // Approved R2 replaces the hidden legacy guide with one persistent transport.
        var buttons = new[] { Field<Button>(form, "neonStart3180"), Field<Button>(form, "neonPause3180"), Field<Button>(form, "neonStop3180") };
        bool fits = true;
        foreach (Button button in buttons)
        {
            Rectangle whole = button.RectangleToScreen(button.ClientRectangle), visible = whole;
            for (Control parent = button.Parent; parent != null; parent = parent.Parent)
                visible.Intersect(parent.RectangleToScreen(parent.ClientRectangle));
            Size text = TextRenderer.MeasureText(button.Text, button.Font, Size.Empty,
                TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
            fits &= button.Visible && visible.Contains(whole) && text.Width <= button.ClientSize.Width && text.Height <= button.ClientSize.Height;
        }
        fits &= (buttons[0].Text.Contains("F2") || !buttons[0].Enabled && buttons[0].Text == "Ждём ноты")
            && buttons[1].Text.Contains("F3") && buttons[2].Text.Contains("F4")
            && buttons[1].Enabled && buttons[2].Enabled;
        check(fits, label + ": the actual single play/pause/stop transport keeps its captions and active shortcuts inside the viewport"
            + (fits ? "" : "; " + string.Join("; ", buttons.Select(button => button.Name + "=" + button.Bounds + " / " + button.Text))));
    }
    private static void SaveScreenshot(Form form, string name)
    {
        string directory = Environment.GetEnvironmentVariable("PIANINO_MANUAL31710_SCREENSHOTS");
        if (string.IsNullOrEmpty(directory)) return;
        form.PerformLayout(); Application.DoEvents(); Directory.CreateDirectory(directory);
        using (var bitmap = new Bitmap(form.Width, form.Height))
        { form.DrawToBitmap(bitmap, new Rectangle(0, 0, bitmap.Width, bitmap.Height)); bitmap.Save(Path.Combine(directory, name)); }
    }
    private static void CheckKeyboardMaterial3180(PianoKeyboardControl keyboard, int[] redPitches,
        Action<bool, string> check, string label, string name)
    {
        // Capture the real shown production control. Colors check visual meaning;
        // the earlier assertions independently verify its physical-input state.
        using (var image = new Bitmap(Math.Max(1, keyboard.Width), Math.Max(1, keyboard.Height)))
        {
            keyboard.DrawToBitmap(image, new Rectangle(Point.Empty, image.Size));
            float white = image.Width / 36f, height = image.Height - 1;
            Func<int, bool> red = pitch =>
            {
                int index = -1; bool black = false;
                for (int i = 0; i < 36; i++)
                {
                    int natural = 36 + i / 7 * 12 + new[] { 0, 2, 4, 5, 7, 9, 11 }[i % 7];
                    if (pitch == natural) { index = i; break; }
                    if (i < 35 && i % 7 != 2 && i % 7 != 6 && pitch == natural + 1) { index = i; black = true; break; }
                }
                if (index < 0) return false;
                var bounds = black
                    ? new RectangleF((index + 1) * white - white * .26f, height * .08f, white * .52f, height * .43f)
                    : new RectangleF(index * white + white * .13f, height * .64f, white * .7f, height * .2f);
                return PixelsMatch3180(image, bounds, color => color.R > color.G + 45 && color.R > color.B + 20) >= 3;
            };
            var idle = new RectangleF(35 * white + white * .13f, height * .64f, white * .7f, height * .2f);
            bool blueMaterial = PixelsMatch3180(image, idle, color => color.B > color.R + 22 && color.G > color.R + 10) >= 3;
            check(keyboard.Visible && keyboard.PhysicalKeyLabels31710 && redPitches.All(red) && blueMaterial,
                label + ": native R2 keyboard pixels retain red held/accepted notes and the overlay's blue key material through the shared 61-note mapping");
            string directory = Environment.GetEnvironmentVariable("PIANINO_MANUAL31710_SCREENSHOTS");
            if (!string.IsNullOrWhiteSpace(directory)) { Directory.CreateDirectory(directory); image.Save(Path.Combine(directory, name)); }
        }
    }
    private static int PixelsMatch3180(Bitmap image, RectangleF region, Func<Color, bool> predicate)
    {
        Rectangle bounds = Rectangle.Intersect(Rectangle.Ceiling(region), new Rectangle(Point.Empty, image.Size));
        int count = 0;
        for (int y = bounds.Top; y < bounds.Bottom; y++) for (int x = bounds.Left; x < bounds.Right; x++)
            if (predicate(image.GetPixel(x, y))) count++;
        return count;
    }
    private sealed class Audio : IManualPianoAudio31710
    {
        private readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal readonly Dictionary<int, int> Held = new Dictionary<int, int>();
        internal bool Started, Disposed; internal int OnCount;
        public Task Ready { get { return Task.CompletedTask; } }
        public float Volume { get; set; }
        public Task RunAsync(CancellationToken token) { Started = true; registration = token.Register(() => finished.TrySetCanceled()); return finished.Task; }
        public void NoteOn(int key, int pitch) { OnCount++; Held[key] = pitch; }
        public void NoteOff(int key) { Held.Remove(key); }
        public void Silence() { Held.Clear(); }
        public void Dispose() { Disposed = true; registration.Dispose(); }
    }
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Manual mode must never simulate key-down."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Manual mode must never simulate key-up."); }
    }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] arguments)
    { try { return target.GetType().GetMethod(name, Private).Invoke(target, arguments); } catch (TargetInvocationException error) { throw error.InnerException ?? error; } }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void PumpFor31710(int milliseconds)
    { var clock = Stopwatch.StartNew(); while (clock.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(2); } Application.DoEvents(); }
    private static void Wait(Func<bool> ready)
    {
        var clock = Stopwatch.StartNew();
        while (!ready()) { Application.DoEvents(); Thread.Sleep(2); if (clock.ElapsedMilliseconds > 15000) throw new TimeoutException("Manual piano GUI operation timed out."); }
        Application.DoEvents();
    }
}
