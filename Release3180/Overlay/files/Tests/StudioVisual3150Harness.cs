using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Can also be compiled unchanged against the shipped 3.14.1 application.
// Native screen capture records the real Mono/Windows desktop. A run on Mono
// is explicitly Linux evidence and never a claim about Windows or game input.
internal static class StudioVisual3150Harness
{
    private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.NonPublic;
    private const BindingFlags Static = BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic;
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Visual checks do not send keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
#if STUDIO_VISUAL_STANDALONE
    [STAThread]
    private static int Main(string[] args) { return Run(args); }
#endif
    internal static int Run(string[] args)
    {
        string output = null;
        for (int i = 0; i < args.Length; i++)
            if (args[i] == "--output" && i + 1 < args.Length) output = args[++i];
        if (string.IsNullOrWhiteSpace(output)) throw new ArgumentException("Use --visual3150 --output <empty evidence directory>.");
        output = Path.GetFullPath(output); Directory.CreateDirectory(output);
        string profile = Path.Combine(output, "profile-" + Guid.NewGuid().ToString("N"));
        string settings = Path.Combine(profile, "settings");
        Directory.CreateDirectory(Path.Combine(settings, "workspace")); Directory.CreateDirectory(Path.Combine(settings, "updates"));
        Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", settings);
        Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", Path.Combine(profile, "playlist"));
        Environment.SetEnvironmentVariable("PIANINO_BROWSER_PROFILE", Path.Combine(profile, "browser"));
        Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", Path.Combine(profile, "logs"));
        File.WriteAllText(Path.Combine(settings, "updates", "channel.json"), "{\"SchemaVersion\":1,\"Mode\":2,\"ChannelOrigin\":\"official\"}");
        File.WriteAllText(Path.Combine(settings, "workspace", "interface.json"),
            "{\"Compact\":false,\"TextScalePercent\":100,\"MusicalOverview\":true,\"GuideDismissed\":false,\"FirstPlaybackCompleted\":false}");
        var application = typeof(GraphicalUserInterface).Assembly;
        Type workspace = application.GetType("Tower_Unite_Instrument_Autoplayer.Core.WorkspaceStorage", true);
        workspace.GetMethod("Initialize", Static, null, new[] { typeof(string) }, null)
            .Invoke(null, new object[] { AppDomain.CurrentDomain.BaseDirectory });
        foreach (string name in new[] { "BackgroundPrefetchDefault", "CatalogPersistenceDefault" })
        { var field = typeof(GraphicalUserInterface).GetField(name, Static); if (field != null) field.SetValue(null, false); }
        Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
        Rectangle screen = Screen.PrimaryScreen.WorkingArea;
        var saved = new Rectangle(screen.Left + 36, screen.Top + 28, Math.Min(1120, screen.Width - 60), Math.Min(720, screen.Height - 60));
        File.WriteAllText(Path.Combine(settings, "workspace", "view.json"), new JavaScriptSerializer().Serialize(new {
            PlaylistPaneRatio = .38, WindowX = saved.X, WindowY = saved.Y, WindowWidth = saved.Width, WindowHeight = saved.Height, Maximized = false }));
        var failures = new List<string>(); var snapshots = new List<object>();
        var input = new NoKeyboard(); Autoplayer.KeyboardSink = input;
        int checks = 0; bool observedVisible = false; Rectangle firstVisible = Rectangle.Empty; Rectangle shown = Rectangle.Empty;
        Action<bool, string> check = (ok, name) => { checks++; if (!ok) failures.Add(name); Console.WriteLine((ok ? "PASS " : "FAIL ") + name); };
        Application.ThreadException += (s, e) => { failures.Add(e.Exception.ToString()); Console.WriteLine("UI ERROR " + e.Exception); };
        var elapsed = Stopwatch.StartNew();
        using (var form = new GraphicalUserInterface())
        using (var timer = new System.Windows.Forms.Timer { Interval = 100 })
        {
            Field<IDisposable>(form, "gkh").Dispose();
            Autoplayer.ReplaceSongFromString("[etu] y t r [qet] w e r [qet] r t y [wry] t r e");
            form.UpdateEverything();
            var title = Field<Label>(form, "MainSongMetaLabel"); title.Text = "Pianino · проверка главного экрана";
            form.VisibleChanged += (s, e) => { if (form.Visible && !observedVisible) { observedVisible = true; firstVisible = form.Bounds; snapshots.Add(Snapshot(form, "first-visible", elapsed.ElapsedMilliseconds)); } };
            form.Shown += (s, e) => { shown = form.Bounds; snapshots.Add(Snapshot(form, "shown", elapsed.ElapsedMilliseconds)); timer.Start(); };
            int stage = 0;
            timer.Tick += (s, e) =>
            {
                try
                {
                    stage++;
                    if (stage == 3)
                    {
                        Rectangle expected = (Rectangle)application.GetType("Tower_Unite_Instrument_Autoplayer.GUI.WorkspaceWindowPlacement", true)
                            .GetMethod("Restore", Static).Invoke(null, new object[] { saved, Screen.AllScreens.Select(item => item.WorkingArea).ToArray(), form.MinimumSize });
                        check(observedVisible && firstVisible == shown && shown == form.Bounds && form.Bounds == expected,
                            "Saved window bounds are already final at first visibility and remain stable after Shown");
                        Capture(form, output, "startup-restored"); snapshots.Add(Snapshot(form, "startup-settled", elapsed.ElapsedMilliseconds));
                        form.MinimumSize = Size.Empty; form.ClientSize = new Size(1180, 760); form.Location = new Point(screen.Left + 12, screen.Top + 12);
                    }
                    if (stage == 6)
                    {
                        Capture(form, output, "studio-1180x760"); snapshots.Add(Snapshot(form, "1180x760", elapsed.ElapsedMilliseconds));
                        Inspect(form, check, "1180x760"); form.ClientSize = new Size(1008, 601);
                    }
                    if (stage == 9)
                    {
                        Capture(form, output, "studio-1008x601"); snapshots.Add(Snapshot(form, "1008x601", elapsed.ElapsedMilliseconds));
                        Inspect(form, check, "1008x601"); SetTextScale(form, 125);
                    }
                    if (stage == 12)
                    {
                        Capture(form, output, "studio-1008x601-text125"); snapshots.Add(Snapshot(form, "1008x601-text125", elapsed.ElapsedMilliseconds));
                        Inspect(form, check, "1008x601 text125"); SetTextScale(form, 100);
                        form.ClientSize = new Size(1180, 760);
                        Call(form, "CollapseStudioGuide39");
                    }
                    if (stage == 15)
                    {
                        Capture(form, output, "studio-1180x760-guide-collapsed"); snapshots.Add(Snapshot(form, "1180x760-guide-collapsed", elapsed.ElapsedMilliseconds));
                        Inspect(form, check, "1180x760 guide collapsed");
                        check(input.Calls == 0 && !Autoplayer.IsPlaying, "Visual inspection sends no keyboard input and starts no playback");
                        timer.Stop(); form.Dispose(); Application.ExitThread();
                    }
                }
                catch (Exception error)
                { failures.Add(error.ToString()); Console.WriteLine("HARNESS ERROR " + error); timer.Stop(); form.Dispose(); Application.ExitThread(); }
            };
            Application.Run(form);
        }
        string hash;
        using (var stream = File.OpenRead(application.Location)) using (var sha = SHA256.Create())
            hash = BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", "").ToLowerInvariant();
        var report = new { Schema = "pianino-visible-studio3150-v1", ApplicationVersion = application.GetName().Version.ToString(),
            ApplicationSha256 = hash, Platform = Environment.OSVersion.ToString(), Runtime = Environment.Version.ToString(),
            NativeWindowsExecuted = Environment.OSVersion.Platform == PlatformID.Win32NT,
            NativeDesktopScreenshots = true, PhysicalAudioExecuted = false, GameInputExecuted = false,
            Checks = checks, Failures = failures, Passed = failures.Count == 0, Snapshots = snapshots };
        File.WriteAllText(Path.Combine(output, "visual3150.json"), new JavaScriptSerializer { MaxJsonLength = int.MaxValue }.Serialize(report));
        Console.WriteLine("RESULT: " + checks + " checks, " + failures.Count + " failures.");
        return failures.Count == 0 ? 0 : 1;
    }

