using System;
using System.Collections.Generic;
using System.Configuration;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Properties;

internal static class IsolatedProfileSettingsRegressionTests
{
    public static void Run(Action<bool, string> check)
    {
        string oldCommon = Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT");
        string oldSettings = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
        string root = Path.Combine(Path.GetTempPath(), "pianino-isolated-settings-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        try
        {
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", null);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", null);
            var normal = new TrackingProvider();
            var loaded = Tracked(normal);
            check(loaded.StartHotkey == "F11" && loaded.GetSongBpmApiKey == "normal-only-fixture-token"
                && loaded.SettingsMigrationVersion == typeof(Settings).Assembly.GetName().Version.ToString(),
                "isolation fixture starts with already loaded normal preferences and a completed normal migration marker");
            int normalReads = normal.Reads;
            normal.RefuseReads = true;
            string normalSentinel = Path.Combine(root, "normal-user.config");
            File.WriteAllText(normalSentinel, "unchanged normal profile sentinel");
            byte[] normalBytes = File.ReadAllBytes(normalSentinel);

            string profile = Path.Combine(root, "Portable", "UserData");
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
            var paths = SettingsMigrationPaths.ForApplication();
            check(paths.IsolatedProfile && paths.CurrentFiles.Length == 0 && paths.StableFile == Path.Combine(profile, "settings.json"),
                "explicit-profile migration paths contain no normal current or legacy user.config locations");
            loaded.RestorePreviousUserSettings();
            check(loaded.UsesIsolatedProfile && loaded.StartHotkey == "F2" && loaded.GetSongBpmApiKey == ""
                && loaded.LastSongTitle == "" && loaded.DraftNotation == "" && loaded.MigrationWarning == null,
                "selecting a fresh portable profile clears previously cached normal preferences and starts from declared defaults");
            check(normal.Reads == normalReads && normal.Writes == 0 && normalBytes.SequenceEqual(File.ReadAllBytes(normalSentinel))
                && !File.ReadAllText(paths.StableFile).Contains("normal-only-fixture-token"),
                "portable initialization neither reads nor saves the normal provider and never copies its credential into the portable snapshot");

            loaded.StartHotkey = "F8"; loaded.SingleKeyHoldMs = 19; loaded.LastSongTitle = "Переносная композиция";
            loaded.DraftNotation = "[adg] Ω"; loaded.GetSongBpmApiKey = "portable-only-fixture-token";
            loaded.Save();
            var restarted = new Settings();
            check(restarted.UsesIsolatedProfile && restarted.StartHotkey == "F8" && restarted.SingleKeyHoldMs == 19,
                "a fresh Settings instance loads only the explicitly selected snapshot even before migration initialization");
            restarted.RestorePreviousUserSettings();
            check(restarted.LastSongTitle == "Переносная композиция" && restarted.DraftNotation == "[adg] Ω"
                && restarted.GetSongBpmApiKey == "portable-only-fixture-token" && normal.Writes == 0,
                "portable Save and restart preserve exact preferences, draft and credential without touching normal settings");

            // Re-enter the existing portable profile after a normal provider was already loaded in memory.
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", null);
            var secondNormal = new TrackingProvider(); var switched = Tracked(secondNormal);
            string prior = switched.StartHotkey; secondNormal.RefuseReads = true;
            int secondReads = secondNormal.Reads;
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
            switched.RestorePreviousUserSettings();
            check(prior == "F11" && switched.StartHotkey == "F8" && switched.GetSongBpmApiKey == "portable-only-fixture-token"
                && secondNormal.Reads == secondReads && secondNormal.Writes == 0,
                "an existing portable snapshot wins over already loaded normal fields and the normal completion marker");

            string moved = Path.Combine(root, "Moved", "UserData"); Directory.CreateDirectory(moved);
            File.Copy(paths.StableFile, Path.Combine(moved, "settings.json"));
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", moved);
            var relocated = new Settings(); relocated.RestorePreviousUserSettings();
            check(relocated.StartHotkey == "F8" && relocated.DraftNotation == "[adg] Ω" && relocated.MigrationWarning == null,
                "moving a portable profile to another directory preserves settings without consulting an executable-specific AppData profile");

            relocated.StartHotkey = "F9"; relocated.Save();
            string movedFile = Path.Combine(moved, "settings.json");
            byte[] goodBackup = File.ReadAllBytes(movedFile + ".bak");
            File.WriteAllText(movedFile, "{broken primary");
            var recovered = new Settings(); recovered.RestorePreviousUserSettings();
            check(recovered.StartHotkey == "F8" && recovered.GetSongBpmApiKey == "portable-only-fixture-token"
                && recovered.MigrationWarning != null && !recovered.MigrationWarning.Contains("fixture-token")
                && goodBackup.SequenceEqual(File.ReadAllBytes(movedFile + ".bak")),
                "portable recovery uses its own valid backup, preserves that backup, and emits no credential values in its warning");

            string narrow = Path.Combine(root, "NarrowOverride");
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", narrow);
            var narrowSettings = new Settings(); narrowSettings.RestorePreviousUserSettings();
            narrowSettings.StartHotkey = "F7"; narrowSettings.Save();
            check(new Settings().StartHotkey == "F7" && File.Exists(Path.Combine(narrow, "settings.json"))
                && new JavaScriptSerializer().Deserialize<UserSettingsSnapshot>(File.ReadAllText(movedFile)).Values["StartHotkey"] == "F8",
                "an explicit settings override selects its own isolated snapshot without changing the common portable profile");

            var serializer = new JavaScriptSerializer();
            string selectedFile = Path.Combine(narrow, "settings.json");
            var future = serializer.Deserialize<UserSettingsSnapshot>(File.ReadAllText(selectedFile));
            future.Release = "99.0.0.0"; future.Values["StartHotkey"] = "F10";
            File.WriteAllText(selectedFile, serializer.Serialize(future), new UTF8Encoding(false));
            byte[] futureBytes = File.ReadAllBytes(selectedFile);
            var older = new Settings(); older.RestorePreviousUserSettings();
            check(older.StartHotkey == "F10" && older.MigrationWarning != null && futureBytes.SequenceEqual(File.ReadAllBytes(selectedFile)),
                "a rolled-back release can read known preferences from a newer portable snapshot without overwriting the newer file");

            string blocked = Path.Combine(root, "Blocked"); File.WriteAllText(blocked, "keep selected-profile blocker");
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", blocked);
            loaded.RestorePreviousUserSettings(); loaded.StartHotkey = "F6";
            bool failed = false;
            try { loaded.Save(); } catch (IOException) { failed = true; }
            check(failed && loaded.MigrationWarning != null && loaded.StartHotkey == "F6"
                && normal.Reads == normalReads && normal.Writes == 0 && File.ReadAllText(blocked) == "keep selected-profile blocker",
                "an unwritable selected profile reports failure and keeps pending edits instead of silently saving to normal AppData");

            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", null);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", null);
            var ordinary = new Settings();
            check(ordinary.UsesIsolatedProfile && ordinary.Properties.Cast<SettingsProperty>().All(property => property.Provider is IsolatedProfileSettingsProvider),
                "ordinary startup with no override uses the local isolated provider and never writes the framework AppData profile");
            check(Directory.GetFiles(root, "*.tmp", SearchOption.AllDirectories).Length == 0,
                "selected-profile successful and failed atomic saves leave no temporary settings files");
        }
        finally
        {
            Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", oldCommon);
            Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", oldSettings);
            Directory.Delete(root, true);
        }
    }

    private static Settings Tracked(TrackingProvider provider)
    {
        var settings = new Settings();
        provider.Initialize("tracked-normal-provider", null);
        SettingsProperty[] properties = settings.Properties.Cast<SettingsProperty>().ToArray();
        settings.Providers.Clear(); settings.Providers.Add(provider);
        foreach (var property in properties) property.Provider = provider;
        return settings;
    }

    private sealed class TrackingProvider : SettingsProvider
    {
        internal int Reads, Writes;
        internal bool RefuseReads;
        public override string ApplicationName { get; set; }
        public override SettingsPropertyValueCollection GetPropertyValues(SettingsContext context, SettingsPropertyCollection properties)
        {
            Reads++; if (RefuseReads) throw new ConfigurationErrorsException("Normal provider must not be read.");
            var result = new SettingsPropertyValueCollection();
            foreach (SettingsProperty property in properties)
            {
                var value = new SettingsPropertyValue(property);
                if (property.Name == "StartHotkey") value.PropertyValue = "F11";
                else if (property.Name == "GetSongBpmApiKey") value.PropertyValue = "normal-only-fixture-token";
                else if (property.Name == "LastSongTitle") value.PropertyValue = "Normal profile song";
                else if (property.Name == "DraftNotation") value.PropertyValue = "normal profile draft";
                else if (property.Name == UserSettingsMigration.MarkerName) value.PropertyValue = typeof(Settings).Assembly.GetName().Version.ToString();
                else value.SerializedValue = property.DefaultValue;
                value.IsDirty = false; result.Add(value);
            }
            return result;
        }
        public override void SetPropertyValues(SettingsContext context, SettingsPropertyValueCollection values)
        { Writes++; throw new ConfigurationErrorsException("Normal provider must not be written."); }
    }
}
