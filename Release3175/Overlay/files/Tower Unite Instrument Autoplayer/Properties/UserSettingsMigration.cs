using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Configuration;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security;
using System.Text;
using System.Web.Script.Serialization;
using System.Xml;

namespace Tower_Unite_Instrument_Autoplayer.Properties
{
    internal sealed class SettingsMigrationPaths
    {
        internal string[] CurrentFiles;
        internal string StableFile;
        internal Version Release;
        internal bool IsolatedProfile;

        internal static SettingsMigrationPaths ForApplication()
        {
            string selected = IsolatedProfileSettingsProvider.SelectedFile();
            return new SettingsMigrationPaths { CurrentFiles = new string[0], StableFile = selected,
                Release = typeof(Settings).Assembly.GetName().Version, IsolatedProfile = true };
        }
    }

    internal sealed class SettingsMigrationResult
    {
        internal int ImportedCount;
        internal bool Completed;
        internal bool AlreadyCompleted;
        internal string Warning;
    }

    internal sealed class UserSettingsSnapshot
    {
        public int Format { get; set; }
        public string Application { get; set; }
        public string Release { get; set; }
        public Dictionary<string, string> Values { get; set; }
    }

    /// <summary>
    /// Merges only absent user preferences. The framework's Upgrade() replaces
    /// current values and does not follow a portable EXE into another URL hash.
    /// This reader never enumerates arbitrary user files: legacy candidates are
    /// sibling profiles of the same executable and must contain our exact section.
    /// </summary>
    internal static class UserSettingsMigration
    {
        internal const string SectionName = "Tower_Unite_Instrument_Autoplayer.Properties.Settings";
        internal const string MarkerName = "SettingsMigrationVersion";
        private const int MaximumBytes = 128 * 1024 * 1024;
        private const int MaximumProfileDirectories = 64;
        private const int MaximumVersionDirectories = 64;
        private const int MaximumLegacyFiles = 16;

        private sealed class LegacyCandidate
        {
            internal string Path;
            internal Version Release;
            internal DateTime Modified;
        }
        private sealed class SavedValue
        {
            internal object Value;
            internal bool Dirty;
        }

        // Last-resort read-only recovery when an old release has a framework
        // user.config but no stable settings.json. Publication is app-local only.
        internal static void ImportLegacySnapshot3174(string destination)
        {
            if (File.Exists(destination)) return;
            var paths = new SettingsMigrationPaths {
                CurrentFiles = new[] {
                    ConfigurationManager.OpenExeConfiguration(ConfigurationUserLevel.PerUserRoamingAndLocal).FilePath,
                    ConfigurationManager.OpenExeConfiguration(ConfigurationUserLevel.PerUserRoaming).FilePath },
                StableFile = destination, Release = typeof(Settings).Assembly.GetName().Version
            };
            var schema = new Settings(); bool damaged = false;
            var source = FindLegacy(paths, UserProperties(schema).ToArray(), ref damaged);
            if (source == null) return;
            Core.Updates.UpdatePackageService.AssertNoReparseAncestors(destination);
            Core.Updates.UpdatePackageService.WriteJsonAtomic(destination, source);
        }

