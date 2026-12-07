using System;
using System.Collections.Generic;
using System.Drawing;
using System.Diagnostics;
using System.Threading;
using System.Linq;
using System.Reflection;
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
        while (parents.Count > 0) { parents.Pop().ShowDropDown(); Application.DoEvents(); }
        if (!item.Available || item.Owner == null || !item.Owner.Visible)
            throw new InvalidOperationException("The catalog command is not in an open native popup: " + name);
        return item;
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
