// Native design-review renderer. It contains no game process access or injected code.
// The same bitmap is presented by NativeOverlayWindow and exported by the review harness.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;

namespace Pianino.DesignReview
{
    public sealed class OverlayViewState
    {
        public bool AllKeys;
        public bool Paused;
        public bool Waiting;
        public bool Configuring;
        public bool ShowNotes = true;
        // Controls the glass/background material, keeping note and key labels legible.
        public float Opacity = 0.88f;
        public string ModeText;
        public int PositionMs = 42000;
        public int DurationMs = 198000;
    }

    public sealed class OverlayKeyInfo
    {
        public int MidiNote;
        public char PhysicalKey;
        public bool IsBlack;
        public RectangleF KeyBounds;
        public RectangleF LabelBounds;
    }

    public static class OverlaySkin
    {
        public const int ReferenceWidth = 744;
        public const int ReferenceHeight = 337;
        // Exact physical-key order from the released Core/PianoKeyboardLayout.cs.
        public const string WhiteKeys = "1234567890qwertyuiopasdfghjklzxcvbnm";
        private static readonly int[] NaturalSemitones = { 0, 2, 4, 5, 7, 9, 11 };
        private static readonly Color TextColor = Color.FromArgb(244, 247, 248);
        private static readonly Color Cyan = Color.FromArgb(103, 238, 243);
        private static readonly Color Red = Color.FromArgb(243, 76, 80);

        public static bool HasBlackKeyAfter(int whiteIndex)
        {
            return whiteIndex >= 0 && whiteIndex < WhiteKeys.Length - 1
                && whiteIndex % 7 != 2 && whiteIndex % 7 != 6;
        }

        public static int MidiNote(int whiteIndex, bool black)
        {
            if (whiteIndex < 0 || whiteIndex >= WhiteKeys.Length) throw new ArgumentOutOfRangeException("whiteIndex");
            return Math.Min(96, 36 + (whiteIndex / 7) * 12 + NaturalSemitones[whiteIndex % 7] + (black ? 1 : 0));
        }

        public static IList<OverlayKeyInfo> GetKeys(Size size, bool allKeys)
        {
            if (size.Width < 80 || size.Height < 80) throw new ArgumentOutOfRangeException("size");
            float scale = size.Height / (float)ReferenceHeight;
            float width = size.Width / scale;
            var result = GetLogicalKeys(width, allKeys);
            foreach (OverlayKeyInfo key in result)
            {
                key.KeyBounds = ScaleRectangle(key.KeyBounds, scale);
                key.LabelBounds = ScaleRectangle(key.LabelBounds, scale);
            }
            return result.AsReadOnly();
        }

        public static RectangleF GetCompleteButtonBounds(Size size)
        {
            float scale = size.Height / (float)ReferenceHeight;
            float width = size.Width / scale;
            return ScaleRectangle(new RectangleF(width - 116, 10, 93, 26), scale);
        }

        private static RectangleF ScaleRectangle(RectangleF r, float scale)
        {
            return new RectangleF(r.X * scale, r.Y * scale, r.Width * scale, r.Height * scale);
        }

        private static List<OverlayKeyInfo> GetLogicalKeys(float width, bool allKeys)
        {
            int first = allKeys ? 0 : 10;
            int count = allKeys ? WhiteKeys.Length : 10;
            float left = 33;
            float step = Math.Max(30, width - 63) / count;
            float gap = Math.Min(3, step * .055f);
            var result = new List<OverlayKeyInfo>();
            for (int i = 0; i < count; i++)
            {
                int absolute = first + i;
                RectangleF white = new RectangleF(left + i * step + gap / 2, 210.7f, step - gap, 75.3f);
                result.Add(new OverlayKeyInfo
                {
                    MidiNote = MidiNote(absolute, false), PhysicalKey = WhiteKeys[absolute], IsBlack = false,
                    KeyBounds = white, LabelBounds = new RectangleF(white.X, 246, white.Width, 34)
                });
                if (!HasBlackKeyAfter(absolute) || i == count - 1) continue;
                float blackWidth = Math.Min(40, step * .59f);
                RectangleF black = new RectangleF(left + (i + 1) * step - blackWidth / 2, 212.2f, blackWidth, 37.5f);
                result.Add(new OverlayKeyInfo
                {
                    MidiNote = MidiNote(absolute, true), PhysicalKey = WhiteKeys[absolute], IsBlack = true,
                    KeyBounds = black, LabelBounds = new RectangleF(black.X, black.Y + 1.5f, black.Width, allKeys ? 31.5f : 27)
                });
            }
            return result;
        }

