using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Shared native test navigation. These helpers use the visible production
// surfaces and their existing event handlers; they do not synthesize sessions,
// replace controllers, or treat the parked legacy controls as user actions.
internal static class NeonUiTestRoutes3180
{
    internal static T Named<T>(Control parent, string name) where T : Control
    { return Descendants(parent).OfType<T>().Single(control => control.Name == name); }

    internal static IEnumerable<Control> Descendants(Control parent)
    {
        foreach (Control child in parent.Controls)
        { yield return child; foreach (Control nested in Descendants(child)) yield return nested; }
    }

    internal static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(target); }

    internal static void Navigate(GraphicalUserInterface form, int section)
    {
        if (section == 2)
        {
            var menu = OpenToolsMenu(form);
            menu.Items.Cast<ToolStripItem>().Single(item => item.Text == "Ноты и паузы").PerformClick();
            menu.Close();
        }
        else Field<StudioNavigationButton[]>(form, "studioNavigation")[section].PerformClick();
        Pump(Field<Task>(form, "studioTabTransitionTask"));
    }

    internal static ContextMenuStrip OpenToolsMenu(GraphicalUserInterface form)
    {
        var button = Field<Button>(form, "workbenchMenuButton");
        button.PerformClick(); Application.DoEvents();
        var menu = button.ContextMenuStrip;
        if (menu == null || !menu.Visible) throw new InvalidOperationException("The visible Tools action did not open its native menu.");
        return menu;
    }

    internal static void LocalAutomatic(GraphicalUserInterface form)
    {
        var destination = Named<StudioSegment3180>(form, "NeonDestination3180");
        var mode = Named<StudioSegment3180>(form, "NeonMode3180");
        if (!destination.Enabled || !mode.Enabled) throw new InvalidOperationException("The actual idle transport cannot change destination/method.");
        destination.SelectItem(1); mode.SelectItem(0); Application.DoEvents();
    }

    internal static ContextMenuStrip OpenPartMenu(GraphicalUserInterface form)
    {
        var toggle = Named<Button>(form, "NeonLibraryToggle3180");
        if (toggle.Visible && Named<Control>(form, "NeonLibrary3180").Visible) toggle.PerformClick();
        var button = Named<Button>(form, "NeonPartActions3180");
        CatalogUi3180Fixture.Reach(button);
        button.PerformClick(); Application.DoEvents();
        var menu = Field<ContextMenuStrip>(form, "neonPartMenu3180");
        if (!menu.Visible) throw new InvalidOperationException("The visible part action did not open its native menu.");
        return menu;
    }

    internal static ContextMenuStrip OpenLibraryMenu(GraphicalUserInterface form)
    {
        ShowLibrary(form);
        var button = Named<Button>(form, "NeonCollection3180");
        CatalogUi3180Fixture.Reach(button);
        button.PerformClick(); Application.DoEvents();
        var menu = Field<ContextMenuStrip>(form, "playlistCollectionsMenu");
        if (!menu.Visible) throw new InvalidOperationException("The visible library action did not open its native menu.");
        return menu;
    }

    internal static void ShowLibrary(GraphicalUserInterface form)
    {
        if (!Named<Control>(form, "NeonLibrary3180").Visible)
            Named<Button>(form, "NeonLibraryToggle3180").PerformClick();
        Application.DoEvents();
    }

    internal static ToolStripItem OpenPreservedCommand(GraphicalUserInterface form, int id)
    {
        ToolStripItem item = form.NeonPreservedCommand3180(id);
        if (item == null || item.Owner == null) throw new InvalidOperationException("Missing preserved command " + id);
        var parents = new Stack<ToolStripMenuItem>();
        ToolStrip owner = item.Owner;
        for (var drop = owner as ToolStripDropDown; drop != null && drop.OwnerItem != null; drop = owner as ToolStripDropDown)
        {
            var parent = (ToolStripMenuItem)drop.OwnerItem; parents.Push(parent); owner = parent.Owner;
        }
        if (ReferenceEquals(owner, Field<ContextMenuStrip>(form, "neonPartMenu3180"))) OpenPartMenu(form);
        else if (ReferenceEquals(owner, Field<ContextMenuStrip>(form, "playlistCollectionsMenu"))) OpenLibraryMenu(form);
        else if (ReferenceEquals(owner, Field<ContextMenuStrip>(form, "playlistActionsMenu")))
        {
            ShowLibrary(form);
            var list = Field<ListBox>(form, "PlaylistSongsListBox");
            CatalogUi3180Fixture.Reach(list);
            if (!FullyVisible(list)) throw new InvalidOperationException("The composition menu anchor is outside the native viewport.");
            ((ContextMenuStrip)owner).Show(list, new Point(Math.Min(40, list.Width - 1), Math.Min(32, list.Height - 1)));
        }
        else if (ReferenceEquals(owner, Field<ContextMenuStrip>(form, "playlistAddMenu")))
        { ShowLibrary(form); Named<Button>(form, "NeonAddMusic3180").PerformClick(); }
        else throw new InvalidOperationException("Preserved command " + id + " has no visible tested menu route.");
        while (parents.Count > 0) { parents.Pop().ShowDropDown(); Application.DoEvents(); }
        Application.DoEvents();
        if (!item.Available || !item.Owner.Visible) throw new InvalidOperationException("Command " + id + " is not visible in the native popup.");
        return item;
    }

    internal static void ClickPreservedCommand(GraphicalUserInterface form, int id)
    {
        ToolStripItem item = OpenPreservedCommand(form, id);
        if (!item.Enabled) throw new InvalidOperationException("Command " + id + " is unexpectedly disabled.");
        item.PerformClick();
        CloseMenus(form); Application.DoEvents();
    }

    internal static void CloseMenus(GraphicalUserInterface form)
    {
        foreach (string name in new[] { "neonPartMenu3180", "playlistCollectionsMenu", "playlistActionsMenu", "playlistAddMenu" })
            Field<ContextMenuStrip>(form, name).Close();
    }

    internal static bool FullyVisible(Control control)
    {
        if (control == null || !control.Visible || !control.IsHandleCreated || control.Width <= 0 || control.Height <= 0) return false;
        Rectangle screen = control.RectangleToScreen(control.ClientRectangle);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
            if (!parent.Visible || !parent.IsHandleCreated || !parent.RectangleToScreen(parent.ClientRectangle).Contains(screen)) return false;
        return control.FindForm() != null;
    }

    internal static void Pump(Task task)
    {
        if (task == null) return;
        var clock = Stopwatch.StartNew();
        while (!task.IsCompleted)
        { if (clock.Elapsed.TotalSeconds > 20) throw new TimeoutException("Native UI route did not complete."); Application.DoEvents(); Thread.Sleep(1); }
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
}