        internal static SettingsMigrationResult Restore(Settings settings, SettingsMigrationPaths paths)
        {
            if (paths.IsolatedProfile) return RestoreIsolated(settings, paths);
            var result = new SettingsMigrationResult();
            var original = new Dictionary<string, SavedValue>(StringComparer.Ordinal);
            var pending = new Dictionary<string, object>(StringComparer.Ordinal);
            settings.SetStableSettingsStore(paths.StableFile, paths.Release);
            try
            {
                SettingsProperty[] properties = UserProperties(settings).ToArray();
                foreach (SettingsProperty property in properties.Concat(new[] { settings.Properties[MarkerName] }))
                {
                    object value = settings[property.Name]; // Load before recording IsDirty.
                    original[property.Name] = new SavedValue { Value = value, Dirty = settings.PropertyValues[property.Name].IsDirty };
                }
                if (string.Equals(settings.SettingsMigrationVersion, paths.Release.ToString(), StringComparison.Ordinal))
                {
                    // Also repair a missing mirror after an earlier disk/write failure.
                    result.Completed = result.AlreadyCompleted = true;
                    settings.RefreshStableSettingsStore();
                    return result;
                }

                var explicitCurrent = new HashSet<string>(StringComparer.Ordinal);
                foreach (string current in paths.CurrentFiles.Distinct(StringComparer.OrdinalIgnoreCase))
                {
                    if (!File.Exists(current)) continue;
                    // A malformed current profile is never overwritten by an older one.
                    foreach (string name in ReadLegacyValues(current).Keys) explicitCurrent.Add(name);
                }
                foreach (var value in original.Where(pair => pair.Value.Dirty)) explicitCurrent.Add(value.Key);

                bool damaged = false;
                UserSettingsSnapshot source = LoadStable(paths.StableFile, paths.Release, ref damaged);
                if (source == null || new Version(source.Release) < paths.Release)
                {
                    UserSettingsSnapshot legacy = FindLegacy(paths, properties, ref damaged);
                    if (legacy != null && (source == null || new Version(legacy.Release) > new Version(source.Release))) source = legacy;
                }

                if (source != null)
                {
                    foreach (SettingsProperty property in properties)
                    {
                        string encoded; object decoded;
                        if (explicitCurrent.Contains(property.Name) || !source.Values.TryGetValue(property.Name, out encoded)) continue;
                        if (TryDecode(property, encoded, out decoded)) pending.Add(property.Name, decoded);
                        else damaged = true;
                    }
                }
                // Publish only after every source file and candidate value has been checked.
                foreach (var value in pending) settings[value.Key] = value.Value;
                settings.SettingsMigrationVersion = paths.Release.ToString();
                settings.Save();
                result.ImportedCount = pending.Count;
                result.Completed = true;
                if (damaged) result.Warning = "Некоторые старые настройки повреждены или недоступны. Исправные параметры сохранены; исходные файлы не изменялись.";
            }
            catch (StableSettingsWriteException error)
            {
                // LocalFileSettingsProvider has committed already. Keep those
                // values and the marker; the next launch retries just the mirror.
                result.Completed = true;
                result.ImportedCount = pending.Count;
                result.Warning = error.Message;
            }
            catch (Exception error) when (IsExpectedFailure(error))
            {
                // No API key, value, XML text or exception message enters diagnostics.
                foreach (var value in original)
                {
                    settings[value.Key] = value.Value.Value;
                    settings.PropertyValues[value.Key].IsDirty = value.Value.Dirty;
                }
                result.Warning = "Не удалось завершить перенос настроек. Текущие параметры и прежние файлы сохранены; перенос будет повторён при следующем запуске.";
            }
            return result;
        }

        private static SettingsMigrationResult RestoreIsolated(Settings settings, SettingsMigrationPaths paths)
        {
            var result = new SettingsMigrationResult();
            try
            {
                settings.UseIsolatedProfile(paths.StableFile, paths.Release);
                // Force one provider read now so malformed values are reported before the main form is ready.
                foreach (SettingsProperty property in settings.Properties)
                { object ignored = settings[property.Name]; }
                result.Warning = settings.IsolatedProfileWarning;
                settings.SettingsMigrationVersion = paths.Release.ToString();
                settings.Save();
                result.Completed = true;
            }
            catch (Exception error) when (IsExpectedFailure(error))
            {
                result.Warning = "Не удалось сохранить настройки выбранного профиля. Прежний файл и обычный профиль сохранены; проверьте доступ к папке профиля.";
            }
            return result;
        }

