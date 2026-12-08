using System;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private object neonPlaybackOwner3180;
        private int neonPlaybackOrigin3180;
        private string neonPlaybackTitle3180 = "", neonPlaybackOutcome3180 = "";
        private bool neonPlaybackLocal3180, neonPlaybackManual3180, neonPlaybackTerminal3180;
        private bool neonPlaybackCompleted3180;
        private double neonPlaybackPosition3180, neonPlaybackDuration3180;
        private long neonPlaybackStartEpoch3180, neonPlaybackDocumentRevision3180 = -1;
        private int neonPlaybackDocumentGeneration3180 = -1;
        private StudioNavigationActivity3180 neonPlaybackActivity3180;
        private readonly System.Windows.Forms.Timer neonAnimationTimer3180 = new System.Windows.Forms.Timer { Interval = 40 };
        private ManualNextKeys3182 neonManualNext3182;
        private readonly Stopwatch neonAnimationClock3180 = new Stopwatch();
        private double neonAnimationPhase3180;
        private double neonPreparedDuration3180;
        private ContextMenuStrip neonVolumeMenu3180;
        private long neonStartEpoch3180 = -1;
        private long neonPreparedDurationRevision3180 = -1;
        private double PreparedNeonDocumentDuration3180
        { get { return neonPreparedDurationRevision3180 == Autoplayer.CurrentDocumentRevision ? neonPreparedDuration3180 : 0; } }
        private bool NeonCompactTransport3180
        { get { return neonLowHeight3180 || tabControl1.SelectedTab != MainTabPage && tabControl1.SelectedTab != MidiFilesTabPage; } }
        internal int NeonPlaybackOrigin3180 { get { return neonPlaybackOrigin3180; } }
        internal string NeonPlaybackTitle3180 { get { return neonPlaybackTitle3180; } }
        internal StudioNavigationActivity3180 NeonPlaybackActivity3180 { get { return neonPlaybackActivity3180; } }
        internal bool NeonNavigationAnimationRunning3180 { get { return neonAnimationTimer3180.Enabled; } }
        internal object NeonActivePlaybackOwner3180 { get { return CurrentNeonPlaybackOwner3180(); } }

        private object CurrentNeonPlaybackOwner3180()
        {
            if (ManualPianoSessionIdentity31710 != null) return ManualPianoSessionIdentity31710;
            if (playbackCancellation != null) return playbackCancellation;
            if (localPreviewCancellation != null && !audioDeviceTest311) return localPreviewCancellation;
            return songRecognitionPreviewCancellation3170;
        }

        // Called only at the existing controller's accepted ownership boundary.
        // Selection changes and delayed work from a retired CTS cannot rename a
        // playing composition or move its badge to the currently open page.
        internal bool NeonSessionStarted3180(object owner, int origin, string title, bool local, bool manual)
        {
            if (owner == null || !ReferenceEquals(owner, CurrentNeonPlaybackOwner3180()) || isClosing || IsDisposed) return false;
            if (ReferenceEquals(neonPlaybackOwner3180, owner) && neonPlaybackTerminal3180) return false;
            neonPlaybackOwner3180 = owner; neonPlaybackOrigin3180 = Math.Max(0, Math.Min(8, origin));
            neonPlaybackTitle3180 = string.IsNullOrWhiteSpace(title) ? "Композиция" : title;
            neonPlaybackLocal3180 = local; neonPlaybackManual3180 = manual;
            neonPlaybackTerminal3180 = false; neonPlaybackOutcome3180 = "";
            neonPlaybackCompleted3180 = false; neonPlaybackPosition3180 = neonPlaybackDuration3180 = 0;
            neonPlaybackStartEpoch3180 = studioShortcutOrder3123.CaptureStart();
            neonPlaybackDocumentRevision3180 = Autoplayer.CurrentDocumentRevision;
            neonPlaybackDocumentGeneration3180 = documentGeneration;
            if (neonDestination3180 != null)
            {
                neonUpdatingSelection3180 = true;
                try { neonDestination3180.SelectItem(local ? 1 : 0, false); neonMode3180.SelectItem(manual ? 1 : 0, false); }
                finally { neonUpdatingSelection3180 = false; }
            }
            if (origin == 8 && songRecognitionVolume3170 != null) songRecognitionVolume3170.Value = previewVolume.Value;
            RefreshNeonPlayback3180(); PublishStudioShortcutSnapshot(); return true;
        }

        // Keep numbers from this exact controller before it disposes its audio
        // session or clears the engine. This is a snapshot, never another clock.
        internal bool NeonCaptureSessionProgress3180(object owner, double position, double duration)
        {
            if (owner == null || !ReferenceEquals(owner, neonPlaybackOwner3180) || neonPlaybackTerminal3180
                || !ReferenceEquals(owner, CurrentNeonPlaybackOwner3180())
                || double.IsNaN(duration) || double.IsInfinity(duration) || duration <= 0) return false;
            neonPlaybackDuration3180 = duration;
            neonPlaybackPosition3180 = double.IsNaN(position) || double.IsInfinity(position) ? 0
                : Math.Max(0, Math.Min(duration, position));
            return true;
        }

        // The keyboard worker retires ActiveTransport before its task returns.
        // Only the new report from the awaited document may supply final time;
        // an earlier run's static diagnostic report is not this owner's result.
        private bool NeonCaptureKeyboardResult3180(object owner, PlaybackRunReport previousReport, long revision)
        {
            var report = Autoplayer.LastPlaybackReport;
            if (report == null || ReferenceEquals(report, previousReport) || report.DocumentRevision != revision) return false;
            return NeonCaptureSessionProgress3180(owner, report.PositionMs, report.DurationMs)
                && string.Equals(report.Status, "completed", StringComparison.Ordinal);
        }

        private void ClearNeonTerminalProgress3180()
        {
            neonPlaybackOwner3180 = null; neonPlaybackTerminal3180 = neonPlaybackCompleted3180 = false;
            neonPlaybackPosition3180 = neonPlaybackDuration3180 = 0;
            neonPlaybackTitle3180 = neonPlaybackOutcome3180 = "";
            neonPlaybackActivity3180 = StudioNavigationActivity3180.None;
            neonPlaybackDocumentRevision3180 = -1; neonPlaybackDocumentGeneration3180 = -1;
        }

        internal bool NeonSessionEnded3180(object owner, bool completed, bool failed, string detail)
        {
            if (owner == null || !ReferenceEquals(owner, neonPlaybackOwner3180) || neonPlaybackTerminal3180) return false;
            // End before the controller clears its owner, or after it cleared
            // that exact session. Never clear a newer, already accepted owner.
            object current = CurrentNeonPlaybackOwner3180();
            if (current != null && !ReferenceEquals(owner, current)) return false;
            neonPlaybackTerminal3180 = true;
            // A native F4 can be accepted before its UI callback runs. It must
            // still win over a completion callback queued in the same interval.
            neonPlaybackCompleted3180 = completed && !failed && studioShortcutOrder3123.IsCurrent(neonPlaybackStartEpoch3180);
            neonPlaybackPosition3180 = neonPlaybackCompleted3180 ? neonPlaybackDuration3180 : 0;
            // Selection playback restores the full document during cleanup.
            // Bind the result to that resulting identity; a later import or
            // edit invalidates it, while navigation leaves it intact.
            neonPlaybackDocumentRevision3180 = Autoplayer.CurrentDocumentRevision;
            neonPlaybackDocumentGeneration3180 = documentGeneration;
            neonPlaybackOutcome3180 = failed ? detail ?? "Не удалось исполнить композицию"
                : neonPlaybackCompleted3180 ? "Композиция сыграна" : "Исполнение остановлено";
            neonPlaybackActivity3180 = failed ? StudioNavigationActivity3180.Error : StudioNavigationActivity3180.None;
            RefreshNeonPlayback3180(); return true;
        }

        private void InitializeNeonTransport3180()
        {
            neonNowPlaying3180 = new StudioNeonNowPlaying3180 { Name = "NeonNowPlaying3180" };
            neonWhere3180 = NeonLabel3180("NeonWhere3180", "ГДЕ ИГРАТЬ", true);
            neonHow3180 = NeonLabel3180("NeonHow3180", "КАК ИГРАТЬ", true);
            neonDestination3180 = new StudioSegment3180("В игре", "На компьютере") { Name = "NeonDestination3180", AccessibleName = "Где играть" };
            neonMode3180 = new StudioSegment3180("Автоматически", "Самостоятельно") { Name = "NeonMode3180", AccessibleName = "Как играть" };
            neonDestination3180.SelectItem(neonPreference3180.Destination, false); neonMode3180.SelectItem(neonPreference3180.Method, false);
            EventHandler selection = (s, e) =>
            {
                if (neonUpdatingSelection3180) return;
                if (CurrentNeonPlaybackOwner3180() != null)
                { neonDestination3180.SelectItem(neonPlaybackLocal3180 ? 1 : 0, false); neonMode3180.SelectItem(neonPlaybackManual3180 ? 1 : 0, false); return; }
                neonPreference3180.Destination = neonDestination3180.SelectedIndex; neonPreference3180.Method = neonMode3180.SelectedIndex;
                SaveNeonPreference3180(); RefreshNeonPlayback3180(); PublishStudioShortcutSnapshot();
            };
            neonDestination3180.SelectionChanged += selection; neonMode3180.SelectionChanged += selection;
            neonInstruction3180 = NeonLabel3180("NeonPlaybackInstruction3180", "Добавьте композицию, чтобы начать", true);
            neonManualNext3182 = new ManualNextKeys3182();
            neonStart3180 = NeonButton3180("NeonStart3180", "Играть · F2", StudioIcon3150.Play); StudioTheme.Primary(neonStart3180);
            neonPause3180 = NeonButton3180("NeonPause3180", "Пауза · F3", StudioIcon3150.Pause);
            neonStop3180 = NeonButton3180("NeonStop3180", "Стоп · F4", StudioIcon3150.Stop); StudioTheme.Stop(neonStop3180);
            neonPrevious3180 = NeonButton3180("NeonPrevious3180", "", StudioIcon3150.Previous); neonPrevious3180.AccessibleName = "Предыдущая композиция";
            neonNext3180 = NeonButton3180("NeonNext3180", "", StudioIcon3150.Next); neonNext3180.AccessibleName = "Следующая композиция";
            toolTip1.SetToolTip(neonPrevious3180, neonPrevious3180.AccessibleName); toolTip1.SetToolTip(neonNext3180, neonNext3180.AccessibleName);
            neonVolumeLabel3180 = NeonLabel3180("NeonVolumeLabel3180", "Громкость", true);
            neonVolume3180 = new StudioSeekBar315 { Name = "NeonVolume3180", Minimum = 0, Maximum = 100, Value = previewVolume.Value, SmallChange = 5, LargeChange = 10,
                AccessibleName = "Громкость звука приложения" };
            neonSeek3180 = new StudioSeekBar315 { Name = "NeonSeek3180", Minimum = 0, Maximum = 1000, AccessibleName = "Позиция текущей композиции" };
            neonTime3180 = NeonLabel3180("NeonPlaybackTime3180", "0:00 / 0:00", true);
            neonTransport3180.Controls.AddRange(new Control[] { neonNowPlaying3180, neonWhere3180, neonHow3180, neonDestination3180, neonMode3180,
                neonInstruction3180, neonPrevious3180, neonStart3180, neonPause3180, neonStop3180, neonNext3180, neonVolumeLabel3180, neonVolume3180, neonSeek3180, neonTime3180, neonManualNext3182 });
            neonTransport3180.Paint += (s, e) =>
            {
                float scale = StudioDpiScale39;
                using (var pen = new Pen(Color.FromArgb(65, StudioTheme.Border)))
                    e.Graphics.DrawLine(pen, 18 * scale, (NeonCompactTransport3180 ? 42 : neonShortLayout3180 ? 47 : 53) * scale,
                        neonTransport3180.Width - 18 * scale, (NeonCompactTransport3180 ? 42 : neonShortLayout3180 ? 47 : 53) * scale);
            };
            neonStart3180.Click += async (s, e) => await StartNeonPlayback3180Async();
            neonPause3180.Click += async (s, e) =>
            { try { await ToggleActivePause31710Async(CapturePauseOwner31710()); } catch (Exception error) { SetPlaylistStatus(error.Message, true); } finally { RefreshNeonPlayback3180(); } };
            neonStop3180.Click += async (s, e) =>
            { try { await StopManagedPlaybackAsync(); } catch (Exception error) { SetPlaylistStatus(error.Message, true); } finally { RefreshNeonPlayback3180(); } };
            neonPrevious3180.Click += async (s, e) => await NavigateNeonPlaylist3180Async(-1);
            neonNext3180.Click += async (s, e) => await NavigateNeonPlaylist3180Async(1);
            EventHandler volume = (s, e) =>
            {
                if (isClosing) return;
                if (previewVolume.Value != neonVolume3180.Value) previewVolume.Value = neonVolume3180.Value;
                if (songRecognitionVolume3170 != null && songRecognitionVolume3170.Value != previewVolume.Value) songRecognitionVolume3170.Value = previewVolume.Value;
                RefreshNeonVolume3180();
            };
            neonVolume3180.SeekPreviewChanged += volume; neonVolume3180.SeekRequested += volume;
            previewVolume.ValueChanged += (s, e) => RefreshNeonVolume3180();
            neonVolumeMenu3180 = new StudioContextMenu3150 { Name = "NeonVolumeMenu3180" };
            var mute = new ToolStripMenuItem("Выключить звук") { Name = "NeonMute3180" };
            mute.Click += (sender, args) => TogglePreviewMute3180();
            neonVolumeMenu3180.Items.Add(mute);
            neonVolumeMenu3180.Items.Add("Настройки звука…", null, (sender, args) => OpenSettingsSection311("preview"));
            neonVolumeMenu3180.Opening += (sender, args) =>
            { mute.Text = previewVolume.Value == 0 ? "Включить звук" : "Выключить звук"; mute.Checked = previewVolume.Value == 0; };
            neonVolume3180.ContextMenuStrip = neonVolumeLabel3180.ContextMenuStrip = neonVolumeMenu3180;
            neonVolumeLabel3180.Cursor = Cursors.Hand;
            neonVolumeLabel3180.Click += (sender, args) => neonVolumeMenu3180.Show(neonVolumeLabel3180, new Point(0, neonVolumeLabel3180.Height));
            toolTip1.SetToolTip(neonVolumeLabel3180, "Выключить звук или открыть настройки: нажмите на громкость.");
            toolTip1.SetToolTip(neonVolume3180, "Громкость звука приложения: 0–100%. Меню звука — правой кнопкой или Shift+F10. Звук самой игры регулируется в игре.");
            EventHandler timeDescription = (sender, args) =>
            {
                neonTime3180.AccessibleName = "Позиция и длительность композиции: " + neonTime3180.Text;
                neonSeek3180.AccessibleDescription = neonTime3180.Text;
                toolTip1.SetToolTip(neonTime3180, neonTime3180.Text);
            };
            neonTime3180.TextChanged += timeDescription; timeDescription(this, EventArgs.Empty);
            foreach (var action in new[] { neonStart3180, neonPause3180, neonStop3180 })
                action.TextChanged += (sender, args) => ((Control)sender).AccessibleName = ((Control)sender).Text;
            Control[] focusOrder = { neonDestination3180, neonMode3180, neonPrevious3180, neonStart3180,
                neonPause3180, neonStop3180, neonNext3180, neonVolume3180, neonSeek3180 };
            for (int i = 0; i < focusOrder.Length; i++) focusOrder[i].TabIndex = i;
            neonSeek3180.SeekPreviewChanged += (s, e) =>
            {
                // A pointer drag previews a position before committing it. A keyboard
                // change commits immediately: refreshing from the session here would
                // overwrite Home/End/arrow's new value before SeekRequested reads it.
                if (neonSeek3180.IsScrubbing) RefreshNeonPlayback3180();
            };
            neonSeek3180.SeekRequested += async (s, e) =>
            {
                object owner = CurrentNeonPlaybackOwner3180();
                if (owner == null || !ReferenceEquals(owner, neonPlaybackOwner3180)) return;
                try
                {
                    if (ReferenceEquals(owner, localPreviewCancellation)) await SeekLocalPreviewAsync(PreviewDuration(localPreviewSession) * neonSeek3180.Value / neonSeek3180.Maximum);
                    else if (ReferenceEquals(owner, songRecognitionPreviewCancellation3170) && SongRecognitionPreviewTransport3172 != null)
                    { songRecognitionSeek3170.Value = neonSeek3180.Value; await SeekSongRecognitionPreview3170Async(); }
                }
                finally { RefreshNeonPlayback3180(); }
            };
            ManualPianoProgressChanged31710 += RefreshNeonPlayback3180;
            ManualPianoStateChanged31710 += RefreshNeonPlayback3180;
            neonAnimationTimer3180.Tick += (s, e) =>
            {
                if (!ShouldAnimateNeon3180()) { neonAnimationTimer3180.Stop(); return; }
                neonAnimationPhase3180 = (neonAnimationClock3180.Elapsed.TotalMilliseconds % 1200) / 1200;
                if (neonPlaybackOrigin3180 >= 0 && neonPlaybackOrigin3180 < studioNavigation.Length)
                    studioNavigation[neonPlaybackOrigin3180].AnimationPhase3180 = neonAnimationPhase3180;
                neonNowPlaying3180.SetAnimationPhase(neonAnimationPhase3180);
                RefreshOnlineCatalogCardsActivity3180(neonAnimationPhase3180);
            };
            Resize += (s, e) => RefreshNeonAnimation3180(); VisibleChanged += (s, e) => RefreshNeonAnimation3180();
            Disposed += (s, e) => { neonAnimationTimer3180.Stop(); neonAnimationTimer3180.Dispose(); neonVolumeMenu3180.Dispose(); ManualPianoProgressChanged31710 -= RefreshNeonPlayback3180; ManualPianoStateChanged31710 -= RefreshNeonPlayback3180; };
            RefreshNeonVolume3180();
        }

        internal Task StartNeonPlayback3180Async()
        { return StartNeonPlaybackWithOrder3180Async(studioShortcutOrder3123.CaptureStart(), IntPtr.Zero); }

        private async Task StartNeonPlaybackWithOrder3180Async(long acceptedStartEpoch, IntPtr requestedTarget)
        {
            if (neonStartPending3180 && !studioShortcutOrder3123.IsCurrent(neonStartEpoch3180)) neonStartPending3180 = false;
            if (neonDestination3180 == null || isClosing || IsDisposed || !Enabled || neonStartPending3180 || IsAnythingPlaying() || IsDocumentBusy()
                || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) return;
            bool local = neonDestination3180.SelectedIndex == 1, manual = neonMode3180.SelectedIndex == 1;
            // Only a newly accepted request retires the previous result. This
            // wrapper may await the whole song, so its pending flag can still
            // be true while that same song publishes its terminal snapshot.
            if (neonPlaybackTerminal3180) ClearNeonTerminalProgress3180();
            neonStartEpoch3180 = acceptedStartEpoch; neonStartPending3180 = true;
            RefreshNeonPlayback3180();
            try
            {
                // Starting from another tool deliberately returns to the score.
                // Merely browsing another page never takes this path.
                if (tabControl1.SelectedTab != MainTabPage && tabControl1.SelectedTab != PianoOnlineTabPage) tabControl1.SelectedTab = MainTabPage;
                if (!local && tabControl1.SelectedTab != MainTabPage) tabControl1.SelectedTab = MainTabPage;
                if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch) || isClosing) return;
                // Each existing controller owns its editor preparation. In
                // particular Preview must publish its cancellable start intent
                // before awaiting the parser; an outer flush would hide it.
                RefreshNeonPlayback3180();
                if (manual) await StartManualPianoWithOrder3180Async(local, acceptedStartEpoch);
                else if (local)
                {
                    if (tabControl1.SelectedTab == MainTabPage) await StartStudioPreviewWithOrder3180Async(acceptedStartEpoch);
                    else await StartLocalPreviewWithOrder3180Async(acceptedStartEpoch);
                }
                else await HandlePlayCommandWithOrder3123Async(requestedTarget, acceptedStartEpoch);
            }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось начать: " + error.Message, true); }
            finally
            {
                if (neonStartEpoch3180 == acceptedStartEpoch) neonStartPending3180 = false;
                if (!IsDisposed) RefreshNeonPlayback3180();
            }
        }

        private void RefreshNeonVolume3180()
        {
            if (neonVolume3180 == null || IsDisposed) return;
            if (!neonVolume3180.IsScrubbing) neonVolume3180.Value = previewVolume.Value;
            neonVolumeLabel3180.Text = (NeonCompactTransport3180 && neonTransport3180.Width < 640 * StudioDpiScale39 ? "Звук " : "Громкость  ") + previewVolume.Value + "%";
            neonVolume3180.AccessibleDescription = previewVolume.Value + "%";
        }

        private void TogglePreviewMute3180()
        {
            if (isClosing || previewVolume == null || previewVolume.IsDisposed) return;
            if (previewVolume.Value > 0) { onlinePreviewUnmutedVolume = previewVolume.Value; previewVolume.Value = 0; }
            else previewVolume.Value = Math.Max(1, Math.Min(100, onlinePreviewUnmutedVolume));
        }

        private async Task NavigateNeonPlaylist3180Async(int direction)
        {
            object owner = CurrentNeonPlaybackOwner3180();
            if (isClosing || IsDisposed) return;
            if (tabControl1.SelectedTab != MainTabPage)
            {
                tabControl1.SelectedTab = MainTabPage;
                await studioTabTransitionTask;
            }
            if (isClosing || IsDisposed || !ReferenceEquals(owner, CurrentNeonPlaybackOwner3180())) return;
            await NavigatePlaylistAsync(direction);
        }

        private void RefreshNeonPlayback3180(object sender, EventArgs args) { RefreshNeonPlayback3180(); }

        private void RefreshNeonPlayback3180()
        {
            if (neonNowPlaying3180 == null || IsDisposed || isClosing) return;
            if (neonStartPending3180 && !studioShortcutOrder3123.IsCurrent(neonStartEpoch3180)) neonStartPending3180 = false;
            object owner = CurrentNeonPlaybackOwner3180();
            bool active = owner != null;
            if (!active && neonPlaybackTerminal3180 && (neonPlaybackDocumentRevision3180 != Autoplayer.CurrentDocumentRevision
                || neonPlaybackDocumentGeneration3180 != documentGeneration))
                ClearNeonTerminalProgress3180();
            bool manualVisible = ManualPianoSessionIdentity31710 != null;
            if (neonManualVisible3180 != manualVisible)
            { neonManualVisible3180 = manualVisible; ArrangeNeonStudio3180(); }
            if (active && !ReferenceEquals(owner, neonPlaybackOwner3180))
            {
                int source = ReferenceEquals(owner, songRecognitionPreviewCancellation3170) ? 8 : localPreviewFromCatalog ? 6
                    : localPreviewStartedInStudio3130 ? 0 : ReferenceEquals(owner, localPreviewCancellation) ? 7 : 0;
                string title = source == 6 ? onlinePreviewTitle.Text : manualPianoSession31710?.SongName ?? lastLoadedSongTitle ?? MainSongMetaLabel.Text;
                NeonSessionStarted3180(owner, source, title, source == 6 || source == 7 || source == 8 || ReferenceEquals(owner, ManualPianoSessionIdentity31710) && manualPianoLocal31710,
                    ReferenceEquals(owner, ManualPianoSessionIdentity31710)); return;
            }
            bool paused = false, waiting = false, preparing = !active && !neonPlaybackTerminal3180
                && (neonStartPending3180 || localPreviewEditorRequest3163 != null);
            double position = 0, duration = 0;
            if (active && !neonPlaybackTerminal3180)
            {
                if (ReferenceEquals(owner, ManualPianoSessionIdentity31710))
                {
                    var step = ManualPianoPlaybackSnapshot31710;
                    paused = IsManualPianoPaused31710; waiting = step != null && step.IsWaiting;
                    position = step == null ? 0 : Math.Max(0, step.GuidePositionMs); duration = manualPianoSession31710?.DurationMs ?? 0;
                    if (studioMusicRoll != null && studioOverviewRevision == Autoplayer.CurrentDocumentRevision) studioMusicRoll.PositionMs = position;
                    preparing = manualPianoSession31710 == null;
                }
                else if (ReferenceEquals(owner, playbackCancellation))
                { paused = Autoplayer.IsPaused31710; position = Autoplayer.CurrentPlaybackPositionMs; duration = Autoplayer.CurrentPlaybackDurationMs; preparing = Autoplayer.ActiveTransport31710 == null; }
                else
                {
                    ILocalPreviewSession session = ReferenceEquals(owner, localPreviewCancellation) ? localPreviewSession : songRecognitionPreviewSession3170;
                    paused = (session as ILocalPreviewTransport)?.IsPaused == true;
                    position = session?.PositionMs ?? 0; duration = PreviewDuration(session); preparing = session == null || duration <= 0;
                }
                NeonCaptureSessionProgress3180(owner, position, duration);
                neonPlaybackActivity3180 = paused ? StudioNavigationActivity3180.Paused : waiting ? StudioNavigationActivity3180.Waiting
                    : preparing ? StudioNavigationActivity3180.Analyzing : StudioNavigationActivity3180.Playing;
            }
            else if (!active && !neonPlaybackTerminal3180 && neonPlaybackOwner3180 != null)
            { neonPlaybackTerminal3180 = true; neonPlaybackActivity3180 = StudioNavigationActivity3180.None; }
            if (neonPlaybackTerminal3180)
            { duration = neonPlaybackDuration3180; position = neonPlaybackPosition3180; }
            else if (!active) duration = PreparedNeonDocumentDuration3180;
            string status = paused ? "Пауза" : waiting ? "Ждём ноты" : preparing ? "Подготовка…"
                : neonPlaybackActivity3180 == StudioNavigationActivity3180.Error ? "Ошибка" : active && !neonPlaybackTerminal3180 ? "Играет" : "Готово к воспроизведению";
            bool hasBadge = active && !neonPlaybackTerminal3180 || neonPlaybackActivity3180 == StudioNavigationActivity3180.Error;
            if (hasBadge)
            {
                studioStateLabel.Text = "●  " + status;
                studioStateLabel.ForeColor = neonPlaybackActivity3180 == StudioNavigationActivity3180.Error ? StudioTheme.Error
                    : paused ? StudioTheme.Warning : waiting ? StudioTheme.AccentSecondary : StudioTheme.Accent;
            }
            string[] hints = { "Ваша композиция", "Звук и управление", "Клавиши и ритм", "Файлы и записи", "Нотные записи", "Источники и помощь", "Найдите композицию", "Звук и клавиши", "Распознавание музыки" };
            for (int i = 0; i < studioNavigation.Length; i++)
            {
                var button = studioNavigation[i]; bool source = hasBadge && i == neonPlaybackOrigin3180;
                button.Selected = i == tabControl1.SelectedIndex;
                button.Activity3180 = source ? neonPlaybackActivity3180 : StudioNavigationActivity3180.None;
                button.SecondaryText3180 = source ? status + " · " + neonPlaybackTitle3180 : hints[i];
                button.AccessibleName = button.Text + (source ? ". Источник: " + neonPlaybackTitle3180 + ". " + status : ". " + hints[i]);
                string tip = source ? "Источник: " + neonPlaybackTitle3180 + " — " + status : button.Text;
                if (toolTip1.GetToolTip(button) != tip) toolTip1.SetToolTip(button, tip);
            }
            var job = songRecognitionSnapshot3170.FirstOrDefault(value => SongRecognitionCanCancel3170(value.State));
            studioNavigation[8].BackgroundProgress3180 = job?.StageProgressPercent;
            studioNavigation[8].BackgroundStatus3180 = job == null ? "" : SongRecognitionStateText3170(job.State);
            studioNavigation[6].BackgroundStatus3180 = onlineCatalogReadCancellation != null || onlineAutomaticPending ? "Загрузка каталога" : "";
            string sourceTitle = studioNavigation[neonPlaybackOrigin3180].Text;
            string idleDetail = neonPlaybackOutcome3180.Length > 0 ? neonPlaybackOutcome3180
                : Autoplayer.HasPlayableSong ? (OutputStatusLabel.Text ?? "").Replace("\r", "").Replace("\n", " · ") : "Готово к воспроизведению";
            neonNowPlaying3180.SetState(hasBadge || neonPlaybackTerminal3180 ? neonPlaybackTitle3180 : Autoplayer.HasPlayableSong ? lastLoadedSongTitle ?? MainSongMetaLabel.Text : "Композиция не выбрана",
                hasBadge ? "Источник: " + sourceTitle + "  ·  " + status : preparing ? "Подготовка…" : idleDetail,
                hasBadge ? neonPlaybackActivity3180 : preparing ? StudioNavigationActivity3180.Analyzing : StudioNavigationActivity3180.None);
            bool manual = active ? neonPlaybackManual3180 : neonMode3180.SelectedIndex == 1;
            neonStart3180.Text = (waiting ? "Ждём ноты" : (manual ? "Начать" : "Играть") + " · " + startKey);
            neonStart3180.Enabled = !active && !neonStartPending3180 && localPreviewEditorRequest3163 == null
                && !IsDocumentBusy() && Autoplayer.HasPlayableSong && !editorHasError;
            neonPause3180.Text = (paused ? "Продолжить" : "Пауза") + " · " + pauseKey;
            neonPause3180.Glyph3150 = paused ? StudioIcon3150.Play : StudioIcon3150.Pause;
            neonPause3180.Enabled = active && !neonPlaybackTerminal3180 && CapturePauseOwner31710() != null && !gamePauseResumePending31710
                && !localPreviewTransportBusy && !songRecognitionTransportBusy3170 && !preparing;
            neonStop3180.Text = "Стоп · " + stopKey;
            neonStart3180.AccessibleName = neonStart3180.Text;
            neonPause3180.AccessibleName = neonPause3180.Text;
            neonStop3180.AccessibleName = neonStop3180.Text;
            neonStop3180.Enabled = active || neonStartPending3180 || localPreviewEditorRequest3163 != null || importBusy || IsAnythingPlaying();
            neonDestination3180.Enabled = neonMode3180.Enabled = !active && !neonStartPending3180 && localPreviewEditorRequest3163 == null;
            toolTip1.SetToolTip(neonDestination3180, active ? "Сначала остановите исполнение" : "Выберите, где будут звучать ноты");
            toolTip1.SetToolTip(neonMode3180, active ? "Сначала остановите исполнение" : "Автоматическое или самостоятельное исполнение");
            neonPrevious3180.Enabled = !isClosing && playlistPreviousButton.Enabled && (isPlaylistPlaying || !active);
            neonNext3180.Enabled = !isClosing && playlistNextButton.Enabled && (isPlaylistPlaying || !active);
            bool local = active ? neonPlaybackLocal3180 : neonDestination3180.SelectedIndex == 1;
            neonTargetCaption3180.Visible = neonGame3180.Visible = !local && !neonLowHeight3180;
            selectGameWindowButton.Visible = !local;
            if (paused) neonInstruction3180.Text = !string.IsNullOrWhiteSpace(ManualOverlayReadabilityHint31710)
                ? ManualOverlayReadabilityHint31710 : "Пауза. Продолжить с этой позиции — " + pauseKey + ".";
            else if (waiting && ManualPianoPlaybackSnapshot31710 != null)
                neonInstruction3180.Text = "Осталось нажать: " + string.Join(", ", ManualPianoPlaybackSnapshot31710.RemainingPitches.Select(ManualPianoPitchLabel31710));
            else if (preparing) neonInstruction3180.Text = "Готовим композицию. Остановить — " + stopKey + ".";
            else if (!Autoplayer.HasPlayableSong && !active) neonInstruction3180.Text = "Добавьте композицию, чтобы начать";
            else neonInstruction3180.Text = manual ? "Играйте подсвеченные ноты. Композиция подождёт вас."
                : local ? "Прослушивание на компьютере. Громкость регулируется справа." : "Выберите окно игры и начните исполнение.";
            var manualStep3182 = active && !neonPlaybackTerminal3180 && ReferenceEquals(owner, ManualPianoSessionIdentity31710)
                ? ManualPianoPlaybackSnapshot31710 : null;
            string[] nextKeys3182 = manualStep3182 == null || manualStep3182.AllCompleted ? null
                : manualStep3182.RemainingPitches.Select(ManualPianoPitchLabel31710).ToArray();
            if (neonManualNext3182.SetState(nextKeys3182, paused)) ArrangeNeonStudio3180();
            string cueTip3182 = neonManualNext3182.AccessibleName ?? "";
            if (toolTip1.GetToolTip(neonManualNext3182) != cueTip3182) toolTip1.SetToolTip(neonManualNext3182, cueTip3182);
            toolTip1.SetToolTip(neonInstruction3180, neonInstruction3180.Text);
            toolTip1.SetToolTip(neonNowPlaying3180, neonNowPlaying3180.AccessibleName + Environment.NewLine + neonInstruction3180.Text);
            toolTip1.SetToolTip(neonStart3180, neonInstruction3180.Text);
            if (double.IsNaN(duration) || double.IsInfinity(duration)) duration = 0;
            if (double.IsNaN(position) || double.IsInfinity(position)) position = 0;
            if (active && !neonPlaybackTerminal3180 && ReferenceEquals(owner, localPreviewCancellation) && localPreviewSeekTargetMs.HasValue)
                position = localPreviewSeekTargetMs.Value;
            duration = Math.Max(0, duration); position = Math.Max(0, Math.Min(duration, position));
            neonSeek3180.Enabled = active && !manual && !preparing && !neonPlaybackTerminal3180 &&
                (ReferenceEquals(owner, localPreviewCancellation) && LocalPreviewTransport != null && !localPreviewTransportBusy
                || ReferenceEquals(owner, songRecognitionPreviewCancellation3170) && SongRecognitionPreviewTransport3172 != null && !songRecognitionTransportBusy3170);
            if (active && !neonPlaybackTerminal3180 && neonSeek3180.IsScrubbing) position = duration * neonSeek3180.Value / neonSeek3180.Maximum;
            else neonSeek3180.Value = duration > 0 ? (int)Math.Round(1000 * position / duration) : 0;
            neonSeek3180.SmallChange = duration > 0 ? Math.Max(1, (int)Math.Round(neonSeek3180.Maximum * Math.Min(5000, duration) / duration)) : 10;
            neonSeek3180.LargeChange = duration > 0 ? Math.Max(1, (int)Math.Round(neonSeek3180.Maximum * Math.Min(30000, duration) / duration)) : 100;
            neonTime3180.Text = FormatPreviewTime(position) + " / " + FormatPreviewTime(duration);
            neonTime3180.AccessibleName = "Позиция и длительность композиции: " + neonTime3180.Text;
            toolTip1.SetToolTip(neonTime3180, neonTime3180.Text);
            RefreshOnlineCatalogCardsActivity3180(neonPreference3180.ReducedMotion ? .15 : neonAnimationPhase3180);
            RefreshNeonAnimation3180();
        }

        private bool ShouldAnimateNeon3180()
        { return neonNowPlaying3180 != null && Visible && WindowState != FormWindowState.Minimized && !isClosing && !IsDisposed
            && !neonPreference3180.ReducedMotion && neonPlaybackActivity3180 == StudioNavigationActivity3180.Playing && CurrentNeonPlaybackOwner3180() != null; }
        private void RefreshNeonAnimation3180()
        {
            if (neonNowPlaying3180 == null || IsDisposed) return;
            if (ShouldAnimateNeon3180())
            { if (!neonAnimationClock3180.IsRunning) neonAnimationClock3180.Start(); if (!neonAnimationTimer3180.Enabled) neonAnimationTimer3180.Start(); }
            else
            { neonAnimationTimer3180.Stop(); neonAnimationClock3180.Stop(); neonAnimationPhase3180 = .15; neonNowPlaying3180.SetAnimationPhase(.15);
                if (studioNavigation != null) foreach (var button in studioNavigation) button.AnimationPhase3180 = .15; }
        }

        private int NeonTransportHeight3180(int width, float scale, bool shortLayout)
        {
            if (NeonCompactTransport3180 && width >= 560 * scale) return (int)Math.Round(150 * scale);
            if (width < 530 * scale) return (int)Math.Round((shortLayout ? 272 : 320) * scale);
            if (width < 760 * scale) return (int)Math.Round((shortLayout ? 226 : 274) * scale);
            return (int)Math.Round((shortLayout ? 180 : 220) * scale);
        }

        private void ArrangeNeonTransport3180(float scale)
        {
            Func<int, int> px = n => (int)Math.Round(n * scale);
            int width = neonTransport3180.Width, height = neonTransport3180.Height;
            int timeWidth = Math.Min(Math.Max(px(112), width - px(80)), Math.Max(px(112),
                TextRenderer.MeasureText("888:88:88 / 888:88:88", neonTime3180.Font, Size.Empty,
                    TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width + px(8)));
            bool narrow = width < px(760), small = width < px(530), shortLayout = neonShortLayout3180;
            bool compact = neonShell3180.Width < px(1500);
            bool compactTransport = NeonCompactTransport3180 && width >= px(560);
            int destinationWidth = Math.Min(px(compact ? 242 : 274), Math.Max(px(145), (width - px(48)) * 45 / 100));
            int modeWidth = Math.Min(px(compact ? 302 : 316), Math.Max(1, width - destinationWidth - px(48)));
            neonWhere3180.Visible = neonHow3180.Visible = neonInstruction3180.Visible = !shortLayout && !compactTransport;
            neonWhere3180.Bounds = new Rectangle(px(18), px(58), destinationWidth, px(18));
            neonHow3180.Bounds = new Rectangle(destinationWidth + px(36), px(58), modeWidth, px(18));
            int segmentY = px(compactTransport ? 44 : shortLayout ? 52 : 78);
            int segmentHeight = px(compactTransport ? 30 : 34);
            neonDestination3180.Bounds = new Rectangle(px(16), segmentY, destinationWidth, segmentHeight);
            neonMode3180.Bounds = new Rectangle(destinationWidth + px(32), segmentY, modeWidth, segmentHeight);
            neonDestination3180.SetItemText(1, small ? "На ПК" : "На компьютере");
            neonMode3180.SetItemText(0, small ? "Авто" : "Автоматически");
            neonMode3180.SetItemText(1, small ? "Вручную" : "Самостоятельно");
            neonInstruction3180.Bounds = new Rectangle(px(18), px(118), width - px(36), px(27));
            toolTip1.SetToolTip(neonNowPlaying3180, neonNowPlaying3180.AccessibleName + Environment.NewLine + neonInstruction3180.Text);
            // Choose the final layout before assigning control bounds. Writing a
            // normal layout and overriding it below creates thousands of native
            // Size/LocationChanged events during otherwise unchanged UI refreshes.
            Rectangle nowPlaying, previous, start, pause, stop, next, volumeLabel, volume, seek, time;
            if (compactTransport)
            {
                nowPlaying = new Rectangle(px(17), px(1), width - px(128), px(40));
                previous = new Rectangle(width - px(86), px(6), px(32), px(32));
                next = new Rectangle(width - px(46), px(6), px(32), px(32));
                start = new Rectangle(px(16), px(84), px(148), px(36));
                pause = new Rectangle(px(172), px(84), px(152), px(36));
                stop = new Rectangle(px(332), px(84), px(112), px(36));
                volumeLabel = new Rectangle(px(466), px(82), width - px(482), px(19));
                volume = new Rectangle(px(460), px(101), width - px(476), px(24));
                seek = new Rectangle(px(10), px(126), Math.Max(px(40), width - timeWidth - px(33)), px(24));
                time = new Rectangle(width - timeWidth - px(10), px(128), timeWidth, px(22));
            }
            else
            {
                nowPlaying = new Rectangle(px(17), px(8), Math.Max(1, width - px(34)), px(40));
                int actionY = px(shortLayout ? 96 : 151);
                int startWidth = px(small ? 126 : 148), pauseWidth = px(small ? 140 : 152), stopWidth = px(small ? 104 : 112);
                previous = new Rectangle(px(16), actionY, px(36), px(40));
                start = new Rectangle(px(60), actionY, startWidth, px(40));
                pause = new Rectangle(start.Right + px(8), actionY, pauseWidth, px(40));
                stop = new Rectangle(small ? px(60) : pause.Right + px(8), small ? actionY + px(48) : actionY, stopWidth, px(40));
                next = new Rectangle(stop.Right + px(8), stop.Top, px(36), px(40));
                int volumeX = narrow ? px(18) : width - px(220);
                int volumeY = px(shortLayout ? small ? 197 : narrow ? 151 : 95 : small ? 250 : narrow ? 204 : 149);
                volumeLabel = new Rectangle(volumeX + px(7), volumeY, narrow ? width - px(50) : px(204), px(19));
                volume = new Rectangle(volumeX, volumeY + px(19), narrow ? width - px(36) : px(204), px(24));
                seek = new Rectangle(px(10), height - px(27), Math.Max(px(40), width - timeWidth - px(33)), px(24));
                time = new Rectangle(width - timeWidth - px(10), height - px(26), timeWidth, px(24));
            }
            if (neonManualNext3182 != null)
            {
                bool cueActive = neonManualNext3182.Active3182;
                if (cueActive)
                {
                    int cueWidth = Math.Min(Math.Max(px(115), nowPlaying.Width / 2), Math.Max(1, nowPlaying.Width - px(100)));
                    int gap3182 = px(8);
                    neonManualNext3182.Bounds = new Rectangle(nowPlaying.Right - cueWidth, nowPlaying.Top, cueWidth, nowPlaying.Height);
                    nowPlaying.Width = Math.Max(1, nowPlaying.Width - cueWidth - gap3182);
                }
                neonManualNext3182.Visible = cueActive;
            }
            neonNowPlaying3180.Bounds = nowPlaying; neonPrevious3180.Bounds = previous;
            neonStart3180.Bounds = start; neonPause3180.Bounds = pause; neonStop3180.Bounds = stop;
            neonNext3180.Bounds = next; neonVolumeLabel3180.Bounds = volumeLabel; neonVolume3180.Bounds = volume;
            neonSeek3180.Bounds = seek; neonTime3180.Bounds = time;
            RefreshNeonVolume3180();
        }
    }
}
