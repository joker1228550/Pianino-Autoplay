using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Threading;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    public enum KeyboardPlaybackMode { PreserveTempo = 0, ReliableInput = 1 }

    public sealed class KeyboardTimingAnalysis
    {
        public KeyboardPlaybackMode PlaybackMode { get; internal set; }
        public bool PreservesTempo { get { return AutomaticTempoScale == 1; } }
        public double DispatchHeadroomMs { get; internal set; }
        public int TimerJitterBudgetMs { get; internal set; } = 2;
        public string ExecutionProfileName { get; internal set; } = "";
        public double EstimatedDispatchLatenessMs { get; internal set; }
        public bool DispatchFeasibilityVerified { get; internal set; }
        public int HoldMs { get; internal set; }
        public int ModifierLeadMs { get; internal set; }
        public int KeyGapMs { get; internal set; }
        public int MaxNotesPerBurst { get; internal set; }
        public int BurstGapMs { get; internal set; }
        public double MaxOnsetLatenessMs { get; internal set; }
        public int SharedKeyConflictCount { get; internal set; }
        public int ProjectedNoteCount { get; internal set; }
        public int PhysicalNoteCount { get; internal set; }
        public double AutomaticTempoScale { get; internal set; } = 1;
        public double EffectiveTempoPercent { get; internal set; } = 100;
        public bool IsOverloaded { get; internal set; }
        public string Summary { get; internal set; }
    }

    internal sealed class PlaybackVoice
    {
        internal int Id, SongIndex;
        // Local source preview only. Keyboard schedules leave these at piano/false.
        internal int Program;
        internal bool Percussion;
        internal Note Key;
        internal TimedNoteEvent Event;
    }

    internal sealed class PlaybackMarker
    {
        internal int SongIndex;
        internal double TimeMs;
    }

    internal sealed class PlaybackTimeline
    {
        internal readonly List<PlaybackVoice> Voices = new List<PlaybackVoice>();
        internal readonly List<PlaybackMarker> Markers = new List<PlaybackMarker>();
        internal readonly List<TimedMidiEvent> MidiEvents = new List<TimedMidiEvent>();
        internal double DurationMs;
        internal bool HasOriginalMidi;

        // Build a disposable keyboard schedule without changing the saved song or
        // its original MIDI messages. Native events are not executed on this path.
        internal PlaybackTimeline ScaleForKeyboard(double scale)
        {
            PlaybackTimeline result = new PlaybackTimeline
            { DurationMs = DurationMs * scale, HasOriginalMidi = HasOriginalMidi };
            foreach (PlaybackMarker marker in Markers)
                result.Markers.Add(new PlaybackMarker { SongIndex = marker.SongIndex, TimeMs = marker.TimeMs * scale });
            foreach (PlaybackVoice voice in Voices)
            {
                TimedNoteEvent note = SongDocumentCodec.CloneTimedNote(voice.Event);
                note.StartMs *= scale;
                note.DurationMs *= scale;
                result.Voices.Add(new PlaybackVoice { Id = voice.Id, SongIndex = voice.SongIndex, Key = voice.Key, Event = note,
                    Program = voice.Program, Percussion = voice.Percussion });
            }
            return result;
        }

        internal static PlaybackTimeline Create(PreparedSongDocument prepared, bool includeMidiEvents = true,
            CancellationToken cancellation = default(CancellationToken))
        {
            PlaybackTimeline result = new PlaybackTimeline();
            SongDocument document = prepared.Document;
            double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
            int id = 0;
            Func<Note, Note> resolve = note => { Note mapped; return prepared.Mappings.TryGetValue(note, out mapped) ? mapped : note; };
            if (document.TimedNotes.Count > 0)
            {
                int index = -1;
                double previous = -1;
                foreach (TimedNoteEvent source in document.TimedNotes)
                {
                    if ((id & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                    if (source.StartMs != previous)
                    {
                        index++; previous = source.StartMs;
                        result.Markers.Add(new PlaybackMarker { SongIndex = index, TimeMs = source.StartMs * scale });
                    }
                    Note key = resolve(SongNotationParser.CreateNote(source.Character));
                    TimedNoteEvent note = SongDocumentCodec.CloneTimedNote(source);
                    note.StartMs *= scale; note.DurationMs *= scale;
                    note.Character = key.Character; note.MidiNoteNumber = SongDocumentCodec.GetMidiNumber(key);
                    result.Voices.Add(new PlaybackVoice { Id = ++id, SongIndex = index, Key = key, Event = note });
                }
                result.DurationMs = document.DurationMs * scale;
            }
            else if (document.MidiEvents.Count == 0)
            {
                double due = 0;
                bool fast = false;
                for (int index = 0; index < prepared.Parsed.Entries.Count; index++)
                {
                    if ((index & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                    INote entry = prepared.Parsed.Entries[index];
                    result.Markers.Add(new PlaybackMarker { SongIndex = index, TimeMs = due });
                    SpeedChangeNote speed = entry as SpeedChangeNote;
                    if (speed != null) { fast = speed.TurnOnFast; continue; }
                    DelayNote pause = entry as DelayNote;
                    if (pause != null) { due += pause.Time; continue; }
                    Note[] notes = entry is Note ? new[] { resolve((Note)entry) } : ((MultiNote)entry).Notes.Select(resolve).Distinct().ToArray();
                    foreach (Note key in notes)
                        result.Voices.Add(new PlaybackVoice { Id = ++id, SongIndex = index, Key = key,
                            Event = new TimedNoteEvent { StartMs = due, DurationMs = document.SingleKeyHoldMs,
                                MidiNoteNumber = SongDocumentCodec.GetMidiNumber(key), Velocity = 100, Character = key.Character } });
                    due += fast ? document.FastDelayMs : document.NormalDelayMs;
                }
                result.DurationMs = due;
            }
            else result.DurationMs = document.DurationMs * scale;

            result.HasOriginalMidi = document.MidiEvents.Count > 0;
            if (result.HasOriginalMidi && includeMidiEvents)
            {
                foreach (TimedMidiEvent source in document.MidiEvents)
                {
                    TimedMidiEvent message = SongDocumentCodec.CloneMidiEvent(source);
                    message.TimeMs *= scale;
                    result.MidiEvents.Add(message);
                }
            }
            else if (includeMidiEvents)
            {
                foreach (PlaybackVoice voice in result.Voices)
                {
                    result.MidiEvents.Add(new TimedMidiEvent { TimeMs = voice.Event.StartMs,
                        Status = 0x90, Data1 = voice.Event.MidiNoteNumber, Data2 = voice.Event.Velocity });
                    result.MidiEvents.Add(new TimedMidiEvent { TimeMs = voice.Event.StartMs + voice.Event.DurationMs,
                        Status = 0x80, Data1 = voice.Event.MidiNoteNumber, Data2 = 0 });
                }
                // Generated events release an older note before a new attack on the same tick.
                List<TimedMidiEvent> sorted = result.MidiEvents.OrderBy(e => e.TimeMs).ThenBy(e => e.Status == 0x80 ? 0 : 1).ToList();
                result.MidiEvents.Clear(); result.MidiEvents.AddRange(sorted);
            }
            if (result.Voices.Count > 0) result.DurationMs = Math.Max(result.DurationMs,
                result.Voices.Max(v => v.Event.StartMs + v.Event.DurationMs));
            return result;
        }
    }

    internal sealed class PlannedKeyAction
    {
        internal double TimeMs;
        internal double IntendedOnsetMs;
        internal bool Down;
        internal VirtualKeyCode Key;
        internal int Sequence;
    }

    internal sealed class KeyboardPlaybackPlan
    {
        internal const double MaximumAcceptedLatenessMs = 100;
        internal const double AutomaticLatenessTargetMs = 90;
        // The overload boundary is not a desirable musical delay. In PreserveTempo
        // mode keep looking past a merely feasible long pulse when another valid
        // profile can keep the predicted dispatch deviation within this target.
        internal const double PreferredAutomaticLatenessMs = 25;
        internal const double MaximumAutomaticTempoScale = 64;
        internal const int StableMinimumHoldMs = 20;
        internal const int StableMinimumKeyGapMs = 20;
        internal const int StableMinimumModifierLeadMs = 2;
        internal const int StableMinimumBurstGapMs = 4;
        internal readonly List<PlannedKeyAction> Actions = new List<PlannedKeyAction>();
        internal KeyboardTimingAnalysis Analysis;
        internal PlaybackTimeline Timeline;

        private struct VoiceRange
        {
            private readonly List<PlaybackVoice> source;
            private readonly int start;
            internal int Count;
            internal VoiceRange(List<PlaybackVoice> source)
            { this.source = source; start = source.Count; Count = 0; }
            internal PlaybackVoice this[int index] { get { return source[start + index]; } }
        }

        private struct OnsetGroup
        {
            internal double Time;
            internal VoiceRange Natural, Sharp;
        }

        internal static KeyboardPlaybackPlan Create(PlaybackTimeline timeline, SongDocument document, bool automatic,
            KeyboardPlaybackMode keyboardMode = KeyboardPlaybackMode.PreserveTempo,
            CancellationToken cancellation = default(CancellationToken))
        {
            if (keyboardMode != KeyboardPlaybackMode.PreserveTempo && keyboardMode != KeyboardPlaybackMode.ReliableInput)
                throw new ArgumentOutOfRangeException(nameof(keyboardMode));
            cancellation.ThrowIfCancellationRequested();
            int sharedConflicts;
            List<OnsetGroup> groups = GroupOnce(timeline, cancellation, out sharedConflicts);
            List<KeyboardDispatchFeasibility.Observer> observers = KeyboardDispatchFeasibility.CreateObservers(
                timeline, document.TimedNotes.Count > 0, cancellation);
            List<double> gaps = new List<double>();
            for (int i = 1; i < groups.Count; i++)
                if (groups[i].Time > groups[i - 1].Time) gaps.Add(groups[i].Time - groups[i - 1].Time);
            gaps.Sort();
            double closeInterval = gaps.Count == 0 ? 100 : gaps[gaps.Count / 10];
            KeyboardExecutionProfile execution = KeyboardExecutionProfile.CopyValidated(document.ExecutionProfile);
            int minimumHold = execution == null ? 4 : execution.MinimumHoldMs;
            int minimumLead = execution == null ? 1 : execution.MinimumModifierLeadMs;
            bool stableInput = keyboardMode == KeyboardPlaybackMode.ReliableInput;
            if (stableInput)
            {
                minimumHold = Math.Max(minimumHold, StableMinimumHoldMs);
                minimumLead = Math.Max(minimumLead, StableMinimumModifierLeadMs);
            }
            // Stable input has explicit receiver dwell, not a song-density hold
            // heuristic. Increasing a sparse score's pulse to 30 ms can force an
            // avoidable slowdown at its short dense passages.
            int initialHold = stableInput ? minimumHold
                : Math.Max(minimumHold, Math.Max(12, Math.Min(30, (int)Math.Round(closeInterval / 4))));
            if (!automatic)
            {
                KeyboardPlaybackPlan manual = Build(timeline, groups, document, false, document.SingleKeyHoldMs,
                    document.ChordInternalDelayMs, 1, sharedConflicts, cancellation, keyboardMode: keyboardMode);
                // Manual stable input still has to fit the unchanged timeline.
                // It never opts the caller into an undisclosed tempo change.
                if (stableInput) Verify(manual, observers, 1, cancellation);
                return Complete(manual, document, 1, keyboardMode, false);
            }

            KeyboardPlaybackPlan best = null;
            if (keyboardMode == KeyboardPlaybackMode.PreserveTempo)
            {
                KeyboardPlaybackPlan bestPassing = null;
                // Only pulse dimensions change. The source timeline and its tempo stay fixed.
                // Test the actual integer waits and dispatch costs, not just ideal deadlines:
                // timer rounding makes different oversleep cases non-monotonic.
                for (int hold = initialHold; hold >= minimumHold; hold--)
                    for (int lead = Math.Max(2, minimumLead); lead >= minimumLead; lead--)
                    {
                        cancellation.ThrowIfCancellationRequested();
                        KeyboardPlaybackPlan candidate = BuildAutomaticCandidate(timeline, groups, document, hold, lead,
                            1, sharedConflicts, cancellation, keyboardMode);
                        bool passed = Verify(candidate, observers, 1, cancellation);
                        if (best == null || Estimate(candidate) < Estimate(best)) best = candidate;
                        if (passed)
                        {
                            if (bestPassing == null || Estimate(candidate) < Estimate(bestPassing)) bestPassing = candidate;
                            if (Estimate(candidate) <= PreferredAutomaticLatenessMs)
                                return Complete(candidate, document, 1, keyboardMode, true);
                        }
                    }
                // A confirmed game's physical minima can make the preferred target
                // impossible. Keep the best verified plan inside the original bound,
                // never shorten those minima or falsely reject a playable score.
                return Complete(bestPassing ?? best, document, 1, keyboardMode, true);
            }

            KeyboardPlaybackPlan initial = BuildAutomaticCandidate(timeline, groups, document, initialHold, Math.Max(2, minimumLead),
                1, sharedConflicts, cancellation, keyboardMode);
            if (Verify(initial, observers, 1, cancellation))
                return Complete(initial, document, 1, keyboardMode, true);
            double lower = 1, upper = 2;
            KeyboardPlaybackPlan safe;
            while (true)
            {
                cancellation.ThrowIfCancellationRequested();
                safe = BuildAutomaticCandidate(timeline, groups, document, initialHold, Math.Max(2, minimumLead), upper, sharedConflicts, cancellation, keyboardMode);
                if (Verify(safe, observers, upper, cancellation)) break;
                if (upper >= MaximumAutomaticTempoScale) return Complete(safe, document, upper, keyboardMode, true);
                lower = upper; upper = Math.Min(MaximumAutomaticTempoScale, upper * 2);
            }
            // Retain a tested passing candidate, even when integer timer rounding is non-monotonic.
            for (int iteration = 0; iteration < 18; iteration++)
            {
                cancellation.ThrowIfCancellationRequested();
                double middle = (lower + upper) / 2;
                KeyboardPlaybackPlan trial = BuildAutomaticCandidate(timeline, groups, document, initialHold, Math.Max(2, minimumLead),
                    middle, sharedConflicts, cancellation, keyboardMode);
                if (Verify(trial, observers, middle, cancellation)) { upper = middle; safe = trial; }
                else lower = middle;
            }
            return Complete(safe, document, upper, keyboardMode, true);
        }

        internal static KeyboardPlaybackPlan CreateForPreparation(PlaybackTimeline timeline, SongDocument document,
            bool automatic, KeyboardPlaybackMode mode, CancellationToken cancellation)
        {
            var plan = Create(timeline, document, automatic, mode, cancellation);
            if (automatic || mode == KeyboardPlaybackMode.ReliableInput) return plan;
            // A reviewed manual variant must fit the actual dispatch model as
            // well. Preserve its chosen pulse/burst values; only validate them.
            var observers = KeyboardDispatchFeasibility.CreateObservers(timeline, document.TimedNotes.Count > 0, cancellation);
            Verify(plan, observers, 1, cancellation);
            return Complete(plan, document, 1, mode, true);
        }

        private static KeyboardPlaybackPlan BuildAutomaticCandidate(PlaybackTimeline timeline, List<OnsetGroup> groups,
            SongDocument document, int hold, int lead, double scale, int sharedConflicts,
            CancellationToken cancellation, KeyboardPlaybackMode keyboardMode)
        {
            // Dense MIDI often rejects many pulse profiles before reaching a feasible one.
            // Calculate the identical schedule without allocating per-key action objects first.
            // An already-late ideal schedule cannot pass dispatch verification, and a rejected
            // plan is never executed. Only viable candidates need the complete action streams.
            KeyboardPlaybackPlan estimate = Build(timeline, groups, document, true, hold, lead,
                scale, sharedConflicts, cancellation, false, keyboardMode);
            return estimate.Analysis.MaxOnsetLatenessMs > AutomaticLatenessTargetMs ? estimate
                : Build(timeline, groups, document, true, hold, lead, scale, sharedConflicts, cancellation, keyboardMode: keyboardMode);
        }

        private static double Estimate(KeyboardPlaybackPlan plan)
        { return Math.Max(plan.Analysis.MaxOnsetLatenessMs, plan.Analysis.EstimatedDispatchLatenessMs); }

        private static bool Verify(KeyboardPlaybackPlan plan, List<KeyboardDispatchFeasibility.Observer> observers,
            double scale, CancellationToken cancellation)
        {
            if (plan.Analysis.MaxOnsetLatenessMs > AutomaticLatenessTargetMs) return false;
            double worst;
            bool accepted = KeyboardDispatchFeasibility.Verify(plan, observers, scale, cancellation, out worst);
            plan.Analysis.EstimatedDispatchLatenessMs = worst;
            plan.Analysis.DispatchFeasibilityVerified = accepted;
            return accepted;
        }

        private static List<OnsetGroup> GroupOnce(PlaybackTimeline timeline, CancellationToken cancellation,
            out int sharedConflicts)
        {
            List<OnsetGroup> result = new List<OnsetGroup>();
            // A long melody used to allocate a grouping, two lists and a hash set
            // for every onset. The two shared streams retain the same within-chord
            // order while each onset now owns only two small ranges.
            List<PlaybackVoice> natural = new List<PlaybackVoice>(), sharp = new List<PlaybackVoice>();
            Dictionary<VirtualKeyCode, PlaybackVoice> previous = new Dictionary<VirtualKeyCode, PlaybackVoice>();
            HashSet<int> distinct = new HashSet<int>();
            List<PlaybackVoice> ordered = timeline.Voices;
            for (int i = 1; i < ordered.Count; i++)
            {
                if ((i & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                if (ordered[i].Event.StartMs < ordered[i - 1].Event.StartMs)
                {
                    // Prepared production timelines are already ordered. Keep the
                    // former stable behavior for internal callers with unsorted data.
                    ordered = ordered.OrderBy(voice => voice.Event.StartMs).ToList();
                    break;
                }
            }
            sharedConflicts = 0;
            int next = 0;
            while (next < ordered.Count)
            {
                cancellation.ThrowIfCancellationRequested();
                OnsetGroup group = new OnsetGroup { Time = ordered[next].Event.StartMs,
                    Natural = new VoiceRange(natural), Sharp = new VoiceRange(sharp) };
                distinct.Clear();
                do
                {
                    if ((next & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                    PlaybackVoice voice = ordered[next++];
                    PlaybackVoice older;
                    if (previous.TryGetValue(voice.Key.NoteToPlay, out older)
                        && older.Event.MidiNoteNumber != voice.Event.MidiNoteNumber
                        && older.Event.StartMs + older.Event.DurationMs > voice.Event.StartMs) sharedConflicts++;
                    previous[voice.Key.NoteToPlay] = voice;
                    int key = ((int)voice.Key.NoteToPlay << 1) | (voice.Key.IsHighNote ? 1 : 0);
                    if (distinct.Add(key))
                    {
                        if (voice.Key.IsHighNote) { sharp.Add(voice); group.Sharp.Count++; }
                        else { natural.Add(voice); group.Natural.Count++; }
                    }
                }
                while (next < ordered.Count && ordered[next].Event.StartMs == group.Time);
                result.Add(group);
            }
            return result;
        }

        private static KeyboardPlaybackPlan Build(PlaybackTimeline timeline, List<OnsetGroup> groups,
            SongDocument document, bool automatic, int hold, int lead, double scale, int sharedConflicts,
            CancellationToken cancellation, bool collectActions = true,
            KeyboardPlaybackMode keyboardMode = KeyboardPlaybackMode.PreserveTempo)
        {
            KeyboardPlaybackPlan plan = new KeyboardPlaybackPlan { Timeline = timeline };
            KeyboardExecutionProfile execution = document.ExecutionProfile;
            int timerBudget = execution == null ? 2 : Math.Max(2, (int)Math.Ceiling(execution.MeasuredTimerP99Ms));
            double headroom = automatic ? timerBudget : 0;
            if (execution != null) { hold = Math.Max(hold, execution.MinimumHoldMs); lead = Math.Max(lead, execution.MinimumModifierLeadMs); }
            bool stableInput = keyboardMode == KeyboardPlaybackMode.ReliableInput;
            if (stableInput)
            {
                hold = Math.Max(hold, StableMinimumHoldMs);
                lead = Math.Max(lead, StableMinimumModifierLeadMs);
            }
            KeyboardTimingAnalysis analysis = new KeyboardTimingAnalysis
            {
                PlaybackMode = keyboardMode,
                HoldMs = hold, ModifierLeadMs = lead,
                KeyGapMs = Math.Max(stableInput ? StableMinimumKeyGapMs : 0,
                    Math.Max(execution == null ? 0 : execution.MinimumKeyGapMs, automatic ? 2 : Math.Max(2, Math.Min(10, lead)))),
                MaxNotesPerBurst = Math.Min(execution == null ? 128 : execution.MaximumChordKeys, automatic ? 128 : document.MaxNotesPerBurst),
                BurstGapMs = Math.Max(stableInput ? StableMinimumBurstGapMs : 0,
                    Math.Max(execution == null ? 0 : execution.MinimumBurstGapMs, automatic ? 2 : document.BurstGapMs)),
                TimerJitterBudgetMs = timerBudget, ExecutionProfileName = execution == null ? "" : execution.Name,
                ProjectedNoteCount = timeline.Voices.Count,
                SharedKeyConflictCount = sharedConflicts,
                DispatchHeadroomMs = headroom
            };
            double[] releasedAt = Enumerable.Repeat(double.NegativeInfinity, 256).ToArray();
            double cursor = 0, modifierReady = 0, allReleased = 0;
            double lastAttack = double.NegativeInfinity;
            bool shifted = false;
            int sequence = 0, groupIndex = 0;
            // These streams are individually monotonic. Merge them once in linear time;
            // no complete event sort, timeline clone or MIDI-message copy per candidate.
            List<PlannedKeyAction> downs = collectActions ? new List<PlannedKeyAction>(timeline.Voices.Count) : null;
            List<PlannedKeyAction> ups = collectActions ? new List<PlannedKeyAction>(timeline.Voices.Count) : null;
            List<PlannedKeyAction> modifiers = collectActions ? new List<PlannedKeyAction>() : null;
            foreach (OnsetGroup group in groups)
            {
                if ((groupIndex++ & 255) == 0) cancellation.ThrowIfCancellationRequested();
                double intended = group.Time * scale;
                bool firstState = shifted;
                for (int state = 0; state < 2; state++)
                {
                    bool high = state == 0 ? firstState : !firstState;
                    VoiceRange notes = high ? group.Sharp : group.Natural;
                    if (notes.Count == 0) continue;
                    if (high != shifted)
                    {
                        double change = Math.Max(allReleased, Math.Max(cursor, Math.Max(0, intended - lead - headroom)));
                        if (collectActions)
                            modifiers.Add(new PlannedKeyAction { TimeMs = change, Key = VirtualKeyCode.LSHIFT,
                                Down = high, Sequence = sequence++ });
                        shifted = high;
                        modifierReady = change + lead + headroom;
                    }
                    for (int start = 0; start < notes.Count; start += analysis.MaxNotesPerBurst)
                    {
                        int stop = Math.Min(notes.Count, start + analysis.MaxNotesPerBurst);
                        double down = Math.Max(intended, Math.Max(cursor, modifierReady));
                        if (stableInput) down = Math.Max(down, lastAttack + analysis.BurstGapMs + headroom);
                        for (int i = start; i < stop; i++)
                            down = Math.Max(down, releasedAt[(int)notes[i].Key.NoteToPlay] + analysis.KeyGapMs + headroom);
                        double up = down + hold + headroom;
                        for (int i = start; i < stop; i++)
                        {
                            VirtualKeyCode key = notes[i].Key.NoteToPlay;
                            if (collectActions)
                            {
                                downs.Add(new PlannedKeyAction { TimeMs = down, IntendedOnsetMs = intended,
                                    Key = key, Down = true, Sequence = sequence++ });
                                ups.Add(new PlannedKeyAction { TimeMs = up, Key = key, Down = false, Sequence = sequence++ });
                            }
                            releasedAt[(int)key] = up;
                            analysis.PhysicalNoteCount++;
                        }
                        allReleased = Math.Max(allReleased, up);
                        analysis.MaxOnsetLatenessMs = Math.Max(analysis.MaxOnsetLatenessMs, down - intended);
                        lastAttack = down;
                        cursor = down;
                        if (stop < notes.Count) cursor += analysis.BurstGapMs;
                    }
                }
            }
            if (collectActions && shifted) modifiers.Add(new PlannedKeyAction { TimeMs = Math.Max(cursor, allReleased),
                Key = VirtualKeyCode.LSHIFT, Down = false, Sequence = sequence++ });
            int d = 0, u = 0, m = 0;
            while (collectActions && (d < downs.Count || u < ups.Count || m < modifiers.Count))
            {
                if (((d + u + m) & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                PlannedKeyAction next = null;
                int stream = -1;
                if (u < ups.Count) { next = ups[u]; stream = 0; }
                if (m < modifiers.Count && (next == null || Compare(modifiers[m], next) < 0)) { next = modifiers[m]; stream = 1; }
                if (d < downs.Count && (next == null || Compare(downs[d], next) < 0)) { next = downs[d]; stream = 2; }
                plan.Actions.Add(next);
                if (stream == 0) u++; else if (stream == 1) m++; else d++;
            }
            plan.Analysis = analysis;
            return plan;
        }

        private static int Compare(PlannedKeyAction left, PlannedKeyAction right)
        {
            int time = left.TimeMs.CompareTo(right.TimeMs);
            if (time != 0) return time;
            int l = left.Key == VirtualKeyCode.LSHIFT ? 1 : left.Down ? 2 : 0;
            int r = right.Key == VirtualKeyCode.LSHIFT ? 1 : right.Down ? 2 : 0;
            return l != r ? l.CompareTo(r) : left.Sequence.CompareTo(right.Sequence);
        }

        private static KeyboardPlaybackPlan Complete(KeyboardPlaybackPlan plan, SongDocument document, double scale,
            KeyboardPlaybackMode mode, bool automatic)
        {
            KeyboardTimingAnalysis analysis = plan.Analysis;
            analysis.PlaybackMode = mode;
            analysis.AutomaticTempoScale = scale;
            analysis.IsOverloaded = analysis.MaxOnsetLatenessMs > MaximumAcceptedLatenessMs
                || ((automatic || mode == KeyboardPlaybackMode.ReliableInput) && !analysis.DispatchFeasibilityVerified);
            if (scale != 1) plan.Timeline = plan.Timeline.ScaleForKeyboard(scale);
            bool exact = document.TimedNotes.Count > 0 || document.MidiEvents.Count > 0;
            double configuredTempo = exact ? 100.0 * document.TimingReferenceNormalMs / document.NormalDelayMs : 100;
            analysis.EffectiveTempoPercent = configuredTempo / scale;
            string tempo = mode == KeyboardPlaybackMode.PreserveTempo
                ? string.Format(CultureInfo.InvariantCulture, "Темп сохранён: {0:0.##}%. ", analysis.EffectiveTempoPercent)
                : scale > 1 ? string.Format(CultureInfo.InvariantCulture,
                    "Автоматически выбран темп {0:0.##}% в режиме устойчивого ввода. ", analysis.EffectiveTempoPercent) : "";
            analysis.Summary = string.Format(CultureInfo.InvariantCulture,
                "{0}Импульс {1} мс; Shift {2} мс; повтор {3} мс. Расчётное отклонение: до {4:0.0} мс. {5}",
                tempo, analysis.HoldMs, analysis.ModifierLeadMs, analysis.KeyGapMs, Estimate(plan),
                analysis.IsOverloaded
                    ? mode == KeyboardPlaybackMode.ReliableInput && !automatic
                        ? "Ручные настройки устойчивого ввода не помещаются в этот темп. Включите автонастройку или уменьшите темп. Воспроизведение не начато."
                        : "Для этих настроек не найден клавиатурный план с достаточным запасом. Воспроизведение не начато."
                    : automatic
                        ? "Расчёт учитывает задержку таймера до " + analysis.TimerJitterBudgetMs + " мс; приём нот игрой отдельно не измерен."
                        : mode == KeyboardPlaybackMode.ReliableInput
                            ? "Ручные настройки устойчивого ввода проверены без изменения темпа; приём нот игрой отдельно не измерен."
                        : "Ручные тайминги применены без автоматической проверки задержек таймера; приём нот игрой отдельно не измерен.");
            return plan;
        }
    }
}
