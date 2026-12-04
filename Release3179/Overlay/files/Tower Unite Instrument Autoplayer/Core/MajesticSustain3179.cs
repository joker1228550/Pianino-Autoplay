using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading;
using Melanchall.DryWetMidi.Core;
using Melanchall.DryWetMidi.Interaction;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Compact provenance for program-generated articulations. Original attacks
    // are never inferred from short inter-note gaps. The entire projection must
    // still match before this state may remove or join any saved note.
    public sealed class MajesticSustainPlan3179
    {
        public int Version { get; set; } = 1;
        public string ProjectionSha256 { get; set; } = "";
        public string MappingsSha256 { get; set; } = "";
        public int NormalDelayMs { get; set; }
        public int TimingReferenceNormalMs { get; set; }
        public List<MajesticSustainSpan3179> Spans { get; set; } = new List<MajesticSustainSpan3179>();

        internal static MajesticSustainPlan3179 CopyValidated(MajesticSustainPlan3179 source)
        {
            if (source == null) return null;
            if (source.Version != 1 || !OriginalMidiArchive.IsValidHash(source.ProjectionSha256)
                || !OriginalMidiArchive.IsValidHash(source.MappingsSha256)
                || source.Spans == null || source.Spans.Count > 500000)
                throw new AutoplayerLoadFailedException("Некорректные данные подготовки длинных нот.");
            var result = new MajesticSustainPlan3179 { ProjectionSha256 = source.ProjectionSha256, MappingsSha256 = source.MappingsSha256,
                NormalDelayMs = Autoplayer.ValidTiming(source.NormalDelayMs, 1, 3600000),
                TimingReferenceNormalMs = Autoplayer.ValidTiming(source.TimingReferenceNormalMs, 1, 3600000) };
            int total = 0;
            foreach (var span in source.Spans)
            {
                if (span == null || !Finite(span.StartMs) || !Finite(span.EndMs) || span.StartMs < 0
                    || span.EndMs <= span.StartMs || span.EndMs > 86400000 || span.Pitch < PianoKeyboardLayout.LowestMidiNote
                    || span.Pitch > PianoKeyboardLayout.HighestMidiNote || span.RepeatsMs == null
                    || span.RepeatsMs.Count == 0 || span.RepeatsMs.Count > 500000 - total)
                    throw new AutoplayerLoadFailedException("Некорректная длительность подготовленной ноты.");
                total += span.RepeatsMs.Count;
                var copy = new MajesticSustainSpan3179 { Pitch = span.Pitch, StartMs = span.StartMs, EndMs = span.EndMs };
                double previous = span.StartMs;
                foreach (double at in span.RepeatsMs)
                {
                    if (!Finite(at) || at <= previous || at >= span.EndMs)
                        throw new AutoplayerLoadFailedException("Некорректное начало повторной ноты.");
                    copy.RepeatsMs.Add(at); previous = at;
                }
                result.Spans.Add(copy);
            }
            return result;
        }

        private static bool Finite(double value) { return !double.IsNaN(value) && !double.IsInfinity(value); }
    }

    public sealed class MajesticSustainSpan3179
    {
        public int Pitch { get; set; }
        public double StartMs { get; set; }
        public double EndMs { get; set; }
        public List<double> RepeatsMs { get; set; } = new List<double>();
    }

    internal static class MajesticSustain3179
    {
        // A conservative working envelope, not a claim that every game key has
        // been acoustically calibrated. The reserve also covers the sender's
        // maximum permitted transient onset lateness (250 ms).
        internal const double MinimumRepeatGapMs = 2000;
        internal const double SoundTailMs = 2000;
        internal const double TailReserveMs = 250;
        internal const double MinimumRemainingMs = SoundTailMs + TailReserveMs;
        internal const double MinimumSustainedDurationMs = MinimumRepeatGapMs + MinimumRemainingMs;
        private const double Epsilon = 0.00001;

        private sealed class Voice
        {
            internal TimedNoteEvent Segment;
            internal double Origin, End, NextSameKey;
            internal MajesticSustainSpan3179 Span;
        }

        internal static string ProjectionHash(IList<TimedNoteEvent> notes)
        {
            using (var buffer = new MemoryStream())
            {
                using (var writer = new BinaryWriter(buffer, System.Text.Encoding.UTF8, true))
                {
                    writer.Write(notes.Count);
                    foreach (var note in notes)
                    {
                        // Framework JSON round trips differ by a few binary ULPs.
                        // Ten nanoseconds is far below the musical/sender limits.
                        writer.Write(Math.Round(note.StartMs, 5)); writer.Write(Math.Round(note.DurationMs, 5));
                        writer.Write(note.MidiNoteNumber); writer.Write(note.Velocity); writer.Write((int)note.Character);
                    }
                }
                buffer.Position = 0;
                using (var sha = SHA256.Create())
                    return BitConverter.ToString(sha.ComputeHash(buffer)).Replace("-", "").ToLowerInvariant();
            }
        }

        internal static bool SameNotes(IList<TimedNoteEvent> left, IList<TimedNoteEvent> right)
        {
            if (left.Count != right.Count) return false;
            for (int i = 0; i < left.Count; i++)
                if (left[i].MidiNoteNumber != right[i].MidiNoteNumber || left[i].Character != right[i].Character
                    || left[i].Velocity != right[i].Velocity || Math.Abs(left[i].StartMs - right[i].StartMs) > Epsilon
                    || Math.Abs(left[i].DurationMs - right[i].DurationMs) > Epsilon) return false;
            return true;
        }

        // Returns an independently owned projection only when every claimed
        // repeat and segment boundary is verified against the saved fingerprint.
        internal static bool TryRestore(SongDocument document, out List<TimedNoteEvent> originals, out int removed)
        {
            originals = null; removed = 0;
            var plan = document.MajesticSustain;
            if (plan == null || plan.ProjectionSha256 != ProjectionHash(document.TimedNotes)) return false;
            var byKey = new Dictionary<Tuple<int, double>, TimedNoteEvent>();
            foreach (var note in document.TimedNotes)
            {
                var key = Tuple.Create(note.MidiNoteNumber, Math.Round(note.StartMs, 5));
                if (byKey.ContainsKey(key)) return false;
                byKey.Add(key, note);
            }
            var remove = new HashSet<TimedNoteEvent>();
            var restoreEnds = new Dictionary<TimedNoteEvent, double>();
            foreach (var span in plan.Spans)
            {
                TimedNoteEvent first;
                if (!byKey.TryGetValue(Tuple.Create(span.Pitch, Math.Round(span.StartMs, 5)), out first)
                    || restoreEnds.ContainsKey(first) || remove.Contains(first)) return false;
                TimedNoteEvent previous = first;
                foreach (double at in span.RepeatsMs)
                {
                    TimedNoteEvent next;
                    if (Math.Abs(previous.StartMs + previous.DurationMs - at) > Epsilon
                        || !byKey.TryGetValue(Tuple.Create(span.Pitch, Math.Round(at, 5)), out next)
                        || next.Velocity != first.Velocity || next.Character != first.Character
                        || restoreEnds.ContainsKey(next) || !remove.Add(next)) return false;
                    previous = next;
                }
                if (Math.Abs(previous.StartMs + previous.DurationMs - span.EndMs) > Epsilon) return false;
                restoreEnds.Add(first, span.EndMs);
            }
            originals = new List<TimedNoteEvent>(document.TimedNotes.Count - remove.Count);
            foreach (var note in document.TimedNotes)
            {
                if (remove.Contains(note)) continue;
                var copy = SongDocumentCodec.CloneTimedNote(note);
                double end; if (restoreEnds.TryGetValue(note, out end)) copy.DurationMs = end - copy.StartMs;
                originals.Add(copy);
            }
            removed = remove.Count;
            return true;
        }

        internal static PreparedSongDocument Prepare(PreparedSongDocument source, CancellationToken token, out int added)
        {
            token.ThrowIfCancellationRequested();
            var document = SongDocumentCodec.Prepare(source.Document).Document;
            List<TimedNoteEvent> restored; int ignored;
            if (TryRestore(document, out restored, out ignored)) document.TimedNotes = restored;
            document.MajesticSustain = null;
            Build(document, Grid(document, token), token, out added);
            document.Notes = SongDocumentCodec.BuildTimedNotation(document.TimedNotes);
            return SongDocumentCodec.Prepare(document);
        }

        private static string MappingsHash(IList<SongNoteMapping> mappings)
        {
            using (var buffer = new MemoryStream())
            {
                using (var writer = new BinaryWriter(buffer, System.Text.Encoding.UTF8, true))
                {
                    writer.Write(mappings.Count);
                    foreach (var mapping in mappings.OrderBy(value => value.From))
                    { writer.Write((int)mapping.From); writer.Write((int)mapping.To); }
                }
                buffer.Position = 0;
                using (var sha = SHA256.Create())
                    return BitConverter.ToString(sha.ComputeHash(buffer)).Replace("-", "").ToLowerInvariant();
            }
        }

        // A tempo or mapping edit may make a saved repeat too early or too close
        // to note-off. Validation can only remove owned repeats, never add new
        // ones or change original attacks. No archive/model/network is read.
        internal static void ProtectChangedPlayback(SongDocument document)
        {
            var plan = document.MajesticSustain;
            if (plan == null || (long)plan.NormalDelayMs * document.TimingReferenceNormalMs
                == (long)document.NormalDelayMs * plan.TimingReferenceNormalMs
                && plan.MappingsSha256 == MappingsHash(document.Mappings)) return;
            List<TimedNoteEvent> restored; int ignored;
            if (!TryRestore(document, out restored, out ignored)) { document.MajesticSustain = null; return; }
            var positions = plan.Spans.SelectMany(span => span.RepeatsMs).Distinct().OrderBy(at => at).ToArray();
            document.TimedNotes = restored; document.MajesticSustain = null;
            Build(document, positions, CancellationToken.None, out ignored, plan);
            document.Notes = SongDocumentCodec.BuildTimedNotation(document.TimedNotes);
        }

        private static void Build(SongDocument document, IEnumerable<double> positions, CancellationToken token, out int added,
            MajesticSustainPlan3179 retainedPlan = null)
        {
            double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
            var notes = document.TimedNotes;
            var retained = retainedPlan == null ? null : retainedPlan.Spans.ToDictionary(
                span => Tuple.Create(span.Pitch, Math.Round(span.StartMs, 5)),
                span => new HashSet<double>(span.RepeatsMs.Select(at => Math.Round(at, 5))));
            var mappings = document.Mappings.ToDictionary(mapping => mapping.From, mapping => mapping.To);
            var keys = new int[notes.Count];
            for (int i = 0; i < notes.Count; i++)
            {
                char mapped;
                var key = SongNotationParser.CreateNote(mappings.TryGetValue(notes[i].Character, out mapped) ? mapped : notes[i].Character);
                keys[i] = (int)key.NoteToPlay * 2 + (key.IsHighNote ? 1 : 0);
            }
            // A custom mapping may send different source pitches to one game
            // key. Original attacks on that resolved key still take priority.
            var nextKey = new Dictionary<int, double>();
            var nextTimes = new double[notes.Count];
            for (int i = notes.Count - 1; i >= 0; i--)
            {
                double next; nextTimes[i] = nextKey.TryGetValue(keys[i], out next) ? next : double.PositiveInfinity;
                nextKey[keys[i]] = notes[i].StartMs;
            }
            var active = new Dictionary<int, Voice>();
            var extra = new List<TimedNoteEvent>();
            var spans = new List<MajesticSustainSpan3179>();
            int cursor = 0, nearStart = 0, nearEnd = 0;
            double previousGrid = -1;
            foreach (double grid in positions)
            {
                token.ThrowIfCancellationRequested();
                // Revalidation may only retain an already reviewed pitch and
                // onset. A slower tempo can make other voices eligible at the
                // same grid time; those require a fresh explicit preparation.
                double at = retained == null ? SnapToExistingOnset(notes, grid, KeyboardArrangement3175.WindowMs / scale) : grid;
                if (at <= previousGrid + Epsilon) continue;
                previousGrid = at;
                while (cursor < notes.Count && notes[cursor].StartMs <= at)
                {
                    var note = notes[cursor];
                    active[keys[cursor]] = new Voice { Segment = note, Origin = note.StartMs,
                        End = note.StartMs + note.DurationMs, NextSameKey = nextTimes[cursor] };
                    cursor++;
                }
                foreach (int pitch in active.Where(pair => pair.Value.End <= at).Select(pair => pair.Key).ToArray()) active.Remove(pitch);
                while (nearStart < notes.Count && notes[nearStart].StartMs < at - 120 / scale) nearStart++;
                while (nearEnd < notes.Count && notes[nearEnd].StartMs <= at + 120 / scale) nearEnd++;
                var candidates = new List<Voice>();
                foreach (var chord in active.Values.GroupBy(voice => voice.Origin))
                {
                    var members = chord.ToList();
                    if (members.Count > 6 || members.Any(voice =>
                        (at - voice.Segment.StartMs) * scale + Epsilon < MinimumRepeatGapMs
                        || (Math.Min(voice.End, voice.NextSameKey) - at) * scale + Epsilon < MinimumRemainingMs
                        || !WasReviewed(voice, at, retained))) continue;
                    candidates.AddRange(members);
                }
                if (candidates.Count == 0 || candidates.Count > 6 || nearEnd - nearStart + candidates.Count > 6) continue;
                foreach (var voice in candidates)
                {
                    if (voice.Span == null)
                    {
                        voice.Span = new MajesticSustainSpan3179 { Pitch = voice.Segment.MidiNoteNumber,
                            StartMs = voice.Origin, EndMs = voice.End };
                        spans.Add(voice.Span);
                    }
                    var repeat = SongDocumentCodec.CloneTimedNote(voice.Segment);
                    repeat.StartMs = at; repeat.DurationMs = voice.End - at;
                    voice.Segment.DurationMs = at - voice.Segment.StartMs;
                    voice.Segment = repeat; voice.Span.RepeatsMs.Add(at); extra.Add(repeat);
                }
            }
            added = extra.Count;
            if (added == 0) return;
            document.TimedNotes = notes.Concat(extra).OrderBy(n => n.StartMs).ThenBy(n => n.MidiNoteNumber).ToList();
            // This is now an explicitly prepared keyboard projection. Without
            // its existing format marker, opening a native-MIDI document would
            // rebuild the projection and silently discard the reviewed repeats.
            if (document.MidiEvents.Count > 0) document.KeyboardAdaptationVersion = 1;
            document.MajesticSustain = new MajesticSustainPlan3179 { Spans = spans,
                NormalDelayMs = document.NormalDelayMs, TimingReferenceNormalMs = document.TimingReferenceNormalMs,
                MappingsSha256 = MappingsHash(document.Mappings),
                ProjectionSha256 = ProjectionHash(document.TimedNotes) };
        }

        private static bool WasReviewed(Voice voice, double at, Dictionary<Tuple<int, double>, HashSet<double>> retained)
        {
            if (retained == null) return true;
            HashSet<double> positions;
            return retained.TryGetValue(Tuple.Create(voice.Segment.MidiNoteNumber, Math.Round(voice.Origin, 5)), out positions)
                && positions.Contains(Math.Round(at, 5));
        }

        private static double SnapToExistingOnset(List<TimedNoteEvent> notes, double at, double window)
        {
            int low = 0, high = notes.Count;
            while (low < high) { int middle = low + (high - low) / 2; if (notes[middle].StartMs < at) low = middle + 1; else high = middle; }
            double nearest = at, distance = window + 1;
            if (low > 0) { nearest = notes[low - 1].StartMs; distance = at - nearest; }
            if (low < notes.Count && Math.Abs(notes[low].StartMs - at) < distance)
            { nearest = notes[low].StartMs; distance = Math.Abs(nearest - at); }
            return distance <= window ? nearest : at;
        }

        private static IEnumerable<double> Grid(SongDocument document, CancellationToken token)
        {
            double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
            var musical = OriginalBeatGrid(document, scale, token);
            if (musical != null) return musical;
            // Without a trustworthy meter, reuse actual source attack times.
            // An otherwise isolated held chord has no competing rhythm, so it
            // can use the conservative two-second real-time spacing.
            var attacks = document.TimedNotes.Select(note => note.StartMs).Distinct().Take(2).ToArray();
            if (attacks.Length > 1) return document.TimedNotes.Select(note => note.StartMs).Distinct();
            var fallback = new List<double>();
            double first = attacks.Length == 0 ? 0 : attacks[0];
            for (double at = first + MinimumRepeatGapMs / scale; at < document.DurationMs && fallback.Count < 100000; at += MinimumRepeatGapMs / scale)
            { token.ThrowIfCancellationRequested(); fallback.Add(at); }
            return fallback;
        }

        private static List<double> OriginalBeatGrid(SongDocument document, double scale, CancellationToken token)
        {
            string hash = document.MusicWorkspace == null ? null : document.MusicWorkspace.OriginalMidiSha256;
            if (!OriginalMidiArchive.IsValidHash(hash)) return null;
            string path = Path.Combine(OriginalMidiArchive.DirectoryPath, hash + ".mid");
            try
            {
                if (!File.Exists(path) || new FileInfo(path).Length > 32 * 1024 * 1024) return null;
                byte[] bytes = File.ReadAllBytes(path);
                if (OriginalMidiArchive.Hash(bytes) != hash) return null;
                token.ThrowIfCancellationRequested();
                var file = MidiFile.Read(new MemoryStream(bytes));
                var division = file.TimeDivision as TicksPerQuarterNoteTimeDivision;
                if (division == null) return null;
                var map = file.GetTempoMap(); long quarter = division.TicksPerQuarterNote;
                double firstBeat = TimeConverter.ConvertTo<MetricTimeSpan>(quarter, map).TotalMicroseconds / 1000.0;
                if (quarter <= 0 || firstBeat <= 0) return null;
                long step = quarter;
                while (firstBeat * (step / quarter) * scale < MinimumRepeatGapMs) step *= 2;
                var result = new List<double>();
                for (long tick = step, visited = 0; visited < 100000; tick += step, visited++)
                {
                    token.ThrowIfCancellationRequested();
                    double at = TimeConverter.ConvertTo<MetricTimeSpan>(tick, map).TotalMicroseconds / 1000.0;
                    if (at >= document.DurationMs) break;
                    result.Add(at);
                }
                return result;
            }
            catch (IOException) { return null; }
            catch (UnauthorizedAccessException) { return null; }
            catch (InvalidOperationException) { return null; }
            catch (ArgumentException) { return null; }
        }
    }
}
