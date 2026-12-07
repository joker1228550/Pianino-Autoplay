using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal static class StudioVisuals312
    {
        internal static Color BackgroundFor(Control parent)
        {
            while (parent != null)
            {
                if (parent.BackColor.A == 255) return parent.BackColor;
                parent = parent.Parent;
            }
            return StudioTheme.Background;
        }

        internal static GraphicsPath Rounded(RectangleF bounds, float radius)
        {
            var path = new GraphicsPath();
            float diameter = Math.Max(0, Math.Min(radius * 2, Math.Min(bounds.Width, bounds.Height)));
            if (diameter < 1) { path.AddRectangle(bounds); return path; }
            var corner = new RectangleF(bounds.Left, bounds.Top, diameter, diameter);
            path.AddArc(corner, 180, 90);
            corner.X = bounds.Right - diameter; path.AddArc(corner, 270, 90);
            corner.Y = bounds.Bottom - diameter; path.AddArc(corner, 0, 90);
            corner.X = bounds.Left; path.AddArc(corner, 90, 90);
            path.CloseFigure();
            return path;
        }

        internal static void Surface(Graphics graphics, Rectangle bounds, Color fill, float radius,
            Color? border = null, float borderWidth = 1)
        {
            if (bounds.Width < 2 || bounds.Height < 2) return;
            var prior = graphics.SmoothingMode;
            graphics.SmoothingMode = SmoothingMode.AntiAlias;
            float inset = border.HasValue ? borderWidth / 2 : .5f;
            using (var shape = Rounded(new RectangleF(bounds.Left + inset, bounds.Top + inset,
                Math.Max(0, bounds.Width - inset * 2), Math.Max(0, bounds.Height - inset * 2)), radius))
            {
                using (var brush = new SolidBrush(fill)) graphics.FillPath(brush, shape);
                if (border.HasValue) using (var pen = new Pen(border.Value, borderWidth)) graphics.DrawPath(pen, shape);
            }
            graphics.SmoothingMode = prior;
        }

        internal static int Scale(int value, float scale)
        { return Math.Max(0, (int)Math.Round(value * scale)); }

        internal static int NavigationWidth(int available, int padding, bool needsScroll, int scrollbarWidth)
        { return Math.Max(1, available - padding - (needsScroll ? scrollbarWidth : 0)); }

        // The editor receives every spare pixel. At small windows/larger type,
        // page scrolling starts before the player or keyboard can be clipped.
        internal static int PreviewMinimumHeight(float scale, int heading, int player, int status, int legend)
        { return checked(heading + player + status + legend + Scale(112 + 104 + 32, scale)); }
    }

    internal sealed class StudioSurfacePanel312 : StudioBufferedPanel3163
    {
        internal StudioSurfacePanel312()
        {
            BackColor = StudioTheme.Panel;
        }

        protected override void OnPaintBackground(PaintEventArgs e)
        {
            e.Graphics.Clear(StudioVisuals312.BackgroundFor(Parent));
            float scale = StudioTheme.DpiScale(this);
            StudioVisuals312.Surface(e.Graphics, ClientRectangle, BackColor, 13 * scale);
            var prior = e.Graphics.SmoothingMode;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            StudioNeonVisuals3180.Outline(e.Graphics, new RectangleF(.6f * scale, .6f * scale,
                Math.Max(0, Width - 1.3f * scale), Math.Max(0, Height - 1.3f * scale)), 13 * scale,
                Color.FromArgb(70, StudioTheme.Accent), Color.FromArgb(58, StudioTheme.AccentSecondary), false, scale);
            if (Width > 40 * scale)
                using (var pen = new Pen(Color.FromArgb(24, StudioTheme.Accent), Math.Max(1, 3 * scale)))
                    e.Graphics.DrawLine(pen, 20 * scale, scale, Math.Max(20 * scale, Width * .35f), scale);
            e.Graphics.SmoothingMode = prior;
        }
    }
}
