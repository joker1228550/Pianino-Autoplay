using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        // UI-owned scheduling. Search can change while an old read is cancelling;
        // the newest request starts only after that read releases its resources.
        private readonly Timer onlineDebounce = new Timer { Interval = 450 };
        private bool onlineAutomaticEnabled = true;
        private bool onlineCatalogLoading;
        private readonly CatalogSearchQueue3123 onlineSearchRequests3123 = new CatalogSearchQueue3123();
        private bool onlineAutomaticPending { get { return onlineSearchRequests3123.HasPending; } }
        private bool onlineHasLoaded;
        private int onlineFirstPage = 1;
        private bool onlineAppending;
        private readonly HashSet<int> onlineVisibleIds = new HashSet<int>();

        private void InitializeCatalogAutomation()
        {
            onlineDebounce.Tick += async (s, e) =>
            {
                if (onlineViewMode != 0 || onlineSiteHost?.Visible == true || isClosing || IsDisposed
                    || (!onlineAutomaticEnabled && !onlineSearchRequests3123.IsManual) || tabControl1.SelectedTab != MidiFilesTabPage)
                { onlineDebounce.Stop(); return; }
                if (!onlineAutomaticPending) { onlineDebounce.Stop(); return; }
                OnlineSequencerCatalogQuery query;
                if (!onlineSearchRequests3123.TryTake(onlineAutomaticEnabled,
                    !IsCatalogBrowsingBlocked() && onlineCatalogReadCancellation == null && !onlineCatalogLoading, out query)) return;
                onlineDebounce.Stop();
                await LoadOnlineCatalogWithPolicyAsync(query, true);
            };
            tabControl1.SelectedIndexChanged += async (s, e) =>
            {
                if (tabControl1.SelectedTab != MidiFilesTabPage) { onlineDebounce.Stop(); return; }
                await onlineRestoreTask;
                if (isClosing || IsDisposed || tabControl1.SelectedTab != MidiFilesTabPage) return;
                OnlineSequencerCatalogPage cached;
                if (onlineAutomaticPending) ResumePendingOnlineSearch3123();
                else if (!onlineHasLoaded || !onlineCatalogCache.TryGet(CurrentOnlineQuery(onlinePage), out cached))
                    QueueAutomaticCatalogSearch(false);
            };
            var scrollingList = onlineSongs as CatalogSongListView;
            if (scrollingList != null) scrollingList.NearEnd += async (s, e) => await LoadNextOnlinePageAsync();
            Disposed += (s, e) => { onlineDebounce.Stop(); onlineDebounce.Dispose(); };
        }

        private void QueueAutomaticCatalogSearch(bool cancelCurrent)
        {
            if (onlineViewMode != 0 || !onlineAutomaticEnabled || isClosing || IsDisposed) return;
            onlineSearchRequests3123.Request(CurrentOnlineQuery(1), false, onlineAutomaticEnabled);
            if (cancelCurrent && onlineCatalogLoading) onlineCatalogReadCancellation?.Cancel();
            onlineDebounce.Stop();
            ResumePendingOnlineSearch3123();
        }

        private void ResumePendingOnlineSearch3123()
        {
            if (isClosing || IsDisposed || !onlineAutomaticPending || onlineViewMode != 0
                || onlineSiteHost?.Visible == true || tabControl1.SelectedTab != MidiFilesTabPage
                || (!onlineAutomaticEnabled && !onlineSearchRequests3123.IsManual)) return;
            onlineDebounce.Start();
        }

        private async Task FindOnlineCatalogAsync()
        {
            onlineDebounce.Stop(); onlineSearchRequests3123.Cancel();
            if (onlineViewMode == 2) { onlineRequestGeneration++; await ShowLocalOnlineSongsAsync(); return; }
            onlineSearchRequests3123.Request(CurrentOnlineQuery(1), true, onlineAutomaticEnabled);
            if (onlineCatalogLoading || onlineCatalogReadCancellation != null)
            {
                onlineRequestGeneration++;
                // Replace a page read, but let an explicitly requested download
                // finish. Both cases retain the Find/Enter intent for the reader.
                if (onlineCatalogLoading) onlineCatalogReadCancellation?.Cancel();
                SetOnlineStatus(onlineCatalogLoading ? "Отменяю прежний запрос. Затем начнётся новый поиск…"
                    : "Поиск начнётся после завершения текущей загрузки. Повторно нажимать «Найти» не требуется.", false);
                ResumePendingOnlineSearch3123();
                return;
            }
            OnlineSequencerCatalogQuery query;
            if (onlineSearchRequests3123.TryTake(onlineAutomaticEnabled, !IsCatalogBrowsingBlocked(), out query))
                await LoadOnlineCatalogWithPolicyAsync(query, true);
            else ResumePendingOnlineSearch3123();
        }

        private Task LoadNextOnlinePageAsync()
        {
            if (onlineViewMode != 0 || onlineSiteHost?.Visible == true || !onlineAutomaticEnabled || IsCatalogBrowsingBlocked() || onlineAutomaticPending || !onlineHasMore
                || onlinePage >= OnlineSequencerCatalog.MaximumPage || onlineCatalogLoading || tabControl1.SelectedTab != MidiFilesTabPage)
                return Task.FromResult(0);
            // No crawling: one additional page per actual scroll near the end.
            return LoadOnlineCatalogPageAsync(CurrentOnlineQuery(onlinePage + 1), false, true);
        }

        private void CancelOnlineCatalogRequest(bool stopPreview = true)
        {
            onlineSearchRequests3123.Cancel(); onlineDebounce.Stop(); CancelOnlinePrefetch();
            onlineCatalogReadCancellation?.Cancel();
            if (stopPreview) importCancellation?.Cancel();
            onlineSiteCancellation?.Cancel(); onlineMetadataCancellation?.Cancel();
            if (stopPreview && IsOnlinePreviewActive) localPreviewCancellation.Cancel();
        }
    }
}
