using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using WindowsInput;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    public delegate void AutoplayerEvent();
    public delegate void AutoplayerExceptionEvent(AutoplayerException error);
    public delegate void AutoplayerNoteIndexEvent(int songIndex);

    /// <summary>Compatibility facade over transactional documents and a single playback task.</summary>
    static class Autoplayer
    {
        private static readonly object Gate = new object();
        public static readonly InputSimulator SharedInputSimulator = new InputSimulator();
        private static IKeyboardSink keyboardSink = new WindowsKeyboardSink(SharedInputSimulator);
        // Retained only so older integrations can assign their former output field.
        // The keyboard-only facade never constructs or passes a MIDI device to playback.
        private static IMidiSink midiSink;
        private static Task playbackTask = Task.FromResult(0);
        private static CancellationTokenSource playbackCancellation;
        private static PlaybackStopSignal3175 playbackStopSignal3175;
        private static volatile bool stopRequested = true;
        private static volatile bool loop;
        private static long documentRevision;
        private static bool autoTuneKeyboard = true, preparingPlayback;
        private static KeyboardPlaybackMode keyboardMode = KeyboardPlaybackMode.PreserveTempo;
        private static string currentNotation = "";
        private static MusicWorkspaceState musicWorkspace;
        private static KeyboardExecutionProfile executionProfile;
        private static MajesticSustainPlan3179 majesticSustain;
        private static PreparedSongDocument cachedPlaybackDocument;
        private static KeyboardPlaybackPlan cachedPlaybackPlan;
        private static long cachedPlaybackRevision = -1;
        private static PlaybackEngine activePlaybackEngine;
        internal static PlaybackRunReport LastPlaybackReport { get; private set; }
        internal static long CurrentDocumentRevision { get { lock (Gate) return documentRevision; } }
        internal static string OriginalMidiSha256 { get { lock (Gate) return musicWorkspace?.OriginalMidiSha256 ?? ""; } }
        internal static double CaptureMusicPositionMs() { lock (Gate) return musicWorkspace == null ? 0 : musicWorkspace.PositionMs
            * (timedNotes.Count > 0 || midiEvents.Count > 0 ? (double)normalDelay / timingReferenceNormalMs : 1); }
        internal static event Action<PlaybackRunReport> PlaybackDiagnosticsCompleted;
        private static GameAudioPlaybackRecording3173 pendingAudioRecording3173;
        internal static void ArmAudioRecording3173(GameAudioPlaybackRecording3173 recording)
        {
            if (recording == null) throw new ArgumentNullException(nameof(recording));
            lock (Gate)
            {
                EnsureIdle();
                if (pendingAudioRecording3173 != null) throw new InvalidOperationException("Запись звука уже ожидает исполнение.");
                pendingAudioRecording3173 = recording;
            }
        }
        internal static void DisarmAudioRecording3173(GameAudioPlaybackRecording3173 recording)
        { lock (Gate) { if (ReferenceEquals(pendingAudioRecording3173, recording)) pendingAudioRecording3173 = null; } }
        internal static double CurrentPlaybackPositionMs { get { var engine = Volatile.Read(ref activePlaybackEngine); return engine == null ? 0 : engine.PositionMs; } }
        internal static double CurrentPlaybackDurationMs { get { var engine = Volatile.Read(ref activePlaybackEngine); return engine == null ? 0 : engine.DurationMs; } }
        internal static PlaybackEngine ActiveTransport31710 { get { return Volatile.Read(ref activePlaybackEngine); } }
        internal static bool IsPaused31710 { get { var engine = ActiveTransport31710; return engine != null && engine.IsPaused31710; } }
        internal static KeyboardExecutionProfile CaptureExecutionProfile() { lock (Gate) return KeyboardExecutionProfile.CopyValidated(executionProfile); }
        internal static void SetExecutionProfile(KeyboardExecutionProfile profile, long? expectedRevision = null)
        {
            var validated = KeyboardExecutionProfile.CopyValidated(profile);
            lock (Gate) { EnsureIdle(); if (expectedRevision.HasValue && expectedRevision.Value != documentRevision) throw new OperationCanceledException("Композиция изменилась во время сохранения профиля."); executionProfile = validated; Changed(); }
        }
        private static List<TimedNoteEvent> timedNotes = new List<TimedNoteEvent>();
        private static List<TimedMidiEvent> midiEvents = new List<TimedMidiEvent>();
        private static int nativeMidiNoteCount;
        private static string midiSourceName = "";
        private static int keyboardSkippedNoteCount, keyboardOctaveOffset;
        private static int keyboardAdaptationVersion, keyboardOctaveFoldedNoteCount, keyboardRegisterChangedNoteCount;
        private static int keyboardMergedUnisonCount, keyboardZeroLengthNoteCount;
        private static List<string> midiImportWarnings = new List<string>();
        private static bool hasPlayableSong;
        private static double timedDurationMs;
        private static int timingReferenceNormalMs = 200;
        private static int normalDelay = 200, fastDelay = 100, hold = 25, chordDelay = 8, burstSize = 5, burstGap = 15;

        public static event AutoplayerEvent AddingNoteFinished;
        public static event AutoplayerEvent AddingNotesFailed;
        public static event AutoplayerEvent NotesCleared;
        public static event AutoplayerEvent LoadCompleted;
        public static event AutoplayerEvent LoadFailed;
        public static event AutoplayerEvent SaveCompleted;
        public static event AutoplayerEvent SongFinishedPlaying;
        public static event AutoplayerEvent SongWasStopped;
        public static event AutoplayerExceptionEvent SongWasInteruptedByException;
        public static event AutoplayerNoteIndexEvent NotePlaying;
        public static event Action<TimedNoteEvent> TimedNoteStarted;
        public static event Action<TimedNoteEvent> TimedNoteEnded;
        public static event Action<TimedMidiEvent> MidiEventPlaying;

        public static string Version { get; private set; } = "Version: 3.2";
        public static List<string> SupportedVersionsSave { get; } = new List<string>
            { "Version: 2.1", "Version: 2.2a", "Version: 2.2b", "Version: 2.2c", "Version: 3.0", "Version: 3.1", "Version: 3.2" };
        public static List<INote> Song { get; private set; } = new List<INote>();
        public static List<int> SongEntryStart { get; private set; } = new List<int>();
        public static List<int> SongEntryLength { get; private set; } = new List<int>();
        public static List<Delay> Delays { get; private set; } = new List<Delay>();
        public static Dictionary<Note, Note> CustomNotes { get; private set; } = new Dictionary<Note, Note>();
        public static Dictionary<char, VirtualKeyCode> VirtualDictionary { get; private set; } = BuildVirtualDictionary();
        public static List<char> AlwaysHighNotes = new List<char>("=!\"#¤%&/()");

        public static bool Stop { get { return stopRequested; } set { if (value) StopSong(); else stopRequested = false; } }
        public static bool Loop { get { return loop; } set { loop = value; } }
        public static bool IsPlaying { get { lock (Gate) return !playbackTask.IsCompleted; } }
        public static bool IsTimedSong { get { lock (Gate) return timedNotes.Count > 0 || midiEvents.Count > 0; } }
        public static bool HasNativeMidiEvents { get { lock (Gate) return midiEvents.Count > 0; } }
        public static bool HasPlayableSong { get { lock (Gate) return hasPlayableSong; } }
        public static string CurrentNotation { get { lock (Gate) return currentNotation; } }
        // Absorb settings from releases with local/MIDI output without letting them
        // change the one supported output of this application.
        public static bool SendKeyboardInput { get { return true; } set { } }
        public static PlaybackOutputRoute OutputRoute { get { return PlaybackOutputRoute.Keyboard; } set { } }
        public static int MidiOutputDeviceId { get { return -1; } set { } }
        public static bool AutoTuneKeyboard
        {
            get { lock (Gate) return autoTuneKeyboard; }
            set { lock (Gate) { if (autoTuneKeyboard == value) return; EnsureIdle(); autoTuneKeyboard = value; Changed(); } }
        }
        public static KeyboardPlaybackMode KeyboardMode
        {
            get { lock (Gate) return keyboardMode; }
            set
            {
                if (value != KeyboardPlaybackMode.PreserveTempo && value != KeyboardPlaybackMode.ReliableInput)
                    throw new ArgumentOutOfRangeException(nameof(value));
                lock (Gate) { if (keyboardMode == value) return; EnsureIdle(); keyboardMode = value; Changed(); }
            }
        }
        public static bool IsPreparing { get { lock (Gate) return preparingPlayback; } }
        public static KeyboardTimingAnalysis LastTimingAnalysis { get; private set; }
        public static double LastPlaybackLatenessMs { get; private set; }
        public static Func<bool> FocusValidator { get; set; }
        internal static Func<bool> PauseForOwnerFocus31710 { get; set; }
        public static IKeyboardSink KeyboardSink
        {
            get { lock (Gate) return keyboardSink; }
            set { if (value == null) throw new ArgumentNullException(nameof(value)); lock (Gate) { EnsureIdle(); keyboardSink = value; } }
        }
        public static IMidiSink MidiSink
        {
            get { lock (Gate) return midiSink; }
            set { lock (Gate) { EnsureIdle(); midiSink = value; } }
        }
        public static int DelayAtNormalSpeed { get { lock (Gate) return normalDelay; } set { SetTiming(ref normalDelay, value, 1, 3600000); } }
        public static int DelayAtFastSpeed { get { lock (Gate) return fastDelay; } set { SetTiming(ref fastDelay, value, 1, 3600000); } }
        public static int SingleKeyHoldMs { get { lock (Gate) return hold; } set { SetTiming(ref hold, value, 1, 10000); } }
        public static int ChordInternalDelayMs { get { lock (Gate) return chordDelay; } set { SetTiming(ref chordDelay, value, 0, 10000); } }
        public static int MaxNotesPerBurst { get { lock (Gate) return burstSize; } set { SetTiming(ref burstSize, value, 1, 128); } }
        public static int BurstGapMs { get { lock (Gate) return burstGap; } set { SetTiming(ref burstGap, value, 0, 10000); } }

        private static Dictionary<char, VirtualKeyCode> BuildVirtualDictionary()
        {
            Dictionary<char, VirtualKeyCode> result = new Dictionary<char, VirtualKeyCode>();
            for (char c = 'A'; c <= 'Z'; c++) result.Add(c, (VirtualKeyCode)c);
            for (char c = '0'; c <= '9'; c++) result.Add(c, (VirtualKeyCode)c);
            const string symbols = "=!\"#¤%&/()";
            for (int i = 0; i < symbols.Length; i++) result.Add(symbols[i], (VirtualKeyCode)('0' + i));
            return result;
        }

        internal static int ValidTiming(int value, int minimum, int maximum)
        {
            if (value < minimum || value > maximum) throw new ArgumentOutOfRangeException(nameof(value), "Недопустимое значение тайминга.");
            return value;
        }

        private static void Changed()
        {
            documentRevision++;
            cachedPlaybackDocument = null; cachedPlaybackPlan = null; cachedPlaybackRevision = -1;
            LastTimingAnalysis = null;
        }

        private static void SetTiming(ref int setting, int value, int minimum, int maximum)
        {
            value = ValidTiming(value, minimum, maximum);
            lock (Gate) { if (setting == value) return; EnsureIdle(); setting = value; Changed(); }
        }

        // Both values describe a single time ratio. Publishing them together avoids
        // re-adapting, copying or parsing an unchanged MIDI document on a UI edit.
        internal static void SetTimedSongTempo(int normalDelayMs, int referenceNormalMs)
        {
            normalDelayMs = ValidTiming(normalDelayMs, 1, 3600000);
            referenceNormalMs = ValidTiming(referenceNormalMs, 1, 3600000);
            lock (Gate)
            {
                EnsureIdle();
                if (timedNotes.Count == 0 && midiEvents.Count == 0)
                    throw new InvalidOperationException("Темп MIDI доступен только для точной партии.");
                if (normalDelay == normalDelayMs && timingReferenceNormalMs == referenceNormalMs) return;
                normalDelay = normalDelayMs;
                timingReferenceNormalMs = referenceNormalMs;
                Changed();
            }
        }

        // An immutable, bounded UI snapshot. Event lists never escape through this
        // path; their note count was computed during background document validation.
        internal sealed class DocumentSummary
        {
            internal bool IsTimedSong { get; }
            internal int NormalDelayMs { get; }
            internal int TimingReferenceNormalMs { get; }
            internal int NativeMidiNoteCount { get; }
            internal int KeyboardNoteCount { get; }
            internal int KeyboardSkippedNoteCount { get; }
            internal int KeyboardAdaptationVersion { get; }
            internal int KeyboardRegisterChangedNoteCount { get; }
            internal int KeyboardMergedUnisonCount { get; }
            internal int KeyboardZeroLengthNoteCount { get; }

            internal DocumentSummary(bool timed, int normal, int reference, int nativeCount, int keyboardCount,
                int skipped, int adaptationVersion, int registerChanged, int merged, int zeroLength)
            {
                IsTimedSong = timed; NormalDelayMs = normal; TimingReferenceNormalMs = reference;
                NativeMidiNoteCount = nativeCount; KeyboardNoteCount = keyboardCount;
                KeyboardSkippedNoteCount = skipped; KeyboardAdaptationVersion = adaptationVersion;
                KeyboardRegisterChangedNoteCount = registerChanged;
                KeyboardMergedUnisonCount = merged; KeyboardZeroLengthNoteCount = zeroLength;
            }
        }

        internal static DocumentSummary CaptureDocumentSummary()
        {
            lock (Gate)
                return new DocumentSummary(timedNotes.Count > 0 || midiEvents.Count > 0, normalDelay,
                    timingReferenceNormalMs, nativeMidiNoteCount, timedNotes.Count, keyboardSkippedNoteCount,
                    keyboardAdaptationVersion, keyboardRegisterChangedNoteCount, keyboardMergedUnisonCount,
                    keyboardZeroLengthNoteCount);
        }

        private static void EnsureIdle()
        {
            if (!playbackTask.IsCompleted) throw new AutoplayerException("Сначала остановите воспроизведение.");
        }

        public static SongDocument CaptureDocument()
        {
            lock (Gate) return CaptureDocumentLocked(true);
        }

        // Imported event lists are privately owned and replaced atomically. The
        // background preparer clones them after this short snapshot lock is released.
        internal static SongDocument CaptureImportSnapshot(out long revision)
        {
            lock (Gate)
            {
                EnsureIdle(); revision = documentRevision;
                return CaptureDocumentLocked(false);
            }
        }

        // Reading the privately owned immutable event lists is allowed during
        // execution; view preparation clones them outside this short lock.
        internal static SongDocument CaptureViewSnapshot(out long revision)
        {
            lock (Gate) { revision = documentRevision; return CaptureDocumentLocked(false); }
        }

        private static SongDocument CaptureDocumentLocked(bool cloneEvents)
        {
            return new SongDocument
                {
                    MusicWorkspace = MusicWorkspaceState.CopyValidated(musicWorkspace),
                    ExecutionProfile = KeyboardExecutionProfile.CopyValidated(executionProfile),
                    MajesticSustain = MajesticSustainPlan3179.CopyValidated(majesticSustain),
                    Notes = currentNotation, NormalDelayMs = normalDelay, FastDelayMs = fastDelay,
                    SingleKeyHoldMs = hold, ChordInternalDelayMs = chordDelay, MaxNotesPerBurst = burstSize, BurstGapMs = burstGap,
                    Delays = Delays.Select(d => new SongDelay { Character = d.Character, Milliseconds = d.Time }).ToList(),
                    Mappings = CustomNotes.Select(m => new SongNoteMapping { From = m.Key.Character, To = m.Value.Character }).ToList(),
                    TimedNotes = cloneEvents ? timedNotes.Select(SongDocumentCodec.CloneTimedNote).ToList() : timedNotes,
                    MidiEvents = cloneEvents ? midiEvents.Select(SongDocumentCodec.CloneMidiEvent).ToList() : midiEvents,
                    MidiSourceName = midiSourceName, KeyboardSkippedNoteCount = keyboardSkippedNoteCount,
                    KeyboardOctaveOffset = keyboardOctaveOffset, MidiImportWarnings = new List<string>(midiImportWarnings),
                    KeyboardAdaptationVersion = keyboardAdaptationVersion,
                    KeyboardOctaveFoldedNoteCount = keyboardOctaveFoldedNoteCount,
                    KeyboardRegisterChangedNoteCount = keyboardRegisterChangedNoteCount,
                    KeyboardMergedUnisonCount = keyboardMergedUnisonCount,
                    KeyboardZeroLengthNoteCount = keyboardZeroLengthNoteCount,
                    DurationMs = timedDurationMs, TimingReferenceNormalMs = timingReferenceNormalMs
                };
        }

        /// <summary>Capture an editor selection without discarding an imported MIDI timeline.</summary>
        public static SongDocument CaptureSelection(int sourceStart, int length)
        {
            SongDocument document = CaptureDocument();
            if (sourceStart < 0 || length <= 0 || sourceStart > document.Notes.Length - length)
                throw new ArgumentOutOfRangeException(nameof(sourceStart), "Укажите непустое выделение в тексте нот.");
            if (sourceStart == 0 && length == document.Notes.Length) return document;
            if (document.TimedNotes.Count == 0)
            {
                document.Notes = document.Notes.Substring(sourceStart, length);
                return SongDocumentCodec.Prepare(document).Document;
            }

            PreparedSongDocument prepared = SongDocumentCodec.Prepare(document);
            List<IGrouping<double, TimedNoteEvent>> groups = document.TimedNotes.GroupBy(n => n.StartMs).ToList();
            List<TimedNoteEvent> selected = new List<TimedNoteEvent>();
            int selectionEnd = sourceStart + length;
            for (int i = 0; i < groups.Count; i++)
            {
                int start = prepared.Parsed.Starts[i], end = start + prepared.Parsed.Lengths[i];
                if (start < selectionEnd && end > sourceStart)
                    selected.AddRange(groups[i].Select(SongDocumentCodec.CloneTimedNote));
            }
            if (selected.Count == 0) throw new AutoplayerException("В выделении нет нот для воспроизведения.");
            double firstStart = selected[0].StartMs;
            double lastStart = selected.Max(n => n.StartMs);
            double originalDuration = document.DurationMs;
            foreach (TimedNoteEvent note in selected) note.StartMs -= firstStart;
            document.TimedNotes = selected;
            document.DurationMs = selected.Max(n => n.StartMs + n.DurationMs);
            document.Notes = SongDocumentCodec.BuildTimedNotation(selected);
            if (document.MidiEvents.Count > 0)
            {
                double nativeEnd;
                document.MidiEvents = SelectMidiAttacks(document.MidiEvents, firstStart, lastStart,
                    originalDuration, out nativeEnd);
                document.DurationMs = Math.Max(document.DurationMs, nativeEnd - firstStart);
            }
            return SongDocumentCodec.Prepare(document).Document;
        }

        private static List<TimedMidiEvent> SelectMidiAttacks(List<TimedMidiEvent> source, double firstStart,
            double lastStart, double originalDuration, out double selectedEnd)
        {
            Dictionary<int, Queue<bool>> active = new Dictionary<int, Queue<bool>>();
            Dictionary<int, int> initialState = new Dictionary<int, int>();
            HashSet<int> contextualState = new HashSet<int>();
            HashSet<TimedMidiEvent> selectedNotes = new HashSet<TimedMidiEvent>();
            bool[] pedal = new bool[16], waitingForPedal = new bool[16];
            selectedEnd = firstStart;
            for (int messageIndex = 0; messageIndex < source.Count; messageIndex++)
            {
                TimedMidiEvent message = source[messageIndex];
                int type = message.Status & 0xf0, channel = message.Status & 15;
                if (message.TimeMs < firstStart && (type == 0xb0 || type == 0xc0 || type == 0xd0 || type == 0xe0))
                {
                    // Bank/program and RPN/NRPN sequences depend on preceding messages.
                    // Keep those sequences, while ordinary controller sweeps only need their last value.
                    bool contextual = type == 0xc0 || (type == 0xb0 && (message.Data1 == 0 || message.Data1 == 32
                        || message.Data1 == 6 || message.Data1 == 38 || (message.Data1 >= 96 && message.Data1 <= 101)
                        || message.Data1 == 121));
                    if (contextual) contextualState.Add(messageIndex);
                    else initialState[(message.Status << 8) | (type == 0xb0 ? message.Data1 : 0)] = messageIndex;
                }
                if (type == 0xb0 && message.Data1 == 64)
                {
                    pedal[channel] = message.Data2 >= 64;
                    if (!pedal[channel] && waitingForPedal[channel])
                    { selectedEnd = Math.Max(selectedEnd, message.TimeMs); waitingForPedal[channel] = false; }
                }
                else if (type == 0xb0 && message.Data1 == 120 && waitingForPedal[channel])
                { selectedEnd = Math.Max(selectedEnd, message.TimeMs); waitingForPedal[channel] = false; }
                if (type != 0x80 && type != 0x90) continue;
                int key = (channel << 8) | message.Data1;
                Queue<bool> voices;
                if (!active.TryGetValue(key, out voices)) { voices = new Queue<bool>(); active.Add(key, voices); }
                if (type == 0x90 && message.Data2 > 0)
                {
                    bool selected = message.TimeMs >= firstStart && message.TimeMs <= lastStart;
                    voices.Enqueue(selected);
                    if (selected) { selectedNotes.Add(message); selectedEnd = Math.Max(selectedEnd, message.TimeMs); }
                }
                else if (voices.Count > 0 && voices.Dequeue())
                {
                    selectedNotes.Add(message); selectedEnd = Math.Max(selectedEnd, message.TimeMs);
                    if (pedal[channel]) waitingForPedal[channel] = true;
                }
            }
            if (waitingForPedal.Any(value => value) || active.Values.Any(queue => queue.Any(value => value)))
                selectedEnd = Math.Max(selectedEnd, originalDuration);
            List<TimedMidiEvent> result = new List<TimedMidiEvent>();
            foreach (int stateIndex in contextualState.Concat(initialState.Values).Distinct().OrderBy(index => index))
            {
                TimedMidiEvent state = source[stateIndex];
                TimedMidiEvent copied = SongDocumentCodec.CloneMidiEvent(state); copied.TimeMs = 0; result.Add(copied);
            }
            foreach (TimedMidiEvent message in source)
            {
                int type = message.Status & 0xf0;
                bool noteMessage = type == 0x80 || type == 0x90;
                if (noteMessage ? selectedNotes.Contains(message) : message.TimeMs >= firstStart && message.TimeMs <= selectedEnd)
                {
                    TimedMidiEvent copied = SongDocumentCodec.CloneMidiEvent(message); copied.TimeMs -= firstStart; result.Add(copied);
                }
            }
            return result;
        }

        public static void RestoreDocument(SongDocument document)
        {
            RestorePreparedDocument(KeyboardMidiAdapter.PrepareSavedProjection(document));
        }

        // Ownership transfer of a validated, independently prepared document. No caller
        // may mutate its lists after commit. Import preparation does all expensive work
        // before this short lock and checks the captured revision here atomically.
        internal static void RestorePreparedDocument(PreparedSongDocument prepared, long? expectedRevision = null)
        {
            if (prepared == null) throw new ArgumentNullException(nameof(prepared));
            lock (Gate)
            {
                EnsureIdle();
                if (expectedRevision.HasValue && expectedRevision.Value != documentRevision)
                    throw new OperationCanceledException("Текущая композиция изменилась во время подготовки импорта.");
                SongDocument value = prepared.Document;
                musicWorkspace = value.MusicWorkspace;
                executionProfile = value.ExecutionProfile;
                majesticSustain = value.MajesticSustain;
                currentNotation = value.Notes;
                Song = prepared.Parsed.Entries;
                SongEntryStart = prepared.Parsed.Starts;
                SongEntryLength = prepared.Parsed.Lengths;
                Delays = prepared.Delays;
                CustomNotes = prepared.Mappings;
                normalDelay = value.NormalDelayMs; fastDelay = value.FastDelayMs;
                hold = value.SingleKeyHoldMs; chordDelay = value.ChordInternalDelayMs;
                burstSize = value.MaxNotesPerBurst; burstGap = value.BurstGapMs;
                timedNotes = value.TimedNotes;
                midiEvents = value.MidiEvents;
                nativeMidiNoteCount = prepared.NativeMidiNoteCount;
                midiSourceName = value.MidiSourceName;
                keyboardSkippedNoteCount = value.KeyboardSkippedNoteCount;
                keyboardOctaveOffset = value.KeyboardOctaveOffset;
                keyboardAdaptationVersion = value.KeyboardAdaptationVersion;
                keyboardOctaveFoldedNoteCount = value.KeyboardOctaveFoldedNoteCount;
                keyboardRegisterChangedNoteCount = value.KeyboardRegisterChangedNoteCount;
                keyboardMergedUnisonCount = value.KeyboardMergedUnisonCount;
                keyboardZeroLengthNoteCount = value.KeyboardZeroLengthNoteCount;
                midiImportWarnings = value.MidiImportWarnings;
                hasPlayableSong = Song.Any(n => n is Note || n is MultiNote);
                timedDurationMs = value.DurationMs;
                timingReferenceNormalMs = value.TimingReferenceNormalMs;
                Changed();
            }
            Notify(AddingNoteFinished);
        }

        public static void ReplaceSongFromString(string rawNotes)
        {
            SongDocument document = CaptureDocument();
            if ((document.TimedNotes.Count > 0 || document.MidiEvents.Count > 0) && rawNotes == document.Notes)
            {
                // Re-applying customization does not discard an unchanged MIDI timeline.
                RestoreDocument(document);
                return;
            }
            document.Notes = rawNotes;
            document.TimedNotes.Clear();
            document.MidiEvents.Clear();
            ClearMidiMetadata(document);
            document.DurationMs = 0;
            document.TimingReferenceNormalMs = document.NormalDelayMs;
            try { RestoreDocument(document); }
            catch (AutoplayerNoteCreationFailedException) { Notify(AddingNotesFailed); throw; }
        }

        public static void AddNotesFromString(string rawNotes)
        {
            if (rawNotes == null) throw new ArgumentNullException(nameof(rawNotes));
            if (IsTimedSong)
            {
                SongDocument addition = CaptureDocument();
                addition.Notes = rawNotes;
                addition.TimedNotes.Clear();
                addition.MidiEvents.Clear();
                ClearMidiMetadata(addition);
                addition.DurationMs = 0;
                double duration;
                List<TimedNoteEvent> converted = SongDocumentCodec.ToTimedNotes(addition, out duration);
                LoadTimedSong(converted, true, duration);
                return;
            }
            ReplaceSongFromString(CurrentNotation + rawNotes);
        }

        public static void AddNoteFromChar(char note, int sourceIndex) { AddNotesFromString(note.ToString()); }
        public static void ClearAllNotes()
        {
            SongDocument document = CaptureDocument();
            document.Notes = ""; document.TimedNotes.Clear(); document.MidiEvents.Clear();
            document.DurationMs = 0; document.TimingReferenceNormalMs = document.NormalDelayMs;
            ClearMidiMetadata(document);
            RestoreDocument(document); Notify(NotesCleared);
        }

        internal static void ClearMidiMetadata(SongDocument document)
        {
            document.MusicWorkspace = null;
            document.MidiSourceName = ""; document.KeyboardSkippedNoteCount = 0;
            document.KeyboardOctaveOffset = 0; document.MidiImportWarnings.Clear();
            document.KeyboardAdaptationVersion = 0;
            document.KeyboardOctaveFoldedNoteCount = 0;
            document.KeyboardRegisterChangedNoteCount = 0;
            document.KeyboardMergedUnisonCount = 0;
            document.KeyboardZeroLengthNoteCount = 0;
        }

        public static void LoadTimedSong(IEnumerable<TimedNoteEvent> notes, bool append = false, double? durationMs = null,
            IEnumerable<TimedMidiEvent> midiEvents = null)
        {
            RestoreDocument(BuildTimedSongDocument(CaptureDocument(), notes, append, durationMs, midiEvents));
        }

        // Pure preparation for a caller-owned document; no active application state is changed.
        internal static SongDocument BuildTimedSongDocument(SongDocument document, IEnumerable<TimedNoteEvent> notes,
            bool append = false, double? durationMs = null, IEnumerable<TimedMidiEvent> midiEvents = null)
        {
            if (document == null) throw new ArgumentNullException(nameof(document));
            if (notes == null) throw new ArgumentNullException(nameof(notes));
            if (append) document.MusicWorkspace = null;
            List<TimedNoteEvent> incoming = notes.Select(SongDocumentCodec.CloneTimedNote).ToList();
            List<TimedMidiEvent> incomingMidi = midiEvents == null ? new List<TimedMidiEvent>() : midiEvents.Select(SongDocumentCodec.CloneMidiEvent).ToList();
            double incomingDuration = durationMs ?? Math.Max(incoming.Count == 0 ? 0 : incoming.Max(n => n.StartMs + n.DurationMs),
                incomingMidi.Count == 0 ? 0 : incomingMidi.Max(e => e.TimeMs));
            List<TimedNoteEvent> combined = new List<TimedNoteEvent>();
            List<TimedMidiEvent> combinedMidi = new List<TimedMidiEvent>();
            double offset = 0;
            if (append && (!string.IsNullOrWhiteSpace(document.Notes) || document.MidiEvents.Count > 0))
            {
                if (document.TimedNotes.Count > 0 || document.MidiEvents.Count > 0)
                {
                    double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
                    foreach (TimedNoteEvent note in document.TimedNotes)
                    {
                        TimedNoteEvent copied = SongDocumentCodec.CloneTimedNote(note);
                        copied.StartMs *= scale; copied.DurationMs *= scale;
                        combined.Add(copied);
                    }
                    offset = document.DurationMs * scale;
                }
                else combined = SongDocumentCodec.ToTimedNotes(document, out offset);
                if (document.MidiEvents.Count > 0 || incomingMidi.Count > 0)
                {
                    combinedMidi.AddRange(PlaybackTimeline.Create(SongDocumentCodec.Prepare(document)).MidiEvents.Select(SongDocumentCodec.CloneMidiEvent));
                    combinedMidi.AddRange(MidiPlaybackState.Cleanup(offset));
                    combinedMidi.AddRange(MidiPlaybackState.Initialize(offset));
                    const string boundaryWarning = "Между добавленными партиями сброшены педаль, инструменты и контроллеры MIDI.";
                    if (!document.MidiImportWarnings.Contains(boundaryWarning)) document.MidiImportWarnings.Add(boundaryWarning);
                }
            }
            else ClearMidiMetadata(document);
            if (combinedMidi.Count > 0 && incomingMidi.Count == 0)
                incomingMidi = CreateMidiEvents(incoming);
            foreach (TimedNoteEvent note in incoming) note.StartMs += offset;
            foreach (TimedMidiEvent message in incomingMidi) message.TimeMs += offset;
            combined.AddRange(incoming);
            combinedMidi.AddRange(incomingMidi);
            document.TimedNotes = combined.OrderBy(n => n.StartMs).ThenBy(n => n.MidiNoteNumber).ToList();
            document.MidiEvents = combinedMidi.OrderBy(e => e.TimeMs).ToList();
            document.DurationMs = offset + incomingDuration;
            document.TimingReferenceNormalMs = document.NormalDelayMs;
            document.Notes = SongDocumentCodec.BuildTimedNotation(document.TimedNotes);
            return document;
        }

        private static List<TimedMidiEvent> CreateMidiEvents(IEnumerable<TimedNoteEvent> notes)
        {
            List<TimedMidiEvent> result = new List<TimedMidiEvent>();
            foreach (TimedNoteEvent note in notes)
            {
                result.Add(new TimedMidiEvent { TimeMs = note.StartMs, Status = 0x90, Data1 = note.MidiNoteNumber, Data2 = note.Velocity });
                result.Add(new TimedMidiEvent { TimeMs = note.StartMs + note.DurationMs, Status = 0x80, Data1 = note.MidiNoteNumber, Data2 = 0 });
            }
            return result.OrderBy(e => e.TimeMs).ThenBy(e => e.Status == 0x80 ? 0 : 1).ToList();
        }

        public static KeyboardTimingAnalysis AnalyzeKeyboardTiming()
        { return AnalyzeKeyboardTimingAsync().GetAwaiter().GetResult(); }

        public static KeyboardTimingAnalysis ApplyAutomaticKeyboardTiming()
        { return ApplyAutomaticKeyboardTimingAsync().GetAwaiter().GetResult(); }

        public static Task<KeyboardTimingAnalysis> AnalyzeKeyboardTimingAsync(CancellationToken cancellation = default(CancellationToken))
        { return AnalyzeSnapshotAsync(false, cancellation); }

        public static Task<KeyboardTimingAnalysis> ApplyAutomaticKeyboardTimingAsync(CancellationToken cancellation = default(CancellationToken))
        { return AnalyzeSnapshotAsync(true, cancellation); }

        private static Task<KeyboardTimingAnalysis> AnalyzeSnapshotAsync(bool apply, CancellationToken cancellation)
        {
            cancellation.ThrowIfCancellationRequested();
            SongDocument snapshot;
            bool automatic;
            KeyboardPlaybackMode mode;
            long revision;
            PreparedSongDocument reusableDocument; KeyboardPlaybackPlan reusablePlan;
            lock (Gate)
            {
                cancellation.ThrowIfCancellationRequested();
                EnsureIdle();
                snapshot = CaptureDocumentLocked(false);
                automatic = apply || autoTuneKeyboard; mode = keyboardMode; revision = documentRevision;
                reusableDocument = cachedPlaybackRevision == revision ? cachedPlaybackDocument : null;
                // The prepared document is independent of automatic/manual scheduling,
                // but a manual plan cannot satisfy an automatic preflight request.
                reusablePlan = cachedPlaybackRevision == revision && automatic == autoTuneKeyboard ? cachedPlaybackPlan : null;
            }
            return Task.Run(() =>
            {
                cancellation.ThrowIfCancellationRequested();
                PreparedSongDocument prepared = reusableDocument ?? SongDocumentCodec.Prepare(snapshot);
                cancellation.ThrowIfCancellationRequested();
                KeyboardPlaybackPlan plan = reusablePlan ?? KeyboardPlaybackPlan.Create(
                    PlaybackTimeline.Create(prepared, false, cancellation), prepared.Document, automatic, mode, cancellation);
                KeyboardTimingAnalysis analysis = plan.Analysis;
                cancellation.ThrowIfCancellationRequested();
                if (apply && analysis.IsOverloaded) throw new AutoplayerException(analysis.Summary);
                bool timingChanged = apply && (snapshot.SingleKeyHoldMs != analysis.HoldMs
                    || snapshot.ChordInternalDelayMs != analysis.ModifierLeadMs
                    || snapshot.MaxNotesPerBurst != analysis.MaxNotesPerBurst || snapshot.BurstGapMs != analysis.BurstGapMs);
                if (timingChanged)
                {
                    // Manual notation uses SingleKeyHoldMs in its timeline. Rebuild
                    // against the settings that will be committed, outside Gate,
                    // without changing a prepared document shared by another task.
                    snapshot.SingleKeyHoldMs = analysis.HoldMs; snapshot.ChordInternalDelayMs = analysis.ModifierLeadMs;
                    snapshot.MaxNotesPerBurst = analysis.MaxNotesPerBurst; snapshot.BurstGapMs = analysis.BurstGapMs;
                    prepared = SongDocumentCodec.Prepare(snapshot);
                    cancellation.ThrowIfCancellationRequested();
                    plan = KeyboardPlaybackPlan.Create(PlaybackTimeline.Create(prepared, false, cancellation),
                        prepared.Document, automatic, mode, cancellation);
                    analysis = plan.Analysis;
                }
                cancellation.ThrowIfCancellationRequested();
                lock (Gate)
                {
                    cancellation.ThrowIfCancellationRequested();
                    EnsureIdle();
                    if (revision != documentRevision)
                        throw new OperationCanceledException("Партия или настройки изменились во время анализа.");
                    if (apply && analysis.IsOverloaded) throw new AutoplayerException(analysis.Summary);
                    if (apply && (timingChanged || !autoTuneKeyboard))
                    {
                        autoTuneKeyboard = true;
                        hold = snapshot.SingleKeyHoldMs; chordDelay = snapshot.ChordInternalDelayMs;
                        burstSize = snapshot.MaxNotesPerBurst; burstGap = snapshot.BurstGapMs;
                        Changed();
                    }
                    if (!analysis.IsOverloaded) { cachedPlaybackDocument = prepared; cachedPlaybackPlan = plan; cachedPlaybackRevision = documentRevision; }
                    LastTimingAnalysis = analysis;
                }
                return analysis;
            }, cancellation);
        }

        public static bool CheckDelayExists(char character) { lock (Gate) return Delays.Any(d => d.Character == character); }
        public static void AddDelay(char character, int time)
        {
            SongNotationParser.ValidateDelay(character, time);
            lock (Gate) { EnsureIdle(); if (CheckDelayExists(character)) throw new AutoplayerCustomDelayException("Такая задержка уже существует."); Delays.Add(new Delay(character, time)); Changed(); }
        }
        public static void RemoveDelay(char character)
        {
            lock (Gate) { EnsureIdle(); if (Delays.RemoveAll(d => d.Character == character) == 0) throw new AutoplayerCustomDelayException("Задержка не найдена."); Changed(); }
        }
        public static void ChangeDelay(char character, int newTime)
        {
            SongNotationParser.ValidateDelay(character, newTime);
            lock (Gate) { EnsureIdle(); Delay delay = Delays.Find(d => d.Character == character); if (delay == null) throw new AutoplayerCustomDelayException("Задержка не найдена."); delay.Time = newTime; Changed(); }
        }
        public static void ResetDelays() { lock (Gate) { EnsureIdle(); Delays.Clear(); Changed(); } }
        public static bool CheckNoteExists(Note note) { lock (Gate) return CustomNotes.ContainsKey(note); }
        public static bool CheckNoteExists(Note note, Note replacement)
        {
            lock (Gate) { Note existing; return CustomNotes.TryGetValue(note, out existing) && existing.Equals(replacement); }
        }
        public static void AddNote(Note note, Note replacement)
        {
            if (note == null || replacement == null) throw new AutoplayerCustomNoteException("Укажите обе ноты.");
            lock (Gate) { EnsureIdle(); if (CustomNotes.ContainsKey(note)) throw new AutoplayerCustomNoteException("Такая замена уже существует."); CustomNotes.Add(note, replacement); Changed(); }
        }
        public static void ChangeNote(Note note, Note replacement)
        {
            if (note == null || replacement == null) throw new AutoplayerCustomNoteException("Укажите обе ноты.");
            lock (Gate) { EnsureIdle(); if (!CustomNotes.ContainsKey(note)) throw new AutoplayerCustomNoteException("Замена не найдена."); CustomNotes[note] = replacement; Changed(); }
        }
        public static void RemoveNote(Note note)
        {
            lock (Gate) { EnsureIdle(); if (!CustomNotes.Remove(note)) throw new AutoplayerCustomNoteException("Замена не найдена."); Changed(); }
        }
        public static void ResetNotes() { lock (Gate) { EnsureIdle(); CustomNotes.Clear(); Changed(); } }
        public static Note ResolveNote(Note note) { lock (Gate) { Note mapped; return CustomNotes.TryGetValue(note, out mapped) ? mapped : note; } }

        public static Task StartPlaybackAsync(bool? sendKeyboardInput = null)
        {
            lock (Gate)
            {
                if (!playbackTask.IsCompleted) return playbackTask;
                if (!hasPlayableSong) throw new AutoplayerException("Нет нот для воспроизведения.");
                // Only take a small immutable snapshot here. Parsing, timeline building,
                // sorting and capacity checks all run off the UI thread.
                return StartSnapshotAsync(CaptureDocumentLocked(false), Loop, null);
            }
        }

        // Gate is held until playbackTask is assigned, including during preparation.
        private static Task StartPreparedAsync(PreparedSongDocument prepared, bool repeat)
        { return StartSnapshotAsync(prepared.Document, repeat, prepared); }

        private static Task StartSnapshotAsync(SongDocument snapshot, bool repeat, PreparedSongDocument alreadyPrepared)
        {
            playbackCancellation = new CancellationTokenSource();
            CancellationTokenSource cancellation = playbackCancellation;
            var stopSignal = new PlaybackStopSignal3175();
            playbackStopSignal3175 = stopSignal;
            IKeyboardSink sink = keyboardSink;
            Func<bool> focus = FocusValidator;
            Func<bool> pauseForOwnerFocus = PauseForOwnerFocus31710;
            bool automatic = autoTuneKeyboard;
            KeyboardPlaybackMode mode = keyboardMode;
            long revision = documentRevision;
            PreparedSongDocument reuseDocument = cachedPlaybackRevision == revision ? cachedPlaybackDocument : null;
            KeyboardPlaybackPlan reusePlan = cachedPlaybackRevision == revision ? cachedPlaybackPlan : null;
            GameAudioPlaybackRecording3173 audioRecording = pendingAudioRecording3173;
            pendingAudioRecording3173 = null;
            stopRequested = false; preparingPlayback = true;
            playbackTask = Task.Factory.StartNew(() =>
            {
                bool stopped = false;
                AutoplayerException playbackError = null;
                PlaybackEngine engine = null;
                PlaybackWorkerScheduling scheduling = null;
                var preparation = Stopwatch.StartNew();
                var report = new PlaybackRunReport { StartedUtc = DateTime.UtcNow.ToString("O"),
                    SourceName = snapshot.MidiSourceName, DocumentRevision = revision, Environment = Environment.OSVersion + "; CLR " + Environment.Version,
                    Profile = KeyboardExecutionProfile.CopyValidated(snapshot.ExecutionProfile), UsedPreparedCache = reuseDocument != null && alreadyPrepared == null };
                try
                {
                    cancellation.Token.ThrowIfCancellationRequested();
                    PreparedSongDocument prepared = alreadyPrepared ?? reuseDocument ?? SongDocumentCodec.Prepare(snapshot);
                    cancellation.Token.ThrowIfCancellationRequested();
                    // Optional observers are captured for this playback session.
                    // The Studio reads its note state by position and does not
                    // subscribe to per-voice callbacks. Do not schedule tens of
                    // thousands of no-op voice starts/ends on the keyboard worker.
                    engine = new PlaybackEngine(prepared, sink, true, focus, cancellation.Token,
                        NotePlaying == null ? (Action<int>)null : NotifyNote,
                        TimedNoteStarted == null ? (Action<TimedNoteEvent>)null : NotifyTimedStart,
                        TimedNoteEnded == null ? (Action<TimedNoteEvent>)null : NotifyTimedEnd,
                        null, PlaybackOutputRoute.Keyboard,
                        null, -1, automatic, null, mode, alreadyPrepared == null ? reusePlan : null, pauseForOwnerFocus);
                    if (audioRecording != null)
                    {
                        audioRecording.BeginAsync(cancellation.Token).GetAwaiter().GetResult();
                        engine.AcousticTrace = audioRecording.Trace;
                        cancellation.Token.ThrowIfCancellationRequested();
                    }
                    lock (Gate)
                    {
                        cancellation.Token.ThrowIfCancellationRequested();
                        if (documentRevision != revision)
                        { stopSignal.Record(PlaybackStopCause3175.DocumentChanged); throw new OperationCanceledException(); }
                        LastTimingAnalysis = engine.TimingAnalysis;
                        if (alreadyPrepared == null) { cachedPlaybackDocument = prepared; cachedPlaybackPlan = engine.PreparedKeyboardPlan; cachedPlaybackRevision = revision; }
                        Volatile.Write(ref activePlaybackEngine, engine);
                        report.PreparationMs = preparation.Elapsed.TotalMilliseconds;
                        preparingPlayback = false;
                    }
                    // A scope owned by this new worker lasts only for real playback.
                    // Blocking here keeps AVRT setup/cleanup on the same owner thread;
                    // the production monotonic waits themselves are synchronous.
                    scheduling = new PlaybackWorkerScheduling();
                    report.Scheduling = scheduling.Report;
                    engine.RunAsync(repeat).GetAwaiter().GetResult();
                }
                catch (OperationCanceledException) { stopped = true; }
                catch (Exception error)
                {
                    stopped = true;
                    playbackError = error as AutoplayerException ?? new AutoplayerException("Ошибка воспроизведения: " + error.Message, error);
                }
                finally
                {
                    if (engine != null) engine.ReleaseAll();
                    if (scheduling != null) scheduling.Dispose();
                    LastPlaybackLatenessMs = engine == null ? 0 : engine.MaximumObservedLatenessMs;
                    report.FinishedUtc = DateTime.UtcNow.ToString("O");
                    report.Status = playbackError != null ? "error" : stopped ? "stopped" : "completed";
                    PlaybackStopCause3175 stopCause = playbackError is AutoplayerTargetNotFoundException
                        ? PlaybackStopCause3175.FocusLost : playbackError != null ? PlaybackStopCause3175.PlaybackError
                        : stopped ? stopSignal.CancellationCause : PlaybackStopCause3175.None;
                    report.StopCause = PlaybackStopSignal3175.Code(stopCause);
                    report.Reason = playbackError != null ? playbackError.Message
                        : stopped ? PlaybackStopSignal3175.Description(stopCause) : "Партия завершена.";
                    report.InputTrace = engine == null ? null : engine.CaptureInputTrace3175();
                    report.PositionMs = engine == null ? 0 : engine.PositionMs;
                    report.DurationMs = engine == null ? 0 : engine.DurationMs;
                    report.MaximumLatenessMs = LastPlaybackLatenessMs;
                    report.MaximumKeyboardLatenessMs = engine == null ? 0 : engine.MaximumKeyboardLatenessMs;
                    report.TimingBackend = engine == null ? "" : engine.TimingBackend;
                    report.UsesPreciseWaits = engine != null && engine.UsesPreciseWaits;
                    report.KeepsTimerResolutionWhenOccluded = engine != null && engine.KeepsTimerResolutionWhenOccluded;
                    report.AttackDelays = engine == null ? new List<PlaybackDelaySample>() : engine.CaptureDelayTrace();
                    report.RecordedDelayCount = engine == null ? 0 : engine.RecordedDelayCount;
                    report.Timing = engine == null ? null : engine.TimingAnalysis;
                    report.PlannedAttacksPerPass = report.Timing == null ? 0 : report.Timing.PhysicalNoteCount;
                    report.SentAttacks = engine == null ? 0 : engine.SentAttackCount;
                    if (engine != null && engine.DispatchFailed) report.Evidence = "Учтены успешно завершённые отправки. Сбой мог частично отправить последнюю группу; её полнота и звук игры не подтверждены.";
                    report.CompletedPasses = engine == null ? 0 : engine.CompletedPasses;
                    report.Recoveries = engine == null ? 0 : engine.KeyboardRecoveryCount;
                    report.CompletedRecoveries = engine == null ? 0 : engine.CompletedKeyboardRecoveryCount;
                    report.StableInputPauseCount = engine == null ? 0 : engine.StableInputPauseCount;
                    report.StableInputTotalPauseMs = engine == null ? 0 : engine.StableInputTotalPauseMs;
                    report.StableInputMaxPauseMs = engine == null ? 0 : engine.StableInputMaxPauseMs;
                    LastPlaybackReport = report;
                    Volatile.Write(ref activePlaybackEngine, null);
                    stopRequested = true;
                    lock (Gate)
                    {
                        preparingPlayback = false;
                        if (ReferenceEquals(playbackCancellation, cancellation))
                        { playbackCancellation = null; playbackStopSignal3175 = null; }
                    }
                    cancellation.Dispose();
                    if (audioRecording != null) audioRecording.PlaybackFinished(report);
                }
                var diagnostics = PlaybackDiagnosticsCompleted;
                if (diagnostics != null)
                    foreach (Action<PlaybackRunReport> handler in diagnostics.GetInvocationList())
                        try { handler(report); } catch (Exception error) { Trace.TraceError(error.ToString()); }
                if (playbackError != null) NotifyException(playbackError);
                Notify(stopped ? SongWasStopped : SongFinishedPlaying);
            }, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
            return playbackTask;
        }

        public static void StopSong()
        { StopSong(PlaybackStopCause3175.UnspecifiedCancellation); }
        internal static void StopSong(PlaybackStopCause3175 cause)
        {
            lock (Gate)
            {
                stopRequested = true;
                if (playbackCancellation != null)
                { playbackStopSignal3175?.Record(cause); playbackCancellation.Cancel(); }
            }
        }
        public static async Task StopPlaybackAsync()
        {
            Task task;
            lock (Gate) { StopSong(); task = playbackTask; }
            await task.ConfigureAwait(false);
        }
        public static void PlaySong() { StartPlaybackAsync().GetAwaiter().GetResult(); }
        // Kept for INote's old public surface; speed state now belongs to each playback session.
        public static void ChangeSpeed(bool changeToFast) { }

        internal static void PlayEntrySynchronously(INote entry)
        {
            Task task;
            lock (Gate)
            {
                EnsureIdle();
                PreparedSongDocument prepared = SongDocumentCodec.Prepare(CaptureDocument());
                prepared.Document.TimedNotes.Clear();
                prepared.Document.MidiEvents.Clear();
                prepared.Parsed = new ParsedSong();
                prepared.Parsed.Add(entry, 0, 1);
                task = StartPreparedAsync(prepared, false);
            }
            task.GetAwaiter().GetResult();
        }

        public static void SaveSong(string path)
        {
            SongDocumentCodec.SaveAtomic(path, CaptureDocument());
            Notify(SaveCompleted);
        }
        public static void LoadSong(string path)
        {
            try { RestoreDocument(SongDocumentCodec.Load(path)); Notify(LoadCompleted); }
            catch (Exception error)
            {
                Notify(LoadFailed);
                if (error is AutoplayerLoadFailedException) throw;
                throw new AutoplayerLoadFailedException("Не удалось загрузить песню: " + error.Message, error);
            }
        }

        private static void Notify(AutoplayerEvent handlers)
        {
            if (handlers == null) return;
            foreach (AutoplayerEvent handler in handlers.GetInvocationList())
                try { handler(); } catch (Exception error) { Trace.TraceError(error.ToString()); }
        }
        private static void NotifyNote(int index)
        {
            AutoplayerNoteIndexEvent handlers = NotePlaying;
            if (handlers == null) return;
            foreach (AutoplayerNoteIndexEvent handler in handlers.GetInvocationList())
                try { handler(index); } catch (Exception error) { Trace.TraceError(error.ToString()); }
        }
        private static void NotifyException(AutoplayerException error)
        {
            AutoplayerExceptionEvent handlers = SongWasInteruptedByException;
            if (handlers == null) return;
            foreach (AutoplayerExceptionEvent handler in handlers.GetInvocationList())
                try { handler(error); } catch (Exception observerError) { Trace.TraceError(observerError.ToString()); }
        }
        private static void NotifyTimedStart(TimedNoteEvent note) { NotifyTimed(TimedNoteStarted, note); }
        private static void NotifyTimedEnd(TimedNoteEvent note) { NotifyTimed(TimedNoteEnded, note); }
        private static void NotifyMidi(TimedMidiEvent message)
        {
            Action<TimedMidiEvent> handlers = MidiEventPlaying;
            if (handlers == null) return;
            foreach (Action<TimedMidiEvent> handler in handlers.GetInvocationList())
                try { handler(SongDocumentCodec.CloneMidiEvent(message)); } catch (Exception error) { Trace.TraceError(error.ToString()); }
        }
        private static void NotifyTimed(Action<TimedNoteEvent> handlers, TimedNoteEvent note)
        {
            if (handlers == null) return;
            foreach (Action<TimedNoteEvent> handler in handlers.GetInvocationList())
                try { handler(SongDocumentCodec.CloneTimedNote(note)); } catch (Exception error) { Trace.TraceError(error.ToString()); }
        }
    }
}
