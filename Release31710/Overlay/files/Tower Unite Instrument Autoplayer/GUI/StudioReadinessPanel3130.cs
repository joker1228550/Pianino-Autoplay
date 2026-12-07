using System;
using System.Drawing;
using System.Windows.Forms;
using System.Windows.Forms.Layout;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Reserved geometry depends on width and font metrics, never on a clock or
    // changing readiness caption. A narrow window puts the action under the text.
    internal sealed class StudioReadinessPanel3130 : StudioBufferedPanel3163
    {
        private readonly Label status;
        private readonly Button action;
        private bool arranging;
        private sealed class OwnedLayout : LayoutEngine
        { public override bool Layout(object container, LayoutEventArgs args) { return false; } }
        private static readonly LayoutEngine ownedLayout = new OwnedLayout();
        // Both child rectangles are assigned below. DefaultLayout must not
        // restore stale anchor rectangles before this owner puts them back on
        // every changing status caption.
        public override LayoutEngine LayoutEngine { get { return ownedLayout; } }
        internal bool Compact3150 { get; set; }
        internal bool SharedTransportRow31710 { get; set; }
        internal Func<bool> SharedActionVisible31710 { get; set; }
        internal StudioReadinessPanel3130(Label status, Button action)
        {
            this.status = status ?? throw new ArgumentNullException(nameof(status));
            this.action = action ?? throw new ArgumentNullException(nameof(action));
            Name = "StudioReadinessPanel3130"; Dock = DockStyle.Fill; Margin = Padding.Empty;
            status.AutoSize = false; status.AutoEllipsis = true; status.Dock = DockStyle.None;
            action.AutoSize = false; action.Dock = DockStyle.None;
            status.Anchor = action.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            status.Margin = action.Margin = Padding.Empty;
            Controls.Add(status); Controls.Add(action);
            status.FontChanged += (s, e) => PerformLayout(); action.FontChanged += (s, e) => PerformLayout();
        }
        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private int ActionWidth()
        { return Math.Max(Px(156), TextRenderer.MeasureText("Настроить клавиши", action.Font).Width + Px(24)); }
        private bool Stacked(int width) { return !SharedTransportRow31710 && width < ActionWidth() + Px(320) + Px(8); }
        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 ? proposedSize.Width : Math.Max(1, ClientSize.Width);
            bool stacked = Stacked(width);
            int textHeight = status.Font.Height * (Compact3150 ? 1 : stacked ? 3 : 2) + Px(6);
            int buttonHeight = Math.Max(Px(34), action.Font.Height + Px(14));
            return new Size(width, stacked ? textHeight + Px(4) + buttonHeight : Math.Max(textHeight, buttonHeight));
        }
        protected override void OnLayout(LayoutEventArgs e)
        {
            base.OnLayout(e);
            if (arranging || status == null || action == null) return;
            arranging = true;
            try
            {
                int width = Math.Max(1, ClientSize.Width), gap = Px(8);
                bool stacked = Stacked(width);
                int buttonHeight = Math.Max(Px(34), action.Font.Height + Px(14));
                int textHeight = status.Font.Height * (Compact3150 ? 1 : stacked ? 3 : 2) + Px(6);
                bool hasAction = !SharedTransportRow31710 || SharedActionVisible31710 == null || SharedActionVisible31710();
                int buttonWidth = hasAction ? Math.Min(width, ActionWidth()) : 0;
                Rectangle textBounds = stacked ? new Rectangle(0, 0, width, textHeight)
                    : new Rectangle(0, 0, Math.Max(1, width - buttonWidth - (hasAction ? gap : 0)), Math.Max(textHeight, buttonHeight));
                Rectangle actionBounds = stacked ? new Rectangle(0, textHeight + Px(4), buttonWidth, buttonHeight)
                    : new Rectangle(width - buttonWidth, Math.Max(0, (textHeight - buttonHeight) / 2), buttonWidth, buttonHeight);
                if (status.Bounds != textBounds) status.Bounds = textBounds;
                if (hasAction && action.Bounds != actionBounds) action.Bounds = actionBounds;
            }
            finally { arranging = false; }
        }
    }
}
