using System;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;
using System.Windows.Forms.Layout;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Hidden legacy layout rows may retain references to commands which the
    // Neon shell has adopted. A layout row owns only its current children.
    internal sealed class StudioActionRow3122 : StudioBufferedFlowLayoutPanel3163
    {
        private readonly Control[] items;
        private readonly int[] naturalWidths;
        private bool arranging;
        private int measuredHeight = -1;
        internal Func<Control, bool> IncludesControl { get; set; }
        internal event EventHandler MeasuredHeightChanged3124;
        private sealed class OwnedLayout : LayoutEngine
        { public override bool Layout(object container, LayoutEventArgs args) { return false; } }
        private static readonly LayoutEngine ownedLayout = new OwnedLayout();
        public override LayoutEngine LayoutEngine { get { return ownedLayout; } }

        internal StudioActionRow3122(params Control[] controls)
        {
            items = controls; naturalWidths = controls.Select(c => Math.Max(36, c.Width)).ToArray();
            Dock = DockStyle.Fill; Margin = Padding.Empty; Padding = Padding.Empty;
            AutoSize = false; WrapContents = false; AutoScroll = false;
            for (int index = 0; index < controls.Length; index++)
            {
                Control control = controls[index];
                if (control.Parent != null) control.Parent.Controls.Remove(control);
                control.Anchor = AnchorStyles.Top | AnchorStyles.Left; control.Dock = DockStyle.None;
                control.Margin = Padding.Empty; control.MinimumSize = Size.Empty; control.AutoSize = false;
                control.TabIndex = index;
                Controls.Add(control);
                control.TextChanged += ItemMetricsChanged;
                control.FontChanged += ItemMetricsChanged;
                control.VisibleChanged += ItemMetricsChanged;
            }
        }

        private void ItemMetricsChanged(object sender, EventArgs args)
        {
            var control = sender as Control;
            if (control != null && control.Parent == this && !arranging && !IsDisposed)
                PerformLayout(control, null);
        }

        private int Px(int value) { return Math.Max(1, StudioVisuals312.Scale(value, StudioTheme.DpiScale(this))); }
        private Size ItemSize(int index, int available)
        {
            Control control = items[index]; int width;
            if (control is Button) width = Math.Max(Px(94), control.GetPreferredSize(Size.Empty).Width);
            else if (control is Label || control is CheckBox)
                width = TextRenderer.MeasureText(control.Text ?? "", control.Font, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix).Width + (control is CheckBox ? Px(24) : Px(4));
            else width = Math.Max(Px(36), Px(naturalWidths[index]));
            var combo = control as ComboBox;
            if (combo != null) foreach (object item in combo.Items)
                width = Math.Max(width, TextRenderer.MeasureText(Convert.ToString(item), combo.Font).Width + Px(30));
            width = Math.Min(Math.Max(1, available), Math.Max(1, width));
            int height = control is Button ? Math.Max(Px(StudioTheme.ButtonHeight), control.GetPreferredSize(new Size(width, 0)).Height)
                : combo != null && combo.DropDownStyle != ComboBoxStyle.Simple ? combo.PreferredHeight
                : control is UpDownBase ? ((UpDownBase)control).PreferredHeight
                : control is ComboBox || control is NumericUpDown || control is TextBox ? Math.Max(control.PreferredSize.Height, Px(28))
                : control is Label || control is CheckBox ? Math.Max(Px(28), TextRenderer.MeasureText(control.Text ?? "", control.Font,
                    new Size(Math.Max(1, width - (control is CheckBox ? Px(24) : 0)), int.MaxValue),
                    TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix).Height + Px(6))
                : Math.Max(Px(StudioTheme.ButtonHeight), control.PreferredSize.Height);
            return new Size(width, height);
        }

        private StudioFlowGeometry3122 Measure(int width, out int[] active)
        {
            int content = Math.Max(1, width - Px(8));
            // An adopted command must not be measured or positioned by the old
            // row, even when its font/visibility changes during playback.
            active = Enumerable.Range(0, items.Length)
                .Where(index => items[index].Parent == this && !items[index].IsDisposed
                    && (IncludesControl == null || IncludesControl(items[index]))).ToArray();
            return StudioFlowGeometry3122.Arrange(active.Select(i => ItemSize(i, content)).ToArray(),
                content, Px(8), Px(8));
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = proposedSize.Width > 0 && proposedSize.Width < 100000 ? proposedSize.Width : Math.Max(1, Width);
            int[] active;
            return new Size(width, items == null ? Px(40) : Measure(width, out active).Height + Px(8));
        }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging) return;
            if (items == null) { base.OnLayout(e); return; }
            arranging = true;
            try
            {
                base.OnLayout(e);
                int[] active;
                var plan = Measure(Math.Max(1, ClientSize.Width), out active); int inset = Px(4);
                for (int index = 0; index < active.Length; index++)
                {
                    Control item = items[active[index]];
                    if (item.Parent != this || item.IsDisposed) continue;
                    if (item.AutoSize) item.AutoSize = false;
                    Rectangle bounds = plan.Bounds[index]; bounds.Offset(inset, inset);
                    if (item.Parent == this && !item.IsDisposed && item.Bounds != bounds) item.Bounds = bounds;
                }
                var table = Parent as TableLayoutPanel;
                int row = table == null ? -1 : table.GetRow(this);
                int required = plan.Height + Px(8);
                if (row >= 0 && row < table.RowStyles.Count)
                {
                    RowStyle style = table.RowStyles[row];
                    if (style.SizeType != SizeType.Absolute || Math.Abs(style.Height - required) > .1f)
                    { style.SizeType = SizeType.Absolute; style.Height = required; }
                }
                if (measuredHeight != required)
                { measuredHeight = required; MeasuredHeightChanged3124?.Invoke(this, EventArgs.Empty); }
            }
            finally { arranging = false; }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && items != null)
                foreach (var item in items)
                {
                    item.TextChanged -= ItemMetricsChanged;
                    item.FontChanged -= ItemMetricsChanged;
                    item.VisibleChanged -= ItemMetricsChanged;
                }
            base.Dispose(disposing);
        }
    }
}