        public static Bitmap Render(Size size, OverlayViewState state)
        {
            if (size.Width < 80 || size.Height < 80) throw new ArgumentOutOfRangeException("size");
            if (state == null) state = new OverlayViewState();
            var bitmap = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppPArgb);
            using (Graphics g = Graphics.FromImage(bitmap))
            {
                g.Clear(Color.Transparent);
                g.CompositingMode = CompositingMode.SourceOver;
                g.CompositingQuality = CompositingQuality.HighQuality;
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

                // Vertical dimensions and type scale uniformly. A wider full-keyboard
                // window adds horizontal room rather than stretching text or roundness.
                float scale = size.Height / (float)ReferenceHeight;
                float width = size.Width / scale;
                g.ScaleTransform(scale, scale);
                DrawGlass(g, width, state);
                DrawHeader(g, width, state);
                DrawKeyboardAndNotes(g, width, state);
                DrawFooter(g, width, state);
                if (state.Configuring) DrawResizeGrip(g, width);
            }
            return bitmap;
        }

        private static void DrawGlass(Graphics g, float width, OverlayViewState state)
        {
            float opacity = Math.Max(0.10f, Math.Min(1f, state.Opacity));
            int alpha = (int)Math.Round(255 * opacity);
            RectangleF bounds = new RectangleF(0.65f, 0.65f, width - 1.3f, ReferenceHeight - 1.3f);
            using (GraphicsPath body = RoundPath(bounds, 20))
            {
                using (LinearGradientBrush glass = new LinearGradientBrush(bounds,
                    Color.FromArgb(alpha, 47, 57, 61), Color.FromArgb(alpha, 17, 24, 28), 12f))
                {
                    glass.InterpolationColors = new ColorBlend
                    {
                        Colors = new[] { Color.FromArgb(alpha, 54, 65, 69), Color.FromArgb(alpha, 33, 42, 47), Color.FromArgb(alpha, 17, 24, 28) },
                        Positions = new[] { 0f, .52f, 1f }
                    };
                    g.FillPath(glass, body);
                }
                GraphicsState clip = g.Save();
                g.SetClip(body);
                using (LinearGradientBrush topHighlight = new LinearGradientBrush(
                    new RectangleF(0, 0, width, 90), Color.FromArgb(25, 200, 231, 234), Color.FromArgb(0, 200, 231, 234), 90))
                    g.FillRectangle(topHighlight, 0, 0, width, 90);
                using (LinearGradientBrush bottomShade = new LinearGradientBrush(
                    new RectangleF(0, 230, width, 107), Color.FromArgb(0, 0, 0, 0), Color.FromArgb(65, 0, 0, 0), 90))
                    g.FillRectangle(bottomShade, 0, 230, width, 107);
                // Restrained glass wash: the playfield remains dark, not opaque blue.
                using (SolidBrush wash = new SolidBrush(Color.FromArgb(12, 208, 221, 223)))
                    g.FillRectangle(wash, 0, 45, width, 163);
                g.Restore(clip);
                using (Pen border = new Pen(Color.FromArgb(185, 90, 144, 154), 1.15f)) g.DrawPath(border, body);
                using (Pen innerBorder = new Pen(Color.FromArgb(25, 218, 241, 243), 1))
                using (GraphicsPath inner = RoundPath(new RectangleF(2, 2, width - 4, 333), 18.5f)) g.DrawPath(innerBorder, inner);
            }
        }

