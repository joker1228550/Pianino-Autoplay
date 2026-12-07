using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private TabPage songRecognitionPage3170;
        private TableLayoutPanel songRecognitionRoot3170;
        private TextBox songRecognitionSource3170, songRecognitionDetail3170;
        private StudioSongRecognitionList3170 songRecognitionJobs3170;
        private StudioButton songRecognitionStart3170, songRecognitionCancel3170, songRecognitionRetry3170, songRecognitionRemove3170;
        private StudioButton songRecognitionPreview3170, songRecognitionStopPreview3170;
        private StudioButton songRecognitionOpen3170, songRecognitionLibrary3170, songRecognitionExport3170;
        private StudioButton songRecognitionInstall3170;
        private ComboBox songRecognitionPreviewMode3170, songRecognitionEngine3171;
        private Label songRecognitionGuide3171;
        private CheckBox songRecognitionPaused3170;
        private TrackBar songRecognitionVolume3170;
        private Label songRecognitionVolumeLabel3170, songRecognitionStatus3170, songRecognitionClock3170;
        private StudioSeekBar315 songRecognitionSeek3170;
        private SongRecognitionOptions3170 songRecognitionOptions3170 = new SongRecognitionOptions3170 { AnalysisEngine = SongRecognitionEngines3171.Dettato };
        private bool songRecognitionUpdating3170, songRecognitionCommandBusy3170;
        private bool songRecognitionInitialized3170;
        private bool songRecognitionArrangingColumns3170;
        private int songRecognitionRefreshPending3170;
        private string songRecognitionSelectedId3170;
        private SongRecognitionQueue3170 songRecognitionQueue3170;
        private SongRecognitionJob3170[] songRecognitionSnapshot3170 = new SongRecognitionJob3170[0];
        private readonly HashSet<string> songRecognitionKnownReady3170 = new HashSet<string>(StringComparer.Ordinal);
        private Task songRecognitionInitializeTask3170 = Task.FromResult(0);
        private Task songRecognitionCommandTask3170 = Task.FromResult(0);
        private Task songRecognitionPreviewRequestTask3172 = Task.FromResult(0);
        private bool songRecognitionPreviewRequestBusy3172;
        private readonly System.Windows.Forms.Timer songRecognitionTimer3170 = new System.Windows.Forms.Timer { Interval = 250 };
        private CancellationTokenSource songRecognitionPreviewCancellation3170;
        private Task songRecognitionPreviewTask3170 = Task.FromResult(0);
        private ILocalPreviewSession songRecognitionPreviewSession3170;
        private string songRecognitionPreviewJobId3170;
        private bool songRecognitionPreviewOriginal3170;
        private bool songRecognitionTransportBusy3170;
        private int songRecognitionTransportGeneration3172;
        private long songRecognitionStatusRevision3172;
        private string songRecognitionTransportAction3172;
        private const string SongRecognitionPageTitle3171 = "YouTube → MIDI";
        private const string SongRecognitionStopAndListen3170 = "Остановить и слушать";
        internal Func<SongRecognitionQueue3170> SongRecognitionQueueFactory3170 { get; set; } = () => new SongRecognitionQueue3170();
        // Optional fixture observer: no UI work, timers or logging in normal use.
        internal Action<string> SongRecognitionPageTrace3170 { get; set; }

        private bool IsSongRecognitionPreviewActive3170 { get { return songRecognitionPreviewCancellation3170 != null; } }
        private ILocalPreviewTransport SongRecognitionPreviewTransport3172
        {
            get { return songRecognitionPreviewCancellation3170 != null && !songRecognitionPreviewCancellation3170.IsCancellationRequested
                && PreviewDuration(songRecognitionPreviewSession3170) > 0 ? songRecognitionPreviewSession3170 as ILocalPreviewTransport : null; }
        }

        // Only the empty ninth page and navigation handler are created at startup.
        // Opening the tool owns its controls and queue; no runtime is downloaded
        // and no recognition worker starts as part of the Studio constructor.
        private void InitializeSongRecognitionNavigation3170()
        {
            if (songRecognitionPage3170 != null) return;
            songRecognitionPage3170 = new TabPage { Name = "SongRecognitionTabPage3170", Text = SongRecognitionPageTitle3171,
                BackColor = StudioTheme.Background, Padding = new Padding(16), UseVisualStyleBackColor = false };
            tabControl1.TabPages.Add(songRecognitionPage3170);
            tabControl1.SelectedIndexChanged += (sender, args) =>
            {
                if (tabControl1.SelectedTab == songRecognitionPage3170)
                {
                    EnsureSongRecognitionPage3170();
                    if (studioNavigation != null && studioNavigation.Length > 8) studioNavigation[8].NotificationDot3170 = false;
                    if (studioSectionLabel != null) studioSectionLabel.Text = SongRecognitionPageTitle3171;
                }
            };
            Disposed += (sender, args) =>
            {
                songRecognitionTimer3170.Stop(); songRecognitionTimer3170.Dispose();
                songRecognitionPreviewCancellation3170?.Cancel();
                if (songRecognitionQueue3170 != null)
                {
                    songRecognitionQueue3170.Changed -= SongRecognitionChanged3170;
                    songRecognitionQueue3170.Dispose();
                }
            };
        }

        private static StudioButton SongRecognitionButton3170(string name, string text, StudioIcon3150 icon)
        {
            return new StudioButton { Name = name, Text = text, Glyph3150 = icon, AutoSize = false };
        }

        private void EnsureSongRecognitionPage3170()
        {
            if (songRecognitionRoot3170 != null) return;
            SongRecognitionPageTrace3170?.Invoke("begin");
            TableLayoutPanel suspendedRoot = null;
            songRecognitionPage3170.SuspendLayout();
            try
            {
                var root = songRecognitionRoot3170 = new StudioBufferedTableLayoutPanel3163 {
                    Name = "SongRecognitionRoot3170", ColumnCount = 1, RowCount = 10,
                    Dock = DockStyle.Top, Margin = Padding.Empty, Padding = Padding.Empty };
                // The page's suspension does not suspend child layouts. Build
                // and theme this table before attaching it to the visible page.
                root.SuspendLayout(); suspendedRoot = root;
                root.Size = new Size(Math.Max(1, songRecognitionPage3170.ClientSize.Width - songRecognitionPage3170.Padding.Horizontal),
                    Math.Max(1, songRecognitionPage3170.ClientSize.Height - songRecognitionPage3170.Padding.Vertical));
                root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
                for (int i = 0; i < root.RowCount; i++) root.RowStyles.Add(new RowStyle(i == 4 ? SizeType.Percent : SizeType.Absolute, i == 4 ? 100 : 40));
                var intro = songRecognitionGuide3171 = new Label { Name = "SongRecognitionIntro3170", Dock = DockStyle.Fill, AutoEllipsis = true,
                    Margin = new Padding(0, 0, 0, 6), Text = "1. Вставьте ссылку   →   2. Создайте MIDI   →   3. Откройте результат в студии."
                        + Environment.NewLine + "Ноты распознаются из звука видео YouTube. Также можно выбрать аудиофайл. До 30 минут за задачу." };
                songRecognitionSource3170 = new TextBox { Name = "SongRecognitionSource3170", Dock = DockStyle.Fill,
                    ShortcutsEnabled = true, MaxLength = 4096, Margin = new Padding(0, 2, 0, 4),
                    AccessibleName = "Ссылка на песню в YouTube или путь к аудиофайлу",
                    AccessibleDescription = "Вставьте ссылку на один ролик. Enter запускает создание MIDI; можно использовать Ctrl+V." };
                var paste = SongRecognitionButton3170("SongRecognitionPaste3170", "Вставить ссылку", StudioIcon3150.Import);
                var file = SongRecognitionButton3170("SongRecognitionFile3170", "Аудиофайл…", StudioIcon3150.Open);
                songRecognitionStart3170 = SongRecognitionButton3170("SongRecognitionStart3170", "Создать MIDI", StudioIcon3150.AudioToNotes);
                var settings = SongRecognitionButton3170("SongRecognitionSettings3170", "Параметры…", StudioIcon3150.Settings);
                songRecognitionEngine3171 = new StudioComboBox { Name = "SongRecognitionEngine3171", Width = 186,
                    DropDownStyle = ComboBoxStyle.DropDownList, AccessibleName = "Режим анализа",
                    AccessibleDescription = "Расширенный анализ разделяет инструменты; быстрый создаёт одну партию. Оба режима работают локально и бесплатно." };
                songRecognitionEngine3171.Items.AddRange(new object[] { "Расширенный", "Быстрый" });
                songRecognitionEngine3171.SelectedIndex = songRecognitionOptions3170.AnalysisEngine == SongRecognitionEngines3171.BasicPitch ? 1 : 0;
                SongRecognitionPageTrace3170?.Invoke("before_source_actions");
                var sourceActions = new StudioActionRow3122(songRecognitionEngine3171, paste, songRecognitionStart3170, file, settings);
                SongRecognitionPageTrace3170?.Invoke("after_source_actions");
                songRecognitionPaused3170 = new CheckBox { Name = "SongRecognitionPaused3170", Text = "Не запускать следующие",
                    AccessibleDescription = "Приостановить очередь. Уже запущенная задача продолжит выполняться." };
                songRecognitionCancel3170 = SongRecognitionButton3170("SongRecognitionCancel3170", "Отменить", StudioIcon3150.Close);
                songRecognitionRetry3170 = SongRecognitionButton3170("SongRecognitionRetry3170", "Повторить", StudioIcon3150.Repeat);
                songRecognitionRemove3170 = SongRecognitionButton3170("SongRecognitionRemove3170", "Удалить", StudioIcon3150.Close);
                SongRecognitionPageTrace3170?.Invoke("before_queue_actions");
                var queueActions = new StudioActionRow3122(new Label { Text = "Очередь" }, songRecognitionPaused3170,
                    songRecognitionCancel3170, songRecognitionRetry3170, songRecognitionRemove3170);
                SongRecognitionPageTrace3170?.Invoke("after_queue_actions");
                songRecognitionJobs3170 = new StudioSongRecognitionList3170 { Name = "SongRecognitionJobs3170", Dock = DockStyle.Fill,
                    View = View.Details, FullRowSelect = true, MultiSelect = false, HideSelection = false,
                    ShowItemToolTips = true, Margin = new Padding(0, 2, 0, 6), AccessibleName = "Очередь распознавания песен" };
                songRecognitionJobs3170.Columns.Add("Композиция", 240);
                songRecognitionJobs3170.Columns.Add("Состояние", 120);
                songRecognitionJobs3170.Columns.Add("Этап", 240);
                songRecognitionJobs3170.Columns.Add("Прошло", 76);
                songRecognitionDetail3170 = new TextBox { Name = "SongRecognitionDetail3170", Dock = DockStyle.Fill,
                    Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Vertical, BorderStyle = BorderStyle.None,
                    ShortcutsEnabled = true, TabStop = true, Margin = new Padding(0, 3, 0, 4),
                    Text = "Вставьте ссылку сверху и нажмите «Создать MIDI»." + Environment.NewLine
                        + "Можно работать в студии, пока идёт обработка. Готовые файлы сохранятся здесь.",
                    AccessibleName = "Сведения о выбранной задаче" };
                StudioTheme.Prose(songRecognitionDetail3170);
                songRecognitionPreviewMode3170 = new StudioComboBox { Name = "SongRecognitionPreviewMode3170",
                    DropDownStyle = ComboBoxStyle.DropDownList, Width = 200, AccessibleName = "Версия для прослушивания" };
                songRecognitionPreviewMode3170.Items.AddRange(new object[] { "Для игры на пианино", "Исходный MIDI" });
                songRecognitionPreviewMode3170.SelectedIndex = 0;
                songRecognitionPreview3170 = SongRecognitionButton3170("SongRecognitionPreview3170", "Прослушать", StudioIcon3150.Play);
                songRecognitionPreview3170.ReservedCaptions = new[] { "Прослушать", "Пауза", "Продолжить", "Подготовка…",
                    "Пауза…", "Продолжаю…", "Перемотка…", "Остановка…", SongRecognitionStopAndListen3170 };
                songRecognitionStopPreview3170 = SongRecognitionButton3170("SongRecognitionStopPreview3170", "Стоп", StudioIcon3150.Stop);
                songRecognitionVolume3170 = new TrackBar { Name = "SongRecognitionVolume3170", Minimum = 0,
                    Maximum = 100, Value = previewVolume.Value, TickStyle = TickStyle.None, AutoSize = false,
                    SmallChange = 5, LargeChange = 10, TabStop = true, AccessibleName = "Громкость предпросмотра результата" };
                songRecognitionVolumeLabel3170 = new Label { Name = "SongRecognitionVolumeLabel3170",
                    AutoSize = false, TextAlign = ContentAlignment.MiddleLeft, TabStop = false };
                SongRecognitionPageTrace3170?.Invoke("before_volume_group");
                var volumeGroup = new SongRecognitionVolumeGroup3170(songRecognitionVolumeLabel3170, songRecognitionVolume3170);
                UpdateSongRecognitionVolumeLabel3170();
                SongRecognitionPageTrace3170?.Invoke("before_preview_actions");
                var previewActions = new StudioActionRow3122(songRecognitionPreviewMode3170, songRecognitionPreview3170,
                    songRecognitionStopPreview3170, volumeGroup);
                SongRecognitionPageTrace3170?.Invoke("after_preview_actions");
                var seekRow = new StudioBufferedTableLayoutPanel3163 { ColumnCount = 2, RowCount = 1, Dock = DockStyle.Fill, Margin = Padding.Empty };
                seekRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
                seekRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 126));
                seekRow.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
                songRecognitionSeek3170 = new StudioSeekBar315 { Name = "SongRecognitionSeek3170", Dock = DockStyle.Fill,
                    Minimum = 0, Maximum = 1000, Enabled = false, Margin = Padding.Empty, AccessibleName = "Позиция прослушивания результата" };
                songRecognitionClock3170 = new Label { Name = "SongRecognitionClock3170", Dock = DockStyle.Fill,
                    Text = "0:00 / —", TextAlign = ContentAlignment.MiddleRight, Margin = Padding.Empty };
                seekRow.Controls.Add(songRecognitionSeek3170, 0, 0); seekRow.Controls.Add(songRecognitionClock3170, 1, 0);
                songRecognitionOpen3170 = SongRecognitionButton3170("SongRecognitionOpen3170", "Открыть в студии", StudioIcon3150.Piano);
                songRecognitionLibrary3170 = SongRecognitionButton3170("SongRecognitionLibrary3170", "В библиотеку", StudioIcon3150.Save);
                songRecognitionExport3170 = SongRecognitionButton3170("SongRecognitionExport3170", "Сохранить MIDI…", StudioIcon3150.Open);
                songRecognitionInstall3170 = SongRecognitionButton3170("SongRecognitionInstall3170", "Установить компонент Windows", StudioIcon3150.Import);
                songRecognitionInstall3170.Visible = false;
                SongRecognitionPageTrace3170?.Invoke("before_result_actions");
                var diagnostics = new StudioButton { Name = "SongRecognitionReport3174", Text = DiagnosticHubCaption3174 + "…", AutoSize = true };
                diagnostics.Click += async (sender, args) => await OpenDiagnosticsAsync();
                var resultActions = new StudioActionRow3122(songRecognitionOpen3170, songRecognitionLibrary3170, songRecognitionExport3170, songRecognitionInstall3170, diagnostics);
                SongRecognitionPageTrace3170?.Invoke("after_result_actions");
                resultActions.IncludesControl = control => control != songRecognitionInstall3170 || SongRecognitionNeedsPrerequisite3170();
                songRecognitionStatus3170 = new Label { Name = "SongRecognitionStatus3170", Dock = DockStyle.Fill,
                    AutoEllipsis = true, Margin = new Padding(0, 4, 0, 0),
                    Text = "Результат может потребовать правки, особенно в песнях с вокалом. Исходный темп сохраняется.",
                    AccessibleName = "Сообщение инструмента YouTube в MIDI" };
                root.Controls.Add(intro, 0, 0); root.Controls.Add(songRecognitionSource3170, 0, 1);
                root.Controls.Add(sourceActions, 0, 2); root.Controls.Add(queueActions, 0, 3); root.Controls.Add(songRecognitionJobs3170, 0, 4);
                root.Controls.Add(songRecognitionDetail3170, 0, 5); root.Controls.Add(previewActions, 0, 6);
                root.Controls.Add(seekRow, 0, 7); root.Controls.Add(resultActions, 0, 8); root.Controls.Add(songRecognitionStatus3170, 0, 9);
                SongRecognitionPageTrace3170?.Invoke("after_detached_controls");

                paste.Click += (sender, args) =>
                {
                    try { if (Clipboard.ContainsText()) songRecognitionSource3170.SelectedText = Clipboard.GetText(); songRecognitionSource3170.Focus(); }
                    catch (System.Runtime.InteropServices.ExternalException) { SetSongRecognitionStatus3170("Буфер обмена занят. Повторите вставку или нажмите Ctrl+V.", true); }
                };
                file.Click += (sender, args) => ChooseSongRecognitionAudio3170();
                settings.Click += (sender, args) => ShowSongRecognitionParameters3170();
                songRecognitionEngine3171.SelectedIndexChanged += (sender, args) =>
                {
                    songRecognitionOptions3170.AnalysisEngine = songRecognitionEngine3171.SelectedIndex == 1
                        ? SongRecognitionEngines3171.BasicPitch : SongRecognitionEngines3171.Dettato;
                    UpdateSongRecognitionGuide3171();
                };
                songRecognitionStart3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(EnqueueSongRecognition3170Async);
                songRecognitionSource3170.TextChanged += (sender, args) => RefreshSongRecognitionActions3170();
                songRecognitionSource3170.KeyDown += (sender, args) =>
                {
                    if (args.KeyCode != Keys.Enter || args.Modifiers != Keys.None) return;
                    args.Handled = args.SuppressKeyPress = true; songRecognitionStart3170.PerformClick();
                };
                songRecognitionJobs3170.SelectedIndexChanged += (sender, args) =>
                {
                    if (songRecognitionUpdating3170) return;
                    songRecognitionSelectedId3170 = songRecognitionJobs3170.SelectedItems.Count == 1 ? songRecognitionJobs3170.SelectedItems[0].Name : null;
                    RefreshSongRecognitionSelection3170();
                };
                songRecognitionPaused3170.CheckedChanged += (sender, args) =>
                {
                    if (songRecognitionUpdating3170 || songRecognitionQueue3170 == null) return;
                    try
                    {
                        songRecognitionQueue3170.SetPaused(songRecognitionPaused3170.Checked);
                        SetSongRecognitionStatus3170(songRecognitionPaused3170.Checked
                            ? "Следующие задачи не запускаются. Текущая продолжает выполняться."
                            : IsAnythingPlaying() ? "Текущий анализ продолжается. Следующие задачи запустятся после проигрывания."
                            : "Очередь продолжена. Можно вернуться в студию.", false);
                    }
                    catch (Exception error) { SetSongRecognitionStatus3170(error.Message, true); }
                };
                songRecognitionCancel3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(async () =>
                {
                    var job = SelectedSongRecognition3170(); if (job == null || songRecognitionQueue3170 == null) return;
                    SetSongRecognitionStatus3170("Отменяю выбранную задачу…", false);
                    await songRecognitionQueue3170.CancelAsync(job.Id);
                    if (!isClosing && !IsDisposed) SetSongRecognitionStatus3170("Запрос отмены обработан. Состояние задачи показано в очереди.", false);
                });
                songRecognitionRetry3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(async () =>
                {
                    var job = SelectedSongRecognition3170(); if (job == null || songRecognitionQueue3170 == null) return;
                    await songRecognitionQueue3170.RetryAsync(job.Id);
                    SetSongRecognitionStatus3170("Задача возвращена в очередь. Готовые этапы используются повторно, если они доступны.", false);
                });
                songRecognitionRemove3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(async () =>
                {
                    var job = SelectedSongRecognition3170();
                    if (job == null || SongRecognitionCanCancel3170(job.State) || songRecognitionQueue3170 == null) return;
                    if (MessageBox.Show(this, "Удалить задачу «" + SongRecognitionTitle3170(job) + "» и её файлы?\n\nКопии, сохранённые в библиотеке или через «Сохранить MIDI», останутся.",
                        "Удалить результат распознавания", MessageBoxButtons.YesNo, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
                    if (songRecognitionPreviewJobId3170 == job.Id) await StopSongRecognitionPreview3170Async();
                    await songRecognitionQueue3170.RemoveAsync(job.Id);
                    songRecognitionSelectedId3170 = null;
                    ApplySongRecognitionSnapshot3170(songRecognitionQueue3170.GetSnapshot());
                    SetSongRecognitionStatus3170("Задача и её файлы удалены. Сохранённые копии доступны в библиотеке и выбранных папках.", false);
                });
                var context = new StudioContextMenu3150();
                context.Items.Add("Подставить источник для новой задачи", null, (sender, args) =>
                {
                    var job = SelectedSongRecognition3170(); if (job == null) return;
                    songRecognitionSource3170.Text = job.SourceUrl;
                    songRecognitionOptions3170 = (job.Options ?? new SongRecognitionOptions3170()).Copy();
                    songRecognitionEngine3171.SelectedIndex = songRecognitionOptions3170.AnalysisEngine == SongRecognitionEngines3171.BasicPitch ? 1 : 0;
                    UpdateSongRecognitionGuide3171();
                    songRecognitionSource3170.Focus();
                });
                context.Items.Add(DiagnosticHubCaption3174 + "…", null, async (sender, args) => await OpenDiagnosticsAsync());
                songRecognitionJobs3170.ContextMenuStrip = context;
                songRecognitionJobs3170.Disposed += (sender, args) => context.Dispose();
                songRecognitionPreview3170.Click += async (sender, args) =>
                {
                    // Audio acknowledgements have their own owner and busy state.
                    // Waiting for Pause/Resume must not disable queue commands.
                    if (IsSelectedSongRecognitionPreview3172())
                    { await ToggleSongRecognitionPreview3172Async(); return; }
                    bool explicitStop = songRecognitionPreview3170.Text == SongRecognitionStopAndListen3170;
                    await RunSongRecognitionPreviewRequest3172Async(explicitStop);
                };
                songRecognitionStopPreview3170.Click += async (sender, args) =>
                { studioShortcutOrder3123.RecordStop(); await StopSongRecognitionPreview3170Async(); };
                songRecognitionPreviewMode3170.SelectedIndexChanged += (sender, args) => RefreshSongRecognitionActions3170();
                songRecognitionVolume3170.ValueChanged += (sender, args) =>
                {
                    UpdateSongRecognitionVolumeLabel3170();
                    if (previewVolume.Value != songRecognitionVolume3170.Value) previewVolume.Value = songRecognitionVolume3170.Value;
                    if (songRecognitionPreviewSession3170 != null) songRecognitionPreviewSession3170.Volume = songRecognitionVolume3170.Value / 100f;
                };
                previewVolume.ValueChanged += (sender, args) =>
                {
                    if (!songRecognitionVolume3170.IsDisposed && songRecognitionVolume3170.Value != previewVolume.Value)
                        songRecognitionVolume3170.Value = previewVolume.Value;
                };
                songRecognitionSeek3170.SeekPreviewChanged += (sender, args) => UpdateSongRecognitionPreviewClock3170();
                songRecognitionSeek3170.SeekRequested += async (sender, args) => await SeekSongRecognitionPreview3170Async();
                songRecognitionOpen3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(OpenSongRecognitionInStudio3170Async);
                songRecognitionLibrary3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(SaveSongRecognitionToLibrary3170Async);
                songRecognitionExport3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(ExportSongRecognitionMidi3170Async);
                songRecognitionInstall3170.Click += async (sender, args) => await RunSongRecognitionCommand3170Async(async () =>
                {
                    if (!SongRecognitionNeedsPrerequisite3170() || songRecognitionQueue3170 == null) return;
                    SetSongRecognitionStatus3170("Подготовка компонента Windows. Подтвердите установку в системном окне, если оно появится.", false);
                    await songRecognitionQueue3170.InstallPrerequisiteAsync(lifetimeCancellation.Token);
                    if (!isClosing && !IsDisposed) SetSongRecognitionStatus3170("Компонент установлен. Выберите задачу и нажмите «Повторить».", false);
                });
                songRecognitionJobs3170.ClientSizeChanged += (sender, args) => ArrangeSongRecognitionColumns3170();
                songRecognitionTimer3170.Tick += (sender, args) =>
                {
                    if (isClosing || IsDisposed) return;
                    songRecognitionQueue3170?.SetPlaybackBusy(IsAnythingPlaying());
                    if (tabControl1.SelectedTab != songRecognitionPage3170 || WindowState == FormWindowState.Minimized) return;
                    RefreshSongRecognitionActions3170(); UpdateSongRecognitionPreviewClock3170();
                    foreach (ListViewItem item in songRecognitionJobs3170.Items)
                    {
                        var job = item.Tag as SongRecognitionJob3170;
                        if (job != null) SetSongRecognitionCell3170(item, 3, SongRecognitionElapsed3170(job.Elapsed));
                    }
                };
                toolTip1.SetToolTip(songRecognitionPaused3170, "Не запускать следующие задачи. Уже запущенная обработка продолжит выполняться.");
                toolTip1.SetToolTip(songRecognitionPreview3170, "Прослушать выбранный MIDI. Текущий анализ продолжается; следующие задачи запустятся после проигрывания. «Остановить и слушать» переключает только звук.");
                toolTip1.SetToolTip(settings, "Выбрать фрагмент и настроить удаление тихих новых атак в конце записи. Параметры применяются к новым задачам.");
                toolTip1.SetToolTip(songRecognitionPreviewMode3170, "Выбор меняет только прослушивание. В студии и библиотеке используется клавиатурная партия; исходный MIDI сохраняется отдельно.");
                toolTip1.SetToolTip(songRecognitionVolume3170, "Громкость звука на этом компьютере. Стрелки: 5%, Page Up / Page Down: 10%, Home / End: 0% / 100%.");
                toolTip1.SetToolTip(songRecognitionOpen3170, "Открыть клавиатурную партию в исходном темпе. Текущая работа сначала сохраняется в черновик.");
                toolTip1.SetToolTip(songRecognitionLibrary3170, "Сохранить клавиатурную партию в библиотеку без замены открытой композиции.");
                toolTip1.SetToolTip(songRecognitionExport3170, "Сохранить исходный распознанный MIDI в выбранный файл.");
                toolTip1.SetToolTip(songRecognitionInstall3170, "Установить официальный компонент Microsoft Visual C++ для распознавания. Windows может запросить разрешение администратора.");
                toolTip1.SetToolTip(songRecognitionEngine3171, "Оба режима бесплатны и работают на этом компьютере. При первом запуске загрузится выбранный модуль; для YouTube отдельно загрузятся компоненты получения аудио.");
                UpdateSongRecognitionGuide3171();
                SongRecognitionPageTrace3170?.Invoke("before_theme");
                StudioTheme.Apply(root); StudioTheme.Primary(songRecognitionStart3170); StudioTheme.Primary(songRecognitionOpen3170);
                StudioTheme.Stop(songRecognitionStopPreview3170);
                SongRecognitionPageTrace3170?.Invoke("after_theme_before_attach");
                root.ResumeLayout(false); suspendedRoot = null;
                songRecognitionPage3170.Controls.Add(root);
                SongRecognitionPageTrace3170?.Invoke("after_attach_before_bounded_layout");
                RegisterBoundedPage3122(songRecognitionPage3170, root, scale =>
                {
                    SongRecognitionPageTrace3170?.Invoke("minimum_before_rows");
                    int width = Math.Max(1, root.ClientSize.Width);
                    int introHeight = TextRenderer.MeasureText(intro.Text, intro.Font, new Size(width, int.MaxValue),
                        TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height + StudioVisuals312.Scale(10, scale);
                    SetAbsoluteRowHeight3130(root, 0, introHeight);
                    SongRecognitionPageTrace3170?.Invoke("minimum_after_intro");
                    SetAbsoluteRowHeight3130(root, 1, Math.Max(songRecognitionSource3170.PreferredHeight + 10, StudioVisuals312.Scale(34, scale)));
                    SongRecognitionPageTrace3170?.Invoke("minimum_after_source");
                    SetAbsoluteRowHeight3130(root, 5, Math.Max(songRecognitionDetail3170.Font.Height * 3 + 16, StudioVisuals312.Scale(68, scale)));
                    SongRecognitionPageTrace3170?.Invoke("minimum_after_detail");
                    SetAbsoluteRowHeight3130(root, 7, StudioVisuals312.Scale(28, scale));
                    SongRecognitionPageTrace3170?.Invoke("minimum_after_seek");
                    SetAbsoluteRowHeight3130(root, 9, Math.Max(songRecognitionStatus3170.Font.Height * 2 + 10, StudioVisuals312.Scale(48, scale)));
                    SongRecognitionPageTrace3170?.Invoke("minimum_after_status");
                    seekRow.ColumnStyles[1].Width = Math.Max(StudioVisuals312.Scale(126, scale), TextRenderer.MeasureText("00:00:00 / 00:00:00", songRecognitionClock3170.Font).Width + 8);
                    SongRecognitionPageTrace3170?.Invoke("minimum_before_columns");
                    ArrangeSongRecognitionColumns3170();
                    SongRecognitionPageTrace3170?.Invoke("minimum_after_columns");
                    return FixedRows3122(root) + StudioVisuals312.Scale(130, scale);
                }, intro);
                SongRecognitionPageTrace3170?.Invoke("after_bounded_layout");
                RefreshSongRecognitionActions3170();
                songRecognitionTimer3170.Start();
                SongRecognitionPageTrace3170?.Invoke("before_queue_initialize");
                songRecognitionInitializeTask3170 = InitializeSongRecognitionQueue3170Async();
                SongRecognitionPageTrace3170?.Invoke("after_queue_initialize");
            }
            finally
            {
                suspendedRoot?.ResumeLayout(false);
                SongRecognitionPageTrace3170?.Invoke("before_page_resume");
                songRecognitionPage3170.ResumeLayout(true);
                SongRecognitionPageTrace3170?.Invoke("after_page_resume");
            }
        }

        private void ChooseSongRecognitionAudio3170()
        {
            using (var dialog = new OpenFileDialog { Title = "Выбрать аудио для распознавания", CheckFileExists = true,
                Filter = "Аудиофайлы|*.wav;*.mp3;*.m4a;*.flac;*.ogg;*.aac;*.wma;*.opus;*.aiff;*.aif;*.webm;*.mp4|Все файлы|*.*" })
                if (dialog.ShowDialog(this) == DialogResult.OK) songRecognitionSource3170.Text = dialog.FileName;
        }

        private void UpdateSongRecognitionGuide3171()
        {
            if (songRecognitionGuide3171 == null || songRecognitionGuide3171.IsDisposed) return;
            bool advanced = songRecognitionOptions3170.AnalysisEngine == SongRecognitionEngines3171.Dettato;
            long? downloadBytes = SongRecognitionDownloadBytes3171(songRecognitionOptions3170.AnalysisEngine);
            string download = downloadBytes.HasValue
                ? " Первая загрузка модуля — около " + Math.Ceiling(downloadBytes.Value / 1000000.0).ToString() + " МБ."
                : " При первом запуске потребуется загрузить модуль.";
            songRecognitionGuide3171.Text = "1. Вставьте ссылку   →   2. Создайте MIDI   →   3. Откройте результат в студии."
                + Environment.NewLine + "Бесплатно, локально. " + (advanced ? "Несколько инструментов; обработка дольше." : "Быстрый черновик одной партии.") + download
                + Environment.NewLine + "Анализируется звук видео YouTube; можно выбрать аудиофайл. До 30 минут за задачу.";
            if (songRecognitionRoot3170 != null && songRecognitionPage3170.Controls.Contains(songRecognitionRoot3170))
                RefreshBoundedPages3122();
        }

        private static long? SongRecognitionDownloadBytes3171(string engine)
        {
            // Read the packaged manifest only: opening the page never installs
            // components, starts a worker or performs a network request.
            string resource = "Pianino.Recognition." + SongRecognitionEngines3171.ManifestFile(engine);
            using (var input = typeof(GraphicalUserInterface).Assembly.GetManifestResourceStream(resource))
            {
                if (input == null || input.Length > 256 * 1024) return null;
                using (var reader = new StreamReader(input, System.Text.Encoding.UTF8))
                {
                    var manifest = new System.Web.Script.Serialization.JavaScriptSerializer { MaxJsonLength = 256 * 1024 }
                        .Deserialize<RecognitionManifest3170>(reader.ReadToEnd());
                    if (manifest == null || manifest.packages == null || manifest.packages.Any(item => item == null || item.bytes <= 0)) return null;
                    return manifest.packages.Sum(item => item.bytes);
                }
            }
        }

        private void UpdateSongRecognitionVolumeLabel3170()
        {
            int value = songRecognitionVolume3170.Value;
            songRecognitionVolumeLabel3170.Text = "Громкость " + value + "%";
            songRecognitionVolumeLabel3170.AccessibleName = "Громкость " + value + " процентов";
            songRecognitionVolume3170.AccessibleDescription = "Громкость " + value
                + " процентов. Стрелки изменяют на 5%, Page Up и Page Down — на 10%, Home — 0%, End — 100%.";
        }

        // The outer action row moves this whole group. Reserve the widest
        // caption once, so changing the percentage never changes row wrapping.
        private sealed class SongRecognitionVolumeGroup3170 : StudioBufferedPanel3163
        {
            private readonly Label caption;
            private readonly TrackBar slider;
            private readonly int logicalWidth;
            private bool arranging;

            internal SongRecognitionVolumeGroup3170(Label caption, TrackBar slider)
            {
                this.caption = caption; this.slider = slider;
                Name = "SongRecognitionVolumeGroup3170"; AutoSize = false; TabStop = false;
                Margin = Padding.Empty; Padding = Padding.Empty; Font = StudioTheme.BodyFont;
                StudioTheme.Secondary(caption);
                float scale = StudioTheme.DpiScale(this);
                int textWidth = TextRenderer.MeasureText("Громкость 100%", caption.Font, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix).Width;
                int captionWidth = Math.Max(112, (int)Math.Ceiling(textWidth / scale) + 8);
                logicalWidth = captionWidth + 6 + 146;
                // StudioActionRow3122 captures logical widths before scaling.
                Width = logicalWidth; Height = 40;
                caption.Margin = slider.Margin = Padding.Empty;
                caption.Anchor = slider.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                caption.Dock = slider.Dock = DockStyle.None;
                caption.TabIndex = 0; slider.TabIndex = 1;
                Controls.Add(caption); Controls.Add(slider);
            }

            private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }

            public override Size GetPreferredSize(Size proposedSize)
            {
                return new Size(Px(logicalWidth), Math.Max(Px(40), caption == null ? 0 : caption.Font.Height + Px(8)));
            }

            protected override void OnLayout(LayoutEventArgs e)
            {
                if (arranging) return;
                if (caption == null || slider == null) { base.OnLayout(e); return; }
                arranging = true;
                try
                {
                    base.OnLayout(e);
                    int sliderWidth = Math.Min(Px(146), Math.Max(1, ClientSize.Width - Px(6) - 1));
                    int captionWidth = Math.Max(1, ClientSize.Width - Px(6) - sliderWidth);
                    Rectangle captionBounds = new Rectangle(0, 0, captionWidth, Math.Max(1, ClientSize.Height));
                    Rectangle sliderBounds = new Rectangle(captionWidth + Px(6), 0, sliderWidth, Math.Max(1, ClientSize.Height));
                    if (caption.Bounds != captionBounds) caption.Bounds = captionBounds;
                    if (slider.Bounds != sliderBounds) slider.Bounds = sliderBounds;
                }
                finally { arranging = false; }
            }
        }

        private void ShowSongRecognitionParameters3170()
        {
            using (var dialog = new SongRecognitionParametersDialog3170(songRecognitionOptions3170))
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                songRecognitionOptions3170 = dialog.SelectedOptions.Copy();
                SetSongRecognitionStatus3170("Параметры новых задач сохранены. Задачи в очереди используют свои прежние параметры.", false);
            }
        }

        private async Task InitializeSongRecognitionQueue3170Async()
        {
            try
            {
                if (songRecognitionQueue3170 == null)
                {
                    songRecognitionQueue3170 = SongRecognitionQueueFactory3170();
                    if (songRecognitionQueue3170 == null) throw new InvalidOperationException("Не удалось создать очередь распознавания.");
                    songRecognitionQueue3170.Changed += SongRecognitionChanged3170;
                }
                songRecognitionQueue3170.SetPlaybackBusy(IsAnythingPlaying());
                await songRecognitionQueue3170.InitializeAsync();
                if (isClosing || IsDisposed) return;
                songRecognitionInitialized3170 = true;
                ApplySongRecognitionSnapshot3170(songRecognitionQueue3170.GetSnapshot());
            }
            catch (Exception error)
            {
                // A failed initialization is not a permanent poisoned Task in
                // this page. In particular, another running instance may release
                // the queue lease before the user retries.
                var failed = songRecognitionQueue3170;
                songRecognitionQueue3170 = null; songRecognitionInitialized3170 = false;
                if (failed != null)
                {
                    failed.Changed -= SongRecognitionChanged3170;
                    try { await failed.StopAsync(); }
                    catch (Exception stopError) { System.Diagnostics.Trace.TraceWarning("Остановка неоткрытой очереди распознавания: " + stopError.Message); }
                    failed.Dispose();
                }
                if (!isClosing && !IsDisposed) SetSongRecognitionStatus3170("Не удалось открыть очередь: " + error.Message, true);
            }
            finally { if (!isClosing && !IsDisposed) RefreshSongRecognitionActions3170(); }
        }

        private void SongRecognitionChanged3170(object sender, EventArgs args)
        {
            if (isClosing || IsDisposed || !IsHandleCreated || Interlocked.Exchange(ref songRecognitionRefreshPending3170, 1) != 0) return;
            try
            {
                BeginInvoke((MethodInvoker)(() =>
                {
                    Interlocked.Exchange(ref songRecognitionRefreshPending3170, 0);
                    if (isClosing || IsDisposed || songRecognitionQueue3170 == null) return;
                    ApplySongRecognitionSnapshot3170(songRecognitionQueue3170.GetSnapshot());
                }));
            }
            catch (InvalidOperationException) { Interlocked.Exchange(ref songRecognitionRefreshPending3170, 0); }
        }

        private async Task RunSongRecognitionCommand3170Async(Func<Task> action)
        {
            if (songRecognitionCommandBusy3170 || isClosing || IsDisposed) return;
            songRecognitionCommandBusy3170 = true; RefreshSongRecognitionActions3170();
            try { songRecognitionCommandTask3170 = ExecuteSongRecognitionCommand3170Async(action); await songRecognitionCommandTask3170; }
            finally { songRecognitionCommandBusy3170 = false; if (!isClosing && !IsDisposed) RefreshSongRecognitionActions3170(); }
        }

        private async Task ExecuteSongRecognitionCommand3170Async(Func<Task> action)
        {
            await Task.Yield();
            try { if (!isClosing && !IsDisposed) await action(); }
            catch (OperationCanceledException) { if (!isClosing && !IsDisposed) SetSongRecognitionStatus3170("Действие отменено. Текущая работа сохранена.", false); }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetSongRecognitionStatus3170(error.Message, true); }
        }

        private async Task EnqueueSongRecognition3170Async()
        {
            string source = songRecognitionSource3170.Text.Trim();
            if (source.Length == 0) { SetSongRecognitionStatus3170("Вставьте ссылку YouTube или выберите аудиофайл.", true); return; }
            var options = songRecognitionOptions3170.Copy();
            if (options.EndSeconds.HasValue && options.EndSeconds.Value <= options.StartSeconds)
            { SetSongRecognitionStatus3170("Конец фрагмента должен быть позже начала.", true); return; }
            if (options.EndSeconds.HasValue && options.EndSeconds.Value - options.StartSeconds > 1800)
            { SetSongRecognitionStatus3170("За одну задачу можно распознать до 30 минут. Уменьшите выбранный фрагмент.", true); return; }
            await songRecognitionInitializeTask3170;
            if (!songRecognitionInitialized3170) await InitializeSongRecognitionQueue3170Async();
            if (!songRecognitionInitialized3170 || isClosing || IsDisposed) return;
            string id = await songRecognitionQueue3170.EnqueueAsync(source, options);
            if (isClosing || IsDisposed) return;
            songRecognitionSelectedId3170 = id;
            if (songRecognitionSource3170.Text.Trim() == source) songRecognitionSource3170.Clear();
            ApplySongRecognitionSnapshot3170(songRecognitionQueue3170.GetSnapshot());
            SetSongRecognitionStatus3170("Задача добавлена. Можно работать в студии. Когда MIDI будет готов, рядом с «YouTube → MIDI» появится отметка.", false);
        }

        internal void ApplySongRecognitionSnapshot3170(SongRecognitionJob3170[] jobs)
        {
            if (songRecognitionJobs3170 == null || isClosing || IsDisposed) return;
            songRecognitionSnapshot3170 = jobs ?? new SongRecognitionJob3170[0];
            songRecognitionUpdating3170 = true; songRecognitionJobs3170.BeginUpdate();
            try
            {
                var remaining = new HashSet<string>(songRecognitionSnapshot3170.Select(job => job.Id), StringComparer.Ordinal);
                for (int i = songRecognitionJobs3170.Items.Count - 1; i >= 0; i--)
                    if (!remaining.Contains(songRecognitionJobs3170.Items[i].Name)) songRecognitionJobs3170.Items.RemoveAt(i);
                foreach (var job in songRecognitionSnapshot3170)
                {
                    ListViewItem item = songRecognitionJobs3170.Items[job.Id];
                    if (item == null)
                    {
                        item = new ListViewItem(new[] { "", "", "", "" }) { Name = job.Id };
                        songRecognitionJobs3170.Items.Add(item);
                    }
                    item.Tag = job;
                    SetSongRecognitionCell3170(item, 0, SongRecognitionTitle3170(job));
                    SetSongRecognitionCell3170(item, 1, SongRecognitionStateText3170(job.State));
                    SetSongRecognitionCell3170(item, 2, SongRecognitionStageText3170(job));
                    SetSongRecognitionCell3170(item, 3, SongRecognitionElapsed3170(job.Elapsed));
                    string tooltip = SongRecognitionTitle3170(job) + Environment.NewLine + job.SourceUrl + Environment.NewLine + SongRecognitionStageText3170(job);
                    if (item.ToolTipText != tooltip) item.ToolTipText = tooltip;
                    Color color = job.State == SongRecognitionState3170.Failed ? StudioTheme.Error : StudioTheme.Text;
                    if (item.ForeColor != color) item.ForeColor = color;
                    bool selected = string.Equals(job.Id, songRecognitionSelectedId3170, StringComparison.Ordinal);
                    if (item.Selected != selected) item.Selected = selected;
                }
                if (songRecognitionQueue3170 != null && songRecognitionPaused3170.Checked != songRecognitionQueue3170.Paused)
                    songRecognitionPaused3170.Checked = songRecognitionQueue3170.Paused;
                if (studioNavigation != null && studioNavigation.Length > 8)
                {
                    int ready = songRecognitionSnapshot3170.Count(job => job.State == SongRecognitionState3170.Ready);
                    bool newReady = false;
                    foreach (var job in songRecognitionSnapshot3170.Where(job => job.State == SongRecognitionState3170.Ready))
                        if (songRecognitionKnownReady3170.Add(job.Id)) newReady = true;
                    // The painted dot has no layout size, sound or focus effect.
                    if (newReady && tabControl1.SelectedTab != songRecognitionPage3170) studioNavigation[8].NotificationDot3170 = true;
                    int active = songRecognitionSnapshot3170.Count(job => SongRecognitionCanCancel3170(job.State));
                    string detail = active > 0 ? "Обработка в фоне: " + active + ". Готовых MIDI: " + ready
                        : ready == 0 ? "Создать MIDI из песни YouTube или аудиофайла" : "Готовых MIDI: " + ready + ". Откройте результат в студии.";
                    if (studioNavigation[8].AccessibleDescription != detail)
                    { studioNavigation[8].AccessibleDescription = detail; toolTip1.SetToolTip(studioNavigation[8], detail); }
                }
            }
            finally { songRecognitionJobs3170.EndUpdate(); songRecognitionUpdating3170 = false; }
            RefreshSongRecognitionSelection3170();
        }

        private static void SetSongRecognitionCell3170(ListViewItem item, int column, string value)
        { if (item.SubItems[column].Text != value) item.SubItems[column].Text = value; }

        private void ArrangeSongRecognitionColumns3170()
        {
            if (songRecognitionArrangingColumns3170 || songRecognitionJobs3170 == null
                || songRecognitionJobs3170.IsDisposed || songRecognitionJobs3170.Columns.Count != 4) return;
            songRecognitionArrangingColumns3170 = true;
            try
            {
                // A native column resize can change scrollbar visibility and
                // synchronously raise ClientSizeChanged. Finish this allocation
                // before accounting for the new client width in a bounded pass.
                for (int pass = 0; pass < 3; pass++)
                {
                    int width = Math.Max(1, songRecognitionJobs3170.ClientSize.Width - 1);
                    float scale = StudioTheme.DpiScale(songRecognitionJobs3170);
                    int state = Math.Min(width / 4, Math.Max(StudioVisuals312.Scale(112, scale), TextRenderer.MeasureText("Распознавание", songRecognitionJobs3170.Font).Width + 16));
                    int elapsed = Math.Min(width / 5, Math.Max(TextRenderer.MeasureText("Прошло", StudioTheme.StrongFont).Width + 16,
                        Math.Max(StudioVisuals312.Scale(72, scale), TextRenderer.MeasureText("00:00:00", songRecognitionJobs3170.Font).Width + 12)));
                    int title = Math.Max(1, (width - state - elapsed) / 2);
                    int[] widths = { title, state, Math.Max(1, width - title - state - elapsed), elapsed };
                    // Shrink first so partial updates cannot temporarily grow
                    // the total width beyond both the old and final allocations.
                    for (int i = 0; i < widths.Length; i++)
                        if (songRecognitionJobs3170.Columns[i].Width > widths[i]) songRecognitionJobs3170.Columns[i].Width = widths[i];
                    for (int i = 0; i < widths.Length; i++)
                        if (songRecognitionJobs3170.Columns[i].Width != widths[i]) songRecognitionJobs3170.Columns[i].Width = widths[i];
                    if (width == Math.Max(1, songRecognitionJobs3170.ClientSize.Width - 1)) break;
                }
            }
            finally { songRecognitionArrangingColumns3170 = false; }
        }

        private SongRecognitionJob3170 SelectedSongRecognition3170()
        { return songRecognitionSnapshot3170.FirstOrDefault(job => string.Equals(job.Id, songRecognitionSelectedId3170, StringComparison.Ordinal)); }

        private bool SongRecognitionNeedsPrerequisite3170()
        { var job = SelectedSongRecognition3170(); return job != null && job.State == SongRecognitionState3170.Failed && job.ErrorCode == "vc_runtime_missing"; }

        private void RefreshSongRecognitionSelection3170()
        {
            var job = SelectedSongRecognition3170();
            string detail;
            if (job == null) detail = songRecognitionSnapshot3170.Length == 0
                ? "Вставьте ссылку сверху и нажмите «Создать MIDI»." + Environment.NewLine
                    + "Можно работать в студии, пока идёт обработка. Готовые файлы сохранятся здесь."
                : "Выберите задачу, чтобы увидеть ход обработки или открыть готовый MIDI в студии.";
            else
            {
                detail = SongRecognitionTitle3170(job) + " · " + SongRecognitionStateText3170(job.State);
                if (job.State == SongRecognitionState3170.Ready)
                    detail += " · " + job.NoteCount + " нот · " + FormatPreviewTime(job.DurationSeconds * 1000)
                        + Environment.NewLine + (job.MelodicNoteCount == 0
                            ? "Найдены только ударные. Нажмите «Сохранить MIDI…», чтобы сохранить файл с ударной партией."
                            : "Нажмите «Открыть в студии», чтобы работать с MIDI. Также можно прослушать и сохранить файл."
                                + Environment.NewLine + "Для игры используется партия без педали. Исходный MIDI доступен отдельно; темп 100%.");
                else if (job.State == SongRecognitionState3170.NoNotes)
                    detail += Environment.NewLine + "Ноты не найдены. Попробуйте другой фрагмент или более отчётливую инструментальную запись.";
                else detail += Environment.NewLine + SongRecognitionStageText3170(job);
                if (job.State == SongRecognitionState3170.Ready && job.UsesPianoProjection)
                    detail += Environment.NewLine + "Для студии и прослушивания создана общая партия для пианино. Все инструменты доступны через «Сохранить MIDI…».";
                if (!string.IsNullOrWhiteSpace(job.Error)) detail += Environment.NewLine + job.Error;
                if (job.Warnings != null && job.Warnings.Length > 0) detail += Environment.NewLine + string.Join(Environment.NewLine, job.Warnings);
                detail += Environment.NewLine + "Источник: " + job.SourceUrl;
            }
            if (songRecognitionDetail3170.Text != detail) songRecognitionDetail3170.Text = detail;
            RefreshSongRecognitionActions3170();
        }

        private void RefreshSongRecognitionActions3170()
        {
            if (songRecognitionStart3170 == null || IsDisposed) return;
            var job = SelectedSongRecognition3170();
            bool available = !isClosing && !songRecognitionCommandBusy3170;
            bool ready = job != null && job.State == SongRecognitionState3170.Ready;
            bool melodic = ready && job.MelodicNoteCount != 0;
            bool projection = ready && job.UsesPianoProjection;
            if (projection && songRecognitionPreviewMode3170.SelectedIndex != 0) songRecognitionPreviewMode3170.SelectedIndex = 0;
            bool ownPreview = IsSongRecognitionPreviewActive3170;
            bool samePreview = IsSelectedSongRecognitionPreview3172();
            var transport = SongRecognitionPreviewTransport3172;
            songRecognitionStart3170.Enabled = available && !string.IsNullOrWhiteSpace(songRecognitionSource3170.Text);
            songRecognitionEngine3171.Enabled = available;
            songRecognitionPaused3170.Enabled = !isClosing && songRecognitionInitialized3170;
            songRecognitionCancel3170.Enabled = available && job != null && SongRecognitionCanCancel3170(job.State);
            songRecognitionRetry3170.Enabled = available && job != null && SongRecognitionCanRetry3170(job.State);
            songRecognitionRemove3170.Enabled = available && job != null && !SongRecognitionCanCancel3170(job.State);
            songRecognitionPreview3170.Text = songRecognitionPreviewRequestBusy3172 ? IsAnythingPlaying() ? "Остановка…" : "Подготовка…"
                : samePreview ? songRecognitionPreviewCancellation3170.IsCancellationRequested ? "Остановка…"
                : songRecognitionTransportBusy3170 ? songRecognitionTransportAction3172
                : transport == null ? "Подготовка…" : transport.IsPaused ? "Продолжить" : "Пауза"
                : IsAnythingPlaying() && !ownPreview ? SongRecognitionStopAndListen3170 : "Прослушать";
            songRecognitionPreview3170.Enabled = available && melodic && !importBusy && !audioCalibrationPreparing39
                && !songRecognitionPreviewRequestBusy3172 && (!samePreview || transport != null && !songRecognitionTransportBusy3170);
            songRecognitionStopPreview3170.Enabled = !isClosing && (ownPreview || songRecognitionPreviewRequestBusy3172);
            songRecognitionPreviewMode3170.Enabled = available && melodic && !projection;
            songRecognitionOpen3170.Enabled = available && melodic && !IsDocumentBusy();
            songRecognitionLibrary3170.Enabled = available && melodic;
            songRecognitionExport3170.Enabled = available && ready;
            bool needsComponent = SongRecognitionNeedsPrerequisite3170();
            if (songRecognitionInstall3170.Visible != needsComponent) songRecognitionInstall3170.Visible = needsComponent;
            songRecognitionInstall3170.Enabled = available && needsComponent;
            songRecognitionSeek3170.Enabled = !isClosing && transport != null && !songRecognitionTransportBusy3170 && songRecognitionPreviewSession3170.DurationMs > 0;
        }

        private async Task RunSongRecognitionPreviewRequest3172Async(bool explicitStop)
        {
            if (songRecognitionPreviewRequestBusy3172 || isClosing || IsDisposed) return;
            long statusRevision = songRecognitionStatusRevision3172;
            songRecognitionPreviewRequestBusy3172 = true; RefreshSongRecognitionActions3170();
            try
            {
                // The preview switch may await the old device's cleanup. Queue
                // editing/cancellation must stay independent of that audio wait.
                songRecognitionPreviewRequestTask3172 = ExecuteSongRecognitionPreviewRequest3172Async(explicitStop, statusRevision);
                await songRecognitionPreviewRequestTask3172;
            }
            finally
            { songRecognitionPreviewRequestBusy3172 = false; if (!isClosing && !IsDisposed) RefreshSongRecognitionActions3170(); }
        }

        private async Task ExecuteSongRecognitionPreviewRequest3172Async(bool explicitStop, long statusRevision)
        {
            try { await StartSongRecognitionPreview3170Async(explicitStop); }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed && statusRevision == songRecognitionStatusRevision3172)
                    SetSongRecognitionStatus3170("Не удалось прослушать: " + error.Message, true);
            }
        }

        private async Task StartSongRecognitionPreview3170Async(bool explicitStop)
        {
            var job = SelectedSongRecognition3170();
            if (job == null || job.State != SongRecognitionState3170.Ready || job.MelodicNoteCount == 0 || importBusy || audioCalibrationPreparing39) return;
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            bool original = !job.UsesPianoProjection && songRecognitionPreviewMode3170.SelectedIndex == 1;
            if (IsSongRecognitionPreviewActive3170 && job.Id == songRecognitionPreviewJobId3170 && original == songRecognitionPreviewOriginal3170)
            {
                await ToggleSongRecognitionPreview3172Async();
                return;
            }
            if (IsSongRecognitionPreviewActive3170) await StopSongRecognitionPreview3170Async();
            else if (IsAnythingPlaying())
            {
                if (!explicitStop)
                { SetSongRecognitionStatus3170("Сейчас идёт воспроизведение. Нажмите «Остановить и слушать», чтобы перейти к результату.", false); return; }
                Task stopping = StopManagedPlaybackAsync();
                // This switch deliberately stops the previous sound. A later
                // user Stop must still invalidate its pending replacement.
                acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
                await stopping;
            }
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch) || isClosing || IsDisposed || IsDocumentBusy()) return;
            if (songRecognitionQueue3170 != null && !songRecognitionQueue3170.GetSnapshot()
                .Any(current => current.Id == job.Id && current.State == SongRecognitionState3170.Ready)) return;
            string path = original || string.IsNullOrWhiteSpace(job.PianoMidiPath) ? job.SourceMidiPath : job.PianoMidiPath;
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            songRecognitionPreviewCancellation3170 = cancellation;
            NeonSessionStarted3180(cancellation, 8, SongRecognitionTitle3170(job), true, false);
            BeginSongRecognitionTransport3172();
            songRecognitionPreviewJobId3170 = job.Id; songRecognitionPreviewOriginal3170 = original;
            songRecognitionSeek3170.Value = 0; songRecognitionClock3170.Text = "Подготовка…";
            SetSongRecognitionStatus3170("Подготовка прослушивания… Анализ в фоне не прерывается.", false);
            songRecognitionQueue3170?.SetPlaybackBusy(true);
            SetDocumentBusyControls();
            songRecognitionPreviewTask3170 = RunSongRecognitionPreview3170Async(path, original, SongRecognitionTitle3170(job), cancellation);
            // Starting does not await the whole song. Stop and transport remain
            // available, and the managed task is awaited by shutdown.
            RefreshSongRecognitionActions3170();
        }

        private static PreparedSongDocument PrepareSongRecognitionPreview3170(string path, bool original, CancellationToken token)
        {
            PreparedSongDocument prepared = PlaylistDocumentImporter.Prepare(path, token, true);
            if (original)
            {
                double duration = prepared.Document.MusicWorkspace == null ? prepared.Document.DurationMs : prepared.Document.MusicWorkspace.SourceDurationMs;
                prepared.LocalPreviewTimeline = MusicWorkspaceService.BuildPreviewTimeline(prepared.Document, MusicPreviewMode.Original, 0, Math.Max(1, duration), null, token);
            }
            token.ThrowIfCancellationRequested(); return prepared;
        }

        private async Task RunSongRecognitionPreview3170Async(string path, bool original, string title, CancellationTokenSource cancellation)
        {
            ILocalPreviewSession session = null;
            long statusRevision = songRecognitionStatusRevision3172;
            string completion = "Прослушивание завершено. Результат и текущая композиция сохранены.";
            bool failed = false, finishedNormally = false;
            try
            {
                await Task.Yield(); cancellation.Token.ThrowIfCancellationRequested();
                PreparedSongDocument prepared = await Task.Run(() => PrepareSongRecognitionPreview3170(path, original, cancellation.Token), cancellation.Token);
                cancellation.Token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed) throw new OperationCanceledException(cancellation.Token);
                session = PreviewSessionFactory();
                if (session == null) throw new InvalidOperationException("Не удалось создать звуковой предпросмотр.");
                session.Volume = (float)songRecognitionVolume3170.Value / 100f;
                songRecognitionPreviewSession3170 = session;
                if (statusRevision == songRecognitionStatusRevision3172)
                {
                    SetSongRecognitionStatus3170("Прослушивание: " + title + ". Клавиши в игру не отправляются.", false);
                    statusRevision = songRecognitionStatusRevision3172;
                }
                Task playing = session.PlayAsync(prepared, cancellation.Token);
                RefreshSongRecognitionActions3170();
                await playing; cancellation.Token.ThrowIfCancellationRequested();
                finishedNormally = true;
                if (!isClosing && !IsDisposed)
                { songRecognitionSeek3170.Value = 1000; songRecognitionClock3170.Text = FormatPreviewTime(session.DurationMs) + " / " + FormatPreviewTime(session.DurationMs); }
            }
            catch (OperationCanceledException) { completion = "Прослушивание остановлено."; }
            catch (Exception error) { completion = "Не удалось прослушать: " + error.Message; failed = true; }
            finally
            {
                bool owns = ReferenceEquals(songRecognitionPreviewCancellation3170, cancellation);
                if (owns && session != null) NeonCaptureSessionProgress3180(cancellation, session.PositionMs, PreviewDuration(session));
                try { session?.Dispose(); }
                catch (Exception error) { completion = "Ошибка завершения аудио: " + error.Message; failed = true; }
                if (ReferenceEquals(songRecognitionPreviewSession3170, session)) songRecognitionPreviewSession3170 = null;
                if (owns) { NeonSessionEnded3180(cancellation, finishedNormally && !cancellation.IsCancellationRequested, failed, completion); songRecognitionPreviewCancellation3170 = null; BeginSongRecognitionTransport3172(); }
                cancellation.Dispose();
                if (owns && !isClosing && !IsDisposed)
                {
                    songRecognitionQueue3170?.SetPlaybackBusy(IsAnythingPlaying());
                    SetDocumentBusyControls(); RefreshSongRecognitionActions3170();
                    // A queue action performed while listening owns its newer
                    // message. Finishing this preview must not replace it.
                    if (statusRevision == songRecognitionStatusRevision3172) SetSongRecognitionStatus3170(completion, failed);
                }
            }
        }

        private async Task StopSongRecognitionPreview3170Async()
        {
            var cancellation = songRecognitionPreviewCancellation3170;
            Task running = songRecognitionPreviewTask3170;
            if (cancellation != null)
            {
                BeginSongRecognitionTransport3172(); cancellation.Cancel();
                if (!isClosing && !IsDisposed) RefreshSongRecognitionActions3170();
            }
            if (running != null) await running;
        }

        private bool IsSelectedSongRecognitionPreview3172()
        {
            var job = SelectedSongRecognition3170();
            return IsSongRecognitionPreviewActive3170 && job != null && job.Id == songRecognitionPreviewJobId3170
                && songRecognitionPreviewOriginal3170 == (!job.UsesPianoProjection && songRecognitionPreviewMode3170.SelectedIndex == 1);
        }

        private void BeginSongRecognitionTransport3172()
        { songRecognitionTransportGeneration3172++; songRecognitionTransportBusy3170 = false; songRecognitionTransportAction3172 = null; }

        private Task ToggleSongRecognitionPreview3172Async()
        {
            var transport = SongRecognitionPreviewTransport3172;
            bool paused = transport != null && transport.IsPaused;
            return RunSongRecognitionTransport3172Async(value => paused ? value.ResumeAsync() : value.PauseAsync(),
                paused ? "Продолжаю…" : "Пауза…", "Не удалось изменить прослушивание: ");
        }

        private Task SeekSongRecognitionPreview3170Async()
        {
            var transport = SongRecognitionPreviewTransport3172;
            if (transport == null) return Task.FromResult(0);
            double target = PreviewDuration(transport) * songRecognitionSeek3170.Value / songRecognitionSeek3170.Maximum;
            return RunSongRecognitionTransport3172Async(value => value.SeekAsync(target), "Перемотка…", "Не удалось перейти: ");
        }

        private async Task RunSongRecognitionTransport3172Async(Func<ILocalPreviewTransport, Task> action, string caption, string failure)
        {
            var session = SongRecognitionPreviewTransport3172;
            var owner = songRecognitionPreviewCancellation3170;
            if (session == null || owner == null || songRecognitionTransportBusy3170 || isClosing || IsDisposed) return;
            int generation = ++songRecognitionTransportGeneration3172;
            long statusRevision = songRecognitionStatusRevision3172;
            songRecognitionTransportBusy3170 = true; songRecognitionTransportAction3172 = caption;
            RefreshSongRecognitionActions3170();
            try { await action(session); }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (OwnsSongRecognitionTransport3172(owner, session, generation) && statusRevision == songRecognitionStatusRevision3172)
                    SetSongRecognitionStatus3170(failure + error.Message, true);
            }
            finally
            {
                if (OwnsSongRecognitionTransport3172(owner, session, generation))
                {
                    songRecognitionTransportBusy3170 = false; songRecognitionTransportAction3172 = null;
                    RefreshSongRecognitionActions3170(); UpdateSongRecognitionPreviewClock3170();
                }
            }
        }

        private bool OwnsSongRecognitionTransport3172(CancellationTokenSource owner, ILocalPreviewSession session, int generation)
        { return !isClosing && !IsDisposed && generation == songRecognitionTransportGeneration3172
            && ReferenceEquals(owner, songRecognitionPreviewCancellation3170) && ReferenceEquals(session, songRecognitionPreviewSession3170)
            && !owner.IsCancellationRequested; }

        private void UpdateSongRecognitionPreviewClock3170()
        {
            var session = songRecognitionPreviewSession3170;
            if (session == null || songRecognitionSeek3170 == null || isClosing || IsDisposed) return;
            double duration = Math.Max(0, session.DurationMs), position = Math.Max(0, Math.Min(duration, session.PositionMs));
            if (songRecognitionSeek3170.IsScrubbing) position = duration * songRecognitionSeek3170.Value / songRecognitionSeek3170.Maximum;
            else if (!songRecognitionTransportBusy3170) songRecognitionSeek3170.Value = duration > 0 ? (int)Math.Round(1000 * position / duration) : 0;
            string text = FormatPreviewTime(position) + " / " + FormatPreviewTime(duration);
            if (songRecognitionClock3170.Text != text) songRecognitionClock3170.Text = text;
        }

        private async Task OpenSongRecognitionInStudio3170Async()
        {
            var job = SelectedSongRecognition3170();
            if (job == null || job.State != SongRecognitionState3170.Ready || job.MelodicNoteCount == 0 || IsDocumentBusy()) return;
            string path = string.IsNullOrWhiteSpace(job.PianoMidiPath) ? job.SourceMidiPath : job.PianoMidiPath;
            // Only an explicit Open enters the existing document transaction.
            // Its revision guard and durable draft protect unsaved Studio work;
            // recognition, preview and library writes never use importBusy.
            await RunImportActionAsync(async token =>
            {
                bool hadPrevious = Autoplayer.HasPlayableSong || editorDirty || editorHasError;
                await LoadPreparedSongFileAsync(path, token, true); token.ThrowIfCancellationRequested();
                ForgetManualConversion(); lastLoadedSongTitle = SongRecognitionTitle3170(job);
                currentPlaylistEntryPath = null; SetCurrentPlaylistSource(job.SourceUrl, "MIDI");
                lastSuggestedNormalDelayMs = null; documentGeneration++;
                isLoading = true;
                try { UpdateEverything(); } finally { isLoading = false; }
                RefreshDocumentModeControls(); MainSongMetaLabel.Text = lastLoadedSongTitle;
                Task unused = UpdateMainSongCoverAsync(lastLoadedSongTitle, "");
                QueuePlaylistSessionSave();
                string message = "Открыто: " + lastLoadedSongTitle + ". Темп 100%."
                    + (hadPrevious ? " Предыдущая работа сохранена в черновике." : "");
                SetPlaylistStatus(message, false); SetSongRecognitionStatus3170(message, false);
                tabControl1.SelectedTab = MainTabPage;
                // Present the imported notes on the first Studio frame, even
                // before the periodic overview refresh runs.
                RefreshStudioOverview39();
            }, SetSongRecognitionStatus3170);
        }

        private async Task SaveSongRecognitionToLibrary3170Async()
        {
            var job = SelectedSongRecognition3170();
            if (job == null || job.State != SongRecognitionState3170.Ready || job.MelodicNoteCount == 0) return;
            if (!EnsurePlaylistLibrary()) throw new IOException("Библиотека недоступна: " + playlistLibraryFailure);
            string path = string.IsNullOrWhiteSpace(job.PianoMidiPath) ? job.SourceMidiPath : job.PianoMidiPath;
            var library = playlistLibrary; CancellationToken token = lifetimeCancellation.Token;
            SetSongRecognitionStatus3170("Сохраняю результат в библиотеку…", false);
            PlaylistEntry entry = await Task.Run(() =>
            {
                PreparedSongDocument prepared = PlaylistDocumentImporter.Prepare(path, token, true);
                token.ThrowIfCancellationRequested();
                return library.AddDocument(prepared.Document, SongRecognitionTitle3170(job), job.SourceUrl, "MIDI", null, token);
            }, token);
            if (isClosing || IsDisposed) return;
            RefreshPlaylistSongsList();
            SetSongRecognitionStatus3170("В библиотеке: " + entry.Title + ". Открытая композиция не изменена.", false);
        }

        private async Task ExportSongRecognitionMidi3170Async()
        {
            var job = SelectedSongRecognition3170();
            if (job == null || job.State != SongRecognitionState3170.Ready) return;
            string title = SongRecognitionTitle3170(job);
            foreach (char invalid in Path.GetInvalidFileNameChars()) title = title.Replace(invalid, '_');
            title = title.Trim().TrimEnd('.');
            if (title.Length > 120) title = title.Substring(0, 120);
            if (title.Length == 0) title = "Распознанная композиция";
            using (var dialog = new SaveFileDialog { InitialDirectory = StudioExportLocation3174.DefaultDirectory, Title = "Сохранить исходный распознанный MIDI", Filter = "MIDI-файл|*.mid",
                AddExtension = true, DefaultExt = "mid", FileName = title + ".mid", OverwritePrompt = true })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string destination = Path.GetFullPath(dialog.FileName), source = Path.GetFullPath(job.SourceMidiPath);
                if (string.Equals(destination, source, StringComparison.OrdinalIgnoreCase))
                    throw new IOException("Это исходный файл результата. Выберите другую папку или имя для экспорта.");
                CancellationToken token = lifetimeCancellation.Token;
                await Task.Run(() =>
                {
                    string temporary = destination + "." + Guid.NewGuid().ToString("N") + ".tmp";
                    try
                    {
                        token.ThrowIfCancellationRequested(); File.Copy(source, temporary, false); token.ThrowIfCancellationRequested();
                        if (File.Exists(destination)) File.Replace(temporary, destination, null); else File.Move(temporary, destination);
                    }
                    finally { if (File.Exists(temporary)) File.Delete(temporary); }
                }, token);
                if (!isClosing && !IsDisposed) SetSongRecognitionStatus3170("MIDI сохранён: " + Path.GetFileName(destination) + ".", false);
            }
        }

        private void SetSongRecognitionStatus3170(string text, bool error)
        {
            if (songRecognitionStatus3170 == null || IsDisposed || isClosing) return;
            songRecognitionStatusRevision3172++;
            if (songRecognitionStatus3170.Text != text) songRecognitionStatus3170.Text = text;
            songRecognitionStatus3170.ForeColor = error ? StudioTheme.Error : StudioTheme.Text;
            toolTip1.SetToolTip(songRecognitionStatus3170, text);
        }

        private bool ConfirmSongRecognitionClose3170()
        {
            if (songRecognitionQueue3170 == null || !songRecognitionQueue3170.GetSnapshot().Any(job => SongRecognitionCanCancel3170(job.State))) return true;
            return MessageBox.Show(this, "В очереди есть незавершённые задачи. Закрыть приложение?\n\nГотовые MIDI и очередь сохранятся. После запуска незавершённый этап можно повторить.",
                "Завершить распознавание", MessageBoxButtons.YesNo, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2) == DialogResult.Yes;
        }

        private async Task StopSongRecognition3170Async()
        {
            studioShortcutOrder3123.RecordStop();
            songRecognitionTimer3170.Stop();
            Task stopping = songRecognitionQueue3170 == null ? Task.FromResult(0) : songRecognitionQueue3170.StopAsync();
            await StopSongRecognitionPreview3170Async();
            await songRecognitionPreviewRequestTask3172;
            await songRecognitionInitializeTask3170;
            if (songRecognitionQueue3170 != null)
                songRecognitionQueue3170.Changed -= SongRecognitionChanged3170;
            try { await stopping; }
            catch (IOException error) { System.Diagnostics.Trace.TraceWarning("Сохранение очереди распознавания при закрытии: " + error.Message); }
            catch (InvalidOperationException error) { System.Diagnostics.Trace.TraceWarning("Остановка очереди распознавания при закрытии: " + error.Message); }
            catch (UnauthorizedAccessException error) { System.Diagnostics.Trace.TraceWarning("Доступ к очереди распознавания при закрытии: " + error.Message); }
            await songRecognitionCommandTask3170;
        }

        internal static bool SongRecognitionCanCancel3170(SongRecognitionState3170 state)
        { return state == SongRecognitionState3170.Queued || state == SongRecognitionState3170.Preparing || state == SongRecognitionState3170.Downloading
            || state == SongRecognitionState3170.Recognizing || state == SongRecognitionState3170.Finalizing; }

        internal static bool SongRecognitionCanRetry3170(SongRecognitionState3170 state)
        { return state == SongRecognitionState3170.Failed || state == SongRecognitionState3170.Cancelled
            || state == SongRecognitionState3170.Interrupted || state == SongRecognitionState3170.NoNotes; }

        internal static string SongRecognitionStateText3170(SongRecognitionState3170 state)
        {
            switch (state)
            {
                case SongRecognitionState3170.Queued: return "В очереди";
                case SongRecognitionState3170.Preparing: return "Подготовка";
                case SongRecognitionState3170.Downloading: return "Загрузка аудио";
                case SongRecognitionState3170.Recognizing: return "Распознавание";
                case SongRecognitionState3170.Finalizing: return "Сохранение MIDI";
                case SongRecognitionState3170.Ready: return "Готово";
                case SongRecognitionState3170.NoNotes: return "Ноты не найдены";
                case SongRecognitionState3170.Cancelled: return "Отменено";
                case SongRecognitionState3170.Interrupted: return "Прервано";
                default: return "Ошибка";
            }
        }

        internal static string SongRecognitionStageText3170(SongRecognitionJob3170 job)
        {
            string stage = job.StageText ?? "";
            return job.StageProgressPercent.HasValue && SongRecognitionCanCancel3170(job.State)
                ? stage + " · " + Math.Max(0, Math.Min(100, job.StageProgressPercent.Value)) + "% этапа" : stage;
        }

        private static string SongRecognitionTitle3170(SongRecognitionJob3170 job)
        { return string.IsNullOrWhiteSpace(job.Title) ? string.IsNullOrWhiteSpace(job.SourceUrl) ? "Распознанная композиция" : job.SourceUrl : job.Title; }

        private static string SongRecognitionElapsed3170(TimeSpan elapsed)
        { return FormatPreviewTime(Math.Max(0, elapsed.TotalMilliseconds)); }
    }

    internal sealed class SongRecognitionParametersDialog3170 : Form
    {
        internal SongRecognitionOptions3170 SelectedOptions { get; private set; }

        internal SongRecognitionParametersDialog3170(SongRecognitionOptions3170 options)
        {
            SelectedOptions = (options ?? new SongRecognitionOptions3170()).Copy();
            Text = "Параметры распознавания"; Name = "SongRecognitionParametersDialog3170";
            StartPosition = FormStartPosition.CenterParent; FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = MinimizeBox = ShowInTaskbar = false;
            // One measured owner sets the outer client size. An AutoSize Form
            // around a docked AutoSize table can collapse to a zero client on
            // Mono and can repeatedly resize while fonts/layout are changing.
            AutoScaleMode = AutoScaleMode.None; AutoSize = false;
            Font = StudioTheme.BodyFont;
            float scale = StudioTheme.DpiScale(this);
            Func<int, int> px = value => StudioVisuals312.Scale(value, scale);
            var suppress = new CheckBox { Name = "SongRecognitionSuppressQuietTail3170", AutoSize = true,
                Text = "Убирать тихие атаки в конце", Checked = SelectedOptions.SuppressQuietTailOnsets,
                Margin = new Padding(0, px(10), 0, px(4)),
                AccessibleDescription = "Отключите этот параметр, если нужно сохранить очень тихие ноты в конце записи. Уже начатые ноты и темп не меняются." };
            int width = Math.Max(px(470), TextRenderer.MeasureText(suppress.Text, Font).Width + px(44));
            var root = new StudioBufferedTableLayoutPanel3163 { Name = "SongRecognitionParametersRoot3170",
                Dock = DockStyle.Fill, AutoSize = false,
                Padding = new Padding(px(16)), Margin = Padding.Empty, ColumnCount = 1, RowCount = 6 };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int row = 0; row < root.RowCount; row++) root.RowStyles.Add(new RowStyle(SizeType.Absolute, 40));
            int content = width - root.Padding.Horizontal;
            var intro = new Label { AutoSize = false, Dock = DockStyle.Fill,
                Text = "Фрагмент до 30 минут. Без заданного конца — до конца записи.", Margin = new Padding(0, 0, 0, px(12)) };
            var start = new NumericUpDown { Name = "SongRecognitionStartSeconds3170", Minimum = 0, Maximum = 10800,
                DecimalPlaces = 1, Increment = 1, Value = Math.Min(10800, Math.Max(0, (decimal)SelectedOptions.StartSeconds)),
                Dock = DockStyle.Fill, Margin = new Padding(px(8), 0, 0, px(8)), AccessibleName = "Начало фрагмента в секундах" };
            var endEnabled = new CheckBox { Name = "SongRecognitionEndEnabled3170", Text = "Конец, сек.", AutoSize = true,
                Checked = SelectedOptions.EndSeconds.HasValue, Margin = Padding.Empty };
            var end = new NumericUpDown { Name = "SongRecognitionEndSeconds3170", Minimum = 0, Maximum = 10800,
                DecimalPlaces = 1, Increment = 1, Value = Math.Min(10800, Math.Max(0, (decimal)(SelectedOptions.EndSeconds ?? 60))),
                Enabled = endEnabled.Checked, Dock = DockStyle.Fill, Margin = new Padding(px(8), 0, 0, 0),
                AccessibleName = "Конец фрагмента в секундах" };
            var range = new StudioBufferedTableLayoutPanel3163 { Dock = DockStyle.Fill, AutoSize = false,
                ColumnCount = 2, RowCount = 2, Margin = Padding.Empty };
            range.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            range.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,
                Math.Max(px(120), TextRenderer.MeasureText("10800,0", Font).Width + px(44))));
            range.RowStyles.Add(new RowStyle(SizeType.Absolute, 40)); range.RowStyles.Add(new RowStyle(SizeType.Absolute, 40));
            var startLabel = new Label { Text = "Начало, сек.", AutoSize = false, Margin = Padding.Empty,
                Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft };
            range.Controls.Add(startLabel, 0, 0);
            range.Controls.Add(start, 1, 0); range.Controls.Add(endEnabled, 0, 1); range.Controls.Add(end, 1, 1);
            var hint = new Label { AutoSize = false, Dock = DockStyle.Fill,
                Text = "Отключите, если нужно сохранить очень тихие ноты в конце.", Margin = new Padding(0, 0, 0, px(8)) };
            var error = new Label { Name = "SongRecognitionParametersError3170", AutoSize = false, Dock = DockStyle.Fill,
                Margin = Padding.Empty };
            var apply = new StudioButton { Name = "SongRecognitionParametersApply3170", Text = "Применить", Glyph3150 = StudioIcon3150.Check };
            var cancel = new StudioButton { Name = "SongRecognitionParametersCancel3170", Text = "Отмена", DialogResult = DialogResult.Cancel };
            var actions = new StudioActionRow3122(apply, cancel);
            root.Controls.Add(intro, 0, 0); root.Controls.Add(range, 0, 1); root.Controls.Add(suppress, 0, 2);
            root.Controls.Add(hint, 0, 3); root.Controls.Add(error, 0, 4); root.Controls.Add(actions, 0, 5);
            Controls.Add(root); ClientSize = new Size(width, px(280));
            bool measuring = false;
            Action measure = null;
            endEnabled.CheckedChanged += (sender, args) => end.Enabled = endEnabled.Checked;
            apply.Click += (sender, args) =>
            {
                var selected = SelectedOptions.Copy();
                selected.StartSeconds = (double)start.Value;
                selected.EndSeconds = endEnabled.Checked ? (double?)end.Value : null;
                selected.SuppressQuietTailOnsets = suppress.Checked;
                try { selected.Validate(); }
                catch (ArgumentException invalid) { error.Text = invalid.Message; measure?.Invoke(); return; }
                SelectedOptions = selected; DialogResult = DialogResult.OK; Close();
            };
            cancel.Click += (sender, args) => { DialogResult = DialogResult.Cancel; Close(); };
            var tips = new ToolTip { AutoPopDelay = 12000, InitialDelay = 300, ReshowDelay = 100 };
            tips.SetToolTip(suppress, suppress.AccessibleDescription);
            Disposed += (sender, args) => tips.Dispose();
            AcceptButton = apply; CancelButton = cancel;
            StudioTheme.Apply(this); StudioTheme.Primary(apply); error.ForeColor = StudioTheme.Error;
            measure = () =>
            {
                if (measuring || IsDisposed) return;
                measuring = true; root.SuspendLayout();
                try
                {
                    scale = StudioTheme.DpiScale(this);
                    width = Math.Max(px(470), MeasureParametersText3170(suppress, 0, false).Width + px(44));
                    root.Padding = new Padding(px(16)); content = width - root.Padding.Horizontal;
                    intro.Margin = new Padding(0, 0, 0, px(12));
                    start.Margin = new Padding(px(8), 0, 0, px(8)); end.Margin = new Padding(px(8), 0, 0, 0);
                    suppress.Margin = new Padding(0, px(10), 0, px(4)); hint.Margin = new Padding(0, 0, 0, px(8));
                    suppress.AutoSize = endEnabled.AutoSize = false;
                    suppress.Dock = endEnabled.Dock = DockStyle.Fill;
                    int numberWidth = Math.Max(px(120), MeasureParametersText3170(start, 0, false, "10800,0").Width + px(44));
                    range.ColumnStyles[1].Width = numberWidth;
                    int numberHeight = Math.Max(Math.Max(start.PreferredSize.Height, end.PreferredSize.Height),
                        MeasureParametersText3170(start, 0, false, "10800,0").Height + px(8));
                    int labelWidth = Math.Max(1, content - numberWidth);
                    int firstRow = Math.Max(numberHeight + start.Margin.Vertical,
                        MeasureParametersText3170(startLabel, labelWidth, true).Height + px(8));
                    int secondRow = Math.Max(numberHeight,
                        MeasureParametersText3170(endEnabled, Math.Max(1, labelWidth - px(24)), true).Height + px(8));
                    range.RowStyles[0].Height = firstRow; range.RowStyles[1].Height = secondRow;
                    int[] heights = {
                        MeasureParametersText3170(intro, content, true).Height + px(4) + intro.Margin.Vertical,
                        firstRow + secondRow,
                        Math.Max(px(28), MeasureParametersText3170(suppress, content - px(24), true).Height + px(8)) + suppress.Margin.Vertical,
                        MeasureParametersText3170(hint, content, true).Height + px(4) + hint.Margin.Vertical,
                        Math.Max(error.Font.Height * 2, MeasureParametersText3170(error, content, true).Height) + px(4),
                        actions.GetPreferredSize(new Size(content, 0)).Height
                    };
                    for (int row = 0; row < heights.Length; row++) root.RowStyles[row].Height = heights[row];
                    var desired = new Size(width, root.Padding.Vertical + heights.Sum());
                    MinimumSize = SizeFromClientSize(desired);
                    if (ClientSize != desired) ClientSize = desired;
                }
                finally { root.ResumeLayout(true); measuring = false; }
            };
            measure();
            Shown += (sender, args) => measure();
            FontChanged += (sender, args) => measure();
            if (Environment.OSVersion.Platform == PlatformID.Win32NT) RegisterParametersDpi3170(measure);
        }

        private static Size MeasureParametersText3170(Control control, int width, bool wrap, string text = null)
        {
            var flags = TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine);
            var proposed = width > 0 ? new Size(width, int.MaxValue) : Size.Empty;
            if (control.IsHandleCreated)
                using (Graphics graphics = control.CreateGraphics())
                    return TextRenderer.MeasureText(graphics, text ?? control.Text ?? "", control.Font, proposed, flags);
            return TextRenderer.MeasureText(text ?? control.Text ?? "", control.Font, proposed, flags);
        }

        [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
        private void RegisterParametersDpi3170(Action measure)
        { DpiChanged += (sender, args) => measure(); }
    }

    internal sealed class StudioSongRecognitionList3170 : ListView
    {
        private int hoveredIndex = -1;
        private int headerPaintRight3180;

        internal StudioSongRecognitionList3170()
        {
            DoubleBuffered = true; OwnerDraw = true;
            HeaderStyle = ColumnHeaderStyle.Nonclickable;
        }

        protected override void OnDrawColumnHeader(DrawListViewColumnHeaderEventArgs e)
        {
            e.DrawDefault = false;
            Rectangle bounds = e.Bounds;
            if (e.ColumnIndex == Columns.Count - 1) bounds.Width = Math.Max(bounds.Width, ClientSize.Width - bounds.Left);
            using (var fill = new SolidBrush(StudioTheme.Raised)) e.Graphics.FillRectangle(fill, bounds);
            using (var line = new Pen(StudioTheme.Border))
                e.Graphics.DrawLine(line, bounds.Left, bounds.Bottom - 1, bounds.Right, bounds.Bottom - 1);
            Rectangle text = Rectangle.Inflate(e.Bounds, -8, 0);
            TextRenderer.DrawText(e.Graphics, e.Header.Text, StudioTheme.StrongFont, text, StudioTheme.Text,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine
                | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }

        protected override void WndProc(ref Message message)
        {
            // WinForms reconstructs the native header HFONT before raising
            // DrawColumnHeader. Private in-memory families need not survive
            // that round trip. Paint the existing, owned header notification
            // with our live Font; all native input/column layout stays intact.
            const int wmNotify = 0x004e, nmCustomDraw = -12;
            if (message.Msg == wmNotify && message.LParam != IntPtr.Zero && OwnerDraw
                && View == View.Details && IsHandleCreated
                && Environment.OSVersion.Platform == PlatformID.Win32NT)
            {
                var notification = (HeaderNotification3180)Marshal.PtrToStructure(message.LParam, typeof(HeaderNotification3180));
                if (notification.Code == nmCustomDraw && notification.Window != IntPtr.Zero
                    && notification.Window == HeaderSendMessage3180(Handle, 0x101f, IntPtr.Zero, IntPtr.Zero))
                {
                    var draw = (HeaderCustomDraw3180)Marshal.PtrToStructure(message.LParam, typeof(HeaderCustomDraw3180));
                    if (draw.DeviceContext != IntPtr.Zero)
                    {
                        if (draw.Stage == 1) // CDDS_PREPAINT
                        {
                            headerPaintRight3180 = 0;
                            using (Graphics graphics = Graphics.FromHdc(draw.DeviceContext))
                            using (var fill = new SolidBrush(StudioTheme.Raised))
                                graphics.FillRectangle(fill, draw.Bounds.Rectangle);
                            message.Result = new IntPtr(0x20 | 0x10); // item draw and post-paint
                            return;
                        }
                        if (draw.Stage == 0x10001) // CDDS_ITEMPREPAINT
                        {
                            ulong item = draw.Item.ToUInt64();
                            if (item < (ulong)Columns.Count)
                            {
                                Rectangle bounds = draw.Bounds.Rectangle;
                                headerPaintRight3180 = Math.Max(headerPaintRight3180, bounds.Right);
                                using (Graphics graphics = Graphics.FromHdc(draw.DeviceContext))
                                    OnDrawColumnHeader(new DrawListViewColumnHeaderEventArgs(graphics, bounds, (int)item,
                                        Columns[(int)item], (ListViewItemStates)draw.State,
                                        StudioTheme.Text, StudioTheme.Raised, StudioTheme.StrongFont));
                                message.Result = new IntPtr(4); // CDRF_SKIPDEFAULT
                                return;
                            }
                        }
                        if (draw.Stage == 2) // CDDS_POSTPAINT: native trailing space has no column event.
                        {
                            HeaderRectangle3180 client;
                            if (HeaderGetClientRect3180(notification.Window, out client))
                            {
                                Rectangle tail = Rectangle.FromLTRB(Math.Max(client.Left, headerPaintRight3180),
                                    client.Top, client.Right, client.Bottom);
                                if (tail.Width > 0 && tail.Height > 0)
                                    using (Graphics graphics = Graphics.FromHdc(draw.DeviceContext))
                                    {
                                        using (var fill = new SolidBrush(StudioTheme.Raised)) graphics.FillRectangle(fill, tail);
                                        using (var line = new Pen(StudioTheme.Border))
                                            graphics.DrawLine(line, tail.Left, tail.Bottom - 1, tail.Right, tail.Bottom - 1);
                                    }
                            }
                            message.Result = IntPtr.Zero;
                            return;
                        }
                    }
                }
            }
            base.WndProc(ref message);
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct HeaderNotification3180
        { internal IntPtr Window; internal UIntPtr Id; internal int Code; }
        [StructLayout(LayoutKind.Sequential)]
        private struct HeaderRectangle3180
        {
            internal int Left, Top, Right, Bottom;
            internal Rectangle Rectangle { get { return System.Drawing.Rectangle.FromLTRB(Left, Top, Right, Bottom); } }
        }
        [StructLayout(LayoutKind.Sequential)]
        private struct HeaderCustomDraw3180
        {
            internal HeaderNotification3180 Header;
            internal uint Stage;
            internal IntPtr DeviceContext;
            internal HeaderRectangle3180 Bounds;
            internal UIntPtr Item;
            internal uint State;
            internal IntPtr ItemData;
        }
        [DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr HeaderSendMessage3180(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
        [DllImport("user32.dll", EntryPoint = "GetClientRect")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool HeaderGetClientRect3180(IntPtr window, out HeaderRectangle3180 rectangle);

        protected override void OnDrawItem(DrawListViewItemEventArgs e)
        {
            // Details are painted cell by cell, including inactive selection.
            // Native default selection paints a light system background after a
            // result action takes focus and is not part of the Studio theme.
            if (View != View.Details) e.DrawDefault = true;
        }

        protected override void OnDrawSubItem(DrawListViewSubItemEventArgs e)
        {
            bool selected = e.Item.Selected;
            Color background = selected ? DarkUI.Config.Colors.BlueSelection
                : e.ItemIndex == hoveredIndex ? StudioTheme.Raised : StudioTheme.Panel;
            Rectangle bounds = e.Bounds;
            if (e.ColumnIndex == Columns.Count - 1) bounds.Width = Math.Max(bounds.Width, ClientSize.Width - bounds.Left);
            using (var fill = new SolidBrush(background)) e.Graphics.FillRectangle(fill, bounds);
            if (selected && e.ColumnIndex == 0)
                using (var accent = new SolidBrush(StudioTheme.Accent))
                    e.Graphics.FillRectangle(accent, bounds.Left, bounds.Top, Math.Max(2, (int)Math.Round(2 * StudioTheme.DpiScale(this))), bounds.Height);
            Rectangle text = Rectangle.Inflate(e.Bounds, -8, 0);
            TextRenderer.DrawText(e.Graphics, e.SubItem.Text, Font, text,
                e.Item.ForeColor.IsEmpty ? StudioTheme.Text : e.Item.ForeColor,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine
                | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
            if (Focused && selected && e.Item.Focused)
                using (var line = new Pen(StudioTheme.Focus))
                {
                    e.Graphics.DrawLine(line, bounds.Left, bounds.Top, bounds.Right, bounds.Top);
                    e.Graphics.DrawLine(line, bounds.Left, bounds.Bottom - 1, bounds.Right, bounds.Bottom - 1);
                }
        }

        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            ListViewItem item = GetItemAt(e.X, e.Y);
            SetHoveredIndex(item == null ? -1 : item.Index);
        }

        protected override void OnMouseLeave(EventArgs e) { base.OnMouseLeave(e); SetHoveredIndex(-1); }
        protected override void OnItemSelectionChanged(ListViewItemSelectionChangedEventArgs e)
        { base.OnItemSelectionChanged(e); if (e.Item != null) Invalidate(e.Item.Bounds); }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); InvalidateSelectedRows(); }
        protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); InvalidateSelectedRows(); }

        private void SetHoveredIndex(int index)
        {
            if (hoveredIndex == index) return;
            int previous = hoveredIndex; hoveredIndex = index;
            if (previous >= 0 && previous < Items.Count) Invalidate(Items[previous].Bounds);
            if (index >= 0 && index < Items.Count) Invalidate(Items[index].Bounds);
        }

        private void InvalidateSelectedRows()
        { foreach (ListViewItem item in SelectedItems) Invalidate(item.Bounds); }
    }
}
