using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    public sealed class KeyboardMidiAdaptationResult
    {
        public SongDocument Document { get; internal set; }
        public int SourceNoteCount { get; internal set; }
        public int ProjectedNoteCount { get; internal set; }
        public int OctaveFoldedNoteCount { get; internal set; }
        public int RegisterChangedNoteCount { get; internal set; }
        public int MergedUnisonCount { get; internal set; }
        public int ZeroLengthNoteCount { get; internal set; }
        public string Summary { get; internal set; }
    }

    /// <summary>
    /// Maps a validated MIDI source to the keyboard's finite range without losing attacks.
    /// Only octave transfers are permitted. Simultaneous unisons share one physical key.
    /// Original MIDI bytes, onset times, source tempo and the caller's document are untouched.
    /// </summary>
    public static class KeyboardMidiAdapter
    {
        private const string SummaryPrefix = "Клавиатурная адаптация: ";

        // A saved project owns its reviewed keyboard projection. Rebuilding it
        // from the immutable MIDI on load would silently undo grouping, sustain
        // articulation and other explicit keyboard edits. Raw/legacy imports
        // still need the ordinary adapter. Retain the existing native-pair
        // validation even when the saved projection can be used as-is.
        internal static PreparedSongDocument PrepareSavedProjection(SongDocument source)
        {
            var prepared = SongDocumentCodec.Prepare(source);
            var document = prepared.Document;
            if (document.MidiEvents.Count == 0) return prepared;
            if (document.KeyboardAdaptationVersion == 0 || document.TimedNotes.Count == 0)
                return SongDocumentCodec.Prepare(Adapt(document).Document);
            var pending = new int[16 * 128];
            foreach (var message in document.MidiEvents)
            {
                int type = message.Status & 0xf0, key = (message.Status & 15) * 128 + message.Data1;
                if (type == 0x90 && message.Data2 > 0) pending[key]++;
                else if (type == 0x80 || type == 0x90 && message.Data2 == 0)
                {
                    if (pending[key] == 0)
                        throw new AutoplayerLoadFailedException("Нельзя загрузить MIDI: отпускание ноты не имеет соответствующего начала.");
                    pending[key]--;
                }
            }
            if (pending.Any(count => count != 0))
                throw new AutoplayerLoadFailedException("Нельзя загрузить MIDI: есть начала нот без соответствующего отпускания.");
            return prepared;
        }

        public static KeyboardMidiAdaptationResult Adapt(SongDocument source)
        {
            SongDocument document = SongDocumentCodec.Prepare(source).Document;
            KeyboardMidiAdaptationResult result = new KeyboardMidiAdaptationResult { Document = document };
            if (document.MidiEvents.Count == 0)
            {
                result.ProjectedNoteCount = document.TimedNotes.Count;
                result.SourceNoteCount = result.ProjectedNoteCount;
                result.Summary = "Текстовая композиция для автоматической игры на клавиатуре.";
                return result;
            }

            Dictionary<int, Queue<TimedMidiEvent>> pending = new Dictionary<int, Queue<TimedMidiEvent>>();
            List<TimedNoteEvent> projected = new List<TimedNoteEvent>();
            var trackOctaves = document.MusicWorkspace == null ? new Dictionary<int, int>()
                : document.MusicWorkspace.Tracks.ToDictionary(track => track.Id, track => track.OctaveOffset);
            foreach (TimedMidiEvent message in document.MidiEvents)
            {
                int type = message.Status & 0xf0;
                bool attack = type == 0x90 && message.Data2 > 0;
                bool release = type == 0x80 || (type == 0x90 && message.Data2 == 0);
                if (!attack && !release) continue;
                int key = (message.Status & 15) * 128 + message.Data1;
                Queue<TimedMidiEvent> queue;
                if (!pending.TryGetValue(key, out queue))
                {
                    queue = new Queue<TimedMidiEvent>();
                    pending.Add(key, queue);
                }
                if (attack)
                {
                    queue.Enqueue(message);
                    result.SourceNoteCount++;
                    continue;
                }
                if (queue.Count == 0)
                    throw new AutoplayerLoadFailedException("Нельзя адаптировать MIDI: отпускание ноты не имеет соответствующего начала.");
                TimedMidiEvent onset = queue.Dequeue();
                int trackOctave; trackOctaves.TryGetValue(MusicWorkspaceService.TrackId(onset), out trackOctave);
                int shiftedPitch = onset.Data1 + (document.KeyboardOctaveOffset + trackOctave) * 12;
                int pitch = FoldPitch(shiftedPitch);
                if (pitch != shiftedPitch) result.OctaveFoldedNoteCount++;
                if (pitch != onset.Data1) result.RegisterChangedNoteCount++;
                double duration = message.TimeMs - onset.TimeMs;
                if (duration < 0)
                    throw new AutoplayerLoadFailedException("Окончание MIDI-ноты предшествует её началу.");
                if (duration == 0) result.ZeroLengthNoteCount++;
                char character;
                if (!PianoKeyboardLayout.TryGetCharacter(pitch, out character))
                    throw new AutoplayerLoadFailedException("Не удалось сопоставить ноту клавиатурному диапазону.");
                projected.Add(new TimedNoteEvent
                {
                    StartMs = onset.TimeMs, DurationMs = Math.Max(1, duration),
                    MidiNoteNumber = pitch, Character = character, Velocity = onset.Data2
                });
            }
            if (pending.Values.Any(queue => queue.Count != 0))
                throw new AutoplayerLoadFailedException("Нельзя адаптировать MIDI: есть начала нот без соответствующего отпускания.");

            // A physical key cannot duplicate an attack at the same instant. Do not hide the merge.
            List<TimedNoteEvent> notes = projected.GroupBy(note => new { note.StartMs, note.MidiNoteNumber })
                .Select(group => new TimedNoteEvent
                {
                    StartMs = group.Key.StartMs, MidiNoteNumber = group.Key.MidiNoteNumber,
                    Character = group.First().Character, DurationMs = group.Max(note => note.DurationMs),
                    Velocity = group.Max(note => note.Velocity)
                }).OrderBy(note => note.StartMs).ThenBy(note => note.MidiNoteNumber).ToList();
            result.ProjectedNoteCount = notes.Count;
            result.MergedUnisonCount = projected.Count - notes.Count;
            if (result.SourceNoteCount != result.ProjectedNoteCount + result.MergedUnisonCount)
                throw new AutoplayerLoadFailedException("Количество нот не совпало после клавиатурной адаптации.");

            document.TimedNotes = notes;
            document.MajesticSustain = null;
            document.Notes = SongDocumentCodec.BuildTimedNotation(notes);
            if (notes.Count > 0) document.DurationMs = Math.Max(document.DurationMs, notes.Max(note => note.StartMs + note.DurationMs));
            document.KeyboardSkippedNoteCount = 0;
            document.KeyboardAdaptationVersion = 1;
            document.KeyboardOctaveFoldedNoteCount = result.OctaveFoldedNoteCount;
            document.KeyboardRegisterChangedNoteCount = result.RegisterChangedNoteCount;
            document.KeyboardMergedUnisonCount = result.MergedUnisonCount;
            document.KeyboardZeroLengthNoteCount = result.ZeroLengthNoteCount;
            result.Summary = string.Format(CultureInfo.InvariantCulture,
                SummaryPrefix + "{0} исходных нот → {1} нажатий; перенос за пределами диапазона по октавам — {2}; "
                + "всего нот с изменённым регистром — {3}; объединено одновременных унисонов — {4}.{5}",
                result.SourceNoteCount, result.ProjectedNoteCount, result.OctaveFoldedNoteCount,
                result.RegisterChangedNoteCount, result.MergedUnisonCount,
                result.ZeroLengthNoteCount == 0 ? "" : " Ноты нулевой длительности воспроизводятся короткими импульсами: " + result.ZeroLengthNoteCount + ".");
            document.MidiImportWarnings = document.MidiImportWarnings.Where(warning =>
                !warning.StartsWith(SummaryPrefix, StringComparison.Ordinal)
                && !warning.StartsWith("Клавиатурная проекция C2–C7 пропускает", StringComparison.Ordinal)
                && !warning.StartsWith("В клавиатурной проекции пропущены ноты нулевой длительности", StringComparison.Ordinal))
                .Select(warning => warning.Replace("Прямой выход передаёт стандартные сообщения каналов; SysEx не передаётся.",
                    "Клавиатурный режим воспроизводит нажатия нот; системные настройки MIDI-инструментов не передаются.")).ToList();
            if (document.MidiImportWarnings.Count < 256
                && (result.RegisterChangedNoteCount > 0 || result.MergedUnisonCount > 0 || result.ZeroLengthNoteCount > 0))
                document.MidiImportWarnings.Add(result.Summary);
            result.Document = SongDocumentCodec.Prepare(document).Document;
            return result;
        }

        private static int FoldPitch(int pitch)
        {
            while (pitch < PianoKeyboardLayout.LowestMidiNote) pitch += 12;
            while (pitch > PianoKeyboardLayout.HighestMidiNote) pitch -= 12;
            return pitch;
        }
    }
}
