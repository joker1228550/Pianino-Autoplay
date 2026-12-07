using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>The same pixel renderer is used by the real layered window, settings and native screenshots.</summary>
    internal static class PianoManualOverlayRenderer31710
    {
        internal static readonly Color Cyan = Color.FromArgb(86, 225, 238);
        internal static readonly Color Pressed = Color.FromArgb(244, 78, 96);
        private static readonly Color Text = Color.FromArgb(238, 244, 249);
        private static readonly Color Muted = Color.FromArgb(160, 177, 190);

        internal static Bitmap CreateBitmap(Size size, PianoManualOverlayFrame31710 frame)
        {
            var bitmap = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppPArgb);
            try { using (var graphics = Graphics.FromImage(bitmap)) Draw(graphics, size, frame); return bitmap; }
            catch { bitmap.Dispose(); throw; }
        }

        internal static void Draw(Graphics graphics, Size size, PianoManualOverlayFrame31710 frame)
        {
            if (graphics == null) throw new ArgumentNullException(nameof(graphics));
            if (frame == null) throw new ArgumentNullException(nameof(frame));
            var layout = new PianoManualOverlayLayout31710(size);
            float scale = layout.Scale;
            graphics.Clear(Color.Transparent);
            graphics.SmoothingMode = SmoothingMode.AntiAlias;
            graphics.PixelOffsetMode = PixelOffsetMode.HighQuality;
            graphics.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
            graphics.CompositingQuality = CompositingQuality.HighQuality;
            using (var panel = Rounded(new RectangleF(.5f, .5f, size.Width - 1, size.Height - 1), 11 * scale))
            using (var background = new SolidBrush(Color.FromArgb(229, 17, 24, 33)))
            using (var border = new Pen(Color.FromArgb(110, 111, 145, 162), Math.Max(1, scale)))
            { graphics.FillPath(background, panel); graphics.DrawPath(border, panel); }

            using (var title = new Font("Segoe UI", Math.Max(12.5f, 14 * scale), FontStyle.Bold, GraphicsUnit.Pixel))
            using (var body = new Font("Segoe UI", Math.Max(10.5f, 10.5f * scale), FontStyle.Regular, GraphicsUnit.Pixel))
            using (var small = new Font("Segoe UI", Math.Max(9.5f, 9 * scale), FontStyle.Regular, GraphicsUnit.Pixel))
            using (var key = new Font("Segoe UI", Math.Max(11.5f, 12 * scale), FontStyle.Bold, GraphicsUnit.Pixel))
            using (var blackKey = new Font("Segoe UI", Math.Max(9.5f, 9.5f * scale), FontStyle.Bold, GraphicsUnit.Pixel))
            using (var tiny = new Font("Segoe UI", Math.Max(7.5f, 7.5f * scale), FontStyle.Regular, GraphicsUnit.Pixel))
            {
                DrawHeader(graphics, layout, frame, title, small);
                DrawRoad(graphics, layout, frame, small);
                DrawNotes(graphics, layout, frame, blackKey, tiny);
                using (var line = new Pen(Color.FromArgb(230, Cyan), Math.Max(1.5f, 2 * scale)))
                    graphics.DrawLine(line, layout.Road.Left, layout.StrikeY, layout.Road.Right, layout.StrikeY);
                foreach (var pianoKey in layout.Keys.Where(item => !item.IsBlack))
                    DrawKey(graphics, pianoKey, layout, frame, key, tiny);
                foreach (var pianoKey in layout.Keys.Where(item => item.IsBlack))
                    DrawKey(graphics, pianoKey, layout, frame, blackKey, tiny);

                string legend = "↑ Shift   ·   красный: нажатие / сыграно";
                DrawString(graphics, legend, small, Muted,
                    new RectangleF(layout.Footer.Left, layout.Footer.Top, layout.Footer.Width * .55f, layout.Footer.Height), StringAlignment.Near);
                string transport = frame.PauseKey + (frame.Paused ? " Продолжить" : " Пауза") + "   ·   " + frame.StopKey + " Стоп";
                DrawString(graphics, transport, small, Text,
                    new RectangleF(layout.Footer.Left + layout.Footer.Width * .52f, layout.Footer.Top,
                        layout.Footer.Width * .48f, layout.Footer.Height), StringAlignment.Far);

                if (frame.Paused) DrawPaused(graphics, layout, frame, title, body);
                else if (frame.Loading)
                    DrawString(graphics, "Подготовка композиции…", body, Muted, layout.Road, StringAlignment.Center);
            }
        }

        private static void DrawHeader(Graphics graphics, PianoManualOverlayLayout31710 layout,
            PianoManualOverlayFrame31710 frame, Font title, Font small)
        {
            float scale = layout.Scale, dot = 5 * scale;
            using (var brush = new SolidBrush(frame.Paused ? Color.FromArgb(246, 190, 103) : Cyan))
                graphics.FillEllipse(brush, layout.Header.Left, layout.Header.Top + 4 * scale, dot, dot);
            float statusHeight = Math.Max(13 * scale, small.GetHeight(graphics) + 1);
            string status = frame.WaitingForInput ? "ОЖИДАНИЕ  ·  СЫГРАНО " + frame.CompletedInGroup + " ИЗ " + frame.RequiredInGroup + "  ·  C2–C7"
                : "РУЧНОЙ РЕЖИМ  ·  61 КЛАВИША  ·  C2–C7";
            DrawString(graphics, status, small, frame.WaitingForInput ? Cyan : Muted,
                new RectangleF(layout.Header.Left + 10 * scale, layout.Header.Top, layout.Header.Width * .7f, statusHeight), StringAlignment.Near);
            float clockWidth = 135 * scale;
            DrawString(graphics, string.IsNullOrWhiteSpace(frame.SongName) ? "Композиция" : frame.SongName,
                title, Text, new RectangleF(layout.Header.Left, layout.Header.Top + statusHeight,
                    layout.Header.Width - clockWidth - 8 * scale, Math.Max(22 * scale, title.GetHeight(graphics) + 1)), StringAlignment.Near);
            bool countingIn = frame.PositionMs < 0;
            string clock = countingIn ? "НАЧАЛО ЧЕРЕЗ " + Math.Max(1, (int)Math.Ceiling(-frame.PositionMs / 1000))
                : PianoManualOverlayFrame31710.TimeText(frame.PositionMs) + " / " + PianoManualOverlayFrame31710.TimeText(frame.DurationMs);
            if (countingIn)
                using (var badge = Rounded(new RectangleF(layout.Header.Right - clockWidth,
                    layout.Header.Top + 10 * scale, clockWidth, 21 * scale), 4 * scale))
                using (var fill = new SolidBrush(Color.FromArgb(30, Cyan))) graphics.FillPath(fill, badge);
            DrawString(graphics, clock, small, countingIn ? Cyan : Text,
                new RectangleF(layout.Header.Right - clockWidth, layout.Header.Top + 11 * scale, clockWidth, 20 * scale), StringAlignment.Far);
            float progress = frame.DurationMs > 0 ? (float)Math.Max(0, Math.Min(1, frame.PositionMs / frame.DurationMs)) : 0;
            var track = new RectangleF(layout.Header.Right - clockWidth, layout.Header.Bottom - 1 * scale, clockWidth, 2 * scale);
            using (var back = new SolidBrush(Color.FromArgb(96, 129, 151, 167))) graphics.FillRectangle(back, track);
            if (progress > 0) using (var front = new SolidBrush(Cyan))
                graphics.FillRectangle(front, track.Left, track.Top, track.Width * progress, track.Height);
        }

        private static void DrawRoad(Graphics graphics, PianoManualOverlayLayout31710 layout,
            PianoManualOverlayFrame31710 frame, Font small)
        {
            using (var shade = new LinearGradientBrush(layout.Road, Color.FromArgb(12, 72, 108, 126),
                Color.FromArgb(94, 2, 8, 15), LinearGradientMode.Vertical)) graphics.FillRectangle(shade, layout.Road);
            using (var division = new Pen(Color.FromArgb(25, 171, 207, 220), Math.Max(.7f, layout.Scale * .6f)))
            using (var octave = new Pen(Color.FromArgb(62, 171, 207, 220), Math.Max(1, layout.Scale)))
            {
                foreach (var key in layout.Keys.Where(item => !item.IsBlack))
                {
                    var pen = key.MidiNote % 12 == 0 ? octave : division;
                    graphics.DrawLine(pen, key.Bounds.Left, layout.Road.Top, key.Bounds.Left, layout.StrikeY);
                }
                double first = Math.Floor(frame.PositionMs / 1000) * 1000;
                for (double time = first; time <= frame.PositionMs + frame.LookAheadMs; time += 1000)
                {
                    float y = NoteY(layout, frame, time);
                    if (y >= layout.Road.Top && y <= layout.StrikeY)
                        graphics.DrawLine(division, layout.Road.Left, y, layout.Road.Right, y);
                }
            }
            if (frame.Dense)
                DrawString(graphics, "Плотная партия", small, Muted,
                    new RectangleF(layout.Road.Right - 116 * layout.Scale, layout.Road.Top, 112 * layout.Scale, 18 * layout.Scale), StringAlignment.Far);
        }

        private static void DrawNotes(Graphics graphics, PianoManualOverlayLayout31710 layout,
            PianoManualOverlayFrame31710 frame, Font keyFont, Font tinyFont)
        {
            GraphicsState state = graphics.Save();
            try
            {
                graphics.SetClip(layout.Road);
                foreach (var note in frame.Notes)
                {
                    var key = layout.FindKey(note.MidiNote);
                    if (key == null) continue;
                    bool played = frame.IsPlayed(note);
                    double age = frame.PositionMs - note.StartMs;
                    float bottom = NoteY(layout, frame, note.StartMs);
                    float top = NoteY(layout, frame, note.EndMs);
                    float minimum = (note.High ? 28 : 17) * layout.Scale;
                    if (bottom - top < minimum) top = bottom - minimum;
                    if (played && age >= 0 && age < PianoManualOverlayScore31710.RecentMs)
                    { bottom = layout.StrikeY; top = Math.Min(top, bottom - minimum); }
                    top = Math.Max(layout.Road.Top - 1, top);
                    bottom = Math.Min(layout.StrikeY, bottom);
                    if (bottom <= top || top > layout.StrikeY) continue;
                    float width = layout.NoteHeadWidth(note.MidiNote);
                    var rectangle = new RectangleF(key.CenterX - width / 2, top, width, bottom - top);
                    Color color = played ? Pressed : age > PianoManualOverlayScore31710.MatchWindowMs
                        ? Color.FromArgb(86, 120, 139, 151) : Cyan;
                    using (var shape = Rounded(rectangle, Math.Min(4 * layout.Scale, width / 3)))
                    using (var fill = new LinearGradientBrush(rectangle,
                        Color.FromArgb(Math.Max(60, color.A - 65), color), color, LinearGradientMode.Vertical))
                    using (var outline = new Pen(Color.FromArgb((int)color.A, color), Math.Max(.8f, layout.Scale)))
                    { graphics.FillPath(fill, shape); graphics.DrawPath(outline, shape); }
                    if (rectangle.Height >= 13 * layout.Scale)
                    {
                        var label = new RectangleF(rectangle.Left - 1, rectangle.Bottom - 15 * layout.Scale,
                            rectangle.Width + 2, 15 * layout.Scale);
                        DrawString(graphics, note.PhysicalKey.ToString(), keyFont, Color.FromArgb(8, 32, 41), label, StringAlignment.Center);
                        if (note.High && rectangle.Height >= 23 * layout.Scale)
                            DrawString(graphics, "↑", tinyFont, Color.FromArgb(8, 32, 41),
                                new RectangleF(rectangle.Left, label.Top - 9 * layout.Scale, rectangle.Width, 10 * layout.Scale), StringAlignment.Center);
                    }
                }
            }
            finally { graphics.Restore(state); }
        }

        private static float NoteY(PianoManualOverlayLayout31710 layout, PianoManualOverlayFrame31710 frame, double time)
        { return layout.StrikeY - (float)((time - frame.PositionMs) / Math.Max(1, frame.LookAheadMs) * layout.Road.Height); }

        private static void DrawKey(Graphics graphics, PianoManualOverlayKey31710 key,
            PianoManualOverlayLayout31710 layout, PianoManualOverlayFrame31710 frame, Font font, Font tiny)
        {
            float scale = layout.Scale;
            RectangleF rectangle = key.Bounds;
            rectangle.Inflate(-Math.Max(.5f, .55f * scale), 0);
            bool held = frame.Held.Contains(key.MidiNote);
            Color top = held ? Pressed : key.IsBlack ? Color.FromArgb(48, 61, 77) : Color.FromArgb(238, 244, 247);
            Color bottom = held ? Color.FromArgb(188, 40, 61) : key.IsBlack ? Color.FromArgb(15, 23, 34) : Color.FromArgb(195, 207, 218);
            using (var path = Rounded(rectangle, Math.Min(3 * scale, rectangle.Width / 4)))
            using (var brush = new LinearGradientBrush(rectangle, top, bottom, LinearGradientMode.Vertical))
            using (var edge = new Pen(key.IsBlack ? Color.FromArgb(115, 3, 10, 19) : Color.FromArgb(120, 90, 112, 132), Math.Max(.7f, scale * .6f)))
            { graphics.FillPath(brush, path); graphics.DrawPath(edge, path); }
            if (frame.WaitingForInput && frame.Remaining.Contains(key.MidiNote))
                using (var path = Rounded(rectangle, Math.Min(3 * scale, rectangle.Width / 4)))
                using (var expected = new Pen(Cyan, Math.Max(1.5f, 1.8f * scale))) graphics.DrawPath(expected, path);
            Color label = held || key.IsBlack ? Color.White : Color.FromArgb(35, 47, 60);
            if (key.IsBlack)
            {
                // The physical key, not locale-dependent shifted punctuation,
                // remains unambiguous in both legacy and Virtual Piano sheets.
                DrawString(graphics, "↑", tiny, label,
                    new RectangleF(rectangle.Left, rectangle.Top + 1 * scale, rectangle.Width, Math.Max(10, 11 * scale)), StringAlignment.Center);
                float textTop = Math.Max(10.5f, 10 * scale);
                DrawString(graphics, key.PhysicalKey.ToString(), font, label,
                    new RectangleF(rectangle.Left - 1, rectangle.Top + textTop, rectangle.Width + 2, rectangle.Height - textTop), StringAlignment.Center);
            }
            else
            {
                DrawString(graphics, key.PhysicalKey.ToString(), font, label,
                    new RectangleF(rectangle.Left - 1, rectangle.Bottom - 20 * scale, rectangle.Width + 2, 18 * scale), StringAlignment.Center);
            }
        }

        private static void DrawPaused(Graphics graphics, PianoManualOverlayLayout31710 layout,
            PianoManualOverlayFrame31710 frame, Font title, Font body)
        {
            float width = 218 * layout.Scale, height = 66 * layout.Scale;
            var bounds = new RectangleF(layout.Road.Left + (layout.Road.Width - width) / 2,
                layout.Road.Top + (layout.Road.Height - height) / 2, width, height);
            using (var path = Rounded(bounds, 8 * layout.Scale))
            using (var shade = new SolidBrush(Color.FromArgb(240, 20, 28, 38)))
            using (var border = new Pen(Color.FromArgb(140, 113, 143, 166), layout.Scale))
            { graphics.FillPath(shade, path); graphics.DrawPath(border, path); }
            DrawString(graphics, "ПАУЗА", title, Text,
                new RectangleF(bounds.Left, bounds.Top + 7 * layout.Scale, bounds.Width, 26 * layout.Scale), StringAlignment.Center);
            DrawString(graphics, frame.PauseKey + " · продолжить с этого места", body, Muted,
                new RectangleF(bounds.Left + 6 * layout.Scale, bounds.Top + 31 * layout.Scale,
                    bounds.Width - 12 * layout.Scale, 25 * layout.Scale), StringAlignment.Center);
        }

        internal static GraphicsPath Rounded(RectangleF rectangle, float radius)
        {
            var result = new GraphicsPath();
            float diameter = Math.Min(Math.Min(rectangle.Width, rectangle.Height), Math.Max(.5f, radius * 2));
            result.AddArc(rectangle.Left, rectangle.Top, diameter, diameter, 180, 90);
            result.AddArc(rectangle.Right - diameter, rectangle.Top, diameter, diameter, 270, 90);
            result.AddArc(rectangle.Right - diameter, rectangle.Bottom - diameter, diameter, diameter, 0, 90);
            result.AddArc(rectangle.Left, rectangle.Bottom - diameter, diameter, diameter, 90, 90);
            result.CloseFigure(); return result;
        }

        internal static void DrawString(Graphics graphics, string text, Font font, Color color, RectangleF rectangle, StringAlignment align)
        {
            if (rectangle.Width <= 0 || rectangle.Height <= 0) return;
            using (var format = new StringFormat(StringFormat.GenericTypographic) {
                Alignment = align, LineAlignment = StringAlignment.Center, Trimming = StringTrimming.EllipsisCharacter,
                FormatFlags = StringFormatFlags.NoWrap })
            using (var brush = new SolidBrush(color)) graphics.DrawString(text ?? "", font, brush, rectangle, format);
        }
    }
}
