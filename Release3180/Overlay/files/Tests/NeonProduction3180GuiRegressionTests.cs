using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

// The production Form and its real event routes own this fixture. Only the audio
// device boundary is replaced, so native UI/session acceptance does not claim
// audible output, a running game, or a standalone design-program result.
internal static class NeonProduction3180GuiRegressionTests
{
    private sealed class Preview : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> completion = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal bool Started, Disposed;
        internal int Pauses, Resumes;
        public double PositionMs { get; set; } = 4321;
        public double DurationMs { get { return 32000; } }
        public bool IsPaused { get; private set; }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken token)
        { Started = true; registration = token.Register(() => completion.TrySetCanceled()); return completion.Task; }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, CancellationToken token)
        { return PlayFromAsync(prepared, position, false, token); }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, bool paused, CancellationToken token)
        { PositionMs = position; IsPaused = paused; return PlayAsync(prepared, token); }
        public Task PauseAsync() { Pauses++; IsPaused = true; return Task.CompletedTask; }
        public Task ResumeAsync() { Resumes++; IsPaused = false; return Task.CompletedTask; }
        public Task SeekAsync(double position) { PositionMs = position; return Task.CompletedTask; }
        internal void Fail() { completion.TrySetException(new IOException("Приёмочная ошибка звукового устройства")); }
        public void Dispose() { Disposed = true; registration.Dispose(); }
    }

    private sealed class Keyboard : IKeyboardSink, IKeyboardBatchSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Interlocked.Increment(ref Calls); }
        public void KeyUp(VirtualKeyCode key) { Interlocked.Increment(ref Calls); }
        public void SendBatch(IReadOnlyList<KeyboardInput> inputs) { Interlocked.Add(ref Calls, inputs.Count); }
    }

    private static readonly List<object> Captures = new List<object>();
    private static readonly List<object> Observations = new List<object>();
    private static string output;
    private static int assertions;
    private static int failed;

    internal static void Run(Action<bool, string> check)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null)
            throw new InvalidOperationException("Production neon UI acceptance requires native Windows .NET Framework.");
        output = Environment.GetEnvironmentVariable("PIANINO_NEON3180_SCREENSHOTS");
        if (string.IsNullOrWhiteSpace(output)) throw new InvalidOperationException("A native capture evidence directory is required.");
        Directory.CreateDirectory(output); Captures.Clear(); Observations.Clear(); assertions = failed = 0;
        Action<bool, string> verify = (condition, message) =>
        { assertions++; if (!condition) failed++; check(condition, "3180 " + message); };
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        var savedDocument = Autoplayer.CaptureDocument(); var savedSink = Autoplayer.KeyboardSink;
        bool savedLoop = Autoplayer.Loop, savedAutomatic = Autoplayer.AutoTuneKeyboard; var savedMode = Autoplayer.KeyboardMode;
        var keyboard = new Keyboard(); var sessions = new List<Preview>(); GraphicalUserInterface form = null;
        bool completed = false;
        settings.DraftNotation = ""; settings.LastSongTitle = ""; settings.StartHotkey = "F2"; settings.PauseHotkey = "F3"; settings.StopHotkey = "F4";
        settings.PauseHotkeyMigrationVersion31710 = 1; Autoplayer.KeyboardSink = keyboard; Autoplayer.Loop = false;
        Autoplayer.RestoreDocument(new SongDocument());
        try
        {
            verify(Environment.UserInteractive && Application.MessageLoop && Thread.CurrentThread.GetApartmentState() == ApartmentState.STA,
                "the actual application fixture runs on an interactive native STA message loop");
            verify(StudioFonts3180.Ready && StudioFonts3180.NativeWindowsReady,
                "the embedded Manrope/Unbounded faces register for native GDI and GDI+ without installation or fallback: " + StudioFonts3180.Report);
            using (Font ui = StudioFonts3180.Regular(14))
            using (Font display = StudioFonts3180.Display(22))
                verify(ui.Name.IndexOf("Manrope", StringComparison.OrdinalIgnoreCase) >= 0
                    && display.Name.IndexOf("Unbounded", StringComparison.OrdinalIgnoreCase) >= 0,
                    "production Font objects use the approved embedded families");

            form = CreateForm();
            form.PreviewSessionFactory = () => { var session = new Preview(); sessions.Add(session); return session; };
            form.Show(); form.Activate(); SetForegroundWindow(form.Handle);
            Wait(() => form.NeonShellReady3180);
            var tabs = Field<TabControl>(form, "tabControl1");
            tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Pump(Field<Task>(form, "studioTabTransitionTask"));
            var start = Named<Button>(form, "NeonStart3180");
            var pause = Named<Button>(form, "NeonPause3180");
            var stop = Named<Button>(form, "NeonStop3180");
            var destination = Named<StudioSegment3180>(form, "NeonDestination3180");
            var method = Named<StudioSegment3180>(form, "NeonMode3180");
            var volume = Named<StudioSeekBar315>(form, "NeonVolume3180");
            verify(Named<Control>(form, "NeonStudioShell3180").Visible
                && Named<Control>(form, "NeonGlobalTransport3180").Visible
                && Named<Button>(form, "NeonOverlay3180").Text == "Оверлей нот",
                "the production shell exposes a shared transport and the explicit Оверлей нот command");
            var preservedCommands = Enumerable.Range(1, 41).Select(id => (ToolStripItem)Call(form, "NeonPreservedCommand3180", id)).ToArray();
            verify(Property<int>(form, "NeonPreservedCommandCount3180") == 41 && preservedCommands.All(item => item != null && item.Owner != null)
                && preservedCommands.Distinct().Count() == 41,
                "all 41 existing library/composition commands remain distinct, owned and reachable in the new menu structure");
            Resize(form, 1366, 768); Save(form, "main3180-empty.png");
            verify(!Autoplayer.HasPlayableSong && !start.Enabled && !pause.Enabled,
                "an empty production document cannot start or resume a composition");

            LoadFixture(form, "Приёмочная композиция 3.18.0");
            // Index 1 is the actual local-audio destination; SelectItem dispatches
            // the same SelectionChanged handler used by mouse/keyboard input.
            destination.SelectItem(1); method.SelectItem(0); Application.DoEvents();
            Resize(form, 1920, 1080); VerifyTransportBounds(form, verify); Save(form, "main3180-1920.png");
            Resize(form, 1366, 768); VerifyTransportBounds(form, verify); Save(form, "main3180-1366.png");
            verify(start.Enabled && !pause.Enabled && !stop.Enabled && destination.Enabled && method.Enabled,
                "a prepared idle score exposes one start action, editable mode and inactive pause/stop");
            start.PerformClick(); Wait(() => sessions.Count == 1 && sessions[0].Started && Activity(form) == StudioNavigationActivity3180.Playing);
            var first = sessions[0]; object firstOwner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
            string firstTitle = Property<string>(form, "NeonPlaybackTitle3180");
            verify(firstOwner != null && Property<int>(form, "NeonPlaybackOrigin3180") == 0
                && !string.IsNullOrWhiteSpace(firstTitle) && keyboard.Calls == 0,
                "the real local-preview owner captures Studio as origin and its accepted composition title without game input");
            verify(!start.Enabled && pause.Enabled && stop.Enabled && !destination.Enabled && !method.Enabled,
                "while playing, transport cannot launch a duplicate or change the accepted destination/method");
            var navigation = Field<StudioNavigationButton[]>(form, "studioNavigation");
            var rowsBefore = navigation.Select(n => n.Bounds).ToArray();
            Wait(() => Property<bool>(form, "NeonNavigationAnimationRunning3180"));
            string movingA = SaveControl(navigation[0], "navigation3180-playing-a.png");
            PumpMilliseconds(190);
            string movingB = SaveControl(navigation[0], "navigation3180-playing-b.png");
            verify(movingA != movingB && rowsBefore.SequenceEqual(navigation.Select(n => n.Bounds)),
                "actual desktop pixels animate the source badge while navigation hit targets stay fixed");

            foreach (int index in new[] { 6, 4, 3, 8, 7, 1, 5, 0 })
            {
                navigation[index].PerformClick(); Pump(Field<Task>(form, "studioTabTransitionTask")); Application.DoEvents();
                verify(tabs.SelectedIndex == index && ReferenceEquals(firstOwner, Field<CancellationTokenSource>(form, "localPreviewCancellation"))
                    && Property<int>(form, "NeonPlaybackOrigin3180") == 0 && Property<string>(form, "NeonPlaybackTitle3180") == firstTitle
                    && Activity(form) == StudioNavigationActivity3180.Playing && sessions.Count == 1 && !first.Disposed,
                    "navigation to section " + index + " keeps the actual accepted audio session, origin and title");
            }
            Save(form, "main3180-playing.png");
            double position = first.PositionMs;
            pause.PerformClick(); Wait(() => first.IsPaused && Activity(form) == StudioNavigationActivity3180.Paused);
            verify(first.Pauses == 1 && first.PositionMs == position && !start.Enabled
                && start.Text.IndexOf("Продолжить", StringComparison.OrdinalIgnoreCase) < 0 && start.Text.IndexOf("F3", StringComparison.Ordinal) < 0
                && pause.Enabled && pause.Text.IndexOf("Продолжить", StringComparison.OrdinalIgnoreCase) >= 0 && pause.Text.Contains("F3"),
                "pause freezes the existing position and leaves exactly one enabled Продолжить / F3 action");
            string pausedA = SaveControl(navigation[0], "navigation3180-paused-a.png");
            PumpMilliseconds(190);
            string pausedB = SaveControl(navigation[0], "navigation3180-paused-b.png");
            verify(!Property<bool>(form, "NeonNavigationAnimationRunning3180") && pausedA == pausedB,
                "the paused source badge has stable native pixels and no animation timer");
            Save(form, "main3180-paused.png");
            pause.PerformClick(); Wait(() => !first.IsPaused && Activity(form) == StudioNavigationActivity3180.Playing);
            verify(first.Resumes == 1 && sessions.Count == 1 && first.PositionMs == position
                && ReferenceEquals(firstOwner, Field<CancellationTokenSource>(form, "localPreviewCancellation")),
                "the real Resume button continues the same production preview owner and position");

            PressOwnedKey(volume, Keys.End); Wait(() => first.Volume >= .99f);
            verify(volume.Value == 100 && first.Volume >= .99f && sessions.Count == 1,
                "the native volume input reaches the active preview without restarting the composition");
            PressOwnedKey(volume, Keys.Home); Wait(() => first.Volume == 0);
            verify(volume.Value == 0 && first.Volume == 0 && !first.IsPaused && first.PositionMs == position,
                "zero volume mutes the active local preview without pausing or seeking it");
            ClickOwned(volume, new Point(Math.Max(1, (int)(volume.Width * .65)), Math.Max(1, volume.Height / 2)));
            Wait(() => first.Volume > .5f && first.Volume < .8f);

            form.NeonReducedMotion3180 = true; Application.DoEvents();
            string reducedA = SaveControl(navigation[0], "navigation3180-reduced-a.png");
            PumpMilliseconds(190);
            string reducedB = SaveControl(navigation[0], "navigation3180-reduced-b.png");
            verify(!Property<bool>(form, "NeonNavigationAnimationRunning3180") && reducedA == reducedB
                && Activity(form) == StudioNavigationActivity3180.Playing && !first.IsPaused
                && ReferenceEquals(firstOwner, Field<CancellationTokenSource>(form, "localPreviewCancellation")),
                "Reduced Motion freezes only animation and preserves the real playing session and status");
            Save(form, "main3180-reduced-motion.png");
            form.NeonReducedMotion3180 = false; Wait(() => Property<bool>(form, "NeonNavigationAnimationRunning3180"));
            stop.PerformClick(); Wait(() => first.Disposed && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null
                && Activity(form) == StudioNavigationActivity3180.None && start.Enabled && !stop.Enabled);
            verify(!Property<bool>(form, "NeonNavigationAnimationRunning3180") && !pause.Enabled && !stop.Enabled
                && destination.Enabled && method.Enabled,
                "Stop clears accepted playback state and returns the actual transport to editable idle mode");

            start.PerformClick(); Wait(() => sessions.Count == 2 && sessions[1].Started && Activity(form) == StudioNavigationActivity3180.Playing);
            object nextOwner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
            string nextTitle = Property<string>(form, "NeonPlaybackTitle3180");
            bool staleStart = (bool)Call(form, "NeonSessionStarted3180", firstOwner, 6, "Поздний устаревший сеанс", true, false);
            bool staleEnd = (bool)Call(form, "NeonSessionEnded3180", firstOwner, false, true, "Позднее завершение старого сеанса");
            verify(!staleStart && !staleEnd && !ReferenceEquals(firstOwner, nextOwner) && ReferenceEquals(nextOwner, Field<CancellationTokenSource>(form, "localPreviewCancellation"))
                && Property<int>(form, "NeonPlaybackOrigin3180") == 0 && Property<string>(form, "NeonPlaybackTitle3180") == nextTitle
                && Activity(form) == StudioNavigationActivity3180.Playing,
                "callbacks from a disposed previous CTS can neither relabel nor end a replacement session");
            sessions[1].Fail(); Wait(() => sessions[1].Disposed && Activity(form) == StudioNavigationActivity3180.Error && start.Enabled);
            verify(!Property<bool>(form, "NeonNavigationAnimationRunning3180") && Property<int>(form, "NeonPlaybackOrigin3180") == 0
                && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null,
                "a real owned preview failure terminates audio and leaves a static error at its original source");
            Save(form, "main3180-error.png");
            start.PerformClick(); Wait(() => sessions.Count == 3 && sessions[2].Started && Activity(form) == StudioNavigationActivity3180.Playing);
            verify(!sessions[2].Disposed && sessions[2].Pauses == 0,
                "an explicit new start after an error creates a fresh active owner");
            stop.PerformClick(); Wait(() => sessions[2].Disposed && Activity(form) == StudioNavigationActivity3180.None);
            form.NeonReducedMotion3180 = true;
            string preference = Property<string>(form, "NeonPreferencePath3180");
            var savedPreference = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(preference));
            verify(Path.GetFileName(preference) == "neon-ui3180.json" && Convert.ToBoolean(savedPreference["ReducedMotion"]),
                "new motion preference persists independently of the legacy interface.json format");
            DisposeForm(form); form = null;
            using (var reopened = CreateForm())
            {
                verify(reopened.NeonShellReady3180 && reopened.NeonReducedMotion3180,
                    "a fresh actual production Form restores the saved Reduced Motion preference");
                DisposeForm(reopened);
            }
            verify(keyboard.Calls == 0 && sessions.All(s => s.Disposed),
                "all owned audio sessions retire and no tested local action sends game keyboard input");
            completed = true;
        }
        finally
        {
            if (form != null) DisposeForm(form);
            Autoplayer.FocusValidator = null; Autoplayer.PauseForOwnerFocus31710 = null;
            Autoplayer.KeyboardSink = savedSink; Autoplayer.RestoreDocument(savedDocument); Autoplayer.Loop = savedLoop;
            Autoplayer.KeyboardMode = savedMode; Autoplayer.AutoTuneKeyboard = savedAutomatic;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
            var report = new { schema = "pianino-neon-production-ui3180-v1", passed = completed && failed == 0,
                checks = assertions, failures = failed, native_windows = true, actual_application_form = true,
                application_sha256 = HashFile(typeof(GraphicalUserInterface).Assembly.Location),
                application_version = typeof(GraphicalUserInterface).Assembly.GetName().Version.ToString(),
                capture_method = "owned native HWND desktop CopyFromScreen", audio_boundary = "owned ILocalPreviewTransport fixture",
                real_game = false, real_audio_device = false, real_keyboard_output = false,
                fonts = StudioFonts3180.Report, captures = Captures, observations = Observations };
            File.WriteAllText(Path.Combine(output, "neon-production-ui3180.json"), new JavaScriptSerializer().Serialize(report), new UTF8Encoding(false));
        }
    }

    private static GraphicalUserInterface CreateForm()
    {
        var form = new GraphicalUserInterface(); Set(form, "onlineAutomaticEnabled", false);
        Field<GlobalKeyboardHook>(form, "gkh").Dispose();
        form.StartPosition = FormStartPosition.Manual; form.WindowState = FormWindowState.Normal; form.Location = Point.Empty;
        return form;
    }

    private static void LoadFixture(GraphicalUserInterface form, string title)
    {
        var notes = new List<TimedNoteEvent>();
        for (int group = 0; group < 16; group++)
            foreach (int offset in new[] { 0, 4, 7 })
            {
                int pitch = 48 + offset + (group % 4 == 3 ? 5 : 0); char character;
                if (!PianoKeyboardLayout.TryGetCharacter(pitch, out character)) throw new InvalidOperationException("Invalid owned score pitch.");
                notes.Add(new TimedNoteEvent { StartMs = group * 2000, DurationMs = 1300, MidiNoteNumber = pitch, Character = character, Velocity = 85 });
            }
        Autoplayer.RestoreDocument(new SongDocument { Notes = SongDocumentCodec.BuildTimedNotation(notes), TimedNotes = notes,
            DurationMs = 32000, TimingReferenceNormalMs = 200, MidiSourceName = title });
        Set(form, "lastLoadedSongTitle", title); form.UpdateEverything(); Application.DoEvents();
    }

    private static void VerifyTransportBounds(GraphicalUserInterface form, Action<bool, string> check)
    {
        Control transport = Named<Control>(form, "NeonGlobalTransport3180");
        var names = new[] { "NeonStart3180", "NeonPause3180", "NeonStop3180", "NeonDestination3180", "NeonMode3180", "NeonVolume3180", "NeonPlaybackTime3180" };
        var controls = names.Select(name => Named<Control>(form, name)).ToArray();
        Rectangle client = form.RectangleToScreen(form.ClientRectangle);
        check(controls.All(control => control.Visible && control.Width > 0 && control.Height > 0
            && client.Contains(control.RectangleToScreen(control.ClientRectangle))),
            "all primary transport hit targets stay inside the native client at " + form.Width + "×" + form.Height);
        var buttons = controls.Take(3).Select(c => c.RectangleToScreen(c.ClientRectangle)).ToArray();
        check(!buttons[0].IntersectsWith(buttons[1]) && !buttons[1].IntersectsWith(buttons[2]) && !buttons[0].IntersectsWith(buttons[2]),
            "Start/Pause/Stop remain distinct reachable targets at " + form.Width + "×" + form.Height);
    }

    private static void Resize(Form form, int width, int height)
    {
        if (!Screen.PrimaryScreen.Bounds.Contains(new Rectangle(0, 0, width, height)))
            throw new InvalidOperationException("Native desktop is too small for the requested production capture.");
        form.WindowState = FormWindowState.Normal; form.Location = Point.Empty; form.Size = new Size(width, height);
        form.PerformLayout(); form.Invalidate(true); form.Update(); PumpMilliseconds(130);
        if (form.Width != width || form.Height != height) throw new InvalidOperationException("The real Form rejected the requested capture size.");
    }

    private static void Save(GraphicalUserInterface form, string name)
    {
        SaveRectangle(form.Bounds, name);
        Observations.Add(new { screenshot = name, selected_section = Field<TabControl>(form, "tabControl1").SelectedIndex,
            source = Property<int>(form, "NeonPlaybackOrigin3180"), activity = Activity(form).ToString(),
            animation_running = Property<bool>(form, "NeonNavigationAnimationRunning3180"), reduced_motion = form.NeonReducedMotion3180 });
    }
    private static string SaveControl(Control control, string name)
    { return SaveRectangle(control.RectangleToScreen(control.ClientRectangle), name); }
    private static string SaveRectangle(Rectangle bounds, string name)
    {
        Application.DoEvents(); DwmFlush();
        if (bounds.Width <= 0 || bounds.Height <= 0 || !Screen.PrimaryScreen.Bounds.Contains(bounds))
            throw new InvalidOperationException("Owned capture rectangle is outside the verified native desktop.");
        string path = Path.Combine(output, name);
        using (var bitmap = new Bitmap(bounds.Width, bounds.Height, PixelFormat.Format32bppArgb))
        using (var graphics = Graphics.FromImage(bitmap))
        { graphics.CopyFromScreen(bounds.Location, Point.Empty, bounds.Size, CopyPixelOperation.SourceCopy); bitmap.Save(path, ImageFormat.Png); }
        string hash = HashFile(path); Captures.Add(new { file = name, sha256 = hash, width = bounds.Width, height = bounds.Height }); return hash;
    }
    private static void PressOwnedKey(Control control, Keys key)
    { control.Focus(); SendMessage(control.Handle, 0x100, (IntPtr)(int)key, IntPtr.Zero); SendMessage(control.Handle, 0x101, (IntPtr)(int)key, IntPtr.Zero); Application.DoEvents(); }
    private static void ClickOwned(Control control, Point point)
    {
        int packed = (point.Y << 16) | (point.X & 0xffff);
        SendMessage(control.Handle, 0x201, (IntPtr)1, (IntPtr)packed); SendMessage(control.Handle, 0x202, IntPtr.Zero, (IntPtr)packed); Application.DoEvents();
    }
    private static StudioNavigationActivity3180 Activity(GraphicalUserInterface form)
    { return Property<StudioNavigationActivity3180>(form, "NeonPlaybackActivity3180"); }
    private static T Named<T>(Control parent, string name) where T : Control
    {
        if (parent.Name == name) return parent as T ?? throw new InvalidOperationException("Unexpected production control type: " + name);
        foreach (Control control in parent.Controls)
        { T found = FindNamed<T>(control, name); if (found != null) return found; }
        throw new InvalidOperationException("Production control is missing: " + name);
    }
    private static T FindNamed<T>(Control control, string name) where T : Control
    {
        if (control.Name == name) return control as T ?? throw new InvalidOperationException("Unexpected production control type: " + name);
        foreach (Control child in control.Controls) { var found = FindNamed<T>(child, name); if (found != null) return found; }
        return null;
    }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(target, value); }
    private static T Property<T>(object target, string name)
    { return (T)target.GetType().GetProperty(name, BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance).GetValue(target, null); }
    private static object Call(object target, string name, params object[] arguments)
    { return target.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance).Invoke(target, arguments); }
    private static void Pump(Task task) { if (task != null) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); } }
    private static void Wait(Func<bool> predicate)
    {
        var watch = Stopwatch.StartNew();
        while (!predicate()) { Application.DoEvents(); Thread.Sleep(2); if (watch.ElapsedMilliseconds > 15000) throw new TimeoutException("Production neon acceptance operation timed out."); }
        Application.DoEvents();
    }
    private static void PumpMilliseconds(int milliseconds)
    { var watch = Stopwatch.StartNew(); while (watch.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(2); } }
    private static string HashFile(string path)
    { using (var hash = SHA256.Create()) using (var stream = File.OpenRead(path)) return string.Concat(hash.ComputeHash(stream).Select(b => b.ToString("x2"))); }
    private static void DisposeForm(GraphicalUserInterface form)
    {
        if (form.IsDisposed) return;
        Pump((Task)Call(form, "StopManagedPlaybackAsync"));
        Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
        Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
        Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
        Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose(); form.Hide(); form.Dispose();
    }
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr handle);
    [DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr handle, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("dwmapi.dll")] private static extern int DwmFlush();
}
