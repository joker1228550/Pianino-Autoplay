using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private ToolStripItem[] neonOriginalPlaylistCommands3180, neonOriginalCollectionCommands3180;
        private readonly Dictionary<int, ToolStripItem> neonCommandMap3180 = new Dictionary<int, ToolStripItem>();
        private ContextMenuStrip neonPartMenu3180, neonTransportCommands3180;
        private ListBox neonQueueList3180;
        private StudioListScrollHost3182 neonQueueScroll3182;
        private PlaylistQueueDisplay3140 neonQueueDisplay3180;
        private string neonQueueCacheKey3180 = "";
        private ToolStripMenuItem neonCollectionChoice3180, neonSortChoice3180, neonListenSelected3180, neonManualSelected3180;
        internal int NeonPreservedCommandCount3180 { get { return neonCommandMap3180.Count; } }
        internal ToolStripItem NeonPreservedCommand3180(int id) { ToolStripItem item; return neonCommandMap3180.TryGetValue(id, out item) ? item : null; }
        private ToolStripItem[] OriginalPlaylistCommands3180 { get { return neonOriginalPlaylistCommands3180 ?? playlistActionsMenu.Items.Cast<ToolStripItem>().ToArray(); } }
        private ToolStripItem[] OriginalCollectionCommands3180 { get { return neonOriginalCollectionCommands3180 ?? playlistCollectionsMenu.Items.Cast<ToolStripItem>().ToArray(); } }

        private ToolStripMenuItem NeonGroup3180(string name, string text, params ToolStripItem[] children)
        {
            var group = new ToolStripMenuItem(text) { Name = name, AccessibleName = text };
            foreach (var child in children) if (child != null) group.DropDownItems.Add(child);
            group.DropDown.Renderer = new StudioMenuRenderer3150();
            group.DropDown.Font = StudioTheme.MenuFont; group.DropDown.BackColor = StudioTheme.Panel;
            group.DropDown.ForeColor = StudioTheme.Text; group.DropDown.Padding = new Padding(8);
            return group;
        }
        private ToolStripItem PreserveNeonCommand3180(int id, ToolStripItem item)
        { item.Name = "NeonCommand3180_" + id; neonCommandMap3180[id] = item; return item; }
        private ToolStripMenuItem NeonCommand3180(int id, string text, EventHandler callback)
        { var item = new ToolStripMenuItem(text); item.Click += callback; PreserveNeonCommand3180(id, item); return item; }

        private void InitializeNeonMenus3180()
        {
            neonOriginalPlaylistCommands3180 = playlistActionsMenu.Items.Cast<ToolStripItem>().ToArray();
            neonOriginalCollectionCommands3180 = playlistCollectionsMenu.Items.Cast<ToolStripItem>().ToArray();
            var p = neonOriginalPlaylistCommands3180; var c = neonOriginalCollectionCommands3180;
            Func<string, ToolStripItem> find = text => p.First(item => item.Text == text);
            ToolStripItem duplicates = find("Найти одинаковые клавиатурные партии…"), selectAll = find("Выбрать все показанные"),
                reset = find("Сбросить поиск и фильтр"), moveUp = find("Переместить выше"), moveDown = find("Переместить ниже");
            PreserveNeonCommand3180(1, p[0]); PreserveNeonCommand3180(2, p[1]); PreserveNeonCommand3180(3, p[2]);
            PreserveNeonCommand3180(4, p[4]); PreserveNeonCommand3180(5, p[5]); PreserveNeonCommand3180(6, p[6]);
            PreserveNeonCommand3180(7, restoreStudioDraftItem); PreserveNeonCommand3180(8, playlistPlayMenuItem);
            PreserveNeonCommand3180(9, playlistPreviousMenuItem); PreserveNeonCommand3180(10, playlistNextMenuItem); PreserveNeonCommand3180(11, playlistStopMenuItem);
            PreserveNeonCommand3180(12, moveUp); PreserveNeonCommand3180(13, moveDown);
            PreserveNeonCommand3180(14, playlistQueueNextItem); PreserveNeonCommand3180(15, playlistQueueLastItem); PreserveNeonCommand3180(16, playlistQueueRemoveItem);
            PreserveNeonCommand3180(17, playlistQueueViewItem); PreserveNeonCommand3180(18, playlistRestoreSessionItem); PreserveNeonCommand3180(19, duplicates);
            PreserveNeonCommand3180(20, playlistFavourite39); PreserveNeonCommand3180(21, playlistTags39); PreserveNeonCommand3180(22, playlistVerified39);
            PreserveNeonCommand3180(23, playlistMetadata39); PreserveNeonCommand3180(24, playlistTransfer39); PreserveNeonCommand3180(25, playlistBatchRename39);
            PreserveNeonCommand3180(26, selectAll); PreserveNeonCommand3180(27, reset);
            int[] collectionIndices = { 0, 1, 2, 3, 5, 6, 7, 9, 10, 11, 12 };
            for (int i = 0; i < collectionIndices.Length; i++) PreserveNeonCommand3180(28 + i, c[collectionIndices[i]]);
            PreserveNeonCommand3180(39, playlistAddMenu.Items[0]); PreserveNeonCommand3180(40, playlistAddMenu.Items[1]);
            var openScore = new ToolStripMenuItem("Открыть MIDI или композицию…");
            openScore.Click += async (sender, args) => await ChooseCompositionFile3180Async();
            StudioMenuRenderer3150.SetGlyph3180(openScore, StudioIcon3150.Open);
            var enterNotes = new ToolStripMenuItem("Ввести ноты вручную");
            enterNotes.Click += async (sender, args) =>
            {
                if (IsDocumentBusy() || isClosing || IsDisposed) return;
                long revision = Autoplayer.CurrentDocumentRevision;
                tabControl1.SelectedTab = MainTabPage;
                await studioTabTransitionTask;
                if (IsDocumentBusy() || isClosing || IsDisposed || Autoplayer.CurrentDocumentRevision != revision) return;
                if (Autoplayer.IsTimedSong) ToggleManualNotation(); else BeginStudioManualEntry39();
            };
            var findMusic = new ToolStripMenuItem("Найти в каталоге MIDI");
            findMusic.Click += (sender, args) => tabControl1.SelectedTab = MidiFilesTabPage;
            playlistAddMenu.Items[0].Text = "Добавить файлы в список…";
            playlistAddMenu.Items[1].Text = "Добавить папку в список…";
            playlistAddMenu.Items.Insert(0, new ToolStripSeparator());
            playlistAddMenu.Items.Insert(0, findMusic); playlistAddMenu.Items.Insert(0, enterNotes); playlistAddMenu.Items.Insert(0, openScore);
            playlistAddMenu.Opening += (sender, args) =>
            {
                openScore.Enabled = enterNotes.Enabled = !IsDocumentBusy();
                enterNotes.Text = Autoplayer.IsTimedSong ? "Открыть MIDI как текст…" : "Ввести ноты вручную";
            };
            playlistActionsMenu.Items.Clear(); playlistCollectionsMenu.Items.Clear();
            p[2].Text = "Найти исходный файл…"; moveUp.Text = "Переместить выше в списке"; moveDown.Text = "Переместить ниже в списке";
            neonListenSelected3180 = new ToolStripMenuItem("Прослушать");
            neonListenSelected3180.Click += async (s, e) => await PlayNeonSelected3180Async(true, false);
            neonManualSelected3180 = new ToolStripMenuItem("Самостоятельно");
            neonManualSelected3180.Click += async (s, e) => await PlayNeonSelected3180Async(false, true);
            playlistPlayMenuItem.Text = "Автоматически";
            var game = NeonGroup3180("NeonCompositionGame3180", "Играть в игре", playlistPlayMenuItem, neonManualSelected3180);
            var queue = NeonGroup3180("NeonCompositionQueue3180", "Очередь", playlistQueueNextItem, playlistQueueLastItem, playlistQueueRemoveItem, new ToolStripSeparator(), playlistQueueViewItem);
            var edit = NeonGroup3180("NeonCompositionEdit3180", "Изменить", p[1], playlistBatchRename39, playlistTags39, playlistTransfer39, playlistVerified39,
                playlistMetadata39, new ToolStripSeparator(), moveUp, moveDown);
            playlistActionsMenu.Items.AddRange(new[] { p[0], neonListenSelected3180, game, new ToolStripSeparator(), queue, playlistFavourite39, edit, p[2], new ToolStripSeparator(), p[4] });
            StudioMenuRenderer3150.SetDestructive3180(p[4]);
            StudioMenuRenderer3150.SetGlyph3180(p[0], StudioIcon3150.Open);
            StudioMenuRenderer3150.SetGlyph3180(neonListenSelected3180, StudioIcon3150.Headphones);
            StudioMenuRenderer3150.SetGlyph3180(playlistFavourite39, StudioIcon3150.Favourite);
            StudioMenuRenderer3150.SetGlyph3180(game, StudioIcon3150.Play);
            playlistActionsMenu.Opening += (s, e) => RefreshNeonMenus3180();

            var addFiles = new ToolStripMenuItem("Файлы…"); addFiles.Click += async (s, e) => await ChoosePlaylistFilesAsync();
            var addFolder = new ToolStripMenuItem("Папка…"); addFolder.Click += async (s, e) => await ChoosePlaylistFolderAsync();
            var collections = NeonGroup3180("NeonCollections3180", "Подборки", c[0], c[1], c[2], c[3], new ToolStripSeparator(), c[5], c[6], c[7]);
            neonCollectionChoice3180 = NeonGroup3180("NeonSelectCollection3180", "Показать подборку");
            neonSortChoice3180 = NeonGroup3180("NeonSortLibrary3180", "Сортировка");
            var shuffle = new ToolStripMenuItem("Случайный порядок") { Name = "NeonShuffle3180", CheckOnClick = true, Checked = playlistShuffle.Checked };
            shuffle.CheckedChanged += (sender, args) =>
            { if (playlistShuffle.Checked != shuffle.Checked) playlistShuffle.Checked = shuffle.Checked; };
            playlistCollectionsMenu.Items.AddRange(new ToolStripItem[] {
                NeonGroup3180("NeonLibraryAdd3180", "Добавить", addFiles, addFolder), collections, neonCollectionChoice3180, neonSortChoice3180, shuffle,
                NeonGroup3180("NeonLibraryExport3180", "Экспорт и резервная копия", c[9], c[10]),
                NeonGroup3180("NeonLibraryImport3180", "Импорт библиотеки", c[11], c[12]), new ToolStripSeparator(),
                NeonGroup3180("NeonLibrarySelection3180", "Выделение и поиск", selectAll, reset), duplicates, p[5], new ToolStripSeparator(), p[6] });
            StudioMenuRenderer3150.SetDestructive3180(p[6]);
            playlistCollectionsMenu.Opening += (s, e) =>
            {
                RefreshPlaylistActionMenu(); RefreshNeonMenus3180(); BuildNeonCollectionChoices3180();
                shuffle.Checked = playlistShuffle.Checked; shuffle.Enabled = playlistShuffle.Enabled;
            };

            neonPartMenu3180 = new StudioContextMenu3150 { Name = "NeonPartMenu3180" };
            var saveLibrary = NeonCommand3180(41, "Сохранить в мою музыку", SaveToPlaylistButton_Click);
            var saveFile = new ToolStripMenuItem("Сохранить в файл…") { Name = "NeonSaveFile3180" }; saveFile.Click += SaveButton_Click;
            var asText = new ToolStripMenuItem("Открыть как текст…") { Name = "NeonConvertNotation3180" }; asText.Click += (s, e) => ToggleManualNotation();
            var clear = new ToolStripMenuItem("Очистить открытую партию…"); clear.Click += ClearNotesButton_Click; StudioMenuRenderer3150.SetDestructive3180(clear);
            var scope = new ToolStripMenuItem("Исполнение и повтор…") { Name = "NeonExecutionOptions3180" }; scope.Click += (s, e) => studioPlaybackOptions3150.ContextMenuStrip.Show(neonPartActions3180, new Point(0, neonPartActions3180.Height));
            var prepare = new ToolStripMenuItem("Подготовить к игре…") { Name = "NeonPrepareGame3180" };
            prepare.Click += async (s, e) => await PrepareStableGameInput3161Async();
            var parameters = new ToolStripMenuItem("Параметры композиции…") { Name = "NeonCompositionParameters3180" };
            parameters.Click += async (s, e) => await GuardWorkbenchAsync(OpenCompositionSettings311Async);
            neonPartMenu3180.Items.AddRange(new ToolStripItem[] { saveLibrary, saveFile, asText, new ToolStripSeparator(),
                restoreStudioDraftItem, playlistRestoreSessionItem, parameters, scope, prepare, new ToolStripSeparator(), clear });
            neonPartMenu3180.Opening += (s, e) =>
            {
                RefreshPlaylistActionMenu();
                saveLibrary.Enabled = SaveToPlaylistButton.Enabled; saveFile.Enabled = SaveButton.Enabled;
                asText.Text = isExactMidiDocument ? "Открыть как текст…" : "Вернуть MIDI";
                asText.Enabled = ManualNotationButton.Enabled && (isExactMidiDocument || manualConversionBackup != null);
                clear.Enabled = ClearNotesButton.Enabled; scope.Enabled = studioExecutionScope.Enabled; prepare.Enabled = studioPrepareGameButton3175.Enabled;
                parameters.Enabled = compositionSettingsButton311.Enabled;
            };
            neonPartActions3180.Click += (s, e) => neonPartMenu3180.Show(neonPartActions3180, new Point(0, neonPartActions3180.Height));
            // These command objects remain owned for command-search consumers;
            // the visible previous/next/stop buttons call the same controllers.
            neonTransportCommands3180 = new StudioContextMenu3150 { Name = "NeonTransportCommands3180" };
            neonTransportCommands3180.Items.AddRange(new ToolStripItem[] { playlistPreviousMenuItem, playlistNextMenuItem, playlistStopMenuItem });
            Disposed += (s, e) => { neonPartMenu3180.Dispose(); neonTransportCommands3180.Dispose(); };
        }

        private void RefreshNeonMenus3180()
        {
            if (neonListenSelected3180 == null) return;
            var undo = NeonPreservedCommand3180(5);
            if (undo != null) undo.ToolTipText = CanUndoReceipt3130(playlistUndoReceipt3130)
                ? playlistUndoCaption3130.Text + ". Вернуть именно эту группу в прежнее место." : "Отменить последнее удаление из списка.";
            bool ready = !IsDocumentBusy() && !playlistQueryPending311 && SelectedPlaylistEntry != null;
            neonListenSelected3180.Enabled = neonManualSelected3180.Enabled = ready;
            playlistBatchRename39.Visible = SelectedPlaylistEntries39().Length > 1;
            neonOriginalPlaylistCommands3180[1].Visible = !playlistBatchRename39.Visible;
            neonCommandMap3180[12].Enabled = neonCommandMap3180[13].Enabled = ready && CanReorderPlaylist();
            RefreshNeonMenuGroups3180(playlistActionsMenu.Items); RefreshNeonMenuGroups3180(playlistCollectionsMenu.Items);
        }
        private static void RefreshNeonMenuGroups3180(ToolStripItemCollection items)
        {
            foreach (var item in items.OfType<ToolStripMenuItem>())
                if (item.HasDropDownItems)
                { RefreshNeonMenuGroups3180(item.DropDownItems); item.Enabled = item.DropDownItems.Cast<ToolStripItem>().Any(child => !(child is ToolStripSeparator) && child.Enabled && child.Available); }
        }

        private void BuildNeonCollectionChoices3180()
        {
            foreach (ToolStripItem item in neonCollectionChoice3180.DropDownItems.Cast<ToolStripItem>().ToArray()) item.Dispose();
            neonCollectionChoice3180.DropDownItems.Clear();
            for (int i = 0; i < playlistCollectionChoice.Items.Count; i++)
            {
                int index = i; var item = new ToolStripMenuItem(playlistCollectionChoice.GetItemText(playlistCollectionChoice.Items[i]))
                    { Checked = playlistCollectionChoice.SelectedIndex == i, Enabled = playlistCollectionChoice.Enabled };
                item.Click += (s, e) => playlistCollectionChoice.SelectedIndex = index; neonCollectionChoice3180.DropDownItems.Add(item);
            }
            foreach (ToolStripItem item in neonSortChoice3180.DropDownItems.Cast<ToolStripItem>().ToArray()) item.Dispose();
            neonSortChoice3180.DropDownItems.Clear();
            for (int i = 0; i < playlistSort.Items.Count; i++)
            {
                int index = i; var item = new ToolStripMenuItem(playlistSort.GetItemText(playlistSort.Items[i])) { Checked = playlistSort.SelectedIndex == i, Enabled = playlistSort.Enabled };
                item.Click += (s, e) => playlistSort.SelectedIndex = index; neonSortChoice3180.DropDownItems.Add(item);
            }
            neonCollectionChoice3180.Enabled = playlistCollectionChoice.Enabled; neonSortChoice3180.Enabled = playlistSort.Enabled;
        }

        private async Task PlayNeonSelected3180Async(bool local, bool manual)
        {
            var entry = SelectedPlaylistEntry;
            if (entry == null || IsDocumentBusy() || playlistQueryPending311) return;
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            bool opened = await OpenPlaylistEntry3180Async(entry);
            if (!opened || isClosing || IsDisposed || !studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                || IsDocumentBusy() || !IsPlaylistRowOpened(entry)) return;
            tabControl1.SelectedTab = MainTabPage;
            neonDestination3180.SelectItem(local ? 1 : 0); neonMode3180.SelectItem(manual ? 1 : 0);
            await StartNeonPlaybackWithOrder3180Async(acceptedStartEpoch, IntPtr.Zero);
        }

        private void InitializeNeonQueue3180()
        {
            neonQueueList3180 = new ListBox { Name = "NeonQueueList3180", BackColor = StudioTheme.Panel, ForeColor = StudioTheme.Text,
                BorderStyle = BorderStyle.None, IntegralHeight = false, DrawMode = DrawMode.OwnerDrawFixed, Visible = false,
                AccessibleName = "Очередь композиций: двойной щелчок открывает в студии" };
            neonLibrary3180.Controls.Add(neonQueueList3180);
            neonQueueScroll3182 = StudioListScrollHost3182.Wrap(neonQueueList3180, false);
            neonQueueList3180.DrawItem += (s, e) =>
            {
                if (e.Index < 0 || e.Index >= neonQueueList3180.Items.Count) return;
                var row = neonQueueList3180.Items[e.Index] as PlaylistQueueDisplayRow3140;
                PlaylistEntry entry;
                if (row != null && playlistQueueEntries3140 != null && playlistQueueEntries3140.TryGetValue(row.Row.Id, out entry))
                    DrawNeonPlaylistRow3180(e, entry, neonQueueList3180.Font);
                else
                {
                    using (var fill = new SolidBrush(StudioTheme.Panel)) e.Graphics.FillRectangle(fill, e.Bounds);
                    TextRenderer.DrawText(e.Graphics, row?.Title ?? "Недоступная композиция", neonQueueList3180.Font,
                        Rectangle.Inflate(e.Bounds, -10, -5), StudioTheme.Error, TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
                }
            };
            neonQueueList3180.DoubleClick += async (s, e) =>
            {
                var row = neonQueueList3180.SelectedItem as PlaylistQueueDisplayRow3140; PlaylistEntry entry;
                if (row != null && playlistQueueEntries3140 != null && playlistQueueEntries3140.TryGetValue(row.Row.Id, out entry)) await OpenPlaylistEntry3180Async(entry);
            };
            var queueMenu = new StudioContextMenu3150();
            queueMenu.Items.Add("Очередь и длительность…", null, async (s, e) => await ShowPlaylistQueueAsync());
            neonQueueList3180.ContextMenuStrip = queueMenu; Disposed += (s, e) => queueMenu.Dispose();
        }

        private async Task SelectNeonLibraryTab3180Async()
        {
            if (neonLibraryTabs3180.SelectedIndex != 2 && playlistWorkspace != null && playlistCollectionChoice.Enabled)
            {
                Task previous = playlistViewChangeTask;
                playlistViewChangeTask = ChangePlaylistViewAsync(previous, ActiveCollectionId, neonLibraryTabs3180.SelectedIndex == 1 ? "favourite" : "all");
                await playlistViewChangeTask;
            }
            bool queue = neonLibraryTabs3180.SelectedIndex == 2;
            neonListHost3180.Visible = !queue; neonQueueScroll3182.Visible = queue;
            if (queue) { neonQueueDisplay3180 = null; RefreshNeonQueue3180(); neonQueueScroll3182.BringToFront(); }
        }

        private void RefreshNeonQueue3180()
        {
            if (neonQueueList3180 == null || playlistWorkspace == null || playlistLibrary == null) return;
            var display = CapturePlaylistQueueDisplay3140();
            int count = display.Rows.Length;
            neonLibraryTabs3180.SetItemText(2, count > 0 ? "Очередь · " + count : "Очередь");
            if (neonLibraryTabs3180.SelectedIndex != 2) return;
            neonCount3180.Text = count.ToString();
            string search = playlistSearch.Text.Trim();
            if (ReferenceEquals(neonQueueDisplay3180, display) && search == neonQueueCacheKey3180) return;
            neonQueueDisplay3180 = display; neonQueueCacheKey3180 = search;
            string selected = (neonQueueList3180.SelectedItem as PlaylistQueueDisplayRow3140)?.Row.Key;
            neonQueueList3180.BeginUpdate();
            try
            {
                neonQueueList3180.Items.Clear();
                foreach (var row in display.Rows)
                {
                    if (search.Length > 0 && (row.Title ?? "").IndexOf(search, StringComparison.CurrentCultureIgnoreCase) < 0) continue;
                    int index = neonQueueList3180.Items.Add(row); if (row.Row.Key == selected) neonQueueList3180.SelectedIndex = index;
                }
            }
            finally { neonQueueList3180.EndUpdate(); }
            toolTip1.SetToolTip(neonQueueList3180, display.Heading + ". " + display.Summary + " " + display.Hint);
        }

        private void UpdateNeonPlaylistMetrics3180()
        {
            if (neonShell3180 == null) return;
            int height = Math.Max((int)Math.Round(64 * StudioDpiScale39), PlaylistSongsListBox.Font.Height * 2 + 20);
            PlaylistSongsListBox.ItemHeight = height; PlaylistSongsListBox.BorderStyle = BorderStyle.None; PlaylistSongsListBox.BackColor = StudioTheme.Panel;
            if (neonQueueList3180 != null) { neonQueueList3180.Font = PlaylistSongsListBox.Font; neonQueueList3180.ItemHeight = height; }
        }

        private void DrawNeonPlaylistRow3180(DrawItemEventArgs e, PlaylistEntry entry, Font font)
        {
            if (entry == null) return;
            float scale = StudioDpiScale39; Func<int, int> px = n => (int)Math.Round(n * scale);
            bool selected = (e.State & DrawItemState.Selected) != 0, playing = entry.Id == playlistPlayingId;
            using (var fill = new SolidBrush(selected ? StudioTheme.Selection : StudioTheme.Panel)) e.Graphics.FillRectangle(fill, e.Bounds);
            if (selected || playing) using (var pen = new Pen(StudioTheme.Accent, px(3))) e.Graphics.DrawLine(pen, e.Bounds.Left + 2, e.Bounds.Top + px(8), e.Bounds.Left + 2, e.Bounds.Bottom - px(8));
            int rank = px(29), left = e.Bounds.Left + px(12), titleLeft = left + rank + px(9), durationWidth = px(46);
            TextRenderer.DrawText(e.Graphics, (e.Index + 1).ToString("00"), font, new Rectangle(left, e.Bounds.Top + px(10), rank, px(27)), StudioTheme.Muted,
                TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter);
            TextRenderer.DrawText(e.Graphics, (entry.IsFavourite ? "★ " : "") + entry.Title, playlistTitleFont ?? font,
                new Rectangle(titleLeft, e.Bounds.Top + px(10), Math.Max(1, e.Bounds.Right - titleLeft - durationWidth - px(16)), px(26)), StudioTheme.Text,
                TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
            TextRenderer.DrawText(e.Graphics, DurationText(entry), font, new Rectangle(e.Bounds.Right - durationWidth - px(10), e.Bounds.Top + px(13), durationWidth, px(22)), StudioTheme.Muted,
                TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.Right);
            string state = PlaylistRowState(entry); bool important = state == "Нет файла" || state == "Ошибка" || state == "Проверка…";
            string detail = important ? state : (string.IsNullOrEmpty(entry.Kind) ? "Ноты" : entry.Kind) + (entry.HasMetadata ? "  ·  " + entry.Notes.ToString("N0") + " нот" : "  ·  Чтение данных…");
            TextRenderer.DrawText(e.Graphics, detail, font, new Rectangle(titleLeft, e.Bounds.Top + px(36), Math.Max(1, e.Bounds.Right - titleLeft - px(12)), Math.Max(px(18), font.Height)),
                important && state != "Проверка…" ? StudioTheme.Error : StudioTheme.Muted,
                TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
            using (var pen = new Pen(Color.FromArgb(70, StudioTheme.Border))) e.Graphics.DrawLine(pen, e.Bounds.Left + px(10), e.Bounds.Bottom - 1, e.Bounds.Right - px(10), e.Bounds.Bottom - 1);
            StudioFocus3181.DrawItem(e);
        }
    }
}
