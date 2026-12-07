using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.GUI;

/// <summary>Actual player buttons/seek gestures with controlled audio ACKs; no device, HTTP or external keys.</summary>
internal static class PreviewTransport315GuiRegressionTests
{
    internal static void Run(GraphicalUserInterface form, Action<bool, string> check)
    {
        var saved = Autoplayer.CaptureDocument(); var factory = form.PreviewSessionFactory;
        var sessions = new List<Transport>();
        object importer = Field<object>(form, "onlinePreviewImporter");
        try
        {
            Autoplayer.RestoreDocument(new SongDocument { Notes = "[1!]2 3" });
            Set(form, "documentGeneration", Field<int>(form, "documentGeneration") + 1);
            form.UpdateEverything(); Call(form, "SetDocumentBusyControls");
            form.PreviewSessionFactory = () => { var session = new Transport { DurationMs = sessions.Count == 0 ? 0 : 12000 }; sessions.Add(session); return session; };
            Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
            NeonUiTestRoutes3180.LocalAutomatic(form);
            var play = NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180");
            var pause = NeonUiTestRoutes3180.Named<Button>(form, "NeonPause3180");
            var stop = NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180");
            var seek = NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonSeek3180");
            var clock = NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180");
            var nowPlaying = NeonUiTestRoutes3180.Named<StudioNeonNowPlaying3180>(form, "NeonNowPlaying3180");
            string original = new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument());
            play.PerformClick(); Wait(() => sessions.Count == 1 && sessions[0].Started);
            var first = sessions[0];
            check(!play.Enabled && !pause.Enabled && nowPlaying.DetailText3180.Contains("Подготовка") && stop.Enabled && !seek.Enabled,
                "native-audio preparation keeps a clear busy caption, one session and a usable Stop action");
            play.PerformClick(); check(sessions.Count == 1, "another click while preparing cannot start a second preview");
            first.DurationMs = 12000; Call(form, "UpdateLocalPreviewDisplay");
            check(!play.Enabled && pause.Enabled && pause.Text.Contains("Пауза") && stop.Enabled && seek.Enabled && !Autoplayer.IsPlaying,
                "the actual Pause action and focusable shared timeline become available while duplicate Start remains disabled");
            first.PositionMs = 3000; Call(form, "UpdateLocalPreviewDisplay");
            pause.PerformClick(); Wait(() => first.IsPaused && pause.Text.Contains("Продолжить"));
            double before = first.PositionMs;
            Mouse(seek, "OnMouseDown", seek.Width / 4); Mouse(seek, "OnMouseMove", seek.Width / 2);
            check(first.Seeks == 0 && seek.IsScrubbing, "dragging previews a target without flooding the audio worker with seek commands");
            Mouse(seek, "OnMouseUp", seek.Width / 2); Wait(() => first.Seeks == 1 && !Field<bool>(form, "localPreviewTransportBusy"));
            // A midpoint mouse coordinate is rounded to a physical pixel. On
            // odd-width tracks that pixel is slightly before six seconds; the
            // clock must describe the acknowledged position, not the idealized
            // fractional coordinate used by the test.
            TimeSpan acknowledged = TimeSpan.FromMilliseconds(first.PositionMs);
            string acknowledgedClock = ((int)acknowledged.TotalMinutes) + ":" + acknowledged.Seconds.ToString("00") + " / 0:12";
            check(first.IsPaused && sessions.Count == 1 && Math.Abs(first.PositionMs - 6000) < 100 &&
                clock.Text == acknowledgedClock
                && seek.AccessibleDescription.StartsWith(acknowledgedClock, StringComparison.Ordinal),
                "releasing the timeline seeks the same paused session and updates elapsed/total time");
            Key(seek, Keys.Home); Wait(() => first.Seeks == 2);
            check(first.PositionMs == 0 && first.IsPaused, "Home seeks to the beginning while preserving pause");
            Key(seek, Keys.Right); Wait(() => first.Seeks == 3);
            check(Math.Abs(first.PositionMs - 5000) < 20 && first.IsPaused, "Right arrow seeks five seconds on the paused timeline");
            pause.PerformClick(); Wait(() => !first.IsPaused && pause.Text.Contains("Пауза"));
            check(first.Resumes == 1 && sessions.Count == 1 && first.PositionMs > before,
                "Continue resumes the same session at its selected musical position");
            stop.PerformClick(); Wait(() => first.Disposed && play.Enabled && !stop.Enabled);
            check(seek.Value == 0 && clock.Text.StartsWith("0:00 /") &&
                new JavaScriptSerializer().Serialize(Autoplayer.CaptureDocument()) == original,
                "Stop returns the timeline to the beginning and preserves the Studio document");

            play.PerformClick(); Wait(() => sessions.Count == 2 && sessions[1].Started);
            var late = sessions[1]; late.NextCommand = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            pause.PerformClick(); Wait(() => late.Pauses == 1);
            bool responsive = false; form.BeginInvoke((Action)(() => responsive = true)); Wait(() => responsive);
            check(!play.Enabled && !pause.Enabled && stop.Enabled && !seek.Enabled && !late.IsPaused,
                "an unacknowledged pause keeps Stop usable, prevents duplicate starts and does not block UI dispatch");
            stop.PerformClick(); Wait(() => late.Disposed && play.Enabled);
            play.PerformClick(); Wait(() => sessions.Count == 3 && sessions[2].Started);
            var current = sessions[2]; current.PositionMs = 1500; Call(form, "UpdateLocalPreviewDisplay");
            late.NextCommand.TrySetResult(true); Wait(() => late.CommandFinished);
            Application.DoEvents();
            check(pause.Text.Contains("Пауза") && pause.Enabled && !play.Enabled && seek.Value == 125 && !current.IsPaused && sessions.Count == 3,
                "a pause acknowledgement arriving after Stop/restart cannot change the new session's controls or cursor");
            stop.PerformClick(); Wait(() => current.Disposed);

            PreviewPreparation3163GuiRegressionTests.Run(form, check);
            CheckCatalog(form, sessions, check);
            CheckWorkspace(check);
            CheckResponsivePlayer(form, check);
            StudioVisual312GuiRegressionTests.RunForForm(form, check);
        }
        finally
        {
            foreach (var session in sessions) session.Release();
            Pump((Task)Call(form, "StopLocalPreviewAsync"));
            form.PreviewSessionFactory = factory; Set(form, "onlinePreviewImporter", importer);
            Autoplayer.RestoreDocument(saved); form.UpdateEverything(); Call(form, "SetDocumentBusyControls");
        }
    }

    private static void CheckCatalog(GraphicalUserInterface form, List<Transport> sessions, Action<bool, string> check)
    {
        Set(form, "onlinePreviewImporter", (Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>)((uri, title, token) =>
            Task.FromResult(new VirtualPianoImportResult { Title = title, DurationMs = 12000,
                TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { StartMs = 0, DurationMs = 1000,
                    MidiNoteNumber = 60, Velocity = 90, Character = 't' } }, MidiEvents = new List<TimedMidiEvent>() })));
        var page = new OnlineSequencerCatalogPage { Page = 1 };
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 315, Title = "Preview transport fixture", Duration = "0:12" });
        page.Items.Add(new OnlineSequencerCatalogItem { Id = 316, Title = "Explicitly selected next fixture", Duration = "0:12" });
        Call(form, "ApplyOnlineCatalogPage", page, Call(form, "CurrentOnlineQuery", 1));
        Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "MidiFilesTabPage");
        Field<ListView>(form, "onlineSongs").Items[0].Selected = true; Application.DoEvents(); Call(form, "SetOnlineBusy", false);
        var pause = NeonUiTestRoutes3180.Named<Button>(form, "NeonPause3180");
        var stop = NeonUiTestRoutes3180.Named<Button>(form, "NeonStop3180");
        var seek = NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonSeek3180"); int count = sessions.Count;
        CatalogUi3180Fixture.PreviewSelection(form); Wait(() => sessions.Count == count + 1 && sessions[count].Started);
        var session = sessions[count]; pause.PerformClick(); Wait(() => session.IsPaused);
        Mouse(seek, "OnMouseDown", seek.Width / 2); Mouse(seek, "OnMouseUp", seek.Width / 2); Wait(() => session.Seeks == 1);
        check(pause.Text.Contains("Продолжить") && pause.Enabled && session.IsPaused && Math.Abs(session.PositionMs - 6000) < 100,
            "MIDI catalogue uses the same real pause/resume and in-session paused seek as the shared player");
        var list = Field<ListView>(form, "onlineSongs"); list.Items[0].Selected = false; list.Items[1].Selected = true;
        Application.DoEvents(); Call(form, "SetOnlineBusy", false);
        var selectedMenu = CatalogUi3180Fixture.OpenMore(form);
        var selectedListen = CatalogUi3180Fixture.ShowItem(selectedMenu, "catalog.selection.listen");
        check(pause.Text.Contains("Продолжить") && pause.Enabled && selectedListen.Visible && selectedListen.Enabled,
            "browsing another song leaves the paused shared player tied to its current session and exposes a separate selected-song menu audition");
        selectedMenu.Close();
        pause.PerformClick(); Wait(() => !session.IsPaused);
        check(sessions.Count == count + 1 && Field<int>(form, "onlinePreviewSongId") == 315,
            "the shared player resumes the captured song even after catalogue selection changes");
        CatalogUi3180Fixture.PreviewSelection(form); Wait(() => sessions.Count == count + 2 && sessions[count + 1].Started);
        var next = sessions[count + 1];
        check(session.Disposed && Field<int>(form, "onlinePreviewSongId") == 316 && !next.IsPaused,
            "the selected-song action explicitly stops the old session before starting the newly selected song");
        stop.PerformClick(); Wait(() => next.Disposed);
        check(seek.Value == 0 && NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180").Text.StartsWith("0:00 /"),
            "catalogue Stop resets the shared timeline without committing the auditioned song");
    }

    private static void CheckWorkspace(Action<bool, string> check)
    {
        var sessions = new List<Transport>();
        using (var form = new MusicWorkspaceForm(MusicWorkspaceData.Prepare(MusicWorkspaceRegressionTests.Fixture(), CancellationToken.None),
            () => { var session = new Transport { UsePreparedDuration = true }; sessions.Add(session); return session; }, true, CancellationToken.None))
        {
            form.Show(); Application.DoEvents();
            var play = Find<Button>(form, "MusicPreviewPlay"); var stop = Find<Button>(form, "MusicPreviewStop");
            var seek = Find<StudioSeekBar315>(form, "MusicPosition");
            play.PerformClick(); Wait(() => sessions.Count == 1 && sessions[0].Started);
            var first = sessions[0]; first.PositionMs = 250; Call(form, "UpdatePosition");
            play.PerformClick(); Wait(() => first.IsPaused && play.Text == "Продолжить");
            Pump((Task)Call(form, "SeekAsync", 400d));
            check(first.IsPaused && sessions.Count == 1 && first.Seeks == 1 && form.LastPositionMs == 400,
                "workspace seeking operates on the existing paused renderer rather than creating a new audio session");
            Find<ComboBox>(form, "MusicPreviewMode").SelectedIndex = 1;
            Wait(() => sessions.Count == 2 && sessions[1].Started);
            check(first.Disposed && sessions[1].StartedPaused && sessions[1].IsPaused && Math.Abs(sessions[1].StartedAt - 400) < 0.001,
                "switching A/B source while paused starts the new complete-range session atomically at the same paused position");
            stop.PerformClick(); Wait(() => sessions[1].Disposed && form.ActivePreviewTask.IsCompleted);
            check(form.LastPositionMs == 0 && seek.Value == 0 && play.Text == "Прослушать",
                "workspace Stop resets to the beginning and restores manual play controls");
            form.Close(); Wait(() => form.IsDisposed || !form.Visible);
        }
    }

    private static void CheckResponsivePlayer(GraphicalUserInterface form, Action<bool, string> check)
    {
        Field<TabControl>(form, "tabControl1").SelectedTab = Field<TabPage>(form, "PianoOnlineTabPage");
        var bar = Find<PreviewPlayerBar315>(form, "LocalPreviewPlayerBar");
        var options = NeonUiTestRoutes3180.Named<StudioActionRow3122>(form, "NeonPreviewOptions3180");
        var previewMode = Field<ComboBox>(form, "previewSourceMode");
        var previewWorkspace = Field<Button>(form, "previewWorkspaceButton");
        CatalogUi3180Fixture.Reach(options);
        check(!bar.Visible && options.Contains(previewMode) && options.Contains(previewWorkspace)
            && NeonUiTestRoutes3180.FullyVisible(previewMode) && NeonUiTestRoutes3180.FullyVisible(previewWorkspace)
            && options.Height >= options.GetPreferredSize(new Size(options.Width, 0)).Height
            && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Control>(form, "NeonGlobalTransport3180"))
            && NeonUiTestRoutes3180.Named<StudioSeekBar315>(form, "NeonSeek3180").ClientSize.Height >= 24
            && NeonUiTestRoutes3180.FullyVisible(NeonUiTestRoutes3180.Named<Label>(form, "NeonPlaybackTime3180")),
            "Preview keeps the actual source/workspace actions reachable and uses one visible shared player with a complete timeline");
        var title = new Label { Text = "Очень длинное название композиции · исполнитель · концертная запись" };
        var mode = new StudioComboBox(); mode.Items.AddRange(new object[] { "Версия для игры", "Исходное звучание" }); mode.SelectedIndex = 0;
        using (var sample = new PreviewPlayerBar315(title, new Label { Text = "1:23:45 / 2:34:56" }, new StudioSeekBar315(),
            new StudioButton { Text = "Продолжить" }, new StudioButton { Text = "Стоп" }, mode,
            new Label { Text = "Громкость 100%" }, new TrackBar { AutoSize = false }, new StudioButton { Text = "Звук" },
            new StudioButton { Text = "Сравнить / фрагмент" }))
        {
            StudioTheme.Apply(sample);
            foreach (int width in new[] { 1000, 520, 1000 })
            {
                sample.Size = sample.GetPreferredSize(new Size(width, 0)); sample.PerformLayout();
                Control[] leaves = Descendants(sample).Where(control => control is Button || control is ComboBox || control is TrackBar || control is Label || control is StudioSeekBar315).ToArray();
                Rectangle[] bounds = leaves.Select(control => sample.RectangleToClient(control.RectangleToScreen(control.ClientRectangle))).ToArray();
                bool overlap = bounds.SelectMany((left, index) => bounds.Skip(index + 1).Select(right => left.IntersectsWith(right))).Any(value => value);
                bool textFits = leaves.OfType<Button>().All(button => TextRenderer.MeasureText(button.Text, button.Font, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Width + button.Padding.Horizontal <= button.ClientSize.Width
                    && button.Font.Height + button.Padding.Vertical <= button.ClientSize.Height);
                check(bounds.All(rect => sample.ClientRectangle.Contains(rect)) && !overlap && textFits,
                    "responsive player retains every button, source, volume and elapsed-time label without overlap or clipped captions after resize to " + width);
            }
        }
    }

    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }

    private sealed class Transport : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration cancellation;
        internal bool Started, Disposed, StartedPaused, CommandFinished, UsePreparedDuration;
        internal double StartedAt;
        internal int Pauses, Resumes, Seeks;
        internal TaskCompletionSource<bool> NextCommand;
        public double PositionMs { get; set; }
        public double DurationMs { get; set; } = 12000;
        public bool IsPaused { get; private set; }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument document, CancellationToken token) { return PlayFromAsync(document, 0, false, token); }
        public Task PlayFromAsync(PreparedSongDocument document, double positionMs, CancellationToken token)
        { return PlayFromAsync(document, positionMs, false, token); }
        public Task PlayFromAsync(PreparedSongDocument document, double positionMs, bool paused, CancellationToken token)
        {
            if (UsePreparedDuration) DurationMs = document.LocalPreviewTimeline.DurationMs;
            Started = true; StartedAt = PositionMs = positionMs; StartedPaused = IsPaused = paused;
            cancellation = token.Register(() => finished.TrySetCanceled()); return finished.Task;
        }
        public Task PauseAsync() { Pauses++; return Command(() => IsPaused = true); }
        public Task ResumeAsync() { Resumes++; return Command(() => IsPaused = false); }
        public Task SeekAsync(double target) { Seeks++; return Command(() => PositionMs = Math.Max(0, Math.Min(DurationMs, target))); }
        private async Task Command(Action apply)
        {
            var gate = NextCommand;
            if (gate != null) await gate.Task;
            apply(); CommandFinished = true;
        }
        internal void Release() { NextCommand?.TrySetResult(true); finished.TrySetCanceled(); }
        public void Dispose() { Disposed = true; cancellation.Dispose(); }
    }
    private static void Mouse(Control control, string method, int x)
    { Call(control, method, new MouseEventArgs(MouseButtons.Left, 1, x, control.Height / 2, 0)); }
    private static void Key(Control control, Keys key) { Call(control, "OnKeyDown", new KeyEventArgs(key)); }
    private static T Find<T>(Control form, string name) where T : Control
    { return (T)form.Controls.Find(name, true).Single(); }
    private static T Field<T>(object target, string name)
    { return (T)target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).GetValue(target); }
    private static void Set(object target, string name, object value)
    { target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance).SetValue(target, value); }
    private static object Call(object target, string name, params object[] arguments)
    { return target.GetType().GetMethod(name, BindingFlags.NonPublic | BindingFlags.Instance).Invoke(target, arguments); }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> condition)
    {
        var clock = Stopwatch.StartNew();
        while (!condition()) { Application.DoEvents(); Thread.Sleep(2); if (clock.ElapsedMilliseconds > 8000) throw new TimeoutException("Preview transport UI did not acknowledge an operation."); }
        Application.DoEvents();
    }
}
