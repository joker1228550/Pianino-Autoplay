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
        private bool showKeyboard, arranging;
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
            showKeyboard = value; keyboard.Visible = value; PerformLayout();
        }

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private int RowHeight { get { return Math.Max(Px(36), Math.Max(caption.Font.Height, action.Font.Height) + Px(14)); } }
        public override Size GetPreferredSize(Size proposedSize)
        { return new Size(Math.Max(1, proposedSize.Width), RowHeight + Px(8) + (showKeyboard ? Px(84) : 0)); }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging || action == null) return;
            arranging = true;
            try
            {
                base.OnLayout(e);
                int gap = Px(8), inset = Px(4), width = Math.Max(1, ClientSize.Width - inset * 2), height = RowHeight;
                int actionWidth = Math.Min(width, Math.Max(Px(144), action.GetPreferredSize(Size.Empty).Width));
                action.SetBounds(inset, inset, actionWidth, height);
                int next = inset + actionWidth + gap;
                if (extraAction != null)
                {
                    int extraWidth = Math.Min(Math.Max(0, ClientSize.Width - next - inset), Math.Max(Px(68), extraAction.GetPreferredSize(Size.Empty).Width));
                    extraAction.SetBounds(next, inset, extraWidth, height); next += extraWidth + gap;
                }
                int available = Math.Max(0, ClientSize.Width - next - inset);
                int clockWidth = Math.Min(available, Px(144));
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
