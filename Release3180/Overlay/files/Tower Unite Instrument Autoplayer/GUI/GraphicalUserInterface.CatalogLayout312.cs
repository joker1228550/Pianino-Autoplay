using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private PreviewPlayerBar315 onlinePlayerBar312;
        private Panel onlinePlayerHost3170;
        private FlowLayoutPanel onlineViewCommands312;
        private FlowLayoutPanel onlineViewSwitch3140;
        private TableLayoutPanel onlineSelectedInformation312;
        private TableLayoutPanel onlineSelectionSummary312;
        private TableLayoutPanel onlineFilters312, onlineFooter312, onlineStatusRow312;
        private Panel onlineCatalogViewport3163;
        private StudioSurfacePanel312 onlineSearchField312;
        private Label onlineSearchCaption312;
        private bool onlineLayoutBusy312, onlineImportExpanded312;

        // Existing controls retain their handlers and selection state. Only their
        // parents change; the player is always owned by its single responsive bar.
        private void InitializeOnlineCatalog39Views(TableLayoutPanel oldLayout)
        {
            MidiFilesTabPage.AutoScrollMinSize = Size.Empty;
            // Clearing a previous minimum can enable AutoScroll itself. The
            // outer page is fixed; only its inner viewport owns scrolling.
            MidiFilesTabPage.AutoScroll = false;
            onlineCatalogViewport3163 = new StudioBufferedPanel3163 { Name = "OnlineCatalogViewport3163",
                Dock = DockStyle.Fill, AutoScroll = true, Margin = Padding.Empty };
            onlineCatalog39Layout = new StudioBufferedTableLayoutPanel3163 { Name = "OnlineCatalogLayout39", Dock = DockStyle.Top,
                ColumnCount = 1, RowCount = 6, Padding = new Padding(12), Margin = Padding.Empty };
            onlineCatalog39Layout.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            for (int i = 0; i < 6; i++) onlineCatalog39Layout.RowStyles.Add(new RowStyle(i == 2 ? SizeType.Percent : SizeType.Absolute, i == 2 ? 100 : 0));

            // These rows are measured from the page width, never from their
            // children's inherited bounds. An AutoSize surface containing a
            // right-anchored TextBox feeds its old width back into a percent
            // table, eventually pushing the search buttons out of the page.
            onlineSearchRows39 = new TableLayoutPanel { Name = "OnlineSearchAndFilters", Dock = DockStyle.Fill,
                AutoSize = false, ColumnCount = 3, RowCount = 5, Margin = Padding.Empty };
            onlineSearchRows39.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineSearchRows39.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute));
            onlineSearchRows39.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute));
            for (int i = 0; i < 5; i++) onlineSearchRows39.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlineSearchCaption312 = new Label { Name = "OnlineSearchCaption", Text = "Поиск по названию композиции",
                AutoSize = false, Dock = DockStyle.Fill, Margin = Padding.Empty, TextAlign = ContentAlignment.MiddleLeft };
            onlineSearchRows39.Controls.Add(onlineSearchCaption312, 0, 0); onlineSearchRows39.SetColumnSpan(onlineSearchCaption312, 3);
            onlineSearchField312 = new StudioSurfacePanel312 { Name = "OnlineSearchField", Dock = DockStyle.Fill,
                AutoSize = false, Padding = new Padding(12, 10, 12, 10), Margin = new Padding(0, 0, 8, 8) };
            onlineSearch.BorderStyle = BorderStyle.None;
            onlineSearch.MinimumSize = Size.Empty; onlineSearch.Margin = Padding.Empty;
            onlineSearch.Anchor = AnchorStyles.Top | AnchorStyles.Left; onlineSearch.Dock = DockStyle.Top;
            onlineSearchField312.Controls.Add(onlineSearch);
            onlineSearchRows39.Controls.Add(onlineSearchField312, 0, 1);
            onlineSearchRows39.Controls.Add(onlineSearchButton, 1, 1);
            onlineSearchRows39.Controls.Add(onlineCancel, 2, 1);
            onlineFilters312 = new TableLayoutPanel { Name = "OnlineFilters", Dock = DockStyle.Fill, AutoSize = false,
                ColumnCount = 3, RowCount = 1, Margin = new Padding(0, 0, 0, 8) };
            onlineFilters312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 38));
            onlineFilters312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 28));
            onlineFilters312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 34));
            onlineFilters312.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlineFilters312.Controls.Add(CatalogFilter312("Порядок", onlineSort), 0, 0);
            onlineFilters312.Controls.Add(CatalogFilter312("Период", onlinePeriod), 1, 0);
            onlineFilters312.Controls.Add(CatalogFilter312("Композиции", onlineFilter), 2, 0);
            onlineSearchRows39.Controls.Add(onlineFilters312, 0, 4); onlineSearchRows39.SetColumnSpan(onlineFilters312, 3);
            InitializeOnlineSearchConvenience3130();
            onlineCatalog39Layout.Controls.Add(onlineSearchRows39, 0, 0);
            toolTip1.SetToolTip(onlineSort, "Порядок всего каталога задаёт источник. Заголовки таблицы сортируют уже загруженные результаты.");

            onlineViewCommands312 = new FlowLayoutPanel { Name = "OnlineCatalogCommands", Dock = DockStyle.Fill,
                AutoSize = false, WrapContents = true, Margin = new Padding(0, 0, 0, 8) };
            onlineNativeView = CatalogButton("Каталог", "OnlineNativeView");
            onlineSiteView = CatalogButton("Сайт", "OnlineSiteView");
            onlineLocalView = CatalogButton("Сохранённые", "OnlineLocalView");
            onlineViewSwitch3140 = new FlowLayoutPanel { Name = "OnlineViewSwitch3140", AutoSize = false,
                WrapContents = true, Margin = new Padding(0, 0, 14, 4), Padding = new Padding(4),
                AccessibleName = "Режим просмотра каталога MIDI" };
            onlineViewSwitch3140.Controls.AddRange(new Control[] { onlineNativeView, onlineSiteView, onlineLocalView });
            onlineViewCommands312.Controls.Add(onlineViewSwitch3140);
            SetOnlineViewNavigation3140(0);
            InitializeOnlineDownloadQueue39(onlineViewCommands312);
            onlineDetailsToggle = CatalogButton("Сведения", "OnlineDetailsToggle");
            onlineImportToggle39 = CatalogButton("Импорт…", "OnlineImportToggle");
            onlineTransportMenu39 = CatalogButton("Действия ▾", "OnlinePreviewActions");
            onlineViewCommands312.Controls.AddRange(new Control[] { onlineDetailsToggle, onlineImportToggle39, onlineTransportMenu39 });
            onlineCatalog39Layout.Controls.Add(onlineViewCommands312, 0, 1);

            onlineViewHost = new Panel { Name = "OnlineViewHost", Dock = DockStyle.Fill, Margin = Padding.Empty,
                MinimumSize = new Size(0, 180) };
            onlineNativeBody = new TableLayoutPanel { Name = "OnlineNativeBody", Dock = DockStyle.Fill,
                ColumnCount = 2, RowCount = 1, Margin = Padding.Empty };
            onlineNativeBody.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineNativeBody.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 268));
            onlineNativeBody.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            var results = new StudioSurfacePanel312 { Name = "OnlineResultsSurface", Dock = DockStyle.Fill,
                Padding = new Padding(10, 4, 10, 8), Margin = Padding.Empty };
            onlineSongs.BorderStyle = BorderStyle.None; onlineSongs.Dock = DockStyle.Fill;
            onlineSongs.MultiSelect = true; onlineSongs.ShowItemToolTips = true;
            results.Controls.Add(onlineSongs); results.Controls.Add(onlineEmpty); onlineEmpty.BringToFront();
            InitializeOnlineEmptyAction3130(results);
            onlineNativeBody.Controls.Add(results, 0, 0);
            onlineCard = new TableLayoutPanel { Name = "OnlineSelectedComposition", Dock = DockStyle.Fill, ColumnCount = 1,
                RowCount = 2, Padding = new Padding(12), Margin = new Padding(12, 0, 0, 0) };
            onlineCard.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineCard.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            onlineCard.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            var detailsScroll = new Panel { Name = "OnlineSelectionScroll", Dock = DockStyle.Fill, AutoScroll = true,
                Margin = new Padding(0, 0, 0, 8) };
            onlineSelectedInformation312 = new TableLayoutPanel { Name = "OnlineSelectedInformation", Dock = DockStyle.Top,
                AutoSize = true, ColumnCount = 2, RowCount = 2, Margin = Padding.Empty };
            onlineSelectedInformation312.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 68));
            onlineSelectedInformation312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineSelectedInformation312.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineSelectedInformation312.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineSelectedCover = new PictureBox { Name = "OnlineSelectedCover", SizeMode = PictureBoxSizeMode.Zoom,
                Size = new Size(76, 76), BackColor = StudioTheme.Input, AccessibleName = "Обложка выбранной композиции" };
            onlineSelectedCover.Paint += DrawCoverPlaceholder;
            onlineSelectedTitle = new Label { Name = "OnlineSelectedTitle", Dock = DockStyle.Top, AutoSize = false, AutoEllipsis = true,
                Text = "Выберите композицию", Height = 56, Margin = new Padding(8, 0, 0, 6), UseMnemonic = false };
            onlineSelectedAuthor = new Label { Name = "OnlineSelectedAuthor", Dock = DockStyle.Top, AutoSize = false, AutoEllipsis = true,
                Text = "", Height = 24, Margin = new Padding(8, 0, 0, 8), UseMnemonic = false };
            onlineSelectedFacts = new Label { Name = "OnlineSelectedFacts", Dock = DockStyle.Top, AutoSize = true,
                Text = "Здесь появятся обложка и сведения.", Margin = new Padding(0, 0, 0, 8) };
            var coverHost = new SquareCoverHost(onlineSelectedCover) { Dock = DockStyle.Top, Height = 68, MinimumSize = new Size(0, 68) };
            onlineSelectionSummary312 = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, ColumnCount = 1, RowCount = 2,
                Margin = Padding.Empty };
            onlineSelectionSummary312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineSelectionSummary312.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineSelectionSummary312.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineSelectionSummary312.Controls.Add(onlineSelectedTitle, 0, 0); onlineSelectionSummary312.Controls.Add(onlineSelectedAuthor, 0, 1);
            onlineSelectedInformation312.Controls.Add(coverHost, 0, 0);
            onlineSelectedInformation312.Controls.Add(onlineSelectionSummary312, 1, 0);
            onlineSelectedInformation312.Controls.Add(onlineSelectedFacts, 0, 1); onlineSelectedInformation312.SetColumnSpan(onlineSelectedFacts, 2);
            detailsScroll.Controls.Add(onlineSelectedInformation312); onlineCard.Controls.Add(detailsScroll, 0, 0);
            onlineDetailsActions = new TableLayoutPanel { Name = "OnlineSelectionActions", Dock = DockStyle.Fill,
                AutoSize = false, ColumnCount = 6, RowCount = 2, Margin = Padding.Empty };
            for (int i = 0; i < 6; i++) onlineDetailsActions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f / 6));
            onlineDetailsActions.RowStyles.Add(new RowStyle(SizeType.Absolute)); onlineDetailsActions.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlineCardPreviewButton = CatalogButton("Прослушать", "OnlineSelectionPreview");
            onlineCardPreviewButton.Click += async (s, e) => await StartSelectedOnlinePreviewAsync();
            onlineDetailsActions.Controls.Add(onlineLoad, 0, 0);
            onlineDetailsActions.Controls.Add(onlineCardPreviewButton, 0, 1);
            onlineDetailsActions.Controls.Add(onlineAddToPlaylist, 3, 1);
            onlineDetailsActions.SetColumnSpan(onlineLoad, 6);
            onlineDetailsActions.SetColumnSpan(onlineCardPreviewButton, 3); onlineDetailsActions.SetColumnSpan(onlineAddToPlaylist, 3);
            onlineCard.Controls.Add(onlineDetailsActions, 0, 1); onlineNativeBody.Controls.Add(onlineCard, 1, 0);
            onlineSiteHost = new Panel { Name = "OnlineEmbeddedSite", Dock = DockStyle.Fill, Visible = false, BackColor = StudioTheme.Input };
            onlineViewHost.Controls.Add(onlineNativeBody); onlineViewHost.Controls.Add(onlineSiteHost); onlineNativeBody.BringToFront();
            websiteSession.SetEmbeddedHost(onlineSiteHost, HandleOnlineSiteRequest39);
            tabControl1.SelectedIndexChanged += (s, e) =>
            { if (onlineChallengePending39 && tabControl1.SelectedTab == MidiFilesTabPage && !isClosing) ShowOnlineSiteSurface(); };
            onlineCatalog39Layout.Controls.Add(onlineViewHost, 0, 2);

            onlinePager = new TableLayoutPanel { Name = "OnlinePaging", Dock = DockStyle.Fill, AutoSize = false,
                ColumnCount = 5, RowCount = 2, Margin = new Padding(0, 8, 0, 0) };
            onlinePager.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            onlinePager.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            onlinePager.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            onlinePager.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlinePager.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            onlinePager.RowStyles.Add(new RowStyle(SizeType.Absolute)); onlinePager.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlinePageLabel.Dock = DockStyle.Fill; onlinePageLabel.TextAlign = ContentAlignment.MiddleCenter;
            onlinePageLabel.Margin = new Padding(8, 0, 8, 0);
            onlineSortScope39 = new Label { Name = "OnlineSortScope", Text = "Порядок всего каталога", AutoSize = false,
                AutoEllipsis = true, Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft, Margin = new Padding(12, 0, 8, 0) };
            onlineAppend.AutoSize = true; onlineAppend.Anchor = AnchorStyles.Right; onlineAppend.Margin = new Padding(8, 4, 0, 4);
            onlinePager.Controls.Add(onlinePrevious, 0, 0); onlinePager.Controls.Add(onlinePageLabel, 1, 0);
            onlinePager.Controls.Add(onlineNext, 2, 0); onlinePager.Controls.Add(onlineSortScope39, 3, 0);
            onlinePager.Controls.Add(onlineAppend, 4, 0); onlineCatalog39Layout.Controls.Add(onlinePager, 0, 3);
            onlineImportRows39 = new TableLayoutPanel { Name = "OnlineImportTools", Dock = DockStyle.Fill, AutoSize = false,
                ColumnCount = 3, RowCount = 3, Margin = new Padding(0, 8, 0, 0), Visible = false };
            onlineImportRows39.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineImportRows39.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute));
            onlineImportRows39.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute));
            for (int i = 0; i < 3; i++) onlineImportRows39.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlineImportRows39.Controls.Add(onlineUrl, 0, 0); onlineImportRows39.Controls.Add(onlineUrlLoad, 1, 0);
            onlineImportRows39.Controls.Add(onlineOpenFile, 2, 0); onlineUrlHint.Visible = true;
            onlineUrlHint.AutoSize = false;
            onlineImportRows39.Controls.Add(onlineUrlHint, 0, 2); onlineImportRows39.SetColumnSpan(onlineUrlHint, 3);
            onlineCatalog39Layout.Controls.Add(onlineImportRows39, 0, 4);
            onlineImportToggle39.Click += (s, e) =>
            {
                onlineImportExpanded312 = !onlineImportExpanded312;
                onlineImportRows39.Visible = onlineImportExpanded312;
                onlineImportToggle39.Text = onlineImportExpanded312 ? "Скрыть импорт" : "Импорт…";
                SizeCatalogCompactButton39(onlineImportToggle39); ArrangeCatalogViewport312();
                if (onlineImportRows39.Visible)
                {
                    onlineUrl.Focus();
                    ScrollCatalogControlIntoView3163(onlineImportRows39);
                }
            };

            onlineFooter312 = new StudioBufferedTableLayoutPanel3163 { Name = "OnlinePlayerAndStatus", Dock = DockStyle.Bottom, AutoSize = false,
                ColumnCount = 1, RowCount = 3, Margin = Padding.Empty };
            onlineFooter312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineFooter312.RowStyles.Add(new RowStyle(SizeType.Absolute)); onlineFooter312.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlineFooter312.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlinePreviewSourceMode.Items[0] = "Версия для игры"; onlinePreviewSourceMode.Items[1] = "Исходное звучание";
            onlinePreviewVolumeLabel.Text = onlinePreviewVolume.Value + "%";
            onlinePlayerBar312 = CreateOnlinePreviewPlayerBar315();
            onlinePlayerBar312.AutoSize = false; onlinePlayerBar312.Dock = DockStyle.None;
            onlinePlayerBar312.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            onlinePlayerBar312.Margin = Padding.Empty;
            // Keep the responsive UserControl out of the table's preferred-size
            // negotiation. Native TableLayout can measure it at the previous
            // width, expand an absolute row, and still retain its old bounds.
            // The footer owner measures and places the player at one exact width.
            onlinePlayerHost3170 = new StudioBufferedPanel3163 { Name = "OnlinePreviewPlayerHost3170",
                Dock = DockStyle.Fill, AutoSize = false, Margin = Padding.Empty, Padding = Padding.Empty };
            onlinePlayerHost3170.Controls.Add(onlinePlayerBar312);
            onlineFooter312.Controls.Add(onlinePlayerHost3170, 0, 0);
            onlineStatusRow312 = new TableLayoutPanel { Name = "OnlineStatusRow", Dock = DockStyle.Fill, AutoSize = false,
                ColumnCount = 3, RowCount = 2, Margin = Padding.Empty };
            onlineStatusRow312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            onlineStatusRow312.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute)); onlineStatusRow312.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute));
            onlineStatusRow312.RowStyles.Add(new RowStyle(SizeType.Absolute)); onlineStatusRow312.RowStyles.Add(new RowStyle(SizeType.Absolute));
            onlineStatus.AutoSize = false; onlineStatus.AutoEllipsis = true; onlineStatus.MinimumSize = new Size(0, 34);
            onlineStatus.Height = 34; onlineStatus.Dock = DockStyle.Fill;
            onlineStatusDetails = CatalogButton("Подробнее", "OnlineStatusDetails");
            onlineRefresh.Text = "Обновить";
            onlineStatusRow312.Controls.Add(onlineStatus, 0, 0); onlineStatusRow312.Controls.Add(onlineRefresh, 1, 0); onlineStatusRow312.Controls.Add(onlineStatusDetails, 2, 0);
            onlineFooter312.Controls.Add(onlineStatusRow312, 0, 1);
            InitializeOnlineIssueActions3130();

            var menu = new StudioContextMenu3150();
            menu.Items.Add("Открыть в Студии", null, async (s, e) => await LoadOnlineSelectionAsync());
            menu.Items.Add("Прослушать выбранную композицию", null, async (s, e) => await StartSelectedOnlinePreviewAsync());
            menu.Items.Add("Добавить выбранные в очередь загрузки…", null, async (s, e) => await EnqueueOnlineSelectionAsync());
            menu.Items.Add("Обновить сведения выбранных", null, async (s, e) => await RefreshOnlineMetadataSelectionAsync());
            menu.Items.Add("Обновить музыкальный файл", null, async (s, e) => await RefreshOnlineSongCopyAsync());
            menu.Items.Add("Сравнить / фрагмент", null, async (s, e) => await OpenCatalogMusicWorkspaceAsync());
            menu.Items.Add("Открыть на сайте внутри приложения", null, async (s, e) => await SelectOnlineViewAsync(1));
            onlineSongs.ContextMenuStrip = menu;
            onlineTransportMenu39.Click += (s, e) => menu.Show(onlineTransportMenu39, new Point(0, onlineTransportMenu39.Height));
            onlineMetadataRefresh = CatalogButton("Обновить сведения", "OnlineMetadataRefresh");
            // These commands keep their handlers and disposal owner, but have no
            // visual layout. DefaultLayout cannot safely undock an explicitly
            // hidden AutoSize control on .NET Framework: its AnchorInfo may not
            // exist. Keep this nonvisual group on the flow layout engine.
            var parking = new FlowLayoutPanel { Name = "OnlineSecondaryCommandOwners", Visible = false,
                AutoSize = false, WrapContents = false, TabStop = false, Size = Size.Empty };
            foreach (Control hidden in new Control[] { onlineRetry, onlineBrowser, onlineSongRefresh, onlineLocalState, onlineMetadataRefresh })
            { hidden.Visible = false; parking.Controls.Add(hidden); }
            MidiFilesTabPage.Controls.Remove(oldLayout);
            onlineCatalogViewport3163.Controls.Add(onlineCatalog39Layout);
            // Dock the measured player/status below an independently scrolling
            // catalog. Recovery actions must stay reachable even when filters,
            // import tools and the body's minimum height exceed the viewport.
            MidiFilesTabPage.Controls.Add(onlineCatalogViewport3163);
            MidiFilesTabPage.Controls.Add(onlineFooter312);
            MidiFilesTabPage.Controls.Add(parking); oldLayout.Dispose();
            StudioTheme.Apply(onlineCatalogViewport3163); StudioTheme.Apply(onlineFooter312);
            StudioTheme.Primary(onlineLoad); StudioTheme.Primary(onlineSearchButton);
            StudioTheme.Heading(onlineSelectedTitle); StudioTheme.Secondary(onlineSelectedAuthor);
            StudioTheme.Secondary(onlineSelectedFacts); StudioTheme.Secondary(onlineSortScope39, true);
            StudioTheme.Secondary(onlineSearchCaption312, true);
            onlineNativeView.Click += async (s, e) => await SelectOnlineViewAsync(0);
            onlineSiteView.Click += async (s, e) => await SelectOnlineViewAsync(1);
            onlineLocalView.Click += async (s, e) => await SelectOnlineViewAsync(2);
            onlineDetailsToggle.Click += (s, e) =>
            { onlineDetailsExplicit = !onlineCard.Visible; onlineDetailsOverride39 = onlineDetailsExplicit; ArrangeOnlineDetailCard(); ArrangeCatalogViewport312(); };
            onlineMetadataRefresh.Click += async (s, e) => await RefreshOnlineMetadataSelectionAsync();
            onlineStatusDetails.Click += (s, e) => ShowOnlineStatusDetails();
            onlineSongs.SelectedIndexChanged += async (s, e) => await RefreshOnlineDetailCardAsync(false);
            MetadataChanged39 += OnlineMetadataChanged39;
            onlineCatalog39Layout.SizeChanged += (s, e) => ArrangeCatalogViewport312();
            onlineCatalogViewport3163.ClientSizeChanged += (s, e) => ArrangeCatalogViewport312();
            onlineSiteHost.VisibleChanged += (s, e) => ArrangeCatalogViewport312();
            onlineSiteHost.Layout += (s, e) => ArrangeCatalogViewport312();
            onlineUrlHint.TextChanged += (s, e) => ArrangeCatalogViewport312();
            onlinePageLabel.TextChanged += (s, e) => ArrangeCatalogViewport312();
            onlineQueueButton.TextChanged += (s, e) => ArrangeCatalogViewport312();
            onlinePlayerBar312.SizeChanged += (s, e) => ArrangeCatalogViewport312();
            onlineSelectedInformation312.SizeChanged += (s, e) => ArrangeOnlineSelectionText312();
            onlineSelectedTitle.TextChanged += (s, e) => ArrangeOnlineSelectionText312();
            onlineSelectedAuthor.TextChanged += (s, e) => ArrangeOnlineSelectionText312();
            MidiFilesTabPage.SizeChanged += (s, e) => ArrangeCatalogViewport312();
            MidiFilesTabPage.PaddingChanged += (s, e) => ArrangeCatalogViewport312();
            MidiFilesTabPage.VisibleChanged += (s, e) => ArrangeCatalogViewport312();
            Disposed += (s, e) =>
            {
                MetadataChanged39 -= OnlineMetadataChanged39; onlineDetailCancellation?.Cancel(); onlineMetadataCancellation?.Cancel();
                onlineSiteCancellation?.Cancel(); onlineRowImages?.Dispose();
                var image = onlineSelectedCover.Image; onlineSelectedCover.Image = null; image?.Dispose(); menu.Dispose();
            };
            ApplyOnlineCatalogDensity(StudioTheme.Compact); SetOnlineBusy(false);
        }

        private void SetOnlineViewNavigation3140(int mode)
        {
            Button[] views = { onlineNativeView, onlineSiteView, onlineLocalView };
            for (int index = 0; index < views.Length; index++)
            {
                var button = views[index] as StudioButton;
                if (button == null) continue;
                button.Enabled = true; button.Selected = index == mode;
                button.AccessibleDescription = index == mode ? "Текущий режим просмотра" : "Переключить режим просмотра";
            }
            SetCompactOnlineView3180(mode);
        }

        private Control CatalogFilter312(string caption, ComboBox input)
        {
            var box = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = false, ColumnCount = 1, RowCount = 2,
                Margin = new Padding(0, 0, 8, 0) };
            box.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            box.RowStyles.Add(new RowStyle(SizeType.Absolute)); box.RowStyles.Add(new RowStyle(SizeType.Absolute));
            var label = new Label { Text = caption, AutoSize = false, Dock = DockStyle.Fill, Margin = new Padding(0, 0, 0, 3) };
            StudioTheme.Secondary(label, true); input.Anchor = AnchorStyles.Top | AnchorStyles.Left; input.Dock = DockStyle.Top; input.Margin = Padding.Empty;
            input.AccessibleName = caption; box.Controls.Add(label, 0, 0); box.Controls.Add(input, 0, 1);
            return box;
        }

        internal void ApplyOnlineCatalogDensity(bool compact)
        {
            if (onlineCompactRoot3180 != null) { ApplyCompactOnlineCatalogDensity3180(); return; }
            if (onlineCatalog39Layout == null) return;
            onlineCatalog39Layout.Padding = new Padding(ScaleCatalog39(12));
            onlineFooter312.Padding = new Padding(ScaleCatalog39(12), 0, ScaleCatalog39(12), ScaleCatalog39(12));
            onlineCatalogViewport3163.BackColor = StudioTheme.Background;
            var oldImages = onlineRowImages;
            onlineRowImages = new ImageList { ImageSize = new Size(1, ScaleCatalog39(compact ? 36 : 44)), ColorDepth = ColorDepth.Depth24Bit };
            onlineSongs.SmallImageList = onlineRowImages; oldImages?.Dispose();
            foreach (Button button in new[] { onlineLoad, onlineAddToPlaylist, onlineCardPreviewButton, onlineSearchButton,
                onlineCancel, onlineOpenFile, onlineUrlLoad, onlineResetFilters3130 })
            {
                StudioTheme.FitButton(button); button.AutoSize = false; button.Anchor = AnchorStyles.Top | AnchorStyles.Left; button.Dock = DockStyle.Fill;
                button.Padding = new Padding(ScaleCatalog39(12), ScaleCatalog39(4), ScaleCatalog39(12), ScaleCatalog39(4));
                button.MinimumSize = new Size(0, ScaleCatalog39(compact ? 34 : 38));
                button.Margin = new Padding(0, 0, ScaleCatalog39(4), ScaleCatalog39(6));
            }
            foreach (Button button in new[] { onlineNativeView, onlineSiteView, onlineLocalView, onlineDetailsToggle, onlineStatusDetails,
                onlineRefresh, onlineQueueAddButton, onlineQueueButton, onlineImportToggle39,
                onlineTransportMenu39, onlinePrevious, onlineNext }) SizeCatalogCompactButton39(button);
            foreach (Control input in new Control[] { onlineSearch, onlineSort, onlinePeriod, onlineFilter, onlineUrl, onlineRecent3130 })
            { input.MinimumSize = Size.Empty; input.Anchor = AnchorStyles.Top | AnchorStyles.Left; input.Dock = DockStyle.Top; }
            onlineSearch.BorderStyle = BorderStyle.None;
            onlineSearch.Parent.Padding = new Padding(ScaleCatalog39(12), ScaleCatalog39(10), ScaleCatalog39(12), ScaleCatalog39(10));
            onlineSearch.Parent.MinimumSize = Size.Empty;
            onlineCard.Padding = new Padding(ScaleCatalog39(12));
            onlineSelectedInformation312.ColumnStyles[0].Width = ScaleCatalog39(68);
            var coverHost = onlineSelectedCover.Parent;
            coverHost.MinimumSize = new Size(0, ScaleCatalog39(68)); coverHost.Height = ScaleCatalog39(68);
            onlineStatus.MinimumSize = new Size(0, ScaleCatalog39(compact ? 32 : 36));
            onlinePlayerBar312.PerformLayout(); ArrangeCatalogViewport312();
        }

        private int ScaleCatalog39(int value) { return (int)Math.Round(value * StudioDpiScale39); }

        private void SizeCatalogCompactButton39(Button button)
        {
            if (button == null) return;
            var styled = button as StudioButton; if (styled != null) styled.Compact = true;
            button.AutoSize = true; button.Dock = DockStyle.None;
            button.Padding = new Padding(ScaleCatalog39(10), ScaleCatalog39(4), ScaleCatalog39(10), ScaleCatalog39(4));
            button.Margin = new Padding(0, 0, ScaleCatalog39(6), ScaleCatalog39(4));
            button.MinimumSize = new Size(ScaleCatalog39(34), ScaleCatalog39(32));
            button.Size = button.GetPreferredSize(Size.Empty);
        }

        private int CatalogViewportWidth312()
        {
            // The scrolling viewport is the authority, including its scrollbar.
            // The table's preferred/current width would feed old geometry back
            // into wrapping after a large-to-small resize.
            return Math.Max(1, onlineCatalogViewport3163.ClientSize.Width
                - onlineCatalogViewport3163.Padding.Horizontal - onlineCatalog39Layout.Padding.Horizontal);
        }

        private void ScrollCatalogControlIntoView3163(Control control)
        {
            var viewport = onlineCatalogViewport3163;
            if (viewport == null || control == null || viewport.IsDisposed || control.IsDisposed
                || !viewport.Contains(control) || !viewport.IsHandleCreated || !control.IsHandleCreated) return;
            // Import is nested several levels below the scrolling panel. Use
            // viewport coordinates, not the row's position in its own table.
            // Focus has already run, so its native automatic scroll cannot
            // overwrite this final position. Horizontal scrolling stays off.
            Rectangle target = viewport.RectangleToClient(control.RectangleToScreen(control.ClientRectangle));
            int top = viewport.Padding.Top, bottom = viewport.ClientSize.Height - viewport.Padding.Bottom;
            int current = Math.Max(0, -viewport.AutoScrollPosition.Y), requested = current;
            if (target.Height >= bottom - top || target.Top < top) requested += target.Top - top;
            else if (target.Bottom > bottom) requested += target.Bottom - bottom;
            int maximum = Math.Max(0, viewport.AutoScrollMinSize.Height - viewport.ClientSize.Height);
            requested = Math.Max(0, Math.Min(maximum, requested));
            if (requested != current || viewport.AutoScrollPosition.X != 0)
                viewport.AutoScrollPosition = new Point(0, requested);
        }

        private int CatalogActionWidth312(Button button, int minimum = 76)
        {
            int text = TextRenderer.MeasureText(button.Text, button.Font, Size.Empty,
                TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width;
            return Math.Max(ScaleCatalog39(minimum), text + button.Padding.Horizontal + ScaleCatalog39(8));
        }

        private int CatalogActionHeight312(Button button)
        { return Math.Max(ScaleCatalog39(StudioTheme.Compact ? 34 : 38), button.Font.Height + button.Padding.Vertical + ScaleCatalog39(8)); }

        private int ArrangeCatalogSearch312(int width)
        {
            int gap = ScaleCatalog39(8), searchWidth = CatalogActionWidth312(onlineSearchButton);
            int cancelWidth = CatalogActionWidth312(onlineCancel), searchHeight = Math.Max(onlineSearch.PreferredSize.Height + ScaleCatalog39(20),
                Math.Max(CatalogActionHeight312(onlineSearchButton), CatalogActionHeight312(onlineCancel)));
            bool stacked = width < searchWidth + cancelWidth + ScaleCatalog39(260);
            onlineSearchRows39.SuspendLayout(); onlineFilters312.SuspendLayout();
            try
            {
                onlineSearchRows39.ColumnStyles[1].Width = searchWidth + gap;
                onlineSearchRows39.ColumnStyles[2].Width = cancelWidth;
                onlineSearchRows39.SetColumnSpan(onlineSearchField312, stacked ? 3 : 1);
                onlineSearchRows39.SetCellPosition(onlineSearchButton, new TableLayoutPanelCellPosition(1, stacked ? 2 : 1));
                onlineSearchRows39.SetCellPosition(onlineCancel, new TableLayoutPanelCellPosition(2, stacked ? 2 : 1));
                onlineSearchField312.Margin = new Padding(0, 0, stacked ? 0 : gap, gap);
                onlineSearchButton.Margin = new Padding(0, 0, gap, gap);
                onlineCancel.Margin = new Padding(0, 0, 0, gap);
                onlineSearchRows39.RowStyles[0].Height = onlineSearchCaption312.Font.Height + ScaleCatalog39(6);
                onlineSearchRows39.RowStyles[1].Height = searchHeight + gap;
                onlineSearchRows39.RowStyles[2].Height = stacked ? searchHeight + gap : 0;

                Control[] boxes = { onlineSort.Parent, onlinePeriod.Parent, onlineFilter.Parent };
                bool stackFilters = width < ScaleCatalog39(560);
                onlineFilters312.ColumnCount = stackFilters ? 1 : 3;
                onlineFilters312.RowCount = stackFilters ? 3 : 1;
                onlineFilters312.ColumnStyles.Clear(); onlineFilters312.RowStyles.Clear();
                if (stackFilters) onlineFilters312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
                else foreach (int part in new[] { 38, 28, 34 }) onlineFilters312.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, part));
                int filterHeight = 0;
                for (int i = 0; i < boxes.Length; i++)
                {
                    var box = (TableLayoutPanel)boxes[i];
                    Control label = box.GetControlFromPosition(0, 0), input = box.GetControlFromPosition(0, 1);
                    int captionHeight = label.Font.Height + ScaleCatalog39(4);
                    // A native owner-drawn ComboBox can retain a taller closed
                    // value than PreferredSize reports. Reserve its actual
                    // height as well, so the parent never clips its bottom edge.
                    int inputHeight = Math.Max(input.PreferredSize.Height, input.Height) + input.Margin.Vertical;
                    box.RowStyles[0].Height = captionHeight; box.RowStyles[1].Height = inputHeight;
                    filterHeight = Math.Max(filterHeight, captionHeight + inputHeight);
                    box.Margin = new Padding(0, 0, !stackFilters && i < 2 ? gap : 0, stackFilters && i < 2 ? gap : 0);
                    onlineFilters312.SetCellPosition(box, new TableLayoutPanelCellPosition(stackFilters ? 0 : i, stackFilters ? i : 0));
                }
                for (int i = 0; i < onlineFilters312.RowCount; i++)
                    onlineFilters312.RowStyles.Add(new RowStyle(SizeType.Absolute, filterHeight + (stackFilters && i < 2 ? gap : 0)));
                int filtersHeight = filterHeight * (stackFilters ? 3 : 1) + (stackFilters ? gap * 2 : 0);
                onlineFilters312.Margin = new Padding(0, 0, 0, gap);
                onlineSearchRows39.RowStyles[3].Height = ArrangeOnlineSearchTools3130(width);
                onlineSearchRows39.RowStyles[4].Height = filtersHeight + gap;
                return (int)onlineSearchRows39.RowStyles.Cast<RowStyle>().Sum(row => row.Height);
            }
            finally { onlineFilters312.ResumeLayout(true); onlineSearchRows39.ResumeLayout(true); }
        }

        private int MeasureCatalogCommands312(int width)
        {
            if (onlineViewSwitch3140 != null)
            {
                int inset = ScaleCatalog39(4), groupWidth = inset * 2;
                foreach (Button view in onlineViewSwitch3140.Controls)
                {
                    SizeCatalogCompactButton39(view);
                    view.Margin = new Padding(0, 0, inset, 0);
                    groupWidth += view.Width + view.Margin.Horizontal;
                }
                onlineViewSwitch3140.Padding = new Padding(inset);
                onlineViewSwitch3140.Width = Math.Min(Math.Max(1, width - onlineViewSwitch3140.Margin.Horizontal), groupWidth);
                onlineViewSwitch3140.Height = onlineViewSwitch3140.GetPreferredSize(new Size(onlineViewSwitch3140.Width, 0)).Height;
                onlineViewSwitch3140.BackColor = StudioTheme.Input;
            }
            int x = 0, rowHeight = 0, height = 0;
            foreach (Control control in onlineViewCommands312.Controls)
            {
                // Commands remain present when the whole tab is hidden. The
                // effective Visible property must not erase the startup budget.
                var button = control as Button;
                if (button != null)
                {
                    SizeCatalogCompactButton39(button);
                    button.Margin = new Padding(button.Margin.Left, ScaleCatalog39(4), button.Margin.Right, button.Margin.Bottom);
                }
                int itemWidth = control.Width + control.Margin.Horizontal;
                int itemHeight = control.Height + control.Margin.Vertical;
                if (x > 0 && x + itemWidth > width) { height += rowHeight; x = 0; rowHeight = 0; }
                x += itemWidth; rowHeight = Math.Max(rowHeight, itemHeight);
            }
            return height + rowHeight;
        }

        private int ArrangeCatalogImport312(int width)
        {
            int gap = ScaleCatalog39(8), loadWidth = CatalogActionWidth312(onlineUrlLoad), fileWidth = CatalogActionWidth312(onlineOpenFile);
            bool stacked = width < loadWidth + fileWidth + ScaleCatalog39(240);
            int actions = Math.Max(CatalogActionHeight312(onlineUrlLoad), CatalogActionHeight312(onlineOpenFile)) + gap;
            onlineImportRows39.SuspendLayout();
            try
            {
                onlineImportRows39.ColumnStyles[1].Width = loadWidth + gap; onlineImportRows39.ColumnStyles[2].Width = fileWidth;
                onlineImportRows39.SetColumnSpan(onlineUrl, stacked ? 3 : 1);
                onlineImportRows39.SetCellPosition(onlineUrlLoad, new TableLayoutPanelCellPosition(1, stacked ? 1 : 0));
                onlineImportRows39.SetCellPosition(onlineOpenFile, new TableLayoutPanelCellPosition(2, stacked ? 1 : 0));
                onlineUrl.Margin = new Padding(0, ScaleCatalog39(4), stacked ? 0 : gap, gap);
                onlineUrlLoad.Margin = new Padding(0, 0, gap, gap); onlineOpenFile.Margin = new Padding(0, 0, 0, gap);
                onlineImportRows39.RowStyles[0].Height = stacked ? onlineUrl.PreferredSize.Height + onlineUrl.Margin.Vertical : actions;
                onlineImportRows39.RowStyles[1].Height = stacked ? actions : 0;
                onlineUrlHint.MaximumSize = Size.Empty;
                onlineUrlHint.Margin = new Padding(0, 0, 0, gap);
                int hintHeight = TextRenderer.MeasureText(onlineUrlHint.Text, onlineUrlHint.Font, new Size(width, int.MaxValue),
                    TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height + gap;
                onlineImportRows39.RowStyles[2].Height = hintHeight;
                return (int)onlineImportRows39.RowStyles.Cast<RowStyle>().Sum(row => row.Height);
            }
            finally { onlineImportRows39.ResumeLayout(true); }
        }

        private int ArrangeCatalogFooter312(int width)
        {
            int gap = ScaleCatalog39(8), refreshWidth = CatalogActionWidth312(onlineRefresh), detailsWidth = CatalogActionWidth312(onlineStatusDetails);
            bool stacked = width < refreshWidth + detailsWidth + ScaleCatalog39(300);
            int statusHeight = Math.Max(ScaleCatalog39(StudioTheme.Compact ? 32 : 36), onlineStatus.Font.Height * 2 + ScaleCatalog39(4));
            int actionsHeight = Math.Max(CatalogActionHeight312(onlineRefresh), CatalogActionHeight312(onlineStatusDetails)) + ScaleCatalog39(4);
            onlineStatusRow312.SuspendLayout(); onlineFooter312.SuspendLayout();
            try
            {
                onlineStatus.MinimumSize = Size.Empty; onlineStatus.Margin = new Padding(0, 0, stacked ? 0 : gap, 0);
                onlineStatusRow312.ColumnStyles[1].Width = refreshWidth + gap; onlineStatusRow312.ColumnStyles[2].Width = detailsWidth;
                onlineStatusRow312.SetColumnSpan(onlineStatus, stacked ? 3 : 1);
                onlineStatusRow312.SetCellPosition(onlineRefresh, new TableLayoutPanelCellPosition(1, stacked ? 1 : 0));
                onlineStatusRow312.SetCellPosition(onlineStatusDetails, new TableLayoutPanelCellPosition(2, stacked ? 1 : 0));
                onlineStatusRow312.RowStyles[0].Height = stacked ? statusHeight : Math.Max(statusHeight, actionsHeight);
                onlineStatusRow312.RowStyles[1].Height = stacked ? actionsHeight : 0;
                int statusTotal = (int)onlineStatusRow312.RowStyles.Cast<RowStyle>().Sum(row => row.Height);
                onlinePlayerHost3170.Margin = new Padding(0, gap, 0, gap);
                int measuredPlayerHeight = onlinePlayerBar312.GetPreferredSize(new Size(width, 0)).Height;
                var playerSize = new Size(width, Math.Max(1, measuredPlayerHeight));
                if (onlinePlayerHost3170.MaximumSize != playerSize)
                    onlinePlayerHost3170.MaximumSize = playerSize;
                var playerBounds = new Rectangle(Point.Empty, playerSize);
                if (onlinePlayerBar312.Bounds != playerBounds) onlinePlayerBar312.Bounds = playerBounds;
                if (onlinePlayerHost3170.Size != playerSize) onlinePlayerHost3170.Size = playerSize;
                int playerHeight = measuredPlayerHeight + onlinePlayerHost3170.Margin.Vertical;
                int recoveryHeight = ArrangeOnlineIssueActions3130(width);
                onlineFooter312.RowStyles[0].Height = playerHeight; onlineFooter312.RowStyles[1].Height = statusTotal;
                onlineFooter312.RowStyles[2].Height = recoveryHeight;
                return playerHeight + statusTotal + recoveryHeight;
            }
            finally { onlineFooter312.ResumeLayout(true); onlineStatusRow312.ResumeLayout(true); }
        }

        private int CatalogBrowserMinimum312()
        {
            return Math.Max(ScaleCatalog39(440), onlineSiteHost.Controls.OfType<Form>()
                .Select(form => form.MinimumSize.Height).DefaultIfEmpty(0).Max());
        }

        private void ArrangeCatalogViewport312()
        {
            if (onlineCompactRoot3180 != null) { ArrangeCompactOnlineCatalog3180(); return; }
            if (onlineLayoutBusy312 || onlineCatalog39Layout == null || onlinePlayerBar312 == null
                || onlineCatalogViewport3163 == null || isClosing) return;
            onlineLayoutBusy312 = true;
            try
            {
                int footerWidth = Math.Max(1, MidiFilesTabPage.ClientSize.Width - MidiFilesTabPage.Padding.Horizontal
                    - onlineFooter312.Padding.Horizontal);
                int footerHeight = ArrangeCatalogFooter312(footerWidth) + onlineFooter312.Padding.Vertical;
                if (onlineFooter312.Height != footerHeight) onlineFooter312.Height = footerHeight;
                MidiFilesTabPage.PerformLayout();
                // Adding/removing the inner scrollbar changes the available
                // width. Settle that change before measuring wrapped rows for
                // the final time; a reentrant SizeChanged cannot do it for us.
                for (int pass = 0; pass < 3; pass++)
                {
                    int width = CatalogViewportWidth312();
                    bool site = onlineSiteHost.Visible;
                    int bodyMinimum = site ? CatalogBrowserMinimum312() : ScaleCatalog39(180);
                    onlineCatalog39Layout.SuspendLayout();
                    try
                    {
                        // Native filters and pagination have no meaning inside
                        // the website. Their controls/state return on the
                        // single-click Catalog/Saved view switch.
                        onlineSearchRows39.Visible = !site; onlinePager.Visible = !site;
                        onlineImportRows39.Visible = onlineImportExpanded312;
                        ArrangeOnlineDetailCard();
                        int search = site ? 0 : ArrangeCatalogSearch312(width);
                        int commands = MeasureCatalogCommands312(width) + onlineViewCommands312.Margin.Vertical;
                        var commandsMaximum = new Size(width, Math.Max(1, commands - onlineViewCommands312.Margin.Vertical));
                        if (onlineViewCommands312.MaximumSize != commandsMaximum)
                            onlineViewCommands312.MaximumSize = commandsMaximum;
                        int pager = site ? 0 : (int)onlinePager.RowStyles.Cast<RowStyle>().Sum(row => row.Height) + onlinePager.Margin.Vertical;
                        int import = onlineImportExpanded312 ? ArrangeCatalogImport312(width) + onlineImportRows39.Margin.Vertical : 0;
                        // The former footer row stays empty, so it contributes
                        // no duplicate space to the scrolling content.
                        int[] heights = { search, commands, 0, pager, import, 0 };
                        for (int row = 0; row < heights.Length; row++) if (row != 2) onlineCatalog39Layout.RowStyles[row].Height = heights[row];
                        // Embedded browsers measure status/actions plus a real
                        // 320dp viewport. Both browser forms can be owned here;
                        // their maximum is safe during a hidden view transition.
                        onlineViewHost.MinimumSize = new Size(0, bodyMinimum);
                        int minimumHeight = onlineCatalog39Layout.Padding.Vertical + heights.Sum() + bodyMinimum;
                        int height = Math.Max(minimumHeight,
                            onlineCatalogViewport3163.ClientSize.Height - onlineCatalogViewport3163.Padding.Vertical);
                        onlineCatalog39Layout.MinimumSize = Size.Empty;
                        var maximum = new Size(width + onlineCatalog39Layout.Padding.Horizontal, height);
                        if (onlineCatalog39Layout.MaximumSize != maximum)
                            onlineCatalog39Layout.MaximumSize = maximum;
                        onlineCatalog39Layout.Height = height;
                        onlineCatalogViewport3163.AutoScrollMinSize = new Size(0,
                            minimumHeight + onlineCatalogViewport3163.Padding.Vertical);
                        ArrangeOnlineSelectionText312(); ResizeOnlineColumns();
                    }
                    finally { onlineCatalog39Layout.ResumeLayout(true); }
                    if (width == CatalogViewportWidth312() && (!site || bodyMinimum == CatalogBrowserMinimum312())) break;
                }
            }
            finally { onlineLayoutBusy312 = false; }
        }

        private void ArrangeOnlineSelectionText312()
        {
            if (onlineSelectedInformation312 == null) return;
            int width = Math.Max(100, onlineSelectedInformation312.ClientSize.Width - 4);
            onlineSelectedFacts.MaximumSize = new Size(width, 0);
            int summaryWidth = Math.Max(60, width - (int)onlineSelectedInformation312.ColumnStyles[0].Width - 8);
            foreach (Label label in new[] { onlineSelectedTitle, onlineSelectedAuthor })
            {
                int measured = TextRenderer.MeasureText(label.Text, label.Font, new Size(summaryWidth, int.MaxValue),
                    TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height;
                int height = Math.Max(label.Font.Height, Math.Min(measured, label.Font.Height * (label == onlineSelectedTitle ? 3 : 2)));
                if (label.Height != height) label.Height = height;
            }
        }

        private void ArrangeOnlineDetailCard()
        {
            if (onlineCompactRoot3180 != null) { ArrangeCompactOnlineDetails3180(); return; }
            if (onlineNativeBody == null || onlineNativeBody.IsDisposed) return;
            int width = CatalogViewportWidth312();
            bool show = onlineDetailsOverride39 ?? (width >= ScaleCatalog39(840));
            if (width < ScaleCatalog39(620)) show = false;
            bool stackActions = !show && width < ScaleCatalog39(560);
            onlineNativeBody.SuspendLayout(); onlinePager.SuspendLayout(); onlineDetailsActions.SuspendLayout();
            try
            {
                onlineCard.Visible = show;
                onlineNativeBody.ColumnStyles[1].Width = show ? ScaleCatalog39(268) : 0;
                onlineCard.Margin = new Padding(ScaleCatalog39(12), 0, 0, 0);
                if (show && onlineDetailsActions.Parent != onlineCard) onlineCard.Controls.Add(onlineDetailsActions, 0, 1);
                if (show) onlineCard.SetColumnSpan(onlineDetailsActions, 1);
                while (onlinePager.RowStyles.Count < 3) onlinePager.RowStyles.Add(new RowStyle(SizeType.Absolute));
                onlinePager.RowCount = 3;
                if (!show)
                {
                    if (onlineDetailsActions.Parent != onlinePager) onlinePager.Controls.Add(onlineDetailsActions, 0, 2);
                    onlinePager.SetCellPosition(onlineDetailsActions, new TableLayoutPanelCellPosition(0, 2));
                    onlinePager.SetColumnSpan(onlineDetailsActions, 5);
                }
                Control[] actions = { onlineLoad, onlineCardPreviewButton, onlineAddToPlaylist };
                while (onlineDetailsActions.RowStyles.Count < 3) onlineDetailsActions.RowStyles.Add(new RowStyle(SizeType.Absolute));
                onlineDetailsActions.RowCount = 3;
                int actionHeight = actions.Cast<Button>().Max(CatalogActionHeight312) + ScaleCatalog39(6);
                for (int i = 0; i < actions.Length; i++)
                {
                    onlineDetailsActions.SetColumnSpan(actions[i], stackActions ? 6 : show ? i == 0 ? 6 : 3 : 2);
                    int column = stackActions ? 0 : show ? i == 2 ? 3 : 0 : i * 2;
                    int row = stackActions ? i : show && i > 0 ? 1 : 0;
                    onlineDetailsActions.SetCellPosition(actions[i], new TableLayoutPanelCellPosition(column, row));
                    onlineDetailsActions.RowStyles[i].SizeType = SizeType.Absolute;
                    onlineDetailsActions.RowStyles[i].Height = i < (stackActions ? 3 : show ? 2 : 1) ? actionHeight : 0;
                }
                int actionsTotal = actionHeight * (stackActions ? 3 : show ? 2 : 1);
                onlineDetailsActions.Height = actionsTotal;
                onlineCard.RowStyles[1].SizeType = SizeType.Absolute; onlineCard.RowStyles[1].Height = show ? actionsTotal : 0;

                int gap = ScaleCatalog39(8), previousWidth = CatalogActionWidth312(onlinePrevious, 34), nextWidth = CatalogActionWidth312(onlineNext, 34);
                int pageWidth = TextRenderer.MeasureText(onlinePageLabel.Text, onlinePageLabel.Font).Width + gap * 2;
                int appendWidth = TextRenderer.MeasureText(onlineAppend.Text, onlineAppend.Font).Width + ScaleCatalog39(24) + gap;
                bool stackAppend = width < previousWidth + nextWidth + pageWidth + appendWidth + ScaleCatalog39(96);
                onlinePager.ColumnStyles[0].SizeType = onlinePager.ColumnStyles[1].SizeType = onlinePager.ColumnStyles[2].SizeType
                    = onlinePager.ColumnStyles[4].SizeType = SizeType.Absolute;
                onlinePager.ColumnStyles[0].Width = previousWidth + gap;
                onlinePager.ColumnStyles[1].Width = pageWidth;
                onlinePager.ColumnStyles[2].Width = nextWidth + gap;
                onlinePager.ColumnStyles[4].Width = stackAppend ? 0 : appendWidth;
                onlinePageLabel.MinimumSize = Size.Empty; onlinePageLabel.AutoSize = false;
                onlinePageLabel.Margin = Padding.Empty;
                onlineAppend.AutoSize = false; onlineAppend.Dock = DockStyle.Fill; onlineAppend.Margin = new Padding(gap, 0, 0, 0);
                onlinePager.SetColumnSpan(onlineAppend, stackAppend ? 5 : 1);
                onlinePager.SetCellPosition(onlineAppend, new TableLayoutPanelCellPosition(stackAppend ? 0 : 4, stackAppend ? 1 : 0));
                onlinePager.SetColumnSpan(onlineSortScope39, stackAppend ? 2 : 1);
                int navigationHeight = Math.Max(Math.Max(CatalogActionHeight312(onlinePrevious), CatalogActionHeight312(onlineNext)),
                    Math.Max(onlinePageLabel.Font.Height, onlineAppend.Font.Height) + gap) + ScaleCatalog39(4);
                onlinePager.RowStyles[0].Height = navigationHeight;
                onlinePager.RowStyles[1].Height = stackAppend ? onlineAppend.Font.Height + gap : 0;
                onlinePager.RowStyles[2].Height = show ? 0 : actionsTotal;
                onlinePager.Height = (int)onlinePager.RowStyles.Cast<RowStyle>().Sum(row => row.Height);
                onlineDetailsToggle.Text = show ? "Скрыть сведения" : "Сведения";
                SizeCatalogCompactButton39(onlineDetailsToggle);
            }
            finally { onlineDetailsActions.ResumeLayout(true); onlinePager.ResumeLayout(true); onlineNativeBody.ResumeLayout(true); }
        }

    }
}
