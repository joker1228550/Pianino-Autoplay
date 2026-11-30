using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;

namespace Tower_Unite_Instrument_Autoplayer.Core.Updates
{
    public static class UpdateStartup
    {
        public const string HealthTokenVariable = "PIANINO_UPDATE_HEALTH_TOKEN";
        public const string HealthDirectoryVariable = "PIANINO_UPDATE_HEALTH_DIRECTORY";
        private sealed class LegacyHandoff
        { internal string Application, Directory, Token, Version; }
        private static LegacyHandoff legacyHandoff;

        /// <summary>Read-only capture of the original signed updater's state before local-profile migration.</summary>
        public static void CaptureLegacyHealthHandoff(string applicationDirectory)
        {
            legacyHandoff = null;
            string token = Environment.GetEnvironmentVariable(HealthTokenVariable), directory = Environment.GetEnvironmentVariable(HealthDirectoryVariable);
            Guid parsed;
            if (string.IsNullOrWhiteSpace(directory) || !Guid.TryParseExact(token, "N", out parsed)) return;
            try
            {
                string app = Path.GetFullPath(applicationDirectory), work = Path.GetFullPath(directory);
                string selected = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
                if (string.IsNullOrWhiteSpace(selected)) selected = File.Exists(Path.Combine(app, "portable.mode"))
                    ? Path.Combine(app, "UserData") : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "PianinoAutoplay");
                if (!string.Equals(work, Path.GetFullPath(Path.Combine(selected, "updates")), StringComparison.OrdinalIgnoreCase)) return;
                UpdatePackageService.AssertNoReparseAncestors(work);
                string version = AssemblyName.GetAssemblyName(Path.Combine(app, UpdatePackageService.EntryPoint)).Version.ToString();
                var state = new AutomaticUpdateStore(work).Read();
                if (state.HealthToken != token || UpdatePackageService.ParseVersion(state.HealthVersion) != UpdatePackageService.ParseVersion(version)) return;
                var channel = AutomaticUpdateSettings.Load(app, work);
                if (!channel.HasTrustedChannel) return;
                string helpers = Path.Combine(work, "helpers");
                if (!System.IO.Directory.Exists(helpers)) return;
                string[] jobs = System.IO.Directory.EnumerateDirectories(helpers).Take(1025).ToArray();
                if (jobs.Length > 1024) return;
                foreach (string candidate in jobs)
                {
                    Guid jobId; if (!Guid.TryParseExact(Path.GetFileName(candidate), "N", out jobId)) continue;
                    string jobPath = Path.Combine(candidate, "job.json");
                    if (!File.Exists(jobPath)) continue;
                    var job = UpdatePackageService.ReadJsonFile<UpdateJob>(jobPath);
                    if (job == null || job.SchemaVersion != 1 || job.Mode != "install" || job.SignedFeed == null
                        || string.IsNullOrWhiteSpace(job.TargetDirectory) || string.IsNullOrWhiteSpace(job.StateDirectory)
                        || !string.Equals(Path.GetFullPath(job.TargetDirectory), app, StringComparison.OrdinalIgnoreCase)
                        || !string.Equals(Path.GetFullPath(job.StateDirectory), work, StringComparison.OrdinalIgnoreCase)
                        || job.ExpectedVersion != version || UpdateTrust.Fingerprint(job.TrustedPublicKeyXml) != UpdateTrust.Fingerprint(channel.PublicKeyXml)) continue;
                    var feed = UpdateTrust.Verify(job.SignedFeed, channel.PublicKeyXml);
                    if (UpdatePackageService.ParseVersion(feed.Version) != UpdatePackageService.ParseVersion(version)) continue;
                    legacyHandoff = new LegacyHandoff { Application = app, Directory = work, Token = token, Version = version };
                    return;
                }
            }
            catch (Exception error) { Trace.TraceWarning("Original update handoff validation: " + error.GetType().Name); }
        }

        /// <summary>Called before opening the document. True means the helper started and Main should return.</summary>
        public static bool TryApplyPending(string applicationDirectory)
        {
            var store = new AutomaticUpdateStore(UpdateLauncher.WorkDirectory, UpdateDownloadCache.ForCurrentProcess(applicationDirectory));
            try
            {
                var settings = AutomaticUpdateSettings.Load(applicationDirectory, store.WorkDirectory);
                if (settings.Mode != AutomaticUpdateMode.Automatic || !settings.HasTrustedChannel) return false;
                var state = store.Read();
                if (state.SignedFeed == null || string.IsNullOrEmpty(state.PackagePath)) return false;
                var feed = UpdateTrust.Verify(state.SignedFeed, settings.PublicKeyXml);
                Version installed = AssemblyName.GetAssemblyName(Path.Combine(applicationDirectory, UpdatePackageService.EntryPoint)).Version;
                if (UpdatePackageService.ParseVersion(feed.Version) <= installed)
                { store.ClearPending("Подготовленная версия уже установлена."); return false; }
                if (state.FailedVersion != null && UpdatePackageService.ParseVersion(state.FailedVersion) == UpdatePackageService.ParseVersion(feed.Version)) return false;
                if (state.TrustedKeyFingerprint != UpdateTrust.Fingerprint(settings.PublicKeyXml))
                    throw new InvalidDataException("Ключ подготовленного выпуска не совпадает с выбранным каналом.");
                string package = store.ResolvePendingPackage(state.PackagePath);
                using (UpdateDownloadCache.AcquirePackageLease(store.DownloadDirectory, package))
                {
                    VerifyPackage(package, feed);
                    var pending = new StagedUpdate { VerifiedPackagePath = package, SignedFeed = state.SignedFeed,
                        TrustedPublicKeyXml = settings.PublicKeyXml, Manifest = new UpdatePackageManifest { Version = feed.Version } };
                    using (var helper = UpdateLauncher.Start(applicationDirectory, pending, false)) { }
                }
                return true;
            }
            catch (Exception error)
            {
                Trace.TraceWarning("Automatic update startup: " + error.Message);
                try { store.ClearPending("Подготовленное обновление не установлено: " + error.Message); } catch { }
                return false;
            }
        }

