using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    /// <summary>Shares the existing readiness height with pause and manual actions.</summary>
    internal sealed class StudioManualTransportRow31710 : UserControl
    {
        private readonly StudioReadinessPanel3130 readiness;
        private readonly Control[] actions;
        private bool arranging;
        private int measuredHeight = -1;
        internal event EventHandler MeasuredHeightChanged;

        internal StudioManualTransportRow31710(StudioReadinessPanel3130 readiness, Button pause, Button manual, Button hud,
            Func<bool> readyActionVisible)
        {
            this.readiness = readiness; actions = new Control[] { pause, manual, hud };
            Name = "StudioManualTransportRow31710"; Dock = DockStyle.Fill; Margin = Padding.Empty; Padding = Padding.Empty;
            readiness.SharedTransportRow31710 = true; readiness.SharedActionVisible31710 = readyActionVisible;
            foreach (Control control in new Control[] { readiness }.Concat(actions))
            {
                control.Dock = DockStyle.None; control.Anchor = AnchorStyles.Top | AnchorStyles.Left;
                control.AutoSize = false; control.Margin = Padding.Empty; Controls.Add(control);
                control.FontChanged += (sender, args) => PerformLayout();
                control.TextChanged += (sender, args) => PerformLayout();
            }
        }

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private Size[] ActionSizes()
        {
            return actions.Select((control, index) => new Size(
                Math.Max(Px(index == 1 ? 144 : index == 2 ? 68 : 94), control.GetPreferredSize(Size.Empty).Width),
                Math.Max(Px(34), control.Font.Height + Px(14)))).ToArray();
        }
        private int Measure(int width, out Rectangle readyBounds, out Rectangle[] actionBounds)
        {
            int gap = Px(8); Size[] sizes = ActionSizes();
            int actionsWidth = sizes.Sum(size => size.Width) + gap * actions.Length;
            bool inline = width >= actionsWidth + Px(120);
            int readyWidth = inline ? width - actionsWidth : width;
            int readyHeight = readiness.GetPreferredSize(new Size(Math.Max(1, readyWidth), 0)).Height;
            int rowHeight = Math.Max(readyHeight, sizes.Max(size => size.Height));
            readyBounds = new Rectangle(0, 0, Math.Max(1, readyWidth), readyHeight);
            actionBounds = new Rectangle[actions.Length];
            if (inline)
            {
                int left = readyWidth + gap;
                for (int index = 0; index < actions.Length; index++)
                { actionBounds[index] = new Rectangle(left, (rowHeight - sizes[index].Height) / 2, sizes[index].Width, sizes[index].Height); left += sizes[index].Width + gap; }
                return rowHeight;
            }
            var plan = StudioFlowGeometry3122.Arrange(sizes.Select(size => new Size(Math.Min(Math.Max(1, width), size.Width), size.Height)).ToArray(),
                Math.Max(1, width), gap, gap);
            for (int index = 0; index < actions.Length; index++)
            { actionBounds[index] = plan.Bounds[index]; actionBounds[index].Offset(0, readyHeight + gap); }
            return readyHeight + gap + plan.Height;
        }
        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 ? proposedSize.Width : Math.Max(1, Width);
            if (readiness == null) return new Size(width, 34);
            Rectangle ready; Rectangle[] controls;
            return new Size(width, Measure(width, out ready, out controls));
        }
        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging || readiness == null) return;
            arranging = true;
            try
            {
                base.OnLayout(e);
                Rectangle ready; Rectangle[] controls;
                int height = Measure(Math.Max(1, ClientSize.Width), out ready, out controls);
                if (readiness.Bounds != ready) readiness.Bounds = ready;
                for (int index = 0; index < actions.Length; index++)
                    if (actions[index].Bounds != controls[index]) actions[index].Bounds = controls[index];
                if (measuredHeight != height) { measuredHeight = height; MeasuredHeightChanged?.Invoke(this, EventArgs.Empty); }
            }
            finally { arranging = false; }
        }
    }
}
