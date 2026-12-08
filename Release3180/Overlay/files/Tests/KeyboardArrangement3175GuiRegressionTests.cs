using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.Core;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;
using Tower_Unite_Instrument_Autoplayer.GUI;
using WindowsInput.Native;

// Owned synthetic score and preview sessions only: no native input, audio device,
// recognition model, network access, or private user report is used by this suite.
internal static class KeyboardArrangement3175GuiRegressionTests
{
    private const BindingFlags Private = BindingFlags.Instance | BindingFlags.NonPublic;
    private sealed class NoInput : IKeyboardSink
    {
        internal int Calls;
        public void KeyDown(VirtualKeyCode key) { Calls++; throw new InvalidOperationException("Preparation cannot send keys."); }
        public void KeyUp(VirtualKeyCode key) { Calls++; }
    }
    private sealed class Preview : ILocalPreviewSession
    {
        internal readonly TaskCompletionSource<bool> Finished = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        internal bool DelayCancellation, Disposed;
        internal PreparedSongDocument Played;
        internal CancellationToken Token;
        private CancellationTokenRegistration registration;
        public double PositionMs { get { return 0; } }
        public double DurationMs { get { return Played == null ? 0 : Played.Document.DurationMs; } }
        public int CurrentSongIndex { get { return 0; } }
        public IReadOnlyList<int> ActiveMidiNotes { get { return new int[0]; } }
        public float Volume { get; set; }
        public Task PlayAsync(PreparedSongDocument prepared, CancellationToken cancellation)
        {
            Played = prepared; Token = cancellation;
            registration = cancellation.Register(() => { if (!DelayCancellation) Finished.TrySetCanceled(); });
            return Finished.Task;
        }
        public void Dispose() { registration.Dispose(); Disposed = true; }
    }

