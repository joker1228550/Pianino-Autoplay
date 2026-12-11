using System;
using System.Collections.Generic;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class AssistSnapshot3187
    {
        internal readonly double Position, Duration;
        internal readonly bool Paused, Completed, Stopped;
        internal readonly string PauseReason;
        internal readonly PerformanceSnapshot3187 Points;
        internal readonly int[] HeldPitches;
        internal readonly int UserNotes, ProgramNotes;
        internal AssistSnapshot3187(double position, double duration, bool paused, bool completed, bool stopped,
            string reason, PerformanceSnapshot3187 points, int[] held, int userNotes, int programNotes)
        {
            Position = position; Duration = duration; Paused = paused; Completed = completed; Stopped = stopped;
            PauseReason = reason; Points = points; HeldPitches = held; UserNotes = userNotes; ProgramNotes = programNotes;
        }
    }

    /// <summary>
    /// Single synchronized song clock, score matcher and recorded-piano accompaniment.
    /// Deliberately local audio only: negative automatic voice IDs and positive physical
    /// key IDs never share a release. This class has no Windows input injection path.
    /// </summary>
    internal sealed class AssistLocalTransport3187
    {
        private sealed class Edge
        {
            internal double At;
            internal int Voice, Pitch;
            internal bool Down;
        }
        private readonly object sync = new object();
        private readonly Edge[] program;
        private readonly RhythmPerformance3187 rhythm;
        private readonly Func<double> clock;
        private readonly Action<int,int> noteOn;
        private readonly Action<int> noteOff;
        private readonly Action silence;
        private readonly Dictionary<int,int> automatic = new Dictionary<int,int>();
        private readonly Dictionary<int,int> physicalSounding = new Dictionary<int,int>();
        private readonly HashSet<int> physicalDown = new HashSet<int>();
        private readonly double duration, timingOffset;
        private readonly int userCount, programCount;
        private int cursor;
        private double position, lastWall;
        private bool paused, completed, stopped;
        private string reason = "";
        internal const double MaximumClockGapMs = 100;

        internal AssistLocalTransport3187(IEnumerable<PerformanceAssignment3187> source, double timingOffsetMs,
            Func<double> clockMilliseconds, Action<int,int> on, Action<int> off, Action silence,
            double leadInMs = 3000)
        {
            if (source == null || clockMilliseconds == null || on == null || off == null || silence == null ||
                !PerformanceNote3187.Finite(leadInMs) || leadInMs < 0 || leadInMs > 5000 ||
                !PerformanceNote3187.Finite(timingOffsetMs) || Math.Abs(timingOffsetMs) > 250)
                throw new ArgumentException("Invalid assist session");
            var chart = source.ToArray();
            if (chart.Length == 0 || chart.Length > 2000000 ||
                chart.Any(a => a == null || a.Note == null || a.Owner == NoteOwner3187.Unavailable ||
                    !PerformanceNote3187.Finite(a.Note.End) || a.Note.End > 4 * 60 * 60 * 1000.0) ||
                chart.Select(a => a.Note.Id).Distinct().Count() != chart.Length)
                throw new ArgumentException("Недоступные или неподдерживаемые ноты в партии.");
            userCount = chart.Count(a => a.Owner == NoteOwner3187.User);
            programCount = chart.Count(a => a.Owner == NoteOwner3187.Program);
            if (userCount == 0 || programCount == 0)
                throw new ArgumentException("Для совместной игры нужны обе партии. Выберите другую сложность или композицию.");
            if (chart.Any(a => a.Owner == NoteOwner3187.User && a.Note.Key <= 0))
                throw new ArgumentException("Нота пользователя не сопоставлена с клавиатурой.");
            timingOffset = timingOffsetMs; clock = clockMilliseconds; noteOn = on; noteOff = off; this.silence = silence;
            // Allocate unique voice identities by event, never by pitch or virtual key.
            var edges = new List<Edge>(programCount * 2); int voice = 0;
            foreach (var a in chart.Where(x => x.Owner == NoteOwner3187.Program))
            {
                if (!a.Note.AutoSupported) throw new ArgumentException("Недоступная нота аккомпанемента.");
                int id = --voice;
                edges.Add(new Edge { At = a.Note.Start, Voice = id, Pitch = a.Note.Pitch, Down = true });
                edges.Add(new Edge { At = a.Note.End, Voice = id, Pitch = a.Note.Pitch, Down = false });
            }
            program = edges.OrderBy(e => e.At).ThenBy(e => e.Down).ThenBy(e => e.Voice).ToArray();
            int simultaneous = 0;
            foreach (var edge in program)
            {
                simultaneous += edge.Down ? 1 : -1;
                // Leave headroom for the human's sounding voices in the existing
                // bounded 128-voice piano mixer; don't silently drop dense passages.
                if (simultaneous < 0 || simultaneous > 96)
                    throw new ArgumentException("Аккомпанемент превышает допустимую полифонию локального пианино.");
            }
            rhythm = new RhythmPerformance3187(chart,timingOffsetMs);
            duration = chart.Max(a => a.Note.End) + Math.Max(400,130 + timingOffsetMs + 50);
            position = -leadInMs;
            lastWall = clock();
            if (!PerformanceNote3187.Finite(lastWall)) throw new ArgumentException("Invalid clock");
        }

        // All scheduler ticks, physical edges and explicit pause/resume use the
        // same lock and clock. A stalled worker pauses rather than bursts overdue
        // attacks or retrospectively charging misses for a machine stall.
        private void AdvanceLocked(bool foreground)
        {
            if (stopped || completed) return;
            if (!foreground) { PauseLocked("Фокус изменился. Продолжите вручную."); return; }
            if (paused) return;
            double now = clock();
            double delta = now - lastWall;
            if (!PerformanceNote3187.Finite(now) || !PerformanceNote3187.Finite(delta) || delta < 0 || delta > MaximumClockGapMs)
            { PauseLocked("Задержка исполнения. Продолжите вручную."); return; }
            lastWall = now; position = Math.Min(duration, position + delta);
            while (cursor < program.Length && program[cursor].At <= position)
            {
                var edge = program[cursor++];
                if (edge.Down) { automatic.Add(edge.Voice,edge.Pitch); noteOn(edge.Voice,edge.Pitch); }
                else if (automatic.Remove(edge.Voice)) noteOff(edge.Voice);
            }
            rhythm.Advance(position);
            if (position >= duration)
            {
                rhythm.Finish(); completed = true;
                automatic.Clear(); physicalSounding.Clear(); physicalDown.Clear(); silence();
            }
        }
        private void PauseLocked(string message)
        {
            if (stopped || completed || paused) return;
            paused = true; reason = message ?? ""; rhythm.SetPaused(true);
            physicalSounding.Clear();
            silence();
        }
        internal void Tick(bool foreground)
        { lock (sync) AdvanceLocked(foreground); }
        internal void Pause(string message)
        { lock (sync) PauseLocked(message); }
        internal bool Resume(bool foreground)
        {
            lock (sync)
            {
                if (stopped || completed || !paused || !foreground) return false;
                double now = clock();
                if (!PerformanceNote3187.Finite(now)) return false;
                lastWall = now; paused = false; reason = ""; rhythm.SetPaused(false);
                // The score position was frozen. Resume only sustains that were
                // actually active at that position, not expired attacks or human holds.
                foreach (var pair in automatic.OrderBy(p => p.Key)) noteOn(pair.Key,pair.Value);
                return true;
            }
        }
        internal HitGrade3187 Observe(int key, int pitch, bool down, bool eligible, bool foreground, bool injected = false)
        {
            lock (sync)
            {
                if (key <= 0 || injected || stopped || completed) return HitGrade3187.Ignored;
                AdvanceLocked(foreground);
                if (!down)
                {
                    // A release may retire a previously owned key even after
                    // focus loss; never turn a foreign key into a new attack.
                    physicalDown.Remove(key);
                    if (physicalSounding.Remove(key)) noteOff(key);
                    return HitGrade3187.Ignored;
                }
                if (!foreground || !physicalDown.Add(key) || paused || completed || !eligible || pitch < 0 || pitch > 127)
                    return HitGrade3187.Ignored;
                if (position < -130 + timingOffset) return HitGrade3187.Ignored;
                physicalSounding[key] = pitch;
                noteOn(key,pitch);
                return rhythm.Attack(pitch,position,false,false);
            }
        }
        internal AssistSnapshot3187 Capture()
        {
            lock (sync)
                return new AssistSnapshot3187(position,duration,paused,completed,stopped,reason,rhythm.Snapshot(),
                    physicalSounding.Values.Distinct().OrderBy(x => x).ToArray(),userCount,programCount);
        }
        internal Dictionary<int,HitGrade3187> Grades(IEnumerable<int> ids)
        {
            lock (sync)
            {
                var result = new Dictionary<int,HitGrade3187>();
                foreach (int id in ids)
                {
                    HitGrade3187 grade;
                    if (rhythm.TryGrade(id,out grade)) result[id] = grade;
                }
                return result;
            }
        }
        internal void Stop()
        {
            lock (sync)
            {
                if (stopped || completed) return;
                stopped = true; automatic.Clear(); physicalSounding.Clear(); physicalDown.Clear(); silence();
                // Stopping is not a completed chart. Do not mark the remaining
                // notes missed or advertise a personal record.
            }
        }
    }
}
