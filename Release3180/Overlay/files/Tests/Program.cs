using System;
using System.Diagnostics;
using System.Reflection;

internal static class RegressionTestRunner
{
    private static int checks;
    private static int failures;

    [STAThread]
    private static int Main(string[] args)
    {
        Console.OutputEncoding = new System.Text.UTF8Encoding(false);
        if (NativeGuiTestHost3170.ShouldHost(args))
            return NativeGuiTestHost3170.Run(() => Dispatch(args), () => failures++);
        return Dispatch(args);
    }

    private static int Dispatch(string[] args)
    {
        if (args.Length > 0 && args[0] == "--neon-ui3180")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Production neon shell, real playback ownership and native navigation 3.18.0", "NeonProduction3180GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--neon-catalog3180")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Production MIDI cards, native selection/scroll and real handler routing 3.18.0", "NeonCatalog3180GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--neon-overlay3180")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Approved neon overlay, physical input material and native ownership 3.18.0", "NeonOverlay3180RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--pause31710")
        {
            RunSuite("Position-preserving pause, physical cleanup and F3 migration 3.17.10", "PlaybackPause31710RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--pause-ui31710")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Main pause, session ownership and focused shortcut routing 3.17.10", "PlaybackPause31710GuiRegressionTests");
            RunSuite("Studio hotkey routing and cancellation", "StudioHotkeyRegressionTests");
            RunSuite("Background hotkey routing and cancellation", "StudioBackgroundHotkeyRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--manual31710")
        {
            RunSuite("Manual physical input, pause and cleanup 3.17.10", "ManualPiano31710RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--manual-ui31710")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Main and preview manual mode 3.17.10", "ManualPiano31710GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--overlay31710")
        {
            RunSuite("Manual overlay transport and display model 3.17.10", "PianoManualOverlay31710RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--overlay-ui31710")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Native manual overlay lifecycle and input transparency 3.17.10", "PianoManualOverlay31710GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--runtime-maintenance3176")
        {
            RunSuite("Installed runtime cleanup and preservation 3.17.6", "RecognitionRuntimeMaintenance3176RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--runtime-size3175")
        {
            RunSuite("Pinned Windows runtime extraction without build archives 3.17.5", "RecognitionRuntimeSize3175RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--queue-maintenance3175")
        {
            RunSuite("Download queue no-op writes and viewport anchors 3.17.5", "CatalogQueueMaintenance3175RegressionTests");
            RunSuite("Committed download queue and idle allocation 3.14", "CatalogQueue3140RegressionTests");
            RunSuite("Resilient catalog and persistent queue 3.9", "Catalog39RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--queue-ui3175")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Catalog queue selection, focus, scroll and counter stability 3.17.5", "Catalog39GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--playback-ui3175")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Preview, explicit apply and cancellation of keyboard arrangement 3.17.5", "KeyboardArrangement3175GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--recognition-storage3175")
        {
            RunSuite("Measured recognition storage and verified completed-cache cleanup 3.17.5", "RecognitionStorage3175RegressionTests");
            RunSuite("Recognition preparation waits safely for cache cleanup 3.17.5", "RecognitionPreparation3175RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--playback-fixes3175")
        {
            RunSuite("Playable preparation for overloaded scores 3.17.8", "KeyboardPreparation3178RegressionTests");
            RunSuite("Sparse Majestic sustain 3.17.8", "MajesticSustain3178RegressionTests");
            RunSuite("Tail-aware Majestic sustain 3.17.9", "MajesticSustain3179RegressionTests");
            RunSuite("Concrete playback cancellation causes 3.17.5", "PlaybackStopReason3175RegressionTests");
            RunSuite("Explicit keyboard arrangement without source loss 3.17.5", "KeyboardArrangement3175RegressionTests");
            RunSuite("Successful input transitions and observed holds 3.17.5", "KeyboardInputTrace3175RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--storage-core3174")
        {
            RunSuite("Application-owned storage, migration and worker paths 3.17.4", "LocalStorage3174RegressionTests");
            RunSuite("Local update staging and verified health bridge 3.17.4", "UpdateStorage3174RegressionTests");
            RunSuite("One complete local diagnostics export 3.17.4", "DiagnosticFullReport3174RegressionTests");
            RunSuite("Durable acoustic timing and completed result reuse 3.17.4", "GameAudioStore3174RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--diagnostics-ui3174")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Unified diagnostics, local data and acoustic results 3.17.4", "DiagnosticsHub3174GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--audio-model3173") return WindowsGameAudio3173Probe.Run(args);
        if (args.Length > 0 && args[0] == "--audio-capture-native3173") return GameAudioCapture3173RegressionTests.RunNativeSmokeCli(args);
        if (args.Length > 0 && args[0] == "--audio-core3173")
        {
            RunSuite("Acoustic note matching without game-acceptance claims 3.17.3", "GameAudioEvidence3173RegressionTests");
            RunSuite("WASAPI PCM timeline and bounded capture 3.17.3", "GameAudioCapture3173RegressionTests");
            RunSuite("Successful dispatch trace, lifecycle and recording identity 3.17.3", "GameAudioDispatch3173RegressionTests");
            RunSuite("Recognized MIDI execution-profile continuity 3.17.3", "RecognitionProfile3173RegressionTests");
            RunSuite("Concurrent recognition worker materialization 3.17.3", "GameAudioWorkerBundle3173RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--audio-ui3173")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Acoustic diagnostic controls and independent analysis 3.17.3", "GameAudioDiagnostics3173GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--recognition-windows3170") return WindowsRecognition3170Probe.Run(args);
        if (args.Length > 0 && args[0] == "--sources-ui3170")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Sources of notes and MIDI 3.17", "SheetSources3170GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--sources3170")
        {
            RunSuite("Sources catalog and format filtering 3.17", "SheetSources3170RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--song-ui3170")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Background song recognition interface 3.17", "SongRecognition3170GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--recognition3170")
        {
            RunSuite("Durable recognition queue, cancellation and component isolation 3.17", "SongRecognition3170RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length == 3 && args[0] == "--ui-suite3163") return UiPreview.RunIsolated3163(args[1], args[2]);
        if (args.Length > 0 && args[0] == "--cleanup3163")
        {
            RunSuite("Verified previous-version retention and rollback 3.16.3", "PreviousVersionCleanup3163RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--painting3163")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Stable owned-surface painting and layout 3.16.3", "StudioPainting3163GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--core3162")
        {
            RunSuite("Fixed tempo without cumulative sender stretching 3.16.2", "FixedTempo3162RegressionTests");
            RunSuite("Explicit consent for tempo changes 3.16.2", "KeyboardTempoConsent3162RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--tempo-ui3162")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Read-only game preparation and explicit tempo choice 3.16.2", "GamePreparation3162GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--receiver-sampling3161") return KeyboardReceiver3161Probe.Run(args);
        if (args.Length > 0 && args[0] == "--core3161")
        {
            RunSuite("Stable game delivery and sender pauses 3.16.1", "StableInput3161RegressionTests");
            RunSuite("Independent sampled and queued game receivers 3.16.1", "KeyboardReceiver3161RegressionTests");
            RunSuite("Production engine against independent game receivers 3.16.1", "KeyboardReceiver3161Probe", "RunRegression");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--game-ui3161")
        {
            NativeGuiTestHost3170.Initialize();
            RunSuite("Explicit stable input preparation and tempo display 3.16.1", "StableGameInput3161GuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--ui-performance3160") return UiPerformance3160Harness.Run(args);
        if (args.Length > 0 && args[0] == "--core3160")
        {
            RunSuite("Large document preparation 3.16", "DocumentPreparation3160RegressionTests");
            RunSuite("Compact playback preparation and indexed seeking 3.16", "PlaybackScale3160RegressionTests");
            RunSuite("Indexed piano-roll viewport queries 3.16", "PianoRollViewport3160RegressionTests");
            RunSuite("Incremental full-document notation editing 3.16", "NotationEdit3160RegressionTests");
            RunSuite("Stable preview clock text 3.16", "PreviewClock3160RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--playback-core3160")
        {
            RunSuite("Compact playback preparation and indexed seeking 3.16", "PlaybackScale3160RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--document-core3160")
        {
            RunSuite("Large document preparation 3.16", "DocumentPreparation3160RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--piano-roll3160")
        {
            RunSuite("Indexed piano-roll viewport queries 3.16", "PianoRollViewport3160RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--button-text3151")
        {
            if (args.Length == 2) return StudioButtonText3151Harness.Run(new[] { args[1] });
            if (args.Length == 3) return StudioButtonText3151Harness.Run(new[] { args[1], args[2] });
            Console.Error.WriteLine("Usage: --button-text3151 <new-output-directory> [--matrix-only|--app-only]");
            return 2;
        }
        if (args.Length > 0 && args[0] == "--scheduling3150")
        {
            RunSuite("Scoped background game scheduling 3.15", "PlaybackScheduling3150RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--automatic-latency3150")
        {
            RunSuite("Preferred automatic keyboard latency 3.15", "AutomaticLatency3150RegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--audio-quality3150") return AudioQuality3150Profiler.Run(args);
        if (args.Length > 0 && args[0] == "--visual3150") return StudioVisual3150Harness.Run(args);
        if (args.Length > 0 && args[0] == "--offline-smoke3150")
        {
            if (args.Length == 2) return StudioOfflineSmoke3150.Run(new[] { args[1] });
            Console.Error.WriteLine("Usage: --offline-smoke3150 <new-output-directory>");
            return 2;
        }
        if (args.Length > 0 && args[0] == "--notation-clipboard")
        {
            RunSuite("Notation clipboard command routing", "NotationClipboardGuiRegressionTests");
            Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures.");
            return failures == 0 ? 0 : 1;
        }
        if (args.Length > 0 && args[0] == "--studio-playback-layout3124") return StudioPlaybackLayout3124GuiRegressionTests.Run(args);
        if (args.Length > 0 && args[0] == "--studio-convenience3130") return VisibleLayout3122GuiRegressionTests.RunStudioConvenience3130(args);
        if (args.Length > 0 && args[0] == "--usability3140") return VisibleLayout3122GuiRegressionTests.RunUsability3140(args);
        if (args.Length > 0 && args[0] == "--midi-track-picker3123") return MidiTrackPicker3123GuiRegressionTests.Run(args);
        if (args.Length > 0 && args[0] == "--layout-visible3122") return VisibleLayout3122GuiRegressionTests.Run(args);
        if (args.Length > 0 && args[0] == "--catalog-startup3121") return CatalogStartup3121GuiRegressionTests.Run(args);
        if (args.Length > 0 && args[0] == "--windows-audio-calibration") return WindowsAudioCalibrationHarness.Run(args);
        if (args.Length == 2 && (args[0] == "--design-preview39" || args[0] == "--design-preview310" || args[0] == "--design-preview311")) return Design39GuiRegressionTests.RunPreview(args[1]);
        if (args.Length == 2 && args[0] == "--settings-preview311") return Settings311GuiRegressionTests.RunPreview(args[1]);
        if (args.Length == 2 && args[0] == "--playlist-view311") return PlaylistView311GuiRegressionTests.RunPreview(args[1]);
        if (args.Length > 0 && args[0] == "--verify-update-package") return UpdatePackageVerifier.Run(args);
        if (args.Length > 0 && args[0] == "--export-catalog-snapshot-script") return CatalogMetadataAudit.ExportScript(args);
        if (args.Length > 0 && args[0] == "--catalog-metadata-audit") return CatalogMetadataAudit.RunMetadata(args);
        if (args.Length > 0 && args[0] == "--catalog-live-snapshot-audit") return CatalogMetadataAudit.RunLiveSnapshot(args);
        if (args.Length > 0 && args[0] == "--catalog-browser-snapshot-audit") return CatalogMetadataAudit.RunSnapshots(args);
        if (args.Length == 2 && args[0] == "--ui-preview") return UiPreview.Run(args[1]);
        if (args.Length == 2 && args[0] == "--ui-scale-preview") return UiScalePreview.Run(args[1]);
        if (args.Length == 1 && args[0] == "--ui-live") return UiPreview.RunLive();
        if (args.Length > 0 && args[0] == "--midi-corpus") return MidiCorpusRunner.Run(args);
        if (args.Length > 0 && args[0] == "--keyboard-corpus") return KeyboardCorpusRunner.Run(args);
        if (args.Length > 0 && args[0] == "--midi-playback-scale") return MidiPlaybackScaleProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--keyboard-recovery-stress") return KeyboardRecoveryStress.Run(args);
        if (args.Length > 0 && args[0] == "--playback-wallclock") return PlaybackWallClockProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--playback-scale3160") return PlaybackScale3160Profiler.Run(args);
        if (args.Length > 0 && args[0] == "--document-preparation3160") return DocumentPreparation3160Profiler.Run(args);
        if (args.Length > 0 && args[0] == "--dense-composition3141") return DenseComposition3141Profiler.Run(args);
        if (args.Length > 0 && args[0] == "--large-midi-load") return LargeMidiLoadProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--large-midi-gui") return LargeMidiGuiProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--studio-playback-ui") return StudioPlaybackUiProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--studio-document-actions") return StudioDocumentActionsProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--studio-interaction") return StudioInteractionProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--studio-manual-edit-attribution") return StudioManualEditAttributionProfiler.Run(args);
        if (args.Length > 0 && args[0] == "--preview-audio") return PreviewAudioProfiler.Run(args);
        if (args.Length == 2 && args[0] == "--catalog-live") return CatalogRegressionTests.RunLive(args[1]);
        Console.WriteLine("Pianino Studio " + typeof(Tower_Unite_Instrument_Autoplayer.Core.Autoplayer).Assembly.GetName().Version
            + " keyboard and preview regression suite");
        Console.WriteLine("Runtime: " + Environment.Version + "; OS: " + Environment.OSVersion);
        Console.WriteLine("Playback tests use recording keyboard/MIDI sinks. No key injection, MIDI devices or live web requests.");
        Stopwatch timer = Stopwatch.StartNew();
        RunSuite("Playable preparation for overloaded scores 3.17.8", "KeyboardPreparation3178RegressionTests");
            RunSuite("Sparse Majestic sustain 3.17.8", "MajesticSustain3178RegressionTests");
            RunSuite("Tail-aware Majestic sustain 3.17.9", "MajesticSustain3179RegressionTests");
        RunSuite("Playlist no-op persistence and recovery 3.17.7", "PlaylistMaintenance3177RegressionTests");
        RunSuite("Recognition cancellation racing with worker claim 3.17.7", "RecognitionCancellation3177RegressionTests");
        RunSuite("Core", "CoreRegressionTests");
        RunSuite("Fixed tempo without cumulative sender stretching 3.16.2", "FixedTempo3162RegressionTests");
        RunSuite("Explicit consent for tempo changes 3.16.2", "KeyboardTempoConsent3162RegressionTests");
        RunSuite("Large document preparation 3.16", "DocumentPreparation3160RegressionTests");
        RunSuite("Compact playback preparation and indexed seeking 3.16", "PlaybackScale3160RegressionTests");
        RunSuite("Quick actions and consistent task search 3.14", "QuickActions3140RegressionTests");
        RunSuite("Live queue and atomic batch play-next 3.14", "StudioLibrary3140RegressionTests");
        RunSuite("Committed download queue and idle allocation 3.14", "CatalogQueue3140RegressionTests");
        RunSuite("Download queue no-op writes and viewport anchors 3.17.5", "CatalogQueueMaintenance3175RegressionTests");
        RunSuite("Stable piano highlights without idle allocation 3.14", "PreviewKeyboard3140RegressionTests");
        RunSuite("Measured stable preview timeline geometry 3.14", "PreviewTimelineGeometry3140RegressionTests");
        RunSuite("Stable preview clock text 3.16", "PreviewClock3160RegressionTests");
        RunSuite("Indexed piano-roll viewport queries 3.16", "PianoRollViewport3160RegressionTests");
        RunSuite("Readable release notes and Windows line endings 3.14", "ReleaseNotes3140RegressionTests");
        RunSuite("Modern UI contrast and responsive geometry", "StudioVisualGeometry312RegressionTests");
        RunSuite("Vector UI icons and embedded application icon 3.15", "StudioIcon3150RegressionTests");
        RunSuite("Bounded action and player layout", "StudioFlowGeometry3122RegressionTests");
        RunSuite("Metadata and collections 3.9", "MetadataCollections39RegressionTests");
        RunSuite("Catalog and library stability 3.10", "CatalogLibrary310RegressionTests");
        RunSuite("Library queries, import repair and adaptation summary 3.11", "LibraryWorkflow311RegressionTests");
        RunSuite("Audio, profiles and diagnostics 3.9", "AudioDiagnostics39RegressionTests");
        RunSuite("Studio version history 3.9", "StudioHistory39RegressionTests");
        RunSuite("Resilient catalog and persistent queue 3.9", "Catalog39RegressionTests");
        RunSuite("Execution profiles, calibration and diagnostics", "ExecutionDiagnosticsRegressionTests");
        RunSuite("MIDI music workspace and fragments", "MusicWorkspaceRegressionTests");
        RunSuite("Collection and persistent catalog", "CollectionCatalog38RegressionTests");
        RunSuite("Complete package updates and rollback", "UpdateRegressionTests");
        RunSuite("Verified previous-version retention and rollback 3.16.3", "PreviousVersionCleanup3163RegressionTests");
        RunSuite("Signed automatic updates and startup recovery", "AutomaticUpdateRegressionTests");
        RunSuite("Drive updates, channel migration and background wake", "AutomaticUpdates311RegressionTests");
        RunSuite("Self-contained update channel and recovery", "AutomaticUpdates313RegressionTests");
        RunSuite("Chord parsing ownership and source positions", "ChordParsingRegressionTests");
        RunSuite("Atomic MIDI tempo and bounded document summaries", "StudioDocumentStateRegressionTests");
        RunSuite("Persistent playlist and playback order", "PlaylistRegressionTests");
        RunSuite("Responsive committed playlist snapshots", "PlaylistResponsivenessRegressionTests");
        RunSuite("Recoverable Studio draft persistence", "DraftHistoryRegressionTests");
        RunSuite("User settings migration and portable profiles", "UserSettingsMigrationRegressionTests");
        RunSuite("Explicit-profile settings isolation", "IsolatedProfileSettingsRegressionTests");
        RunSuite("Portable fatal error logs", "FatalErrorLogRegressionTests");
        RunSuite("Support ZIP preview and retention", "SupportBundleRegressionTests");
        RunSuite("Error identifiers and retained last-error details", "ErrorJournalRegressionTests");
        RunSuite("Restoring windows after monitor changes", "WorkspacePlacement310RegressionTests");
        RunSuite("Portable storage and selective cache cleanup", "WorkspaceStorageRegressionTests");
        RunSuite("Application-local cache storage and protected cleanup", "CacheStorage311RegressionTests");
        RunSuite("Bounded browser caches and preserved site data", "BrowserCache311RegressionTests");
        RunSuite("Browser profile migration without losing sign-ins", "BrowserProfileMigration311RegressionTests");
        RunSuite("Strict Windows resource assembly binding", "ResourceBindingRegressionTests");
        RunSuite("Independent keyboard hook thread and routing", "KeyboardHookThreadRegressionTests");
        RunSuite("Delayed keyboard hooks and session-owned Stop", "StudioShortcutRecovery3123RegressionTests");
        RunSuite("Stable Studio playback layout invalidation", "StudioLayoutInvalidation3124RegressionTests");
        RunSuite("Studio save state and actionable readiness 3.13", "StudioState3130RegressionTests");
        RunSuite("Committed queue, precise removal undo and continue-work choices 3.13", "StudioFlow3130RegressionTests");
        RunSuite("Remembered game identity and fixed local preview geometry 3.13", "StudioConvenience3130RegressionTests");
        RunSuite("Recent catalog searches and filters 3.13", "CatalogConvenience3130RegressionTests");
        RunSuite("Actionable user-facing errors 3.13", "UserFacingIssue3130RegressionTests");
        RunSuite("Notation presentation mapping", "NotationPresentationRegressionTests");
        RunSuite("Bounded native notation pages", "NotationPageRegressionTests");
        RunSuite("Incremental full-document notation editing 3.16", "NotationEdit3160RegressionTests");
        RunSuite("Plain-text clipboard formats and safe paste", "NotationClipboardRegressionTests");
        RunSuite("Bounded playback UI notifications", "PlaybackUiDispatchRegressionTests");
        RunSuite("Imports", "ImportRegressionTests");
        RunSuite("Native MIDI imports", "NativeMidiImportRegressionTests");
        RunSuite("Original MIDI archive and content-aware parse cache", "OriginalMidiArchiveRegressionTests");
        RunSuite("MIDI keyboard adaptation", "KeyboardMidiAdaptationRegressionTests");
        RunSuite("Playback timing and output", "PlaybackTimingRegressionTests");
        RunSuite("Position-preserving pause and physical cleanup 3.17.10", "PlaybackPause31710RegressionTests");
        RunSuite("Manual physical input 3.17.10", "ManualPiano31710RegressionTests");
        RunSuite("Manual overlay display model 3.17.10", "PianoManualOverlay31710RegressionTests");
        RunSuite("Stable game delivery and sender pauses 3.16.1", "StableInput3161RegressionTests");
        RunSuite("Independent sampled and queued game receivers 3.16.1", "KeyboardReceiver3161RegressionTests");
        RunSuite("Production engine against independent game receivers 3.16.1", "KeyboardReceiver3161Probe", "RunRegression");
        RunSuite("Dedicated playback worker clock", "PlaybackWorkerClockRegressionTests");
        RunSuite("Transparent piano mix and accurate sample interpolation 3.15", "AudioQuality3150RegressionTests");
        RunSuite("Scoped background game scheduling 3.15", "PlaybackScheduling3150RegressionTests");
        RunSuite("Fractional deadlines and optional voice observers 3.14.1", "PrecisePlayback3141RegressionTests");
        RunSuite("Precise waits and bounded recovery 3.14.1", "PreciseRecovery3141RegressionTests");
        RunSuite("Bounded keyboard recovery", "KeyboardRecoveryRegressionTests");
        RunSuite("Preserving original tempo", "PreserveTempoRegressionTests");
        RunSuite("Preferred automatic keyboard latency 3.15", "AutomaticLatency3150RegressionTests");
        RunSuite("Native Windows keyboard input", "NativeKeyboardInputRegressionTests");
        RunSuite("Native MIDI documents", "Document32RegressionTests");
        RunSuite("Virtual Piano catalog", "CatalogRegressionTests");
        RunSuite("Online Sequencer and browser policy", "OnlineSequencerRegressionTests");
        RunSuite("Online catalog metadata", "OnlineSequencerMetadataRegressionTests");
        RunSuite("Catalog paging and hydrated page integrity", "OnlineCatalogReliabilityRegressionTests");
        RunSuite("Visited catalog page cache", "OnlineCatalogCacheRegressionTests");
        RunSuite("Reusable browser catalog session", "BrowserSessionRegressionTests");
        RunSuite("Browser HTTP responses and navigation fallback", "BrowserHttpResponse314RegressionTests");
        RunSuite("Automatic catalog requests and browser downloads", "CatalogAutomationRegressionTests");
        RunSuite("Queued explicit catalog search", "CatalogSearch3123RegressionTests");
        RunSuite("Local PCM preview and audio device lifecycle", "PreviewAudioRegressionTests");
        RunSuite("Recorded piano bank, velocity layers and exact seeking", "SampledPiano315RegressionTests");
        RunSuite("Pause, resume and seek without losing queued audio", "PreviewTransport315RegressionTests");
        RunSuite("Selectable preview outputs and profile-owned audio preferences", "PreviewAudioEndpoints311RegressionTests");
        Console.WriteLine("RESULT: " + checks + " checks, " + failures + " failures in " + timer.Elapsed.TotalSeconds.ToString("F2") + " s.");
        return failures == 0 ? 0 : 1;
    }

    private static void RunSuite(string label, string typeName, string methodName = "Run")
    {
        Console.WriteLine("\n[" + label + "]");
        try
        {
            Type test = Assembly.GetExecutingAssembly().GetType(typeName, true);
            var method = test.GetMethod(methodName, BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static);
            if (method == null) throw new MissingMethodException(typeName, methodName);
            method.Invoke(null, new object[] { (Action<bool, string>)Check });
        }
        catch (Exception error)
        {
            if (error is TargetInvocationException && error.InnerException != null) error = error.InnerException;
            failures++;
            Console.WriteLine("FAIL suite exception: " + error);
        }
    }

    private static void Check(bool condition, string description)
    {
        checks++;
        if (!condition) failures++;
        Console.WriteLine((condition ? "PASS " : "FAIL ") + description);
    }
}
