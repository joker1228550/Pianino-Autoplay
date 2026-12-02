using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core;

internal static class RecognitionRuntimeMaintenance3176RegressionTests
{
    // The smallest real archive from the pinned wheel; no executable code.
    private const string ArchiveBase64 = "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";
    internal static void Run(Action<bool, string> check)
    {
        var definitions = RecognitionRuntimeMaintenance3176.Definitions();
        check(definitions.Length == 3 && definitions.Any(d => d.Manifest.id.StartsWith("basic-pitch-"))
            && definitions.Any(d => d.Manifest.id.StartsWith("youtube-"))
            && definitions.Single(d => d.Manifest.id.StartsWith("dettato-")).Manifest.packages.Count(p => p.fileTarget != null && p.fileTarget.EndsWith(".safetensors")) == 4,
            "3176 maintenance retains both supported engines, YouTube tools and all four Dettato models");
        check(RecognitionRuntimeMaintenance3176.BuildArchives.Length == 18
            && RecognitionRuntimeMaintenance3176.BuildArchives.Sum(p => p.Bytes) == 803227378L
            && RecognitionRuntimeMaintenance3176.BuildArchives.All(p => p.Path.StartsWith("torch/lib/") && p.Path.EndsWith(".lib")),
            "3176 installed-runtime reduction is pinned to 18 build archives totaling 766 MiB");
        Compact(check); Duplicates(check); PreservedStates(check); LocksAndLinks(check); RetryAndCancel(check);
    }

    private static void Compact(Action<bool, string> check)
    {
        using (var f = new Fixture(true))
        {
            byte[] data = Convert.FromBase64String(ArchiveBase64);
            string archive = f.Put(f.Current, "Lib/site-packages/torch/lib/_C.lib", data);
            f.Put(f.Current, "Lib/site-packages/torch/lib/custom.lib", data);
            f.Put(f.Current, "Lib/site-packages/torch/lib/torch_cpu.dll", data);
            string user = f.Put(f.Paths.Playlist, "keep.mid", Encoding.UTF8.GetBytes("MIDI sentinel"));
            string audio = f.Put(f.Paths.GameAudioRecordings, "take/capture.wav", data);
            string settings = f.Put(f.Paths.Settings, "settings.json", data);
            string resume = f.Put(f.Cache, "11111111111111111111111111111111/inference-checkpoints/chunk-000000.pchk", data);
            var before = f.Snapshot(); var plan = RecognitionRuntimeMaintenance3176.Inspect(f.Paths, new[] { f.Definition }, CancellationToken.None);
            check(plan.Files.Count() == 1 && plan.Files.Single().Path == archive && plan.Files.Single().Bytes == data.Length,
                "3176 scan identifies only the byte-verified installed linker archive");
            check(f.Snapshot().OrderBy(x => x.Key).SequenceEqual(before.OrderBy(x => x.Key)), "3176 maintenance scan never mutates files");
            var result = f.Clean();
            check(result.Files == 1 && result.Bytes == data.Length && result.Errors.Length == 0 && !File.Exists(archive),
                "3176 existing installations reclaim verified build files without reinstalling their runtime");
            check(File.Exists(user) && File.Exists(audio) && File.Exists(settings) && File.Exists(resume)
                && before.Where(x => x.Key != archive).All(x => File.Exists(x.Key) && Hash(x.Key) == x.Value),
                "3176 MIDI, recordings, settings, unfinished chunks, DLLs and unknown libraries remain byte-identical");
            check(f.Clean().Bytes == 0, "3176 installed compaction is idempotent");
        }
        foreach (string mutation in new[] { "hash", "length", "marker", "package" })
            using (var f = new Fixture(true))
            {
                byte[] data = Convert.FromBase64String(ArchiveBase64);
                if (mutation == "hash") data[0] ^= 1;
                if (mutation == "length") data = data.Concat(new byte[] { 0 }).ToArray();
                string path = f.Put(f.Current, "Lib/site-packages/torch/lib/_C.lib", data);
                if (mutation == "marker") File.WriteAllText(Path.Combine(f.Current, "complete.sha256"), new string('b', 64));
                if (mutation == "package") f.Definition.Manifest.packages[0].sha256 = new string('c', 64);
                check(f.Clean().Bytes == 0 && File.Exists(path), "3176 changed " + mutation + " cannot authorize runtime file removal");
            }
    }

