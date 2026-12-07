using System;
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

internal static class StudioBackgroundHotkeyRegressionTests
{
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Background hotkey policy must never inject input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    internal static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var saved = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(property => property.CanRead && property.CanWrite && property.GetIndexParameters().Length == 0)
            .ToDictionary(property => property, property => property.GetValue(settings, null));
        bool oldCrossThread = Control.CheckForIllegalCrossThreadCalls;
        SongDocument oldDocument = Autoplayer.CaptureDocument();
        IKeyboardSink oldSink = Autoplayer.KeyboardSink;
        bool oldAutomatic = Autoplayer.AutoTuneKeyboard, oldLoop = Autoplayer.Loop;
        KeyboardPlaybackMode oldMode = Autoplayer.KeyboardMode;
        var sink = new NoKeyboard();
        int unexpectedLocalPreviewAttempts = 0;
        GraphicalUserInterface form = null;
        KeyboardHookTestPlatform platform = null;
        GlobalKeyboardHook hook = null;
        settings.DraftNotation = ""; settings.StartHotkey = "F2"; settings.StopHotkey = "F4"; settings.PauseHotkey = "F3"; settings.PauseHotkeyMigrationVersion31710 = 1;
        Autoplayer.KeyboardSink = sink;
        try
        {
            Control.CheckForIllegalCrossThreadCalls = true;
            form = new GraphicalUserInterface(); Set(form, "onlineAutomaticEnabled", false);
            form.PreviewSessionFactory = () =>
            {
                unexpectedLocalPreviewAttempts++;
                throw new InvalidOperationException("Background game-shortcut policy must not create local audio output.");
            };
            Field<GlobalKeyboardHook>(form, "gkh").Dispose();
            form.Show(); Application.DoEvents();
            var windows = new ShortcutTestWindows { Main = form.Handle, ForegroundWindow = form.Handle };
            var native = new ShortcutTestNativeState { Owner = form.Handle, Focus = form.Handle };
            form.PlaybackWindows = windows; form.ShortcutNativeState = native;
            Autoplayer.RestoreDocument(new SongDocument { Notes = "123" }); form.UpdateEverything();
            Field<StudioSegment3180>(form, "neonDestination3180").SelectItem(0, false);
            Field<StudioSegment3180>(form, "neonMode3180").SelectItem(0, false);
            platform = new KeyboardHookTestPlatform(); hook = new GlobalKeyboardHook(platform);
            Set(form, "gkh", hook);
            hook.KeyDown += (KeyEventHandler)Delegate.CreateDelegate(typeof(KeyEventHandler), form, "GKS_KeyDown");
            Call(form, "RefreshStudioShortcutScope");

            Task<IntPtr>[] injected = Enumerable.Range(0, 1000).Select(index => platform.Send(index % 2 == 0 ? 0x100 : 0x101, Keys.F2, 0x10)).ToArray();
            Thread.Sleep(200); // Deliberately block this actual form's UI thread.
            bool independent = injected.All(task => task.IsCompleted);
            Task.WaitAll(injected, 1000);
            check(independent && injected.All(task => task.Status == TaskStatus.RanToCompletion && task.Result == IntPtr.Zero)
                && hook.LastFailure == null && sink.Calls == 0,
                "injected hook traffic finishes while the actual Studio UI thread is blocked, with no cross-thread control access or input output");

            Task<IntPtr> press = platform.Send(0x100, Keys.F2);
            Thread.Sleep(100);
            check(press.IsCompleted && press.GetAwaiter().GetResult() != IntPtr.Zero && hook.LastFailure == null
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null,
                "a physical shortcut posts one command and returns from its hook thread before the blocked Studio UI resumes");
            platform.Send(0x101, Keys.F2).GetAwaiter().GetResult();
            Application.DoEvents();
            check(Field<Label>(form, "PlaylistStatusLabel").Text == "Сначала выберите игру: нажмите «Выбрать окно» в Студии."
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null
                && !Field<bool>(form, "keyboardTargetCapturePending") && sink.Calls == 0,
                "the posted Studio command revalidates on the UI and shows first-target guidance instead of starting arbitrary keyboard input");

            platform.Send(0x100, Keys.LShiftKey, 0x10).GetAwaiter().GetResult();
            IntPtr highNoteStop = platform.Send(0x100, Keys.F4).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.F4).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.LShiftKey, 0x10).GetAwaiter().GetResult();
            Application.DoEvents();
            check(highNoteStop != IntPtr.Zero && !hook.PhysicalModifiersDown && hook.LastFailure == null,
                "a physical Stop remains routable during the application's injected high-note Shift pulse");
            platform.Send(0x100, Keys.LShiftKey).GetAwaiter().GetResult();
            IntPtr modified = platform.Send(0x100, Keys.F2).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.F2).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.LShiftKey).GetAwaiter().GetResult();
            check(modified == IntPtr.Zero && !hook.PhysicalModifiersDown,
                "a real physical Shift modifier still prevents a modified shortcut from entering the Studio command queue");

            native.OwnerEnabled = false;
            IntPtr modal = platform.Send(0x100, Keys.F2).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.F2).GetAwaiter().GetResult();
            check(modal == IntPtr.Zero && hook.LastFailure == null,
                "native modal-owner disablement is respected before posting even when the published WinForms enabled flag is stale");
            native.OwnerEnabled = true;

            Set(form, "startKey", Keys.A); Set(form, "stopKey", Keys.B); Call(form, "UpdateHotkeyCaptions");
            var notation = Field<NotationEditor>(form, "NoteTextBox"); notation.ReadOnly = false;
            native.Focus = notation.TextHandle;
            IntPtr typing = platform.Send(0x100, Keys.A).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.A).GetAwaiter().GetResult();
            check(typing == IntPtr.Zero && hook.LastFailure == null,
                "the worker preserves normal text typing using actual native editor handles instead of reading focused WinForms controls");
            Set(form, "startKey", Keys.F2); Set(form, "stopKey", Keys.F4); Call(form, "UpdateHotkeyCaptions");
            native.Focus = Field<TextBox>(form, "StartKeyTextBox").Handle;
            IntPtr capturingKey = platform.Send(0x100, Keys.F2).GetAwaiter().GetResult();
            platform.Send(0x101, Keys.F2).GetAwaiter().GetResult();
            check(capturingKey == IntPtr.Zero && hook.LastFailure == null,
                "the background hook leaves the configured shortcut-capture text field in control of its function key");
            native.Focus = form.Handle;

            Call(form, "RememberKeyboardTarget", windows.Game); windows.ForegroundWindow = windows.Game;
            using (var oldPlayback = new CancellationTokenSource())
            using (var nextPlayback = new CancellationTokenSource())
            {
                Set(form, "playbackCancellation", oldPlayback); Set(form, "playbackTask", Task.FromResult(0));
                Call(form, "PublishStudioShortcutSnapshot");
                IntPtr fastStop = platform.Send(0x100, Keys.F4).GetAwaiter().GetResult();
                // The real UI thread is deliberately not pumped until after the
                // accepted operation has observed cancellation.
                bool canceledWithoutUi = SpinWait.SpinUntil(() => oldPlayback.IsCancellationRequested, 3000);
                platform.Send(0x101, Keys.F4).GetAwaiter().GetResult();
                check(fastStop != IntPtr.Zero && canceledWithoutUi && hook.LastFailure == null,
                    "physical F4 in the selected game cancels the captured playback before the blocked Studio UI can dispatch its command");
                Set(form, "playbackCancellation", nextPlayback); Call(form, "PublishStudioShortcutSnapshot");
                Application.DoEvents();
                check(!nextPlayback.IsCancellationRequested && sink.Calls == 0,
                    "the old Stop UI continuation cannot cancel a replacement playback on the same page and shortcut generation");
                Set(form, "playbackCancellation", null); Call(form, "PublishStudioShortcutSnapshot");
            }
            CheckStopCleanupOwnership(form, sink, check);
            CheckManagedStopCleanupOwnership(form, sink, null, check);
            CheckManagedStopCleanupOwnership(form, sink, new InvalidOperationException("Fixture preview cleanup failure"), check);
            PrepareIdleGameShortcutSurface3180(form, windows, sink, check);
            CheckQueuedTransportOrdering(form, platform, hook, windows, sink, check);
            check(unexpectedLocalPreviewAttempts == 0,
                "3180 queued game shortcuts never acquire a local-preview audio session after independent preview-cleanup fixtures");
            CheckStopAtBusyTransition(form, platform, hook, windows, sink, check);
            CheckStopDuringPreparation(form, platform, windows, sink, "HandlePlayCommandAsync", false, check);
            CheckStopDuringPreparation(form, platform, windows, sink, "StartManagedPlaybackAsync", false, check);
            CheckStopDuringPreparation(form, platform, windows, sink, "HandlePlayCommandAsync", true, check);
            windows.ForegroundWindow = windows.Main;

            var tabs = Field<TabControl>(form, "tabControl1");
            Call(form, "SetPlaylistStatus", "stale command marker", false);
            IntPtr queued = platform.Send(0x100, Keys.F2).GetAwaiter().GetResult();
            tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
            platform.Send(0x101, Keys.F2).GetAwaiter().GetResult();
            Application.DoEvents();
            check(queued != IntPtr.Zero && Field<Label>(form, "PlaylistStatusLabel").Text == "stale command marker"
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null && sink.Calls == 0,
                "a queued worker shortcut loses authority when Studio changes page before UI dispatch");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            Call(form, "RememberKeyboardTarget", windows.Game); windows.ForegroundWindow = windows.Game;
            queued = platform.Send(0x100, Keys.F2).GetAwaiter().GetResult();
            windows.ForegroundWindow = windows.Other;
            platform.Send(0x101, Keys.F2).GetAwaiter().GetResult();
            Application.DoEvents();
            check(queued != IntPtr.Zero && Field<CancellationTokenSource>(form, "playbackCancellation") == null
                && sink.Calls == 0 && hook.LastFailure == null,
                "UI dispatch rechecks foreground after worker acceptance and cannot start in a newly focused unrelated window");
            form.Dispose();
            check(!hook.IsInstalled && platform.UninstallCount == 1 && platform.UninstallThread == platform.InstallThread,
                "disposing Studio directly also stops and uninstalls its independent shortcut owner thread");
        }
        finally
        {
            if (form != null)
            {
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                form.Dispose();
            }
            hook?.Dispose(); platform?.Dispose();
            Control.CheckForIllegalCrossThreadCalls = oldCrossThread;
            Autoplayer.StopPlaybackAsync().GetAwaiter().GetResult();
            Autoplayer.FocusValidator = null; Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink;
            Autoplayer.AutoTuneKeyboard = oldAutomatic; Autoplayer.KeyboardMode = oldMode; Autoplayer.Loop = oldLoop;
            foreach (var setting in saved) setting.Key.SetValue(settings, setting.Value, null);
        }
    }

    private static void CheckStopCleanupOwnership(GraphicalUserInterface form, NoKeyboard sink, Action<bool, string> check)
    {
        using (var playback = new CancellationTokenSource())
        using (var oldCalibration = new CancellationTokenSource())
        using (var newCalibration = new CancellationTokenSource())
        {
            var completedPlayback = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            Set(form, "playbackCancellation", playback); Set(form, "playbackTask", completedPlayback.Task);
            Set(form, "audioCalibrationCancellation39", oldCalibration);
            Set(form, "audioCalibrationTask39", Task.FromResult<AudioCalibrationResult>(null));
            Task stopping = (Task)Call(form, "StopStudioPlaybackAsync");
            try
            {
                check(!stopping.IsCompleted && playback.IsCancellationRequested && oldCalibration.IsCancellationRequested,
                    "UI Stop captures calibration and playback before awaiting the old playback cleanup");
                Set(form, "playbackCancellation", null);
                Set(form, "audioCalibrationCancellation39", newCalibration);
                completedPlayback.SetResult(true); Pump(stopping);
                check(!newCalibration.IsCancellationRequested && sink.Calls == 0,
                    "old UI Stop cleanup does not reacquire a replacement calibration after its playback await");
            }
            finally
            {
                completedPlayback.TrySetResult(true); Pump(stopping);
                Set(form, "playbackCancellation", null); Set(form, "audioCalibrationCancellation39", null);
                Call(form, "PublishStudioShortcutSnapshot");
            }
        }
    }

    private static void CheckManagedStopCleanupOwnership(GraphicalUserInterface form, NoKeyboard sink,
        Exception previewFailure, Action<bool, string> check)
    {
        Task previousPreview = Field<Task>(form, "localPreviewTask");
        Task previousPlayback = Field<Task>(form, "playbackTask");
        using (var preview = new CancellationTokenSource())
        using (var replacementPlayback = new CancellationTokenSource())
        {
            var completedPreview = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            Set(form, "localPreviewCancellation", preview); Set(form, "localPreviewTask", completedPreview.Task);
            Task stopping = (Task)Call(form, "StopManagedPlaybackAsync");
            try
            {
                check(!stopping.IsCompleted && preview.IsCancellationRequested,
                    "general Stop requests preview cancellation immediately while its captured cleanup is still pending");
                // The old preview releases its owner, then a later Play obtains
                // a new Studio owner before the old Stop continuation resumes.
                Set(form, "localPreviewCancellation", null);
                Set(form, "playbackCancellation", replacementPlayback); Set(form, "playbackTask", Task.CompletedTask);
                Call(form, "PublishStudioShortcutSnapshot");
                if (previewFailure == null) completedPreview.SetResult(true);
                else completedPreview.SetException(previewFailure);
                PumpUntil(() => stopping.IsCompleted, "general Stop after preview cleanup");
                Exception observed = null;
                try { stopping.GetAwaiter().GetResult(); } catch (Exception error) { observed = error; }
                Application.DoEvents();
                check(!replacementPlayback.IsCancellationRequested && ReferenceEquals(observed, previewFailure) && sink.Calls == 0,
                    previewFailure == null
                        ? "general Stop waiting for old preview cleanup cannot capture and cancel a newer Studio playback"
                        : "general Stop propagates a preview cleanup failure without acquiring or canceling newer Studio playback");
            }
            finally
            {
                completedPreview.TrySetResult(true);
                PumpUntil(() => stopping.IsCompleted, "general Stop fixture cleanup");
                if (stopping.IsFaulted) { var observed = stopping.Exception; }
                Set(form, "localPreviewCancellation", null); Set(form, "localPreviewTask", previousPreview);
                Set(form, "playbackCancellation", null); Set(form, "playbackTask", previousPlayback);
                Call(form, "PublishStudioShortcutSnapshot"); Call(form, "SetDocumentBusyControls");
            }
        }
    }

    private static void PrepareIdleGameShortcutSurface3180(GraphicalUserInterface form, ShortcutTestWindows windows,
        NoKeyboard sink, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
        Pump(Field<Task>(form, "studioTabTransitionTask"));
        bool idle = form.NeonActivePlaybackOwner3180 == null && !Autoplayer.IsPlaying
            && !(bool)Call(form, "IsDocumentBusy") && !(bool)Call(form, "IsAnythingPlaying")
            && Field<object>(form, "localPreviewEditorRequest3163") == null
            && Field<CancellationTokenSource>(form, "targetSelectionCancellation") == null
            && !Field<bool>(form, "neonStartPending3180") && sink.Calls == 0;
        check(idle, "3180 preview-cleanup fixtures retire all captured owners before the independent queued-game shortcut scenario");
        if (!idle) throw new InvalidOperationException("Queued game-shortcut fixture still has an operation after preview cleanup.");

        // The previous ownership tests deliberately publish Local preview CTSs.
        // The production shared player can adopt that destination while their
        // async cleanup runs. This independent Game policy scenario must select
        // its real controls again; the cancellation/epoch assertions below stay
        // unchanged and must never accidentally execute local audio instead.
        windows.ForegroundWindow = windows.Main;
        var destination = Field<StudioSegment3180>(form, "neonDestination3180");
        var mode = Field<StudioSegment3180>(form, "neonMode3180");
        destination.SelectItem(0); mode.SelectItem(0);
        Call(form, "SetDocumentBusyControls"); Call(form, "PublishStudioShortcutSnapshot");
        bool ready = destination.SelectedIndex == 0 && mode.SelectedIndex == 0
            && Field<IntPtr>(form, "selectedKeyboardTarget") == windows.Game
            && (bool)Call(form, "IsSelectedKeyboardTargetValid")
            && Field<Button>(form, "neonStart3180").Visible && Field<Button>(form, "neonStart3180").Enabled;
        check(ready, "3180 queued F2/F4 policy begins with the actual idle Game/Automatic transport and its exact selected target");
        if (!ready) throw new InvalidOperationException("Queued game-shortcut fixture cannot select the real Game/Automatic transport.");
    }

    private static void CheckQueuedTransportOrdering(GraphicalUserInterface form, KeyboardHookTestPlatform platform,
        GlobalKeyboardHook hook, ShortcutTestWindows windows, NoKeyboard sink, Action<bool, string> check)
    {
        Field<ComboBox>(form, "studioExecutionScope").SelectedIndex = 0;
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        var clear = Field<Button>(form, "ClearNotesButton");
        int sessions = 0;
        EventHandler cancelBeforeOutput = (sender, args) =>
        {
            var owner = Field<CancellationTokenSource>(form, "playbackCancellation");
            if (clear.Enabled || owner == null) return;
            sessions++; owner.Cancel();
        };
        clear.EnabledChanged += cancelBeforeOutput;
        try
        {
            windows.ForegroundWindow = windows.Game;
            editor.ReadOnly = true;
            var order = Field<StudioShortcutOrder3123>(form, "studioShortcutOrder3123");
            long beforeOlderPlay = order.CaptureStart();
            IntPtr firstPlay = Press(platform, Keys.F2);
            IntPtr laterStop = Press(platform, Keys.F4);
            long afterLaterStop = order.CaptureStart();
            // Both commands are accepted by the actual hook before this UI queue
            // is dispatched. The safety handler prevents any keyboard output if
            // a regression accidentally creates a session.
            Application.DoEvents(); Pump(Field<Task>(form, "playbackTask"));
            PumpUntil(() => !Field<bool>(form, "neonStartPending3180"), "older queued shared Play retirement");
            check(firstPlay != IntPtr.Zero && laterStop != IntPtr.Zero && sessions == 0
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null && sink.Calls == 0
                && afterLaterStop == beforeOlderPlay + 1 && order.IsCurrent(afterLaterStop),
                "F2 then F4 accepted while the real UI is blocked never starts the older queued Play after UI dispatch");

            editor.ReadOnly = true;
            IntPtr firstStop = Press(platform, Keys.F4);
            long acceptedNewerPlay = order.CaptureStart();
            IntPtr laterPlay = Press(platform, Keys.F2);
            Application.DoEvents(); Pump(Field<Task>(form, "playbackTask"));
            PumpUntil(() => !Field<bool>(form, "neonStartPending3180"), "newer queued shared Play completion");
            check(firstStop != IntPtr.Zero && laterPlay != IntPtr.Zero && sessions == 1
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null
                && sink.Calls == 0 && hook.LastFailure == null && acceptedNewerPlay == afterLaterStop + 1
                && order.IsCurrent(acceptedNewerPlay),
                "F4 then F2 through the real UI queue permits the newer Play; completing the old Stop does not record a second Stop intent");
        }
        finally { clear.EnabledChanged -= cancelBeforeOutput; Call(form, "SetDocumentBusyControls"); }
    }

    private static void CheckStopAtBusyTransition(GraphicalUserInterface form, KeyboardHookTestPlatform platform,
        GlobalKeyboardHook hook, ShortcutTestWindows windows, NoKeyboard sink, Action<bool, string> check)
    {
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        var clear = Field<Button>(form, "ClearNotesButton");
        if (!clear.Enabled || (bool)Call(form, "IsDocumentBusy"))
            throw new InvalidOperationException("Busy-transition fixture must start idle.");
        // ReadOnlyChanged is itself a snapshot trigger. Set it in advance so it
        // cannot accidentally repair the publication gap this test exercises.
        editor.ReadOnly = true;
        bool canceledBeforeUi = false, entered = false;
        IntPtr accepted = IntPtr.Zero;
        EventHandler stopInsideBusyLayout = (sender, args) =>
        {
            var owner = Field<CancellationTokenSource>(form, "playbackCancellation");
            if (clear.Enabled || owner == null) return;
            entered = true;
            try
            {
                accepted = Press(platform, Keys.F4);
                canceledBeforeUi = SpinWait.SpinUntil(() => owner.IsCancellationRequested, 3000);
            }
            finally { owner.Cancel(); } // Never permit output if the assertion fails.
        };
        clear.EnabledChanged += stopInsideBusyLayout;
        try
        {
            windows.ForegroundWindow = windows.Game;
            Pump((Task)Call(form, "StartManagedPlaybackAsync", false, null, 0, windows.Game));
            check(entered && accepted != IntPtr.Zero && canceledBeforeUi && hook.LastFailure == null && sink.Calls == 0,
                "F4 inside the first busy-layout event sees the newly assigned playback owner even when editor ReadOnly was already true");
            var snapshot = Field<StudioShortcutSnapshot>(form, "studioShortcutSnapshot");
            check(snapshot != null && snapshot.StopRequest.Matches(null, null, null)
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null,
                "playback cleanup immediately republishes an idle Stop owner instead of retaining a disposed session");
        }
        finally { clear.EnabledChanged -= stopInsideBusyLayout; Call(form, "SetDocumentBusyControls"); }
    }

    private static void CheckStopDuringPreparation(GraphicalUserInterface form, KeyboardHookTestPlatform platform,
        ShortcutTestWindows windows, NoKeyboard sink, string entryPoint, bool manualStop, Action<bool, string> check)
    {
        var oldPreparer = Field<Func<SongDocument, CancellationToken, Task<PreparedSongDocument>>>(form, "editorDocumentPreparer");
        var completion = new TaskCompletionSource<PreparedSongDocument>(TaskCreationOptions.RunContinuationsAsynchronously);
        SongDocument source = null;
        CancellationToken preparationToken = CancellationToken.None;
        Task pendingPlay = null;
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        var clear = Field<Button>(form, "ClearNotesButton");
        int sessions = 0;
        EventHandler cancelBeforeOutput = (sender, args) =>
        {
            var owner = Field<CancellationTokenSource>(form, "playbackCancellation");
            if (clear.Enabled || owner == null) return;
            sessions++; owner.Cancel();
        };
        Set(form, "editorDocumentPreparer", new Func<SongDocument, CancellationToken, Task<PreparedSongDocument>>((snapshot, token) =>
        { source = snapshot; preparationToken = token; return completion.Task; }));
        clear.EnabledChanged += cancelBeforeOutput;
        try
        {
            editor.ReadOnly = false; editor.Text = new string('1', 8200);
            windows.ForegroundWindow = windows.Game;
            pendingPlay = entryPoint == "HandlePlayCommandAsync"
                ? (Task)Call(form, entryPoint, windows.Game)
                : (Task)Call(form, entryPoint, false, null, 0, windows.Game);
            PumpUntil(() => source != null, "deferred editor preparation");
            if (manualStop) Pump((Task)Call(form, "StopManagedPlaybackAsync"));
            else
            {
                check(Press(platform, Keys.F4) != IntPtr.Zero,
                    "physical Stop is accepted while " + entryPoint + " awaits document preparation");
                Application.DoEvents();
            }
            check(!pendingPlay.IsCompleted && !preparationToken.IsCancellationRequested && sessions == 0,
                (manualStop ? "manual Stop" : "F4") + " invalidates pending Play without canceling the independent editor preparation in " + entryPoint);
            completion.SetResult(SongDocumentCodec.Prepare(source)); Pump(pendingPlay);
            check(sessions == 0 && Field<CancellationTokenSource>(form, "playbackCancellation") == null
                && Autoplayer.CurrentNotation == editor.Text && sink.Calls == 0,
                entryPoint + " rechecks Stop ordering after FlushEditorAsync and commits the prepared score without starting obsolete playback");
        }
        finally
        {
            if (!completion.Task.IsCompleted) completion.TrySetResult(SongDocumentCodec.Prepare(source ?? new SongDocument { Notes = "1" }));
            if (pendingPlay != null) Pump(pendingPlay);
            clear.EnabledChanged -= cancelBeforeOutput; Set(form, "editorDocumentPreparer", oldPreparer);
            editor.Text = "123"; Call(form, "MakeSong"); Call(form, "SetDocumentBusyControls");
        }
    }

    private static IntPtr Press(KeyboardHookTestPlatform platform, Keys key)
    {
        IntPtr result = platform.Send(0x100, key).GetAwaiter().GetResult();
        platform.Send(0x101, key).GetAwaiter().GetResult(); return result;
    }
    private static void Pump(Task task)
    {
        PumpUntil(() => task.IsCompleted, "Studio transport operation");
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
    private static void PumpUntil(Func<bool> complete, string operation)
    {
        var watch = Stopwatch.StartNew();
        while (!complete())
        {
            if (watch.ElapsedMilliseconds > 10000) throw new TimeoutException(operation);
            Application.DoEvents(); Thread.Sleep(1);
        }
    }

    private static T Field<T>(object instance, string name)
    { return (T)instance.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(instance); }
    private static void Set(object instance, string name, object value)
    { instance.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(instance, value); }
    private static object Call(object instance, string name, params object[] arguments)
    { return instance.GetType().GetMethod(name, BindingFlags.Instance | BindingFlags.NonPublic).Invoke(instance, arguments); }
}
