using System;
using System.Drawing;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Captions and time use reserved rectangles. Their changing text never
    // participates in measurement, so preview ticks cannot resize the Studio.
    internal sealed class StudioPreviewGeometry3130
    {
        internal Rectangle Caption, Seek, Time, Audio, Details, VolumeLabel, Volume;
        internal int Height;
        internal static StudioPreviewGeometry3130 Arrange(int width, float scale, int fontHeight, int audioWidth, int detailsWidth, int measuredTimeWidth = 0)
        {
            width = Math.Max(1, width); scale = Math.Max(.5f, Math.Min(4, scale));
            Func<int, int> px = n => Math.Max(1, (int)Math.Ceiling(n * scale));
            int inset = Math.Min(px(4), Math.Max(0, (width - 1) / 2));
            int available = Math.Max(1, width - inset * 2), gap = Math.Min(px(6), Math.Max(0, available / 12));
            int row = Math.Max(px(34), fontHeight + px(12));
            int audio = Math.Max(px(72), audioWidth), details = Math.Max(px(94), detailsWidth);
            int clock = PreviewTimelineGeometry3140.RequiredTimeWidth(scale, measuredTimeWidth);
            var value = new StudioPreviewGeometry3130();
            if ((long)available >= Math.Max((long)px(680), (long)audio + details + px(258) + clock + gap * 4))
            {
                int caption = px(154), time = clock, seek = available - caption - time - audio - details - gap * 4;
                int x = inset;
                value.Caption = new Rectangle(x, inset, caption, row); x += caption + gap;
                value.Seek = new Rectangle(x, inset, seek, row); x += seek + gap;
                value.Time = new Rectangle(x, inset, time, row); x += time + gap;
                value.Audio = new Rectangle(x, inset, audio, row); x += audio + gap;
                value.Details = new Rectangle(x, inset, details, row);
                value.Height = row + inset * 2;
            }
            else
            {
                bool third = available < audio + details + px(80) + gap * 2;
                var timeline = PreviewTimelineGeometry3140.Arrange(available, scale, fontHeight, measuredTimeWidth);
                value.Seek = timeline.Seek; value.Seek.Offset(inset, inset + row + gap);
                value.Time = timeline.Time; value.Time.Offset(inset, inset + row + gap);
                if (!third)
                {
                    int caption = available - audio - details - gap * 2;
                    value.Caption = new Rectangle(inset, inset, caption, row);
                    value.Audio = new Rectangle(inset + caption + gap, inset, audio, row);
                    value.Details = new Rectangle(inset + caption + audio + gap * 2, inset, details, row);
                    value.Height = row + gap + timeline.Height + inset * 2;
                }
                else
                {
                    int first = Math.Max(1, (available - gap) / 2), second = Math.Max(0, available - first - gap);
                    value.Caption = new Rectangle(inset, inset, available, row);
                    int actionsTop = inset + row + gap + timeline.Height + gap;
                    value.Audio = new Rectangle(inset, actionsTop, first, row);
                    value.Details = new Rectangle(inset + first + gap, actionsTop, second, row);
                    value.Height = row * 2 + gap * 2 + timeline.Height + inset * 2;
                }
            }
            return value;
        }
    }

    internal sealed class StudioPreviewStrip3130 : UserControl
    {
        private readonly Label caption, time, volumeLabel;
        private readonly StudioSeekBar315 seek;
        private readonly StudioSeekBar315 volume;
        private readonly Button audio, details;
        private bool arranging;
        private int measuredHeight;
        private Font measuredClockFont;
        private int measuredClockWidth;
        private bool compact3150;
        internal bool Compact3150
        {
            get { return compact3150; }
            set { if (compact3150 == value) return; compact3150 = value; PerformLayout(); }
        }
        internal event EventHandler MeasuredHeightChanged;

        internal StudioPreviewStrip3130(Label caption, Label time, StudioSeekBar315 seek, Button audio, Button details,
            Label volumeLabel, StudioSeekBar315 volume)
        {
            this.caption = caption; this.time = time; this.seek = seek; this.audio = audio; this.details = details;
            this.volumeLabel = volumeLabel; this.volume = volume;
            Name = "StudioLocalPreviewStrip3130"; Dock = DockStyle.Fill; Margin = Padding.Empty;
            AutoSize = false; Size = new Size(800, 44);
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            foreach (Control control in new Control[] { caption, time, seek, audio, details, volumeLabel, volume })
            {
                control.Dock = DockStyle.None; control.Anchor = AnchorStyles.Left | AnchorStyles.Top;
                control.AutoSize = false; control.Margin = Padding.Empty; Controls.Add(control);
                control.FontChanged += (s, e) => PerformLayout();
            }
            caption.AutoEllipsis = time.AutoEllipsis = true;
            caption.TabStop = time.TabStop = false;
            seek.MinimumSize = Size.Empty;
            seek.TabIndex = 0; audio.TabIndex = 1; details.TabIndex = 2;
            volume.TabIndex = 3; volumeLabel.TabStop = false; volumeLabel.AutoEllipsis = true;
            volumeLabel.TextAlign = ContentAlignment.MiddleLeft; volume.MinimumSize = Size.Empty;
            StudioTheme.Secondary(volumeLabel);
            caption.TextAlign = ContentAlignment.MiddleLeft; time.TextAlign = ContentAlignment.MiddleRight;
            StudioTheme.Secondary(caption); StudioTheme.Secondary(time);
            PreviewClockMetrics3140.BindAccessibleTime(time, seek);
            details.EnabledChanged += (s, e) => PerformLayout();
        }

        private StudioPreviewGeometry3130 Measure(int width)
        {
            if (!Equals(measuredClockFont, time.Font))
            { measuredClockFont = time.Font; measuredClockWidth = PreviewClockMetrics3140.Measure(time.Font); }
            float scale = StudioTheme.DpiScale(this);
            Func<int, int> px = n => Math.Max(1, StudioVisuals312.Scale(n, scale));
            int gap = px(8), inset = px(4);
            int labelWidth = TextRenderer.MeasureText("Громкость 100%", volumeLabel.Font, Size.Empty,
                TextFormatFlags.NoPadding | TextFormatFlags.SingleLine).Width + px(8);
            int volumeWidth = px(136), groupWidth = labelWidth + gap + volumeWidth;
            int minimumBase = PreviewTimelineGeometry3140.RequiredTimeWidth(scale, measuredClockWidth)
                + px(72) + Math.Max(px(64), audio.GetPreferredSize(Size.Empty).Width) + gap * 2 + inset * 2;
            bool inline = compact3150 ? width >= groupWidth + gap + minimumBase
                : width >= Math.Max(px(1050), groupWidth + px(740));
            bool stacked = compact3150 && !inline && width >= Math.Max(labelWidth, volumeWidth) + gap + minimumBase;
            if (stacked) { inline = true; groupWidth = Math.Max(labelWidth, volumeWidth); }
            int baseWidth = inline ? Math.Max(1, width - groupWidth - gap) : width;
            var value = compact3150 ? CompactGeometry3150(baseWidth, scale)
                : StudioPreviewGeometry3130.Arrange(baseWidth, scale, Math.Max(caption.Font.Height, time.Font.Height),
                    audio.GetPreferredSize(Size.Empty).Width, details.GetPreferredSize(Size.Empty).Width, measuredClockWidth);
            int row = Math.Max(px(34), volumeLabel.Font.Height + px(12));
            int x = inline ? baseWidth + gap : inset;
            int top = inline ? inset : value.Height + gap;
            int available = Math.Max(1, width - x - inset);
            if (stacked)
            {
                int labelHeight = volumeLabel.Font.Height + px(2);
                value.VolumeLabel = new Rectangle(x, top, Math.Min(groupWidth, available), labelHeight);
                value.Volume = new Rectangle(x, top + labelHeight, Math.Min(groupWidth, available), Math.Max(1, row - labelHeight));
            }
            else
            {
                labelWidth = Math.Min(labelWidth, Math.Max(1, available - gap - px(56)));
                value.VolumeLabel = new Rectangle(x, top, labelWidth, row);
                value.Volume = new Rectangle(x + labelWidth + gap, top,
                    Math.Max(1, Math.Min(volumeWidth, available - labelWidth - gap)), row);
            }
            value.Height = Math.Max(value.Height, top + row + inset);
            return value;
        }

        private StudioPreviewGeometry3130 CompactGeometry3150(int width, float scale)
        {
            Func<int, int> px = logicalPixels => Math.Max(1, StudioVisuals312.Scale(logicalPixels, scale));
            int inset = px(4), gap = px(8), available = Math.Max(1, width - inset * 2);
            int row = Math.Max(px(34), Math.Max(caption.Font.Height, time.Font.Height) + px(12));
            int audioWidth = Math.Min(available / 3, Math.Max(px(64), audio.GetPreferredSize(Size.Empty).Width));
            int timelineWidth = Math.Max(1, available - audioWidth - gap);
            int timeWidth = PreviewTimelineGeometry3140.RequiredTimeWidth(scale, measuredClockWidth);
            // The compact main-screen seek remains usable at 72 dp; reserve
            // the complete long-time label and avoid taking a second row from
            // the notation editor merely to show the volume control.
            var timeline = timelineWidth >= timeWidth + px(72) + gap
                ? new PreviewTimelineGeometry3140 { Seek = new Rectangle(0, 0, timelineWidth - timeWidth - gap, row),
                    Time = new Rectangle(timelineWidth - timeWidth, 0, timeWidth, row), Height = row }
                : PreviewTimelineGeometry3140.Arrange(timelineWidth,
                    scale, Math.Max(caption.Font.Height, time.Font.Height), measuredClockWidth);
            bool issue = details.Enabled;
            var value = new StudioPreviewGeometry3130();
            int top = inset;
            if (issue)
            {
                int detailWidth = Math.Min(available / 2, details.GetPreferredSize(Size.Empty).Width);
                value.Caption = new Rectangle(inset, top, Math.Max(1, available - detailWidth - gap), row);
                value.Details = new Rectangle(inset + available - detailWidth, top, detailWidth, row);
                top += row + gap;
            }
            value.Seek = timeline.Seek; value.Seek.Offset(inset, top);
            value.Time = timeline.Time; value.Time.Offset(inset, top);
            value.Audio = new Rectangle(inset + available - audioWidth, top, audioWidth, row);
            value.Height = top + Math.Max(row, timeline.Height) + inset;
            return value;
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 && proposedSize.Width < 100000 ? proposedSize.Width : Math.Max(1, Width);
            return new Size(width, caption == null ? 40 : Measure(width).Height);
        }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging) return;
            if (caption == null) { base.OnLayout(e); return; }
            arranging = true;
            try
            {
                base.OnLayout(e); var layout = Measure(Math.Max(1, ClientSize.Width));
                caption.Visible = !compact3150 || details.Enabled;
                details.Visible = !compact3150 || details.Enabled;
                Place(caption, layout.Caption); Place(seek, layout.Seek); Place(time, layout.Time);
                Place(audio, layout.Audio); Place(details, layout.Details);
                Place(volumeLabel, layout.VolumeLabel); Place(volume, layout.Volume);
                if (measuredHeight != layout.Height)
                { measuredHeight = layout.Height; MeasuredHeightChanged?.Invoke(this, EventArgs.Empty); }
            }
            finally { arranging = false; }
        }

        private static void Place(Control control, Rectangle bounds)
        {
            // Hidden compact actions have no reserved rectangle. The theme's
            // generic 28-pixel minimum must not turn an empty layout slot into
            // a nonempty overlapping control inside this owned layout.
            if (bounds.IsEmpty && control.MinimumSize != Size.Empty) control.MinimumSize = Size.Empty;
            if (control.Bounds != bounds) control.Bounds = bounds;
        }
    }
}
