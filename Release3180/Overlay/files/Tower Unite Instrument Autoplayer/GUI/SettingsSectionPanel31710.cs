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
                // Removing a stale horizontal bar can change the client height
                // as well as the width. Finish each flow pass with native
                // scrollbar adjustment, then compare the complete geometry.
                for (int pass = 0; pass < 3; pass++)
                {
                    settlePending = false;
                    ConstrainViewportWidths31710();
                    Size beforeClient = ClientSize;
                    Rectangle beforeDisplay = DisplayRectangle;
                    bool beforeHorizontal = HorizontalScroll.Visible, beforeVertical = VerticalScroll.Visible;
                    Rectangle[] beforeCards = CaptureCardBounds31710();
                    base.OnLayout(e);
                    ConstrainViewportWidths31710();
                    // ScrollableControl.OnLayout adjusts scrollbars before its
                    // final flow layout. Consume that newly calculated extent
                    // now, including wrapped card heights, instead of leaving
                    // an old wide/short virtual rectangle until a later event.
                    AdjustFormScrollbars(AutoScroll);
                    bool sameGeometry = ClientSize == beforeClient && DisplayRectangle == beforeDisplay
                        && HorizontalScroll.Visible == beforeHorizontal && VerticalScroll.Visible == beforeVertical
                        && SameCardBounds31710(beforeCards);
                    // Reentrant requests can describe transient changes which
                    // end at the same bounds (for example an AutoSize row).
                    // After at least two complete passes, unchanged geometry
                    // settles those notifications without reposting the work.
                    if (pass > 0 && sameGeometry) { settlePending = false; break; }
                    settlePending = true;
                }
            }
            finally { arranging = false; }
            if (settlePending && IsHandleCreated && !Disposing && !settleQueued)
            {
                settleQueued = true;
                BeginInvoke((MethodInvoker)(() =>
                {
                    try
                    {
                        if (IsDisposed || Disposing || !IsHandleCreated) return;
                        PerformLayout();
                    }
                    // Keep the queued flag throughout this bounded follow-up;
                    // it cannot perpetually repost itself if native layout is
                    // still in a surrounding transaction. A later real layout
                    // request may schedule its own follow-up normally.
                    finally { settleQueued = false; }
                }));
            }
        }

        private Rectangle[] CaptureCardBounds31710()
        {
            var bounds = new Rectangle[Controls.Count];
            for (int index = 0; index < bounds.Length; index++) bounds[index] = Controls[index].Bounds;
            return bounds;
        }

        private bool SameCardBounds31710(Rectangle[] bounds)
        {
            if (bounds.Length != Controls.Count) return false;
            for (int index = 0; index < bounds.Length; index++)
                if (bounds[index] != Controls[index].Bounds) return false;
            return true;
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
