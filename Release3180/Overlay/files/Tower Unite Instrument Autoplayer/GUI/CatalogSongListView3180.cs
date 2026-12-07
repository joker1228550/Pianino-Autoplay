using System;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // The original catalog remains the canonical model and selection owner.
    // Card presentation observes the native data mutations after each UI batch;
    // it never fetches, copies or invents catalog records itself.
    internal sealed class CatalogSongListView : ListView
    {
        internal event EventHandler NearEnd;
        internal event EventHandler ViewPositionChanged;
        internal event EventHandler ItemsChanged3180;
        internal event Action<int> PositionRequested3180;
        private bool itemsNotificationPending3180;
        private ListViewItem cardTopItem3180;
        internal bool CardsActive3180 { get; set; }

        internal ListViewItem VisibleTopItem3180
        {
            get
            {
                if (CardsActive3180) return cardTopItem3180 != null && cardTopItem3180.ListView == this
                    ? cardTopItem3180 : Items.Count > 0 ? Items[0] : null;
                return Items.Count == 0 || !IsHandleCreated ? null : TopItem;
            }
        }

        internal void RestoreTopItem3180(ListViewItem item)
        {
            if (item == null || item.ListView != this) return;
            if (!CardsActive3180) { if (IsHandleCreated) TopItem = item; return; }
            cardTopItem3180 = item;
            PositionRequested3180?.Invoke(item.Index);
        }

        internal void NotifyCardViewport3180(int firstIndex, int lastIndex, bool userInitiated)
        {
            cardTopItem3180 = firstIndex >= 0 && firstIndex < Items.Count ? Items[firstIndex] : null;
            // Keep the existing rule: only actual user scrolling can request
            // an additional page. A resize, data update or paint never crawls.
            if (!userInitiated || !Enabled || Items.Count == 0) return;
            ViewPositionChanged?.Invoke(this, EventArgs.Empty);
            if (lastIndex >= Items.Count - 3) NearEnd?.Invoke(this, EventArgs.Empty);
        }

        internal void SortColumn3180(int column)
        {
            if (column >= 0 && column < Columns.Count) OnColumnClick(new ColumnClickEventArgs(column));
            NotifyItemsChanged3180();
        }

        internal void NotifyItemsChanged3180()
        {
            if (IsDisposed || Disposing || !IsHandleCreated || itemsNotificationPending3180) return;
            itemsNotificationPending3180 = true;
            try
            {
                BeginInvoke((Action)(() =>
                {
                    itemsNotificationPending3180 = false;
                    if (!IsDisposed && !Disposing) ItemsChanged3180?.Invoke(this, EventArgs.Empty);
                }));
            }
            catch (InvalidOperationException) { itemsNotificationPending3180 = false; }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            NotifyItemsChanged3180();
        }

        protected override void OnHandleDestroyed(EventArgs e)
        {
            itemsNotificationPending3180 = false;
            base.OnHandleDestroyed(e);
        }

        internal static bool IsScrollKey(Keys key)
        { return key == Keys.Down || key == Keys.Up || key == Keys.PageDown || key == Keys.PageUp || key == Keys.End || key == Keys.Home; }

        protected override void WndProc(ref Message message)
        {
            int kind = message.Msg;
            base.WndProc(ref message);
            // ANSI/Unicode insert, update, delete, text and sort notifications.
            // Post once: BeginUpdate/EndUpdate can batch managed item changes.
            if (kind == 0x1006 || kind == 0x104C || kind == 0x1007 || kind == 0x104D
                || kind == 0x1008 || kind == 0x1009 || kind == 0x102E || kind == 0x1074
                || kind == 0x1030 || kind == 0x1051 || kind == 0x102F)
                NotifyItemsChanged3180();
            if (CardsActive3180) return;
            // Original table behavior remains available to older automation.
            if (kind != 0x0115 && kind != 0x020A && (kind != 0x0101 || !IsScrollKey((Keys)message.WParam.ToInt32()))) return;
            if (!Enabled || View != View.Details || Items.Count == 0 || !IsHandleCreated) return;
            ViewPositionChanged?.Invoke(this, EventArgs.Empty);
            try
            {
                ListViewItem top = TopItem;
                if (top == null) return;
                int rowHeight = Math.Max(1, top.Bounds.Height);
                int visible = Math.Max(1, ClientSize.Height / rowHeight - 1);
                if (top.Index + visible >= Items.Count - 3) NearEnd?.Invoke(this, EventArgs.Empty);
            }
            catch (InvalidOperationException) { }
        }
    }
}
