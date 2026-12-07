using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

internal static class DraftHistoryGuiRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-draft-ui-" + Guid.NewGuid().ToString("N"));
        string profile = Path.Combine(root, "profile"), legacy = Path.Combine(root, "empty-legacy");
        Directory.CreateDirectory(legacy);
        var initial = new PlaylistLibrary(profile, legacy);
        var first = initial.AddDocument(new SongDocument { Notes = "123" }, "Queue A", "", "Ноты", null, CancellationToken.None);
        var second = initial.AddDocument(new SongDocument { Notes = "456" }, "Queue B", "", "Ноты", null, CancellationToken.None);
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", profile);
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var oldSettings = settings.GetType().GetProperties(BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0).ToDictionary(p => p, p => p.GetValue(settings, null));
        var oldDocument = Autoplayer.CaptureDocument(); var oldSink = Autoplayer.KeyboardSink;
        var oldFocus = Autoplayer.FocusValidator; bool oldAuto = Autoplayer.AutoTuneKeyboard, oldLoop = Autoplayer.Loop;
        var oldMode = Autoplayer.KeyboardMode;
        var keyboard = new NoKeyboard();
        string[] titles = { "Queue A", "Queue B", "Несохранённый вариант", "Catalog fixture", "Raw draft", "Queue draft", "valid-low" };
        foreach (string title in titles) CacheCover(title, true);
        GraphicalUserInterface form = null;
        string sessionPath = null; Dictionary<string, byte[]> sessionFiles = null;
        settings.DraftNotation = ""; Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = keyboard;
        try
        {
            form = NewForm();
            var original = DraftHistoryRegressionTests.ExactDraft();
            original.PlaylistPath = initial.ResolvePath(first);
            SetCurrent(form, original);
            string exact = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument());
            string sourceHash = PlaylistLibrary.HashFile(original.PlaylistPath);
            Call(form, "SelectPlaylistId", second.Id);
            Pump((Task)Call(form, "OpenSelectedPlaylistEntryAsync"));
            var history = (DraftHistory)Call(form, "GetStudioDraftHistory");
            check(Autoplayer.CurrentNotation == "456" && DraftHistoryRegressionTests.Json(history.Load().Document) == exact
                && PlaylistLibrary.HashFile(original.PlaylistPath) == sourceHash,
                "opening a playlist entry backs up an edited document even when it still has a playlist path, without rewriting that song file");
            Call(form, "RefreshPlaylistActionMenu");
            var restore = Field<ToolStripMenuItem>(form, "restoreStudioDraftItem");
            check(restore.Enabled && restore.Text == "Вернуть черновик", "the playlist Actions menu exposes an enabled draft recovery command after replacement");
            restore.PerformClick(); Pump(Field<Task>(form, "importTask")); Application.DoEvents();
            check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == exact
                && Field<string>(form, "lastLoadedSongTitle") == original.Title
                && Field<string>(form, "currentPlaylistSource") == original.Source
                && Field<string>(form, "currentPlaylistEntryPath") == original.PlaylistPath
                && Field<HashSet<char>>(form, "manuallyCustomizedPauseChars").SetEquals(new[] { ';', ':' })
                && Field<NumericUpDown>(form, "NormalDelayBox").Value == original.Document.NormalDelayMs
                && Field<NotationEditor>(form, "NoteTextBox").ReadOnly,
                "the real recovery menu restores exact MIDI timing, mappings, title, source, custom pauses and the protected notation view");

            sessionPath = (string)Call(form, "GetLastSessionPath");
            sessionFiles = new[] { sessionPath, sessionPath + ".bak" }.ToDictionary(path => path, path => File.Exists(path) ? File.ReadAllBytes(path) : null);
            Directory.CreateDirectory(Path.GetDirectoryName(sessionPath)); Autoplayer.SaveSong(sessionPath); Call(form, "SaveUserSettings");
            DisposeForm(form); form = null;
            Autoplayer.RestoreDocument(new SongDocument());
            form = NewForm(); history = (DraftHistory)Call(form, "GetStudioDraftHistory");
            check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == exact
                && Field<string>(form, "currentPlaylistSource") == original.Source && Field<string>(form, "currentPlaylistKind") == "MIDI"
                && history.HasDraft && history.Load().Document.Notes == "456",
                "reopening the application restores the active song source and retains the previous document as a recoverable draft");

            var imported = new VirtualPianoImportResult { Title = "Catalog fixture", Artist = "", ConvertedNotation = "246",
                SourceUrl = "https://onlinesequencer.net/654321" };
            ImportResult(form, imported);
            check(Autoplayer.CurrentNotation == "246" && DraftHistoryRegressionTests.Json(history.Load().Document) == exact
                && history.Load().Source == original.Source && Field<string>(form, "currentPlaylistSource") == imported.SourceUrl,
                "a successful catalog replacement commits the previous full document to recovery and adopts only the new source");
            string savedHash = PlaylistLibrary.HashFile(history.FilePath), backupHash = PlaylistLibrary.HashFile(history.FilePath + ".bak");
            string unchanged = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument());
            ImportResult(form, new VirtualPianoImportResult { Title = "Broken source", ConvertedNotation = "[", SourceUrl = "https://onlinesequencer.net/999999" });
            check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == unchanged
                && Field<string>(form, "currentPlaylistSource") == imported.SourceUrl
                && PlaylistLibrary.HashFile(history.FilePath) == savedHash && PlaylistLibrary.HashFile(history.FilePath + ".bak") == backupHash,
                "a malformed catalog import preserves both the current document metadata and the previously saved recovery pair");
            string invalid = Path.Combine(root, "invalid.autoplay"); File.WriteAllText(invalid, "Version: 3.2\n{broken");
            ImportFile(form, invalid);
            check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == unchanged
                && PlaylistLibrary.HashFile(history.FilePath) == savedHash,
                "a failed local file load cannot overwrite the saved previous draft");
            string text = Path.Combine(root, "Local source.txt"); File.WriteAllText(text, "357");
            ImportFile(form, text);
            check(Autoplayer.CurrentNotation == "357" && Field<string>(form, "currentPlaylistSource") == text
                && Field<string>(form, "currentPlaylistKind") == "TXT" && history.Load().Source == imported.SourceUrl,
                "opening ordinary local notation clears a former catalog attribution and backs up its source metadata");

            CheckManualMidiRecovery(form, check);
            CheckInvalidRaw(form, history, check);
            CheckMidiFailure(form, history, root, check);
            CheckQueue(form, history, first, second, check);
            check(keyboard.Calls == 0, "draft recovery and complete managed queue checks send no external keyboard events");
        }
        finally
        {
            if (form != null) DisposeForm(form);
            if (sessionFiles != null)
                foreach (var file in sessionFiles)
                    if (file.Value == null) { if (File.Exists(file.Key)) File.Delete(file.Key); }
                    else File.WriteAllBytes(file.Key, file.Value);
            Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink; Autoplayer.FocusValidator = oldFocus;
            Autoplayer.AutoTuneKeyboard = oldAuto; Autoplayer.Loop = oldLoop; Autoplayer.KeyboardMode = oldMode;
            foreach (var item in oldSettings) item.Key.SetValue(settings, item.Value, null);
            settings.Save();
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile);
            foreach (string title in titles) CacheCover(title, false);
            Directory.Delete(root, true);
        }
    }

    private static void CheckManualMidiRecovery(GraphicalUserInterface form, Action<bool, string> check)
    {
        var exact = DraftHistoryRegressionTests.ExactDraft();
        SetCurrent(form, exact);
        // RestoreDocument recomputes adaptation counters: compare with the actual
        // loaded song, and compare native events directly with the source fixture.
        string loaded = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument());
        Call(form, "ToggleManualNotation");
        Pump(Field<Task>(form, "importTask"));
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        editor.Text = "135"; Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Stop(); Call(form, "MakeSong");
        string manual = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument());
        ImportResult(form, new VirtualPianoImportResult { Title = "Catalog fixture", ConvertedNotation = "246" });
        Pump((Task)Call(form, "RestoreStudioDraftAsync"));
        var partMenu = NeonUiTestRoutes3180.OpenPartMenu(form);
        var returnMidi = partMenu.Items.Cast<ToolStripItem>().Single(item => item.Name == "NeonConvertNotation3180");
        check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == manual
            && returnMidi.Visible && returnMidi.Enabled && returnMidi.Text == "Вернуть MIDI"
            && Field<SongDocument>(form, "manualConversionBackup") != null,
            "recovering an edited manual draft also restores its visible Return MIDI menu action instead of losing the native source");
        returnMidi.PerformClick(); partMenu.Close();
        Pump(Field<Task>(form, "importTask"));
        check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == loaded
            && DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument().MidiEvents) == DraftHistoryRegressionTests.Json(exact.Document.MidiEvents)
            && Field<string>(form, "currentPlaylistEntryPath") == exact.PlaylistPath,
            "Return MIDI after draft recovery restores the original native messages, exact timing and playlist association");
        Autoplayer.RestoreDocument(new SongDocument { Notes = "357" }); form.UpdateEverything();
    }

    private static void CheckInvalidRaw(GraphicalUserInterface form, DraftHistory history, Action<bool, string> check)
    {
        Set(form, "lastLoadedSongTitle", "Raw draft");
        string valid = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument());
        var editor = Field<NotationEditor>(form, "NoteTextBox");
        editor.Text = "["; Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Stop(); Call(form, "MakeSong");
        string previousBackup = PlaylistLibrary.HashFile(history.FilePath);
        ImportResult(form, new VirtualPianoImportResult { Title = "Must not replace", ConvertedNotation = "123" });
        check(editor.Text == "[" && Field<bool>(form, "editorHasError") && PlaylistLibrary.HashFile(history.FilePath) == previousBackup,
            "an invalid raw draft blocks destructive imports without losing its text or replacing an existing recovery snapshot");
        Pump((Task)Call(form, "ClearStudioDocumentAsync"));
        check(editor.Text == "" && history.Load().HasRawDraft && history.Load().RawNotation == "["
            && DraftHistoryRegressionTests.Json(history.Load().Document) == valid,
            "Clear retains invalid editor text and the last valid document in the recoverable draft");
        Pump((Task)Call(form, "RestoreStudioDraftAsync"));
        check(editor.Text == "[" && Field<bool>(form, "editorHasError") && !NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180").Enabled
            && DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == valid,
            "restoring invalid raw notation retains its parse error, disables Play and preserves the last valid song");
        Autoplayer.RestoreDocument(new SongDocument { Notes = "135" }); form.UpdateEverything();
    }

    private static void CheckMidiFailure(GraphicalUserInterface form, DraftHistory history, string root, Action<bool, string> check)
    {
        string broken = Path.Combine(root, "unbalanced-low.mid");
        File.WriteAllBytes(broken, new byte[] { 77,84,104,100,0,0,0,6,0,0,0,1,0,96,
            77,84,114,107,0,0,0,16,0,0x90,18,100,96,0x80,18,0,0,0x90,19,100,0,0xff,0x2f,0 });
        Field<CheckBox>(form, "AutoMidiOctaveCheckBox").Checked = true;
        Field<NumericUpDown>(form, "MidiOctaveOffsetBox").Value = 0;
        string previous = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()), saved = PlaylistLibrary.HashFile(history.FilePath);
        string source = Field<string>(form, "currentPlaylistSource");
        Pump((Task)Call(form, "ImportMidiFileAsync", broken, false));
        check(MidiImporter.ComputeAutoOctaveOffset(18, 18) != 0 && Field<NumericUpDown>(form, "MidiOctaveOffsetBox").Value == 0
            && DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == previous
            && Field<string>(form, "currentPlaylistSource") == source && PlaylistLibrary.HashFile(history.FilePath) == saved,
            "a MIDI conversion failure after automatic octave analysis cannot change the selected octave, active song, source or saved draft");
        string valid = Path.Combine(root, "valid-low.mid");
        File.WriteAllBytes(valid, new byte[] { 77,84,104,100,0,0,0,6,0,0,0,1,0,96,
            77,84,114,107,0,0,0,12,0,0x90,18,100,96,0x80,18,0,0,0xff,0x2f,0 });
        Pump((Task)Call(form, "ImportMidiFileAsync", valid, false));
        check(Autoplayer.IsTimedSong && Field<NumericUpDown>(form, "MidiOctaveOffsetBox").Value == Autoplayer.CaptureDocument().KeyboardOctaveOffset
            && Autoplayer.CaptureDocument().KeyboardOctaveOffset != 0 && Field<string>(form, "currentPlaylistSource") == valid
            && DraftHistoryRegressionTests.Json(history.Load().Document) == previous,
            "successful local MIDI import publishes its octave and original file source together with the document, preserving the prior draft");
    }

    private static void CheckQueue(GraphicalUserInterface form, DraftHistory history, PlaylistEntry first, PlaylistEntry second, Action<bool, string> check)
    {
        var windows = new FixtureWindows { Main = form.Handle };
        windows.ForegroundWindow = windows.Game; form.PlaybackWindows = windows; Call(form, "RememberKeyboardTarget", windows.Game);
        Field<CheckBox>(form, "AutoTuneKeyboardCheckBox").Checked = false;
        Field<TextBox>(form, "playlistSearch").Text = "Queue";
        var original = new StudioDraft { Document = new SongDocument { Notes = "963", NormalDelayMs = 143, FastDelayMs = 73 },
            RawNotation = "963", Title = "Queue draft", PlaylistPath = first.FileName, Source = "C:/unsaved/queue.txt", Kind = "TXT", CustomizedPauses = "" };
        SetCurrent(form, original);
        string expected = DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument());
        var played = new List<string>();
        form.PlaylistTrackPlayer = token => { token.ThrowIfCancellationRequested(); played.Add(Autoplayer.CurrentNotation); return Task.FromResult(0); };
        Call(form, "SelectPlaylistId", first.Id); Set(form, "playlistPendingStartId", first.Id);
        Pump((Task)Call(form, "StartManagedPlaybackAsync", true, null, 0, windows.Game));
        check(played.SequenceEqual(new[] { "123", "456" }) && Autoplayer.CurrentNotation == "456"
            && DraftHistoryRegressionTests.Json(history.Load().Document) == expected && history.Load().Title == "Queue draft",
            "the full managed queue saves the pre-queue draft once and never overwrites it during automatic track transitions");
        Pump((Task)Call(form, "RestoreStudioDraftAsync"));
        check(DraftHistoryRegressionTests.Json(Autoplayer.CaptureDocument()) == expected
            && Field<string>(form, "currentPlaylistSource") == original.Source,
            "the document edited before queue playback is recoverable with its original timing and source afterward");

        var library = Field<PlaylistLibrary>(form, "playlistLibrary");
        string missing = library.ResolvePath(first), temporary = missing + ".fixture";
        File.Move(missing, temporary);
        try
        {
            string saved = PlaylistLibrary.HashFile(history.FilePath);
            Call(form, "SelectPlaylistId", first.Id); Set(form, "playlistPendingStartId", first.Id);
            Pump((Task)Call(form, "StartManagedPlaybackAsync", true, null, 0, windows.Game));
            check(Autoplayer.CurrentNotation == "963" && PlaylistLibrary.HashFile(history.FilePath) == saved
                && !Field<bool>(form, "isPlaylistPlaying"),
                "a queue whose first file cannot load leaves Studio and the previous recovery snapshot untouched");
        }
        finally { File.Move(temporary, missing); form.PlaylistTrackPlayer = null; }
    }

    private static void ImportResult(GraphicalUserInterface form, VirtualPianoImportResult result)
    { Pump((Task)Call(form, "RunImportActionAsync", (Func<CancellationToken, Task>)(token => (Task)Call(form, "ApplyImportResult", result, false, Status)), Status)); }
    private static void ImportFile(GraphicalUserInterface form, string path)
    {
        Pump((Task)Call(form, "RunImportActionAsync", (Func<CancellationToken, Task>)(async token =>
        { await (Task)Call(form, "LoadPreparedSongFileAsync", path, token, false); form.UpdateEverything(); }), Status));
    }
    private static readonly Action<string, bool> Status = (text, error) => { };
    private static void SetCurrent(GraphicalUserInterface form, StudioDraft draft)
    {
        Autoplayer.RestoreDocument(draft.Document); form.UpdateEverything();
        Set(form, "lastLoadedSongTitle", draft.Title); Set(form, "currentPlaylistEntryPath", draft.PlaylistPath);
        Call(form, "SetCurrentPlaylistSource", draft.Source, draft.Kind);
        var pauses = Field<HashSet<char>>(form, "manuallyCustomizedPauseChars"); pauses.Clear();
        foreach (char character in draft.CustomizedPauses ?? "") pauses.Add(character);
    }
    private static GraphicalUserInterface NewForm()
    {
        var form = new GraphicalUserInterface(); Field<IDisposable>(form, "gkh").Dispose();
        Set(form, "onlineAutomaticEnabled", false); form.Show(); Application.DoEvents(); return form;
    }
    private static void DisposeForm(GraphicalUserInterface form)
    {
        Pump((Task)Call(form, "StopManagedPlaybackAsync")); Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
        Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
        Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
        Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
        Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel(); form.Hide(); form.Dispose();
    }
    private static void Pump(Task task)
    {
        if (task == null) return;
        var timer = Stopwatch.StartNew();
        while (!task.IsCompleted && timer.ElapsedMilliseconds < 20000) { Application.DoEvents(); Thread.Sleep(1); }
        if (!task.IsCompleted) throw new TimeoutException("Draft recovery UI operation did not complete.");
        task.GetAwaiter().GetResult(); Application.DoEvents();
    }
    private static object Call(object target, string name, params object[] arguments)
    { return target.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(target, arguments); }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(target, value); }
    private static void CacheCover(string title, bool add)
    {
        string key = title.ToUpperInvariant() + "\n";
        typeof(AlbumArtClient).GetMethod(add ? "StoreCache" : "RemoveCache", BindingFlags.NonPublic | BindingFlags.Static)
            .Invoke(null, add ? new object[] { key, null } : new object[] { key });
    }
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Draft tests cannot inject input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class FixtureWindows : IPlaybackWindowEnvironment
    {
        internal IntPtr Main, Game = new IntPtr(98001);
        public IntPtr ForegroundWindow { get; set; }
        public uint CurrentProcessId { get { return 101; } }
        public uint GetProcessId(IntPtr window) { return window == Game ? 202u : window == Main ? CurrentProcessId : 0; }
        public bool IsUsableWindow(IntPtr window) { return window == Main || window == Game; }
        public string GetTitle(IntPtr window) { return "Draft queue fixture"; }
    }
}
