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
        private TableLayoutPanel onlineCatalog39Layout, onlineNativeBody, onlineCard, onlinePager, onlineDetailsActions, onlineSearchRows39, onlineImportRows39;
        private Panel onlineViewHost, onlineSiteHost;
        private Button onlineNativeView, onlineSiteView, onlineLocalView, onlineDetailsToggle, onlineStatusDetails, onlineMetadataRefresh;
        private Button onlineCardPreviewButton, onlineImportToggle39, onlineTransportMenu39;
        private PictureBox onlineSelectedCover;
        private Label onlineSelectedTitle, onlineSelectedAuthor, onlineSelectedFacts, onlineSortScope39;
        private ImageList onlineRowImages;
        private int onlineViewMode, onlineDetailGeneration;
        private bool onlineDetailsExplicit, onlineChangingView, onlineChallengePending39;
        private bool? onlineDetailsOverride39;
        private string onlineFullStatus = "";
        private CancellationTokenSource onlineDetailCancellation, onlineSiteCancellation, onlineMetadataCancellation;
        private OnlineSequencerCatalogItem[] onlineNetworkRows = new OnlineSequencerCatalogItem[0];
        private OnlineSequencerCatalogQuery onlineNetworkQuery;
        private bool onlineNetworkHasMore;
        private int onlineNetworkFirstPage = 1;
        private CatalogViewState onlineNetworkPosition;
        private int[] onlineNetworkSelection = new int[0];

        private async Task RefreshOnlineDetailCardAsync(bool refresh)
        {
            if (onlineSelectedCover == null || isClosing) return;
            onlineDetailCancellation?.Cancel(); int generation = ++onlineDetailGeneration;
            var item = onlineSongs.SelectedItems.Count == 1 ? onlineSongs.SelectedItems[0].Tag as OnlineSequencerCatalogItem : null;
            SetOnlinePreviewTransportAvailability();
            onlineMetadataRefresh.Enabled = onlineSongs.SelectedItems.Count > 0;
            onlineSelectedTitle.Text = item?.Title ?? (onlineSongs.SelectedItems.Count > 1 ? "Выбрано: " + onlineSongs.SelectedItems.Count : "Выберите композицию");
            onlineSelectedAuthor.Text = item == null ? "" : "Автор: " + item.Author;
            toolTip1.SetToolTip(onlineSelectedAuthor, onlineSelectedAuthor.Text);
            onlineSelectedFacts.Text = item == null ? "Поиск и прослушивание — без изменения Студии." : "Длительность " + (item.HasDuration ? item.Duration : "—")
                + "\nНоты " + (item.HasNotes ? item.Notes.ToString("N0") : "—") + " · Прослушивания " + (item.HasPlays ? item.Plays.ToString("N0") : "—");
            var previous = onlineSelectedCover.Image; onlineSelectedCover.Image = null; previous?.Dispose(); onlineSelectedCover.Invalidate();
            if (item == null) return;
            toolTip1.SetToolTip(onlineSelectedTitle, item.Title);
            var source = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token); onlineDetailCancellation = source;
            try
            {
                var request = OnlineMetadataRequest(item);
                var cached = await MetadataService.ReadAsync(request, source.Token);
                if (generation != onlineDetailGeneration || isClosing || IsDisposed) return;
                ApplyOnlineMetadataCard(item, cached);
                var metadata = await MetadataService.GetAsync(request, source.Token, refresh);
                if (generation != onlineDetailGeneration || isClosing || IsDisposed) return;
                ApplyOnlineMetadataCard(item, metadata);
                await SynchronizeMetadata39Async(request, metadata, source.Token);
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (generation == onlineDetailGeneration && !isClosing) toolTip1.SetToolTip(onlineSelectedCover, "Обложка недоступна: " + error.Message); }
            finally { if (ReferenceEquals(onlineDetailCancellation, source)) onlineDetailCancellation = null; source.Dispose(); }
        }

        private void ApplyOnlineMetadataCard(OnlineSequencerCatalogItem item, SongMetadataRecord metadata)
        {
            if (metadata == null) return;
            if (!string.IsNullOrWhiteSpace(metadata.Title))
            {
                item.Title = metadata.Title; onlineSelectedTitle.Text = metadata.Title; toolTip1.SetToolTip(onlineSelectedTitle, metadata.Title);
                foreach (ListViewItem row in onlineSongs.Items) if (ReferenceEquals(row.Tag, item)) { row.Text = metadata.Title; break; }
                if (!IsOnlinePreviewActive) onlinePreviewTitle.Text = metadata.Title;
            }
            if (metadata.CoverBytes == null || metadata.CoverBytes.Length == 0)
            { var old = onlineSelectedCover.Image; onlineSelectedCover.Image = null; old?.Dispose(); onlineSelectedCover.Invalidate(); return; }
            using (var stream = new MemoryStream(metadata.CoverBytes))
            using (var loaded = Image.FromStream(stream))
            {
                var image = new Bitmap(loaded); var old = onlineSelectedCover.Image; onlineSelectedCover.Image = image; old?.Dispose();
            }
        }

        private static SongMetadataRequest OnlineMetadataRequest(OnlineSequencerCatalogItem item)
        { return new SongMetadataRequest { Source = item.Url, Title = item.Title, CoverUrl = item.CoverUrl }; }

        private async void OnlineMetadataChanged39(string identity)
        {
            if (isClosing || IsDisposed) return;
            try
            {
                var rows = onlineSongs.Items.Cast<ListViewItem>().Where(row => row.Tag is OnlineSequencerCatalogItem
                    && OnlineMetadataRequest((OnlineSequencerCatalogItem)row.Tag).Identity == identity).ToArray();
                if (rows.Length == 0) return;
                var metadata = await MetadataService.ReadAsync(OnlineMetadataRequest((OnlineSequencerCatalogItem)rows[0].Tag), lifetimeCancellation.Token);
                if (metadata == null || isClosing || IsDisposed) return;
                foreach (var row in rows)
                {
                    if (row.ListView != onlineSongs) continue;
                    var item = (OnlineSequencerCatalogItem)row.Tag; item.Title = metadata.Title; row.Text = metadata.Title;
                    row.ToolTipText = item.Title + " — " + item.Author;
                    if (row.Selected && onlineSongs.SelectedItems.Count == 1) ApplyOnlineMetadataCard(item, metadata);
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (!isClosing) System.Diagnostics.Trace.TraceWarning("Catalog metadata: " + error.Message); }
        }

        private async Task RefreshOnlineMetadataSelectionAsync()
        {
            var items = onlineSongs.SelectedItems.Cast<ListViewItem>().Select(row => row.Tag as OnlineSequencerCatalogItem).Where(x => x != null).ToArray();
            if (items.Length == 0 || onlineMetadataCancellation != null) return;
            var cancel = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token); onlineMetadataCancellation = cancel;
            int completed = 0;
            SetOnlineBusy(false);
            try
            {
            foreach (var item in items)
            {
                if (isClosing || lifetimeCancellation.IsCancellationRequested) return;
                try
                {
                    var request = OnlineMetadataRequest(item);
                    var metadata = await MetadataService.GetAsync(request, cancel.Token, true);
                    if (isClosing) return;
                    if (metadata != null && !string.IsNullOrWhiteSpace(metadata.Title)) { item.Title = metadata.Title;
                        foreach (ListViewItem row in onlineSongs.Items) if (ReferenceEquals(row.Tag, item)) row.Text = item.Title; }
                    await SynchronizeMetadata39Async(request, metadata, cancel.Token); completed++;
                    SetOnlineStatus("Обновляю сведения: " + completed + " из " + items.Length + ".", false);
                }
                catch (OperationCanceledException) { return; }
                catch (Exception error) { SetOnlineStatus("Сведения: " + error.Message, true); }
            }
            await RefreshOnlineDetailCardAsync(false);
            SetOnlineStatus("Сведения обновлены: " + completed + " из " + items.Length + ".", false);
            }
            finally { if (ReferenceEquals(onlineMetadataCancellation, cancel)) onlineMetadataCancellation = null; cancel.Dispose(); if (!isClosing) SetOnlineBusy(false); }
        }

        private void ShowOnlineStatusDetails()
        {
            using (var form = CreateOnlineStatusDetails39()) form.ShowDialog(this);
        }

        private Form CreateOnlineStatusDetails39()
        {
            var form = new Form { Text = "Каталог MIDI — подробности", Width = 680, Height = 360,
                MinimumSize = new Size(440, 260), StartPosition = FormStartPosition.CenterParent, Padding = new Padding(12) };
            var message = new TextBox { Name = "OnlineCompleteStatus", Text = onlineFullStatus, ReadOnly = true,
                Multiline = true, ScrollBars = ScrollBars.Vertical, Dock = DockStyle.Fill };
            var close = new StudioButton { Text = "Закрыть", Dock = DockStyle.Bottom, Height = StudioTheme.ButtonHeight,
                DialogResult = DialogResult.OK };
            form.Controls.Add(message); form.Controls.Add(close); form.AcceptButton = form.CancelButton = close;
            StudioTheme.Apply(form); message.Font = StudioTheme.BodyFont;
            return form;
        }

        private void HandleOnlineSiteRequest39()
        {
            if (isClosing || IsDisposed) return;
            if (onlineSiteCancellation == null) onlineChallengePending39 = true;
            if (tabControl1.SelectedTab == MidiFilesTabPage) ShowOnlineSiteSurface();
            SetOnlineStatus(onlineSiteCancellation != null
                ? "Встроенный сайт. Выберите композицию и нажмите «Открыть в Студии» над страницей."
                : "Сайт запросил участие. Откройте каталог MIDI; после проверки загрузка продолжится.", false);
        }

        private void CompleteOnlineSiteRequest39()
        {
            if (!onlineChallengePending39 || websiteSession.IsBusy || isClosing || IsDisposed) return;
            onlineChallengePending39 = false;
            if (onlineSiteCancellation != null) return;
            onlineSiteHost.Visible = false; onlineNativeBody.BringToFront();
            SetOnlineViewNavigation3140(onlineViewMode);
        }

        private void ShowOnlineSiteSurface()
        {
            onlineSiteHost.Visible = true; onlineSiteHost.BringToFront();
            SetOnlineViewNavigation3140(1);
        }

        private async Task SelectOnlineViewAsync(int mode)
        {
            if (onlineChangingView || isClosing) return;
            onlineChangingView = true;
            try
            {
                if (mode != 1)
                {
                    onlineSiteCancellation?.Cancel();
                    if (onlineSiteHost.Visible && websiteSession.IsBusy) CancelOnlineCatalogRequest(false);
                    onlineSiteHost.Visible = false; onlineNativeBody.BringToFront();
                }
                if (mode == 1)
                {
                    if (websiteSession.IsBusy)
                    {
                        // A background catalog request can still have a hidden WebView.
                        // Only its announced verification surface is ready to be shown.
                        if (onlineChallengePending39) ShowOnlineSiteSurface();
                        return;
                    }
                    if (onlineSiteCancellation != null) return;
                    var address = OnlineBrowserAddress();
                    var cancel = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token); onlineSiteCancellation = cancel;
                    // The manual browser announces its actual surface through
                    // HandleOnlineSiteRequest39; retain the list until that callback.
                    _ = BrowseOnlineInlineAsync(address, cancel); return;
                }
                SetOnlineViewNavigation3140(mode);
                if (mode == onlineViewMode) return;
                CancelOnlineCatalogRequest(false); onlineRequestGeneration++;
                if (mode == 2)
                {
                    onlineNetworkRows = onlineSongs.Items.Cast<ListViewItem>().Select(row => row.Tag as OnlineSequencerCatalogItem).Where(x => x != null).ToArray();
                    onlineNetworkQuery = CurrentOnlineQuery(onlinePage); onlineNetworkHasMore = onlineHasMore;
                    onlineNetworkFirstPage = onlineFirstPage; onlineNetworkSelection = onlineSongs.SelectedItems.Cast<ListViewItem>()
                        .Select(row => ((OnlineSequencerCatalogItem)row.Tag).Id).ToArray();
                    onlineNetworkPosition = new CatalogViewState { QueryUrl = onlineNetworkQuery.Url, FirstPage = onlineFirstPage,
                        TopId = ((onlineSongs as CatalogSongListView)?.VisibleTopItem3180?.Tag as OnlineSequencerCatalogItem)?.Id ?? 0,
                        Column = onlineColumn, Descending = onlineDescending };
                    onlineViewMode = 2;
                    await ShowLocalOnlineSongsAsync();
                }
                else
                {
                    onlineViewMode = 0;
                    var page = new OnlineSequencerCatalogPage { Page = onlineNetworkQuery?.Page ?? 1, HasMore = onlineNetworkHasMore };
                    page.Items.AddRange(onlineNetworkRows);
                    onlineAppending = false; ApplyOnlineCatalogPage(page, onlineNetworkQuery ?? CurrentOnlineQuery(1));
                    onlineFirstPage = onlineNetworkFirstPage;
                    onlinePageLabel.Text = onlineFirstPage == onlinePage ? "Страница " + onlinePage : "Страницы " + onlineFirstPage + "–" + onlinePage;
                    onlinePendingRestore = onlineNetworkPosition; RestoreOnlineListPosition();
                    foreach (ListViewItem row in onlineSongs.Items) row.Selected = onlineNetworkSelection.Contains(((OnlineSequencerCatalogItem)row.Tag).Id);
                    if (!onlineHasLoaded || onlineNetworkRows.Length == 0) QueueAutomaticCatalogSearch(false);
                }
                SetOnlineBusy(false);
            }
            finally { onlineChangingView = false; }
        }

        private async Task ShowLocalOnlineSongsAsync()
        {
            int generation = onlineRequestGeneration;
            var entries = playlistLibrary?.Entries ?? new PlaylistEntry[0];
            var items = await Task.Run(() =>
            {
                var local = onlineDiskCache?.ReadLocalCards().ToList() ?? new List<OnlineSequencerCatalogItem>();
                foreach (var entry in entries)
                {
                    if (playlistLibrary == null || !playlistLibrary.IsAvailable(entry)) continue;
                    Uri uri; bool catalog;
                    if (!OnlineSequencerCatalog.TryReadAddress(entry.Source, out uri, out catalog) || catalog) continue;
                    int id = OnlineSequencerCatalog.ParseSequenceId(uri.ToString());
                    var item = local.FirstOrDefault(row => row.Id == id);
                    if (item == null) local.Add(new OnlineSequencerCatalogItem { Id = id, Title = entry.Title, Author = "Локальная библиотека" });
                    else if (!string.IsNullOrWhiteSpace(entry.Title)) item.Title = entry.Title;
                }
                return local;
            });
            if (isClosing || generation != onlineRequestGeneration || onlineViewMode != 2) return;
            string query = onlineSearch.Text.Trim();
            var page = new OnlineSequencerCatalogPage { Page = 1, HasMore = false };
            page.Items.AddRange(items.Where(item => query.Length == 0 || item.Title.IndexOf(query, StringComparison.CurrentCultureIgnoreCase) >= 0));
            onlineAppending = false; ApplyOnlineCatalogPage(page, CurrentOnlineQuery(1));
            onlinePageLabel.Text = "Локально: " + page.Items.Count;
            SetOnlineStatus("Сохранённые композиции доступны без подключения. Поиск применяется к локальному списку.", false);
        }

        private async Task BrowseOnlineInlineAsync(Uri address, CancellationTokenSource cancellation)
        {
            int inlineGeneration = onlineRequestGeneration;
            try
            {
                var selection = await onlineBrowserFetcher(address, cancellation.Token);
                cancellation.Token.ThrowIfCancellationRequested();
                if (!IsOnlineCurrent(inlineGeneration) || selection?.Address == null) return;
                Uri target; bool catalog;
                if (!OnlineSequencerCatalog.TryReadAddress(selection.Address.ToString(), out target, out catalog)) return;
                if (catalog && !string.IsNullOrWhiteSpace(selection.Html))
                {
                    var query = OnlineSequencerCatalog.ReadCatalogAddress(target);
                    var page = await Task.Run(() => OnlineSequencerCatalog.Parse(selection.Html, query.Page), cancellation.Token);
                    cancellation.Token.ThrowIfCancellationRequested();
                    if (!IsOnlineCurrent(inlineGeneration)) return;
                    onlineViewMode = 0; onlineAppending = false; onlineSiteHost.Visible = false; onlineNativeBody.BringToFront(); ApplyOnlineCatalogPage(page, query);
                    await StoreOnlinePageAsync(query, page, cancellation.Token);
                }
                else if (!catalog && selection.Sequence != null)
                {
                    var song = await Task.Run(() => OnlineSequencerImporter.Parse(selection.Sequence, selection.Title, target.ToString(), cancellation.Token), cancellation.Token);
                    cancellation.Token.ThrowIfCancellationRequested();
                    if (!IsOnlineCurrent(inlineGeneration)) return;
                    bool cached = false; string cacheWarning = null;
                    if (onlineDiskCache != null)
                    {
                        try { await Task.Run(() => onlineDiskCache.StoreSong(target, song, cancellation.Token), cancellation.Token); cached = true; }
                        catch (Exception error) when (error is IOException || error is InvalidDataException || error is UnauthorizedAccessException)
                        { cacheWarning = "Файловый кэш рядом с приложением недоступен: " + error.Message; }
                    }
                    cancellation.Token.ThrowIfCancellationRequested();
                    if (!IsOnlineCurrent(inlineGeneration)) return;
                    if (IsDocumentBusy())
                    {
                        SetOnlineStatus(cached ? "Композиция сохранена. Остановите исполнение и откройте её из «Сохранённые»."
                            : "Копия в кэше не сохранена. Остановите исполнение и повторите открытие композиции. " + cacheWarning, !cached);
                        return;
                    }
                    await RunOnlineOperationAsync(target, async (token, generation) =>
                    {
                        cancellation.Token.ThrowIfCancellationRequested(); token.ThrowIfCancellationRequested();
                        await ApplyImportResult(song, onlineAppend.Checked, SetOnlineStatus);
                        if (cacheWarning != null && IsOnlineCurrent(generation)) SetOnlineStatus(cacheWarning + ". Полученная музыка доступна в студии без файлового кэша.", false);
                    }, null);
                }
            }
            catch (OperationCanceledException) { }
            catch (Exception error) { if (IsOnlineCurrent(inlineGeneration) && !cancellation.IsCancellationRequested) SetOnlineStatus("Встроенный сайт: " + error.Message, true); }
            finally
            {
                if (ReferenceEquals(onlineSiteCancellation, cancellation)) onlineSiteCancellation = null;
                cancellation.Dispose();
                if (!isClosing && !IsDisposed) { onlineSiteView.Enabled = true; SetOnlineBusy(false); }
            }
        }
    }
}
