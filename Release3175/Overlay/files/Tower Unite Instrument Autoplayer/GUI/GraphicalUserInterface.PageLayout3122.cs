using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly List<Action> boundedPageLayouts3122 = new List<Action>();
        private readonly Dictionary<TabPage, StudioLayoutPass3124> boundedPageStates3124 = new Dictionary<TabPage, StudioLayoutPass3124>();

        // The page owns width; content owns its measured minimum height. This
        // keeps controls reachable with vertical scrolling at larger text/DPI.
        private void RegisterBoundedPage3122(TabPage page, TableLayoutPanel root, Func<float, int> minimumHeight,
            params Control[] measuredText)
        {
            Action<string> trace = page == songRecognitionPage3170 ? SongRecognitionPageTrace3170 : null;
            var state = new StudioLayoutPass3124(); boundedPageStates3124.Add(page, state);
            bool studioViewport = page == MainTabPage;
            // Studio keeps its primary actions in the window. Its central
            // workspace owns scrolling; a long editor/guide must not push the
            // game and preview transport below the bottom of the page.
            trace?.Invoke("bounded_before_scroll_contract");
            page.AutoScroll = !studioViewport; root.AutoSize = false; root.MinimumSize = Size.Empty; root.Dock = DockStyle.Top;
            trace?.Invoke("bounded_after_scroll_contract");
            Func<StudioLayoutInputs3124> inputs = () => new StudioLayoutInputs3124(page.ClientSize.Width, page.ClientSize.Height,
                page.Padding.Horizontal, page.Padding.Vertical, (int)Math.Round(StudioDpiScale39 * 1000), root.Font.Height,
                StudioTheme.Compact, root.RowStyles.Cast<RowStyle>().Select(row => row.SizeType == SizeType.Absolute
                    ? (int)Math.Ceiling(row.Height) : -1).ToArray());
            bool rowLayoutQueued = false;
            Action finishActionRows = () =>
            {
                if (rowLayoutQueued || root.IsDisposed || !root.IsHandleCreated || !root.Visible
                    || !HasPendingActionRows3122(root)) return;
                rowLayoutQueued = true;
                root.BeginInvoke((MethodInvoker)(() =>
                {
                    try
                    {
                        // A child's wrap can update RowStyles while the native
                        // table is already assigning its old row heights. Its
                        // nested PerformLayout is then deferred. Finish once
                        // after that transaction, before the next user action.
                        // Settled status/clock refreshes never schedule a pass.
                        if (!root.IsDisposed && root.Parent == page && root.Visible
                            && HasPendingActionRows3122(root))
                            root.PerformLayout(root, "RowStyles");
                    }
                    finally { rowLayoutQueued = false; }
                }));
            };
            Action arrange = () =>
            {
                if (root.IsDisposed || root.Parent != page) return;
                trace?.Invoke("bounded_request page=" + page.ClientSize + " root=" + root.ClientSize);
                if (!state.TryBegin(inputs())) { trace?.Invoke("bounded_skip"); return; }
                try
                {
                    for (int pass = 0; pass < 3; pass++)
                    {
                        int width = Math.Max(1, page.ClientSize.Width - page.Padding.Horizontal);
                        trace?.Invoke("bounded_pass=" + pass + " width=" + width + " before_width");
                        // WinForms applies both MaximumSize dimensions to current bounds.
                        // Keep the measured height while changing width; zero briefly collapses
                        // the table and forces its children through a second full layout.
                        var maximum = new Size(width, Math.Max(1, root.Height));
                        if (root.MaximumSize != maximum) root.MaximumSize = maximum;
                        trace?.Invoke("bounded_after_maximum_width");
                        if (root.Width != width) root.Width = width;
                        trace?.Invoke("bounded_before_root_layout");
                        root.PerformLayout();
                        trace?.Invoke("bounded_after_root_layout");
                        foreach (var row in DescendantActionRows3122(root))
                        {
                            trace?.Invoke("bounded_before_action_row=" + root.GetRow(row) + " bounds=" + row.Bounds);
                            row.PerformLayout();
                            trace?.Invoke("bounded_after_action_row=" + root.GetRow(row) + " bounds=" + row.Bounds);
                        }
                        trace?.Invoke("bounded_before_minimum");
                        int minimum = Math.Max(1, minimumHeight(StudioDpiScale39));
                        trace?.Invoke("bounded_after_minimum=" + minimum);
                        int available = Math.Max(1, page.ClientSize.Height - page.Padding.Vertical);
                        int height = studioViewport ? available : Math.Max(available, minimum);
                        var finalMaximum = new Size(width, height);
                        if (root.MaximumSize != finalMaximum) root.MaximumSize = finalMaximum;
                        if (root.Height != height) root.Height = height;
                        trace?.Invoke("bounded_after_root_height=" + height);
                        var scroll = studioViewport ? Size.Empty : new Size(0, minimum + page.Padding.Vertical);
                        if (page.AutoScrollMinSize != scroll) page.AutoScrollMinSize = scroll;
                        trace?.Invoke("bounded_after_scroll_minimum=" + scroll + " client=" + page.ClientSize);
                        if (width == Math.Max(1, page.ClientSize.Width - page.Padding.Horizontal)) break;
                    }
                    state.Complete(inputs());
                    finishActionRows();
                    trace?.Invoke("bounded_complete");
                }
                catch { state.Abort(); throw; }
            };
            Action invalidate = () => { state.Invalidate(); arrange(); };
            boundedPageLayouts3122.Add(invalidate);
            root.SizeChanged += (s, e) => arrange();
            root.Layout += (s, e) => { arrange(); finishActionRows(); };
            page.SizeChanged += (s, e) => arrange();
            page.PaddingChanged += (s, e) => arrange();
            page.VisibleChanged += (s, e) => arrange();
            root.FontChanged += (s, e) => invalidate();
            foreach (var row in DescendantActionRows3122(root)) row.MeasuredHeightChanged3124 += (s, e) => invalidate();
            // Only explicitly measured prose can change the page minimum. Live
            // position/status labels already own a reserved rectangle and must
            // not rebuild the entire Studio/splitter on each clock update.
            foreach (Control child in measuredText)
            { child.TextChanged += (s, e) => invalidate(); child.FontChanged += (s, e) => invalidate(); }
            trace?.Invoke("bounded_before_initial_arrange");
            arrange();
            trace?.Invoke("bounded_after_initial_arrange");
        }

        private static bool HasPendingActionRows3122(TableLayoutPanel root)
        {
            int[] heights = root.GetRowHeights();
            foreach (var actions in root.Controls.OfType<StudioActionRow3122>())
            {
                int row = root.GetRow(actions);
                if (!actions.Visible || row < 0 || row >= heights.Length || row >= root.RowStyles.Count
                    || root.GetRowSpan(actions) != 1) continue;
                RowStyle style = root.RowStyles[row];
                if (style.SizeType == SizeType.Absolute && Math.Abs(heights[row] - style.Height) > 1f) return true;
            }
            return false;
        }

        private static IEnumerable<StudioActionRow3122> DescendantActionRows3122(Control parent)
        {
            foreach (Control child in parent.Controls)
            {
                var row = child as StudioActionRow3122;
                if (row != null) yield return row;
                foreach (var nested in DescendantActionRows3122(child)) yield return nested;
            }
        }

        private void RefreshBoundedPages3122()
        { foreach (Action arrange in boundedPageLayouts3122) arrange(); }

        private static int FixedRows3122(TableLayoutPanel table)
        { return (int)Math.Ceiling(table.RowStyles.Cast<RowStyle>().Where(r => r.SizeType == SizeType.Absolute).Sum(r => r.Height)); }
    }
}
