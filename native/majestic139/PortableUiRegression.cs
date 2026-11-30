using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

// Runs only synthetic UI transitions. No decoder, update request, game, real
// source directory or installation is started by this harness.
internal static class PortableUiRegression
{
    const BindingFlags Instance = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer();
    static readonly List<string> Passed = new List<string>();
    static readonly List<string> Failed = new List<string>();
    static Type WindowType;
    static Form Window;
    static string Screenshots;

    static object Field(string name) { return WindowType.GetField(name, Instance).GetValue(Window); }
    static T Control<T>(string name) where T : Control { return (T)Field(name); }
    static void Set(string name, object value) { WindowType.GetField(name, Instance).SetValue(Window, value); }
    static object Call(string name, params object[] values)
    {
        try { return WindowType.GetMethod(name, Instance).Invoke(Window, values); }
        catch (TargetInvocationException error) { throw error.InnerException; }
    }
    static string SelectedMode { get { return (string)WindowType.GetProperty("SelectedMode", Instance).GetValue(Window, null); } }
    static void Require(bool condition, string message) { if (!condition) throw new InvalidOperationException(message); }
    static void Check(string name, Action run)
    {
        try { run(); Passed.Add(name); }
        catch (Exception error) { Failed.Add(name + ": " + error.Message); }
    }
    static void Pump() { Window.PerformLayout(); Application.DoEvents(); Window.PerformLayout(); Application.DoEvents(); }
    static void Frame(object frame) { Call("Receive", Json.Serialize(frame)); }
    static object Done(string warning = "")
    {
        return new { stage = "done", mode = "mods", groups = 3, files = 25, bytes = 4096,
            fallback = 0, total = 3, errors = 0, warnings = 1, incomplete = 1, archivesWithFindings = 1, reused = 2, modsWarning = warning };
    }
    static void Screenshot(string name)
    {
        if (String.IsNullOrEmpty(Screenshots)) return;
        Pump();
        using (var bitmap = new Bitmap(Window.Width, Window.Height))
        {
            Window.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
            bitmap.Save(Path.Combine(Screenshots, name + ".png"), ImageFormat.Png);
        }
    }
    static void CheckLayout(Control parent)
    {
        var children = parent.Controls.Cast<Control>().Where(child => child.Visible).ToArray();
        foreach (Control child in children)
        {
            // Scroll containers may be larger than their current viewport; the
            // displayed child still has to fit in its scrollable content area.
            var client = parent.DisplayRectangle;
            var bounds = child.Bounds;
            Require(bounds.Width > 0 && bounds.Height > 0, "Empty control: " + child.GetType().Name + " / " + child.Text);
            Require(bounds.Left >= client.Left - 2 && bounds.Top >= client.Top - 2
                && bounds.Right <= client.Right + 2 && bounds.Bottom <= client.Bottom + 2,
                "Clipped control: " + child.GetType().Name + " / " + child.Text + " " + bounds + " in " + client);
            var button = child as Button;
            if (button != null)
            {
                Size text = TextRenderer.MeasureText(button.Text, button.Font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding);
                Require(button.ClientSize.Width >= text.Width + 8 && button.ClientSize.Height >= text.Height + 4,
                    "Button text does not fit: " + button.Text);
            }
            CheckLayout(child);
        }
        if (!(parent is TableLayoutPanel) && !(parent is FlowLayoutPanel)) return;
        for (int i = 0; i < children.Length; i++)
            for (int j = i + 1; j < children.Length; j++)
                Require(!children[i].Bounds.IntersectsWith(children[j].Bounds),
                    "Overlapping controls: " + children[i].Text + " / " + children[j].Text);
    }

    static object SelectionModel(Assembly assembly, bool previousChoice)
    {
        var modelType = assembly.GetType("CacheAnalysisReport", true);
        var itemType = assembly.GetType("CacheResourceItem", true);
        object report = Activator.CreateInstance(modelType, true);
        var rows = (System.Collections.IList)modelType.GetField("Resources").GetValue(report);
        string[] ids = { "aa", "bb", "cc", "dd" };
        string[] names = { "Транспорт", "Интерфейс", "Одежда", "Недоступная папка" };
        string[] states = { "changed", "new", "unchanged", "unavailable" };
        for (int i = 0; i < ids.Length; i++)
        {
            object item = Activator.CreateInstance(itemType, true);
            foreach (var pair in new Dictionary<string,object> {
                {"Id",ids[i]}, {"DisplayName",names[i]}, {"DirectoryName","folder_"+ids[i]}, {"NameBasis","fixture"},
                {"NameState","resolved"}, {"SourceState",i==3 ? "removed" : "baseline"}, {"OutputState",i==3 ? "unavailable" : "ready"},
                {"UpdateState",states[i]}, {"Selectable",i!=3}, {"Message",i==3 ? "Исходный пакет недоступен." : ""},
                {"FileCount",12L}, {"Bytes",4096L}
            }) itemType.GetField(pair.Key).SetValue(item,pair.Value);
            rows.Add(item);
        }
        if (previousChoice) ((System.Collections.IList)modelType.GetField("SelectedGroups").GetValue(report)).Add("cc");
        return report;
    }

