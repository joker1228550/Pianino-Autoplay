using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Target/hook status changes after startup and while the game gains focus.
    // Reserve its rectangle from font metrics, not from each arriving caption.
    internal sealed class StudioTargetStrip3150 : StudioBufferedPanel3163
    {
        private readonly Button[] actions;
        private readonly Label caption;
        private bool arranging;
        private int measuredHeight;
        private bool compact;
        internal bool Compact3150
        {
            get { return compact; }
            set { if (compact == value) return; compact = value; PerformLayout(); }
        }
        internal event EventHandler MeasuredHeightChanged;
        internal StudioTargetStrip3150(Label caption, params Button[] actions)
        {
            this.caption = caption ?? throw new ArgumentNullException(nameof(caption)); this.actions = actions;
            Name = "StudioTargetActions3122"; Dock = DockStyle.Fill; Margin = Padding.Empty;
            foreach (Control control in actions.Cast<Control>().Concat(new[] { caption }))
            {
                control.Dock = DockStyle.None; control.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                control.AutoSize = false; control.Margin = Padding.Empty; control.MinimumSize = Size.Empty;
                Controls.Add(control); control.FontChanged += (s, e) => PerformLayout();
            }
            caption.AutoEllipsis = true; caption.TextAlign = ContentAlignment.MiddleLeft;
        }
        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private bool OwnsLayoutControls3180
        { get { return caption != null && caption.Parent == this && actions != null && actions.All(control => control.Parent == this); } }
        private StudioFlowGeometry3122 Plan(int width, out Rectangle text)
        {
            int content = Math.Max(1, width - Px(8)), gap = Px(8);
            var active = compact ? actions.Take(1) : actions.AsEnumerable();
            var sizes = active.Select(button => new Size(Math.Min(content, button.GetPreferredSize(Size.Empty).Width),
                Math.Max(Px(StudioTheme.ButtonHeight), button.GetPreferredSize(Size.Empty).Height))).ToArray();
            int total = sizes.Sum(size => size.Width) + gap * sizes.Length;
            bool inline = content - total >= Px(120);
            var plan = StudioFlowGeometry3122.Arrange(sizes, content, gap, gap);
            int textHeight = Math.Max(Px(32), caption.Font.Height * 2 + Px(4));
            text = inline ? new Rectangle(total, 0, Math.Max(1, content - total), Math.Max(plan.Height, textHeight))
                : new Rectangle(0, plan.Height + Px(2), content, textHeight);
            text.Offset(Px(4), Px(4));
            return plan;
        }
        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 ? proposedSize.Width : Math.Max(1, ClientSize.Width);
            if (caption == null) return new Size(width, 48);
            if (!OwnsLayoutControls3180) return new Size(width, 0);
            Rectangle text; Plan(width, out text); return new Size(width, text.Bottom + Px(4));
        }
        protected override void OnLayout(LayoutEventArgs e)
        {
            base.OnLayout(e); if (arranging || !OwnsLayoutControls3180) return;
            arranging = true;
            try
            {
                Rectangle text; var plan = Plan(Math.Max(1, ClientSize.Width), out text);
                for (int i = 0; i < actions.Length; i++)
                {
                    bool show = i < plan.Bounds.Length; if (actions[i].Visible != show) actions[i].Visible = show;
                    if (!show) continue;
                    Rectangle bounds = plan.Bounds[i]; bounds.Offset(Px(4), Px(4)); if (actions[i].Bounds != bounds) actions[i].Bounds = bounds;
                }
                if (caption.Bounds != text) caption.Bounds = text;
                int height = text.Bottom + Px(4);
                if (measuredHeight != height) { measuredHeight = height; MeasuredHeightChanged?.Invoke(this, EventArgs.Empty); }
            }
            finally { arranging = false; }
        }
    }
}
