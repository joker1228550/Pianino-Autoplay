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
        private CatalogDownloadQueue onlineDownloadQueue;
        private OnlineSequencerWebClient onlineQueueClient;
        private Button onlineQueueButton, onlineQueueAddButton;
        private Task onlineQueueInitialization, onlineQueueWorker;
        private Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>> onlineQueueImporter;
        private readonly System.Windows.Forms.Timer onlineQueueTimer = new System.Windows.Forms.Timer { Interval = 900 };
        private CancellationTokenSource onlineQueueJobCancellation;
        private string onlineQueueActiveId;
        private bool onlineQueuePaused;
        private Form onlineQueueWindow;
        private ListView onlineQueueRows;
        private Label onlineQueueSummary;

        private void InitializeOnlineDownloadQueue39(FlowLayoutPanel heading)
        {
            onlineQueueImporter = (uri, title, token) => OnlineSequencerImporter.ImportFromUrlAsync(uri.ToString(), title, onlineQueueClient,
                websiteSession.FetchHtmlAsync, websiteSession.DownloadSequenceAsync, token);
            onlineQueueButton = CatalogButton("Загрузки", "OnlineDownloadQueue"); onlineQueueButton.Dock = DockStyle.None;
            // The queue contains at most 500 jobs. Reserve its counter width
            // before layout so status transitions do not move adjacent actions.
            ((StudioButton)onlineQueueButton).ReservedCaptions = new[] { "Загрузки · 500" };
            onlineQueueAddButton = CatalogButton("В очередь…", "OnlineEnqueueSelected"); onlineQueueAddButton.Dock = DockStyle.None;
            heading.Controls.Add(onlineQueueAddButton); heading.Controls.Add(onlineQueueButton);
            SizeCatalogCompactButton39(onlineQueueButton);
            onlineQueueButton.Click += async (s, e) => { await EnsureOnlineQueueAsync(); ShowOnlineQueueWindow(); };
            onlineQueueAddButton.Click += async (s, e) => await EnqueueOnlineSelectionAsync();
            onlineQueueTimer.Tick += async (s, e) =>
            {
                if (catalogCacheCleanup311 || isClosing || onlineQueuePaused || IsAnythingPlaying() || onlineDownloadQueue == null
                    || onlineQueueWorker != null && !onlineQueueWorker.IsCompleted) return;
                onlineQueueWorker = RunOnlineQueueAsync(); await onlineQueueWorker;
            };
            Shown += async (s, e) => { await EnsureOnlineQueueAsync(); if (!isClosing) onlineQueueTimer.Start(); };
            Disposed += (s, e) =>
            {
                onlineQueueTimer.Stop(); onlineQueueTimer.Dispose(); onlineQueueJobCancellation?.Cancel();
                onlineQueueClient?.Dispose(); onlineQueueWindow?.Dispose();
            };
        }

        private Task EnsureOnlineQueueAsync()
        { return onlineQueueInitialization ?? (onlineQueueInitialization = InitializeOnlineQueueStoreAsync()); }
        private async Task InitializeOnlineQueueStoreAsync()
        {
            try
            {
                string profile = WorkspaceStorage.Current.Playlist;
                var queue = await Task.Run(() => new CatalogDownloadQueue(profile));
                if (isClosing || IsDisposed) return;
                onlineDownloadQueue = queue; onlineQueueClient = new OnlineSequencerWebClient(timeout: TimeSpan.FromSeconds(12));
                if (!string.IsNullOrWhiteSpace(queue.Warning)) SetOnlineStatus(queue.Warning, true);
                RefreshOnlineQueueDisplay(); onlineQueueTimer.Start();
            }
            catch (Exception error) { if (!isClosing) SetOnlineStatus("Очередь загрузок недоступна: " + error.Message, true); }
        }

        private async Task EnqueueOnlineSelectionAsync()
        {
            var selected = onlineSongs.SelectedItems.Cast<ListViewItem>().Select(row => row.Tag as OnlineSequencerCatalogItem).Where(song => song != null).ToArray();
            if (selected.Length == 0) { SetOnlineStatus("Выберите одну или несколько композиций (Ctrl / Shift).", false); return; }
            await EnsureOnlineQueueAsync();
            if (onlineDownloadQueue == null || !EnsurePlaylistLibrary()) return;
            string targetId = ActiveCollectionId, targetName = "Все композиции";
            using (var dialog = new Form { Text = "Загрузить в подборку", Width = 460, Height = 210, MinimumSize = new Size(420, 200), StartPosition = FormStartPosition.CenterParent,
                FormBorderStyle = FormBorderStyle.FixedDialog, MaximizeBox = false, MinimizeBox = false })
            {
                var grid = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(16), ColumnCount = 1, RowCount = 3 };
                grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                grid.RowStyles.Add(new RowStyle(SizeType.AutoSize)); grid.RowStyles.Add(new RowStyle(SizeType.AutoSize));
                var choice = new StudioComboBox { Name = "OnlineQueueTarget", Dock = DockStyle.Fill, DropDownStyle = ComboBoxStyle.DropDownList };
                var all = new PlaylistCollection { Id = "", Name = "Все композиции" }; choice.Items.Add(all);
                foreach (var collection in AvailablePlaylistCollections) choice.Items.Add(collection);
                choice.SelectedIndex = 0;
                for (int i = 0; i < choice.Items.Count; i++) if (((PlaylistCollection)choice.Items[i]).Id == targetId) choice.SelectedIndex = i;
                var accept = CatalogButton("Добавить " + selected.Length + " в очередь", "ConfirmOnlineQueue"); accept.DialogResult = DialogResult.OK;
                grid.Controls.Add(new Label { Text = "Композиции загрузятся в фоне. Текущая Студия сохраняется.", AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(3, 0, 3, 12) }, 0, 0);
                grid.Controls.Add(choice, 0, 1); grid.Controls.Add(accept, 0, 2); dialog.Controls.Add(grid); dialog.AcceptButton = accept;
                StudioTheme.Apply(dialog); StudioTheme.Primary(accept);
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                var chosenCollection = (PlaylistCollection)choice.SelectedItem; targetId = chosenCollection.Id; targetName = chosenCollection.Name;
            }
            try
            {
                int count = await Task.Run(() => onlineDownloadQueue.Enqueue(selected, targetId, targetName, lifetimeCancellation.Token), lifetimeCancellation.Token);
                if (isClosing) return;
                onlineQueuePaused = false; RefreshOnlineQueueDisplay(); onlineQueueTimer.Start();
                SetOnlineStatus("В очередь добавлено: " + count + ". Подборка: " + targetName + ". Студия остаётся открытой.", false);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing) SetOnlineStatus("Очередь: " + error.Message, true); }
        }

        private async Task RunOnlineQueueAsync()
        {
            if (catalogCacheCleanup311 || onlineDownloadQueue == null || onlineQueuePaused || isClosing || IsAnythingPlaying()) return;
            CatalogDownloadJob job = null;
            try
            {
                job = await Task.Run(() => onlineDownloadQueue.TryStartNext(lifetimeCancellation.Token), lifetimeCancellation.Token);
                if (job == null || isClosing) return;
                onlineQueueActiveId = job.Id;
                var cancel = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token); onlineQueueJobCancellation = cancel;
                try
                {
                    RefreshOnlineQueueDisplay();
                    if (!EnsurePlaylistLibrary()) throw new InvalidOperationException("Плейлист недоступен: " + playlistLibraryFailure);
                    if (!string.IsNullOrEmpty(job.CollectionId) && !AvailablePlaylistCollections.Any(collection => collection.Id == job.CollectionId))
                        throw new InvalidOperationException("Подборка назначения удалена. Создайте новое задание с другой подборкой.");
                    var uri = new Uri(job.Url); CancellationToken token = cancel.Token;
                    var result = onlineDiskCache == null ? null : await Task.Run(() => onlineDiskCache.TrySong(uri, token), token);
                    if (result == null) result = await ReadOwnedOnlineSongAsync(uri, token);
                    if (result == null) result = await onlineQueueImporter(uri, job.Title, token);
                    token.ThrowIfCancellationRequested();
                    var prepared = await Task.Run(() => PrepareOnlinePreview(result, token), token);
                    token.ThrowIfCancellationRequested();
                    var entry = await Task.Run(() => playlistLibrary.AddDocument(prepared.Document, result.Title ?? job.Title, job.Url, "Online Sequencer", null, token), token);
                    token.ThrowIfCancellationRequested();
                    await AddToCollectionAsync(entry.Id, job.CollectionId, token);
                    if (onlineDiskCache != null)
                    {
                        try { await Task.Run(() => onlineDiskCache.StoreSong(uri, result, token), token); }
                        catch (OperationCanceledException) { throw; }
                        catch (IOException) { /* The playlist already owns the complete song. */ }
                        catch (UnauthorizedAccessException) { }
                    }
                    await Task.Run(() => onlineDownloadQueue.Complete(job.Id, entry.Id, CancellationToken.None));
                    if (!isClosing) { onlineLocalUrls.Add(job.Url); RefreshPlaylistSongsList(); UpdateOnlineLocalState(); }
                }
                catch (OperationCanceledException)
                {
                    // Shutdown leaves an in-flight durable job recoverable. A
                    // user cancellation has already explicitly marked Canceled.
                    if (!isClosing && !lifetimeCancellation.IsCancellationRequested)
                        await Task.Run(() => onlineDownloadQueue.Fail(job.Id, "Загрузка прервана. Доступен повтор.", CancellationToken.None));
                }
                catch (Exception error) { await Task.Run(() => onlineDownloadQueue.Fail(job.Id, error.Message, CancellationToken.None)); }
                finally
                {
                    if (ReferenceEquals(onlineQueueJobCancellation, cancel)) onlineQueueJobCancellation = null;
                    cancel.Dispose(); onlineQueueActiveId = null;
                    if (!isClosing) { CompleteOnlineSiteRequest39(); RefreshOnlineQueueDisplay(); }
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                onlineQueuePaused = true;
                if (!isClosing) SetOnlineStatus("Очередь приостановлена: " + error.Message, true);
            }
        }

        private void ShowOnlineQueueWindow()
        {
            if (onlineDownloadQueue == null || isClosing) return;
            if (onlineQueueWindow != null && !onlineQueueWindow.IsDisposed) { onlineQueueWindow.Show(); onlineQueueWindow.Activate(); return; }
            onlineQueueWindow = new Form { Text = "Загрузки — Pianino Studio", Width = 850, Height = 470, MinimumSize = new Size(640, 360), StartPosition = FormStartPosition.CenterParent };
            var grid = new TableLayoutPanel { Dock = DockStyle.Fill, Padding = new Padding(12), ColumnCount = 1, RowCount = 3 };
            grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            onlineQueueSummary = new Label { Dock = DockStyle.Fill, AutoSize = true, Padding = new Padding(0, 0, 0, 10) };
            onlineQueueRows = new ListView { Name = "OnlineQueueRows", Dock = DockStyle.Fill, View = View.Details, FullRowSelect = true, MultiSelect = true, HideSelection = false, ShowItemToolTips = true };
            onlineQueueRows.Columns.Add("Композиция", 250); onlineQueueRows.Columns.Add("Подборка", 140); onlineQueueRows.Columns.Add("Состояние", 100); onlineQueueRows.Columns.Add("Подробности", 290);
            var actions = new FlowLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, WrapContents = true, Margin = Padding.Empty };
            Button retry = CatalogButton("Повторить выбранные", "OnlineQueueRetry"), cancel = CatalogButton("Отменить выбранные", "OnlineQueueCancel"),
                pause = CatalogButton("Пауза / продолжить", "OnlineQueuePause"), clear = CatalogButton("Очистить готовые", "OnlineQueueClear");
            foreach (var button in new[] { retry, cancel, pause, clear }) { button.Dock = DockStyle.None; actions.Controls.Add(button); }
            retry.Click += async (s, e) => await MutateOnlineQueueSelectionAsync(false);
            cancel.Click += async (s, e) => await MutateOnlineQueueSelectionAsync(true);
            pause.Click += (s, e) => { onlineQueuePaused = !onlineQueuePaused; RefreshOnlineQueueDisplay(); };
            clear.Click += async (s, e) =>
            {
                try { await Task.Run(() => onlineDownloadQueue.RemoveFinished(lifetimeCancellation.Token)); RefreshOnlineQueueDisplay(); }
                catch (Exception error) { if (!isClosing) SetOnlineStatus("Очередь: " + error.Message, true); }
            };
            grid.Controls.Add(onlineQueueSummary, 0, 0); grid.Controls.Add(onlineQueueRows, 0, 1); grid.Controls.Add(actions, 0, 2);
            onlineQueueWindow.Controls.Add(grid); StudioTheme.Apply(onlineQueueWindow);
            grid.SizeChanged += (s, e) => { actions.MaximumSize = new Size(Math.Max(300, grid.ClientSize.Width - 24), 0);
                int available = Math.Max(300, onlineQueueRows.ClientSize.Width - 24); onlineQueueRows.Columns[0].Width = (int)(available * .32);
                onlineQueueRows.Columns[1].Width = (int)(available * .20); onlineQueueRows.Columns[2].Width = 100;
                onlineQueueRows.Columns[3].Width = Math.Max(100, available - onlineQueueRows.Columns[0].Width - onlineQueueRows.Columns[1].Width - 100); };
            RefreshOnlineQueueDisplay(); onlineQueueWindow.Show(this);
        }

        private async Task MutateOnlineQueueSelectionAsync(bool cancel)
        {
            if (onlineQueueRows == null || onlineDownloadQueue == null) return;
            string[] ids = onlineQueueRows.SelectedItems.Cast<ListViewItem>().Select(row => (string)row.Tag).ToArray();
            try
            {
                if (cancel)
                {
                    await Task.Run(() => onlineDownloadQueue.Cancel(ids, lifetimeCancellation.Token));
                    if (ids.Contains(onlineQueueActiveId)) onlineQueueJobCancellation?.Cancel();
                }
                else { await Task.Run(() => onlineDownloadQueue.Retry(ids, lifetimeCancellation.Token)); onlineQueuePaused = false; }
                RefreshOnlineQueueDisplay();
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing) SetOnlineStatus("Очередь: " + error.Message, true); }
        }

        private void RefreshOnlineQueueDisplay()
        {
            if (isClosing || onlineDownloadQueue == null) return;
            var jobs = onlineDownloadQueue.Snapshot;
            int pending = jobs.Count(job => job.State == CatalogDownloadState.Waiting || job.State == CatalogDownloadState.Downloading);
            string caption = pending == 0 ? "Загрузки" : "Загрузки · " + pending;
            if (onlineQueueButton.Text != caption)
            {
                onlineQueueButton.Text = caption;
                SizeCatalogCompactButton39(onlineQueueButton);
            }
            if (onlineQueueRows == null || onlineQueueRows.IsDisposed) return;
            RefreshOnlineQueueRows39(onlineQueueRows, jobs);
            string summary = (onlineQueuePaused ? "Очередь приостановлена. " : "Фоновая очередь. ") + "Осталось: " + pending
                + " · Готово: " + jobs.Count(job => job.State == CatalogDownloadState.Complete) + " · Ошибки: " + jobs.Count(job => job.State == CatalogDownloadState.Failed)
                + "\nНезавершённые загрузки продолжаются после запуска. Во время игры новые задания ожидают.";
            if (onlineQueueSummary.Text != summary) onlineQueueSummary.Text = summary;
        }

        private static void RefreshOnlineQueueRows39(ListView list, CatalogDownloadJob[] jobs)
        {
            var rows = list.Items;
            bool structureChanged = rows.Count != jobs.Length;
            for (int i = 0; !structureChanged && i < jobs.Length; i++)
                structureChanged = !string.Equals((string)rows[i].Tag, jobs[i].Id, StringComparison.Ordinal);

            // State changes in place must not disturb identity, selection, focus or scroll.
            bool updating = false;
            void Begin()
            {
                if (updating) return;
                list.BeginUpdate();
                updating = true;
            }

            var top = structureChanged && list.IsHandleCreated && rows.Count > 0 ? list.TopItem : null;
            try
            {
                if (structureChanged)
                {
                    Begin();
                    var wanted = new HashSet<string>(jobs.Select(job => job.Id), StringComparer.Ordinal);
                    if (top != null)
                    {
                        string anchorId = CatalogQueueViewport39.FindSurvivingAnchor(
                            rows.Cast<ListViewItem>().Select(row => (string)row.Tag).ToArray(), top.Index, wanted);
                        top = rows.Cast<ListViewItem>().FirstOrDefault(row => string.Equals((string)row.Tag, anchorId, StringComparison.Ordinal));
                    }
                    var existing = new Dictionary<string, ListViewItem>(StringComparer.Ordinal);
                    for (int i = rows.Count - 1; i >= 0; i--)
                    {
                        var row = rows[i];
                        string id = (string)row.Tag;
                        if (!wanted.Contains(id)) rows.RemoveAt(i);
                        else existing.Add(id, row);
                    }
                    for (int i = 0; i < jobs.Length; i++)
                    {
                        var job = jobs[i];
                        if (!existing.TryGetValue(job.Id, out var row))
                        {
                            rows.Insert(i, new ListViewItem(new[] { "", "", "", "" }) { Tag = job.Id });
                        }
                        else if (row.Index != i)
                        {
                            // The store normally only appends/removes; tolerate a future reorder.
                            bool selected = row.Selected, focused = row.Focused;
                            rows.RemoveAt(row.Index);
                            rows.Insert(i, row);
                            row.Selected = selected;
                            if (focused) row.Focused = true;
                        }
                    }
                }
                for (int i = 0; i < jobs.Length; i++)
                {
                    var job = jobs[i];
                    var row = rows[i];
                    string state = job.State == CatalogDownloadState.Waiting ? "Ожидает" : job.State == CatalogDownloadState.Downloading ? "Загружается"
                        : job.State == CatalogDownloadState.Complete ? "Готово" : job.State == CatalogDownloadState.Canceled ? "Отменено" : "Ошибка";
                    bool UpdateCell(int column, string value)
                    {
                        value = value ?? "";
                        if (row.SubItems[column].Text == value) return false;
                        Begin();
                        row.SubItems[column].Text = value;
                        return true;
                    }
                    bool titleChanged = UpdateCell(0, job.Title);
                    UpdateCell(1, job.CollectionName);
                    UpdateCell(2, state);
                    bool messageChanged = UpdateCell(3, job.Message);
                    if (titleChanged || messageChanged || row.ToolTipText.Length == 0)
                    {
                        Begin();
                        row.ToolTipText = (job.Title ?? "") + "\n" + (job.Message ?? "");
                    }
                }
            }
            finally { if (updating) list.EndUpdate(); }
            if (top != null && rows.Count > 0)
            {
                if (top.ListView == list && list.TopItem != top) list.TopItem = top;
            }
        }
    }

    internal static class CatalogQueueViewport39
    {
        // Select from the old visual order, before removing any rows. Reusing
        // the old numeric index after deletion would skip surviving neighbours.
        internal static string FindSurvivingAnchor(string[] previousIds, int topIndex, ISet<string> retainedIds)
        {
            if (previousIds == null || retainedIds == null || topIndex < 0 || topIndex >= previousIds.Length) return null;
            for (int index = topIndex; index < previousIds.Length; index++)
                if (retainedIds.Contains(previousIds[index])) return previousIds[index];
            for (int index = topIndex - 1; index >= 0; index--)
                if (retainedIds.Contains(previousIds[index])) return previousIds[index];
            return null;
        }
    }
}
