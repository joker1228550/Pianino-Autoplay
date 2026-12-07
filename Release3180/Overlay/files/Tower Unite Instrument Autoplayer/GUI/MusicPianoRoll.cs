using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Threading;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal sealed class PianoRollViewData
    {
        internal PlaybackTimeline Timeline;
        // One entry per voice, arranged as an implicit balanced interval tree.
        // A prefix maximum cannot skip old notes after one very long sustain.
        internal double[] SubtreeMaximumEnds;
        internal double Origin, Duration;
        internal int Low, High;
        internal static PianoRollViewData Prepare(PlaybackTimeline timeline, double origin, double duration,
            CancellationToken cancellation = default(CancellationToken))
        {
            cancellation.ThrowIfCancellationRequested();
            var result = new PianoRollViewData { Timeline = timeline, Origin = origin, Duration = duration,
                SubtreeMaximumEnds = new double[timeline == null ? 0 : timeline.Voices.Count], Low = 48, High = 84 };
            int lowest = 127, highest = 0;
            for (int index = 0; index < result.SubtreeMaximumEnds.Length; index++)
            {
                if ((index & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                TimedNoteEvent note = timeline.Voices[index].Event;
                result.SubtreeMaximumEnds[index] = note.StartMs + note.DurationMs;
                lowest = Math.Min(lowest, note.MidiNoteNumber); highest = Math.Max(highest, note.MidiNoteNumber);
            }
            if (result.SubtreeMaximumEnds.Length > 0)
            {
                result.Low = Math.Max(0, lowest - 2); result.High = Math.Min(127, highest + 2);
                if (result.High - result.Low < 12) { result.Low = Math.Max(0, result.Low - 6); result.High = Math.Min(127, result.High + 6); }
                int prepared = 0;
                result.BuildMaximumEnds(0, result.SubtreeMaximumEnds.Length, cancellation, ref prepared);
            }
            cancellation.ThrowIfCancellationRequested(); return result;
        }

        private double BuildMaximumEnds(int begin, int end, CancellationToken cancellation, ref int prepared)
        {
            if (begin >= end) return double.NegativeInfinity;
            if ((prepared++ & 1023) == 0) cancellation.ThrowIfCancellationRequested();
            int middle = begin + (end - begin) / 2;
            double maximum = SubtreeMaximumEnds[middle];
            maximum = Math.Max(maximum, BuildMaximumEnds(begin, middle, cancellation, ref prepared));
            maximum = Math.Max(maximum, BuildMaximumEnds(middle + 1, end, cancellation, ref prepared));
            return SubtreeMaximumEnds[middle] = maximum;
        }

        // Caller owns/reuses the bounded buffer. Results keep the original
        // chronological paint order, including voices held over the viewport.
        internal int CopyVisibleVoiceIndices(double first, double last, int[] buffer, out int examined)
        {
            if (buffer == null) throw new ArgumentNullException(nameof(buffer));
            int count = 0; examined = 0;
            if (last > first && buffer.Length > 0 && Timeline != null)
                CopyVisible(0, SubtreeMaximumEnds.Length, first - Origin, last - Origin, buffer, ref count, ref examined);
            return count;
        }

        private void CopyVisible(int begin, int end, double first, double last, int[] buffer, ref int count, ref int examined)
        {
            if (begin >= end || count == buffer.Length) return;
            int middle = begin + (end - begin) / 2;
            examined++;
            if (SubtreeMaximumEnds[middle] <= first || Timeline.Voices[begin].Event.StartMs >= last) return;
            CopyVisible(begin, middle, first, last, buffer, ref count, ref examined);
            if (count == buffer.Length) return;
            TimedNoteEvent note = Timeline.Voices[middle].Event;
            if (note.StartMs < last && note.StartMs + note.DurationMs > first) buffer[count++] = middle;
            if (note.StartMs < last) CopyVisible(middle + 1, end, first, last, buffer, ref count, ref examined);
        }
    }

    /// <summary>A bounded viewport, not one child control per MIDI note.</summary>
    internal sealed class MusicPianoRoll : Control
    {
        private PianoRollViewData viewData;
        private const int MaximumDrawnNotes = 5000;
        private readonly int[] visibleVoiceIndices = new int[MaximumDrawnNotes + 1];
        private double origin, duration, position;
        private int low = 48, high = 84;
        internal double PositionMs
        {
            get { return position; }
            set { if (Math.Abs(position - value) < 5) return; position = value; if (Visible) Invalidate(); }
        }
        internal MusicPianoRoll()
        {
            DoubleBuffered = true; BackColor = StudioTheme.Input; ForeColor = StudioTheme.Text;
            SetStyle(ControlStyles.ResizeRedraw, true);
            AccessibleName = "Пианоролл: видимый фрагмент высот и длительностей нот";
        }
        internal void SetTimeline(PlaybackTimeline value, double sourceOrigin, double totalDuration)
        {
            SetPreparedTimeline(PianoRollViewData.Prepare(value, sourceOrigin, totalDuration));
        }
        internal void SetPreparedTimeline(PianoRollViewData data)
        {
            viewData = data;
            if (data == null) { origin = duration = 0; low = 48; high = 84; }
            else { origin = data.Origin; duration = data.Duration; low = data.Low; high = data.High; }
            Invalidate();
        }
        protected override void OnPaint(PaintEventArgs args)
        {
            base.OnPaint(args);
            Graphics graphics = args.Graphics;
            graphics.Clear(StudioTheme.Panel);
            float scale = StudioTheme.DpiScale(this);
            Font labelFont = StudioTheme.CaptionFont;
            Size label = TextRenderer.MeasureText(graphics, "C10", labelFont, Size.Empty,
                TextFormatFlags.NoPadding | TextFormatFlags.SingleLine);
            int left = Math.Max(StudioVisuals312.Scale(43, scale), label.Width + StudioVisuals312.Scale(10, scale));
            int top = Math.Max(StudioVisuals312.Scale(33, scale), label.Height + StudioVisuals312.Scale(8, scale));
            int width = Width - left - StudioVisuals312.Scale(12, scale);
            int height = Height - top - StudioVisuals312.Scale(29, scale);
            if (width <= 0 || height <= 0) return;
            var viewport = new Rectangle(left, top, width, height);
            double visibleSpan = Math.Min(15000, Math.Max(2000, duration));
            double first = Math.Max(0, position - visibleSpan * 0.25);
            double last = first + visibleSpan;
            int pitchCount = Math.Max(1, high - low + 1);
            using (var background = new LinearGradientBrush(viewport, Color.FromArgb(12, 22, 40), Color.FromArgb(20, 25, 46), 90f))
                graphics.FillRectangle(background, viewport);
            using (var grid = new Pen(Color.FromArgb(37, 52, 77), Math.Max(1, scale)))
            {
                // Pitch and clock labels still describe the real score's range
                // and moving timeline; only the approved visual material changes.
                for (int pitch = low; pitch <= high; pitch++)
                {
                    float y = top + height - (pitch - low + 1) * height / (float)pitchCount;
                    if (pitch % 12 != 0) continue;
                    graphics.DrawLine(grid, left, y, left + width, y);
                    int textY = Math.Max(top, Math.Min(Height - label.Height - 2, (int)Math.Round(y - label.Height / 2f)));
                    TextRenderer.DrawText(graphics, MidiImporter.NoteName(pitch), labelFont,
                        new Rectangle(0, textY, Math.Max(1, left - StudioVisuals312.Scale(8, scale)), label.Height), StudioTheme.Muted,
                        TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.VerticalCenter);
                }
                for (double second = Math.Ceiling(first / 1000); second * 1000 <= last; second++)
                {
                    float x = left + (float)((second * 1000 - first) / visibleSpan * width);
                    graphics.DrawLine(grid, x, top, x, top + height);
                    if (((int)second & 1) != 0) continue;
                    string text = ((int)second).ToString() + "с";
                    Size measured = TextRenderer.MeasureText(graphics, text, labelFont, Size.Empty,
                        TextFormatFlags.NoPadding | TextFormatFlags.SingleLine);
                    int labelX = Math.Max(left, Math.Min(Width - measured.Width - StudioVisuals312.Scale(2, scale), (int)Math.Round(x)));
                    TextRenderer.DrawText(graphics, text, labelFont, new Rectangle(labelX, 0, measured.Width, top - StudioVisuals312.Scale(6, scale)),
                        StudioTheme.Muted, TextFormatFlags.NoPadding | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.VerticalCenter);
                }
            }
            bool dense = false;
            GraphicsState saved = graphics.Save();
            try
            {
                graphics.SetClip(viewport, CombineMode.Intersect);
                graphics.SmoothingMode = SmoothingMode.AntiAlias;
                using (var cyan = new SolidBrush(Color.FromArgb(210, StudioTheme.Accent)))
                using (var violet = new SolidBrush(Color.FromArgb(210, StudioTheme.AccentSecondary)))
                using (var percussion = new SolidBrush(Color.FromArgb(210, StudioTheme.Warning)))
                using (var cyanGlow = new SolidBrush(Color.FromArgb(30, StudioTheme.Accent)))
                using (var violetGlow = new SolidBrush(Color.FromArgb(30, StudioTheme.AccentSecondary)))
                using (var percussionGlow = new SolidBrush(Color.FromArgb(30, StudioTheme.Warning)))
                using (var highlight = new Pen(Color.FromArgb(240, 240, 255, 255), Math.Max(.8f, scale)))
                using (var path = new GraphicsPath())
                {
                    if (viewData != null && viewData.Timeline != null)
                    {
                        int examined;
                        int visibleCount = viewData.CopyVisibleVoiceIndices(first, last, visibleVoiceIndices, out examined);
                        dense = visibleCount > MaximumDrawnNotes;
                        PlaybackTimeline timeline = viewData.Timeline;
                        for (int visible = 0; visible < Math.Min(visibleCount, MaximumDrawnNotes); visible++)
                        {
                            int index = visibleVoiceIndices[visible];
                            TimedNoteEvent note = timeline.Voices[index].Event;
                            double start = origin + note.StartMs, end = start + note.DurationMs;
                            float x1 = left + (float)((Math.Max(first, start) - first) / visibleSpan * width);
                            float x2 = left + (float)((Math.Min(last, end) - first) / visibleSpan * width);
                            float y = top + height - (note.MidiNoteNumber - low + 1) * height / (float)pitchCount;
                            float row = Math.Max(1, height / (float)pitchCount - 1);
                            var noteBounds = new RectangleF(x1, y, Math.Max(1, x2 - x1), row);
                            bool lowerVoice = note.MidiNoteNumber - low < pitchCount * .3f;
                            bool drum = timeline.Voices[index].Percussion;
                            Brush fill = drum ? percussion : lowerVoice ? violet : cyan;
                            Brush glow = drum ? percussionGlow : lowerVoice ? violetGlow : cyanGlow;
                            // Reuse one path and six brushes for the entire frame,
                            // including the bounded 5000-note dense case.
                            RoundNotePath3180(path, new RectangleF(noteBounds.X - 2 * scale, noteBounds.Y - 3 * scale,
                                noteBounds.Width + 4 * scale, noteBounds.Height + 6 * scale), 5 * scale);
                            graphics.FillPath(glow, path);
                            RoundNotePath3180(path, noteBounds, 3 * scale);
                            graphics.FillPath(fill, path);
                            if (noteBounds.Width > 5 * scale && row >= 2 * scale)
                                graphics.DrawLine(highlight, noteBounds.Left + 2 * scale, noteBounds.Top + scale,
                                    noteBounds.Right - 2 * scale, noteBounds.Top + scale);
                        }
                    }
                }
                float positionX = left + (float)((position - first) / visibleSpan * width);
                if (positionX >= left && positionX <= left + width)
                {
                    using (var glow = new Pen(Color.FromArgb(35, StudioTheme.Accent), 7 * scale))
                        graphics.DrawLine(glow, positionX, top, positionX, top + height);
                    using (var cursor = new Pen(StudioTheme.Accent, 1.5f * scale))
                        graphics.DrawLine(cursor, positionX, top, positionX, top + height);
                }
            }
            finally { graphics.Restore(saved); }
            if (dense)
            {
                var warning = new Rectangle(left + StudioVisuals312.Scale(4, scale), top + StudioVisuals312.Scale(2, scale),
                    Math.Max(1, width - StudioVisuals312.Scale(8, scale)), Math.Max(label.Height * 3, height - StudioVisuals312.Scale(4, scale)));
                TextRenderer.DrawText(graphics, "Плотный участок: отображение ограничено, звук и клавиши сохраняются полностью.", labelFont,
                    warning, StudioTheme.Muted, TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.WordBreak);
            }
        }

        private static void RoundNotePath3180(GraphicsPath path, RectangleF bounds, float radius)
        {
            path.Reset();
            float diameter = Math.Min(radius * 2, Math.Min(bounds.Width, bounds.Height));
            if (diameter <= 1) { path.AddRectangle(bounds); return; }
            path.AddArc(bounds.Left, bounds.Top, diameter, diameter, 180, 90);
            path.AddArc(bounds.Right - diameter, bounds.Top, diameter, diameter, 270, 90);
            path.AddArc(bounds.Right - diameter, bounds.Bottom - diameter, diameter, diameter, 0, 90);
            path.AddArc(bounds.Left, bounds.Bottom - diameter, diameter, diameter, 90, 90);
            path.CloseFigure();
        }
    }
}
