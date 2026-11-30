using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    // Original MIDI bytes are separate from the editable event stream. Keeping
    // them by content identity also survives moving/renaming the imported file.
    internal static class OriginalMidiArchive
    {
        internal static string DirectoryPath
        {
            get
            {
                string selected = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
                if (string.IsNullOrWhiteSpace(selected)) selected = Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT");
                return string.IsNullOrWhiteSpace(selected) ? WorkspaceStorage.Current.Originals
                    : Path.Combine(Path.GetFullPath(selected), "workspace", "original-midi");
            }
        }

        internal static string Hash(byte[] bytes)
        {
            using (var sha = SHA256.Create())
            {
                var result = new StringBuilder(64);
                foreach (byte value in sha.ComputeHash(bytes)) result.Append(value.ToString("x2"));
                return result.ToString();
            }
        }

        internal static bool IsValidHash(string hash)
        {
            if (hash == null || hash.Length != 64) return false;
            foreach (char value in hash) if (!((value >= '0' && value <= '9') || (value >= 'a' && value <= 'f'))) return false;
            return true;
        }

        internal static void Store(byte[] bytes, string hash, CancellationToken token)
        {
            if (bytes == null || !IsValidHash(hash) || Hash(bytes) != hash) throw new InvalidDataException("Исходный MIDI не прошёл проверку целостности.");
            token.ThrowIfCancellationRequested();
            Directory.CreateDirectory(DirectoryPath);
            string target = Path.Combine(DirectoryPath, hash + ".mid");
            if (File.Exists(target) && Hash(File.ReadAllBytes(target)) == hash) return;
            string temporary = target + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                File.WriteAllBytes(temporary, bytes); token.ThrowIfCancellationRequested();
                if (File.Exists(target)) File.Replace(temporary, target, null);
                else
                {
                    try { File.Move(temporary, target); }
                    catch (IOException) { if (!File.Exists(target) || Hash(File.ReadAllBytes(target)) != hash) throw; }
                }
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }

        internal static void Export(string hash, string destination, CancellationToken token)
        {
            if (!IsValidHash(hash)) throw new InvalidDataException("Для этой композиции исходный файл MIDI не сохранён.");
            token.ThrowIfCancellationRequested();
            string source = Path.Combine(DirectoryPath, hash + ".mid");
            byte[] bytes = File.ReadAllBytes(source);
            if (Hash(bytes) != hash) throw new InvalidDataException("Сохранённый исходный MIDI повреждён. Импортируйте оригинал заново.");
            string target = Path.GetFullPath(destination), temporary = target + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                File.WriteAllBytes(temporary, bytes); token.ThrowIfCancellationRequested();
                if (File.Exists(target)) File.Replace(temporary, target, null); else File.Move(temporary, target);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }
    }
}
