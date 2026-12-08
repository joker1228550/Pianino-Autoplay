using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Called by the native Windows visible-layout harness after setting each window
// size, Windows DPI/text scale and density. No network or playback is started.
internal static class SettingsSheets3122GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void CheckHiddenSectionResize31710(GraphicalUserInterface form, Action<bool, string> check, string output,
        int percent = 110, bool compact = false)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        TabPage previousTab = tabs.SelectedTab;
        var current = Field<object>(form, "currentSettingsSection311");
        string previousSection = current == null ? "interface"
            : (string)current.GetType().GetField("Id", Private).GetValue(current);
        Size previousSize = form.ClientSize;
        int previousScale = StudioTheme.TextScalePercent;
        bool previousCompact = StudioTheme.Compact;
        try
        {
            foreach (string section in new[] { "interface", "execution", "preview", "library", "updates", "storage", "connections" })
            {
                StudioTheme.SetTextScale(100); StudioTheme.Compact = false; StudioTheme.Apply(form);
                form.ClientSize = new Size(1720, 900); Call(form, "ApplyStudioDensity39");
                tabs.SelectedTab = Field<TabPage>(form, "SettingsTabPage");
                Call(form, "SelectSettingsSection311", section); form.PerformLayout(); Application.DoEvents();
                var content = Field<Panel>(form, "settingsBody311").Controls.OfType<FlowLayoutPanel>()
                    .Single(control => control.Name == "SettingsSection_" + section);
                int wideWidth = content.ClientSize.Width;
                // Density-only changes have no FontChanged fallback. Suspend
                // the target's layout to exercise the same native docking edge;
                // its real viewport must still constrain widths synchronously.
                if (compact) content.SuspendLayout();
                try
                {
                    tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
                    Call(form, "SelectSettingsSection311", section == "interface" ? "execution" : "interface");
                    StudioTheme.SetTextScale(percent); StudioTheme.Compact = compact; StudioTheme.Apply(form);
                    form.ClientSize = new Size(1008, 660); Call(form, "ApplyStudioDensity39");
                    form.PerformLayout(); Application.DoEvents();
                    tabs.SelectedTab = Field<TabPage>(form, "SettingsTabPage");
                    Call(form, "SelectSettingsSection311", section);
                    if (compact)
                        check(wideWidth > content.ClientSize.Width && content.Controls.Cast<Control>().All(row =>
                            row.Right <= content.ClientSize.Width && row.MaximumSize.Width <= content.ClientSize.Width),
                            "31710 hidden " + section + ": density-only resize constrains actual card widths before suspended layout resumes");
                }
                finally { if (compact) content.ResumeLayout(false); }
                form.PerformLayout(); Application.DoEvents();
                bool fits = !content.HorizontalScroll.Visible
                    && content.Controls.Cast<Control>().All(row => row.Right <= content.ClientSize.Width);
                check(wideWidth > content.ClientSize.Width && fits,
                    "31710 hidden " + section + ": 1720-to-1008 resize and 100-to-" + percent + "% "
                    + (compact ? "compact" : "comfortable") + " bound every card to its final viewport"
                    + (fits ? "" : "; client=" + content.ClientRectangle + "; rows="
                        + string.Join(";", content.Controls.Cast<Control>().Select(row => row.Name + "=" + row.Bounds))));
                check(content.AutoScroll && content.Controls.OfType<SettingsRow312>().All(row =>
                    row.Height >= row.GetPreferredSize(new Size(row.Width, 0)).Height
                    && row.Controls.Cast<Control>().Where(child => child.Height > 0).All(child => Within(child, row))),
                    "31710 hidden " + section + ": wrapped text/input retain their full card height and native vertical scrolling");
                if (!string.IsNullOrEmpty(output))
                {
                    Directory.CreateDirectory(output); form.Activate(); Application.DoEvents();
                    using (var image = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
                    {
                        using (var graphics = Graphics.FromImage(image))
                            graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
                        image.Save(Path.Combine(output, "settings-section31710-" + section + "-1008x660-text" + percent
                            + (compact ? "-compact" : "") + ".png"), ImageFormat.Png);
                    }
                }
            }
        }
        finally
        {
            StudioTheme.SetTextScale(previousScale); StudioTheme.Compact = previousCompact; StudioTheme.Apply(form);
            form.ClientSize = previousSize; Call(form, "ApplyStudioDensity39");
            Call(form, "SelectSettingsSection311", previousSection); tabs.SelectedTab = previousTab;
            form.PerformLayout(); Application.DoEvents();
        }
    }

    internal static void CheckCurrentLayout(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        TabPage beforeTab = tabs.SelectedTab;
        object beforeSection = Field<object>(form, "currentSettingsSection311");
        string beforeId = beforeSection == null ? "interface"
            : (string)beforeSection.GetType().GetField("Id", Private).GetValue(beforeSection);
        try
        {
            tabs.SelectedTab = Field<TabPage>(form, "SettingsTabPage");
            foreach (string sectionId in new[] { "interface", "execution", "preview", "library", "updates", "storage", "connections" })
            {
                Call(form, "SelectSettingsSection311", sectionId);
                Call(form, "ArrangeSettings311"); form.PerformLayout(); Application.DoEvents();
                var body = Field<Panel>(form, "settingsBody311");
                var content = body.Controls.OfType<FlowLayoutPanel>().Single(c => c.Name == "SettingsSection_" + sectionId);
                foreach (SettingsRow312 row in content.Controls.OfType<SettingsRow312>())
                {
                    row.PerformLayout();
                    Control[] children = row.Controls.Cast<Control>().Where(c => c.Height > 0).ToArray();
                    check(children.All(c => Within(c, row)), scenario + ": " + sectionId + " / " + row.Name + " text and input stay in their card");
                    bool overlaps = false;
                    for (int i = 0; i < children.Length; i++)
                        for (int j = i + 1; j < children.Length; j++)
                            overlaps |= children[i].Bounds.IntersectsWith(children[j].Bounds);
                    check(!overlaps, scenario + ": " + sectionId + " / " + row.Name + " label, input and help do not overlap");
                }
                bool fits = !content.HorizontalScroll.Visible && content.Controls.Cast<Control>().All(c => c.Right <= content.ClientSize.Width);
                if (!fits)
                {
                    WriteSettingsRawLayout31710(content, scenario, sectionId);
                    Console.WriteLine("SETTINGS_HORIZONTAL_CLIP scenario=" + scenario + " section=" + sectionId
                        + " client=" + content.ClientRectangle + " horizontal=" + content.HorizontalScroll.Visible
                        + " vertical=" + content.VerticalScroll.Visible + " display=" + content.DisplayRectangle
                        + " autoMinimum=" + content.AutoScrollMinSize + " position=" + content.AutoScrollPosition
                        + " children=" + string.Join(";", content.Controls.Cast<Control>().Select(c => c.Name + ":" + c.Bounds
                            + "/auto=" + c.AutoSize + "/max=" + c.MaximumSize + "/preferred=" + c.GetPreferredSize(new Size(c.Width, 0)))));
                }
                check(fits,
                    scenario + ": " + sectionId + " uses vertical scrolling without horizontal clipping");
            }
            var search = Field<TextBox>(form, "settingsSearch311");
            check(Within(search, search.Parent) && Within(search.Parent, Field<Panel>(form, "settingsHeader311")),
                scenario + ": settings search fits its header");
            var footer = Field<Panel>(form, "settingsFooter311");
            var actions = Field<FlowLayoutPanel>(form, "settingsFooterActions311");
            check(Within(actions, footer) && actions.Controls.Cast<Control>().All(c => Within(c, actions)),
                scenario + ": Apply, Cancel and Defaults receive the full wrapped footer height");

            tabs.SelectedTab = Field<TabPage>(form, "GenreTabPage");
            form.PerformLayout(); Application.DoEvents();
            var genre = Field<ComboBox>(form, "GenreComboBox");
            var load = Field<Button>(form, "LoadGenreButton");
            var more = Field<Button>(form, "LoadMoreGenreButton");
            check(Within(genre, genre.Parent) && Within(load, genre.Parent) && Within(more, genre.Parent)
                && !genre.Bounds.IntersectsWith(load.Bounds) && !load.Bounds.IntersectsWith(more.Bounds),
                scenario + ": sheet selector and both search actions fit without overlap");
            var cover = Field<PictureBox>(form, "SongCoverPictureBox");
            var card = (SheetMusicDetailCard311)cover.Parent.Parent;
            var open = Field<Button>(form, "LoadGenreSongButton");
            var append = Field<CheckBox>(form, "GenreAppendCheckBox");
            card.PerformLayout();
            check(Within(open, card) && Within(append, card) && !open.Bounds.IntersectsWith(append.Bounds)
                && !open.Bounds.IntersectsWith(cover.Parent.Bounds),
                scenario + ": sheet cover, action and append checkbox remain separate and inside the card");
            check(cover.Width == cover.Height && cover.SizeMode == PictureBoxSizeMode.Zoom,
                scenario + ": sheet cover remains square at the current scale");
            var artists = Field<ListBox>(form, "ArtistListBox");
            var songs = Field<ListBox>(form, "GenreSongListBox");
            float scale = StudioTheme.DpiScale(form);
            check(artists.Height >= (int)(80 * scale) && songs.Height >= (int)(80 * scale),
                scenario + ": sheet lists retain usable height before page scrolling starts");
        }
        finally
        {
            Call(form, "SelectSettingsSection311", beforeId);
            tabs.SelectedTab = beforeTab;
            form.PerformLayout(); Application.DoEvents();
        }
    }

    private static void WriteSettingsRawLayout31710(FlowLayoutPanel content, string scenario, string sectionId)
    {
        // Capture cached layout state before the existing preferred-size
        // diagnostic. These readers never request layout, measure or validate
        // a control value; unavailable framework internals remain explicit.
        Console.WriteLine("SETTINGS_RAW_LAYOUT scenario=" + scenario + " section=" + sectionId
            + " layoutBounds=" + ReadSettingsLayoutCache31710(content, "GetLayoutBounds")
            + " suspend=" + ReadSettingsRawField31710(content, "layoutSuspendCount", "_layoutSuspendCount", "<LayoutSuspendCount>k__BackingField")
            + " visible=" + content.Visible
            + " flags=" + string.Join(",", new[] { "arranging", "constraining", "settlePending", "settleQueued" }
                .Select(name => name + "=" + ReadSettingsRawField31710(content, name)))
            + " children=" + string.Join(";", content.Controls.Cast<Control>().Select(child => child.Name
                + ":bounds=" + child.Bounds + "/specified=" + ReadSettingsLayoutCache31710(child, "GetSpecifiedBounds")
                + "/suspend=" + ReadSettingsRawField31710(child, "layoutSuspendCount", "_layoutSuspendCount", "<LayoutSuspendCount>k__BackingField")
                + "/visible=" + child.Visible + "/arranging=" + ReadSettingsRawField31710(child, "arranging"))));
    }

    private static string ReadSettingsLayoutCache31710(Control control, string name)
    {
        try
        {
            Type common = typeof(Control).Assembly.GetType("System.Windows.Forms.Layout.CommonProperties", false);
            MethodInfo method = common == null ? null : common.GetMethods(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)
                .SingleOrDefault(candidate => candidate.Name == name && candidate.GetParameters().Length == 1);
            if (method == null) return "unavailable";
            object value = method.Invoke(null, new object[] { control });
            return value == null ? "null" : value.ToString();
        }
        catch (Exception error) { return "unavailable:" + error.GetType().Name; }
    }

    private static string ReadSettingsRawField31710(object target, params string[] names)
    {
        try
        {
            for (Type type = target.GetType(); type != null; type = type.BaseType)
                foreach (string name in names)
                {
                    FieldInfo field = type.GetField(name, Private | BindingFlags.Public | BindingFlags.DeclaredOnly);
                    if (field == null) continue;
                    object value = field.GetValue(target);
                    return value == null ? "null" : value.ToString();
                }
            return "unavailable";
        }
        catch (Exception error) { return "unavailable:" + error.GetType().Name; }
    }

    private static bool Within(Control child, Control parent)
    { return child.Left >= 0 && child.Top >= 0 && child.Right <= parent.ClientSize.Width && child.Bottom <= parent.ClientSize.Height; }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static object Call(object target, string name, params object[] args)
    { return target.GetType().GetMethod(name, Private).Invoke(target, args); }
}
