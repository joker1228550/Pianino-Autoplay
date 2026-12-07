using System;
using System.Drawing;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // A hidden docked section can retain the previous window's client width
    // until it is shown. Card widths belong to this final viewport, not to an
    // earlier form-wide layout pass or the scrollable DisplayRectangle.
    internal sealed class SettingsSectionPanel31710 : StudioBufferedFlowLayoutPanel3163
    {
        private bool arranging;

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (arranging || IsDisposed) return;
            arranging = true;
            try
            {
                // Removing a stale horizontal bar may change vertical-bar
                // visibility, and therefore ClientSize. Settle those native
                // scrollbar changes without hiding or disabling either bar.
                for (int pass = 0; pass < 3; pass++)
                {
                    int beforeWidth = ClientSize.Width;
                    int available = Math.Max(1, beforeWidth - Padding.Horizontal
                        - SystemInformation.VerticalScrollBarWidth - 4);
                    foreach (Control row in Controls)
                    {
                        int width = Math.Max(1, available - row.Margin.Horizontal);
                        var maximum = new Size(width, 0);
                        if (row.MaximumSize != maximum) row.MaximumSize = maximum;
                        if (row.Width != width) row.Width = width;
                        row.PerformLayout();
                    }
                    base.OnLayout(e);
                    if (ClientSize.Width == beforeWidth) break;
                }
            }
            finally { arranging = false; }
        }

        protected override void OnClientSizeChanged(EventArgs e)
        {
            base.OnClientSizeChanged(e);
            PerformLayout();
        }

        protected override void OnVisibleChanged(EventArgs e)
        {
            base.OnVisibleChanged(e);
            if (Visible) PerformLayout();
        }
    }
}
