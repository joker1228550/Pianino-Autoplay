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
            string directory = DirectoryFor(take.Id); System.IO.Directory.CreateDirectory(directory);
            WriteAtomic(Path.Combine(directory, "take.json"), Serializer().Serialize(take));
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
            if (!File.Exists(path) || new FileInfo(path).Length > 8 * 1024 * 1024)
                throw new InvalidDataException("Сведения о звуковой записи отсутствуют или повреждены.");
            var value = Serializer().Deserialize<GameAudioTake3173>(File.ReadAllText(path, Encoding.UTF8));
            Validate(value);
            if (value.Id != id) throw new InvalidDataException("Запись относится к другому сеансу.");
            return value;
        }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = 8 * 1024 * 1024 }; }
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
            take.State = "analyzing"; take.Error = "";
            if (take.Playback != null) take.Playback.AudioEvidence = null;
            Save(take);
            try
            {
                // Keep a read lease for the whole inference. A saved sender trace
                // must never be paired with a changed/replaced audio recording.
                using (var audioLease = new FileStream(AudioPath(take.Id), FileMode.Open, FileAccess.Read, FileShare.Read))
                {
                if (audioLease.Length != take.AudioBytes || string.IsNullOrEmpty(take.AudioSha256)
                    || !string.Equals(Hash(audioLease), take.AudioSha256, StringComparison.Ordinal))
                    throw new InvalidDataException("Звуковая запись изменилась после захвата. Для сравнения с этим журналом требуется исходная запись.");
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
    }
}
