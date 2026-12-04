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
        internal int MergedSustainedUnisons;
        internal int AddedSustainAttacks;
        internal int RemovedSustainAttacks;
        internal bool ProjectionChanged;
        internal bool SustainOmittedForCapacity;
        internal int OriginalNormalDelayMs;
        internal double OriginalTempoPercent;
        internal bool ProfileChanged;
        internal double MaximumShiftMs;
        internal double WindowMs { get { return KeyboardArrangement3175.WindowMs; } }
        internal bool TempoChanged { get { return Prepared.Document.NormalDelayMs != OriginalNormalDelayMs; } }
        internal bool HasChanges { get { return MergedAttacks != 0 || ShiftedAttacks != 0 || AddedSustainAttacks != 0 || RemovedSustainAttacks != 0 || ProjectionChanged || ProfileChanged || TempoChanged; } }
    }

    /// <summary>
    /// An explicitly reviewed keyboard arrangement. Original MIDI, workspace
    /// source and duration are retained; reviewed tempo changes remain optional.
    /// </summary>
    internal static class KeyboardArrangement3175
    {
        internal const double WindowMs = 10;

        internal static KeyboardArrangementResult3175 Prepare(SongDocument source, CancellationToken token,
            KeyboardPlaybackMode mode = KeyboardPlaybackMode.PreserveTempo, bool automatic = true)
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
            var result = new KeyboardArrangementResult3175 { OriginalNoteCount = document.TimedNotes.Count,
                OriginalNormalDelayMs = document.NormalDelayMs,
                OriginalTempoPercent = 100.0 * document.TimingReferenceNormalMs / document.NormalDelayMs };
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
            if (document.MidiEvents.Count > 0) document.KeyboardAdaptationVersion = 1;
            bool hadProfile = document.ExecutionProfile != null;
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
            result.ProfileChanged = !hadProfile || profile.ThresholdFingerprint() != previousThresholds;
            token.ThrowIfCancellationRequested();
            result.Prepared = SongDocumentCodec.Prepare(document);
            result.ResultNoteCount = arranged.Count;
            var timeline = PlaybackTimeline.Create(result.Prepared, false, token);
            result.Analysis = KeyboardPlaybackPlan.CreateForPreparation(timeline, result.Prepared.Document, automatic, mode, token).Analysis;
            token.ThrowIfCancellationRequested();
            return result;
        }

        // Review remains read-only. When the existing grouping cannot fit the
        // selected pulse widths, propose a lower tempo through the existing
        // document tempo control. Apply/Keep in the owner dialog decides whether
        // to commit it. Never shorten receiver minima or remove another attack.
        internal static KeyboardArrangementResult3175 PrepareForReview(SongDocument source, CancellationToken token,
            KeyboardPlaybackMode mode, bool automatic)
        {
            token.ThrowIfCancellationRequested();
            var input = SongDocumentCodec.Prepare(source).Document;
            List<TimedNoteEvent> originalNotes; int removed;
            if (MajesticSustain3179.TryRestore(input, out originalNotes, out removed))
            {
                input.TimedNotes = originalNotes; input.MajesticSustain = null;
                input.Notes = SongDocumentCodec.BuildTimedNotation(originalNotes);
            }
            else TryRestoreLegacySustain3178(input, mode, automatic, token);
            int previousRepeats = source.TimedNotes.Count - input.TimedNotes.Count;
            var result = PrepareForReviewCore(input, token, mode, automatic);
            result.OriginalNoteCount = source.TimedNotes.Count;
            result.ProjectionChanged = !MajesticSustain3179.SameNotes(source.TimedNotes, result.Prepared.Document.TimedNotes);
            if (result.ProjectionChanged) result.RemovedSustainAttacks = Math.Max(0, previousRepeats);
            else { result.AddedSustainAttacks = 0; result.RemovedSustainAttacks = 0; }
            return result;
        }

        private static void TryRestoreLegacySustain3178(SongDocument source, KeyboardPlaybackMode mode,
            bool automatic, CancellationToken token)
        {
            if (source.MajesticSustain != null || source.KeyboardAdaptationVersion == 0 || source.MidiEvents.Count == 0) return;
            // Version 3.17.8 did not mark generated notes. Reproduce its complete
            // result from the immutable selected MIDI and require an exact
            // projection match. User-authored repetitions/edits never qualify
            // merely because they happen to be spaced one second apart.
            var original = KeyboardMidiAdapter.Adapt(source).Document;
            var grouped = Prepare(original, token, mode, automatic);
            for (int attempt = 0; attempt < 2; attempt++)
            {
                int added;
                var legacy = MajesticSustain3178.Prepare(grouped.Prepared, token, out added);
                if (added > 0 && MajesticSustain3179.SameNotes(source.TimedNotes, legacy.Document.TimedNotes))
                {
                    source.TimedNotes = grouped.Prepared.Document.TimedNotes.Select(SongDocumentCodec.CloneTimedNote).ToList();
                    source.Notes = SongDocumentCodec.BuildTimedNotation(source.TimedNotes);
                    return;
                }
                CoalesceSustainedUnisons(grouped, automatic, mode, token);
            }
        }

        private static KeyboardArrangementResult3175 PrepareForReviewCore(SongDocument source, CancellationToken token,
            KeyboardPlaybackMode mode, bool automatic)
        {
            var result = Prepare(source, token, mode, automatic);
            if (result.Analysis.IsOverloaded) CoalesceSustainedUnisons(result, automatic, mode, token);
            if (!result.Analysis.IsOverloaded || mode != KeyboardPlaybackMode.PreserveTempo)
                return WithSustain(result, automatic, mode, token);
            var grouped = result.Prepared.Document;
            int lower = grouped.NormalDelayMs, upper = lower;
            PreparedSongDocument accepted = null;
            KeyboardTimingAnalysis acceptedAnalysis = null;
            while (upper < 10000)
            {
                token.ThrowIfCancellationRequested();
                upper = Math.Min(10000, Math.Max(upper + 1, (int)Math.Ceiling(upper * 1.25)));
                var candidate = AtTempo(grouped, upper);
                var analysis = Analyze(candidate, automatic, mode, token);
                if (!analysis.IsOverloaded) { accepted = candidate; acceptedAnalysis = analysis; break; }
                lower = upper;
            }
            if (accepted == null) return result;
            // Timer rounding is non-monotonic. Keep a verified passing candidate
            // throughout refinement; the last trial is never assumed to pass.
            while (upper - lower > 1)
            {
                token.ThrowIfCancellationRequested();
                int middle = lower + (upper - lower) / 2;
                var candidate = AtTempo(grouped, middle);
                var analysis = Analyze(candidate, automatic, mode, token);
                if (analysis.IsOverloaded) lower = middle;
                else { upper = middle; accepted = candidate; acceptedAnalysis = analysis; }
            }
            token.ThrowIfCancellationRequested();
            result.Prepared = accepted; result.Analysis = acceptedAnalysis;
            return WithSustain(result, automatic, mode, token);
        }

        private static KeyboardArrangementResult3175 WithSustain(KeyboardArrangementResult3175 result, bool automatic,
            KeyboardPlaybackMode mode, CancellationToken token)
        {
            if (result.Analysis.IsOverloaded) return result;
            int added;
            var candidate = MajesticSustain3179.Prepare(result.Prepared, token, out added);
            if (added == 0) return result;
            var analysis = Analyze(candidate, automatic, mode, token);
            // Extra taps may never force a new slowdown or turn a playable score
            // into a refusal. They are optional; the original attacks win.
            if (analysis.IsOverloaded || analysis.EffectiveTempoPercent + .000001 < result.Analysis.EffectiveTempoPercent)
            { result.SustainOmittedForCapacity = true; return result; }
            result.Prepared = candidate; result.Analysis = analysis; result.AddedSustainAttacks = added;
            result.ResultNoteCount = candidate.Document.TimedNotes.Count;
            return result;
        }

        // Several orchestral tracks can double the same sustained pitch with
        // tens of milliseconds of humanization. A one-shot game receives these
        // overlapping layers as a burst of repeated taps. Only the reviewed
        // keyboard projection coalesces them; every original MIDI event stays.
        // Short articulations and later re-attacks remain separate. The window
        // is anchored at the first note, so it cannot chain through a melody.
        private static void CoalesceSustainedUnisons(KeyboardArrangementResult3175 result, bool automatic,
            KeyboardPlaybackMode mode, CancellationToken token)
        {
            var copy = SongDocumentCodec.Prepare(result.Prepared.Document).Document;
            double scale = (double)copy.NormalDelayMs / copy.TimingReferenceNormalMs;
            var retained = new List<TimedNoteEvent>(copy.TimedNotes.Count);
            var byPitch = new Dictionary<int, TimedNoteEvent>();
            int merged = 0;
            foreach (var note in copy.TimedNotes)
            {
                token.ThrowIfCancellationRequested();
                TimedNoteEvent previous;
                double end = note.StartMs + note.DurationMs;
                if (byPitch.TryGetValue(note.MidiNoteNumber, out previous)
                    && (note.StartMs - previous.StartMs) * scale <= 60
                    && Math.Min(previous.DurationMs, note.DurationMs) * scale >= 250
                    && Math.Min(previous.StartMs + previous.DurationMs, end) - note.StartMs
                        >= Math.Min(previous.DurationMs, note.DurationMs) * .8)
                {
                    previous.DurationMs = Math.Max(previous.StartMs + previous.DurationMs, end) - previous.StartMs;
                    previous.Velocity = Math.Max(previous.Velocity, note.Velocity);
                    merged++;
                }
                else { retained.Add(note); byPitch[note.MidiNoteNumber] = note; }
            }
            if (merged == 0) return;
            copy.TimedNotes = retained; copy.Notes = SongDocumentCodec.BuildTimedNotation(retained);
            var prepared = SongDocumentCodec.Prepare(copy);
            var analysis = Analyze(prepared, automatic, mode, token);
            result.Prepared = prepared; result.Analysis = analysis;
            result.MergedSustainedUnisons = merged; result.MergedAttacks += merged;
            result.ResultNoteCount = retained.Count;
        }

        private static PreparedSongDocument AtTempo(SongDocument grouped, int normal)
        {
            var copy = SongDocumentCodec.Prepare(grouped).Document;
            copy.FastDelayMs = Math.Max(1, Math.Min(10000,
                (int)Math.Round((double)copy.FastDelayMs * normal / copy.NormalDelayMs)));
            copy.NormalDelayMs = normal;
            return SongDocumentCodec.Prepare(copy);
        }

        private static KeyboardTimingAnalysis Analyze(PreparedSongDocument song, bool automatic,
            KeyboardPlaybackMode mode, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            return KeyboardPlaybackPlan.CreateForPreparation(PlaybackTimeline.Create(song, false, token),
                song.Document, automatic, mode, token).Analysis;
        }
    }
}
