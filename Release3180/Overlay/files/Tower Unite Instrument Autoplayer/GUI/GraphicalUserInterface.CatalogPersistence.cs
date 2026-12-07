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
        internal static bool BackgroundPrefetchDefault = true;
        internal static bool CatalogPersistenceDefault = true;
        internal bool onlinePrefetchEnabled = BackgroundPrefetchDefault;
        private OnlineCatalogDiskStore onlineDiskCache;
        private readonly System.Windows.Forms.Timer onlineViewSaveTimer = new System.Windows.Forms.Timer { Interval = 650 };
        private readonly System.Windows.Forms.Timer onlinePrefetchTimer = new System.Windows.Forms.Timer { Interval = 1600 };
        private Task onlineViewSaveTask = Task.CompletedTask, onlineRestoreTask = Task.CompletedTask, onlinePrefetchTask = Task.CompletedTask;
        private CancellationTokenSource onlinePrefetchCancellation;
        private OnlineSequencerWebClient onlinePrefetchClient;
        private Func<Uri, CancellationToken, Task<string>> onlinePrefetchFetcher;
        private bool onlineRestoringView;
        private bool onlineCatalogPresentationDeferred3163;
        private bool catalogCacheCleanup311;
        private HashSet<string> onlineLocalUrls = new HashSet<string>(StringComparer.Ordinal);
        private Label onlineLocalState;
        private Button onlineSongRefresh;
        private string onlineCachedQueryUrl;
        private CatalogViewState onlinePendingRestore;

        private void InitializeCatalogPersistence(FlowLayoutPanel actions)
        {
            string profile = WorkspaceStorage.Current.Playlist;
            onlineDiskCache = CatalogPersistenceDefault ? new OnlineCatalogDiskStore(Path.Combine(profile, "catalog"),
                cacheDirectory: WorkspaceStorage.Current.CatalogCache) : null;
            onlinePrefetchClient = new OnlineSequencerWebClient(timeout: TimeSpan.FromSeconds(8));
            // Background preparation has its own bounded HTTP transfer and
            // never opens a browser or requests interactive authorization.
            onlinePrefetchFetcher = (address, token) => onlinePrefetchClient.FetchHtmlAsync(address.ToString(), token);
            onlineLocalState = new Label { Name = "OnlineLocalAvailability", AutoSize = true, Margin = new Padding(10, 8, 3, 0), Text = "" };
            onlineSongRefresh = CatalogButton("Обновить файл", "OnlineSongRefresh");
            onlineSongRefresh.Click += async (s, e) => await RefreshOnlineSongCopyAsync();
            actions.Controls.Add(onlineSongRefresh); actions.Controls.Add(onlineLocalState);
            toolTip1.SetToolTip(onlineSongRefresh, "Загрузить выбранную композицию заново с сайта и обновить локальный кэш. Документ студии не заменяется.");
            onlineSongs.SelectedIndexChanged += (s, e) => { UpdateOnlineLocalState(); QueueOnlineViewSave(); };
            onlineSongs.ColumnClick += (s, e) => QueueOnlineViewSave();
            var list = onlineSongs as CatalogSongListView;
            if (list != null) list.ViewPositionChanged += (s, e) => QueueOnlineViewSave();
            onlineViewSaveTimer.Tick += (s, e) => { onlineViewSaveTimer.Stop(); SaveOnlineView(); };
            onlinePrefetchTimer.Tick += async (s, e) =>
            {
                onlinePrefetchTimer.Stop();
                if (catalogCacheCleanup311 || onlineViewMode != 0 || onlineSiteHost?.Visible == true || isClosing || IsDisposed || IsCatalogBrowsingBlocked() || !onlineAutomaticEnabled || !onlinePrefetchEnabled || !onlineHasMore || onlinePage >= 10000
                    || tabControl1.SelectedTab != MidiFilesTabPage || onlineAutomaticPending) return;
                await PrefetchOnlinePageAsync(CurrentOnlineQuery(onlinePage + 1));
            };
            tabControl1.SelectedIndexChanged += (s, e) =>
            {
                if (tabControl1.SelectedTab != MidiFilesTabPage) { CancelOnlinePrefetch(); SaveOnlineView(); }
                else if (onlinePrefetchEnabled && onlineAutomaticEnabled && onlineHasLoaded && onlineHasMore) onlinePrefetchTimer.Start();
            };
            Disposed += (s, e) =>
            {
                CancelOnlinePrefetch(); onlineViewSaveTimer.Stop(); onlineViewSaveTimer.Dispose(); onlinePrefetchTimer.Dispose();
                onlinePrefetchClient.Dispose();
            };
            onlineRestoreTask = onlineDiskCache == null ? Task.CompletedTask : RestoreOnlineViewAsync();
            StudioTheme.Apply(actions);
        }
        private async Task RestoreOnlineViewAsync()
        {
            int generation = onlineRequestGeneration;
            try
            {
                var saved = await Task.Run(() => onlineDiskCache.ReadView());
                var local = await Task.Run(() => onlineDiskCache.LocalSongUrls());
                if (isClosing || IsDisposed) return;
                onlineLocalUrls = local;
                if (saved == null || generation != onlineRequestGeneration) return;
                var last = OnlineSequencerCatalog.ReadCatalogAddress(new Uri(saved.QueryUrl));
                var pages = await Task.Run(() =>
                {
                    var result = new List<Tuple<OnlineSequencerCatalogQuery, OnlineSequencerCatalogPage, DateTime>>();
                    for (int p = saved.FirstPage; p <= last.Page; p++)
                    {
                        var query = new OnlineSequencerCatalogQuery { Search = last.Search, Sort = last.Sort, Period = last.Period, Filter = last.Filter, Page = p };
                        OnlineSequencerCatalogPage page; DateTime written;
                        if (!onlineDiskCache.TryPage(query, out page, out written)) break;
                        result.Add(Tuple.Create(query, page, written));
                    }
                    return result;
                });
                if (isClosing || IsDisposed || generation != onlineRequestGeneration) return;
                onlineRestoringView = true;
                try
                {
                    SetOnlineQuery(last);
                    // Restore all cached pages as one visible list. Each normal
                    // page load still owns its update scope; nesting it here
                    // suppresses intermediate redraw and per-page layout work.
                    onlineSongs.BeginUpdate();
                    onlineCatalogPresentationDeferred3163 = true;
                    try
                    {
                        for (int i = 0; i < pages.Count; i++)
                        {
                            onlineAppending = i > 0; ApplyOnlineCatalogPage(pages[i].Item2, pages[i].Item1);
                            if (DateTime.UtcNow - pages[i].Item3 < TimeSpan.FromMilliseconds(OnlineCatalogPageCache.LifetimeMilliseconds))
                                onlineCatalogCache.Store(pages[i].Item1, pages[i].Item2);
                        }
                    }
                    finally
                    {
                        onlineCatalogPresentationDeferred3163 = false;
                        if (!onlineSongs.IsDisposed && !onlineSongs.Disposing) onlineSongs.EndUpdate();
                    }
                    onlinePendingRestore = saved;
                    if (pages.Count > 0) PresentOnlineCatalogPage3163(pages.Last().Item2, pages.Last().Item1);
                    else RestoreOnlineListPosition();
                    if (pages.Count > 0) SetOnlineStatus("Сохранённые результаты поиска. Данные от " + pages.Last().Item3.ToLocalTime().ToString("dd.MM.yyyy HH:mm")
                        + ". «Обновить» получает актуальные сведения с сайта.", false);
                }
                finally { onlineAppending = false; onlineRestoringView = false; SetOnlineBusy(false); }
            }
            catch (Exception error) { if (!isClosing && !IsDisposed) SetOnlineStatus("Не удалось восстановить каталог: " + error.Message + ". Доступен новый поиск.", true); }
        }
        private void RestoreOnlineListPosition()
        {
            var saved = onlinePendingRestore; if (saved == null || onlineSongs.Items.Count == 0) return;
            if (saved.Column >= 0)
            {
                onlineColumn = saved.Column; onlineDescending = saved.Descending;
                onlineSongs.ListViewItemSorter = new OnlineColumnComparer(onlineColumn, onlineDescending); onlineSongs.Sort();
            }
            foreach (ListViewItem row in onlineSongs.Items)
            {
                var song = row.Tag as OnlineSequencerCatalogItem; if (song == null) continue;
                if (song.Id == saved.SelectedId) row.Selected = true;
            }
            var top = onlineSongs.Items.Cast<ListViewItem>().FirstOrDefault(row => (row.Tag as OnlineSequencerCatalogItem)?.Id == saved.TopId);
            if (top != null)
            {
                var cardSource = onlineSongs as CatalogSongListView;
                if (cardSource != null) cardSource.RestoreTopItem3180(top);
                else if (onlineSongs.IsHandleCreated) onlineSongs.TopItem = top;
            }
            onlinePendingRestore = null;
        }
        private void QueueOnlineViewSave()
        {
            if (onlineViewMode != 0 || onlineRestoringView || !onlineHasLoaded || onlineDiskCache == null || isClosing || IsDisposed) return;
            onlineViewSaveTimer.Stop(); onlineViewSaveTimer.Start();
        }
        private void SaveOnlineView()
        {
            if (onlineViewMode != 0 || onlineRestoringView || !onlineHasLoaded || onlineDiskCache == null || IsDisposed || onlineCachedQueryUrl == null) return;
            var selected = onlineSongs.SelectedItems.Count == 1 ? onlineSongs.SelectedItems[0].Tag as OnlineSequencerCatalogItem : null;
            var cardSource = onlineSongs as CatalogSongListView;
            var top = (cardSource != null ? cardSource.VisibleTopItem3180
                : onlineSongs.Items.Count == 0 || !onlineSongs.IsHandleCreated ? null : onlineSongs.TopItem)?.Tag as OnlineSequencerCatalogItem;
            var state = new CatalogViewState { QueryUrl = onlineCachedQueryUrl, FirstPage = Math.Max(1, onlineFirstPage), SelectedId = selected?.Id ?? 0,
                TopId = top?.Id ?? 0, Column = onlineColumn, Descending = onlineDescending };
            onlineViewSaveTask = onlineViewSaveTask.ContinueWith(previous =>
            {
                if (previous.IsFaulted) { var observed = previous.Exception; }
                try { onlineDiskCache.SaveView(state); }
                catch (Exception error) { PostToUi(() => { if (!isClosing) toolTip1.SetToolTip(onlineLocalState, "Состояние каталога не сохранено: " + error.Message); }); }
            }, CancellationToken.None, TaskContinuationOptions.None, TaskScheduler.Default);
        }
        private async Task StoreOnlinePageAsync(OnlineSequencerCatalogQuery query, OnlineSequencerCatalogPage page, CancellationToken token)
        {
            if (onlineDiskCache == null) return;
            try { await Task.Run(() => onlineDiskCache.StorePage(query, page, token), token); }
            catch (OperationCanceledException) { throw; }
            catch (Exception error) { if (!isClosing && !IsDisposed) toolTip1.SetToolTip(onlineLocalState, "Страница доступна в памяти; кэш не записан: " + error.Message); }
        }
        private void ScheduleOnlinePrefetch()
        {
            if (catalogCacheCleanup311 || onlineViewMode != 0 || onlineRestoringView || onlineDiskCache == null) return;
            CancelOnlinePrefetch();
            if (onlinePrefetchEnabled && onlineAutomaticEnabled && onlineHasMore && tabControl1.SelectedTab == MidiFilesTabPage) onlinePrefetchTimer.Start();
        }
        private void CancelOnlinePrefetch()
        {
            onlinePrefetchTimer.Stop();
            try { onlinePrefetchCancellation?.Cancel(); } catch (ObjectDisposedException) { }
        }
        private async Task PrefetchOnlinePageAsync(OnlineSequencerCatalogQuery query)
        {
            if (catalogCacheCleanup311 || !onlinePrefetchEnabled || onlinePrefetchCancellation != null || onlineDiskCache == null || isClosing) return;
            OnlineSequencerCatalogPage found; if (onlineCatalogCache.TryGet(query, out found)) return;
            int generation = onlineRequestGeneration;
            var cancellation = CancellationTokenSource.CreateLinkedTokenSource(lifetimeCancellation.Token);
            onlinePrefetchCancellation = cancellation;
            onlinePrefetchTask = RunOnlinePrefetchAsync(query, generation, cancellation);
            await onlinePrefetchTask;
        }
        private async Task RunOnlinePrefetchAsync(OnlineSequencerCatalogQuery query, int generation, CancellationTokenSource cancellation)
        {
            try
            {
                CancellationToken token = cancellation.Token; await Task.Yield(); token.ThrowIfCancellationRequested();
                string html = await onlinePrefetchFetcher(new Uri(query.Url), token);
                var page = await Task.Run(() => OnlineSequencerCatalog.Parse(html, query.Page), token);
                token.ThrowIfCancellationRequested();
                if (!IsOnlineCurrent(generation)) return;
                onlineCatalogCache.Store(query, page); await StoreOnlinePageAsync(query, page, token);
                // A prefetch only warms one page. It neither appends visible
                // rows nor schedules the next page, even when HasMore is true.
            }
            catch (OperationCanceledException) { }
            catch (Exception) { /* Foreground page loading owns user-visible retries and authorization. */ }
            finally
            {
                if (ReferenceEquals(onlinePrefetchCancellation, cancellation)) onlinePrefetchCancellation = null;
                cancellation.Dispose();
            }
        }
        private bool OnlineSongIsLocal(OnlineSequencerCatalogItem song)
        {
            if (song == null) return false;
            if (onlineLocalUrls.Contains(song.Url)) return true;
            return playlistLibrary != null && playlistLibrary.Entries.Any(e => e.Source == song.Url && playlistAvailability.Get(playlistLibrary.ResolvePath(e)) == true);
        }
        private async Task<VirtualPianoImportResult> ReadOwnedOnlineSongAsync(Uri address, CancellationToken token)
        {
            string canonical = address.GetLeftPart(UriPartial.Path).TrimEnd('/');
            var entry = playlistLibrary?.Entries.FirstOrDefault(e => e.Source == canonical);
            if (entry == null) return null;
            try
            {
                return await Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested();
                    var document = SongDocumentCodec.Load(playlistLibrary.ResolvePath(entry));
                    token.ThrowIfCancellationRequested();
                    if (document.TimedNotes.Count == 0 && document.MidiEvents.Count == 0) return null;
                    return new VirtualPianoImportResult { Title = entry.Title, SourceUrl = canonical,
                        MusicWorkspace = document.MusicWorkspace, ConvertedNotation = document.Notes,
                        TimedNotes = document.TimedNotes, MidiEvents = document.MidiEvents, DurationMs = document.DurationMs,
                        KeyboardOctaveOffset = document.KeyboardOctaveOffset, KeyboardSkippedNoteCount = document.KeyboardSkippedNoteCount,
                        NativeNoteCount = document.MidiEvents.Count(m => (m.Status & 0xf0) == 0x90 && m.Data2 > 0),
                        Warnings = new List<string>(document.MidiImportWarnings) };
                }, token);
            }
            catch (OperationCanceledException) { throw; }
            catch (Exception error) when (error is IOException || error is InvalidDataException || error is ArgumentException || error is InvalidOperationException || error is UnauthorizedAccessException)
            { return null; }
        }
        private void UpdateOnlineLocalState()
        {
            if (onlineLocalState == null || IsDisposed) return;
            var song = onlineSongs.SelectedItems.Count == 1 ? onlineSongs.SelectedItems[0].Tag as OnlineSequencerCatalogItem : null;
            onlineLocalState.Text = song == null ? "" : OnlineSongIsLocal(song) ? "Доступна локально" : "Загрузится с сайта";
            onlineLocalState.ForeColor = song != null && OnlineSongIsLocal(song) ? StudioTheme.Accent : StudioTheme.Muted;
            if (song != null) toolTip1.SetToolTip(onlineLocalState, "Локальная копия открывается и прослушивается без повторной загрузки. «Обновить файл» получает новую версию.");
        }
        private async Task RefreshOnlineSongCopyAsync()
        {
            if (IsDocumentBusy() || onlineSongs.SelectedItems.Count != 1) return;
            var song = (OnlineSequencerCatalogItem)onlineSongs.SelectedItems[0].Tag;
            var address = new Uri(song.Url);
            await RunOnlineOperationAsync(address, async (token, generation) =>
            {
                SetOnlineStatus("Обновляю локальную копию: " + song.Title + ". Студия сохранена.", false);
                await ImportOnlineCompositionCoreAsync(address, song.Title, token, true);
                token.ThrowIfCancellationRequested(); if (IsOnlineCurrent(generation)) SetOnlineStatus("Локальная копия обновлена: " + song.Title + ".", false);
            }, RefreshOnlineSongCopyAsync, true);
        }
        internal async Task FlushCatalogPersistenceAsync()
        {
            onlineViewSaveTimer.Stop(); CancelOnlinePrefetch(); SaveOnlineView();
            await onlineRestoreTask; await onlineViewSaveTask;
            await FlushOnlineSearchHistory3130Async();
            try { await onlinePrefetchTask; } catch (OperationCanceledException) { }
            if (isClosing)
            {
                onlineQueueTimer.Stop(); onlineQueueJobCancellation?.Cancel();
                if (onlineQueueInitialization != null) await onlineQueueInitialization;
                if (onlineQueueWorker != null) { try { await onlineQueueWorker; } catch (OperationCanceledException) { } }
            }
        }

        private async Task PrepareCatalogCacheCleanup311Async()
        {
            catalogCacheCleanup311 = true;
            CancelOnlineCatalogRequest(false); mainCoverCancellation?.Cancel();
            await StopCatalogReadAsync();
            await StopGenreCatalogReadAsync();
            try { await onlinePrefetchTask; } catch (OperationCanceledException) { }
            await onlineRestoreTask;
        }

        private void ResumeCatalogAfterCacheCleanup311()
        {
            catalogCacheCleanup311 = false;
            if (isClosing || IsDisposed) return;
            SetDocumentBusyControls(); ScheduleOnlinePrefetch();
        }

        private async Task RefreshCatalogCachesAfterCleanup311Async(string[] ids)
        {
            var selected = new HashSet<string>(ids ?? new string[0], StringComparer.Ordinal);
            if (!selected.Overlaps(new[] { "pages", "catalog-songs", "legacy-pages", "legacy-catalog-songs" }) || isClosing || IsDisposed) return;
            CancelOnlinePrefetch();
            try { await onlinePrefetchTask; } catch (OperationCanceledException) { }
            onlineCatalogCache.Clear(); onlineCachedQueryUrl = null;
            var local = onlineDiskCache == null ? new HashSet<string>(StringComparer.Ordinal)
                : await Task.Run(() => onlineDiskCache.LocalSongUrls());
            if (isClosing || IsDisposed) return;
            onlineLocalUrls = local; UpdateOnlineLocalState();
            if (onlineViewMode == 2) await ShowLocalOnlineSongsAsync();
        }
    }
}
