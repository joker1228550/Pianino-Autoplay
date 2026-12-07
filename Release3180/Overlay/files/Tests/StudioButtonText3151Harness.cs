using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Visible/painted-caption regression, deliberately independent of FitsCaption.
// R2 captions use the actual embedded font and production OnPaint. The frozen
// 3.15.0 rectangle fallback remains for historical diagnostics; current native
// routes and gradient subtraction exercise the production 3.18 interface.
internal static class StudioButtonText3151Harness
{
    private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
    private static readonly MethodInfo LayoutMethod = typeof(StudioButton).GetMethod("GetContentLayout3151", Instance);
    private static readonly MethodInfo NavigationLayoutMethod = typeof(StudioNavigationButton).GetMethod("GetContentLayout3151", Instance);
    private static readonly PropertyInfo WrapProperty = typeof(StudioButton).GetProperty("WrapCaption", Instance);
    private static readonly List<object> records = new List<object>();
    private static readonly List<object> checks = new List<object>();
    private static readonly List<string> failures = new List<string>();
    private static readonly List<string> screenshots = new List<string>();
    private static readonly List<OnlineSequencerWebClient> retiredClients = new List<OnlineSequencerWebClient>();
    private static readonly List<NoNetwork> networks = new List<NoNetwork>();
    private static string output, profile;
    private static int inputAttempts, audioAttempts, delegatedNetworkAttempts;
    private static float observedDpi;

    private sealed class NoInput : IKeyboardSink
    {
        public void KeyDown(VirtualKeyCode key) { inputAttempts++; throw new InvalidOperationException("Caption tests cannot inject keys."); }
        public void KeyUp(VirtualKeyCode key) { inputAttempts++; }
    }
    private sealed class NoNetwork : HttpMessageHandler
    {
        internal int Calls;
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
        { Calls++; throw new InvalidOperationException("Caption tests cannot access the network."); }
    }
    private sealed class Layout
    {
        internal Rectangle Content, Text, Icon;
        internal TextFormatFlags Flags;
        internal bool DeclaredFit;
    }
    private sealed class Inspection
    {
        internal bool Fits, FlagsConsistent, PixelsPreserved, RectanglesValid;
        internal int ActualInk, ReferenceInk;
        internal Rectangle ActualInkBounds, ReferenceInkBounds;
        internal Size Measured;
        internal Layout Layout;
        internal Bitmap Painted;
        internal Bitmap Reference;
        internal bool Pass { get { return Fits && FlagsConsistent && PixelsPreserved && RectanglesValid; } }
    }

#if STUDIO_BUTTON_TEXT_STANDALONE
    [STAThread]
    private static int Main(string[] args) { return Run(args); }
#endif
    internal static int Run(string[] args)
    {
        if (args.Length < 1 || args.Length > 2 || (args.Length == 2 && args[1] != "--matrix-only" && args[1] != "--app-only"))
            throw new ArgumentException("Use --button-text3151 <new-output-directory> [--matrix-only|--app-only].");
        output = Path.GetFullPath(args[0]); Directory.CreateDirectory(output);
        SetupProfile();
        NativeGuiTestHost3170.Initialize();
        NativeGuiTestHost3170.CatchUiExceptions();
        NativeGuiTestHost3170.ThreadException += (s, e) => Check(false, "UI thread exception: " + e.Exception);
        Autoplayer.KeyboardSink = new NoInput();
        try
        {
            if (!args.Contains("--app-only")) CheckPaintMatrix();
            if (!args.Contains("--matrix-only")) CheckApplication();
            Check(inputAttempts == 0 && audioAttempts == 0 && networks.Sum(n => n.Calls) == 0 && delegatedNetworkAttempts == 0 && !Autoplayer.IsPlaying,
                "Caption matrix and application navigation make no keyboard, audio or live-network attempts");
        }
        catch (Exception error)
        {
            if (error is TargetInvocationException && error.InnerException != null) error = error.InnerException;
            Check(false, "Harness exception: " + error);
        }
        finally { foreach (var client in retiredClients) client.Dispose(); }
        var app = typeof(GraphicalUserInterface).Assembly;
        var report = new {
            Schema = "pianino-button-text3151-v1", ApplicationVersion = app.GetName().Version.ToString(), ApplicationSha256 = Hash(app.Location),
            HasShared3151Layout = LayoutMethod != null, Platform = Environment.OSVersion.ToString(), Runtime = Environment.Version.ToString(),
            MatrixExecuted = !args.Contains("--app-only"), ApplicationExecuted = !args.Contains("--matrix-only"),
            ActualGraphicsDpiY = observedDpi,
            NativeWindowsExecuted = Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null,
            WindowsDpiTransitions = "NOT_RUN: this harness does not move the application between differently scaled Windows monitors.",
            FontMatrix = "Actual settings 100/110/125; 150/200 are explicit larger-font stress, equivalent in font size to 144/192 DPI on a 96-DPI desktop, not native Windows DPI tests.",
            Oracle = "Independent same-Graphics default-padded TextRenderer measurement; actual production OnPaint glyph mask (subtracting an actual no-caption gradient render) compared with an unconstrained full-caption render. FitsCaption is recorded but never used as the pass criterion.",
            ProfileIsolated = true, GameInputExecuted = false, PhysicalAudioExecuted = false, LiveNetworkRequested = false,
            Checks = checks.Count, Failures = failures, Passed = failures.Count == 0, CheckRecords = checks, Captions = records, Screenshots = screenshots
        };
        File.WriteAllText(Path.Combine(output, "button-text3151.json"), new JavaScriptSerializer { MaxJsonLength = int.MaxValue }.Serialize(report));
        Console.WriteLine("RESULT: " + checks.Count + " checks, " + failures.Count + " failures; " + records.Count + " painted/measured captions.");
        return failures.Count == 0 ? 0 : 1;
    }