    private static void SetTextScale(GraphicalUserInterface form, int percent)
    {
        Type theme = form.GetType().Assembly.GetType("Tower_Unite_Instrument_Autoplayer.GUI.StudioTheme", true);
        theme.GetMethod("SetTextScale", Static).Invoke(null, new object[] { percent });
        theme.GetMethod("Apply", Static).Invoke(null, new object[] { form }); Call(form, "ApplyStudioDensity39");
    }
    private static void Inspect(GraphicalUserInterface form, Action<bool, string> check, string label)
    {
        var navigation = NeonUiTestRoutes3180.Named<Panel>(form, "NeonNavigation3180");
        check(!navigation.HorizontalScroll.Visible, label + ": sidebar has no horizontal scrollbar");
        foreach (string name in new[] { "NeonStart3180", "NeonPause3180", "NeonStop3180", "NeonDestination3180", "NeonMode3180" })
        {
            var control = NeonUiTestRoutes3180.Named<Control>(form, name);
            Rectangle bounds = new Rectangle(form.PointToClient(control.PointToScreen(Point.Empty)), control.Size);
            bool visible = control.Visible && form.ClientRectangle.Contains(bounds);
            for (Control parent = control.Parent; parent != null && visible; parent = parent.Parent)
            {
                Rectangle clip = new Rectangle(parent.PointToClient(control.PointToScreen(Point.Empty)), control.Size);
                visible = parent.ClientRectangle.Contains(clip);
            }
            check(visible, label + ": " + name + " is visible without page scrolling");
        }
        var editor = Field<Control>(form, "NoteTextBox");
        Rectangle editorVisible = editor.RectangleToScreen(editor.ClientRectangle);
        for (Control parent = editor.Parent; parent != null; parent = parent.Parent)
            editorVisible.Intersect(parent.RectangleToScreen(parent.ClientRectangle));
        check(editorVisible.Width >= 80 && editorVisible.Height >= editor.Font.Height * 2,
            label + ": the notation editor retains at least two visible lines inside every ancestor viewport");
        var clock = NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180");
        int clockWidth = TextRenderer.MeasureText("888:88:88 / 888:88:88", clock.Font, Size.Empty,
            TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width;
        check(clock.ClientSize.Width >= clockWidth,
            label + ": the preview clock reserves the full width of a long recording time");
    }
    private static object Snapshot(GraphicalUserInterface form, string name, long elapsed)
    {
        var controls = new Dictionary<string, object>();
        foreach (string field in new[] { "NeonStart3180", "NeonPause3180", "NeonStop3180", "NeonDestination3180", "NeonMode3180", "NeonPlaybackTime3180", "NeonGameTarget3180", "NoteTextBox", "PlaylistSongsListBox" })
        {
            var control = field.StartsWith("Neon", StringComparison.Ordinal) ? NeonUiTestRoutes3180.Named<Control>(form, field) : Field<Control>(form, field); var point = form.PointToClient(control.PointToScreen(Point.Empty));
            controls[field] = new { X = point.X, Y = point.Y, control.Width, control.Height, control.Visible, control.Text };
        }
        var navigation = NeonUiTestRoutes3180.Named<Panel>(form, "NeonNavigation3180");
        return new { Name = name, ElapsedMs = elapsed, Window = new { form.Left, form.Top, form.Width, form.Height },
            Client = new { form.ClientSize.Width, form.ClientSize.Height }, Controls = controls,
            Font = new { form.Font.SizeInPoints, form.Font.Height },
            Shell = NeonUiTestRoutes3180.Named<Control>(form, "NeonStudioShell3180").Bounds,
            Home = NeonUiTestRoutes3180.Named<Control>(form, "NeonScore3180").Bounds,
            Navigation = new { navigation.Width, navigation.Height, navigation.Bounds, navigation.ClientSize,
                navigation.ClientRectangle, navigation.DisplayRectangle, navigation.AutoScrollPosition, navigation.Padding,
                HorizontalScroll = new { navigation.HorizontalScroll.Visible, navigation.HorizontalScroll.Maximum,
                    navigation.HorizontalScroll.LargeChange, navigation.HorizontalScroll.Value },
                VerticalScroll = new { navigation.VerticalScroll.Visible, navigation.VerticalScroll.Maximum,
                    navigation.VerticalScroll.LargeChange, navigation.VerticalScroll.Value },
                Children = navigation.Controls.Cast<Control>().Where(control => control.Visible).Select(control => new {
                    control.Name, control.Text, control.Bounds, control.Margin, control.Visible,
                    PreferredWidth = control.GetPreferredSize(Size.Empty).Width,
                    IntersectsViewport = navigation.ClientRectangle.IntersectsWith(control.Bounds) }).ToArray() } };
    }
    private static object DescribeGrid(TableLayoutPanel grid)
    { return new { grid.Width, grid.Height, Columns = grid.ColumnStyles.Cast<ColumnStyle>().Select(c => c.Width).ToArray(),
        ActualColumns = grid.GetColumnWidths(), Rows = grid.RowStyles.Cast<RowStyle>().Select(r => r.Height).ToArray(), ActualRows = grid.GetRowHeights() }; }
    private static void Capture(Form form, string output, string name)
    {
        form.Refresh();
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            bitmap.Save(Path.Combine(output, name + ".png"), ImageFormat.Png);
        }
    }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Instance).GetValue(target); }
    private static void Call(object target, string name) { target.GetType().GetMethod(name, Instance).Invoke(target, null); }
}
