using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>A fixed manual-action row; the main monitor appears only during a manual session.</summary>
    internal sealed class ManualPianoPanel31710 : UserControl
    {
        private readonly Button action;
        private readonly Control extraAction;
        private readonly Label caption, clock;
        private readonly PianoKeyboardControl keyboard;
        private readonly ManualChordGuide3182 guide;
        private bool guideActive3182;
        private bool showKeyboard, arranging, externalActions31710;
        private int measuredHeight;
        internal event EventHandler MeasuredHeightChanged;

        internal ManualPianoPanel31710(Button action, Label caption, Label clock, PianoKeyboardControl keyboard, Control extraAction = null)
        {
            this.action = action; this.caption = caption; this.clock = clock; this.keyboard = keyboard; this.extraAction = extraAction;
            guide = new ManualChordGuide3182 { Name = "ManualChordGuide3182", Visible = false };
            Dock = DockStyle.Fill; Margin = Padding.Empty; Padding = Padding.Empty; AutoSize = false;
            foreach (Control control in new Control[] { action, caption, clock, keyboard, extraAction, guide })
            {
                if (control == null) continue;
                control.Dock = DockStyle.None; control.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                control.AutoSize = false; control.Margin = Padding.Empty; Controls.Add(control);
                control.FontChanged += (sender, args) => PerformLayout();
            }
            caption.AutoEllipsis = true; caption.TextAlign = ContentAlignment.MiddleLeft;
            clock.AutoEllipsis = true; clock.TextAlign = ContentAlignment.MiddleRight;
            caption.TabStop = clock.TabStop = false;
            StudioTheme.Secondary(caption); StudioTheme.Secondary(clock);
            if (keyboard != null) keyboard.Visible = false;
        }

        internal void ShowKeyboard(bool value)
        {
            value = value && keyboard != null;
            if (showKeyboard == value) return;
            showKeyboard = value; keyboard.Visible = value;
            if (externalActions31710) caption.Visible = clock.Visible = value;
            PerformLayout();
        }

        // Main Studio keeps its actions in the existing readiness row. Only
        // the active physical-key monitor needs a separate lower row.
        internal void UseExternalActions31710()
        {
            externalActions31710 = true; Controls.Remove(action);
            if (extraAction != null) Controls.Remove(extraAction);
            caption.Visible = clock.Visible = showKeyboard; PerformLayout();
        }

        internal void SetGuide3182(string[] remaining, bool paused, bool complete)
        {
            bool active = remaining != null;
            bool changed = guideActive3182 != active;
            guideActive3182 = active;
            guide.Visible = active;
            if (active) changed |= guide.SetState(remaining, paused, complete);
            if (changed) PerformLayout();
        }

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private int RowHeight { get { return Math.Max(Px(36), Math.Max(caption.Font.Height, action.Font.Height) + Px(14)); } }
        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = Math.Max(1, proposedSize.Width > 0 ? proposedSize.Width : ClientSize.Width);
            int guideHeight = guideActive3182 ? guide.GetPreferredSize(new Size(Math.Max(1, width - Px(8)), 0)).Height + Px(8) : 0;
            return new Size(width, externalActions31710 && !showKeyboard && !guideActive3182 ? 0 : RowHeight + Px(8) + guideHeight + (showKeyboard ? Px(84) : 0));
        }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging || action == null || guide == null) return;
            arranging = true;
            try
            {
                base.OnLayout(e);
                int gap = Px(8), inset = Px(4), width = Math.Max(1, ClientSize.Width - inset * 2), height = RowHeight;
                int next = inset;
                if (!externalActions31710)
                {
                    int actionWidth = Math.Min(width, Math.Max(Px(144), action.GetPreferredSize(Size.Empty).Width));
                    action.SetBounds(inset, inset, actionWidth, height);
                    next += actionWidth + gap;
                    if (extraAction != null)
                    {
                        int extraWidth = Math.Min(Math.Max(0, ClientSize.Width - next - inset), Math.Max(Px(68), extraAction.GetPreferredSize(Size.Empty).Width));
                        extraAction.SetBounds(next, inset, extraWidth, height); next += extraWidth + gap;
                    }
                }
                int available = Math.Max(0, ClientSize.Width - next - inset);
                int clockReserve = externalActions31710 ? Math.Max(Px(144), TextRenderer.MeasureText("Пауза · начало через 3", clock.Font,
                    Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Width + Px(8)) : Px(144);
                int clockWidth = Math.Min(available, clockReserve);
                int captionWidth = Math.Max(0, available - clockWidth - gap);
                caption.SetBounds(next, inset, captionWidth, height);
                clock.SetBounds(ClientSize.Width - inset - clockWidth, inset, clockWidth, height);
                int nextY = inset + height + gap;
                if (guideActive3182)
                {
                    int gh = guide.GetPreferredSize(new Size(width, 0)).Height;
                    guide.SetBounds(inset, nextY, width, gh); nextY += gh + gap;
                }
                if (keyboard != null && showKeyboard) keyboard.SetBounds(inset, nextY, width, Px(76));
                int desired = GetPreferredSize(new Size(ClientSize.Width, 0)).Height;
                if (measuredHeight != desired) { measuredHeight = desired; MeasuredHeightChanged?.Invoke(this, EventArgs.Empty); }
            }
            finally { arranging = false; }
        }
    }

    internal sealed class ManualChordGuide3182 : Control
    {
        private string[] keys = new string[0];
        private bool paused, complete;
        internal string[] RemainingLabels3182 { get { return (string[])keys.Clone(); } }
        internal ManualChordGuide3182()
        {
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint |
                ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            TabStop = false; AccessibleRole = AccessibleRole.StaticText;
            BackColor = StudioTheme.Panel; ForeColor = StudioTheme.Text;
        }
        internal bool SetState(string[] next, bool isPaused, bool isComplete)
        {
            if (paused == isPaused && complete == isComplete && keys.SequenceEqual(next)) return false;
            keys = (string[])next.Clone(); paused = isPaused; complete = isComplete;
            AccessibleName = Title;
            AccessibleDescription = Title + ": " + string.Join(", ", keys);
            Invalidate(); return true;
        }
        private string Title { get { return paused ? "ПАУЗА · СЛЕДУЮЩИЕ КЛАВИШИ" : complete ? "ВСЕ НОТЫ СЫГРАНЫ" : "НАЖМИТЕ КЛАВИШИ"; } }
        private int Px(int n) { return Math.Max(1, StudioVisuals312.Scale(n, StudioTheme.DpiScale(this))); }
        private List<Rectangle> Tiles(int width, out int height)
        {
            int padding = Px(10), gap = Px(7), tileHeight = Px(34), y = Px(28);
            int right = Math.Max(padding + 1, width - padding), x = padding;
            var result = new List<Rectangle>();
            using (Font font = StudioFonts3180.Bold(22 * StudioTheme.DpiScale(this)))
                foreach (string key in keys)
                {
                    int tw = Math.Min(Math.Max(1, right - padding), Math.Max(Px(38),
                        TextRenderer.MeasureText(key, font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix).Width + Px(18)));
                    if (x != padding && x + tw > right) { x = padding; y += tileHeight + gap; }
                    result.Add(new Rectangle(x, y, tw, tileHeight)); x += tw + gap;
                }
            height = keys.Length == 0 ? Px(45) : y + tileHeight + padding;
            return result;
        }
        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = Math.Max(1, proposedSize.Width > 0 ? proposedSize.Width : Width), height;
            Tiles(width, out height);
            return new Size(width, height);
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.Clear(StudioTheme.Background);
            if (Width < 4 || Height < 4) return;
            float scale = StudioTheme.DpiScale(this);
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            var bounds = new RectangleF(1, 1, Width - 2, Height - 2);
            StudioNeonVisuals3180.Gradient(e.Graphics, bounds, Color.FromArgb(20, 33, 54), StudioTheme.Panel, 9 * scale, 0);
            StudioNeonVisuals3180.Outline(e.Graphics, bounds, 9 * scale,
                paused ? StudioTheme.AccentSecondary : StudioTheme.Accent, StudioTheme.AccentSecondary, false, scale);
            using (Font labelFont = StudioFonts3180.Bold(13 * scale))
                TextRenderer.DrawText(e.Graphics, Title, labelFont, new Rectangle(Px(10), Px(4), Math.Max(1, Width - Px(20)), Px(20)),
                    paused ? StudioTheme.AccentSecondary : StudioTheme.Accent, TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.VerticalCenter);
            int height;
            var tiles = Tiles(Width, out height);
            using (Font font = StudioFonts3180.Bold(22 * scale))
                for (int i = 0; i < tiles.Count; i++)
                {
                    Rectangle tile = tiles[i];
                    StudioNeonVisuals3180.Gradient(e.Graphics, tile, Color.FromArgb(19, 62, 78), Color.FromArgb(27, 38, 71), 7 * scale, 0);
                    StudioNeonVisuals3180.Outline(e.Graphics, tile, 7 * scale, StudioTheme.Accent, StudioTheme.AccentSecondary, false, scale);
                    TextRenderer.DrawText(e.Graphics, keys[i], font, tile, StudioTheme.Text,
                        TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.EndEllipsis);
                }
        }
    }

    // The preview may scroll on a compact desktop. This second, fixed cue is
    // drawn in the existing player header, without increasing its height or
    // replacing any transport action. The full chord remains in the main guide.
    internal sealed class ManualNextKeys3182 : Control
    {
        private string[] keys = new string[0];
        private bool active, paused;
        internal bool Active3182 { get { return active; } }
        internal string[] RemainingLabels3182 { get { return (string[])keys.Clone(); } }
        internal ManualNextKeys3182()
        {
            Name = "NeonFixedManualCue3182"; TabStop = false;
            AccessibleRole = AccessibleRole.StaticText;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint |
                ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw, true);
            BackColor = StudioTheme.Panel; Visible = false;
        }
        internal bool SetState(string[] remaining, bool isPaused)
        {
            bool nextActive = remaining != null && remaining.Length > 0;
            string[] next = remaining ?? new string[0];
            bool relayout = active != nextActive;
            if (relayout || paused != isPaused || !keys.SequenceEqual(next))
            {
                active = nextActive; paused = isPaused; keys = (string[])next.Clone();
                AccessibleName = (paused ? "Пауза. Осталось нажать: " : "Нажмите: ") + string.Join(", ", keys);
                AccessibleDescription = AccessibleName;
                Invalidate();
            }
            return relayout;
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.Clear(StudioTheme.Panel);
            if (!active || Width < 4 || Height < 4) return;
            float s = StudioTheme.DpiScale(this);
            Func<int, int> px = n => Math.Max(1, (int)Math.Round(n * s));
            using (var title = StudioFonts3180.Bold(11 * s))
                TextRenderer.DrawText(e.Graphics, paused ? "ПАУЗА · ДАЛЕЕ" : "НАЖМИТЕ КЛАВИШИ", title,
                    new Rectangle(0, 0, Width, px(13)), paused ? StudioTheme.AccentSecondary : StudioTheme.Accent,
                    TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
            int y = px(14), h = Math.Max(1, Height - y - px(2)), gap = px(4), x = 0;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            using (Font font = StudioFonts3180.Bold(18 * s))
            {
                int countReserve = TextRenderer.MeasureText("+" + keys.Length, font, Size.Empty,
                    TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width + px(8);
                int shown = 0;
                foreach (string key in keys)
                {
                    int wanted = Math.Max(px(27), TextRenderer.MeasureText(key, font, Size.Empty,
                        TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width + px(10));
                    int room = Width - x;
                    int reserve = shown + 1 < keys.Length ? countReserve + gap : 0;
                    if (shown > 0 && wanted + reserve > room) break;
                    int w = Math.Min(wanted, Math.Max(1, room - reserve));
                    if (shown == 0 && wanted + reserve > room)
                    {
                        // Preserve at least one complete actionable key. The
                        // ordinary layout reserves enough room for Shift+M.
                        w = Math.Min(wanted, room);
                    }
                    if (w <= 1) break;
                    var rect = new Rectangle(x, y, w, h);
                    StudioNeonVisuals3180.Gradient(e.Graphics, rect, Color.FromArgb(19, 62, 78), Color.FromArgb(27, 38, 71), 5 * s, 0);
                    StudioNeonVisuals3180.Outline(e.Graphics, rect, 5 * s, StudioTheme.Accent, StudioTheme.AccentSecondary, false, s);
                    TextRenderer.DrawText(e.Graphics, key, font, rect, StudioTheme.Text,
                        TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine | TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
                    shown++; x += w + gap;
                }
                if (shown < keys.Length && Width - x > px(14))
                    TextRenderer.DrawText(e.Graphics, "+" + (keys.Length - shown), font,
                        new Rectangle(x, y, Width - x, h), StudioTheme.AccentSecondary,
                        TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis);
            }
        }
    }
}
