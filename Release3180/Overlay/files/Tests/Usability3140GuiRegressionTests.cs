using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Invoked only after VisibleLayout3122's original native Windows/non-Mono/STA
// guard. All commands below are control events, not injected keyboard input.
// No browser, real audio session, game target or update transport is started.
internal static class Usability3140GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static string ContinueCardGeometry3170(GraphicalUserInterface form)
    {
        var card = Field<Panel>(form, "studioContinueCard3130");
        var grid = Field<TableLayoutPanel>(form, "studioContinueGrid3130");
        var row = Field<Control>(form, "studioContinueActions3170");
        var history = Field<Button>(form, "studioContinueHistory3130");
        var retry = Field<Button>(form, "studioContinueRetry3130");
        return "card=" + card.Bounds + ", client=" + card.ClientSize + ", display=" + card.DisplayRectangle
            + ", padding=" + card.Padding + ", scroll=" + card.AutoScrollPosition + ", visible=" + card.Visible
            + " | grid=" + grid.Bounds + ", client=" + grid.ClientSize + ", padding=" + grid.Padding
            + ", columns=" + string.Join(",", grid.GetColumnWidths()) + ", rows=" + string.Join(",", grid.GetRowHeights())
            + ", styles=" + string.Join(",", grid.RowStyles.Cast<RowStyle>().Select(style => style.SizeType + ":" + style.Height))
            + " | host=" + row.Parent.Name + " " + row.Parent.Bounds + ", client=" + row.Parent.ClientSize
            + ", margin=" + row.Parent.Margin + ", maximum=" + row.Parent.MaximumSize
            + " | actions=" + row.Bounds + ", client=" + row.ClientSize + ", margin=" + row.Margin
            + ", preferred=" + row.GetPreferredSize(new Size(Math.Max(1, row.ClientSize.Width), 0))
            + " | history=" + history.Bounds + ", margin=" + history.Margin
            + " | retry=" + retry.Bounds + ", margin=" + retry.Margin;
    }

    internal static string CaptureContinueCard3170(GraphicalUserInterface form, string output, string scenario, out object evidence)
    {
        // CheckPage has already checked the original geometry. Drain only the
        // ordinary message/paint queue, then wait for desktop presentation.
        // Never Refresh, resize, PerformLayout, scroll or render a substitute.
        // A layout/state change while presenting is a failure, not a retry with
        // new geometry that could conceal the original assertion's state.
        evidence = null;
        Rectangle client = form.RectangleToScreen(form.ClientRectangle);
        if (!form.Visible || !form.IsHandleCreated || form.WindowState == FormWindowState.Minimized
            || client.Width <= 0 || client.Height <= 0 || !Screen.FromControl(form).Bounds.Contains(client))
            throw new InvalidOperationException("The compact continue-card fixture has no complete visible native client area.");
        string before = ContinueCaptureState3170(form);
        string beforeHash = ContinueCaptureStateHash3170(before);
        var elapsed = Stopwatch.StartNew();
        int frames = 0; bool foreground = false, owned = false, reachable = false, savedUnsettledFrame = false;
        string pixels = "not sampled", scroll = "not sampled", pending = "not sampled";
        string file = System.IO.Path.Combine(output, "continue-card-" + scenario + "-native.png");
        while (frames < 60 && elapsed.Elapsed < TimeSpan.FromSeconds(2))
        {
            Application.DoEvents();
            Marshal.ThrowExceptionForHR(DwmFlush3170());
            string presented = ContinueCaptureState3170(form);
            if (!string.Equals(before, presented, StringComparison.Ordinal))
                throw new InvalidOperationException("Continue-card geometry/state changed after the original assertion during native presentation: before="
                    + beforeHash + ", after=" + ContinueCaptureStateHash3170(presented) + "; " + ContinueCardGeometry3170(form));
            foreground = GetForegroundWindow3170() == form.Handle;
            owned = ContinueClientOwned3170(form, client);
            pending = string.Join(",", new[] { (Control)form }.Concat(Descendants(form))
                .Where(control => control.Visible && control.IsHandleCreated && !ContinueVisibleClient3170(control, form).IsEmpty
                    && GetUpdateRect3170(control.Handle, IntPtr.Zero, false)).Select(control => control.Name));
            reachable = ContinueActionsReachable3170(form, out scroll);
            using (var image = new Bitmap(client.Width, client.Height))
            {
                using (var graphics = Graphics.FromImage(image)) graphics.CopyFromScreen(client.Location, Point.Empty, client.Size);
                frames++;
                bool painted = ContinueActionPixels3170(image, form, out pixels);
                // Preserve the actual failing desktop frame for a before/after
                // comparison. This does not alter layout, scroll or assertions.
                if ((!painted || !reachable) && foreground && owned && pending.Length == 0 && !savedUnsettledFrame)
                {
                    image.Save(System.IO.Path.Combine(output, "continue-card-" + scenario + "-unsettled-native.png"), System.Drawing.Imaging.ImageFormat.Png);
                    savedUnsettledFrame = true;
                }
                if (!string.Equals(before, ContinueCaptureState3170(form), StringComparison.Ordinal))
                    throw new InvalidOperationException("Continue-card geometry/state changed while reading the native screen pixels.");
                if (foreground && owned && pending.Length == 0 && reachable && painted
                    && GetForegroundWindow3170() == form.Handle && ContinueClientOwned3170(form, client))
                {
                    image.Save(file, System.Drawing.Imaging.ImageFormat.Png);
                    evidence = new { phase = "after-native-presentation", original_geometry_unchanged = true,
                        geometry_state_sha256 = beforeHash, frames, elapsed_ms = elapsed.ElapsedMilliseconds,
                        foreground, owned_client = owned, pending_paint = false, action_pixels = pixels, scroll_reachability = scroll };
                    Console.WriteLine("CONTINUE_CARD_NATIVE_CAPTURE " + scenario + " phase=after-native-presentation geometry_unchanged=True geometry_sha256="
                        + beforeHash + " foreground=" + foreground + " owned_client=" + owned + " frames=" + frames
                        + " elapsed_ms=" + elapsed.ElapsedMilliseconds + " pixels=[" + pixels + "] scroll=[" + scroll + "]");
                    return file;
                }
            }
        }
        throw new InvalidOperationException("The compact continue-card native frame did not settle without changing the original geometry: foreground="
            + foreground + ", owned_client=" + owned + ", frames=" + frames + ", elapsed_ms=" + elapsed.ElapsedMilliseconds
            + ", pending_paint=[" + pending + "], reachable=" + reachable + ", scroll=[" + scroll + "], pixels=[" + pixels + "]");
    }

    private static string ContinueCaptureState3170(GraphicalUserInterface form)
    {
        return "revision=" + Autoplayer.CurrentDocumentRevision + ", playing=" + Autoplayer.IsPlaying
            + ", scale=" + StudioTheme.TextScalePercent + ", compact=" + StudioTheme.Compact + ", window=" + form.WindowState + "\n"
            + string.Join("\n", new[] { (Control)form }.Concat(Descendants(form)).Where(control => control.Visible && control.IsHandleCreated)
                .Select(control => control.Name + " " + control.Bounds + " " + control.ClientSize
                    + " screen=" + control.RectangleToScreen(control.ClientRectangle)
                    + (control is ScrollableControl scroller ? " scroll=" + scroller.AutoScrollPosition : "")));
    }

    private static string ContinueCaptureStateHash3170(string state)
    {
        using (var hash = System.Security.Cryptography.SHA256.Create())
            return BitConverter.ToString(hash.ComputeHash(System.Text.Encoding.UTF8.GetBytes(state))).Replace("-", "").ToLowerInvariant();
    }

    private static bool ContinueClientOwned3170(Form form, Rectangle client)
    {
        var points = new[] { new Point(client.Left + 2, client.Top + 2), new Point(client.Right - 3, client.Top + 2),
            new Point(client.Left + 2, client.Bottom - 3), new Point(client.Right - 3, client.Bottom - 3),
            new Point(client.Left + client.Width / 2, client.Top + client.Height / 2) };
        return points.All(point => GetAncestor3170(WindowFromPoint3170(point), 2) == form.Handle);
    }

    private static Rectangle ContinueVisibleClient3170(Control control, Form form)
    {
        if (!control.Visible || !control.IsHandleCreated) return Rectangle.Empty;
        Rectangle visible = control.RectangleToScreen(control.ClientRectangle);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
        {
            if (!parent.Visible || !parent.IsHandleCreated) return Rectangle.Empty;
            visible = Rectangle.Intersect(visible, parent.RectangleToScreen(parent.ClientRectangle));
        }
        return visible.Width > 0 && visible.Height > 0 ? form.RectangleToClient(visible) : Rectangle.Empty;
    }

    private static bool ContinueActionsReachable3170(GraphicalUserInterface form, out string details)
    {
        var card = Field<Panel>(form, "studioContinueCard3130");
        int maximum = Math.Max(card.VerticalScroll.Minimum, card.VerticalScroll.Maximum - card.VerticalScroll.LargeChange + 1);
        bool reachable = ContinueVisibleClient3170(card, form) == form.RectangleToClient(card.RectangleToScreen(card.ClientRectangle));
        var rows = new List<string>();
        foreach (string field in new[] { "studioContinueHistory3130", "studioContinueRetry3130" })
        {
            var button = Field<Button>(form, field);
            Rectangle bounds = card.RectangleToClient(button.RectangleToScreen(button.ClientRectangle));
            bool visible = card.ClientRectangle.Contains(bounds);
            int minimumForBottom = card.VerticalScroll.Value + bounds.Bottom + card.Padding.Bottom - card.ClientSize.Height;
            int maximumForTop = card.VerticalScroll.Value + bounds.Top - card.Padding.Top;
            bool canScroll = card.AutoScroll && card.VerticalScroll.Visible && card.VerticalScroll.Enabled
                && Math.Max(card.VerticalScroll.Minimum, minimumForBottom) <= Math.Min(maximum, maximumForTop);
            reachable &= bounds.Left >= 0 && bounds.Right <= card.ClientSize.Width && (visible || canScroll);
            rows.Add(button.Name + " bounds=" + bounds + " fully_visible=" + visible + " reachable_by_scroll=" + canScroll);
        }
        details = "auto_scroll=" + card.AutoScroll + " vertical_visible=" + card.VerticalScroll.Visible
            + " vertical_enabled=" + card.VerticalScroll.Enabled + " value=" + card.VerticalScroll.Value + " maximum_offset=" + maximum
            + " client=" + card.ClientSize + " display=" + card.DisplayRectangle + "; " + string.Join("; ", rows);
        return reachable;
    }

    private static bool ContinueActionPixels3170(Bitmap image, GraphicalUserInterface form, out string details)
    {
        var row = Field<Control>(form, "studioContinueActions3170");
        var buttons = new[] { Field<Button>(form, "studioContinueHistory3130"), Field<Button>(form, "studioContinueRetry3130") };
        Rectangle visibleRow = Rectangle.Intersect(ContinueVisibleClient3170(row, form), new Rectangle(Point.Empty, image.Size));
        Rectangle[] bounds = buttons.Select(button => form.RectangleToClient(button.RectangleToScreen(button.ClientRectangle))).ToArray();
        Rectangle[] allActions = row.Controls.Cast<Control>().Where(control => control.Visible)
            .Select(control => form.RectangleToClient(control.RectangleToScreen(control.ClientRectangle))).ToArray();
        bool ready = visibleRow.Width > 0 && visibleRow.Height > 0;
        int sampledButtons = 0, background = 0, backgroundMatches = 0;
        var samples = new List<string>();
        for (int index = 0; index < buttons.Length; index++)
        {
            // The upper interior fill band avoids rounded corners and text. It
            // also works for a button partly visible in the card's scroll area.
            float scale = StudioTheme.DpiScale(buttons[index]);
            int inset = (int)Math.Round(16 * scale), top = (int)Math.Round(7 * scale);
            Rectangle band = Rectangle.Intersect(visibleRow,
                new Rectangle(bounds[index].Left + inset, bounds[index].Top + top,
                    Math.Max(0, bounds[index].Width - inset * 2), Math.Max(1, (int)Math.Round(scale))));
            int count = 0, matched = 0;
            for (int y = band.Top; y < band.Bottom; y++) for (int x = band.Left; x < band.Right; x++)
            {
                count++;
                double fraction = (y + .5 - bounds[index].Top - 3 * scale) / Math.Max(1, bounds[index].Height - 6 * scale);
                if (ContinueGradientNear3180(image.GetPixel(x, y), fraction)) matched++;
            }
            if (count > 0)
            {
                sampledButtons++;
                Point center = form.PointToScreen(new Point(band.Left + band.Width / 2, band.Top + band.Height / 2));
                ready &= buttons[index].Enabled && count >= 24 && matched * 100 >= count * 95
                    && WindowFromPoint3170(center) == buttons[index].Handle;
            }
            samples.Add(buttons[index].Name + " fill=" + matched + "/" + count + " visible=" + Rectangle.Intersect(visibleRow, bounds[index]));
        }
        Color expectedBackground = StudioVisuals312.BackgroundFor(row);
        for (int y = visibleRow.Top + 1; y < visibleRow.Bottom - 1; y += 2)
            for (int x = visibleRow.Left + 1; x < visibleRow.Right - 1; x += 2)
            {
                if (allActions.Any(rectangle => Rectangle.Inflate(rectangle, 2, 2).Contains(x, y))) continue;
                background++; if (ContinuePixelNear3170(image.GetPixel(x, y), expectedBackground)) backgroundMatches++;
            }
        // Testing the empty row area is essential: a stable stale frame with
        // the old side-by-side Retry must not pass merely because History did.
        ready &= sampledButtons > 0 && background >= 24 && backgroundMatches * 100 >= background * 95;
        details = "row_visible=" + visibleRow + " background=" + backgroundMatches + "/" + background + "; " + string.Join("; ", samples);
        return ready;
    }

    private static bool ContinueGradientNear3180(Color actual, double fraction)
    {
        // The expected native R2 secondary-button fill at this interior band.
        // Normal, hover and pressed are all valid; empty panel pixels are not.
        Func<Color, Color, double, Color> mix = (a, b, t) => Color.FromArgb(
            (int)Math.Round(a.R + (b.R - a.R) * t), (int)Math.Round(a.G + (b.G - a.G) * t),
            (int)Math.Round(a.B + (b.B - a.B) * t));
        Color first = Color.FromArgb(29, 43, 68), second = Color.FromArgb(18, 28, 48);
        var starts = new[] { first, mix(first, Color.White, .09), mix(first, StudioTheme.Background, .16) };
        var ends = new[] { second, mix(second, StudioTheme.AccentSecondary, .10), mix(second, StudioTheme.Background, .12) };
        return Enumerable.Range(0, starts.Length).Any(index => ContinuePixelNear3170(actual,
            mix(starts[index], ends[index], Math.Max(0, Math.Min(1, fraction)))));
    }

    private static bool ContinuePixelNear3170(Color actual, Color expected)
    { return Math.Abs(actual.R - expected.R) <= 3 && Math.Abs(actual.G - expected.G) <= 3 && Math.Abs(actual.B - expected.B) <= 3; }

    [DllImport("user32.dll", EntryPoint = "GetForegroundWindow")] private static extern IntPtr GetForegroundWindow3170();
    [DllImport("user32.dll", EntryPoint = "WindowFromPoint")] private static extern IntPtr WindowFromPoint3170(Point point);
    [DllImport("user32.dll", EntryPoint = "GetAncestor")] private static extern IntPtr GetAncestor3170(IntPtr window, uint flags);
    [DllImport("user32.dll", EntryPoint = "GetUpdateRect")]
    [return: MarshalAs(UnmanagedType.Bool)] private static extern bool GetUpdateRect3170(IntPtr window, IntPtr rectangle, [MarshalAs(UnmanagedType.Bool)] bool erase);
    [DllImport("dwmapi.dll", EntryPoint = "DwmFlush")] private static extern int DwmFlush3170();

    internal static void CheckCurrentLayout(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var tabs = Field<TabControl>(form, "tabControl1"); var previousTab = tabs.SelectedTab;
        var timers = new[] { Field<Timer>(form, "diagnosticTimer"), Field<Timer>(form, "studioStateTimer") };
        bool[] enabled = timers.Select(timer => timer.Enabled).ToArray();
        long revision = Autoplayer.CurrentDocumentRevision;
        try
        {
            foreach (var timer in timers) timer.Stop();
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Settle(form);
            CheckStudio(form, check, scenario);
            foreach (var player in Descendants(form).OfType<PreviewPlayerBar315>().ToArray())
            {
                if (player.Name == "OnlinePreviewPlayerBar" || player.Name == "LocalPreviewPlayerBar")
                {
                    bool catalogPlayer = player.Name == "OnlinePreviewPlayerBar";
                    tabs.SelectedTab = Field<TabPage>(form, catalogPlayer ? "MidiFilesTabPage" : "PianoOnlineTabPage"); Settle(form);
                    string surface = catalogPlayer ? "catalog" : "Preview";
                    var transport = Field<Control>(form, "neonTransport3180");
                    var seek = Field<StudioSeekBar315>(form, "neonSeek3180");
                    var volume = Field<StudioSeekBar315>(form, "neonVolume3180");
                    check(!player.Visible && transport.Visible && NeonUiTestRoutes3180.FullyVisible(transport),
                        scenario + ": usability3180 " + surface + " uses the visible shared transport while retaining its existing playback controller");
                    check(volume.TabIndex < seek.TabIndex && seek.TabStop && volume.TabStop,
                        scenario + ": usability3180 " + surface + " transport keeps keyboard access to volume and timeline");
                    CheckChangingCaptions(transport, Field<Button>(form, "neonPause3180"), Field<Label>(form, "neonTime3180"), seek,
                        check, scenario + " / shared " + surface + " transport");
                    continue;
                }
                TabPage page = Ancestor<TabPage>(player);
                if (page != null) tabs.SelectedTab = page;
                Settle(form);
                CheckPlayer(player, check, scenario + " / " + player.Name);
            }
            tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage"); Settle(form);
            PreviewKeyboard3140GuiRegressionTests.CheckKeyboard(form, check, scenario);
            check(Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying,
                scenario + ": usability3140 caption, layout and keyboard-visual fixtures preserve the document and never start game playback");
        }
        finally
        {
            tabs.SelectedTab = previousTab;
            for (int index = 0; index < timers.Length; index++) if (enabled[index]) timers[index].Start();
        }
    }

    internal static void Run(GraphicalUserInterface form, Action<bool, string> check, string output = null)
    {
        CheckPlaybackOptionsMenu(form, check);
        CheckWorkspaceSplitterPersistence(form, check);
        CheckQuickActions(form, check);
        StudioLibrary3140GuiRegressionTests.Run(form, check, output);
    }

    private static void CheckStudio(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var strip = Field<Control>(form, "neonTransport3180");
        var seek = Field<StudioSeekBar315>(form, "neonSeek3180");
        var volume = Field<StudioSeekBar315>(form, "neonVolume3180");
        var time = Field<Label>(form, "neonTime3180");
        var pause = Field<Button>(form, "neonPause3180");
        var actions = new Control[] { Field<Control>(form, "neonDestination3180"), Field<Control>(form, "neonMode3180"),
            Field<Button>(form, "neonStart3180"), pause, Field<Button>(form, "neonStop3180") };
        check(actions.All(control => control.Visible && control.TabStop && control.Parent == strip)
            && actions.Select((control, index) => index == 0 || control.TabIndex > actions[index - 1].TabIndex).All(value => value),
            scenario + ": usability3180 destination, method, Start, Pause and Stop keep their logical native keyboard order"
                + "; " + string.Join("; ", actions.Select(control => control.Name + " tab=" + control.TabIndex + " bounds=" + control.Bounds)));
        var more = Field<Button>(form, "neonPartActions3180");
        var partMenu = Field<ContextMenuStrip>(form, "neonPartMenu3180");
        check(more.Visible && more.TabStop && NeonUiTestRoutes3180.FullyVisible(more)
            && partMenu.Items.Cast<ToolStripItem>().Any(item => item.Name == "NeonExecutionOptions3180"),
            scenario + ": usability3180 the real score menu exposes execution scope and repeat beside the shared transport");
        var scope = Field<ComboBox>(form, "studioExecutionScope");
        var repeat = Field<ComboBox>(form, "unifiedRepeatControl");
        var mode = Field<Button>(form, "studioPlaybackOptions3150");
        check(!scope.IsDisposed && !repeat.IsDisposed && !scope.Visible && !repeat.Visible
            && scope.Parent != null && scope.Parent.Name == "StudioPlaybackControllers3150"
            && scope.Parent.Contains(repeat) && mode.ContextMenuStrip != null,
            scenario + ": usability3180 the visible scope menu keeps the exact existing scope and repeat controllers");
        check(actions.Last().TabIndex < volume.TabIndex && volume.TabIndex < seek.TabIndex
            && volume.TabStop && seek.TabStop,
            scenario + ": usability3180 native keyboard navigation reaches volume and timeline after the transport");
        CheckChangingCaptions(strip, pause, time, seek, check, scenario + " / shared transport");
    }

    private static ContextMenuStrip OpenPlaybackOptions3180(GraphicalUserInterface form)
    {
        var part = NeonUiTestRoutes3180.OpenPartMenu(form);
        part.Items.Cast<ToolStripItem>().Single(item => item.Name == "NeonExecutionOptions3180").PerformClick();
        Application.DoEvents();
        var menu = Field<Button>(form, "studioPlaybackOptions3150").ContextMenuStrip;
        if (menu == null || !menu.Visible) throw new InvalidOperationException("The actual score menu did not open execution and repeat options.");
        return menu;
    }

    private static void CheckPlaybackOptionsMenu(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1"); var previousTab = tabs.SelectedTab;
        var scope = Field<ComboBox>(form, "studioExecutionScope"); int previousScope = scope.SelectedIndex;
        var mode = Field<Button>(form, "studioPlaybackOptions3150");
        ContextMenuStrip menu = mode.ContextMenuStrip;
        long revision = Autoplayer.CurrentDocumentRevision;
        try
        {
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Settle(form);
            menu = OpenPlaybackOptions3180(form); Settle(form);
            check(menu != null && menu.Visible && Field<Button>(form, "neonPartActions3180").Visible
                && menu.Items.Count >= scope.Items.Count
                && Enumerable.Range(0, scope.Items.Count).All(index => menu.Items[index] is ToolStripMenuItem
                    && menu.Items[index].Enabled && menu.Items[index].Text == Convert.ToString(scope.Items[index])),
                "usability3180 the actual score action opens the same native context menu with all three existing scope actions");
            bool routed = menu != null && menu.Items.Count >= scope.Items.Count;
            if (routed)
                for (int index = 0; index < scope.Items.Count; index++)
                {
                    if (!menu.Visible) { menu = OpenPlaybackOptions3180(form); Settle(form); }
                    menu.Items[index].PerformClick(); Settle(form);
                    menu = OpenPlaybackOptions3180(form);
                    routed &= ReferenceEquals(scope, Field<ComboBox>(form, "studioExecutionScope"))
                        && scope.SelectedIndex == index && ((ToolStripMenuItem)menu.Items[index]).Checked;
                }
            check(routed && Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying,
                "usability3140 the real menu routes composition, selection and playlist to the existing scope without editing or playing a document");
        }
        finally
        {
            menu?.Close(); NeonUiTestRoutes3180.CloseMenus(form); scope.SelectedIndex = previousScope; tabs.SelectedTab = previousTab;
        }
    }

    private static void CheckWorkspaceSplitterPersistence(GraphicalUserInterface form, Action<bool, string> check)
    {
        // R2 replaces the visible splitter with a bounded library and an explicit
        // drawer on narrow windows. The old persisted ratio belongs to rollback
        // compatibility and must never be rewritten by these layout transitions.
        var tabs = Field<TabControl>(form, "tabControl1"); var previousTab = tabs.SelectedTab;
        Size previousSize = form.ClientSize;
        double savedRatio = Field<double>(form, "savedPlaylistPaneRatio");
        var library = Field<Control>(form, "neonLibrary3180");
        var score = Field<Control>(form, "neonScore3180");
        var toggle = Field<Button>(form, "neonLibraryToggle3180");
        bool originallyOpen = Field<bool>(form, "neonLibraryOpen3180");
        long revision = Autoplayer.CurrentDocumentRevision;
        try
        {
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            form.ClientSize = new Size(1720, 900); Settle(form);
            check(library.Visible && NeonUiTestRoutes3180.FullyVisible(library) && NeonUiTestRoutes3180.FullyVisible(score)
                && !library.RectangleToScreen(library.ClientRectangle).IntersectsWith(score.RectangleToScreen(score.ClientRectangle))
                && Math.Abs(Field<double>(form, "savedPlaylistPaneRatio") - savedRatio) < .0001,
                "usability3180 a wide real window shows score and library separately while preserving the previous version's saved pane ratio");
            form.ClientSize = new Size(1008, 660); Settle(form);
            if (library.Visible && toggle.Visible) { toggle.PerformClick(); Settle(form); }
            check(toggle.Visible && toggle.TabStop && NeonUiTestRoutes3180.FullyVisible(toggle) && !library.Visible
                && NeonUiTestRoutes3180.FullyVisible(score),
                "usability3180 a narrow real window exposes a reachable explicit library action and keeps the score readable");
            toggle.PerformClick(); Settle(form);
            check(library.Visible && NeonUiTestRoutes3180.FullyVisible(library) && toggle.Text == "Закрыть список"
                && Math.Abs(Field<double>(form, "savedPlaylistPaneRatio") - savedRatio) < .0001,
                "usability3180 opening the real library drawer preserves its saved content and the rollback pane preference");
            toggle.PerformClick(); Settle(form);
            form.ClientSize = new Size(1720, 900); Settle(form);
            check(library.Visible && NeonUiTestRoutes3180.FullyVisible(library) && !toggle.Visible
                && Math.Abs(Field<double>(form, "savedPlaylistPaneRatio") - savedRatio) < .0001
                && Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying,
                "usability3180 closing the drawer and restoring the wide layout preserves document, playback and prior layout preferences");
        }
        finally
        {
            typeof(GraphicalUserInterface).GetField("neonLibraryOpen3180", Private).SetValue(form, originallyOpen);
            form.ClientSize = previousSize; tabs.SelectedTab = previousTab; Settle(form);
        }
    }

    private static void CheckPlayer(PreviewPlayerBar315 player, Action<bool, string> check, string scenario)
    {
        var play = Field<Button>(player, "play"); var time = Field<Label>(player, "time");
        var seek = Field<StudioSeekBar315>(player, "seek");
        check(player.Visible && player.Height >= player.GetPreferredSize(new Size(player.Width, 0)).Height,
            scenario + ": usability3140 the actual player receives its measured timeline and all wrapped action rows");
        CheckChangingCaptions(player, play, time, seek, check, scenario);
        var groups = Field<List<Control>>(player, "groups");
        bool ordered = groups.Select((group, index) => group.TabIndex == index + 1).All(value => value)
            && groups.All(group => group.Controls.Cast<Control>().Where(control => control.TabStop)
                .Select(control => control.TabIndex).SequenceEqual(group.Controls.Cast<Control>().Where(control => control.TabStop)
                    .Select(control => control.TabIndex).OrderBy(index => index)));
        check(seek.TabIndex == 0 && ordered,
            scenario + ": usability3140 seek, play/stop, mode, volume and workspace retain a sequential keyboard route after reparenting");
    }

    private static void CheckChangingCaptions(Control owner, Button play, Label time, StudioSeekBar315 seek,
        Action<bool, string> check, string scenario)
    {
        string originalPlay = play.Text, originalTime = time.Text;
        var observed = Descendants(owner).Concat(new[] { owner, play }).Distinct().ToArray();
        int geometryChanges = 0, fontChanges = 0;
        EventHandler geometry = (sender, args) => geometryChanges++;
        EventHandler font = (sender, args) => fontChanges++;
        try
        {
            owner.PerformLayout(); owner.Parent?.PerformLayout();
            var rectangles = observed.ToDictionary(control => control, control => control.Bounds);
            var fonts = observed.ToDictionary(control => control, control => control.Font);
            foreach (Control control in observed)
            { control.LocationChanged += geometry; control.SizeChanged += geometry; control.FontChanged += font; }
            bool captionsFit = true, clockFits = true, accessible = true;
            string[] clocks = { "0:00 / —", "0:59 / 4:05", "25:00:01 / 125:59:59", "123:45:56 / 234:56:59", "Подготовка…" };
            string[] captions = { "Прослушать", "Подготовка…", "Пауза", "Продолжить", "Пауза…", "Продолжаю…", "Перемотка…", "Остановка…", "Подождите…" };
            for (int index = 0; index < 45; index++)
            {
                play.Text = captions[index % captions.Length]; time.Text = clocks[index % clocks.Length];
                owner.PerformLayout(); play.Parent?.PerformLayout(); owner.Parent?.PerformLayout();
                captionsFit &= ButtonTextFits(play);
                clockFits &= TextRenderer.MeasureText(time.Text, time.Font, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width + time.Padding.Horizontal <= time.ClientSize.Width
                    && time.Font.Height + time.Padding.Vertical <= time.ClientSize.Height;
                accessible &= play.AccessibleName != null && play.AccessibleName.Contains(play.Text)
                    && time.AccessibleName != null && time.AccessibleName.Contains(time.Text)
                    && seek.AccessibleDescription != null && seek.AccessibleDescription.Contains(time.Text);
            }
            check(geometryChanges == 0 && fontChanges == 0
                && observed.All(control => control.Bounds == rectangles[control] && Equals(control.Font, fonts[control])),
                scenario + ": usability3140 changing preparation, pause, resume and long-clock captions do not move or resize controls or change fonts");
            check(captionsFit && clockFits,
                scenario + ": usability3140 native text measurement fits all playback actions and clocks longer than one day without ellipsis");
            check(accessible,
                scenario + ": usability3140 accessible action names and complete timeline descriptions follow the actual displayed state");
            var visible = owner.Controls.Cast<Control>().Where(control => control.Visible).ToArray();
            check(visible.All(control => owner.ClientRectangle.Contains(control.Bounds))
                && !visible.SelectMany((left, index) => visible.Skip(index + 1).Select(right => left.Bounds.IntersectsWith(right.Bounds))).Any(value => value),
                scenario + ": usability3140 actual preview rows are contained and do not overlap");
        }
        finally
        {
            foreach (Control control in observed)
            { control.LocationChanged -= geometry; control.SizeChanged -= geometry; control.FontChanged -= font; }
            play.Text = originalPlay; time.Text = originalTime;
        }
    }

    private static void CheckQuickActions(GraphicalUserInterface owner, Action<bool, string> check)
    {
        long revision = Autoplayer.CurrentDocumentRevision;
        int originalScale = StudioTheme.TextScalePercent;
        try
        {
            foreach (int scale in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(scale);
                using (var dialog = new QuickActionsForm3140(GraphicalUserInterface.CreateQuickActions3140()))
                {
                    dialog.Show(owner); Settle(dialog);
                    var search = Find<TextBox>(dialog, "QuickActionSearch3140");
                    var results = Find<ListBox>(dialog, "QuickActionResults3140");
                    var open = Find<Button>(dialog, "QuickActionOpen3140"); var close = Find<Button>(dialog, "QuickActionClose3140");
                    foreach (bool minimum in new[] { false, true })
                    {
                        if (minimum) dialog.Size = dialog.MinimumSize;
                        Settle(dialog);
                        string label = "usability3140 quick actions text" + scale + (minimum ? " minimum window" : " normal window");
                        check(WithinForm(search, dialog) && WithinForm(results, dialog) && WithinForm(open, dialog) && WithinForm(close, dialog)
                            && search.Height >= search.Font.Height && results.Height >= results.ItemHeight
                            && ButtonTextFits(open) && ButtonTextFits(close) && !open.Bounds.IntersectsWith(close.Bounds),
                            label + ": search, readable result row and complete action captions remain visible inside the real window");
                    }
                    search.Text = "обновления"; Settle(dialog);
                    check(results.Items.Count > 0 && results.Items.Cast<QuickAction3140>().Any(action => action.Id == "updates") && open.Enabled,
                        "usability3140 the real quick-action search finds the update screen without requesting a channel");
                    search.Focus();
                    typeof(Control).GetMethod("OnKeyDown", Private).Invoke(search, new object[] { new KeyEventArgs(Keys.Down) });
                    check(results.Focused, "usability3140 Down in the focused quick-action search transfers focus to a real result without key injection");
                    search.Text = "zzzz-no-matching-action-3140"; Settle(dialog);
                    check(results.Items.Count == 0 && !open.Enabled && dialog.SelectedActionId == null,
                        "usability3140 an empty search result cannot activate a previous action");
                    var args = new object[] { new Message(), Keys.Escape };
                    bool handled = (bool)typeof(QuickActionsForm3140).GetMethod("ProcessCmdKey", Private).Invoke(dialog, args);
                    check(handled && search.TextLength == 0 && dialog.Visible && results.Items.Count > 0,
                        "usability3140 Escape clears an unsuccessful quick-action search and keeps the chooser open");
                    search.Text = "обновления"; Settle(dialog);
                    int target = Enumerable.Range(0, results.Items.Count).First(index => ((QuickAction3140)results.Items[index]).Id == "updates");
                    results.SelectedIndex = target; open.PerformClick();
                    check(dialog.SelectedActionId == "updates" && dialog.DialogResult == DialogResult.OK,
                        "usability3140 the chosen quick action returns only its route identifier to the owner");
                }
            }
            check(Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying,
                "usability3140 quick-action fixtures preserve the composition and do not execute any routed action");
        }
        finally { StudioTheme.SetTextScale(originalScale); }
    }

    private static bool ButtonTextFits(Button button)
    {
        int width = Math.Max(1, button.ClientSize.Width - button.Padding.Horizontal);
        Size measured = TextRenderer.MeasureText(button.Text, button.Font, new Size(width, int.MaxValue),
            TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix);
        return measured.Height + button.Padding.Vertical <= button.ClientSize.Height;
    }
    private static bool WithinForm(Control control, Form form)
    { return control.Visible && control.Width > 0 && control.Height > 0
        && form.ClientRectangle.Contains(form.RectangleToClient(control.RectangleToScreen(control.ClientRectangle))); }
    private static void Settle(Form form)
    { for (int index = 0; index < 3; index++) { form.PerformLayout(); Application.DoEvents(); } }
    private static T Find<T>(Control control, string name) where T : Control
    { return control.Controls.Find(name, true).OfType<T>().Single(); }
    private static T Field<T>(object owner, string name)
    { return (T)owner.GetType().GetField(name, Private).GetValue(owner); }
    private static T Ancestor<T>(Control control) where T : Control
    { for (Control parent = control.Parent; parent != null; parent = parent.Parent) if (parent is T) return (T)parent; return null; }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
}
