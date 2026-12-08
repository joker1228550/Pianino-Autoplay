using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>Executes one immutable timeline. The application facade uses only keyboard output.</summary>
    internal sealed partial class PlaybackEngine
    {
        internal const double MaximumNativeLatenessMs = 250;
        // A transient pause is not a tempo change. Only a bounded queue which can
        // return to the existing absolute schedule may cross the normal 100 ms
        // budget. None of these limits alters a planned note or pulse dimension.
        internal const double MaximumTransientKeyLatenessMs = 250;
        internal const double MaximumKeyboardRecoveryWindowMs = 2000;
        internal const int KeyboardRecoveryLookaheadLimit = 8192;
        // An explicit stable-input mode pauses its musical transport after an
        // unexpected sender delay. This is software scheduling evidence, not a
        // measurement of the game's frame rate, network latency or acceptance.
        internal const double StableInputPauseThresholdMs = 8;
        private const double RecoveryCatchupToleranceMs = 4;
        private const double RecoveryCatchupSpanMs = 40;
        private const double RecoveryDeadlineMarginMs = 100;
        private const double RecoveryQuietPeriodMs = 1000;
        private readonly PreparedSongDocument prepared;
        private readonly PlaybackTimeline timeline;
        private readonly KeyboardPlaybackPlan keyboardPlan;
        private readonly IKeyboardSink keyboard;
        private readonly IMidiSink midi;
        private readonly int midiDeviceId;
        private readonly bool sendExternal;
        private readonly PlaybackOutputRoute outputRoute;
        private readonly bool observeNativeMidi;
        private readonly Func<bool> focusValidator;
        private readonly CancellationToken cancellation;
        private readonly Action<int> notePlaying;
        private readonly Action<TimedNoteEvent> timedStarted, timedEnded;
        private readonly Action<TimedMidiEvent> midiPlaying;
        private readonly HashSet<VirtualKeyCode> pressedKeys = new HashSet<VirtualKeyCode>();
        private readonly Dictionary<VirtualKeyCode, double> actualDownTimes = new Dictionary<VirtualKeyCode, double>();
        private readonly Dictionary<VirtualKeyCode, double> actualUpTimes = new Dictionary<VirtualKeyCode, double>();
        private readonly Dictionary<int, PlaybackVoice> soundingPitches = new Dictionary<int, PlaybackVoice>();
        private readonly IPlaybackClock clock;
        private readonly IPrecisePlaybackClock preciseClock;
        private readonly bool ownsClock;
        private readonly bool[] logicalKeys = new bool[256];
        private bool midiOpened, midiCleanupRequired;
        private double modifierChangedAt = double.NegativeInfinity;
        private double lastAttackBatchCompletedAt = double.NegativeInfinity;
        private double dispatchCostEstimateMs = 0.05, observerCostEstimateMs = 0.05;
        private bool keyboardRecovering;
        private double recoveryStartedAt, recoveryDeadline, recoveryCatchupStart = double.NaN;
        private double lastRecoveryCompletedAt = double.NegativeInfinity;
        private int recoveryCatchupBatches;
        private readonly PlaybackDelayTrace delayTrace = new PlaybackDelayTrace();
        internal GameAudioDispatchTrace3173 AcousticTrace { get; set; }
        private readonly KeyboardInputTraceCollector3175 inputTrace3175;
        // Call only after the worker has released its keys. All pairing/sorting is
        // deliberately outside the timed dispatch loop.
        internal KeyboardInputTrace3175 CaptureInputTrace3175()
        { return inputTrace3175 == null ? null : inputTrace3175.Snapshot(); }
        private readonly object stableTransportGate = new object();
        private double stableInputOffsetMs;
        private double stableInputPositionCeilingMs = double.PositiveInfinity;

        // Deliver an equal-time MIDI group before visual/synth observers can spend time on it.
        private enum ActionKind { Midi, Key, EndVoice, Marker, StartVoice }
        private struct KeyRange
        {
            private readonly List<PlannedKeyAction> source;
            private readonly int start;
            internal readonly int Count;
            internal KeyRange(List<PlannedKeyAction> source, int start, int count)
            { this.source = source; this.start = start; Count = count; }
            internal PlannedKeyAction this[int index] { get { return source[start + index]; } }
            public Enumerator GetEnumerator() { return new Enumerator(source, start, Count); }

            internal struct Enumerator
            {
                private readonly List<PlannedKeyAction> source;
                private readonly int end;
                private int index;
                internal Enumerator(List<PlannedKeyAction> source, int start, int count)
                { this.source = source; index = start - 1; end = start + count; }
                public PlannedKeyAction Current { get { return source[index]; } }
                public bool MoveNext() { return ++index < end; }
            }
        }

        private sealed class ScheduledAction : IReadOnlyList<KeyboardInput>
        {
            internal double TimeMs;
            internal int Order;
            internal ActionKind Kind;
            internal PlaybackVoice Voice;
            internal int Index;
            internal TimedMidiEvent Message;
            internal KeyRange Keys;

            // The immutable plan already owns these edges. A scheduled batch is
            // also its read-only native-input view, avoiding a List, backing array
            // and second converted input array for every single-note deadline.
            public int Count { get { return Keys.Count; } }
            public KeyboardInput this[int index]
            {
                get
                {
                    if (index < 0 || index >= Count) throw new ArgumentOutOfRangeException(nameof(index));
                    PlannedKeyAction action = Keys[index];
                    return new KeyboardInput(action.Key, action.Down);
                }
            }
            public IEnumerator<KeyboardInput> GetEnumerator()
            { for (int i = 0; i < Count; i++) yield return this[i]; }
            System.Collections.IEnumerator System.Collections.IEnumerable.GetEnumerator() { return GetEnumerator(); }
        }

        internal KeyboardPlaybackPlan PreparedKeyboardPlan { get { return keyboardPlan; } }
        private bool UsesStableKeyboardInput { get { return keyboardPlan != null
            && keyboardPlan.Analysis.PlaybackMode == KeyboardPlaybackMode.ReliableInput; } }
        internal double PositionMs
        {
            get
            {
                if (!UsesStableKeyboardInput)
                    return Math.Max(0, Math.Min(DurationMs, clock.ElapsedMilliseconds));
                // Read the clock inside the same short lock as the published
                // offset/ceiling. Independent reads could mix an old clock with
                // a new offset and make the visible position briefly rewind.
                lock (stableTransportGate)
                    return Math.Max(0, Math.Min(DurationMs,
                        Math.Min(clock.ElapsedMilliseconds - stableInputOffsetMs, stableInputPositionCeilingMs)));
            }
        }
        internal double DurationMs { get { return timeline.DurationMs; } }
        internal long SentAttackCount { get; private set; }
        internal List<PlaybackDelaySample> CaptureDelayTrace() { return delayTrace.Snapshot(); }
        internal int RecordedDelayCount { get { return delayTrace.RecordedCount; } }
        internal bool DispatchFailed { get; private set; }
        internal int CompletedPasses { get; private set; }
        internal KeyboardTimingAnalysis TimingAnalysis { get { return keyboardPlan == null ? null : keyboardPlan.Analysis; } }
        internal double MaximumObservedLatenessMs { get; private set; }
        internal double MaximumKeyboardLatenessMs { get; private set; }
        internal string TimingBackend { get { var monotonic = sourceClock31710 as MonotonicPlaybackClock;
            return monotonic == null ? sourceClock31710.GetType().Name : monotonic.DelayBackendName; } }
        internal bool UsesPreciseWaits { get { return preciseClock != null && preciseClock.SupportsPreciseDelays; } }
        internal bool KeepsTimerResolutionWhenOccluded { get; private set; }
        internal int KeyboardRecoveryCount { get; private set; }
        internal int CompletedKeyboardRecoveryCount { get; private set; }
        internal int RejectedKeyboardRecoveryCount { get; private set; }
        internal double MaximumRecoveryDurationMs { get; private set; }
        internal double MaximumRecoveryPredictedDurationMs { get; private set; }
        internal double MaximumRecoveryPredictedLatenessMs { get; private set; }
        internal int MaximumRecoveryForecastEvents { get; private set; }
        internal double MaximumRecoveryForecastWallMs { get; private set; }
        internal double TotalRecoveryForecastWallMs { get; private set; }
        internal int MaximumRecoveryBacklogActions { get; private set; }
        internal double LastRecoveryCompletedAtMs { get { return lastRecoveryCompletedAt; } }
        internal string LastKeyboardRecoveryReason { get; private set; }
        internal bool IsKeyboardRecoveryActive { get { return keyboardRecovering; } }
        internal int StableInputPauseCount { get; private set; }
        internal double StableInputTotalPauseMs { get; private set; }
        internal double StableInputMaxPauseMs { get; private set; }
        internal double StableInputCurrentOffsetMs { get { return Volatile.Read(ref stableInputOffsetMs); } }

        internal PlaybackEngine(PreparedSongDocument prepared, IKeyboardSink keyboard, bool sendKeyboard,
            Func<bool> focusValidator, CancellationToken cancellation, Action<int> notePlaying,
            Action<TimedNoteEvent> timedStarted, Action<TimedNoteEvent> timedEnded, IPlaybackClock clock = null,
            PlaybackOutputRoute outputRoute = PlaybackOutputRoute.Keyboard, IMidiSink midiSink = null,
            int midiDeviceId = -1, bool autoTuneKeyboard = true, Action<TimedMidiEvent> midiPlaying = null,
            KeyboardPlaybackMode keyboardMode = KeyboardPlaybackMode.PreserveTempo, KeyboardPlaybackPlan precomputedPlan = null,
            Func<bool> pauseForOwnerFocus31710 = null)
        {
            this.prepared = prepared;
            cancellation.ThrowIfCancellationRequested();
            timeline = precomputedPlan != null && outputRoute == PlaybackOutputRoute.Keyboard
                ? precomputedPlan.Timeline : PlaybackTimeline.Create(prepared, outputRoute == PlaybackOutputRoute.Midi, cancellation);
            this.keyboard = keyboard;
            sendExternal = sendKeyboard;
            this.focusValidator = focusValidator;
            this.cancellation = cancellation;
            this.notePlaying = notePlaying;
            this.timedStarted = timedStarted;
            this.timedEnded = timedEnded;
            sourceClock31710 = clock ?? new MonotonicPlaybackClock();
            transportClock31710 = new PausablePlaybackClock31710(sourceClock31710);
            this.clock = transportClock31710;
            this.pauseForOwnerFocus31710 = pauseForOwnerFocus31710;
            preciseClock = this.clock as IPrecisePlaybackClock;
            ownsClock = clock == null;
            this.outputRoute = outputRoute;
            // Original MIDI data can coexist with the keyboard projection in a saved
            // document. It must not create a hidden second output or a native-event
            // backlog in keyboard mode. The old internal MIDI harness stays isolated.
            observeNativeMidi = outputRoute == PlaybackOutputRoute.Midi && timeline.HasOriginalMidi;
            midi = midiSink;
            this.midiDeviceId = midiDeviceId;
            this.midiPlaying = midiPlaying ?? (_ => { });
            if (sendExternal && outputRoute == PlaybackOutputRoute.Keyboard)
            {
                if (prepared.Document.KeyboardSkippedNoteCount > 0)
                    throw new AutoplayerException("В клавиатурной проекции отсутствует " + prepared.Document.KeyboardSkippedNoteCount
                        + " нот этой партии. Импортируйте MIDI заново: выберите нужные дорожки и подходящий сдвиг октавы. Партия должна помещаться в диапазон клавиатуры.");
                if (timeline.Voices.Count == 0) throw new AutoplayerException("В выбранной партии нет нот для клавиатуры. Импортируйте MIDI заново с другими дорожками или сдвигом октавы.");
                keyboardPlan = precomputedPlan ?? KeyboardPlaybackPlan.Create(timeline, prepared.Document, autoTuneKeyboard, keyboardMode, cancellation);
                if (keyboardPlan.Analysis.IsOverloaded) throw new AutoplayerException(keyboardPlan.Analysis.Summary);
                timeline = keyboardPlan.Timeline;
                inputTrace3175 = new KeyboardInputTraceCollector3175();
            }
            if (sendExternal && outputRoute == PlaybackOutputRoute.Midi && (midi == null || midiDeviceId < 0))
                throw new AutoplayerException("Выберите MIDI-порт, подключённый к игре.");
        }

        internal async Task RunAsync(bool repeat)
        {
            IDisposable timerResolution = null;
            try
            {
                if (sourceClock31710 is MonotonicPlaybackClock)
                {
                    var requestedResolution = new PlaybackTimerResolution();
                    timerResolution = requestedResolution;
                    KeepsTimerResolutionWhenOccluded = requestedResolution.KeepsTimerResolutionWhenOccluded;
                }
                CheckRunning();
                if (sendExternal && outputRoute == PlaybackOutputRoute.Midi)
                {
                    midi.Open(midiDeviceId);
                    midiOpened = true;
                    midiCleanupRequired = true;
                }
                List<ScheduledAction> actions = CreateActions();
                double end = Math.Max(timeline.DurationMs, actions.Count == 0 ? 0 : actions[actions.Count - 1].TimeMs);
                do
                {
                    CheckRunning();
                    midiCleanupRequired = observeNativeMidi || midiOpened;
                    if (midiCleanupRequired)
                        foreach (TimedMidiEvent message in MidiPlaybackState.Initialize(0))
                        {
                            CheckRunning();
                            if (midiOpened) midi.Send(message.Status, message.Data1, message.Data2);
                            if (observeNativeMidi) midiPlaying(message);
                        }
                    clock.Restart();
                    if (UsesStableKeyboardInput)
                        lock (stableTransportGate)
                        {
                            Volatile.Write(ref stableInputOffsetMs, 0);
                            stableInputPositionCeilingMs = actions.Count == 0 ? end : actions[0].TimeMs;
                        }
                    actualDownTimes.Clear(); actualUpTimes.Clear();
                    modifierChangedAt = double.NegativeInfinity;
                    lastAttackBatchCompletedAt = double.NegativeInfinity;
                    keyboardRecovering = false;
                    lastRecoveryCompletedAt = double.NegativeInfinity;
                    for (int actionIndex = 0; actionIndex < actions.Count; actionIndex++)
                    {
                        ScheduledAction action = actions[actionIndex];
                        SetStablePositionCeiling(action.TimeMs);
                        CheckRecoveryDeadline();
                        ObserveRecoveryRest(action.TimeMs);
                        if (action.Kind == ActionKind.Key)
                        {
                            await ExecuteKeysAsync(action, actions, actionIndex).ConfigureAwait(false);
                            continue;
                        }
                        await WaitForScheduledActionAsync(action.TimeMs).ConfigureAwait(false);
                        CheckRecoveryDeadline();
                        MaximumObservedLatenessMs = Math.Max(MaximumObservedLatenessMs, clock.ElapsedMilliseconds - action.TimeMs);
                        switch (action.Kind)
                        {
                            case ActionKind.Marker:
                                double markerStart = clock.ElapsedMilliseconds;
                                notePlaying(action.Index);
                                ObserveOperationCost(ref observerCostEstimateMs, clock.ElapsedMilliseconds - markerStart);
                                break;
                            case ActionKind.StartVoice: StartVoice(action.Voice); break;
                            case ActionKind.EndVoice: EndVoice(action.Voice); break;
                            case ActionKind.Midi:
                                if (clock.ElapsedMilliseconds - action.TimeMs > MaximumNativeLatenessMs)
                                    throw new AutoplayerException("MIDI-выход отстал более чем на 250 мс. Воспроизведение остановлено, чтобы не отправлять накопившиеся ноты подряд.");
                                if (midiOpened) midi.Send(action.Message.Status, action.Message.Data1, action.Message.Data2);
                                if (observeNativeMidi) midiPlaying(SongDocumentCodec.CloneMidiEvent(action.Message));
                                break;
                        }
                    }
                    SetStablePositionCeiling(end);
                    await WaitForScheduledActionAsync(end).ConfigureAwait(false);
                    if (keyboardRecovering)
                    {
                        if (clock.ElapsedMilliseconds - end <= RecoveryCatchupToleranceMs)
                            CompleteKeyboardRecovery(clock.ElapsedMilliseconds);
                        else RejectKeyboardRecovery("конец партии достигнут без возврата к исходному графику");
                    }
                    ReleaseAll();
                    CheckRunning();
                    CompletedPasses++;
                }
                while (repeat);
            }
            finally
            {
                lock (userPauseGate31710)
                { transportCompleted31710 = true; userPauseRequested31710 = false; Monitor.PulseAll(userPauseGate31710); }
                ReleaseAll();
                if (midiOpened)
                {
                    midiOpened = false;
                    try { midi.Close(); } catch (Exception error) { Trace.TraceError(error.ToString()); }
                }
                if (timerResolution != null) timerResolution.Dispose();
                IDisposable disposableClock = ownsClock ? clock as IDisposable : null;
                if (disposableClock != null) disposableClock.Dispose();
            }
        }

        private List<ScheduledAction> CreateActions()
        {
            List<ScheduledAction> actions = new List<ScheduledAction>();
            int order = 0;
            if (notePlaying != null)
                foreach (PlaybackMarker marker in timeline.Markers)
                {
                    if ((order & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                    actions.Add(new ScheduledAction { TimeMs = marker.TimeMs, Kind = ActionKind.Marker, Index = marker.SongIndex, Order = order++ });
                }
            // The legacy notation preview is driven by NotePlaying; exact MIDI has independent on/off callbacks.
            if (prepared.Document.TimedNotes.Count > 0 && (timedStarted != null || timedEnded != null))
                foreach (PlaybackVoice voice in timeline.Voices)
                {
                    if ((order & 1023) < 2) cancellation.ThrowIfCancellationRequested();
                    actions.Add(new ScheduledAction { TimeMs = voice.Event.StartMs, Kind = ActionKind.StartVoice, Voice = voice, Order = order++ });
                    actions.Add(new ScheduledAction { TimeMs = voice.Event.StartMs + voice.Event.DurationMs, Kind = ActionKind.EndVoice, Voice = voice, Order = order++ });
                }
            if (observeNativeMidi || midiOpened)
                foreach (TimedMidiEvent message in timeline.MidiEvents)
                {
                    if ((order & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                    actions.Add(new ScheduledAction { TimeMs = message.TimeMs, Kind = ActionKind.Midi, Message = message, Order = order++ });
                }
            if (keyboardPlan != null)
            {
                int first = 0;
                while (first < keyboardPlan.Actions.Count)
                {
                    cancellation.ThrowIfCancellationRequested();
                    double time = keyboardPlan.Actions[first].TimeMs;
                    int end = first + 1;
                    while (end < keyboardPlan.Actions.Count && keyboardPlan.Actions[end].TimeMs == time)
                    {
                        if ((end & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                        end++;
                    }
                    actions.Add(new ScheduledAction { TimeMs = time, Kind = ActionKind.Key,
                        Keys = new KeyRange(keyboardPlan.Actions, first, end - first), Order = order++ });
                    first = end;
                }
            }
            cancellation.ThrowIfCancellationRequested();
            actions.Sort(CompareActions);
            cancellation.ThrowIfCancellationRequested();
            return actions;
        }

        private static int CompareActions(ScheduledAction left, ScheduledAction right)
        {
            int time = left.TimeMs.CompareTo(right.TimeMs);
            if (time != 0) return time;
            int kind = ((int)left.Kind).CompareTo((int)right.Kind);
            return kind != 0 ? kind : left.Order.CompareTo(right.Order);
        }

        private void StartVoice(PlaybackVoice voice)
        {
            PlaybackVoice previous;
            if (soundingPitches.TryGetValue(voice.Event.MidiNoteNumber, out previous)) InvokeTimedObserver(timedEnded, previous.Event);
            soundingPitches[voice.Event.MidiNoteNumber] = voice;
            InvokeTimedObserver(timedStarted, voice.Event);
        }

        private void EndVoice(PlaybackVoice voice)
        {
            PlaybackVoice sounding;
            if (soundingPitches.TryGetValue(voice.Event.MidiNoteNumber, out sounding) && sounding.Id == voice.Id)
            {
                InvokeTimedObserver(timedEnded, voice.Event);
                soundingPitches.Remove(voice.Event.MidiNoteNumber);
            }
        }

        private void InvokeTimedObserver(Action<TimedNoteEvent> callback, TimedNoteEvent note)
        {
            if (callback == null) return;
            double started = clock.ElapsedMilliseconds;
            callback(note);
            ObserveOperationCost(ref observerCostEstimateMs, clock.ElapsedMilliseconds - started);
        }

        private static void ObserveOperationCost(ref double estimate, double measured)
        {
            // A blocking pause belongs to the recovery budget, not to every future
            // operation in the forecast. Repeated pauses still hit the unextendable
            // runtime deadline/hard lateness limit. Ordinary slow callbacks are
            // included conservatively, with the same 0.05 ms floor as preflight.
            if (measured >= 0 && measured <= 20) estimate = Math.Max(estimate, measured);
        }

        private async Task ExecuteKeysAsync(ScheduledAction batch, List<ScheduledAction> actions, int actionIndex)
        {
            KeyboardTimingAnalysis profile = keyboardPlan.Analysis;
            double due = batch.TimeMs;
            bool hasAttack = false;
            double firstIntendedOnset = double.PositiveInfinity;
            // One wait combines the absolute deadline and the physical minimums.
            // Waiting twice used to add another ceiling/oversleep to almost every pulse.
            foreach (PlannedKeyAction action in batch.Keys)
            {
                if (action.Key == VirtualKeyCode.LSHIFT) continue;
                double actual;
                if (action.Down)
                {
                    hasAttack = true;
                    firstIntendedOnset = Math.Min(firstIntendedOnset, action.IntendedOnsetMs);
                    if (actualUpTimes.TryGetValue(action.Key, out actual)) due = Math.Max(due, actual + profile.KeyGapMs);
                    due = Math.Max(due, modifierChangedAt + profile.ModifierLeadMs);
                }
                else if (actualDownTimes.TryGetValue(action.Key, out actual)) due = Math.Max(due, actual + profile.HoldMs);
            }
            if ((keyboardRecovering || UsesStableKeyboardInput) && hasAttack)
                due = Math.Max(due, lastAttackBatchCompletedAt + Math.Max(2, profile.BurstGapMs));
            await WaitForScheduledActionAsync(batch.TimeMs, due).ConfigureAwait(false);
            CheckRunning();
            ProcessUserPause31710();
            CheckRunning();
            await RestoreShiftForNewAttack31710Async(batch).ConfigureAwait(false);
            CheckRecoveryDeadline();
            if (hasAttack && !keyboardRecovering && !UsesStableKeyboardInput)
            {
                double now = clock.ElapsedMilliseconds;
                double cost = dispatchCostEstimateMs * (keyboard is IKeyboardBatchSink ? 1 : batch.Keys.Count);
                if (now + cost - firstIntendedOnset > KeyboardPlaybackPlan.MaximumAcceptedLatenessMs)
                {
                    BeginKeyboardRecovery(actions, actionIndex, now);
                    // Admission occurs before logicalKeys or pressedKeys is changed:
                    // the pending batch is simulated and sent exactly once.
                    due = Math.Max(due, lastAttackBatchCompletedAt + Math.Max(2, profile.BurstGapMs));
                    if (due > clock.ElapsedMilliseconds) await WaitUntilAsync(due).ConfigureAwait(false);
                }
            }
            Array.Clear(logicalKeys, 0, logicalKeys.Length);
            int baseHeld = 0;
            foreach (VirtualKeyCode key in PlannedHeldKeys31710())
            { logicalKeys[(int)key] = true; if (key != VirtualKeyCode.LSHIFT) baseHeld++; }
            foreach (PlannedKeyAction action in batch.Keys)
            {
                bool modifier = action.Key == VirtualKeyCode.LSHIFT;
                if (modifier && baseHeld != 0)
                    throw new AutoplayerException("Нельзя изменить Shift, пока удерживается клавиша ноты.");
                int key = (int)action.Key;
                if (logicalKeys[key] == action.Down)
                    throw new AutoplayerException(action.Down ? "Клавиша уже удерживается: " + action.Key + "."
                        : "Получено повторное отпускание клавиши: " + action.Key + ".");
                logicalKeys[key] = action.Down;
                if (!modifier) baseHeld += action.Down ? 1 : -1;
                if (action.Down && !modifier) CheckKeyLateness(action);
            }
            // Windows may accept only a prefix. Own the entire possible Down set before
            // calling the sink; keep Up keys owned until the complete call succeeds.
            foreach (PlannedKeyAction action in batch.Keys) if (action.Down) pressedKeys.Add(action.Key);
            ScheduledAction physicalBatch31710 = PauseAdjustedBatch31710(batch);
            IKeyboardBatchSink batching = keyboard as IKeyboardBatchSink;
            double dispatchStarted = clock.ElapsedMilliseconds;
            bool sendPending = false;
            try
            {
                insideKeyboardDispatch31710 = true;
                if (physicalBatch31710.Count == 0) { }
                else if (batching != null)
                {
                    sendPending = true;
                    batching.SendBatch(physicalBatch31710);
                    sendPending = false;
                    long completedTimestamp = Stopwatch.GetTimestamp();
                    int traceBatch = inputTrace3175 == null ? 0 : inputTrace3175.BeginSuccessfulSend();
                    foreach (PlannedKeyAction action in physicalBatch31710.Keys)
                    {
                        if (action.Down && action.Key != VirtualKeyCode.LSHIFT) SentAttackCount++;
                        if (inputTrace3175 != null) inputTrace3175.RecordAt((int)action.Key, action.Down,
                            action.IntendedOnsetMs, CompletedPasses + 1, traceBatch, completedTimestamp, false);
                        if (AcousticTrace != null) AcousticTrace.RecordAt(action.Key, action.Down,
                            action.IntendedOnsetMs, CompletedPasses + 1, completedTimestamp);
                    }
                }
                else
                {
                    foreach (PlannedKeyAction action in physicalBatch31710.Keys)
                    {
                        CheckRunning();
                        if (action.Down && action.Key != VirtualKeyCode.LSHIFT) CheckKeyLateness(action);
                        sendPending = true;
                        if (action.Down) keyboard.KeyDown(action.Key); else keyboard.KeyUp(action.Key);
                        sendPending = false;
                        long completedTimestamp = Stopwatch.GetTimestamp();
                        int traceBatch = inputTrace3175 == null ? 0 : inputTrace3175.BeginSuccessfulSend();
                        if (action.Down && action.Key != VirtualKeyCode.LSHIFT) SentAttackCount++;
                        if (inputTrace3175 != null) inputTrace3175.RecordAt((int)action.Key, action.Down,
                            action.IntendedOnsetMs, CompletedPasses + 1, traceBatch, completedTimestamp, false);
                        if (AcousticTrace != null) AcousticTrace.RecordAt(action.Key, action.Down,
                            action.IntendedOnsetMs, CompletedPasses + 1, completedTimestamp);
                    }
                }
            }
            catch
            {
                DispatchFailed = true;
                if (sendPending && inputTrace3175 != null)
                    inputTrace3175.RecordUncertainSendAt(Stopwatch.GetTimestamp(), CompletedPasses + 1, false);
                throw;
            }
            finally { insideKeyboardDispatch31710 = false; }
            double completed = clock.ElapsedMilliseconds;
            ObserveOperationCost(ref dispatchCostEstimateMs,
                (completed - dispatchStarted) / (batching == null ? batch.Keys.Count : 1));
            foreach (PlannedKeyAction action in batch.Keys)
            {
                if (!action.Down) pressedKeys.Remove(action.Key);
                if (action.Key == VirtualKeyCode.LSHIFT) modifierChangedAt = completed;
                else if (action.Down)
                {
                    actualDownTimes[action.Key] = completed;
                    MaximumObservedLatenessMs = Math.Max(MaximumObservedLatenessMs, completed - action.IntendedOnsetMs);
                    MaximumKeyboardLatenessMs = Math.Max(MaximumKeyboardLatenessMs, completed - action.IntendedOnsetMs);
                    delayTrace.Record(action.IntendedOnsetMs, completed - action.IntendedOnsetMs, (int)action.Key, CompletedPasses + 1);
                }
                else
                {
                    actualUpTimes[action.Key] = completed;
                    actualDownTimes.Remove(action.Key);
                }
            }
            if (hasAttack)
            {
                // A native call or the final focus validation can block after
                // the pre-dispatch wait. Its insertion time is not observable:
                // anchor later onsets to successful attack completion, so a
                // different key due before this note's Up cannot catch up at
                // only the burst-gap floor. Up/Shift completion is already
                // covered by the actual hold, retrigger and modifier guards.
                if (UsesStableKeyboardInput) PauseStableTransportIfLate(batch.TimeMs, completed);
                lastAttackBatchCompletedAt = completed;
                ObserveRecoveryProgress(batch, completed);
            }
        }

        private void CheckKeyLateness(PlannedKeyAction action)
        {
            double late = clock.ElapsedMilliseconds - action.IntendedOnsetMs;
            MaximumObservedLatenessMs = Math.Max(MaximumObservedLatenessMs, late);
            MaximumKeyboardLatenessMs = Math.Max(MaximumKeyboardLatenessMs, late);
            if (UsesStableKeyboardInput)
            {
                // Diagnostic lateness above remains relative to the original
                // scaled timeline. The dispatch guard uses the explicitly
                // paused transport, whose accumulated offset is reported apart.
                if (late - stableInputOffsetMs > KeyboardPlaybackPlan.MaximumAcceptedLatenessMs)
                    throw new AutoplayerException("Устойчивое воспроизведение остановлено: задержка возникла внутри отправки клавиш.");
                return;
            }
            CheckRecoveryDeadline();
            if (late > MaximumTransientKeyLatenessMs)
                RejectKeyboardRecovery("задержка превысила предел короткого восстановления (250 мс)");
            if (late > KeyboardPlaybackPlan.MaximumAcceptedLatenessMs && !keyboardRecovering)
                RejectKeyboardRecovery("задержка возникла внутри отправки клавиш; безопасный расчёт этой очереди невозможен");
        }

        private void BeginKeyboardRecovery(List<ScheduledAction> actions, int actionIndex, double now)
        {
            double late = 0;
            foreach (PlannedKeyAction key in actions[actionIndex].Keys)
                if (key.Down && key.Key != VirtualKeyCode.LSHIFT) late = Math.Max(late, now - key.IntendedOnsetMs);
            MaximumObservedLatenessMs = Math.Max(MaximumObservedLatenessMs, late);
            MaximumKeyboardLatenessMs = Math.Max(MaximumKeyboardLatenessMs, late);
            if (late > MaximumTransientKeyLatenessMs)
                RejectKeyboardRecovery("пауза превысила предел короткого восстановления (250 мс)");
            if (now - lastRecoveryCompletedAt < RecoveryQuietPeriodMs)
                RejectKeyboardRecovery("повторная задержка возникла до завершения периода устойчивого воспроизведения");

            double predictedEnd = now;
            var forecasting = Stopwatch.StartNew();
            try
            {
                for (int jitter = 0; jitter <= 2; jitter++)
                {
                    RecoveryForecast forecast = ForecastKeyboardRecovery(actions, actionIndex, now, jitter);
                    MaximumRecoveryForecastEvents = Math.Max(MaximumRecoveryForecastEvents, forecast.Events);
                    MaximumRecoveryBacklogActions = Math.Max(MaximumRecoveryBacklogActions, forecast.Backlog);
                    MaximumRecoveryPredictedLatenessMs = Math.Max(MaximumRecoveryPredictedLatenessMs, forecast.MaximumLateness);
                    if (!forecast.Accepted)
                        RejectKeyboardRecovery(forecast.Reason);
                    predictedEnd = Math.Max(predictedEnd, forecast.CompletedAt);
                }
            }
            finally
            {
                forecasting.Stop();
                double workMs = forecasting.Elapsed.TotalMilliseconds;
                MaximumRecoveryForecastWallMs = Math.Max(MaximumRecoveryForecastWallMs, workMs);
                TotalRecoveryForecastWallMs += workMs;
            }
            cancellation.ThrowIfCancellationRequested();
            CheckRunning();
            keyboardRecovering = true;
            KeyboardRecoveryCount++;
            recoveryStartedAt = now;
            // New stalls cannot restart or extend this deadline.
            recoveryDeadline = Math.Min(now + MaximumKeyboardRecoveryWindowMs, predictedEnd + RecoveryDeadlineMarginMs);
            recoveryCatchupStart = double.NaN;
            recoveryCatchupBatches = 0;
            MaximumRecoveryPredictedDurationMs = Math.Max(MaximumRecoveryPredictedDurationMs, predictedEnd - now);
            LastKeyboardRecoveryReason = "Короткая задержка: подтверждён возврат к исходному графику без пропуска нот.";
            // CPU time spent forecasting is real time on MonotonicPlaybackClock.
            // Recheck it before any input; neither clock nor deadline is shifted.
            foreach (PlannedKeyAction key in actions[actionIndex].Keys)
                if (key.Down && key.Key != VirtualKeyCode.LSHIFT) CheckKeyLateness(key);
        }

        private sealed class RecoveryForecast
        {
            internal bool Accepted;
            internal double CompletedAt, MaximumLateness;
            internal int Events, Backlog;
            internal string Reason = "очередь не успевает вернуться к исходному графику за 2 секунды";
        }

        private RecoveryForecast ForecastKeyboardRecovery(List<ScheduledAction> actions, int start, double started, int jitter)
        {
            var result = new RecoveryForecast();
            double[] down = Enumerable.Repeat(double.NegativeInfinity, 256).ToArray();
            double[] up = Enumerable.Repeat(double.NegativeInfinity, 256).ToArray();
            bool[] held = new bool[256];
            foreach (var pair in actualDownTimes) down[(int)pair.Key] = pair.Value;
            foreach (var pair in actualUpTimes) up[(int)pair.Key] = pair.Value;
            int heldNotes = 0;
            foreach (VirtualKeyCode key in PlannedHeldKeys31710())
            { held[(int)key] = true; if (key != VirtualKeyCode.LSHIFT) heldNotes++; }
            var sounding = soundingPitches.ToDictionary(pair => pair.Key, pair => pair.Value.Id);
            KeyboardTimingAnalysis profile = keyboardPlan.Analysis;
            bool batchSink = keyboard is IKeyboardBatchSink;
            double modifier = modifierChangedAt, lastAttack = lastAttackBatchCompletedAt, now = started;
            double deadline = started + MaximumKeyboardRecoveryWindowMs;
            double catchupStart = double.NaN;
            int catchupBatches = 0;
            for (int index = start; index < actions.Count; index++)
            {
                if (((index - start) & 63) == 0) cancellation.ThrowIfCancellationRequested();
                ScheduledAction item = actions[index];
                int work = item.Kind == ActionKind.Key ? item.Keys.Count : 1;
                if (result.Events + work > KeyboardRecoveryLookaheadLimit)
                { result.Reason = "очередь превышает ограничение объёма короткого восстановления"; return result; }
                result.Events += work;
                if (item.TimeMs < started) result.Backlog += work;
                if (now > deadline) return result;
                // A real quiet interval is sufficient evidence of an empty backlog.
                // Check the remaining physical dwell before declaring it caught up.
                if (item.TimeMs - now >= RecoveryCatchupSpanMs
                    && MinimumsReadyBy(item.TimeMs, down, up, modifier, lastAttack, profile))
                { result.Accepted = true; result.CompletedAt = now; return result; }
                if (item.TimeMs > deadline) return result;
                if (item.Kind != ActionKind.Key)
                {
                    ProjectWait(ref now, item.TimeMs, jitter);
                    int calls = 0, previous;
                    if (item.Kind == ActionKind.Marker) calls = 1;
                    else if (item.Kind == ActionKind.StartVoice)
                    {
                        calls = sounding.ContainsKey(item.Voice.Event.MidiNoteNumber) ? 2 : 1;
                        sounding[item.Voice.Event.MidiNoteNumber] = item.Voice.Id;
                    }
                    else if (item.Kind == ActionKind.EndVoice
                        && sounding.TryGetValue(item.Voice.Event.MidiNoteNumber, out previous) && previous == item.Voice.Id)
                    { calls = 1; sounding.Remove(item.Voice.Event.MidiNoteNumber); }
                    now += calls * observerCostEstimateMs;
                    continue;
                }
                double due = item.TimeMs;
                bool attack = false;
                foreach (PlannedKeyAction key in item.Keys)
                {
                    if (key.Key == VirtualKeyCode.LSHIFT) continue;
                    int code = (int)key.Key;
                    if (key.Down)
                    {
                        attack = true;
                        due = Math.Max(due, up[code] + profile.KeyGapMs);
                        due = Math.Max(due, modifier + profile.ModifierLeadMs);
                    }
                    else due = Math.Max(due, down[code] + profile.HoldMs);
                }
                if (attack) due = Math.Max(due, lastAttack + Math.Max(2, profile.BurstGapMs));
                if (due > deadline) return result;
                ProjectWait(ref now, due, jitter);
                double batchLateness = 0;
                foreach (PlannedKeyAction key in item.Keys)
                {
                    int code = (int)key.Key;
                    bool modifierKey = key.Key == VirtualKeyCode.LSHIFT;
                    if (held[code] == key.Down || (modifierKey && heldNotes != 0))
                    { result.Reason = "состояние клавиш не допускает безопасное восстановление"; return result; }
                    held[code] = key.Down;
                    if (!modifierKey) heldNotes += key.Down ? 1 : -1;
                    if (key.Down && !modifierKey)
                    {
                        batchLateness = Math.Max(batchLateness, now - key.IntendedOnsetMs);
                        result.MaximumLateness = Math.Max(result.MaximumLateness, batchLateness);
                        if (batchLateness > MaximumTransientKeyLatenessMs)
                        { result.Reason = "расчётная задержка очереди превышает 250 мс"; return result; }
                    }
                    if (!batchSink) now += dispatchCostEstimateMs;
                }
                if (batchSink) now += dispatchCostEstimateMs;
                foreach (PlannedKeyAction key in item.Keys)
                    if (key.Key == VirtualKeyCode.LSHIFT) modifier = now;
                    else if (key.Down) down[(int)key.Key] = now;
                    else { up[(int)key.Key] = now; down[(int)key.Key] = double.NegativeInfinity; }
                if (attack)
                {
                    lastAttack = now;
                    if (now - item.TimeMs <= RecoveryCatchupToleranceMs
                        && batchLateness <= KeyboardPlaybackPlan.MaximumAcceptedLatenessMs)
                    {
                        if (double.IsNaN(catchupStart)) catchupStart = item.TimeMs;
                        catchupBatches++;
                        if (catchupBatches >= 3 && item.TimeMs - catchupStart >= RecoveryCatchupSpanMs)
                        { result.Accepted = true; result.CompletedAt = now; return result; }
                    }
                    else { catchupStart = double.NaN; catchupBatches = 0; }
                }
            }
            double end = Math.Max(timeline.DurationMs, actions.Count == 0 ? 0 : actions[actions.Count - 1].TimeMs);
            if (now <= end + RecoveryCatchupToleranceMs && end <= deadline)
            {
                ProjectWait(ref now, end, jitter);
                if (now <= deadline) { result.Accepted = true; result.CompletedAt = now; }
            }
            return result;
        }

        private static void ProjectWait(ref double now, double due, int jitter)
        {
            while (now < due) now += RecoveryDelay(due - now) + jitter;
        }

        private static int RecoveryDelay(double remaining)
        {
            // Ask the timer slightly before the physical deadline, then recheck it.
            // This removes cumulative oversleep without ever sending an early Up,
            // retrigger or Shift-dependent Down. Every iteration awaits at least
            // 1 ms; there is no spin loop or synchronous UI wait.
            return Math.Max(1, Math.Min(20, (int)Math.Ceiling(remaining) - 2));
        }

        private static bool MinimumsReadyBy(double time, double[] down, double[] up,
            double modifier, double lastAttack, KeyboardTimingAnalysis profile)
        {
            if (modifier + profile.ModifierLeadMs > time || lastAttack + Math.Max(2, profile.BurstGapMs) > time) return false;
            for (int key = 0; key < down.Length; key++)
                if (down[key] + profile.HoldMs > time || up[key] + profile.KeyGapMs > time) return false;
            return true;
        }

        private void ObserveRecoveryRest(double nextActionTime)
        {
            if (!keyboardRecovering) return;
            double now = clock.ElapsedMilliseconds;
            if (nextActionTime - now < RecoveryCatchupSpanMs) return;
            KeyboardTimingAnalysis profile = keyboardPlan.Analysis;
            foreach (double down in actualDownTimes.Values) if (down + profile.HoldMs > nextActionTime) return;
            foreach (double up in actualUpTimes.Values) if (up + profile.KeyGapMs > nextActionTime) return;
            if (modifierChangedAt + profile.ModifierLeadMs > nextActionTime
                || lastAttackBatchCompletedAt + Math.Max(2, profile.BurstGapMs) > nextActionTime) return;
            CompleteKeyboardRecovery(now);
        }

        private void ObserveRecoveryProgress(ScheduledAction batch, double completed)
        {
            if (!keyboardRecovering) return;
            CheckRecoveryDeadline();
            double late = 0;
            foreach (PlannedKeyAction key in batch.Keys)
                if (key.Down && key.Key != VirtualKeyCode.LSHIFT) late = Math.Max(late, completed - key.IntendedOnsetMs);
            if (late > MaximumTransientKeyLatenessMs)
                RejectKeyboardRecovery("задержка очереди превысила 250 мс во время восстановления");
            if (completed - batch.TimeMs <= RecoveryCatchupToleranceMs
                && late <= KeyboardPlaybackPlan.MaximumAcceptedLatenessMs)
            {
                if (double.IsNaN(recoveryCatchupStart)) recoveryCatchupStart = batch.TimeMs;
                recoveryCatchupBatches++;
                if (recoveryCatchupBatches >= 3 && batch.TimeMs - recoveryCatchupStart >= RecoveryCatchupSpanMs)
                    CompleteKeyboardRecovery(completed);
            }
            else { recoveryCatchupStart = double.NaN; recoveryCatchupBatches = 0; }
        }

        private void CompleteKeyboardRecovery(double now)
        {
            CheckRecoveryDeadline();
            MaximumRecoveryDurationMs = Math.Max(MaximumRecoveryDurationMs, now - recoveryStartedAt);
            keyboardRecovering = false;
            CompletedKeyboardRecoveryCount++;
            lastRecoveryCompletedAt = now;
            LastKeyboardRecoveryReason = "Исходный график восстановлен; темп и все атаки сохранены.";
        }

        private void CheckRecoveryDeadline()
        {
            if (!keyboardRecovering) return;
            cancellation.ThrowIfCancellationRequested();
            double now = clock.ElapsedMilliseconds;
            MaximumRecoveryDurationMs = Math.Max(MaximumRecoveryDurationMs, now - recoveryStartedAt);
            if (now > recoveryDeadline)
                RejectKeyboardRecovery("устойчивая перегрузка: расчётное время восстановления истекло");
        }

        private void RejectKeyboardRecovery(string reason)
        {
            RejectedKeyboardRecoveryCount++;
            LastKeyboardRecoveryReason = reason;
            throw new AutoplayerException("Клавиатурное воспроизведение остановлено: " + reason
                + ". Уменьшите нагрузку системы или выберите менее плотную партию.");
        }

        private void CheckRunning()
        {
            cancellation.ThrowIfCancellationRequested();
            while (sendExternal && outputRoute == PlaybackOutputRoute.Keyboard && focusValidator != null && !focusValidator())
            {
                if (!insideKeyboardDispatch31710 && pauseForOwnerFocus31710 != null && pauseForOwnerFocus31710())
                {
                    RequestPause31710(); ProcessUserPause31710();
                    cancellation.ThrowIfCancellationRequested();
                    // Focus can change again immediately after an acknowledged
                    // resume. Re-enter the safe pause before another attack.
                    continue;
                }
                // A partially submitted keyboard batch cannot be replayed.
                throw new AutoplayerTargetNotFoundException("Целевое окно потеряло фокус. Воспроизведение остановлено.");
            }
        }

        private async Task WaitUntilAsync(double targetMs)
        {
            while (true)
            {
                ProcessUserPause31710();
                CheckRunning();
                CheckRecoveryDeadline();
                double remaining = targetMs - clock.ElapsedMilliseconds;
                if (remaining <= 0) return;
                // Recovery admission forecasts the existing anticipatory integer
                // waits. Preserve that policy while catching up; a different wait
                // strategy could overrun an otherwise valid recovery deadline.
                if (!keyboardRecovering && preciseClock != null && preciseClock.SupportsPreciseDelays)
                {
                    await preciseClock.DelayPreciselyAsync(Math.Min(20, remaining), cancellation).ConfigureAwait(false);
                    continue;
                }
                int delay = keyboardRecovering ? RecoveryDelay(remaining)
                    : Math.Max(1, Math.Min(20, (int)Math.Ceiling(remaining)));
                await clock.DelayAsync(delay, cancellation).ConfigureAwait(false);
            }
        }

        private void SetStablePositionCeiling(double time)
        {
            if (UsesStableKeyboardInput)
                lock (stableTransportGate) stableInputPositionCeilingMs = time;
        }

        private Task WaitForScheduledActionAsync(double plannedTimeMs,
            double physicalMinimumMs = double.NegativeInfinity)
        {
            // Keep exact mode on its original single async wait, without adding
            // a second task/state machine to every scheduled event.
            return UsesStableKeyboardInput ? WaitForStableActionAsync(plannedTimeMs, physicalMinimumMs)
                : WaitUntilAsync(Math.Max(plannedTimeMs, physicalMinimumMs));
        }

        private async Task WaitForStableActionAsync(double plannedTimeMs, double physicalMinimumMs)
        {
            double plannedDeadline = plannedTimeMs + stableInputOffsetMs;
            await WaitUntilAsync(Math.Max(plannedDeadline, physicalMinimumMs)).ConfigureAwait(false);
            PauseStableTransportIfLate(plannedTimeMs, clock.ElapsedMilliseconds);
        }

        private void PauseStableTransportIfLate(double plannedTimeMs, double observedWallMs)
        {
            lock (stableTransportGate)
            {
                double pause = observedWallMs - (plannedTimeMs + stableInputOffsetMs);
                if (pause <= StableInputPauseThresholdMs) return;
                // Rebase before any pending transition or observer is dispatched.
                // All later deadlines share this additive offset: a sender stall
                // cannot squeeze several distinct future onsets into a catch-up
                // burst. The immutable plan, note order and physical minima stay.
                if (pause > MaximumTransientKeyLatenessMs)
                    throw new AutoplayerException("Устойчивое воспроизведение остановлено: задержка клавиатурного ввода превысила 250 мс.");
                Volatile.Write(ref stableInputOffsetMs, stableInputOffsetMs + pause);
                StableInputPauseCount++;
                StableInputTotalPauseMs += pause;
                StableInputMaxPauseMs = Math.Max(StableInputMaxPauseMs, pause);
            }
        }

        internal void ReleaseAll(bool final = true)
        {
            List<VirtualKeyCode> failedReleases31710 = null;
            foreach (PlaybackVoice voice in soundingPitches.Values.ToArray())
                try { if (timedEnded != null) timedEnded(voice.Event); } catch (Exception error) { Trace.TraceError(error.ToString()); }
            soundingPitches.Clear();
            foreach (VirtualKeyCode key in pressedKeys.Where(k => k != VirtualKeyCode.LSHIFT).Concat(pressedKeys.Where(k => k == VirtualKeyCode.LSHIFT)).ToArray())
                try
                {
                    keyboard.KeyUp(key);
                    long completedTimestamp = Stopwatch.GetTimestamp();
                    int traceBatch = inputTrace3175 == null ? 0 : inputTrace3175.BeginSuccessfulSend();
                    if (inputTrace3175 != null) inputTrace3175.RecordAt((int)key, false, 0,
                        CompletedPasses + 1, traceBatch, completedTimestamp, true);
                    if (AcousticTrace != null) AcousticTrace.RecordAt(key, false, 0, CompletedPasses + 1, completedTimestamp);
                }
                catch (Exception error)
                {
                    if (!final)
                    {
                        if (failedReleases31710 == null) failedReleases31710 = new List<VirtualKeyCode>();
                        failedReleases31710.Add(key);
                    }
                    if (inputTrace3175 != null) inputTrace3175.RecordUncertainSendAt(Stopwatch.GetTimestamp(), CompletedPasses + 1, true);
                    Trace.TraceError(error.ToString());
                }
            pressedKeys.Clear();
            if (failedReleases31710 != null) pressedKeys.UnionWith(failedReleases31710);
            if (final) pauseReleasedKeys31710.Clear();
            actualDownTimes.Clear(); actualUpTimes.Clear();
            if (midiCleanupRequired)
            {
                midiCleanupRequired = false;
                foreach (TimedMidiEvent message in MidiPlaybackState.Cleanup(clock.ElapsedMilliseconds))
                    {
                        if (midiOpened)
                            try { midi.Send(message.Status, message.Data1, message.Data2); } catch (Exception error) { Trace.TraceError(error.ToString()); }
                        if (observeNativeMidi)
                            try { midiPlaying(message); } catch (Exception error) { Trace.TraceError(error.ToString()); }
                    }
            }
            if (failedReleases31710 != null)
                throw new AutoplayerException("Не удалось подтвердить отпускание клавиш при паузе. Исполнение остановлено; отпускание будет повторено.");
        }
    }
}
