
using System;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;
namespace Tower_Unite_Instrument_Autoplayer.Core {
    internal sealed class FixtureStorage { internal string Settings = "unused"; }
    internal static class WorkspaceStorage { internal static FixtureStorage Current = new FixtureStorage(); }
}
namespace Tower_Unite_Instrument_Autoplayer.Core.Updates {
    internal static class UpdatePackageService {
        internal static T ReadJsonFile<T>(string path) { throw new NotSupportedException(); }
        internal static void AssertNoReparseAncestors(string path) { throw new NotSupportedException(); }
        internal static void WriteJsonAtomic<T>(string path, T value) { throw new NotSupportedException(); }
    }
}
internal static class LegacyPreviewFixture {
    static int Main(string[] args) {
        var value = new Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferences {
            SchemaVersion = 1, DeviceKey = "interface:old-waveout-id",
            DeviceName = "Наушники · USB", VolumePercent = 37
        };
        Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value);
        File.WriteAllText(Path.Combine(args[0], "preview-audio.json"),
            new JavaScriptSerializer().Serialize(value), new UTF8Encoding(true));
        value.DeviceKey = null; value.DeviceName = null; value.VolumePercent = 100;
        Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value);
        File.WriteAllText(Path.Combine(args[0], "preview-default.json"),
            new JavaScriptSerializer().Serialize(value), new UTF8Encoding(true));
        int rejected = 0;
        value.SchemaVersion = 2;
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        value.SchemaVersion = 1; value.VolumePercent = 101;
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        value.VolumePercent = 37; value.DeviceKey = new string('x', 4097);
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        value.DeviceKey = ""; value.DeviceName = new string('x', 513);
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        Console.WriteLine("original_validator_rejections=" + rejected);
        return rejected == 4 ? 0 : 1;
    }
}