    private static void CheckPaintMatrix()
    {
        string[] captions = { "Открыть", "Сохранить", "Играть в игре", "Прослушать", "Стоп", "Дорожки…", "Инструменты ▾", "Как текст…", "Вернуть MIDI", "Подготовка…", "Продолжить", "Подготовить к игре", "Разрешить замедление", "A&B" };
        foreach (int percent in new[] { 100, 110, 125, 150, 200 })
        {
            bool actualSetting = percent <= 125;
            StudioTheme.SetTextScale(actualSetting ? percent : 100);
            using (var font = actualSetting ? (Font)StudioTheme.ButtonFont.Clone()
                : new Font(StudioTheme.ButtonFont.FontFamily, StudioTheme.ButtonFont.SizeInPoints * percent / 100f, StudioTheme.ButtonFont.Style))
            using (var host = new Form { ClientSize = new Size(1100, 760), ShowInTaskbar = false })
            {
                int rowHeight = Math.Max(78, (int)(font.Height * 3.5));
                using (var atlas = new Bitmap(1100, rowHeight * captions.Length + 54))
                using (var ag = Graphics.FromImage(atlas))
                {
                    ag.Clear(StudioTheme.Background);
                    TextRenderer.DrawText(ag, "Actual button paint (icon / no icon) · independent complete caption reference · "
                        + percent + "% " + (actualSetting ? "application font" : "synthetic larger-font stress"),
                        SystemFonts.DefaultFont, new Rectangle(12, 8, 1076, 38), StudioTheme.Text, TextFormatFlags.NoPrefix);
                    int fitFailures = 0, rasterFailures = 0, flagFailures = 0, rectangleFailures = 0;
                    for (int index = 0; index < captions.Length; index++)
                    {
                        for (int iconState = 0; iconState < 2; iconState++)
                        {
                            using (var button = new StudioButton { Text = captions[index], Font = font,
                                Glyph3150 = iconState == 0 ? StudioIcon3150.Open : StudioIcon3150.None,
                                Role = StudioButtonRole.Normal, AutoEllipsis = false })
                            {
                                host.Controls.Add(button); button.Size = button.GetPreferredSize(Size.Empty);
                                Inspection result = Inspect(button, "matrix/" + percent + "/" + (iconState == 0 ? "icon" : "plain"), true);
                                if (!result.Fits) fitFailures++; if (!result.PixelsPreserved) rasterFailures++;
                                if (!result.FlagsConsistent) flagFailures++; if (!result.RectanglesValid) rectangleFailures++;
                                int x = iconState * 350 + 12, y = index * rowHeight + 54;
                                ag.DrawImageUnscaled(result.Painted, x, y);
                                if (iconState == 0) ag.DrawImageUnscaled(result.Reference, 720, y);
                                result.Painted.Dispose(); result.Reference.Dispose();
                            }
                        }
                    }
                    string label = percent + "% " + (actualSetting ? "application font" : "synthetic larger font");
                    Check(fitFailures == 0, label + ": every natural-size caption fits independent padded text metrics (failures " + fitFailures + ")");
                    Check(rasterFailures == 0, label + ": actual button pixels preserve every complete caption (failures " + rasterFailures + ")");
                    Check(flagFailures == 0, label + ": action labels use literal single-line text and consistent glyph padding (failures " + flagFailures + ")");
                    Check(rectangleFailures == 0, label + ": text and decorative icons stay within content bounds without overlap (failures " + rectangleFailures + ")");
                    Save(atlas, "caption-matrix-" + percent);
                }
            }
        }
        StudioTheme.SetTextScale(100);
        CheckExplicitModes();
        using (var button = new StudioButton { Text = "Сохранить", Font = StudioTheme.BodyFont })
        using (var navigation = new StudioNavigationButton { Text = "Предпросмотр", Font = StudioTheme.BodyFont })
        {
            bool before = !button.IsHandleCreated && !navigation.IsHandleCreated;
            Size actionSize = button.GetPreferredSize(Size.Empty), navigationSize = navigation.GetPreferredSize(new Size(180, 0));
            Check(before && !button.IsHandleCreated && !navigation.IsHandleCreated && actionSize.Width > 0 && navigationSize.Height > 0,
                "Measuring new action and navigation controls does not create premature window handles");
        }
    }

