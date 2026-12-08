using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

// This gate uses only owned native windows and prepared score fixtures. It neither
// launches Majestic nor reads another process nor sends an input edge to it.
internal static class NeonOverlay3180RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || Type.GetType("Mono.Runtime") != null)
            throw new InvalidOperationException("Neon overlay acceptance requires native Windows .NET Framework.");
        NativeGuiTestHost3170.Initialize();
        PlacementAndRange(check); VisibilityIntent(check); LegacyProfile(check);
        RealSessionMaterial(check); NativeEditing(check); CapturedStopOwners(check);
    }

    private static void PlacementAndRange(Action<bool, string> check)
    {
        int[][] cases = { new[] { 1366, 768, 314, 65, 607, 275 }, new[] { 1673, 940, 385, 80, 744, 337 },
            new[] { 1920, 1080, 442, 92, 854, 387 }, new[] { 2560, 1440, 589, 123, 1138, 516 }, new[] { 3840, 2160, 884, 184, 1708, 774 } };
        foreach (var value in cases)
        {
            var area = new Rectangle(0, 0, value[0], value[1]);
            var bounds = PianoManualOverlayLayout31710.Place(area, new PianoManualOverlaySettings31710());
            check(Math.Abs(bounds.X - value[2]) <= 1 && Math.Abs(bounds.Y - value[3]) <= 1
                && Math.Abs(bounds.Width - value[4]) <= 1 && Math.Abs(bounds.Height - value[5]) <= 1,
                "3180 approved reference placement and aspect at " + area.Size + ": " + bounds);
            var full = PianoManualOverlayLayout31710.Place(area, new PianoManualOverlaySettings31710 { AllKeys = true });
            var keyboard = new PianoManualOverlayLayout31710(full.Size, PianoManualOverlayRange31710.Complete);
            check(area.Contains(full) && PianoManualOverlayLayout31710.IsReadable(full, PianoManualOverlayRange31710.Complete)
                && keyboard.Keys.Select(key => key.MidiNote).SequenceEqual(Enumerable.Range(36, 61))
                && keyboard.Keys.Count(key => key.IsBlack) == 25,
                "3180 full range expands and includes every C2–C7 pitch at " + area.Size);
        }
        var range = PianoManualOverlayRange31710.ForPitches(new[] { 53, 60, 69 });
        check(range.FirstWhite == 10 && range.WhiteCount == 10,
            "3180 a prepared Q–P score keeps the approved ten-white-key geometry");
        var boundary = PianoManualOverlayRange31710.ForPitches(new[] { 53, 70 });
        var boundaryKeys = new PianoManualOverlayLayout31710(new Size(900, 337), boundary).Keys;
        check(boundary.FirstWhite == 10 && boundary.WhiteCount == 11 && boundaryKeys.Any(key => key.MidiNote == 70 && key.IsBlack),
            "3180 a final Shift+P includes its adjacent white key; the boundary black pitch is not clipped");
        check(PianoManualOverlayRange31710.ForPitches(Enumerable.Range(36, 61)).WhiteCount == 36,
            "3180 the whole composition, not a moving look-ahead fragment, determines the fixed full range");
        bool rejected = false;
        try { PianoManualOverlayRange31710.ForPitches(new[] { 35, 60, 97 }); }
        catch (InvalidOperationException) { rejected = true; }
        check(rejected, "3180 unsupported prepared pitches produce an explicit error instead of vanishing from the keyboard");
        var preferred = new PianoManualOverlaySettings31710 { CenterX = .92, Top = .68, Scale = 1.4, AllKeys = true };
        foreach (var area in new[] { new Rectangle(-1920, -90, 1920, 1080), new Rectangle(0, 0, 1366, 768), new Rectangle(0, 0, 3440, 1440) })
        {
            var placed = PianoManualOverlayLayout31710.Place(area, preferred);
            check(area.Contains(placed) && preferred.CenterX == .92 && preferred.Top == .68,
                "3180 clamping a changed/negative-coordinate monitor does not overwrite the preferred anchor: " + area);
        }
        var remember = new PianoManualOverlaySettings31710();
        var target = new Rectangle(-1500, 60, 1920, 1080);
        var dragged = PianoManualOverlayLayout31710.Place(target, remember);
        dragged.Offset(65, 23);
        PianoManualOverlayLayout31710.Remember(dragged, target, PianoManualOverlayRange31710.Reference, remember);
        var restored = PianoManualOverlayLayout31710.Place(target, remember);
        check(Math.Abs(restored.X - dragged.X) <= 1 && Math.Abs(restored.Y - dragged.Y) <= 1 && restored.Size == dragged.Size,
            "3180 physical dragging round-trips through normalized window-relative settings once, without double DPI scaling");
    }

    private static void VisibilityIntent(Action<bool, string> check)
    {
        var intent = new PianoManualOverlayIntent31710();
        check(!intent.ShouldShow(true, false, false), "3180 a new process does not pin an overlay onto the desktop");
        intent.Show();
        check(intent.ShouldShow(false, false, false), "3180 explicit Show needs neither a composition, a game window nor automatic display");
        intent.NewSession();
        check(intent.ShouldShow(false, true, false) && intent.ShouldShow(false, false, false),
            "3180 starting/ending music never clears the explicit pin");
        intent.Hide(true);
        check(!intent.ShouldShow(true, true, true), "3180 Hide suppresses automatic redisplay for the same active session");
        check(!intent.ShouldShow(true, true, true), "3180 a pause/resume with the same session does not clear explicit Hide");
        intent.NewSession();
        check(intent.ShouldShow(true, true, true) && !intent.ShouldShow(true, true, false),
            "3180 a new session resets only H; automatic display still requires an available target");
        intent.BeginEdit();
        check(!intent.Pinned && intent.Editing && intent.ShouldShow(false, false, false),
            "3181 temporary placement is visible without changing the prior pin");
        intent.CompleteEdit();
        check(!intent.Pinned && !intent.Editing && !intent.ShouldShow(false, false, false),
            "3181 Done or Escape hides an unpinned idle preview");
        intent.Show(); intent.BeginEdit(); intent.CompleteEdit();
        check(intent.Pinned && !intent.Editing && intent.ShouldShow(false, false, false),
            "3181 a genuinely explicit pin survives placement");
        intent.Hide(false);
        check(!intent.Pinned && !intent.Editing && !intent.ShouldShow(true, false, true),
            "3180 idle Hide removes both runtime reasons without fabricating an active score");
    }

    private static void LegacyProfile(Action<bool, string> check)
    {
        string directory = Path.Combine(Path.GetTempPath(), "pianino-neon-overlay-" + Guid.NewGuid().ToString("N"));
        string path = Path.Combine(directory, "manual-overlay31710.json"); Directory.CreateDirectory(directory);
        try
        {
            File.WriteAllText(path, "{\"Enabled\":false,\"CenterX\":0.37,\"Top\":0.16,\"Width\":0.45,\"Height\":0.36,\"Scale\":1.2,\"Opacity\":0.75,\"LookAheadMs\":4000}");
            var legacy = PianoManualOverlaySettings31710.Load(path);
            check(!legacy.Enabled && legacy.CenterX == .37 && legacy.Top == .16 && legacy.Scale == 1.2 && legacy.Opacity == .75
                && legacy.Width == PianoManualOverlaySettings31710.DefaultWidth && legacy.Height == PianoManualOverlaySettings31710.DefaultHeight,
                "3180 old profile keys survive; only old factory geometry migrates to the approved R2 dimensions");
            legacy.AllKeys = true; legacy.Save(path); var loaded = PianoManualOverlaySettings31710.Load(path);
            check(loaded.AllKeys && !loaded.Enabled && loaded.CenterX == .37 && loaded.Version == 2
                && !File.ReadAllText(path).Contains("Pinned") && Directory.GetFiles(directory).Length == 1,
                "3180 atomic settings save persists appearance/range, never runtime pin or edit intent");
        }
        finally { Directory.Delete(directory, true); }
    }

    private static void RealSessionMaterial(Action<bool, string> check)
    {
        var timeline = PianoManualOverlay31710RegressionTests.StepTimeline(2000,
            PianoManualOverlay31710RegressionTests.StepNote(53, 500),
            PianoManualOverlay31710RegressionTests.StepNote(54, 500),
            PianoManualOverlay31710RegressionTests.StepNote(69, 500));
        var score = PianoManualOverlayScore31710.FromTimeline(timeline); double clock = 0;
        var session = new ManualPianoSession31710(timeline, "Manual material fixture", 1, "fixture", () => clock);
        clock = 500; session.CaptureStepState();
        var down = session.KeyDown((int)Keys.Q, false, false); session.KeyUp((int)Keys.Q);
        var step = session.CaptureStepState(); bool dense;
        var frame = new PianoManualOverlayFrame31710 { Range = score.CompositionRange, PositionMs = step.GuidePositionMs,
            DurationMs = 2000, WaitingForInput = step.IsWaiting, RequiredInGroup = step.RequiredPitches.Length,
            CompletedInGroup = step.CompletedPitches.Length, Completed = new HashSet<int>(step.CompletedPitches),
            Remaining = new HashSet<int>(step.RemainingPitches), Notes = score.Visible(500, 4000, 4096, out dense), Played = new bool[score.Count] };
        score.MarkAccepted(down.MidiNote, down.AcceptedStartMs.Value, frame.Played);
        var layout = new PianoManualOverlayLayout31710(new Size(744, 337), frame.Range);
        using (var image = PianoManualOverlayRenderer31710.CreateBitmap(layout.Size, frame))
        {
            var q = layout.FindKey(53).Bounds; var sharpQ = layout.FindKey(54).Bounds;
            Color played = image.GetPixel((int)q.Left + 8, (int)q.Bottom - 9);
            check(played.R > played.G + 45 && played.R > played.B + 20 && frame.Remaining.Contains(54),
                "3180 released but accepted current-chord Q stays red while Shift+Q remains explicitly required");
            Color legend = image.GetPixel(545, 315);
            check(frame.WaitingForInput && legend.A == 255 && legend.R > legend.G + 45 && legend.R > legend.B + 20,
                "3180 the actual waiting partial-chord bitmap keeps the played-key legend red, matching accepted Q rather than the cyan waiting guide");
            check(PianoManualOverlayRenderer31710.PitchLabel(54) == "Shift + Q",
                "3180 black-note waiting instructions name Shift and the physical base key");
            string folder = Environment.GetEnvironmentVariable("PIANINO_OVERLAY31710_SCREENSHOTS");
            if (!string.IsNullOrWhiteSpace(folder)) { Directory.CreateDirectory(folder); image.Save(Path.Combine(folder, "neon-real-partial-chord.png"), ImageFormat.Png); }
        }
        frame.WaitingForInput = false; frame.Held.Add(54);
        using (var image = PianoManualOverlayRenderer31710.CreateBitmap(layout.Size, frame))
        {
            var black = layout.FindKey(54).Bounds; Color color = image.GetPixel((int)black.Left + 3, (int)black.Top + 24);
            check(color.R > color.G + 45 && color.R > color.B + 20, "3180 a physically held black key uses the same red meaning as a white key");
        }
        session.SetPaused(true); clock += 600000; var paused = session.CaptureStepState();
        frame.Paused = true;
        using (var image = PianoManualOverlayRenderer31710.CreateBitmap(layout.Size, frame))
        {
            Color warning = image.GetPixel(545, 315);
            check(warning.A == 255 && warning.R > warning.G + 30 && warning.G > warning.B + 60,
                "3180 the paused footer retains its amber warning instead of the red played-key legend");
        }
        frame.Paused = false; session.SetPaused(false);
        check(paused.GuidePositionMs == 500 && paused.CompletedPitches.SequenceEqual(new[] { 53 })
            && ReferenceEquals(frame.Range, score.CompositionRange) && session.CaptureStepState().IsWaiting,
            "3180 ten minutes of simulated F3 pause retain the real partial chord, fixed range and waiting position without catch-up");
        var idle = new PianoManualOverlayFrame31710 { Idle = true, Range = PianoManualOverlayRange31710.Reference, PanelOpacity = .25 };
        using (var low = PianoManualOverlayRenderer31710.CreateBitmap(new Size(744, 337), idle))
        {
            idle.PanelOpacity = .95;
            using (var high = PianoManualOverlayRenderer31710.CreateBitmap(new Size(744, 337), idle))
            {
                int opaqueText = 0;
                for (int y = 8; y < 34; y++) for (int x = 22; x < 132; x++)
                { Color a = low.GetPixel(x, y), b = high.GetPixel(x, y); if (a.A == 255 && b.A == 255 && a.R > 230 && a.G > 230 && b.R > 230 && b.G > 230) opaqueText++; }
                check(opaqueText > 20 && high.GetPixel(370, 170).A > low.GetPixel(370, 170).A,
                    "3180 opacity modifies the glass while opaque Unbounded title pixels remain readable");
                Color neutral = high.GetPixel(561, 315), muted = PianoManualOverlayStyle3180.Muted;
                check(neutral.A == 255 && Math.Abs(neutral.R - muted.R) <= 2
                    && Math.Abs(neutral.G - muted.G) <= 2 && Math.Abs(neutral.B - muted.B) <= 2,
                    "3180 a pinned idle overlay has a neutral no-composition indicator, never a pressed-red legend");
            }
        }
    }

    private static void NativeEditing(Action<bool, string> check)
    {
        using (var target = new Form { ShowInTaskbar = false, StartPosition = FormStartPosition.Manual,
            Bounds = new Rectangle(20, 20, 1100, 700), Text = "Owned native overlay target" })
        using (var window = new PianoManualOverlayWindow31710())
        {
            target.Show(); target.Activate(); SetForegroundWindow(target.Handle); Application.DoEvents();
            var before = PianoManualOverlayNative31710.GetForegroundWindow();
            var frame = new PianoManualOverlayFrame31710 { Idle = true, Range = PianoManualOverlayRange31710.Reference };
            window.Present(frame, new Rectangle(80, 70, 744, 337), .78); Application.DoEvents();
            check(window.Visible && PianoManualOverlayNative31710.GetForegroundWindow() == before
                && (GetWindowLong(window.Handle, -20) & PianoManualOverlayWindow31710.RequiredExtendedStyle) == PianoManualOverlayWindow31710.RequiredExtendedStyle,
                "3180 ordinary native Show is layered/topmost/toolwindow/noactivate/click-through without focus theft");
            frame.Configuring = true; window.Present(frame, window.Bounds, .78);
            check(window.Editing && (GetWindowLong(window.Handle, -20) & 0x20) == 0
                && (GetWindowLong(window.Handle, -20) & 0x08000000) != 0 && PianoManualOverlayNative31710.GetForegroundWindow() == before,
                "3180 explicit placement accepts pointer hits but preserves WS_EX_NOACTIVATE and the underlying focus");
            int completed = 0; window.EditCompleted += (s, e) => completed++;
            window.CompleteEditing();
            check(completed == 1 && !window.Editing && (GetWindowLong(window.Handle, -20) & 0x20) != 0,
                "3180 Done restores cross-process click-through before notifying the controller");
            frame.Configuring = false; frame.Idle = false; frame.Range = PianoManualOverlayRange31710.Complete;
            frame.DurationMs = 8000;
            frame.Notes = Enumerable.Range(0, 48).Select(i => new PianoManualOverlayNote31710(i, 36 + i % 61, 1600 + i * 55, 180, 'q', false)).ToArray();
            var dimensions = new Rectangle(80, 70, 1200, 337);
            window.Present(frame, dimensions, .78);
            int allocations = window.SurfaceAllocations3181, layers = window.StaticLayerBuilds3181;
            // Compare equivalent reference and cache rendering with the same
            // full-range 48-note fixture. Measure native presentation separately.
            using (var reference = new Bitmap(dimensions.Width, dimensions.Height, PixelFormat.Format32bppPArgb))
            using (var cached = new Bitmap(dimensions.Width, dimensions.Height, PixelFormat.Format32bppPArgb))
            using (var rg = Graphics.FromImage(reference))
            using (var cg = Graphics.FromImage(cached))
            using (var cache = new PianoManualOverlayRenderer31710.FrameCache3181())
            {
                frame.PositionMs = 0;
                PianoManualOverlayRenderer31710.Draw(rg, reference.Size, frame);
                PianoManualOverlayRenderer31710.Draw(cg, cached.Size, frame, cache);
                // Visual output is independently exercised through real native
                // captures; these pixel checks reject a cache that loses the notes.
                int directCyan = 0, cachedCyan = 0;
                for (int y = 55; y < 200; y += 2)
                    for (int x = 33; x < dimensions.Width - 23; x += 2)
                    {
                        Color a = reference.GetPixel(x, y), b = cached.GetPixel(x, y);
                        if (a.G > 160 && a.B > 145 && a.G > a.R + 35) directCyan++;
                        if (b.G > 160 && b.B > 145 && b.G > b.R + 35) cachedCyan++;
                    }
                check(directCyan > 0 && cachedCyan >= directCyan * .75 && cachedCyan <= directCyan * 1.25,
                    "3181 cached rendering retains visible cyan note material: " + cachedCyan + "/" + directCyan);
                var directClock = System.Diagnostics.Stopwatch.StartNew();
                for (int i = 0; i < 20; i++) { frame.PositionMs = i * 16; PianoManualOverlayRenderer31710.Draw(rg, reference.Size, frame); }
                directClock.Stop();
                for (int i = 0; i < 20; i++) { frame.PositionMs = i * 16; PianoManualOverlayRenderer31710.Draw(cg, cached.Size, frame, cache); }
                int warmSprites = cache.NoteSpriteBuilds;
                var cachedClock = System.Diagnostics.Stopwatch.StartNew();
                for (int i = 0; i < 20; i++) { frame.PositionMs = i * 16; PianoManualOverlayRenderer31710.Draw(cg, cached.Size, frame, cache); }
                cachedClock.Stop();
                check(cache.NoteSpriteBuilds == warmSprites && cachedClock.ElapsedTicks < directClock.ElapsedTicks,
                    "3181 warmed note-material cache speeds equivalent full-range rasterization: "
                    + cachedClock.ElapsedMilliseconds + " ms versus " + directClock.ElapsedMilliseconds + " ms");
            }
            for (int i = 0; i < 80; i++) { frame.PositionMs = i * 16; window.Present(frame, dimensions, .78); }
            int warmNativeSprites = window.NoteSpriteBuilds3181;
            var timing = System.Diagnostics.Stopwatch.StartNew();
            var frameMs = new List<double>();
            for (int i = 0; i < 80; i++)
            {
                frame.PositionMs = i * 16;
                long begin = System.Diagnostics.Stopwatch.GetTimestamp();
                window.Present(frame, dimensions, .78);
                frameMs.Add((System.Diagnostics.Stopwatch.GetTimestamp() - begin) * 1000.0 / System.Diagnostics.Stopwatch.Frequency);
            }
            timing.Stop();
            frameMs.Sort();
            Console.WriteLine("3181 native overlay 80 warm full-range moving frames: " + timing.ElapsedMilliseconds
                + " ms; median=" + frameMs[40].ToString("F2") + " ms; p95=" + frameMs[75].ToString("F2") + " ms");
            check(window.NoteSpriteBuilds3181 == warmNativeSprites,
                "3181 repeated moving frames allocate no new note-material bitmaps");
            check(window.SurfaceAllocations3181 == allocations && window.StaticLayerBuilds3181 == layers
                && window.Visible, "3181 moving notes reuse the same DIB, DC and unchanged static keyboard/glass layers");
            frame.Held.Add(60); window.Present(frame, dimensions, .78);
            check(window.SurfaceAllocations3181 == allocations && window.StaticLayerBuilds3181 == layers + 1,
                "3181 pressed key refreshes keyboard material without allocating a frame buffer");
            window.HideOverlay(); check(!window.Visible, "3180 Hide removes the actual native window");
        }
    }

    private static void CapturedStopOwners(Action<bool, string> check)
    {
        using (var oldPreview = new CancellationTokenSource())
        using (var newPreview = new CancellationTokenSource())
        using (var recognition = new CancellationTokenSource())
        {
            var stop = new StudioShortcutStopRequest3123(null, null, null, null, null, oldPreview, recognition);
            check(stop.Matches(null, null, null, null, oldPreview, recognition)
                && !stop.Matches(null, null, null, null, newPreview, recognition),
                "3180 captured F4 identifies both local/catalog and recognition preview owners");
            stop.Queue();
            bool completed = SpinWait.SpinUntil(() => oldPreview.IsCancellationRequested && recognition.IsCancellationRequested, 2000);
            check(completed && !newPreview.IsCancellationRequested,
                "3180 queued F4 cancels only the accepted preview owners, never a later replacement");
        }
    }
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] private static extern int GetWindowLong(IntPtr window, int index);
}
