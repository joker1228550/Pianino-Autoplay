// Approved R2 material/geometry, connected to the production manual session snapshot.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Linq;
using Tower_Unite_Instrument_Autoplayer.Core;
namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal static class PianoManualOverlayRenderer31710
    {
        public const int ReferenceWidth = 744;
        public const int ReferenceHeight = 337;
        // Exact physical-key order from the released Core/PianoKeyboardLayout.cs.
        public const string WhiteKeys = "1234567890qwertyuiopasdfghjklzxcvbnm";
        [ThreadStatic] private static Dictionary<string, Font> frameFonts;
        private static readonly Color TextColor = PianoManualOverlayStyle3180.Text;
        internal static readonly Color Cyan = PianoManualOverlayStyle3180.Accent;
        private static readonly Color Violet = PianoManualOverlayStyle3180.AccentSecondary;
        // The performance status remains visibly red, distinct from decorative violet.
        internal static readonly Color Pressed = Color.FromArgb(255, 91, 104);
        private static readonly Color Red = Color.FromArgb(255, 91, 104);

        internal static RectangleF GetCompleteButtonBounds(Size size)
        { return PianoManualOverlayLayout31710.CompleteButton(size); }
        internal static Bitmap CreateBitmap(Size size, PianoManualOverlayFrame31710 frame)
        { return Render(size, frame); }
        // Per-HWND caches are bounded to one geometry and keyboard state. The
        // standalone renderer keeps its original uncached path for captures/tests.
        internal sealed class FrameCache3181 : IDisposable
        {
            internal readonly Dictionary<string, Font> Fonts = new Dictionary<string, Font>();
            private Size geometry;
            private Bitmap glass, keys;
            private readonly Dictionary<string, Bitmap> noteSprites = new Dictionary<string, Bitmap>();
            private readonly Queue<string> noteSpriteOrder = new Queue<string>();
            private long noteSpriteBytes;
            internal int NoteSpriteBuilds { get; private set; }
            private const long NoteSpriteLimit = 12L * 1024 * 1024;
            private double opacity = -1;
            private string keyState;
            internal int LayerBuilds { get; private set; }
            internal void Bind(Size size)
            { if (geometry != size) { Reset(); geometry = size; } }
            internal Bitmap Glass(float width, PianoManualOverlayFrame31710 frame)
            {
                if (glass != null && opacity == frame.PanelOpacity) return glass;
                glass?.Dispose(); glass = null; opacity = frame.PanelOpacity;
                glass = Layer(g => DrawGlass(g, width, frame)); return glass;
            }
            internal Bitmap Keys(PianoManualOverlayLayout31710 layout, PianoManualOverlayRange31710 range,
                PianoManualOverlayFrame31710 frame, float step)
            {
                string state = range.FirstWhite + ":" + range.WhiteCount + ":" + frame.WaitingForInput
                    + ":" + string.Join(",", frame.Held.OrderBy(x => x)) + ":" + string.Join(",", frame.Completed.OrderBy(x => x))
                    + ":" + string.Join(",", frame.Remaining.OrderBy(x => x));
                if (keys != null && keyState == state) return keys;
                keys?.Dispose(); keys = null; keyState = state;
                keys = Layer(g => DrawKeys(g, layout, range, frame, step)); return keys;
            }
            // Material is rasterized once per physical size/state, then moved by
            // integer pixels. The native cache uses the same R2 gradient, stroke,
            // glow and pressed colors as the reference renderer.
            internal void Note(Graphics target, RectangleF rect, bool sustained, bool played, bool glow)
            {
                float scale = geometry.Height / (float)ReferenceHeight;
                int x = (int)Math.Round(rect.Left * scale), y = (int)Math.Round(rect.Top * scale);
                int w = Math.Max(1, (int)Math.Round(rect.Width * scale)), h = Math.Max(1, (int)Math.Round(rect.Height * scale));
                int pad = Math.Max(2, (int)Math.Ceiling(18 * scale));
                string key = w + ":" + h + ":" + sustained + ":" + played + ":" + glow;
                Bitmap image;
                if (!noteSprites.TryGetValue(key, out image))
                {
                    int sw = checked(w + 2 * pad), sh = checked(h + 2 * pad);
                    long bytes = 4L * sw * sh;
                    if (bytes > NoteSpriteLimit)
                    {
                        var saved = target.Save();
                        try { target.ScaleTransform(scale, scale); DrawNoteMaterial(target, rect, sustained, played, glow); }
                        finally { target.Restore(saved); }
                        return;
                    }
                    while (noteSpriteOrder.Count > 0 && (noteSprites.Count >= 256 || noteSpriteBytes + bytes > NoteSpriteLimit))
                    {
                        string oldest = noteSpriteOrder.Dequeue();
                        var retired = noteSprites[oldest];
                        noteSpriteBytes -= 4L * retired.Width * retired.Height;
                        noteSprites.Remove(oldest); retired.Dispose();
                    }
                    image = new Bitmap(sw, sh, PixelFormat.Format32bppPArgb);
                    try
                    {
                        using (var g = Graphics.FromImage(image))
                        {
                            PrepareGraphics(g); g.Clear(Color.Transparent); g.ScaleTransform(scale, scale);
                            DrawNoteMaterial(g, new RectangleF(pad / scale, pad / scale, w / scale, h / scale), sustained, played, glow);
                        }
                        noteSprites.Add(key, image); noteSpriteOrder.Enqueue(key); noteSpriteBytes += bytes; NoteSpriteBuilds++;
                    }
                    catch { image.Dispose(); throw; }
                }
                target.DrawImageUnscaled(image, x - pad, y - pad);
            }
            private Bitmap Layer(Action<Graphics> draw)
            {
                var bitmap = new Bitmap(geometry.Width, geometry.Height, PixelFormat.Format32bppPArgb);
                try
                {
                    using (var g = Graphics.FromImage(bitmap))
                    {
                        PrepareGraphics(g); g.Clear(Color.Transparent);
                        float scale = geometry.Height / (float)ReferenceHeight;
                        g.ScaleTransform(scale, scale); draw(g);
                    }
                    LayerBuilds++; return bitmap;
                }
                catch { bitmap.Dispose(); throw; }
            }
            internal void Reset()
            {
                glass?.Dispose(); keys?.Dispose(); glass = keys = null;
                keyState = null; opacity = -1; geometry = Size.Empty;
                foreach (var sprite in noteSprites.Values) sprite.Dispose();
                noteSprites.Clear(); noteSpriteOrder.Clear(); noteSpriteBytes = 0;
                foreach (var font in Fonts.Values) font.Dispose(); Fonts.Clear();
            }
            public void Dispose() { Reset(); }
        }
        private static void PrepareGraphics(Graphics graphics)
        {
            graphics.CompositingMode = CompositingMode.SourceOver;
            graphics.CompositingQuality = CompositingQuality.HighQuality;
            graphics.SmoothingMode = SmoothingMode.AntiAlias;
            graphics.PixelOffsetMode = PixelOffsetMode.HighQuality;
            graphics.InterpolationMode = InterpolationMode.HighQualityBicubic;
            graphics.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
        }
        private static void CompositeLayer(Graphics graphics, Bitmap layer, bool replace)
        {
            var state = graphics.Save();
            try
            {
                graphics.ResetTransform();
                graphics.CompositingMode = replace ? CompositingMode.SourceCopy : CompositingMode.SourceOver;
                graphics.CompositingQuality = CompositingQuality.HighSpeed;
                graphics.InterpolationMode = InterpolationMode.NearestNeighbor;
                graphics.DrawImageUnscaled(layer, 0, 0);
            }
            finally { graphics.Restore(state); }
        }
        internal static void Draw(Graphics graphics, Size size, PianoManualOverlayFrame31710 frame, FrameCache3181 cache = null)
        {
            if (graphics == null) throw new ArgumentNullException(nameof(graphics));
            if (frame == null) throw new ArgumentNullException(nameof(frame));
            if (size.Width < 120 || size.Height < 100) throw new ArgumentOutOfRangeException(nameof(size));
            var saved = graphics.Save();
            cache?.Bind(size);
            var previousFonts = frameFonts; frameFonts = cache == null ? new Dictionary<string, Font>() : cache.Fonts;
            try
            {
                PrepareGraphics(graphics);
                float scale = size.Height / (float)ReferenceHeight, width = size.Width / scale;
                if (cache == null) graphics.Clear(Color.Transparent);
                else CompositeLayer(graphics, cache.Glass(width, frame), true);
                graphics.ScaleTransform(scale, scale);
                if (cache == null) DrawGlass(graphics, width, frame);
                DrawHeader(graphics, width, frame);
                DrawKeyboardAndNotes(graphics, width, frame, cache); DrawFooter(graphics, width, frame);
                if (frame.Configuring) DrawResizeGrip(graphics, width);
            }
            finally
            {
                graphics.Restore(saved);
                if (cache == null) foreach (var font in frameFonts.Values) font.Dispose();
                frameFonts = previousFonts;
            }
        }

        public static Bitmap Render(Size size, PianoManualOverlayFrame31710 state)
        {
            if (size.Width < 80 || size.Height < 80) throw new ArgumentOutOfRangeException("size");
            if (state == null) state = new PianoManualOverlayFrame31710();
            var bitmap = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppPArgb);
            try { using (Graphics g = Graphics.FromImage(bitmap)) Draw(g, size, state); }
            catch { bitmap.Dispose(); throw; }
            return bitmap;
        }

        private static void DrawGlass(Graphics g, float width, PianoManualOverlayFrame31710 state)
        {
            float opacity = Math.Max(0.10f, Math.Min(1f, (float)state.PanelOpacity));
            int alpha = (int)Math.Round(255 * opacity);
            RectangleF bounds = new RectangleF(0.65f, 0.65f, width - 1.3f, ReferenceHeight - 1.3f);
            using (GraphicsPath body = RoundPath(bounds, 20))
            {
                using (LinearGradientBrush glass = new LinearGradientBrush(bounds,
                    Color.FromArgb(alpha, 8, 18, 33), Color.FromArgb(alpha, 13, 12, 29), 12f))
                {
                    glass.InterpolationColors = new ColorBlend
                    {
                        Colors = new[] { Color.FromArgb(alpha, 8, 18, 33), Color.FromArgb(alpha, 12, 20, 38), Color.FromArgb(alpha, 13, 12, 29) },
                        Positions = new[] { 0f, .52f, 1f }
                    };
                    g.FillPath(glass, body);
                }
                GraphicsState clip = g.Save();
                g.SetClip(body);
                using (LinearGradientBrush topHighlight = new LinearGradientBrush(
                    new RectangleF(0, 0, width, 90), Color.FromArgb(11, Cyan), Color.FromArgb(0, Cyan), 90))
                    g.FillRectangle(topHighlight, 0, 0, width, 90);
                using (LinearGradientBrush bottomShade = new LinearGradientBrush(
                    new RectangleF(0, 230, width, 107), Color.FromArgb(0, 0, 0, 0), Color.FromArgb(65, 0, 0, 0), 90))
                    g.FillRectangle(bottomShade, 0, 230, width, 107);
                // The new material is actually darker, rather than merely less transparent.
                using (SolidBrush wash = new SolidBrush(Color.FromArgb(3, Violet)))
                    g.FillRectangle(wash, 0, 45, width, 163);
                using (LinearGradientBrush halo = new LinearGradientBrush(bounds, Color.FromArgb(12, Cyan), Color.FromArgb(12, Violet), 0f))
                using (Pen edgeGlow = new Pen(halo, 7)) g.DrawPath(edgeGlow, body);
                g.Restore(clip);
                using (LinearGradientBrush stroke = new LinearGradientBrush(bounds, Color.FromArgb(175, Cyan), Color.FromArgb(175, Violet), 0f))
                using (Pen border = new Pen(stroke, 1.15f)) g.DrawPath(border, body);
                using (Pen innerBorder = new Pen(Color.FromArgb(18, TextColor), .75f))
                using (GraphicsPath inner = RoundPath(new RectangleF(2, 2, width - 4, 333), 18.5f)) g.DrawPath(innerBorder, inner);
            }
        }

        private static void DrawHeader(Graphics g, float width, PianoManualOverlayFrame31710 state)
        {
            DrawBrand(g);
            using (Pen p = new Pen(Color.FromArgb(215, Violet), 1.2f)) g.DrawLine(p, 141, 13, 141, 28);
            string mode = state.Configuring ? "НАСТРОЙКА ПОЛОЖЕНИЯ" : state.Idle ? "ОЖИДАНИЕ КОМПОЗИЦИИ" : "РУЧНОЙ РЕЖИМ";
            DrawText(g, mode, 15.2f, FontStyle.Regular, TextColor,
                new RectangleF(165, 8, Math.Max(100, width - 315), 28), StringAlignment.Near, StringAlignment.Center);
            if (state.Configuring)
            {
                RectangleF button = new RectangleF(width - 116, 10, 93, 26);
                GlowRound(g, button, 5, Cyan, 7, 7);
                using (GraphicsPath path = RoundPath(button, 5))
                using (LinearGradientBrush fill = new LinearGradientBrush(button, Cyan, Mix(Cyan, Violet, .28f), 0f))
                {
                    g.FillPath(fill, path);
                    using (Pen stroke = new Pen(Color.FromArgb(150, TextColor), .8f)) g.DrawPath(stroke, path);
                }
                DrawText(g, "Готово", 13.2f, FontStyle.Bold, PianoManualOverlayStyle3180.Background, button, StringAlignment.Center, StringAlignment.Center);
            }
            else
            {
                string time = state.PositionMs < 0 ? "СТАРТ ЧЕРЕЗ " + Math.Max(1, (int)Math.Ceiling(-state.PositionMs / 1000))
                    : PianoManualOverlayFrame31710.TimeText(state.PositionMs) + " / " + PianoManualOverlayFrame31710.TimeText(state.DurationMs);
                DrawText(g, time, 14.5f, FontStyle.Regular, TextColor,
                    new RectangleF(width - 153, 8, 130, 28), StringAlignment.Far, StringAlignment.Center);
            }

            float left = 23, right = width - 22;
            using (Pen rail = new Pen(Color.FromArgb(48, Violet), 1.6f)) g.DrawLine(rail, left, 43.5f, right, 43.5f);
            float portion = state.DurationMs <= 0 ? 0f : Math.Max(0, Math.Min(1f, (float)(state.PositionMs / state.DurationMs)));
            if (portion > 0) GlowLineGradient(g, left, 43.5f, left + (right - left) * portion, 43.5f, Cyan, Mix(Cyan, Violet, .55f), 2.3f, 8);
        }

        private static void DrawKeyboardAndNotes(Graphics g, float width, PianoManualOverlayFrame31710 state, FrameCache3181 cache)
        {
            var range = state.Range ?? PianoManualOverlayRange31710.Reference;
            var layout = new PianoManualOverlayLayout31710(new Size((int)Math.Round(width), ReferenceHeight), range);
            float step = (width - 63) / range.WhiteCount;
            using (Pen grid = new Pen(Color.FromArgb(29, PianoManualOverlayStyle3180.Muted), .7f))
                for (int i = 0; i <= range.WhiteCount; i++)
                    g.DrawLine(grid, 33 + i * step, 47, 33 + i * step, 206);
            if (!state.Idle)
            {
                var saved = g.Save();
                if (cache == null) g.SetClip(new RectangleF(23, 45, width - 45, 165));
                else
                {
                    float scale;
                    using (var transform = g.Transform) scale = transform.Elements[0];
                    g.ResetTransform();
                    g.SetClip(new RectangleF(23 * scale, 45 * scale, (width - 45) * scale, 165 * scale));
                    g.CompositingQuality = CompositingQuality.HighSpeed;
                    g.InterpolationMode = InterpolationMode.NearestNeighbor;
                }
                try { DrawNotes(g, layout, state, step, cache); }
                finally { g.Restore(saved); }
            }
            if (cache == null) DrawKeys(g, layout, range, state, step);
            else CompositeLayer(g, cache.Keys(layout, range, state, step), false);
            GlowLineGradient(g, 23, 210, width - 22, 210, Cyan, Mix(Cyan, Violet, .55f), 3f, 8);
            if (state.Dense && !state.WaitingForInput)
                DrawText(g, "Плотная партия", 12f, FontStyle.Regular, PianoManualOverlayStyle3180.Muted,
                    new RectangleF(33, 47, 200, 23), StringAlignment.Near, StringAlignment.Center);
            if (state.Loading)
                DrawText(g, "Подготовка композиции…", 14f, FontStyle.Regular, TextColor,
                    new RectangleF(40, 64, width - 80, 30), StringAlignment.Center, StringAlignment.Center);
            if (state.WaitingForInput && state.Remaining.Count > 0 && !state.Configuring)
                DrawWaitingCaption(g, width, state);
        }
        private static void DrawKeys(Graphics g, PianoManualOverlayLayout31710 layout, PianoManualOverlayRange31710 range,
            PianoManualOverlayFrame31710 state, float step)
        {
            bool compactLabels = range.WhiteCount > 10;
            foreach (var key in layout.Keys.Where(key => !key.IsBlack))
            {
                bool red = state.Held.Contains(key.MidiNote) || state.Completed.Contains(key.MidiNote);
                DrawWhiteKey(g, key.Bounds, key.PhysicalKey, red, step, compactLabels);
                if (state.WaitingForInput && state.Remaining.Contains(key.MidiNote)) DrawExpected(g, key.Bounds);
            }
            foreach (var key in layout.Keys.Where(key => key.IsBlack))
            {
                bool red = state.Held.Contains(key.MidiNote) || state.Completed.Contains(key.MidiNote);
                DrawBlackKey(g, key.Bounds, key.PhysicalKey, compactLabels, red);
                if (state.WaitingForInput && state.Remaining.Contains(key.MidiNote)) DrawExpected(g, key.Bounds);
            }
        }
        private static void DrawExpected(Graphics g, RectangleF key)
        {
            using (GraphicsPath ring = RoundPath(new RectangleF(key.X + .8f, key.Y + 1, key.Width - 1.6f, key.Height - 1.8f), 5))
            using (Pen p = new Pen(Color.FromArgb(230, Cyan), 1.8f)) g.DrawPath(p, ring);
        }
        internal static string PitchLabel(int pitch)
        {
            for (int i = 0; i < WhiteKeys.Length; i++)
            {
                int natural = PianoKeyboardLayout.GetMidiNote(i, false);
                string key = char.ToUpperInvariant(WhiteKeys[i]).ToString();
                if (pitch == natural) return key;
                if (PianoKeyboardLayout.HasBlackKeyAfter(i) && pitch == natural + 1) return "Shift + " + key;
            }
            return pitch.ToString();
        }
        private static void DrawWaitingCaption(Graphics g, float width, PianoManualOverlayFrame31710 state)
        {
            string text = "Ожидание · " + state.CompletedInGroup + " / " + state.RequiredInGroup + " · " +
                string.Join("   ", state.Remaining.OrderBy(pitch => pitch).Select(PitchLabel));
            using (Font font = PianoManualOverlayStyle3180.Medium(13.5f))
            using (var format = new StringFormat(StringFormat.GenericTypographic))
            {
                format.Alignment = StringAlignment.Center;
                var area = new RectangleF(43, 53, width - 86, 104);
                SizeF measured = g.MeasureString(text, font, new SizeF(area.Width - 16, area.Height), format);
                area.Height = Math.Min(area.Height, Math.Max(25, measured.Height + 10));
                using (var path = RoundPath(area, 6))
                using (var brush = new SolidBrush(Color.FromArgb(225, 8, 18, 33))) g.FillPath(brush, path);
                area.Inflate(-8, -5);
                using (var brush = new SolidBrush(TextColor)) g.DrawString(text, font, brush, area, format);
            }
        }
        private static void DrawNotes(Graphics g, PianoManualOverlayLayout31710 layout, PianoManualOverlayFrame31710 state, float step, FrameCache3181 cache)
        {
            var occupied = new HashSet<int>(state.Notes.Select(note => note.MidiNote));
            foreach (var note in state.Notes)
            {
                var key = layout.FindKey(note.MidiNote); if (key == null) continue;
                float bottom = 210 - (float)((note.StartMs - state.PositionMs) / Math.Max(1, state.LookAheadMs) * 165);
                float top = 210 - (float)((note.EndMs - state.PositionMs) / Math.Max(1, state.LookAheadMs) * 165);
                bool sustained = note.DurationMs >= 400, played = state.IsPlayed(note);
                float min = 18;
                if (bottom - top < min) top = bottom - min;
                if (played && state.PositionMs - note.StartMs >= 0 && state.PositionMs - note.StartMs < PianoManualOverlayScore31710.RecentMs)
                { bottom = 210; top = Math.Min(top, bottom - min); }
                top = Math.Max(44, top); bottom = Math.Min(210, bottom);
                if (bottom <= top) continue;
                float w = Math.Min(sustained ? 25 : 50, step * (sustained ? .42f : .735f));
                if (note.High || occupied.Contains(note.MidiNote - 1) || occupied.Contains(note.MidiNote + 1))
                    w = Math.Min(w, layout.NoteHeadWidth(note.MidiNote));
                var bounds = new RectangleF(key.CenterX - w / 2, top, w, bottom - top);
                if (cache == null) DrawNoteMaterial(g, bounds, sustained, played, state.Notes.Length <= 512);
                else cache.Note(g, bounds, sustained, played, state.Notes.Length <= 512);
            }
        }
        private static void DrawNoteMaterial(Graphics g, RectangleF rect, bool sustained, bool played, bool glow)
        {
            float radius = Math.Min(rect.Width / 2, sustained ? 12 : 9);
            Color first = played ? Red : Cyan, second = played ? Color.FromArgb(247, 83, 112) : Violet;
            if (glow) { GlowRound(g, rect, radius, second, 14, 3); GlowRound(g, rect, radius, first, 10, 9); }
            using (GraphicsPath shape = RoundPath(rect, radius))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect,
                sustained ? Mix(first, PianoManualOverlayStyle3180.Panel, .48f) : Mix(first, second, .08f),
                Mix(first, second, sustained ? .30f : .38f), 90))
            {
                g.FillPath(fill, shape);
                using (LinearGradientBrush border = new LinearGradientBrush(rect, Color.FromArgb(235, first), Color.FromArgb(215, second), 0f))
                using (Pen edge = new Pen(border, 1.1f)) g.DrawPath(edge, shape);
            }
            if (sustained)
            {
                using (Pen p = new Pen(Color.FromArgb(220, first), 1.1f)) g.DrawLine(p, rect.Left + .8f, rect.Top + radius, rect.Left + .8f, rect.Bottom - radius);
                using (Pen p = new Pen(Color.FromArgb(180, second), 1.1f)) g.DrawLine(p, rect.Right - .8f, rect.Top + radius, rect.Right - .8f, rect.Bottom - radius);
            }
            else using (Pen p = new Pen(Color.FromArgb(100, TextColor), .9f))
                g.DrawLine(p, rect.Left + radius, rect.Top + 1.5f, rect.Right - radius, rect.Top + 1.5f);
        }

        private static void DrawWhiteKey(Graphics g, RectangleF rect, char physical, bool pressed, float step, bool allKeys)
        {
            if (pressed)
            {
                RectangleF redCap = new RectangleF(rect.X, rect.Y - 10.7f, rect.Width, 21);
                GlowRound(g, redCap, 7, Red, 14, 10);
                using (GraphicsPath redTop = RoundPath(redCap, 7))
                using (LinearGradientBrush fill = new LinearGradientBrush(redCap,
                    Color.FromArgb(235, Red), Color.FromArgb(255, 154, 38, 63), 90)) g.FillPath(fill, redTop);
            }
            using (GraphicsPath key = RoundPath(rect, 5))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect,
                pressed ? Color.FromArgb(255, 163, 40, 64) : Color.FromArgb(255, 70, 91, 115),
                pressed ? Color.FromArgb(255, 249, 77, 101) : Color.FromArgb(255, 160, 185, 207), 90))
            {
                g.FillPath(fill, key);
                using (Pen outline = new Pen(pressed ? Color.FromArgb(245, 255, 137, 147) : Color.FromArgb(170, Mix(Cyan, TextColor, .68f)), 1.1f)) g.DrawPath(outline, key);
            }
            using (Pen lip = new Pen(pressed ? Color.FromArgb(180, 255, 174, 181) : Color.FromArgb(160, Mix(Cyan, Violet, .42f)), 1f))
                g.DrawLine(lip, rect.Left + 5, rect.Bottom - 2.1f, rect.Right - 5, rect.Bottom - 2.1f);
            float font = Math.Min(24.4f, Math.Max(10f, step * (allKeys ? .53f : .42f)));
            DrawText(g, char.ToUpperInvariant(physical).ToString(), font, FontStyle.Bold,
                pressed ? Color.White : Color.FromArgb(12, 24, 39),
                new RectangleF(rect.X, 246, rect.Width, 34), StringAlignment.Center, StringAlignment.Center);
        }

        private static void DrawBlackKey(Graphics g, RectangleF rect, char physical, bool allKeys, bool pressed)
        {
            using (GraphicsPath shadow = RoundPath(new RectangleF(rect.X - 1.2f, rect.Y + 2, rect.Width + 2.4f, rect.Height + 1.2f), 5))
            using (SolidBrush brush = new SolidBrush(Color.FromArgb(140, 0, 0, 0))) g.FillPath(brush, shadow);
            using (GraphicsPath key = RoundPath(rect, 4.5f))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect,
                pressed ? Color.FromArgb(255, 163, 40, 64) : Color.FromArgb(255, 22, 36, 61), pressed ? Red : Color.FromArgb(255, 5, 10, 22), 90))
            {
                g.FillPath(fill, key);
                using (Pen border = new Pen(Color.FromArgb(175, 87, 124, 160), 1f)) g.DrawPath(border, key);
            }
            using (Pen highlight = new Pen(Color.FromArgb(125, Cyan), .8f))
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

        private static void DrawFooter(Graphics g, float width, PianoManualOverlayFrame31710 state)
        {
            using (LinearGradientBrush divider = new LinearGradientBrush(new PointF(0, 295), new PointF(width, 295), Color.FromArgb(40, Cyan), Color.FromArgb(40, Violet)))
            using (Pen separator = new Pen(divider, .8f)) g.DrawLine(separator, 0, 295, width, 295);
            DrawKeycap(g, state.PauseKey, new RectangleF(24, 302, 34, 25));
            DrawText(g, state.Paused ? "Продолжить" : "Пауза", 14f, FontStyle.Regular, TextColor,
                new RectangleF(66, 301, state.Paused ? 96 : 60, 27), StringAlignment.Near, StringAlignment.Center);
            float stopX = state.Paused ? 176 : 131;
            DrawKeycap(g, state.StopKey, new RectangleF(stopX, 302, 34, 25));
            DrawText(g, "Стоп", 14f, FontStyle.Regular, TextColor,
                new RectangleF(stopX + 42, 301, 60, 27), StringAlignment.Near, StringAlignment.Center);

            string status = state.Configuring ? "Перетащите окно или его угол" : state.Paused ? "На паузе" : state.Idle ? "Нет композиции" : state.Completed.Count > 0 ? "Сыгранные клавиши" : "Нажатые клавиши";
            float statusWidth = state.Configuring ? 255 : state.Completed.Count > 0 ? 162 : 146;
            float statusX = width - 23 - statusWidth;
            // The footer describes red played/pressed keys. Waiting has its
            // own remaining-chord guide above; it must not recolor this legend.
            Color indicator = state.Configuring ? Cyan : state.Paused ? PianoManualOverlayStyle3180.Warning
                : state.Idle ? PianoManualOverlayStyle3180.Muted : Red;
            if (!state.Configuring)
            {
                for (int i = 5; i > 0; i--)
                {
                    using (SolidBrush glow = new SolidBrush(Color.FromArgb(7, indicator))) g.FillEllipse(glow, statusX - 20 - i, 309 - i, 11 + i * 2, 11 + i * 2);
                }
                using (SolidBrush dot = new SolidBrush(indicator)) g.FillEllipse(dot, statusX - 20, 309, 11, 11);
            }
            DrawText(g, status, 13.5f, FontStyle.Regular, TextColor,
                new RectangleF(statusX, 301, statusWidth, 27), StringAlignment.Near, StringAlignment.Center);
        }

        private static void DrawKeycap(Graphics g, string text, RectangleF rect)
        {
            using (GraphicsPath path = RoundPath(rect, 4))
            using (LinearGradientBrush fill = new LinearGradientBrush(rect, Color.FromArgb(205, 24, 39, 63), Color.FromArgb(230, 10, 17, 33), 90))
            {
                g.FillPath(fill, path);
                using (Pen p = new Pen(Color.FromArgb(115, Cyan), .9f)) g.DrawPath(p, path);
            }
            DrawText(g, text, 14f, FontStyle.Bold, TextColor, new RectangleF(rect.X, rect.Y - .3f, rect.Width, rect.Height), StringAlignment.Center, StringAlignment.Center);
        }

        private static void DrawResizeGrip(Graphics g, float width)
        {
            using (Pen p = new Pen(Color.FromArgb(190, Violet), 1.2f))
                for (int i = 0; i < 3; i++) g.DrawLine(p, width - 15 + i * 4, 329, width - 8, 322 + i * 4);
        }

        private static void DrawBrand(Graphics g)
        {
            using (Font font = PianoManualOverlayStyle3180.Display(18f))
            using (SolidBrush brush = new SolidBrush(TextColor))
            using (StringFormat format = new StringFormat(StringFormat.GenericTypographic))
            {
                format.FormatFlags |= StringFormatFlags.NoWrap;
                format.LineAlignment = StringAlignment.Center;
                g.DrawString("PIANINO", font, brush, new RectangleF(22, 6, 112, 29), format);
            }
        }

        private static void DrawText(Graphics g, string text, float pixels, FontStyle style, Color color, RectangleF rect,
            StringAlignment horizontal, StringAlignment vertical, string family = null)
        {
            string key = (family ?? "Manrope") + ":" + pixels.ToString("R", System.Globalization.CultureInfo.InvariantCulture) + ":" + style;
            Font font;
            if (!frameFonts.TryGetValue(key, out font))
            {
                font = family == "Segoe UI Symbol" ? new Font(family, pixels, style, GraphicsUnit.Pixel)
                    : (style & FontStyle.Bold) != 0 ? PianoManualOverlayStyle3180.Bold(pixels) : PianoManualOverlayStyle3180.Medium(pixels);
                frameFonts.Add(key, font);
            }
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

        private static Color Mix(Color first, Color second, float portion)
        {
            portion = Math.Max(0, Math.Min(1, portion));
            return Color.FromArgb(255,
                (int)Math.Round(first.R + (second.R - first.R) * portion),
                (int)Math.Round(first.G + (second.G - first.G) * portion),
                (int)Math.Round(first.B + (second.B - first.B) * portion));
        }

        private static void GlowLineGradient(Graphics g, float x1, float y1, float x2, float y2,
            Color first, Color second, float core, int spread)
        {
            if (Math.Abs(x2 - x1) < .01f && Math.Abs(y2 - y1) < .01f) return;
            for (int i = spread; i >= 2; i -= 2)
            {
                using (LinearGradientBrush halo = new LinearGradientBrush(new PointF(x1, y1), new PointF(x2, y2),
                    Color.FromArgb(7, first), Color.FromArgb(7, second)))
                using (Pen glow = new Pen(halo, core + i))
                {
                    glow.StartCap = LineCap.Round;
                    glow.EndCap = LineCap.Round;
                    g.DrawLine(glow, x1, y1, x2, y2);
                }
            }
            using (LinearGradientBrush stroke = new LinearGradientBrush(new PointF(x1, y1), new PointF(x2, y2), first, second))
            using (Pen line = new Pen(stroke, core))
            {
                line.StartCap = LineCap.Flat;
                line.EndCap = LineCap.Flat;
                g.DrawLine(line, x1, y1, x2, y2);
            }
            using (Pen center = new Pen(Color.FromArgb(120, TextColor), .65f)) g.DrawLine(center, x1, y1, x2, y2);
        }

        private static void GlowRound(Graphics g, RectangleF rect, float radius, Color color, int spread, int alpha)
        {
            using (GraphicsPath path = RoundPath(rect, radius))
                for (int i = spread; i >= 2; i -= 2)
                {
                    using (Pen glow = new Pen(Color.FromArgb(alpha, color), i)) g.DrawPath(glow, path);
                }
        }

        internal static GraphicsPath Rounded(RectangleF r, float radius) { return RoundPath(r, radius); }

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

        internal static void DrawString(Graphics graphics, string text, Font font, Color color, RectangleF rectangle, StringAlignment align)
        {
            using (var format = new StringFormat(StringFormat.GenericTypographic) { Alignment = align, LineAlignment = StringAlignment.Center,
                Trimming = StringTrimming.EllipsisCharacter, FormatFlags = StringFormatFlags.NoWrap })
            using (var brush = new SolidBrush(color)) graphics.DrawString(text ?? "", font, brush, rectangle, format);
        }
        private static string FormatTime(int milliseconds)
        {
            int seconds = Math.Max(0, milliseconds) / 1000;
            return (seconds / 60).ToString("00") + ":" + (seconds % 60).ToString("00");
        }
    }
}
