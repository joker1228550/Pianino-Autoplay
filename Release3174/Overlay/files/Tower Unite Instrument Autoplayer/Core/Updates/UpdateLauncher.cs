using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

namespace Tower_Unite_Instrument_Autoplayer.Core.Updates
{
    public static class UpdateLauncher
    {
        public static string WorkDirectory
        {
            get
            {
                string profile = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
                if (string.IsNullOrWhiteSpace(profile)) profile = Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT");
                if (string.IsNullOrWhiteSpace(profile)) profile = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "UserData");
                return Path.Combine(Path.GetFullPath(profile), "updates");
            }
        }

        /// <summary>A reserved, manifest-protected cache subtree holds extraction beside the executable.</summary>
        public static string StagingRoot(string applicationDirectory, string workDirectory = null)
        {
            string target = Path.GetFullPath(applicationDirectory).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
            string stage = Path.Combine(target, "Cache", "UpdateStaging");
            UpdatePackageService.AssertNoReparseAncestors(stage);
            return stage;
        }

        private static bool Within(string root, string path)
        { return string.Equals(root, path, StringComparison.OrdinalIgnoreCase) || path.StartsWith(root + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase); }

        /// <summary>The owner calls this only after its busy/playback checks, then closes normally.</summary>
        public static Process Start(string applicationDirectory, StagedUpdate prepared, bool rollback)
        {
            string target = Path.GetFullPath(applicationDirectory);
            if (!rollback && prepared == null) throw new InvalidOperationException("Обновление ещё не подготовлено.");
            if (rollback && !UpdatePackageService.CanRollback(target)) throw new InvalidOperationException("Нет сохранённого обновления для отката.");
            string source = Path.Combine(target, "Pianino.Updater.exe");
            if (!File.Exists(source) || AssemblyName.GetAssemblyName(source).Name != "Pianino.Updater")
                throw new FileNotFoundException("Модуль обновления отсутствует. Распакуйте полный пакет приложения.", source);
            string temporary = Path.Combine(WorkDirectory, "helpers", Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(temporary);
            string helper = Path.Combine(temporary, "Pianino.Updater.exe");
            File.Copy(source, helper, false);
            if (File.Exists(source + ".config")) File.Copy(source + ".config", helper + ".config", false);
            var owner = Process.GetCurrentProcess();
            var job = new UpdateJob { SchemaVersion = 1, Mode = rollback ? "rollback" : "install", TargetDirectory = target,
                StagingDirectory = prepared?.Directory, ParentProcessId = owner.Id, ParentStartTimeUtcTicks = owner.StartTime.ToUniversalTime().Ticks,
                VerifiedPackagePath = prepared?.VerifiedPackagePath, SignedFeed = prepared?.SignedFeed,
                TrustedPublicKeyXml = prepared?.TrustedPublicKeyXml, StateDirectory = WorkDirectory, ExpectedVersion = prepared?.Manifest?.Version };
            string jobPath = Path.Combine(temporary, "job.json"); UpdatePackageService.WriteJsonAtomic(jobPath, job);
            var start = new ProcessStartInfo(helper, "--job " + QuoteArgument(jobPath))
            { WorkingDirectory = temporary, UseShellExecute = false };
            // The copied helper's BaseDirectory is its job folder, not the app.
            start.EnvironmentVariables["PIANINO_SETTINGS_PROFILE"] = Path.GetDirectoryName(WorkDirectory);
            var process = Process.Start(start);
            if (process == null) throw new IOException("Не удалось запустить отдельный модуль обновления.");
            return process;
        }

        public static bool WaitForParent(UpdateJob job, int timeoutMilliseconds, CancellationToken token)
        {
            if (job == null || job.SchemaVersion != 1 || (job.Mode != "install" && job.Mode != "rollback") ||
                job.ParentProcessId <= 0 || job.ParentStartTimeUtcTicks <= 0 || timeoutMilliseconds < 0 || timeoutMilliseconds > 120000)
                throw new InvalidDataException("Неверное задание обновления.");
            Process parent;
            try { parent = Process.GetProcessById(job.ParentProcessId); }
            catch (ArgumentException) { return true; }
            using (parent)
            {
                try
                {
                    if (parent.StartTime.ToUniversalTime().Ticks != job.ParentStartTimeUtcTicks) return true;
                    var timer = Stopwatch.StartNew();
                    while (true)
                    {
                        token.ThrowIfCancellationRequested();
                        if (parent.HasExited) return true;
                        long remaining = timeoutMilliseconds - timer.ElapsedMilliseconds;
                        if (remaining <= 0) return false;
                        if (parent.WaitForExit((int)Math.Min(100, remaining))) return true;
                    }
                }
                catch (InvalidOperationException) { return true; }
            }
        }

        public static string QuoteArgument(string argument)
        {
            if (argument == null) throw new ArgumentNullException(nameof(argument));
            var result = new System.Text.StringBuilder("\""); int slashes = 0;
            foreach (char value in argument)
            {
                if (value == '\\') { slashes++; continue; }
                if (value == '"') { result.Append('\\', slashes * 2 + 1); result.Append('"'); }
                else { result.Append('\\', slashes); result.Append(value); }
                slashes = 0;
            }
            result.Append('\\', slashes * 2); result.Append('"'); return result.ToString();
        }
    }
}
