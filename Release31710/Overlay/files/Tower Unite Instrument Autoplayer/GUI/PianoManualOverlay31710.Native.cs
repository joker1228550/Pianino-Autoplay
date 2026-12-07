using System;
using System.ComponentModel;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>A separate, mouse-transparent HWND owned only by Pianino.</summary>
    internal sealed class PianoManualOverlayWindow31710 : Form
    {
        internal const int RequiredExtendedStyle = 0x00080000 | 0x00000020 | 0x08000000 | 0x00000080 | 0x00000008;
        private Bitmap surface;
        private Rectangle presentedBounds;
        internal int PresentationCount { get; private set; }
        internal Rectangle PresentedBounds { get { return presentedBounds; } }

        internal PianoManualOverlayWindow31710()
        {
            Text = "Pianino · ручной режим";
            Name = "PianoManualOverlay31710";
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None;
            MaximizeBox = false; MinimizeBox = false;
            SetStyle(ControlStyles.Selectable, false);
            // Form.Opacity and TransparencyKey deliberately remain untouched:
            // SetLayeredWindowAttributes would conflict with UpdateLayeredWindow.
        }

        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams
        {
            get { var value = base.CreateParams; value.ExStyle |= RequiredExtendedStyle; return value; }
        }

        internal void Present(PianoManualOverlayFrame31710 frame, Rectangle bounds, double opacity)
        {
            if (IsDisposed || Disposing) return;
            if (bounds.Width < 120 || bounds.Height < 100) { HideOverlay(); return; }
            if (surface == null || surface.Size != bounds.Size)
            { if (surface != null) surface.Dispose(); surface = new Bitmap(bounds.Width, bounds.Height, PixelFormat.Format32bppPArgb); }
            using (var graphics = Graphics.FromImage(surface))
                PianoManualOverlayRenderer31710.Draw(graphics, surface.Size, frame);
            using (new PianoManualOverlayNative31710.DpiScope())
            {
                IntPtr window = Handle;
                IntPtr screen = PianoManualOverlayNative31710.GetDC(IntPtr.Zero);
                IntPtr memory = IntPtr.Zero, bitmap = IntPtr.Zero, previous = IntPtr.Zero;
                try
                {
                    if (screen == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                    memory = PianoManualOverlayNative31710.CreateCompatibleDC(screen);
                    if (memory == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                    bitmap = surface.GetHbitmap(Color.FromArgb(0));
                    previous = PianoManualOverlayNative31710.SelectObject(memory, bitmap);
                    var destination = new PianoManualOverlayNative31710.NativePoint(bounds.X, bounds.Y);
                    var origin = new PianoManualOverlayNative31710.NativePoint(0, 0);
                    var size = new PianoManualOverlayNative31710.NativeSize(bounds.Width, bounds.Height);
                    byte alpha = (byte)Math.Round(Math.Max(.35, Math.Min(1, opacity)) * 255);
                    var blend = new PianoManualOverlayNative31710.BlendFunction { BlendOp = 0, BlendFlags = 0, SourceConstantAlpha = alpha, AlphaFormat = 1 };
                    if (!PianoManualOverlayNative31710.UpdateLayeredWindow(window, screen, ref destination,
                        ref size, memory, ref origin, 0, ref blend, 2))
                        throw new Win32Exception(Marshal.GetLastWin32Error());
                    bool wasVisible = Visible;
                    if (!wasVisible) Show();
                    if (!wasVisible || presentedBounds != bounds || PresentationCount == 0)
                    {
                        if (!PianoManualOverlayNative31710.SetWindowPos(window, new IntPtr(-1), bounds.X, bounds.Y,
                            bounds.Width, bounds.Height, 0x0010 | 0x0040))
                            throw new Win32Exception(Marshal.GetLastWin32Error());
                    }
                    presentedBounds = bounds; PresentationCount++;
                }
                finally
                {
                    if (previous != IntPtr.Zero && memory != IntPtr.Zero) PianoManualOverlayNative31710.SelectObject(memory, previous);
                    if (bitmap != IntPtr.Zero) PianoManualOverlayNative31710.DeleteObject(bitmap);
                    if (memory != IntPtr.Zero) PianoManualOverlayNative31710.DeleteDC(memory);
                    if (screen != IntPtr.Zero) PianoManualOverlayNative31710.ReleaseDC(IntPtr.Zero, screen);
                }
            }
        }

        internal void HideOverlay()
        { if (!IsDisposed && Visible) Hide(); }

        protected override void OnPaintBackground(PaintEventArgs e) { }
        protected override void OnPaint(PaintEventArgs e) { }

        protected override void WndProc(ref Message message)
        {
            if (message.Msg == 0x0021) // WM_MOUSEACTIVATE: do not activate even through a non-client edge.
            { message.Result = new IntPtr(3); return; }
            if (message.Msg == 0x0084) // Layered WS_EX_TRANSPARENT provides the cross-process pass-through.
            { message.Result = new IntPtr(-1); return; }
            if (message.Msg == 0x02E0 && message.LParam != IntPtr.Zero) // WM_DPICHANGED
            {
                var suggestion = (PianoManualOverlayNative31710.NativeRect)Marshal.PtrToStructure(message.LParam,
                    typeof(PianoManualOverlayNative31710.NativeRect));
                PianoManualOverlayNative31710.SetWindowPos(Handle, IntPtr.Zero, suggestion.Left, suggestion.Top,
                    suggestion.Right - suggestion.Left, suggestion.Bottom - suggestion.Top, 0x0010 | 0x0004);
                // The next frame re-applies the normalized client-area anchor.
                presentedBounds = Rectangle.Empty;
                message.Result = IntPtr.Zero; return;
            }
            base.WndProc(ref message);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) { if (surface != null) { surface.Dispose(); surface = null; } }
            base.Dispose(disposing);
        }
    }

    internal sealed class PianoManualOverlayTarget31710
    {
        internal readonly IntPtr Handle;
        internal readonly uint ProcessId, ThreadId;
        internal PianoManualOverlayTarget31710(IntPtr handle)
        { Handle = handle; uint process; ThreadId = PianoManualOverlayNative31710.GetWindowThreadProcessId(handle, out process); ProcessId = process; }
    }

    internal sealed class PianoManualOverlayTargetState31710
    {
        internal bool Exists, Visible, Minimized;
        internal IntPtr Foreground;
        internal Rectangle Client;
        internal uint Dpi = 96;
    }

    internal static class PianoManualOverlayNative31710
    {
        [StructLayout(LayoutKind.Sequential)] internal struct NativePoint
        { internal int X, Y; internal NativePoint(int x, int y) { X = x; Y = y; } }
        [StructLayout(LayoutKind.Sequential)] internal struct NativeSize
        { internal int Width, Height; internal NativeSize(int width, int height) { Width = width; Height = height; } }
        [StructLayout(LayoutKind.Sequential)] internal struct NativeRect
        { internal int Left, Top, Right, Bottom; }
        [StructLayout(LayoutKind.Sequential, Pack = 1)] internal struct BlendFunction
        { internal byte BlendOp, BlendFlags, SourceConstantAlpha, AlphaFormat; }

        internal sealed class DpiScope : IDisposable
        {
            private readonly IntPtr previous;
            internal DpiScope()
            {
                try { previous = SetThreadDpiAwarenessContext(new IntPtr(-4)); }
                catch (EntryPointNotFoundException) { }
                catch (DllNotFoundException) { }
            }
            public void Dispose()
            { if (previous != IntPtr.Zero) SetThreadDpiAwarenessContext(previous); }
        }

        internal static PianoManualOverlayTargetState31710 ReadTarget(PianoManualOverlayTarget31710 target)
        {
            var result = new PianoManualOverlayTargetState31710();
            if (target == null || target.Handle == IntPtr.Zero) return result;
            using (new DpiScope())
            {
                uint process;
                uint thread = GetWindowThreadProcessId(target.Handle, out process);
                result.Exists = IsWindow(target.Handle) && target.ProcessId != 0 && target.ThreadId != 0
                    && process == target.ProcessId && thread == target.ThreadId;
                result.Foreground = GetForegroundWindow();
                if (!result.Exists) return result;
                result.Visible = IsWindowVisible(target.Handle); result.Minimized = IsIconic(target.Handle);
                NativeRect rectangle; var point = new NativePoint(0, 0);
                if (GetClientRect(target.Handle, out rectangle) && ClientToScreen(target.Handle, ref point))
                    result.Client = new Rectangle(point.X, point.Y, Math.Max(0, rectangle.Right - rectangle.Left),
                        Math.Max(0, rectangle.Bottom - rectangle.Top));
                try { result.Dpi = GetDpiForWindow(target.Handle); if (result.Dpi == 0) result.Dpi = 96; }
                catch (EntryPointNotFoundException) { }
            }
            return result;
        }

        [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr window);
        [DllImport("user32.dll")] internal static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] internal static extern bool IsWindow(IntPtr window);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr window, out NativeRect rectangle);
        [DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr window, ref NativePoint point);
        [DllImport("user32.dll")] internal static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
        [DllImport("user32.dll", SetLastError = true)] internal static extern bool SetWindowPos(IntPtr window, IntPtr after,
            int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll", SetLastError = true)] internal static extern bool UpdateLayeredWindow(IntPtr window, IntPtr screen,
            ref NativePoint destination, ref NativeSize size, IntPtr source, ref NativePoint sourcePoint,
            uint colorKey, ref BlendFunction blend, uint flags);
        [DllImport("user32.dll", SetLastError = true)] internal static extern IntPtr GetDC(IntPtr window);
        [DllImport("user32.dll")] internal static extern int ReleaseDC(IntPtr window, IntPtr dc);
        [DllImport("gdi32.dll", SetLastError = true)] internal static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] internal static extern IntPtr SelectObject(IntPtr dc, IntPtr value);
        [DllImport("gdi32.dll")] internal static extern bool DeleteObject(IntPtr value);
        [DllImport("gdi32.dll")] internal static extern bool DeleteDC(IntPtr dc);
    }
}
