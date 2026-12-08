using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Actual owned surfaces and native child controls. The outer harness must use
// an isolated profile. This checks paint/layout contracts, not compositor frame
// pacing or the appearance of Windows running inside the game.
internal static class StudioPainting3163GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private static readonly MethodInfo GetStyle = typeof(Control).GetMethod("GetStyle", Private);
    private const ControlStyles PaintStyles = ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint
        | ControlStyles.OptimizedDoubleBuffer;

    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Painting cannot inject keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    private sealed class NoUpdateNetwork : IAutomaticUpdateTransport
    {
        internal int Calls;
        public Task<SignedUpdateFeed> CheckAsync(string url, string key, CancellationToken token)
        { Calls++; throw new InvalidOperationException("Painting cannot check an update channel."); }
        public Task<string> DownloadAsync(UpdateFeed feed, string directory, CancellationToken token, IProgress<UpdateProgress> progress)
        { Calls++; throw new InvalidOperationException("Painting cannot download a release."); }
    }

    private sealed class WindowCatalog : IPlaybackWindowCatalog
    {
        internal int Reads;
        internal readonly PlaybackWindowChoice Choice = new PlaybackWindowChoice
            { Handle = new IntPtr(735931), ProcessId = 735931, ProcessName = "fixture", Title = "Проверка выбора окна" };
        public PlaybackWindowChoice[] GetAvailableWindows() { Reads++; return new[] { Choice }; }
    }

    internal static void Run(Action<bool, string> check)
    {
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0)
            .ToDictionary(p => p, p => p.GetValue(settings, null));
        var document = Autoplayer.CaptureDocument(); var previousSink = Autoplayer.KeyboardSink;
        bool compact = StudioTheme.Compact;
        int scale = StudioTheme.TextScalePercent;
        bool prefetch = GraphicalUserInterface.BackgroundPrefetchDefault, persistence = GraphicalUserInterface.CatalogPersistenceDefault;
        string offline = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA");
        var sink = new NoInput(); int audioCalls = 0;
        try
        {
            GraphicalUserInterface.BackgroundPrefetchDefault = GraphicalUserInterface.CatalogPersistenceDefault = false;
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            settings.DraftNotation = ""; settings.Save();
            Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = sink;
            CheckLazySurfaces(check);
            using (var form = new GraphicalUserInterface())
            {
                Field<IDisposable>(form, "gkh").Dispose();
                Field<IDisposable>(form, "automaticUpdates").Dispose();
                Set(form, "onlineAutomaticEnabled", false);
                Field<System.Windows.Forms.Timer>(form, "diagnosticTimer").Stop();
                Field<System.Windows.Forms.Timer>(form, "studioStateTimer").Stop();
                form.PreviewSessionFactory = () => { audioCalls++; throw new InvalidOperationException("Painting cannot start audio."); };
                var native = Descendants(form).Where(c => c is TextBoxBase || c is ComboBox || c is ListBox)
                    .ToDictionary(c => c, StyleSignature);
                check(native.Keys.OfType<RichTextBox>().Any() && native.Keys.OfType<ComboBox>().Any(),
                    "painting coverage includes the actual native notation editor and input selectors");
                CheckOwnedSurfaces(form, check, "constructed");
                form.ClientSize = new Size(1180, 720); form.Show(); Settle(form);
                long revision = Autoplayer.CurrentDocumentRevision;
                var tabs = Field<TabControl>(form, "tabControl1");
                var navigation = Field<Array>(form, "studioNavigation").Cast<StudioNavigationButton>().ToArray();
                check(tabs.TabCount == 9 && navigation.Length == 9,
                    "painting checks visit the eight existing pages and the appended song recognition page");

                // A no-op section refresh formerly invalidated every tile even
                // though Selected already invalidates only a changed tile.
                int invalidations = 0;
                InvalidateEventHandler invalidated = (sender, args) => invalidations++;
                foreach (var button in navigation) button.Invalidated += invalidated;
                try
                {
                    for (int refresh = 0; refresh < 20; refresh++) Call(form, "UpdateStudioNavigation");
                    check(invalidations == 0,
                        "twenty unchanged section refreshes do not invalidate the whole navigation rail");
                }
                finally { foreach (var button in navigation) button.Invalidated -= invalidated; }
                CheckNavigationChanges(form, tabs, navigation, check);
                CheckSettingsNavigation(form, check);
                CheckQueueFirstLayout(form, check);

                foreach (int percent in new[] { 100, 110, 125 })
                {
                    StudioTheme.SetTextScale(percent);
                    foreach (bool density in new[] { false, true })
                    {
                        StudioTheme.Compact = density;
                        StudioTheme.Apply(form);
                        var heights = navigation.Select(button => button.Height).ToArray();
                        int densityInvalidations = 0;
                        InvalidateEventHandler densityChanged = (sender, args) => densityInvalidations++;
                        foreach (var button in navigation) button.Invalidated += densityChanged;
                        try { Call(form, "ApplyStudioDensity39"); }
                        finally { foreach (var button in navigation) button.Invalidated -= densityChanged; }
                        Settle(form);
                        string scenario = percent + "% " + (density ? "compact" : "comfortable");
                        check(navigation.Select((button, item) => button.Height == heights[item]).All(value => value)
                            || densityInvalidations > 0,
                            scenario + ": a changed navigation height schedules paint through its resize contract");
                        CheckOwnedSurfaces(form, check, scenario);
                        bool selection = true, geometry = true, parkingHidden = true;
                        int geometryEvents = 0;
                        for (int index = 0; index < tabs.TabCount; index++)
                        {
                            tabs.SelectedIndex = index; Settle(form);
                            selection &= navigation.Select((button, item) => button.Selected == (item == index)).All(value => value);
                            parkingHidden &= !Field<Panel>(form, "legacySettingsParking311").Visible;
                            var observed = Descendants(form).Where(c => c.Visible).Concat(new Control[] { form }).ToArray();
                            var bounds = observed.ToDictionary(c => c, c => c.Bounds);
                            EventHandler changed = (sender, args) => geometryEvents++;
                            foreach (var control in observed) { control.LocationChanged += changed; control.SizeChanged += changed; }
                            try
                            {
                                // Real paint dispatch, with no data or geometry
                                // changes and no message-pump delay between paints.
                                for (int paint = 0; paint < 3; paint++) { form.Invalidate(true); form.Update(); }
                                geometry &= bounds.All(item => item.Key.Bounds == item.Value);
                            }
                            finally
                            {
                                foreach (var control in observed) { control.LocationChanged -= changed; control.SizeChanged -= changed; }
                            }
                        }
                        check(selection, scenario + ": selecting each page updates exactly the corresponding navigation state");
                        check(geometry && geometryEvents == 0,
                            scenario + ": repeated actual repaints preserve every visible control rectangle on all eight pages");
                        check(parkingHidden,
                            scenario + ": the parked legacy settings never become visible during page changes or repaints");
                        check(native.All(item => !item.Key.IsDisposed && StyleSignature(item.Key) == item.Value),
                            scenario + ": native text, notation and list/input controls retain their original painting styles");
                    }
                }
                CheckUpdateRows(form, check);
                CheckGameWindowPicker(form, check);
                CheckPinnedCatalogFooter(form, check);
                StudioInlineDialogs3163GuiRegressionTests.Run(form, check);
                check(Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying && sink.Calls == 0 && audioCalls == 0,
                    "all paint, text-scale, density and page transitions preserve the composition without keyboard or audio output");
                form.Close();
            }
            StudioStartup3163GuiRegressionTests.Run(check);
            StudioSecondaryDialogs3163GuiRegressionTests.Run(check);
            check(sink.Calls == 0 && audioCalls == 0,
                "startup and secondary-dialog checks complete without external keyboard or audio output");
        }
        finally
        {
            StudioTheme.SetTextScale(scale); StudioTheme.Compact = compact;
            GraphicalUserInterface.BackgroundPrefetchDefault = prefetch; GraphicalUserInterface.CatalogPersistenceDefault = persistence;
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", offline);
            Autoplayer.KeyboardSink = previousSink; Autoplayer.RestoreDocument(document);
            foreach (var item in savedSettings) item.Key.SetValue(settings, item.Value, null);
            settings.Save();
        }
    }

    private static void CheckPinnedCatalogFooter(GraphicalUserInterface form, Action<bool, string> check)
    {
        int originalScale = StudioTheme.TextScalePercent; bool originalDensity = StudioTheme.Compact;
        Size originalSize = form.Size;
        var tabs = Field<TabControl>(form, "tabControl1"); TabPage previousPage = tabs.SelectedTab;
        var page = Field<TabPage>(form, "MidiFilesTabPage");
        var root = Field<Panel>(form, "onlineCompactRoot3180");
        var header = Field<Panel>(form, "onlineCompactHeader3180");
        var body = Field<Panel>(form, "onlineCompactBody3180");
        var footer = Field<Panel>(form, "onlineCompactFooter3180");
        string previousStatus = Field<string>(form, "onlineFullStatus");
        int previousExpansion = Field<int>(form, "onlineCompactExpansion3180");
        try
        {
            tabs.SelectedTab = page;
            Call(form, "SetOnlineStatus", "Каталог временно недоступен: сервер не ответил. Сохранённые композиции доступны; попробуйте обновить или открыть сайт.", true);
            foreach (int percent in new[] { 100, 125 })
            foreach (bool compact in new[] { false, true })
            foreach (int width in new[] { 1024, 1180 })
            foreach (bool import in new[] { false, true })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Compact = compact; StudioTheme.Apply(form);
                Call(form, "ApplyStudioDensity39"); form.Size = new Size(width, 740);
                if (Field<int>(form, "onlineCompactExpansion3180") != 0) CatalogUi3180Fixture.Back(form);
                root.AutoScrollPosition = Point.Empty; Call(form, "ArrangeCatalogViewport312"); Settle(form);
                string scenario = "catalog footer " + percent + "% " + (compact ? "compact" : "normal")
                    + " width=" + width + " import=" + import;
                ContextMenuStrip menu = CatalogUi3180Fixture.OpenMore(form);
                bool recovery = CatalogUi3180Fixture.ShowItem(menu, "catalog.status").Owner.Visible
                    && CatalogUi3180Fixture.Item(menu, "catalog.recovery.saved").Available
                    && CatalogUi3180Fixture.Item(menu, "catalog.recovery.site").Available
                    && CatalogUi3180Fixture.Item(menu, "catalog.reload").Available;
                menu.Close();
                if (import)
                {
                    CatalogUi3180Fixture.Import(form); Settle(form);
                    Control url = Field<Control>(form, "onlineUrl"); CatalogUi3180Fixture.Reach(url);
                    check(Field<Control>(form, "onlineCompactImport3180").Visible && NeonUiTestRoutes3180.FullyVisible(url),
                        scenario + ": the actual Import menu exposes its URL input through the inner scrollbar");
                }
                if (root.AutoScroll && root.VerticalScroll.Visible) CatalogUi3180Fixture.ScrollToEnd(root);
                else CatalogUi3180Fixture.Reach(footer);
                bool onscreen = NeonUiTestRoutes3180.FullyVisible(footer)
                    && NeonUiTestRoutes3180.FullyVisible(Field<Control>(form, "onlineStatus"))
                    && NeonUiTestRoutes3180.Named<Control>(form, "NeonGlobalTransport3180").Visible && recovery;
                check(onscreen, scenario + ": shared player and compact status remain visible; full status, reload and recovery have reachable native menu actions");
                var actions = footer.Controls.OfType<StudioButton>().Concat(header.Controls.OfType<StudioButton>()).Where(button => button.Visible).ToArray();
                check(actions.All(ActualCaptionFits3163), scenario + ": compact header and footer action captions fit their actual rendered text bounds");
                bool bounded = !page.HorizontalScroll.Visible && !root.HorizontalScroll.Visible
                    && page.ClientRectangle.Contains(root.Bounds) && header.Bottom <= body.Top && body.Bottom <= footer.Top
                    && body.Height >= (int)Math.Round(88 * StudioTheme.DpiScale(form));
                check(bounded, scenario + ": header, usable content and footer retain separate width-bounded space, including native tiny-window scrolling");
                Rectangle fixedBefore = footer.RectangleToScreen(footer.ClientRectangle);
                Point outerScrollBefore = root.AutoScrollPosition;
                Rectangle rootBoundsBefore = root.RectangleToScreen(root.ClientRectangle);
                bool captureScroll = root.VerticalScroll.Visible;
                if (captureScroll) CaptureCatalogFooter3180(form, percent, compact, width, import, "before");
                var inner = Field<Panel>(form, "onlineCompactImport3180");
                if (import && inner.VerticalScroll.Visible) CatalogUi3180Fixture.ScrollToEnd(inner);
                Settle(form);
                Rectangle fixedAfter = footer.RectangleToScreen(footer.ClientRectangle);
                Console.WriteLine("CATALOG_FOOTER_SCROLL " + scenario + " before=" + fixedBefore + " after=" + fixedAfter
                    + " outer_before=" + outerScrollBefore + " outer_after=" + root.AutoScrollPosition
                    + " root_before=" + rootBoundsBefore + " root_after=" + root.RectangleToScreen(root.ClientRectangle)
                    + " outer_min=" + root.AutoScrollMinSize + " inner=" + inner.ClientSize
                    + " inner_min=" + inner.AutoScrollMinSize + " inner_scroll=" + inner.AutoScrollPosition
                    + " outer_v=" + root.VerticalScroll.Visible + " inner_v=" + inner.VerticalScroll.Visible);
                if (captureScroll || fixedBefore != fixedAfter) CaptureCatalogFooter3180(form, percent, compact, width, import, "after");
                check(fixedBefore == fixedAfter
                    && (!import || inner.AutoScrollMinSize.Height <= inner.ClientSize.Height
                        || inner.VerticalScroll.Visible && inner.AutoScrollPosition.Y < 0),
                    scenario + ": scrolling expanded import content preserves the independent compact status footer");
                if (captureScroll)
                {
                    // A user-owned scroll position must not disable native
                    // focus reveal when the user moves to another input.
                    Control contentInput = import ? Field<Control>(form, "onlineUrl") : Field<Control>(form, "onlineCards3180");
                    bool contentFocused = contentInput.Focus(); Settle(form);
                    var search = Field<TextBox>(form, "onlineSearch");
                    bool searchFocused = search.Focus(); Settle(form);
                    bool searchRevealed = NeonUiTestRoutes3180.FullyVisible(search);
                    CatalogUi3180Fixture.ScrollToEnd(root);
                    Point bottomImmediately = root.AutoScrollPosition;
                    Control capturedFocus = Field<Control>(root, "focusAtUserScroll3180");
                    Control capturedActive = Field<Control>(root, "activeAtUserScroll3180");
                    Settle(form);
                    bool footerPreserved = root.AutoScrollPosition == outerScrollBefore
                        && footer.RectangleToScreen(footer.ClientRectangle) == fixedBefore
                        && NeonUiTestRoutes3180.FullyVisible(footer);
                    Console.WriteLine("CATALOG_FOCUS_SCROLL " + scenario + " content_focus=" + contentFocused
                        + " search_focus=" + searchFocused + " search_visible=" + searchRevealed
                        + " captured_focus=" + (capturedFocus == null ? "<none>" : capturedFocus.Name + ":" + capturedFocus.GetType().Name)
                        + " captured_active=" + (capturedActive == null ? "<none>" : capturedActive.Name + ":" + capturedActive.GetType().Name)
                        + " bottom_immediate=" + bottomImmediately + " bottom=" + root.AutoScrollPosition
                        + " footer=" + footer.RectangleToScreen(footer.ClientRectangle));
                    if (!footerPreserved) CaptureCatalogFooter3180(form, percent, compact, width, import, "focus-after");
                    check(contentFocused && searchFocused && searchRevealed && footerPreserved,
                        scenario + ": a new input focus reveals Search while a subsequent explicit native scroll keeps the complete footer through layout");
                }
            }
        }
        finally
        {
            StudioTheme.SetTextScale(originalScale); StudioTheme.Compact = originalDensity; StudioTheme.Apply(form);
            Call(form, "ApplyStudioDensity39"); form.Size = originalSize;
            Call(form, "SetCompactCatalogExpansion3180", previousExpansion);
            Call(form, "SetOnlineStatus", previousStatus, false);
            root.AutoScrollPosition = Point.Empty; Call(form, "ArrangeCatalogViewport312");
            tabs.SelectedTab = previousPage; Settle(form);
        }
    }

    private static void CaptureCatalogFooter3180(GraphicalUserInterface form, int percent, bool compact, int width, bool import, string state)
    {
        string evidence = Environment.GetEnvironmentVariable("PIANINO_CATALOG_HEADER_EVIDENCE");
        if (string.IsNullOrWhiteSpace(evidence)) return;
        Directory.CreateDirectory(evidence);
        using (var image = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(image))
                graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, image.Size);
            image.Save(Path.Combine(evidence, "catalog-footer-" + percent + "-" + width + "-"
                + (compact ? "compact" : "normal") + "-" + (import ? "import" : "cards") + "-" + state + ".png"),
                System.Drawing.Imaging.ImageFormat.Png);
        }
    }

    private static bool ActualCaptionFits3163(StudioButton button)
    {
        using (var graphics = button.CreateGraphics())
        {
            var content = button.GetContentLayout3151(graphics);
            bool wrap = button.WrapCaption || button.Text.IndexOfAny(new[] { '\r', '\n' }) >= 0;
            Size text = TextRenderer.MeasureText(graphics, button.Text, button.Font,
                new Size(wrap ? Math.Max(1, content.TextBounds.Width) : int.MaxValue, int.MaxValue),
                TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine));
            return text.Width <= content.TextBounds.Width && text.Height <= content.TextBounds.Height;
        }
    }

    private static void CheckGameWindowPicker(Form owner, Action<bool, string> check)
    {
        int originalScale = StudioTheme.TextScalePercent; bool compact = StudioTheme.Compact;
        try
        {
            StudioTheme.Compact = false;
            foreach (int percent in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(percent);
                var catalog = new WindowCatalog();
                using (var dialog = new GameWindowPickerForm(catalog, catalog.Choice.Handle))
                {
                    dialog.Show(owner);
                    foreach (bool minimum in new[] { true, false })
                    {
                        if (minimum) dialog.Size = dialog.MinimumSize; else dialog.ClientSize = new Size(680, 380);
                        for (int pass = 0; pass < 4; pass++) { dialog.PerformLayout(); Application.DoEvents(); }
                        string scenario = "game window picker " + percent + "% " + (minimum ? "minimum" : "normal");
                        var buttons = Descendants(dialog).OfType<StudioButton>().Where(button => button.Visible).ToArray();
                        foreach (var button in buttons)
                        {
                            using (var graphics = button.CreateGraphics())
                            {
                                var layout = button.GetContentLayout3151(graphics);
                                bool wrap = button.WrapCaption || button.Text.IndexOfAny(new[] { '\r', '\n' }) >= 0;
                                var flags = TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine);
                                var measured = TextRenderer.MeasureText(graphics, button.Text, button.Font,
                                    new Size(wrap ? Math.Max(1, layout.TextBounds.Width) : int.MaxValue, int.MaxValue), flags);
                                bool fits = measured.Width <= layout.TextBounds.Width && measured.Height <= layout.TextBounds.Height;
                                check(fits, scenario + ": complete actual caption "
                                    + button.Text + (fits ? "" : "; measured=" + measured + ", text rectangle=" + layout.TextBounds + ", button=" + button.Bounds));
                                bool contained = button.Parent.ClientRectangle.Contains(button.Bounds);
                                check(contained, scenario + ": full button hit target " + button.Text
                                    + (contained ? "" : "; parent=" + button.Parent.ClientRectangle + ", button=" + button.Bounds));
                            }
                        }
                        check(buttons.Length == 4 && catalog.Reads == 1 && ReferenceEquals(dialog.SelectedWindow, catalog.Choice),
                            scenario + ": all four actions and the fake selected window remain available without native enumeration or activation");
                    }
                    dialog.Close();
                }
            }
        }
        finally { StudioTheme.SetTextScale(originalScale); StudioTheme.Compact = compact; }
    }

    private static void CheckSettingsNavigation(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1"); var before = tabs.SelectedTab;
        Call(form, "OpenSettingsSection311", "interface"); Settle(form);
        var navigation = Field<FlowLayoutPanel>(form, "settingsNavigation311").Controls.OfType<StudioNavigationButton>().ToArray();
        int invalidations = 0;
        InvalidateEventHandler invalidated = (sender, args) => invalidations++;
        foreach (var button in navigation) button.Invalidated += invalidated;
        var search = Field<TextBox>(form, "settingsSearch311");
        try
        {
            for (int repeat = 0; repeat < 20; repeat++) Call(form, "UpdateSettingsNavigation311");
            check(navigation.Length == 7 && invalidations == 0,
                "twenty unchanged settings refreshes do not repaint all seven section tiles");
            var density = Field<ComboBox>(form, "settingsDensity311");
            density.SelectedIndex = density.SelectedIndex == 0 ? 1 : 0;
            check(navigation.Single(button => button.Name == "SettingsNav_interface").Text.EndsWith(" •", StringComparison.Ordinal)
                && invalidations > 0,
                "an edited settings draft still paints its visible unsaved-change marker");
            int prior = invalidations; Call(form, "CancelSettingsSection311");
            check(!navigation.Single(button => button.Name == "SettingsNav_interface").Text.EndsWith(" •", StringComparison.Ordinal)
                && invalidations > prior,
                "cancelling the draft repaints the removed marker without relying on blanket invalidation");
            search.Text = "очистка старые версии резерв"; Settle(form);
            var note = form.Controls.Find("SettingsOldVersions3163", true).OfType<Label>().Single();
            check(note.Visible && note.Text.Contains("Одна копия сохраняется для отката")
                && navigation.Count(button => button.Visible) == 1
                && navigation.Single(button => button.Visible).Name == "SettingsNav_updates",
                "old-version cleanup, rollback retention and preserved music/settings are discoverable through settings search");
        }
        finally
        {
            foreach (var button in navigation) button.Invalidated -= invalidated;
            Call(form, "CancelSettingsSection311"); search.Clear();
            Call(form, "SelectSettingsSection311", "interface"); tabs.SelectedTab = before; Settle(form);
        }
    }

    private static void CheckQueueFirstLayout(Form owner, Action<bool, string> check)
    {
        foreach (bool populated in new[] { false, true })
        {
            var snapshot = new PlaylistQueueDisplay3140
            {
                Heading = "Очередь исполнения", Summary = "Готовый снимок очереди", Hint = "Изменения сохраняют текущую композицию.",
                CanChange = true, SkipUnavailable = true,
                Rows = populated ? new[] { new PlaylistQueueDisplayRow3140
                    { Row = new PlaylistQueueRow3140("fixture", PlaylistQueuePart3140.PendingNext), Title = "Композиция", Duration = "1:23" } }
                    : new PlaylistQueueDisplayRow3140[0]
            };
            int captures = 0; bool beforeShown = false, shown = false;
            using (var queue = new PlaylistQueueWindow3140(() => { captures++; return snapshot; },
                ids => Task.CompletedTask, skip => Task.CompletedTask))
            {
                queue.Load += (sender, args) =>
                {
                    beforeShown = !shown && captures == 1 && ReferenceEquals(Field<object>(queue, "current"), snapshot)
                        && Field<Label>(queue, "heading").Text == snapshot.Heading
                        && Field<Label>(queue, "summary").Text == snapshot.Summary
                        && Field<ListBox>(queue, "list").Items.Count == snapshot.Rows.Length
                        && !Field<System.Windows.Forms.Timer>(queue, "refresh").Enabled;
                };
                queue.Shown += (sender, args) => shown = true;
                queue.Show(owner); Application.DoEvents();
                check(beforeShown && shown && Field<System.Windows.Forms.Timer>(queue, "refresh").Enabled,
                    (populated ? "populated" : "empty") + " queue publishes its initial headings and rows before Shown, then starts periodic refresh");
                check(Field<Button>(queue, "clear").Enabled == populated
                    && !Field<Button>(queue, "removeSelected").Enabled && Field<CheckBox>(queue, "skip").Checked,
                    (populated ? "populated" : "empty") + " queue first frame already exposes the correct action availability");
                queue.Close();
            }
        }
    }

    private static void CheckUpdateRows(Form owner, Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-paint3163-" + Guid.NewGuid().ToString("N"));
        bool compact = StudioTheme.Compact; int scale = StudioTheme.TextScalePercent;
        try
        {
            StudioTheme.Compact = false;
            foreach (int percent in new[] { 100, 110, 125 })
            foreach (string state in new[] { "current", "available", "prepared" })
            {
                StudioTheme.SetTextScale(percent);
                string application = Path.Combine(root, percent.ToString(), state, "application"); Directory.CreateDirectory(application);
                var transport = new NoUpdateNetwork();
                using (var coordinator = new AutomaticUpdateCoordinator(application, Path.Combine(root, state, "work"),
                    typeof(SongDocument).Assembly.GetName().Version, transport))
                {
                    var settings = coordinator.Settings.Clone(); settings.Mode = AutomaticUpdateMode.Off; coordinator.Configure(settings);
                    // UI states only: no channel is checked and no release is staged.
                    if (state != "current")
                    {
                        var feed = new UpdateFeed { Version = "99.0.0.0", PackageUrl = "https://example.invalid/paint-only.zip", Notes = "Проверка геометрии" };
                        typeof(AutomaticUpdateCoordinator).GetProperty("Available").GetSetMethod(true).Invoke(coordinator, new object[] { feed });
                        if (state == "prepared")
                            typeof(AutomaticUpdateCoordinator).GetProperty("PreparedUpdate").GetSetMethod(true).Invoke(coordinator, new object[] {
                                new StagedUpdate { Manifest = new UpdatePackageManifest { Version = feed.Version }, SignedFeed = new SignedUpdateFeed() }
                            });
                    }
                    using (var dialog = new UpdateForm(application, coordinator))
                    {
                        dialog.Show(owner);
                        foreach (int width in new[] { 660, 1000 })
                        foreach (bool advanced in new[] { false, true })
                        {
                            dialog.ClientSize = new Size(width, 650);
                            if (Field<bool>(dialog, "channelExpanded3122") != advanced) Call(dialog, "ToggleChannel");
                            for (int pass = 0; pass < 4; pass++) { Call(dialog, "ArrangeUpdateLayout3122"); dialog.PerformLayout(); Application.DoEvents(); }
                            string scenario = state + " update " + width + "px text" + percent + " advanced=" + advanced;
                            check(Field<Button>(dialog, "installButton").Visible == (state == "prepared")
                                && Field<Button>(dialog, "downloadButton").Visible == (state == "available")
                                && Field<Button>(dialog, "checkButton").Visible,
                                scenario + ": actual update actions match the current, available or prepared state");
                            var rows = Descendants(dialog).OfType<UpdateActionsRow3122>().Where(row => row.Visible).ToArray();
                            var buttons = rows.SelectMany(row => row.Controls.OfType<Button>().Where(button => button.Visible)).ToArray();
                            var bounds = buttons.ToDictionary(button => button, button => button.Bounds);
                            int changed = 0; EventHandler change = (sender, args) => changed++;
                            foreach (var button in buttons) { button.LocationChanged += change; button.SizeChanged += change; }
                            try { for (int repeat = 0; repeat < 100; repeat++) foreach (var row in rows) row.PerformLayout(); }
                            finally { foreach (var button in buttons) { button.LocationChanged -= change; button.SizeChanged -= change; } }
                            check(changed == 0 && bounds.All(item => item.Key.Bounds == item.Value),
                                scenario + ": 100 unchanged action-row layouts cause no intermediate button movements or resizes");
                            bool contained = rows.All(row => row.Height >= row.MeasureHeight(row.ClientSize.Width))
                                && buttons.All(button => button.Parent.ClientRectangle.Contains(button.Bounds)
                                    && TextRenderer.MeasureText(button.Text, button.Font,
                                        new Size(Math.Max(1, button.Width - button.Padding.Horizontal), int.MaxValue),
                                        TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height <= button.Height - button.Padding.Vertical);
                            bool overlap = rows.Any(row => row.Controls.OfType<Button>().Where(button => button.Visible)
                                .Select((button, index) => row.Controls.OfType<Button>().Where(other => other.Visible).Skip(index + 1)
                                    .Any(other => button.Bounds.IntersectsWith(other.Bounds))).Any(value => value));
                            check(contained && !overlap,
                                scenario + ": wrapped and right-aligned actions keep full captions, containment and distinct hit targets");
                        }
                        dialog.Close(); Application.DoEvents();
                    }
                    check(transport.Calls == 0 && !coordinator.IsInteractive,
                        state + " update layout closes without network, download, installation or a retained interactive session");
                }
            }
        }
        finally
        {
            StudioTheme.SetTextScale(scale); StudioTheme.Compact = compact;
            if (Directory.Exists(root)) Directory.Delete(root, true);
        }
    }

    private static void CheckNavigationChanges(GraphicalUserInterface form, TabControl tabs,
        StudioNavigationButton[] navigation, Action<bool, string> check)
    {
        int before = tabs.SelectedIndex, next = (before + 1) % tabs.TabCount;
        var counts = navigation.ToDictionary(button => button, button => 0);
        InvalidateEventHandler invalidated = (sender, args) => counts[(StudioNavigationButton)sender]++;
        foreach (var button in navigation) button.Invalidated += invalidated;
        try
        {
            tabs.SelectedIndex = next; Settle(form);
            check(counts[navigation[before]] > 0 && counts[navigation[next]] > 0
                && !navigation[before].Selected && navigation[next].Selected,
                "changing the section repaints both the old and new selected navigation tiles");
            string caption = navigation[next].Text;
            int prior = counts[navigation[next]];
            try
            {
                navigation[next].Text = caption + " · проверка";
                check(counts[navigation[next]] > prior,
                    "changed navigation captions still schedule a repaint without blanket rail invalidation");
            }
            finally { navigation[next].Text = caption; }
        }
        finally
        {
            foreach (var button in navigation) button.Invalidated -= invalidated;
            tabs.SelectedIndex = before; Settle(form);
        }
    }

    private static void CheckLazySurfaces(Action<bool, string> check)
    {
        using (var panel = new StudioBufferedPanel3163())
        using (var table = new StudioBufferedTableLayoutPanel3163())
        using (var flow = new StudioBufferedFlowLayoutPanel3163())
        {
            Control[] surfaces = { panel, table, flow };
            check(surfaces.All(c => !c.IsHandleCreated && HasStyle(c, PaintStyles)),
                "owned surface buffering is ready before first paint without eagerly allocating native handles");
        }
    }

    private static void CheckOwnedSurfaces(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var surfaces = Descendants(form).Where(c => c is StudioBufferedPanel3163
            || c is StudioBufferedTableLayoutPanel3163 || c is StudioBufferedFlowLayoutPanel3163
            || c is StudioNavigationButton || c is SettingsRow312 || c is SheetMusicDetailCard311
            || c is StudioSectionPanel).ToArray();
        string[] settingsNames = { "SettingsHeader", "SettingsSectionBody", "SettingsFooter", "SettingsNavigation", "SettingsFooterActions" };
        string[] missingSettings = settingsNames.Where(name => !surfaces.Any(c => c.Name == name)).ToArray();
        var missingSurfaces = surfaces.Where(c => !HasStyle(c, PaintStyles)).ToArray();
        const ControlStyles shellStyles = ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer;
        bool buffered = surfaces.Length > 20 && missingSettings.Length == 0
            && missingSurfaces.Length == 0 && HasStyle(form, shellStyles);
        check(buffered,
            scenario + ": shell, workspace, action rows, notices and settings surfaces combine background and foreground in their buffers"
            + (buffered ? "" : "; surface_count=" + surfaces.Length
                + "; missing_settings=" + string.Join(",", missingSettings)
                + "; shell_missing=" + MissingStyles(form, shellStyles)
                + "; surface_missing=" + string.Join("; ", missingSurfaces.Select(c =>
                    c.GetType().Name + "[" + c.Name + "]=" + MissingStyles(c, PaintStyles)))));
    }

    private static bool HasStyle(Control control, ControlStyles styles)
    { return MissingStyles(control, styles) == 0; }
    private static ControlStyles MissingStyles(Control control, ControlStyles styles)
    {
        // Mono accepts any matching bit in a combined GetStyle mask. Query each
        // flag separately so the same complete contract is required on both runtimes.
        ControlStyles missing = 0;
        uint remaining = unchecked((uint)styles);
        while (remaining != 0)
        {
            uint bit = remaining & (~remaining + 1u);
            var style = unchecked((ControlStyles)bit);
            if (!(bool)GetStyle.Invoke(control, new object[] { style })) missing |= style;
            remaining &= ~bit;
        }
        return missing;
    }
    private static int StyleSignature(Control control)
    {
        int signature = 0;
        foreach (ControlStyles style in new[] { ControlStyles.UserPaint, ControlStyles.AllPaintingInWmPaint,
            ControlStyles.OptimizedDoubleBuffer, ControlStyles.ResizeRedraw, ControlStyles.SupportsTransparentBackColor })
            if (HasStyle(control, style)) signature |= (int)style;
        return signature;
    }
    private static void Settle(GraphicalUserInterface form)
    { for (int pass = 0; pass < 5; pass++) { form.PerformLayout(); Application.DoEvents(); } }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control descendant in Descendants(child)) yield return descendant; } }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args)
    { return target.GetType().GetMethod(name, Private).Invoke(target, args); }
}
