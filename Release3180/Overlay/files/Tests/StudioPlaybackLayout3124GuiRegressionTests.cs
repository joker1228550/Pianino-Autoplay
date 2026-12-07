using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Native geometry/font fixtures, not live playback. The shared entry point
// rejects non-Windows/Mono/non-STA before creating any Form or Font instance.
internal static class StudioPlaybackLayout3124GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static int Run(string[] args)
    { return VisibleLayout3122GuiRegressionTests.RunStudioStability3124(args); }

    internal static void CheckCurrentLayout(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var timers = new[] { Field<Timer>(form, "diagnosticTimer"), Field<Timer>(form, "studioStateTimer") };
        bool[] enabled = timers.Select(timer => timer.Enabled).ToArray();
        foreach (Timer timer in timers) timer.Stop();
        var root = NeonUiTestRoutes3180.Named<Control>(form, "NeonStudioShell3180");
        var score = NeonUiTestRoutes3180.Named<ScrollableControl>(form, "NeonScore3180");
        var library = NeonUiTestRoutes3180.Named<Control>(form, "NeonLibrary3180");
        var labels = new[] { NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180"),
            NeonUiTestRoutes3180.Named<Label>(form, "NeonVolumeLabel3180"),
            NeonUiTestRoutes3180.Named<Label>(form, "NeonFooter3180") };
        string[] originalText = labels.Select(label => label.Text).ToArray();
        Control[] controls = null;
        int geometryEvents = 0, fontEvents = 0;
        var geometryChanges = new Dictionary<Control, int>();
        EventHandler geometry = (sender, args) =>
        {
            geometryEvents++; var control = (Control)sender; int count;
            geometryChanges.TryGetValue(control, out count); geometryChanges[control] = count + 1;
        };
        EventHandler font = (sender, args) => fontEvents++;
        try
        {
            labels[0].Text = "0:00 / 1:12:34";
            labels[1].Text = "Играет композиция";
            labels[2].Text = "Ноты · позиция 0";
            for (int pass = 0; pass < 5; pass++) { form.PerformLayout(); root.PerformLayout(); Application.DoEvents(); }
            controls = Descendants(root).Where(control => control.Visible).ToArray();
            Rectangle[] bounds = controls.Select(control => control.Bounds).ToArray();
            Font[] fonts = controls.Select(control => control.Font).ToArray();
            Point scroll = score.AutoScrollPosition;
            Rectangle libraryBounds = library.Bounds; Control libraryParent = library.Parent;
            foreach (Control control in controls)
            { control.LocationChanged += geometry; control.SizeChanged += geometry; control.FontChanged += font; }
            for (int tick = 0; tick < 1000; tick++)
            {
                labels[0].Text = (tick / 60) + ":" + (tick % 60).ToString("D2") + " / 1:12:34";
                labels[1].Text = tick % 2 == 0 ? "Играет композиция" : "Играет композиция с длинным названием, которое занимает сохранённую строку состояния";
                labels[2].Text = "Ноты · позиция " + tick;
                root.PerformLayout();
                foreach (StudioActionRow3122 row in controls.OfType<StudioActionRow3122>()) row.PerformLayout();
                if (tick % 100 == 0) Application.DoEvents();
            }
            Application.DoEvents();
            if (geometryChanges.Count > 0)
                Console.WriteLine("STUDIO_LAYOUT_CHANGES scenario=" + scenario + " events=" + geometryEvents
                    + " controls=" + string.Join(";", geometryChanges.OrderByDescending(pair => pair.Value).Take(20)
                        .Select(pair => pair.Key.Name + "/" + pair.Key.GetType().Name + ":" + pair.Value
                            + " before=" + bounds[Array.IndexOf(controls, pair.Key)] + " after=" + pair.Key.Bounds)));
            check(labels.All(label => NeonUiTestRoutes3180.FullyVisible(label))
                && labels[0].Text.Contains("16:39") && labels[2].Text.EndsWith("999", StringComparison.Ordinal),
                scenario + ": the visible production clock and status updates remain active throughout 1000 refreshes");
            check(Descendants(root).Where(control => control.Visible).SequenceEqual(controls),
                scenario + ": 1000 status updates preserve the exact visible production control instances and hierarchy");
            check(geometryEvents == 0 && controls.Select((control, index) => control.Bounds == bounds[index]).All(value => value),
                scenario + ": settled controls emit no location/size events and retain every rectangle during status refresh");
            check(fontEvents == 0 && controls.Select((control, index) => Equals(control.Font, fonts[index])).All(value => value),
                scenario + ": status refresh and unchanged action-row layout emit no font changes");
            check(library.Bounds == libraryBounds && ReferenceEquals(library.Parent, libraryParent)
                && score.AutoScrollPosition == scroll,
                scenario + ": status updates preserve the shared library owner/rectangle and the user's actual score scroll position");
            foreach (Control control in controls)
            { control.LocationChanged -= geometry; control.SizeChanged -= geometry; control.FontChanged -= font; }
            CheckChangedActionMetrics(form, check, scenario);
            CheckMeasuredProse(form, check, scenario);
        }
        finally
        {
            if (controls != null) foreach (Control control in controls)
            { control.LocationChanged -= geometry; control.SizeChanged -= geometry; control.FontChanged -= font; }
            for (int index = 0; index < labels.Length; index++) labels[index].Text = originalText[index];
            for (int index = 0; index < timers.Length; index++) if (enabled[index]) timers[index].Start();
        }
    }

    private static void CheckChangedActionMetrics(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        // Main playback now uses a fixed global transport. Exercise the retained
        // wrapping-row measurement engine on its real visible Import action,
        // preserving the original dynamic font/caption invalidation contract.
        var tabs = Field<TabControl>(form, "tabControl1"); TabPage previous = tabs.SelectedTab;
        var page = Field<TabPage>(form, "VirtualPianoTabPage");
        tabs.SelectedTab = page; Application.DoEvents();
        var root = (TableLayoutPanel)Field<Label>(form, "VPStatusLabel").Parent;
        var button = Field<Button>(form, "VPPasteLoadButton");
        var row = (StudioActionRow3122)button.Parent;
        var state = Field<Dictionary<TabPage, StudioLayoutPass3124>>(form, "boundedPageStates3124")[page];
        string text = button.Text; Font originalFont = button.Font;
        Settle(form, root);
        int initialHeight = row.Height, completed = state.CompletedPasses;
        using (var larger = new Font(originalFont.FontFamily, originalFont.SizeInPoints + 8, originalFont.Style))
        {
            try
            {
                button.Text = "Импортировать выбранную композицию с сохранённой позиции и показать подробности исполнения";
                button.Font = larger;
                Application.DoEvents();
                CatalogUi3180Fixture.Reach(button);
                check(button.Visible && row.Height > initialHeight && state.CompletedPasses > completed,
                    scenario + ": a changed caption/font in a visible settled action row grows its row and invalidates the actual bounded page");
                check(row.Height >= row.GetPreferredSize(new Size(row.Width, 0)).Height
                    && row.Controls.Cast<Control>().All(control => row.ClientRectangle.Contains(control.Bounds)),
                    scenario + ": the changed action row wraps inside its available width and has enough height");
                Settle(form, root);
                int events = 0; EventHandler changed = (sender, args) => events++;
                Control[] items = row.Controls.Cast<Control>().ToArray();
                foreach (Control item in items) { item.LocationChanged += changed; item.SizeChanged += changed; }
                try { for (int repeat = 0; repeat < 1000; repeat++) row.PerformLayout(); }
                finally { foreach (Control item in items) { item.LocationChanged -= changed; item.SizeChanged -= changed; } }
                check(events == 0, scenario + ": 1000 unchanged refreshes of the wrapped action row cause no intermediate bounds changes");
            }
            finally { button.Text = text; button.Font = originalFont; Settle(form, root); tabs.SelectedTab = previous; Application.DoEvents(); }
        }
    }

    private static void CheckMeasuredProse(GraphicalUserInterface form, Action<bool, string> check, string scenario)
    {
        var tabs = Field<TabControl>(form, "tabControl1"); TabPage previous = tabs.SelectedTab;
        var page = Field<TabPage>(form, "VirtualPianoTabPage");
        var label = Field<Label>(form, "VPStatusLabel"); string original = label.Text;
        try
        {
            tabs.SelectedTab = page; Application.DoEvents();
            var root = (TableLayoutPanel)label.Parent;
            Settle(form, root); int before = label.Height;
            label.Text = string.Join(" ", Enumerable.Repeat("Подробное сообщение импорта: выберите файл и проверьте дорожки композиции.", 35));
            Application.DoEvents();
            int expected = TextRenderer.MeasureText(label.Text, label.Font,
                new Size(Math.Max(1, label.Width), int.MaxValue), TextFormatFlags.WordBreak).Height;
            check(label.Height > before && label.Height >= expected && !page.HorizontalScroll.Visible,
                scenario + ": explicitly measured long import status expands vertically without clipping or horizontal scrolling");
        }
        finally { label.Text = original; tabs.SelectedTab = previous; Application.DoEvents(); }
    }

    internal static void CheckNotationFonts(Action<bool, string> check)
    {
        int originalScale = StudioTheme.TextScalePercent;
        try
        {
            foreach (int scale in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(scale);
                using (var form = new Form { Text = "Controlled notation font fixture", ClientSize = new Size(800, 480),
                    AutoScaleMode = AutoScaleMode.Dpi, ShowInTaskbar = false })
                using (var view = new NotationEditor { Dock = DockStyle.Fill, ReadOnly = true })
                {
                    var brand = new Label { Text = "PIANINO", Dock = DockStyle.Top, Height = 40 };
                    StudioTheme.Brand(brand);
                    var button = new StudioButton { Text = "Прослушать", Dock = DockStyle.Bottom, Height = 44 };
                    StudioTheme.Primary(button);
                    form.Controls.Add(view); form.Controls.Add(brand); form.Controls.Add(button);
                    StudioTheme.Apply(form); form.Show(); Application.DoEvents();
                    var native = Field<RichTextBox>(view, "editor");
                    var source = new StringBuilder();
                    for (int line = 0; line < 1200; line++) source.Append(line.ToString("D4")).Append(" [tI] asdf QWER 12345\r\n");
                    view.Text = source.ToString(); Application.DoEvents();
                    string prefix = "native notation text" + scale;
                    check(view.PageCount >= 3 && Equals(view.Font, StudioTheme.NoteFont) && Equals(native.Font, StudioTheme.NoteFont),
                        prefix + ": wrapper and actual RichTextBox receive the same final note font on a multipage document");
                    var controls = Descendants(form).ToArray(); int events = 0;
                    EventHandler changed = (sender, args) => events++;
                    foreach (Control control in controls) control.FontChanged += changed;
                    try
                    {
                        for (int repeat = 0; repeat < 20; repeat++) StudioTheme.Apply(form);
                        Application.DoEvents();
                        check(events == 0 && Equals(button.Font, StudioTheme.StrongFont) && Equals(brand.Font, StudioTheme.BrandFont),
                            prefix + ": repeated unchanged theme application emits no Body/Note/Primary/Brand font transitions");
                        bool nativeFonts = true, highlights = true, pages = true;
                        int[] targets = { 0, 1, view.PageCount - 1, 2, 0 };
                        view.Select(5, 2);
                        using (Font nativeBaseline = native.SelectionFont)
                        foreach (int target in targets)
                        {
                            view.ShowPage(target); Application.DoEvents();
                            int start = view.RenderedPageStart;
                            view.Select(start + 5, 2); view.SelectionColor = StudioTheme.Accent;
                            using (Font selected = native.SelectionFont)
                            {
                                bool same = Equals(native.Font, StudioTheme.NoteFont) && Equals(selected, nativeBaseline)
                                    && SameRasterFont(native, selected, StudioTheme.NoteFont);
                                if (!same) Console.WriteLine("NATIVE_NOTATION_FONT scale=" + scale + " page=" + target + " events=" + events
                                    + " expected=" + DescribeFont(StudioTheme.NoteFont) + " native=" + DescribeFont(native.Font)
                                    + " selection=" + DescribeFont(selected));
                                nativeFonts &= same;
                            }
                            highlights &= native.SelectionColor.ToArgb() == StudioTheme.Accent.ToArgb();
                            pages &= view.CurrentPage == target && native.TextLength <= 4096
                                && view.RecoverRenderedPageText() == view.Text.Substring(start, view.RenderedPageLength);
                            view.SelectionColor = view.ForeColor; view.Select(start + 7, 0);
                        }
                        check(nativeFonts && events == 0,
                            prefix + ": native text and selected note glyphs keep the note font across page transitions and highlight updates");
                        check(highlights && pages && view.Text == source.ToString(),
                            prefix + ": actual native highlights and bounded pages update while the complete source text remains intact");
                    }
                    finally { foreach (Control control in controls) control.FontChanged -= changed; }
                    form.Close();
                }
            }
        }
        finally { StudioTheme.SetTextScale(originalScale); }
    }

    private static bool SameRasterFont(Control control, Font actual, Font expected)
    {
        // RichEdit reports the realized whole-pixel GDI size: at 96 DPI an
        // 11 pt request is reported as 11.25 pt (15 px), with unchanged glyph
        // height. Compare its raster size and require exact native-font
        // stability across all pages, rather than equating unlike point values.
        return actual != null && actual.Name == expected.Name && actual.Style == expected.Style
            && actual.GdiCharSet == expected.GdiCharSet && actual.GdiVerticalFont == expected.GdiVerticalFont
            && actual.Height == expected.Height
            && Math.Round(actual.SizeInPoints * control.DeviceDpi / 72.0)
                == Math.Round(expected.SizeInPoints * control.DeviceDpi / 72.0);
    }

    private static string DescribeFont(Font font)
    {
        return font == null ? "null" : font.Name + "/original=" + font.OriginalFontName + "/size=" + font.SizeInPoints
            + "/unit=" + font.Unit + "/style=" + font.Style + "/charset=" + font.GdiCharSet
            + "/vertical=" + font.GdiVerticalFont + "/height=" + font.Height;
    }

    private static void Settle(Form form, TableLayoutPanel root)
    {
        for (int pass = 0; pass < 5; pass++)
        {
            root.PerformLayout();
            foreach (StudioActionRow3122 row in Descendants(root).OfType<StudioActionRow3122>()) row.PerformLayout();
            form.PerformLayout(); Application.DoEvents();
        }
    }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control descendant in Descendants(child)) yield return descendant; } }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, Private).GetValue(target); }
}
