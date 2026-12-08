using System;
using System.ComponentModel;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>A separate layered HWND. Only explicit placement accepts mouse input.</summary>
    internal sealed class PianoManualOverlayWindow31710 : Form
    {
        internal const int RequiredExtendedStyle = 0x00080000 | 0x00000020 | 0x08000000 | 0x00000080 | 0x00000008;
        private Bitmap surface;
        private Graphics surfaceGraphics;
        private IntPtr surfaceDc, surfaceBitmap, surfacePrevious;
        private readonly PianoManualOverlayRenderer31710.FrameCache3181 frameCache = new PianoManualOverlayRenderer31710.FrameCache3181();
        internal int SurfaceAllocations3181 { get; private set; }
        internal int StaticLayerBuilds3181 { get { return frameCache.LayerBuilds; } }
        internal int NoteSpriteBuilds3181 { get { return frameCache.NoteSpriteBuilds; } }
        private Rectangle presentedBounds;
        private PianoManualOverlayFrame31710 lastFrame;
        private bool presenting, editing, ready;
        private double dragAspect;
        internal int PresentationCount { get; private set; }
        internal Rectangle PresentedBounds { get { return presentedBounds; } }
        internal Rectangle PlacementViewport { get; set; }
        internal bool Interacting { get; private set; }
        internal event EventHandler PlacementChanged, EditCompleted, EditCanceled;
        internal bool Editing { get { return editing; } }

        internal PianoManualOverlayWindow31710()
        {
            Text = "Pianino · Оверлей нот"; Name = "PianoManualOverlay31710";
            FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual; AutoScaleMode = AutoScaleMode.None;
            MaximizeBox = false; MinimizeBox = false; TabStop = false;
            SetStyle(ControlStyles.Selectable, false); ready = true;
            // No Form.TopMost/Opacity: these managed setters can activate or replace the layered surface.
        }
        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams
        {
            get { var value = base.CreateParams; value.ExStyle |= RequiredExtendedStyle;
                if (editing) value.ExStyle &= ~0x20; return value; }
        }
        internal void SetEditing(bool value)
        {
            if (editing == value) return;
            editing = value;
            if (!value) Interacting = false;
            if (IsHandleCreated)
            {
                int style = PianoManualOverlayNative31710.GetWindowLong(Handle, -20);
                PianoManualOverlayNative31710.SetWindowLong(Handle, -20, value ? style & ~0x20 : style | 0x20);
                PianoManualOverlayNative31710.SetWindowPos(Handle, new IntPtr(-1), 0, 0, 0, 0,
                    0x0001 | 0x0002 | 0x0010 | 0x0020);
            }
        }
        internal void CompleteEditing()
        { if (!editing) return; SetEditing(false); EditCompleted?.Invoke(this, EventArgs.Empty); }
        internal void CancelEditing()
        { if (!editing) return; SetEditing(false); EditCanceled?.Invoke(this, EventArgs.Empty); }
        internal void Present(PianoManualOverlayFrame31710 frame, Rectangle bounds, double opacity)
        {
            if (IsDisposed || Disposing) return;
            if (frame == null) throw new ArgumentNullException(nameof(frame));
            if (bounds.Width < 120 || bounds.Height < 100) { HideOverlay(); return; }
            if (presenting) return;
            presenting = true;
            try
            {
                lastFrame = frame; frame.PanelOpacity = opacity; SetEditing(frame.Configuring);
                // The top-down PArgb DIB stays selected in one owned memory DC.
                // GDI+ draws directly into that buffer; no per-frame GetHbitmap copy.
                EnsureSurface3181(bounds.Size);
                PianoManualOverlayRenderer31710.Draw(surfaceGraphics, surface.Size, frame, frameCache);
                surfaceGraphics.Flush(System.Drawing.Drawing2D.FlushIntention.Sync);
                using (new PianoManualOverlayNative31710.DpiScope())
                {
                    IntPtr window = Handle;
                    // UpdateLayeredWindow can change native geometry without a
                    // managed bounds notification. A following SetWindowPos at
                    // that same native location cannot repair the cached Form
                    // Bounds. Synchronize through WinForms first so canceling a
                    // user drag restores both the HWND and its managed geometry.
                    // The presenting guard prevents this from persisting a drag;
                    // SetBounds does not activate this no-activate tool window.
                    if (Bounds != bounds) SetBounds(bounds.X, bounds.Y, bounds.Width, bounds.Height, BoundsSpecified.All);
                    IntPtr screen = PianoManualOverlayNative31710.GetDC(IntPtr.Zero);
                    try
                    {
                        if (screen == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                        var destination = new PianoManualOverlayNative31710.NativePoint(bounds.X, bounds.Y);
                        var origin = new PianoManualOverlayNative31710.NativePoint(0, 0);
                        var size = new PianoManualOverlayNative31710.NativeSize(bounds.Width, bounds.Height);
                        // Opacity belongs to the glass pixels. Text and note labels stay fully legible.
                        var blend = new PianoManualOverlayNative31710.BlendFunction { BlendOp = 0, BlendFlags = 0, SourceConstantAlpha = 255, AlphaFormat = 1 };
                        if (!PianoManualOverlayNative31710.UpdateLayeredWindow(window, screen, ref destination,
                            ref size, surfaceDc, ref origin, 0, ref blend, 2)) throw new Win32Exception(Marshal.GetLastWin32Error());
                        bool wasVisible = Visible; if (!wasVisible) Show();
                        if (!wasVisible || presentedBounds != bounds || PresentationCount == 0)
                            if (!PianoManualOverlayNative31710.SetWindowPos(window, new IntPtr(-1), bounds.X, bounds.Y,
                                bounds.Width, bounds.Height, 0x0010 | 0x0040)) throw new Win32Exception(Marshal.GetLastWin32Error());
                        presentedBounds = bounds; PresentationCount++;
                    }
                    finally
                    {
                        if (screen != IntPtr.Zero) PianoManualOverlayNative31710.ReleaseDC(IntPtr.Zero, screen);
                    }
                }
            }
            finally { presenting = false; }
        }
        private void EnsureSurface3181(Size size)
        {
            if (surface != null && surface.Size == size) return;
            ReleaseSurface3181();
            IntPtr screen = PianoManualOverlayNative31710.GetDC(IntPtr.Zero);
            if (screen == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
            try
            {
                surfaceDc = PianoManualOverlayNative31710.CreateCompatibleDC(screen);
                if (surfaceDc == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                var header = new PianoManualOverlayNative31710.BitmapInfoHeader3181 {
                    Size = 40, Width = size.Width, Height = -size.Height, Planes = 1, BitCount = 32
                };
                IntPtr bits;
                surfaceBitmap = PianoManualOverlayNative31710.CreateDIBSection(screen, ref header, 0, out bits, IntPtr.Zero, 0);
                if (surfaceBitmap == IntPtr.Zero || bits == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                surfacePrevious = PianoManualOverlayNative31710.SelectObject(surfaceDc, surfaceBitmap);
                if (surfacePrevious == IntPtr.Zero || surfacePrevious == new IntPtr(-1)) throw new Win32Exception(Marshal.GetLastWin32Error());
                surface = new Bitmap(size.Width, size.Height, checked(size.Width * 4), PixelFormat.Format32bppPArgb, bits);
                surfaceGraphics = Graphics.FromImage(surface);
                SurfaceAllocations3181++;
            }
            catch { ReleaseSurface3181(); throw; }
            finally { PianoManualOverlayNative31710.ReleaseDC(IntPtr.Zero, screen); }
        }
        private void ReleaseSurface3181()
        {
            surfaceGraphics?.Dispose(); surfaceGraphics = null;
            surface?.Dispose(); surface = null;
            if (surfaceDc != IntPtr.Zero && surfacePrevious != IntPtr.Zero && surfacePrevious != new IntPtr(-1))
                PianoManualOverlayNative31710.SelectObject(surfaceDc, surfacePrevious);
            if (surfaceBitmap != IntPtr.Zero) PianoManualOverlayNative31710.DeleteObject(surfaceBitmap);
            if (surfaceDc != IntPtr.Zero) PianoManualOverlayNative31710.DeleteDC(surfaceDc);
            surfaceDc = surfaceBitmap = surfacePrevious = IntPtr.Zero;
            frameCache.Reset();
        }
        internal void HideOverlay()
        { SetEditing(false); if (!IsDisposed && Visible) Hide(); }
        protected override void OnPaintBackground(PaintEventArgs e) { }
        protected override void OnPaint(PaintEventArgs e) { }
        protected override void OnLocationChanged(EventArgs e) { base.OnLocationChanged(e); RaisePlacementChanged(); }
        protected override void OnSizeChanged(EventArgs e) { base.OnSizeChanged(e); RaisePlacementChanged(); }
        private void RaisePlacementChanged()
        {
            if (!ready || presenting || !editing) return;
            presentedBounds = Bounds; PlacementChanged?.Invoke(this, EventArgs.Empty);
            if (lastFrame != null && Width >= 120 && Height >= 100) Present(lastFrame, Bounds, lastFrame.PanelOpacity);
        }
        protected override void OnMouseUp(MouseEventArgs e)
        {
            if (editing && e.Button == MouseButtons.Left && PianoManualOverlayLayout31710.CompleteButton(Size).Contains(e.Location))
            { CompleteEditing(); return; }
            base.OnMouseUp(e);
        }
        protected override void WndProc(ref Message message)
        {
            if (message.Msg == 0x0021) { message.Result = new IntPtr(3); return; } // MA_NOACTIVATE in both modes.
            if (message.Msg == 0x0084)
            {
                if (!editing) { message.Result = new IntPtr(-1); return; }
                long packed = message.LParam.ToInt64();
                Point point = PointToClient(new Point(unchecked((short)(packed & 0xffff)), unchecked((short)((packed >> 16) & 0xffff))));
                if (PianoManualOverlayLayout31710.CompleteButton(Size).Contains(point)) { message.Result = new IntPtr(1); return; }
                int grip = Math.Max(10, Height * 12 / 337);
                bool left = point.X < grip, right = point.X >= Width - grip, top = point.Y < grip, bottom = point.Y >= Height - grip;
                message.Result = new IntPtr(top && left ? 13 : top && right ? 14 : bottom && left ? 16 : bottom && right ? 17
                    : left ? 10 : right ? 11 : top ? 12 : bottom ? 15 : 2); return;
            }
            if (message.Msg == 0x0231) { Interacting = editing; dragAspect = Width / (double)Math.Max(1, Height); } // ENTERSIZEMOVE
            if (editing && (message.Msg == 0x0214 || message.Msg == 0x0216) && message.LParam != IntPtr.Zero) // SIZING/MOVING
            {
                var native = (PianoManualOverlayNative31710.NativeRect)Marshal.PtrToStructure(message.LParam, typeof(PianoManualOverlayNative31710.NativeRect));
                Rectangle next = Rectangle.FromLTRB(native.Left, native.Top, native.Right, native.Bottom);
                if (message.Msg == 0x0214)
                {
                    int edge = message.WParam.ToInt32(); double aspect = dragAspect > 0 ? dragAspect : Width / (double)Math.Max(1, Height);
                    int height = Math.Max(226, edge == 1 || edge == 2 ? (int)Math.Round(next.Width / aspect) : next.Height);
                    int width = (int)Math.Round(height * aspect);
                    int x = edge == 1 || edge == 4 || edge == 7 ? next.Right - width : next.Left;
                    int y = edge == 3 || edge == 4 || edge == 5 ? next.Bottom - height : next.Top;
                    next = new Rectangle(x, y, width, height);
                }
                if (!PlacementViewport.IsEmpty)
                {
                    Rectangle area = PlacementViewport; area.Inflate(-4, -4);
                    double shrink = Math.Min(1, Math.Min(area.Width / (double)Math.Max(1, next.Width), area.Height / (double)Math.Max(1, next.Height)));
                    next.Width = Math.Max(1, (int)Math.Round(next.Width * shrink)); next.Height = Math.Max(1, (int)Math.Round(next.Height * shrink));
                    next.X = Math.Max(area.Left, Math.Min(next.X, area.Right - next.Width));
                    next.Y = Math.Max(area.Top, Math.Min(next.Y, area.Bottom - next.Height));
                }
                native.Left = next.Left; native.Top = next.Top; native.Right = next.Right; native.Bottom = next.Bottom;
                Marshal.StructureToPtr(native, message.LParam, false); message.Result = new IntPtr(1); return;
            }
            if (message.Msg == 0x0232) { Interacting = false; RaisePlacementChanged(); }
            if (message.Msg == 0x02E0 && message.LParam != IntPtr.Zero)
            {
                // Coordinates are physical already. Reapply the normalized target placement on the next tick.
                presentedBounds = Rectangle.Empty; message.Result = IntPtr.Zero; return;
            }
            base.WndProc(ref message);
        }
        protected override void Dispose(bool disposing)
        { if (disposing) { ReleaseSurface3181(); frameCache.Dispose(); lastFrame = null; } base.Dispose(disposing); }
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

        [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] internal static extern int GetWindowLong(IntPtr window, int index);
        [DllImport("user32.dll", EntryPoint = "SetWindowLongW")] internal static extern int SetWindowLong(IntPtr window, int index, int value);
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
        [StructLayout(LayoutKind.Sequential)] internal struct BitmapInfoHeader3181
        {
            internal uint Size; internal int Width, Height; internal ushort Planes, BitCount;
            internal uint Compression, SizeImage; internal int XPelsPerMeter, YPelsPerMeter;
            internal uint ClrUsed, ClrImportant;
        }
        [DllImport("gdi32.dll", SetLastError = true)] internal static extern IntPtr CreateDIBSection(IntPtr dc,
            ref BitmapInfoHeader3181 info, uint usage, out IntPtr bits, IntPtr section, uint offset);
        [DllImport("gdi32.dll", SetLastError = true)] internal static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] internal static extern IntPtr SelectObject(IntPtr dc, IntPtr value);
        [DllImport("gdi32.dll")] internal static extern bool DeleteObject(IntPtr value);
        [DllImport("gdi32.dll")] internal static extern bool DeleteDC(IntPtr dc);
    }
}
