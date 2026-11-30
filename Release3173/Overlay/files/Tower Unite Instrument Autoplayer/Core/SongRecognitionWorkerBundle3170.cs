using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;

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

        // The recognition queue and an independent game-audio diagnostic can
        // prepare the same content-addressed worker simultaneously. A competing
        // atomic publisher may win between Exists and Move/Replace. Tolerate only
        // the fully written embedded bytes, never an arbitrary existing file.
        // This also works across processes without a process-local lock.
        internal static void PublishVerifiedFile3173(string path, byte[] bytes,
            Action<string, byte[]> publish = null)
        {
            if (bytes == null) throw new ArgumentNullException(nameof(bytes));
            string expected = OriginalMidiArchive.Hash(bytes);
            if (Matches3173(path, bytes.Length, expected)) return;
            try
            {
                if (publish == null) PlaylistWorkspace.AtomicWrite(path, bytes); else publish(path, bytes);
            }
            catch (IOException)
            {
                if (!Matches3173(path, bytes.Length, expected)) throw;
            }
        }

        private static bool Matches3173(string path, int length, string expected)
        {
            try
            {
                return File.Exists(path) && new FileInfo(path).Length == length
                    && SongRecognitionFiles3170.HashFile(path) == expected;
            }
            catch (IOException) { return false; }
            catch (UnauthorizedAccessException) { return false; }
        }
    }
}
