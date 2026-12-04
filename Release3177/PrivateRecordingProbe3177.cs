using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

// Test-only adapter. Private paths are CLI inputs and are never committed.
// Mono execution verifies managed replay/comparison, not Windows input or new game audio.
internal static class PrivateRecordingProbe3177
{
    public sealed class Take
    {
        public string State { get; set; }
        public string AnalysisEngine { get; set; }
        public string AudioSha256 { get; set; }
        public long AudioBytes { get; set; }
        public GameAudioCaptureInfo3173 Capture { get; set; }
        public List<GameAudioSentNote3173> SentNotes { get; set; }
    }
    private static int Main(string[] args)
    {
        if (args.Length != 3) throw new ArgumentException("corpus|audio input new-output");
        if (args[0] == "corpus") return KeyboardCorpusRunner.Run(new[] { "--keyboard-corpus", args[1], args[2] });
        if (args[0] != "audio") throw new ArgumentException("Unknown probe");
        string source = Path.GetFullPath(args[1]), output = Path.GetFullPath(args[2]);
        if (Directory.Exists(output)) throw new IOException("Choose a new report directory");
        Directory.CreateDirectory(output);
        var json = new JavaScriptSerializer { MaxJsonLength = 20000000, RecursionLimit = 200 };
        var assembly = typeof(GameAudioEvidenceReport3173).Assembly;
        var analyzer = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.GameAudioEvidenceAnalyzer3173", true);
        var midiReader = analyzer.GetMethod("ReadMidi", BindingFlags.NonPublic | BindingFlags.Static);
        var analyze = analyzer.GetMethod("Analyze", BindingFlags.NonPublic | BindingFlags.Static);
        var records = new List<object>();
        foreach (string file in Directory.GetFiles(source, "take.json", SearchOption.AllDirectories).OrderBy(p => p, StringComparer.Ordinal))
        {
            string directory = Path.GetDirectoryName(file), wav = Path.Combine(directory, "capture.wav");
            string current = Path.Combine(directory, "heard.mid"), previous = Path.Combine(directory, "previous-heard.mid");
            string midi = File.Exists(current) ? current : previous;
            var take = json.Deserialize<Take>(File.ReadAllText(file));
            string inputHash = Hash(wav), takeHash = Hash(file), midiHash = Hash(midi);
            if (inputHash != take.AudioSha256 || new FileInfo(wav).Length != take.AudioBytes)
                throw new InvalidDataException("Stored audio identity mismatch");
            var observed = (List<GameAudioObservedNote3173>)midiReader.Invoke(null, new object[] { midi, CancellationToken.None });
            var report = (GameAudioEvidenceReport3173)analyze.Invoke(null, new object[] { take.SentNotes, observed, take.Capture, CancellationToken.None });
            if (report.GameConfirmed || report.SentTraceNotes != take.SentNotes.Count
                || report.HeardMatches + report.NotDetectedNotes + report.UncertainNotes + report.OutsideCaptureNotes != report.SentTraceNotes
                || Hash(wav) != inputHash || Hash(file) != takeHash || Hash(midi) != midiHash)
                throw new InvalidDataException("Comparison invariants or immutable private input changed");
            string reportName = "take-" + (records.Count + 1) + ".json";
            File.WriteAllText(Path.Combine(output, reportName), json.Serialize(report));
            records.Add(new {
                take_state = take.State, transcription_is_previous = !File.Exists(current),
                audio_sha256 = inputHash, take_sha256 = takeHash, cached_midi_sha256 = midiHash,
                engine_recorded_in_take = take.AnalysisEngine, input_bytes = take.AudioBytes,
                sent_notes = report.SentTraceNotes, recognized_notes = report.RecognizedNotes,
                status = report.Status, synchronized = report.SynchronizationAvailable,
                offset_ms = report.EstimatedAudioOffsetMs, heard_matches = report.HeardMatches,
                not_detected = report.NotDetectedNotes, uncertain = report.UncertainNotes, outside_capture = report.OutsideCaptureNotes,
                game_confirmed = report.GameConfirmed, immutable_inputs_preserved = true, report = reportName
            });
        }
        if (records.Count == 0) throw new InvalidDataException("No private recordings were supplied");
        File.WriteAllText(Path.Combine(output, "summary.json"), json.Serialize(new {
            passed = true, application_sha256 = Hash(assembly.Location), version = assembly.GetName().Version.ToString(),
            platform = Environment.OSVersion.ToString(), mono = Type.GetType("Mono.Runtime") != null,
            records = records, fresh_inference = false, new_live_game_audio = false,
            scope = "Production acoustic comparison over immutable historical sender traces and cached transcription MIDI. Previous MIDI for an interrupted take is labelled separately; this does not verify its unfinished recognition or a new game performance."
        }));
        Console.WriteLine("PASS: " + records.Count + " historical acoustic comparisons; no private input changed; no new game audio claim.");
        return 0;
    }
    private static string Hash(string path)
    { using (var h = SHA256.Create()) using (var stream = File.OpenRead(path)) return BitConverter.ToString(h.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
}
