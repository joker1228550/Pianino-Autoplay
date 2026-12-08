using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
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
            bool everyCaptionAccepted = true;
            for (int tick = 0; tick < 1000; tick++)
            {
                string clock = (tick / 60) + ":" + (tick % 60).ToString("D2") + " / 1:12:34";
                string status = tick % 2 == 0 ? "Играет композиция" : "Играет композиция с длинным названием, которое занимает сохранённую строку состояния";
                string position = "Ноты · позиция " + tick;
                labels[0].Text = clock; labels[1].Text = status; labels[2].Text = position;
                root.PerformLayout();
                foreach (StudioActionRow3122 row in controls.OfType<StudioActionRow3122>()) row.PerformLayout();
                // This fixture owns synthetic captions, not the playback model.
                // A later message-pump turn can legitimately project the model
                // back into these same labels. Check every authored transition
                // after its actual layout; still account for all pump-triggered
                // geometry and font changes below.
                bool accepted = labels.All(label => NeonUiTestRoutes3180.FullyVisible(label))
                    && labels[0].Text == clock && labels[1].Text == status && labels[2].Text == position;
                if (!accepted && everyCaptionAccepted)
                    Console.WriteLine("STUDIO_CAPTION_LAYOUT scenario=" + scenario + " tick=" + tick
                        + " controls=" + string.Join(";", labels.Select(label => label.Name + "=" + label.Text
                            + " bounds=" + label.Bounds + " fully_visible=" + NeonUiTestRoutes3180.FullyVisible(label))));
                everyCaptionAccepted &= accepted;
                if (tick % 100 == 0) Application.DoEvents();
            }
            Application.DoEvents();
            if (geometryChanges.Count > 0)
                Console.WriteLine("STUDIO_LAYOUT_CHANGES scenario=" + scenario + " events=" + geometryEvents
                    + " controls=" + string.Join(";", geometryChanges.OrderByDescending(pair => pair.Value).Take(20)
                        .Select(pair => pair.Key.Name + "/" + pair.Key.GetType().Name + ":" + pair.Value
                            + " before=" + bounds[Array.IndexOf(controls, pair.Key)] + " after=" + pair.Key.Bounds)));
            check(everyCaptionAccepted,
                scenario + ": all 1000 changing production clock/status captions are accepted and fully visible after their actual layout");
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

    internal static void CheckNotationFonts(Action<bool, string> check, string output)
    {
        int originalScale = StudioTheme.TextScalePercent;
        try
        {
            foreach (int scale in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(scale);
                using (var form = new Form { Text = "Controlled notation font fixture", ClientSize = new Size(800, 480),
                    AutoScaleMode = AutoScaleMode.Dpi, ShowInTaskbar = false,
                    StartPosition = FormStartPosition.Manual, Location = new Point(80, 80) })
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
                        check(events == 0 && Equals(button.Font, StudioTheme.ButtonFont) && Equals(brand.Font, StudioTheme.BrandFont),
                            prefix + ": repeated unchanged theme application emits no Body/Note/Primary/Brand font transitions");
                        bool nativeFonts = true, highlights = true, pages = true;
                        int[] targets = { 0, 1, view.PageCount - 1, 2, 0 };
                        view.Select(5, 2);
                        NativeCharacterFont3180 nativeBaseline = ReadNativeCharacterFont3180(native);
                        foreach (int target in targets)
                        {
                            view.ShowPage(target); Application.DoEvents();
                            int start = view.RenderedPageStart;
                            view.Select(start + 5, 2); view.SelectionColor = StudioTheme.Accent;
                            using (Font selected = native.SelectionFont)
                            {
                                NativeCharacterFont3180 selection = ReadNativeCharacterFont3180(native);
                                string realizedFace = "";
                                bool same = Equals(native.Font, StudioTheme.NoteFont)
                                    && SameNativeCharacterFont3180(selection, nativeBaseline)
                                    && SameRasterFont(native, selection, StudioTheme.NoteFont, out realizedFace);
                                if (!same) Console.WriteLine("NATIVE_NOTATION_FONT scale=" + scale + " page=" + target + " events=" + events
                                    + " expected=" + DescribeFont(StudioTheme.NoteFont) + " native=" + DescribeFont(native.Font)
                                    + " managedSelection=" + DescribeFont(selected) + " nativeSelection=" + selection.FaceName
                                    + "/twips=" + selection.HeightTwips + "/mask=" + selection.Mask.ToString("X8")
                                    + "/gdiFace=" + realizedFace);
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
                        view.Select(5, 2);
                        bool acceptsExpected = false, injectedFallback = false, rejectsFallback = false;
                        NativeCharacterFont3180 probeExpected = default(NativeCharacterFont3180);
                        NativeCharacterFont3180 probeFallback = default(NativeCharacterFont3180);
                        // Exercise the oracle against a real native selection,
                        // without injecting a test-only font mutation into the
                        // production editor whose stable rendering we measure.
                        using (var probe = new RichTextBox { Font = StudioTheme.NoteFont, Text = "[tI]",
                            Bounds = new Rectangle(8, Math.Max(0, form.ClientSize.Height - 72), 140, 28), TabStop = false })
                        {
                            form.Controls.Add(probe);
                            IntPtr probeHandle = probe.Handle;
                            probe.SelectAll();
                            probeExpected = ReadNativeCharacterFont3180(probe);
                            string ignored;
                            acceptsExpected = probeHandle != IntPtr.Zero && probe.DeviceDpi == native.DeviceDpi
                                && (probeExpected.Mask & 0xB800000F) == 0xB800000F
                                && SameRasterFont(probe, probeExpected, StudioTheme.NoteFont, out ignored);
                            probe.SelectionFont = SystemFonts.DefaultFont;
                            probeFallback = ReadNativeCharacterFont3180(probe);
                            injectedFallback = (probeFallback.Mask & 0x20000000) != 0
                                && string.Equals(probeFallback.FaceName, SystemFonts.DefaultFont.Name, StringComparison.OrdinalIgnoreCase)
                                && !string.Equals(probeFallback.FaceName, probeExpected.FaceName, StringComparison.OrdinalIgnoreCase);
                            rejectsFallback = !SameRasterFont(probe, probeFallback, StudioTheme.NoteFont, out ignored);
                        }
                        Application.DoEvents();
                        NativeCharacterFont3180 unchanged = ReadNativeCharacterFont3180(native);
                        bool editorUnchanged = SameNativeCharacterFont3180(unchanged, nativeBaseline)
                            && view.Text == source.ToString() && events == 0;
                        if (!acceptsExpected || !injectedFallback || !rejectsFallback || !editorUnchanged)
                            Console.WriteLine("NATIVE_NOTATION_ORACLE scale=" + scale + " acceptsExpected=" + acceptsExpected
                                + " injectedFallback=" + injectedFallback + " rejectsFallback=" + rejectsFallback
                                + " editorUnchanged=" + editorUnchanged + " events=" + events
                                + " expectedProbe=" + DescribeNativeFont3180(probeExpected)
                                + " fallbackProbe=" + DescribeNativeFont3180(probeFallback)
                                + " baseline=" + DescribeNativeFont3180(nativeBaseline) + " current=" + DescribeNativeFont3180(unchanged));
                        check(acceptsExpected && injectedFallback && rejectsFallback && editorUnchanged,
                            prefix + ": native font oracle accepts the embedded face and rejects an actual fallback selection while the production editor's exact font, text and zero events stay unchanged");
                        if (!string.IsNullOrWhiteSpace(output))
                        {
                            form.Activate(); form.Refresh(); Application.DoEvents();
                            bool ownedVisible = Form.ActiveForm == form && Screen.FromControl(form).Bounds.Contains(form.Bounds);
                            check(ownedVisible, prefix + ": the native notation capture uses the active fully onscreen fixture window");
                            if (ownedVisible)
                            {
                                System.IO.Directory.CreateDirectory(output);
                                using (var bitmap = new Bitmap(form.Width, form.Height))
                                {
                                    using (var graphics = Graphics.FromImage(bitmap))
                                        graphics.CopyFromScreen(form.Location, Point.Empty, form.Size);
                                    bitmap.Save(System.IO.Path.Combine(output, "notation-font3180-text" + scale + ".png"),
                                        System.Drawing.Imaging.ImageFormat.Png);
                                }
                            }
                        }
                    }
                    finally { foreach (Control control in controls) control.FontChanged -= changed; }
                    form.Close();
                }
            }
        }
        finally { StudioTheme.SetTextScale(originalScale); }
    }

    [StructLayout(LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
    private struct NativeCharacterFont3180
    {
        internal uint Size, Mask, Effects;
        internal int HeightTwips, OffsetTwips;
        internal uint Color;
        internal byte CharSet, PitchAndFamily;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] internal string FaceName;
    }

    [DllImport("user32.dll", EntryPoint = "SendMessageW", ExactSpelling = true)]
    private static extern IntPtr CharacterFormatMessage3180(IntPtr window, int message, IntPtr selection, ref NativeCharacterFont3180 format);
    [DllImport("gdi32.dll", EntryPoint = "GetTextFaceW", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int GetTextFace3180(IntPtr dc, int capacity, StringBuilder name);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern IntPtr SelectObject(IntPtr dc, IntPtr value);
    [DllImport("gdi32.dll", ExactSpelling = true)]
    private static extern bool DeleteObject(IntPtr value);

    private static NativeCharacterFont3180 ReadNativeCharacterFont3180(RichTextBox control)
    {
        var format = new NativeCharacterFont3180 { Size = (uint)Marshal.SizeOf(typeof(NativeCharacterFont3180)) };
        CharacterFormatMessage3180(control.Handle, 0x043A /* EM_GETCHARFORMAT */, new IntPtr(1) /* SCF_SELECTION */, ref format);
        return format;
    }

    private static bool SameNativeCharacterFont3180(NativeCharacterFont3180 actual, NativeCharacterFont3180 baseline)
    {
        const uint fontMask = 0xB800000F; // CFM_FACE | CFM_SIZE | CFM_CHARSET | CFM_OFFSET | four font styles.
        return (actual.Mask & fontMask) == fontMask && (baseline.Mask & fontMask) == fontMask
            && string.Equals(actual.FaceName, baseline.FaceName, StringComparison.Ordinal)
            && actual.HeightTwips == baseline.HeightTwips && actual.OffsetTwips == baseline.OffsetTwips
            && actual.CharSet == baseline.CharSet && actual.PitchAndFamily == baseline.PitchAndFamily
            && (actual.Effects & 15) == (baseline.Effects & 15);
    }

    private static bool SameRasterFont(Control control, NativeCharacterFont3180 actual, Font expected, out string realizedFace)
    {
        // EM_GETCHARFORMAT reads the real RichEdit selection, including a mixed-
        // selection mask. The managed SelectionFont getter can reconstruct a
        // process-private face by name without its PrivateFontCollection and
        // report a fallback Font; OriginalFontName is not proof of native glyphs.
        // Verify both native formatting and GDI's physically mapped face instead.
        // https://learn.microsoft.com/windows/win32/controls/em-getcharformat
        // https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-addfontmemresourceex
        // https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-gettextfacew
        realizedFace = "";
        FontStyle style = FontStyle.Regular;
        if ((actual.Effects & 1) != 0) style |= FontStyle.Bold;
        if ((actual.Effects & 2) != 0) style |= FontStyle.Italic;
        if ((actual.Effects & 4) != 0) style |= FontStyle.Underline;
        if ((actual.Effects & 8) != 0) style |= FontStyle.Strikeout;
        if (!string.Equals(actual.FaceName, expected.Name, StringComparison.OrdinalIgnoreCase)
            || actual.HeightTwips <= 0 || actual.CharSet != expected.GdiCharSet || style != expected.Style
            || Math.Round(actual.HeightTwips * control.DeviceDpi / 1440.0)
                != Math.Round(expected.SizeInPoints * control.DeviceDpi / 72.0)) return false;
        using (var mapped = new Font(expected.FontFamily, actual.HeightTwips / 20f, style, GraphicsUnit.Point,
            actual.CharSet, expected.GdiVerticalFont))
        using (var graphics = control.CreateGraphics())
        {
            IntPtr dc = graphics.GetHdc(), font = IntPtr.Zero, previous = IntPtr.Zero;
            try
            {
                font = mapped.ToHfont(); previous = SelectObject(dc, font);
                if (previous == IntPtr.Zero || previous == new IntPtr(-1)) return false;
                var face = new StringBuilder(128);
                if (GetTextFace3180(dc, face.Capacity, face) <= 0) return false;
                realizedFace = face.ToString();
                return string.Equals(realizedFace, expected.Name, StringComparison.OrdinalIgnoreCase);
            }
            finally
            {
                if (previous != IntPtr.Zero && previous != new IntPtr(-1)) SelectObject(dc, previous);
                if (font != IntPtr.Zero) DeleteObject(font);
                graphics.ReleaseHdc(dc);
            }
        }
    }

    private static string DescribeFont(Font font)
    {
        return font == null ? "null" : font.Name + "/original=" + font.OriginalFontName + "/size=" + font.SizeInPoints
            + "/unit=" + font.Unit + "/style=" + font.Style + "/charset=" + font.GdiCharSet
            + "/vertical=" + font.GdiVerticalFont + "/height=" + font.Height;
    }

    private static string DescribeNativeFont3180(NativeCharacterFont3180 font)
    {
        return font.FaceName + "/mask=" + font.Mask.ToString("X8") + "/twips=" + font.HeightTwips
            + "/offset=" + font.OffsetTwips + "/charset=" + font.CharSet + "/pitch=" + font.PitchAndFamily
            + "/effects=" + font.Effects.ToString("X8");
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
