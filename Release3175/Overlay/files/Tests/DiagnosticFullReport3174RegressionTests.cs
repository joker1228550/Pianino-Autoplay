using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class DiagnosticFullReport3174RegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string root = Path.Combine(Path.GetTempPath(), "pianino-full-report3174-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            string app = Path.Combine(root, "App"), data = Path.Combine(app, "UserData");
            var paths = new WorkspaceStoragePaths { Application = app, CommonProfile = data, Settings = data,
                Playlist = Path.Combine(data, "playlist"), Logs = Path.Combine(data, "logs") };
            Directory.CreateDirectory(paths.Logs);
            string largeLog = new string('x', 300 * 1024) + "\nПоследняя строка без сокращения";
            for (int i = 0; i < 20; i++)
                Write(Path.Combine(paths.Logs, "diagnostic-20261101-120000-000Z-" + Guid.NewGuid().ToString("N") + ".json"), i == 0 ? largeLog : "{\"index\":" + i + "}");
            Write(Path.Combine(paths.Logs, "personal-key.pem"), "PRIVATE TEST MARKER");
            Write(Path.Combine(paths.CommonProfile, "settings.json"), "PRIVATE TEST MARKER");
            Write(Path.Combine(paths.CacheProfile, "WebView2", "Cookies"), "PRIVATE TEST MARKER");
            Write(Path.Combine(paths.Recognition, "runtime", "model.bin"), "PRIVATE TEST MARKER");
            string job = Guid.NewGuid().ToString("N");
            Write(Path.Combine(paths.Recognition, "queue.json"), "{\"fixture\":\"persisted queue\"}");
            Write(Path.Combine(paths.Recognition, "results", job, "recognition.json"), "{\"status\":\"ready\"}");
            Write(Path.Combine(paths.Recognition, "results", job, "transcription.mid"), "MThd synthetic result");
            Write(Path.Combine(paths.CacheProfile, "song-recognition", job, "attempt-fixture", "analysis.json"), "{\"stage\":\"recognizing\"}");
            Write(Path.Combine(paths.CacheProfile, "song-recognition", job, "source.webm"), "PRIVATE TEST MARKER");
            Write(Path.Combine(paths.Updates, "helpers", job, "update-result.log"), "Synthetic successful update");
            Write(Path.Combine(paths.Updates, "helpers", job, "job.json"), "PRIVATE TEST MARKER");
            var store = new GameAudioDiagnosticStore3173(paths.GameAudioRecordings);
            string id = Guid.NewGuid().ToString("N");
            var take = new GameAudioTake3173 { Id = id, State = "completed", CreatedUtc = DateTime.UtcNow.ToString("O"),
                Capture = new GameAudioCaptureInfo3173 { CapturedDurationMs = 1000, ProcessIsolated = true },
                Playback = new PlaybackRunReport { AudioEvidence = new GameAudioEvidenceReport3173 { Status = "completed", RecognizedNotes = 1 } } };
            Directory.CreateDirectory(store.DirectoryFor(id));
            byte[] audio = Wav(); File.WriteAllBytes(store.AudioPath(id), audio); store.CommitCapturedAudio(take);
            File.WriteAllBytes(store.RecognizedMidiPath(id), new byte[] { 77, 84, 104, 100, 0, 0, 0, 6 });
            byte[] originalTake = File.ReadAllBytes(Path.Combine(store.DirectoryFor(id), "take.json"));
            var input = new DiagnosticReportInput3174 { Description = "Синтетическая проверка полного отчёта",
                CurrentReportJson = "{\"captured\":true}", CurrentSongJson = "{\"Notes\":\"aA\"}",
                LastPlaybackJson = "{\"Status\":\"stopped\"}", UiTraceJson = "{\"Recording\":true,\"Samples\":[1,2]}",
                SessionJson = "{\"PlaybackActive\":true}", QueueJson = "[{\"state\":\"live\"}]" };
            var result = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
            check(result.Complete && result.Path.StartsWith(Path.Combine(paths.Diagnostics, "reports") + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase),
                "3174 one full report is published under application data with a complete status");
            using (var archive = ZipFile.OpenRead(result.Path))
            {
                check(archive.Entries.Count(x => x.FullName.StartsWith("logs/", StringComparison.Ordinal)) == 20,
                    "3174 full report includes all retained logs instead of the old sixteen-file preview limit");
                check(archive.Entries.Any(x => x.FullName.StartsWith("logs/", StringComparison.Ordinal) && Read(x) == largeLog),
                    "3174 a large retained log is exported byte-for-byte without tail truncation");
                string prefix = "recordings/" + id + "/";
                check(Bytes(archive.GetEntry(prefix + "capture.wav")).SequenceEqual(audio)
                    && Bytes(archive.GetEntry(prefix + "take.json")).SequenceEqual(originalTake)
                    && archive.GetEntry(prefix + "heard.mid") != null,
                    "3174 the same archive contains the exact WAV, sender trace and completed recognized MIDI");
                check(archive.GetEntry("recognition/queue.json") != null && archive.GetEntry("recognition/queue-live.json") != null
                    && archive.GetEntry("recognition/results/" + job + "/transcription.mid") != null
                    && archive.GetEntry("recognition/results/" + job + "/recognition.json") != null
                    && archive.GetEntry("recognition/progress/" + job + "/attempt-fixture/analysis.json") != null,
                    "3174 persisted and live queue state, result MIDI, analysis and unfinished progress are discoverable automatically");
                check(Read(archive.GetEntry("updates/" + job + "/update-result.log")) == "Synthetic successful update"
                    && archive.GetEntry("updates/" + job + "/job.json") == null,
                    "3174 updater logs join the same report without exporting the signed handoff job or health token");
                check(Read(archive.GetEntry("current-report.json")) == input.CurrentReportJson
                    && Read(archive.GetEntry("current-song.json")) == input.CurrentSongJson
                    && Read(archive.GetEntry("last-playback.json")) == input.LastPlaybackJson
                    && Read(archive.GetEntry("ui-trace.json")) == input.UiTraceJson
                    && Read(archive.GetEntry("session.json")) == input.SessionJson,
                    "3174 export retains the committed studio/report snapshot while playback is active");
                check(archive.Entries.All(x => !x.FullName.StartsWith("/", StringComparison.Ordinal) && !x.FullName.Contains("..")
                    && !Read(x).Contains("PRIVATE TEST MARKER")),
                    "3174 report allowlists exclude model weights, source video, browser cookies, settings and keys");
                var manifest = new JavaScriptSerializer().Deserialize<Manifest>(Read(archive.GetEntry("package.json")));
                check(manifest.Complete && manifest.Files.All(x => { var bytes = Bytes(archive.GetEntry(x.Name)); return bytes.LongLength == x.Bytes && Sha(bytes) == x.Sha256; }),
                    "3174 the report manifest independently verifies every snapshot entry's length and SHA256");
            }
            check(File.ReadAllBytes(store.AudioPath(id)).SequenceEqual(audio)
                && File.ReadAllBytes(Path.Combine(store.DirectoryFor(id), "take.json")).SequenceEqual(originalTake),
                "3174 report collection never mutates the recording, analysis state or sender trace");

            string[] logFiles = Directory.GetFiles(paths.Logs, "diagnostic-*.json").OrderBy(x => x, StringComparer.Ordinal).ToArray();
            string duplicateName = Path.GetFileName(logFiles[0]), differentName = Path.GetFileName(logFiles[1]);
            string renamedName = "diagnostic-20261101-120000-000Z-" + Guid.NewGuid().ToString("N") + ".json";
            string legacyLogs = Path.Combine(app, "logs"); Directory.CreateDirectory(legacyLogs);
            File.Copy(logFiles[0], Path.Combine(legacyLogs, duplicateName));
            Write(Path.Combine(legacyLogs, differentName), "different retained bytes");
            File.Copy(logFiles[0], Path.Combine(legacyLogs, renamedName));
            var deduplicated = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
            using (var archive = ZipFile.OpenRead(deduplicated.Path))
            {
                var manifest = new JavaScriptSerializer().Deserialize<Manifest>(Read(archive.GetEntry("package.json")));
                check(deduplicated.Complete && deduplicated.DuplicateLogCount == 1
                    && archive.GetEntry("logs/" + duplicateName) != null && archive.GetEntry("logs/legacy/" + duplicateName) == null
                    && manifest.DuplicateLogs.Length == 1 && manifest.DuplicateLogs[0].Name == "logs/legacy/" + duplicateName
                    && manifest.DuplicateLogs[0].IncludedAs == "logs/" + duplicateName,
                    "3175 a byte-identical migrated log is exported once with explicit source-to-included provenance");
                check(Read(archive.GetEntry("logs/legacy/" + differentName)) == "different retained bytes"
                    && archive.GetEntry("logs/" + differentName) != null && archive.GetEntry("logs/legacy/" + renamedName) != null
                    && archive.Entries.Count(x => x.FullName.StartsWith("logs/", StringComparison.Ordinal)) == 22,
                    "3175 matching log basenames with different content and matching content with different names are both preserved");
                check(manifest.Files.All(x => { var bytes = Bytes(archive.GetEntry(x.Name)); return bytes.LongLength == x.Bytes && Sha(bytes) == x.Sha256; })
                    && File.ReadAllBytes(Path.Combine(legacyLogs, duplicateName)).SequenceEqual(File.ReadAllBytes(logFiles[0])),
                    "3175 deduplication keeps the exact manifest inventory and never deletes the legacy source log");
            }

            string historicalId = Guid.NewGuid().ToString("N");
            var historical = new GameAudioTake3173 { Id = historicalId, State = "interrupted", CreatedUtc = DateTime.UtcNow.AddDays(-1).ToString("O"),
                Capture = new GameAudioCaptureInfo3173 { CapturedDurationMs = 1000, ProcessIsolated = true }, Playback = new PlaybackRunReport() };
            Directory.CreateDirectory(store.DirectoryFor(historicalId)); File.WriteAllBytes(store.AudioPath(historicalId), audio); store.CommitCapturedAudio(historical);
            File.WriteAllBytes(store.RecognizedMidiPath(historicalId), new byte[] { 77, 84, 104, 100, 1 });
            foreach (string state in new[] { "interrupted", "failed", "analyzing" })
            {
                historical.State = state; historical.Error = "Synthetic retained analysis state"; store.Save(historical);
                byte[] savedTake = File.ReadAllBytes(Path.Combine(store.DirectoryFor(historicalId), "take.json"));
                var history = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
                using (var archive = ZipFile.OpenRead(history.Path))
                {
                    var manifest = new JavaScriptSerializer().Deserialize<Manifest>(Read(archive.GetEntry("package.json")));
                    check(history.Complete && history.UnavailableCount == 0 && history.AnalysisWarningCount == 1 && manifest.Complete
                        && manifest.Issues.Length == 0 && manifest.AnalysisWarnings.Length == 1 && manifest.AnalysisWarnings[0].State == state
                        && archive.GetEntry("recordings/" + historicalId + "/capture.wav") != null
                        && archive.GetEntry("recordings/" + historicalId + "/previous-heard.mid") != null
                        && archive.GetEntry("recordings/" + historicalId + "/heard.mid") == null
                        && archive.GetEntry("recordings/" + id + "/heard.mid") != null,
                        "3175 " + state + " analysis remains a separate warning while every available file and the current completed result are exported");
                    check(File.ReadAllBytes(Path.Combine(store.DirectoryFor(historicalId), "take.json")).SequenceEqual(savedTake)
                        && Read(archive.GetEntry("README.txt")).Contains("Состояние анализа записей"),
                        "3175 reporting " + state + " analysis changes no saved state and keeps the warning visible in the human-readable report");
                }
            }

            take.State = "analyzing"; take.Playback.AudioEvidence = null; store.Save(take);
            input.ActiveRecordingId = id;
            var active = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
            using (var archive = ZipFile.OpenRead(active.Path))
                check(!active.Complete && archive.GetEntry("recordings/" + id + "/capture.wav") == null
                    && archive.GetEntry("recordings/" + id + "/previous-heard.mid") != null
                    && archive.GetEntry("recordings/" + id + "/heard.mid") == null
                    && Read(archive.GetEntry("package.json")).Contains("in-progress"),
                    "3174 active capture is explicit, never exports an unfinished WAV, and labels stale MIDI as a previous attempt");
            check(store.Load(id).State == "analyzing" && File.ReadAllBytes(store.AudioPath(id)).SequenceEqual(audio),
                "3174 collecting diagnostics cannot cancel or restart a running analysis");

            input.ActiveRecordingId = null;
            byte[] changed = audio.ToArray(); changed[changed.Length - 1] ^= 1; File.WriteAllBytes(store.AudioPath(id), changed);
            var mismatch = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
            using (var archive = ZipFile.OpenRead(mismatch.Path))
                check(!mismatch.Complete && archive.GetEntry("recordings/" + id + "/capture.wav") == null
                    && archive.GetEntry("recordings/" + id + "/unverified-capture.wav") != null
                    && Read(archive.GetEntry("package.json")).Contains("SHA256"),
                    "3174 a changed WAV is retained for investigation but cannot masquerade as the trace's bound recording");

            File.WriteAllBytes(store.AudioPath(id), audio);
            using (var lease = new FileStream(store.AudioPath(id), FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            {
                var locked = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
                using (var archive = ZipFile.OpenRead(locked.Path))
                    check(!locked.Complete && archive.GetEntry("recordings/" + id + "/capture.wav") == null
                        && Read(archive.GetEntry("package.json")).Contains("unavailable"),
                        "3174 a locked recording produces a clear unavailable entry, never a partial or corrupt WAV");
            }
            int before = Directory.GetFiles(Path.Combine(paths.Diagnostics, "reports"), "*.zip").Length;
            using (var cancellation = new CancellationTokenSource())
            {
                cancellation.Cancel(); bool stopped = false;
                try { DiagnosticFullReport3174.Save(paths, input, cancellation.Token); } catch (OperationCanceledException) { stopped = true; }
                check(stopped && Directory.GetFiles(Path.Combine(paths.Diagnostics, "reports"), "*.zip").Length == before,
                    "3174 cancellation publishes no incomplete report and leaves earlier archives untouched");
            }
            check(Directory.GetFiles(Path.Combine(paths.Diagnostics, "reports"), "*.tmp").Length == 0
                && (!Directory.Exists(paths.TemporaryCache) || Directory.GetDirectories(paths.TemporaryCache, "diagnostic-report-*").Length == 0),
                "3174 successful, unavailable and cancelled reports leave no staging files behind");

            string broken = Guid.NewGuid().ToString("N");
            Write(Path.Combine(paths.GameAudioRecordings, broken, "take.json"), "{broken");
            var corrupt = DiagnosticFullReport3174.Save(paths, input, CancellationToken.None);
            using (var archive = ZipFile.OpenRead(corrupt.Path))
                check(!corrupt.Complete && Read(archive.GetEntry("recordings/" + broken + "/take.json")) == "{broken"
                    && Read(archive.GetEntry("package.json")).Contains(broken),
                    "3174 malformed take metadata remains available as evidence with an explicit issue");
        }
        finally { Directory.Delete(root, true); }
    }

    public sealed class Manifest
    {
        public bool Complete { get; set; }
        public DiagnosticReportEntry3174[] Files { get; set; }
        public DiagnosticReportIssue3174[] Issues { get; set; }
        public DiagnosticReportIssue3174[] AnalysisWarnings { get; set; }
        public DiagnosticReportDuplicate3175[] DuplicateLogs { get; set; }
    }
    private static void Write(string path, string text) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path, text, new UTF8Encoding(false)); }
    private static byte[] Bytes(ZipArchiveEntry entry) { using (var source = entry.Open()) using (var target = new MemoryStream()) { source.CopyTo(target); return target.ToArray(); } }
    private static string Read(ZipArchiveEntry entry) { return Encoding.UTF8.GetString(Bytes(entry)); }
    private static string Sha(byte[] bytes) { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant(); }
    private static byte[] Wav()
    {
        using (var memory = new MemoryStream()) using (var writer = new BinaryWriter(memory))
        {
            writer.Write(Encoding.ASCII.GetBytes("RIFF")); writer.Write(36 + 88); writer.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            writer.Write(16); writer.Write((short)1); writer.Write((short)1); writer.Write(44100); writer.Write(88200);
            writer.Write((short)2); writer.Write((short)16); writer.Write(Encoding.ASCII.GetBytes("data")); writer.Write(88); writer.Write(new byte[88]);
            return memory.ToArray();
        }
    }
}
