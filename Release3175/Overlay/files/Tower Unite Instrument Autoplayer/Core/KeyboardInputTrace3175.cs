using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    public sealed class KeyboardInputTransition3175
    {
        public int Sequence { get; set; }
        public int Batch { get; set; }
        public double CompletionMs { get; set; }
        public string Kind { get; set; } = "key";
        public int PhysicalKey { get; set; }
        public bool Down { get; set; }
        public double IntendedOnsetMs { get; set; }
        public int Pass { get; set; }
        public bool Cleanup { get; set; }
    }

    public sealed class KeyboardInputInterval3175
    {
        public int KnownCount { get; set; }
        public int UnknownCount { get; set; }
        public bool AdditionalIntervalsUnknown { get; set; }
        // A complete minimum is unavailable if even one relevant pair is unknown.
        public double? MinimumMs { get; set; }
        public double? KnownMinimumMs { get; set; }
        public double? KnownMedianMs { get; set; }
        public double? KnownP95Ms { get; set; }
        public double? KnownMaximumMs { get; set; }
    }

    public sealed class KeyboardInputTiming3175
    {
        public int RecordedNoteDowns { get; set; }
        public int RecordedNoteUps { get; set; }
        public int RecordedModifierTransitions { get; set; }
        public int RecordedCleanupReleases { get; set; }
        public int OpenNotePulses { get; set; }
        public int UnmatchedNoteReleases { get; set; }
        public int RepeatedDownsWithoutRelease { get; set; }
        public int UncertainDispatches { get; set; }
        public bool CompleteObservation { get; set; }
        public KeyboardInputInterval3175 Hold { get; set; }
        public KeyboardInputInterval3175 SameKeyGap { get; set; }
        public KeyboardInputInterval3175 ModifierLead { get; set; }
    }

    public sealed class KeyboardInputTrace3175
    {
        internal const string CurrentSchema = "pianino-keyboard-input-trace3175-v1";
        internal const int MaximumEvents = 16384;
        public string Schema { get; set; } = CurrentSchema;
        public string TimestampMeaning { get; set; } = "Monotonic time after a successful input API call returns. One batch shares one timestamp; Windows insertion time and game receipt are not observed.";
        public long StopwatchFrequency { get; set; }
        public int Capacity { get; set; } = MaximumEvents;
        public long ObservedEvents { get; set; }
        public long DroppedEvents { get; set; }
        public int ObservedSendCalls { get; set; }
        public int UncertainSendCalls { get; set; }
        public bool Truncated { get; set; }
        public bool GameReceiptMeasured { get { return false; } }
        public List<KeyboardInputTransition3175> Transitions { get; set; } = new List<KeyboardInputTransition3175>();
        public KeyboardInputTiming3175 Timing { get; set; }

        internal void ValidateBounded()
        {
            if (Schema != CurrentSchema || StopwatchFrequency <= 0 || Capacity < 1 || Capacity > MaximumEvents
                || Transitions == null || Transitions.Count > Capacity || ObservedEvents < Transitions.Count
                || DroppedEvents != ObservedEvents - Transitions.Count || Truncated != (DroppedEvents > 0)
                || ObservedSendCalls < 0 || UncertainSendCalls < 0 || UncertainSendCalls > ObservedSendCalls
                || (TimestampMeaning ?? "").Length > 1024)
                throw new InvalidDataException("Повреждён ограниченный журнал отправки клавиш.");
            int batch = 0, uncertain = 0; double previous = 0, batchTime = 0;
            for (int index = 0; index < Transitions.Count; index++)
            {
                var item = Transitions[index];
                if (item == null || item.Sequence != index + 1 || item.Batch < 1 || item.Batch < batch
                    || item.Batch > ObservedSendCalls || !Finite(item.CompletionMs) || item.CompletionMs < previous
                    || !Finite(item.IntendedOnsetMs) || item.IntendedOnsetMs < 0 || item.Pass < 1
                    || (item.Kind != "key" && item.Kind != "uncertain-send")
                    || (item.Kind == "key" ? item.PhysicalKey < 0 || item.PhysicalKey > 255 : item.PhysicalKey != -1 || item.Down))
                    throw new InvalidDataException("Повреждена последовательность отправки клавиш.");
                if (batch == item.Batch && item.CompletionMs != batchTime)
                    throw new InvalidDataException("У одной отправки указаны разные временные отметки.");
                if (item.Kind == "uncertain-send") uncertain++;
                if (batch != item.Batch) batchTime = item.CompletionMs;
                batch = item.Batch; previous = item.CompletionMs;
            }
            if (uncertain > UncertainSendCalls)
                throw new InvalidDataException("Повреждены сведения о неполной отправке клавиш.");
        }

        internal void RebuildTiming()
        {
            ValidateBounded();
            Timing = KeyboardInputTimingAnalyzer3175.Analyze(this);
        }

        internal static bool Finite(double value) { return !double.IsNaN(value) && !double.IsInfinity(value); }
        internal static bool Modifier(int key) { return key == 16 || key == 160 || key == 161; }
    }

    // One playback worker writes preallocated structs. Snapshot and analysis run only
    // after keyboard execution/release has finished. The successful-send path has no
    // allocation, lock, UI callback, file access or background-task creation.
    internal sealed class KeyboardInputTraceCollector3175
    {
        private struct Entry
        {
            internal long Timestamp;
            internal double IntendedOnset;
            internal int Batch, Key, Pass;
            internal bool Down, Cleanup, Uncertain;
        }
        private readonly Entry[] entries;
        private readonly long origin, frequency;
        private int count, sends, uncertain;
        private long observed;

        internal KeyboardInputTraceCollector3175()
            : this(Stopwatch.GetTimestamp(), Stopwatch.Frequency, KeyboardInputTrace3175.MaximumEvents) { }

        internal KeyboardInputTraceCollector3175(long origin, long frequency, int capacity)
        {
            if (origin < 0 || frequency <= 0 || capacity < 1 || capacity > KeyboardInputTrace3175.MaximumEvents)
                throw new ArgumentOutOfRangeException();
            this.origin = origin; this.frequency = frequency; entries = new Entry[capacity];
        }

        internal int BeginSuccessfulSend() { return ++sends; }

        internal void RecordAt(int key, bool down, double intendedOnset, int pass, int batch, long timestamp, bool cleanup)
        {
            observed++;
            if (count == entries.Length) return;
            entries[count++] = new Entry { Timestamp = timestamp, IntendedOnset = intendedOnset,
                Batch = batch, Key = key, Pass = pass, Down = down, Cleanup = cleanup };
        }

        internal void RecordUncertainSendAt(long timestamp, int pass, bool cleanup)
        {
            int batch = ++sends; uncertain++; observed++;
            if (count == entries.Length) return;
            entries[count++] = new Entry { Timestamp = timestamp, Batch = batch, Key = -1, Pass = pass,
                Cleanup = cleanup, Uncertain = true };
        }

        internal KeyboardInputTrace3175 Snapshot()
        {
            var result = new KeyboardInputTrace3175 { StopwatchFrequency = frequency, Capacity = entries.Length,
                ObservedEvents = observed, DroppedEvents = observed - count, ObservedSendCalls = sends,
                UncertainSendCalls = uncertain, Truncated = observed > count,
                Transitions = new List<KeyboardInputTransition3175>(count) };
            for (int index = 0; index < count; index++)
            {
                Entry entry = entries[index];
                result.Transitions.Add(new KeyboardInputTransition3175 { Sequence = index + 1,
                    Batch = entry.Batch, CompletionMs = (entry.Timestamp - origin) * (1000.0 / frequency),
                    Kind = entry.Uncertain ? "uncertain-send" : "key", PhysicalKey = entry.Key, Down = entry.Down,
                    IntendedOnsetMs = entry.IntendedOnset, Pass = entry.Pass, Cleanup = entry.Cleanup });
            }
            result.RebuildTiming();
            return result;
        }
    }

    internal static class KeyboardInputTimingAnalyzer3175
    {
        internal static KeyboardInputTiming3175 Analyze(KeyboardInputTrace3175 trace)
        {
            var result = new KeyboardInputTiming3175();
            var downs = new KeyboardInputTransition3175[256];
            var releases = new KeyboardInputTransition3175[256];
            var ambiguous = new bool[256];
            var holds = new List<double>(); var gaps = new List<double>(); var leads = new List<double>();
            KeyboardInputTransition3175 modifier = null;
            int unknownHold = 0, unknownGap = 0, unknownLead = 0;
            foreach (var item in trace.Transitions)
            {
                if (item.Kind == "uncertain-send")
                {
                    result.UncertainDispatches++;
                    for (int key = 0; key < downs.Length; key++)
                    {
                        if (downs[key] != null) { unknownHold++; ambiguous[key] = true; }
                        downs[key] = null; releases[key] = null;
                    }
                    modifier = null; continue;
                }
                int code = item.PhysicalKey;
                if (KeyboardInputTrace3175.Modifier(code))
                {
                    result.RecordedModifierTransitions++;
                    if (item.Cleanup && !item.Down) result.RecordedCleanupReleases++;
                    modifier = item; continue;
                }
                if (item.Down)
                {
                    result.RecordedNoteDowns++;
                    if (downs[code] != null || ambiguous[code])
                    {
                        if (!ambiguous[code]) unknownHold++;
                        result.RepeatedDownsWithoutRelease++; ambiguous[code] = true;
                        downs[code] = null; releases[code] = null; continue;
                    }
                    if (releases[code] != null)
                    {
                        if (releases[code].Batch == item.Batch) unknownGap++;
                        else gaps.Add(item.CompletionMs - releases[code].CompletionMs);
                    }
                    if (modifier != null)
                    {
                        if (modifier.Batch == item.Batch) unknownLead++;
                        else leads.Add(item.CompletionMs - modifier.CompletionMs);
                    }
                    downs[code] = item;
                }
                else
                {
                    result.RecordedNoteUps++;
                    if (item.Cleanup) result.RecordedCleanupReleases++;
                    if (ambiguous[code]) ambiguous[code] = false;
                    else if (downs[code] == null) { result.UnmatchedNoteReleases++; unknownHold++; }
                    else if (downs[code].Batch == item.Batch) unknownHold++;
                    else holds.Add(item.CompletionMs - downs[code].CompletionMs);
                    downs[code] = null; releases[code] = item;
                }
            }
            for (int key = 0; key < downs.Length; key++)
                if (downs[key] != null) { result.OpenNotePulses++; unknownHold++; }
            bool incomplete = trace.Truncated || trace.UncertainSendCalls > 0;
            result.CompleteObservation = !incomplete && unknownHold == 0 && unknownGap == 0 && unknownLead == 0;
            result.Hold = Summarize(holds, unknownHold, incomplete);
            result.SameKeyGap = Summarize(gaps, unknownGap, incomplete);
            result.ModifierLead = Summarize(leads, unknownLead, incomplete);
            return result;
        }

        private static KeyboardInputInterval3175 Summarize(List<double> values, int unknown, bool additionalUnknown)
        {
            values.Sort();
            var result = new KeyboardInputInterval3175 { KnownCount = values.Count, UnknownCount = unknown,
                AdditionalIntervalsUnknown = additionalUnknown };
            if (values.Count == 0) return result;
            result.KnownMinimumMs = values[0]; result.KnownMaximumMs = values[values.Count - 1];
            result.KnownMedianMs = values.Count % 2 == 0
                ? (values[values.Count / 2 - 1] + values[values.Count / 2]) / 2 : values[values.Count / 2];
            result.KnownP95Ms = values[Math.Max(0, (int)Math.Ceiling(values.Count * .95) - 1)];
            if (unknown == 0 && !additionalUnknown) result.MinimumMs = values[0];
            return result;
        }
    }
}
