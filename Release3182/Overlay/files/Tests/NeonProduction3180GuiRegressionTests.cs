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
        internal void Complete() { PositionMs = DurationMs; completion.TrySetResult(true); }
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

    private sealed class ManualAudio : IManualPianoAudio31710
    {
        private readonly TaskCompletionSource<bool> ended = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal bool Started, Disposed;
        public Task Ready { get { return Task.CompletedTask; } }
        public float Volume { get; set; }
        public Task RunAsync(CancellationToken cancellation)
        { Started = true; registration = cancellation.Register(() => ended.TrySetResult(true)); return ended.Task; }
        public void NoteOn(int key, int pitch) { }
        public void NoteOff(int key) { }
        public void Silence() { }
        public void Dispose() { Disposed = true; registration.Dispose(); ended.TrySetResult(true); }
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
        int savedTextScale = StudioTheme.TextScalePercent; bool savedCompact = StudioTheme.Compact;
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
            CaptureOwnedMenus(form);
            VerifyScrollAndFocus3181(form, verify);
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
                if (index == 1) Save(form, "settings3180.png");
                if (index == 7) Save(form, "preview3180.png");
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
                && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null
                && !Field<bool>(form, "neonStartPending3180"),
                "a real owned preview failure terminates audio and leaves a static error at its original source");
            navigation[1].PerformClick(); Pump(Field<Task>(form, "studioTabTransitionTask"));
            navigation[0].PerformClick(); Pump(Field<Task>(form, "studioTabTransitionTask"));
            Call(form, "RefreshNeonPlayback3180");
            verify(Activity(form) == StudioNavigationActivity3180.Error && start.Enabled && sessions.Count == 2
                && Property<int>(form, "NeonPlaybackOrigin3180") == 0 && Property<string>(form, "NeonPlaybackTitle3180") == nextTitle
                && Named<Control>(form, "NeonNowPlaying3180").AccessibleName.Contains(nextTitle)
                && Named<StudioSeekBar315>(form, "NeonSeek3180").Value == 0,
                "the completed shared Start finally and later page refreshes preserve the real source error until a new intent");
            Save(form, "main3180-error.png");
            start.PerformClick(); Wait(() => sessions.Count == 3 && sessions[2].Started && Activity(form) == StudioNavigationActivity3180.Playing);
            verify(!sessions[2].Disposed && sessions[2].Pauses == 0,
                "an explicit new start after an error creates a fresh active owner");
            object completingOwner = Field<CancellationTokenSource>(form, "localPreviewCancellation");
            string completingTitle = Property<string>(form, "NeonPlaybackTitle3180");
            sessions[2].Complete();
            Wait(() => sessions[2].Disposed && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null
                && !Field<bool>(form, "neonStartPending3180") && start.Enabled);
            Call(form, "RefreshNeonPlayback3180");
            verify(Activity(form) == StudioNavigationActivity3180.None && !stop.Enabled && !pause.Enabled
                && Named<StudioSeekBar315>(form, "NeonSeek3180").Value == 1000
                && Named<Label>(form, "NeonPlaybackTime3180").Text == "0:32 / 0:32"
                && Named<Control>(form, "NeonNowPlaying3180").AccessibleName.Contains(completingTitle),
                "natural completion through the actual shared Start preserves the disposed session's full 32-second result after its finally");
            start.PerformClick(); Wait(() => sessions.Count == 4 && sessions[3].Started && Activity(form) == StudioNavigationActivity3180.Playing);
            verify(!ReferenceEquals(completingOwner, Field<CancellationTokenSource>(form, "localPreviewCancellation"))
                && !sessions[3].Disposed && Named<StudioSeekBar315>(form, "NeonSeek3180").Value < 1000
                && Named<Label>(form, "NeonPlaybackTime3180").Text != "0:32 / 0:32",
                "a new accepted shared Start retires the previous full terminal snapshot and displays its own live position");
            stop.PerformClick(); Wait(() => sessions[3].Disposed && Activity(form) == StudioNavigationActivity3180.None);
            // Preserve the accepted request across a later Stop, as an awaited
            // composition import would. The production wrapper must reject it
            // before switching pages or allocating any playback controller.
            navigation[1].PerformClick(); Pump(Field<Task>(form, "studioTabTransitionTask"));
            var order = Field<StudioShortcutOrder3123>(form, "studioShortcutOrder3123");
            long obsoleteStart = order.CaptureStart(); order.RecordStop();
            int selectedBefore = tabs.SelectedIndex, destinationBefore = destination.SelectedIndex, methodBefore = method.SelectedIndex;
            IntPtr targetBefore = Field<IntPtr>(form, "selectedKeyboardTarget");
            int sessionsBefore = sessions.Count; string notationBefore = Autoplayer.CurrentNotation;
            Pump((Task)Call(form, "StartNeonPlaybackWithOrder3180Async", obsoleteStart, form.Handle));
            verify(sessions.Count == sessionsBefore && Field<CancellationTokenSource>(form, "localPreviewCancellation") == null
                && Field<CancellationTokenSource>(form, "manualPianoCancellation31710") == null
                && Field<CancellationTokenSource>(form, "playbackCancellation") == null
                && !Field<bool>(form, "neonStartPending3180") && Activity(form) == StudioNavigationActivity3180.None
                && tabs.SelectedIndex == selectedBefore && destination.SelectedIndex == destinationBefore && method.SelectedIndex == methodBefore
                && Field<IntPtr>(form, "selectedKeyboardTarget") == targetBefore && Autoplayer.CurrentNotation == notationBefore && keyboard.Calls == 0,
                "a captured start invalidated by a later Stop cannot allocate playback, change route/target or replace the score");
            VerifyResponsiveViewports(form, verify);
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
            StudioTheme.SetTextScale(savedTextScale); StudioTheme.Compact = savedCompact;
            foreach (var setting in savedSettings) setting.Key.SetValue(settings, setting.Value, null);
            var report = new { schema = "pianino-neon-production-ui3180-v1", passed = completed && failed == 0,
                checks = assertions, failures = failed, native_windows = true, actual_application_form = true,
                application_sha256 = HashFile(typeof(GraphicalUserInterface).Assembly.Location),
                application_version = typeof(GraphicalUserInterface).Assembly.GetName().Version.ToString(),
                capture_method = "owned native HWND desktop CopyFromScreen", audio_boundary = "owned ILocalPreviewTransport and IManualPianoAudio31710 fixtures",
                real_game = false, real_audio_device = false, real_keyboard_output = false, composition_data = "owned synthetic acceptance fixture",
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

    private static void VerifyScrollAndFocus3181(GraphicalUserInterface form, Action<bool, string> check)
    {
        using (var fixture = new Form { Text = "Neon 3.18.1 native scroll fixture",
            StartPosition = FormStartPosition.Manual, Location = new Point(60, 60), ClientSize = new Size(460, 240) })
        using (var viewport = new Panel { AutoScroll = true, Bounds = new Rectangle(10, 10, 210, 210) })
        using (var list = new ListBox { Bounds = new Rectangle(240, 10, 210, 210), IntegralHeight = false })
        {
            viewport.Controls.Add(new Label { Text = "Native scrolling", Location = new Point(0, 0), AutoSize = true });
            viewport.Controls.Add(new Label { Text = "Far end", Location = new Point(340, 580), AutoSize = true });
            viewport.AutoScrollMinSize = new Size(410, 650);
            for (int i = 0; i < 80; i++) list.Items.Add("Owned composition " + i);
            fixture.Controls.Add(viewport); fixture.Controls.Add(list);
            StudioTheme.Apply(fixture);
            fixture.Show(form); fixture.Activate(); Application.DoEvents(); PumpMilliseconds(100);
            Rectangle v, h, l;
            bool verticalBar = StudioScrollChrome3181.TryGetScreenBounds(viewport, true, out v);
            bool horizontalBar = StudioScrollChrome3181.TryGetScreenBounds(viewport, false, out h);
            bool nativeBars = verticalBar && horizontalBar;
            bool listBar = StudioScrollChrome3181.TryGetScreenBounds(list, true, out l);
            check(nativeBars && listBar && fixture.Bounds.Contains(v) && fixture.Bounds.Contains(h) && fixture.Bounds.Contains(l),
                "3181 scroll skin uses the three existing native scrollbar rectangles");
            SendMessage(viewport.Handle, 0x115, (IntPtr)1, IntPtr.Zero);
            SendMessage(viewport.Handle, 0x114, (IntPtr)1, IntPtr.Zero);
            list.TopIndex = 12; list.SelectedIndex = 13;
            PressOwnedKey(list, Keys.Down);
            Application.DoEvents(); PumpMilliseconds(60);
            check(viewport.AutoScrollPosition.X < 0 && viewport.AutoScrollPosition.Y < 0
                && list.TopIndex >= 12 && list.SelectedIndex == 14 && list.Focused,
                "3181 original native horizontal/vertical scroll and keyboard selection remain functional");
            // Repaint through the native non-client route, then sample the actual
            // desktop. A standard white Windows scrollbar fails this assertion.
            SendMessage(viewport.Handle, 0x85, (IntPtr)1, IntPtr.Zero);
            SendMessage(list.Handle, 0x85, (IntPtr)1, IntPtr.Zero);
            Application.DoEvents(); DwmFlush();
            bool DarkRail(Rectangle rect)
            {
                if (rect.IsEmpty) return false;
                using (var image = new Bitmap(rect.Width, rect.Height))
                using (var g = Graphics.FromImage(image))
                {
                    g.CopyFromScreen(rect.Location, Point.Empty, rect.Size);
                    int dark = 0, color = 0;
                    for (int y = 0; y < rect.Height; y++)
                        for (int x = 0; x < rect.Width; x++)
                        {
                            var pixel = image.GetPixel(x, y);
                            if (pixel.R < 145 && pixel.G < 190 && pixel.B < 210) dark++;
                            if (pixel.G > 75 && pixel.B > 100 && pixel.B > pixel.R + 15) color++;
                        }
                    return dark > rect.Width * rect.Height * .80 && color > 8;
                }
            }
            check(nativeBars && listBar && DarkRail(v) && DarkRail(h) && DarkRail(l),
                "3181 live native scrollbars have dark rails and colored thumbs after scrolling");
            using (var image = new Bitmap(220, 48))
            using (var g = Graphics.FromImage(image))
            {
                g.Clear(StudioTheme.Panel);
                StudioFocus3181.DrawItem(new DrawItemEventArgs(g, StudioTheme.BodyFont, new Rectangle(0, 0, 220, 48),
                    0, DrawItemState.Focus | DrawItemState.Selected));
                int continuous = 0;
                for (int x = 20; x < 200; x++)
                {
                    bool bright = false;
                    for (int y = 0; y < 5; y++) { var p = image.GetPixel(x, y); bright |= p.B > 100 && p.R > 70; }
                    if (bright) continuous++;
                }
                check(continuous >= 174, "3181 keyboard-focus outline has a continuous accent rather than a dotted XOR pattern");
            }
            SaveRectangle(fixture.Bounds, "scroll-focus3181-native.png");
            var owned = StudioListScrollHost3182.Wrap(list, true);
            Application.DoEvents(); PumpMilliseconds(100);
            var rail = owned.Rail3182;
            Rectangle native;
            bool nativeVisible = StudioScrollChrome3181.TryGetScreenBounds(list, true, out native);
            check(rail.Visible && (!nativeVisible || !owned.Viewport3182.RectangleToScreen(owned.Viewport3182.ClientRectangle).IntersectsWith(native)),
                "3182 original native scrollbar is clipped outside the owned library viewport");
            int initial = list.TopIndex;
            Rectangle thumb = owned.Thumb3182;
            int dragX = thumb.Left + thumb.Width / 2, dragY = thumb.Top + thumb.Height / 2;
            int down = (dragY << 16) | (dragX & 0xffff);
            SendMessage(rail.Handle, 0x201, (IntPtr)1, (IntPtr)down);
            int move = ((rail.Height - Math.Max(5, thumb.Height / 2)) << 16) | (dragX & 0xffff);
            SendMessage(rail.Handle, 0x200, (IntPtr)1, (IntPtr)move);
            Application.DoEvents(); DwmFlush();
            check(rail.Capture && list.TopIndex > initial && DarkRail(rail.RectangleToScreen(rail.ClientRectangle)),
                "3182 dragging the real owned thumb scrolls native list data and never exposes the white Windows bar");
            SaveRectangle(fixture.Bounds, "scroll-drag3182-native.png");
            SendMessage(rail.Handle, 0x202, IntPtr.Zero, (IntPtr)move);
            Application.DoEvents();
            check(!rail.Capture, "3182 scrollbar releases mouse capture");
            list.SelectedIndex = Math.Min(78, list.TopIndex + 1);
            int selected = list.SelectedIndex;
            PressOwnedKey(list, Keys.Down);
            check(list.SelectedIndex == selected + 1 && list.Focused,
                "3182 keyboard navigation still acts on the original list after dragging");
            fixture.Close();
        }
        form.Activate(); SetForegroundWindow(form.Handle); Application.DoEvents();
    }

    private static void VerifyTransportBounds(GraphicalUserInterface form, Action<bool, string> check)
    {
        VerifyRepeatedThemeRoles(form, check);
        Control transport = Named<Control>(form, "NeonGlobalTransport3180");
        var names = new[] { "NeonStart3180", "NeonPause3180", "NeonStop3180", "NeonDestination3180", "NeonMode3180", "NeonVolume3180", "NeonPlaybackTime3180" };
        var controls = names.Select(name => Named<Control>(form, name)).ToArray();
        Rectangle client = form.RectangleToScreen(form.ClientRectangle);
        check(controls.All(control => control.Visible && control.Width > 0 && control.Height > 0
            && client.Contains(control.RectangleToScreen(control.ClientRectangle))
            && VisibleRectangle(control) == control.RectangleToScreen(control.ClientRectangle)),
            "all primary transport hit targets stay inside the native client at " + form.Width + "×" + form.Height);
        var prepare = Named<Button>(form, "StudioPrepareGame3175");
        var parameters = Named<Button>(form, "CompositionSettingsButton");
        var overlay = Named<Button>(form, "NeonOverlay3180");
        var selectGame = Field<Button>(form, "selectGameWindowButton");
        var destination = Named<StudioSegment3180>(form, "NeonDestination3180");
        int originalDestination = destination.SelectedIndex;
        bool validHero = true; string diagnostic = "";
        foreach (int route in new[] { 0, 1 })
        {
            destination.SelectItem(route); Application.DoEvents();
            var heroActions = route == 0 ? new[] { prepare, parameters, overlay, selectGame } : new[] { prepare, parameters, overlay };
            validHero &= selectGame.Visible == (route == 0)
                && heroActions.All(c => c.Visible && VisibleRectangle(c) == c.RectangleToScreen(c.ClientRectangle))
                && heroActions.SelectMany((a, i) => heroActions.Skip(i + 1).Select(b => !a.Bounds.IntersectsWith(b.Bounds))).All(x => x)
                && prepare.Parent == parameters.Parent && prepare.Right <= parameters.Left
                && heroActions.All(CatalogUi3180Fixture.CaptionFits);
            diagnostic += "; route=" + route + " " + string.Join(" | ", heroActions.Select(c => c.Name + " " + c.Bounds + "/visible=" + c.Visible));
        }
        destination.SelectItem(originalDestination); Application.DoEvents();
        check(validHero, "3181 Prepare stays next to Parameters; all game and local route actions fit without overlap" + diagnostic);
        var buttons = controls.Take(3).Select(c => c.RectangleToScreen(c.ClientRectangle)).ToArray();
        check(!buttons[0].IntersectsWith(buttons[1]) && !buttons[1].IntersectsWith(buttons[2]) && !buttons[0].IntersectsWith(buttons[2]),
            "Start/Pause/Stop remain distinct reachable targets at " + form.Width + "×" + form.Height);
        Control library = Named<Control>(form, "NeonLibrary3180");
        bool restoreHidden = !library.Visible;
        if (restoreHidden) Named<Button>(form, "NeonLibraryToggle3180").PerformClick();
        Application.DoEvents();
        var part = Named<StudioButton>(form, "NeonPartActions3180"); var collection = Named<StudioButton>(form, "NeonCollection3180");
        using (var partGraphics = part.CreateGraphics())
        using (var collectionGraphics = collection.CreateGraphics())
        {
            var first = part.GetContentLayout3151(partGraphics); var second = collection.GetContentLayout3151(collectionGraphics);
            check(part.Visible && collection.Visible && first.HasIcon && second.HasIcon
                && part.ClientRectangle.Contains(first.IconBounds) && collection.ClientRectangle.Contains(second.IconBounds),
                "both icon-only More actions retain an actual drawable icon at " + form.Width + "×" + form.Height + "/" + StudioTheme.TextScalePercent + "%");
        }
        if (restoreHidden) Named<Button>(form, "NeonLibraryToggle3180").PerformClick();
        Application.DoEvents();
        var tracks = Field<Button>(form, "musicWorkspaceButton");
        var cover = Field<PictureBox>(form, "MainSongCoverPictureBox");
        check(tracks.Visible && cover.Visible && tracks.Width > 0 && cover.Width > 0
            && ReferenceEquals(tracks.Parent, Named<Control>(form, "NeonScore3180"))
            && ReferenceEquals(cover.Parent, Named<Control>(form, "NeonCompositionHeader3180"))
            && VisibleRectangle(tracks) == tracks.RectangleToScreen(tracks.ClientRectangle)
            && VisibleRectangle(cover) == cover.RectangleToScreen(cover.ClientRectangle),
            "the real Tracks command and cover remain visible in their current owners after native size/font refresh at "
                + form.Width + "×" + form.Height + "/" + StudioTheme.TextScalePercent + "%");
        VerifyHeroOwner3182(form, check);
    }

    private static IEnumerable<StudioActionRow3122> ActionRows3182(Control root)
    {
        foreach (Control child in root.Controls)
        {
            var row = child as StudioActionRow3122;
            if (row != null) yield return row;
            foreach (var nested in ActionRows3182(child)) yield return nested;
        }
    }

    private static void VerifyHeroOwner3182(GraphicalUserInterface form, Action<bool, string> check)
    {
        var hero = Named<Control>(form, "NeonCompositionHeader3180");
        var cover = Field<PictureBox>(form, "MainSongCoverPictureBox");
        var title = Named<Label>(form, "NeonSongTitle3180");
        var metadata = Named<Label>(form, "NeonSongMetadata3180");
        var prepare = Named<Button>(form, "StudioPrepareGame3175");
        var parameters = Named<Button>(form, "CompositionSettingsButton");
        var overlay = Named<Button>(form, "NeonOverlay3180");
        var select = Field<Button>(form, "selectGameWindowButton");
        var row = ActionRows3182(form).SingleOrDefault(r => Field<Control[]>(r, "items").Contains(prepare));
        check(row != null && prepare.Parent == hero && !ReferenceEquals(row, prepare.Parent),
            "3182 preparation command is adopted from the retained transport row");
        if (row == null) return;
        var owned = new Control[] { cover, title, metadata, prepare, parameters, overlay, select }.Where(c => c.Visible).ToArray();
        var original = owned.Select(c => c.Bounds).ToArray();
        // Force exactly the old late layout pass that used to reposition the
        // adopted preparation button at the left of the hero during playback.
        row.PerformLayout();
        bool unchanged = owned.Select(c => c.Bounds).SequenceEqual(original);
        string previousCaption = prepare.Text;
        try
        {
            prepare.Text = "Подготовить к игре";
            row.PerformLayout();
            prepare.Text = previousCaption + " ";
            row.PerformLayout();
            unchanged &= owned.Select(c => c.Bounds).SequenceEqual(original);
        }
        finally { prepare.Text = previousCaption; }
        row.PerformLayout();
        unchanged &= owned.Select(c => c.Bounds).SequenceEqual(original);
        check(unchanged, "3182 legacy action-row layout and changed command captions cannot move adopted hero controls");
        check(owned.All(c => c.Parent == hero && hero.ClientRectangle.Contains(c.Bounds))
            && owned.SelectMany((a, i) => owned.Skip(i + 1).Select(b => !a.Bounds.IntersectsWith(b.Bounds))).All(x => x),
            "3182 cover, title, metadata and visible actions occupy disjoint contained rectangles after late layout at "
                + form.Width + "×" + form.Height + "/" + StudioTheme.TextScalePercent + "%: "
                + string.Join("; ", owned.Select(c => c.Name + "=" + c.Bounds)));
        Save(form, "hero3182-" + form.Width + "-" + form.Height + "-" + StudioTheme.TextScalePercent + ".png");
    }

    private static void VerifyRepeatedThemeRoles(GraphicalUserInterface form, Action<bool, string> check)
    {
        var names = new[] { "NeonBrand3180", "NeonSongTitle3180", "NeonBrandSubtitle3180",
            "NeonMusicGroup3180", "NeonToolsGroup3180", "NeonTargetCaption3180", "NeonSongMetadata3180" };
        float[] sizes = { 19, 28, 10, 10, 10, 10, 14 };
        var labels = names.Select(name => Named<Label>(form, name)).ToArray();
        StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39"); Application.DoEvents();
        var originalFonts = labels.Select(label => label.Font).ToArray();
        StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39"); Application.DoEvents();
        float scale = form.DeviceDpi / 96f * StudioTheme.TextScalePercent / 100f;
        bool fontsCorrect = labels.Select((label, index) =>
            label.Font.Name.IndexOf(index < 2 ? "Unbounded" : "Manrope", StringComparison.OrdinalIgnoreCase) >= 0
            && label.Font.Unit == GraphicsUnit.Pixel && Math.Abs(label.Font.Size - sizes[index] * scale) < .02f
            && ReferenceEquals(label.Font, originalFonts[index])).All(value => value);
        int idleFontEvents = 0; EventHandler changed = (sender, args) => idleFontEvents++;
        foreach (var label in labels) label.FontChanged += changed;
        try { for (int repeat = 0; repeat < 20; repeat++) { form.PerformLayout(); Call(form, "ArrangeNeonStudio3180"); } }
        finally { foreach (var label in labels) label.FontChanged -= changed; }
        check(fontsCorrect && idleFontEvents == 0
            && labels.Select((label, index) => ReferenceEquals(label.Font, originalFonts[index])).All(value => value),
            "reapplying the real theme at unchanged scale retains Unbounded 19/28, Manrope captions and owned font instances without idle font churn at "
                + form.Width + "×" + form.Height + "/" + StudioTheme.TextScalePercent + "%"
                + "; " + string.Join(";", labels.Select(label => label.Name + "=" + label.Font.Name + "/" + label.Font.Size + "/" + label.Font.Unit)));
        var surfaces = new[] { "NeonStudioShell3180", "NeonHeader3180", "NeonNavigation3180", "NeonHome3180", "NeonCompositionHeader3180" };
        check(surfaces.All(name => Named<Control>(form, name).BackColor == StudioTheme.Background)
            && Field<Control>(form, "playlistSearchHost3140").BackColor == StudioTheme.Background
            && labels[0].ForeColor == StudioTheme.Text && labels[1].ForeColor == StudioTheme.Text
            && labels[2].ForeColor == StudioTheme.AccentSecondary
            && labels.Skip(3).All(label => label.ForeColor == StudioTheme.Muted)
            && Named<Label>(form, "NeonLibraryCount3180").ForeColor == StudioTheme.Accent,
            "reapplying theme/density preserves the approved shell backgrounds and muted/accent foreground roles at "
                + form.Width + "×" + form.Height + "/" + StudioTheme.TextScalePercent + "%");
    }

    private static void CaptureOwnedMenus(GraphicalUserInterface form)
    {
        var library = Field<PlaylistLibrary>(form, "playlistLibrary");
        var entry = library.AddDocument(Autoplayer.CaptureDocument(), "Приёмочная композиция 3.18.0", "", "Ноты", null, CancellationToken.None);
        Call(form, "RefreshPlaylistSongsList"); Pump(form.PendingPlaylistView311);
        Call(form, "SelectPlaylistId", entry.Id); Pump(form.PendingPlaylistView311);
        var list = Field<ListBox>(form, "PlaylistSongsListBox");
        if (list.SelectedIndex < 0) throw new InvalidOperationException("The owned composition fixture is not selected for native menu capture.");
        var composition = Field<ContextMenuStrip>(form, "playlistActionsMenu");
        Rectangle row = list.GetItemRectangle(list.SelectedIndex);
        composition.Show(list, new Point(Math.Min(25, Math.Max(0, list.Width - 1)), row.Bottom));
        Wait(() => composition.Visible); PumpMilliseconds(80);
        SaveRectangle(Rectangle.Union(form.Bounds, composition.Bounds), "composition-menu3180.png"); composition.Close();
        Named<Button>(form, "NeonCollection3180").PerformClick();
        var collection = Field<ContextMenuStrip>(form, "playlistCollectionsMenu");
        Wait(() => collection.Visible); PumpMilliseconds(80);
        SaveRectangle(Rectangle.Union(form.Bounds, collection.Bounds), "collection-menu3180.png"); collection.Close();
        Application.DoEvents();
    }

    private static void VerifyResponsiveViewports(GraphicalUserInterface form, Action<bool, string> check)
    {
        var tabs = Field<TabControl>(form, "tabControl1");
        var destination = Named<StudioSegment3180>(form, "NeonDestination3180");
        var method = Named<StudioSegment3180>(form, "NeonMode3180");
        var start = Named<Button>(form, "NeonStart3180"); var stop = Named<Button>(form, "NeonStop3180");
        var audio = new List<ManualAudio>();
        var platform = new KeyboardHookTestPlatform();
        using (var hook = new GlobalKeyboardHook(platform))
        {
            Set(form, "gkh", hook);
            form.ManualPianoAudioFactory31710 = () => { var value = new ManualAudio(); audio.Add(value); return value; };
            foreach (var profile in new[] { new[] { 1366, 768, 125 }, new[] { 1024, 640, 100 }, new[] { 1024, 640, 125 } })
            {
                int width = profile[0], height = profile[1], percent = profile[2];
                Call(form, "OpenSettingsSection311", "interface"); Pump(Field<Task>(form, "studioTabTransitionTask"));
                Field<ComboBox>(form, "settingsTextSize311").SelectedIndex = percent == 125 ? 2 : 0;
                var apply = Field<Button>(form, "settingsApply311");
                if (apply.Enabled) apply.PerformClick();
                Wait(() => StudioTheme.TextScalePercent == percent && !Field<bool>(form, "settingsSaving311"));
                check(StudioTheme.TextScalePercent == percent
                    && Field<StudioLayoutPreference>(form, "studioLayoutPreference").TextScalePercent == percent,
                    "the real interface settings action applies and saves " + percent + "% text scale");
                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Pump(Field<Task>(form, "studioTabTransitionTask"));
                Resize(form, width, height); VerifyTransportBounds(form, check);
                Control transport = Named<Control>(form, "NeonGlobalTransport3180");
                Rectangle content = tabs.RectangleToScreen(tabs.ClientRectangle);
                Rectangle player = transport.RectangleToScreen(transport.ClientRectangle);
                check(content.Bottom <= player.Top && !content.IntersectsWith(player)
                    && form.RectangleToScreen(form.ClientRectangle).Contains(player),
                    "the real score/page viewport ends above the pinned player at " + width + "×" + height + "/" + percent + "%");
                Control library = Named<Control>(form, "NeonLibrary3180");
                var toggle = Named<Button>(form, "NeonLibraryToggle3180");
                bool drawer = toggle.Visible;
                if (!library.Visible) toggle.PerformClick();
                Application.DoEvents(); object libraryParent = library.Parent;
                Rectangle mainLibrary = library.RectangleToScreen(library.ClientRectangle);
                tabs.SelectedTab = Field<TabPage>(form, "MidiFilesTabPage"); Pump(Field<Task>(form, "studioTabTransitionTask"));
                Application.DoEvents();
                check(library.Visible && ReferenceEquals(library.Parent, libraryParent)
                    && mainLibrary == library.RectangleToScreen(library.ClientRectangle)
                    && !library.RectangleToScreen(library.ClientRectangle).IntersectsWith(player),
                    "Studio and MIDI share the same real music library while its drawer/column leaves playback controls accessible");
                tabs.SelectedTab = Field<TabPage>(form, "MainTabPage"); Pump(Field<Task>(form, "studioTabTransitionTask"));
                if (drawer && library.Visible) toggle.PerformClick();
                Save(form, "main3180-" + width + "-" + percent + ".png");
                if (width == 1024 && percent == 125)
                {
                    var navigationPanel = Named<ScrollableControl>(form, "NeonNavigation3180");
                    VerifyRealPanelRail3182(navigationPanel, check, "navigation");
                    tabs.SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
                    Pump(Field<Task>(form, "studioTabTransitionTask")); PumpMilliseconds(100);
                    VerifyRealPanelRail3182(tabs.SelectedTab, check, "preview");
                    tabs.SelectedTab = Field<TabPage>(form, "MainTabPage");
                    Pump(Field<Task>(form, "studioTabTransitionTask")); Application.DoEvents();
                }

                if (width == 1024 && percent == 125)
                {
                    var notice = Field<UpdateNoticeBar3122>(form, "automaticUpdateNotice3122");
                    try
                    {
                        notice.Present("Приёмочная проверка уведомления: новая версия и действие обновления должны помещаться над краем окна.", true);
                        Application.DoEvents();
                        Rectangle noticeScreen = notice.RectangleToScreen(notice.ClientRectangle);
                        Rectangle transportScreen = transport.RectangleToScreen(transport.ClientRectangle);
                        check(notice.NoticeVisible && notice.Visible && notice.Height >= notice.ContentHeight
                            && VisibleRectangle(notice) == noticeScreen
                            && notice.Controls.Cast<Control>().All(child => child.Visible && notice.ClientRectangle.Contains(child.Bounds))
                            && notice.Controls.OfType<Button>().All(button => button.Enabled && CatalogUi3180Fixture.CaptionFits(button))
                            && !noticeScreen.IntersectsWith(transportScreen),
                            "the original global update notice, complete action caption and pinned player remain fully visible at 1024×640/125%");
                        Save(form, "main3180-1024-125-update-notice.png");
                    }
                    finally { notice.Present(null, false); Application.DoEvents(); }
                }

                destination.SelectItem(1); method.SelectItem(1); form.Activate(); SetForegroundWindow(form.Handle);
                start.PerformClick();
                Wait(() => Field<ManualPianoSession31710>(form, "manualPianoSession31710") != null && audio.LastOrDefault()?.Started == true);
                object owner = Field<CancellationTokenSource>(form, "manualPianoCancellation31710");
                var keyboard = Field<PianoKeyboardControl>(form, "manualStudioKeyboard31710");
                check(owner != null && keyboard.Visible && Property<int>(form, "NeonPlaybackOrigin3180") == 0,
                    "the genuine local manual controller exposes its physical keyboard in the small viewport");
                var score = Named<ScrollableControl>(form, "NeonScore3180");
                SendMessage(score.Handle, 0x115, (IntPtr)7, IntPtr.Zero); // WM_VSCROLL / SB_BOTTOM on our own HWND.
                PumpMilliseconds(80);
                Rectangle keys = keyboard.RectangleToScreen(keyboard.ClientRectangle);
                check(keyboard.Width > 0 && keyboard.Height >= 24 && VisibleRectangle(keyboard) == keys
                    && !keys.IntersectsWith(transport.RectangleToScreen(transport.ClientRectangle))
                    && ReferenceEquals(owner, Field<CancellationTokenSource>(form, "manualPianoCancellation31710")),
                    "native score scrolling reveals the whole real keyboard without the fixed player covering it or replacing its session");
                Save(form, "manual3180-" + width + "-" + percent + "-scrolled.png");
                var currentAudio = audio.Last(); stop.PerformClick();
                Wait(() => currentAudio.Disposed && Field<CancellationTokenSource>(form, "manualPianoCancellation31710") == null && start.Enabled);
                check(Activity(form) == StudioNavigationActivity3180.None && !Property<bool>(form, "NeonNavigationAnimationRunning3180"),
                    "the small-screen manual session stops and releases its owned audio/animation state");
                method.SelectItem(0);
            }
        }
        Resize(form, 1366, 768);
    }

    private static void VerifyRealPanelRail3182(ScrollableControl panel, Action<bool, string> check, string label)
    {
        PumpMilliseconds(100);
        var rail = StudioScrollChrome3181.FindOwnedPanelRail3182(panel, true);
        bool hasScroll = panel.VerticalScroll.Visible && panel.VerticalScroll.Maximum - panel.VerticalScroll.LargeChange + 1 > 0;
        check(hasScroll && rail != null && rail.Visible && StudioScrollChrome3181.IsNativePanelBarClipped3182(panel, true),
            "3182 actual " + label + " panel has its native scrollbar physically clipped");
        if (!hasScroll || rail == null || !rail.Visible) return;
        bool DarkPixels()
        {
            Application.DoEvents(); DwmFlush();
            using (var image = new Bitmap(rail.Width, rail.Height))
            using (var g = Graphics.FromImage(image))
            {
                g.CopyFromScreen(rail.PointToScreen(Point.Empty), Point.Empty, rail.Size);
                int dark = 0, white = 0, chromatic = 0;
                for (int y = 0; y < image.Height; y++)
                    for (int x = 0; x < image.Width; x++)
                    {
                        Color c = image.GetPixel(x, y);
                        if (c.R < 145 && c.G < 190 && c.B < 210) dark++;
                        if (c.R > 205 && c.G > 205 && c.B > 205) white++;
                        if (c.B > c.R + 15 && c.G > 75 && c.B > 100) chromatic++;
                    }
                // A bright cyan thumb is intentionally not dark while held.
                // Count its chromatic material as well, but never accept white.
                return dark > image.Width * image.Height * .18 && dark + chromatic > image.Width * image.Height * .92
                    && white < image.Width * image.Height * .01 && chromatic > 5;
            }
        }
        panel.AutoScrollPosition = Point.Empty; PumpMilliseconds(50);
        var thumb = Property<Rectangle>(rail, "Thumb");
        int dragX = thumb.Left + thumb.Width / 2, dragY = thumb.Top + thumb.Height / 2;
        int down = (dragY << 16) | (dragX & 0xffff), move = ((rail.Height - Math.Max(5, thumb.Height / 2)) << 16) | (dragX & 0xffff);
        check(DarkPixels(), "3182 actual " + label + " bar is dark before interaction");
        // Keep the real desktop cursor at the tested point as well. Capturing
        // a native window can queue WM_MOUSEMOVE from the actual cursor;
        // it must not drag our synthetic message back to the old position.
        Cursor.Position = rail.PointToScreen(new Point(dragX, dragY));
        Application.DoEvents();
        SendMessage(rail.Handle, 0x201, (IntPtr)1, (IntPtr)down);
        int targetY = rail.Height - Math.Max(5, thumb.Height / 2);
        Cursor.Position = rail.PointToScreen(new Point(dragX, targetY));
        SendMessage(rail.Handle, 0x200, (IntPtr)1, (IntPtr)move);
        Point immediate = panel.AutoScrollPosition;
        PumpMilliseconds(50);
        bool stillCaptured = rail.Capture, skin = DarkPixels(), clipped = StudioScrollChrome3181.IsNativePanelBarClipped3182(panel, true);
        check(stillCaptured && panel.AutoScrollPosition.Y < 0 && skin && clipped,
            "3182 actual " + label + " rail scrolls live content and stays dark throughout a captured drag"
            + "; capture=" + stillCaptured + "; immediate=" + immediate + "; scroll=" + panel.AutoScrollPosition + "; range="
            + panel.VerticalScroll.Minimum + "/" + panel.VerticalScroll.Value + "/" + panel.VerticalScroll.Maximum
            + "; page=" + panel.VerticalScroll.LargeChange + "; thumb=" + Property<Rectangle>(rail, "Thumb")
            + "; dark=" + skin + "; clipped=" + clipped);
        SaveRectangle(rail.RectangleToScreen(rail.ClientRectangle), "owned-panel-" + label + "-drag3182.png");
        SendMessage(rail.Handle, 0x202, IntPtr.Zero, (IntPtr)move);
        panel.AutoScrollPosition = Point.Empty; PumpMilliseconds(60);
        check(!rail.Capture && DarkPixels(), "3182 actual " + label + " rail remains dark after release");
    }

    private static Rectangle VisibleRectangle(Control control)
    {
        Rectangle result = control.RectangleToScreen(control.ClientRectangle);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
            result.Intersect(parent.RectangleToScreen(parent.ClientRectangle));
        return result;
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
        // Keep incidental hover tooltips out of review frames by moving only
        // within this owned window, then letting its ordinary mouse state settle.
        Cursor.Position = form.PointToScreen(new Point(Math.Max(0, form.ClientSize.Width - 3), 3));
        PumpMilliseconds(80);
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
    {
        const BindingFlags flags = BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance;
        // RefreshNeonPlayback3180 also has the ordinary (object, EventArgs)
        // event-handler overload. A no-argument fixture call must select ().
        MethodInfo method = arguments.Length == 0
            ? target.GetType().GetMethod(name, flags, null, Type.EmptyTypes, null)
            : target.GetType().GetMethod(name, flags);
        return method.Invoke(target, arguments);
    }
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
