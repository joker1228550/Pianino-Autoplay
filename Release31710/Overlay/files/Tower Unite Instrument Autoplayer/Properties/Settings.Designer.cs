// Generated from Settings.settings. Keep both files in sync.
namespace Tower_Unite_Instrument_Autoplayer.Properties
{
    internal sealed partial class Settings : global::System.Configuration.ApplicationSettingsBase
    {
        private static readonly Settings defaultInstance = (Settings)Synchronized(new Settings());
        public static Settings Default { get { return defaultInstance; } }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.NoSettingsVersionUpgrade]
        [global::System.Configuration.DefaultSettingValue("")]
        public string SettingsMigrationVersion
        {
            get { return (string)this["SettingsMigrationVersion"]; }
            set { this["SettingsMigrationVersion"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string GetSongBpmApiKey
        {
            get { return (string)this["GetSongBpmApiKey"]; }
            set { this["GetSongBpmApiKey"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("1")]
        public double SpeedMultiplier
        {
            get { return (double)this["SpeedMultiplier"]; }
            set { this["SpeedMultiplier"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("25")]
        public int SingleKeyHoldMs
        {
            get { return (int)this["SingleKeyHoldMs"]; }
            set { this["SingleKeyHoldMs"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("8")]
        public int ChordInternalDelayMs
        {
            get { return (int)this["ChordInternalDelayMs"]; }
            set { this["ChordInternalDelayMs"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("5")]
        public int MaxNotesPerBurst
        {
            get { return (int)this["MaxNotesPerBurst"]; }
            set { this["MaxNotesPerBurst"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("15")]
        public int BurstGapMs
        {
            get { return (int)this["BurstGapMs"]; }
            set { this["BurstGapMs"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("False")]
        public bool HasRunBefore
        {
            get { return (bool)this["HasRunBefore"]; }
            set { this["HasRunBefore"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("F2")]
        public string StartHotkey
        {
            get { return (string)this["StartHotkey"]; }
            set { this["StartHotkey"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("F4")]
        public string StopHotkey
        {
            get { return (string)this["StopHotkey"]; }
            set { this["StopHotkey"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("F3")]
        public string PauseHotkey
        {
            get { return (string)this["PauseHotkey"]; }
            set { this["PauseHotkey"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("0")]
        public int PauseHotkeyMigrationVersion31710
        {
            get { return (int)this["PauseHotkeyMigrationVersion31710"]; }
            set { this["PauseHotkeyMigrationVersion31710"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("False")]
        public bool LoopEnabled
        {
            get { return (bool)this["LoopEnabled"]; }
            set { this["LoopEnabled"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string CustomizedPauseCharacters
        {
            get { return (string)this["CustomizedPauseCharacters"]; }
            set { this["CustomizedPauseCharacters"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string LastSongTitle
        {
            get { return (string)this["LastSongTitle"]; }
            set { this["LastSongTitle"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string LastSongSource
        {
            get { return (string)this["LastSongSource"]; }
            set { this["LastSongSource"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string LastSongSourceKind
        {
            get { return (string)this["LastSongSourceKind"]; }
            set { this["LastSongSourceKind"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string CurrentPlaylistEntryPath
        {
            get { return (string)this["CurrentPlaylistEntryPath"]; }
            set { this["CurrentPlaylistEntryPath"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("True")]
        public bool AutoMidiOctave
        {
            get { return (bool)this["AutoMidiOctave"]; }
            set { this["AutoMidiOctave"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("0")]
        public int MidiOctaveOffset
        {
            get { return (int)this["MidiOctaveOffset"]; }
            set { this["MidiOctaveOffset"] = value; }
        }

        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("False")]
        public bool ApplyTempoToCustomization
        {
            get { return (bool)this["ApplyTempoToCustomization"]; }
            set { this["ApplyTempoToCustomization"] = value; }
        }
        [global::System.Configuration.UserScopedSetting]
        [global::System.Configuration.DefaultSettingValue("")]
        public string DraftNotation
        {
            get { return (string)this["DraftNotation"]; }
            set { this["DraftNotation"] = value; }
        }
        [global::System.Configuration.UserScopedSettingAttribute()]
        [global::System.Configuration.DefaultSettingValueAttribute("Keyboard")]
        public string OutputChoice
        {
            get { return (string)this["OutputChoice"]; }
            set { this["OutputChoice"] = value; }
        }

        [global::System.Configuration.UserScopedSettingAttribute()]
        [global::System.Configuration.DefaultSettingValueAttribute("Keyboard")]
        public string LastExternalOutputRoute
        {
            get { return (string)this["LastExternalOutputRoute"]; }
            set { this["LastExternalOutputRoute"] = value; }
        }

        [global::System.Configuration.UserScopedSettingAttribute()]
        [global::System.Configuration.DefaultSettingValueAttribute("")]
        public string MidiOutputDeviceName
        {
            get { return (string)this["MidiOutputDeviceName"]; }
            set { this["MidiOutputDeviceName"] = value; }
        }

        [global::System.Configuration.UserScopedSettingAttribute()]
        [global::System.Configuration.DefaultSettingValueAttribute("True")]
        public bool AutoTuneKeyboard
        {
            get { return (bool)this["AutoTuneKeyboard"]; }
            set { this["AutoTuneKeyboard"] = value; }
        }

        [global::System.Configuration.UserScopedSettingAttribute()]
        [global::System.Configuration.DefaultSettingValueAttribute("PreserveTempo")]
        public string KeyboardMode
        {
            get { return (string)this["KeyboardMode"]; }
            set { this["KeyboardMode"] = value; }
        }

        [global::System.Configuration.UserScopedSettingAttribute()]
        [global::System.Configuration.DefaultSettingValueAttribute("False")]
        public bool TempoChangesExplicitlyAllowed
        {
            get { return (bool)this["TempoChangesExplicitlyAllowed"]; }
            set { this["TempoChangesExplicitlyAllowed"] = value; }
        }

    }
}
