using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

// All fourteen application-owned inline window factories. Open their actual
// production paths, inspect minimum and normal geometry, then cancel. Synthetic
// library data stays in a private temporary tree; no save/download/play action
// is accepted and no native Windows file/colour chooser is opened.
internal static class StudioInlineDialogs3163GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;

    internal static void Run(GraphicalUserInterface owner, Action<bool, string> check)
    {
        int previousScale = StudioTheme.TextScalePercent; bool previousDensity = StudioTheme.Compact;
        var oldLibrary = Field<PlaylistLibrary>(owner, "playlistLibrary");
        var oldWorkspace = Field<PlaylistWorkspace>(owner, "playlistWorkspace");
        var tabs = Field<TabControl>(owner, "tabControl1"); TabPage oldTab = tabs.SelectedTab;
        string root = Path.Combine(Path.GetTempPath(), "pianino-inline3163-" + Guid.NewGuid().ToString("N"));
        long revision = Autoplayer.CurrentDocumentRevision;
        string document = Json(Autoplayer.CaptureDocument());
        int importCalls = 0, audioCalls = 0;
        var oldImporter = Field<Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>>(owner, "onlineQueueImporter");
        var list = Field<ListView>(owner, "onlineSongs");
        ListViewItem[] oldRows = list.Items.Cast<ListViewItem>().ToArray();
        try
        {
            Directory.CreateDirectory(root);
            var library = new PlaylistLibrary(root);
            var entry = library.AddDocument(new SongDocument { Notes = "a s d", NormalDelayMs = 170 },
                "Синтетическая композиция", "", "Ноты", null, CancellationToken.None);
            var workspace = new PlaylistWorkspace(root);
            string collection = workspace.Create("Проверка диалогов", new[] { entry.Id });
            Set(owner, "playlistLibrary", library); Set(owner, "playlistWorkspace", workspace);
            Call(owner, "RefreshCollectionChoices"); Call(owner, "RefreshPlaylistSongsList");
            Call(owner, "SelectPlaylistId", entry.Id);
            Pump(Field<Task>(owner, "playlistViewChangeTask"));
            Pump((Task)Call(owner, "EnsureOnlineQueueAsync"));
            Field<System.Windows.Forms.Timer>(owner, "onlineQueueTimer").Stop();
            Set(owner, "onlineQueueImporter", (Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>)((uri, title, token) =>
            { importCalls++; throw new InvalidOperationException("Cancelling a dialog cannot download a composition."); }));
            var queue = Field<CatalogDownloadQueue>(owner, "onlineDownloadQueue");
            string queueBefore = Json(queue.Snapshot);
            var catalogItem = new OnlineSequencerCatalogItem { Id = 735931, Title = "Синтетическая композиция", Author = "Проверка" };
            list.Items.Clear(); list.Items.Add(new ListViewItem(new[] { catalogItem.Title, catalogItem.Author, "0:01", "3", "0" }) { Tag = catalogItem });

            StudioTheme.Compact = false;
            foreach (int percent in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Apply(owner); Call(owner, "ApplyStudioDensity39");
                tabs.SelectedTab = Field<TabPage>(owner, "MainTabPage");
                InspectModal(owner, "about", percent, () => Call(owner, "ShowStudioAbout39"), check);
                InspectModal(owner, "composition-settings", percent, () => Call(owner, "OpenCompositionSettings311Async"), check);
                InspectModal(owner, "preview-issue-details", percent,
                    () => Call(owner, "ShowConvenienceIssue3130", "Прослушивание", UserFacingIssue3130.Describe("preview", "Синтетическая подробная причина ошибки звука.")), check);
                InspectModal(owner, "playback-details", percent, () => Call(owner, "OpenPlaybackDetails"), check);
                object name = InspectModal(owner, "metadata-text", percent,
                    () => Call(owner, "RequestMetadataText", "Название композиции", "Синтетическая композиция", 512, "Название"), check);
                check(name == null, "metadata-text " + percent + "%: Cancel returns no requested metadata change");
                object collectionName = InspectModal(owner, "collection-name", percent,
                    () => typeof(GraphicalUserInterface).GetMethod("RequestCollectionName", BindingFlags.NonPublic | BindingFlags.Static)
                        .Invoke(null, new object[] { owner, "Название подборки", "Синтетическая подборка" }), check);
                check(collectionName == null, "collection-name " + percent + "%: Cancel returns no requested collection change");
                Call(owner, "SelectPlaylistId", entry.Id);
                InspectModal(owner, "collection-membership", percent, () => Call(owner, "ChooseCollectionMembershipAsync", false), check);
                InspectModal(owner, "collection-transfer", percent, () => Call(owner, "TransferPlaylist39Async"), check);
                InspectModal(owner, "batch-titles", percent, () => Call(owner, "RenamePlaylistBatch39Async", (object)new[] { entry }), check);
                InspectModal(owner, "duplicate-report", percent, () => Call(owner, "FindPlaylistDuplicatesAsync"), check);

                tabs.SelectedTab = Field<TabPage>(owner, "MidiFilesTabPage"); Application.DoEvents();
                Call(owner, "SetOnlineStatus", "Синтетическая подробная причина ошибки каталога.", true);
                InspectModal(owner, "catalog-details", percent, () => Call(owner, "ShowOnlineStatusDetails"), check);
                list.Items[0].Selected = true; list.Items[0].Focused = true;
                InspectModal(owner, "download-target", percent, () => Call(owner, "EnqueueOnlineSelectionAsync"), check);
                Call(owner, "ShowOnlineQueueWindow");
                var downloadWindow = Field<Form>(owner, "onlineQueueWindow");
                check(downloadWindow != null && downloadWindow.Visible, "download-queue " + percent + "%: actual modeless window opens");
                if (downloadWindow != null && downloadWindow.Visible)
                { InspectGeometry(downloadWindow, "download-queue", percent, check); downloadWindow.Close(); }

                using (var music = new MusicWorkspaceForm(MusicWorkspaceData.Prepare(new SongDocument
                    { Notes = "a s d", NormalDelayMs = 170 }, CancellationToken.None),
                    () => { audioCalls++; throw new InvalidOperationException("Track-preset dialog cannot start audio."); }, true, CancellationToken.None))
                {
                    music.Show(owner); Application.DoEvents();
                    InspectGeometry(music, "music-workspace", percent, check);
                    InspectModal(music, "track-preset-name", percent, () => Call(music, "SaveCurrentTrackPreset"), check);
                    check(Field<List<MusicTrackPreset>>(music, "trackPresets").Count == 0,
                        "track-preset-name " + percent + "%: Cancel leaves the music draft's presets unchanged");
                    music.Close();
                }
                check(library.Entries.Length == 1 && library.Entries[0].Title == entry.Title
                    && workspace.Snapshot.Collections.Single(item => item.Id == collection).EntryIds.SequenceEqual(new[] { entry.Id })
                    && Json(queue.Snapshot) == queueBefore,
                    "inline dialogs " + percent + "%: cancelling preserves library titles, collection membership and download queue");
            }
            check(Autoplayer.CurrentDocumentRevision == revision && Json(Autoplayer.CaptureDocument()) == document
                && !Autoplayer.IsPlaying && importCalls == 0 && audioCalls == 0,
                "all fourteen inline windows preserve the current composition and start no downloads, audio or gameplay");
        }
        finally
        {
            Field<System.Windows.Forms.Timer>(owner, "playlistSessionTimer").Stop();
            Pump(Field<Task>(owner, "playlistSessionSaveTask"));
            Set(owner, "onlineQueueImporter", oldImporter);
            list.Items.Clear(); list.Items.AddRange(oldRows);
            Set(owner, "playlistLibrary", oldLibrary); Set(owner, "playlistWorkspace", oldWorkspace);
            Call(owner, "RefreshCollectionChoices"); Call(owner, "RefreshPlaylistSongsList");
            Field<System.Windows.Forms.Timer>(owner, "playlistSessionTimer").Stop();
            StudioTheme.SetTextScale(previousScale); StudioTheme.Compact = previousDensity;
            StudioTheme.Apply(owner); Call(owner, "ApplyStudioDensity39"); tabs.SelectedTab = oldTab;
            if (Directory.Exists(root)) Directory.Delete(root, true);
        }
    }

    private static object InspectModal(Form owner, string scenario, int percent, Func<object> open, Action<bool, string> check)
    {
        bool opened = false; Exception failure = null;
        using (var timer = new System.Windows.Forms.Timer { Interval = 20 })
        {
            timer.Tick += (sender, args) =>
            {
                var dialog = Application.OpenForms.Cast<Form>().FirstOrDefault(form => form != owner && form.Modal);
                if (dialog == null) return;
                timer.Stop(); opened = true;
                try { InspectGeometry(dialog, scenario, percent, check); }
                catch (Exception error) { failure = error; }
                finally { dialog.DialogResult = DialogResult.Cancel; dialog.Close(); }
            };
            timer.Start(); object result = open();
            Pump(result as Task); timer.Stop();
            check(opened, scenario + " " + percent + "%: the actual production modal opens and is cancelled");
            if (failure != null) throw new InvalidOperationException(scenario + " geometry fixture failed.", failure);
            return result;
        }
    }

    internal static void InspectGeometry(Form dialog, string scenario, int percent, Action<bool, string> check)
    {
        Size normal = dialog.Size;
        if (scenario == "diagnostics")
        {
            var advanced = dialog.Controls.Find("DiagnosticsAdvanced3174", true).Single();
            if (!advanced.Visible) ((Button)dialog.Controls.Find("DiagnosticsDetailsToggle3174", true).Single()).PerformClick();
        }
        foreach (bool minimum in new[] { true, false })
        {
            dialog.Size = minimum ? dialog.MinimumSize : normal;
            for (int pass = 0; pass < 4; pass++) { dialog.PerformLayout(); Application.DoEvents(); }
            string label = scenario + " " + percent + "% " + (minimum ? "minimum" : "normal");
            StudioButton[] buttons = Descendants(dialog).OfType<StudioButton>().Where(button => button.Visible).ToArray();
            foreach (var button in buttons)
            {
                using (var graphics = button.CreateGraphics())
                {
                    var content = button.GetContentLayout3151(graphics);
                    bool wrap = button.WrapCaption || button.Text.IndexOfAny(new[] { '\r', '\n' }) >= 0;
                    var measured = TextRenderer.MeasureText(graphics, button.Text, button.Font,
                        new Size(wrap ? Math.Max(1, content.TextBounds.Width) : int.MaxValue, int.MaxValue),
                        TextFormatFlags.NoPrefix | (wrap ? TextFormatFlags.WordBreak : TextFormatFlags.SingleLine));
                    bool fits = measured.Width <= content.TextBounds.Width && measured.Height <= content.TextBounds.Height;
                    check(fits, label + ": complete caption " + button.Text
                        + (fits ? "" : "; measured=" + measured + ", text=" + content.TextBounds + ", button=" + button.Bounds));
                }
                bool contained = ContainedUntilScroll(button);
                check(contained, label + ": complete action hit target " + button.Text
                    + (contained ? "" : "; parent=" + button.Parent.ClientRectangle + ", button=" + button.Bounds));
            }
            if (scenario == "execution-profile")
            {
                var introduction = dialog.Controls.Find("ExecutionProfileIntroduction3163", true).OfType<Label>().Single();
                using (var graphics = introduction.CreateGraphics())
                {
                    Size measured = TextRenderer.MeasureText(graphics, introduction.Text, introduction.Font,
                        new Size(Math.Max(1, introduction.ClientSize.Width - introduction.Padding.Horizontal), int.MaxValue),
                        TextFormatFlags.WordBreak | TextFormatFlags.TextBoxControl | TextFormatFlags.NoPrefix);
                    bool complete = introduction.Text.EndsWith("совпадающего инструмента и раскладки.", StringComparison.Ordinal)
                        && measured.Height <= introduction.ClientSize.Height - introduction.Padding.Vertical
                        && introduction.Parent.ClientRectangle.Contains(introduction.Bounds);
                    check(complete, label + ": the complete profile introduction wraps inside its actual label, including the final instrument/layout condition"
                        + (complete ? "" : "; measured=" + measured + "; label=" + introduction.Bounds));
                }
            }
            if (scenario == "diagnostics")
            {
                foreach (string name in new[] { "DiagnosticsRunActions3163", "DiagnosticsPrimaryActions3174" })
                {
                    var row = (ScrollableControl)dialog.Controls.Find(name, true).Single();
                    bool complete = !row.AutoScroll && !row.HorizontalScroll.Visible && !row.VerticalScroll.Visible
                        && row.Parent.ClientRectangle.Contains(row.Bounds)
                        && row.Controls.Cast<Control>().Where(control => control.Visible).All(control => row.ClientRectangle.Contains(control.Bounds));
                    check(complete, label + ": " + name + " shows complete action targets without internal horizontal or vertical scrollbars"
                        + (complete ? "" : "; row=" + row.Bounds + "; H=" + row.HorizontalScroll.Visible + "; V=" + row.VerticalScroll.Visible));
                }
            }
            check(dialog.Visible && dialog.ClientSize.Width > 0 && dialog.ClientSize.Height > 0
                && (buttons.Length != 0 || Descendants(dialog).OfType<TextBoxBase>().Any(text => text.Visible && text.ReadOnly && !string.IsNullOrEmpty(text.Text))),
                label + ": window exposes its actions or a readable report without starting another workflow");
        }
    }

    private static bool ContainedUntilScroll(Control control)
    {
        Rectangle screen = control.RectangleToScreen(control.ClientRectangle);
        for (Control parent = control.Parent; parent != null; parent = parent.Parent)
        {
            var scrolling = parent as ScrollableControl;
            if (scrolling != null && scrolling.AutoScroll) return true;
            if (!parent.RectangleToScreen(parent.ClientRectangle).Contains(screen)) return false;
            if (parent is Form) break;
        }
        return true;
    }
    private static void Pump(Task task)
    {
        if (task == null) return;
        var watch = Stopwatch.StartNew();
        while (!task.IsCompleted)
        {
            if (watch.Elapsed > TimeSpan.FromSeconds(15)) throw new TimeoutException("Inline dialog fixture operation did not complete.");
            Application.DoEvents(); Thread.Sleep(1);
        }
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
    private static string Json(object value) { return new JavaScriptSerializer().Serialize(value); }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] arguments)
    {
        try { return target.GetType().GetMethod(name, Private).Invoke(target, arguments); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
}
