using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

// Loads the shipped executable. This harness never invokes Portable.Main,
// extraction, installation discovery, an update request, or a game directory.
internal static class CacheSelectionFilterRegression
{
    const BindingFlags Fields = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;
    static readonly List<CaseResult> Results = new List<CaseResult>();
    static readonly List<Exception> UiExceptions = new List<Exception>();
    static readonly List<object> Screenshots = new List<object>();
    static Assembly Product;
    static string Mode, ScreenshotDirectory, CurrentStage;
    static int FilterTransitions, DirtyEvents, Assertions;
    static readonly List<double> FilterTimes = new List<double>();

    sealed class Item
    {
        public string Id, Name, State;
        public bool Selectable;
    }

    sealed class CaseResult
    {
        public string name, status, stage, exceptionType, exceptionMessage, stackTrace;
        public bool matchesReportedRowIndexFailure;
        public double milliseconds;
    }

    sealed class View : IDisposable
    {
        public readonly Form Form;
        public readonly DataGridView Grid;
        public readonly TextBox Search;
        public readonly Label Summary;
        public readonly Button Extract;
        public readonly List<Item> Items;
        public View(int count)
        {
            Items = MakeItems(count);
            Type model = Product.GetType("CacheAnalysisReport", true);
            Type row = Product.GetType("CacheResourceItem", true);
            object report = Activator.CreateInstance(model, true);
            IList resources = (IList)model.GetField("Resources").GetValue(report);
            foreach (Item item in Items)
            {
                object value = Activator.CreateInstance(row, true);
                foreach (var pair in new Dictionary<string, object> {
                    {"Id", item.Id}, {"DisplayName", item.Name}, {"DirectoryName", "folder_" + item.Id},
                    {"NameBasis", "synthetic-regression"}, {"NameState", "resolved"},
                    {"SourceState", item.Selectable ? "baseline" : "removed"},
                    {"OutputState", item.Selectable ? "ready" : "unavailable"},
                    {"UpdateState", item.State}, {"Selectable", item.Selectable},
                    {"Message", item.Selectable ? "" : "Исходный пакет недоступен."},
                    {"FileCount", 1L}, {"Bytes", 52219084L}
                }) row.GetField(pair.Key).SetValue(value, pair.Value);
                resources.Add(value);
            }
            Type type = Product.GetType("CacheSelectionWindow", true);
            Form = (Form)Activator.CreateInstance(type, new[] { report });
            Grid = (DataGridView)type.GetField("files", Fields).GetValue(Form);
            Search = (TextBox)type.GetField("search", Fields).GetValue(Form);
            Summary = (Label)type.GetField("summary", Fields).GetValue(Form);
            Extract = (Button)type.GetField("extract", Fields).GetValue(Form);
            Form.StartPosition = FormStartPosition.Manual;
            Form.Location = new Point(20, 20);
            try { Form.Show(); Pump(this); }
            catch { Form.Dispose(); throw; }
        }
        public string[] Selected()
        {
            return (string[])Form.GetType().GetProperty("SelectedGroups").GetValue(Form, null);
        }
        public void Dispose() { Form.Close(); Form.Dispose(); }
    }

    static List<Item> MakeItems(int count)
    {
        var result = new List<Item>();
        for (int i = 0; i < count; i++)
        {
            bool available = i % 19 != 18;
            string name = "dlc_" + (i % 4 == 0 ? "fix_" : "resource_") + i.ToString("D4", CultureInfo.InvariantCulture);
            if (i == 0) name = "dlc_artex_hospital";
            if (i == 20) name = "Папка_Транспорт";
            if (i == count - 1) name = "zz_last_fix_" + i.ToString("D4", CultureInfo.InvariantCulture);
            result.Add(new Item { Id = (i + 1).ToString("x16", CultureInfo.InvariantCulture), Name = name,
                Selectable = available, State = !available ? "unavailable" : i % 3 == 0 ? "new" : i % 3 == 1 ? "changed" : "unchanged" });
        }
        return result.OrderBy(item => item.Name, StringComparer.CurrentCultureIgnoreCase).ThenBy(item => item.Id, StringComparer.Ordinal).ToList();
    }

