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

// Real form, actual durable queue, MIDI importer and library. Only the expensive
// recognizer and audio device are replaced. No YouTube, audio output or game input.
internal static class SongRecognition3170GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.NonPublic | BindingFlags.Instance;
    private static double minimumQueueContrast;
    private sealed class NoKeyboard : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Song recognition cannot inject keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class Session : ILocalPreviewTransport
    {
        private readonly TaskCompletionSource<bool> done = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        private CancellationTokenRegistration registration;
        internal bool Started, Disposed;
        internal PreparedSongDocument Prepared;
        public double PositionMs { get; private set; }
        public double DurationMs { get { return 1000; } }
        public int CurrentSongIndex { get { return -1; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public bool IsPaused { get; private set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken token)
        { Prepared = prepared; Started = true; registration = token.Register(() => done.TrySetCanceled()); return done.Task; }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, CancellationToken token)
        { PositionMs = position; return PlayAsync(prepared, token); }
        public Task PlayFromAsync(PreparedSongDocument prepared, double position, bool paused, CancellationToken token)
        { IsPaused = paused; return PlayFromAsync(prepared, position, token); }
        public Task PauseAsync() { IsPaused = true; return Task.FromResult(0); }
        public Task ResumeAsync() { IsPaused = false; return Task.FromResult(0); }
        public Task SeekAsync(double position) { PositionMs = position; return Task.FromResult(0); }
        public void Dispose() { registration.Dispose(); Disposed = true; done.TrySetCanceled(); }
    }

    internal static void Run(Action<bool, string> check)
    {
        var previousDocument = Autoplayer.CaptureDocument();
        var previousSink = Autoplayer.KeyboardSink;
        int previousScale = StudioTheme.TextScalePercent; bool previousCompact = StudioTheme.Compact;
        bool previousPrefetch = GraphicalUserInterface.BackgroundPrefetchDefault, previousPersistence = GraphicalUserInterface.CatalogPersistenceDefault;
        string root = Path.Combine(Path.GetTempPath(), "pianino-song-ui3170-" + Guid.NewGuid().ToString("N"));
        string[] variables = { "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA" };
        var previousEnvironment = variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var gate = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        SongRecognitionQueue3170 queue = null; GraphicalUserInterface form = null;
        var sink = new NoKeyboard(); var sessions = new List<Session>(); int workers = 0, factories = 0;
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
            Autoplayer.RestoreDocument(new SongDocument { Notes = "123" }); Autoplayer.KeyboardSink = sink;
            CheckVolumeFirstNavigation125(root, check);
            StudioTheme.SetTextScale(100);
            string queueRoot = Path.Combine(root, "recognition");
            queue = new SongRecognitionQueue3170(queueRoot, async (job, report, token) =>
            {
                Interlocked.Increment(ref workers); report(SongRecognitionState3170.Recognizing, "Контролируемая обработка", 37);
                using (token.Register(() => gate.TrySetCanceled())) await gate.Task.ConfigureAwait(false);
                token.ThrowIfCancellationRequested();
                string path = Path.Combine(queueRoot, "results", job.Id, "transcription.mid");
                Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllBytes(path, Midi());
                return new SongRecognitionResult3170 { MidiPath = path, Title = "Проверка распознавания", NoteCount = 2, DurationSeconds = 1 };
            });
            var pauseDefinitionsBefore = Autoplayer.CaptureDocument().Delays.OrderBy(delay => delay.Character)
                .Select(delay => new KeyValuePair<char, int>(delay.Character, delay.Milliseconds)).ToArray();
            form = new GraphicalUserInterface();
            var pauseDefinitionsAfter = Autoplayer.CaptureDocument().Delays.OrderBy(delay => delay.Character)
                .Select(delay => new KeyValuePair<char, int>(delay.Character, delay.Milliseconds)).ToArray();
            var defaultPauses = new[] { new KeyValuePair<char, int>(VirtualPianoImporter.ShortPauseChar, 150),
                new KeyValuePair<char, int>(VirtualPianoImporter.LongPauseChar, 350),
                new KeyValuePair<char, int>(VirtualPianoImporter.ExtendedPauseChar, 600) };
            check(defaultPauses.All(pause => pauseDefinitionsBefore.Count(existing => existing.Equals(pause)) == 1)
                && pauseDefinitionsBefore.Select(pause => pause.Key).Distinct().Count() == pauseDefinitionsBefore.Length
                && pauseDefinitionsBefore.SequenceEqual(pauseDefinitionsAfter),
                "3170 constructing the second Studio preserves the complete existing default-pause map without duplicates or changed values");
            Field<IDisposable>(form, "gkh").Dispose(); Field<IDisposable>(form, "automaticUpdates").Dispose();
            Set(form, "onlineAutomaticEnabled", false);
            Field<System.Windows.Forms.Timer>(form, "diagnosticTimer").Stop();
            form.SongRecognitionQueueFactory3170 = () => { factories++; return queue; };
            form.PreviewSessionFactory = () => { var session = new Session(); sessions.Add(session); return session; };
            var tabs = Field<TabControl>(form, "tabControl1");
            var navigation = Field<StudioNavigationButton[]>(form, "studioNavigation");
            string[] expected = { "Студия", "Настройки", "Ноты и паузы", "Импорт", "Каталог нот", "Источники нот", "Каталог MIDI", "Предпросмотр" };
            check(tabs.TabCount == 9 && tabs.TabPages.Cast<TabPage>().Take(8).Select(page => page.Text).SequenceEqual(expected)
                && tabs.TabPages[8].Name == "SongRecognitionTabPage3170" && navigation.Length == 9,
                "3170 appends page nine while preserving all eight existing transport/navigation indices");
            check(Field<object>(form, "songRecognitionRoot3170") == null && Field<object>(form, "songRecognitionQueue3170") == null && factories == 0 && workers == 0,
                "3170 startup does not create recognition controls, queue or workers");
            var rail = NeonUiTestRoutes3180.Named<Panel>(form, "NeonNavigation3180");
            int[] shownOrder = rail.Controls.OfType<StudioNavigationButton>().OrderBy(button => button.Top).Select(button => Array.IndexOf(navigation, button)).ToArray();
            check(shownOrder.SequenceEqual(new[] { 0, 6, 4, 3, 8, 7, 1, 5 }),
                "3170 song recognition appears next to Import inside Tools without reordering stored TabPages");
            form.ClientSize = new Size(1180, 720); form.Show(); PumpEvents(); navigation[8].PerformClick(); PumpEvents();
            Pump(Field<Task>(form, "songRecognitionInitializeTask3170"));
            check(factories == 1 && workers == 0 && Field<Label>(form, "studioSectionLabel").Text == "YouTube → MIDI",
                "3170 first navigation constructs one empty queue and shows the descriptive page title");
            check(tabs.SelectedTab == tabs.TabPages[8] && tabs.TabPages[8].Text == "YouTube → MIDI"
                && navigation[8].Text == "YouTube → MIDI"
                && navigation[8].AccessibleName.StartsWith("YouTube → MIDI. ", StringComparison.Ordinal)
                && navigation[8].AccessibleName.Contains("Распознавание музыки")
                && rail.Controls.OfType<StudioNavigationButton>().Count(button => button.Text == "YouTube → MIDI") == 1,
                "3171 the explicit YouTube to MIDI menu opens one dedicated page using the existing background queue");
            var source = Field<TextBox>(form, "songRecognitionSource3170");
            var engineMode = Field<ComboBox>(form, "songRecognitionEngine3171");
            check(engineMode.SelectedIndex == 0 && Field<SongRecognitionOptions3170>(form, "songRecognitionOptions3170").AnalysisEngine == SongRecognitionEngines3171.Dettato
                && Field<Label>(form, "songRecognitionGuide3171").Text.Contains("Бесплатно, локально")
                && Field<Label>(form, "songRecognitionGuide3171").Text.Contains("МБ") && workers == 0,
                "3171 new tasks default to local advanced analysis with a manifest-based download size and no worker started just by opening the page");
            check(source.ShortcutsEnabled && !source.ReadOnly && source.Multiline == false,
                "3170 source uses the native single-line text input and standard clipboard shortcuts");
            CheckVolumeFirstPaint(form, 100, check);
            CheckVolumeBehavior(form, check);
            form.ClientSize = new Size(1180, 760); PumpEvents();
            CheckParameters(form, check);
            source.Text = "https://youtu.be/abcdefghijk";
            PumpEvents(); CaptureYouTubeFlow3171(form, "input");
            Field<Button>(form, "songRecognitionStart3170").PerformClick();
            Wait(() => workers == 1 && queue.GetSnapshot().Any(job => job.State == SongRecognitionState3170.Recognizing));
            Pump(Field<Task>(form, "songRecognitionCommandTask3170")); PumpEvents();
            check(!Field<bool>(form, "importBusy") && Field<Control>(form, "LoadButton").Enabled
                && !Field<NotationEditor>(form, "NoteTextBox").ReadOnly && source.Enabled,
                "3170 background recognition leaves document controls and source input usable without global importBusy");
            var activeJob = queue.GetSnapshot().Single();
            check(activeJob.SourceUrl == "https://www.youtube.com/watch?v=abcdefghijk" && activeJob.StageProgressPercent == 37
                && source.Text.Length == 0 && Field<Button>(form, "songRecognitionCancel3170").Enabled
                && Field<TextBox>(form, "songRecognitionDetail3170").Text.Contains("37% этапа"),
                "3171 Create MIDI normalizes the pasted video link, shows actual stage progress and exposes cancellation");
            navigation[0].PerformClick(); PumpEvents(); navigation[8].PerformClick(); PumpEvents();
            check(factories == 1 && workers == 1 && queue.GetSnapshot().Single().Id == activeJob.Id
                && queue.GetSnapshot().Single().State == SongRecognitionState3170.Recognizing
                && Field<ListView>(form, "songRecognitionJobs3170").SelectedItems.Count == 1
                && Field<ListView>(form, "songRecognitionJobs3170").SelectedItems[0].Name == activeJob.Id,
                "3171 leaving and returning to YouTube MIDI keeps the same running task and selection without starting another worker");
            CaptureYouTubeFlow3171(form, "working");
            navigation[0].PerformClick(); PumpEvents();
            Autoplayer.ReplaceSongFromString("456"); form.UpdateEverything();
            long workingRevision = Autoplayer.CurrentDocumentRevision;
            string workingDocument = Serialize(Autoplayer.CaptureDocument());
            gate.TrySetResult(true);
            Wait(() => queue.GetSnapshot().Any(job => job.State == SongRecognitionState3170.Ready));
            Wait(() => navigation[8].NotificationDot3170); PumpEvents();
            var ready = queue.GetSnapshot().Single();
            check(!ready.Options.SuppressQuietTailOnsets,
                "3170 the explicit quiet-tail opt-out survives GUI enqueue and durable queue snapshots");
            check(tabs.SelectedIndex == 0 && Autoplayer.CurrentDocumentRevision == workingRevision
                && Serialize(Autoplayer.CaptureDocument()) == workingDocument && sessions.Count == 0 && File.Exists(ready.SourceMidiPath)
                && navigation[8].NotificationDot3170,
                "3170 background completion persists real MIDI without switching pages, changing the current document or starting audio");
            navigation[8].PerformClick(); PumpEvents();
            var rows = Field<ListView>(form, "songRecognitionJobs3170");
            check(rows.Items.Count == 1 && rows.Items[0].Selected && Field<Button>(form, "songRecognitionOpen3170").Enabled,
                "3170 enqueued task stays selected and exposes result actions after completion");
            check(!navigation[8].NotificationDot3170 && !Field<Button>(form, "songRecognitionCancel3170").Enabled
                && Field<Button>(form, "songRecognitionLibrary3170").Enabled && Field<Button>(form, "songRecognitionExport3170").Enabled
                && Field<TextBox>(form, "songRecognitionDetail3170").Text.Contains("Открыть в студии"),
                "3171 returning to a completed MIDI clears its notification and offers Studio, library and export actions with clear next-step guidance");
            CaptureYouTubeFlow3171(form, "ready");

            var drumsOnly = ready.Copy(); drumsOnly.MelodicNoteCount = 0;
            form.ApplySongRecognitionSnapshot3170(new[] { drumsOnly }); PumpEvents();
            check(Field<Button>(form, "songRecognitionExport3170").Enabled && !Field<Button>(form, "songRecognitionOpen3170").Enabled
                && !Field<Button>(form, "songRecognitionLibrary3170").Enabled && !Field<Button>(form, "songRecognitionPreview3170").Enabled
                && Field<TextBox>(form, "songRecognitionDetail3170").Text.Contains("только ударные"),
                "3171 a drum-only MIDI remains exportable with an explanation while piano-only actions are unavailable");
            form.ApplySongRecognitionSnapshot3170(queue.GetSnapshot()); PumpEvents();

            var projected = ready.Copy(); projected.UsesPianoProjection = true;
            projected.PianoMidiPath = ready.SourceMidiPath;
            Field<ComboBox>(form, "songRecognitionPreviewMode3170").SelectedIndex = 1;
            form.ApplySongRecognitionSnapshot3170(new[] { projected }); PumpEvents();
            check(Field<ComboBox>(form, "songRecognitionPreviewMode3170").SelectedIndex == 0
                && !Field<ComboBox>(form, "songRecognitionPreviewMode3170").Enabled
                && Field<Button>(form, "songRecognitionOpen3170").Enabled && Field<Button>(form, "songRecognitionExport3170").Enabled
                && Field<TextBox>(form, "songRecognitionDetail3170").Text.Contains("общая партия для пианино"),
                "3171 multiport results clearly use the companion piano view for Studio and preview while retaining original MIDI export");
            form.ApplySongRecognitionSnapshot3170(queue.GetSnapshot()); PumpEvents();

            CheckLayout(form, ready, check);
            engineMode.SelectedIndex = 1;
            check(Field<SongRecognitionOptions3170>(form, "songRecognitionOptions3170").AnalysisEngine == SongRecognitionEngines3171.BasicPitch
                && ready.Options.AnalysisEngine == SongRecognitionEngines3171.Dettato
                && queue.GetSnapshot().Single().Options.AnalysisEngine == SongRecognitionEngines3171.Dettato,
                "3171 choosing fast analysis changes only future tasks and preserves the completed task's advanced engine");
            Set(form, "songRecognitionOptions3170", new SongRecognitionOptions3170());
            rows.ContextMenuStrip.Items[0].PerformClick();
            check(source.Text == ready.SourceUrl && !Field<SongRecognitionOptions3170>(form, "songRecognitionOptions3170").SuppressQuietTailOnsets
                && engineMode.SelectedIndex == 0 && Field<SongRecognitionOptions3170>(form, "songRecognitionOptions3170").AnalysisEngine == SongRecognitionEngines3171.Dettato,
                "3170 reusing a completed task source restores its quiet-tail option for the new task");
            byte[] sourceBefore = File.ReadAllBytes(ready.SourceMidiPath);
            Field<Button>(form, "songRecognitionPreview3170").PerformClick(); Wait(() => sessions.Count == 1 && sessions[0].Started);
            Pump(Field<Task>(form, "songRecognitionCommandTask3170"));
            check((bool)Call(form, "IsAnythingPlaying") && !Field<bool>(form, "importBusy")
                && sessions[0].Prepared != null && Autoplayer.CurrentDocumentRevision == workingRevision
                && Serialize(Autoplayer.CaptureDocument()) == workingDocument && sink.Calls == 0,
                "3170 result preview uses the existing audio-session factory and global playback guard without document replacement or game keys");
            var recognitionVolume = Field<TrackBar>(form, "songRecognitionVolume3170");
            var sharedVolume = Field<TrackBar>(form, "previewVolume");
            int previousVolume = sharedVolume.Value;
            recognitionVolume.Value = 25;
            bool ownVolumeApplied = Math.Abs(sessions[0].Volume - .25f) < .0001f && sharedVolume.Value == 25;
            sharedVolume.Value = 80;
            check(ownVolumeApplied && recognitionVolume.Value == 80 && Math.Abs(sessions[0].Volume - .8f) < .0001f
                && Field<Label>(form, "songRecognitionVolumeLabel3170").Text == "Громкость 80%",
                "3170 both recognition and shared volume controls immediately update the active result audio session");
            recognitionVolume.Value = previousVolume;
            Field<Button>(form, "songRecognitionPreview3170").PerformClick(); Wait(() => sessions[0].IsPaused);
            Pump(Field<Task>(form, "songRecognitionCommandTask3170"));
            Field<Button>(form, "songRecognitionPreview3170").PerformClick(); Wait(() => !sessions[0].IsPaused);
            Pump(Field<Task>(form, "songRecognitionCommandTask3170"));
            Field<StudioSeekBar315>(form, "songRecognitionSeek3170").Value = 500;
            Pump((Task)Call(form, "SeekSongRecognitionPreview3170Async"));
            check(sessions[0].PositionMs == 500 && sink.Calls == 0, "3170 result preview has real pause, resume and seek without keyboard output");
            Pump((Task)Call(form, "StopManagedPlaybackAsync"));
            check(sessions[0].Disposed && !(bool)Call(form, "IsAnythingPlaying") && Autoplayer.CurrentDocumentRevision == workingRevision,
                "3170 global Stop awaits result audio disposal and leaves the working composition untouched");

            var library = Field<PlaylistLibrary>(form, "playlistLibrary"); int before = library.Entries.Length;
            string association = Field<string>(form, "currentPlaylistEntryPath");
            Field<Button>(form, "songRecognitionLibrary3170").PerformClick(); Pump(Field<Task>(form, "songRecognitionCommandTask3170")); PumpEvents();
            check(library.Entries.Length == before + 1 && Autoplayer.CurrentDocumentRevision == workingRevision
                && Field<string>(form, "currentPlaylistEntryPath") == association && tabs.SelectedIndex == 8,
                "3170 saving a recognition result adds an independent library document without changing Studio association or focus");
            Field<Button>(form, "songRecognitionLibrary3170").PerformClick(); Pump(Field<Task>(form, "songRecognitionCommandTask3170")); PumpEvents();
            check(library.Entries.Length == before + 1, "3170 repeating Save to Library reuses the identical entry instead of creating duplicate files");
            Field<Button>(form, "songRecognitionOpen3170").PerformClick(); Pump(Field<Task>(form, "songRecognitionCommandTask3170")); PumpEvents();
            var opened = Autoplayer.CaptureDocument();
            var history = (DraftHistory)Call(form, "GetStudioDraftHistory");
            check(tabs.SelectedIndex == 0 && opened.TimedNotes.Count > 0 && opened.NormalDelayMs == opened.TimingReferenceNormalMs
                && history.HasDraft && history.LoadPrepared().Draft.Document.Notes == "456",
                "3170 explicit Open imports at 100 percent tempo only after preserving the previous working document in a recoverable draft");
            check(File.ReadAllBytes(ready.SourceMidiPath).SequenceEqual(sourceBefore) && sink.Calls == 0,
                "3170 preview, library save and Studio open preserve the original MIDI bytes and never send game input");
            check(!Field<Panel>(form, "studioContinueCard3130").Visible
                && !Field<Label>(form, "studioEmptyScore").Visible
                && (Field<NotationEditor>(form, "NoteTextBox").Visible || Field<Control>(form, "studioMusicRoll").Visible),
                "3171 Open in Studio immediately presents the imported notes instead of the empty-work card without waiting for the diagnostic timer");
            CaptureYouTubeFlow3171(form, "studio");
        }
        finally
        {
            gate.TrySetCanceled();
            if (form != null)
            {
                try { Pump((Task)Call(form, "StopSongRecognition3170Async")); } catch { }
                Set(form, "closeReady", true); form.Close(); form.Dispose();
            }
            else queue?.Dispose();
            Autoplayer.RestoreDocument(previousDocument); Autoplayer.KeyboardSink = previousSink;
            StudioTheme.SetTextScale(previousScale); StudioTheme.Compact = previousCompact;
            GraphicalUserInterface.BackgroundPrefetchDefault = previousPrefetch; GraphicalUserInterface.CatalogPersistenceDefault = previousPersistence;
            foreach (var pair in previousEnvironment) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            try { Directory.Delete(root, true); } catch (IOException) { }
        }
        SongRecognitionPreviewConcurrency3172GuiRegressionTests.Run(check);
    }

    private static void CheckVolumeFirstNavigation125(string root, Action<bool, string> check)
    {
        int previousScale = StudioTheme.TextScalePercent;
        bool previousCompact = StudioTheme.Compact;
        string layoutPath = Path.Combine(root, "settings", "workspace", "interface.json");
        byte[] previousLayout = File.Exists(layoutPath) ? File.ReadAllBytes(layoutPath) : null;
        GraphicalUserInterface form = null;
        SongRecognitionQueue3170 queue = null;
        try
        {
            // The constructor loads this preference and resets the static theme.
            // Exercise the real saved setting, not a pre-construction override.
            Directory.CreateDirectory(Path.GetDirectoryName(layoutPath));
            File.WriteAllText(layoutPath, Serialize(new StudioLayoutPreference { TextScalePercent = 125 }));
            queue = new SongRecognitionQueue3170(Path.Combine(root, "volume-first-125"), (job, report, token) =>
            { throw new InvalidOperationException("First-show volume checks must not start recognition."); });
            TraceVolumeFirstNavigation125("before_ctor");
            form = new GraphicalUserInterface();
            TraceVolumeFirstNavigation125("after_ctor");
            Field<IDisposable>(form, "gkh").Dispose(); Field<IDisposable>(form, "automaticUpdates").Dispose();
            Set(form, "onlineAutomaticEnabled", false);
            Field<System.Windows.Forms.Timer>(form, "diagnosticTimer").Stop();
            form.SongRecognitionQueueFactory3170 = () => queue;
            int remainingPageTrace = 120;
            form.SongRecognitionPageTrace3170 = phase =>
            { if (remainingPageTrace-- > 0) TraceVolumeFirstNavigation125("page_" + phase); };
            form.ClientSize = new Size(1180, 720);
            TraceVolumeFirstNavigation125("before_show");
            form.Show();
            TraceVolumeFirstNavigation125("after_show_before_pump");
            PumpEvents();
            TraceVolumeFirstNavigation125("after_show_pump_before_navigation");
            Field<StudioNavigationButton[]>(form, "studioNavigation")[8].PerformClick();
            TraceVolumeFirstNavigation125("after_navigation_before_pump");
            PumpEvents();
            CheckVolumeFirstPaint(form, 125, check);
            Pump(Field<Task>(form, "songRecognitionInitializeTask3170"));
        }
        finally
        {
            try
            {
                if (form != null)
                {
                    try { Pump((Task)Call(form, "StopSongRecognition3170Async")); } catch { }
                    try { Pump(Field<Task>(form, "layoutPreferenceWrite")); }
                    finally { Set(form, "closeReady", true); form.Close(); form.Dispose(); }
                }
                else queue?.Dispose();
            }
            finally
            {
                if (previousLayout == null) File.Delete(layoutPath); else File.WriteAllBytes(layoutPath, previousLayout);
                StudioTheme.Compact = previousCompact;
                StudioTheme.SetTextScale(previousScale);
            }
        }
    }

    private static void TraceVolumeFirstNavigation125(string phase)
    {
        SynchronizationContext context = SynchronizationContext.Current;
        Console.WriteLine("SONG_UI_PHASE125 phase=" + phase + " thread=" + Thread.CurrentThread.ManagedThreadId
            + " apartment=" + Thread.CurrentThread.GetApartmentState()
            + " sync_context=" + (context == null ? "<null>" : context.GetType().FullName));
        Console.Out.Flush();
    }

    private static void CheckVolumeFirstPaint(GraphicalUserInterface form, int scale, Action<bool, string> check)
    {
        var slider = Field<TrackBar>(form, "songRecognitionVolume3170");
        var caption = Field<Label>(form, "songRecognitionVolumeLabel3170");
        var page = Field<TabPage>(form, "songRecognitionPage3170");
        string evidence = Environment.GetEnvironmentVariable("PIANINO_SONG_UI_EVIDENCE");
        // Preserve the untouched first navigation before any explicit Refresh,
        // resize, value change or optional ordinary scroll to the volume row.
        if (scale == 125) TraceVolumeFirstNavigation125("after_navigation_pump_before_capture");
        CaptureVolumeFirstPaint(form, evidence, "first-" + scale, null);
        if (scale == 125) TraceVolumeFirstNavigation125("after_capture");
        check(StudioTheme.TextScalePercent == scale && QueueHeadersFit(form, scale),
            "3170 first navigation shows all four complete queue headers in their actual columns at " + scale + "% text");
        bool initiallyVisible = VisibleThroughAncestors(slider, form) && VisibleThroughAncestors(caption, form);
        if (!initiallyVisible) { page.ScrollControlIntoView(slider.Parent); PumpEvents(); }
        bool visible = VisibleThroughAncestors(slider, form) && VisibleThroughAncestors(caption, form);
        Console.WriteLine("VOLUME_FIRST_SHOW scale=" + scale + " actual_scale=" + StudioTheme.TextScalePercent
            + " visible_before_scroll=" + initiallyVisible);
        bool painted = visible && CaptureVolumeFirstPaint(form, evidence, "visible-" + scale, slider);
        check(StudioTheme.TextScalePercent == scale && Field<StudioLayoutPreference>(form, "studioLayoutPreference").TextScalePercent == scale
            && visible && painted && VolumeFits(form) && slider.Minimum == 0 && slider.Maximum == 100
            && caption.Text == "Громкость " + Field<TrackBar>(form, "previewVolume").Value + "%",
            "3170 first navigation paints a visible, complete volume slider and percentage at " + scale + "% text without a forced refresh");
        page.AutoScrollPosition = Point.Empty; PumpEvents();
    }

    private static bool QueueHeadersFit(GraphicalUserInterface form, int scale)
    {
        var rows = Field<ListView>(form, "songRecognitionJobs3170");
        string[] captions = { "Композиция", "Состояние", "Этап", "Прошло" };
        if (!rows.Visible || !rows.IsHandleCreated || rows.HeaderStyle == ColumnHeaderStyle.None
            || rows.ClientSize.Width <= 0 || rows.ClientSize.Height < StudioTheme.StrongFont.Height
            || !rows.Columns.Cast<ColumnHeader>().Select(column => column.Text).SequenceEqual(captions)) return false;
        bool fits = true;
        int right = 0;
        using (Graphics graphics = rows.CreateGraphics())
            foreach (ColumnHeader column in rows.Columns)
            {
                Size required = TextRenderer.MeasureText(graphics, column.Text, StudioTheme.StrongFont, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
                // The real header painter removes eight pixels at each edge.
                int available = column.Width - 16;
                right += column.Width;
                bool columnFits = available >= required.Width && right <= rows.ClientSize.Width;
                fits &= columnFits;
                Console.WriteLine("SONG_HEADER_FIT scale=" + scale + " caption=" + column.Text
                    + " column_width=" + column.Width + " available=" + available + " measured=" + required.Width
                    + " right=" + right + " client_width=" + rows.ClientSize.Width + " fits=" + columnFits);
            }
        return fits;
    }

    private static void CaptureYouTubeFlow3171(Form form, string state)
    {
        string evidence = Environment.GetEnvironmentVariable("PIANINO_SONG_UI_EVIDENCE");
        if (string.IsNullOrWhiteSpace(evidence)) return;
        // Capture the real presented window after its ordinary message loop;
        // no screenshot-only resize, Refresh or offscreen control rendering.
        PumpEvents();
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap))
                graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            Directory.CreateDirectory(evidence);
            bitmap.Save(Path.Combine(evidence, "youtube-midi3171-" + state + ".png"), ImageFormat.Png);
        }
    }

    private static bool CaptureVolumeFirstPaint(Form form, string evidence, string state, TrackBar slider)
    {
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            if (!string.IsNullOrWhiteSpace(evidence))
            {
                Directory.CreateDirectory(evidence);
                bitmap.Save(Path.Combine(evidence, "song-recognition3170-volume-" + state + ".png"), ImageFormat.Png);
            }
            if (slider == null) return true;
            Rectangle bounds = form.RectangleToClient(slider.RectangleToScreen(slider.ClientRectangle));
            if (bounds.Width < 12 || bounds.Height < 12 || !new Rectangle(Point.Empty, bitmap.Size).Contains(bounds)) return false;
            Color background = bitmap.GetPixel(bounds.Left + 2, bounds.Top + 2);
            int visiblePixels = 0;
            for (int y = bounds.Top + 4; y < bounds.Bottom - 4; y++)
                for (int x = bounds.Left + 4; x < bounds.Right - 4; x++)
                {
                    Color pixel = bitmap.GetPixel(x, y);
                    if (Math.Abs(pixel.R - background.R) + Math.Abs(pixel.G - background.G) + Math.Abs(pixel.B - background.B) >= 32)
                        visiblePixels++;
                }
            Console.WriteLine("VOLUME_FIRST_PAINT " + state + " bounds=" + bounds + " visible_pixels=" + visiblePixels);
            // A blank native control must not pass a geometry-only oracle.
            return visiblePixels >= Math.Max(12, bounds.Width / 3);
        }
    }

    private static void CheckVolumeBehavior(GraphicalUserInterface form, Action<bool, string> check)
    {
        var slider = Field<TrackBar>(form, "songRecognitionVolume3170");
        var caption = Field<Label>(form, "songRecognitionVolumeLabel3170");
        var shared = Field<TrackBar>(form, "previewVolume");
        int original = shared.Value;
        var stop = Field<Button>(form, "songRecognitionStopPreview3170");
        bool tabFocus = stop.Parent.SelectNextControl(stop, true, true, true, false) && slider.Focused;
        slider.Value = 50; VolumeKey(slider, Keys.Right); bool right = slider.Value == 55;
        VolumeKey(slider, Keys.Left); bool left = slider.Value == 50;
        VolumeKey(slider, Keys.PageUp); bool pageUp = Math.Abs(slider.Value - 50) == 10;
        VolumeKey(slider, Keys.PageDown); bool pageDown = slider.Value == 50;
        VolumeKey(slider, Keys.Home); bool home = slider.Value == 0;
        VolumeKey(slider, Keys.End); bool end = slider.Value == 100;
        check(tabFocus && slider.TabStop && right && left && pageUp && pageDown && home && end,
            "3170 the volume slider is reachable by Tab and its actual key path supports arrows, page steps and 0/100 endpoints");

        Rectangle groupBounds = slider.Parent.Bounds, labelBounds = caption.Bounds, sliderBounds = slider.Bounds;
        slider.Value = 37; PumpEvents();
        bool forward = shared.Value == 37 && caption.Text == "Громкость 37%";
        shared.Value = 0; PumpEvents();
        bool reverseZero = slider.Value == 0 && caption.Text == "Громкость 0%";
        shared.Value = 100; PumpEvents();
        check(forward && reverseZero && slider.Value == 100 && caption.Text == "Громкость 100%"
            && caption.AccessibleName.Contains("100") && slider.AccessibleDescription.Contains("100")
            && groupBounds == slider.Parent.Bounds && labelBounds == caption.Bounds && sliderBounds == slider.Bounds,
            "3170 volume synchronizes both directions and exposes the current percent without moving the grouped controls");

        slider.Value = 37;
        Pump((Task)Call(form, "FlushPreviewAudioPreferences311Async"));
        string warning;
        var saved = PreviewAudioPreferencesStore.Current.Load(out warning);
        check(string.IsNullOrEmpty(warning) && saved.VolumePercent == 37,
            "3170 recognition volume persists through the existing shared audio-preferences save path");
        slider.Value = original;
        Pump((Task)Call(form, "FlushPreviewAudioPreferences311Async"));
        Field<Control>(form, "songRecognitionSource3170").Focus(); PumpEvents();
    }

    private static void VolumeKey(TrackBar slider, Keys key)
    {
        // Dispatch only to this focused control. Do not synthesize global game
        // keys or replace the TrackBar's own keyboard implementation.
        var message = Message.Create(slider.Handle, 0x100, new IntPtr((int)key), new IntPtr(1));
        if (slider.PreProcessControlMessage(ref message) != PreProcessControlState.MessageProcessed)
            typeof(TrackBar).GetMethod("WndProc", Private).Invoke(slider, new object[] { message });
        message = Message.Create(slider.Handle, 0x101, new IntPtr((int)key), new IntPtr(unchecked((int)0xc0000001)));
        typeof(TrackBar).GetMethod("WndProc", Private).Invoke(slider, new object[] { message });
        PumpEvents();
    }

    private static bool VolumeFits(GraphicalUserInterface form)
    {
        var slider = Field<TrackBar>(form, "songRecognitionVolume3170");
        var caption = Field<Label>(form, "songRecognitionVolumeLabel3170");
        Control group = slider.Parent, row = group.Parent;
        int reserved = TextRenderer.MeasureText("Громкость 100%", caption.Font, Size.Empty,
            TextFormatFlags.SingleLine | TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix).Width;
        bool fits = ReferenceEquals(caption.Parent, group) && row.ClientRectangle.Contains(group.Bounds)
            && group.ClientRectangle.Contains(caption.Bounds) && group.ClientRectangle.Contains(slider.Bounds)
            && !caption.Bounds.IntersectsWith(slider.Bounds) && caption.ClientSize.Width >= reserved
            && caption.ClientSize.Height >= caption.Font.Height
            && slider.ClientSize.Width >= StudioVisuals312.Scale(146, StudioTheme.DpiScale(slider))
            && slider.ClientSize.Height >= StudioVisuals312.Scale(28, StudioTheme.DpiScale(slider));
        if (!fits) Console.WriteLine("VOLUME_LAYOUT group=" + group.Bounds + " row=" + row.ClientSize
            + " caption=" + caption.Bounds + " reserved=" + reserved + " slider=" + slider.Bounds);
        return fits;
    }

    private static void CheckParameters(GraphicalUserInterface form, Action<bool, string> check)
    {
        int previousScale = StudioTheme.TextScalePercent;
        var original = new SongRecognitionOptions3170();
        string evidence = Environment.GetEnvironmentVariable("PIANINO_SONG_UI_EVIDENCE");
        foreach (int scale in new[] { 100, 125 })
        {
            StudioTheme.SetTextScale(scale);
            using (var dialog = new SongRecognitionParametersDialog3170(original))
            {
                dialog.Show(form); PumpEvents();
                var checkbox = Descendants(dialog).OfType<CheckBox>().Single(c => c.Name == "SongRecognitionSuppressQuietTail3170");
                var start = Descendants(dialog).OfType<NumericUpDown>().Single(c => c.Name == "SongRecognitionStartSeconds3170");
                var end = Descendants(dialog).OfType<NumericUpDown>().Single(c => c.Name == "SongRecognitionEndSeconds3170");
                var endEnabled = Descendants(dialog).OfType<CheckBox>().Single(c => c.Name == "SongRecognitionEndEnabled3170");
                check(checkbox.Checked && checkbox.AccessibleDescription.Contains("Отключите")
                    && start.Value == 0 && !endEnabled.Checked && !end.Enabled,
                    "3170 parameters default to tail cleanup with a clear quiet-ending opt-out at " + scale + "% text");
                Console.WriteLine("PARAMETER_GEOMETRY scale=" + scale + " client=" + dialog.ClientSize
                    + " bounds=" + dialog.Bounds + " root=" + dialog.Controls[0].Bounds + " visible=" + dialog.Visible);
                bool visibleClient = dialog.Visible && dialog.IsHandleCreated && !dialog.IsDisposed
                    && dialog.ClientSize.Width > 0 && dialog.ClientSize.Height > 0
                    && Screen.FromControl(dialog).WorkingArea.Contains(dialog.RectangleToScreen(dialog.ClientRectangle));
                check(visibleClient, "3170 parameters have a positive, actually visible client area on screen at " + scale + "% text");
                var required = Descendants(dialog).Where(control => control is Label || control is CheckBox
                    || control is NumericUpDown || control is StudioButton).ToArray();
                check(visibleClient && required.Length >= 10 && required.All(control => VisibleThroughAncestors(control, dialog))
                    && ButtonsFit(dialog) && dialog.Height <= Screen.FromControl(dialog).WorkingArea.Height,
                    "3170 parameter captions, fields, checkbox and buttons are visible without ancestor clipping at " + scale + "% text");
                if (!string.IsNullOrWhiteSpace(evidence))
                {
                    Directory.CreateDirectory(evidence);
                    if (dialog.ClientSize.Width <= 0 || dialog.ClientSize.Height <= 0)
                        throw new InvalidOperationException("The actual parameter dialog has no drawable client area: " + dialog.ClientSize);
                    using (var bitmap = CaptureParameterClient(dialog, scale))
                    {
                        bitmap.Save(Path.Combine(evidence, "song-recognition3170-parameters-" + scale + ".png"), ImageFormat.Png);
                    }
                }
                start.Value = 12.5m; endEnabled.Checked = true; end.Value = 60;
                checkbox.Checked = false;
                Descendants(dialog).OfType<Button>().Single(b => b.Name == "SongRecognitionParametersApply3170").PerformClick();
                check(dialog.DialogResult == DialogResult.OK && dialog.SelectedOptions.StartSeconds == 12.5
                    && dialog.SelectedOptions.EndSeconds == 60 && !dialog.SelectedOptions.SuppressQuietTailOnsets
                    && original.StartSeconds == 0 && original.SuppressQuietTailOnsets,
                    "3170 applying parameters returns an independent validated fragment and quiet-tail opt-out at " + scale + "% text");
            }
        }
        StudioTheme.SetTextScale(previousScale); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
        using (var dialog = new SongRecognitionParametersDialog3170(original))
        {
            dialog.Show(form); PumpEvents();
            Descendants(dialog).OfType<CheckBox>().Single(c => c.Name == "SongRecognitionSuppressQuietTail3170").Checked = false;
            Descendants(dialog).OfType<Button>().Single(b => b.Name == "SongRecognitionParametersCancel3170").PerformClick();
            check(dialog.DialogResult == DialogResult.Cancel && dialog.SelectedOptions.SuppressQuietTailOnsets && original.SuppressQuietTailOnsets,
                "3170 cancelling the parameter dialog discards the edited quiet-tail option");
        }
        var priorBounds = Field<Control>(form, "songRecognitionSource3170").Bounds;
        bool shown = false;
        using (var timer = new System.Windows.Forms.Timer { Interval = 20 })
        {
            timer.Tick += (sender, args) =>
            {
                var dialog = Application.OpenForms.OfType<SongRecognitionParametersDialog3170>().FirstOrDefault();
                if (dialog == null) return;
                timer.Stop(); shown = true;
                Descendants(dialog).OfType<CheckBox>().Single(c => c.Name == "SongRecognitionSuppressQuietTail3170").Checked = false;
                Descendants(dialog).OfType<Button>().Single(b => b.Name == "SongRecognitionParametersApply3170").PerformClick();
            };
            timer.Start();
            Descendants(Field<Control>(form, "songRecognitionRoot3170")).OfType<Button>()
                .Single(b => b.Name == "SongRecognitionSettings3170").PerformClick();
        }
        check(shown && !Field<SongRecognitionOptions3170>(form, "songRecognitionOptions3170").SuppressQuietTailOnsets
            && Field<SongRecognitionOptions3170>(form, "songRecognitionOptions3170").AnalysisEngine == SongRecognitionEngines3171.Dettato
            && Field<Control>(form, "songRecognitionSource3170").Bounds == priorBounds,
            "3170 the actual Parameters action commits the opt-out without expanding the main page or changing the selected analysis engine");
    }

    private static Bitmap CaptureParameterClient(Form dialog, int scale)
    {
        bool native = Environment.OSVersion.Platform == PlatformID.Win32NT;
        var apply = Descendants(dialog).OfType<StudioButton>()
            .Single(button => button.Name == "SongRecognitionParametersApply3170");
        if (native) { dialog.Activate(); dialog.Refresh(); }
        var elapsed = Stopwatch.StartNew();
        int frames = 0, painted = 0; bool foreground = false, ownedClient = false;
        while (true)
        {
            PumpEvents();
            // DoEvents drains the WinForms queue, but does not wait for desktop
            // presentation. DwmFlush waits for the next outstanding Present;
            // sample real screen frames until the owned dialog is painted, not
            // for an arbitrary sleep or a reconstructed DrawToBitmap image.
            if (native) Marshal.ThrowExceptionForHR(DwmFlush());
            Rectangle client = dialog.RectangleToScreen(dialog.ClientRectangle);
            foreground = !native || GetForegroundWindow() == dialog.Handle;
            ownedClient = !native || ParameterClientBelongsToDialog(dialog, client);
            var bitmap = new Bitmap(client.Width, client.Height);
            try
            {
                using (var graphics = Graphics.FromImage(bitmap))
                    graphics.CopyFromScreen(client.Location, Point.Empty, client.Size);
                frames++;
                bool paintReady = !native || ParameterApplyPainted(bitmap, dialog, apply, out painted);
                if (foreground && ownedClient && paintReady
                    && (!native || (GetForegroundWindow() == dialog.Handle && ParameterClientBelongsToDialog(dialog, client))))
                {
                    Console.WriteLine("PARAMETER_NATIVE_CAPTURE scale=" + scale + " native=" + native
                        + " foreground=" + foreground + " owned_client=" + ownedClient + " client=" + client
                        + " apply_painted_pixels=" + painted + " frames=" + frames + " elapsed_ms=" + elapsed.ElapsedMilliseconds);
                    return bitmap;
                }
            }
            catch { bitmap.Dispose(); throw; }
            bitmap.Dispose();
            if (elapsed.Elapsed >= TimeSpan.FromSeconds(2))
                throw new InvalidOperationException("The parameter dialog was not presented for native screen capture: scale=" + scale
                    + ", foreground=" + foreground + ", owned_client=" + ownedClient + ", client=" + client
                    + ", apply_painted_pixels=" + painted + ", frames=" + frames + ", elapsed_ms=" + elapsed.ElapsedMilliseconds);
        }
    }

    private static bool ParameterClientBelongsToDialog(Form dialog, Rectangle client)
    {
        if (client.Width < 4 || client.Height < 4) return false;
        var points = new[] { new Point(client.Left + 2, client.Top + 2), new Point(client.Right - 3, client.Top + 2),
            new Point(client.Left + 2, client.Bottom - 3), new Point(client.Right - 3, client.Bottom - 3),
            new Point(client.Left + client.Width / 2, client.Top + client.Height / 2) };
        // GA_ROOT follows parents only; GA_ROOTOWNER would incorrectly accept
        // the application's underlying owner window instead of this dialog.
        return points.All(point => GetAncestor(WindowFromPoint(point), 2) == dialog.Handle);
    }

    private static bool ParameterApplyPainted(Bitmap bitmap, Form dialog, StudioButton apply, out int painted)
    {
        painted = 0;
        Rectangle bounds = dialog.RectangleToClient(apply.RectangleToScreen(apply.ClientRectangle));
        if (bounds.Width < 8 || bounds.Height < 8 || !new Rectangle(Point.Empty, bitmap.Size).Contains(bounds)) return false;
        // The current primary action has a cyan/blue gradient. Read its
        // distinctive bright chromatic area from the real desktop, independent
        // of exact interpolation/hover colors; a dark stale owner frame or a
        // white not-yet-painted dialog cannot satisfy this readiness check.
        // The separate caption/ancestor checks still validate every field.
        for (int y = bounds.Top; y < bounds.Bottom; y++)
            for (int x = bounds.Left; x < bounds.Right; x++)
            {
                Color pixel = bitmap.GetPixel(x, y);
                if (pixel.B >= 175 && pixel.G >= 130 && pixel.B - pixel.R >= 65 && pixel.G - pixel.R >= 45) painted++;
            }
        return painted >= bounds.Width * bounds.Height / 2;
    }

    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("dwmapi.dll")] private static extern int DwmFlush();

    private static bool VisibleThroughAncestors(Control control, Form dialog)
    {
        if (!control.Visible || !control.IsHandleCreated || control.ClientSize.Width <= 0 || control.ClientSize.Height <= 0)
        {
            Console.WriteLine("PARAMETER_VISIBILITY " + control.Name + " client=" + control.ClientSize + " visible=" + control.Visible);
            return false;
        }
        Rectangle visible = control.RectangleToScreen(control.ClientRectangle);
        Control parent = control.Parent;
        while (parent != null)
        {
            Rectangle clip = parent.RectangleToScreen(parent.ClientRectangle);
            if (!parent.Visible || !parent.IsHandleCreated || !clip.Contains(visible))
            {
                Console.WriteLine("PARAMETER_CLIP " + control.Name + " screen=" + visible
                    + " ancestor=" + parent.Name + " clip=" + clip + " visible=" + parent.Visible);
                return false;
            }
            if (ReferenceEquals(parent, dialog)) return true;
            parent = parent.Parent;
        }
        return false;
    }

    private static void CheckLayout(GraphicalUserInterface form, SongRecognitionJob3170 ready, Action<bool, string> check)
    {
        var source = Field<TextBox>(form, "songRecognitionSource3170");
        var root = Field<Control>(form, "songRecognitionRoot3170");
        Size minimum = form.MinimumSize;
        form.MinimumSize = Size.Empty;
        foreach (int scale in new[] { 100, 125 })
        {
            StudioTheme.SetTextScale(scale); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
            foreach (Size size in new[] { new Size(1008, 640), new Size(1180, 760) })
            {
                form.ClientSize = size; PumpEvents(); Call(form, "RefreshBoundedPages3122"); PumpEvents();
                check(ButtonsFit(root) && !Field<TabPage>(form, "songRecognitionPage3170").HorizontalScroll.Visible,
                    "3170 measured result/source buttons fit their owned rows at " + scale + "% text and " + size.Width + "px, with vertical scrolling available");
                check(VolumeFits(form), "3170 the complete volume caption and 146px slider stay together inside their row at "
                    + scale + "% text and " + size.Width + "px");
                var heading = Field<Label>(form, "studioSectionLabel");
                var headingSize = TextRenderer.MeasureText(heading.Text, heading.Font, Size.Empty,
                    TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
                check(heading.Text == "YouTube → MIDI" && heading.ClientSize.Width >= headingSize.Width
                    && heading.ClientSize.Height >= headingSize.Height,
                    "3171 the complete YouTube MIDI page heading fits without ellipsis at " + scale + "% text and " + size.Width + "px");
                var prerequisite = ready.Copy(); prerequisite.State = SongRecognitionState3170.Failed;
                prerequisite.ErrorCode = "vc_runtime_missing"; prerequisite.Error = "Нужен компонент Windows.";
                form.ApplySongRecognitionSnapshot3170(new[] { prerequisite }); PumpEvents();
                check(Field<Button>(form, "songRecognitionInstall3170").Visible && ButtonsFit(root)
                    && !Field<TabPage>(form, "songRecognitionPage3170").HorizontalScroll.Visible,
                    "3170 the conditional Windows-component installer is measured without clipped buttons at " + scale + "% text and " + size.Width + "px");
                form.ApplySongRecognitionSnapshot3170(new[] { ready }); PumpEvents();
            }
        }
        form.MinimumSize = minimum;
        StudioTheme.SetTextScale(100); StudioTheme.Apply(form); Call(form, "ApplyStudioDensity39");
        form.ClientSize = new Size(1180, 760); PumpEvents();
        Rectangle sourceBounds = source.Bounds;
        var open = Field<Button>(form, "songRecognitionOpen3170"); Rectangle actionBounds = open.Bounds;
        var rowObject = Field<ListView>(form, "songRecognitionJobs3170").Items[0];
        for (int i = 0; i < 20; i++)
        {
            var progress = ready.Copy(); progress.State = SongRecognitionState3170.Recognizing;
            progress.StageText = "Обработка фрагмента " + i; progress.StageProgressPercent = i;
            form.ApplySongRecognitionSnapshot3170(new[] { progress }); PumpEvents();
        }
        check(source.Bounds == sourceBounds && open.Bounds == actionBounds
            && ReferenceEquals(rowObject, Field<ListView>(form, "songRecognitionJobs3170").Items[0]),
            "3170 repeated progress updates keep source/result geometry and existing list rows stable");
        var unknown = ready.Copy(); unknown.State = SongRecognitionState3170.Recognizing; unknown.StageText = "Распознавание"; unknown.StageProgressPercent = null;
        check(!GraphicalUserInterface.SongRecognitionStageText3170(unknown).Contains("%"),
            "3170 a backend stage with unknown work size never displays an invented percentage");
        unknown.StageProgressPercent = 37;
        check(GraphicalUserInterface.SongRecognitionStageText3170(unknown).Contains("37% этапа"),
            "3170 known progress is explicitly a stage percentage rather than estimated overall completion");
        form.ApplySongRecognitionSnapshot3170(new[] { ready }); PumpEvents();
        string evidence = Environment.GetEnvironmentVariable("PIANINO_SONG_UI_EVIDENCE");
        CheckListVisualStates(form, ready, evidence, check);
        check(Field<TextBox>(form, "songRecognitionDetail3170").Font.Equals(StudioTheme.BodyFont),
            "3170 result details keep the ordinary UI font after repeated theme and text-scale changes");
        if (!string.IsNullOrWhiteSpace(evidence))
        {
            Directory.CreateDirectory(evidence);
            // The isolated native GUI harness owns this visible form. Match the
            // existing UiPreview/StudioOfflineSmoke capture: Mono DrawToBitmap
            // recursively constructs invalid zero-size bitmaps for hidden tabs.
            using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
            {
                using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
                bitmap.Save(Path.Combine(evidence, "song-recognition3170.png"), ImageFormat.Png);
            }
        }
    }

    private static void CheckListVisualStates(GraphicalUserInterface form, SongRecognitionJob3170 ready,
        string evidence, Action<bool, string> check)
    {
        var list = Field<ListView>(form, "songRecognitionJobs3170");
        minimumQueueContrast = double.PositiveInfinity;
        var source = Field<TextBox>(form, "songRecognitionSource3170");
        var item = list.Items[0]; item.Selected = true; item.Focused = true; list.Focus();
        list.Refresh(); PumpEvents();
        Rectangle bounds = item.Bounds;
        int headerY = Math.Max(3, bounds.Top / 2);
        Color focused = CheckVisibleListPixels(form, list, new Point(bounds.Left + 5, bounds.Top + bounds.Height / 2),
            headerY, evidence, "focused-selected", check);
        check(list.Focused && item.Selected, "3170 focused-selection contrast was sampled from the actual focused queue");
        source.Focus(); list.Refresh(); PumpEvents();
        Color unfocused = CheckVisibleListPixels(form, list, new Point(bounds.Left + 5, bounds.Top + bounds.Height / 2),
            headerY, evidence, "unfocused-selected", check);
        check(!list.Focused && item.Selected && focused.ToArgb() == unfocused.ToArgb(),
            "3170 moving focus to another field preserves the dark selected-row background");
        item.Selected = false;
        list.GetType().GetMethod("OnMouseMove", Private).Invoke(list,
            new object[] { new MouseEventArgs(MouseButtons.None, 0, bounds.Left + 18, bounds.Top + bounds.Height / 2, 0) });
        list.Refresh(); PumpEvents();
        Color hovered = CheckVisibleListPixels(form, list, new Point(bounds.Left + 5, bounds.Top + bounds.Height / 2),
            headerY, evidence, "hovered", check);
        check(!item.Selected && hovered.ToArgb() != focused.ToArgb(), "3170 an unselected hovered row has its own readable dark surface");
        list.GetType().GetMethod("OnMouseLeave", Private).Invoke(list, new object[] { EventArgs.Empty });
        form.ApplySongRecognitionSnapshot3170(new SongRecognitionJob3170[0]); list.Refresh(); PumpEvents();
        CheckVisibleListPixels(form, list, new Point(Math.Max(5, list.ClientSize.Width / 2), Math.Max(headerY + 24, list.ClientSize.Height / 2)),
            headerY, evidence, "empty", check);
        check(list.Items.Count == 0, "3170 empty-state contrast was sampled without placeholder or fabricated task rows");
        Console.WriteLine("VISUAL_MIN_CONTRAST " + minimumQueueContrast.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture));
        Set(form, "songRecognitionSelectedId3170", ready.Id);
        form.ApplySongRecognitionSnapshot3170(new[] { ready }); source.Focus(); list.Refresh(); PumpEvents();
    }

    private static Color CheckVisibleListPixels(Form form, ListView list, Point rowPoint, int headerY,
        string evidence, string state, Action<bool, string> check)
    {
        using (var bitmap = new Bitmap(form.ClientSize.Width, form.ClientSize.Height))
        {
            using (var graphics = Graphics.FromImage(bitmap)) graphics.CopyFromScreen(form.PointToScreen(Point.Empty), Point.Empty, form.ClientSize);
            Func<Point, Color> sample = point =>
            {
                Point client = form.PointToClient(list.PointToScreen(point));
                if (client.X < 0 || client.Y < 0 || client.X >= bitmap.Width || client.Y >= bitmap.Height)
                    throw new InvalidOperationException("The queue contrast sample is outside the visible application.");
                return bitmap.GetPixel(client.X, client.Y);
            };
            Color row = sample(rowPoint), header = sample(new Point(4, headerY)), headerEdge = sample(new Point(list.ClientSize.Width - 4, headerY));
            double contrast = Math.Min(Contrast(row, StudioTheme.Text), Contrast(header, StudioTheme.Text));
            minimumQueueContrast = Math.Min(minimumQueueContrast, contrast);
            check(Luminance(row) < .25 && Contrast(row, StudioTheme.Text) >= 4.5
                && Luminance(header) < .25 && Contrast(header, StudioTheme.Text) >= 4.5 && Luminance(headerEdge) < .25,
                "3170 actual screen pixels keep readable dark rows and the full header in " + state + " state");
            Console.WriteLine("VISUAL_STATE " + state + " row=" + row + " header=" + header + " edge=" + headerEdge
                + " min_contrast=" + contrast.ToString("0.00", System.Globalization.CultureInfo.InvariantCulture));
            if (!string.IsNullOrWhiteSpace(evidence))
            {
                Directory.CreateDirectory(evidence);
                bitmap.Save(Path.Combine(evidence, "song-recognition3170-" + state + ".png"), ImageFormat.Png);
            }
            return row;
        }
    }

    private static double Contrast(Color first, Color second)
    { double a = Luminance(first), b = Luminance(second); return (Math.Max(a, b) + .05) / (Math.Min(a, b) + .05); }
    private static double Luminance(Color color)
    {
        Func<byte, double> linear = value => { double v = value / 255.0; return v <= .04045 ? v / 12.92 : Math.Pow((v + .055) / 1.055, 2.4); };
        return .2126 * linear(color.R) + .7152 * linear(color.G) + .0722 * linear(color.B);
    }

    private static bool ButtonsFit(Control root)
    {
        bool result = true;
        foreach (var button in Descendants(root).OfType<StudioButton>().Where(button => button.Visible))
        {
            using (Graphics graphics = button.CreateGraphics())
            {
                var layout = button.GetContentLayout3151(graphics);
                bool fits = layout.FitsCaption && button.Left >= 0 && button.Top >= 0
                    && button.Right <= button.Parent.ClientSize.Width && button.Bottom <= button.Parent.ClientSize.Height;
                if (!fits) Console.WriteLine("LAYOUT_DETAIL " + button.Name + " bounds=" + button.Bounds
                    + " parent=" + button.Parent.ClientSize + " captionFits=" + layout.FitsCaption);
                result &= fits;
            }
        }
        return result;
    }

    private static byte[] Midi()
    {
        return new byte[] { 0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,1,0xe0,0x4d,0x54,0x72,0x6b,0,0,0,22,
            0,0x90,60,100,0x83,0x60,0x80,60,0,0,0x90,64,100,0x83,0x60,0x80,64,0,0,0xff,0x2f,0 };
    }
    private static IEnumerable<Control> Descendants(Control root)
    { foreach (Control child in root.Controls) { yield return child; foreach (Control nested in Descendants(child)) yield return nested; } }
    private static string Serialize(object value) { return new JavaScriptSerializer().Serialize(value); }
    private static T Field<T>(object owner, string name) { return (T)owner.GetType().GetField(name, Private).GetValue(owner); }
    private static void Set(object owner, string name, object value) { owner.GetType().GetField(name, Private).SetValue(owner, value); }
    private static object Call(object owner, string name) { return owner.GetType().GetMethod(name, Private).Invoke(owner, null); }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> condition)
    {
        var watch = Stopwatch.StartNew();
        while (!condition()) { if (watch.Elapsed > TimeSpan.FromSeconds(15)) throw new TimeoutException("Recognition GUI fixture timed out."); Application.DoEvents(); Thread.Sleep(1); }
        Application.DoEvents();
    }
    private static void PumpEvents() { for (int i = 0; i < 5; i++) Application.DoEvents(); }
}