    private static void Duplicates(Action<bool, string> check)
    {
        using (var f = new Fixture())
        {
            string old = f.Previous(); var protectedFiles = f.Snapshot(f.Current);
            var plan = RecognitionRuntimeMaintenance3176.Inspect(f.Paths, new[] { f.Definition }, CancellationToken.None);
            check(plan.Groups.Single().Directory == old && plan.Files.Count() == 3,
                "3176 obsolete YouTube components qualify only when every file matches the installed replacement");
            var result = f.Clean();
            check(result.Files == 3 && result.Bytes > 0 && !Directory.Exists(old)
                && protectedFiles.All(x => File.Exists(x.Key) && Hash(x.Key) == x.Value),
                "3176 duplicate old YouTube directory is retired while the active downloader and runtime remain unchanged");
            check(f.Clean().Files == 0, "3176 old-version cleanup is repeatable");
        }
        foreach (string mutation in new[] { "changed", "unknown", "music", "replacement", "marker", "missing-current", "future-name" })
            using (var f = new Fixture())
            {
                string old = f.Previous();
                if (mutation == "changed") f.Put(old, "yt-dlp.exe", new byte[7]);
                if (mutation == "unknown") f.Put(old, "my-data.bin", new byte[7]);
                if (mutation == "music") { f.Put(old, "saved.mid", new byte[7]); f.Put(f.Current, "saved.mid", new byte[7]); }
                if (mutation == "replacement") f.Put(f.Current, "yt-dlp.exe", new byte[7]);
                if (mutation == "marker") File.WriteAllText(Path.Combine(old, "complete.sha256"), new string('c', 64));
                if (mutation == "missing-current") File.Delete(Path.Combine(f.Current, "complete.sha256"));
                if (mutation == "future-name") { string renamed = old + "-custom"; Directory.Move(old, renamed); old = renamed; }
                var before = f.Snapshot(old); var result = f.Clean();
                check(result.Files == 0 && before.All(x => File.Exists(x.Key) && Hash(x.Key) == x.Value),
                    "3176 " + mutation + " preserves the complete older component directory");
            }
        using (var f = new Fixture())
        {
            string path = f.Put(f.Current, "package.download", Encoding.UTF8.GetBytes("owned executable"));
            check(f.Clean().Files == 1 && !File.Exists(path) && File.Exists(Path.Combine(f.Current, "yt-dlp.exe")),
                "3176 only an exact manifest-matching residual download is removed from a committed installation");
        }
    }

    private static void PreservedStates(Action<bool, string> check)
    {
        foreach (var state in new[] { SongRecognitionState3170.Queued, SongRecognitionState3170.Recognizing,
            SongRecognitionState3170.Interrupted, SongRecognitionState3170.Cancelled, SongRecognitionState3170.Failed })
            using (var f = new Fixture())
            {
                string old = f.Previous(); f.Queue(state);
                check(f.Clean().Files == 0 && Directory.Exists(old), "3176 " + state + " retains older runtime versions for unfinished work");
            }
        foreach (string state in new[] { "corrupt", "backup", "orphan" })
            using (var f = new Fixture())
            {
                string old = f.Previous();
                if (state == "corrupt") f.Put(f.Paths.Recognition, "queue.json", Encoding.UTF8.GetBytes("{"));
                if (state == "backup") f.Put(f.Paths.Recognition, "queue.json.bak", new byte[2]);
                if (state == "orphan") f.Put(f.Cache, "11111111111111111111111111111111/inference-checkpoints/chunk-000000.pchk", new byte[2]);
                check(f.Clean().Files == 0 && Directory.Exists(old), "3176 " + state + " state does not infer unfinished analysis is disposable");
            }
    }

