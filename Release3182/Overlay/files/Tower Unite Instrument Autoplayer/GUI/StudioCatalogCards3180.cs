using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Linq;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Presentation adapter over the real OnlineSequencer list. Selection stays
    // in its native model, so all existing import, metadata and queue handlers
    // keep receiving the same ListViewItem/OnlineSequencerCatalogItem objects.
    internal sealed class StudioCatalogCards3180 : Control
    {
        private readonly CatalogSongListView source;
        private readonly ToolTip tips = new ToolTip { InitialDelay = 450, ReshowDelay = 100, AutoPopDelay = 12000 };
        private ListViewItem[] rows = new ListViewItem[0];
        private int scrollOffset, hovered = -1, pressedPlay = -1, selectionAnchor = -1;
        private int dragStartY, dragStartOffset;
        private int reportedColumns3180, reportedSpan3180;
        private bool draggingScroll, selectionBatch, disposed;
        private int activitySongId;
        private StudioNavigationActivity3180 activity;
        private double animationPhase;
        private float fontScale;
        private Font titleFont, detailFont;
        internal event EventHandler PreviewRequested3180;
        internal event EventHandler OpenRequested3180;
        internal Func<bool> PreviewAllowed3180 { get; set; }
        internal int ScrollOffset3180 { get { return scrollOffset; } }
        internal int ItemCount3180 { get { return rows.Length; } }
        internal int ActivitySongId3180 { get { return activitySongId; } }
        internal int[] SelectedIds3180
        { get { return rows.Where(row => row.Selected).Select(row => ((OnlineSequencerCatalogItem)row.Tag).Id).ToArray(); } }
        internal int ItemId3180(int index)
        { return index >= 0 && index < rows.Length ? ((OnlineSequencerCatalogItem)rows[index].Tag).Id : 0; }

        internal StudioCatalogCards3180(CatalogSongListView source)
        {
            this.source = source ?? throw new ArgumentNullException(nameof(source));
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint
                | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.Selectable, true);
            BackColor = StudioTheme.Panel; Cursor = Cursors.Hand; TabStop = true;
            AccessibleName = "Композиции каталога MIDI";
            AccessibleDescription = "Выберите карточку. Слушать — круглая кнопка или пробел. Открыть в студии — двойной щелчок или Enter. Ctrl и Shift выбирают несколько композиций.";
            AccessibleRole = AccessibleRole.List;
            source.ItemsChanged3180 += SourceItemsChanged;
            source.SelectedIndexChanged += SourceSelectionChanged;
            source.ItemSelectionChanged += SourceItemSelectionChanged;
            source.EnabledChanged += SourceEnabledChanged;
            source.PositionRequested3180 += RestorePosition;
            source.Disposed += SourceDisposed;
            Enabled = source.Enabled;
            RefreshItems3180();
        }

        private float Scale3180 { get { return StudioTheme.DpiScale(this); } }
        private int S(int value) { return StudioVisuals312.Scale(value, Scale3180); }
        private int Columns3180 { get { return Width >= S(950) ? 3 : Width >= S(540) ? 2 : 1; } }
        private int CardHeight3180
        { get { return Height < S(240) ? S(88) : Math.Max(S(116), Math.Min(S(156), (Height - S(14)) / 2)); } }
        private int ContentHeight3180
        { get { return rows.Length == 0 ? 0 : ((rows.Length + Columns3180 - 1) / Columns3180) * (CardHeight3180 + S(14)) - S(14); } }
        private int MaximumScroll3180 { get { return Math.Max(0, ContentHeight3180 - ClientSize.Height); } }
        private Rectangle ScrollTrack3180
        { get { return new Rectangle(Math.Max(0, Width - S(12)), S(4), S(10), Math.Max(1, Height - S(8))); } }
        private Rectangle ScrollThumb3180
        {
            get
            {
                Rectangle track = ScrollTrack3180;
                int height = Math.Min(track.Height, Math.Max(S(28), (int)((long)track.Height * Math.Max(1, Height) / Math.Max(1, ContentHeight3180))));
                int top = track.Top + (MaximumScroll3180 == 0 ? 0
                    : (int)((long)(track.Height - height) * scrollOffset / MaximumScroll3180));
                return new Rectangle(track.X + S(2), top, Math.Max(1, S(6)), height);
            }
        }

        private Rectangle ContentCard3180(int index)
        {
            int columns = Columns3180, gap = S(14);
            int width = Math.Max(1, (ClientSize.Width - (MaximumScroll3180 > 0 ? S(20) : 0) - (columns - 1) * gap) / columns);
            return new Rectangle(index % columns * (width + gap), index / columns * (CardHeight3180 + gap), width, CardHeight3180);
        }

        internal Rectangle GetCardBounds3180(int index)
        {
            if (index < 0 || index >= rows.Length) return Rectangle.Empty;
            Rectangle bounds = ContentCard3180(index); bounds.Offset(0, -scrollOffset); return bounds;
        }

        internal Rectangle GetPlayBounds3180(int index)
        {
            Rectangle card = GetCardBounds3180(index);
            return card.IsEmpty ? Rectangle.Empty : new Rectangle(card.Right - S(46), card.Bottom - S(41), S(33), S(33));
        }


        // Keep the numbers on the card, not in a tooltip alone. Only explicit
        // source download statistics are displayed as downloads.
        internal string[] MetricTexts3182(int index)
        {
            if (index < 0 || index >= rows.Length) return new string[0];
            var song = (OnlineSequencerCatalogItem)rows[index].Tag;
            return new[] { "Нот: " + (song.HasNotes ? song.Notes.ToString("N0") : "—"),
                "Скач.: " + (song.HasDownloads ? song.Downloads.ToString("N0") : "—") };
        }

        internal Rectangle[] GetMetricBounds3182(int index)
        {
            Rectangle card = GetCardBounds3180(index);
            if (card.IsEmpty) return new Rectangle[0];
            Rectangle play = GetPlayBounds3180(index);
            int left = card.Left + S(16), right = play.Left - S(5), gap = S(6);
            int room = Math.Max(2, right - left - gap);
            int width = Math.Max(1, room / 2);
            int y = card.Bottom - S(35), height = S(25);
            return new[] { new Rectangle(left, y, width, height),
                new Rectangle(left + width + gap, y, Math.Max(1, room - width), height) };
        }

        internal string[] MetricDisplayTexts3182(int index)
        {
            var values = MetricTexts3182(index);
            if (values.Length != 2) return values;
            EnsureFonts3180();
            var song = (OnlineSequencerCatalogItem)rows[index].Tag;
            var bounds = GetMetricBounds3182(index);
            values[0] = FitCount3182("Нот: ", song.HasNotes, song.Notes, bounds[0]);
            values[1] = FitCount3182("Скач.: ", song.HasDownloads, song.Downloads, bounds[1]);
            return values;
        }

        private string FitCount3182(string label, bool present, int count, Rectangle bounds)
        {
            int room = Math.Max(1, bounds.Width - S(12));
            string full = label + (present ? count.ToString("N0") : "—");
            bool Fits(string value)
            { return TextRenderer.MeasureText(value, detailFont, Size.Empty,
                TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine).Width <= room; }
            if (Fits(full) || !present) return full;
            string ungrouped = label + count.ToString();
            if (Fits(ungrouped)) return ungrouped;
            // Abbreviate only if the physical card cannot fit the exact count.
            // AccessibleName/tooltip retain the full integer in all profiles.
            string suffix = count >= 1000000000 ? "млрд" : count >= 1000000 ? "млн" : "тыс";
            double divisor = count >= 1000000000 ? 1000000000.0 : count >= 1000000 ? 1000000.0 : 1000.0;
            if (count < 1000) return ungrouped;
            string compact = label + (count / divisor).ToString("0.#") + suffix;
            if (Fits(compact)) return compact;
            return label + (count / divisor).ToString("0") + suffix;
        }

        private void DrawMetrics3182(Graphics graphics, int index, Color ink)
        {
            var texts = MetricDisplayTexts3182(index);
            var boxes = GetMetricBounds3182(index);
            for (int metric = 0; metric < boxes.Length; metric++)
            {
                Rectangle box = boxes[metric];
                if (box.Width < 4 || box.Height < 4) continue;
                Color color = metric == 0 ? StudioTheme.Accent : StudioTheme.AccentSecondary;
                bool known = metric == 0 ? ((OnlineSequencerCatalogItem)rows[index].Tag).HasNotes
                    : ((OnlineSequencerCatalogItem)rows[index].Tag).HasDownloads;
                StudioNeonVisuals3180.Gradient(graphics, box,
                    Color.FromArgb(19, 38, 57), Color.FromArgb(26, 30, 52), 7 * Scale3180, 0);
                StudioNeonVisuals3180.Outline(graphics, box, 7 * Scale3180,
                    Color.FromArgb(known ? 116 : 50, color), Color.FromArgb(65, color), false, Scale3180);
                Text3180(graphics, texts[metric], detailFont, Enabled && known ? color : StudioTheme.Muted,
                    Rectangle.Inflate(box, -S(6), -S(1)));
            }
        }

        private Rectangle ActivityBounds3180(int index)
        {
            Rectangle card = GetCardBounds3180(index);
            return card.IsEmpty ? Rectangle.Empty : new Rectangle(card.X + S(14), card.Y + S(13), S(36), S(36));
        }

        private void SourceItemsChanged(object sender, EventArgs e) { RefreshItems3180(); }
        private void SourceSelectionChanged(object sender, EventArgs e)
        {
            if (selectionBatch) return;
            Invalidate();
            if (IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.Selection, -1);
        }
        private void SourceItemSelectionChanged(object sender, ListViewItemSelectionChangedEventArgs e)
        {
            if (selectionBatch) return;
            int index = Array.IndexOf(rows, e.Item);
            if (index >= 0) Invalidate(GetCardBounds3180(index));
        }
        private void SourceEnabledChanged(object sender, EventArgs e) { Enabled = source.Enabled; }
        private void SourceDisposed(object sender, EventArgs e) { rows = new ListViewItem[0]; Enabled = false; Invalidate(); }

        internal void RefreshItems3180()
        {
            if (disposed || source.IsDisposed) return;
            ListViewItem top = source.VisibleTopItem3180;
            int previousTop = scrollOffset / Math.Max(1, CardHeight3180 + S(14));
            int inset = scrollOffset - previousTop * (CardHeight3180 + S(14));
            ListViewItem[] next = source.Items.Cast<ListViewItem>().Where(row => row.Tag is OnlineSequencerCatalogItem).ToArray();
            bool changed = next.Length != rows.Length || !next.SequenceEqual(rows);
            rows = next;
            if (changed)
            {
                int index = top == null ? -1 : Array.IndexOf(rows, top);
                scrollOffset = index < 0 ? 0 : index / Columns3180 * (CardHeight3180 + S(14)) + inset;
                hovered = pressedPlay = -1;
                tips.SetToolTip(this, "");
            }
            ScrollTo3180(scrollOffset, false);
            ReportViewport3180(false);
            Invalidate();
            if (changed && IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.Reorder, -1);
        }

        internal void SetActivity3180(int songId, StudioNavigationActivity3180 status, double phase)
        {
            if (double.IsNaN(phase) || double.IsInfinity(phase)) phase = 0;
            phase -= Math.Floor(phase);
            bool changed = activitySongId != songId || activity != status;
            int oldIndex = IndexForId3180(activitySongId);
            bool phaseChanged = animationPhase != phase;
            activitySongId = songId; activity = status; animationPhase = phase;
            int index = IndexForId3180(songId);
            if (changed)
            {
                if (oldIndex >= 0) Invalidate(GetCardBounds3180(oldIndex));
                if (index >= 0) Invalidate(GetCardBounds3180(index));
                if (IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.StateChange, index + 1);
            }
            else if (phaseChanged && index >= 0 && (status == StudioNavigationActivity3180.Playing || status == StudioNavigationActivity3180.Analyzing))
                Invalidate(ActivityBounds3180(index));
        }

        private int IndexForId3180(int id)
        { return id <= 0 ? -1 : Array.FindIndex(rows, row => ((OnlineSequencerCatalogItem)row.Tag).Id == id); }
        private bool Active3180(int index)
        { return index >= 0 && index < rows.Length && ItemId3180(index) == activitySongId && activity != StudioNavigationActivity3180.None; }
        private string Status3180(int index)
        {
            if (!Active3180(index)) return "";
            switch (activity)
            {
                case StudioNavigationActivity3180.Playing: return "Играет";
                case StudioNavigationActivity3180.Paused: return "Пауза";
                case StudioNavigationActivity3180.Waiting: return "Ждём ноты";
                case StudioNavigationActivity3180.Analyzing: return "Подготовка…";
                case StudioNavigationActivity3180.Error: return "Ошибка воспроизведения";
                default: return "";
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            // A hidden ListView still needs a native handle for its existing
            // SelectedItems/metadata handlers. This is after form construction.
            if (!source.IsDisposed && !source.IsHandleCreated) { IntPtr handle = source.Handle; }
            RefreshItems3180();
        }
        protected override void OnResize(EventArgs e)
        {
            // Keep the real composition anchor when card height or column
            // count changes. Retaining raw pixels would silently jump songs
            // after a hidden-tab resize or a text-scale transition.
            ListViewItem top = source == null || source.IsDisposed ? null : source.VisibleTopItem3180;
            int oldSpan = reportedSpan3180, oldColumns = reportedColumns3180;
            int inset = oldSpan > 0 ? scrollOffset % oldSpan : 0;
            base.OnResize(e);
            int span = CardHeight3180 + S(14), columns = Columns3180;
            int index = top == null || rows == null ? -1 : Array.IndexOf(rows, top);
            if (index >= 0 && oldSpan > 0 && (oldSpan != span || oldColumns != columns))
                scrollOffset = index / columns * span + Math.Min(span - 1, (int)Math.Round((double)inset * span / oldSpan));
            ScrollTo3180(scrollOffset, false); Invalidate();
        }
        protected override void OnFontChanged(EventArgs e)
        { base.OnFontChanged(e); fontScale = 0; Invalidate(); }
        protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); Invalidate(); }
        protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); Invalidate(); }

        private void RestorePosition(int index)
        {
            RefreshItems3180();
            if (index < 0 || index >= rows.Length) return;
            ScrollTo3180(index / Columns3180 * (CardHeight3180 + S(14)), false);
        }
        private void ScrollTo3180(int value, bool userInitiated)
        {
            int next = Math.Max(0, Math.Min(MaximumScroll3180, value));
            if (next != scrollOffset)
            {
                scrollOffset = next; hovered = -1; tips.SetToolTip(this, ""); Invalidate();
            }
            ReportViewport3180(userInitiated);
        }
        private void ReportViewport3180(bool userInitiated)
        {
            reportedColumns3180 = Columns3180;
            reportedSpan3180 = Math.Max(1, CardHeight3180 + S(14));
            if (source == null || source.IsDisposed || rows.Length == 0) return;
            int span = Math.Max(1, CardHeight3180 + S(14));
            int first = Math.Min(rows.Length - 1, scrollOffset / span * Columns3180);
            int last = Math.Min(rows.Length - 1, (scrollOffset + Math.Max(1, Height) - 1) / span * Columns3180 + Columns3180 - 1);
            source.NotifyCardViewport3180(rows[first].Index, rows[last].Index, userInitiated);
        }
        private void EnsureVisible3180(int index, bool userInitiated)
        {
            Rectangle card = ContentCard3180(index);
            int next = scrollOffset;
            if (card.Top < next) next = card.Top;
            else if (card.Bottom > next + Height) next = card.Bottom - Height;
            ScrollTo3180(next, userInitiated);
        }
        private int Hit3180(Point point)
        {
            if (!ClientRectangle.Contains(point) || MaximumScroll3180 > 0 && point.X >= Width - S(18)) return -1;
            int row = (point.Y + scrollOffset) / Math.Max(1, CardHeight3180 + S(14));
            int first = row * Columns3180;
            for (int i = first; i < Math.Min(rows.Length, first + Columns3180); i++)
                if (GetCardBounds3180(i).Contains(point)) return i;
            return -1;
        }
        private int FocusedIndex3180
        {
            get
            {
                int index = source.FocusedItem == null ? -1 : Array.IndexOf(rows, source.FocusedItem);
                if (index < 0) index = Array.FindIndex(rows, row => row.Selected);
                return index < 0 && rows.Length > 0 ? 0 : index;
            }
        }
        private void Select3180(int index, bool extend, bool toggle, bool preserveSelected = false)
        {
            if (index < 0 || index >= rows.Length || source.IsDisposed || !Enabled) return;
            if (!source.MultiSelect) { extend = toggle = false; }
            int anchor = selectionAnchor >= 0 && selectionAnchor < rows.Length ? selectionAnchor : Math.Max(0, FocusedIndex3180);
            selectionBatch = true;
            source.BeginUpdate();
            try
            {
                if (extend)
                {
                    int first = Math.Min(anchor, index), last = Math.Max(anchor, index);
                    for (int i = 0; i < rows.Length; i++) rows[i].Selected = i >= first && i <= last;
                }
                else if (toggle) rows[index].Selected = !rows[index].Selected;
                else if (!preserveSelected || !rows[index].Selected)
                {
                    foreach (ListViewItem row in rows) if (!ReferenceEquals(row, rows[index]) && row.Selected) row.Selected = false;
                    rows[index].Selected = true;
                }
                rows[index].Focused = true;
                if (!extend) selectionAnchor = index;
            }
            finally { source.EndUpdate(); selectionBatch = false; }
            Invalidate();
            if (IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.Selection, index + 1);
        }
        private void Preview3180(int index)
        {
            Select3180(index, false, false);
            if (Enabled && (PreviewAllowed3180 == null || PreviewAllowed3180())) PreviewRequested3180?.Invoke(this, EventArgs.Empty);
        }
        private void Open3180(int index)
        {
            Select3180(index, false, false);
            if (Enabled) OpenRequested3180?.Invoke(this, EventArgs.Empty);
        }

        protected override bool IsInputKey(Keys keyData)
        {
            Keys key = keyData & Keys.KeyCode;
            return key == Keys.Left || key == Keys.Right || key == Keys.Up || key == Keys.Down
                || key == Keys.PageUp || key == Keys.PageDown || key == Keys.Home || key == Keys.End
                || key == Keys.Enter || key == Keys.Space || base.IsInputKey(keyData);
        }
        protected override void OnKeyDown(KeyEventArgs e)
        {
            base.OnKeyDown(e);
            if (!Enabled || rows.Length == 0 || e.Handled) return;
            int index = FocusedIndex3180, target = index;
            if (e.Control && e.KeyCode == Keys.A && source.MultiSelect)
            {
                selectionBatch = true;
                try { foreach (ListViewItem row in rows) row.Selected = true; }
                finally { selectionBatch = false; }
                Invalidate();
                if (IsHandleCreated) AccessibilityNotifyClients(AccessibleEvents.Selection, -1);
            }
            else if (e.KeyCode == Keys.Enter) Open3180(index);
            else if (e.KeyCode == Keys.Space) Preview3180(index);
            else if (e.KeyCode == Keys.Apps || e.Shift && e.KeyCode == Keys.F10)
            {
                EnsureVisible3180(index, false);
                Rectangle card = GetCardBounds3180(index);
                ContextMenuStrip?.Show(this, new Point(card.Left + S(18), card.Top + Math.Min(card.Height, S(48))));
            }
            else
            {
                if (e.KeyCode == Keys.Left) target--;
                else if (e.KeyCode == Keys.Right) target++;
                else if (e.KeyCode == Keys.Up) target -= Columns3180;
                else if (e.KeyCode == Keys.Down) target += Columns3180;
                else if (e.KeyCode == Keys.Home) target = 0;
                else if (e.KeyCode == Keys.End) target = rows.Length - 1;
                else if (e.KeyCode == Keys.PageUp) target -= Math.Max(1, Height / Math.Max(1, CardHeight3180 + S(14))) * Columns3180;
                else if (e.KeyCode == Keys.PageDown) target += Math.Max(1, Height / Math.Max(1, CardHeight3180 + S(14))) * Columns3180;
                else return;
                target = Math.Max(0, Math.Min(rows.Length - 1, target));
                if (e.Control && !e.Shift) { rows[target].Focused = true; Invalidate(); }
                else Select3180(target, e.Shift, false);
                EnsureVisible3180(target, true);
            }
            e.Handled = true; e.SuppressKeyPress = true;
        }
        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            if (!Enabled) return;
            int lines = SystemInformation.MouseWheelScrollLines;
            int distance = lines < 0 ? Math.Max(S(48), Height - S(28)) : Math.Max(1, lines) * S(16);
            ScrollTo3180(scrollOffset - (int)((long)e.Delta * distance / 120), true);
            var handled = e as HandledMouseEventArgs;
            if (handled != null) handled.Handled = true;
        }
        protected override void OnMouseDown(MouseEventArgs e)
        {
            base.OnMouseDown(e);
            if (!Enabled || e.Button != MouseButtons.Left && e.Button != MouseButtons.Right) return;
            Focus();
            if (e.Button == MouseButtons.Left && MaximumScroll3180 > 0 && e.X >= Width - S(18))
            {
                if (!ScrollThumb3180.Contains(e.Location)) ScrollTo3180(scrollOffset + (e.Y < ScrollThumb3180.Top ? -Height + S(28) : Height - S(28)), true);
                draggingScroll = true; dragStartY = e.Y; dragStartOffset = scrollOffset; Capture = true; return;
            }
            int index = Hit3180(e.Location);
            if (index < 0) return;
            bool play = e.Button == MouseButtons.Left && GetPlayBounds3180(index).Contains(e.Location);
            Select3180(index, !play && (ModifierKeys & Keys.Shift) != 0,
                !play && e.Button == MouseButtons.Left && (ModifierKeys & Keys.Control) != 0, e.Button == MouseButtons.Right);
            pressedPlay = play ? index : -1;
        }
        protected override void OnMouseMove(MouseEventArgs e)
        {
            base.OnMouseMove(e);
            if (draggingScroll)
            {
                int travel = Math.Max(1, ScrollTrack3180.Height - ScrollThumb3180.Height);
                ScrollTo3180(dragStartOffset + (int)((long)(e.Y - dragStartY) * MaximumScroll3180 / travel), true);
                return;
            }
            int index = Hit3180(e.Location);
            if (hovered == index) return;
            if (hovered >= 0) Invalidate(GetCardBounds3180(hovered));
            hovered = index;
            if (hovered >= 0) Invalidate(GetCardBounds3180(hovered));
            tips.SetToolTip(this, index < 0 ? "" : Description3180(index) + "\nПробел — слушать · Enter — открыть в студии · Ctrl / Shift — выбрать несколько");
        }
        protected override void OnMouseLeave(EventArgs e)
        { base.OnMouseLeave(e); if (hovered >= 0) Invalidate(GetCardBounds3180(hovered)); hovered = -1; tips.SetToolTip(this, ""); }
        protected override void OnMouseUp(MouseEventArgs e)
        {
            base.OnMouseUp(e);
            if (e.Button != MouseButtons.Left) return;
            bool wasDragging = draggingScroll; draggingScroll = false; Capture = false;
            int play = pressedPlay; pressedPlay = -1;
            if (!wasDragging && play >= 0 && play < rows.Length && GetPlayBounds3180(play).Contains(e.Location)) Preview3180(play);
        }
        protected override void OnMouseDoubleClick(MouseEventArgs e)
        {
            base.OnMouseDoubleClick(e);
            int index = Hit3180(e.Location);
            if (e.Button == MouseButtons.Left && index >= 0 && !GetPlayBounds3180(index).Contains(e.Location)) Open3180(index);
        }
        protected override void OnMouseCaptureChanged(EventArgs e)
        { base.OnMouseCaptureChanged(e); if (!Capture) draggingScroll = false; }

        private void EnsureFonts3180()
        {
            float scale = Scale3180;
            if (titleFont != null && detailFont != null && Math.Abs(fontScale - scale) < .001f) return;
            titleFont?.Dispose(); detailFont?.Dispose();
            titleFont = StudioFonts3180.Medium(16 * scale); detailFont = StudioFonts3180.Regular(12 * scale); fontScale = scale;
        }
        private static void Text3180(Graphics graphics, string text, Font font, Color color, Rectangle bounds)
        {
            if (bounds.Width <= 0 || bounds.Height <= 0 || string.IsNullOrEmpty(text)) return;
            TextRenderer.DrawText(graphics, text, font, bounds, color, TextFormatFlags.NoPadding | TextFormatFlags.SingleLine
                | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }
        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics; g.Clear(StudioTheme.Panel); g.SmoothingMode = SmoothingMode.AntiAlias;
            EnsureFonts3180();
            int first = scrollOffset / Math.Max(1, CardHeight3180 + S(14)) * Columns3180;
            for (int i = first; i < rows.Length; i++)
            {
                Rectangle r = GetCardBounds3180(i);
                if (r.Top >= Height) break;
                if (r.Bottom < 0 || !e.ClipRectangle.IntersectsWith(r)) continue;
                var song = (OnlineSequencerCatalogItem)rows[i].Tag;
                Color accent = i % 2 == 0 ? StudioTheme.Accent : StudioTheme.AccentSecondary;
                Color ink = Enabled ? StudioTheme.Text : StudioTheme.Disabled;
                bool selected = rows[i].Selected, active = Active3180(i), hot = hovered == i;
                var surface = new RectangleF(r.X + Scale3180, r.Y + Scale3180, Math.Max(0, r.Width - 2 * Scale3180), Math.Max(0, r.Height - 2 * Scale3180));
                StudioNeonVisuals3180.Gradient(g, surface, Color.FromArgb(hot ? 26 : 20, hot ? 44 : 36, hot ? 69 : 57), Color.FromArgb(24, 26, 49), 13 * Scale3180, 30);
                StudioNeonVisuals3180.Outline(g, surface, 13 * Scale3180,
                    Color.FromArgb(selected ? 190 : active ? 125 : 65, accent), Color.FromArgb(selected ? 160 : 65, StudioTheme.AccentSecondary), selected, Scale3180);
                if (selected) using (var pen = new Pen(StudioTheme.Accent, 2 * Scale3180))
                    g.DrawLine(pen, r.X + S(3), r.Y + S(18), r.X + S(3), r.Bottom - S(18));
                bool compact = r.Height < S(135);
                if (!compact && r.Width >= S(240)) using (var pen = new Pen(Color.FromArgb(45, accent), 2 * Scale3180))
                    for (int n = 0; n < 8; n++)
                    {
                        float height = (8 + (float)(Math.Sin(n * 1.4 + song.Id % 17) + 1) * 10) * Scale3180;
                        g.DrawLine(pen, r.Right - S(95) + n * S(9), r.Y + S(32) - height / 2, r.Right - S(95) + n * S(9), r.Y + S(32) + height / 2);
                    }
                var icon = new Rectangle(r.X + S(17), r.Y + S(16), S(29), S(29));
                if (active) StudioNeonVisuals3180.Activity(g, icon, activity, animationPhase, null);
                else StudioIcons3150.Draw(g, icon, StudioIcon3150.Notes, Enabled ? accent : StudioTheme.Disabled);
                Text3180(g, song.Title, titleFont, ink, new Rectangle(r.X + S(compact ? 58 : 18), r.Y + S(compact ? 6 : 45), Math.Max(1, r.Width - S(compact ? 76 : 36)), S(25)));
                string author = string.IsNullOrWhiteSpace(song.Author) || song.Author == "—" ? "Автор не указан" : song.Author;
                string detail = "MIDI · " + (song.HasDuration ? song.Duration : "—")
                    + (song.HasPlays ? " · " + song.Plays.ToString("N0") + " просл." : "") + " · " + author;
                if (active && compact) detail = Status3180(i) + " · " + detail;
                Text3180(g, detail, detailFont, active && compact ? StudioNeonVisuals3180.ActivityColor(activity) : StudioTheme.Muted,
                    new Rectangle(r.X + S(compact ? 58 : 18), r.Y + S(compact ? 31 : 71), Math.Max(1, r.Width - S(compact ? 112 : 36)), S(20)));
                if (active && !compact)
                    Text3180(g, Status3180(i), detailFont, StudioNeonVisuals3180.ActivityColor(activity),
                        new Rectangle(r.X + S(58), r.Y + S(17), Math.Max(1, r.Width - S(158)), S(22)));
                DrawMetrics3182(g, i, ink);
                Rectangle play = GetPlayBounds3180(i);
                var circle = Rectangle.Inflate(play, -S(4), -S(4));
                using (var pen = new Pen(Enabled ? accent : StudioTheme.Disabled, Math.Max(1, 1.4f * Scale3180))) g.DrawEllipse(pen, circle);
                StudioIcon3150 playGlyph = active && activity == StudioNavigationActivity3180.Playing ? StudioIcon3150.Pause : StudioIcon3150.Play;
                StudioIcons3150.Draw(g, Rectangle.Inflate(circle, -S(5), -S(5)), playGlyph, Enabled ? accent : StudioTheme.Disabled);
                if (Focused && ShowFocusCues && rows[i].Focused)
                    StudioFocus3181.Draw(g, Rectangle.Inflate(r, -S(5), -S(5)), 9 * Scale3180, Scale3180, StudioTheme.Focus);
            }
            if (MaximumScroll3180 > 0)
            {
                Rectangle track = ScrollTrack3180, thumb = ScrollThumb3180;
                StudioVisuals312.Surface(g, new Rectangle(track.X + S(3), track.Y, Math.Max(1, S(4)), track.Height), Color.FromArgb(29, 42, 63), 2 * Scale3180);
                StudioNeonVisuals3180.Gradient(g, thumb, StudioTheme.Accent, StudioTheme.AccentSecondary, 3 * Scale3180);
            }
        }

        private string Description3180(int index)
        {
            var song = (OnlineSequencerCatalogItem)rows[index].Tag;
            var parts = new List<string> { song.Title, string.IsNullOrWhiteSpace(song.Author) ? "Автор не указан" : song.Author };
            if (song.HasDuration) parts.Add(song.Duration);
            if (song.HasNotes) parts.Add(song.Notes.ToString("N0") + " нот");
            if (song.HasPlays) parts.Add(song.Plays.ToString("N0") + " прослушиваний");
            parts.Add(song.HasDownloads ? "Скачиваний: " + song.Downloads.ToString("N0") : "Скачивания: нет данных от источника");
            string status = Status3180(index); if (status.Length > 0) parts.Add(status);
            return string.Join(" · ", parts.Where(value => !string.IsNullOrWhiteSpace(value)).ToArray());
        }
        protected override AccessibleObject CreateAccessibilityInstance() { return new CatalogAccessible3180(this); }
        private sealed class CatalogAccessible3180 : ControlAccessibleObject
        {
            private readonly StudioCatalogCards3180 owner;
            internal CatalogAccessible3180(StudioCatalogCards3180 owner) : base(owner) { this.owner = owner; }
            public override AccessibleRole Role { get { return AccessibleRole.List; } }
            public override int GetChildCount() { return owner.rows.Length; }
            public override AccessibleObject GetChild(int index)
            { return index >= 0 && index < owner.rows.Length ? new CardAccessible3180(owner, owner.rows[index], false) : null; }
            public override AccessibleObject HitTest(int x, int y)
            {
                Point point = owner.PointToClient(new Point(x, y)); int index = owner.Hit3180(point);
                return index < 0 ? base.HitTest(x, y) : new CardAccessible3180(owner, owner.rows[index], owner.GetPlayBounds3180(index).Contains(point));
            }
            public override AccessibleObject GetFocused()
            { int index = owner.FocusedIndex3180; return owner.Focused && index >= 0 ? GetChild(index) : null; }
            public override AccessibleObject GetSelected()
            { int index = Array.FindIndex(owner.rows, row => row.Selected); return index >= 0 ? GetChild(index) : null; }
        }
        private sealed class CardAccessible3180 : AccessibleObject
        {
            private readonly StudioCatalogCards3180 owner;
            private readonly ListViewItem row;
            private readonly bool play;
            internal CardAccessible3180(StudioCatalogCards3180 owner, ListViewItem row, bool play)
            { this.owner = owner; this.row = row; this.play = play; }
            private int Index { get { return Array.IndexOf(owner.rows, row); } }
            public override string Name { get { int i = Index; return i < 0 ? "" : (play ? "Прослушать: " : "") + owner.Description3180(i); } set { } }
            public override AccessibleRole Role { get { return play ? AccessibleRole.PushButton : AccessibleRole.ListItem; } }
            public override AccessibleObject Parent { get { return play ? new CardAccessible3180(owner, row, false) : owner.AccessibilityObject; } }
            public override Rectangle Bounds
            { get { int i = Index; return i < 0 || !owner.IsHandleCreated ? Rectangle.Empty : owner.RectangleToScreen(play ? owner.GetPlayBounds3180(i) : owner.GetCardBounds3180(i)); } }
            public override AccessibleStates State
            {
                get
                {
                    int i = Index; AccessibleStates state = AccessibleStates.Focusable | (play ? AccessibleStates.None : AccessibleStates.Selectable);
                    if (!owner.Enabled || i < 0) state |= AccessibleStates.Unavailable;
                    if (i < 0 || !owner.Visible || !owner.ClientRectangle.IntersectsWith(owner.GetCardBounds3180(i))) state |= AccessibleStates.Offscreen;
                    if (row.Selected) state |= AccessibleStates.Selected;
                    if (owner.Focused && row.Focused) state |= AccessibleStates.Focused;
                    return state;
                }
            }
            public override string DefaultAction { get { return play ? "Прослушать" : "Открыть в студии"; } }
            public override void DoDefaultAction()
            { int i = Index; if (i < 0) return; if (play) owner.Preview3180(i); else owner.Open3180(i); }
            public override int GetChildCount() { return play ? 0 : 1; }
            public override AccessibleObject GetChild(int index)
            { return !play && index == 0 ? new CardAccessible3180(owner, row, true) : null; }
            public override void Select(AccessibleSelection flags)
            {
                int i = Index; if (i < 0) return;
                if ((flags & AccessibleSelection.TakeFocus) != 0) owner.Focus();
                if ((flags & AccessibleSelection.RemoveSelection) != 0) row.Selected = false;
                else if ((flags & AccessibleSelection.AddSelection) != 0) row.Selected = true;
                else if ((flags & (AccessibleSelection.TakeSelection | AccessibleSelection.ExtendSelection)) != 0)
                    owner.Select3180(i, (flags & AccessibleSelection.ExtendSelection) != 0, false);
                owner.EnsureVisible3180(i, false);
            }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && !disposed)
            {
                disposed = true;
                source.ItemsChanged3180 -= SourceItemsChanged;
                source.SelectedIndexChanged -= SourceSelectionChanged;
                source.ItemSelectionChanged -= SourceItemSelectionChanged;
                source.EnabledChanged -= SourceEnabledChanged;
                source.PositionRequested3180 -= RestorePosition;
                source.Disposed -= SourceDisposed;
                tips.Dispose(); titleFont?.Dispose(); detailFont?.Dispose();
            }
            base.Dispose(disposing);
        }
    }
}
