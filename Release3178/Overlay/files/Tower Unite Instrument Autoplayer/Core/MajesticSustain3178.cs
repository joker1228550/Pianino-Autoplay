using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using Melanchall.DryWetMidi.Core;
using Melanchall.DryWetMidi.Interaction;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Majestic sounds a note once. Sustain is therefore an explicit, reviewed
    // keyboard arrangement, never a change to the original MIDI or native player.
    internal static class MajesticSustain3178
    {
        internal const double MinimumRepeatGapMs = 900;
        internal const double MinimumTailMs = 450;
        private sealed class Voice
        {
            internal TimedNoteEvent Segment;
            internal double End, NextSamePitch;
        }

        internal static PreparedSongDocument Prepare(PreparedSongDocument source, CancellationToken token, out int added)
        {
            var document = SongDocumentCodec.Prepare(source.Document).Document;
            double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
            var notes = document.TimedNotes;
            var nextPitch = new Dictionary<int, double>();
            var nextTimes = new double[notes.Count];
            for (int i = notes.Count - 1; i >= 0; i--)
            {
                double next;
                nextTimes[i] = nextPitch.TryGetValue(notes[i].MidiNoteNumber, out next) ? next : double.PositiveInfinity;
                nextPitch[notes[i].MidiNoteNumber] = notes[i].StartMs;
            }
            var active = new Dictionary<int, Voice>();
            var extra = new List<TimedNoteEvent>();
            int cursor = 0, nearStart = 0, nearEnd = 0;
            double previousGrid = double.NegativeInfinity;
            foreach (double gridAt in Grid(document, token))
            {
                token.ThrowIfCancellationRequested();
                double at = SnapToExistingOnset(notes, gridAt, KeyboardArrangement3175.WindowMs / scale);
                if ((at - previousGrid) * scale < MinimumRepeatGapMs) continue;
                previousGrid = at;
                while (cursor < notes.Count && notes[cursor].StartMs <= at)
                {
                    var note = notes[cursor];
                    active[note.MidiNoteNumber] = new Voice { Segment = note, End = note.StartMs + note.DurationMs,
                        NextSamePitch = nextTimes[cursor] };
                    cursor++;
                }
                foreach (int pitch in active.Where(pair => pair.Value.End <= at).Select(pair => pair.Key).ToArray()) active.Remove(pitch);
                while (nearStart < notes.Count && notes[nearStart].StartMs < at - 120 / scale) nearStart++;
                while (nearEnd < notes.Count && notes[nearEnd].StartMs <= at + 120 / scale) nearEnd++;
                var candidates = active.Values.Where(voice => (at - voice.Segment.StartMs) * scale >= MinimumRepeatGapMs
                    && (voice.End - at) * scale >= MinimumTailMs
                    && (voice.NextSamePitch - at) * scale >= MinimumRepeatGapMs).ToList();
                // Keep the entire optional chord quiet: no partial top-voice
                // selection that could add another layer on every repeated Apply.
                if (candidates.Count == 0 || candidates.Count > 6 || nearEnd - nearStart + candidates.Count > 6) continue;
                foreach (var voice in candidates)
                {
                    var repeat = SongDocumentCodec.CloneTimedNote(voice.Segment);
                    repeat.StartMs = at; repeat.DurationMs = voice.End - at;
                    voice.Segment.DurationMs = at - voice.Segment.StartMs;
                    voice.Segment = repeat; extra.Add(repeat);
                }
            }
            added = extra.Count;
            if (added == 0) return source;
            document.TimedNotes = notes.Concat(extra).OrderBy(n => n.StartMs).ThenBy(n => n.MidiNoteNumber).ToList();
            document.Notes = SongDocumentCodec.BuildTimedNotation(document.TimedNotes);
            return SongDocumentCodec.Prepare(document);
        }

        private static double SnapToExistingOnset(List<TimedNoteEvent> notes, double at, double window)
        {
            int low = 0, high = notes.Count;
            while (low < high)
            {
                int middle = low + (high - low) / 2;
                if (notes[middle].StartMs < at) low = middle + 1; else high = middle;
            }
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
            // Unmetered/recorded scores have no reliable beat map. Use a sparse
            // one-second grid; it never accelerates with a faster document tempo.
            var fallback = new List<double>();
            for (double at = 1000 / scale; at < document.DurationMs && fallback.Count < 100000; at += 1000 / scale)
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
                var map = file.GetTempoMap();
                long quarter = division.TicksPerQuarterNote;
                double firstBeat = TimeConverter.ConvertTo<MetricTimeSpan>(quarter, map).TotalMicroseconds / 1000.0;
                if (quarter <= 0 || firstBeat <= 0) return null;
                long step = quarter;
                while (firstBeat * (step / quarter) * scale < MinimumRepeatGapMs) step *= 2;
                var result = new List<double>(); double previous = 0;
                for (long tick = step, visited = 0; visited < 100000; tick += step, visited++)
                {
                    token.ThrowIfCancellationRequested();
                    double at = TimeConverter.ConvertTo<MetricTimeSpan>(tick, map).TotalMicroseconds / 1000.0;
                    if (at >= document.DurationMs) break;
                    if ((at - previous) * scale < MinimumRepeatGapMs) continue;
                    result.Add(at); previous = at;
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
