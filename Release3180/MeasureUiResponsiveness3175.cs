using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

// Test-only executable: actual main window beside the production model worker.
// It neither changes the production application nor sends keyboard/audio input.
public static class MeasureUiResponsiveness3175
{
    private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.NonPublic;
    private const BindingFlags Static = BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic;
    public sealed class Sample { public string phase; public double milliseconds; }
    private static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 16 * 1024 * 1024 };

    [STAThread]
    public static int Main(string[] args)
    {
        if (Environment.OSVersion.Platform != PlatformID.Win32NT || args.Length != 4)
            throw new ArgumentException("Native Windows required: output profile analysis-marker stop-marker.");
        var started = Stopwatch.StartNew();
        string output = Path.GetFullPath(args[0]), profile = Path.GetFullPath(args[1]);
        if (Directory.Exists(output) || Directory.Exists(profile)) throw new IOException("Use new isolated directories.");
        Directory.CreateDirectory(output); Directory.CreateDirectory(profile);
        var variables = new Dictionary<string, string> {
            { "PIANINO_PROFILE_ROOT", "root" }, { "PIANINO_SETTINGS_PROFILE", "settings" },
            { "PIANINO_PLAYLIST_PROFILE", "playlist" }, { "PIANINO_BROWSER_PROFILE", "browser" },
            { "PIANINO_LOGS_PROFILE", "logs" }, { "PIANINO_LEGACY_SONGS", "empty-legacy" } };
        foreach (var item in variables)
        {
            string path = Path.Combine(profile, item.Value); Directory.CreateDirectory(path);
            Environment.SetEnvironmentVariable(item.Key, path);
        }
        Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
        string settings = Path.Combine(profile, "settings");
        Directory.CreateDirectory(Path.Combine(settings, "updates"));
        File.WriteAllText(Path.Combine(settings, "updates/channel.json"), "{\"SchemaVersion\":1,\"Mode\":2,\"ChannelOrigin\":\"official\"}");
        var app = Assembly.LoadFrom(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Tower Unite Instrument Autoplayer.exe"));
        app.GetType("Tower_Unite_Instrument_Autoplayer.Core.WorkspaceStorage", true)
            .GetMethod("Initialize", Static, null, new[] { typeof(string) }, null)
            .Invoke(null, new object[] { AppDomain.CurrentDomain.BaseDirectory });
        var type = app.GetType("Tower_Unite_Instrument_Autoplayer.GUI.GraphicalUserInterface", true);
        foreach (string field in new[] { "BackgroundPrefetchDefault", "CatalogPersistenceDefault" })
            type.GetField(field, Static).SetValue(null, false);
        Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        var failures = new List<string>(); var samples = new List<Sample>();
        int pending = 0; bool ready = false; long shownMs = -1; float dpiX = 0, dpiY = 0;
        using (var form = (Form)Activator.CreateInstance(type))
        using (var stop = new System.Windows.Forms.Timer { Interval = 100 })
        {
            foreach (string name in new[] { "gkh", "automaticUpdates" })
            {
                var disposable = type.GetField(name, Instance).GetValue(form) as IDisposable;
                if (disposable != null) disposable.Dispose();
            }
            type.GetField("onlineAutomaticEnabled", Instance).SetValue(form, false);
            ((System.Windows.Forms.Timer)type.GetField("diagnosticTimer", Instance).GetValue(form)).Stop();
            form.ClientSize = new Size(1008, 720);
            Action close = () => { type.GetField("closeReady", Instance).SetValue(form, true); form.Close(); };
            Application.ThreadException += (sender, error) => { failures.Add(error.Exception.ToString()); close(); };
            using (var sampler = new System.Threading.Timer(state =>
            {
                if (!Volatile.Read(ref ready) || Interlocked.CompareExchange(ref pending, 1, 0) != 0) return;
                long enqueued = Stopwatch.GetTimestamp();
                string phase = File.Exists(args[2]) ? "analysis" : "baseline";
                try
                {
                    form.BeginInvoke((Action)(() =>
                    {
                        samples.Add(new Sample { phase = phase,
                            milliseconds = (Stopwatch.GetTimestamp() - enqueued) * 1000.0 / Stopwatch.Frequency });
                        Interlocked.Exchange(ref pending, 0);
                    }));
                }
                catch (InvalidOperationException) { Interlocked.Exchange(ref pending, 0); }
            }, null, Timeout.Infinite, Timeout.Infinite))
            {
                form.Shown += (sender, e) =>
                {
                    form.BeginInvoke((Action)(() =>
                    {
                        form.Refresh(); shownMs = started.ElapsedMilliseconds;
                        using (var graphics = form.CreateGraphics()) { dpiX = graphics.DpiX; dpiY = graphics.DpiY; }
                        Volatile.Write(ref ready, true); sampler.Change(0, 50); stop.Start();
                        Save(Path.Combine(output, "ready.json"), new { native_windows = true, entry_to_ready_ms = shownMs,
                            graphics_dpi_x = dpiX, graphics_dpi_y = dpiY, process_id = Process.GetCurrentProcess().Id });
                    }));
                };
                stop.Tick += (sender, e) =>
                {
                    if (File.Exists(args[3])) close();
                    else if (started.Elapsed > TimeSpan.FromMinutes(10)) { failures.Add("Owned probe deadline expired."); close(); }
                };
                Application.Run(form); Volatile.Write(ref ready, false); sampler.Change(Timeout.Infinite, Timeout.Infinite);
            }
        }
        var summaries = samples.GroupBy(sample => sample.phase).ToDictionary(group => group.Key, group =>
        {
            double[] values = group.Select(sample => sample.milliseconds).OrderBy(value => value).ToArray();
            return new { samples = values.Length, mean_ms = values.Average(), p95_ms = values[(int)Math.Ceiling(values.Length * .95) - 1],
                maximum_ms = values.Last(), above_100ms = values.Count(value => value > 100), above_250ms = values.Count(value => value > 250) };
        });
        bool passed = failures.Count == 0 && summaries.ContainsKey("analysis") && summaries["analysis"].samples >= 10;
        Save(Path.Combine(output, "responsiveness.json"), new { native_windows = true, passed = passed,
            entry_to_ready_ms = shownMs, graphics_dpi_x = dpiX, graphics_dpi_y = dpiY,
            total_seconds = started.Elapsed.TotalSeconds, phases = summaries, samples = samples, failures = failures,
            scope = "Fresh isolated process; warm runner filesystem. Actual main window message dispatch beside real Dettato CPU inference in its separate worker. No live game or audio-device measurement; queue-progress rendering is covered by the separate native regression." });
        Console.WriteLine("UI_RESPONSE " + Json.Serialize(summaries));
        return passed ? 0 : 1;
    }

    private static void Save(string path, object value)
    {
        File.WriteAllText(path + ".tmp", Json.Serialize(value)); File.Move(path + ".tmp", path);
    }
}

