using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private Button playlistQueueButton3140;
        private PlaylistQueueWindow3140 playlistQueueWindow3140;
        private Task playlistQueueMutation3140 = Task.CompletedTask;
        private object playlistQueueLibraryIdentity3140, playlistQueueRenderedLibrary3140;
        private Dictionary<string, PlaylistEntry> playlistQueueEntries3140;
        private PlaylistWorkspace playlistQueueRenderedWorkspace3140;
        private PlaylistPlaybackOrder playlistQueueRenderedOrder3140;
        private long playlistQueueRenderedRevision3140 = -1, playlistQueueRenderedPendingRevision3140 = -1;
        private bool playlistQueueRenderedSingle3140;
        private PlaylistRepeatMode playlistQueueRenderedRepeat3140;
        private PlaylistQueueDisplay3140 playlistQueueDisplay3140;
        private string playlistQueueError3140;

        private Control CreatePlaylistQueueButton3140()
        {
            playlistQueueButton3140 = new StudioButton { Name = "PlaylistQueueButton3140", Text = "Очередь", Dock = DockStyle.Fill,
                AccessibleName = "Открыть текущую очередь исполнения" };
            playlistQueueButton3140.Click += async (s, e) => await ShowPlaylistQueueAsync();
            toolTip1.SetToolTip(playlistQueueButton3140, "Текущая композиция, следующие песни и добавления к списку");
            return playlistQueueButton3140;
        }

        private Task ShowPlaylistQueueAsync()
        {
            if (playlistWorkspace == null || playlistLibrary == null || isClosing || IsDisposed) return Task.CompletedTask;
            try
            {
                if (playlistQueueWindow3140 != null && !playlistQueueWindow3140.IsDisposed)
                { playlistQueueWindow3140.Show(); playlistQueueWindow3140.BringToFront(); return Task.CompletedTask; }
                var window = new PlaylistQueueWindow3140(CapturePlaylistQueueDisplay3140,
                    RemoveTemporaryQueueEntries3140Async, SetPlaylistQueueSkip3140Async);
                playlistQueueWindow3140 = window;
                window.FormClosed += (s, e) => { if (ReferenceEquals(playlistQueueWindow3140, window)) playlistQueueWindow3140 = null; };
                window.Show(this);
            }
            catch (Exception error)
            {
                playlistQueueWindow3140?.Dispose(); playlistQueueWindow3140 = null;
                if (!isClosing && !IsDisposed) SetPlaylistStatus("Не удалось открыть очередь: " + error.Message, true);
            }
            return Task.CompletedTask;
        }

        private PlaylistQueueDisplay3140 CapturePlaylistQueueDisplay3140()
        {
            var order = activePlaylistOrder;
            long pendingRevision = playlistWorkspace.PendingQueueRevision3140;
            object libraryIdentity = playlistLibrary.SnapshotIdentity3140;
            bool canChange = !isClosing && !IsDisposed && (!IsDocumentBusy() || isPlaylistPlaying) && playlistQueueMutation3140.IsCompleted;
            if (playlistQueueDisplay3140 != null && ReferenceEquals(playlistQueueRenderedLibrary3140, libraryIdentity)
                && ReferenceEquals(playlistQueueRenderedWorkspace3140, playlistWorkspace) && ReferenceEquals(playlistQueueRenderedOrder3140, order)
                && playlistQueueRenderedRevision3140 == (order?.Revision3140 ?? -1) && playlistQueueRenderedPendingRevision3140 == pendingRevision
                && playlistQueueRenderedSingle3140 == capturedPlaylistSingle && playlistQueueRenderedRepeat3140 == capturedPlaylistRepeat)
            { playlistQueueDisplay3140.CanChange = canChange; playlistQueueDisplay3140.Error = playlistQueueError3140; return playlistQueueDisplay3140; }
            if (!ReferenceEquals(playlistQueueLibraryIdentity3140, libraryIdentity) || playlistQueueEntries3140 == null)
            {
                playlistQueueEntries3140 = playlistLibrary.Entries.ToDictionary(entry => entry.Id, StringComparer.Ordinal);
                playlistQueueLibraryIdentity3140 = libraryIdentity;
            }
            var pending = playlistWorkspace.PendingQueue3140;
            // An orphaned library ID is not a composition. Retain the stored reference for
            // explicit library Undo, but never render it as a live queue entry.
            var rows = PlaylistQueueView3140.Capture(order, capturedPlaylistSingle, capturedPlaylistRepeat, pending)
                .Where(row => playlistQueueEntries3140.ContainsKey(row.Id)).ToArray();
            var entries = new List<PlaylistEntry>();
            var display = new PlaylistQueueDisplay3140 { SkipUnavailable = pending.SkipUnavailable, CanChange = canChange, Error = playlistQueueError3140 };
            display.Rows = rows.Select(row =>
            {
                PlaylistEntry entry; playlistQueueEntries3140.TryGetValue(row.Id, out entry);
                if (entry != null) entries.Add(entry);
                return new PlaylistQueueDisplayRow3140 { Row = row, Title = entry?.Title ?? "Недоступная композиция",
                    Duration = entry == null ? "—" : DurationText(entry) };
            }).ToArray();
            display.Heading = order == null ? "Добавления к следующему списку" : "Очередь исполнения";
            display.Summary = QueueDurationText(entries) + (entries.Count != rows.Length ? " Недоступных композиций: " + (rows.Length - entries.Count) + "." : "");
            display.Hint = order == null ? "Здесь сохранены ваши добавления. Порядок подборки закрепится при нажатии «Играть список»."
                : capturedPlaylistSingle ? "Исполняется одна композиция. Добавления для следующего списка отмечены ниже."
                : "Очередь обновляется вместе с исполнением. Можно убрать добавления, сохранив текущую композицию и порядок подборки.";
            if (order != null && capturedPlaylistRepeat == PlaylistRepeatMode.One)
                display.Hint += " Включён повтор композиции: перейти дальше можно кнопкой «Следующая».";
            else if (order != null && capturedPlaylistRepeat == PlaylistRepeatMode.All)
                display.Hint += " Показан текущий круг; затем список повторится.";
            playlistQueueRenderedLibrary3140 = libraryIdentity; playlistQueueRenderedWorkspace3140 = playlistWorkspace;
            playlistQueueRenderedOrder3140 = order; playlistQueueRenderedRevision3140 = order?.Revision3140 ?? -1;
            playlistQueueRenderedPendingRevision3140 = pendingRevision; playlistQueueRenderedSingle3140 = capturedPlaylistSingle;
            playlistQueueRenderedRepeat3140 = capturedPlaylistRepeat;
            playlistQueueDisplay3140 = display;
            return display;
        }

        private Task RemoveTemporaryQueueEntries3140Async(string[] ids)
        {
            if (playlistWorkspace == null || isClosing || IsDocumentBusy() && !isPlaylistPlaying) return Task.CompletedTask;
            // These IDs come only from temporary rows, not collection rows.
            // Capture the batch before awaiting; a later new addition survives
            // this user's earlier Clear/Remove action.
            string[] captured = (ids ?? new string[0]).Distinct(StringComparer.Ordinal).ToArray();
            if (captured.Length == 0) return Task.CompletedTask;
            return CommitPlaylistQueueMutation3140Async((workspace, token) => workspace.ChangeQueued(captured, true, token),
                order => { foreach (string id in captured) order.RemoveQueued(id); }, "Добавления убраны из очереди: " + captured.Length + ".");
        }

        private Task SetPlaylistQueueSkip3140Async(bool skip)
        {
            if (playlistWorkspace == null || isClosing || IsDocumentBusy() && !isPlaylistPlaying) return Task.CompletedTask;
            return CommitPlaylistQueueMutation3140Async((workspace, token) => { token.ThrowIfCancellationRequested(); workspace.SetSkipUnavailable(skip); },
                null, skip ? "Недоступные файлы будут пропущены." : "Очередь остановится, если файл недоступен.");
        }

        private Task CommitPlaylistQueueMutation3140Async(Action<PlaylistWorkspace, CancellationToken> persist,
            Action<PlaylistPlaybackOrder> update, string message)
        {
            var previous = playlistQueueMutation3140;
            var workspace = playlistWorkspace;
            var order = activePlaylistOrder;
            playlistQueueMutation3140 = RunPlaylistQueueMutation3140Async(previous, workspace, order, persist, update, message);
            return playlistQueueMutation3140;
        }

        private async Task RunPlaylistQueueMutation3140Async(Task previous, PlaylistWorkspace workspace, PlaylistPlaybackOrder order,
            Action<PlaylistWorkspace, CancellationToken> persist, Action<PlaylistPlaybackOrder> update, string message)
        {
            try
            {
                // All UI queue edits use this chain. A failed write leaves both
                // the persistent additions and accepted playback order intact.
                await previous;
                if (isClosing || IsDisposed || workspace == null) return;
                playlistQueueError3140 = null;
                CancellationToken token = lifetimeCancellation.Token;
                await Task.Run(() => { token.ThrowIfCancellationRequested(); persist(workspace, token); }, token);
                if (isClosing || IsDisposed) return;
                // Never apply a late edit to a different newly started queue.
                if (order != null && ReferenceEquals(activePlaylistOrder, order)) update?.Invoke(order);
                InvalidatePlaylistNavigation3130(); PlaylistSongsListBox.Invalidate(); UpdatePlaylistHeader();
                SetPlaylistStatus(message, false);
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (!isClosing && !IsDisposed)
                {
                    playlistQueueError3140 = "Изменение не сохранено. Повторите действие; подробности доступны в главном окне.";
                    SetPlaylistStatus("Не удалось изменить очередь: " + error.Message, true);
                }
            }
        }
    }

    internal sealed class PlaylistQueueDisplayRow3140
    {
        internal PlaylistQueueRow3140 Row;
        internal string Title, Duration;
        internal string Detail
        {
            get
            {
                string part = Row.Part == PlaylistQueuePart3140.Current ? "Сейчас"
                    : Row.Part == PlaylistQueuePart3140.Next ? "Играть следующей"
                    : Row.Part == PlaylistQueuePart3140.End ? "Добавлено в конец"
                    : Row.Part == PlaylistQueuePart3140.PendingNext ? "К следующему списку · следующими"
                    : Row.Part == PlaylistQueuePart3140.PendingEnd ? "К следующему списку · в конце"
                    : "Из подборки";
                return part + " · " + Duration;
            }
        }
        public override string ToString() { return Title + " · " + Detail; }
    }

    internal sealed class PlaylistQueueDisplay3140
    {
        internal PlaylistQueueDisplayRow3140[] Rows;
        internal string Heading, Summary, Hint, Error;
        internal bool SkipUnavailable, CanChange;
    }

    /// <summary>A modeless owned window: the library remains usable, while the
    /// list follows the committed queue and preserves selection by stable key.</summary>
    internal sealed class PlaylistQueueWindow3140 : Form
    {
        private readonly Func<PlaylistQueueDisplay3140> capture;
        private readonly Func<string[], Task> remove;
        private readonly Func<bool, Task> setSkip;
        private readonly System.Windows.Forms.Timer refresh = new System.Windows.Forms.Timer { Interval = 500 };
        private readonly Label heading, summary, hint, empty;
        private readonly ListBox list;
        private readonly CheckBox skip;
        private readonly Button removeSelected, clear;
        private readonly TableLayoutPanel grid;
        private readonly Panel listHost;
        private readonly StudioActionRow3122 actions;
        private PlaylistQueueDisplay3140 current;
        private bool rendering, committing, measuring;

        internal PlaylistQueueWindow3140(Func<PlaylistQueueDisplay3140> capture, Func<string[], Task> remove, Func<bool, Task> setSkip)
        {
            this.capture = capture; this.remove = remove; this.setSkip = setSkip;
            Name = "PlaylistQueueWindow3140"; Text = "Pianino Studio — очередь"; StartPosition = FormStartPosition.CenterParent;
            AutoScaleMode = AutoScaleMode.Dpi; MinimumSize = new Size(520, 420); Size = new Size(700, 560);
            ShowInTaskbar = false;
            grid = new TableLayoutPanel { Dock = DockStyle.Fill, ColumnCount = 1, RowCount = 6, Padding = new Padding(16), Margin = Padding.Empty };
            grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            grid.RowStyles.Add(new RowStyle(SizeType.AutoSize)); grid.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            grid.RowStyles.Add(new RowStyle(SizeType.Percent, 100)); grid.RowStyles.Add(new RowStyle(SizeType.AutoSize));
            grid.RowStyles.Add(new RowStyle(SizeType.AutoSize)); grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 48));
            heading = new Label { Name = "QueueHeading3140", AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(0, 0, 0, 8) };
            summary = new Label { Name = "QueueSummary3140", AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(0, 0, 0, 12) };
            list = new ListBox { Name = "QueueRows3140", Dock = DockStyle.Fill, IntegralHeight = false, DrawMode = DrawMode.OwnerDrawFixed,
                SelectionMode = SelectionMode.MultiExtended, HorizontalScrollbar = false, BorderStyle = BorderStyle.None,
                AccessibleName = "Очередь исполнения. Выберите добавления, чтобы убрать их из очереди." };
            empty = new Label { Name = "QueueEmpty3140", Text = "Добавлений пока нет.\nВыберите музыку в библиотеке и нажмите\n«Играть следующей» или «Добавить в конец очереди».",
                Dock = DockStyle.Fill, TextAlign = ContentAlignment.MiddleCenter };
            listHost = new Panel { Dock = DockStyle.Fill, Margin = new Padding(0, 0, 0, 12) };
            listHost.Controls.Add(list); listHost.Controls.Add(empty);
            hint = new Label { Name = "QueueHint3140", AutoSize = true, Dock = DockStyle.Fill, Margin = new Padding(0, 0, 0, 10) };
            skip = new CheckBox { Name = "QueueSkipUnavailable3140", Text = "Пропускать недоступные файлы", AutoSize = true,
                Dock = DockStyle.Fill, Margin = new Padding(0, 0, 0, 8) };
            removeSelected = new StudioButton { Name = "QueueRemoveSelected3140", Text = "Убрать выбранные", AccessibleName = "Убрать выбранные добавления из очереди" };
            clear = new StudioButton { Name = "QueueClear3140", Text = "Очистить добавления" };
            var close = new StudioButton { Name = "QueueClose3140", Text = "Закрыть", DialogResult = DialogResult.Cancel };
            actions = new StudioActionRow3122(removeSelected, clear, close);
            grid.Controls.Add(heading, 0, 0); grid.Controls.Add(summary, 0, 1); grid.Controls.Add(listHost, 0, 2);
            grid.Controls.Add(hint, 0, 3); grid.Controls.Add(skip, 0, 4); grid.Controls.Add(actions, 0, 5);
            Controls.Add(grid); CancelButton = close;
            StudioTheme.Heading(heading, true); StudioTheme.Secondary(summary); StudioTheme.Secondary(hint); StudioTheme.Apply(this);
            list.BackColor = empty.BackColor = StudioTheme.Input; list.HorizontalScrollbar = false;
            list.DrawItem += DrawRow;
            list.SelectedIndexChanged += (s, e) => { if (!rendering) RefreshButtons(); };
            removeSelected.Click += async (s, e) => await Commit(async () => await remove(SelectedTemporaryIds()));
            clear.Click += async (s, e) =>
            {
                string[] ids = PlaylistQueueView3140.TemporaryIds(current?.Rows.Select(row => row.Row));
                await Commit(async () => await remove(ids));
            };
            skip.CheckedChanged += async (s, e) => { if (!rendering) { bool value = skip.Checked; await Commit(async () => await setSkip(value)); } };
            close.Click += (s, e) => Close();
            refresh.Tick += (s, e) => RefreshSnapshot();
            SizeChanged += (s, e) => MeasureContent(); FontChanged += (s, e) => MeasureContent();
            grid.SizeChanged += (s, e) => MeasureContent();
            actions.MeasuredHeightChanged3124 += (s, e) => MeasureContent();
            foreach (Control content in new Control[] { heading, summary, hint, skip, list })
                content.FontChanged += (s, e) => MeasureContent();
            // The queue is an in-memory snapshot of the existing workspace.
            // Populate it before the first visible frame, rather than showing
            // empty headings and buttons until the deferred Shown callback.
            Load += (s, e) => { MeasureContent(); RefreshSnapshot(); };
            Shown += (s, e) => refresh.Start();
        }

        private string[] SelectedTemporaryIds()
        { return PlaylistQueueView3140.TemporaryIds(list.SelectedItems.Cast<PlaylistQueueDisplayRow3140>().Select(row => row.Row)); }

        private async Task Commit(Func<Task> action)
        {
            if (committing || current?.CanChange != true) return;
            committing = true; RefreshButtons();
            try { await action(); }
            finally { committing = false; if (!IsDisposed && !Disposing) RefreshSnapshot(); }
        }

        internal void RefreshSnapshot()
        {
            if (IsDisposed || Disposing) return;
            var value = capture();
            bool same = ReferenceEquals(current, value) || current != null && current.Rows.Length == value.Rows.Length
                && current.Rows.Zip(value.Rows, (left, right) => left.Row.Key == right.Row.Key && left.Title == right.Title && left.Duration == right.Duration).All(equal => equal);
            bool metricsChanged = false;
            rendering = true;
            try
            {
                if (!same)
                {
                    var selected = new HashSet<string>(list.SelectedItems.Cast<PlaylistQueueDisplayRow3140>().Select(row => row.Row.Key), StringComparer.Ordinal);
                    string top = list.TopIndex >= 0 && list.TopIndex < list.Items.Count ? ((PlaylistQueueDisplayRow3140)list.Items[list.TopIndex]).Row.Key : null;
                    list.BeginUpdate();
                    try
                    {
                        list.Items.Clear(); list.Items.AddRange(value.Rows);
                        for (int i = 0; i < value.Rows.Length; i++)
                        { if (selected.Contains(value.Rows[i].Row.Key)) list.SetSelected(i, true); if (value.Rows[i].Row.Key == top) list.TopIndex = i; }
                    }
                    finally { list.EndUpdate(); }
                }
                current = value;
                if (heading.Text != value.Heading) { heading.Text = value.Heading; metricsChanged = true; }
                if (summary.Text != value.Summary) { summary.Text = value.Summary; metricsChanged = true; }
                string detail = string.IsNullOrEmpty(value.Error) ? value.Hint : value.Error;
                if (hint.Text != detail) { hint.Text = detail; metricsChanged = true; }
                hint.ForeColor = string.IsNullOrEmpty(value.Error) ? StudioTheme.Muted : StudioTheme.Error;
                if (!committing && skip.Checked != value.SkipUnavailable) skip.Checked = value.SkipUnavailable;
                empty.Visible = value.Rows.Length == 0;
                if (empty.Visible) empty.BringToFront();
                RefreshButtons();
            }
            finally { rendering = false; }
            if (metricsChanged) MeasureContent();
        }

        private void RefreshButtons()
        {
            bool enabled = !committing && current?.CanChange == true;
            removeSelected.Enabled = enabled && SelectedTemporaryIds().Length > 0;
            clear.Enabled = enabled && current.Rows.Any(row => row.Row.IsTemporary);
            skip.Enabled = enabled;
        }

        private void MeasureContent()
        {
            if (measuring || grid == null || heading == null) return;
            measuring = true;
            try
            {
                int available = Math.Max(120, grid.ClientSize.Width - grid.Padding.Horizontal);
                heading.MaximumSize = summary.MaximumSize = hint.MaximumSize = skip.MaximumSize = new Size(available, 0);
                list.ItemHeight = Math.Max(44, list.Font.Height * 2 + 14);
                // The wrapped action row and the real hint grow with the
                // selected text size. Preserve two full readable queue rows
                // by measuring the owned dialog's minimum instead of letting
                // its percentage row collapse at the old fixed 420px minimum.
                int chrome = grid.Padding.Vertical + listHost.Margin.Vertical;
                foreach (Control content in new Control[] { heading, summary, hint, skip })
                    chrome += content.GetPreferredSize(new Size(available, 0)).Height + content.Margin.Vertical;
                int actionHeight = actions.GetPreferredSize(new Size(available, 0)).Height;
                grid.RowStyles[5].SizeType = SizeType.Absolute;
                grid.RowStyles[5].Height = actionHeight;
                int requiredClientHeight = chrome + actionHeight + list.ItemHeight * 2
                    + Math.Max(4, (int)Math.Ceiling(4 * StudioTheme.DpiScale(this)));
                int frameHeight = Math.Max(0, Height - ClientSize.Height);
                float nativeScale = Math.Max(1f, DeviceDpi / 96f);
                var minimum = new Size((int)Math.Ceiling(520 * nativeScale),
                    Math.Max((int)Math.Ceiling(420 * nativeScale), requiredClientHeight + frameHeight));
                if (MinimumSize != minimum) MinimumSize = minimum;
                actions.PerformLayout(); grid.PerformLayout();
            }
            finally { measuring = false; }
        }

        private void DrawRow(object sender, DrawItemEventArgs e)
        {
            if (e.Index < 0 || e.Index >= list.Items.Count) return;
            var row = (PlaylistQueueDisplayRow3140)list.Items[e.Index];
            bool selected = (e.State & DrawItemState.Selected) != 0;
            using (var brush = new SolidBrush(selected ? DarkUI.Config.Colors.BlueSelection : StudioTheme.Input)) e.Graphics.FillRectangle(brush, e.Bounds);
            int inset = Math.Max(8, list.Font.Height / 2);
            var title = new Rectangle(e.Bounds.X + inset, e.Bounds.Y + 5, Math.Max(1, e.Bounds.Width - inset * 2), list.Font.Height + 1);
            var detail = new Rectangle(title.X, title.Bottom + 2, title.Width, list.Font.Height + 1);
            var flags = TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix;
            TextRenderer.DrawText(e.Graphics, row.Title, list.Font, title, StudioTheme.Text, flags);
            TextRenderer.DrawText(e.Graphics, row.Detail, list.Font, detail, selected ? StudioTheme.Text : StudioTheme.Muted, flags);
            if (row.Row.Part == PlaylistQueuePart3140.Current)
                using (var accent = new SolidBrush(StudioTheme.Accent)) e.Graphics.FillRectangle(accent, e.Bounds.Left, e.Bounds.Top + 3, 3, e.Bounds.Height - 6);
            StudioFocus3181.DrawItem(e);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) { refresh.Stop(); refresh.Dispose(); }
            base.Dispose(disposing);
        }
    }
}
