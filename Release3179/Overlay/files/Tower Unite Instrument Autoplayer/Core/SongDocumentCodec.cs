using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class PreparedSongDocument
    {
        internal SongDocument Document;
        internal ParsedSong Parsed;
        internal List<Delay> Delays;
        internal Dictionary<Note, Note> Mappings;
        internal int NativeMidiNoteCount;
        // Optional local-only listening timeline; never serialized or sent to keyboard output.
        internal PlaybackTimeline LocalPreviewTimeline;
    }

    internal static class SongDocumentCodec
    {
        private const int MaximumFileBytes = 32 * 1024 * 1024;
        private const double MaximumDurationMs = 24 * 60 * 60 * 1000;

        internal static TimedNoteEvent CloneTimedNote(TimedNoteEvent note)
        {
            if (note == null) throw new AutoplayerLoadFailedException("Пустое MIDI-событие.");
            return new TimedNoteEvent { StartMs = note.StartMs, DurationMs = note.DurationMs, MidiNoteNumber = note.MidiNoteNumber,
                Velocity = note.Velocity, Character = note.Character };
        }

        internal static TimedMidiEvent CloneMidiEvent(TimedMidiEvent message)
        {
            if (message == null) throw new AutoplayerLoadFailedException("Пустое MIDI-сообщение.");
            return new TimedMidiEvent { TimeMs = message.TimeMs, Status = message.Status,
                Data1 = message.Data1, Data2 = message.Data2, TrackIndex = message.TrackIndex };
        }

        internal static PreparedSongDocument Prepare(SongDocument source)
        {
            if (source == null || (source.Format != "3.1" && source.Format != "3.2"))
                throw new AutoplayerLoadFailedException("Неизвестный формат документа.");
            SongDocument document = new SongDocument
            {
                MusicWorkspace = MusicWorkspaceState.CopyValidated(source.MusicWorkspace),
                ExecutionProfile = KeyboardExecutionProfile.CopyValidated(source.ExecutionProfile),
                MajesticSustain = MajesticSustainPlan3179.CopyValidated(source.MajesticSustain),
                Notes = source.Notes ?? throw new AutoplayerLoadFailedException("Отсутствует текст нот."),
                NormalDelayMs = Autoplayer.ValidTiming(source.NormalDelayMs, 1, 3600000),
                FastDelayMs = Autoplayer.ValidTiming(source.FastDelayMs, 1, 3600000),
                SingleKeyHoldMs = Autoplayer.ValidTiming(source.SingleKeyHoldMs, 1, 10000),
                ChordInternalDelayMs = Autoplayer.ValidTiming(source.ChordInternalDelayMs, 0, 10000),
                MaxNotesPerBurst = Autoplayer.ValidTiming(source.MaxNotesPerBurst, 1, 128),
                BurstGapMs = Autoplayer.ValidTiming(source.BurstGapMs, 0, 10000),
                TimingReferenceNormalMs = Autoplayer.ValidTiming(source.TimingReferenceNormalMs, 1, 3600000),
                DurationMs = source.DurationMs,
                MidiSourceName = source.MidiSourceName ?? "",
                KeyboardSkippedNoteCount = Autoplayer.ValidTiming(source.KeyboardSkippedNoteCount, 0, 1000000),
                KeyboardOctaveOffset = Autoplayer.ValidTiming(source.KeyboardOctaveOffset, -3, 3),
                KeyboardAdaptationVersion = Autoplayer.ValidTiming(source.KeyboardAdaptationVersion, 0, 1),
                KeyboardOctaveFoldedNoteCount = Autoplayer.ValidTiming(source.KeyboardOctaveFoldedNoteCount, 0, 1000000),
                KeyboardRegisterChangedNoteCount = Autoplayer.ValidTiming(source.KeyboardRegisterChangedNoteCount, 0, 1000000),
                KeyboardMergedUnisonCount = Autoplayer.ValidTiming(source.KeyboardMergedUnisonCount, 0, 1000000),
                KeyboardZeroLengthNoteCount = Autoplayer.ValidTiming(source.KeyboardZeroLengthNoteCount, 0, 1000000)
            };
            if (source.Delays == null || source.Mappings == null || source.TimedNotes == null
                || source.MidiEvents == null || source.MidiImportWarnings == null)
                throw new AutoplayerLoadFailedException("В документе отсутствует обязательный список.");
            if (source.Delays.Count > 65536 || source.Mappings.Count > 512 || source.TimedNotes.Count > 500000
                || source.MidiEvents.Count > 1500000 || source.MidiImportWarnings.Count > 256 || document.MidiSourceName.Length > 2048)
                throw new AutoplayerLoadFailedException("Слишком много записей в документе.");
            foreach (string warning in source.MidiImportWarnings)
            {
                if (warning == null || warning.Length > 8192)
                    throw new AutoplayerLoadFailedException("Некорректное предупреждение MIDI.");
                document.MidiImportWarnings.Add(warning);
            }
            List<Delay> delays = new List<Delay>();
            HashSet<char> delayCharacters = new HashSet<char>();
            foreach (SongDelay delay in source.Delays)
            {
                if (delay == null) throw new AutoplayerLoadFailedException("Пустая задержка.");
                SongNotationParser.ValidateDelay(delay.Character, delay.Milliseconds);
                if (!delayCharacters.Add(delay.Character)) throw new AutoplayerLoadFailedException("Повторный символ задержки.");
                delays.Add(new Delay(delay.Character, delay.Milliseconds));
                document.Delays.Add(new SongDelay { Character = delay.Character, Milliseconds = delay.Milliseconds });
            }
            Dictionary<Note, Note> mappings = new Dictionary<Note, Note>();
            var identities = new Dictionary<char, Note>();
            foreach (SongNoteMapping mapping in source.Mappings)
            {
                if (mapping == null) throw new AutoplayerLoadFailedException("Пустая замена ноты.");
                Note from = SongNotationParser.ReuseNoteIdentity(mapping.From, identities),
                    to = SongNotationParser.ReuseNoteIdentity(mapping.To, identities);
                if (mappings.ContainsKey(from)) throw new AutoplayerLoadFailedException("Повторная замена ноты '" + mapping.From + "'.");
                mappings.Add(from, to);
                document.Mappings.Add(new SongNoteMapping { From = from.Character, To = to.Character });
            }
            if (!Finite(document.DurationMs) || document.DurationMs < 0 || document.DurationMs > MaximumDurationMs)
                throw new AutoplayerLoadFailedException("Недопустимая длительность песни.");
            document.TimedNotes.Capacity = source.TimedNotes.Count;
            bool notesOrdered = true;
            TimedNoteEvent previousNote = null;
            double lastEnd = 0;
            foreach (TimedNoteEvent original in source.TimedNotes)
            {
                TimedNoteEvent note = CloneTimedNote(original);
                if (!Finite(note.StartMs) || !Finite(note.DurationMs) || note.StartMs < 0 || note.DurationMs <= 0
                    || note.StartMs + note.DurationMs > MaximumDurationMs || note.Velocity < 1 || note.Velocity > 127)
                    throw new AutoplayerLoadFailedException("Недопустимые параметры MIDI-события.");
                Note key = SongNotationParser.ReuseNoteIdentity(note.Character, identities);
                if (note.MidiNoteNumber != GetMidiNumber(key))
                    throw new AutoplayerLoadFailedException("Высота MIDI-ноты не соответствует клавише.");
                note.Character = key.Character;
                if (previousNote != null && (previousNote.StartMs > note.StartMs
                    || (previousNote.StartMs == note.StartMs && previousNote.MidiNoteNumber > note.MidiNoteNumber)))
                    notesOrdered = false;
                previousNote = note;
                lastEnd = Math.Max(lastEnd, note.StartMs + note.DurationMs);
                document.TimedNotes.Add(note);
            }
            if (!notesOrdered)
                document.TimedNotes = document.TimedNotes.OrderBy(n => n.StartMs).ThenBy(n => n.MidiNoteNumber).ToList();
            int nativeMidiNoteCount = 0;
            document.MidiEvents.Capacity = source.MidiEvents.Count;
            bool messagesOrdered = true;
            double previousTime = 0;
            foreach (TimedMidiEvent original in source.MidiEvents)
            {
                TimedMidiEvent message = CloneMidiEvent(original);
                if (!Finite(message.TimeMs) || message.TimeMs < 0 || message.TimeMs > MaximumDurationMs
                    || message.TimeMs > document.DurationMs + 0.001 || message.Status < 0x80 || message.Status > 0xEF
                    || message.Data1 < 0 || message.Data1 > 127 || message.Data2 < 0 || message.Data2 > 127
                    || message.TrackIndex < -1 || message.TrackIndex > 9999
                    || (((message.Status & 0xF0) == 0xC0 || (message.Status & 0xF0) == 0xD0) && message.Data2 != 0))
                    throw new AutoplayerLoadFailedException("Недопустимые параметры MIDI-сообщения.");
                document.MidiEvents.Add(message);
                if (previousTime > message.TimeMs) messagesOrdered = false;
                previousTime = message.TimeMs;
                if ((message.Status & 0xF0) == 0x90 && message.Data2 > 0) nativeMidiNoteCount++;
            }
            // LINQ OrderBy is stable: controller/program and note order at an identical tick matters.
            if (!messagesOrdered) document.MidiEvents = document.MidiEvents.OrderBy(m => m.TimeMs).ToList();
            MajesticSustain3179.ProtectChangedPlayback(document);
            bool timed = document.TimedNotes.Count > 0 || document.MidiEvents.Count > 0;
            if (timed)
            {
                if (document.DurationMs + 0.001 < lastEnd) throw new AutoplayerLoadFailedException("Песня заканчивается раньше MIDI-нот.");
                string canonical = BuildTimedNotation(document.TimedNotes);
                if (document.Notes != canonical) throw new AutoplayerLoadFailedException("Текст нот не соответствует точной MIDI-партии.");
            }
            ParsedSong parsed = SongNotationParser.Parse(document.Notes, timed ? Enumerable.Empty<Delay>() : delays);
            return new PreparedSongDocument { Document = document, Parsed = parsed, Delays = delays, Mappings = mappings,
                NativeMidiNoteCount = nativeMidiNoteCount };
        }

        internal static bool Finite(double number) { return !double.IsNaN(number) && !double.IsInfinity(number); }

        internal static int GetMidiNumber(Note note)
        {
            int key = (int)note.NoteToPlay;
            char character = key >= 'A' && key <= 'Z' ? char.ToLowerInvariant((char)key) : (char)key;
            int index = PianoKeyboardLayout.WhiteKeys.IndexOf(character);
            if (index < 0) throw new AutoplayerCustomNoteException("Клавиша не входит в профиль пианино.");
            return PianoKeyboardLayout.GetMidiNote(index, note.IsHighNote);
        }

        internal static string BuildTimedNotation(IEnumerable<TimedNoteEvent> notes)
        {
            if (notes == null) throw new ArgumentNullException(nameof(notes));
            // Imports and validated documents are already ordered. Materialize
            // one-shot enumerables only once, without taking ownership of input.
            IList<TimedNoteEvent> ordered = notes as IList<TimedNoteEvent> ?? notes.ToList();
            for (int index = 1; index < ordered.Count; index++)
            {
                if (ordered[index - 1].StartMs.CompareTo(ordered[index].StartMs) <= 0) continue;
                // Stable fallback preserves the first character at equal onsets.
                ordered = ordered.OrderBy(n => n.StartMs).ToList();
                break;
            }
            StringBuilder result = new StringBuilder(Math.Min(ordered.Count, 65536));
            var seen = new HashSet<char>();
            var characters = new List<char>();
            for (int start = 0; start < ordered.Count;)
            {
                int end = start + 1;
                while (end < ordered.Count && ordered[end].StartMs.Equals(ordered[start].StartMs)) end++;
                if (end == start + 1) result.Append(ordered[start].Character);
                else
                {
                    seen.Clear(); characters.Clear();
                    for (int index = start; index < end; index++)
                        if (seen.Add(ordered[index].Character)) characters.Add(ordered[index].Character);
                    if (characters.Count > 1) result.Append('[');
                    for (int index = 0; index < characters.Count; index++) result.Append(characters[index]);
                    if (characters.Count > 1) result.Append(']');
                }
                start = end;
            }
            return result.ToString();
        }

        internal static string EntryNotation(INote entry)
        {
            Note single = entry as Note;
            if (single != null) return single.Character.ToString();
            MultiNote chord = entry as MultiNote;
            if (chord != null) return "[" + new string(chord.Notes.Select(n => n.Character).ToArray()) + "]";
            DelayNote delay = entry as DelayNote;
            if (delay != null) return delay.Character.ToString();
            SpeedChangeNote speed = entry as SpeedChangeNote;
            if (speed != null) return speed.TurnOnFast ? "{" : "}";
            throw new AutoplayerNoteCreationFailedException("Неизвестный тип ноты.");
        }

        internal static List<TimedNoteEvent> ToTimedNotes(SongDocument document, out double duration)
        {
            ParsedSong parsed = Prepare(document).Parsed;
            List<TimedNoteEvent> result = new List<TimedNoteEvent>();
            double current = 0;
            bool fast = false;
            foreach (INote entry in parsed.Entries)
            {
                SpeedChangeNote speed = entry as SpeedChangeNote;
                if (speed != null) { fast = speed.TurnOnFast; continue; }
                DelayNote delay = entry as DelayNote;
                if (delay != null) { current += delay.Time; continue; }
                Note[] notes = entry is Note ? new[] { (Note)entry } : ((MultiNote)entry).Notes;
                foreach (Note note in notes)
                    result.Add(new TimedNoteEvent { StartMs = current, DurationMs = document.SingleKeyHoldMs,
                        MidiNoteNumber = GetMidiNumber(note), Velocity = 100, Character = note.Character });
                current += fast ? document.FastDelayMs : document.NormalDelayMs;
            }
            duration = result.Count == 0 ? current : Math.Max(current, result.Max(n => n.StartMs + n.DurationMs));
            return result;
        }

        internal static SongDocument Load(string path)
        {
            FileInfo file = new FileInfo(path);
            if (file.Length > MaximumFileBytes) throw new AutoplayerLoadFailedException("Файл песни превышает 32 МБ.");
            using (StreamReader reader = new StreamReader(path, Encoding.UTF8, true))
            {
                string first = reader.ReadLine();
                if (first == "Version: 3.1" || first == "Version: 3.2")
                {
                    JavaScriptSerializer serializer = NewSerializer();
                    Dictionary<string, object> fields = serializer.DeserializeObject(reader.ReadToEnd()) as Dictionary<string, object>;
                    string[] required = { "Format", "Notes", "NormalDelayMs", "FastDelayMs", "SingleKeyHoldMs", "ChordInternalDelayMs",
                        "MaxNotesPerBurst", "BurstGapMs", "Delays", "Mappings", "TimedNotes", "DurationMs", "TimingReferenceNormalMs" };
                    if (fields == null || required.Any(name => !fields.ContainsKey(name)))
                        throw new AutoplayerLoadFailedException("В документе отсутствует обязательное поле.");
                    if (first == "Version: 3.2" && !fields.ContainsKey("MidiEvents"))
                        throw new AutoplayerLoadFailedException("В документе 3.2 отсутствует список MIDI-сообщений.");
                    if (JsonString(fields, "Format") != first.Substring("Version: ".Length))
                        throw new AutoplayerLoadFailedException("Версия заголовка не совпадает с документом.");
                    return Prepare(ReadJsonDocument(fields)).Document;
                }
                SongDocument document = new SongDocument();
                if (first == "Version: 2.1" || first == "Version: 2.2a" || first == "Version: 2.2b" || first == "Version: 2.2c" || first == "Version: 3.0")
                {
                    Expect(reader, "DELAYS"); ReadDelays(reader, document);
                    Expect(reader, "CUSTOM NOTES");
                    int count = ReadCount(reader);
                    for (int i = 0; i < count; i++)
                    {
                        // All supported historical writers stored replacement first, source second.
                        char replacement = ReadCharacter(reader), original = ReadCharacter(reader);
                        document.Mappings.Add(new SongNoteMapping { From = original, To = replacement });
                    }
                    Expect(reader, "SPEEDS");
                    document.NormalDelayMs = ReadInteger(reader, 1, 3600000);
                    document.FastDelayMs = ReadInteger(reader, 1, 3600000);
                    Expect(reader, "NOTES"); ReadCount(reader);
                    document.Notes = reader.ReadToEnd();
                }
                else if (first == "DELAYS")
                {
                    ReadDelays(reader, document); Expect(reader, "NOTES"); ReadCount(reader);
                    document.Notes = reader.ReadToEnd();
                }
                else if (first == "CUSTOM DELAYS")
                {
                    int count = ReadCount(reader);
                    Expect(reader, "NORMAL DELAY"); document.NormalDelayMs = ReadInteger(reader, 1, 3600000);
                    Expect(reader, "FAST DELAY"); document.FastDelayMs = ReadInteger(reader, 1, 3600000);
                    document.Delays.Add(new SongDelay { Character = ' ', Milliseconds = document.NormalDelayMs });
                    for (int i = 0; i < count; i++)
                    {
                        Expect(reader, "CUSTOM DELAY INDEX"); ReadCount(reader);
                        Expect(reader, "CUSTOM DELAY CHARACTER"); char character = ReadCharacter(reader);
                        Expect(reader, "CUSTOM DELAY TIME"); int milliseconds = ReadInteger(reader, 0, 3600000);
                        document.Delays.Add(new SongDelay { Character = character, Milliseconds = milliseconds });
                    }
                    Expect(reader, "NOTES"); document.Notes = reader.ReadToEnd();
                }
                else if (first == "NORMAL DELAY")
                {
                    document.NormalDelayMs = ReadInteger(reader, 1, 3600000);
                    Expect(reader, "FAST DELAY"); document.FastDelayMs = ReadInteger(reader, 1, 3600000);
                    Expect(reader, "NOTES"); document.Notes = reader.ReadToEnd();
                }
                else throw new AutoplayerLoadFailedException("Не найден подходящий формат файла сохранения.");
                document.TimingReferenceNormalMs = document.NormalDelayMs;
                return Prepare(document).Document;
            }
        }

        private static void ReadDelays(TextReader reader, SongDocument document)
        {
            int count = ReadCount(reader);
            for (int i = 0; i < count; i++) document.Delays.Add(new SongDelay { Character = ReadCharacter(reader), Milliseconds = ReadInteger(reader, 0, 3600000) });
        }
        private static void Expect(TextReader reader, string expected)
        {
            if (reader.ReadLine() != expected) throw new AutoplayerLoadFailedException("Ожидался раздел " + expected + ".");
        }
        private static int ReadCount(TextReader reader) { return ReadInteger(reader, 0, 500000); }
        private static int ReadInteger(TextReader reader, int min, int max)
        {
            int value;
            if (!int.TryParse(reader.ReadLine(), NumberStyles.Integer, CultureInfo.InvariantCulture, out value) || value < min || value > max)
                throw new AutoplayerLoadFailedException("Некорректное числовое значение в файле песни.");
            return value;
        }
        private static char ReadCharacter(TextReader reader)
        {
            string value = reader.ReadLine();
            if (value == null || value.Length != 1) throw new AutoplayerLoadFailedException("Ожидался один символ.");
            return value[0];
        }
        private static JavaScriptSerializer NewSerializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumFileBytes, RecursionLimit = 64 }; }

        // Decode this small schema explicitly. Framework implementations disagree about
        // ConvertToType on arrays of DTOs; explicit reads also reject coerced string/boolean numbers.
        private static SongDocument ReadJsonDocument(IDictionary<string, object> fields)
        {
            SongDocument document = new SongDocument
            {
                Format = JsonString(fields, "Format"), Notes = JsonString(fields, "Notes"),
                NormalDelayMs = JsonInteger(fields, "NormalDelayMs"), FastDelayMs = JsonInteger(fields, "FastDelayMs"),
                SingleKeyHoldMs = JsonInteger(fields, "SingleKeyHoldMs"), ChordInternalDelayMs = JsonInteger(fields, "ChordInternalDelayMs"),
                MaxNotesPerBurst = JsonInteger(fields, "MaxNotesPerBurst"), BurstGapMs = JsonInteger(fields, "BurstGapMs"),
                TimingReferenceNormalMs = JsonInteger(fields, "TimingReferenceNormalMs"), DurationMs = JsonNumber(fields, "DurationMs")
            };
            foreach (object item in JsonArray(fields, "Delays"))
            {
                IDictionary<string, object> entry = JsonObject(item);
                document.Delays.Add(new SongDelay { Character = JsonCharacter(entry, "Character"), Milliseconds = JsonInteger(entry, "Milliseconds") });
            }
            foreach (object item in JsonArray(fields, "Mappings"))
            {
                IDictionary<string, object> entry = JsonObject(item);
                document.Mappings.Add(new SongNoteMapping { From = JsonCharacter(entry, "From"), To = JsonCharacter(entry, "To") });
            }
            foreach (object item in JsonArray(fields, "TimedNotes"))
            {
                IDictionary<string, object> entry = JsonObject(item);
                document.TimedNotes.Add(new TimedNoteEvent { StartMs = JsonNumber(entry, "StartMs"), DurationMs = JsonNumber(entry, "DurationMs"),
                    MidiNoteNumber = JsonInteger(entry, "MidiNoteNumber"), Velocity = JsonInteger(entry, "Velocity"), Character = JsonCharacter(entry, "Character") });
            }
            if (fields.ContainsKey("MidiEvents"))
                foreach (object item in JsonArray(fields, "MidiEvents"))
                {
                    IDictionary<string, object> entry = JsonObject(item);
                    document.MidiEvents.Add(new TimedMidiEvent { TimeMs = JsonNumber(entry, "TimeMs"),
                        Status = JsonInteger(entry, "Status"), Data1 = JsonInteger(entry, "Data1"), Data2 = JsonInteger(entry, "Data2"),
                        TrackIndex = entry.ContainsKey("TrackIndex") ? JsonInteger(entry, "TrackIndex") : -1 });
                }
            if (fields.ContainsKey("ExecutionProfile") && fields["ExecutionProfile"] != null)
                document.ExecutionProfile = KeyboardExecutionProfile.CopyValidated(
                    NewSerializer().ConvertToType<KeyboardExecutionProfile>(JsonObject(fields["ExecutionProfile"])));
            if (fields.ContainsKey("MusicWorkspace") && fields["MusicWorkspace"] != null)
                document.MusicWorkspace = ReadMusicWorkspace(JsonObject(fields["MusicWorkspace"]));
            if (fields.ContainsKey("MajesticSustain") && fields["MajesticSustain"] != null)
                document.MajesticSustain = ReadMajesticSustain3179(JsonObject(fields["MajesticSustain"]));
            if (fields.ContainsKey("MidiSourceName")) document.MidiSourceName = JsonString(fields, "MidiSourceName");
            if (fields.ContainsKey("KeyboardSkippedNoteCount")) document.KeyboardSkippedNoteCount = JsonInteger(fields, "KeyboardSkippedNoteCount");
            if (fields.ContainsKey("KeyboardOctaveOffset")) document.KeyboardOctaveOffset = JsonInteger(fields, "KeyboardOctaveOffset");
            if (fields.ContainsKey("KeyboardAdaptationVersion")) document.KeyboardAdaptationVersion = JsonInteger(fields, "KeyboardAdaptationVersion");
            if (fields.ContainsKey("KeyboardOctaveFoldedNoteCount")) document.KeyboardOctaveFoldedNoteCount = JsonInteger(fields, "KeyboardOctaveFoldedNoteCount");
            if (fields.ContainsKey("KeyboardRegisterChangedNoteCount")) document.KeyboardRegisterChangedNoteCount = JsonInteger(fields, "KeyboardRegisterChangedNoteCount");
            if (fields.ContainsKey("KeyboardMergedUnisonCount")) document.KeyboardMergedUnisonCount = JsonInteger(fields, "KeyboardMergedUnisonCount");
            if (fields.ContainsKey("KeyboardZeroLengthNoteCount")) document.KeyboardZeroLengthNoteCount = JsonInteger(fields, "KeyboardZeroLengthNoteCount");
            if (fields.ContainsKey("MidiImportWarnings"))
                foreach (object item in JsonArray(fields, "MidiImportWarnings"))
                {
                    string warning = item as string;
                    if (warning == null) throw new AutoplayerLoadFailedException("Ожидался текст предупреждения MIDI.");
                    document.MidiImportWarnings.Add(warning);
                }
            return document;
        }
        private static MajesticSustainPlan3179 ReadMajesticSustain3179(IDictionary<string, object> fields)
        {
            var plan = new MajesticSustainPlan3179 { Version = JsonInteger(fields, "Version"),
                MappingsSha256 = JsonString(fields, "MappingsSha256"),
                ProjectionSha256 = JsonString(fields, "ProjectionSha256"), NormalDelayMs = JsonInteger(fields, "NormalDelayMs"),
                TimingReferenceNormalMs = JsonInteger(fields, "TimingReferenceNormalMs") };
            foreach (object value in JsonArray(fields, "Spans"))
            {
                var item = JsonObject(value);
                var span = new MajesticSustainSpan3179 { Pitch = JsonInteger(item, "Pitch"),
                    StartMs = JsonNumber(item, "StartMs"), EndMs = JsonNumber(item, "EndMs") };
                foreach (object at in JsonArray(item, "RepeatsMs"))
                {
                    if (!(at is int || at is long || at is double || at is decimal || at is float))
                        throw new AutoplayerLoadFailedException("Ожидалось число в начале повторной ноты.");
                    span.RepeatsMs.Add(Convert.ToDouble(at, CultureInfo.InvariantCulture));
                }
                plan.Spans.Add(span);
            }
            return MajesticSustainPlan3179.CopyValidated(plan);
        }
        private static MusicWorkspaceState ReadMusicWorkspace(IDictionary<string, object> fields)
        {
            var state = new MusicWorkspaceState { Version = JsonInteger(fields, "Version"), SourceData = JsonString(fields, "SourceData"),
                SourceDurationMs = JsonNumber(fields, "SourceDurationMs"), PositionMs = JsonNumber(fields, "PositionMs"),
                RangeStartMs = JsonNumber(fields, "RangeStartMs"), RangeEndMs = JsonNumber(fields, "RangeEndMs"),
                RepeatRange = JsonBoolean(fields, "RepeatRange") };
            if (fields.ContainsKey("OriginalMidiSha256")) state.OriginalMidiSha256 = JsonString(fields, "OriginalMidiSha256");
            if (fields.ContainsKey("OriginalMidiFileName")) state.OriginalMidiFileName = JsonString(fields, "OriginalMidiFileName");
            if (fields.ContainsKey("TrackPresets"))
                foreach (object item in JsonArray(fields, "TrackPresets"))
                {
                    var entry = JsonObject(item);
                    var preset = new MusicTrackPreset { Name = JsonString(entry, "Name") };
                    foreach (object track in JsonArray(entry, "Tracks"))
                    {
                        var settings = JsonObject(track);
                        preset.Tracks.Add(new MusicTrackSettings { Id = JsonInteger(settings, "Id"),
                            Enabled = JsonBoolean(settings, "Enabled"), OctaveOffset = JsonInteger(settings, "OctaveOffset") });
                    }
                    state.TrackPresets.Add(preset);
                }
            foreach (object item in JsonArray(fields, "Tracks"))
            {
                var entry = JsonObject(item);
                state.Tracks.Add(new MusicTrackSettings { Id = JsonInteger(entry, "Id"), Name = JsonString(entry, "Name"),
                    Program = JsonInteger(entry, "Program"), Enabled = JsonBoolean(entry, "Enabled"), OctaveOffset = JsonInteger(entry, "OctaveOffset") });
            }
            foreach (object item in JsonArray(fields, "Bookmarks"))
            {
                var entry = JsonObject(item);
                state.Bookmarks.Add(new MusicBookmark { Name = JsonString(entry, "Name"), PositionMs = JsonNumber(entry, "PositionMs") });
            }
            return MusicWorkspaceState.CopyValidated(state);
        }
        private static bool JsonBoolean(IDictionary<string, object> fields, string name)
        {
            object value = JsonField(fields, name);
            if (!(value is bool)) throw new AutoplayerLoadFailedException("Ожидалось логическое значение в поле " + name + ".");
            return (bool)value;
        }
        private static object JsonField(IDictionary<string, object> fields, string name)
        {
            object value;
            if (!fields.TryGetValue(name, out value) || value == null) throw new AutoplayerLoadFailedException("Отсутствует поле " + name + ".");
            return value;
        }
        private static IDictionary<string, object> JsonObject(object value)
        {
            IDictionary<string, object> result = value as IDictionary<string, object>;
            if (result == null) throw new AutoplayerLoadFailedException("Ожидался объект документа.");
            return result;
        }
        private static IList JsonArray(IDictionary<string, object> fields, string name)
        {
            IList result = JsonField(fields, name) as IList;
            if (result == null) throw new AutoplayerLoadFailedException("Ожидался массив " + name + ".");
            return result;
        }
        private static string JsonString(IDictionary<string, object> fields, string name)
        {
            string result = JsonField(fields, name) as string;
            if (result == null) throw new AutoplayerLoadFailedException("Ожидался текст в поле " + name + ".");
            return result;
        }
        private static char JsonCharacter(IDictionary<string, object> fields, string name)
        {
            string result = JsonString(fields, name);
            if (result.Length != 1) throw new AutoplayerLoadFailedException("Ожидался один символ в поле " + name + ".");
            return result[0];
        }
        private static double JsonNumber(IDictionary<string, object> fields, string name)
        {
            object value = JsonField(fields, name);
            if (!(value is int || value is long || value is double || value is decimal || value is float))
                throw new AutoplayerLoadFailedException("Ожидалось число в поле " + name + ".");
            double result = Convert.ToDouble(value, CultureInfo.InvariantCulture);
            if (!Finite(result)) throw new AutoplayerLoadFailedException("Недопустимое число в поле " + name + ".");
            return result;
        }
        private static int JsonInteger(IDictionary<string, object> fields, string name)
        {
            double value = JsonNumber(fields, name);
            if (value != Math.Truncate(value) || value < int.MinValue || value > int.MaxValue)
                throw new AutoplayerLoadFailedException("Ожидалось целое число в поле " + name + ".");
            return (int)value;
        }

        internal static void SaveAtomic(string path, SongDocument source)
        {
            SongDocument document = Prepare(source).Document;
            string payload = "Version: 3.2\n" + NewSerializer().Serialize(document) + "\n";
            if (Encoding.UTF8.GetByteCount(payload) > MaximumFileBytes) throw new IOException("Слишком большой файл песни.");
            string fullPath = Path.GetFullPath(path);
            string directory = Path.GetDirectoryName(fullPath);
            Directory.CreateDirectory(directory);
            string temporary = Path.Combine(directory, "." + Path.GetFileName(fullPath) + "." + Guid.NewGuid().ToString("N") + ".tmp");
            try
            {
                byte[] bytes = new UTF8Encoding(false).GetBytes(payload);
                using (FileStream stream = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                {
                    stream.Write(bytes, 0, bytes.Length);
                    stream.Flush(true);
                }
                if (File.Exists(fullPath)) File.Replace(temporary, fullPath, fullPath + ".bak", true);
                else File.Move(temporary, fullPath);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }
    }
}