    static void Require(bool condition, string message)
    {
        Assertions++;
        if (!condition) throw new InvalidOperationException(message);
    }

    static void Pump(View view)
    {
        for (int i = 0; i < 3; i++)
        {
            view.Form.PerformLayout();
            Application.DoEvents();
            view.Form.Refresh();
        }
        if (UiExceptions.Count != 0) throw new InvalidOperationException("Unhandled UI exception.", UiExceptions[0]);
    }

    static Exception Unwrap(Exception error)
    {
        while (error is TargetInvocationException && error.InnerException != null) error = error.InnerException;
        return error;
    }

    static bool MatchesReportedFailure(Exception error)
    {
        for (Exception current = error; current != null; current = current.InnerException)
        {
            var range = current as ArgumentOutOfRangeException;
            string stack = current.StackTrace ?? "";
            if (range != null && range.ParamName == "rowIndex"
                && stack.Contains("DataGridView") && stack.Contains("ApplyFilter")) return true;
        }
        return false;
    }

    static void Case(string name, Action<View> action, int count = 1021)
    {
        var timer = Stopwatch.StartNew();
        var result = new CaseResult { name = name, status = "PASS" };
        View view = null;
        UiExceptions.Clear();
        CurrentStage = "show-window";
        try
        {
            view = new View(count);
            action(view);
            Pump(view);
        }
        catch (Exception error)
        {
            error = Unwrap(error);
            result.status = "FAIL"; result.stage = CurrentStage;
            result.exceptionType = error.GetType().FullName; result.exceptionMessage = error.Message;
            result.stackTrace = error.ToString(); result.matchesReportedRowIndexFailure = MatchesReportedFailure(error);
        }
        finally
        {
            if (view != null)
            {
                try { view.Dispose(); }
                catch (Exception error)
                {
                    result.status = "FAIL";
                    result.stackTrace = (result.stackTrace ?? "") + "\nDispose: " + error;
                }
            }
        }
        timer.Stop(); result.milliseconds = timer.Elapsed.TotalMilliseconds; Results.Add(result);
    }

    static Button Button(Control parent, string text)
    {
        foreach (Control child in parent.Controls)
        {
            var found = child as Button;
            if (found != null && found.Text == text) return found;
            found = Button(child, text);
            if (found != null) return found;
        }
        return null;
    }

    static void Click(View view, string caption)
    {
        CurrentStage = "button:" + caption;
        var button = Button(view.Form, caption);
        Require(button != null && button.Enabled, "Expected enabled button: " + caption);
        button.PerformClick(); Pump(view);
    }

    static void CheckSelection(View view, IEnumerable<string> expected)
    {
        var actual = view.Selected();
        Require(actual.OrderBy(x => x).SequenceEqual(expected.OrderBy(x => x)), "Selected resource identities differ.");
        Require(view.Extract.Enabled == (actual.Length != 0), "Extraction button disagrees with the selection.");
    }

    static void Filter(View view, string query)
    {
        CurrentStage = "filter:" + query;
        view.Search.Focus();
        var timer = Stopwatch.StartNew();
        view.Search.Text = query; // Real TextChanged -> ApplyFilter; no reflective method call.
        Pump(view);
        timer.Stop(); FilterTimes.Add(timer.Elapsed.TotalMilliseconds); FilterTransitions++;
        string trimmed = query.Trim();
        var expected = view.Items.Where(item => trimmed.Length == 0
            || item.Name.IndexOf(trimmed, StringComparison.OrdinalIgnoreCase) >= 0
            || item.Id.IndexOf(trimmed, StringComparison.OrdinalIgnoreCase) >= 0).ToList();
        Require(view.Grid.RowCount == expected.Count, "Visible row count is incorrect for: " + query);
        var selected = new HashSet<string>(view.Selected(), StringComparer.Ordinal);
        for (int i = 0; i < expected.Count; i++)
        {
            Require(Object.Equals(view.Grid.Rows[i].Cells[1].Value, expected[i].Name), "Visible name mapped to the wrong resource at row " + i);
            Require(Object.Equals(view.Grid.Rows[i].Cells[0].Value, selected.Contains(expected[i].Id)), "Checkbox mapped to the wrong resource at row " + i);
        }
        Require(view.Summary.Text.Contains("Показано: " + expected.Count + " из " + view.Items.Count + ". Выбрано: " + selected.Count + "."),
            "Visible/selected counters disagree with the model.");
        Require(view.Grid.CurrentCell == null || view.Grid.CurrentCell.RowIndex >= 0 && view.Grid.CurrentCell.RowIndex < expected.Count,
            "Current cell points outside the filtered table.");
    }