        internal static void SaveStable(Settings settings, string path, Version release)
        {
            var values = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (SettingsProperty property in UserProperties(settings))
            {
                object value = settings[property.Name];
                values.Add(property.Name, property.PropertyType == typeof(string) ? (string)value ?? ""
                    : Convert.ToString(value, CultureInfo.InvariantCulture));
            }
            var snapshot = new UserSettingsSnapshot { Format = 1, Application = SectionName, Release = release.ToString(), Values = values };
            byte[] bytes = new UTF8Encoding(false).GetBytes(Serializer().Serialize(snapshot));
            if (bytes.Length > MaximumBytes) throw new IOException("Слишком большой файл настроек.");
            bool preserveBackup = false;
            if (File.Exists(path))
            {
                try
                {
                    var existing = ReadStable(path);
                    if (new Version(existing.Release) > release)
                        throw new InvalidOperationException("Настройки более новой версии сохранены отдельно.");
                }
                catch (Exception error) when (IsReadFailure(error)) { preserveBackup = true; }
            }
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            string temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
            try
            {
                using (var stream = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                { stream.Write(bytes, 0, bytes.Length); stream.Flush(true); }
                if (File.Exists(path)) File.Replace(temporary, path, preserveBackup ? null : path + ".bak", true);
                else File.Move(temporary, path);
            }
            finally { if (File.Exists(temporary)) File.Delete(temporary); }
        }

        private static IEnumerable<SettingsProperty> UserProperties(Settings settings)
        {
            return settings.Properties.Cast<SettingsProperty>().Where(property => property.Name != MarkerName
                && property.Attributes[typeof(UserScopedSettingAttribute)] is UserScopedSettingAttribute
                && !(property.Attributes[typeof(NoSettingsVersionUpgradeAttribute)] is NoSettingsVersionUpgradeAttribute));
        }

        private static UserSettingsSnapshot FindLegacy(SettingsMigrationPaths paths, SettingsProperty[] properties, ref bool damaged)
        {
            var candidates = new Dictionary<string, LegacyCandidate>(StringComparer.OrdinalIgnoreCase);
            foreach (string current in paths.CurrentFiles.Distinct(StringComparer.OrdinalIgnoreCase))
            {
                var versionDirectory = Directory.GetParent(Path.GetFullPath(current));
                var profile = versionDirectory?.Parent;
                var parent = profile?.Parent;
                string prefix = profile == null ? null : ProfilePrefix(profile.Name);
                if (parent == null || prefix == null || !parent.Exists) continue;
                // Bounded metadata enumeration; file contents are opened only below.
                string[] siblings = Directory.EnumerateDirectories(parent.FullName).Take(4096)
                    .Where(directory => string.Equals(ProfilePrefix(Path.GetFileName(directory)), prefix, StringComparison.OrdinalIgnoreCase))
                    .OrderBy(directory => string.Equals(directory, profile.FullName, StringComparison.OrdinalIgnoreCase) ? 0 : 1)
                    .ThenBy(directory => directory, StringComparer.OrdinalIgnoreCase).Take(MaximumProfileDirectories).ToArray();
                foreach (string sibling in siblings)
                {
                    foreach (string directory in Directory.EnumerateDirectories(sibling).Take(MaximumVersionDirectories))
                    {
                        Version version;
                        if (!Version.TryParse(Path.GetFileName(directory), out version) || version >= paths.Release) continue;
                        string file = Path.Combine(directory, "user.config");
                        if (!File.Exists(file)) continue;
                        candidates[file] = new LegacyCandidate { Path = file, Release = version, Modified = File.GetLastWriteTimeUtc(file) };
                    }
                }
            }
            var names = new HashSet<string>(properties.Select(property => property.Name), StringComparer.Ordinal);
            foreach (var candidate in candidates.Values.OrderByDescending(value => value.Release)
                .ThenByDescending(value => value.Modified).ThenBy(value => value.Path, StringComparer.OrdinalIgnoreCase).Take(MaximumLegacyFiles))
            {
                try
                {
                    Core.Updates.UpdatePackageService.AssertNoReparseAncestors(candidate.Path);
                    Dictionary<string, string> values = ReadLegacyValues(candidate.Path);
                    if (!values.Keys.Any(names.Contains)) continue;
                    return new UserSettingsSnapshot { Format = 1, Application = SectionName, Release = candidate.Release.ToString(), Values = values };
                }
                catch (Exception error) when (IsReadFailure(error)) { damaged = true; }
            }
            return null;
        }

        private static string ProfilePrefix(string name)
        {
            foreach (string marker in new[] { "_Url_", "_StrongName_" })
            {
                int split = name.IndexOf(marker, StringComparison.OrdinalIgnoreCase);
                if (split > 0 && name.Length > split + marker.Length) return name.Substring(0, split);
            }
            return null;
        }

        private static Dictionary<string, string> ReadLegacyValues(string path)
        {
            if (new FileInfo(path).Length > MaximumBytes) throw new InvalidDataException("Слишком большой файл настроек.");
            var document = new XmlDocument { XmlResolver = null };
            using (var reader = XmlReader.Create(path, new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit,
                XmlResolver = null, MaxCharactersInDocument = MaximumBytes })) document.Load(reader);
            var result = new Dictionary<string, string>(StringComparer.Ordinal);
            XmlNode section = document.SelectSingleNode("/configuration/userSettings/" + SectionName);
            if (section == null) return result;
            foreach (XmlNode node in section.ChildNodes)
            {
                var setting = node as XmlElement;
                if (setting == null || setting.Name != "setting") continue;
                string name = setting.GetAttribute("name");
                if (name.Length == 0 || name.Length > 128 || result.ContainsKey(name) || result.Count >= 128)
                    throw new InvalidDataException("Некорректная структура настроек.");
                XmlElement value = setting["value"];
                if (value == null || setting.GetAttribute("serializeAs") != "String") continue;
                if (value.ChildNodes.Cast<XmlNode>().Any(child => child is XmlElement))
                    throw new InvalidDataException("Некорректное значение настройки.");
                result.Add(name, value.InnerText);
            }
            return result;
        }

