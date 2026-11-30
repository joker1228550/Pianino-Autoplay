using System;
using System.Collections.Generic;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace Tower_Unite_Instrument_Autoplayer.Core
{
    /// <summary>Coordinates disposable disk data without relocating it to another profile on failure.</summary>
    internal static class ApplicationCacheStorage311
    {
        internal const string LeaseFileName = ".pianino-cache.lock";
        private static readonly object gate = new object();
        private static readonly Dictionary<string, int> active = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        private static readonly HashSet<string> cleaning = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        internal static void EnsureDirectory(string directory)
        {
            string path = LongPathFileSystem312.FullPath(directory);
            if (HasReparseAncestor(path)) throw new IOException("Папка кэша содержит символическую ссылку или точку повторной обработки: " + path);
            try { Directory.CreateDirectory(LongPathFileSystem312.ForIo(path)); }
            catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
            { throw new IOException("Кэш рядом с приложением недоступен: " + path + ". Другой каталог автоматически не используется.", error); }
            if (HasReparseAncestor(path)) throw new IOException("Расположение кэша изменилось на ссылку: " + path);
        }

        internal static IDisposable AcquireLease(string directory)
        { return AcquireActiveLease(Normalize(directory), false); }

        // A job may enter Preparing while an unrelated completed cache is being
        // cleaned. Only an occupied cleanup lock is retryable: invalid paths,
        // read-only storage and reparse points must still fail immediately.
        internal static async Task<IDisposable> AcquireLeaseAsync(string directory, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            string path = Normalize(directory);
            while (true)
            {
                token.ThrowIfCancellationRequested();
                var lease = AcquireActiveLease(path, true);
                if (lease != null)
                {
                    try { token.ThrowIfCancellationRequested(); return lease; }
                    catch { lease.Dispose(); throw; }
                }
                await Task.Delay(50, token).ConfigureAwait(false);
            }
        }

        private static IDisposable AcquireActiveLease(string path, bool waitForCleanup)
        {
            lock (gate)
            {
                if (cleaning.Contains(path))
                {
                    if (waitForCleanup) return null;
                    throw new IOException("Кэш сейчас очищается: " + path);
                }
                EnsureDirectory(path);
                string leasePath = Path.Combine(path, LeaseFileName);
                if (HasReparseAncestor(leasePath)) throw new IOException("Файл блокировки кэша является ссылкой: " + leasePath);
                FileAttributes attributes;
                if (TryGetAttributes(leasePath, out attributes) && (attributes & FileAttributes.ReadOnly) != 0)
                    throw new UnauthorizedAccessException("Файл блокировки кэша доступен только для чтения: " + leasePath);
                FileStream stream;
                try { stream = new FileStream(LongPathFileSystem312.ForIo(leasePath), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.ReadWrite); }
                catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
                {
                    if (waitForCleanup && error is IOException && IsSharingViolation(error)) return null;
                    throw new IOException("Кэш рядом с приложением недоступен: " + path + ". Музыка и настройки не перемещены; другой каталог кэша не используется.", error);
                }
                int count; active.TryGetValue(path, out count); active[path] = count + 1;
                return new Lease(path, stream, false);
            }
        }

        internal static bool TryAcquireCleanupLease(string directory, out IDisposable lease, out string reason)
        {
            lease = null; reason = null; string path = Normalize(directory);
            lock (gate)
            {
                int count; active.TryGetValue(path, out count);
                if (count > 0 || cleaning.Contains(path))
                { reason = "Кэш используется текущей операцией: " + path; return false; }
                try
                {
                    if (HasReparseAncestor(path)) { reason = "Ссылка пропущена: " + path; return false; }
                    FileAttributes attributes;
                    if (!TryGetAttributes(path, out attributes))
                    {
                        lease = new Lease(null, null, false); return true;
                    }
                    if ((attributes & FileAttributes.Directory) == 0)
                    { reason = "Вместо папки кэша находится файл: " + path; return false; }
                    string leasePath = Path.Combine(path, LeaseFileName);
                    if (HasReparseAncestor(leasePath)) { reason = "Ссылка пропущена: " + leasePath; return false; }
                    if (TryGetAttributes(leasePath, out attributes) && (attributes & FileAttributes.ReadOnly) != 0)
                    { reason = "Файл блокировки кэша доступен только для чтения: " + leasePath; return false; }
                    var stream = new FileStream(LongPathFileSystem312.ForIo(leasePath), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None);
                    cleaning.Add(path); lease = new Lease(path, stream, true); return true;
                }
                catch (Exception error) when (error is IOException || error is UnauthorizedAccessException)
                {
                    reason = (IsSharingViolation(error) ? "Кэш используется другим процессом: " : "Кэш недоступен для очистки: ") + path + " · " + error.Message;
                    return false;
                }
            }
        }

        internal static bool IsSharingViolation(Exception error)
        { int code = error.HResult & 0xffff; return code == 32 || code == 33; }

        internal static bool HasReparseAncestor(string path)
        {
            string current = LongPathFileSystem312.FullPath(path);
            string root = Path.GetPathRoot(current);
            while (!string.IsNullOrEmpty(current))
            {
                FileAttributes attributes;
                if (TryGetAttributes(current, out attributes) && (attributes & FileAttributes.ReparsePoint) != 0) return true;
                // A UNC share is a root, not a child of the server's device namespace.
                // Inspect the root itself, but never walk above it or turn C:\ into C:.
                if (current.Length <= root.Length) break;
                current = Path.GetDirectoryName(current);
            }
            return false;
        }

        internal static bool TryGetAttributes(string path, out FileAttributes attributes)
        {
            try { attributes = File.GetAttributes(LongPathFileSystem312.ForIo(path)); return true; }
            catch (FileNotFoundException) { attributes = 0; return false; }
            catch (DirectoryNotFoundException) { attributes = 0; return false; }
            // Exists() would hide access and path errors as "missing". An unknown
            // ancestor must never authorize writes or cleanup through that path.
        }

        private static string Normalize(string directory)
        {
            string path = LongPathFileSystem312.FullPath(directory), root = Path.GetPathRoot(path);
            string trimmed = path.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            return trimmed.Length < root.Length ? root : trimmed;
        }

        private sealed class Lease : IDisposable
        {
            private readonly string path;
            private FileStream stream;
            private readonly bool cleanup;
            private int disposed;
            internal Lease(string path, FileStream stream, bool cleanup) { this.path = path; this.stream = stream; this.cleanup = cleanup; }
            public void Dispose()
            {
                if (Interlocked.Exchange(ref disposed, 1) != 0) return;
                lock (gate)
                {
                    stream?.Dispose(); stream = null;
                    if (path == null) return;
                    if (cleanup) cleaning.Remove(path);
                    else
                    {
                        int count; if (!active.TryGetValue(path, out count)) return;
                        if (count <= 1) active.Remove(path); else active[path] = count - 1;
                    }
                }
            }
        }
    }
}
