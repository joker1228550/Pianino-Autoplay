using System;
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
        private StudioCollapsibleRow3130 studioPlaylistNavigation3130, playlistUndoNotice3130;
        private Label studioQueueCaption3130, playlistUndoCaption3130;
        private Button playlistUndoButton3130;
        private PlaylistRemovalReceipt3130 playlistUndoReceipt3130;
        private string playlistUndoCollectionName3130;
        private long studioQueueRevision3130, renderedQueueRevision3130 = -1;
        private PlaylistPlaybackOrder renderedQueueOrder3130;
        private string renderedQueueCurrent3130, renderedQueueNext3130, renderedQueueSelection3130;
        private bool renderedQueuePending3130;
        private int renderedQueueScope3130 = -1;
        private Panel studioContinueCard3130;
        private TableLayoutPanel studioContinueGrid3130;
        private StudioActionRow3122 studioContinueActions3170;
        private Panel studioContinueActionsHost3170;
        private bool studioContinueLayoutUpdating3170, studioContinueLayoutQueued3170, studioContinueLayoutDeferred3170;
        private Label studioContinueHint3130, studioContinueHeading3180;
        private readonly Label[] studioContinueTitles3130 = new Label[3], studioContinueDetails3130 = new Label[3];
        private readonly Button[] studioContinueOpen3130 = new Button[3];
        private readonly TableLayoutPanel[] studioContinueRows3130 = new TableLayoutPanel[3];
        private Button studioContinueHistory3130, studioContinueRetry3130, studioContinueOpenFile3180;
        private StudioContinueChoice3130[] studioContinueChoices3130 = new StudioContinueChoice3130[0];
        private bool studioContinueEmpty3130, studioContinueLoaded3130, studioContinueLoading3130, studioContinueFailed3130;
        private int studioContinueGeneration3130, studioContinueDocument3130 = -1;

        private Control CreateStudioPlaylistNavigation3130()
        {
            if (studioPlaylistNavigation3130 != null) return studioPlaylistNavigation3130;
            playlistPreviousButton.Text = "‹ Предыдущая"; playlistNextButton.Text = "Следующая ›";
            var caption = new StudioFixedCaptionHost3130("StudioQueueCaption3130", 340);
            studioQueueCaption3130 = caption.Caption;
            StudioTheme.Secondary(studioQueueCaption3130);
            var row = new StudioActionRow3122(playlistPreviousButton, playlistNextButton, caption);
            row.Name = "StudioPlaylistNavigation3130";
            studioPlaylistNavigation3130 = new StudioCollapsibleRow3130(row) { Name = "StudioPlaylistNavigationHost3130" };
            RefreshPlaylistNavigation3130();
            return studioPlaylistNavigation3130;
        }

        private void InvalidatePlaylistNavigation3130()
        { unchecked { studioQueueRevision3130++; } RefreshPlaylistNavigation3130(); }

        private void RefreshPlaylistNavigation3130()
        {
            if (isClosing || IsDisposed) return;
            bool idle = playlistLibrary != null && !IsDocumentBusy() && !playlistQueryPending311;
            int index = PlaylistSongsListBox.SelectedIndex;
            bool running = isPlaylistPlaying && playlistTrackCancellation != null && playlistNavigationRequest == 0;
            playlistPreviousButton.Enabled = running || idle && index > 0;
            playlistNextButton.Enabled = running || idle && index >= 0 && index + 1 < PlaylistSongsListBox.Items.Count;
            if (studioPlaylistNavigation3130 == null) return;
            int scope = studioExecutionScope?.SelectedIndex ?? 0;
            studioPlaylistNavigation3130.Expanded = scope == 2;
            string selected = SelectedPlaylistEntry?.Id, current = activePlaylistOrder?.Current, next = activePlaylistOrder?.Next;
            if (renderedQueueRevision3130 == studioQueueRevision3130 && ReferenceEquals(renderedQueueOrder3130, activePlaylistOrder)
                && renderedQueueCurrent3130 == current && renderedQueueNext3130 == next && renderedQueueSelection3130 == selected
                && renderedQueuePending3130 == playlistQueryPending311 && renderedQueueScope3130 == scope) return;
            renderedQueueRevision3130 = studioQueueRevision3130; renderedQueueOrder3130 = activePlaylistOrder;
            renderedQueueCurrent3130 = current; renderedQueueNext3130 = next; renderedQueueSelection3130 = selected;
            renderedQueuePending3130 = playlistQueryPending311; renderedQueueScope3130 = scope;
            string text;
            if (activePlaylistOrder != null)
                text = PlaylistQueuePresentation3130.Capture(activePlaylistOrder, capturedPlaylistSingle, capturedPlaylistRepeat,
                    capturedPlaylistShuffle, id => playlistLibrary?.Find(id)?.Title).Text;
            else if (playlistQueryPending311) text = "Обновляю список · очередь исполнения не изменяется";
            else if (index >= 0 && index + 1 < PlaylistSongsListBox.Items.Count)
                text = "Далее в списке: " + ((PlaylistRow)PlaylistSongsListBox.Items[index + 1]).Entry.Title;
            else text = PlaylistSongsListBox.Items.Count == 0 ? "Добавьте композиции в плейлист" : "Очередь закрепится при запуске списка";
            if (studioQueueCaption3130.Text != text) studioQueueCaption3130.Text = text;
            toolTip1.SetToolTip(studioQueueCaption3130, text + "\nПосле запуска поиск и смена подборки не меняют принятую очередь. Повторы не входят в оставшееся количество.");
        }

        private Control CreatePlaylistUndoNotice3130()
        {
            if (playlistUndoNotice3130 != null) return playlistUndoNotice3130;
            var caption = new StudioFixedCaptionHost3130("PlaylistUndoCaption3130", 360);
            playlistUndoCaption3130 = caption.Caption;
            playlistUndoButton3130 = new StudioButton { Name = "PlaylistUndoButton3130", Text = "Отменить", AccessibleName = "Отменить показанное удаление" };
            playlistUndoButton3130.Click += async (s, e) => await UndoCapturedPlaylistRemoval3130Async(playlistUndoReceipt3130);
            var row = new StudioActionRow3122(caption, playlistUndoButton3130); row.Name = "PlaylistUndoActions3130";
            playlistUndoNotice3130 = new StudioCollapsibleRow3130(row) { Name = "PlaylistUndoNotice3130" };
            RefreshPlaylistUndoNotice3130();
            return playlistUndoNotice3130;
        }

        private bool CanUndoReceipt3130(PlaylistRemovalReceipt3130 receipt)
        {
            return receipt != null && (receipt.IsLibrary ? playlistLibrary?.CanUndoRemovalBatch3130(receipt.BatchId) == true
                : playlistWorkspace?.CanUndoMembershipBatch3130(receipt.CollectionId, receipt.BatchId) == true);
        }

        private void ShowPlaylistRemovalNotice3130(PlaylistRemovalReceipt3130 receipt, string collectionName = null)
        {
            if (receipt == null || isClosing || IsDisposed) return;
            playlistUndoReceipt3130 = receipt; playlistUndoCollectionName3130 = collectionName;
            RefreshPlaylistUndoNotice3130();
        }

        private void RefreshPlaylistUndoNotice3130()
        {
            if (playlistUndoNotice3130 == null || IsDisposed || isClosing) return;
            bool available = CanUndoReceipt3130(playlistUndoReceipt3130);
            playlistUndoNotice3130.Expanded = available;
            playlistUndoButton3130.Enabled = available && !IsDocumentBusy() && !playlistQueryPending311;
            RefreshNeonFooter3180();
            if (!available) return;
            string text = playlistUndoReceipt3130.IsLibrary ? "Удалено композиций: " + playlistUndoReceipt3130.Count
                : "Убрано из «" + (playlistUndoCollectionName3130 ?? "подборки") + "»: " + playlistUndoReceipt3130.Count;
            if (playlistUndoCaption3130.Text != text) playlistUndoCaption3130.Text = text;
            toolTip1.SetToolTip(playlistUndoCaption3130, text + ". Отмена вернёт именно эту группу в прежнее место; выбранный сейчас список не изменяет её назначение.");
        }

        private async Task UndoCapturedPlaylistRemoval3130Async(PlaylistRemovalReceipt3130 receipt)
        {
            if (receipt == null || !ReferenceEquals(receipt, playlistUndoReceipt3130) || IsDocumentBusy() || playlistQueryPending311 || isClosing) return;
            if (!CanUndoReceipt3130(receipt)) { RefreshPlaylistUndoNotice3130(); return; }
            bool restored = false;
            bool committed = receipt.IsLibrary
                ? await MutatePlaylistAsync(() => restored = playlistLibrary.UndoRemovalBatch3130(receipt.BatchId))
                : await MutateCollectionAsync(() => restored = playlistWorkspace.UndoMembershipBatch3130(receipt.CollectionId, receipt.BatchId));
            if (!committed || isClosing || IsDisposed) return;
            if (receipt.IsLibrary) InvalidateStudioLibrarySaved3130();
            if (ReferenceEquals(receipt, playlistUndoReceipt3130)) playlistUndoReceipt3130 = null;
            RefreshPlaylistUndoNotice3130();
            SetPlaylistStatus(restored ? "Удаление отменено · восстановлено композиций: " + receipt.Count + "."
                : "Эта группа уже восстановлена или отмена больше недоступна.", false);
        }

        private Control CreateStudioContinueCard3130()
        {
            if (studioContinueCard3130 != null) return studioContinueCard3130;
            studioContinueCard3130 = new Panel { Name = "StudioContinueCard3130", Dock = DockStyle.Fill,
                AutoScroll = true, Padding = new Padding(12), Visible = false, BackColor = StudioTheme.Panel };
            var grid = studioContinueGrid3130 = Grid(1, 6); grid.Dock = DockStyle.Top; grid.AutoSize = false;
            grid.Name = "StudioContinueGrid3130";
            for (int i = 0; i < 6; i++) grid.RowStyles.Add(new RowStyle(SizeType.Absolute, 44));
            var heading = studioContinueHeading3180 = new Label { Name = "StudioContinueHeading3130", Text = "Добавьте первую композицию", Dock = DockStyle.Fill,
                TextAlign = ContentAlignment.MiddleLeft, AutoEllipsis = true };
            StudioTheme.Heading(heading); grid.Controls.Add(heading, 0, 0);
            studioContinueHint3130 = new Label { Name = "StudioContinueHint3130", Text = "Читаю сохранённые работы…", Dock = DockStyle.Fill,
                TextAlign = ContentAlignment.MiddleLeft, AutoEllipsis = true };
            StudioTheme.Secondary(studioContinueHint3130); grid.Controls.Add(studioContinueHint3130, 0, 1);
            for (int i = 0; i < 3; i++)
            {
                int choiceIndex = i;
                var row = studioContinueRows3130[i] = Grid(2, 2);
                row.Name = "StudioContinueChoiceRow3130_" + i;
                row.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); row.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 112));
                row.RowStyles.Add(new RowStyle(SizeType.Percent, 50)); row.RowStyles.Add(new RowStyle(SizeType.Percent, 50));
                var title = studioContinueTitles3130[i] = new Label { Name = "StudioContinueTitle3130_" + i,
                    Dock = DockStyle.Fill, AutoEllipsis = true, TextAlign = ContentAlignment.BottomLeft };
                var detail = studioContinueDetails3130[i] = new Label { Name = "StudioContinueDetail3130_" + i,
                    Dock = DockStyle.Fill, AutoEllipsis = true, TextAlign = ContentAlignment.TopLeft };
                StudioTheme.Secondary(detail, true);
                var open = studioContinueOpen3130[i] = new StudioButton { Name = "StudioContinueOpen3130_" + i,
                    Text = "Открыть", Dock = DockStyle.Fill, AccessibleName = "Открыть сохранённую работу без воспроизведения" };
                open.Click += async (s, e) =>
                {
                    if (choiceIndex < studioContinueChoices3130.Length && !IsDocumentBusy() && !studioContinueLoading3130 && !editorPreparationPending)
                        await GuardWorkbenchAsync(() => OpenContinueWorkChoice3130Async(studioContinueChoices3130[choiceIndex]));
                };
                row.Controls.Add(title, 0, 0); row.Controls.Add(detail, 0, 1); row.Controls.Add(open, 1, 0); row.SetRowSpan(open, 2);
                grid.Controls.Add(row, 0, i + 2);
            }
            studioContinueOpenFile3180 = new StudioButton { Name = "StudioContinueOpenFile3180", Text = "Открыть MIDI", Glyph3150 = StudioIcon3150.Open };
            StudioTheme.Primary(studioContinueOpenFile3180);
            studioContinueOpenFile3180.Click += async (sender, args) => await ChooseCompositionFile3180Async();
            studioContinueHistory3130 = new StudioButton { Name = "StudioContinueHistory3130", Text = "Недавние работы…" };
            studioContinueHistory3130.Click += async (s, e) => await GuardWorkbenchAsync(ShowContinueWork311Async);
            studioContinueRetry3130 = new StudioButton { Name = "StudioContinueRetry3130", Text = "Обновить", AccessibleName = "Обновить список сохранённых работ" };
            studioContinueRetry3130.Click += async (s, e) =>
            {
                if (!IsDocumentBusy() && !studioContinueLoading3130 && studioContinueEmpty3130)
                { studioContinueLoaded3130 = false; await LoadStudioContinueCard3130Async(); }
            };
            studioContinueActions3170 = Row(studioContinueOpenFile3180, studioContinueHistory3130, studioContinueRetry3130);
            studioContinueActions3170.Name = "StudioContinueActions3170";
            studioContinueActions3170.Dock = DockStyle.None;
            studioContinueActions3170.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            // The row must not change TableLayout.RowStyles from its own
            // OnLayout while the table is allocating that same row. This fixed
            // host leaves the card as the only owner of the table's heights.
            studioContinueActionsHost3170 = new StudioBufferedPanel3163 { Name = "StudioContinueActionsHost3170",
                Dock = DockStyle.Fill, AutoSize = false, Margin = Padding.Empty, Padding = Padding.Empty };
            studioContinueActionsHost3170.Controls.Add(studioContinueActions3170);
            grid.Controls.Add(studioContinueActionsHost3170, 0, 5);
            studioContinueCard3130.Controls.Add(grid);
            studioContinueCard3130.Resize += (s, e) => LayoutStudioContinueCard3130();
            studioContinueCard3130.FontChanged += (s, e) => LayoutStudioContinueCard3130();
            grid.SizeChanged += (s, e) => LayoutStudioContinueCard3130();
            studioContinueActionsHost3170.SizeChanged += (s, e) => QueueStudioContinueLayout3170();
            // MeasuredHeightChanged is raised before the child's arranging
            // guard is released. Resize it only after that layout has returned.
            studioContinueActions3170.MeasuredHeightChanged3124 += (s, e) => QueueStudioContinueLayout3170();
            HandleCreated += (s, e) => QueueStudioContinueLayout3170();
            Shown += (s, e) => RefreshStudioFlow3130();
            LayoutStudioContinueCard3130();
            return studioContinueCard3130;
        }

        private void QueueStudioContinueLayout3170()
        {
            if (studioContinueLayoutQueued3170 || studioContinueLayoutDeferred3170 || IsDisposed || Disposing || isClosing || !IsHandleCreated) return;
            studioContinueLayoutQueued3170 = true;
            try
            {
                BeginInvoke(new Action(() =>
                {
                    studioContinueLayoutQueued3170 = false;
                    if (IsDisposed || Disposing || isClosing || !IsHandleCreated) return;
                    // A scheduled settle gets one bounded pass group; its own
                    // resize/measurement events cannot enqueue another group.
                    studioContinueLayoutDeferred3170 = true;
                    try { LayoutStudioContinueCard3130(); }
                    finally { studioContinueLayoutDeferred3170 = false; }
                }));
            }
            catch (InvalidOperationException) { studioContinueLayoutQueued3170 = false; }
        }

        private void LayoutStudioContinueCard3130()
        {
            if (studioContinueGrid3130 == null || studioContinueGrid3130.IsDisposed || studioContinueActionsHost3170 == null
                || studioContinueActions3170 == null || studioContinueLayoutUpdating3170) return;
            studioContinueLayoutUpdating3170 = true;
            try
            {
                // Setting the content height can add/remove the card's vertical
                // scrollbar. Settle its actual width before accepting the final
                // wrapped action height; nested events remain guarded throughout.
                for (int pass = 0; pass < 3; pass++)
                {
                    int width = Math.Max(1, studioContinueActionsHost3170.ClientSize.Width
                        - studioContinueActionsHost3170.Padding.Horizontal - studioContinueActions3170.Margin.Horizontal);
                    int actions = studioContinueActions3170.GetPreferredSize(new Size(width, 0)).Height;
                    int hostHeight = actions + studioContinueActions3170.Margin.Vertical + studioContinueActionsHost3170.Padding.Vertical;
                    studioContinueGrid3130.SuspendLayout();
                    try
                    {
                        float scale = StudioTheme.DpiScale(studioContinueCard3130);
                        int font = studioContinueCard3130.Font.Height;
                        int[] heights = { Math.Max(StudioVisuals312.Scale(30, scale), (studioContinueHeading3180?.Font.Height ?? font) + 10), Math.Max(StudioVisuals312.Scale(42, scale), font * 2 + 6),
                            Math.Max(StudioVisuals312.Scale(60, scale), font * 2 + 16) };
                        for (int i = 0; i < 5; i++)
                        {
                            int height = i < 2 ? heights[i] : i - 2 < studioContinueChoices3130.Length ? heights[2] : 0;
                            if (Math.Abs(studioContinueGrid3130.RowStyles[i].Height - height) > .1f) studioContinueGrid3130.RowStyles[i].Height = height;
                            if (i >= 2) studioContinueRows3130[i - 2].Visible = i - 2 < studioContinueChoices3130.Length;
                        }
                        for (int i = 0; i < 3; i++) studioContinueRows3130[i].ColumnStyles[1].Width = StudioVisuals312.Scale(112, scale);
                        studioContinueGrid3130.RowStyles[5].Height = hostHeight + studioContinueActionsHost3170.Margin.Vertical;
                        studioContinueActionsHost3170.MaximumSize = new Size(0, hostHeight);
                        studioContinueActionsHost3170.Height = hostHeight;
                        studioContinueActions3170.Bounds = new Rectangle(
                            studioContinueActionsHost3170.Padding.Left + studioContinueActions3170.Margin.Left,
                            studioContinueActionsHost3170.Padding.Top + studioContinueActions3170.Margin.Top, width, actions);
                        studioContinueActions3170.PerformLayout();
                        // The card scrolls if needed; do not let AutoSize reuse a
                        // pre-wrap preferred height that clips the Retry hit target.
                        int required = FixedRows3122(studioContinueGrid3130) + studioContinueGrid3130.Padding.Vertical;
                        if (studioContinueGrid3130.Height != required) studioContinueGrid3130.Height = required;
                    }
                    finally { studioContinueGrid3130.ResumeLayout(true); }
                    // A wrapped Dock.Top child can grow after the native card
                    // measured its scroll extent. Track the complete current
                    // height in both directions without forcing a scroll width.
                    var scrollMinimum = new Size(0, studioContinueGrid3130.Height + studioContinueCard3130.Padding.Vertical);
                    if (studioContinueCard3130.AutoScrollMinSize != scrollMinimum)
                        studioContinueCard3130.AutoScrollMinSize = scrollMinimum;
                    int actualWidth = Math.Max(1, studioContinueActionsHost3170.ClientSize.Width
                        - studioContinueActionsHost3170.Padding.Horizontal - studioContinueActions3170.Margin.Horizontal);
                    if (width == actualWidth && studioContinueActions3170.Width == actualWidth
                        && studioContinueActionsHost3170.ClientRectangle.Contains(studioContinueActions3170.Bounds)
                        && studioContinueActions3170.Controls.Cast<Control>().All(item => studioContinueActions3170.ClientRectangle.Contains(item.Bounds))
                        && studioContinueGrid3130.Height == FixedRows3122(studioContinueGrid3130) + studioContinueGrid3130.Padding.Vertical) return;
                }
                // If an outer native layout is still allocating the host,
                // finish once it returns instead of reentering the child.
                QueueStudioContinueLayout3170();
            }
            finally { studioContinueLayoutUpdating3170 = false; }
        }

        private void RefreshStudioFlow3130()
        {
            if (IsDisposed || isClosing) return;
            RefreshPlaylistNavigation3130(); RefreshPlaylistUndoNotice3130();
            if (studioContinueCard3130 == null) return;
            bool empty = !Autoplayer.HasPlayableSong && NoteTextBox.TextLength == 0;
            if (studioContinueEmpty3130 != empty || empty && studioContinueDocument3130 != documentGeneration)
            {
                studioContinueEmpty3130 = empty; studioContinueGeneration3130++;
                studioContinueDocument3130 = documentGeneration;
                studioContinueLoaded3130 = false; studioContinueLoading3130 = false;
                studioContinueChoices3130 = new StudioContinueChoice3130[0];
                LayoutStudioContinueCard3130();
            }
            // Manual entry must keep the empty editor reachable, including before
            // its first character is typed.
            bool visible = empty && !NoteTextBox.ContainsFocus;
            if (SetStudioSurfaceVisible3163(studioContinueCard3130, visible, ref studioContinueVisible3163) && visible)
                studioContinueCard3130.BringToFront();
            bool idle = !IsDocumentBusy() && !editorPreparationPending && !studioContinueLoading3130;
            studioContinueOpenFile3180.Enabled = !IsDocumentBusy() && !editorPreparationPending;
            studioContinueHeading3180.Text = studioContinueChoices3130.Length == 0 ? "Добавьте первую композицию" : "Продолжить работу";
            studioContinueHistory3130.Enabled = idle; studioContinueRetry3130.Enabled = idle;
            for (int i = 0; i < 3; i++) studioContinueOpen3130[i].Enabled = idle && i < studioContinueChoices3130.Length;
            if (empty && idle && !studioContinueLoaded3130 && IsHandleCreated) _ = LoadStudioContinueCard3130Async();
        }

        private async Task LoadStudioContinueCard3130Async()
        {
            if (studioContinueLoading3130 || !studioContinueEmpty3130 || IsDocumentBusy() || isClosing) return;
            int generation = ++studioContinueGeneration3130, document = documentGeneration;
            studioContinueLoading3130 = true; studioContinueFailed3130 = false;
            studioContinueHint3130.Text = "Читаю сохранённые работы…";
            RefreshStudioFlow3130();
            try
            {
                var choices = await ReadContinueWorkChoices3130Async(lifetimeCancellation.Token);
                if (isClosing || IsDisposed || generation != studioContinueGeneration3130 || document != documentGeneration || !studioContinueEmpty3130) return;
                studioContinueChoices3130 = StudioContinueChoice3130.ForCard(choices);
                for (int i = 0; i < studioContinueChoices3130.Length; i++)
                {
                    var choice = studioContinueChoices3130[i];
                    studioContinueTitles3130[i].Text = choice.Title; studioContinueDetails3130[i].Text = choice.Details;
                    toolTip1.SetToolTip(studioContinueTitles3130[i], choice.Title + "\n" + choice.Details);
                    studioContinueOpen3130[i].AccessibleName = "Открыть «" + choice.Title + "» без воспроизведения";
                }
                studioContinueHint3130.Text = choices.Count == 0 ? "Откройте MIDI или найдите музыку в каталоге."
                    : "Откройте сохранённую композицию. Воспроизведение начнётся только по вашей команде.";
            }
            catch (OperationCanceledException) { }
            catch (Exception error)
            {
                if (isClosing || IsDisposed || generation != studioContinueGeneration3130) return;
                studioContinueFailed3130 = true; studioContinueChoices3130 = new StudioContinueChoice3130[0];
                studioContinueHint3130.Text = "Не удалось прочитать недавние работы. Нажмите «Обновить» или откройте файл.";
                toolTip1.SetToolTip(studioContinueHint3130, error.Message);
            }
            finally
            {
                if (!isClosing && !IsDisposed && generation == studioContinueGeneration3130)
                {
                    studioContinueLoading3130 = false; studioContinueLoaded3130 = document == documentGeneration;
                    studioContinueRetry3130.Text = studioContinueFailed3130 ? "Повторить" : "Обновить";
                    LayoutStudioContinueCard3130(); RefreshStudioFlow3130();
                }
            }
        }
    }

    // Status text cannot change row geometry. Only font/DPI/viewport changes do.
    internal sealed class StudioFixedCaptionHost3130 : Panel
    {
        internal Label Caption { get; private set; }
        internal StudioFixedCaptionHost3130(string name, int width)
        {
            Name = name + "Host"; Width = width; Height = 32; Margin = Padding.Empty;
            Caption = new StudioStatusLabel3176 { Name = name, Dock = DockStyle.Fill, AutoEllipsis = true, TextAlign = ContentAlignment.MiddleLeft };
            Controls.Add(Caption);
        }
        public override Size GetPreferredSize(Size proposedSize)
        { return new Size(Math.Max(1, proposedSize.Width > 0 ? proposedSize.Width : Width), Math.Max(StudioVisuals312.Scale(32, StudioTheme.DpiScale(this)), Font.Height + 12)); }
    }

    // The wrapper owns the outer row height. Its inner action row never writes
    // the parent's table row, including while this section is collapsed.
    internal sealed class StudioCollapsibleRow3130 : Panel
    {
        private readonly StudioActionRow3122 row;
        private bool expanded, arranging;
        internal bool Expanded
        {
            get { return expanded; }
            set { if (expanded == value) return; expanded = value; Visible = value; PerformLayout(); }
        }
        internal StudioCollapsibleRow3130(StudioActionRow3122 content)
        {
            row = content; Dock = DockStyle.Fill; Margin = Padding.Empty; Visible = false;
            Controls.Add(row); row.Dock = DockStyle.None;
            row.MeasuredHeightChanged3124 += (s, e) => PerformLayout();
        }
        public override Size GetPreferredSize(Size proposedSize)
        {
            int width = Math.Max(1, proposedSize.Width > 0 ? proposedSize.Width : ClientSize.Width);
            return new Size(width, !expanded || row == null ? 0 : row.GetPreferredSize(new Size(width, 0)).Height);
        }
        protected override void OnLayout(LayoutEventArgs args)
        {
            if (arranging || row == null) { base.OnLayout(args); return; }
            arranging = true;
            try
            {
                base.OnLayout(args);
                int height = GetPreferredSize(new Size(ClientSize.Width, 0)).Height;
                var bounds = new Rectangle(0, 0, Math.Max(1, ClientSize.Width), Math.Max(1, height));
                if (row.Bounds != bounds) row.Bounds = bounds;
                var table = Parent as TableLayoutPanel; int index = table == null ? -1 : table.GetRow(this);
                if (index >= 0 && index < table.RowStyles.Count && table.RowStyles[index].SizeType == SizeType.Absolute
                    && Math.Abs(table.RowStyles[index].Height - height) > .1f) table.RowStyles[index].Height = height;
            }
            finally { arranging = false; }
        }
        protected override void OnParentChanged(EventArgs e) { base.OnParentChanged(e); PerformLayout(); }
    }
}
