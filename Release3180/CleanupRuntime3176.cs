using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Web.Script.Serialization;

public static class CleanupRuntime3176
{
    public static int Main(string[] args)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT) throw new PlatformNotSupportedException("Native Windows required.");
        var assembly = Assembly.LoadFrom(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Tower Unite Instrument Autoplayer.exe"));
        var flags = BindingFlags.Instance | BindingFlags.NonPublic;
        var pathsType = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.WorkspaceStoragePaths", true);
        object paths = Activator.CreateInstance(pathsType, true);
        foreach (var pair in new Dictionary<string, string> {
            { "Application", Path.Combine(args[0], "App") }, { "Settings", args[0] },
            { "Playlist", Path.Combine(args[0], "playlist") }, { "CommonProfile", args[0] } })
            pathsType.GetField(pair.Key, flags).SetValue(paths, pair.Value);
        var maintenance = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.RecognitionRuntimeMaintenance3176", true);
        object result = maintenance.GetMethod("Clean", BindingFlags.Static | BindingFlags.NonPublic)
            .Invoke(null, new object[] { paths, CancellationToken.None });
        var report = new Dictionary<string, object>();
        foreach (var field in result.GetType().GetFields(flags)) report[field.Name] = field.GetValue(result);
        File.WriteAllText(args[1], new JavaScriptSerializer().Serialize(report));
        return (int)report["Skipped"] == 0 && (int)report["InUse"] == 0 && !(bool)report["Cancelled"] ? 0 : 1;
    }
}
