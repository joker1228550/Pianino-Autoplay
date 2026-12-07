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
        private StudioNavigationActivity3180 neonPlaybackActivity3180;
        private readonly System.Windows.Forms.Timer neonAnimationTimer3180 = new System.Windows.Forms.Timer { Interval = 40 };
        private readonly Stopwatch neonAnimationClock3180 = new Stopwatch();
        private double neonAnimationPhase3180;
        private double neonPreparedDuration3180;
        private long neonPreparedDurationRevision3180 = -1;
        private double PreparedNeonDocumentDuration3180
        { get { return neonPreparedDurationRevision3180 == Autoplayer.CurrentDocumentRevision ? neonPreparedDuration3180 : 0; } }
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
            if (neonDestination3180 != null)
            {
                neonUpdatingSelection3180 = true;
                try { neonDestination3180.SelectItem(local ? 1 : 0, false); neonMode3180.SelectItem(manual ? 1 : 0, false); }
                finally { neonUpdatingSelection3180 = false; }
            }
            if (origin == 8 && songRecognitionVolume3170 != null) songRecognitionVolume3170.Value = previewVolume.Value;
            RefreshNeonPlayback3180(); PublishStudioShortcutSnapshot(); return true;
        }

        internal bool NeonSessionEnded3180(object owner, bool completed, bool failed, string detail)
        {
            if (owner == null || !ReferenceEquals(owner, neonPlaybackOwner3180) || neonPlaybackTerminal3180) return false;
            // End before the controller clears its owner, or after it cleared
            // that exact session. Never clear a newer, already accepted owner.
            object current = CurrentNeonPlaybackOwner3180();
            if (current != null && !ReferenceEquals(owner, current)) return false;
            neonPlaybackTerminal3180 = true;
            neonPlaybackOutcome3180 = failed ? detail ?? "Не удалось исполнить композицию"
                : completed ? "Композиция сыграна" : "Исполнение остановлено";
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
                neonInstruction3180, neonPrevious3180, neonStart3180, neonPause3180, neonStop3180, neonNext3180, neonVolumeLabel3180, neonVolume3180, neonSeek3180, neonTime3180 });
            neonTransport3180.Paint += (s, e) =>
            {
                float scale = StudioDpiScale39;
                using (var pen = new Pen(Color.FromArgb(65, StudioTheme.Border)))
                    e.Graphics.DrawLine(pen, 18 * scale, (neonLowHeight3180 ? 42 : neonShortLayout3180 ? 47 : 53) * scale,
                        neonTransport3180.Width - 18 * scale, (neonLowHeight3180 ? 42 : neonShortLayout3180 ? 47 : 53) * scale);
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
            toolTip1.SetToolTip(neonVolume3180, "Громкость звука приложения: 0–100%. Звук самой игры регулируется в игре.");
            neonSeek3180.SeekPreviewChanged += (s, e) => RefreshNeonPlayback3180();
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
            Disposed += (s, e) => { neonAnimationTimer3180.Stop(); neonAnimationTimer3180.Dispose(); ManualPianoProgressChanged31710 -= RefreshNeonPlayback3180; ManualPianoStateChanged31710 -= RefreshNeonPlayback3180; };
            RefreshNeonVolume3180();
        }

        internal Task StartNeonPlayback3180Async()
        { return StartNeonPlaybackWithOrder3180Async(studioShortcutOrder3123.CaptureStart(), IntPtr.Zero); }

        private async Task StartNeonPlaybackWithOrder3180Async(long acceptedStartEpoch, IntPtr requestedTarget)
        {
            if (neonDestination3180 == null || isClosing || IsDisposed || !Enabled || neonStartPending3180 || IsAnythingPlaying() || IsDocumentBusy()
                || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) return;
            bool local = neonDestination3180.SelectedIndex == 1, manual = neonMode3180.SelectedIndex == 1;
            neonStartPending3180 = true;
            try
            {
                // Starting from another tool deliberately returns to the score.
                // Merely browsing another page never takes this path.
                if (tabControl1.SelectedTab != MainTabPage && tabControl1.SelectedTab != PianoOnlineTabPage) tabControl1.SelectedTab = MainTabPage;
                if (!local && tabControl1.SelectedTab != MainTabPage) tabControl1.SelectedTab = MainTabPage;
                if (!await FlushEditorAsync() || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                    || isClosing || !Autoplayer.HasPlayableSong) return;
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
            finally { neonStartPending3180 = false; if (!IsDisposed) RefreshNeonPlayback3180(); }
        }

        private void RefreshNeonVolume3180()
        {
            if (neonVolume3180 == null || IsDisposed) return;
            if (!neonVolume3180.IsScrubbing) neonVolume3180.Value = previewVolume.Value;
            neonVolumeLabel3180.Text = (neonLowHeight3180 && neonTransport3180.Width < 640 * StudioDpiScale39 ? "Звук " : "Громкость  ") + previewVolume.Value + "%";
            neonVolume3180.AccessibleDescription = previewVolume.Value + "%";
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
            object owner = CurrentNeonPlaybackOwner3180();
            bool active = owner != null;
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
            bool paused = false, waiting = false, preparing = false;
            double position = 0, duration = 0;
            if (active && !neonPlaybackTerminal3180)
            {
                if (ReferenceEquals(owner, ManualPianoSessionIdentity31710))
                {
                    var step = ManualPianoPlaybackSnapshot31710;
                    paused = IsManualPianoPaused31710; waiting = step != null && step.IsWaiting;
                    position = step == null ? 0 : Math.Max(0, step.GuidePositionMs); duration = manualPianoSession31710?.DurationMs ?? 0;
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
                neonPlaybackActivity3180 = paused ? StudioNavigationActivity3180.Paused : waiting ? StudioNavigationActivity3180.Waiting
                    : preparing ? StudioNavigationActivity3180.Analyzing : StudioNavigationActivity3180.Playing;
            }
            else if (!active && !neonPlaybackTerminal3180 && neonPlaybackOwner3180 != null)
            { neonPlaybackTerminal3180 = true; neonPlaybackActivity3180 = StudioNavigationActivity3180.None; }
            if (!active) duration = PreparedNeonDocumentDuration3180;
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
            string sourceTitle = neonPlaybackOrigin3180 == 5 ? "Помощь" : tabControl1.TabPages[neonPlaybackOrigin3180].Text;
            neonNowPlaying3180.SetState(hasBadge ? neonPlaybackTitle3180 : Autoplayer.HasPlayableSong ? lastLoadedSongTitle ?? MainSongMetaLabel.Text : "Композиция не выбрана",
                hasBadge ? "Источник: " + sourceTitle + "  ·  " + status : neonPlaybackOutcome3180.Length > 0 ? neonPlaybackOutcome3180 : "Готово к воспроизведению",
                hasBadge ? neonPlaybackActivity3180 : StudioNavigationActivity3180.None);
            bool manual = active ? neonPlaybackManual3180 : neonMode3180.SelectedIndex == 1;
            neonStart3180.Text = (waiting ? "Ждём ноты" : (manual ? "Начать" : "Играть") + " · " + startKey);
            neonStart3180.Enabled = !active && !neonStartPending3180 && !IsDocumentBusy() && Autoplayer.HasPlayableSong && !editorHasError;
            neonPause3180.Text = (paused ? "Продолжить" : "Пауза") + " · " + pauseKey;
            neonPause3180.Glyph3150 = paused ? StudioIcon3150.Play : StudioIcon3150.Pause;
            neonPause3180.Enabled = active && !neonPlaybackTerminal3180 && CapturePauseOwner31710() != null && !gamePauseResumePending31710
                && !localPreviewTransportBusy && !songRecognitionTransportBusy3170 && !preparing;
            neonStop3180.Text = "Стоп · " + stopKey;
            neonStop3180.Enabled = active || neonStartPending3180 || importBusy || IsAnythingPlaying();
            neonDestination3180.Enabled = neonMode3180.Enabled = !active && !neonStartPending3180;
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
            toolTip1.SetToolTip(neonInstruction3180, neonInstruction3180.Text);
            toolTip1.SetToolTip(neonNowPlaying3180, neonInstruction3180.Text);
            toolTip1.SetToolTip(neonStart3180, neonInstruction3180.Text);
            duration = Math.Max(0, duration); position = Math.Max(0, Math.Min(duration, position));
            neonSeek3180.Enabled = active && !manual && !neonPlaybackTerminal3180 &&
                (ReferenceEquals(owner, localPreviewCancellation) && LocalPreviewTransport != null && !localPreviewTransportBusy
                || ReferenceEquals(owner, songRecognitionPreviewCancellation3170) && SongRecognitionPreviewTransport3172 != null && !songRecognitionTransportBusy3170);
            if (neonSeek3180.IsScrubbing) position = duration * neonSeek3180.Value / neonSeek3180.Maximum;
            else neonSeek3180.Value = duration > 0 ? (int)Math.Round(1000 * position / duration) : 0;
            neonTime3180.Text = FormatPreviewTime(position) + " / " + FormatPreviewTime(duration);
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
            if (neonLowHeight3180 && width >= 560 * scale) return (int)Math.Round(150 * scale);
            if (width < 530 * scale) return (int)Math.Round((shortLayout ? 272 : 320) * scale);
            if (width < 760 * scale) return (int)Math.Round((shortLayout ? 226 : 274) * scale);
            return (int)Math.Round((shortLayout ? 180 : 220) * scale);
        }

        private void ArrangeNeonTransport3180(float scale)
        {
            Func<int, int> px = n => (int)Math.Round(n * scale);
            int width = neonTransport3180.Width, height = neonTransport3180.Height;
            bool narrow = width < px(760), small = width < px(530), shortLayout = neonShortLayout3180;
            bool compact = neonShell3180.Width < px(1500);
            neonNowPlaying3180.Bounds = new Rectangle(px(17), px(8), Math.Max(1, width - px(34)), px(39));
            int destinationWidth = Math.Min(px(compact ? 242 : 274), Math.Max(px(145), (width - px(48)) * 45 / 100));
            int modeWidth = Math.Min(px(compact ? 302 : 316), Math.Max(1, width - destinationWidth - px(48)));
            neonWhere3180.Visible = neonHow3180.Visible = neonInstruction3180.Visible = !shortLayout;
            neonWhere3180.Bounds = new Rectangle(px(18), px(58), destinationWidth, px(18));
            neonHow3180.Bounds = new Rectangle(destinationWidth + px(36), px(58), modeWidth, px(18));
            int segmentY = px(shortLayout ? 52 : 78);
            neonDestination3180.Bounds = new Rectangle(px(16), segmentY, destinationWidth, px(34));
            neonMode3180.Bounds = new Rectangle(destinationWidth + px(32), segmentY, modeWidth, px(34));
            neonDestination3180.SetItemText(1, small ? "На ПК" : "На компьютере");
            neonMode3180.SetItemText(0, small ? "Авто" : "Автоматически");
            neonMode3180.SetItemText(1, small ? "Вручную" : "Самостоятельно");
            neonInstruction3180.Bounds = new Rectangle(px(18), px(118), width - px(36), px(27));
            toolTip1.SetToolTip(neonNowPlaying3180, neonInstruction3180.Text);
            int actionY = px(shortLayout ? 96 : 151);
            int startWidth = px(small ? 126 : 148), pauseWidth = px(small ? 140 : 152), stopWidth = px(small ? 104 : 112);
            neonPrevious3180.Bounds = new Rectangle(px(16), actionY, px(36), px(40));
            neonStart3180.Bounds = new Rectangle(px(60), actionY, startWidth, px(40));
            neonPause3180.Bounds = new Rectangle(neonStart3180.Right + px(8), actionY, pauseWidth, px(40));
            neonStop3180.Bounds = new Rectangle(small ? px(60) : neonPause3180.Right + px(8), small ? actionY + px(48) : actionY, stopWidth, px(40));
            neonNext3180.Bounds = new Rectangle(neonStop3180.Right + px(8), neonStop3180.Top, px(36), px(40));
            int volumeX = narrow ? px(18) : width - px(220);
            int volumeY = px(shortLayout ? small ? 197 : narrow ? 151 : 95 : small ? 250 : narrow ? 204 : 149);
            neonVolumeLabel3180.Bounds = new Rectangle(volumeX + px(7), volumeY, narrow ? width - px(50) : px(204), px(19));
            neonVolume3180.Bounds = new Rectangle(volumeX, volumeY + px(19), narrow ? width - px(36) : px(204), px(24));
            neonSeek3180.Bounds = new Rectangle(px(10), height - px(29), Math.Max(px(40), width - px(145)), px(24));
            neonTime3180.Bounds = new Rectangle(width - px(122), height - px(28), px(112), px(24));
            if (neonLowHeight3180 && width >= px(560))
            {
                neonNowPlaying3180.Bounds = new Rectangle(px(17), px(3), width - px(128), px(36));
                neonPrevious3180.Bounds = new Rectangle(width - px(86), px(6), px(32), px(32));
                neonNext3180.Bounds = new Rectangle(width - px(46), px(6), px(32), px(32));
                neonDestination3180.Top = neonMode3180.Top = px(44);
                neonDestination3180.Height = neonMode3180.Height = px(30);
                neonStart3180.Bounds = new Rectangle(px(16), px(84), px(148), px(36));
                neonPause3180.Bounds = new Rectangle(px(172), px(84), px(152), px(36));
                neonStop3180.Bounds = new Rectangle(px(332), px(84), px(112), px(36));
                neonVolumeLabel3180.Bounds = new Rectangle(px(466), px(82), width - px(482), px(19));
                neonVolume3180.Bounds = new Rectangle(px(460), px(101), width - px(476), px(24));
                neonSeek3180.Bounds = new Rectangle(px(10), px(126), width - px(145), px(24));
                neonTime3180.Bounds = new Rectangle(width - px(122), px(128), px(112), px(22));
            }
            RefreshNeonVolume3180();
        }
    }
}