    private static void CheckExplicitModes()
    {
        if (WrapProperty == null)
        { Check(false, "Explicit wrapped-label mode is available independently of the single-line action default"); return; }
        using (var host = new Form())
        using (var font = new Font(StudioTheme.ButtonFont.FontFamily, StudioTheme.ButtonFont.SizeInPoints * 1.25f, StudioTheme.ButtonFont.Style))
        using (var button = new StudioButton { Font = font, Text = "Подробное описание\nвторая строка", Padding = new Padding(12, 4, 12, 4) })
        {
            host.Controls.Add(button); WrapProperty.SetValue(button, true, null); button.Size = button.GetPreferredSize(new Size(220, 0));
            Inspection wrap = Inspect(button, "explicit-multiline", true);
            Check(wrap.Fits && wrap.RectanglesValid && wrap.PixelsPreserved, "Explicit multiline labels retain the complete measured and painted block");
            wrap.Painted.Dispose(); wrap.Reference.Dispose();
            WrapProperty.SetValue(button, false, null); button.Text = "Очень длинная подпись действия"; button.AutoEllipsis = true;
            button.Size = new Size(125, 44);
            using (var bitmap = new Bitmap(button.Width, button.Height)) using (var g = Graphics.FromImage(bitmap))
            {
                Layout layout = GetLayout(button, g);
                Size needed = TextRenderer.MeasureText(g, button.Text, button.Font, new Size(int.MaxValue, int.MaxValue), TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
                Check(needed.Width > layout.Text.Width && !layout.DeclaredFit && (layout.Flags & TextFormatFlags.EndEllipsis) != 0,
                    "Explicit ellipsis does not falsely claim that a constrained full caption fits");
            }
            Inspection clipped = Inspect(button, "negative-control-clipped-caption", true);
            Check(!clipped.Fits && !clipped.PixelsPreserved,
                "Gradient-background subtraction still rejects a genuinely clipped complete caption");
            clipped.Painted.Dispose(); clipped.Reference.Dispose();
        }
    }

    private static Inspection Inspect(Button button, string scenario, bool pixels)
    {
        var result = new Inspection { Painted = new Bitmap(Math.Max(1, button.Width), Math.Max(1, button.Height)) };
        using (Graphics g = Graphics.FromImage(result.Painted))
        {
            observedDpi = g.DpiY;
            var navigation = button as StudioNavigationButton;
            var action = button as StudioButton;
            Font font = navigation == null ? button.Font : StudioTheme.StrongFont;
            Layout layout = result.Layout = navigation == null ? GetLayout(action, g) : GetNavigationLayout(navigation, g);
            bool wrap = (navigation != null ? navigation.WrapCaption : WrapProperty != null && (bool)WrapProperty.GetValue(button, null))
                || button.Text.IndexOfAny(new[] { '\r', '\n' }) >= 0;
            TextFormatFlags independentFlags = TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine);
            result.Measured = TextRenderer.MeasureText(g, button.Text, font,
                new Size(wrap ? Math.Max(1, layout.Text.Width) : int.MaxValue, int.MaxValue), independentFlags);
            result.Fits = button.Text.Length == 0 || (result.Measured.Width <= layout.Text.Width && result.Measured.Height <= layout.Text.Height);
            result.FlagsConsistent = (layout.Flags & TextFormatFlags.NoPadding) == 0 && (layout.Flags & TextFormatFlags.NoPrefix) != 0
                && (wrap ? (layout.Flags & TextFormatFlags.WordBreak) != 0 : (layout.Flags & TextFormatFlags.SingleLine) != 0 && (layout.Flags & TextFormatFlags.WordBreak) == 0);
            Rectangle independentContent = new Rectangle(button.Padding.Left, button.Padding.Top,
                Math.Max(0, button.Width - button.Padding.Horizontal), Math.Max(0, button.Height - button.Padding.Vertical));
            result.RectanglesValid = (navigation == null ? layout.Content == independentContent : button.ClientRectangle.Contains(layout.Content))
                && layout.Content.Contains(layout.Text) && (layout.Icon.IsEmpty || layout.Content.Contains(layout.Icon) && !layout.Icon.IntersectsWith(layout.Text));
            button.GetType().GetMethod("OnPaint", Instance).Invoke(button, new object[] { new PaintEventArgs(g, button.ClientRectangle) });
            Color foreground = navigation == null ? Foreground(action) : !navigation.Enabled ? StudioTheme.Disabled : StudioTheme.Text;
            // Keep the actual alignment and rectangle parity. Mono's text
            // rasterizer can place a vertically centred glyph at a fractional
            // baseline; changing the reference height or alignment would then
            // compare different raster phases rather than detect truncation.
            // Grow only when independently measured full text requires it, and
            // grow by even amounts so a centred origin has the same phase.
            int referenceWidth = ExpandEven(layout.Text.Width, result.Measured.Width);
            int referenceHeight = ExpandEven(layout.Text.Height, result.Measured.Height);
            TextFormatFlags referenceFlags = independentFlags | (layout.Flags & (TextFormatFlags.HorizontalCenter
                | TextFormatFlags.Right | TextFormatFlags.VerticalCenter | TextFormatFlags.Bottom));
            result.Reference = new Bitmap(referenceWidth, referenceHeight);
            using (Bitmap background = PaintWithoutCaption(button))
            using (var referenceBackground = new Bitmap(referenceWidth, referenceHeight))
            {
                using (var rg = Graphics.FromImage(referenceBackground))
                {
                    rg.Clear(StudioTheme.Background);
                    rg.DrawImageUnscaled(background, -layout.Text.X, -layout.Text.Y);
                }
                using (var rg = Graphics.FromImage(result.Reference))
                {
                    rg.DrawImageUnscaled(referenceBackground, 0, 0);
                    TextRenderer.DrawText(rg, button.Text, font, new Rectangle(0, 0, referenceWidth, referenceHeight), foreground, referenceFlags);
                }
                // The R2 surface is a gradient. Subtract an actual production
                // no-caption render pixel by pixel before comparing the native
                // glyph masks; a gradient must never be counted as text ink.
                using (Bitmap actualMask = Difference(result.Painted, background))
                using (Bitmap referenceMask = Difference(result.Reference, referenceBackground))
                {
                    result.ActualInkBounds = Ink(actualMask, Rectangle.Intersect(button.ClientRectangle, layout.Text), Color.Black, out result.ActualInk);
                    result.ReferenceInkBounds = Ink(referenceMask, new Rectangle(Point.Empty, referenceMask.Size), Color.Black, out result.ReferenceInk);
                    result.PixelsPreserved = !pixels || (result.ActualInk == result.ReferenceInk && result.ActualInkBounds.Size == result.ReferenceInkBounds.Size
                        && SameMask(actualMask, result.ActualInkBounds, referenceMask, result.ReferenceInkBounds, Color.Black));
                }
            }
            records.Add(new { Scenario = scenario, button.Name, button.Text, Font = font.FontFamily.Name, FontPoints = font.SizeInPoints,
                Dpi = g.DpiY, Button = Rect(button.ClientRectangle), Content = Rect(layout.Content), TextBounds = Rect(layout.Text), Icon = Rect(layout.Icon),
                ActualDrawFlags = layout.Flags.ToString(), IndependentFlags = independentFlags.ToString(), Measured = new { result.Measured.Width, result.Measured.Height },
                FullCaptionFits = result.Fits, ProductionDeclaredFit = layout.DeclaredFit, result.FlagsConsistent, result.RectanglesValid,
                RasterChecked = pixels, result.PixelsPreserved, result.ActualInk, result.ReferenceInk,
                ActualInkBounds = Rect(result.ActualInkBounds), ReferenceInkBounds = Rect(result.ReferenceInkBounds) });
        }
        return result;
    }

