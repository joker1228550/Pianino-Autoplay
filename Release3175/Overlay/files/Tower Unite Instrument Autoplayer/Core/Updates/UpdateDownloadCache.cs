using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;

namespace Tower_Unite_Instrument_Autoplayer.Core.Updates
{
    /// <summary>Shared by the app and independent updater; no app-only storage or UI dependency.</summary>
    public static class UpdateDownloadCache
    {
        public const string LeaseFileName = ".pianino-cache.lock";

        public static string ProfileScope(string applicationDirectory, string settingsDirectory, string playlistDirectory)
        {
            string application = Path.GetFullPath(applicationDirectory).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            string prefix = application + Path.DirectorySeparatorChar;
            bool windows = Path.DirectorySeparatorChar == '\\';
            var comparison = windows ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
            Func<string, string> canonical = value => {
                if (string.IsNullOrWhiteSpace(value)) return "unset";
                string path = Path.GetFullPath(value).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
                // A portable install carries both its profile and Cache when the whole
                // directory moves. Bind internal profiles to that relative layout;
                // external overrides retain their complete absolute identity.
                string identity = string.Equals(path, application, comparison) ? "app:." :
                    path.StartsWith(prefix, comparison) ? "app:" + path.Substring(prefix.Length)
                        .Replace(Path.DirectorySeparatorChar, '/').Replace(Path.AltDirectorySeparatorChar, '/') :
                    "absolute:" + path;
                return windows ? identity.ToUpperInvariant() : identity;
            };
            string settings = canonical(settingsDirectory), playlist = canonical(playlistDirectory);
            // Length framing avoids ambiguity even for unusual directory names.
            string scope = "pianino-cache-scope-1\n" + settings.Length.ToString(System.Globalization.CultureInfo.InvariantCulture) + ":" + settings +
                playlist.Length.ToString(System.Globalization.CultureInfo.InvariantCulture) + ":" + playlist;
            using (var sha = SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(Encoding.UTF8.GetBytes(scope)))
                    .Replace("-", "").ToLowerInvariant().Substring(0, 32);
        }

        public static string ForProfile(string applicationDirectory, string settingsDirectory, string playlistDirectory)
        {
            return Path.Combine(Path.GetFullPath(applicationDirectory), "Cache", "profiles",
                ProfileScope(applicationDirectory, settingsDirectory, playlistDirectory), "updates");
        }

        /// <summary>Startup exports selected profile paths; the helper inherits those same values.</summary>
        public static string ForCurrentProcess(string applicationDirectory, string workDirectory = null)
        {
            string work = Path.GetFullPath(workDirectory ?? UpdateLauncher.WorkDirectory);
            string playlist = Environment.GetEnvironmentVariable("PIANINO_PLAYLIST_PROFILE");
            if (string.IsNullOrWhiteSpace(playlist))
            {
                string common = Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT");
                playlist = string.IsNullOrWhiteSpace(common)
                    ? Path.Combine(Path.GetFullPath(applicationDirectory), "UserData", "playlist")
                    : Path.Combine(Path.GetFullPath(common), "playlist");
            }
            return ForProfile(applicationDirectory, Path.GetDirectoryName(work), Path.GetFullPath(playlist));
        }

        public static bool Contains(string directory, string path)
        {
            if (string.IsNullOrWhiteSpace(directory) || string.IsNullOrWhiteSpace(path)) return false;
            string root = Path.GetFullPath(directory).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar)
                + Path.DirectorySeparatorChar;
            return Path.GetFullPath(path).StartsWith(root,
                Path.DirectorySeparatorChar == '\\' ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal);
        }

        public static bool IsOwnedFileName(string name)
        {
            string extension = Path.GetExtension(name); Guid value;
            return (string.Equals(extension, ".zip", StringComparison.OrdinalIgnoreCase) ||
                    string.Equals(extension, ".partial", StringComparison.OrdinalIgnoreCase)) &&
                Guid.TryParseExact(Path.GetFileNameWithoutExtension(name), "N", out value);
        }

        /// <summary>Compatible with ApplicationCacheStorage311's exclusive cleanup lock.</summary>
        public static IDisposable AcquireLease(string directory)
        {
            string root = Path.GetFullPath(directory);
            try
            {
                UpdatePackageService.AssertNoReparseAncestors(root);
                Directory.CreateDirectory(root);
                string path = Path.Combine(root, LeaseFileName);
                UpdatePackageService.AssertNoReparseAncestors(path);
                return new FileStream(path, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.ReadWrite);
            }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            {
                throw new IOException("Кэш обновлений рядом с приложением недоступен: " + root +
                    ". Другой каталог автоматически не используется.", error);
            }
        }

        public static IDisposable AcquirePackageLease(string directory, string package)
        { return Contains(directory, package) ? AcquireLease(directory) : null; }
    }
}
