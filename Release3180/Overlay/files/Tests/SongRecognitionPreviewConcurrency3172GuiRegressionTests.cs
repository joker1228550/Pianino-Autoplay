using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// The real form, durable queue, task transitions and MIDI importer are exercised.
// A gated recognizer makes overlapping analysis/playback deterministic; controlled
// audio acknowledgements expose stale UI continuations without an audio device.
internal static class SongRecognitionPreviewConcurrency3172GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.NonPublic | BindingFlags.Instance;
    private const string ReadySource = "https://youtu.be/ready3172aa";
    private const string ActiveSource = "https://youtu.be/active3172a";
    private const string NextSource = "https://youtu.be/queued3172a";

    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Preview must not send game input."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }

    private sealed class Session : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> finished = NewGate();
        private readonly List<TaskCompletionSource<bool>> commands = new List<TaskCompletionSource<bool>>();
        private CancellationTokenRegistration cancellation;
        private TaskCompletionSource<bool> nextCommand;
        private TaskCompletionSource<bool> exit;
        internal bool Started, Disposed;
        internal int CommandsStarted, CommandsCompleted;
        public double PositionMs { get; private set; }
        public double DurationMs { get { return 1000; } }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public bool IsPaused { get; private set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken token)
        {
            if (prepared == null) throw new InvalidOperationException("The real importer must prepare the preview.");
            Started = true; cancellation = token.Register(() => finished.TrySetCanceled()); return CompletePlaybackAsync();
        }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, CancellationToken token)
        { PositionMs = position; return PlayAsync(prepared, token); }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, bool paused, CancellationToken token)
        { IsPaused = paused; return PlayFromAsync(prepared, position, token); }
        public Task PauseAsync() { return Command(() => IsPaused = true); }
        public Task ResumeAsync() { return Command(() => IsPaused = false); }
        public Task SeekAsync(double position) { return Command(() => PositionMs = position); }
        internal TaskCompletionSource<bool> HoldNextCommand()
        { var gate = NewGate(); commands.Add(gate); nextCommand = gate; return gate; }
        internal TaskCompletionSource<bool> HoldExit()
        { var gate = NewGate(); commands.Add(gate); exit = gate; return gate; }
        private async Task CompletePlaybackAsync()
        { try { await finished.Task; } finally { if (exit != null) await exit.Task; } }
        private async Task Command(Action action)
        {
            var gate = nextCommand; nextCommand = null; CommandsStarted++;
            try { if (gate != null) await gate.Task; action(); }
            finally { CommandsCompleted++; }
        }
        internal void ReleaseCommands() { foreach (var gate in commands) gate.TrySetCanceled(); }
        public void Dispose() { cancellation.Dispose(); Disposed = true; finished.TrySetCanceled(); }
    }

    private sealed class Geometry
    {
        private readonly Dictionary<Control, Rectangle> bounds;
        private readonly Dictionary<StudioNavigationButton, string> captions;
        internal Geometry(GraphicalUserInterface form)
        {
            var navigation = Field<StudioNavigationButton[]>(form, "studioNavigation");
            var controls = new[] { "neonHeader3180", "studioSectionLabel", "neonNavigation3180", "songRecognitionSource3170",
                "songRecognitionJobs3170", "songRecognitionPreview3170", "songRecognitionStopPreview3170", "songRecognitionOpen3170" }
                .Select(name => Field<Control>(form, name)).Concat(navigation.Cast<Control>());
            bounds = controls.ToDictionary(control => control, UnscrolledBounds);
            captions = navigation.ToDictionary(button => button, button => button.Text);
            DescribeLayout(form, "baseline");
        }
        internal bool Unchanged(GraphicalUserInterface form)
        {
            bool unchanged = true;
            foreach (var pair in bounds)
            {
                if (!pair.Key.IsDisposed && UnscrolledBounds(pair.Key) == pair.Value) continue;
                Console.WriteLine("PREVIEW_GEOMETRY_CHANGED control=" + pair.Key.Name
                    + " expected=" + pair.Value + " actual=" + (pair.Key.IsDisposed ? "disposed" : UnscrolledBounds(pair.Key).ToString()));
                unchanged = false;
            }
            foreach (var pair in captions)
            {
                if (pair.Key.Text == pair.Value && pair.Key.Enabled) continue;
                Console.WriteLine("PREVIEW_NAVIGATION_CHANGED control=" + pair.Key.Name + " expected=" + pair.Value
                    + " actual=" + pair.Key.Text + " enabled=" + pair.Key.Enabled);
                unchanged = false;
            }
            bool horizontal = Field<TabPage>(form, "songRecognitionPage3170").HorizontalScroll.Visible;
            if (horizontal) Console.WriteLine("PREVIEW_HORIZONTAL_SCROLL visible=True");
            if (!unchanged) DescribeLayout(form, "changed");
            return ButtonsFit(Field<Control>(form, "songRecognitionRoot3170")) && unchanged && !horizontal;
        }
        private static void DescribeLayout(GraphicalUserInterface form, string phase)
        {
            var root = Field<TableLayoutPanel>(form, "songRecognitionRoot3170");
            Console.WriteLine("PREVIEW_LAYOUT phase=" + phase + " scale=" + StudioTheme.TextScalePercent
                + " root=" + root.Bounds + " rows=" + string.Join(",", root.GetRowHeights())
                + " styles=" + string.Join(",", root.RowStyles.Cast<RowStyle>().Select(row => row.SizeType + ":" + row.Height)));
            foreach (var row in root.Controls.OfType<StudioActionRow3122>())
                Console.WriteLine("PREVIEW_ACTION_ROW phase=" + phase + " row=" + root.GetRow(row) + " bounds=" + row.Bounds
                    + " preferred=" + row.GetPreferredSize(new Size(row.Width, 0))
                    + " children=" + string.Join(";", row.Controls.Cast<Control>().Select(control => control.Text + ":" + control.Bounds)));
        }
        private static Rectangle UnscrolledBounds(Control control)
        {
            var result = control.Bounds; var parent = control.Parent as ScrollableControl;
            if (parent != null) result.Offset(-parent.AutoScrollPosition.X, -parent.AutoScrollPosition.Y);
            return result;
        }
    }

    internal static void Run(Action<bool, string> check)
    {
        var previousDocument = Autoplayer.CaptureDocument(); var previousSink = Autoplayer.KeyboardSink;
        int previousScale = StudioTheme.TextScalePercent; bool previousCompact = StudioTheme.Compact;
        bool previousPrefetch = GraphicalUserInterface.BackgroundPrefetchDefault, previousPersistence = GraphicalUserInterface.CatalogPersistenceDefault;
        string root = Path.Combine(Path.GetTempPath(), "pianino-preview-analysis3172-" + Guid.NewGuid().ToString("N"));
        string[] variables = { "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA" };
        var previousEnvironment = variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var analysisGate = NewGate(); var sessions = new List<Session>(); var sink = new NoKeyboard();
        SongRecognitionQueue3170 queue = null; GraphicalUserInterface form = null;
        Action<SongRecognitionState3170, string, int?> progress = null;
        int workers = 0, analysisStarts = 0, analysisCancellations = 0, nextStarts = 0;
        try
        {
            Directory.CreateDirectory(root);
            Environment.SetEnvironmentVariable(variables[0], Path.Combine(root, "settings"));
            Environment.SetEnvironmentVariable(variables[1], Path.Combine(root, "library"));
            Environment.SetEnvironmentVariable(variables[2], Path.Combine(root, "browser"));
            Environment.SetEnvironmentVariable(variables[3], Path.Combine(root, "logs"));
            Environment.SetEnvironmentVariable(variables[4], "1");
            GraphicalUserInterface.BackgroundPrefetchDefault = GraphicalUserInterface.CatalogPersistenceDefault = false;
            AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Off).Save(UpdateLauncher.WorkDirectory);
            Autoplayer.RestoreDocument(new SongDocument { Notes = "[13]2 4" }); Autoplayer.KeyboardSink = sink;
            StudioTheme.SetTextScale(100); StudioTheme.Compact = false;
            string queueRoot = Path.Combine(root, "recognition");
            queue = new SongRecognitionQueue3170(queueRoot, async (job, report, token) =>
            {
                Interlocked.Increment(ref workers);
                if (job.SourceUrl.EndsWith("active3172a", StringComparison.Ordinal))
                {
                    Interlocked.Increment(ref analysisStarts); Volatile.Write(ref progress, report);
                    report(SongRecognitionState3170.Recognizing, "Продолжается анализ выбранной песни", 37);
                    using (token.Register(() => { Interlocked.Increment(ref analysisCancellations); analysisGate.TrySetCanceled(); }))
                        await analysisGate.Task.ConfigureAwait(false);
                }
                else if (job.SourceUrl.EndsWith("queued3172a", StringComparison.Ordinal)) Interlocked.Increment(ref nextStarts);
                token.ThrowIfCancellationRequested();
                string path = Path.Combine(queueRoot, "results", job.Id, "transcription.mid");
                Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllBytes(path, Midi());
                return new SongRecognitionResult3170 { MidiPath = path, Title = "Песня для проверки одновременной работы", NoteCount = 2, DurationSeconds = 1 };
            });
            form = new GraphicalUserInterface();
            Field<IDisposable>(form, "gkh").Dispose(); Field<IDisposable>(form, "automaticUpdates").Dispose();
            Set(form, "onlineAutomaticEnabled", false); Field<System.Windows.Forms.Timer>(form, "diagnosticTimer").Stop();
            // A fresh-profile constructor legitimately opens an empty Studio.
            // Establish the playable fixture after that normal initialization.
            Autoplayer.RestoreDocument(new SongDocument { Notes = "[13]2 4" }); form.UpdateEverything();
            form.SongRecognitionQueueFactory3170 = () => queue;
            form.PreviewSessionFactory = () => { var session = new Session(); sessions.Add(session); return session; };
            form.ClientSize = new Size(1180, 760); form.Show(); PumpEvents();
            var navigation = Field<StudioNavigationButton[]>(form, "studioNavigation");
            var tabs = Field<TabControl>(form, "tabControl1");
            navigation[8].PerformClick(); Pump(Field<Task>(form, "songRecognitionInitializeTask3170"));
            CheckFolderRead3172(form, root, check);
            string readyId = Enqueue(form, queue, ReadySource);
            Wait(() => queue.GetSnapshot().Single(job => job.Id == readyId).State == SongRecognitionState3170.Ready);
            string activeId = Enqueue(form, queue, ActiveSource);
            Wait(() => queue.GetSnapshot().Single(job => job.Id == activeId).State == SongRecognitionState3170.Recognizing);
            var active = queue.GetSnapshot().Single(job => job.Id == activeId);
            var rows = Field<ListView>(form, "songRecognitionJobs3170");
            var activeRow = rows.Items[activeId]; var readyRow = rows.Items[readyId];
            byte[] readyMidi = File.ReadAllBytes(queue.GetSnapshot().Single(job => job.Id == readyId).SourceMidiPath);
            long documentRevision = Autoplayer.CurrentDocumentRevision;
            string document = Serialize(Autoplayer.CaptureDocument());
            check(workers == 2 && analysisStarts == 1 && active.StageProgressPercent == 37 && Selected(rows, activeId),
                "3172 concurrency fixture starts one real queued analysis beside a completed MIDI, selected at its actual reported stage");

            var geometry = new Geometry(form);
            NeonUiTestRoutes3180.Navigate(form, 0); NeonUiTestRoutes3180.LocalAutomatic(form);
            var studioStart = NeonUiTestRoutes3180.Named<Button>(form, "NeonStart3180");
            if (!NeonUiTestRoutes3180.FullyVisible(studioStart) || !studioStart.Enabled)
                throw new InvalidOperationException("The actual shared Studio preview action is unavailable.");
            studioStart.PerformClick(); Wait(() => sessions.Count == 1 && sessions[0].Started);
            for (int i = 0; i < 8; i++)
            {
                Volatile.Read(ref progress)(SongRecognitionState3170.Recognizing, "Анализ продолжается во время прослушивания", 38 + i);
                navigation[i % 2 == 0 ? 7 : 0].PerformClick(); PumpEvents(); navigation[8].PerformClick(); PumpEvents();
            }
            check(SameAnalysis(queue, activeId, active.StartedUtc, 45) && analysisStarts == 1 && analysisCancellations == 0 && workers == 2,
                "3172 Studio preview and repeated navigation preserve the same active analysis, start time and increasing progress without cancelling or restarting its worker");
            check(tabs.SelectedIndex == 8 && Selected(rows, activeId) && ReferenceEquals(activeRow, rows.Items[activeId])
                && ReferenceEquals(readyRow, rows.Items[readyId]) && geometry.Unchanged(form) && NavigationMatches(form, 8),
                "3172 100 percent navigation and progress keep queue selection, existing rows, page heading and menu/action geometry unchanged during Studio audio");
            check(Field<Button>(form, "songRecognitionCancel3170").Enabled && !Field<bool>(form, "songRecognitionCommandBusy3170")
                && !Field<bool>(form, "importBusy") && Autoplayer.CurrentDocumentRevision == documentRevision
                && Serialize(Autoplayer.CaptureDocument()) == document && sink.Calls == 0,
                "3172 active analysis cancellation remains available while local listening leaves the current document and game input untouched");
            Capture(form, "analysis-studio-100");
            Pump((Task)Call(form, "StopManagedPlaybackAsync"));
            check(sessions[0].Disposed && !(bool)Call(form, "IsAnythingPlaying")
                && SameAnalysis(queue, activeId, active.StartedUtc, 45) && analysisStarts == 1 && analysisCancellations == 0,
                "3172 global Stop releases Studio audio without cancelling or requeuing the analysis that was already running");
            NeonUiTestRoutes3180.Navigate(form, 0); NeonUiTestRoutes3180.LocalAutomatic(form);
            studioStart.PerformClick();
            Wait(() => sessions.Count == 2 && sessions[1].Started);
            Volatile.Read(ref progress)(SongRecognitionState3170.Recognizing, "Анализ продолжается при повторном прослушивании", 50);
            navigation[8].PerformClick(); PumpEvents();
            Wait(() => Field<Button>(form, "studioOperationCancelButton").Visible && Field<Button>(form, "studioOperationCancelButton").Text == "Стоп");
            Field<Button>(form, "studioOperationCancelButton").PerformClick(); Wait(() => sessions[1].Disposed && !(bool)Call(form, "IsAnythingPlaying"));
            check(SameAnalysis(queue, activeId, active.StartedUtc, 50) && analysisStarts == 1 && analysisCancellations == 0
                && Selected(rows, activeId) && geometry.Unchanged(form),
                "3172 repeating Studio preview and using the visible header Stop preserves the existing analysis and its selected row without moving the menu");

            StudioTheme.SetTextScale(125); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            form.MinimumSize = Size.Empty; form.ClientSize = new Size(1008, 640); PumpEvents();
            // Exercise the real resize/font handlers. Do not repair layout in
            // the fixture with PerformLayout or wait for a later preview click.
            foreach (int width in new[] { 1180, 1008, 1180, 1008, 1180, 1008 })
            {
                form.ClientSize = new Size(width, 640); PumpEvents();
                var rootLayout = Field<TableLayoutPanel>(form, "songRecognitionRoot3170");
                check(rootLayout.Controls.OfType<StudioActionRow3122>().All(row =>
                        row.Height >= row.GetPreferredSize(new Size(row.Width, 0)).Height)
                    && ButtonsFit(rootLayout),
                    "3176 resize at 125 percent text to " + width
                        + " applies every wrapped action row before playback or navigation can move the queue");
            }
            Select(rows, readyId); geometry = new Geometry(form);
            var preview = Field<Button>(form, "songRecognitionPreview3170");
            preview.PerformClick(); Wait(() => sessions.Count == 3 && sessions[2].Started);
            Pump(Field<Task>(form, "songRecognitionCommandTask3170"));
            for (int i = 0; i < 8; i++)
            {
                Volatile.Read(ref progress)(SongRecognitionState3170.Recognizing, "Анализ продолжается рядом с готовым MIDI", 51 + i);
                navigation[i % 2 == 0 ? 0 : 7].PerformClick(); PumpEvents(); navigation[8].PerformClick(); PumpEvents();
            }
            check(SameAnalysis(queue, activeId, active.StartedUtc, 58) && analysisStarts == 1 && analysisCancellations == 0
                && Selected(rows, readyId) && ReferenceEquals(activeRow, rows.Items[activeId]) && ReferenceEquals(readyRow, rows.Items[readyId]),
                "3172 result MIDI preview leaves the other task analysing and preserves the user's selected completed result across progress and navigation");
            check(geometry.Unchanged(form) && NavigationMatches(form, 8) && preview.Text == "Пауза" && preview.Enabled
                && Field<Button>(form, "songRecognitionStopPreview3170").Enabled,
                "3172 125 percent narrow layout retains complete menu headings and stable source/result controls while audio and analysis run together");
            Capture(form, "analysis-result-125");

            var latePause = sessions[2].HoldNextCommand(); preview.PerformClick();
            Wait(() => sessions[2].CommandsStarted == 1);
            var source = Field<TextBox>(form, "songRecognitionSource3170"); source.Text = NextSource;
            Select(rows, activeId);
            bool canEnqueue = Field<Button>(form, "songRecognitionStart3170").Enabled;
            bool canCancelAnalysis = Field<Button>(form, "songRecognitionCancel3170").Enabled;
            bool dispatched = false; form.BeginInvoke((Action)(() => dispatched = true)); Wait(() => dispatched);
            check(canEnqueue && canCancelAnalysis && !Field<bool>(form, "songRecognitionCommandBusy3170")
                && Field<bool>(form, "songRecognitionTransportBusy3170") && Field<Button>(form, "songRecognitionStopPreview3170").Enabled,
                "3172 an unacknowledged audio Pause blocks only its transport, keeping queue commands, analysis cancellation and UI dispatch available");
            string nextId = Enqueue(form, queue, NextSource);
            string queueStatus = Field<Label>(form, "songRecognitionStatus3170").Text;
            check(queue.GetSnapshot().Single(job => job.Id == nextId).State == SongRecognitionState3170.Queued
                && nextStarts == 0 && SameAnalysis(queue, activeId, active.StartedUtc, 58) && analysisCancellations == 0,
                "3172 Create MIDI works during a pending audio acknowledgement while the next task waits and the active analysis continues");
            Select(rows, readyId);
            Field<TabPage>(form, "songRecognitionPage3170").ScrollControlIntoView(preview.Parent); PumpEvents();
            Capture(form, "transport-pending-125");
            Field<Button>(form, "songRecognitionStopPreview3170").PerformClick(); Wait(() => sessions[2].Disposed);
            check(!Field<bool>(form, "songRecognitionTransportBusy3170") && preview.Enabled && preview.Text == "Прослушать"
                && Field<Label>(form, "songRecognitionStatus3170").Text == queueStatus,
                "3172 Stop retires the pending audio command immediately and preserves the newer queue action's status message");

            preview.PerformClick(); Wait(() => sessions.Count == 4 && sessions[3].Started);
            Pump(Field<Task>(form, "songRecognitionCommandTask3170"));
            string currentStatus = Field<Label>(form, "songRecognitionStatus3170").Text;
            latePause.TrySetException(new InvalidOperationException("Controlled late audio acknowledgement."));
            Wait(() => sessions[2].CommandsCompleted == 1); PumpEvents();
            check(preview.Enabled && preview.Text == "Пауза" && !sessions[3].IsPaused
                && !Field<bool>(form, "songRecognitionTransportBusy3170") && !Field<bool>(form, "songRecognitionCommandBusy3170")
                && Field<Label>(form, "songRecognitionStatus3170").Text == currentStatus,
                "3172 a late failed Pause from a stopped session cannot disable the restarted preview or overwrite its current status");

            var lateSeek = sessions[3].HoldNextCommand(); Field<StudioSeekBar315>(form, "songRecognitionSeek3170").Value = 250;
            Task oldSeeking = (Task)Call(form, "SeekSongRecognitionPreview3170Async"); Wait(() => sessions[3].CommandsStarted == 1);
            Field<Button>(form, "songRecognitionStopPreview3170").PerformClick(); Wait(() => sessions[3].Disposed);
            preview.PerformClick(); Wait(() => sessions.Count == 5 && sessions[4].Started);
            Pump(Field<Task>(form, "songRecognitionCommandTask3170"));
            var currentSeek = sessions[4].HoldNextCommand(); Field<StudioSeekBar315>(form, "songRecognitionSeek3170").Value = 500;
            Task newSeeking = (Task)Call(form, "SeekSongRecognitionPreview3170Async"); Wait(() => sessions[4].CommandsStarted == 1);
            currentStatus = Field<Label>(form, "songRecognitionStatus3170").Text;
            lateSeek.TrySetResult(true); Pump(oldSeeking);
            check(Field<bool>(form, "songRecognitionTransportBusy3170") && !preview.Enabled && preview.Text == "Перемотка…"
                && !Field<StudioSeekBar315>(form, "songRecognitionSeek3170").Enabled && !newSeeking.IsCompleted
                && Field<Label>(form, "songRecognitionStatus3170").Text == currentStatus,
                "3172 an old Seek acknowledgement after Stop/restart cannot clear the new session's pending transport or change its status");
            currentSeek.TrySetResult(true); Pump(newSeeking);
            check(!Field<bool>(form, "songRecognitionTransportBusy3170") && preview.Enabled && preview.Text == "Пауза"
                && sessions[4].PositionMs == 500 && Field<StudioSeekBar315>(form, "songRecognitionSeek3170").Value == 500,
                "3172 only the current audio acknowledgement restores the seek controls at the actual acknowledged position");
            preview.PerformClick(); Wait(() => sessions[4].IsPaused && preview.Text == "Продолжить");
            preview.PerformClick(); Wait(() => !sessions[4].IsPaused && preview.Text == "Пауза");
            Volatile.Read(ref progress)(SongRecognitionState3170.Recognizing, "Анализ продолжен без потери этапа", 90); PumpEvents();
            check(SameAnalysis(queue, activeId, active.StartedUtc, 90) && analysisStarts == 1 && analysisCancellations == 0
                && Selected(rows, readyId) && geometry.Unchanged(form) && Autoplayer.CurrentDocumentRevision == documentRevision
                && Serialize(Autoplayer.CaptureDocument()) == document && sink.Calls == 0,
                "3172 repeated Stop, restart, pause and seek preserve the original analysis progress, chosen result, narrow layout and Studio document");

            var delayedExit = sessions[4].HoldExit();
            Field<ComboBox>(form, "songRecognitionPreviewMode3170").SelectedIndex = 1;
            preview.PerformClick();
            Wait(() => Field<bool>(form, "songRecognitionPreviewRequestBusy3172")
                && Field<CancellationTokenSource>(form, "songRecognitionPreviewCancellation3170").IsCancellationRequested);
            Select(rows, activeId); source.Text = ReadySource;
            bool switchDispatched = false; form.BeginInvoke((Action)(() => switchDispatched = true)); Wait(() => switchDispatched);
            check(!Field<bool>(form, "songRecognitionCommandBusy3170") && Field<Button>(form, "songRecognitionStart3170").Enabled
                && Field<Button>(form, "songRecognitionCancel3170").Enabled && Field<Button>(form, "songRecognitionStopPreview3170").Enabled
                && SameAnalysis(queue, activeId, active.StartedUtc, 90) && !sessions[4].Disposed,
                "3172 waiting for old audio cleanup during a result/source switch keeps queue creation, analysis cancellation, Stop and UI dispatch independent");
            Task pendingSwitch = Field<Task>(form, "songRecognitionPreviewRequestTask3172");
            Field<Button>(form, "songRecognitionStopPreview3170").PerformClick(); delayedExit.TrySetResult(true); Pump(pendingSwitch); PumpEvents();
            check(sessions[4].Disposed && sessions.Count == 5 && !(bool)Call(form, "IsAnythingPlaying")
                && !Field<bool>(form, "songRecognitionPreviewRequestBusy3172") && Selected(rows, activeId)
                && SameAnalysis(queue, activeId, active.StartedUtc, 90) && analysisCancellations == 0,
                "3172 a newer Stop during delayed audio cleanup invalidates the pending result switch instead of starting sound after Stop");
            Select(rows, readyId); Field<ComboBox>(form, "songRecognitionPreviewMode3170").SelectedIndex = 0;
            preview.PerformClick(); Wait(() => sessions.Count == 6 && sessions[5].Started);
            Pump(Field<Task>(form, "songRecognitionPreviewRequestTask3172")); PumpEvents();
            check(preview.Enabled && preview.Text == "Пауза" && !Field<bool>(form, "songRecognitionPreviewRequestBusy3172")
                && SameAnalysis(queue, activeId, active.StartedUtc, 90) && geometry.Unchanged(form),
                "3172 a fresh explicit Preview after the completed Stop starts normally without reviving the abandoned switch or disturbing the active analysis");

            navigation[0].PerformClick(); PumpEvents(); analysisGate.TrySetResult(true);
            Wait(() => queue.GetSnapshot().Single(job => job.Id == activeId).State == SongRecognitionState3170.Ready);
            Wait(() => navigation[8].NotificationDot3170);
            check(tabs.SelectedIndex == 0 && sessions.Count == 6 && !sessions[5].Disposed && nextStarts == 0
                && queue.GetSnapshot().Single(job => job.Id == nextId).State == SongRecognitionState3170.Queued
                && Autoplayer.CurrentDocumentRevision == documentRevision,
                "3172 active analysis can complete during audio without stealing navigation or restarting playback, while the following task still waits");
            navigation[8].PerformClick(); PumpEvents();
            Field<Button>(form, "songRecognitionStopPreview3170").PerformClick();
            Wait(() => sessions[5].Disposed && queue.GetSnapshot().Single(job => job.Id == nextId).State == SongRecognitionState3170.Ready);
            check(workers == 3 && analysisStarts == 1 && analysisCancellations == 0 && nextStarts == 1
                && queue.GetSnapshot().All(job => job.State == SongRecognitionState3170.Ready) && Selected(rows, readyId)
                && geometry.Unchanged(form) && !(bool)Call(form, "IsAnythingPlaying"),
                "3172 stopping audio starts the queued task once after the original analysis finished and leaves every result and selection intact");
            Field<TabPage>(form, "songRecognitionPage3170").ScrollControlIntoView(preview.Parent); PumpEvents();
            Capture(form, "after-stop-125");
            check(File.ReadAllBytes(queue.GetSnapshot().Single(job => job.Id == readyId).SourceMidiPath).SequenceEqual(readyMidi)
                && queue.GetSnapshot().All(job => File.Exists(job.SourceMidiPath)) && sink.Calls == 0,
                "3172 concurrent analysis and repeated preview retain all MIDI results unchanged and send no keyboard events");
            CheckCatalogSwitchStop3172(form, sessions, check);
            navigation[8].PerformClick(); PumpEvents();
            Select(rows, activeId); Field<Button>(form, "songRecognitionOpen3170").PerformClick();
            Pump(Field<Task>(form, "songRecognitionCommandTask3170")); PumpEvents();
            check(tabs.SelectedIndex == 0 && Autoplayer.CaptureDocument().TimedNotes.Count == 2
                && !Field<Panel>(form, "studioContinueCard3130").Visible && !Field<Label>(form, "studioEmptyScore").Visible,
                "3172 the analysis that survived all preview transitions still opens its MIDI notes immediately in Studio through the actual result action");
        }
        finally
        {
            analysisGate.TrySetCanceled(); foreach (var session in sessions) session.ReleaseCommands();
            if (form != null)
            {
                try { Pump((Task)Call(form, "StopManagedPlaybackAsync")); Pump((Task)Call(form, "StopSongRecognition3170Async")); } catch { }
                Set(form, "closeReady", true); form.Close(); form.Dispose();
            }
            else queue?.Dispose();
            Autoplayer.RestoreDocument(previousDocument); Autoplayer.KeyboardSink = previousSink;
            StudioTheme.SetTextScale(previousScale); StudioTheme.Compact = previousCompact;
            GraphicalUserInterface.BackgroundPrefetchDefault = previousPrefetch; GraphicalUserInterface.CatalogPersistenceDefault = previousPersistence;
            foreach (var pair in previousEnvironment) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            try { Directory.Delete(root, true); } catch (IOException) { }
        }
    }

    private static void CheckCatalogSwitchStop3172(GraphicalUserInterface form, List<Session> sessions, Action<bool, string> check)
    {
        object importer = Field<object>(form, "onlinePreviewImporter");
        try
        {
            Set(form, "onlinePreviewImporter", (Func<Uri, string, CancellationToken, Task<VirtualPianoImportResult>>)((uri, title, token) =>
                Task.FromResult(new VirtualPianoImportResult { Title = title, DurationMs = 1000,
                    TimedNotes = new List<TimedNoteEvent> { new TimedNoteEvent { StartMs = 0, DurationMs = 900,
                        MidiNoteNumber = 60, Velocity = 90, Character = 't' } }, MidiEvents = new List<TimedMidiEvent>() })));
            var page = new OnlineSequencerCatalogPage { Page = 1 };
            page.Items.Add(new OnlineSequencerCatalogItem { Id = 317201, Title = "Текущий предпросмотр", Duration = "0:01" });
            page.Items.Add(new OnlineSequencerCatalogItem { Id = 317202, Title = "Выбранная следующая песня", Duration = "0:01" });
            Call(form, "ApplyOnlineCatalogPage", page, Call(form, "CurrentOnlineQuery", 1));
            NeonUiTestRoutes3180.Navigate(form, 6);
            var rows = Field<ListView>(form, "onlineSongs"); rows.Items[0].Selected = true;
            PumpEvents(); Call(form, "SetOnlineBusy", false);
            int initial = sessions.Count; CatalogUi3180Fixture.PreviewSelection(form);
            Wait(() => sessions.Count == initial + 1 && sessions[initial].Started);
            var exit = sessions[initial].HoldExit();
            rows.Items[0].Selected = false; rows.Items[1].Selected = true; PumpEvents(); Call(form, "SetOnlineBusy", false);
            CatalogUi3180Fixture.PreviewSelection(form);
            Wait(() => Field<bool>(form, "onlinePreviewSwitching")
                && Field<CancellationTokenSource>(form, "localPreviewCancellation").IsCancellationRequested);
            CatalogUi3180Fixture.Stop(form); exit.TrySetResult(true);
            Wait(() => sessions[initial].Disposed && !Field<bool>(form, "onlinePreviewSwitching"));
            var selectedMenu = CatalogUi3180Fixture.OpenMore(form);
            var selectedListen = CatalogUi3180Fixture.ShowItem(selectedMenu, "catalog.selection.listen");
            check(sessions.Count == initial + 1 && !(bool)Call(form, "IsAnythingPlaying")
                && selectedListen.Visible && selectedListen.Enabled
                && rows.SelectedItems.Count == 1 && ((OnlineSequencerCatalogItem)rows.SelectedItems[0].Tag).Id == 317202,
                "3172 catalog Stop during a delayed song switch cancels the pending replacement, keeps the new selection and restores the selected-song action");
            selectedListen.PerformClick(); selectedMenu.Close();
            Wait(() => sessions.Count == initial + 2 && sessions[initial + 1].Started);
            check(Field<int>(form, "onlinePreviewSongId") == 317202 && !sessions[initial + 1].Disposed,
                "3172 the catalog accepts a new explicit Preview after Stop without replaying the abandoned request");
            CatalogUi3180Fixture.Stop(form); Wait(() => sessions[initial + 1].Disposed);
        }
        finally
        {
            foreach (var session in sessions) session.ReleaseCommands();
            Pump((Task)Call(form, "StopLocalPreviewAsync")); Set(form, "onlinePreviewImporter", importer);
        }
    }

    private static void CheckFolderRead3172(GraphicalUserInterface form, string root, Action<bool, string> check)
    {
        string folder = Path.Combine(root, "folder-import"), nested = Path.Combine(folder, "nested");
        Directory.CreateDirectory(nested);
        File.WriteAllBytes(Path.Combine(folder, "fixture.mid"), Midi());
        File.WriteAllText(Path.Combine(folder, "fixture.txt"), "123");
        File.WriteAllBytes(Path.Combine(folder, "unsupported.bin"), new byte[] { 1, 2, 3 });
        File.WriteAllText(Path.Combine(nested, "not-recursive.txt"), "456");
        var library = Field<PlaylistLibrary>(form, "playlistLibrary"); int before = library.Entries.Length;
        long revision = Autoplayer.CurrentDocumentRevision; string document = Serialize(Autoplayer.CaptureDocument());
        Pump((Task)Call(form, "AddPlaylistFolder3172Async", folder));
        check(library.Entries.Length == before + 2 && Autoplayer.CurrentDocumentRevision == revision
            && Serialize(Autoplayer.CaptureDocument()) == document,
            "3172 adding a real folder imports only its supported top-level MIDI/text files while preserving the current Studio document");

        string slowFolder = Path.Combine(root, "slow-folder-import"); Directory.CreateDirectory(slowFolder);
        File.WriteAllText(Path.Combine(slowFolder, "01-first.txt"), "789");
        File.WriteAllText(Path.Combine(slowFolder, "02-second.txt"), "qwert");
        before = library.Entries.Length;
        var originalEnumerator = form.PlaylistFolderEnumerator3172;
        var entered = NewGate(); var readerReleased = new ManualResetEventSlim(false);
        CancellationToken listingToken = CancellationToken.None;
        int readerThread = 0, uiThread = Thread.CurrentThread.ManagedThreadId, heartbeats = 0;
        bool dispatched = false; Task reading = null;
        using (var heartbeat = new System.Windows.Forms.Timer { Interval = 15 })
        {
            heartbeat.Tick += (sender, args) => heartbeats++;
            try
            {
                form.PlaylistFolderEnumerator3172 = (directory, token) =>
                {
                    readerThread = Thread.CurrentThread.ManagedThreadId; listingToken = token;
                    return SlowFolderFiles3172(directory, entered, readerReleased);
                };
                heartbeat.Start(); reading = (Task)Call(form, "AddPlaylistFolder3172Async", slowFolder);
                Wait(() => entered.Task.IsCompleted);
                form.BeginInvoke((Action)(() => dispatched = true));
                Wait(() => dispatched && heartbeats >= 3 && Field<Button>(form, "studioOperationCancelButton").Visible);
                check(readerThread != uiThread && !reading.IsCompleted && Field<bool>(form, "importBusy")
                    && Field<Button>(form, "studioOperationCancelButton").Enabled && library.Entries.Length == before,
                    "3172 slow folder enumeration runs away from the UI thread while timer ticks, posted messages and the visible Cancel action remain available");
                Field<Button>(form, "studioOperationCancelButton").PerformClick(); Wait(() => listingToken.IsCancellationRequested);
                readerReleased.Set(); Pump(reading);
                check(library.Entries.Length == before && !Field<bool>(form, "importBusy")
                    && Autoplayer.CurrentDocumentRevision == revision && Serialize(Autoplayer.CaptureDocument()) == document,
                    "3172 cancelling a slow folder read never imports the already discovered partial list and restores document controls without changing Studio");
            }
            finally
            {
                readerReleased.Set();
                if (reading != null) Pump(reading);
                heartbeat.Stop(); form.PlaylistFolderEnumerator3172 = originalEnumerator; readerReleased.Dispose();
            }
        }
    }

    private static IEnumerable<string> SlowFolderFiles3172(string directory, TaskCompletionSource<bool> entered, ManualResetEventSlim release)
    {
        int index = 0;
        foreach (string file in Directory.EnumerateFiles(directory, "*", SearchOption.TopDirectoryOnly).OrderBy(path => path, StringComparer.Ordinal))
        {
            if (index++ == 1)
            {
                // One supported file has already been discovered. The blocked
                // second directory read must not prevent UI dispatch or permit
                // the partial first file to be imported after cancellation.
                entered.TrySetResult(true);
                if (!release.Wait(TimeSpan.FromSeconds(5))) throw new TimeoutException("Controlled folder reader was not released.");
            }
            yield return file;
        }
    }

    private static string Enqueue(GraphicalUserInterface form, SongRecognitionQueue3170 queue, string source)
    {
        Field<TextBox>(form, "songRecognitionSource3170").Text = source;
        Field<Button>(form, "songRecognitionStart3170").PerformClick();
        Pump(Field<Task>(form, "songRecognitionCommandTask3170")); PumpEvents();
        string normalized = SongRecognitionSource3170.Normalize(source);
        return queue.GetSnapshot().Single(job => job.SourceUrl == normalized).Id;
    }
    private static bool SameAnalysis(SongRecognitionQueue3170 queue, string id, DateTime? started, int percent)
    {
        var job = queue.GetSnapshot().Single(item => item.Id == id);
        return job.State == SongRecognitionState3170.Recognizing && job.StartedUtc == started && job.StageProgressPercent == percent;
    }
    private static bool Selected(ListView list, string id)
    { return list.SelectedItems.Count == 1 && list.SelectedItems[0].Name == id; }
    private static void Select(ListView list, string id)
    {
        foreach (ListViewItem item in list.Items) if (item.Name != id) item.Selected = false;
        list.Items[id].Selected = true; list.Items[id].Focused = true; PumpEvents();
    }
    private static bool NavigationMatches(GraphicalUserInterface form, int index)
    {
        var navigation = Field<StudioNavigationButton[]>(form, "studioNavigation");
        var heading = Field<Label>(form, "studioSectionLabel");
        Size measured = TextRenderer.MeasureText(heading.Text, heading.Font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
        return navigation.Count(button => button.Selected) == 1 && navigation[index].Selected
            && heading.Text == Field<TabControl>(form, "tabControl1").TabPages[index].Text
            && heading.ClientSize.Width >= measured.Width && heading.ClientSize.Height >= measured.Height;
    }
    private static bool ButtonsFit(Control root)
    {
        foreach (var button in Descendants(root).OfType<StudioButton>().Where(button => button.Visible))
            using (var graphics = button.CreateGraphics())
                if (!button.GetContentLayout3151(graphics).FitsCaption || !button.Parent.ClientRectangle.Contains(button.Bounds))
                {
                    Console.WriteLine("PREVIEW_BUTTON_CLIPPED control=" + button.Name + " text=" + button.Text
                        + " caption_fits=" + button.GetContentLayout3151(graphics).FitsCaption
                        + " bounds=" + button.Bounds + " parent=" + button.Parent.ClientRectangle);
                    return false;
                }
        return true;
    }
    private static void Capture(Form form, string state)
    {
        string evidence = Environment.GetEnvironmentVariable("PIANINO_SONG_UI_EVIDENCE");
        if (string.IsNullOrWhiteSpace(evidence)) return;
        PumpEvents(); if (Environment.OSVersion.Platform == PlatformID.Win32NT) Marshal.ThrowExceptionForHR(DwmFlush());
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            Directory.CreateDirectory(evidence); bitmap.Save(Path.Combine(evidence, "song-recognition3172-" + state + ".png"), ImageFormat.Png);
        }
    }
    [DllImport("dwmapi.dll")] private static extern int DwmFlush();
    private static byte[] Midi()
    { return new byte[] { 0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,1,0xe0,0x4d,0x54,0x72,0x6b,0,0,0,22,
        0,0x90,60,100,0x83,0x60,0x80,60,0,0,0x90,64,100,0x83,0x60,0x80,64,0,0,0xff,0x2f,0 }; }
    private static TaskCompletionSource<bool> NewGate()
    { return new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously); }
    private static IEnumerable<Control> Descendants(Control root)
    { foreach (Control child in root.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
    private static string Serialize(object value) { return new JavaScriptSerializer().Serialize(value); }
    private static T Field<T>(object owner, string name) { return (T)owner.GetType().GetField(name, Private).GetValue(owner); }
    private static void Set(object owner, string name, object value) { owner.GetType().GetField(name, Private).SetValue(owner, value); }
    private static object Call(object owner, string name, params object[] arguments) { return owner.GetType().GetMethod(name, Private).Invoke(owner, arguments); }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> condition)
    {
        var clock = Stopwatch.StartNew();
        while (!condition())
        { if (clock.Elapsed > TimeSpan.FromSeconds(15)) throw new TimeoutException("Concurrent preview/analysis GUI fixture timed out."); Application.DoEvents(); Thread.Sleep(1); }
        PumpEvents();
    }
    private static void PumpEvents() { for (int i = 0; i < 5; i++) Application.DoEvents(); }
}
