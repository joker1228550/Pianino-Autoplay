using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Inspect actual R2 layout after native resize, density, scale and view changes.
// Canonical hidden controllers remain tested separately by the catalog suites.
internal static class CatalogLayout3122GuiRegressionTests
{
    internal static void CheckCurrentLayout(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var page = Field<TabPage>(form, "MidiFilesTabPage");
        var root = Field<Panel>(form, "onlineCompactRoot3180");
        var header = Field<Panel>(form, "onlineCompactHeader3180");
        var body = Field<Panel>(form, "onlineCompactBody3180");
        var footer = Field<Panel>(form, "onlineCompactFooter3180");
        var cards = Field<StudioCatalogCards3180>(form, "onlineCards3180");
        var site = Field<Panel>(form, "onlineSiteHost");
        int offset = -root.AutoScrollPosition.Y;
        check(page.Visible, scenario + ": MIDI layout assertions run on the visible page");
        check(root.Parent == page && page.ClientRectangle.Contains(root.Bounds) && !page.HorizontalScroll.Visible
            && !root.HorizontalScroll.Visible, scenario + ": the real compact catalog stays within its page width without horizontal scrolling");
        check(header.Parent == root && body.Parent == root && footer.Parent == root
            && header.Right <= root.ClientSize.Width && body.Right <= root.ClientSize.Width && footer.Right <= root.ClientSize.Width,
            scenario + ": search, content and status share the actual bounded compact root");
        check(header.Bottom <= body.Top && body.Bottom <= footer.Top && body.Height >= (int)Math.Round(88 * StudioTheme.DpiScale(form)),
            scenario + ": search, usable card/browser area and footer have separate nonoverlapping vertical space");
        check(!Field<Control>(form, "onlinePlayerBar312").Visible
            && NeonUiTestRoutes3180.Named<Control>(form, "NeonGlobalTransport3180").Visible,
            scenario + ": the catalog shares the single visible transport instead of a duplicate parked player");

        CatalogUi3180Fixture.Reach(footer);
        check(NeonUiTestRoutes3180.FullyVisible(footer) && RowSiblingsFit(footer),
            scenario + ": complete status, pager and active Cancel are reachable through the actual native viewport");
        foreach (Button button in footer.Controls.OfType<Button>().Where(button => button.Visible))
            check(CatalogUi3180Fixture.CaptionFits(button), scenario + ": footer action caption fits " + button.Name);
        CatalogUi3180Fixture.Reach(header);
        var search = Field<TextBox>(form, "onlineSearch");
        var find = Field<Button>(form, "onlineSearchButton");
        check(NeonUiTestRoutes3180.FullyVisible(search) && search.Width >= 80 && search.Height >= search.Font.Height,
            scenario + ": native search remains readable and reachable at this text scale");
        check(RowSiblingsFit(header) && NeonUiTestRoutes3180.FullyVisible(find),
            scenario + ": search and compact commands neither overlap nor leave their header");
        foreach (Button button in header.Controls.OfType<Button>().Where(button => button.Visible))
            check(CatalogUi3180Fixture.CaptionFits(button), scenario + ": header action caption fits " + button.Name);

        if (site.Visible)
        {
            var view = Field<Button>(form, "onlineCompactViewButton3180");
            check(view.Visible && view.Enabled && site.Parent == body,
                scenario + ": embedded website retains an actual visible route back to the catalog");
            int required = site.Controls.OfType<Form>().Select(browser => browser.MinimumSize.Height).DefaultIfEmpty(0).Max();
            check(required > 0 && site.Controls.OfType<Form>().All(browser => browser.Height >= required)
                && (site.ClientSize.Height >= required || site.AutoScroll && site.AutoScrollMinSize.Height >= required),
                scenario + ": embedded browser retains its measured status, viewport and action budget using real scrolling when short");
        }
        else if (Field<Control>(form, "onlineCompactImport3180").Visible)
        {
            var url = Field<Control>(form, "onlineUrl");
            CatalogUi3180Fixture.Reach(url);
            check(NeonUiTestRoutes3180.FullyVisible(url), scenario + ": expanded import exposes the real URL input through its native scrollbars");
        }
        else if (Field<Control>(form, "onlineCard").Visible)
        {
            var actions = Field<Control>(form, "onlineDetailsActions");
            CatalogUi3180Fixture.Reach(actions);
            check(RowSiblingsFit(actions) && actions.Controls.OfType<Button>().Where(button => button.Visible).All(CatalogUi3180Fixture.CaptionFits),
                scenario + ": expanded real composition actions stay separate and readable");
        }
        else
        {
            check(cards.Visible && cards.Parent != null && cards.Parent.ClientRectangle.Contains(cards.Bounds)
                && Field<CatalogSongListView>(form, "onlineSongs").CardsActive3180,
                scenario + ": the native card surface displays the canonical catalog model inside its actual body");
            var filters = CatalogUi3180Fixture.OpenFilters(form);
            foreach (string name in new[] { "catalog.filter.sort", "catalog.filter.period", "catalog.filter.authors" })
                check(CatalogUi3180Fixture.Item(filters, name).HasDropDownItems,
                    scenario + ": real filter options remain available via " + name);
            filters.Close();
        }
        root.AutoScrollPosition = new Point(0, offset); Application.DoEvents();
    }

    private static bool RowSiblingsFit(Control parent)
    {
        Control[] children = parent.Controls.Cast<Control>().Where(control => control.Visible).ToArray();
        for (int index = 0; index < children.Length; index++)
        {
            if (!parent.ClientRectangle.Contains(children[index].Bounds)) return false;
            for (int next = index + 1; next < children.Length; next++)
                if (children[index].Bounds.IntersectsWith(children[next].Bounds)) return false;
        }
        return true;
    }

    private static T Field<T>(object value, string name) { return CatalogUi3180Fixture.Field<T>(value, name); }
}
