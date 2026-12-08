using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Tower_Unite_Instrument_Autoplayer.GUI;

// A single controlled A/B observation, using unchanged production and fixture
// assemblies. No original gate is repeated and no game/input/audio is started.
internal static class NativeNumericRebindProbe3180
{
    private const BindingFlags Instance = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
    private const BindingFlags Static = BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic;
    private static readonly Assembly App = typeof(GraphicalUserInterface).Assembly;
    private static readonly Type Player = App.GetType("Tower_Unite_Instrument_Autoplayer.Core.Autoplayer", true);
    private static Assembly tests;

    [STAThread]
    private static int Main(string[] args)
    {
        if (args.Length != 1) return 2;
        string root = Path.GetFullPath(args[0]);
        if (!Directory.Exists(root) || Directory.EnumerateFileSystemEntries(root).Any()) return 2;
        var report = new Dictionary<string, object> {
            { "schema", "pianino-numeric-rebind-probe3180-v1" }, { "status", "ERROR" },
            { "scope", "Controlled UI rebind invariant only; it does not identify the historical native08 fields or claim a release fix." }
        };
        int code = 1;
        try
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            tests = Assembly.LoadFrom(Path.Combine(Path.GetDirectoryName(App.Location), "Pianino.RegressionTests.exe"));
            report["runtimeVersion"] = Environment.Version.ToString();
            report["winformsFileVersion"] = System.Diagnostics.FileVersionInfo.GetVersionInfo(typeof(NumericUpDown).Assembly.Location).FileVersion;
            report["applicationSha256"] = Hash(File.ReadAllBytes(App.Location));
            report["testsSha256"] = Hash(File.ReadAllBytes(tests.Location));
            var control = RunCase(Path.Combine(root, "A"), false);
            report["A"] = control;
            var pending = RunCase(Path.Combine(root, "B"), true);
            report["B"] = pending;
            bool complete = (bool)control["completed"] && (bool)pending["completed"];
            bool unchangedControl = complete && (bool)control["documentUnchanged"];
            report["status"] = !complete ? "INCOMPLETE" : !unchangedControl ? "CONTROL_CHANGED"
                : (bool)pending["documentUnchanged"] ? "OBSERVED_NO_DOCUMENT_MUTATION" : "OBSERVED_DOCUMENT_MUTATION";
            code = complete && unchangedControl ? 0 : 2;
        }
        catch (Exception error) { report["errorType"] = Unwrap(error).GetType().FullName; }
        File.WriteAllText(Path.Combine(root, "report.json"), Json(report), new UTF8Encoding(false));
        Console.WriteLine("NUMERIC_REBIND_PROBE status=" + report["status"]);
        return code;
    }

    private static Dictionary<string, object> RunCase(string profile, bool pendingEdit)
    {
        var result = new Dictionary<string, object> { { "pendingEditCase", pendingEdit }, { "completed", false } };
        var events = new List<object>();
        result["valueChangedEvents"] = events;
        Directory.CreateDirectory(profile);
        string[] variables = { "PIANINO_PROFILE_ROOT", "PIANINO_SETTINGS_PROFILE", "PIANINO_PLAYLIST_PROFILE", "PIANINO_BROWSER_PROFILE", "PIANINO_LOGS_PROFILE" };
        for (int index = 0; index < variables.Length; index++)
            Environment.SetEnvironmentVariable(variables[index], index == 0 ? profile : Path.Combine(profile, "profile-" + index));
        Environment.SetEnvironmentVariable("PIANINO_OFFLINE_METADATA", "1");
        App.GetType("Tower_Unite_Instrument_Autoplayer.Core.WorkspaceStorage", true).GetField("current", Static).SetValue(null, null);
        typeof(GraphicalUserInterface).GetField("BackgroundPrefetchDefault", Static).SetValue(null, false);
        typeof(GraphicalUserInterface).GetField("CatalogPersistenceDefault", Static).SetValue(null, false);
        DisableUpdates();
        Type settingsType = App.GetType("Tower_Unite_Instrument_Autoplayer.Properties.Settings", true);
        object settings = settingsType.GetProperty("Default", Static).GetValue(null, null);
        string settingsFile = Path.Combine(profile, "profile-1", "settings.json");
        settingsType.GetMethod("UseIsolatedProfile", Instance).Invoke(settings, new object[] { settingsFile, App.GetName().Version });
        object provider = settingsType.GetField("isolatedProfileProvider", Instance).GetValue(settings);
        Require(string.Equals((string)Raw(provider, "FilePath"), Path.GetFullPath(settingsFile), StringComparison.OrdinalIgnoreCase),
            "Settings provider is not bound to the current owned case");
        result["isolatedProfileBound"] = true;
        foreach (var entry in new Dictionary<string, object> {
            { "DraftNotation", "" }, { "AutoTuneKeyboard", true }, { "KeyboardMode", "PreserveTempo" }, { "TempoChangesExplicitlyAllowed", false } })
            settingsType.GetProperty(entry.Key, Instance).SetValue(settings, entry.Value, null);
        settingsType.GetMethod("Save", Instance).Invoke(settings, null);
        object sink = Activator.CreateInstance(tests.GetType("KeyboardArrangement3175GuiRegressionTests+NoInput", true), true);
        Player.GetProperty("KeyboardSink", Static).SetValue(null, sink, null);

        GraphicalUserInterface main = null;
        NumericUpDown hold = null, chord = null;
        EventHandler holdHandler = null, chordHandler = null;
        try
        {
            main = new GraphicalUserInterface();
            ((IDisposable)Field(main, "gkh")).Dispose();
            ((IDisposable)Field(main, "automaticUpdates")).Dispose();
            Set(main, "onlineAutomaticEnabled", false);
            ((System.Windows.Forms.Timer)Field(main, "diagnosticTimer")).Stop();
            main.Shown += (sender, args) => main.BeginInvoke((MethodInvoker)(() =>
            {
                try
                {
                    InvokePlayer("RestoreDocument", Fixture("KeyboardArrangement3175GuiRegressionTests", "Fixture"));
                    Player.GetProperty("AutoTuneKeyboard", Static).SetValue(null, true, null);
                    var mode = Player.GetProperty("KeyboardMode", Static);
                    mode.SetValue(null, Enum.Parse(mode.PropertyType, "PreserveTempo"), null);
                    main.UpdateEverything();
                    for (int pass = 0; pass < 4; pass++) { main.PerformLayout(); Application.DoEvents(); }
                    Set(main, "editorDirty", false); Set(main, "editorHasError", false);
                    hold = (NumericUpDown)Field(main, "SingleKeyHoldBox");
                    chord = (NumericUpDown)Field(main, "ChordDelayBox");
                    var holdEdit = hold.Controls.OfType<TextBox>().Single();
                    var chordEdit = chord.Controls.OfType<TextBox>().Single();
                    if (pendingEdit) { holdEdit.Text = "025"; chordEdit.Text = "08"; }
                    result["stagedUi"] = Ui(main, hold, chord);
                    RequireStagedUi(hold, chord, pendingEdit);

                    holdHandler = (s, e) => RecordEvent(events, main, hold, chord, "SingleKeyHoldBox");
                    chordHandler = (s, e) => RecordEvent(events, main, hold, chord, "ChordDelayBox");
                    hold.ValueChanged += holdHandler; chord.ValueChanged += chordHandler;
                    InvokePlayer("RestoreDocument", Fixture("KeyboardPreparation3178RegressionTests", "DenseFixture"));
                    object before = InvokePlayer("CaptureDocument");
                    Require((int)before.GetType().GetProperty("SingleKeyHoldMs").GetValue(before, null) == 20
                        && (int)before.GetType().GetProperty("ChordInternalDelayMs").GetValue(before, null) == 2, "Dense fixture precondition failed");
                    string beforeJson = Json(before);
                    result["beforeDocumentJson"] = beforeJson;
                    result["beforeDocumentSha256"] = Hash(Encoding.UTF8.GetBytes(beforeJson));
                    result["beforeUi"] = Ui(main, hold, chord);
                    result["beforeRevision"] = Revision();
                    RequireStagedUi(hold, chord, pendingEdit);
                    // Critical region: exactly one production update; no message
                    // pumping, Value getter, delay, retry or other form action.
                    main.UpdateEverything();
                    string afterJson = Json(InvokePlayer("CaptureDocument"));
                    result["afterDocumentJson"] = afterJson;
                    result["afterDocumentSha256"] = Hash(Encoding.UTF8.GetBytes(afterJson));
                    result["afterUi"] = Ui(main, hold, chord);
                    result["afterRevision"] = Revision();
                    result["documentUnchanged"] = beforeJson == afterJson;
                    result["valueChangedEvents"] = events;
                    result["fakeKeyboardCalls"] = Raw(sink, "Calls");
                    Require((int)Raw(sink, "Calls") == 0, "Unexpected keyboard sink call");
                    result["completed"] = true;
                }
                catch (Exception error) { result["errorType"] = Unwrap(error).GetType().FullName; result["error"] = Unwrap(error).Message; }
                finally
                {
                    if (hold != null && holdHandler != null) hold.ValueChanged -= holdHandler;
                    if (chord != null && chordHandler != null) chord.ValueChanged -= chordHandler;
                    Set(main, "editorDirty", false); Set(main, "editorHasError", false);
                    main.Close();
                }
            }));
            Application.Run(main);
        }
        finally { if (main != null) main.Dispose(); }
        return result;
    }

    private static void RecordEvent(List<object> events, GraphicalUserInterface main, NumericUpDown hold, NumericUpDown chord, string name)
    {
        Require(events.Count < 64, "Unexpected unbounded ValueChanged recursion");
        events.Add(new { control = name, revision = Revision(), ui = Ui(main, hold, chord),
            documentJson = Json(InvokePlayer("CaptureDocument")), stack = Environment.StackTrace });
    }

    private static object Ui(GraphicalUserInterface main, NumericUpDown hold, NumericUpDown chord)
    {
        return new { isLoading = Field(main, "isLoading"), hold = Numeric(hold), chord = Numeric(chord) };
    }
    private static object Numeric(NumericUpDown value)
    { return new { rawValue = Raw(value, "currentValue", "_currentValue"), rawUserEdit = Raw(value, "userEdit", "_userEdit"), childText = value.Controls.OfType<TextBox>().Single().Text }; }
    private static void RequireStagedUi(NumericUpDown hold, NumericUpDown chord, bool pending)
    {
        Require((decimal)Raw(hold, "currentValue", "_currentValue") == 25 && (decimal)Raw(chord, "currentValue", "_currentValue") == 8
            && (bool)Raw(hold, "userEdit", "_userEdit") == pending && (bool)Raw(chord, "userEdit", "_userEdit") == pending
            && hold.Controls.OfType<TextBox>().Single().Text == (pending ? "025" : "25")
            && chord.Controls.OfType<TextBox>().Single().Text == (pending ? "08" : "8"), "Staging precondition failed");
    }
    private static object Revision() { return Player.GetProperty("CurrentDocumentRevision", Static).GetValue(null, null); }
    private static object Fixture(string type, string method) { return tests.GetType(type, true).GetMethod(method, Static).Invoke(null, null); }
    private static object InvokePlayer(string method, params object[] args) { return Player.GetMethod(method, Static).Invoke(null, args); }
    private static object Field(object target, string name) { return target.GetType().GetField(name, Instance).GetValue(target); }
    private static void Set(object target, string name, object value) { target.GetType().GetField(name, Instance).SetValue(target, value); }
    private static object Raw(object target, params string[] names)
    {
        for (Type type = target.GetType(); type != null; type = type.BaseType)
            foreach (string name in names)
            {
                var field = type.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.DeclaredOnly);
                if (field != null) return field.GetValue(target);
            }
        throw new InvalidOperationException("Required raw field unavailable: " + string.Join("/", names));
    }
    private static void DisableUpdates()
    {
        var type = App.GetType("Tower_Unite_Instrument_Autoplayer.Core.Updates.AutomaticUpdateSettings", true);
        var create = type.GetMethod("CreateOfficial", Static);
        var settings = create.Invoke(null, new[] { Enum.Parse(create.GetParameters()[0].ParameterType, "Off") });
        var launcher = App.GetType("Tower_Unite_Instrument_Autoplayer.Core.Updates.UpdateLauncher", true);
        var directory = launcher.GetProperty("WorkDirectory", Static).GetValue(null, null);
        type.GetMethod("Save", Instance).Invoke(settings, new[] { directory });
    }
    private static void Require(bool condition, string message) { if (!condition) throw new InvalidOperationException(message); }
    private static Exception Unwrap(Exception error) { return error is TargetInvocationException && error.InnerException != null ? error.InnerException : error; }
    private static string Json(object value) { return new JavaScriptSerializer { MaxJsonLength = 64 * 1024 * 1024 }.Serialize(value); }
    private static string Hash(byte[] bytes) { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(bytes)).Replace("-", "").ToLowerInvariant(); }
}
