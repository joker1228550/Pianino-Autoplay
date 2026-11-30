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
        private PlaylistWorkspace playlistWorkspace;
        private readonly ComboBox playlistCollectionChoice = new StudioComboBox { Name = "PlaylistCollectionChoice", DropDownStyle = ComboBoxStyle.DropDownList, Dock = DockStyle.Fill };
        private readonly Button playlistCollectionsButton = new StudioButton { Name = "PlaylistCollectionsButton", Text = "⋯", AccessibleName = "Действия с подборками", Dock = DockStyle.Fill };
        private readonly ContextMenuStrip playlistCollectionsMenu = new StudioContextMenu3150();
        private readonly System.Windows.Forms.Timer playlistSessionTimer = new System.Windows.Forms.Timer { Interval = 700 };
        private Task playlistSessionSaveTask = Task.CompletedTask;
        private bool playlistCollectionsRefreshing, playlistSessionRestoring;
        private long playlistSessionRevision;
        private ToolStripMenuItem playlistQueueNextItem, playlistQueueLastItem, playlistQueueRemoveItem, playlistQueueViewItem, playlistRestoreSessionItem;
        private PlaylistSessionState restoredPlaylistSession;
        private PlaylistSessionState capturedPlaylistSession3130;
        private Task playlistViewChangeTask = Task.FromResult(0);
        // Transport/timeline integration: set the saved musical position while
        // idle. Merely restoring a session never sends a keyboard event.
        internal Func<double> PlaylistPositionProvider;
        internal Action<double> PlaylistPositionRestorer;

        private Control BuildCollectionSelector()
        {
            var row = Grid(2, 1);
            row.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); row.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 44));
            AddFill(row, playlistCollectionChoice, 0, 0); AddFill(row, playlistCollectionsButton, 1, 0);
            // FitButton applies its final padding after this selector is built.
            // The column must include those actual button metrics and margins,
            // rather than leaving only 12 pixels for the ellipsis caption.
            bool sizingCollectionAction3151 = false;
            Action sizeCollectionAction3151 = () =>
            {
                if (sizingCollectionAction3151 || row.IsDisposed || playlistCollectionsButton.IsDisposed) return;
                sizingCollectionAction3151 = true;
                try
                {
                    int width = playlistCollectionsButton.GetPreferredSize(Size.Empty).Width + playlistCollectionsButton.Margin.Horizontal;
                    if (Math.Abs(row.ColumnStyles[1].Width - width) > .1f) row.ColumnStyles[1].Width = width;
                }
                finally { sizingCollectionAction3151 = false; }
            };
            row.Layout += (s, e) => sizeCollectionAction3151();
            playlistCollectionsButton.FontChanged += (s, e) => sizeCollectionAction3151();
            playlistCollectionsButton.PaddingChanged += (s, e) => sizeCollectionAction3151();
            playlistCollectionsButton.MarginChanged += (s, e) => sizeCollectionAction3151();
            playlistCollectionsButton.TextChanged += (s, e) => sizeCollectionAction3151();
            sizeCollectionAction3151();
            playlistCollectionChoice.AccessibleName = "Подборка или фильтр коллекции";
            toolTip1.SetToolTip(playlistCollectionsButton, "Создать, переименовать и изменить состав подборки");
            try
            {
                if (playlistLibrary != null)
                {
                    playlistWorkspace = new PlaylistWorkspace(playlistLibrary.DirectoryPath);
                    restoredPlaylistSession = playlistWorkspace.Snapshot.Session;
                    playlistSessionRevision = restoredPlaylistSession.Revision;
                    if (!string.IsNullOrEmpty(playlistWorkspace.Warning)) SetPlaylistStatus(playlistWorkspace.Warning, true);
                }
            }
            catch (Exception error) { SetPlaylistStatus("Подборки: " + error.Message, true); }
            RefreshCollectionChoices();
            playlistCollectionChoice.SelectedIndexChanged += async (s, e) =>
            {
                if (playlistCollectionsRefreshing || playlistWorkspace == null || isClosing || importBusy) return;
                string id = (playlistCollectionChoice.SelectedItem as PlaylistCollection)?.Id ?? "";
                string filter = id.StartsWith("@", StringComparison.Ordinal) ? id.Substring(1) : "all";
                var previous = playlistViewChangeTask;
                playlistViewChangeTask = ChangePlaylistViewAsync(previous, id.StartsWith("@", StringComparison.Ordinal) ? "" : id, filter);
                await playlistViewChangeTask;
            };
            playlistCollectionsButton.Click += (s, e) => playlistCollectionsMenu.Show(playlistCollectionsButton, new Point(0, playlistCollectionsButton.Height));
            playlistCollectionsMenu.Items.Add("Создать пустую подборку…", null, async (s, e) => await CreateCollectionAsync(false));
            playlistCollectionsMenu.Items.Add("Сохранить показанные песни как подборку…", null, async (s, e) => await CreateCollectionAsync(true));
            playlistCollectionsMenu.Items.Add("Переименовать подборку…", null, async (s, e) => await RenameCollectionAsync());
            playlistCollectionsMenu.Items.Add("Удалить подборку…", null, async (s, e) => await DeleteCollectionAsync());
            playlistCollectionsMenu.Items.Add(new ToolStripSeparator());
            playlistCollectionsMenu.Items.Add("Добавить выбранные в подборку…", null, async (s, e) => await ChooseCollectionMembershipAsync(false));
            playlistCollectionsMenu.Items.Add("Добавить показанные песни в подборку…", null, async (s, e) => await ChooseCollectionMembershipAsync(true));
            playlistCollectionsMenu.Items.Add("Убрать выбранные из этой подборки", null, async (s, e) => await RemoveCollectionMembershipAsync());
            playlistCollectionsMenu.Items.Add(new ToolStripSeparator());
            playlistCollectionsMenu.Items.Add("Экспортировать показанные композиции…", null, async (s, e) => await ExportLibraryBundleAsync(false));
            playlistCollectionsMenu.Items.Add("Резервная копия всей библиотеки…", null, async (s, e) => await ExportLibraryBundleAsync(true));
            playlistCollectionsMenu.Items.Add("Импортировать библиотеку из ZIP…", null, async (s, e) => await ImportLibraryBundleAsync());
            playlistImportReport311 = new ToolStripMenuItem("Последний отчёт импорта…");
            playlistImportReport311.Click += async (s, e) => await ShowLibraryImportReport311Async();
            playlistCollectionsMenu.Items.Add(playlistImportReport311);
            playlistCollectionsMenu.Opening += (s, e) =>
            {
                bool ready = playlistWorkspace != null && !IsDocumentBusy() && !playlistQueryPending311, named = !string.IsNullOrEmpty(ActiveCollectionId);
                foreach (ToolStripItem item in playlistCollectionsMenu.Items) item.Enabled = ready;
                playlistCollectionsMenu.Items[2].Enabled = playlistCollectionsMenu.Items[3].Enabled = ready && named;
                playlistCollectionsMenu.Items[5].Enabled = ready && SelectedPlaylistEntry != null;
                playlistCollectionsMenu.Items[7].Enabled = ready && named && SelectedPlaylistEntry != null;
                playlistImportReport311.Enabled = ready && lastLibraryImport311 != null;
            };
            playlistSessionTimer.Tick += async (s, e) =>
            {
                playlistSessionTimer.Stop();
                if (playlistWorkspace == null || isClosing) return;
                var snapshot = CapturePlaylistSession();
                playlistSessionSaveTask = SavePlaylistSessionAsync(snapshot);
                await playlistSessionSaveTask;
            };
            playlistSearch.TextChanged += (s, e) => QueuePlaylistSessionSave();
            playlistSort.SelectedIndexChanged += (s, e) => QueuePlaylistSessionSave();
            PlaylistSongsListBox.SelectedIndexChanged += (s, e) => QueuePlaylistSessionSave();
            PlaylistSongsListBox.MouseWheel += (s, e) => QueuePlaylistSessionSave();
            return row;
        }
        private string ActiveCollectionId { get { return playlistWorkspace?.ActiveCollectionId ?? ""; } }
        private void InitializeCollectionActions()
        {
            playlistActionsMenu.Items.Add(new ToolStripSeparator());
            playlistQueueNextItem = new ToolStripMenuItem("Играть следующей");
            playlistQueueNextItem.Click += async (s, e) => await QueueSelectedSongAsync();
            playlistQueueLastItem = new ToolStripMenuItem("Добавить в конец очереди");
            playlistQueueLastItem.Click += async (s, e) => await ChangeSelectedQueueTailAsync(false);
            playlistQueueRemoveItem = new ToolStripMenuItem("Убрать из очереди");
            playlistQueueRemoveItem.Click += async (s, e) => await ChangeSelectedQueueTailAsync(true);
            playlistQueueViewItem = new ToolStripMenuItem("Очередь и длительность…");
            playlistQueueViewItem.Click += async (s, e) => await ShowPlaylistQueueAsync();
            playlistRestoreSessionItem = new ToolStripMenuItem("Восстановить открытую песню и позицию");
            playlistRestoreSessionItem.Click += async (s, e) => await RestorePlaylistSessionAsync();
            playlistActionsMenu.Items.Add(playlistQueueNextItem); playlistActionsMenu.Items.Add(playlistQueueLastItem);
            playlistActionsMenu.Items.Add(playlistQueueRemoveItem); playlistActionsMenu.Items.Add(playlistQueueViewItem);
            playlistActionsMenu.Items.Add(playlistRestoreSessionItem);
            playlistActionsMenu.Items.Add("Найти одинаковые клавиатурные партии…", null, async (s, e) => await FindPlaylistDuplicatesAsync());
            if (restoredPlaylistSession != null)
            {
                playlistSessionRestoring = true;
                try { playlistSearch.Text = restoredPlaylistSession.Search; playlistSort.SelectedIndex = restoredPlaylistSession.Sort; }
                finally { playlistSessionRestoring = false; }
            }
        }
        private async Task ExportLibraryBundleAsync(bool all)
        {
            if (IsDocumentBusy() || !EnsurePlaylistLibrary()) return;
            var entries = all ? playlistLibrary.Entries : VisiblePlaylistEntries();
            if (entries.Length == 0) { SetPlaylistStatus("Нет композиций для экспорта.", false); return; }
            using (var dialog = new SaveFileDialog { InitialDirectory = StudioExportLocation3174.DefaultDirectory, Filter = "Переносимая библиотека Pianino (*.pianino.zip)|*.pianino.zip",
                FileName = "Pianino_library_" + DateTime.Now.ToString("yyyyMMdd") + ".pianino.zip", AddExtension = true,
                Title = all ? "Резервная копия всей библиотеки" : "Экспорт показанных композиций" })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string destination = dialog.FileName;
                await RunReadOnlyOperationAsync(async token =>
                {
                    SetPlaylistStatus("Собираю архив: музыка, названия, обложки, теги, подборки и доступные оригиналы MIDI…", false);
                    await LibraryBundleService.ExportAsync(destination, playlistLibrary, playlistWorkspace, entries, MetadataService,
                        PlaylistMetadataRequest, token);
                    SetPlaylistStatus("Библиотека сохранена: " + entries.Length + " композиций · " + destination, false);
                }, SetPlaylistStatus);
            }
        }
        private async Task ImportLibraryBundleAsync()
        {
            if (IsDocumentBusy() || !EnsurePlaylistLibrary()) return;
            using (var dialog = new OpenFileDialog { Filter = "Библиотека Pianino (*.pianino.zip;*.zip)|*.pianino.zip;*.zip",
                Title = "Импорт библиотеки — существующая музыка и ручные правки сохранятся" })
            {
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                string archive = dialog.FileName;
                var previousReport = lastLibraryImport311;
                await RunReadOnlyOperationAsync(async token =>
                {
                    SetPlaylistStatus("Проверяю архив библиотеки и целостность композиций…", false);
                    var result = await LibraryBundleService.ImportAsync(archive, playlistLibrary, playlistWorkspace, MetadataService,
                        PlaylistMetadataRequest, token);
                    lastLibraryImport311 = result; lastLibraryImportRetryError311 = null;
                    RefreshCollectionChoices(); RefreshPlaylistSongsList();
                    SetPlaylistStatus("Библиотека импортирована. Добавлено: " + result.Added + "; уже было: " + result.Existing
                        + "; новых подборок: " + result.Collections + ". Существующие ручные правки сохранены."
                        + (result.MetadataWarnings > 0 ? " Не удалось перенести сведения у " + result.MetadataWarnings + " композиций; музыку удалось сохранить." : "")
                        + (string.IsNullOrEmpty(result.CollectionWarning) ? "" : " Подборки: " + result.CollectionWarning),
                        result.MetadataWarnings > 0 || !string.IsNullOrEmpty(result.CollectionWarning));
                }, SetPlaylistStatus);
                if (lastLibraryImport311 != previousReport && !isClosing && !IsDisposed)
                    await ShowLibraryImportReport311Async();
            }
        }

        private async Task ChangePlaylistViewAsync(Task previous, string id, string filter)
        {
            try
            {
                await previous;
                if (isClosing) return;
                await Task.Run(() => playlistWorkspace.SelectView(id, filter));
                if (!isClosing && !IsDisposed) { RefreshPlaylistSongsList(); QueuePlaylistSessionSave(); }
            }
            catch (Exception error) { if (!isClosing) SetPlaylistStatus("Не удалось переключить подборку: " + error.Message, true); }
        }
        private void RestoreCollectionSelection()
        {
            if (restoredPlaylistSession == null) return;
            playlistSessionRestoring = true;
            try
            {
                SelectPlaylistId(restoredPlaylistSession.SelectedId);
                if (playlistQueryPending311)
                    playlistViewSelection311 = new PlaylistViewSelection311 { Ids = new HashSet<string>(new[] { restoredPlaylistSession.SelectedId }, StringComparer.Ordinal),
                        TopIndex = Math.Max(0, restoredPlaylistSession.TopIndex) };
                if (PlaylistSongsListBox.Items.Count > 0) PlaylistSongsListBox.TopIndex = Math.Min(restoredPlaylistSession.TopIndex, PlaylistSongsListBox.Items.Count - 1);
            }
            finally { playlistSessionRestoring = false; }
        }
        private void RefreshCollectionChoices()
        {
            if (playlistCollectionChoice.IsDisposed) return;
            var state = playlistWorkspace?.Snapshot;
            playlistCollectionsRefreshing = true;
            try
            {
                playlistCollectionChoice.Items.Clear();
                playlistCollectionChoice.Items.Add(new PlaylistCollection { Id = "", Name = "Вся коллекция" });
                playlistCollectionChoice.Items.Add(new PlaylistCollection { Id = "@favourite", Name = "★ Избранное" });
                playlistCollectionChoice.Items.Add(new PlaylistCollection { Id = "@recent", Name = "Недавно добавленные" });
                playlistCollectionChoice.Items.Add(new PlaylistCollection { Id = "@unchecked", Name = "Нужна проверка в игре" });
                playlistCollectionChoice.Items.Add(new PlaylistCollection { Id = "@nocover", Name = "Без обложки" });
                if (state != null) foreach (var item in state.Collections) playlistCollectionChoice.Items.Add(item);
                int selected = 0;
                for (int i = 1; i < playlistCollectionChoice.Items.Count; i++)
                    if (state != null && ((PlaylistCollection)playlistCollectionChoice.Items[i]).Id ==
                        (string.IsNullOrEmpty(state.ActiveCollectionId) && state.SmartFilter != null && state.SmartFilter != "all" ? "@" + state.SmartFilter : state.ActiveCollectionId)) selected = i;
                playlistCollectionChoice.SelectedIndex = selected;
                playlistCollectionChoice.Enabled = playlistWorkspace != null && !isClosing && !importBusy;
                playlistCollectionsButton.Enabled = playlistWorkspace != null && !IsDocumentBusy() && !playlistQueryPending311;
            }
            finally { playlistCollectionsRefreshing = false; }
        }
        private PlaylistEntry[] CollectionEntries()
        {
            if (playlistLibrary == null) return new PlaylistEntry[0];
            var all = playlistLibrary.Entries;
            IEnumerable<PlaylistEntry> result = all;
            if (playlistWorkspace != null && !string.IsNullOrEmpty(ActiveCollectionId))
            {
                var byId = all.ToDictionary(e => e.Id);
                result = playlistWorkspace.ResolveEntries(all).Where(byId.ContainsKey).Select(id => byId[id]);
            }
            string filter = playlistWorkspace?.Snapshot.SmartFilter ?? "all";
            if (filter == "favourite") result = result.Where(e => e.IsFavourite);
            else if (filter == "recent") result = result.OrderByDescending(e => e.AddedUtc).Take(50);
            else if (filter == "unchecked") result = result.Where(e => !e.VerifiedInGame);
            else if (filter == "nocover") result = result.Where(e => !e.HasCover);
            return result.ToArray();
        }
        private async Task<bool> MutateCollectionAsync(Action mutation)
        {
            if (playlistWorkspace == null || IsDocumentBusy()) return false;
            bool result = await MutatePlaylistAsync(mutation);
            RefreshCollectionChoices(); QueuePlaylistSessionSave(); return result;
        }
        private static string RequestCollectionName(IWin32Window owner, string title, string value)
        {
            using (var form = new Form { Text = title, StartPosition = FormStartPosition.CenterParent, MinimumSize = new Size(430, 170), Size = new Size(460, 180),
                AutoScaleMode = AutoScaleMode.Dpi, AutoScaleDimensions = new SizeF(96, 96), MaximizeBox = false, MinimizeBox = false })
            {
                var grid = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(14), ColumnCount = 2, RowCount = 2 };
                grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50)); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
                grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 40));
                var text = new DarkUI.Controls.DarkTextBox { Text = value ?? "", MaxLength = 100, Dock = DockStyle.Fill, AccessibleName = "Название подборки" };
                var ok = new StudioButton { Text = "Сохранить", DialogResult = DialogResult.OK, Dock = DockStyle.Fill };
                var cancel = new StudioButton { Text = "Отмена", DialogResult = DialogResult.Cancel, Dock = DockStyle.Fill };
                grid.Controls.Add(text, 0, 0); grid.SetColumnSpan(text, 2); grid.Controls.Add(ok, 0, 1); grid.Controls.Add(cancel, 1, 1);
                form.Controls.Add(grid); form.AcceptButton = ok; form.CancelButton = cancel; StudioTheme.Apply(form);
                ArrangeCollectionDialog3151(form, grid, text, ok, cancel);
                return form.ShowDialog(owner) == DialogResult.OK && !string.IsNullOrWhiteSpace(text.Text) ? text.Text.Trim() : null;
            }
        }
        private async Task CreateCollectionAsync(bool includeVisible)
        {
            if (playlistWorkspace == null || IsDocumentBusy()) return;
            string name = RequestCollectionName(this, "Новая подборка", ""); if (name == null) return;
            string[] ids = includeVisible ? VisiblePlaylistEntries().Select(e => e.Id).ToArray() : new string[0];
            if (await MutateCollectionAsync(() => playlistWorkspace.Create(name, ids))) SetPlaylistStatus("Подборка «" + name + "» сохранена. Композиций: " + ids.Length + ".", false);
        }
        private async Task RenameCollectionAsync()
        {
            var item = playlistWorkspace?.Snapshot.Collections.FirstOrDefault(c => c.Id == ActiveCollectionId);
            if (item == null || IsDocumentBusy()) return;
            string name = RequestCollectionName(this, "Название подборки", item.Name); if (name != null) await MutateCollectionAsync(() => playlistWorkspace.Rename(item.Id, name));
        }
        private async Task DeleteCollectionAsync()
        {
            string id = ActiveCollectionId; if (string.IsNullOrEmpty(id) || IsDocumentBusy()) return;
            if (MessageBox.Show(this, "Удалить эту подборку? Все композиции останутся во всей коллекции.", "Подборки", MessageBoxButtons.YesNo, MessageBoxIcon.Question) == DialogResult.Yes)
                await MutateCollectionAsync(() => playlistWorkspace.Delete(id));
        }
        private async Task ChooseCollectionMembershipAsync(bool allVisible)
        {
            if (playlistWorkspace == null || IsDocumentBusy() || playlistQueryPending311) return;
            var collections = playlistWorkspace.Snapshot.Collections;
            string[] ids = allVisible ? VisiblePlaylistEntries().Select(e => e.Id).ToArray()
                : SelectedPlaylistEntries39().Select(e => e.Id).ToArray();
            if (ids.Length == 0) return;
            if (collections.Count == 0) { SetPlaylistStatus("Сначала создайте подборку через «Подборки». Затем добавьте в неё выбранные песни.", false); return; }
            using (var form = new Form { Text = "Добавить в подборку", StartPosition = FormStartPosition.CenterParent, MinimumSize = new Size(430, 170), Size = new Size(460, 180),
                AutoScaleMode = AutoScaleMode.Dpi, AutoScaleDimensions = new SizeF(96, 96), MaximizeBox = false, MinimizeBox = false })
            {
                var grid = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(14), ColumnCount = 2, RowCount = 2 };
                grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50)); grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 50));
                grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 40));
                var choice = new StudioComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Dock = DockStyle.Fill };
                choice.Items.AddRange(collections.Cast<object>().ToArray()); choice.SelectedIndex = 0;
                var ok = new StudioButton { Text = "Добавить", DialogResult = DialogResult.OK, Dock = DockStyle.Fill };
                var cancel = new StudioButton { Text = "Отмена", DialogResult = DialogResult.Cancel, Dock = DockStyle.Fill };
                grid.Controls.Add(choice, 0, 0); grid.SetColumnSpan(choice, 2); grid.Controls.Add(ok, 0, 1); grid.Controls.Add(cancel, 1, 1);
                form.Controls.Add(grid); form.AcceptButton = ok; form.CancelButton = cancel; StudioTheme.Apply(form);
                ArrangeCollectionDialog3151(form, grid, choice, ok, cancel);
                if (form.ShowDialog(this) == DialogResult.OK)
                {
                    string id = ((PlaylistCollection)choice.SelectedItem).Id;
                    if (await MutateCollectionAsync(() => playlistWorkspace.Add(id, ids))) SetPlaylistStatus("Добавлено в подборку: " + ids.Length + ".", false);
                }
            }
        }

        private static void ArrangeCollectionDialog3151(Form form, TableLayoutPanel grid, Control input, params Button[] actions)
        {
            bool arranging = false, ready = false;
            Action arrange = () =>
            {
                if (!ready || arranging || form.IsDisposed) return;
                arranging = true;
                try
                {
                    float scale = StudioTheme.DpiScale(form);
                    Func<int, int> px = value => Math.Max(1, StudioVisuals312.Scale(value, scale));
                    grid.Padding = new Padding(px(14));
                    int width = Math.Max(1, (grid.ClientSize.Width - grid.Padding.Horizontal) / actions.Length);
                    int actionHeight = actions.Max(button => button.GetPreferredSize(
                        new Size(Math.Max(1, width - button.Margin.Horizontal), 0)).Height + button.Margin.Vertical);
                    grid.RowStyles[1].Height = actionHeight;
                    int inputHeight = Math.Max(px(36), input.PreferredSize.Height + input.Margin.Vertical);
                    int minimumHeight = grid.Padding.Vertical + inputHeight + actionHeight + form.Height - form.ClientSize.Height;
                    form.MinimumSize = new Size(Math.Max(form.MinimumSize.Width, px(430)), Math.Max(px(170), minimumHeight));
                }
                finally { arranging = false; }
            };
            // Let WinForms apply the initial monitor DPI once before assigning
            // measured pixel sizes; Load still precedes the first visible frame.
            form.Load += (s, e) => { ready = true; arrange(); };
            grid.SizeChanged += (s, e) => arrange();
            foreach (Button button in actions)
            {
                button.FontChanged += (s, e) => arrange();
                button.TextChanged += (s, e) => arrange();
            }
        }
        private async Task RemoveCollectionMembershipAsync()
        {
            string id = ActiveCollectionId; string[] selected = SelectedPlaylistEntries39().Select(e => e.Id).ToArray();
            string name = playlistWorkspace?.Snapshot.Collections.FirstOrDefault(c => c.Id == id)?.Name;
            PlaylistRemovalReceipt3130 receipt = null;
            if (!string.IsNullOrEmpty(id) && selected.Length > 0
                && await MutateCollectionAsync(() => receipt = playlistWorkspace.RemoveWithUndo3130(id, selected)) && receipt != null)
            {
                ShowPlaylistRemovalNotice3130(receipt, name);
                SetPlaylistStatus("Убрано из подборки: " + receipt.Count + ". Доступна отмена удаления.", false);
            }
        }
        private async Task AddToActiveCollectionAsync(string entryId, CancellationToken token)
        {
            string id = ActiveCollectionId;
            if (playlistWorkspace != null && !string.IsNullOrEmpty(id))
                await Task.Run(() => { token.ThrowIfCancellationRequested(); playlistWorkspace.Add(id, new[] { entryId }); }, token);
        }
        private async Task QueueSelectedSongAsync()
        {
            var entries = SelectedPlaylistEntries39();
            if (entries.Length == 0 || playlistWorkspace == null || isClosing || playlistQueryPending311 || IsDocumentBusy() && !isPlaylistPlaying) return;
            string[] ids = entries.Select(entry => entry.Id).ToArray();
            await CommitPlaylistQueueMutation3140Async((workspace, token) => workspace.QueueNextBatch3140(ids, token),
                order => order.QueueNextBatch3140(ids), entries.Length == 1 ? "Следующая в очереди: " + entries[0].Title + "."
                    : "Добавлено следующими: " + entries.Length + ". Порядок выбранных композиций сохранён.");
        }
        private async Task ChangeSelectedQueueTailAsync(bool remove)
        {
            var entries = SelectedPlaylistEntries39();
            if (entries.Length == 0 || playlistWorkspace == null || isClosing || playlistQueryPending311 || IsDocumentBusy() && !isPlaylistPlaying) return;
            var ids = entries.Select(entry => entry.Id).ToArray();
            await CommitPlaylistQueueMutation3140Async((workspace, token) => workspace.ChangeQueued(ids, remove, token),
                order => { foreach (string id in ids) if (remove) order.RemoveRemaining(id); else order.QueueLast(id); },
                (remove ? "Убрано из очереди: " : "Добавлено в конец очереди: ") + entries.Length + ".");
        }
        private static string QueueDurationText(IEnumerable<PlaylistEntry> values)
        {
            var entries = values.ToArray(); int unknown = entries.Count(e => !e.HasMetadata);
            var time = TimeSpan.FromMilliseconds(entries.Where(e => e.HasMetadata).Sum(e => e.DurationMs));
            return "Композиций: " + entries.Length + " · " + (unknown > 0 ? "не менее " : "")
                + ((int)time.TotalHours).ToString("00") + ":" + time.Minutes.ToString("00") + ":" + time.Seconds.ToString("00")
                + (unknown > 0 ? " · длительность " + unknown + " ещё не определена" : "") + ". Повторы не включены.";
        }
        private void QueuePlaylistSessionSave()
        {
            if (!playlistControlsReady || playlistSessionRestoring || playlistRefreshing || playlistQueryPending311 || playlistWorkspace == null || isClosing) return;
            playlistSessionTimer.Stop(); playlistSessionTimer.Start();
        }
        private PlaylistSessionState CapturePlaylistSession()
        {
            var previous = LatestPlaylistSession3130();
            string opened = playlistLibrary?.FindPath(currentPlaylistEntryPath)?.Id ?? "";
            double position = PlaylistPositionProvider == null ? 0 : PlaylistPositionProvider();
            if (string.IsNullOrEmpty(opened))
            {
                if (previous != null) { opened = previous.OpenedId; position = previous.PositionMs; }
            }
            if (double.IsNaN(position) || double.IsInfinity(position)) position = 0;
            // A timer or shutdown flush can run between render chunks, or
            // after closing has cancelled that render without restoring native
            // rows. Persist the last complete visual selection in either case.
            var committedSelection = playlistViewSelection311;
            string selectedId = committedSelection == null ? SelectedPlaylistEntry?.Id
                : playlistCommittedView311.Entries.FirstOrDefault(entry => committedSelection.Ids.Contains(entry.Id))?.Id
                    ?? committedSelection.Ids.OrderBy(id => id, StringComparer.Ordinal).FirstOrDefault();
            int topIndex = committedSelection == null ? PlaylistSongsListBox.TopIndex : committedSelection.TopIndex;
            playlistSessionRevision = Math.Max(playlistSessionRevision, previous?.Revision ?? 0) + 1;
            var snapshot = new PlaylistSessionState { Revision = playlistSessionRevision, SelectedId = selectedId ?? "", OpenedId = opened,
                Search = playlistSearch.Text.Substring(0, Math.Min(512, playlistSearch.Text.Length)), Sort = Math.Max(0, playlistSort.SelectedIndex),
                TopIndex = Math.Max(0, topIndex), PositionMs = Math.Max(0, Math.Min(86400000, position)) };
            capturedPlaylistSession3130 = snapshot.Copy();
            return snapshot;
        }
        private async Task SavePlaylistSessionAsync(PlaylistSessionState snapshot)
        {
            try { await Task.Run(() => playlistWorkspace.SaveSession(snapshot)); }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetPlaylistStatus("Сессия не сохранена: " + error.Message, true); }
        }
        internal async Task FlushPlaylistSessionAsync()
        {
            playlistSessionTimer.Stop();
            if (playlistWorkspace == null || playlistSessionRestoring) return;
            await SavePlaylistSessionAsync(CapturePlaylistSession());
            await playlistSessionSaveTask;
        }
        private PlaylistSessionState LatestPlaylistSession3130()
        {
            return PlaylistSessionSnapshot3130.Latest(capturedPlaylistSession3130, playlistWorkspace?.SessionSnapshot3130, restoredPlaylistSession);
        }
        private Task RestorePlaylistSessionAsync() { return RestorePlaylistSessionAsync(LatestPlaylistSession3130()); }
        private async Task RestorePlaylistSessionAsync(PlaylistSessionState captured)
        {
            if (playlistWorkspace == null || playlistLibrary == null || IsDocumentBusy() || isClosing || captured == null) return;
            var saved = captured.Copy();
            var entry = playlistLibrary.Find(saved.OpenedId);
            if (entry == null) { SetPlaylistStatus("В сохранённой сессии нет доступной открытой композиции.", false); return; }
            await RunImportActionAsync(async token =>
            {
                await LoadPreparedSongFileAsync(playlistLibrary.ResolvePath(entry), token, true); token.ThrowIfCancellationRequested();
                AdoptPlaylistEntry(entry); PlaylistPositionRestorer?.Invoke(saved.PositionMs);
                RefreshPlaylistSongsList(); SelectPlaylistId(entry.Id);
                SetPlaylistStatus("Сессия восстановлена: " + entry.Title + ". Нажмите «Играть» для начала исполнения.", false);
            }, SetPlaylistStatus);
        }
        private async Task FindPlaylistDuplicatesAsync()
        {
            if (IsDocumentBusy() || playlistLibrary == null) return;
            string report = null;
            await RunReadOnlyOperationAsync(async token =>
            {
                SetPlaylistStatus("Сравниваю содержимое клавиатурных партий…", false);
                report = await Task.Run(() => PlaylistDuplicateAudit.BuildReport(playlistLibrary, token), token);
            }, SetPlaylistStatus);
            if (report == null || isClosing || IsDisposed) return;
            using (var form = new Form { Text = "Одинаковые клавиатурные партии", StartPosition = FormStartPosition.CenterParent, MinimumSize = new Size(560, 340), Size = new Size(700, 460) })
            {
                var text = new DarkUI.Controls.DarkTextBox { Multiline = true, ReadOnly = true, ScrollBars = ScrollBars.Both, Dock = DockStyle.Fill, Text = report };
                var close = new StudioButton { Text = "Закрыть", Dock = DockStyle.Bottom, Height = 38, DialogResult = DialogResult.OK };
                form.Controls.Add(text); form.Controls.Add(close); form.CancelButton = close; StudioTheme.Apply(form); form.ShowDialog(this);
            }
        }
        private void DisposeCollectionResources()
        { playlistSessionTimer.Stop(); playlistSessionTimer.Dispose(); playlistCollectionsMenu.Dispose(); }
    }
}
