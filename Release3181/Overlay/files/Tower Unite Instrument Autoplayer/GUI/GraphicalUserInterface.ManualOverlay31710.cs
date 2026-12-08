using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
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
        private readonly Button manualOverlaySettingsButton31710 = new StudioButton {
            Name = "ManualOverlaySettings31710", Text = "Оверлей нот", AutoSize = true,
            MinimumSize = new Size(142, 36), AccessibleName = "Оверлей нот"
        };
        private System.Windows.Forms.Timer manualOverlayTimer31710;
        private PianoManualOverlayWindow31710 manualOverlayWindow31710;
        private PianoManualOverlaySettings31710 manualOverlaySettings31710, manualOverlayEditOrigin31710;
        private PianoManualOverlayScore31710 manualOverlayScore31710;
        private PianoManualOverlayTarget31710 manualOverlayTarget31710, manualOverlayPinnedTarget31710;
        private ManualPianoSession31710 manualOverlaySession31710;
        private readonly PianoManualOverlayIntent31710 manualOverlayIntent31710 = new PianoManualOverlayIntent31710();
        private bool[] manualOverlayPlayed31710 = new bool[0];
        private int manualOverlayGeneration31710, manualOverlayVisualRevision31710;
        private bool manualOverlayDisposed31710, manualOverlayFaulted31710, manualOverlayPreparing31710;
        private bool manualOverlayReadabilityBlocked31710;
        private Form manualOverlaySettingsDialog31710;
        private CancellationTokenSource manualOverlayPreparationCancellation31710;
        private PlaybackTimeline manualOverlayPreparedTimeline31710;
        private PianoManualOverlayScore31710 manualOverlayPreparedScore31710;
        private Rectangle manualOverlayViewport31710;
        private string manualOverlayLastPaint31710;
        private string ManualOverlaySettingsPath31710 { get { return Path.Combine(WorkspaceStorage.Current.Settings, "manual-overlay31710.json"); } }
        private bool ManualOverlayVisible31710 { get { return manualOverlayWindow31710 != null && !manualOverlayWindow31710.IsDisposed && manualOverlayWindow31710.Visible; } }
        private bool ManualOverlayPinned31710 { get { return manualOverlayIntent31710.Pinned; } }
        private bool ManualOverlayEditing31710 { get { return manualOverlayIntent31710.Editing; } }
        private string ManualOverlayReadabilityHint31710 { get { return manualOverlayReadabilityBlocked31710
            ? "Увеличьте окно игры или размер в «Оверлей нот», затем продолжите с " + pauseKey + "." : ""; } }

        private void InitializeManualOverlay31710()
        {
            manualOverlaySettings31710 = PianoManualOverlaySettings31710.Load(ManualOverlaySettingsPath31710);
            manualOverlayTimer31710 = new System.Windows.Forms.Timer { Interval = 16 };
            manualOverlayTimer31710.Tick += ManualOverlayTick31710;
            manualOverlaySettingsButton31710.Click += ManualOverlaySettingsClick31710;
            gkh.PhysicalKeyChanged31710 += ManualOverlayPhysicalKey31710;
            toolTip1.SetToolTip(manualOverlaySettingsButton31710,
                "Показать и настроить подсказки нот поверх игры. Оверлей доступен и без композиции.");
            ManualPianoStateChanged31710 += ManualOverlayStateChanged31710;
            ManualPianoKeyChanged31710 += ManualOverlayKeyChanged31710;
        }
        private void ManualOverlaySettingsClick31710(object sender, EventArgs args) { ShowManualOverlaySettings31710(); }
        private async Task PrepareManualOverlayForStart31710Async(PlaybackTimeline timeline, CancellationToken cancellation)
        {
            manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null;
            if (manualOverlayDisposed31710) return;
            // Validate all prepared pitches even when automatic overlay display is off.
            var score = await Task.Run(() => PianoManualOverlayScore31710.FromTimeline(timeline, cancellation), cancellation);
            cancellation.ThrowIfCancellationRequested();
            if (manualOverlayDisposed31710 || isClosing || IsDisposed) throw new OperationCanceledException(cancellation);
            manualOverlayPreparedTimeline31710 = timeline; manualOverlayPreparedScore31710 = score;
        }
        private double GetManualOverlayLeadIn31710(PlaybackTimeline timeline)
        {
            return manualOverlaySettings31710 != null && (manualOverlaySettings31710.Enabled || manualOverlayIntent31710.Pinned)
                && ReferenceEquals(timeline, manualOverlayPreparedTimeline31710) && manualOverlayPreparedScore31710 != null ? 3000 : 0;
        }
        private void ValidateManualOverlayForTarget31710(IntPtr target, PlaybackTimeline timeline)
        {
            if (manualOverlaySettings31710 == null || (!manualOverlaySettings31710.Enabled && !manualOverlayIntent31710.Pinned)) return;
            if (manualOverlaySession31710 != null && ReferenceEquals(timeline, manualOverlaySession31710.Timeline)
                && manualOverlayIntent31710.HiddenForSession && !manualOverlayIntent31710.Pinned) return;
            var state = PianoManualOverlayNative31710.ReadTarget(new PianoManualOverlayTarget31710(target));
            var range = manualOverlaySettings31710.AllKeys ? PianoManualOverlayRange31710.Complete
                : ReferenceEquals(timeline, manualOverlayPreparedTimeline31710) && manualOverlayPreparedScore31710 != null
                    ? manualOverlayPreparedScore31710.CompositionRange
                    : manualOverlaySession31710 != null && ReferenceEquals(timeline, manualOverlaySession31710.Timeline)
                        && manualOverlayScore31710 != null ? manualOverlayScore31710.CompositionRange : PianoManualOverlayRange31710.Complete;
            // The existing transport owns target loss. A window closed between capture
            // and this read is retired by that policy, not replaced with desktop geometry.
            if (!state.Exists) return;
            Rectangle bounds = PianoManualOverlayLayout31710.Place(state.Client, manualOverlaySettings31710, range);
            if (!PianoManualOverlayLayout31710.IsReadable(bounds, range))
                throw new InvalidOperationException("Для всех клавиш партии недостаточно места. Увеличьте окно игры или измените размер в «Оверлей нот».");
        }
        private void ShowManualOverlaySettings31710()
        {
            if (isClosing || IsDisposed || manualOverlayDisposed31710) return;
            PauseForManualOverlayConfiguration31710();
            var existing = manualOverlaySettingsDialog31710 as PianoManualOverlaySettingsDialog31710;
            if (existing != null && !existing.IsDisposed) { existing.Show(this); existing.Activate(); RefreshManualOverlaySettings31710(); return; }
            var dialog = new PianoManualOverlaySettingsDialog31710(manualOverlaySettings31710, pauseKey.ToString(), stopKey.ToString());
            manualOverlaySettingsDialog31710 = dialog;
            dialog.ShowOverlayRequested += (sender, args) => ShowManualOverlay31710(false);
            dialog.HideOverlayRequested += (sender, args) => HideManualOverlay31710();
            dialog.CustomizeRequested += (sender, args) => { ShowManualOverlay31710(true); if (ManualOverlayEditing31710 && ManualOverlayVisible31710) dialog.Hide(); };
            dialog.AppearanceChanged += (sender, args) => {
                manualOverlaySettings31710 = dialog.SelectedSettings;
                manualOverlayVisualRevision31710++; manualOverlayFaulted31710 = false;
                ManualOverlayStateChanged31710(this, EventArgs.Empty);
            };
            dialog.ResetRequested += (sender, args) => {
                manualOverlaySettings31710.ResetPlacement(); manualOverlayVisualRevision31710++;
                dialog.SetSettings(manualOverlaySettings31710); ManualOverlayTick31710(this, EventArgs.Empty);
            };
            dialog.FormClosing += (sender, args) => {
                if (manualOverlayDisposed31710 || isClosing) return;
                if (!SaveManualOverlaySettings31710()) args.Cancel = true;
            };
            dialog.FormClosed += (sender, args) => {
                if (ReferenceEquals(manualOverlaySettingsDialog31710, dialog)) manualOverlaySettingsDialog31710 = null;
                // Closing settings does not change P, H, the selected music or keyboard focus.
                if (!manualOverlayDisposed31710) ManualOverlayTick31710(this, EventArgs.Empty);
            };
            dialog.Show(this); RefreshManualOverlaySettings31710();
        }
        private void PauseForManualOverlayConfiguration31710()
        {
            if (manualPianoSession31710 != null && !manualPianoSession31710.IsPaused && !manualPianoSession31710.IsEnded)
                ToggleManualPianoPause31710();
        }
        private void ShowManualOverlay31710(bool configure)
        {
            if (manualOverlayDisposed31710 || isClosing || IsDisposed) return;
            manualOverlayFaulted31710 = false;
            if (configure)
            {
                PauseForManualOverlayConfiguration31710();
                if (!manualOverlayIntent31710.Editing) manualOverlayEditOrigin31710 = manualOverlaySettings31710.ValidatedCopy();
                manualOverlayIntent31710.BeginEdit();
            }
            else manualOverlayIntent31710.Show();
            manualOverlayVisualRevision31710++; manualOverlayTimer31710.Start();
            ManualOverlayTick31710(this, EventArgs.Empty);
        }
        private void HideManualOverlay31710()
        {
            manualOverlayIntent31710.Hide(manualOverlaySession31710 != null && !manualOverlaySession31710.IsEnded);
            manualOverlayReadabilityBlocked31710 = false;
            manualOverlayEditOrigin31710 = null; manualOverlayLastPaint31710 = null;
            if (manualOverlayWindow31710 != null) manualOverlayWindow31710.HideOverlay();
            if (manualOverlaySession31710 == null) manualOverlayTimer31710.Stop();
            RefreshManualOverlaySettings31710();
        }
        private void CompleteManualOverlayEdit31710(bool cancel)
        {
            if (!manualOverlayIntent31710.Editing) return;
            if (cancel && manualOverlayEditOrigin31710 != null)
            {
                manualOverlaySettings31710.CenterX = manualOverlayEditOrigin31710.CenterX;
                manualOverlaySettings31710.Top = manualOverlayEditOrigin31710.Top;
                manualOverlaySettings31710.Width = manualOverlayEditOrigin31710.Width;
                manualOverlaySettings31710.Height = manualOverlayEditOrigin31710.Height;
                manualOverlaySettings31710.Scale = manualOverlayEditOrigin31710.Scale;
            }
            manualOverlayIntent31710.CompleteEdit(); manualOverlayEditOrigin31710 = null;
            manualOverlayWindow31710?.SetEditing(false); manualOverlayVisualRevision31710++;
            if (!cancel) SaveManualOverlaySettings31710();
            var dialog = manualOverlaySettingsDialog31710 as PianoManualOverlaySettingsDialog31710;
            if (dialog != null && !dialog.IsDisposed) { dialog.SetSettings(manualOverlaySettings31710); dialog.Show(this); }
            // Return to the original pin/automatic state and stop the idle timer if no visibility reason remains.
            ManualOverlayStateChanged31710(this, EventArgs.Empty);
        }
        private void ManualOverlayPhysicalKey31710(object sender, GlobalKeyboardHook.PhysicalKeyEventArgs31710 args)
        {
            if (!args.IsDown || args.Key != Keys.Escape || !IsHandleCreated || IsDisposed) return;
            try { BeginInvoke((MethodInvoker)(() => CompleteManualOverlayEdit31710(true))); }
            catch (InvalidOperationException) { }
        }
        private bool SaveManualOverlaySettings31710()
        {
            try { manualOverlaySettings31710.Save(ManualOverlaySettingsPath31710); return true; }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { SetPlaylistStatus("Не удалось сохранить настройки «Оверлей нот». " + error.Message, true); return false; }
        }
        private void RefreshManualOverlaySettings31710()
        {
            var dialog = manualOverlaySettingsDialog31710 as PianoManualOverlaySettingsDialog31710;
            if (dialog == null || dialog.IsDisposed || !dialog.Visible) return;
            dialog.IsOverlayShown = ManualOverlayVisible31710;
            bool selected = manualOverlayTarget31710 != null || manualOverlayPinnedTarget31710 != null &&
                PianoManualOverlayNative31710.ReadTarget(manualOverlayPinnedTarget31710).Exists;
            dialog.SetTargetHint(selected ? "Положение привязано к клиентской области выбранной игры."
                : "Игра не выбрана. Оверлей показан на текущем экране.");
        }
        private void ManualOverlayStateChanged31710(object sender, EventArgs args)
        {
            if (manualOverlayDisposed31710 || isClosing || IsDisposed) return;
            var session = manualPianoSession31710;
            bool usable = session != null && !session.IsEnded;
            if (!usable)
            {
                if (manualOverlaySession31710 != null)
                {
                    manualOverlayGeneration31710++; CancelManualOverlayPreparation31710();
                    manualOverlaySession31710 = null; manualOverlayScore31710 = null; manualOverlayTarget31710 = null;
                    manualOverlayPlayed31710 = new bool[0]; manualOverlayPreparing31710 = false;
                    manualOverlayReadabilityBlocked31710 = false;
                    manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null; manualOverlayVisualRevision31710++;
                }
                if (!manualOverlayIntent31710.Pinned && !manualOverlayIntent31710.Editing)
                { manualOverlayTimer31710.Stop(); manualOverlayWindow31710?.HideOverlay(); RefreshManualOverlaySettings31710(); return; }
            }
            else
            {
                if (!ReferenceEquals(manualOverlaySession31710, session))
                {
                    manualOverlayGeneration31710++; CancelManualOverlayPreparation31710(); manualOverlayIntent31710.NewSession();
                    manualOverlaySession31710 = session;
                    manualOverlayTarget31710 = !manualPianoLocal31710 && manualPianoTarget31710 != IntPtr.Zero ? new PianoManualOverlayTarget31710(manualPianoTarget31710) : null;
                    manualOverlayScore31710 = ReferenceEquals(session.Timeline, manualOverlayPreparedTimeline31710) ? manualOverlayPreparedScore31710 : null;
                    manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null;
                    manualOverlayPlayed31710 = new bool[manualOverlayScore31710 == null ? 0 : manualOverlayScore31710.Count];
                    manualOverlayFaulted31710 = false; manualOverlayPreparing31710 = false; manualOverlayVisualRevision31710++;
                    manualOverlayReadabilityBlocked31710 = false;
                }
                if (manualOverlayScore31710 != null) manualOverlayScore31710.RestoreProgress(session, manualOverlayPlayed31710);
                if (manualOverlayScore31710 == null && !manualOverlayPreparing31710)
                {
                    manualOverlayPreparing31710 = true; manualOverlayPreparationCancellation31710 = new CancellationTokenSource();
                    var preparation = PrepareManualOverlayScore31710Async(session, manualOverlayGeneration31710, manualOverlayPreparationCancellation31710.Token);
                }
            }
            if (!manualOverlayFaulted31710) { manualOverlayTimer31710.Start(); ManualOverlayTick31710(this, EventArgs.Empty); }
        }
        private async Task PrepareManualOverlayScore31710Async(ManualPianoSession31710 session, int generation, CancellationToken cancellation)
        {
            try
            {
                var score = await Task.Run(() => PianoManualOverlayScore31710.FromTimeline(session.Timeline, cancellation), cancellation);
                cancellation.ThrowIfCancellationRequested();
                if (manualOverlayDisposed31710 || IsDisposed || isClosing || generation != manualOverlayGeneration31710
                    || !ReferenceEquals(session, manualPianoSession31710) || session.IsEnded) return;
                manualOverlayScore31710 = score; manualOverlayPlayed31710 = new bool[score.Count]; manualOverlayPreparing31710 = false;
                score.RestoreProgress(session, manualOverlayPlayed31710); manualOverlayVisualRevision31710++;
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            { if (!manualOverlayDisposed31710 && !IsDisposed && !isClosing && generation == manualOverlayGeneration31710) FailManualOverlay31710(error); }
        }
        private void ManualOverlayKeyChanged31710(object sender, ManualPianoKeyEventArgs31710 args)
        {
            if (manualOverlayDisposed31710 || args == null || !args.IsDown || args.Key == null
                || !ReferenceEquals(args.Session, manualOverlaySession31710) || args.Session.IsEnded || args.Session.IsPaused) return;
            if (manualOverlayScore31710 != null && args.AcceptedStartMs.HasValue)
                manualOverlayScore31710.MarkAccepted(args.Key.MidiNote, args.AcceptedStartMs.Value, manualOverlayPlayed31710);
        }
        private PianoManualOverlayRange31710 CurrentManualOverlayRange31710
        {
            get { return manualOverlaySettings31710.AllKeys ? PianoManualOverlayRange31710.Complete
                : manualOverlayScore31710 == null ? PianoManualOverlayRange31710.Reference : manualOverlayScore31710.CompositionRange; }
        }
        private void ManualOverlayTick31710(object sender, EventArgs args)
        {
            if (manualOverlayDisposed31710 || IsDisposed || isClosing || manualOverlayFaulted31710) return;
            try
            {
                var session = manualOverlaySession31710;
                bool active = session != null && !session.IsEnded && ReferenceEquals(session, manualPianoSession31710);
                var target = PianoManualOverlayNative31710.ReadTarget(manualOverlayTarget31710);
                // A live resize must never turn the complete score into tiny unreadable
                // lanes. Preserve the current chord, pause once and wait for an explicit
                // F3 after the user restores sufficient space. Do this before the normal
                // minimum-window visibility check, which would otherwise merely hide it.
                bool wantsOverlay = manualOverlayIntent31710.ShouldShow(manualOverlaySettings31710.Enabled, true, true);
                bool watchSize = active && !manualPianoLocal31710 && target.Exists && target.Visible && !target.Minimized && wantsOverlay;
                var sessionRange = CurrentManualOverlayRange31710;
                bool tooSmall = watchSize && !PianoManualOverlayLayout31710.IsReadable(
                    PianoManualOverlayLayout31710.Place(target.Client, manualOverlaySettings31710, sessionRange), sessionRange);
                if (tooSmall)
                {
                    bool changed = !manualOverlayReadabilityBlocked31710;
                    manualOverlayReadabilityBlocked31710 = true;
                    if (!session.IsPaused) ToggleManualPianoPause31710();
                    if (changed) ShowManualPianoStatus31710(false, "Ручная игра на паузе. " + ManualOverlayReadabilityHint31710, false);
                    manualOverlayWindow31710?.HideOverlay(); manualOverlayLastPaint31710 = null;
                    manualOverlayTimer31710.Interval = 100; RefreshManualOverlaySettings31710(); return;
                }
                if (manualOverlayReadabilityBlocked31710 && (watchSize || !wantsOverlay))
                {
                    manualOverlayReadabilityBlocked31710 = false;
                    // Geometry recovery is not consent to resume the music.
                    RefreshManualPianoClock31710();
                    if (session != null && session.IsPaused) ShowManualPianoStatus31710(false,
                        "Размер оверлея восстановлен. Нажмите " + pauseKey + ", чтобы продолжить с сохранённой позиции.", false);
                }
                bool available = !manualPianoLocal31710 && target.Exists && target.Visible && !target.Minimized
                    && target.Foreground == manualPianoTarget31710 && target.Client.Width >= 320 && target.Client.Height >= 240;
                if (!manualOverlayIntent31710.ShouldShow(manualOverlaySettings31710.Enabled, active, available))
                { manualOverlayWindow31710?.HideOverlay(); manualOverlayLastPaint31710 = null; RefreshManualOverlaySettings31710(); return; }
                Rectangle viewport = target.Exists && target.Visible && !target.Minimized ? target.Client : Rectangle.Empty;
                if (viewport.IsEmpty && (manualOverlayIntent31710.Pinned || manualOverlayIntent31710.Editing))
                {
                    IntPtr selected = IsSelectedKeyboardTargetValid() ? selectedKeyboardTarget : IntPtr.Zero;
                    if (selected != IntPtr.Zero && (manualOverlayPinnedTarget31710 == null || manualOverlayPinnedTarget31710.Handle != selected))
                        manualOverlayPinnedTarget31710 = new PianoManualOverlayTarget31710(selected);
                    if (selected == IntPtr.Zero) manualOverlayPinnedTarget31710 = null;
                    var pinnedTarget = PianoManualOverlayNative31710.ReadTarget(manualOverlayPinnedTarget31710);
                    if (pinnedTarget.Exists && pinnedTarget.Visible && !pinnedTarget.Minimized) viewport = pinnedTarget.Client;
                }
                if (viewport.IsEmpty)
                    using (new PianoManualOverlayNative31710.DpiScope()) viewport = Screen.FromControl(this).WorkingArea;
                manualOverlayViewport31710 = viewport;
                var range = CurrentManualOverlayRange31710;
                Rectangle bounds = manualOverlayWindow31710 != null && manualOverlayIntent31710.Editing && manualOverlayWindow31710.Interacting
                    ? manualOverlayWindow31710.Bounds : PianoManualOverlayLayout31710.Place(viewport, manualOverlaySettings31710, range);
                if (bounds.Width < 120 || bounds.Height < 100) throw new InvalidOperationException("Недостаточно места для оверлея на текущем экране.");
                var frame = CaptureManualOverlayFrame31710(active ? session : null);
                if (manualOverlayWindow31710 == null || manualOverlayWindow31710.IsDisposed)
                {
                    manualOverlayWindow31710 = new PianoManualOverlayWindow31710();
                    manualOverlayWindow31710.EditCompleted += (s, e) => CompleteManualOverlayEdit31710(false);
                    manualOverlayWindow31710.EditCanceled += (s, e) => CompleteManualOverlayEdit31710(true);
                    manualOverlayWindow31710.PlacementChanged += (s, e) => {
                        if (!manualOverlayIntent31710.Editing) return;
                        PianoManualOverlayLayout31710.Remember(manualOverlayWindow31710.Bounds, manualOverlayViewport31710,
                            CurrentManualOverlayRange31710, manualOverlaySettings31710);
                        manualOverlayVisualRevision31710++;
                    };
                    manualOverlayLastPaint31710 = null;
                }
                manualOverlayWindow31710.PlacementViewport = viewport;
                string signature = manualOverlayVisualRevision31710 + ":" + frame.PositionMs.ToString("R", System.Globalization.CultureInfo.InvariantCulture)
                    + ":" + frame.Paused + ":" + frame.Configuring + ":" + frame.Idle + ":" + frame.CompletedInGroup + ":" + frame.RequiredInGroup
                    + ":" + string.Join(",", frame.Held.OrderBy(value => value)) + ":" + frame.PauseKey + ":" + frame.StopKey
                    + ":" + frame.Loading + ":" + frame.WaitingForInput + ":" + frame.Dense
                    + ":" + string.Join(",", frame.Completed.OrderBy(value => value))
                    + ":" + string.Join(",", frame.Remaining.OrderBy(value => value));
                if (!manualOverlayWindow31710.Visible || manualOverlayWindow31710.PresentedBounds != bounds || signature != manualOverlayLastPaint31710)
                { manualOverlayWindow31710.Present(frame, bounds, manualOverlaySettings31710.Opacity); manualOverlayLastPaint31710 = signature; }
                int nextInterval = !active || frame.Paused ? 100 : frame.WaitingForInput ? 33 : 16;
                if (manualOverlayTimer31710.Interval != nextInterval) manualOverlayTimer31710.Interval = nextInterval;
                RefreshManualOverlaySettings31710();
            }
            catch (Exception error) { FailManualOverlay31710(error); }
        }
        private PianoManualOverlayFrame31710 CaptureManualOverlayFrame31710(ManualPianoSession31710 session)
        {
            var frame = new PianoManualOverlayFrame31710 {
                Idle = session == null, Configuring = manualOverlayIntent31710.Editing, Range = CurrentManualOverlayRange31710,
                PanelOpacity = manualOverlaySettings31710.Opacity, LookAheadMs = manualOverlaySettings31710.LookAheadMs,
                PauseKey = pauseKey.ToString(), StopKey = stopKey.ToString()
            };
            if (session == null) return frame;
            var step = session.CaptureStepState(); bool dense = false;
            frame.SongName = session.SongName; frame.PositionMs = step.GuidePositionMs; frame.DurationMs = session.DurationMs;
            frame.Paused = session.IsPaused; frame.Loading = manualOverlayPreparing31710; frame.WaitingForInput = step.IsWaiting;
            frame.RequiredInGroup = step.RequiredPitches.Length; frame.CompletedInGroup = step.CompletedPitches.Length;
            frame.Remaining = new HashSet<int>(step.RemainingPitches); frame.Completed = new HashSet<int>(step.CompletedPitches);
            frame.Notes = manualOverlayScore31710 == null ? new PianoManualOverlayNote31710[0]
                : manualOverlayScore31710.Visible(step.GuidePositionMs, manualOverlaySettings31710.LookAheadMs, 4096, out dense);
            frame.Dense = dense; frame.Played = manualOverlayPlayed31710;
            frame.Held = new HashSet<int>(session.ActiveKeys().Select(key => key.MidiNote)); return frame;
        }
        private void FailManualOverlay31710(Exception error)
        {
            manualOverlayFaulted31710 = true; manualOverlayPreparing31710 = false; CancelManualOverlayPreparation31710();
            manualOverlayIntent31710.CompleteEdit(); manualOverlayEditOrigin31710 = null;
            manualOverlayTimer31710?.Stop(); DisposeManualOverlayWindow31710(); RefreshManualOverlaySettings31710();
            if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось показать «Оверлей нот». Откройте его настройки, чтобы повторить. " + error.Message, true);
        }
        private void DisposeManualOverlayWindow31710()
        { var window = manualOverlayWindow31710; manualOverlayWindow31710 = null; manualOverlayLastPaint31710 = null; if (window != null) { window.HideOverlay(); window.Dispose(); } }
        private void CancelManualOverlayPreparation31710()
        { var cancellation = manualOverlayPreparationCancellation31710; manualOverlayPreparationCancellation31710 = null; if (cancellation != null) { cancellation.Cancel(); cancellation.Dispose(); } }
        private void DisposeManualOverlay31710()
        {
            if (manualOverlayDisposed31710) return;
            manualOverlayDisposed31710 = true; manualOverlayGeneration31710++; CancelManualOverlayPreparation31710();
            ManualPianoStateChanged31710 -= ManualOverlayStateChanged31710; ManualPianoKeyChanged31710 -= ManualOverlayKeyChanged31710;
            gkh.PhysicalKeyChanged31710 -= ManualOverlayPhysicalKey31710; manualOverlaySettingsButton31710.Click -= ManualOverlaySettingsClick31710;
            if (manualOverlayTimer31710 != null) { manualOverlayTimer31710.Stop(); manualOverlayTimer31710.Tick -= ManualOverlayTick31710; manualOverlayTimer31710.Dispose(); manualOverlayTimer31710 = null; }
            manualOverlaySettingsDialog31710?.Dispose(); manualOverlaySettingsDialog31710 = null; DisposeManualOverlayWindow31710();
            manualOverlaySession31710 = null; manualOverlayScore31710 = null; manualOverlayTarget31710 = null; manualOverlayPinnedTarget31710 = null;
            manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null; manualOverlayPlayed31710 = new bool[0];
        }
    }
}
