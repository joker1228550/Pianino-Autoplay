using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using Melanchall.DryWetMidi.Core;
using Melanchall.DryWetMidi.Interaction;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // These are successful sender calls, not acknowledgements from the game.
    // CaptureTimeMs and the WAV origin must use the same Stopwatch/QPC clock.
    public sealed class GameAudioSentNote3173
    {
        public int Sequence { get; set; }
        public double CaptureTimeMs { get; set; }
        public double SongTimeMs { get; set; }
        public int MidiNote { get; set; }
        public int PhysicalKey { get; set; }
        public bool Shift { get; set; }
        public int Pass { get; set; }
    }

    public sealed class GameAudioObservedNote3173
    {
        public double StartMs { get; set; }
        public double DurationMs { get; set; }
        public int MidiNote { get; set; }
        public int Velocity { get; set; }
    }

    public sealed class GameAudioCaptureInfo3173
    {
        public string Source { get; set; } = "";
        public int ProcessId { get; set; }
        public string ProcessName { get; set; } = "";
        public bool ProcessIsolated { get; set; }
        public double CapturedDurationMs { get; set; }
        public int Discontinuities { get; set; }
        public double ClippedFraction { get; set; }
        public bool PartialCapture { get; set; }
        public bool TraceTruncated { get; set; }
        public long TotalSentAttacks { get; set; }
        public string AnalysisEngine { get; set; } = "";
    }

    public sealed class GameAudioNoteComparison3173
    {
        public int Sequence { get; set; }
        public double CaptureTimeMs { get; set; }
        public double SongTimeMs { get; set; }
        public int MidiNote { get; set; }
        public int PhysicalKey { get; set; }
        public bool Shift { get; set; }
        public int Pass { get; set; }
        // heard_match, not_detected, uncertain, or outside_capture.
        public string Outcome { get; set; }
        public string Reason { get; set; }
        public double? ObservedStartMs { get; set; }
        public double? TimingErrorMs { get; set; }
        public int[] NearbyObservedPitches { get; set; } = new int[0];
    }

    public sealed class GameAudioUnmatchedNote3173
    {
        public double StartMs { get; set; }
        public int MidiNote { get; set; }
        // not_matched, ambiguous, or outside_comparison.
        public string Outcome { get; set; }
    }

    public sealed class GameAudioEvidenceReport3173
    {
        public int Schema { get; set; } = 1;
        public string Utc { get; set; } = "";
        public string Status { get; set; } = "unavailable";
        public string Reason { get; set; } = "";
        public string Evidence { get; set; } = "Сравнение отправленных клавиш с новыми началами нот, распознанными в аудио. Это косвенное звуковое свидетельство, а не ответ игры о приёме клавиш. Нота без распознанного нового начала не считается доказанно пропущенной игрой.";
        // Neither a perfect transcription match nor a private audio capture can
        // establish that the game's internal input handler accepted a key.
        public bool GameConfirmed { get { return false; } }
        public GameAudioCaptureInfo3173 Capture { get; set; }
        public bool SynchronizationAvailable { get; set; }
        public bool SynchronizationAmbiguous { get; set; }
        public double? EstimatedAudioOffsetMs { get; set; }
        public double TimingToleranceMs { get; set; } = GameAudioEvidenceAnalyzer3173.TimingToleranceMs;
        public int SynchronizationSupportNotes { get; set; }
        public int SynchronizationSupportGroups { get; set; }
        public int SynchronizationDistinctPitches { get; set; }
        public double? AverageAbsoluteTimingErrorMs { get; set; }
        public int SentTraceNotes { get; set; }
        public long TotalSentAttacks { get; set; }
        public int ComparedSentNotes { get; set; }
        public int HeardMatches { get; set; }
        public int NotDetectedNotes { get; set; }
        public int UncertainNotes { get; set; }
        public int OutsideCaptureNotes { get; set; }
        public int RecognizedNotes { get; set; }
        public int UnmatchedRecognizedNotes { get; set; }
        public int AmbiguousRecognizedNotes { get; set; }
        public int OutsideComparisonRecognizedNotes { get; set; }
        public int OmittedNoteDetails { get; set; }
        public int OmittedRecognizedDetails { get; set; }
        public List<GameAudioNoteComparison3173> Notes { get; set; } = new List<GameAudioNoteComparison3173>();
        public List<GameAudioUnmatchedNote3173> UnmatchedAudioNotes { get; set; } = new List<GameAudioUnmatchedNote3173>();

        public string Describe()
        {
            if (Status == "unavailable") return "Звуковое сравнение недоступно: " + Reason;
            return "Совпадения начал нот: " + HeardMatches + "; не найдено: " + NotDetectedNotes
                + "; неопределённо: " + UncertainNotes + "; вне записи: " + OutsideCaptureNotes + ". " + Reason;
        }
    }

    /// <summary>
    /// Compares raw neural-transcription onsets with successful dispatches. All
    /// pitches remain absolute MIDI pitches; there is no keyboard-range folding,
    /// duration-to-key-hold inference, acceptance probability or game confirmation.
    /// Work and exported details are bounded independently of recording content.
    /// </summary>
    internal static class GameAudioEvidenceAnalyzer3173
    {
        internal const double TimingToleranceMs = 60;
        internal const double MaximumOffsetMs = 1500;
        internal const double TailGuardMs = 120;
        internal const int MaximumNotes = 24000;
        internal const int MaximumDetailRows = 12000;
        private const double MinimumGroupSeparationMs = 150;
        private const double OffsetStepMs = 10;

        internal static GameAudioEvidenceReport3173 Unavailable(string reason, GameAudioCaptureInfo3173 capture = null)
        {
            return new GameAudioEvidenceReport3173 { Utc = DateTime.UtcNow.ToString("O"), Status = "unavailable",
                Reason = Limit(reason, 3000), Capture = capture == null ? null : CopyCapture(capture) };
        }

        internal static GameAudioEvidenceReport3173 Analyze(IEnumerable<GameAudioSentNote3173> sent,
            IEnumerable<GameAudioObservedNote3173> observed, GameAudioCaptureInfo3173 capture,
            CancellationToken token = default(CancellationToken))
        {
            token.ThrowIfCancellationRequested();
            if (capture == null) throw new ArgumentNullException(nameof(capture));
            var input = new ComparisonData(ReadSent(sent, token), ReadObserved(observed, token), CopyCapture(capture));
            var result = new GameAudioEvidenceReport3173 { Utc = DateTime.UtcNow.ToString("O"), Capture = input.Capture,
                SentTraceNotes = input.Sent.Length, TotalSentAttacks = Math.Max(input.Sent.Length, input.Capture.TotalSentAttacks),
                RecognizedNotes = input.Heard.Length };
            if (input.Capture.AnalysisEngine.Length == 0)
            {
                result.Status = "unavailable";
                result.Reason = "Модель распознавания не указана. Отправки клавиш не заменяют анализ аудио.";
                AddUncertainWithoutAnalysis(input, result, token); return result;
            }

            var scores = new List<AlignmentScore>();
            AlignmentScore best = null;
            if (input.Sent.Length > 0 && input.Heard.Length > 0 && input.Capture.CapturedDurationMs > TailGuardMs)
            {
                for (double offset = 0; offset <= MaximumOffsetMs; offset += OffsetStepMs)
                {
                    token.ThrowIfCancellationRequested();
                    AlignmentScore candidate = Score(input, offset, token);
                    scores.Add(candidate);
                    if (Better(candidate, best)) best = candidate;
                }
                if (best != null && best.UniqueMatches > 0)
                {
                    // A median refines the coarse search without fitting a local
                    // time warp, changing song tempo or hiding accumulated drift.
                    var offsets = UniqueOffsets(input, best.OffsetMs, token);
                    if (offsets.Count > 0)
                    {
                        offsets.Sort();
                        double refined = Math.Max(0, Math.Min(MaximumOffsetMs, offsets[offsets.Count / 2]));
                        AlignmentScore candidate = Score(input, refined, token);
                        if (Better(candidate, best)) best = candidate;
                    }
                }
            }
            bool support = best != null && best.UniqueMatches >= 4 && best.IndependentGroups >= 4
                && best.DistinctPitches >= 3 && best.Coverage >= .35 && best.Precision >= .35;
            bool ambiguous = support && scores.Any(other => Math.Abs(other.OffsetMs - best.OffsetMs) >= 2 * TimingToleranceMs
                && other.UniqueMatches >= best.UniqueMatches - Math.Max(1, best.UniqueMatches / 20)
                && other.IndependentGroups >= 4 && other.DistinctPitches >= 3
                && other.MeanError <= best.MeanError + 15);
            bool healthy = input.Capture.Discontinuities == 0 && input.Capture.ClippedFraction <= .03
                && !input.Capture.TraceTruncated;
            result.SynchronizationAvailable = support && !ambiguous && healthy;
            result.SynchronizationAmbiguous = ambiguous;
            if (best != null)
            {
                result.SynchronizationSupportNotes = best.UniqueMatches;
                result.SynchronizationSupportGroups = best.IndependentGroups;
                result.SynchronizationDistinctPitches = best.DistinctPitches;
                // Tentative offsets are intentionally not exported as measured
                // latency when support or capture integrity is inadequate.
                if (result.SynchronizationAvailable)
                {
                    result.EstimatedAudioOffsetMs = best.OffsetMs;
                    result.AverageAbsoluteTimingErrorMs = best.MeanError;
                }
            }

            BuildComparisons(input, result, result.SynchronizationAvailable ? best.OffsetMs : 0, token);
            if (!healthy)
            {
                result.Status = "uncertain";
                var faults = new List<string>();
                if (input.Capture.Discontinuities > 0) faults.Add("разрывы или ошибки временных меток аудио: " + input.Capture.Discontinuities);
                if (input.Capture.ClippedFraction > .03) faults.Add("перегрузка звука более 3% записи");
                if (input.Capture.TraceTruncated) faults.Add("неполный журнал отправок");
                result.Reason = "Сопоставление неопределённо: " + string.Join("; ", faults) + ". Повторите короткую проверку.";
            }
            else if (!support)
            {
                result.Status = "uncertain";
                result.Reason = input.Heard.Length == 0
                    ? "Модель не обнаружила нот. Это может быть тишина, неподходящий звуковой источник или ошибка распознавания; потеря нот игрой не доказана."
                    : "Недостаточно независимых совпадений для синхронизации. Нужны хотя бы 4 разнесённых начала и 3 разные высоты; короткие и плотные повторы могут остаться неопределёнными.";
            }
            else if (ambiguous)
            {
                result.Status = "uncertain";
                result.Reason = "Найдено несколько сопоставимых сдвигов записи. Повторяющийся рисунок не позволяет надёжно связать звук с отдельными отправками.";
            }
            else
            {
                result.Status = input.Capture.PartialCapture ? "partial" : "compared";
                result.Reason = input.Capture.PartialCapture
                    ? "Сравнён только захваченный фрагмент. Остальная композиция не проверена."
                    : "Сравнены начала нот в пределах записи; последние 120 мс оставлены вне сравнения из-за границы аудио.";
                result.Reason += " «Не найдено» означает отсутствие нового начала в распознавании, а не доказанный пропуск нажатия игрой.";
            }
            if (!input.Capture.ProcessIsolated)
                result.Reason += " Записан общий выход Windows: совпадения могут относиться к звукам других приложений.";
            token.ThrowIfCancellationRequested();
            return result;
        }

        // Read only original NoteOn pitches and the original tempo map. Calling
        // PlaylistDocumentImporter here would fold notes into the playable range
        // and can conceal the very wrong-octave problem being investigated.
        // MidiImporter is also avoided: evidence MIDI is not a user composition
        // and must not enter the original-MIDI archive as a side effect.
        internal static List<GameAudioObservedNote3173> ReadMidi(string path, CancellationToken token = default(CancellationToken))
        {
            token.ThrowIfCancellationRequested();
            if (string.IsNullOrWhiteSpace(path)) throw new ArgumentException("Не указан MIDI звукового анализа.", nameof(path));
            var info = new FileInfo(path);
            if (!info.Exists || info.Length < 14 || info.Length > 32 * 1024 * 1024)
                throw new InvalidDataException("MIDI звукового анализа отсутствует или имеет недопустимый размер.");
            MidiFile file = MidiFile.Read(path);
            if (file.OriginalFormat == MidiFileFormat.MultiSequence)
                throw new InvalidDataException("Звуковое сравнение не принимает независимые временные шкалы MIDI format 2.");
            var tempo = file.GetTempoMap();
            var notes = new List<GameAudioObservedNote3173>();
            foreach (TrackChunk track in file.GetTrackChunks())
            {
                long tick = 0;
                foreach (MidiEvent item in track.Events)
                {
                    token.ThrowIfCancellationRequested();
                    tick = checked(tick + item.DeltaTime);
                    var onset = item as NoteOnEvent;
                    if (onset == null || (int)onset.Velocity == 0 || (int)onset.Channel == 9) continue;
                    if (notes.Count >= MaximumNotes) throw new InvalidDataException("Слишком много нот для короткой звуковой проверки.");
                    double time = TimeConverter.ConvertTo<MetricTimeSpan>(tick, tempo).TotalMicroseconds / 1000.0;
                    if (!FiniteRange(time, 0, 3600000)) throw new InvalidDataException("Время ноты звукового анализа выходит за допустимые пределы.");
                    notes.Add(new GameAudioObservedNote3173 { StartMs = time, MidiNote = (int)onset.NoteNumber,
                        Velocity = (int)onset.Velocity, DurationMs = 0 });
                }
            }
            token.ThrowIfCancellationRequested();
            return notes.OrderBy(note => note.StartMs).ThenBy(note => note.MidiNote).ToList();
        }

        private sealed class ComparisonData
        {
            internal readonly GameAudioSentNote3173[] Sent;
            internal readonly GameAudioObservedNote3173[] Heard;
            internal readonly GameAudioCaptureInfo3173 Capture;
            internal readonly int[][] SentByPitch, HeardByPitch;
            internal ComparisonData(GameAudioSentNote3173[] sent, GameAudioObservedNote3173[] heard, GameAudioCaptureInfo3173 capture)
            {
                Sent = sent; Heard = heard; Capture = capture;
                SentByPitch = Enumerable.Range(0, 128).Select(p => Enumerable.Range(0, sent.Length).Where(i => sent[i].MidiNote == p).ToArray()).ToArray();
                HeardByPitch = Enumerable.Range(0, 128).Select(p => Enumerable.Range(0, heard.Length).Where(i => heard[i].MidiNote == p).ToArray()).ToArray();
            }
        }
        private sealed class AlignmentScore
        {
            internal double OffsetMs, MeanError, Coverage, Precision, TemporalSupport;
            internal int UniqueMatches, IndependentGroups, DistinctPitches;
        }
        private static bool Better(AlignmentScore candidate, AlignmentScore previous)
        {
            // Maximizing count alone can deliberately move a dense pair to the
            // edge of the window until one of its alternatives disappears. A
            // temporal-support score prevents that manufactured uniqueness.
            return previous == null || candidate.TemporalSupport > previous.TemporalSupport + 0.0000001
                || (Math.Abs(candidate.TemporalSupport - previous.TemporalSupport) <= 0.0000001
                    && (candidate.UniqueMatches > previous.UniqueMatches
                        || (candidate.UniqueMatches == previous.UniqueMatches && candidate.MeanError < previous.MeanError)));
        }
        private static AlignmentScore Score(ComparisonData input, double offset, CancellationToken token)
        {
            var score = new AlignmentScore { OffsetMs = offset };
            var times = new List<double>();
            var pitches = new HashSet<int>();
            int comparable = 0; double error = 0, first = double.MaxValue, last = double.MinValue;
            for (int i = 0; i < input.Sent.Length; i++)
            {
                if ((i & 255) == 0) token.ThrowIfCancellationRequested();
                GameAudioSentNote3173 sent = input.Sent[i];
                if (!WithinCapture(input, sent, offset)) continue;
                comparable++; first = Math.Min(first, sent.CaptureTimeMs + offset); last = Math.Max(last, sent.CaptureTimeMs + offset);
                int index;
                if (!UniqueCandidate(input, i, offset, out index)) continue;
                double difference = Math.Abs(input.Heard[index].StartMs - sent.CaptureTimeMs - offset);
                score.UniqueMatches++; error += difference;
                score.TemporalSupport += Math.Max(0, 1 - difference / TimingToleranceMs);
                times.Add(sent.CaptureTimeMs); pitches.Add(sent.MidiNote);
            }
            double previous = double.MinValue;
            foreach (double at in times)
                if (at - previous >= MinimumGroupSeparationMs) { score.IndependentGroups++; previous = at; }
            int audioInSpan = first == double.MaxValue ? 0 : input.Heard.Count(note => note.StartMs >= first - TimingToleranceMs && note.StartMs <= last + TimingToleranceMs);
            score.DistinctPitches = pitches.Count;
            score.Coverage = comparable == 0 ? 0 : score.UniqueMatches / (double)comparable;
            score.Precision = audioInSpan == 0 ? 0 : score.UniqueMatches / (double)audioInSpan;
            score.MeanError = score.UniqueMatches == 0 ? double.MaxValue : error / score.UniqueMatches;
            return score;
        }
        private static List<double> UniqueOffsets(ComparisonData input, double offset, CancellationToken token)
        {
            var result = new List<double>();
            for (int i = 0; i < input.Sent.Length; i++)
            {
                if ((i & 255) == 0) token.ThrowIfCancellationRequested();
                int index;
                if (WithinCapture(input, input.Sent[i], offset) && UniqueCandidate(input, i, offset, out index))
                    result.Add(input.Heard[index].StartMs - input.Sent[i].CaptureTimeMs);
            }
            return result;
        }

        private static bool WithinCapture(ComparisonData data, GameAudioSentNote3173 note, double offset)
        {
            return note.CaptureTimeMs >= 0 && note.CaptureTimeMs + offset >= 0
                && note.CaptureTimeMs + offset + TailGuardMs <= data.Capture.CapturedDurationMs;
        }
        private static bool UniqueCandidate(ComparisonData data, int sentIndex, double offset, out int heardIndex)
        {
            heardIndex = -1;
            GameAudioSentNote3173 note = data.Sent[sentIndex];
            int[] samePitch = data.HeardByPitch[note.MidiNote];
            double target = note.CaptureTimeMs + offset;
            int first = LowerHeard(data, samePitch, target - TimingToleranceMs);
            int after = UpperHeard(data, samePitch, target + TimingToleranceMs);
            if (after - first != 1) return false;
            heardIndex = samePitch[first];
            double origin = data.Heard[heardIndex].StartMs - offset;
            int[] expected = data.SentByPitch[note.MidiNote];
            int start = LowerSent(data, expected, origin - TimingToleranceMs);
            int end = UpperSent(data, expected, origin + TimingToleranceMs);
            int candidates = 0;
            for (int i = start; i < end; i++)
                if (WithinCapture(data, data.Sent[expected[i]], offset) && ++candidates > 1) return false;
            return candidates == 1;
        }
        private static int LowerHeard(ComparisonData data, int[] indices, double time)
        {
            int lo = 0, hi = indices.Length;
            while (lo < hi) { int mid = lo + (hi - lo) / 2; if (data.Heard[indices[mid]].StartMs < time) lo = mid + 1; else hi = mid; }
            return lo;
        }
        private static int UpperHeard(ComparisonData data, int[] indices, double time)
        {
            int lo = 0, hi = indices.Length;
            while (lo < hi) { int mid = lo + (hi - lo) / 2; if (data.Heard[indices[mid]].StartMs <= time) lo = mid + 1; else hi = mid; }
            return lo;
        }
        private static int LowerSent(ComparisonData data, int[] indices, double time)
        {
            int lo = 0, hi = indices.Length;
            while (lo < hi) { int mid = lo + (hi - lo) / 2; if (data.Sent[indices[mid]].CaptureTimeMs < time) lo = mid + 1; else hi = mid; }
            return lo;
        }
        private static int UpperSent(ComparisonData data, int[] indices, double time)
        {
            int lo = 0, hi = indices.Length;
            while (lo < hi) { int mid = lo + (hi - lo) / 2; if (data.Sent[indices[mid]].CaptureTimeMs <= time) lo = mid + 1; else hi = mid; }
            return lo;
        }

        private static void AddUncertainWithoutAnalysis(ComparisonData input, GameAudioEvidenceReport3173 result, CancellationToken token)
        { BuildComparisons(input, result, 0, token); }

        private static void BuildComparisons(ComparisonData data, GameAudioEvidenceReport3173 result, double offset, CancellationToken token)
        {
            var matched = new bool[data.Heard.Length];
            var ambiguous = new bool[data.Heard.Length];
            double first = double.MaxValue, last = double.MinValue;
            for (int i = 0; i < data.Sent.Length; i++)
            {
                if ((i & 255) == 0) token.ThrowIfCancellationRequested();
                GameAudioSentNote3173 sent = data.Sent[i];
                var detail = new GameAudioNoteComparison3173 { Sequence = sent.Sequence, CaptureTimeMs = sent.CaptureTimeMs,
                    SongTimeMs = sent.SongTimeMs, MidiNote = sent.MidiNote, PhysicalKey = sent.PhysicalKey, Shift = sent.Shift, Pass = sent.Pass };
                if (!WithinCapture(data, sent, offset))
                {
                    detail.Outcome = "outside_capture"; detail.Reason = "Атака находится вне записи или слишком близко к её концу.";
                    result.OutsideCaptureNotes++;
                }
                else
                {
                    result.ComparedSentNotes++;
                    first = Math.Min(first, sent.CaptureTimeMs + offset); last = Math.Max(last, sent.CaptureTimeMs + offset);
                    if (!result.SynchronizationAvailable)
                    {
                        detail.Outcome = "uncertain"; detail.Reason = "Надёжное временное сопоставление записи не установлено.";
                        result.UncertainNotes++;
                    }
                    else
                    {
                        int index;
                        if (UniqueCandidate(data, i, offset, out index))
                        {
                            // Bidirectional uniqueness ensures each heard onset
                            // can support at most one successful send.
                            if (matched[index]) throw new InvalidOperationException("Звуковая нота была сопоставлена повторно.");
                            matched[index] = true;
                            detail.Outcome = "heard_match";
                            detail.Reason = "В распознавании найдено одно новое начало ноты той же высоты рядом с отправкой.";
                            detail.ObservedStartMs = data.Heard[index].StartMs;
                            detail.TimingErrorMs = data.Heard[index].StartMs - sent.CaptureTimeMs - offset;
                            result.HeardMatches++;
                        }
                        else
                        {
                            int[] samePitch = data.HeardByPitch[sent.MidiNote];
                            int start = LowerHeard(data, samePitch, sent.CaptureTimeMs + offset - TimingToleranceMs);
                            int end = UpperHeard(data, samePitch, sent.CaptureTimeMs + offset + TimingToleranceMs);
                            if (start < end)
                            {
                                for (int n = start; n < end; n++) ambiguous[samePitch[n]] = true;
                                detail.Outcome = "uncertain";
                                detail.Reason = "Близкие повторы той же высоты допускают несколько соответствий; одна услышанная атака не подтверждает несколько отправок.";
                                result.UncertainNotes++;
                            }
                            else
                            {
                                detail.Outcome = "not_detected";
                                detail.Reason = "Модель не выделила новое начало этой ноты в допустимом окне. Повтор мог слиться с предыдущей нотой или прозвучать позже. Это не доказывает пропуск нажатия игрой.";
                                result.NotDetectedNotes++;
                                detail.NearbyObservedPitches = NearbyPitches(data, sent.CaptureTimeMs + offset);
                            }
                        }
                    }
                }
                if (result.Notes.Count < MaximumDetailRows) result.Notes.Add(detail); else result.OmittedNoteDetails++;
            }
            for (int i = 0; i < data.Heard.Length; i++)
            {
                if ((i & 255) == 0) token.ThrowIfCancellationRequested();
                if (matched[i]) continue;
                GameAudioObservedNote3173 heard = data.Heard[i];
                string outcome;
                if (heard.StartMs > data.Capture.CapturedDurationMs)
                { outcome = "outside_comparison"; result.OutsideComparisonRecognizedNotes++; }
                else if (!result.SynchronizationAvailable)
                { outcome = "ambiguous"; result.AmbiguousRecognizedNotes++; }
                else if (heard.StartMs < first - TimingToleranceMs || heard.StartMs > last + TimingToleranceMs
                    || heard.StartMs < 0 || heard.StartMs > data.Capture.CapturedDurationMs)
                { outcome = "outside_comparison"; result.OutsideComparisonRecognizedNotes++; }
                else if (ambiguous[i])
                { outcome = "ambiguous"; result.AmbiguousRecognizedNotes++; }
                else
                { outcome = "not_matched"; result.UnmatchedRecognizedNotes++; }
                if (result.UnmatchedAudioNotes.Count < MaximumDetailRows)
                    result.UnmatchedAudioNotes.Add(new GameAudioUnmatchedNote3173 { StartMs = heard.StartMs, MidiNote = heard.MidiNote, Outcome = outcome });
                else result.OmittedRecognizedDetails++;
            }
        }
        private static int[] NearbyPitches(ComparisonData data, double time)
        {
            var values = new List<int>();
            for (int pitch = 0; pitch < 128 && values.Count < 12; pitch++)
            {
                int[] indices = data.HeardByPitch[pitch];
                int first = LowerHeard(data, indices, time - TimingToleranceMs);
                if (first < indices.Length && data.Heard[indices[first]].StartMs <= time + TimingToleranceMs) values.Add(pitch);
            }
            return values.ToArray();
        }

        private static GameAudioSentNote3173[] ReadSent(IEnumerable<GameAudioSentNote3173> source, CancellationToken token)
        {
            var result = new List<GameAudioSentNote3173>();
            foreach (GameAudioSentNote3173 note in source ?? Enumerable.Empty<GameAudioSentNote3173>())
            {
                token.ThrowIfCancellationRequested();
                if (note == null || note.Sequence < 0 || !FiniteRange(note.CaptureTimeMs, -60000, 3600000)
                    || !FiniteRange(note.SongTimeMs, 0, 86400000) || note.MidiNote < 0 || note.MidiNote > 127
                    || note.PhysicalKey < 0 || note.PhysicalKey > 255 || note.Pass < 0)
                    throw new InvalidDataException("Некорректная запись отправленной ноты.");
                if (result.Count >= MaximumNotes) throw new InvalidDataException("Журнал нот превышает предел короткой звуковой проверки.");
                result.Add(new GameAudioSentNote3173 { Sequence = note.Sequence, CaptureTimeMs = note.CaptureTimeMs,
                    SongTimeMs = note.SongTimeMs, MidiNote = note.MidiNote, PhysicalKey = note.PhysicalKey, Shift = note.Shift, Pass = note.Pass });
            }
            return result.OrderBy(note => note.CaptureTimeMs).ThenBy(note => note.Sequence).ToArray();
        }
        private static GameAudioObservedNote3173[] ReadObserved(IEnumerable<GameAudioObservedNote3173> source, CancellationToken token)
        {
            var result = new List<GameAudioObservedNote3173>();
            foreach (GameAudioObservedNote3173 note in source ?? Enumerable.Empty<GameAudioObservedNote3173>())
            {
                token.ThrowIfCancellationRequested();
                if (note == null || !FiniteRange(note.StartMs, 0, 3600000) || !FiniteRange(note.DurationMs, 0, 3600000)
                    || note.MidiNote < 0 || note.MidiNote > 127 || note.Velocity < 0 || note.Velocity > 127)
                    throw new InvalidDataException("Некорректная нота звукового распознавания.");
                if (result.Count >= MaximumNotes) throw new InvalidDataException("Распознанных нот слишком много для короткой звуковой проверки.");
                result.Add(new GameAudioObservedNote3173 { StartMs = note.StartMs, DurationMs = note.DurationMs,
                    MidiNote = note.MidiNote, Velocity = note.Velocity });
            }
            return result.OrderBy(note => note.StartMs).ThenBy(note => note.MidiNote).ToArray();
        }
        private static GameAudioCaptureInfo3173 CopyCapture(GameAudioCaptureInfo3173 value)
        {
            if (value.ProcessId < 0 || !FiniteRange(value.CapturedDurationMs, 0, 180000)
                || value.Discontinuities < 0 || value.Discontinuities > 1000000
                || !FiniteRange(value.ClippedFraction, 0, 1) || value.TotalSentAttacks < 0)
                throw new InvalidDataException("Некорректные параметры звуковой записи.");
            return new GameAudioCaptureInfo3173 { Source = Limit(value.Source, 512), ProcessId = value.ProcessId,
                ProcessName = Limit(value.ProcessName, 256), ProcessIsolated = value.ProcessIsolated,
                CapturedDurationMs = value.CapturedDurationMs, Discontinuities = value.Discontinuities,
                ClippedFraction = value.ClippedFraction, PartialCapture = value.PartialCapture, TraceTruncated = value.TraceTruncated,
                TotalSentAttacks = value.TotalSentAttacks, AnalysisEngine = Limit(value.AnalysisEngine, 128) };
        }
        private static bool FiniteRange(double value, double from, double to)
        { return !double.IsNaN(value) && !double.IsInfinity(value) && value >= from && value <= to; }
        private static string Limit(string value, int maximum)
        { value = value ?? ""; return value.Length <= maximum ? value : value.Substring(0, maximum); }
    }
}
