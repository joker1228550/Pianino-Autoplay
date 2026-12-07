using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Pianino.DesignReview
{
    public static class DesignTheme
    {
        public static readonly Color Background = Color.FromArgb(8, 13, 25);
        public static readonly Color Panel = Color.FromArgb(17, 26, 45);
        public static readonly Color Elevated = Color.FromArgb(25, 38, 62);
        public static readonly Color Accent = Color.FromArgb(88, 245, 245);
        public static readonly Color AccentSecondary = Color.FromArgb(169, 139, 255);
        public static readonly Color Violet = AccentSecondary;
        public static readonly Color Text = Color.FromArgb(244, 247, 255);
        public static readonly Color Muted = Color.FromArgb(161, 178, 205);
        public static readonly Color Border = Color.FromArgb(47, 65, 92);
        public static readonly Color Danger = Color.FromArgb(255, 91, 126);
        public static readonly Color Warning = Color.FromArgb(255, 208, 119);
        public static readonly Color Success = Color.FromArgb(99, 230, 176);
        public static string UiFontFamilyName { get { return ReviewFonts.RegularFamily; } }
        public static string DisplayFontFamilyName { get { return ReviewFonts.DisplayFamily; } }
        public static bool EmbeddedFontsReady { get { return ReviewFonts.Ready; } }
        public static string FontLoadingReport { get { return ReviewFonts.Report; } }
        public static Font Regular(float px) { return ReviewFonts.Create("Manrope-Regular.ttf", px, FontStyle.Regular); }
        public static Font Medium(float px) { return ReviewFonts.Create("Manrope-SemiBold.ttf", px, FontStyle.Regular); }
        public static Font Bold(float px) { return ReviewFonts.Create("Manrope-Bold.ttf", px, FontStyle.Bold); }
        public static Font Display(float px) { return ReviewFonts.Create("Unbounded-Medium.ttf", px, FontStyle.Regular); }
        public static Button Button(string text, int width = 120, bool primary = false)
        { return new ReviewButton { Text = text, Width = width, Height = 42, Primary = primary, ChevronDirection = text == "‹" ? -1 : text == "›" ? 1 : 0 }; }
        public static Label Label(string text, float px = 15, bool muted = false)
        { return new Label { Text = text, Font = Regular(px), ForeColor = muted ? Muted : Text, BackColor = Color.Transparent, AutoSize = true }; }
        public static GraphicsPath Round(RectangleF r, float radius)
        {
            GraphicsPath p = new GraphicsPath(); float d = Math.Max(1, Math.Min(radius * 2, Math.Min(r.Width, r.Height)));
            p.AddArc(r.X, r.Y, d, d, 180, 90); p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90); p.AddArc(r.X, r.Bottom - d, d, d, 90, 90); p.CloseFigure(); return p;
        }
        public static void FillRound(Graphics g, Color color, RectangleF r, float radius = 8)
        { using (var p = Round(r, radius)) using (var b = new SolidBrush(color)) g.FillPath(b, p); }
        public static Color Mix(Color a, Color b, float t)
        { t = Math.Max(0, Math.Min(1, t)); return Color.FromArgb((int)(a.R+(b.R-a.R)*t),(int)(a.G+(b.G-a.G)*t),(int)(a.B+(b.B-a.B)*t)); }
        public static void FillGradient(Graphics g, RectangleF r, Color top, Color bottom, float radius = 10, float angle = 90)
        { if(r.Width<=0 || r.Height<=0)return; using(var p=Round(r,radius))using(var b=new LinearGradientBrush(r,top,bottom,angle))g.FillPath(b,p); }
        public static void NeonOutline(Graphics g, RectangleF r, float radius, Color left, Color right, bool glow = true)
        {
            if(r.Width<=0 || r.Height<=0)return;
            using(var path=Round(r,radius))
            {
                if(glow)for(int w=7;w>=3;w-=2)using(var pen=new Pen(Color.FromArgb(12,left),w))g.DrawPath(pen,path);
                using(var brush=new LinearGradientBrush(r,left,right,8))using(var pen=new Pen(brush,1.05f))g.DrawPath(pen,path);
            }
        }
        public static void TextAt(Graphics g, string text, Font font, Color color, Rectangle bounds, TextFormatFlags flags = TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.EndEllipsis)
        { TextRenderer.DrawText(g, text, font, bounds, color, flags); }
    }

    public sealed class ReviewButton : Button
    {
        public bool Primary { get; set; }
        public bool Destructive { get; set; }
        public string Glyph { get; set; }
        public int ChevronDirection { get; set; }
        private bool hot, pressed;
        public ReviewButton()
        {
            FlatStyle = FlatStyle.Flat; FlatAppearance.BorderSize = 0;
            Font = DesignTheme.Medium(14); Cursor = Cursors.Hand; Height = 42;
            BackColor = DesignTheme.Elevated; ForeColor = DesignTheme.Text;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer, true);
        }
        protected override void OnMouseEnter(EventArgs e) { hot = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { hot = false; pressed=false; Invalidate(); base.OnMouseLeave(e); }
        protected override void OnMouseDown(MouseEventArgs e) { pressed=e.Button==MouseButtons.Left;Invalidate();base.OnMouseDown(e); }
        protected override void OnMouseUp(MouseEventArgs e) { pressed=false;Invalidate();base.OnMouseUp(e); }
        protected override void OnEnabledChanged(EventArgs e) { Invalidate();base.OnEnabledChanged(e); }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias; e.Graphics.Clear(Parent == null ? DesignTheme.Panel : Parent.BackColor);
            RectangleF r=new RectangleF(3,3,Width-6,Height-6);
            Color a=Primary?Color.FromArgb(91,246,242):Destructive?Color.FromArgb(48,24,44):Color.FromArgb(29,43,68);
            Color b=Primary?Color.FromArgb(92,184,239):Destructive?Color.FromArgb(30,18,34):Color.FromArgb(18,28,48);
            if(!Enabled){a=Color.FromArgb(22,31,49);b=Color.FromArgb(16,24,39);}
            else if(pressed){a=DesignTheme.Mix(a,DesignTheme.Background,.16f);b=DesignTheme.Mix(b,DesignTheme.Background,.12f);}
            else if(hot){a=DesignTheme.Mix(a,Color.White,.09f);b=DesignTheme.Mix(b,DesignTheme.AccentSecondary,.10f);}
            DesignTheme.FillGradient(e.Graphics,r,a,b,10,Primary?8:90);
            Color line=!Enabled?DesignTheme.Border:Destructive?DesignTheme.Danger:Primary||hot||Focused?DesignTheme.Accent:Color.FromArgb(74,108,143);
            Color end=Primary||hot||Focused?DesignTheme.AccentSecondary:Color.FromArgb(57,73,104);
            DesignTheme.NeonOutline(e.Graphics,r,10,line,end,Enabled&&(Primary||hot||Focused));
            using(var shine=new Pen(Color.FromArgb(Primary?65:18,Color.White)))e.Graphics.DrawLine(shine,14,5,Width-14,5);
            Color ink = !Enabled ? Color.FromArgb(101,118,144) : Primary ? Color.FromArgb(5,24,39) : Destructive ? DesignTheme.Danger : DesignTheme.Text;
            Rectangle text = new Rectangle(11, pressed?1:0, Width - 22, Height);
            if (!string.IsNullOrEmpty(Glyph))
            {
                using (Font icon = new Font("Segoe MDL2 Assets", 15, GraphicsUnit.Pixel))
                    DesignTheme.TextAt(e.Graphics, Glyph, icon, ink, new Rectangle(15, 0, 20, Height), TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding);
                text = new Rectangle(39, 0, Width - 48, Height);
            }
            if (ChevronDirection != 0)
            {
                float cx = Width / 2f, cy = Height / 2f + (pressed ? 1 : 0), direction = Math.Sign(ChevronDirection);
                using (var pen = new Pen(ink, 2f) { StartCap = LineCap.Round, EndCap = LineCap.Round, LineJoin = LineJoin.Round })
                    e.Graphics.DrawLines(pen, new[] { new PointF(cx - direction * 3, cy - 5), new PointF(cx + direction * 3, cy), new PointF(cx - direction * 3, cy + 5) });
            }
            else DesignTheme.TextAt(e.Graphics, Text, Font, ink, text, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.EndEllipsis);
            if (Focused&&ShowFocusCues) { using (var p = DesignTheme.Round(new RectangleF(6,6,Width-12,Height-12),7)) using (var pen = new Pen(Primary?DesignTheme.Background:DesignTheme.Accent){DashStyle=DashStyle.Dot}) e.Graphics.DrawPath(pen,p); }
        }
    }

    public sealed class SegmentControl : Control
    {
        public string[] Items { get; private set; }
        public int SelectedIndex { get; private set; }
        public event EventHandler SelectionChanged;
        public SegmentControl(params string[] labels)
        {
            Items = labels; Height = 42; Font = DesignTheme.Medium(13); Cursor = Cursors.Hand; TabStop = true;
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
            DesignTheme.FillRound(e.Graphics, DesignTheme.Background, ClientRectangle, 10);
            float w = (Width - 8f) / Items.Length;
            for (int i = 0; i < Items.Length; i++)
            {
                Rectangle r = new Rectangle((int)(4 + i * w), 4, (int)w, Height - 8);
                if (i == SelectedIndex) {DesignTheme.FillGradient(e.Graphics,r,Color.FromArgb(26,65,79),Color.FromArgb(33,38,72),8,12);DesignTheme.NeonOutline(e.Graphics,r,8,Color.FromArgb(110,DesignTheme.Accent),Color.FromArgb(90,DesignTheme.AccentSecondary),Enabled);}
                DesignTheme.TextAt(e.Graphics, Items[i], Font, i == SelectedIndex ? DesignTheme.Accent : DesignTheme.Muted, r, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPadding | TextFormatFlags.EndEllipsis);
            }
        }
    }

    public class SurfacePanel : Panel
    {
        public SurfacePanel() { BackColor = DesignTheme.Panel; DoubleBuffered = true; SetStyle(ControlStyles.ResizeRedraw,true); }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);if(Width<3||Height<3)return;e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;
            using(var path=DesignTheme.Round(new RectangleF(.6f,.6f,Width-1.3f,Height-1.3f),13))
            using(var gradient=new LinearGradientBrush(ClientRectangle,Color.FromArgb(70,DesignTheme.Accent),Color.FromArgb(58,DesignTheme.AccentSecondary),8))
            using(var pen=new Pen(gradient,1))e.Graphics.DrawPath(pen,path);
            using(var pen=new Pen(Color.FromArgb(24,DesignTheme.Accent),3))e.Graphics.DrawLine(pen,20,1,Math.Max(20,Width*.35f),1);
        }
    }
}