    static void ScrollToLast(View view)
    {
        CurrentStage = "scroll-to-last-row";
        Require(view.Grid.RowCount != 0, "Expected populated table.");
        int last = view.Grid.RowCount - 1;
        view.Grid.CurrentCell = view.Grid.Rows[last].Cells[1];
        view.Grid.FirstDisplayedScrollingRowIndex = last;
        view.Grid.Focus(); Pump(view);
    }

    static void EditCheckbox(View view, int row, bool value)
    {
        CurrentStage = "dirty-checkbox-edit";
        view.Grid.CurrentCell = view.Grid.Rows[row].Cells[0];
        view.Grid.Focus();
        Require(view.Grid.BeginEdit(true), "Checkbox did not enter edit mode.");
        var editor = view.Grid.CurrentCell as IDataGridViewEditingCell;
        Require(editor != null, "Checkbox has no DataGridView editing-cell interface.");
        EventHandler dirty = delegate { DirtyEvents++; };
        view.Grid.CurrentCellDirtyStateChanged += dirty;
        try
        {
            editor.EditingCellFormattedValue = value;
            editor.EditingCellValueChanged = true;
            view.Grid.NotifyCurrentCellDirty(true); // App's actual CommitEdit handler must persist it.
        }
        finally { view.Grid.CurrentCellDirtyStateChanged -= dirty; }
    }

