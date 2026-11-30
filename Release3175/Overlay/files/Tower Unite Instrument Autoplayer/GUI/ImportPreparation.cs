using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using Tower_Unite_Instrument_Autoplayer.Core;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    public partial class GraphicalUserInterface
    {
        private sealed class PreparedImport
        {
            internal PreparedSongDocument Previous;
            internal PreparedSongDocument Next;
        }

        // Runs entirely on the import worker. The captured event lists are read-only;
        // Prepare makes independent owned copies before any combination or adaptation.
        private static PreparedImport PrepareImport(SongDocument snapshot, VirtualPianoImportResult result,
            bool append, bool exact, int suggestedNormal, int suggestedFast, HashSet<char> customPauses,
            CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            PreparedSongDocument previous = SongDocumentCodec.Prepare(snapshot);
            SongDocument document = SongDocumentCodec.Prepare(snapshot).Document;
            bool hasPrevious = previous.Parsed.Entries.Any(n => n is Note || n is MultiNote);
            if (result.SpeedSuggestionApplied && (!append || !hasPrevious))
            { document.NormalDelayMs = suggestedNormal; document.FastDelayMs = suggestedFast; }
            if (!exact && (!append || !hasPrevious))
            {
                ApplyPreparedPause(document, customPauses, VirtualPianoImporter.ShortPauseChar, result.SuggestedShortPauseMs);
                ApplyPreparedPause(document, customPauses, VirtualPianoImporter.LongPauseChar, result.SuggestedLongPauseMs);
                ApplyPreparedPause(document, customPauses, VirtualPianoImporter.ExtendedPauseChar, result.SuggestedExtendedPauseMs);
            }
            token.ThrowIfCancellationRequested();
            if (exact)
            {
                if (!append || !hasPrevious) document.Mappings.Clear();
                document = Autoplayer.BuildTimedSongDocument(document, result.TimedNotes ?? new List<TimedNoteEvent>(),
                    append, result.DurationMs, result.MidiEvents);
                document.MusicWorkspace = append && hasPrevious ? null : MusicWorkspaceState.CopyValidated(result.MusicWorkspace);
                document.MidiSourceName = append && hasPrevious && !string.IsNullOrWhiteSpace(snapshot.MidiSourceName)
                    ? snapshot.MidiSourceName + " + " + result.Title : result.Title ?? "MIDI";
                document.KeyboardSkippedNoteCount = (append && hasPrevious ? snapshot.KeyboardSkippedNoteCount : 0)
                    + result.KeyboardSkippedNoteCount;
                document.KeyboardOctaveOffset = append && hasPrevious ? snapshot.KeyboardOctaveOffset : result.KeyboardOctaveOffset;
                document.MidiImportWarnings = document.MidiImportWarnings.Concat(result.Warnings ?? new List<string>()).Distinct().ToList();
            }
            else if (append && (document.TimedNotes.Count > 0 || document.MidiEvents.Count > 0))
            {
                SongDocument addition = new SongDocument {
                    Notes = result.ConvertedNotation, NormalDelayMs = document.NormalDelayMs, FastDelayMs = document.FastDelayMs,
                    SingleKeyHoldMs = document.SingleKeyHoldMs, ChordInternalDelayMs = document.ChordInternalDelayMs,
                    MaxNotesPerBurst = document.MaxNotesPerBurst, BurstGapMs = document.BurstGapMs,
                    TimingReferenceNormalMs = document.NormalDelayMs, Delays = document.Delays, Mappings = document.Mappings
                };
                double duration;
                List<TimedNoteEvent> converted = SongDocumentCodec.ToTimedNotes(addition, out duration);
                document = Autoplayer.BuildTimedSongDocument(document, converted, true, duration);
            }
            else
            {
                string notation = append ? document.Notes + result.ConvertedNotation : result.ConvertedNotation;
                if ((document.TimedNotes.Count == 0 && document.MidiEvents.Count == 0) || notation != document.Notes)
                {
                    document.Notes = notation;
                    document.TimedNotes.Clear(); document.MidiEvents.Clear();
                    Autoplayer.ClearMidiMetadata(document);
                    document.DurationMs = 0; document.TimingReferenceNormalMs = document.NormalDelayMs;
                }
            }
            token.ThrowIfCancellationRequested();
            if (document.MidiEvents.Count > 0) document = KeyboardMidiAdapter.Adapt(document).Document;
            token.ThrowIfCancellationRequested();
            PreparedSongDocument next = SongDocumentCodec.Prepare(document);
            if (!next.Parsed.Entries.Any(n => n is Note || n is MultiNote))
                throw new InvalidOperationException("Не найдено нот для воспроизведения.");
            token.ThrowIfCancellationRequested();
            return new PreparedImport { Previous = previous, Next = next };
        }

        private async Task LoadPreparedSongFileAsync(string path, CancellationToken token, bool requirePlayable = false)
        {
            token.ThrowIfCancellationRequested();
            long revision;
            SongDocument previous = Autoplayer.CaptureImportSnapshot(out revision);
            StudioDraft previousDraft = isPlaylistPlaying ? null : CaptureStudioDraft(previous);
            int generation = documentGeneration;
            PreparedSongDocument prepared = await Task.Run(() =>
                SongFileImport3173.Prepare(path, previous.ExecutionProfile, token, requirePlayable), token);
            token.ThrowIfCancellationRequested();
            if (isClosing || IsDisposed || generation != documentGeneration)
                throw new OperationCanceledException("Текущая композиция изменилась во время загрузки файла.");
            using (var draft = await StageStudioDraftAsync(previousDraft, token))
            {
                token.ThrowIfCancellationRequested();
                if (isClosing || IsDisposed || generation != documentGeneration)
                    throw new OperationCanceledException("Текущая композиция изменилась во время сохранения черновика.");
                bool committed = false;
                try
                {
                    Autoplayer.RestorePreparedDocument(prepared, revision); committed = true;
                    (draft ?? playlistInitialDraft)?.Commit();
                }
                catch
                {
                    if (committed)
                        try { Autoplayer.RestorePreparedDocument(SongDocumentCodec.Prepare(previous), revision + 1); }
                        catch (OperationCanceledException) { }
                    throw;
                }
            }
            SetCurrentPlaylistSource(path, System.IO.Path.GetExtension(path).TrimStart('.').ToUpperInvariant());
        }

        private static void ApplyPreparedPause(SongDocument document, HashSet<char> customized, char character, int? suggested)
        {
            if (!suggested.HasValue || customized.Contains(character)) return;
            SongNotationParser.ValidateDelay(character, suggested.Value);
            SongDelay existing = document.Delays.FirstOrDefault(delay => delay.Character == character);
            if (existing == null) document.Delays.Add(new SongDelay { Character = character, Milliseconds = suggested.Value });
            else existing.Milliseconds = suggested.Value;
        }
    }
}
