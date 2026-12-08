using System;
using System.Drawing;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private CancellationTokenSource localPreviewCancellation;
        private object localPreviewEditorRequest3163;
        private const string PreviewEditorPreparingText3163 = "Проверяю ноты для прослушивания… Кнопка «Стоп» — отмена запуска.";
        private Task localPreviewTask = Task.FromResult(0);
        private ILocalPreviewSession localPreviewSession;
        private bool localPreviewFromCatalog;
        private readonly System.Windows.Forms.Timer localPreviewTimer = new System.Windows.Forms.Timer { Interval = 60 };
        private readonly Label previewSongLabel = new Label { Name = "PreviewSongLabel", AutoEllipsis = true };
        private readonly Label previewTimeLabel = new Label { Name = "PreviewTimeLabel", Text = "0:00 / 0:00", TextAlign = ContentAlignment.MiddleRight };
        private readonly Label previewVolumeLabel = new Label { Name = "PreviewVolumeLabel", Text = "Громкость 65%", AutoSize = false };
        private readonly StudioSeekBar315 previewProgress = new StudioSeekBar315 { Name = "PreviewProgress", Minimum = 0, Maximum = 1000, Enabled = false };
        private readonly TrackBar previewVolume = new TrackBar { Name = "PreviewVolume", Minimum = 0, Maximum = 100, Value = 65, TickStyle = TickStyle.None, SmallChange = 5, LargeChange = 10, AutoSize = false };
        private readonly ComboBox previewSourceMode = new StudioComboBox { Name = "PreviewSourceMode", DropDownStyle = ComboBoxStyle.DropDownList, Width = 210 };
        private readonly Button previewWorkspaceButton = new StudioButton { Name = "PreviewWorkspaceButton", Text = "Дорожки и фрагмент" };
        private readonly Button previewChooseSongButton = new StudioButton { Name = "PreviewChooseSongButton", Text = "Выбрать в студии" };
        private bool localPreviewReady;
        private int previewHighlightedIndex = -2;
        private int previewDisplayGeneration = -1;

        internal Func<ILocalPreviewSession> PreviewSessionFactory { get; set; } = () => new LocalPianoPreviewSession();
        private bool IsLocalPreviewActive { get { return localPreviewCancellation != null; } }

        private void InitializeLocalPreviewControls()
        {
            if (localPreviewReady) return;
            localPreviewReady = true;
            LoadPreviewAudioPreferences311();
            previewSourceMode.Items.AddRange(new object[] { "Версия для игры", "Исходное звучание" });
            previewSourceMode.SelectedIndex = 0;
            previewSourceMode.AccessibleName = "Версия композиции для предпросмотра";
            previewWorkspaceButton.Click += async (sender, args) => await OpenMusicWorkspaceAsync();
            previewChooseSongButton.Click += (sender, args) => tabControl1.SelectedTab = MainTabPage;
            previewVolume.ValueChanged += (sender, args) =>
            {
                previewVolumeLabel.Text = "Громкость " + previewVolume.Value + "%";
                ILocalPreviewSession session = localPreviewSession;
                if (session != null) session.Volume = previewVolume.Value / 100f;
            };
            localPreviewTimer.Tick += (sender, args) => UpdateLocalPreviewDisplay();
            previewProgress.SeekPreviewChanged += (sender, args) => PreviewSeekTarget(previewProgress, previewTimeLabel);
            previewProgress.SeekRequested += async (sender, args) => await SeekLocalPreviewAsync(PreviewDuration(localPreviewSession) * previewProgress.Value / previewProgress.Maximum);
            toolTip1.SetToolTip(PianoOnlineStartButton, "Прослушать текущую композицию на этом компьютере. Клавиши в игру не отправляются.");
            toolTip1.SetToolTip(previewChooseSongButton, "Открыть студию, чтобы выбрать файл или композицию из плейлиста.");
            toolTip1.SetToolTip(previewVolume, "Громкость только локального предпросмотра.");
            PianoOnlineNoteTextBox.AccessibleName = "Ноты предпросмотра";
            PianoKeyboardPreview.AccessibleName = "Клавиши текущей композиции";
            previewProgress.AccessibleName = "Ход предпросмотра";
            previewVolume.AccessibleName = "Громкость предпросмотра";
            Disposed += (sender, args) =>
            {
                localPreviewCancellation?.Cancel();
                localPreviewTimer.Stop();
                localPreviewTimer.Dispose();
            };
            RefreshPreviewIdleState();
        }

        private Task StartLocalPreviewAsync()
        { return StartLocalPreviewWithOrder3180Async(studioShortcutOrder3123.CaptureStart()); }

        private async Task StartLocalPreviewWithOrder3180Async(long acceptedStartEpoch)
        {
            if (isClosing || IsDisposed || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) return;
            bool fromStudio = studioPreviewRequest3130;
            studioPreviewRequest3130 = false;
            if (IsLocalPreviewActive && !localPreviewFromCatalog)
            { await ToggleLocalPreviewPauseAsync(); return; }
            if (IsDocumentBusy() || localPreviewEditorRequest3163 != null) return;
            long sourceRevision = Autoplayer.CurrentDocumentRevision;
            int sourceGeneration = documentGeneration;
            string sourceText = GetNotationViewSource(NoteTextBox);
            bool commitsEditor = editorDirty || editorHasError;
            var request = new object(); localPreviewEditorRequest3163 = request;
            // A direct Preview command has its own accepted parser intent;
            // retiring a prior result here cannot race this request's cleanup.
            if (neonPlaybackTerminal3180) ClearNeonTerminalProgress3180();
            Task running;
            try
            {
                SetPreviewStatus(PreviewEditorPreparingText3163, false);
                SetPreviewControlAvailability();
                // A freshly pasted large score must use the existing background
                // parser, just as game playback and Save already do. Capture the
                // parser generation after its synchronous setup; a same-text
                // document replacement still cancels that generation.
                Task<bool> flushing = FlushEditorAsync();
                int preparationGeneration = editorPreparationGeneration;
                bool ready = await flushing;
                if (!ReferenceEquals(localPreviewEditorRequest3163, request)
                    || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                    || isClosing || IsDisposed || IsDocumentBusy()
                    || preparationGeneration != editorPreparationGeneration
                    || sourceText != GetNotationViewSource(NoteTextBox)) return;
                if (!ready)
                {
                    SetPreviewStatus("Исправьте ноты в студии: " + editorErrorMessage, true);
                    return;
                }
                int commits = commitsEditor ? 1 : 0;
                if (documentGeneration != sourceGeneration + commits
                    || Autoplayer.CurrentDocumentRevision != sourceRevision + commits) return;
                if (!Autoplayer.HasPlayableSong)
                {
                    SetPreviewStatus("Сначала откройте композицию в студии или выберите её из плейлиста.", false);
                    return;
                }

                long revision;
                SongDocument snapshot = Autoplayer.CaptureImportSnapshot(out revision);
                var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
                localPreviewCancellation = cancellation;
                songRecognitionQueue3170?.SetPlaybackBusy(true);
                localPreviewFromCatalog = false;
                localPreviewStartedInStudio3130 = fromStudio;
                NeonSessionStarted3180(cancellation, fromStudio ? 0 : 7, lastLoadedSongTitle ?? MainSongMetaLabel.Text, true, false);
                BeginLocalPreviewTransport();
                previewDisplayGeneration = documentGeneration;
                studioPreviewDocumentGeneration3130 = documentGeneration;
                studioPreviewSeek3130.Value = 0;
                studioPreviewTime3130.Text = "Подготовка…";
                previewHighlightedIndex = -2;
                previewProgress.Value = 0;
                previewTimeLabel.Text = "Подготовка…";
                SetPreviewStatus("Подготовка звукового предпросмотра… Кнопка «Стоп» — отмена.", false);
                SetDocumentBusyControls();
                if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) cancellation.Cancel();
                running = localPreviewTask = RunLocalPreviewAsync(snapshot, cancellation);
            }
            finally
            {
                // Stop may already have retired this request, and a newer click
                // may own another one while the old parser finishes.
                if (ReferenceEquals(localPreviewEditorRequest3163, request))
                {
                    localPreviewEditorRequest3163 = null;
                    if (!isClosing && !IsDisposed)
                    {
                        if (!IsLocalPreviewActive && pianoModeLabel.Text == PreviewEditorPreparingText3163)
                            SetPreviewStatus("Подготовка прослушивания отменена. Нажмите «Прослушать», чтобы запустить текущую композицию.", false);
                        SetPreviewControlAvailability();
                    }
                }
            }
            await running;
        }

        private Task RunLocalPreviewAsync(SongDocument snapshot, CancellationTokenSource cancellation)
        {
            bool original = !localPreviewStartedInStudio3130 && previewSourceMode.SelectedIndex == 1;
            return RunPreparedLocalPreviewAsync(token => Task.Run(() =>
            {
                token.ThrowIfCancellationRequested();
                PreparedSongDocument result = SongDocumentCodec.Prepare(snapshot);
                if (original)
                {
                    double sourceDuration = result.Document.MusicWorkspace == null ? result.Document.DurationMs : result.Document.MusicWorkspace.SourceDurationMs;
                    double scale = result.Document.TimedNotes.Count > 0 || result.Document.MidiEvents.Count > 0
                        ? (double)result.Document.NormalDelayMs / result.Document.TimingReferenceNormalMs : 1;
                    if (sourceDuration > 0) result.LocalPreviewTimeline = MusicWorkspaceService.BuildPreviewTimeline(result.Document,
                        MusicPreviewMode.Original, 0, sourceDuration * scale, null, token);
                }
                token.ThrowIfCancellationRequested();
                return result;
            }, token), cancellation, false);
        }

        // The monitor and the online catalog share one session and one cancellation
        // owner. Preparing a catalog score never commits it to the Studio document.
        private async Task RunPreparedLocalPreviewAsync(Func<CancellationToken, Task<PreparedSongDocument>> prepare,
            CancellationTokenSource cancellation, bool fromCatalog)
        {
            string completion = fromCatalog ? "Прослушивание завершено. " + CurrentOnlinePreviewDescription : "Предпросмотр завершён.";
            bool failed = false;
            bool finishedNormally = false;
            ILocalPreviewSession session = null;
            try
            {
                CancellationToken token = cancellation.Token;
                // Publish localPreviewTask to the owner before a very short or
                // cached preparation can open audio synchronously. This also
                // gives an immediate Stop/close a defined cancellation boundary.
                await Task.Yield();
                token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed) throw new OperationCanceledException(token);
                PreparedSongDocument prepared = await prepare(token);
                token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed) throw new OperationCanceledException(token);
                session = PreviewSessionFactory();
                if (session == null) throw new InvalidOperationException("Не удалось создать звуковой предпросмотр.");
                session.Volume = previewVolume.Value / 100f;
                localPreviewSession = session;
                if (fromCatalog)
                    SetOnlineStatus("Прослушивание. " + CurrentOnlinePreviewDescription + " Кнопка «Стоп» — остановить.", false);
                else SetPreviewStatus("Прослушивание на этом компьютере. Кнопка «Стоп» — остановить.", false);
                localPreviewTimer.Start();
                Task playing = session.PlayAsync(prepared, token);
                localPreviewSessionStarted = true;
                RefreshLocalPreviewTransportControls();
                await playing;
                token.ThrowIfCancellationRequested();
                finishedNormally = true;
                UpdateLocalPreviewDisplay();
                if (fromCatalog) UpdateOnlinePreviewPosition(session, true);
                else
                {
                    previewProgress.Value = 1000;
                    previewTimeLabel.Text = FormatPreviewTime(session.DurationMs) + " / " + FormatPreviewTime(session.DurationMs);
                }
            }
            catch (OperationCanceledException)
            { completion = fromCatalog ? "Прослушивание остановлено. " + CurrentOnlinePreviewDescription : "Предпросмотр остановлен."; }
            catch (Exception error) { completion = "Не удалось прослушать: " + error.Message; failed = true; }
            finally
            {
                bool owns = ReferenceEquals(localPreviewCancellation, cancellation);
                double duration = PreviewDuration(session);
                bool stopped = cancellation.IsCancellationRequested;
                if (owns && session != null) NeonCaptureSessionProgress3180(cancellation, session.PositionMs, duration);
                if (owns && !fromCatalog) CompleteStudioPreviewPosition3130(session, finishedNormally, stopped);
                if (owns && !IsDisposed) localPreviewTimer.Stop();
                if (owns && !isClosing && !IsDisposed && fromCatalog)
                    UpdateOnlinePreviewPosition(session, finishedNormally);
                else if (owns && !isClosing && !IsDisposed && previewTimeLabel.Text == "Подготовка…")
                {
                    double position = session == null ? 0 : Math.Max(0, Math.Min(duration, session.PositionMs));
                    previewProgress.Value = duration > 0 ? Math.Max(0, Math.Min(1000, (int)(1000 * position / duration))) : 0;
                    previewTimeLabel.Text = duration > 0 ? FormatPreviewTime(position) + " / " + FormatPreviewTime(duration) : "0:00 / —";
                }
                if (ReferenceEquals(localPreviewSession, session)) localPreviewSession = null;
                try { session?.Dispose(); }
                catch (Exception error) { completion = "Ошибка завершения аудио: " + error.Message; failed = true; }
                if (owns)
                {
                    NeonSessionEnded3180(cancellation, finishedNormally && !cancellation.IsCancellationRequested, failed, completion);
                    localPreviewCancellation = null; localPreviewFromCatalog = false; localPreviewStartedInStudio3130 = false;
                    BeginLocalPreviewTransport();
                    if (!isClosing && !IsDisposed && stopped) ResetLocalPreviewPosition(fromCatalog, duration);
                }
                cancellation.Dispose();
                if (owns && !isClosing && !IsDisposed)
                {
                    if (!fromCatalog) ClearNoteHighlightOnUiThread();
                    SetDocumentBusyControls();
                    if (fromCatalog)
                    {
                        RefreshPreviewIdleState();
                        SetOnlineStatus(completion, failed);
                    }
                    else SetPreviewStatus(completion, failed);
                }
            }
        }

        private async Task StopLocalPreviewAsync()
        {
            if (localPreviewEditorRequest3163 != null)
            {
                localPreviewEditorRequest3163 = null;
                if (!isClosing && !IsDisposed)
                {
                    SetPreviewStatus("Предпросмотр остановлен.", false);
                    SetPreviewControlAvailability();
                }
            }
            CancellationTokenSource cancellation = localPreviewCancellation;
            Task running = localPreviewTask;
            if (cancellation != null)
            {
                localPreviewTransportGeneration++; cancellation.Cancel();
                RefreshLocalPreviewTransportControls();
            }
            if (running != null) await running;
        }

        private static string FormatPreviewTime(double milliseconds)
        { return PreviewClockText3160.FormatTime(milliseconds); }

        private void UpdateLocalPreviewDisplay()
        {
            ILocalPreviewSession session = localPreviewSession;
            if (session == null || isClosing || IsDisposed || !Visible
                || WindowState == FormWindowState.Minimized) return;
            bool previewVisible = localPreviewFromCatalog ? tabControl1.SelectedTab == MidiFilesTabPage
                : tabControl1.SelectedTab == MainTabPage || tabControl1.SelectedTab == PianoOnlineTabPage;
            if (!previewVisible) return;
            RefreshLocalPreviewTransportControls();
            if (localPreviewFromCatalog)
            {
                if (tabControl1.SelectedTab == MidiFilesTabPage) UpdateOnlinePreviewPosition(session, false);
                return;
            }
            if (tabControl1.SelectedTab == MainTabPage && localPreviewStartedInStudio3130
                && previewDisplayGeneration == documentGeneration)
            {
                if (session.CurrentSongIndex != previewHighlightedIndex)
                { previewHighlightedIndex = session.CurrentSongIndex; OnNotePlaying(previewHighlightedIndex); }
                return;
            }
            if (tabControl1.SelectedTab != PianoOnlineTabPage) return;
            UpdatePreviewSeek(previewProgress, previewTimeLabel, session, false);

            bool paused = (session as ILocalPreviewTransport)?.IsPaused == true;
            PianoKeyboardPreview.SetActiveMidiNotes(paused ? null : session.ActiveMidiNotes, paused);
            int songIndex = session.CurrentSongIndex;
            if (songIndex != previewHighlightedIndex)
            {
                previewHighlightedIndex = songIndex;
                if (songIndex >= 0 && songIndex < Autoplayer.SongEntryStart.Count && songIndex < Autoplayer.SongEntryLength.Count)
                    MirrorHighlightToPianoOnlineTab(Autoplayer.SongEntryStart[songIndex], Autoplayer.SongEntryLength[songIndex]);
                else MirrorHighlightToPianoOnlineTab(-1, 0);
            }
        }

        private void RefreshPreviewIdleState()
        {
            if (!localPreviewReady || isClosing) return;
            if (IsManualPianoActive31710) { SetPreviewControlAvailability(); return; }
            if (!IsLocalPreviewActive && previewDisplayGeneration != documentGeneration)
            {
                previewDisplayGeneration = documentGeneration;
                previewProgress.Value = 0;
                previewTimeLabel.Text = Autoplayer.HasPlayableSong ? "0:00 / —" : "0:00 / 0:00";
                previewHighlightedIndex = -2;
            }
            previewSongLabel.Text = string.IsNullOrWhiteSpace(lastLoadedSongTitle)
                ? (Autoplayer.HasPlayableSong ? "Текущая композиция из студии" : "Композиция пока не выбрана") : lastLoadedSongTitle;
            toolTip1.SetToolTip(previewSongLabel, previewSongLabel.Text);
            PianoOnlineStartButton.Text = localPreviewEditorRequest3163 != null ? "Подготовка…" : LocalPreviewActionText(false);
            PianoOnlineStopButton.Text = "Стоп";
            if (IsOnlinePreviewActive)
            {
                PianoKeyboardPreview.ClearActiveKeys();
                SetPreviewStatus("Сейчас прослушивается композиция из каталога MIDI. Для остановки нажмите «Стоп».", false);
                return;
            }
            if (IsSongRecognitionPreviewActive3170)
            {
                PianoKeyboardPreview.ClearActiveKeys();
                SetPreviewStatus("Сейчас прослушивается результат в разделе «YouTube → MIDI». Для остановки нажмите «Стоп».", false);
                return;
            }
            if (IsLocalPreviewActive) return;
            if (localPreviewEditorRequest3163 != null)
            {
                SetPreviewStatus(PreviewEditorPreparingText3163, false);
                return;
            }
            PianoKeyboardPreview.ClearActiveKeys();
            SetPreviewStatus(IsAnythingPlaying() ? "Завершается сеанс студии. Дождитесь освобождения клавиш."
                : "Прослушайте композицию здесь кнопками. Горячие клавиши действуют только в студии; нажатия в игру не отправляются.", false);
        }

        private void SetPreviewStatus(string message, bool error)
        {
            studioPreviewDocumentGeneration3130 = documentGeneration;
            if (error)
            {
                string code = QueueOperationErrorReport("Прослушивание", message);
                string details = (message ?? "") + (string.IsNullOrEmpty(code) ? "" : Environment.NewLine + "Код ошибки: " + code);
                previewIssue3130 = UserFacingIssue3130.Describe("preview", details);
            }
            else previewIssue3130 = null;
            pianoModeLabel.Text = previewIssue3130 == null ? message : previewIssue3130.DisplayText;
            pianoModeLabel.ForeColor = error ? StudioTheme.Error : StudioTheme.Muted;
            toolTip1.SetToolTip(pianoModeLabel, previewIssue3130 == null ? message : previewIssue3130.Details);
            RefreshStudioPreview3130();
        }

        private void SetPreviewControlAvailability()
        {
            if (!localPreviewReady) return;
            bool active = IsLocalPreviewActive && !localPreviewFromCatalog;
            bool capability = active && LocalPreviewTransport != null;
            bool preparingEditor = localPreviewEditorRequest3163 != null;
            PianoOnlineStartButton.Text = preparingEditor && !active ? "Подготовка…" : LocalPreviewActionText(false);
            PianoOnlineStartButton.Enabled = !isClosing && !preparingEditor && (active ? capability && !localPreviewTransportBusy :
                !IsDocumentBusy() && !editorHasError && Autoplayer.HasPlayableSong);
            previewProgress.Enabled = !isClosing && capability && !localPreviewTransportBusy && PreviewDuration(localPreviewSession) > 0;
            PianoOnlineStopButton.Enabled = !isClosing && (preparingEditor || IsAnythingPlaying() || importBusy);
            previewChooseSongButton.Enabled = !IsDocumentBusy();
            previewSourceMode.Enabled = !IsDocumentBusy();
            previewWorkspaceButton.Enabled = !IsDocumentBusy() && Autoplayer.HasPlayableSong;
            previewVolume.Enabled = !isClosing;
            RefreshStudioPreview3130();
            RefreshManualPianoControls31710();
            RefreshNeonPlayback3180();
        }
    }
}
