using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Native Windows fixture. The release runner must supply its shared isolated
// update/profile guard; this fixture never requests a live catalog or browser.
internal static class CatalogConvenience3130GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    public static void Run(GraphicalUserInterface form, Action<bool, string> check)
    {
        var oldSink = Autoplayer.KeyboardSink; var sink = new NoInput();
        bool oldAutomatic = Field<bool>(form, "onlineAutomaticEnabled"), oldPrefetch = Field<bool>(form, "onlinePrefetchEnabled");
        Size oldSize = form.ClientSize, oldMinimum = form.MinimumSize;
        var calls = new List<OnlineSequencerCatalogQuery>();
        var tabs = Field<TabControl>(form, "tabControl1"); TabPage oldTab = tabs.SelectedTab;
        var originalClient = Field<OnlineSequencerWebClient>(form, "onlineClient");
        var originalFetcher = Field<Func<Uri, CancellationToken, Task<string>>>(form, "onlineCatalogFetcher");
        var originalSessionReady = Field<Func<bool>>(form, "onlineCatalogSessionReady");
        var originalDisk = Field<OnlineCatalogDiskStore>(form, "onlineDiskCache");
        OnlineSequencerWebClient fakeClient = null;
        try
        {
            Set(form, "onlineAutomaticEnabled", false); Set(form, "onlinePrefetchEnabled", false);
            Call(form, "CancelOnlineCatalogRequest", false); Pump((Task)Call(form, "StopCatalogReadAsync"));
            Set(form, "onlineDiskCache", null); Autoplayer.KeyboardSink = sink;
            fakeClient = new OnlineSequencerWebClient(new Handler((request, token) =>
            {
                var requestQuery = OnlineSequencerCatalog.ReadCatalogAddress(request.RequestUri); lock (calls) calls.Add(requestQuery);
                string html = requestQuery.Search == "No song" && requestQuery.Period < 4
                    ? "<div class='sequences-list'>No results found</div>"
                    : "<div class='sequences-list'><div class='sequence-card'><div class='sequence-title'><a href='/3130'>"
                        + WebUtility.HtmlEncode(requestQuery.Search) + "</a></div><div class='sequence-author'>Fixture</div></div></div>";
                return Task.FromResult(new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(html) });
            }));
            Set(form, "onlineClient", fakeClient);
            Set(form, "onlineCatalogSessionReady", new Func<bool>(() => false));
            Set(form, "onlineCatalogFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
                Task.FromException<string>(new InvalidOperationException("The recent-search fixture must not open a browser."))));
            NeonUiTestRoutes3180.Navigate(form, 6);
            CatalogUi3180Fixture.ChooseView(form, 0);
            var queryInput = Field<TextBox>(form, "onlineSearch"); var recent = Field<ComboBox>(form, "onlineRecent3130");
            var reset = Field<Button>(form, "onlineResetFilters3130"); var list = Field<ListView>(form, "onlineSongs");
            var query = new OnlineSequencerCatalogQuery { Search = "Piano & ноты + duet", Sort = 3, Period = 2, Filter = 2, Page = 9 };
            Call(form, "RememberOnlineSearch3130", new OnlineSequencerCatalogQuery {
                Search = query.Search, Sort = query.Sort, Period = query.Period, Filter = query.Filter, Page = 1 });
            Call(form, "SetOnlineQuery", new OnlineSequencerCatalogQuery { Search = "unsubmitted", Sort = 5, Period = 1, Filter = 1, Page = 1 });
            var historyMenu = CatalogUi3180Fixture.OpenFilters(form);
            var recentCommand = CatalogUi3180Fixture.ShowItem(historyMenu, "catalog.search.recent");
            bool actualRecent = recentCommand.Enabled && PopupItemFits(recentCommand)
                && recentCommand.AccessibleName.Contains(query.Search);
            CatalogUi3180Fixture.Click(historyMenu, "catalog.search.recent");
            Wait(() => Count(calls) == 1 && !Field<bool>(form, "onlineCatalogLoading")); PumpMessages(520);
            var first = Snapshot(calls)[0];
            check(actualRecent && Count(calls) == 1 && first.Search == query.Search && first.Sort == 3 && first.Period == 2 && first.Filter == 2 && first.Page == 1
                && queryInput.Text == query.Search && Field<ComboBox>(form, "onlineSort").SelectedIndex == 2
                && Field<ComboBox>(form, "onlinePeriod").SelectedIndex == 1 && Field<ComboBox>(form, "onlineFilter").SelectedIndex == 1,
                "choosing an actual recent-search item restores all four controls and sends exactly one request, with automatic search disabled");
            var resetMenu = CatalogUi3180Fixture.OpenFilters(form);
            var resetCommand = CatalogUi3180Fixture.ShowItem(resetMenu, "catalog.filter.reset");
            check(reset.Enabled && list.Items.Count == 1 && resetCommand.Enabled && PopupItemFits(resetCommand),
                "the restored search displays its result and exposes the enabled reset in the actual native filter menu");
            CatalogUi3180Fixture.Click(resetMenu, "catalog.filter.reset");
            Wait(() => Count(calls) == 2 && !Field<bool>(form, "onlineCatalogLoading")); PumpMessages(520);
            var second = Snapshot(calls)[1];
            var defaultsMenu = CatalogUi3180Fixture.OpenFilters(form);
            bool actualDefaults = !CatalogUi3180Fixture.Item(defaultsMenu, "catalog.filter.reset").Enabled
                && !Field<StudioButton>(form, "onlineCompactFilters3180").Selected;
            defaultsMenu.Close(); Application.DoEvents();
            check(Count(calls) == 2 && second.Search == query.Search && second.Sort == 1 && second.Period == 4 && second.Filter == 3
                && !reset.Enabled && actualDefaults,
                "the actual filter-reset command preserves the title, restores defaults and dispatches a single new search");

            Pump((Task)Call(form, "ApplyOnlineSearchSnapshot3130Async", new OnlineSequencerCatalogQuery {
                Search = "No song", Sort = 1, Period = 2, Filter = 3, Page = 1 }));
            var empty = Field<Label>(form, "onlineEmpty"); var emptyAction = Field<Button>(form, "onlineEmptyAction3130");
            check(list.Items.Count == 0 && empty.Visible && empty.Text.Contains("No song") && empty.Text.Contains("За неделю")
                && emptyAction.Visible && emptyAction.Enabled && emptyAction.Text == "Искать за всё время",
                "an actual empty response displays its query and restrictive period with an actionable broader search");
            emptyAction.PerformClick(); Wait(() => Count(calls) == 4 && !Field<bool>(form, "onlineCatalogLoading")); PumpMessages(520);
            var broadened = Snapshot(calls)[3];
            check(Count(calls) == 4 && broadened.Search == "No song" && broadened.Period == 4 && list.Items.Count == 1
                && !Field<Panel>(form, "onlineEmptyActionHost3130").Visible,
                "the empty-state action broadens only the period, loads the resulting composition and removes the obsolete action");

            Call(form, "SetOnlineStatus", "HTTP 403; authored full diagnostic · код P-112233AABB", true);
            var errorMenu = CatalogUi3180Fixture.OpenMore(form);
            var savedCommand = CatalogUi3180Fixture.ShowItem(errorMenu, "catalog.recovery.saved");
            var siteCommand = CatalogUi3180Fixture.Item(errorMenu, "catalog.recovery.site");
            var statusCommand = CatalogUi3180Fixture.Item(errorMenu, "catalog.status");
            check(Field<Label>(form, "onlineStatus").Text.Length < 220 && !Field<Label>(form, "onlineStatus").Text.Contains("authored full")
                && Field<string>(form, "onlineFullStatus").Contains("authored full diagnostic")
                && new[] { savedCommand, siteCommand, statusCommand }.All(x => x.Enabled && PopupItemFits(x))
                && CatalogUi3180Fixture.Item(errorMenu, "catalog.reload").Text == "Повторить",
                "the catalog retains complete failure details while showing a short reason and explicit recovery controls");
            errorMenu.Close(); Application.DoEvents();

            form.MinimumSize = Size.Empty;
            foreach (int width in new[] { 1180, 1008, 800 })
            {
                NeonUiTestRoutes3180.Navigate(form, 0); form.ClientSize = new Size(width, 720);
                NeonUiTestRoutes3180.Navigate(form, 6); form.PerformLayout(); PumpMessages(40);
                Call(form, "ArrangeCatalogViewport312"); Application.DoEvents();
                var header = Field<Panel>(form, "onlineCompactHeader3180");
                var filters = Field<Button>(form, "onlineCompactFilters3180");
                var filtersMenu = CatalogUi3180Fixture.OpenFilters(form);
                var history = CatalogUi3180Fixture.Item(filtersMenu, "catalog.search.history");
                var resetItem = CatalogUi3180Fixture.Item(filtersMenu, "catalog.filter.reset");
                var visibleRecent = CatalogUi3180Fixture.ShowItem(filtersMenu, "catalog.search.recent");
                check(NeonUiTestRoutes3180.FullyVisible(queryInput) && NeonUiTestRoutes3180.FullyVisible(filters)
                    && header.ClientRectangle.Contains(filters.Bounds) && history.Enabled
                    && PopupItemFits(history) && PopupItemFits(resetItem) && PopupItemFits(visibleRecent)
                    && !history.Bounds.IntersectsWith(resetItem.Bounds),
                    "recent query and reset commands remain reachable in fully visible native menus after hidden-tab resize to " + width);
                filtersMenu.Close(); Application.DoEvents();
                var recoveryMenu = CatalogUi3180Fixture.OpenMore(form);
                var recovery = CatalogUi3180Fixture.ShowItem(recoveryMenu, "catalog.recovery.saved").Owner;
                check(recovery.Visible && recovery.Items.OfType<ToolStripMenuItem>().Any()
                    && recovery.Items.OfType<ToolStripMenuItem>().All(PopupItemFits),
                    "visible error recovery commands retain complete unclipped native popup rows at width " + width);
                recoveryMenu.Close(); Application.DoEvents();
            }
            int beforeSaved = Count(calls); CatalogUi3180Fixture.More(form, "catalog.recovery.saved");
            Wait(() => Field<int>(form, "onlineViewMode") == 2 && Field<Label>(form, "onlinePageLabel").Text.StartsWith("Локально:", StringComparison.Ordinal));
            var savedFilters = CatalogUi3180Fixture.OpenFilters(form);
            bool savedHistoryDisabled = !CatalogUi3180Fixture.Item(savedFilters, "catalog.search.history").Enabled;
            savedFilters.Close(); Application.DoEvents();
            check(Count(calls) == beforeSaved && !recent.Enabled && savedHistoryDisabled,
                "the visible saved-compositions recovery action opens the local view without a transport request or a misleading online-history picker");
            check(sink.Calls == 0, "search restoration, empty-state recovery and diagnostics never inject keyboard input");
        }
        finally
        {
            foreach (string name in new[] { "onlineCompactFilterMenu3180", "onlineCompactMoreMenu3180", "onlineCompactViewMenu3180" })
                Field<ContextMenuStrip>(form, name)?.Close();
            Call(form, "CancelOnlineCatalogRequest", false); Pump((Task)Call(form, "StopCatalogReadAsync"));
            Set(form, "onlineClient", originalClient); Set(form, "onlineCatalogFetcher", originalFetcher);
            Set(form, "onlineCatalogSessionReady", originalSessionReady); Set(form, "onlineDiskCache", originalDisk);
            fakeClient?.Dispose(); Autoplayer.KeyboardSink = oldSink;
            tabs.SelectedTab = oldTab; form.MinimumSize = oldMinimum; form.ClientSize = oldSize;
            Set(form, "onlineAutomaticEnabled", oldAutomatic); Set(form, "onlinePrefetchEnabled", oldPrefetch);
        }
    }
    private static bool PopupItemFits(ToolStripMenuItem item)
    {
        var popup = item.Owner as ToolStripDropDown;
        return popup != null && popup.Visible && item.Visible && item.Available
            && popup.ClientRectangle.Contains(item.Bounds)
            && Screen.FromControl(popup).WorkingArea.Contains(popup.Bounds)
            && item.Width > 0 && item.Height >= item.Font.Height + item.Padding.Vertical;
    }
    private static int Count(List<OnlineSequencerCatalogQuery> calls) { lock (calls) return calls.Count; }
    private static OnlineSequencerCatalogQuery[] Snapshot(List<OnlineSequencerCatalogQuery> calls) { lock (calls) return calls.ToArray(); }
    private static T Field<T>(object owner, string name) { return (T)owner.GetType().GetField(name, Private).GetValue(owner); }
    private static void Set(object owner, string name, object value) { owner.GetType().GetField(name, Private).SetValue(owner, value); }
    private static object Call(object owner, string name, params object[] args)
    {
        try { return owner.GetType().GetMethod(name, Private).Invoke(owner, args); }
        catch (TargetInvocationException error) { throw error.InnerException; }
    }
    private static void Wait(Func<bool> done)
    {
        var watch = Stopwatch.StartNew();
        while (!done()) { if (watch.Elapsed.TotalSeconds > 15) throw new TimeoutException("Native catalog convenience fixture did not complete."); Application.DoEvents(); Thread.Sleep(1); }
        Application.DoEvents();
    }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void PumpMessages(int milliseconds)
    { var watch = Stopwatch.StartNew(); while (watch.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(1); } }
    private sealed class Handler : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action;
        internal Handler(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> action) { this.action = action; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token) { return action(request, token); }
    }
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Catalog convenience checks cannot play."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
}