        public static void VerifyPackage(string path, UpdateFeed feed)
        {
            UpdateClient.ValidateFeed(feed); UpdatePackageService.AssertNoReparseAncestors(path);
            if (!File.Exists(path) || new FileInfo(path).Length != feed.Length ||
                !string.Equals(UpdatePackageService.HashFile(path), feed.Sha256, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("Загруженный пакет не совпадает с подписанным выпуском.");
        }

        /// <summary>Call only after main-window creation and profile/session loading succeeded.</summary>
        public static void ConfirmHealthy(string applicationDirectory)
        {
            string token = Environment.GetEnvironmentVariable(HealthTokenVariable);
            string directory = Environment.GetEnvironmentVariable(HealthDirectoryVariable);
            Guid parsed;
            if (string.IsNullOrEmpty(token) || !Guid.TryParseExact(token, "N", out parsed) || string.IsNullOrEmpty(directory)) return;
            try
            {
                string localWork = Path.GetFullPath(UpdateLauncher.WorkDirectory);
                bool local = string.Equals(Path.GetFullPath(directory), localWork, StringComparison.OrdinalIgnoreCase);
                var captured = legacyHandoff;
                if (!local && (captured == null || captured.Token != token
                    || !string.Equals(captured.Directory, Path.GetFullPath(directory), StringComparison.OrdinalIgnoreCase)
                    || !string.Equals(captured.Application, Path.GetFullPath(applicationDirectory), StringComparison.OrdinalIgnoreCase))) return;
                var store = new AutomaticUpdateStore(directory); var state = store.Read();
                string version = AssemblyName.GetAssemblyName(Path.Combine(applicationDirectory, UpdatePackageService.EntryPoint)).Version.ToString();
                if (!local && captured.Version != version) return;
                if (state.HealthToken != token || UpdatePackageService.ParseVersion(state.HealthVersion) != UpdatePackageService.ParseVersion(version)) return;
                state.HealthConfirmed = true; state.LastResult = "Версия " + version + " успешно запущена.";
                store.Write(state);
                // Only this exact attempt can acknowledge health; stale confirmation files are irrelevant.
                UpdatePackageService.WriteJsonAtomic(Path.Combine(directory, "health-" + token + ".json"),
                    new UpdateHealthConfirmation { Token = token, Version = version, ConfirmedUtc = DateTime.UtcNow.ToString("O") });
                if (!local)
                {
                    // All subsequent state belongs to UserData. Do not copy the
                    // legacy helper tree again or overwrite newly selected settings.
                    var localStore = new AutomaticUpdateStore(localWork); var localState = localStore.Read();
                    localState.HealthToken = token; localState.HealthVersion = version; localState.HealthConfirmed = true;
                    localState.LastResult = state.LastResult; localStore.Write(localState);
                    UpdatePackageService.WriteJsonAtomic(Path.Combine(localWork, "health-" + token + ".json"),
                        new UpdateHealthConfirmation { Token = token, Version = version, ConfirmedUtc = DateTime.UtcNow.ToString("O") });
                }
                legacyHandoff = null;
                Environment.SetEnvironmentVariable(HealthTokenVariable, null);
                Environment.SetEnvironmentVariable(HealthDirectoryVariable, null);
            }
            catch (Exception error) { Trace.TraceWarning("Update health confirmation: " + error.Message); }
        }

        public static bool IsHealthy(AutomaticUpdateStore store, string token, string version)
        {
            Guid parsed;
            if (!Guid.TryParseExact(token, "N", out parsed)) return false;
            try
            {
                var confirmed = UpdatePackageService.ReadJsonFile<UpdateHealthConfirmation>(Path.Combine(store.WorkDirectory, "health-" + token + ".json"));
                return confirmed != null && confirmed.Token == token && UpdatePackageService.ParseVersion(confirmed.Version) == UpdatePackageService.ParseVersion(version);
            }
            catch { return false; }
        }
    }

    public sealed class UpdateHealthConfirmation
    {
        public string Token { get; set; }
        public string Version { get; set; }
        public string ConfirmedUtc { get; set; }
    }
}
