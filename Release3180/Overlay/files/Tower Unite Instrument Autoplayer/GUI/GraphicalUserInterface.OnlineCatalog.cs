using System;
using System.Collections;
using System.Drawing;
using System.Globalization;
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
        private WebsiteBrowserSession websiteSession;
        private OnlineSequencerWebClient onlineClient;
        private Func<Uri, CancellationToken, Task<string>> websiteHtmlBinding;
        private Func<Uri, CancellationToken, Task<OnlineBrowserSelection>> onlineBrowserFetcher;
        private Func<Uri, CancellationToken, Task<string>> onlineCatalogFetcher;
        private Func<Uri, CancellationToken, Task<byte[]>> onlineSequenceDownloader;
        private Func<bool> onlineCatalogSessionReady;
        private readonly OnlineCatalogPageCache onlineCatalogCache = new OnlineCatalogPageCache();
        private TextBox onlineSearch, onlineUrl;
        private ComboBox onlineSort, onlinePeriod, onlineFilter;
        private ListView onlineSongs;
        private Button onlineSearchButton, onlinePrevious, onlineNext, onlineLoad, onlineUrlLoad, onlineOpenFile;
        private Button onlineCancel, onlineRetry, onlineBrowser, onlineRefresh, onlineAddToPlaylist;
        private Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>> onlinePlaylistImporter;
        private Label onlineStatus, onlinePageLabel, onlineEmpty, onlineUrlHint;
        private CheckBox onlineAppend;
        private int onlinePage = 1;
        private bool onlineHasMore, onlineUpdatingFilters;
        private int onlineColumn = -1;
        private bool onlineDescending;
        private bool onlineHeaderRefreshPending;
        private bool onlineResizingColumns3170;
        private static readonly bool onlineMonoHeaderWorkaround3170 = Type.GetType("Mono.Runtime") != null;
        private int onlineRequestGeneration;
        private Func<Task> onlineRetryAction;
        private Uri onlineRecoveryAddress;
        // Catalog reads have a lifetime separate from the Studio document and local audio.
        private CancellationTokenSource onlineCatalogReadCancellation;
        private Task onlineCatalogReadTask = Task.FromResult(0);
        private bool IsCatalogBrowsingBlocked()
        { return isClosing || importBusy || audioCalibrationPreparing39 || (IsAnythingPlaying() && !IsOnlinePreviewActive); }
        private async Task StopCatalogReadAsync()
        {
            onlineCatalogReadCancellation?.Cancel();
            await onlineCatalogReadTask;
        }

        private void InitializeOnlineCatalog()
        {
            websiteSession = new WebsiteBrowserSession(this) { CanMaintainCache311 = () => !IsDocumentBusy() && !editorPreparationPending };
            onlineClient = new OnlineSequencerWebClient();
            websiteHtmlBinding = websiteSession.FetchHtmlAsync;
            onlineBrowserFetcher = websiteSession.BrowseOnlineSequencerAsync;
            onlineCatalogFetcher = websiteSession.FetchOnlineCatalogAsync;
            onlineSequenceDownloader = websiteSession.DownloadSequenceAsync;
            onlineCatalogSessionReady = () => websiteSession.HasOnlineCatalogSession;
            onlinePlaylistImporter = ImportOnlineCompositionAsync;
            VirtualPianoImporter.BrowserHtmlFetcher = websiteHtmlBinding;
            Disposed += (s, e) =>
            {
                if (VirtualPianoImporter.BrowserHtmlFetcher == websiteHtmlBinding) VirtualPianoImporter.BrowserHtmlFetcher = null;
                onlineCatalogReadCancellation?.Cancel(); websiteSession.Dispose(); onlineClient.Dispose();
            };
            MidiFilesTabPage.Controls.Clear(); MidiFilesTabPage.Text = "Каталог MIDI";
            var grid = new TableLayoutPanel { Name = "OnlineCatalogLayout", Dock = DockStyle.Fill, Padding = new Padding(12), ColumnCount = 1, RowCount = 7 };
            grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int row = 0; row < 7; row++) grid.RowStyles.Add(new RowStyle(row == 2 ? SizeType.Percent : SizeType.AutoSize, row == 2 ? 100 : 0));
            var heading = new Label { Text = "ONLINE SEQUENCER  /  КАТАЛОГ MIDI", AutoSize = true, Dock = DockStyle.Fill,
                Margin = new Padding(3, 0, 3, 10), TextAlign = ContentAlignment.MiddleLeft };
            grid.Controls.Add(heading, 0, 0);

            var filters = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, ColumnCount = 4, RowCount = 2, Margin = Padding.Empty };
            filters.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 34)); filters.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 28));
            filters.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 38)); filters.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            filters.RowStyles.Add(new RowStyle(SizeType.AutoSize)); filters.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineSearch = new DarkUI.Controls.DarkTextBox { Name = "OnlineSearch", Dock = DockStyle.Fill, MaxLength = 200, AccessibleName = "Поиск по названию композиции", Margin = new Padding(3, 7, 3, 3) };
            onlineSearchButton = CatalogButton("Найти", "OnlineSearchButton");
            onlineSort = Choice("Сначала новые", "Популярные", "Больше нот", "Сначала старые", "Самые длинные");
            onlinePeriod = Choice("Сегодня", "За неделю", "За месяц", "За всё время"); onlinePeriod.SelectedIndex = 3;
            onlineFilter = Choice("Избранные сайта", "Авторы с аккаунтом", "Все композиции"); onlineFilter.SelectedIndex = 2;
            onlineSort.AccessibleName = "Порядок композиций"; onlinePeriod.AccessibleName = "Период"; onlineFilter.AccessibleName = "Фильтр авторов";
            filters.Controls.Add(onlineSearch, 0, 0); filters.SetColumnSpan(onlineSearch, 3); filters.Controls.Add(onlineSearchButton, 3, 0);
            filters.Controls.Add(onlineSort, 0, 1); filters.Controls.Add(onlinePeriod, 1, 1); filters.Controls.Add(onlineFilter, 2, 1);
            onlineCancel = CatalogButton("Отмена", "OnlineCancelButton"); onlineCancel.Enabled = false;
            onlineCancel.Click += (s, e) =>
            {
                CancelOnlineCatalogRequest();
            };
            filters.Controls.Add(onlineCancel, 3, 1); grid.Controls.Add(filters, 0, 1);

            var results = new Panel { Dock = DockStyle.Fill, Margin = new Padding(3, 7, 3, 5), MinimumSize = new Size(0, 96) };
            onlineSongs = new CatalogSongListView { Name = "OnlineSongs", Dock = DockStyle.Fill, View = View.Details, FullRowSelect = true,
                HideSelection = false, MultiSelect = false, ShowItemToolTips = true, OwnerDraw = true,
                BorderStyle = BorderStyle.FixedSingle, BackColor = StudioTheme.Input, ForeColor = StudioTheme.Text };
            onlineSongs.Columns.Add("Композиция", 280); onlineSongs.Columns.Add("Автор", 150); onlineSongs.Columns.Add("Длина", 66);
            onlineSongs.Columns.Add("Ноты", 78); onlineSongs.Columns.Add("Прослушивания", 125);
            onlineEmpty = new Label { Name = "OnlineEmptyState", Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleCenter, Padding = new Padding(18),
                Text = "Каталог загружается автоматически\n\nВведите название или выберите фильтры.\nДля просмотра всех композиций оставьте поиск пустым." };
            results.Controls.Add(onlineSongs); results.Controls.Add(onlineEmpty); onlineEmpty.BringToFront(); grid.Controls.Add(results, 0, 2);

            var actions = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, ColumnCount = 6, RowCount = 1, Margin = Padding.Empty };
            actions.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize)); actions.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            actions.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize)); actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            actions.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize)); actions.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            onlinePrevious = CatalogButton("←", "OnlinePrevious"); onlinePrevious.MinimumSize = new Size(44, 32); onlinePrevious.AccessibleName = "Предыдущая страница";
            onlineNext = CatalogButton("→", "OnlineNext"); onlineNext.MinimumSize = new Size(44, 32); onlineNext.AccessibleName = "Следующая страница";
            onlinePageLabel = new Label { Text = "Страница 1", Dock = DockStyle.Fill, AutoSize = true, MinimumSize = new Size(92, 32), TextAlign = ContentAlignment.MiddleCenter };
            onlineAppend = new CheckBox { Text = "Добавить к текущей", Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft, Margin = new Padding(10, 3, 3, 3) };
            onlineLoad = CatalogButton("Открыть в студии", "OnlineLoadButton");
            onlineAddToPlaylist = CatalogButton("В плейлист", "OnlineAddToPlaylist");
            toolTip1.SetToolTip(onlineAddToPlaylist, "Загрузить выбранную композицию в плейлист, сохранив документ студии и его несохранённый текст.");
            actions.Controls.Add(onlinePrevious, 0, 0); actions.Controls.Add(onlinePageLabel, 1, 0); actions.Controls.Add(onlineNext, 2, 0);
            actions.Controls.Add(onlineAppend, 3, 0); actions.Controls.Add(onlineAddToPlaylist, 4, 0); actions.Controls.Add(onlineLoad, 5, 0); grid.Controls.Add(actions, 0, 3);

            var links = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, ColumnCount = 3, RowCount = 1, Margin = Padding.Empty };
            links.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); links.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize)); links.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            onlineUrl = new DarkUI.Controls.DarkTextBox { Name = "OnlineUrl", Dock = DockStyle.Fill, MaxLength = 2048, AccessibleName = "Ссылка на композицию или каталог Online Sequencer", Margin = new Padding(3, 7, 3, 3) };
            onlineUrlLoad = CatalogButton("Загрузить ссылку", "OnlineUrlLoadButton"); onlineOpenFile = CatalogButton("MIDI / .sequence…", "OnlineOpenFileButton");
            links.Controls.Add(onlineUrl, 0, 0); links.Controls.Add(onlineUrlLoad, 1, 0); links.Controls.Add(onlineOpenFile, 2, 0); grid.Controls.Add(links, 0, 4);
            onlineUrlHint = new Label { Name = "OnlineUrlHint", AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(3, 1, 3, 6) };
            grid.Controls.Add(onlineUrlHint, 0, 5);

            var recovery = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, ColumnCount = 1, RowCount = 3, Margin = Padding.Empty };
            recovery.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            recovery.RowStyles.Add(new RowStyle(SizeType.AutoSize)); recovery.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            recovery.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineStatus = new CatalogStatusLabel { Name = "OnlineStatus", AutoSize = true, Dock = DockStyle.Fill, MinimumSize = new Size(0, 36),
                Text = "После загрузки композиция откроется в студии. Для начала игры нажмите «Играть».", Margin = new Padding(3, 3, 3, 3) };
            var recoveryButtons = new FlowLayoutPanel { AutoSize = true, Dock = DockStyle.Fill, WrapContents = true, Margin = Padding.Empty };
            InitializeOnlinePreviewControls(recovery, recoveryButtons);
            onlineRefresh = CatalogButton("Обновить", "OnlineRefreshButton");
            onlineRetry = CatalogButton("Повторить", "OnlineRetryButton"); onlineBrowser = CatalogButton("Через браузер", "OnlineBrowserButton");
            recoveryButtons.Controls.Add(onlineRefresh); recoveryButtons.Controls.Add(onlineRetry); recoveryButtons.Controls.Add(onlineBrowser); recovery.Controls.Add(onlineStatus, 0, 0); recovery.Controls.Add(recoveryButtons, 0, 2);
            grid.Controls.Add(recovery, 0, 6); MidiFilesTabPage.Controls.Add(grid); StudioTheme.Apply(grid); StudioTheme.Primary(onlineLoad);
            heading.Font = StudioTheme.StrongFont; onlineAppend.AutoSize = false;
            onlinePrevious.MinimumSize = onlineNext.MinimumSize = new Size(44, 32);
            onlineEmpty.BackColor = onlineSongs.BackColor = StudioTheme.Input; onlineEmpty.ForeColor = StudioTheme.Muted; onlineSongs.ForeColor = StudioTheme.Text;
            onlineStatus.ForeColor = onlineUrlHint.ForeColor = StudioTheme.Muted;
            toolTip1.SetToolTip(onlineSearch, "Введите название или оставьте поле пустым, чтобы просмотреть каталог.");
            toolTip1.SetToolTip(onlineBrowser, "Обычный сайт Online Sequencer: поиск, проверка доступа и загрузка выбранной композиции в студию.");
            toolTip1.SetToolTip(onlineRetry, "Повторить последний неудавшийся запрос с теми же параметрами.");
            toolTip1.SetToolTip(onlineRefresh, "Загрузить текущую страницу заново. При обычном переходе уже открытые страницы берутся из памяти.");
            Action resizeCatalogLayout = () =>
            {
                int width = Math.Max(120, grid.ClientSize.Width - grid.Padding.Horizontal - 6);
                onlineStatus.MaximumSize = onlineUrlHint.MaximumSize = heading.MaximumSize = new Size(width, 0);
                // A wrapping FlowLayoutPanel otherwise reports the preferred
                // width of every action in one line. Constrain that request to
                // the actual viewport, so the enclosing table cannot push
                // catalog columns and controls outside the visible page.
                recovery.MaximumSize = new Size(width + 6, 0);
                recoveryButtons.MaximumSize = new Size(width, 0);
                ResizeOnlineColumns();
            };
            grid.SizeChanged += (s, e) => resizeCatalogLayout();
            onlineSongs.SizeChanged += (s, e) => ResizeOnlineColumns();
            onlineSongs.VisibleChanged += (s, e) => { if (onlineSongs.Visible) ResizeOnlineColumns(); };
            onlineSongs.DrawColumnHeader += DrawOnlineColumnHeader;
            onlineSongs.DrawItem += (s, e) => { if (onlineSongs.View != View.Details) e.DrawDefault = true; };
            onlineSongs.DrawSubItem += DrawOnlineSubItem;
            onlineSearchButton.Click += async (s, e) => await FindOnlineCatalogAsync();
            onlineSearch.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { e.SuppressKeyPress = true; onlineSearchButton.PerformClick(); } };
            onlinePrevious.Click += async (s, e) => await LoadOnlineCatalogAsync(Math.Max(1, onlinePage - 1));
            onlineNext.Click += async (s, e) => await LoadOnlineCatalogAsync(onlinePage + 1);
            onlineSongs.SelectedIndexChanged += (s, e) =>
            {
                onlineRecoveryAddress = null; onlineRetryAction = null;
                RefreshOnlinePreviewSelection(); SetOnlineBusy(false);
            };
            onlineSongs.DoubleClick += async (s, e) => await LoadOnlineSelectionAsync(); onlineLoad.Click += async (s, e) => await LoadOnlineSelectionAsync();
            onlineAddToPlaylist.Click += async (s, e) => await AddOnlineSelectionToPlaylistAsync();
            onlineUrlLoad.Click += async (s, e) => await ImportOnlineUrlAsync(onlineUrl.Text, null);
            onlineUrl.KeyDown += (s, e) => { if (e.KeyCode == Keys.Enter) { e.SuppressKeyPress = true; onlineUrlLoad.PerformClick(); } };
            onlineUrl.TextChanged += (s, e) => { onlineRecoveryAddress = null; onlineRetryAction = null; UpdateOnlineUrlHint(); SetOnlineBusy(false); };
            onlineOpenFile.Click += OnlineOpenFile;
            onlineRetry.Click += async (s, e) => { var retry = onlineRetryAction; if (retry != null && !IsCatalogBrowsingBlocked() && onlineCatalogReadCancellation == null) await retry(); };
            onlineRefresh.Click += async (s, e) =>
            {
                if (onlinePreviewIssue3130) { await StartOnlinePreviewAsync(); return; }
                var retry = onlineIssue3130 == null ? null : onlineRetryAction;
                if (retry != null && !IsCatalogBrowsingBlocked() && onlineCatalogReadCancellation == null) await retry();
                else if (onlineViewMode == 2) await ShowLocalOnlineSongsAsync();
                else await LoadOnlineCatalogWithPolicyAsync(CurrentOnlineQuery(onlinePage), true);
            };
            onlineBrowser.Click += async (s, e) => await BrowseOnlineAddressAsync(OnlineBrowserAddress());
            onlineSongs.ColumnClick += (s, e) =>
            {
                onlineDescending = onlineColumn == e.Column && !onlineDescending; onlineColumn = e.Column;
                onlineSongs.ListViewItemSorter = new OnlineColumnComparer(e.Column, onlineDescending); onlineSongs.Sort();
                UpdateOnlineSortScope();
            };
            onlineSearch.TextChanged += (s, e) => InvalidateOnlinePagination();
            onlineSort.SelectedIndexChanged += (s, e) => InvalidateOnlinePagination(); onlinePeriod.SelectedIndexChanged += (s, e) => InvalidateOnlinePagination();
            onlineFilter.SelectedIndexChanged += (s, e) => InvalidateOnlinePagination();
            InitializeCatalogPersistence(recoveryButtons);
            resizeCatalogLayout();
            InitializeCatalogAutomation();
            UpdateOnlineUrlHint(); SetOnlineBusy(false);
            InitializeOnlineCatalog39Views(grid);
        }

        private static Button CatalogButton(string text, string name)
        { return new StudioButton { Name = name, Text = text, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Dock = DockStyle.Fill, MinimumSize = new Size(72, StudioTheme.ButtonHeight) }; }
        private static ComboBox Choice(params string[] labels)
        {
            var choice = new StudioComboBox { Dock = DockStyle.Fill, DropDownStyle = ComboBoxStyle.DropDownList, Margin = new Padding(3, 5, 3, 5) };
            choice.Items.AddRange(labels); choice.SelectedIndex = 0; return choice;
        }
        private void UpdateOnlineUrlHint()
        {
            Uri uri; bool catalog;
            bool valid = OnlineSequencerCatalog.TryReadAddress(onlineUrl.Text, out uri, out catalog);
            onlineUrlLoad.Text = valid && catalog ? "Открыть каталог" : "Загрузить ссылку";
            onlineUrlHint.Text = string.IsNullOrWhiteSpace(onlineUrl.Text)
                ? "Ссылка на композицию: например, https://onlinesequencer.net/123456. Можно вставить и ссылку на каталог."
                : valid ? (catalog ? "Это ссылка на каталог: откроются поиск и фильтры. Для игры выберите композицию."
                    : "Ссылка на композицию готова. После загрузки она откроется в студии.")
                : "Нужна ссылка на onlinesequencer.net с номером композиции или адрес страницы /sequences.";
        }
        private void InvalidateOnlinePagination()
        {
            if (onlineUpdatingFilters) return;
            SetOnlineEmptyAction3130(null, null);
            if (onlineViewMode == 2) { onlineRequestGeneration++; _ = ShowLocalOnlineSongsAsync(); return; }
            CancelOnlinePrefetch(); onlinePendingRestore = null;
            onlineRequestGeneration++; onlinePage = 1; onlineHasMore = false; onlineRetryAction = null; onlineRecoveryAddress = null;
            onlinePrevious.Enabled = onlineNext.Enabled = false; onlinePageLabel.Text = "Новый поиск";
            SetOnlineStatus(onlineAutomaticEnabled ? "Обновляю результаты по новым условиям…" : "Условия изменены. Нажмите «Найти».", false); SetOnlineBusy(false);
            QueueAutomaticCatalogSearch(true);
        }
        private void SetOnlineStatus(string text, bool error)
        {
            if (IsDisposed || isClosing || onlineStatus == null) return;
            text = text ?? "";
            if (error) text += " · код " + QueueOperationErrorReport("Каталог", text);
            onlineFullStatus = text ?? "";
            onlinePreviewIssue3130 = error && (text.IndexOf("Не удалось прослуш", StringComparison.OrdinalIgnoreCase) >= 0
                || text.IndexOf("Не удалось изменить прослушивание", StringComparison.OrdinalIgnoreCase) >= 0);
            var issue = error ? UserFacingIssue3130.Describe("catalog", onlineFullStatus) : null;
            bool issueLayoutChanged = (onlineIssue3130 == null) != (issue == null)
                || (onlineIssue3130?.Actions ?? UserFacingIssueActions3130.None) != (issue?.Actions ?? UserFacingIssueActions3130.None);
            onlineIssue3130 = issue;
            onlineStatus.Text = issue?.DisplayText ?? text; onlineStatus.ForeColor = error ? StudioTheme.Error : StudioTheme.Muted;
            toolTip1.SetToolTip(onlineStatus, issue == null ? text : issue.DisplayText + "\nПолное сообщение — «Подробнее».");
            ApplyOnlineIssuePresentation3130();
            if (issueLayoutChanged) ArrangeCatalogViewport312();
            if (error && onlineSongs.Items.Count == 0) ShowOnlineEmpty(issue.Summary + "\n\nВыберите подходящее действие под сообщением.\nПолная причина и код доступны в «Подробнее».");
            else if (text.Contains("отменена") && onlineSongs.Items.Count == 0)
                ShowOnlineEmpty("Загрузка отменена\n\nНажмите «Найти» для нового запроса\nили откройте представление «Сайт».");
        }
        private void SetOnlineBusy(bool busy)
        {
            if (IsDisposed || onlineSearchButton == null) return;
            if (onlineSiteHost != null) CompleteOnlineSiteRequest39();
            bool documentBusy = IsDocumentBusy();
            bool browsingBlocked = IsCatalogBrowsingBlocked();
            bool reading = onlineCatalogReadCancellation != null;
            // Search stays editable while a previous page is cancelling. It never changes the captured audio item.
            bool canSearch = !browsingBlocked;
            onlineSearchButton.Enabled = onlineSort.Enabled = onlinePeriod.Enabled = onlineFilter.Enabled = onlineSearch.Enabled = canSearch;
            onlineSongs.Enabled = !browsingBlocked;
            onlineOpenFile.Enabled = onlineUrl.Enabled = onlineAppend.Enabled = !documentBusy;
            Uri uri; bool catalog;
            onlineUrlLoad.Enabled = !documentBusy && OnlineSequencerCatalog.TryReadAddress(onlineUrl.Text, out uri, out catalog);
            onlinePrevious.Enabled = !browsingBlocked && !reading && onlinePage > 1;
            onlineNext.Enabled = !browsingBlocked && !reading && onlineHasMore && onlinePage < OnlineSequencerCatalog.MaximumPage;
            onlineLoad.Enabled = !documentBusy && onlineSongs.SelectedItems.Count == 1;
            onlineAddToPlaylist.Enabled = !browsingBlocked && !reading && onlineSongs.SelectedItems.Count > 0;
            if (onlineViewMode == 2) { onlinePrevious.Enabled = onlineNext.Enabled = false; }
            onlineBrowser.Enabled = !browsingBlocked; onlineRetry.Enabled = !browsingBlocked && !reading && onlineRetryAction != null;
            onlineRefresh.Enabled = !browsingBlocked && !reading && (!onlinePreviewIssue3130 || onlineSongs.SelectedItems.Count == 1);
            SetOnlinePreviewTransportAvailability();
            if (onlineSongRefresh != null) onlineSongRefresh.Enabled = !documentBusy && onlineSongs.SelectedItems.Count == 1;
            if (onlinePreviewSourceMode != null) onlinePreviewSourceMode.Enabled = !documentBusy;
            if (onlineWorkspaceButton != null) onlineWorkspaceButton.Enabled = !documentBusy && onlineSongs.SelectedItems.Count == 1;
            if (onlineMetadataRefresh != null) onlineMetadataRefresh.Enabled = !isClosing && onlineMetadataCancellation == null && onlineSongs.SelectedItems.Count > 0;
            if (onlineQueueAddButton != null) onlineQueueAddButton.Enabled = !isClosing && onlineSongs.SelectedItems.Count > 0;
            onlinePreviewStop.Enabled = !isClosing && IsOnlinePreviewActive;
            onlineCancel.Enabled = !isClosing && (reading || onlineAutomaticPending || importCancellation != null || IsOnlinePreviewActive || onlineSiteCancellation != null || onlineMetadataCancellation != null);
            RefreshOnlineConvenienceAvailability3130();
            ResumePendingOnlineSearch3123();
        }
        private void UpdateOnlineSortScope()
        {
            if (onlineSongs == null) return;
            string[] captions = { "Композиция", "Автор", "Длина", "Ноты", "Прослушивания" };
            for (int i = 0; i < captions.Length && i < onlineSongs.Columns.Count; i++)
                onlineSongs.Columns[i].Text = captions[i] + (onlineColumn == i ? (onlineDescending ? " ↓" : " ↑") : "");
            if (onlineSortScope39 != null) onlineSortScope39.Text = onlineColumn >= 0
                ? "Сортировка загруженных результатов " + (onlineDescending ? "↓" : "↑")
                : onlineViewMode == 2 ? "Порядок сохранённых композиций" : "Порядок всего каталога";
        }
        private bool IsOnlineCurrent(int generation) { return generation == onlineRequestGeneration && !isClosing && !IsDisposed; }
        private async Task RunOnlineOperationAsync(Uri address, Func<CancellationToken, int, Task> action, Func<Task> retry, bool readOnly = false)
        {
            if (readOnly ? IsCatalogBrowsingBlocked() || onlineCatalogReadCancellation != null : IsDocumentBusy()) return;
            CancelOnlinePrefetch();
            int generation = ++onlineRequestGeneration; onlineRetryAction = null; onlineRecoveryAddress = null; SetOnlineBusy(true);
            try
            {
                Func<CancellationToken, Task> guardedAction = async token =>
                {
                    try { await action(token, generation); }
                    catch (OperationCanceledException) { throw; }
                    catch (Exception error)
                    {
                        if (IsOnlineCurrent(generation)) { onlineRecoveryAddress = address; onlineRetryAction = OnlineSequencerWebClient.CanRetry(error) ? retry : null; }
                        throw;
                    }
                };
                Action<string, bool> status = (message, error) => { if (IsOnlineCurrent(generation)) SetOnlineStatus(message, error); };
                if (readOnly)
                {
                    var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
                    onlineCatalogReadCancellation = cancellation;
                    SetOnlineBusy(false);
                    onlineCatalogReadTask = ExecuteOnlineReadAsync(guardedAction, status, cancellation);
                    await onlineCatalogReadTask;
                }
                else await RunImportActionAsync(guardedAction, status);
            }
            finally { SetOnlineBusy(false); }
        }
        private async Task ExecuteOnlineReadAsync(Func<CancellationToken, Task> action, Action<string, bool> status,
            CancellationTokenSource cancellation)
        {
            try { await action(cancellation.Token); }
            catch (OperationCanceledException) { if (!isClosing) status("Загрузка отменена. Текущий список и музыка сохранены.", false); }
            catch (Exception error) { if (!isClosing) status("Не удалось обновить каталог. Сохранённые композиции доступны. " + error.Message, true); }
            finally
            {
                if (ReferenceEquals(onlineCatalogReadCancellation, cancellation)) onlineCatalogReadCancellation = null;
                cancellation.Dispose();
                if (!isClosing && !IsDisposed) SetOnlineBusy(false);
            }
        }
        private OnlineSequencerCatalogQuery CurrentOnlineQuery(int page)
        { return new OnlineSequencerCatalogQuery { Search = onlineSearch.Text, Sort = onlineSort.SelectedIndex + 1, Period = onlinePeriod.SelectedIndex + 1, Filter = onlineFilter.SelectedIndex + 1, Page = page }; }
        private Task LoadOnlineCatalogAsync(int page) { return LoadOnlineCatalogRequestAsync(CurrentOnlineQuery(page)); }
        private Task LoadOnlineCatalogRequestAsync(OnlineSequencerCatalogQuery query)
        { return LoadOnlineCatalogWithPolicyAsync(query, false); }
        private Task LoadOnlineCatalogWithPolicyAsync(OnlineSequencerCatalogQuery query, bool forceRefresh)
        { return LoadOnlineCatalogPageAsync(query, forceRefresh, false); }
        private async Task LoadOnlineCatalogPageAsync(OnlineSequencerCatalogQuery query, bool forceRefresh, bool appendPage)
        {
            if (IsCatalogBrowsingBlocked() || onlineCatalogReadCancellation != null) return;
            onlineDebounce.Stop(); onlineSearchRequests3123.Cancel(); CancelOnlinePrefetch();
            query = OnlineSequencerCatalog.ReadCatalogAddress(new Uri(query.Url));
            if (!appendPage) RememberOnlineSearch3130(query);
            Uri address = new Uri(query.Url);
            if (forceRefresh && !appendPage && onlineCachedQueryUrl == query.Url && onlineSongs.Items.Count > 0)
            {
                onlinePendingRestore = new CatalogViewState { QueryUrl = query.Url, FirstPage = query.Page,
                    SelectedId = onlineSongs.SelectedItems.Count == 1 ? ((OnlineSequencerCatalogItem)onlineSongs.SelectedItems[0].Tag).Id : 0,
                    TopId = ((onlineSongs as CatalogSongListView)?.VisibleTopItem3180?.Tag as OnlineSequencerCatalogItem)?.Id ?? 0, Column = onlineColumn, Descending = onlineDescending };
            }
            onlineCatalogLoading = true; onlineAppending = appendPage;
            try
            {
                await RunOnlineOperationAsync(address, async (token, generation) =>
                {
                    OnlineSequencerCatalogPage cached;
                    if (!forceRefresh && onlineCatalogCache.TryGet(query, out cached))
                    {
                        token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                        ApplyOnlineCatalogPage(cached, query); return;
                    }
                    OnlineSequencerCatalogPage diskPage = null; DateTime written = default(DateTime);
                    if (onlineDiskCache != null)
                        await Task.Run(() => onlineDiskCache.TryPage(query, out diskPage, out written), token);
                    token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                    if (!forceRefresh && diskPage != null && DateTime.UtcNow - written < TimeSpan.FromMilliseconds(OnlineCatalogPageCache.LifetimeMilliseconds))
                    {
                        onlineCatalogCache.Store(query, diskPage); ApplyOnlineCatalogPage(diskPage, query);
                        SetOnlineStatus("Страница из локального кэша · " + written.ToLocalTime().ToString("dd.MM HH:mm") + ". «Обновить» получает новые сведения.", false); return;
                    }
                    bool displayedStale = false;
                    bool preserveCurrent = !onlineAppending && onlineCachedQueryUrl == query.Url && onlineSongs.Items.Count > 0;
                    if (diskPage != null && !onlineAppending && !preserveCurrent)
                    {
                        ApplyOnlineCatalogPage(diskPage, query); displayedStale = true;
                        onlinePendingRestore = new CatalogViewState { QueryUrl = query.Url, FirstPage = query.Page,
                            SelectedId = (onlineSongs.SelectedItems.Count == 1 ? onlineSongs.SelectedItems[0].Tag as OnlineSequencerCatalogItem : null)?.Id ?? 0,
                            TopId = ((onlineSongs as CatalogSongListView)?.VisibleTopItem3180?.Tag as OnlineSequencerCatalogItem)?.Id ?? 0, Column = onlineColumn, Descending = onlineDescending };
                    }
                    SetOnlineStatus(displayedStale ? "Показана сохранённая страница. Обновляю список в фоне…" : "Подключение к каталогу…", false);
                    if (onlineSongs.Items.Count == 0) ShowOnlineEmpty("Загружаю каталог…\n\nПоиск, сортировка и фильтры применяются автоматически.");
                    try
                    {
                        var result = await OnlineCatalogLoader.LoadAsync(query,
                            (uri, requestToken) => onlineClient.FetchHtmlAsync(uri.ToString(), requestToken), onlineCatalogFetcher,
                            onlineCatalogSessionReady(), websiteSession.ResetOnlineCatalogSession,
                            message => { if (IsOnlineCurrent(generation)) SetOnlineStatus(message, false); }, token);
                        token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                        onlineCatalogCache.Store(query, result); ApplyOnlineCatalogPage(result, query);
                        await StoreOnlinePageAsync(query, result, token);
                    }
                    catch (OperationCanceledException) { throw; }
                    catch (Exception error)
                    {
                        token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                        if (diskPage == null) throw;
                        if (!preserveCurrent) ApplyOnlineCatalogPage(diskPage, query);
                        onlineRetryAction = () => LoadOnlineCatalogPageAsync(query, true, appendPage); onlineRecoveryAddress = address;
                        SetOnlineStatus("Показана сохранённая страница от " + written.ToLocalTime().ToString("dd.MM.yyyy HH:mm")
                            + ". Обновление не удалось: " + error.Message, true);
                    }
                }, () => LoadOnlineCatalogPageAsync(query, true, appendPage), true);
            }
            finally { onlineCatalogLoading = false; onlineAppending = false; SetOnlineBusy(false); }
        }
        private void SetOnlineQuery(OnlineSequencerCatalogQuery query)
        {
            onlineUpdatingFilters = true;
            try { onlineSearch.Text = query.Search; onlineSort.SelectedIndex = query.Sort - 1; onlinePeriod.SelectedIndex = query.Period - 1; onlineFilter.SelectedIndex = query.Filter - 1; }
            finally { onlineUpdatingFilters = false; }
            RefreshOnlineConvenienceAvailability3130();
        }
        private void ApplyOnlineCatalogPage(OnlineSequencerCatalogPage result, OnlineSequencerCatalogQuery query)
        {
            onlineSongs.BeginUpdate();
            try
            {
                // Header sorting applies only to the current page. A new server
                // query must retain the requested site's ordering.
                if (!onlineAppending)
                {
                    onlineSongs.ListViewItemSorter = null; onlineColumn = -1; onlineDescending = false;
                    onlineSongs.Items.Clear(); onlineVisibleIds.Clear(); onlineFirstPage = result.Page;
                }
                foreach (var song in result.Items)
                {
                    if (!onlineVisibleIds.Add(song.Id)) continue;
                    onlineSongs.Items.Add(new ListViewItem(new[] { song.Title, song.Author,
                        song.HasDuration ? song.Duration : "—", song.HasNotes ? song.Notes.ToString("N0") : "—",
                        song.HasPlays ? song.Plays.ToString("N0") : "—" }) { Tag = song, ToolTipText = song.Title + " — " + song.Author });
                }
                if (onlineAppending && onlineSongs.ListViewItemSorter != null) onlineSongs.Sort();
            }
            finally { onlineSongs.EndUpdate(); }
            onlinePage = result.Page; onlineHasMore = result.HasMore && result.Page < OnlineSequencerCatalog.MaximumPage; onlineCachedQueryUrl = query.Url;
            onlineHasLoaded = true;
            if (!onlineCatalogPresentationDeferred3163) PresentOnlineCatalogPage3163(result, query);
        }
        private void PresentOnlineCatalogPage3163(OnlineSequencerCatalogPage result, OnlineSequencerCatalogQuery query)
        {
            if (onlineViewMode == 0 && onlineSiteHost != null && onlineSiteCancellation == null)
            { onlineSiteHost.Visible = false; onlineNativeBody.BringToFront(); SetOnlineViewNavigation3140(0); }
            SetOnlineQuery(query);
            onlinePageLabel.Text = onlineFirstPage == onlinePage ? "Страница " + onlinePage : "Страницы " + onlineFirstPage + "–" + onlinePage;
            ShowOnlineEmpty("Ничего не найдено\n\nИзмените название, период или фильтр авторов\n— результаты обновятся автоматически.");
            SetOnlineStatus(onlineSongs.Items.Count == 0 ? "По этим условиям ничего не найдено. Измените запрос или фильтры."
                : "Готово · На странице: " + onlineSongs.Items.Count + (string.IsNullOrWhiteSpace(result.LoadMethod) ? "" : " · " + result.LoadMethod)
                    + (result.UnreadableCards > 0 ? ". Не распознано карточек: " + result.UnreadableCards + ". Полный список доступен в виде «Сайт»." : ". Выберите композицию для прослушивания или открытия в Студии."), false);
            ConfigureOnlineEmptyResults3130(query);
            ResizeOnlineColumns(); RestoreOnlineListPosition(); UpdateOnlineSortScope(); UpdateOnlineLocalState(); QueueOnlineViewSave(); ScheduleOnlinePrefetch();
        }
        private void ShowOnlineEmpty(string message)
        { SetOnlineEmptyAction3130(null, null); onlineEmpty.Text = message; onlineEmpty.Visible = onlineSongs.Items.Count == 0; if (onlineEmpty.Visible) onlineEmpty.BringToFront(); }
        private Task LoadOnlineSelectionAsync()
        {
            if (onlineSongs.SelectedItems.Count != 1) return Task.FromResult(0);
            var song = (OnlineSequencerCatalogItem)onlineSongs.SelectedItems[0].Tag; return ImportOnlineUrlAsync(song.Url, song.Title);
        }
        private Task AddOnlineSelectionToPlaylistAsync()
        {
            if (onlineSongs.SelectedItems.Count > 1) return EnqueueOnlineSelectionAsync();
            if (IsCatalogBrowsingBlocked() || onlineCatalogReadCancellation != null || onlineSongs.SelectedItems.Count != 1) return Task.FromResult(0);
            if (!EnsurePlaylistLibrary())
            { SetOnlineStatus("Плейлист недоступен: " + playlistLibraryFailure, true); return Task.FromResult(0); }
            var song = (OnlineSequencerCatalogItem)onlineSongs.SelectedItems[0].Tag;
            string targetCollectionId = ActiveCollectionId;
            Uri address = new Uri(song.Url);
            return RunOnlineOperationAsync(address, async (token, generation) =>
            {
                SetOnlineStatus("Загружаю в плейлист: " + song.Title + ". Документ студии сохранён.", false);
                var result = await onlinePlaylistImporter(address, song.Title, token);
                token.ThrowIfCancellationRequested(); if (isClosing) return;
                var prepared = await Task.Run(() => PrepareOnlinePreview(result, token), token);
                token.ThrowIfCancellationRequested(); if (isClosing) return;
                int before = playlistLibrary.Entries.Length;
                var entry = await Task.Run(() => playlistLibrary.AddDocument(prepared.Document, song.Title, address.ToString(),
                    "Online Sequencer", null, token), token);
                token.ThrowIfCancellationRequested();
                bool targetDeleted = false;
                try { await AddToCollectionAsync(entry.Id, targetCollectionId, token); }
                catch (InvalidOperationException) when (!string.IsNullOrEmpty(targetCollectionId) && playlistWorkspace != null
                    && !AvailablePlaylistCollections.Any(collection => collection.Id == targetCollectionId))
                { targetDeleted = true; }
                RefreshPlaylistSongsList(); UpdateOnlineLocalState();
                if (IsOnlineCurrent(generation)) SetOnlineStatus(targetDeleted
                    ? "Композиция сохранена в «Все композиции»: " + entry.Title + ". Подборка назначения удалена; выберите другую подборку и добавьте композицию повторно."
                    : (playlistLibrary.Entries.Length == before ? "Уже в плейлисте: " : "Добавлено в плейлист: ")
                        + entry.Title + ". Для исполнения откройте студию.", targetDeleted);
            }, () => AddOnlineSelectionToPlaylistAsync(), true);
        }
        private Task ImportOnlineUrlAsync(string url, string title)
        {
            if (IsDocumentBusy()) return Task.FromResult(0);
            Uri address; bool catalog;
            if (!OnlineSequencerCatalog.TryReadAddress(url, out address, out catalog))
            { SetOnlineStatus("Вставьте ссылку на композицию с номером, например onlinesequencer.net/123456, или откройте каталог через браузер.", true); return Task.FromResult(0); }
            if (catalog)
            {
                var query = OnlineSequencerCatalog.ReadCatalogAddress(address); SetOnlineQuery(query); return LoadOnlineCatalogWithPolicyAsync(query, true);
            }
            return ImportOnlineSongAsync(address, title, onlineAppend.Checked);
        }
        private Task ImportOnlineSongAsync(Uri address, string title, bool append)
        {
            return RunOnlineOperationAsync(address, async (token, generation) =>
            {
                SetOnlineStatus("Загружаю ноты и карту темпа… Запрос можно отменить.", false);
                var result = await ImportOnlineCompositionAsync(address, title, token);
                token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                await ApplyImportResult(result, append, SetOnlineStatus);
            }, () => ImportOnlineSongAsync(address, title, append));
        }
        private Task<VirtualPianoImportResult> ImportOnlineCompositionAsync(Uri address, string title, CancellationToken token)
        { return ImportOnlineCompositionCoreAsync(address, title, token, false); }
        private async Task<VirtualPianoImportResult> ImportOnlineCompositionCoreAsync(Uri address, string title, CancellationToken token, bool refresh)
        {
            if (!refresh && onlineDiskCache != null)
            {
                var local = await Task.Run(() => onlineDiskCache.TrySong(address, token), token);
                token.ThrowIfCancellationRequested();
                if (local != null) return local;
                onlineLocalUrls.Remove(address.GetLeftPart(UriPartial.Path).TrimEnd('/'));
            }
            if (!refresh)
            {
                var owned = await ReadOwnedOnlineSongAsync(address, token);
                token.ThrowIfCancellationRequested();
                if (owned != null) return owned;
            }
            VirtualPianoImportResult result = await OnlineSequencerImporter.ImportFromUrlAsync(address.ToString(), title, onlineClient,
                websiteSession.FetchHtmlAsync, onlineSequenceDownloader, token);
            token.ThrowIfCancellationRequested();
            if (string.IsNullOrWhiteSpace(title) && websiteSession.LastSequenceAddress != null
                && WebsiteBrowserPolicy.RequestedPage(address, websiteSession.LastSequenceAddress.ToString())
                && !string.IsNullOrWhiteSpace(websiteSession.LastSequenceTitle)) result.Title = websiteSession.LastSequenceTitle;
            if (onlineDiskCache != null)
            {
                try
                {
                    await Task.Run(() => onlineDiskCache.StoreSong(address, result, token), token);
                    token.ThrowIfCancellationRequested();
                    onlineLocalUrls.Add(address.GetLeftPart(UriPartial.Path).TrimEnd('/'));
                    if (!isClosing && !IsDisposed) UpdateOnlineLocalState();
                }
                catch (OperationCanceledException) { throw; }
                catch (Exception error) { if (!isClosing && !IsDisposed) toolTip1.SetToolTip(onlineLocalState, "Композиция загружена; локальный кэш не сохранён: " + error.Message); }
            }
            return result;
        }
        private Uri OnlineBrowserAddress()
        {
            if (onlineRecoveryAddress != null) return onlineRecoveryAddress;
            Uri uri; bool catalog;
            if (OnlineSequencerCatalog.TryReadAddress(onlineUrl.Text, out uri, out catalog))
                return catalog ? new Uri(OnlineSequencerCatalog.ReadCatalogAddress(uri).Url) : uri;
            if (onlineSongs.SelectedItems.Count == 1) return new Uri(((OnlineSequencerCatalogItem)onlineSongs.SelectedItems[0].Tag).Url);
            return new Uri(CurrentOnlineQuery(onlinePage).Url);
        }
        private Task BrowseOnlineAddressAsync(Uri address)
        {
            bool append = onlineAppend.Checked;
            return RunOnlineOperationAsync(address, async (token, generation) =>
            {
                SetOnlineStatus("Открываю сайт в браузере приложения. Найдите композицию и нажмите «Открыть в студии» в окне браузера.", false);
                OnlineBrowserSelection selection = await onlineBrowserFetcher(address, token);
                token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                Uri selected; bool catalog;
                if (selection == null || selection.Address == null || !OnlineSequencerCatalog.TryReadAddress(selection.Address.ToString(), out selected, out catalog))
                    throw new InvalidDataException("Браузер не вернул композицию или каталог Online Sequencer.");
                if (!catalog && selection.Sequence != null)
                {
                    var result = await Task.Run(() => OnlineSequencerImporter.Parse(selection.Sequence, selection.Title, selected.ToString(), token), token);
                    token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                    await ApplyImportResult(result, append, SetOnlineStatus);
                }
                else if (catalog && selection.Html != null)
                {
                    var query = OnlineSequencerCatalog.ReadCatalogAddress(selected);
                    var result = await Task.Run(() => OnlineSequencerCatalog.Parse(selection.Html, query.Page), token);
                    token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                    onlineCatalogCache.Store(query, result);
                    ApplyOnlineCatalogPage(result, query);
                    await StoreOnlinePageAsync(query, result, token);
                }
                else throw new InvalidDataException("Выберите композицию или страницу каталога в браузере и повторите.");
            }, () => BrowseOnlineAddressAsync(address));
        }
        private async void OnlineOpenFile(object sender, EventArgs e)
        {
            if (IsDocumentBusy()) return;
            string path;
            using (var dialog = new OpenFileDialog { Filter = "Музыка (*.mid;*.midi;*.sequence)|*.mid;*.midi;*.sequence", Title = "Открыть композицию" })
            { if (dialog.ShowDialog(this) != DialogResult.OK) return; path = dialog.FileName; }
            if (!Path.GetExtension(path).Equals(".sequence", StringComparison.OrdinalIgnoreCase))
            { await ImportMidiFileAsync(path, onlineAppend.Checked); return; }
            await ImportSequenceFileAsync(path, onlineAppend.Checked);
        }
        private Task ImportSequenceFileAsync(string path, bool append)
        {
            return RunOnlineOperationAsync(null, async (token, generation) =>
            {
                SetOnlineStatus("Читаю файл Online Sequencer…", false);
                var result = await Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested();
                    if (new FileInfo(path).Length > OnlineSequencerWebClient.MaximumSequenceBytes) throw new InvalidDataException("Файл превышает 32 МБ.");
                    return OnlineSequencerImporter.Parse(File.ReadAllBytes(path), Path.GetFileNameWithoutExtension(path), Path.GetFullPath(path), token);
                }, token);
                token.ThrowIfCancellationRequested(); if (!IsOnlineCurrent(generation)) return;
                await ApplyImportResult(result, append, SetOnlineStatus);
            }, null);
        }
        private void ResizeOnlineColumns()
        {
            if (onlineResizingColumns3170 || onlineSongs == null || onlineSongs.IsDisposed
                || onlineSongs.Columns.Count != 5 || onlineSongs.ClientSize.Width < 1) return;
            onlineResizingColumns3170 = true;
            try
            {
                // Native column changes can synchronously change the client
                // width through scrollbar layout. Finish one allocation before
                // accounting for that change in a bounded follow-up pass.
                for (int pass = 0; pass < 3; pass++)
                {
                    int clientWidth = onlineSongs.ClientSize.Width;
                    if (clientWidth < 1) break;
                    int duration = TextRenderer.MeasureText("00:00:00", onlineSongs.Font).Width + 16;
                    int notes = TextRenderer.MeasureText("500 000", onlineSongs.Font).Width + 18;
                    int plays = TextRenderer.MeasureText("Прослушивания", onlineSongs.Font).Width + 18;
                    int available = Math.Max(0, clientWidth - SystemInformation.VerticalScrollBarWidth - 4);
                    int rest = available - duration - notes - plays;
                    int author = Math.Max(TextRenderer.MeasureText("Автор автора", onlineSongs.Font).Width + 12, (int)(rest * .30));
                    int title = Math.Max(TextRenderer.MeasureText("Композиция…", onlineSongs.Font).Width + 12, rest - author);
                    int[] widths = { title, author, duration, notes, plays };
                    // Shrink before growing so intermediate column totals do
                    // not exceed both the old and final allocations.
                    for (int column = 0; column < widths.Length; column++)
                        if (onlineSongs.Columns[column].Width > widths[column]) onlineSongs.Columns[column].Width = widths[column];
                    for (int column = 0; column < widths.Length; column++)
                        if (onlineSongs.Columns[column].Width != widths[column]) onlineSongs.Columns[column].Width = widths[column];
                    if (clientWidth == onlineSongs.ClientSize.Width) break;
                }
            }
            finally { onlineResizingColumns3170 = false; }
            // Visibility and native child-window layout finish after this event.
            // Painting synchronously here can populate an intermediate header
            // surface which the final size/layout subsequently clears.
            if (onlineHeaderRefreshPending || !onlineSongs.Visible || !onlineSongs.IsHandleCreated || isClosing) return;
            onlineHeaderRefreshPending = true;
            try
            {
                onlineSongs.BeginInvoke((MethodInvoker)(() =>
                {
                    try
                    {
                        if (isClosing || onlineSongs.IsDisposed || !onlineSongs.IsHandleCreated || !onlineSongs.Visible) return;
                        if (onlineMonoHeaderWorkaround3170)
                        {
                            // Retain Mono's header stacking workaround only on
                            // that runtime. Native Windows keeps its header and
                            // list state intact and needs ordinary invalidation.
                            var style = onlineSongs.HeaderStyle;
                            var top = onlineSongs.Items.Count == 0 ? null : onlineSongs.TopItem;
                            onlineSongs.HeaderStyle = ColumnHeaderStyle.None;
                            onlineSongs.HeaderStyle = style;
                            if (top != null && onlineSongs.Items.Contains(top) && !ReferenceEquals(onlineSongs.TopItem, top)) onlineSongs.TopItem = top;
                        }
                        onlineSongs.Invalidate(true);
                        if (onlineMonoHeaderWorkaround3170) onlineSongs.Update();
                    }
                    finally { onlineHeaderRefreshPending = false; }
                }));
            }
            catch { onlineHeaderRefreshPending = false; throw; }
        }
        private void DrawOnlineColumnHeader(object sender, DrawListViewColumnHeaderEventArgs e)
        {
            using (var brush = new SolidBrush(StudioTheme.Panel)) e.Graphics.FillRectangle(brush, e.Bounds);
            using (var pen = new Pen(StudioTheme.SubtleBorder)) e.Graphics.DrawLine(pen, e.Bounds.Left, e.Bounds.Bottom - 1, e.Bounds.Right, e.Bounds.Bottom - 1);
            TextRenderer.DrawText(e.Graphics, e.Header.Text, onlineSongs.Font, Rectangle.Inflate(e.Bounds, -10, 0), StudioTheme.Muted,
                TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix
                | (e.ColumnIndex >= 2 ? TextFormatFlags.Right : TextFormatFlags.Left));
        }
        private void DrawOnlineSubItem(object sender, DrawListViewSubItemEventArgs e)
        {
            bool selected = e.Item.Selected;
            using (var brush = new SolidBrush(selected ? DarkUI.Config.Colors.BlueSelection : StudioTheme.Panel)) e.Graphics.FillRectangle(brush, e.Bounds);
            if (selected && e.ColumnIndex == 0)
                using (var brush = new SolidBrush(StudioTheme.Accent)) e.Graphics.FillRectangle(brush, e.Bounds.Left, e.Bounds.Top + 8, 3, Math.Max(1, e.Bounds.Height - 16));
            using (var pen = new Pen(StudioTheme.SubtleBorder)) e.Graphics.DrawLine(pen, e.Bounds.Left, e.Bounds.Bottom - 1, e.Bounds.Right, e.Bounds.Bottom - 1);
            TextRenderer.DrawText(e.Graphics, e.SubItem.Text, onlineSongs.Font, Rectangle.Inflate(e.Bounds, -10, 0),
                !onlineSongs.Enabled ? StudioTheme.Muted : selected ? StudioTheme.Text : e.ColumnIndex == 0 ? StudioTheme.Text : StudioTheme.Muted,
                TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix
                | (e.ColumnIndex >= 2 ? TextFormatFlags.Right : TextFormatFlags.Left));
            if (selected && e.Item.Focused && onlineSongs.Focused && e.ColumnIndex == 0)
                using (var pen = new Pen(StudioTheme.Focus)) e.Graphics.DrawRectangle(pen, e.Bounds.Left + 1, e.Bounds.Top + 1, Math.Max(0, e.Bounds.Width - 3), Math.Max(0, e.Bounds.Height - 3));
        }
        private sealed class OnlineColumnComparer : IComparer
        {
            private readonly int column; private readonly int direction;
            internal OnlineColumnComparer(int column, bool descending) { this.column = column; direction = descending ? -1 : 1; }
            public int Compare(object left, object right)
            {
                var a = (ListViewItem)left; var b = (ListViewItem)right;
                var first = (OnlineSequencerCatalogItem)a.Tag; var second = (OnlineSequencerCatalogItem)b.Tag;
                if (column == 3) return CompareStatistic(first.HasNotes, second.HasNotes, first.Notes, second.Notes);
                if (column == 4) return CompareStatistic(first.HasPlays, second.HasPlays, first.Plays, second.Plays);
                if (column == 2) return CompareStatistic(first.HasDuration, second.HasDuration, Duration(first.Duration), Duration(second.Duration));
                return StringComparer.CurrentCultureIgnoreCase.Compare(a.SubItems[column].Text, b.SubItems[column].Text) * direction;
            }
            private int CompareStatistic(bool firstKnown, bool secondKnown, long first, long second)
            {
                // Unknown values stay below real values in either direction;
                // zero remains a real, sortable number.
                if (firstKnown != secondKnown) return firstKnown ? -1 : 1;
                return firstKnown ? first.CompareTo(second) * direction : 0;
            }
            private static long Duration(string duration)
            {
                long total = 0;
                foreach (string part in (duration ?? "").Split(':'))
                {
                    long n; if (!long.TryParse(part, NumberStyles.None, CultureInfo.InvariantCulture, out n)) return 0;
                    if (total > (long.MaxValue - n) / 60) return long.MaxValue;
                    total = total * 60 + n;
                }
                return total;
            }
        }
    }
}
