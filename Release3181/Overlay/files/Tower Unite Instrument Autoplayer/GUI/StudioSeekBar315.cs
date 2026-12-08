using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>A focusable local-audio position control. Dragging previews a target; releasing commits one seek.</summary>
    internal sealed class StudioSeekBar315 : Control
    {
        private int minimum, maximum = 1000, value;
        private bool scrubbing;
        internal event EventHandler SeekRequested;
        internal event EventHandler SeekPreviewChanged;
        internal bool IsScrubbing { get { return scrubbing; } }
        public int Minimum { get { return minimum; } set { minimum = value; if (maximum <= minimum) maximum = minimum + 1; Value = this.value; Invalidate(); } }
        public int Maximum { get { return maximum; } set { maximum = Math.Max(minimum + 1, value); Value = this.value; Invalidate(); } }
        public int Value { get { return value; } set { int next = Math.Max(minimum, Math.Min(maximum, value)); if (next != this.value) { this.value = next; Invalidate(); } } }
        public int SmallChange { get; set; } = 10;
        public int LargeChange { get; set; } = 100;

        internal StudioSeekBar315()
        {
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            TabStop = true; AccessibleRole = AccessibleRole.Slider;
            Size = new Size(240, 28); MinimumSize = new Size(24, 24);
            BackColor = StudioTheme.Panel; ForeColor = StudioTheme.Accent; Cursor = Cursors.Hand;
        }

        private int Inset { get { return Math.Max(6, (int)Math.Round(8 * StudioTheme.DpiScale(this))); } }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            // Keep exactly the same value-to-pixel mapping as PreviewAt below.
            int inset = Math.Min(Inset, Math.Max(1, Width / 4));
            int span = Math.Max(1, Width - 2 * inset), center = Height / 2;
            int played = (int)Math.Round(span * (Value - Minimum) / (double)(Maximum - Minimum));
            float scale = StudioTheme.DpiScale(this);
            int thickness = Math.Max(3, (int)Math.Round(4 * scale));
            int radius = Math.Max(4, (int)Math.Round(5 * scale));
            float thumbX = inset + played;
            Color first = Enabled ? StudioTheme.Accent : StudioTheme.Disabled;
            Color second = Enabled ? StudioTheme.AccentSecondary : StudioTheme.Muted;
            var saved = e.Graphics.Save();
            try
            {
                e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
                using (var track = new Pen(StudioTheme.Border, thickness) { StartCap = LineCap.Round, EndCap = LineCap.Round })
                    e.Graphics.DrawLine(track, inset, center, inset + span, center);
                if (played > 0)
                {
                    if (Enabled)
                        using (var glow = new Pen(Color.FromArgb(15, StudioTheme.Accent), thickness + 4 * scale)
                            { StartCap = LineCap.Round, EndCap = LineCap.Round })
                            e.Graphics.DrawLine(glow, inset, center, thumbX, center);
                    using (var gradient = new LinearGradientBrush(new RectangleF(inset, center - thickness / 2f, span, thickness), first, second, 0f))
                    using (var filled = new Pen(gradient, thickness) { StartCap = LineCap.Round, EndCap = LineCap.Round })
                        e.Graphics.DrawLine(filled, inset, center, thumbX, center);
                }
                if (Enabled)
                {
                    float haloRadius = radius + (Focused && ShowFocusCues ? 6 : 5) * scale;
                    using (var halo = new SolidBrush(Color.FromArgb(Focused && ShowFocusCues ? 45 : 30,
                        Focused && ShowFocusCues ? StudioTheme.AccentSecondary : StudioTheme.Accent)))
                        e.Graphics.FillEllipse(halo, thumbX - haloRadius, center - haloRadius, haloRadius * 2, haloRadius * 2);
                }
                using (var thumb = new SolidBrush(Enabled ? StudioTheme.Text : StudioTheme.Muted))
                    e.Graphics.FillEllipse(thumb, thumbX - radius, center - radius, radius * 2, radius * 2);
                using (var rim = new Pen(Enabled ? StudioTheme.Accent : StudioTheme.Disabled, Math.Max(1, 1.5f * scale)))
                    e.Graphics.DrawEllipse(rim, thumbX - radius - scale, center - radius - scale, (radius + scale) * 2, (radius + scale) * 2);
            }
            finally { e.Graphics.Restore(saved); }
            if (Enabled && Focused && ShowFocusCues)
            {
                float cue = radius + 3 * scale;
                StudioFocus3181.Draw(e.Graphics, new RectangleF(thumbX - cue, center - cue, cue * 2, cue * 2),
                    cue, scale, StudioTheme.Focus);
            }
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (!Enabled || e.Button != MouseButtons.Left) return;
            Focus(); scrubbing = true; Capture = true; PreviewAt(e.X);
        }
        protected override void OnMouseMove(MouseEventArgs e)
        { base.OnMouseMove(e); if (scrubbing && Enabled) PreviewAt(e.X); }
        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            if (!scrubbing || e.Button != MouseButtons.Left) return;
            PreviewAt(e.X); scrubbing = false; Capture = false; Commit();
        }
        protected override void OnMouseCaptureChanged(EventArgs e)
        {
            base.OnMouseCaptureChanged(e);
            if (scrubbing && !Capture) { scrubbing = false; if (Enabled) Commit(); }
        }
        protected override void OnEnabledChanged(EventArgs e)
        {
            if (!Enabled) { scrubbing = false; Capture = false; }
            base.OnEnabledChanged(e); Invalidate();
        }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); Invalidate(); }
        protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); Invalidate(); }
        protected override bool IsInputKey(Keys keyData)
        {
            Keys key = keyData & Keys.KeyCode;
            return key == Keys.Left || key == Keys.Right || key == Keys.Up || key == Keys.Down ||
                key == Keys.Home || key == Keys.End || key == Keys.PageUp || key == Keys.PageDown || base.IsInputKey(keyData);
        }
        protected override void OnKeyDown(KeyEventArgs e)
        {
            if (Enabled && !scrubbing && e.Modifiers == Keys.None)
            {
                int next = Value; bool handled = true;
                switch (e.KeyCode)
                {
                    case Keys.Left: case Keys.Down: next -= Math.Max(1, SmallChange); break;
                    case Keys.Right: case Keys.Up: next += Math.Max(1, SmallChange); break;
                    case Keys.PageDown: next -= Math.Max(1, LargeChange); break;
                    case Keys.PageUp: next += Math.Max(1, LargeChange); break;
                    case Keys.Home: next = Minimum; break;
                    case Keys.End: next = Maximum; break;
                    default: handled = false; break;
                }
                if (handled)
                {
                    Value = next; SeekPreviewChanged?.Invoke(this, EventArgs.Empty); Commit();
                    e.Handled = e.SuppressKeyPress = true;
                }
            }
            base.OnKeyDown(e);
        }
        private void PreviewAt(int x)
        {
            int inset = Math.Min(Inset, Math.Max(1, Width / 4));
            double fraction = Math.Max(0, Math.Min(1, (x - inset) / (double)Math.Max(1, Width - 2 * inset)));
            Value = Minimum + (int)Math.Round(fraction * (Maximum - Minimum));
            SeekPreviewChanged?.Invoke(this, EventArgs.Empty);
        }
        private void Commit()
        {
            if (!Enabled) return;
            AccessibilityNotifyClients(AccessibleEvents.ValueChange, -1);
            SeekRequested?.Invoke(this, EventArgs.Empty);
        }
    }
}