    private static Layout GetNavigationLayout(StudioNavigationButton button, Graphics g)
    {
        if (NavigationLayoutMethod != null)
        {
            object value = NavigationLayoutMethod.Invoke(button, new object[] { g });
            return new Layout { Content = Prop<Rectangle>(value, "ContentBounds"), Text = Prop<Rectangle>(value, "TextBounds"),
                Icon = Prop<Rectangle>(value, "IconBounds"), Flags = Prop<TextFormatFlags>(value, "TextFlags"), DeclaredFit = Prop<bool>(value, "FitsCaption") };
        }
        // Exact 3.15.0 navigation paint rectangles and flags, retained only
        // to run this same independent oracle against the shipped baseline.
        float scale = StudioTheme.DpiScale(button);
        int left = Math.Max(12, (int)(16 * scale)), iconSize = Math.Max(StudioVisuals312.Scale(20, scale), button.Font.Height);
        bool hasIcon = button.NavigationIcon != null || button.NavigationGlyph != StudioNavigationGlyph3140.None;
        int textLeft = hasIcon ? left + iconSize + (int)(12 * scale) : left;
        var content = new Rectangle(left, 0, Math.Max(0, button.Width - left - left / 2), button.Height);
        return new Layout { Content = content, Text = new Rectangle(textLeft, 0, Math.Max(0, button.Width - textLeft - left / 2), button.Height),
            Icon = hasIcon ? new Rectangle(left, (button.Height - iconSize) / 2, iconSize, iconSize) : Rectangle.Empty,
            Flags = TextFormatFlags.VerticalCenter | TextFormatFlags.Left | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPadding
                | (button.WrapCaption ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine) };
    }

