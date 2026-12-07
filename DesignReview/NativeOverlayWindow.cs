using System;
using System.ComponentModel;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    // Independent top-level layered window. All painting uses OverlaySkin.Render.
    // The preview has no keyboard hook, game handle discovery, process access or input injection.
    public sealed class NativeOverlayWindow : Form
    {
        private OverlayViewState state = new OverlayViewState();
        private bool updating;
        private bool ready;

        public NativeOverlayWindow()
        {
            Text = "Pianino — Оверлей нот (согласование)";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.Manual;
            ShowInTaskbar = false;
            // Do not set Form.TopMost: its managed show/handle lifecycle may activate
            // the form despite ShowWithoutActivation. The native TOPMOST style and
            // explicit SWP_NOACTIVATE calls below supply stacking without activation.
            AutoScaleMode = AutoScaleMode.None;
            MaximizeBox = false;
            MinimizeBox = false;
            TabStop = false;
            SetStyle(ControlStyles.Selectable, false);
            Size = new Size(854, 387);
            MinimumSize = new Size(500, 227);
            ready = true;
        }

        public OverlayViewState ViewState { get { return state; } }

        public event EventHandler EditCompleted;
        public event EventHandler LayoutChanged;

        public bool Editing
        {
            get { return state.Configuring; }
            set
            {
                if (state.Configuring == value) return;
                state.Configuring = value;
                SetState(state);
            }
        }

        public void Present(OverlayViewState viewState, Rectangle bounds)
        {
            if (viewState == null) throw new ArgumentNullException("viewState");
            if (bounds.Width < 80 || bounds.Height < 80) throw new ArgumentOutOfRangeException("bounds");
            SetState(viewState);
            Bounds = bounds;
            if (!Visible) Show();
            Rectangle actual = Bounds; // Preserve the full-keyboard minimum applied by WinForms.
            if (!Native.SetWindowPos(Handle, new IntPtr(-1), actual.X, actual.Y, actual.Width, actual.Height, 0x0010 | 0x0040))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            RefreshLayeredSurface();
        }

        public void HideOverlay() { Hide(); }

        public void CompleteEditing()
        {
            if (!Editing) return;
            Editing = false;
            EventHandler handler = EditCompleted;
            if (handler != null) handler(this, EventArgs.Empty);
        }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams p = base.CreateParams;
                p.ExStyle |= 0x00080000 | 0x00000080 | 0x08000000 | 0x00000008; // LAYERED, TOOLWINDOW, NOACTIVATE, TOPMOST
                if (!state.Configuring) p.ExStyle |= 0x00000020; // TRANSPARENT: forward clicks
                return p;
            }
        }

        public void SetState(OverlayViewState next)
        {
            if (next == null) throw new ArgumentNullException("next");
            state = next;
            MinimumSize = state.AllKeys ? new Size(1200, 273) : new Size(500, 227);
            if (IsHandleCreated)
            {
                int style = Native.GetWindowLong(Handle, -20);
                style = state.Configuring ? style & ~0x20 : style | 0x20;
                Native.SetWindowLong(Handle, -20, style);
                Native.SetWindowPos(Handle, new IntPtr(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010 | 0x0020);
                RefreshLayeredSurface();
            }
        }

        public void RefreshLayeredSurface()
        {
            if (!ready || !IsHandleCreated || IsDisposed || updating || Width < 80 || Height < 80) return;
            updating = true;
            try
            {
                using (Bitmap frame = OverlaySkin.Render(Size, state)) Present(frame);
            }
            finally { updating = false; }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            RefreshLayeredSurface();
        }

        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            RefreshLayeredSurface();
        }

        protected override void OnPaintBackground(PaintEventArgs e) { }
        protected override void OnPaint(PaintEventArgs e) { }

        protected override void OnSizeChanged(EventArgs e)
        {
            base.OnSizeChanged(e);
            RefreshLayeredSurface();
            RaiseLayoutChanged();
        }

        protected override void OnLocationChanged(EventArgs e)
        {
            base.OnLocationChanged(e);
            RaiseLayoutChanged();
        }

        private void RaiseLayoutChanged()
        {
            if (!ready || !state.Configuring) return;
            EventHandler handler = LayoutChanged;
            if (handler != null) handler(this, EventArgs.Empty);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            if (Editing && e.Button == MouseButtons.Left && OverlaySkin.GetCompleteButtonBounds(Size).Contains(e.Location))
            {
                CompleteEditing();
                return;
            }
            base.OnMouseUp(e);
        }

        protected override void WndProc(ref Message m)
        {
            const int WM_NCHITTEST = 0x84, WM_MOUSEACTIVATE = 0x21;
            if (m.Msg == WM_MOUSEACTIVATE) { m.Result = new IntPtr(3); return; } // MA_NOACTIVATE
            if (m.Msg == WM_NCHITTEST)
            {
                if (!state.Configuring) { m.Result = new IntPtr(-1); return; } // HTTRANSPARENT
                long packed = m.LParam.ToInt64();
                Point p = PointToClient(new Point(unchecked((short)(packed & 0xFFFF)), unchecked((short)((packed >> 16) & 0xFFFF))));
                if (OverlaySkin.GetCompleteButtonBounds(Size).Contains(p)) { m.Result = new IntPtr(1); return; }
                const int grip = 12;
                bool left = p.X < grip, right = p.X >= ClientSize.Width - grip;
                bool top = p.Y < grip, bottom = p.Y >= ClientSize.Height - grip;
                int hit = top && left ? 13 : top && right ? 14 : bottom && left ? 16 : bottom && right ? 17
                    : left ? 10 : right ? 11 : top ? 12 : bottom ? 15 : 2; // caption + sizing edges
                m.Result = new IntPtr(hit);
                return;
            }
            base.WndProc(ref m);
        }

        private void Present(Bitmap frame)
        {
            IntPtr screen = Native.GetDC(IntPtr.Zero);
            if (screen == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
            IntPtr memory = IntPtr.Zero, bitmap = IntPtr.Zero, previous = IntPtr.Zero;
            try
            {
                memory = Native.CreateCompatibleDC(screen);
                if (memory == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
                bitmap = frame.GetHbitmap(Color.FromArgb(0));
                previous = Native.SelectObject(memory, bitmap);
                Native.Point source = new Native.Point(0, 0);
                Native.Point destination = new Native.Point(Left, Top);
                Native.Size size = new Native.Size(frame.Width, frame.Height);
                Native.BlendFunction blend = new Native.BlendFunction { BlendOp = 0, BlendFlags = 0, SourceConstantAlpha = 255, AlphaFormat = 1 };
                if (!Native.UpdateLayeredWindow(Handle, screen, ref destination, ref size, memory, ref source, 0, ref blend, 2))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
            }
            finally
            {
                if (memory != IntPtr.Zero && previous != IntPtr.Zero) Native.SelectObject(memory, previous);
                if (bitmap != IntPtr.Zero) Native.DeleteObject(bitmap);
                if (memory != IntPtr.Zero) Native.DeleteDC(memory);
                Native.ReleaseDC(IntPtr.Zero, screen);
            }
        }

        private static class Native
        {
            [StructLayout(LayoutKind.Sequential)] internal struct Point { internal int X, Y; internal Point(int x, int y) { X = x; Y = y; } }
            [StructLayout(LayoutKind.Sequential)] internal struct Size { internal int Width, Height; internal Size(int w, int h) { Width = w; Height = h; } }
            [StructLayout(LayoutKind.Sequential, Pack = 1)] internal struct BlendFunction { internal byte BlendOp, BlendFlags, SourceConstantAlpha, AlphaFormat; }
            [DllImport("user32.dll", SetLastError = true)] internal static extern IntPtr GetDC(IntPtr hwnd);
            [DllImport("user32.dll")] internal static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
            [DllImport("gdi32.dll", SetLastError = true)] internal static extern IntPtr CreateCompatibleDC(IntPtr dc);
            [DllImport("gdi32.dll")] internal static extern bool DeleteDC(IntPtr dc);
            [DllImport("gdi32.dll")] internal static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
            [DllImport("gdi32.dll")] internal static extern bool DeleteObject(IntPtr obj);
            [DllImport("user32.dll", SetLastError = true)] internal static extern bool UpdateLayeredWindow(IntPtr hwnd, IntPtr dstDc, ref Point destination,
                ref Size size, IntPtr sourceDc, ref Point source, int colorKey, ref BlendFunction blend, int flags);
            [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] internal static extern int GetWindowLong(IntPtr hwnd, int index);
            [DllImport("user32.dll", EntryPoint = "SetWindowLongW")] internal static extern int SetWindowLong(IntPtr hwnd, int index, int value);
            [DllImport("user32.dll", SetLastError = true)] internal static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, int flags);
        }
    }
}
