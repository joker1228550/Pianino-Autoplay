// Isolated CI instrumentation, never shipped. Uses the real Windows UIA client
// on its MTA. Retained ranges deliberately cross the process boundary.
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Automation.Text;

public static class PianinoTextClient
{
    static AutomationElement root, editor;
    static TextPattern pattern;
    static int process;
    static readonly Dictionary<string, TextPatternRange> ranges = new Dictionary<string, TextPatternRange>();
    static readonly object gate = new object();
    static readonly List<int> events = new List<int>();
    static bool overflow, watching;
    static AutomationEventHandler handler;
    static Dictionary<string, object> Map() { return new Dictionary<string, object>(StringComparer.Ordinal); }
    static void Trace(string operation)
    {
        Console.Error.WriteLine("TEXT_UIA_STEP " + operation);
        Console.Error.Flush();
    }
    public static object Bind(long hwnd, int pid)
    {
        Unwatch(); process = pid;
        Trace("bind.from-hwnd");
        root = AutomationElement.FromHandle(new IntPtr(hwnd));
        Trace("bind.root-properties");
        if (root.Current.ProcessId != pid || root.Current.AutomationId != "pianino.studio")
            throw new InvalidOperationException("Not an owned Pianino root.");
        Trace("bind.find-editor");
        editor = root.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, "source.text"));
        Trace("bind.editor-properties");
        if (editor == null || editor.Current.ProcessId != pid || editor.Current.ControlType != ControlType.Edit)
            throw new InvalidOperationException("Text editor is absent.");
        Trace("bind.text-pattern");
        pattern = (TextPattern)editor.GetCurrentPattern(TextPattern.Pattern);
        if (Environment.GetEnvironmentVariable("PIANINO_TEXT_DIAGNOSTIC_ONLY") == "1")
            NativeTextAudit.Read(new IntPtr(hwnd), pid, editor, Text(pattern.DocumentRange, -1));
        return State();
    }

    // A read-only diagnostic companion. The managed scenario below still runs
    // unchanged. This distinguishes provider SAFEARRAY lifetime from the old
    // HUIATEXTRANGE conversion used by System.Windows.Automation.GetSelection.
    // Native COM slots/GUIDs are from Microsoft WinSDK UIAutomationClient.h.
    static class NativeTextAudit
    {
        [DllImport("ole32.dll", ExactSpelling = true)]
        static extern int CoInitializeEx(IntPtr reserved, uint flags);
        [DllImport("ole32.dll", ExactSpelling = true)]
        static extern void CoUninitialize();
        [DllImport("ole32.dll", ExactSpelling = true)]
        static extern int CoCreateInstance(ref Guid clsid, IntPtr outer, uint context,
            ref Guid iid, out IntPtr instance);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int FromHandle(IntPtr self, IntPtr hwnd, out IntPtr element);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int Condition(IntPtr self, int property,
            [MarshalAs(UnmanagedType.Struct)] object value, out IntPtr condition);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int FindAll(IntPtr self, int scope, IntPtr condition, out IntPtr elements);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int Integer(IntPtr self, out int value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int SetBoolean(IntPtr self, int value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int ElementAt(IntPtr self, int index, out IntPtr element);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int ObjectOut(IntPtr self, out IntPtr value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int RuntimeId(IntPtr self,
            [MarshalAs(UnmanagedType.SafeArray, SafeArraySubType = VarEnum.VT_I4)] out int[] value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int PatternAs(IntPtr self, int pattern, ref Guid iid, out IntPtr value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int TextOut(IntPtr self, int maximum, [MarshalAs(UnmanagedType.BStr)] out string value);

        static T Method<T>(IntPtr instance, int slot) where T : class
        {
            if (instance == IntPtr.Zero) throw new InvalidOperationException("Missing COM text interface.");
            IntPtr address = Marshal.ReadIntPtr(Marshal.ReadIntPtr(instance), slot * IntPtr.Size);
            return (T)(object)Marshal.GetDelegateForFunctionPointer(address, typeof(T));
        }
        static void Check(int hresult)
        {
            if (hresult < 0) Marshal.ThrowExceptionForHR(hresult);
        }
        static void Release(ref IntPtr value)
        {
            if (value != IntPtr.Zero) { Marshal.Release(value); value = IntPtr.Zero; }
        }
        static string Text(IntPtr range)
        {
            string text;
            Check(Method<TextOut>(range, 12)(range, -1, out text));
            if (text == null || text.Length > 20000)
                throw new InvalidOperationException("COM text fixture bound.");
            return text;
        }
        static string ReadArray(IntPtr textPattern, int slot, string label)
        {
            IntPtr array = IntPtr.Zero, range = IntPtr.Zero;
            try
            {
                Trace("com." + label + ".array");
                Check(Method<ObjectOut>(textPattern, slot)(textPattern, out array));
                int count;
                Check(Method<Integer>(array, 3)(array, out count));
                if (count != 1) throw new InvalidOperationException("COM text range cardinality.");
                Check(Method<ElementAt>(array, 4)(array, 0, out range));
                Trace("com." + label + ".release-array");
                Release(ref array);
                Trace("com." + label + ".retained-text");
                string text = Text(range);
                Trace("com." + label + ".done utf16=" + text.Length);
                return text;
            }
            finally { Release(ref range); Release(ref array); }
        }
        public static void Read(IntPtr hwnd, int pid, AutomationElement expected, string expectedText)
        {
            Guid clsid = new Guid("e22ad333-b25f-460c-83d0-0581107395c9");
            Guid automationIid = new Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a");
            Guid patternIid = new Guid("32eba289-3583-42c9-9c59-3b6d9a1e9b6a");
            IntPtr automation = IntPtr.Zero, nativeRoot = IntPtr.Zero, condition = IntPtr.Zero;
            IntPtr matches = IntPtr.Zero, element = IntPtr.Zero, textPattern = IntPtr.Zero, document = IntPtr.Zero;
            bool initialized = false;
            try
            {
                Trace("com.initialize");
                int initialization = CoInitializeEx(IntPtr.Zero, 0);
                Check(initialization); initialized = true;
                if (initialization != 0 && initialization != 1)
                    throw new InvalidOperationException("Unexpected COM initialization result.");
                Check(CoCreateInstance(ref clsid, IntPtr.Zero, 1, ref automationIid, out automation));
                Check(Method<SetBoolean>(automation, 59)(automation, 0));
                int autoFocus;
                Check(Method<Integer>(automation, 58)(automation, out autoFocus));
                if (autoFocus != 0) throw new InvalidOperationException("COM automatic focus was not disabled.");
                Check(Method<FromHandle>(automation, 6)(automation, hwnd, out nativeRoot));
                int ownerPid;
                Check(Method<Integer>(nativeRoot, 20)(nativeRoot, out ownerPid));
                if (ownerPid != pid) throw new InvalidOperationException("COM text owner changed.");
                Check(Method<Condition>(automation, 23)(automation, 30011, "source.text", out condition));
                Check(Method<FindAll>(nativeRoot, 6)(nativeRoot, 4, condition, out matches));
                int count;
                Check(Method<Integer>(matches, 3)(matches, out count));
                if (count != 1) throw new InvalidOperationException("Expected one COM text editor.");
                Check(Method<ElementAt>(matches, 4)(matches, 0, out element));
                int targetPid;
                Check(Method<Integer>(element, 20)(element, out targetPid));
                int[] runtime, expectedRuntime = expected.GetRuntimeId();
                Check(Method<RuntimeId>(element, 4)(element, out runtime));
                if (targetPid != pid || runtime == null || runtime.Length == 0 || runtime.Length > 16 ||
                    expectedRuntime == null || runtime.Length != expectedRuntime.Length)
                    throw new InvalidOperationException("COM text identity differs.");
                for (int index = 0; index < runtime.Length; index++)
                    if (runtime[index] != expectedRuntime[index])
                        throw new InvalidOperationException("COM text runtime identity differs.");
                Trace("com.text-pattern");
                Check(Method<PatternAs>(element, 14)(element, 10014, ref patternIid, out textPattern));
                Check(Method<ObjectOut>(textPattern, 7)(textPattern, out document));
                Trace("com.document-text");
                if (Text(document) != expectedText)
                    throw new InvalidOperationException("COM and managed document text differ.");
                if (ReadArray(textPattern, 5, "selection").Length != 0)
                    throw new InvalidOperationException("COM initial selection is not a caret.");
                string visible = ReadArray(textPattern, 6, "visible");
                if (visible.Length == 0 || expectedText.IndexOf(visible, StringComparison.Ordinal) < 0)
                    throw new InvalidOperationException("COM visible text differs from the document.");
                Trace("com.audit-done owner-pid=" + pid + " document-utf16=" + expectedText.Length);
            }
            finally
            {
                foreach (IntPtr value in new IntPtr[] { document, textPattern, element, matches, condition, nativeRoot, automation })
                    if (value != IntPtr.Zero) Marshal.Release(value);
                if (initialized) CoUninitialize();
            }
        }
    }
    static TextPatternRange Range(string key)
    {
        if (!ranges.ContainsKey(key)) throw new InvalidOperationException("Unknown retained text range.");
        return ranges[key];
    }
    static void Keep(string key, TextPatternRange range)
    {
        if (key.Length == 0 || key.Length > 40 || ranges.Count >= 32 || ranges.ContainsKey(key))
            throw new InvalidOperationException("Retained text range bound/identity.");
        ranges.Add(key, range);
    }
    static string Text(TextPatternRange range, int maximum)
    {
        string text = range.GetText(maximum);
        if (text.Length > 20000) throw new InvalidOperationException("Text fixture exceeds proof bound.");
        return text;
    }
    static object Describe(TextPatternRange range)
    {
        Trace("range.text");
        var row = Map(); row["text"] = Text(range, -1);
        Trace("range.start-document");
        TextPatternRange prefix = pattern.DocumentRange;
        Trace("range.start-by-range");
        prefix.MoveEndpointByRange(TextPatternRangeEndpoint.End, range, TextPatternRangeEndpoint.Start);
        Trace("range.start-text");
        row["start"] = Text(prefix, -1).Length;
        Trace("range.end-document");
        prefix = pattern.DocumentRange;
        Trace("range.end-by-range");
        prefix.MoveEndpointByRange(TextPatternRangeEndpoint.End, range, TextPatternRangeEndpoint.End);
        Trace("range.end-text");
        row["end"] = Text(prefix, -1).Length;
        Trace("range.rectangles");
        Rect[] rectangles = range.GetBoundingRectangles();
        if (rectangles.Length > 128) throw new InvalidOperationException("Text rectangle bound.");
        row["rectangles"] = Array.ConvertAll(rectangles, r => new double[] { r.X, r.Y, r.Width, r.Height });
        Trace("range.enclosing");
        row["enclosing"] = range.GetEnclosingElement().Current.AutomationId;
        Trace("range.children");
        row["children"] = range.GetChildren().Length;
        Trace("range.done");
        return row;
    }
    public static object State()
    {
        Trace("state.document-range");
        var row = Map(); TextPatternRange doc = pattern.DocumentRange;
        Trace("state.document-text");
        row["document"] = Text(doc, -1);
        Trace("state.document-length");
        row["utf16_length"] = Text(doc, -1).Length;
        Trace("state.selection");
        row["selection"] = Array.ConvertAll(pattern.GetSelection(), r => Describe(r));
        Trace("state.visible-ranges");
        row["visible"] = Array.ConvertAll(pattern.GetVisibleRanges(), r => Describe(r));
        Trace("state.supported-selection");
        row["supported_selection"] = (int)pattern.SupportedTextSelection;
        Trace("state.readonly");
        row["readonly"] = doc.GetAttributeValue(TextPattern.IsReadOnlyAttribute);
        Trace("state.hidden");
        row["hidden"] = doc.GetAttributeValue(TextPattern.IsHiddenAttribute);
        Trace("state.unsupported-font");
        row["unsupported_font"] = Object.ReferenceEquals(doc.GetAttributeValue(TextPattern.FontNameAttribute), AutomationElement.NotSupported);
        Trace("state.value-pattern");
        object unused; row["value_pattern"] = editor.TryGetCurrentPattern(ValuePattern.Pattern, out unused);
        Trace("state.properties");
        row["focused"] = editor.Current.HasKeyboardFocus; row["enabled"] = editor.Current.IsEnabled;
        row["process_id"] = editor.Current.ProcessId; row["automation_id"] = editor.Current.AutomationId;
        Trace("state.done");
        return row;
    }
    public static object Document(string key) { Keep(key, pattern.DocumentRange); return Describe(Range(key)); }
    public static object Read(string key) { return Describe(Range(key)); }
    public static object GetText(string key, int maximum) { return Text(Range(key), maximum); }
    public static object Clone(string source, string key) { Keep(key, Range(source).Clone()); return Describe(Range(key)); }
    public static object Find(string source, string key, string text, bool backwards, bool ignoreCase)
    {
        TextPatternRange found = Range(source).FindText(text, backwards, ignoreCase);
        if (found == null) return null;
        Keep(key, found); return Describe(found);
    }
    public static object Expand(string key, int unit)
    { Range(key).ExpandToEnclosingUnit((TextUnit)unit); return Describe(Range(key)); }
    public static object Move(string key, int unit, int count)
    { var row = Map(); row["moved"] = Range(key).Move((TextUnit)unit, count); row["range"] = Describe(Range(key)); return row; }
    public static object Endpoint(string key, int endpoint, int unit, int count)
    { var row = Map(); row["moved"] = Range(key).MoveEndpointByUnit((TextPatternRangeEndpoint)endpoint, (TextUnit)unit, count); row["range"] = Describe(Range(key)); return row; }
    public static object ByRange(string key, int endpoint, string other, int target)
    { Range(key).MoveEndpointByRange((TextPatternRangeEndpoint)endpoint, Range(other), (TextPatternRangeEndpoint)target); return Describe(Range(key)); }
    public static object Compare(string key, string other)
    {
        var row = Map(); row["equal"] = Range(key).Compare(Range(other));
        row["start"] = Range(key).CompareEndpoints(TextPatternRangeEndpoint.Start, Range(other), TextPatternRangeEndpoint.Start);
        row["end"] = Range(key).CompareEndpoints(TextPatternRangeEndpoint.End, Range(other), TextPatternRangeEndpoint.End);
        return row;
    }
    public static object Select(string key, string operation)
    {
        if (operation == "select") Range(key).Select();
        else if (operation == "add") Range(key).AddToSelection();
        else if (operation == "remove") Range(key).RemoveFromSelection();
        else throw new InvalidOperationException("Unknown selection operation.");
        return true;
    }
    public static object Scroll(string key, bool top) { Range(key).ScrollIntoView(top); return true; }
    public static object Point(string key, double x, double y)
    { Keep(key, pattern.RangeFromPoint(new Point(x,y))); return Describe(Range(key)); }
    public static object Watch()
    {
        if (watching) throw new InvalidOperationException("Duplicate text subscription.");
        lock (gate) { events.Clear(); overflow = false; }
        handler = delegate(object sender, AutomationEventArgs args) {
            try {
                AutomationElement e = sender as AutomationElement;
                if (e == null || e.Current.ProcessId != process || e.Current.AutomationId != "source.text") return;
                lock (gate) { if (events.Count >= 128) overflow = true; else events.Add(args.EventId.Id); }
            } catch (ElementNotAvailableException) { }
        };
        watching = true;
        Automation.AddAutomationEventHandler(TextPattern.TextChangedEvent, editor, TreeScope.Element, handler);
        Automation.AddAutomationEventHandler(TextPattern.TextSelectionChangedEvent, editor, TreeScope.Element, handler);
        return true;
    }
    public static object Events()
    { var row = Map(); lock (gate) { row["overflow"] = overflow; row["records"] = events.ToArray(); } return row; }
    public static void Unwatch()
    {
        if (!watching) return;
        Automation.RemoveAutomationEventHandler(TextPattern.TextChangedEvent, editor, handler);
        Automation.RemoveAutomationEventHandler(TextPattern.TextSelectionChangedEvent, editor, handler);
        watching = false;
    }
    public static object Stale(string key)
    {
        TextPatternRange r = Range(key);
        var results = new List<object>();
        string[] names = { "clone", "compare", "compare_endpoints", "expand", "find_attribute", "find_text", "attribute",
            "rectangles", "enclosing", "text", "move", "move_endpoint", "move_by_range", "select", "add", "remove", "scroll", "children" };
        Action[] actions = {
            () => { r.Clone(); }, () => { r.Compare(r); },
            () => { r.CompareEndpoints(TextPatternRangeEndpoint.Start, r, TextPatternRangeEndpoint.End); },
            () => { r.ExpandToEnclosingUnit(TextUnit.Character); },
            () => { r.FindAttribute(TextPattern.IsReadOnlyAttribute, false, false); },
            () => { r.FindText("x",false,false); }, () => { r.GetAttributeValue(TextPattern.IsReadOnlyAttribute); },
            () => { r.GetBoundingRectangles(); }, () => { r.GetEnclosingElement(); }, () => { r.GetText(-1); },
            () => { r.Move(TextUnit.Character,1); }, () => { r.MoveEndpointByUnit(TextPatternRangeEndpoint.Start,TextUnit.Character,1); },
            () => { r.MoveEndpointByRange(TextPatternRangeEndpoint.Start,r,TextPatternRangeEndpoint.End); },
            () => { r.Select(); }, () => { r.AddToSelection(); }, () => { r.RemoveFromSelection(); },
            () => { r.ScrollIntoView(true); }, () => { r.GetChildren(); }
        };
        for (int i=0; i<actions.Length; i++) {
            var row = Map(); row["method"] = names[i];
            try { actions[i](); row["ok"] = true; }
            catch (Exception e) { row["ok"] = false; row["error"] = e.GetType().FullName; row["hresult"] = e.HResult; }
            results.Add(row);
        }
        return results.ToArray();
    }
}
