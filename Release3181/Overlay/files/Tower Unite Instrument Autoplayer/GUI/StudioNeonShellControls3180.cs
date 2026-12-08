using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Native presentation only. Musical time, selection and playback stay in
    // the existing application controllers; no sample songs or synthetic state.
    internal sealed class StudioNeonSurface3180 : Panel
    {
        internal StudioNeonSurface3180()
        { BackColor = StudioTheme.Panel; DoubleBuffered = true; SetStyle(ControlStyles.ResizeRedraw, true); }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);
            if (Width < 3 || Height < 3) return;
            float scale = StudioTheme.DpiScale(this);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            StudioNeonVisuals3180.Outline(e.Graphics, new RectangleF(.6f, .6f, Width - 1.3f, Height - 1.3f),
                13 * scale, Color.FromArgb(70, StudioTheme.Accent), Color.FromArgb(58, StudioTheme.AccentSecondary), false, scale);
            using (var pen = new Pen(Color.FromArgb(24, StudioTheme.Accent), 3 * scale))
                e.Graphics.DrawLine(pen, 20 * scale, 1, Math.Max(20 * scale, Width * .35f), 1);
        }
    }

    internal sealed class StudioSegment3180 : Control
    {
        private readonly string[] items;
        private int selected;
        internal event EventHandler SelectionChanged;
        internal int SelectedIndex { get { return selected; } }
        internal StudioSegment3180(params string[] labels)
        {
            if (labels == null || labels.Length == 0) throw new ArgumentException("Segment labels are required.", nameof(labels));
            items = (string[])labels.Clone(); Height = 36; Cursor = Cursors.Hand; TabStop = true;
            Font = StudioTheme.BodyFont; AccessibleRole = AccessibleRole.PageTabList;
            AccessibleDescription = items[0];
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
        }
        internal void SelectItem(int index, bool notify = true)
        {
            index = Math.Max(0, Math.Min(items.Length - 1, index));
            if (index == selected) return;
            selected = index; AccessibleDescription = items[index]; Invalidate();
            if (notify) SelectionChanged?.Invoke(this, EventArgs.Empty);
        }
        internal void SetItemText(int index, string text)
        { if (index < 0 || index >= items.Length || items[index] == text) return; items[index] = text;
            if (index == selected) AccessibleDescription = text; Invalidate(); }
        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e); if (!Enabled || e.Button != MouseButtons.Left) return;
            Focus(); SelectItem((int)(e.X / Math.Max(1f, (float)Width / items.Length)));
        }
        protected override bool IsInputKey(Keys keyData)
        { return (keyData & Keys.KeyCode) == Keys.Left || (keyData & Keys.KeyCode) == Keys.Right || base.IsInputKey(keyData); }
        protected override void OnKeyDown(KeyEventArgs e)
        {
            if (Enabled && e.Modifiers == Keys.None && (e.KeyCode == Keys.Left || e.KeyCode == Keys.Right))
            { SelectItem(selected + (e.KeyCode == Keys.Right ? 1 : -1)); e.Handled = e.SuppressKeyPress = true; }
            base.OnKeyDown(e);
        }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); Invalidate(); }
        protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); Invalidate(); }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.Clear(Parent == null ? StudioTheme.Panel : Parent.BackColor);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            float scale = StudioTheme.DpiScale(this), inset = 4 * scale;
            StudioNeonVisuals3180.Gradient(g, ClientRectangle, StudioTheme.Background, StudioTheme.Background, 10 * scale);
            float width = Math.Max(1, (Width - inset * 2) / items.Length);
            for (int i = 0; i < items.Length; i++)
            {
                var r = new Rectangle((int)(inset + i * width), (int)inset, (int)width, Math.Max(1, Height - (int)(inset * 2)));
                if (i == selected)
                {
                    StudioNeonVisuals3180.Gradient(g, r, Color.FromArgb(26, 65, 79), Color.FromArgb(33, 38, 72), 8 * scale, 12);
                    StudioNeonVisuals3180.Outline(g, r, 8 * scale, Color.FromArgb(110, StudioTheme.Accent),
                        Color.FromArgb(90, StudioTheme.AccentSecondary), Enabled, scale);
                }
                TextRenderer.DrawText(g, items[i], Font, r, !Enabled ? StudioTheme.Disabled : i == selected ? StudioTheme.Accent : StudioTheme.Muted,
                    TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.EndEllipsis);
            }
            if (Enabled && Focused && ShowFocusCues)
            {
                var focus = new RectangleF(inset + selected * width + scale, inset + scale,
                    Math.Max(1, width - 2 * scale), Math.Max(1, Height - 2 * inset - 2 * scale));
                StudioFocus3181.Draw(g, focus, 7 * scale, scale, StudioTheme.Focus);
            }
        }
    }

    internal sealed class StudioNeonNowPlaying3180 : Control
    {
        private string title = "Композиция не выбрана", source = "Готово к воспроизведению";
        private StudioNavigationActivity3180 activity;
        private double phase;
        internal string DetailText3180 { get { return source; } }
        internal Rectangle DetailBounds3180
        {
            get
            {
                float scale = StudioTheme.DpiScale(this);
                return new Rectangle((int)(39 * scale), (int)(22 * scale),
                    Math.Max(1, Width - (int)(48 * scale)), (int)(18 * scale));
            }
        }
        internal StudioNeonNowPlaying3180()
        { DoubleBuffered = true; AccessibleRole = AccessibleRole.StatusBar; BackColor = StudioTheme.Panel;
            AccessibleName = title + ". " + source; }
        internal void SetState(string name, string detail, StudioNavigationActivity3180 value)
        {
            name = name ?? ""; detail = detail ?? "";
            if (title == name && source == detail && activity == value) return;
            title = name; source = detail; activity = value; AccessibleName = title + ". " + source; Invalidate();
        }
        internal void SetAnimationPhase(double value)
        { if (Math.Abs(phase - value) < .001) return; phase = value; Invalidate(new Rectangle(0, 0, (int)(36 * StudioTheme.DpiScale(this)), Height)); }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e); float s = StudioTheme.DpiScale(this);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            if (activity != StudioNavigationActivity3180.None)
                StudioNeonVisuals3180.Activity(e.Graphics, new RectangleF(0, 6 * s, 28 * s, 28 * s), activity, phase);
            else StudioIcons3150.Draw(e.Graphics, new Rectangle((int)(2 * s), (int)(7 * s), (int)(24 * s), (int)(24 * s)), StudioIcon3150.AudioToNotes, StudioTheme.Muted);
            using (var f = StudioFonts3180.Medium(14 * s))
            using (var sub = StudioFonts3180.Regular(11 * s))
            {
                TextRenderer.DrawText(e.Graphics, title, f, new Rectangle((int)(39 * s), 0, Math.Max(1, Width - (int)(48 * s)), (int)(22 * s)), StudioTheme.Text,
                    TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
                TextRenderer.DrawText(e.Graphics, source, sub, DetailBounds3180,
                    activity == StudioNavigationActivity3180.None ? StudioTheme.Muted : StudioNeonVisuals3180.ActivityColor(activity),
                    TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
            }
        }
    }
}
