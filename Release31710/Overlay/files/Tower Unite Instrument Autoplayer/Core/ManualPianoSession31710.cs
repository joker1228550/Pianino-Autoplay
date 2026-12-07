using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>A physical-key observer. It never schedules a score or sends Windows input.</summary>
    internal sealed class ManualPianoSession31710
    {
        private readonly HashSet<int> physicalDown = new HashSet<int>();
        private readonly Dictionary<int, ManualPianoKey31710> sounding = new Dictionary<int, ManualPianoKey31710>();
        private readonly Func<double> clockMilliseconds;
        private double segmentStart, retainedElapsed, lastElapsed;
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
            segmentStart = this.clockMilliseconds();
        }

        internal ManualPianoSession31710(PlaybackTimeline timeline, string songName, long revision, string sourceNotation,
            Func<double> clockMilliseconds = null, double leadInMs = 0)
            : this(songName, revision, timeline == null ? 0 : timeline.DurationMs, clockMilliseconds, leadInMs)
        {
            Timeline = timeline ?? throw new ArgumentNullException(nameof(timeline));
            SourceNotation = sourceNotation ?? "";
        }

        // A musical reference clock, not a claim that the user or game played
        // any scheduled note. Pause freezes it; the same session resumes it.
        private double ElapsedMs
        {
            get
            {
                double candidate = retainedElapsed + (IsPaused || IsEnded ? 0 : Math.Max(0, clockMilliseconds() - segmentStart));
                lastElapsed = Math.Max(lastElapsed, Math.Min(DurationMs + LeadInMs, candidate));
                return lastElapsed;
            }
        }
        // One clock covers both the falling-note intro and the song. Existing
        // UI consumers keep a non-negative song position; HUD/matching use the
        // signed reference so a t=0 note approaches the strike line in advance.
        internal double GuidePositionMs { get { return ElapsedMs - LeadInMs; } }
        internal double PositionMs { get { return Math.Max(0, GuidePositionMs); } }
        internal bool IsCountingIn { get { return !IsEnded && GuidePositionMs < 0; } }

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
            var note = new ManualPianoKey31710(virtualKey, character, shift, PianoKeyboardLayout.GetMidiNote(index, shift));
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
            retainedElapsed = ElapsedMs;
            segmentStart = clockMilliseconds();
            IsPaused = paused;
            Silence();
        }

        internal void End()
        { retainedElapsed = ElapsedMs; IsEnded = true; IsPaused = false; sounding.Clear(); physicalDown.Clear(); }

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
        internal ManualPianoKey31710(int virtualKey, char character, bool high, int pitch)
        { VirtualKey = virtualKey; BaseCharacter = character; High = high; MidiNote = pitch; }
    }

    internal sealed class ManualPianoKeyEventArgs31710 : EventArgs
    {
        internal readonly ManualPianoSession31710 Session;
        internal readonly ManualPianoKey31710 Key;
        internal readonly bool IsDown;
        internal readonly double PositionMs;
        internal ManualPianoKeyEventArgs31710(ManualPianoSession31710 session, ManualPianoKey31710 key, bool down)
        { Session = session; Key = key; IsDown = down; PositionMs = session.GuidePositionMs; }
    }
}