    internal static void Run(Action<bool, string> check)
    {
        check(Thread.CurrentThread.GetApartmentState() == ApartmentState.STA && Application.MessageLoop
            && SynchronizationContext.Current is WindowsFormsSynchronizationContext,
            "3175 arrangement GUI runs inside the native STA message loop and WinForms synchronization context");
        int scale = StudioTheme.TextScalePercent; bool compact = StudioTheme.Compact;
        try
        {
            StudioTheme.Compact = false;
            var source = Fixture(); var candidate = KeyboardArrangement3175.Prepare(source, CancellationToken.None);
            check(!candidate.Analysis.IsOverloaded && candidate.MergedAttacks > 0 && candidate.ShiftedAttacks > 0,
                "3175 GUI fixture uses a real feasible derived arrangement with preserved original MIDI");
            foreach (int percent in new[] { 100, 110, 125 }) CheckLayout(check, source, candidate, percent);
            var dense = KeyboardPreparation3178RegressionTests.DenseFixture();
            var recovered = KeyboardArrangement3175.PrepareForReview(dense, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
            foreach (int percent in new[] { 100, 110, 125 }) CheckLayout(check, dense, recovered, percent, "keyboard-overload3179");
            var sustained = MajesticSustain3178RegressionTests.LongFixture();
            var articulated = KeyboardArrangement3175.PrepareForReview(sustained, CancellationToken.None, KeyboardPlaybackMode.PreserveTempo, true);
            foreach (int percent in new[] { 100, 110, 125 }) CheckLayout(check, sustained, articulated, percent, "keyboard-sustain3179");
            StudioTheme.SetTextScale(100);
            CheckPreviewLifetime(check, source, candidate);
            CheckOwnerCancellation(check, source, candidate);
            CheckMainPreparation(check);
        }
        finally { StudioTheme.SetTextScale(scale); StudioTheme.Compact = compact; }
    }

    private static void CheckLayout(Action<bool, string> check, SongDocument source, KeyboardArrangementResult3175 candidate, int percent,
        string capturePrefix = "keyboard-arrangement3175")
    {
        StudioTheme.SetTextScale(percent);
        using (var window = new KeyboardArrangementForm3175(source, candidate,
            () => { throw new InvalidOperationException("A layout check cannot start audio."); }, CancellationToken.None))
        {
            Show(window);
            check(StudioTheme.TextScalePercent == percent,
                "3175 arrangement test uses the requested supported application text scale " + percent + "%");
            var scroll = Find<Panel>(window, "KeyboardArrangementScroll3175");
            check(!scroll.HorizontalScroll.Visible,
                "3175 arrangement has no horizontal scroll at 560x420 and " + percent + "% text");
            foreach (string name in new[] { "Explanation", "Changes", "Timing", "Status" })
            {
                var label = Find<Label>(window, "KeyboardArrangement" + name + "3175");
                using (var graphics = label.CreateGraphics())
                {
                    var measured = TextRenderer.MeasureText(graphics, label.Text, label.Font,
                        new Size(Math.Max(1, label.ClientSize.Width), 32767), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix | TextFormatFlags.TextBoxControl);
                    check(measured.Height <= label.ClientSize.Height + 2 && label.Width <= scroll.ClientSize.Width - scroll.Padding.Horizontal,
                        "3175 " + name + " wraps fully within the narrow " + percent + "% arrangement layout");
                }
            }
            foreach (string name in new[] { "ListenBefore", "ListenAfter", "Stop", "Apply", "Keep" })
            {
                var button = Find<StudioButton>(window, "KeyboardArrangement" + name + "3175");
                bool footer = name == "Apply" || name == "Keep";
                if (!footer) { scroll.ScrollControlIntoView(button); Settle(window); }
                var viewport = footer ? (Control)window : scroll;
                bool within = viewport.RectangleToScreen(viewport.ClientRectangle).Contains(button.RectangleToScreen(button.ClientRectangle));
                using (var graphics = button.CreateGraphics())
                {
                    var content = button.GetContentLayout3151(graphics).TextBounds;
                    var measured = TextRenderer.MeasureText(graphics, button.Text, button.Font,
                        new Size(Math.Max(1, content.Width), 32767), TextFormatFlags.WordBreak | TextFormatFlags.NoPrefix);
                    check(within && measured.Height <= content.Height + 2 && button.TabStop,
                        "3175 " + name + " caption and keyboard target remain reachable at " + percent + "%");
                }
            }
            window.ActiveControl = Find<Button>(window, "KeyboardArrangementKeep3175");
            scroll.AutoScrollPosition = Point.Empty; Settle(window);
            Capture(window, capturePrefix + "-" + percent + "-narrow");
            window.Close(); Wait(() => window.IsDisposed);
        }
    }

    private static void CheckPreviewLifetime(Action<bool, string> check, SongDocument source, KeyboardArrangementResult3175 candidate)
    {
        var sessions = new List<Preview>(); string before = Json(source), after = Json(candidate.Prepared.Document);
        using (var unrelatedAnalysis = new CancellationTokenSource())
        using (var window = new KeyboardArrangementForm3175(source, candidate, () =>
        {
            var session = new Preview { DelayCancellation = sessions.Count == 0 };
            sessions.Add(session); return session;
        }, CancellationToken.None))
        try
        {
            Show(window); Click(window, "ListenBefore"); Wait(() => sessions.Count == 1 && sessions[0].Played != null);
            check(Json(sessions[0].Played.Document) == Json(SongDocumentCodec.Prepare(source).Document)
                && Find<Button>(window, "KeyboardArrangementStop3175").Enabled,
                "3175 before-preview receives the current complete keyboard score without changing the source");
            Click(window, "ListenAfter"); Wait(() => sessions[0].Token.IsCancellationRequested);
            check(sessions.Count == 1 && !sessions[0].Disposed,
                "3175 switching preview waits for the old audio worker to finish instead of overlapping two sessions");
            sessions[0].Finished.TrySetCanceled(); Wait(() => sessions.Count == 2 && sessions[1].Played != null);
            check(sessions[0].Disposed && Json(sessions[1].Played.Document) == after
                && Json(source) == before && !unrelatedAnalysis.IsCancellationRequested,
                "3175 after-preview uses the explicit variant and retires only its own previous preview");
            Click(window, "Stop"); Pump(window.PreviewTask);
            check(sessions[1].Token.IsCancellationRequested && sessions[1].Disposed
                && !Find<Button>(window, "KeyboardArrangementStop3175").Enabled
                && !unrelatedAnalysis.IsCancellationRequested && Json(source) == before,
                "3175 Stop releases preview audio without resetting the song or an unrelated analysis token");
            Click(window, "ListenAfter"); Wait(() => sessions.Count == 3 && sessions[2].Played != null);
            sessions[2].DelayCancellation = true; window.Close();
            check(window.Visible && !window.IsDisposed && sessions[2].Token.IsCancellationRequested && !sessions[2].Disposed,
                "3175 closing waits for its cancelled preview worker before disposing the dialog");
            sessions[2].Finished.TrySetCanceled(); Wait(() => window.IsDisposed);
            check(sessions[2].Disposed && Json(source) == before && !unrelatedAnalysis.IsCancellationRequested,
                "3175 close releases the last preview and leaves independent analysis and original MIDI intact");
        }
        finally
        {
            foreach (var session in sessions) session.Finished.TrySetCanceled();
            if (!window.IsDisposed) { window.Close(); Wait(() => window.IsDisposed); }
        }
    }

    private static void CheckOwnerCancellation(Action<bool, string> check, SongDocument source, KeyboardArrangementResult3175 candidate)
    {
        foreach (bool active in new[] { false, true })
        using (var owner = new CancellationTokenSource())
        using (var unrelated = new CancellationTokenSource())
        {
            Preview preview = null;
            using (var window = new KeyboardArrangementForm3175(source, candidate, () => preview = new Preview(), owner.Token))
            {
                Show(window);
                if (active) { Click(window, "ListenBefore"); Wait(() => preview != null && preview.Played != null); }
                Task.Run(() => owner.Cancel()).GetAwaiter().GetResult(); Wait(() => window.IsDisposed);
                check(window.DialogResult == DialogResult.Cancel && !unrelated.IsCancellationRequested
                    && (active ? preview.Token.IsCancellationRequested && preview.Disposed : preview == null),
                    "3175 cancellation from the preparation owner closes its " + (active ? "playing" : "idle") + " dialog and no independent operation");
            }
        }
        using (var cancelled = new CancellationTokenSource())
        {
            cancelled.Cancel(); int factories = 0;
            using (var window = new KeyboardArrangementForm3175(source, candidate, () => { factories++; return new Preview(); }, cancelled.Token))
            {
                Show(window); Wait(() => window.IsDisposed);
                check(factories == 0 && window.DialogResult == DialogResult.Cancel,
                    "3175 cancellation before handle creation retires the dialog without starting preview audio");
            }
        }
    }

    private static void CheckMainPreparation(Action<bool, string> check)
    {
        var previousDocument = Autoplayer.CaptureDocument(); var previousSink = Autoplayer.KeyboardSink;
        bool previousAutomatic = Autoplayer.AutoTuneKeyboard; var previousMode = Autoplayer.KeyboardMode;
        bool prefetch = GraphicalUserInterface.BackgroundPrefetchDefault, persistence = GraphicalUserInterface.CatalogPersistenceDefault;
        var settings = Tower_Unite_Instrument_Autoplayer.Properties.Settings.Default;
        var savedSettings = settings.GetType().GetProperties(BindingFlags.Instance | BindingFlags.Public | BindingFlags.DeclaredOnly)
            .Where(property => property.CanRead && property.CanWrite && property.GetIndexParameters().Length == 0)
            .ToDictionary(property => property, property => property.GetValue(settings, null));
        string[] variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA" };
        var environment = variables.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        var storageField = typeof(WorkspaceStorage).GetField("current", BindingFlags.Static | BindingFlags.NonPublic);
        object previousStorage = storageField.GetValue(null);
        string root = Path.Combine(Path.GetTempPath(), "pianino-arrangement-ui3175-" + Guid.NewGuid().ToString("N"));
        GraphicalUserInterface main = null;
        var analysis = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        using (var analysisCancellation = new CancellationTokenSource())
        try
        {
            Directory.CreateDirectory(root);
            for (int index = 0; index < variables.Length - 1; index++)
                Environment.SetEnvironmentVariable(variables[index], index == 0 ? root : Path.Combine(root, "profile-" + index));
            Environment.SetEnvironmentVariable(variables[variables.Length - 1], "1"); storageField.SetValue(null, null);
            GraphicalUserInterface.BackgroundPrefetchDefault = GraphicalUserInterface.CatalogPersistenceDefault = false;
            AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Off).Save(UpdateLauncher.WorkDirectory);
            settings.DraftNotation = ""; settings.AutoTuneKeyboard = true; settings.KeyboardMode = "PreserveTempo";
            settings.TempoChangesExplicitlyAllowed = false; settings.Save();
            var input = new NoInput(); Autoplayer.KeyboardSink = input;
            main = new GraphicalUserInterface(); Field<IDisposable>(main, "gkh").Dispose(); Field<IDisposable>(main, "automaticUpdates").Dispose();
            Set(main, "onlineAutomaticEnabled", false); Field<System.Windows.Forms.Timer>(main, "diagnosticTimer").Stop();
            main.Show(); Settle(main);
            int previewFactories = 0;
            main.PreviewSessionFactory = () => { previewFactories++; return new Preview(); };
            Set(main, "gameAudioOperation3173", analysis.Task); Set(main, "gameAudioCancellation3173", analysisCancellation);
            Autoplayer.RestoreDocument(Fixture()); Autoplayer.AutoTuneKeyboard = true; Autoplayer.KeyboardMode = KeyboardPlaybackMode.PreserveTempo;
            main.UpdateEverything(); Set(main, "editorDirty", false); Set(main, "editorHasError", false);
            var prepare = Find<Button>(main, "StudioPrepareGame3175");
            var options = Find<StudioButton>(main, "NeonPartActions3180");
            var play = Find<Button>(main, "NeonStart3180"); var stop = Find<Button>(main, "NeonStop3180");
            var prepareAction = OpenPreparation3180(main);
            check(prepareAction.Visible && prepareAction.Enabled && options.Visible && options.TabStop
                && prepareAction.Text == "Подготовить к игре…" && play.Visible && stop.Visible,
                "3180 game adaptation is a real keyboard-accessible action in the main score menu beside the shared transport");
            Field<ContextMenuStrip>(main, "neonPartMenu3180").Close();
            foreach (int percent in new[] { 100, 110, 125 })
            {
                StudioTheme.SetTextScale(percent); StudioTheme.Apply(main); Call(main, "ApplyStudioDensity39");
                main.ClientSize = new Size(960, 720); Settle(main);
                using (var graphics = main.CreateGraphics())
                    Console.WriteLine("MAIN_PREPARATION_SCALE requested=" + percent + " actual=" + StudioTheme.TextScalePercent
                        + " graphics_dpi=" + graphics.DpiX + "x" + graphics.DpiY + " native_windows_dpi_transition=False");
                check(StudioTheme.TextScalePercent == percent,
                    "3175 main preparation test uses the requested supported application text scale " + percent + "%");
                check(new[] { options, play, stop }.All(button => button.Visible
                    && button.Parent.ClientRectangle.Contains(button.Bounds)
                    && main.RectangleToScreen(main.ClientRectangle).Contains(button.RectangleToScreen(button.ClientRectangle)))
                    && !play.RectangleToScreen(play.ClientRectangle).IntersectsWith(stop.RectangleToScreen(stop.ClientRectangle)),
                    "3180 the main adaptation menu, Play and Stop actions remain reachable and non-overlapping at " + percent + "% application text scale");
                var volume = Find<StudioSeekBar315>(main, "NeonVolume3180");
                var volumeLabel = Find<Label>(main, "NeonVolumeLabel3180");
                bool hasGlyph;
                using (var graphics = options.CreateGraphics()) hasGlyph = options.GetContentLayout3151(graphics).HasIcon;
                check(volume.Visible && volume.Enabled && volume.Parent.ClientRectangle.Contains(volume.Bounds)
                    && volume.Parent.ClientRectangle.Contains(volumeLabel.Bounds)
                    && !volume.Bounds.IntersectsWith(volumeLabel.Bounds)
                    && main.RectangleToScreen(main.ClientRectangle).Contains(volume.RectangleToScreen(volume.ClientRectangle))
                    && hasGlyph && options.AccessibleName == "Действия с партией",
                    "3180 main volume and the actual composition-menu glyph remain reachable at " + percent + "% application text scale");
                Capture(main, "studio-prepare3175-" + percent + "-narrow");
            }
            StudioTheme.SetTextScale(100); StudioTheme.Apply(main); Call(main, "ApplyStudioDensity39"); Settle(main);
            Set(main, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)(token =>
                Task.FromResult(new KeyboardTimingAnalysis { HoldMs = 4, KeyGapMs = 2, ModifierLeadMs = 1,
                    EffectiveTempoPercent = 100, AutomaticTempoScale = 1, PlaybackMode = KeyboardPlaybackMode.PreserveTempo })));
            string original = Json(Autoplayer.CaptureDocument()); long revision = Autoplayer.CurrentDocumentRevision;
            var history = (DraftHistory)Call(main, "GetStudioDraftHistory");
            ExactDocument3178(main, "3175-before-Keep-diagnostic", original, Autoplayer.CaptureDocument());
            RunPreparationWithChoice(main, "Keep", dialog => check(ExactDocument3178(main, "3175-Keep-review", original, Autoplayer.CaptureDocument())
                && !history.HasDraft && !analysisCancellation.IsCancellationRequested && !prepare.Enabled,
                "3175 opening the review through actual preparation leaves the source and history unchanged while analysis continues"));
            check(ExactDocument3178(main, "3175-Keep-current", original, Autoplayer.CaptureDocument())
                && Autoplayer.CurrentDocumentRevision == revision && !history.HasDraft && prepare.Enabled,
                "3175 explicit Keep preserves every serialized document byte and creates no replacement draft");
            ExactDocument3178(main, "3175-before-Apply-diagnostic", original, Autoplayer.CaptureDocument());
            RunPreparationWithChoice(main, "Apply", dialog =>
            {
                ExactDocument3178(main, "3175-Apply-review-diagnostic", original, Autoplayer.CaptureDocument());
                check(Find<Button>(dialog, "KeyboardArrangementApply3175").Enabled,
                    "3175 only a feasible candidate exposes its explicit Apply action");
            });
            var applied = Autoplayer.CaptureDocument(); var originalDocument = new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024 }.Deserialize<SongDocument>(original);
            check(applied.TimedNotes.Count == originalDocument.TimedNotes.Count - 1 && applied.ExecutionProfile.MinimumHoldMs >= 20
                && applied.ExecutionProfile.MinimumKeyGapMs >= 8 && !applied.ExecutionProfile.HasGameConfirmation
                && Autoplayer.CurrentDocumentRevision > revision,
                "3175 explicit Apply commits the reviewed arrangement and conservative profile without inventing game confirmation");
            check(Json(applied.MidiEvents) == Json(originalDocument.MidiEvents) && Json(applied.MusicWorkspace) == Json(originalDocument.MusicWorkspace)
                && applied.DurationMs == originalDocument.DurationMs && applied.NormalDelayMs == originalDocument.NormalDelayMs
                && applied.TimingReferenceNormalMs == originalDocument.TimingReferenceNormalMs
                && Autoplayer.KeyboardMode == KeyboardPlaybackMode.PreserveTempo,
                "3175 actual preparation preserves original MIDI/workspace, duration and chosen tempo policy");
            Console.WriteLine("PREPARATION_HISTORY3178 stage=3175-Apply; hasDraft=" + history.HasDraft);
            check(history.HasDraft && ExactDocument3178(main, "3175-Apply-history", original, history.Load().Document, history),
                "3175 actual Apply stores the complete previous song in the existing recoverable history");
            Pump((Task)Call(main, "RestoreStudioDraftAsync"));
            bool originalRestored = ExactDocument3178(main, "3175-Undo-current", original, Autoplayer.CaptureDocument());
            bool appliedRetained = originalRestored && ExactDocument3178(main, "3175-Undo-history", Json(applied), history.Load().Document, history);
            if (!originalRestored) TraceStoredHistory3178("3175-Undo-history-diagnostic", Json(applied), null, history);
            check(originalRestored && appliedRetained,
                "3175 the existing Undo/history path restores the exact original and retains the applied variant for recovery");
            Set(main, "stableGameInputAnalyzer3161", (Func<CancellationToken, Task<KeyboardTimingAnalysis>>)
                (token => Autoplayer.AnalyzeKeyboardTimingAsync(token)));
            foreach (bool automatic in new[] { true, false })
            {
                Autoplayer.RestoreDocument(KeyboardPreparation3178RegressionTests.DenseFixture());
                Autoplayer.AutoTuneKeyboard = automatic; Autoplayer.KeyboardMode = KeyboardPlaybackMode.PreserveTempo;
                main.UpdateEverything(); Set(main, "editorDirty", false); Set(main, "editorHasError", false);
                string denseOriginal = Json(Autoplayer.CaptureDocument());
                string denseMode = automatic ? "automatic" : "manual";
                ExactDocument3178(main, "3178-" + denseMode + "-before-Keep-diagnostic", denseOriginal, Autoplayer.CaptureDocument());
                RunPreparationWithChoice(main, "Keep", dialog =>
                {
                    check(Find<Button>(dialog, "KeyboardArrangementApply3175").Enabled
                        && Find<Label>(dialog, "KeyboardArrangementTiming3175").Text.Contains("Текущий темп 100%")
                        && Find<Label>(dialog, "KeyboardArrangementExplanation3175").Text.Contains("только после применения")
                        && Autoplayer.CaptureDocument().NormalDelayMs == 200,
                        "3178 an overloaded " + (automatic ? "automatic" : "manual") + " score exposes a feasible tempo proposal before any mutation");
                    Capture(dialog, "keyboard-overload3179-main-" + (automatic ? "automatic" : "manual"));
                });
                check(ExactDocument3178(main, "3178-" + denseMode + "-Keep-current", denseOriginal, Autoplayer.CaptureDocument())
                    && Autoplayer.AutoTuneKeyboard == automatic,
                    "3178 Keep leaves the dense score, current tempo and selected timing policy unchanged");
                ExactDocument3178(main, "3178-" + denseMode + "-before-Apply-diagnostic", denseOriginal, Autoplayer.CaptureDocument());
                RunPreparationWithChoice(main, "Apply", dialog =>
                    ExactDocument3178(main, "3178-" + denseMode + "-Apply-review-diagnostic", denseOriginal, Autoplayer.CaptureDocument()));
                var accepted = Autoplayer.CaptureDocument();
                var playable = Autoplayer.AnalyzeKeyboardTiming();
                check(!playable.IsOverloaded && accepted.TimedNotes.Count == 21 && accepted.NormalDelayMs > 200
                    && Autoplayer.AutoTuneKeyboard == automatic && Autoplayer.KeyboardMode == KeyboardPlaybackMode.PreserveTempo,
                    "3178 Apply commits the reviewed playable tempo without dropping attacks or changing automatic/manual policy");
                check(ExactDocument3178(main, "3178-" + denseMode + "-Apply-history", denseOriginal, history.Load().Document, history),
                    "3178 the dense score's original tempo and complete MIDI are retained by the existing history");
                Pump((Task)Call(main, "RestoreStudioDraftAsync"));
                bool denseRestored = ExactDocument3178(main, "3178-" + denseMode + "-Undo-current", denseOriginal, Autoplayer.CaptureDocument());
                // Inspect persisted bytes without another Load(), state mutation,
                // or assertion in this scenario's original Undo contract.
                TraceStoredHistory3178("3178-" + denseMode + "-Undo-history-diagnostic", Json(accepted), null, history);
                check(denseRestored && Autoplayer.AutoTuneKeyboard == automatic,
                    "3178 Undo restores the exact dense score and original tempo after applying the recovery");
            }
            Autoplayer.RestoreDocument(MajesticSustain3178RegressionTests.LongFixture()); Autoplayer.AutoTuneKeyboard = true;
            main.UpdateEverything(); Set(main, "editorDirty", false); Set(main, "editorHasError", false);
            string sustainOriginal = Json(Autoplayer.CaptureDocument());
            check(!Autoplayer.AnalyzeKeyboardTiming().IsOverloaded, "3178 the long-note GUI fixture is already playable before sustain preparation");
            RunPreparationWithChoice(main, "Apply", dialog => check(
                Find<Label>(dialog, "KeyboardArrangementChanges3175").Text.Contains("редких повторов")
                && Json(Autoplayer.CaptureDocument()) == sustainOriginal,
                "3178 the main preparation action explains optional sparse repetitions before committing even for a playable long-note score"));
            Console.WriteLine("SUSTAIN_APPLY3179 notes=" + Autoplayer.CaptureDocument().TimedNotes.Count
                + " normal=" + Autoplayer.CaptureDocument().NormalDelayMs
                + " history_matches=" + (Json(history.Load().Document) == sustainOriginal)
                + " analysis=" + Field<Label>(main, "TimingAnalysisLabel").Text
                + " status=" + Field<Label>(main, "PlaylistStatusLabel").Text);
            check(Autoplayer.CaptureDocument().TimedNotes.Count == 2 && !Autoplayer.AnalyzeKeyboardTiming().IsOverloaded
                && Autoplayer.CaptureDocument().NormalDelayMs == 200 && Json(history.Load().Document) == sustainOriginal,
                "3179 reviewed long notes add one rhythm-aligned repeat with a complete sound tail before note-off and a recoverable original");
            Pump((Task)Call(main, "RestoreStudioDraftAsync"));
            check(Json(Autoplayer.CaptureDocument()) == sustainOriginal, "3178 Undo removes optional sustain repetitions and restores the entire original");
            check(input.Calls == 0 && previewFactories == 0 && !analysis.Task.IsCompleted && !analysisCancellation.IsCancellationRequested
                && ReferenceEquals(Field<Task>(main, "gameAudioOperation3173"), analysis.Task),
                "3175 prepare, Keep, Apply and Undo send no input, start no unsolicited preview and do not restart or cancel an ongoing analysis");
            // Keep the original 142 checks and their execution order intact.
            // The controlled rebind cases run afterwards in this same owned form.
            CheckTimingRebind3180(main, check);
            check(input.Calls == 0 && previewFactories == 0 && !analysis.Task.IsCompleted && !analysisCancellation.IsCancellationRequested
                && ReferenceEquals(Field<Task>(main, "gameAudioOperation3173"), analysis.Task),
                "3180 timing rebind and ordinary timing edits send no input, start no preview and leave the independent analysis running");
        }
        finally
        {
            analysis.TrySetResult(true);
            if (main != null)
            {
                Set(main, "gameAudioCancellation3173", null);
                if (!main.IsDisposed) { main.Close(); Wait(() => main.IsDisposed); }
                main.Dispose();
            }
            Autoplayer.RestoreDocument(previousDocument); Autoplayer.KeyboardSink = previousSink;
            Autoplayer.AutoTuneKeyboard = previousAutomatic; Autoplayer.KeyboardMode = previousMode;
            foreach (var property in savedSettings) property.Key.SetValue(settings, property.Value, null);
            settings.Save();
            GraphicalUserInterface.BackgroundPrefetchDefault = prefetch; GraphicalUserInterface.CatalogPersistenceDefault = persistence;
            storageField.SetValue(null, previousStorage);
            foreach (var value in environment) Environment.SetEnvironmentVariable(value.Key, value.Value);
            try { Directory.Delete(root, true); } catch (IOException) { }
        }
    }

    private static void CheckTimingRebind3180(GraphicalUserInterface main, Action<bool, string> check)
    {
        var hold = Field<NumericUpDown>(main, "SingleKeyHoldBox");
        var chord = Field<NumericUpDown>(main, "ChordDelayBox");
        var holdEdit = hold.Controls.OfType<TextBox>().Single();
        var chordEdit = chord.Controls.OfType<TextBox>().Single();
        var automatic = Field<CheckBox>(main, "AutoTuneKeyboardCheckBox");
        foreach (bool updateAll in new[] { true, false })
        foreach (bool pending in new[] { false, true })
        {
            automatic.Checked = true;
            Autoplayer.RestoreDocument(Fixture()); Autoplayer.AutoTuneKeyboard = true;
            main.UpdateEverything();
            int[] manualBefore = ManualTimingCache3180(main);
            if (pending) { holdEdit.Text = "025"; chordEdit.Text = "08"; }
            // Child text stages a real native pending edit without validating it.
            // Restore changes the model only; the critical refresh is still ahead.
            Autoplayer.RestoreDocument(KeyboardPreparation3178RegressionTests.DenseFixture());
            string before = Json(Autoplayer.CaptureDocument());
            long revision = Autoplayer.CurrentDocumentRevision;
            string path = updateAll ? "UpdateEverything" : "RefreshDeviceTimingFields";
            string scenario = path + (pending ? " pending edit" : " control");
            bool staged = automatic.Checked && Autoplayer.AutoTuneKeyboard && !Field<bool>(main, "isLoading")
                && Autoplayer.SingleKeyHoldMs == 20 && Autoplayer.ChordInternalDelayMs == 2
                && NumericTimingState3180(hold, 25, pending ? "025" : "25", pending)
                && NumericTimingState3180(chord, 8, pending ? "08" : "8", pending);
            check(staged, "3180 " + scenario + " starts with model 20/2 and independently verified native raw UI 25/8");

            // Exactly one real production refresh, without pumping, sleeping,
            // reading NumericUpDown.Value, reloading history or retrying.
            if (updateAll) main.UpdateEverything();
            else Call(main, "RefreshDeviceTimingFields");
            string after = Json(Autoplayer.CaptureDocument());
            long afterRevision = Autoplayer.CurrentDocumentRevision;
            check(staged && before == after && revision == afterRevision,
                "3180 " + scenario + " preserves the complete serialized document and its revision");
            check(NumericTimingState3180(hold, 20, 20m.ToString(System.Globalization.CultureInfo.CurrentCulture), false)
                && NumericTimingState3180(chord, 2, 2m.ToString(System.Globalization.CultureInfo.CurrentCulture), false)
                && !Field<bool>(main, "isLoading"),
                "3180 " + scenario + " converges native values and text to 20/2 with no pending edit");
            check(ManualTimingCache3180(main).SequenceEqual(manualBefore) && automatic.Checked && Autoplayer.AutoTuneKeyboard,
                "3180 " + scenario + " keeps the user's saved manual timing profile and automatic choice intact");
            Console.WriteLine("TIMING_REBIND3180 " + Json(new { path, pending, staged,
                beforeSha256 = Hash3178(Encoding.UTF8.GetBytes(before)), afterSha256 = Hash3178(Encoding.UTF8.GetBytes(after)),
                revision, afterRevision, hold = RawDiagnosticField3178(hold, "currentValue", "_currentValue"),
                chord = RawDiagnosticField3178(chord, "currentValue", "_currentValue"),
                holdUserEdit = RawDiagnosticField3178(hold, "userEdit", "_userEdit"),
                chordUserEdit = RawDiagnosticField3178(chord, "userEdit", "_userEdit") }));
            if (before != after) TraceJsonDifference3178("3180-" + scenario, before, after);
        }

        int[] cached = ManualTimingCache3180(main);
        automatic.Checked = false;
        check(!Autoplayer.AutoTuneKeyboard && Autoplayer.SingleKeyHoldMs == cached[0]
            && Autoplayer.ChordInternalDelayMs == cached[1] && Autoplayer.MaxNotesPerBurst == cached[2]
            && Autoplayer.BurstGapMs == cached[3],
            "3180 explicitly selecting manual timings still applies all four saved manual settings to the document");
        var expectedEdit = Autoplayer.CaptureDocument();
        string beforeEdit = Json(expectedEdit);
        holdEdit.Text = "030"; chordEdit.Text = "06";
        check(Json(Autoplayer.CaptureDocument()) == beforeEdit && hold.Increment == 1 && chord.Increment == 1
            && NumericTimingState3180(hold, cached[0], "030", true) && NumericTimingState3180(chord, cached[1], "06", true),
            "3180 ordinary child-text edits remain pending until native numeric validation outside a document rebind");
        // The native spinner validates the typed number and applies its normal
        // +1 step. Do not call a production event handler or assign private fields.
        hold.UpButton(); chord.UpButton();
        expectedEdit.SingleKeyHoldMs = 31; expectedEdit.ChordInternalDelayMs = 7;
        check(Json(Autoplayer.CaptureDocument()) == Json(expectedEdit)
            && ManualTimingCache3180(main).SequenceEqual(new[] { 31, 7, cached[2], cached[3] }),
            "3180 ordinary native timing edits still update exactly their document fields and the saved manual profile");
        check(NumericTimingState3180(hold, 31, 31m.ToString(System.Globalization.CultureInfo.CurrentCulture), false)
            && NumericTimingState3180(chord, 7, 7m.ToString(System.Globalization.CultureInfo.CurrentCulture), false),
            "3180 validated user timing edits retain their normal displayed values and clear native pending state");
        string manualDocument = Json(Autoplayer.CaptureDocument());
        automatic.Checked = true;
        Autoplayer.SingleKeyHoldMs = 20; Autoplayer.ChordInternalDelayMs = 2;
        Call(main, "RefreshDeviceTimingFields");
        check(Autoplayer.AutoTuneKeyboard && Autoplayer.SingleKeyHoldMs == 20 && Autoplayer.ChordInternalDelayMs == 2
            && ManualTimingCache3180(main).SequenceEqual(new[] { 31, 7, cached[2], cached[3] })
            && NumericTimingState3180(hold, 20, 20m.ToString(System.Globalization.CultureInfo.CurrentCulture), false)
            && NumericTimingState3180(chord, 2, 2m.ToString(System.Globalization.CultureInfo.CurrentCulture), false),
            "3180 refreshing automatic timings leaves the user's distinct manual timing choices available");
        automatic.Checked = false;
        check(Json(Autoplayer.CaptureDocument()) == manualDocument
            && NumericTimingState3180(hold, 31, 31m.ToString(System.Globalization.CultureInfo.CurrentCulture), false)
            && NumericTimingState3180(chord, 7, 7m.ToString(System.Globalization.CultureInfo.CurrentCulture), false),
            "3180 switching back to manual timings restores the complete user-edited timing document and UI");
    }

    private static int[] ManualTimingCache3180(GraphicalUserInterface main)
    {
        return new[] { Field<int>(main, "manualHoldMs"), Field<int>(main, "manualModifierLeadMs"),
            Field<int>(main, "manualBurstSize"), Field<int>(main, "manualBurstGapMs") };
    }

    private static bool NumericTimingState3180(NumericUpDown box, int value, string text, bool pending)
    {
        object rawValue = RawDiagnosticField3178(box, "currentValue", "_currentValue");
        return rawValue is decimal && (decimal)rawValue == value
            && object.Equals(RawDiagnosticField3178(box, "userEdit", "_userEdit"), pending)
            && box.Controls.OfType<TextBox>().Single().Text == text;
    }

    private static void RunPreparationWithChoice(GraphicalUserInterface main, string choice, Action<KeyboardArrangementForm3175> inspect)
    {
        bool handled = false; Exception failure = null;
        using (var timer = new System.Windows.Forms.Timer { Interval = 10 })
        {
            timer.Tick += (sender, args) =>
            {
                var dialog = Application.OpenForms.OfType<KeyboardArrangementForm3175>().FirstOrDefault();
                if (dialog == null || handled) return;
                handled = true; timer.Stop();
                try { inspect(dialog); Click(dialog, choice); }
                catch (Exception error) { failure = error; dialog.Close(); }
            };
            timer.Start(); OpenPreparation3180(main).PerformClick();
            Field<ContextMenuStrip>(main, "neonPartMenu3180").Close();
            Wait(() => handled && !Field<bool>(main, "preparingStableGameInput3161"));
        }
        if (failure != null) throw failure;
        if (!handled) throw new InvalidOperationException("Actual preparation did not open the arrangement review.");
    }

    private static ToolStripMenuItem OpenPreparation3180(GraphicalUserInterface main)
    {
        Find<Button>(main, "NeonPartActions3180").PerformClick();
        var menu = Field<ContextMenuStrip>(main, "neonPartMenu3180");
        Wait(() => menu.Visible);
        return menu.Items.OfType<ToolStripMenuItem>().Single(item => item.Name == "NeonPrepareGame3180");
    }

    private static SongDocument Fixture()
    {
        var notes = new List<TimedNoteEvent> { Note(100, 100, 60), Note(105, 140, 60), Note(109, 80, 64),
            Note(600, 100, 67), Note(605, 90, 72), Note(1100, 100, 64) };
        var messages = new List<TimedMidiEvent> { new TimedMidiEvent { TimeMs = 0, Status = 0xC0, Data1 = 0, TrackIndex = 1 } };
        foreach (var note in notes)
        {
            messages.Add(new TimedMidiEvent { TimeMs = note.StartMs, Status = 0x90, Data1 = note.MidiNoteNumber, Data2 = note.Velocity, TrackIndex = 1 });
            messages.Add(new TimedMidiEvent { TimeMs = note.StartMs + note.DurationMs, Status = 0x80, Data1 = note.MidiNoteNumber, Data2 = 0, TrackIndex = 1 });
        }
        return MusicWorkspaceService.EnsureState(new SongDocument { TimedNotes = notes, Notes = SongDocumentCodec.BuildTimedNotation(notes),
            DurationMs = 1500, NormalDelayMs = 200, TimingReferenceNormalMs = 200,
            MidiEvents = messages.OrderBy(message => message.TimeMs).ToList() });
    }
    private static TimedNoteEvent Note(double start, double duration, int pitch)
    {
        char key; if (!PianoKeyboardLayout.TryGetCharacter(pitch, out key)) throw new InvalidOperationException("Invalid synthetic pitch.");
        return new TimedNoteEvent { StartMs = start, DurationMs = duration, MidiNoteNumber = pitch, Velocity = 80, Character = key };
    }
    private static void Click(Control window, string action) { Find<Button>(window, "KeyboardArrangement" + action + "3175").PerformClick(); }
    private static void Show(Form window)
    { window.StartPosition = FormStartPosition.Manual; window.Location = new Point(20, 20); window.ClientSize = new Size(560, 420); window.Show(); if (!window.IsDisposed) Settle(window); }
    private static void Capture(Form window, string name)
    {
        string directory = Environment.GetEnvironmentVariable("PIANINO_PLAYBACK3175_SCREENSHOTS");
        if (string.IsNullOrWhiteSpace(directory)) return;
        Directory.CreateDirectory(directory); window.BringToFront(); Settle(window);
        using (var bitmap = new Bitmap(window.Width, window.Height))
        { window.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size)); bitmap.Save(Path.Combine(directory, name + ".png"), ImageFormat.Png); }
        Console.WriteLine("GUI_CAPTURE method=shown-native-form.DrawToBitmap; file=" + name + ".png");
    }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024 }.Serialize(value); }

    // Native-only evidence for an intermittent exact-document failure. The
    // result is still the original serialized-string equality: diagnostics must
    // never normalize values, pump UI messages, or change the test's outcome.
    private static bool ExactDocument3178(GraphicalUserInterface main, string stage, string expectedJson,
        SongDocument actual, DraftHistory history = null)
    {
        string actualJson = Json(actual);
        bool equal = actualJson == expectedJson;
        TracePreparationState3178(main, stage);
        try { TraceJsonDifference3178(stage, expectedJson, actualJson); }
        catch (Exception error) { Console.WriteLine("PREPARATION_DIAGNOSTIC3178 stage=" + stage + "; error=" + error.GetType().Name); }
        if (history != null) TraceStoredHistory3178(stage, expectedJson, actualJson, history);
        return equal;
    }

    private static void TracePreparationState3178(GraphicalUserInterface main, string stage)
    {
        try
        {
            var fields = new Dictionary<string, object>();
            foreach (string name in new[] { "documentGeneration", "editorPreparationGeneration", "editorDirty", "editorHasError",
                "editorPreparationPending", "isLoading", "preparingStableGameInput3161", "playbackOptionsReady", "updatingPlaybackOptions",
                "neonStartPending3180", "manualHoldMs", "manualModifierLeadMs", "manualBurstSize", "manualBurstGapMs",
                "AutoTuneKeyboardCheckBox", "KeyboardModeComboBox", "NormalDelayBox", "FastDelayBox", "SingleKeyHoldBox",
                "ChordDelayBox", "MaxNotesBox", "BurstGapBox", "editorParseTimer" })
            {
                var field = main.GetType().GetField(name, Private);
                object value = field == null ? "<missing-field>" : field.GetValue(main);
                var numeric = value as NumericUpDown; var checkbox = value as CheckBox;
                var combo = value as ComboBox; var timer = value as System.Windows.Forms.Timer;
                if (numeric != null)
                {
                    // Value.get may validate pending text and raise ValueChanged.
                    // Observe backing fields only; never fall back to that getter.
                    fields[name] = RawDiagnosticField3178(numeric, "currentValue", "_currentValue");
                    fields[name + ".rawUserEdit"] = RawDiagnosticField3178(numeric, "userEdit", "_userEdit");
                }
                else fields[name] = checkbox != null ? (object)checkbox.Checked
                    : combo != null ? (object)combo.SelectedIndex : timer != null ? (object)timer.Enabled : value;
            }
            Console.WriteLine("PREPARATION_STATE3178 " + Json(new { stage,
                revision = Autoplayer.CurrentDocumentRevision, autoTune = Autoplayer.AutoTuneKeyboard,
                keyboardMode = Autoplayer.KeyboardMode.ToString(), normalMs = Autoplayer.DelayAtNormalSpeed,
                fastMs = Autoplayer.DelayAtFastSpeed, holdMs = Autoplayer.SingleKeyHoldMs,
                chordMs = Autoplayer.ChordInternalDelayMs, burstSize = Autoplayer.MaxNotesPerBurst,
                burstGapMs = Autoplayer.BurstGapMs, fields }));
        }
        catch (Exception error) { Console.WriteLine("PREPARATION_STATE3178 stage=" + stage + "; error=" + error.GetType().Name); }
    }

    private static object RawDiagnosticField3178(object target, params string[] names)
    {
        for (Type type = target.GetType(); type != null; type = type.BaseType)
            foreach (string name in names)
            {
                var field = type.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.DeclaredOnly);
                if (field != null) return field.GetValue(target);
            }
        return "<diagnostic-unavailable:" + string.Join("/", names) + ">";
    }

    private static void TraceStoredHistory3178(string stage, string expectedJson, string loadedJson, DraftHistory history)
    {
        // Read the envelope directly: calling Load here would run validation and
        // could update DraftHistory's recovery flag. Never print profile paths.
        foreach (string suffix in new[] { "", ".bak" })
        {
            string slot = suffix.Length == 0 ? "primary" : "backup";
            try
            {
                string path = history.FilePath + suffix;
                if (!File.Exists(path))
                { Console.WriteLine("PREPARATION_HISTORY3178 stage=" + stage + "; slot=" + slot + "; exists=false"); continue; }
                byte[] bytes = File.ReadAllBytes(path);
                var serializer = new JavaScriptSerializer { MaxJsonLength = 128 * 1024 * 1024, RecursionLimit = 64 };
                var envelope = serializer.Deserialize<DraftEnvelope>(Encoding.UTF8.GetString(bytes));
                var snapshot = (IDictionary<string, object>)serializer.DeserializeObject(envelope.Snapshot);
                string storedJson = Json(snapshot["Document"]);
                Console.WriteLine("PREPARATION_HISTORY3178 " + Json(new { stage, slot, bytes = bytes.Length,
                    fileSha256 = Hash3178(bytes), version = envelope.Version,
                    snapshotSha256 = Hash3178(Encoding.UTF8.GetBytes(envelope.Snapshot)), envelopeSha256 = envelope.Sha256,
                    recoveredFromBackup = !string.IsNullOrEmpty(history.Warning) }));
                TraceJsonDifference3178(stage + "-" + slot + "-expected-vs-stored", expectedJson, storedJson);
                if (loadedJson != null && suffix.Length == 0)
                    TraceJsonDifference3178(stage + "-primary-stored-vs-loaded", storedJson, loadedJson);
            }
            catch (Exception error)
            { Console.WriteLine("PREPARATION_HISTORY3178 stage=" + stage + "; slot=" + slot + "; error=" + error.GetType().Name); }
        }
    }

    private static string Hash3178(byte[] bytes)
    { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant(); }

    private static void TraceJsonDifference3178(string stage, string expectedJson, string actualJson)
    {
        Console.WriteLine("PREPARATION_DOCUMENT3178 " + Json(new { stage, equal = expectedJson == actualJson,
            expectedLength = expectedJson.Length, actualLength = actualJson.Length,
            expectedSha256 = Hash3178(Encoding.UTF8.GetBytes(expectedJson)), actualSha256 = Hash3178(Encoding.UTF8.GetBytes(actualJson)) }));
        if (expectedJson == actualJson) return;
        var serializer = new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024 };
        var differences = new List<string>(); int differenceCount = 0;
        CollectJsonDifferences3178("$", serializer.DeserializeObject(expectedJson), serializer.DeserializeObject(actualJson), differences, ref differenceCount);
        foreach (string difference in differences) Console.WriteLine("PREPARATION_DELTA3178 stage=" + stage + "; " + difference);
        int firstCharacter = 0;
        while (firstCharacter < Math.Min(expectedJson.Length, actualJson.Length) && expectedJson[firstCharacter] == actualJson[firstCharacter]) firstCharacter++;
        Console.WriteLine("PREPARATION_DELTA3178 stage=" + stage + "; propertyDifferences=" + differenceCount
            + "; emitted=" + differences.Count + "; firstDifferentCharacter=" + firstCharacter);
        if (differenceCount == 0)
        {
            int start = Math.Max(0, firstCharacter - 60);
            Console.WriteLine("PREPARATION_SERIALIZATION3178 " + Json(new { stage, start,
                expected = expectedJson.Substring(start, Math.Min(180, expectedJson.Length - start)),
                actual = actualJson.Substring(start, Math.Min(180, actualJson.Length - start)) }));
        }
    }

    private static void CollectJsonDifferences3178(string path, object expected, object actual, List<string> differences, ref int count)
    {
        var leftObject = expected as IDictionary<string, object>; var rightObject = actual as IDictionary<string, object>;
        if (leftObject != null && rightObject != null)
        {
            foreach (string key in leftObject.Keys.Union(rightObject.Keys).OrderBy(key => key, StringComparer.Ordinal))
            {
                object left, right; bool hasLeft = leftObject.TryGetValue(key, out left), hasRight = rightObject.TryGetValue(key, out right);
                if (!hasLeft || !hasRight)
                    AddJsonDifference3178(path + "." + key, hasLeft ? Json(left) : "<missing-property>", hasRight ? Json(right) : "<missing-property>", differences, ref count);
                else CollectJsonDifferences3178(path + "." + key, left, right, differences, ref count);
            }
            return;
        }
        var leftArray = expected as IList; var rightArray = actual as IList;
        if (leftArray != null && rightArray != null)
        {
            if (leftArray.Count != rightArray.Count)
                AddJsonDifference3178(path + ".length", Json(leftArray.Count), Json(rightArray.Count), differences, ref count);
            for (int index = 0; index < Math.Min(leftArray.Count, rightArray.Count); index++)
                CollectJsonDifferences3178(path + "[" + index + "]", leftArray[index], rightArray[index], differences, ref count);
            return;
        }
        string expectedValue = Json(expected), actualValue = Json(actual);
        if (expectedValue != actualValue) AddJsonDifference3178(path, expectedValue, actualValue, differences, ref count);
    }

    private static void AddJsonDifference3178(string path, string expected, string actual, List<string> differences, ref int count)
    {
        count++;
        if (differences.Count >= 24) return;
        const int limit = 240;
        differences.Add("path=" + path + "; expected=" + (expected.Length > limit ? expected.Substring(0, limit) + "..." : expected)
            + "; actual=" + (actual.Length > limit ? actual.Substring(0, limit) + "..." : actual));
    }

    private static T Find<T>(Control window, string name) where T : Control { return window.Controls.Find(name, true).OfType<T>().Single(); }
    private static T Field<T>(object target, string name) { return (T)target.GetType().GetField(name, Private).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Private).SetValue(target, value); }
    private static object Call(object target, string name, params object[] arguments)
    { try { return target.GetType().GetMethod(name, Private).Invoke(target, arguments); } catch (TargetInvocationException error) { throw error.InnerException ?? error; } }
    private static void Settle(Form window) { for (int index = 0; index < 4; index++) { window.PerformLayout(); Application.DoEvents(); } }
    private static void Pump(Task task) { Wait(() => task.IsCompleted); task.GetAwaiter().GetResult(); }
    private static void Wait(Func<bool> done)
    { var watch = Stopwatch.StartNew(); while (!done()) { if (watch.ElapsedMilliseconds > 30000) throw new TimeoutException("3175 arrangement GUI did not settle."); Application.DoEvents(); Thread.Sleep(5); } Application.DoEvents(); }
}
