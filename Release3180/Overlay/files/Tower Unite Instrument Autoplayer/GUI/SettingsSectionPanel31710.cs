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
        private bool arranging, constraining, settlePending, settleQueued;

        // Unlike PerformLayout, this constraint also runs while a parent or
        // native docking transaction has suspended layout notifications.
        internal bool ConstrainViewportWidths31710()
        {
            if (IsDisposed || Disposing) return false;
            if (constraining) { settlePending = true; return false; }
            constraining = true;
            bool changed = false;
            try
            {
                for (int pass = 0; pass < 3; pass++)
                {
                    int beforeWidth = ClientSize.Width;
                    int available = Math.Max(1, beforeWidth - Padding.Horizontal
                        - SystemInformation.VerticalScrollBarWidth - 4);
                    foreach (Control row in Controls)
                    {
                        int width = Math.Max(1, available - row.Margin.Horizontal);
                        var maximum = new Size(width, 0);
                        if (row.MaximumSize != maximum) { row.MaximumSize = maximum; changed = true; }
                        if (row.Width != width) { row.Width = width; changed = true; }
                    }
                    if (ClientSize.Width == beforeWidth) break;
                }
            }
            finally { constraining = false; }
            return changed;
        }

        protected override void OnLayout(LayoutEventArgs e)
        {
            if (IsDisposed || Disposing) return;
            if (arranging) { settlePending = true; return; }
            arranging = true;
            try
            {
                // Removing a stale horizontal bar may change vertical-bar
                // visibility, and therefore ClientSize. Settle those native
                // scrollbar changes without hiding or disabling either bar.
                for (int pass = 0; pass < 3; pass++)
                {
                    settlePending = false;
                    ConstrainViewportWidths31710();
                    int beforeWidth = ClientSize.Width;
                    base.OnLayout(e);
                    bool changed = ConstrainViewportWidths31710();
                    // A plain PerformLayout has no affected child. The native
                    // ScrollableControl then checks its cached flow extent
                    // before FlowLayout recalculates the cards. A second pass
                    // must consume that new extent even when widths did not
                    // change; otherwise a stale horizontal bar survives until
                    // the next posted layout. Nested height changes also need
                    // to settle before this transaction is considered stable.
                    if (pass > 0 && !settlePending && !changed && ClientSize.Width == beforeWidth) break;
                }
            }
            finally { arranging = false; }
            if (settlePending && IsHandleCreated && !Disposing && !settleQueued)
            {
                settleQueued = true;
                BeginInvoke((MethodInvoker)(() =>
                {
                    settleQueued = false;
                    if (IsDisposed || Disposing || !IsHandleCreated) return;
                    ConstrainViewportWidths31710();
                    PerformLayout();
                }));
            }
        }

        protected override void SetBoundsCore(int x, int y, int width, int height, BoundsSpecified specified)
        {
            base.SetBoundsCore(x, y, width, height, specified);
            ConstrainViewportWidths31710();
        }

        protected override void OnClientSizeChanged(EventArgs e)
        {
            base.OnClientSizeChanged(e);
            ConstrainViewportWidths31710();
            PerformLayout();
        }

        protected override void OnVisibleChanged(EventArgs e)
        {
            base.OnVisibleChanged(e);
            if (Visible) { ConstrainViewportWidths31710(); PerformLayout(); }
        }
    }
}
