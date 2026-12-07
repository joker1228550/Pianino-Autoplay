using System;
using System.Drawing;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private StudioCatalogCards3180 onlineCards3180;

        // Call once after the existing catalog/workbench/theme constructors.
        // The real catalog control is retained as the canonical data owner.
        private void InitializeOnlineCatalogCards3180()
        {
            if (onlineCards3180 != null || onlineSongs == null || onlineSongs.Parent == null) return;
            var source = onlineSongs as CatalogSongListView;
            if (source == null) return;
            ListViewItem restoredTop = source.VisibleTopItem3180;
            source.CardsActive3180 = true;
            onlineCards3180 = new StudioCatalogCards3180(source)
            {
                Name = "OnlineCatalogCards3180", Dock = DockStyle.Fill, Margin = Padding.Empty,
                ContextMenuStrip = onlineSongs.ContextMenuStrip,
                PreviewAllowed3180 = () => !IsCatalogBrowsingBlocked() && !onlinePreviewSwitching
                    && (!IsOnlinePreviewActive || localPreviewCancellation == null || !localPreviewCancellation.IsCancellationRequested)
            };
            onlineCards3180.PreviewRequested3180 += async (sender, args) => await StartSelectedOnlinePreviewAsync();
            // WinForms intentionally ignores PerformClick on a hidden button.
            // The card is the visible command surface, so invoke its real
            // controller directly while retaining the same import transaction.
            onlineCards3180.OpenRequested3180 += async (sender, args) => await LoadOnlineSelectionAsync();
            Control results = onlineSongs.Parent;
            results.SuspendLayout();
            try
            {
                onlineSongs.Visible = false;
                onlineSongs.TabStop = false;
                results.Controls.Add(onlineCards3180);
                // Empty/error/recovery messages already have real backend state.
                // Keep those native siblings above the card presentation.
                onlineCards3180.SendToBack();
            }
            finally { results.ResumeLayout(true); }
            StudioTheme.Apply(onlineCards3180);
            if (restoredTop != null) source.RestoreTopItem3180(restoredTop);
            AddCatalogCardSortMenu3180(source);
            onlineStatus.TextChanged += (sender, args) => RefreshOnlineCatalogCardsActivity3180(0);
            onlinePreviewButton.TextChanged += (sender, args) => RefreshOnlineCatalogCardsActivity3180(0);
            InitializeCompactOnlineCatalog3180();
            RefreshOnlineCatalogCardsActivity3180(0);
        }

        private void AddCatalogCardSortMenu3180(CatalogSongListView source)
        {
            ContextMenuStrip menu = source.ContextMenuStrip;
            if (menu == null) return;
            string[] names = { "catalog.open", "catalog.listen", "catalog.queue", "catalog.metadata", "catalog.refresh", "catalog.workspace", "catalog.site" };
            StudioIcon3150[] glyphs = { StudioIcon3150.Open, StudioIcon3150.Headphones, StudioIcon3150.Import,
                StudioIcon3150.Info, StudioIcon3150.Repeat, StudioIcon3150.Tracks, StudioIcon3150.Window };
            for (int index = 0; index < Math.Min(names.Length, menu.Items.Count); index++)
            {
                ToolStripItem item = menu.Items[index];
                if (string.IsNullOrEmpty(item.Name)) item.Name = names[index];
                StudioMenuRenderer3150.SetGlyph3180(item, glyphs[index]);
            }
            // Table headers previously sorted the loaded rows. Preserve that
            // exact handler in a compact submenu instead of losing the feature.
            var sorting = new ToolStripMenuItem("Порядок загруженных")
                { Name = "catalog.sort.loaded", AccessibleName = "Сортировка загруженных композиций" };
            StudioMenuRenderer3150.SetGlyph3180(sorting, StudioIcon3150.Catalog);
            string[] captions = { "Название", "Автор", "Длительность", "Количество нот", "Прослушивания" };
            for (int column = 0; column < source.Columns.Count; column++)
            {
                int captured = column;
                var item = new ToolStripMenuItem(column < captions.Length ? captions[column] : source.Columns[column].Text)
                    { Name = "catalog.sort.column." + column };
                item.Click += (sender, args) => source.SortColumn3180(captured);
                sorting.DropDownItems.Add(item);
            }
            sorting.DropDownOpening += (sender, args) =>
            {
                for (int column = 0; column < sorting.DropDownItems.Count; column++)
                {
                    var item = (ToolStripMenuItem)sorting.DropDownItems[column];
                    item.Checked = onlineColumn == column;
                    item.Text = (column < captions.Length ? captions[column] : source.Columns[column].Text)
                        + (onlineColumn == column ? onlineDescending ? " · по убыванию" : " · по возрастанию" : "");
                }
            };
            menu.Items.Add(new ToolStripSeparator());
            menu.Items.Add(sorting);
        }

        // The shared shell supplies its existing animation phase. This surface
        // creates no extra playback timer and browsing never changes the source.
        private void RefreshOnlineCatalogCardsActivity3180(double phase)
        {
            if (onlineCards3180 == null || onlineCards3180.IsDisposed) return;
            StudioNavigationActivity3180 status = StudioNavigationActivity3180.None;
            if (IsOnlinePreviewActive)
                status = onlinePreviewIssue3130 ? StudioNavigationActivity3180.Error
                    : LocalPreviewTransport != null && LocalPreviewTransport.IsPaused ? StudioNavigationActivity3180.Paused
                    : localPreviewSessionStarted ? StudioNavigationActivity3180.Playing : StudioNavigationActivity3180.Analyzing;
            onlineCards3180.SetActivity3180(onlinePreviewSongId, status, phase);
        }

        private void SetOnlineCatalogCardsActivity3180(int songId, StudioNavigationActivity3180 status, double phase)
        {
            if (onlineCards3180 != null && !onlineCards3180.IsDisposed) onlineCards3180.SetActivity3180(songId, status, phase);
        }
    }
}
