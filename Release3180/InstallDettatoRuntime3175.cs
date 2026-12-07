using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

public static class InstallDettatoRuntime3175
{
    public static int Main(string[] args)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT) throw new PlatformNotSupportedException("Native Windows required.");
        if (Directory.Exists(args[0])) throw new IOException("Choose a new isolated profile.");
        var assembly = Assembly.LoadFrom(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Tower Unite Instrument Autoplayer.exe"));
        var type = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.SongRecognitionRuntime3170", true);
        var flags = BindingFlags.Instance | BindingFlags.NonPublic;
        object runtime = Activator.CreateInstance(type, flags, null, new object[] { args[0], args[1] }, null);
        var task = (Task)type.GetMethod("EnsureForEngineAsync", flags).Invoke(runtime, new object[] {
            "dettato", false, (Action<string, int?>)((message, percent) => Console.WriteLine(message + " " + percent)), CancellationToken.None });
        task.GetAwaiter().GetResult();
        object paths = task.GetType().GetProperty("Result").GetValue(task, null);
        var result = new Dictionary<string, string>();
        foreach (string field in new[] { "Directory", "Python", "Model", "Ffmpeg" })
            result[field] = (string)paths.GetType().GetField(field, flags).GetValue(paths);
        File.WriteAllText(args[2], new JavaScriptSerializer().Serialize(result));
        return 0;
    }
}

