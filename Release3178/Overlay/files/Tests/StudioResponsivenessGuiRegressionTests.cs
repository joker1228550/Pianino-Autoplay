using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

internal static class StudioResponsivenessGuiRegressionTests
{
    internal static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-studio-responsive-" + Guid.NewGuid().ToString("N"));
        string profile = Path.Combine(root, "profile"), emptyLegacy = Path.Combine(root, "empty-legacy");
        Directory.CreateDirectory(emptyLegacy);
        string oldProfile = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var oldSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(p => p.CanRead && p.CanWrite && p.GetIndexParameters().Length == 0)
            .ToDictionary(p => p, p => p.GetValue(settings, null));
        SongDocument oldDocument = Autoplayer.CaptureDocument();
        IKeyboardSink oldSink = Autoplayer.KeyboardSink;
        var oldFocus = Autoplayer.FocusValidator;
        bool oldAutomatic = Autoplayer.AutoTuneKeyboard, oldLoop = Autoplayer.Loop;
        KeyboardPlaybackMode oldMode = Autoplayer.KeyboardMode;
        var keyboard = new NoKeyboard();
        GraphicalUserInterface form = null;
        PlaylistAvailabilityCache availability = null;
        Task writer = null;
        using (var writeEntered = new ManualResetEvent(false))
        using (var releaseWrite = new ManualResetEvent(false))
        using (var probeEntered = new ManualResetEvent(false))
        using (var releaseProbe = new ManualResetEvent(false))
        using (var operationsFinished = new ManualResetEvent(false))
        {
            int pauseWrite = 0, probeCalls = 0, probeThread = 0, watchdogFired = 0;
            int uiThread = Thread.CurrentThread.ManagedThreadId;
            Task watchdog = null;
            try
            {
                var library = new PlaylistLibrary(profile, emptyLegacy, () =>
                {
                    if (Volatile.Read(ref pauseWrite) == 0) return;
                    writeEntered.Set();
                    if (!releaseWrite.WaitOne(10000)) throw new TimeoutException("Controlled Studio index write was not released.");
                });
                var alpha = library.AddDocument(new SongDocument { Notes = "123" }, "Alpha committed", "", "Ноты", null, CancellationToken.None);
                var beta = library.AddDocument(new SongDocument { Notes = "456" }, "Beta committed", "", "Ноты", null, CancellationToken.None);
                library.AddDocument(new SongDocument { Notes = "789" }, "Gamma committed", "", "Ноты", null, CancellationToken.None);
                string indexPath = Path.Combine(profile, "library.json"), indexHash = PlaylistLibrary.HashFile(indexPath);
                string alphaPath = library.ResolvePath(alpha), betaPath = library.ResolvePath(beta);
                Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", profile);
                settings.DraftNotation = "";
                Autoplayer.RestoreDocument(new SongDocument()); Autoplayer.KeyboardSink = keyboard;
                form = new GraphicalUserInterface(); Set(form, "onlineAutomaticEnabled", false);
                Field<IDisposable>(form, "gkh").Dispose();
                var area = Screen.PrimaryScreen.WorkingArea;
                form.StartPosition = FormStartPosition.Manual;
                form.Bounds = new Rectangle(area.Left, area.Top, Math.Min(1600, area.Width), Math.Min(900, area.Height));
                form.Show(); form.BringToFront(); Application.DoEvents();
                Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
                Field<System.Windows.Forms.Timer>(form, "playlistAvailabilityTimer").Stop();
                var originalAvailability = Field<PlaylistAvailabilityCache>(form, "playlistAvailability");
                Action changed = (Action)Delegate.CreateDelegate(typeof(Action), form, "PlaylistAvailabilityChanged");
                originalAvailability.Changed -= changed;
                originalAvailability.Dispose(); Pump(originalAvailability.Pending);
                Set(form, "playlistLibrary", library);
                Autoplayer.RestoreDocument(new SongDocument { Notes = "135" }); form.UpdateEverything();
                var list = Field<ListBox>(form, "PlaylistSongsListBox");
                var search = Field<TextBox>(form, "playlistSearch");
                Rectangle visibleRows = list.RectangleToScreen(list.ClientRectangle);
                for (Control parent = list.Parent; parent != null; parent = parent.Parent)
                    visibleRows = Rectangle.Intersect(visibleRows, parent.RectangleToScreen(parent.ClientRectangle));
                visibleRows = Rectangle.Intersect(visibleRows, area);
                check(visibleRows.Height >= list.ItemHeight && visibleRows.Width >= 100,
                    "the native repaint fixture exposes at least one complete real playlist row on the desktop: " + visibleRows);
                check(list.Visible && list.Items.Count == 3 && search.Enabled && Autoplayer.CurrentNotation == "135",
                    "the responsiveness fixture uses the visible Studio playlist and a real short notation document");

                // The predicate still probes actual files after its artificial wait.
                // Holding it, rather than sleeping inside paint, detects an accidental
                // return of file-system work to the actual UI event path.
                availability = new PlaylistAvailabilityCache(path =>
                {
                    Interlocked.Increment(ref probeCalls);
                    Interlocked.Exchange(ref probeThread, Thread.CurrentThread.ManagedThreadId);
                    probeEntered.Set();
                    if (!releaseProbe.WaitOne(10000)) throw new TimeoutException("Controlled Studio file probe was not released.");
                    return File.Exists(path);
                });
                availability.Changed += changed;
                Set(form, "playlistAvailability", availability);
                File.Delete(betaPath);
                Call(form, "RefreshPlaylistSongsList");
                Wait(() => probeEntered.WaitOne(0), "The background file probe did not enter its barrier.");
                // A broken UI implementation must fail rather than hang the GUI suite.
                // This independently scheduled guard is not included in the duration
                // measurements and never releases a barrier on the successful path.
                watchdog = Task.Factory.StartNew(() =>
                {
                    if (operationsFinished.WaitOne(5000)) return;
                    Interlocked.Exchange(ref watchdogFired, 1);
                    releaseWrite.Set(); releaseProbe.Set();
                }, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                Volatile.Write(ref pauseWrite, 1);
                writer = Task.Factory.StartNew(() => library.Rename(alpha.Id, "Alpha newly committed"),
                    CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
                Wait(() => writeEntered.WaitOne(0), "The background Rename did not enter its write barrier.");
                check(!writer.IsCompleted && !availability.Pending.IsCompleted && Volatile.Read(ref probeThread) != uiThread,
                    "a real playlist Rename and actual-file availability probe are both held outside the Studio UI thread");
                var timings = new Dictionary<string, double>();
                var total = Stopwatch.StartNew();
                timings["refresh_ms"] = Measure(() => Call(form, "RefreshPlaylistSongsList"));
                check(timings["refresh_ms"] < 1000 && list.Items.Count == 3
                    && list.Items[0].ToString().Contains("Alpha committed") && !writer.IsCompleted,
                    "refreshing the actual Studio list promptly displays the old committed title while disk writing is held");

                timings["select_ms"] = Measure(() => Call(form, "SelectPlaylistId", beta.Id));
                check(timings["select_ms"] < 1000 && Field<Label>(form, "playlistDetails").Text.Contains("Beta committed")
                    && list.SelectedItem.ToString().Contains("Beta committed") && !releaseProbe.WaitOne(0),
                    "selecting a real playlist row updates details without waiting for its blocked file probe");

                bool filtered = false;
                timings["search_ms"] = Measure(() =>
                {
                    search.Text = "beta";
                    filtered = list.Items.Count == 1 && list.Items[0].ToString().Contains("Beta committed");
                    search.Text = "";
                });
                check(timings["search_ms"] < 1000 && filtered && list.Items.Count == 3 && !writer.IsCompleted,
                    "the actual playlist TextChanged search filters and restores rows while the index writer remains blocked");

                int painted = 0;
                DrawItemEventHandler onDraw = (sender, args) => { if (args.Index >= 0) painted++; };
                list.DrawItem += onDraw;
                try
                {
                    timings["repaint_ms"] = Measure(() =>
                    {
                        list.Invalidate(); list.Update(); form.Update();
                        list.Refresh();
                    });
                }
                finally { list.DrawItem -= onDraw; }
                check(timings["repaint_ms"] < 1000 && painted > 0 && Volatile.Read(ref probeCalls) == 1
                    && availability.Get(alphaPath) == null && !releaseProbe.WaitOne(0),
                    "real owner-drawn playlist rows repaint from unknown cached availability without starting or awaiting file probes");

                bool heartbeat = false;
                timings["dispatch_ms"] = Measure(() =>
                {
                    form.BeginInvoke((Action)(() => heartbeat = true));
                    Application.DoEvents();
                });
                check(timings["dispatch_ms"] < 1000 && heartbeat && !writer.IsCompleted && !availability.Pending.IsCompleted,
                    "the actual Studio message queue dispatches a posted UI heartbeat while both controlled I/O operations remain held");
                total.Stop();
                timings["all_ui_actions_ms"] = total.Elapsed.TotalMilliseconds;
                bool stillHeld = !releaseWrite.WaitOne(0) && !releaseProbe.WaitOne(0) && Volatile.Read(ref watchdogFired) == 0;
                check(stillHeld && timings["all_ui_actions_ms"] < 2000
                    && library.Find(alpha.Id).Title == "Alpha committed"
                    && PlaylistLibrary.HashFile(indexPath) == indexHash
                    && new PlaylistLibrary(profile).Find(alpha.Id).Title == "Alpha committed",
                    "all Studio actions complete before either barrier opens and preserve the old in-memory and on-disk committed playlist state");
                Console.WriteLine("STUDIO RESPONSIVENESS controlled write/probe barriers: "
                    + string.Join(", ", timings.Select(pair => pair.Key + "=" + pair.Value.ToString("F3", CultureInfo.InvariantCulture)))
                    + "; painted_rows=" + painted + "; barriers_still_held=" + stillHeld
                    + "; artificial waits, not measurements of the user's disk.");
                operationsFinished.Set(); releaseWrite.Set(); releaseProbe.Set();
                Pump(writer); Pump(availability.Pending); Pump(watchdog);
                Volatile.Write(ref pauseWrite, 0);
                Call(form, "RefreshPlaylistSongsList");
                Pump(availability.Pending);
                Call(form, "SelectPlaylistId", alpha.Id); Application.DoEvents();
                check(library.Find(alpha.Id).Title == "Alpha newly committed"
                    && new PlaylistLibrary(profile).Find(alpha.Id).Title == "Alpha newly committed"
                    && PlaylistLibrary.HashFile(indexPath) != indexHash
                    && Field<Label>(form, "playlistDetails").Text.Contains("Alpha newly committed")
                    && list.SelectedItem.ToString().Contains("Alpha newly committed"),
                    "releasing the held atomic write publishes the new title to disk and the actual Studio rows and details");
                check(availability.Get(alphaPath) == true && availability.Get(betaPath) == false
                    && library.Find(alpha.Id).HasMetadata && !library.Find(alpha.Id).VerifiedInGame
                    && (string)Call(form, "PlaylistRowState", library.Find(alpha.Id)) == "Подготовлена"
                    && (string)Call(form, "PlaylistRowState", library.Find(beta.Id)) == "Нет файла",
                    "released real file probes show prepared and missing Studio statuses without claiming a game verification or retaining unknown availability");
                check(Autoplayer.CurrentNotation == "135" && keyboard.Calls == 0 && !Autoplayer.IsPlaying,
                    "responsive refresh, selection, search and repaint preserve the short Studio score and never start or inject keyboard playback");
            }
            finally
            {
                operationsFinished.Set(); releaseWrite.Set(); releaseProbe.Set();
                if (writer != null) Pump(writer);
                if (watchdog != null) Pump(watchdog);
                if (availability != null) { availability.Dispose(); Pump(availability.Pending); }
                if (form != null)
                {
                    Pump((Task)Call(form, "StopPlaylistMetadataAsync"));
                    Autoplayer.SongWasInteruptedByException -= (AutoplayerExceptionEvent)Delegate.CreateDelegate(typeof(AutoplayerExceptionEvent), form, "ExceptionHandler");
                    Autoplayer.NotePlaying -= (AutoplayerNoteIndexEvent)Delegate.CreateDelegate(typeof(AutoplayerNoteIndexEvent), form, "OnNotePlaying");
                    Field<IDisposable>(form, "gkh").Dispose(); Field<System.Windows.Forms.Timer>(form, "editorParseTimer").Dispose();
                    Field<CancellationTokenSource>(form, "lifetimeCancellation").Cancel();
                    form.Hide(); form.Dispose();
                }
                Autoplayer.RestoreDocument(oldDocument); Autoplayer.KeyboardSink = oldSink; Autoplayer.FocusValidator = oldFocus;
                Autoplayer.AutoTuneKeyboard = oldAutomatic; Autoplayer.Loop = oldLoop; Autoplayer.KeyboardMode = oldMode;
                foreach (var setting in oldSettings) setting.Key.SetValue(settings, setting.Value, null);
                Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", oldProfile);
                Directory.Delete(root, true);
            }
        }
    }

    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Studio responsiveness test must not inject keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private static double Measure(Action action)
    { var watch = Stopwatch.StartNew(); action(); watch.Stop(); return watch.Elapsed.TotalMilliseconds; }
    private static void Pump(Task task)
    { if (task == null) return; Wait(() => task.IsCompleted, "Studio responsiveness task did not finish."); task.GetAwaiter().GetResult(); Application.DoEvents(); }
    private static void Wait(Func<bool> ready, string message)
    {
        var watch = Stopwatch.StartNew();
        while (!ready())
        {
            if (watch.Elapsed.TotalSeconds > 12) throw new TimeoutException(message);
            Application.DoEvents(); Thread.Sleep(1);
        }
    }
    private static T Field<T>(object value, string name)
    { return (T)value.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(value); }
    private static void Set(object value, string name, object data)
    { value.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(value, data); }
    private static object Call(object value, string name, params object[] args)
    {
        try { return value.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(value, args); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
}