    static Button FindButton(Control parent, string caption)
    {
        foreach (Control child in parent.Controls)
        {
            var button = child as Button;
            if (button != null && button.Text == caption) return button;
            button = FindButton(child, caption);
            if (button != null) return button;
        }
        return null;
    }

    static string[] Choice(Form chooser)
    {
        return (string[])chooser.GetType().GetProperty("SelectedGroups").GetValue(chooser,null);
    }

    static void ScreenshotForm(Form form, string name)
    {
        if (String.IsNullOrEmpty(Screenshots)) return;
        using (var bitmap = new Bitmap(form.Width,form.Height))
        {
            form.DrawToBitmap(bitmap,new Rectangle(Point.Empty,bitmap.Size));
            bitmap.Save(Path.Combine(Screenshots,name+".png"),ImageFormat.Png);
        }
    }

    static void CheckSelectionWindow(Assembly assembly)
    {
        Type type = assembly.GetType("CacheSelectionWindow",true);
        using (var chooser = (Form)Activator.CreateInstance(type,new[] {SelectionModel(assembly,false)}))
        {
            chooser.Show(Window); Application.DoEvents(); chooser.PerformLayout(); Application.DoEvents();
            var search = (TextBox)type.GetField("search",Instance).GetValue(chooser);
            var grid = (DataGridView)type.GetField("files",Instance).GetValue(chooser);
            var extract = (Button)type.GetField("extract",Instance).GetValue(chooser);
            Check("selection-default-includes-only-available-new-and-changed", () => {
                Require(Choice(chooser).OrderBy(x=>x).SequenceEqual(new[] {"aa","bb"}) && grid.RowCount==4 && extract.Enabled,
                    "Initial choice includes unchanged/unavailable packages or lost pending packages.");
            });
            Check("selection-filter-retains-hidden-checkboxes", () => {
                search.Text = "ТРАНСПОРТ"; Application.DoEvents();
                Require(grid.RowCount==1 && Choice(chooser).Length==2,"Filtering changed the underlying selection.");
                grid.Rows[0].Cells[0].Value=false; Application.DoEvents();
                Require(Choice(chooser).SequenceEqual(new[] {"bb"}),"Checkbox edit lost hidden selections or used the wrong row identity.");
            });
            Check("selection-bulk-actions-have-explicit-scope-and-never-select-unavailable", () => {
                FindButton(chooser,"Выбрать все").PerformClick(); Application.DoEvents();
                Require(Choice(chooser).Length==3 && !Choice(chooser).Contains("dd"),"Select all ignored filtering scope or selected unavailable resource.");
                FindButton(chooser,"Снять выбор").PerformClick(); Application.DoEvents();
                Require(Choice(chooser).Length==0 && !extract.Enabled,"Empty selection can start extraction.");
                FindButton(chooser,"Новые и изменённые").PerformClick(); Application.DoEvents();
                Require(Choice(chooser).OrderBy(x=>x).SequenceEqual(new[] {"aa","bb"}) && extract.Enabled,"Pending selection action failed.");
                search.Text="нет такого имени"; Application.DoEvents();
                Require(grid.RowCount==0 && Choice(chooser).Length==2,"Empty filter destroyed the selected resources.");
                search.Text=""; Application.DoEvents();
            });
            Check("selection-window-default-and-minimum-layout", () => {
                chooser.PerformLayout(); Application.DoEvents(); CheckLayout(chooser); ScreenshotForm(chooser,"ui-selection");
                chooser.Size=chooser.MinimumSize; chooser.PerformLayout(); Application.DoEvents(); CheckLayout(chooser); ScreenshotForm(chooser,"ui-selection-small");
            });
            Check("selection-window-large-font-layout", () => {
                chooser.ClientSize=new Size(1100,850); chooser.Font=new Font(chooser.Font.FontFamily,15F);
                chooser.PerformLayout(); Application.DoEvents(); CheckLayout(chooser); ScreenshotForm(chooser,"ui-selection-large-font");
            });
            chooser.Close();
        }
        using (var chooser = (Form)Activator.CreateInstance(type,new[] {SelectionModel(assembly,true)}))
        {
            chooser.Show(Window); Application.DoEvents();
            Check("selection-restores-last-choice-and-pending-action-remains-available", () => {
                Require(Choice(chooser).SequenceEqual(new[] {"cc"}),"Last saved selection was not restored.");
                FindButton(chooser,"Новые и изменённые").PerformClick(); Application.DoEvents();
                Require(Choice(chooser).OrderBy(x=>x).SequenceEqual(new[] {"aa","bb"}),"Previous selection prevented choosing pending changes.");
            });
            chooser.Close();
        }
    }

