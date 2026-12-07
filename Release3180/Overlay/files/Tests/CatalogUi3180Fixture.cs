using System;
using System.Collections.Generic;
using System.Drawing;
using System.Diagnostics;
using System.Threading;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Native routes to the production catalog. The hidden ListView remains the
// canonical data/selection model; only the cards and these menus are user UI.
internal static class CatalogUi3180Fixture
{
    internal static T Field<T>(object value, string name)
    { return NeonUiTestRoutes3180.Field<T>(value, name); }

    internal static ContextMenuStrip OpenMore(GraphicalUserInterface form)
    { return Open(form, "onlineCompactMore3180", "onlineCompactMoreMenu3180"); }

    internal static ContextMenuStrip OpenFilters(GraphicalUserInterface form)
    { return Open(form, "onlineCompactFilters3180", "onlineCompactFilterMenu3180"); }

    internal static ContextMenuStrip OpenViews(GraphicalUserInterface form)
    { return Open(form, "onlineCompactViewButton3180", "onlineCompactViewMenu3180"); }

    private static ContextMenuStrip Open(GraphicalUserInterface form, string buttonField, string menuField)
    {
        var button = Field<Button>(form, buttonField);
        Reach(button);
        if (!NeonUiTestRoutes3180.FullyVisible(button) || !button.Enabled)
            throw new InvalidOperationException("The actual catalog action is not reachable: " + buttonField);
        button.PerformClick(); Application.DoEvents();
        var menu = Field<ContextMenuStrip>(form, menuField);
        if (!menu.Visible) throw new InvalidOperationException("Catalog action did not show its native menu: " + menuField);
        return menu;
    }

    internal static ToolStripMenuItem Item(ToolStrip menu, string name)
    {
        foreach (ToolStripItem item in menu.Items)
        {
            var command = item as ToolStripMenuItem;
            if (command == null) continue;
            if (command.Name == name) return command;
            if (!command.HasDropDownItems) continue;
            ToolStripMenuItem nested = ItemOrNull(command.DropDown, name);
            if (nested != null) return nested;
        }
        throw new InvalidOperationException("Missing catalog menu command: " + name);
    }

    private static ToolStripMenuItem ItemOrNull(ToolStrip menu, string name)
    {
        foreach (ToolStripItem item in menu.Items)
        {
            var command = item as ToolStripMenuItem;
            if (command == null) continue;
            if (command.Name == name) return command;
            if (!command.HasDropDownItems) continue;
            var nested = ItemOrNull(command.DropDown, name);
            if (nested != null) return nested;
        }
        return null;
    }

    internal static ToolStripMenuItem ShowItem(ContextMenuStrip menu, string name)
    {
        ToolStripMenuItem item = Item(menu, name);
        var parents = new Stack<ToolStripMenuItem>();
        for (var owner = item.Owner as ToolStripDropDown; owner != null && owner.OwnerItem != null;
            owner = owner.OwnerItem.Owner as ToolStripDropDown)
            parents.Push((ToolStripMenuItem)owner.OwnerItem);
        while (parents.Count > 0)
        {
            // Follow the native keyboard/mouse route: the ancestor is the
            // selected menu item before its child popup opens. Merely calling
            // ShowDropDown leaves another row selected and its menu timer can
            // dismiss the just-opened child during the next message pump.
            var parent = parents.Pop(); parent.Select(); parent.ShowDropDown();
            Application.DoEvents();
        }
        if (!item.Available || item.Owner == null || !item.Owner.Visible)
            throw new InvalidOperationException("The catalog command is not in an open native popup: " + name);
        if (item.Enabled) item.Select();
        return item;
    }

    internal static void RecordPopup(ToolStripDropDown popup, string state)
    {
        Console.WriteLine("CATALOG_POPUP state=" + state + " visible=" + popup.Visible
            + " bounds=" + popup.Bounds + " client=" + popup.ClientRectangle + " padding=" + popup.Padding
            + " scale=" + StudioTheme.TextScalePercent + " screen=" + Screen.FromControl(popup).WorkingArea);
        foreach (ToolStripItem item in popup.Items)
            Console.WriteLine("CATALOG_POPUP_ITEM state=" + state + " name=" + item.Name
                + " visible=" + item.Visible + " available=" + item.Available + " selected=" + item.Selected
                + " enabled=" + item.Enabled + " bounds=" + item.Bounds + " font=" + item.Font.Name
                + "/" + item.Font.Size + " fits_owner=" + popup.ClientRectangle.Contains(item.Bounds));
        string evidence = Environment.GetEnvironmentVariable("PIANINO_CATALOG_HEADER_EVIDENCE");
        if (string.IsNullOrWhiteSpace(evidence) || !popup.IsHandleCreated || popup.ClientSize.Width < 1 || popup.ClientSize.Height < 1) return;
        System.IO.Directory.CreateDirectory(evidence);
        using (var image = new Bitmap(popup.ClientSize.Width, popup.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(image))
                graphics.CopyFromScreen(popup.PointToScreen(Point.Empty), Point.Empty, image.Size);
            string safe = new string(state.Select(c => char.IsLetterOrDigit(c) || c == '-' ? c : '-').ToArray());
            image.Save(System.IO.Path.Combine(evidence, "catalog-popup-" + safe + ".png"), System.Drawing.Imaging.ImageFormat.Png);
        }
    }

