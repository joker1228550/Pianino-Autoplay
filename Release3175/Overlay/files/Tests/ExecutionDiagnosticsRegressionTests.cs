using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;
using WindowsInput.Native;

public static class ExecutionDiagnosticsRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        var root = Path.Combine(Path.GetTempPath(), "pianino-profiles-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(root);
        try
        {
            check(KeyboardExecutionProfile.CopyValidated(null) == null, "legacy documents retain the existing default timing behavior without an invented measured profile");
            var profile = new KeyboardExecutionProfile { Name = "Test game", MinimumHoldMs = 17, MinimumKeyGapMs = 9, MinimumModifierLeadMs = 3, MaximumChordKeys = 2, MinimumBurstGapMs = 6 };
            profile.GameConfirmedUtc = DateTime.UtcNow.ToString("O"); profile.GameConfirmedFingerprint = profile.ThresholdFingerprint();
            check(profile.HasGameConfirmation, "game acknowledgement belongs to the exact tested threshold fingerprint");
            var changed = KeyboardExecutionProfile.CopyValidated(profile); changed.MinimumHoldMs++;
            check(!changed.HasGameConfirmation && profile.MinimumHoldMs == 17, "changing a timing invalidates game confirmation and cannot mutate the saved profile");
            changed = KeyboardExecutionProfile.CopyValidated(profile); changed.Layout = "other layout";
            check(!changed.HasGameConfirmation, "changing the keyboard layout invalidates a former game acknowledgement");
            foreach (var change in new Action<KeyboardExecutionProfile>[] { p => p.MinimumHoldMs = 0, p => p.MinimumKeyGapMs = 0, p => p.MinimumModifierLeadMs = -1,
                p => p.MaximumChordKeys = 129, p => p.MinimumBurstGapMs = 101, p => p.MeasuredTimerP99Ms = double.NaN, p => p.MeasuredTimerP99Ms = 4, p => p.Name = " " })
            {
                var invalid = KeyboardExecutionProfile.CopyValidated(profile); change(invalid);
                bool rejected = false; try { KeyboardExecutionProfile.CopyValidated(invalid); } catch (InvalidDataException) { rejected = true; }
                check(rejected, "malformed profile thresholds and measurement data cannot enter playback");
            }
            var store = new KeyboardProfileStore(Path.Combine(root, "profiles.json"));
            var collection = new KeyboardProfileCollection { SelectedId = profile.Id, Profiles = new List<KeyboardExecutionProfile> { profile } };
            store.Save(collection); var restored = store.Load();
            check(restored.SelectedId == profile.Id && restored.Profiles[0].HasGameConfirmation && restored.Profiles[0].MinimumKeyGapMs == 9,
                "named profiles and confirmed evidence survive atomic persistence");
            restored.Profiles[0].MinimumHoldMs = 19; store.Save(restored);
            check(File.Exists(Path.Combine(root, "profiles.json.bak")) && store.Load().Profiles[0].MinimumHoldMs == 19, "updating a profile preserves the preceding profile file as a backup");
            string before = File.ReadAllText(Path.Combine(root, "profiles.json")); collection.Profiles.Add(profile);
            bool duplicate = false; try { store.Save(collection); } catch (InvalidDataException) { duplicate = true; }
            check(duplicate && before == File.ReadAllText(Path.Combine(root, "profiles.json")), "invalid duplicate profile IDs leave the committed collection untouched");

            var document = new SongDocument { Notes = "aAaA[adg]", NormalDelayMs = 160, ExecutionProfile = profile };
            SongDocumentCodec.SaveAtomic(Path.Combine(root, "song.autoplay"), document);
            var loaded = SongDocumentCodec.Load(Path.Combine(root, "song.autoplay"));
            check(loaded.ExecutionProfile != null && loaded.ExecutionProfile.HasGameConfirmation && loaded.ExecutionProfile.MinimumHoldMs == 17,
                "each song persists its own complete execution profile through the real document codec");
            var prepared = SongDocumentCodec.Prepare(document);
            var plan = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(prepared, false), prepared.Document, true);
            check(plan.Analysis.HoldMs >= 17 && plan.Analysis.KeyGapMs >= 9 && plan.Analysis.ModifierLeadMs >= 3
                && plan.Analysis.MaxNotesPerBurst <= 2 && plan.Analysis.BurstGapMs >= 6, "automatic scheduling honors all calibrated game minimums and chord capacity");
            check(plan.Analysis.AutomaticTempoScale == 1 && document.NormalDelayMs == 160, "profile adaptation does not silently lower the source tempo");
            var manual = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(prepared, false), prepared.Document, false);
            check(manual.Analysis.HoldMs >= 17 && manual.Analysis.KeyGapMs >= 9 && manual.Analysis.ModifierLeadMs >= 3, "manual timing also respects an attached game profile");
            profile.MeasuredTimerP99Ms = profile.MeasuredTimerMaxMs = 120;
            document.ExecutionProfile = profile; prepared = SongDocumentCodec.Prepare(document);
            var overloaded = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(prepared, false), prepared.Document, true);
            check(overloaded.Analysis.TimerJitterBudgetMs == 120 && overloaded.Analysis.IsOverloaded,
                "a measured timer stall is not clamped into a falsely feasible 20ms model");
            profile.MeasuredTimerP99Ms = profile.MeasuredTimerMaxMs = 2;
            var trial = KeyboardCalibration.CreateGameTrial(profile);
            check(trial.TimedNotes.Count == 60 && trial.ExecutionProfile.ThresholdFingerprint() == profile.ThresholdFingerprint()
                && trial.NormalDelayMs == trial.TimingReferenceNormalMs && trial.MidiEvents.Count == 0,
                "game calibration creates a bounded 60-attack keyboard trial in fixed tempo without opening a MIDI port");
            using (var canceled = new CancellationTokenSource())
            {
                canceled.Cancel(); bool stopped = false;
                try { KeyboardCalibration.MeasureAsync(canceled.Token).GetAwaiter().GetResult(); } catch (OperationCanceledException) { stopped = true; }
                check(stopped, "timer calibration cancellation exits without reporting a fabricated measurement");
            }
            var ring = new DiagnosticRing(3);
            for (int i = 0; i < 5; i++) ring.Add(new DiagnosticUiSample { ElapsedMs = i, GapMs = i + 1 });
            var snapshot = ring.Snapshot(); snapshot[0].GapMs = 999;
            check(ring.Snapshot().Select(p => p.ElapsedMs).SequenceEqual(new double[] { 2, 3, 4 }) && ring.Snapshot()[0].GapMs == 3,
                "diagnostic ring remains bounded, chronological and independent of exported snapshots");
            ring.Clear(); check(ring.Snapshot().Count == 0, "starting a new problem trace clears prior samples");
            string reportPath = PlaybackDiagnosticFiles.Save(new { Status = "test", Events = 60 }, root, root);
            check(File.Exists(reportPath) && Path.GetDirectoryName(reportPath) == Path.Combine(root, "UserData", "logs"), "diagnostic reports are atomically stored beside the application");
            string invalidApp = Path.Combine(root, "not-a-folder"); File.WriteAllText(invalidApp, "x");
            bool localFailure = false;
            try { PlaybackDiagnosticFiles.Save(new { Status = "test" }, invalidApp, root); }
            catch (IOException) { localFailure = true; }
            check(localFailure && !Directory.Exists(Path.Combine(root, "PianinoAutoplay"))
                && File.ReadAllText(invalidApp) == "x", "unwritable application data fails visibly without an AppData fallback");
            CheckFacadeCacheAndCounters(check);
            CheckAnalysisCommitAndReuse(check);
        }
        finally { Directory.Delete(root, true); }
    }

    private static void CheckFacadeCacheAndCounters(Action<bool, string> check)
    {
        SongDocument previous = Autoplayer.CaptureDocument(); var sink = Autoplayer.KeyboardSink; var focus = Autoplayer.FocusValidator;
        bool automatic = Autoplayer.AutoTuneKeyboard, loop = Autoplayer.Loop; var mode = Autoplayer.KeyboardMode;
        var recorder = new Recorder();
        try
        {
            Autoplayer.KeyboardSink = recorder; Autoplayer.FocusValidator = () => true; Autoplayer.Loop = false;
            Autoplayer.AutoTuneKeyboard = true; Autoplayer.KeyboardMode = KeyboardPlaybackMode.PreserveTempo;
            Autoplayer.RestoreDocument(new SongDocument { Notes = "a", NormalDelayMs = 45 });
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult(); var first = Autoplayer.LastPlaybackReport;
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult(); var warm = Autoplayer.LastPlaybackReport;
            check(first != null && !first.UsedPreparedCache && warm.UsedPreparedCache && warm.CompletedPasses == 1 && warm.SentAttacks == 1,
                "second unchanged playback reuses validated preparation and reports actual completed attacks");
            check(recorder.Held.Count == 0 && warm.Evidence.Contains("не измерены"), "diagnostics distinguish completed software output from unobserved game sound");
            Autoplayer.DelayAtNormalSpeed = 50; Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
            check(!Autoplayer.LastPlaybackReport.UsedPreparedCache, "changing a tempo invalidates the reusable playback preparation");
            Autoplayer.SetExecutionProfile(new KeyboardExecutionProfile { MinimumHoldMs = 15 });
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
            check(!Autoplayer.LastPlaybackReport.UsedPreparedCache && Autoplayer.LastPlaybackReport.Timing.HoldMs >= 15,
                "changing the execution profile invalidates cached plans and applies its minimum");
            var copy = Autoplayer.CaptureDocument(); copy.ExecutionProfile.MinimumHoldMs = 200;
            check(Autoplayer.CaptureExecutionProfile().MinimumHoldMs == 15, "captured song profile cannot mutate active settings by aliasing");
            Autoplayer.RestoreDocument(new SongDocument { Notes = "[adg]", NormalDelayMs = 100 });
            var fail = new FailingRecorder(); Autoplayer.KeyboardSink = fail;
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
            var failed = Autoplayer.LastPlaybackReport;
            check(failed.Status == "error" && failed.SentAttacks == 2 && failed.Evidence.Contains("частично") && fail.Held.Count == 0,
                "partial fallback output reports only completed attacks, marks uncertainty, and releases all owned keys");
        }
        finally
        {
            Autoplayer.StopPlaybackAsync().GetAwaiter().GetResult(); Autoplayer.KeyboardSink = sink; Autoplayer.FocusValidator = focus;
            Autoplayer.RestoreDocument(previous); Autoplayer.AutoTuneKeyboard = automatic; Autoplayer.Loop = loop; Autoplayer.KeyboardMode = mode;
        }
    }
    private static void CheckAnalysisCommitAndReuse(Action<bool, string> check)
    {
        SongDocument previous = Autoplayer.CaptureDocument(); var sink = Autoplayer.KeyboardSink; var focus = Autoplayer.FocusValidator;
        bool automatic = Autoplayer.AutoTuneKeyboard, loop = Autoplayer.Loop; var mode = Autoplayer.KeyboardMode;
        var recorder = new Recorder();
        try
        {
            Autoplayer.KeyboardSink = recorder; Autoplayer.FocusValidator = () => true; Autoplayer.Loop = false;
            Autoplayer.KeyboardMode = KeyboardPlaybackMode.PreserveTempo; Autoplayer.AutoTuneKeyboard = false;
            Autoplayer.RestoreDocument(new SongDocument { Notes = "a", NormalDelayMs = 20, SingleKeyHoldMs = 400 });
            Autoplayer.AnalyzeKeyboardTimingAsync().GetAwaiter().GetResult();
            var formerPrepared = Cached<PreparedSongDocument>("cachedPlaybackDocument");
            var formerPlan = Cached<KeyboardPlaybackPlan>("cachedPlaybackPlan");
            long revision = Autoplayer.CurrentDocumentRevision;
            var analysis = Autoplayer.ApplyAutomaticKeyboardTimingAsync().GetAwaiter().GetResult();
            var prepared = Cached<PreparedSongDocument>("cachedPlaybackDocument");
            var plan = Cached<KeyboardPlaybackPlan>("cachedPlaybackPlan");
            check(Autoplayer.AutoTuneKeyboard && Autoplayer.CurrentDocumentRevision == revision + 1
                && !ReferenceEquals(formerPlan, plan) && !ReferenceEquals(formerPrepared, prepared),
                "automatic application commits one revision and replaces a cached manual plan with an independently prepared automatic plan");
            check(formerPrepared.Document.SingleKeyHoldMs == 400 && formerPlan.Timeline.Voices[0].Event.DurationMs == 400,
                "automatic application never mutates a previously shared prepared document or manual timeline");
            check(prepared.Document.SingleKeyHoldMs == Autoplayer.SingleKeyHoldMs && Autoplayer.SingleKeyHoldMs == analysis.HoldMs
                && plan.Timeline.Voices[0].Event.DurationMs == analysis.HoldMs && plan.Timeline.DurationMs < 100,
                "cached manual-notation voice duration and song duration use the newly committed hold instead of the former 400ms hold");
            check(ReferenceEquals(analysis, Autoplayer.AnalyzeKeyboardTimingAsync().GetAwaiter().GetResult())
                && ReferenceEquals(prepared, Cached<PreparedSongDocument>("cachedPlaybackDocument")),
                "unchanged analysis reuses the completed automatic plan and prepared document");
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult(); var first = Autoplayer.LastPlaybackReport;
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult(); var second = Autoplayer.LastPlaybackReport;
            check(first.UsedPreparedCache && second.UsedPreparedCache && first.CompletedPasses == 1 && second.CompletedPasses == 1
                && first.SentAttacks == 1 && second.SentAttacks == 1 && recorder.Held.Count == 0,
                "both first and second playback after automatic analysis reuse the plan and finish the complete one-note document");

            Autoplayer.DelayAtNormalSpeed = 40;
            check(Cached<KeyboardPlaybackPlan>("cachedPlaybackPlan") == null && Autoplayer.LastTimingAnalysis == null,
                "tempo changes discard both preflight cache and its displayed analysis");
            Autoplayer.ApplyAutomaticKeyboardTimingAsync().GetAwaiter().GetResult();
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
            check(Autoplayer.LastPlaybackReport.UsedPreparedCache && Autoplayer.LastPlaybackReport.DurationMs >= 40,
                "analysis after a tempo change warms only the newly timed document");
            Autoplayer.SetExecutionProfile(new KeyboardExecutionProfile { Name = "Analysis test", MinimumHoldMs = 33 });
            check(Cached<KeyboardPlaybackPlan>("cachedPlaybackPlan") == null, "profile change invalidates an analysis-warmed plan");
            Autoplayer.ApplyAutomaticKeyboardTimingAsync().GetAwaiter().GetResult();
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
            check(Autoplayer.LastPlaybackReport.UsedPreparedCache && Autoplayer.LastPlaybackReport.Timing.HoldMs >= 33,
                "the first playback after profile preflight reuses the plan with the new profile minimum");
            Autoplayer.ReplaceSongFromString("asd");
            check(Cached<KeyboardPlaybackPlan>("cachedPlaybackPlan") == null && Autoplayer.LastTimingAnalysis == null,
                "manual notation replacement invalidates a former one-note analysis");
            Autoplayer.ApplyAutomaticKeyboardTimingAsync().GetAwaiter().GetResult();
            Autoplayer.StartPlaybackAsync().GetAwaiter().GetResult();
            check(Autoplayer.LastPlaybackReport.UsedPreparedCache && Autoplayer.LastPlaybackReport.SentAttacks == 3
                && Autoplayer.LastPlaybackReport.CompletedPasses == 1 && recorder.Held.Count == 0,
                "manual editing then preflight plays all three new notes using only the new cached document");

            Autoplayer.AutoTuneKeyboard = false;
            Autoplayer.RestoreDocument(new SongDocument { Notes = "a", NormalDelayMs = 40, SingleKeyHoldMs = 250 });
            revision = Autoplayer.CurrentDocumentRevision; var oldAnalysis = Autoplayer.LastTimingAnalysis;
            using (var canceled = new CancellationTokenSource())
            {
                canceled.Cancel(); bool stopped = false;
                try { Autoplayer.ApplyAutomaticKeyboardTimingAsync(canceled.Token).GetAwaiter().GetResult(); }
                catch (OperationCanceledException) { stopped = true; }
                check(stopped && !Autoplayer.AutoTuneKeyboard && Autoplayer.CurrentDocumentRevision == revision
                    && Autoplayer.SingleKeyHoldMs == 250 && ReferenceEquals(oldAnalysis, Autoplayer.LastTimingAnalysis),
                    "pre-canceled automatic analysis leaves mode, revision, manual timing and existing analysis untouched");
            }
            Autoplayer.SetExecutionProfile(new KeyboardExecutionProfile { MeasuredTimerP99Ms = 120, MeasuredTimerMaxMs = 120 });
            Autoplayer.ReplaceSongFromString("aAaA"); Autoplayer.DelayAtNormalSpeed = 10; revision = Autoplayer.CurrentDocumentRevision;
            bool overloaded = false;
            try { Autoplayer.ApplyAutomaticKeyboardTimingAsync().GetAwaiter().GetResult(); }
            catch (AutoplayerException) { overloaded = true; }
            check(overloaded && !Autoplayer.AutoTuneKeyboard && Autoplayer.CurrentDocumentRevision == revision
                && Autoplayer.SingleKeyHoldMs == 250 && Autoplayer.LastTimingAnalysis == null,
                "an infeasible automatic preflight does not silently enable automatic mode or publish settings/cache");

            Autoplayer.RestoreDocument(new SongDocument { Notes = "a", NormalDelayMs = 45, SingleKeyHoldMs = 250 });
            object gate = Cached<object>("Gate"); Task<KeyboardTimingAnalysis> stale;
            lock (gate)
            {
                stale = Autoplayer.ApplyAutomaticKeyboardTimingAsync();
                // Same thread can reenter Gate; the worker cannot commit until
                // this replacement has changed the captured revision.
                Autoplayer.ReplaceSongFromString("sd"); revision = Autoplayer.CurrentDocumentRevision;
            }
            bool rejected = false;
            try { stale.GetAwaiter().GetResult(); } catch (OperationCanceledException) { rejected = true; }
            check(rejected && Autoplayer.CurrentDocumentRevision == revision && Autoplayer.CurrentNotation == "sd"
                && !Autoplayer.AutoTuneKeyboard && Autoplayer.SingleKeyHoldMs == 250
                && Autoplayer.LastTimingAnalysis == null && Cached<KeyboardPlaybackPlan>("cachedPlaybackPlan") == null,
                "stale analysis cannot publish settings or cache after another document revision wins the commit lock");
        }
        finally
        {
            Autoplayer.StopPlaybackAsync().GetAwaiter().GetResult(); Autoplayer.KeyboardSink = sink; Autoplayer.FocusValidator = focus;
            Autoplayer.RestoreDocument(previous); Autoplayer.AutoTuneKeyboard = automatic; Autoplayer.Loop = loop; Autoplayer.KeyboardMode = mode;
        }
    }

    private static T Cached<T>(string name)
    { return (T)typeof(Autoplayer).GetField(name, BindingFlags.Static | BindingFlags.NonPublic).GetValue(null); }

    private class Recorder : IKeyboardSink
    {
        internal readonly HashSet<VirtualKeyCode> Held = new HashSet<VirtualKeyCode>();
        public virtual void KeyDown(VirtualKeyCode key) { Held.Add(key); }
        public void KeyUp(VirtualKeyCode key) { Held.Remove(key); }
    }
    private sealed class FailingRecorder : Recorder
    {
        int down;
        public override void KeyDown(VirtualKeyCode key) { if (++down == 3) throw new IOException("Injected third-key dispatch failure"); base.KeyDown(key); }
    }
}