    private static void LocksAndLinks(Action<bool, string> check)
    {
        using (var f = new Fixture())
        {
            string old = f.Previous();
            using (ApplicationCacheStorage311.AcquireLease(f.Cache))
                check(f.Clean().InUse == 1 && Directory.Exists(old), "3176 active recognition lease defers maintenance without interrupting analysis");
            using (var held = new FileStream(Path.Combine(f.RootRuntime, "installation.lock"), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
                check(f.Clean().InUse == 1 && Directory.Exists(old), "3176 concurrent component installation blocks cleanup");
            using (var held = new FileStream(Path.Combine(old, "yt-dlp.exe"), FileMode.Open, FileAccess.Read, FileShare.Read))
                check(f.Clean().InUse == 1 && Directory.Exists(old), "3176 an in-use old executable prevents retiring its directory");
        }
        using (var f = new Fixture())
        {
            string old = f.Previous(), outside = Path.Combine(f.Root, "foreign");
            f.Put(outside, "keep.wav", new byte[] { 1, 2, 3 });
            using (OwnedFileSystemLink3170.Create(f.Root, outside, Path.Combine(old, "linked"), true))
                check(f.Clean().Files == 0 && File.ReadAllBytes(Path.Combine(outside, "keep.wav")).SequenceEqual(new byte[] { 1, 2, 3 }),
                    "3176 links make an old directory ineligible and are never followed into user data");
        }
        using (var f = new Fixture(true))
        {
            string outside = f.Put(Path.Combine(f.Root, "foreign"), "keep.lib", Convert.FromBase64String(ArchiveBase64));
            string link = Path.Combine(f.Current, "Lib/site-packages/torch/lib/_C.lib"); Directory.CreateDirectory(Path.GetDirectoryName(link));
            using (OwnedFileSystemLink3170.Create(f.Root, outside, link, false))
                check(f.Clean().Files == 0 && File.Exists(outside), "3176 even a byte-identical linked archive is protected");
        }
    }

    private static void RetryAndCancel(Action<bool, string> check)
    {
        using (var f = new Fixture())
        {
            string old = f.Previous(); int count = 0;
            var partial = f.Clean(file => { if (++count == 2) throw new IOException("injected failure"); });
            check(partial.Files == 1 && partial.Skipped > 0 && File.Exists(Path.Combine(old, "complete.sha256")),
                "3176 partial deletion reports only freed bytes and retains the ownership marker");
            check(f.Clean().Files == 2 && !Directory.Exists(old), "3176 the next pass safely completes a partially cleaned duplicate");
        }
        using (var f = new Fixture(true))
        {
            string file = f.Put(f.Current, "Lib/site-packages/torch/lib/_C.lib", Convert.FromBase64String(ArchiveBase64));
            var result = f.Clean(path => File.WriteAllBytes(path, new byte[1924]));
            check(result.Files == 0 && File.Exists(file), "3176 a file changed after planning is rechecked and preserved at deletion");
        }
        using (var f = new Fixture())
        using (var cancel = new CancellationTokenSource())
        {
            string old = f.Previous();
            var result = RecognitionRuntimeMaintenance3176.CleanCore(f.Paths, new[] { f.Definition }, cancel.Token, path => cancel.Cancel());
            check(result.Cancelled && result.Files == 0 && Directory.Exists(old), "3176 cancellation stops before deleting the next file");
        }
    }

    private static string Hash(string path) { return SongRecognitionFiles3170.HashFile(path); }
    private sealed class Fixture : IDisposable
    {
        internal readonly string Root, Current, RootRuntime, Cache;
        internal readonly WorkspaceStoragePaths Paths;
        internal readonly RecognitionRuntimeMaintenance3176.Definition Definition;
        internal Fixture(bool torch = false)
        {
            Root = Path.Combine(Path.GetTempPath(), "pianino-maintenance3176-" + Guid.NewGuid().ToString("N"));
            Paths = new WorkspaceStoragePaths { Application = Path.Combine(Root, "App"), Settings = Path.Combine(Root, "App", "UserData"),
                Playlist = Path.Combine(Root, "App", "UserData", "playlist") };
            byte[] executable = Encoding.UTF8.GetBytes("owned executable");
            Definition = new RecognitionRuntimeMaintenance3176.Definition { Hash = new string('a', 64),
                Manifest = new RecognitionManifest3170 { schemaVersion = 1,
                    id = torch ? "dettato-cpu-win-x64-2-0-1" : "youtube-win-x64-2026-11-23",
                    packages = new List<RecognitionPackage3170> { torch
                        ? new RecognitionPackage3170 { id = "torch-2.5.1-cpu", archive = "zip", zipTarget = "Lib/site-packages", bytes = 205462169,
                            sha256 = "81531d4d5ca74163dc9574b87396531e546a60cceb6253303c7db6a21e867fdf" }
                        : new RecognitionPackage3170 { id = "yt-dlp-test", archive = "file", fileTarget = "yt-dlp.exe", bytes = executable.Length,
                            sha256 = OriginalMidiArchive.Hash(executable) } } } };
            RootRuntime = Path.Combine(Paths.Recognition, "runtime"); Current = Path.Combine(RootRuntime, Definition.Name);
            Cache = Path.Combine(Paths.CacheProfile, "song-recognition"); Directory.CreateDirectory(Cache);
            Put(Current, "complete.sha256", Encoding.ASCII.GetBytes(Definition.Hash));
            Put(Current, "yt-dlp.exe", executable); Put(Current, "deno/deno.exe", Encoding.ASCII.GetBytes("owned JavaScript runtime"));
        }
        internal string Previous()
        {
            string old = Path.Combine(RootRuntime, "youtube-win-x64-2026-10-01-" + new string('b', 12));
            foreach (string file in Directory.GetFiles(Current, "*", SearchOption.AllDirectories))
                Put(old, file.Substring(Current.Length + 1), File.ReadAllBytes(file));
            File.WriteAllText(Path.Combine(old, "complete.sha256"), new string('b', 64), Encoding.ASCII); return old;
        }
        internal void Queue(SongRecognitionState3170 state)
        {
            var queue = new SongRecognitionQueueData3170 { Version = 1, Jobs = new List<SongRecognitionJob3170> {
                new SongRecognitionJob3170 { Id = new string('1', 32), State = state, Options = new SongRecognitionOptions3170() } } };
            Put(Paths.Recognition, "queue.json", Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(queue)));
        }
        internal string Put(string root, string relative, byte[] bytes)
        { string path = LongPathFileSystem312.FullPath(Path.Combine(root, relative)); Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllBytes(path, bytes); return path; }
        internal Dictionary<string, string> Snapshot(string root = null)
        { return Directory.GetFiles(root ?? Root, "*", SearchOption.AllDirectories).ToDictionary(path => path, Hash); }
        internal StorageCleanupResult Clean(Action<string> beforeDelete = null)
        { return RecognitionRuntimeMaintenance3176.CleanCore(Paths, new[] { Definition }, CancellationToken.None, beforeDelete); }
        public void Dispose() { if (Directory.Exists(Root)) Directory.Delete(Root, true); }
    }
}
