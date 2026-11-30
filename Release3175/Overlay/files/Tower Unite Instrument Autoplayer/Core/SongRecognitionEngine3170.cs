using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Melanchall.DryWetMidi.Core;
using Melanchall.DryWetMidi.Interaction;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class SongRecognitionWorkerException3170 : Exception
    {
        internal string Code { get; private set; }
        internal SongRecognitionWorkerException3170(string code, string message) : base(message) { Code = code; }
    }
    internal sealed class SongRecognitionEngine3170
    {
        private readonly string root, cacheRoot;
        private const long MaximumAudioBytes = SongRecognitionYouTube3171.MaximumDownloadBytes;
        internal SongRecognitionEngine3170(string root)
        {
            this.root = root;
            cacheRoot = Path.Combine(WorkspaceStorage.Current.CacheProfile, "song-recognition");
        }
        internal void ClearTemporary(string id) { SongRecognitionCache3170.Clear(cacheRoot, id, false); }
        internal Task<bool> ClearTemporaryAsync(string id) { return SongRecognitionCache3170.ClearCurrentWithRetryAsync(cacheRoot, id); }
        internal async Task<SongRecognitionResult3170> RunAsync(SongRecognitionJob3170 job,
            Action<SongRecognitionState3170, string, int?> progress, CancellationToken token)
        {
            if (!SongRecognitionSource3170.IsJobId(job.Id)) throw new InvalidDataException("Некорректная задача распознавания.");
            var options = (job.Options ?? new SongRecognitionOptions3170()).Copy(); options.Validate();
            token.ThrowIfCancellationRequested();
            string directory = Path.Combine(cacheRoot, job.Id), attemptName = "attempt-" + Guid.NewGuid().ToString("N");
            // Best-effort cleanup needs its own exclusive lease, so it precedes
            // the active lease. An unrelated cleanup may already own the cache;
            // wait asynchronously before preparing workers or starting analysis.
            await Task.Run(() => SongRecognitionCache3170.Clear(cacheRoot, job.Id, true), token).ConfigureAwait(false);
            using (await ApplicationCacheStorage311.AcquireLeaseAsync(cacheRoot, token).ConfigureAwait(false))
            {
                string workerDirectory = await Task.Run(() => SongRecognitionWorkerBundle3170.Ensure(Path.Combine(root, "workers")), token).ConfigureAwait(false);
                string worker = Path.Combine(workerDirectory, SongRecognitionEngines3171.WorkerFile(options.AnalysisEngine));
                if (!File.Exists(worker)) throw new FileNotFoundException("Компонент распознавания отсутствует. Переустановите обновление приложения.");
                var runtime = new SongRecognitionRuntime3170(root, workerDirectory);
                var paths = await runtime.EnsureForEngineAsync(options.AnalysisEngine, false,
                    (message, percent) => progress(SongRecognitionState3170.Preparing, message, percent), token).ConfigureAwait(false);
                progress(SongRecognitionState3170.Preparing, "Проверка компонентов распознавания", null);
                try { await ProbeAsync(paths, worker, token).ConfigureAwait(false); }
                catch (SongRecognitionWorkerException3170 failure) when (failure.Code != "vc_runtime_missing")
                { runtime.Invalidate(paths.Directory); throw; }
                bool youtube = SongRecognitionSource3170.IsYouTube(job.SourceUrl);
                if (youtube) paths = await runtime.EnsureForEngineAsync(options.AnalysisEngine, true,
                    (message, percent) => progress(SongRecognitionState3170.Preparing, message, percent), token).ConfigureAwait(false);
                string attempt = Path.Combine(directory, attemptName);
                bool finished = false;
                ApplicationCacheStorage311.EnsureDirectory(attempt);
                try
                {
                    // Unlike per-attempt scratch files, completed inference chunks
                    // survive an interrupted/failed run and are verified by the
                    // worker against the exact decoded audio, options and models.
                    string checkpoints = SongRecognitionFiles3170.SafePath(directory, "inference-checkpoints");
                    ApplicationCacheStorage311.EnsureDirectory(checkpoints);
                    string audio, title = job.Title;
                    SongRecognitionYouTubeInfo3171 youtubeInfo = null;
                    if (youtube)
                    {
                        progress(SongRecognitionState3170.Downloading, "Получение аудио одного ролика YouTube", null);
                        youtubeInfo = await GetYouTubeAudioAsync(job.SourceUrl, job.Title, directory, paths,
                            percent => progress(SongRecognitionState3170.Downloading,
                                percent == 100 ? "Аудио получено. Подготовка распознавания" : "Загрузка аудио YouTube", percent), token).ConfigureAwait(false);
                        audio = youtubeInfo.AudioPath; title = youtubeInfo.Title;
                    }
                    else
                    {
                        progress(SongRecognitionState3170.Preparing, "Подготовка аудиофайла", null);
                        audio = Path.Combine(attempt, "input" + Path.GetExtension(job.SourceUrl).ToLowerInvariant());
                        await CopyAudioAsync(job.SourceUrl, audio, token).ConfigureAwait(false);
                    }
                    string midi = Path.Combine(attempt, "recognized.mid"), studioMidi = Path.Combine(attempt, "studio.mid"),
                        report = Path.Combine(attempt, "analysis.json"), requestPath = Path.Combine(attempt, "request.json");
                    var request = new Dictionary<string, object> {
                        { "schemaVersion", 1 }, { "inputPath", audio }, { "outputMidiPath", midi }, { "resultJsonPath", report },
                        { "ffmpegPath", paths.Ffmpeg }, { "modelPath", paths.Model }, { "startSeconds", options.StartSeconds }, { "endSeconds", options.EndSeconds },
                        { "checkpointDirectory", checkpoints },
                        { "cancelFile", Path.Combine(attempt, "cancel.request") }, { "options", new Dictionary<string, object> {
                            { "threads", 2 }, { "suppressQuietTailOnsets", options.SuppressQuietTailOnsets } } }
                    };
                    if (options.AnalysisEngine == SongRecognitionEngines3171.Dettato) request["outputStudioMidiPath"] = studioMidi;
                    // This optional source duration only informs decode progress. The
                    // worker still measures and enforces the requested fragment itself.
                    if (youtubeInfo != null && youtubeInfo.DurationSeconds.HasValue)
                        request["expectedDurationSeconds"] = youtubeInfo.DurationSeconds.Value;
                    File.WriteAllText(requestPath, new JavaScriptSerializer().Serialize(request), new UTF8Encoding(false));
                    Dictionary<string, object> result = null, error = null;
                    progress(SongRecognitionState3170.Recognizing, "Распознавание нот", null);
                    var process = await SongRecognitionProcess3170.RunAsync(paths.Python, new[] { "-I", worker, "--request", requestPath }, attempt, line =>
                    {
                        Dictionary<string, object> message;
                        try { message = Parse(line); } catch (ArgumentException) { return; } catch (InvalidOperationException) { return; }
                        string type = Text(message, "type", "");
                        if (type == "result") result = message;
                        else if (type == "error") error = message;
                        else if (type == "progress")
                        {
                            double value = Number(message, "progress", -1);
                            progress(SongRecognitionState3170.Recognizing, Text(message, "message", "Распознавание нот"),
                                value >= 0 && value <= 1 ? (int?)(int)Math.Round(value * 100) : null);
                        }
                    }, token, TimeSpan.FromHours(8)).ConfigureAwait(false);
                    token.ThrowIfCancellationRequested();
                    if (process.ExitCode != 0 && process.ExitCode != 3) throw WorkerError(error, process.ErrorText);
                    if (result == null) throw new InvalidDataException("Распознаватель завершился без подтверждения результата.");
                    string status = Text(result, "status", "");
                    if (process.ExitCode == 3 && status == "no_notes")
                    {
                        finished = true;
                        return new SongRecognitionResult3170 { Title = title, NoteCount = 0, MelodicNoteCount = 0,
                            DurationSeconds = Number(result, "durationSeconds", 0), Warnings = Strings(result, "warnings") };
                    }
                    if (process.ExitCode != 0 || status != "completed" || !File.Exists(midi) || new FileInfo(midi).Length < 14 || new FileInfo(midi).Length > 32 * 1024 * 1024)
                        throw new InvalidDataException("Распознаватель не создал полный MIDI-файл.");
                    progress(SongRecognitionState3170.Finalizing, "Проверка MIDI и сохранение результата", null);
                    var validation = await Task.Run(() => ValidateMidi3171(midi, token), token).ConfigureAwait(false);
                    if (validation.NoteCount != Number(result, "noteCount", -1)) throw new InvalidDataException("Число нот в результате не совпало с проверкой MIDI.");
                    if (options.AnalysisEngine == SongRecognitionEngines3171.Dettato && validation.MelodicNoteCount != Number(result, "melodicNoteCount", -1))
                        throw new InvalidDataException("Число мелодических нот не совпало с проверкой MIDI.");
                    byte[] pianoBytes = null;
                    if (options.AnalysisEngine == SongRecognitionEngines3171.Dettato)
                    {
                        object flag;
                        if (!result.TryGetValue("usesPianoProjection", out flag) || !(flag is bool))
                            throw new InvalidDataException("Распознаватель не подтвердил формат партии для Студии.");
                        bool needsProjection = await Task.Run(() => RequiresPianoProjection3171(midi, token), token).ConfigureAwait(false);
                        if ((bool)flag != needsProjection)
                            throw new InvalidDataException("Многопортовый MIDI требует отдельной проверенной партии для Студии.");
                        if (needsProjection)
                        {
                            object count;
                            if (!result.TryGetValue("studioNoteCount", out count) || !(count is int)
                                || !string.Equals(Text(result, "studioMidiPath", ""), studioMidi, StringComparison.OrdinalIgnoreCase))
                                throw new InvalidDataException("Распознаватель не подтвердил отдельную партию для Студии.");
                            validation.PianoNoteCount = await Task.Run(() => ValidatePianoProjection3171(studioMidi, (int)count,
                                validation.MelodicNoteCount.Value, token), token).ConfigureAwait(false);
                            validation.UsesPianoProjection = true;
                            pianoBytes = await Task.Run(() => File.ReadAllBytes(studioMidi), token).ConfigureAwait(false);
                        }
                    }
                    string destination = Path.Combine(root, "results", job.Id, "transcription.mid");
                    byte[] midiBytes = await Task.Run(() => File.ReadAllBytes(midi), token).ConfigureAwait(false);
                    result["midiPath"] = destination; result["resultJsonPath"] = null;
                    if (options.AnalysisEngine == SongRecognitionEngines3171.Dettato)
                        result["studioMidiPath"] = validation.UsesPianoProjection ? Path.Combine(root, "results", job.Id, "studio.mid") : null;
                    var metadata = new Dictionary<string, object> { { "source", job.SourceUrl }, { "title", title }, { "analysis", result },
                        { "startSeconds", options.StartSeconds }, { "endSeconds", options.EndSeconds },
                        { "analysisEngine", options.AnalysisEngine }, { "melodicNoteCount", validation.MelodicNoteCount },
                        { "usesPianoProjection", validation.UsesPianoProjection }, { "studioNoteCount", validation.PianoNoteCount },
                        { "studioMidiSha256", pianoBytes == null ? null : OriginalMidiArchive.Hash(pianoBytes) },
                        { "suppressQuietTailOnsets", options.SuppressQuietTailOnsets }, { "midiSha256", OriginalMidiArchive.Hash(midiBytes) } };
                    if (youtubeInfo != null)
                    {
                        metadata["sourceVideoId"] = youtubeInfo.VideoId;
                        metadata["sourceDurationSeconds"] = youtubeInfo.DurationSeconds;
                    }
                    // Commit the MIDI and its metadata together. A failed/cancelled staging
                    // write never replaces a previous complete result with half a pair.
                    SongRecognitionResultStore3170.Publish(Path.Combine(root, "results"), job.Id, midiBytes,
                        new UTF8Encoding(false).GetBytes(new JavaScriptSerializer().Serialize(metadata)), token, pianoBytes);
                    token.ThrowIfCancellationRequested(); finished = true;
                    return new SongRecognitionResult3170 { MidiPath = destination, Title = title, NoteCount = validation.NoteCount,
                        MelodicNoteCount = validation.MelodicNoteCount, UsesPianoProjection = validation.UsesPianoProjection,
                        PianoNoteCount = validation.PianoNoteCount, DurationSeconds = validation.DurationSeconds, Warnings = Strings(result, "warnings") };
                }
                finally
                {
                    await SongRecognitionCache3170.ClearAttemptWithRetryAsync(directory, attemptName).ConfigureAwait(false);
                    if (finished) SongRecognitionFiles3170.TryDeleteOwnedDirectory(cacheRoot, job.Id);
                }
            }
        }
        internal static SongRecognitionResult3170 ValidateMidi3171(string midi, CancellationToken token)
        {
            var information = MidiImporter.ListTracks(midi, token);
            var tracks = information.Where(track => track.NoteCount > 0 || track.IsPercussion).Select(track => track.Index).ToList();
            if (tracks.Count == 0) throw new InvalidDataException("В созданном MIDI нет нот.");
            // Keep the original multitrack MIDI, including GM percussion. Piano
            // adaptation is a separate explicit Studio/preview operation.
            var prepared = MidiImporter.ConvertMidiFile(midi, tracks, 1.0, 0, -1, 0, token, includePercussion: true);
            return new SongRecognitionResult3170 { NoteCount = prepared.NativeNoteCount,
                MelodicNoteCount = information.Sum(track => track.NoteCount), DurationSeconds = prepared.DurationMs / 1000.0 };
        }
        internal static bool RequiresPianoProjection3171(string midi, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            var source = MidiFile.Read(midi);
            token.ThrowIfCancellationRequested();
            return source.GetTrackChunks().SelectMany(track => track.Events).OfType<PortPrefixEvent>().Any(port => (int)port.Port != 0);
        }
        internal static int ValidatePianoProjection3171(string path, int expectedCount, int melodicCount, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (expectedCount <= 0 || expectedCount > melodicCount || !File.Exists(path)
                || new FileInfo(path).Length < 14 || new FileInfo(path).Length > 32 * 1024 * 1024
                || ApplicationCacheStorage311.HasReparseAncestor(path))
                throw new InvalidDataException("Отдельная партия для Студии отсутствует или повреждена.");
            var file = MidiFile.Read(path);
            foreach (var item in file.GetTrackChunks().SelectMany(track => track.Events))
            {
                token.ThrowIfCancellationRequested();
                var channel = item as ChannelEvent;
                var program = item as ProgramChangeEvent;
                var port = item as PortPrefixEvent;
                if ((channel != null && (int)channel.Channel != 0) || (program != null && (int)program.ProgramNumber != 0)
                    || (port != null && (int)port.Port != 0))
                    throw new InvalidDataException("Партия для Студии должна содержать единый канал пианино без MIDI-портов.");
            }
            var verified = ValidateMidi3171(path, token);
            if (verified.NoteCount != expectedCount || verified.MelodicNoteCount != expectedCount)
                throw new InvalidDataException("Число нот отдельной партии для Студии не совпало с проверкой MIDI.");
            return verified.NoteCount;
        }
        private async Task ProbeAsync(RecognitionRuntimePaths3170 paths, string worker, CancellationToken token)
        {
            Dictionary<string, object> error = null, result = null;
            var probe = await SongRecognitionProcess3170.RunAsync(paths.Python, new[] { "-I", worker, "--probe", "--model", paths.Model, "--ffmpeg", paths.Ffmpeg },
                paths.Directory, line =>
                {
                    try
                    {
                        var item = Parse(line); if (Text(item, "type", "") == "error") error = item;
                        if (Text(item, "type", "") == "result") result = item;
                    }
                    catch (ArgumentException) { } catch (InvalidOperationException) { }
                }, token, TimeSpan.FromMinutes(2)).ConfigureAwait(false);
            if (probe.ExitCode != 0 || result == null || Text(result, "status", "") != "ready") throw WorkerError(error, probe.ErrorText);
        }
        private static SongRecognitionWorkerException3170 WorkerError(Dictionary<string, object> error, string stderr)
        {
            string code = Text(error, "code", "worker_failed"), message = Text(error, "message", "Компонент распознавания не запустился. Проверьте установку компонентов и повторите задачу.");
            if (code == "vc_runtime_missing") message = "Для распознавания нужен компонент Microsoft Visual C++ x64. Нажмите «Установить компонент Windows», затем повторите задачу.";
            return new SongRecognitionWorkerException3170(code, SongRecognitionSource3170.Limit(message, 1600));
        }
        private async Task<SongRecognitionYouTubeInfo3171> GetYouTubeAudioAsync(string source, string fallbackTitle, string directory,
            RecognitionRuntimePaths3170 paths, Action<int?> progress, CancellationToken token)
        {
            string receipt = Path.Combine(directory, "audio.complete.json");
            if (File.Exists(receipt) && new FileInfo(receipt).Length < 8192)
            {
                try
                {
                    var cached = Parse(File.ReadAllText(receipt, Encoding.UTF8));
                    string path = SongRecognitionFiles3170.SafePath(directory, Text(cached, "file", ""));
                    if (Text(cached, "source", "") == source && File.Exists(path) && new FileInfo(path).Length > 0 && new FileInfo(path).Length <= MaximumAudioBytes
                        && SongRecognitionFiles3170.HashFile(path) == Text(cached, "sha256", ""))
                    {
                        var cachedInfo = SongRecognitionYouTube3171.ReadInfoFile(directory, source, fallbackTitle);
                        token.ThrowIfCancellationRequested(); cachedInfo.AudioPath = path; progress(100); return cachedInfo;
                    }
                }
                catch (ArgumentException) { } catch (IOException) { } catch (InvalidOperationException) { }
                catch (SongRecognitionWorkerException3170) { }
            }
            // Only this job's failed download is discarded. Never let yt-dlp accept
            // an old, unverified file as a successful new download.
            foreach (string stale in Directory.GetFiles(directory, "source.*"))
            {
                if ((File.GetAttributes(stale) & FileAttributes.ReparsePoint) != 0) throw new IOException("Файл загрузки является ссылкой.");
                File.Delete(stale);
            }
            if (File.Exists(receipt)) File.Delete(receipt);
            var args = new[] { "--ignore-config", "--no-playlist", "--progress", "--newline", "--no-colors", "--progress-delta", "0.5",
                "--progress-template", SongRecognitionYouTube3171.ProgressTemplate, "--no-warnings", "--socket-timeout", "20", "--retries", "1", "--fragment-retries", "1",
                "--force-overwrites",
                "--max-filesize", "512M", "--match-filter", "!is_live & duration <= 10800", "--write-info-json", "--js-runtimes", "deno:" + paths.Deno,
                "--ffmpeg-location", paths.Ffmpeg, "-f", "bestaudio/best", "-o", Path.Combine(directory, "source.%(ext)s"), "--", source };
            bool reported = false; int? lastPercent = null;
            var download = await SongRecognitionProcess3170.RunAsync(paths.YouTube, args, directory, line =>
            {
                int? percent;
                if (!SongRecognitionYouTube3171.TryReadProgress(line, out percent) || (reported && percent == lastPercent)) return;
                reported = true; lastPercent = percent; progress(percent);
            }, token, TimeSpan.FromMinutes(20)).ConfigureAwait(false);
            if (download.ExitCode != 0)
            {
                string error = download.ErrorText ?? "";
                if (error.IndexOf("403", StringComparison.OrdinalIgnoreCase) >= 0 || error.IndexOf("sign in", StringComparison.OrdinalIgnoreCase) >= 0 || error.IndexOf("private", StringComparison.OrdinalIgnoreCase) >= 0)
                    throw new SongRecognitionWorkerException3170("youtube_access_denied", "YouTube не предоставил аудио этого ролика. Можно выбрать MP3, WAV или M4A кнопкой «Аудиофайл…».");
                throw new SongRecognitionWorkerException3170("youtube_download_failed", "Не удалось получить аудио YouTube. Проверьте подключение или выберите запись кнопкой «Аудиофайл…».");
            }
            var files = Directory.GetFiles(directory, "source.*").Where(SongRecognitionSource3170.IsAudioFile).ToArray();
            if (files.Length != 1 || new FileInfo(files[0]).Length <= 0 || new FileInfo(files[0]).Length > MaximumAudioBytes)
                throw new InvalidDataException("Аудио не получено: ролик может быть трансляцией, слишком длинным или недоступным. Выберите локальный файл.");
            string audio = files[0];
            var info = SongRecognitionYouTube3171.ReadInfoFile(directory, source, fallbackTitle);
            token.ThrowIfCancellationRequested();
            PlaylistWorkspace.AtomicWrite(receipt, new UTF8Encoding(false).GetBytes(new JavaScriptSerializer().Serialize(new Dictionary<string, object> {
                { "source", source }, { "file", Path.GetFileName(audio) }, { "sha256", SongRecognitionFiles3170.HashFile(audio) } })), token: token);
            token.ThrowIfCancellationRequested(); info.AudioPath = audio; progress(100); return info;
        }
        private static async Task CopyAudioAsync(string input, string destination, CancellationToken token)
        {
            using (var source = new FileStream(input, FileMode.Open, FileAccess.Read, FileShare.Read, 65536, true))
            {
                if (source.Length == 0 || source.Length > MaximumAudioBytes) throw new InvalidDataException("Аудиофайл пуст или превышает 512 МБ.");
                using (var output = new FileStream(destination, FileMode.CreateNew, FileAccess.Write, FileShare.None, 65536, true))
                    await source.CopyToAsync(output, 65536, token).ConfigureAwait(false);
            }
        }
        internal async Task InstallPrerequisiteAsync(CancellationToken token = default(CancellationToken))
        {
            token.ThrowIfCancellationRequested();
            if (Environment.OSVersion.Platform != PlatformID.Win32NT) throw new PlatformNotSupportedException("Компонент устанавливается в Windows.");
            string workerDirectory = await Task.Run(() => SongRecognitionWorkerBundle3170.Ensure(Path.Combine(root, "workers"))).ConfigureAwait(false);
            var manifest = Parse(File.ReadAllText(Path.Combine(workerDirectory, "dependencies.lock.json"), Encoding.UTF8));
            object entries; if (!manifest.TryGetValue("prerequisites", out entries)) throw new InvalidDataException("Список компонентов Windows отсутствует.");
            var serializer = new JavaScriptSerializer();
            var items = serializer.Deserialize<List<RecognitionPackage3170>>(serializer.Serialize(entries));
            var package = items.Single(item => item.id == "microsoft-vc-redist-x64");
            if (!OriginalMidiArchive.IsValidHash(package.sha256) || package.bytes < 1 || package.maxBytes > 100L * 1024 * 1024
                || !package.url.StartsWith("https://download.visualstudio.microsoft.com/", StringComparison.Ordinal)) throw new InvalidDataException("Некорректный компонент Windows.");
            string directory = Path.Combine(root, "prerequisites"); ApplicationCacheStorage311.EnsureDirectory(directory);
            string path = Path.Combine(directory, "VC_redist.x64.exe");
            if (!File.Exists(path) || SongRecognitionFiles3170.HashFile(path) != package.sha256)
            {
                string pending = path + "." + Guid.NewGuid().ToString("N") + ".partial";
                try
                {
                    await SongRecognitionRuntime3170.DownloadAsync(package, pending, null, token).ConfigureAwait(false);
                    if (File.Exists(path)) File.Replace(pending, path, null); else File.Move(pending, path);
                }
                finally { if (File.Exists(pending)) File.Delete(pending); }
            }
            token.ThrowIfCancellationRequested();
            // This runs only after the user's dedicated install button. Windows owns the UAC prompt.
            using (var process = Process.Start(new ProcessStartInfo(path, "/install /passive /norestart") { UseShellExecute = true, Verb = "runas", WorkingDirectory = directory }))
            {
                if (process == null) throw new IOException("Не удалось запустить установку компонента Windows.");
                var exited = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
                process.EnableRaisingEvents = true; process.Exited += (sender, args) => exited.TrySetResult(true);
                if (process.HasExited) exited.TrySetResult(true);
                using (token.Register(() => exited.TrySetCanceled())) await exited.Task.ConfigureAwait(false);
                token.ThrowIfCancellationRequested();
                if (process.ExitCode != 0 && process.ExitCode != 3010) throw new InvalidOperationException("Установка компонента Windows не завершена. Код: " + process.ExitCode + ".");
            }
        }
        private static Dictionary<string, object> Parse(string json)
        { return new JavaScriptSerializer { MaxJsonLength = 4 * 1024 * 1024, RecursionLimit = 32 }.Deserialize<Dictionary<string, object>>(json); }
        private static string Text(Dictionary<string, object> data, string key, string fallback)
        { object value; return data != null && data.TryGetValue(key, out value) && value is string ? (string)value : fallback; }
        private static double Number(Dictionary<string, object> data, string key, double fallback)
        {
            object value; if (data == null || !data.TryGetValue(key, out value) || value == null) return fallback;
            try { double number = Convert.ToDouble(value, CultureInfo.InvariantCulture); return SongDocumentCodec.Finite(number) ? number : fallback; }
            catch (FormatException) { return fallback; } catch (InvalidCastException) { return fallback; } catch (OverflowException) { return fallback; }
        }
        private static string[] Strings(Dictionary<string, object> data, string key)
        {
            object value; if (data == null || !data.TryGetValue(key, out value)) return new string[0];
            var items = value as System.Collections.IEnumerable;
            return items == null ? new string[0] : items.Cast<object>().OfType<string>().Take(20).Select(item => SongRecognitionSource3170.Limit(item, 1000)).ToArray();
        }
    }

    internal sealed class SongRecognitionYouTubeInfo3171
    {
        internal string AudioPath, VideoId, Title;
        internal double? DurationSeconds;
    }

    internal static class SongRecognitionYouTube3171
    {
        internal const long MaximumDownloadBytes = 512L * 1024 * 1024;
        private const int MaximumMetadataCharacters = 4 * 1024 * 1024;
        internal const string ProgressPrefix = "PIANINO_YOUTUBE_PROGRESS|";
        // Explicit yt-dlp output contract, never a parse of its human log text.
        internal const string ProgressTemplate = "download:" + ProgressPrefix
            + "%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s";

        internal static bool TryReadProgress(string line, out int? percent)
        {
            percent = null;
            if (string.IsNullOrEmpty(line) || line.Length > 256 || !line.StartsWith(ProgressPrefix, StringComparison.Ordinal)) return false;
            var values = line.Substring(ProgressPrefix.Length).Split('|');
            if (values.Length != 4 || (values[0] != "downloading" && values[0] != "finished")) return false;
            long downloaded;
            if (!long.TryParse(values[1], NumberStyles.None, CultureInfo.InvariantCulture, out downloaded)
                || downloaded < 0 || downloaded > MaximumDownloadBytes) return false;
            double? total, estimate;
            if (!TryReadLength(values[2], out total) || !TryReadLength(values[3], out estimate)) return false;
            if (total.HasValue && downloaded > total.Value) return false;
            double? denominator = total ?? estimate;
            // Even a reported "finished" is not proof that a usable file was
            // downloaded. Only the caller verifies bytes and video metadata.
            if (values[0] == "finished" && downloaded > 0) percent = 99;
            else if (denominator.HasValue)
                percent = (int)Math.Max(0, Math.Min(99, Math.Floor(100.0 * downloaded / denominator.Value)));
            return true;
        }

        private static bool TryReadLength(string text, out double? length)
        {
            length = null;
            if (text == "NA" || text == "None" || text == "null" || text.Length == 0) return true;
            double value;
            if (!double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out value)
                || !SongDocumentCodec.Finite(value) || value < 0 || value > MaximumDownloadBytes) return false;
            if (value > 0) length = value;
            return true;
        }

        internal static SongRecognitionYouTubeInfo3171 ReadInfoFile(string directory, string source, string fallbackTitle)
        {
            string path = SongRecognitionFiles3170.SafePath(directory, "source.info.json");
            if (!File.Exists(path) || new FileInfo(path).Length <= 0 || new FileInfo(path).Length > MaximumMetadataCharacters
                || (File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0)
                throw MetadataFailure(false);
            return ParseMetadata(source, File.ReadAllText(path, Encoding.UTF8), fallbackTitle);
        }

        internal static SongRecognitionYouTubeInfo3171 ParseMetadata(string source, string json, string fallbackTitle)
        {
            string canonical = SongRecognitionSource3170.Normalize(source);
            if (!SongRecognitionSource3170.IsYouTube(canonical)) throw new ArgumentException("Нужна ссылка на один ролик YouTube.");
            if (string.IsNullOrEmpty(json) || json.Length > MaximumMetadataCharacters) throw MetadataFailure(false);
            Dictionary<string, object> data;
            try { data = new JavaScriptSerializer { MaxJsonLength = MaximumMetadataCharacters, RecursionLimit = 32 }.Deserialize<Dictionary<string, object>>(json); }
            catch (ArgumentException) { throw MetadataFailure(false); }
            catch (InvalidOperationException) { throw MetadataFailure(false); }
            catch (OverflowException) { throw MetadataFailure(false); }
            if (data == null) throw MetadataFailure(false);
            object value;
            string id = data.TryGetValue("id", out value) ? value as string : null;
            if (string.IsNullOrEmpty(id)) throw MetadataFailure(false);
            if (canonical != "https://www.youtube.com/watch?v=" + id) throw MetadataFailure(true);
            if (data.TryGetValue("webpage_url", out value) && value != null)
            {
                string address = value as string;
                if (string.IsNullOrWhiteSpace(address)) throw MetadataFailure(false);
                string normalized;
                try { normalized = SongRecognitionSource3170.Normalize(address); }
                catch (ArgumentException) { throw MetadataFailure(true); }
                if (normalized != canonical) throw MetadataFailure(true);
            }
            string title = data.TryGetValue("title", out value) ? value as string : null;
            if (string.IsNullOrWhiteSpace(title)) title = fallbackTitle;
            title = new string((title ?? "Песня с YouTube").Where(c => !char.IsControl(c)).ToArray()).Trim();
            if (title.Length == 0) title = "Песня с YouTube";
            var result = new SongRecognitionYouTubeInfo3171 { VideoId = id, Title = SongRecognitionSource3170.Limit(title, 512) };
            if (data.TryGetValue("duration", out value) && (value is int || value is long || value is decimal || value is double || value is float))
            {
                double duration;
                try { duration = Convert.ToDouble(value, CultureInfo.InvariantCulture); }
                catch (OverflowException) { duration = double.NaN; }
                if (SongDocumentCodec.Finite(duration) && duration > 0 && duration <= 10800) result.DurationSeconds = duration;
            }
            return result;
        }

        private static SongRecognitionWorkerException3170 MetadataFailure(bool mismatch)
        {
            return new SongRecognitionWorkerException3170(mismatch ? "youtube_metadata_mismatch" : "youtube_metadata_invalid",
                mismatch ? "Полученное аудио относится к другому ролику YouTube. Повторите задачу с нужной ссылкой."
                    : "YouTube не вернул полные сведения о ролике. Повторите задачу или выберите локальный аудиофайл.");
        }
    }

    internal static class SongRecognitionResultStore3170
    {
        internal static void Publish(string root, string id, byte[] midi, byte[] metadata, CancellationToken token, byte[] pianoMidi = null)
        {
            if (!SongRecognitionSource3170.IsJobId(id) || midi == null || metadata == null)
                throw new ArgumentException("Некорректный результат распознавания.");
            token.ThrowIfCancellationRequested();
            string pendingName = id + "-pending-" + Guid.NewGuid().ToString("N");
            string previousName = id + "-previous-" + Guid.NewGuid().ToString("N");
            string target = SongRecognitionFiles3170.SafePath(root, id);
            string pending = SongRecognitionFiles3170.SafePath(root, pendingName);
            string previous = SongRecognitionFiles3170.SafePath(root, previousName);
            bool movedPrevious = false, published = false;
            try
            {
                ApplicationCacheStorage311.EnsureDirectory(pending);
                PlaylistWorkspace.AtomicWrite(Path.Combine(pending, "transcription.mid"), midi, token: token);
                if (pianoMidi != null) PlaylistWorkspace.AtomicWrite(Path.Combine(pending, "studio.mid"), pianoMidi, token: token);
                PlaylistWorkspace.AtomicWrite(Path.Combine(pending, "recognition.json"), metadata, token: token);
                token.ThrowIfCancellationRequested();
                if (Directory.Exists(target)) { Directory.Move(target, previous); movedPrevious = true; }
                Directory.Move(pending, target); published = true;
            }
            catch (Exception failure)
            {
                if (movedPrevious && !Directory.Exists(target))
                {
                    try { Directory.Move(previous, target); }
                    catch (Exception recovery) when (recovery is IOException || recovery is UnauthorizedAccessException)
                    { throw new IOException("Не удалось восстановить предыдущий результат. Его резервная копия сохранена в папке распознавания.", new AggregateException(failure, recovery)); }
                }
                throw;
            }
            finally
            {
                SongRecognitionFiles3170.TryDeleteOwnedDirectory(root, pendingName);
                if (published && movedPrevious) SongRecognitionFiles3170.TryDeleteOwnedDirectory(root, previousName);
            }
        }
    }

    internal static class SongRecognitionCache3170
    {
        internal static Task<bool> ClearCurrentWithRetryAsync(string root, string id)
        {
            if (!SongRecognitionSource3170.IsJobId(id)) return Task.FromResult(false);
            return ClearOwnedWithRetryAsync(root, id, () => Clear(root, id, false));
        }
        internal static Task<bool> ClearAttemptWithRetryAsync(string root, string name)
        {
            // The engine holds the recognition cache lease. An interrupted run
            // removes only its own scratch attempt, preserving completed chunks.
            if (name == null || !name.StartsWith("attempt-", StringComparison.Ordinal)
                || !SongRecognitionSource3170.IsJobId(name.Substring(8))) return Task.FromResult(false);
            return ClearOwnedWithRetryAsync(root, name, () => SongRecognitionFiles3170.TryDeleteOwnedDirectory(root, name));
        }
        private static async Task<bool> ClearOwnedWithRetryAsync(string root, string name, Action clear)
        {
            var timer = Stopwatch.StartNew();
            try
            {
                string directory = SongRecognitionFiles3170.SafePath(root, name);
                // One-shot PCM deletion can fail just after a model process exits,
                // leaving temporary audio indefinitely. Retry this job only,
                // retaining every lease/link guard.
                // Eight attempts wait at most 3.55 seconds in total; a five-second
                // elapsed budget also bounds retries when filesystem calls are slow.
                int delay = 50;
                for (int attempt = 0; attempt < 8; attempt++)
                {
                    if (attempt > 0 && timer.ElapsedMilliseconds >= 5000) break;
                    await Task.Run(clear).ConfigureAwait(false);
                    if (!Directory.Exists(LongPathFileSystem312.ForIo(directory))) return true;
                    if (attempt == 7 || timer.ElapsedMilliseconds >= 5000) break;
                    int remaining = (int)Math.Max(0, 5000 - timer.ElapsedMilliseconds);
                    await Task.Delay(Math.Min(delay, remaining)).ConfigureAwait(false);
                    delay = Math.Min(delay * 2, 1000);
                }
            }
            catch (IOException error) { Trace.TraceWarning("Recognition temporary cleanup: " + error.Message); return false; }
            catch (UnauthorizedAccessException error) { Trace.TraceWarning("Recognition temporary cleanup: " + error.Message); return false; }
            Trace.TraceWarning("Recognition temporary cleanup remains incomplete for owned directory " + name + ".");
            return false;
        }
        internal static void Clear(string root, string id, bool otherJobs)
        {
            if (!SongRecognitionSource3170.IsJobId(id) || !Directory.Exists(root)) return;
            try
            {
                IDisposable lease; string reason;
                if (!ApplicationCacheStorage311.TryAcquireCleanupLease(root, out lease, out reason)) return;
                using (lease)
                {
                foreach (string directory in Directory.EnumerateDirectories(root))
                {
                    string name = Path.GetFileName(directory);
                    if (!SongRecognitionSource3170.IsJobId(name) || (otherJobs ? name == id : name != id)) continue;
                    // A different failed/interrupted job may contain hours of
                    // completed inference. Only explicit cleanup of that job may
                    // discard its checkpoints; starting another job must not.
                    if (otherJobs && Directory.Exists(LongPathFileSystem312.ForIo(Path.Combine(directory, "inference-checkpoints")))) continue;
                    SongRecognitionFiles3170.TryDeleteOwnedDirectory(root, name);
                }
                }
            }
            catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }
}
