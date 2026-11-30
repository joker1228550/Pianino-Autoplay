using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Real shown WinForms windows, owned temporary data, and a keyboard sink which
// never sends Windows input. No user audio, game process or model is required.
internal static class DiagnosticsHub3174GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Downs, Ups;
        public void KeyDown(VirtualKeyCode key) { Interlocked.Increment(ref Downs); }
        public void KeyUp(VirtualKeyCode key) { Interlocked.Increment(ref Ups); }
    }

    internal static void Run(Action<bool, string> check)
    {
        check(Thread.CurrentThread.GetApartmentState() == ApartmentState.STA && Application.MessageLoop
            && SynchronizationContext.Current is WindowsFormsSynchronizationContext,
            "3174 diagnostics GUI runs on the native STA message loop and WinForms synchronization context");
        var original = Autoplayer.CaptureDocument(); var originalSink = Autoplayer.KeyboardSink;
        var originalFocus = Autoplayer.FocusValidator; bool originalLoop = Autoplayer.Loop;
        int scale = StudioTheme.TextScalePercent; bool compact = StudioTheme.Compact;
        bool prefetch = GraphicalUserInterface.BackgroundPrefetchDefault, persistence = GraphicalUserInterface.CatalogPersistenceDefault;
        string[] names = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA" };
        var environment = names.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var storageField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object previousStorage = storageField.GetValue(null);
        string root = Path.Combine(Path.GetTempPath(), "pianino-diagnostics-ui3174-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(root);
            Environment.SetEnvironmentVariable(names[0], root);
            Environment.SetEnvironmentVariable(names[1], Path.Combine(root, "settings"));
            Environment.SetEnvironmentVariable(names[2], Path.Combine(root, "playlist"));
            Environment.SetEnvironmentVariable(names[3], Path.Combine(root, "browser"));
            Environment.SetEnvironmentVariable(names[4], Path.Combine(root, "logs"));
            Environment.SetEnvironmentVariable(names[5], "1"); storageField.SetValue(null, null);
            GraphicalUserInterface.BackgroundPrefetchDefault = GraphicalUserInterface.CatalogPersistenceDefault = false;
            AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Off).Save(UpdateLauncher.WorkDirectory);
            StudioTheme.Compact = false;
            CheckMigrationProgress(check);
            foreach (int percent in new[] { 100, 125 }) CheckSimpleWindows(check, percent, root);
            CheckClosingExport(check, root);
            CheckMainIntegration(check, root);
        }
        finally
        {
            Pump(Autoplayer.StopPlaybackAsync()); Autoplayer.RestoreDocument(original);
            Autoplayer.KeyboardSink = originalSink; Autoplayer.FocusValidator = originalFocus; Autoplayer.Loop = originalLoop;
            StudioTheme.SetTextScale(scale); StudioTheme.Compact = compact;
            GraphicalUserInterface.BackgroundPrefetchDefault = prefetch; GraphicalUserInterface.CatalogPersistenceDefault = persistence;
            storageField.SetValue(null, previousStorage); foreach (var pair in environment) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            try { Directory.Delete(root, true); } catch (IOException) { }
        }
    }

    private static void CheckMigrationProgress(Action<bool, string> check)
    {
        int workerThread = 0, uiThread = Thread.CurrentThread.ManagedThreadId;
        bool done = WorkspaceMigrationStartup3174.Initialize((token, progress) => { workerThread = Thread.CurrentThread.ManagedThreadId; progress(4); });
        check(done && workerThread != uiThread && !Application.OpenForms.Cast<Form>().Any(form => form is WorkspaceMigrationProgressForm3174),
            "3174 a fast completed migration runs off the UI thread and creates no flashing progress window");
        bool originalError = false;
        try { WorkspaceMigrationStartup3174.Initialize((token, progress) => { throw new IOException("controlled migration failure"); }); }
        catch (IOException error) { originalError = error.Message == "controlled migration failure"; }
        check(originalError, "3174 startup migration propagates the original failure instead of silently starting with an incomplete profile");
        using (var cancellation = new CancellationTokenSource())
        {
            var completion = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            using (var window = new WorkspaceMigrationProgressForm3174(completion.Task, cancellation, () => 41))
            {
                window.Show(); Settle(window);
                check(Find<Label>(window, "MigrationCount3174").Text.Contains("41")
                    && Find<ProgressBar>(window, "MigrationProgress3174").Style == ProgressBarStyle.Marquee,
                    "3174 first-start migration shows verified file progress without inventing a completion percentage");
                window.Close(); Settle(window);
                check(cancellation.IsCancellationRequested && window.Visible && !window.IsDisposed && !completion.Task.IsCompleted,
                    "3174 closing migration requests cancellation and keeps its message loop alive until the worker saves its checkpoint");
                completion.SetCanceled(); Wait(() => window.IsDisposed);
                check(window.IsDisposed && completion.Task.IsCanceled,
                    "3174 migration window closes only after the cancelled worker has finished");
            }
        }
    }

    private static DiagnosticHubActions3174 VisualActions()
    {
        return new DiagnosticHubActions3174 {
            SaveFullReportAsync = (report, description, token) => Task.FromResult("fixture-not-exported.zip"),
            OpenDataFolder = () => { }, ClearCacheAsync = () => Task.CompletedTask,
            ToggleProblemRecordingAsync = () => Task.CompletedTask, AudioActionAsync = () => Task.CompletedTask,
            OpenAudioResultAsync = () => Task.CompletedTask, CanRunChecks = () => true,
            StatusText = () => "Программа готова к работе.\nЕсть незавершённая звуковая запись. Её состояние видно в результате проверки.",
            AudioActionText = () => "Проверить звук в игре", IsRecordingProblem = () => false, IsAudioCaptureRunning = () => false };
    }

    private static void CheckSimpleWindows(Action<bool, string> check, int percent, string directory)
    {
        StudioTheme.SetTextScale(percent);
        PlaybackRunReport latest = new PlaybackRunReport { SourceName = "Первое исполнение", Status = "stopped" };
        var actions = VisualActions(); actions.LatestPlaybackReport = () => latest;
        using (var hub = new DiagnosticsForm(latest, null, actions))
        {
            ShowNarrow(hub); Wait(() => Field<Task>(hub, "operation").IsCompleted); hub.RefreshState3174();
            var scroll = Find<Panel>(hub, "DiagnosticsScroll3174");
            check(!Find<Panel>(hub, "DiagnosticsAdvanced3174").Visible
                && Find<Button>(hub, "DiagnosticsSaveFull3174").Text == "Сохранить полный отчёт"
                && Find<Button>(hub, "DiagnosticsData3174").Text == "Открыть папку данных"
                && Find<Button>(hub, "DiagnosticsCleanup3174").Text == "Очистить лишнее",
                "3174 hub " + percent + "% opens with three plain primary actions and one collapsed technical section");
            check(Find<Label>(hub, "DiagnosticsExportHelp3174").Text.Contains("Незавершённые задачи продолжат работу")
                && Find<Label>(hub, "DiagnosticsSummary3174").Text.Contains("незавершённая"),
                "3174 hub " + percent + "% explicitly keeps incomplete work separate from completed results");
            check(scroll.AutoScrollPosition.Y == 0 && InViewport(scroll, Find<Label>(hub, "DiagnosticsExportHelp3174")),
                "3174 hub " + percent + "% first view stays at the introduction instead of jumping to a focused control below it"
                + ViewportFailure(scroll, Find<Label>(hub, "DiagnosticsExportHelp3174")));
            CheckButtons(hub, check, "hub " + percent + "%", "DiagnosticsSaveFull3174", "DiagnosticsData3174", "DiagnosticsCleanup3174", "DiagnosticsClose3174");
            Capture(hub, "diagnostics-hub3174-" + percent + "-narrow");
            latest = new PlaybackRunReport { SourceName = "Второе исполнение", Status = "completed" }; hub.RefreshState3174();
            check(ReferenceEquals(Field<object>(hub, "report"), latest) && Field<RichTextBox>(hub, "details").Text.Contains("Второе исполнение"),
                "3174 modeless hub " + percent + "% refreshes the actual last playback report while staying open");
            Find<Button>(hub, "DiagnosticsDetailsToggle3174").PerformClick(); Settle(hub);
            var description = Find<TextBox>(hub, "DiagnosticsDescription3174");
            scroll.ScrollControlIntoView(description); Settle(hub);
            check(Find<Panel>(hub, "DiagnosticsAdvanced3174").Visible && InViewport(scroll, description),
                "3174 hub " + percent + "% exposes optional description through the single scrollable disclosure" + ViewportFailure(scroll, description));
            scroll.ScrollControlIntoView(Field<Button>(hub, "playback")); Settle(hub);
            check(InViewport(scroll, Field<Button>(hub, "playback")),
                "3174 hub " + percent + "% keeps the advanced playback check reachable in a narrow window" + ViewportFailure(scroll, Field<Button>(hub, "playback")));
            bool focused = Field<Button>(hub, "playback").Focus(); Settle(hub);
            check(focused && InViewport(scroll, Field<Button>(hub, "playback")),
                "3174 hub " + percent + "% reveals a newly focused advanced action for keyboard navigation"
                + ViewportFailure(scroll, Field<Button>(hub, "playback")));
            CheckButtons(hub, check, "expanded hub " + percent + "%", "DiagnosticsSaveFull3174", "DiagnosticsData3174", "DiagnosticsCleanup3174", "DiagnosticsClose3174");
            scroll.AutoScrollPosition = Point.Empty; Settle(hub); Capture(hub, "diagnostics-hub3174-" + percent + "-expanded");
            if (percent == 100)
            {
                Task manual = (Task)Call(hub, "RunStudioAsync"); Set(hub, "operation", manual); Pump(manual);
                object result = Field<object>(hub, "report"); latest = new PlaybackRunReport { SourceName = "Новое исполнение после проверки" }; hub.RefreshState3174();
                check(result != null && ReferenceEquals(Field<object>(hub, "report"), result)
                    && Field<RichTextBox>(hub, "details").Text.StartsWith("Проверка студии ·", StringComparison.Ordinal),
                    "3174 a real manual editor probe remains the selected dated report after later playback refreshes");
            }
            hub.Close();
        }
        string recognitionFixture = Path.Combine(WorkspaceStorage.Current.Recognition, "runtime", "synthetic");
        try
        {
        Directory.CreateDirectory(LongPathFileSystem312.ForIo(Path.Combine(recognitionFixture, "models")));
        Directory.CreateDirectory(LongPathFileSystem312.ForIo(Path.Combine(recognitionFixture, "Lib")));
        File.WriteAllBytes(LongPathFileSystem312.ForIo(Path.Combine(recognitionFixture, "models", "fixture.model")), new byte[3072]);
        File.WriteAllBytes(LongPathFileSystem312.ForIo(Path.Combine(recognitionFixture, "Lib", "fixture.runtime")), new byte[5120]);
        int cleanups = 0;
        using (var cache = new StorageForm(WorkspaceStorage.Current,
            token => Task.FromResult(new StorageUsageItem { Id = StorageForm.BrowserCacheId, Name = "Кэш браузера", Bytes = 4096, Files = 1, CanClear = true }),
            token => { cleanups++; return Task.FromResult(new StorageCleanupResult()); }))
        {
            ShowNarrow(cache); Wait(() => Field<CancellationTokenSource>(cache, "cancellation") == null);
            check(!Find<Panel>(cache, "StorageAdvanced3174").Visible && cleanups == 0
                && Find<Label>(cache, "StorageSummary3174").Text.Contains("незавершённый анализ"),
                "3174 cache " + percent + "% first shows the safe action and protected data without running cleanup");
            var summary = Find<Label>(cache, "StorageSimpleTotals3174");
            var cacheScroll = Find<Panel>(cache, "StorageScroll3174");
            var measured = Field<StorageUsageItem[]>(cache, "measured");
            var models = measured.Single(item => item.Id == "recognition-shared-models");
            var runtime = measured.Single(item => item.Id == "recognition-shared-runtime");
            check(models.Bytes == 3072 && runtime.Bytes == 5120 && !models.CanClear && !runtime.CanClear
                && summary.Text.Contains(models.Name + ": " + WorkspaceStorage.SizeText(3072))
                && summary.Text.Contains(runtime.Name + ": " + WorkspaceStorage.SizeText(5120)),
                "3175 cache " + percent + "% shows measured shared model and runtime sizes in the simple summary while keeping both protected");
            cacheScroll.ScrollControlIntoView(summary); Settle(cache);
            check(InViewport(cacheScroll, summary)
                && summary.GetPreferredSize(new Size(summary.ClientSize.Width, 0)).Height <= summary.ClientSize.Height + 1
                && summary.ClientSize.Width <= cacheScroll.ClientSize.Width
                && !cacheScroll.HorizontalScroll.Visible && cacheScroll.AutoScrollPosition.X == 0,
                "3175 cache " + percent + "% fully wraps the populated multi-category summary without horizontal scrolling"
                    + ViewportFailure(cacheScroll, summary));
            CheckButtons(cache, check, "cache " + percent + "%", "StorageClear3174", "StorageClose3174");
            Capture(cache, "cache3174-" + percent + "-narrow");
            Find<Button>(cache, "StorageDetailsToggle3174").PerformClick(); Settle(cache);
            var scroll = Find<Panel>(cache, "StorageScroll3174"); scroll.ScrollControlIntoView(Field<Button>(cache, "clearButton")); Settle(cache);
            check(InViewport(scroll, Field<Button>(cache, "clearButton")) && !Field<ListView>(cache, "protectedUsage").CheckBoxes,
                "3174 cache " + percent + "% retains reachable selective cleanup while saved data cannot be selected for deletion"
                + ViewportFailure(scroll, Field<Button>(cache, "clearButton")));
            cache.Close();
        }
        }
        finally
        { if (Directory.Exists(LongPathFileSystem312.ForIo(recognitionFixture))) Directory.Delete(LongPathFileSystem312.ForIo(recognitionFixture), true); }
        using (var options = new GameAudioOptionsForm3173("Синтетическое пианино · пример"))
        {
            ShowNarrow(options);
            check(!Find<TableLayoutPanel>(options, "GameAudioOptionsAdvanced3174").Visible
                && options.Scope == GameAudioCaptureScope3173.ProcessTree && options.DurationSeconds == 30,
                "3174 audio options " + percent + "% begin with the selected-game 30-second recording and collapsed engineering parameters");
            CheckButtons(options, check, "audio options " + percent + "%", "GameAudioArm3173");
            Capture(options, "audio-options3174-" + percent + "-narrow"); options.Close();
        }
        using (var result = new GameAudioResultForm3173(CompletedTake(), directory, true))
        {
            ShowNarrow(result);
            var meaning = Find<Label>(result, "GameAudioMeaning3174");
            var scroll = Find<Panel>(result, "GameAudioResultScroll3174");
            scroll.ScrollControlIntoView(meaning); Settle(result);
            bool meaningReadable = InViewport(scroll, meaning)
                && meaning.GetPreferredSize(new Size(meaning.ClientSize.Width, 0)).Height <= meaning.ClientSize.Height + 1
                && meaning.ClientSize.Width <= scroll.ClientSize.Width;
            check(!Find<Button>(result, "GameAudioRetry3173").Visible && !Find<Button>(result, "GameAudioRetry3173").Enabled
                && !Find<TableLayoutPanel>(result, "GameAudioResultAdvanced3174").Visible
                && meaning.Text.Contains("не подтверждение игры") && meaningReadable,
                "3174 completed audio result " + percent + "% stays read-only and keeps the full wrapped onset interpretation reachable before technical note details"
                    + (meaningReadable ? "" : ViewportFailure(scroll, meaning)));
            scroll.AutoScrollPosition = Point.Empty; Settle(result);
            CheckButtons(result, check, "audio result " + percent + "%", "GameAudioHub3174");
            Capture(result, "audio-result3174-" + percent + "-narrow");
            Find<Button>(result, "GameAudioHub3174").PerformClick();
            check(result.OpenHubRequested3174 && !result.Visible,
                "3174 audio result " + percent + "% returns to the common report hub instead of exposing another export folder");
        }
    }

    private static void CheckClosingExport(Action<bool, string> check, string directory)
    {
        string saved = Path.Combine(directory, "already-saved.zip"); File.WriteAllBytes(saved, new byte[] { 1, 2, 3 });
        var external = new TaskCompletionSource<bool>(); var exporting = new TaskCompletionSource<string>();
        CancellationToken exportToken = default(CancellationToken);
        var actions = VisualActions(); actions.SaveFullReportAsync = (report, description, token) => { exportToken = token; return exporting.Task; };
        using (var hub = new DiagnosticsForm(null, saved, actions))
        {
            ShowNarrow(hub); Wait(() => Field<Task>(hub, "operation").IsCompleted); hub.RefreshState3174();
            Find<Button>(hub, "DiagnosticsSaveFull3174").PerformClick(); hub.Close(); Settle(hub);
            check(exportToken.IsCancellationRequested && hub.Visible && !external.Task.IsCompleted && File.Exists(saved),
                "3174 closing the hub cancels only its unfinished export and preserves an existing saved ZIP and external task");
            exporting.SetCanceled(); Wait(() => hub.IsDisposed);
            check(File.ReadAllBytes(saved).SequenceEqual(new byte[] { 1, 2, 3 }) && !external.Task.IsCompleted,
                "3174 the hub waits for its export cancellation without deleting finished evidence or completing external work");
        }
    }

    private static void CheckMainIntegration(Action<bool, string> check, string directory)
    {
        StudioTheme.SetTextScale(100); GraphicalUserInterface main = null;
        var analysis = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        using (var analysisCancellation = new CancellationTokenSource())
        try
        {
            main = new GraphicalUserInterface(); Field<IDisposable>(main, "gkh").Dispose(); Field<IDisposable>(main, "automaticUpdates").Dispose();
            Set(main, "onlineAutomaticEnabled", false); Field<System.Windows.Forms.Timer>(main, "diagnosticTimer").Stop();
            main.Show(); Settle(main);
            int queueCreates = 0, analysisStarts = 0;
            main.SongRecognitionQueueFactory3170 = () => { queueCreates++; return new SongRecognitionQueue3170(); };
            main.GameAudioAnalyzer3173 = (capturedTake, store, progress, token) => { analysisStarts++; return Task.FromResult(new GameAudioEvidenceReport3173()); };
            var take = CompletedTake(); take.State = "analyzing";
            Set(main, "gameAudioTake3173", take); Set(main, "gameAudioOperation3173", analysis.Task); Set(main, "gameAudioCancellation3173", analysisCancellation);
            Set(main, "songRecognitionSnapshot3170", new[] { new SongRecognitionJob3170 { Id = "synthetic-pending", State = SongRecognitionState3170.Recognizing } });
            var sink = new NoInput(); Autoplayer.KeyboardSink = sink; Autoplayer.FocusValidator = () => true; Autoplayer.Loop = false;
            Autoplayer.RestoreDocument(new SongDocument { Notes = "135", NormalDelayMs = 12000, FastDelayMs = 6000 }); main.UpdateEverything();
            long revision = Autoplayer.CurrentDocumentRevision; Task playing = Autoplayer.StartPlaybackAsync(); Wait(() => Autoplayer.IsPlaying && sink.Downs > 0);
            Pump((Task)Call(main, "OpenDiagnosticsAsync"));
            var hub = Field<DiagnosticsForm>(main, "diagnosticHub3174"); Wait(() => Field<Task>(hub, "operation").IsCompleted); hub.RefreshState3174();
            Pump((Task)Call(main, "OpenDiagnosticsAsync"));
            check(hub.Visible && !hub.Modal && main.Enabled && ReferenceEquals(hub, Field<DiagnosticsForm>(main, "diagnosticHub3174"))
                && Autoplayer.IsPlaying && queueCreates == 0 && Field<object>(main, "songRecognitionQueue3170") == null,
                "3174 opening and reopening the common hub during playback reuses one modeless window and initializes no recognition queue");
            string openedDirectory = null; main.DiagnosticDirectoryLauncher3174 = path => openedDirectory = path;
            Find<Button>(hub, "DiagnosticsData3174").PerformClick();
            check(openedDirectory == WorkspaceStorage.Current.CommonProfile && Autoplayer.IsPlaying,
                "3174 the common data action resolves the complete application profile without stopping playback");
            Find<Button>(hub, "DiagnosticsSaveFull3174").PerformClick(); Pump(Field<Task>(hub, "operation"));
            string report = Field<string>(hub, "savedPath");
            check(!string.IsNullOrEmpty(report) && File.Exists(report)
                && Path.GetDirectoryName(report) == Path.Combine(WorkspaceStorage.Current.Diagnostics, "reports"),
                "3174 the actual production adapter creates its full ZIP under the application diagnostics directory");
            using (var zip = ZipFile.OpenRead(report))
            {
                var session = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(ReadEntry(zip, "session.json"));
                var song = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(ReadEntry(zip, "current-song.json"));
                check((bool)session["PlaybackActive"] && (bool)session["AudioAnalysisActive"] && (string)song["Notes"] == "135"
                    && zip.GetEntry("ui-trace.json") != null,
                    "3174 full export captures the committed song and simultaneous live playback/analysis instead of requiring idle import state");
            }
            check(Autoplayer.IsPlaying && Autoplayer.CurrentDocumentRevision == revision && !analysis.Task.IsCompleted
                && !analysisCancellation.IsCancellationRequested && analysisStarts == 0 && ReferenceEquals(Field<Task>(main, "gameAudioOperation3173"), analysis.Task),
                "3174 saving a full report neither restarts nor cancels acoustic analysis, changes the song, or stops the active player");
            CheckPendingWriterCancellation(main, check, analysis.Task, analysisCancellation.Token);
            Pump(Autoplayer.StopPlaybackAsync()); Pump(playing); hub.RefreshState3174();
            check(ReferenceEquals(Field<object>(hub, "report"), Autoplayer.LastPlaybackReport) && Autoplayer.LastPlaybackReport.SentAttacks > 0,
                "3174 the already open hub adopts the newly completed real dispatch report");
            analysis.SetResult(true); Set(main, "gameAudioCancellation3173", null);
            Call(main, "OpenSettingsSection311", "storage"); Settle(main);
            var section = Find<FlowLayoutPanel>(main, "SettingsSection_storage");
            var settingsAction = Descendants(section).OfType<Button>().Single(button => button.Text == GraphicalUserInterface.DiagnosticHubCaption3174 + "…");
            settingsAction.PerformClick(); Settle(main);
            check(ReferenceEquals(hub, Field<DiagnosticsForm>(main, "diagnosticHub3174")) && hub.Visible
                && Descendants(section).OfType<Button>().Count() == 1,
                "3174 Settings has one common report/data entry and reuses the existing hub");
            var tabs = Field<TabControl>(main, "tabControl1"); tabs.SelectedTab = Field<TabPage>(main, "songRecognitionPage3170"); Settle(main);
            Pump(Field<Task>(main, "songRecognitionInitializeTask3170"));
            var queue = Field<object>(main, "songRecognitionQueue3170");
            Find<Button>(main, "SongRecognitionReport3174").PerformClick(); Settle(main);
            check(ReferenceEquals(hub, Field<DiagnosticsForm>(main, "diagnosticHub3174")) && ReferenceEquals(queue, Field<object>(main, "songRecognitionQueue3170"))
                && queueCreates == 1 && analysisStarts == 0,
                "3174 the YouTube page opens the same report hub without replacing its already initialized queue or launching recognition");
            var searchAction = GraphicalUserInterface.CreateQuickActions3140().Single(action => action.Id == "storage");
            check(searchAction.Title == GraphicalUserInterface.DiagnosticHubCaption3174,
                "3174 action search names the same common report/data destination");
            CheckReadOnlyResults(main, check);
            hub.Close(); Wait(() => hub.IsDisposed);
            check(Field<DiagnosticsForm>(main, "diagnosticHub3174") == null && !analysisCancellation.IsCancellationRequested,
                "3174 closing the common hub releases its single-instance reference without cancelling external analysis");
        }
        finally
        {
            analysis.TrySetResult(true);
            if (main != null)
            {
                Set(main, "gameAudioCancellation3173", null);
                Pump(Autoplayer.StopPlaybackAsync()); Pump((Task)Call(main, "StopGameAudioDiagnostic3173Async"));
                Pump(Field<Task>(main, "diagnosticWriteTask"));
                Set(main, "closeReady", true); main.Close(); main.Dispose();
            }
        }
    }

    private static void CheckPendingWriterCancellation(GraphicalUserInterface main, Action<bool, string> check,
        Task acousticOperation, CancellationToken acousticToken)
    {
        Task previousWriter = Field<Task>(main, "diagnosticWriteTask");
        var writer = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        using (var cancellation = new CancellationTokenSource())
        {
            try
            {
                Set(main, "diagnosticWriteTask", writer.Task);
                var export = (Task)Call(main, "SaveFullDiagnosticReport3174Async", null, "Controlled pending writer", cancellation.Token);
                // Let the real background adapter enter its wait while this UI
                // thread remains responsive. Cancelling before Task.Run starts
                // would not exercise the previously uncancellable writer wait.
                var settling = Stopwatch.StartNew();
                while (settling.ElapsedMilliseconds < 150) { Application.DoEvents(); Thread.Sleep(5); }
                check(!export.IsCompleted && !writer.Task.IsCompleted && Autoplayer.IsPlaying,
                    "3174 the production full-report adapter waits for an existing pending log write without blocking live playback");
                cancellation.Cancel(); bool cancelled = false;
                try { Pump(export); } catch (OperationCanceledException) { cancelled = true; }
                check(cancelled && !writer.Task.IsCompleted && !acousticOperation.IsCompleted && !acousticToken.IsCancellationRequested
                    && Autoplayer.IsPlaying,
                    "3174 cancelling the actual adapter interrupts only its writer wait, leaving the writer, acoustic analysis and playback running");
            }
            finally
            {
                writer.TrySetResult(true);
                Set(main, "diagnosticWriteTask", previousWriter);
            }
        }
    }

    private static void CheckReadOnlyResults(GraphicalUserInterface main, Action<bool, string> check)
    {
        var store = new GameAudioDiagnosticStore3173(WorkspaceStorage.Current.GameAudioRecordings);
        foreach (string state in new[] { "completed", "analyzing", "captured", "failed" })
        {
            var take = CompletedTake(); take.State = state; store.Save(take);
            File.WriteAllBytes(store.AudioPath(take.Id), new byte[44]);
            string path = Path.Combine(store.DirectoryFor(take.Id), "take.json"); byte[] before = File.ReadAllBytes(path);
            bool observed = false, resume = false; string summary = "";
            using (var timer = new System.Windows.Forms.Timer { Interval = 25 })
            {
                timer.Tick += (s, e) =>
                {
                    var form = Application.OpenForms.Cast<Form>().OfType<GameAudioResultForm3173>().FirstOrDefault();
                    if (form == null) return;
                    timer.Stop(); observed = true;
                    var retry = Find<Button>(form, "GameAudioRetry3173"); resume = retry.Visible && retry.Enabled;
                    summary = Find<Label>(form, "GameAudioSummary3173").Text;
                    Find<Button>(form, "GameAudioHub3174").PerformClick();
                };
                timer.Start(); Pump((Task)Call(main, "ShowGameAudioResult3173Async"));
            }
            check(observed && resume == (state != "completed") && File.ReadAllBytes(path).SequenceEqual(before)
                && (state != "analyzing" || summary.Contains("не завершён")),
                "3174 opening persisted " + state + " audio evidence is read-only; only unfinished detached recordings offer explicit resume");
        }
        var live = new TaskCompletionSource<bool>(); Set(main, "gameAudioOperation3173", live.Task);
        check(!(bool)Call(main, "CanResumeGameAudioTake3174", new GameAudioTake3173 { State = "captured" }),
            "3174 a live acoustic operation blocks a second resume even when a saved snapshot is resumable");
        live.SetResult(true);
    }

    private static GameAudioTake3173 CompletedTake()
    {
        var evidence = new GameAudioEvidenceReport3173 { Status = "partial", Reason = "Сравнён синтетический фрагмент.",
            SentTraceNotes = 4, ComparedSentNotes = 3, HeardMatches = 2, NotDetectedNotes = 1, OutsideCaptureNotes = 1,
            SynchronizationAvailable = true, EstimatedAudioOffsetMs = 120, RecognizedNotes = 3 };
        evidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = 1, MidiNote = 60, SongTimeMs = 1000, Outcome = "heard_match", Reason = "Рядом найдена нота C4." });
        evidence.Notes.Add(new GameAudioNoteComparison3173 { Sequence = 2, MidiNote = 64, SongTimeMs = 2000, Outcome = "not_detected", Reason = "Распознавание не нашло уверенного совпадения; ответ игры неизвестен." });
        return new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), CreatedUtc = DateTime.UtcNow.ToString("O"), State = "completed",
            Capture = new GameAudioCaptureInfo3173 { Source = "Синтетический пример", CapturedDurationMs = 10000, ProcessIsolated = true },
            Playback = new PlaybackRunReport { AudioEvidence = evidence } };
    }

    private static void CheckButtons(Form form, Action<bool, string> check, string scenario, params string[] names)
    {
        bool contained = true, readable = true;
        foreach (string name in names)
        {
            var button = Find<StudioButton>(form, name);
            contained &= button.Visible && form.RectangleToScreen(form.ClientRectangle).Contains(button.RectangleToScreen(button.ClientRectangle))
                && button.Parent.ClientRectangle.Contains(button.Bounds);
            using (var graphics = button.CreateGraphics())
            {
                var bounds = button.GetContentLayout3151(graphics).TextBounds;
                var text = TextRenderer.MeasureText(graphics, button.Text, button.Font, new Size(int.MaxValue, int.MaxValue), TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine);
                readable &= text.Width <= bounds.Width && text.Height <= bounds.Height;
            }
        }
        check(contained && readable, "3174 " + scenario + " keeps complete primary captions and hit targets visible at narrow width");
    }
    private static bool InViewport(Control viewport, Control control)
    { return control.Visible && viewport.RectangleToScreen(viewport.ClientRectangle).Contains(control.RectangleToScreen(control.ClientRectangle)); }
    private static string ViewportFailure(ScrollableControl viewport, Control control)
    {
        if (InViewport(viewport, control)) return "";
        var form = viewport.FindForm(); var active = form == null ? null : form.ActiveControl;
        return "; viewport=" + viewport.ClientRectangle + "; target=" + viewport.RectangleToClient(control.RectangleToScreen(control.ClientRectangle))
            + "; scroll=" + viewport.AutoScrollPosition + "; display=" + viewport.DisplayRectangle
            + "; focus=" + (active == null ? "none" : active.Name + "/" + active.GetType().Name);
    }
    private static void ShowNarrow(Form form)
    { form.StartPosition = FormStartPosition.Manual; form.Location = new Point(20, 20); form.ClientSize = new Size(620, 440); form.Show(); Settle(form); }
    private static void Capture(Form form, string name)
    {
        string path = Environment.GetEnvironmentVariable("PIANINO_DIAGNOSTICS3174_SCREENSHOTS"); if (string.IsNullOrWhiteSpace(path)) return;
        Directory.CreateDirectory(path); form.BringToFront(); Settle(form);
        using (var bitmap = new Bitmap(form.Width, form.Height))
        { form.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size)); bitmap.Save(Path.Combine(path, name + ".png"), ImageFormat.Png); }
        Console.WriteLine("GUI_CAPTURE method=shown-native-form.DrawToBitmap; file=" + name + ".png");
    }
    private static string ReadEntry(ZipArchive archive, string name)
    { using (var reader = new StreamReader(archive.GetEntry(name).Open())) return reader.ReadToEnd(); }
    private static IEnumerable<Control> Descendants(Control parent)
    { foreach (Control child in parent.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
    private static T Find<T>(Control root, string name) where T : Control { return root.Controls.Find(name, true).OfType<T>().Single(); }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] arguments)
    {
        try { return target.GetType().GetMethod(name, Private).Invoke(target, arguments); }
        catch (TargetInvocationException error) { throw error.InnerException ?? error; }
    }
    private static void Settle(Form form) { for (int i = 0; i < 4; i++) { form.PerformLayout(); Application.DoEvents(); } }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> done)
    { var watch = Stopwatch.StartNew(); while (!done()) { if (watch.ElapsedMilliseconds > 30000) throw new TimeoutException("3174 diagnostics GUI fixture did not complete."); Application.DoEvents(); Thread.Sleep(5); } Application.DoEvents(); }
}
