using System;
using System.Configuration;
using System.IO;
using System.Linq;

namespace Tower_Unite_Instrument_Autoplayer.Properties
{
    /// <summary>An explicitly selected profile never consults or saves the framework's AppData user.config.</summary>
    internal sealed class IsolatedProfileSettingsProvider : SettingsProvider
    {
        private readonly Settings owner;
        internal readonly string FilePath;
        internal readonly Version Release;
        internal string Warning { get; private set; }

        internal IsolatedProfileSettingsProvider(Settings owner, string path, Version release)
        {
            this.owner = owner; FilePath = Path.GetFullPath(path); Release = release;
            Initialize("PianinoIsolatedProfileSettings", null);
            ApplicationName = UserSettingsMigration.SectionName;
        }

        public override string ApplicationName { get; set; }

        internal static string SelectedFile()
        {
            string directory = Environment.GetEnvironmentVariable("PIANINO_SETTINGS_PROFILE");
            if (string.IsNullOrWhiteSpace(directory)) directory = Environment.GetEnvironmentVariable("PIANINO_PROFILE_ROOT");
            if (string.IsNullOrWhiteSpace(directory)) directory = Core.WorkspaceStorage.Current.Settings;
            return Path.Combine(Path.GetFullPath(directory), "settings.json");
        }

        public override SettingsPropertyValueCollection GetPropertyValues(SettingsContext context, SettingsPropertyCollection properties)
        {
            bool damaged = false;
            var snapshot = UserSettingsMigration.ReadIsolatedProfile(FilePath, ref damaged);
            var result = new SettingsPropertyValueCollection();
            foreach (SettingsProperty property in properties)
            {
                var value = new SettingsPropertyValue(property);
                string encoded; object decoded;
                if (snapshot != null && property.Name != UserSettingsMigration.MarkerName && snapshot.Values.TryGetValue(property.Name, out encoded))
                {
                    if (UserSettingsMigration.TryDecode(property, encoded, out decoded)) value.PropertyValue = decoded;
                    else { value.SerializedValue = property.DefaultValue; damaged = true; }
                }
                else value.SerializedValue = property.DefaultValue;
                value.IsDirty = false; result.Add(value);
            }
            Warning = damaged ? "Некоторые параметры выбранного профиля повреждены. Использованы исправная резервная копия или значения по умолчанию; обычный профиль не читался." : null;
            return result;
        }

        public override void SetPropertyValues(SettingsContext context, SettingsPropertyValueCollection values)
        { SaveCurrent(); }

        internal void SaveCurrent()
        {
            // The complete selected-profile snapshot is published atomically before dirty flags change.
            UserSettingsMigration.SaveStable(owner, FilePath, Release);
            foreach (SettingsPropertyValue value in owner.PropertyValues) value.IsDirty = false;
        }
    }

    internal sealed partial class Settings
    {
        private IsolatedProfileSettingsProvider isolatedProfileProvider;

        internal Settings()
        {
            string selected = IsolatedProfileSettingsProvider.SelectedFile();
            if (selected != null) UseIsolatedProfile(selected, typeof(Settings).Assembly.GetName().Version);
        }

        internal bool UsesIsolatedProfile
        {
            get
            {
                return isolatedProfileProvider != null && Properties.Cast<SettingsProperty>().All(property => ReferenceEquals(property.Provider, isolatedProfileProvider));
            }
        }

        internal string IsolatedProfileWarning { get { return UsesIsolatedProfile ? isolatedProfileProvider.Warning : null; } }

        internal void UseIsolatedProfile(string file, Version release)
        {
            string path = Path.GetFullPath(file);
            if (UsesIsolatedProfile && string.Equals(isolatedProfileProvider.FilePath, path, StringComparison.OrdinalIgnoreCase)
                && isolatedProfileProvider.Release == release) return;
            var provider = new IsolatedProfileSettingsProvider(this, path, release);
            SettingsProperty[] properties = Properties.Cast<SettingsProperty>().ToArray();
            Providers.Clear(); Providers.Add(provider);
            foreach (SettingsProperty property in properties) property.Provider = provider;
            // Settings.Default can have been constructed before profile initialization. Drop all previously
            // loaded normal values, including the migration marker, instead of copying them into this profile.
            PropertyValues.Clear(); isolatedProfileProvider = provider;
            SetStableSettingsStore(path, release);
        }
    }
}
