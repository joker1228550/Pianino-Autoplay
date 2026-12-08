using System;
using System.Drawing;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private Panel onlineCompactRoot3180, onlineCompactHeader3180, onlineCompactBody3180, onlineCompactFooter3180;
        private Panel onlineCompactImport3180;
        private Control onlineCompactResults3180;
        private StudioButton onlineCompactViewButton3180, onlineCompactFilters3180, onlineCompactMore3180, onlineCompactBack3180;
        private Label onlineCompactSearchHint3180;
        private StudioContextMenu3150 onlineCompactViewMenu3180, onlineCompactFilterMenu3180, onlineCompactMoreMenu3180;
        private bool onlineCompactLayoutBusy3180;
        private int onlineCompactView3180, onlineCompactExpansion3180;

        // Presentation only: every item, request, selection, queue and playback
        // session continues to belong to the existing catalog controllers.
        private void InitializeCompactOnlineCatalog3180()
        {
            if (onlineCompactRoot3180 != null || onlineCards3180 == null) return;
            onlineCompactLayoutBusy3180 = true;
            MidiFilesTabPage.SuspendLayout();
            try
            {
                onlineCompactResults3180 = onlineCards3180.Parent;
                onlineCompactRoot3180 = new CompactCatalogViewport3180 { Name = "OnlineCatalogCompact3180",
                    Dock = DockStyle.Fill, Margin = Padding.Empty, BackColor = StudioTheme.Background };
                onlineCompactHeader3180 = new StudioBufferedPanel3163 { Name = "OnlineCatalogSearchHeader3180" };
                onlineCompactBody3180 = new StudioBufferedPanel3163 { Name = "OnlineCatalogBody3180" };
                onlineCompactFooter3180 = new StudioBufferedPanel3163 { Name = "OnlineCatalogFooter3180" };
                onlineCompactImport3180 = new StudioBufferedPanel3163 { Name = "OnlineCatalogImport3180",
                    Dock = DockStyle.Fill, AutoScroll = true, Visible = false };

                // Retain legacy command owners for their live controller state
                // and disposal. FlowLayout avoids the .NET 4.8 hidden-control
                // AnchorInfo problem when a control is moved out of a table.
                var parking = new FlowLayoutPanel { Name = "OnlineCatalogControllerOwners3180", Visible = false,
                    AutoSize = false, WrapContents = false, TabStop = false, Size = Size.Empty };
                foreach (Control old in MidiFilesTabPage.Controls.Cast<Control>().ToArray())
                { old.Visible = false; parking.Controls.Add(old); }
                MidiFilesTabPage.Controls.Add(parking);
                MidiFilesTabPage.Controls.Add(onlineCompactRoot3180);
                MidiFilesTabPage.AutoScroll = false; MidiFilesTabPage.AutoScrollMinSize = Size.Empty;
                onlineCompactRoot3180.Controls.AddRange(new Control[] {
                    onlineCompactHeader3180, onlineCompactBody3180, onlineCompactFooter3180 });
                foreach (Control row in onlineCompactRoot3180.Controls)
                    row.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;

                onlineCompactResults3180.Dock = DockStyle.Fill;
                onlineCompactResults3180.Margin = Padding.Empty;
                onlineCompactResults3180.Padding = Padding.Empty;
                onlineCompactResults3180.Visible = true;
                onlineCompactBody3180.Controls.Add(onlineCompactResults3180);
                onlineCompactBody3180.Controls.Add(onlineCard);
                onlineCompactBody3180.Controls.Add(onlineCompactImport3180);
                onlineCompactBody3180.Controls.Add(onlineSiteHost);
                onlineCard.Dock = DockStyle.Fill; onlineCard.Margin = Padding.Empty; onlineCard.Visible = false;
                onlineSiteHost.Dock = DockStyle.Fill; onlineSiteHost.AutoScroll = true; onlineSiteHost.Visible = false;
                onlineImportRows39.Dock = DockStyle.Top; onlineImportRows39.Margin = Padding.Empty;
                onlineImportRows39.Visible = true; onlineCompactImport3180.Controls.Add(onlineImportRows39);

                onlineSearchField312.Dock = DockStyle.None; onlineSearchField312.Margin = Padding.Empty;
                onlineSearchField312.Padding = Padding.Empty; onlineSearchField312.Visible = true;
                onlineSearch.Dock = DockStyle.None; onlineSearch.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                onlineSearch.Visible = true;
                onlineCompactSearchHint3180 = new Label { Name = "OnlineCatalogSearchHint3180", Text = "Найти композицию",
                    AutoSize = false, TextAlign = ContentAlignment.MiddleLeft, ForeColor = StudioTheme.Muted,
                    BackColor = StudioTheme.Input, UseMnemonic = false, TabStop = false };
                StudioTheme.Secondary(onlineCompactSearchHint3180);
                onlineCompactSearchHint3180.Click += (s, e) => onlineSearch.Focus();
                onlineSearchField312.Controls.Add(onlineCompactSearchHint3180);
                onlineCompactHeader3180.Controls.Add(onlineSearchField312);
                onlineCompactHeader3180.Controls.Add(onlineSearchButton);
                ConfigureCompactCatalogIcon3180(onlineSearchButton, StudioIcon3150.Search, "Найти композицию");
                onlineCompactViewButton3180 = CompactCatalogButton3180("Каталог ▾", "OnlineCatalogView3180", StudioIcon3150.None);
                onlineCompactViewButton3180.ReservedCaptions = new[] { "Каталог ▾", "Сохранённые ▾", "Сайт ▾" };
                onlineCompactFilters3180 = CompactCatalogButton3180("Фильтры", "OnlineCatalogFilters3180", StudioIcon3150.Settings);
                onlineCompactMore3180 = CompactCatalogButton3180("", "OnlineCatalogMore3180", StudioIcon3150.More);
                onlineCompactMore3180.AccessibleName = "Действия каталога и выбранной композиции";
                onlineCompactBack3180 = CompactCatalogButton3180("К списку", "OnlineCatalogBack3180", StudioIcon3150.Previous);
                onlineCompactBack3180.Visible = false;
                onlineCompactHeader3180.Controls.AddRange(new Control[] { onlineCompactViewButton3180,
                    onlineCompactFilters3180, onlineCompactMore3180, onlineCompactBack3180 });

                onlineCompactFooter3180.Controls.AddRange(new Control[] { onlineStatus, onlinePrevious, onlinePageLabel, onlineNext, onlineCancel });
                ConfigureCompactCatalogIcon3180(onlinePrevious, StudioIcon3150.Previous, "Предыдущая страница каталога");
                ConfigureCompactCatalogIcon3180(onlineNext, StudioIcon3150.Next, "Следующая страница каталога");
                ConfigureCompactCatalogIcon3180(onlineCancel, StudioIcon3150.Close, "Отменить поиск, загрузку или прослушивание");
                foreach (Control item in new Control[] { onlineStatus, onlinePrevious, onlinePageLabel, onlineNext, onlineCancel })
                { item.Dock = DockStyle.None; item.Anchor = AnchorStyles.Top | AnchorStyles.Left; item.MinimumSize = Size.Empty; item.Margin = Padding.Empty; }
                onlineStatus.AutoSize = false; onlineStatus.AutoEllipsis = true; onlineStatus.Cursor = Cursors.Hand;
                onlineStatus.AccessibleDescription = "Нажмите, чтобы прочитать полное состояние каталога";
                onlineStatus.Click += (s, e) => ShowOnlineStatusDetails();
                onlinePageLabel.AutoSize = false; onlinePageLabel.AutoEllipsis = true;
                onlineStatus.Visible = onlinePageLabel.Visible = onlinePrevious.Visible = onlineNext.Visible = true;
                onlineEmpty.AutoEllipsis = true;
                if (onlineEmpty.Text.StartsWith("Каталог загружается автоматически", StringComparison.Ordinal))
                    onlineEmpty.Text = "Найдите композицию по названию\nили откройте сохранённые.";

                onlineCompactViewMenu3180 = new StudioContextMenu3150();
                onlineCompactFilterMenu3180 = new StudioContextMenu3150();
                onlineCompactMoreMenu3180 = new StudioContextMenu3150();
                onlineCompactViewButton3180.Click += (s, e) => ShowCompactCatalogViews3180();
                onlineCompactFilters3180.Click += (s, e) => ShowCompactCatalogFilters3180();
                onlineCompactMore3180.Click += (s, e) => ShowCompactCatalogActions3180();
                onlineCompactBack3180.Click += (s, e) => SetCompactCatalogExpansion3180(0);
                onlineSearch.TextChanged += (s, e) => RefreshCompactCatalogSearchHint3180();
                onlineSearch.GotFocus += (s, e) => RefreshCompactCatalogSearchHint3180();
                onlineSearch.LostFocus += (s, e) => RefreshCompactCatalogSearchHint3180();
                onlineSearch.EnabledChanged += (s, e) => RefreshCompactCatalogSearchHint3180();
                onlineStatus.TextChanged += (s, e) =>
                { toolTip1.SetToolTip(onlineStatus, onlineFullStatus); ArrangeCompactOnlineCatalog3180(); };
                onlineEmpty.TextChanged += (s, e) => toolTip1.SetToolTip(onlineEmpty, onlineEmpty.Text);
                onlineCancel.EnabledChanged += (s, e) => ArrangeCompactOnlineCatalog3180();
                onlineSort.SelectedIndexChanged += (s, e) => RefreshCompactCatalogFilterState3180();
                onlinePeriod.SelectedIndexChanged += (s, e) => RefreshCompactCatalogFilterState3180();
                onlineFilter.SelectedIndexChanged += (s, e) => RefreshCompactCatalogFilterState3180();
                onlineCompactRoot3180.ClientSizeChanged += (s, e) => ArrangeCompactOnlineCatalog3180();
                onlineCompactRoot3180.Scroll += (s, e) => ArrangeCompactOnlineCatalog3180();
                onlineCompactRoot3180.FontChanged += (s, e) => ApplyCompactOnlineCatalogDensity3180();
                onlineSiteHost.ControlAdded += (s, e) => ArrangeCompactOnlineCatalog3180();
                Disposed += (s, e) =>
                { onlineCompactViewMenu3180.Dispose(); onlineCompactFilterMenu3180.Dispose(); onlineCompactMoreMenu3180.Dispose(); };
                StudioTheme.Apply(onlineCompactRoot3180);
                ApplyCompactOnlineCatalogDensity3180();
                RefreshCompactCatalogSearchHint3180(); RefreshCompactCatalogFilterState3180();
                SetCompactOnlineView3180(onlineViewMode);
            }
            finally { onlineCompactLayoutBusy3180 = false; MidiFilesTabPage.ResumeLayout(true); }
            ArrangeCompactOnlineCatalog3180();
        }

        private StudioButton CompactCatalogButton3180(string text, string name, StudioIcon3150 icon)
        {
            return new StudioButton { Name = name, Text = text, Glyph3150 = icon, Compact = true,
                AutoSize = false, MinimumSize = Size.Empty, Dock = DockStyle.None, Margin = Padding.Empty,
                Font = StudioTheme.ButtonFont, AccessibleName = text.Replace(" ▾", "") };
        }

        private void ConfigureCompactCatalogIcon3180(Button button, StudioIcon3150 icon, string description)
        {
            button.AutoSize = false; button.Dock = DockStyle.None; button.MinimumSize = Size.Empty;
            button.Margin = Padding.Empty; button.Text = ""; button.Visible = true; button.AccessibleName = description;
            var styled = button as StudioButton;
            if (styled != null) { styled.Glyph3150 = icon; styled.Role = StudioButtonRole.Normal; styled.Compact = true; }
            toolTip1.SetToolTip(button, description);
        }

        private void ApplyCompactOnlineCatalogDensity3180()
        {
            if (onlineCompactRoot3180 == null) return;
            onlineCompactRoot3180.BackColor = onlineCompactHeader3180.BackColor = onlineCompactBody3180.BackColor
                = onlineCompactFooter3180.BackColor = StudioTheme.Background;
            foreach (Button button in new Button[] { onlineSearchButton, onlinePrevious, onlineNext, onlineCancel,
                onlineCompactViewButton3180, onlineCompactFilters3180, onlineCompactMore3180, onlineCompactBack3180 })
            {
                button.Font = StudioTheme.ButtonFont; button.AutoSize = false; button.MinimumSize = Size.Empty;
                int inset = ScaleCatalog39(string.IsNullOrEmpty(button.Text) ? 3 : 8);
                button.Padding = new Padding(inset, 0, inset, 0);
            }
            onlineStatus.Font = onlinePageLabel.Font = StudioTheme.CaptionFont;
            onlineStatus.ForeColor = onlineIssue3130 == null ? StudioTheme.Muted : StudioTheme.Error;
            onlineCompactSearchHint3180.Font = onlineSearch.Font = StudioTheme.BodyFont;
            onlineCompactSearchHint3180.ForeColor = StudioTheme.Muted;
            onlineSearch.BorderStyle = BorderStyle.None;
            onlineCompactSearchHint3180.BackColor = onlineSearch.BackColor = StudioTheme.Input;
            onlineCard.Padding = new Padding(ScaleCatalog39(10));
            onlineSelectedInformation312.ColumnStyles[0].Width = ScaleCatalog39(68);
            ArrangeCompactOnlineCatalog3180();
        }

        private void RefreshCompactCatalogSearchHint3180()
        {
            if (onlineCompactSearchHint3180 == null) return;
            bool show = onlineSearch.TextLength == 0 && !onlineSearch.Focused;
            onlineCompactSearchHint3180.Visible = show;
            onlineCompactSearchHint3180.Enabled = onlineSearch.Enabled;
            // Effective Visible is false while the tab is hidden at startup;
            // establish z-order now so the hint appears on its first opening.
            if (show) onlineCompactSearchHint3180.BringToFront();
        }

        private void RefreshCompactCatalogFilterState3180()
        {
            if (onlineCompactFilters3180 == null) return;
            bool changed = onlineSort.SelectedIndex != 0 || onlinePeriod.SelectedIndex != 3 || onlineFilter.SelectedIndex != 2;
            onlineCompactFilters3180.Selected = changed;
            toolTip1.SetToolTip(onlineCompactFilters3180, "Порядок: " + onlineSort.Text + "\nПериод: " + onlinePeriod.Text + "\nКомпозиции: " + onlineFilter.Text);
            onlineCompactFilters3180.AccessibleDescription = changed ? "Есть активные фильтры" : "Фильтры по умолчанию";
        }

        private void SetCompactOnlineView3180(int mode)
        {
            if (onlineCompactViewButton3180 == null) return;
            onlineCompactView3180 = mode;
            onlineCompactViewButton3180.Text = mode == 1 ? "Сайт ▾" : mode == 2 ? "Сохранённые ▾" : "Каталог ▾";
            onlineCompactViewButton3180.AccessibleName = "Источник каталога: " + onlineCompactViewButton3180.Text.Replace(" ▾", "");
            onlineCompactExpansion3180 = 0;
            ArrangeCompactOnlineCatalog3180();
        }

        private void SetCompactCatalogExpansion3180(int mode)
        {
            onlineCompactExpansion3180 = mode;
            ArrangeCompactOnlineCatalog3180();
            if (mode == 2) onlineUrl.Focus();
            else if (mode == 0 && onlineCompactView3180 != 1) onlineCards3180.Focus();
        }

        private static void CompactCatalogBounds3180(Control control, int x, int y, int width, int height)
        {
            var bounds = new Rectangle(x, y, Math.Max(1, width), Math.Max(1, height));
            if (control.Bounds != bounds) control.Bounds = bounds;
        }

        private void ArrangeCompactOnlineCatalog3180()
        {
            if (onlineCompactRoot3180 == null || onlineCompactLayoutBusy3180 || isClosing || IsDisposed) return;
            onlineCompactLayoutBusy3180 = true;
            try
            {
                int width = Math.Max(1, onlineCompactRoot3180.ClientSize.Width), height = Math.Max(1, onlineCompactRoot3180.ClientSize.Height);
                int gap = ScaleCatalog39(8), row = Math.Max(ScaleCatalog39(40), onlineSearch.PreferredHeight + ScaleCatalog39(14));
                int view = Math.Max(ScaleCatalog39(152), onlineCompactViewButton3180.GetPreferredSize(Size.Empty).Width);
                int filters = Math.Max(ScaleCatalog39(116), onlineCompactFilters3180.GetPreferredSize(Size.Empty).Width);
                int more = row, find = row, commandWidth = view + filters + more + gap * 2;
                // Measure the actual commands, including the longest view
                // caption. A 790px center remains one row at 125% text scale.
                int oneRowWidth = commandWidth + find + gap * 2 + ScaleCatalog39(180);
                int footer = Math.Max(ScaleCatalog39(28), onlineStatus.Font.Height + ScaleCatalog39(8));
                // Judge overflow at the width without a scrollbar first. This
                // removes an obsolete scrollbar after a wide/large resize.
                bool fullWidthStacked = onlineCompactRoot3180.Width < oneRowWidth;
                int minimumWithoutBar = row * (fullWidthStacked ? 2 : 1) + (fullWidthStacked ? gap : 0)
                    + footer + gap * 2 + ScaleCatalog39(88);
                bool scroll = height < minimumWithoutBar;
                if (!scroll)
                {
                    if (!onlineCompactRoot3180.AutoScrollMinSize.IsEmpty) onlineCompactRoot3180.AutoScrollMinSize = Size.Empty;
                    if (onlineCompactRoot3180.AutoScroll) onlineCompactRoot3180.AutoScroll = false;
                }
                else
                {
                    if (!onlineCompactRoot3180.AutoScroll) onlineCompactRoot3180.AutoScroll = true;
                    bool currentStacked = onlineCompactRoot3180.ClientSize.Width < oneRowWidth;
                    var minimum = new Size(0, row * (currentStacked ? 2 : 1) + (currentStacked ? gap : 0)
                        + footer + gap * 2 + ScaleCatalog39(88));
                    if (onlineCompactRoot3180.AutoScrollMinSize != minimum) onlineCompactRoot3180.AutoScrollMinSize = minimum;
                }
                width = Math.Max(1, onlineCompactRoot3180.ClientSize.Width);
                bool stacked = width < oneRowWidth;
                int header = row * (stacked ? 2 : 1) + (stacked ? gap : 0);
                int minimumHeight = header + footer + gap * 2 + ScaleCatalog39(88);
                height = Math.Max(height, minimumHeight);
                if (scroll && onlineCompactRoot3180.AutoScrollMinSize.Height != minimumHeight)
                    onlineCompactRoot3180.AutoScrollMinSize = new Size(0, minimumHeight);
                int offset = scroll ? onlineCompactRoot3180.AutoScrollPosition.Y : 0;
                CompactCatalogBounds3180(onlineCompactHeader3180, 0, offset, width, header);
                CompactCatalogBounds3180(onlineCompactBody3180, 0, offset + header + gap, width, height - header - footer - gap * 2);
                CompactCatalogBounds3180(onlineCompactFooter3180, 0, offset + height - footer, width, footer);
                int commandY = stacked ? row + gap : 0;
                int commandX = stacked ? 0 : Math.Max(0, width - commandWidth);
                int searchWidth = stacked ? width - find - gap : commandX - find - gap * 2;
                CompactCatalogBounds3180(onlineSearchField312, 0, 0, searchWidth, row);
                CompactCatalogBounds3180(onlineSearchButton, Math.Max(0, searchWidth) + gap, 0, find, row);
                CompactCatalogBounds3180(onlineCompactViewButton3180, commandX, commandY, view, row);
                CompactCatalogBounds3180(onlineCompactFilters3180, commandX + view + gap, commandY, filters, row);
                CompactCatalogBounds3180(onlineCompactMore3180, commandX + view + filters + gap * 2, commandY, more, row);
                CompactCatalogBounds3180(onlineCompactBack3180, commandX + view + gap, commandY, filters + gap + more, row);
                int inputInset = ScaleCatalog39(12), inputHeight = onlineSearch.PreferredHeight;
                CompactCatalogBounds3180(onlineSearch, inputInset, Math.Max(0, (row - inputHeight) / 2), searchWidth - inputInset * 2, inputHeight);
                CompactCatalogBounds3180(onlineCompactSearchHint3180, inputInset, 1, searchWidth - inputInset * 2, row - 2);
                bool expanded = onlineCompactExpansion3180 != 0;
                onlineCompactFilters3180.Visible = onlineCompactMore3180.Visible = !expanded;
                onlineCompactBack3180.Visible = expanded;
                bool site = onlineCompactView3180 == 1 && !expanded;
                onlineCompactResults3180.Visible = !site && !expanded;
                onlineCard.Visible = onlineCompactExpansion3180 == 1;
                onlineCompactImport3180.Visible = onlineCompactExpansion3180 == 2;
                onlineSiteHost.Visible = site;
                if (site) { onlineSiteHost.BringToFront(); ArrangeCompactCatalogSite3180(); }
                else if (onlineCompactExpansion3180 == 1) { onlineCard.BringToFront(); ArrangeCompactOnlineDetails3180(); }
                else if (onlineCompactExpansion3180 == 2)
                {
                    onlineCompactImport3180.BringToFront();
                    int importWidth = Math.Max(1, onlineCompactImport3180.ClientSize.Width - ScaleCatalog39(20));
                    onlineImportRows39.Padding = new Padding(ScaleCatalog39(10));
                    onlineImportRows39.Height = ArrangeCatalogImport312(importWidth) + onlineImportRows39.Padding.Vertical;
                    onlineCompactImport3180.AutoScrollMinSize = new Size(0, onlineImportRows39.Height);
                }
                else onlineCompactResults3180.BringToFront();
                onlineCancel.Visible = onlineCancel.Enabled;
                int cancel = onlineCancel.Enabled ? footer + gap : 0;
                int page = Math.Min(ScaleCatalog39(180), Math.Max(ScaleCatalog39(100),
                    TextRenderer.MeasureText(onlinePageLabel.Text, onlinePageLabel.Font).Width + ScaleCatalog39(12)));
                int nav = site ? 0 : footer * 2 + page + gap * 2;
                int statusWidth = Math.Max(1, width - nav - cancel - gap);
                CompactCatalogBounds3180(onlineStatus, 0, 0, statusWidth, footer);
                onlinePrevious.Visible = onlinePageLabel.Visible = onlineNext.Visible = !site;
                int navX = width - nav - cancel;
                CompactCatalogBounds3180(onlinePrevious, navX, 0, footer, footer);
                CompactCatalogBounds3180(onlinePageLabel, navX + footer + gap, 0, page, footer);
                CompactCatalogBounds3180(onlineNext, navX + footer + page + gap * 2, 0, footer, footer);
                CompactCatalogBounds3180(onlineCancel, width - footer, 0, footer, footer);
                toolTip1.SetToolTip(onlinePageLabel, onlinePageLabel.Text);
                ArrangeOnlineEmptyAction3130();
            }
            finally { onlineCompactLayoutBusy3180 = false; }
        }

        private void ArrangeCompactOnlineDetails3180()
        {
            if (onlineCompactRoot3180 == null || onlineCard == null || onlineDetailsActions == null) return;
            onlineCard.SuspendLayout(); onlineDetailsActions.SuspendLayout();
            try
            {
                if (onlineDetailsActions.Parent != onlineCard) onlineCard.Controls.Add(onlineDetailsActions, 0, 1);
                onlineCard.SetColumnSpan(onlineDetailsActions, 1);
                onlineDetailsActions.RowCount = 1;
                while (onlineDetailsActions.RowStyles.Count > 1) onlineDetailsActions.RowStyles.RemoveAt(1);
                int actionHeight = Math.Max(ScaleCatalog39(40), onlineLoad.Font.Height + ScaleCatalog39(16));
                onlineDetailsActions.RowStyles[0].SizeType = SizeType.Absolute;
                onlineDetailsActions.RowStyles[0].Height = actionHeight;
                Button[] actions = { onlineLoad, onlineCardPreviewButton, onlineAddToPlaylist };
                for (int i = 0; i < actions.Length; i++)
                {
                    onlineDetailsActions.SetColumnSpan(actions[i], 2);
                    onlineDetailsActions.SetCellPosition(actions[i], new TableLayoutPanelCellPosition(i * 2, 0));
                    actions[i].AutoSize = false; actions[i].Dock = DockStyle.Fill; actions[i].MinimumSize = Size.Empty;
                    actions[i].Margin = new Padding(0, 0, i < 2 ? ScaleCatalog39(6) : 0, 0); actions[i].Visible = true;
                }
                onlineDetailsActions.Height = actionHeight;
                onlineDetailsActions.Visible = true;
                onlineCard.RowStyles[1].SizeType = SizeType.Absolute; onlineCard.RowStyles[1].Height = actionHeight;
                ArrangeOnlineSelectionText312();
            }
            finally { onlineDetailsActions.ResumeLayout(true); onlineCard.ResumeLayout(true); }
        }

        private void ArrangeCompactCatalogSite3180()
        {
            // Docking and the native scrollbar can change the browser width.
            // That width changes its wrapped status/action height, so settle
            // the actual minimum after each layout instead of retaining the
            // first measurement while the outer arrangement guard is active.
            for (int pass = 0; pass < 3; pass++)
            {
                int width = onlineSiteHost.ClientSize.Width;
                int minimum = CatalogBrowserMinimum312();
                var scrollMinimum = new Size(0, minimum);
                if (onlineSiteHost.AutoScrollMinSize != scrollMinimum) onlineSiteHost.AutoScrollMinSize = scrollMinimum;
                foreach (Form browser in onlineSiteHost.Controls.OfType<Form>())
                {
                    // The real embedded browser keeps its full interaction
                    // area; a short center scrolls to its recovery actions.
                    if (browser.Dock != DockStyle.Top) browser.Dock = DockStyle.Top;
                    int browserHeight = Math.Max(minimum, onlineSiteHost.ClientSize.Height);
                    if (browser.Height != browserHeight) browser.Height = browserHeight;
                    browser.PerformLayout();
                }
                onlineSiteHost.PerformLayout();
                if (width == onlineSiteHost.ClientSize.Width && minimum == CatalogBrowserMinimum312()) break;
            }
        }

        private static void ClearCompactCatalogMenu3180(ContextMenuStrip menu)
        { foreach (ToolStripItem item in menu.Items.Cast<ToolStripItem>().ToArray()) item.Dispose(); menu.Items.Clear(); }

        private static ToolStripMenuItem CompactCatalogCommand3180(string text, string name, StudioIcon3150 icon,
            EventHandler action = null, bool enabled = true)
        {
            var item = new ToolStripMenuItem(text) { Name = name, Enabled = enabled };
            if (action != null) item.Click += action;
            StudioMenuRenderer3150.SetGlyph3180(item, icon); return item;
        }

        private void ShowCompactCatalogViews3180()
        {
            ClearCompactCatalogMenu3180(onlineCompactViewMenu3180);
            string[] captions = { "Каталог MIDI", "Сайт внутри приложения", "Сохранённые композиции" };
            StudioIcon3150[] icons = { StudioIcon3150.Catalog, StudioIcon3150.Window, StudioIcon3150.Save };
            for (int mode = 0; mode < captions.Length; mode++)
            {
                int captured = mode;
                var item = CompactCatalogCommand3180(captions[mode], "catalog.view." + mode, icons[mode],
                    async (s, e) => { SetCompactCatalogExpansion3180(0); await SelectOnlineViewAsync(captured); });
                item.Checked = onlineCompactView3180 == mode; onlineCompactViewMenu3180.Items.Add(item);
            }
            onlineCompactViewMenu3180.Show(onlineCompactViewButton3180, new Point(0, onlineCompactViewButton3180.Height));
        }

        private ToolStripMenuItem CompactCatalogChoice3180(string text, string name, ComboBox source, bool enabled)
        {
            var menu = CompactCatalogCommand3180(text, name, StudioIcon3150.Settings, enabled: enabled && source.Enabled);
            for (int index = 0; index < source.Items.Count; index++)
            {
                int captured = index;
                var item = CompactCatalogCommand3180(Convert.ToString(source.Items[index]), name + "." + index,
                    StudioIcon3150.None, (s, e) => source.SelectedIndex = captured);
                item.Checked = source.SelectedIndex == index; menu.DropDownItems.Add(item);
            }
            return menu;
        }

        private void ShowCompactCatalogFilters3180()
        {
            ClearCompactCatalogMenu3180(onlineCompactFilterMenu3180);
            bool native = onlineCompactView3180 == 0;
            onlineCompactFilterMenu3180.Items.Add(CompactCatalogChoice3180("Порядок · " + onlineSort.Text, "catalog.filter.sort", onlineSort, native));
            onlineCompactFilterMenu3180.Items.Add(CompactCatalogChoice3180("Период · " + onlinePeriod.Text, "catalog.filter.period", onlinePeriod, native));
            onlineCompactFilterMenu3180.Items.Add(CompactCatalogChoice3180("Композиции · " + onlineFilter.Text, "catalog.filter.authors", onlineFilter, native));
            onlineCompactFilterMenu3180.Items.Add(new ToolStripSeparator());
            var history = CompactCatalogCommand3180("Недавние поиски", "catalog.search.history", StudioIcon3150.History,
                enabled: native && onlineRecent3130.Enabled);
            history.DropDown.ShowItemToolTips = true;
            foreach (CatalogSearchHistoryEntry3130 entry in onlineSearchHistory3130.Snapshot())
            {
                CatalogSearchHistoryEntry3130 captured = entry;
                string fullText = entry.ToString();
                // A 200-character query must not make the native menu wider
                // than the screen. The original query and accessible text stay
                // complete; ampersands in a search are literal, not mnemonics.
                var recent = CompactCatalogCommand3180(CompactCatalogHistoryText3180(fullText).Replace("&", "&&"),
                    "catalog.search.recent", StudioIcon3150.Search,
                    async (s, e) => await ApplyOnlineSearchSnapshot3130Async(captured.ToQuery()));
                recent.ToolTipText = fullText; recent.AccessibleName = fullText;
                history.DropDownItems.Add(recent);
            }
            if (history.DropDownItems.Count == 0) history.Enabled = false;
            onlineCompactFilterMenu3180.Items.Add(history);
            onlineCompactFilterMenu3180.Items.Add(CompactCatalogCommand3180("Сбросить фильтры", "catalog.filter.reset", StudioIcon3150.Undo,
                async (s, e) => await ApplyOnlineSearchSnapshot3130Async(CatalogSearchHistory3130.ResetFilters(CurrentOnlineQuery(1))),
                native && onlineResetFilters3130.Enabled));
            var append = CompactCatalogCommand3180("Добавлять страницы к списку", "catalog.pages.append", StudioIcon3150.Catalog,
                (s, e) => onlineAppend.Checked = !onlineAppend.Checked, native && onlineAppend.Enabled);
            append.Checked = onlineAppend.Checked; onlineCompactFilterMenu3180.Items.Add(append);
            onlineCompactFilterMenu3180.Show(onlineCompactFilters3180, new Point(0, onlineCompactFilters3180.Height));
        }

        private string CompactCatalogHistoryText3180(string text)
        {
            if (string.IsNullOrEmpty(text)) return "";
            int budget = Math.Max(120, Math.Min(ScaleCatalog39(560),
                Screen.FromControl(onlineCompactFilters3180).WorkingArea.Width - ScaleCatalog39(112)));
            Func<string, int> measure = value => TextRenderer.MeasureText(value, StudioTheme.MenuFont, Size.Empty,
                TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width;
            if (text.Length <= 64 && measure(text) <= budget) return text;
            int low = 0, high = Math.Min(64, text.Length);
            while (low < high)
            {
                int middle = (low + high + 1) / 2;
                if (measure(text.Substring(0, middle) + "…") <= budget) low = middle;
                else high = middle - 1;
            }
            int length = low > 0 && char.IsHighSurrogate(text[low - 1]) ? low - 1 : low;
            return text.Substring(0, length) + "…";
        }

        private void ShowCompactCatalogActions3180()
        {
            ClearCompactCatalogMenu3180(onlineCompactMoreMenu3180);
            var song = CompactCatalogCommand3180("Выбранная композиция", "catalog.selection.actions", StudioIcon3150.Notes,
                enabled: onlineSongs.SelectedItems.Count > 0);
            song.DropDownItems.Add(CompactCatalogCommand3180("Открыть в Студии", "catalog.selection.open", StudioIcon3150.Open,
                async (s, e) => await LoadOnlineSelectionAsync(), onlineLoad.Enabled));
            song.DropDownItems.Add(CompactCatalogCommand3180("Прослушать / пауза", "catalog.selection.listen", StudioIcon3150.Headphones,
                async (s, e) => await StartSelectedOnlinePreviewAsync(), onlineCardPreviewButton.Enabled));
            song.DropDownItems.Add(CompactCatalogCommand3180("Добавить в библиотеку", "catalog.selection.library", StudioIcon3150.Save,
                async (s, e) => await AddOnlineSelectionToPlaylistAsync(), onlineAddToPlaylist.Enabled));
            song.DropDownItems.Add(CompactCatalogCommand3180("В очередь загрузки…", "catalog.selection.queue", StudioIcon3150.Import,
                async (s, e) => await EnqueueOnlineSelectionAsync(), onlineQueueAddButton.Enabled));
            song.DropDownItems.Add(new ToolStripSeparator());
            song.DropDownItems.Add(CompactCatalogCommand3180("Обновить сведения", "catalog.selection.metadata", StudioIcon3150.Info,
                async (s, e) => await RefreshOnlineMetadataSelectionAsync(), onlineMetadataRefresh.Enabled));
            song.DropDownItems.Add(CompactCatalogCommand3180("Обновить музыкальный файл", "catalog.selection.refresh", StudioIcon3150.Repeat,
                async (s, e) => await RefreshOnlineSongCopyAsync(), onlineSongRefresh.Enabled));
            song.DropDownItems.Add(CompactCatalogCommand3180("Сравнить / фрагмент", "catalog.selection.workspace", StudioIcon3150.Tracks,
                async (s, e) => await OpenCatalogMusicWorkspaceAsync(), onlineWorkspaceButton.Enabled));
            onlineCompactMoreMenu3180.Items.Add(song);
            onlineCompactMoreMenu3180.Items.Add(CompactCatalogCommand3180("Сведения о композиции", "catalog.details", StudioIcon3150.Info,
                (s, e) => SetCompactCatalogExpansion3180(1)));
            onlineCompactMoreMenu3180.Items.Add(CompactCatalogCommand3180("Импорт MIDI / ссылки…", "catalog.import", StudioIcon3150.Import,
                (s, e) => SetCompactCatalogExpansion3180(2), !IsDocumentBusy()));
            onlineCompactMoreMenu3180.Items.Add(CompactCatalogCommand3180(onlineQueueButton.Text, "catalog.downloads", StudioIcon3150.Import,
                async (s, e) => { await EnsureOnlineQueueAsync(); ShowOnlineQueueWindow(); }, onlineQueueButton.Enabled));
            onlineCompactMoreMenu3180.Items.Add(new ToolStripSeparator());
            onlineCompactMoreMenu3180.Items.Add(CompactCatalogChoice3180("Звучание при прослушивании", "catalog.preview.version", onlinePreviewSourceMode, true));
            onlineCompactMoreMenu3180.Items.Add(CompactCatalogCommand3180(onlineRefresh.Text, "catalog.reload", StudioIcon3150.Repeat,
                async (s, e) => await RefreshCompactCatalog3180Async(), onlineRefresh.Enabled));
            var source = onlineSongs as CatalogSongListView;
            var ordering = CompactCatalogCommand3180("Порядок загруженных", "catalog.loaded.order", StudioIcon3150.Catalog);
            string[] sortNames = { "Название", "Автор", "Длительность", "Количество нот", "Прослушивания" };
            for (int column = 0; source != null && column < source.Columns.Count; column++)
            {
                int captured = column;
                var item = CompactCatalogCommand3180(sortNames[column] + (onlineColumn == column ? onlineDescending ? " · по убыванию" : " · по возрастанию" : ""),
                    "catalog.loaded.order." + column, StudioIcon3150.None, (s, e) => source.SortColumn3180(captured));
                item.Checked = onlineColumn == column; ordering.DropDownItems.Add(item);
            }
            onlineCompactMoreMenu3180.Items.Add(ordering);
            var recovery = CompactCatalogCommand3180("Помощь и восстановление", "catalog.recovery", StudioIcon3150.Info);
            recovery.DropDownItems.Add(CompactCatalogCommand3180("Полное состояние каталога", "catalog.status", StudioIcon3150.Info,
                (s, e) => ShowOnlineStatusDetails()));
            recovery.DropDownItems.Add(CompactCatalogCommand3180("Открыть сохранённые", "catalog.recovery.saved", StudioIcon3150.Save,
                async (s, e) => await SelectOnlineViewAsync(2), onlineRecoverySaved3130.Enabled));
            recovery.DropDownItems.Add(CompactCatalogCommand3180("Открыть сайт внутри приложения", "catalog.recovery.site", StudioIcon3150.Window,
                async (s, e) => await SelectOnlineViewAsync(1), onlineRecoverySite3130.Enabled));
            recovery.DropDownItems.Add(CompactCatalogCommand3180("Настройки звука", "catalog.recovery.audio", StudioIcon3150.Volume,
                (s, e) => OpenSettingsSection311("preview"), !IsDocumentBusy()));
            recovery.DropDownItems.Add(CompactCatalogCommand3180("Хранение и диагностика", "catalog.recovery.storage", StudioIcon3150.Settings,
                (s, e) => OpenSettingsSection311("storage"), !IsDocumentBusy()));
            recovery.DropDownItems.Add(CompactCatalogCommand3180("Выбрать MIDI / .sequence…", "catalog.recovery.file", StudioIcon3150.Open,
                OnlineOpenFile, onlineOpenFile.Enabled));
            onlineCompactMoreMenu3180.Items.Add(recovery);
            onlineCompactMoreMenu3180.Show(onlineCompactMore3180, new Point(0, onlineCompactMore3180.Height));
        }

        private async Task RefreshCompactCatalog3180Async()
        {
            if (onlinePreviewIssue3130) { await StartOnlinePreviewAsync(); return; }
            var retry = onlineIssue3130 == null ? null : onlineRetryAction;
            if (retry != null && !IsCatalogBrowsingBlocked() && onlineCatalogReadCancellation == null) await retry();
            else if (onlineViewMode == 2) await ShowLocalOnlineSongsAsync();
            else await LoadOnlineCatalogWithPolicyAsync(CurrentOnlineQuery(onlinePage), true);
        }

        private sealed class CompactCatalogViewport3180 : StudioBufferedPanel3163
        {
            private Control focusAtUserScroll3180;
            private Control activeAtUserScroll3180;
            private bool preserveUserScroll3180;

            protected override void OnScroll(ScrollEventArgs e)
            {
                RememberUserScroll3180();
                base.OnScroll(e);
            }

            protected override void OnMouseWheel(MouseEventArgs e)
            {
                Point before = AutoScrollPosition;
                base.OnMouseWheel(e);
                // ScrollableControl moves its display rectangle directly for
                // a wheel gesture; that route need not raise the Scroll event.
                if (AutoScrollPosition != before) RememberUserScroll3180();
            }

            protected override Point ScrollToControl(Control activeControl)
            {
                // Form layout can ask every scrolling ancestor to reveal the
                // same deeply nested focused input, not just its section panel.
                // Preserve an explicit scroll while that captured focus path
                // is unchanged. A different requested control, new Tab/click
                // target or resize still follows native behavior. An explicit
                // reveal of the same focused input uses this identical API and
                // therefore also preserves the user's scroll position.
                // Compare model and HWND focus: Tab can update ActiveControl
                // before Windows has delivered WM_SETFOCUS.
                Control capturedFocus = focusAtUserScroll3180 ?? activeAtUserScroll3180;
                if (preserveUserScroll3180 && activeControl != null
                    && Contains(activeControl) && capturedFocus != null
                    && (ReferenceEquals(activeControl, capturedFocus) || activeControl.Contains(capturedFocus))
                    && ReferenceEquals(activeAtUserScroll3180, ActiveLeaf3180())
                    && ReferenceEquals(focusAtUserScroll3180, FocusedLeaf3180()))
                    return AutoScrollPosition;
                preserveUserScroll3180 = false;
                return base.ScrollToControl(activeControl);
            }

            protected override void OnSizeChanged(EventArgs e)
            {
                preserveUserScroll3180 = false;
                base.OnSizeChanged(e);
            }

            protected override void OnFontChanged(EventArgs e)
            {
                preserveUserScroll3180 = false;
                base.OnFontChanged(e);
            }

            protected override void OnLeave(EventArgs e)
            {
                preserveUserScroll3180 = false;
                base.OnLeave(e);
            }

            private void RememberUserScroll3180()
            {
                focusAtUserScroll3180 = FocusedLeaf3180();
                activeAtUserScroll3180 = ActiveLeaf3180();
                preserveUserScroll3180 = true;
            }

            private Control ActiveLeaf3180()
            {
                Control current = FindForm();
                var container = current as ContainerControl;
                while (container != null && container.ActiveControl != null
                    && !ReferenceEquals(container.ActiveControl, current))
                {
                    current = container.ActiveControl;
                    container = current as ContainerControl;
                }
                return current;
            }

            private Control FocusedLeaf3180()
            {
                Control current = this;
                while (current.ContainsFocus)
                {
                    if (current.Focused) return current;
                    Control next = null;
                    foreach (Control child in current.Controls)
                        if (child.ContainsFocus) { next = child; break; }
                    if (next == null) return current;
                    current = next;
                }
                return null;
            }
        }
    }
}
