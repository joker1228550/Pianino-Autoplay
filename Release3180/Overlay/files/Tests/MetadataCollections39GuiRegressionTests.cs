using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

internal static class MetadataCollections39GuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string folder = Path.Combine(Path.GetTempPath(), "pianino-metadata39-ui-" + Guid.NewGuid().ToString("N"));
        string profile = Path.Combine(folder, "playlist"), emptyLegacy = Path.Combine(folder, "legacy");
        Directory.CreateDirectory(emptyLegacy);
        var library = new PlaylistLibrary(profile, emptyLegacy);
        var first = library.AddDocument(new SongDocument { Notes = "123" }, "Alpha", "https://onlinesequencer.net/1001", "Ноты", null, CancellationToken.None);
        var second = library.AddDocument(new SongDocument { Notes = "456" }, "Beta", "https://onlinesequencer.net/1002", "Ноты", null, CancellationToken.None);
        var third = library.AddDocument(new SongDocument { Notes = "789" }, "Gamma", "https://onlinesequencer.net/1003", "Ноты", null, CancellationToken.None);
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        string oldSettingsProfile = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        string oldOffline = Environment.GetEnvironmentVariable("PIANINO_OFFLINE_METADATA");
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var oldSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        var oldDocument = Autoplayer.CaptureDocument(); var oldSink = Autoplayer.KeyboardSink;
        var keyboard = new NoKeyboard(); GraphicalUserInterface form = null;
        try
        {
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", profile);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(folder, "settings"));
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            settings.DraftNotation = ""; Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = keyboard;
            form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose(); form.Show(); Application.DoEvents();
            library = Field<PlaylistLibrary>(form, "playlistLibrary");
            Autoplayer.RestoreDocument(new SongDocument { Notes = "1357" }); form.UpdateEverything();
            string original = Autoplayer.CurrentNotation;
            var list = Field<ListBox>(form, "PlaylistSongsListBox");
            check(list.SelectionMode == SelectionMode.MultiExtended && list.Items.Count == 3,
                "playlist supports selecting multiple stable entries for batch actions");
            list.ClearSelected(); list.SetSelected(0, true); list.SetSelected(1, true);
            Call(form, "RefreshPlaylistActionMenu"); Field<ToolStripMenuItem>(form, "playlistFavourite39").PerformClick(); Pump(Field<Task>(form, "importTask"));
            check(library.Find(first.Id).IsFavourite && library.Find(second.Id).IsFavourite && !library.Find(third.Id).IsFavourite
                && Autoplayer.CurrentNotation == original,
                "actual favourite context action updates every selected row without replacing the Studio document");
            var choice = Field<ComboBox>(form, "playlistCollectionChoice");
            SelectView(choice, "@favourite"); Pump(Field<Task>(form, "playlistViewChangeTask")); Pump(form.PendingPlaylistView311);
            check(list.Items.Count == 2 && new PlaylistWorkspace(profile).Snapshot.SmartFilter == "favourite",
                "favourites view filters the real list and persists its selected view");
            list.ClearSelected(); list.SetSelected(0, true); list.SetSelected(1, true);
            Call(form, "RefreshPlaylistActionMenu"); Field<ToolStripMenuItem>(form, "playlistVerified39").PerformClick(); Pump(Field<Task>(form, "importTask"));
            SelectView(choice, "@unchecked"); Pump(Field<Task>(form, "playlistViewChangeTask")); Pump(form.PendingPlaylistView311);
            check(list.Items.Count == 1 && list.Items[0].ToString().Contains("Gamma") && library.Find(first.Id).VerifiedInGame
                && library.Find(second.Id).VerifiedInGame && !library.Find(third.Id).VerifiedInGame,
                "only the explicit game-verification command changes the needs-check smart view");
            SelectView(choice, ""); Pump(Field<Task>(form, "playlistViewChangeTask")); Pump(form.PendingPlaylistView311);
            library.SetAnnotations(new[] { first.Id, second.Id }, tags: new[] { "Кино" }); Call(form, "RefreshPlaylistSongsList");
            Field<TextBox>(form, "playlistSearch").Text = "#кино";
            check(list.Items.Count == 2 && Autoplayer.CurrentNotation == original,
                "playlist search finds normalized tags without opening or modifying songs");
            Field<TextBox>(form, "playlistSearch").Clear();
            CheckLateStudioResult(form, folder, library, first, second, check);

            var workspace = Field<PlaylistWorkspace>(form, "playlistWorkspace");
            string collection = workspace.Create("Selected destination", new[] { third.Id });
            Pump(form.AddToCollectionAsync(first.Id, collection, CancellationToken.None));
            check(new PlaylistWorkspace(profile).Snapshot.Collections.Single(c => c.Id == collection).EntryIds.SequenceEqual(new[] { third.Id, first.Id }),
                "catalog-to-collection API stores the captured destination and appends the selected stable ID");
            workspace.Delete(collection); bool rejected = false;
            try { Pump(form.AddToCollectionAsync(second.Id, collection, CancellationToken.None)); } catch (InvalidOperationException) { rejected = true; }
            check(rejected && library.Entries.Length == 3,
                "a deleted download destination is reported without silently moving the song into another collection");
            Call(form, "ApplyPlaylistDensity", true);
            check(Field<bool>(form, "playlistCompactLayout")
                && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonAddMusic3180"))
                && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonCollection3180"))
                && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180"))
                && !Field<Button>(form, "playlistSelectedButton").Visible && !Field<Button>(form, "playlistStopButton").Visible,
                "compact playlist keeps management visible and uses the shared Studio playback transport");
            check(Field<ContextMenuStrip>(form, "studioMetadataMenu") is DarkUI.Controls.DarkContextMenu
                && Field<ContextMenuStrip>(form, "playlistActionsMenu") is DarkUI.Controls.DarkContextMenu
                && keyboard.Calls == 0,
                "metadata and collection commands use the ready-made menu template and inject no keyboard events");
        }
        finally
        {
            if (form != null)
            {
                try { Field<CancellationTokenSource>(form, "mainCoverCancellation")?.Cancel(); } catch (ObjectDisposedException) { }
                Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
                Pump(form.FlushPlaylistSessionAsync());
                Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                form.Hide(); form.Dispose();
            }
            Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink;
            foreach (var value in oldSettings) value.Key.SetValue(settings, value.Value, null);
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", oldSettingsProfile);
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", oldOffline);
            Directory.Delete(folder, true);
        }
    }

    private static void CheckLateStudioResult(GraphicalUserInterface form, string folder, PlaylistLibrary library,
        PlaylistEntry first, PlaylistEntry second, Action<bool, string> check)
    {
        var firstStarted = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var delayed = new TaskCompletionSource<SongMetadata>(TaskCreationOptions.RunContinuationsAsynchronously);
        byte[] green = Cover(Color.Green), red = Cover(Color.Red);
        var service = new SongMetadataService(Path.Combine(folder, "isolated-metadata"), (t, a, c) => Task.FromResult<SongMetadata>(null),
            (request, token) =>
            {
                if (request.Source == first.Source) { firstStarted.TrySetResult(true); return delayed.Task; }
                return Task.FromResult(new SongMetadata { Title = "Fresh Beta", CoverBytes = green });
            });
        Set(form, "metadataService", service);
        Set(form, "currentPlaylistEntryPath", library.ResolvePath(first));
        Call(form, "SetCurrentPlaylistSource", first.Source, "Ноты");
        Task loadingFirst = (Task)Call(form, "UpdateStudioMetadataAsync", first.Title, "", true);
        Wait(() => firstStarted.Task.IsCompleted);
        Call(form, "SetCurrentPlaylistSource", second.Source, "Ноты");
        Autoplayer.RestoreDocument(new SongDocument { Notes = "2468" }); form.UpdateEverything();
        Task loadingSecond = (Task)Call(form, "UpdateStudioMetadataAsync", second.Title, "", true); Pump(loadingSecond);
        delayed.SetResult(new SongMetadata { Title = "Stale Alpha", CoverBytes = red }); Pump(loadingFirst);
        var cover = Field<PictureBox>(form, "MainSongCoverPictureBox").Image as Bitmap;
        check(Field<Label>(form, "MainSongMetaLabel").Text.StartsWith("Fresh Beta", StringComparison.Ordinal)
            && cover != null && cover.GetPixel(cover.Width / 2, cover.Height / 2).G > 80
            && cover.GetPixel(cover.Width / 2, cover.Height / 2).R < 80 && Autoplayer.CurrentNotation == "2468",
            "late cancelled metadata cannot overwrite the newly opened song title, cover or notation");
        check(library.Find(second.Id).Title == "Fresh Beta" && library.Find(first.Id).Title == "Alpha",
            "a completed metadata request updates only playlist entries with the matching source identity");
        var requestSecond = new SongMetadataRequest { Source = second.Source, Title = "Fresh Beta" };
        Pump(service.SetTitleAsync(requestSecond, "Моё название", CancellationToken.None));
        Pump((Task)Call(form, "UpdateStudioMetadataAsync", "Old title", "", true));
        check(Field<Label>(form, "MainSongMetaLabel").Text.StartsWith("Моё название", StringComparison.Ordinal)
            && library.Find(second.Id).Title == "Моё название" && library.Find(second.Id).TitleIsCustom && Autoplayer.CurrentNotation == "2468",
            "manual source-specific title survives explicit refresh in Studio and its matching playlist entry");
        var previous = service.ReadAsync(requestSecond, CancellationToken.None).GetAwaiter().GetResult();
        var current = service.SetTitleAsync(requestSecond, "Новое ручное название", CancellationToken.None).GetAwaiter().GetResult();
        Call(form, "ApplyStudioMetadataRecord", current);
        Call(form, "ApplyStudioMetadataRecord", previous);
        check(Field<Label>(form, "MainSongMetaLabel").Text.StartsWith("Новое ручное название", StringComparison.Ordinal),
            "an older cached response for the same source cannot roll back a newer manual metadata revision");
    }

    private static void SelectView(ComboBox choice, string id)
    {
        for (int i = 0; i < choice.Items.Count; i++) if (((PlaylistCollection)choice.Items[i]).Id == id) { choice.SelectedIndex = i; return; }
        throw new InvalidOperationException("Missing collection view: " + id);
    }
    private static byte[] Cover(Color color)
    {
        using (var bitmap = new Bitmap(8, 8))
        { using (var graphics = Graphics.FromImage(bitmap)) graphics.Clear(color); using (var stream = new MemoryStream()) { bitmap.Save(stream, ImageFormat.Png); return stream.ToArray(); } }
    }
    private sealed class NoKeyboard : IKeyboardSink
    { public int Calls; public void KeyDown(VirtualKeyCode key) { Calls++; } public void KeyUp(VirtualKeyCode key) { Calls++; } }
    private static void Pump(Task task) { if (task == null) return; Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void Wait(Func<bool> ready)
    {
        var time = Stopwatch.StartNew();
        while (!ready()) { if (time.Elapsed.TotalSeconds > 20) throw new TimeoutException("Metadata/collection GUI regression timeout"); Application.DoEvents(); Thread.Sleep(1); }
    }
    private static object Call(object value, string name, params object[] args)
    {
        try { return value.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(value, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static T Field<T>(object value, string name) { return (T)value.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(value); }
    private static void Set(object value, string name, object data) { value.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(value, data); }
}
