using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal static class CatalogBrowsing310GuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-browsing310-" + Guid.NewGuid().ToString("N"));
        string priorProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        var priorDocument = Autoplayer.CaptureDocument();
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        var priorBrowser = VirtualPianoImporter.BrowserHtmlFetcher;
        GraphicalUserInterface form = null;
        try
        {
            string legacy = Path.Combine(root, "empty-legacy"); Directory.CreateDirectory(legacy);
            var library = new PlaylistLibrary(root, legacy);
            var a = library.AddDocument(new SongDocument { Notes = "123" }, "A", "", "Ноты", null, CancellationToken.None);
            var b = library.AddDocument(new SongDocument { Notes = "456" }, "B", "", "Ноты", null, CancellationToken.None);
            var c = library.AddDocument(new SongDocument { Notes = "789" }, "C", "", "Ноты", null, CancellationToken.None);
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", root);
            settings.DraftNotation = ""; Autoplayer.RestoreDocument(new SongDocument());
            form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose();
            Set(form, "onlineAutomaticEnabled", false); form.Show(); Application.DoEvents();
            Call(form, "SelectPlaylistId", a.Id);
            Call(form, "CapturePlaylistPlaybackSnapshot");
            Set(form, "isPlaylistPlaying", true); Call(form, "SetDocumentBusyControls");
            var order = Field<PlaylistPlaybackOrder>(form, "activePlaylistOrder");
            var search = Field<TextBox>(form, "playlistSearch"); var sort = Field<ComboBox>(form, "playlistSort");
            search.Text = "B"; sort.SelectedIndex = 1; Application.DoEvents();
            check(search.Enabled && sort.Enabled && Field<ListBox>(form, "PlaylistSongsListBox").Items.Count == 1
                && order.Current == a.Id && order.Remaining.SequenceEqual(new[] { a.Id, b.Id, c.Id }),
                "library search and sorting during the focus countdown do not replace the queue captured by Play");
            Call(form, "SelectPlaylistId", b.Id);
            Pump((Task)Call(form, "ChangeSelectedQueueTailAsync", false));
            check(order.Remaining.SequenceEqual(new[] { a.Id, c.Id, b.Id }),
                "the explicit append-to-end action changes only the running queue while browsing a filtered library");
            search.Clear(); Call(form, "SelectPlaylistId", c.Id);
            Pump((Task)Call(form, "ChangeSelectedQueueTailAsync", true));
            check(order.Current == a.Id && order.Remaining.SequenceEqual(new[] { a.Id, b.Id })
                && Field<PlaylistLibrary>(form, "playlistLibrary").Find(c.Id) != null,
                "removing a selected future queue item preserves the playing item and the saved library song");
            var list = Field<ListBox>(form, "PlaylistSongsListBox"); list.ClearSelected();
            for (int i = 0; i < list.Items.Count; i++)
            {
                string id = Field<PlaylistEntry>(list.Items[i], "Entry").Id;
                if (id == b.Id || id == c.Id) list.SetSelected(i, true);
            }
            Pump((Task)Call(form, "FlushPlaylistSessionAsync"));
            int queueWrites = 0;
            Set(form, "playlistWorkspace", new PlaylistWorkspace(root, () => { if (++queueWrites > 1) throw new IOException("A second selected-item commit must not occur"); }));
            Pump((Task)Call(form, "ChangeSelectedQueueTailAsync", false));
            check(queueWrites == 1 && order.Remaining.SequenceEqual(new[] { a.Id, b.Id, c.Id })
                && new PlaylistWorkspace(root).Snapshot.QueueAtEnd.SequenceEqual(new[] { b.Id, c.Id }),
                "multi-selection tail action uses one persistence commit before updating the entire live queue");
            byte[] queueBeforeFailure = File.ReadAllBytes(Path.Combine(root, "workspace.json"));
            Set(form, "playlistWorkspace", new PlaylistWorkspace(root, () => { throw new IOException("Injected queue batch failure"); }));
            Pump((Task)Call(form, "ChangeSelectedQueueTailAsync", true));
            check(order.Remaining.SequenceEqual(new[] { a.Id, b.Id, c.Id })
                && File.ReadAllBytes(Path.Combine(root, "workspace.json")).SequenceEqual(queueBeforeFailure),
                "failed multi-selection removal keeps the live playback queue and persisted queue unchanged together");
            Set(form, "playlistWorkspace", new PlaylistWorkspace(root));
            Set(form, "isPlaylistPlaying", false); Call(form, "ClearPlaylistPlaybackSnapshot"); Call(form, "SetDocumentBusyControls");
            var scope = Field<ComboBox>(form, "studioExecutionScope");
            scope.SelectedIndex = 2; Call(form, "RefreshUnifiedRepeatControl");
            var repeat = Field<ComboBox>(form, "unifiedRepeatControl");
            var playbackOptions = Field<Button>(form, "studioPlaybackOptions3150");
            var partMenu = NeonUiTestRoutes3180.OpenPartMenu(form);
            var options = partMenu.Items["NeonExecutionOptions3180"];
            options.PerformClick(); Application.DoEvents();
            var executionMenu = playbackOptions.ContextMenuStrip;
            var repeatList = executionMenu.Items.OfType<ToolStripMenuItem>().Single(item => item.Text == "Повтор списка");
            check(options.Enabled && executionMenu.Visible && repeatList.Available && repeatList.Enabled
                && repeat.Items.Count == 3 && repeat.Items[2].ToString() == "Повтор списка"
                && !repeat.Visible && !Field<ComboBox>(form, "playlistRepeat").Visible && !playbackOptions.Visible,
                "the visible part action opens real execution/repeat options while established controllers remain parked");
            repeatList.PerformClick(); executionMenu.Close(); partMenu.Close();
            Pump(Field<Task>(form, "importTask"));
            check(new PlaylistLibrary(root).Repeat == "All", "user-confirmed repeat-list selection persists through the existing playlist transaction");
            partMenu = NeonUiTestRoutes3180.OpenPartMenu(form); partMenu.Items["NeonExecutionOptions3180"].PerformClick(); Application.DoEvents();
            repeatList = executionMenu.Items.OfType<ToolStripMenuItem>().Single(item => item.Text == "Повтор списка");
            check(executionMenu.Visible && repeatList.Checked && playbackOptions.AccessibleDescription.Contains("Повтор списка"),
                "the actual execution menu publishes the committed repeat-list choice with its native checked state");
            executionMenu.Close(); partMenu.Close();
            scope.SelectedIndex = 0; Call(form, "RefreshUnifiedRepeatControl");
            check(repeat.Items.Count == 2 && repeat.Items[1].ToString() == "Повтор композиции",
                "changing the execution scope exposes only repeat modes that apply to the current action");
        }
        finally
        {
            if (form != null)
            {
                Set(form, "isPlaylistPlaying", false); Call(form, "ClearPlaylistPlaybackSnapshot");
                if (!form.IsDisposed) { form.Close(); PumpUntil(() => form.IsDisposed, "closing browsing fixture"); }
            }
            Autoplayer.RestoreDocument(priorDocument); VirtualPianoImporter.BrowserHtmlFetcher = priorBrowser;
            foreach (var entry in savedSettings) entry.Key.SetValue(settings, entry.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", priorProfile);
            if (Directory.Exists(root)) Directory.Delete(root, true);
        }
    }
    private static void Pump(Task task)
    { if (task == null) return; PumpUntil(() => task.IsCompleted, "library operation"); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void PumpUntil(Func<bool> complete, string description)
    { var watch = Stopwatch.StartNew(); while (!complete()) { if (watch.Elapsed.TotalSeconds > 15) throw new TimeoutException(description); Application.DoEvents(); Thread.Sleep(1); } }
    private static T Field<T>(object owner, string name)
    { return (T)owner.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(owner); }
    private static void Set(object owner, string name, object value)
    { owner.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(owner, value); }
    private static object Call(object owner, string name, params object[] args)
    {
        try { return owner.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(owner, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
}
