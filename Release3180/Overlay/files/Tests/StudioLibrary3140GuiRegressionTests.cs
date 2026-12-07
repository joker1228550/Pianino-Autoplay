using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

// Called by the guarded native visible-layout harness. It advances a controlled
// queue object; no transport, external key, audio device or browser is started.
internal static class StudioLibrary3140GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void Run(GraphicalUserInterface form, Action<bool, string> check, string output = null)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-library3140-gui-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        var library = Field<PlaylistLibrary>(form, "playlistLibrary"); var workspace = Field<PlaylistWorkspace>(form, "playlistWorkspace");
        var order = Field<PlaylistPlaybackOrder>(form, "activePlaylistOrder");
        bool single = Field<bool>(form, "capturedPlaylistSingle"), restoring = Field<bool>(form, "playlistSessionRestoring");
        var repeat = Field<PlaylistRepeatMode>(form, "capturedPlaylistRepeat");
        var search = Field<TextBox>(form, "playlistSearch"); string previousSearch = search.Text;
        var sort = Field<ComboBox>(form, "playlistSort"); int previousSort = sort.SelectedIndex;
        var tab = Field<TabControl>(form, "tabControl1"); var previousTab = tab.SelectedTab;
        bool previousLibraryOpen = Field<bool>(form, "neonLibraryOpen3180");
        int previousLibraryTab = Field<StudioSegment3180>(form, "neonLibraryTabs3180").SelectedIndex;
        var timer = Field<System.Windows.Forms.Timer>(form, "playlistSessionTimer"); bool timerEnabled = timer.Enabled;
        string document = Autoplayer.CurrentNotation; var route = Autoplayer.OutputRoute;
        PlaylistQueueWindow3140 window = null;
        try
        {
            timer.Stop(); Set(form, "playlistSessionRestoring", true);
            var fixture = new PlaylistLibrary(root);
            var pending = new PlaylistWorkspace(root);
            Set(form, "playlistLibrary", fixture); Set(form, "playlistWorkspace", pending);
            Set(form, "activePlaylistOrder", null); Set(form, "capturedPlaylistSingle", false); Set(form, "capturedPlaylistRepeat", PlaylistRepeatMode.None);
            tab.SelectedTab = Field<TabPage>(form, "MainTabPage"); search.Text = ""; sort.SelectedIndex = 0;
            Call(form, "RefreshCollectionChoices"); Call(form, "RefreshPlaylistSongsList"); AwaitView(form);
            SelectLibraryTab3180(form, 0);
            CheckEmptyPlaylistLayout3170(form, check, output);
            var a = fixture.AddDocument(new SongDocument { Notes = "123" }, "Queue A", "", "Ноты", null, CancellationToken.None);
            var b = fixture.AddDocument(new SongDocument { Notes = "456" }, "Queue B", "", "Ноты", null, CancellationToken.None);
            var c = fixture.AddDocument(new SongDocument { Notes = "789" }, "Queue C", "", "Ноты", null, CancellationToken.None);
            Set(form, "playlistLibrary", fixture); Set(form, "playlistWorkspace", pending);
            Set(form, "activePlaylistOrder", null); Set(form, "capturedPlaylistSingle", false); Set(form, "capturedPlaylistRepeat", PlaylistRepeatMode.None);
            tab.SelectedTab = Field<TabPage>(form, "MainTabPage");
            search.Text = ""; sort.SelectedIndex = 0;
            Call(form, "RefreshCollectionChoices"); Call(form, "RefreshPlaylistSongsList"); AwaitView(form);
            SelectLibraryTab3180(form, 0);
            var list = Field<ListBox>(form, "PlaylistSongsListBox"); list.ClearSelected(); list.SetSelected(0, true); list.SetSelected(1, true);
            NeonUiTestRoutes3180.ClickPreservedCommand(form, 14);
            Pump(Field<Task>(form, "playlistQueueMutation3140"));
            SelectLibraryTab3180(form, 2);
            var queueList = Field<ListBox>(form, "neonQueueList3180"); CatalogUi3180Fixture.Reach(queueList);
            check(pending.PendingQueue3140.Next.SequenceEqual(new[] { a.Id, b.Id })
                && NeonUiTestRoutes3180.FullyVisible(queueList)
                && queueList.Items.Cast<PlaylistQueueDisplayRow3140>().Select(row => row.Row.Id).SequenceEqual(new[] { a.Id, b.Id }),
                "3140 the real multi-selection action queues the whole ordered selection and the visible Queue tab shows those exact entries");
            SelectLibraryTab3180(form, 0);

            var accepted = new PlaylistPlaybackOrder(new[] { a.Id, b.Id, c.Id }, a.Id, PlaylistRepeatMode.None, false);
            accepted.QueueNextBatch3140(new[] { b.Id, c.Id }); pending.QueueNextBatch3140(new[] { b.Id, c.Id });
            Set(form, "activePlaylistOrder", accepted);
            var first = (PlaylistQueueDisplay3140)Call(form, "CapturePlaylistQueueDisplay3140");
            check(ReferenceEquals(first, Call(form, "CapturePlaylistQueueDisplay3140")),
                "3140 an unchanged live queue reuses its presentation instead of rebuilding rows on each refresh");
            pending.SaveSession(new PlaylistSessionState { Revision = 3, Search = "cursor", PositionMs = 234 });
            check(ReferenceEquals(first, Call(form, "CapturePlaylistQueueDisplay3140")),
                "3140 a saved cursor/search session does not invalidate the queue's cached presentation");
            NeonUiTestRoutes3180.ClickPreservedCommand(form, 17);
            Wait(() => Field<PlaylistQueueWindow3140>(form, "playlistQueueWindow3140")?.Visible == true);
            window = Field<PlaylistQueueWindow3140>(form, "playlistQueueWindow3140");
            Application.DoEvents(); window.RefreshSnapshot();
            var rows = Find<ListBox>(window, "QueueRows3140");
            rows.SelectedIndex = 2; int selected = rows.SelectedIndex;
            window.RefreshSnapshot();
            check(window.Visible && window.Owner == form && rows.SelectedIndex == selected && rows.Items.Count == accepted.Remaining.Length,
                "3140 the owned modeless queue window remains live and preserves an unchanged selection");
            accepted.Advance(false); window.RefreshSnapshot();
            check(((PlaylistQueueDisplayRow3140)rows.Items[0]).Row.Id == b.Id
                && ((PlaylistQueueDisplayRow3140)rows.Items[0]).Row.Part == PlaylistQueuePart3140.Current
                && rows.SelectedItems.Cast<PlaylistQueueDisplayRow3140>().Any(row => row.Row.Id == c.Id && row.Row.IsTemporary),
                "3140 a controlled song transition updates the current row and preserves another selected addition by its stable key");
            Pump((Task)Call(form, "RemoveTemporaryQueueEntries3140Async", new object[] { new[] { c.Id } })); window.RefreshSnapshot();
            check(accepted.Current == b.Id && accepted.Next == b.Id && accepted.Remaining.SequenceEqual(new[] { b.Id, b.Id, c.Id })
                && fixture.Entries.Select(entry => entry.Id).SequenceEqual(new[] { a.Id, b.Id, c.Id }),
                "3140 removing a displayed addition leaves the current song and original collection occurrences intact");

            search.Text = "no matching title"; AwaitView(form);
            check(Field<Control>(form, "playlistEmptyHost3140").Visible
                && Field<Button>(form, "playlistEmptyAction3140").Text == "Сбросить поиск"
                && Field<Button>(form, "playlistSearchReset3140").Enabled,
                "3140 no-result library search exposes an actionable empty state and a clear button");
            Field<Button>(form, "playlistEmptyAction3140").PerformClick(); AwaitView(form);
            check(search.Text == "" && list.Items.Count == 3 && ReferenceEquals(accepted, Field<PlaylistPlaybackOrder>(form, "activePlaylistOrder")),
                "3140 resetting local search restores library rows without replacing the accepted playback queue");
            search.Text = "Queue B"; AwaitView(form);
            typeof(Control).GetMethod("OnKeyDown", Private).Invoke(search, new object[] { new KeyEventArgs(Keys.Escape) }); AwaitView(form);
            check(search.Text == "" && list.Items.Count == 3, "3140 Escape in local search clears the query without navigating away from Studio");

            foreach (Size size in new[] { new Size(560, 440), new Size(760, 600) })
            {
                window.Size = size; window.PerformLayout(); Application.DoEvents();
                var buttons = new[] { Find<Button>(window, "QueueRemoveSelected3140"), Find<Button>(window, "QueueClear3140"), Find<Button>(window, "QueueClose3140") };
                bool fit = rows.Height > rows.ItemHeight * 2 && buttons.All(button => button.Visible && button.Parent.ClientRectangle.Contains(button.Bounds));
                for (int i = 0; i < buttons.Length; i++) for (int j = i + 1; j < buttons.Length; j++) fit &= !buttons[i].Bounds.IntersectsWith(buttons[j].Bounds);
                check(fit, "3140 visible queue rows and action buttons remain within their layout at requested " + size.Width + "×" + size.Height
                    + "; actual=" + window.Size + ", client=" + window.ClientSize + ", minimum=" + window.MinimumSize
                    + ", rows=" + rows.Bounds + ", rowHeight=" + rows.ItemHeight
                    + ", actions=" + string.Join(" | ", buttons.Select(button => button.Name + " " + button.Bounds + " parent=" + button.Parent.ClientRectangle)));
                if (output != null)
                {
                    using (var bitmap = new Bitmap(window.ClientSize.Width, window.ClientSize.Height))
                    using (var graphics = Graphics.FromImage(bitmap))
                    {
                        graphics.CopyFromScreen(window.PointToScreen(Point.Empty), Point.Empty, bitmap.Size);
                        bitmap.Save(Path.Combine(output, "playlist-queue-request" + size.Width + "x" + size.Height + "-native.png"),
                            System.Drawing.Imaging.ImageFormat.Png);
                    }
                }
            }
            check(Autoplayer.CurrentNotation == document && Autoplayer.OutputRoute == route && !Autoplayer.IsPlaying,
                "3140 library search and queue inspection/removal do not change the document, output route, or start playback");
        }
        finally
        {
            window?.Dispose(); Set(form, "playlistQueueWindow3140", null);
            Pump(Field<Task>(form, "playlistQueueMutation3140"));
            Set(form, "playlistLibrary", library); Set(form, "playlistWorkspace", workspace); Set(form, "activePlaylistOrder", order);
            Set(form, "capturedPlaylistSingle", single); Set(form, "capturedPlaylistRepeat", repeat);
            search.Text = previousSearch; sort.SelectedIndex = previousSort;
            Call(form, "RefreshCollectionChoices"); Call(form, "RefreshPlaylistSongsList"); AwaitView(form);
            RestoreLibraryState3180(form, previousLibraryOpen, previousLibraryTab);
            Set(form, "playlistSessionRestoring", restoring); if (timerEnabled) timer.Start(); else timer.Stop();
            tab.SelectedTab = previousTab;
            Directory.Delete(root, true);
        }
    }

    private static void CheckEmptyPlaylistLayout3170(GraphicalUserInterface form, Action<bool, string> check, string output)
    {
        int priorScale = StudioTheme.TextScalePercent; bool priorCompact = StudioTheme.Compact;
        Size priorClient = form.ClientSize, priorMinimum = form.MinimumSize;
        Point priorLocation = form.Location; FormWindowState priorWindowState = form.WindowState;
        double priorRatio = Field<double>(form, "savedPlaylistPaneRatio");
        bool priorRestoringPane = Field<bool>(form, "restoringPane");
        bool priorLibraryOpen = Field<bool>(form, "neonLibraryOpen3180");
        int priorLibraryTab = Field<StudioSegment3180>(form, "neonLibraryTabs3180").SelectedIndex;
        Control priorActive = form.ActiveControl;
        var host = Field<TableLayoutPanel>(form, "playlistEmptyHost3140");
        var label = Field<Label>(form, "playlistEmptyState");
        var action = Field<Button>(form, "playlistEmptyAction3140");
        var scrolls = new System.Collections.Generic.List<Tuple<ScrollableControl, Point>>();
        for (Control parent = host; parent != null; parent = parent.Parent)
        {
            var scroll = parent as ScrollableControl;
            if (scroll != null && scroll.AutoScroll) scrolls.Add(Tuple.Create(scroll, scroll.AutoScrollPosition));
        }
        try
        {
            form.WindowState = FormWindowState.Normal; form.MinimumSize = Size.Empty;
            Set(form, "restoringPane", true);
            foreach (int percent in new[] { 100, 125 })
            foreach (Size size in new[] { new Size(1180, 720), new Size(1008, 601) })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Compact = false;
                StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
                form.ClientSize = size;
                foreach (var entry in scrolls) entry.Item1.AutoScrollPosition = Point.Empty;
                SettleEmptyLayout3170(form);
                SelectLibraryTab3180(form, 0);
                host.AutoScrollPosition = Point.Empty; SettleEmptyLayout3170(form);
                // R2 presents the real library as a drawer at narrow widths.
                // Open that surface before reaching its actual scrollable content;
                // scrolling a hidden legacy pane cannot expose the empty state.
                CatalogUi3180Fixture.Reach(label);
                SettleEmptyLayout3170(form);
                host.AutoScrollPosition = Point.Empty; SettleEmptyLayout3170(form);
                Size textSize;
                using (Graphics graphics = label.CreateGraphics())
                {
                    TextFormatFlags flags = TextFormatFlags.WordBreak | TextFormatFlags.TextBoxControl;
                    if (!label.UseMnemonic) flags |= TextFormatFlags.NoPrefix;
                    textSize = TextRenderer.MeasureText(graphics, label.Text, label.Font,
                        new Size(Math.Max(1, label.ClientSize.Width - label.Padding.Horizontal), int.MaxValue), flags);
                }
                string scenario = size.Width + "x" + size.Height + "-text" + percent;
                string geometry = "; host=" + host.ClientSize + ", display=" + host.DisplayRectangle
                    + ", minimum=" + host.AutoScrollMinSize + ", scroll=" + host.AutoScrollPosition
                    + ", label=" + label.Bounds + ", text=" + textSize + ", action=" + action.Bounds;
                bool captionFits = form.ClientSize == size && StudioTheme.TextScalePercent == percent
                    && Field<PlaylistLibrary>(form, "playlistLibrary").EntryCount == 0
                    && host.Visible && label.Visible && host.AutoScrollPosition == Point.Empty
                    && label.Text.Contains("Здесь будет ваша музыка")
                    && label.Top >= host.Padding.Top && label.Left >= 0 && label.Right <= host.ClientSize.Width
                    && label.ClientSize.Height >= textSize.Height + label.Padding.Vertical
                    && VisibleSlice3170(label, new Rectangle(0, 0, label.Width, Math.Min(label.Height, label.Font.Height)));
                check(captionFits, "3170 empty playlist keeps its complete measured caption below the toolbar at " + scenario + geometry);
                if (output != null)
                {
                    using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
                    using (var graphics = Graphics.FromImage(bitmap))
                    {
                        graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, bitmap.Size);
                        bitmap.Save(Path.Combine(output, "playlist-empty-" + scenario + ".png"), System.Drawing.Imaging.ImageFormat.Png);
                    }
                }
                CatalogUi3180Fixture.Reach(action);
                SettleEmptyLayout3170(form);
                check(action.Visible && action.Enabled && action.Text == "Добавить файлы…"
                    && VisibleSlice3170(action, new Rectangle(Point.Empty, action.Size)),
                    "3170 empty playlist AddFiles has a fully reachable hit target after scrolling at " + scenario
                    + "; action=" + action.Bounds + ", host=" + host.ClientSize + ", scroll=" + host.AutoScrollPosition);
            }
        }
        finally
        {
            StudioTheme.SetTextScale(priorScale); StudioTheme.Compact = priorCompact;
            StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            form.MinimumSize = Size.Empty; form.ClientSize = priorClient; form.Location = priorLocation;
            Set(form, "savedPlaylistPaneRatio", priorRatio); Call(form, "RestoreWorkspaceSplitter");
            form.MinimumSize = priorMinimum; form.WindowState = priorWindowState;
            RestoreLibraryState3180(form, priorLibraryOpen, priorLibraryTab);
            SettleEmptyLayout3170(form);
            foreach (var entry in scrolls)
                if (!entry.Item1.IsDisposed) entry.Item1.AutoScrollPosition = new Point(-entry.Item2.X, -entry.Item2.Y);
            Set(form, "restoringPane", priorRestoringPane);
            if (priorActive != null && !priorActive.IsDisposed && priorActive.CanFocus) priorActive.Focus();
        }
    }

    private static bool VisibleSlice3170(Control control, Rectangle bounds)
    {
        if (!control.Visible || bounds.Width <= 0 || bounds.Height <= 0) return false;
        Rectangle screen = control.RectangleToScreen(bounds);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
            if (!parent.Visible || !parent.RectangleToScreen(parent.ClientRectangle).Contains(screen)) return false;
        return Screen.FromControl(control).Bounds.Contains(screen);
    }

    private static void SettleEmptyLayout3170(Control form)
    { for (int pass = 0; pass < 3; pass++) { form.PerformLayout(); Application.DoEvents(); } }

    private static void SelectLibraryTab3180(GraphicalUserInterface form, int index)
    {
        NeonUiTestRoutes3180.ShowLibrary(form);
        var tabs = Field<StudioSegment3180>(form, "neonLibraryTabs3180"); CatalogUi3180Fixture.Reach(tabs);
        if (!NeonUiTestRoutes3180.FullyVisible(tabs) || !tabs.Enabled)
            throw new InvalidOperationException("The actual library tabs are not reachable.");
        tabs.SelectItem(index); Pump(Field<Task>(form, "playlistViewChangeTask")); AwaitView(form);
        SettleEmptyLayout3170(form);
    }

    private static void RestoreLibraryState3180(GraphicalUserInterface form, bool open, int index)
    {
        Field<StudioSegment3180>(form, "neonLibraryTabs3180").SelectItem(index);
        Pump(Field<Task>(form, "playlistViewChangeTask")); AwaitView(form);
        Set(form, "neonLibraryOpen3180", open); Call(form, "ArrangeNeonStudio3180");
        SettleEmptyLayout3170(form);
    }

    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, Private).GetValue(value); }
    private static void Set(object value, string name, object data) { value.GetType().GetField(name, Private).SetValue(value, data); }
    private static object Call(object value, string name, params object[] args)
    {
        try { return value.GetType().GetMethod(name, Private).Invoke(value, args); }
        catch (TargetInvocationException error) { throw error.InnerException; }
    }
    private static T Find<T>(Control root, string name) where T : Control
    { return root.Controls.Find(name, true).OfType<T>().Single(); }
    private static void AwaitView(GraphicalUserInterface form)
    { Wait(() => form.PendingPlaylistView311.IsCompleted && !Field<bool>(form, "playlistQueryPending311")); form.PendingPlaylistView311.GetAwaiter().GetResult(); }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void Wait(Func<bool> ready)
    {
        var watch = Stopwatch.StartNew();
        while (!ready()) { if (watch.ElapsedMilliseconds > 15000) throw new TimeoutException("Controlled library UI action timed out."); Application.DoEvents(); Thread.Sleep(5); }
        Application.DoEvents();
    }
}
