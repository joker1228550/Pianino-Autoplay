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
        private const string OnlinePreviewDescription = "Адаптированная клавиатурная партия · локальное фортепиано · темп 100%.";
        private Button onlinePreviewButton, onlinePreviewStop;
        private ComboBox onlinePreviewSourceMode;
        private Button onlineWorkspaceButton;
        private string CurrentOnlinePreviewDescription { get { return onlinePreviewSourceMode != null && onlinePreviewSourceMode.SelectedIndex == 1
            ? "Исходный MIDI · тембры дорожек и ударные · темп 100%. Локальное звучание отличается от сайта и игры." : OnlinePreviewDescription; } }
        private Label onlinePreviewTitle, onlinePreviewTime;
        private StudioSeekBar315 onlinePreviewProgress;
        private TrackBar onlinePreviewVolume;
        private Label onlinePreviewVolumeLabel;
        private int onlinePreviewSongId;
        private bool onlinePreviewSwitching;
        private Button onlinePreviewMute;
        private int onlinePreviewUnmutedVolume = 65;
        private Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>> onlinePreviewImporter;
        private bool IsOnlinePreviewActive { get { return IsLocalPreviewActive && localPreviewFromCatalog; } }

        private void InitializeOnlinePreviewControls(TableLayoutPanel recovery, FlowLayoutPanel actions)
        {
            onlinePreviewImporter = ImportOnlineCompositionAsync;
            onlinePreviewButton = CatalogButton("Прослушать", "OnlinePreviewButton");
            onlinePreviewStop = CatalogButton("Стоп", "OnlinePreviewStopButton");
            onlinePreviewTitle = new Label {
                Name = "OnlinePreviewTitle", Text = "Выберите композицию для прослушивания", AutoEllipsis = true,
                Dock = DockStyle.Fill, MinimumSize = new Size(0, 28), TextAlign = ContentAlignment.MiddleLeft
            };
            onlinePreviewTime = new Label {
                Name = "OnlinePreviewTime", Text = "0:00 / —", AutoSize = true, Dock = DockStyle.Fill,
                MinimumSize = new Size(100, 28), TextAlign = ContentAlignment.MiddleRight
            };
            onlinePreviewProgress = new StudioSeekBar315 {
                Name = "OnlinePreviewProgress", Dock = DockStyle.Fill, Minimum = 0, Maximum = 1000,
                MinimumSize = new Size(48, 24), Margin = new Padding(9, 2, 9, 2), Enabled = false
            };
            var display = new TableLayoutPanel {
                Name = "OnlinePreviewDisplay", Dock = DockStyle.Fill, AutoSize = true,
                ColumnCount = 3, RowCount = 1, Margin = Padding.Empty
            };
            display.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 60));
            display.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 40));
            display.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            display.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            display.Controls.Add(onlinePreviewTitle, 0, 0);
            display.Controls.Add(onlinePreviewProgress, 1, 0);
            display.Controls.Add(onlinePreviewTime, 2, 0);
            recovery.Controls.Add(display, 0, 1);
            onlinePreviewSourceMode = new StudioComboBox { Name = "OnlinePreviewSourceMode", DropDownStyle = ComboBoxStyle.DropDownList, Width = 190,
                AccessibleName = "Версия композиции каталога для предпросмотра" };
            onlinePreviewSourceMode.Items.AddRange(new object[] { "Версия для игры", "Исходное звучание" }); onlinePreviewSourceMode.SelectedIndex = 0;
            onlineWorkspaceButton = CatalogButton("Сравнить / фрагмент", "OnlineWorkspaceButton");
            onlineWorkspaceButton.Click += async (sender, args) => await OpenCatalogMusicWorkspaceAsync();
            actions.Controls.Add(onlinePreviewSourceMode); actions.Controls.Add(onlinePreviewButton); actions.Controls.Add(onlinePreviewStop);
            actions.Controls.Add(onlineWorkspaceButton);
            onlinePreviewVolumeLabel = new Label { Name = "OnlinePreviewVolumeLabel", Text = "Громкость 65%", AutoSize = true,
                TextAlign = ContentAlignment.MiddleLeft, Margin = new Padding(10, 8, 0, 0) };
            onlinePreviewVolume = new TrackBar { Name = "OnlinePreviewVolume", Minimum = 0, Maximum = 100, Value = 65,
                TickStyle = TickStyle.None, AutoSize = false, Size = new Size(104, 30), AccessibleName = "Громкость предпросмотра каталога" };
            onlinePreviewMute = CatalogButton("Звук", "OnlinePreviewMute");
            onlinePreviewMute.AccessibleName = "Выключить или включить звук предпросмотра";
            onlinePreviewMute.Click += (s, e) =>
            {
                if (onlinePreviewVolume.Value > 0) { onlinePreviewUnmutedVolume = onlinePreviewVolume.Value; onlinePreviewVolume.Value = 0; }
                else onlinePreviewVolume.Value = Math.Max(1, onlinePreviewUnmutedVolume);
            };
            actions.Controls.Add(onlinePreviewVolumeLabel); actions.Controls.Add(onlinePreviewVolume); actions.Controls.Add(onlinePreviewMute);
            onlinePreviewVolume.ValueChanged += (s, e) =>
            {
                onlinePreviewVolumeLabel.Text = onlinePreviewVolume.Value + "%";
                onlinePreviewVolumeLabel.AccessibleName = "Громкость " + onlinePreviewVolume.Value + " процентов";
                onlinePreviewMute.Text = onlinePreviewVolume.Value == 0 ? "Вкл." : "Звук";
                toolTip1.SetToolTip(onlinePreviewMute, onlinePreviewVolume.Value == 0 ? "Включить звук" : "Выключить звук");
                if (previewVolume != null && previewVolume.Value != onlinePreviewVolume.Value) previewVolume.Value = onlinePreviewVolume.Value;
            };
            if (previewVolume != null)
            {
                onlinePreviewVolume.Value = previewVolume.Value;
                previewVolume.ValueChanged += (s, e) =>
                { if (!onlinePreviewVolume.IsDisposed && onlinePreviewVolume.Value != previewVolume.Value) onlinePreviewVolume.Value = previewVolume.Value; };
            }
            onlinePreviewButton.Click += async (sender, args) => await StartOnlinePreviewAsync();
            onlinePreviewStop.Click += async (sender, args) =>
            { studioShortcutOrder3123.RecordStop(); await StopLocalPreviewAsync(); };
            onlinePreviewProgress.SeekPreviewChanged += (sender, args) => PreviewSeekTarget(onlinePreviewProgress, onlinePreviewTime);
            onlinePreviewProgress.SeekRequested += async (sender, args) =>
                await SeekLocalPreviewAsync(PreviewDuration(localPreviewSession) * onlinePreviewProgress.Value / onlinePreviewProgress.Maximum);
            onlinePreviewProgress.AccessibleName = "Ход прослушивания композиции из каталога";
            onlinePreviewTime.AccessibleName = "Время прослушивания композиции из каталога";
            toolTip1.SetToolTip(onlinePreviewButton, OnlinePreviewDescription
                + " Прослушивание выбранной строки без замены композиции в студии. Звуковые эффекты сайта не воспроизводятся.");
            toolTip1.SetToolTip(onlinePreviewStop, "Остановить прослушивание или отменить загрузку выбранной композиции.");
        }

        private void RefreshOnlinePreviewSelection()
        {
            var selected = onlineSongs.SelectedItems.Count == 1
                ? onlineSongs.SelectedItems[0].Tag as OnlineSequencerCatalogItem : null;
            if (IsOnlinePreviewActive)
            {
                // Selecting or loading another page does not cancel the explicitly requested audio,
                // including while its file is still downloading.
                return;
            }
            onlinePreviewTitle.Text = selected == null ? "Выберите композицию для прослушивания" : selected.Title;
            toolTip1.SetToolTip(onlinePreviewTitle, onlinePreviewTitle.Text);
            onlinePreviewProgress.Value = 0;
            onlinePreviewTime.Text = "0:00 / " + (selected != null && selected.HasDuration ? selected.Duration : "—");
        }

        private async Task StartOnlinePreviewAsync()
        {
            if (IsOnlinePreviewActive && LocalPreviewTransport != null)
            { await ToggleLocalPreviewPauseAsync(); return; }
            await StartSelectedOnlinePreviewAsync();
        }

        // A card can deliberately choose another song while the player bar keeps controlling
        // the captured current session. Browsing alone never starts or switches audio.
        private async Task StartSelectedOnlinePreviewAsync()
        {
            if (IsCatalogBrowsingBlocked() || onlinePreviewSwitching) return;
            var selected = onlineSongs.SelectedItems.Count == 1
                ? onlineSongs.SelectedItems[0].Tag as OnlineSequencerCatalogItem : null;
            if (selected == null)
            {
                SetOnlineStatus("Выберите композицию в каталоге, затем нажмите «Прослушать».", false);
                return;
            }
            if (IsOnlinePreviewActive && localPreviewCancellation.IsCancellationRequested) return;
            if (IsOnlinePreviewActive && selected.Id == onlinePreviewSongId)
            { await ToggleLocalPreviewPauseAsync(); return; }
            Uri address = new Uri(selected.Url);
            string title = selected.Title;
            bool originalPreview = onlinePreviewSourceMode.SelectedIndex == 1;
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            onlinePreviewSwitching = true;
            SetOnlineBusy(false);
            try { if (IsOnlinePreviewActive) await StopLocalPreviewAsync(); }
            finally
            { onlinePreviewSwitching = false; if (!isClosing && !IsDisposed) SetOnlineBusy(false); }
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch) || isClosing || IsDisposed || IsCatalogBrowsingBlocked()) return;
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            onlinePreviewSongId = selected.Id;
            localPreviewFromCatalog = true;
            localPreviewCancellation = cancellation;
            NeonSessionStarted3180(cancellation, 6, title, true, false);
            songRecognitionQueue3170?.SetPlaybackBusy(true);
            BeginLocalPreviewTransport();
            onlineRetryAction = null; onlineRecoveryAddress = null;
            onlinePreviewTitle.Text = title;
            toolTip1.SetToolTip(onlinePreviewTitle, title);
            onlinePreviewProgress.Value = 0; onlinePreviewTime.Text = "Загрузка…";
            SetOnlineStatus("Загружаю выбранную композицию для прослушивания… Остановить можно кнопкой «Стоп» или «Отмена».", false);
            RefreshPreviewIdleState();
            SetDocumentBusyControls();
            localPreviewTask = RunPreparedLocalPreviewAsync(async token =>
            {
                VirtualPianoImportResult result = await onlinePreviewImporter(address, title, token);
                token.ThrowIfCancellationRequested();
                SetOnlineStatus("Подготовка прослушивания… " + CurrentOnlinePreviewDescription, false);
                return await Task.Run(() =>
                {
                    PreparedSongDocument prepared = PrepareOnlinePreview(result, token);
                    if (originalPreview)
                    {
                        double duration = prepared.Document.MusicWorkspace == null ? prepared.Document.DurationMs : prepared.Document.MusicWorkspace.SourceDurationMs;
                        prepared.LocalPreviewTimeline = MusicWorkspaceService.BuildPreviewTimeline(prepared.Document,
                            MusicPreviewMode.Original, 0, Math.Max(1, duration), null, token);
                    }
                    return prepared;
                }, token);
            }, cancellation, true);
            await localPreviewTask;
        }

        private static PreparedSongDocument PrepareOnlinePreview(VirtualPianoImportResult result, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (result == null) throw new InvalidDataException("Сайт не вернул композицию для прослушивания.");
            // A fresh document deliberately ignores Studio tempo, mappings,
            // append state and draft notation. Its timing ratio remains 1:1.
            SongDocument document = Autoplayer.BuildTimedSongDocument(new SongDocument(),
                result.TimedNotes ?? new List<TimedNoteEvent>(), false, result.DurationMs, result.MidiEvents);
            document.MidiSourceName = result.Title ?? "Online Sequencer";
            document.MusicWorkspace = MusicWorkspaceState.CopyValidated(result.MusicWorkspace);
            document.KeyboardOctaveOffset = result.KeyboardOctaveOffset;
            document.KeyboardSkippedNoteCount = result.KeyboardSkippedNoteCount;
            document.MidiImportWarnings = new List<string>(result.Warnings ?? new List<string>());
            token.ThrowIfCancellationRequested();
            if (document.MidiEvents.Count > 0) document = KeyboardMidiAdapter.Adapt(document).Document;
            token.ThrowIfCancellationRequested();
            PreparedSongDocument prepared = SongDocumentCodec.Prepare(document);
            if (!prepared.Parsed.Entries.Any(note => note is Note || note is MultiNote))
                throw new InvalidDataException("В композиции нет нот для прослушивания.");
            token.ThrowIfCancellationRequested();
            return prepared;
        }

        private void UpdateOnlinePreviewPosition(ILocalPreviewSession session, bool completed)
        {
            if (isClosing || IsDisposed || onlinePreviewTime == null) return;
            UpdatePreviewSeek(onlinePreviewProgress, onlinePreviewTime, session, completed);
        }
    }
}