    static void CheckLayout(View view)
    {
        CurrentStage = "measured-layout";
        Rectangle frame = view.Form.RectangleToScreen(view.Form.ClientRectangle);
        foreach (Control control in new Control[] { view.Grid, view.Search, view.Summary, view.Extract })
        {
            Rectangle box = control.RectangleToScreen(control.ClientRectangle);
            Require(control.Visible && box.Width > 0 && box.Height > 0 && frame.Contains(box), "Required control is clipped: " + control.GetType().Name);
        }
        Require(view.Grid.ClientSize.Height >= 60, "Table has no usable viewport.");
        foreach (string name in new[] { "Выбрать все", "Снять выбор", "Новые и изменённые", "Распаковать выбранные", "Закрыть" })
        {
            var button = Button(view.Form, name);
            Size text = TextRenderer.MeasureText(button.Text, button.Font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding);
            Require(frame.Contains(button.RectangleToScreen(button.ClientRectangle)) && button.ClientSize.Width >= text.Width + 8
                && button.ClientSize.Height >= text.Height + 4, "Action button is clipped: " + name);
        }
        if (view.Grid.RowCount != 0)
        {
            int first = Math.Max(0, view.Grid.FirstDisplayedScrollingRowIndex);
            int minimum = TextRenderer.MeasureText("ÁgЙр", view.Grid.Font, Size.Empty, TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Height + 2;
            Require(view.Grid.Rows[first].Height >= minimum, "Row height clips text after font change.");
        }
    }

    static string Hash(string file)
    {
        using (var input = File.OpenRead(file))
        using (var algorithm = SHA256.Create()) return BitConverter.ToString(algorithm.ComputeHash(input)).Replace("-", "").ToLowerInvariant();
    }

    static void Screenshot(View view, string name)
    {
        if (Mode != "fixed") return;
        CurrentStage = "screenshot:" + name;
        Pump(view);
        string file = Path.Combine(ScreenshotDirectory, name + ".png");
        using (var bitmap = new Bitmap(view.Form.Width, view.Form.Height))
        {
            view.Form.DrawToBitmap(bitmap, new Rectangle(Point.Empty, bitmap.Size));
            bitmap.Save(file, ImageFormat.Png);
        }
        Screenshots.Add(new { file = Path.GetFileName(file), sha256 = Hash(file), width = view.Form.Width, height = view.Form.Height,
            fontPoints = view.Form.Font.SizeInPoints, rowCount = view.Grid.RowCount, capture = "native-shown-WinForms-DrawToBitmap" });
    }

    static void RunCases()
    {
        Case("1021-rows-user-search-x-after-clear-selection", view => {
            Require(view.Grid.RowCount == 1021, "Fixture row count differs.");
            Click(view, "Снять выбор"); Filter(view, "x"); CheckSelection(view, new string[0]);
        });
        Case("1021-rows-bottom-current-row-search-x", view => {
            Click(view, "Снять выбор"); ScrollToLast(view); Filter(view, "x");
            Filter(view, ""); CheckSelection(view, new string[0]);
        });
        Case("last-row-dirty-checkbox-preserved-through-empty-filter", view => {
            Click(view, "Снять выбор"); ScrollToLast(view);
            int last = view.Grid.RowCount - 1;
            string id = view.Items[last].Id;
            Require(view.Items[last].Selectable, "Last fixture row must be selectable.");
            int events = DirtyEvents;
            EditCheckbox(view, last, true);
            Filter(view, "no_such_resource_!!!");
            Require(DirtyEvents > events, "Dirty checkbox transition was not exercised.");
            CheckSelection(view, new[] { id });
            Filter(view, id); CheckSelection(view, new[] { id });
            Require(Object.Equals(view.Grid.Rows[0].Cells[0].Value, true), "Selected checkbox was lost after identity remapping.");
            EditCheckbox(view, 0, false); Filter(view, ""); CheckSelection(view, new string[0]);
        });
        Case("bulk-actions-include-hidden-available-items", view => {
            Filter(view, "x"); Click(view, "Выбрать все");
            CheckSelection(view, view.Items.Where(item => item.Selectable).Select(item => item.Id));
            Filter(view, "no_such_resource_!!!"); Click(view, "Снять выбор"); CheckSelection(view, new string[0]);
            Click(view, "Новые и изменённые");
            CheckSelection(view, view.Items.Where(item => item.Selectable && (item.State == "new" || item.State == "changed")).Select(item => item.Id));
            Filter(view, "");
        });
        Case("repeat-grow-shrink-empty-case-space-id-and-cyrillic", view => {
            string[] retained = view.Selected();
            for (int i = 0; i < 16; i++)
            {
                Filter(view, "x"); Filter(view, "  X  "); Filter(view, "no_such_resource_!!!");
                Filter(view, view.Items[300].Id); Filter(view, "ТРАНСПОРТ"); Filter(view, "");
                CheckSelection(view, retained);
            }
        });
        Case("default-960-and-minimum-window-filter-layout", view => {
            view.Form.ClientSize = new Size(960, 620); Pump(view); CheckLayout(view); Screenshot(view, "selection-960-all");
            Filter(view, "x"); CheckLayout(view); Screenshot(view, "selection-960-filter-x");
            view.Form.Size = view.Form.MinimumSize; Pump(view); Filter(view, ""); CheckLayout(view); Screenshot(view, "selection-minimum");
            ScrollToLast(view); Filter(view, "x"); CheckLayout(view); Screenshot(view, "selection-minimum-filter-x");
        });
        Case("large-font-shrink-grow-and-empty-layout", view => {
            view.Form.ClientSize = new Size(1100, 850);
            Font original = view.Form.Font;
            using (var font = new Font(view.Form.Font.FontFamily, 15F))
            {
                view.Form.Font = font; Pump(view); ScrollToLast(view); Filter(view, "x");
                CheckLayout(view); Screenshot(view, "selection-large-font-filter-x");
                Filter(view, "no_such_resource_!!!"); CheckLayout(view); Screenshot(view, "selection-large-font-empty");
                Filter(view, ""); CheckLayout(view); Screenshot(view, "selection-large-font-all");
                view.Form.Font = original; Pump(view); CheckLayout(view);
            }
        });
        Case("single-resource-zero-and-one-transitions", view => {
            Filter(view, "no_such_resource_!!!"); Filter(view, "x"); Filter(view, "");
            Click(view, "Снять выбор"); Click(view, "Выбрать все");
            CheckSelection(view, view.Items.Where(item => item.Selectable).Select(item => item.Id));
        }, 1);
    }

    [STAThread]
    static int Main(string[] args)
    {
        Console.OutputEncoding = new UTF8Encoding(false);
        if (args.Length != 4)
        {
            Console.Error.WriteLine("Usage: CacheSelectionFilterRegression.exe app.exe baseline|fixed report.json screenshots-directory");
            return 2;
        }
        string application = Path.GetFullPath(args[0]), output = Path.GetFullPath(args[2]);
        string fatal = null;
        Mode = args[1]; ScreenshotDirectory = Path.GetFullPath(args[3]);
        try
        {
            Require(Mode == "baseline" || Mode == "fixed", "Unknown mode.");
            Require(Environment.OSVersion.Platform == PlatformID.Win32NT, "This regression requires native Windows, not Mono.");
            Thread.CurrentThread.CurrentCulture = CultureInfo.GetCultureInfo("ru-RU");
            Thread.CurrentThread.CurrentUICulture = CultureInfo.GetCultureInfo("ru-RU");
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            Application.ThreadException += delegate(object sender, ThreadExceptionEventArgs error) { UiExceptions.Add(error.Exception); };
            Application.EnableVisualStyles(); Application.SetCompatibleTextRenderingDefault(false);
            Directory.CreateDirectory(ScreenshotDirectory);
            Product = Assembly.LoadFrom(application);
            RunCases();
        }
        catch (Exception error) { fatal = error.ToString(); }
        bool reproduced = Results.Any(result => result.matchesReportedRowIndexFailure);
        int failed = Results.Count(result => result.status != "PASS");
        string status = fatal != null ? "ERROR" : Mode == "baseline" ? (reproduced ? "REPRODUCED" : "NOT_REPRODUCED") : failed == 0 ? "PASS" : "FAIL";
        var report = new {
            schema = 1, status = status, mode = Mode, nativeWindowsGui = Environment.OSVersion.Platform == PlatformID.Win32NT,
            testedExecutable = Path.GetFileName(application), executableSha256 = File.Exists(application) ? Hash(application) : null,
            productVersion = Product == null ? null : Product.GetName().Version.ToString(),
            runtime = Environment.Version.ToString(), winformsFileVersion = FileVersionInfo.GetVersionInfo(typeof(DataGridView).Assembly.Location).FileVersion,
            os = Environment.OSVersion.ToString(), fixtureRows = 1021,
            reportedFailureReproduced = reproduced, passed = Results.Count(result => result.status == "PASS"), failed = failed,
            assertions = Assertions, filterTransitions = FilterTransitions, dirtyCheckboxEvents = DirtyEvents,
            maximumFilterMilliseconds = FilterTimes.Count == 0 ? 0 : FilterTimes.Max(),
            cases = Results, screenshots = Screenshots, fatalError = fatal,
            scope = "Exact application assembly, actual shown CacheSelectionWindow, native WinForms TextChanged, table, edit commit, filtering and layout.",
            limitations = "Synthetic folders; no user's cache, extraction, update, network, or game. Large font does not substitute for per-monitor DPI testing. Baseline absence of reproduction is reported explicitly."
        };
        string json = new JavaScriptSerializer { MaxJsonLength = 4 * 1024 * 1024 }.Serialize(report);
        Directory.CreateDirectory(Path.GetDirectoryName(output)); File.WriteAllText(output, json, new UTF8Encoding(false));
        Console.WriteLine(json);
        return fatal != null || Mode == "fixed" && failed != 0 ? 1 : 0;
    }
}