        private static UserSettingsSnapshot LoadStable(string path, Version current, ref bool damaged)
        {
            foreach (string candidate in new[] { path, path + ".bak" })
            {
                if (!File.Exists(candidate)) continue;
                try
                {
                    var value = ReadStable(candidate);
                    if (current == null || new Version(value.Release) <= current) return value;
                }
                catch (Exception error) when (IsReadFailure(error)) { damaged = true; }
            }
            return null;
        }
        private static UserSettingsSnapshot ReadStable(string path)
        {
            if (new FileInfo(path).Length > MaximumBytes) throw new InvalidDataException("Слишком большой файл настроек.");
            var value = Serializer().Deserialize<UserSettingsSnapshot>(File.ReadAllText(path, Encoding.UTF8));
            Version version;
            if (value == null || value.Format != 1 || value.Application != SectionName || !Version.TryParse(value.Release, out version)
                || value.Values == null || value.Values.Count > 128 || value.Values.Any(pair => string.IsNullOrEmpty(pair.Key)
                    || pair.Key.Length > 128 || pair.Value == null || pair.Value.Length > 32 * 1024 * 1024))
                throw new InvalidDataException("Некорректная структура настроек.");
            return value;
        }
        internal static UserSettingsSnapshot ReadIsolatedProfile(string path, ref bool damaged)
        { return LoadStable(path, null, ref damaged); }

        internal static bool TryDecode(SettingsProperty property, string text, out object value)
        {
            value = null;
            if (text == null || text.Length > 32 * 1024 * 1024) return false;
            try
            {
                if (property.PropertyType == typeof(string)) value = text;
                else if (property.PropertyType == typeof(bool) || property.PropertyType == typeof(int) || property.PropertyType == typeof(double))
                    value = TypeDescriptor.GetConverter(property.PropertyType).ConvertFromInvariantString(text);
                else return false;
                return !(value is double) || (!double.IsNaN((double)value) && !double.IsInfinity((double)value));
            }
            catch (Exception error) when (IsValueConversionFailure(error)) { return false; }
        }
        private static bool IsValueConversionFailure(Exception error)
        {
            // Framework number converters wrap malformed/overflowing input in
            // System.Exception on Windows. Only unwrap that exact wrapper;
            // unrelated converter/runtime failures must still propagate.
            if (error.GetType() == typeof(Exception)) error = error.InnerException;
            return error is FormatException || error is ArgumentException || error is OverflowException;
        }
        internal static bool IsExpectedFailure(Exception error)
        {
            return IsReadFailure(error) || error is InvalidOperationException || error is ConfigurationErrorsException;
        }
        private static bool IsReadFailure(Exception error)
        {
            return error is IOException || error is InvalidDataException || error is UnauthorizedAccessException || error is SecurityException
                || error is XmlException || error is ArgumentException || error is FormatException || error is OverflowException;
        }
        private static JavaScriptSerializer Serializer() { return new JavaScriptSerializer { MaxJsonLength = MaximumBytes, RecursionLimit = 32 }; }
    }
}
