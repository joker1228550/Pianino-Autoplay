using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

// Test-only executable. Every window message is restricted to the process it starts.
internal static class MeasureBaseline3177
{
    private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 16000000 };
    private const string AppName = "Tower Unite Instrument Autoplayer.exe";
    private delegate bool EnumWindowsProc(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumWindowsProc callback, IntPtr data);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] private static extern bool IsChild(IntPtr parent, IntPtr child);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int length);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder text, int length);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] private static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wparam, IntPtr lparam, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr window);

    private static int Main(string[] args)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || args.Length != 3)
            throw new ArgumentException("Native Windows required: playlist|startup runtime new-output.");
        string runtime = Path.GetFullPath(args[1]), output = Path.GetFullPath(args[2]);
        if (Directory.Exists(output)) throw new IOException("Use a new evidence directory.");
        Directory.CreateDirectory(output);
        if (args[0] == "playlist") Playlist(runtime, output);
        else if (args[0] == "startup") Startup(runtime, output);
        else throw new ArgumentException("Unknown measurement.");
        return 0;
    }

    private static void Playlist(string runtime, string output)
    {
        string app = Path.Combine(runtime, AppName), profile = Path.Combine(output, "profile");
        Directory.CreateDirectory(profile);
        Environment.SetEnvironmentVariable("PIANINO_PROFILE_ROOT", profile);
        Environment.SetEnvironmentVariable("PIANINO_SETTINGS_PROFILE", Path.Combine(profile, "settings"));
        Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
        var assembly = Assembly.LoadFrom(app);
        var libraryType = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.PlaylistLibrary", true);
        var songType = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.SongDocument", true);
        var repeatType = assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.PlaylistRepeatMode", true);
        int writes = 0;
        object library = libraryType.GetConstructor(Instance, null, new[] { typeof(string), typeof(string), typeof(Action) }, null)
            .Invoke(new object[] { Path.Combine(profile, "playlist"), null, (Action)(() => writes++) });
        var add = libraryType.GetMethod("AddDocument", Instance);
        string id = null;
        for (int i = 0; i < 100; i++)
        {
            object song = Activator.CreateInstance(songType, true);
            songType.GetProperty("Notes").SetValue(song, "a s d", null);
            songType.GetProperty("NormalDelayMs").SetValue(song, 80 + i, null);
            object entry = add.Invoke(library, new object[] { song, "Synthetic song " + i, "", "Notes", null, CancellationToken.None, null });
            if (id == null) id = (string)entry.GetType().GetProperty("Id").GetValue(entry, null);
        }
        var setError = libraryType.GetMethod("SetError", Instance);
        var setOptions = libraryType.GetMethod("SetPlaybackOptions", Instance);
        object repeat = Enum.Parse(repeatType, "One");
        setError.Invoke(library, new object[] { id, "Missing synthetic source" });
        setOptions.Invoke(library, new object[] { repeat, true });
        string index = Path.Combine(profile, "playlist", "library.json");
        string original = Hash(index);
        int before = writes;
        var errors = new List<double>(); var options = new List<double>();
        var process = Process.GetCurrentProcess(); TimeSpan cpu = process.TotalProcessorTime;
        var all = Stopwatch.StartNew();
        for (int i = 0; i < 200; i++)
        {
            var clock = Stopwatch.StartNew(); setError.Invoke(library, new object[] { id, "Missing synthetic source" });
            errors.Add(clock.Elapsed.TotalMilliseconds);
            clock.Restart(); setOptions.Invoke(library, new object[] { repeat, true });
            options.Add(clock.Elapsed.TotalMilliseconds);
        }
        if (original != Hash(index)) throw new InvalidDataException("Unchanged notifications changed index contents.");
        Save(Path.Combine(output, "playlist.json"), new {
            native_windows = true, application_sha256 = Hash(app), version = assembly.GetName().Version.ToString(),
            entries = 100, unchanged_notifications = 400, actual_index_write_calls = writes - before,
            logical_index_payload_bytes_written = new FileInfo(index).Length * (writes - before),
            elapsed_ms = all.Elapsed.TotalMilliseconds, cpu_ms = (process.TotalProcessorTime - cpu).TotalMilliseconds,
            repeated_error = Summary(errors), repeated_options = Summary(options), errors_ms = errors, options_ms = options,
            index_content_preserved = true,
            scope = "Real production persistence on a synthetic 100-song playlist; unchanged notifications only. Logical index payload is not total physical disk traffic."
        });
    }

    private static void Startup(string runtime, string output)
    {
        string app = Path.Combine(runtime, AppName), profile = Path.Combine(output, "profile");
        Directory.CreateDirectory(profile);
        var variables = new Dictionary<string, string> {
            { "PIANINO_PROFILE_ROOT", "root" }, { "PIANINO_SETTINGS_PROFILE", "settings" },
            { "PIANINO_PLAYLIST_PROFILE", "playlist" }, { "PIANINO_BROWSER_PROFILE", "browser" },
            { "PIANINO_LOGS_PROFILE", "logs" }, { "PIANINO_LEGACY_SONGS", "empty-legacy" } };
        foreach (var item in variables) Directory.CreateDirectory(Path.Combine(profile, item.Value));
        string updates = Path.Combine(profile, "settings", "updates"); Directory.CreateDirectory(updates);
        File.WriteAllText(Path.Combine(updates, "channel.json"), "{\"SchemaVersion\":1,\"Mode\":2,\"ChannelOrigin\":\"official\"}");
        var records = new List<object>(); var times = new List<double>();
        for (int i = 0; i < 11; i++)
        {
            var start = new ProcessStartInfo(app) { WorkingDirectory = runtime, UseShellExecute = false };
            foreach (var item in variables) start.EnvironmentVariables[item.Key] = Path.Combine(profile, item.Value);
            start.EnvironmentVariables["PIANINO_OFFLINE_METADATA"] = "1";
            var clock = Stopwatch.StartNew();
            using (var process = Process.Start(start))
            {
                double noticeAt = -1, acceptedAt = -1, readyAt = -1;
                uint dpi = 0; IntPtr main = IntPtr.Zero;
                try
                {
                    while (readyAt < 0 && clock.Elapsed.TotalSeconds < 60)
                    {
                        if (process.HasExited) throw new InvalidOperationException("Owned app exited before readiness: " + process.ExitCode);
                        foreach (var window in Windows(process.Id))
                        {
                            string title = Title(window);
                            if (title == "Pianino Studio — предупреждение об использовании" && acceptedAt < 0)
                            {
                                if (noticeAt < 0) noticeAt = clock.Elapsed.TotalMilliseconds;
                                IntPtr ok = FindOwnedNoticeButton(window, process.Id), response;
                                // The native MB_OK dialog need not expose control ID 1.
                                // Wait for its actual owned, visible OK button and
                                // send the normal bounded click, as in upgrade tests.
                                if (ok != IntPtr.Zero && SendMessageTimeout(ok, 0x00F5, IntPtr.Zero, IntPtr.Zero, 2, 250, out response) != IntPtr.Zero)
                                    acceptedAt = clock.Elapsed.TotalMilliseconds;
                            }
                            else if (title == "Pianino Studio" && acceptedAt >= 0)
                            {
                                IntPtr response;
                                if (SendMessageTimeout(window, 0, IntPtr.Zero, IntPtr.Zero, 2, 1000, out response) != IntPtr.Zero)
                                { main = window; readyAt = clock.Elapsed.TotalMilliseconds; dpi = GetDpiForWindow(window); break; }
                            }
                            else if (title == "Pianino Studio — ошибка приложения")
                                throw new InvalidOperationException("The owned application showed a fatal error.");
                        }
                        if (readyAt < 0) Thread.Sleep(20);
                    }
                    if (readyAt < 0 || main == IntPtr.Zero || dpi == 0) throw new TimeoutException("Owned app never became ready.");
                    process.Refresh(); long bytes = process.WorkingSet64; int handles = process.HandleCount;
                    double measured = readyAt - (acceptedAt - noticeAt);
                    if (i > 0) times.Add(measured);
                    PostMessage(main, 0x0010, IntPtr.Zero, IntPtr.Zero);
                    if (!process.WaitForExit(20000) || process.ExitCode != 0) throw new InvalidOperationException("Owned app failed normal shutdown.");
                    records.Add(new { launch = i, first_profile_launch = i == 0, notice_ms = noticeAt, accepted_ms = acceptedAt,
                        ready_ms = readyAt, process_to_ready_excluding_notice_wait_ms = measured, after_notice_ms = readyAt - acceptedAt,
                        actual_window_dpi = dpi, working_set_bytes = bytes, handles = handles, normal_shutdown = true });
                }
                finally { if (!process.HasExited) { process.Kill(); process.WaitForExit(5000); } }
            }
        }
        Save(Path.Combine(output, "startup.json"), new { native_windows = true, application_sha256 = Hash(app),
            version = AssemblyName.GetAssemblyName(app).Version.ToString(), os = Environment.OSVersion.ToString(),
            cpu_count = Environment.ProcessorCount, warm_starts = Summary(times), records = records,
            scope = "Actual application EXE, owned startup warning acknowledged, visible responsive main window, normal exit. One first-profile run and 10 warm-filesystem starts. 20 ms polling; no cold-cache claim."
        });
    }

    private static IEnumerable<IntPtr> Windows(int process)
    {
        var result = new List<IntPtr>();
        EnumWindows((window, data) => { uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner == process && IsWindowVisible(window)) result.Add(window); return true; }, IntPtr.Zero);
        return result;
    }
    private static IntPtr FindOwnedNoticeButton(IntPtr dialog, int process)
    {
        var matches = new List<IntPtr>();
        EnumChildWindows(dialog, (child, data) => {
            uint owner; GetWindowThreadProcessId(child, out owner);
            var kind = new StringBuilder(128); GetClassName(child, kind, kind.Capacity);
            string caption = Title(child).Replace("&", string.Empty).Trim();
            if (owner == process && IsChild(dialog, child) && IsWindowVisible(child) && IsWindowEnabled(child)
                && kind.ToString() == "Button" && (string.Equals(caption, "OK", StringComparison.OrdinalIgnoreCase)
                    || string.Equals(caption, "ОК", StringComparison.OrdinalIgnoreCase))) matches.Add(child);
            return true;
        }, IntPtr.Zero);
        return matches.Count == 1 ? matches[0] : IntPtr.Zero;
    }
    private static string Title(IntPtr window) { var text = new StringBuilder(512); GetWindowText(window, text, text.Capacity); return text.ToString(); }
    private static object Summary(List<double> values) { var sorted = values.OrderBy(x => x).ToArray(); return new {
        count = sorted.Length, median_ms = (sorted[(sorted.Length - 1) / 2] + sorted[sorted.Length / 2]) / 2,
        p95_ms = sorted[(int)Math.Ceiling(sorted.Length * .95) - 1], min_ms = sorted[0], max_ms = sorted[sorted.Length - 1] }; }
    private static string Hash(string path) { using (var h = SHA256.Create()) using (var file = File.OpenRead(path)) return BitConverter.ToString(h.ComputeHash(file)).Replace("-", "").ToLowerInvariant(); }
    private static void Save(string path, object value) { File.WriteAllText(path, Json.Serialize(value), new UTF8Encoding(false)); }
}
