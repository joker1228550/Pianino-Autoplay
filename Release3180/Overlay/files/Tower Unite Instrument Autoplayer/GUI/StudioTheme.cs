using System;
using System.Drawing;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private bool studioLayoutReady;
        private Label studioStateLabel;
        private System.Windows.Forms.Timer studioStateTimer;
        private StudioNavigationButton[] studioNavigation;
        private Label studioNotationHint;
        private Label studioSetupLabel;
        private Button studioOperationCancelButton;
        private Label studioSectionLabel;
        private TableLayoutPanel studioHeader, studioFrame, studioHomeGrid, studioActionGrid;
        private FlowLayoutPanel studioNavigationPanel;
        private TableLayoutPanel studioCompositionGrid;
        private string studioOutputDetails;
        private ComboBox studioExecutionScope;
        private bool applyingStudioDensity;
        private bool arrangingStudioShell312;
        private readonly Label customizationStatusLabel = new Label { Name = "CustomizationStatusLabel", AutoEllipsis = true };

        private void InitializeStudioLayout()
        {
            if (studioLayoutReady) return;
            studioLayoutReady = true;
            SuspendLayout();
            try
            {
                Text = "Pianino Studio";
                MinimumSize = new Size(1024, 640);
                Rectangle work = Screen.FromControl(this).WorkingArea;
                ClientSize = new Size(Math.Min(1180, Math.Max(980, work.Width - 90)),
                    Math.Min(760, Math.Max(580, work.Height - 105)));
                StartPosition = FormStartPosition.CenterScreen;
                AutoScaleMode = AutoScaleMode.Dpi;
                DoubleBuffered = true;

                var frame = studioFrame = Grid(2, 2);
                frame.Name = "StudioShell312";
                frame.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 192));
                frame.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
                frame.Margin = Padding.Empty;
                frame.Padding = Padding.Empty;
                frame.RowStyles.Add(new RowStyle(SizeType.Absolute, 72));
                frame.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
                DensityRow(frame, 0, 64, 72);
                var header = studioHeader = Grid(5, 1);
                header.Name = "StudioHeader312";
                header.Padding = new Padding(24, 12, 16, 12);
                header.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 168));
                header.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
                header.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 168));
                header.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 0));
                header.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 140));
                var title = new Label { Name = "StudioBrandLabel", Text = "PIANINO", Dock = DockStyle.Fill,
                    Font = StudioTheme.BrandFont, TextAlign = ContentAlignment.MiddleLeft, Margin = Padding.Empty };
                StudioTheme.Brand(title);
                studioSectionLabel = new Label { Name = "StudioSectionLabel", Text = "Студия", Dock = DockStyle.Fill,
                    TextAlign = ContentAlignment.MiddleLeft, AutoEllipsis = true, Margin = new Padding(16, 0, 8, 0) };
                studioStateLabel = new Label { Name = "StudioStateLabel", Text = "●  Готово", Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleRight, AutoEllipsis = true };
                StudioTheme.Heading(studioSectionLabel, true); StudioTheme.Secondary(studioStateLabel);
                studioOperationCancelButton = new StudioButton { Name = "StudioOperationCancelButton", Text = "Отмена", Dock = DockStyle.Fill, Visible = false };
                studioOperationCancelButton.Click += async (sender, args) =>
                {
                    try
                    {
                        // Cancel both the in-flight read and a newer debounced
                        // query waiting behind it. A late response must not restart
                        // catalog work after the user pressed the global Cancel.
                        CancelOnlineCatalogRequest();
                        await StopManagedPlaybackAsync();
                    }
                    catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось завершить операцию: " + error.Message, true); }
                };
                header.Controls.Add(title, 0, 0); header.Controls.Add(studioSectionLabel, 1, 0);
                header.Controls.Add(studioStateLabel, 2, 0); header.Controls.Add(studioOperationCancelButton, 3, 0);
                AddFill(header, workbenchMenuButton, 4, 0);
                header.Paint += (sender, args) =>
                {
                    using (var pen = new Pen(StudioTheme.SubtleBorder))
                        args.Graphics.DrawLine(pen, 0, Math.Max(0, header.Height - 1), header.Width, Math.Max(0, header.Height - 1));
                };
                frame.Controls.Add(header, 0, 0);
                frame.SetColumnSpan(header, 2);

                Controls.Remove(tabControl1);
                tabControl1.Dock = DockStyle.Fill;
                tabControl1.Margin = Padding.Empty;
                tabControl1.Alignment = TabAlignment.Top;
                tabControl1.Appearance = TabAppearance.FlatButtons;
                tabControl1.SizeMode = TabSizeMode.Fixed;
                tabControl1.ItemSize = new Size(1, 1);
                tabControl1.Padding = Point.Empty;
                tabControl1.TabStop = false;
                tabControl1.Multiline = false;
                InitializeSongRecognitionNavigation3170();
                string[] names = { "Студия", "Настройки", "Ноты и паузы", "Импорт", "Каталог нот", "Источники нот", "Каталог MIDI", "Предпросмотр", SongRecognitionPageTitle3171 };
                var navigation = studioNavigationPanel = new StudioBufferedFlowLayoutPanel3163 { Name = "StudioNavigation", Dock = DockStyle.Fill, FlowDirection = FlowDirection.TopDown,
                    WrapContents = false, AutoScroll = true, Margin = Padding.Empty, Padding = new Padding(8, 12, 8, 12) };
                quickActionsButton3140.Margin = new Padding(0, 0, 0, 12);
                quickActionsButton3140.TabIndex = 0; navigation.Controls.Add(quickActionsButton3140);
                studioNavigation = new StudioNavigationButton[names.Length];
                for (int i = 0; i < tabControl1.TabPages.Count; i++)
                {
                    tabControl1.TabPages[i].Text = names[i];
                    tabControl1.TabPages[i].Padding = new Padding(16);
                    int index = i;
                    StudioNavigationGlyph3140[] icons = { StudioNavigationGlyph3140.Studio, StudioNavigationGlyph3140.Settings,
                        StudioNavigationGlyph3140.Rhythm, StudioNavigationGlyph3140.Import, StudioNavigationGlyph3140.Sheet,
                        StudioNavigationGlyph3140.Sources, StudioNavigationGlyph3140.Catalog, StudioNavigationGlyph3140.Preview,
                        StudioNavigationGlyph3140.SongRecognition };
                    var button = new StudioNavigationButton { Name = "NavigationPage" + i, Text = names[i], AccessibleName = names[i], Number = i + 1,
                        NavigationGlyph = icons[i],
                        Width = 176, Height = 48, Margin = new Padding(0, 0, 0, 4), FlatStyle = FlatStyle.Flat, TabIndex = i };
                    button.Click += (sender, args) => tabControl1.SelectedIndex = index;
                    studioNavigation[i] = button;
                }
                // Preserve stable page indices used by the transport while the
                // visible order follows the user's explicit Studio → MIDI rule.
                int[] navigationOrder = { 0, 6, 4, 3, 8, 7, 1, 2, 5 };
                for (int order = 0; order < navigationOrder.Length; order++)
                {
                    if (order == 0 || order == 3 || order == 8)
                    {
                        var caption = new Label { Name = "NavigationGroup" + order,
                            Text = order == 0 ? "Музыка" : order == 3 ? "Инструменты" : "Справка",
                            Width = 176, Height = 28, Margin = Padding.Empty, Padding = new Padding(16, 4, 0, 0) };
                        StudioTheme.Secondary(caption, true); navigation.Controls.Add(caption);
                    }
                    var button = studioNavigation[navigationOrder[order]]; button.TabIndex = order + 1;
                    navigation.Controls.Add(button);
                }
                tabControl1.SelectedIndexChanged += (sender, args) => UpdateStudioNavigation();
                frame.Controls.Add(navigation, 0, 1);
                frame.Controls.Add(tabControl1, 1, 1);
                Controls.Add(frame);
                frame.SizeChanged += (sender, args) => ArrangeStudioShell312();
                navigation.ClientSizeChanged += (sender, args) => ArrangeStudioShell312();

                LayoutStudioHome();
                LayoutStudioImport();
                LayoutStudioSettings();
                LayoutStudioCustomization();
                LayoutStudioCatalog();
                LayoutStudioPiano();
                notesTitleLabel.Text = "Нотные записи для импорта";
                site1NameLabel.Text = "Virtual Piano";
                site1DescLabel.Text = "Найдите композицию в разделе «Импорт» или «Каталог». Также можно вставить ссылку на страницу нот.";
                site2NameLabel.Text = "Форум Tower Unite";
                site2DescLabel.Text = "Скопируйте нотную запись из сообщения на форуме и вставьте её в разделе «Импорт» → «Вставить ноты».";
                site3NameLabel.Text = "Подборка Virtual Piano в Trello";
                site3DescLabel.Text = "Откройте подборку и скопируйте текст нужной композиции в раздел «Импорт».";
                midiFilesTitleLabel.Text = "Источники MIDI-файлов";
                midiSite1NameLabel.Text = "MIDI Find";
                midiSite2NameLabel.Text = "BitMidi";
                midiSite3NameLabel.Text = "Online Sequencer";
                midiSite1DescLabel.Text = midiSite2DescLabel.Text = "Сохраните MIDI-файл на компьютер, затем откройте «Импорт» → «MIDI файл…». При загрузке можно выбрать нужные дорожки.";
                midiSite3DescLabel.Text = "Сохраните композицию в формате MIDI и откройте полученный файл в разделе «Импорт».";
                InitializeSheetSources3170();
                LayoutReferencePage(MidiFilesTabPage, midiFilesTitleLabel,
                    new[] { midiSite1NameLabel, midiSite2NameLabel, midiSite3NameLabel },
                    new[] { midiSite1DescLabel, midiSite2DescLabel, midiSite3DescLabel },
                    new[] { OpenMidiFindSiteButton, OpenBitMidiSiteButton, OpenOnlineSequencerSiteButton });

                foreach (TabPage page in new[] { MainTabPage, SettingsTabPage, CustomizeTabButton, VirtualPianoTabPage, GenreTabPage, PianoOnlineTabPage, NotesTabPage })
                    NormalizeActionRows39(page);
                StudioTheme.Apply(this);
                navigation.BackColor = StudioTheme.Background;
                foreach (var button in studioNavigation) button.FlatAppearance.BorderSize = 0;
                UpdateStudioNavigation();
                title.Font = StudioTheme.BrandFont;
                foreach (Control item in navigation.Controls) if (item is Label) item.ForeColor = StudioTheme.Muted;
                StudioTheme.Primary(PlayButton);
                StudioTheme.Primary(PianoOnlineStartButton);
                StudioTheme.Primary(VPImportMidiButton);
                StudioTheme.Stop(StopButton);
                StudioTheme.Stop(PianoOnlineStopButton);
                ErrorLabel.ForeColor = StudioTheme.Error;
                NoteTextBox.Font = StudioTheme.NoteFont;
                StudioTheme.Heading(MainSongMetaLabel);
                PianoOnlineNoteTextBox.Font = StudioTheme.NoteFont;
                LoadButton.Text = "Открыть";
                SaveButton.Text = "Сохранить в файл…";
                SaveButton.AccessibleName = "Сохранить композицию в файл";
                SaveButton.AccessibleDescription = "Открывает выбор файла для сохранения текущей композиции. Чтобы добавить её в плейлист, нажмите «Сохранить в плейлист».";
                toolTip1.SetToolTip(SaveButton, SaveButton.AccessibleDescription);
                ClearNotesButton.Text = "Очистить";
                PlaylistStatusLabel.Text = "Откройте MIDI или текстовые ноты. " + startKey + " — играть, " + pauseKey + " — пауза, " + stopKey + " — стоп. Прослушивание — в мониторе клавиш.";
                MainSongCoverPictureBox.Paint += DrawCoverPlaceholder;
                ArrangeStudioShell312();
                studioStateTimer = new System.Windows.Forms.Timer { Interval = 250 };
                studioStateTimer.Tick += (s, e) =>
                {
                    RefreshStudioOperationState3180();
                    RefreshSettingsAvailability311();
                    studioNotationHint.Visible = !ErrorLabel.Visible;
                    studioNotationHint.Text = Autoplayer.IsTimedSong
                        ? "MIDI · Текст защищён"
                        : "Аккорд: [ноты] · Пауза: ;";
                };
                studioStateTimer.Start();
                if (Environment.OSVersion.Platform == PlatformID.Win32NT) RegisterWindowsDpi39();
                Disposed += (s, e) => { studioStateTimer.Stop(); studioStateTimer.Dispose(); };
            }
            finally { ResumeLayout(true); }
        }

        private void RefreshStudioOperationState3180()
        {
            if (IsDisposed || studioOperationCancelButton == null || studioStateLabel == null) return;
            bool playing = IsAnythingPlaying();
            bool catalogBusy = onlineCatalogReadCancellation != null || onlineAutomaticPending;
            studioStateLabel.Text = isClosing ? "●  Завершение…" : importBusy || catalogBusy ? "●  Загрузка…"
                : (IsLocalPreviewActive || IsSongRecognitionPreviewActive3170) ? "●  Прослушивание" : playing ? "●  Воспроизведение" : "●  Готово";
            studioStateLabel.ForeColor = playing || importBusy || catalogBusy ? StudioTheme.Accent : StudioTheme.Muted;
            studioOperationCancelButton.Text = playing ? "Стоп" : "Отмена";
            studioOperationCancelButton.Enabled = !isClosing;
            // The busy-state transition must expose cancellation immediately,
            // before awaiting work; the 250ms status timer is only a refresh.
            studioOperationCancelButton.Visible = importBusy || catalogBusy || playing;
        }

        private void UpdateStudioNavigation()
        {
            if (studioNavigation == null) return;
            if (studioSectionLabel != null && tabControl1.SelectedTab != null)
                studioSectionLabel.Text = tabControl1.SelectedTab.Text;
            for (int i = 0; i < studioNavigation.Length; i++)
            {
                studioNavigation[i].Selected = i == tabControl1.SelectedIndex;
            }
        }

        private void ArrangeStudioShell312()
        {
            if (neonShell3180 != null) { ArrangeNeonStudio3180(); return; }
            if (arrangingStudioShell312 || studioFrame == null || studioHeader == null || studioNavigation == null
                || studioNavigationPanel == null || IsDisposed) return;
            arrangingStudioShell312 = true;
            try
            {
                float scale = StudioDpiScale39;
                Func<int, int> px = value => StudioVisuals312.Scale(value, scale);
                studioNavigationPanel.Padding = new Padding(px(8), px(12), px(8), px(12));
                int scrollbarWidth = Math.Max(SystemInformation.VerticalScrollBarWidth,
                    Math.Max(0, studioNavigationPanel.Width - studioNavigationPanel.ClientSize.Width));
                int navigationWidth = studioNavigation.Max(button => button.GetPreferredSize(Size.Empty).Width + button.Margin.Horizontal);
                navigationWidth = Math.Max(navigationWidth, quickActionsButton3140.GetPreferredSize(Size.Empty).Width
                    + quickActionsButton3140.Margin.Horizontal);
                // Reserve the scrollbar gutter even at a tall window so its
                // later appearance cannot move the content column. Preferred
                // navigation width already includes both normal/selected fonts.
                int sidebar = Math.Max(px(StudioTheme.Compact ? 184 : 192),
                    navigationWidth + studioNavigationPanel.Padding.Horizontal + scrollbarWidth);
                // Suspend the owners of these cells, not just the outer Form.
                // Finish the frame/header before measuring the navigation's
                // actual client width and possible scrollbar below.
                studioFrame.SuspendLayout(); studioHeader.SuspendLayout();
                try
                {
                    studioFrame.ColumnStyles[0].Width = sidebar;
                    studioHeader.Padding = new Padding(px(24), px(12), px(16), px(12));
                    studioSectionLabel.Margin = new Padding(px(16), 0, px(8), 0);
                    studioHeader.ColumnStyles[2].Width = px(168);
                    studioHeader.ColumnStyles[3].Width = Math.Max(px(96), studioOperationCancelButton.GetPreferredSize(Size.Empty).Width + px(8));
                    studioHeader.ColumnStyles[4].Width = Math.Max(px(140), workbenchMenuButton.GetPreferredSize(Size.Empty).Width + px(8));
                    var brand = studioHeader.Controls.OfType<Label>().FirstOrDefault(label => label.Name == "StudioBrandLabel");
                    if (brand != null && !Equals(brand.Font, StudioTheme.BrandFont)) brand.Font = StudioTheme.BrandFont;
                    int brandWidth = Math.Max(1, sidebar - studioHeader.Padding.Left);
                    if (brand != null)
                    {
                        // At a narrow window with enlarged text, the sidebar's
                        // full width leaves avoidable empty space after PIANINO.
                        // Give that space to complete page headings, reserving
                        // the same widest heading for every navigation state.
                        // Status and Stop/Cancel keep their stable existing slots.
                        var flags = TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix;
                        int headingWidth = tabControl1.TabPages.Cast<TabPage>().Max(page =>
                            TextRenderer.MeasureText(page.Text, studioSectionLabel.Font, Size.Empty, flags).Width)
                            + studioSectionLabel.Margin.Horizontal + px(4);
                        int minimumBrand = TextRenderer.MeasureText(brand.Text, brand.Font, Size.Empty, flags).Width
                            + brand.Margin.Horizontal + px(4);
                        int fixedActions = (int)Math.Ceiling(studioHeader.ColumnStyles[2].Width
                            + studioHeader.ColumnStyles[3].Width + studioHeader.ColumnStyles[4].Width);
                        int availableBrand = studioFrame.ClientSize.Width - studioHeader.Padding.Horizontal - fixedActions - headingWidth;
                        brandWidth = Math.Max(minimumBrand, Math.Min(brandWidth, availableBrand));
                    }
                    studioHeader.ColumnStyles[0].Width = brandWidth;
                }
                finally { studioFrame.ResumeLayout(false); studioHeader.ResumeLayout(false); }
                studioFrame.PerformLayout(); studioHeader.PerformLayout();
                if (studioCompositionGrid != null && studioCompositionGrid.ColumnStyles.Count > 2)
                    studioCompositionGrid.ColumnStyles[2].Width = px(188);
                // The sidebar already reserves this gutter from the measured
                // caption width. Keep child widths independent of the current
                // AutoScroll client rectangle: otherwise the wide, unscrolled
                // children can become the cached horizontal extent while the
                // vertical scrollbar is appearing during a resize.
                int width = Math.Max(1, studioNavigationPanel.Width
                    - studioNavigationPanel.Padding.Horizontal - scrollbarWidth);
                studioNavigationPanel.SuspendLayout();
                try
                {
                    foreach (Control item in studioNavigationPanel.Controls)
                    {
                        item.Margin = item == quickActionsButton3140 ? new Padding(0, 0, 0, px(12))
                            : item is StudioNavigationButton ? new Padding(0, 0, 0, px(4)) : Padding.Empty;
                        item.Size = new Size(Math.Max(1, width - item.Margin.Horizontal),
                            px(item is Button ? StudioTheme.Compact ? 40 : 48 : 28));
                        if (item is Label) item.Padding = new Padding(px(16), px(4), 0, 0);
                    }
                }
                finally { studioNavigationPanel.ResumeLayout(true); }
                foreach (TabPage page in tabControl1.TabPages)
                    page.Padding = new Padding(px(StudioTheme.Compact || page == MainTabPage && studioCompactViewport3150 ? 12 : 16));
            }
            finally { arrangingStudioShell312 = false; }
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        private void RegisterWindowsDpi39()
        { DpiChanged += (s, e) => { if (IsHandleCreated && !isClosing) BeginInvoke((MethodInvoker)ApplyStudioDensity39); }; }

        private void DrawCoverPlaceholder(object sender, PaintEventArgs e)
        {
            var picture = (PictureBox)sender;
            if (picture.Image != null) return;
            SquareCoverHost.DrawPlaceholder(picture, e.Graphics);
        }

        private void DrawStudioTab(object sender, DrawItemEventArgs e)
        {
            bool selected = e.Index == tabControl1.SelectedIndex;
            Rectangle rect = tabControl1.GetTabRect(e.Index);
            using (var background = new SolidBrush(selected ? StudioTheme.Panel : StudioTheme.Background)) e.Graphics.FillRectangle(background, rect);
            if (selected) using (var accent = new SolidBrush(StudioTheme.Accent)) e.Graphics.FillRectangle(accent, rect.Left, rect.Top + 9, 3, rect.Height - 18);
            TextRenderer.DrawText(e.Graphics, (e.Index + 1).ToString("00"), StudioTheme.NavigationNumberFont,
                new Rectangle(rect.Left + 14, rect.Top, 25, rect.Height), StudioTheme.Muted,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter);
            TextRenderer.DrawText(e.Graphics, tabControl1.TabPages[e.Index].Text,
                selected ? StudioTheme.StrongFont : StudioTheme.BodyFont,
                new Rectangle(rect.Left + 43, rect.Top, rect.Width - 49, rect.Height), selected ? StudioTheme.Accent : StudioTheme.Text,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
        }

        private void LayoutStudioHome()
        {
            MainTabPage.Controls.Clear(); groupBox1.Controls.Clear();
            var root = studioHomeGrid = Grid(1, 5);
            AbsoluteRows(root, 72, 48); root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); AbsoluteRows(root, 48, 52);
            DensityRow(root, 0, 64, 72); DensityRow(root, 1, 42, 48);
            DensityRow(root, 3, 42, 48); DensityRow(root, 4, 54, 54);

            var composition = studioCompositionGrid = Grid(3, 1);
            composition.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 88));
            composition.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            composition.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 188));
            composition.Controls.Add(new SquareCoverHost(MainSongCoverPictureBox), 0, 0);
            AddFill(composition, CreateStudioTitleGuide39(MainSongMetaLabel), 1, 0); MainSongMetaLabel.TextAlign = ContentAlignment.MiddleLeft;
            MainSongMetaLabel.AutoEllipsis = true; MainSongMetaLabel.Padding = new Padding(8, 0, 4, 0);
            MainSongMetaLabel.TextChanged += (sender, args) => toolTip1.SetToolTip(MainSongMetaLabel, MainSongMetaLabel.Text);
            AddFill(composition, OutputStatusLabel, 2, 0); OutputStatusLabel.AutoEllipsis = false;
            OutputStatusLabel.TextAlign = ContentAlignment.MiddleLeft;
            StudioTheme.Secondary(OutputStatusLabel);
            root.Controls.Add(CreateStudioGuideHost39(composition), 0, 0);

            var target = new StudioTargetStrip3150(keyboardTargetLabel, selectGameWindowButton, reconnectGameButton3130, musicWorkspaceButton);
            target.MeasuredHeightChanged += (s, e) => RefreshBoundedPages3122();
            StudioTheme.Secondary(keyboardTargetLabel);
            root.Controls.Add(target, 0, 1);

            var workspace = new SplitContainer { Name = "StudioWorkspaceSplitter", Dock = DockStyle.Fill,
                Margin = Padding.Empty, Orientation = Orientation.Vertical, FixedPanel = FixedPanel.Panel2,
                Size = new Size(900, 450), SplitterWidth = 8, SplitterDistance = 592, Panel1MinSize = 320, Panel2MinSize = 280 };
            var score = studioActionGrid = Grid(1, 3);
            AbsoluteRows(score, 48); score.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); AbsoluteRows(score, 38);
            DensityRow(score, 0, 42, 48);
            DensityRow(score, 2, 44, 48);
            var fileActions = Row(LoadButton, SaveButton, ClearNotesButton, ManualNotationButton);
            fileActions.Name = "StudioFileActions3151";
            fileActions.IncludesControl = control => control != ManualNotationButton
                || isExactMidiDocument || manualConversionBackup != null;
            score.Controls.Add(fileActions, 0, 0);
            score.Controls.Add(CreateStudioScoreHost39(), 0, 1);
            studioNotationHint = new StudioStatusLabel3176 { Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleLeft,
                Text = "Аккорд: [ноты] · Пауза: ;", AutoEllipsis = true, Padding = new Padding(3, 0, 0, 0) };
            StudioTheme.Secondary(studioNotationHint, true);
            var notationFooter = (TableLayoutPanel)CreateStudioNotationFooter39();
            score.Controls.Add(notationFooter, 0, 2);
            groupBox1.Text = "Партитура"; SetGroup(groupBox1, score); workspace.Panel1.Controls.Add(groupBox1);
            Control playlistSection = Card("Плейлист", BuildPlaylistPanel());
            workspace.Panel2.Controls.Add(playlistSection);
            var workspaceViewport = new StudioBufferedPanel3163 { Name = "StudioWorkspaceViewport312", Dock = DockStyle.Fill,
                AutoScroll = true, Margin = Padding.Empty, Padding = new Padding(0, 8, 0, 8) };
            workspace.Dock = DockStyle.Top;
            workspaceViewport.Controls.Add(workspace); root.Controls.Add(workspaceViewport, 0, 2);
            Func<int> scoreMinimumWidth = () =>
            {
                float scale = StudioDpiScale39;
                // Preserve the two main file commands on one row at the
                // splitter limit. Their actual captions/fonts define the
                // width; a fixed 280-pixel limit could add a third row and
                // displace the continuation actions below the viewport.
                int buttonMinimum = StudioVisuals312.Scale(94, scale);
                int commands = Math.Max(buttonMinimum, LoadButton.GetPreferredSize(Size.Empty).Width)
                    + Math.Max(buttonMinimum, SaveButton.GetPreferredSize(Size.Empty).Width)
                    + StudioVisuals312.Scale(16, scale);
                int chrome = Math.Max(0, groupBox1.Width - groupBox1.DisplayRectangle.Width);
                return Math.Max(StudioVisuals312.Scale(280, scale), commands + chrome + score.Padding.Horizontal);
            };
            Func<int> playlistMinimumHeight = () =>
            {
                var panel = (TableLayoutPanel)playlistPanel;
                int actions = playlistManageLayout3151.GetPreferredSize(new Size(Math.Max(1, panel.ClientSize.Width), 0)).Height;
                int fixedRows = FixedRows3122(panel) + actions - (int)Math.Ceiling(panel.RowStyles[2].Height);
                int listBorder = Math.Max(0, PlaylistSongsListBox.Height - PlaylistSongsListBox.ClientSize.Height);
                int listHeight = Math.Max(StudioVisuals312.Scale(64, StudioDpiScale39), PlaylistSongsListBox.ItemHeight + listBorder);
                return playlistSection.Padding.Vertical + panel.Padding.Vertical + fixedRows
                    + PlaylistSongsListBox.Parent.Margin.Vertical + listHeight;
            };
            Func<int> scoreMinimumHeight = () =>
            {
                int actions = fileActions.GetPreferredSize(new Size(Math.Max(1, score.ClientSize.Width), 0)).Height;
                int fixedRows = FixedRows3122(score) + actions - (int)Math.Ceiling(score.RowStyles[0].Height);
                int chrome = Math.Max(0, groupBox1.Height - groupBox1.DisplayRectangle.Height);
                int content = StudioVisuals312.Scale(64, StudioDpiScale39);
                // Empty Studio shows the continuation card in the score area.
                // Wrapped file actions must not squeeze its own heading and
                // action rows into the notation editor's 64-pixel minimum.
                if (studioContinueCard3130.Visible)
                    content = Math.Max(content, studioContinueGrid3130.Height + studioContinueCard3130.Padding.Vertical);
                return chrome + score.Padding.Vertical + fixedRows + score.GetControlFromPosition(0, 1).Margin.Vertical
                    + content;
            };
            bool arrangingWorkspace = false;
            Action arrangeWorkspace = () =>
            {
                if (neonShell3180 != null || arrangingWorkspace || workspace.IsDisposed) return;
                arrangingWorkspace = true;
                bool wasRestoringPane = restoringPane; restoringPane = true;
                try
                {
                    float scale = StudioDpiScale39;
                    workspaceViewport.Padding = new Padding(0, StudioVisuals312.Scale(8, scale), 0, StudioVisuals312.Scale(8, scale));
                    // Whole-button wrapping can add a playlist action row. The
                    // viewport must reserve that measured row plus a usable
                    // list, rather than letting fixed rows consume its height.
                    // Orientation/width changes can reflow those rows, so settle
                    // the measurements before leaving this guarded layout pass.
                    for (int pass = 0; pass < 3; pass++)
                    {
                        bool stacked = workspaceViewport.ClientSize.Width < StudioVisuals312.Scale(720, scale);
                        int playlistMinimum = playlistMinimumHeight(), scoreMinimum = scoreMinimumHeight();
                        int minimum = Math.Max(StudioVisuals312.Scale(stacked ? 440 : StudioTheme.Compact ? 232 : 256, scale),
                            stacked ? scoreMinimum + workspace.SplitterWidth + playlistMinimum : Math.Max(scoreMinimum, playlistMinimum));
                        Orientation orientation = stacked ? Orientation.Horizontal : Orientation.Vertical;
                        bool changed = workspace.Orientation != orientation;
                        int desiredHeight = Math.Max(minimum, workspaceViewport.ClientSize.Height - workspaceViewport.Padding.Vertical);
                        int desiredExtent = Math.Max(2, (stacked ? desiredHeight : workspace.Width) - workspace.SplitterWidth);
                        int desiredFirst = stacked ? Math.Min(desiredExtent - 1, scoreMinimum)
                            : Math.Min(desiredExtent - Math.Min(desiredExtent / 2, StudioVisuals312.Scale(240, scale)), scoreMinimumWidth());
                        int desiredSecond = stacked ? Math.Min(desiredExtent - desiredFirst, playlistMinimum)
                            : Math.Min(desiredExtent / 2, StudioVisuals312.Scale(240, scale));
                        var desiredScroll = new Size(0, minimum + workspaceViewport.Padding.Vertical);
                        if (!changed && workspace.Height == desiredHeight && workspace.Panel1MinSize == desiredFirst
                            && workspace.Panel2MinSize == desiredSecond && workspace.SplitterDistance >= desiredFirst
                            && workspace.SplitterDistance <= desiredExtent - desiredSecond && workspaceViewport.AutoScrollMinSize == desiredScroll)
                            break;
                        workspace.Panel1MinSize = workspace.Panel2MinSize = 0;
                        if (changed) workspace.Orientation = orientation;
                        if (workspace.Height != desiredHeight) workspace.Height = desiredHeight;
                        int extent = Math.Max(2, (stacked ? workspace.Height : workspace.Width) - workspace.SplitterWidth);
                        int firstMinimum = stacked ? Math.Min(extent - 1, scoreMinimum)
                            : Math.Min(extent - Math.Min(extent / 2, StudioVisuals312.Scale(240, scale)), scoreMinimumWidth());
                        int secondMinimum = stacked ? Math.Min(extent - firstMinimum, playlistMinimum)
                            : Math.Min(extent / 2, StudioVisuals312.Scale(240, scale));
                        int distance = changed ? stacked ? extent / 2 : (int)(extent * (1 - savedPlaylistPaneRatio)) : workspace.SplitterDistance;
                        workspace.SplitterDistance = Math.Max(firstMinimum, Math.Min(extent - secondMinimum, distance));
                        workspace.Panel1MinSize = firstMinimum; workspace.Panel2MinSize = secondMinimum;
                        if (workspaceViewport.AutoScrollMinSize != desiredScroll) workspaceViewport.AutoScrollMinSize = desiredScroll;
                        workspace.PerformLayout();
                    }
                }
                finally { restoringPane = wasRestoringPane; arrangingWorkspace = false; }
            };
            // Child SizeChanged can occur halfway through SplitContainer's own
            // layout. Resize it after that pass; otherwise its old panel bounds
            // can overwrite the newly measured height. Coalesce repeated child
            // notifications, and do not leave work running after form disposal.
            bool workspaceLayoutQueued = false;
            Action queueWorkspaceLayout = () =>
            {
                if (workspaceLayoutQueued || workspace.IsDisposed || isClosing || !IsHandleCreated) return;
                workspaceLayoutQueued = true;
                try
                {
                    BeginInvoke(new Action(() =>
                    {
                        try
                        {
                            if (workspace.IsDisposed || isClosing) return;
                            arrangeWorkspace(); workspace.PerformLayout();
                        }
                        finally { workspaceLayoutQueued = false; }
                    }));
                }
                catch (InvalidOperationException) { workspaceLayoutQueued = false; }
            };
            workspaceViewport.SizeChanged += (sender, args) => arrangeWorkspace();
            workspaceViewport.FontChanged += (sender, args) => arrangeWorkspace();
            workspace.FontChanged += (sender, args) => arrangeWorkspace();
            workspace.SplitterMoved += (sender, args) => arrangeWorkspace();
            playlistPanel.SizeChanged += (sender, args) => queueWorkspaceLayout();
            playlistManageLayout3151.SizeChanged += (sender, args) => queueWorkspaceLayout();
            playlistSection.PaddingChanged += (sender, args) => queueWorkspaceLayout();
            fileActions.MeasuredHeightChanged3124 += (sender, args) => queueWorkspaceLayout();
            studioContinueCard3130.VisibleChanged += (sender, args) => queueWorkspaceLayout();
            studioContinueGrid3130.SizeChanged += (sender, args) => queueWorkspaceLayout();
            HandleCreated += (sender, args) => queueWorkspaceLayout();
            arrangeWorkspace();

            studioExecutionScope = new StudioComboBox { Name = "StudioExecutionScope", DropDownStyle = ComboBoxStyle.DropDownList,
                AccessibleName = "Что исполнить в игре" };
            studioExecutionScope.Items.AddRange(new object[] { "Композиция", "Выделение", "Плейлист" }); studioExecutionScope.SelectedIndex = 0;
            studioExecutionScope.SelectedIndexChanged += (s, e) =>
            { RefreshUnifiedRepeatControl(); RefreshStudioReadiness(); RefreshStudioFlow3130(); RefreshBoundedPages3122(); };
            studioExecutionScope.Width = 144;
            Control repeat = BuildUnifiedRepeatControl(); repeat.Width = 180;
            var transport = Grid(1, 5); transport.Name = "StudioTransport3122";
            AbsoluteRows(transport, 48, 42, 44, 0, 44);
            CreateStudioReadiness3130();
            var localPreview = CreateStudioPreview3130();
            var navigation = CreateStudioPlaylistNavigation3130();
            studioPrepareGameButton3175 = CreateStableGameInputButton3161("StudioPrepareGame3175");
            toolTip1.SetToolTip(studioPrepareGameButton3175,
                "Проверить и адаптировать партию для Majestic. Изменения применяются после вашего подтверждения; исходный MIDI сохраняется.");
            transport.Controls.Add(Row(studioPrepareGameButton3175, PlayButton, studioListenButton3130, StopButton), 0, 0);
            // Secondary playback settings share the existing timeline row.
            // Keeping them out of the primary actions avoids an extra wrapped
            // row that hid the second notation line at 1008x601 / text 125%.
            Control playbackOptions = CreateStudioPlaybackOptions3150(repeat);
            var previewSettings = Grid(2, 1); previewSettings.Name = "StudioPreviewSettings3175";
            previewSettings.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            previewSettings.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 156));
            previewSettings.Controls.Add(localPreview, 0, 0);
            AddFill(previewSettings, playbackOptions, 1, 0);
            // The preview may wrap its volume controls onto another row. Keep
            // this unrelated action at its measured button height.
            playbackOptions.Dock = DockStyle.Top;
            var manual = CreateManualPianoControls31710(false);
            manual.UseExternalActions31710();
            var secondaryTransport = new StudioManualTransportRow31710(studioReadinessPanel3130, studioPauseButton31710,
                manualStudioButton31710, manualOverlaySettingsButton31710, () => studioReadinessActionShown3130);
            secondaryTransport.MeasuredHeightChanged += (sender, args) => RefreshBoundedPages3122();
            transport.Controls.Add(secondaryTransport, 0, 1);
            transport.Controls.Add(previewSettings, 0, 2);
            transport.Controls.Add(navigation, 0, 3);
            transport.Controls.Add(manual, 0, 4);
            navigation.VisibleChanged += (s, e) => RefreshBoundedPages3122();
            root.Controls.Add(transport, 0, 3);
            toolTip1.SetToolTip(studioExecutionScope, "Кнопка «Играть» и горячая клавиша запускают выбранную композицию, выделение или плейлист.");

            var statusRow = Grid(3, 1); statusRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            statusRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 156));
            statusRow.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 110));
            var message = new StudioSurfacePanel312 { Name = "StudioNoticePanel", Dock = DockStyle.Fill,
                Margin = new Padding(4), Padding = new Padding(12, 4, 12, 4) };
            Fill(PlaylistStatusLabel); Fill(ErrorLabel); PlaylistStatusLabel.AutoEllipsis = true; ErrorLabel.AutoEllipsis = true;
            StudioTheme.Secondary(PlaylistStatusLabel);
            message.Controls.Add(PlaylistStatusLabel); message.Controls.Add(ErrorLabel);
            ErrorLabel.VisibleChanged += (s, e) =>
            { if (ErrorLabel.Visible) ErrorLabel.BringToFront(); else PlaylistStatusLabel.BringToFront(); RefreshBoundedPages3122(); };
            ErrorLabel.TextChanged += (s, e) => toolTip1.SetToolTip(ErrorLabel, ErrorLabel.Text);
            PlaylistStatusLabel.TextChanged += (s, e) => toolTip1.SetToolTip(PlaylistStatusLabel, PlaylistStatusLabel.Text);
            bool defaultStatus3150 = false;
            PlaylistStatusLabel.TextChanged += (s, e) =>
            {
                bool next = IsStudioDefaultStatus3150();
                if (defaultStatus3150 != next) { defaultStatus3150 = next; RefreshBoundedPages3122(); }
            };
            statusRow.Controls.Add(message, 0, 0); AddFill(statusRow, compositionSettingsButton311, 1, 0); AddFill(statusRow, detailsButton, 2, 0);
            var notices = Grid(1, 3); notices.Name = "StudioNotices3130";
            AbsoluteRows(notices, 54, 0, 0);
            var recovery = CreateStudioIssueActions3130();
            var undo = CreatePlaylistUndoNotice3130();
            notices.Controls.Add(statusRow, 0, 0); notices.Controls.Add(recovery, 0, 1); notices.Controls.Add(undo, 0, 2);
            recovery.VisibleChanged += (s, e) => RefreshBoundedPages3122();
            undo.VisibleChanged += (s, e) => RefreshBoundedPages3122();
            root.Controls.Add(notices, 0, 4);
            MainTabPage.Controls.Add(root);
            RegisterBoundedPage3122(MainTabPage, root, scale =>
            {
                bool compact3150 = MainTabPage.ClientSize.Width < StudioVisuals312.Scale(920, scale)
                    || MainTabPage.ClientSize.Height < StudioVisuals312.Scale(640, scale);
                bool compactChanged3150 = studioCompactViewport3150 != compact3150;
                studioCompactViewport3150 = compact3150;
                var homePadding3150 = new Padding(StudioVisuals312.Scale(compact3150 ? 12 : 16, scale));
                if (MainTabPage.Padding != homePadding3150) MainTabPage.Padding = homePadding3150;
                target.Compact3150 = compact3150;
                studioReadinessPanel3130.Compact3150 = compact3150;
                studioPreviewStrip3130.Compact3150 = compact3150;
                if (compactChanged3150) RefreshStudioReadiness();
                if (!studioGuideExpanded39) SetAbsoluteRowHeight3130(root, 0, StudioVisuals312.Scale(compact3150 ? 56 : 72, scale));
                studioCompositionGrid.ColumnStyles[0].Width = StudioVisuals312.Scale(compact3150 ? 64 : 88, scale);
                notationFooter.ColumnStyles[1].Width = Math.Max(StudioVisuals312.Scale(200, scale), StudioNotationChoicesWidth3151());
                arrangeWorkspace();
                SetAbsoluteRowHeight3130(root, 1, target.GetPreferredSize(new Size(Math.Max(1, root.ClientSize.Width), 0)).Height);
                int transportWidth = Math.Max(1, transport.ClientSize.Width);
                SetAbsoluteRowHeight3130(transport, 1, secondaryTransport.GetPreferredSize(new Size(transportWidth, 0)).Height);
                // GetPreferredSize reserves every mode/repeat caption, so a
                // changing clock or playback mode does not move this column.
                Size optionsSize = playbackOptions.GetPreferredSize(Size.Empty);
                if (playbackOptions.Height != optionsSize.Height) playbackOptions.Height = optionsSize.Height;
                int optionsWidth = Math.Max(StudioVisuals312.Scale(136, scale), optionsSize.Width + playbackOptions.Margin.Horizontal);
                if (previewSettings.ColumnStyles[1].Width != optionsWidth) previewSettings.ColumnStyles[1].Width = optionsWidth;
                int previewWidth = Math.Max(1, transportWidth - optionsWidth);
                SetAbsoluteRowHeight3130(transport, 2, Math.Max(localPreview.GetPreferredSize(new Size(previewWidth, 0)).Height,
                    optionsSize.Height + playbackOptions.Margin.Vertical));
                SetAbsoluteRowHeight3130(transport, 3, navigation.GetPreferredSize(new Size(transportWidth, 0)).Height);
                SetAbsoluteRowHeight3130(transport, 4, manual.GetPreferredSize(new Size(transportWidth, 0)).Height);
                SetAbsoluteRowHeight3130(root, 3, FixedRows3122(transport));
                int noticeWidth = Math.Max(1, notices.ClientSize.Width);
                bool defaultHint3150 = IsStudioDefaultStatus3150() && Autoplayer.HasPlayableSong && !ErrorLabel.Visible;
                // Keep the error host alive even while the unneeded idle hint
                // has zero height; showing a new error must be able to expand it.
                PlaylistStatusLabel.Visible = !defaultHint3150;
                message.BackColor = defaultHint3150 ? StudioVisuals312.BackgroundFor(message.Parent) : StudioTheme.Panel;
                compositionSettingsButton311.Visible = detailsButton.Visible = !compact3150;
                statusRow.ColumnStyles[1].Width = compact3150 ? 0 : Math.Max(StudioVisuals312.Scale(156, scale),
                    compositionSettingsButton311.GetPreferredSize(Size.Empty).Width + compositionSettingsButton311.Margin.Horizontal);
                statusRow.ColumnStyles[2].Width = compact3150 ? 0 : Math.Max(StudioVisuals312.Scale(110, scale),
                    detailsButton.GetPreferredSize(Size.Empty).Width + detailsButton.Margin.Horizontal);
                SetAbsoluteRowHeight3130(notices, 0, compact3150 ? defaultHint3150 ? 0
                    : Math.Max(PlaylistStatusLabel.Font.Height + StudioVisuals312.Scale(14, scale), StudioVisuals312.Scale(32, scale))
                    : Math.Max(StudioVisuals312.Scale(44, scale), detailsButton.GetPreferredSize(new Size(detailsButton.Width, 0)).Height + 8));
                SetAbsoluteRowHeight3130(notices, 1, recovery.GetPreferredSize(new Size(noticeWidth, 0)).Height);
                SetAbsoluteRowHeight3130(notices, 2, undo.GetPreferredSize(new Size(noticeWidth, 0)).Height);
                SetAbsoluteRowHeight3130(root, 4, FixedRows3122(notices));
                int workspaceMinimum = workspaceViewport.AutoScrollMinSize.Height;
                return FixedRows3122(root) + workspaceMinimum;
            });
        }

        private bool IsStudioDefaultStatus3150()
        { return (PlaylistStatusLabel.Text ?? "").StartsWith("Откройте MIDI или текстовые ноты.", StringComparison.Ordinal); }

        private void LayoutStudioImport()
        {
            VirtualPianoTabPage.Controls.Clear();
            VPStatusLabel.Text = "Импортируйте MIDI или текстовые ноты. Исходный темп MIDI сохраняется.";
            var root = Grid(2, 3); PercentColumns(root, 53, 47);
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 42)); root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); root.RowStyles.Add(new RowStyle(SizeType.Absolute, 58));
            SpeedMultiplierLabel.Text = "Длительность VP ×"; SpeedMultiplierBox.Width = 72;
            var options = Row(VPAppendCheckBox, SpeedMultiplierLabel, SpeedMultiplierBox);
            root.Controls.Add(options, 0, 0); root.SetColumnSpan(options, 2);
            var search = Grid(1, 4); AbsoluteRows(search, 24, 40); search.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); search.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));
            vpGroupSearch.Controls.Clear(); vpGroupSearch.Text = "ПОИСК VIRTUAL PIANO";
            Fill(vpSearchLabel); search.Controls.Add(vpSearchLabel, 0, 0); search.Controls.Add(InputAction(VPSearchTextBox, VPSearchButton), 0, 1);
            AddFill(search, VPResultsListBox, 0, 2); AddFill(search, VPLoadSelectedButton, 0, 3); SetGroup(vpGroupSearch, search); root.Controls.Add(vpGroupSearch, 0, 1);
            var right = Grid(1, 3); AbsoluteRows(right, 114, 154); right.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            vpGroupUrl.Controls.Clear(); vpGroupUrl.Text = "ПО ССЫЛКЕ";
            var url = Grid(1, 2); PercentRows(url, 50, 50); AddFill(url, VPUrlTextBox, 0, 0); AddFill(url, VPLoadUrlButton, 0, 1); SetGroup(vpGroupUrl, url); right.Controls.Add(vpGroupUrl, 0, 0);
            var midi = Grid(1, 3); AbsoluteRows(midi, 40, 32); midi.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            AddFill(midi, VPImportMidiButton, 0, 0); midi.Controls.Add(Row(AutoMidiOctaveCheckBox), 0, 1);
            midi.Controls.Add(Row(new Label { Text = "Октава всей композиции", AutoSize = true }, MidiOctaveOffsetBox), 0, 2); right.Controls.Add(Card("MIDI-ФАЙЛ", midi), 0, 1);
            vpGroupPaste.Controls.Clear(); vpGroupPaste.Text = "ВСТАВИТЬ НОТЫ";
            var paste = Grid(1, 2); paste.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); paste.RowStyles.Add(new RowStyle(SizeType.Absolute, 40));
            AddFill(paste, VPPasteTextBox, 0, 0); VPPasteDifficultyBox.Width = 114; VPPasteLoadButton.Width = 148;
            paste.Controls.Add(Row(VPPasteDifficultyBox, VPPasteLoadButton), 0, 1); SetGroup(vpGroupPaste, paste); right.Controls.Add(vpGroupPaste, 0, 2);
            root.Controls.Add(right, 1, 1); AddFill(root, VPStatusLabel, 0, 2); root.SetColumnSpan(VPStatusLabel, 2);
            VirtualPianoTabPage.Controls.Add(root);
            RegisterBoundedPage3122(VirtualPianoTabPage, root, scale =>
            {
                int action = StudioVisuals312.Scale(StudioTheme.ButtonHeight + 8, scale);
                search.RowStyles[0].Height = Math.Max(vpSearchLabel.Font.Height + 8, StudioVisuals312.Scale(24, scale));
                search.RowStyles[1].Height = search.RowStyles[3].Height = action;
                right.RowStyles[0].Height = action * 2 + vpGroupUrl.Font.Height + vpGroupUrl.Padding.Vertical + 12;
                midi.RowStyles[0].Height = action;
                right.RowStyles[1].Height = Math.Max(StudioVisuals312.Scale(154, scale),
                    FixedRows3122(midi) + StudioVisuals312.Scale(60, scale));
                int statusWidth = Math.Max(1, root.ClientSize.Width - VPStatusLabel.Margin.Horizontal);
                root.RowStyles[2].Height = Math.Max(StudioVisuals312.Scale(48, scale), TextRenderer.MeasureText(VPStatusLabel.Text,
                    VPStatusLabel.Font, new Size(statusWidth, int.MaxValue), TextFormatFlags.WordBreak).Height + 16);
                int rightMinimum = FixedRows3122(right) + FixedRows3122(paste)
                    + vpGroupPaste.Font.Height + vpGroupPaste.Padding.Vertical + StudioVisuals312.Scale(120, scale);
                int leftMinimum = FixedRows3122(search) + vpGroupSearch.Font.Height + vpGroupSearch.Padding.Vertical
                    + StudioVisuals312.Scale(200, scale);
                return FixedRows3122(root) + Math.Max(leftMinimum, rightMinimum);
            }, VPStatusLabel);
        }

        private void LayoutStudioSettings()
        {
            BuildSettingsPage311();
        }

        private void LayoutStudioCustomization()
        {
            CustomDelayLowerTempoButton.Text = "Медленнее"; CustomDelayRaiseTempoButton.Text = "Быстрее";
            CustomizeTabButton.Controls.Clear(); var root = Grid(2, 2); PercentColumns(root, 50, 50);
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); AbsoluteRows(root, 52);
            var delays = Grid(1, 4); delays.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); AbsoluteRows(delays, 44, 44, 44);
            AddFill(delays, DelayListBox, 0, 0); CustomDelayCharacterBox.Width = 42; CustomDelayTimeBox.Width = 80;
            delays.Controls.Add(Row(label1, CustomDelayCharacterBox, label2, CustomDelayTimeBox), 0, 1);
            delays.Controls.Add(Row(AddDelayButton, RemoveDelayButton, RemoveAllDelayButton), 0, 2); delays.Controls.Add(Row(CustomDelayLowerTempoButton, CustomDelayRaiseTempoButton), 0, 3);
            groupBox2.Controls.Clear(); groupBox2.Text = "ПАУЗЫ"; SetGroup(groupBox2, delays); root.Controls.Add(groupBox2, 0, 0);
            var notes = Grid(1, 3); notes.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); AbsoluteRows(notes, 48, 48);
            AddFill(notes, CustomNoteListBox, 0, 0); CustomNoteCharacterBox.Width = 44; CustomNoteNewCharacterBox.Width = 44;
            notes.Controls.Add(Row(label8, CustomNoteCharacterBox, new Label { Text = "→", AutoSize = true }, CustomNoteNewCharacterBox), 0, 1);
            notes.Controls.Add(Row(AddNoteButton, RemoveNoteButton, RemoveAllNotesButton), 0, 2); groupBox3.Controls.Clear(); groupBox3.Text = "ЗАМЕНЫ ДЛЯ КЛАВИАТУРЫ"; SetGroup(groupBox3, notes); root.Controls.Add(groupBox3, 1, 0);
            customizationStatusLabel.Text = "Ноты: латинские буквы и цифры. Прописная буква — клавиша с Shift. Пауза задаётся отдельным символом.";
            AddFill(root, customizationStatusLabel, 0, 1); root.SetColumnSpan(customizationStatusLabel, 2);
            CustomizeTabButton.Controls.Add(root);
            RegisterBoundedPage3122(CustomizeTabButton, root, scale =>
            {
                int listMinimum = StudioVisuals312.Scale(190, scale);
                int statusWidth = Math.Max(1, root.ClientSize.Width - customizationStatusLabel.Margin.Horizontal);
                root.RowStyles[1].Height = Math.Max(StudioVisuals312.Scale(52, scale), TextRenderer.MeasureText(customizationStatusLabel.Text,
                    customizationStatusLabel.Font, new Size(statusWidth, int.MaxValue), TextFormatFlags.WordBreak).Height + 16);
                return FixedRows3122(root) + Math.Max(FixedRows3122(delays) + groupBox2.Font.Height + groupBox2.Padding.Vertical,
                    FixedRows3122(notes) + groupBox3.Font.Height + groupBox3.Padding.Vertical) + listMinimum;
            }, customizationStatusLabel);
        }

        private void SetCustomizationStatus(string message, bool error)
        {
            customizationStatusLabel.Text = message;
            customizationStatusLabel.ForeColor = error ? StudioTheme.Error : StudioTheme.Muted;
            toolTip1.SetToolTip(customizationStatusLabel, message);
        }

        private void UpdateShortcutHelp()
        {
            if (studioSetupLabel == null) return;
            studioSetupLabel.Text = "1. Откройте MIDI-файл или текстовые ноты.\n2. В студии выберите окно игры и оставьте автотайминг включённым.\n3. Откройте инструмент в выбранном окне: "
                + startKey + " — играть, " + pauseKey + " — пауза / продолжение, " + stopKey + " — стоп.\nРучной режим: играйте своими клавишами. Пауза работает также в предпросмотре. MIDI-порт не требуется.";
        }

        private void LayoutStudioCatalog()
        {
            BuildSheetCatalog312();
        }

        private void LayoutStudioPiano()
        {
            InitializeLocalPreviewControls();
            PianoOnlineTabPage.Controls.Clear(); PianoOnlineTabPage.AutoScroll = true;
            var root = Grid(1, 8); root.Name = "StudioPreviewLayout312"; root.Dock = DockStyle.Top;
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 120));
            // This non-AutoSize UserControl retains its default height unless
            // the table owns an absolute row measured by the layout below.
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 44));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            root.RowStyles.Add(new RowStyle(SizeType.AutoSize));

            var intro = Grid(2, 1); intro.Name = "StudioPreviewHeading312";
            intro.AutoSize = true; intro.AutoSizeMode = AutoSizeMode.GrowAndShrink;
            intro.RowStyles[0].SizeType = SizeType.AutoSize;
            intro.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            intro.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 160));
            pianoOnlineTitleLabel.Text = "Ноты и клавиши";
            pianoOnlineTitleLabel.Dock = DockStyle.Fill; pianoOnlineTitleLabel.AutoSize = false;
            pianoOnlineTitleLabel.Margin = Padding.Empty; pianoOnlineTitleLabel.TextAlign = ContentAlignment.MiddleLeft;
            StudioTheme.Heading(pianoOnlineTitleLabel, true);
            previewChooseSongButton.Dock = DockStyle.Fill;
            previewChooseSongButton.AutoSize = false;
            previewChooseSongButton.Margin = Padding.Empty;
            intro.Controls.Add(pianoOnlineTitleLabel, 0, 0); intro.Controls.Add(previewChooseSongButton, 1, 0);
            root.Controls.Add(intro, 0, 0);

            var notation = new StudioSurfacePanel312 { Name = "StudioPreviewNotesSurface312", Dock = DockStyle.Fill };
            PianoOnlineNoteTextBox.Dock = DockStyle.Fill; PianoOnlineNoteTextBox.Margin = Padding.Empty;
            PianoOnlineNoteTextBox.BorderStyle = BorderStyle.None;
            notation.Controls.Add(PianoOnlineNoteTextBox); root.Controls.Add(notation, 0, 1);
            var keyboard = new StudioSurfacePanel312 { Name = "StudioPreviewKeyboardSurface312", Dock = DockStyle.Fill };
            PianoKeyboardPreview.Dock = DockStyle.Fill; PianoKeyboardPreview.Margin = Padding.Empty;
            keyboard.Controls.Add(PianoKeyboardPreview); root.Controls.Add(keyboard, 0, 2);
            var manual = CreateManualPianoControls31710(true);
            root.Controls.Add(manual, 0, 3);

            // The player owns its title, mode, workspace action, timeline and
            // volume. Keep it intact so its measured wrapping rows remain valid.
            PreviewPlayerBar315 player = CreateLocalPreviewPlayerBar315();
            player.Dock = DockStyle.Top; player.Margin = Padding.Empty;
            root.Controls.Add(player, 0, 4);
            pianoModeLabel.Dock = DockStyle.Fill; pianoModeLabel.AutoSize = false; pianoModeLabel.AutoEllipsis = true;
            root.Controls.Add(pianoModeLabel, 0, 5);
            Control recovery = CreateMonitorIssueActions3130(); root.Controls.Add(recovery, 0, 6);
            pianoNotationLegendLabel.Text = "[Аккорд] — одновременные ноты. Для игры в выбранном окне используйте «Играть» в Студии.";
            pianoNotationLegendLabel.Dock = DockStyle.Top; pianoNotationLegendLabel.AutoSize = true;
            StudioTheme.Secondary(pianoNotationLegendLabel, true);
            root.Controls.Add(pianoNotationLegendLabel, 0, 7);
            PianoOnlineTabPage.Controls.Add(root);

            bool arranging = false;
            Action arrange = () =>
            {
                if (arranging || root.IsDisposed) return;
                arranging = true;
                try
                {
                    float scale = StudioDpiScale39;
                    Func<int, int> px = value => StudioVisuals312.Scale(value, scale);
                    int width = Math.Max(px(280), root.ClientSize.Width);
                    intro.Margin = new Padding(0, 0, 0, px(12));
                    pianoOnlineTitleLabel.MinimumSize = new Size(0, px(40));
                    previewChooseSongButton.MinimumSize = new Size(px(160), px(40));
                    // A button's preferred caption width can be smaller than
                    // its MinimumSize. Reserve both in the column; an AutoSize
                    // column can otherwise leave the larger button outside it.
                    int chooseWidth = Math.Max(previewChooseSongButton.MinimumSize.Width,
                        previewChooseSongButton.GetPreferredSize(Size.Empty).Width);
                    if (Math.Abs(intro.ColumnStyles[1].Width - chooseWidth) > .1f) intro.ColumnStyles[1].Width = chooseWidth;
                    notation.Padding = keyboard.Padding = new Padding(px(12));
                    notation.MinimumSize = new Size(0, px(112));
                    notation.Margin = keyboard.Margin = new Padding(0, 0, 0, px(16));
                    root.RowStyles[2].Height = px(120);
                    pianoNotationLegendLabel.MaximumSize = new Size(width, 0);
                    int statusHeight = Math.Max(px(38), pianoModeLabel.Font.Height * 2 + px(8));
                    root.RowStyles[5].SizeType = SizeType.Absolute;
                    SetAbsoluteRowHeight3130(root, 5, statusHeight + px(8));
                    pianoNotationLegendLabel.MinimumSize = new Size(0, px(24));
                    pianoModeLabel.Margin = new Padding(0, px(8), 0, 0);
                    pianoNotationLegendLabel.Margin = new Padding(0, px(4), 0, 0);
                    int heading = intro.GetPreferredSize(new Size(width, 0)).Height + intro.Margin.Vertical;
                    int manualHeight = manual.GetPreferredSize(new Size(width, 0)).Height;
                    SetAbsoluteRowHeight3130(root, 3, manualHeight);
                    int playerHeight = (neonPreviewOptions3180 == null
                        ? player.GetPreferredSize(new Size(width, 0)).Height
                        : neonPreviewOptions3180.GetPreferredSize(new Size(width, 0)).Height) + manualHeight;
                    int status = statusHeight + pianoModeLabel.Margin.Vertical + recovery.GetPreferredSize(new Size(width, 0)).Height;
                    int legend = pianoNotationLegendLabel.GetPreferredSize(new Size(width, 0)).Height + pianoNotationLegendLabel.Margin.Vertical;
                    int minimum = StudioVisuals312.PreviewMinimumHeight(scale, heading, playerHeight, status, legend);
                    int available = Math.Max(0, PianoOnlineTabPage.ClientSize.Height - PianoOnlineTabPage.Padding.Vertical);
                    root.Height = Math.Max(available, minimum);
                    PianoOnlineTabPage.AutoScrollMinSize = new Size(0, minimum + PianoOnlineTabPage.Padding.Vertical);
                }
                finally { arranging = false; }
            };
            root.SizeChanged += (sender, args) => arrange();
            root.FontChanged += (sender, args) => arrange();
            previewChooseSongButton.FontChanged += (sender, args) => arrange();
            PianoOnlineTabPage.SizeChanged += (sender, args) => arrange();
            PianoOnlineTabPage.PaddingChanged += (sender, args) => arrange();
            player.SizeChanged += (sender, args) => arrange();
            manual.MeasuredHeightChanged += (sender, args) => arrange();
            pianoModeLabel.FontChanged += (sender, args) => arrange();
            recovery.SizeChanged += (sender, args) => arrange();
            pianoNotationLegendLabel.FontChanged += (sender, args) => arrange();
            arrangeStudioPreview3180 = arrange;
            arrange();
        }

        private void LayoutReferencePage(TabPage page, Label title, Label[] names, Label[] descriptions, Button[] buttons)
        {
            page.Controls.Clear(); var root = Grid(1, 4); AbsoluteRows(root, 42, 164, 164, 164);
            AddFill(root, title, 0, 0);
            var cards = new TableLayoutPanel[3];
            var surfaces = new Control[3];
            for (int i = 0; i < 3; i++)
            {
                var card = cards[i] = Grid(1, 3); AbsoluteRows(card, 32);
                card.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); card.RowStyles.Add(new RowStyle(SizeType.Absolute, 42));
                AddFill(card, names[i], 0, 0); AddFill(card, descriptions[i], 0, 1);
                buttons[i].Width = 260; card.Controls.Add(Row(buttons[i]), 0, 2);
                surfaces[i] = Card("", card); root.Controls.Add(surfaces[i], 0, i + 1);
            }
            page.Controls.Add(root);
            RegisterBoundedPage3122(page, root, scale =>
            {
                root.RowStyles[0].Height = Math.Max(title.Font.Height + 16, StudioVisuals312.Scale(42, scale));
                for (int i = 0; i < 3; i++)
                {
                    int width = Math.Max(1, root.ClientSize.Width - surfaces[i].Padding.Horizontal - 16);
                    cards[i].RowStyles[0].Height = Math.Max(names[i].Font.Height + 12, StudioVisuals312.Scale(32, scale));
                    int description = TextRenderer.MeasureText(descriptions[i].Text, descriptions[i].Font,
                        new Size(width, int.MaxValue), TextFormatFlags.WordBreak).Height + 16;
                    root.RowStyles[i + 1].Height = Math.Max(StudioVisuals312.Scale(164, scale),
                        FixedRows3122(cards[i]) + description + surfaces[i].Padding.Vertical + surfaces[i].Margin.Vertical);
                }
                return FixedRows3122(root);
            }, descriptions);
        }

        private static TableLayoutPanel Grid(int columns, int rows)
        {
            var grid = new StudioBufferedTableLayoutPanel3163 { ColumnCount = columns, RowCount = rows, Dock = DockStyle.Fill,
                Margin = Padding.Empty, Padding = Padding.Empty, GrowStyle = TableLayoutPanelGrowStyle.FixedSize };
            if (columns == 1) grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            if (rows == 1) grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            return grid;
        }
        private static void PercentColumns(TableLayoutPanel grid, params float[] values) { foreach (float value in values) grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, value)); }
        private static void PercentRows(TableLayoutPanel grid, params float[] values) { foreach (float value in values) grid.RowStyles.Add(new RowStyle(SizeType.Percent, value)); }
        private static void AbsoluteRows(TableLayoutPanel grid, params float[] values) { foreach (float value in values) grid.RowStyles.Add(new RowStyle(SizeType.Absolute, value)); }
        private static void Fill(Control control)
        {
            bool singleLine = control is ComboBox || control is NumericUpDown || (control is TextBox && !((TextBox)control).Multiline);
            control.Anchor = singleLine ? AnchorStyles.Left | AnchorStyles.Right : AnchorStyles.Top | AnchorStyles.Left;
            control.Dock = singleLine ? DockStyle.None : DockStyle.Fill; control.Margin = new Padding(4); control.MinimumSize = Size.Empty;
            var label = control as Label; if (label != null) { label.AutoSize = false; label.TextAlign = ContentAlignment.MiddleLeft; }
        }
        private static void AddFill(TableLayoutPanel grid, Control control, int column, int row) { Fill(control); grid.Controls.Add(control, column, row); }
        private static StudioActionRow3122 Row(params Control[] controls)
        {
            return new StudioActionRow3122(controls);
        }

        private void NormalizeActionRows39(Control root)
        {
            var grid = root as TableLayoutPanel;
            if (grid != null)
            {
                for (int row = 0; row < grid.RowStyles.Count; row++)
                {
                    RowStyle style = grid.RowStyles[row];
                    if (style.SizeType != SizeType.Absolute || style.Height < 28 || style.Height > 50
                        || studioDensityRows.Any(item => item.Item1 == grid && item.Item2 == row)) continue;
                    bool action = grid.Controls.Cast<Control>().Where(c => grid.GetRow(c) == row).Any(c => c is Button
                        || (c is FlowLayoutPanel && c.Controls.OfType<Button>().Any()));
                    if (action && !grid.Controls.Cast<Control>().Any(c => grid.GetRow(c) == row && c is StudioActionRow3122))
                        DensityRow(grid, row, 42, 48);
                }
            }
            foreach (Control child in root.Controls) NormalizeActionRows39(child);
        }
        private static TableLayoutPanel InputAction(Control input, Button action)
        {
            var grid = Grid(2, 1); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 130));
            AddFill(grid, input, 0, 0); AddFill(grid, action, 1, 0); return grid;
        }
        private static TableLayoutPanel Field(string caption, Control input)
        {
            var grid = Grid(2, 1); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 64)); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 36));
            AddFill(grid, new Label { Text = caption }, 0, 0); AddFill(grid, input, 1, 0); return grid;
        }
        private static Control Card(string title, Control content)
        {
            var section = new StudioSectionPanel { SectionHeader = title, Dock = DockStyle.Fill, Margin = new Padding(4) };
            Fill(content); content.Margin = Padding.Empty; section.Controls.Add(content); return section;
        }
        private static void SetGroup(GroupBox group, Control content)
        {
            Fill(group); group.Padding = new Padding(12, 8, 12, 12); Fill(content); group.Controls.Add(content);
        }
    }
}
