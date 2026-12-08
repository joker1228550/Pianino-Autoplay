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
        private PlaylistLibrary playlistLibrary;
        private PlaylistAvailabilityCache playlistAvailability = new PlaylistAvailabilityCache();
        private readonly System.Windows.Forms.Timer playlistAvailabilityTimer = new System.Windows.Forms.Timer { Interval = 5000 };
        private string playlistLibraryFailure;
        private Control playlistPanel;
        private PlaylistSearchLayout3170 playlistSearchLayout;
        private TableLayoutPanel playlistSummaryLayout;
        private PlaylistManageActions3151 playlistManageLayout3151;
        private bool playlistCompactLayout, playlistLayoutUpdating;
        private bool playlistDensityChoice;
        private ToolStripMenuItem playlistStopMenuItem, playlistPlayMenuItem, playlistPreviousMenuItem, playlistNextMenuItem;
        private float playlistLayoutScale = -1;
        private int playlistLayoutWidth = -1;
        private int playlistVisibleCount, playlistTotalCount;
        private readonly TextBox playlistSearch = new DarkUI.Controls.DarkTextBox { Name = "playlistSearch", MaxLength = 512 };
        private readonly ComboBox playlistSort = new StudioComboBox { Name = "playlistSort", DropDownStyle = ComboBoxStyle.DropDownList };
        private readonly ComboBox playlistRepeat = new StudioComboBox { Name = "playlistRepeat", DropDownStyle = ComboBoxStyle.DropDownList };
        private readonly CheckBox playlistShuffle = new CheckBox { Name = "playlistShuffle", Text = "Случайно", AutoSize = true };
        private readonly Label playlistDetails = new Label { Name = "playlistDetails", AutoEllipsis = true };
        private readonly Label playlistSearchCaption = new Label { Name = "PlaylistSearchCaption", Text = "Поиск композиции" };
        private readonly Label playlistSortCaption = new Label { Name = "PlaylistSortCaption", Text = "Порядок" };
        private readonly Label playlistEmptyState = new Label { Name = "PlaylistEmptyState", TextAlign = ContentAlignment.MiddleCenter,
            Text = "Библиотека пуста · Нажмите «Добавить файлы…»" };
        private readonly Button playlistAddButton = new StudioButton { Name = "playlistAddButton", Text = "Добавить…",
            AccessibleName = "Добавить файлы в плейлист" };
        private readonly Button playlistMoreButton = new StudioButton { Name = "playlistMoreButton", Text = "⋯", AccessibleName = "Действия с выбранными композициями" };
        private readonly Button playlistUpButton = new StudioButton { Name = "playlistUpButton", Text = "↑" };
        private readonly Button playlistDownButton = new StudioButton { Name = "playlistDownButton", Text = "↓" };
        private readonly Button playlistPreviousButton = new StudioButton { Name = "playlistPreviousButton", Text = "‹", AccessibleName = "Предыдущая композиция" };
        private readonly Button playlistNextButton = new StudioButton { Name = "playlistNextButton", Text = "›", AccessibleName = "Следующая композиция" };
        private readonly Button playlistSelectedButton = new StudioButton { Name = "playlistSelectedButton", Text = "Играть выбранное" };
        private readonly Button playlistStopButton = new StudioButton { Name = "playlistStopButton", Text = "Стоп" };
        private readonly ContextMenuStrip playlistAddMenu = new StudioContextMenu3150();
        private readonly ContextMenuStrip playlistActionsMenu = new StudioContextMenu3150();
        private bool playlistControlsReady, playlistRefreshing, playlistSingleRequested;
        private string playlistPlayingId, playlistPendingStartId, currentPlaylistSource, currentPlaylistKind;
        private CancellationTokenSource playlistTrackCancellation;
        private int playlistNavigationRequest;
        private Point playlistDragPoint;
        private string playlistDragId;
        private int playlistHoverIndex = -1;
        private Font playlistTitleFont;
        private PlaylistPlaybackOrder activePlaylistOrder;
        private PlaylistEntry[] capturedPlaylistEntries;
        private bool capturedPlaylistSingle, capturedPlaylistShuffle;
        private PlaylistRepeatMode capturedPlaylistRepeat;
        private ComboBox unifiedRepeatControl;
        private int unifiedRepeatScope = -1;
        private bool unifiedRepeatUpdating;

        private Control BuildUnifiedRepeatControl()
        {
            if (unifiedRepeatControl != null) return unifiedRepeatControl;
            unifiedRepeatControl = new StudioComboBox { Name = "StudioRepeatMode", DropDownStyle = ComboBoxStyle.DropDownList,
                Dock = DockStyle.Fill, AccessibleName = "Повтор для выбранной области исполнения" };
            unifiedRepeatControl.SelectionChangeCommitted += (s, e) =>
            {
                if (unifiedRepeatUpdating || IsDocumentBusy()) return;
                if (studioExecutionScope != null && studioExecutionScope.SelectedIndex == 2)
                    playlistRepeat.SelectedIndex = Math.Max(0, unifiedRepeatControl.SelectedIndex);
                else LoopCheckBox.Checked = unifiedRepeatControl.SelectedIndex == 1;
            };
            LoopCheckBox.CheckedChanged += (s, e) => RefreshUnifiedRepeatControl();
            playlistRepeat.SelectedIndexChanged += (s, e) => RefreshUnifiedRepeatControl();
            RefreshUnifiedRepeatControl();
            return unifiedRepeatControl;
        }
        private void RefreshUnifiedRepeatControl()
        {
            if (unifiedRepeatControl == null || unifiedRepeatControl.IsDisposed || unifiedRepeatUpdating) return;
            int scope = Math.Max(0, studioExecutionScope?.SelectedIndex ?? 0);
            unifiedRepeatControl.Enabled = !IsDocumentBusy() && (scope != 2 || !playlistQueryPending311);
            if (unifiedRepeatControl.DroppedDown) return;
            unifiedRepeatUpdating = true;
            try
            {
                if (unifiedRepeatScope != scope)
                {
                    unifiedRepeatControl.Items.Clear();
                    unifiedRepeatControl.Items.Add("Без повтора");
                    unifiedRepeatControl.Items.Add(scope == 1 ? "Повтор фрагмента" : "Повтор композиции");
                    if (scope == 2) unifiedRepeatControl.Items.Add("Повтор списка");
                    unifiedRepeatScope = scope;
                }
                int value = scope == 2 ? Math.Max(0, playlistRepeat.SelectedIndex) : LoopCheckBox.Checked ? 1 : 0;
                if (unifiedRepeatControl.SelectedIndex != value) unifiedRepeatControl.SelectedIndex = value;
            }
            finally { unifiedRepeatUpdating = false; }
        }

        private void CapturePlaylistPlaybackSnapshot()
        {
            if (playlistQueryPending311) throw new InvalidOperationException("Дождитесь завершения поиска в библиотеке.");
            capturedPlaylistEntries = VisiblePlaylistEntries();
            capturedPlaylistSingle = playlistSingleRequested;
            capturedPlaylistShuffle = !capturedPlaylistSingle && playlistLibrary.Shuffle;
            if (!Enum.TryParse(playlistLibrary.Repeat, out capturedPlaylistRepeat)) capturedPlaylistRepeat = PlaylistRepeatMode.None;
            if (capturedPlaylistSingle && capturedPlaylistRepeat == PlaylistRepeatMode.All) capturedPlaylistRepeat = PlaylistRepeatMode.None;
            activePlaylistOrder = new PlaylistPlaybackOrder(capturedPlaylistEntries.Select(e => e.Id),
                playlistPendingStartId ?? SelectedPlaylistEntry?.Id, capturedPlaylistRepeat, capturedPlaylistShuffle);
            if (!capturedPlaylistSingle && playlistWorkspace != null)
            {
                var queue = playlistWorkspace.Snapshot;
                ApplyExistingQueueEntries3181(activePlaylistOrder, queue);
            }
            InvalidatePlaylistNavigation3130();
        }
        private void ApplyExistingQueueEntries3181(PlaylistPlaybackOrder order, PlaylistWorkspaceState pending)
        {
            var ids = new HashSet<string>(playlistLibrary.Entries.Select(e => e.Id), StringComparer.Ordinal);
            foreach (string id in pending.Queue.AsEnumerable().Reverse().Where(ids.Contains)) order.QueueNext(id);
            foreach (string id in pending.QueueAtEnd.Where(ids.Contains)) order.QueueLast(id);
        }
        private void ClearPlaylistPlaybackSnapshot()
        {
            capturedPlaylistEntries = null; activePlaylistOrder = null;
            playlistPendingStartId = null; playlistSingleRequested = false;
            InvalidatePlaylistNavigation3130();
        }
        private Task playlistMetadataTask = Task.FromResult(0);
        private CancellationTokenSource playlistMetadataCancellation;
        internal Func<string, CancellationToken, Task<SongDocument>> PlaylistFileImporter = (path, token) =>
            Task.Run(() => PlaylistDocumentImporter.Load(path, token), token);
        internal Func<string, CancellationToken, Task> PlaylistPlaybackLoader;
        internal Func<CancellationToken, Task> PlaylistTrackPlayer;

        private sealed class PlaylistRow
        {
            internal PlaylistEntry Entry;
            internal GraphicalUserInterface Owner;
            public override string ToString()
            {
                bool playing = Entry.Id == Owner.playlistPlayingId;
                bool opened = !string.IsNullOrEmpty(Owner.currentPlaylistEntryPath)
                    && (string.Equals(Owner.currentPlaylistEntryPath, Owner.playlistLibrary.ResolvePath(Entry), StringComparison.OrdinalIgnoreCase)
                    || string.Equals(Owner.currentPlaylistEntryPath, Entry.Source, StringComparison.OrdinalIgnoreCase));
                string prefix = playing ? "▶ " : opened ? "● " : Entry.IsFavourite ? "★ " : "";
                return prefix + Entry.Title + "  ·  " + PlaylistRowMetadata(Entry) + "  ·  " + Owner.PlaylistRowState(Entry);
            }
        }

        private bool EnsurePlaylistLibrary()
        {
            if (playlistLibrary != null) return true;
            if (playlistLibraryFailure != null) return false;
            try
            {
                string profile = WorkspaceStorage.Current.Playlist;
                playlistLibrary = new PlaylistLibrary(profile, PlaylistFolder);
                if (!string.IsNullOrEmpty(playlistLibrary.Warning)) SetPlaylistStatus(playlistLibrary.Warning, true);
                return true;
            }
            catch (Exception error)
            {
                playlistLibraryFailure = error.Message;
                SetPlaylistStatus("Не удалось открыть плейлист: " + error.Message, true);
                return false;
            }
        }

        private Control BuildPlaylistPanel()
        {
            if (playlistPanel != null) return playlistPanel;
            EnsurePlaylistLibrary();
            var panel = new PlaylistTableLayout3170();
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 46));
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 52));
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 46));
            panel.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 24));
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 0));
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 0));
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 40));
            playlistSearch.AccessibleName = "Поиск в плейлисте";
            playlistSort.AccessibleName = "Порядок композиций в плейлисте";
            playlistSort.Items.AddRange(new object[] { "Мой порядок", "Название", "Длительность", "Источник" });
            playlistSort.SelectedIndex = 0;
            toolTip1.SetToolTip(playlistSearch, "Поиск по библиотеке. Очередь фиксируется при нажатии «Играть список»; поиск во время исполнения её не меняет.");
            toolTip1.SetToolTip(playlistSort, "Перестановка доступна при пустом поиске и сортировке «Мой порядок».");
            CreatePlaylistSearchHost3140();
            var searchRow = playlistSearchLayout = new PlaylistSearchLayout3170(playlistSearchCaption,
                playlistSearchHost3140, playlistSearch, playlistSearchReset3140, playlistSortCaption, playlistSort);
            panel.Controls.Add(BuildCollectionSelector(), 0, 0);
            panel.Controls.Add(searchRow, 0, 1);
            SaveToPlaylistButton.Text = "Сохранить в плейлист";
            SaveToPlaylistButton.AccessibleName = "Сохранить текущую композицию в плейлист";
            SaveToPlaylistButton.AccessibleDescription = "Добавляет текущую композицию в плейлист. Если она уже сохранена, обновляет её запись. Исходный файл не изменяется.";
            toolTip1.SetToolTip(SaveToPlaylistButton, SaveToPlaylistButton.AccessibleDescription);
            toolTip1.SetToolTip(playlistAddButton, "Добавить файлы или папку в плейлист");
            playlistManageLayout3151 = new PlaylistManageActions3151(SaveToPlaylistButton, playlistAddButton, playlistMoreButton);
            panel.Controls.Add(playlistManageLayout3151, 0, 2);
            var listFrame = new Panel { Dock = DockStyle.Fill };
            PlaylistSongsListBox.Dock = DockStyle.Fill; PlaylistSongsListBox.Margin = Padding.Empty;
            listFrame.Controls.Add(PlaylistSongsListBox);
            listFrame.Controls.Add(CreatePlaylistEmptyHost3140()); playlistEmptyHost3140.BringToFront();
            AddFill(panel, listFrame, 0, 3);
            PlaylistSongsListBox.IntegralHeight = false;
            PlaylistSongsListBox.HorizontalScrollbar = false;
            PlaylistSongsListBox.DrawMode = DrawMode.OwnerDrawFixed;
            PlaylistSongsListBox.SelectionMode = SelectionMode.MultiExtended;
            PlaylistSongsListBox.DrawItem += DrawPlaylistItem;
            PlaylistSongsListBox.FontChanged += (s, e) => { UpdatePlaylistRowMetrics(); UpdateCompactPlaylistLayout(); };
            UpdatePlaylistRowMetrics();
            PlaylistSongsListBox.AllowDrop = true;
            PlaylistSongsListBox.AccessibleName = "Плейлист: двойной щелчок открывает; Ctrl или Shift выбирает несколько композиций";
            var summary = playlistSummaryLayout = Grid(2, 1); PercentColumns(summary, 33, 67);
            PlaylistSongsLabel.AutoEllipsis = true;
            AddFill(summary, PlaylistSongsLabel, 0, 0); AddFill(summary, playlistDetails, 1, 0);
            panel.Controls.Add(summary, 0, 4);
            // Studio owns the visible transport. Keep legacy command controls as
            // owned, hidden controls so existing handlers and disposal remain valid.
            var legacyCommands = new Panel { Name = "PlaylistLegacyCommands", Visible = false, Dock = DockStyle.Fill };
            legacyCommands.Controls.AddRange(new Control[] { playlistSelectedButton, PlayPlaylistButton, playlistPreviousButton,
                playlistNextButton, playlistStopButton, playlistUpButton, playlistDownButton });
            panel.Controls.Add(legacyCommands, 0, 5);
            PlayPlaylistButton.Text = "Играть список";
            var modes = Grid(2, 1); PercentColumns(modes, 62, 38);
            playlistRepeat.Items.AddRange(new object[] { "Без повтора", "Повтор песни", "Повтор списка" });
            PlaylistRepeatMode repeat;
            playlistRepeat.SelectedIndex = playlistLibrary != null && Enum.TryParse(playlistLibrary.Repeat, out repeat) ? (int)repeat : 0;
            playlistShuffle.Checked = playlistLibrary != null && playlistLibrary.Shuffle;
            playlistRepeat.Visible = false; legacyCommands.Controls.Add(playlistRepeat);
            AddFill(modes, CreatePlaylistQueueButton3140(), 0, 0); AddFill(modes, playlistShuffle, 1, 0); panel.Controls.Add(modes, 0, 7);
            playlistAddMenu.Items.Add("Файлы…", null, async (s, e) => await ChoosePlaylistFilesAsync());
            playlistAddMenu.Items.Add("Папка…", null, async (s, e) => await ChoosePlaylistFolderAsync());
            playlistActionsMenu.Items.Add("Открыть в студии", null, async (s, e) => await OpenSelectedPlaylistEntryAsync());
            playlistActionsMenu.Items.Add("Переименовать…", null, (s, e) => RenamePlaylistEntry());
            playlistActionsMenu.Items.Add("Найти файл заново…", null, async (s, e) => await RelocatePlaylistEntryAsync());
            playlistActionsMenu.Items.Add(new ToolStripSeparator());
            playlistActionsMenu.Items.Add("Удалить из списка", null, (s, e) => RemoveSelectedPlaylistEntry());
            playlistActionsMenu.Items.Add("Отменить удаление", null, async (s, e) => await UndoPlaylistRemovalAsync());
            playlistActionsMenu.Items.Add("Очистить список…", null, (s, e) => ClearPlaylistEntries());
            playlistActionsMenu.Items.Add(new ToolStripSeparator());
            restoreStudioDraftItem = new ToolStripMenuItem("Вернуть черновик");
            restoreStudioDraftItem.Click += async (s, e) => await RestoreStudioDraftAsync();
            playlistActionsMenu.Items.Add(restoreStudioDraftItem);
            InitializeCollectionActions();
            InitializeCollectionTools39();
            playlistActionsMenu.Items.Add(new ToolStripSeparator());
            playlistPlayMenuItem = new ToolStripMenuItem("Играть выбранную композицию");
            playlistPlayMenuItem.Click += async (s, e) => await PlaySelectedPlaylistEntryAsync();
            playlistPreviousMenuItem = new ToolStripMenuItem("Предыдущая композиция");
            playlistPreviousMenuItem.Click += async (s, e) => await NavigatePlaylistAsync(-1);
            playlistNextMenuItem = new ToolStripMenuItem("Следующая композиция");
            playlistNextMenuItem.Click += async (s, e) => await NavigatePlaylistAsync(1);
            playlistStopMenuItem = new ToolStripMenuItem("Остановить исполнение");
            playlistStopMenuItem.Click += async (s, e) => { try { await StopManagedPlaybackAsync(); } catch (Exception error) { SetPlaylistStatus(error.Message, true); } };
            playlistActionsMenu.Items.AddRange(new ToolStripItem[] { playlistPlayMenuItem, playlistPreviousMenuItem, playlistNextMenuItem, playlistStopMenuItem });
            playlistActionsMenu.Items.Add("Переместить выше", null, (s, e) => MoveSelectedPlaylistEntry(-1));
            playlistActionsMenu.Items.Add("Переместить ниже", null, (s, e) => MoveSelectedPlaylistEntry(1));
            playlistAddButton.Click += (s, e) => playlistAddMenu.Show(playlistAddButton, new Point(0, playlistAddButton.Height));
            playlistMoreButton.Click += (s, e) => playlistActionsMenu.Show(playlistMoreButton, new Point(0, playlistMoreButton.Height));
            playlistActionsMenu.Opening += (s, e) => RefreshPlaylistActionMenu();
            PlaylistSongsListBox.ContextMenuStrip = playlistActionsMenu;
            playlistSearch.TextChanged += (s, e) => SchedulePlaylistView311(true);
            playlistSearch.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Escape && !e.Control && !e.Alt)
                { e.SuppressKeyPress = true; ResetPlaylistSearch3140(); return; }
                if (e.KeyCode != Keys.Enter || e.Control || e.Alt) return;
                e.SuppressKeyPress = true; SchedulePlaylistView311(false);
            };
            playlistSort.SelectedIndexChanged += (s, e) => SchedulePlaylistView311(false);
            playlistRepeat.SelectedIndexChanged += (s, e) => SavePlaylistOptions();
            playlistShuffle.CheckedChanged += (s, e) => SavePlaylistOptions();
            PlaylistSongsListBox.SelectedIndexChanged += (s, e) =>
            {
                // The screen still contains the committed view while rows are
                // staged. A native click must not bind that old visual position
                // to a different, unpublished row or replace its saved IDs.
                if (playlistRefreshing || playlistRenderActive3163) return;
                UpdatePlaylistDetails(); SetPlaylistControlAvailability();
            };
            PlaylistSongsListBox.MouseDown += (s, e) =>
            {
                if (playlistRenderActive3163) { playlistDragId = null; return; }
                playlistDragPoint = e.Location;
                int index = PlaylistSongsListBox.IndexFromPoint(e.Location);
                playlistDragId = index >= 0 ? ((PlaylistRow)PlaylistSongsListBox.Items[index]).Entry.Id : null;
            };
            PlaylistSongsListBox.MouseMove += PlaylistListMouseMove;
            PlaylistSongsListBox.MouseMove += ShowPlaylistRowTooltip;
            PlaylistSongsListBox.MouseLeave += (s, e) => { playlistHoverIndex = -1; toolTip1.Hide(PlaylistSongsListBox); };
            PlaylistSongsListBox.DragEnter += PlaylistDragEnter;
            PlaylistSongsListBox.DragOver += PlaylistDragEnter;
            PlaylistSongsListBox.DragDrop += PlaylistDragDrop;
            playlistEmptyState.AllowDrop = true;
            playlistEmptyState.DragEnter += PlaylistDragEnter;
            playlistEmptyState.DragDrop += PlaylistDragDrop;
            playlistEmptyHost3140.AllowDrop = true;
            playlistEmptyHost3140.DragEnter += PlaylistDragEnter;
            playlistEmptyHost3140.DragDrop += PlaylistDragDrop;
            playlistUpButton.Click += (s, e) => MoveSelectedPlaylistEntry(-1);
            playlistDownButton.Click += (s, e) => MoveSelectedPlaylistEntry(1);
            playlistSelectedButton.Click += async (s, e) => await PlaySelectedPlaylistEntryAsync();
            playlistPreviousButton.Click += async (s, e) => await NavigatePlaylistAsync(-1);
            playlistNextButton.Click += async (s, e) => await NavigatePlaylistAsync(1);
            playlistStopButton.Click += async (s, e) => { try { await StopManagedPlaybackAsync(); } catch (Exception error) { SetPlaylistStatus(error.Message, true); } };
            toolTip1.SetToolTip(playlistUpButton, "Переместить выше"); toolTip1.SetToolTip(playlistDownButton, "Переместить ниже");
            toolTip1.SetToolTip(playlistPreviousButton, "Предыдущая композиция"); toolTip1.SetToolTip(playlistNextButton, "Следующая композиция");
            playlistPanel = panel; playlistControlsReady = true;
            panel.SizeChanged += (s, e) => UpdateCompactPlaylistLayout();
            panel.ParentChanged += (s, e) => { UpdateCompactPlaylistLayout(); UpdatePlaylistHeader(); };
            ApplyModernTheme(panel); StudioTheme.Stop(playlistStopButton);
            foreach (Control input in new Control[] { playlistCollectionChoice, playlistSearch, playlistSort, playlistRepeat })
            { input.Dock = DockStyle.None; input.Anchor = AnchorStyles.Left | AnchorStyles.Right; }
            toolTip1.SetToolTip(playlistMoreButton, "Действия: название, теги, избранное, сведения и исполнение");
            playlistSearchCaption.ForeColor = playlistSortCaption.ForeColor = PlaylistSongsLabel.ForeColor = StudioTheme.Muted;
            playlistEmptyState.BackColor = StudioTheme.Input; playlistEmptyState.ForeColor = StudioTheme.Muted;
            playlistEmptyHost3140.BackColor = StudioTheme.Input; SizePlaylistSearchReset3140();
            UpdatePlaylistRowMetrics(); UpdateCompactPlaylistLayout();
            playlistAvailability.Changed += PlaylistAvailabilityChanged;
            playlistAvailabilityTimer.Tick += (s, e) =>
            {
                if (!isClosing && WindowState != FormWindowState.Minimized && tabControl1.SelectedTab == MainTabPage)
                    playlistAvailability.Refresh();
            };
            playlistAvailabilityTimer.Start();
            RefreshPlaylistSongsList();
            RestoreCollectionSelection();
            playlistMetadataTask = EnrichPlaylistMetadataAsync();
            return panel;
        }

        private static string DurationText(PlaylistEntry entry)
        {
            if (!entry.HasMetadata) return "—";
            var value = TimeSpan.FromMilliseconds(entry.DurationMs);
            return value.TotalHours >= 1 ? ((int)value.TotalHours) + ":" + value.Minutes.ToString("00") + ":" + value.Seconds.ToString("00")
                : ((int)value.TotalMinutes) + ":" + value.Seconds.ToString("00");
        }
        private void UpdatePlaylistRowMetrics()
        {
            if (IsDisposed || Disposing || PlaylistSongsListBox.IsDisposed) return;
            Font previous = playlistTitleFont;
            playlistTitleFont = StudioFonts3180.Bold(14 * StudioDpiScale39);
            previous?.Dispose();
            int line = PlaylistSongsListBox.Font.Height;
            PlaylistSongsListBox.ItemHeight = Math.Max(36, line * (playlistCompactLayout ? 2 : 3) + Math.Max(8, line / 2));
            if (neonShell3180 != null) UpdateNeonPlaylistMetrics3180();
            PlaylistSongsListBox.Invalidate();
        }
        private void UpdateCompactPlaylistLayout()
        {
            var panel = playlistPanel as TableLayoutPanel;
            if (!playlistControlsReady || panel == null || playlistLayoutUpdating || IsDisposed || Disposing) return;
            // Compare available height in font-scaled units. A short window gets
            // title + metadata rows, without making either font smaller.
            float scale = StudioDpiScale39;
            bool compact = playlistDensityChoice || panel.ClientSize.Height < 360 * scale;
            bool metricsChanged = compact != playlistCompactLayout || Math.Abs(scale - playlistLayoutScale) >= 0.001f;
            if (!metricsChanged && playlistLayoutWidth == panel.ClientSize.Width) return;
            playlistLayoutUpdating = true;
            panel.SuspendLayout(); playlistSearchLayout.SuspendLayout();
            try
            {
                playlistCompactLayout = compact; playlistLayoutScale = scale; playlistLayoutWidth = panel.ClientSize.Width;
                panel.RowStyles[0].Height = (StudioTheme.ButtonHeight + 6) * scale;
                panel.RowStyles[2].Height = playlistManageLayout3151.GetPreferredSize(new Size(panel.ClientSize.Width, 0)).Height;
                panel.RowStyles[7].Height = (StudioTheme.ButtonHeight + 8) * scale;
                playlistSearchLayout.Compact = compact;
                panel.RowStyles[1].Height = playlistSearchLayout.GetPreferredSize(new Size(panel.ClientSize.Width, 0)).Height;
                panel.RowStyles[4].Height = compact ? 0 : 24 * scale;
                playlistSummaryLayout.Visible = !compact;
                if (metricsChanged) { UpdatePlaylistRowMetrics(); UpdatePlaylistHeader(); }
            }
            finally
            {
                playlistSearchLayout.ResumeLayout(true); panel.ResumeLayout(true);
                playlistLayoutUpdating = false;
            }
        }
        private void ApplyPlaylistDensity(bool compact)
        {
            playlistDensityChoice = compact; playlistLayoutScale = -1;
            UpdateCompactPlaylistLayout(); UpdatePlaylistRowMetrics();
        }
        private void UpdatePlaylistHeader()
        {
            var section = playlistPanel?.Parent as StudioSectionPanel;
            if (section == null) return;
            section.SectionHeader = !playlistCompactLayout ? "ПЛЕЙЛИСТ" : "ПЛЕЙЛИСТ · " + playlistVisibleCount
                + (playlistSearch.Text.Trim().Length == 0 ? "" : " / " + playlistTotalCount);
            section.Invalidate();
        }
        private bool IsPlaylistRowOpened(PlaylistEntry entry)
        {
            return !string.IsNullOrEmpty(currentPlaylistEntryPath)
                && (string.Equals(currentPlaylistEntryPath, playlistLibrary.ResolvePath(entry), StringComparison.OrdinalIgnoreCase)
                || string.Equals(currentPlaylistEntryPath, entry.Source, StringComparison.OrdinalIgnoreCase));
        }
        private string PlaylistRowState(PlaylistEntry entry)
        {
            if (entry.Id == playlistPlayingId) return "Играет";
            string next = isPlaylistPlaying && !playlistSingleRequested ? activePlaylistOrder?.Next : playlistWorkspace?.NextQueuedId;
            if (entry.Id == next) return "Следующая";
            if (playlistWorkspace != null && playlistWorkspace.IsQueued(entry.Id)) return "В очереди";
            bool? available = playlistAvailability.Get(playlistLibrary.ResolvePath(entry));
            if (available == false) return "Нет файла";
            if (!string.IsNullOrEmpty(entry.LastError)) return "Ошибка";
            return IsPlaylistRowOpened(entry) ? "В Студии" : available != true ? "Проверка…"
                : entry.VerifiedInGame ? "Проверена в игре" : entry.HasMetadata ? "Подготовлена" : "Загружена";
        }
        private void PlaylistAvailabilityChanged()
        {
            PostToUi(() =>
            {
                if (isClosing || IsDisposed) return;
                PlaylistSongsListBox.Invalidate();
                // Selection is temporarily incomplete inside a render transaction.
                // Its commit/rollback continuation refreshes details coherently.
                if (!playlistRenderActive3163) UpdatePlaylistDetails();
            });
        }
        private static string PlaylistRowMetadata(PlaylistEntry entry)
        {
            string count = entry.HasMetadata ? entry.Notes.ToString("N0", System.Globalization.CultureInfo.GetCultureInfo("ru-RU")) + " нот" : "Чтение данных…";
            return DurationText(entry) + "  ·  " + count + (string.IsNullOrEmpty(entry.Kind) ? "" : "  ·  " + entry.Kind);
        }
        private void DrawPlaylistItem(object sender, DrawItemEventArgs e)
        {
            if (e.Index < 0 || e.Index >= PlaylistSongsListBox.Items.Count) return;
            var row = PlaylistSongsListBox.Items[e.Index] as PlaylistRow;
            if (row == null) return;
            if (neonShell3180 != null) { DrawNeonPlaylistRow3180(e, row.Entry, PlaylistSongsListBox.Font); return; }
            bool selected = (e.State & DrawItemState.Selected) != 0;
            bool playing = row.Entry.Id == playlistPlayingId;
            bool opened = IsPlaylistRowOpened(row.Entry);
            string state = PlaylistRowState(row.Entry);
            bool invalid = state == "Нет файла" || state == "Ошибка";
            Color background = selected ? DarkUI.Config.Colors.BlueSelection
                : playing ? DarkUI.Config.Colors.DarkBlueBackground : StudioTheme.Input;
            using (var fill = new SolidBrush(background)) e.Graphics.FillRectangle(fill, e.Bounds);
            using (var line = new Pen(StudioTheme.Border)) e.Graphics.DrawLine(line, e.Bounds.Left, e.Bounds.Bottom - 1, e.Bounds.Right, e.Bounds.Bottom - 1);
            int textHeight = PlaylistSongsListBox.Font.Height;
            int titleLines = playlistCompactLayout ? 1 : 2;
            int padding = Math.Max(6, textHeight / 2);
            int rankWidth = textHeight + padding;
            int titleLeft = e.Bounds.Left + padding + rankWidth + padding;
            int availableWidth = Math.Max(1, e.Bounds.Right - padding - titleLeft);
            string duration = DurationText(row.Entry);
            int durationWidth = TextRenderer.MeasureText(e.Graphics, duration, PlaylistSongsListBox.Font, Size.Empty, TextFormatFlags.NoPadding).Width + padding;
            if (playing || opened)
                using (var accent = new SolidBrush(playing ? StudioTheme.Accent : DarkUI.Config.Colors.GreyHighlight))
                    e.Graphics.FillRectangle(accent, e.Bounds.Left, e.Bounds.Top + 2, Math.Max(3, padding / 2), e.Bounds.Height - 4);
            Color title = selected ? Color.White : StudioTheme.Text;
            Color detail = selected ? StudioTheme.Text : StudioTheme.Muted;
            TextRenderer.DrawText(e.Graphics, (e.Index + 1).ToString("00"), PlaylistSongsListBox.Font,
                new Rectangle(e.Bounds.Left + padding, e.Bounds.Top + padding / 2, rankWidth, textHeight * titleLines), detail,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
            TextRenderer.DrawText(e.Graphics, (row.Entry.IsFavourite ? "★ " : "") + row.Entry.Title, playlistTitleFont ?? PlaylistSongsListBox.Font,
                new Rectangle(titleLeft, e.Bounds.Top + padding / 2, Math.Max(1, availableWidth - durationWidth - padding), textHeight * titleLines), title,
                (playlistCompactLayout ? TextFormatFlags.SingleLine : TextFormatFlags.WordBreak)
                    | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
            TextRenderer.DrawText(e.Graphics, duration, PlaylistSongsListBox.Font,
                new Rectangle(e.Bounds.Right - padding - durationWidth, e.Bounds.Top + padding / 2, durationWidth, textHeight), detail,
                TextFormatFlags.Right | TextFormatFlags.SingleLine | TextFormatFlags.NoPadding);
            int detailTop = e.Bounds.Bottom - textHeight - padding / 2 - 1;
            int stateWidth = TextRenderer.MeasureText(e.Graphics, state, PlaylistSongsListBox.Font, Size.Empty,
                TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Width + padding;
            var stateBounds = new Rectangle(e.Bounds.Right - padding - stateWidth, detailTop, stateWidth, textHeight + 1);
            if (playing || opened)
                using (var fill = new SolidBrush(DarkUI.Config.Colors.DarkBackground)) e.Graphics.FillRectangle(fill, stateBounds);
            TextRenderer.DrawText(e.Graphics, state, PlaylistSongsListBox.Font, stateBounds,
                invalid ? StudioTheme.Error : playing ? StudioTheme.Accent : detail,
                TextFormatFlags.Right | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
            string rowDetails = row.Entry.HasMetadata ? row.Entry.Notes.ToString("N0") + " нот" : "Чтение данных…";
            if (!string.IsNullOrEmpty(row.Entry.Kind)) rowDetails += " · " + row.Entry.Kind;
            TextRenderer.DrawText(e.Graphics, rowDetails, PlaylistSongsListBox.Font,
                new Rectangle(titleLeft, detailTop, Math.Max(1, availableWidth - stateWidth - padding), textHeight + 1), detail,
                TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
            StudioFocus3181.DrawItem(e);
        }
        private void ShowPlaylistRowTooltip(object sender, MouseEventArgs e)
        {
            if (e.Button != MouseButtons.None || playlistRenderActive3163) return;
            int index = PlaylistSongsListBox.IndexFromPoint(e.Location);
            if (index == playlistHoverIndex) return;
            playlistHoverIndex = index;
            var row = index >= 0 && index < PlaylistSongsListBox.Items.Count ? PlaylistSongsListBox.Items[index] as PlaylistRow : null;
            string message = row == null ? "" : row.Entry.Title + "\n" + PlaylistRowMetadata(row.Entry) + " · " + PlaylistRowState(row.Entry)
                + (string.IsNullOrWhiteSpace(row.Entry.Source) ? "" : "\nИсточник: " + row.Entry.Source)
                + (string.IsNullOrWhiteSpace(row.Entry.LastError) ? "" : "\n" + row.Entry.LastError)
                + "\nДвойной щелчок — открыть в студии.";
            toolTip1.SetToolTip(PlaylistSongsListBox, message);
        }
        private PlaylistEntry SelectedPlaylistEntry { get { return (PlaylistSongsListBox.SelectedItem as PlaylistRow)?.Entry; } }
        private CancellationTokenSource playlistQueryCancellation311;
        private Task playlistQueryTask311 = Task.CompletedTask;
        private long playlistQueryGeneration311;
        private bool playlistQueryPending311;
        private string playlistRequestedSelection311;
        private PlaylistViewSelection311 playlistViewSelection311;
        private PlaylistViewResult311 playlistCommittedView311 = new PlaylistViewResult311 { Entries = new PlaylistEntry[0] };
        internal Task PendingPlaylistView311 { get { return playlistQueryTask311; } }
        internal Func<PlaylistEntry[], PlaylistWorkspaceState, string, int, CancellationToken, PlaylistViewResult311>
            PlaylistViewQueryRunner311 { get; set; } = PlaylistViewQuery311.Select;
        private sealed class PlaylistViewSelection311
        {
            internal HashSet<string> Ids;
            internal string TopId;
            internal int TopIndex;
        }

        private PlaylistEntry[] VisiblePlaylistEntries()
        {
            if (!EnsurePlaylistLibrary()) return new PlaylistEntry[0];
            return PlaylistViewQuery311.Select(playlistLibrary.Entries, playlistWorkspace?.Snapshot,
                playlistSearch.Text, playlistSort.SelectedIndex, CancellationToken.None).Entries;
        }
        private string[] GetPlaylistFiles() { return VisiblePlaylistEntries().Select(e => playlistLibrary.ResolvePath(e)).ToArray(); }

        private void SchedulePlaylistView311(bool debounce)
        {
            if (isClosing || IsDisposed || Disposing || !playlistControlsReady) return;
            if (!playlistRenderActive3163 && (playlistLibrary == null || playlistLibrary.EntryCount <= 600))
            { RefreshPlaylistSongsList(); return; }
            playlistQueryCancellation311?.Cancel();
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            playlistQueryCancellation311 = cancellation;
            long generation = ++playlistQueryGeneration311;
            playlistQueryPending311 = true;
            PlaylistSongsLabel.Text = "Обновляю список…";
            SetPlaylistControlAvailability(); RefreshStudioReadiness();
            playlistQueryTask311 = QueryPlaylistView311Async(generation, playlistSearch.Text,
                playlistSort.SelectedIndex, debounce, cancellation);
        }

        private async Task QueryPlaylistView311Async(long generation, string search, int sort,
            bool debounce, CancellationTokenSource cancellation)
        {
            bool completed = false;
            try
            {
                var token = cancellation.Token;
                if (debounce) await Task.Delay(180, token);
                token.ThrowIfCancellationRequested();
                var library = playlistLibrary; var workspace = playlistWorkspace;
                var query = PlaylistViewQueryRunner311;
                var result = await Task.Run(() =>
                {
                    var snapshot = library?.Entries;
                    var selected = query(snapshot, workspace?.Snapshot, search, sort, token);
                    selected.AvailabilityPaths = library == null ? new string[0] : snapshot.Select(library.ResolvePath).ToArray();
                    return selected;
                }, token);
                token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed || generation != playlistQueryGeneration311) return;
                await ApplyPlaylistView311Async(result, generation, token);
                completed = generation == playlistQueryGeneration311 && !token.IsCancellationRequested;
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                System.Diagnostics.Trace.TraceWarning("Playlist view: " + error);
                if (!isClosing && !IsDisposed && generation == playlistQueryGeneration311)
                {
                    // Wait for any earlier cancelled render to finish its rollback.
                    // Keep commands disabled until the requested search succeeds.
                    try { await ApplyPlaylistView311Async(playlistCommittedView311, generation, cancellation.Token); }
                    catch (OperationCanceledException) { }
                    catch (Exception recoveryError) { System.Diagnostics.Trace.TraceWarning("Playlist view recovery: " + recoveryError.Message); }
                    if (!isClosing && !IsDisposed && generation == playlistQueryGeneration311)
                    {
                        PlaylistSongsLabel.Text = "Поиск не завершён · повторите запрос";
                        SetPlaylistStatus("Не удалось обновить список: " + error.Message
                            + ". Измените или очистите запрос либо нажмите Enter в поле поиска, чтобы повторить.", true);
                    }
                }
            }
            finally
            {
                if (playlistQueryCancellation311 == cancellation) playlistQueryCancellation311 = null;
                cancellation.Dispose();
                if (!isClosing && !IsDisposed && generation == playlistQueryGeneration311)
                {
                    playlistQueryPending311 = !completed;
                    UpdatePlaylistDetails(); SetPlaylistControlAvailability(); RefreshStudioReadiness(); QueuePlaylistSessionSave();
                }
            }
        }

        private void RefreshPlaylistSongsList()
        {
            if (playlistRefreshing || isClosing || IsDisposed || Disposing) return;
            // Mutations can request an immediate refresh. Large collections still
            // use the asynchronous path, including metadata bursts and view changes.
            if (playlistControlsReady && (playlistRenderActive3163 || playlistLibrary != null && playlistLibrary.EntryCount > 600))
            { SchedulePlaylistView311(false); return; }
            var all = playlistLibrary?.Entries ?? new PlaylistEntry[0];
            playlistQueryCancellation311?.Cancel(); ++playlistQueryGeneration311;
            playlistQueryPending311 = false;
            var selection = CapturePlaylistViewSelection311();
            bool redrawSuspended = false;
            playlistRefreshing = true;
            try
            {
                var result = PlaylistViewQuery311.Select(all, playlistWorkspace?.Snapshot,
                    playlistSearch.Text, playlistSort.SelectedIndex, CancellationToken.None);
                result.AvailabilityPaths = playlistLibrary == null ? new string[0] : all.Select(playlistLibrary.ResolvePath).ToArray();
                PlaylistSongsListBox.BeginUpdate(); redrawSuspended = true;
                if (SamePlaylistIds311(result.Entries))
                    for (int i = 0; i < result.Entries.Length; i++) ((PlaylistRow)PlaylistSongsListBox.Items[i]).Entry = result.Entries[i];
                else
                {
                    PlaylistSongsListBox.Items.Clear();
                    foreach (var entry in result.Entries) PlaylistSongsListBox.Items.Add(new PlaylistRow { Entry = entry, Owner = this });
                }
                RestorePlaylistViewSelection311(selection);
                CompletePlaylistView311(result); playlistViewSelection311 = null;
            }
            catch (Exception error) { SetPlaylistStatus("Не удалось прочитать плейлист: " + error.Message, true); }
            finally
            {
                try { if (redrawSuspended && !PlaylistSongsListBox.IsDisposed && !PlaylistSongsListBox.Disposing) PlaylistSongsListBox.EndUpdate(); }
                finally { playlistRefreshing = false; }
            }
            UpdatePlaylistDetails(); SetPlaylistControlAvailability(); RefreshStudioReadiness();
        }

        private PlaylistViewSelection311 CapturePlaylistViewSelection311()
        {
            if (playlistViewSelection311 != null) return playlistViewSelection311;
            int top = Math.Max(0, PlaylistSongsListBox.TopIndex);
            return new PlaylistViewSelection311 {
                Ids = new HashSet<string>(SelectedPlaylistEntries39().Select(e => e.Id), StringComparer.Ordinal),
                TopIndex = top,
                TopId = top < PlaylistSongsListBox.Items.Count ? ((PlaylistRow)PlaylistSongsListBox.Items[top]).Entry.Id : null
            };
        }
        private bool SamePlaylistIds311(PlaylistEntry[] entries)
        {
            if (entries.Length != PlaylistSongsListBox.Items.Count) return false;
            for (int i = 0; i < entries.Length; i++)
                if (((PlaylistRow)PlaylistSongsListBox.Items[i]).Entry.Id != entries[i].Id) return false;
            return true;
        }
        private async Task ApplyPlaylistView311Async(PlaylistViewResult311 result, long generation, CancellationToken token)
        {
            await RenderPlaylistView3163Async(result, generation, token);
        }
        private void RestorePlaylistViewSelection311(PlaylistViewSelection311 selection)
        {
            RestorePlaylistSelection3163(selection, true);
        }
        private void RestorePlaylistSelection3163(PlaylistViewSelection311 selection, bool applyRequestedSelection)
        {
            var selected = applyRequestedSelection && !string.IsNullOrEmpty(playlistRequestedSelection311)
                ? new HashSet<string>(new[] { playlistRequestedSelection311 }, StringComparer.Ordinal) : selection.Ids;
            PlaylistSongsListBox.ClearSelected(); int top = -1;
            for (int i = 0; i < PlaylistSongsListBox.Items.Count; i++)
            {
                string id = ((PlaylistRow)PlaylistSongsListBox.Items[i]).Entry.Id;
                if (selected.Contains(id)) PlaylistSongsListBox.SetSelected(i, true);
                if (id == selection.TopId) top = i;
            }
            if (PlaylistSongsListBox.Items.Count > 0)
                PlaylistSongsListBox.TopIndex = top >= 0 ? top : Math.Min(selection.TopIndex, PlaylistSongsListBox.Items.Count - 1);
            if (applyRequestedSelection) playlistRequestedSelection311 = null;
        }
        private void CompletePlaylistView311(PlaylistViewResult311 result)
        {
            var entries = result.Entries;
            playlistCommittedView311 = result;
            playlistAvailability.SetPaths(result.AvailabilityPaths);
            playlistAvailability.Refresh();
            playlistVisibleCount = entries.Length; playlistTotalCount = result.CollectionCount;
            PlaylistSongsLabel.Text = playlistSearch.Text.Trim().Length == 0 ? "В списке: " + entries.Length
                : "Найдено: " + entries.Length + " / " + result.CollectionCount;
            UpdatePlaylistHeader(); toolTip1.SetToolTip(PlaylistSongsLabel, QueueDurationText(entries));
            UpdatePlaylistEmptyState3140(result); playlistHoverIndex = -1;
            PlaylistSongsListBox.Invalidate(); QueuePlaylistSessionSave();
            InvalidatePlaylistNavigation3130();
        }
        private void SelectPlaylistId(string id)
        {
            if (playlistQueryPending311 && !string.IsNullOrEmpty(id)) playlistRequestedSelection311 = id;
            if (playlistRenderActive3163) return;
            int index = -1;
            for (int i = 0; i < PlaylistSongsListBox.Items.Count; i++)
                if (((PlaylistRow)PlaylistSongsListBox.Items[i]).Entry.Id == id) { index = i; break; }
            PlaylistSongsListBox.ClearSelected();
            if (index >= 0) PlaylistSongsListBox.SetSelected(index, true);
        }
        private void UpdatePlaylistDetails()
        {
            if (!playlistControlsReady) return;
            var entry = SelectedPlaylistEntry;
            if (entry == null) playlistDetails.Text = playlistLibraryFailure ?? "Двойной щелчок — открыть";
            else if (SelectedPlaylistEntries39().Length > 1)
                playlistDetails.Text = "Выбрано композиций: " + SelectedPlaylistEntries39().Length + " · Действия ⋯";
            else
            {
                bool? present = playlistAvailability.Get(playlistLibrary.ResolvePath(entry));
                string availability = present == false ? "Файл отсутствует — Действия → Найти файл заново"
                    : !string.IsNullOrEmpty(entry.LastError) ? entry.LastError : present == true ? "Готово" : "Проверка файла…";
                playlistDetails.Text = "Выбрано: " + entry.Title;
                toolTip1.SetToolTip(playlistDetails, entry.Title + "\n" + DurationText(entry) + " · "
                    + (entry.HasMetadata ? entry.Notes + " нот · темп " + entry.TempoPercent.ToString("0.#") + "%" : "Данные после открытия") + " · " + availability
                    + (string.IsNullOrEmpty(entry.ExecutionProfileName) ? "" : "\nПрофиль исполнения: " + entry.ExecutionProfileName)
                    + (string.IsNullOrWhiteSpace(entry.Source) ? "" : "\nИсточник: " + entry.Source));
            }
        }
        private void SetPlaylistControlAvailability()
        {
            if (!playlistControlsReady) return;
            bool ready = playlistLibrary != null && !isClosing;
            bool idle = ready && !IsDocumentBusy() && !playlistQueryPending311;
            bool selected = SelectedPlaylistEntry != null;
            playlistAddButton.Enabled = idle;
            playlistMoreButton.Enabled = !isClosing && !playlistQueryPending311 && (!IsDocumentBusy() || isPlaylistPlaying);
            playlistCollectionChoice.Enabled = ready && !importBusy && playlistWorkspace != null;
            playlistCollectionsButton.Enabled = idle && playlistWorkspace != null;
            playlistSearch.Enabled = playlistSort.Enabled = ready && !importBusy;
            RefreshPlaylistLibraryActions3140();
            RefreshUnifiedRepeatControl();
            playlistRepeat.Enabled = playlistShuffle.Enabled = idle;
            playlistSelectedButton.Enabled = idle && selected;
            RefreshPlaylistNavigation3130(); RefreshPlaylistUndoNotice3130();
            playlistStopButton.Enabled = ready && (IsAnythingPlaying() || importBusy);
            playlistStopButton.Text = importBusy ? "Отмена" : "Стоп";
            playlistUpButton.Enabled = playlistDownButton.Enabled = idle && selected && CanReorderPlaylist();
            // Keep the focused list alive while rows update. Commands are gated
            // by the pending query, so a transient row cannot start execution.
            PlaylistSongsListBox.Enabled = ready && !importBusy;
            PlaylistSongsListBox.Invalidate();
        }
        private bool CanReorderPlaylist() { return !playlistQueryPending311 && playlistSort.SelectedIndex <= 0 && string.IsNullOrWhiteSpace(playlistSearch.Text) && (playlistWorkspace?.Snapshot.SmartFilter ?? "all") == "all"; }
        private void RefreshPlaylistActionMenu()
        {
            bool available = playlistLibrary != null && !IsDocumentBusy() && !playlistQueryPending311; bool selected = SelectedPlaylistEntry != null;
            var commands = OriginalPlaylistCommands3180;
            foreach (var item in commands) item.Enabled = available;
            foreach (int i in new[] { 0, 1, 2, 4 }) commands[i].Enabled = available && selected;
            if (playlistStopMenuItem != null) playlistStopMenuItem.Enabled = !isClosing && (IsAnythingPlaying() || importBusy);
            if (playlistPlayMenuItem != null) playlistPlayMenuItem.Enabled = available && selected;
            if (playlistPreviousMenuItem != null) playlistPreviousMenuItem.Enabled = !isClosing && (isPlaylistPlaying || available && selected);
            if (playlistNextMenuItem != null) playlistNextMenuItem.Enabled = !isClosing && (isPlaylistPlaying || available && selected);
            RefreshCollectionTools39();
            bool named = !string.IsNullOrEmpty(ActiveCollectionId);
            commands[4].Text = named ? "Убрать из этой подборки" : "Удалить из коллекции";
            commands[6].Text = named ? "Очистить эту подборку…" : (playlistWorkspace?.Snapshot.SmartFilter ?? "all") != "all"
                ? "Удалить показанные из коллекции…" : "Очистить всю коллекцию…";
            commands[5].Enabled = available && (CanUndoReceipt3130(playlistUndoReceipt3130)
                || (named ? playlistWorkspace.CanUndoMembership(ActiveCollectionId) : playlistLibrary.CanUndo));
            commands[6].Enabled = available && CollectionEntries().Length > 0;
            if (restoreStudioDraftItem != null)
                restoreStudioDraftItem.Enabled = !isClosing && !IsDocumentBusy() && GetStudioDraftHistory().HasDraft;
            if (playlistQueueNextItem != null) playlistQueueNextItem.Enabled = !isClosing && !playlistQueryPending311 && playlistWorkspace != null && selected && (available || isPlaylistPlaying);
            if (playlistQueueNextItem != null) playlistQueueNextItem.Text = SelectedPlaylistEntries39().Length > 1 ? "Играть выбранные следующими" : "Играть следующей";
            if (playlistQueueLastItem != null) playlistQueueLastItem.Enabled = playlistQueueNextItem.Enabled;
            if (playlistQueueRemoveItem != null) playlistQueueRemoveItem.Enabled = playlistQueueNextItem.Enabled;
            if (playlistQueueViewItem != null) playlistQueueViewItem.Enabled = !isClosing && playlistWorkspace != null && (available || isPlaylistPlaying);
            if (playlistRestoreSessionItem != null) playlistRestoreSessionItem.Enabled = available && playlistWorkspace != null
                && !string.IsNullOrEmpty(LatestPlaylistSession3130()?.OpenedId);
        }
        private async void SavePlaylistOptions()
        {
            if (!playlistControlsReady || playlistLibrary == null || IsDocumentBusy()) return;
            var repeat = (PlaylistRepeatMode)Math.Max(0, playlistRepeat.SelectedIndex);
            bool shuffle = playlistShuffle.Checked;
            await MutatePlaylistAsync(() => playlistLibrary.SetPlaybackOptions(repeat, shuffle));
        }
        private async Task<bool> MutatePlaylistAsync(Action mutation)
        {
            if (IsDocumentBusy() || playlistQueryPending311 || !EnsurePlaylistLibrary()) return false;
            bool committed = false;
            await RunReadOnlyOperationAsync(async token =>
            {
                try
                {
                    // A begun atomic write finishes before the operation closes;
                    // cancellation can prevent a queued write from starting.
                    await Task.Run(() => { token.ThrowIfCancellationRequested(); mutation(); }, token);
                    committed = true;
                }
                catch (OperationCanceledException) { throw; }
                catch (Exception error) { if (!isClosing) SetPlaylistStatus("Плейлист: " + error.Message, true); }
                finally { if (!isClosing) RefreshPlaylistSongsList(); }
            }, SetPlaylistStatus);
            return committed;
        }
        private void SetCurrentPlaylistSource(string source, string kind)
        { currentPlaylistSource = source; currentPlaylistKind = kind; NotifyStudioDocumentReplaced3130(); }

        private async void SaveToPlaylistButton_Click(object sender, EventArgs e)
        {
            if (IsDocumentBusy() || !FlushEditor() || !EnsurePlaylistLibrary()) return;
            if (!Autoplayer.HasPlayableSong) { SetPlaylistStatus("Добавьте ноты перед сохранением в плейлист.", true); return; }
            var document = Autoplayer.CaptureDocument();
            var savedCheckpoint3130 = CaptureStudioSaveCheckpoint3130(document);
            var existing = CurrentPlaylistAssociation39();
            string title = existing?.Title ?? lastLoadedSongTitle ?? "Композиция " + DateTime.Now.ToString("yyyy-MM-dd HH-mm-ss");
            string source = !string.IsNullOrWhiteSpace(currentPlaylistSource) ? currentPlaylistSource : existing?.Source ?? "";
            string kind = existing?.Kind ?? currentPlaylistKind ?? (document.MidiEvents.Count > 0 ? "MIDI" : "Ноты");
            SongMetadataRequest originalMetadata = StudioMetadataRequest();
            await RunReadOnlyOperationAsync(async token =>
            {
                var entry = await Task.Run(() => playlistLibrary.AddDocument(document, title, source, kind, null, token, existing?.Id), token);
                token.ThrowIfCancellationRequested();
                await AdoptStudioMetadataForPlaylist39Async(originalMetadata, entry, token);
                currentPlaylistEntryPath = playlistLibrary.ResolvePath(entry);
                string metadataIdentity = PlaylistMetadataRequest(entry).Identity;
                if (studioMetadataIdentity != metadataIdentity) studioMetadataRevision = -1;
                studioMetadataIdentity = metadataIdentity;
                await AddToActiveCollectionAsync(entry.Id, token);
                await MarkStudioLibrarySaved3130Async(savedCheckpoint3130, currentPlaylistEntryPath);
                RefreshPlaylistSongsList(); SelectPlaylistId(entry.Id);
                QueuePlaylistSessionSave();
                SetPlaylistStatus("Сохранено в плейлисте: " + entry.Title + ". Всего: " + playlistLibrary.Entries.Length + ".", false);
            }, SetPlaylistStatus);
        }

        private async Task ChoosePlaylistFilesAsync()
        {
            if (IsDocumentBusy()) return;
            using (var dialog = new OpenFileDialog { Multiselect = true, Title = "Добавить композиции в плейлист", Filter = "Композиции|*.mid;*.midi;*.sequence;*.txt;*.autoplay" })
                if (dialog.ShowDialog(this) == DialogResult.OK) await AddPlaylistFilesAsync(dialog.FileNames);
        }
        private async Task ChoosePlaylistFolderAsync()
        {
            if (IsDocumentBusy()) return;
            using (var dialog = new FolderBrowserDialog { Description = "Добавить поддерживаемые файлы из выбранной папки (без подпапок)", ShowNewFolderButton = false })
                if (dialog.ShowDialog(this) == DialogResult.OK)
                    try { await AddPlaylistFolder3172Async(dialog.SelectedPath); }
                    catch (Exception error) { SetPlaylistStatus(error.Message, true); }
        }
        private async Task AddPlaylistFilesAsync(string[] paths)
        {
            if (IsDocumentBusy() || !EnsurePlaylistLibrary()) return;
            paths = (paths ?? new string[0]).Where(PlaylistDocumentImporter.Supports).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
            if (paths.Length == 0) { SetPlaylistStatus("Поддерживаются MIDI, .sequence, .autoplay и текстовые ноты.", true); return; }
            string selected = null; int added = 0, duplicates = 0;
            var errors = new List<string>();
            await RunReadOnlyOperationAsync(async token =>
            {
                try
                {
                    for (int i = 0; i < paths.Length; i++)
                    {
                        token.ThrowIfCancellationRequested(); string path = paths[i];
                        SetPlaylistStatus("Добавление " + (i + 1) + " / " + paths.Length + ": " + Path.GetFileName(path), false);
                        try
                        {
                            SongDocument document = await PlaylistFileImporter(path, token);
                            token.ThrowIfCancellationRequested();
                            int before = playlistLibrary.Entries.Length;
                            var entry = await Task.Run(() => playlistLibrary.AddDocument(document, Path.GetFileNameWithoutExtension(path),
                                Path.GetFullPath(path), Path.GetExtension(path).TrimStart('.').ToUpperInvariant(), PlaylistLibrary.HashFile(path), token), token);
                            token.ThrowIfCancellationRequested();
                            selected = entry.Id;
                            await AddToActiveCollectionAsync(entry.Id, token);
                            if (playlistLibrary.Entries.Length > before) added++; else duplicates++;
                        }
                        catch (OperationCanceledException) { throw; }
                        catch (Exception error) { errors.Add(Path.GetFileName(path) + ": " + error.Message); }
                    }
                    SetPlaylistStatus("Добавлено: " + added + ". Уже в списке: " + duplicates + ". Ошибок: " + errors.Count
                        + (errors.Count == 0 ? "." : ". " + string.Join("; ", errors.Take(3))), errors.Count > 0);
                }
                finally { if (!isClosing) { RefreshPlaylistSongsList(); SelectPlaylistId(selected); } }
            }, SetPlaylistStatus);
        }

        private async void PlaylistSongsListBox_DoubleClick(object sender, EventArgs e) { await OpenSelectedPlaylistEntryAsync(); }
        private async Task OpenSelectedPlaylistEntryAsync()
        {
            await OpenPlaylistEntry3180Async(SelectedPlaylistEntry);
        }
        private async Task<bool> OpenPlaylistEntry3180Async(PlaylistEntry entry)
        {
            if (entry == null || IsDocumentBusy() || playlistQueryPending311) return false;
            bool opened = false;
            await RunImportActionAsync(async token =>
            {
                try
                {
                    await LoadPreparedSongFileAsync(playlistLibrary.ResolvePath(entry), token, true);
                    token.ThrowIfCancellationRequested();
                    AdoptPlaylistEntry(entry);
                    await Task.Run(() => playlistLibrary.SetMetadata(entry.Id, Autoplayer.CaptureDocument()), token);
                    RefreshPlaylistSongsList(); SelectPlaylistId(entry.Id);
                    SetPlaylistStatus("Открыто: " + entry.Title + ". Нажмите «Играть» для исполнения в игре.", false);
                    opened = true;
                }
                catch (OperationCanceledException) { throw; }
                catch (Exception error)
                {
                    await Task.Run(() => playlistLibrary.SetError(entry.Id, error.Message));
                    RefreshPlaylistSongsList(); throw;
                }
            }, SetPlaylistStatus);
            if (opened && neonShell3180 != null && !isClosing && !IsDisposed && IsPlaylistRowOpened(entry))
            {
                neonLibraryOpen3180 = false;
                tabControl1.SelectedTab = MainTabPage;
                ArrangeNeonStudio3180();
            }
            return opened;
        }
        private void AdoptPlaylistEntry(PlaylistEntry entry)
        {
            ForgetManualConversion(); lastLoadedSongTitle = entry.Title;
            currentPlaylistEntryPath = playlistLibrary.ResolvePath(entry);
            SetCurrentPlaylistSource(entry.Source, entry.Kind);
            lastSuggestedNormalDelayMs = null; documentGeneration++;
            isLoading = true;
            try { UpdateEverything(); } finally { isLoading = false; }
            RefreshDocumentModeControls();
            MainSongMetaLabel.Text = entry.Title;
            Task unused = UpdateMainSongCoverAsync(entry.Title, "");
            PlaylistSongsListBox.Invalidate();
            QueuePlaylistSessionSave();
            NotifyStudioLibraryLoaded3130();
        }

        private async void RenamePlaylistEntry()
        {
            var entries = SelectedPlaylistEntries39();
            if (entries.Length == 0 || IsDocumentBusy() || playlistQueryPending311) return;
            if (entries.Length > 1) { await RenamePlaylistBatch39Async(entries); return; }
            var entry = entries[0];
            string title = RequestMetadataText("Название композиции", entry.Title, 512, "Название");
            if (string.IsNullOrWhiteSpace(title)) return;
            try
            {
                var request = PlaylistMetadataRequest(entry);
                var metadata = await MetadataService.SetTitleAsync(request, title, lifetimeCancellation.Token);
                if (!await MutatePlaylistAsync(() => playlistLibrary.UpdateDisplayMetadata(entry.Id, metadata))) return;
                if (request.Identity == studioMetadataIdentity) ApplyStudioMetadataRecord(metadata);
                MetadataChanged39?.Invoke(request.Identity); SelectPlaylistId(entry.Id);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { SetPlaylistStatus("Название: " + error.Message, true); }
        }
        private async Task RelocatePlaylistEntryAsync()
        {
            var entry = SelectedPlaylistEntry; if (entry == null || IsDocumentBusy() || playlistQueryPending311) return;
            using (var dialog = new OpenFileDialog { Title = "Выберите файл для «" + entry.Title + "»", Filter = "Композиции|*.mid;*.midi;*.sequence;*.txt;*.autoplay" })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string path = dialog.FileName;
                await RunReadOnlyOperationAsync(async token =>
                {
                    SongDocument document = await PlaylistFileImporter(path, token);
                    token.ThrowIfCancellationRequested();
                    await Task.Run(() => playlistLibrary.AddDocument(document, entry.Title, Path.GetFullPath(path),
                        Path.GetExtension(path).TrimStart('.').ToUpperInvariant(), PlaylistLibrary.HashFile(path), token, entry.Id), token);
                    RefreshPlaylistSongsList(); SelectPlaylistId(entry.Id);
                    SetPlaylistStatus("Файл композиции восстановлен. Откройте её из плейлиста.", false);
                }, SetPlaylistStatus);
            }
        }
        private async void RemoveSelectedPlaylistEntry()
        {
            var entries = SelectedPlaylistEntries39(); if (entries.Length == 0 || playlistQueryPending311) return;
            if (!string.IsNullOrEmpty(ActiveCollectionId)) { await RemoveCollectionMembershipAsync(); return; }
            PlaylistRemovalReceipt3130 receipt = null;
            if (!await MutatePlaylistAsync(() => receipt = playlistLibrary.RemoveWithUndo3130(entries.Select(e => e.Id))) || receipt == null) return;
            InvalidateStudioLibrarySaved3130();
            ShowPlaylistRemovalNotice3130(receipt);
            SetPlaylistStatus("Удалено записей: " + receipt.Count + ". Доступна отмена удаления.", false);
        }
        private async Task UndoPlaylistRemovalAsync()
        {
            if (playlistQueryPending311) return;
            if (CanUndoReceipt3130(playlistUndoReceipt3130)) { await UndoCapturedPlaylistRemoval3130Async(playlistUndoReceipt3130); return; }
            string collection = ActiveCollectionId;
            if (string.IsNullOrEmpty(collection)) await MutatePlaylistAsync(() => playlistLibrary.UndoRemoval());
            else await MutateCollectionAsync(() => playlistWorkspace.UndoMembership(collection));
            if (string.IsNullOrEmpty(collection)) InvalidateStudioLibrarySaved3130();
            RefreshPlaylistUndoNotice3130();
        }
        private async void ClearPlaylistEntries()
        {
            if (IsDocumentBusy() || playlistQueryPending311 || playlistLibrary == null || CollectionEntries().Length == 0) return;
            string collection = ActiveCollectionId;
            string collectionName = playlistWorkspace?.Snapshot.Collections.FirstOrDefault(c => c.Id == collection)?.Name;
            bool filtered = (playlistWorkspace?.Snapshot.SmartFilter ?? "all") != "all";
            string[] visibleIds = VisiblePlaylistEntries().Select(e => e.Id).ToArray();
            string question = string.IsNullOrEmpty(collection)
                ? filtered ? "Удалить показанные записи: " + visibleIds.Length + "? Музыкальные файлы сохранятся; удаление можно отменить."
                    : "Очистить всю коллекцию? Исходные файлы сохранятся. Доступна отмена удаления."
                : "Очистить эту подборку? Композиции останутся во всей коллекции. Доступна отмена удаления.";
            if (MessageBox.Show(this, question, "Очистить список", MessageBoxButtons.YesNo, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
            PlaylistRemovalReceipt3130 receipt = null; bool committed;
            if (string.IsNullOrEmpty(collection)) committed = await MutatePlaylistAsync(() => receipt = playlistLibrary.RemoveWithUndo3130(
                filtered ? visibleIds : playlistLibrary.Entries.Select(e => e.Id)));
            else
            {
                string[] ids = CollectionEntries().Select(e => e.Id).ToArray();
                committed = await MutateCollectionAsync(() => receipt = playlistWorkspace.RemoveWithUndo3130(collection, ids));
            }
            if (committed && receipt != null)
            {
                if (string.IsNullOrEmpty(collection)) InvalidateStudioLibrarySaved3130();
                ShowPlaylistRemovalNotice3130(receipt, collectionName); SetPlaylistStatus("Убрано записей: " + receipt.Count + ". Доступна отмена удаления.", false);
            }
        }
        private async void MoveSelectedPlaylistEntry(int offset)
        {
            var entry = SelectedPlaylistEntry; if (entry == null || !CanReorderPlaylist()) return;
            int index = Array.FindIndex(CollectionEntries(), e => e.Id == entry.Id);
            string collectionId = ActiveCollectionId;
            bool moved = string.IsNullOrEmpty(collectionId)
                ? await MutatePlaylistAsync(() => playlistLibrary.Move(entry.Id, index + offset))
                : await MutateCollectionAsync(() => playlistWorkspace.Move(collectionId, entry.Id, index + offset));
            if (moved) SelectPlaylistId(entry.Id);
        }
        private void PlaylistListMouseMove(object sender, MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left || playlistDragId == null || !CanReorderPlaylist() || IsDocumentBusy()) return;
            var threshold = new Rectangle(playlistDragPoint.X - SystemInformation.DragSize.Width / 2,
                playlistDragPoint.Y - SystemInformation.DragSize.Height / 2, SystemInformation.DragSize.Width, SystemInformation.DragSize.Height);
            if (threshold.Contains(e.Location)) return;
            string id = playlistDragId; playlistDragId = null;
            PlaylistSongsListBox.DoDragDrop(new DataObject("Pianino.Playlist.Entry", id), DragDropEffects.Move);
        }
        private void PlaylistDragEnter(object sender, DragEventArgs e)
        {
            e.Effect = DragDropEffects.None;
            if (IsDocumentBusy() || playlistQueryPending311 || playlistLibrary == null) return;
            if (e.Data.GetDataPresent(DataFormats.FileDrop)) e.Effect = DragDropEffects.Copy;
            else if (CanReorderPlaylist() && e.Data.GetDataPresent("Pianino.Playlist.Entry")) e.Effect = DragDropEffects.Move;
        }
        private async void PlaylistDragDrop(object sender, DragEventArgs e)
        {
            if (IsDocumentBusy() || playlistQueryPending311) return;
            if (e.Data.GetDataPresent(DataFormats.FileDrop))
            { await AddPlaylistFilesAsync(e.Data.GetData(DataFormats.FileDrop) as string[]); return; }
            if (!CanReorderPlaylist() || !e.Data.GetDataPresent("Pianino.Playlist.Entry")) return;
            string id = e.Data.GetData("Pianino.Playlist.Entry") as string;
            int index = PlaylistSongsListBox.IndexFromPoint(PlaylistSongsListBox.PointToClient(new Point(e.X, e.Y)));
            if (index < 0) index = PlaylistSongsListBox.Items.Count - 1;
            string collectionId = ActiveCollectionId;
            bool moved = string.IsNullOrEmpty(collectionId)
                ? await MutatePlaylistAsync(() => playlistLibrary.Move(id, index))
                : await MutateCollectionAsync(() => playlistWorkspace.Move(collectionId, id, index));
            if (moved) SelectPlaylistId(id);
        }

        private async void PlayPlaylistButton_Click(object sender, EventArgs e)
        {
            if (playlistQueryPending311) { SetPlaylistStatus("Обновляю список. Исполнение станет доступно после поиска.", false); return; }
            if (IsDocumentBusy() || !EnsurePlaylistLibrary()) return;
            if (GetPlaylistFiles().Length == 0) { SetPlaylistStatus("Плейлист пуст. Добавьте композиции.", true); return; }
            playlistPendingStartId = SelectedPlaylistEntry?.Id;
            playlistSingleRequested = false;
            try { await StartManagedPlaybackAsync(true, null, 0); }
            catch (Exception error) { if (!isClosing) SetPlaylistStatus(error.Message, true); }
        }
        private async Task PlaySelectedPlaylistEntryAsync()
        {
            var entry = SelectedPlaylistEntry; if (entry == null || IsDocumentBusy() || playlistQueryPending311) return;
            playlistPendingStartId = entry.Id; playlistSingleRequested = true;
            try { await StartManagedPlaybackAsync(true, null, 0); }
            catch (Exception error) { if (!isClosing) SetPlaylistStatus(error.Message, true); }
        }
        private async Task NavigatePlaylistAsync(int direction)
        {
            if (isClosing || tabControl1.SelectedTab != MainTabPage) return;
            if (isPlaylistPlaying)
            {
                if (playlistTrackCancellation == null || playlistNavigationRequest != 0) return;
                playlistNavigationRequest = direction < 0 ? -1 : 1;
                Autoplayer.StopSong(PlaybackStopCause3175.PlaylistNavigation);
                playlistTrackCancellation.Cancel();
                RefreshPlaylistNavigation3130();
                return;
            }
            if (IsDocumentBusy() || playlistQueryPending311) return;
            int index = PlaylistSongsListBox.SelectedIndex;
            if (index < 0 || PlaylistSongsListBox.Items.Count == 0) return;
            int next = Math.Max(0, Math.Min(PlaylistSongsListBox.Items.Count - 1, index + direction));
            PlaylistSongsListBox.ClearSelected(); PlaylistSongsListBox.SetSelected(next, true);
            await OpenSelectedPlaylistEntryAsync();
        }
        private async Task<double> RunPlaylistAsync(string[] files, CancellationToken token)
        {
            // A click captures this order before the focus countdown. Tests and legacy callers
            // may invoke the runner directly, in which case capture their explicit file list once.
            var entries = capturedPlaylistEntries ?? files.Select(path => playlistLibrary.FindPath(path)).Where(e => e != null).ToArray();
            bool single = capturedPlaylistEntries != null ? capturedPlaylistSingle : playlistSingleRequested;
            PlaylistRepeatMode repeat = capturedPlaylistRepeat;
            if (capturedPlaylistEntries == null)
            {
                if (!Enum.TryParse(playlistLibrary.Repeat, out repeat)) repeat = PlaylistRepeatMode.None;
                if (single && repeat == PlaylistRepeatMode.All) repeat = PlaylistRepeatMode.None;
            }
            var order = activePlaylistOrder ?? new PlaylistPlaybackOrder(entries.Select(e => e.Id), playlistPendingStartId, repeat, !single && playlistLibrary.Shuffle);
            bool createdOrder = activePlaylistOrder == null;
            activePlaylistOrder = order;
            if (createdOrder) { capturedPlaylistSingle = single; capturedPlaylistRepeat = repeat; capturedPlaylistShuffle = !single && playlistLibrary.Shuffle; }
            if (createdOrder && !single && playlistWorkspace != null)
            {
                var queue = playlistWorkspace.Snapshot;
                ApplyExistingQueueEntries3181(order, queue);
            }
            InvalidatePlaylistNavigation3130();
            double maximumLateness = 0; int completed = 0, unavailableInRow = 0;
            int maximumUnavailable = Math.Max(1, entries.Length + (playlistWorkspace?.Snapshot.Queue.Count ?? 0) + (playlistWorkspace?.Snapshot.QueueAtEnd.Count ?? 0));
            Autoplayer.Loop = false;
            try
            {
                string id = order.Current;
                while (id != null)
                {
                    token.ThrowIfCancellationRequested();
                    RequirePlaylistFocus();
                    var entry = playlistLibrary.Find(id);
                    if (entry == null)
                    {
                        if (++unavailableInRow >= maximumUnavailable) throw new InvalidOperationException("В очереди больше нет доступных записей.");
                        id = order.Advance(true); InvalidatePlaylistNavigation3130(); continue;
                    }
                    if (playlistWorkspace != null && playlistWorkspace.Snapshot.SkipUnavailable && !playlistLibrary.IsAvailable(entry))
                    {
                        await Task.Run(() => playlistWorkspace.RemoveQueued(entry.Id));
                        await Task.Run(() => playlistLibrary.SetError(entry.Id, "Файл отсутствует; пропущен по настройке очереди."));
                        if (++unavailableInRow >= maximumUnavailable) throw new InvalidOperationException("В очереди нет доступных файлов. Найдите композиции заново через «Действия». ");
                        id = order.Advance(true); InvalidatePlaylistNavigation3130(); continue;
                    }
                    unavailableInRow = 0;
                    playlistPlayingId = null; playlistNavigationRequest = 0;
                    PlaylistSongsListBox.Invalidate();
                    playlistTrackCancellation = CancellationTokenSource.CreateLinkedTokenSource(token);
                    int navigation = 0;
                    try
                    {
                        CancellationToken trackToken = playlistTrackCancellation.Token;
                        SetPlaylistStatus("Подготовка: " + entry.Title, false);
                        if (PlaylistPlaybackLoader == null) await LoadPreparedSongFileAsync(playlistLibrary.ResolvePath(entry), trackToken, true);
                        else await PlaylistPlaybackLoader(playlistLibrary.ResolvePath(entry), trackToken);
                        trackToken.ThrowIfCancellationRequested();
                        AdoptPlaylistEntry(entry);
                        var snapshot = Autoplayer.CaptureDocument();
                        await Task.Run(() => playlistLibrary.SetMetadata(entry.Id, snapshot), trackToken);
                        await PreparePlaybackOutputAsync(true, trackToken);
                        trackToken.ThrowIfCancellationRequested(); RequirePlaylistFocus();
                        lastPlaybackFocusLost3183 = false;
                        lastPlaybackError = null;
                        playlistPlayingId = entry.Id;
                        NeonSessionStarted3180(playbackCancellation, 0, entry.Title, false, false);
                        if (playlistWorkspace != null && playlistWorkspace.IsQueued(entry.Id))
                            await Task.Run(() => playlistWorkspace.RemoveQueued(entry.Id));
                        QueuePlaylistSessionSave();
                        SetDocumentBusyControls(); PlaylistSongsListBox.Invalidate();
                        SetPlaylistStatus("Играет: " + entry.Title + ". Осталось в очереди: " + Math.Max(0, order.Remaining.Length - 1)
                            + (order.Next == null ? "." : ". Следующая: " + (playlistLibrary.Find(order.Next)?.Title ?? "композиция") + "."), false);
                        var previousReport = Autoplayer.LastPlaybackReport;
                        long playbackRevision = Autoplayer.CurrentDocumentRevision;
                        var trackOwner3180 = playbackCancellation;
                        bool usesKeyboardEngine = PlaylistTrackPlayer == null;
                        try
                        {
                            using (trackToken.Register(Autoplayer.StopSong))
                                await (usesKeyboardEngine ? Autoplayer.StartPlaybackAsync(true) : PlaylistTrackPlayer(trackToken));
                        }
                        finally
                        {
                            if (usesKeyboardEngine) NeonCaptureKeyboardResult3180(trackOwner3180, previousReport, playbackRevision);
                        }
                        maximumLateness = Math.Max(maximumLateness, Autoplayer.LastPlaybackLatenessMs);
                        trackToken.ThrowIfCancellationRequested();
                        if (!string.IsNullOrEmpty(lastPlaybackError))
                        {
                            if (lastPlaybackFocusLost3183) throw new OperationCanceledException(lastPlaybackError);
                            throw new InvalidOperationException(lastPlaybackError);
                        }
                        RequirePlaylistFocus();
                        completed++;
                    }
                    catch (OperationCanceledException) when (!token.IsCancellationRequested && playlistNavigationRequest != 0)
                    { navigation = playlistNavigationRequest; }
                    catch (OperationCanceledException) { throw; }
                    catch (Exception error)
                    {
                        await Task.Run(() => playlistLibrary.SetError(entry.Id, error.Message));
                        throw new InvalidOperationException("Очередь остановлена на «" + entry.Title + "»: " + error.Message, error);
                    }
                    finally
                    {
                        await Autoplayer.StopPlaybackAsync();
                        playlistTrackCancellation.Dispose(); playlistTrackCancellation = null;
                    }
                    token.ThrowIfCancellationRequested();
                    id = navigation == 0 && single && repeat != PlaylistRepeatMode.One
                        ? null : order.Advance(navigation != 0, navigation == 0 ? 1 : navigation);
                    InvalidatePlaylistNavigation3130();
                    if (navigation != 0 && id != null)
                    {
                        lastPlaybackFocusLost3183 = false;
                        lastPlaybackError = null;
                        // Explicit mouse navigation may temporarily focus the Studio. It never sends keys there.
                        for (int seconds = 3; seconds > 0 && Autoplayer.FocusValidator != null && !Autoplayer.FocusValidator(); seconds--)
                        {
                            SetPlaylistStatus("Следующая композиция. Вернитесь в выбранное окно игры: " + seconds + " с. " + stopKey + " — стоп", false);
                            await Task.Delay(1000, token);
                        }
                    }
                }
                if (completed == 0 && entries.Length == 0) throw new InvalidOperationException("В очереди нет композиций.");
                return maximumLateness;
            }
            finally
            {
                playlistPlayingId = null; playlistPendingStartId = null; playlistSingleRequested = false;
                playlistNavigationRequest = 0; ClearPlaylistPlaybackSnapshot();
                if (!isClosing) { RefreshPlaylistSongsList(); PlaylistSongsListBox.Invalidate(); }
            }
        }
        private void RequirePlaylistFocus()
        {
            // Browsing another app page does not revoke this accepted queue.
            // The captured game window/process and foreground remain mandatory.
            if (Autoplayer.FocusValidator != null && !Autoplayer.FocusValidator())
                throw new OperationCanceledException("Остановлено: выбранное окно потеряло фокус.");
        }
        private void DisposePlaylistResources()
        {
            playlistQueryCancellation311?.Cancel();
            playlistMetadataCancellation?.Cancel();
            playlistMetadataRefreshTimer3163?.Stop(); playlistMetadataRefreshTimer3163?.Dispose();
            playlistQueueWindow3140?.Dispose(); playlistQueueWindow3140 = null;
            playlistAvailabilityTimer.Stop(); playlistAvailabilityTimer.Dispose();
            DisposeCollectionResources();
            playlistAvailability.Changed -= PlaylistAvailabilityChanged;
            playlistAvailability.Dispose();
            playlistAddMenu.Dispose(); playlistActionsMenu.Dispose();
            playlistTitleFont?.Dispose(); playlistTitleFont = null;
        }
        private async Task EnrichPlaylistMetadataAsync()
        {
            if (playlistLibrary == null || isClosing) return;
            var unknown = playlistLibrary.Entries.Where(e => (!e.HasMetadata || e.MetadataVersion < 2) && string.IsNullOrEmpty(e.LastError)).ToArray();
            if (unknown.Length == 0) return;
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            playlistMetadataCancellation = cancellation;
            BeginPlaylistMetadataRefresh3163();
            try
            {
                await Task.Run(() =>
                {
                    foreach (var entry in unknown)
                    {
                        cancellation.Token.ThrowIfCancellationRequested();
                        try
                        {
                            var document = SongDocumentCodec.Load(playlistLibrary.ResolvePath(entry));
                            cancellation.Token.ThrowIfCancellationRequested();
                            playlistLibrary.SetMetadata(entry.Id, document);
                        }
                        catch (OperationCanceledException) { throw; }
                        catch (Exception error) { playlistLibrary.SetError(entry.Id, error.Message); }
                        Interlocked.Exchange(ref playlistMetadataRefreshPending3163, 1);
                    }
                }, cancellation.Token);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { PostToUi(() => SetPlaylistStatus("Метаданные плейлиста: " + error.Message, true)); }
            finally
            {
                if (playlistMetadataCancellation == cancellation) playlistMetadataCancellation = null;
                cancellation.Dispose();
                Interlocked.Exchange(ref playlistMetadataRefreshPending3163, 1);
                Volatile.Write(ref playlistMetadataRefreshFinished3163, 1);
                PostToUi(FlushPlaylistMetadataRefresh3163);
            }
        }
        private async Task StopPlaylistMetadataAsync()
        {
            playlistQueryCancellation311?.Cancel();
            playlistMetadataCancellation?.Cancel();
            await playlistMetadataTask;
            await playlistQueryTask311;
        }
    }

    // Measure width-dependent rows before TableLayout assigns any child bounds.
    // Updating RowStyle from a child's OnLayout happens in the middle of that
    // assignment on Windows and can leave the old (one-line) height in place.
    // Search/sort and the management buttons must both reserve their full wrap.
    internal sealed class PlaylistTableLayout3170 : TableLayoutPanel
    {
        private bool arranging;

        internal PlaylistTableLayout3170()
        {
            DoubleBuffered = true;
            ColumnCount = 1; RowCount = 8; Dock = DockStyle.Fill;
            Margin = Padding.Empty; Padding = Padding.Empty;
            GrowStyle = TableLayoutPanelGrowStyle.FixedSize;
            ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        }

        private bool MeasureRows()
        {
            bool changed = false;
            foreach (int row in new[] { 1, 2 })
            {
                if (row >= RowStyles.Count) continue;
                Control child = GetControlFromPosition(0, row);
                if (child == null) continue;
                int width = Math.Max(1, ClientSize.Width - Padding.Horizontal - child.Margin.Horizontal);
                int height = child.GetPreferredSize(new Size(width, 0)).Height + child.Margin.Vertical;
                RowStyle style = RowStyles[row];
                if (style.SizeType != SizeType.Absolute || Math.Abs(style.Height - height) > .1f)
                { style.SizeType = SizeType.Absolute; style.Height = height; changed = true; }
            }
            return changed;
        }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging) return;
            arranging = true;
            try
            {
                // A nested layout may change fonts/density while the first
                // pass is running. Settle that change before returning.
                for (int pass = 0; pass < 3; pass++)
                {
                    MeasureRows();
                    base.OnLayout(e);
                    if (!MeasureRows()) break;
                }
            }
            finally { arranging = false; }
        }
    }

    // Preserve the existing inputs and their keyboard state while their owner
    // measures complete sort captions and wraps the sort below a usable search.
    internal sealed class PlaylistSearchLayout3170 : Panel
    {
        private readonly Label searchCaption, sortCaption;
        private readonly TableLayoutPanel searchHost;
        private readonly TextBox search;
        private readonly Button reset;
        private readonly ComboBox sort;
        private bool compact, arranging;

        internal bool Compact
        {
            get { return compact; }
            set { if (compact == value) return; compact = value; PerformLayout(); }
        }

        internal PlaylistSearchLayout3170(Label searchLabel, TableLayoutPanel host, TextBox searchInput,
            Button resetButton, Label sortLabel, ComboBox sortInput)
        {
            Name = "PlaylistSearchLayout3170"; Dock = DockStyle.Fill; Margin = Padding.Empty;
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint, true);
            searchCaption = searchLabel; searchHost = host; search = searchInput;
            reset = resetButton; sortCaption = sortLabel; sort = sortInput;
            foreach (Control control in new Control[] { searchCaption, searchHost, sortCaption, sort })
            {
                control.Dock = DockStyle.None; control.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                control.Margin = Padding.Empty; Controls.Add(control);
                control.FontChanged += (s, e) => PerformLayout();
            }
            searchCaption.AutoSize = sortCaption.AutoSize = false;
            searchCaption.TextAlign = sortCaption.TextAlign = ContentAlignment.MiddleLeft;
            searchCaption.TabStop = sortCaption.TabStop = false;
            searchHost.TabIndex = 0; sort.TabIndex = 1; search.TabIndex = 0; reset.TabIndex = 1;
            search.FontChanged += (s, e) => PerformLayout(); reset.FontChanged += (s, e) => PerformLayout();
        }

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }

        private sealed class Geometry
        {
            internal Rectangle SearchCaption, Search, SortCaption, Sort;
            internal int Height, SortMinimum;
            internal bool InlineSearch, ShowSortCaption;
        }

        private Geometry Plan(int width)
        {
            int inset = Px(4), gap = Px(8), available = Math.Max(1, width - inset * 2);
            int row = Math.Max(Px(32), Math.Max(reset.GetPreferredSize(Size.Empty).Height,
                Math.Max(search.PreferredHeight, sort.PreferredHeight)));
            int caption = Math.Max(searchCaption.Font.Height, sortCaption.Font.Height) + Px(4);
            int searchLabel, sortLabel, sortMinimum;
            using (var graphics = StudioTextMeasurement3151.ExistingGraphics(this))
            {
                Func<string, Font, int> measure = (text, font) => TextRenderer.MeasureText(graphics, text, font,
                    new Size(int.MaxValue, int.MaxValue), TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width;
                searchLabel = measure("Поиск", searchCaption.Font);
                sortLabel = measure(sortCaption.Text, sortCaption.Font);
                // StudioComboBox reserves a 20 px arrow and three 6 px insets.
                sortMinimum = sort.Items.Cast<object>().Select(item => measure(sort.GetItemText(item), sort.Font))
                    .DefaultIfEmpty(measure(sort.Text, sort.Font)).Max() + Px(20) + Px(6) * 3;
            }
            int searchMinimum = Px(112) + search.Margin.Horizontal + searchHost.Padding.Horizontal
                + (int)Math.Ceiling(searchHost.ColumnStyles[1].Width);
            bool wrapped = available < searchMinimum + gap + sortMinimum + (compact ? searchLabel + gap : 0);
            var result = new Geometry { SortMinimum = sortMinimum, InlineSearch = compact || wrapped,
                ShowSortCaption = !compact || wrapped };
            if (wrapped)
            {
                bool inline = available >= Math.Max(searchLabel + gap + searchMinimum, sortLabel + gap + sortMinimum);
                if (inline)
                {
                    result.SearchCaption = new Rectangle(inset, inset, searchLabel, row);
                    result.Search = new Rectangle(inset + searchLabel + gap, inset, available - searchLabel - gap, row);
                    result.SortCaption = new Rectangle(inset, inset + row + Px(4), sortLabel, row);
                    result.Sort = new Rectangle(inset + sortLabel + gap, inset + row + Px(4), available - sortLabel - gap, row);
                    result.Height = inset * 2 + row * 2 + Px(4);
                }
                else
                {
                    // At the pane's smallest legal width, labels can sit above
                    // their own full-width input instead of shrinking its text.
                    result.SearchCaption = new Rectangle(inset, inset, available, caption);
                    result.Search = new Rectangle(inset, inset + caption, available, row);
                    result.SortCaption = new Rectangle(inset, inset + caption + row + Px(4), available, caption);
                    result.Sort = new Rectangle(inset, inset + caption * 2 + row + Px(4), available, row);
                    result.Height = inset * 2 + (caption + row) * 2 + Px(4);
                }
            }
            else
            {
                int inputTop = inset + (compact ? 0 : caption), searchLeft = inset + (compact ? searchLabel + gap : 0);
                int sortLeft = inset + available - sortMinimum;
                result.SearchCaption = new Rectangle(inset, inset, compact ? searchLabel : sortLeft - inset - gap, compact ? row : caption);
                result.Search = new Rectangle(searchLeft, inputTop, sortLeft - searchLeft - gap, row);
                result.SortCaption = new Rectangle(sortLeft, inset, sortMinimum, compact ? 0 : caption);
                result.Sort = new Rectangle(sortLeft, inputTop, sortMinimum, row);
                result.Height = inset * 2 + row + (compact ? 0 : caption);
            }
            return result;
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 ? proposedSize.Width : Math.Max(1, ClientSize.Width);
            if (searchHost != null && (searchHost.Parent != this || sort == null || sort.Parent != this)) return new Size(width, 0);
            return new Size(width, searchHost == null ? Px(52) : Plan(width).Height);
        }

        protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); PerformLayout(); }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging) return;
            if (searchHost == null || searchHost.Parent != this || sort == null || sort.Parent != this) { base.OnLayout(e); return; }
            arranging = true;
            try
            {
                base.OnLayout(e);
                Geometry plan = Plan(Math.Max(1, ClientSize.Width));
                string caption = plan.InlineSearch ? "Поиск" : "Поиск композиции";
                if (searchCaption.Text != caption) searchCaption.Text = caption;
                if (sortCaption.Visible != plan.ShowSortCaption) sortCaption.Visible = plan.ShowSortCaption;
                if (searchCaption.Bounds != plan.SearchCaption) searchCaption.Bounds = plan.SearchCaption;
                if (searchHost.Bounds != plan.Search) searchHost.Bounds = plan.Search;
                if (sortCaption.Bounds != plan.SortCaption) sortCaption.Bounds = plan.SortCaption;
                Rectangle sortBounds = plan.Sort;
                int height = Math.Min(sortBounds.Height, sort.PreferredHeight);
                sortBounds.Y += (sortBounds.Height - height) / 2; sortBounds.Height = height;
                if (sort.Bounds != sortBounds) sort.Bounds = sortBounds;
                int popup = Math.Max(plan.SortMinimum, sortBounds.Width);
                if (sort.DropDownWidth != popup) sort.DropDownWidth = popup;
                var table = Parent as TableLayoutPanel;
                int row = table == null ? -1 : table.GetRow(this);
                if (row >= 0 && row < table.RowStyles.Count && Math.Abs(table.RowStyles[row].Height - plan.Height) > .1f)
                { table.RowStyles[row].SizeType = SizeType.Absolute; table.RowStyles[row].Height = plan.Height; }
            }
            finally { arranging = false; }
        }
    }

    // The narrow playlist pane used percentage columns with a fixed row height.
    // Measure each action at the current font instead; short action captions fit
    // the usual pane, and a deliberately narrowed pane can grow another row.
    internal sealed class PlaylistManageActions3151 : Panel
    {
        private readonly Button[] actions;
        private bool arranging;

        internal PlaylistManageActions3151(params Button[] buttons)
        {
            Name = "PlaylistManageActions3151"; actions = buttons;
            Dock = DockStyle.Fill; Margin = Padding.Empty; Padding = Padding.Empty;
            foreach (Button button in actions)
            {
                button.Parent?.Controls.Remove(button);
                button.Dock = DockStyle.None; button.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                button.AutoSize = false; button.Margin = Padding.Empty; button.MinimumSize = Size.Empty;
                Controls.Add(button);
                button.FontChanged += (s, e) => PerformLayout();
                button.TextChanged += (s, e) => PerformLayout();
            }
        }

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }

        private StudioFlowGeometry3122 Plan(int width)
        {
            int content = Math.Max(1, width - Px(8));
            var sizes = actions.Select(button =>
            {
                int actionWidth = Math.Min(content, Math.Max(Px(32), button.GetPreferredSize(Size.Empty).Width));
                return new Size(actionWidth, Math.Max(Px(StudioTheme.ButtonHeight), button.GetPreferredSize(new Size(actionWidth, 0)).Height));
            }).ToArray();
            return StudioFlowGeometry3122.Arrange(sizes, content, Px(6), Px(6));
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 ? proposedSize.Width : Math.Max(1, ClientSize.Width);
            return new Size(width, actions == null ? Px(48) : Plan(width).Height + Px(8));
        }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging) return;
            if (actions == null) { base.OnLayout(e); return; }
            arranging = true;
            try
            {
                base.OnLayout(e);
                var plan = Plan(Math.Max(1, ClientSize.Width));
                for (int index = 0; index < actions.Length; index++)
                {
                    Rectangle bounds = plan.Bounds[index]; bounds.Offset(Px(4), Px(4));
                    if (actions[index].Bounds != bounds) actions[index].Bounds = bounds;
                }
                var table = Parent as TableLayoutPanel;
                int row = table == null ? -1 : table.GetRow(this);
                if (row >= 0 && row < table.RowStyles.Count)
                {
                    RowStyle style = table.RowStyles[row]; int height = plan.Height + Px(8);
                    if (style.SizeType != SizeType.Absolute || Math.Abs(style.Height - height) > .1f)
                    { style.SizeType = SizeType.Absolute; style.Height = height; }
                }
            }
            finally { arranging = false; }
        }
    }
}
