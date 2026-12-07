using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Actual native Windows layout checks. This is not a browser/network/audio test
// and does not simulate a different Windows DPI by scaling rectangles by hand.
internal static class VisibleLayout3122GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Visible layout checks cannot send keyboard input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    private sealed class NoNetwork : HttpMessageHandler
    {
        internal int Calls;
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
        { Calls++; throw new InvalidOperationException("Visible layout checks cannot request a live catalog."); }
    }

    private sealed class NoUpdateNetwork : IAutomaticUpdateTransport
    {
        internal int Calls;
        public Task<SignedUpdateFeed> CheckAsync(string url, string key, CancellationToken token)
        { Calls++; throw new InvalidOperationException("Update-dialog geometry cannot check a live channel."); }
        public Task<string> DownloadAsync(UpdateFeed feed, string directory, CancellationToken token, IProgress<UpdateProgress> progress)
        { Calls++; throw new InvalidOperationException("Update-dialog geometry cannot download a release."); }
    }

    internal static int Run(string[] args)
    { return Run(args, false); }

    internal static int RunStudioStability3124(string[] args)
    { return Run(args, true); }

    internal static int RunStudioConvenience3130(string[] args)
    { return Run(args, false, true); }

    internal static int RunUsability3140(string[] args)
    { return Run(args, false, false, true); }

    private static int Run(string[] args, bool studioStability, bool convenience = false, bool usability = false)
    {
        if (args.Length != 2) { Console.Error.WriteLine("Usage: " + (usability ? "--usability3140" : convenience ? "--studio-convenience3130" : studioStability ? "--studio-playback-layout3124" : "--layout-visible3122") + " <output-directory>"); return 2; }
        string output = Path.GetFullPath(args[1]); Directory.CreateDirectory(output);
        var app = typeof(SongDocument).Assembly;
        var report = new Dictionary<string, object>
        {
            { "schema", usability ? "pianino-usability3140-native-v1" : convenience ? "pianino-studio-convenience3130-native-v1" : studioStability ? "pianino-studio-playback-layout3124-native-v1" : "pianino-visible-layout3122-native-v1" }, { "started_utc", DateTime.UtcNow.ToString("o") },
            { "application_version", app.GetName().Version.ToString() }, { "application_sha256", Hash(app.Location) },
            { "os", Environment.OSVersion.ToString() }, { "runtime", Environment.Version.ToString() },
            { "apartment", Thread.CurrentThread.GetApartmentState().ToString() },
            { "native_windows_executed", false }, { "window_shown", false }, { "actual_webview2_executed", false },
            { "browser_viewport_fixture", "Ordinary Panel in the production WebsiteBrowserLayout3122; no browser engine or site page is loaded." },
            { "dpi_scope", "Only the actual Windows DPI of this desktop. Text scales are the app's real 100/110/125% settings; Windows DPI is not simulated." },
            { "audio_playback", false }, { "keyboard_injection", false }, { "live_network_requested", false },
            { "startup_notice_path_executed", false }, { "real_site_and_audio_acceptance_required", true },
            { "update_notice_layout_fixture", "The production notice bar is shown with explicitly labeled layout-test text; no update is downloaded or prepared." },
            { "update_dialog_layout_fixture", "Current, available and prepared UI states are synthetic layout fixtures in isolated coordinators with a rejecting transport. They provide no signature/download/install acceptance evidence." }
        };
        if (studioStability)
        {
            report["live_playback_executed"] = false;
            report["controlled_status_fixture_executed"] = false;
            report["stability_scope"] = "Production Studio controls receive controlled clock/status text updates and repeated layout. Separate native notation pagination and theme-idempotence fixtures do not start playback or inject keys.";
        }
        if (convenience)
        {
            report["controlled_convenience_fixture_executed"] = false;
            report["convenience_scope"] = "Production controls with a controlled preview transport and window catalog. No physical audio, game input, live catalog or update installation.";
        }
        if (usability)
        {
            report["controlled_usability_fixture_executed"] = false;
            report["usability_scope"] = "Production quick actions, queue, accessible playback actions, keyboard highlights and measured timelines. Controlled fixtures only; no physical audio, game input, live website or installation.";
        }
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null
            || Thread.CurrentThread.GetApartmentState() != ApartmentState.STA)
        {
            report["result"] = "NOT_RUN";
            report["reason"] = "Requires native Windows .NET Framework on an STA thread. No GUI instance was created.";
            WriteReport(output, report); Console.WriteLine("NOT_RUN " + report["reason"]); return 2;
        }
        return RunNative(output, report, studioStability, convenience, usability);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static int RunNative(string output, Dictionary<string, object> report, bool studioStability, bool convenience, bool usability)
    {
        string profile = Path.Combine(output, "visible-profile-" + Guid.NewGuid().ToString("N"));
        string[] variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE",
            "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA", "PIANINO_LEGACY_SONGS" };
        var previousEnvironment = variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var storageField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object previousStorage = storageField.GetValue(null);
        GraphicalUserInterface form = null;
        OnlineSequencerWebClient previousClient = null, isolatedClient = null;
        var input = new NoInput(); var network = new NoNetwork();
        IKeyboardSink previousSink = null; SongDocument previousDocument = null;
        bool oldPrefetch = GraphicalUserInterface.BackgroundPrefetchDefault;
        bool oldPersistence = GraphicalUserInterface.CatalogPersistenceDefault;
        bool oldCompact = StudioTheme.Compact; int oldScale = StudioTheme.TextScalePercent;
        int failures = 0, checks = 0, shown = 0, audioAttempts = 0, delegatedNetworkAttempts = 0;
        var records = new List<object>(); var screenshots = new List<object>(); var scenarios = new List<object>();
        Action<bool, string> check = (ok, message) =>
        {
            checks++; if (!ok) failures++;
            records.Add(new { passed = ok, description = message });
            Console.WriteLine((ok ? "PASS " : "FAIL ") + message);
        };
        ThreadExceptionEventHandler threadError = (sender, e) => check(false, "UI thread exception: " + e.Exception);
        report["profile"] = profile;
        try
        {
            Directory.CreateDirectory(profile);
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
            foreach (string name in variables.Where(name => name.EndsWith("_PROFILE", StringComparison.Ordinal)))
                Environment.SetEnvironmentVariable(name, Path.Combine(profile, name.Substring(8).ToLowerInvariant()));
            Environment.SetEnvironmentVariable("PIANINO_LEGACY_SONGS", Path.Combine(profile, "empty-legacy"));
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            WorkspaceStorage.Initialize(Path.Combine(profile, "application"));
            GraphicalUserInterface.BackgroundPrefetchDefault = false;
            GraphicalUserInterface.CatalogPersistenceDefault = false;
            previousSink = Autoplayer.KeyboardSink; previousDocument = Autoplayer.CaptureDocument();
            Autoplayer.KeyboardSink = input; Autoplayer.RestoreDocument(new SongDocument());
            NativeGuiTestHost3170.Initialize();
            NativeGuiTestHost3170.CatchUiExceptions();
            NativeGuiTestHost3170.ThreadException += threadError;
            form = new GraphicalUserInterface();
            Field<IDisposable>(form, "gkh").Dispose();
            form.PreviewSessionFactory = () => { audioAttempts++; throw new InvalidOperationException("Layout checks cannot open an audio device."); };
            foreach (string field in new[] { "onlineAutomaticEnabled", "onlinePrefetchEnabled" }) Set(form, field, false);
            Call(form, "CancelOnlineCatalogRequest", false);
            Set(form, "onlineQueuePaused", true);
            Field<System.Windows.Forms.Timer>(form, "onlineDebounce").Stop();
            Field<System.Windows.Forms.Timer>(form, "onlinePrefetchTimer").Stop();
            Set(form, "genreCatalogPageFetcher", new Func<string, int, CancellationToken, Task<VirtualPianoCatalogPage>>((genre, page, token) =>
            { delegatedNetworkAttempts++; throw new InvalidOperationException("Layout checks cannot fetch a sheet catalog."); }));
            Set(form, "onlineQueueImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) =>
            { delegatedNetworkAttempts++; throw new InvalidOperationException("Layout checks cannot download a composition."); }));
            previousClient = Field<OnlineSequencerWebClient>(form, "onlineClient");
            isolatedClient = new OnlineSequencerWebClient(network); Set(form, "onlineClient", isolatedClient);
            var updater = Field<AutomaticUpdateCoordinator>(form, "automaticUpdates");
            var updateSettings = updater.Settings.Clone(); updateSettings.Mode = AutomaticUpdateMode.Off; updater.Configure(updateSettings);
            check(updater.Settings.Mode == AutomaticUpdateMode.Off, "automatic update network checks are disabled before the real Shown event");
            form.Shown += (sender, e) => shown++;
            form.MinimumSize = Size.Empty; form.StartPosition = FormStartPosition.Manual;
            form.Location = new Point(Screen.PrimaryScreen.WorkingArea.Left + 8, Screen.PrimaryScreen.WorkingArea.Top + 8);
            form.ClientSize = new Size(1008, 660); form.Show(); PumpLayout(form);
            PumpTask(Field<Task>(form, "onlineRestoreTask")); PumpTask((Task)Call(form, "EnsureOnlineQueueAsync"));
            Field<System.Windows.Forms.Timer>(form, "onlineQueueTimer").Stop();
            report["native_windows_executed"] = true; report["window_shown"] = form.Visible;
            report["actual_device_dpi"] = form.DeviceDpi;
            report["desktop_working_area"] = Screen.PrimaryScreen.WorkingArea.ToString();
            long initialRevision = Autoplayer.CurrentDocumentRevision;
            double initialPaneRatio = Field<double>(form, "savedPlaylistPaneRatio");
            var tabs = Field<TabControl>(form, "tabControl1");
            check(shown == 1 && form.Visible && tabs.TabPages.Count == 9, "the real application window is shown with the eight existing pages plus song recognition");
            PopulateCatalog(form);
            Size[] sizes = { new Size(1008, 660), new Size(1280, 800), new Size(1720, 900) };
            foreach (int percent in new[] { 100, 110, 125 })
            foreach (bool compact in new[] { false, true })
            foreach (Size size in sizes)
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Compact = compact;
                StudioTheme.Apply(form); form.ClientSize = size; Call(form, "ApplyStudioDensity39");
                PumpLayout(form);
                Call(form, "RestoreWorkspaceSplitter"); PumpLayout(form);
                string scenario = size.Width + "x" + size.Height + "-text" + percent + "-" + (compact ? "compact" : "comfortable");
                scenarios.Add(new { id = scenario, requested_client = size.ToString(), actual_client = form.ClientSize.ToString(), device_dpi = form.DeviceDpi });
                check(form.ClientSize == size, scenario + ": requested client size is available on this Windows desktop");
                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); PumpLayout(form);
                var library = Field<Control>(form, "neonLibrary3180");
                var libraryToggle = Field<Control>(form, "neonLibraryToggle3180");
                check((library.Visible ? NeonUiTestRoutes3180.FullyVisible(library) : libraryToggle.Visible && NeonUiTestRoutes3180.FullyVisible(libraryToggle))
                    && NeonUiTestRoutes3180.FullyVisible(Field<Control>(form, "neonTransport3180"))
                    && Math.Abs(Field<double>(form, "savedPlaylistPaneRatio") - initialPaneRatio) < .0001,
                    scenario + ": adaptive library and shared transport remain reachable while preserving the previous version's saved pane ratio");
                if (studioStability || convenience)
                {
                    tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); ResetScroll(tabs.SelectedTab); PumpLayout(form);
                    StudioPlaybackLayout3124GuiRegressionTests.CheckCurrentLayout(form, check, scenario);
                    if (convenience) StudioConvenience3130GuiRegressionTests.CheckCurrentLayout(form, check, scenario);
                    report["controlled_status_fixture_executed"] = true;
                }
                for (int pageIndex = 0; pageIndex < tabs.TabPages.Count; pageIndex++)
                {
                    TabPage page = tabs.TabPages[pageIndex]; tabs.SelectedTab = page; ResetScroll(page); PumpLayout(form);
                    var notice = Field<UpdateNoticeBar3122>(form, "automaticUpdateNotice3122");
                    notice.Present("Проверка компоновки уведомления. При готовом обновлении здесь будет новая версия и кнопка открытия окна обновлений.", true);
                    form.PerformLayout();
                    bool noticeFits = notice.NoticeVisible && notice.Visible && notice.Height >= notice.ContentHeight
                        && notice.Parent != null && notice.Parent.ClientRectangle.Contains(notice.Bounds)
                        && form.ClientRectangle.Contains(form.RectangleToClient(notice.RectangleToScreen(notice.ClientRectangle)))
                        && notice.Controls.Cast<Control>().All(child => notice.ClientRectangle.Contains(child.Bounds));
                    check(noticeFits, scenario + " / " + page.Name + ": global update notice and its action fit the shell"
                        + (noticeFits ? "" : " [bounds=" + notice.Bounds + ", client=" + notice.ClientSize
                            + ", contentHeight=" + notice.ContentHeight + ", parent=" + notice.Parent?.ClientRectangle
                            + ", children=" + string.Join("; ", notice.Controls.Cast<Control>().Select(child => child.Name + "=" + child.Bounds)) + "]"));
                    CheckPage(page, check, scenario);
                    if (usability && pageIndex == 0)
                    {
                        Console.WriteLine("CONTINUE_CARD_GEOMETRY " + scenario + " " + Usability3140GuiRegressionTests.ContinueCardGeometry3170(form));
                        if (compact && percent == 100 && size == sizes[0])
                        {
                            object captureEvidence;
                            string file = Usability3140GuiRegressionTests.CaptureContinueCard3170(form, output, scenario, out captureEvidence);
                            screenshots.Add(new { file = Path.GetFileName(file), sha256 = Hash(file), bytes = new FileInfo(file).Length,
                                client_size = form.ClientSize.ToString(), device_dpi = form.DeviceDpi,
                                capture = "native-client-screen-after-presentation-original-geometry-unchanged", evidence = captureEvidence });
                        }
                    }
                    if (page == Field<TabPage>(form, "MidiFilesTabPage"))
                        CatalogLayout3122GuiRegressionTests.CheckCurrentLayout(form, check, scenario + "-catalog");
                    if (!compact && size == sizes[0] && (percent == 100 || percent == 125))
                        Capture(form, output, "page" + pageIndex + "-" + scenario, screenshots);
                }
                SettingsSheets3122GuiRegressionTests.CheckCurrentLayout(form, check, scenario);
                if (studioStability && size == sizes[0] && ((!compact && percent == 110) || (compact && percent == 100)))
                    SettingsSheets3122GuiRegressionTests.CheckHiddenSectionResize31710(form, check, output, percent, compact);
                if (usability) Usability3140GuiRegressionTests.CheckCurrentLayout(form, check, scenario);
                CheckEmbeddedBrowserFixture(form, check, scenario, output, screenshots,
                    !compact && percent == 125 && size == sizes[0]);
                Field<UpdateNoticeBar3122>(form, "automaticUpdateNotice3122").Present(null, false);
                check(Autoplayer.CurrentDocumentRevision == initialRevision && !Autoplayer.IsPlaying,
                    scenario + ": layout changes preserve the document and do not start playback");
            }
            if (studioStability) StudioPlaybackLayout3124GuiRegressionTests.CheckNotationFonts(check, output);
            CheckUpdateDialogFixtures(form, profile, output, check, screenshots);
            check(Autoplayer.CurrentDocumentRevision == initialRevision && !Autoplayer.IsPlaying,
                "update-dialog layout fixtures preserve the document and do not start playback");
            if (convenience)
            {
                StudioConvenience3130GuiRegressionTests.Run(form, check);
                CatalogConvenience3130GuiRegressionTests.Run(form, check);
                report["controlled_convenience_fixture_executed"] = true;
            }
            if (usability)
            {
                Usability3140GuiRegressionTests.Run(form, check, output);
                report["controlled_usability_fixture_executed"] = true;
            }
            var session = Field<WebsiteBrowserSession>(form, "websiteSession");
            check(Field<object>(session, "active") == null && Field<object>(session, "catalogBrowser") == null
                && Field<object>(session, "environment") == null, "no real browser form or WebView2 environment was created");
            check(input.Calls == 0 && audioAttempts == 0 && network.Calls == 0 && delegatedNetworkAttempts == 0,
                "visible checks made no keyboard, audio, catalog HTTP, sheet-fetch or queued-download attempts");
        }
        catch (Exception error)
        {
            if (error is TargetInvocationException && error.InnerException != null) error = error.InnerException;
            report["exception"] = error.ToString(); check(false, "native visible-layout exception: " + error);
        }
        finally
        {
            if (form != null)
            {
                try
                {
                    if (previousClient != null) Set(form, "onlineClient", previousClient);
                    Field<IDisposable>(form, "gkh").Dispose();
                    form.Close(); PumpUntil(() => form.IsDisposed, "application shutdown");
                }
                catch (Exception error)
                {
                    check(false, "native visible-layout disposal: " + error);
                    try { Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); form.Dispose(); } catch { }
                }
            }
            isolatedClient?.Dispose(); NativeGuiTestHost3170.ThreadException -= threadError;
            if (previousDocument != null) Autoplayer.RestoreDocument(previousDocument);
            if (previousSink != null) Autoplayer.KeyboardSink = previousSink;
            GraphicalUserInterface.BackgroundPrefetchDefault = oldPrefetch;
            GraphicalUserInterface.CatalogPersistenceDefault = oldPersistence;
            StudioTheme.SetTextScale(oldScale); StudioTheme.Compact = oldCompact;
            storageField.SetValue(null, previousStorage);
            foreach (var variable in previousEnvironment) Environment.SetEnvironmentVariable(variable.Key, variable.Value);
        }
        report["input_attempts"] = input.Calls; report["audio_attempts"] = audioAttempts;
        report["catalog_http_attempts"] = network.Calls; report["delegated_catalog_attempts"] = delegatedNetworkAttempts;
        report["checks"] = records; report["scenarios"] = scenarios; report["screenshots"] = screenshots;
        report["failures"] = failures; report["result"] = failures == 0 ? "PASS" : "FAIL";
        WriteReport(output, report);
        Console.WriteLine("RESULT: " + checks + " native visible layout checks, " + failures + " failures. WebView2 content, audio and other Windows DPI settings require separate acceptance.");
        return failures == 0 ? 0 : 1;
    }

    private static void PopulateCatalog(GraphicalUserInterface form)
    {
        var query = new OnlineSequencerCatalogQuery { Search = "Sicario — композиция для проверки длинного поиска", Period = 4 };
        var page = new OnlineSequencerCatalogPage { Page = 1, HasMore = true };
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 42, Title = "The Spy Who Drove Me Insane — длинное название композиции", Author = "Автор композиции", Duration = "3:25", HasDuration = true, Notes = 5613, HasNotes = true });
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 43, Title = "Вторая композиция", Author = "Исполнитель", Duration = "1:34", HasDuration = true });
        Call(form, "ApplyOnlineCatalogPage", page, query);
        // Do not select an item or invoke its action: this fixture is geometry,
        // with disabled external work, not a catalog/content acceptance result.
    }

    private static void CheckPage(TabPage page, Action<bool, string> check, string scenario)
    {
        string prefix = scenario + " / " + page.Name;
        check(page.Visible && page.ClientSize.Width > 0 && page.ClientSize.Height > 0, prefix + ": page has a visible content area");
        check(!page.HorizontalScroll.Visible, prefix + ": page has no horizontal overflow");
        foreach (Button button in Descendants(page).OfType<Button>().Where(c => c.Visible))
        {
            var parent = button.Parent; var scroll = parent as ScrollableControl;
            bool verticalScroll = scroll != null && scroll.AutoScroll;
            bool contains = button.Left >= 0 && button.Right <= parent.ClientSize.Width
                && (verticalScroll || button.Top >= 0 && button.Bottom <= parent.ClientSize.Height);
            check(contains, prefix + ": action stays in its own layout area: " + button.Name + " / " + button.Text
                + (contains ? "" : " [bounds=" + button.Bounds + ", margin=" + button.Margin
                    + ", parent=" + parent.Name + ", parentClient=" + parent.ClientRectangle + ", parentDisplay=" + parent.DisplayRectangle + "]"));
            if (string.IsNullOrEmpty(button.Text) || button is StudioNavigationButton) continue;
            int width = Math.Max(1, button.ClientSize.Width - button.Padding.Horizontal - (button.Image == null ? 0 : button.Image.Width + 7));
            int height = TextRenderer.MeasureText(button.Text, button.Font, new Size(width, int.MaxValue), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height;
            check(height <= button.ClientSize.Height - button.Padding.Vertical,
                prefix + ": action caption has enough height: " + button.Name + " / " + button.Text);
        }
        foreach (PreviewPlayerBar315 player in Descendants(page).OfType<PreviewPlayerBar315>().Where(c => c.Visible))
            check(player.Height >= player.GetPreferredSize(new Size(player.Width, 0)).Height,
                prefix + ": complete preview player receives its wrapped height");
    }

    private static void CheckEmbeddedBrowserFixture(GraphicalUserInterface form, Action<bool, string> check,
        string scenario, string screenshotOutput, List<object> screenshots, bool capturePassingProfile)
    {
        var tabs = Field<TabControl>(form, "tabControl1"); tabs.SelectedTab = Field<TabPage>(form, "MidiFilesTabPage");
        var site = Field<Panel>(form, "onlineSiteHost");
        using (var browser = new Form { TopLevel = false, FormBorderStyle = FormBorderStyle.None, Dock = DockStyle.Fill, Margin = Padding.Empty })
        {
            var viewport = new Panel { BackColor = StudioTheme.Input };
            viewport.Controls.Add(new Label { Dock = DockStyle.Fill, AutoSize = false, TextAlign = ContentAlignment.MiddleCenter,
                Text = "Проверка геометрии области сайта\nОбычная панель, без WebView2 и сети" });
            var status = new Label { Text = "Сайт вернул HTTP 403. Если показана проверка доступа или вход, завершите их здесь. После успешного открытия исходной страницы загрузка продолжится автоматически. Можно нажать «Обновить» или «Отмена»." };
            var buttons = new[] { new StudioButton { Text = "Отмена" }, new StudioButton { Text = "Обновить" }, new StudioButton { Text = "К запрошенной странице" } };
            var layout = new WebsiteBrowserLayout3122(status, viewport, buttons);
            browser.Controls.Add(layout); site.Controls.Add(browser);
            layout.MinimumContentHeightChanged += (sender, e) =>
            { browser.MinimumSize = new Size(0, layout.MinimumContentHeight); Call(form, "ArrangeCatalogViewport312"); };
            StudioTheme.Apply(browser); browser.Show(); Call(form, "ShowOnlineSiteSurface");
            layout.PerformLayout(); browser.MinimumSize = new Size(0, layout.MinimumContentHeight);
            Call(form, "ArrangeCatalogViewport312"); PumpLayout(form);
            CatalogLayout3122GuiRegressionTests.CheckCurrentLayout(form, check, scenario + "-browser-layout-fixture");
            check(viewport.Height >= layout.MinimumViewportHeight && layout.ClientRectangle.Contains(viewport.Bounds),
                scenario + ": production browser layout gives its fixture at least a 320dp viewport");
            bool chromeFits = layout.ClientRectangle.Contains(status.Bounds) && buttons.All(button => layout.ClientRectangle.Contains(button.Bounds))
                && buttons.All(button => !button.Bounds.IntersectsWith(viewport.Bounds) && !button.Bounds.IntersectsWith(status.Bounds));
            string geometry = "; site=" + site.ClientRectangle + ", scroll=" + site.AutoScrollPosition
                + ", scrollMinimum=" + site.AutoScrollMinSize + ", browser=" + browser.Bounds + ", browserMinimum=" + browser.MinimumSize
                + ", layout=" + layout.ClientRectangle + ", measuredMinimum=" + layout.MinimumContentHeight
                + ", status=" + status.Bounds + ", viewport=" + viewport.Bounds
                + ", actions=" + string.Join(" | ", buttons.Select(button => button.Text + " " + button.Bounds));
            check(chromeFits, scenario + ": browser status and recovery actions are separate from the viewport and fully contained" + geometry);
            if (screenshotOutput != null && (capturePassingProfile || !chromeFits))
                Capture(form, screenshotOutput, "browser-layout-fixture-" + scenario, screenshots);
            browser.Hide(); site.Controls.Remove(browser);
        }
        CatalogUi3180Fixture.ChooseView(form, 0);
        Call(form, "ArrangeCatalogViewport312"); PumpLayout(form);
    }

    private static void CheckUpdateDialogFixtures(Form owner, string profile, string output,
        Action<bool, string> check, List<object> screenshots)
    {
        int beforeScale = StudioTheme.TextScalePercent; bool beforeCompact = StudioTheme.Compact;
        try
        {
            StudioTheme.SetTextScale(125); StudioTheme.Compact = false;
            foreach (Size requested in new[] { new Size(640, 560), new Size(800, 650) })
            foreach (string state in new[] { "current", "available", "prepared" })
            {
                string directory = Path.Combine(profile, "update-dialog-layout-" + requested.Width + "-" + state);
                string application = Path.Combine(directory, "application"); Directory.CreateDirectory(application);
                var transport = new NoUpdateNetwork();
                using (var coordinator = new AutomaticUpdateCoordinator(application, Path.Combine(directory, "work"),
                    typeof(SongDocument).Assembly.GetName().Version, transport))
                {
                    var settings = coordinator.Settings.Clone(); settings.Mode = AutomaticUpdateMode.Off; coordinator.Configure(settings);
                    // Deliberately synthetic UI states, never authenticated or staged
                    // packages. This tests every action row without performing I/O.
                    if (state != "current")
                    {
                        var feed = new UpdateFeed { Version = "99.0.0.0", PackageUrl = "https://example.invalid/layout-only.zip",
                            Notes = "Проверка компоновки окна обновления. Это тестовое состояние интерфейса; пакет не загружался и не устанавливается." };
                        typeof(AutomaticUpdateCoordinator).GetProperty("Available").GetSetMethod(true).Invoke(coordinator, new object[] { feed });
                        if (state == "prepared")
                            typeof(AutomaticUpdateCoordinator).GetProperty("PreparedUpdate").GetSetMethod(true).Invoke(coordinator, new object[] {
                                new StagedUpdate { Manifest = new UpdatePackageManifest { Version = feed.Version }, SignedFeed = new SignedUpdateFeed() }
                            });
                    }
                    using (var dialog = new UpdateForm(application, coordinator))
                    {
                        dialog.ClientSize = requested; dialog.Show(owner); PumpLayout(dialog);
                        foreach (bool advanced in new[] { false, true })
                        {
                            if (advanced) Call(dialog, "ToggleChannel");
                            dialog.AutoScrollPosition = Point.Empty; Call(dialog, "ArrangeUpdateLayout3122"); PumpLayout(dialog);
                            string scenario = "update-dialog-" + state + "-requested" + requested.Width + "x" + requested.Height
                                + "-actual" + dialog.ClientSize.Width + "x" + dialog.ClientSize.Height + "-text125-advanced" + advanced;
                            var details = Field<TextBox>(dialog, "details");
                            ReleaseNotes3140GuiRegressionTests.Check(dialog, check, scenario);
                            var layout = Field<TableLayoutPanel>(dialog, "updateLayout3122");
                            int minimumNotes = (int)Math.Round(180 * StudioTheme.DpiScale(dialog));
                            check(details.Height >= minimumNotes, scenario + ": release notes keep at least 180dp of reading space");
                            check(!dialog.HorizontalScroll.Visible && layout.Width <= dialog.ClientSize.Width,
                                scenario + ": dialog uses vertical scrolling without horizontal overflow");
                            check(dialog.Visible && dialog.Size.Width >= dialog.MinimumSize.Width && dialog.Size.Height >= dialog.MinimumSize.Height,
                                scenario + ": actual native minimum window constraints are respected");
                            foreach (Button button in Descendants(dialog).OfType<Button>().Where(button => button.Visible))
                            {
                                check(button.Parent.ClientRectangle.Contains(button.Bounds),
                                    scenario + ": action is fully inside its layout area: " + button.Text);
                                int width = Math.Max(1, button.Width - button.Padding.Horizontal);
                                int captionHeight = TextRenderer.MeasureText(button.Text, button.Font,
                                    new Size(width, int.MaxValue), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height;
                                check(captionHeight <= button.Height - button.Padding.Vertical,
                                    scenario + ": action caption fits: " + button.Text);
                            }
                            check(Field<Control>(dialog, "channelPanel").Visible == advanced,
                                scenario + ": advanced tools match the requested expanded state");
                            if (requested.Width == 800 && state == "prepared" && advanced)
                                Capture(dialog, output, "update-dialog-layout-fixture-text125-advanced", screenshots);
                        }
                        dialog.Close(); PumpUntil(() => dialog.IsDisposed, "update-dialog fixture shutdown");
                        check(!coordinator.IsInteractive && transport.Calls == 0,
                            "update-dialog " + requested.Width + " / " + state + ": closing restores interactive state without channel or package requests");
                    }
                }
            }
        }
        finally { StudioTheme.SetTextScale(beforeScale); StudioTheme.Compact = beforeCompact; }
    }

    private static void ResetScroll(Control parent)
    {
        var scroll = parent as ScrollableControl;
        if (scroll != null && scroll.AutoScroll) scroll.AutoScrollPosition = Point.Empty;
        foreach (Control child in parent.Controls) ResetScroll(child);
    }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control descendant in Descendants(child)) yield return descendant; } }
    private static void PumpLayout(Form form)
    { for (int i = 0; i < 3; i++) { form.PerformLayout(); Application.DoEvents(); } }
    private static void PumpTask(Task task)
    { if (task == null) return; PumpUntil(() => task.IsCompleted, "background fixture initialization"); task.GetAwaiter().GetResult(); }
    private static void PumpUntil(Func<bool> complete, string operation)
    {
        var watch = Stopwatch.StartNew();
        while (!complete())
        { if (watch.Elapsed > TimeSpan.FromSeconds(20)) throw new TimeoutException(operation); Application.DoEvents(); Thread.Sleep(5); }
        Application.DoEvents();
    }
    private static void Capture(Form form, string output, string name, List<object> screenshots)
    {
        string file = Path.Combine(output, name + ".png");
        using (var bitmap = new Bitmap(form.Width, form.Height))
        { form.DrawToBitmap(bitmap, new Rectangle(Point.Empty, form.Size)); bitmap.Save(file, ImageFormat.Png); }
        screenshots.Add(new { file = Path.GetFileName(file), sha256 = Hash(file), bytes = new FileInfo(file).Length, client_size = form.ClientSize.ToString(), device_dpi = form.DeviceDpi });
    }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args) { return target.GetType().GetMethod(name, Private).Invoke(target, args); }
    private static string Hash(string file)
    { using (var stream = File.OpenRead(file)) using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
    private static void WriteReport(string output, Dictionary<string, object> report)
    {
        report["finished_utc"] = DateTime.UtcNow.ToString("o");
        string file = Convert.ToString(report["schema"]) == "pianino-usability3140-native-v1" ? "usability3140.json"
            : Convert.ToString(report["schema"]) == "pianino-studio-convenience3130-native-v1"
            ? "studio-convenience3130.json" : Convert.ToString(report["schema"]) == "pianino-studio-playback-layout3124-native-v1"
            ? "studio-playback-layout3124.json" : "visible-layout3122.json";
        File.WriteAllText(Path.Combine(output, file), new JavaScriptSerializer { MaxJsonLength = 32 * 1024 * 1024 }.Serialize(report) + Environment.NewLine);
    }
}
