using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal static class PlaylistDocumentImporter
    {
        internal static bool Supports(string path)
        {
            string extension = Path.GetExtension(path).ToLowerInvariant();
            return extension == ".mid" || extension == ".midi" || extension == ".sequence" || extension == ".autoplay" || extension == ".txt";
        }
        internal static SongDocument Load(string path, CancellationToken token, bool requirePlayable = true)
        { return Prepare(path, token, requirePlayable).Document; }

        internal static PreparedSongDocument Prepare(string path, CancellationToken token, bool requirePlayable = true)
        {
            token.ThrowIfCancellationRequested();
            var info = new FileInfo(path);
            if (info.Length > 32 * 1024 * 1024) throw new IOException("Файл превышает 32 МБ.");
            string extension = Path.GetExtension(path).ToLowerInvariant();
            SongDocument document;
            if (extension == ".mid" || extension == ".midi")
            {
                var tracks = MidiImporter.ListTracks(path, token).Where(t => !t.IsPercussion && t.NoteCount > 0).ToList();
                if (tracks.Count == 0) throw new InvalidDataException("В MIDI нет мелодических нот.");
                int octave = MidiImporter.ComputeAutoOctaveOffset(tracks.Min(t => t.MinNote), tracks.Max(t => t.MaxNote));
                var midi = MidiImporter.ConvertMidiFile(path, tracks.Select(t => t.Index).ToList(), 1, octave, -1, 0, token);
                document = Autoplayer.BuildTimedSongDocument(new SongDocument(), midi.TimedNotes, false, midi.DurationMs, midi.MidiEvents);
                document.MusicWorkspace = midi.MusicWorkspace;
                document.MidiSourceName = Path.GetFileNameWithoutExtension(path);
                document.KeyboardOctaveOffset = octave;
                document.KeyboardSkippedNoteCount = midi.KeyboardSkippedNoteCount;
                document.MidiImportWarnings = midi.Warnings;
            }
            else if (extension == ".sequence")
            {
                var sequence = OnlineSequencerImporter.Parse(File.ReadAllBytes(path), Path.GetFileNameWithoutExtension(path), "", token);
                document = Autoplayer.BuildTimedSongDocument(new SongDocument(), sequence.TimedNotes, false, sequence.DurationMs, sequence.MidiEvents);
                document.MusicWorkspace = sequence.MusicWorkspace;
                document.MidiSourceName = sequence.Title;
                document.KeyboardSkippedNoteCount = sequence.KeyboardSkippedNoteCount;
                document.KeyboardOctaveOffset = sequence.KeyboardOctaveOffset;
                document.MidiImportWarnings = sequence.Warnings;
            }
            else if (extension == ".txt")
            {
                string text = File.ReadAllText(path, Encoding.UTF8);
                if (text.StartsWith("Version:", StringComparison.Ordinal) || text.StartsWith("DELAYS", StringComparison.Ordinal)
                    || text.StartsWith("CUSTOM DELAYS", StringComparison.Ordinal) || text.StartsWith("NORMAL DELAY", StringComparison.Ordinal))
                    document = SongDocumentCodec.Load(path);
                else document = new SongDocument { Notes = text, Delays = {
                    new SongDelay { Character = VirtualPianoImporter.ShortPauseChar, Milliseconds = 150 },
                    new SongDelay { Character = VirtualPianoImporter.LongPauseChar, Milliseconds = 350 },
                    new SongDelay { Character = VirtualPianoImporter.ExtendedPauseChar, Milliseconds = 600 } } };
            }
            else if (extension == ".autoplay") document = SongDocumentCodec.Load(path);
            else throw new InvalidDataException("Неподдерживаемый формат композиции.");
            token.ThrowIfCancellationRequested();
            var prepared = KeyboardMidiAdapter.PrepareSavedProjection(document);
            token.ThrowIfCancellationRequested();
            if (requirePlayable && !prepared.Parsed.Entries.Any(n => n is Note || n is MultiNote)) throw new InvalidDataException("В композиции нет доступных нот.");
            return prepared;
        }
    }
}
