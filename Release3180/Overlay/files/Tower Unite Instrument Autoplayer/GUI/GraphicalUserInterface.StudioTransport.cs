using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly Button selectGameWindowButton = new StudioButton { Name = "SelectGameWindowButton", Text = "Выбрать окно игры" };
        private readonly Label keyboardTargetLabel = new Label { Name = "KeyboardTargetLabel", AutoEllipsis = true, TextAlign = ContentAlignment.MiddleLeft };
        private IntPtr selectedKeyboardTarget;
        private uint selectedKeyboardTargetProcess;
        private int studioShortcutGeneration;
        private readonly StudioShortcutOrder3123 studioShortcutOrder3123 = new StudioShortcutOrder3123();
        private volatile bool studioTransportAllowed;
        private bool keyboardTargetCapturePending;
        private bool studioTransportReady;
        private CancellationTokenSource targetSelectionCancellation;
        private Task targetSelectionTask = Task.FromResult(0);
        private Task studioTabTransitionTask = Task.FromResult(0);
        private readonly int studioUiThreadId = Thread.CurrentThread.ManagedThreadId;
        private readonly HashSet<Control> shortcutTrackedControls = new HashSet<Control>();
        private StudioShortcutSnapshot studioShortcutSnapshot;
        private IPlaybackWindowEnvironment playbackWindows = new NativePlaybackWindowEnvironment();
        private IStudioShortcutNativeState shortcutNativeState = new NativeStudioShortcutState();

        internal IPlaybackWindowEnvironment PlaybackWindows
        {
            get { return playbackWindows; }
            set { playbackWindows = value ?? throw new ArgumentNullException(nameof(value)); PublishStudioShortcutSnapshot(); }
        }
        internal IStudioShortcutNativeState ShortcutNativeState
        {
            get { return shortcutNativeState; }
            set { shortcutNativeState = value ?? throw new ArgumentNullException(nameof(value)); PublishStudioShortcutSnapshot(); }
        }
        internal Func<int, CancellationToken, Task> StudioCountdownDelay { get; set; } = (milliseconds, token) => Task.Delay(milliseconds, token);

        private void InitializeStudioTransportContext()
        {
            if (studioTransportReady) return;
            studioTransportReady = true;
            TrackShortcutControls(this);
            EnabledChanged += (sender, args) => PublishStudioShortcutSnapshot();
            HandleCreated += (sender, args) => PublishStudioShortcutSnapshot();
            HandleDestroyed += (sender, args) => Volatile.Write(ref studioShortcutSnapshot, null);
            gkh.InstallationStateChanged += StudioShortcutInstallationStateChanged;
            selectGameWindowButton.Click += async (sender, args) => await ChooseKeyboardTargetAsync();
            toolTip1.SetToolTip(selectGameWindowButton,
                "Выберите открытую игру из списка. Доступен также быстрый переход за 3 секунды. Выбор окна не запускает музыку.");
            Activated += (sender, args) => RefreshKeyboardTargetControls();
            Disposed += (sender, args) =>
            {
                targetSelectionCancellation?.Cancel();
                studioTransportAllowed = false;
                studioShortcutGeneration++;
                gkh.HookedKeys.Clear();
                Volatile.Write(ref studioShortcutSnapshot, null);
                gkh.InstallationStateChanged -= StudioShortcutInstallationStateChanged;
                gkh.Dispose();
            };
            RefreshStudioShortcutScope();
            RefreshKeyboardTargetControls();
        }

        private void StudioShortcutInstallationStateChanged(object sender, EventArgs args)
        { PostToUi(RefreshKeyboardTargetControls); }

        private bool HasStudioTransportOwner3180
        { get { return playbackCancellation != null || IsManualPianoActive31710 || localPreviewCancellation != null
            || targetSelectionCancellation != null || audioCalibrationCancellation39 != null || songRecognitionPreviewCancellation3170 != null; } }
        private bool IsStudioStartSurface3180
        { get { return tabControl1.SelectedTab == MainTabPage || tabControl1.SelectedTab == PianoOnlineTabPage; } }
        private void RefreshStudioShortcutScope()
        {
            studioShortcutGeneration++;
            // A view change does not revoke an already accepted music session.
            studioTransportAllowed = !isClosing && !IsDisposed;
            if (!studioTransportAllowed) studioShortcutOrder3123.RecordStop();
            PublishStudioShortcutSnapshot();
        }

        private void TrackShortcutControls(Control control)
        {
            if (!shortcutTrackedControls.Add(control)) return;
            control.HandleCreated += ShortcutInputStateChanged;
            control.HandleDestroyed += ShortcutInputStateChanged;
            control.Enter += ShortcutInputStateChanged;
            control.Leave += ShortcutInputStateChanged;
            if (control is TextBoxBase text) text.ReadOnlyChanged += ShortcutInputStateChanged;
            control.ControlAdded += (sender, args) => { TrackShortcutControls(args.Control); PublishStudioShortcutSnapshot(); };
            foreach (Control child in control.Controls) TrackShortcutControls(child);
        }

        private void ShortcutInputStateChanged(object sender, EventArgs args)
        {
            // Focus changes retire queued note-down edges but keep the same musical session.
            if (IsManualPianoActive31710) Interlocked.Increment(ref manualPianoInputGeneration31710);
            PublishStudioShortcutSnapshot();
        }

        private void PublishStudioShortcutSnapshot()
        {
            if (Thread.CurrentThread.ManagedThreadId != studioUiThreadId)
                throw new InvalidOperationException("Shortcut UI snapshots must be published by the UI thread.");
            if (!studioTransportReady || isClosing || IsDisposed || !IsHandleCreated)
            { Volatile.Write(ref studioShortcutSnapshot, null); return; }
            // Snapshot only native handles and immutable flags. The callback asks
            // GetGUIThreadInfo for live focus; it never walks WinForms Controls.
            IntPtr[] textWindows = shortcutTrackedControls.Where(control => !control.IsDisposed && control.IsHandleCreated
                && ((control is TextBoxBase text && !text.ReadOnly) || control is UpDownBase || control is ComboBox))
                .Select(control => control.Handle).ToArray();
            IntPtr[] bindingWindows = new[] { StartKeyTextBox, StopKeyTextBox }
                .Where(control => control != null && !control.IsDisposed && control.IsHandleCreated)
                .Select(control => control.Handle).ToArray();
            bool starts = IsStudioStartSurface3180, owner = HasStudioTransportOwner3180;
            gkh.HookedKeys.Replace(!studioTransportAllowed ? new Keys[0] : starts
                ? new[] { startKey, pauseKey, stopKey }.Where(key => key != Keys.None).Distinct().ToArray()
                : owner ? new[] { pauseKey, stopKey }.Where(key => key != Keys.None).Distinct().ToArray() : new Keys[0]);
            Volatile.Write(ref studioShortcutSnapshot, new StudioShortcutSnapshot(
                Enabled && studioTransportAllowed && (starts || owner),
                studioShortcutGeneration, startKey, stopKey, Handle, selectedKeyboardTarget,
                selectedKeyboardTargetProcess, keyboardTargetCapturePending, textWindows, bindingWindows,
                PlaybackWindows, ShortcutNativeState, CaptureStudioShortcutStopRequest3123(), pauseKey,
                starts, starts || owner, IsManualPianoActive31710));
        }

        private StudioShortcutStopRequest3123 CaptureStudioShortcutStopRequest3123()
        { return new StudioShortcutStopRequest3123(playbackCancellation, targetSelectionCancellation, audioCalibrationCancellation39,
            managedPlaybackStop3175, ManualPianoCancellation31710, localPreviewCancellation, songRecognitionPreviewCancellation3170); }

        private bool CanRouteBackgroundStudioShortcut(Keys key, bool physicalModifiersDown, out IntPtr target, out int generation,
            out StudioShortcutStopRequest3123 stopRequest, bool otherModifiersDown = true)
        {
            StudioShortcutSnapshot snapshot = Volatile.Read(ref studioShortcutSnapshot);
            target = IntPtr.Zero; generation = snapshot == null ? -1 : snapshot.Generation; stopRequest = null;
            if (snapshot == null || !snapshot.TryRoute(key, physicalModifiersDown, out target, otherModifiersDown)) return false;
            if (snapshot.IsStopKey(key)) stopRequest = snapshot.StopRequest;
            return true;
        }

        private void StudioTabSelectionChanged(object sender, EventArgs args)
        {
            RefreshStudioShortcutScope();
            // An explicitly armed window picker belongs to the Studio surface.
            // Leaving that surface cancels only its selection countdown; live
            // game, local and manual music keep their captured owners.
            if (tabControl1.SelectedTab != MainTabPage) targetSelectionCancellation?.Cancel();
            // Source identity, pause and held-key cleanup belong to the transport.
            // Navigation only updates the view; it never records a Stop epoch.
            studioTabTransitionTask = CompleteStudioTabSelectionAsync();
        }

        private async Task CompleteStudioTabSelectionAsync()
        {
            try
            {
                await Task.CompletedTask;
                if (isClosing || IsDisposed) return;
                if (!IsDocumentBusy() && tabControl1.SelectedTab == PianoOnlineTabPage)
                {
                    FlushEditor();
                    ResetPianoMonitor();
                }
                else if (!IsAnythingPlaying()) ResetPianoMonitor();
                else if (IsLocalPreviewActive && tabControl1.SelectedTab == PianoOnlineTabPage) UpdateLocalPreviewDisplay();
                RefreshKeyboardTargetControls();
            }
            catch (Exception error)
            { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось завершить сеанс студии: " + error.Message, true); }
        }

        private bool CanRouteStudioShortcut(Keys key, IntPtr foreground, out IntPtr target)
        {
            target = IntPtr.Zero;
            bool startSurface = studioTransportAllowed && IsStudioStartSurface3180;
            bool activeOwner = HasStudioTransportOwner3180;
            bool modifiers = gkh.IsInstalled ? gkh.PhysicalModifiersDown : Control.ModifierKeys != Keys.None;
            bool otherModifiers = gkh.IsInstalled ? gkh.PhysicalOtherModifiersDown : (Control.ModifierKeys & (Keys.Control | Keys.Alt)) != Keys.None;
            bool manualShift = IsManualPianoActive31710 && !otherModifiers && (key == pauseKey || key == stopKey);
            if ((!startSurface && !activeOwner) || isClosing || IsDisposed
                || !IsHandleCreated || !Enabled
                || !(key == pauseKey || startSurface && key == startKey || (startSurface || activeOwner) && key == stopKey)
                || (modifiers && !manualShift)) return false;
            // Native/modal dialogs have their own HWND. Sharing our process ID is
            // deliberately insufficient to authorize a shortcut from such a dialog.
            if (foreground == Handle) return !StartKeyTextBox.Focused && !StopKeyTextBox.Focused && !IsTypingStudioShortcut(key);
            if (key == stopKey && keyboardTargetCapturePending) return true;
            if (!IsSelectedKeyboardTargetValid() || foreground != selectedKeyboardTarget) return false;
            target = selectedKeyboardTarget;
            return true;
        }

        private bool IsTypingStudioShortcut(Keys key)
        {
            if (key >= Keys.F1 && key <= Keys.F24) return false;
            Control focused = this;
            while (true)
            {
                Control descendant = null;
                foreach (Control child in focused.Controls)
                    if (child.ContainsFocus) { descendant = child; break; }
                if (descendant == null) break;
                focused = descendant;
            }
            var text = focused as TextBoxBase;
            return (text != null && !text.ReadOnly) || focused is UpDownBase || focused is ComboBox;
        }

        private bool IsSelectedKeyboardTargetValid()
        {
            return selectedKeyboardTarget != IntPtr.Zero && selectedKeyboardTargetProcess != 0
                && selectedKeyboardTargetProcess != PlaybackWindows.CurrentProcessId
                && PlaybackWindows.IsUsableWindow(selectedKeyboardTarget)
                && PlaybackWindows.GetProcessId(selectedKeyboardTarget) == selectedKeyboardTargetProcess;
        }

        private bool IsCapturedTargetCurrent(IntPtr target, uint process)
        {
            return studioTransportAllowed && !isClosing && target != IntPtr.Zero && process != 0
                && process != PlaybackWindows.CurrentProcessId && PlaybackWindows.IsUsableWindow(target)
                && PlaybackWindows.GetProcessId(target) == process && PlaybackWindows.ForegroundWindow == target;
        }

        private void RememberKeyboardTarget(IntPtr target)
        {
            uint process = PlaybackWindows.GetProcessId(target);
            if (target == IntPtr.Zero || !PlaybackWindows.IsUsableWindow(target) || process == 0
                || process == PlaybackWindows.CurrentProcessId)
                throw new InvalidOperationException("Окно игры не выбрано. Нажмите «Выбрать окно игры» и перейдите в неё за 3 секунды.");
            selectedKeyboardTarget = target;
            selectedKeyboardTargetProcess = process;
            RememberLastGame3130(target);
            RefreshKeyboardTargetControls();
        }

        private void RefreshKeyboardTargetControls()
        {
            if (!studioTransportReady || IsDisposed) return;
            selectGameWindowButton.Enabled = !isClosing && !IsDocumentBusy()
                && (tabControl1.SelectedTab == MainTabPage || NeonShellReady3180 && tabControl1.SelectedTab == MidiFilesTabPage);
            string title = IsSelectedKeyboardTargetValid() ? PlaybackWindows.GetTitle(selectedKeyboardTarget) : null;
            keyboardTargetLabel.Text = title != null
                ? "Окно: " + (string.IsNullOrWhiteSpace(title) ? "выбрано" : title)
                : "Выберите окно игры · доступен также переход за 3 с.";
            string shortcutFailure = null;
            if (Environment.OSVersion.Platform == PlatformID.Win32NT && !gkh.IsInstalled)
            {
                if (gkh.IsInitializing) keyboardTargetLabel.Text = "Подключаю горячие клавиши… · " + keyboardTargetLabel.Text;
                else
                {
                    keyboardTargetLabel.Text = "Горячие клавиши недоступны · " + keyboardTargetLabel.Text;
                    shortcutFailure = gkh.LastFailure?.Message;
                }
            }
            toolTip1.SetToolTip(keyboardTargetLabel, keyboardTargetLabel.Text
                + (string.IsNullOrWhiteSpace(shortcutFailure) ? "" : Environment.NewLine + shortcutFailure));
            RefreshLastGameButton3130();
            PublishStudioShortcutSnapshot();
        }

        private async Task ChooseKeyboardTargetAsync()
        {
            if (!Enabled || isClosing || IsDisposed || IsDocumentBusy()) return;
            if (NeonShellReady3180 && tabControl1.SelectedTab == MidiFilesTabPage)
            {
                // The shared catalog hero is an intentional route into the same
                // Main picker. Do not broaden any transport-start surface or
                // continue a delayed click after Stop retired its request.
                long accepted = studioShortcutOrder3123.CaptureStart();
                tabControl1.SelectedTab = MainTabPage;
                await studioTabTransitionTask;
                if (!studioShortcutOrder3123.IsCurrent(accepted) || isClosing || IsDisposed) return;
            }
            if (!Enabled || tabControl1.SelectedTab != MainTabPage || IsDocumentBusy()) return;
            var catalog = PlaybackWindows as IPlaybackWindowCatalog;
            if (catalog == null) { await SelectKeyboardTargetAsync(); return; }
            DialogResult result;
            PlaybackWindowChoice selected;
            using (var picker = new GameWindowPickerForm(catalog, selectedKeyboardTarget))
            {
                result = picker.ShowDialog(this); selected = picker.SelectedWindow;
            }
            if (isClosing || IsDisposed || IsDocumentBusy() || tabControl1.SelectedTab != MainTabPage) return;
            if (result == DialogResult.Retry) { await SelectKeyboardTargetAsync(); return; }
            if (result != DialogResult.OK || selected == null) return;
            if (!PlaybackWindows.IsUsableWindow(selected.Handle) || PlaybackWindows.GetProcessId(selected.Handle) != selected.ProcessId)
            {
                SetPlaylistStatus("Это окно уже закрыто. Откройте список и выберите игру снова.", true);
                return;
            }
            RememberKeyboardTarget(selected.Handle);
            RefreshStudioGuide39();
            RefreshWorkbenchPosition();
            SetPlaylistStatus("Окно выбрано: " + selected.Title + ". Нажмите «Играть», когда будете готовы.", false);
            await SuggestCheckedProfileForSelectedTargetAsync();
        }

        private Task SelectKeyboardTargetAsync()
        {
            if (!Enabled || tabControl1.SelectedTab != MainTabPage || IsDocumentBusy()) return Task.FromResult(0);
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            targetSelectionCancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            keyboardTargetCapturePending = true;
            PublishStudioShortcutSnapshot();
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) targetSelectionCancellation.Cancel();
            SetDocumentBusyControls();
            targetSelectionTask = RunSelectKeyboardTargetAsync(targetSelectionCancellation);
            return targetSelectionTask;
        }

        private async Task RunSelectKeyboardTargetAsync(CancellationTokenSource cancellation)
        {
            string status = "";
            bool failed = false, selected = false;
            try
            {
                await CapturePlaybackTargetAsync(IntPtr.Zero, cancellation.Token);
                selected = true;
                status = "Окно игры выбрано. " + startKey + " — играть, " + pauseKey
                    + " — пауза / продолжение, " + stopKey + " — стоп.";
            }
            catch (OperationCanceledException) { status = "Выбор окна отменён."; }
            catch (Exception error) { status = error.Message; failed = true; }
            finally
            {
                targetSelectionCancellation = null;
                keyboardTargetCapturePending = false;
                PublishStudioShortcutSnapshot();
                cancellation.Dispose();
                if (!isClosing && !IsDisposed)
                {
                    SetDocumentBusyControls();
                    RefreshKeyboardTargetControls();
                    SetPlaylistStatus(status, failed);
                }
            }
            if (selected && !isClosing && !IsDisposed) await SuggestCheckedProfileForSelectedTargetAsync();
        }

        private async Task<IntPtr> CapturePlaybackTargetAsync(IntPtr requested, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (!studioTransportAllowed || isClosing || IsDisposed)
                throw new OperationCanceledException(token);
            if (requested != IntPtr.Zero)
            {
                if (!IsSelectedKeyboardTargetValid() || requested != selectedKeyboardTarget)
                    throw new InvalidOperationException("Выбранное окно игры было закрыто. Выберите его заново.");
                if (IsCapturedTargetCurrent(requested, selectedKeyboardTargetProcess)) return requested;
                if (PlaybackWindows.ForegroundWindow != Handle)
                    throw new InvalidOperationException("Выбранное окно игры потеряло фокус или было закрыто. Ввод не начат.");
            }

            keyboardTargetCapturePending = true;
            PublishStudioShortcutSnapshot();
            try
            {
                for (int seconds = 3; seconds > 0; seconds--)
                {
                    studioCountdownSeconds = seconds;
                    RefreshStudioReadiness();
                    SetPlaylistStatus("Перейдите в окно игры. Выбор через " + seconds + " с…  «Стоп» / " + stopKey + " — отмена", false);
                    await StudioCountdownDelay(1000, token);
                    token.ThrowIfCancellationRequested();
                }
                if (!studioTransportAllowed || isClosing || IsDisposed) throw new OperationCanceledException(token);
                IntPtr target = PlaybackWindows.ForegroundWindow;
                if (requested != IntPtr.Zero)
                {
                    if (!IsCapturedTargetCurrent(requested, selectedKeyboardTargetProcess))
                        throw new InvalidOperationException("Выбранное окно игры не активно. Ввод не начат; выбранная цель сохранена.");
                    return requested;
                }
                RememberKeyboardTarget(target);
                return target;
            }
            finally { keyboardTargetCapturePending = false; studioCountdownSeconds = 0; PublishStudioShortcutSnapshot(); }
        }

        private Task StopStudioPlaybackAsync()
        { return StopStudioPlaybackWithCause3175Async(PlaybackStopCause3175.StopButton); }

        private async Task StopStudioPlaybackWithCause3175Async(PlaybackStopCause3175 cause)
        {
            CancellationTokenSource selection = targetSelectionCancellation;
            Task selecting = targetSelectionTask;
            CancellationTokenSource cancellation = playbackCancellation;
            PlaybackStopSignal3175 stopSignal = managedPlaybackStop3175;
            Task running = playbackTask;
            // Calibration owns a linked playback token. Record the initiating
            // action before any cancellation callback can reach the sender.
            stopSignal?.Record(cause);
            if (cancellation != null || Autoplayer.IsPlaying) Autoplayer.StopSong(stopSignal == null ? cause : stopSignal.CancellationCause);
            // Capture calibration cancellation and its task before the first
            // await, so old Stop cleanup cannot cancel a later replacement.
            Task calibrating = StopAudioCalibration39Async();
            Task manual = StopManualPiano31710Async();
            Task preview = StopLocalPreviewAsync();
            Task recognitionPreview = StopSongRecognitionPreview3170Async();
            selection?.Cancel();
            cancellation?.Cancel();
            // Stop captures every music owner before the first await. It does not cancel catalog fetching or imports.
            if (cancellation != null || Autoplayer.IsPlaying) await Autoplayer.StopPlaybackAsync();
            if (selection != null && selecting != null) await selecting;
            if (cancellation != null && running != null) await running;
            await Task.WhenAll(calibrating, manual, preview, recognitionPreview);
        }
    }
}