    [STAThread]
    static int Main(string[] arguments)
    {
        Console.OutputEncoding = new UTF8Encoding(false);
        try
        {
            Require(arguments.Length == 1 || arguments.Length == 2, "Usage: PortableUiRegression.exe app.exe [screenshots-directory]");
            var assembly = Assembly.LoadFrom(Path.GetFullPath(arguments[0]));
            WindowType = assembly.GetType("Portable+Window", true);
            if (arguments.Length == 2)
            {
                Screenshots = Path.GetFullPath(arguments[1]);
                Directory.CreateDirectory(Screenshots);
            }
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (Window = (Form)Activator.CreateInstance(WindowType, Instance, null, new object[] { true }, null))
            {
                // Suppress all Shown discovery/network work before opening the
                // form. Return to ordinary UI state once Shown has completed.
                Set("verifyMode", "ui-self-test");
                Window.Show();
                Pump();
                Set("verifyMode", null);
                Call("UpdateActions");
                var tabs = Control<TabControl>("tabs");
                var modes = Control<ComboBox>("mode");
                var status = Control<TextBox>("status");
                Check("independent-cache-cef-and-mods-tabs", () => {
                    Require(tabs.TabPages.Count == 2 && tabs.TabPages[0].Text == "Кеш" && tabs.TabPages[1].Text == "Моды", "Wrong tabs.");
                    Control<TextBox>("source").Text = @"C:\Игры\Маджестик\cache";
                    tabs.SelectedIndex = 0; modes.SelectedIndex = 1;
                    Require(SelectedMode == "cef" && !Control<TextBox>("keys").Enabled, "CEF mode/key state.");
                    tabs.SelectedIndex = 1;
                    Require(SelectedMode == "mods" && Control<TextBox>("keys").Enabled, "Mods mode/key state.");
                    tabs.SelectedIndex = 0;
                    Require(SelectedMode == "cef" && Control<TextBox>("source").Text == @"C:\Игры\Маджестик\cache", "Cache choices were lost.");
                    modes.SelectedIndex = 0;
                    Require(SelectedMode == "all", "Full-cache mode was lost.");
                });
                Check("selected-mode-exposes-analysis-before-extraction", () => {
                    tabs.SelectedIndex=0; modes.SelectedIndex=2; Call("UpdateActions");
                    Require(SelectedMode=="selected" && Control<Button>("start").Text.Contains("Анализировать")
                        && Control<TextBox>("keys").Enabled && Control<Label>("hint").Text.Contains("MajesticSelected"),"Selected mode flow or independent output is missing.");
                    Set("completed",false); Set("extractionComplete",false);
                    Frame(new {stage="analysis-ready",mode="analyze",schema=1,analysisId="ui-analysis",catalogPath="owned.json",catalogSHA256=new string('a',64),groups=4});
                    Require((bool)Field("analysisComplete") && !(bool)Field("completed") && !(bool)Field("extractionComplete")
                        && status.Text.Contains("Анализ завершён") && !status.Text.Contains("Готово."),"Analysis was presented as completed extraction.");
                    int before=(int)Field("cacheSelectionRevision");
                    Control<TextBox>("source").Text=@"D:\Изменённый кеш";
                    Control<TextBox>("destination").Text=@"D:\Другой результат";
                    Control<TextBox>("keys").Text=@"D:\Другие ключи";
                    modes.SelectedIndex=0;
                    Require((int)Field("cacheSelectionRevision")>=before+4 && Field("analyzedCache")==null,"Input changes did not invalidate the analysis.");
                    Set("analysisComplete",false);
                });
                CheckSelectionWindow(assembly);
                Check("mods-default-and-manual-folder-hint", () => {
                    string expected = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "majestic-launcher", "Multiplayer", "mods");
                    Require(Control<TextBox>("modsSource").Text == expected, "Wrong per-user mods path.");
                    tabs.SelectedIndex = 1;
                    Set("defaultModsExists", (bool?)false);
                    Call("UpdateModeHint");
                    Require(Control<Label>("modsDiscovery").Text.Contains("не найдена") && Control<Label>("modsDiscovery").Text.Contains("Выбрать"), "No manual fallback instruction.");
                    Control<TextBox>("modsSource").Text = @"D:\Моды пользователя\mods";
                    Require(Control<Label>("modsDiscovery").Text.Contains("вложенные"), "Recursive search hint missing.");
                    Require(Control<Label>("hint").Text.Contains("RPF остаются целыми") && Control<Label>("hint").Text.Contains("можно указать"), "RPF/key semantics unclear.");
                });
                Check("discovery-and-graphics-controls-follow-operation-state", () => {
                    tabs.SelectedIndex = 0; Call("UpdateActions");
                    Require(Control<Button>("findFolders").Enabled && Control<Button>("fromConfig").Enabled
                        && !Control<Button>("inspectGraphics").Visible, "Cache discovery controls are unavailable or graphics is shown on cache tab.");
                    tabs.SelectedIndex = 1; Call("UpdateActions");
                    Require(Control<Button>("inspectGraphics").Visible && Control<Button>("inspectGraphics").Enabled,
                        "Graphics inspection is unavailable on mods tab.");
                    Set("findingFolders", true); Call("UpdateActions");
                    Require(!Control<Button>("findFolders").Enabled && !Control<Button>("fromConfig").Enabled
                        && !Control<Button>("inspectGraphics").Enabled && Control<Button>("start").Enabled,
                        "Folder search allowed overlapping discovery or prevented extraction.");
                    Set("findingFolders", false); Set("inspectingGraphics", true); Call("UpdateActions");
                    Require(!Control<Button>("start").Enabled && !tabs.Enabled && !Control<Button>("installUpdate").Enabled
                        && !Control<Button>("findFolders").Enabled, "Graphics inspection did not lock parent operation inputs.");
                    Set("inspectingGraphics", false); Call("UpdateActions");
                });
                Check("export-guard-protects-both-tab-sources", () => {
                    string cache = Path.Combine(Path.GetTempPath(), "majestic-ui-cache-source");
                    string mods = Path.Combine(Path.GetTempPath(), "majestic-ui-mods-source");
                    Control<TextBox>("source").Text = cache; Control<TextBox>("modsSource").Text = mods;
                    foreach (int tab in new[] { 0, 1 })
                    {
                        tabs.SelectedIndex = tab;
                        foreach (string root in new[] { cache, mods })
                        {
                            bool rejected = false;
                            try { Call("ValidateExportTarget", Path.Combine(root, "existing.txt")); }
                            catch (InvalidOperationException) { rejected = true; }
                            Require(rejected, "Export could overwrite a source in the other tab.");
                        }
                    }
                });
                Check("progress-burst-coalesces-without-per-file-ui-dispatch", () => {
                    string before = status.Text;
                    for (int i = 1; i <= 10000; i++) Frame(new { stage = "mods-extracting", completed = i, total = 10000 });
                    Require(status.Text == before, "Every frame changed controls synchronously.");
                    Call("FlushProgress");
                    Require(Control<ProgressBar>("progress").Value == 100 && status.Text.Contains("10000 / 10000"), "Latest progress was lost.");
                    Require(Field("pendingProgress") == null, "Progress queue was not drained.");
                });
                Check("terminal-result-cannot-be-overwritten-by-queued-progress", () => {
                    Frame(new { stage = "mods-extracting", completed = 1, total = 100 });
                    Frame(Done());
                    string completed = status.Text;
                    Call("FlushProgress");
                    Require(status.Text == completed && completed.Contains("Модов 3, файлов 25") && completed.Contains("RPF сохранены целиком"), "Terminal status replaced or incomplete.");
                    Require(Control<ProgressBar>("progress").Value == 100 && (bool)Field("completed"), "Completion state missing.");
                });
                Check("mods-key-or-cleanup-warning-is-visible-after-success", () => {
                    const string warning = "Ключи RPF недоступны. Архивы сохранены целиком.";
                    Frame(Done(warning));
                    Require(status.Text.Contains(warning) && status.Text.StartsWith("Готово.")
                        && Control<ProgressBar>("progress").Value == 100, "Successful extraction hid the optional RPF warning.");
                });
                Check("cache-optional-keys-warning-is-visible-after-success", () => {
                    const string warning = "Ключи RPF недоступны; проверка зашифрованных таблиц неполная.";
                    Frame(new { stage = "done", mode = "all", groups = 2, files = 7, errors = 0, warnings = 1, keysWarning = warning });
                    Require(status.Text.StartsWith("Готово.") && status.Text.Contains(warning), "Cache completion hid its keysWarning.");
                });
                Check("cancelled-rpf-inspection-keeps-saved-mods-state", () => {
                    Set("extractionComplete", false);
                    Frame(new { stage = "mods-saved", groups = 3, files = 25, bytes = 4096 });
                    Frame(new { stage = "cancelled", mode = "mods", message = "Моды сохранены, чтение RPF отменено." });
                    Require((bool)Field("extractionComplete") && (bool)Field("cancelled"), "Saved extraction was forgotten.");
                });
                Check("running-and-updating-disable-editable-inputs", () => {
                    using (var cancellation = new CancellationTokenSource())
                    {
                        Set("cancellation", cancellation); Set("running", true); Call("UpdateActions");
                        Require(!Control<Button>("start").Enabled && !tabs.Enabled && !Control<TextBox>("destination").Enabled && Control<Button>("cancel").Enabled,
                            "Inputs were not locked during extraction.");
                        Set("running", false); Set("cancellation", null); Set("updating", true); Call("UpdateActions");
                        Require(!Control<Button>("start").Enabled && !tabs.Enabled && !Control<Button>("installUpdate").Enabled, "Inputs unlocked during update.");
                        Set("updating", false); Call("UpdateActions");
                        Require(Control<Button>("start").Enabled && tabs.Enabled && Control<TextBox>("modsSource").Enabled, "Inputs did not recover.");
                    }
                });
                Check("close-requests-safe-worker-cancellation", () => {
                    using (var cancellation = new CancellationTokenSource())
                    {
                        Set("cancellation", cancellation); Set("running", true); Set("completed", false); Set("failure", null);
                        var closing = new FormClosingEventArgs(CloseReason.UserClosing, false);
                        typeof(Form).GetMethod("OnFormClosing", Instance).Invoke(Window, new object[] { closing });
                        Require(closing.Cancel && cancellation.IsCancellationRequested && (bool)Field("closeWhenStopped"), "Form closed before worker cancellation.");
                        Set("running", false); Set("cancellation", null); Set("closeWhenStopped", false); Call("UpdateActions");
                    }
                });
                Control<TextBox>("source").Text = @"C:\Users\Имя пользователя\Длинный путь к исходному кешу\MAJESTIC_GTA\cache\d24efb094b1358c6";
                Control<TextBox>("modsSource").Text = @"C:\Users\Имя пользователя\AppData\Roaming\majestic-launcher\Multiplayer\mods";
                Control<TextBox>("destination").Text = @"D:\Распакованные файлы\Проверка версии 1.3.7";
                Control<TextBox>("keys").Text = @"C:\Program Files (x86)\Steam\steamapps\common\Grand Theft Auto V";
                Frame(Done());
                Check("default-window-layout-with-long-cyrillic-paths", () => {
                    tabs.SelectedIndex = 0; modes.SelectedIndex = 0; Pump(); CheckLayout(Window); Screenshot("ui-cache");
                    modes.SelectedIndex = 2; Pump(); CheckLayout(Window); Screenshot("ui-selected-mode");
                    tabs.SelectedIndex = 1; Pump(); CheckLayout(Window); Screenshot("ui-mods");
                });
                Check("minimum-window-layout-remains-accessible", () => {
                    Window.Size = Window.MinimumSize; Pump(); CheckLayout(Window); Screenshot("ui-small");
                    Require(status.Multiline && status.ReadOnly && status.ScrollBars == ScrollBars.Vertical, "Long errors are not readable/scrollable.");
                });
                Check("larger-font-layout-reflows-controls", () => {
                    Window.ClientSize = new Size(1000, 900);
                    Window.Font = new Font(Window.Font.FontFamily, 15F);
                    Pump(); Call("FitInputTabs"); Pump(); CheckLayout(Window); Screenshot("ui-large-font");
                });
                Window.Close();
                Check("late-progress-after-close-is-ignored", () => Frame(new { stage = "mods-extracting", completed = 1, total = 2 }));
            }
        }
        catch (Exception error) { Failed.Add("initialization: " + error); }
        Console.WriteLine(Json.Serialize(new { status = Failed.Count == 0 ? "PASS" : "FAIL", guiTested = true,
            nativeWindowsGui = Environment.OSVersion.Platform == PlatformID.Win32NT, realCacheTested = false,
            passed = Passed.Count, failed = Failed.Count, checks = Passed, failures = Failed,
            scope = "Synthetic WinForms mode, progress, cancellation, input locking and measured layout checks",
            limitations = "No game/decoder/update download or installation. Larger-font check does not substitute for native per-monitor DPI testing." }));
        return Failed.Count == 0 ? 0 : 1;
    }
}