    private static Layout GetLayout(StudioButton button, Graphics g)
    {
        if (LayoutMethod != null)
        {
            object value = LayoutMethod.Invoke(button, new object[] { g });
            return new Layout { Content = Prop<Rectangle>(value, "ContentBounds"), Text = Prop<Rectangle>(value, "TextBounds"),
                Icon = Prop<Rectangle>(value, "IconBounds"), Flags = Prop<TextFormatFlags>(value, "TextFlags"), DeclaredFit = Prop<bool>(value, "FitsCaption") };
        }
        // Frozen 3.15.0 geometry, checked against the exact published source.
        Rectangle content = new Rectangle(button.Padding.Left, button.Padding.Top,
            Math.Max(0, button.Width - button.Padding.Horizontal), Math.Max(0, button.Height - button.Padding.Vertical));
        Rectangle text = content, icon = Rectangle.Empty;
        int caption = button.Text.Length == 0 ? 0 : TextRenderer.MeasureText(g, button.Text, button.Font,
            Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Width;
        float scale = StudioTheme.DpiScale(button);
        int requested = Math.Min(text.Height, StudioVisuals312.Scale(20, scale));
        bool iconFits = caption == 0 || text.Width >= requested + StudioVisuals312.Scale(7, scale) + caption;
        if ((button.Glyph3150 != StudioIcon3150.None || button.Image != null) && iconFits)
        {
            int gap = caption == 0 ? 0 : StudioVisuals312.Scale(7, scale);
            int combined = Math.Min(text.Width, requested + gap + caption), left = text.Left + (text.Width - combined) / 2;
            icon = new Rectangle(left, text.Top + (text.Height - requested) / 2, requested, requested);
            text = new Rectangle(left + requested + gap, text.Top, Math.Max(0, combined - requested - gap), text.Height);
        }
        return new Layout { Content = content, Text = text, Icon = icon,
            Flags = TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix | TextFormatFlags.PreserveGraphicsClipping };
    }

    private static void CheckApplication()
    {
        GraphicalUserInterface form = null;
        try
        {
            StudioTheme.SetTextScale(100); form = NewForm();
            form.MinimumSize = Size.Empty; form.StartPosition = FormStartPosition.Manual; form.Location = new Point(8, 8);
            form.ClientSize = new Size(1180, 760); Autoplayer.ReplaceSongFromString("[etu] y t r [qet] w e r"); form.UpdateEverything();
            form.Show(); PumpLayout(form); Pump(Field<Task>(form, "onlineRestoreTask"));
            Button[] navigation = ((Array)Field<object>(form, "studioNavigation")).Cast<Button>().ToArray();
            foreach (int percent in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
                foreach (Size size in new[] { new Size(1180, 760), new Size(1008, 601) })
                {
                    form.ClientSize = size; PumpLayout(form);
                    for (int page = 0; page < navigation.Length; page++)
                    {
                        navigation[page].PerformClick(); Pump(Field<Task>(form, "studioTabTransitionTask")); PumpLayout(form);
                        string scenario = "app-" + percent + "-" + size.Width + "-page" + page;
                        int failed = Census(form, scenario);
                        Check(failed == 0, scenario + ": every visible action caption fits its real painted bounds (failures " + failed + ")");
                        if (page == 0 || failed > 0 || percent == 125 && size.Width == 1180) Capture(form, scenario);
                        if (page == 1)
                        {
                            foreach (Button section in Field<FlowLayoutPanel>(form, "settingsNavigation311").Controls.OfType<Button>())
                            {
                                section.PerformClick(); PumpLayout(form);
                                string settingsScenario = scenario + "-" + section.Name;
                                int settingsFailed = Census(form, settingsScenario);
                                Check(settingsFailed == 0, settingsScenario + ": settings actions and selection/dirty navigation captions fit (failures " + settingsFailed + ")");
                                if (settingsFailed > 0 || percent == 125 && size.Width == 1008) Capture(form, settingsScenario);
                            }
                        }
                    }
                }
                navigation[0].PerformClick(); PumpLayout(form);
                CheckMidiTransitions(form, percent, false);
                CheckMidiTransitions(form, percent, true);
                CheckMinimumPlaylistPane(form, percent);
            }
            Check(!Autoplayer.IsPlaying, "All page, MIDI-text and playlist-pane probes leave playback idle");
        }
        finally
        {
            if (form != null && !form.IsDisposed)
            { form.Close(); PumpUntil(() => form.IsDisposed, "application close"); }
        }
    }

    private static int Census(Control root, string scenario)
    {
        int failed = 0;
        foreach (StudioButton button in Descendants(root).OfType<StudioButton>().Where(b => b.Visible && b.Width > 0 && b.Height > 0 && !string.IsNullOrWhiteSpace(b.Text)))
        {
            // The original real control's bounds/font/padding are retained.
            // A clone avoids transient hover/focus surfaces confusing the ink mask.
            using (StudioButton clone = Clone(button, button.Text))
            {
                Inspection result = Inspect(clone, scenario + "/current", true);
                bool permittedEllipsis = button.AutoEllipsis && !result.Fits && (result.Layout.Flags & TextFormatFlags.EndEllipsis) != 0;
                if ((!result.Fits || !result.PixelsPreserved) && !permittedEllipsis || !result.FlagsConsistent || !result.RectanglesValid)
                {
                    failed++; Console.WriteLine("CAPTION FAIL " + scenario + " " + button.Name + " [" + button.Text + "] button=" + button.Size
                        + " text=" + result.Layout.Text.Size + " need=" + result.Measured + " raster=" + result.PixelsPreserved + " flags=" + result.Layout.Flags);
                }
                result.Painted.Dispose(); result.Reference.Dispose();
            }
            if (button.ReservedCaptions != null)
                foreach (string caption in button.ReservedCaptions.Where(c => !string.IsNullOrWhiteSpace(c) && c != button.Text).Distinct())
                    using (StudioButton clone = Clone(button, caption))
                    {
                        Inspection result = Inspect(clone, scenario + "/reserved", true);
                        if (!result.Fits || !result.PixelsPreserved || !result.FlagsConsistent || !result.RectanglesValid)
                        { failed++; Console.WriteLine("RESERVED FAIL " + scenario + " " + button.Name + " [" + caption + "] text=" + result.Layout.Text.Size + " need=" + result.Measured); }
                        result.Painted.Dispose(); result.Reference.Dispose();
                    }
        }
        foreach (StudioNavigationButton source in Descendants(root).OfType<StudioNavigationButton>().Where(b => b.Visible && b.Width > 0 && b.Height > 0 && !string.IsNullOrWhiteSpace(b.Text)))
        {
            string clean = source.Text.EndsWith(" •", StringComparison.Ordinal) ? source.Text.Substring(0, source.Text.Length - 2) : source.Text;
            if (source.IconOnly3180)
            {
                using (var image = new Bitmap(source.Width, source.Height))
                using (var graphics = Graphics.FromImage(image))
                {
                    var layout = source.GetContentLayout3151(graphics);
                    bool iconFits = layout.TextBounds.Width == 0 && layout.TextBounds.Height == 0 && !layout.IconBounds.IsEmpty
                        && layout.ContentBounds.Contains(layout.IconBounds)
                        && !string.IsNullOrWhiteSpace(source.AccessibleName) && source.AccessibleName.Contains(clean);
                    if (!iconFits) { failed++; Console.WriteLine("ICON NAVIGATION FAIL " + scenario + " " + source.Name
                        + " button=" + source.ClientRectangle + " content=" + layout.ContentBounds + " icon=" + layout.IconBounds
                        + " text=" + layout.TextBounds + " accessible=" + source.AccessibleName); }
                }
                continue;
            }
            foreach (bool selected in new[] { false, true })
                foreach (string caption in source.WrapCaption ? new[] { clean, clean + " •" } : new[] { clean })
                    using (var clone = new StudioNavigationButton { Name = source.Name, Text = caption, Font = source.Font, Size = source.Size,
                        NavigationIcon = source.NavigationIcon, NavigationGlyph = source.NavigationGlyph, WrapCaption = source.WrapCaption,
                        SecondaryText3180 = source.SecondaryText3180, Activity3180 = source.Activity3180,
                        BackgroundStatus3180 = source.BackgroundStatus3180, BackgroundProgress3180 = source.BackgroundProgress3180,
                        Selected = selected, AutoEllipsis = source.AutoEllipsis, Enabled = source.Enabled })
                    {
                        Inspection result = Inspect(clone, scenario + "/navigation-" + (selected ? "selected" : "normal"), true);
                        if (!result.Pass)
                        {
                            failed++; Console.WriteLine("NAVIGATION FAIL " + scenario + " " + source.Name + " [" + caption + "] selected=" + selected
                                + " text=" + result.Layout.Text.Size + " need=" + result.Measured + " raster=" + result.PixelsPreserved);
                        }
                        result.Painted.Dispose(); result.Reference.Dispose();
                    }
        }
        return failed;
    }

    private static void CheckMidiTransitions(GraphicalUserInterface form, int percent, bool minimumPane)
    {
        form.ClientSize = minimumPane ? new Size(1180, 760) : new Size(1008, 601); PumpLayout(form);
        string suffix = percent + (minimumPane ? "-compact-studio" : "-1008");
        var document = new SongDocument { Notes = "ty", MidiSourceName = "caption-fixture.mid", DurationMs = 900,
            TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { Character = 't', MidiNoteNumber = 60, Velocity = 90, StartMs = 0, DurationMs = 300 },
                new TimedNoteEvent { Character = 'y', MidiNoteNumber = 62, Velocity = 90, StartMs = 450, DurationMs = 300 } },
            MidiEvents = new List<TimedMidiEvent> { new TimedMidiEvent { TimeMs = 0, Status = 0x90, Data1 = 60, Data2 = 90 },
                new TimedMidiEvent { TimeMs = 300, Status = 0x80, Data1 = 60 }, new TimedMidiEvent { TimeMs = 450, Status = 0x90, Data1 = 62, Data2 = 90 },
                new TimedMidiEvent { TimeMs = 750, Status = 0x80, Data1 = 62 } } };
        Autoplayer.RestoreDocument(document); form.UpdateEverything(); PumpLayout(form);
        string before = new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument());
        ContextMenuStrip partMenu = NeonUiTestRoutes3180.OpenPartMenu(form);
        ToolStripItem conversion = partMenu.Items["NeonConvertNotation3180"];
        Check(Autoplayer.IsTimedSong && conversion != null && conversion.Enabled && conversion.Owner.Visible
            && conversion.Text == "Открыть как текст…", suffix + ": exact MIDI exposes the real part-menu conversion action");
        partMenu.Close();
        Check(Census(form, "midi-" + suffix) == 0, suffix + ": exact MIDI captions fit");
        Capture(form, "midi-" + suffix);
        partMenu = NeonUiTestRoutes3180.OpenPartMenu(form); partMenu.Items["NeonConvertNotation3180"].PerformClick(); partMenu.Close();
        Pump(Field<Task>(form, "importTask")); PumpLayout(form);
        partMenu = NeonUiTestRoutes3180.OpenPartMenu(form); conversion = partMenu.Items["NeonConvertNotation3180"];
        Check(!Autoplayer.IsTimedSong && conversion.Enabled && conversion.Owner.Visible && conversion.Text == "Вернуть MIDI",
            suffix + ": real conversion exposes the restore-MIDI caption in the same native part menu");
        partMenu.Close();
        Check(Census(form, "manual-" + suffix) == 0, suffix + ": manual conversion captions fit");
        Capture(form, "manual-" + suffix);
        partMenu = NeonUiTestRoutes3180.OpenPartMenu(form); partMenu.Items["NeonConvertNotation3180"].PerformClick(); partMenu.Close();
        Pump(Field<Task>(form, "importTask")); PumpLayout(form);
        Check(Autoplayer.IsTimedSong && new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument()) == before,
            suffix + ": restore action preserves the complete original exact MIDI fixture");
        Check(Census(form, "restored-midi-" + suffix) == 0, suffix + ": restored MIDI captions fit");
        Autoplayer.ReplaceSongFromString("[etu] y t r [qet] w e r"); form.UpdateEverything(); PumpLayout(form);
    }

    private static void CheckMinimumPlaylistPane(GraphicalUserInterface form, int percent)
    {
        form.ClientSize = new Size(1008, 601); PumpLayout(form);
        var pane = Field<Panel>(form, "neonLibrary3180");
        var toggle = Field<Button>(form, "neonLibraryToggle3180");
        bool opened = !pane.Visible;
        if (opened) { toggle.PerformClick(); PumpLayout(form); }
        string scenario = "playlist-responsive-pane-" + percent;
        Check(pane.Visible && !pane.HorizontalScroll.Visible && Census(pane, scenario) == 0,
            percent + "%: captions fit the actual responsive library pane (" + pane.Width + "px)");
        var buttons = new[] { Field<Button>(form, "neonAdd3180"), Field<Button>(form, "neonCollection3180") };
        foreach (var button in buttons) CatalogUi3180Fixture.Reach(button);
        Check(buttons.All(NeonUiTestRoutes3180.FullyVisible)
            && !buttons[0].Bounds.IntersectsWith(buttons[1].Bounds),
            percent + "%: Add music and Collection each have complete separate rectangles in the responsive library");
        var search = Field<TextBox>(form, "playlistSearch");
        CatalogUi3180Fixture.Reach(search);
        ContextMenuStrip menu = NeonUiTestRoutes3180.OpenLibraryMenu(form);
        var sorting = menu.Items["NeonSortLibrary3180"] as ToolStripMenuItem;
        Check(NeonUiTestRoutes3180.FullyVisible(search) && sorting != null && sorting.Available && sorting.HasDropDownItems,
            percent + "%: the real search and sorting submenu remain reachable in the compact library");
        menu.Close(); Capture(form, scenario);
        if (opened) { toggle.PerformClick(); PumpLayout(form); }
    }

    private static StudioButton Clone(StudioButton source, string text)
    {
        var clone = new StudioButton { Name = source.Name, Text = text, Font = source.Font, Padding = source.Padding, Size = source.Size,
            Glyph3150 = source.Glyph3150, Image = source.Image, Role = source.Role, Compact = source.Compact, TextAlign = source.TextAlign,
            AutoEllipsis = source.AutoEllipsis, Enabled = source.Enabled, Selected = source.Selected, ReservedCaptions = source.ReservedCaptions };
        if (WrapProperty != null) WrapProperty.SetValue(clone, WrapProperty.GetValue(source, null), null);
        return clone;
    }
    private static void SetupProfile()
    {
        profile = Path.Combine(output, "profile-" + Guid.NewGuid().ToString("N"));
        string settings = Path.Combine(profile, "settings");
        Directory.CreateDirectory(Path.Combine(settings, "updates")); Directory.CreateDirectory(Path.Combine(settings, "workspace"));
        foreach (var pair in new Dictionary<string, string> { { "PIANINO_PROFILE_ROOT", profile }, { "PIANINO_SETTINGS_PROFILE", settings },
            { "PIANINO_PLAYLIST_PROFILE", Path.Combine(profile, "playlist") }, { "PIANINO_BROWSER_PROFILE", Path.Combine(profile, "browser") },
            { "PIANINO_LOGS_PROFILE", Path.Combine(profile, "logs") }, { "PIANINO_LEGACY_SONGS", Path.Combine(profile, "empty-legacy") }, { "PIANINO_OFFLINE_METADATA", "1" } })
            Environment.SetEnvironmentVariable(pair.Key, pair.Value);
        File.WriteAllText(Path.Combine(settings, "updates", "channel.json"), "{\"SchemaVersion\":1,\"Mode\":2,\"ChannelOrigin\":\"official\"}");
        File.WriteAllText(Path.Combine(settings, "workspace", "interface.json"), "{\"TextScalePercent\":100,\"Compact\":false,\"MusicalOverview\":true,\"GuideDismissed\":false}");
        WorkspaceStorage.Initialize(Path.Combine(profile, "application"));
        GraphicalUserInterface.BackgroundPrefetchDefault = false; GraphicalUserInterface.CatalogPersistenceDefault = false;
    }
    private static GraphicalUserInterface NewForm()
    {
        var form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose();
        form.PreviewSessionFactory = () => { audioAttempts++; throw new InvalidOperationException("Caption tests cannot open audio devices."); };
        Set(form, "onlineAutomaticEnabled", false); Set(form, "onlinePrefetchEnabled", false); Set(form, "onlineQueuePaused", true);
        Call(form, "CancelOnlineCatalogRequest", false); Field<System.Windows.Forms.Timer>(form, "onlineDebounce").Stop(); Field<System.Windows.Forms.Timer>(form, "onlinePrefetchTimer").Stop();
        Set(form, "genreCatalogPageFetcher", new Func<string, int, CancellationToken, Task<VirtualPianoCatalogPage>>((genre, page, token) =>
        { delegatedNetworkAttempts++; throw new InvalidOperationException("Caption tests cannot fetch catalogs."); }));
        Set(form, "onlineQueueImporter", new Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>((uri, title, token) =>
        { delegatedNetworkAttempts++; throw new InvalidOperationException("Caption tests cannot download songs."); }));
        retiredClients.Add(Field<OnlineSequencerWebClient>(form, "onlineClient")); var network = new NoNetwork(); networks.Add(network);
        Set(form, "onlineClient", new OnlineSequencerWebClient(network));
        var updater = Field<AutomaticUpdateCoordinator>(form, "automaticUpdates"); var settings = updater.Settings.Clone(); settings.Mode = AutomaticUpdateMode.Off; updater.Configure(settings);
        return form;
    }

    private static Rectangle Ink(Bitmap image, Rectangle area, Color fill, out int count)
    {
        count = 0; int left = int.MaxValue, top = int.MaxValue, right = -1, bottom = -1;
        for (int y = area.Top; y < area.Bottom; y++) for (int x = area.Left; x < area.Right; x++)
            if (IsInk(image.GetPixel(x, y), fill)) { count++; left = Math.Min(left, x); top = Math.Min(top, y); right = Math.Max(right, x); bottom = Math.Max(bottom, y); }
        return count == 0 ? Rectangle.Empty : Rectangle.FromLTRB(left, top, right + 1, bottom + 1);
    }
    private static bool IsInk(Color value, Color fill)
    { return Math.Abs(value.R - fill.R) + Math.Abs(value.G - fill.G) + Math.Abs(value.B - fill.B) > 48; }
    private static int ExpandEven(int actual, int required)
    { int initial = Math.Max(1, actual), extra = Math.Max(0, required - initial); return initial + extra + (extra & 1); }
    private static bool SameMask(Bitmap a, Rectangle ar, Bitmap b, Rectangle br, Color fill)
    {
        if (ar.Size != br.Size) return false;
        for (int y = 0; y < ar.Height; y++) for (int x = 0; x < ar.Width; x++)
            if (IsInk(a.GetPixel(ar.Left + x, ar.Top + y), fill) != IsInk(b.GetPixel(br.Left + x, br.Top + y), fill)) return false;
        return true;
    }
    private static Bitmap PaintWithoutCaption(Button button)
    {
        string caption = button.Text;
        var action = button as StudioButton;
        var navigation = button as StudioNavigationButton;
        StudioIcon3150 glyph = action == null ? StudioIcon3150.None : action.Glyph3150;
        Image image = button.Image;
        var navGlyph = navigation == null ? StudioNavigationGlyph3140.None : navigation.NavigationGlyph;
        Image navImage = navigation == null ? null : navigation.NavigationIcon;
        var activity = navigation == null ? StudioNavigationActivity3180.None : navigation.Activity3180;
        string secondary = navigation == null ? null : navigation.SecondaryText3180;
        string backgroundStatus = navigation == null ? null : navigation.BackgroundStatus3180;
        int? backgroundProgress = navigation == null ? null : navigation.BackgroundProgress3180;
        var bitmap = new Bitmap(button.Width, button.Height);
        try
        {
            button.Text = ""; button.Image = null;
            if (action != null) action.Glyph3150 = StudioIcon3150.None;
            if (navigation != null)
            {
                navigation.NavigationGlyph = StudioNavigationGlyph3140.None; navigation.NavigationIcon = null;
                navigation.Activity3180 = StudioNavigationActivity3180.None; navigation.SecondaryText3180 = "";
                navigation.BackgroundStatus3180 = ""; navigation.BackgroundProgress3180 = null;
            }
            using (var graphics = Graphics.FromImage(bitmap))
                button.GetType().GetMethod("OnPaint", Instance).Invoke(button, new object[] { new PaintEventArgs(graphics, button.ClientRectangle) });
            return bitmap;
        }
        catch { bitmap.Dispose(); throw; }
        finally
        {
            button.Text = caption; button.Image = image;
            if (action != null) action.Glyph3150 = glyph;
            if (navigation != null)
            {
                navigation.NavigationGlyph = navGlyph; navigation.NavigationIcon = navImage;
                navigation.Activity3180 = activity; navigation.SecondaryText3180 = secondary;
                navigation.BackgroundStatus3180 = backgroundStatus; navigation.BackgroundProgress3180 = backgroundProgress;
            }
        }
    }
    private static Bitmap Difference(Bitmap painted, Bitmap background)
    {
        var mask = new Bitmap(painted.Width, painted.Height);
        for (int y = 0; y < painted.Height; y++) for (int x = 0; x < painted.Width; x++)
            mask.SetPixel(x, y, painted.GetPixel(x, y).ToArgb() == background.GetPixel(x, y).ToArgb() ? Color.Black : Color.White);
        return mask;
    }
    private static Color Foreground(StudioButton b)
    { return !b.Enabled ? StudioTheme.Disabled : b.Role == StudioButtonRole.Primary ? Color.FromArgb(5, 24, 39) : b.Role == StudioButtonRole.Stop ? StudioTheme.Error : b.Selected ? StudioTheme.Accent : StudioTheme.Text; }
    private static void Check(bool passed, string name)
    { checks.Add(new { Passed = passed, Description = name }); if (!passed) failures.Add(name); Console.WriteLine((passed ? "PASS " : "FAIL ") + name); }
    private static IEnumerable<Control> Descendants(Control root)
    { foreach (Control child in root.Controls) { yield return child; foreach (Control item in Descendants(child)) yield return item; } }
    private static void PumpLayout(Control control) { control.PerformLayout(); Application.DoEvents(); control.Refresh(); Application.DoEvents(); }
    private static void Pump(Task task) { if (task == null) return; PumpUntil(() => task.IsCompleted, "asynchronous UI operation"); task.GetAwaiter().GetResult(); }
    private static void PumpUntil(Func<bool> done, string label)
    { var timer = Stopwatch.StartNew(); while (!done()) { if (timer.ElapsedMilliseconds > 20000) throw new TimeoutException(label); Application.DoEvents(); Thread.Sleep(5); } Application.DoEvents(); }
    private static void Capture(Form form, string name)
    { form.Refresh(); Application.DoEvents(); using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height)) { using (var g = Graphics.FromImage(bitmap)) g.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize); Save(bitmap, name); } }
    private static void Save(Bitmap bitmap, string name) { string path = name + ".png"; bitmap.Save(Path.Combine(output, path), ImageFormat.Png); screenshots.Add(path); }
    private static object Rect(Rectangle r) { return new { r.X, r.Y, r.Width, r.Height }; }
    private static T Prop<T>(object value, string name) { return (T)value.GetType().GetProperty(name, Instance).GetValue(value, null); }
    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, Instance).GetValue(value); }
    private static void Set(object value, string name, object next) { value.GetType().GetField(name, Instance).SetValue(value, next); }
    private static object Call(object value, string name, params object[] args) { return value.GetType().GetMethod(name, Instance).Invoke(value, args); }
    private static string Hash(string path) { using (var stream = File.OpenRead(path)) using (var sha = SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
}
