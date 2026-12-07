using System;
using System.Drawing;
using System.Drawing.Drawing2D;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal enum StudioNavigationActivity3180 { None, Playing, Paused, Waiting, Error, Analyzing }

    internal static class StudioNeonVisuals3180
    {
        internal static Color Mix(Color first, Color second, float amount)
        {
            amount = Math.Max(0, Math.Min(1, amount));
            return Color.FromArgb((int)(first.R + (second.R - first.R) * amount),
                (int)(first.G + (second.G - first.G) * amount), (int)(first.B + (second.B - first.B) * amount));
        }

        internal static void Gradient(Graphics graphics, RectangleF bounds, Color first, Color second,
            float radius = 10, float angle = 90)
        {
            if (bounds.Width <= 0 || bounds.Height <= 0) return;
            using (var path = StudioVisuals312.Rounded(bounds, radius))
            using (var brush = new LinearGradientBrush(bounds, first, second, angle)) graphics.FillPath(brush, path);
        }

        internal static void Outline(Graphics graphics, RectangleF bounds, float radius, Color first,
            Color second, bool glow, float scale = 1)
        {
            if (bounds.Width <= 0 || bounds.Height <= 0) return;
            using (var path = StudioVisuals312.Rounded(bounds, radius))
            {
                if (glow)
                    for (int width = 7; width >= 3; width -= 2)
                        using (var pen = new Pen(Color.FromArgb(12, first), width * scale)) graphics.DrawPath(pen, path);
                using (var brush = new LinearGradientBrush(bounds, first, second, 8))
                using (var pen = new Pen(brush, Math.Max(1, 1.05f * scale))) graphics.DrawPath(pen, path);
            }
        }

        internal static Color ActivityColor(StudioNavigationActivity3180 activity)
        {
            return activity == StudioNavigationActivity3180.Error ? StudioTheme.Error
                : activity == StudioNavigationActivity3180.Paused ? Color.FromArgb(255, 202, 113)
                : activity == StudioNavigationActivity3180.Waiting || activity == StudioNavigationActivity3180.Analyzing
                    ? StudioTheme.AccentSecondary : StudioTheme.Accent;
        }

        // This renderer contains no timer or input logic. Its phase comes from
        // the production playback owner; paused and reduced-motion callers freeze it.
        internal static void Activity(Graphics graphics, RectangleF bounds, StudioNavigationActivity3180 activity,
            double phase, int? progress = null)
        {
            if (bounds.Width <= 0 || bounds.Height <= 0 || activity == StudioNavigationActivity3180.None) return;
            var saved = graphics.Save();
            try
            {
                graphics.SmoothingMode = SmoothingMode.AntiAlias;
                graphics.TranslateTransform(bounds.X, bounds.Y);
                graphics.ScaleTransform(bounds.Width / 28f, bounds.Height / 28f);
                Color color = ActivityColor(activity);
                using (var soft = new SolidBrush(Color.FromArgb(20, color))) graphics.FillEllipse(soft, 0, 0, 28, 28);
                using (var pen = new Pen(color, 1.8f))
                using (var brush = new SolidBrush(color))
                {
                    pen.StartCap = pen.EndCap = LineCap.Round; pen.LineJoin = LineJoin.Round;
                    if (activity == StudioNavigationActivity3180.Paused)
                    {
                        Gradient(graphics, new RectangleF(7, 6, 4, 16), color, color, 1.5f);
                        Gradient(graphics, new RectangleF(17, 6, 4, 16), color, color, 1.5f);
                    }
                    else if (activity == StudioNavigationActivity3180.Waiting)
                    {
                        graphics.DrawEllipse(pen, 4, 4, 20, 20);
                        graphics.DrawLine(pen, 14, 8, 14, 15); graphics.DrawLine(pen, 14, 15, 19, 15);
                    }
                    else if (activity == StudioNavigationActivity3180.Error)
                    {
                        graphics.DrawPolygon(pen, new[] { new PointF(14, 3), new PointF(26, 24), new PointF(2, 24) });
                        graphics.DrawLine(pen, 14, 9, 14, 16); graphics.FillEllipse(brush, 12.8f, 19, 2.4f, 2.4f);
                    }
                    else if (activity == StudioNavigationActivity3180.Analyzing)
                    {
                        using (var track = new Pen(Color.FromArgb(55, color), 2.4f)) graphics.DrawEllipse(track, 3, 3, 22, 22);
                        pen.Width = 2.4f;
                        float start = progress.HasValue ? -90 : (float)(phase * 360) - 90;
                        float sweep = progress.HasValue ? 360f * Math.Max(0, Math.Min(100, progress.Value)) / 100f : 90;
                        if (sweep > 0) graphics.DrawArc(pen, 3, 3, 22, 22, start, sweep);
                        graphics.FillEllipse(brush, 11.5f, 11.5f, 5, 5);
                    }
                    else
                    {
                        float first = (float)Math.Sin(phase * Math.PI * 2) * 2.1f;
                        float second = (float)Math.Sin(phase * Math.PI * 2 + 1.8) * 2.1f;
                        using (var glow = new Pen(Color.FromArgb(35, color), 5))
                        {
                            graphics.DrawLine(glow, 10, 6 + first, 10, 21 + first);
                            graphics.DrawLine(glow, 22, 3 + second, 22, 17 + second);
                        }
                        graphics.DrawLine(pen, 10, 6 + first, 10, 21 + first);
                        graphics.DrawLine(pen, 22, 3 + second, 22, 17 + second);
                        graphics.DrawLine(pen, 10, 6 + first, 16, 8 + first);
                        graphics.DrawLine(pen, 22, 3 + second, 26, 5 + second);
                        graphics.FillEllipse(brush, 3, 18 + first, 8, 5);
                        graphics.FillEllipse(brush, 15, 14 + second, 8, 5);
                    }
                }
            }
            finally { graphics.Restore(saved); }
        }
    }
}