        private static void DrawHeader(Graphics g, float width, OverlayViewState state)
        {
            DrawBrand(g);
            using (Pen p = new Pen(Color.FromArgb(221, 78, 227, 233), 1.3f)) g.DrawLine(p, 141, 13, 141, 28);
            string mode = state.ModeText;
            if (string.IsNullOrWhiteSpace(mode)) mode = state.Configuring ? "НАСТРОЙКА ОВЕРЛЕЯ" : "РУЧНОЙ РЕЖИМ";
            DrawText(g, mode, 16f, FontStyle.Regular, TextColor,
                new RectangleF(165, 8, Math.Max(100, width - 315), 28), StringAlignment.Near, StringAlignment.Center, "Arial");
            if (state.Configuring)
            {
                RectangleF button = new RectangleF(width - 116, 10, 93, 26);
                using (GraphicsPath path = RoundPath(button, 5))
                using (SolidBrush fill = new SolidBrush(Color.FromArgb(239, 93, 216, 212))) g.FillPath(fill, path);
                DrawText(g, "Готово", 13.5f, FontStyle.Bold, Color.FromArgb(13, 30, 34), button, StringAlignment.Center, StringAlignment.Center);
            }
            else
            {
                string time = FormatTime(state.PositionMs) + " / " + FormatTime(state.DurationMs);
                DrawText(g, time, 16f, FontStyle.Regular, TextColor,
                    new RectangleF(width - 153, 8, 130, 28), StringAlignment.Far, StringAlignment.Center, "Arial");
            }

            float left = 23, right = width - 22;
            using (Pen rail = new Pen(Color.FromArgb(111, 130, 139, 142), 2.6f)) g.DrawLine(rail, left, 43.5f, right, 43.5f);
            float portion = state.DurationMs <= 0 ? 0f : Math.Max(0, Math.Min(1f, state.PositionMs / (float)state.DurationMs));
            if (portion > 0) GlowLine(g, left, 43.5f, left + (right - left) * portion, 43.5f, Color.FromArgb(109, 249, 250), 2.3f, 8);
        }

        private static void DrawKeyboardAndNotes(Graphics g, float width, OverlayViewState state)
        {
            int first = state.AllKeys ? 0 : 10;
            int count = state.AllKeys ? WhiteKeys.Length : 10;
            float left = 33;
            float available = Math.Max(30, width - 63);
            float step = available / count;
            const float top = 210;
            List<OverlayKeyInfo> keys = GetLogicalKeys(width, state.AllKeys);

            using (Pen grid = new Pen(Color.FromArgb(39, 183, 199, 205), .8f))
            {
                for (int i = 0; i <= count; i++)
                {
                    float x = left + i * step;
                    g.DrawLine(grid, x, 47, x, top - 4);
                }
            }

            if (state.ShowNotes)
            {
                GraphicsState playfieldClip = g.Save();
                g.SetClip(new RectangleF(23, 45, width - 45, 165));
                DrawDemoNotes(g, left, step, first, count);
                g.Restore(playfieldClip);
            }

            foreach (OverlayKeyInfo keyInfo in keys)
            {
                if (keyInfo.IsBlack) continue;
                char physical = keyInfo.PhysicalKey;
                bool pressed = state.ShowNotes && (physical == 'e' || (!state.Waiting && physical == 'o'));
                RectangleF key = keyInfo.KeyBounds;
                DrawWhiteKey(g, key, physical, pressed, step, state.AllKeys);
                if (state.Waiting && state.ShowNotes && physical == 'o')
                {
                    using (GraphicsPath ring = RoundPath(new RectangleF(key.X + .8f, key.Y + 1, key.Width - 1.6f, key.Height - 1.8f), 5))
                    using (Pen p = new Pen(Color.FromArgb(180, 103, 239, 244), 1.6f)) g.DrawPath(p, ring);
                }
            }
            foreach (OverlayKeyInfo keyInfo in keys)
            {
                // A compact window includes complete white keys and only the black
                // keys between them. The real range adapter must include the next
                // white key when the composition uses its preceding boundary black.
                if (!keyInfo.IsBlack) continue;
                DrawBlackKey(g, keyInfo.KeyBounds, keyInfo.PhysicalKey, state.AllKeys);
            }

            // This bright horizon intentionally crosses in front of the keyboard.
            GlowLine(g, 23, top, width - 22, top, Color.FromArgb(117, 252, 255), 3f, 8);
        }

