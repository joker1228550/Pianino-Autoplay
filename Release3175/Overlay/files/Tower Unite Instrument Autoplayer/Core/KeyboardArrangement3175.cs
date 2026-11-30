using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class KeyboardArrangementResult3175
    {
        internal PreparedSongDocument Prepared;
        internal KeyboardTimingAnalysis Analysis;
        internal int OriginalNoteCount, ResultNoteCount, MergedAttacks, ShiftedAttacks;
        internal double MaximumShiftMs;
        internal double WindowMs { get { return KeyboardArrangement3175.WindowMs; } }
    }

    /// <summary>
    /// An explicitly reviewed keyboard arrangement. Original MIDI, workspace
    /// source, configured tempo and duration are retained; no settings are written.
    /// </summary>
    internal static class KeyboardArrangement3175
    {
        internal const double WindowMs = 10;

        internal static KeyboardArrangementResult3175 Prepare(SongDocument source, CancellationToken token,
            KeyboardPlaybackMode mode = KeyboardPlaybackMode.PreserveTempo)
        {
            token.ThrowIfCancellationRequested();
            if (mode != KeyboardPlaybackMode.PreserveTempo && mode != KeyboardPlaybackMode.ReliableInput)
                throw new ArgumentOutOfRangeException(nameof(mode));
            SongDocument document = SongDocumentCodec.Prepare(source).Document;
            if (document.TimedNotes.Count == 0)
                throw new InvalidOperationException("Для подготовки нужна партия MIDI с нотами для клавиатуры.");
            // A timed-only document needs an immutable original before its
            // projection is edited. Existing native events/workspaces stay intact.
            if (document.MidiEvents.Count == 0 && document.MusicWorkspace == null)
                document = MusicWorkspaceService.EnsureState(document, token);
            token.ThrowIfCancellationRequested();

            double scale = (double)document.NormalDelayMs / document.TimingReferenceNormalMs;
            double rawWindow = WindowMs / scale;
            var result = new KeyboardArrangementResult3175 { OriginalNoteCount = document.TimedNotes.Count };
            var arranged = new List<TimedNoteEvent>(document.TimedNotes.Count);
            for (int start = 0; start < document.TimedNotes.Count;)
            {
                token.ThrowIfCancellationRequested();
                double anchor = document.TimedNotes[start].StartMs;
                var pitches = new Dictionary<int, TimedNoteEvent>();
                int end = start;
                // The anchor never advances with intermediate attacks: 0/9/18
                // milliseconds form two groups, not one chained 18 ms chord.
                while (end < document.TimedNotes.Count && document.TimedNotes[end].StartMs - anchor <= rawWindow)
                {
                    if ((end & 1023) == 0) token.ThrowIfCancellationRequested();
                    TimedNoteEvent original = document.TimedNotes[end++];
                    double shift = original.StartMs - anchor, originalEnd = original.StartMs + original.DurationMs;
                    if (shift > 0)
                    {
                        result.ShiftedAttacks++;
                        result.MaximumShiftMs = Math.Max(result.MaximumShiftMs, shift * scale);
                    }
                    TimedNoteEvent existing;
                    if (pitches.TryGetValue(original.MidiNoteNumber, out existing))
                    {
                        double retainedEnd = Math.Max(existing.StartMs + existing.DurationMs, originalEnd);
                        existing.DurationMs = retainedEnd - anchor;
                        existing.Velocity = Math.Max(existing.Velocity, original.Velocity);
                        result.MergedAttacks++;
                    }
                    else
                    {
                        var note = SongDocumentCodec.CloneTimedNote(original);
                        if (shift > 0) { note.StartMs = anchor; note.DurationMs = originalEnd - anchor; }
                        pitches.Add(note.MidiNoteNumber, note);
                    }
                }
                arranged.AddRange(pitches.Values.OrderBy(note => note.MidiNoteNumber));
                start = end;
            }
            document.TimedNotes = arranged;
            document.Notes = SongDocumentCodec.BuildTimedNotation(arranged);
            var profile = document.ExecutionProfile ?? new KeyboardExecutionProfile { Name = "Подготовка к игре" };
            string previousThresholds = profile.ThresholdFingerprint();
            profile.MinimumHoldMs = Math.Max(20, profile.MinimumHoldMs);
            profile.MinimumKeyGapMs = Math.Max(8, profile.MinimumKeyGapMs);
            profile.MinimumModifierLeadMs = Math.Max(2, profile.MinimumModifierLeadMs);
            if (profile.ThresholdFingerprint() != previousThresholds)
            {
                profile.GameConfirmedUtc = ""; profile.GameConfirmedFingerprint = "";
                profile.AudioEvidence = null;
            }
            document.ExecutionProfile = profile;
            token.ThrowIfCancellationRequested();
            result.Prepared = SongDocumentCodec.Prepare(document);
            result.ResultNoteCount = arranged.Count;
            var timeline = PlaybackTimeline.Create(result.Prepared, false, token);
            result.Analysis = KeyboardPlaybackPlan.Create(timeline, result.Prepared.Document, true, mode, token).Analysis;
            token.ThrowIfCancellationRequested();
            return result;
        }
    }
}
