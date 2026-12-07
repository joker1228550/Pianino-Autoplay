using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        // The manual panel places this button; this partial owns its lifecycle.
        private readonly Button manualOverlaySettingsButton31710 = new StudioButton {
            Name = "ManualOverlaySettings31710", Text = "HUD…", AutoSize = true,
            MinimumSize = new Size(70, 32), AccessibleName = "Настроить HUD ручного режима"
        };
        private System.Windows.Forms.Timer manualOverlayTimer31710;
        private PianoManualOverlayWindow31710 manualOverlayWindow31710;
        private PianoManualOverlaySettings31710 manualOverlaySettings31710;
        private PianoManualOverlayScore31710 manualOverlayScore31710;
        private PianoManualOverlayTarget31710 manualOverlayTarget31710;
        private ManualPianoSession31710 manualOverlaySession31710;
        private bool[] manualOverlayPlayed31710 = new bool[0];
        private readonly List<ManualPianoKeyEventArgs31710> manualOverlayPending31710 = new List<ManualPianoKeyEventArgs31710>();
        private int manualOverlayGeneration31710;
        private bool manualOverlayDisposed31710, manualOverlayFaulted31710, manualOverlayPreparing31710;
        private Form manualOverlaySettingsDialog31710;
        private CancellationTokenSource manualOverlayPreparationCancellation31710;
        private PlaybackTimeline manualOverlayPreparedTimeline31710;
        private PianoManualOverlayScore31710 manualOverlayPreparedScore31710;
        private string ManualOverlaySettingsPath31710 { get { return Path.Combine(WorkspaceStorage.Current.Settings, "manual-overlay31710.json"); } }

        private void InitializeManualOverlay31710()
        {
            manualOverlaySettings31710 = PianoManualOverlaySettings31710.Load(ManualOverlaySettingsPath31710);
            manualOverlayTimer31710 = new System.Windows.Forms.Timer { Interval = 33 };
            manualOverlayTimer31710.Tick += ManualOverlayTick31710;
            manualOverlaySettingsButton31710.Click += ManualOverlaySettingsClick31710;
            toolTip1.SetToolTip(manualOverlaySettingsButton31710,
                "Расположение, размер и прозрачность подсказок над игрой. Оконный или безрамочный режим.");
            ManualPianoStateChanged31710 += ManualOverlayStateChanged31710;
            ManualPianoKeyChanged31710 += ManualOverlayKeyChanged31710;
        }

        private void ManualOverlaySettingsClick31710(object sender, EventArgs args) { ShowManualOverlaySettings31710(); }

        private async Task PrepareManualOverlayForStart31710Async(PlaybackTimeline timeline, CancellationToken cancellation)
        {
            manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null;
            if (manualOverlayDisposed31710 || manualOverlaySettings31710 == null || !manualOverlaySettings31710.Enabled) return;
            var score = await Task.Run(() => PianoManualOverlayScore31710.FromTimeline(timeline, cancellation), cancellation);
            cancellation.ThrowIfCancellationRequested();
            if (manualOverlayDisposed31710 || isClosing || IsDisposed) throw new OperationCanceledException(cancellation);
            manualOverlayPreparedTimeline31710 = timeline; manualOverlayPreparedScore31710 = score;
        }

        private double GetManualOverlayLeadIn31710(PlaybackTimeline timeline)
        {
            return manualOverlaySettings31710 != null && manualOverlaySettings31710.Enabled
                && ReferenceEquals(timeline, manualOverlayPreparedTimeline31710) && manualOverlayPreparedScore31710 != null ? 3000 : 0;
        }

        private void ShowManualOverlaySettings31710()
        {
            if (isClosing || IsDisposed || manualOverlayDisposed31710) return;
            // Opening normal application settings is an intentional focus change;
            // the manual session stays paused until the user resumes it.
            if (manualPianoSession31710 != null && !manualPianoSession31710.IsPaused && !manualPianoSession31710.IsEnded)
                ToggleManualPianoPause31710();
            if (manualOverlayWindow31710 != null) manualOverlayWindow31710.HideOverlay();
            using (var dialog = new PianoManualOverlaySettingsDialog31710(manualOverlaySettings31710,
                pauseKey.ToString(), stopKey.ToString()))
            {
                manualOverlaySettingsDialog31710 = dialog;
                DialogResult result;
                try { result = dialog.ShowDialog(this); }
                finally { manualOverlaySettingsDialog31710 = null; }
                if (result != DialogResult.OK) return;
                var next = dialog.SelectedSettings.ValidatedCopy();
                try { next.Save(ManualOverlaySettingsPath31710); }
                catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
                {
                    MessageBox.Show(this, "Не удалось сохранить настройки HUD. " + error.Message,
                        "Настройки HUD", MessageBoxButtons.OK, MessageBoxIcon.Error); return;
                }
                manualOverlaySettings31710 = next;
                manualOverlayFaulted31710 = false;
                ManualOverlayStateChanged31710(this, EventArgs.Empty);
            }
        }

        private void ManualOverlayStateChanged31710(object sender, EventArgs args)
        {
            if (manualOverlayDisposed31710 || isClosing || IsDisposed) return;
            var session = manualPianoSession31710;
            bool usable = session != null && !session.IsEnded && !manualPianoLocal31710
                && manualPianoTarget31710 != IntPtr.Zero;
            if (!usable)
            {
                manualOverlayGeneration31710++;
                CancelManualOverlayPreparation31710();
                manualOverlaySession31710 = null; manualOverlayScore31710 = null; manualOverlayTarget31710 = null;
                manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null;
                manualOverlayPlayed31710 = new bool[0]; manualOverlayPending31710.Clear(); manualOverlayPreparing31710 = false;
                manualOverlayTimer31710.Stop();
                DisposeManualOverlayWindow31710();
                return;
            }
            if (!ReferenceEquals(manualOverlaySession31710, session))
            {
                manualOverlayGeneration31710++;
                CancelManualOverlayPreparation31710();
                manualOverlaySession31710 = session;
                manualOverlayTarget31710 = new PianoManualOverlayTarget31710(manualPianoTarget31710);
                manualOverlayScore31710 = ReferenceEquals(session.Timeline, manualOverlayPreparedTimeline31710) ? manualOverlayPreparedScore31710 : null;
                manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null;
                manualOverlayPlayed31710 = new bool[manualOverlayScore31710 == null ? 0 : manualOverlayScore31710.Count]; manualOverlayPending31710.Clear();
                manualOverlayFaulted31710 = false; manualOverlayPreparing31710 = false;
                DisposeManualOverlayWindow31710();
            }
            if (!manualOverlaySettings31710.Enabled || manualOverlayFaulted31710)
            { manualOverlayTimer31710.Stop(); if (manualOverlayWindow31710 != null) manualOverlayWindow31710.HideOverlay(); return; }
            if (manualOverlayScore31710 == null && !manualOverlayPreparing31710)
            {
                manualOverlayPreparing31710 = true;
                manualOverlayPreparationCancellation31710 = new CancellationTokenSource();
                // Observe every exception in this method. No renderer or OS
                // operation runs on this background preparation task.
                var preparation = PrepareManualOverlayScore31710Async(session, manualOverlayGeneration31710,
                    manualOverlayPreparationCancellation31710.Token);
            }
            manualOverlayTimer31710.Start();
            ManualOverlayTick31710(this, EventArgs.Empty);
        }

        private async Task PrepareManualOverlayScore31710Async(ManualPianoSession31710 session, int generation, CancellationToken cancellation)
        {
            try
            {
                var timeline = session.Timeline;
                var score = await Task.Run(() => PianoManualOverlayScore31710.FromTimeline(timeline, cancellation), cancellation);
                cancellation.ThrowIfCancellationRequested();
                if (manualOverlayDisposed31710 || IsDisposed || isClosing || generation != manualOverlayGeneration31710
                    || !ReferenceEquals(session, manualPianoSession31710) || session.IsEnded) return;
                manualOverlayScore31710 = score; manualOverlayPlayed31710 = new bool[score.Count];
                manualOverlayPreparing31710 = false;
                foreach (var pending in manualOverlayPending31710)
                    if (ReferenceEquals(pending.Session, session)) score.Match(pending.Key.MidiNote, pending.PositionMs, manualOverlayPlayed31710);
                manualOverlayPending31710.Clear();
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (!manualOverlayDisposed31710 && !IsDisposed && !isClosing && generation == manualOverlayGeneration31710)
                    FailManualOverlay31710(error);
            }
        }

        private void ManualOverlayKeyChanged31710(object sender, ManualPianoKeyEventArgs31710 args)
        {
            if (manualOverlayDisposed31710 || args == null || !args.IsDown || args.Key == null
                || !ReferenceEquals(args.Session, manualOverlaySession31710) || args.Session.IsEnded || args.Session.IsPaused
                || manualPianoLocal31710 || !manualOverlaySettings31710.Enabled) return;
            if (manualOverlayScore31710 != null)
                manualOverlayScore31710.Match(args.Key.MidiNote, args.PositionMs, manualOverlayPlayed31710);
            else if (manualOverlayPreparing31710 && manualOverlayPending31710.Count < 256)
                manualOverlayPending31710.Add(args);
        }

        private void ManualOverlayTick31710(object sender, EventArgs args)
        {
            if (manualOverlayDisposed31710 || IsDisposed || isClosing || manualOverlayFaulted31710) return;
            try
            {
                var session = manualOverlaySession31710;
                var target = PianoManualOverlayNative31710.ReadTarget(manualOverlayTarget31710);
                bool show = PianoManualOverlayVisibility31710.ShouldShow(manualOverlaySettings31710.Enabled,
                    session != null && ReferenceEquals(session, manualPianoSession31710), manualPianoLocal31710,
                    session == null || session.IsEnded, manualPianoTarget31710, target.Foreground,
                    target.Exists, target.Visible, target.Minimized, target.Client);
                if (!show)
                { if (manualOverlayWindow31710 != null) manualOverlayWindow31710.HideOverlay(); return; }
                Rectangle bounds = PianoManualOverlayLayout31710.Place(target.Client, manualOverlaySettings31710);
                var frame = CaptureManualOverlayFrame31710(session);
                if (manualOverlayWindow31710 == null) manualOverlayWindow31710 = new PianoManualOverlayWindow31710();
                manualOverlayWindow31710.Present(frame, bounds, manualOverlaySettings31710.Opacity);
            }
            catch (Exception error) { FailManualOverlay31710(error); }
        }

        private PianoManualOverlayFrame31710 CaptureManualOverlayFrame31710(ManualPianoSession31710 session)
        {
            double position = session.GuidePositionMs;
            bool dense = false;
            var visible = manualOverlayScore31710 == null ? new PianoManualOverlayNote31710[0]
                : manualOverlayScore31710.Visible(position, manualOverlaySettings31710.LookAheadMs, 4096, out dense);
            return new PianoManualOverlayFrame31710 {
                SongName = session.SongName, PositionMs = position, DurationMs = session.DurationMs,
                Paused = session.IsPaused, Loading = manualOverlayPreparing31710, Dense = dense,
                LookAheadMs = manualOverlaySettings31710.LookAheadMs, Notes = visible, Played = manualOverlayPlayed31710,
                Held = new HashSet<int>(session.ActiveKeys().Select(key => key.MidiNote)),
                PauseKey = pauseKey.ToString(), StopKey = stopKey.ToString()
            };
        }

        private void FailManualOverlay31710(Exception error)
        {
            manualOverlayFaulted31710 = true; manualOverlayPreparing31710 = false;
            CancelManualOverlayPreparation31710();
            if (manualOverlayTimer31710 != null) manualOverlayTimer31710.Stop();
            DisposeManualOverlayWindow31710();
            if (!isClosing && !IsDisposed)
                SetPlaylistStatus("Не удалось показать HUD. Ручной режим доступен; откройте «HUD…», чтобы повторить. " + error.Message, true);
        }

        private void DisposeManualOverlayWindow31710()
        {
            var window = manualOverlayWindow31710; manualOverlayWindow31710 = null;
            if (window != null) { window.HideOverlay(); window.Dispose(); }
        }

        private void CancelManualOverlayPreparation31710()
        {
            var cancellation = manualOverlayPreparationCancellation31710; manualOverlayPreparationCancellation31710 = null;
            if (cancellation != null) { cancellation.Cancel(); cancellation.Dispose(); }
        }

        private void DisposeManualOverlay31710()
        {
            if (manualOverlayDisposed31710) return;
            manualOverlayDisposed31710 = true; manualOverlayGeneration31710++;
            CancelManualOverlayPreparation31710();
            ManualPianoStateChanged31710 -= ManualOverlayStateChanged31710;
            ManualPianoKeyChanged31710 -= ManualOverlayKeyChanged31710;
            manualOverlaySettingsButton31710.Click -= ManualOverlaySettingsClick31710;
            if (manualOverlayTimer31710 != null)
            { manualOverlayTimer31710.Stop(); manualOverlayTimer31710.Tick -= ManualOverlayTick31710; manualOverlayTimer31710.Dispose(); manualOverlayTimer31710 = null; }
            DisposeManualOverlayWindow31710();
            manualOverlaySession31710 = null; manualOverlayScore31710 = null; manualOverlayTarget31710 = null;
            manualOverlayPreparedTimeline31710 = null; manualOverlayPreparedScore31710 = null;
            manualOverlayPlayed31710 = new bool[0]; manualOverlayPending31710.Clear();
        }
    }
}
