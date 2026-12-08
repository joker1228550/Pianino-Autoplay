using System;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

/// <summary>
/// Native Windows geometry/focus checks on the caller's already isolated form.
/// This helper neither starts audio nor creates a browser/update session.
/// </summary>
internal static class StudioVisual312GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void RunForForm(GraphicalUserInterface form, Action<bool, string> check)
    {
        int priorScale = StudioTheme.TextScalePercent;
        bool priorCompact = StudioTheme.Compact;
        Size priorSize = form.ClientSize, priorMinimum = form.MinimumSize;
        var tabs = Field<TabControl>(form, "tabControl1");
        TabPage priorTab = tabs.SelectedTab;
        long revision = Autoplayer.CurrentDocumentRevision;
        var preview = Field<TabPage>(form, "PianoOnlineTabPage");
        var navigation = NeonUiTestRoutes3180.Named<Panel>(form, "NeonNavigation3180");
        string[] expectedNavigation = { "Студия", "Каталог MIDI", "Каталог нот", "Импорт", "YouTube → MIDI",
            "Предосмотр", "Настройки", "Помощь" };
        try
        {
            form.MinimumSize = Size.Empty;
            foreach (int percent in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(percent);
                foreach (bool compact in new[] { false, true })
                {
                    StudioTheme.Compact = compact;
                    StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
                    foreach (Size size in new[] { new Size(1008, 601), new Size(1180, 720), new Size(1440, 900) })
                    {
                        form.ClientSize = size;
                        var studio = Field<TabPage>(form, "MainTabPage"); tabs.SelectedTab = studio;
                        form.PerformLayout(); Application.DoEvents(); form.PerformLayout();
                        string label = percent + "% " + (compact ? "compact " : "comfortable ") + size.Width;
                        float scale = StudioTheme.DpiScale(form);
                        var editorHost = Find<Control>(studio, "StudioScoreHost");
                        var viewport = NeonUiTestRoutes3180.Named<Panel>(form, "NeonScore3180");
                        bool studioFits = viewport.AutoScroll && editorHost.Height >= StudioVisuals312.Scale(64, scale)
                            && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180"))
                            && !viewport.RectangleToScreen(viewport.ClientRectangle).IntersectsWith(
                                NeonUiTestRoutes3180.Named<Control>(form, "NeonGlobalTransport3180").RectangleToScreen(
                                    NeonUiTestRoutes3180.Named<Control>(form, "NeonGlobalTransport3180").ClientRectangle));
                        check(studioFits, label + ": Studio scrolls its central workspace before collapsing the editor and keeps game transport visible"
                            + (studioFits ? "" : WorkspaceGeometry(form)));
                        NeonUiTestRoutes3180.ShowLibrary(form);
                        var playlist = Field<ListBox>(form, "PlaylistSongsListBox");
                        bool playlistFits = playlist.ClientSize.Height >= playlist.ItemHeight && playlist.ClientSize.Width >= 20
                            && playlist.Parent.ClientRectangle.Contains(playlist.Bounds);
                        check(playlistFits, label + ": wrapped playlist actions retain at least one complete selectable list row"
                            + (playlistFits ? "" : WorkspaceGeometry(form)));
                        string searchGeometry;
                        bool searchFits = PlaylistSearchFits(form, out searchGeometry);
                        check(searchFits, label + ": playlist search stays usable and every sort caption fits with its arrow and owned bounds"
                            + (searchFits ? "" : searchGeometry));
                        tabs.SelectedTab = preview;
                        form.PerformLayout(); Application.DoEvents(); form.PerformLayout();
                        var entries = navigation.Controls.OfType<StudioNavigationButton>().OrderBy(item => item.Top).ToArray();
                        check(entries.Select(item => item.Text).SequenceEqual(expectedNavigation)
                            && entries.Select(item => item.TabIndex).Distinct().Count() == expectedNavigation.Length
                            && entries.All(item => item.TabStop && item.Left >= 0 && item.Right <= navigation.ClientSize.Width)
                            && !navigation.HorizontalScroll.Visible,
                            label + ": sidebar preserves actions/tab order and fits without horizontal scrolling");
                        var layout = Find<TableLayoutPanel>(preview, "StudioPreviewLayout312");
                        var heading = Find<Control>(preview, "StudioPreviewHeading312");
                        var notes = Find<Control>(preview, "StudioPreviewNotesSurface312");
                        var legacyPlayer = Find<PreviewPlayerBar315>(form, "LocalPreviewPlayerBar");
                        var options = Find<StudioActionRow3122>(preview, "NeonPreviewOptions3180");
                        var player = NeonUiTestRoutes3180.Named<Control>(form, "NeonGlobalTransport3180");
                        var text = Field<Control>(form, "PianoOnlineNoteTextBox");
                        var choose = Field<Button>(form, "previewChooseSongButton");
                        var mode = Field<ComboBox>(form, "previewSourceMode");
                        var workspace = Field<Button>(form, "previewWorkspaceButton");
                        Rectangle headingBounds = In(layout, heading), notesBounds = In(layout, text);
                        check(choose.Parent == heading && notesBounds.Top - headingBounds.Bottom >= StudioVisuals312.Scale(20, scale),
                            label + ": source text has a real inset/gap below the Studio picker instead of touching the toolbar");
                        bool pickerFits = heading.ClientRectangle.Contains(choose.Bounds)
                            && Field<Label>(form, "pianoOnlineTitleLabel").Right <= choose.Left
                            && choose.Width >= choose.GetPreferredSize(Size.Empty).Width;
                        check(pickerFits, label + ": the complete Studio picker fits its heading without overlapping the title or clipping the caption"
                            + (pickerFits ? "" : "; heading=" + heading.ClientRectangle + ", picker=" + choose.Bounds
                                + ", preferred=" + choose.GetPreferredSize(Size.Empty) + ", title=" + Field<Label>(form, "pianoOnlineTitleLabel").Bounds));
                        CatalogUi3180Fixture.Reach(options);
                        check(!legacyPlayer.Visible && options.Parent == layout
                            && layout.RowStyles[layout.GetRow(options)].SizeType == SizeType.Absolute
                            && layout.RowStyles[layout.GetRow(options)].Height >= options.GetPreferredSize(new Size(options.Width, 0)).Height
                            && IsWithin(mode, options) && IsWithin(workspace, options)
                            && options.Height >= options.GetPreferredSize(new Size(options.Width, 0)).Height
                            && NeonUiTestRoutes3180.FullyVisible(mode) && NeonUiTestRoutes3180.FullyVisible(workspace),
                            label + ": the measured Preview options row keeps the original source/workspace actions reachable without a duplicate player");
                        check(notes.Height >= StudioVisuals312.Scale(112, scale) && options.Bottom <= layout.ClientSize.Height
                            && Field<Label>(form, "pianoModeLabel").Bottom <= layout.ClientSize.Height
                            && NeonUiTestRoutes3180.FullyVisible(player),
                            label + ": scrolling protects the notes, source options and status while the single shared player remains visible");
                        check(Field<Label>(form, "pianoOnlineTitleLabel").Font.SizeInPoints == StudioTheme.TitleFont.SizeInPoints
                            && Field<Label>(form, "pianoNotationLegendLabel").ForeColor == StudioTheme.Muted,
                            label + ": heading and secondary text roles survive repeated theme/scale application");
                    }
                }
            }
            CheckPlaylistSearchWidthChanges(form, check);
            tabs.SelectedTab = preview; Application.DoEvents();
            var focusTarget = Field<Button>(form, "previewChooseSongButton");
            focusTarget.Focus(); Application.DoEvents();
            check(focusTarget.Focused && focusTarget.TabStop,
                "preview navigation remains keyboard-focusable after responsive relayout");
            check(Autoplayer.CurrentDocumentRevision == revision && !Autoplayer.IsPlaying,
                "theme, density and preview layout changes preserve the document and never start game playback");
        }
        finally
        {
            StudioTheme.SetTextScale(priorScale); StudioTheme.Compact = priorCompact;
            StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            form.MinimumSize = priorMinimum; form.ClientSize = priorSize; tabs.SelectedTab = priorTab;
            form.PerformLayout(); Application.DoEvents();
        }
    }

    private static bool PlaylistSearchFits(GraphicalUserInterface form, out string diagnostic, bool inspectMenu = true)
    {
        var search = Field<TextBox>(form, "playlistSearch");
        var reset = Field<Button>(form, "playlistSearchReset3140");
        var sort = Field<ComboBox>(form, "playlistSort");
        var owner = Field<Control>(form, "playlistSearchHost3140");
        CatalogUi3180Fixture.Reach(search);
        int minimumSearch = StudioVisuals312.Scale(112, StudioTheme.DpiScale(search));
        bool fits = search.Width >= minimumSearch && search.Visible && reset.Visible
            && owner.ClientRectangle.Contains(search.Bounds) && owner.ClientRectangle.Contains(reset.Bounds)
            && !search.Bounds.IntersectsWith(reset.Bounds)
            && NeonUiTestRoutes3180.FullyVisible(search) && NeonUiTestRoutes3180.FullyVisible(reset);
        string popupGeometry = "";
        if (inspectMenu)
        {
            var menu = NeonUiTestRoutes3180.OpenLibraryMenu(form);
            var group = menu.Items.OfType<ToolStripMenuItem>().Single(item => item.Name == "NeonSortLibrary3180");
            group.Select(); group.ShowDropDown(); Application.DoEvents();
            var choices = group.DropDownItems.OfType<ToolStripMenuItem>().ToArray();
            bool menuFits = group.DropDown.Visible && choices.Length == sort.Items.Count
                && choices.Select(item => item.Text).SequenceEqual(sort.Items.Cast<object>().Select(sort.GetItemText))
                && choices.All(item => item.Visible && group.DropDown.ClientRectangle.Contains(item.Bounds)
                    && TextRenderer.MeasureText(item.Text, item.Font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width <= item.Width - 24)
                && choices.Count(item => item.Checked) == 1 && choices[sort.SelectedIndex].Checked;
            fits &= menuFits;
            popupGeometry = "; sort popup=" + group.DropDown.Bounds + "/client=" + group.DropDown.ClientRectangle
                + "/visible=" + group.DropDown.Visible + "/choices=" + choices.Length;
            if (!menuFits)
                CatalogUi3180Fixture.RecordPopup(group.DropDown, "library-sort-" + StudioTheme.TextScalePercent
                    + "-" + (StudioTheme.Compact ? "compact" : "comfortable") + "-" + form.ClientSize.Width);
            group.HideDropDown(); menu.Close();
        }
        diagnostic = "; owner=" + owner.Bounds + ", search=" + search.Bounds + "/min=" + minimumSearch
            + ", reset=" + reset.Bounds + ", sort index=" + sort.SelectedIndex + popupGeometry;
        return fits;
    }

    private static void CheckPlaylistSearchWidthChanges(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        var search = Field<TextBox>(form, "playlistSearch");
        var sort = Field<ComboBox>(form, "playlistSort");
        var reset = Field<Button>(form, "playlistSearchReset3140");
        string priorSearch = search.Text; int priorSort = sort.SelectedIndex;
        int changes = 0; EventHandler changed = (sender, args) => changes++;
        try
        {
            StudioTheme.SetTextScale(100); StudioTheme.Compact = true;
            StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
            form.ClientSize = new Size(1008, 601); Settle(form); NeonUiTestRoutes3180.ShowLibrary(form);
            search.Text = "3170 layout probe"; sort.SelectedIndex = 2;
            search.Focus(); search.Select(2, 3); Settle(form);
            IntPtr searchHandle = search.Handle; Control searchOwner = search.Parent;
            search.TextChanged += changed; sort.SelectedIndexChanged += changed;
            string diagnostic;
            bool narrow = PlaylistSearchFits(form, out diagnostic, false)
                && NeonUiTestRoutes3180.Named<Button>(form, "NeonLibraryToggle3180").Visible;
            check(narrow, "narrow library drawer preserves a fully usable search/reset pair without clipping" + (narrow ? "" : diagnostic));
            form.ClientSize = new Size(1720, 1000); Settle(form);
            bool wide = PlaylistSearchFits(form, out diagnostic, false)
                && !NeonUiTestRoutes3180.Named<Button>(form, "NeonLibraryToggle3180").Visible;
            check(wide, "width-only expansion restores the shared library column without replacing its search input" + (wide ? "" : diagnostic));
            form.ClientSize = new Size(1008, 601); Settle(form);
            bool preserved = PlaylistSearchFits(form, out diagnostic, false)
                && search.Text == "3170 layout probe" && sort.SelectedIndex == 2 && changes == 0
                && search.Handle == searchHandle && ReferenceEquals(search.Parent, searchOwner) && search.Focused
                && search.SelectionStart == 2 && search.SelectionLength == 3;
            check(preserved, "narrow/wide/narrow library relayout preserves query, sort model, native input/owner, focus and text selection"
                + (preserved ? "" : diagnostic + "; changes=" + changes + ", focus=" + search.Focused
                    + ", selection=" + search.SelectionStart + "/" + search.SelectionLength));
            bool nextReset = form.SelectNextControl(search, true, true, true, false) && reset.Focused;
            var collection = NeonUiTestRoutes3180.Named<Button>(form, "NeonCollection3180");
            bool reachesMenu = ReachByTab(form, reset, collection);
            var menu = NeonUiTestRoutes3180.OpenLibraryMenu(form);
            var sortGroup = menu.Items.OfType<ToolStripMenuItem>().Single(item => item.Name == "NeonSortLibrary3180");
            sortGroup.Select(); sortGroup.ShowDropDown(); Application.DoEvents();
            check(nextReset && reachesMenu && sortGroup.DropDown.Visible && sortGroup.DropDownItems.Count == sort.Items.Count,
                "the library keeps native Tab access from search to reset and the real sort-menu entry point");
            sortGroup.HideDropDown(); menu.Close();
        }
        finally
        {
            search.TextChanged -= changed; sort.SelectedIndexChanged -= changed;
            search.Text = priorSearch; sort.SelectedIndex = priorSort;
        }
    }

    private static bool ReachByTab(Form form, Control start, Control target)
    {
        start.Focus();
        for (int step = 0; step < 200; step++)
        {
            if (target.Focused || target.ContainsFocus) return true;
            Control focused = Descendants(form).FirstOrDefault(control => control.Focused);
            if (!form.SelectNextControl(focused, true, true, true, true)) return false;
        }
        return false;
    }
    private static System.Collections.Generic.IEnumerable<Control> Descendants(Control root)
    {
        foreach (Control child in root.Controls)
        { yield return child; foreach (Control nested in Descendants(child)) yield return nested; }
    }

    private static void Settle(Control form)
    { for (int pass = 0; pass < 3; pass++) { form.PerformLayout(); Application.DoEvents(); } }

    private static bool IsWithin(Control child, Control ancestor)
    { for (Control current = child; current != null; current = current.Parent) if (current == ancestor) return true; return false; }
    private static Rectangle In(Control parent, Control child)
    { return new Rectangle(parent.PointToClient(child.PointToScreen(Point.Empty)), child.Size); }
    private static string WorkspaceGeometry(GraphicalUserInterface form)
    {
        var score = NeonUiTestRoutes3180.Named<Panel>(form, "NeonScore3180");
        var library = NeonUiTestRoutes3180.Named<Panel>(form, "NeonLibrary3180");
        var playlist = Field<ListBox>(form, "PlaylistSongsListBox");
        return "; score=" + score.Bounds + ", scoreClient=" + score.ClientSize + ", scroll=" + score.AutoScrollPosition
            + ", library=" + library.Bounds + ", libraryClient=" + library.ClientSize + ", libraryVisible=" + library.Visible
            + ", list=" + playlist.Bounds + ", listClient=" + playlist.ClientSize + ", itemHeight=" + playlist.ItemHeight;
    }
    private static T Find<T>(Control root, string name) where T : Control
    { return root.Controls.Find(name, true).OfType<T>().Single(); }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static object Call(object target, string name)
    { return target.GetType().GetMethod(name, Private).Invoke(target, null); }
}
