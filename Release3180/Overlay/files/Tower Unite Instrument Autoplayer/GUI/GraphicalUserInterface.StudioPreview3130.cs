using System;
using System.Drawing;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly Button studioListenButton3130 = new StudioButton { Name = "StudioListen3130", Text = "Прослушать",
            AccessibleName = "Прослушать текущую композицию на компьютере",
            ReservedCaptions = new[] { "Прослушать", "Пауза", "Продолжить", "Подготовка…", "Пауза…",
                "Продолжаю…", "Перемотка…", "Остановка…", "Подождите…" } };
        private readonly StudioSeekBar315 studioPreviewSeek3130 = new StudioSeekBar315 { Name = "StudioPreviewSeek3130",
            Minimum = 0, Maximum = 1000, Enabled = false, AccessibleName = "Позиция прослушивания на компьютере" };
        private readonly Label studioPreviewTime3130 = new Label { Name = "StudioPreviewTime3130", Text = "0:00 / —" };
        private readonly Label studioPreviewCaption3130 = new Label { Name = "StudioPreviewCaption3130", Text = "Звук на компьютере" };
        private readonly Button studioPreviewAudio3130 = new StudioButton { Name = "StudioPreviewAudio3130", Text = "Звук…" };
        private readonly Button studioPreviewDetails3130 = new StudioButton { Name = "StudioPreviewDetails3130", Text = "Подробнее", Enabled = false };
        private readonly Label studioPreviewVolumeLabel3179 = new Label { Name = "StudioPreviewVolumeLabel3179", Text = "Громкость 65%" };
        private readonly StudioSeekBar315 studioPreviewVolume3179 = new StudioSeekBar315 { Name = "StudioPreviewVolume3179",
            Minimum = 0, Maximum = 100, Value = 65, SmallChange = 5, LargeChange = 10,
            AccessibleName = "Громкость прослушивания на компьютере" };
        private StudioPreviewStrip3130 studioPreviewStrip3130;
        private bool studioPreviewRequest3130, localPreviewStartedInStudio3130, studioPreviewControlsReady3130;
        private int studioPreviewDocumentGeneration3130 = -1;
        private UserFacingIssue3130 previewIssue3130;

        private Control CreateStudioPreview3130()
        {
            studioPreviewStrip3130 = new StudioPreviewStrip3130(studioPreviewCaption3130, studioPreviewTime3130,
                studioPreviewSeek3130, studioPreviewAudio3130, studioPreviewDetails3130,
                studioPreviewVolumeLabel3179, studioPreviewVolume3179);
            studioPreviewStrip3130.MeasuredHeightChanged += (s, e) => RefreshBoundedPages3122();
            return studioPreviewStrip3130;
        }

        private void InitializeStudioPreview3130()
        {
            if (studioPreviewControlsReady3130) return;
            studioPreviewControlsReady3130 = true;
            PreviewClockMetrics3140.BindPlaybackAction(studioListenButton3130);
            studioListenButton3130.Click += async (s, e) => await StartStudioPreview3130Async();
            studioPreviewAudio3130.Click += (s, e) => OpenSettingsSection311("preview");
            studioPreviewDetails3130.Click += (s, e) => { if (previewIssue3130 != null) ShowConvenienceIssue3130("Прослушивание", previewIssue3130); };
            EventHandler changeVolume = (s, e) =>
            { if (!isClosing && previewVolume.Value != studioPreviewVolume3179.Value) previewVolume.Value = studioPreviewVolume3179.Value; };
            studioPreviewVolume3179.SeekPreviewChanged += changeVolume;
            studioPreviewVolume3179.SeekRequested += changeVolume;
            previewVolume.ValueChanged += (s, e) => RefreshStudioVolume3179();
            RefreshStudioVolume3179();
            studioPreviewSeek3130.SeekPreviewChanged += (s, e) => PreviewSeekTarget(studioPreviewSeek3130, studioPreviewTime3130);
            studioPreviewSeek3130.SeekRequested += async (s, e) =>
            {
                if (IsLocalPreviewActive && !localPreviewFromCatalog && !audioDeviceTest311)
                    await SeekLocalPreviewAsync(PreviewDuration(localPreviewSession) * studioPreviewSeek3130.Value / studioPreviewSeek3130.Maximum);
            };
            toolTip1.SetToolTip(studioListenButton3130, "Прослушать подготовленную версию партии на этом компьютере. Повторное нажатие — пауза или продолжение. Клавиши в игру не отправляются.");
            toolTip1.SetToolTip(studioPreviewAudio3130, "Громкость, звуковой выход и проверка устройства.");
            toolTip1.SetToolTip(studioPreviewVolume3179, "Громкость прослушивания: 0–100%. Меняется сразу, без перезапуска композиции. Звук игры не меняется.");
            RefreshStudioPreview3130();
        }

        private Task StartStudioPreview3130Async()
        { return StartStudioPreviewWithOrder3180Async(studioShortcutOrder3123.CaptureStart()); }

        private async Task StartStudioPreviewWithOrder3180Async(long acceptedStartEpoch)
        {
            if (isClosing || IsDisposed || !Enabled || tabControl1.SelectedTab != MainTabPage
                || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) return;
            try
            {
                if (IsLocalPreviewActive)
                {
                    if (!localPreviewFromCatalog && !audioDeviceTest311) await ToggleLocalPreviewPauseAsync();
                    return;
                }
                if (IsDocumentBusy() || localPreviewEditorRequest3163 != null
                    || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) return;
                // StartLocalPreview publishes the intent before parsing and
                // captures this origin synchronously. Stop can retire it while
                // independent editor validation continues on its own token.
                studioPreviewRequest3130 = true;
                await StartLocalPreviewWithOrder3180Async(acceptedStartEpoch);
            }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPreviewStatus("Не удалось прослушать: " + error.Message, true); }
            finally { studioPreviewRequest3130 = false; if (!isClosing && !IsDisposed) RefreshStudioPreview3130(); }
        }

        private void RefreshStudioPreview3130()
        {
            if (!studioPreviewControlsReady3130 || IsDisposed) return;
            bool active = IsLocalPreviewActive && !localPreviewFromCatalog && !audioDeviceTest311;
            bool transport = active && LocalPreviewTransport != null;
            string action = active ? LocalPreviewActionText(false) : "Прослушать";
            if (studioListenButton3130.Text != action) studioListenButton3130.Text = action;
            studioListenButton3130.Enabled = !isClosing && (active ? transport && !localPreviewTransportBusy
                : !IsDocumentBusy() && !editorHasError && !editorPreparationPending && Autoplayer.HasPlayableSong);
            studioPreviewSeek3130.Enabled = !isClosing && transport && !localPreviewTransportBusy;
            studioPreviewAudio3130.Enabled = !isClosing;
            studioPreviewVolume3179.Enabled = !isClosing;
            studioPreviewDetails3130.Enabled = previewIssue3130 != null && !isClosing;
            monitorIssueDetails3130.Enabled = previewIssue3130 != null && !isClosing;
            if (active && localPreviewSession != null && tabControl1.SelectedTab == MainTabPage)
                UpdatePreviewSeek(studioPreviewSeek3130, studioPreviewTime3130, localPreviewSession, false);
            else if (studioPreviewDocumentGeneration3130 != documentGeneration)
            {
                studioPreviewDocumentGeneration3130 = documentGeneration;
                studioPreviewSeek3130.Value = 0; studioPreviewTime3130.Text = "0:00 / —";
                previewIssue3130 = null; studioPreviewDetails3130.Enabled = false;
                monitorIssueDetails3130.Enabled = false;
            }
            string caption = previewIssue3130 != null ? previewIssue3130.DisplayText
                : active ? (LocalPreviewTransport != null && LocalPreviewTransport.IsPaused ? "Звук · пауза" : "Звук на компьютере")
                : IsOnlinePreviewActive ? "Звук из каталога MIDI" : IsSongRecognitionPreviewActive3170 ? "Распознанный MIDI" : "Звук на компьютере";
            if (studioPreviewCaption3130.Text != caption) studioPreviewCaption3130.Text = caption;
            studioPreviewCaption3130.ForeColor = previewIssue3130 != null ? StudioTheme.Error : StudioTheme.Muted;
            string hint = previewIssue3130 == null
                ? "Прослушивание на компьютере. " + pauseKey + " — пауза / продолжение, " + stopKey
                    + " — стоп. «Играть в игре» и " + startKey + " запускают клавиатурное исполнение."
                : previewIssue3130.Details;
            if (toolTip1.GetToolTip(studioPreviewCaption3130) != hint) toolTip1.SetToolTip(studioPreviewCaption3130, hint);
        }

        private void RefreshStudioVolume3179()
        {
            if (IsDisposed || studioPreviewVolume3179.IsDisposed) return;
            studioPreviewVolume3179.Value = previewVolume.Value;
            studioPreviewVolumeLabel3179.Text = "Громкость " + previewVolume.Value + "%";
            studioPreviewVolume3179.AccessibleDescription = previewVolume.Value + "%";
        }

        private void CompleteStudioPreviewPosition3130(ILocalPreviewSession session, bool completed, bool stopped)
        {
            if (isClosing || IsDisposed || localPreviewFromCatalog || audioDeviceTest311) return;
            double duration = PreviewDuration(session);
            if (stopped || session == null)
            { studioPreviewSeek3130.Value = 0; studioPreviewTime3130.Text = "0:00 / " + (duration > 0 ? FormatPreviewTime(duration) : "—"); }
            else if (session != null) UpdatePreviewSeek(studioPreviewSeek3130, studioPreviewTime3130, session, completed);
        }

        private void ShowConvenienceIssue3130(string title, UserFacingIssue3130 issue)
        {
            if (issue == null || isClosing || IsDisposed) return;
            bool openReport = false;
            using (var form = new DarkUI.Forms.DarkForm { Text = title + " — подробности", StartPosition = FormStartPosition.CenterParent,
                ClientSize = new Size(720, 420), MinimumSize = new Size(440, 300), AutoScaleMode = AutoScaleMode.Dpi })
            {
                var text = new TextBox { Name = "IssueDetails3130", Text = issue.Details, Multiline = true, ReadOnly = true,
                    ScrollBars = ScrollBars.Vertical, Dock = DockStyle.Fill, WordWrap = true };
                var close = new StudioButton { Text = "Закрыть", AutoSize = true, DialogResult = DialogResult.OK };
                var report = new StudioButton { Name = "IssueReport3174", Text = DiagnosticHubCaption3174 + "…", AutoSize = true };
                report.Click += (s, e) => { openReport = true; form.Close(); };
                var actions = new StudioActionRow3122(report, close) { Dock = DockStyle.Bottom };
                form.Controls.Add(text); form.Controls.Add(actions); form.CancelButton = close;
                StudioTheme.Apply(form); form.ShowDialog(this);
            }
            if (openReport) ShowDiagnosticHub3174();
        }
    }
}
