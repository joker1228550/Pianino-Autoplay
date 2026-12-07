using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>A physical-key observer and score guide. It never sends Windows input.</summary>
    internal sealed class ManualPianoSession31710
    {
        private readonly HashSet<int> physicalDown = new HashSet<int>();
        private readonly Dictionary<int, ManualPianoKey31710> sounding = new Dictionary<int, ManualPianoKey31710>();
        private readonly Func<double> clockMilliseconds;
        private double elapsed, clockSample;
        private readonly ManualPianoStepGuide31710 stepGuide;
        private readonly ulong[] completedPitches = new ulong[0];
        private int currentGroup;
        internal readonly string SongName;
        internal readonly long DocumentRevision;
        internal readonly double DurationMs;
        internal readonly double LeadInMs;
        internal readonly PlaybackTimeline Timeline;
        internal readonly string SourceNotation = "";
        internal bool IsPaused { get; private set; }
        internal bool IsEnded { get; private set; }
        internal int AttackCount { get; private set; }
        internal int ActiveCount { get { return sounding.Count; } }

        internal ManualPianoSession31710(string songName = "", long revision = 0, double durationMs = double.MaxValue,
            Func<double> clockMilliseconds = null, double leadInMs = 0)
        {
            if (double.IsNaN(durationMs) || double.IsInfinity(durationMs) || durationMs < 0)
                throw new ArgumentOutOfRangeException(nameof(durationMs));
            if (double.IsNaN(leadInMs) || double.IsInfinity(leadInMs) || leadInMs < 0 || leadInMs > 5000)
                throw new ArgumentOutOfRangeException(nameof(leadInMs));
            SongName = songName ?? ""; DocumentRevision = revision; DurationMs = durationMs;
            LeadInMs = leadInMs;
            this.clockMilliseconds = clockMilliseconds ?? (() => Stopwatch.GetTimestamp() * 1000.0 / Stopwatch.Frequency);
            clockSample = this.clockMilliseconds();
        }

        internal ManualPianoSession31710(PlaybackTimeline timeline, string songName, long revision, string sourceNotation,
            Func<double> clockMilliseconds = null, double leadInMs = 0, ManualPianoStepGuide31710 stepGuide = null)
            : this(songName, revision, timeline == null ? 0 : timeline.DurationMs, clockMilliseconds, leadInMs)
        {
            Timeline = timeline ?? throw new ArgumentNullException(nameof(timeline));
            SourceNotation = sourceNotation ?? "";
            if (stepGuide != null && !ReferenceEquals(stepGuide.Timeline, timeline))
                throw new ArgumentException("The manual guide must belong to this exact timeline.", nameof(stepGuide));
            this.stepGuide = stepGuide ?? ManualPianoStepGuide31710.Create(timeline);
            completedPitches = new ulong[this.stepGuide.Groups.Length];
            // App startup prepares the immutable guide on a worker before target
            // capture. Tests and other callers may build it here; neither path
            // spends preparation time on the musical clock.
            clockSample = this.clockMilliseconds();
        }

        // Consume only the wall-time interval since the last observation. At an
        // incomplete onset, discard its unused part instead of accumulating a
        // debt: minutes spent waiting can never cause a later catch-up burst.
        private double ElapsedMs
        {
            get
            {
                if (IsPaused || IsEnded) return elapsed;
                double now = clockMilliseconds();
                if (double.IsNaN(now) || double.IsInfinity(now)) return elapsed;
                double delta = Math.Max(0, now - clockSample);
                clockSample = Math.Max(clockSample, now);
                double candidate = Math.Min(DurationMs + LeadInMs, elapsed + delta);
                if (stepGuide != null)
                    while (currentGroup < stepGuide.Groups.Length)
                    {
                        var group = stepGuide.Groups[currentGroup];
                        double gate = group.StartMs + LeadInMs;
                        if (candidate < gate) break;
                        if (completedPitches[currentGroup] != group.RequiredPitches)
                        { candidate = gate; break; }
                        currentGroup++;
                    }
                elapsed = Math.Max(elapsed, candidate);
                return elapsed;
            }
        }
        // One clock covers both the falling-note intro and the song. Existing
        // UI consumers keep a non-negative song position; HUD/matching use the
        // signed reference so a t=0 note approaches the strike line in advance.
        internal double GuidePositionMs { get { return ElapsedMs - LeadInMs; } }
        internal double PositionMs { get { return Math.Max(0, GuidePositionMs); } }
        internal bool IsCountingIn { get { return !IsEnded && GuidePositionMs < 0; } }
        internal bool IsWaitingForInput
        {
            get
            {
                double position = GuidePositionMs;
                return !IsPaused && !IsEnded && stepGuide != null && currentGroup < stepGuide.Groups.Length
                    && position >= stepGuide.Groups[currentGroup].StartMs
                    && completedPitches[currentGroup] != stepGuide.Groups[currentGroup].RequiredPitches;
            }
        }
        internal bool IsComplete
        { get { return !IsEnded && GuidePositionMs >= DurationMs && (stepGuide == null || currentGroup == stepGuide.Groups.Length); } }

        internal ManualPianoStepState31710 CaptureStepState()
        {
            double position = GuidePositionMs;
            int count = stepGuide == null ? 0 : stepGuide.Groups.Length;
            bool complete = currentGroup >= count;
            var group = complete ? null : stepGuide.Groups[currentGroup];
            ulong required = group == null ? 0 : group.RequiredPitches;
            ulong completed = complete ? 0 : completedPitches[currentGroup];
            return new ManualPianoStepState31710(position, currentGroup, count, group == null ? -1 : group.StartMs,
                !IsPaused && !IsEnded && group != null && position >= group.StartMs && completed != required,
                complete, required, completed);
        }

        internal bool HasCompletedPitch(double startMs, int pitch)
        {
            if (stepGuide == null || pitch < PianoKeyboardLayout.LowestMidiNote || pitch > PianoKeyboardLayout.HighestMidiNote) return false;
            int index = stepGuide.FindGroup(startMs);
            return index >= 0 && (completedPitches[index] & ManualPianoStepGuide31710.PitchBit(pitch)) != 0;
        }

        private double? AcceptExpectedPitch(int pitch, double position)
        {
            if (stepGuide == null || currentGroup >= stepGuide.Groups.Length) return null;
            var group = stepGuide.Groups[currentGroup];
            if (position < group.StartMs - ManualPianoStepGuide31710.EarlyWindowMs) return null;
            ulong bit = ManualPianoStepGuide31710.PitchBit(pitch);
            if ((group.RequiredPitches & bit) == 0 || (completedPitches[currentGroup] & bit) != 0) return null;
            completedPitches[currentGroup] |= bit;
            // An early completed chord remains the only eligible group until
            // its own onset. At a waiting gate, release it now without spending
            // any wall time that elapsed while the chord was incomplete.
            if (completedPitches[currentGroup] == group.RequiredPitches && position >= group.StartMs) currentGroup++;
            return group.StartMs;
        }

        internal ManualPianoKey31710 KeyDown(int virtualKey, bool shift, bool otherModifier, bool injected = false)
        {
            if (IsEnded || injected || !physicalDown.Add(virtualKey)) return null;
            if (IsPaused || otherModifier) return null;
            char character;
            if (!TryGetBaseCharacter(virtualKey, out character)) return null;
            int index = PianoKeyboardLayout.WhiteKeys.IndexOf(character);
            // Legacy notation may intentionally alias E-sharp/B-sharp, but
            // physical manual input exposes only the actual 61 piano keys.
            if (shift && !PianoKeyboardLayout.HasBlackKeyAfter(index)) return null;
            int pitch = PianoKeyboardLayout.GetMidiNote(index, shift);
            double position = GuidePositionMs;
            var note = new ManualPianoKey31710(virtualKey, character, shift, pitch, position, AcceptExpectedPitch(pitch, position));
            sounding.Add(virtualKey, note); AttackCount++;
            return note;
        }

        internal ManualPianoKey31710 KeyUp(int virtualKey, bool injected = false)
        {
            if (IsEnded || injected) return null;
            physicalDown.Remove(virtualKey);
            ManualPianoKey31710 note;
            if (!sounding.TryGetValue(virtualKey, out note)) return null;
            sounding.Remove(virtualKey);
            return note;
        }

        internal ManualPianoKey31710[] ActiveKeys()
        { return sounding.Values.OrderBy(note => note.VirtualKey).ToArray(); }

        // Keep physicalDown: a held/repeating key cannot become a fresh attack
        // after pause, modifier shortcuts or cleanup. Only a genuine up/down can.
        internal void Silence() { sounding.Clear(); }

        internal void SetPaused(bool paused)
        {
            if (IsEnded || IsPaused == paused) return;
            elapsed = ElapsedMs;
            clockSample = clockMilliseconds();
            IsPaused = paused;
            Silence();
        }

        internal void End()
        { elapsed = ElapsedMs; IsEnded = true; IsPaused = false; sounding.Clear(); physicalDown.Clear(); }

        internal static bool TryGetBaseCharacter(int virtualKey, out char character)
        {
            character = '\0';
            if (virtualKey >= 0x30 && virtualKey <= 0x39) character = (char)virtualKey;
            else if (virtualKey >= 0x41 && virtualKey <= 0x5A) character = char.ToLowerInvariant((char)virtualKey);
            return character != '\0' && PianoKeyboardLayout.WhiteKeys.IndexOf(character) >= 0;
        }
    }

    internal sealed class ManualPianoKey31710
    {
        internal readonly int VirtualKey, MidiNote;
        internal readonly char BaseCharacter;
        internal readonly bool High;
        internal readonly double PositionMs;
        internal readonly double? AcceptedStartMs;
        internal ManualPianoKey31710(int virtualKey, char character, bool high, int pitch,
            double positionMs = 0, double? acceptedStartMs = null)
        { VirtualKey = virtualKey; BaseCharacter = character; High = high; MidiNote = pitch; PositionMs = positionMs; AcceptedStartMs = acceptedStartMs; }
    }

    internal sealed class ManualPianoKeyEventArgs31710 : EventArgs
    {
        internal readonly ManualPianoSession31710 Session;
        internal readonly ManualPianoKey31710 Key;
        internal readonly bool IsDown;
        internal readonly double PositionMs;
        internal readonly double? AcceptedStartMs;
        internal ManualPianoKeyEventArgs31710(ManualPianoSession31710 session, ManualPianoKey31710 key, bool down)
        { Session = session; Key = key; IsDown = down; PositionMs = down ? key.PositionMs : session.GuidePositionMs; AcceptedStartMs = down ? key.AcceptedStartMs : null; }
    }

    internal sealed class ManualPianoStepGroup31710
    {
        internal readonly double StartMs;
        internal readonly ulong RequiredPitches;
        internal ManualPianoStepGroup31710(double startMs, ulong required) { StartMs = startMs; RequiredPitches = required; }
    }

    /// <summary>Immutable onset groups, prepared before the target window is captured.</summary>
    internal sealed class ManualPianoStepGuide31710
    {
        internal const double EarlyWindowMs = 180;
        internal readonly PlaybackTimeline Timeline;
        internal readonly ManualPianoStepGroup31710[] Groups;
        private ManualPianoStepGuide31710(PlaybackTimeline timeline, ManualPianoStepGroup31710[] groups)
        { Timeline = timeline; Groups = groups; }

        internal static ManualPianoStepGuide31710 Create(PlaybackTimeline timeline, CancellationToken cancellation = default(CancellationToken))
        {
            if (timeline == null) throw new ArgumentNullException(nameof(timeline));
            var groups = new SortedDictionary<double, ulong>();
            int index = 0;
            foreach (var voice in timeline.Voices)
            {
                if ((index++ & 1023) == 0) cancellation.ThrowIfCancellationRequested();
                int pitch = ResolvePitch(voice);
                if (voice == null || voice.Event == null || pitch < PianoKeyboardLayout.LowestMidiNote || pitch > PianoKeyboardLayout.HighestMidiNote) continue;
                double start = voice.Event.StartMs;
                if (double.IsNaN(start) || double.IsInfinity(start) || start < 0) continue;
                ulong mask; groups.TryGetValue(start, out mask);
                // Simultaneous unison voices require one real pitch. In
                // contrast, a white key and its Shift pitch remain two bits and
                // may be played successively with a genuine release/new down.
                groups[start] = mask | PitchBit(pitch);
            }
            cancellation.ThrowIfCancellationRequested();
            return new ManualPianoStepGuide31710(timeline, groups.Select(pair => new ManualPianoStepGroup31710(pair.Key, pair.Value)).ToArray());
        }

        internal static int ResolvePitch(PlaybackVoice voice)
        {
            if (voice == null || voice.Event == null) return -1;
            int pitch = voice.Event.MidiNoteNumber;
            return pitch == 0 && voice.Key != null ? SongDocumentCodec.GetMidiNumber(voice.Key) : pitch;
        }

        internal static ulong PitchBit(int pitch) { return 1UL << (pitch - PianoKeyboardLayout.LowestMidiNote); }

        internal int FindGroup(double startMs)
        {
            int left = 0, right = Groups.Length;
            while (left < right)
            { int middle = left + (right - left) / 2; if (Groups[middle].StartMs < startMs) left = middle + 1; else right = middle; }
            return left < Groups.Length && Groups[left].StartMs == startMs ? left : -1;
        }
    }

    internal sealed class ManualPianoStepState31710
    {
        internal readonly double GuidePositionMs, StartMs;
        internal readonly int GroupIndex, GroupCount;
        internal readonly bool IsWaiting, AllCompleted;
        internal readonly int[] RequiredPitches, CompletedPitches, RemainingPitches;
        internal ManualPianoStepState31710(double positionMs, int groupIndex, int groupCount, double startMs,
            bool waiting, bool allCompleted, ulong required, ulong completed)
        {
            GuidePositionMs = positionMs; GroupIndex = groupIndex; GroupCount = groupCount; StartMs = startMs;
            IsWaiting = waiting; AllCompleted = allCompleted;
            RequiredPitches = Pitches(required); CompletedPitches = Pitches(completed); RemainingPitches = Pitches(required & ~completed);
        }
        private static int[] Pitches(ulong mask)
        { return Enumerable.Range(PianoKeyboardLayout.LowestMidiNote, PianoKeyboardLayout.HighestMidiNote - PianoKeyboardLayout.LowestMidiNote + 1)
            .Where(pitch => (mask & ManualPianoStepGuide31710.PitchBit(pitch)) != 0).ToArray(); }
    }
}
