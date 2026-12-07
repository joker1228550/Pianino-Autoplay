using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    public static class DesignTheme
    {
        public static readonly Color Background = Color.FromArgb(17, 24, 32);
        public static readonly Color Panel = Color.FromArgb(24, 34, 45);
        public static readonly Color Elevated = Color.FromArgb(29, 42, 54);
        public static readonly Color Accent = Color.FromArgb(88, 214, 204);
        public static readonly Color Text = Color.FromArgb(232, 239, 245);
        public static readonly Color Muted = Color.FromArgb(161, 176, 191);
        public static readonly Color Border = Color.FromArgb(41, 58, 71);
        public static readonly Color Danger = Color.FromArgb(242, 84, 99);
        public static Font Regular(float px) { return new Font("Segoe UI", px, FontStyle.Regular, GraphicsUnit.Pixel); }
        public static Font Bold(float px) { return new Font("Segoe UI", px, FontStyle.Bold, GraphicsUnit.Pixel); }
        public static Button Button(string text, int width = 120, bool primary = false)
        { return new ReviewButton { Text = text, Width = width, Height = 40, Primary = primary }; }
        public static Label Label(string text, float px = 14, bool muted = false)
        { return new Label { Text = text, Font = Regular(px), ForeColor = muted ? Muted : Text, BackColor = Color.Transparent, AutoSize = true }; }
        public static GraphicsPath Round(RectangleF r, float radius)
        {
            GraphicsPath p = new GraphicsPath(); float d = Math.Max(1, Math.Min(radius * 2, Math.Min(r.Width, r.Height)));
            p.AddArc(r.X, r.Y, d, d, 180, 90); p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90); p.AddArc(r.X, r.Bottom - d, d, d, 90, 90); p.CloseFigure(); return p;
        }
        public static void FillRound(Graphics g, Color color, RectangleF r, float radius = 8)
        { using (var p = Round(r, radius)) using (var b = new SolidBrush(color)) g.FillPath(b, p); }
        public static void TextAt(Graphics g, string text, Font font, Color color, Rectangle bounds, TextFormatFlags flags = TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.EndEllipsis)
        { TextRenderer.DrawText(g, text, font, bounds, color, flags); }
    }

    public sealed class ReviewButton : Button
    {
        public bool Primary { get; set; }
        public bool Destructive { get; set; }
        public string Glyph { get; set; }
        private bool hot;
        public ReviewButton()
        {
            FlatStyle = FlatStyle.Flat; FlatAppearance.BorderSize = 0;
            Font = DesignTheme.Regular(14); Cursor = Cursors.Hand; Height = 40;
            BackColor = DesignTheme.Elevated; ForeColor = DesignTheme.Text;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
        }
        protected override void OnMouseEnter(EventArgs e) { hot = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { hot = false; Invalidate(); base.OnMouseLeave(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias; e.Graphics.Clear(Parent == null ? DesignTheme.Panel : Parent.BackColor);
            Color fill = Primary ? DesignTheme.Accent : Destructive ? Color.FromArgb(53, 35, 44) : DesignTheme.Elevated;
            if (hot && Enabled) fill = ControlPaint.Light(fill, .12f);
            DesignTheme.FillRound(e.Graphics, fill, new RectangleF(.5f, .5f, Width - 1, Height - 1), 8);
            Color ink = !Enabled ? Color.FromArgb(94, 112, 127) : Primary ? DesignTheme.Background : Destructive ? DesignTheme.Danger : DesignTheme.Text;
            Rectangle text = new Rectangle(8, 0, Width - 16, Height);
            if (!string.IsNullOrEmpty(Glyph))
            {
                using (Font icon = new Font("Segoe MDL2 Assets", 15, GraphicsUnit.Pixel))
                    DesignTheme.TextAt(e.Graphics, Glyph, icon, ink, new Rectangle(15, 0, 20, Height), TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
                text = new Rectangle(39, 0, Width - 48, Height);
            }
            DesignTheme.TextAt(e.Graphics, Text, Font, ink, text, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.EndEllipsis);
            if (Focused) { using (var p = DesignTheme.Round(new RectangleF(2, 2, Width - 5, Height - 5), 7)) using (var pen = new Pen(DesignTheme.Accent)) e.Graphics.DrawPath(pen, p); }
        }
    }

    public sealed class SegmentControl : Control
    {
        public string[] Items { get; private set; }
        public int SelectedIndex { get; private set; }
        public event EventHandler SelectionChanged;
        public SegmentControl(params string[] labels)
        {
            Items = labels; Height = 40; Font = DesignTheme.Regular(14); Cursor = Cursors.Hand; TabStop = true;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
        }
        public void SelectItem(int index)
        { index = Math.Max(0, Math.Min(Items.Length - 1, index)); if (index == SelectedIndex) return; SelectedIndex = index; Invalidate(); if (SelectionChanged != null) SelectionChanged(this, EventArgs.Empty); }
        protected override void OnMouseDown(MouseEventArgs e) { base.OnMouseDown(e); Focus(); SelectItem((int)(e.X / Math.Max(1f, (float)Width / Items.Length))); }
        protected override bool IsInputKey(Keys keyData) { return keyData == Keys.Left || keyData == Keys.Right || base.IsInputKey(keyData); }
        protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Right) SelectItem(SelectedIndex + 1); if (e.KeyCode == Keys.Left) SelectItem(SelectedIndex - 1); base.OnKeyDown(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias; e.Graphics.Clear(Parent == null ? DesignTheme.Panel : Parent.BackColor);
            DesignTheme.FillRound(e.Graphics, DesignTheme.Background, ClientRectangle, 8);
            float w = (Width - 6f) / Items.Length;
            for (int i = 0; i < Items.Length; i++)
            {
                Rectangle r = new Rectangle((int)(3 + i * w), 3, (int)w, Height - 6);
                if (i == SelectedIndex) DesignTheme.FillRound(e.Graphics, Color.FromArgb(36, 62, 70), r, 6);
                DesignTheme.TextAt(e.Graphics, Items[i], Font, i == SelectedIndex ? DesignTheme.Accent : DesignTheme.Muted, r, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.EndEllipsis);
            }
        }
    }

    public class SurfacePanel : Panel
    {
        public SurfacePanel() { BackColor = DesignTheme.Panel; DoubleBuffered = true; }
        protected override void OnPaint(PaintEventArgs e)
        { base.OnPaint(e); using (var pen = new Pen(DesignTheme.Border)) e.Graphics.DrawLine(pen, 0, 0, Width, 0); }
    }
}