    internal static void Click(ContextMenuStrip menu, string name)
    {
        var item = ShowItem(menu, name);
        if (!item.Enabled) throw new InvalidOperationException("The catalog command is disabled: " + name);
        item.PerformClick();
        if (!menu.IsDisposed) menu.Close();
        Application.DoEvents();
    }

    internal static void More(GraphicalUserInterface form, string name) { Click(OpenMore(form), name); }
    internal static void Filter(GraphicalUserInterface form, string name) { Click(OpenFilters(form), name); }
    internal static void ChooseView(GraphicalUserInterface form, int view)
    {
        Click(OpenViews(form), "catalog.view." + view);
        var watch = Stopwatch.StartNew();
        while (Field<bool>(form, "onlineChangingView"))
        { if (watch.Elapsed.TotalSeconds > 20) throw new TimeoutException("Actual catalog source transition did not finish."); Application.DoEvents(); Thread.Sleep(1); }
        Application.DoEvents();
    }
    internal static void Details(GraphicalUserInterface form) { More(form, "catalog.details"); }
    internal static void Import(GraphicalUserInterface form) { More(form, "catalog.import"); }

    internal static void Back(GraphicalUserInterface form)
    {
        var back = Field<Button>(form, "onlineCompactBack3180"); Reach(back);
        if (!NeonUiTestRoutes3180.FullyVisible(back) || !back.Enabled)
            throw new InvalidOperationException("The catalog Back action is not reachable.");
        back.PerformClick(); Application.DoEvents();
    }

    internal static void PreviewSelection(GraphicalUserInterface form)
    { More(form, "catalog.selection.listen"); }

    internal static void Stop(GraphicalUserInterface form)
    {
        var stop = NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180");
        if (!NeonUiTestRoutes3180.FullyVisible(stop) || !stop.Enabled)
            throw new InvalidOperationException("The shared Stop action is not reachable.");
        stop.PerformClick(); Application.DoEvents();
    }

    internal static void Reach(Control control)
    {
        if (control == null) throw new ArgumentNullException(nameof(control));
        // Inner to outer: first put the actual target inside its section, then
        // expose that section through the compact catalog's tiny-window fallback.
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
        {
            var viewport = parent as ScrollableControl;
            if (viewport != null && viewport.AutoScroll) CatalogViewport3163GuiFixture.Reach(viewport, control);
        }
        Application.DoEvents();
    }

    internal static void ScrollToEnd(ScrollableControl viewport)
    {
        if (viewport == null || !viewport.IsHandleCreated || !viewport.Visible)
            throw new InvalidOperationException("The actual scrolling viewport is not visible.");
        if (Environment.OSVersion.Platform == PlatformID.Win32NT)
        {
            // AutoScrollPosition alone skips ScrollableControl.OnScroll and
            // its production layout subscriber. Use the same owned-window
            // message as the native scrollbar's bottom command.
            SendScroll3180(viewport.Handle, 0x0115, new IntPtr(7), IntPtr.Zero);
            SendScroll3180(viewport.Handle, 0x0115, new IntPtr(8), IntPtr.Zero);
        }
        else viewport.AutoScrollPosition = new Point(0, viewport.AutoScrollMinSize.Height);
        Application.DoEvents();
    }

    [DllImport("user32.dll", EntryPoint = "SendMessageW")]
    private static extern IntPtr SendScroll3180(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

    internal static bool CaptionFits(Button button)
    {
        if (button.Text.Length == 0) return true;
        using (var image = new Bitmap(Math.Max(1, button.Width), Math.Max(1, button.Height)))
        using (var graphics = Graphics.FromImage(image))
        {
            var studio = button as StudioButton;
            if (studio != null)
            {
                var layout = studio.GetContentLayout3151(graphics);
                Size required = TextRenderer.MeasureText(graphics, button.Text, layout.TextFont,
                    new Size(int.MaxValue, int.MaxValue), TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine);
                return required.Width <= layout.TextBounds.Width && required.Height <= layout.TextBounds.Height;
            }
            Size natural = TextRenderer.MeasureText(graphics, button.Text, button.Font, Size.Empty,
                TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine);
            return natural.Width <= button.Width - button.Padding.Horizontal && natural.Height <= button.Height - button.Padding.Vertical;
        }
    }
}
