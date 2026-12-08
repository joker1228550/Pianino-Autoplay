using System;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Utilities;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly Button manualStudioButton31710 = new StudioButton { Name = "ManualStudio31710", Text = "Ручной режим",
            ReservedCaptions = new[] { "Ручной режим", "Завершить", "Подготовка…" } };
        private readonly Button manualPreviewButton31710 = new StudioButton { Name = "ManualPreview31710", Text = "Играть самому",
            ReservedCaptions = new[] { "Играть самому", "Завершить", "Подготовка…" } };
        private readonly Label manualStudioCaption31710 = new Label { Name = "ManualStudioCaption31710", Text = "Вы играете по нотам в выбранном окне" };
        private readonly Label manualPreviewCaption31710 = new Label { Name = "ManualPreviewCaption31710", Text = "Ваши клавиши · записанное пианино" };
        private readonly Label manualStudioClock31710 = new Label { Name = "ManualStudioClock31710", Text = "—" };
        private readonly Label manualPreviewClock31710 = new Label { Name = "ManualPreviewClock31710", Text = "—" };
        private readonly PianoKeyboardControl manualStudioKeyboard31710 = new PianoKeyboardControl { Name = "ManualStudioKeyboard31710", PhysicalKeyLabels31710 = true,
            AccessibleName = "Красным — нажатые клавиши и сыгранные ноты текущего аккорда; цвет не подтверждает приём нот игрой" };
        private readonly System.Windows.Forms.Timer manualPianoTimer31710 = new System.Windows.Forms.Timer { Interval = 50 };
        private ManualPianoPanel31710 manualStudioPanel31710, manualPreviewPanel31710;
        private CancellationTokenSource manualPianoCancellation31710;
        private Task manualPianoTask31710 = Task.FromResult(0);
        private ManualPianoSession31710 manualPianoSession31710;
        private IManualPianoAudio31710 manualPianoAudio31710;
        private bool manualPianoLocal31710, manualPianoControlsReady31710, manualPianoCompleted31710;
        private IntPtr manualPianoTarget31710;
        private string manualPianoCompletion31710;
        private int manualPianoHighlightedMarker31710 = -2;
        private int manualPianoInputGeneration31710;
        private ManualPianoRouting31710 manualPianoRouting31710;
        private ManualPianoStepState31710 manualPianoPlaybackSnapshot31710;
        private ManualPianoStepState31710 ManualPianoPlaybackSnapshot31710 { get { return manualPianoPlaybackSnapshot31710; } }
        private event EventHandler ManualPianoProgressChanged31710;

        private bool IsManualPianoActive31710 { get { return manualPianoCancellation31710 != null; } }
        private bool IsManualPianoPaused31710 { get { return manualPianoSession31710 != null && manualPianoSession31710.IsPaused; } }
        private object ManualPianoSessionIdentity31710 { get { return manualPianoCancellation31710; } }
        private CancellationTokenSource ManualPianoCancellation31710 { get { return manualPianoCancellation31710; } }
        internal Func<IManualPianoAudio31710> ManualPianoAudioFactory31710 { get; set; } = () => new ManualPianoAudio31710();
        private event EventHandler ManualPianoStateChanged31710;
        private event EventHandler<ManualPianoKeyEventArgs31710> ManualPianoKeyChanged31710;

        private sealed class ManualPianoRouting31710
        {
            internal readonly CancellationTokenSource Owner;
            internal readonly IntPtr Target;
            internal readonly uint Process;
            internal readonly bool Local;
            internal ManualPianoRouting31710(CancellationTokenSource owner, IntPtr target, uint process, bool local)
            { Owner = owner; Target = target; Process = process; Local = local; }
        }

        private ManualPianoPanel31710 CreateManualPianoControls31710(bool local)
        {
            if (local)
            {
                if (manualPreviewPanel31710 == null)
                    manualPreviewPanel31710 = new ManualPianoPanel31710(manualPreviewButton31710, manualPreviewCaption31710,
                        manualPreviewClock31710, null) { Name = "ManualPreviewPanel31710" };
                return manualPreviewPanel31710;
            }
            if (manualStudioPanel31710 == null)
            {
                manualStudioPanel31710 = new ManualPianoPanel31710(manualStudioButton31710, manualStudioCaption31710,
                    manualStudioClock31710, manualStudioKeyboard31710, manualOverlaySettingsButton31710) { Name = "ManualStudioPanel31710" };
                manualStudioPanel31710.MeasuredHeightChanged += (sender, args) => RefreshBoundedPages3122();
            }
            return manualStudioPanel31710;
        }

        private void InitializeManualPiano31710()
        {
            if (manualPianoControlsReady31710) return;
            manualPianoControlsReady31710 = true;
            manualStudioButton31710.Click += async (sender, args) => await ToggleManualPiano31710Async(false);
            manualPreviewButton31710.Click += async (sender, args) => await ToggleManualPiano31710Async(true);
            gkh.PhysicalKeyChanged31710 += ManualPhysicalKeyChanged31710;
            manualPianoTimer31710.Tick += (sender, args) => RefreshManualPianoClock31710();
            previewVolume.ValueChanged += (sender, args) =>
            { if (manualPianoAudio31710 != null) manualPianoAudio31710.Volume = previewVolume.Value / 100f; };
            tabControl1.SelectedIndexChanged += (sender, args) =>
            {
                // Navigation is a view change, never a new score or a new input owner.
                if (IsManualPianoActive31710)
                { Interlocked.Increment(ref manualPianoInputGeneration31710); if (manualPianoLocal31710) SilenceManualPianoInput31710(); }
            };
            toolTip1.SetToolTip(manualStudioButton31710,
                "Сыграть выбранную композицию своими клавишами в выбранном окне. На каждой ноте или аккорде движение ждёт правильных клавиш; автоматические нажатия не отправляются.");
            toolTip1.SetToolTip(manualPreviewButton31710,
                "Сыграть выбранную композицию на компьютерной клавиатуре: 1–0, Q–M; Shift — чёрная клавиша. Ноты ждут правильного ввода. Красным — нажатые клавиши и сыгранные ноты текущего аккорда. В игру ввод не отправляется.");
            RefreshManualPianoControls31710();
        }

        private async Task ToggleManualPiano31710Async(bool local)
        {
            if (IsManualPianoActive31710) { await StopManualPiano31710Async(); return; }
            await StartManualPiano31710Async(local);
        }

        private bool IsManualPianoStartPage31710(bool local)
        { return tabControl1.SelectedTab == MainTabPage || local && tabControl1.SelectedTab == PianoOnlineTabPage; }

        private Task StartManualPiano31710Async(bool local)
        { return StartManualPianoWithOrder3180Async(local, studioShortcutOrder3123.CaptureStart()); }

        // A parent transport may already have accepted this start before an
        // editor flush or route change. Keep that epoch through the hand-off;
        // an F4 on the native hook thread must not become a fresh Play here.
        private async Task StartManualPianoWithOrder3180Async(bool local, long acceptedStart)
        {
            if (!studioShortcutOrder3123.IsCurrent(acceptedStart)
                || isClosing || IsDisposed || !Enabled || IsDocumentBusy() || localPreviewEditorRequest3163 != null
                || !IsManualPianoStartPage31710(local)) return;
            if (!await FlushEditorAsync() || !studioShortcutOrder3123.IsCurrent(acceptedStart) || IsDocumentBusy()
                || isClosing || IsDisposed || !IsManualPianoStartPage31710(local)) return;
            if (!Autoplayer.HasPlayableSong) return;
            if (!gkh.IsInstalled)
            {
                ShowManualPianoStatus31710(local, "Ручная игра недоступна: не удалось подключить наблюдение за клавиатурой.", true);
                return;
            }
            long revision;
            SongDocument snapshot = Autoplayer.CaptureImportSnapshot(out revision);
            string title = string.IsNullOrWhiteSpace(lastLoadedSongTitle) ? "Текущая композиция" : lastLoadedSongTitle;
            var owner = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            manualPianoCancellation31710 = owner;
            NeonSessionStarted3180(owner, local && tabControl1.SelectedTab == PianoOnlineTabPage ? 7 : 0, title, local, true);
            manualPianoLocal31710 = local; manualPianoCompleted31710 = false;
            manualPianoCompletion31710 = "Ручная игра завершена.";
            songRecognitionQueue3170?.SetPlaybackBusy(true);
            SetDocumentBusyControls(); PublishStudioShortcutSnapshot();
            // Publish the owner first so a later physical Stop can cancel it;
            // this check closes the interval before the snapshot was visible.
            if (!studioShortcutOrder3123.IsCurrent(acceptedStart)) owner.Cancel();
            manualPianoTask31710 = RunManualPiano31710Async(snapshot, revision, title, local, owner, acceptedStart);
            await manualPianoTask31710;
        }

        private async Task RunManualPiano31710Async(SongDocument snapshot, long revision, string title, bool local,
            CancellationTokenSource owner, long acceptedStart)
        {
            IManualPianoAudio31710 audio = null; Task audioTask = null;
            bool failed = false;
            try
            {
                await Task.Yield();
                CancellationToken token = owner.Token;
                ShowManualPianoStatus31710(local, "Подготовка ручной игры…", false);
                ManualPianoStepGuide31710 stepGuide = null;
                PlaybackTimeline timeline = await Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested();
                    var prepared = SongDocumentCodec.Prepare(snapshot);
                    var result = PlaybackTimeline.Create(prepared, false, token);
                    stepGuide = ManualPianoStepGuide31710.Create(result, token);
                    return result;
                }, token);
                token.ThrowIfCancellationRequested();
                if (Autoplayer.CurrentDocumentRevision != revision)
                    throw new OperationCanceledException(token);
                await PrepareManualOverlayForStart31710Async(timeline, token);
                token.ThrowIfCancellationRequested();
                IntPtr target;
                if (local)
                {
                    audio = ManualPianoAudioFactory31710();
                    if (audio == null) throw new InvalidOperationException("Не удалось подготовить ручное пианино.");
                    audio.Volume = previewVolume.Value / 100f;
                    manualPianoAudio31710 = audio;
                    audioTask = audio.RunAsync(token);
                    await audio.Ready;
                    token.ThrowIfCancellationRequested();
                    target = Handle;
                    PianoKeyboardPreview.PhysicalKeyLabels31710 = true;
                    PianoKeyboardPreview.SetManualInputFocus31710(true);
                    // Both real keyboards remain valid focus targets after a page change.
                    // Navigation itself does not seize focus from search or an editor.
                    manualStudioKeyboard31710.SetManualInputFocus31710(true);
                }
                else target = await CapturePlaybackTargetAsync(IsSelectedKeyboardTargetValid() ? selectedKeyboardTarget : IntPtr.Zero, token);
                token.ThrowIfCancellationRequested();
                if (!local) ValidateManualOverlayForTarget31710(target, timeline);
                if (!gkh.IsInstalled) throw new InvalidOperationException("Наблюдение за клавиатурой отключилось.");
                manualPianoTarget31710 = target;
                manualPianoSession31710 = new ManualPianoSession31710(timeline, title, revision, snapshot.Notes,
                    leadInMs: local ? 0 : GetManualOverlayLeadIn31710(timeline), stepGuide: stepGuide);
                manualPianoHighlightedMarker31710 = -2;
                if (local) previewSongLabel.Text = title;
                var routing = new ManualPianoRouting31710(owner, target, PlaybackWindows.GetProcessId(target), local);
                Volatile.Write(ref manualPianoRouting31710, routing);
                manualPianoTimer31710.Start();
                RefreshManualPianoControls31710(); PublishStudioShortcutSnapshot();
                ShowManualPianoStatus31710(local, local
                    ? "Ручное пианино ждёт ноту или аккорд: 1–0, Q–M; Shift — чёрная клавиша. Бирюзовым — ожидаемые клавиши, красным — сыгранные и удерживаемые."
                    : "Ручная игра ждёт правильные ноты в выбранном окне. Красным — ваши нажатия и сыгранные ноты текущего аккорда; это не подтверждение игры.", false);
                ManualPianoStateChanged31710?.Invoke(this, EventArgs.Empty);
                // The main keyboard becomes visible only after the accepted session
                // has updated the shell layout. Focus it after that layout, not while
                // its old inactive panel is still hidden.
                if (local && tabControl1.SelectedTab == MainTabPage) manualStudioKeyboard31710.Focus();
                else if (local && tabControl1.SelectedTab == PianoOnlineTabPage) PianoKeyboardPreview.Focus();
                if (audioTask != null) await audioTask;
                else await Task.Delay(Timeout.Infinite, token);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { failed = true; manualPianoCompletion31710 = "Не удалось продолжить ручную игру: " + error.Message; }
            finally
            {
                bool owns = ReferenceEquals(manualPianoCancellation31710, owner);
                if (owns) CancelManualPiano31710(manualPianoCompletion31710);
                else owner.Cancel();
                if (audioTask != null)
                {
                    try { await audioTask; }
                    catch (OperationCanceledException) { }
                    catch (Exception error) { failed = true; manualPianoCompletion31710 = "Ручное пианино остановлено: " + error.Message; }
                }
                try { audio?.Dispose(); }
                catch (Exception error) { failed = true; manualPianoCompletion31710 = "Ошибка завершения ручного пианино: " + error.Message; }
                if (owns)
                {
                    manualPianoTimer31710.Stop();
                    manualPianoSession31710?.End(); manualPianoSession31710 = null;
                    NeonSessionEnded3180(owner, manualPianoCompleted31710 && studioShortcutOrder3123.IsCurrent(acceptedStart), failed, manualPianoCompletion31710);
                    manualPianoAudio31710 = null; manualPianoCancellation31710 = null; manualPianoTarget31710 = IntPtr.Zero;
                    PianoKeyboardPreview.SetManualInputFocus31710(false);
                    manualStudioKeyboard31710.SetManualInputFocus31710(false);
                    manualPianoPlaybackSnapshot31710 = null; ManualPianoProgressChanged31710?.Invoke(this, EventArgs.Empty);
                    PianoKeyboardPreview.PhysicalKeyLabels31710 = false;
                    songRecognitionQueue3170?.SetPlaybackBusy(IsAnythingPlaying());
                    ManualPianoStateChanged31710?.Invoke(this, EventArgs.Empty);
                    if (!isClosing && !IsDisposed)
                    {
                        ClearNoteHighlightOnUiThread();
                        SetDocumentBusyControls(); PublishStudioShortcutSnapshot();
                        ShowManualPianoStatus31710(local, manualPianoCompletion31710, failed);
                    }
                }
                owner.Dispose();
            }
        }

        private void ManualPhysicalKeyChanged31710(object sender, GlobalKeyboardHook.PhysicalKeyEventArgs31710 args)
        {
            var routing = Volatile.Read(ref manualPianoRouting31710);
            if (routing == null || !IsHandleCreated || IsDisposed) return;
            int inputGeneration = Volatile.Read(ref manualPianoInputGeneration31710);
            // Read only the published HWND/owner on the native hook thread.
            // Text-control and page checks happen again on the UI thread.
            IntPtr edgeForeground = PlaybackWindows.ForegroundWindow;
            try
            {
                BeginInvoke((MethodInvoker)(() =>
                {
                    if (!ReferenceEquals(routing, Volatile.Read(ref manualPianoRouting31710)) || !ReferenceEquals(routing.Owner, manualPianoCancellation31710)) return;
                    // A UI pause/resume may overtake an already queued native
                    // down edge. Never turn that old press into a new attack.
                    // Up still releases its latched key for this same owner.
                    bool currentInput = inputGeneration == Volatile.Read(ref manualPianoInputGeneration31710);
                    if (args.IsDown && !currentInput) return;
                    bool settingsEdge = IsManualOwnedSurface31710(edgeForeground);
                    if (!ManualPianoScopeCurrent31710(routing) || (routing.Local && edgeForeground != routing.Target && !settingsEdge))
                    { CancelManualPiano31710(routing.Local ? "Ручная игра остановлена: фокус ввода изменился."
                        : "Ручная игра остановлена: прежнее окно игры недоступно."); return; }
                    if (!routing.Local && (edgeForeground != routing.Target || PlaybackWindows.ForegroundWindow != routing.Target))
                    {
                        PauseManualPianoForOwnerFocus31710(routing);
                        // Ignore a queued edge from another window even if the
                        // player has since returned to the game.
                        return;
                    }
                    ManualPianoSession31710 session = manualPianoSession31710;
                    if (session == null) return;
                    // Key-up always releases this same owner; a text field, capture dialog or
                    // placement surface never turns its key-down into a piano attack.
                    if (args.IsDown && !ManualPianoInputAllowed31710(routing, edgeForeground))
                    { SilenceManualPianoInput31710(); return; }
                    if (args.OtherModifier && currentInput)
                    {
                        session.Silence(); manualPianoAudio31710?.Silence();
                        RefreshManualPianoKeys31710(); ManualPianoStateChanged31710?.Invoke(this, EventArgs.Empty);
                    }
                    ManualPianoKey31710 note = args.IsDown
                        ? session.KeyDown((int)args.Key, args.Shift, args.OtherModifier)
                        : session.KeyUp((int)args.Key);
                    if (note == null) return;
                    if (args.IsDown) manualPianoAudio31710?.NoteOn(note.VirtualKey, note.MidiNote);
                    else manualPianoAudio31710?.NoteOff(note.VirtualKey);
                    RefreshManualPianoKeys31710();
                    ManualPianoKeyChanged31710?.Invoke(this, new ManualPianoKeyEventArgs31710(session, note, args.IsDown));
                    RefreshManualPianoClock31710();
                }));
            }
            catch (InvalidOperationException) { }
        }

        private bool ManualPianoScopeCurrent31710(ManualPianoRouting31710 routing)
        {
            if (isClosing || IsDisposed || routing == null || routing.Owner.IsCancellationRequested
                || !ReferenceEquals(routing, Volatile.Read(ref manualPianoRouting31710))
                || !ReferenceEquals(routing.Owner, manualPianoCancellation31710)) return false;
            IntPtr foreground = PlaybackWindows.ForegroundWindow;
            if (!routing.Local && !(routing.Target != Handle && PlaybackWindows.IsUsableWindow(routing.Target)
                && routing.Process != 0 && routing.Process != PlaybackWindows.CurrentProcessId
                && PlaybackWindows.GetProcessId(routing.Target) == routing.Process)) return false;
            return !routing.Local || foreground == routing.Target || foreground == Handle || IsManualOwnedSurface31710(foreground);
        }
        private bool IsManualOwnedSurface31710(IntPtr foreground)
        {
            if (foreground == IntPtr.Zero) return false;
            if (manualOverlayWindow31710 != null && !manualOverlayWindow31710.IsDisposed
                && manualOverlayWindow31710.IsHandleCreated && manualOverlayWindow31710.Handle == foreground) return true;
            return IsManualOwnedForm31710(this, foreground);
        }
        private static bool IsManualOwnedForm31710(Form owner, IntPtr foreground)
        {
            foreach (Form owned in owner.OwnedForms)
                if (!owned.IsDisposed && (owned.IsHandleCreated && owned.Handle == foreground || IsManualOwnedForm31710(owned, foreground))) return true;
            return false;
        }
        private bool ManualPianoInputAllowed31710(ManualPianoRouting31710 routing, IntPtr foreground)
        {
            if (!Enabled || ManualOverlayEditing31710 || IsManualOwnedSurface31710(foreground)) return false;
            if (!routing.Local) return foreground == routing.Target && PlaybackWindows.ForegroundWindow == routing.Target;
            if (foreground != Handle) return false;
            Control focus = this;
            while (true)
            {
                Control next = null;
                foreach (Control child in focus.Controls) if (child.ContainsFocus) { next = child; break; }
                if (next == null) break; focus = next;
            }
            return !(focus is TextBoxBase) && !(focus is NotationEditor) && !(focus is UpDownBase) && !(focus is ComboBox)
                && !(focus is PianoManualOverlaySlider3180) && !IsHotkeyCaptureSurface31710(focus);
        }
        private static bool IsHotkeyCaptureSurface31710(Control control)
        {
            for (Control current = control; current != null; current = current.Parent)
            {
                string name = (current.Name ?? "").ToLowerInvariant();
                if (name.Contains("hotkey") || name.Contains("shortcut") || name.Contains("keycapture")) return true;
            }
            return false;
        }
        private bool IsManualOverlaySettingsForeground31710(IntPtr foreground)
        {
            return manualOverlaySettingsDialog31710 != null && !manualOverlaySettingsDialog31710.IsDisposed
                && manualOverlaySettingsDialog31710.IsHandleCreated && manualOverlaySettingsDialog31710.Handle == foreground;
        }
        private void SilenceManualPianoInput31710()
        {
            var session = manualPianoSession31710;
            if (session == null || session.ActiveCount == 0) return;
            Interlocked.Increment(ref manualPianoInputGeneration31710);
            session.Silence(); manualPianoAudio31710?.Silence(); RefreshManualPianoKeys31710();
            ManualPianoStateChanged31710?.Invoke(this, EventArgs.Empty);
        }

        private void RefreshManualPianoKeys31710()
        {
            var session = manualPianoSession31710;
            ApplyManualPianoKeys31710(session, session == null ? null : session.CaptureStepState());
        }

        private void ApplyManualPianoKeys31710(ManualPianoSession31710 session, ManualPianoStepState31710 step)
        {
            ManualPianoKey31710[] keys = session == null || session.IsEnded ? null : session.ActiveKeys();
            int[] completed = session == null || session.IsEnded || step == null ? null : step.CompletedPitches;
            manualStudioKeyboard31710.SetManualActiveKeys31710(keys);
            PianoKeyboardPreview.SetManualActiveKeys31710(keys);
            manualStudioKeyboard31710.SetManualCompletedPitches31710(completed);
            PianoKeyboardPreview.SetManualCompletedPitches31710(completed);
            int[] remaining = session == null || session.IsEnded || step == null ? null : step.RemainingPitches;
            manualStudioKeyboard31710.SetManualExpectedPitches3182(remaining);
            PianoKeyboardPreview.SetManualExpectedPitches3182(remaining);
        }

        private static string ManualPianoPitchLabel31710(int pitch)
        {
            for (int index = 0; index < PianoKeyboardLayout.WhiteKeys.Length; index++)
            {
                string key = char.ToUpperInvariant(PianoKeyboardLayout.WhiteKeys[index]).ToString();
                int natural = PianoKeyboardLayout.GetMidiNote(index, false);
                if (pitch == natural) return key;
                if (pitch == natural + 1 && PianoKeyboardLayout.HasBlackKeyAfter(index)) return "Shift+" + key;
            }
            return pitch.ToString();
        }

        private void RefreshManualPianoStepCaption31710(ManualPianoSession31710 session, ManualPianoStepState31710 step)
        {
            string count = "сыграно " + step.CompletedPitches.Length + " из " + step.RequiredPitches.Length;
            string[] labels = step.RemainingPitches.Select(ManualPianoPitchLabel31710).ToArray();
            string remaining = string.Join(" ", labels);
            manualStudioPanel31710?.SetGuide3182(labels, session.IsPaused, step.AllCompleted);
            manualPreviewPanel31710?.SetGuide3182(labels, session.IsPaused, step.AllCompleted);
            string caption = session.IsPaused ? step.AllCompleted ? "Пауза · все ноты сыграны" : "Пауза · " + count
                : step.AllCompleted ? "Все ноты сыграны · завершение композиции"
                : (step.IsWaiting ? "Ожидание" : step.GuidePositionMs < 0 ? "Приготовьтесь" : "Далее")
                    + " · " + count + (remaining.Length == 0 ? "" : " · " + remaining);
            if (session.IsPaused && manualOverlayReadabilityBlocked31710)
                caption = "Пауза · увеличьте окно игры · " + count;
            string detail = caption + ". Красным — удерживаемые клавиши и сыгранные ноты текущего аккорда."
                + (remaining.Length == 0 ? "" : " Осталось нажать: " + remaining + ".");
            // These are two views of one immutable session, independent of its origin page.
            foreach (Label label in new[] { manualStudioCaption31710, manualPreviewCaption31710 })
            {
                if (label.Text != caption) label.Text = caption;
                if (label.AccessibleDescription != detail)
                { label.AccessibleDescription = detail; toolTip1.SetToolTip(label, detail); }
            }
        }

        private void RefreshManualPianoClock31710()
        {
            if (manualPianoCancellation31710 != null && !gkh.IsInstalled)
            {
                if (!manualPianoCancellation31710.IsCancellationRequested)
                    CancelManualPiano31710("Ручная игра остановлена: наблюдение за клавиатурой отключилось.");
                return;
            }
            var routing = Volatile.Read(ref manualPianoRouting31710);
            PauseManualPianoForOwnerFocus31710(routing);
            if (routing != null && !ManualPianoScopeCurrent31710(routing))
            { CancelManualPiano31710(routing.Local ? "Ручная игра остановлена: фокус ввода изменился."
                : "Ручная игра остановлена: прежнее окно игры недоступно."); return; }
            if (routing != null && !ManualPianoInputAllowed31710(routing, PlaybackWindows.ForegroundWindow)) SilenceManualPianoInput31710();
            var session = manualPianoSession31710;
            if (session != null && session.IsEnded) return;
            var step = session == null ? null : session.CaptureStepState();
            manualPianoPlaybackSnapshot31710 = step; ManualPianoProgressChanged31710?.Invoke(this, EventArgs.Empty);
            double position = step == null ? 0 : step.GuidePositionMs;
            string clock = session == null ? "—" : position < 0
                ? (session.IsPaused ? "Пауза · начало через " : "Начало через ") + Math.Max(1, (int)Math.Ceiling(-position / 1000))
                : FormatPreviewTime(Math.Max(0, position)) + " / " + FormatPreviewTime(session.DurationMs);
            if (manualStudioClock31710.Text != clock) manualStudioClock31710.Text = clock;
            if (manualPreviewClock31710.Text != clock) manualPreviewClock31710.Text = clock;
            if (session != null && session.Timeline != null)
            {
                RefreshManualPianoStepCaption31710(session, step);
                ApplyManualPianoKeys31710(session, step);
                if (manualPianoLocal31710)
                {
                    previewProgress.Value = session.DurationMs <= 0 ? 0 : Math.Max(0, Math.Min(1000, (int)(position * 1000 / session.DurationMs)));
                    previewTimeLabel.Text = clock;
                }
                var markers = session.Timeline.Markers;
                int low = 0, high = markers.Count;
                while (low < high)
                { int middle = low + (high - low) / 2; if (markers[middle].TimeMs <= position) low = middle + 1; else high = middle; }
                int songIndex = low > 0 ? markers[low - 1].SongIndex : -1;
                if (songIndex != manualPianoHighlightedMarker31710)
                {
                    manualPianoHighlightedMarker31710 = songIndex;
                    // This is the score's time cursor, never a keyboard-receipt
                    // event. Red keys come from physical holds or accepted
                    // user attacks of only the current score group.
                    if (manualPianoLocal31710)
                    {
                        if (songIndex >= 0 && songIndex < Autoplayer.SongEntryStart.Count && songIndex < Autoplayer.SongEntryLength.Count)
                            MirrorHighlightToPianoOnlineTab(Autoplayer.SongEntryStart[songIndex], Autoplayer.SongEntryLength[songIndex]);
                    }
                    else HighlightPlayingNote(songIndex);
                }
                if (step.AllCompleted && position >= session.DurationMs)
                    CancelManualPiano31710("Композиция сыграна. Ручная игра завершена.");
            }
        }

        private void ToggleManualPianoPause31710()
        {
            var session = manualPianoSession31710;
            if (session == null || manualPianoCancellation31710 == null || manualPianoCancellation31710.IsCancellationRequested) return;
            Interlocked.Increment(ref manualPianoInputGeneration31710);
            session.SetPaused(!session.IsPaused); manualPianoAudio31710?.Silence();
            RefreshManualPianoKeys31710(); RefreshManualPianoControls31710();
            ManualPianoStateChanged31710?.Invoke(this, EventArgs.Empty);
            PublishStudioShortcutSnapshot();
            RefreshGamePauseControls31710();
        }

        private void PauseManualPianoForOwnerFocus31710(ManualPianoRouting31710 routing)
        {
            if (routing == null || routing.Local || manualPianoSession31710 == null || manualPianoSession31710.IsPaused
                || !ManualPianoScopeCurrent31710(routing) || PlaybackWindows.ForegroundWindow == routing.Target) return;
            ToggleManualPianoPause31710();
        }

        private async Task ToggleManualPianoPause31710Async()
        {
            var session = manualPianoSession31710; var owner = manualPianoCancellation31710;
            if (session == null || owner == null || owner.IsCancellationRequested || gamePauseResumePending31710) return;
            if (!session.IsPaused || manualPianoLocal31710) { ToggleManualPianoPause31710(); return; }
            var routing = Volatile.Read(ref manualPianoRouting31710);
            if (routing == null || !ReferenceEquals(routing.Owner, owner)) return;
            ValidateManualOverlayForTarget31710(routing.Target, session.Timeline);
            gamePauseResumePending31710 = true; RefreshGamePauseControls31710();
            try
            {
                if (!IsSelectedKeyboardTargetValid() || selectedKeyboardTarget != routing.Target
                    || selectedKeyboardTargetProcess != routing.Process)
                    throw new InvalidOperationException("Прежнее окно ручной игры недоступно. Завершите сеанс и выберите окно заново.");
                await CapturePlaybackTargetAsync(routing.Target, owner.Token);
                owner.Token.ThrowIfCancellationRequested();
                if (!ReferenceEquals(owner, manualPianoCancellation31710) || !ReferenceEquals(session, manualPianoSession31710)
                    || !IsCapturedTargetCurrent(routing.Target, routing.Process)) return;
                ToggleManualPianoPause31710();
            }
            finally { gamePauseResumePending31710 = false; RefreshGamePauseControls31710(); }
        }

        private void CancelManualPiano31710(string message)
        {
            if (manualPianoCancellation31710 == null) return;
            Interlocked.Increment(ref manualPianoInputGeneration31710);
            manualPianoCompletion31710 = message;
            Volatile.Write(ref manualPianoRouting31710, null);
            // End intentionally makes IsComplete false, so record the actual musical
            // outcome once, before any cancellation, disposal or repeated Stop can end it.
            if (manualPianoSession31710 != null)
            {
                NeonCaptureSessionProgress3180(manualPianoCancellation31710, manualPianoSession31710.PositionMs, manualPianoSession31710.DurationMs);
                if (manualPianoSession31710.IsComplete) manualPianoCompleted31710 = true;
            }
            manualPianoSession31710?.End(); manualPianoAudio31710?.Silence();
            manualStudioKeyboard31710.ClearManualActiveKeys31710(); PianoKeyboardPreview.ClearManualActiveKeys31710();
            manualStudioKeyboard31710.SetManualCompletedPitches31710(null); PianoKeyboardPreview.SetManualCompletedPitches31710(null);
            manualStudioKeyboard31710.SetManualExpectedPitches3182(null); PianoKeyboardPreview.SetManualExpectedPitches3182(null);
            manualStudioPanel31710?.SetGuide3182(null, false, false); manualPreviewPanel31710?.SetGuide3182(null, false, false);
            manualPianoCancellation31710.Cancel();
            ManualPianoStateChanged31710?.Invoke(this, EventArgs.Empty);
        }

        private async Task StopManualPiano31710Async()
        {
            if (manualPianoCancellation31710 == null) return;
            Task running = manualPianoTask31710;
            CancelManualPiano31710("Ручная игра завершена.");
            await running;
        }

        private void RefreshManualPianoControls31710()
        {
            if (!manualPianoControlsReady31710 || IsDisposed) return;
            bool active = IsManualPianoActive31710, ready = manualPianoSession31710 != null;
            bool canStart = !IsDocumentBusy() && !editorHasError && !editorPreparationPending && Autoplayer.HasPlayableSong;
            manualStudioButton31710.Enabled = !isClosing && (active ? !manualPianoLocal31710 : canStart);
            manualPreviewButton31710.Enabled = !isClosing && (active ? manualPianoLocal31710 : canStart);
            manualStudioButton31710.Text = active && !manualPianoLocal31710 ? ready ? "Завершить" : "Подготовка…" : "Ручной режим";
            manualPreviewButton31710.Text = active && manualPianoLocal31710 ? ready ? "Завершить" : "Подготовка…" : "Играть самому";
            manualStudioPanel31710?.ShowKeyboard(active);
            if (!active || manualPianoLocal31710) manualStudioCaption31710.Text = "Вы играете по нотам в выбранном окне";
            else if (!ready) manualStudioCaption31710.Text = "Подготовка ручной игры…";
            if (!active || !manualPianoLocal31710) manualPreviewCaption31710.Text = "Ваши клавиши · записанное пианино";
            else if (!ready) manualPreviewCaption31710.Text = "Подготовка ручной игры…";
            if (!active || !ready)
            {
                manualStudioPanel31710?.SetGuide3182(null, false, false);
                manualPreviewPanel31710?.SetGuide3182(null, false, false);
            }
            if (!active) manualStudioClock31710.Text = manualPreviewClock31710.Text = "—";
            RefreshManualPianoClock31710();
        }

        private void ShowManualPianoStatus31710(bool local, string message, bool error)
        { if (isClosing || IsDisposed) return; if (local) SetPreviewStatus(message, error); else SetPlaylistStatus(message, error); }

        private void DisposeManualPiano31710()
        {
            if (!manualPianoControlsReady31710) return;
            manualPianoControlsReady31710 = false;
            gkh.PhysicalKeyChanged31710 -= ManualPhysicalKeyChanged31710;
            CancelManualPiano31710("Ручная игра завершена.");
            manualPianoTimer31710.Stop(); manualPianoTimer31710.Dispose(); manualPianoAudio31710?.Dispose();
        }
    }
}
