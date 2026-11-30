using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Older installed updaters accept executable resources, but deliberately reject
    // arbitrary .py/.json sidecars. Keep the worker inside the signed application.
    internal static class SongRecognitionWorkerBundle3170
    {
        private const string Prefix = "Pianino.Recognition.";
        internal static string Ensure(string root)
        {
            var assembly = typeof(SongRecognitionWorkerBundle3170).Assembly;
            var files = new SortedDictionary<string, byte[]>(StringComparer.Ordinal);
            foreach (string resource in assembly.GetManifestResourceNames().Where(name => name.StartsWith(Prefix, StringComparison.Ordinal)))
            {
                string name = resource.Substring(Prefix.Length);
                if (name.StartsWith("LICENSES.", StringComparison.Ordinal)) name = "LICENSES/" + name.Substring("LICENSES.".Length);
                using (var stream = assembly.GetManifestResourceStream(resource))
                using (var buffer = new MemoryStream())
                {
                    stream.CopyTo(buffer); if (buffer.Length > 2 * 1024 * 1024) throw new InvalidDataException("Слишком большой ресурс распознавания.");
                    files.Add(name, buffer.ToArray());
                }
            }
            if (!new[] { "worker.py", "basic_pitch_core.py", "midi_writer.py", "dependencies.lock.json", "youtube-tools.lock.json",
                "dettato_worker.py", "advanced-runtime.lock.json" }.All(files.ContainsKey))
                throw new InvalidDataException("В приложении отсутствуют встроенные компоненты распознавания.");
            string identity = OriginalMidiArchive.Hash(Encoding.UTF8.GetBytes(string.Join("\n", files.Select(item => item.Key + ":" + OriginalMidiArchive.Hash(item.Value)))));
            string directory = SongRecognitionFiles3170.SafePath(root, "worker-" + identity.Substring(0, 16));
            ApplicationCacheStorage311.EnsureDirectory(directory);
            foreach (var file in files)
            {
                string path = SongRecognitionFiles3170.SafePath(directory, file.Key);
                PublishVerifiedFile3173(path, file.Value);
            }
            return directory;
        }

        // Recognition and game-audio diagnostics prepare this immutable bundle on
        // background workers. Serialize the complete check/publish/verify operation
        // for one file across processes. A failed hash read must not make several
        // publishers race through Replace (or a shared .bak) on Windows.
        internal static void PublishVerifiedFile3173(string path, byte[] bytes,
            Action<string, byte[]> publish = null)
        {
            if (bytes == null) throw new ArgumentNullException(nameof(bytes));
            path = LongPathFileSystem312.FullPath(path);
            string expected = OriginalMidiArchive.Hash(bytes);
            using (AcquirePublicationLease3173(path))
            {
                if (Matches3173(path, bytes.Length, expected)) return;
                try
                {
                    if (publish == null) WriteAtomic3173(path, bytes); else publish(path, bytes);
                }
                catch (IOException)
                {
                    // An older process may not use this lease. Its completed
                    // publication is acceptable only if its exact bytes match.
                    if (!Matches3173(path, bytes.Length, expected)) throw;
                    return;
                }
                if (!Matches3173(path, bytes.Length, expected))
                    throw new InvalidDataException("Встроенный компонент распознавания не прошёл проверку после записи.");
            }
        }

        private static FileStream AcquirePublicationLease3173(string path)
        {
            ApplicationCacheStorage311.EnsureDirectory(Path.GetDirectoryName(path));
            string lease = path + ".publish.lock";
            var wait = Stopwatch.StartNew();
            while (true)
            {
                if (ApplicationCacheStorage311.HasReparseAncestor(path)
                    || ApplicationCacheStorage311.HasReparseAncestor(lease))
                    throw new IOException("Расположение встроенного компонента содержит ссылку.");
                try
                {
                    // Never delete a released lock file: another process may
                    // already hold its handle. Windows sharing applies across
                    // processes; no global/UI lock or stale ownership marker.
                    return new FileStream(LongPathFileSystem312.ForIo(lease), FileMode.OpenOrCreate,
                        FileAccess.ReadWrite, FileShare.None);
                }
                catch (IOException error)
                {
                    if (!ApplicationCacheStorage311.IsSharingViolation(error) || wait.ElapsedMilliseconds >= 10000) throw;
                }
                Thread.Sleep(15);
            }
        }

        private static void WriteAtomic3173(string path, byte[] bytes)
        {
            string destination = LongPathFileSystem312.ForIo(path);
            string temporary = destination + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                using (var output = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                { output.Write(bytes, 0, bytes.Length); output.Flush(true); }
                if (File.Exists(destination)) File.Replace(temporary, destination, null, true);
                else File.Move(temporary, destination);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }

        private static bool Matches3173(string path, int length, string expected)
        {
            try
            {
                // Length and hash describe one opened file, even if an older
                // process atomically replaces its name. The reader itself must
                // not deny that rename or a running publisher's final check.
                using (var input = new FileStream(LongPathFileSystem312.ForIo(path), FileMode.Open,
                    FileAccess.Read, FileShare.Read | FileShare.Delete))
                using (var hash = SHA256.Create())
                    return input.Length == length
                        && BitConverter.ToString(hash.ComputeHash(input)).Replace("-", "").ToLowerInvariant() == expected;
            }
            catch (IOException) { return false; }
            catch (UnauthorizedAccessException) { return false; }
        }
    }
}
