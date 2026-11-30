using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

// Opt-in native integration: the actual embedded piano bank -> WAV -> production
// CPU BasicPitch installer/worker -> raw MIDI reader -> acoustic evidence matcher.
// This deliberately does not emit sound, capture an endpoint, send keys or run a game.
internal static class WindowsGameAudio3173Probe
{
    private const string ModelSha256 = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec";
    private const double SyntheticOffsetMs = 180;
    private static readonly UTF8Encoding Utf8 = new UTF8Encoding(false);
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 };

    internal static int Run(string[] args)
    {
        if (args.Length != 2)
        { Console.Error.WriteLine("Usage: --audio-model3173 <new-output-directory>"); return 2; }
        string output = Path.GetFullPath(args[1]);
        if (Directory.Exists(output) || File.Exists(output))
        { Console.Error.WriteLine("Choose a new model integration output directory; preserve previous attempts."); return 2; }
        Directory.CreateDirectory(output);
        var checks = new List<object>();
        var report = new Dictionary<string, object> {
            { "schema", "pianino-game-audio-model3173-v1" }, { "passed", false }, { "status", "FAIL" },
            { "fixture_synthesized", true }, { "real_game", false }, { "real_audio_device", false },
            { "real_keyboard_input", false }, { "game_confirmed", false }, { "real_production_model", false },
            { "scope", "Offline synthetic piano fixture through the production CPU model and evidence matcher. No game, device capture or input acknowledgement." },
            { "started_utc", DateTime.UtcNow.ToString("O") }, { "checks", checks }
        };
        var clock = Stopwatch.StartNew();
        using (var cancellation = new CancellationTokenSource(TimeSpan.FromMinutes(8)))
        {
            ConsoleCancelEventHandler handler = (sender, evt) => { evt.Cancel = true; cancellation.Cancel(); };
            Console.CancelKeyPress += handler;
            try
            {
                Require(Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null,
                    "This integration requires native Windows .NET Framework.");
                report["native_windows"] = true;
                report["runtime"] = Environment.Version.ToString();
                report["os"] = Environment.OSVersion.ToString();
                RunAsync(output, report, checks, cancellation.Token).GetAwaiter().GetResult();
                report["passed"] = true;
                report["status"] = "PASS";
                return 0;
            }
            catch (Exception error)
            {
                report["error"] = new { type = error.GetType().FullName, message = error.Message };
                Console.Error.WriteLine("FAIL native audio-model integration: " + error);
                return 1;
            }
            finally
            {
                Console.CancelKeyPress -= handler;
                report["completed_utc"] = DateTime.UtcNow.ToString("O");
                report["elapsed_seconds"] = clock.Elapsed.TotalSeconds;
                File.WriteAllText(Path.Combine(output, "model-evidence3173.json"), Json.Serialize(report), Utf8);
                Console.WriteLine("MODEL_AUDIO3173 " + report["status"] + "; synthetic fixture only; game_confirmed=false");
            }
        }
    }

    private static async Task RunAsync(string output, Dictionary<string, object> report, List<object> checks, CancellationToken token)
    {
        string[] names = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE",
            "PIANINO_LOGS_PROFILE", "PIANINO_OFFLINE_METADATA", "TEMP", "TMP" };
        var environment = names.ToDictionary(name => name, Environment.GetEnvironmentVariable);
        FieldInfo storageField = typeof(WorkspaceStorage).GetField("current", BindingFlags.NonPublic | BindingFlags.Static);
        Require(storageField != null, "Workspace test isolation seam is missing.");
        object previousStorage = storageField.GetValue(null);
        string documentBefore = Json.Serialize(Autoplayer.CaptureDocument());
        long revisionBefore = Autoplayer.CurrentDocumentRevision;
        string privateRoot = Path.Combine(output, "private-runtime");
        try
        {
            string profile = Path.Combine(privateRoot, "profile"), application = Path.Combine(privateRoot, "application"), temporary = Path.Combine(privateRoot, "temporary");
            Directory.CreateDirectory(application); Directory.CreateDirectory(temporary);
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(profile, "settings"));
            Environment.SetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE", Path.Combine(profile, "library"));
            Environment.SetEnvironmentVariable("PIANINO_BROWSER_PROFILE", Path.Combine(profile, "browser"));
            Environment.SetEnvironmentVariable("PIANINO_LOGS_PROFILE", Path.Combine(profile, "logs"));
            Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
            Environment.SetEnvironmentVariable("TEMP", temporary); Environment.SetEnvironmentVariable("TMP", temporary);
            WorkspaceStorage.Initialize(application);

            var fixture = CreateFixture();
            PreparedSongDocument prepared = SongDocumentCodec.Prepare(fixture);
            string wave = Path.Combine(output, "synthetic-piano3173.wav");
            long frames;
            using (var stream = new FileStream(wave, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                frames = PianoPcmRenderer.WriteWave(stream, prepared, .72f, token);
            double durationMs = frames * (1000.0 / PianoPcmRenderer.SampleRate);
            string waveHash = SongRecognitionFiles3170.HashFile(wave);
            report["fixture"] = new { wav = Identity(wave), duration_ms = durationMs, source = "embedded production piano sample bank",
                synthesized_notes = fixture.TimedNotes.Select(n => new { onset_ms = n.StartMs, duration_ms = n.DurationMs, pitch = n.MidiNoteNumber, velocity = n.Velocity }).ToArray(),
                synthetic_sender_to_audio_offset_ms = SyntheticOffsetMs };
            Check(fixture.TimedNotes.Count == 11 && durationMs >= 10000 && durationMs < 11000, "bounded_11_note_offline_fixture", checks);

            var sent = fixture.TimedNotes.Select((note, index) => {
                var key = SongNotationParser.CreateNote(note.Character);
                return new GameAudioSentNote3173 { Sequence = index + 1, CaptureTimeMs = note.StartMs - SyntheticOffsetMs,
                    SongTimeMs = note.StartMs - SyntheticOffsetMs, MidiNote = note.MidiNoteNumber,
                    PhysicalKey = (int)key.NoteToPlay, Shift = key.IsHighNote, Pass = 1 };
            }).ToList();
            var capture = new GameAudioCaptureInfo3173 { Source = "synthetic offline WAV; no device or game",
                ProcessIsolated = false, CapturedDurationMs = durationMs, TotalSentAttacks = sent.Count,
                AnalysisEngine = SongRecognitionEngines3171.BasicPitch, ClippedFraction = ClippedFraction(wave) };
            string recognition = Path.Combine(profile, "recognition");
            var store = new GameAudioDiagnosticStore3173(Path.Combine(profile, "game-audio"));
            var take = new GameAudioTake3173 { Id = Guid.NewGuid().ToString("N"), CreatedUtc = DateTime.UtcNow.ToString("O"),
                AnalysisEngine = SongRecognitionEngines3171.BasicPitch, Capture = capture, SentNotes = sent };
            Directory.CreateDirectory(store.DirectoryFor(take.Id));
            File.Copy(wave, store.AudioPath(take.Id));
            store.CommitCapturedAudio(take);
            int previousPercent = -10;
            GameAudioEvidenceReport3173 normal = await store.AnalyzeAsync(take, recognition, (message, percent) => {
                int value = percent ?? -1;
                if (Math.Abs(value - previousPercent) >= 10)
                {
                    Console.WriteLine("MODEL_AUDIO3173 progress " + (percent.HasValue ? percent.Value.ToString() + "%" : "preparing"));
                    previousPercent = value;
                }
            }, token).ConfigureAwait(false);
            Check(take.State == "completed" && normal.RecognizedNotes > 0 && File.Exists(store.RecognizedMidiPath(take.Id)),
                "production_audio_store_engine_created_nonempty_midi", checks);
            string recognized = Path.Combine(output, "recognized3173.mid");
            File.Copy(store.RecognizedMidiPath(take.Id), recognized);
            string metadataPath = Path.Combine(recognition, "results", take.Id, "recognition.json");
            var metadata = (Dictionary<string, object>)Json.DeserializeObject(File.ReadAllText(metadataPath, Encoding.UTF8));
            var analysis = (Dictionary<string, object>)metadata["analysis"];
            var backend = (Dictionary<string, object>)analysis["backend"];
            Check(string.Equals(Convert.ToString(backend["device"]), "CPU", StringComparison.Ordinal)
                && string.Equals(Convert.ToString(backend["modelSha256"]), ModelSha256, StringComparison.Ordinal),
                "real_pinned_cpu_model_identity", checks);
            report["real_production_model"] = true;

            string worker = Directory.GetDirectories(Path.Combine(recognition, "workers"), "worker-*").Single();
            string manifestPath = Path.Combine(worker, "dependencies.lock.json");
            var manifest = SongRecognitionRuntime3170.ReadManifest(manifestPath);
            var runtime = new SongRecognitionRuntime3170(recognition, worker);
            RecognitionRuntimePaths3170 paths = await runtime.EnsureAsync(false,
                (message, percent) => { throw new InvalidOperationException("Completed model inference unexpectedly requires another runtime install."); }, token).ConfigureAwait(false);
            Check(manifest.packages.Count == 13 && manifest.packages.Sum(p => p.bytes) == 77074828L
                && SongRecognitionFiles3170.HashFile(paths.Model) == ModelSha256,
                "completed_install_reused_without_second_download", checks);
            report["model"] = Identity(paths.Model);
            report["dependency_lock"] = Identity(manifestPath);
            report["python"] = Identity(paths.Python);
            report["recognition"] = new { midi = Identity(recognized), note_count = normal.RecognizedNotes,
                duration_seconds = Convert.ToDouble(analysis["durationSeconds"]), backend = backend };

            List<GameAudioObservedNote3173> observed = GameAudioEvidenceAnalyzer3173.ReadMidi(recognized, token);
            WriteReport(output, "comparison-reference3173.json", normal);
            Check(normal.SynchronizationAvailable && normal.HeardMatches >= 4 && normal.SynchronizationSupportGroups >= 4
                && normal.SynchronizationDistinctPitches >= 3, "real_model_provides_independent_alignment_evidence", checks);
            Check(!normal.GameConfirmed && normal.HeardMatches <= sent.Count
                && normal.ComparedSentNotes + normal.OutsideCaptureNotes == sent.Count,
                "neural_matches_are_bounded_indirect_evidence_not_game_acknowledgements", checks);
            var reloaded = store.LoadLatest();
            Check(reloaded != null && reloaded.Id == take.Id && reloaded.State == "completed"
                && reloaded.AudioSha256 == waveHash && reloaded.Playback != null && reloaded.Playback.AudioEvidence != null
                && !reloaded.Playback.AudioEvidence.GameConfirmed
                && reloaded.Playback.AudioEvidence.HeardMatches == normal.HeardMatches,
                "real_model_result_is_retained_by_the_production_audio_diagnostic_store", checks);

            var changed = sent.Select(Copy).ToList();
            changed[6].MidiNote += 12; // Wrong-octave reference; the WAV and model output are unchanged.
            changed.Add(new GameAudioSentNote3173 { Sequence = 1000, CaptureTimeMs = 5000, SongTimeMs = 5000,
                MidiNote = 118, PhysicalKey = 0, Pass = 1 }); // An intentionally absent out-of-range reference, not a game key.
            var adversarialCapture = new GameAudioCaptureInfo3173 { Source = capture.Source, ProcessIsolated = false,
                CapturedDurationMs = durationMs, TotalSentAttacks = changed.Count, AnalysisEngine = capture.AnalysisEngine,
                ClippedFraction = capture.ClippedFraction };
            GameAudioEvidenceReport3173 adversarial = GameAudioEvidenceAnalyzer3173.Analyze(changed, observed, adversarialCapture, token);
            WriteReport(output, "comparison-adversarial3173.json", adversarial);
            var absent = adversarial.Notes.Single(n => n.Sequence == 1000);
            var wrong = adversarial.Notes.Single(n => n.Sequence == changed[6].Sequence);
            Check(!adversarial.GameConfirmed && absent.Outcome != "heard_match"
                && new[] { "not_detected", "uncertain" }.Contains(absent.Outcome), "absent_fixture_note_is_not_a_game_confirmation", checks);
            Check(wrong.Outcome != "heard_match" || (wrong.ObservedStartMs.HasValue
                && observed.Any(n => n.MidiNote == changed[6].MidiNote && Math.Abs(n.StartMs - wrong.ObservedStartMs.Value) < .001)),
                "wrong_octave_reference_never_uses_keyboard_folding_to_claim_a_match", checks);
            report["comparison"] = new { status = normal.Status, heard_matches = normal.HeardMatches,
                compared = normal.ComparedSentNotes, offset_ms = normal.EstimatedAudioOffsetMs,
                median_model_accuracy_not_claimed = true, neural_perfection_required = false,
                absent_reference_outcome = absent.Outcome, wrong_octave_reference_outcome = wrong.Outcome,
                game_confirmed = false };
            Check(SongRecognitionFiles3170.HashFile(wave) == waveHash
                && Autoplayer.CurrentDocumentRevision == revisionBefore && Json.Serialize(Autoplayer.CaptureDocument()) == documentBefore,
                "synthetic_source_and_studio_document_unchanged", checks);
        }
        finally
        {
            foreach (var pair in environment) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
            storageField.SetValue(null, previousStorage);
            report["environment_restored"] = environment.All(pair => Environment.GetEnvironmentVariable(pair.Key) == pair.Value);
        }
    }

    private static SongDocument CreateFixture()
    {
        int[] pitches = { 48, 60, 64, 67, 72, 55, 61, 69, 57, 66, 76 };
        double[] starts = { 550, 1260, 2130, 2780, 3740, 4510, 5410, 6220, 7140, 7890, 8860 };
        var document = new SongDocument { DurationMs = 10000 };
        for (int i = 0; i < pitches.Length; i++)
        {
            char character;
            Require(PianoKeyboardLayout.TryGetCharacter(pitches[i], out character), "Fixture pitch is outside the piano renderer keyboard.");
            document.TimedNotes.Add(new TimedNoteEvent { StartMs = starts[i], DurationMs = 480 + i % 3 * 55,
                MidiNoteNumber = pitches[i], Character = character, Velocity = 86 + i % 4 * 7 });
        }
        document.Notes = SongDocumentCodec.BuildTimedNotation(document.TimedNotes);
        return document;
    }

    private static GameAudioSentNote3173 Copy(GameAudioSentNote3173 n)
    { return new GameAudioSentNote3173 { Sequence = n.Sequence, CaptureTimeMs = n.CaptureTimeMs, SongTimeMs = n.SongTimeMs,
        MidiNote = n.MidiNote, PhysicalKey = n.PhysicalKey, Shift = n.Shift, Pass = n.Pass }; }

    private static double ClippedFraction(string path)
    {
        byte[] data = File.ReadAllBytes(path); long clipped = 0, samples = (data.Length - 44) / 2;
        for (int i = 44; i + 1 < data.Length; i += 2)
            if (Math.Abs((int)(short)(data[i] | data[i + 1] << 8)) >= 32760) clipped++;
        return samples > 0 ? clipped / (double)samples : 0;
    }

    private static object Identity(string path)
    { return new { file = Path.GetFileName(path), bytes = new FileInfo(path).Length, sha256 = SongRecognitionFiles3170.HashFile(path) }; }
    private static void WriteReport(string output, string name, object report)
    { File.WriteAllText(Path.Combine(output, name), Json.Serialize(report), Utf8); }
    private static void Check(bool condition, string name, List<object> checks)
    { checks.Add(new { name = name, passed = condition }); Console.WriteLine((condition ? "PASS " : "FAIL ") + name); Require(condition, name); }
    private static void Require(bool condition, string message)
    { if (!condition) throw new InvalidOperationException(message); }
}
