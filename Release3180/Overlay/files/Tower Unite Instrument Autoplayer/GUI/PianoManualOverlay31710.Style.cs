using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;
namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    internal static class PianoManualOverlayStyle3180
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
        public static Font Regular(float px) { return StudioFonts3180.Regular(px); }
        public static Font Medium(float px) { return StudioFonts3180.Medium(px); }
        public static Font Bold(float px) { return StudioFonts3180.Bold(px); }
        public static Font Display(float px) { return StudioFonts3180.Display(px); }
        public static Button Button(string text, int width = 120, bool primary = false)
        {
            var button = new StudioButton { Text = text, Width = width, Height = 42 };
            if (primary) StudioTheme.Primary(button);
            button.Font = Medium(14);
            return button;
        }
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

    internal class PianoManualOverlaySurface3180 : Panel
    {
        public PianoManualOverlaySurface3180() { BackColor = PianoManualOverlayStyle3180.Panel; DoubleBuffered = true; SetStyle(ControlStyles.ResizeRedraw,true); }
        protected override void OnPaint(PaintEventArgs e)
        {
            base.OnPaint(e);if(Width<3||Height<3)return;e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;
            using(var path=PianoManualOverlayStyle3180.Round(new RectangleF(.6f,.6f,Width-1.3f,Height-1.3f),13))
            using(var gradient=new LinearGradientBrush(ClientRectangle,Color.FromArgb(70,PianoManualOverlayStyle3180.Accent),Color.FromArgb(58,PianoManualOverlayStyle3180.AccentSecondary),8))
            using(var pen=new Pen(gradient,1))e.Graphics.DrawPath(pen,path);
            using(var pen=new Pen(Color.FromArgb(24,PianoManualOverlayStyle3180.Accent),3))e.Graphics.DrawLine(pen,20,1,Math.Max(20,Width*.35f),1);
        }
    }
}
