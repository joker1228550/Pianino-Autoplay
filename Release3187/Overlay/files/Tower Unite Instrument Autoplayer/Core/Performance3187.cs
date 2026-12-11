using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Pure, deterministic first-stage engine. No Windows input, transport or disk I/O.
    internal enum PerformanceLevel3187 { Beginner, Easy, Medium, Hard, Expert, Adaptive }
    internal enum NoteOwner3187 { User, Program, Unavailable }
    internal enum HitGrade3187 { Perfect, Great, Good, Miss, Wrong, Ignored }
    internal sealed class PerformanceNote3187
    {
        internal readonly long Id;
        internal readonly int Pitch, Key, Modifier, KeyPosition;
        internal readonly double Start, Duration, MelodyWeight;
        internal readonly bool AutoSupported;
        internal double End { get { return Start + Math.Max(1, Duration); } }
        internal PerformanceNote3187(long id, int pitch, int key, int modifier, int keyPosition,
            double start, double duration, double melodyWeight, bool autoSupported = true)
        {
            if (pitch < 0 || pitch > 127 || key < 0 || modifier < 0 || keyPosition < -1 ||
                !Finite(start) || !Finite(duration) || !Finite(start + duration) || !Finite(melodyWeight) ||
                start < 0 || duration < 0) throw new ArgumentOutOfRangeException("note");
            Id = id; Pitch = pitch; Key = key; Modifier = modifier; KeyPosition = keyPosition;
            Start = start; Duration = duration; MelodyWeight = melodyWeight; AutoSupported = autoSupported;
        }
        internal static bool Finite(double value) { return !Double.IsNaN(value) && !Double.IsInfinity(value); }
    }

    // Practice uses an immutable time-scaled projection. No changes to the
    // retained MIDI, document, physical calibration or global playback tempo.
    internal static class PerformanceTrainingTempo3187
    {
        internal static bool IsSupported(int percent)
        { return percent==100||percent==85||percent==70||percent==50; }

        internal static PerformanceNote3187[] Scale(PerformanceNote3187[] notes,int percent,CancellationToken token)
        {
            if(notes==null)throw new ArgumentNullException("notes");
            if(!IsSupported(percent)||notes.Length>2000000)throw new ArgumentOutOfRangeException("practice tempo");
            token.ThrowIfCancellationRequested();
            if(percent==100)return notes;
            double multiplier=100.0/percent;
            var result=new PerformanceNote3187[notes.Length];
            for(int i=0;i<notes.Length;i++)
            {
                if((i&1023)==0)token.ThrowIfCancellationRequested();
                var n=notes[i];
                if(n==null)throw new ArgumentException("Invalid note in practice chart");
                result[i]=new PerformanceNote3187(n.Id,n.Pitch,n.Key,n.Modifier,n.KeyPosition,
                    n.Start*multiplier,n.Duration*multiplier,n.MelodyWeight,n.AutoSupported);
            }
            token.ThrowIfCancellationRequested();
            return result;
        }
    }

    internal sealed class PerformanceProfile3187
    {
        internal readonly double NotesPerSecond, RepeatGapMs, TimingOffsetMs;
        internal readonly int ChordKeys, MaxTravel;
        private readonly HashSet<long> blockedPairs;
        private readonly string[] verifiedChords;
        private readonly bool requireVerifiedChords;
        internal PerformanceProfile3187(double notesPerSecond, int chordKeys, double repeatGapMs,
            int maxTravel, double timingOffsetMs, IEnumerable<long> blocked = null, IEnumerable<string> verified = null)
        {
            if (!PerformanceNote3187.Finite(notesPerSecond) || !PerformanceNote3187.Finite(repeatGapMs) ||
                !PerformanceNote3187.Finite(timingOffsetMs) || notesPerSecond <= 0 || notesPerSecond > 30 ||
                chordKeys < 1 || chordKeys > 10 || repeatGapMs < 15 || repeatGapMs > 2000 ||
                maxTravel < 0 || maxTravel > 200 || Math.Abs(timingOffsetMs) > 250)
                throw new ArgumentOutOfRangeException("profile");
            NotesPerSecond = notesPerSecond; ChordKeys = chordKeys; RepeatGapMs = repeatGapMs;
            MaxTravel = maxTravel; TimingOffsetMs = timingOffsetMs;
            blockedPairs = new HashSet<long>(blocked ?? Enumerable.Empty<long>());
            requireVerifiedChords = verified != null;
            verifiedChords = (verified ?? Enumerable.Empty<string>()).Distinct(StringComparer.Ordinal).ToArray();
            if (verifiedChords.Length > 256 || verifiedChords.Any(x => !TrainingChord3187.IsCanonical(x)))
                throw new ArgumentException("Invalid verified chord signatures");
        }
        internal static PerformanceProfile3187 Conservative()
        { return new PerformanceProfile3187(3, 1, 200, 8, 0, null, new string[0]); }
        internal static long Pair(int a, int b)
        { return ((long)Math.Min(a, b) << 32) | (uint)Math.Max(a, b); }
        internal bool PairAllowed(int a, int b) { return a != b && !blockedPairs.Contains(Pair(a, b)); }
        internal bool ChordAllowed(IEnumerable<PerformanceNote3187> notes)
        {
            var chord = notes.ToArray();
            if (chord.Length <= 1) return true;
            if (chord.Select(n => n.Modifier).Distinct().Count() != 1 || chord.Select(n => n.Key).Distinct().Count() != chord.Length) return false;
            if (!requireVerifiedChords) return true;
            return verifiedChords.Any(signature => TrainingChord3187.Covers(signature, chord[0].Modifier, chord.Select(n => n.Key)));
        }
    }

    internal sealed class PerformanceDifficulty3187
    {
        internal readonly int NoteCount, PeakPerSecond, PeakChord, Unavailable, PitchSpan, FastRepeats, ModifierTransitions;
        internal PerformanceDifficulty3187(int count, int density, int chord, int unavailable, int span, int repeats, int transitions)
        { NoteCount = count; PeakPerSecond = density; PeakChord = chord; Unavailable = unavailable; PitchSpan = span; FastRepeats = repeats; ModifierTransitions = transitions; }
    }

    internal sealed class PerformanceAssignment3187
    {
        internal readonly PerformanceNote3187 Note;
        internal readonly NoteOwner3187 Owner;
        internal PerformanceAssignment3187(PerformanceNote3187 note, NoteOwner3187 owner) { Note = note; Owner = owner; }
    }

    internal static class PerformancePlanner3187
    {
        private static PerformanceNote3187[] Ordered(IEnumerable<PerformanceNote3187> source, CancellationToken token)
        {
            if (source == null) throw new ArgumentNullException("source");
            var list = new List<PerformanceNote3187>();
            var ids = new HashSet<long>();
            foreach (var n in source)
            {
                if ((list.Count & 1023) == 0) token.ThrowIfCancellationRequested();
                if (n == null || !ids.Add(n.Id)) throw new ArgumentException("Invalid or duplicate note identity");
                list.Add(n);
                if (list.Count > 2000000) throw new ArgumentException("Chart exceeds the validated note limit");
            }
            return list.OrderBy(n => n.Start).ThenBy(n => n.Id).ToArray();
        }
        internal static PerformanceDifficulty3187 Analyze(IEnumerable<PerformanceNote3187> source, CancellationToken token = default(CancellationToken))
        {
            var notes = Ordered(source, token);
            int density = 0, chord = 0, repeats = 0, transitions = 0, left = 0, group = 0, modifier = -1;
            var last = new Dictionary<int, double>();
            for (int i = 0; i < notes.Length; i++)
            {
                if ((i & 1023) == 0) token.ThrowIfCancellationRequested();
                var n = notes[i];
                while (notes[left].Start <= n.Start - 1000) left++;
                density = Math.Max(density, i - left + 1);
                if (n.Start - notes[group].Start > 12) group = i;
                chord = Math.Max(chord, i - group + 1);
                double previous;
                if (last.TryGetValue(n.Key, out previous) && n.Start - previous < 100) repeats++;
                last[n.Key] = n.Start;
                if (modifier >= 0 && modifier != n.Modifier) transitions++;
                modifier = n.Modifier;
            }
            int span = notes.Length == 0 ? 0 : notes.Max(n => n.Pitch) - notes.Min(n => n.Pitch);
            return new PerformanceDifficulty3187(notes.Length, density, chord, notes.Count(n => !n.AutoSupported && n.Key == 0), span, repeats, transitions);
        }
        internal static PerformanceAssignment3187[] Plan(IEnumerable<PerformanceNote3187> source, PerformanceProfile3187 profile,
            PerformanceLevel3187 level, CancellationToken token = default(CancellationToken))
        {
            if (profile == null) throw new ArgumentNullException("profile");
            var notes = Ordered(source, token);
            int tier = level == PerformanceLevel3187.Adaptive ? 2 : (int)level;
            if (tier < 0 || tier > 4) throw new ArgumentOutOfRangeException("level");
            // Difficulty only reduces measured capacity. Expert never exceeds the profile.
            double[] fractions = { .30, .50, .72, .90, 1.0 };
            double fraction = fractions[tier];
            int cap = Math.Max(1, (int)Math.Floor(profile.NotesPerSecond * fraction));
            int chordCap = Math.Max(1, (int)Math.Floor(profile.ChordKeys * fraction));
            double repeat = profile.RepeatGapMs / Math.Max(.5, fraction);
            var owner = notes.Select(n => n.AutoSupported ? NoteOwner3187.Program : NoteOwner3187.Unavailable).ToArray();
            // Conservative conflict pass over the entire chart: if a shared physical
            // key or modifier overlaps, do not assign those affected attacks to the user.
            // End heaps grouped by modifier/key are represented as merged busy intervals;
            // two scans cover previous and future overlaps without a quadratic dense-chart pass.
            var conflict = new bool[notes.Length];
            var keyEnd = new Dictionary<int, double>();
            var modifierEnd = new Dictionary<int, double>();
            for (int i = 0; i < notes.Length; i++)
            {
                if ((i & 1023) == 0) token.ThrowIfCancellationRequested();
                var n = notes[i]; double end;
                if (n.Key > 0 && keyEnd.TryGetValue(n.Key, out end) && end > n.Start) conflict[i] = true;
                if (modifierEnd.Any(pair => pair.Key != n.Modifier && pair.Value > n.Start)) conflict[i] = true;
                if (n.Key > 0) keyEnd[n.Key] = Math.Max(keyEnd.TryGetValue(n.Key, out end) ? end : 0, n.End);
                modifierEnd[n.Modifier] = Math.Max(modifierEnd.TryGetValue(n.Modifier, out end) ? end : 0, n.End);
            }
            var keyStart = new Dictionary<int, double>(); var modifierStart = new Dictionary<int, double>();
            for (int i = notes.Length - 1; i >= 0; i--)
            {
                if ((i & 1023) == 0) token.ThrowIfCancellationRequested();
                var n = notes[i]; double start;
                if (n.Key > 0 && keyStart.TryGetValue(n.Key, out start) && start < n.End) conflict[i] = true;
                if (modifierStart.Any(pair => pair.Key != n.Modifier && pair.Value < n.End)) conflict[i] = true;
                if (n.Key > 0) keyStart[n.Key] = n.Start;
                modifierStart[n.Modifier] = n.Start;
            }
            var recent = new Queue<double>(); var lastAttack = new Dictionary<int, double>();
            var held = new List<PerformanceNote3187>(); int previousPosition = -1;
            for (int first = 0; first < notes.Length;)
            {
                token.ThrowIfCancellationRequested();
                int end = first + 1;
                while (end < notes.Length && notes[end].Start - notes[first].Start <= 12) end++;
                double at = notes[first].Start;
                while (recent.Count > 0 && recent.Peek() <= at - 1012) recent.Dequeue();
                held.RemoveAll(n => n.End <= at);
                // Simultaneous verified chords use measured chord feasibility,
                // not the distance limit between consecutive attacks.
                int previousGroupPosition = previousPosition;
                bool acceptedInGroup = false;
                // Favor the melody, then smooth physical transitions, stable ID ties.
                foreach (int i in Enumerable.Range(first, end - first).OrderByDescending(i => notes[i].MelodyWeight)
                    .ThenBy(i => previousPosition < 0 ? 0 : Math.Abs(notes[i].KeyPosition - previousPosition)).ThenBy(i => notes[i].Id))
                {
                    var n = notes[i]; double last;
                    if (recent.Count >= cap || held.Count >= chordCap || conflict[i] || n.Key == 0 || n.KeyPosition < 0 ||
                        !acceptedInGroup && previousGroupPosition >= 0 && Math.Abs(n.KeyPosition - previousGroupPosition) > profile.MaxTravel ||
                        lastAttack.TryGetValue(n.Key, out last) && n.Start - last < repeat ||
                        held.Any(h => h.Modifier != n.Modifier || !profile.PairAllowed(h.Key, n.Key)) ||
                        !profile.ChordAllowed(held.Concat(new[] { n }))) continue;
                    owner[i] = NoteOwner3187.User; held.Add(n);
                    // Group anchor makes the rolling budget deterministic despite same-group priority ordering.
                    recent.Enqueue(at); lastAttack[n.Key] = n.Start; previousPosition = n.KeyPosition; acceptedInGroup = true;
                }
                first = end;
            }
            return notes.Select((n, i) => new PerformanceAssignment3187(n, owner[i])).ToArray();
        }
    }

    internal sealed class PerformanceSnapshot3187
    {
        internal readonly long Score;
        internal readonly int Combo, BestCombo, Multiplier, Perfect, Great, Good, Miss, Wrong;
        internal readonly bool TimingRated;
        internal int Hits { get { return Perfect + Great + Good; } }
        internal double Accuracy
        {
            get
            {
                long total = (long)Hits + Miss + Wrong;
                return total == 0 ? 1 : (100.0 * Perfect + 75.0 * Great + 50.0 * Good) / (100.0 * total);
            }
        }
        internal PerformanceSnapshot3187(long score, int combo, int best, int multiplier, int perfect, int great,
            int good, int miss, int wrong, bool timingRated)
        { Score = score; Combo = combo; BestCombo = best; Multiplier = multiplier; Perfect = perfect; Great = great; Good = good; Miss = miss; Wrong = wrong; TimingRated = timingRated; }
    }

    // Presentation only; the displayed numbers always come from the scorer.
    internal struct PerformancePulseFrame3187
    {
        internal readonly float Gain, Combo, Milestone, Break;
        internal PerformancePulseFrame3187(float gain,float combo,float milestone,float broken)
        {Gain=gain;Combo=combo;Milestone=milestone;Break=broken;}
        internal int PaintKey
        {get{return (int)(Gain*12)|((int)(Combo*12)<<4)|((int)(Milestone*12)<<8)|((int)(Break*12)<<12);}}
    }

    internal sealed class PerformancePulse3187
    {
        private PerformanceSnapshot3187 last;
        private double gain=-10000,combo=-10000,milestone=-10000,broken=-10000,previousTime=-10000;
        internal void Reset(){last=null;gain=combo=milestone=broken=previousTime=-10000;}
        private static float Fade(double now,double start,double duration)
        {return (float)Math.Max(0,Math.Min(1,1-(now-start)/duration));}
        internal PerformancePulseFrame3187 Update(PerformanceSnapshot3187 value,double now,bool quiet)
        {
            if(value==null||!PerformanceNote3187.Finite(now)){Reset();return default(PerformancePulseFrame3187);}
            if(last==null||now<previousTime||value.Score<last.Score)
            {Reset();last=value;previousTime=now;return default(PerformancePulseFrame3187);}
            if(quiet){gain=combo=milestone=broken=-10000;last=value;previousTime=now;return default(PerformancePulseFrame3187);}
            if(value.Score>last.Score)gain=now;
            if(value.Combo>last.Combo)
            {
                combo=now;broken=-10000;
                if(value.Multiplier>last.Multiplier||value.Combo/10>last.Combo/10)milestone=now;
            }
            else if(value.Combo<last.Combo){broken=now;combo=milestone=-10000;}
            last=value;previousTime=now;
            return new PerformancePulseFrame3187(Fade(now,gain,280),Fade(now,combo,360),
                Fade(now,milestone,620),Fade(now,broken,400));
        }
    }

    internal sealed class PerformancePoints3187
    {
        private long score; private int combo, best, perfect, great, good, miss, wrong;
        private readonly bool timingRated;
        internal PerformancePoints3187(bool timingRated) { this.timingRated = timingRated; }
        internal static int MultiplierFor(int streak) { return streak >= 50 ? 4 : streak >= 25 ? 3 : streak >= 10 ? 2 : 1; }
        internal void Apply(HitGrade3187 grade)
        {
            if (grade == HitGrade3187.Ignored) return;
            if (grade == HitGrade3187.Miss || grade == HitGrade3187.Wrong)
            { if (grade == HitGrade3187.Miss) miss++; else wrong++; combo = 0; return; }
            combo++; best = Math.Max(best, combo);
            int value = grade == HitGrade3187.Perfect ? 100 : grade == HitGrade3187.Great ? 75 : 50;
            if (grade == HitGrade3187.Perfect) perfect++; else if (grade == HitGrade3187.Great) great++; else good++;
            score = checked(score + (long)value * MultiplierFor(combo));
        }
        internal PerformanceSnapshot3187 Snapshot()
        { return new PerformanceSnapshot3187(score, combo, best, MultiplierFor(combo), perfect, great, good, miss, wrong, timingRated); }
    }

    // Existing step mode is not a real-time rhythm assessment. One accepted pitch/onset
    // earns one attack even if the source contains doubled unison MIDI voices.
    internal sealed class StepPerformance3187
    {
        private readonly PerformancePoints3187 points = new PerformancePoints3187(false);
        private readonly HashSet<Tuple<double, int>> accepted = new HashSet<Tuple<double, int>>();
        internal void Attack(int pitch, double? acceptedOnset)
        {
            if (!acceptedOnset.HasValue) { points.Apply(HitGrade3187.Wrong); return; }
            if (!PerformanceNote3187.Finite(acceptedOnset.Value)) return;
            if (accepted.Add(Tuple.Create(acceptedOnset.Value, pitch))) points.Apply(HitGrade3187.Perfect);
        }
        internal PerformanceSnapshot3187 Snapshot() { return points.Snapshot(); }
        internal static string Summary(PerformanceSnapshot3187 value)
        {
            if(value==null||value.TimingRated)return "";
            return "Очки: "+value.Score+" · Верных: "+value.Hits+" · Ошибок: "+value.Wrong+" · Серия: "+value.BestCombo;
        }
    }

    internal sealed class RhythmPerformance3187
    {
        private sealed class Expected
        {
            internal PerformanceNote3187 Note;
            internal bool Done;
            internal HitGrade3187 Grade;
            internal double Window;
        }
        private readonly List<Expected> expected = new List<Expected>();
        private readonly List<Expected> deadlines = new List<Expected>();
        private readonly Dictionary<long, Expected> byId = new Dictionary<long, Expected>();
        private readonly Dictionary<int, List<Expected>> lanes = new Dictionary<int, List<Expected>>();
        private readonly PerformancePoints3187 points = new PerformancePoints3187(true);
        private readonly double offset;
        private int expiry;
        private double position = -Double.MaxValue;
        private bool paused, ended;
        internal RhythmPerformance3187(IEnumerable<PerformanceAssignment3187> chart, double timingOffsetMs)
        {
            if (chart == null || !PerformanceNote3187.Finite(timingOffsetMs) || Math.Abs(timingOffsetMs) > 250) throw new ArgumentException("chart");
            offset = timingOffsetMs;
            AppendSeparatedPhrase(chart);
        }
        // The fixed chart uses this exactly once. Adaptive playback appends a
        // new, separated future phrase without touching any existing grade,
        // timing window, expiry cursor, score or combo.
        internal void AppendSeparatedPhrase(IEnumerable<PerformanceAssignment3187> chart)
        {
            if (chart == null || ended) throw new ArgumentException("chart");
            var fresh = chart.Where(a => a.Owner == NoteOwner3187.User).Select(a => a.Note)
                .GroupBy(n => Tuple.Create(n.Start, n.Pitch)).Select(g => g.OrderBy(n => n.Id).First())
                .OrderBy(n => n.Start).ThenBy(n => n.Id).Select(n => new Expected { Note = n, Window = 130 }).ToArray();
            if (fresh.Length == 0) return;
            if (fresh[0].Note.Start - 130 + offset <= position ||
                expected.Count > 0 && fresh[0].Note.Start - expected[expected.Count-1].Note.Start <= 260 ||
                fresh.Select(e=>e.Note.Id).Distinct().Count()!=fresh.Length || fresh.Any(e=>byId.ContainsKey(e.Note.Id)))
                throw new InvalidOperationException("Adaptive phrase would alter a committed timing window");
            foreach (var group in fresh.GroupBy(e => e.Note.Pitch))
            {
                var lane = group.ToArray();
                for (int i = 0; i < lane.Length; i++)
                {
                    double before = i == 0 ? Double.MaxValue : lane[i].Note.Start - lane[i - 1].Note.Start;
                    double after = i == lane.Length - 1 ? Double.MaxValue : lane[i + 1].Note.Start - lane[i].Note.Start;
                    lane[i].Window = Math.Min(130, Math.Min(before, after) * .49);
                }
                List<Expected> existing;
                if(!lanes.TryGetValue(group.Key,out existing)){existing=new List<Expected>();lanes.Add(group.Key,existing);}
                existing.AddRange(lane);
            }
            expected.AddRange(fresh);
            foreach(var e in fresh)byId.Add(e.Note.Id,e);
            deadlines.AddRange(fresh.OrderBy(e => e.Note.Start + e.Window).ThenBy(e => e.Note.Id));
        }
        internal void SetPaused(bool value) { paused = value; }
        internal bool TryGrade(long noteId, out HitGrade3187 grade)
        {
            Expected item;
            if (byId.TryGetValue(noteId, out item) && item.Done) { grade = item.Grade; return true; }
            grade = HitGrade3187.Ignored; return false;
        }
        internal void Advance(double songMs)
        {
            if (paused || ended) return;
            if (!PerformanceNote3187.Finite(songMs) || songMs < position) throw new ArgumentException("Non-monotonic song clock; create a new unranked session after seek");
            position = songMs;
            // Exact per-note deadline ordering keeps combo breaks chronological,
            // including closely spaced repetitions with narrower matching windows.
            while (expiry < deadlines.Count && deadlines[expiry].Note.Start + deadlines[expiry].Window + offset < songMs)
            {
                var e = deadlines[expiry++];
                if (!e.Done) { e.Done = true; e.Grade = HitGrade3187.Miss; points.Apply(HitGrade3187.Miss); }
            }
        }
        internal HitGrade3187 Attack(int pitch, double songMs, bool injected, bool repeat)
        {
            if (paused || ended || injected || repeat) return HitGrade3187.Ignored;
            Advance(songMs);
            List<Expected> lane; Expected best = null; double bestError = Double.MaxValue;
            if (lanes.TryGetValue(pitch, out lane))
            {
                int lo = 0, hi = lane.Count; double corrected = songMs - offset;
                while (lo < hi) { int m = lo + (hi - lo) / 2; if (lane[m].Note.Start < corrected - 130) lo = m + 1; else hi = m; }
                for (int i = lo; i < lane.Count && lane[i].Note.Start <= corrected + 130; i++)
                {
                    var e = lane[i]; double error = Math.Abs(corrected - e.Note.Start);
                    if (!e.Done && error <= e.Window && error < bestError) { best = e; bestError = error; }
                }
            }
            if (best == null) { points.Apply(HitGrade3187.Wrong); return HitGrade3187.Wrong; }
            best.Done = true;
            var grade = bestError <= Math.Min(40, best.Window) ? HitGrade3187.Perfect :
                bestError <= Math.Min(85, best.Window) ? HitGrade3187.Great : HitGrade3187.Good;
            best.Grade = grade; points.Apply(grade); return grade;
        }
        internal PerformanceSnapshot3187 Finish()
        {
            if (!ended) { foreach (var e in expected) if (!e.Done) { e.Done = true; e.Grade = HitGrade3187.Miss; points.Apply(HitGrade3187.Miss); } ended = true; }
            return points.Snapshot();
        }
        internal PerformanceSnapshot3187 Snapshot() { return points.Snapshot(); }
    }

    internal static class PerformanceCalibration3187
    {
        // The caller must pass correctly matched physical attacks from a separate
        // calibration exercise, never missed/wrong notes or automatic key events.
        internal static bool TryTimingOffset(IEnumerable<double> signedErrors, out double offset, out double spread)
        {
            offset = 0; spread = 0;
            if (signedErrors == null) return false;
            var sorted = signedErrors.Where(PerformanceNote3187.Finite).OrderBy(x => x).ToArray();
            if (sorted.Length < 12 || sorted.Any(x => Math.Abs(x) > 500)) return false;
            offset = Median(sorted);
            double center = offset;
            spread = Median(sorted.Select(x => Math.Abs(x - center)).OrderBy(x => x).ToArray());
            if (Math.Abs(offset) > 250 || spread > 100) { offset = 0; return false; }
            return true;
        }
        private static double Median(double[] values)
        { int middle = values.Length / 2; return values.Length % 2 == 0 ? (values[middle - 1] + values[middle]) / 2 : values[middle]; }
    }
}
