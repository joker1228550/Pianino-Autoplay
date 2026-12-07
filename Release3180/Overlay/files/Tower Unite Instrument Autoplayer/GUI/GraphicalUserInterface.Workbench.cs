using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private readonly Button musicWorkspaceButton = new StudioButton { Name = "MusicWorkspaceButton", Text = "Дорожки…", AccessibleName = "Дорожки и фрагмент композиции" };
        private readonly Button workbenchMenuButton = new StudioButton { Name = "WorkbenchMenuButton", Text = "Инструменты ▾", Dock = DockStyle.Right, Width = 144 };
        private readonly Button detailsButton = new StudioButton { Name = "PlaybackDetailsButton", Text = "Подробнее" };
        private readonly Label studioPositionLabel = new Label { Name = "StudioPositionLabel", AutoEllipsis = true, TextAlign = ContentAlignment.MiddleLeft };
        private readonly DiagnosticRing diagnosticTrace = new DiagnosticRing();
        private readonly Stopwatch diagnosticClock = Stopwatch.StartNew();
        private readonly System.Windows.Forms.Timer diagnosticTimer = new System.Windows.Forms.Timer { Interval = 100 };
        private Task diagnosticWriteTask = Task.CompletedTask;
        private Task workspaceLayoutWriteTask = Task.CompletedTask;
        private readonly object diagnosticWriteGate = new object();
        private double lastDiagnosticTick;
        private bool recordingProblem, temporaryDocumentPlaying;
        private string lastDiagnosticPath;
        private SplitContainer persistedWorkspaceSplitter;
        private double savedPlaylistPaneRatio = .38;
        private bool restoringPane;
        private bool workspaceSplitterUserMove;
        private readonly System.Windows.Forms.Timer workspaceSaveTimer = new System.Windows.Forms.Timer { Interval = 600 };

        private string WorkbenchFolder { get { return WorkspaceStorage.Current.Workspace; } }

        private void InitializeWorkbench()
        {
            InitMusicSessionPosition();
            musicWorkspaceButton.Click += async (s, e) => await GuardWorkbenchAsync(OpenMusicWorkspaceAsync);
            var menu = new StudioContextMenu3150 { Name = "WorkbenchMenu3180" };
            var quickActions = new ToolStripMenuItem("Найти действие…") { ShortcutKeyDisplayString = "Ctrl+K" };
            quickActions.Click += async (s, e) => await ShowQuickActions3140Async();
            menu.Items.Add(quickActions); menu.Items.Add(new ToolStripSeparator());
            quickActionsButton3140.Click += async (s, e) => await ShowQuickActions3140Async();
            toolTip1.SetToolTip(quickActionsButton3140, "Найти действие или раздел · Ctrl+K");
            menu.Items.Add("Настройки…", null, (s, e) => OpenSettingsSection311("interface"));
            var tracksAction3150 = new ToolStripMenuItem("Дорожки и фрагмент…");
            tracksAction3150.Click += async (s, e) => await GuardWorkbenchAsync(OpenMusicWorkspaceAsync);
            var lastGameAction3150 = new ToolStripMenuItem("Подключить последнюю игру") { Name = "ReconnectLastGame3180" };
            lastGameAction3150.Click += async (s, e) => await ReconnectLastGame3130Async();
            var composition = new ToolStripMenuItem("Композиция") { Name = "CompositionTools3174" };
            composition.DropDownItems.Add(tracksAction3150); composition.DropDownItems.Add(lastGameAction3150);
            menu.Items.Add(composition);
            var stableInput3161 = new ToolStripMenuItem(StableGameInputCaption3161) { Name = "StableGameInputAction3161" };
            stableInput3161.Click += async (s, e) => await GuardWorkbenchAsync(PrepareStableGameInput3161Async);
            menu.Items.Add(stableInput3161);
            menu.Opening += (s, e) => stableInput3161.Enabled = !IsDocumentBusy() && !preparingStableGameInput3161;
            menu.Opening += (s, e) => { tracksAction3150.Enabled = musicWorkspaceButton.Enabled; lastGameAction3150.Enabled = reconnectGameButton3130.Enabled; };
            composition.DropDownItems.Add("Параметры текущей партии…", null, async (s, e) => await GuardWorkbenchAsync(OpenCompositionSettings311Async));
            composition.DropDownItems.Add("Композиция и состояние…", null, (s, e) =>
            { if (studioIssue3130 != null) ShowConvenienceIssue3130("Студия и библиотека", studioIssue3130); else OpenPlaybackDetails(); });
            composition.DropDownItems.Add("Что изменится для клавиатуры…", null, async (s, e) => await GuardWorkbenchAsync(ShowKeyboardAdaptation311Async));
            composition.DropDownItems.Add("Продолжить работу…", null, async (s, e) => await GuardWorkbenchAsync(ShowContinueWork311Async));
            composition.DropDownItems.Add("Сохранить исходный MIDI…", null, async (s, e) => await GuardWorkbenchAsync(ExportOriginalMidiAsync));
            menu.Items.Add(new ToolStripSeparator());
            var reports = new ToolStripMenuItem(DiagnosticHubCaption3174 + "…") { Name = "DiagnosticsHubMenu3174" };
            reports.Click += async (s, e) => await OpenDiagnosticsAsync(); menu.Items.Add(reports);
            InitializeGameAudioDiagnostics3173();
            menu.Items.Add(new ToolStripSeparator());
            workbenchMenuButton.Click += (s, e) => menu.Show(workbenchMenuButton, new Point(0, workbenchMenuButton.Height));
            workbenchMenuButton.ContextMenuStrip = menu;
            AddStudioDesignMenu39(menu);
            AddNeonTools3180(menu);
            detailsButton.Click += (s, e) =>
            { if (studioIssue3130 != null) ShowConvenienceIssue3130("Студия и библиотека", studioIssue3130); else OpenPlaybackDetails(); };
            Autoplayer.PlaybackDiagnosticsCompleted += OnPlaybackDiagnosticsCompleted;
            diagnosticTimer.Tick += (s, e) =>
            {
                double now = diagnosticClock.Elapsed.TotalMilliseconds;
                if (recordingProblem || Autoplayer.IsPlaying)
                    diagnosticTrace.Add(new DiagnosticUiSample { ElapsedMs = now, GapMs = lastDiagnosticTick == 0 ? 0 : now - lastDiagnosticTick,
                        PlaybackPositionMs = Autoplayer.CurrentPlaybackPositionMs, ManagedBytes = GC.GetTotalMemory(false), Gen0 = GC.CollectionCount(0), Gen2 = GC.CollectionCount(2) });
                lastDiagnosticTick = now;
                // Keep diagnostic timing samples during game playback, but do
                // not rebuild labels, guide state or a piano-roll viewport in
                // a minimized/hidden window. The next visible tick reads the
                // current position directly rather than replaying missed UI work.
                if (!Visible || WindowState == FormWindowState.Minimized) return;
                RefreshWorkbenchPosition();
                RefreshStudioOverview39();
                musicWorkspaceButton.Enabled = !IsDocumentBusy() && !editorPreparationPending && Autoplayer.HasPlayableSong;
            };
            diagnosticTimer.Start();
            LoadWorkspaceLayout();
            workspaceSaveTimer.Tick += async (s, e) => { workspaceSaveTimer.Stop(); await SaveWorkspaceLayoutAsync(); };
            Disposed += (s, e) =>
            {
                Autoplayer.PlaybackDiagnosticsCompleted -= OnPlaybackDiagnosticsCompleted;
                diagnosticTimer.Stop(); diagnosticTimer.Dispose(); workspaceSaveTimer.Stop(); workspaceSaveTimer.Dispose(); menu.Dispose();
                editorPreparationCancellation?.Cancel();
            };
        }

        private void RefreshWorkbenchPosition()
        {
            RefreshStudioReadiness();
        }

        private async Task GuardWorkbenchAsync(Func<Task> action)
        {
            if (IsDocumentBusy()) { SetPlaylistStatus("Дождитесь завершения операции или нажмите «Стоп».", false); return; }
            try { await action(); }
            catch (OperationCanceledException) { if (!isClosing) SetPlaylistStatus("Действие отменено.", false); }
            catch (Exception error) { if (!isClosing) SetPlaylistStatus(error.Message, true); }
        }

        private async Task OpenExecutionProfilesAsync()
        {
            if (!await FlushEditorAsync()) return;
            string path = Path.Combine(WorkbenchFolder, "execution-profiles.json");
            var store = new KeyboardProfileStore(path);
            var collection = await Task.Run(() => store.Load());
            var profile = Autoplayer.CaptureExecutionProfile();
            if (profile == null && !string.IsNullOrEmpty(collection.SelectedId)) profile = collection.Profiles.Find(p => p.Id == collection.SelectedId);
            string trialFingerprint = null, gameTitle = ""; bool trialPassed = false; KeyboardExecutionProfile lastAccepted = null;
            AudioCalibrationResult completedAudioResult = null;
            while (!isClosing)
            {
                bool audioTrialRequested;
                using (var form = new ExecutionProfileForm(collection, profile, trialFingerprint, trialPassed, gameTitle, lastAccepted, completedAudioResult, SelectedKeyboardProcessName39()))
                {
                    DialogResult choice = form.ShowDialog(this);
                    profile = form.SelectedProfile; lastAccepted = form.LastAcceptedProfile;
                    if (choice == DialogResult.OK)
                    {
                        var selected = KeyboardExecutionProfile.CopyValidated(profile);
                        long revision; Autoplayer.CaptureImportSnapshot(out revision); int generation = documentGeneration;
                        await Task.Run(() => store.Save(form.Collection));
                        if (isClosing || IsDisposed || IsDocumentBusy() || generation != documentGeneration) return;
                        Autoplayer.SetExecutionProfile(selected, revision); documentGeneration++;
                        displayedTimingAnalysis = null; RefreshOutputSummary();
                        SetPlaylistStatus("Профиль «" + selected.Name + "» сохранён и применён к текущей композиции. "
                            + (Autoplayer.KeyboardMode == KeyboardPlaybackMode.ReliableInput
                                ? "Разрешено замедление: интервалы могут увеличиться, а исполнение стать длиннее. Проверьте подготовку перед игрой."
                                : "Заданный темп сохраняется."), false);
                        return;
                    }
                    if (!form.TrialRequested) return;
                    trialFingerprint = profile.ThresholdFingerprint();
                    audioTrialRequested = form.AudioTrialRequested;
                }
                tabControl1.SelectedTab = MainTabPage;
                await studioTabTransitionTask;
                var beforeTrial = Autoplayer.LastPlaybackReport;
                if (audioTrialRequested) completedAudioResult = await RunAudioCalibrationTrial39Async(profile);
                else { completedAudioResult = null; await PlayPreparedSegmentFromWorkspaceAsync(KeyboardCalibration.CreateGameTrial(profile), false, false); }
                var report = Autoplayer.LastPlaybackReport;
                trialPassed = report != null && !ReferenceEquals(report, beforeTrial) && report.Profile != null
                    && report.Profile.ThresholdFingerprint() == trialFingerprint && report.Status == "completed" && report.CompletedPasses == 1 && report.SentAttacks == 60;
                gameTitle = PlaybackWindows.GetTitle(selectedKeyboardTarget);
                if (trialPassed)
                {
                    trialFingerprint = BindProfileToSelectedGame39(profile);
                    if (completedAudioResult != null) completedAudioResult.ProfileFingerprint = trialFingerprint;
                }
            }
        }

        private Task OpenDiagnosticsAsync()
        {
            // Read-only access is available during playback and recognition.
            // The one modeless window never owns these ongoing operations.
            ShowDiagnosticHub3174();
            return Task.CompletedTask;
        }

        private void OpenPlaybackDetails()
        {
            var form = new DarkUI.Forms.DarkForm { Text = "Композиция и состояние", StartPosition = FormStartPosition.CenterParent, ClientSize = new Size(740, 430), MinimumSize = new Size(600, 360) };
            var text = new RichTextBox { Dock = DockStyle.Fill, ReadOnly = true, DetectUrls = false, BackColor = Color.FromArgb(255, StudioTheme.Input),
                Text = (lastLoadedSongTitle ?? "Композиция") + "\n\n" + (studioOutputDetails ?? OutputStatusLabel.Text) + "\n\n" + PlaylistStatusLabel.Text
                    + (ErrorLabel.Visible ? "\n\n" + ErrorLabel.Text : "")
                    + "\n\n" + TimingAnalysisLabel.Text };
            var reportButton = new StudioButton { Text = DiagnosticHubCaption3174 + "…", Dock = DockStyle.Bottom, AutoSize = true };
            bool reportsRequested = false;
            reportButton.Click += (s, e) => { reportsRequested = true; form.Close(); };
            form.Controls.Add(text); form.Controls.Add(reportButton); StudioTheme.Apply(form); using (form) form.ShowDialog(this);
            if (reportsRequested) ShowDiagnosticHub3174();
        }

        private async Task ToggleProblemRecordingAsync()
        {
            recordingProblem = !recordingProblem;
            diagnosticHub3174?.RefreshState3174();
            if (recordingProblem)
            { diagnosticTrace.Clear(); lastDiagnosticTick = diagnosticClock.Elapsed.TotalMilliseconds; SetPlaylistStatus("Запись включена. Повторите задержку, затем завершите запись в «Отчёт и данные».", false); }
            else
            {
                var last = Autoplayer.LastPlaybackReport;
                object report = new { Schema = 1, Version = typeof(Autoplayer).Assembly.GetName().Version.ToString(3), Kind = "User requested UI trace", LastPlayback = last,
                    UiSamples = diagnosticTrace.Snapshot(), Environment = Environment.OSVersion.ToString(), ActivePlayback = Autoplayer.IsPlaying };
                await QueueDiagnosticWriteAsync(report);
            }
        }

        private void OnPlaybackDiagnosticsCompleted(PlaybackRunReport report)
        {
            report.UiSamples = diagnosticTrace.Snapshot();
            if (report.Status == "error" || recordingProblem) { Task saving = QueueDiagnosticWriteAsync(report); }
        }

        private Task QueueDiagnosticWriteAsync(object report)
        {
            lock (diagnosticWriteGate)
            {
                Task previous = diagnosticWriteTask;
                diagnosticWriteTask = Task.Run(async () =>
                {
                    try
                    {
                        await previous.ConfigureAwait(false);
                        string saved = PlaybackDiagnosticFiles.Save(report, Application.StartupPath, Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData));
                        lastDiagnosticPath = saved;
                        PostToUi(() => SetPlaylistStatus("Журнал сохранён. Полный отчёт можно получить в «Отчёт и данные».", false));
                    }
                    catch (Exception error) { PostToUi(() => SetPlaylistStatus("Не удалось сохранить диагностику: " + error.Message, true)); }
                });
                return diagnosticWriteTask;
            }
        }

        private void OpenDiagnosticDirectory()
        {
            try
            {
                string path = WorkspaceStorage.Current.CommonProfile;
                Directory.CreateDirectory(path);
                DiagnosticDirectoryLauncher3174(path);
            }
            catch (Exception error) { SetPlaylistStatus("Не удалось открыть папку данных: " + error.Message, true); }
        }

        // Explicit fragment/calibration playback shares the Studio's cancellation and target-window policy.
        private async Task PlayPreparedSegmentFromWorkspaceAsync(SongDocument segment, bool repeat, bool? automaticOverride = null, CancellationToken requestedCancellation = default(CancellationToken))
        {
            long acceptedStartEpoch = studioShortcutOrder3123.CaptureStart();
            requestedCancellation.ThrowIfCancellationRequested();
            if (IsDocumentBusy() || !await FlushEditorAsync()) return;
            requestedCancellation.ThrowIfCancellationRequested();
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch) || isClosing || IsDisposed || IsDocumentBusy()) return;
            long revision = Autoplayer.CurrentDocumentRevision;
            tabControl1.SelectedTab = MainTabPage;
            await studioTabTransitionTask;
            requestedCancellation.ThrowIfCancellationRequested();
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)
                || isClosing || IsDisposed || IsDocumentBusy() || tabControl1.SelectedTab != MainTabPage
                || revision != Autoplayer.CurrentDocumentRevision) return;
            playbackCancellation = CancellationTokenSource.CreateLinkedTokenSource(requestedCancellation, lifetimeCancellation.Token);
            NeonSessionStarted3180(playbackCancellation, 0, lastLoadedSongTitle ?? MainSongMetaLabel.Text, false, false);
            managedPlaybackStop3175 = new PlaybackStopSignal3175();
            PublishStudioShortcutSnapshot();
            if (!studioShortcutOrder3123.IsCurrent(acceptedStartEpoch)) playbackCancellation.Cancel();
            temporaryDocumentPlaying = isSelectionPlaying = true; lastPlaybackError = null;
            SetDocumentBusyControls();
            playbackTask = RunWorkspaceSegmentAsync(segment, repeat, automaticOverride, playbackCancellation, managedPlaybackStop3175);
            await playbackTask;
        }

        private async Task RunWorkspaceSegmentAsync(SongDocument segment, bool repeat, bool? automaticOverride, CancellationTokenSource cancellation,
            PlaybackStopSignal3175 stopSignal)
        {
            await Task.Yield();
            var musicPosition = BeginTemporaryMusicPosition();
            bool wasAutomatic = Autoplayer.AutoTuneKeyboard, wasLoop = Autoplayer.Loop;
            var wasMode = Autoplayer.KeyboardMode;
            PreparedSongDocument original = null; bool changed = false;
            string completion = "Фрагмент завершён."; bool failed = false, completedPlayback = false;
            try
            {
                long revision; var source = Autoplayer.CaptureImportSnapshot(out revision);
                var token = cancellation.Token;
                var prepared = await Task.Run(() =>
                {
                    token.ThrowIfCancellationRequested(); original = SongDocumentCodec.Prepare(source);
                    var result = SongDocumentCodec.Prepare(segment); token.ThrowIfCancellationRequested(); return result;
                }, token);
                token.ThrowIfCancellationRequested();
                Autoplayer.RestorePreparedDocument(prepared, revision); changed = true;
                if (automaticOverride.HasValue) { Autoplayer.AutoTuneKeyboard = automaticOverride.Value; Autoplayer.KeyboardMode = KeyboardPlaybackMode.PreserveTempo; }
                Autoplayer.Loop = repeat;
                IntPtr target = await CapturePlaybackTargetAsync(IsSelectedKeyboardTargetValid() ? selectedKeyboardTarget : IntPtr.Zero, token);
                uint pid = PlaybackWindows.GetProcessId(target);
                Autoplayer.FocusValidator = () => IsCapturedTargetCurrent(target, pid);
                var previousReport = Autoplayer.LastPlaybackReport;
                long playbackRevision = Autoplayer.CurrentDocumentRevision;
                try { using (token.Register(() => Autoplayer.StopSong(stopSignal.CancellationCause))) await Autoplayer.StartPlaybackAsync(); }
                finally { completedPlayback = NeonCaptureKeyboardResult3180(cancellation, previousReport, playbackRevision); }
                token.ThrowIfCancellationRequested();
                if (!string.IsNullOrEmpty(lastPlaybackError)) { completion = lastPlaybackError; failed = true; }
            }
            catch (OperationCanceledException) { completion = "Фрагмент остановлен. Полная композиция сохранена."; }
            catch (Exception error) { completion = "Не удалось проиграть фрагмент: " + error.Message; failed = true; }
            finally
            {
                bool restoredOriginal = false;
                try
                {
                    await Autoplayer.StopPlaybackAsync();
                    if (changed && original != null) { Autoplayer.RestorePreparedDocument(original); restoredOriginal = true; }
                }
                catch (Exception error) { failed = true; completion = "Ошибка завершения фрагмента: " + error.Message; }
                finally
                {
                    Autoplayer.AutoTuneKeyboard = wasAutomatic; Autoplayer.KeyboardMode = wasMode; Autoplayer.Loop = wasLoop;
                    EndTemporaryMusicPosition(musicPosition, restoredOriginal);
                    Autoplayer.FocusValidator = null; temporaryDocumentPlaying = isSelectionPlaying = false;
                    NeonSessionEnded3180(cancellation, completedPlayback && !cancellation.IsCancellationRequested, failed, completion);
                    playbackCancellation = null; managedPlaybackStop3175 = null; PublishStudioShortcutSnapshot(); cancellation.Dispose();
                    if (!isClosing && !IsDisposed) { RefreshDocumentModeControls(); SetDocumentBusyControls(); SetPlaylistStatus(completion, failed); }
                }
            }
        }

        private sealed class WorkspaceViewState
        {
            public double PlaylistPaneRatio { get; set; } = .38;
            public int WindowX { get; set; }
            public int WindowY { get; set; }
            public int WindowWidth { get; set; }
            public int WindowHeight { get; set; }
            public bool Maximized { get; set; }
        }
        private WorkspaceViewState restoredWorkspaceView;
        private bool workspaceWasMaximized;
        private void LoadWorkspaceLayout()
        {
            try
            {
                string path = Path.Combine(WorkbenchFolder, "view.json");
                if (File.Exists(path) && new FileInfo(path).Length < 4096)
                {
                    var state = new JavaScriptSerializer().Deserialize<WorkspaceViewState>(File.ReadAllText(path));
                    if (state != null && state.PlaylistPaneRatio >= .25 && state.PlaylistPaneRatio <= .65) savedPlaylistPaneRatio = state.PlaylistPaneRatio;
                    if (state != null && state.WindowWidth >= 400 && state.WindowWidth <= 16384 && state.WindowHeight >= 300 && state.WindowHeight <= 16384
                        && Math.Abs((long)state.WindowX) <= 100000 && Math.Abs((long)state.WindowY) <= 100000) restoredWorkspaceView = state;
                }
            }
            catch (Exception error) { Trace.TraceWarning("Workspace layout: " + error.Message); }
            var found = Controls.Find("StudioWorkspaceSplitter", true);
            if (found.Length == 0) return; persistedWorkspaceSplitter = found[0] as SplitContainer;
            if (persistedWorkspaceSplitter == null) return;
            // SplitterMoved also follows ordinary window/layout resizing.
            // A single native arrow-key step commits on KeyUp without raising
            // SplitterMoving (that event begins on key repeat). Track the real
            // KeyDown as well, then persist only the completed SplitterMoved.
            int splitterMoveVersion = 0;
            persistedWorkspaceSplitter.SplitterMoving += (s, e) =>
            {
                splitterMoveVersion++;
                workspaceSplitterUserMove = !e.Cancel && !restoringPane && Visible
                    && persistedWorkspaceSplitter.Orientation == Orientation.Vertical;
            };
            persistedWorkspaceSplitter.SplitterMoved += (s, e) =>
            {
                if (restoringPane) return;
                bool userMove = workspaceSplitterUserMove; workspaceSplitterUserMove = false;
                int available = persistedWorkspaceSplitter.Width - persistedWorkspaceSplitter.SplitterWidth;
                if (!userMove || !Visible || available <= 0
                    || persistedWorkspaceSplitter.Orientation != Orientation.Vertical) return;
                savedPlaylistPaneRatio = Math.Max(.25, Math.Min(.65, (double)persistedWorkspaceSplitter.Panel2.Width / available));
                workspaceSaveTimer.Stop(); workspaceSaveTimer.Start();
            };
            persistedWorkspaceSplitter.LostFocus += (s, e) => { splitterMoveVersion++; workspaceSplitterUserMove = false; };
            persistedWorkspaceSplitter.KeyDown += (s, e) =>
            {
                if (e.KeyCode == Keys.Escape) { splitterMoveVersion++; workspaceSplitterUserMove = false; return; }
                if (e.KeyData != Keys.Left && e.KeyData != Keys.Right && e.KeyData != Keys.Up && e.KeyData != Keys.Down) return;
                splitterMoveVersion++;
                workspaceSplitterUserMove = !restoringPane && Visible && persistedWorkspaceSplitter.Focused
                    && !persistedWorkspaceSplitter.IsSplitterFixed && persistedWorkspaceSplitter.Orientation == Orientation.Vertical;
            };
            persistedWorkspaceSplitter.KeyUp += (s, e) =>
            {
                if (!workspaceSplitterUserMove || (e.KeyData != Keys.Left && e.KeyData != Keys.Right
                    && e.KeyData != Keys.Up && e.KeyData != Keys.Down)) return;
                // Native OnKeyUp raises KeyUp before applying the new distance.
                // Retire an unconsumed intent after that commit, including an
                // arrow pressed against a panel limit, without clearing a later
                // mouse/key gesture that starts before this callback executes.
                int completedMoveVersion = splitterMoveVersion;
                try { persistedWorkspaceSplitter.BeginInvoke(new Action(() =>
                { if (splitterMoveVersion == completedMoveVersion) workspaceSplitterUserMove = false; })); }
                catch (InvalidOperationException) { workspaceSplitterUserMove = false; }
            };
            ResizeEnd += (s, e) => { if (Visible && !isClosing) { workspaceSaveTimer.Stop(); workspaceSaveTimer.Start(); } };
            Resize += (s, e) => { if (WindowState != FormWindowState.Minimized) workspaceWasMaximized = WindowState == FormWindowState.Maximized; };
        }
        private void RestoreWorkspaceWindowBeforeShow3150()
        {
            if (restoredWorkspaceView == null) return;
            var state = restoredWorkspaceView;
            // Manual positioning prevents CenterScreen from replacing the
            // restored monitor/position between Load and the first paint.
            StartPosition = FormStartPosition.Manual;
            Bounds = WorkspaceWindowPlacement.Restore(new Rectangle(state.WindowX, state.WindowY, state.WindowWidth, state.WindowHeight),
                Screen.AllScreens.Select(screen => screen.WorkingArea).ToArray(), MinimumSize);
            workspaceWasMaximized = state.Maximized;
            if (state.Maximized) WindowState = FormWindowState.Maximized;
        }
        private void RestoreWorkspaceSplitter()
        {
            workspaceSplitterUserMove = false;
            // The saved value describes the side-by-side playlist width. The
            // narrow stacked view owns its own height and must not overwrite it.
            if (persistedWorkspaceSplitter == null || persistedWorkspaceSplitter.Orientation != Orientation.Vertical) return;
            int available = persistedWorkspaceSplitter.Width - persistedWorkspaceSplitter.SplitterWidth;
            if (available < persistedWorkspaceSplitter.Panel1MinSize + persistedWorkspaceSplitter.Panel2MinSize) return;
            restoringPane = true;
            try { persistedWorkspaceSplitter.SplitterDistance = Math.Max(persistedWorkspaceSplitter.Panel1MinSize,
                Math.Min(available - persistedWorkspaceSplitter.Panel2MinSize, (int)(available * (1 - savedPlaylistPaneRatio)))); }
            finally { restoringPane = false; }
        }
        private Task SaveWorkspaceLayoutAsync()
        {
            string folder = WorkbenchFolder;
            Rectangle window = WindowState == FormWindowState.Normal ? Bounds : RestoreBounds;
            var state = new WorkspaceViewState { PlaylistPaneRatio = savedPlaylistPaneRatio,
                WindowX = window.X, WindowY = window.Y, WindowWidth = window.Width, WindowHeight = window.Height,
                Maximized = WindowState == FormWindowState.Maximized || (WindowState == FormWindowState.Minimized && workspaceWasMaximized) };
            Task previous = workspaceLayoutWriteTask;
            workspaceLayoutWriteTask = Task.Run(async () =>
            {
                try
                {
                    await previous.ConfigureAwait(false);
                    Directory.CreateDirectory(folder); string path = Path.Combine(folder, "view.json");
                    string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
                    try
                    {
                        File.WriteAllText(temporary, new JavaScriptSerializer().Serialize(state));
                        if (File.Exists(path)) File.Replace(temporary, path, null); else File.Move(temporary, path);
                    }
                    finally { if (File.Exists(temporary)) File.Delete(temporary); }
                }
                catch (Exception error) { Trace.TraceWarning("Workspace layout: " + error.Message); }
            });
            return workspaceLayoutWriteTask;
        }

        private void ShowUpdateManager()
        {
            using (var form = new UpdateForm(Application.StartupPath, automaticUpdates))
            {
                form.InstallRequested += (s, e) =>
                {
                    if (IsDocumentBusy() || editorPreparationPending) throw new InvalidOperationException("Перед обновлением остановите исполнение и дождитесь подготовки.");
                    var helper = Core.Updates.UpdateLauncher.Start(Application.StartupPath, form.PreparedUpdate, form.IsRollbackRequested);
                    helper.Dispose();
                    form.CompleteHandoff();
                };
                if (form.ShowDialog(this) == DialogResult.OK) Close();
            }
        }

        private async Task OpenUpdateManagerAsync()
        {
            if (IsDocumentBusy() || !await FlushEditorAsync()) return;
            await Task.Yield();
            if (isClosing || IsDisposed || IsDocumentBusy()) return;
            ShowUpdateManager();
        }
    }
}
