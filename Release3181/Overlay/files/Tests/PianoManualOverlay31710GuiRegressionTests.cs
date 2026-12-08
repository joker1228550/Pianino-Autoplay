using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using Utilities;
using WindowsInput.Native;

internal static class PianoManualOverlay31710GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("HUD regression must not send keyboard input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    public static void Run(Action<bool, string> check)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null)
            throw new InvalidOperationException("This gate requires native Windows WinForms, not an emulated drawing runtime.");
        NativeGuiTestHost3170.Initialize();
        string output = Environment.GetEnvironmentVariable("PIANINO_OVERLAY31710_SCREENSHOTS");
        if (!string.IsNullOrWhiteSpace(output)) { output = Path.GetFullPath(output); Directory.CreateDirectory(output); }
        RenderEveryResolution(check, output);
        WaitingGuideRendering(check, output);
        NativeWindowContract(check, output);
        ApplicationIntegration(check);
        SettingsDialogContract(check, output);
    }

    private static void WaitingGuideRendering(Action<bool, string> check, string output)
    {
        var timeline = PianoManualOverlay31710RegressionTests.StepTimeline(2200,
            PianoManualOverlay31710RegressionTests.StepNote(60, 1000),
            PianoManualOverlay31710RegressionTests.StepNote(61, 1000),
            PianoManualOverlay31710RegressionTests.StepNote(64, 1000),
            PianoManualOverlay31710RegressionTests.StepNote(67, 1500));
        double now = 0;
        var session = new ManualPianoSession31710(timeline, "Ожидание аккорда · 1 из 3", 0, "", () => now);
        var score = PianoManualOverlayScore31710.FromTimeline(timeline);
        now = 1000; session.KeyDown(0x54, false, false); session.KeyUp(0x54);
        var wrong = session.KeyDown(0x49, false, false);
        var first = WaitingFrame(session, score);
        now += 600000;
        var still = WaitingFrame(session, score);
        check(first.WaitingForInput && still.WaitingForInput && still.PositionMs == 1000 && still.CompletedInGroup == 1
            && still.RequiredInGroup == 3 && still.Held.Contains(65) && !wrong.AcceptedStartMs.HasValue,
            "waiting HUD frame keeps partial chord progress while a wrong physical pitch remains red without advancing for ten minutes");
        var detailLayout = new PianoManualOverlayLayout31710(new Size(864, 389));
        int firstRow, waitingRow;
        using (var firstImage = PianoManualOverlayRenderer31710.CreateBitmap(detailLayout.Size, first))
            firstRow = FirstCyanRow(firstImage, detailLayout, 67);
        using (var stillImage = PianoManualOverlayRenderer31710.CreateBitmap(detailLayout.Size, still))
            waitingRow = FirstCyanRow(stillImage, detailLayout, 67);
        check(firstRow > 0 && firstRow == waitingRow,
            "actual future-note pixels remain stationary while the current manual chord is incomplete");
        foreach (var size in new[] { new Size(1366, 768), new Size(1920, 1080) })
        {
            var bounds = PianoManualOverlayLayout31710.Place(new Rectangle(Point.Empty, size), new PianoManualOverlaySettings31710());
            var layout = new PianoManualOverlayLayout31710(bounds.Size);
            using (var image = PianoManualOverlayRenderer31710.CreateBitmap(bounds.Size, still))
            {
                var accepted = layout.FindKey(60);
                // Approved R2 keeps accepted members of the current chord red on
                // the keyboard after release, distinct from the Held collection.
                check(HasRed(image, new RectangleF(accepted.CenterX - layout.NoteHeadWidth(60) / 2,
                        layout.StrikeY - 30 * layout.Scale, layout.NoteHeadWidth(60), 29 * layout.Scale))
                    && HasRed(image, accepted.Bounds) && !still.Held.Contains(60) && still.Completed.Contains(60)
                    && HasRed(image, layout.FindKey(65).Bounds) && still.Held.Contains(65),
                    "3180 released accepted current-chord note remains red with an independent completed state, while a wrong held pitch is red only in Held at " + size);
                if (output != null) SaveComposite(size, bounds, image, .9,
                    Path.Combine(output, "overlay-" + size.Width + "x" + size.Height + "-waiting.png"));
            }
        }
        session.SetPaused(true); now += 300000; session.SetPaused(false);
        check(WaitingFrame(session, score).CompletedInGroup == 1 && session.PositionMs == 1000,
            "HUD chord progress survives explicit pause and resume without resetting its accepted red note");
        session.KeyDown(0x54, true, false); session.KeyUp(0x54); session.KeyDown(0x55, false, false);
        now += 100;
        var resumed = WaitingFrame(session, score);
        using (var resumedImage = PianoManualOverlayRenderer31710.CreateBitmap(detailLayout.Size, resumed))
            check(!resumed.WaitingForInput && resumed.PositionMs == 1100
                && FirstCyanRow(resumedImage, detailLayout, 67) > waitingRow,
                "after the missing Shift and natural notes, actual future-note pixels resume from the gated time without a catch-up jump");
    }

    private static PianoManualOverlayFrame31710 WaitingFrame(ManualPianoSession31710 session, PianoManualOverlayScore31710 score)
    {
        var step = session.CaptureStepState();
        bool dense; var played = new bool[score.Count]; score.RestoreProgress(session, played);
        return new PianoManualOverlayFrame31710 {
            SongName = session.SongName, PositionMs = step.GuidePositionMs, DurationMs = session.DurationMs,
            WaitingForInput = step.IsWaiting, RequiredInGroup = step.RequiredPitches.Length,
            CompletedInGroup = step.CompletedPitches.Length, Completed = new HashSet<int>(step.CompletedPitches), Paused = session.IsPaused,
            Remaining = new HashSet<int>(step.RemainingPitches), Held = new HashSet<int>(session.ActiveKeys().Select(key => key.MidiNote)),
            Notes = score.Visible(step.GuidePositionMs, 4000, 4096, out dense), Played = played
        };
    }

    private static void RenderEveryResolution(Action<bool, string> check, string output)
    {
        var score = PianoManualOverlayScore31710.FromTimeline(PianoManualOverlay31710RegressionTests.CompleteTimeline());
        bool dense; var played = new bool[score.Count];
        var held = new HashSet<int> { 36, 37, 60, 61, 96 };
        foreach (int pitch in held) score.MarkAccepted(pitch, 1000, played);
        var frame = new PianoManualOverlayFrame31710 {
            SongName = "Все 61 нота · C2–C7", PositionMs = 1000, DurationMs = 3000,
            Notes = score.Visible(1000, 4000, 4096, out dense), Played = played, Held = held
        };
        foreach (var size in new[] { new Size(1366, 768), new Size(1920, 1080), new Size(2560, 1440), new Size(3840, 2160) })
        {
            var settings = new PianoManualOverlaySettings31710 { AllKeys = true };
            var bounds = PianoManualOverlayLayout31710.Place(new Rectangle(Point.Empty, size), settings);
            var layout = new PianoManualOverlayLayout31710(bounds.Size);
            frame.Paused = false;
            using (var hud = PianoManualOverlayRenderer31710.CreateBitmap(bounds.Size, frame))
            {
                check(hud.GetPixel(0, 0).A == 0 && hud.GetPixel(hud.Width / 2, 8).A > 0,
                    "real renderer supplies per-pixel alpha with transparent outside corners at " + size);
                check(new[] { 36, 37, 96 }.All(pitch => HasRed(hud, layout.FindKey(pitch).Bounds)),
                    "actual held low C2, black C-sharp and highest C7 render red at " + size);
                check(layout.Keys.All(key => HasNonTransparent(hud, key.Bounds)),
                    "all 61 keyboard surfaces reach the real pixel renderer at " + size);
                if (output != null) SaveComposite(size, bounds, hud, settings.Opacity,
                    Path.Combine(output, "overlay-" + size.Width + "x" + size.Height + "-all-61.png"));
            }
            frame.Paused = true; frame.Held = new HashSet<int>();
            using (var hud = PianoManualOverlayRenderer31710.CreateBitmap(bounds.Size, frame))
            {
                if (output != null) SaveComposite(size, bounds, hud, settings.Opacity,
                    Path.Combine(output, "overlay-" + size.Width + "x" + size.Height + "-paused.png"));
            }
            frame.Held = held;
        }
        using (var bitmap = PianoManualOverlayRenderer31710.CreateBitmap(new Size(864, 389),
            PianoManualOverlayPlacementPreview31710.ExampleFrame("F6", "F8", 4000)))
        {
            check(bitmap.Width == 864, "mixed natural/sharp falling-note preview renders with rebound transport keys");
            if (output != null) bitmap.Save(Path.Combine(output, "overlay-detail-mixed-notes.png"), ImageFormat.Png);
        }
        var introScore = new PianoManualOverlayScore31710(new[] { new PianoManualOverlayNote31710(1, 60, 0, 100, 't', false) });
        var intro = new PianoManualOverlayFrame31710 { SongName = "Подлёт первой ноты", PositionMs = -3000,
            DurationMs = 12000, Played = new bool[1], Notes = introScore.Visible(-3000, 4000, 100, out dense) };
        var introLayout = new PianoManualOverlayLayout31710(new Size(864, 389));
        int firstRow, secondRow;
        using (var first = PianoManualOverlayRenderer31710.CreateBitmap(introLayout.Size, intro))
            firstRow = FirstCyanRow(first, introLayout, 60);
        intro.PositionMs = -1500; intro.Notes = introScore.Visible(-1500, 4000, 100, out dense);
        using (var second = PianoManualOverlayRenderer31710.CreateBitmap(introLayout.Size, intro))
            secondRow = FirstCyanRow(second, introLayout, 60);
        check(firstRow >= introLayout.Road.Top && secondRow > firstRow + 50 && secondRow < introLayout.StrikeY - 20,
            "actual pixels of the first t=0 note travel down the road during the negative-time intro before reaching the strike line");
        if (output != null)
            foreach (var size in new[] { new Size(1366, 768), new Size(1920, 1080) })
            {
                var placed = PianoManualOverlayLayout31710.Place(new Rectangle(Point.Empty, size), new PianoManualOverlaySettings31710());
                using (var bitmap = PianoManualOverlayRenderer31710.CreateBitmap(placed.Size, intro))
                    SaveComposite(size, placed, bitmap, .9, Path.Combine(output, "overlay-" + size.Width + "x" + size.Height + "-intro.png"));
            }
    }

    private static void NativeWindowContract(Action<bool, string> check, string output)
    {
        using (var target = CreateTarget("Pianino HUD native test target"))
        using (var overlay = new PianoManualOverlayWindow31710())
        {
            target.Show(); target.Activate(); SetForegroundWindow(target.Handle); Pump(80);
            var identity = new PianoManualOverlayTarget31710(target.Handle);
            var before = PianoManualOverlayNative31710.ReadTarget(identity);
            check(before.Exists && before.Visible && !before.Minimized && before.Foreground == target.Handle,
                "the native target identity and public client-window geometry are available");
            var bounds = PianoManualOverlayLayout31710.Place(before.Client, new PianoManualOverlaySettings31710());
            var frame = PianoManualOverlayPlacementPreview31710.ExampleFrame("F3", "F4", 4000);
            overlay.Present(frame, bounds, .9); Pump(60);
            IntPtr overlayHandle = overlay.Handle;
            int styles = GetWindowLong(overlayHandle, -20);
            check((styles & PianoManualOverlayWindow31710.RequiredExtendedStyle) == PianoManualOverlayWindow31710.RequiredExtendedStyle,
                "the actual HWND is layered, transparent, topmost, no-activate and a tool window");
            check(PianoManualOverlayNative31710.GetForegroundWindow() == target.Handle && overlay.Visible,
                "showing the layered HWND preserves the target's foreground focus");
            check(AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(overlayHandle), new IntPtr(-4)),
                "the overlay HWND owns a per-monitor-v2 DPI context without changing the existing main form");
            var point = new PianoManualOverlayNative31710.NativePoint(bounds.Left + 22, bounds.Top + 20);
            check(WindowFromPoint(point) == target.Handle,
                "native window hit-testing passes through an opaque part of the HUD to the target");
            check(SendMessage(overlayHandle, 0x0021, target.Handle, IntPtr.Zero).ToInt64() == 3
                && PianoManualOverlayNative31710.GetForegroundWindow() == target.Handle,
                "even a direct mouse-activate message cannot activate the overlay");
            for (int index = 0; index < 24; index++) { frame.PositionMs += 16; overlay.Present(frame, bounds, .9); }
            check(overlay.PresentationCount == 25 && PianoManualOverlayNative31710.GetForegroundWindow() == target.Handle,
                "repeated real UpdateLayeredWindow frames keep the foreground target unchanged");
            frame.Configuring = true; overlay.Present(frame, bounds, .9);
            overlay.Location = new Point(bounds.X + 20, bounds.Y + 12);
            frame.Configuring = false; overlay.Present(frame, bounds, .9);
            check(overlay.Bounds == bounds && overlay.PresentedBounds == bounds && !overlay.Editing
                && (GetWindowLong(overlay.Handle, -20) & PianoManualOverlayWindow31710.RequiredExtendedStyle)
                    == PianoManualOverlayWindow31710.RequiredExtendedStyle
                && PianoManualOverlayNative31710.GetForegroundWindow() == target.Handle,
                "3180 a native presentation after manual movement synchronizes managed bounds and click-through without stealing focus"
                + "; expected=" + bounds + ", actual=" + overlay.Bounds + ", presented=" + overlay.PresentedBounds);
            if (output != null)
            {
                Rectangle capture = Rectangle.Intersect(bounds, SystemInformation.VirtualScreen);
                if (capture.Width > 0 && capture.Height > 0)
                    using (var bitmap = new Bitmap(capture.Width, capture.Height))
                    {
                        using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(capture.Location, Point.Empty, capture.Size);
                        bitmap.Save(Path.Combine(output, "overlay-native-layered-window.png"), ImageFormat.Png);
                    }
            }
            target.WindowState = FormWindowState.Minimized; Pump(60);
            var minimized = PianoManualOverlayNative31710.ReadTarget(identity);
            check(minimized.Minimized && !ShouldShow(identity, minimized), "a real minimized target fails the display policy");
            overlay.HideOverlay(); check(!overlay.Visible, "hidden state removes the topmost HUD from the desktop");
            target.WindowState = FormWindowState.Normal; target.Activate(); SetForegroundWindow(target.Handle); Pump(60);
            target.Location = new Point(-260, 42); Pump(30);
            var negative = PianoManualOverlayNative31710.ReadTarget(identity);
            check(negative.Client.Left < 0 && negative.Client.Width > 0,
                "public native client geometry preserves a negative monitor/window coordinate");
            var negativeBounds = PianoManualOverlayLayout31710.Place(negative.Client, new PianoManualOverlaySettings31710());
            overlay.Present(frame, negativeBounds, .75);
            check(PianoManualOverlayNative31710.GetForegroundWindow() == target.Handle && overlay.Bounds == negativeBounds
                && (GetWindowLong(overlay.Handle, -20) & PianoManualOverlayWindow31710.RequiredExtendedStyle)
                    == PianoManualOverlayWindow31710.RequiredExtendedStyle,
                "re-showing and moving the HUD at negative window coordinates preserves foreground focus, exact managed bounds and every required no-activate/click-through style");
            target.Close(); Pump(30);
            check(!PianoManualOverlayNative31710.ReadTarget(identity).Exists,
                "a destroyed target invalidates its captured HWND/thread/process identity");
            overlay.Dispose();
            check(!PianoManualOverlayNative31710.IsWindow(overlayHandle), "disposing the renderer destroys its actual topmost HWND");
        }
    }

    private static void ApplicationIntegration(Action<bool, string> check)
    {
        string prior = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        string profile = Path.Combine(Path.GetTempPath(), "pianino-overlay-ui-" + Guid.NewGuid().ToString("N"));
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", profile);
        bool prefetch = GraphicalUserInterface.BackgroundPrefetchDefault, persistence = GraphicalUserInterface.CatalogPersistenceDefault;
        GraphicalUserInterface.BackgroundPrefetchDefault = false; GraphicalUserInterface.CatalogPersistenceDefault = false;
        var originalDocument = Autoplayer.CaptureDocument(); var originalSink = Autoplayer.KeyboardSink; var sink = new NoInput();
        Autoplayer.KeyboardSink = sink;
        try
        {
            using (var platform = new KeyboardHookTestPlatform())
            using (var observer = new GlobalKeyboardHook(platform))
            using (var owner = new CancellationTokenSource())
            using (var form = new GraphicalUserInterface())
            using (var target = CreateTarget("Pianino manual-session target"))
            using (var foreign = CreateTarget("Unrelated foreground test window"))
            {
                Field<IDisposable>(form, "gkh").Dispose();
                Set(form, "gkh", observer);
                form.Show(); target.Show(); target.Activate(); SetForegroundWindow(target.Handle); Pump(50);
                double clock = 0;
                var timeline = PianoManualOverlay31710RegressionTests.CompleteTimeline();
                var preparation = (System.Threading.Tasks.Task)Call(form, "PrepareManualOverlayForStart31710Async", timeline, CancellationToken.None);
                WaitFor(() => preparation.IsCompleted, 5000);
                if (!preparation.IsCompleted) throw new TimeoutException("HUD prebuild did not finish in the native UI fixture.");
                preparation.GetAwaiter().GetResult();
                double leadIn = (double)Call(form, "GetManualOverlayLeadIn31710", timeline);
                var settings = Field<PianoManualOverlaySettings31710>(form, "manualOverlaySettings31710");
                settings.Enabled = false;
                check(leadIn == 3000 && (double)Call(form, "GetManualOverlayLeadIn31710", timeline) == 0,
                    "main HUD prebuild enables a three-second intro, while disabling the HUD never adds an invisible countdown");
                settings.Enabled = true;
                var session = new ManualPianoSession31710(timeline, "HUD integration", 901, "fixture", () => clock, leadIn);
                Set(form, "manualPianoCancellation31710", owner);
                Set(form, "manualPianoSession31710", session); Set(form, "manualPianoTarget31710", target.Handle);
                Set(form, "manualPianoLocal31710", false);
                form.NeonSessionStarted3180(owner, 0, session.SongName, false, true);
                Call(form, "ManualOverlayStateChanged31710", form, EventArgs.Empty);
                WaitFor(() => Field<object>(form, "manualOverlayScore31710") != null || Field<bool>(form, "manualOverlayFaulted31710"), 5000);
                Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                var window = Field<PianoManualOverlayWindow31710>(form, "manualOverlayWindow31710");
                check(window != null && window.Visible && !Field<bool>(form, "manualOverlayFaulted31710"),
                    "the compiled main-form partial shows a HUD from the shared prepared manual session");
                var intro = (PianoManualOverlayFrame31710)Call(form, "CaptureManualOverlayFrame31710", session);
                check(intro.PositionMs == -3000 && !intro.Loading && Field<object>(form, "manualOverlayPreparedScore31710") == null,
                    "the ready HUD consumes its prebuilt score before the single manual clock starts its visible intro");
                clock = 4000; var note = session.KeyDown(0x54, false, false);
                Call(form, "ManualOverlayKeyChanged31710", form, new ManualPianoKeyEventArgs31710(session, note, true));
                Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                var frame = (PianoManualOverlayFrame31710)Call(form, "CaptureManualOverlayFrame31710", session);
                check(frame.Held.Contains(60) && frame.Played.Count(value => value) == 1 && sink.Calls == 0
                    && frame.WaitingForInput && frame.CompletedInGroup == 1 && frame.RequiredInGroup == 61,
                    "a shared physical event updates held/matched red state without any synthesized game input");
                session.SetPaused(true); Call(form, "ManualOverlayStateChanged31710", form, EventArgs.Empty);
                clock += 300000;
                var paused = (PianoManualOverlayFrame31710)Call(form, "CaptureManualOverlayFrame31710", session);
                check(paused.Paused && paused.PositionMs == 1000 && paused.Held.Count == 0 && paused.Played.Count(value => value) == 1,
                    "the real HUD snapshot shares the paused playhead and retains played history without held-key drift");
                Size originalSize = target.ClientSize;
                session.SetPaused(false); target.ClientSize = new Size(500, 300);
                Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                var tooSmall = session.CaptureStepState();
                check(session.IsPaused && Field<bool>(form, "manualOverlayReadabilityBlocked31710") && !window.Visible
                    && !Field<bool>(form, "manualOverlayFaulted31710") && tooSmall.GuidePositionMs == 1000
                    && tooSmall.CompletedPitches.SequenceEqual(new[] { 60 }),
                    "3180 shrinking the actual target pauses once and hides unreadable lanes while retaining the exact partial chord");
                bool resumeBlocked = false;
                try { Call(form, "ValidateManualOverlayForTarget31710", target.Handle, timeline); }
                catch (TargetInvocationException error) { resumeBlocked = error.InnerException is InvalidOperationException; }
                clock += 600000;
                for (int tick = 0; tick < 10; tick++) Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                target.ClientSize = originalSize; Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                var restored = session.CaptureStepState();
                check(resumeBlocked && session.IsPaused && !Field<bool>(form, "manualOverlayReadabilityBlocked31710")
                    && window.Visible && restored.GuidePositionMs == tooSmall.GuidePositionMs
                    && restored.CompletedPitches.SequenceEqual(tooSmall.CompletedPitches),
                    "3180 resize recovery redraws the same paused chord, discards wall-time debt and never resumes automatically");
                foreign.Show(); foreign.Activate(); SetForegroundWindow(foreign.Handle); Pump(30);
                Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                check(window != null && !window.Visible, "an unrelated real foreground window immediately hides the main-form HUD");
                Set(form, "manualPianoLocal31710", true); Call(form, "ManualOverlayStateChanged31710", form, EventArgs.Empty);
                check(window != null && !window.Visible && ReferenceEquals(window, Field<PianoManualOverlayWindow31710>(form, "manualOverlayWindow31710")),
                    "3180 local preview without manual pin hides the one reusable overlay window");
                Set(form, "manualPianoLocal31710", false); session.End();
                Call(form, "ManualOverlayStateChanged31710", form, EventArgs.Empty);
                check(Field<object>(form, "manualOverlayScore31710") == null && !Field<System.Windows.Forms.Timer>(form, "manualOverlayTimer31710").Enabled,
                    "session end clears the score, pending marks and animation timer");
                Call(form, "ShowManualOverlay31710", false);
                var pinned = Field<PianoManualOverlayWindow31710>(form, "manualOverlayWindow31710");
                var idle = (PianoManualOverlayFrame31710)Call(form, "CaptureManualOverlayFrame31710", new object[] { null });
                check(pinned != null && pinned.Visible && idle.Idle && idle.Notes.Length == 0,
                    "3180 explicit Show survives session completion with empty notes and waiting-for-composition state");
                for (int tick = 0; tick < 100; tick++) Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                check(pinned.Visible && ReferenceEquals(pinned, Field<PianoManualOverlayWindow31710>(form, "manualOverlayWindow31710")),
                    "3180 one hundred idle updates preserve one pinned native HWND without a composition");
                Rectangle beforeEdit = pinned.Bounds;
                Call(form, "ShowManualOverlay31710", true);
                check(pinned.Editing && (GetWindowLong(pinned.Handle, -20) & 0x20) == 0,
                    "3180 explicit placement alone removes mouse transparency");
                pinned.Location = new Point(pinned.Left + 20, pinned.Top + 12);
                Call(form, "CompleteManualOverlayEdit31710", true);
                check(!pinned.Editing && pinned.Visible && pinned.Bounds == beforeEdit && (GetWindowLong(pinned.Handle, -20) & 0x20) != 0,
                    "3180 Escape cancellation restores the previous placement and click-through while pin remains visible"
                    + "; expected=" + beforeEdit + ", actual=" + pinned.Bounds + ", presented=" + pinned.PresentedBounds
                    + ", editing=" + pinned.Editing + ", visible=" + pinned.Visible
                    + ", style=" + GetWindowLong(pinned.Handle, -20).ToString("X8"));
                Call(form, "HideManualOverlay31710"); Call(form, "ManualOverlayTick31710", form, EventArgs.Empty);
                check(!pinned.Visible, "3180 explicit Hide remains hidden on the next frame");
                Call(form, "ShowManualOverlay31710", true);
                check(pinned.Visible && pinned.Editing && !Field<PianoManualOverlayIntent31710>(form, "manualOverlayIntent31710").Pinned,
                    "3181 Configure displays a temporary native preview, without pinning");
                Call(form, "CompleteManualOverlayEdit31710", false);
                check(!pinned.Visible && !pinned.Editing && !Field<System.Windows.Forms.Timer>(form, "manualOverlayTimer31710").Enabled,
                    "3181 Done retires unpinned idle preview and stops its timer");
                Call(form, "ShowManualOverlay31710", true); Call(form, "CompleteManualOverlayEdit31710", true);
                check(!pinned.Visible, "3181 Escape also restores original hidden state");
                check(form.Controls.Find("NeonOverlay3180", true).Count(control => control.Visible) == 1 && sink.Calls == 0,
                    "the actual main layout contains exactly one visible R2 Overlay Notes settings entry and sends no keys throughout the test");
                form.Dispose();
                check(Field<bool>(form, "manualOverlayDisposed31710"), "owner disposal runs the overlay cleanup hook wired by the main constructor");
            }
        }
        finally
        {
            Autoplayer.KeyboardSink = originalSink; Autoplayer.RestoreDocument(originalDocument);
            GraphicalUserInterface.BackgroundPrefetchDefault = prefetch; GraphicalUserInterface.CatalogPersistenceDefault = persistence;
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", prior);
            if (Directory.Exists(profile)) { try { Directory.Delete(profile, true); } catch (IOException) { } }
        }
    }

    private static void SettingsDialogContract(Action<bool, string> check, string output)
    {
        using (var dialog = new PianoManualOverlaySettingsDialog31710(new PianoManualOverlaySettings31710(), "F6", "F8"))
        {
            dialog.Show(); Pump(40);
            var size = dialog.Controls.Find("OverlaySizeSlider", true).OfType<PianoManualOverlaySlider3180>().Single();
            var opacity = dialog.Controls.Find("OverlayOpacitySlider", true).OfType<PianoManualOverlaySlider3180>().Single();
            int shown = 0, hidden = 0, custom = 0, reset = 0, changes = 0;
            dialog.ShowOverlayRequested += (s, e) => { shown++; dialog.IsOverlayShown = true; };
            dialog.HideOverlayRequested += (s, e) => { hidden++; dialog.IsOverlayShown = false; };
            dialog.CustomizeRequested += (s, e) => custom++;
            dialog.ResetRequested += (s, e) => reset++;
            dialog.AppearanceChanged += (s, e) => changes++;
            size.Value = 115; opacity.Value = 66;
            dialog.Controls.Find("ShowOverlayButton", true).OfType<Button>().Single().PerformClick();
            dialog.Controls.Find("ShowOverlayButton", true).OfType<Button>().Single().PerformClick();
            dialog.Controls.Find("CustomizeOverlayButton", true).OfType<Button>().Single().PerformClick();
            dialog.Controls.Find("ResetOverlayPositionButton", true).OfType<Button>().Single().PerformClick();
            check(shown == 1 && hidden == 1 && custom == 1 && reset == 1 && changes == 2
                && dialog.SelectedSettings.Scale == 1.15 && Math.Abs(dialog.SelectedSettings.Opacity - .66) < .001,
                "3180 visible native settings expose real Show/Hide/Configure/Reset and live validated material values");
            if (output != null)
                using (var image = new Bitmap(dialog.Width, dialog.Height))
                { dialog.DrawToBitmap(image, new Rectangle(Point.Empty, image.Size)); image.Save(Path.Combine(output, "overlay-settings-window.png"), ImageFormat.Png); }
            dialog.Controls.Find("OverlaySettingsDoneButton", true).OfType<Button>().Single().PerformClick();
            check(!dialog.Visible && dialog.SelectedSettings != null && dialog.SelectedSettings.Scale == 1.15,
                "3180 Done confirms appearance without requiring a composition or losing the settings snapshot");
        }
    }

    private static Form CreateTarget(string title)
    {
        var available = Screen.PrimaryScreen.WorkingArea;
        return new Form { Text = title, ShowInTaskbar = false, FormBorderStyle = FormBorderStyle.None,
            StartPosition = FormStartPosition.Manual, Location = new Point(available.Left + 24, available.Top + 24),
            Size = new Size(Math.Max(700, Math.Min(1200, available.Width - 48)), Math.Max(480, Math.Min(720, available.Height - 48))),
            BackColor = Color.FromArgb(52, 75, 88) };
    }

    private static bool ShouldShow(PianoManualOverlayTarget31710 target, PianoManualOverlayTargetState31710 state)
    { return PianoManualOverlayVisibility31710.ShouldShow(true, true, false, false, target.Handle, state.Foreground, state.Exists, state.Visible, state.Minimized, state.Client); }

    private static void SaveComposite(Size size, Rectangle bounds, Bitmap hud, double opacity, string path)
    {
        using (var bitmap = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppPArgb))
        using (var graphics = Graphics.FromImage(bitmap))
        {
            float scale = size.Width / 1920f;
            graphics.SmoothingMode = SmoothingMode.AntiAlias;
            using (var sky = new LinearGradientBrush(new Rectangle(Point.Empty, size), Color.FromArgb(104, 132, 147), Color.FromArgb(31, 57, 57), LinearGradientMode.Vertical))
                graphics.FillRectangle(sky, 0, 0, size.Width, size.Height);
            using (var building = new SolidBrush(Color.FromArgb(73, 90, 103)))
                for (int index = 0; index < 8; index++) graphics.FillRectangle(building, size.Width * (.50f + index * .06f), 0,
                    size.Width * .045f, size.Height * (.25f + index % 3 * .08f));
            using (var ground = new SolidBrush(Color.FromArgb(46, 74, 62)))
                graphics.FillRectangle(ground, 0, size.Height * .51f, size.Width, size.Height * .49f);
            using (var piano = new SolidBrush(Color.FromArgb(63, 53, 51)))
                graphics.FillRectangle(piano, size.Width * .23f, size.Height * .61f, size.Width * .44f, size.Height * .16f);
            using (var pianoKeys = new SolidBrush(Color.FromArgb(186, 193, 184)))
                graphics.FillRectangle(pianoKeys, size.Width * .24f, size.Height * .72f, size.Width * .42f, size.Height * .025f);
            using (var character = new SolidBrush(Color.FromArgb(21, 28, 33)))
            {
                graphics.FillEllipse(character, size.Width * .427f, size.Height * .52f, size.Width * .047f, size.Height * .078f);
                graphics.FillRectangle(character, size.Width * .405f, size.Height * .59f, size.Width * .09f, size.Height * .27f);
            }
            using (var nativeHud = new SolidBrush(Color.FromArgb(185, 26, 34, 41)))
            {
                graphics.FillRectangle(nativeHud, size.Width * .84f, size.Height * .10f, size.Width * .15f, size.Height * .20f);
                graphics.FillRectangle(nativeHud, 0, size.Height * .82f, size.Width * .15f, size.Height * .18f);
            }
            using (var attributes = new ImageAttributes())
            { attributes.SetColorMatrix(new ColorMatrix { Matrix33 = (float)opacity }); graphics.DrawImage(hud, bounds, 0, 0, hud.Width, hud.Height, GraphicsUnit.Pixel, attributes); }
            using (var font = new Font("Segoe UI", Math.Max(10, 17 * scale), FontStyle.Regular, GraphicsUnit.Pixel))
                PianoManualOverlayRenderer31710.DrawString(graphics,
                    "ТЕСТОВОЕ ОКНО  ·  " + size.Width + " × " + size.Height + "  ·  фактический рендерер Pianino HUD",
                    font, Color.White, new RectangleF(16 * scale, 9 * scale, size.Width * .85f, 35 * scale), StringAlignment.Near);
            bitmap.Save(path, ImageFormat.Png);
        }
    }

    private static bool HasRed(Bitmap image, RectangleF area)
    {
        Rectangle box = Rectangle.Intersect(Rectangle.Round(area), new Rectangle(Point.Empty, image.Size));
        int hits = 0;
        for (int y = box.Top; y < box.Bottom; y++) for (int x = box.Left; x < box.Right; x++)
        { Color pixel = image.GetPixel(x, y); if (pixel.A > 100 && pixel.R > 150 && pixel.R > pixel.G * 1.6 && pixel.R > pixel.B * 1.4 && ++hits > 6) return true; }
        return false;
    }
    private static bool HasNonTransparent(Bitmap image, RectangleF area)
    {
        int x = Math.Max(0, Math.Min(image.Width - 1, (int)(area.Left + area.Width / 2)));
        int y = Math.Max(0, Math.Min(image.Height - 1, (int)(area.Top + area.Height / 2)));
        return image.GetPixel(x, y).A >= 250;
    }
    private static int FirstCyanRow(Bitmap image, PianoManualOverlayLayout31710 layout, int pitch)
    {
        int x = (int)Math.Round(layout.FindKey(pitch).CenterX);
        for (int y = (int)Math.Ceiling(layout.Road.Top); y < layout.StrikeY - 4; y++)
        { Color pixel = image.GetPixel(x, y); if (pixel.G > 170 && pixel.B > 170 && pixel.R < 150) return y; }
        return -1;
    }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] args) { return target.GetType().GetMethod(name, Private).Invoke(target, args); }
    private static void Pump(int milliseconds)
    { var watch = Stopwatch.StartNew(); while (watch.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(2); } }
    private static void WaitFor(Func<bool> done, int milliseconds)
    { var watch = Stopwatch.StartNew(); while (!done() && watch.ElapsedMilliseconds < milliseconds) { Application.DoEvents(); Thread.Sleep(2); } }

    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] private static extern int GetWindowLong(IntPtr window, int index);
    [DllImport("user32.dll")] private static extern IntPtr GetWindowDpiAwarenessContext(IntPtr window);
    [DllImport("user32.dll")] private static extern bool AreDpiAwarenessContextsEqual(IntPtr first, IntPtr second);
    [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(PianoManualOverlayNative31710.NativePoint point);
    [DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
}
