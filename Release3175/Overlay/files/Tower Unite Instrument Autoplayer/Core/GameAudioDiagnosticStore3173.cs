using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class GameAudioTake3173
    {
        public int Schema { get; set; } = 1;
        public string Id { get; set; }
        public string CreatedUtc { get; set; }
        public string State { get; set; } = "captured";
        public string Error { get; set; } = "";
        public string AnalysisEngine { get; set; } = SongRecognitionEngines3171.BasicPitch;
        public long AudioBytes { get; set; }
        public string AudioSha256 { get; set; } = "";
        public PlaybackRunReport Playback { get; set; }
        public GameAudioCaptureInfo3173 Capture { get; set; }
        public GameAudioCaptureResult3173 CaptureDetails { get; set; }
        public List<GameAudioSentNote3173> SentNotes { get; set; } = new List<GameAudioSentNote3173>();
    }

    internal sealed class GameAudioDiagnosticStore3173
    {
        // A bounded take can contain the 16K sender-edge trace, the 8K captured
        // attack list and the existing acoustic detail rows. UTF-8 evidence in
        // Russian may fit the serializer's character budget but exceed 8 MiB.
        internal const int MaxTakeJsonBytes = 16 * 1024 * 1024;
        private readonly string root;
        internal GameAudioDiagnosticStore3173(string directory) { root = Path.GetFullPath(directory); }
        internal string DirectoryFor(string id)
        {
            Guid parsed;
            if (id == null || id.Length != 32 || !Guid.TryParseExact(id, "N", out parsed))
                throw new InvalidDataException("Некорректный идентификатор звуковой записи.");
            return Path.Combine(root, id);
        }
        internal string AudioPath(string id) { return Path.Combine(DirectoryFor(id), "capture.wav"); }
        internal string RecognizedMidiPath(string id) { return Path.Combine(DirectoryFor(id), "heard.mid"); }
        internal void CommitCapturedAudio(GameAudioTake3173 take)
        {
            using (var file = new FileStream(AudioPath(take.Id), FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                if (file.Length < 44 || file.Length > 128 * 1024 * 1024)
                    throw new InvalidDataException("Звуковая запись имеет недопустимый размер.");
                take.AudioBytes = file.Length; take.AudioSha256 = Hash(file);
            }
            Save(take);
        }
        private static string Hash(Stream input)
        { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(input)).Replace("-", "").ToLowerInvariant(); }
        internal void Save(GameAudioTake3173 take)
        {
            Validate(take);
            if (take.Playback != null && take.Playback.InputTrace != null && take.Playback.InputTrace.Timing == null)
                take.Playback.InputTrace.RebuildTiming();
            string json = Serializer().Serialize(take);
            if (Encoding.UTF8.GetByteCount(json) > MaxTakeJsonBytes)
                throw new InvalidDataException("Сведения о звуковой записи превышают допустимый размер.");
            string directory = DirectoryFor(take.Id); System.IO.Directory.CreateDirectory(directory);
            WriteAtomic(Path.Combine(directory, "take.json"), json);
            WriteAtomic(Path.Combine(root, "latest.txt"), take.Id);
        }
        internal GameAudioTake3173 LoadLatest()
        {
            string latest = Path.Combine(root, "latest.txt");
            if (!File.Exists(latest)) return null;
            if (new FileInfo(latest).Length > 128) throw new InvalidDataException("Повреждён указатель звуковой записи.");
            return Load(File.ReadAllText(latest, Encoding.UTF8).Trim());
        }
        internal GameAudioTake3173 Load(string id)
        {
            string path = Path.Combine(DirectoryFor(id), "take.json");
            if (!File.Exists(path) || new FileInfo(path).Length > MaxTakeJsonBytes)
                throw new InvalidDataException("Сведения о звуковой записи отсутствуют или повреждены.");
            return DeserializeSnapshot(File.ReadAllText(path, Encoding.UTF8), id);
        }
        // Exporters validate the same immutable JSON bytes that they copy, rather
        // than rereading a take that an in-progress analysis may have replaced.
        internal static GameAudioTake3173 DeserializeSnapshot(string json, string expectedId)
        {
            if (json == null || json.Length > MaxTakeJsonBytes || Encoding.UTF8.GetByteCount(json) > MaxTakeJsonBytes)
                throw new InvalidDataException("Сведения о звуковой записи отсутствуют или повреждены.");
            var value = Serializer().Deserialize<GameAudioTake3173>(json);
            Validate(value);
            // Optional in pre-3.17.5 takes. Rebuild only in memory from the bounded
            // immutable events: an old/missing summary is never a zero-ms pulse,
            // and a caller-supplied summary cannot override the recorded edges.
            if (value.Playback != null && value.Playback.InputTrace != null)
                value.Playback.InputTrace.RebuildTiming();
            if (value.Id != expectedId) throw new InvalidDataException("Запись относится к другому сеансу.");
            return value;
        }
        private static JavaScriptSerializer Serializer()
        {
            var serializer = new JavaScriptSerializer { MaxJsonLength = MaxTakeJsonBytes };
            serializer.RegisterConverters(new[] { new TimingSnapshotConverter3174() });
            return serializer;
        }
        // KeyboardTimingAnalysis deliberately exposes internal setters. The
        // default Framework serializer writes its values but silently skips those
        // setters when loading, turning an existing 4-ms pulse into a reported 0.
        // Keep the existing JSON shape and restore only this fixed set of fields.
        private sealed class TimingSnapshotConverter3174 : JavaScriptConverter
        {
            public override IEnumerable<Type> SupportedTypes { get { return new[] { typeof(KeyboardTimingAnalysis) }; } }
            private static T Read<T>(IDictionary<string, object> fields, string name, T fallback, JavaScriptSerializer serializer)
            { object value; return fields.TryGetValue(name, out value) ? serializer.ConvertToType<T>(value) : fallback; }
            public override object Deserialize(IDictionary<string, object> fields, Type type, JavaScriptSerializer serializer)
            {
                var value = new KeyboardTimingAnalysis();
                value.PlaybackMode = Read(fields, "PlaybackMode", value.PlaybackMode, serializer);
                value.DispatchHeadroomMs = Read(fields, "DispatchHeadroomMs", value.DispatchHeadroomMs, serializer);
                value.TimerJitterBudgetMs = Read(fields, "TimerJitterBudgetMs", value.TimerJitterBudgetMs, serializer);
                value.ExecutionProfileName = Read(fields, "ExecutionProfileName", value.ExecutionProfileName, serializer);
                value.EstimatedDispatchLatenessMs = Read(fields, "EstimatedDispatchLatenessMs", value.EstimatedDispatchLatenessMs, serializer);
                value.DispatchFeasibilityVerified = Read(fields, "DispatchFeasibilityVerified", value.DispatchFeasibilityVerified, serializer);
                value.HoldMs = Read(fields, "HoldMs", value.HoldMs, serializer);
                value.ModifierLeadMs = Read(fields, "ModifierLeadMs", value.ModifierLeadMs, serializer);
                value.KeyGapMs = Read(fields, "KeyGapMs", value.KeyGapMs, serializer);
                value.MaxNotesPerBurst = Read(fields, "MaxNotesPerBurst", value.MaxNotesPerBurst, serializer);
                value.BurstGapMs = Read(fields, "BurstGapMs", value.BurstGapMs, serializer);
                value.MaxOnsetLatenessMs = Read(fields, "MaxOnsetLatenessMs", value.MaxOnsetLatenessMs, serializer);
                value.SharedKeyConflictCount = Read(fields, "SharedKeyConflictCount", value.SharedKeyConflictCount, serializer);
                value.ProjectedNoteCount = Read(fields, "ProjectedNoteCount", value.ProjectedNoteCount, serializer);
                value.PhysicalNoteCount = Read(fields, "PhysicalNoteCount", value.PhysicalNoteCount, serializer);
                value.AutomaticTempoScale = Read(fields, "AutomaticTempoScale", value.AutomaticTempoScale, serializer);
                value.EffectiveTempoPercent = Read(fields, "EffectiveTempoPercent", value.EffectiveTempoPercent, serializer);
                value.IsOverloaded = Read(fields, "IsOverloaded", value.IsOverloaded, serializer);
                value.Summary = Read(fields, "Summary", value.Summary, serializer);
                return value;
            }
            public override IDictionary<string, object> Serialize(object obj, JavaScriptSerializer serializer)
            {
                var value = (KeyboardTimingAnalysis)obj;
                return new Dictionary<string, object> {
                    { "PlaybackMode", value.PlaybackMode }, { "PreservesTempo", value.PreservesTempo },
                    { "DispatchHeadroomMs", value.DispatchHeadroomMs }, { "TimerJitterBudgetMs", value.TimerJitterBudgetMs },
                    { "ExecutionProfileName", value.ExecutionProfileName }, { "EstimatedDispatchLatenessMs", value.EstimatedDispatchLatenessMs },
                    { "DispatchFeasibilityVerified", value.DispatchFeasibilityVerified }, { "HoldMs", value.HoldMs },
                    { "ModifierLeadMs", value.ModifierLeadMs }, { "KeyGapMs", value.KeyGapMs },
                    { "MaxNotesPerBurst", value.MaxNotesPerBurst }, { "BurstGapMs", value.BurstGapMs },
                    { "MaxOnsetLatenessMs", value.MaxOnsetLatenessMs }, { "SharedKeyConflictCount", value.SharedKeyConflictCount },
                    { "ProjectedNoteCount", value.ProjectedNoteCount }, { "PhysicalNoteCount", value.PhysicalNoteCount },
                    { "AutomaticTempoScale", value.AutomaticTempoScale }, { "EffectiveTempoPercent", value.EffectiveTempoPercent },
                    { "IsOverloaded", value.IsOverloaded }, { "Summary", value.Summary }
                };
            }
        }
        private static void Validate(GameAudioTake3173 take)
        {
            Guid parsed;
            if (take == null || take.Schema != 1 || take.Id == null || !Guid.TryParseExact(take.Id, "N", out parsed)
                || !SongRecognitionEngines3171.IsSupported(take.AnalysisEngine)
                || take.SentNotes == null || take.SentNotes.Count > GameAudioDispatchTrace3173.Capacity)
                throw new InvalidDataException("Некорректные сведения о звуковой записи.");
            if (take.SentNotes.Any(n => n == null || n.MidiNote < 0 || n.MidiNote > 127
                || !SongDocumentCodec.Finite(n.CaptureTimeMs) || n.CaptureTimeMs < 0 || n.CaptureTimeMs > 91000
                || !SongDocumentCodec.Finite(n.SongTimeMs)))
                throw new InvalidDataException("Повреждён журнал отправленных нот.");
            if (take.Capture != null && (!SongDocumentCodec.Finite(take.Capture.CapturedDurationMs)
                || take.Capture.CapturedDurationMs < 0 || take.Capture.CapturedDurationMs > 91000))
                throw new InvalidDataException("Повреждена длительность записи.");
            if (take.Playback != null && take.Playback.InputTrace != null)
                take.Playback.InputTrace.ValidateBounded();
        }
        private static void WriteAtomic(string path, string text)
        {
            System.IO.Directory.CreateDirectory(Path.GetDirectoryName(path));
            string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                File.WriteAllText(temporary, text, new UTF8Encoding(false));
                if (File.Exists(path)) File.Replace(temporary, path, null); else File.Move(temporary, path);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }

        internal async System.Threading.Tasks.Task<GameAudioEvidenceReport3173> AnalyzeAsync(GameAudioTake3173 take,
            string recognitionRoot, Action<string, int?> progress, CancellationToken cancellation)
        {
            Validate(take);
            if (take.Capture == null || !File.Exists(AudioPath(take.Id)))
                throw new InvalidOperationException("Звук не был записан. Начните новую проверку.");
            if (take.State == "completed")
            {
                // Viewing/resuming an already completed take is idempotent. A
                // previous successful worker has retired its checkpoints; sending
                // it through the normal resume path would repeat the whole model.
                cancellation.ThrowIfCancellationRequested();
                using (var completedAudio = new FileStream(AudioPath(take.Id), FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                    VerifyAudioBinding(take, completedAudio);
                    return CompletedEvidence(take);
                }
            }
            take.State = "analyzing"; take.Error = "";
            if (take.Playback != null) take.Playback.AudioEvidence = null;
            Save(take);
            try
            {
                // Keep a read lease for the whole inference. A saved sender trace
                // must never be paired with a changed/replaced audio recording.
                using (var audioLease = new FileStream(AudioPath(take.Id), FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                VerifyAudioBinding(take, audioLease);
                var engine = new SongRecognitionEngine3170(recognitionRoot);
                // Stable id + immutable WAV allow the existing checked inference
                // checkpoints to resume this take after cancellation/restart.
                var job = new SongRecognitionJob3170 { Id = take.Id, SourceUrl = AudioPath(take.Id),
                    Title = "Звуковая проверка исполнения", Options = new SongRecognitionOptions3170 {
                        AnalysisEngine = take.AnalysisEngine, StartSeconds = 0,
                        EndSeconds = Math.Max(.01, take.Capture.CapturedDurationMs / 1000.0),
                        SuppressQuietTailOnsets = false } };
                var recognized = await engine.RunAsync(job, (state, text, percent) => progress(text, percent), cancellation).ConfigureAwait(false);
                cancellation.ThrowIfCancellationRequested();
                List<GameAudioObservedNote3173> observed;
                if (recognized.NoteCount == 0)
                {
                    observed = new List<GameAudioObservedNote3173>();
                    if (File.Exists(RecognizedMidiPath(take.Id))) File.Delete(RecognizedMidiPath(take.Id));
                }
                else
                {
                    observed = GameAudioEvidenceAnalyzer3173.ReadMidi(recognized.MidiPath, cancellation);
                    File.Copy(recognized.MidiPath, RecognizedMidiPath(take.Id), true);
                }
                take.Capture.AnalysisEngine = take.AnalysisEngine;
                var result = GameAudioEvidenceAnalyzer3173.Analyze(take.SentNotes, observed, take.Capture, cancellation);
                if (take.Playback == null) take.Playback = new PlaybackRunReport();
                take.Playback.AudioEvidence = result;
                take.Playback.Evidence = "Журнал содержит успешные отправки клавиш и отдельное сопоставление с распознанным звуком. Внутреннее подтверждение приёма игрой недоступно.";
                take.State = "completed"; take.Error = ""; Save(take);
                return result;
                }
            }
            catch (OperationCanceledException)
            { take.State = "interrupted"; take.Error = "Анализ записи остановлен. Запись и журнал сохранены; анализ можно продолжить."; Save(take); throw; }
            catch (Exception error)
            { take.State = "failed"; take.Error = error.Message; Save(take); throw; }
        }
        private static void VerifyAudioBinding(GameAudioTake3173 take, Stream audio)
        {
            if (audio.Length != take.AudioBytes || string.IsNullOrEmpty(take.AudioSha256)
                || !string.Equals(Hash(audio), take.AudioSha256, StringComparison.Ordinal))
                throw new InvalidDataException("Звуковая запись изменилась после захвата. Для сравнения с этим журналом требуется исходная запись. Начните новую звуковую проверку.");
        }
        private static GameAudioEvidenceReport3173 CompletedEvidence(GameAudioTake3173 take)
        {
            var result = take.Playback == null ? null : take.Playback.AudioEvidence;
            bool valid = result != null && result.Schema == 1 && result.Capture != null
                && new[] { "compared", "partial", "uncertain", "unavailable" }.Contains(result.Status)
                && result.Capture.CapturedDurationMs == take.Capture.CapturedDurationMs
                && result.Capture.ProcessIsolated == take.Capture.ProcessIsolated
                && result.Capture.ProcessId == take.Capture.ProcessId
                && result.Capture.AnalysisEngine == take.Capture.AnalysisEngine
                && result.Capture.AnalysisEngine == take.AnalysisEngine
                && result.Capture.Discontinuities == take.Capture.Discontinuities
                && result.Capture.ClippedFraction == take.Capture.ClippedFraction
                && result.Capture.PartialCapture == take.Capture.PartialCapture
                && result.Capture.TraceTruncated == take.Capture.TraceTruncated
                && result.Capture.TotalSentAttacks == take.Capture.TotalSentAttacks
                && result.Notes != null && result.UnmatchedAudioNotes != null;
            // A completed unavailable result (for example, silence) is itself a
            // final diagnosis. It legitimately has no per-note comparison rows.
            if (valid && result.Status != "unavailable")
            {
                valid = result.SentTraceNotes == take.SentNotes.Count && result.OmittedNoteDetails == 0
                    && result.Notes.Count == take.SentNotes.Count && result.Notes.All(n => n != null)
                    && result.ComparedSentNotes + result.OutsideCaptureNotes == result.SentTraceNotes
                    && result.HeardMatches + result.NotDetectedNotes + result.UncertainNotes == result.ComparedSentNotes;
                if (valid)
                    valid = result.HeardMatches == result.Notes.Count(n => n.Outcome == "heard_match")
                        && result.NotDetectedNotes == result.Notes.Count(n => n.Outcome == "not_detected")
                        && result.UncertainNotes == result.Notes.Count(n => n.Outcome == "uncertain")
                        && result.OutsideCaptureNotes == result.Notes.Count(n => n.Outcome == "outside_capture");
                if (valid)
                {
                    var sent = take.SentNotes.OrderBy(n => n.CaptureTimeMs).ThenBy(n => n.Sequence).ToArray();
                    var compared = result.Notes.OrderBy(n => n.CaptureTimeMs).ThenBy(n => n.Sequence).ToArray();
                    for (int i = 0; i < sent.Length && valid; i++)
                        valid = sent[i].Sequence == compared[i].Sequence && sent[i].MidiNote == compared[i].MidiNote
                            && sent[i].CaptureTimeMs == compared[i].CaptureTimeMs && sent[i].SongTimeMs == compared[i].SongTimeMs
                            && sent[i].PhysicalKey == compared[i].PhysicalKey && sent[i].Shift == compared[i].Shift && sent[i].Pass == compared[i].Pass;
                }
            }
            if (!valid)
                throw new InvalidDataException("Сохранённый итог звуковой проверки отсутствует или повреждён. Автоматический повтор анализа не запущен. Начните новую звуковую проверку.");
            return result;
        }
    }
}
