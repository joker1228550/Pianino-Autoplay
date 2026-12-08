using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Native production card input and its real async catalog handlers. Authored
// catalog/sequence bytes and a controlled audio-device boundary isolate this
// suite; success is not a claim of live network access or audible hardware.
internal static class NeonCatalog3180GuiRegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        SongDocument savedDocument = Autoplayer.CaptureDocument();
        IKeyboardSink savedKeyboard = Autoplayer.KeyboardSink; IMidiSink savedMidi = Autoplayer.MidiSink;
        var browserBinding = VirtualPianoImporter.BrowserHtmlFetcher;
        bool savedCache = GraphicalUserInterface.CatalogPersistenceDefault;
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        string oldOffline = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA");
        string directory = Path.Combine(Path.GetTempPath(), "PianinoNeonCatalog3180-" + Guid.NewGuid().ToString("N"));
        GraphicalUserInterface form = null; OnlineSequencerWebClient originalClient = null, authoredClient = null;
        var sessions = new List<ControlledTransport>();
        var keyboard = new NoKeyboard(); var midi = new NoMidi();
        try
        {
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", directory);
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            GraphicalUserInterface.CatalogPersistenceDefault = false;
            settings.DraftNotation = ""; settings.LastSongTitle = "";
            Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = keyboard; Autoplayer.MidiSink = midi;
            form = new GraphicalUserInterface();
            Field<IDisposable>(form, "gkh").Dispose();
            Set(form, "onlineAutomaticEnabled", false); form.onlinePrefetchEnabled = false;
            Set(form, "onlineCatalogSessionReady", new Func<bool>(() => false));
            Set(form, "onlineCatalogFetcher", new Func<Uri, CancellationToken, Task<string>>((uri, token) =>
                Task.FromException<string>(new InvalidOperationException("This fixture must not open a live browser."))));
            originalClient = Field<OnlineSequencerWebClient>(form, "onlineClient");
            int authoredRequests = 0;
            authoredClient = new OnlineSequencerWebClient(new AuthoredHttp((request, token) =>
            {
                authoredRequests++;
                if (request.RequestUri.AbsolutePath == "/app/api/get_proto.php")
                    return new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(Sequence()) };
                int id;
                if (!int.TryParse(request.RequestUri.AbsolutePath.Trim('/'), out id))
                    throw new InvalidOperationException("Unexpected authored HTTP path: " + request.RequestUri);
                return new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(
                    "<html><title>Authored native regression</title><script src='/app/api/get_proto.php?v=2&amp;id=" + id
                    + "&amp;r=3180'></script></html>") };
            }));
            Set(form, "onlineClient", authoredClient);
            int browserFallbacks = 0;
            Set(form, "onlineSequenceDownloader", new Func<Uri, CancellationToken, Task<byte[]>>((uri, token) =>
            {
                browserFallbacks++;
                return Task.FromException<byte[]>(new InvalidOperationException("The authored direct-HTTP fixture must not open a browser download."));
            }));
            form.PreviewSessionFactory = () => { var createdSession = new ControlledTransport(); sessions.Add(createdSession); return createdSession; };
            int previewImports = 0; Uri previewAddress = null;
            Set(form, "onlinePreviewImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) =>
            {
                previewImports++; previewAddress = uri; token.ThrowIfCancellationRequested();
                return Task.FromResult(OnlineSequencerImporter.Parse(Sequence(), title, uri.ToString()));
            }));
            form.StartPosition = FormStartPosition.Manual; form.Location = new Point(0, 0); form.Size = new Size(1366, 900);
            form.Show(); form.Activate(); PumpMessages(80);
            Console.WriteLine("OWN_NATIVE_CAPTION " + StudioWindowChrome3180.Report3180(form));
            Pump(Field<Task>(form, "onlineRestoreTask"));
            var tabs = Field<TabControl>(form, "tabControl1");
            var catalog = Field<TabPage>(form, "MidiFilesTabPage");
            tabs.SelectedTab = catalog; PumpMessages(40);
            var source = Field<CatalogSongListView>(form, "onlineSongs");
            var cards = Field<StudioCatalogCards3180>(form, "onlineCards3180");
            if (cards == null) throw new InvalidOperationException("Production constructor has not attached OnlineCatalogCards3180.");
            var page = Page(1, 4100, 30);
            Call(form, "ApplyOnlineCatalogPage", page, new OnlineSequencerCatalogQuery { Page = 1, Period = 4, Filter = 3 });
            Wait(() => cards.ItemCount3180 == 30 && cards.Visible && cards.Width > 120 && cards.Height > 60, "production card population");
            check(source.CardsActive3180 && !source.Visible && cards.ContextMenuStrip == source.ContextMenuStrip
                && Enumerable.Range(0, 30).All(i => cards.ItemId3180(i) == ((OnlineSequencerCatalogItem)source.Items[i].Tag).Id),
                "native MIDI cards render canonical OnlineSequencer item identities and retain the real command menu");
            CheckCompactPresentation3180(form, cards, source, check);
            CheckCardMetrics3182(form, cards, source, check);

            int nearEnd = 0;
            source.NearEnd += (sender, args) => nearEnd++;
            ClickCard(cards, 0); PumpMessages(30);
            check(source.SelectedItems.Count == 1 && ReferenceEquals(source.SelectedItems[0], source.Items[0])
                && cards.SelectedIds3180.SequenceEqual(new[] { 4100 }),
                "clicking a production card selects its original native ListViewItem for metadata/import/queue handlers");
            WithModifier(Keys.ControlKey, () => ClickCard(cards, 1));
            check(cards.SelectedIds3180.OrderBy(id => id).SequenceEqual(new[] { 4100, 4101 })
                && Field<Button>(form, "onlineQueueAddButton").Enabled && !Field<Button>(form, "onlineLoad").Enabled,
                "native Ctrl-click preserves two canonical selections and the existing batch-queue/single-open availability");
            ClickCard(cards, 0);
            cards.Focus(); SendKeys.SendWait("+{RIGHT}"); PumpMessages(30);
            check(cards.SelectedIds3180.OrderBy(id => id).SequenceEqual(new[] { 4100, 4101 }),
                "native Shift-arrow extends the card range without starting playback");
            cards.Focus(); SendKeys.SendWait("^a"); PumpMessages(30);
            check(source.SelectedItems.Count == 30 && previewImports == 0 && sessions.Count == 0,
                "native Ctrl+A selects the real loaded page while browsing never creates an audio session");
            Key(cards, Keys.Home); PumpMessages(30);
            int beforePassive = nearEnd;
            cards.Refresh(); cards.Width = Math.Max(120, cards.Width - 1); cards.Parent.PerformLayout(); cards.RefreshItems3180(); PumpMessages(30);
            check(nearEnd == beforePassive, "card paint, resize and data refresh never request a next catalog page");
            Key(cards, Keys.End); PumpMessages(30);
            Rectangle last = cards.GetCardBounds3180(cards.ItemCount3180 - 1);
            check(cards.ScrollOffset3180 > 0 && last.IntersectsWith(cards.ClientRectangle)
                && source.SelectedItems.Count == 1 && ((OnlineSequencerCatalogItem)source.SelectedItems[0].Tag).Id == 4129 && nearEnd > beforePassive,
                "native End reaches/selects the actual last card and only the user gesture raises NearEnd");
            Capture(form, "catalog3180-scrolled-end.png");
            int topId = ((OnlineSequencerCatalogItem)source.VisibleTopItem3180.Tag).Id;
            int oldOffset = cards.ScrollOffset3180;
            cards.RefreshItems3180(); PumpMessages(20);
            check(cards.ScrollOffset3180 == oldOffset && ((OnlineSequencerCatalogItem)source.VisibleTopItem3180.Tag).Id == topId,
                "metadata/data repaint preserves the persisted card viewport anchor");
            Key(cards, Keys.Home); PumpMessages(20);
            int beforeWheel = cards.ScrollOffset3180;
            Wheel(cards, -120); PumpMessages(20);
            check(cards.ScrollOffset3180 > beforeWheel, "native WM_MOUSEWHEEL moves the dark card scrollbar");
            DragScrollToEnd(cards); PumpMessages(20);
            check(cards.GetCardBounds3180(cards.ItemCount3180 - 1).IntersectsWith(cards.ClientRectangle),
                "native scrollbar drag reaches the final card with matching text, paint and hit-test coordinates");
            Key(cards, Keys.Home); PumpMessages(20);

            // Native mutation notifications must update the new surface without
            // calling its RefreshItems helper from the test after each mutation.
            var renamed = (OnlineSequencerCatalogItem)source.Items[0].Tag;
            renamed.Title = "Обновлённое название — проверка кириллицы и длинной строки";
            source.Items[0].Text = renamed.Title;
            PumpMessages(40);
            check(cards.AccessibilityObject.GetChild(0).Name.Contains(renamed.Title),
                "actual metadata row mutation is reflected in card text/accessibility without replacing its model");
            source.SortColumn3180(0); PumpMessages(40);
            check(Field<int>(form, "onlineColumn") == 0 && source.ListViewItemSorter != null
                && Enumerable.Range(0, cards.ItemCount3180).All(i => cards.ItemId3180(i) == ((OnlineSequencerCatalogItem)source.Items[i].Tag).Id),
                "the retained native column-sort handler updates card ordering and canonical IDs together");
            Set(form, "onlineAppending", true);
            Call(form, "ApplyOnlineCatalogPage", Page(2, 4130, 3), new OnlineSequencerCatalogQuery { Page = 2, Period = 4, Filter = 3 });
            Set(form, "onlineAppending", false);
            Wait(() => cards.ItemCount3180 == 33, "appended canonical card page");
            check(Enumerable.Range(0, cards.ItemCount3180).Select(cards.ItemId3180).Distinct().Count() == 33
                && Enumerable.Range(0, 3).All(i => Enumerable.Range(0, 33).Any(j => cards.ItemId3180(j) == 4130 + i)),
                "appending a real catalog page publishes every new unique item without synthetic card data");
            Key(cards, Keys.Home); PumpMessages(30);
            ClickCard(cards, 0); PumpMessages(30);
            string selectedTitle = ((OnlineSequencerCatalogItem)source.SelectedItems[0].Tag).Title;
            int selectedId = ((OnlineSequencerCatalogItem)source.SelectedItems[0].Tag).Id;
            ClickPlay(cards, 0);
            Wait(() => sessions.Count == 1 && sessions[0].Started && Field<bool>(form, "localPreviewSessionStarted"), "actual card preview session");
            Call(form, "UpdateLocalPreviewDisplay"); PumpMessages(40);
            ControlledTransport session = sessions[0];
            CancellationTokenSource owner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
            check(previewImports == 1 && previewAddress.AbsolutePath == "/" + selectedId
                && session.Prepared.Document.TimedNotes.Count == 2 && !Autoplayer.IsPlaying,
                "the card play button invokes the original catalog importer/preparation/session pipeline for its selected source");
            Capture(form, "catalog3180.png");
            ClickPlay(cards, 0); Wait(() => session.IsPaused, "card pause acknowledgement");
            ClickPlay(cards, 0); Wait(() => !session.IsPaused && session.Resumes == 1, "card resume acknowledgement");
            check(sessions.Count == 1 && previewImports == 1 && session.Pauses == 1
                && ReferenceEquals(owner, Field<CancellationTokenSource>(form, "localPreviewCancellation")),
                "repeated play on the active card pauses/resumes the same acknowledged session and CTS");

            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            foreach (ListViewItem row in source.Items) row.Selected = false;
            source.Items[1].Selected = true;
            Call(form, "UpdateLocalPreviewDisplay"); PumpMessages(60);
            check(Convert.ToInt32(Property(form, "NeonPlaybackOrigin3180")) == 6
                && (string)Property(form, "NeonPlaybackTitle3180") == selectedTitle
                && ReferenceEquals(owner, Field<CancellationTokenSource>(form, "localPreviewCancellation"))
                && !owner.IsCancellationRequested && sessions.Count == 1 && !session.Disposed,
                "MIDI preview keeps origin 6, its captured title and the same CTS after opening Studio and selecting another catalog row");
            Capture(form, "catalog3180-playing-from-main.png");
            Pump((Task)Call(form, "StopLocalPreviewAsync"));
            check(session.Disposed && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null,
                "stopping the actual card session waits for audio disposal and releases its CTS owner");

            tabs.SelectedTab = catalog; Key(cards, Keys.Home); PumpMessages(20);
            ClickCard(cards, 0); PumpMessages(20);
            int openRequests = 0;
            cards.OpenRequested3180 += (sender, args) => openRequests++;
            string loadTitle = ((OnlineSequencerCatalogItem)source.SelectedItems[0].Tag).Title;
            DoubleClickCard(cards, 0);
            try
            {
                Wait(() => openRequests == 1 && !Field<bool>(form, "importBusy") && Autoplayer.HasPlayableSong,
                    "double-click real catalog-to-studio import");
            }
            catch (TimeoutException)
            {
                Console.WriteLine("CATALOG_IMPORT_DIAGNOSTIC open_requests=" + openRequests + " authored_http=" + authoredRequests + " browser_fallbacks=" + browserFallbacks
                    + " import_busy=" + Field<bool>(form, "importBusy") + " playable=" + Autoplayer.HasPlayableSong
                    + " load_enabled=" + Field<Button>(form, "onlineLoad").Enabled
                    + " status=" + Field<string>(form, "onlineFullStatus"));
                throw;
            }
            Pump(Field<Task>(form, "onlineCatalogReadTask"));
            check(openRequests == 1 && authoredRequests == 2 && browserFallbacks == 0 && Autoplayer.CaptureDocument().TimedNotes.Count == 2
                && Field<string>(form, "lastLoadedSongTitle") == loadTitle,
                "native card double-click invokes the real catalog import controller once and imports the authored sequence into Studio");
            check(keyboard.Calls == 0 && midi.Calls == 0,
                "catalog browsing, audition and import never emit game keys or open a MIDI output device");
        }
        finally
        {
            foreach (var session in sessions) session.Release();
            if (form != null && !form.IsDisposed)
            {
                try { Pump((Task)Call(form, "StopManagedPlaybackAsync")); } catch { }
                try { Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); } catch (ObjectDisposedException) { }
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                form.Hide(); form.Dispose();
            }
            originalClient?.Dispose(); authoredClient?.Dispose();
            Autoplayer.RestoreDocument(savedDocument); Autoplayer.KeyboardSink = savedKeyboard; Autoplayer.MidiSink = savedMidi;
            foreach (var entry in savedSettings) entry.Key.SetValue(settings, entry.Value, null);
            GraphicalUserInterface.CatalogPersistenceDefault = savedCache; VirtualPianoImporter.BrowserHtmlFetcher = browserBinding;
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile);
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", oldOffline);
            try { if (Directory.Exists(directory)) Directory.Delete(directory, true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }

    private static void CheckCompactPresentation3180(GraphicalUserInterface form, StudioCatalogCards3180 cards,
        CatalogSongListView source, Action<bool, string> check)
    {
        cards.Focus(); PumpMessages(20);
        var root = Field<Panel>(form, "onlineCompactRoot3180");
        var header = Field<Panel>(form, "onlineCompactHeader3180");
        var body = Field<Panel>(form, "onlineCompactBody3180");
        var footer = Field<Panel>(form, "onlineCompactFooter3180");
        var search = Field<Control>(form, "onlineSearch");
        var find = Field<Button>(form, "onlineSearchButton");
        var more = Field<Button>(form, "onlineCompactMore3180");
        var filter = Field<Button>(form, "onlineCompactFilters3180");
        var back = Field<Button>(form, "onlineCompactBack3180");
        var searchHint = Field<Label>(form, "onlineCompactSearchHint3180");
        ListViewItem first = source.Items[0];
        check(root.Visible && header.Contains(search) && find.Visible && body.Contains(cards)
            && searchHint.Visible && searchHint.Parent.Controls.GetChildIndex(searchHint) == 0
            && footer.Contains(Field<Label>(form, "onlineStatus")) && !Field<Control>(form, "onlinePlayerBar312").Visible
            && header.Bottom <= body.Top && body.Bottom <= footer.Top && footer.Bottom <= root.ClientSize.Height,
            "compact catalog uses its real search/cards/status and one shared player with no overlapping content rows");

        MouseClick(more, new Point(more.Width / 2, more.Height / 2));
        var actions = Field<ContextMenuStrip>(form, "onlineCompactMoreMenu3180");
        var selection = actions.Items["catalog.selection.actions"] as ToolStripMenuItem;
        check(actions.Visible && selection != null && selection.DropDownItems.OfType<ToolStripMenuItem>().Count() == 7
            && actions.Items["catalog.import"] != null && actions.Items["catalog.downloads"] != null
            && actions.Items["catalog.preview.version"] != null && actions.Items["catalog.loaded.order"] != null
            && actions.Items["catalog.recovery"] != null && source.ContextMenuStrip.Items["catalog.site"] != null,
            "the compact native More menu retains all seven selection actions, import, queue, sound version, sort and recovery");
        Capture(form, "catalog3180-menu.png", actions);
        actions.Close();
        MouseClick(filter, new Point(filter.Width / 2, filter.Height / 2));
        var filters = Field<ContextMenuStrip>(form, "onlineCompactFilterMenu3180");
        var sort = (ToolStripMenuItem)filters.Items["catalog.filter.sort"];
        var period = (ToolStripMenuItem)filters.Items["catalog.filter.period"];
        var authors = (ToolStripMenuItem)filters.Items["catalog.filter.authors"];
        check(filters.Visible && ((ToolStripMenuItem)sort.DropDownItems[Field<ComboBox>(form, "onlineSort").SelectedIndex]).Checked
            && ((ToolStripMenuItem)period.DropDownItems[Field<ComboBox>(form, "onlinePeriod").SelectedIndex]).Checked
            && ((ToolStripMenuItem)authors.DropDownItems[Field<ComboBox>(form, "onlineFilter").SelectedIndex]).Checked
            && filters.Items["catalog.search.history"] != null && filters.Items["catalog.filter.reset"] != null
            && filters.Items["catalog.pages.append"] != null,
            "compact filter submenus reflect the canonical query controls and preserve history/reset/page-append access");
        filters.Close();

        const string searchPrefix = "Широкая кириллица & пианино ";
        string longQuery = searchPrefix + new string('Ш', 200 - searchPrefix.Length);
        Field<CatalogSearchHistory3130>(form, "onlineSearchHistory3130").Remember(
            new OnlineSequencerCatalogQuery { Search = longQuery, Sort = 1, Period = 4, Filter = 3, Page = 1 });
        Call(form, "RefreshOnlineRecentSearches3130");
        MouseClick(filter, new Point(filter.Width / 2, filter.Height / 2));
        var history = (ToolStripMenuItem)filters.Items["catalog.search.history"];
        history.ShowDropDown(); PumpMessages(40);
        var recent = (ToolStripMenuItem)history.DropDownItems[0];
        check(history.DropDown.Visible && Screen.FromControl(form).WorkingArea.Contains(history.DropDown.Bounds)
            && recent.AccessibleName.Contains(longQuery) && recent.ToolTipText.Contains(longQuery)
            && ReferenceEquals(source.Items[0], first),
            "a real 200-character Cyrillic search stays complete in history while its native submenu fits the screen");
        Capture(form, "catalog3180-history-menu.png", filters, history.DropDown);
        history.HideDropDown(); filters.Close();

        MouseClick(more, new Point(more.Width / 2, more.Height / 2));
        actions.Items["catalog.details"].PerformClick(); actions.Close(); PumpMessages(30);
        var details = Field<Control>(form, "onlineCard");
        check(details.Visible && back.Visible && !cards.Visible
            && details.Contains(Field<Button>(form, "onlineLoad")) && Field<Button>(form, "onlineCardPreviewButton").Visible
            && Field<Button>(form, "onlineAddToPlaylist").Visible && ReferenceEquals(source.Items[0], first),
            "expanded details reuse the real metadata/actions while preserving canonical catalog rows");
        Capture(form, "catalog3180-details.png");
        MouseClick(back, new Point(back.Width / 2, back.Height / 2));
        MouseClick(more, new Point(more.Width / 2, more.Height / 2));
        actions.Items["catalog.import"].PerformClick(); actions.Close(); PumpMessages(30);
        bool importReachable = Field<Control>(form, "onlineCompactImport3180").Visible
            && Field<Control>(form, "onlineUrl").Visible && Field<Button>(form, "onlineOpenFile").Visible;
        MouseClick(back, new Point(back.Width / 2, back.Height / 2)); PumpMessages(30);
        check(importReachable && cards.Visible && !back.Visible && ReferenceEquals(source.Items[0], first)
            && source.Items.Count == 30,
            "expanded import exposes the original URL/file controls and Back restores all existing cards without reloading");

        Size priorSize = form.Size;
        form.Size = new Size(1366, 768); PumpMessages(60);
        Rectangle firstCard = cards.GetCardBounds3180(0);
        check(root.Visible && find.Visible && more.Visible && filter.Visible && search.Visible
            && cards.ClientRectangle.Contains(firstCard) && header.Bottom <= body.Top && body.Bottom <= footer.Top
            && footer.Bottom <= root.ClientSize.Height && header.ClientRectangle.Contains(more.Bounds)
            && CompactIconsFit3180(find, more, Field<Button>(form, "onlinePrevious"), Field<Button>(form, "onlineNext"), Field<Button>(form, "onlineCancel")),
            "at 1366x768 the compact catalog keeps search/actions/footer, real icon bounds and at least one complete actual card visible");
        Capture(form, "catalog3180-compact-1366.png");
        form.Size = priorSize; PumpMessages(40); cards.Focus();

        // Component fallback for an atypically short center: keep the actual
        // child controls reachable through its native scrolling viewport.
        DockStyle priorDock = root.Dock; Rectangle priorBounds = root.Bounds;
        root.Dock = DockStyle.None; root.Height = 80;
        Call(form, "ArrangeCompactOnlineCatalog3180"); PumpMessages(30);
        root.AutoScrollPosition = new Point(0, int.MaxValue);
        Call(form, "ArrangeCompactOnlineCatalog3180"); PumpMessages(30);
        check(root.AutoScroll && root.VerticalScroll.Visible && footer.Top >= 0
            && footer.Bottom <= root.ClientSize.Height && cards.Height >= 80
            && ReferenceEquals(source.Items[0], first) && CompactIconsFit3180(Field<Button>(form, "onlineNext")),
            "an unusually short catalog center scrolls to its real page controls without collapsing the card surface or losing rows");
        Capture(form, "catalog3180-tiny-scroll.png");
        root.AutoScrollPosition = Point.Empty; root.Bounds = priorBounds; root.Dock = priorDock;
        root.Parent.PerformLayout(); Call(form, "ArrangeCompactOnlineCatalog3180"); PumpMessages(40); cards.Focus();
    }

    private static void CheckCardMetrics3182(GraphicalUserInterface form, StudioCatalogCards3180 cards,
        CatalogSongListView source, Action<bool, string> check)
    {
        Size old = form.Size; int oldScale = StudioTheme.TextScalePercent;
        var known = (OnlineSequencerCatalogItem)source.Items[0].Tag;
        var zero = (OnlineSequencerCatalogItem)source.Items[1].Tag;
        var absent = (OnlineSequencerCatalogItem)source.Items[2].Tag;
        check(known.HasDownloads && known.Downloads == 1234567 && zero.HasDownloads && zero.Downloads == 0 && !absent.HasDownloads,
            "3182 canonical catalog items distinguish a real count, real zero and missing downloads");
        check(cards.MetricTexts3182(0).SequenceEqual(new[] { "Нот: 2", "Скач.: " + 1234567.ToString("N0") })
            && cards.MetricTexts3182(1)[1] == "Скач.: 0" && cards.MetricTexts3182(2)[1] == "Скач.: —"
            && cards.AccessibilityObject.GetChild(0).Name.Contains("Скачиваний: " + 1234567.ToString("N0"))
            && cards.AccessibilityObject.GetChild(2).Name.Contains("Скачивания: нет данных")
            && cards.AccessibilityObject.GetChild(2).Name.Contains(absent.Plays.ToString("N0") + " прослушиваний"),
            "3182 card numbers and full accessible description never label plays as downloads");
        int originalNotes = known.Notes;
        try
        {
            known.Notes = int.MaxValue;
            foreach (var profile in new[] { new[] { 1920, 1080, 100 }, new[] { 1366, 768, 100 }, new[] { 1366, 768, 125 }, new[] { 1024, 640, 125 } })
            {
                StudioTheme.SetTextScale(profile[2]);
                StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
                form.Size = new Size(profile[0], profile[1]); PumpMessages(50);
                Key(cards, Keys.Home);
                Rectangle card = cards.GetCardBounds3180(0), play = cards.GetPlayBounds3180(0);
                var metrics = cards.GetMetricBounds3182(0);
                var display = cards.MetricDisplayTexts3182(0);
                bool fit = metrics.Length == 2 && metrics.All(r => r.Width > 0 && r.Height > 0 && card.Contains(r)
                    && !r.IntersectsWith(play)) && !metrics[0].IntersectsWith(metrics[1]);
                using (var font = StudioFonts3180.Regular(12 * StudioTheme.DpiScale(cards)))
                    for (int i = 0; i < metrics.Length; i++)
                        fit &= TextRenderer.MeasureText(display[i], font, Size.Empty, TextFormatFlags.NoPadding
                            | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width <= metrics[i].Width - StudioVisuals312.Scale(12, StudioTheme.DpiScale(cards));
                check(fit && cards.AccessibilityObject.GetChild(0).Name.Contains(int.MaxValue.ToString("N0") + " нот"),
                    "3182 two metric pills and existing Play hit target fit even for large exact counts at " +
                    profile[0] + "x" + profile[1] + "/" + profile[2] + "%");
                Capture(form, "catalog-metrics3182-" + profile[0] + "-" + profile[2] + ".png");
            }
        }
        finally
        {
            known.Notes = originalNotes; StudioTheme.SetTextScale(oldScale);
            StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39"); form.Size = old;
            PumpMessages(50); Key(cards, Keys.Home);
        }
    }

    private static bool CompactIconsFit3180(params Button[] buttons)
    {
        foreach (var button in buttons.Cast<StudioButton>())
            using (Graphics graphics = button.CreateGraphics())
            {
                var content = button.GetContentLayout3151(graphics);
                if (content.IconBounds.Width < 16 || content.IconBounds.Height < 16
                    || !button.ClientRectangle.Contains(content.IconBounds)) return false;
            }
        return true;
    }

    private static OnlineSequencerCatalogPage Page(int page, int first, int count)
    {
        var value = new OnlineSequencerCatalogPage { Page = page, HasMore = false, LoadMethod = "Authored native regression fixture" };
        for (int i = 0; i < count; i++) value.Items.Add(new OnlineSequencerCatalogItem
        {
            Id = first + i, Title = "Композиция " + (first + i) + (i % 5 == 0 ? " — клавиатурное пианино, длинное название" : ""),
            Author = "Автор " + (i + 1), Duration = "0:08", Notes = 2, Plays = i + 1,
            Downloads = i % 3 == 0 ? 1234567 : 0, HasDownloads = i % 3 != 2
        });
        return value;
    }
    private static void ClickCard(StudioCatalogCards3180 cards, int index)
    { Rectangle r = cards.GetCardBounds3180(index); MouseClick(cards, new Point(r.X + Math.Min(70, Math.Max(4, r.Width / 3)), r.Y + Math.Min(18, Math.Max(4, r.Height / 3)))); }
    private static void ClickPlay(StudioCatalogCards3180 cards, int index)
    { Rectangle r = cards.GetPlayBounds3180(index); MouseClick(cards, new Point(r.X + r.Width / 2, r.Y + r.Height / 2)); }
    private static void MouseClick(Control control, Point point)
    {
        control.Focus(); SendMessage(control.Handle, 0x0201, new IntPtr(1), Pack(point));
        SendMessage(control.Handle, 0x0202, IntPtr.Zero, Pack(point)); PumpMessages(20);
    }
    private static void DoubleClickCard(StudioCatalogCards3180 cards, int index)
    {
        Rectangle r = cards.GetCardBounds3180(index); Point point = new Point(r.X + 60, r.Y + 18);
        SendMessage(cards.Handle, 0x0203, new IntPtr(1), Pack(point));
        SendMessage(cards.Handle, 0x0202, IntPtr.Zero, Pack(point)); PumpMessages(20);
    }
    private static void Key(Control control, Keys key)
    {
        control.Focus(); SendMessage(control.Handle, 0x0100, new IntPtr((int)key), IntPtr.Zero);
        SendMessage(control.Handle, 0x0101, new IntPtr((int)key), IntPtr.Zero); PumpMessages(20);
    }
    private static void Wheel(Control control, int delta)
    {
        Point point = control.PointToScreen(new Point(control.Width / 2, control.Height / 2));
        SendMessage(control.Handle, 0x020A, new IntPtr(delta << 16), Pack(point));
    }
    private static void DragScrollToEnd(Control control)
    {
        Point start = new Point(control.Width - 8, 12), end = new Point(control.Width - 8, Math.Max(13, control.Height - 10));
        SendMessage(control.Handle, 0x0201, new IntPtr(1), Pack(start));
        SendMessage(control.Handle, 0x0200, new IntPtr(1), Pack(end));
        SendMessage(control.Handle, 0x0202, IntPtr.Zero, Pack(end));
    }
    private static void WithModifier(Keys key, Action action)
    {
        keybd_event((byte)key, 0, 0, UIntPtr.Zero); PumpMessages(30);
        try { action(); } finally { keybd_event((byte)key, 0, 2, UIntPtr.Zero); PumpMessages(30); }
    }
    private static IntPtr Pack(Point point) { return new IntPtr((point.Y << 16) | (point.X & 0xffff)); }
    private static void Capture(Form form, string name, params ToolStripDropDown[] menus)
    {
        string folder = Environment.GetEnvironmentVariable("PIANINO_NEON3180_SCREENSHOTS");
        if (string.IsNullOrEmpty(folder)) return;
        Directory.CreateDirectory(folder);
        if (menus.Length == 0) form.Activate();
        form.Refresh(); PumpMessages(80);
        Rectangle requested = form.Bounds;
        foreach (var menu in menus) if (menu.Visible) requested = Rectangle.Union(requested, menu.Bounds);
        Rectangle bounds = Rectangle.Intersect(requested, Screen.FromControl(form).Bounds);
        if (bounds.Width <= 0 || bounds.Height <= 0) throw new InvalidOperationException("No native desktop capture bounds.");
        using (var bitmap = new Bitmap(bounds.Width, bounds.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(bounds.Location, Point.Empty, bounds.Size);
            bitmap.Save(Path.Combine(folder, name), ImageFormat.Png);
        }
    }
    private static object Property(object target, string name)
    {
        var property = target.GetType().GetProperty(name, BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
        if (property == null) throw new MissingMemberException(target.GetType().Name, name);
        return property.GetValue(target, null);
    }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, BindingFlags.Instance | BindingFlags.NonPublic).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args)
    {
        var method = target.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance);
        if (method == null) throw new MissingMethodException(target.GetType().Name, name);
        try { return method.Invoke(target, args); } catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static void Pump(Task task) { if (task == null) return; Wait(() => task.IsCompleted, "catalog task completion"); task.GetAwaiter().GetResult(); PumpMessages(20); }
    private static void Wait(Func<bool> ready, string description)
    {
        var watch = Stopwatch.StartNew();
        while (!ready()) { if (watch.ElapsedMilliseconds > 15000) throw new TimeoutException(description); Application.DoEvents(); Thread.Sleep(2); }
        Application.DoEvents();
    }
    private static void PumpMessages(int milliseconds)
    { var watch = Stopwatch.StartNew(); while (watch.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(1); } }
    private static byte[] Sequence() { return Join(Message(1, new byte[] { 8, 120 }), Note(60, 0, 24), Note(64, 32, 32)); }
    private static byte[] Note(byte pitch, float time, float length)
    { return Message(2, Join(new byte[] { 8, pitch, 21 }, BitConverter.GetBytes(time), new byte[] { 29 }, BitConverter.GetBytes(length), new byte[] { 45 }, BitConverter.GetBytes(1f))); }
    private static byte[] Message(int field, byte[] value) { return Join(new byte[] { (byte)((field << 3) | 2), (byte)value.Length }, value); }
    private static byte[] Join(params byte[][] parts)
    { using (var stream = new MemoryStream()) { foreach (var part in parts) stream.Write(part, 0, part.Length); return stream.ToArray(); } }
    private sealed class AuthoredHttp : HttpMessageHandler
    {
        private readonly Func<HttpRequestMessage, CancellationToken, HttpResponseMessage> response;
        internal AuthoredHttp(Func<HttpRequestMessage, CancellationToken, HttpResponseMessage> response) { this.response = response; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
        { token.ThrowIfCancellationRequested(); return Task.FromResult(response(request, token)); }
    }
    private sealed class ControlledTransport : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal PreparedSongDocument Prepared;
        internal bool Started, Disposed;
        internal int Pauses, Resumes;
        public double PositionMs { get; set; }
        public double DurationMs { get; set; } = 8000;
        public bool IsPaused { get; private set; }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument document, CancellationToken token) { return PlayFromAsync(document, 0, false, token); }
        public Task PlayFromAsync(PreparedSongDocument document, double position, CancellationToken token) { return PlayFromAsync(document, position, false, token); }
        public Task PlayFromAsync(PreparedSongDocument document, double position, bool paused, CancellationToken token)
        {
            Prepared = document; Started = true; PositionMs = position; IsPaused = paused;
            registration = token.Register(() => finished.TrySetCanceled()); return finished.Task;
        }
        public Task PauseAsync() { Pauses++; IsPaused = true; return Task.CompletedTask; }
        public Task ResumeAsync() { Resumes++; IsPaused = false; return Task.CompletedTask; }
        public Task SeekAsync(double position) { PositionMs = Math.Max(0, Math.Min(DurationMs, position)); return Task.CompletedTask; }
        internal void Release() { finished.TrySetCanceled(); }
        public void Dispose() { Disposed = true; registration.Dispose(); }
    }
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Catalog must not emit game keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class NoMidi : IMidiSink
    {
        internal int Calls;
        public void Open(int deviceId) { Calls++; throw new InvalidOperationException("Catalog must not open a MIDI port."); }
        public void Send(int status, int data1, int data2) { Calls++; }
        public void Close() { Calls++; }
    }
    [DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] private static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
}
