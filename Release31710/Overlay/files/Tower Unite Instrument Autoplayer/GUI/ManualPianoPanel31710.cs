using System;
using System.Drawing;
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
        private bool showKeyboard, arranging, externalActions31710;
        private int measuredHeight;
        internal event EventHandler MeasuredHeightChanged;

        internal ManualPianoPanel31710(Button action, Label caption, Label clock, PianoKeyboardControl keyboard, Control extraAction = null)
        {
            this.action = action; this.caption = caption; this.clock = clock; this.keyboard = keyboard; this.extraAction = extraAction;
            Dock = DockStyle.Fill; Margin = Padding.Empty; Padding = Padding.Empty; AutoSize = false;
            foreach (Control control in new Control[] { action, caption, clock, keyboard, extraAction })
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

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private int RowHeight { get { return Math.Max(Px(36), Math.Max(caption.Font.Height, action.Font.Height) + Px(14)); } }
        public override Size GetPreferredSize(Size proposedSize)
        { return new Size(Math.Max(1, proposedSize.Width), externalActions31710 && !showKeyboard ? 0 : RowHeight + Px(8) + (showKeyboard ? Px(84) : 0)); }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging || action == null) return;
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
                if (keyboard != null && showKeyboard) keyboard.SetBounds(inset, inset + height + gap, width, Px(76));
                int desired = GetPreferredSize(new Size(ClientSize.Width, 0)).Height;
                if (measuredHeight != desired) { measuredHeight = desired; MeasuredHeightChanged?.Invoke(this, EventArgs.Empty); }
            }
            finally { arranging = false; }
        }
    }
}
