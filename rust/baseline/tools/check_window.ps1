# Windows-only CI host. The test process receives private window messages.
# No desktop capture, global key state changes, or real audio devices.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Bank,
    [Parameter(Mandatory)][string]$Midi,
    [Parameter(Mandatory)][string]$OutputDir,
    [string]$RecognizedMidi,
    [string]$FirstStart,
    [switch]$P09Only,
    [switch]$CoversOnly,
    [switch]$CatalogOnly,
    [switch]$CatalogMaterialOnly,
    [switch]$CatalogDownloadOnly,
    [switch]$CatalogVirtualOnly,
    [switch]$CatalogVirtualDownloadOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows) { throw 'Run in PowerShell 7 on Windows.' }
if (@($P09Only,$CoversOnly,$CatalogOnly,$CatalogMaterialOnly,$CatalogDownloadOnly,$CatalogVirtualOnly,$CatalogVirtualDownloadOnly | Where-Object { $_ }).Count -gt 1) {
    throw 'Choose one isolated window probe.'
}
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public sealed class PianinoWindowProbe {
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int L,T,R,B; }
    [StructLayout(LayoutKind.Sequential)]
    private struct Point { public int X,Y; }
    [StructLayout(LayoutKind.Sequential)]
    private struct GuiInfo {
        public uint Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rect CaretRect;
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    private static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string name, string title);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr w, uint command);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern IntPtr GetWindowLongPtrW(IntPtr w, int index);
    [DllImport("user32.dll", ExactSpelling=true, SetLastError=true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr w, uint msg, IntPtr wp, IntPtr lp, uint flags, uint ms, out IntPtr result);
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr w, ref Point p);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr w);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr w, IntPtr z, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] private static extern bool PrintWindow(IntPtr w, IntPtr dc, uint flags);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern bool PostMessageW(IntPtr w, uint msg, UIntPtr key, IntPtr data);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern uint MapVirtualKeyW(uint code, uint type);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    private static extern int GetWindowTextW(IntPtr w, StringBuilder title, int size);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    private readonly IntPtr handle;
    private readonly Process child;

    public PianinoWindowProbe(Process p, IntPtr w) {
        child = p;
        handle = w;
        CheckOwner();
    }
    public IntPtr WindowHandle { get { CheckOwner(); return handle; } }
    private void CheckOwner() {
        uint pid;
        if (child.HasExited || handle == IntPtr.Zero || GetWindowThreadProcessId(handle, out pid) == 0 || pid != child.Id)
            throw new InvalidOperationException("Window is no longer owned by the test process.");
    }
    // Only inspect a visible instance of our class in the specific child.
    // Queries and frame capture go to neither the desktop nor other processes.
    public PianinoWindowProbe Hud() {
        CheckOwner();
        IntPtr candidate = IntPtr.Zero;
        PianinoWindowProbe result = null;
        while ((candidate = FindWindowExW(IntPtr.Zero, candidate, "Pianino.Neon.Hud.M1", null)) != IntPtr.Zero) {
            uint pid;
            if (GetWindowThreadProcessId(candidate, out pid) == 0 || pid != child.Id || !IsWindowVisible(candidate)) continue;
            if (GetWindow(candidate, 4) != handle) throw new InvalidOperationException("HUD has unexpected owner.");
            if (result != null) throw new InvalidOperationException("Duplicate visible HUD for a single player.");
            result = new PianinoWindowProbe(child, candidate);
        }
        return result;
    }
    public string FocusState() {
        CheckOwner();
        uint pid;
        uint thread = GetWindowThreadProcessId(handle, out pid);
        var info = new GuiInfo { Size = (uint)Marshal.SizeOf<GuiInfo>() };
        if (thread == 0 || !GetGUIThreadInfo(thread, ref info)) throw new InvalidOperationException("No owner GUI thread.");
        // A host with no active input desktop can report null focus.
        if ((info.Active != IntPtr.Zero && info.Active != handle) || (info.Focus != IntPtr.Zero && info.Focus != handle))
            throw new InvalidOperationException("The overlay took activation or focus.");
        return (info.Active == handle ? "active" : "inactive") + "/" + (info.Focus == handle ? "focused" : "unfocused");
    }
    public int[] Bounds() {
        CheckOwner();
        Rect r;
        if (!GetWindowRect(handle, out r)) throw new InvalidOperationException("GetWindowRect failed.");
        return new int[]{r.L, r.T, r.R-r.L, r.B-r.T};
    }
    private int Query(uint msg, IntPtr wp, int lp) {
        CheckOwner();
        IntPtr result;
        if (SendMessageTimeoutW(handle, msg, wp, new IntPtr(lp), 0x23, 2000, out result) == IntPtr.Zero) {
            int error = Marshal.GetLastWin32Error();
            throw new InvalidOperationException("Child did not answer overlay query " + msg +
                " wp=" + wp.ToInt64() + " lp=" + lp + " Win32=" + error);
        }
        return unchecked((int)result.ToInt64());
    }
    public int RefreshCovers() { return Query(0x8159, new IntPtr(1), 0); }
    public int Notice(int metric) { return Query(0x8162, new IntPtr(metric), 0); }
    public int Catalog(int metric) { return Query(0x8165, new IntPtr(metric), 0); }
    public int CatalogEvent(int operation) { return Query(0x8164, new IntPtr(operation), 0); }
    public int NoticeEvent(int operation, int index = 0) { return Query(0x8163, new IntPtr(operation), index); }
    public int Data(int metric) { return Query(0x8166, new IntPtr(metric), 0); }
    public PianinoWindowProbe OwnedNotice(string page) {
        CheckOwner();
        if (page != "Center" && page != "Settings" && page != "Toast")
            throw new ArgumentException("Unknown notification window kind.");
        IntPtr candidate = IntPtr.Zero;
        PianinoWindowProbe result = null;
        while ((candidate = FindWindowExW(IntPtr.Zero, candidate, "Pianino.Neon.Notifications." + page, null)) != IntPtr.Zero) {
            uint pid;
            if (GetWindowThreadProcessId(candidate, out pid) == 0 || pid != child.Id || !IsWindowVisible(candidate)) continue;
            if (GetWindow(candidate, 4) != handle) throw new InvalidOperationException("Notification has unexpected owner.");
            if (result != null) throw new InvalidOperationException("Duplicate visible notification window.");
            result = new PianinoWindowProbe(child, candidate);
        }
        return result;
    }
    public void PrintOwnedClient(IntPtr dc) {
        CheckOwner();
        if (dc == IntPtr.Zero) throw new ArgumentException("Missing client DIB.");
        // PrintWindow marshals the cross-process drawing request to the
        // owner's WM_PRINTCLIENT renderer. A caller-owned HDC is not sent
        // as an unmediated cross-process scalar.
        // This is neither a desktop screenshot nor a substituted mockup.
        using (var guard = new Timer(_ => {
            try { if (!child.HasExited) child.Kill(); } catch (InvalidOperationException) {}
        }, null, 5000, Timeout.Infinite)) {
            if (!PrintWindow(handle, dc, 1))
                throw new InvalidOperationException("Notification PrintWindow failed.");
        }
    }
    public int Practice(int metric, int pitch = 0) {
        return Query(0x8152, new IntPtr(metric), pitch);
    }
    public int Rehearsal(int metric) {
        return Query(0x8153, new IntPtr(metric), 0);
    }
    public int MidiInput(int ms, int status, int data1, int data2) {
        int word = status | (data1 << 8) | (data2 << 16);
        return Query(0x8154, new IntPtr(word), ms);
    }
    public void SimulateFocus(bool focused) {
        Query(focused ? 7u : 8u, IntPtr.Zero, 0);
    }
    public int WaitForFrame(int ms) {
        var watch=Stopwatch.StartNew();
        int frame;
        while ((frame=Practice(0)) < ms*441/10) {
            if (watch.ElapsedMilliseconds>20000) throw new TimeoutException("Position did not reach "+ms+" ms.");
            Thread.Sleep(ms*441/10 - frame > 8800 ? 40 : 2);
        }
        return frame;
    }
    // Keep the wait and the note in one native-window operation. In
    // particular do not return to PowerShell or allocate a list entry
    // before the first key-down. No changes to playback time or scoring.
    public int StrikeAt(int ms, uint key) {
        int data = 1 | ((int)MapVirtualKeyW(key, 0) << 16);
        int frame = WaitForFrame(ms);
        Query(0x0100u, new IntPtr((int)key), data);
        Query(0x0101u, new IntPtr((int)key), data | unchecked((int)0xC0000000));
        return frame;
    }
    public void Snapshot() {
        if (Query(0x8151, IntPtr.Zero, 0) != 1) throw new InvalidOperationException("No submitted HUD frame.");
    }
    public void Letter(uint key, char letter) {
        int data = 1 | ((int)MapVirtualKeyW(key, 0) << 16);
        Query(0x0100u, new IntPtr((int)key), data);
        Query(0x0102u, new IntPtr((int)letter), data);
        Query(0x0101u, new IntPtr((int)key), data | unchecked((int)0xC0000000));
    }
    // Send notifications only to the owned test window. Keep the installed
    // keyboard layout and input method unchanged, including on headless CI.
    [DllImport("user32.dll")] private static extern IntPtr GetKeyboardLayout(uint thread);
    public void CompositionDuringDrag() {
        int origin = 109 | (170 << 16), end = 205 | (170 << 16);
        Query(0x0201u, new IntPtr(1), origin);
        Composition(true);
        Query(0x0200u, new IntPtr(1), end);
        Query(0x0202u, IntPtr.Zero, end);
    }
    public void Composition(bool active) {
        Query(active ? 0x010Du : 0x010Eu, IntPtr.Zero, 0);
    }
    public void Converted(string text) {
        // The owner routes each scalar through the real WM_IME_CHAR
        // application handler without nested OS message dispatch.
        // Every UTF-16 unit must be acknowledged, including surrogates.
        foreach(char unit in text)
            if (Query(0x815Bu, new IntPtr((int)unit), 1) != 1)
                throw new InvalidOperationException("IME owner-thread delivery refused.");
    }
    public void LayoutNotification() {
        CheckOwner();
        uint pid;
        IntPtr hkl = GetKeyboardLayout(GetWindowThreadProcessId(handle, out pid));
        Query(0x0051u, IntPtr.Zero, unchecked((int)hkl.ToInt64()));
    }
    [DllImport("user32.dll", ExactSpelling=true)]
    private static extern bool RedrawWindow(IntPtr window, IntPtr rect, IntPtr region, uint flags);
    [DllImport("user32.dll", ExactSpelling=true)]
    private static extern bool GetUpdateRect(IntPtr window, IntPtr rect, bool erase);
    // SetWindowPos synchronously delivers WM_SIZE. Finish the pending repaint
    // and let the owning thread acknowledge it before querying controls.
    public bool ResizeComplete(int width, int height) {
        CheckOwner();
        const uint invalidate = 0x0001, noChildren = 0x0040, updateNow = 0x0100;
        bool oversized = width > GetSystemMetrics(78) || height > GetSystemMetrics(79);
        if (oversized) {
            // Stabilize an off-desktop client before any controls or bitmap
            // handles are acquired. Waiting inside PrintWindow is too late.
            Thread.Sleep(130);
        } else {
            // Force a complete client repaint, not just the pending dirty
            // rectangle. A preserved nonblack strip from the previous size
            // must not survive this synchronization.
            if (!RedrawWindow(handle, IntPtr.Zero, IntPtr.Zero, invalidate | noChildren | updateNow))
                throw new InvalidOperationException("Could not repaint the resized client.");
            if (GetUpdateRect(handle, IntPtr.Zero, false)) return false;
        }
        Query(0u, IntPtr.Zero, 0); // WM_NULL acknowledged by the owner thread.
        // PrintWindow can still return the top-left crop of the previous
        // surface after WM_PAINT, especially on the 1366 -> 1024 transition.
        // Let the compositor present the smaller surface before the first
        // capture. Never retry a complete image or a hash mismatch.
        // Visible controls can run during this interval. Wait for the
        // smaller surface before acquiring the destination bitmap.
        surfaceReady = shrinkingClient && !oversized
            ? Stopwatch.GetTimestamp() + (130L * Stopwatch.Frequency + 999L) / 1000L
            : 0;
        int[] size = Client();
        return size[0] == width && size[1] == height && size[2] > 0;
    }
    // Stopwatch spans the owned cross-process WM_CHAR and a synchronous
    // repaint of the client. It does not measure hardware or DWM presentation.
    public long[] EditThenPaint(char unit, int expectedBytes) {
        // WM_CHAR invalidates the client. Flush only the pending paint
        // so a frame already rendered is not drawn twice.
        const uint noChildren = 0x0040, updateNow = 0x0100;
        long start = Stopwatch.GetTimestamp();
        Query(0x0102u, new IntPtr((int)unit), 1);
        long edited = Stopwatch.GetTimestamp();
        CheckOwner();
        if (!RedrawWindow(handle, IntPtr.Zero, IntPtr.Zero, noChildren | updateNow))
            throw new InvalidOperationException("Could not repaint the owned client.");
        // RedrawWindow can return before a different thread has finished
        // drawing. Include acknowledgement from the owner in the sample.
        while (Practice(177) != expectedBytes) {
            if (Stopwatch.GetTimestamp() - start > 2 * Stopwatch.Frequency)
                throw new InvalidOperationException("No matching WM_PAINT for this character.");
            Thread.Sleep(1);
        }
        long painted = Stopwatch.GetTimestamp();
        int inside = Practice(179);
        if (inside <= 0 || inside == int.MaxValue)
            throw new InvalidOperationException("No reliable application paint interval.");
        return new long[]{edited - start, painted - start, inside};
    }
    public void TypeScore(string text) {
        foreach (char unit in text) Query(0x0102u, new IntPtr((int)unit), 1);
    }
    public void Tap(uint key) {
        int data = 1 | ((int)MapVirtualKeyW(key, 0) << 16);
        Query(0x0100u, new IntPtr((int)key), data);
        Query(0x0101u, new IntPtr((int)key), data | unchecked((int)0xC0000000));
    }
    // Exercise the actual Home, +/- and Enter handlers. Wait for the final
    // repaint before Snapshot so it cannot overtake posted zoom messages.
    public void AdjustHudZoom(int steps) {
        Tap(0x24);
        for (int i=0; i<Math.Abs(steps); i++) Tap(steps>0 ? 0xBBu : 0xBDu);
        Tap(0x0D);
    }
    public static int[] CheckPixels(byte[] bytes, int width, int height) {
        int edges=0, background=0, ink=0;
        int cyanNotes=0, purpleNotes=0, purpleKeys=0;
        var cornerCoverage = new bool[256];
        int alphaLevels=0;
        for (int i=0; i<bytes.Length; i+=4) {
            int a=bytes[i+3];
            if (bytes[i]>a || bytes[i+1]>a || bytes[i+2]>a)
                throw new InvalidOperationException("Invalid premultiplied alpha.");
            if (a == 0) edges++;
            else if (a == 255) ink++;
            else background++;
            // The logical HUD is 864 x 389. A solid two-tone panel with a
            // stair-stepped outline must not pass the corner coverage test.
            int x=(i/4%width)*864/width, y=(i/4/width)*389/height;
            if ((x<28 || x>=836) && (y<28 || y>=361) &&
                a>0 && a<255 && !cornerCoverage[a]) {
                cornerCoverage[a]=true;
                alphaLevels++;
            }
            // Exclude the coloured bezel, header, progress and strike rail.
            if (x<36 || x>=828) continue;
            int b=bytes[i], g=bytes[i+1], r=bytes[i+2];
            bool purple=r>g && b>r+25 && b>=130;
            if (y>=56 && y<232) {
                if (g>r+60 && b>=130 && g>110) cyanNotes++;
                if (purple) purpleNotes++;
            }
            if (y>=245 && y<331 && purple) purpleKeys++;
        }
        if (edges==0 || background<100 || ink<100) throw new InvalidOperationException("No alpha coverage in HUD.");
        if (alphaLevels<8) throw new InvalidOperationException("HUD corner alpha levels: "+alphaLevels+", expected at least 8.");
        return new int[]{edges, background, ink, cyanNotes, purpleNotes, purpleKeys, alphaLevels};
    }
    public int[] HudBehavior() {
        var b = Bounds();
        int xy = ((b[0] + b[2]/2) & 0xffff) | ((b[1] + b[3]/2) << 16);
        var style = unchecked((int)GetWindowLongPtrW(handle, -20).ToInt64());
        const int required = 0x08000000 | 0x00080000 | 0x80 | 0x20;
        if ((style & required) != required) throw new InvalidOperationException("Missing noninteractive layered popup styles.");
        int hit = Query(0x0084, IntPtr.Zero, xy);
        int activate = Query(0x0021, handle, (0x0201 << 16) | 1);
        if (hit != -1 || activate != 3) throw new InvalidOperationException("Expected HTTRANSPARENT and MA_NOACTIVATE.");
        return new int[]{style, hit, activate};
    }
    private string Title() {
        CheckOwner();
        var title = new StringBuilder(256);
        GetWindowTextW(handle, title, title.Capacity);
        return title.ToString();
    }
    public string State() {
        var text = Title();
        const string prefix = "Pianino Studio | M1 | ";
        if (!text.StartsWith(prefix, StringComparison.Ordinal)) return "Unknown";
        return text.Substring(prefix.Length).Trim();
    }
    public int[] Client() {
        CheckOwner();
        Rect client;
        if (!GetClientRect(handle, out client)) throw new InvalidOperationException("GetClientRect failed.");
        return new int[]{client.R-client.L, client.B-client.T, (int)GetDpiForWindow(handle)};
    }
    private long surfaceReady;
    private bool shrinkingClient;
    public void Resize(int width, int height) {
        Rect outer;
        var size = Client();
        if (!GetWindowRect(handle, out outer)) throw new InvalidOperationException("GetWindowRect failed.");
        shrinkingClient = size[0] > width || size[1] > height;
        // Preserve actual non-client margins. If the client fits the virtual
        // desktop, also fit its screen-space origin, not just its dimensions.
        // A 1024px client at x=8 on a 1024px desktop has an off-screen strip.
        // Never change desktop resolution or reduce the tested client size.
        var origin = new Point();
        if (!ClientToScreen(handle, ref origin)) throw new InvalidOperationException("ClientToScreen failed.");
        int left=GetSystemMetrics(76), top=GetSystemMetrics(77);
        int screenWidth=GetSystemMetrics(78), screenHeight=GetSystemMetrics(79);
        int x=outer.L, y=outer.T;
        if (width<=screenWidth) x+=Math.Max(left,Math.Min(origin.X,left+screenWidth-width))-origin.X;
        if (height<=screenHeight) y+=Math.Max(top,Math.Min(origin.Y,top+screenHeight-height))-origin.Y;
        if (!SetWindowPos(handle, IntPtr.Zero, x, y,
                outer.R-outer.L+width-size[0], outer.B-outer.T+height-size[1],
                0x0200 | 0x0100 | 0x0010 | 0x0004))
            throw new InvalidOperationException("SetWindowPos failed.");
    }
    public string CaptureGeometry() {
        CheckOwner();
        var origin = new Point();
        var size = Client();
        if (!ClientToScreen(handle, ref origin)) throw new InvalidOperationException("ClientToScreen failed.");
        return $"client=({origin.X},{origin.Y}) {size[0]}x{size[1]}; virtual=({GetSystemMetrics(76)},{GetSystemMetrics(77)}) {GetSystemMetrics(78)}x{GetSystemMetrics(79)}";
    }
    [DllImport("gdi32.dll")] private static extern bool PatBlt(IntPtr dc, int x, int y, int w, int h, uint op);
    [DllImport("gdi32.dll")] private static extern uint GetPixel(IntPtr dc, int x, int y);
    [DllImport("gdi32.dll")] private static extern bool SetPixelV(IntPtr dc, int x, int y, uint color);
    [DllImport("user32.dll")] private static extern int GetSystemMetrics(int index);
    public static int clipped, blackMargins, clientOnlyRecoveries, directClientPrints;
    // Some Windows runners clear the off-desktop part of the destination
    // to black instead of leaving the marker untouched. Check the entire
    // outer edge on an oversized client only. Actual Neon edges are colored.
    private static bool ClearedEdge(IntPtr dc, Rect rect) {
        if (GetPixel(dc, rect.R-1, rect.B-1) != 0) return false;
        if (rect.R > GetSystemMetrics(78)) {
            int y=0;
            while (y < rect.B && GetPixel(dc, rect.R-1, y)==0) y++;
            if (y==rect.B) return true;
        }
        if (rect.B > GetSystemMetrics(79)) {
            int x=0;
            while (x < rect.R && GetPixel(dc, x, rect.B-1)==0) x++;
            if (x==rect.R) return true;
        }
        return false;
    }
    public static int[] SampleRgb(IntPtr pixels, int stride, int w, int h) {
        if (Math.Abs((long)stride) < w * 4L) throw new InvalidOperationException("Invalid RGB stride.");
        var colors = new System.Collections.Generic.HashSet<int>();
        int nonblack = 0, bright = 0, sampled = 0;
        for (int y = 3; y < h; y += 9) {
            var row = IntPtr.Add(pixels, checked(y * stride));
            for (int x = 3; x < w; x += 9) {
                int rgb = Marshal.ReadInt32(row, x * 4) & 0xFFFFFF;
                colors.Add(rgb);
                if (rgb != 0) nonblack++;
                if ((rgb >> 16) > 128 || ((rgb >> 8) & 255) > 128 || (rgb & 255) > 128) bright++;
                sampled++;
            }
        }
        return new int[] { colors.Count, nonblack, bright, sampled };
    }
    public void WaitForSurface() {
        long ticks;
        while ((ticks = surfaceReady - Stopwatch.GetTimestamp()) > 0)
            Thread.Sleep((int)Math.Ceiling(1000.0 * ticks / Stopwatch.Frequency));
    }
    public bool NeedsClient { get; private set; }
    public bool DirectClient { get; private set; }
    public void SubmittedClient() {
        if (Query(0x8158, IntPtr.Zero, 0) != 1)
            throw new InvalidOperationException("Missing submitted client surface.");
    }
    public static int VerifyClient(byte[] printed, byte[] submitted, int width, int height, bool clipped) {
        if (printed == null || submitted == null || width <= 0 || height <= 0 ||
            (long)width * height > int.MaxValue / 4 ||
            printed.Length != width * height * 4 || submitted.Length != printed.Length)
            throw new InvalidOperationException("Invalid BGRX client dimensions.");
        // The smallest top-left rectangle containing every painted RGB pixel
        // excludes only black padding and an optional untouched corner marker.
        // Never count an ambiguous black strip toward the coverage threshold.
        int right = 0, bottom = 0;
        for (int y = 0, i = 0; y < height; y++) {
            for (int x = 0; x < width; x++, i += 4) {
                int rgb = printed[i] | (printed[i+1] << 8) | (printed[i+2] << 16);
                if (rgb == 0 || (clipped && i == printed.Length - 4 && rgb == 0x00ff00))
                    continue;
                right = Math.Max(right, x + 1);
                bottom = y + 1;
            }
        }
        if (right == 0) throw new InvalidOperationException("Empty printed client.");
        if (!clipped) {
            right = width;
            bottom = height;
        } else if ((right == width && bottom == height) || 3L * right * bottom < (long)width * height) {
            throw new InvalidOperationException($"Invalid clipped bounds {right}x{bottom} of {width}x{height}.");
        }
        for (int y = 0; y < bottom; y++) {
            for (int x = 0, i = y * width * 4; x < right; x++, i += 4) {
                if (printed[i] != submitted[i] || printed[i+1] != submitted[i+1] ||
                    printed[i+2] != submitted[i+2])
                    throw new InvalidOperationException($"Client RGB differs at ({x},{y}) within {right}x{bottom} of {width}x{height}, printed {printed[i+2]:X2}{printed[i+1]:X2}{printed[i]:X2}, submitted {submitted[i+2]:X2}{submitted[i+1]:X2}{submitted[i]:X2}.");
            }
        }
        return right * bottom;
    }
    // The actual WM_PRINTCLIENT executes with a separate DIB allocated in
    // the window's process. Do not pass the runner's memory HDC across
    // processes. The caller compares its entire RGB image to the source.
    public void CaptureDirect() {
        CheckOwner();
        NeedsClient = false;
        DirectClient = false;
        int[] before = Client();
        if (Query(0x815a, IntPtr.Zero, 0) != 1)
            throw new InvalidOperationException("Owned WM_PRINTCLIENT did not produce a full destination.");
        int[] after = Client();
        if (before[0] != after[0] || before[1] != after[1])
            throw new InvalidOperationException("Direct client print changed size.");
        DirectClient = true;
        directClientPrints++;
    }
    public void Capture(IntPtr dc, bool allowVerifiedSource = false) {
        CheckOwner();
        NeedsClient = false;
        DirectClient = false;
        // PrintWindow is synchronous. Bound a stalled WM_PRINT handler by
        // terminating only the child whose Process object we created.
        using (var guard = new Timer(_ => {
            try { if (!child.HasExited) child.Kill(); } catch (InvalidOperationException) {}
        }, null, 5000, Timeout.Infinite)) {
            // Include client pixels outside the virtual desktop of the runner.
            // The runner may briefly clip the client to the virtual desktop
            // after a resize. Retry only an unwritten corner or a cleared
            // off-screen edge, never a changed pixel hash. Test the first
            // complete capture against the reference without masking regions.
            Rect rect;
            if (!GetClientRect(handle, out rect)) throw new InvalidOperationException("No client.");
            bool oversized = rect.R > GetSystemMetrics(78) || rect.B > GetSystemMetrics(79);
            for (int attempt=0; ; attempt++) {
                const uint marker = 0x00FF00, clientOnly = 1, fullContent = 2;
                // A stale off-desktop surface can stay clipped across calls
                // with PW_RENDERFULLCONTENT. Only after observing a crop,
                // request a fresh client print on alternate attempts.
                bool fresh = oversized && attempt % 2 == 1;
                if (fresh) {
                    const uint invalidate = 0x0001, noChildren = 0x0040, updateNow = 0x0100;
                    if (!RedrawWindow(handle, IntPtr.Zero, IntPtr.Zero, invalidate | noChildren | updateNow))
                        throw new InvalidOperationException("Could not redraw the clipped client.");
                    Query(0u, IntPtr.Zero, 0);
                    int[] size = Client();
                    if (size[0] != rect.R || size[1] != rect.B)
                        throw new InvalidOperationException("Client size changed during capture.");
                }
                // Never compose two differently clipped PrintWindow calls in one
                // bitmap. Start every oversized attempt on an empty surface, so
                // that untouched pixels cannot pass as part of this attempt.
                const uint blackness = 0x00000042;
                if (oversized && !PatBlt(dc, 0, 0, rect.R, rect.B, blackness))
                    throw new InvalidOperationException("Could not clear the capture bitmap.");
                if (!SetPixelV(dc, rect.R-1, rect.B-1, marker))
                    throw new InvalidOperationException("Invalid client capture extent.");
                if (!PrintWindow(handle, dc, fresh ? clientOnly : clientOnly | fullContent))
                    throw new InvalidOperationException("PrintWindow failed.");
                bool black=ClearedEdge(dc, rect);
                if (!black && GetPixel(dc, rect.R-1, rect.B-1) != marker) {
                    if (fresh) clientOnlyRecoveries++;
                    break;
                }
                if (black) blackMargins++;
                clipped++;
                // Wait at most 1.2 s for the compositor after a resize. Never
                // retry a complete frame, including a mismatched pixel hash.
                if (attempt>=8 && oversized && allowVerifiedSource) {
                    CaptureDirect();
                    NeedsClient = true;
                    break;
                }
                if (attempt>=8) throw new InvalidOperationException(
                    $"PrintWindow clipped {rect.R}x{rect.B} repeatedly, desktop {GetSystemMetrics(78)}x{GetSystemMetrics(79)}, cleared edge {black}.");
                Thread.Sleep(150);
                CheckOwner();
            }
            CheckOwner();
        }
    }
    private void Post(uint msg, uint key, uint data) {
        CheckOwner();
        if (!PostMessageW(handle, msg, new UIntPtr(key), new IntPtr(unchecked((int)data))))
            throw new InvalidOperationException("PostMessageW failed.");
    }
    public void Key(uint key, bool repeat, bool up) {
        uint data = 1u | (MapVirtualKeyW(key, 0) << 16);
        if (repeat || up) data |= (1u << 30);
        if (up) data |= (1u << 31);
        Post(up ? 0x0101u : 0x0100u, key, data);
    }
    public void ClickSync(int x,int y) {
        var s = Client();
        if (x < 0 || x >= s[0] || y < 0 || y >= s[1]) throw new ArgumentOutOfRangeException();
        int point=x|(y<<16);
        Query(0x0200,IntPtr.Zero,point);
        Query(0x0201,new IntPtr(1),point);
        Query(0x0202,IntPtr.Zero,point);
    }
    public void Click(int x, int y) {
        var s = Client();
        if (x < 0 || x >= s[0] || y < 0 || y >= s[1]) throw new ArgumentOutOfRangeException();
        uint xy = (uint)(x | (y << 16));
        Post(0x0200, 0, xy);
        Post(0x0201, 1, xy);
        Post(0x0200, 1, xy);
        Post(0x0202, 0, xy);
    }
    public void Close() { Post(0x0010, 0, 0); }
}
'@

$Exe = (Resolve-Path -LiteralPath $Exe).ProviderPath
$Bank = (Resolve-Path -LiteralPath $Bank).ProviderPath
$Midi = (Resolve-Path -LiteralPath $Midi).ProviderPath
$OutputDir = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)).FullName
$evidence = [ordered]@{
    schema = 'pianino.m1.window.v1'
    commit = $env:GITHUB_SHA
    exe_sha256 = (Get-FileHash -LiteralPath $Exe).Hash.ToLowerInvariant()
    midi_sha256 = (Get-FileHash -LiteralPath $Midi).Hash.ToLowerInvariant()
    bank_sha256 = (Get-FileHash -LiteralPath $Bank).Hash.ToLowerInvariant()
    capture = 'PrintWindow/PW_CLIENTONLY + PW_RENDERFULLCONTENT, then PW_CLIENTONLY. On persistent oversized crop, request WM_PRINTCLIENT into a separate owner-thread DIB and verify all RGB pixels against the submitted source DIB.'
    client_surfaces = [Collections.Generic.List[object]]::new()
    input = 'Window messages to the child process only'
    physical_input = $false
    physical_sound = $false
    actions = [Collections.Generic.List[object]]::new()
    captures = [Collections.Generic.List[object]]::new()
    practice = [Collections.Generic.List[object]]::new()
    home_pointer = [Collections.Generic.List[object]]::new()
    studio_pointer = [Collections.Generic.List[object]]::new()
    keyboard_focus = [Collections.Generic.List[object]]::new()
    hud_capture = 'Submitted BGRA DIB before desktop composition, exported in --ci only'
    hud_alpha = [Collections.Generic.List[object]]::new()
    hud_captures = [Collections.Generic.List[object]]::new()
    hud_checks = [Collections.Generic.List[object]]::new()
    closed_runs = [Collections.Generic.List[object]]::new()
    resize_acknowledged = 0
    closed_cleanly = $false
    passed = $false
}
$clock = [Diagnostics.Stopwatch]::StartNew()
$child = $null
$window = $null
$priorDpi = [IntPtr]::Zero
$profileRoot = $null
$keyProfile = 'F2,F3,F4'

function Wait-PianinoState([string]$State, [string]$Action) {
    $deadline = $clock.ElapsedMilliseconds + 5000
    do {
        $current = $window.State()
        if ($current -eq 'Error') { throw "Rust reported Error after $Action" }
        if ($current -eq $State) {
            $evidence.actions.Add([ordered]@{
                ms=$clock.ElapsedMilliseconds; action=$Action; state=$current; keys=$keyProfile
            })
            Write-Host "$Action -> $current"
            return
        }
        Start-Sleep -Milliseconds 20
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "Timeout after $Action. Expected $State, observed $current."
}

function Set-PianinoClientSize([int]$Width, [int]$Height) {
    $window.Resize($Width, $Height)
    $deadline = $clock.ElapsedMilliseconds + 4500
    do {
        $size = $window.Client()
        if ($size[0] -eq $Width -and $size[1] -eq $Height -and $window.ResizeComplete($Width,$Height)) {
            $evidence.resize_acknowledged++
            return
        }
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "Expected client ${Width}x${Height}, observed $($size[0])x$($size[1])."
}

# The sidebar and applied text scale reflow Studio actions and its toolbar.
# Read the owned button's current physical bounds, then send the same real
# pointer input. Every caller still checks its exact destination and state.
function Click-PianinoStudioNav([int]$Slot) {
    $actions = @('performance','game','assist','music','new','source','versions')
    if ($Slot -lt 0 -or $Slot -ge $actions.Count) {
        throw "Unexpected Studio action slot: $Slot"
    }
    Click-PianinoStudioAction ('studio.' + $actions[$Slot])
}

function Click-PianinoStudioAction([string]$action) {
    $ordinal = $evidence.studio_pointer.Count + 1
    $relative = 'studio-pointer/{0:d3}-{1}' -f $ordinal,$action
    $target = Join-Path $OutputDir $relative
    $handle = $window.WindowHandle.ToInt64()
    $raw = & python -B (Join-Path $PSScriptRoot 'studio_action_point.py') --hwnd $handle --pid $child.Id --target $action --output $target
    if ($LASTEXITCODE -ne 0) { throw "Owned Studio button bounds unavailable: $action" }
    $point = ($raw -join "`n") | ConvertFrom-Json
    if ($point.hwnd -ne $handle -or $point.pid -ne $child.Id -or $point.target -cne $action -or $point.point.Count -ne 2) {
        throw 'Studio pointer preparation changed its owned destination'
    }
    $window.ClickSync([int]$point.point[0],[int]$point.point[1])
    $evidence.studio_pointer.Add([ordered]@{target=$action;pid=$child.Id;hwnd=$handle;point=$point.point;receipt="$relative/studio-action.json"})
}

# Home reflows when its section navigation or text scale changes. Read the
# actual owned UIA button rectangle, then preserve the ordinary pointer path.
# Exact downstream state, imported rows and protected-file checks still run.
function Click-PianinoHomeAction([string]$Action) {
    $ordinal = $evidence.home_pointer.Count + 1
    $relative = 'home-pointer/{0:d3}-{1}' -f $ordinal,$Action
    $target = Join-Path $OutputDir $relative
    $handle = $window.WindowHandle.ToInt64()
    $raw = & python -B (Join-Path $PSScriptRoot 'home_action_point.py') --hwnd $handle --pid $child.Id --action $Action --output $target
    if ($LASTEXITCODE -ne 0) { throw "Owned Home button bounds unavailable: $Action" }
    $point = ($raw -join "`n") | ConvertFrom-Json
    if ($point.hwnd -ne $handle -or $point.pid -ne $child.Id -or $point.action -cne $Action -or $point.point.Count -ne 2) {
        throw 'Home pointer preparation changed its owned destination'
    }
    $window.ClickSync([int]$point.point[0],[int]$point.point[1])
    $evidence.home_pointer.Add([ordered]@{action=$Action;pid=$child.Id;hwnd=$handle;point=$point.point;receipt="$relative/home-action.json"})
}

function Tab-PianinoToPlay {
    $relative = 'tab-focus/{0:d3}' -f ($evidence.keyboard_focus.Count + 1)
    $target = Join-Path $OutputDir $relative
    $handle = $window.WindowHandle.ToInt64()
    $raw = & python -B (Join-Path $PSScriptRoot 'studio_tab_focus.py') --hwnd $handle --pid $child.Id --output $target
    if ($LASTEXITCODE -ne 0) { throw 'Keyboard Tab navigation did not reach the owned Play action' }
    $focus = ($raw -join "`n") | ConvertFrom-Json
    if ($focus.hwnd -ne $handle -or $focus.pid -ne $child.Id -or $focus.target -cne 'studio.play' -or
        $focus.focused -cne 'studio.play' -or $focus.tabs -lt 1 -or $focus.tabs -gt 34) {
        throw 'Keyboard Tab receipt changed its owned destination'
    }
    $evidence.keyboard_focus.Add([ordered]@{pid=$child.Id;hwnd=$handle;target=$focus.target;tabs=$focus.tabs;receipt="$relative/tab-focus.json"})
}

function Test-PianinoHud([bool]$Visible, [string]$Action, [string]$FocusBefore) {
    $deadline = $clock.ElapsedMilliseconds + 3000
    do {
        $hud = $window.Hud()
        if (($null -ne $hud) -eq $Visible) {
            $entry = [ordered]@{
                ms=$clock.ElapsedMilliseconds; action=$Action; keys=$keyProfile; visible=$Visible
                state=$window.State(); focus_before=$FocusBefore
            }
            if ($Visible) {
                $behavior = $hud.HudBehavior()
                $entry['bounds'] = $hud.Bounds()
                $entry['ex_style'] = '0x{0:X8}' -f $behavior[0]
                $entry['hit_test'] = $behavior[1]
                $entry['mouse_activate'] = $behavior[2]
            }
            $entry['focus_after'] = $window.FocusState()
            if ($FocusBefore -ne $entry.focus_after) { throw "Focus changed during $Action." }
            $evidence.hud_checks.Add($entry)
            Write-Host "HUD $Action -> visible=$Visible $($entry.focus_after)"
            return
        }
        Start-Sleep -Milliseconds 20
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "Timeout waiting for HUD visible=$Visible after $Action"
}

function Get-PianinoBitmap($Target, [int]$Width, [int]$Height, [string]$FrameName = 'resize', [switch]$Direct) {
    if ($Target -ne $window) {
        $window.Snapshot()
        try { $raw = [IO.File]::ReadAllBytes($hudTemp) } finally { [IO.File]::Delete($hudTemp) }
        if ($raw.Length -ne $Width*$Height*4) { throw 'HUD size changed during export.' }
        $stats = [PianinoWindowProbe]::CheckPixels($raw, $Width, $Height)
        $evidence.hud_alpha.Add([ordered]@{
            transparent=$stats[0]; translucent=$stats[1]; opaque=$stats[2]
            cyan_notes=$stats[3]; purple_notes=$stats[4]; purple_keys=$stats[5]
            corner_alpha_levels=$stats[6]
        })
        $format = [Drawing.Imaging.PixelFormat]::Format32bppPArgb
        $bitmap = [Drawing.Bitmap]::new($Width, $Height, $format)
        try {
            $rect = [Drawing.Rectangle]::new(0, 0, $Width, $Height)
            $data = $bitmap.LockBits($rect, [Drawing.Imaging.ImageLockMode]::WriteOnly, $format)
            try {
                if ($data.Stride -ne $Width*4) { throw 'Unexpected stride.' }
                [Runtime.InteropServices.Marshal]::Copy($raw, 0, $data.Scan0, $raw.Length)
            } finally { $bitmap.UnlockBits($data) }
            return $bitmap
        } catch {
            $bitmap.Dispose()
            throw
        }
    }
    $Target.WaitForSurface()
    if ([IO.File]::Exists($directClientTemp) -or [IO.File]::Exists($clientTemp)) {
        throw 'Stale client frame pair.'
    }
    $bitmap = [Drawing.Bitmap]::new($Width, $Height, [Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try {
        $canvas = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc = $canvas.GetHdc()
            try {
                if ($Direct) { $Target.CaptureDirect() } else { $Target.Capture($dc, $true) }
            } finally { $canvas.ReleaseHdc($dc) }
        } finally { $canvas.Dispose() }
        # Direct owner prints must match the complete submitted RGB image.
        # Also compare the first compact frame and every frozen resize
        # against the actual submitted DIB, including all edge pixels.
        # A nonblack stale strip is not an accepted crop or a reason to retry.
        if ($Target.NeedsClient -or $Target.DirectClient -or $FrameName -in @('queue-order','queue-wide','compact','resize')) {
            $actual = $Target.Client()
            Write-Host "M1_CAPTURE_GEOMETRY $FrameName $($Target.CaptureGeometry())"
            if ($actual[0] -ne $Width -or $actual[1] -ne $Height) { throw 'Client size changed.' }
            if ($Target.DirectClient) {
                # The owner returned both files in the same message. Even
                # a later WM_PAINT must not change this submitted snapshot.
                if (![IO.File]::Exists($clientTemp) -or ![IO.File]::Exists($directClientTemp)) {
                    throw 'Missing atomic owner client frame pair.'
                }
                if ($FrameName -eq 'playing-direct') {
                    $before = $Target.Practice(0)
                    [void]$Target.WaitForFrame([int][Math]::Ceiling($before*1000/44100)+80)
                    if ($Target.Practice(0) -le $before) { throw 'Live capture clock did not advance.' }
                }
            } else {
                if ([IO.File]::Exists($clientTemp)) { throw 'Stale client frame.' }
                $Target.SubmittedClient()
            }
            try { $submitted = [IO.File]::ReadAllBytes($clientTemp) } finally { [IO.File]::Delete($clientTemp) }
            $format = [Drawing.Imaging.PixelFormat]::Format32bppRgb
            $rect = [Drawing.Rectangle]::new(0,0,$Width,$Height)
            $data = $bitmap.LockBits($rect, [Drawing.Imaging.ImageLockMode]::ReadWrite, $format)
            try {
                if ($data.Stride -ne $Width*4) { throw 'Unexpected client stride.' }
                $printed = [byte[]]::new($data.Stride*$Height)
                [Runtime.InteropServices.Marshal]::Copy($data.Scan0, $printed, 0, $printed.Length)
                if ($Target.DirectClient) {
                    try { $directBytes = [IO.File]::ReadAllBytes($directClientTemp) } finally {
                        [IO.File]::Delete($directClientTemp)
                    }
                    $matched = [PianinoWindowProbe]::VerifyClient($directBytes, $submitted, $Width, $Height, $false)
                    if ($matched -ne $Width*$Height) { throw 'Incomplete direct client comparison.' }
                    [Runtime.InteropServices.Marshal]::Copy($directBytes, 0, $data.Scan0, $directBytes.Length)
                } else {
                    $matched = [PianinoWindowProbe]::VerifyClient($printed, $submitted, $Width, $Height, $false)
                }
                $evidence.client_surfaces.Add([ordered]@{
                    name=$FrameName; width=$Width; height=$Height; matched=$matched; recovered=$Target.NeedsClient; direct=$Target.DirectClient
                     same_owner_capture=$Target.DirectClient
                })
                Write-Host "M1_SURFACE_PASS $FrameName $matched matched, recovered=$($Target.NeedsClient), direct=$($Target.DirectClient)"
            } finally { $bitmap.UnlockBits($data) }
        }
        return $bitmap
    } catch {
        $bitmap.Dispose()
        throw
    }
}

function Get-PianinoCaptureReceipt([string]$Name) {
    $matches=@($evidence.captures | Where-Object { $_.file -ceq "$Name.png" })
    if ($matches.Count -ne 1) { throw "Expected exactly one reference frame: $Name" }
    return $matches[0]
}

function Save-PianinoFrame([string]$Name, [string]$State, [int]$Width, [int]$Height,
                           [switch]$Hud, [int]$FreezeMs = 0) {
    $target = $window
    if ($Hud) { $target = $window.Hud() }
    if ($null -eq $target) { throw "No visible target for $Name." }
    $size = $target.Client()
    if ($Hud) { $Width = $size[0]; $Height = $size[1] }
    if ($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -le 0 -or
        $window.State() -ne $State) {
        throw "Unexpected state or client size before $Name."
    }
    $bitmap = Get-PianinoBitmap $target $Width $Height $Name
    try {
        if ($window.State() -ne $State) {
            throw "Unexpected transition during $Name."
        }
        if ($Hud) {
            $colors = [Collections.Generic.HashSet[int]]::new()
            $nonblack = 0
            $bright = 0
            $sampled = 0
            for ($y = 3; $y -lt $Height; $y += 9) {
                for ($x = 3; $x -lt $Width; $x += 9) {
                    $pixel = $bitmap.GetPixel($x, $y)
                    $rgb = $pixel.ToArgb() -band 0xFFFFFF
                    [void]$colors.Add($rgb)
                    if ($rgb -ne 0) { $nonblack++ }
                    if ($pixel.R -gt 128 -or $pixel.G -gt 128 -or $pixel.B -gt 128) { $bright++ }
                    $sampled++
                }
            }
            $colorCount = $colors.Count
        } else {
            $rect = [Drawing.Rectangle]::new(0,0,$Width,$Height)
            $data = $bitmap.LockBits($rect, [Drawing.Imaging.ImageLockMode]::ReadOnly, [Drawing.Imaging.PixelFormat]::Format32bppRgb)
            try {
                $colorCount,$nonblack,$bright,$sampled = [PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,$Width,$Height)
            } finally { $bitmap.UnlockBits($data) }
        }
        if ($colorCount -lt 8 -or $nonblack -lt 100 -or $bright -lt 10) {
            throw "Blank or incomplete image for $Name. Sampled colors $($colors.Count), bright pixels $bright."
        }
        if ($Name -in @('game-save','game-confirm')) {
            # Only inspect the two score regions. A missing card must fail
            # even if the brand, footer and action buttons still render.
            $leftInk=0
            $rightInk=0
            for ($y=183; $y -lt ($Height-278); $y++) {
                for ($x=53; $x -lt ($Width/2-27); $x+=2) {
                    $color=$bitmap.GetPixel($x,$y)
                    if ($color.B -gt 200 -and $color.R -gt 130) { $leftInk++ }
                    $color=$bitmap.GetPixel($x+$Width/2,$y)
                    if ($color.G -gt 190 -and $color.B -gt 120) { $rightInk++ }
                }
            }
            if ($leftInk -lt 20 -or $rightInk -lt 20) { throw "Missing notes at $Name A=$leftInk B=$rightInk" }
            $evidence.majestic[$Name]=@($leftInk,$rightInk)
        }
        $file = Join-Path $OutputDir "$Name.png"
        $bitmap.Save($file, [Drawing.Imaging.ImageFormat]::Png)
        $hash = (Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
        if ($Name -eq 'playing' -and $hash -eq (Get-PianinoCaptureReceipt 'ready').sha256) {
            throw 'Client did not change between ready and playing.'
        }
        $entry = [ordered]@{
            file="$Name.png"; state=$State; width=$Width; height=$Height; dpi=$size[2]
            keys=$keyProfile
            sha256=$hash; sampled=$sampled; colors=$colorCount; nonblack=$nonblack; bright=$bright
        }
        if ($Hud) {
            $ink = $evidence.hud_alpha[-1]
            $entry['note_pixels'] = @($ink.cyan_notes, $ink.purple_notes, $ink.purple_keys)
            $entry['corner_alpha_levels'] = $ink.corner_alpha_levels
            $readyKeys = $Name -in @('hud-virtual','hud-125','hud-70')
            $assistKeys = $readyKeys -or $Name -in @('hud-sharp','hud-practice')
            if ($assistKeys -and
                ($ink.cyan_notes -eq 0 -or $ink.purple_notes -ne 0 -or $ink.purple_keys -ne 0)) {
                throw 'Assist HUD must show player notes only, with no backing key highlights.'
            }
            # MIDI 78 is the black G key. Releasing Shift first must not
            # switch it to its white neighbour or erase the white legend.
            if ($assistKeys) {
                $lit = 0
                $inkCount = 0
                foreach ($x in 582..590) {
                    foreach ($y in 267..281) {
                        $px = $bitmap.GetPixel([int]($x*$Width/864),[int]($y*$Height/389))
                        if ($px.R -gt 185 -and $px.G -lt 135 -and $px.B -lt 165) { $lit++ }
                        if ($px.G -gt 180) { $inkCount++ }
                    }
                }
                $entry['held_g_pixels'] = $lit
                $entry['g_legend_pixels'] = $inkCount
                if ($Name -eq 'hud-sharp' -and ($lit -lt 16 -or $inkCount -lt 4)) {
                    throw "Held Shift+G feedback missing. Coral pixels $lit, white pixels $inkCount."
                }
                if ($Name -ne 'hud-sharp' -and $lit -gt 0) { throw "Stale black G on $Name." }
            }
            if ($readyKeys) {
                $n = 0
                foreach ($white in 0..35) {
                    foreach ($black in @($false,$true)) {
                        if ($black -and ($white -eq 35 -or ($white%7) -in @(2,6))) { continue }
                        $cx = 36 + 22*$white + $(if ($black) {22} else {10})
                        $cy = $(if ($black) {274} else {304})
                        $mark=0
                        foreach ($x in ($cx-4)..($cx+4)) {
                            foreach ($y in ($cy-7)..($cy+7)) {
                                $pixel=$bitmap.GetPixel([int]($x*$Width/864),[int]($y*$Height/389))
                                if (($black -and $pixel.G -gt 130) -or (!$black -and $pixel.G -lt 125)) { $mark++ }
                            }
                        }
                        if ($mark -lt 2) { throw "Missing legend for key $n ($cx,$cy), contrast pixels $mark" }
                        $n++
                    }
                }
                if ($n -ne 61) { throw 'Wrong Virtual Piano key count' }
                $entry['key_labels']=$n
            }
            if ($Name -eq 'hud-playing' -and ($ink.cyan_notes -eq 0 -or $ink.purple_notes -eq 0)) {
                throw 'Normal HUD lost a MIDI part.'
            }
        }
        if ($FreezeMs -gt 0) {
            Start-Sleep -Milliseconds $FreezeMs
            if ($window.State() -ne $State -or $null -eq $window.Hud()) {
                throw "HUD or phase changed while paused in $Name"
            }
            $again = Get-PianinoBitmap $target $Width $Height
            try {
                $stream = [IO.MemoryStream]::new()
                try {
                    $again.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
                    $stream.Position = 0
                    $nextHash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant()
                } finally { $stream.Dispose() }
            } finally { $again.Dispose() }
            if ($nextHash -ne $hash) { throw "Paused HUD changed during $Name." }
            $entry['pause_ms'] = $FreezeMs
            $entry['repeat_sha256'] = $nextHash
        }
        if ($Hud) { $evidence.hud_captures.Add($entry) } else { $evidence.captures.Add($entry) }
        Write-Host "Captured $Name ${Width}x${Height} at $($size[2]) DPI."
    } finally { $bitmap.Dispose() }
}

function Test-PianinoResize {
    $evidence['resize_checks'] = [Collections.Generic.List[object]]::new()
    foreach ($cycle in 1..3) {
        foreach ($referenceName in 'paused','compact') {
            $expected = Get-PianinoCaptureReceipt $referenceName
            Set-PianinoClientSize $expected.width $expected.height
            if ($window.State() -ne 'Paused') { throw 'Resize resumed playback.' }
            $bitmap = Get-PianinoBitmap $window $expected.width $expected.height
            try {
                $stream = [IO.MemoryStream]::new()
                try {
                    $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
                    $stream.Position = 0
                    $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant()
                } finally { $stream.Dispose() }
                $evidence.resize_checks.Add([ordered]@{
                    cycle=$cycle; file=$expected.file; sha256=$hash; identical=($hash -eq $expected.sha256)
                })
                if ($hash -ne $expected.sha256) {
                    $bitmap.Save((Join-Path $OutputDir 'resize-error.png'), [Drawing.Imaging.ImageFormat]::Png)
                    throw "Changed first paused capture during resize cycle $cycle at $($expected.file)."
                }
            } finally { $bitmap.Dispose() }
        }
    }
}

function Test-PianinoPaint {
    $bitmap = [Drawing.Bitmap]::new(1024, 640, [Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc = $graphics.GetHdc()
            try {
                for ($i = 0; $i -lt 3; $i++) { $window.Capture($dc) }
                $before = [PianinoWindowProbe]::GetGuiResources($child.Handle, 0)
                $timer = [Diagnostics.Stopwatch]::StartNew()
                for ($i = 0; $i -lt 50; $i++) { $window.Capture($dc) }
                $timer.Stop()
                $after = [PianinoWindowProbe]::GetGuiResources($child.Handle, 0)
                $evidence['paint_test'] = [ordered]@{
                    state='Paused'; width=1024; height=640; warmup=3; captures=50
                    total_ms=[Math]::Round($timer.Elapsed.TotalMilliseconds, 2)
                    gdi_before=$before; gdi_after=$after
                }
                if ($before -eq 0 -or $after -eq 0 -or $after -gt ($before + 2)) {
                    throw "Unexpected GDI handle counts $before -> $after"
                }
            } finally { $graphics.ReleaseHdc($dc) }
        } finally { $graphics.Dispose() }
        $copy = Join-Path $OutputDir 'pause-repeat.png'
        $bitmap.Save($copy, [Drawing.Imaging.ImageFormat]::Png)
        if ((Get-FileHash -LiteralPath $copy).Hash -ne (Get-PianinoCaptureReceipt 'compact').sha256) {
            throw 'Paused image changed during repeated paint.'
        }
        Remove-Item -LiteralPath $copy
        $evidence.paint_test['identical'] = $true
        Write-Host "50 paused renders, GDI objects $before -> $after"
    } finally { $bitmap.Dispose() }
}

function Send-PianinoKey([int]$Code) {
    $window.Key($Code, $false, $false)
    $window.Key($Code, $false, $true)
}

function Wait-PianinoMetric([string]$Step, [int]$Metric, [int]$Expected, [int]$Index = 0) {
    # A synchronous query can overtake the posted key-up or mouse message.
    $deadline = $clock.ElapsedMilliseconds + 2000
    do {
        $value = $window.Practice($Metric, $Index)
        if ($value -eq $Expected) {
            $evidence.review.checks.Add([ordered]@{
                step=$Step; metric=$Metric; index=$Index; value=$value
            })
            return
        }
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "T27 $Step. Metric $Metric at $Index expected $Expected, observed $value."
}

function Write-PianinoReviewMidi([string]$Path) {
    # SMF 0, PPQ 100, 120 BPM, explicit 4/4. Two C3+C4 pairs per bar
    # at 500 and 1500 ms. Each lasts 20 ticks. EOT is at exactly 8 s.
    $track = [Collections.Generic.List[byte]]::new()
    $track.AddRange([byte[]](0,255,88,4,4,2,24,8))
    foreach ($i in 0..7) {
        if ($i -eq 0) { $track.Add(100) }
        else { $track.AddRange([byte[]](129,52)) } # 180 ticks
        $track.AddRange([byte[]](144,48,70,0,144,60,85,20,128,48,0,0,128,60,0))
    }
    $track.AddRange([byte[]](80,255,47,0))
    if ($track.Count -ne 147) { throw 'Unexpected T27 track length.' }
    $header = [byte[]](77,84,104,100,0,0,0,6,0,0,0,1,0,100,77,84,114,107,0,0,0,$track.Count)
    [IO.File]::WriteAllBytes($Path, $header + $track.ToArray())
}

function Test-PianinoPractice([string]$Step, [int]$Hits, [int]$Wrong, [int]$Speed, [int]$Held = 0) {
    $deadline = $clock.ElapsedMilliseconds + 2000
    do {
        $r = [ordered]@{
            step=$Step; frame=$window.Practice(0,0); hits=$window.Practice(1,0); wrong=$window.Practice(2,0)
            points=$window.Practice(3,0); focus=$window.Practice(4,0); speed=$window.Practice(5,0)
            held78=$window.Practice(6,78); missed=$window.Practice(7,0); total=$window.Practice(8,0)
            level=$window.Practice(9,0); offer=$window.Practice(10,0); ceiling=$window.Practice(11,0)
        }
        if ($r.hits -eq $Hits -and $r.wrong -eq $Wrong -and $r.speed -eq $Speed -and $r.held78 -eq $Held) {
            $evidence.practice.Add($r)
            return
        }
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "Unexpected result for $Step. Observed $($r | ConvertTo-Json -Compress)."
}

function Get-PianinoWindow([switch]$AllowLoading,[switch]$AllowStartupFailure) {
    $deadline = $clock.ElapsedMilliseconds + 8000
    do {
        $child.Refresh()
        if ($child.HasExited) { throw "Rust exited before Ready, code $($child.ExitCode)." }
        $handle = $child.MainWindowHandle
        if ($handle -ne [IntPtr]::Zero) {
            $candidate = [PianinoWindowProbe]::new($child, $handle)
            if ($candidate.State() -ne 'Unknown') {
                # A visible HWND precedes explicit-file decoding. All ordinary
                # fixtures use this one readiness boundary; held-reader tests
                # deliberately opt out without adding arbitrary launch sleeps.
                if ($AllowLoading) { return $candidate }
                if ($candidate.Practice(690,0) -eq 0 -and $candidate.Practice(691,0) -eq 0) {
                    if ($candidate.Practice(695,0) -eq 3 -and $candidate.Practice(697,0) -ne 1 -and -not $AllowStartupFailure) {
                        throw "Explicit startup did not install its document: terminal=$($candidate.Practice(697,0)), failures=$($candidate.Practice(694,0))."
                    }
                    return $candidate
                }
            }
        }
        Start-Sleep -Milliseconds 10
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw 'No owned Pianino M1 top-level window.'
}

function Close-PianinoRun([string]$Expected) {
    if ($window.State() -ne $Expected) { throw "Unexpected state before closing $keyProfile" }
    $window.Close()
    if (-not $child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Unclean exit after WM_CLOSE.' }
    $evidence.closed_runs.Add([ordered]@{
        ms=$clock.ElapsedMilliseconds; keys=$keyProfile; state=$Expected; exit_code=$child.ExitCode
    })
}

function Wait-PianinoText([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+3500
    do {
        $got=$window.Practice($Metric,0)
        if ($got -eq $Expected) {
            $evidence.notation.checks.Add([ordered]@{step=$Step;metric=$Metric;value=$got})
            return
        }
        Start-Sleep -Milliseconds 12
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    $size=$window.Client()
    Save-PianinoFrame text-failure $window.State() $size[0] $size[1]
    throw "Notation $Step. Metric $Metric expected $Expected, observed $got."
}

. "$PSScriptRoot/document_loading_window.ps1"

$priorClientFrame = $env:PIANINO_CLIENT_FRAME
$priorDirectClientFrame = $env:PIANINO_DIRECT_CLIENT_FRAME
$clientTemp = Join-Path $OutputDir ([guid]::NewGuid().ToString() + '.bgrx')
$directClientTemp = Join-Path $OutputDir ([guid]::NewGuid().ToString() + '.bgrx')
try {
    $env:PIANINO_CLIENT_FRAME = $clientTemp
    $env:PIANINO_DIRECT_CLIENT_FRAME = $directClientTemp
    $priorDpi = [PianinoWindowProbe]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
    if ($priorDpi -eq [IntPtr]::Zero) { throw 'Unable to use physical pixel coordinates.' }
    $info = [Diagnostics.ProcessStartInfo]::new($Exe)
    $info.UseShellExecute = $false
    $hudTemp = Join-Path $OutputDir ([guid]::NewGuid().ToString() + '.bgra')
    $info.Environment['PIANINO_HUD_FRAME'] = $hudTemp
    $info.WorkingDirectory = Split-Path -Parent $Exe
    # Check the exact two-file startup before the unrelated large-window
    # capture tests. Keep the full regression and all its acceptance rules.
    $profileRoot = [IO.Directory]::CreateDirectory((Join-Path $OutputDir ([guid]::NewGuid().ToString()))).FullName
    $fixtureDir = Split-Path -Parent $Midi
    Initialize-PianinoLoadingProof
    $evidence['notation']=[ordered]@{checks=[Collections.Generic.List[object]]::new()}
    if ($CoversOnly) {
        . "$PSScriptRoot/library_covers.ps1"
        Test-PianinoLibraryCovers
        $evidence.schema='pianino.library-covers.window.v1'
        $evidence.closed_cleanly=$true
        $evidence.passed=$true
        return
    }
    if (-not $P09Only -and -not $CatalogOnly -and -not $CatalogMaterialOnly -and -not $CatalogDownloadOnly -and -not $CatalogVirtualOnly) {
        . "$PSScriptRoot/catalog_virtual_download_window.ps1"
        Test-CatalogVirtualDownloadIsolated
        if ($CatalogVirtualDownloadOnly) {
            # A focused VP queue receipt cannot satisfy the full package gate.
            $evidence.schema='pianino.catalog-virtual-download.window.v1'
            $evidence.closed_cleanly=$true
            $evidence.passed=$true
            return
        }
    }
    if (-not $P09Only -and -not $CatalogOnly -and -not $CatalogMaterialOnly -and -not $CatalogDownloadOnly) {
        . "$PSScriptRoot/catalog_virtual_window.ps1"
        Test-CatalogVirtualIsolated
        if ($CatalogVirtualOnly) {
            # A scoped VP material receipt cannot satisfy the full package gate.
            $evidence.schema='pianino.catalog-virtual.window.v1'
            $evidence.closed_cleanly=$true
            $evidence.passed=$true
            return
        }
    }
    if (-not $P09Only -and -not $CatalogOnly -and -not $CatalogMaterialOnly) {
        . "$PSScriptRoot/catalog_download_window.ps1"
        Test-CatalogDownloadIsolated
        if ($CatalogDownloadOnly) {
            # Fixture queue execution alone never satisfies the full package gate.
            $evidence.schema='pianino.catalog-download.window.v1'
            $evidence.closed_cleanly=$true
            $evidence.passed=$true
            return
        }
    }
    if (-not $P09Only -and -not $CatalogOnly) {
        . "$PSScriptRoot/catalog_material_window.ps1"
        Test-CatalogMaterialIsolated
        if ($CatalogMaterialOnly) {
            # The focused preparation probe never satisfies the full package gate.
            $evidence.schema='pianino.catalog-material.window.v1'
            $evidence.closed_cleanly=$true
            $evidence.passed=$true
            return
        }
    }
    if (-not $P09Only) {
        . "$PSScriptRoot/catalog_window.ps1"
        Test-CatalogIsolated
        if ($CatalogOnly) {
            # A focused catalog proof cannot be presented as full M1 acceptance.
            $evidence.schema='pianino.catalog.window.v1'
            $evidence.closed_cleanly=$true
            $evidence.passed=$true
            return
        }
    }
    . "$PSScriptRoot/p09_window.ps1"
    Test-P09Isolated
    if ($P09Only) {
        # This receipt is deliberately distinct from full M1 acceptance.
        $evidence.schema='pianino.p09.window.v1'
        $evidence.closed_cleanly=$true
        $evidence.passed=$true
        return
    }
    . "$PSScriptRoot/notifications_window.ps1"
    Test-NotificationsIsolated
    . "$PSScriptRoot/data_window.ps1"
    Test-DataIsolated
    . "$PSScriptRoot/legacy_recovery_window.ps1"
    Test-LegacyRecoveryIsolated
    . "$PSScriptRoot/library_startup.ps1"
    Test-PianinoPortableStartup
    Test-PianinoLoadingStartup
    $evidence.portable_startup['observations']=@($evidence.notation.checks.ToArray())
    function Get-PianinoResources {
        $child.Refresh()
        return [ordered]@{
            handles=$child.HandleCount
            gdi=[PianinoWindowProbe]::GetGuiResources($child.Handle,0)
            user=[PianinoWindowProbe]::GetGuiResources($child.Handle,1)
            private_bytes=$child.PrivateMemorySize64
            working_set=$child.WorkingSet64
        }
    }
    . "$PSScriptRoot/library_import.ps1"
    Test-PianinoImportPanel
    if ($FirstStart) {
        . "$PSScriptRoot/library_migrated_start.ps1"
        Test-PianinoMigratedStartup
    }
    [IO.Directory]::Delete($profileRoot,$true)
    $profileRoot=$null
    foreach ($item in @('--ci','--extended-keys', $Bank, $Midi)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready Launch
    Set-PianinoClientSize 1366 768
    Send-PianinoKey 0x73
    Start-Sleep -Milliseconds 100
    Wait-PianinoState Ready 'Stop disabled before start'
    Save-PianinoFrame ready Ready 1366 768
    Send-PianinoKey 0x71
    Wait-PianinoState Playing F2
    Start-Sleep -Milliseconds 1100
    Save-PianinoFrame playing Playing 1366 768
    # Explicit regression: capture a moving client, let the real playback
    # clock advance, then compare every RGB pixel of the original pair.
    $livePair=Get-PianinoBitmap $window 1366 768 'playing-direct' -Direct
    try {
        $livePair.Save((Join-Path $OutputDir 'playing-direct.png'), [Drawing.Imaging.ImageFormat]::Png)
    } finally { $livePair.Dispose() }

    $window.Key(0x72, $false, $false)
    Wait-PianinoState Paused F3
    $window.Key(0x72, $true, $false)
    $window.Key(0x72, $false, $true)
    Start-Sleep -Milliseconds 280
    if ($window.State() -ne 'Paused') { throw 'Held F3 resumed playback.' }
    Wait-PianinoState Paused 'F3 repeat ignored'
    Save-PianinoFrame paused Paused 1366 768
    # Always exercise the direct path, even when the desktop happens to
    # return a complete PrintWindow frame. Require an identical paused PNG.
    $directFrame=Get-PianinoBitmap $window 1366 768 'paused-direct' -Direct
    try {
        $directPath=Join-Path $OutputDir 'paused-direct.png'
        $directFrame.Save($directPath, [Drawing.Imaging.ImageFormat]::Png)
        if ((Get-FileHash -LiteralPath $directPath).Hash -ne (Get-PianinoCaptureReceipt 'paused').sha256) {
            throw 'Direct WM_PRINTCLIENT differs from the paused reference.'
        }
        $evidence['direct_pause_sha256']=(Get-FileHash -LiteralPath $directPath).Hash.ToLowerInvariant()
    } finally { $directFrame.Dispose() }
    Set-PianinoClientSize 1024 640
    Save-PianinoFrame compact Paused 1024 640
    Test-PianinoPaint
    Test-PianinoResize
    $focus = $window.FocusState()
    Test-PianinoHud $false 'Initial state' $focus
    Send-PianinoKey 0x2D
    Test-PianinoHud $true 'Insert while paused' $focus
    Save-PianinoFrame hud-paused Paused -Hud -FreezeMs 350
    $original = $window.Hud().Bounds()
    Send-PianinoKey 0x24
    Send-PianinoKey 0x27
    Send-PianinoKey 0x27
    Send-PianinoKey 0x28
    Send-PianinoKey 0x28
    Start-Sleep -Milliseconds 200
    Test-PianinoHud $true 'Home and arrow keys' $focus
    Save-PianinoFrame hud-settings Paused -Hud
    $moved = $window.Hud().Bounds()
    if ($moved[0] -eq $original[0] -and $moved[1] -eq $original[1]) { throw 'HUD did not move.' }
    Send-PianinoKey 0x1B
    Start-Sleep -Milliseconds 180
    Test-PianinoHud $true 'Escape restores position' $focus
    if (($window.Hud().Bounds() -join ',') -ne ($original -join ',')) { throw 'Position was not restored.' }
    Send-PianinoKey 0x2D
    Test-PianinoHud $false 'Insert hide' $focus
    # Practice sends a synchronous query. A posted Home can still be in
    # the queue when it arrives. Dispatch both key messages before probing.
    $window.Tap(0x24)
    if($window.Practice(131,0) -ne 1){throw 'HUD controls not open'}
    foreach($point in @(154,490,534,724)) { $window.ClickSync($point,32) }
    $evidence['hud_mouse']=@(0..3 | ForEach-Object {$window.Practice(130,$_)})
    if(($evidence.hud_mouse -join ',') -ne '45,50,95,92'){throw "Incorrect HUD draft $($evidence.hud_mouse)"}
    Save-PianinoFrame exchange-hud Paused 1024 640
    foreach($point in @(300,344,680,870)) { $window.ClickSync($point,32) }
    $values=@(0..3 | ForEach-Object {$window.Practice(130,$_)})
    if(($values -join ',') -ne '50,45,100,96'){throw 'HUD buttons did not return to defaults'}
    $window.ClickSync(154,32)
    $window.ClickSync(580,106)
    if($window.Practice(131,0) -ne 0 -or $window.Practice(130,0) -ne 50){throw 'HUD mouse cancellation failed'}
    Send-PianinoKey 0x2D
    Test-PianinoHud $true 'Insert restore' $focus
    Send-PianinoKey 0x72
    Wait-PianinoState Playing 'F3 resume'
    Start-Sleep -Milliseconds 350
    Save-PianinoFrame hud-playing Playing -Hud
    if ($evidence.hud_captures[0].sha256 -eq $evidence.hud_captures[2].sha256) {
        throw 'HUD did not change after resume.'
    }
    Send-PianinoKey 0x2D
    Test-PianinoHud $false 'Hide during playback' $focus
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped F4
    Start-Sleep -Milliseconds 150
    Save-PianinoFrame stopped Stopped 1024 640

    # R2 reserves the left rail and reflows the transport beside it. Retain
    # each current owned button rectangle before the ordinary mouse click.
    Click-PianinoStudioAction 'studio.play'
    Wait-PianinoState Playing 'Click play'
    Click-PianinoStudioAction 'studio.pause'
    Wait-PianinoState Paused 'Click pause'
    Click-PianinoStudioAction 'studio.pause'
    Wait-PianinoState Playing 'Click resume'
    Click-PianinoStudioAction 'studio.stop'
    Wait-PianinoState Stopped 'Click stop'
    # The R2 mode/destination header precedes transport in the real Tab order.
    # Observe each actual focus transition; Enter still performs the one Start.
    Tab-PianinoToPlay
    Send-PianinoKey 0x0D
    Wait-PianinoState Playing 'Tab Enter play'
    Send-PianinoKey 0x09
    Send-PianinoKey 0x20
    Wait-PianinoState Paused 'Tab Space pause'
    Send-PianinoKey 0x09
    Send-PianinoKey 0x0D
    Wait-PianinoState Stopped 'Tab Enter stop'

    # The manual rehearsal count-in and the music share one control path.
    $focus = $window.FocusState()
    Send-PianinoKey 0x4D
    Send-PianinoKey 0x2D
    Test-PianinoHud $true 'Show before count-in' $focus
    $countStart = $clock.ElapsedMilliseconds
    Send-PianinoKey 0x71
    Wait-PianinoState CountIn 'F2 count-in'
    Start-Sleep -Milliseconds 320
    Send-PianinoKey 0x72
    Wait-PianinoState CountPaused 'F3 freeze count-in'
    $pauseStart = $clock.ElapsedMilliseconds
    Save-PianinoFrame hud-count CountPaused -Hud -FreezeMs 1280
    $pauseMs = $clock.ElapsedMilliseconds - $pauseStart
    Send-PianinoKey 0x72
    Wait-PianinoState CountIn 'F3 resume count-in'
    Wait-PianinoState Playing 'Count-in completed'
    $activeMs = $clock.ElapsedMilliseconds - $countStart - $pauseMs
    $evidence['count_in'] = [ordered]@{active_ms=$activeMs; paused_ms=$pauseMs; nominal_ms=3000}
    if ($activeMs -lt 2850 -or $activeMs -gt 4800) {
        throw "Unexpected active count-in duration $activeMs ms"
    }
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped 'Stop after count-in'
    Send-PianinoKey 0x71
    Wait-PianinoState CountIn 'F2 second count-in'
    Send-PianinoKey 0x72
    Wait-PianinoState CountPaused 'Pause second count-in'
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped 'F4 cancel pending count-in'
    $deadline = $clock.ElapsedMilliseconds + 3300
    do {
        Start-Sleep -Milliseconds 50
        if ($window.State() -ne 'Stopped') { throw 'Cancelled count-in started late.' }
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    $evidence.count_in['cancelled_without_restart_ms'] = 3300
    Close-PianinoRun Stopped
    $window = $null
    $child.Dispose()
    $child = $null

    # Launch a second owned window with a different transport key layout.
    $keyProfile = 'F6,F4,F3'
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys', '--keys', $keyProfile, $Bank, $Midi)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'Remapped launch'
    Set-PianinoClientSize 1280 720
    $focus = $window.FocusState()
    Send-PianinoKey 0x2D
    Test-PianinoHud $true 'Insert in remapped profile' $focus
    Send-PianinoKey 0x71
    Start-Sleep -Milliseconds 200
    if ($window.State() -ne 'Ready') { throw 'Default F2 started playback in the F6 profile.' }
    Wait-PianinoState Ready 'F2 ignored'
    Send-PianinoKey 0x75
    Wait-PianinoState Playing 'F6 start'
    $playStart = $clock.ElapsedMilliseconds
    # Two distinct taps. They must not collapse into one pause or a held key.
    Send-PianinoKey 0x73
    Send-PianinoKey 0x73
    Start-Sleep -Milliseconds 200
    Wait-PianinoState Playing 'Rapid F4 pair'
    $remaining = 1250 - ($clock.ElapsedMilliseconds - $playStart)
    if ($remaining -gt 0) { Start-Sleep -Milliseconds $remaining }
    # No secondary stage or hidden HUD. The complete state suffix is checked.
    Test-PianinoHud $true 'Ordinary studio at remapped start' $focus
    Send-PianinoKey 0x56
    Start-Sleep -Milliseconds 90
    Wait-PianinoState Playing 'V leaves normal transport running'
    Test-PianinoHud $true 'V keeps overlay and focus' $focus
    Send-PianinoKey 0x73
    Wait-PianinoState Paused 'F4 pauses in studio'
    Save-PianinoFrame studio-paused Paused 1280 720
    foreach ($key in @(0x23,0x56,0x1B)) {
        Send-PianinoKey $key
        Start-Sleep -Milliseconds 90
        Wait-PianinoState Paused "Paused studio unchanged for key $key"
        Test-PianinoHud $true "Overlay remains visible for key $key" $focus
    }
    Save-PianinoFrame studio-paused-after Paused 1280 720
    if ($evidence.captures[-1].sha256 -ne $evidence.captures[-2].sha256) {
        throw 'V, End or Esc changed the paused studio.'
    }
    Send-PianinoKey 0x72
    Wait-PianinoState Stopped 'F3 stops in studio'
    Test-PianinoHud $true 'HUD remains on after stop' $focus
    Send-PianinoKey 0x75
    Wait-PianinoState Playing 'F6 with visible HUD'
    Send-PianinoKey 0x72
    Wait-PianinoState Stopped 'F3 stop with visible HUD'
    Test-PianinoHud $true 'HUD after remapped stop' $focus
    Send-PianinoKey 0x75
    Wait-PianinoState Playing 'F6 restart'
    Close-PianinoRun Playing
    $window = $null
    $child.Dispose()
    $child = $null
    $keyProfile = 'F2,F3,F4'
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys', '--part', 'easy', $Bank, $Midi)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'Accompaniment ready'
    Set-PianinoClientSize 1366 768
    Save-PianinoFrame practice Ready 1366 768
    # A runner without an active input desktop can report null focus.
    # Send focus messages to the child only. All notes use WM_KEYDOWN/UP.
    $window.SimulateFocus($true)
    Test-PianinoPractice 'Initial split' 0 0 100
    $focus = $window.FocusState()
    Send-PianinoKey 0x2D
    Test-PianinoHud $true 'Virtual Piano ready' $focus
    Save-PianinoFrame hud-virtual Ready -Hud
    # Probe both ends before starting the audio clock. Display zoom can be
    # limited by the visible owner area on a narrow runner. Keep both the
    # requested zoom and the actual pixel dimensions in the capture log.
    $baseHud = $window.Hud().Bounds()
    $evidence.hud_captures[-1]['zoom_percent'] = 100
    foreach ($steps in @(5,-6)) {
        $zoom = 100 + 5*$steps
        $window.AdjustHudZoom($steps)
        Test-PianinoHud $true "Virtual Piano zoom $zoom%" $focus
        $bounds = $window.Hud().Bounds()
        $expected = $baseHud[2]*$zoom/100
        if (($zoom -gt 100 -and ($bounds[2] -le $baseHud[2] -or $bounds[2] -gt $expected+1)) -or
            ($zoom -lt 100 -and [Math]::Abs($bounds[2]-$expected) -gt 1) -or
            [Math]::Abs($bounds[3]-$bounds[2]*389/864) -gt 1) {
            throw "Unexpected HUD size at $zoom% zoom: $($bounds[2])x$($bounds[3])."
        }
        Save-PianinoFrame "hud-$zoom" Ready -Hud
        $evidence.hud_captures[-1]['zoom_percent'] = $zoom
        $window.AdjustHudZoom(-$steps)
        if (($window.Hud().Bounds() -join ',') -ne ($baseHud -join ',')) {
            throw "Virtual Piano did not return to its original bounds after $zoom% zoom."
        }
    }
    Send-PianinoKey 0x71
    Wait-PianinoState Playing 'Start accompaniment'
    [void]$window.WaitForFrame(340)
    $window.Key(0x10,$false,$false)
    $window.Key(0x47,$false,$false)
    $window.Key(0x10,$false,$true)
    $window.Key(0x47,$true,$false)
    $window.Key(0x47,$false,$false)
    Test-PianinoPractice 'First F sharp, hold, autorepeat, duplicate' 1 0 100 1
    Save-PianinoFrame hud-sharp Playing -Hud
    $window.SimulateFocus($false)
    Wait-PianinoState Paused 'Focus loss on held key'
    $frozen = $window.Practice(0,0)
    Send-PianinoKey 0x46
    $window.SimulateFocus($true)
    Start-Sleep -Milliseconds 300
    Wait-PianinoState Paused 'Focus restored without resume'
    Test-PianinoPractice 'Frozen score and released key' 1 0 100
    if ($window.Practice(0,0) -ne $frozen) { throw 'Audio clock advanced on pause.' }
    Send-PianinoKey 0x72
    Wait-PianinoState Playing 'Resume practice'
    $window.Key(0x47,$true,$false)
    $window.Key(0x47,$false,$true)
    [void]$window.WaitForFrame(897)
    Send-PianinoKey 0x46
    Test-PianinoPractice 'New E after resume' 2 0 100
    Save-PianinoFrame live Playing 1366 768
    $focus = $window.FocusState()
    Test-PianinoHud $true 'Practice HUD' $focus
    Save-PianinoFrame hud-practice Playing -Hud
    Send-PianinoKey 0x48
    Test-PianinoHud $true 'H is a playable note during Assist' $focus
    Test-PianinoPractice 'Wrong pitch, no duplicate credit' 2 1 100
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped 'Stop accompaniment'
    Send-PianinoKey 0x22
    Test-PianinoPractice 'Changed speed before start' 0 0 85
    Wait-PianinoState Ready 'Recalculated at 85 percent'
    Send-PianinoKey 0x71
    Wait-PianinoState Playing 'Restart on fresh plan'
    [void]$window.WaitForFrame(1250)
    Test-PianinoPractice 'Backing earns nothing' 0 0 85
    if ($window.Practice(7,0) -lt 1 -or $window.Practice(3,0) -ne 0) { throw 'Expected missed attack, no points.' }
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped 'Cancel training'
    Close-PianinoRun Stopped
    $child.Dispose()
    $child=$null

    # Format 0, PPQN 100, 120 BPM. Eight equal C4 attacks over C2.
    # First at 500 ms, then 600 ms apart. No time override in the player.
    $exercise=Join-Path $OutputDir 'Восемь нот.mid'
    $bytes = [Collections.Generic.List[byte]]::new()
    $bytes.AddRange([byte[]](77,84,104,100,0,0,0,6,0,0,0,1,0,100,77,84,114,107,0,0,0,132))
    foreach($i in 1..8) {
        $bytes.AddRange([byte[]](100,144,36,70,0,144,60,85,20,128,36,0,0,128,60,0))
    }
    $bytes.AddRange([byte[]](0,255,47,0))
    [IO.File]::WriteAllBytes($exercise,$bytes.ToArray())
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys','--layout','studio','--part','easy',$Bank,$exercise)) { $info.ArgumentList.Add($item) }
    $child=[Diagnostics.Process]::Start($info)
    $window=Get-PianinoWindow
    Wait-PianinoState Ready 'Eight attacks'
    Send-PianinoKey 0x2D
    Test-PianinoHud $true 'Studio layout' ($window.FocusState())
    Save-PianinoFrame hud-studio Ready -Hud
    Send-PianinoKey 0x2D
    Test-PianinoHud $false 'Hide Studio layout' ($window.FocusState())
    Set-PianinoClientSize 1024 640
    $window.SimulateFocus($true)
    foreach($attempt in @(@(6,100),@(7,100),@(8,70),@(8,85))) {
        $hits=$attempt[0]
        $speed=$attempt[1]
        if ($speed -eq 70) { Send-PianinoKey 0x22; Send-PianinoKey 0x22 }
        if ($speed -eq 85) { Send-PianinoKey 0x21 }
        if ($speed -lt 100) { Test-PianinoPractice "Changed to $speed" 0 0 $speed }
        Send-PianinoKey 0x71
        Wait-PianinoState Playing "Exercise $hits at $speed"
        for ($i=0; $i -lt $hits; $i++) {
            [void]$window.WaitForFrame([int]((500 + 600*$i)*100/$speed)-4)
            Send-PianinoKey 0x51
        }
        Wait-PianinoState Finished "Exercise completed $hits at $speed"
        Test-PianinoPractice "Played $hits of 8 at $speed" $hits 0 $speed
        if ($window.Practice(8,0) -ne 8 -or $window.Practice(7,0) -ne (8-$hits)) {
            throw 'The assigned attack count did not match the completed result.'
        }
        if ($hits -eq 7) { Save-PianinoFrame progress Finished 1024 640 }
        if ($speed -eq 85) { Save-PianinoFrame faster Finished 1024 640 }
    }
    Close-PianinoRun Finished
    Remove-Item -LiteralPath $exercise
    $child.Dispose()
    $child=$null

    # T27 / P02. Exercise the same window and audio clock as an ordinary
    # local performance. Only the player owns C4; C3 is the accompaniment.
    $reviewStart = $clock.ElapsedMilliseconds
    $fourBars = Join-Path $OutputDir 'Четыре такта.mid'
    Write-PianinoReviewMidi $fourBars
    $practiceDir = Join-Path ([IO.Path]::GetDirectoryName($fourBars)) 'Practice-CSV'
    $info.Environment['PIANINO_PRACTICE_DIR'] = $practiceDir
    $evidence['review'] = [ordered]@{
        midi_sha256=(Get-FileHash -LiteralPath $fourBars).Hash.ToLowerInvariant()
        checks=[Collections.Generic.List[object]]::new()
        trigger_frames=[Collections.Generic.List[int]]::new()
        planned_offsets_ms=@(-75,54)
    }
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys','--layout','studio','--part','easy',$Bank,$fourBars)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    [void]$info.Environment.Remove('PIANINO_PRACTICE_DIR')
    Wait-PianinoState Ready 'T27 four-bar performance'
    Set-PianinoClientSize 1024 640
    $window.SimulateFocus($true)
    Wait-PianinoMetric 'Eight human attacks' 8 8
    Send-PianinoKey 0x71
    Wait-PianinoState Playing 'T27 start'
    # Bar 1 early and late. Bar 2 skip 2500 ms. Bar 3 add a C#4.
    foreach ($ms in 425,1554,3496,4496,5000,5496) {
        $pitchKey = if ($ms -eq 5000) { 0x57 } else { 0x51 }
        $evidence.review.trigger_frames.Add($window.StrikeAt($ms, $pitchKey))
    }
    [void]$window.WaitForFrame(6100)
    Send-PianinoKey 0x72
    Wait-PianinoState Paused 'T27 pause in fourth bar'
    $frozen = $window.Practice(0,0)
    Send-PianinoKey 0x57
    Start-Sleep -Milliseconds 220
    Wait-PianinoMetric 'Paused input excluded' 20 7
    Wait-PianinoMetric 'Paused clock' 0 $frozen
    Send-PianinoKey 0x72
    Wait-PianinoState Playing 'T27 resume'
    foreach ($ms in 6496,7496) {
        $evidence.review.trigger_frames.Add($window.StrikeAt($ms, 0x51))
    }
    Wait-PianinoState Finished 'T27 full result'
    Test-PianinoPractice 'T27 seven hits, one extra' 7 1 100
    Wait-PianinoMetric 'One miss' 7 1
    Wait-PianinoMetric 'Eight expected plus one extra' 20 9
    $evidence.review['accepted_frames'] = @($window.Practice(27,0), $window.Practice(27,1))
    Wait-PianinoMetric 'Early hit' 25 1
    Wait-PianinoMetric 'Late hit' 26 1
    $originalPoints = $window.Practice(3,0)
    if ($originalPoints -le 0) { throw 'T27 original score was empty.' }
    Send-PianinoKey 0x42
    Wait-PianinoMetric 'B opens review' 12 1
    Wait-PianinoMetric 'Three problem bars' 13 3
    Wait-PianinoMetric 'Miss rate 1/2' 21 2 0
    Wait-PianinoMetric 'Extra rate 1/3' 21 3 1
    Wait-PianinoMetric 'Two imprecise hits' 21 1 2
    Wait-PianinoMetric 'Initially selected bar 2' 14 88200
    Send-PianinoKey 0x28
    Send-PianinoKey 0x28
    Wait-PianinoMetric 'Select timing errors' 14 0
    Send-PianinoKey 0x27
    Set-PianinoClientSize 1280 720
    Save-PianinoFrame review Finished 1280 720
    Send-PianinoKey 0x25
    Set-PianinoClientSize 880 520
    Save-PianinoFrame review-compact Finished 880 520
    $window.ClickSync(235,471)
    $historyDeadline = $clock.ElapsedMilliseconds + 6000
    do {
        Start-Sleep -Milliseconds 30
        $csvPaths = @(Get-ChildItem -LiteralPath $practiceDir -Filter 'practice-*.csv' -ErrorAction SilentlyContinue)
    } until ($csvPaths.Count -gt 0 -or $clock.ElapsedMilliseconds -ge $historyDeadline)
    if ($csvPaths.Count -ne 1) { throw 'Missing or duplicated practice history export' }
    $historyCsv = @(Import-Csv -LiteralPath $csvPaths[0].FullName -Delimiter ';' -Encoding utf8)
    if ($historyCsv.Count -ne 1 -or $historyCsv[0].'Статус' -ne 'Завершено' -or
        $historyCsv[0].'Скорость %' -ne '100' -or $historyCsv[0].'Очки' -ne "$originalPoints" -or
        $historyCsv[0].'Пропуски' -ne '1' -or $historyCsv[0].'Лишние' -ne '1' -or
        $historyCsv[0].'План SHA256' -cnotmatch '^[a-f0-9]{64}$') {
        throw 'Wrong finished practice history'
    }
    Write-Host 'M1_PRACTICE_CSV_PASS exact session, score, plan, missed and extra notes'
    Send-PianinoKey 0x26
    Wait-PianinoMetric 'Select bar 3' 14 176400
    Wait-PianinoMetric 'Exclusive end' 15 264600
    $window.Click(880-130,520-48)
    Wait-PianinoMetric 'Click opens selected exercise' 12 2
    Wait-PianinoMetric 'Original assignment' 17 0
    Send-PianinoKey 0xBB
    Wait-PianinoMetric 'Include adjacent bar' 15 352800
    Send-PianinoKey 0xBD
    Wait-PianinoMetric 'Restore single bar' 15 264600
    Send-PianinoKey 0x4C
    Wait-PianinoMetric 'Choose right hand' 17 1
    Send-PianinoKey 0x4C
    Wait-PianinoMetric 'Choose left hand' 17 2
    Send-PianinoKey 0x4C
    Wait-PianinoMetric 'Return to original assignment' 17 0
    Send-PianinoKey 0x4C
    Wait-PianinoMetric 'Reopen right hand' 17 1
    Wait-PianinoMetric 'First C3 remains left' 24 0 8
    Wait-PianinoMetric 'First C4 belongs to right hand' 24 1 9
    Send-PianinoKey 0x20
    Wait-PianinoMetric 'Move C3 to right hand' 24 1 8
    Send-PianinoKey 0x0D
    Wait-PianinoMetric 'Reject overlapping C3 and C4' 22 1
    Wait-PianinoMetric 'Failed preflight keeps original score' 3 $originalPoints
    Send-PianinoKey 0x20
    Wait-PianinoMetric 'Undo voice edit' 24 0 8
    Wait-PianinoMetric 'Clear setup error' 22 0
    Send-PianinoKey 0x54
    Wait-PianinoMetric 'Enable ladder' 19 100
    Wait-PianinoMetric 'Ladder starts at 50 percent' 18 50
    Send-PianinoKey 0x54
    Wait-PianinoMetric 'Choose 70 percent target' 19 70
    Send-PianinoKey 0x54
    Wait-PianinoMetric 'Choose 85 percent target' 19 85
    Send-PianinoKey 0x54
    Wait-PianinoMetric 'Disable automatic repeats' 19 0
    Wait-PianinoMetric 'Disable keeps initial speed' 18 50
    Send-PianinoKey 0x21
    Send-PianinoKey 0x21
    Send-PianinoKey 0x21
    Wait-PianinoMetric 'Manual full speed' 18 100
    Send-PianinoKey 0x22
    Wait-PianinoMetric 'Manual speed at 85 percent' 18 85
    Send-PianinoKey 0x4D
    Wait-PianinoMetric 'Exercise count-in enabled' 23 1
    Save-PianinoFrame drill-compact Finished 880 520
    Set-PianinoClientSize 1280 720
    Save-PianinoFrame drill Finished 1280 720
    Send-PianinoKey 0x0D
    Wait-PianinoState CountIn 'T27 start selected bar with count-in'
    Wait-PianinoMetric 'Exercise page' 12 3
    Wait-PianinoMetric 'Two right-hand attacks' 8 2
    Wait-PianinoState Playing 'T27 repeat after count-in'
    foreach ($ms in 500,1500) {
        [void]$window.WaitForFrame([int]($ms*100/85)-4)
        Send-PianinoKey 0x51
    }
    Wait-PianinoState Finished 'T27 single completed repeat'
    Test-PianinoPractice 'T27 fragment score only' 2 0 85
    Wait-PianinoMetric 'One complete pass' 16 1
    Wait-PianinoMetric 'Only two events in this pass' 20 2
    Send-PianinoKey 0x1B
    Wait-PianinoMetric 'Escape restores review' 12 1
    Test-PianinoPractice 'T27 restored full take and speed' 7 1 100
    Wait-PianinoMetric 'Original score restored' 3 $originalPoints
    Wait-PianinoMetric 'Original miss restored' 7 1
    Wait-PianinoMetric 'Original journal restored' 20 9
    Wait-PianinoMetric 'Same selected bar' 14 176400
    Wait-PianinoMetric 'Same selected end' 15 264600
    Send-PianinoKey 0x30
    Send-PianinoKey 0x23
    Send-PianinoKey 0x0D
    Wait-PianinoMetric 'All events, last note selects bar four' 14 264600
    Send-PianinoKey 0x1B
    Send-PianinoKey 0x32
    Wait-PianinoMetric 'Reopen third bar from priority list' 14 176400
    Send-PianinoKey 0x0D
    Wait-PianinoMetric 'Setup retains 85 percent' 18 85
    Send-PianinoKey 0x4D
    Wait-PianinoMetric 'No second count-in' 23 0
    Send-PianinoKey 0x54
    Wait-PianinoMetric 'Explicit progression to full speed' 19 100
    Send-PianinoKey 0x0D
    $pass=0
    foreach ($tempo in 85,85,100,100) {
        Wait-PianinoMetric "Pass $pass entered" 16 $pass
        Wait-PianinoState Playing "Exercise pass $pass"
        Wait-PianinoMetric "Tempo at pass $pass" 5 $tempo
        Wait-PianinoMetric "Unchanged targets at pass $pass" 8 2
        foreach ($ms in 500,1500) {
            [void]$window.WaitForFrame([int]($ms*100/$tempo)-6)
            Send-PianinoKey 0x51
        }
        $pass++
    }
    Wait-PianinoState Finished 'Exercise stopped after two successful passes at goal'
    Wait-PianinoMetric 'Four clean repeats' 16 4
    Wait-PianinoMetric 'Only two hits in final repeat' 1 2
    Save-PianinoFrame goal Finished 1280 720
    Send-PianinoKey 0x1B
    Wait-PianinoMetric 'Back after stepped tempo' 12 1
    Wait-PianinoMetric 'Score unchanged after four automatic repeats' 3 $originalPoints
    Send-PianinoKey 0x1B
    Wait-PianinoMetric 'Close panel, keep take' 12 0
    Send-PianinoKey 0x45
    Wait-PianinoMetric 'Inspect after a full take' 30 1
    Send-PianinoKey 0x0D
    Send-PianinoKey 0x56
    Send-PianinoKey 0x0D
    Wait-PianinoMetric 'Revised velocity is staged' 42 1
    Wait-PianinoMetric 'Scored version was not changed' 3 $originalPoints
    Send-PianinoKey 0x1B
    Wait-PianinoMetric 'Leave source card' 30 0
    Send-PianinoKey 0x42
    Wait-PianinoMetric 'Review the old performance after editing' 12 1
    Wait-PianinoMetric 'The nine old events survive an edit' 20 9
    Send-PianinoKey 0x1B
    Send-PianinoKey 0x71
    Wait-PianinoState Playing 'Revised version starts on explicit F2'
    Wait-PianinoMetric 'The new take begins at zero points' 3 0
    Send-PianinoKey 0x45
    Wait-PianinoMetric 'E during playback cannot open an editor' 30 0
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped 'Stop revised take'
    Close-PianinoRun Stopped
    Remove-Item -LiteralPath $fourBars
    $child.Dispose()
    $child = $null
    $evidence.review['elapsed_ms'] = $clock.ElapsedMilliseconds - $reviewStart

    # T36 in the real client. The long rests deliberately place the next
    # phrase beyond both the studio view and the endpoint reservation.
    $song=Join-Path $OutputDir 'Шесть фраз.mid'
    $bytes.Clear()
    $bytes.AddRange([byte[]](77,84,104,100,0,0,0,6,0,0,0,1,0,100,77,84,114,107,0,0,3,9))
    foreach($phrase in 0..5) {
        foreach($note in 0..15) {
            if ($note -gt 0) { $bytes.Add(40) }
            elseif ($phrase -eq 0) { $bytes.Add(100) }
            else { $bytes.AddRange([byte[]](142,88)) }
            $pitch=60+($note%5)
            $bytes.AddRange([byte[]](144,$pitch,84,20,128,$pitch,0))
        }
    }
    $bytes.AddRange([byte[]](0,255,47,0))
    if ($bytes.Count -ne 799) {throw 'Unexpected adaptive track length.'}
    [IO.File]::WriteAllBytes($song,$bytes.ToArray())
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys','--layout','studio','--part','easy',$Bank,$song)) { $info.ArgumentList.Add($item) }
    $child=[Diagnostics.Process]::Start($info)
    $window=Get-PianinoWindow
    Wait-PianinoState Ready 'Adaptive six-phrase fixture'
    Set-PianinoClientSize 1024 640
    $window.SimulateFocus($true)
    Test-PianinoPractice 'Selected Easy' 0 0 100
    if ($window.Practice(8,0) -ne 48) {throw 'Unexpected initial chart.'}
    Send-PianinoKey 0x71
    Wait-PianinoState Playing 'Start six phrases'
    $keyCodes=@(0x51,0x57,0x45,0x52,0x54)
    $hits=0
    foreach($phrase in 0..5) {
        $start=500 + $phrase*14000
        [void]$window.WaitForFrame($start-400)
        $level=if ($phrase -in 2,3) {0} else {1}
        Test-PianinoPractice "Phrase $($phrase+1)" $hits 0 100
        if ($window.Practice(9,0) -ne $level -or $window.Practice(10,0) -ne -1 -or $window.Practice(11,0) -ne 1) {
            throw "Unexpected active level, ceiling or premature offer for phrase $($phrase+1)."
        }
        if ($phrase -ge 2) {
            foreach($note in 0..15) {
                if (($note%4) -gt $level) {continue}
                [void]$window.WaitForFrame($start + $note*300 - 6)
                Send-PianinoKey $keyCodes[($note%5)]
                $hits++
            }
        }
        [void]$window.WaitForFrame($start+4370)
        Test-PianinoPractice "Played phrase $($phrase+1)" $hits 0 100
        if ($phrase -eq 2) { Save-PianinoFrame simplified Playing 1024 640 }
    }
    Wait-PianinoState Finished 'Completed within chosen ceiling'
    Test-PianinoPractice 'Medium offered after finish' 24 0 100
    if ($window.Practice(10,0) -ne 2 -or $window.Practice(8,0) -ne 40 -or $window.Practice(7,0) -ne 16) {
        throw 'Missing final recommendation or unexpected attack accounting.'
    }
    Save-PianinoFrame offer Finished 1024 640
    Send-PianinoKey 0x4e
    Wait-PianinoState Ready 'Explicit preview of Medium'
    Test-PianinoPractice 'New level without autoplay' 0 0 100
    Start-Sleep -Milliseconds 300
    if ($window.Practice(11,0) -ne 2 -or $window.Practice(8,0) -ne 72 -or $window.Practice(0,0) -ne 0) {
        throw 'Level preflight failed or started playback.'
    }
    Save-PianinoFrame accepted Ready 1024 640
    Close-PianinoRun Ready
    Remove-Item -LiteralPath $song
    # T25 / T32. Two C4 attacks with different channels, velocities and
    # releases. The later E4 and G4 have independent source identities.
    $child.Dispose()
    $child = $null
    $window = $null
    $editStart = $clock.ElapsedMilliseconds
    $editDir = [IO.Directory]::CreateDirectory((Join-Path $OutputDir ([guid]::NewGuid().ToString()))).FullName
    $duet = Join-Path $editDir 'Унисон.mid'
    $document = [IO.Path]::ChangeExtension($duet, '.pianino')
    $archive = [IO.Path]::ChangeExtension($duet, '.original.mid')
    $track1 = [byte[]](
        0,255,88,4,4,2,24,8,          # 4/4
        0,255,81,3,7,161,32,           # 120 BPM
        131,96,255,81,3,10,44,43,      # tick 480, 90 BPM
        30,144,60,88,120,128,60,13,   # tick 510
        130,74,144,64,72,120,128,64,14, # tick 960
        138,40,255,47,0               # tick 2400
    )
    $track2 = [byte[]](
        131,126,145,60,92,120,129,60,16, # tick 510
        134,42,145,67,75,120,129,67,17,  # tick 1440
        134,72,255,47,0                 # tick 2400
    )
    $head = [byte[]](77,84,104,100,0,0,0,6,0,1,0,2,1,224)
    $chunk = [byte[]](77,84,114,107,0,0,0)
    [IO.File]::WriteAllBytes($duet, $head + $chunk + $track1.Length + $track1 + $chunk + $track2.Length + $track2)
    $evidence['editor'] = [ordered]@{
        source_sha256=(Get-FileHash -LiteralPath $duet).Hash.ToLowerInvariant()
        ppq=480; source_start_ticks=@(510,510,960,1440); tempos_bpm=@(120,90)
        checks=[Collections.Generic.List[object]]::new()
    }

    function Wait-PianinoEdit([string]$Step, [int]$Metric, [int]$Expected) {
        $deadline = $clock.ElapsedMilliseconds + 2500
        do {
            $value = $window.Practice($Metric,0)
            if ($value -eq $Expected) {
                $evidence.editor.checks.Add([ordered]@{
                    step=$Step; metric=$Metric; value=$value; ms=$clock.ElapsedMilliseconds
                })
                return
            }
            Start-Sleep -Milliseconds 10
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        throw "Editor $Step. Metric $Metric expected $Expected, observed $value."
    }

    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys',$Bank,$duet)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T25 two-track unison'
    Set-PianinoClientSize 1280 720
    Save-PianinoFrame source-keyboard Ready 1280 720
    # At this exact 1280x720 R2 fixture the keyboard spans x=230..995;
    # C4 is the 15th of 29 white keys, x=599..622. The old x=640 hits D4.
    # Keep the ordinary keyboard pointer route and its two-source assertions.
    $window.Click(612,535)
    Wait-PianinoEdit 'Click keyboard C4 for sources' 30 1
    Wait-PianinoEdit 'C4 key has two sources' 36 2
    Send-PianinoKey 0x1B
    Wait-PianinoEdit 'Back to chart' 30 0
    # The rail and right-hand library bound this 10-second roll at x=275..994.
    # The fixture's C4 unison at tick 510 starts near x=313, centred at y=406.
    $window.Click(319,406)
    Wait-PianinoEdit 'Open source view from the piano roll' 30 1
    Wait-PianinoEdit 'First source' 31 0
    Wait-PianinoEdit 'Both C4 sources' 36 2
    Wait-PianinoEdit 'Original position' 32 510
    Wait-PianinoEdit 'First velocity' 33 88
    Wait-PianinoEdit 'First length' 34 120
    Save-PianinoFrame source Ready 1280 720
    Send-PianinoKey 0x09
    Wait-PianinoEdit 'Tab to second C4' 31 1
    Wait-PianinoEdit 'Second velocity' 33 92
    Wait-PianinoEdit 'Second position' 32 510
    Set-PianinoClientSize 880 520
    Save-PianinoFrame source-compact Ready 880 520
    Send-PianinoKey 0x25
    Wait-PianinoEdit 'Back to track one' 31 0
    $window.Click(880-120,520-49)
    Wait-PianinoEdit 'Click opens draft' 30 2
    Send-PianinoKey 0x56
    Wait-PianinoEdit 'Preview velocity' 33 89
    Send-PianinoKey 0x1B
    Wait-PianinoEdit 'Cancel draft' 30 1
    Wait-PianinoEdit 'Cancel keeps original velocity' 33 88
    Wait-PianinoEdit 'Cancel leaves no edits' 42 0
    Send-PianinoKey 0x0D
    Send-PianinoKey 0x47
    Send-PianinoKey 0x4F
    Send-PianinoKey 0x0D
    Wait-PianinoEdit 'Move both C4s with one edit' 42 2
    Wait-PianinoEdit 'C5 still links to both sources' 36 2
    Send-PianinoKey 0x5A
    Wait-PianinoEdit 'Undo the complete group once' 42 0
    Send-PianinoKey 0x0D
    Wait-PianinoEdit 'Enter opens draft' 30 2
    Wait-PianinoEdit 'Zero percent' 32 510
    foreach ($tick in 495,480,510,495,480) {
        Send-PianinoKey 0x51
        Wait-PianinoEdit "Quantize to tick $tick without accumulating drift" 32 $tick
    }
    Send-PianinoKey 0x56
    Wait-PianinoEdit 'Set velocity' 33 89
    Send-PianinoKey 0x4C
    Wait-PianinoEdit 'Extend duration' 34 121
    Send-PianinoKey 0x44
    Wait-PianinoEdit 'Manual offset' 41 1
    # tick 481 with the second tempo, less 1/3 second of pre-roll.
    $firstFrame = [int][math]::Floor((480*500000.0+666667)*44100/(480*1000000.0))-14700
    foreach ($preview in 1,2) {
        Send-PianinoKey (0x40+$preview)
        Wait-PianinoEdit "Open draft audition $preview" 43 $preview
        Wait-PianinoEdit "Same cursor for draft audition $preview" 44 $firstFrame
        Send-PianinoKey 0x73
        Wait-PianinoEdit "Stop draft $preview" 43 0
    }
    Wait-PianinoEdit 'Offset after quantization' 32 481
    Send-PianinoKey 0x4F
    Wait-PianinoEdit 'Transpose one octave' 40 12
    Save-PianinoFrame editor-compact Ready 880 520
    Set-PianinoClientSize 1280 720
    Save-PianinoFrame editor Ready 1280 720
    Send-PianinoKey 0x0D
    Wait-PianinoEdit 'Commit first note' 30 1
    Wait-PianinoEdit 'One atomic edit' 42 1
    Wait-PianinoEdit 'Split the unison' 36 1
    Wait-PianinoEdit 'Can undo first edit' 38 1
    foreach ($preview in 1,2) {
        Send-PianinoKey (0x40+$preview)
        Wait-PianinoEdit "Start audition $preview" 43 $preview
        Start-Sleep -Milliseconds 710
        Send-PianinoKey 0x73
        Wait-PianinoEdit "Stop audition $preview" 43 0
        Wait-PianinoEdit 'Audition keeps source panel' 30 1
    }
    Send-PianinoKey 0x27
    Wait-PianinoEdit 'Select untouched second C4' 31 1
    Wait-PianinoEdit 'Second C4 still at original tick' 32 510
    Wait-PianinoEdit 'Second C4 unchanged' 33 92
    Send-PianinoKey 0x27
    Wait-PianinoEdit 'Select independent E4' 31 2
    Wait-PianinoEdit 'E4 tick' 32 960
    Send-PianinoKey 0x0D
    Wait-PianinoEdit 'Draft for E4' 30 2
    Send-PianinoKey 0x58
    Wait-PianinoEdit 'Exclude E4' 35 1
    Send-PianinoKey 0x0D
    Wait-PianinoEdit 'Commit exclusion' 30 1
    Wait-PianinoEdit 'Two edited sources' 42 2
    Send-PianinoKey 0x5A
    Wait-PianinoEdit 'Undo just the exclusion' 42 1
    Wait-PianinoEdit 'E4 plays again' 35 0
    Wait-PianinoEdit 'Redo available' 39 1
    Send-PianinoKey 0x59
    Wait-PianinoEdit 'Redo exclusion' 42 2
    Wait-PianinoEdit 'E4 muted' 35 1
    Send-PianinoKey 0x53
    Wait-PianinoEdit 'Save project' 37 1
    $evidence.editor['project_sha256'] = (Get-FileHash -LiteralPath $document).Hash.ToLowerInvariant()
    if ((Get-FileHash -LiteralPath $duet).Hash -ne $evidence.editor.source_sha256) {
        throw 'Saving a project modified its input MIDI.'
    }
    Send-PianinoKey 0x1B
    Wait-PianinoEdit 'Close source panel' 30 0
    Close-PianinoRun Ready
    $child.Dispose()
    $child = $null
    $window = $null

    # Remove only this test's newly generated input. A fresh process must
    # recover its bytes and all sparse edits from the native document alone.
    Remove-Item -LiteralPath $duet
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys',$Bank,$document)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T32 independent project reopen'
    Set-PianinoClientSize 1280 720
    if ($window.Practice(30,0) -eq 0) { Send-PianinoKey 0x45 }
    Wait-PianinoEdit 'Reopen source panel' 30 1
    Wait-PianinoEdit 'Both edits survive restart' 42 2
    Wait-PianinoEdit 'First archived source' 31 0
    Wait-PianinoEdit 'Persisted onset' 32 481
    Wait-PianinoEdit 'Persisted velocity' 33 89
    Wait-PianinoEdit 'Persisted duration' 34 121
    Wait-PianinoEdit 'Persisted transposition' 40 12
    Wait-PianinoEdit 'Persisted offset' 41 1
    Send-PianinoKey 0x27
    Send-PianinoKey 0x27
    Wait-PianinoEdit 'Select saved exclusion' 31 2
    Wait-PianinoEdit 'Exclusion survives restart' 35 1
    Save-PianinoFrame excluded Ready 1280 720
    Send-PianinoKey 0x25
    Send-PianinoKey 0x25
    Wait-PianinoEdit 'Return to transposed source' 31 0
    Send-PianinoKey 0x52
    Wait-PianinoEdit 'Restore all MIDI data' 42 0
    Wait-PianinoEdit 'Original unison restored' 36 2
    Wait-PianinoEdit 'Original onset restored' 32 510
    Wait-PianinoEdit 'Original velocity restored' 33 88
    Wait-PianinoEdit 'Original length restored' 34 120
    Wait-PianinoEdit 'Remove transpose' 40 0
    Wait-PianinoEdit 'Remove offset' 41 0
    Send-PianinoKey 0x49
    $deadline = $clock.ElapsedMilliseconds + 3000
    while (-not [IO.File]::Exists($archive)) {
        if ($clock.ElapsedMilliseconds -ge $deadline) { throw 'Original MIDI export was not created.' }
        Start-Sleep -Milliseconds 10
    }
    $evidence.editor['export_sha256'] = (Get-FileHash -LiteralPath $archive).Hash.ToLowerInvariant()
    if ($evidence.editor.export_sha256 -ne $evidence.editor.source_sha256) {
        throw 'T32 exported MIDI differs from the original bytes.'
    }
    Save-PianinoFrame restored Ready 1280 720
    Close-PianinoRun Ready
    Remove-Item -LiteralPath $archive,$document
    [IO.Directory]::Delete($editDir)
    $evidence.editor['elapsed_ms'] = $clock.ElapsedMilliseconds - $editStart

    # P04 / T11 / T28. Two fresh processes share an otherwise empty,
    # private profile directory. Exercise the real paint / input path and
    # a simulated sound clock. These are synthetic responses, not hardware
    # latency measurements. Neither process can update an existing profile.
    $child.Dispose()
    $child = $null
    $window = $null
    $calibrationStart = $clock.ElapsedMilliseconds
    $profileRoot = [IO.Directory]::CreateDirectory((Join-Path $OutputDir ([guid]::NewGuid().ToString()))).FullName
    $info.Environment['LOCALAPPDATA'] = $profileRoot
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys','--part','easy',$Bank,$Midi)) { $info.ArgumentList.Add($item) }
    $evidence['calibration'] = [ordered]@{
        stimulus='Window paint and simulated sound clock'
        response='Programmed WM_KEYDOWN to the test window, no hardware measurement'
        screen_wait_ms=33; sound_wait_ms=155
        checks=[Collections.Generic.List[object]]::new()
    }

    function Wait-PianinoCalibration([string]$Step, [int]$Metric, [int]$Expected) {
        $deadline = $clock.ElapsedMilliseconds + 3000
        do {
            $value = $window.Practice($Metric,0)
            if ($value -eq $Expected) {
                $evidence.calibration.checks.Add([ordered]@{
                    step=$Step; metric=$Metric; value=$value; ms=$clock.ElapsedMilliseconds
                })
                return
            }
            if ($window.Practice(50,0) -eq 4) {
                $size = $window.Client()
                Save-PianinoFrame calibration-error Ready $size[0] $size[1]
                throw "P04 reported an error at $Step"
            }
            [Threading.Thread]::Sleep(8)
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        throw "P04 $Step. Metric $Metric expected $Expected, observed $value."
    }

    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T11 fresh profile directory'
    Set-PianinoClientSize 1024 640
    $window.SimulateFocus($true)
    Wait-PianinoCalibration 'No saved profile yet' 54 0
    Send-PianinoKey 0x75
    Wait-PianinoCalibration 'Screen step' 50 1
    Wait-PianinoCalibration 'First painted flash before any tap' 52 1
    Save-PianinoFrame calibration-screen Ready 1024 640
    Wait-PianinoCalibration 'Capture did not add a response' 51 0
    Send-PianinoKey 0x1B
    Wait-PianinoCalibration 'Cancel first test with Escape' 50 0
    Wait-PianinoCalibration 'Cancelled run did not save' 54 0
    Send-PianinoKey 0x75
    Wait-PianinoCalibration 'Restart visual test' 50 1
    foreach ($stage in 1,2) {
        $kind = if ($stage -eq 1) { 'screen' } else { 'sound' }
        $delay = $evidence.calibration["${kind}_wait_ms"]
        Wait-PianinoCalibration "$kind starts empty" 51 0
        foreach ($tap in 1..12) {
            Wait-PianinoCalibration "$kind cue $tap" 52 1
            [Threading.Thread]::Sleep([int]$delay)
            Send-PianinoKey 0x20
            if ($tap -lt 12) {
                Wait-PianinoCalibration "$kind accepted $tap" 51 $tap
                if ($stage -eq 2 -and $tap -eq 6) {
                    Save-PianinoFrame calibration-sound Ready 1024 640
                }
            } else {
                Wait-PianinoCalibration "$kind accepted 12 and advanced" 50 ($stage+1)
            }
        }
        $evidence.calibration["${kind}_taps"] = 12
    }
    Wait-PianinoCalibration 'Screen selected by default' 53 0
    $screenUs = $window.Practice(56,0)
    Send-PianinoKey 0x27
    Wait-PianinoCalibration 'Explicitly select sound' 53 1
    $soundUs = $window.Practice(56,0)
    if ($soundUs -le $screenUs -or $soundUs -gt 250000 -or $screenUs -lt 0) {
        throw "Expected distinct responses for screen and simulated sound, observed $screenUs and $soundUs us."
    }
    $evidence.calibration['screen_us'] = $screenUs
    $evidence.calibration['sound_us'] = $soundUs
    Save-PianinoFrame calibration-compare Ready 1024 640
    # No input or capture in this interval. Report child CPU time on the
    # comparison page, independent of the runner's logical processor count.
    $child.Refresh()
    $cpuStart = $child.TotalProcessorTime
    $idle = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Milliseconds 2000
    $child.Refresh()
    $cpu = $child.TotalProcessorTime - $cpuStart
    $evidence.calibration['idle_elapsed_ms'] = $idle.ElapsedMilliseconds
    $evidence.calibration['idle_cpu_ms'] = [Math]::Round($cpu.TotalMilliseconds, 2)
    Set-PianinoClientSize 880 520
    Send-PianinoKey 0x25
    Wait-PianinoCalibration 'Choose screen independently' 53 0
    Wait-PianinoCalibration 'Screen delta unchanged' 56 $screenUs
    Save-PianinoFrame calibration-compact Ready 880 520
    Send-PianinoKey 0x27
    Wait-PianinoCalibration 'Sound delta unchanged' 56 $soundUs
    Wait-PianinoCalibration 'Draft has not been applied' 54 0
    if ([IO.Directory]::GetFiles($profileRoot, '*.bin', [IO.SearchOption]::AllDirectories).Length -ne 0) {
        throw 'P04 wrote a draft before explicit confirmation.'
    }
    Send-PianinoKey 0x0D
    Wait-PianinoCalibration 'Confirm closes test' 50 0
    Wait-PianinoCalibration 'Profile explicitly confirmed' 54 1
    Wait-PianinoCalibration 'Stored only one correction' 55 $soundUs
    $profiles = [IO.Directory]::GetFiles($profileRoot, 'p04-*.bin', [IO.SearchOption]::AllDirectories)
    if ($profiles.Length -ne 1) { throw 'P04 expected exactly one saved profile.' }
    $storedHash = (Get-FileHash -LiteralPath $profiles[0]).Hash
    $evidence.calibration['saved_us'] = $window.Practice(55,0)
    Send-PianinoKey 0x75
    Wait-PianinoCalibration 'Repeat with an existing profile' 50 1
    Wait-PianinoCalibration 'New test has its own flash' 52 1
    Send-PianinoKey 0x20
    Wait-PianinoCalibration 'One tap in new draft' 51 1
    $window.SimulateFocus($false)
    Wait-PianinoCalibration 'Focus loss cancels the draft' 50 0
    $window.SimulateFocus($true)
    Wait-PianinoCalibration 'Focus loss preserves saved value' 55 $soundUs
    Send-PianinoKey 0x08
    Wait-PianinoCalibration 'Studio layout does not inherit Virtual Piano calibration' 54 0
    Wait-PianinoCalibration 'No correction for mismatched layout' 55 0
    Send-PianinoKey 0x08
    Wait-PianinoCalibration 'Matching layout restores profile' 54 1
    Wait-PianinoCalibration 'Same correction restored' 55 $soundUs
    Close-PianinoRun Ready
    $child.Dispose()
    $child = $null
    $window = $null
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T28 reopen with saved calibration'
    Set-PianinoClientSize 1024 640
    $window.SimulateFocus($true)
    Wait-PianinoCalibration 'Fresh process finds profile' 54 1
    Wait-PianinoCalibration 'Exact saved correction after restart' 55 $soundUs
    Send-PianinoKey 0x71
    Wait-PianinoState Playing 'T28 start with confirmed offset'
    Wait-PianinoCalibration 'One selected delta at playback start' 57 $soundUs
    # First etude note is F sharp at 349 ms. Delay the actual key event
    # beyond the uncorrected 130 ms hit window, on the played frame clock.
    $tapAt = 349 + [int][Math]::Round($soundUs/1000.0) - 6
    [void]$window.WaitForFrame($tapAt)
    $window.Key(0x10,$false,$false)
    Send-PianinoKey 0x47
    $window.Key(0x10,$false,$true)
    Wait-PianinoCalibration 'Corrected F sharp counted once' 1 1
    Wait-PianinoCalibration 'No extra attack' 2 0
    Send-PianinoKey 0x72
    Wait-PianinoState Paused 'T28 pause with confirmed offset'
    Wait-PianinoCalibration 'Same correction while paused' 57 $soundUs
    $calibratedPoints = $window.Practice(3,0)
    $evidence.calibration['points'] = $calibratedPoints
    Send-PianinoKey 0x72
    Wait-PianinoState Playing 'T28 resume with confirmed offset'
    Wait-PianinoCalibration 'No second application on resume' 57 $soundUs
    Wait-PianinoCalibration 'Score unchanged on resume' 3 $calibratedPoints
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped 'T28 stop with confirmed offset'
    Close-PianinoRun Stopped
    if ((Get-FileHash -LiteralPath $profiles[0]).Hash -ne $storedHash) {
        throw 'P04 altered the confirmed profile on cancellation, layout change or playback.'
    }
    $evidence.calibration['profile_unchanged'] = $true
    $evidence.calibration['elapsed_ms'] = $clock.ElapsedMilliseconds - $calibrationStart

    # P05 / T29. Two test-only input ports have identical display names.
    # Send the raw short messages exclusively to our --ci child. Never
    # enumerate, capture from, or send to a system MIDI device here.
    $child.Dispose()
    $child = $null
    $window = $null
    $rehearsalStart = $clock.ElapsedMilliseconds
    $songPath = Join-Path $profileRoot 'neon-etude.mid'
    $takePath = [IO.Path]::ChangeExtension($songPath, 'take.mid')
    $info.Environment['PIANINO_REHEARSAL_TAKE_INPUT'] = $takePath
    [IO.File]::Copy($Midi, $songPath)
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys',$Bank,$songPath)) { $info.ArgumentList.Add($item) }
    $evidence['rehearsal'] = [ordered]@{
        input='Synthetic MIDI words and disconnect in the owned --ci window'
        physical_midi=$false; source_sha256=$evidence.midi_sha256
        checks=[Collections.Generic.List[object]]::new()
        packets=[Collections.Generic.List[object]]::new()
    }
    function Wait-PianinoRehearsal([string]$Step, [int]$Metric, [int]$Expected) {
        $deadline = $clock.ElapsedMilliseconds + 6000
        do {
            $value = $window.Rehearsal($Metric)
            if ($value -eq $Expected) {
                $evidence.rehearsal.checks.Add([ordered]@{
                    step=$Step; metric=$Metric; value=$value; ms=$clock.ElapsedMilliseconds
                })
                return
            }
            [Threading.Thread]::Sleep(10)
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        $size = $window.Client()
        if ($window.State() -eq 'Ready') {
            Save-PianinoFrame midi-error Ready $size[0] $size[1]
        }
        throw "T29 $Step. Metric $Metric expected $Expected, observed $value."
    }
    function Send-PianinoMidi([int]$Ms, [int]$Status, [int]$Data1=0, [int]$Data2=0) {
        $step = $window.Rehearsal(60)
        $result = $window.MidiInput($Ms,$Status,$Data1,$Data2)
        $evidence.rehearsal.packets.Add([ordered]@{
            step=$step; ms=$Ms; status=$Status; data1=$Data1; data2=$Data2; result=$result
        })
    }
    function Start-PianinoTake([bool]$Capture) {
        $window.Tap(0x0D)
        $seconds = $window.Rehearsal(75)
        if ($seconds -notin 1,2,3) { throw "Missing T29 count-in. Seconds $seconds." }
        Wait-PianinoRehearsal 'Still monitoring during count-in' 60 2
        if ($Capture) {
            $evidence.rehearsal['count_in_seconds'] = $seconds
            Save-PianinoFrame midi-count Ready 1280 720
        }
        Wait-PianinoRehearsal 'Record after count-in' 60 3
        Wait-PianinoRehearsal 'Countdown cleared' 75 0
        Wait-PianinoRehearsal 'Control note excluded from take' 64 0
    }

    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T29 isolated rehearsal source'
    Set-PianinoClientSize 1280 720
    $window.SimulateFocus($true)
    Wait-PianinoRehearsal 'No recording at launch' 60 0
    $window.Tap(0x76)
    Wait-PianinoRehearsal 'F7 opens input selector' 60 1
    Wait-PianinoRehearsal 'First same-name port' 61 0
    $window.Tap(0x27)
    Wait-PianinoRehearsal 'Second same-name port' 61 1
    Wait-PianinoRehearsal 'All channels initially' 62 0
    foreach ($channel in 1..3) { $window.Tap(0x26) }
    Wait-PianinoRehearsal 'Choose channel three' 62 3
    foreach ($opt in @(@(0x44,71,'Dynamics'),@(0x50,72,'Sustain'))) {
        Wait-PianinoRehearsal "$($opt[2]) enabled" $opt[1] 1
        $window.Tap($opt[0])
        Wait-PianinoRehearsal "$($opt[2]) disabled" $opt[1] 0
        $window.Tap($opt[0])
        Wait-PianinoRehearsal "$($opt[2]) restored" $opt[1] 1
    }
    Save-PianinoFrame midi-setup Ready 1280 720
    # The preceding P shortcut leaves the pedal checkbox focused. Enter
    # activates that focused checkbox; reach Verify with ordinary Tab first.
    $relative = 'tab-focus/{0:d3}' -f ($evidence.keyboard_focus.Count + 1)
    $target = Join-Path $OutputDir $relative
    $handle = $window.WindowHandle.ToInt64()
    $raw = & python -B (Join-Path $PSScriptRoot 'studio_tab_focus.py') --hwnd $handle --pid $child.Id --target rehearsal.verify --output $target
    if ($LASTEXITCODE -ne 0) { throw 'T29 Tab did not reach the owned MIDI verification action' }
    $focus = ($raw -join "`n") | ConvertFrom-Json
    if ($focus.hwnd -ne $handle -or $focus.pid -ne $child.Id -or $focus.target -cne 'rehearsal.verify' -or
        $focus.focused -cne 'rehearsal.verify' -or $focus.tabs -lt 1 -or $focus.tabs -gt 34) {
        throw 'T29 keyboard receipt changed its owned verification destination'
    }
    $evidence.keyboard_focus.Add([ordered]@{pid=$child.Id;hwnd=$handle;target=$focus.target;tabs=$focus.tabs;receipt="$relative/tab-focus.json"})
    Wait-PianinoRehearsal 'Tab leaves dynamics enabled' 71 1
    Wait-PianinoRehearsal 'Tab leaves sustain enabled' 72 1
    Wait-PianinoRehearsal 'Tab cannot start monitoring' 60 1
    $window.Tap(0x0D)
    Wait-PianinoRehearsal 'Monitor before recording' 60 2
    Send-PianinoMidi 10 0x91 78 112
    Wait-PianinoRehearsal 'Wrong channel cannot verify input' 63 0
    $window.Tap(0x0D)
    Wait-PianinoRehearsal 'No count-in without valid input' 75 0
    Send-PianinoMidi 20 0x92 78 84
    Wait-PianinoRehearsal 'Verified control attack' 63 1
    Send-PianinoMidi 30 0x82 78 21
    Start-PianinoTake $true
    Send-PianinoMidi 90 0x91 71 112
    Wait-PianinoRehearsal 'Ignore adjacent channel while recording' 73 0
    Send-PianinoMidi 110 0xB2 64 63
    Wait-PianinoRehearsal 'CC64 value 63 is up' 66 0
    Send-PianinoMidi 200 0x92 60 78
    Send-PianinoMidi 201 0x92 64 91
    Send-PianinoMidi 202 0x92 67 106
    Wait-PianinoRehearsal 'Three chord attacks' 64 3
    Wait-PianinoRehearsal 'Three physical keys down' 70 3
    Send-PianinoMidi 310 0xB2 64 64
    Wait-PianinoRehearsal 'CC64 value 64 is down' 66 1
    Send-PianinoMidi 400 0x92 60 0
    Wait-PianinoRehearsal 'Note On zero releases C' 70 2
    Send-PianinoMidi 415 0x82 64 14
    Send-PianinoMidi 425 0x82 67 30
    Wait-PianinoRehearsal 'All keys up' 70 0
    Wait-PianinoRehearsal 'Sustain keeps the chord sounding' 65 3
    Send-PianinoMidi 500 0x92 60 81
    Wait-PianinoRehearsal 'Repeat C under pedal' 64 4
    Wait-PianinoRehearsal 'Only repeated C held' 70 1
    Save-PianinoFrame midi-live Ready 1280 720
    Send-PianinoMidi 650 0x82 60 45
    Send-PianinoMidi 800 0xB2 64 63
    Wait-PianinoRehearsal 'Pedal up clears sounding notes' 65 0
    Send-PianinoMidi 900 0xB2 64 127
    Send-PianinoMidi 995 0x92 72 104
    Wait-PianinoRehearsal 'One key held before loss' 70 1
    Wait-PianinoRehearsal 'Thirteen recorded messages' 73 13
    Send-PianinoMidi 1450 0
    Wait-PianinoRehearsal 'Loss opens review' 60 4
    Wait-PianinoRehearsal 'Interrupted take' 67 1
    Wait-PianinoRehearsal 'No held keys after loss' 70 0
    Wait-PianinoRehearsal 'No sounding notes after loss' 65 0
    Wait-PianinoRehearsal 'Pedal released after loss' 66 0
    Wait-PianinoRehearsal 'Key and pedal cleanup appended' 73 15
    Send-PianinoMidi 1500 0x92 74 99
    Wait-PianinoRehearsal 'Late message cannot restart recording' 60 4
    Wait-PianinoRehearsal 'Take stays frozen at five attacks' 64 5
    Wait-PianinoRehearsal 'No automatic playback' 69 0
    Save-PianinoFrame midi-review Ready 1280 720
    foreach ($listen in @(@(0x41,1,'original'),@(0x42,2,'take'))) {
        $window.Tap($listen[0])
        Wait-PianinoRehearsal "Listen to $($listen[2])" 69 $listen[1]
        Wait-PianinoRehearsal "Playing $($listen[2])" 76 2
        $window.Tap(0x72)
        Wait-PianinoRehearsal "Pause $($listen[2])" 76 3
        if ($listen[1] -eq 1) {
            Save-PianinoFrame exchange-take Ready 1280 720
            $window.ClickSync(802,370)
        } else {
            $window.Tap(0x72)
        }
        Wait-PianinoRehearsal "Resume $($listen[2])" 76 2
        $window.Tap(0x73)
        Wait-PianinoRehearsal "Stop $($listen[2])" 69 0
    }
    Set-PianinoClientSize 880 520
    Save-PianinoFrame midi-compact Ready 880 520
    if ([IO.File]::Exists($takePath)) { throw 'T29 saved a take without confirmation.' }
    $window.Click(734,470)
    Wait-PianinoRehearsal 'Explicit separate save' 68 1
    $takeBytes = [IO.File]::ReadAllBytes($takePath)
    if ($takeBytes.Length -lt 26 -or [Text.Encoding]::ASCII.GetString($takeBytes,0,4) -ne 'MThd' -or
        [Text.Encoding]::ASCII.GetString($takeBytes,14,4) -ne 'MTrk') { throw 'T29 expected a MIDI track.' }
    $evidence.rehearsal['take_sha256'] = (Get-FileHash -LiteralPath $takePath).Hash.ToLowerInvariant()
    $evidence.rehearsal['take_smf_base64'] = [Convert]::ToBase64String($takeBytes)
    $window.Tap(0x52)
    Wait-PianinoRehearsal 'Read saved take from review' 74 1
    Wait-PianinoRehearsal 'Incomplete flag survived reopening' 67 1
    $window.Tap(0x1B)
    Wait-PianinoRehearsal 'Escape to selector' 60 1
    $window.Tap(0x1B)
    Wait-PianinoRehearsal 'Escape to studio' 60 0
    Close-PianinoRun Ready
    $child.Dispose()
    $child = $null
    $window = $null

    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T29 reopen with interrupted take'
    $window.SimulateFocus($true)
    $window.Tap(0x76)
    Wait-PianinoRehearsal 'Restart does not resume recording' 60 1
    $window.Tap(0x52)
    Wait-PianinoRehearsal 'Open saved MIDI from selector' 60 4
    Wait-PianinoRehearsal 'Actual file restored in new process' 74 1
    Wait-PianinoRehearsal 'Five saved attacks' 64 5
    Wait-PianinoRehearsal 'Saved cleanup events' 73 15
    Wait-PianinoRehearsal 'Saved interruption' 67 1
    Wait-PianinoRehearsal 'Opening a take is silent' 69 0
    $window.Tap(0x1B)
    Wait-PianinoRehearsal 'Select input for a fresh take' 60 1
    $window.Tap(0x0D)
    Wait-PianinoRehearsal 'Second monitor' 60 2
    $ch = [Math]::Max(1,$window.Rehearsal(62))-1
    Send-PianinoMidi 1510 (0x90+$ch) 76 84
    Wait-PianinoRehearsal 'New control note' 63 1
    Send-PianinoMidi 1540 (0x80+$ch) 76 0
    Start-PianinoTake $false
    Send-PianinoMidi 1560 (0x90+$ch) 76 94
    Wait-PianinoRehearsal 'Key held during focus loss' 70 1
    $window.SimulateFocus($false)
    Wait-PianinoRehearsal 'Focus loss ends take' 60 4
    Wait-PianinoRehearsal 'Focus loss marks interruption' 67 1
    Wait-PianinoRehearsal 'Focus loss clears keys' 70 0
    Wait-PianinoRehearsal 'Focus loss silences notes' 65 0
    $window.SimulateFocus($true)
    Wait-PianinoRehearsal 'Focus restore cannot resume recording' 60 4
    $window.Tap(0x1B)
    Wait-PianinoRehearsal 'Unsaved take requires discard confirmation' 60 4
    $window.Tap(0x1B)
    Wait-PianinoRehearsal 'Explicit discard returns to selector' 60 1
    Close-PianinoRun Ready
    $evidence.rehearsal['source_after_sha256'] = (Get-FileHash -LiteralPath $songPath).Hash.ToLowerInvariant()
    if ($evidence.rehearsal.source_after_sha256 -ne $evidence.rehearsal.source_sha256 -or
        (Get-FileHash -LiteralPath $Midi).Hash -ne $evidence.midi_sha256) { throw 'T29 modified the source MIDI.' }
    if ((Get-FileHash -LiteralPath $takePath).Hash -ne $evidence.rehearsal.take_sha256) {
        throw 'T29 replaced the saved take on focus loss.'
    }
    $evidence.rehearsal['elapsed_ms'] = $clock.ElapsedMilliseconds - $rehearsalStart
    Write-Host "T29_PASS $($evidence.rehearsal.checks.Count) checks, two synthetic MIDI inputs, isolated saved take."

    # P06 / T30. Exercise the real stock-bank export from an owned window.
    # The audition device is still the --ci clock. No physical audio claim.
    $child.Dispose()
    $child = $null
    $window = $null
    $soundStart = $clock.ElapsedMilliseconds
    $fixture = Join-Path (Split-Path -Parent $Midi) 'p06-dusk.mid'
    $dusk = Join-Path $profileRoot 'dusk.mid'
    $wav = Join-Path $profileRoot 'dusk.wav'
    $nextWav = Join-Path $profileRoot 'dusk-2.wav'
    [IO.File]::Copy($fixture, $dusk)
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys', $Bank, $dusk)) { $info.ArgumentList.Add($item) }
    $evidence['sound'] = [ordered]@{
        source_sha256=(Get-FileHash -LiteralPath $fixture).Hash.ToLowerInvariant()
        bank='Stock piano'; physical_sound=$false; human_listening=$false
        checks=[Collections.Generic.List[object]]::new()
    }
    function Wait-PianinoSound([string]$Step, [int]$Metric, [int]$Expected) {
        $deadline = $clock.ElapsedMilliseconds + 6000
        do {
            $value = $window.Rehearsal($Metric)
            if ($window.Rehearsal(89) -eq 1) { break }
            if ($value -eq $Expected) {
                $evidence.sound.checks.Add([ordered]@{
                    step=$Step; metric=$Metric; value=$value; ms=$clock.ElapsedMilliseconds
                })
                return
            }
            [Threading.Thread]::Sleep(10)
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        $size = $window.Client()
        if ($window.State() -eq 'Ready') {
            Save-PianinoFrame sound-error Ready $size[0] $size[1]
        }
        throw "T30 $Step. Metric $Metric expected $Expected, observed $value. Error flag $($window.Rehearsal(89))."
    }
    function Test-PianinoWave([string]$Path) {
        # The last CC64 lift at 10.600 seconds starts a 600 ms release.
        # Legacy rendering ends at 10.970 s. Zero-padding must not pass.
        $frames = 493920
        # The sound panel exports the actual stereo renderer. Frame counts
        # remain per-channel: interleaved samples must not halve the duration
        # or make the old 10.970 s tail boundary appear to contain music.
        $channels = 2
        $blockAlign = $channels * 2
        $data = [IO.File]::ReadAllBytes($Path)
        if ($data.Length -ne (44 + $frames * $blockAlign) -or
            [Text.Encoding]::ASCII.GetString($data,0,4) -ne 'RIFF' -or
            [BitConverter]::ToUInt32($data,4) -ne ($data.Length - 8) -or
            [Text.Encoding]::ASCII.GetString($data,8,8) -ne 'WAVEfmt ' -or
            [BitConverter]::ToUInt32($data,16) -ne 16 -or
            [BitConverter]::ToUInt16($data,20) -ne 1 -or
            [BitConverter]::ToUInt16($data,22) -ne $channels -or
            [BitConverter]::ToUInt32($data,24) -ne 44100 -or
            [BitConverter]::ToUInt32($data,28) -ne (44100 * $blockAlign) -or
            [BitConverter]::ToUInt16($data,32) -ne $blockAlign -or
            [BitConverter]::ToUInt16($data,34) -ne 16 -or
            [Text.Encoding]::ASCII.GetString($data,36,4) -ne 'data' -or
            [BitConverter]::ToUInt32($data,40) -ne ($data.Length - 44)) {
            throw 'T30 expected the full 11.2 s expressive WAV in stereo PCM16 at 44100 Hz.'
        }
        $nonzero = 0
        $leftNonzero = 0
        $rightNonzero = 0
        for ($i = 44 + $blockAlign * 483777; $i -lt $data.Length; $i += $blockAlign) {
            $left = [BitConverter]::ToInt16($data,$i) -ne 0
            $right = [BitConverter]::ToInt16($data,$i+2) -ne 0
            if ($left) { $leftNonzero++ }
            if ($right) { $rightNonzero++ }
            if ($left -or $right) { $nonzero++ }
        }
        # This source is centered. Both actual rendered channels must carry
        # the release, rather than a silent or truncated second channel.
        if ($leftNonzero -eq 0 -or $rightNonzero -eq 0) { throw 'T30 pedal tail contains a silent channel.' }
        $evidence.sound['frames'] = $frames
        $evidence.sound['channels'] = $channels
        $evidence.sound['sample_rate'] = 44100
        $evidence.sound['block_align'] = $blockAlign
        $evidence.sound['tail_nonzero_frames_after_10970ms'] = $nonzero
        $evidence.sound['tail_nonzero_left_after_10970ms'] = $leftNonzero
        $evidence.sound['tail_nonzero_right_after_10970ms'] = $rightNonzero
        $evidence.sound['wav_sha256'] = (Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant()
        $pcm = [IO.MemoryStream]::new($data,44,$data.Length - 44,$false)
        try {
            $evidence.sound['pcm_sha256'] = (Get-FileHash -InputStream $pcm -Algorithm SHA256).Hash.ToLowerInvariant()
        } finally { $pcm.Dispose() }
    }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T30 isolated stock piano'
    Set-PianinoClientSize 1280 720
    $window.SimulateFocus($true)
    Wait-PianinoSound 'No panel at launch' 80 0
    Wait-PianinoSound 'Classic is the default' 92 0
    Wait-PianinoSound 'Initial player volume' 93 65
    Save-PianinoFrame sound-ready Ready 1280 720
    $window.Tap(0x77)
    Wait-PianinoSound 'F8 opens comparison' 80 1
    Wait-PianinoSound 'Matching complete' 81 0
    Wait-PianinoSound 'Classic A initially selected' 82 0
    Wait-PianinoSound 'Game version selected independently' 91 1
    Wait-PianinoSound 'Opening comparison is silent' 85 0
    Save-PianinoFrame sound Ready 1280 720
    Set-PianinoClientSize 880 520
    Save-PianinoFrame sound-compact Ready 880 520
    $window.ClickSync(475,470)
    Wait-PianinoSound 'Default output' 95 0
    $window.Tap(0x27)
    Wait-PianinoSound 'First endpoint' 95 1
    Save-PianinoFrame sound-device-compact Ready 880 520
    $window.Tap(13)
    Wait-PianinoSound 'Only in draft' 96 1
    Wait-PianinoSound 'No session change' 97 0
    $window.Tap(0x53)
    Wait-PianinoSound 'S switches to original MIDI' 91 0
    Wait-PianinoSound 'Matching after source switch' 81 0
    Wait-PianinoSound 'Source switch leaves A selected' 82 0
    $window.Tap(0x26)
    Wait-PianinoSound 'Draft volume increased' 86 70
    $window.Tap(0x27)
    Wait-PianinoSound 'Right selects five seconds' 84 220500
    $window.Tap(0x41)
    Wait-PianinoSound 'A plays' 85 2
    Wait-PianinoSound 'A starts in the pitch bend' 84 220500
    $window.Tap(0x72)
    Wait-PianinoSound 'F3 pauses A' 85 3
    $window.Click(700,185)
    Wait-PianinoSound 'Click compact B' 82 1
    Wait-PianinoSound 'B plays' 85 2
    Wait-PianinoSound 'B uses the same point' 84 220500
    Wait-PianinoSound 'B preserves original MIDI selection' 91 0
    $window.Tap(0x72)
    Wait-PianinoSound 'F3 pauses B' 85 3
    Save-PianinoFrame sound-paused Ready 880 520
    $window.Tap(0x72)
    Wait-PianinoSound 'F3 resumes B' 85 2
    $window.Tap(0x73)
    Wait-PianinoSound 'F4 ends audition' 85 4
    $window.Tap(0x1B)
    Wait-PianinoSound 'Escape cancels the draft' 80 0
    Wait-PianinoSound 'Original tone restored' 92 0
    Wait-PianinoSound 'Player volume restored' 93 65
    Set-PianinoClientSize 1280 720
    $window.Tap(0x77)
    Wait-PianinoSound 'Reopen after cancellation' 80 1
    Wait-PianinoSound 'Ready for blind comparison' 81 0
    Wait-PianinoSound 'Source selection restored' 91 1
    Wait-PianinoSound 'Draft volume restored' 86 65
    Wait-PianinoSound 'Discard device draft' 96 0
    $window.ClickSync(475,670)
    Wait-PianinoSound 'Reopen output list' 95 0
    Save-PianinoFrame sound-device Ready 1280 720
    $window.Tap(27)
    Wait-PianinoSound 'Dismiss only output list' 95 (-1)
    Wait-PianinoSound 'Sound panel stays open' 80 1
    Wait-PianinoSound 'Classic selected again' 82 0
    $window.Tap(0x48)
    Wait-PianinoSound 'Insert hides tone names' 83 1
    Wait-PianinoSound 'Blind levels ready' 81 0
    $window.Tap(0x57)
    Wait-PianinoSound 'Blind export is unavailable' 87 0
    $window.Tap(0x0D)
    Wait-PianinoSound 'Blind Enter does not apply' 80 1
    Wait-PianinoSound 'Names remain hidden' 83 1
    $window.Tap(0x41)
    Wait-PianinoSound 'Anonymous A plays' 85 2
    Wait-PianinoSound 'Anonymous A selected' 82 0
    $window.Tap(0x42)
    Wait-PianinoSound 'Anonymous B selected' 82 1
    Wait-PianinoSound 'Anonymous B plays' 85 2
    $window.Tap(0x72)
    Wait-PianinoSound 'Pause without revealing names' 85 3
    Save-PianinoFrame sound-blind Ready 1280 720
    $window.Tap(0x73)
    Wait-PianinoSound 'Stop before revealing' 85 4
    $window.Tap(0x48)
    Wait-PianinoSound 'H reveals tone names' 83 0
    Wait-PianinoSound 'Comparison ready after reveal' 81 0
    $window.Tap(0x42)
    Wait-PianinoSound 'Choose expressive B explicitly' 82 1
    Wait-PianinoSound 'Audition the selected tone' 85 2
    $window.Tap(0x73)
    Wait-PianinoSound 'Stop before export' 85 4
    $window.Tap(0x57)
    Wait-PianinoSound 'W opens export summary' 87 1
    Wait-PianinoSound 'Full expressive duration including release' 94 493920
    Wait-PianinoSound 'No export before Enter' 90 0
    if ([IO.File]::Exists($wav)) { throw 'T30 wrote WAV before confirmation.' }
    Save-PianinoFrame sound-export Ready 1280 720
    Set-PianinoClientSize 880 520
    Save-PianinoFrame sound-export-compact Ready 880 520
    $window.Click(734,470)
    Wait-PianinoSound 'Explicitly save one WAV' 90 1
    Wait-PianinoSound 'Export worker finished' 88 0
    Wait-PianinoSound 'Return from export summary' 87 0
    Test-PianinoWave $wav
    Save-PianinoFrame sound-saved Ready 880 520
    $window.Tap(0x57)
    Wait-PianinoSound 'Second export confirmation' 87 1
    $window.Tap(0x1B)
    Wait-PianinoSound 'Back without another file' 87 0
    Wait-PianinoSound 'Keep comparison open' 80 1
    Wait-PianinoSound 'Only one successful export' 90 1
    Wait-PianinoSound 'Export did not apply draft' 92 0
    $window.Tap(0x28)
    Wait-PianinoSound 'Lower draft volume' 86 60
    $window.ClickSync(475,470)
    Wait-PianinoSound 'Choose output again' 95 0
    $window.Tap(0x27)
    $window.Tap(13)
    Wait-PianinoSound 'New draft device' 96 1
    $window.Tap(0x0D)
    Wait-PianinoSound 'Enter applies selection' 80 0
    Wait-PianinoSound 'Expressive tone applied to main player' 92 1
    Wait-PianinoSound 'Apply commits draft volume' 93 60
    Wait-PianinoSound 'Apply commits output' 97 1
    $window.Tap(0x77)
    Wait-PianinoSound 'Open applied settings' 80 1
    Wait-PianinoSound 'Applied selection ready' 81 0
    Wait-PianinoSound 'Retain expressive tone' 82 1
    Wait-PianinoSound 'Retain monitor level' 86 60
    # T34. Re-enter the real panel and cancel without changing the session.
    # These timings measure command-to-ready, including polling and worker
    # setup, not the audio path or the physical display latency.
    $beforeOutput = Get-PianinoResources
    $outputTimes = @(for ($cycle = 1; $cycle -le 50; $cycle++) {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $window.ClickSync(475,470)
        Wait-PianinoSound "T34 output ready $cycle" 95 1
        $timer.Stop()
        $window.Tap(0x25)
        Wait-PianinoSound "T34 preview default $cycle" 95 0
        $window.Tap(27)
        Wait-PianinoSound "T34 output closed $cycle" 95 (-1)
        Wait-PianinoSound "T34 draft preserved $cycle" 96 1
        Wait-PianinoSound "T34 session preserved $cycle" 97 1
        [Math]::Round($timer.Elapsed.TotalMilliseconds,3)
    })
    $afterOutput = Get-PianinoResources
    $orderedTimes = @($outputTimes | Sort-Object)
    if ($orderedTimes.Count -ne 50 -or $afterOutput.gdi -gt ($beforeOutput.gdi + 4) -or
        $afterOutput.user -gt ($beforeOutput.user + 4) -or
        $afterOutput.handles -gt ($beforeOutput.handles + 8)) {
        throw "T34 output resource regression. $($beforeOutput | ConvertTo-Json -Compress) -> $($afterOutput | ConvertTo-Json -Compress)"
    }
    $evidence.sound['output_cycles'] = [ordered]@{
        before=$beforeOutput; after=$afterOutput; samples_ms=$outputTimes
        p95_ms=$orderedTimes[47]; p99_ms=$orderedTimes[49]; simulated_endpoints=$true
    }
    Write-Host "T34_OUTPUT_PASS 50 p95=$($orderedTimes[47]) p99=$($orderedTimes[49]) handles=$($beforeOutput.handles)->$($afterOutput.handles) GDI=$($beforeOutput.gdi)->$($afterOutput.gdi) USER=$($beforeOutput.user)->$($afterOutput.user) private=$($beforeOutput.private_bytes)->$($afterOutput.private_bytes)"
    $window.Tap(0x1B)
    Wait-PianinoSound 'Return to studio' 80 0
    Close-PianinoRun Ready
    $evidence.sound['source_after_sha256'] = (Get-FileHash -LiteralPath $dusk).Hash.ToLowerInvariant()
    if ($evidence.sound.source_after_sha256 -ne $evidence.sound.source_sha256 -or
        (Get-FileHash -LiteralPath $fixture).Hash -ne $evidence.sound.source_sha256) {
        throw 'T30 modified MIDI bytes.'
    }
    if ((Get-FileHash -LiteralPath $wav).Hash -ne $evidence.sound.wav_sha256 -or
        [IO.File]::Exists($nextWav) -or [IO.Directory]::GetFiles($profileRoot, '*.wav').Length -ne 1 -or
        [IO.Directory]::GetFiles($profileRoot, '*.partial').Length -ne 0) {
        throw 'T30 cancelled export modified the first file or left another file behind.'
    }
    $evidence.sound['cancelled_at_confirmation'] = $true
    # The pinned workflow collects WAVs in proof/ alongside its window/
    # subdirectory. A local invocation writes exclusively under OutputDir.
    $waveDir = $OutputDir
    if ($env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_TEMP) {
        $proof = Join-Path $env:RUNNER_TEMP 'reference3187/proof'
        if ($OutputDir -eq [IO.Path]::GetFullPath((Join-Path $proof 'window'))) {
            $waveDir = $proof
        }
    }
    [IO.File]::Copy($wav, (Join-Path $waveDir 'sound-dusk.wav'))
    $evidence.sound['elapsed_ms'] = $clock.ElapsedMilliseconds - $soundStart
    Write-Host "T30_PASS $($evidence.sound.checks.Count) checks, expressive WAV SHA-256 $($evidence.sound.wav_sha256)"

    if ($RecognizedMidi) {
        $window = $null
        $child.Dispose()
        $child = $null
        $before = (Get-FileHash -LiteralPath $RecognizedMidi).Hash
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--extended-keys', $Bank, $RecognizedMidi)) { $info.ArgumentList.Add($item) }
        $child = [Diagnostics.Process]::Start($info)
        $window = Get-PianinoWindow
        Wait-PianinoState Ready 'T18 load Basic Pitch MIDI'
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        if ($window.Rehearsal(92) -ne 0) { throw 'Expressive draft leaked across sessions.' }
        Save-PianinoFrame recognized Ready 1280 720
        Set-PianinoClientSize 880 520
        Save-PianinoFrame recognized-compact Ready 880 520
        Send-PianinoKey 0x71
        Wait-PianinoState Playing 'T18 F2 playback'
        Start-Sleep -Milliseconds 1200
        Send-PianinoKey 0x72
        Wait-PianinoState Paused 'T18 F3 pause'
        Save-PianinoFrame recognized-paused Paused 880 520
        Send-PianinoKey 0x73
        Wait-PianinoState Stopped 'T18 F4 stop'
        Close-PianinoRun Stopped
        if ($before -ne (Get-FileHash -LiteralPath $RecognizedMidi).Hash) { throw 'T18 modified its source.' }
        $evidence['recognition'] = [ordered]@{
            midi_sha256=$before.ToLowerInvariant(); engine='basic-pitch'; initial_tone='classic'
            physical_sound=$false; input_unchanged=$true
        }
    }
    # T08. Only owned windows and disposable copies. Capture the prior
    # representation before each decision, then inspect the actual saved file.
    $evidence['majestic'] = [ordered]@{
        checks=[Collections.Generic.List[object]]::new()
        midi_inventories=[Collections.Generic.List[object]]::new()
        physical_game=$false
    }
    $gameMidiReader=Join-Path $PSScriptRoot 't08_source_contract.py'
    $gameMidiSelfTest=& python -B $gameMidiReader --self-test
    if ($LASTEXITCODE -ne 0) { throw 'T08 independent MIDI inventory controls failed.' }
    $evidence.majestic['midi_reader']=[ordered]@{
        file='rust/baseline/tools/t08_source_contract.py'
        sha256=(Get-FileHash -LiteralPath $gameMidiReader).Hash.ToLowerInvariant()
        self_test=($gameMidiSelfTest | ConvertFrom-Json -AsHashtable)
    }
    function Read-PianinoGameMidi([string]$Step,[string]$Path,[int]$Notes,[int]$Drums) {
        $raw=& python -B $gameMidiReader $Path --notes $Notes --drums $Drums
        if ($LASTEXITCODE -ne 0) { throw "T08 independent MIDI inventory failed: $Step" }
        $parsed=$raw | ConvertFrom-Json -AsHashtable
        if ($parsed.sha256 -ne (Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant()) {
            throw "T08 MIDI changed during independent readback: $Step"
        }
        $parsed['step']=$Step
        $evidence.majestic.midi_inventories.Add($parsed)
        return $parsed
    }
    function Wait-PianinoGame([string]$Step, [int]$Metric, [int]$Expected) {
        $deadline = $clock.ElapsedMilliseconds + 6000
        do {
            $value = $window.Rehearsal($Metric)
            if ($window.Rehearsal(109) -eq 1) { break }
            if ($value -eq $Expected) {
                $evidence.majestic.checks.Add([ordered]@{step=$Step; metric=$Metric; value=$value})
                return
            }
            [Threading.Thread]::Sleep(16)
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        $size=$window.Client()
        Save-PianinoFrame game-error $window.State() $size[0] $size[1]
        throw "T08 $Step. Metric $Metric expected $Expected, observed $value."
    }
    function Select-PianinoLegacyPreparation {
        if ($window.Rehearsal(360) -eq 1) {
            $size=$window.Client()
            $window.ClickSync($size[0]-700,99)
            $deadline=$clock.ElapsedMilliseconds+10000
            do {
                if ($window.Rehearsal(101) -eq 1 -and $window.Rehearsal(360) -eq 0) { return }
                [Threading.Thread]::Sleep(16)
            } while ($clock.ElapsedMilliseconds -lt $deadline)
            throw 'Historical T08 explicit compatibility selection failed.'
        }
        if ($window.Rehearsal(360) -ne 0) { throw 'Historical T08 has no reviewed compatibility mode.' }
    }
    $gameInput=Join-Path $profileRoot 'etude.mid'
    $gameCopy=Join-Path $profileRoot 'etude.majestic.mid'
    $secondCopy=Join-Path $profileRoot 'etude.majestic.majestic.mid'
    $fixtureDir=Split-Path -Parent $Midi
    [IO.File]::Copy((Join-Path $fixtureDir 't08-majestic.mid'),$gameInput)
    $initialHash=(Get-FileHash -LiteralPath $gameInput).Hash
    # The ordinary document keeps all MIDI channels. Piano-only preparation
    # is a separate explicit projection; its saved bytes are checked below.
    $gameSourceInventory=Read-PianinoGameMidi 'original source including percussion' $gameInput 25 2
    if ($gameSourceInventory.sha256 -ne $evidence.majestic.midi_reader.self_test.source.sha256) {
        throw 'T08 source differs from the independently checked fixture.'
    }
    $inputs=@($gameInput,$gameCopy,(Join-Path $fixtureDir 't08-dense.mid'))
    if ($RecognizedMidi) { $inputs+=$RecognizedMidi }
    foreach ($inputPath in $inputs) {
        $window=$null
        $child.Dispose()
        $child=$null
        $inputHash=(Get-FileHash -LiteralPath $inputPath).Hash
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--extended-keys',$Bank,$inputPath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'T08 load'
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        if ($inputPath -eq $gameInput) {
            Wait-PianinoGame 'original chart includes percussion' 111 $gameSourceInventory.notes
            Save-PianinoFrame game-ready Ready 1280 720
            Click-PianinoStudioNav 1
        } else { Send-PianinoKey 0x78 }
        Wait-PianinoGame 'review visible' 100 1
        Wait-PianinoGame 'preview calculated' 101 1
        Select-PianinoLegacyPreparation
        Wait-PianinoGame 'no pending application' 106 0
        Wait-PianinoGame 'tempo kept by default' 102 100
        if ($inputPath -eq $gameInput) {
            Wait-PianinoGame 'source drums match MIDI bytes' 112 $gameSourceInventory.drums
            Wait-PianinoGame 'added attacks' 103 6
            Wait-PianinoGame 'unapplied chart retains all source notes' 111 $gameSourceInventory.notes
            Save-PianinoFrame game-review Ready 1280 720
            Send-PianinoKey 0x41
            Wait-PianinoGame 'before A' 107 1
            Wait-PianinoGame 'source playing' 108 2
            Send-PianinoKey 0x27
            Wait-PianinoGame 'moving reference stops preview' 107 0
            Send-PianinoKey 0x42
            Wait-PianinoGame 'after B' 107 2
            Wait-PianinoGame 'arranged playing' 108 2
            Send-PianinoKey 0x72
            Wait-PianinoGame 'pause' 108 3
            Send-PianinoKey 0x73
            Wait-PianinoGame 'stop' 107 0
            Send-PianinoKey 0x54
            Wait-PianinoGame 'allow slower' 114 1
            Wait-PianinoGame 'no unwanted slowdown' 102 100
            Set-PianinoClientSize 880 520
            Save-PianinoFrame game-review-compact Ready 880 520
            Send-PianinoKey 0x53
            Wait-PianinoGame 'save prompt' 105 83
            Save-PianinoFrame game-save Ready 880 520
            Send-PianinoKey 27
            Wait-PianinoGame 'decline save' 105 0
            if (Test-Path -LiteralPath $gameCopy) { throw 'T08 save on decline' }
            Send-PianinoKey 0x53
            Wait-PianinoGame 'second save prompt' 105 83
            Send-PianinoKey 13
            Wait-PianinoGame 'save separate MIDI' 110 1
            if (!(Test-Path -LiteralPath $gameCopy)) { throw 'T08 no file' }
            $gameCopyInventory=Read-PianinoGameMidi 'saved arrangement has no percussion' $gameCopy 28 0
            if ($gameCopyInventory.note_channels[0] -ne $gameCopyInventory.notes) {
                throw 'T08 saved arrangement is not the single piano channel.'
            }
            [IO.File]::Copy($gameCopy,(Join-Path $waveDir 'majestic.mid'))
            Send-PianinoKey 13
            Wait-PianinoGame 'apply' 106 1
            Wait-PianinoGame 'keyboard projection matches saved MIDI' 111 $gameCopyInventory.notes
            $sourceAfterApply=$window.Practice(70,0)
            if ($sourceAfterApply -ne $gameSourceInventory.notes) {
                throw 'T08 applying the arrangement replaced the source document.'
            }
            $evidence.majestic['source_document_notes_after_apply']=$sourceAfterApply
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame game-applied Ready 1280 720
            Send-PianinoKey 0x71
            Wait-PianinoState Playing 'T08 applied playback'
            Send-PianinoKey 0x73
            Wait-PianinoState Stopped 'T08 stop'
            Send-PianinoKey 0x78
            Wait-PianinoGame 'reopen' 101 1
            Select-PianinoLegacyPreparation
            Wait-PianinoGame 'no cumulative taps' 103 6
            Send-PianinoKey 0x52
            Wait-PianinoGame 'restore' 106 0
            Wait-PianinoGame 'restore all source channels including percussion' 111 $gameSourceInventory.notes
        } elseif ($inputPath -eq $gameCopy) {
            Wait-PianinoGame 'reopened keyboard projection matches saved MIDI' 111 $gameCopyInventory.notes
            Wait-PianinoGame 'verified marker' 113 6
            Wait-PianinoGame 'recalculated taps' 103 6
            Send-PianinoKey 0x53
            Wait-PianinoGame 'save after restart' 105 83
            Send-PianinoKey 13
            Wait-PianinoGame 'second save' 110 1
            if ((Get-FileHash -LiteralPath $secondCopy).Hash -ne $inputHash) { throw 'T08 accumulated repeats' }
            [void](Read-PianinoGameMidi 'resaved arrangement still has no percussion' $secondCopy 28 0)
            Send-PianinoKey 27
            Wait-PianinoGame 'exit' 100 0
        } elseif ($inputPath -eq $RecognizedMidi) {
            Wait-PianinoGame 'T18 acceptable' 104 1
            Send-PianinoKey 13
            Wait-PianinoGame 'T18 apply' 106 1
            Wait-PianinoGame 'T18 no deleted attacks' 111 53
        } else {
            Wait-PianinoGame 'dense blocked at full speed' 104 0
            Save-PianinoFrame game-dense Ready 1280 720
            Send-PianinoKey 0x54
            Wait-PianinoGame 'verified slower candidate' 102 46
            Wait-PianinoGame 'candidate available' 104 1
            Send-PianinoKey 13
            Wait-PianinoGame 'explicit tempo prompt' 105 13
            Save-PianinoFrame game-confirm Ready 1280 720
            Send-PianinoKey 27
            Wait-PianinoGame 'cancel tempo change' 105 0
            Wait-PianinoGame 'not applied' 106 0
            Send-PianinoKey 27
            Wait-PianinoGame 'close draft' 100 0
            Send-PianinoKey 0x78
            Wait-PianinoGame 'new draft full speed' 102 100
            Send-PianinoKey 0x54
            Wait-PianinoGame 'choose again' 102 46
            Send-PianinoKey 13
            Wait-PianinoGame 'confirm again' 105 13
            Send-PianinoKey 13
            Wait-PianinoGame 'explicitly applied' 106 1
            Wait-PianinoGame 'all repeats kept' 111 21
            Send-PianinoKey 8
            Wait-PianinoGame 'old plan invalidated' 106 0
            Wait-PianinoGame 'new keyboard checked' 101 1
            Wait-PianinoGame 'new layout requires approval' 104 0
            Send-PianinoKey 27
            Wait-PianinoGame 'close revised preview' 100 0
        }
        Wait-PianinoState Ready 'T08 end'
        Close-PianinoRun Ready
        if ((Get-FileHash -LiteralPath $inputPath).Hash -ne $inputHash) { throw 'T08 changed input bytes' }
    }
    $evidence.majestic['source_sha256']=$initialHash.ToLowerInvariant()
    $evidence.majestic['copy_sha256']=(Get-FileHash -LiteralPath $gameCopy).Hash.ToLowerInvariant()
    $evidence.majestic['saved_twice_identical']=$true
    Write-Host "T08_PASS $($evidence.majestic.checks.Count) Majestic checks with two keyboard layouts"
    # T05/T08. Exact source bytes are restored after the original has been
    # removed from this disposable directory. No external profile is read.
    $priorEditor=$evidence.editor.checks.Count
    $priorGame=$evidence.majestic.checks.Count
    $legacyInput=Join-Path $profileRoot 'Сумерки.autoplay'
    $legacyProject=Join-Path $profileRoot 'Сумерки.pianino'
    $legacyRaw=Join-Path $profileRoot 'Сумерки.original.autoplay'
    $legacyGame=Join-Path $profileRoot 'Сумерки.majestic.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't05-dusk.autoplay'),$legacyInput)
    $legacyHash=(Get-FileHash -LiteralPath $legacyInput).Hash
    $legacy=@($legacyInput,$legacyProject,(Join-Path $fixtureDir 't05-chords.txt'),(Join-Path $fixtureDir 't05-early.txt'))
    foreach($inputPath in $legacy){
        $window=$null
        $child.Dispose()
        $child=$null
        $inputHash=(Get-FileHash -LiteralPath $inputPath).Hash
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--extended-keys',$Bank,$inputPath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'T05 load'
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        if ($inputPath -eq $legacyInput) {
            Wait-PianinoGame 'T05 keyboard projection' 111 24
            Save-PianinoFrame sheet-studio Ready 1280 720
        }
        Send-PianinoKey 0x45
        Wait-PianinoEdit 'T05 source panel' 30 1
        if ($inputPath -eq $legacyInput -or $inputPath -eq $legacyProject) {
            Wait-PianinoEdit 'T05 channel messages stored separately' 46 48
            Wait-PianinoEdit 'T05 old open parenthesis' 48 40
            Wait-PianinoEdit 'T05 pitch of old open parenthesis' 47 49
            if ($inputPath -eq $legacyInput) {
                Wait-PianinoEdit 'T05 original velocity' 33 62
                Save-PianinoFrame sheet-source Ready 1280 720
                Set-PianinoClientSize 880 520
                Save-PianinoFrame sheet-compact Ready 880 520
                Send-PianinoKey 13
                Wait-PianinoEdit 'T05 edit' 30 2
                Send-PianinoKey 0x56
                Wait-PianinoEdit 'T05 change velocity' 33 63
                Send-PianinoKey 13
                Wait-PianinoEdit 'T05 apply' 42 1
                Send-PianinoKey 0x53
                Wait-PianinoEdit 'T05 save' 37 1
            } else {
                if(Test-Path -LiteralPath $legacyInput){throw 'T05 original should be absent'}
                Wait-PianinoEdit 'T05 persisted edit' 42 1
                Wait-PianinoEdit 'T05 persisted velocity' 33 63
                Send-PianinoKey 0x52
                Wait-PianinoEdit 'T05 restored from project' 42 0
                Wait-PianinoEdit 'T05 original attack after restart' 33 62
                Send-PianinoKey 0x49
                $deadline=$clock.ElapsedMilliseconds+3000
                while(-not [IO.File]::Exists($legacyRaw)){
                    if ($clock.ElapsedMilliseconds -ge $deadline){throw 'T05 no archived copy'}
                    Start-Sleep -Milliseconds 10
                }
                if ((Get-FileHash -LiteralPath $legacyRaw).Hash -ne $legacyHash){throw 'T05 original bytes changed'}
            }
        } else {
            Wait-PianinoEdit 'T05 text without timed events' 46 0
            Wait-PianinoEdit 'T05 replacement before source' 48 117
            Wait-PianinoEdit 'T05 y mapped to u' 47 64
        }
        Send-PianinoKey 27
        Wait-PianinoEdit 'T05 leave panel' 30 0
        Send-PianinoKey 0x78
        Wait-PianinoGame 'T05 loaded by F9' 101 1
        Select-PianinoLegacyPreparation
        Wait-PianinoGame 'T05 playable' 104 1
        Wait-PianinoGame 'T05 no slowdown' 102 100
        if($inputPath -eq $legacyProject){
            Wait-PianinoGame 'T05 repeats from existing attacks' 103 6
            Save-PianinoFrame sheet-majestic Ready 1280 720
            Send-PianinoKey 0x53
            Wait-PianinoGame 'T05 confirm MIDI copy' 105 83
            Send-PianinoKey 13
            Wait-PianinoGame 'T05 saved' 110 1
            [IO.File]::Copy($legacyGame,(Join-Path $waveDir 'sheet.majestic.mid'))
        }
        Send-PianinoKey 13
        Wait-PianinoGame 'T05 apply prepared score' 106 1
        if($inputPath -eq $legacyProject){Wait-PianinoGame 'T05 24 plus 6' 111 30}
        Send-PianinoKey 0x71
        Wait-PianinoState Playing 'T05 keyboard playback'
        Send-PianinoKey 0x73
        Wait-PianinoState Stopped 'T05 stop'
        Close-PianinoRun Stopped
        if ((Get-FileHash -LiteralPath $inputPath).Hash -ne $inputHash){throw 'T05 changed source or project'}
        if ($inputPath -eq $legacyInput){
            if (!(Test-Path -LiteralPath $legacyProject)){throw 'T05 missing project'}
            Remove-Item -LiteralPath $legacyInput
        }
    }
    $evidence['sheets']=[ordered]@{
        checks=$evidence.editor.checks.Count-$priorEditor+$evidence.majestic.checks.Count-$priorGame
        source_sha256=$legacyHash.ToLowerInvariant()
        restored_sha256=(Get-FileHash -LiteralPath $legacyRaw).Hash.ToLowerInvariant()
        game_sha256=(Get-FileHash -LiteralPath $legacyGame).Hash.ToLowerInvariant()
        project_sha256=(Get-FileHash -LiteralPath $legacyProject).Hash.ToLowerInvariant()
        source_removed_before_restart=$true
    }
    Write-Host "T05_PASS $($evidence.sheets.checks) sheet import and recovery checks"
    # Exercise a normal, initially empty LOCALAPPDATA. No preset switches.
    $klog=[Collections.Generic.List[object]]::new()
    $evidence['shortcuts']=[ordered]@{checks=$klog; scope='focused client'}
    function Assert-Shortcut([int]$Metric,[int]$Expected,[string]$Name,[int]$Index=0) {
        $actual=$window.Practice($Metric,$Index)
        if ($actual -ne $Expected) { throw "$Name expected $Expected, received $actual" }
        $klog.Add([ordered]@{name=$Name;metric=$Metric;index=$Index;value=$actual})
    }
    $testScore=Join-Path $profileRoot 'profile.autoplay'
    [IO.File]::Copy((Join-Path $fixtureDir 't05-profile.autoplay'),$testScore)
    $scoreDigest=(Get-FileHash -LiteralPath $testScore).Hash
    $edited=Join-Path $profileRoot 'profile.edited.autoplay'
    $settings=Join-Path $profileRoot 'PianinoStudio/NeonPreview/shortcuts.v1'
    foreach($phase in @('Defaults','Custom','Empty','Reopen','Damaged')){
        $keyProfile=$phase
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $testPath=if($phase -eq 'Reopen'){$edited}else{$testScore}
        if($phase -eq 'Damaged'){ [IO.File]::WriteAllText($settings,'damaged') }
        foreach($item in @('--ci',$Bank,$testPath)){ $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Shortcut settings $phase"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        switch ($phase) {
            'Defaults' {
                Assert-Shortcut 121 3 'Exactly three defaults'
                foreach($n in 0..2){Assert-Shortcut 122 (113+$n) 'F2 F3 F4' $n}
                foreach($vk in @(0x78,0x77,0x76,0x75,0x45,0x4d,0x48,0x50,0x24,0x2d)){$window.Tap($vk)}
                Assert-Shortcut 128 0 'M has no default'
                Assert-Shortcut 30 0 'E has no default'
                if($window.Rehearsal(100) -ne 0 -or $null -ne $window.Hud()){throw 'Unassigned key opened a panel'}
                Save-PianinoFrame keys-studio Ready 1280 720
                Click-PianinoStudioAction 'studio.controls'
                Assert-Shortcut 120 1 'Open settings with mouse'
                Save-PianinoFrame keys-default Ready 1280 720
                $window.Tap(13)
                Assert-Shortcut 124 0 'Await start shortcut'
                $window.Tap(0x72)
                Assert-Shortcut 125 1 'F3 conflict explained'
                Assert-Shortcut 126 113 'Conflict preserves original'
                Save-PianinoFrame keys-conflict Ready 1280 720
                $window.SimulateFocus($false)
                Assert-Shortcut 124 -1 'Capture cancelled on blur'
                $window.SimulateFocus($true)
                $window.Tap(13)
                $window.Tap(0x75)
                Assert-Shortcut 126 117 'F6 replaces F2'
                $window.ClickSync(1190,212)
                Assert-Shortcut 123 2 'Unassign pause using mouse'
                $window.ClickSync(1190,90)
                Assert-Shortcut 123 3 'Undo clear in draft'
                $window.ClickSync(100,675)
                Assert-Shortcut 126 113 'Reset only draft'
                $window.ClickSync(1190,90)
                Assert-Shortcut 126 117 'Undo reset preserves previous custom key'
                $window.ClickSync(985,90)
                $window.TypeScore('СТУДИЯ откр')
                Assert-Shortcut 133 1 'Search active'
                Assert-Shortcut 132 1 'Search across groups by two words'
                Assert-Shortcut 134 1 'Search moved to Studio'
                Save-PianinoFrame keys-search Ready 1280 720
                $window.TypeScore('ж')
                Assert-Shortcut 132 0 'No results'
                $window.Tap(13)
                Assert-Shortcut 124 -1 'Empty search never starts key capture'
                $window.ClickSync(1160,674)
                Assert-Shortcut 133 0 'Close search only'
                Assert-Shortcut 120 1 'Hidden Save cannot commit changes'
                Assert-Shortcut 122 113 'Live binding still unchanged'
                if (Test-Path -LiteralPath $settings){throw 'Search changed disk'}
                $window.Tap(27)
                Assert-Shortcut 120 0 'Escape exits'
                Assert-Shortcut 122 113 'Cancelled edit restored'
                if (Test-Path -LiteralPath $settings){throw 'Cancel changed disk'}
                Click-PianinoStudioAction 'studio.controls'
                $window.Tap(13)
                $window.Tap(0x75)
                $window.Tap(0x28)
                $window.Tap(13)
                $window.Tap(0x73)
                Assert-Shortcut 124 1 'Conflicting key needs a decision'
                Assert-Shortcut 125 1 'Show swap offer'
                Assert-Shortcut 126 114 'Keep old pause before confirmation' 1
                Assert-Shortcut 126 115 'Keep old stop before confirmation' 2
                Save-PianinoFrame exchange-offer Ready 1280 720
                $window.Tap(27)
                Assert-Shortcut 124 -1 'Escape cancels exchange'
                Assert-Shortcut 126 114 'Cancelling exchange preserves pause' 1
                Assert-Shortcut 126 115 'Cancelling exchange preserves stop' 2
                $window.Tap(13)
                $window.Tap(0x73)
                Set-PianinoClientSize 880 520
                Save-PianinoFrame exchange-small Ready 880 520
                $window.ClickSync(156,477)
                Assert-Shortcut 124 -1 'Exchange complete'
                Assert-Shortcut 126 115 'Pause on F4' 1
                Assert-Shortcut 126 114 'Stop on F3' 2
                Assert-Shortcut 123 3 'No silent unbinding'
                Assert-Shortcut 122 114 'Active pause unchanged until save' 1
                Assert-Shortcut 122 115 'Active stop unchanged until save' 2
                Set-PianinoClientSize 1280 720
                $window.Tap(0x27)
                $window.Tap(0x28)
                $window.Tap(0x28)
                $window.Tap(13)
                $window.Tap(0x7b)
                Assert-Shortcut 126 123 'Prepare on F12' 8
                Assert-Shortcut 123 4 'Exactly four enabled'
                Set-PianinoClientSize 880 520
                Save-PianinoFrame keys-compact Ready 880 520
                $window.ClickSync(777,477)
                Assert-Shortcut 120 0 'Save and exit'
                if (!(Test-Path -LiteralPath $settings)){throw 'Missing shortcut preferences'}
                $evidence.shortcuts['custom_sha256']=(Get-FileHash $settings).Hash
                Close-PianinoRun Ready
            }
            'Custom' {
                Assert-Shortcut 121 4 'Persisted custom profile'
                Assert-Shortcut 122 117 'Start survived restart'
                Assert-Shortcut 122 123 'Majestic survived restart' 8
                Save-PianinoFrame keys-remapped Ready 1280 720
                $window.Tap(0x71)
                $window.Tap(0x78)
                if($window.Rehearsal(100) -ne 0 -or $window.State() -ne 'Ready'){throw 'Removed F2 or F9 active'}
                $window.Tap(0x7b)
                Wait-PianinoGame 'custom key prepares profile' 101 1
                Wait-PianinoGame 'saved hold minimum' 116 26
                Wait-PianinoGame 'profile timing enabled' 117 1
                Save-PianinoFrame keys-profile Ready 1280 720
                $window.ClickSync(850,100)
                Wait-PianinoGame 'switch to reliable timing' 115 1
                Wait-PianinoGame 'new plan completed' 101 1
                Wait-PianinoGame 'reliable hold minimum' 116 26
                Save-PianinoFrame keys-reliable Ready 1280 720
                $window.ClickSync(288,268)
                Wait-PianinoGame 'A by mouse' 108 2
                $window.Tap(0x73)
                Wait-PianinoGame 'F4 pauses instead of stopping' 108 3
                $window.Tap(0x72)
                Wait-PianinoGame 'F3 stops alternate preview' 107 0
                $window.Tap(27)
                $window.Tap(0x75)
                Wait-PianinoState Playing 'Configured start F6'
                $window.Tap(0x73)
                Wait-PianinoState Paused 'Configured pause F4'
                $window.Key(0x73,$true,$false)
                Start-Sleep -Milliseconds 100
                if ($window.State() -ne 'Paused'){ throw 'Repeated remapped pause toggled twice' }
                $window.Tap(0x72)
                Wait-PianinoState Stopped 'Configured stop F3'
                Click-PianinoStudioAction 'studio.controls'
                $window.ClickSync(245,675)
                Assert-Shortcut 123 69 'Extended is opt in'
                $window.ClickSync(414,675)
                Assert-Shortcut 123 0 'All cleared'
                $window.ClickSync(1150,675)
                Assert-Shortcut 121 0 'All cleared on save'
                Close-PianinoRun Stopped
            }
            'Empty' {
                Assert-Shortcut 121 0 'Completely empty after restart'
                foreach($vk in 112..135){$window.Tap($vk)}
                if($window.State() -ne 'Ready' -or $window.Rehearsal(100) -ne 0){throw 'Function key still active'}
                Save-PianinoFrame keys-disabled Ready 1280 720
                Click-PianinoStudioNav 5
                Assert-Shortcut 30 1 'Notes open with mouse'
                $window.Tap(13)
                $window.Tap(0x56)
                Assert-Shortcut 33 62 'V disabled in editor'
                $window.Tap(0x28)
                $window.Tap(0x28)
                $window.Tap(0x27)
                Assert-Shortcut 33 63 'Velocity by focused field'
                $window.Tap(13)
                $window.ClickSync(812,598)
                if(!(Test-Path -LiteralPath $edited)){throw 'Missing edited autoplay'}
                Save-PianinoFrame keys-export Ready 1280 720
                $evidence.shortcuts['export_sha256']=(Get-FileHash $edited).Hash
                $window.ClickSync(100,671)
                Click-PianinoStudioAction 'studio.play'
                Wait-PianinoState Playing 'No shortcuts mouse start'
                Click-PianinoStudioAction 'studio.pause'
                Wait-PianinoState Paused 'No shortcuts mouse pause'
                Click-PianinoStudioAction 'studio.stop'
                Wait-PianinoState Stopped 'No shortcuts mouse stop'
                Close-PianinoRun Stopped
            }
            'Reopen' {
                Click-PianinoStudioNav 5
                Assert-Shortcut 33 63 'Exported velocity persisted'
                Assert-Shortcut 46 48 'Original events retained'
                $window.Tap(27)
                Click-PianinoStudioAction 'studio.controls'
                $window.ClickSync(80,675)
                $window.ClickSync(1170,675)
                Assert-Shortcut 121 3 'Reset to legacy defaults'
                Close-PianinoRun Ready
            }
            'Damaged' {
                Assert-Shortcut 129 1 'Damaged profile reported'
                Assert-Shortcut 121 3 'Safe three-key fallback'
                Click-PianinoStudioAction 'studio.controls'
                $window.ClickSync(1170,675)
                Assert-Shortcut 129 0 'Explicit save repairs preferences'
                if([IO.File]::ReadAllText([IO.Path]::ChangeExtension($settings,'damaged')) -ne 'damaged'){throw 'Lost damaged preferences'}
                Close-PianinoRun Ready
            }
        }
    }
    if((Get-FileHash $testScore).Hash -ne $scoreDigest){throw 'Modified test source'}
    $evidence.shortcuts['source_sha256']=$scoreDigest
    Write-Host "M1_SHORTCUTS_PASS $($klog.Count) keyboard checks, 5 processes"
    $readRoot=Join-Path $env:RUNNER_TEMP 'reference3187/CandidateA'
    if ($env:GITHUB_ACTIONS -eq 'true' -and !(Test-Path -LiteralPath $readRoot)) {throw 'Missing pinned 3.18.7 reference for the compatibility check'}
    if (Test-Path -LiteralPath $readRoot) {
        $env:PIANINO_LEGACY_PROBE_DIR=Join-Path $profileRoot 'reader'
        Push-Location (Join-Path $PSScriptRoot '../..')
        try {
            cargo test --frozen -p pianino-midi --release --test legacy_export legacy_codec_pair
            if($LASTEXITCODE -ne 0){throw 'Rust legacy export fixture failed'}
            $reader=@(& powershell.exe -NoProfile -File (Join-Path $PSScriptRoot 'check_legacy.ps1') -Root $readRoot -Directory $env:PIANINO_LEGACY_PROBE_DIR)
            $reader | ForEach-Object {Write-Host $_}
            if($LASTEXITCODE -ne 0 -or @($reader | Where-Object {$_ -match '^PASS '}).Count -ne 4){throw 'Legacy reader failed'}
            $evidence['legacy_reader']=$reader
        } finally {Pop-Location; Remove-Item Env:PIANINO_LEGACY_PROBE_DIR -ErrorAction SilentlyContinue}
    }
    $archive=[ordered]@{checks=[Collections.Generic.List[object]]::new();outputs=[ordered]@{}}
    $evidence['archive']=$archive
    function Wait-Archive([string]$Step,[int]$Metric,[int]$Expected){
        $deadline=$clock.ElapsedMilliseconds+4000
        do {
            $got=$window.Practice($Metric,0)
            if($got -eq $Expected){
                $archive.checks.Add([ordered]@{step=$Step; metric=$Metric; value=$got})
                return
            }
            Start-Sleep -Milliseconds 15
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        throw "$Step expected $Expected, observed $got"
    }
    foreach ($part in @('t05-streams','t08-owned','t08-unmarked')){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $inputFile=Join-Path $profileRoot "$part.autoplay"
        [IO.File]::Copy((Join-Path $fixtureDir "$part.autoplay"),$inputFile)
        $inputHash=(Get-FileHash $inputFile).Hash
        foreach($item in @('--ci',$Bank,$inputFile)){ $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Document $part"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Wait-Archive "$part defaults" 121 3
        if($part -eq 't05-streams'){
            Click-PianinoStudioNav 5
            Wait-Archive 'Inspect notes' 30 1
            $window.ClickSync(1000,110)
            Wait-Archive 'Hear selection' 58 2
            $window.Tap(0x72)
            Wait-Archive 'Pause selection' 58 3
            Save-PianinoFrame exchange-note Ready 1280 720
            $window.ClickSync(843,110)
            Wait-Archive 'Continue by mouse' 58 2
            $window.ClickSync(990,110)
            Wait-Archive 'Stop by mouse' 43 0
            $window.Tap(13)
            $window.ClickSync(1150,110)
            Wait-Archive 'Hear draft' 58 2
            $window.ClickSync(844,110)
            Wait-Archive 'Pause draft by mouse' 58 3
            $window.Tap(0x73)
            Wait-Archive 'Stop draft by key' 43 0
            $window.Tap(27)
            Wait-Archive 'Keyboard document has its own messages' 46 36
            $window.ClickSync(838,110)
            Wait-Archive 'Open archive' 59 1
            $window.Tap(0x41)
            $window.Tap(0x42)
            Wait-Archive 'A and B disabled by default' 43 0
            Save-PianinoFrame archive-streams Ready 1280 720
            $window.ClickSync(155,520)
            Wait-Archive 'Document selected' 43 3
            Wait-Archive 'Document playing' 58 2
            $window.Tap(0x72)
            Wait-Archive 'F3 pauses' 58 3
            Save-PianinoFrame archive-paused Ready 1280 720
            $window.ClickSync(964,670)
            Wait-Archive 'Resume by mouse' 58 2
            $window.ClickSync(790,520)
            Wait-Archive 'Source selected' 43 4
            Wait-Archive 'Source playing' 58 2
            $window.Tap(0x73)
            Wait-Archive 'F4 stops' 43 0
            $window.ClickSync(465,520)
            $window.ClickSync(1070,520)
            $window.ClickSync(465,520)
            foreach($name in @('events','workspace','events-2')){
                $path=Join-Path $profileRoot "t05-streams.$name.mid"
                $digest=(Get-FileHash $path).Hash
                $expected=if($name -eq 'workspace'){'f237c329a02b76ca9b2d5df2f3c7d0a1e347e38a046284c51a0e7fc148b149ef'}else{'4bd7e67f1f5bf16fb6790e3e5ee37514863fb538fdd1aea6b1206c817fd29404'}
                if($digest -ne $expected){throw "Wrong exported $name stream"}
                $archive.outputs[$name]=$digest
            }
            Set-PianinoClientSize 880 520
            Save-PianinoFrame archive-compact Ready 880 520
            $window.ClickSync(535,320)
            Wait-Archive 'Narrow source' 43 4
            Wait-Archive 'Narrow playback' 58 2
            $window.ClickSync(782,470)
            Wait-Archive 'Narrow mouse stop' 43 0
            $window.ClickSync(90,470)
            Wait-Archive 'Return to notes' 59 0
            Wait-Archive 'Remain on original' 30 1
            $window.Tap(27)
            Wait-Archive 'Close notes' 30 0
        }else{
            Click-PianinoStudioNav 1
            Wait-PianinoGame "$part plan" 101 1
            Select-PianinoLegacyPreparation
            if($part -eq 't08-owned'){
                Wait-PianinoGame 'Marked repeats' 113 2
                Wait-PianinoGame 'Recreated once' 103 2
                Save-PianinoFrame archive-marked Ready 1280 720
            }else{
                Wait-PianinoGame 'Unmarked verified repeats' 113 5
                Wait-PianinoGame 'Migrated to one repeat' 103 1
                Set-PianinoClientSize 880 520
                Save-PianinoFrame archive-unmarked Ready 880 520
            }
            $window.Tap(27)
            Wait-PianinoGame "$part back" 100 0
        }
        Close-PianinoRun Ready
        if ((Get-FileHash $inputFile).Hash -ne $inputHash){throw "Changed input $part"}
        $archive.outputs[$part]=$inputHash
    }
    Write-Host "M1_ARCHIVE_PASS $($archive.checks.Count) checks, two distinct streams, 3.17.8 and 3.17.9 recovery"
    $kept=Join-Path $profileRoot 't08-owned.edited.autoplay'
    $prepped=Join-Path $profileRoot 't08-owned.autoplay'
    foreach ($phase in @('manual','prepared','reopen')) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $file=if($phase -eq 'manual'){$prepped}elseif($phase -eq 'prepared'){$kept}else{[IO.Path]::ChangeExtension($kept,'edited.autoplay')}
        foreach($item in @('--ci',$Bank,$file)){ $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Edited document $phase"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        if($phase -ne 'manual'){
            Click-PianinoStudioNav 1
            Wait-PianinoGame "$phase review" 101 1
            Select-PianinoLegacyPreparation
            if($phase -eq 'prepared'){
                Wait-PianinoGame 'Other pitch edit keeps two markers' 113 2
                Save-PianinoFrame exchange-kept Ready 1280 720
            }else{
                Wait-PianinoGame 'Edited split is always manual' 113 0
            }
            $window.Tap(27)
            Wait-PianinoGame "$phase back" 100 0
        }
        Click-PianinoStudioNav 5
        Wait-Archive "$phase open" 30 1
        if($phase -eq 'reopen'){
            Wait-Archive 'Edited split velocity' 33 85
            $window.Tap(0x27)
            Wait-Archive 'Manual note also preserved' 33 73
            Save-PianinoFrame exchange-reopened Ready 1280 720
        }else{
            if($phase -eq 'manual'){ $window.Tap(0x27) }
            $v=if($phase -eq 'manual'){72}else{84}
            Wait-Archive "$phase before" 33 $v
            $window.Tap(13)
            $window.Tap(0x28)
            $window.Tap(0x28)
            $window.Tap(0x6b)
            Wait-Archive "$phase numpad plus" 33 ($v+1)
            $window.Tap(0x6d)
            Wait-Archive "$phase numpad minus" 33 $v
            $window.Tap(0x27)
            $window.Tap(13)
            Wait-Archive "$phase edited" 33 ($v+1)
            $window.ClickSync(812,598)
            $dest=[IO.Path]::ChangeExtension($file,'edited.autoplay')
            $archive.outputs[$phase]=(Get-FileHash $dest).Hash
        }
        $window.Tap(27)
        Close-PianinoRun Ready
    }
    if((Get-FileHash $prepped).Hash -ne $archive.outputs['t08-owned']){throw 'Modified marked original'}
    if((Get-FileHash $kept).Hash -ne $archive.outputs['manual']){throw 'Overwrote first edit'}
    Write-Host "M1_EXCHANGE_PASS $($archive.checks.Count) checks after reopening edits"
    # T10. The device clock runs freely while only fresh note edges move a
    # manual step. Exercise both default bindings and an entirely empty set.
    $evidence['manual']=[ordered]@{
        checks=[Collections.Generic.List[object]]::new()
        physical_keyboard=$false
        physical_audio=$false
    }
    function Assert-Manual([int]$Metric,[int]$Expected,[string]$Label,[int]$Pitch=0) {
        $deadline=$clock.ElapsedMilliseconds+3000
        do {
            $actual=$window.Practice($Metric,$Pitch)
            if($actual -eq $Expected) {
                $evidence.manual.checks.Add([ordered]@{step=$Label;metric=$Metric;pitch=$Pitch;value=$actual})
                return
            }
            Start-Sleep -Milliseconds 12
        } while($clock.ElapsedMilliseconds -lt $deadline)
        throw "T10 $Label expected $Expected, observed $actual"
    }
    foreach($part in @('t10-chords','t10-wide')) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $inputFile=Join-Path $fixtureDir "$part.mid"
        $inputHash=(Get-FileHash $inputFile).Hash
        $argsForTest=@('--ci')
        if($part -eq 't10-wide') { $argsForTest+=@('--keys','-,-,-') }
        foreach($item in ($argsForTest+@($Bank,$inputFile))) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "T10 load $part"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Click-PianinoStudioNav 1
        Wait-PianinoGame 'T10 loaded draft' 101 1
        Select-PianinoLegacyPreparation
        if($part -eq 't10-chords'){
            Save-PianinoFrame manual-entry Ready 1280 720
            $window.Tap(9)
            $window.Tap(13)
            Assert-Manual 141 3 'Three distinct attacks in time'
            Assert-Manual 143 6 'Six pitches required'
            Assert-Manual 121 3 'Three shortcuts only'
            $window.Tap(0x71)
            Wait-PianinoState Playing 'T10 start'
            $window.Key(16,$false,$false)
            $window.Key(0x54,$false,$false)
            $window.Key(16,$false,$true)
            $window.Key(0x54,$true,$false)
            $window.Key(0x54,$false,$false)
            Assert-Manual 145 1 'Shift released before T' 61
            Assert-Manual 142 1 'No repeated T or plain t credit'
            $window.ClickSync(1030,32)
            Test-PianinoHud $true 'T10 click HUD' ($window.FocusState())
            Save-PianinoFrame manual-hud Playing -Hud
            $window.Key(0x54,$false,$true)
            Assert-Manual 145 0 'Release original sharp' 61
            $window.Tap(0x50)
            Assert-Manual 144 1 'Extra p'
            Assert-Manual 146 0 'Cursor held at first chord'
            Save-PianinoFrame manual-partial Playing 1280 720
            $window.Key(0x54,$false,$false)
            Assert-Manual 142 2 'Same physical key without Shift'
            $window.SimulateFocus($false)
            Wait-PianinoState Paused 'T10 focus loss'
            Assert-Manual 145 0 'No stuck t on pause' 60
            $window.SimulateFocus($true)
            $window.Tap(0x55)
            Assert-Manual 142 2 'No note during pause'
            Save-PianinoFrame manual-paused Paused -Hud -FreezeMs 350
            Set-PianinoClientSize 880 520
            Save-PianinoFrame manual-small Paused 880 520
            $window.Tap(0x72)
            Wait-PianinoState Playing 'T10 explicit resume'
            $window.Key(0x54,$true,$false)
            $window.Key(0x54,$false,$true)
            $window.Key(0x55,$false,$false)
            Assert-Manual 140 1 'First chord complete'
            Assert-Manual 146 22050 'Cursor at 500 ms'
            Assert-Manual 145 1 'u held across chord boundary' 64
            $window.Tap(0x54)
            $window.Key(0x55,$true,$false)
            Assert-Manual 142 4 'Held u cannot satisfy next chord'
            $window.Key(0x55,$false,$true)
            # Key posts to the window queue. A synchronous Tap can overtake
            # the posted repeat and release. Observe both before re-striking.
            Assert-Manual 145 0 'u released before fresh strike' 64
            Assert-Manual 142 4 'Queued repeat and release earned no hit'
            $window.Tap(0x55)
            Assert-Manual 140 2 'Second chord complete'
            $window.Tap(0x4f)
            Wait-PianinoState Finished 'T10 finish with release tail'
            Assert-Manual 142 6 'All six hits'
            Assert-Manual 144 1 'One extra in summary'
            Save-PianinoFrame manual-finished Finished 880 520
            $window.Tap(0x71)
            Wait-PianinoState Playing 'T10 repeat'
            Assert-Manual 142 0 'Fresh take'
            $window.Tap(0x73)
            Wait-PianinoState Stopped 'T10 stop'
            $window.Tap(27)
            Wait-PianinoState Ready 'T10 restore previous player'
            Wait-PianinoGame 'T10 draft retained' 101 1
            Wait-PianinoGame 'T10 no implicit apply' 106 0
            $window.Tap(27)
            Close-PianinoRun Ready
        } else {
            $window.ClickSync(782,673)
            Assert-Manual 121 0 'No shortcuts'
            Assert-Manual 147 61 'Full chord without truncation in guide'
            Set-PianinoClientSize 880 520
            $window.Tap(0x71)
            if($window.State() -ne 'Ready'){throw 'Unbound F2 started manual playback'}
            $window.ClickSync(100,463)
            Wait-PianinoState Playing 'T10 mouse start'
            $window.ClickSync(627,32)
            Test-PianinoHud $true 'T10 all notes HUD' ($window.FocusState())
            $window.Tap(0x31)
            Assert-Manual 142 1 'Full chord partial hit'
            Save-PianinoFrame manual-wide Playing 880 520
            Save-PianinoFrame manual-wide-hud Playing -Hud
            $window.ClickSync(300,463)
            Wait-PianinoState Paused 'T10 mouse pause'
            $window.ClickSync(300,463)
            Wait-PianinoState Playing 'T10 mouse resume'
            Assert-Manual 142 1 'Mouse pause preserves hit'
            $window.ClickSync(480,463)
            Wait-PianinoState Stopped 'T10 mouse stop'
            $window.ClickSync(100,463)
            Wait-PianinoState Playing 'T10 replay'
            $window.Key(0x31,$false,$false)
            Assert-Manual 145 1 'Held on close' 36
            Close-PianinoRun Playing
        }
        if((Get-FileHash $inputFile).Hash -ne $inputHash){throw "T10 modified $part"}
    }
    Write-Host "M1_MANUAL_PASS $($evidence.manual.checks.Count) checks, partial chord, focus, tail, 61 keys"
    # M1.19. Inspect an unapplied draft, including the links to exact
    # original events. No edit, file write or tempo change during navigation.
    $priorChecks=$evidence.majestic.checks.Count
    foreach($part in @('t08-majestic','t08-dense')){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $inputFile=Join-Path $fixtureDir "$part.mid"
        $inputHash=(Get-FileHash $inputFile).Hash
        foreach($item in @('--ci',$Bank,$inputFile)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "T25 $part"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Click-PianinoStudioNav 1
        Wait-PianinoGame 'T25 draft' 101 1
        Select-PianinoLegacyPreparation
        if($part -eq 't08-majestic') {
            $window.ClickSync(1020,32)
            Wait-PianinoGame 'Changes by mouse' 119 1
            Wait-PianinoGame 'First source' 120 0
            Wait-PianinoGame 'One attack plus two repeats' 122 3
            Wait-PianinoGame 'Two inputs for same attack' 123 2
            Wait-PianinoGame 'Original group attack' 124 0
            Save-PianinoFrame changes-group Ready 1280 720
            $window.Tap(0x27)
            Wait-PianinoGame 'First linked repeat' 121 7
            Wait-PianinoGame 'Only generated attacks are labeled' 124 1
            $window.Tap(9)
            Wait-PianinoGame 'Second source' 120 2
            Wait-PianinoGame 'Repeat retained on Tab' 121 7
            Set-PianinoClientSize 880 520
            Save-PianinoFrame changes-repeat Ready 880 520
            $window.ClickSync(220,470)
            Wait-PianinoGame 'Hear source around repeat' 107 1
            Wait-PianinoGame 'Playing local excerpt' 108 2
            $window.Tap(0x72)
            Wait-PianinoGame 'Pause source at repeat' 108 3
            $origin=$window.Rehearsal(125)
            if($origin -le 44100) {throw "Repeat started at beginning, frame $origin"}
            $window.ClickSync(340,470)
            Wait-PianinoGame 'Hear proposed arrangement' 107 2
            Wait-PianinoGame 'Playing proposed excerpt' 108 2
            Wait-PianinoGame 'Common origin at full speed' 125 $origin
            $window.SimulateFocus($false)
            Wait-PianinoGame 'Pause excerpt after focus loss' 108 3
            $window.SimulateFocus($true)
            Wait-PianinoGame 'Focus does not resume' 108 3
            Save-PianinoFrame audition-pause Ready 880 520
            $window.ClickSync(440,470)
            Wait-PianinoGame 'Resume with mouse' 108 2
            $window.ClickSync(545,470)
            Wait-PianinoGame 'Stop with mouse' 107 0
            $window.ClickSync(220,470)
            Wait-PianinoGame 'Listen again' 108 2
            $window.ClickSync(810,360)
            Wait-PianinoGame 'Second linked repeat by mouse' 121 14
            Wait-PianinoGame 'Change attack silences playback' 107 0
            Wait-PianinoGame 'Main anchor retained' 126 0
            $window.ClickSync(363,360)
            Wait-PianinoGame 'First source by mouse' 120 0
            Wait-PianinoGame 'Repeat retained by mouse' 121 14
            $window.Tap(0x21)
            Wait-PianinoGame 'Previous change wraps' 120 21
            $window.Tap(0x21)
            Wait-PianinoGame 'Percussion' 120 13
            Wait-PianinoGame 'No output for drums' 122 0
            Save-PianinoFrame changes-drums Ready 880 520
            $window.Tap(0x24)
            $window.Tap(9)
            Wait-PianinoGame 'Choose source of unison' 120 2
            $window.Tap(13)
            Wait-Archive 'Source card opened' 30 1
            Wait-Archive 'Correct original event' 31 2
            Wait-Archive 'No implicit edit' 42 0
            $window.Tap(27)
        } else {
            $window.Tap(9)
            $window.Tap(9)
            $window.Tap(13)
            Wait-PianinoGame 'Changes by keyboard' 119 1
            Wait-PianinoGame 'First cursor on overloaded input' 120 20
            Wait-PianinoGame 'Overloaded output' 121 20
            Save-PianinoFrame changes-peak Ready 1280 720
            $window.Tap(27)
            Wait-PianinoGame 'Leave comparison' 119 0
            Wait-PianinoGame 'Draft retained' 101 1
            $window.ClickSync(1100,94)
            Wait-PianinoGame 'Recalculate at suggested speed' 102 46
            $window.ClickSync(1020,32)
            Wait-PianinoGame 'New navigation index' 120 0
            Wait-PianinoGame 'No apply at slower tempo' 106 0
            $window.Tap(0x23)
            Wait-PianinoGame 'Last source after recalculation' 120 20
            Save-PianinoFrame changes-slower Ready 1280 720
            $window.ClickSync(434,669)
            Wait-PianinoGame 'Original at last note' 108 2
            $window.Tap(0x73)
            Wait-PianinoGame 'Stop by key' 107 0
            $window.ClickSync(510,669)
            Wait-PianinoGame 'Slower last note' 107 2
            Wait-PianinoGame 'Slower playback' 108 2
            Save-PianinoFrame audition-slower Ready 1280 720
            $window.Tap(27)
            $window.Tap(27)
            Wait-PianinoGame 'Draft cancelled' 100 0
            Wait-PianinoGame 'Exit silences audition' 107 0
        }
        Close-PianinoRun Ready
        if((Get-FileHash $inputFile).Hash -ne $inputHash){throw "T25 modified $part"}
    }
    Write-Host "M1_CHANGES_PASS $($evidence.majestic.checks.Count-$priorChecks) preparation checks, repeat links and grouped sources"
    # M1.20 / T05. Only a numeric fixture ID crosses the process boundary.
    # The child builds and consumes the Unicode HDROP in its own address space.
    Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class PianinoDropProbe {
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern IntPtr GetWindowLongPtrW(IntPtr w, int index);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern IntPtr SendMessageTimeoutW(
        IntPtr w, uint msg, IntPtr wp, IntPtr lp, uint flags, uint ms, out IntPtr result);
    public static int Send(Process child, int id) {
        IntPtr w = child.MainWindowHandle;
        uint pid;
        if (id < 1 || id > 8 || child.HasExited || w == IntPtr.Zero ||
            GetWindowThreadProcessId(w, out pid) == 0 || pid != child.Id)
            throw new InvalidOperationException("Expected an owned fixture window.");
        if ((GetWindowLongPtrW(w, -20).ToInt64() & 0x10) == 0)
            throw new InvalidOperationException("WS_EX_ACCEPTFILES is missing.");
        IntPtr result;
        if (SendMessageTimeoutW(w, 0x8157, new IntPtr(id), IntPtr.Zero, 0x23, 5000, out result) == IntPtr.Zero)
            throw new TimeoutException("No reply to the local WM_DROPFILES fixture.");
        return result.ToInt32();
    }
}
'@
    $dropDir = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Ноты и MIDI')).FullName
    [IO.File]::Copy((Join-Path $fixtureDir 't08-dense.mid'),(Join-Path $dropDir 'start.mid'))
    [IO.File]::Copy((Join-Path $fixtureDir 't08-majestic.mid'),(Join-Path $dropDir 'Этюд 🎵.mid'))
    [IO.File]::Copy((Join-Path $fixtureDir 't05-dusk.autoplay'),(Join-Path $dropDir 'Партия 3.2.autoplay'))
    [IO.File]::WriteAllBytes((Join-Path $dropDir 'Ошибка.mid'),[byte[]](77,84,104,100,0,0,0,6))
    $dropHashes = @{}
    foreach ($file in [IO.Directory]::GetFiles($dropDir)) {
        $dropHashes[$file] = (Get-FileHash -LiteralPath $file).Hash
    }
    $window = $null
    $child.Dispose()
    $child = $null
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci','--extended-keys',$Bank,(Join-Path $dropDir 'start.mid'))) {
        $info.ArgumentList.Add($item)
    }
    $info.Environment['PIANINO_DROP_DIR'] = $dropDir
    $info.Environment['PIANINO_PAUSE_LOCAL_LOAD'] = 'Этюд 🎵.mid'
    $child = [Diagnostics.Process]::Start($info)
    [void]$info.Environment.Remove('PIANINO_DROP_DIR')
    [void]$info.Environment.Remove('PIANINO_PAUSE_LOCAL_LOAD')
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'T05 local drop window'
    $window.SimulateFocus($true)
    $evidence['drops'] = [ordered]@{
        input='Child-owned HDROP through WM_DROPFILES'; physical_explorer=$false
        cases=[Collections.Generic.List[object]]::new()
    }
    function Test-PianinoDrop([string]$Step, [int]$Id, [int]$Accepted, [int]$Notes, [int]$Events) {
        $failures = $window.Practice(694,0)
        $actual = [PianinoDropProbe]::Send($child,$Id)
        # The reply accepts a request. Completion owns the final outcome.
        # Release the bounded worker fixture, then wait for its actual result.
        [void]$window.Practice(690,1)
        $deadline = $clock.ElapsedMilliseconds + 15000
        while ($window.Practice(691,0) -ne 0) {
            if ($clock.ElapsedMilliseconds -gt $deadline) { throw "Drop $Step did not finish" }
            Start-Sleep -Milliseconds 10
        }
        if ($window.Practice(694,0) -gt $failures) { $actual = 0 }
        $count = $window.Rehearsal(111)
        $sourceCount = $window.Practice(70,0)
        $messages = $window.Practice(46,0)
        $evidence.drops.cases.Add([ordered]@{
            step=$Step; fixture=$Id; result=$actual; chart_notes=$count; source_notes=$sourceCount; sheet_messages=$messages
        })
        if ($actual -ne $Accepted -or $count -ne $Notes -or $sourceCount -ne $Notes -or
            $messages -ne $Events -or $window.State() -ne 'Ready') {
            throw "Drop $Step received $actual, $count chart notes, $sourceCount source notes, $messages messages"
        }
    }
    Wait-PianinoGame 'Drop baseline' 111 21
    # Hold one real, small read after decoding. UI replies while this worker
    # cannot finish prove the load request does not wait on the UI thread.
    $installedBefore = $window.Practice(692,0)
    $cancelledBefore = $window.Practice(693,0)
    if ([PianinoDropProbe]::Send($child,1) -ne 1) { throw 'Held local read was not accepted' }
    $deadline = $clock.ElapsedMilliseconds + 5000
    while ($window.Practice(691,1) -ne 1) {
        if ($clock.ElapsedMilliseconds -gt $deadline) { throw 'Local reader did not reach fixture gate' }
        Start-Sleep -Milliseconds 10
    }
    $roundtrips = [Collections.Generic.List[double]]::new()
    foreach ($sample in 1..6) {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $notes = $window.Rehearsal(111)
        $active = $window.Practice(690,0)
        $watch.Stop()
        if ($notes -ne 21 -or $active -ne 1 -or $window.State() -ne 'Ready') {
            throw 'Held reader changed the current document or blocked its UI replies'
        }
        $roundtrips.Add($watch.Elapsed.TotalMilliseconds)
    }
    $window.Tap(27)
    $deadline = $clock.ElapsedMilliseconds + 5000
    while ($window.Practice(691,0) -ne 0) {
        if ($clock.ElapsedMilliseconds -gt $deadline) { throw 'Cancelled reader did not drain' }
        Start-Sleep -Milliseconds 10
    }
    if ($window.Practice(690,0) -ne 0 -or $window.Practice(692,0) -ne $installedBefore -or
        $window.Practice(693,0) -ne ($cancelledBefore+1) -or $window.Rehearsal(111) -ne 21) {
        throw 'Cancelled local read installed a late document'
    }
    $evidence.drops['loading'] = [ordered]@{
        bounded_real_read=$true; held_after_decode=$true; responsive_roundtrips_ms=$roundtrips.ToArray()
        cancelled_without_install=$true; current_notes_after_cancel=21
    }
    Test-PianinoDrop 'MIDI with spaces and Unicode' 1 1 $gameSourceInventory.notes -1
    if ($window.Practice(692,0) -ne ($installedBefore+1)) { throw 'Open after cancellation did not install once' }
    $evidence.drops.loading['opened_after_cancel']=$true
    Write-Host 'M1_LOCAL_LOAD_PASS responsive held reader; Esc cancelled; following open completed'
    $window.Tap(0x78)
    Wait-PianinoGame 'Drop preparation ready' 101 1
    Select-PianinoLegacyPreparation
    Test-PianinoDrop 'Busy preparation panel' 2 0 $gameSourceInventory.notes -1
    Wait-PianinoGame 'Drop kept preparation panel' 100 1
    Wait-PianinoGame 'Drop kept draft and source drums' 112 $gameSourceInventory.drums
    $window.Tap(27)
    Wait-PianinoGame 'Drop leave draft' 100 0
    Test-PianinoDrop 'Truncated MIDI' 3 0 $gameSourceInventory.notes -1
    Test-PianinoDrop 'Legacy sheet' 2 1 24 48
    Test-PianinoDrop 'Two files together' 4 0 24 48
    $window.Tap(0x45)
    Wait-PianinoEdit 'Drop original velocity' 33 62
    $window.Tap(13)
    $window.Tap(0x56)
    Wait-PianinoEdit 'Drop draft velocity' 33 63
    Test-PianinoDrop 'Edit in progress' 1 0 24 48
    Wait-PianinoEdit 'Drop kept editor' 30 2
    Wait-PianinoEdit 'Drop kept draft velocity' 33 63
    $window.Tap(13)
    Wait-PianinoEdit 'Drop one applied edit' 42 1
    $window.Tap(27)
    Wait-PianinoEdit 'Drop return to studio' 30 0
    Test-PianinoDrop 'Unsaved edit in studio' 1 0 24 48
    Wait-PianinoEdit 'Drop retained unsaved edit' 42 1
    Wait-PianinoEdit 'Drop retained edited velocity' 33 63
    $window.Tap(0x45)
    $window.Tap(0x5A)
    Wait-PianinoEdit 'Drop undo restores original' 42 0
    $window.Tap(27)
    Test-PianinoDrop 'Reopen MIDI after undo' 1 1 $gameSourceInventory.notes -1
    $window.Tap(0x71)
    Wait-PianinoState Playing 'T05 play replacement'
    $window.Tap(0x73)
    Wait-PianinoState Stopped 'T05 stop replacement'
    Close-PianinoRun Stopped
    if ([IO.Directory]::GetFiles($dropDir).Length -ne $dropHashes.Count) { throw 'Drop created extra files' }
    foreach ($file in $dropHashes.Keys) {
        if ((Get-FileHash -LiteralPath $file).Hash -ne $dropHashes[$file]) { throw 'Drop modified input' }
    }
    $evidence.drops['unchanged_inputs'] = $dropHashes.Count
    Write-Host "M1_DROP_PASS $($evidence.drops.cases.Count) drops, four inputs unchanged"
    # M1.21 / T25 / T32. Recreate the T25 two-track MIDI in the disposable
    # profile. Keep the second C4 out of the batch despite its identical onset.
    $rangeMidi = Join-Path $profileRoot 'Три из четырёх.mid'
    $rangeProject = [IO.Path]::ChangeExtension($rangeMidi, '.pianino')
    $rangeCopy = [IO.Path]::ChangeExtension($rangeMidi, '.original.mid')
    [IO.File]::WriteAllBytes($rangeMidi,$head + $chunk + $track1.Length + $track1 + $chunk + $track2.Length + $track2)
    $evidence['selection'] = [ordered]@{
        source_sha256=(Get-FileHash -LiteralPath $rangeMidi).Hash.ToLowerInvariant()
        sources=@(0,2,3)
        checks=[Collections.Generic.List[object]]::new()
    }
    if ($evidence.selection.source_sha256 -ne $evidence.editor.source_sha256) {
        throw 'T32 selection fixture differs from the two-track source.'
    }
    function Wait-PianinoSelection([string]$Step,[int]$Metric,[int]$Expected) {
        $deadline=$clock.ElapsedMilliseconds+3500
        do {
            $got=$window.Practice($Metric,0)
            if ($got -eq $Expected) {
                $evidence.selection.checks.Add([ordered]@{step=$Step;metric=$Metric;value=$got})
                return
            }
            Start-Sleep -Milliseconds 12
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        $size=$window.Client()
        Save-PianinoFrame selection-error $window.State() $size[0] $size[1]
        throw "T32 $Step. Metric $Metric expected $Expected, observed $got."
    }
    function Test-PianinoSelectionNotes([string]$Step,[int]$Delta) {
        $window.Tap(0x24)
        foreach ($i in 0..3) {
            if ($i -gt 0) { $window.Tap(0x27) }
            $shift=if ($i -eq 1) { 0 } else { $Delta }
            Wait-PianinoSelection "$Step cursor $i" 31 $i
            Wait-PianinoSelection "$Step velocity $i" 33 (@(88,92,72,75)[$i]+$shift)
            Wait-PianinoSelection "$Step length $i" 34 (120+$shift)
            Wait-PianinoSelection "$Step onset $i" 32 (@(510,510,960,1440)[$i]+$shift)
            Wait-PianinoSelection "$Step transpose $i" 40 $shift
        }
        $window.Tap(0x24)
    }
    $keyProfile='-,-,-'
    foreach ($rangePath in @($rangeMidi,$rangeProject)) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--keys',$keyProfile,$Bank,$rangePath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'T32 group selection without shortcuts'
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Wait-PianinoSelection 'No shortcuts assigned' 121 0
        if ($window.Practice(30,0) -eq 0) { Click-PianinoStudioNav 5 }
        Wait-PianinoSelection 'Source details' 30 1
        Wait-PianinoSelection 'No implicit selection' 60 -1
        if ($rangePath -eq $rangeProject) {
            Wait-PianinoSelection 'Project reopened with three edits' 42 3
            Test-PianinoSelectionNotes 'Reopened' 1
            Wait-PianinoSelection 'Mark survives restart' 80 1
            $window.ClickSync(610,671)
            $window.Tap(9)
            $window.Tap(13)
            Wait-PianinoSelection 'Mark panel via Tab' 78 1
            $window.ClickSync(1035,158)
            Wait-PianinoSelection 'Mark last slot after restart' 79 16
            Wait-PianinoSelection 'Mark stored three attacks' 81 3
            $window.ClickSync(1177,249)
            Wait-PianinoSelection 'Mark reload count' 60 3
            Wait-PianinoSelection 'Mark reload membership' 83 13
            Wait-PianinoSelection 'Mark first stable source' 31 0
            $window.ClickSync(827,86)
            $editedFrame=[int][math]::Floor((480*500000.0+31*666667)*44100/(480*1000000.0))-14700
            Wait-PianinoSelection 'Mark tracks edited origin' 44 $editedFrame
            $window.ClickSync(1054,86)
            Wait-PianinoSelection 'Mark stop after restart' 43 0
            $window.ClickSync(1120,294)
            Wait-PianinoSelection 'Mark confirm removal' 82 1
            Wait-PianinoSelection 'Mark not cleared yet' 81 3
            $window.ClickSync(1120,294)
            Wait-PianinoSelection 'Mark cleared' 80 0
            Wait-PianinoSelection 'Mark clear leaves checks' 83 13
            $window.Tap(27)
            $window.Tap(27)
            Wait-PianinoSelection 'Mark back to notes' 60 -1
            $window.ClickSync(230,671)
            Wait-PianinoSelection 'Mark undo removal' 80 1
            Wait-PianinoSelection 'Mark undo restores saved state' 37 1
            $window.ClickSync(984,598)
            Wait-PianinoSelection 'Reset project' 42 0
            Test-PianinoSelectionNotes 'Restored' 0
            $window.ClickSync(1160,598)
            $evidence.selection['copy_sha256']=(Get-FileHash -LiteralPath $rangeCopy).Hash.ToLowerInvariant()
            if ($evidence.selection.copy_sha256 -ne $evidence.selection.source_sha256) {
                throw 'T32 group edit lost original MIDI bytes.'
            }
            Close-PianinoRun Ready
            continue
        }
        $window.ClickSync(610,671)
        Wait-PianinoSelection 'First note selected' 60 1
        Wait-PianinoSelection 'First anchor' 62 0
        $window.Tap(27)
        Wait-PianinoSelection 'Esc returns to details' 60 -1
        Wait-PianinoSelection 'Esc keeps source panel' 30 1
        $window.ClickSync(610,671)
        Set-PianinoClientSize 880 520
        $window.ClickSync(765,312)
        Wait-PianinoSelection 'Clear all' 60 0
        $window.Tap(13)
        Wait-PianinoSelection 'Empty selection rejected' 63 1
        Wait-PianinoSelection 'No batch for empty selection' 61 0
        Wait-PianinoSelection 'No implicit edit after rejection' 42 0
        $window.ClickSync(650,268)
        Wait-PianinoSelection 'Track one contains C4 and E4' 60 2
        Wait-PianinoSelection 'Selection clears the empty-set warning' 63 0
        $window.ClickSync(650,312)
        Wait-PianinoSelection 'Uncheck current source' 60 1
        $window.ClickSync(650,312)
        Wait-PianinoSelection 'Recheck current source' 60 2
        $window.ClickSync(200,202)
        $window.ClickSync(650,268)
        Wait-PianinoSelection 'Track two adds C4 and G4' 60 4
        $window.ClickSync(765,312)
        $window.ClickSync(765,268)
        Wait-PianinoSelection 'All four sources' 60 4
        $window.ClickSync(765,312)
        $window.ClickSync(200,158)
        $window.ClickSync(650,224)
        Wait-PianinoSelection 'Set start' 62 0
        $window.ClickSync(200,290)
        Wait-PianinoSelection 'Move to last note' 31 3
        $window.ClickSync(765,224)
        Wait-PianinoSelection 'Range includes both endpoints' 60 4
        $window.ClickSync(62,202)
        Wait-PianinoSelection 'Remove second C4 only' 60 3
        $window.ClickSync(200,158)
        Wait-PianinoSelection 'Move without losing checks' 60 3
        Wait-PianinoSelection 'Cursor on first C4' 31 0
        Save-PianinoFrame selection-compact Ready 880 520
        Set-PianinoClientSize 1280 720
        Save-PianinoFrame selection Ready 1280 720
        $window.ClickSync(1172,86)
        Wait-PianinoSelection 'Mark panel by mouse' 78 1
        Wait-PianinoSelection 'Mark initial slot' 79 1
        $window.ClickSync(1035,158)
        Wait-PianinoSelection 'Mark previous wraps to last slot' 79 16
        $window.ClickSync(1062,249)
        Wait-PianinoSelection 'Mark save three attacks' 81 3
        Wait-PianinoSelection 'Mark save leaves notes intact' 42 0
        Save-PianinoFrame bookmarks Ready 1280 720
        Set-PianinoClientSize 880 520
        Save-PianinoFrame bookmarks-compact Ready 880 520
        $window.ClickSync(62,290)
        Wait-PianinoSelection 'Mark remove fourth note' 60 2
        $window.ClickSync(662,249)
        Wait-PianinoSelection 'Mark confirm overwrite' 82 1
        Wait-PianinoSelection 'Mark preserved until confirmed' 81 3
        $window.ClickSync(777,249)
        Wait-PianinoSelection 'Mark cancel overwrite by loading' 82 0
        Wait-PianinoSelection 'Mark exact sources including unison gap' 83 13
        $window.ClickSync(427,86)
        $markFrame=[int][math]::Floor((480*500000.0+30*666667)*44100/(480*1000000.0))-14700
        Wait-PianinoSelection 'Mark audition' 43 5
        Wait-PianinoSelection 'Mark follows tempo change' 44 $markFrame
        Wait-PianinoSelection 'Mark playing' 58 2
        $window.ClickSync(552,86)
        Wait-PianinoSelection 'Mark pause' 58 3
        $window.ClickSync(552,86)
        Wait-PianinoSelection 'Mark resume' 58 2
        $window.ClickSync(654,86)
        Wait-PianinoSelection 'Mark stop' 43 0
        $window.Tap(27)
        Wait-PianinoSelection 'Mark return to selection' 78 0
        Wait-PianinoSelection 'Mark keeps checks' 83 13
        $window.Tap(13)
        Wait-PianinoSelection 'Open relative controls' 61 1
        $window.ClickSync(405,257)
        $window.Tap(27)
        Wait-PianinoSelection 'Cancel pending edit' 61 0
        Wait-PianinoSelection 'Keep three checks' 60 3
        Wait-PianinoSelection 'Cancel keeps source unchanged' 42 0
        $window.Tap(0x23)
        Wait-PianinoSelection 'Start the draft from G4' 31 3
        $window.Tap(13)
        Wait-PianinoSelection 'Reopen batch' 61 1
        # One step each in velocity, duration, onset and semitone offset.
        $window.ClickSync(405,257)
        $window.ClickSync(815,257)
        $window.ClickSync(405,306)
        $window.ClickSync(815,306)
        Wait-PianinoSelection 'Draft is not applied' 42 0
        Save-PianinoFrame batch-compact Ready 880 520
        Set-PianinoClientSize 1280 720
        Save-PianinoFrame batch Ready 1280 720
        $firstFrame=[int][math]::Floor((480*500000.0+30*666667)*44100/(480*1000000.0))-14700
        foreach ($preview in 1,2) {
            $playX=if ($preview -eq 1) { 995 } else { 1150 }
            $window.ClickSync($playX,110)
            Wait-PianinoSelection "Batch side $preview" 43 $preview
            Wait-PianinoSelection "Batch origin $preview" 44 $firstFrame
            Wait-PianinoSelection "Playing $preview" 58 2
            $window.ClickSync(843,110)
            Wait-PianinoSelection "Pause $preview" 58 3
            $window.ClickSync(843,110)
            Wait-PianinoSelection "Resume $preview" 58 2
            $window.ClickSync($playX,110)
            Wait-PianinoSelection "Stop $preview" 43 0
            Wait-PianinoSelection "Audition keeps draft $preview" 61 1
            Wait-PianinoSelection "Audition leaves no edits $preview" 42 0
        }
        $window.ClickSync(1150,671)
        Wait-PianinoSelection 'Apply three edits' 42 3
        Wait-PianinoSelection 'Return to first checked source' 31 0
        Wait-PianinoSelection 'Clear selection after apply' 60 -1
        Test-PianinoSelectionNotes 'Applied' 1
        $window.ClickSync(230,671)
        Wait-PianinoSelection 'Single undo restores all three' 42 0
        Test-PianinoSelectionNotes 'Undone' 0
        $window.ClickSync(333,671)
        Wait-PianinoSelection 'Single redo reapplies all three' 42 3
        Test-PianinoSelectionNotes 'Redone' 1
        $window.ClickSync(461,671)
        Wait-PianinoSelection 'Saved group edit' 37 1
        $evidence.selection['project_sha256']=(Get-FileHash -LiteralPath $rangeProject).Hash.ToLowerInvariant()
        Close-PianinoRun Ready
        if ((Get-FileHash -LiteralPath $rangeMidi).Hash -ne $evidence.selection.source_sha256) {
            throw 'T32 group edit changed input MIDI.'
        }
        # Only the disposable copy is removed. Reopen the self-contained project.
        Remove-Item -LiteralPath $rangeMidi
    }
    Write-Host "M1_SELECTION_PASS $($evidence.selection.checks.Count) checks, partial unison, A/B, undo, redo and reopen"
    # M1.22 / T08. The same 1 / Shift+1 pairs as assist/tests/execution.rs,
    # opened by the desktop app with the actual Virtual Piano layout.
    $keyProfile='F2,F3,F4'
    $priorGame=$evidence.majestic.checks.Count
    $evidence['tempo_search']=[Collections.Generic.List[object]]::new()
    foreach ($probe in @(
        @{a=164; b=267; jitter=6; nominal=62; speed=62; worst=89884}
        @{a=81; b=120; jitter=7; nominal=11; speed=11; worst=89037}
        @{a=479409; b=479441; jitter=6; nominal=17; speed=16; worst=89650}
        @{a=166; b=183; jitter=7; nominal=2; speed=100; worst=238000}
    )) {
        $testName="tempo-$($probe.nominal)"
        $tempoInput=Join-Path $profileRoot "$testName.autoplay"
        $tempoCopy=Join-Path $profileRoot "$testName.majestic.mid"
        $tempoText=@"
Version: 3.2
{"Format":"3.2","Notes":"[1!][1!]","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{"StartMs":$($probe.a),"DurationMs":3,"MidiNoteNumber":36,"Velocity":80,"Character":"1"},
{"StartMs":$($probe.a),"DurationMs":9,"MidiNoteNumber":37,"Velocity":80,"Character":"!"},
{"StartMs":$($probe.b),"DurationMs":4,"MidiNoteNumber":36,"Velocity":80,"Character":"1"},
{"StartMs":$($probe.b),"DurationMs":6,"MidiNoteNumber":37,"Velocity":80,"Character":"!"}],
"MidiEvents":[],"DurationMs":500000,"TimingReferenceNormalMs":200,
"ExecutionProfile":{"Id":"reference","Name":"Test","MinimumHoldMs":51,"MinimumKeyGapMs":20,"MinimumModifierLeadMs":10,"MaximumChordKeys":1,"MinimumBurstGapMs":15,"MeasuredTimerP99Ms":$($probe.jitter),"MeasuredTimerMaxMs":42}}
"@
        [IO.File]::WriteAllText($tempoInput,$tempoText.Replace("`r`n","`n"),[Text.UTF8Encoding]::new($false))
        $inputHash=(Get-FileHash -LiteralPath $tempoInput).Hash
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--extended-keys','--layout','virtual',$Bank,$tempoInput)) {
            $info.ArgumentList.Add($item)
        }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "T08 $testName"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Click-PianinoStudioNav 1
        Wait-PianinoGame "$testName Virtual Piano" 127 1
        Wait-PianinoGame "$testName four source notes" 111 4
        Wait-PianinoGame "$testName no opt-in" 114 0
        Wait-PianinoGame "$testName full speed" 102 100
        Wait-PianinoGame "$testName document profile" 116 51
        Wait-PianinoGame "$testName blocked" 104 0
        # A blocked draft has no Save button. Also try the assigned shortcut.
        $window.Tap(0x53)
        if ($window.Rehearsal(109) -ne 1 -or $window.Rehearsal(105) -ne 0 -or
            $window.Rehearsal(110) -ne 0 -or (Test-Path -LiteralPath $tempoCopy)) {
            throw "T08 $testName accepted an unplayable draft at full speed."
        }
        $window.ClickSync(1110,99)
        Wait-PianinoGame "$testName allow slower" 114 1
        Wait-PianinoGame "$testName recalculated" 101 1
        Wait-PianinoGame "$testName verified speed" 102 $probe.speed
        Wait-PianinoGame "$testName worst delay in microseconds" 118 $probe.worst
        Wait-PianinoGame "$testName no automatic application" 106 0
        $result=[ordered]@{
            source_sha256=$inputHash.ToLowerInvariant(); nominal=$probe.nominal
            speed=$window.Rehearsal(102); playable=($window.Rehearsal(104) -eq 1)
        }
        if ($probe.nominal -eq 2) {
            Wait-PianinoGame "$testName unrepresentable MIDI tempo" 104 0
            $window.Tap(13)
            if ($window.Rehearsal(109) -ne 1 -or $window.Rehearsal(106) -ne 0 -or
                $window.Rehearsal(105) -ne 0 -or (Test-Path -LiteralPath $tempoCopy)) {
                throw 'T08 accepted a tempo outside the MIDI range.'
            }
        } else {
            Wait-PianinoGame "$testName playable" 104 1
            Wait-PianinoGame "$testName dispatch verified" 117 1
            if ($probe.speed -eq 62) { Save-PianinoFrame game-tempo-62 Ready 1280 720 }
            $window.ClickSync(940,675)
            Wait-PianinoGame "$testName save prompt" 105 83
            if (Test-Path -LiteralPath $tempoCopy) { throw "T08 $testName saved before confirmation." }
            $window.Tap(13)
            Wait-PianinoGame "$testName separate MIDI" 110 1
            # These four-note SMFs have a short provenance event, then a
            # zero-delta Set Tempo. Verify the 24-bit value on disk.
            $smf=[IO.File]::ReadAllBytes($tempoCopy)
            $at=22
            if ([BitConverter]::ToString($smf,$at,3) -eq '00-FF-7F' -and $smf[$at+3] -lt 128) {
                $at+=4+$smf[$at+3]
            }
            if ([BitConverter]::ToString($smf,$at,4) -ne '00-FF-51-03') {
                throw "T08 $testName lacks a Set Tempo event."
            }
            $quarter=65536*$smf[$at+4]+256*$smf[$at+5]+$smf[$at+6]
            if ($quarter -ne [math]::Round(50000000.0/$probe.speed)) {
                throw "T08 $testName saved the wrong tempo, $quarter us per quarter."
            }
            $result['us_per_quarter']=$quarter
            $result['copy_sha256']=(Get-FileHash -LiteralPath $tempoCopy).Hash.ToLowerInvariant()
            Wait-PianinoGame "$testName saving keeps source active" 106 0
            if ($probe.speed -eq 62) {
                $window.Tap(13)
                Wait-PianinoGame "$testName application prompt" 105 13
                Wait-PianinoGame "$testName awaiting explicit consent" 106 0
                $window.Tap(13)
                Wait-PianinoGame "$testName confirmed" 106 1
                Wait-PianinoGame "$testName retained all notes" 111 4
            }
        }
        if ($window.Rehearsal(100) -eq 1) { $window.Tap(27) }
        Close-PianinoRun Ready
        if ((Get-FileHash -LiteralPath $tempoInput).Hash -ne $inputHash) { throw "T08 $testName modified input." }
        $evidence.tempo_search.Add($result)
    }
    Write-Host "M1_TEMPO_PASS $($evidence.majestic.checks.Count-$priorGame) checks, 62%, 11%, 17% to 16%, blocked 2%"
    # M1.23 / T08. A hand edit can make a phrase look exactly like the
    # 3.17.8 split algorithm. It still belongs to the musician after export.
    $handSource=Join-Path $profileRoot 't08-hand.autoplay'
    $handCopy=[IO.Path]::ChangeExtension($handSource,'edited.autoplay')
    $legacyText=[IO.File]::ReadAllText((Join-Path $fixtureDir 't08-unmarked.autoplay'))
    $startNotes=$legacyText.IndexOf('"TimedNotes"')
    $endNotes=$legacyText.IndexOf('"MidiEvents"')
    $velocities=[regex]::Matches($legacyText.Substring($startNotes,$endNotes-$startNotes),'"Velocity": 81')
    if ($velocities.Count -ne 6) { throw 'T08 expected six original C4 notes.' }
    $fourth=$startNotes+$velocities[3].Index
    $handText=$legacyText.Remove($fourth,$velocities[3].Length).Insert($fourth,'"Velocity": 82')
    [IO.File]::WriteAllText($handSource,$handText,[Text.UTF8Encoding]::new($false))
    $handHash=(Get-FileHash -LiteralPath $handSource).Hash
    $keyProfile='-,-,-'
    foreach ($handPath in @($handSource,$handCopy)) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--keys',$keyProfile,$Bank,$handPath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "T08 $([IO.Path]::GetFileName($handPath))"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Wait-Archive 'Manual phrase without shortcuts' 121 0
        Click-PianinoStudioNav 5
        Wait-Archive 'Open manual phrase' 30 1
        Wait-Archive 'Both original MIDI events' 46 2
        $window.ClickSync(150,357)
        Wait-Archive 'Fourth manual note' 31 3
        if ($handPath -eq $handSource) {
            Wait-Archive 'Different velocity in the input' 33 82
            $window.ClickSync(1150,671)
            Wait-Archive 'Edit fourth note' 30 2
            $window.ClickSync(560,348)
            Wait-Archive 'Match velocity of adjacent notes' 33 81
            $window.ClickSync(1150,671)
            Wait-Archive 'Apply just one edit' 42 1
            $window.ClickSync(812,598)
            Wait-Archive 'Export completed' 63 0
            $copyHash=(Get-FileHash -LiteralPath $handCopy).Hash
            $textCopy=[IO.File]::ReadAllText($handCopy)
            $docCopy=ConvertFrom-Json -InputObject $textCopy.Substring($textCopy.IndexOf('{'))
            if ($docCopy.TimedNotes.Count -ne 6 -or $docCopy.MajesticSustain.Spans.Count -ne 0 -or
                ($docCopy.MidiEvents.Data2 -join ',') -ne '81,0') {
                throw 'T08 expected six manual attacks and the original MIDI note pair.'
            }
            foreach ($i in 0..5) {
                $attack=$docCopy.TimedNotes[$i]
                if ($attack.Velocity -ne 81 -or $attack.MidiNoteNumber -ne 60 -or
                    $attack.StartMs -ne 1000*$i -or $attack.DurationMs -ne 1000) {
                    throw "T08 changed manual attack $i."
                }
            }
        } else {
            Wait-Archive 'Fourth velocity after restart' 33 81
            $window.ClickSync(95,671)
            Wait-Archive 'Back to the studio' 30 0
            Click-PianinoStudioNav 1
            Wait-PianinoGame 'Manual phrase after export' 101 1
            Wait-PianinoGame 'No reclaimed manual notes' 113 0
            Wait-PianinoGame 'No new repetitions' 103 0
            Wait-PianinoGame 'Ready at the original speed' 102 100
            Wait-PianinoGame 'Manual phrase playable' 104 1
            Save-PianinoFrame game-manual-six Ready 1280 720
            $window.ClickSync(1150,675)
            Wait-PianinoGame 'Apply prepared phrase' 106 1
            Wait-PianinoGame 'Six manual attacks still present' 111 6
        }
        Close-PianinoRun Ready
    }
    if ((Get-FileHash -LiteralPath $handSource).Hash -ne $handHash -or
        (Get-FileHash -LiteralPath $handCopy).Hash -ne $copyHash) { throw 'T08 overwrote a manual document.' }
    $archive.outputs['manual_input']=$handHash
    $archive.outputs['manual_copy']=$copyHash
    Write-Host 'M1_MANUAL_EXPORT_PASS 6 hand-played C4 notes after edit, export, restart and preparation'
    # M1.24. The two-track unison and a 3.2 sheet with three distinct
    # sources. Each project must be usable without its original file.
    $mixMidi=Join-Path $profileRoot 'Две дорожки.mid'
    $mixSheet=Join-Path $profileRoot 'Дорожки 3.2.autoplay'
    $mixProject=[IO.Path]::ChangeExtension($mixMidi,'pianino')
    $mixLegacy=[IO.Path]::ChangeExtension($mixSheet,'pianino')
    [IO.File]::WriteAllBytes($mixMidi,$head + $chunk + $track1.Length + $track1 + $chunk + $track2.Length + $track2)
    [IO.File]::Copy((Join-Path $fixtureDir 't05-streams.autoplay'),$mixSheet)
    $evidence['tracks']=[ordered]@{
        midi_sha256=(Get-FileHash -LiteralPath $mixMidi).Hash.ToLowerInvariant()
        sheet_sha256=(Get-FileHash -LiteralPath $mixSheet).Hash.ToLowerInvariant()
        checks=[Collections.Generic.List[object]]::new()
    }
    if ($evidence.tracks.midi_sha256 -ne $evidence.editor.source_sha256 -or
        $evidence.tracks.sheet_sha256 -ne $archive.outputs['t05-streams']) {
        throw 'Track inputs differ from the earlier unison or archive fixture.'
    }
    function Wait-PianinoTrack([string]$Step,[int]$Metric,[int]$Expected) {
        $deadline=$clock.ElapsedMilliseconds+3500
        do {
            $got=$window.Practice($Metric,0)
            if ($got -eq $Expected) {
                $evidence.tracks.checks.Add([ordered]@{step=$Step;metric=$Metric;value=$got})
                return
            }
            Start-Sleep -Milliseconds 12
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        $size=$window.Client()
        Save-PianinoFrame tracks-error $window.State() $size[0] $size[1]
        throw "Tracks $Step. Metric $Metric expected $Expected, observed $got."
    }
    function Test-PianinoScore([string]$Step,[int]$Count,[int]$Pitch,[int]$Velocity) {
        Wait-PianinoTrack "$Step count" 70 $Count
        Wait-PianinoTrack "$Step first pitch" 71 $Pitch
        Wait-PianinoTrack "$Step first velocity" 72 $Velocity
    }
    function Open-PianinoTracks {
        $window.ClickSync(500,110)
        Wait-PianinoTrack 'Open from source details' 64 1
    }
    function Apply-PianinoTracks {
        $window.Tap(13)
        Wait-PianinoTrack 'Leave mixer' 64 0
        Wait-PianinoTrack 'Return to details' 30 1
        Wait-PianinoTrack 'Successful application' 63 0
    }
    $keyProfile='-,-,-'
    foreach ($mixPath in @($mixMidi,$mixProject,$mixSheet,$mixLegacy)) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--keys',$keyProfile,$Bank,$mixPath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Tracks $([IO.Path]::GetFileName($mixPath))"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Wait-PianinoTrack 'Empty shortcut profile' 121 0
        if ($window.Practice(30,0) -eq 0) { Click-PianinoStudioNav 5 }
        Wait-PianinoTrack 'Source details' 30 1
        if ($mixPath -eq $mixMidi) {
            Test-PianinoScore 'Full MIDI' 4 60 88
            Open-PianinoTracks
            Wait-PianinoTrack 'Full arrangement' 65 2
            Wait-PianinoTrack 'First track' 66 0
            Wait-PianinoTrack 'No initial octave shift' 67 0
            Wait-PianinoTrack 'All voices' 68 0
            Wait-PianinoTrack 'No saved presets' 69 0
            Save-PianinoFrame tracks-before Ready 1280 720
            Set-PianinoClientSize 880 520
            Save-PianinoFrame tracks-before-compact Ready 880 520
            Set-PianinoClientSize 1280 720
            $window.ClickSync(63,228)
            $window.ClickSync(63,276)
            Wait-PianinoTrack 'Both tracks unchecked' 65 0
            $window.Tap(13)
            Wait-PianinoTrack 'Reject silent mix' 63 1
            Wait-PianinoTrack 'Keep draft on error' 64 1
            $window.ClickSync(260,143)
            Wait-PianinoTrack 'Melody and bass' 65 2
            $window.ClickSync(63,228)
            Wait-PianinoTrack 'Solo second track' 65 1
            $window.Tap(27)
            Wait-PianinoTrack 'Discard draft' 64 0
            Wait-PianinoTrack 'No committed mix' 74 0
            Test-PianinoScore 'Cancel restores full MIDI' 4 60 88
            Open-PianinoTracks
            Wait-PianinoTrack 'Cancel kept both tracks' 65 2
            $window.ClickSync(180,276)
            Wait-PianinoTrack 'Move to second track' 66 1
            $window.ClickSync(788,276)
            Wait-PianinoTrack 'Lower one octave' 67 -1
            $window.ClickSync(898,276)
            Wait-PianinoTrack 'Compensate octave shift' 67 0
            $window.ClickSync(898,276)
            Wait-PianinoTrack 'Raise second track' 67 1
            $window.ClickSync(420,143)
            Wait-PianinoTrack 'Highest simultaneous voice' 68 1
            Wait-PianinoTrack 'Light mode keeps both tracks' 65 2
            Save-PianinoFrame tracks Ready 1280 720
            Set-PianinoClientSize 880 520
            Save-PianinoFrame tracks-compact Ready 880 520
            foreach ($side in 1,2) {
                $x=if ($side -eq 1) { 430 } else { 565 }
                $window.ClickSync($x,93)
                Wait-PianinoTrack "Audition $side" 43 $side
                Wait-PianinoTrack "Common anchor $side" 75 0
                Wait-PianinoTrack "Playback starts at anchor $side" 44 0
                Wait-PianinoTrack "Playing $side" 58 2
                $window.ClickSync(693,93)
                Wait-PianinoTrack "Pause $side" 58 3
                $window.ClickSync(693,93)
                Wait-PianinoTrack "Resume $side" 58 2
                $window.ClickSync(801,93)
                Wait-PianinoTrack "Stop $side" 43 0
                Wait-PianinoTrack "Retain draft $side" 64 1
            }
            Test-PianinoScore 'Audition leaves project untouched' 4 60 88
            Apply-PianinoTracks
            Wait-PianinoTrack 'Active arrangement' 74 1
            Test-PianinoScore 'C5 wins over C4 in light mode' 3 72 92
            Set-PianinoClientSize 1280 720
            Open-PianinoTracks
            $window.ClickSync(420,143)
            Wait-PianinoTrack 'Restore all voices' 68 0
            $window.ClickSync(63,228)
            Wait-PianinoTrack 'Keep only the raised track' 65 1
            Wait-PianinoTrack 'First preset slot' 73 1
            $window.ClickSync(1204,260)
            Wait-PianinoTrack 'Next preset slot' 73 2
            $window.ClickSync(1045,310)
            Wait-PianinoTrack 'Store second track in slot two' 69 1
            Apply-PianinoTracks
            Test-PianinoScore 'Solo' 2 72 92
            $window.ClickSync(230,671)
            Test-PianinoScore 'Undo solo' 3 72 92
            $window.ClickSync(333,671)
            Test-PianinoScore 'Redo solo' 2 72 92
        } elseif ($mixPath -eq $mixProject) {
            Wait-PianinoTrack 'Reopen active mix' 74 1
            Test-PianinoScore 'Persisted solo' 2 72 92
            Open-PianinoTracks
            Wait-PianinoTrack 'Preset count after restart' 69 1
            $window.ClickSync(90,143)
            Wait-PianinoTrack 'All tracks before recall' 65 2
            $window.ClickSync(180,276)
            Wait-PianinoTrack 'Select second row after restart' 66 1
            $window.ClickSync(1204,260)
            Wait-PianinoTrack 'Pick saved slot' 73 2
            $window.ClickSync(1165,310)
            Wait-PianinoTrack 'Reload solo' 65 1
            $window.ClickSync(180,276)
            Wait-PianinoTrack 'Reload octave' 67 1
            Wait-PianinoTrack 'Reload full voicing' 68 0
            $window.Tap(27)
            Wait-PianinoTrack 'Cancel recall' 64 0
            Test-PianinoScore 'Saved MIDI remains active' 2 72 92
            # Last note is a single attack, so Tab navigates actions.
            $window.Tap(0x23)
            Wait-PianinoTrack 'Last source' 31 3
            $window.Tap(9)
            $window.Tap(9)
            $window.Tap(13)
            Wait-PianinoTrack 'Keyboard opens tracks' 64 1
            $window.Tap(32)
            Wait-PianinoTrack 'Space enables first track' 65 2
            $window.Tap(0x28)
            $window.Tap(0x25)
            Wait-PianinoTrack 'Arrow restores second octave' 67 0
            $window.Tap(27)
            Wait-PianinoTrack 'Keyboard cancel keeps source' 31 3
            Test-PianinoScore 'Cancel keyboard mix' 2 72 92
        } elseif ($mixPath -eq $mixSheet) {
            Test-PianinoScore 'Keyboard before editing' 24 49 62
            $window.ClickSync(1150,671)
            Wait-PianinoTrack 'Open keyboard edit' 30 2
            $window.ClickSync(606,348)
            Wait-PianinoTrack 'Raise keyboard velocity' 33 63
            $window.ClickSync(1150,671)
            Test-PianinoScore 'Edited keyboard' 24 49 63
            Open-PianinoTracks
            Wait-PianinoTrack 'Default archive is MidiEvents' 77 1
            Wait-PianinoTrack 'One event track' 65 1
            Apply-PianinoTracks
            Wait-PianinoTrack 'Use MidiEvents' 76 1
            Test-PianinoScore 'Upper voice only' 18 68 64
        } else {
            Wait-PianinoTrack 'Reopened MidiEvents layer' 76 1
            Test-PianinoScore 'Reopened upper voice' 18 68 64
            Open-PianinoTracks
            $window.ClickSync(1194,198)
            Wait-PianinoTrack 'Select MusicWorkspace.SourceData' 77 2
            Save-PianinoFrame tracks-archive Ready 1280 720
            # M1.27. Named presets and bookmarks belong only to the source clock.
            $window.ClickSync(700,93)
            Wait-PianinoTrack 'Workspace open from archived stream' 84 1
            Wait-PianinoTrack 'Workspace current tracks' 85 0
            $window.ClickSync(1204,249)
            Wait-PianinoTrack 'Workspace choose named preset' 85 1
            Wait-PianinoTrack 'Workspace browsing does not edit' 67 0
            $window.ClickSync(1100,291)
            Wait-PianinoTrack 'Workspace preset lowers one octave' 67 -1
            $window.ClickSync(1100,291)
            Wait-PianinoTrack 'Workspace octave does not stack' 67 -1
            Wait-PianinoTrack 'Workspace leaves personal slots alone' 69 0
            $window.ClickSync(1204,337)
            Wait-PianinoTrack 'Workspace saved position' 75 22055
            $window.ClickSync(1204,337)
            Wait-PianinoTrack 'Workspace saved segment' 86 2
            Wait-PianinoTrack 'Workspace segment end' 87 176400
            Save-PianinoFrame workspace-range Ready 1280 720
            Set-PianinoClientSize 880 520
            Save-PianinoFrame workspace-range-compact Ready 880 520
            foreach($side in 1,2){
                $x=if ($side -eq 1) {430} else {565}
                $window.ClickSync($x,93)
                Wait-PianinoTrack "Workspace audition $side" 43 $side
                Wait-PianinoTrack "Workspace bounded origin $side" 44 22055
                Wait-PianinoTrack "Workspace bounded end $side" 88 176400
                Wait-PianinoTrack "Workspace playing $side" 58 2
                $window.ClickSync(801,93)
                Wait-PianinoTrack "Workspace stop $side" 43 0
            }
            $window.ClickSync(804,337)
            Wait-PianinoTrack 'Workspace named marker' 86 3
            Wait-PianinoTrack 'Workspace marker replaces range' 87 -1
            Wait-PianinoTrack 'Workspace marker precision' 75 22055
            Save-PianinoFrame workspace-marker Ready 880 520
            $window.Tap(27)
            Wait-PianinoTrack 'Workspace back to personal slots' 84 0
            Wait-PianinoTrack 'Workspace draft still present' 67 -1
            $window.Tap(27)
            Wait-PianinoTrack 'Workspace cancel draft' 64 0
            Wait-PianinoTrack 'Workspace cancel keeps MidiEvents layer' 76 1
            Wait-PianinoTrack 'Workspace cancel keeps saved status' 37 1
            Set-PianinoClientSize 1280 720
            Open-PianinoTracks
            $window.ClickSync(1194,198)
            Wait-PianinoTrack 'Workspace original after cancel' 67 0
            Apply-PianinoTracks
            Wait-PianinoTrack 'Use original archived performance' 76 2
            Test-PianinoScore 'Archive still has both hands' 24 49 62
            Open-PianinoTracks
            $window.ClickSync(1000,198)
            Wait-PianinoTrack 'Select keyboard' 77 0
            Apply-PianinoTracks
            Wait-PianinoTrack 'Back to edited keyboard' 76 0
            Test-PianinoScore 'Keyboard edits survive source changes' 24 49 63
            $window.ClickSync(230,671)
            Wait-PianinoTrack 'Undo keyboard restores archived MIDI' 76 2
            $window.ClickSync(230,671)
            Wait-PianinoTrack 'Undo archive restores MidiEvents' 76 1
            Wait-PianinoTrack 'Undo to saved revision' 37 1
            $window.ClickSync(333,671)
            $window.ClickSync(333,671)
            Test-PianinoScore 'Redo to keyboard' 24 49 63
        }
        $oldSheet=$mixPath -eq $mixSheet -or $mixPath -eq $mixLegacy
        $digest=if ($oldSheet) { $evidence.tracks.sheet_sha256 } else { $evidence.tracks.midi_sha256 }
        if ($mixPath -eq $mixMidi -or $mixPath -eq $mixSheet) {
            $window.ClickSync(461,671)
            Wait-PianinoTrack 'Save mix to project' 37 1
            Close-PianinoRun Ready
            if ((Get-FileHash -LiteralPath $mixPath).Hash -ne $digest) { throw 'Mixer modified an input.' }
            # Remove only this run's disposable source, before opening the project.
            Remove-Item -LiteralPath $mixPath
        } else {
            $window.ClickSync(1160,598)
            $ext=if ($oldSheet) { 'original.autoplay' } else { 'original.mid' }
            $original=[IO.Path]::ChangeExtension($mixPath,$ext)
            if ((Get-FileHash -LiteralPath $original).Hash -ne $digest) { throw 'Mixer lost original file bytes.' }
            Close-PianinoRun Ready
        }
    }
    Write-Host "M1_TRACKS_PASS $($evidence.tracks.checks.Count) checks, two tracks, presets, audition and three 3.2 sources"
    # Majestic without a beat map. Verify real source and saved MIDI independently.
    $tailFile=Join-Path $profileRoot "Long.autoplay"
    $tailCopy=Join-Path $profileRoot "Long.majestic.mid"
    $tailNext=Join-Path $profileRoot "Long.majestic.majestic.mid"
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$tailFile)
    $tailBefore=$evidence.majestic.checks.Count
    foreach($inputPath in @($tailFile,$tailCopy)){
        $window=$null
        $child.Dispose()
        $child=$null
        $inputHash=(Get-FileHash -LiteralPath $inputPath).Hash
        $info.ArgumentList.Clear()
        foreach ($item in @('--ci','--extended-keys',$Bank,$inputPath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Tail load'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Send-PianinoKey 0x78
        Wait-PianinoGame 'Tail ready' 101 1
        Select-PianinoLegacyPreparation
        if ($inputPath -eq $tailFile){
            Wait-PianinoGame 'Tail original two attacks' 111 2
            Wait-PianinoGame 'Tail default matches 3179' 128 0
            Wait-PianinoGame 'Tail no invented beats' 103 0
            Save-PianinoFrame tails-before Ready 880 520
            $window.ClickSync(248,99)
        } else {
            Wait-PianinoGame 'Tail restored existing pair' 113 2
            Wait-PianinoGame 'Tail exact four attacks' 111 4
        }
        Wait-PianinoGame 'Tail extra taps enabled' 128 1
        Wait-PianinoGame 'Tail two re-attacks' 103 2
        Wait-PianinoGame 'Tail still 100 percent' 102 100
        Wait-PianinoGame 'Tail no changes applied yet' 106 0
        if ($inputPath -eq $tailFile){
            Save-PianinoFrame tails-after Ready 880 520
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame tails-wide Ready 1280 720
        }
        Send-PianinoKey 0x53
        Wait-PianinoGame 'Tail confirm copy' 105 83
        Send-PianinoKey 13
        Wait-PianinoGame 'Tail saved' 110 1
        if ($inputPath -eq $tailCopy){
            if((Get-FileHash -LiteralPath $tailNext).Hash -ne $inputHash){throw 'Tail duplicates after second export'}
            foreach($k in @(9,9,9,13)){ $window.Tap($k) }
            Wait-PianinoGame 'Tail classic via keyboard' 128 0
            Wait-PianinoGame 'Tail classic restored' 103 0
        }
        Send-PianinoKey 13
        Wait-PianinoGame 'Tail applied' 106 1
        $expected=if($inputPath -eq $tailCopy){2}else{4}
        Wait-PianinoGame 'Tail expected number of notes' 111 $expected
        Close-PianinoRun Ready
        if ((Get-FileHash -LiteralPath $inputPath).Hash -ne $inputHash){throw 'Tail source changed'}
    }
    $evidence.majestic['tail_sha256']=(Get-FileHash -LiteralPath $tailNext).Hash.ToLowerInvariant()
    Write-Host "M1_TAILS_PASS $($evidence.majestic.checks.Count-$tailBefore) checks"
    # T07. Real WM_CHAR input, including a surrogate pair and comments,
    # remains local to the draft even with the extended shortcut profile.
    $evidence['notation']=[ordered]@{checks=[Collections.Generic.List[object]]::new()}
    $keyProfile='F2,F3,F4'
    $textFile=Join-Path $profileRoot 'Writing.mid'
    $textProject=[IO.Path]::ChangeExtension($textFile,'pianino')
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$textFile)
    $evidence.notation['source_sha256']=(Get-FileHash -LiteralPath $textFile).Hash.ToLowerInvariant()
    foreach ($pass in 1..3) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $inputPath=if($pass -eq 1){$textFile}else{$textProject}
        foreach ($item in @('--ci','--extended-keys',$Bank,$inputPath)) { $info.ArgumentList.Add($item) }
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Notation $pass"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        if($pass -ne 2 -and $window.Practice(30,0) -eq 0){Click-PianinoStudioNav 5}
        Wait-PianinoText "Notes open $pass" 30 1
        Set-PianinoClientSize 880 520
        if ($pass -eq 1) {
            Wait-PianinoText 'Original six' 70 6
            Save-PianinoFrame text-source Ready 880 520
            $window.ClickSync(430,398)
            Wait-PianinoText 'Explicit projection' 160 1
            Wait-PianinoText 'Original active' 161 0
            Wait-PianinoText 'Start of draft' 163 0
            $n=$window.Practice(162,0)
            $header="; Этюд 🎹   Два голоса`r<bpm=120>`r"
            $window.TypeScore($header)
            Wait-PianinoText 'UTF-16 after emoji' 172 $header.Length
            Wait-PianinoText 'UTF-8 after emoji' 163 ([Text.Encoding]::UTF8.GetByteCount($header))
            $window.Tap(0x22)
            $window.Tap(0x23)
            $n+=[Text.Encoding]::UTF8.GetByteCount($header)
            Wait-PianinoText 'End of music' 163 $n
            $tail="`r; Финальный аккорд`r"
            $n+=[Text.Encoding]::UTF8.GetByteCount($tail)
            $window.TypeScore($tail+'[tu'+("`r"*12))
            Wait-PianinoText 'Scrolled beyond opener' 163 ($n+15)
            if($window.Practice(168,0) -lt 2){throw 'T07 did not cross a page'}
            $window.ClickSync(240,471)
            Wait-PianinoText 'Return to exact opener byte' 164 $n
            Wait-PianinoText 'One bracket selected' 167 1
            Wait-PianinoText 'No fallback audio' 170 0
            Wait-PianinoText 'No audition' 43 0
            $window.ClickSync(747,471)
            Wait-PianinoText 'Reject invalid apply' 160 1
            Wait-PianinoText 'Preserve active song' 70 6
            Save-PianinoFrame text-error Ready 880 520
            $window.ClickSync(545,471)
            Wait-PianinoText 'Save incomplete draft' 165 1
            $evidence.notation['incomplete_sha256']=(Get-FileHash -LiteralPath $textProject).Hash.ToLowerInvariant()
            Close-PianinoRun Ready
            if((Get-FileHash -LiteralPath $textFile).Hash -ne $evidence.notation.source_sha256){throw 'T07 changed input'}
            # Only remove this disposable copy after closing the process.
            Remove-Item -LiteralPath $textFile
        } elseif($pass -eq 2) {
            Wait-PianinoText 'Reopen raw text' 160 1
            Wait-PianinoText 'Restored original' 161 0
            Wait-PianinoText 'All bytes' 162 ($n+15)
            Wait-PianinoText 'Same invalid offset' 164 $n
            Wait-PianinoText 'Restored selection' 167 1
            Wait-PianinoText 'Restored caret' 163 ($n+1)
            $window.Tap(0x23)
            Wait-PianinoText 'End of chord line' 163 ($n+3)
            $window.TypeScore(']')
            Wait-PianinoText 'Closed chord' 162 ($n+16)
            $window.ClickSync(90,131)
            Wait-PianinoText 'Undo close' 162 ($n+15)
            $window.ClickSync(200,131)
            Wait-PianinoText 'Redo close' 162 ($n+16)
            $window.ClickSync(650,89)
            $window.TypeScore('Финальный')
            Wait-PianinoText 'Search Cyrillic' 166 1
            $window.ClickSync(824,89)
            Wait-PianinoText 'Full selection' 167 18
            $window.Tap(27)
            Wait-PianinoText 'Exit search' 171 0
            # Touch the Windows clipboard only in the isolated hosted runner.
            if ($env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted') {
                $window.ClickSync(445,131)
                $window.ClickSync(325,131)
                Wait-PianinoText 'Unicode cut' 162 ($n-2)
                $window.ClickSync(560,131)
                Wait-PianinoText 'Unicode paste' 162 ($n+16)
            }
            $window.Tap(0x21)
            $window.ClickSync(240,471)
            Wait-PianinoText 'Audition current draft' 170 1
            Wait-PianinoText 'Preview in playback' 58 2
            $window.ClickSync(240,471)
            Wait-PianinoText 'Stop draft' 170 0
            Save-PianinoFrame text-valid-compact Ready 880 520
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame text-valid Ready 1280 720
            Set-PianinoClientSize 880 520
            $window.ClickSync(757,471)
            Wait-PianinoText 'Apply corrected text' 160 0
            Wait-PianinoText 'Protected source' 161 1
            Wait-PianinoText 'Added final chord' 70 8
            $window.Tap(0x53)
            Wait-PianinoText 'Persist both versions' 37 1
            $evidence.notation['applied_sha256']=(Get-FileHash -LiteralPath $textProject).Hash.ToLowerInvariant()
            Close-PianinoRun Ready
        } else {
            Wait-PianinoText 'Reopen applied draft' 160 0
            Wait-PianinoText 'Reopen source backup' 161 1
            Wait-PianinoText 'Reopen eight notes' 70 8
            Save-PianinoFrame text-applied Ready 880 520
            [IO.File]::Copy($textProject,(Join-Path $profileRoot 'До изменения.pianino'))
            $window.ClickSync(590,398)
            Wait-PianinoText 'Return MIDI' 161 0
            Wait-PianinoText 'Six notes again' 70 6
            $window.ClickSync(760,398)
            $original=[IO.Path]::ChangeExtension($textProject,'original.mid')
            $evidence.notation['copy_sha256']=(Get-FileHash -LiteralPath $original).Hash.ToLowerInvariant()
            if($evidence.notation.copy_sha256 -ne $evidence.notation.source_sha256){throw 'T07 source differs'}
            $window.Tap(0x53)
            Wait-PianinoText 'Save restored source' 37 1
            Close-PianinoRun Ready
        }
    }
    Write-Host "M1_TEXT_PASS $($evidence.notation.checks.Count) checks"
    # Settings regression. The v1 file repaired earlier contains only F2/F3/F4.
    $priorKeys=(Get-FileHash -LiteralPath $settings).Hash
    $settingsInput=Join-Path $profileRoot 'Notation-keys.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$settingsInput)
    $startKeys=$klog.Count
    foreach($scenario in @('Configure','Use','Removed')) {
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$settingsInput)){$info.ArgumentList.Add($item)}
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Text settings $scenario"
        Set-PianinoClientSize 1280 720
        $window.SimulateFocus($true)
        Assert-Shortcut 127 73 'Every command is present'
        Assert-Shortcut 129 0 'Accepted keyboard profile'
        if($scenario -eq 'Configure') {
            Assert-Shortcut 121 3 'Existing profiles gain no shortcuts'
            foreach($n in 53..72) {Assert-Shortcut 122 0 'New command off in v1' $n}
            Click-PianinoStudioAction 'studio.controls'
            Assert-Shortcut 120 1 'Open keyboard preferences'
            Set-PianinoClientSize 880 520
            $window.ClickSync(137,371)
            $window.ClickSync(629,181)
            Assert-Shortcut 124 54 'Waiting for audition key'
            $window.Tap(0x54)
            Assert-Shortcut 125 1 'Bare T reserved for typing'
            Assert-Shortcut 126 0 'T was rejected inside text' 54
            $window.Tap(27)
            $bindings=@(0x54,0x76,0x77,0x78,0x75,0x7a,0x7b)
            foreach($i in 0..6) {
                if($i -eq 5) {
                    Save-PianinoFrame notation-bindings Ready 880 520
                    $window.ClickSync(137,401)
                }
                $window.ClickSync(629,(137+44*($i%5)))
                Assert-Shortcut 124 (53+$i) 'Correct binding row'
                $window.Tap($bindings[$i])
                Assert-Shortcut 126 $bindings[$i] 'Bound command' (53+$i)
            }
            Assert-Shortcut 123 10 'Three plus seven bindings'
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame notation-editing Ready 1280 720
            $window.ClickSync(1150,675)
            Assert-Shortcut 121 10 'Save text shortcuts'
            Close-PianinoRun Ready
            if([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($settings),0,8) -ne 'PNSHORT2'){throw 'Expected v2 keyboard profile'}
        } elseif($scenario -eq 'Use') {
            Assert-Shortcut 121 10 'Reload text shortcuts'
            foreach($i in 0..6){Assert-Shortcut 122 $bindings[$i] 'Restored command' (53+$i)}
            Click-PianinoStudioNav 5
            Assert-Shortcut 30 1 'Enter Notes'
            $window.Letter(0x54,'t')
            Assert-Shortcut 160 1 'T opens the draft'
            Assert-Shortcut 163 0 'Opener did not enter a note'
            $beforeLetter=$window.Practice(162,0)
            $window.Letter(0x54,'t')
            Assert-Shortcut 162 ($beforeLetter+1) 'Same T types one note'
            $window.Tap(0x7a)
            Assert-Shortcut 162 $beforeLetter 'Undo on F11'
            $window.Tap(0x7b)
            Assert-Shortcut 162 ($beforeLetter+1) 'Redo on F12'
            $window.Tap(0x75)
            Assert-Shortcut 171 1 'Search on F6'
            $window.Tap(27)
            Assert-Shortcut 171 0 'Exit search'
            $window.Tap(0x71)
            if($window.State() -ne 'Ready'){throw 'Studio started while typing'}
            Assert-Shortcut 170 0 'F2 in text has no playback action'
            $window.Tap(0x76)
            Wait-PianinoText 'Custom play' 170 1
            $window.Tap(0x76)
            Wait-PianinoText 'Custom stop' 170 0
            Set-PianinoClientSize 880 520
            Save-PianinoFrame notation-custom Ready 880 520
            $window.Tap(0x77)
            Assert-Shortcut 165 1 'Save on F8'
            $window.Tap(0x78)
            Assert-Shortcut 161 1 'Apply on F9 preserves MIDI'
            Assert-Shortcut 70 7 'Just one typed note applied'
            $window.ClickSync(411,471)
            Assert-Shortcut 37 1 'Save without a shortcut'
            $window.Tap(27)
            Assert-Shortcut 30 0 'Close Notes'
            Set-PianinoClientSize 1280 720
            Click-PianinoStudioAction 'studio.controls'
            $window.ClickSync(137,541)
            foreach($row in 0..4){$window.ClickSync(1180,(148+66*$row))}
            $window.ClickSync(137,591)
            foreach($row in 0..1){$window.ClickSync(1180,(148+66*$row))}
            Assert-Shortcut 123 3 'Only three transport keys left'
            $window.ClickSync(1150,675)
            Close-PianinoRun Ready
            if((Get-FileHash -LiteralPath $settings).Hash -ne $priorKeys){throw 'Removing text commands failed to restore v1 bytes'}
        } else {
            Assert-Shortcut 121 3 'Reload v1 without implicit bindings'
            Click-PianinoStudioNav 5
            $window.Letter(0x54,'t')
            Assert-Shortcut 160 0 'Unassigned T no longer opens text'
            Set-PianinoClientSize 880 520
            $window.ClickSync(430,398)
            Assert-Shortcut 160 1 'Still available by mouse'
            foreach($key in 0x75,0x76,0x77,0x78,0x7a,0x7b){$window.Tap($key)}
            Assert-Shortcut 160 1 'Unassigned keys cannot apply'
            Assert-Shortcut 170 0 'Unassigned keys cannot play'
            Assert-Shortcut 171 0 'Unassigned keys cannot search'
            Assert-Shortcut 70 6 'Independent source unaffected'
            Save-PianinoFrame notation-unbound Ready 880 520
            Close-PianinoRun Ready
        }
    }
    Write-Host "M1_TEXT_KEYS_PASS $($klog.Count-$startKeys) profile checks"
    # T07/T08 transition. One sheet, the same part through the notation
    # editor and the previous independent MIDI export must agree.
    $longInput=Join-Path $profileRoot 'Phrase.autoplay'
    $longProject=[IO.Path]::ChangeExtension($longInput,'pianino')
    $longOutput=[IO.Path]::ChangeExtension($longInput,'majestic.mid')
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$longInput)
    $longDigest=(Get-FileHash -LiteralPath $longInput).Hash
    foreach($inputPath in @($longInput,$longProject)){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci','--extended-keys',$Bank,$inputPath)){$info.ArgumentList.Add($item)}
        $child=[Diagnostics.Process]::Start($info)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'T07 to T08'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        if($inputPath -eq $longInput){
            $window.Tap(0x45)
            Wait-PianinoText 'Phrase source' 30 1
            Wait-PianinoText 'Phrase two independent attacks' 70 2
            Save-PianinoFrame phrase-source Ready 880 520
            $window.ClickSync(265,398)
            Wait-PianinoText 'Phrase as text' 160 1
            $window.TypeScore("; Долгая до и короткая ми`r")
            Wait-PianinoText 'Phrase comment entered' 165 0
            $window.ClickSync(240,471)
            Wait-PianinoText 'Phrase preview' 170 1
            Wait-PianinoText 'Phrase audio' 58 2
            $window.ClickSync(240,471)
            Wait-PianinoText 'Phrase stop' 170 0
            Save-PianinoFrame phrase-text Ready 880 520
            $window.ClickSync(757,471)
            Wait-PianinoText 'Phrase active' 161 1
            Wait-PianinoText 'Phrase preserves note count' 70 2
            $window.Tap(0x53)
            Wait-PianinoText 'Phrase saved' 37 1
            Close-PianinoRun Ready
            if((Get-FileHash -LiteralPath $longInput).Hash -ne $longDigest){throw 'T07 to T08 changed the source'}
            Remove-Item -LiteralPath $longInput
        }else{
            Wait-PianinoText 'Phrase from saved text' 161 1
            Wait-PianinoText 'Phrase studio after restart' 30 0
            $window.Tap(0x78)
            Wait-PianinoGame 'Phrase preparation' 101 1
            Select-PianinoLegacyPreparation
            Wait-PianinoGame 'Phrase ordinary projection' 103 0
            Wait-PianinoGame 'Phrase original tempo' 102 100
            Save-PianinoFrame phrase-classic Ready 880 520
            $window.ClickSync(248,99)
            Wait-PianinoGame 'Phrase separate taps' 103 2
            Wait-PianinoGame 'Phrase option selected' 128 1
            Wait-PianinoGame 'Phrase preview has not changed the part' 111 2
            Save-PianinoFrame phrase-repeats Ready 880 520
            $window.Tap(0x53)
            Wait-PianinoGame 'Phrase confirm copy' 105 83
            $window.Tap(13)
            Wait-PianinoGame 'Phrase saved MIDI' 110 1
            $evidence.majestic['notation_sha256']=(Get-FileHash -LiteralPath $longOutput).Hash.ToLowerInvariant()
            if($evidence.majestic.notation_sha256 -ne $evidence.majestic.tail_sha256){throw 'T07/T08 timing changed after applying text'}
            $window.Tap(13)
            Wait-PianinoGame 'Phrase applied' 106 1
            Wait-PianinoGame 'Phrase four attacks' 111 4
            Close-PianinoRun Ready
        }
    }
    Write-Host 'M1_TEXT_TAILS_PASS identical prepared MIDI from text and the source sheet'
    # M1.31 / T07. The etude, draft, collision file and generated music
    # live only in this run's disposable directory. Production dialogs
    # are replaced by a fixed --ci destination in the owned child.
    $newRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Рабочая область')).FullName
    $newSource=Join-Path $newRoot 'Фонари.mid'
    $newProject=Join-Path $newRoot 'Длинная нота 🎹.pianino'
    $newExport=[IO.Path]::ChangeExtension($newProject,'majestic.mid')
    [IO.File]::Copy($Midi,$newSource)
    $newClipboard=$env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted'
    $evidence['composition']=[ordered]@{clipboard=$newClipboard;native_picker=$false;source_sha256=$evidence.midi_sha256}
    $newChecks=$evidence.notation.checks.Count
    $newGameChecks=$evidence.majestic.checks.Count
    $newPrefix="; Новая партия 🎹`r"
    $newPhrase='t<1000,7000,81> [u'
    $newEnding=']<6000,250,72>'
    $newLength=[Text.Encoding]::UTF8.GetByteCount($newPrefix+$newPhrase)
    $newError=$newLength-2
    foreach($stage in 'Create','Resume','Applied'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $inputPath=if($stage -eq 'Create'){$newSource}else{$newProject}
        foreach($item in @('--ci','--extended-keys',$Bank,$inputPath)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_NEW_PROJECT']=$newProject
        $info.Environment['PIANINO_DROP_DIR']=$dropDir
        $child=[Diagnostics.Process]::Start($info)
        [void]$info.Environment.Remove('PIANINO_NEW_PROJECT')
        [void]$info.Environment.Remove('PIANINO_DROP_DIR')
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "New composition $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        if($stage -eq 'Create'){
            Save-PianinoFrame new-studio Ready 880 520
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame new-studio-wide Ready 1280 720
            Set-PianinoClientSize 880 520
            $oldNotes=$window.Practice(70,0)
            if($oldNotes -lt 3){throw 'Missing etude'}
            $window.Tap(0x45)
            $window.Tap(0x28)
            Wait-PianinoText 'New original cursor' 31 1
            $oldVelocity=$window.Practice(33,0)
            $window.Tap(13)
            $window.Tap(0x56)
            $window.Tap(13)
            Wait-PianinoText 'New edit committed only in memory' 42 1
            $window.Tap(27)
            Click-PianinoStudioNav 4
            Wait-PianinoText 'New cannot discard an unsaved edit' 160 0
            Wait-PianinoText 'New preserves velocity' 33 ($oldVelocity+1)
            $window.Tap(0x45)
            $window.Tap(0x5a)
            Wait-PianinoText 'New undo original velocity' 33 $oldVelocity
            Wait-PianinoText 'New redo available' 39 1
            $window.Tap(27)
            $draftFocus=$window.FocusState()
            $window.Tap(0x2D)
            Test-PianinoHud $true 'New HUD visible before composing' $draftFocus
            Click-PianinoStudioNav 4
            Wait-PianinoText 'New independent draft' 175 1
            Test-PianinoHud $false 'New HUD hidden during composition' $draftFocus
            Wait-PianinoText 'New starts empty' 162 0
            Save-PianinoFrame new-empty Ready 880 520
            $window.TypeScore($newPhrase)
            Wait-PianinoText 'New typed first line' 162 $newPhrase.Length
            if($newClipboard){
                # Use the editor itself to populate the hosted test clipboard.
                $window.ClickSync(650,89)
                $window.TypeScore($newPhrase)
                $window.ClickSync(824,89)
                $window.Tap(27)
                Wait-PianinoText 'New phrase selected' 167 $newPhrase.Length
                $window.ClickSync(445,131)
            }
            $window.Tap(27)
            Wait-PianinoText 'New first Esc keeps the draft' 162 $newPhrase.Length
            Save-PianinoFrame new-confirm Ready 880 520
            $window.Tap(27)
            Wait-PianinoText 'New cancelled to studio' 30 0
            Test-PianinoHud $true 'New HUD restored after cancellation' $draftFocus
            $window.Tap(0x2D)
            Test-PianinoHud $false 'New HUD dismissed' $draftFocus
            Wait-PianinoText 'New restored original notes' 70 $oldNotes
            Wait-PianinoText 'New restored cursor' 31 1
            Wait-PianinoText 'New preserved redo stack' 39 1
            if([IO.File]::Exists($newProject)){throw 'Cancelling created a project'}
            Click-PianinoStudioNav 4
            Wait-PianinoText 'New reopened clean' 162 0
            $window.TypeScore($newPrefix)
            if($newClipboard){
                $window.ClickSync(560,131)
                Wait-PianinoText 'New pasted whole line' 162 $newLength
                $window.ClickSync(90,131)
                Wait-PianinoText 'New paste undone in one operation' 162 ($newLength-$newPhrase.Length)
                $window.ClickSync(200,131)
            }else{$window.TypeScore($newPhrase)}
            Wait-PianinoText 'New exact UTF-8 after insertion' 163 $newLength
            Wait-PianinoText 'New exact UTF-16 after insertion' 172 ($newPrefix.Length+$newPhrase.Length)
            $window.ClickSync(240,471)
            Wait-PianinoText 'New incomplete chord' 164 $newError
            Wait-PianinoText 'New no previous etude audio' 43 0
            $window.ClickSync(757,471)
            Wait-PianinoText 'New invalid apply keeps the draft' 175 1
            Wait-PianinoText 'New invalid apply kept old notes' 70 $oldNotes
            if([PianinoDropProbe]::Send($child,1) -ne 0){throw 'Drop replaced an unsaved draft'}
            Wait-PianinoText 'New drop preserved selection' 167 1
            Wait-PianinoText 'New drop preserved caret' 163 ($newError+1)
            [IO.File]::WriteAllText($newProject,'occupied')
            $window.ClickSync(545,471)
            Wait-PianinoText 'New collision keeps dirty state' 165 0
            Wait-PianinoText 'New collision keeps selection' 167 1
            if([IO.File]::ReadAllText($newProject) -ne 'occupied'){throw 'Existing file overwritten'}
            Save-PianinoFrame new-conflict Ready 880 520
            Remove-Item -LiteralPath $newProject
            $window.ClickSync(545,471)
            Wait-PianinoText 'New saved incomplete draft' 165 1
            $newRaw=[IO.File]::ReadAllBytes($newProject)
            if([Text.Encoding]::ASCII.GetString($newRaw,0,8) -ne 'PNPROJ06'){throw 'Expected a standalone draft'}
            $evidence.composition['draft_sha256']=(Get-FileHash -LiteralPath $newProject).Hash.ToLowerInvariant()
            Save-PianinoFrame new-draft Ready 880 520
            $window.Tap(27)
            Wait-PianinoText 'New saved draft back to original' 30 0
            Wait-PianinoText 'New original redo remains' 39 1
            if([PianinoDropProbe]::Send($child,5) -ne 1){throw 'Did not open standalone draft via drop'}
            Wait-PianinoText 'New drop restored independent draft' 175 1
            Wait-PianinoText 'New drop restored exact text' 162 $newLength
            Wait-PianinoText 'New drop restored selected bracket' 167 1
            $window.Tap(27)
            Wait-PianinoText 'New drop returned to etude' 30 0
            Wait-PianinoText 'New drop kept original cursor' 31 1
            Wait-PianinoText 'New drop kept original redo' 39 1
        }elseif($stage -eq 'Resume'){
            Wait-PianinoText 'New restart in editor' 160 1
            Wait-PianinoText 'New restart still detached' 175 1
            Wait-PianinoText 'New restart raw length' 162 $newLength
            Wait-PianinoText 'New restart cursor' 163 ($newError+1)
            Wait-PianinoText 'New restart invalid bracket' 164 $newError
            Wait-PianinoText 'New restart selection' 167 1
            Save-PianinoFrame new-reopened Ready 880 520
            $window.Tap(0x23)
            $window.TypeScore(']')
            $window.ClickSync(90,131)
            Wait-PianinoText 'New correction undone' 162 $newLength
            $window.ClickSync(200,131)
            Wait-PianinoText 'New correction redone' 162 ($newLength+1)
            $window.TypeScore($newEnding.Substring(1))
            $window.ClickSync(240,471)
            Wait-PianinoText 'New preview plays corrected score' 170 1
            Wait-PianinoText 'New preview plays text' 43 6
            $window.ClickSync(240,471)
            Wait-PianinoText 'New preview stopped' 170 0
            Save-PianinoFrame new-corrected Ready 880 520
            # Simulate another writer in our disposable folder. A failed
            # publish must not apply or reset the corrected composition.
            [IO.File]::WriteAllText($newProject,'changed')
            $window.ClickSync(757,471)
            Wait-PianinoText 'New apply conflict leaves draft open' 175 1
            Wait-PianinoText 'New apply conflict preserves cursor' 163 ($newLength+$newEnding.Length)
            Wait-PianinoText 'New apply conflict stays dirty' 165 0
            if([IO.File]::ReadAllText($newProject) -ne 'changed'){throw 'Changed file overwritten'}
            [IO.File]::WriteAllBytes($newProject,$newRaw)
            $window.ClickSync(757,471)
            Wait-PianinoText 'New applied independent score' 160 0
            Wait-PianinoText 'New applied note card' 30 1
            Wait-PianinoText 'New applied without old etude backup' 161 0
            Wait-PianinoText 'New applied two notes' 70 2
            Wait-PianinoText 'New applied saved project' 37 1
            if([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($newProject),0,8) -ne 'PNPROJ05'){throw 'Missing playable project'}
            $evidence.composition['project_sha256']=(Get-FileHash -LiteralPath $newProject).Hash.ToLowerInvariant()
            Save-PianinoFrame new-applied Ready 880 520
        }else{
            Wait-PianinoText 'New restart applied score in studio' 30 0
            Wait-PianinoText 'New restart two attacks' 70 2
            Wait-PianinoText 'New restart active C4' 71 60
            Wait-PianinoText 'New restart original velocity' 72 81
            Save-PianinoFrame new-playing-part Ready 880 520
            $window.Tap(0x78)
            Wait-PianinoGame 'New ready to prepare' 101 1
            Select-PianinoLegacyPreparation
            Wait-PianinoGame 'New ordinary calculation' 103 0
            $window.ClickSync(248,99)
            Wait-PianinoGame 'New two tail repetitions' 103 2
            Wait-PianinoGame 'New original speed' 102 100
            Save-PianinoFrame new-majestic Ready 880 520
            $window.Tap(0x53)
            Wait-PianinoGame 'New save confirmation' 105 83
            $window.Tap(13)
            Wait-PianinoGame 'New export saved' 110 1
            $evidence.composition['midi_sha256']=(Get-FileHash -LiteralPath $newExport).Hash.ToLowerInvariant()
            if($evidence.composition.midi_sha256 -ne $evidence.majestic.tail_sha256){throw 'New score differs from the independent .autoplay export'}
            if((Get-FileHash -LiteralPath $newProject).Hash -ne $evidence.composition.project_sha256){throw 'Export changed the project'}
        }
        Close-PianinoRun Ready
    }
    if((Get-FileHash -LiteralPath $newSource).Hash -ne $evidence.midi_sha256 -or [IO.Directory]::GetFiles($newRoot).Length -ne 3){throw 'Original etude changed or a temporary file remained'}
    $evidence.composition['notation_checks']=$evidence.notation.checks.Count-$newChecks
    $evidence.composition['majestic_checks']=$evidence.majestic.checks.Count-$newGameChecks
    Write-Host "M1_COMPOSITION_PASS $($evidence.composition.notation_checks) workspace and $($evidence.composition.majestic_checks) preparation checks"
    # T07. Exercise native message routing. This does not install an input
    # method or verify a specific vendor's composition/candidate window.
    $window=$null
    $child.Dispose()
    $child=$null
    $imeInput=Join-Path $profileRoot 'Text-ime.autoplay'
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$imeInput)
    $info.ArgumentList.Clear()
    foreach($item in @('--ci','--extended-keys',$Bank,$imeInput)){$info.ArgumentList.Add($item)}
    $child=[Diagnostics.Process]::Start($info)
    $window=Get-PianinoWindow
    Wait-PianinoState Ready 'Text input method'
    Set-PianinoClientSize 880 520
    $window.SimulateFocus($true)
    $window.Tap(0x45)
    Wait-PianinoText 'IME notes' 30 1
    $window.ClickSync(265,398)
    Wait-PianinoText 'IME notation' 160 1
    $imeLength=$window.Practice(162,0)
    $window.CompositionDuringDrag()
    Wait-PianinoText 'IME drag cannot change selection' 167 0
    Wait-PianinoText 'IME started' 174 1
    foreach($key in 8,46,9,13,27,0x74,0x78,0x71){$window.Tap($key)}
    $window.TypeScore("q`r")
    Wait-PianinoText 'IME no temporary letters or Enter' 162 $imeLength
    Wait-PianinoText 'IME cursor stable' 163 0
    Wait-PianinoText 'IME did not move focus' 169 0
    Wait-PianinoText 'IME no preview' 170 0
    Wait-PianinoText 'IME still in editor' 160 1
    $window.Tap(13)
    $window.Composition($false)
    Wait-PianinoText 'IME ended' 174 0
    $window.TypeScore("`r")
    Wait-PianinoText 'IME delayed Enter ignored' 162 $imeLength
    $window.TypeScore("; ")
    $window.Composition($true)
    $window.Converted("音楽 🎹")
    $window.Composition($false)
    $window.TypeScore(" До")
    $prefix='; 音楽 🎹 До'
    Wait-PianinoText 'IME mixed UTF-16' 172 $prefix.Length
    Wait-PianinoText 'IME mixed UTF-8' 163 ([Text.Encoding]::UTF8.GetByteCount($prefix))
    $window.Composition($true)
    $window.LayoutNotification()
    Wait-PianinoText 'IME layout notification' 174 0
    $window.TypeScore([string][char]0xd83c)
    $window.LayoutNotification()
    $window.TypeScore([string][char]0xdfb9)
    Wait-PianinoText 'IME split surrogate rejected' 172 $prefix.Length
    $window.Composition($true)
    $window.SimulateFocus($false)
    Wait-PianinoText 'IME focus loss' 174 0
    $window.SimulateFocus($true)
    $window.TypeScore("`r")
    Wait-PianinoText 'IME input resumed' 172 ($prefix.Length+1)
    $window.ClickSync(240,471)
    Wait-PianinoText 'IME preview works after composition' 170 1
    $window.ClickSync(240,471)
    Wait-PianinoText 'IME stop' 170 0
    $window.ClickSync(520,471)
    Wait-PianinoText 'IME saved' 165 1
    Close-PianinoRun Ready
    Write-Host 'M1_IME_PASS simulated composition, layout, UTF-16 and focus notifications'
    # A BOM-marked plain-text fragment has no implicit playback. Save the
    # malformed draft, detect another writer, then continue in a new file.
    $txtRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Из текста')).FullName
    $txtInput=Join-Path $txtRoot 'Аккорд.txt'
    $txtFirst=Join-Path $txtRoot 'Проба.pianino'
    $txtOther=Join-Path $txtRoot 'Копия.pianino'
    [IO.File]::WriteAllText($txtInput,'[tu',[Text.Encoding]::Unicode)
    $txtHash=(Get-FileHash -LiteralPath $txtInput).Hash.ToLowerInvariant()
    $evidence['plain_text']=[ordered]@{source_sha256=$txtHash;native_picker=$false}
    foreach($docPath in @($txtInput,$txtOther)){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$docPath)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_NEW_PROJECT']=$txtFirst
        $info.Environment['PIANINO_COPY_PROJECT']=$txtOther
        $child=[Diagnostics.Process]::Start($info)
        [void]$info.Environment.Remove('PIANINO_NEW_PROJECT')
        [void]$info.Environment.Remove('PIANINO_COPY_PROJECT')
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Plain UTF-16 and Save As'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        if($docPath -eq $txtInput){
            Wait-PianinoText 'Plain text detached' 175 1
            Wait-PianinoText 'Plain BOM decoded' 162 3
            Wait-PianinoText 'Plain incomplete first character' 164 0
            Save-PianinoFrame plain-import Ready 880 520
            $window.ClickSync(535,471)
            Wait-PianinoText 'Plain saved standalone' 165 1
            $evidence.plain_text['draft_sha256']=(Get-FileHash -LiteralPath $txtFirst).Hash.ToLowerInvariant()
            $window.Tap(0x23)
            $window.TypeScore(']')
            Wait-PianinoText 'Plain corrected' 162 4
            [IO.File]::WriteAllText($txtFirst,'changed in another window')
            $window.ClickSync(550,471)
            Wait-PianinoText 'Plain stale draft refused' 165 0
            Save-PianinoFrame plain-stale Ready 880 520
            [IO.File]::WriteAllText($txtOther,'occupied')
            $window.ClickSync(402,471)
            Wait-PianinoText 'Plain occupied copy refused' 165 0
            if([IO.File]::ReadAllText($txtOther) -ne 'occupied'){throw 'Plain existing copy changed'}
            Remove-Item -LiteralPath $txtOther
            $window.ClickSync(402,471)
            Wait-PianinoText 'Plain Save As' 165 1
            Wait-PianinoText 'Plain Save As caret' 163 4
            $evidence.plain_text['copied_draft_sha256']=(Get-FileHash -LiteralPath $txtOther).Hash.ToLowerInvariant()
            Save-PianinoFrame plain-recovered Ready 880 520
            $window.ClickSync(90,131)
            Wait-PianinoText 'Plain old undo retained' 162 3
            Wait-PianinoText 'Plain undo is dirty' 165 0
            $window.ClickSync(205,131)
            Wait-PianinoText 'Plain redo to new baseline' 165 1
            $window.ClickSync(760,471)
            Wait-PianinoText 'Plain copy became a new score' 160 0
            Wait-PianinoText 'Plain new chord' 70 2
            $evidence.plain_text['project_sha256']=(Get-FileHash -LiteralPath $txtOther).Hash.ToLowerInvariant()
        }else{
            Wait-PianinoText 'Plain restart score' 30 0
            Wait-PianinoText 'Plain independent MIDI' 70 2
            Wait-PianinoText 'Plain independent pitch' 71 60
            Save-PianinoFrame plain-score Ready 880 520
        }
        Close-PianinoRun Ready
    }
    if((Get-FileHash -LiteralPath $txtInput).Hash -ne $txtHash -or
        [IO.File]::ReadAllText($txtFirst) -ne 'changed in another window'){throw 'Plain import overwrote a file'}
    Write-Host 'M1_PLAIN_PASS UTF-16, Save As, conflict, history and restart'
    # M1.33. Append 54 ASCII characters at the end of a 1,999,946-byte
    # notation file. The last character fills the exact UTF-8 allowance.
    # Search remains live as new matches appear. No system input or clipboard.
    $latencyPath=Join-Path $profileRoot 'Большая партия.txt'
    $latencyMusic=' y u i | [to] p o i | u y [tu] i o | p [io] u y t [tu]'
    $latencyHead=(('; Piano solo / 0123456789'.PadRight(49)+"`n")*39995)
    $latencyTail='; Piano solo'.PadRight(26)+"`n"+("[ey] u i o | [ur] u y u`n"*7)+'t'
    $latencyBytes=[Text.Encoding]::ASCII.GetBytes($latencyHead+$latencyTail)
    $latencySize=$latencyBytes.Length
    if($latencySize -ne 1999946 -or $latencyMusic.Length -ne 54){throw 'Invalid text latency fixture'}
    [IO.File]::WriteAllBytes($latencyPath,$latencyBytes)
    $evidence['latency_host']=[ordered]@{
        os=[Environment]::OSVersion.VersionString
        cpu=$env:PROCESSOR_IDENTIFIER
        logical_cores=[Environment]::ProcessorCount
        image=$env:ImageVersion
        ci=$true
    }
    $latencyRuns=[Collections.Generic.List[object]]::new()
    $evidence['text_latency']=$latencyRuns
    foreach($mode in 'full-a','indexed-a','indexed-b','full-b'){
        $latencySize=$latencyBytes.Length
        $full=$mode.StartsWith('full')
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$latencyPath)){$info.ArgumentList.Add($item)}
        if($full){$info.Environment['PIANINO_MEASURE_FULL_SCAN']='1'}
        else{[void]$info.Environment.Remove('PIANINO_MEASURE_FULL_SCAN')}
        $child=[Diagnostics.Process]::Start($info)
        [void]$info.Environment.Remove('PIANINO_MEASURE_FULL_SCAN')
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Large text import'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText "Latency scanner $mode" 176 ([int]$full)
        Wait-PianinoText 'Latency standalone text'  175 1
        Wait-PianinoText 'Latency all bytes' 162 $latencySize
        $window.ClickSync(650,89)
        $window.TypeScore('t')
        Wait-PianinoText 'Latency one initial match' 166 1
        $window.ClickSync(824,89)
        $window.Tap(27)
        $window.Tap(0x23)
        Wait-PianinoText 'Latency positioned at end' 163 $latencySize
        Wait-PianinoText 'Latency selection cleared' 167 0
        if($window.Practice(168,0) -lt 39990){throw 'Latency test did not scroll to the last lines'}
        Save-PianinoFrame "latency-$mode-before" Ready 880 520
        $latency=[ordered]@{
            mode=$mode;
            source_sha256=(Get-FileHash -LiteralPath $latencyPath).Hash.ToLowerInvariant()
            width=880;height=520;dpi=$window.Client()[2];bytes_before=$latencySize;search='t'
            method='WM_CHAR through EndPaint (app_ns), external round trip including acknowledgement (total_ticks)'
            physical_input=$false;display_presentation=$false;warmup=3;characters=$latencyMusic
            frequency_hz=[Diagnostics.Stopwatch]::Frequency
            samples=[Collections.Generic.List[object]]::new()
        }
        $latencyRuns.Add($latency)
        $latencyMatches=1
        for($j=0;$j -lt $latencyMusic.Length;$j++){
            $unit=$latencyMusic[$j]
            $elapsed=$window.EditThenPaint($unit,($latencySize+1))
            # All state observations, list allocation and screenshots are outside
            # the timer. Reject lost characters and stale search results.
            $latencySize++
            if($unit -ceq 't'){$latencyMatches++}
            if($window.Practice(177,0) -ne $latencySize){throw "Stale WM_PAINT at input $j"}
            if($window.Practice(162,0) -ne $latencySize -or $window.Practice(163,0) -ne $latencySize -or
                $window.Practice(166,0) -ne $latencyMatches){throw "Latency text or cursor diverged at input $j"}
            if($j -ge $latency.warmup){
                $latency.samples.Add([ordered]@{
                    bytes=$latencySize;char=[string]$unit;matches=$latencyMatches
                    edit_ticks=$elapsed[0];total_ticks=$elapsed[1];app_ns=$elapsed[2]
                })
            }
        }
        if($latency.samples.Count -ne 51){throw 'Missing latency samples'}
        $appTimes=@($latency.samples.app_ns | Sort-Object)
        $latency['app_median_ms']=[math]::Round($appTimes[25]/1000000.0,4)
        $latency['app_p95_ms']=[math]::Round($appTimes[48]/1000000.0,4)
        $ticks=@($latency.samples.total_ticks | Sort-Object)
        $latency['median_ms']=[math]::Round(1000.0*$ticks[25]/$latency.frequency_hz,4)
        $latency['p95_ms']=[math]::Round(1000.0*$ticks[48]/$latency.frequency_hz,4)
        $latency['max_ms']=[math]::Round(1000.0*$ticks[50]/$latency.frequency_hz,4)
        Wait-PianinoText 'Latency exact text limit' 162 2000000
        Save-PianinoFrame "latency-$mode-after" Ready 880 520
        $window.TypeScore('t')
        Wait-PianinoText 'Latency overflow leaves caret' 163 2000000
        Wait-PianinoText 'Latency overflow leaves text' 162 2000000
        Wait-PianinoText 'Latency overflow keeps matches' 166 $latencyMatches
        $window.ClickSync(90,131)
        Wait-PianinoText 'Latency undo last accepted character' 162 1999999
        $window.ClickSync(200,131)
        Wait-PianinoText 'Latency redo last accepted character' 162 2000000
        Close-PianinoRun Ready
        if((Get-FileHash -LiteralPath $latencyPath).Hash -ne $latency.source_sha256){throw 'Text source changed'}
        Write-Host "M1_TEXT_LATENCY_PASS 51 samples, WM_CHAR through EndPaint, median $($latency.app_median_ms) ms, P95 $($latency.app_p95_ms) ms"
    }
    foreach($edge in 'before','after'){
        $frames=@($evidence.captures | Where-Object { $_.file -like "latency-*-$edge.png" })
        if($frames.Count -ne 4){throw 'Missing latency frames'}
        # Calibration of the test host is shown in the header, so compare
        # the actual notation area below the header across runs.
        $digests=foreach($item in $frames){
            $bmp=[Drawing.Bitmap]::new((Join-Path $OutputDir $item.file))
            try{
                $clip=$bmp.Clone([Drawing.Rectangle]::new(0,64,880,456),$bmp.PixelFormat)
                $buffer=[IO.MemoryStream]::new()
                try{
                    $clip.Save($buffer,[Drawing.Imaging.ImageFormat]::Png)
                    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($buffer.ToArray()))
                }finally{$buffer.Dispose();$clip.Dispose()}
            }finally{$bmp.Dispose()}
        }
        if(@($digests|Sort-Object -Unique).Count -ne 1){throw "Different editor pixels $edge"}
        $evidence["notation_pixels_$edge"]=$digests[0].ToLowerInvariant()
    }
    # T07/T32. A projection already has both its source and a playing
    # version. Copy them together with an unfinished text and a selection.
    $keyProfile='F2,F3,F4'
    $copyFirst=Join-Path $profileRoot 'До изменения.pianino'
    $copySecond=Join-Path $profileRoot 'Утренняя копия.pianino'
    $copyMidi=[IO.Path]::ChangeExtension($copySecond,'original.mid')
    $copyStart=$evidence.notation.checks.Count
    $evidence['project_copy']=[ordered]@{source_sha256=$evidence.notation.source_sha256;native_picker=$false}
    foreach($inputPath in @($copyFirst,$copySecond)){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci','--extended-keys',$Bank,$inputPath)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_COPY_PROJECT']=$copySecond
        $info.Environment['PIANINO_NEW_PROJECT']=$mixProject
        $child=[Diagnostics.Process]::Start($info)
        [void]$info.Environment.Remove('PIANINO_COPY_PROJECT')
        [void]$info.Environment.Remove('PIANINO_NEW_PROJECT')
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Copy with original layers'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText 'Copy active layer' 70 8
        Wait-PianinoText 'Copy original layer' 161 1
        if($inputPath -eq $copyFirst){
            $window.Tap(0x45)
            $window.ClickSync(430,398)
            Wait-PianinoText 'Copy projected draft' 175 0
            $window.ClickSync(109,170)
            $window.TypeScore('[')
            $window.ClickSync(218,471)
            Wait-PianinoText 'Copy incomplete draft selection' 167 1
            $copyCaret=$window.Practice(163,0)
            $copyLength=$window.Practice(162,0)
            [IO.File]::WriteAllText($copyFirst,'external revision')
            $window.ClickSync(560,471)
            Wait-PianinoText 'Copy conflict is dirty' 165 0
            Wait-PianinoText 'Copy conflict keeps selection' 167 1
            Save-PianinoFrame copy-conflict Ready 880 520
            [IO.File]::WriteAllText($copySecond,'occupied')
            $window.Tap(0x7b)
            Wait-PianinoText 'Copy cannot replace occupied name' 165 0
            if([IO.File]::ReadAllText($copySecond) -ne 'occupied'){throw 'Existing copy modified'}
            Remove-Item -LiteralPath $copySecond
            $window.Tap(0x7b)
            Wait-PianinoText 'Copy saved by extended shortcut' 165 1
            Wait-PianinoText 'Copy cursor unchanged' 163 $copyCaret
            Wait-PianinoText 'Copy selection unchanged' 167 1
            $evidence.project_copy['draft_sha256']=(Get-FileHash -LiteralPath $copySecond).Hash.ToLowerInvariant()
            Save-PianinoFrame copy-saved Ready 880 520
            $window.Tap(27)
            $window.Tap(0x49)
            if((Get-FileHash -LiteralPath $copyMidi).Hash -ne $evidence.notation.source_sha256){throw 'Export followed old path'}
        }else{
            Wait-PianinoText 'Copy restarted in editor' 160 1
            Wait-PianinoText 'Copy exact caret' 163 $copyCaret
            Wait-PianinoText 'Copy exact byte count' 162 $copyLength
            Wait-PianinoText 'Copy selection reopened' 167 1
            $window.Tap(27)
            $window.Tap(0x52)
            Wait-PianinoText 'Copy restore MIDI' 161 0
            Wait-PianinoText 'Copy restore six original notes' 70 6
            $window.Tap(0x53)
            Wait-PianinoText 'Copy resaved source' 37 1
            $evidence.project_copy['returned_sha256']=(Get-FileHash -LiteralPath $copySecond).Hash.ToLowerInvariant()
            if($evidence.project_copy.returned_sha256 -eq $evidence.project_copy.draft_sha256){throw 'Copy not updated'}
            $window.Tap(27)
            Wait-PianinoText 'Switch ready' 30 0
            $window.Tap(0x77)
            Wait-PianinoSound 'Switch open sound' 80 1
            Wait-PianinoSound 'Switch ready A/B' 81 0
            $window.Tap(0x53)
            Wait-PianinoSound 'Switch original version' 91 0
            Wait-PianinoSound 'Switch matched original version' 81 0
            $window.Tap(13)
            Wait-PianinoSound 'Switch applied original' 80 0
            if([PianinoDropProbe]::Send($child,5) -ne 1){throw 'Switch to edited project failed'}
            Wait-PianinoText 'Switch loaded saved solo' 70 2
            Wait-PianinoText 'Switch saved pitch' 71 72
            Wait-PianinoText 'Switch actual playing chart uses solo' 178 2
            Save-PianinoFrame switch-solo Ready 880 520
        }
        Close-PianinoRun Ready
        if([IO.File]::ReadAllText($copyFirst) -ne 'external revision'){throw 'Copy changed original path'}
    }
    $evidence.project_copy['checks']=$evidence.notation.checks.Count-$copyStart
    Write-Host "M1_PROJECT_COPY_PASS $($evidence.project_copy.checks) checks"
    # M1.37. Version files, sources and restore targets all belong to this run.
    # A reader independent of the list UI checks the exact project being restored.
    $historyRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Сеанс восстановления')).FullName
    $historyDir=[IO.Directory]::CreateDirectory((Join-Path $historyRoot 'Версии')).FullName
    $historySource=Join-Path $historyRoot 'Этюд.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$historySource)
    $historyDraft=Join-Path $historyRoot 'Припев.pianino'
    $historySafety=Join-Path $historyRoot 'Текущий текст.pianino'
    $historyScore=Join-Path $historyRoot 'Партия с MIDI.pianino'
    $historyStart=$evidence.notation.checks.Count
    $historyRuns=$evidence.closed_runs.Count
    $evidence['workspace']=[ordered]@{native_picker=$false;source_sha256=$evidence.notation.source_sha256}
    function Get-PianinoVersionFiles {
        [IO.Directory]::GetFiles($historyDir,'*.pnversion') | Sort-Object -Descending
    }
    function Get-PianinoVersionHash([string]$Path,[string]$ExpectedText='') {
        $raw=[IO.File]::ReadAllBytes($Path)
        if([Text.Encoding]::ASCII.GetString($raw,0,8) -ne 'PNRCOV01'){throw 'History envelope missing'}
        $length=[BitConverter]::ToInt32($raw,24)
        $offset=63+[BitConverter]::ToUInt16($raw,61)+32
        if($length -lt 1 -or $offset+$length -ne $raw.Length){throw 'History payload length changed'}
        $sha=[Security.Cryptography.SHA256]::Create()
        try{$hash=[Convert]::ToHexString($sha.ComputeHash($raw,$offset,$length))}
        finally{$sha.Dispose()}
        if($hash -ne [Convert]::ToHexString($raw,29,32)){throw 'History payload digest mismatch'}
        if($ExpectedText.Length){
            # PNPROJ06 stores the uncompiled text immediately before the project digest.
            $size=[BitConverter]::ToInt32($raw,($offset+24))
            if([Text.Encoding]::ASCII.GetString($raw,$offset,8) -ne 'PNPROJ06' -or
               [Text.Encoding]::UTF8.GetString($raw,($raw.Length-32-$size),$size) -cne $ExpectedText){
                throw 'History recovery text differs from the editor'
            }
        }
        return $hash.ToLowerInvariant()
    }
    function Select-PianinoVersion([string]$Path,[string]$Step) {
        # Extra idle checkpoints may appear between actions on a slow runner.
        $files=@(Get-PianinoVersionFiles)
        $target=[Array]::IndexOf($files,$Path)
        if($target -lt 0){throw "History $Step lost requested version"}
        Wait-PianinoText "History $Step list reflects disk" 181 $files.Count
        $window.Tap(0x24)
        for($i=0;$i -lt $target;$i++){$window.Tap(0x28)}
        Wait-PianinoText "History $Step selection" 182 $target
    }
    $historyText="; Припев 🎹`rt q [u"
    $historyStored=$historyText.Replace("`r","`n")
    $historyBytes=[Text.Encoding]::UTF8.GetByteCount($historyText)
    $historyCurrent='t [uy] p o'
    foreach($stage in 'Draft','Restore','Reopen','Layers','LayersReopen'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $historyInput=switch($stage){'Reopen'{$historyDraft} 'LayersReopen'{$historyScore} default{$historySource}}
        $historyOutput=switch($stage){'Reopen'{$historySafety} 'Layers'{$historyScore} default{$historyDraft}}
        foreach($item in @('--ci','--extended-keys',$Bank,$historyInput)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_RECOVERY_DIR']=$historyDir
        $info.Environment['PIANINO_RESTORE_PROJECT']=$historyOutput
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            [void]$info.Environment.Remove('PIANINO_RECOVERY_DIR')
            [void]$info.Environment.Remove('PIANINO_RESTORE_PROJECT')
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "History $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText "History $stage starts without dialog" 180 0
        if($stage -eq 'Draft'){
            Click-PianinoStudioNav 6
            Wait-PianinoText 'History empty studio list' 180 1
            Wait-PianinoText 'History isolated profile' 181 0
            $window.Tap(0x71)
            Wait-PianinoText 'History F2 stays in list' 180 1
            if($window.State() -ne 'Ready'){throw 'History F2 started playback'}
            $window.Tap(27)
            Click-PianinoStudioNav 4
            Wait-PianinoText 'History independent draft' 175 1
            if(@(Get-PianinoVersionFiles).Count -lt 1){throw 'History missing pre-switch snapshot'}
            $window.TypeScore($historyText)
            Wait-PianinoText 'History dirty after keyboard input' 165 0
            $window.ClickSync(240,471)
            Wait-PianinoText 'History invalid chord selected' 167 1
            Wait-PianinoText 'History bracket caret' 163 ($historyBytes-1)
            $limit=$clock.ElapsedMilliseconds+5500
            while($window.Practice(185,0) -lt 1){
                if($clock.ElapsedMilliseconds -ge $limit){throw 'History no automatic snapshot on idle'}
                Start-Sleep -Milliseconds 40
            }
            $evidence.workspace['idle_count']=$window.Practice(185,0)
            Wait-PianinoText 'History autosave leaves draft dirty' 165 0
            $window.ClickSync(390,89)
            Wait-PianinoText 'History dirty text opens list' 180 1
            $window.ClickSync(300,472)
            Wait-PianinoText 'History naming active' 183 1
            $window.Composition($true)
            $window.Tap(13)
            $window.Converted('Припев')
            $window.Composition($false)
            $window.TypeScore(' до правки')
            Wait-PianinoText 'History IME keeps naming open' 183 1
            Wait-PianinoText 'History IME cannot touch underlying text' 162 $historyBytes
            Save-PianinoFrame history-naming Ready 880 520
            $window.Letter(13,[char]13)
            Wait-PianinoText 'History name accepted' 183 0
            Wait-PianinoText 'History newest version selected' 182 0
            Wait-PianinoText 'History name saved without error' 184 0
            $namedVersion=@(Get-PianinoVersionFiles)[0]
            $namedHash=Get-PianinoVersionHash $namedVersion $historyStored
            $evidence.workspace['named_sha256']=$namedHash
            $originalVersion=[IO.File]::ReadAllBytes($namedVersion)
            if(-not [Text.Encoding]::UTF8.GetString($originalVersion,63,[BitConverter]::ToUInt16($originalVersion,61)).Contains('Припев до правки')){
                throw 'History missing Unicode version name'
            }
            Save-PianinoFrame history-named Ready 880 520
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame history-wide Ready 1280 720
            Set-PianinoClientSize 880 520
            # Keep the entire header valid. Only the selected payload changes.
            $brokenVersion=$originalVersion.Clone()
            $brokenVersion[-1]=$brokenVersion[-1] -bxor 1
            try{
                [IO.File]::WriteAllBytes($namedVersion,$brokenVersion)
                $window.ClickSync(747,472)
                Wait-PianinoText 'History corrupt payload refused' 184 1
                Wait-PianinoText 'History corrupt version keeps panel open' 180 1
                if([IO.File]::Exists($historyDraft)){throw 'History published corrupt project'}
                Save-PianinoFrame history-corrupt Ready 880 520
            }finally{[IO.File]::WriteAllBytes($namedVersion,$originalVersion)}
            $window.Tap(27)
            Wait-PianinoText 'History Esc returns to editor' 180 0
            Wait-PianinoText 'History Esc exact draft' 162 $historyBytes
            Wait-PianinoText 'History Esc exact caret' 163 ($historyBytes-1)
            Wait-PianinoText 'History Esc original selection' 167 1
            Wait-PianinoText 'History manual version leaves dirty indicator' 165 0
            $window.ClickSync(90,131)
            Wait-PianinoText 'History original undo still works' 162 ($historyBytes-1)
            $window.ClickSync(200,131)
            Wait-PianinoText 'History original redo still works' 162 $historyBytes
            $window.Tap(0x23)
            $window.TypeScore('] t')
            Wait-PianinoText 'History corrected before closing' 162 ($historyBytes+3)
            $beforeClose=@(Get-PianinoVersionFiles)
        }elseif($stage -eq 'Restore'){
            Click-PianinoStudioNav 6
            Wait-PianinoText 'History studio list after restart' 180 1
            $entries=$window.Practice(181,0)
            if($entries -lt 3){throw 'History missing switch, idle or named version'}
            $window.Tap(0x23)
            Wait-PianinoText 'History End selects oldest' 182 ($entries-1)
            $window.Tap(0x26)
            Wait-PianinoText 'History Up moves one row' 182 ($entries-2)
            Select-PianinoVersion $namedVersion 'after restart'
            [IO.File]::WriteAllText($historyDraft,'occupied')
            $window.ClickSync(747,472)
            Wait-PianinoText 'History occupied destination refused' 184 1
            Wait-PianinoText 'History conflict keeps panel open' 180 1
            if([IO.File]::ReadAllText($historyDraft) -ne 'occupied'){throw 'History overwrote occupied target'}
            Save-PianinoFrame history-occupied Ready 880 520
            [IO.File]::Delete($historyDraft)
            $window.Tap(27)
            Wait-PianinoText 'History old studio survives conflict' 70 6
            Click-PianinoStudioNav 4
            Wait-PianinoText 'History another independent draft' 175 1
            $window.TypeScore($historyCurrent)
            Wait-PianinoText 'History newer unsaved text' 162 $historyCurrent.Length
            $window.ClickSync(390,89)
            Wait-PianinoText 'History newer draft opens list' 180 1
            $window.Tap(0x74)
            Wait-PianinoText 'History F5 cannot close panel' 180 1
            Wait-PianinoText 'History F5 does not audition the draft' 43 0
            if($window.State() -ne 'Ready'){throw 'History F5 changed playback'}
            Select-PianinoVersion $namedVersion 'dirty editor'
            $window.Letter(13,[char]13)
            Wait-PianinoText 'History Enter restores and closes panel' 180 0
            $safetyVersion=@(Get-PianinoVersionFiles)[0]
            $safetyHash=Get-PianinoVersionHash $safetyVersion $historyCurrent
            $evidence.workspace['protected_sha256']=$safetyHash
            if($safetyHash -eq $namedHash){throw 'History lost newer state before restore'}
        }elseif($stage -eq 'Layers'){
            $window.Tap(0x45)
            $window.ClickSync(430,398)
            Wait-PianinoText 'History MIDI projection' 160 1
            $window.TypeScore('t u ')
            $window.ClickSync(757,471)
            Wait-PianinoText 'History applied projection' 70 8
            Wait-PianinoText 'History retained MIDI layer' 161 1
            $window.ClickSync(430,398)
            Wait-PianinoText 'History projected text reopened' 160 1
            $window.ClickSync(109,170)
            $window.TypeScore("; Кода 🎹`r")
            $layerBytes=$window.Practice(162,0)
            $layerCaret=$window.Practice(163,0)
            $window.ClickSync(390,89)
            Wait-PianinoText 'History layers open version panel' 180 1
            $window.ClickSync(300,472)
            Wait-PianinoText 'History layers naming' 183 1
            $window.TypeScore('Партия и исходник')
            $window.Tap(13)
            Wait-PianinoText 'History layers named' 183 0
            Wait-PianinoText 'History layers newest row' 182 0
            $layerHash=Get-PianinoVersionHash (@(Get-PianinoVersionFiles)[0])
            $window.ClickSync(747,472)
            Wait-PianinoText 'History layers restored by mouse' 180 0
        }
        if($stage -in 'Restore','Reopen'){
            Wait-PianinoText "History $stage standalone draft" 175 1
            Wait-PianinoText "History $stage no Enter leakage" 162 $historyBytes
            Wait-PianinoText "History $stage caret" 163 ($historyBytes-1)
            Wait-PianinoText "History $stage selected bracket" 167 1
            Wait-PianinoText "History $stage exact syntax error" 164 ($historyBytes-2)
            Wait-PianinoText "History $stage clean restored file" 165 1
            Wait-PianinoText "History $stage no audition" 43 0
            if((Get-FileHash -LiteralPath $historyDraft).Hash -ne $namedHash){throw 'History named project differs'}
            if($stage -eq 'Restore'){
                Save-PianinoFrame history-restored Ready 880 520
            }else{
                $window.ClickSync(390,89)
                Wait-PianinoText 'History restored draft can open history' 180 1
                Select-PianinoVersion $safetyVersion 'protected text'
                $window.ClickSync(747,472)
                Wait-PianinoText 'History newer text brought back' 180 0
                Wait-PianinoText 'History protected text length' 162 $historyCurrent.Length
                Wait-PianinoText 'History protected text caret' 163 $historyCurrent.Length
                Wait-PianinoText 'History protection keeps new path clean' 165 1
                if((Get-FileHash -LiteralPath $historySafety).Hash -ne $safetyHash -or
                   (Get-FileHash -LiteralPath $historyDraft).Hash -ne $namedHash){throw 'History recovery replaced another version'}
            }
        }elseif($stage -in 'Layers','LayersReopen'){
            Wait-PianinoText "History $stage editor reopened" 160 1
            Wait-PianinoText "History $stage attached to MIDI" 175 0
            Wait-PianinoText "History $stage exact draft" 162 $layerBytes
            Wait-PianinoText "History $stage exact cursor" 163 $layerCaret
            Wait-PianinoText "History $stage last applied notes" 70 8
            Wait-PianinoText "History $stage source still available" 161 1
            Wait-PianinoText "History $stage no playback" 43 0
            if((Get-FileHash -LiteralPath $historyScore).Hash -ne $layerHash){throw 'History changed layered project'}
            if($stage -eq 'LayersReopen'){
                Save-PianinoFrame history-layers Ready 880 520
                $window.Tap(27)
                $window.Tap(0x49)
                $historyMidi=[IO.Path]::ChangeExtension($historyScore,'original.mid')
                $returned=(Get-FileHash -LiteralPath $historyMidi).Hash.ToLowerInvariant()
                if($returned -ne $evidence.notation.source_sha256){throw 'History original MIDI changed'}
                $evidence.workspace['exported_midi_sha256']=$returned
                $evidence.workspace['layers_sha256']=$layerHash
                $window.Tap(0x52)
                Wait-PianinoText 'History return to original six notes' 70 6
            }
        }
        Close-PianinoRun Ready
        if($stage -eq 'Draft'){
            $latest=@(Get-PianinoVersionFiles)[0]
            if($latest -in $beforeClose){throw 'History dirty close lost final correction'}
            $evidence.workspace['close_sha256']=Get-PianinoVersionHash $latest ($historyStored+'] t')
            if($evidence.workspace.close_sha256 -eq $namedHash){throw 'History close captured stale draft'}
        }
        if((Get-FileHash -LiteralPath $historySource).Hash -ne $evidence.notation.source_sha256){throw 'History source modified'}
    }
    $evidence.workspace['checks']=$evidence.notation.checks.Count-$historyStart
    $evidence.workspace['clean_exits']=$evidence.closed_runs.Count-$historyRuns
    Write-Host "M1_HISTORY_PASS $($evidence.workspace.checks) checks, $($evidence.workspace.clean_exits) clean exits"

    # M1.39. Exercise both folder and multi-file intake in three independent
    # children. No test source ever points to the installed song collection.
    $libRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Проверка библиотеки')).FullName
    $libIndex=[IO.Directory]::CreateDirectory((Join-Path $libRoot 'Индекс')).FullName
    $libManifest=Join-Path $libIndex 'music.pnlib'
    $libFolder=[IO.Directory]::CreateDirectory((Join-Path $libRoot 'Мои композиции')).FullName
    $libMidi=Join-Path $libFolder '01 Этюд.mid'
    $libLegacy=Join-Path $libFolder '02 Архив.autoplay'
    $libText=Join-Path $libFolder '03 Буквы.txt'
    $libDuplicate=Join-Path $libFolder '04 Архив дубль.autoplay'
    $libValid=Join-Path $libRoot '05 Новинка.mid'
    $libInvalid=Join-Path $libRoot '06 Повреждение.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$libMidi)
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$libLegacy)
    [IO.File]::Copy($libLegacy,$libDuplicate)
    $libNotation="; Фраза 🎹`r`nt [uy] p"
    [IO.File]::WriteAllText($libText,$libNotation,[Text.UTF8Encoding]::new($false))
    [IO.File]::Copy((Join-Path $fixtureDir 'p06-dusk.mid'),$libValid)
    [IO.File]::WriteAllBytes($libInvalid,[byte[]](77,84,104,100,0,0,0,6,0))
    $libChecks=$evidence.notation.checks.Count
    $libRuns=$evidence.closed_runs.Count
    $libHashes=[ordered]@{}
    foreach($path in @($libMidi,$libLegacy,$libText,$libDuplicate,$libValid,$libInvalid)){
        $libHashes[[IO.Path]::GetRelativePath($libRoot,$path)]=(Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()
    }
    $evidence['library']=[ordered]@{source_sha256=$libHashes;native_picker=$false;folder_files=4;distinct=3}
    function Get-PianinoLibraryHash {
        (Get-FileHash -LiteralPath $libManifest).Hash.ToLowerInvariant()
    }
    function Test-PianinoLibrarySources {
        foreach($source in $libHashes.Keys){
            if((Get-FileHash -LiteralPath (Join-Path $libRoot $source)).Hash -ne $libHashes[$source]){
                throw "Library changed source $source"
            }
        }
    }
    function Open-PianinoLibrary([string]$Step) {
        Click-PianinoStudioNav 3
        Wait-PianinoText "Library $Step panel open" 190 1
        Wait-PianinoText "Library $Step no pending import" 198 0
    }
    function Find-PianinoLibraryRow([string]$Step,[string]$Query) {
        $window.ClickSync(340,94)
        $window.TypeScore($Query)
        Wait-PianinoText "Library $Step single match" 192 1
        $window.ClickSync(230,170)
        Wait-PianinoText "Library $Step single selection" 193 1
        Wait-PianinoText "Library $Step visible focus" 194 0
    }
    foreach($stage in 'Import','Undo','Atomic'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$Midi)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_LIBRARY_DIR']=$libIndex
        $info.Environment['PIANINO_LIBRARY_INPUT']=if($stage -eq 'Atomic'){$libValid+';'+$libInvalid}else{$libFolder}
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            [void]$info.Environment.Remove('PIANINO_LIBRARY_DIR')
            [void]$info.Environment.Remove('PIANINO_LIBRARY_INPUT')
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Library $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $libOldNotes=$window.Practice(70,0)
        Open-PianinoLibrary $stage
        if($stage -eq 'Import'){
            Wait-PianinoText 'Library private index is empty' 191 0
            Save-PianinoFrame library-empty Ready 880 520
            $window.ClickSync(108,94)
            Wait-PianinoText 'Library three distinct inputs' 191 3
            Wait-PianinoText 'Library folder validation completed' 198 0
            Wait-PianinoText 'Library all formats visible' 192 3
            Wait-PianinoText 'Library import did not switch score' 70 $libOldNotes
            Save-PianinoFrame library-import Ready 880 520
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame library-wide Ready 1280 720
            Set-PianinoClientSize 880 520
            $firstHash=Get-PianinoLibraryHash
            $firstWrite=[IO.File]::GetLastWriteTimeUtc($libManifest)
            $window.ClickSync(108,94)
            Wait-PianinoText 'Library duplicate batch finished' 198 0
            Wait-PianinoText 'Library no duplicate rows' 191 3
            if((Get-PianinoLibraryHash) -ne $firstHash -or [IO.File]::GetLastWriteTimeUtc($libManifest) -ne $firstWrite){
                throw 'Library identical import rewrote the index'
            }
            $evidence.library['unchanged_on_duplicate']=$true
            $window.ClickSync(230,170)
            Wait-PianinoText 'Library first row focused' 194 0
            $window.ClickSync(328,472)
            Wait-PianinoText 'Library rename starts' 199 1
            $window.TypeScore('Янтарный вальс')
            Save-PianinoFrame library-rename Ready 880 520
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Library rename committed' 199 0
            Wait-PianinoText 'Library rename did not open file' 190 1
            Test-PianinoLibrarySources
            # The renamed first MIDI is now after the two numbered titles.
            $window.ClickSync(775,94)
            Wait-PianinoText 'Library sort keeps focus on same song' 194 2
            $window.ClickSync(230,250)
            Wait-PianinoText 'Library last sorted row focused' 194 2
            $window.ClickSync(205,472)
            Wait-PianinoText 'Library one favorite' 195 1
            $window.ClickSync(625,94)
            Wait-PianinoText 'Library favorites filter' 192 1
            $window.ClickSync(340,94)
            $window.TypeScore('янтарный')
            Wait-PianinoText 'Library sorted favorite is renamed MIDI' 192 1
            Save-PianinoFrame library-favorite Ready 880 520
            $window.TypeScore('zzz')
            Wait-PianinoText 'Library unmatched phrase' 192 0
            Wait-PianinoText 'Library empty result clears hidden selections' 193 0
            $window.Tap(27)
            Wait-PianinoText 'Library Esc retains favorites' 192 1
            $window.ClickSync(625,94)
            Wait-PianinoText 'Library both filters removed' 192 3
            $selectionHash=Get-PianinoLibraryHash
            $selectionWrite=[IO.File]::GetLastWriteTimeUtc($libManifest)
            $window.ClickSync(55,130)
            Wait-PianinoText 'Library select all visible songs' 193 3
            Save-PianinoFrame library-selected Ready 880 520
            $window.ClickSync(335,130)
            Wait-PianinoText 'Library inactive reset retains selected group' 193 3
            $window.ClickSync(775,94)
            Wait-PianinoText 'Library group survives return to insertion order' 193 3
            $window.ClickSync(55,130)
            Wait-PianinoText 'Library second select all clears group' 193 0
            foreach($term in 'янтарный','архив'){
                $window.ClickSync(340,94)
                $window.TypeScore($term)
                Wait-PianinoText "Library single result for $term" 192 1
                $window.ClickSync(625,94)
                $shown=[int]($term -eq 'янтарный')
                Wait-PianinoText "Library favorites intersect search for $term" 192 $shown
                Wait-PianinoText "Library only visible selection for $term" 193 $shown
                $window.ClickSync(55,130)
                Wait-PianinoText "Library uncheck visible only for $term" 193 0
                $window.ClickSync(55,130)
                Wait-PianinoText "Library recheck visible only for $term" 193 $shown
                $window.ClickSync(335,130)
                Wait-PianinoText "Library one click clears both filters for $term" 192 3
                Wait-PianinoText "Library one selection after clearing $term" 193 1
            }
            # In insertion order the renamed MIDI is first, alphabetically last.
            $window.ClickSync(230,170)
            $window.ClickSync(775,94)
            Wait-PianinoText 'Library alphabetical order restored' 194 2
            Wait-PianinoText 'Library selection intact after sorting' 193 1
            if((Get-PianinoLibraryHash) -ne $selectionHash -or [IO.File]::GetLastWriteTimeUtc($libManifest) -ne $selectionWrite){
                throw 'Library selection or filtering rewrote the index'
            }
            $beforeRemoval=Get-PianinoLibraryHash
            if($beforeRemoval -eq $firstHash){throw 'Library title and favorite were not saved'}
            $evidence.library['before_removal_sha256']=$beforeRemoval
            $window.ClickSync(230,170)
            $window.ClickSync(55,210)
            Wait-PianinoText 'Library two selected rows' 193 2
            $window.ClickSync(452,472)
            Wait-PianinoText 'Library removal requires confirmation' 191 3
            if((Get-PianinoLibraryHash) -ne $beforeRemoval){throw 'Library removed rows without confirmation'}
            Save-PianinoFrame library-confirm Ready 880 520
            $window.ClickSync(452,472)
            Wait-PianinoText 'Library removed exactly two' 191 1
            Wait-PianinoText 'Library undo available' 196 1
            $evidence.library['removed_sha256']=Get-PianinoLibraryHash
            if($evidence.library.removed_sha256 -eq $beforeRemoval){throw 'Library removal did not persist'}
            Test-PianinoLibrarySources
            $window.ClickSync(90,472)
            Wait-PianinoText 'Library back to original studio' 190 0
            Wait-PianinoText 'Library original studio intact' 70 $libOldNotes
        }elseif($stage -eq 'Undo'){
            Wait-PianinoText 'Library removal persisted' 191 1
            Wait-PianinoText 'Library undo after restart' 196 1
            $window.ClickSync(583,472)
            Wait-PianinoText 'Library both rows restored' 191 3
            Wait-PianinoText 'Library favorites preserved' 195 1
            Wait-PianinoText 'Library restored all rows visible' 192 3
            $evidence.library['after_undo_sha256']=Get-PianinoLibraryHash
            if($evidence.library.after_undo_sha256 -ne $beforeRemoval){throw 'Library undo changed IDs, titles or base order'}
            Save-PianinoFrame library-undo Ready 880 520
            # Only alter a disposable copy, while the list is open. Put the
            # original file back before retrying, including on assertion failure.
            foreach($fault in 'Missing','Changed'){
                Find-PianinoLibraryRow $fault 'янтарный'
                $held=Join-Path $libRoot 'Отложенная копия.mid'
                [IO.File]::Move($libMidi,$held)
                try{
                    if($fault -eq 'Changed'){[IO.File]::Copy($libValid,$libMidi)}
                    $window.ClickSync(755,472)
                    Wait-PianinoText "Library $fault refuses stale open" 197 1
                    Wait-PianinoText "Library $fault retains panel" 190 1
                    Wait-PianinoText "Library $fault retains index" 191 3
                    Wait-PianinoText "Library $fault retains original music" 70 $libOldNotes
                    if((Get-PianinoLibraryHash) -ne $beforeRemoval){throw "Library $fault changed index without confirmation"}
                    if($fault -eq 'Changed'){Save-PianinoFrame library-changed Ready 880 520}
                }finally{
                    if($fault -eq 'Changed' -and [IO.File]::Exists($libMidi)){[IO.File]::Delete($libMidi)}
                    [IO.File]::Move($held,$libMidi)
                }
                $window.ClickSync(90,472)
                Wait-PianinoText "Library $fault can leave" 190 0
                Open-PianinoLibrary "after $fault"
            }
            Find-PianinoLibraryRow 'alias survived restart' 'вальс'
            $window.Tap(13)
            Wait-PianinoText 'Library Enter opened selected MIDI' 190 0
            Wait-PianinoText 'Library six original notes' 70 6
            Wait-PianinoText 'Library selected MIDI actual playback chart' 178 6
            Wait-PianinoText 'Library no implicit playback' 43 0
            Save-PianinoFrame library-opened Ready 880 520
        }else{
            Wait-PianinoText 'Library restored rows persisted' 191 3
            Wait-PianinoText 'Library favorite persisted' 195 1
            $window.ClickSync(108,94)
            Wait-PianinoText 'Library invalid batch reports error' 197 1
            Wait-PianinoText 'Library invalid batch returned from worker' 198 0
            Wait-PianinoText 'Library valid prefix not committed' 191 3
            Wait-PianinoText 'Library rejection preserves original studio' 70 $libOldNotes
            $evidence.library['after_rejection_sha256']=Get-PianinoLibraryHash
            if($evidence.library.after_rejection_sha256 -ne $beforeRemoval){throw 'Library rejection modified the index'}
            Save-PianinoFrame library-rejected Ready 880 520
            Wait-PianinoText 'Library import error shown in Russian without technical English' 200 1
            $window.ClickSync(340,94)
            $window.TypeScore('Новинка')
            Wait-PianinoText 'Library valid prefix not searchable' 192 0
            $window.Tap(27)
            Wait-PianinoText 'Library Esc after invalid batch' 192 3
            Find-PianinoLibraryRow 'legacy sheet' 'архив'
            $window.ClickSync(755,472)
            Wait-PianinoText 'Library legacy sheet opened' 190 0
            Wait-PianinoText 'Library legacy attacks' 70 2
            Wait-PianinoText 'Library legacy pitch' 71 60
            Open-PianinoLibrary 'from legacy'
            Find-PianinoLibraryRow 'plain text' 'буквы'
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Library plain text opens editor' 190 0
            Wait-PianinoText 'Library independent text' 175 1
            Wait-PianinoText 'Library no extra Enter in notation' 162 ([Text.Encoding]::UTF8.GetByteCount($libNotation))
            Wait-PianinoText 'Library unchanged text at start' 163 0
            Wait-PianinoText 'Library imported text clean' 165 1
            $window.Tap(27)
            Wait-PianinoText 'Library Esc returns to prior sheet' 70 2
            Wait-PianinoText 'Library editor closed cleanly' 160 0
            Open-PianinoLibrary 'after rejected batch'
            Wait-PianinoText 'Library no partial commit after reopening' 191 3
            $window.Tap(27)
            Wait-PianinoText 'Library escape closes list' 190 0
        }
        Close-PianinoRun Ready
        Test-PianinoLibrarySources
    }
    $evidence.library['checks']=$evidence.notation.checks.Count-$libChecks
    $evidence.library['clean_exits']=$evidence.closed_runs.Count-$libRuns
    Write-Host "M1_LIBRARY_PASS $($evidence.library.checks) checks, $($evidence.library.clean_exits) clean exits"


    # M1.51. Use fresh child processes, isolated libraries and the same
    # release executable and sensor checks as the other library scenarios.
    . "$PSScriptRoot/library_dialog.ps1"
    . "$PSScriptRoot/library_choice.ps1"
    . "$PSScriptRoot/library_drop.ps1"
    Test-PianinoLibraryDrop
    Test-PianinoLibraryChoice
    . "$PSScriptRoot/library_covers.ps1"
    Test-PianinoLibraryCovers
    . "$PSScriptRoot/library_online.ps1"
    Test-PianinoLibraryOnline
    . "$PSScriptRoot/library_reference.ps1"
    Test-PianinoPublicReference

    # M1.41. Four launches share only this test library and its queue.
    $qRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Проверка очереди')).FullName
    $qIndex=[IO.Directory]::CreateDirectory((Join-Path $qRoot 'Индекс')).FullName
    $qFolder=[IO.Directory]::CreateDirectory((Join-Path $qRoot 'Композиции')).FullName
    $qVersions=[IO.Directory]::CreateDirectory((Join-Path $qRoot 'Защита')).FullName
    $qSources=[ordered]@{
        '01 Этюд.mid'='t10-chords.mid'
        '02 Закат.mid'='p06-dusk.mid'
        '03 Архив.autoplay'='t08-tail.autoplay'
    }
    $qHashes=[ordered]@{}
    foreach($name in $qSources.Keys){
        $source=Join-Path $fixtureDir $qSources[$name]
        [IO.File]::Copy($source,(Join-Path $qFolder $name))
        $qHashes[$name]=(Get-FileHash -LiteralPath $source).Hash.ToLowerInvariant()
    }
    $qChecks=$evidence.notation.checks.Count
    $qRuns=$evidence.closed_runs.Count
    $qStudioHash=(Get-FileHash -LiteralPath $Midi).Hash
    $evidence['queue']=[ordered]@{source_sha256=$qHashes;order=@(3,1,2)}
    function Test-PianinoQueueOrder([string]$Step,[int[]]$Ids){
        Wait-PianinoText "Queue $Step length" 211 $Ids.Length
        for($i=0;$i -lt $Ids.Length;$i++){
            Wait-PianinoText "Queue $Step row $($i+1)" (220+$i) $Ids[$i]
        }
    }
    foreach($stage in 'Build','Resume','Offline','Remap'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $info.ArgumentList.Add('--ci')
        if($stage -eq 'Remap'){
            $keyProfile='F6,F4,F3'
            $info.ArgumentList.Add('--keys')
            $info.ArgumentList.Add($keyProfile)
        }
        foreach($item in @($Bank,$Midi)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_RECOVERY_DIR']=$qVersions
        $info.Environment['PIANINO_LIBRARY_DIR']=$qIndex
        $info.Environment['PIANINO_LIBRARY_INPUT']=$qFolder
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            [void]$info.Environment.Remove('PIANINO_RECOVERY_DIR')
            [void]$info.Environment.Remove('PIANINO_LIBRARY_DIR')
            [void]$info.Environment.Remove('PIANINO_LIBRARY_INPUT')
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Queue $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $qOldNotes=$window.Practice(70,0)
        $qOldPitch=$window.Practice(71,0)
        $qOldChart=$window.Practice(178,0)
        Click-PianinoStudioNav 3
        Wait-PianinoText "Queue $stage library" 190 1
        if($stage -eq 'Build'){
            Wait-PianinoText 'Queue fresh catalog' 191 0
            Wait-PianinoText 'Queue initially empty' 211 0
            $window.ClickSync(108,94)
            Wait-PianinoText 'Queue imported three songs' 191 3
            Wait-PianinoText 'Queue import complete' 198 0
            $qCatalogHash=(Get-FileHash -LiteralPath (Join-Path $qIndex 'music.pnlib')).Hash
            $window.ClickSync(230,250)
            $window.ClickSync(530,32)
            Wait-PianinoText 'Queue first append stays in library' 210 0
            Wait-PianinoText 'Queue first append' 211 1
            $window.ClickSync(230,210)
            $window.ClickSync(530,32)
            Wait-PianinoText 'Queue second append' 211 2
            $window.ClickSync(530,32)
            Wait-PianinoText 'Queue duplicate skipped' 211 2
        }
        Wait-PianinoText "Queue $stage catalog intact" 191 3
        $window.ClickSync(735,32)
        Wait-PianinoText "Queue $stage view" 210 1
        Wait-PianinoText "Queue $stage opens without playback" 215 0
        Wait-PianinoText "Queue $stage healthy" 219 0
        Wait-PianinoText "Queue $stage duration scan done" 224 1
        $qCount=if($stage -in 'Build','Remap'){2}else{3}
        Wait-PianinoText "Queue $stage durations available" 225 $qCount
        $qMillis=$window.Practice(226,0)
        if($qMillis -le 7000){throw "Queue $stage implausible total $qMillis ms"}
        $evidence.queue["duration_ms_$stage"]=$qMillis
        if($stage -eq 'Build'){
            Test-PianinoQueueOrder 'append' @(3,2)
            $window.ClickSync(230,170)
            Wait-PianinoText 'Queue selected legacy' 214 3
            Wait-PianinoText 'Queue initial speed' 218 100
            $window.ClickSync(415,94)
            Wait-PianinoText 'Queue slower legacy' 218 95
            $window.ClickSync(230,210)
            Wait-PianinoText 'Queue separate MIDI speed' 218 100
            $window.ClickSync(230,170)
            $window.Tap(0x71)
            Wait-PianinoText 'Queue F2 plays' 215 2
            Wait-PianinoText 'Queue current legacy' 212 3
            Wait-PianinoText 'Queue studio protected before playback' 227 1
            $qSnapshots=[IO.Directory]::GetFiles($qVersions,'*.pnversion')
            if($qSnapshots.Length -ne 1 -or [IO.File]::ReadAllBytes($qSnapshots[0])[28] -ne 2){throw 'Missing studio protection on first play'}
            $evidence.queue['protected_sha256']=(Get-FileHash -LiteralPath $qSnapshots[0]).Hash.ToLowerInvariant()
            Start-Sleep -Milliseconds 650
            $window.Tap(0x72)
            Wait-PianinoText 'Queue F3 pauses' 215 3
            Wait-PianinoText 'Queue paused beyond start' 213 1
            $qPaused=$window.Practice(223,0)
            if($qPaused -le 0){throw 'Queue pause lost the source frame'}
            $evidence.queue['paused_frame']=$qPaused
            Save-PianinoFrame queue-paused Ready 880 520
            $window.ClickSync(95,472)
            Wait-PianinoText 'Queue back from pause' 210 0
            Wait-PianinoText 'Queue back keeps library' 190 1
            Wait-PianinoText 'Queue back stops player' 215 4
            $window.ClickSync(230,170)
            $window.ClickSync(390,32)
            Wait-PianinoText 'Queue play next stays in library' 210 0
            Wait-PianinoText 'Queue insert length' 211 3
            $window.ClickSync(735,32)
            Wait-PianinoText 'Queue reopen after insert' 210 1
            Test-PianinoQueueOrder 'insert after current' @(3,1,2)
            Wait-PianinoText 'Queue insert preserves current' 212 3
            Wait-PianinoText 'Queue insert preserves frame' 223 $qPaused
            Wait-PianinoText 'Queue default repeat off' 216 0
            $window.ClickSync(100,94)
            Wait-PianinoText 'Queue repeat one' 216 1
            $window.ClickSync(100,94)
            Wait-PianinoText 'Queue repeat all' 216 2
            Wait-PianinoText 'Queue duration scan after insert' 224 1
            Save-PianinoFrame queue-order Ready 880 520
            Set-PianinoClientSize 1280 720
            Save-PianinoFrame queue-wide Ready 1280 720
            Set-PianinoClientSize 880 520
            $window.ClickSync(260,94)
            Wait-PianinoText 'Queue shuffle on' 217 1
            Wait-PianinoText 'Queue shuffle starts at current' 220 3
            $qShuffled=@(3,$window.Practice(221,0),$window.Practice(222,0))
            if(($qShuffled | Sort-Object) -join ',' -ne '1,2,3'){throw 'Queue shuffle lost or duplicated songs'}
            if(($qShuffled -join ',') -eq '3,1,2'){throw 'Queue shuffle left both movable items unchanged'}
            $evidence.queue['shuffled']=$qShuffled
        }elseif($stage -eq 'Resume'){
            Wait-PianinoText 'Queue persisted shuffle' 217 1
            Test-PianinoQueueOrder 'persisted shuffle' $qShuffled
            $window.ClickSync(260,94)
            Wait-PianinoText 'Queue shuffle off' 217 0
            Test-PianinoQueueOrder 'restored order' @(3,1,2)
            Wait-PianinoText 'Queue persisted repeat' 216 2
            Wait-PianinoText 'Queue persisted current' 212 3
            Wait-PianinoText 'Queue selected restored current' 214 3
            Wait-PianinoText 'Queue persisted exact source frame' 223 $qPaused
            $window.ClickSync(230,170)
            Wait-PianinoText 'Queue persisted speed' 218 95
            $window.ClickSync(780,472)
            Wait-PianinoText 'Queue explicit resume' 215 2
            Start-Sleep -Milliseconds 160
            $window.ClickSync(615,472)
            Wait-PianinoText 'Queue pause button' 215 3
            $qResumed=$window.Practice(223,0)
            if($qResumed -le $qPaused){throw "Queue resumed from start or stalled ($qPaused to $qResumed)"}
            $evidence.queue['resumed_frame']=$qResumed
            $window.ClickSync(615,472)
            Wait-PianinoText 'Queue continue button' 215 2
            $window.Tap(0x73)
            Wait-PianinoText 'Queue F4 stops' 215 4
            Wait-PianinoText 'Queue F4 resets frame' 223 0
            $window.ClickSync(550,94)
            Wait-PianinoText 'Queue faster legacy' 218 100
            Wait-PianinoText 'Queue duration recalculated' 224 1
            Wait-PianinoText 'Queue duration count after speed change' 225 3
            $qNormalMillis=$window.Practice(226,0)
            if($qNormalMillis -ge $qMillis){throw 'Queue total duration did not fall at higher speed'}
            $evidence.queue['duration_ms_normal']=$qNormalMillis
            # Only the middle copy disappears. Both directions must skip it.
            $qMiddle=Join-Path $qFolder '01 Этюд.mid'
            $qHeld=Join-Path $qRoot '01 Этюд.mid'
            [IO.File]::Move($qMiddle,$qHeld)
            try{
                $window.ClickSync(355,472)
                Wait-PianinoText 'Queue next skips missing middle' 212 2
                Wait-PianinoText 'Queue next plays available MIDI' 215 2
                # TZ 11.5: active playback is independent of the selected row.
                Wait-PianinoText 'Queue next preserves selected legacy row' 214 3
                $window.ClickSync(230,472)
                Wait-PianinoText 'Queue previous skips missing middle' 212 3
                Wait-PianinoText 'Queue previous plays legacy' 215 2
                Wait-PianinoText 'Queue previous preserves selected legacy row' 214 3
                $window.ClickSync(485,472)
                Wait-PianinoText 'Queue stop button stops' 215 4
                Wait-PianinoText 'Queue stop button resets frame' 223 0
            }finally{[IO.File]::Move($qHeld,$qMiddle)}
            # The restored short study must finish on the real player clock.
            # No input between the two tracks, including artificial timer ticks.
            $window.ClickSync(230,210)
            Wait-PianinoText 'Queue select short study' 214 1
            $window.ClickSync(780,472)
            Wait-PianinoText 'Queue short study starts' 212 1
            Wait-PianinoText 'Queue short study playing' 215 2
            $qStarted=$clock.ElapsedMilliseconds
            Wait-PianinoText 'Queue natural advance to next MIDI' 212 2
            Wait-PianinoText 'Queue following MIDI playing' 215 2
            $evidence.queue['natural_transition_ms']=$clock.ElapsedMilliseconds-$qStarted
            Wait-PianinoText 'Queue natural advance preserves selected short study' 214 1
            $window.ClickSync(485,472)
            Wait-PianinoText 'Queue stop after automatic advance' 215 4
            $window.ClickSync(230,170)
            $window.ClickSync(780,472)
            Wait-PianinoText 'Queue play before Escape' 215 2
            Start-Sleep -Milliseconds 220
        }elseif($stage -eq 'Offline'){
            Test-PianinoQueueOrder 'before offline check' @(3,1,2)
            Wait-PianinoText 'Queue total after restart' 226 $qNormalMillis
            Wait-PianinoText 'Queue Escape saved same track' 212 3
            Wait-PianinoText 'Queue Escape saved exact frame' 223 $qExitFrame
            Wait-PianinoText 'Queue repeat all while offline' 216 2
            try{
                foreach($name in $qSources.Keys){
                    [IO.File]::Move((Join-Path $qFolder $name),(Join-Path $qRoot $name))
                }
                $window.ClickSync(355,472)
                Wait-PianinoText 'Queue all missing reports failure' 219 1
                Wait-PianinoText 'Queue all missing stops in error' 215 6
                Test-PianinoQueueOrder 'all missing retains entries' @(3,1,2)
                Wait-PianinoText 'Queue refreshes missing durations' 224 1
                Wait-PianinoText 'Queue all missing clears stale availability' 225 0
                Save-PianinoFrame queue-unavailable Ready 880 520
            }finally{
                foreach($name in $qSources.Keys){
                    $held=Join-Path $qRoot $name
                    if([IO.File]::Exists($held)){[IO.File]::Move($held,(Join-Path $qFolder $name))}
                }
            }
            $window.ClickSync(100,94)
            Wait-PianinoText 'Queue repeat off again' 216 0
            $window.ClickSync(230,210)
            Wait-PianinoText 'Queue select for removal' 214 1
            $window.ClickSync(745,94)
            Test-PianinoQueueOrder 'remove only selected' @(3,2)
        }else{
            Test-PianinoQueueOrder 'removal survives restart' @(3,2)
            Wait-PianinoText 'Queue original pair duration restored' 226 $evidence.queue.duration_ms_Build
            Wait-PianinoText 'Queue repeat off persists' 216 0
            $window.ClickSync(230,170)
            $window.Tap(0x71)
            Start-Sleep -Milliseconds 175
            Wait-PianinoText 'Queue unassigned F2 ignored' 215 0
            $window.ClickSync(780,472)
            $window.ClickSync(485,472)
            Start-Sleep -Milliseconds 230
            Wait-PianinoText 'Queue late read cannot restart after Stop' 215 4
            $window.Tap(0x75)
            Wait-PianinoText 'Queue remapped F6 plays' 215 2
            $window.Tap(0x73)
            Wait-PianinoText 'Queue remapped F4 pauses' 215 3
            $window.Tap(0x72)
            Wait-PianinoText 'Queue remapped F3 stops' 215 4
            Wait-PianinoText 'Queue remapped stop resets position' 223 0
        }
        $window.Tap(27)
        Wait-PianinoText "Queue $stage Escape leaves queue" 210 0
        Wait-PianinoText "Queue $stage Escape returns to library" 190 1
        Wait-PianinoText "Queue $stage Escape stops player" 215 4
        if($stage -eq 'Resume'){
            Wait-PianinoText 'Queue Escape preserves playback position' 213 1
            $qExitFrame=$window.Practice(223,0)
            if($qExitFrame -le 0){throw 'Queue Escape did not capture a frame'}
            $evidence.queue['escape_frame']=$qExitFrame
        }
        Wait-PianinoText "Queue $stage library still complete" 191 3
        $window.ClickSync(90,472)
        Wait-PianinoText "Queue $stage exits library" 190 0
        Wait-PianinoState Ready "Queue $stage studio restored"
        Wait-PianinoText "Queue $stage studio attacks" 70 $qOldNotes
        Wait-PianinoText "Queue $stage studio pitch" 71 $qOldPitch
        Wait-PianinoText "Queue $stage studio chart" 178 $qOldChart
        Wait-PianinoText "Queue $stage no audition" 43 0
        Close-PianinoRun Ready
        if((Get-FileHash -LiteralPath $Midi).Hash -ne $qStudioHash){throw "Queue $stage rewrote studio MIDI"}
        if((Get-FileHash -LiteralPath (Join-Path $qIndex 'music.pnlib')).Hash -ne $qCatalogHash){
            throw "Queue $stage changed the library index"
        }
        foreach($name in $qSources.Keys){
            if((Get-FileHash -LiteralPath (Join-Path $qFolder $name)).Hash -ne $qHashes[$name]){
                throw "Queue $stage changed source $name"
            }
        }
    }
    $keyProfile='F2,F3,F4'
    $evidence.queue['checks']=$evidence.notation.checks.Count-$qChecks
    $evidence.queue['clean_exits']=$evidence.closed_runs.Count-$qRuns
    Write-Host "M1_QUEUE_PASS $($evidence.queue.checks) checks, $($evidence.queue.clean_exits) clean exits"


    # M1.42. Reuse the three unchanged queue fixtures, never its index.
    $keyProfile='F2,F3,F4'
    $metaIndex=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Сведения о музыке')).FullName
    $metaPath=Join-Path $metaIndex 'music.pnlib'
    $metaChecks=$evidence.notation.checks.Count
    $metaRuns=$evidence.closed_runs.Count
    $evidence['metadata']=[ordered]@{source_sha256=$qHashes}
    function Get-PianinoMetaHash {
        (Get-FileHash -LiteralPath $metaPath).Hash.ToLowerInvariant()
    }
    function Open-PianinoMeta([string]$Step,[int]$Count=2){
        # Select nonadjacent rows, with the keyboard cursor on the last one.
        $window.ClickSync(230,170)
        if($Count -eq 2){$window.ClickSync(55,250)}
        Wait-PianinoText "Meta $Step marked" 193 $Count
        $window.ClickSync(510,130)
        Wait-PianinoText "Meta $Step details" 230 1
        Wait-PianinoText "Meta $Step whole selection captured" 235 $Count
        Wait-PianinoText "Meta $Step no pending input" 231 0
    }
    function Set-PianinoMeta([string]$Step,[int]$X,[string]$Value='',[int]$Count=2){
        Open-PianinoMeta $Step $Count
        $window.ClickSync($X,472)
        if($X -ne 775){
            Wait-PianinoText "Meta $Step input opens" 231 1
            if($Value.Length){$window.TypeScore($Value)}
            $window.Letter(13,[char]13)
        }
        Wait-PianinoText "Meta $Step applied" 230 0
        Wait-PianinoText "Meta $Step still in library" 190 1
        Wait-PianinoText "Meta $Step one row selected" 193 1
    }
    function Find-PianinoMeta([string]$Step,[string]$Term,[int]$Count){
        $window.ClickSync(340,94)
        $window.TypeScore($Term)
        Wait-PianinoText "Meta $Step results" 192 $Count
        Wait-PianinoText "Meta $Step visible selection only" 193 ([int]($Count -gt 0))
    }
    function Reset-PianinoMeta([string]$Step){
        $window.ClickSync(335,130)
        Wait-PianinoText "Meta $Step pending filter cleared" 234 0
        Wait-PianinoText "Meta $Step all rows visible" 192 3
        Wait-PianinoText "Meta $Step one visible selection" 193 1
    }
    foreach($stage in 'Edit','Remove','Undo'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$Midi)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_LIBRARY_DIR']=$metaIndex
        $info.Environment['PIANINO_LIBRARY_INPUT']=$qFolder
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            [void]$info.Environment.Remove('PIANINO_LIBRARY_DIR')
            [void]$info.Environment.Remove('PIANINO_LIBRARY_INPUT')
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Meta $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $metaOldNotes=$window.Practice(70,0)
        $metaOldChart=$window.Practice(178,0)
        Click-PianinoStudioNav 3
        Wait-PianinoText "Meta $stage library" 190 1
        Wait-PianinoText "Meta $stage pending filter initially off" 234 0
        if($stage -eq 'Edit'){
            Wait-PianinoText 'Meta fresh library' 191 0
            $window.ClickSync(108,94)
            Wait-PianinoText 'Meta three sources added' 191 3
            Wait-PianinoText 'Meta import complete' 198 0
            Wait-PianinoText 'Meta no default review' 232 0
            Wait-PianinoText 'Meta no default tags' 233 0
            $metaInitial=Get-PianinoMetaHash
            $metaWrite=[IO.File]::GetLastWriteTimeUtc($metaPath)
            $window.ClickSync(677,130)
            Wait-PianinoText 'Meta pending filter selected' 234 1
            Wait-PianinoText 'Meta all three need review' 192 3
            Reset-PianinoMeta 'pending only'
            Open-PianinoMeta 'cancel'
            Save-PianinoFrame meta-group Ready 880 520
            $window.ClickSync(235,472)
            Wait-PianinoText 'Meta enter tags before cancellation' 231 1
            $window.TypeScore('Не сохранять')
            $window.Tap(27)
            Wait-PianinoText 'Meta Escape cancels just input' 231 0
            Wait-PianinoText 'Meta Escape keeps details' 230 1
            Wait-PianinoText 'Meta group retained on cancel' 235 2
            $window.ClickSync(640,472)
            Wait-PianinoText 'Meta empty group name input' 231 1
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Meta empty group name rejected' 236 1
            Wait-PianinoText 'Meta correction possible' 231 1
            Save-PianinoFrame meta-invalid Ready 880 520
            $window.Tap(27)
            Wait-PianinoText 'Meta cancel invalid name' 231 0
            foreach($badTags in @(('Я'*33),((1..17) -join ','))){
                $window.ClickSync(235,472)
                Wait-PianinoText 'Meta tag validation starts clean' 236 0
                $window.TypeScore($badTags)
                $window.Letter(13,[char]13)
                Wait-PianinoText "Meta reject oversized tags length $($badTags.Length)" 236 1
                Wait-PianinoText 'Meta tag input retained for correction' 231 1
                Wait-PianinoText 'Meta tag error keeps whole selection' 235 2
                $window.Tap(27)
                Wait-PianinoText 'Meta cancel invalid tags' 231 0
            }
            $window.Tap(27)
            Wait-PianinoText 'Meta second Escape leaves details' 230 0
            Wait-PianinoText 'Meta still in library after cancellation' 190 1
            if((Get-PianinoMetaHash) -ne $metaInitial -or [IO.File]::GetLastWriteTimeUtc($metaPath) -ne $metaWrite){
                throw 'Meta navigation, cancellation or invalid input rewrote index'
            }
            Set-PianinoMeta 'sixteen tags' 505 ((1..16 | ForEach-Object { "Тег $_" }) -join ', ') 1
            Wait-PianinoText 'Meta maximum tags on one song' 233 16
            Open-PianinoMeta 'read maximum' 1
            foreach($page in 1,2,3,3){
                $window.Tap(40)
                Wait-PianinoText "Meta page $page" 237 $page
            }
            Save-PianinoFrame meta-last-tags Ready 880 520
            $window.Tap(38)
            Wait-PianinoText 'Meta return one page' 237 2
            $window.Tap(27)
            Set-PianinoMeta 'clear maximum' 505 '' 1
            Wait-PianinoText 'Meta all tags cleared' 233 0
            if((Get-PianinoMetaHash) -ne $metaInitial){throw 'Meta original unannotated index not recovered'}
            Set-PianinoMeta 'individual tag' 235 'Разбор' 1
            Set-PianinoMeta 'group add' 235 'Лирика, Пьеса, лирика'
            $window.ClickSync(230,170)
            Wait-PianinoText 'Meta additive tags retain individual tag' 233 3
            $window.ClickSync(230,210)
            Wait-PianinoText 'Meta unselected song has no tags' 233 0
            $window.ClickSync(230,250)
            Wait-PianinoText 'Meta second selected song has both tags' 233 2
            Find-PianinoMeta 'case insensitive Cyrillic tag' 'лИрИкА' 2
            Reset-PianinoMeta 'after tag search'
            Set-PianinoMeta 'remove tag' 370 'ПЬЕСА'
            Find-PianinoMeta 'removed from both' 'пьеса' 0
            Reset-PianinoMeta 'after remove'
            Find-PianinoMeta 'individual tag preserved' 'разбор' 1
            Wait-PianinoText 'Meta individual and retained shared tag' 233 2
            Reset-PianinoMeta 'after individual tag'
            Set-PianinoMeta 'clear one' 505 '' 1
            $window.ClickSync(230,170)
            Wait-PianinoText 'Meta blank replacement clears tags' 233 0
            $window.ClickSync(230,250)
            Wait-PianinoText 'Meta clear did not affect other song' 233 1
            Set-PianinoMeta 'replace group' 505 'Медленно, Вечер'
            Find-PianinoMeta 'old tag gone' 'лирика' 0
            Reset-PianinoMeta 'after replacement'
            Set-PianinoMeta 'numbered group' 640 'Сюита'
            Set-PianinoMeta 'review group' 775
            Wait-PianinoText 'Meta reviewed two' 232 2
            Set-PianinoMeta 'return group for review' 775
            Wait-PianinoText 'Meta both unreviewed again' 232 0
            Set-PianinoMeta 'review one' 775 '' 1
            Wait-PianinoText 'Meta one reviewed' 232 1
            Set-PianinoMeta 'review mixed group' 775
            Wait-PianinoText 'Meta both reviewed after mixed action' 232 2
            $window.ClickSync(230,170)
            $window.ClickSync(205,472)
            Wait-PianinoText 'Meta first song starred' 195 1
            $metaSaved=Get-PianinoMetaHash
            if($metaSaved -eq $metaInitial){throw 'Meta no changes persisted'}
            $evidence.metadata['before_removal_sha256']=$metaSaved
            Open-PianinoMeta 'saved group'
            Save-PianinoFrame meta-reviewed Ready 880 520
            $window.ClickSync(95,472)
            Wait-PianinoText 'Meta back button leaves details' 230 0
        }elseif($stage -eq 'Remove'){
            Wait-PianinoText 'Meta named group survived restart' 191 3
            Wait-PianinoText 'Meta review survived restart' 232 2
            Find-PianinoMeta 'first numbered title' 'сюита 01' 1
            Wait-PianinoText 'Meta first title has both tags' 233 2
            Reset-PianinoMeta 'first title'
            Wait-PianinoText 'Meta first name matches first input' 194 0
            Find-PianinoMeta 'second numbered title' 'сюита 02' 1
            Wait-PianinoText 'Meta second title has both tags' 233 2
            Reset-PianinoMeta 'second title'
            Wait-PianinoText 'Meta second name matches third input' 194 2
            Find-PianinoMeta 'tag persisted' 'вечер' 2
            $window.ClickSync(625,94)
            Wait-PianinoText 'Meta starred subset of tag' 192 1
            $window.ClickSync(677,130)
            Wait-PianinoText 'Meta review filter active' 234 1
            Wait-PianinoText 'Meta reviewed favorite hidden' 192 0
            Wait-PianinoText 'Meta empty intersection no selection' 193 0
            Reset-PianinoMeta 'all three filters'
            $window.ClickSync(677,130)
            Wait-PianinoText 'Meta one song still pending' 192 1
            Wait-PianinoText 'Meta pending song untouched' 233 0
            Save-PianinoFrame meta-pending Ready 880 520
            Reset-PianinoMeta 'after pending song'
            Find-PianinoMeta 'tag for removal' 'медленно' 2
            $window.ClickSync(55,130)
            Wait-PianinoText 'Meta select shown group' 193 2
            $window.ClickSync(452,472)
            Wait-PianinoText 'Meta must confirm removal' 191 3
            if((Get-PianinoMetaHash) -ne $metaSaved){throw 'Meta filtering or unconfirmed removal changed index'}
            $window.ClickSync(452,472)
            Wait-PianinoText 'Meta removed tagged group only' 191 1
            Wait-PianinoText 'Meta deleted entries excluded from review count' 232 0
            Wait-PianinoText 'Meta undo available for group' 196 1
            $evidence.metadata['removed_sha256']=Get-PianinoMetaHash
        }else{
            Wait-PianinoText 'Meta group removal persisted' 191 1
            Wait-PianinoText 'Meta undo survived restart' 196 1
            $window.ClickSync(583,472)
            Wait-PianinoText 'Meta restored both entries' 191 3
            Wait-PianinoText 'Meta restored reviews' 232 2
            Wait-PianinoText 'Meta restored favorite' 195 1
            Wait-PianinoText 'Meta undo consumed' 196 0
            $evidence.metadata['after_undo_sha256']=Get-PianinoMetaHash
            if($evidence.metadata.after_undo_sha256 -ne $metaSaved){throw 'Meta undo did not restore exact index'}
            Find-PianinoMeta 'both restored tags' 'Вечер Медленно' 2
            Save-PianinoFrame meta-restored Ready 880 520
            Reset-PianinoMeta 'after restoration'
            Find-PianinoMeta 'restored title and tag' 'Сюита 02 Вечер' 1
            Wait-PianinoText 'Meta restored tag count' 233 2
            Reset-PianinoMeta 'after title and tag'
        }
        $window.ClickSync(90,472)
        Wait-PianinoText "Meta $stage library closed" 190 0
        Wait-PianinoState Ready "Meta $stage studio restored"
        Wait-PianinoText "Meta $stage studio attacks" 70 $metaOldNotes
        Wait-PianinoText "Meta $stage studio chart" 178 $metaOldChart
        Wait-PianinoText "Meta $stage no audition" 43 0
        Close-PianinoRun Ready
        if((Get-FileHash -LiteralPath $Midi).Hash -ne $qStudioHash){throw "Meta $stage changed studio MIDI"}
        foreach($name in $qSources.Keys){
            if((Get-FileHash -LiteralPath (Join-Path $qFolder $name)).Hash -ne $qHashes[$name]){
                throw "Meta $stage changed source $name"
            }
        }
    }
    $evidence.metadata['checks']=$evidence.notation.checks.Count-$metaChecks
    $evidence.metadata['clean_exits']=$evidence.closed_runs.Count-$metaRuns
    Write-Host "M1_METADATA_PASS $($evidence.metadata.checks) checks, $($evidence.metadata.clean_exits) clean exits"


    # M1.43. Reuse the three unchanged queue fixtures, never its index.
    $keyProfile='F2,F3,F4'
    $setsIndex=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Проверка подборок')).FullName
    $setsPath=Join-Path $setsIndex 'music.pnlib'
    $setsChecks=$evidence.notation.checks.Count
    $setsRuns=$evidence.closed_runs.Count
    $evidence['sets']=[ordered]@{source_sha256=$qHashes}
    function Get-PianinoSetsHash {
        (Get-FileHash -LiteralPath $setsPath).Hash.ToLowerInvariant()
    }

    function Open-PianinoSets([string]$Step,[int]$Marked,[int]$Shown){
        $window.ClickSync(435,94)
        Wait-PianinoText "Sets $Step panel" 240 1
        Wait-PianinoText "Sets $Step selected songs" 248 $Marked
        Wait-PianinoText "Sets $Step visible songs" 249 $Shown
    }
    function Select-PianinoSet([string]$Step,[int]$Row,[int]$Count){
        $window.ClickSync(210,(170+40*$Row))
        Wait-PianinoText "Sets $Step row" 243 $Row
        Wait-PianinoText "Sets $Step members" 244 $Count
    }
    function Set-PianinoSetName([string]$Step,[int]$X,[string]$Title,[int]$Row,[int]$Count){
        $window.ClickSync($X,94)
        Wait-PianinoText "Sets $Step naming" 241 1
        $window.TypeScore($Title)
        $window.Letter(13,[char]13)
        Wait-PianinoText "Sets $Step applied" 241 0
        Wait-PianinoText "Sets $Step panel retained" 240 1
        Wait-PianinoText "Sets $Step focused" 243 $Row
        Wait-PianinoText "Sets $Step members" 244 $Count
    }
    function Show-PianinoSet([string]$Step,[int]$Count){
        $window.ClickSync(230,472)
        Wait-PianinoText "Sets $Step return to library" 240 0
        Wait-PianinoText "Sets $Step filter active" 245 1
        Wait-PianinoText "Sets $Step result size" 192 $Count
        Wait-PianinoText "Sets $Step visible selection" 193 ([int]($Count -gt 0))
    }
    function Reset-PianinoSets([string]$Step){
        $window.ClickSync(335,130)
        Wait-PianinoText "Sets $Step collection cleared" 245 0
        Wait-PianinoText "Sets $Step full list" 192 3
        Wait-PianinoText "Sets $Step one selected" 193 1
    }
    foreach($stage in 'Build','Exclude','Undo'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$Midi)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_LIBRARY_DIR']=$setsIndex
        $info.Environment['PIANINO_LIBRARY_INPUT']=$qFolder
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            [void]$info.Environment.Remove('PIANINO_LIBRARY_DIR')
            [void]$info.Environment.Remove('PIANINO_LIBRARY_INPUT')
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Sets $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $setsOldNotes=$window.Practice(70,0)
        $setsOldChart=$window.Practice(178,0)
        Click-PianinoStudioNav 3
        Wait-PianinoText "Sets $stage library" 190 1
        Wait-PianinoText "Sets $stage initially unfiltered" 245 0
        if($stage -eq 'Build'){
            Wait-PianinoText 'Sets private index empty' 191 0
            $window.ClickSync(108,94)
            Wait-PianinoText 'Sets imported all sources' 191 3
            Wait-PianinoText 'Sets import completed' 198 0
            $window.ClickSync(230,170)
            $window.ClickSync(55,250)
            Open-PianinoSets 'cancel' 2 3
            Wait-PianinoText 'Sets no collections' 242 0
            Wait-PianinoText 'Sets empty panel no focus' 243 -1
            $window.ClickSync(95,94)
            Wait-PianinoText 'Sets create input' 241 1
            $window.TypeScore('Отмена')
            $window.Tap(27)
            Wait-PianinoText 'Sets Escape cancels name' 241 0
            Wait-PianinoText 'Sets canceled name not stored' 242 0
            $window.Tap(27)
            Wait-PianinoText 'Sets second Escape closes panel' 240 0
            Wait-PianinoText 'Sets cancellation retains both marks' 193 2
            Open-PianinoSets 'create' 2 3
            Set-PianinoSetName 'new empty' 95 'Черновик' 0 0
            Wait-PianinoText 'Sets created one' 242 1
            $setsBeforeName=Get-PianinoSetsHash
            Set-PianinoSetName 'rename' 417 'Репетиция' 0 0
            $setsAfterName=Get-PianinoSetsHash
            if($setsAfterName -eq $setsBeforeName){throw 'Sets rename not persisted'}
            $window.ClickSync(95,94)
            $window.TypeScore('репетиция')
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Sets duplicate rejected ignoring case' 247 1
            Wait-PianinoText 'Sets duplicate stays editable' 241 1
            Wait-PianinoText 'Sets duplicate not added' 242 1
            if((Get-PianinoSetsHash) -ne $setsAfterName){throw 'Sets duplicate rewrote index'}
            Save-PianinoFrame sets-duplicate Ready 880 520
            $window.Tap(27)
            $window.ClickSync(95,472)
            Wait-PianinoText 'Sets return after creating first' 240 0
            Wait-PianinoText 'Sets edit resets group to one' 193 1
            $window.ClickSync(230,170)
            $window.ClickSync(55,250)
            Open-PianinoSets 'add group' 2 3
            $window.ClickSync(365,472)
            Wait-PianinoText 'Sets add only two selected' 244 2
            $window.ClickSync(95,472)
            Wait-PianinoText 'Sets library still complete' 191 3
            $window.ClickSync(275,94)
            $window.TypeScore('закат')
            Wait-PianinoText 'Sets single search result' 192 1
            Open-PianinoSets 'save search' 1 1
            Set-PianinoSetName 'save visible' 250 'Концерт' 1 1
            Wait-PianinoText 'Sets two collections' 242 2
            Show-PianinoSet 'concert' 1
            $window.ClickSync(275,94)
            $window.TypeScore('архив')
            Wait-PianinoText 'Sets search intersects collection' 192 0
            Wait-PianinoText 'Sets hidden songs unmarked' 193 0
            Reset-PianinoSets 'reset empty intersection'
            # Star the same two songs, then append the visible pair to the
            # concert. The only marked favorite must not limit this operation.
            $window.ClickSync(230,170)
            $window.ClickSync(55,250)
            $window.ClickSync(205,472)
            Wait-PianinoText 'Sets two favorites' 195 2
            $window.ClickSync(625,94)
            Wait-PianinoText 'Sets favorite filter' 192 2
            Open-PianinoSets 'add favorites' 1 2
            Select-PianinoSet 'concert before add' 1 1
            $window.ClickSync(500,472)
            Wait-PianinoText 'Sets add all shown despite one mark' 244 3
            Show-PianinoSet 'concert clears favorites' 3
            Reset-PianinoSets 'reset concert'
            Open-PianinoSets 'prepare transfer' 1 3
            Set-PianinoSetName 'destination' 95 'Сцена' 2 0
            Wait-PianinoText 'Sets three collections' 242 3
            Select-PianinoSet 'rehearsal before transfer' 0 2
            Show-PianinoSet 'rehearsal' 2
            $window.ClickSync(55,130)
            Open-PianinoSets 'transfer' 2 2
            Wait-PianinoText 'Sets active source focused' 243 0
            Select-PianinoSet 'transfer target' 2 0
            $setsOriginal=Get-PianinoSetsHash
            $evidence.sets['before_transfer_sha256']=$setsOriginal
            $window.ClickSync(640,472)
            Wait-PianinoText 'Sets target received both' 244 2
            Wait-PianinoText 'Sets transfer undo available' 246 1
            Select-PianinoSet 'transfer source empty' 0 0
            Select-PianinoSet 'unrelated concert unchanged' 1 3
            Save-PianinoFrame sets-transfer Ready 880 520
            $window.ClickSync(95,472)
            Wait-PianinoText 'Sets active source still filtered' 245 1
            Wait-PianinoText 'Sets empty source has no rows' 192 0
            Wait-PianinoText 'Sets no selection in empty source' 193 0
            Reset-PianinoSets 'reset transferred source'
        }elseif($stage -eq 'Exclude'){
            Open-PianinoSets 'restart' 1 3
            Wait-PianinoText 'Sets three collections survived restart' 242 3
            Wait-PianinoText 'Sets transfer undo persisted' 246 1
            Select-PianinoSet 'persisted transfer' 2 2
            $window.ClickSync(747,94)
            Wait-PianinoText 'Sets transfer undo consumed' 246 0
            Select-PianinoSet 'undo emptied destination' 2 0
            Select-PianinoSet 'undo restored rehearsal' 0 2
            if((Get-PianinoSetsHash) -ne $setsOriginal){throw 'Sets transfer undo changed original index'}
            Show-PianinoSet 'restored rehearsal' 2
            Save-PianinoFrame sets-filter Ready 880 520
            $window.ClickSync(55,130)
            Open-PianinoSets 'exclude' 2 2
            Wait-PianinoText 'Sets exclude active row' 243 0
            $window.ClickSync(775,472)
            Wait-PianinoText 'Sets exclude both from rehearsal' 244 0
            Wait-PianinoText 'Sets exclusion undo available' 246 1
            Wait-PianinoText 'Sets exclusion preserved all songs' 191 3
            Wait-PianinoText 'Sets exclusion did not delete songs' 196 0
            Select-PianinoSet 'concert untouched by exclusion' 1 3
            $window.ClickSync(95,472)
            Reset-PianinoSets 'reset excluded source'
            $window.ClickSync(230,170)
            $window.ClickSync(55,210)
            Wait-PianinoText 'Sets select two library songs' 193 2
            $window.ClickSync(452,472)
            $window.ClickSync(452,472)
            Wait-PianinoText 'Sets two library songs removed' 191 1
            Wait-PianinoText 'Sets library undo active' 196 1
            Open-PianinoSets 'independent undo' 1 1
            Wait-PianinoText 'Sets exclusion undo survives library removal' 246 1
            Select-PianinoSet 'concert counts only active songs' 1 1
            Save-PianinoFrame sets-independent Ready 880 520
            $window.Tap(27)
            Wait-PianinoText 'Sets leave with both undos pending' 240 0
        }else{
            Wait-PianinoText 'Sets library removal survived restart' 191 1
            Wait-PianinoText 'Sets library undo persisted' 196 1
            $window.ClickSync(583,472)
            Wait-PianinoText 'Sets library restored three songs' 191 3
            Wait-PianinoText 'Sets library undo consumed' 196 0
            Open-PianinoSets 'restore membership' 1 3
            Wait-PianinoText 'Sets exclusion undo survived restart' 246 1
            Select-PianinoSet 'rehearsal still empty' 0 0
            Select-PianinoSet 'concert recovered hidden members' 1 3
            $window.ClickSync(747,94)
            Wait-PianinoText 'Sets exclusion undo consumed' 246 0
            Select-PianinoSet 'rehearsal restored both' 0 2
            $evidence.sets['after_undo_sha256']=Get-PianinoSetsHash
            if($evidence.sets.after_undo_sha256 -ne $setsOriginal){throw 'Sets two independent undos did not restore exact index'}
            Select-PianinoSet 'delete concert' 1 3
            $window.ClickSync(574,94)
            Wait-PianinoText 'Sets deletion needs confirmation' 242 3
            if((Get-PianinoSetsHash) -ne $setsOriginal){throw 'Sets unconfirmed deletion changed index'}
            Save-PianinoFrame sets-confirm Ready 880 520
            $window.ClickSync(574,94)
            Wait-PianinoText 'Sets deleted one collection' 242 2
            Select-PianinoSet 'first collection preserved' 0 2
            Select-PianinoSet 'last collection preserved' 1 0
            $window.ClickSync(95,472)
            Wait-PianinoText 'Sets collection deletion kept all songs' 191 3
            Wait-PianinoText 'Sets original favorites retained' 195 2
        }
        $window.ClickSync(90,472)
        Wait-PianinoText "Sets $stage library closed" 190 0
        Wait-PianinoState Ready "Sets $stage studio restored"
        Wait-PianinoText "Sets $stage studio attacks" 70 $setsOldNotes
        Wait-PianinoText "Sets $stage studio chart" 178 $setsOldChart
        Wait-PianinoText "Sets $stage no audition" 43 0
        Close-PianinoRun Ready
        if((Get-FileHash -LiteralPath $Midi).Hash -ne $qStudioHash){throw "Sets $stage changed studio MIDI"}
        foreach($name in $qSources.Keys){
            if((Get-FileHash -LiteralPath (Join-Path $qFolder $name)).Hash -ne $qHashes[$name]){
                throw "Sets $stage changed source $name"
            }
        }
    }
    $evidence.sets['checks']=$evidence.notation.checks.Count-$setsChecks
    $evidence.sets['clean_exits']=$evidence.closed_runs.Count-$setsRuns
    Write-Host "M1_SETS_PASS $($evidence.sets.checks) checks, $($evidence.sets.clean_exits) clean exits"


    # M1.44. Keep the export, restored index and failed imports separate.
    $keyProfile='F2,F3,F4'
    $bundleRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Обмен библиотеками')).FullName
    $bundleShown=Join-Path $bundleRoot 'На экране.pianino.zip'
    $bundleFull=Join-Path $bundleRoot 'Вся музыка.pianino.zip'
    $bundleDamaged=Join-Path $bundleRoot 'Неполная копия.zip'
    $bundleReport=Join-Path $bundleRoot 'Отчёт.txt'
    $bundleChecks=$evidence.notation.checks.Count
    $bundleRuns=$evidence.closed_runs.Count
    $evidence['bundle']=[ordered]@{source_sha256=$qHashes;native_picker=$false}
    function Get-PianinoBundleHash([string]$Path){
        (Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant()
    }
    function Get-PianinoBundleTree([string]$Root){
        # Include directories to catch empty staging folders left on failure.
        $items=foreach($item in (Get-ChildItem -LiteralPath $Root -Force -Recurse | Sort-Object FullName)){
            $key=[IO.Path]::GetRelativePath($Root,$item.FullName)
            if($item.PSIsContainer){$key+'/'}else{$key+' '+(Get-PianinoBundleHash $item.FullName)}
        }
        $items -join '|'
    }
    function Test-PianinoBundleZip([string]$Path,[string[]]$Names,[int]$SetCount){
        $archive=[IO.Compression.ZipFile]::OpenRead($Path)
        try{
            $reader=[IO.StreamReader]::new($archive.GetEntry('library.json').Open(),[Text.Encoding]::UTF8)
            try{$manifest=$reader.ReadToEnd() | ConvertFrom-Json}finally{$reader.Dispose()}
            if($manifest.Version -ne 2 -or $manifest.Songs.Count -ne $Names.Length -or
               $manifest.Collections.Count -ne $SetCount){throw "Bundle wrong inventory $Path"}
            $ids=@()
            foreach($name in $Names){
                $title=[IO.Path]::GetFileNameWithoutExtension($name)
                $matchesByTitle=@($manifest.Songs | Where-Object { $_.Entry.Title -ceq $title })
                if($matchesByTitle.Count -ne 1){throw "Bundle missing or repeated title $title"}
                $part=$matchesByTitle[0]
                $ids+=$part.Entry.Id
                $member=$archive.GetEntry('songs/'+$part.Entry.FileName)
                $stream=$member.Open()
                try{$payload=(Get-FileHash -InputStream $stream -Algorithm SHA256).Hash}finally{$stream.Dispose()}
                if($payload -ne $qHashes[$name] -or $part.FileHash -ne $payload){throw "Bundle changed $name"}
                if($name -eq '01 Этюд.mid' -and (!$part.Entry.IsFavourite -or !$part.Entry.CheckedInStudio -or
                   ($part.Entry.Tags -join ',') -cne 'Разбор,Дебют')){throw 'Bundle lost song annotations'}
            }
            $concert=@($manifest.Collections | Where-Object { $_.Name -ceq 'Программа' })
            if($concert.Count -ne 1 -or (Compare-Object $ids $concert[0].EntryIds)){
                throw 'Bundle membership differs from exported songs'
            }
            if($SetCount -eq 2 -and ($manifest.Collections[1].Name -cne 'Пустая' -or
               $manifest.Collections[1].EntryIds.Count -ne 0)){throw 'Bundle lost empty collection'}
        }finally{$archive.Dispose()}
    }
    function Open-PianinoBundle([string]$Step){
        $window.ClickSync(615,32)
        Wait-PianinoText "Bundle $Step panel" 250 1
    }
    foreach($stage in 'Export','Import','Repeat','Changed','Damaged'){
        $indexName=switch($stage){
            'Export' {'Источник'}
            'Import' {'Получатель'}
            'Repeat' {'Получатель'}
            default {'Проверка отказа'}
        }
        $bundleIndex=[IO.Directory]::CreateDirectory((Join-Path $bundleRoot $indexName)).FullName
        $bundleInput=if($stage -in 'Changed','Damaged'){$bundleDamaged}else{$bundleFull}
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$Midi)){$info.ArgumentList.Add($item)}
        $envPaths=@{
            PIANINO_LIBRARY_DIR=$bundleIndex
            PIANINO_LIBRARY_INPUT=$qFolder
            PIANINO_BUNDLE_SHOWN=$bundleShown
            PIANINO_BUNDLE_FULL=$bundleFull
            PIANINO_BUNDLE_IMPORT=$bundleInput
            PIANINO_BUNDLE_REPORT=$bundleReport
        }
        foreach($key in $envPaths.Keys){$info.Environment[$key]=$envPaths[$key]}
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{foreach($key in $envPaths.Keys){[void]$info.Environment.Remove($key)}}
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Bundle $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $bundleOldNotes=$window.Practice(70,0)
        $bundleOldChart=$window.Practice(178,0)
        Click-PianinoStudioNav 3
        Wait-PianinoText "Bundle $stage music" 190 1
        if($stage -eq 'Export'){
            $window.ClickSync(108,94)
            Wait-PianinoText 'Bundle three sources' 191 3
            Wait-PianinoText 'Bundle sources ready' 198 0
            $window.ClickSync(230,170)
            $window.ClickSync(510,130)
            $window.ClickSync(235,472)
            $window.TypeScore('Разбор, Дебют')
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Bundle source tags' 233 2
            $window.ClickSync(510,130)
            $window.ClickSync(775,472)
            Wait-PianinoText 'Bundle source reviewed' 232 1
            $window.ClickSync(435,94)
            $window.ClickSync(250,94)
            $window.TypeScore('Программа')
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Bundle source set members' 244 3
            $window.ClickSync(95,94)
            $window.TypeScore('Пустая')
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Bundle empty set' 244 0
            $window.ClickSync(95,472)
            $window.ClickSync(230,170)
            $window.ClickSync(55,250)
            $window.ClickSync(205,472)
            Wait-PianinoText 'Bundle two favorites' 195 2
            $window.ClickSync(625,94)
            Wait-PianinoText 'Bundle visible pair' 192 2
            Wait-PianinoText 'Bundle only one marked' 193 1
            $bundleBefore=Get-PianinoBundleTree $bundleIndex
            Open-PianinoBundle 'export'
            Wait-PianinoText 'Bundle start without pending operation' 251 0
            $window.ClickSync(130,94)
            Wait-PianinoText 'Bundle shown preview' 251 2
            Wait-PianinoText 'Bundle both visible songs' 252 2
            Wait-PianinoText 'Bundle projected membership' 253 1
            Save-PianinoFrame bundle-shown Ready 880 520
            $window.ClickSync(100,472)
            Wait-PianinoText 'Bundle cancel returns to choices' 251 0
            Wait-PianinoText 'Bundle cancel keeps panel' 250 1
            if(Test-Path -LiteralPath $bundleShown){throw 'Bundle cancel created archive'}
            $window.ClickSync(130,94)
            Wait-PianinoText 'Bundle second preview' 251 2
            if(Test-Path -LiteralPath $bundleShown){throw 'Bundle archive written before confirmation'}
            $window.Letter(13,[char]13)
            Wait-PianinoText 'Bundle Enter publishes shown' 251 4
            Test-PianinoBundleZip $bundleShown @('01 Этюд.mid','03 Архив.autoplay') 1
            $evidence.bundle['shown_sha256']=Get-PianinoBundleHash $bundleShown
            $window.ClickSync(130,94)
            Wait-PianinoText 'Bundle occupied export refused' 251 5
            Wait-PianinoText 'Bundle occupied export message' 260 1
            if((Get-PianinoBundleHash $bundleShown) -ne $evidence.bundle.shown_sha256){throw 'Bundle overwrote existing export'}
            $window.ClickSync(340,94)
            Wait-PianinoText 'Bundle full preview' 251 2
            Wait-PianinoText 'Bundle full ignores filter' 252 3
            Wait-PianinoText 'Bundle full includes empty set' 253 2
            if(Test-Path -LiteralPath $bundleFull){throw 'Bundle premature full copy'}
            Save-PianinoFrame bundle-full Ready 880 520
            $window.ClickSync(742,472)
            Wait-PianinoText 'Bundle full export committed' 251 4
            Test-PianinoBundleZip $bundleFull @($qSources.Keys) 2
            $evidence.bundle['full_sha256']=Get-PianinoBundleHash $bundleFull
            if((Get-PianinoBundleTree $bundleIndex) -cne $bundleBefore){throw 'Bundle export changed original library'}
            [IO.File]::Copy($bundleFull,$bundleDamaged)
        }elseif($stage -in 'Import','Repeat'){
            $repeat=$stage -eq 'Repeat'
            if($repeat){
                Wait-PianinoText 'Bundle restored library persists' 191 3
                $window.ClickSync(230,170)
                $window.ClickSync(328,472)
                $window.TypeScore('Моя редакция')
                $window.Letter(13,[char]13)
                Wait-PianinoText 'Bundle manual title saved' 199 0
            }else{
                Wait-PianinoText 'Bundle recipient initially empty' 191 0
            }
            $bundleBefore=Get-PianinoBundleTree $bundleIndex
            Open-PianinoBundle $stage
            Wait-PianinoText "Bundle $stage no old report" 258 0
            $window.ClickSync(550,94)
            Wait-PianinoText "Bundle $stage preview" 251 2
            Wait-PianinoText "Bundle $stage song count" 252 3
            Wait-PianinoText "Bundle $stage collection count" 253 2
            Wait-PianinoText "Bundle $stage additions" 254 $(if($repeat){0}else{3})
            Wait-PianinoText "Bundle $stage existing" 255 $(if($repeat){3}else{0})
            Wait-PianinoText "Bundle $stage conflicts" 256 ([int]$repeat)
            Wait-PianinoText "Bundle $stage new collections" 257 $(if($repeat){0}else{2})
            Wait-PianinoText "Bundle $stage no report before confirmation" 258 0
            if((Get-PianinoBundleTree $bundleIndex) -cne $bundleBefore){throw "Bundle $stage preview wrote files"}
            if($repeat){Save-PianinoFrame bundle-conflict Ready 880 520}
            else{Save-PianinoFrame bundle-import Ready 880 520}
            $window.ClickSync(742,472)
            Wait-PianinoText "Bundle $stage committed" 251 4
            Wait-PianinoText "Bundle $stage report available" 258 1
            Wait-PianinoText "Bundle $stage no duplicate songs" 191 3
            Wait-PianinoText "Bundle $stage checked flag" 232 1
            Wait-PianinoText "Bundle $stage favorite flags" 195 2
            Wait-PianinoText "Bundle $stage both collections" 242 2
            if($repeat){
                if((Get-PianinoBundleTree $bundleIndex) -cne $bundleBefore){throw 'Bundle repeat changed local files or manual metadata'}
            }else{
                $window.ClickSync(740,94)
                Wait-PianinoText 'Bundle last report open' 251 6
                Wait-PianinoText 'Bundle report has all songs' 252 3
                if(Test-Path -LiteralPath $bundleReport){throw 'Bundle report written automatically'}
                Save-PianinoFrame bundle-report Ready 880 520
                $window.ClickSync(742,472)
                Wait-PianinoText 'Bundle report saved explicitly' 259 1
                $reportText=[IO.File]::ReadAllText($bundleReport,[Text.Encoding]::UTF8)
                if(!$reportText.Contains('Импорт') -or !$reportText.Contains('Этюд') -or !$reportText.Contains('Архив')){
                    throw 'Bundle saved report omits imported songs'
                }
                $evidence.bundle['report_sha256']=Get-PianinoBundleHash $bundleReport
            }
        }else{
            Wait-PianinoText "Bundle $stage fresh index" 191 0
            $bundleBefore=Get-PianinoBundleTree $bundleIndex
            Open-PianinoBundle $stage
            $window.ClickSync(550,94)
            if($stage -eq 'Changed'){
                Wait-PianinoText 'Bundle intact temporary archive preview' 251 2
                # Our Store writer has neither a comment nor data descriptors.
                # The last payload ends exactly at the central directory.
                $zipBytes=[IO.File]::ReadAllBytes($bundleDamaged)
                $central=[BitConverter]::ToUInt32($zipBytes,$zipBytes.Length-6)
                if($central -lt 1 -or [BitConverter]::ToUInt32($zipBytes,$central) -ne 0x02014b50){throw 'Bundle invalid test fixture'}
                $zipBytes[$central-1]=$zipBytes[$central-1] -bxor 1
                [IO.File]::WriteAllBytes($bundleDamaged,$zipBytes)
                $window.ClickSync(742,472)
            }
            Wait-PianinoText "Bundle $stage rejected" 251 5
            Wait-PianinoText "Bundle $stage failure message" 260 1
            Wait-PianinoText "Bundle $stage no partial import" 191 0
            Wait-PianinoText "Bundle $stage no report" 258 0
            if((Get-PianinoBundleTree $bundleIndex) -cne $bundleBefore){throw "Bundle $stage changed target"}
            if($stage -eq 'Damaged'){Save-PianinoFrame bundle-rejected Ready 880 520}
        }
        $window.ClickSync(100,472)
        Wait-PianinoText "Bundle $stage back to music" 250 0
        if($stage -in 'Import','Repeat'){
            if($stage -eq 'Repeat'){
                $window.ClickSync(275,94)
                $window.TypeScore('Моя редакция')
                Wait-PianinoText 'Bundle manual title retained' 192 1
            }else{
                $window.ClickSync(275,94)
                $window.TypeScore('дебют')
                Wait-PianinoText 'Bundle imported tag searchable' 192 1
            }
            Wait-PianinoText "Bundle $stage both tags retained" 233 2
            $window.ClickSync(335,130)
            $window.ClickSync(435,94)
            Wait-PianinoText "Bundle $stage concert restored" 244 3
            $window.ClickSync(210,210)
            Wait-PianinoText "Bundle $stage empty collection restored" 244 0
            $window.ClickSync(95,472)
        }
        $window.ClickSync(90,472)
        Wait-PianinoText "Bundle $stage library closed" 190 0
        Wait-PianinoState Ready "Bundle $stage studio restored"
        Wait-PianinoText "Bundle $stage studio attacks" 70 $bundleOldNotes
        Wait-PianinoText "Bundle $stage studio chart" 178 $bundleOldChart
        Wait-PianinoText "Bundle $stage no audition" 43 0
        Close-PianinoRun Ready
        foreach($name in $qSources.Keys){
            if((Get-PianinoBundleHash (Join-Path $qFolder $name)) -ne $qHashes[$name]){throw "Bundle $stage source changed $name"}
        }
        if((Get-PianinoBundleHash $bundleFull) -ne $evidence.bundle.full_sha256){throw "Bundle $stage full archive changed"}
        if((Get-PianinoBundleHash $bundleShown) -ne $evidence.bundle.shown_sha256){throw "Bundle $stage filtered archive changed"}
    }
    $evidence.bundle['checks']=$evidence.notation.checks.Count-$bundleChecks
    $evidence.bundle['clean_exits']=$evidence.closed_runs.Count-$bundleRuns
    Write-Host "M1_BUNDLE_PASS $($evidence.bundle.checks) checks, $($evidence.bundle.clean_exits) clean exits"


    # M1.49. Use a separate process and profile. Defer one .info write,
    # then exercise the real last-report route and a real index collision.
    $retryChecks=$evidence.notation.checks.Count
    $retryRuns=$evidence.closed_runs.Count
    $retryDir=[IO.Directory]::CreateDirectory((Join-Path $bundleRoot 'Повтор сведений')).FullName
    $retryZip=Join-Path $bundleRoot 'Повтор.zip'
    $retryText=Join-Path $bundleRoot 'Сведения.txt'
    $retryIndex=Join-Path $retryDir 'music.pnlib'
    [IO.File]::Copy($bundleFull,$retryZip)
    $window=$null
    $child.Dispose()
    $child=$null
    $envPaths=@{
        PIANINO_LIBRARY_DIR=$retryDir
        PIANINO_BUNDLE_IMPORT=$retryZip
        PIANINO_BUNDLE_REPORT=$retryText
        PIANINO_CI_MISSING_INFO='1'
    }
    foreach($key in $envPaths.Keys){$info.Environment[$key]=$envPaths[$key]}
    try{$child=[Diagnostics.Process]::Start($info)}
    finally{foreach($key in $envPaths.Keys){[void]$info.Environment.Remove($key)}}
    $window=Get-PianinoWindow
    Wait-PianinoState Ready 'Retry launch'
    Set-PianinoClientSize 880 520
    $window.SimulateFocus($true)
    Click-PianinoStudioNav 3
    Wait-PianinoText 'Retry fresh profile' 191 0
    $window.ClickSync(615,32)
    Wait-PianinoText 'Retry panel' 250 1
    $window.ClickSync(550,94)
    Wait-PianinoText 'Retry original plan' 251 2
    Wait-PianinoText 'Retry two planned sets' 257 2
    Wait-PianinoText 'Retry no failed files yet' 287 0
    $window.ClickSync(742,472)
    Wait-PianinoText 'Retry music committed' 251 4
    Wait-PianinoText 'Retry music kept' 191 3
    Wait-PianinoText 'Retry no partial sets' 242 0
    Wait-PianinoText 'Retry two sets deferred' 257 0
    Wait-PianinoText 'Retry incomplete result' 287 1
    # A durable library writer now keeps its dedicated zero-byte OS lease.
    # It is a required, validated inventory member, not an ignored wildcard.
    $retryLease=Join-Path $retryDir 'music.pnlib.lease'
    function Test-PianinoRetryLease {
        $lease=Get-Item -LiteralPath $retryLease -Force -ErrorAction Stop
        if($lease.PSIsContainer -or $lease.Length -ne 0 -or
           ($lease.Attributes -band [IO.FileAttributes]::ReparsePoint)){
            throw 'Retry library lease is not an ordinary empty file'
        }
    }
    Test-PianinoRetryLease
    $retryInventory=@(Get-ChildItem -LiteralPath $retryDir -Recurse -File -Force)
    $retryFiles=@($retryInventory | Where-Object {$_.FullName -ne $retryIndex -and $_.FullName -ne $retryLease})
    if($retryInventory.Count -ne 7 -or $retryFiles.Count -ne 5 -or
       @($retryFiles | Where-Object Extension -eq '.info').Count -ne 2){
        throw ('Retry expected three songs, two sidecars, index and lease; actual: '+(($retryInventory | ForEach-Object {[IO.Path]::GetRelativePath($retryDir,$_.FullName)}) -join ', '))
    }
    $retryOld=@{}
    foreach($file in $retryFiles){$retryOld[$file.FullName]=(Get-PianinoBundleHash $file.FullName)+' '+$file.LastWriteTimeUtc.Ticks}
    $evidence['retry']=[ordered]@{
        before_sha256=(Get-PianinoBundleHash $retryIndex)
        archive_sha256=(Get-PianinoBundleHash $retryZip)
        initial_info=2
        injected_info_failure=$true
    }
    $window.ClickSync(740,94)
    Wait-PianinoText 'Retry incomplete report' 251 6
    Wait-PianinoText 'Retry action available' 287 1
    Save-PianinoFrame retry-pending Ready 880 520
    $window.ClickSync(742,472)
    Wait-PianinoText 'Retry first TXT saved' 259 1
    $evidence.retry['first_report_sha256']=Get-PianinoBundleHash $retryText
    $retryBody=[IO.File]::ReadAllText($retryText)
    if(!$retryBody.Contains('Сбой') -or !$retryBody.Contains('Отложена')){throw 'Retry TXT missing file or group outcome'}
    $retryTree=Get-PianinoBundleTree $retryDir
    [IO.File]::Copy($bundleShown,$retryZip,$true)
    $window.ClickSync(542,472)
    Wait-PianinoText 'Retry changed archive rejected' 251 5
    Wait-PianinoText 'Retry clear archive error' 260 1
    Wait-PianinoText 'Retry prior report retained' 258 1
    if((Get-PianinoBundleTree $retryDir) -cne $retryTree){throw 'Retry invalid archive caused writes'}
    [IO.File]::Copy($bundleFull,$retryZip,$true)
    $window.ClickSync(740,94)
    Wait-PianinoText 'Retry reopen after error' 251 6
    Wait-PianinoText 'Retry pending after error' 287 1
    $retryBusy=$retryIndex+'.writing'
    [IO.File]::WriteAllText($retryBusy,'busy')
    $window.ClickSync(542,472)
    Wait-PianinoText 'Retry index busy report' 251 6
    Wait-PianinoText 'Retry sets still pending' 287 1
    Wait-PianinoText 'Retry index busy no sets' 242 0
    if([IO.File]::ReadAllText($retryBusy) -cne 'busy' -or (Get-PianinoBundleHash $retryIndex) -ne $evidence.retry.before_sha256){throw 'Retry modified locked index or lock'}
    [IO.File]::Delete($retryBusy)
    $retryInfo=@(Get-ChildItem -LiteralPath $retryDir -File -Recurse -Filter '*.info')
    if($retryInfo.Count -ne 3){throw 'Retry omitted the pending .info'}
    $retryRestored=@($retryInfo | Where-Object {!$retryOld.ContainsKey($_.FullName)})
    if($retryRestored.Count -ne 1){throw 'Retry unexpected sidecar name'}
    $retrySidecar=$retryRestored[0].FullName
    $evidence.retry['recovered_sha256']=Get-PianinoBundleHash $retrySidecar
    Save-PianinoFrame retry-busy Ready 880 520

    # The file succeeded but the collections did not. A later retry must
    # revalidate the sidecar before publishing either collection.
    [IO.File]::WriteAllText($retrySidecar,'local edits')
    $retryConflictTime=[IO.File]::GetLastWriteTimeUtc($retrySidecar).Ticks
    $retryTree=Get-PianinoBundleTree $retryDir
    $window.ClickSync(542,472)
    Wait-PianinoText 'Retry replaced sidecar report' 251 6
    Wait-PianinoText 'Retry replaced sidecar still pending' 287 1
    Wait-PianinoText 'Retry replaced sidecar no new sets' 257 0
    Wait-PianinoText 'Retry replaced sidecar no published sets' 242 0
    if((Get-PianinoBundleTree $retryDir) -cne $retryTree -or
       [IO.File]::GetLastWriteTimeUtc($retrySidecar).Ticks -ne $retryConflictTime){throw 'Retry changed the library or local edits during a sidecar conflict'}
    $evidence.retry['preserved_conflict_sha256']=Get-PianinoBundleHash $retrySidecar
    Save-PianinoFrame retry-conflict Ready 880 520

    # Restore the missing file under a second real index collision. This
    # also keeps the final index-only retry under the six-file no-write check.
    [IO.File]::Delete($retrySidecar)
    [IO.File]::WriteAllText($retryBusy,'busy')
    $window.ClickSync(542,472)
    Wait-PianinoText 'Retry missing sidecar repaired report' 251 6
    Wait-PianinoText 'Retry repaired sidecar index still pending' 287 1
    Wait-PianinoText 'Retry repaired sidecar no partial sets' 242 0
    if([IO.File]::ReadAllText($retryBusy) -cne 'busy' -or (Get-PianinoBundleHash $retryIndex) -ne $evidence.retry.before_sha256){throw 'Retry modified the locked index after conflict'}
    [IO.File]::Delete($retryBusy)
    $evidence.retry['repaired_sha256']=Get-PianinoBundleHash $retrySidecar
    if($evidence.retry.repaired_sha256 -ne $evidence.retry.recovered_sha256){throw 'Retry failed to restore the original sidecar after conflict'}
    $retryOld[$retrySidecar]=$evidence.retry.repaired_sha256+' '+[IO.File]::GetLastWriteTimeUtc($retrySidecar).Ticks
    $window.ClickSync(542,472)
    Wait-PianinoText 'Retry final report' 251 6
    Wait-PianinoText 'Retry no remaining work' 287 0
    Wait-PianinoText 'Retry both sets in result' 257 2
    Wait-PianinoText 'Retry both sets in library' 242 2
    Wait-PianinoText 'Retry no duplicate songs' 191 3
    Wait-PianinoText 'Retry new report unsaved' 259 0
    Save-PianinoFrame retry-done Ready 880 520
    $evidence.retry['after_sha256']=Get-PianinoBundleHash $retryIndex
    if($evidence.retry.after_sha256 -eq $evidence.retry.before_sha256){throw 'Retry no durable change to groups'}
    [IO.File]::Delete($retryZip)
    $window.ClickSync(740,94)
    Wait-PianinoText 'Retry completed report retained without ZIP' 251 6
    Wait-PianinoText 'Retry no redundant action' 287 0
    $window.ClickSync(90,472)
    Wait-PianinoText 'Retry back to music' 250 0
    $window.ClickSync(435,94)
    Wait-PianinoText 'Retry full collection' 244 3
    $window.ClickSync(210,210)
    Wait-PianinoText 'Retry empty collection' 244 0
    $window.ClickSync(95,472)
    $window.ClickSync(90,472)
    Wait-PianinoText 'Retry back to studio' 190 0
    Wait-PianinoText 'Retry no playback' 43 0
    Close-PianinoRun Ready
    foreach($p in $retryOld.Keys){
        if(((Get-PianinoBundleHash $p)+' '+[IO.File]::GetLastWriteTimeUtc($p).Ticks) -cne $retryOld[$p]){throw 'Retry rewrote an installed file'}
    }
    Test-PianinoRetryLease
    $retryFinal=@(Get-ChildItem -LiteralPath $retryDir -File -Recurse -Force)
    if($retryFinal.Count -ne 8 -or @($retryFinal | Where-Object Extension -eq '.info').Count -ne 3){
        throw ('Retry expected original six payloads, index and lease; actual: '+(($retryFinal | ForEach-Object {[IO.Path]::GetRelativePath($retryDir,$_.FullName)}) -join ', '))
    }
    $evidence.retry['durable_lease_validated']=$true
    if((Get-PianinoBundleHash $retryText) -ne $evidence.retry.first_report_sha256){throw 'Retry first TXT changed'}
    $evidence.retry['untouched_files']=$retryOld.Count
    $evidence.retry['checks']=$evidence.notation.checks.Count-$retryChecks
    $evidence.retry['clean_exits']=$evidence.closed_runs.Count-$retryRuns
    Write-Host "M1_RETRY_PASS $($evidence.retry.checks) checks, $($evidence.retry.clean_exits) clean exits"

    # M1.45. Exercise two independent orders, scopes of Clear and durable undo.
    $keyProfile='F2,F3,F4'
    $orderIndex=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Порядок композиций')).FullName
    $orderPath=Join-Path $orderIndex 'music.pnlib'
    $orderChecks=$evidence.notation.checks.Count
    $orderRuns=$evidence.closed_runs.Count
    $evidence['order']=[ordered]@{source_sha256=$qHashes;library_ids=@(2,1,3);set_ids=@(1,3,2)}
    function Get-PianinoOrderHash {
        (Get-FileHash -LiteralPath $orderPath).Hash.ToLowerInvariant()
    }
    function Test-PianinoOrderHash([string]$Step,[string]$Expected){
        $actual=Get-PianinoOrderHash
        if($actual -ne $Expected){throw "Order $Step index mismatch $actual"}
    }
    function Test-PianinoOrderRows([string]$Step,[int[]]$Ids,[int]$Selected){
        Wait-PianinoText "Order $Step count" 192 $Ids.Length
        for($i=0;$i -lt 3;$i++){
            $expectedId=if($i -lt $Ids.Length){$Ids[$i]}else{0}
            Wait-PianinoText "Order $Step row $($i+1)" (264+$i) $expectedId
        }
        Wait-PianinoText "Order $Step selected ID" 263 $Selected
        Wait-PianinoText "Order $Step marked" 193 ([int]($Selected -ne 0))
    }
    function Open-PianinoOrderSet([string]$Step,[int]$Row,[int]$Count){
        $window.ClickSync(435,94)
        Wait-PianinoText "Order $Step picker" 240 1
        Wait-PianinoText "Order $Step both lists" 242 2
        $window.ClickSync(210,(170+40*$Row))
        Wait-PianinoText "Order $Step members" 244 $Count
        $window.ClickSync(230,472)
        Wait-PianinoText "Order $Step picker closed" 240 0
        Wait-PianinoText "Order $Step active set" 267 ($Row+1)
        Wait-PianinoText "Order $Step mode retained" 261 1
    }
    foreach($stage in 'Move','LibraryUndo','SetUndo'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$Midi)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_LIBRARY_DIR']=$orderIndex
        $info.Environment['PIANINO_LIBRARY_INPUT']=$qFolder
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            [void]$info.Environment.Remove('PIANINO_LIBRARY_DIR')
            [void]$info.Environment.Remove('PIANINO_LIBRARY_INPUT')
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Order $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $orderOldNotes=$window.Practice(70,0)
        $orderOldChart=$window.Practice(178,0)
        Click-PianinoStudioNav 3
        Wait-PianinoText "Order $stage library" 190 1
        Wait-PianinoText "Order $stage normal controls" 261 0
        Wait-PianinoText "Order $stage no pending action" 262 0
        Wait-PianinoText "Order $stage unfiltered" 267 0
        if($stage -eq 'Move'){
            Wait-PianinoText 'Order new index' 191 0
            $window.ClickSync(108,94)
            Wait-PianinoText 'Order three songs imported' 191 3
            Wait-PianinoText 'Order scan done' 198 0
            $window.ClickSync(230,170)
            $window.ClickSync(55,250)
            $window.ClickSync(205,472)
            Wait-PianinoText 'Order two favorites' 195 2
            $window.ClickSync(435,94)
            Wait-PianinoText 'Order create collections' 240 1
            foreach($title in 'Сцена','Репетиция'){
                $window.ClickSync(250,94)
                Wait-PianinoText "Order $title title field" 241 1
                $window.TypeScore($title)
                $window.Letter(13,[char]13)
                Wait-PianinoText "Order $title saved" 241 0
                Wait-PianinoText "Order $title includes every song" 244 3
            }
            $window.ClickSync(95,472)
            Wait-PianinoText 'Order lists saved' 240 0
            $window.ClickSync(230,210)
            Test-PianinoOrderRows 'original' @(1,2,3) 2
            $evidence.order['original_sha256']=Get-PianinoOrderHash
        }
        $window.ClickSync(780,130)
        Wait-PianinoText "Order $stage mode" 261 1
        if($stage -eq 'Move'){
            Open-PianinoOrderSet 'first collection' 0 3
            $window.ClickSync(360,472)
            Test-PianinoOrderRows 'set down' @(1,3,2) 2
            Wait-PianinoText 'Order selected moved to last' 194 2
            $window.ClickSync(230,472)
            Test-PianinoOrderRows 'set up' @(1,2,3) 2
            $window.ClickSync(360,472)
            $window.ClickSync(335,130)
            Wait-PianinoText 'Order leave collection' 267 0
            Test-PianinoOrderRows 'library independent' @(1,2,3) 2
            $orderSetOnly=Get-PianinoOrderHash
            if($orderSetOnly -eq $evidence.order.original_sha256){throw 'Order set movement not persisted'}
            $evidence.order['set_only_sha256']=$orderSetOnly
            $window.ClickSync(230,472)
            Test-PianinoOrderRows 'library up' @(2,1,3) 2
            Wait-PianinoText 'Order selected moved to first' 194 0
            $window.ClickSync(360,472)
            Test-PianinoOrderRows 'library down' @(1,2,3) 2
            $window.ClickSync(230,472)
            Test-PianinoOrderRows 'library final' @(2,1,3) 2
            $orderBase=Get-PianinoOrderHash
            if($orderBase -eq $orderSetOnly){throw 'Order library movement not persisted'}
            $evidence.order['before_clear_sha256']=$orderBase
            Save-PianinoFrame order-library Ready 880 520

            $window.ClickSync(55,210)
            Wait-PianinoText 'Order group marked' 193 2
            $window.ClickSync(360,472)
            Wait-PianinoText 'Order ambiguous group move rejected' 197 1
            Test-PianinoOrderHash 'group movement' $orderBase
            $window.ClickSync(230,170)
            Wait-PianinoText 'Order selection clears error' 197 0
            $window.ClickSync(775,94)
            Test-PianinoOrderRows 'alphabetic' @(1,2,3) 2
            $window.ClickSync(230,472)
            Wait-PianinoText 'Order sorted movement refused' 197 1
            Test-PianinoOrderHash 'sorted movement' $orderBase
            $window.ClickSync(775,94)
            Test-PianinoOrderRows 'manual again' @(2,1,3) 2
            $window.ClickSync(780,130)
            Wait-PianinoText 'Order second toggle restores normal controls' 261 0
            $window.ClickSync(625,94)
            $window.ClickSync(780,130)
            Test-PianinoOrderRows 'favorites only' @(1,3) 1
            $window.ClickSync(360,472)
            Wait-PianinoText 'Order filtered movement refused' 197 1
            Test-PianinoOrderHash 'filtered movement' $orderBase

            $window.ClickSync(530,472)
            Wait-PianinoText 'Order first clear requests confirmation' 262 1
            Wait-PianinoText 'Order two visible despite one mark' 269 2
            $window.SimulateFocus($false)
            $window.SimulateFocus($true)
            Wait-PianinoText 'Order loss of focus cancels clear' 262 0
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order focus return needs another confirmation' 262 1
            $window.ClickSync(230,210)
            Wait-PianinoText 'Order selecting another row cancels clear' 262 0
            Test-PianinoOrderRows 'clear canceled' @(1,3) 3
            Test-PianinoOrderHash 'canceled clear' $orderBase
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order confirm visible clear' 262 1
            Wait-PianinoText 'Order both favorites in confirmation' 269 2
            Save-PianinoFrame order-clear-visible Ready 880 520
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order confirmation consumed' 262 0
            Wait-PianinoText 'Order hidden track still in library' 191 1
            Wait-PianinoText 'Order both visible favorites removed' 195 0
            Wait-PianinoText 'Order library undo offered' 268 1
            $window.ClickSync(335,130)
            Test-PianinoOrderRows 'hidden survivor' @(2) 2
            $evidence.order['cleared_library_sha256']=Get-PianinoOrderHash
            if($evidence.order.cleared_library_sha256 -eq $orderBase){throw 'Order library clear not persisted'}
        }elseif($stage -eq 'LibraryUndo'){
            Test-PianinoOrderHash 'library clear persisted' $evidence.order.cleared_library_sha256
            Test-PianinoOrderRows 'survivor after launch' @(2) 2
            Wait-PianinoText 'Order library undo after launch' 268 1
            $window.ClickSync(748,472)
            Wait-PianinoText 'Order library undo consumed' 268 0
            Test-PianinoOrderRows 'library undo' @(2,1,3) 2
            Test-PianinoOrderHash 'library undo' $orderBase
            $evidence.order['restored_library_sha256']=Get-PianinoOrderHash
            Open-PianinoOrderSet 'persisted set' 0 3
            Test-PianinoOrderRows 'collection independent' @(1,3,2) 2
            Wait-PianinoText 'Order current ID follows set switch' 194 2
            $window.ClickSync(275,94)
            $window.TypeScore('закат')
            Test-PianinoOrderRows 'single match' @(2) 2
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order confirm whole set' 262 1
            Wait-PianinoText 'Order all members even under search' 269 3
            Test-PianinoOrderHash 'set confirmation' $orderBase
            Save-PianinoFrame order-clear-set Ready 880 520
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order clear membership only' 191 3
            Wait-PianinoText 'Order empty set after clear' 192 0
            Wait-PianinoText 'Order set undo available' 268 1
            Wait-PianinoText 'Order no library deletion' 196 0
            $window.ClickSync(335,130)
            Wait-PianinoText 'Order undo scoped to set' 268 0
            Test-PianinoOrderRows 'library intact' @(2,1,3) 2
            Open-PianinoOrderSet 'other set intact' 1 3
            Test-PianinoOrderRows 'other set preserved' @(1,2,3) 2
            $evidence.order['cleared_set_sha256']=Get-PianinoOrderHash
            if($evidence.order.cleared_set_sha256 -eq $orderBase){throw 'Order set clear not persisted'}
        }else{
            Test-PianinoOrderHash 'set clear persisted' $evidence.order.cleared_set_sha256
            Test-PianinoOrderRows 'first manual ID after launch' @(2,1,3) 2
            Wait-PianinoText 'Order library has no pending undo' 268 0
            Open-PianinoOrderSet 'empty after launch' 0 0
            Test-PianinoOrderRows 'empty list' @() 0
            Wait-PianinoText 'Order set undo after launch' 268 1
            $window.ClickSync(748,472)
            Wait-PianinoText 'Order set undo consumed' 268 0
            Test-PianinoOrderRows 'set undo' @(1,3,2) 1
            Test-PianinoOrderHash 'set undo' $orderBase
            $evidence.order['restored_set_sha256']=Get-PianinoOrderHash
            Save-PianinoFrame order-restored Ready 880 520
            $window.ClickSync(335,130)
            Test-PianinoOrderRows 'return follows ID' @(2,1,3) 1
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order clear all requires confirmation' 269 3
            $window.ClickSync(530,472)
            Wait-PianinoText 'Order all removed' 191 0
            Wait-PianinoText 'Order clear all reversible' 268 1
            $window.ClickSync(748,472)
            Test-PianinoOrderRows 'undo all' @(2,1,3) 2
            Test-PianinoOrderHash 'undo all' $orderBase
            $window.Tap(27)
        }
        if($stage -ne 'SetUndo'){$window.ClickSync(99,472)}
        Wait-PianinoText "Order $stage left order mode" 261 0
        Wait-PianinoText "Order $stage library still open" 190 1
        $window.ClickSync(90,472)
        Wait-PianinoText "Order $stage library closed" 190 0
        Wait-PianinoState Ready "Order $stage studio restored"
        Wait-PianinoText "Order $stage studio attacks" 70 $orderOldNotes
        Wait-PianinoText "Order $stage studio chart" 178 $orderOldChart
        Wait-PianinoText "Order $stage no audition" 43 0
        Close-PianinoRun Ready
        foreach($name in $qSources.Keys){
            if((Get-FileHash -LiteralPath (Join-Path $qFolder $name)).Hash -ne $qHashes[$name]){
                throw "Order $stage source changed $name"
            }
        }
    }
    $evidence.order['checks']=$evidence.notation.checks.Count-$orderChecks
    $evidence.order['clean_exits']=$evidence.closed_runs.Count-$orderRuns
    Write-Host "M1_ORDER_PASS $($evidence.order.checks) checks, $($evidence.order.clean_exits) clean exits"


    # M1.46. The audit must check every library entry, regardless of the current view.
    $keyProfile='F2,F3,F4'
    $auditChecks=$evidence.notation.checks.Count
    $auditRuns=$evidence.closed_runs.Count
    $auditRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Поиск совпадений')).FullName
    $auditIndex=[IO.Directory]::CreateDirectory((Join-Path $auditRoot 'Индекс')).FullName
    $auditFolder=[IO.Directory]::CreateDirectory((Join-Path $auditRoot 'Источники')).FullName
    $auditPath=Join-Path $auditIndex 'music.pnlib'
    $auditFixture=Join-Path $fixtureDir 't08-tail.autoplay'
    function Get-PianinoAuditHash([string]$Path){
        (Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant()
    }
    $auditBytes=[IO.File]::ReadAllBytes($auditFixture)
    $auditText=[Text.Encoding]::ASCII.GetString($auditBytes)
    # Change the document duration and the first TimedNotes duration only.
    # The last MidiEvents TimeMs value remains 7000 in all four documents.
    if($auditText -match '[^\x00-\x7f]' -or ($auditBytes -gt 127).Count -ne 0 -or
       [regex]::Matches($auditText,'"DurationMs":7000,').Count -ne 2){
        throw 'Audit unexpected t08-tail fixture'
    }
    $auditLong=$auditText.Replace('"DurationMs":7000,','"DurationMs":7100,')
    $auditSongs=[ordered]@{
        '01 Утро.autoplay'=$auditText
        '02 Луна.autoplay'=$auditText+[char]10
        '03 Дождь.autoplay'=$auditLong
        '04 Рассвет.autoplay'=$auditLong+' '
    }
    $auditHashes=[ordered]@{}
    foreach($name in $auditSongs.Keys){
        $part=Join-Path $auditFolder $name
        [IO.File]::WriteAllText($part,$auditSongs[$name],[Text.Encoding]::ASCII)
        $auditHashes[$name]=Get-PianinoAuditHash $part
    }
    if(@($auditHashes.Values | Sort-Object -Unique).Count -ne 4 -or
       $auditHashes['01 Утро.autoplay'] -ne (Get-PianinoAuditHash $auditFixture)){
        throw 'Audit expected four different documents including one exact fixture copy'
    }
    $evidence['audit']=[ordered]@{source_sha256=$auditHashes}
    function Test-PianinoAuditView([string]$Step){
        Wait-PianinoText "Audit $Step report closed" 270 0
        Wait-PianinoText "Audit $Step mode retained" 261 1
        Wait-PianinoText "Audit $Step library count" 191 4
        Wait-PianinoText "Audit $Step one search result" 192 1
        Wait-PianinoText "Audit $Step one marked" 193 1
        Wait-PianinoText "Audit $Step retained focus" 263 2
        Wait-PianinoText "Audit $Step visible ID" 264 2
    }
    function Open-PianinoAudit([string]$Step,[int]$Read,[int]$Groups,[int]$Members,[int]$Failures){
        $window.ClickSync(400,32)
        Wait-PianinoText "Audit $Step report open" 270 1
        # Small files may finish before the first poll. Wait for the terminal report.
        Wait-PianinoText "Audit $Step complete" 271 2
        Wait-PianinoText "Audit $Step successfully checked" 272 $Read
        Wait-PianinoText "Audit $Step groups" 273 $Groups
        Wait-PianinoText "Audit $Step members" 274 $Members
        Wait-PianinoText "Audit $Step unavailable" 275 $Failures
        Wait-PianinoText "Audit $Step entire library" 276 4
        $hash=Get-PianinoAuditHash $auditPath
        if($hash -ne $evidence.audit.index_sha256){throw "Audit $Step changed the index"}
        $evidence.audit[$Step]=[ordered]@{read=$Read;groups=$Groups;members=$Members;errors=$Failures;index_sha256=$hash}
    }

    $window=$null
    $child.Dispose()
    $child=$null
    $info.ArgumentList.Clear()
    foreach($item in @('--ci',$Bank,$Midi)){$info.ArgumentList.Add($item)}
    $info.Environment['PIANINO_LIBRARY_DIR']=$auditIndex
    $info.Environment['PIANINO_LIBRARY_INPUT']=$auditFolder
    try{$child=[Diagnostics.Process]::Start($info)}
    finally{
        [void]$info.Environment.Remove('PIANINO_LIBRARY_DIR')
        [void]$info.Environment.Remove('PIANINO_LIBRARY_INPUT')
    }
    $window=Get-PianinoWindow
    Wait-PianinoState Ready 'Audit start'
    Set-PianinoClientSize 880 520
    $window.SimulateFocus($true)
    $auditOldNotes=$window.Practice(70,0)
    $auditOldChart=$window.Practice(178,0)
    Click-PianinoStudioNav 3
    Wait-PianinoText 'Audit library' 190 1
    Wait-PianinoText 'Audit empty index' 191 0
    $window.ClickSync(108,94)
    Wait-PianinoText 'Audit four distinct byte hashes accepted' 191 4
    Wait-PianinoText 'Audit import finished' 198 0
    $evidence.audit['index_sha256']=Get-PianinoAuditHash $auditPath
    $window.ClickSync(275,94)
    $window.TypeScore('луна')
    $window.ClickSync(780,130)
    Test-PianinoAuditView 'before scan'
    Open-PianinoAudit 'complete' 4 2 4 0
    Save-PianinoFrame audit-group Ready 880 520
    $window.ClickSync(100,472)
    Test-PianinoAuditView 'after back'

    $auditFourth=Join-Path $auditFolder '04 Рассвет.autoplay'
    $auditAway=Join-Path $auditRoot 'Временно недоступна.autoplay'
    [IO.File]::Move($auditFourth,$auditAway)
    try{
        Open-PianinoAudit 'missing' 3 1 2 1
        Save-PianinoFrame audit-missing Ready 880 520
    }finally{
        [IO.File]::Move($auditAway,$auditFourth)
    }
    $window.Tap(27)
    Test-PianinoAuditView 'after Escape'
    $window.Tap(27)
    Wait-PianinoText 'Audit leave order mode' 261 0
    Wait-PianinoText 'Audit library retained' 190 1
    Wait-PianinoText 'Audit search preserved' 192 1
    Wait-PianinoText 'Audit selection preserved' 263 2
    $window.ClickSync(90,472)
    Wait-PianinoText 'Audit library closed' 190 0
    Wait-PianinoState Ready 'Audit studio restored'
    Wait-PianinoText 'Audit studio attacks' 70 $auditOldNotes
    Wait-PianinoText 'Audit studio chart' 178 $auditOldChart
    Wait-PianinoText 'Audit no audition' 43 0
    Close-PianinoRun Ready
    $evidence.audit['final_index_sha256']=Get-PianinoAuditHash $auditPath
    if($evidence.audit.final_index_sha256 -ne $evidence.audit.index_sha256){throw 'Audit index changed on close'}
    $auditAfter=[ordered]@{}
    foreach($name in $auditSongs.Keys){
        $auditAfter[$name]=Get-PianinoAuditHash (Join-Path $auditFolder $name)
        if($auditAfter[$name] -ne $auditHashes[$name]){throw "Audit source changed $name"}
    }
    $evidence.audit['final_source_sha256']=$auditAfter
    $evidence.audit['checks']=$evidence.notation.checks.Count-$auditChecks
    $evidence.audit['clean_exits']=$evidence.closed_runs.Count-$auditRuns
    Write-Host "M1_AUDIT_PASS $($evidence.audit.checks) checks, $($evidence.audit.clean_exits) clean exits"


    # M1.47. Only disposable MIDI copies move. All three runs share one private index.
    $keyProfile='F2,F3,F4'
    $studioChecks=$evidence.notation.checks.Count
    $studioRuns=$evidence.closed_runs.Count
    $studioRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Запись из студии')).FullName
    $studioIndex=[IO.Directory]::CreateDirectory((Join-Path $studioRoot 'Music')).FullName
    $studioPath=Join-Path $studioIndex 'music.pnlib'
    $studioFolder=[IO.Directory]::CreateDirectory((Join-Path $studioRoot 'Новая папка')).FullName
    $studioScore=Join-Path $studioRoot 'Утро.autoplay'
    $studioOriginal=Join-Path $studioRoot 'Старая запись.mid'
    $studioMoved=Join-Path $studioFolder 'Переехавший этюд.midi'
    $studioWrong=Join-Path $studioRoot 'Другая мелодия.mid'
    $studioHeld=Join-Path $studioRoot 'Отложенный этюд.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$studioScore)
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$studioOriginal)
    [IO.File]::Copy((Join-Path $fixtureDir 'p06-dusk.mid'),$studioMoved)
    function Get-PianinoStudioHash([string]$Path){
        (Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant()
    }
    $evidence['studio_save']=[ordered]@{
        score_sha256=Get-PianinoStudioHash $studioScore
        midi_sha256=Get-PianinoStudioHash $studioOriginal
        wrong_sha256=Get-PianinoStudioHash $studioMoved
        native_picker=$false
    }
    if($evidence.studio_save.midi_sha256 -eq $evidence.studio_save.wrong_sha256){
        throw 'StudioSave expected different MIDI files'
    }
    function Get-PianinoStudioProjects {
        [IO.Directory]::GetFiles($studioIndex,'*.pianino',[IO.SearchOption]::AllDirectories) | Sort-Object
    }
    function Get-PianinoStudioStamp {
        # Include names, bytes and last-write times so even an identical rewrite fails.
        $records=foreach($path in @($studioPath)+@(Get-PianinoStudioProjects)){
            "$path|$(Get-PianinoStudioHash $path)|$([IO.File]::GetLastWriteTimeUtc($path).Ticks)"
        }
        $records -join "`n"
    }
    function Test-PianinoStudioProject([string]$Path,[string]$Source){
        $bytes=[IO.File]::ReadAllBytes($Path)
        $original=[Convert]::ToHexString([IO.File]::ReadAllBytes($Source))
        if([Text.Encoding]::ASCII.GetString($bytes,0,6) -cne 'PNPROJ' -or
           -not [Convert]::ToHexString($bytes).Contains($original)){
            throw 'StudioSave missing project signature or embedded original'
        }
    }
    function Open-PianinoStudioMusic([string]$Step,[int]$Linked){
        Click-PianinoStudioNav 3
        Wait-PianinoText "StudioSave $Step library" 190 1
        Wait-PianinoText "StudioSave $Step bound ID" 278 $Linked
        Wait-PianinoText "StudioSave $Step fresh session" 280 0
        Wait-PianinoText "StudioSave $Step idle" 198 0
        Wait-PianinoText "StudioSave $Step no prompt" 277 0
    }
    function Save-PianinoStudioMusic([string]$Step,[int]$Id,[int]$Count,[int]$SetId){
        $before=Get-PianinoStudioStamp
        $window.ClickSync(751,32)
        Wait-PianinoText "StudioSave $Step confirmation" 277 1
        Wait-PianinoText "StudioSave $Step no early save" 280 ($Count-1)
        if((Get-PianinoStudioStamp) -cne $before){throw "StudioSave $Step changed disk before confirmation"}
        if($Step -eq 'first'){Save-PianinoFrame studio-confirm Ready 880 520}
        $window.ClickSync(751,32)
        Wait-PianinoText "StudioSave $Step prompt consumed" 277 0
        Wait-PianinoText "StudioSave $Step applied" 280 $Count
        Wait-PianinoText "StudioSave $Step finished" 198 0
        Wait-PianinoText "StudioSave $Step no error" 197 0
        Wait-PianinoText "StudioSave $Step order controls" 261 1
        Wait-PianinoText "StudioSave $Step current set" 267 $SetId
        Wait-PianinoText "StudioSave $Step selected ID" 263 $Id
        Wait-PianinoText "StudioSave $Step bound ID" 278 $Id
        Wait-PianinoText "StudioSave $Step one marked" 193 1
        Wait-PianinoText "StudioSave $Step catalog size" 191 $Id
        Wait-PianinoText "StudioSave $Step visible rows" 192 $Id
        Wait-PianinoText "StudioSave $Step project count" 279 $Id
        if(@(Get-PianinoStudioProjects).Count -ne $Id){throw "StudioSave $Step unexpected project files"}
    }
    function Open-PianinoStudioSong([string]$Step,[int]$Id,[int]$Notes,[int]$Events){
        $window.ClickSync(230,(170+40*($Id-1)))
        Wait-PianinoText "StudioSave $Step selected" 263 $Id
        $window.ClickSync(755,472)
        Wait-PianinoText "StudioSave $Step opened" 190 0
        Wait-PianinoState Ready "StudioSave $Step ready"
        Wait-PianinoText "StudioSave $Step notes" 70 $Notes
        Wait-PianinoText "StudioSave $Step archive events" 46 $Events
        Wait-PianinoText "StudioSave $Step playback chart" 178 $Notes
        Wait-PianinoText "StudioSave $Step no audition" 43 0
    }
    foreach($stage in 'Store','Reopen','Standalone'){
        $window=$null
        $child.Dispose()
        $child=$null
        $info.ArgumentList.Clear()
        $studioInput=if($stage -eq 'Store'){$studioScore}else{$Midi}
        foreach($item in @('--ci',$Bank,$studioInput)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_LIBRARY_DIR']=$studioIndex
        if($stage -eq 'Store'){
            $info.Environment['PIANINO_LIBRARY_INPUT']=$studioOriginal
            $info.Environment['PIANINO_MUSIC_LOCATE']=$studioMoved
        }
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            foreach($entry in 'PIANINO_LIBRARY_DIR','PIANINO_LIBRARY_INPUT','PIANINO_MUSIC_LOCATE'){
                [void]$info.Environment.Remove($entry)
            }
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "StudioSave $stage"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Open-PianinoStudioMusic $stage 0
        if($stage -eq 'Store'){
            Wait-PianinoText 'StudioSave source notes' 70 2
            Wait-PianinoText 'StudioSave source events' 46 4
            Wait-PianinoText 'StudioSave private library empty' 191 0
            $window.ClickSync(435,94)
            Wait-PianinoText 'StudioSave picker' 240 1
            $window.ClickSync(95,94)
            Wait-PianinoText 'StudioSave create empty set' 241 1
            $window.TypeScore('Соло')
            $window.Letter(13,[char]13)
            Wait-PianinoText 'StudioSave name accepted' 241 0
            Wait-PianinoText 'StudioSave set starts empty' 244 0
            $window.ClickSync(230,472)
            Wait-PianinoText 'StudioSave set active' 267 1
            $window.ClickSync(625,94)
            $window.ClickSync(275,94)
            $window.TypeScore('несуществующее')
            $window.ClickSync(780,130)
            Wait-PianinoText 'StudioSave order open' 261 1
            Save-PianinoStudioMusic first 1 1 1
            $studioFirst=@(Get-PianinoStudioProjects)[0]
            Test-PianinoStudioProject $studioFirst $studioScore
            $evidence.studio_save['first_project_sha256']=Get-PianinoStudioHash $studioFirst
            $evidence.studio_save['first_index_sha256']=Get-PianinoStudioHash $studioPath
            $studioFirstStamp=Get-PianinoStudioStamp
            Save-PianinoFrame studio-saved Ready 880 520
            Save-PianinoStudioMusic repeat 1 2 1
            if((Get-PianinoStudioStamp) -cne $studioFirstStamp){throw 'StudioSave repeated save rewrote project or index'}
            $evidence.studio_save['repeat_unchanged']=$true
            $window.ClickSync(99,472)
            Wait-PianinoText 'StudioSave leave order' 261 0
            $window.ClickSync(335,130)
            Wait-PianinoText 'StudioSave all songs' 267 0
            $window.ClickSync(108,94)
            Wait-PianinoText 'StudioSave MIDI imported' 191 2
            Wait-PianinoText 'StudioSave scan complete' 198 0
            $window.ClickSync(230,210)
            Wait-PianinoText 'StudioSave moved song selected' 263 2
            $window.ClickSync(205,472)
            Wait-PianinoText 'StudioSave favorite before move' 195 1
            $studioBeforeMove=Get-PianinoStudioStamp
            $evidence.studio_save['before_move_sha256']=Get-PianinoStudioHash $studioPath
            [IO.File]::Move($studioOriginal,$studioHeld)
            $window.ClickSync(755,472)
            Wait-PianinoText 'StudioSave missing source refused' 197 1
            Wait-PianinoText 'StudioSave missing source retains studio' 278 1
            $window.ClickSync(780,130)
            Wait-PianinoText 'StudioSave locate controls' 261 1
            Wait-PianinoText 'StudioSave previous error cleared' 197 0
            $window.ClickSync(590,32)
            Wait-PianinoText 'StudioSave different valid MIDI refused' 197 1
            Wait-PianinoText 'StudioSave rejected lookup done' 198 0
            Wait-PianinoText 'StudioSave rejected lookup retains selection' 263 2
            Wait-PianinoText 'StudioSave rejected lookup retains binding' 278 1
            Wait-PianinoText 'StudioSave rejected lookup retains events' 46 4
            if((Get-PianinoStudioStamp) -cne $studioBeforeMove){throw 'StudioSave rejected lookup changed files'}
            Save-PianinoFrame studio-wrong-file Ready 880 520
            [IO.File]::Move($studioMoved,$studioWrong)
            [IO.File]::Move($studioHeld,$studioMoved)
            $window.ClickSync(590,32)
            Wait-PianinoText 'StudioSave exact lookup done' 198 0
            Wait-PianinoText 'StudioSave relocated exact bytes' 197 0
            Wait-PianinoText 'StudioSave moved ID retained' 263 2
            Wait-PianinoText 'StudioSave locate did not switch studio' 278 1
            Wait-PianinoText 'StudioSave moved favorite' 195 1
            Wait-PianinoText 'StudioSave no new row' 191 2
            Wait-PianinoText 'StudioSave no new project' 279 1
            $evidence.studio_save['moved_index_sha256']=Get-PianinoStudioHash $studioPath
            if($evidence.studio_save.moved_index_sha256 -eq $evidence.studio_save.before_move_sha256){
                throw 'StudioSave exact lookup did not persist the new path'
            }
            Save-PianinoFrame studio-located Ready 880 520
            $window.ClickSync(99,472)
            Wait-PianinoText 'StudioSave leave locate' 261 0
            $window.ClickSync(90,472)
            Wait-PianinoText 'StudioSave leave catalog' 190 0
        }elseif($stage -eq 'Reopen'){
            Wait-PianinoText 'StudioSave restart two entries' 191 2
            Wait-PianinoText 'StudioSave restart one project' 279 1
            if((Get-PianinoStudioHash $studioPath) -ne $evidence.studio_save.moved_index_sha256){
                throw 'StudioSave unexpected index after restart'
            }
            $window.ClickSync(435,94)
            Wait-PianinoText 'StudioSave persisted set' 244 1
            $window.ClickSync(230,472)
            Wait-PianinoText 'StudioSave persisted set open' 267 1
            Wait-PianinoText 'StudioSave set contains only project' 192 1
            Open-PianinoStudioSong 'saved score' 1 2 4
            Wait-PianinoText 'StudioSave original first pitch' 71 60
            Save-PianinoFrame studio-reopened Ready 880 520
            Open-PianinoStudioMusic 'after score' 1
            Open-PianinoStudioSong 'relocated MIDI' 2 6 -1
            Open-PianinoStudioMusic 'after MIDI' 2
            $window.ClickSync(230,170)
            Wait-PianinoText 'StudioSave different row highlighted' 263 1
            $window.ClickSync(780,130)
            Save-PianinoStudioMusic convert 2 1 0
            Wait-PianinoText 'StudioSave converted favorite retained' 195 1
            $studioSecond=@(Get-PianinoStudioProjects | Where-Object {$_ -ne $studioFirst})[0]
            Test-PianinoStudioProject $studioSecond $studioMoved
            $evidence.studio_save['second_project_sha256']=Get-PianinoStudioHash $studioSecond
            $evidence.studio_save['final_index_sha256']=Get-PianinoStudioHash $studioPath
            $studioFinalStamp=Get-PianinoStudioStamp
            Save-PianinoFrame studio-converted Ready 880 520
            $window.ClickSync(99,472)
            Wait-PianinoText 'StudioSave leave conversion' 261 0
            $window.ClickSync(90,472)
            Wait-PianinoText 'StudioSave leave converted catalog' 190 0
        }else{
            Wait-PianinoText 'StudioSave both projects on disk' 279 2
            Wait-PianinoText 'StudioSave two stable IDs' 191 2
            Wait-PianinoText 'StudioSave persisted favorite' 195 1
            Open-PianinoStudioSong 'self-contained MIDI project' 2 6 -1
            if((Get-PianinoStudioStamp) -cne $studioFinalStamp){throw 'StudioSave opening project changed files'}
        }
        Close-PianinoRun Ready
        if($stage -eq 'Reopen'){[IO.File]::Move($studioMoved,$studioHeld)}
        $remaining=if($stage -eq 'Store'){$studioMoved}else{$studioHeld}
        if([IO.File]::Exists($studioOriginal) -or
           (Get-PianinoStudioHash $studioScore) -ne $evidence.studio_save.score_sha256 -or
           (Get-PianinoStudioHash $remaining) -ne $evidence.studio_save.midi_sha256 -or
           (Get-PianinoStudioHash $studioWrong) -ne $evidence.studio_save.wrong_sha256 -or
           (Get-PianinoStudioHash $studioFirst) -ne $evidence.studio_save.first_project_sha256){
            throw "StudioSave $stage unexpectedly changed a source or the first project"
        }
    }
    $evidence.studio_save['checks']=$evidence.notation.checks.Count-$studioChecks
    $evidence.studio_save['clean_exits']=$evidence.closed_runs.Count-$studioRuns
    Write-Host "M1_STUDIO_SAVE_PASS $($evidence.studio_save.checks) checks, $($evidence.studio_save.clean_exits) clean exits"

    # M1.48. Exercise the real close, switch, restore and transport commands.
    # Simulate another writer only by swapping two complete, app-written
    # records. The test never writes a fabricated ID, position or checksum.
    $keyProfile='F2,F3,F4'
    $sessionChecks=$evidence.notation.checks.Count
    $sessionRuns=$evidence.closed_runs.Count
    $sessionRoot=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Сеанс студии')).FullName
    $sessionIndex=Join-Path $sessionRoot 'Music'
    $sessionHistory=Join-Path $sessionRoot 'Versions'
    $sessionPath=Join-Path $sessionIndex 'studio.pns'
    $sessionLibrary=Join-Path $sessionIndex 'music.pnlib'
    $sessionCopy=Join-Path $sessionRoot 'Возврат.pianino'
    $sessionFolder=[IO.Directory]::CreateDirectory((Join-Path $sessionRoot 'Партии')).FullName
    $sessionA=Join-Path $sessionFolder '01 Этюд.mid'
    $sessionB=Join-Path $sessionFolder '02 Утро.autoplay'
    $sessionC=Join-Path $sessionRoot 'Закат.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$sessionA)
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$sessionB)
    [IO.File]::Copy((Join-Path $fixtureDir 'p06-dusk.mid'),$sessionC)
    Save-PianinoLoadingFile $sessionB 'loading-session.autoplay'
    Save-PianinoLoadingFile $sessionC 'loading-current.mid'
    $evidence['session']=[ordered]@{
        first_sha256=Get-PianinoStudioHash $sessionA
        second_sha256=Get-PianinoStudioHash $sessionB
        startup_sha256=Get-PianinoStudioHash $sessionC
        native_picker=$false
    }
    function Open-PianinoSessionLibrary([string]$Step,[int]$Linked){
        Click-PianinoStudioNav 3
        Wait-PianinoText "Session $Step library" 190 1
        Wait-PianinoText "Session $Step binding" 278 $Linked
    }
    function Test-PianinoSessionChoice([string]$Step,[int]$Id,[int]$Frame){
        Wait-PianinoText "Session $Step pane" 281 1
        Wait-PianinoText "Session $Step displayed ID" 282 $Id
        Wait-PianinoText "Session $Step displayed cue" 283 $Frame
        Wait-PianinoText "Session $Step draft present" 284 1
        Wait-PianinoText "Session $Step no error" 285 0
    }
    function Test-PianinoSessionReady([string]$Step,[int]$Id,[int]$Frame,[int]$Notes){
        Wait-PianinoText "Session $Step back in studio" 190 0
        Wait-PianinoState Ready "Session $Step silent"
        Wait-PianinoText "Session $Step bound ID" 286 $Id
        Wait-PianinoText "Session $Step notes" 70 $Notes
        Wait-PianinoText "Session $Step chart" 178 $Notes
        Wait-PianinoText "Session $Step no audition" 43 0
        Wait-PianinoText "Session $Step position" 0 $Frame
        Start-Sleep -Milliseconds 90
        if($window.State() -ne 'Ready' -or $window.Practice(0,0) -ne $Frame){
            throw "Session $Step started playback or changed the cue"
        }
    }
    foreach($stage in 'Store','Draft','Continue','Reset'){
        $window=$null
        $child.Dispose()
        $child=$null
        if($stage -in 'Continue','Reset'){[IO.File]::WriteAllBytes($sessionPath,$sessionPausedBytes)}
        $info.ArgumentList.Clear()
        foreach($item in @('--ci',$Bank,$sessionC)){$info.ArgumentList.Add($item)}
        $info.Environment['PIANINO_LIBRARY_DIR']=$sessionIndex
        $info.Environment['PIANINO_LIBRARY_INPUT']=$sessionFolder
        $info.Environment['PIANINO_RECOVERY_DIR']=$sessionHistory
        $info.Environment['PIANINO_RESTORE_PROJECT']=$sessionCopy
        if($stage -eq 'Continue'){$info.Environment['PIANINO_PAUSE_LOCAL_LOAD']=[IO.Path]::GetFileName($sessionB)}
        try{$child=[Diagnostics.Process]::Start($info)}
        finally{
            foreach($entry in 'PIANINO_LIBRARY_DIR','PIANINO_LIBRARY_INPUT','PIANINO_RECOVERY_DIR','PIANINO_RESTORE_PROJECT','PIANINO_PAUSE_LOCAL_LOAD'){
                [void]$info.Environment.Remove($entry)
            }
        }
        $window=Get-PianinoWindow
        Wait-PianinoState Ready "Session $stage startup"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText "Session $stage no automatic position" 0 0
        Wait-PianinoText "Session $stage no automatic link" 286 0
        $sessionStartupNotes=$window.Practice(70,0)
        Open-PianinoSessionLibrary $stage 0
        if($stage -eq 'Store'){
            Wait-PianinoText 'Session isolated library' 191 0
            $window.ClickSync(108,94)
            Wait-PianinoText 'Session import both' 191 2
            Wait-PianinoText 'Session import finished' 198 0
            $evidence.session['index_sha256']=Get-PianinoStudioHash $sessionLibrary
            Save-PianinoLoadingFile $sessionLibrary 'loading-session-library.pnlib'
            $window.ClickSync(230,170)
            Wait-PianinoText 'Session selected first row' 263 1
            $window.ClickSync(755,472)
            Test-PianinoSessionReady 'first song' 1 0 6
            Open-PianinoSessionLibrary 'switch' 1
            $window.ClickSync(230,210)
            Wait-PianinoText 'Session selected second row' 263 2
            $window.ClickSync(755,472)
            Test-PianinoSessionReady 'second song' 2 0 2
            Wait-PianinoText 'Session active archive' 46 4
            $sessionPin=@([IO.Directory]::GetFiles($sessionHistory,'*.pnversion') | Sort-Object -Descending)[0]
            $sessionPinBytes=[IO.File]::ReadAllBytes($sessionPin)
            if($sessionPinBytes[28] -ne 2){throw 'Session missing pre-switch version'}
            $evidence.session['pin_sha256']=Get-PianinoVersionHash $sessionPin
            $window.Tap(0x71)
            Wait-PianinoState Playing 'Session explicit start'
            $limit=$clock.ElapsedMilliseconds+2500
            while($window.Practice(0,0) -lt 13230){
                if($clock.ElapsedMilliseconds -gt $limit){throw 'Session source did not advance'}
                Start-Sleep -Milliseconds 12
            }
            $window.Tap(0x72)
            Wait-PianinoState Paused 'Session pause before closing'
            $sessionCue=$window.Practice(0,0)
            if($sessionCue -lt 13230 -or $sessionCue -gt 220500){throw "Session unexpected paused position $sessionCue"}
            $evidence.session['paused_frame']=$sessionCue
            Close-PianinoRun Paused
            $sessionPausedBytes=[IO.File]::ReadAllBytes($sessionPath)
            $evidence.session['paused_sha256']=Get-PianinoStudioHash $sessionPath
            Save-PianinoLoadingFile $sessionPath 'loading-session-paused.pns'
            $sessionLast=@([IO.Directory]::GetFiles($sessionHistory,'*.pnversion') | Sort-Object -Descending)[0]
            $evidence.session['latest_version_sha256']=Get-PianinoVersionHash $sessionLast
            if($evidence.session.latest_version_sha256 -eq $evidence.session.pin_sha256){
                throw 'Session close did not preserve a second distinct version'
            }
        }else{
            $window.ClickSync(319,32)
            Test-PianinoSessionChoice $stage 2 $sessionCue
            if($stage -eq 'Draft'){
                Save-PianinoFrame resume-choices Ready 880 520
                # Corrupt the payload only. A valid newer version must not be used in its place.
                $badPin=$sessionPinBytes.Clone()
                $badPin[-1]=$badPin[-1] -bxor 1
                try{
                    [IO.File]::WriteAllBytes($sessionPin,$badPin)
                    $window.ClickSync(699,327)
                    Wait-PianinoText 'Session corrupt pin refused' 285 1
                    Wait-PianinoText 'Session corrupt pin retained source' 70 $sessionStartupNotes
                    Wait-PianinoText 'Session corrupt pin no new link' 286 0
                    if([IO.File]::Exists($sessionCopy)){throw 'Session corrupt pin published a backup'}
                }finally{[IO.File]::WriteAllBytes($sessionPin,$sessionPinBytes)}
                $window.ClickSync(758,472)
                Test-PianinoSessionChoice 'retry' 2 $sessionCue
                [IO.File]::WriteAllText($sessionCopy,'occupied')
                $window.ClickSync(699,327)
                Wait-PianinoText 'Session occupied target refused' 285 1
                Wait-PianinoText 'Session occupied target retained source' 70 $sessionStartupNotes
                if([IO.File]::ReadAllText($sessionCopy) -cne 'occupied'){throw 'Session overwrote occupied target'}
                [IO.File]::Delete($sessionCopy)
                $window.ClickSync(699,327)
                Test-PianinoSessionReady 'guarded first' 1 0 6
                $evidence.session['copy_sha256']=Get-PianinoStudioHash $sessionCopy
                if($evidence.session.copy_sha256 -ne $evidence.session.pin_sha256){
                    throw 'Session restored a different version'
                }
                Save-PianinoFrame resume-draft Ready 880 520
                Close-PianinoRun Ready
                $sessionNewer=[IO.File]::ReadAllBytes($sessionPath)
                $evidence.session['newer_sha256']=Get-PianinoStudioHash $sessionPath
                Save-PianinoLoadingFile $sessionPath 'loading-session-newer.pns'
                if($evidence.session.newer_sha256 -eq $evidence.session.paused_sha256){
                    throw 'Session did not record the first song after restore'
                }
            }else{
                if($stage -eq 'Continue'){
                    # Another valid score of the same type but with a changed tail.
                    $sessionOrig=[IO.File]::ReadAllBytes($sessionB)
                    $sessionChanged=[IO.File]::ReadAllText($sessionB).Replace('7000','7100')
                    try{
                        [IO.File]::WriteAllText($sessionB,$sessionChanged)
                        $evidence.session['substitution_sha256']=Get-PianinoStudioHash $sessionB
                        if($evidence.session.substitution_sha256 -eq $evidence.session.second_sha256){throw 'Session invalid test substitution'}
                        $window.ClickSync(699,194)
                        Wait-PianinoText 'Session substituted file refused' 285 1
                        Wait-PianinoText 'Session substituted file retained source' 70 $sessionStartupNotes
                        Wait-PianinoText 'Session substituted file kept cue' 283 $sessionCue
                        Wait-PianinoText 'Session substituted file kept binding' 286 0
                        Wait-PianinoText 'Session substituted file no audition' 43 0
                        Wait-PianinoLoadingState 'session-file-refused' 5 3 1 0 1 30 -1 0 0
                        Save-PianinoFrame resume-changed Ready 880 520
                    }finally{[IO.File]::WriteAllBytes($sessionB,$sessionOrig)}
                    if((Get-PianinoStudioHash $sessionPath) -ne $evidence.session.paused_sha256){throw 'Session rejection changed record'}
                    [IO.File]::WriteAllBytes($sessionPath,$sessionNewer)
                    Wait-PianinoText 'Session displayed song survives newer record' 282 2
                    Wait-PianinoText 'Session displayed cue survives newer record' 283 $sessionCue
                    $loading=[ordered]@{
                        library_sha256_before=Get-PianinoStudioHash $sessionLibrary
                        record_sha256_before=Get-PianinoStudioHash $sessionPath
                        source_sha256=Get-PianinoStudioHash $sessionB
                        current_sha256=Get-PianinoStudioHash $sessionC
                    }
                    $evidence.document_loading['session']=$loading
                    $window.ClickSync(699,194)
                    Wait-PianinoLoadingState 'session-held' 5 0 1 0 1 30 -1 0 0 0 2
                    Measure-PianinoLoading 'session-held'
                    Save-PianinoLoadingFrame 'loading-session-held'
                    $window.Tap(27)
                    Wait-PianinoLoadingState 'session-cancelled' 5 2 1 1 1 30 -1 0 0
                    if($window.Practice(190,0) -ne 1 -or $window.Practice(282,0) -ne 2 -or $window.Practice(283,0) -ne $sessionCue){
                        throw 'Cancelled Continue lost the displayed choice or library pane'
                    }
                    $loading['record_sha256_after_cancel']=Get-PianinoStudioHash $sessionPath
                    $window.ClickSync(699,194)
                    Wait-PianinoLoadingState 'session-stale-held' 5 0 1 1 1 30 -1 0 0 0 2
                    $indexBytes=[IO.File]::ReadAllBytes($sessionLibrary)
                    $indexTime=[IO.File]::GetLastWriteTimeUtc($sessionLibrary)
                    $changedIndex=[byte[]]$indexBytes.Clone()
                    $changedIndex[-1]=$changedIndex[-1] -bxor 1
                    try {
                        [IO.File]::WriteAllBytes($sessionLibrary,$changedIndex)
                        $loading['library_mutated_sha256']=Get-PianinoStudioHash $sessionLibrary
                        [void]$window.Practice(690,1)
                        Wait-PianinoLoadingState 'session-stale-refused' 5 3 1 1 2 30 -1 0 0
                        if($window.Practice(285,0) -ne 1 -or $window.Practice(282,0) -ne 2 -or $window.Practice(283,0) -ne $sessionCue){
                            throw 'Stale Continue did not retain the captured choice with a visible refusal'
                        }
                        $loading['record_sha256_after_stale']=Get-PianinoStudioHash $sessionPath
                    } finally {
                        [IO.File]::WriteAllBytes($sessionLibrary,$indexBytes)
                        [IO.File]::SetLastWriteTimeUtc($sessionLibrary,$indexTime)
                    }
                    $loading['library_sha256_after']=Get-PianinoStudioHash $sessionLibrary
                }else{
                    # The same replacement becomes visible only on explicit refresh.
                    [IO.File]::WriteAllBytes($sessionPath,$sessionNewer)
                    $window.ClickSync(758,472)
                    Test-PianinoSessionChoice 'newer' 1 0
                    [IO.File]::WriteAllBytes($sessionPath,$sessionPausedBytes)
                    $window.ClickSync(758,472)
                    Test-PianinoSessionChoice 'earlier' 2 $sessionCue
                }
                $window.ClickSync(699,194)
                if($stage -eq 'Continue'){
                    Wait-PianinoLoadingState 'session-retry-held' 5 0 1 1 2 30 -1 0 0 0 2
                    [void]$window.Practice(690,1)
                }
                Test-PianinoSessionReady "$stage second" 2 $sessionCue 2
                Wait-PianinoText "Session $stage second archive" 46 4
                if($stage -eq 'Continue'){
                    Wait-PianinoLoadingState 'session-installed' 5 1 2 1 2 2 4 0 2 $sessionCue
                    $loading['record_sha256_after_open']=Get-PianinoStudioHash $sessionPath
                    if((Get-PianinoStudioHash $sessionPath) -ne $evidence.session.newer_sha256){throw 'Session overwrote newer choice on open'}
                    Save-PianinoFrame resume-ready Ready 880 520
                    $window.Tap(0x71)
                    Wait-PianinoState Playing 'Session resume by F2'
                    $firstResumed=$window.Practice(0,0)
                    if($firstResumed -lt $sessionCue){throw 'Session F2 restarted at zero'}
                    $evidence.session['first_playing_frame']=$firstResumed
                    $limit=$clock.ElapsedMilliseconds+2500
                    while($window.Practice(0,0) -lt $sessionCue+4410){
                        if($clock.ElapsedMilliseconds -gt $limit){throw 'Session did not continue from cue'}
                        Start-Sleep -Milliseconds 8
                    }
                    $evidence.session['continued_frame']=$window.Practice(0,0)
                    $window.Tap(0x73)
                    Wait-PianinoState Stopped 'Session F4 stopped playback'
                    Wait-PianinoText 'Session F4 reset position' 0 0
                    Close-PianinoRun Stopped
                    $evidence.session['after_stale_close_sha256']=Get-PianinoStudioHash $sessionPath
                    if($evidence.session.after_stale_close_sha256 -ne $evidence.session.newer_sha256){
                        throw 'Session stale close replaced newer record'
                    }
                }else{
                    $window.Tap(0x73)
                    Wait-PianinoText 'Session F4 before playback cleared cue' 0 0
                    Close-PianinoRun Ready
                }
            }
        }
        if((Get-PianinoStudioHash $sessionLibrary) -ne $evidence.session.index_sha256 -or
           (Get-PianinoStudioHash $sessionA) -ne $evidence.session.first_sha256 -or
           (Get-PianinoStudioHash $sessionB) -ne $evidence.session.second_sha256 -or
           (Get-PianinoStudioHash $sessionC) -ne $evidence.session.startup_sha256 -or
           (Get-PianinoVersionHash $sessionPin) -ne $evidence.session.pin_sha256){
            throw "Session $stage changed sources, protected draft or library"
        }
    }
    $evidence.session['final_index_sha256']=Get-PianinoStudioHash $sessionLibrary
    $evidence.session['checks']=$evidence.notation.checks.Count-$sessionChecks
    $evidence.session['clean_exits']=$evidence.closed_runs.Count-$sessionRuns
    Write-Host "M1_SESSION_PASS $($evidence.session.checks) checks, $($evidence.session.clean_exits) clean exits"


    $livePairChecks=@($evidence.client_surfaces | Where-Object {
        $_.name -eq 'playing-direct' -and $_.direct -and $_.same_owner_capture -and
        $_.matched -eq 1366*768
    })
    if ($livePairChecks.Count -ne 1) { throw 'Missing exact live owner frame-pair regression.' }
    $evidence['live_owner_pair_verified']=$true
    foreach ($frameName in 'queue-order','queue-wide') {
        if (@($evidence.client_surfaces | Where-Object { $_.name -eq $frameName }).Count -ne 1) {
            throw "Missing submitted frame check for $frameName"
        }
    }
    $evidence.closed_cleanly = $true
    $evidence['clipped_prints'] = [PianinoWindowProbe]::clipped
    $evidence['black_margin_prints'] = [PianinoWindowProbe]::blackMargins
    $evidence['client_only_recoveries'] = [PianinoWindowProbe]::clientOnlyRecoveries
    $evidence['direct_client_prints'] = [PianinoWindowProbe]::directClientPrints
    $evidence.passed = $true
    Write-Host "M1_WINDOW_PASS $($evidence.captures.Count) client and $($evidence.hud_captures.Count) HUD images, practice, focus, pause, duplicates, Virtual Piano, P04 calibration, T25 sources, T32 project restart, T27 review and retry, adaptive handoff, offer and $($evidence.closed_runs.Count) clean exits."
} catch {
    $evidence.failure = $_.Exception.Message
    throw
} finally {
    $env:PIANINO_CLIENT_FRAME = $priorClientFrame
    $env:PIANINO_DIRECT_CLIENT_FRAME = $priorDirectClientFrame
    [IO.File]::Delete($clientTemp)
    [IO.File]::Delete($directClientTemp)
    if ($null -ne $child) {
        try {
            if (-not $child.HasExited -and $null -ne $window) { $window.Close() }
        } catch { Write-Warning 'Window not available during cleanup.' }
        if (-not $child.HasExited -and -not $child.WaitForExit(2000)) { $child.Kill() }
        $child.Dispose()
    }
    if ($null -ne $profileRoot -and [IO.Directory]::Exists($profileRoot)) {
        # This unique directory is created by the P04 probe, never inherited.
        [IO.Directory]::Delete($profileRoot, $true)
    }
    if ($priorDpi -ne [IntPtr]::Zero) {
        [void][PianinoWindowProbe]::SetThreadDpiAwarenessContext($priorDpi)
    }
    $evidence['elapsed_ms'] = $clock.ElapsedMilliseconds
    $evidence | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $OutputDir 'window-check.json') -Encoding utf8
}
