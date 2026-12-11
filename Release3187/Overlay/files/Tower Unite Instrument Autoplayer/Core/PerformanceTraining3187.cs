using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Signatures contain only tested piano physical keys, not raw global keystrokes.
    internal static class TrainingChord3187
    {
        internal static string Signature(int modifier, IEnumerable<int> keys)
        { return modifier.ToString(CultureInfo.InvariantCulture) + ":" + string.Join(",", keys.Distinct().OrderBy(k => k)); }
        private static bool Decode(string value, out int modifier, out int[] keys)
        {
            modifier = -1; keys = new int[0];
            if (string.IsNullOrEmpty(value) || value.Length > 64) return false;
            string[] parts = value.Split(':');
            if (parts.Length != 2 || !int.TryParse(parts[0], NumberStyles.None, CultureInfo.InvariantCulture, out modifier) ||
                modifier < 0 || modifier > 1) return false;
            var parsed = new List<int>();
            foreach (string part in parts[1].Split(','))
            {
                int key;
                if (!int.TryParse(part, NumberStyles.None, CultureInfo.InvariantCulture, out key) ||
                    key < 0x30 || key > 0x5A || key > 0x39 && key < 0x41) return false;
                parsed.Add(key);
            }
            keys = parsed.ToArray();
            return keys.Length >= 2 && keys.Length <= 5 && keys.Distinct().Count() == keys.Length &&
                Signature(modifier, keys) == value;
        }
        internal static bool IsCanonical(string value)
        { int modifier; int[] keys; return Decode(value, out modifier, out keys); }
        internal static int Count(string value)
        { int modifier; int[] keys; return Decode(value, out modifier, out keys) ? keys.Length : 0; }
        internal static bool Covers(string value, int modifier, IEnumerable<int> keys)
        {
            int stored; int[] verified;
            return Decode(value, out stored, out verified) && stored == modifier && keys.All(k => verified.Contains(k));
        }
    }

    internal sealed class TrainingGroup3187
    {
        internal readonly double Time, Window;
        internal readonly int Rate, Stage;
        internal readonly PerformanceNote3187[] Notes;
        internal TrainingGroup3187(double time, double window, int rate, int stage, IEnumerable<PerformanceNote3187> notes)
        {
            if (!PerformanceNote3187.Finite(time) || time < 0 || !PerformanceNote3187.Finite(window) ||
                window < 25 || window > 180 || rate < 0 || rate > 12 || stage < 0 || stage > 10 || notes == null)
                throw new ArgumentOutOfRangeException("exercise");
            Time = time; Window = window; Rate = rate; Stage = stage; Notes = notes.ToArray();
            if (Notes.Length < 1 || Notes.Length > 5 || Notes.Any(n => n == null || n.Key <= 0 || n.Start != Time) ||
                Notes.Select(n => n.Key).Distinct().Count() != Notes.Length || Notes.Select(n => n.Modifier).Distinct().Count() != 1)
                throw new ArgumentException("Invalid calibration group");
        }
        internal string ChordSignature
        { get { return TrainingChord3187.Signature(Notes[0].Modifier, Notes.Select(n => n.Key)); } }
    }

    internal sealed class PerformanceSkillRecord3187
    {
        public int Schema { get; set; }
        public string Layout { get; set; }
        public string TestedUtc { get; set; }
        public double NotesPerSecond { get; set; }
        public double RepeatGapMs { get; set; }
        public int MaxTravel { get; set; }
        public int ChordKeys { get; set; }
        public double TimingOffsetMs { get; set; }
        public double TimingSpreadMs { get; set; }
        public int Correct { get; set; }
        public int Total { get; set; }
        public int Wrong { get; set; }
        public string[] VerifiedChords { get; set; }
        internal PerformanceProfile3187 Build(string layout)
        {
            DateTime stamp;
            if (Schema != 1 || string.IsNullOrEmpty(layout) || Layout != layout || Layout.Length > 512 ||
                !DateTime.TryParseExact(TestedUtc, "o", CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out stamp) ||
                stamp.Kind != DateTimeKind.Utc || Correct < 12 || Correct > Total || Total > 256 ||
                Wrong < 0 || Wrong > 10000 || !PerformanceNote3187.Finite(TimingSpreadMs) || TimingSpreadMs < 0 || TimingSpreadMs > 100 ||
                NotesPerSecond < 1 || NotesPerSecond > 12 || RepeatGapMs < 70 || RepeatGapMs > 1000 ||
                ChordKeys < 1 || ChordKeys > 5 || MaxTravel < 1 || MaxTravel > 60 ||
                VerifiedChords == null || VerifiedChords.Length > 256 || VerifiedChords.Any(x => !TrainingChord3187.IsCanonical(x)) ||
                ChordKeys != Math.Max(1, VerifiedChords.Select(TrainingChord3187.Count).DefaultIfEmpty(1).Max()))
                throw new ArgumentException("Invalid calibration profile");
            return new PerformanceProfile3187(NotesPerSecond, ChordKeys, RepeatGapMs, MaxTravel, TimingOffsetMs,
                null, VerifiedChords);
        }
    }

    // One finite visual calibration. Physical key-down/up pairs only; no synthetic
    // input, no automatic performance score, no collection outside the owned dialog.
    internal sealed class CalibrationRun3187
    {
        private sealed class State
        {
            internal TrainingGroup3187 Group;
            internal bool Hit;
            internal double Error;
            internal Dictionary<int,double> Attacks = new Dictionary<int,double>();
        }
        private readonly State[] groups;
        private readonly Dictionary<int,int> held = new Dictionary<int,int>();
        private bool aborted, finished;
        private int wrong, firstPending;
        private double lastEvent = -Double.MaxValue;
        internal double EndMs { get; private set; }
        internal int Wrong { get { return wrong; } }
        internal bool Aborted { get { return aborted; } }
        internal int Correct { get { return groups.Count(s => s.Hit); } }
        internal int Count { get { return groups.Length; } }
        internal CalibrationRun3187(IEnumerable<TrainingGroup3187> source)
        {
            if (source == null) throw new ArgumentNullException("source");
            groups = source.OrderBy(g => g.Time).Select(g => new State { Group = g }).ToArray();
            if (groups.Length < 12 || groups.Length > 256 || groups.Select(s => s.Group.Time).Distinct().Count() != groups.Length)
                throw new ArgumentException("Invalid calibration timeline");
            EndMs = groups.Last().Group.Time + groups.Last().Group.Window + 250;
        }
        internal TrainingGroup3187[] Upcoming(double time, int count)
        { return groups.Where(g => !g.Hit && g.Group.Time + g.Group.Window >= time).Take(Math.Max(0, Math.Min(count, 5))).Select(g => g.Group).ToArray(); }
        internal void Abort()
        { aborted = true; held.Clear(); }
        internal void Observe(int key, int pitch, bool down, double time)
        {
            if (aborted || finished || !PerformanceNote3187.Finite(time) || time < lastEvent || key <= 0) return;
            lastEvent = time;
            if (!down) { held.Remove(key); return; }
            if (held.ContainsKey(key)) return;
            held[key] = pitch;
            if (time < 0 || time > EndMs) return;
            while (firstPending < groups.Length && groups[firstPending].Group.Time + groups[firstPending].Group.Window < time) firstPending++;
            State candidate = null; double distance = Double.MaxValue;
            for (int i = firstPending; i < groups.Length; i++)
            {
                State state = groups[i]; var group = state.Group;
                if (group.Time - 180 > time) break;
                double error = Math.Abs(time - group.Time);
                if (!state.Hit && error <= group.Window && error < distance &&
                    group.Notes.Any(n => n.Key == key && n.Pitch == pitch))
                { candidate = state; distance = error; }
            }
            if (candidate == null) { wrong = Math.Min(10000, wrong + 1); return; }
            candidate.Attacks[key] = time;
            var expected = candidate.Group.Notes;
            if (!expected.All(n => held.ContainsKey(n.Key) && held[n.Key] == n.Pitch && candidate.Attacks.ContainsKey(n.Key))) return;
            if (expected.Length > 1 && (held.Count != expected.Length ||
                candidate.Attacks.Values.Max() - candidate.Attacks.Values.Min() > 90)) return;
            candidate.Hit = true;
            candidate.Error = candidate.Attacks.Values.Average() - candidate.Group.Time;
        }
        internal bool TryComplete(double elapsed, string layout, DateTime now, out PerformanceSkillRecord3187 record)
        {
            record = null;
            if (aborted || finished || !PerformanceNote3187.Finite(elapsed) || elapsed < EndMs || string.IsNullOrEmpty(layout)) return false;
            finished = true; held.Clear();
            var warm = groups.Where(s => s.Group.Stage == 0).ToArray();
            double offset, spread;
            if (warm.Length < 12 || warm.Count(s => s.Hit) < Math.Ceiling(warm.Length * .75) ||
                !PerformanceCalibration3187.TryTimingOffset(warm.Where(s => s.Hit).Select(s => s.Error), out offset, out spread)) return false;
            int capacity = 1;
            var stable = new HashSet<int>();
            foreach (var stage in groups.Where(s => s.Group.Rate > 0 && s.Group.Notes.Length == 1)
                .GroupBy(s => s.Group.Rate).OrderBy(g => g.Key))
            {
                var targets = stage.ToArray();
                if (targets.Length < 8 || targets.Count(s => s.Hit && Math.Abs(s.Error - offset) <= Math.Min(85, s.Group.Window)) < Math.Ceiling(targets.Length * .8))
                    break;
                capacity = stage.Key; stable.Add(stage.Key);
            }
            // A noisy attempt does not grant an implausibly fast profile.
            if (wrong > groups.Length / 3) capacity = Math.Min(2, capacity);
            int travel = 1; double repeatGap = 350;
            for (int i = 1; i < groups.Length; i++)
            {
                var a = groups[i - 1]; var b = groups[i];
                if (!a.Hit || !b.Hit || a.Group.Stage != b.Group.Stage || a.Group.Notes.Length != 1 || b.Group.Notes.Length != 1 ||
                    !stable.Contains(b.Group.Rate)) continue;
                travel = Math.Max(travel, Math.Abs(a.Group.Notes[0].KeyPosition - b.Group.Notes[0].KeyPosition));
                if (a.Group.Notes[0].Key == b.Group.Notes[0].Key)
                    repeatGap = Math.Min(repeatGap, Math.Max(70, b.Group.Time + b.Error - a.Group.Time - a.Error));
            }
            // Verify a chord only if the very same physical combination was
            // actually held simultaneously on at least two attempts.
            string[] chords = groups.Where(s => s.Hit && s.Group.Notes.Length > 1)
                .GroupBy(s => s.Group.ChordSignature).Where(g => g.Count() >= 2)
                .Select(g => g.Key).Where(TrainingChord3187.IsCanonical).OrderBy(x => x, StringComparer.Ordinal).ToArray();
            record = new PerformanceSkillRecord3187
            {
                Schema = 1, Layout = layout, TestedUtc = now.ToUniversalTime().ToString("o", CultureInfo.InvariantCulture),
                NotesPerSecond = capacity, RepeatGapMs = Math.Max(70, repeatGap), MaxTravel = Math.Min(60, travel),
                ChordKeys = Math.Max(1, chords.Select(TrainingChord3187.Count).DefaultIfEmpty(1).Max()),
                TimingOffsetMs = offset, TimingSpreadMs = spread, Correct = Correct, Total = Count, Wrong = Wrong,
                VerifiedChords = chords
            };
            record.Build(layout);
            return true;
        }
    }
}