        private static void DrawDemoNotes(Graphics g, float left, float step, int first, int count)
        {
            // Exact reference phrase (positions are virtual-reference pixels).
            DrawDemoNote(g, 'w', 81, 18, false, left, step, first, count);
            DrawDemoNote(g, 't', 73, 18, false, left, step, first, count);
            DrawDemoNote(g, 'r', 138, 18, false, left, step, first, count);
            DrawDemoNote(g, 't', 138, 18, false, left, step, first, count);
            DrawDemoNote(g, 'o', 104, 18, false, left, step, first, count);
            DrawDemoNote(g, 'i', 45, 149, true, left, step, first, count);
        }

        private static void DrawDemoNote(Graphics g, char physical, float y, float height, bool sustained,
            float left, float step, int first, int count)
        {
            int at = WhiteKeys.IndexOf(physical) - first;
            if (at < 0 || at >= count) return;
            float w = Math.Min(sustained ? 25 : 50, step * (sustained ? .42f : .735f));
            float center = left + (at + .5f) * step;
            RectangleF rect = new RectangleF(center - w / 2, y, w, height);
            float radius = Math.Min(w / 2, sustained ? 12 : 9);
            GlowRound(g, rect, radius, Cyan, 10, 7);
            using (GraphicsPath shape = RoundPath(rect, radius))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect,
                Color.FromArgb(255, sustained ? 50 : 75, sustained ? 161 : 206, sustained ? 168 : 218),
                Color.FromArgb(255, sustained ? 88 : 103, sustained ? 216 : 230, sustained ? 222 : 236), 90))
            {
                g.FillPath(fill, shape);
                using (Pen edge = new Pen(Color.FromArgb(225, 156, 246, 249), 1.2f)) g.DrawPath(edge, shape);
            }
            if (sustained)
            {
                using (Pen p = new Pen(Color.FromArgb(200, 112, 249, 251), 1.3f))
                {
                    g.DrawLine(p, rect.Left + .8f, rect.Top + radius, rect.Left + .8f, rect.Bottom - radius);
                    g.DrawLine(p, rect.Right - .8f, rect.Top + radius, rect.Right - .8f, rect.Bottom - radius);
                }
            }
            else
            {
                using (Pen p = new Pen(Color.FromArgb(65, 240, 255, 255), .9f))
                    g.DrawLine(p, rect.Left + radius, rect.Top + 1.5f, rect.Right - radius, rect.Top + 1.5f);
            }
        }

        private static void DrawWhiteKey(Graphics g, RectangleF rect, char physical, bool pressed, float step, bool allKeys)
        {
            if (pressed)
            {
                RectangleF redCap = new RectangleF(rect.X, rect.Y - 10.7f, rect.Width, 21);
                GlowRound(g, redCap, 7, Red, 14, 8);
                using (GraphicsPath redTop = RoundPath(redCap, 7))
                using (LinearGradientBrush fill = new LinearGradientBrush(redCap,
                    Color.FromArgb(225, 233, 77, 84), Color.FromArgb(255, 143, 40, 48), 90)) g.FillPath(fill, redTop);
            }
            using (GraphicsPath key = RoundPath(rect, 5))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect,
                pressed ? Color.FromArgb(255, 164, 47, 56) : Color.FromArgb(255, 76, 91, 100),
                pressed ? Color.FromArgb(255, 225, 75, 79) : Color.FromArgb(255, 161, 174, 184), 90))
            {
                g.FillPath(fill, key);
                using (Pen outline = new Pen(pressed ? Color.FromArgb(235, 255, 116, 121) : Color.FromArgb(205, 184, 197, 205), 1.1f)) g.DrawPath(outline, key);
            }
            using (Pen lip = new Pen(pressed ? Color.FromArgb(130, 255, 156, 159) : Color.FromArgb(150, 216, 225, 230), .9f))
                g.DrawLine(lip, rect.Left + 5, rect.Bottom - 2.1f, rect.Right - 5, rect.Bottom - 2.1f);
            float font = Math.Min(24.4f, Math.Max(10f, step * (allKeys ? .53f : .42f)));
            DrawText(g, char.ToUpperInvariant(physical).ToString(), font, FontStyle.Bold,
                pressed ? Color.White : Color.FromArgb(16, 22, 26),
                new RectangleF(rect.X, 246, rect.Width, 34), StringAlignment.Center, StringAlignment.Center);
        }

        private static void DrawBlackKey(Graphics g, RectangleF rect, char physical, bool allKeys)
        {
            using (GraphicsPath shadow = RoundPath(new RectangleF(rect.X - 1.2f, rect.Y + 2, rect.Width + 2.4f, rect.Height + 1.2f), 5))
            using (SolidBrush brush = new SolidBrush(Color.FromArgb(140, 0, 0, 0))) g.FillPath(brush, shadow);
            using (GraphicsPath key = RoundPath(rect, 4.5f))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect,
                Color.FromArgb(255, 33, 41, 46), Color.FromArgb(255, 9, 12, 14), 90))
            {
                g.FillPath(fill, key);
                using (Pen border = new Pen(Color.FromArgb(230, 5, 8, 10), 1.2f)) g.DrawPath(border, key);
            }
            using (Pen highlight = new Pen(Color.FromArgb(75, 151, 175, 188), .8f))
                g.DrawLine(highlight, rect.Left + 4, rect.Top + 1.3f, rect.Right - 4, rect.Top + 1.3f);
            if (allKeys)
            {
                DrawText(g, "⇧", 12.5f, FontStyle.Regular, TextColor,
                    new RectangleF(rect.X, rect.Y + 1.5f, rect.Width, 17), StringAlignment.Center, StringAlignment.Center, "Segoe UI Symbol");
                DrawText(g, char.ToUpperInvariant(physical).ToString(), 10f, FontStyle.Bold, TextColor,
                    new RectangleF(rect.X, rect.Y + 18, rect.Width, 15), StringAlignment.Center, StringAlignment.Center);
            }
            else
            {
                DrawText(g, "⇧", 19.5f, FontStyle.Regular, TextColor,
                    new RectangleF(rect.X, rect.Y + 1.5f, rect.Width, 27), StringAlignment.Center, StringAlignment.Center, "Segoe UI Symbol");
            }
        }

        private static void DrawFooter(Graphics g, float width, OverlayViewState state)
        {
            using (Pen separator = new Pen(Color.FromArgb(56, 149, 169, 178), .8f)) g.DrawLine(separator, 0, 295, width, 295);
            DrawKeycap(g, "F3", new RectangleF(24, 302, 34, 25));
            DrawText(g, state.Paused ? "Продолжить" : "Пауза", 14f, FontStyle.Regular, TextColor,
                new RectangleF(66, 301, state.Paused ? 96 : 60, 27), StringAlignment.Near, StringAlignment.Center);
            float stopX = state.Paused ? 176 : 131;
            DrawKeycap(g, "F4", new RectangleF(stopX, 302, 34, 25));
            DrawText(g, "Стоп", 14f, FontStyle.Regular, TextColor,
                new RectangleF(stopX + 42, 301, 60, 27), StringAlignment.Near, StringAlignment.Center);

            string status = state.Configuring ? "Перетащите окно или его угол" : state.Paused ? "На паузе" : state.Waiting ? "Ожидает клавишу O" : "Нажатые клавиши";
            float statusWidth = state.Configuring ? 255 : state.Waiting ? 182 : 136;
            float statusX = width - 23 - statusWidth;
            Color indicator = state.Configuring ? Color.FromArgb(105, 227, 232) : state.Paused ? Color.FromArgb(235, 195, 106) : state.Waiting ? Cyan : Red;
            if (!state.Configuring)
            {
                for (int i = 5; i > 0; i--)
                {
                    using (SolidBrush glow = new SolidBrush(Color.FromArgb(7, indicator))) g.FillEllipse(glow, statusX - 20 - i, 309 - i, 11 + i * 2, 11 + i * 2);
                }
                using (SolidBrush dot = new SolidBrush(indicator)) g.FillEllipse(dot, statusX - 20, 309, 11, 11);
            }
            DrawText(g, status, 14.5f, FontStyle.Regular, TextColor,
                new RectangleF(statusX, 301, statusWidth, 27), StringAlignment.Near, StringAlignment.Center, "Arial");
        }

        private static void DrawKeycap(Graphics g, string text, RectangleF rect)
        {
            using (GraphicsPath path = RoundPath(rect, 4))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect, Color.FromArgb(120, 55, 66, 72), Color.FromArgb(180, 27, 35, 40), 90))
            {
                g.FillPath(fill, path);
                using (Pen p = new Pen(Color.FromArgb(113, 120, 143, 153), .8f)) g.DrawPath(p, path);
            }
            DrawText(g, text, 14f, FontStyle.Bold, TextColor, new RectangleF(rect.X, rect.Y - .3f, rect.Width, rect.Height), StringAlignment.Center, StringAlignment.Center);
        }

        private static void DrawResizeGrip(Graphics g, float width)
        {
            using (Pen p = new Pen(Color.FromArgb(190, 133, 201, 210), 1.2f))
                for (int i = 0; i < 3; i++) g.DrawLine(p, width - 15 + i * 4, 329, width - 8, 322 + i * 4);
        }

        private static void DrawBrand(Graphics g)
        {
            using (Font font = new Font("Segoe UI", 20f, FontStyle.Bold, GraphicsUnit.Pixel))
            using (SolidBrush brush = new SolidBrush(TextColor))
            using (StringFormat format = new StringFormat(StringFormat.GenericTypographic))
            {
                format.FormatFlags |= StringFormatFlags.NoWrap;
                format.LineAlignment = StringAlignment.Center;
                float x = 22;
                foreach (char letter in "PIANINO")
                {
                    string glyph = letter.ToString();
                    g.DrawString(glyph, font, brush, new RectangleF(x, 4, 30, 29), format);
                    x += g.MeasureString(glyph, font, PointF.Empty, format).Width + 1.15f;
                }
            }
        }

        private static void DrawText(Graphics g, string text, float pixels, FontStyle style, Color color, RectangleF rect,
            StringAlignment horizontal, StringAlignment vertical, string family = "Segoe UI")
        {
            using (Font font = new Font(family, pixels, style, GraphicsUnit.Pixel))
            using (SolidBrush brush = new SolidBrush(color))
            using (StringFormat format = new StringFormat(StringFormat.GenericTypographic))
            {
                format.Alignment = horizontal;
                format.LineAlignment = vertical;
                format.FormatFlags |= StringFormatFlags.NoWrap;
                format.Trimming = StringTrimming.EllipsisCharacter;
                g.DrawString(text ?? "", font, brush, rect, format);
            }
        }

        private static void GlowLine(Graphics g, float x1, float y1, float x2, float y2, Color color, float core, int spread)
        {
            for (int i = spread; i >= 2; i -= 2)
            {
                using (Pen glow = new Pen(Color.FromArgb(5, color), core + i))
                {
                    glow.StartCap = LineCap.Round;
                    glow.EndCap = LineCap.Round;
                    g.DrawLine(glow, x1, y1, x2, y2);
                }
            }
            using (Pen line = new Pen(color, core))
            {
                line.StartCap = LineCap.Flat;
                line.EndCap = LineCap.Flat;
                g.DrawLine(line, x1, y1, x2, y2);
            }
            using (Pen center = new Pen(Color.FromArgb(160, 224, 255, 255), .7f)) g.DrawLine(center, x1, y1, x2, y2);
        }

        private static void GlowRound(Graphics g, RectangleF rect, float radius, Color color, int spread, int alpha)
        {
            using (GraphicsPath path = RoundPath(rect, radius))
                for (int i = spread; i >= 2; i -= 2)
                {
                    using (Pen glow = new Pen(Color.FromArgb(alpha, color), i)) g.DrawPath(glow, path);
                }
        }

        private static GraphicsPath RoundPath(RectangleF r, float radius)
        {
            float d = Math.Max(.1f, Math.Min(radius * 2, Math.Min(r.Width, r.Height)));
            GraphicsPath path = new GraphicsPath();
            path.AddArc(r.Left, r.Top, d, d, 180, 90);
            path.AddArc(r.Right - d, r.Top, d, d, 270, 90);
            path.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            path.AddArc(r.Left, r.Bottom - d, d, d, 90, 90);
            path.CloseFigure();
            return path;
        }

        private static string FormatTime(int milliseconds)
        {
            int seconds = Math.Max(0, milliseconds) / 1000;
            return (seconds / 60).ToString("00") + ":" + (seconds % 60).ToString("00");
        }
    }
}
