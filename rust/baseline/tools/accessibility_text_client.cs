// Isolated CI instrumentation, never shipped. Text operations use the native
// IUIAutomationTextPattern/IUIAutomationTextRange client interfaces. Generic
// element actions and the event observer use System.Windows.Automation.
// ABI slots and GUIDs: Microsoft WinSDK UIAutomationClient.h.
// The retained ranges cross the process boundary; no provider is called locally.
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows.Automation;

public static class PianinoTextClient
{
    const string TextApi = "IUIAutomationTextPattern/IUIAutomationTextRange";
    const string EventObserver = "System.Windows.Automation";
    static AutomationElement root, editor;
    static NativeTextContext native;
    static int process;
    static readonly Dictionary<string, NativeTextRange> ranges = new Dictionary<string, NativeTextRange>();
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

    // These wrappers own exactly the reference returned by each COM out
    // parameter. Temporary ranges/arrays use using/finally; retained ranges are
    // disposed only by Close, after the stale calls have exercised their APIs.
    class NativeObject : IDisposable
    {
        public IntPtr Pointer { get; private set; }
        public NativeObject(IntPtr pointer) { Pointer = pointer; }
        public void Dispose()
        {
            IntPtr value = Pointer;
            Pointer = IntPtr.Zero;
            if (value != IntPtr.Zero) Marshal.Release(value);
        }
    }
    static T Method<T>(IntPtr instance, int slot) where T : class
    {
        if (instance == IntPtr.Zero) throw new InvalidOperationException("Missing native COM text interface.");
        IntPtr address = Marshal.ReadIntPtr(Marshal.ReadIntPtr(instance), slot * IntPtr.Size);
        return (T)(object)Marshal.GetDelegateForFunctionPointer(address, typeof(T));
    }
    static void Check(int hresult)
    {
        if (hresult < 0) Marshal.ThrowExceptionForHR(hresult);
    }
    static IntPtr Returned(int hresult, IntPtr value)
    {
        if (hresult < 0)
        {
            if (value != IntPtr.Zero) Marshal.Release(value);
            Marshal.ThrowExceptionForHR(hresult);
        }
        return value;
    }
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int ObjectOut(IntPtr self, out IntPtr value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int IntegerOut(IntPtr self, out int value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int StringOut(IntPtr self, [MarshalAs(UnmanagedType.BStr)] out string value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int ElementAt(IntPtr self, int index, out IntPtr value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int TextOut(IntPtr self, int maximum, [MarshalAs(UnmanagedType.BStr)] out string value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int AttributeOut(IntPtr self, int attribute, [MarshalAs(UnmanagedType.Struct)] out object value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int RectanglesOut(IntPtr self,
        [MarshalAs(UnmanagedType.SafeArray, SafeArraySubType = VarEnum.VT_R8)] out double[] value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int CompareRange(IntPtr self, IntPtr other, out int value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int CompareEndpoint(IntPtr self, int endpoint, IntPtr other, int target, out int value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int OneInteger(IntPtr self, int value);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int FindAttributeRange(IntPtr self, int attribute,
        [MarshalAs(UnmanagedType.Struct)] object value, int backwards, out IntPtr found);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int FindTextRange(IntPtr self, [MarshalAs(UnmanagedType.BStr)] string text,
        int backwards, int ignoreCase, out IntPtr found);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int MoveRange(IntPtr self, int unit, int count, out int moved);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int MoveEndpoint(IntPtr self, int endpoint, int unit, int count, out int moved);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int ByRangeEndpoint(IntPtr self, int endpoint, IntPtr other, int target);
    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate int RangeAction(IntPtr self);

    static NativeObject Object(IntPtr instance, int slot)
    {
        IntPtr value;
        int hr = Method<ObjectOut>(instance, slot)(instance, out value);
        return new NativeObject(Returned(hr, value));
    }
    static int Integer(IntPtr instance, int slot)
    {
        int value;
        Check(Method<IntegerOut>(instance, slot)(instance, out value));
        return value;
    }
    static string AutomationId(IntPtr element)
    {
        string value;
        Check(Method<StringOut>(element, 29)(element, out value));
        return value;
    }
    sealed class NativeTextRange : NativeObject
    {
        public NativeTextRange(IntPtr pointer) : base(pointer) { }
        public NativeTextRange Clone()
        {
            IntPtr value; int hr = Method<ObjectOut>(Pointer, 3)(Pointer, out value);
            return new NativeTextRange(Returned(hr, value));
        }
        public bool Compare(NativeTextRange other)
        {
            int value; Check(Method<CompareRange>(Pointer, 4)(Pointer, other.Pointer, out value));
            if (value != 0 && value != 1) throw new InvalidOperationException("Invalid native range comparison.");
            return value != 0;
        }
        public int CompareEndpoints(int endpoint, NativeTextRange other, int target)
        {
            int value; Check(Method<CompareEndpoint>(Pointer, 5)(Pointer, endpoint, other.Pointer, target, out value));
            return value;
        }
        public void Expand(int unit) { Check(Method<OneInteger>(Pointer, 6)(Pointer, unit)); }
        public NativeTextRange FindAttribute(int attribute, object value, bool backwards)
        {
            IntPtr found;
            int hr = Method<FindAttributeRange>(Pointer, 7)(Pointer, attribute, value, backwards ? 1 : 0, out found);
            found = Returned(hr, found);
            return found == IntPtr.Zero ? null : new NativeTextRange(found);
        }
        public NativeTextRange FindText(string text, bool backwards, bool ignoreCase)
        {
            IntPtr found;
            int hr = Method<FindTextRange>(Pointer, 8)(Pointer, text, backwards ? 1 : 0, ignoreCase ? 1 : 0, out found);
            found = Returned(hr, found);
            return found == IntPtr.Zero ? null : new NativeTextRange(found);
        }
        public object Attribute(int attribute)
        {
            object value; Check(Method<AttributeOut>(Pointer, 9)(Pointer, attribute, out value)); return value;
        }
        public double[] Rectangles()
        {
            double[] value; Check(Method<RectanglesOut>(Pointer, 10)(Pointer, out value));
            return value ?? new double[0];
        }
        public NativeObject Enclosing() { return Object(Pointer, 11); }
        public string Text(int maximum)
        {
            string value; Check(Method<TextOut>(Pointer, 12)(Pointer, maximum, out value));
            // BSTR's null representation is an empty string. The native provider
            // returns an allocated empty BSTR for a degenerate/capped range.
            value = value ?? String.Empty;
            if (value.Length > 20000) throw new InvalidOperationException("Text fixture exceeds proof bound.");
            return value;
        }
        public int Move(int unit, int count)
        {
            int moved; Check(Method<MoveRange>(Pointer, 13)(Pointer, unit, count, out moved)); return moved;
        }
        public int Endpoint(int endpoint, int unit, int count)
        {
            int moved; Check(Method<MoveEndpoint>(Pointer, 14)(Pointer, endpoint, unit, count, out moved)); return moved;
        }
        public void ByRange(int endpoint, NativeTextRange other, int target)
        { Check(Method<ByRangeEndpoint>(Pointer, 15)(Pointer, endpoint, other.Pointer, target)); }
        public void Select() { Check(Method<RangeAction>(Pointer, 16)(Pointer)); }
        public void Add() { Check(Method<RangeAction>(Pointer, 17)(Pointer)); }
        public void Remove() { Check(Method<RangeAction>(Pointer, 18)(Pointer)); }
        public void Scroll(bool top) { Check(Method<OneInteger>(Pointer, 19)(Pointer, top ? 1 : 0)); }
        public NativeObject Children() { return Object(Pointer, 20); }
    }

    sealed class NativeTextContext : IDisposable
    {
        [DllImport("ole32.dll", ExactSpelling = true)]
        static extern int CoInitializeEx(IntPtr reserved, uint flags);
        [DllImport("ole32.dll", ExactSpelling = true)]
        static extern void CoUninitialize();
        [DllImport("ole32.dll", ExactSpelling = true)]
        static extern int CoCreateInstance(ref Guid clsid, IntPtr outer, uint context, ref Guid iid, out IntPtr instance);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int FromHandle(IntPtr self, IntPtr hwnd, out IntPtr element);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int Condition(IntPtr self, int property,
            [MarshalAs(UnmanagedType.Struct)] object value, out IntPtr condition);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int FindAll(IntPtr self, int scope, IntPtr condition, out IntPtr elements);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int RuntimeId(IntPtr self,
            [MarshalAs(UnmanagedType.SafeArray, SafeArraySubType = VarEnum.VT_I4)] out int[] value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int PatternAs(IntPtr self, int pattern, ref Guid iid, out IntPtr value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int NotSupported(IntPtr self, [MarshalAs(UnmanagedType.Struct)] object value, out int result);
        [StructLayout(LayoutKind.Sequential)]
        struct PhysicalPoint { public int X, Y; }
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int RangeAtPoint(IntPtr self, PhysicalPoint point, out IntPtr value);
        IntPtr automation, nativeRoot, element, textPattern;
        bool initialized;
        public NativeTextContext(IntPtr hwnd, int pid, int[] expectedRuntime)
        {
            Guid clsid = new Guid("e22ad333-b25f-460c-83d0-0581107395c9");
            Guid automationIid = new Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a");
            Guid patternIid = new Guid("32eba289-3583-42c9-9c59-3b6d9a1e9b6a");
            try
            {
                Trace("com.initialize");
                int initialization = CoInitializeEx(IntPtr.Zero, 0);
                Check(initialization); initialized = true;
                if (initialization != 0 && initialization != 1)
                    throw new InvalidOperationException("Unexpected COM initialization result.");
                IntPtr created;
                int hr = CoCreateInstance(ref clsid, IntPtr.Zero, 1, ref automationIid, out created);
                automation = Returned(hr, created);
                Check(Method<OneInteger>(automation, 59)(automation, 0));
                if (Integer(automation, 58) != 0) throw new InvalidOperationException("COM automatic focus was not disabled.");
                hr = Method<FromHandle>(automation, 6)(automation, hwnd, out created);
                nativeRoot = Returned(hr, created);
                if (Integer(nativeRoot, 20) != pid) throw new InvalidOperationException("COM text owner changed.");
                IntPtr conditionValue;
                hr = Method<Condition>(automation, 23)(automation, 30011, "source.text", out conditionValue);
                using (var condition = new NativeObject(Returned(hr, conditionValue)))
                {
                    IntPtr matchesValue;
                    hr = Method<FindAll>(nativeRoot, 6)(nativeRoot, 4, condition.Pointer, out matchesValue);
                    using (var matches = new NativeObject(Returned(hr, matchesValue)))
                    {
                        if (Integer(matches.Pointer, 3) != 1)
                            throw new InvalidOperationException("Expected one COM text editor.");
                        hr = Method<ElementAt>(matches.Pointer, 4)(matches.Pointer, 0, out created);
                        element = Returned(hr, created);
                    }
                }
                int[] runtime;
                Check(Method<RuntimeId>(element, 4)(element, out runtime));
                if (Integer(element, 20) != pid || AutomationId(element) != "source.text" ||
                    runtime == null || runtime.Length == 0 || runtime.Length > 16 ||
                    expectedRuntime == null || runtime.Length != expectedRuntime.Length)
                    throw new InvalidOperationException("COM text identity differs.");
                for (int index = 0; index < runtime.Length; index++)
                    if (runtime[index] != expectedRuntime[index])
                        throw new InvalidOperationException("COM text runtime identity differs.");
                Trace("com.text-pattern");
                hr = Method<PatternAs>(element, 14)(element, 10014, ref patternIid, out created);
                textPattern = Returned(hr, created);
            }
            catch { Dispose(); throw; }
        }
        public NativeTextRange Document()
        {
            IntPtr value; int hr = Method<ObjectOut>(textPattern, 7)(textPattern, out value);
            return new NativeTextRange(Returned(hr, value));
        }
        public NativeTextRange[] Ranges(bool visible)
        {
            var values = new List<NativeTextRange>();
            try
            {
                using (var array = Object(textPattern, visible ? 6 : 5))
                {
                    int count = Integer(array.Pointer, 3);
                    if (count < 0 || count > 128) throw new InvalidOperationException("Native text range array bound.");
                    for (int index = 0; index < count; index++)
                    {
                        IntPtr value;
                        int hr = Method<ElementAt>(array.Pointer, 4)(array.Pointer, index, out value);
                        values.Add(new NativeTextRange(Returned(hr, value)));
                    }
                }
                // Each GetElement reference remains owned after releasing its array.
                return values.ToArray();
            }
            catch { foreach (var value in values) value.Dispose(); throw; }
        }
        public int SupportedSelection() { return Integer(textPattern, 8); }
        public bool Unsupported(object value)
        {
            int result; Check(Method<NotSupported>(automation, 53)(automation, value, out result));
            if (result != 0 && result != 1) throw new InvalidOperationException("Invalid native unsupported marker.");
            return result != 0;
        }
        public NativeTextRange Point(int x, int y)
        {
            IntPtr value;
            int hr = Method<RangeAtPoint>(textPattern, 3)(textPattern, new PhysicalPoint { X = x, Y = y }, out value);
            return new NativeTextRange(Returned(hr, value));
        }
        public void Dispose()
        {
            IntPtr[] values = { textPattern, element, nativeRoot, automation };
            textPattern = element = nativeRoot = automation = IntPtr.Zero;
            try { foreach (IntPtr value in values) if (value != IntPtr.Zero) Marshal.Release(value); }
            finally { if (initialized) { initialized = false; CoUninitialize(); } }
        }
    }

    public static object Bind(long hwnd, int pid)
    {
        Close(); process = pid;
        Trace("bind.from-hwnd");
        root = AutomationElement.FromHandle(new IntPtr(hwnd));
        if (root.Current.ProcessId != pid || root.Current.AutomationId != "pianino.studio")
            throw new InvalidOperationException("Not an owned Pianino root.");
        editor = root.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, "source.text"));
        if (editor == null || editor.Current.ProcessId != pid || editor.Current.ControlType != ControlType.Edit)
            throw new InvalidOperationException("Text editor is absent.");
        native = new NativeTextContext(new IntPtr(hwnd), pid, editor.GetRuntimeId());
        return State();
    }
    static NativeTextRange Range(string key)
    {
        if (!ranges.ContainsKey(key)) throw new InvalidOperationException("Unknown retained text range.");
        return ranges[key];
    }
    static void Keep(string key, NativeTextRange range)
    {
        if (key.Length == 0 || key.Length > 40 || ranges.Count >= 32 || ranges.ContainsKey(key))
        {
            range.Dispose();
            throw new InvalidOperationException("Retained text range bound/identity.");
        }
        ranges.Add(key, range);
    }
    static object Describe(NativeTextRange range)
    {
        Trace("range.text");
        var row = Map(); row["text"] = range.Text(-1);
        using (var prefix = native.Document())
        {
            Trace("range.start-by-range");
            prefix.ByRange(1, range, 0);
            row["start"] = prefix.Text(-1).Length;
        }
        using (var prefix = native.Document())
        {
            Trace("range.end-by-range");
            prefix.ByRange(1, range, 1);
            row["end"] = prefix.Text(-1).Length;
        }
        Trace("range.rectangles");
        double[] raw = range.Rectangles();
        if (raw.Length % 4 != 0 || raw.Length > 512) throw new InvalidOperationException("Text rectangle bound.");
        var rectangles = new List<double[]>();
        for (int i = 0; i < raw.Length; i += 4) rectangles.Add(new double[] { raw[i], raw[i+1], raw[i+2], raw[i+3] });
        row["rectangles"] = rectangles.ToArray();
        Trace("range.enclosing");
        using (var enclosing = range.Enclosing()) row["enclosing"] = AutomationId(enclosing.Pointer);
        Trace("range.children");
        // Microsoft also documents NULL for a range with no embedded child:
        // https://learn.microsoft.com/windows/win32/winauto/uiauto-textpattern-and-embedded-objects-overview
        using (var children = range.Children())
            row["children"] = children.Pointer == IntPtr.Zero ? 0 : Integer(children.Pointer, 3);
        return row;
    }
    static object[] Descriptions(NativeTextRange[] values)
    {
        try { return Array.ConvertAll(values, r => Describe(r)); }
        finally { foreach (var value in values) value.Dispose(); }
    }
    public static object State()
    {
        Trace("state.document-range");
        var row = Map();
        using (var doc = native.Document())
        {
            Trace("state.document-text");
            string text = doc.Text(-1);
            row["document"] = text; row["utf16_length"] = text.Length;
            Trace("state.selection");
            row["selection"] = Descriptions(native.Ranges(false));
            Trace("state.visible-ranges");
            row["visible"] = Descriptions(native.Ranges(true));
            row["supported_selection"] = native.SupportedSelection();
            row["readonly"] = doc.Attribute(40015);
            row["hidden"] = doc.Attribute(40013);
            row["unsupported_font"] = native.Unsupported(doc.Attribute(40005));
        }
        object unused; row["value_pattern"] = editor.TryGetCurrentPattern(ValuePattern.Pattern, out unused);
        row["focused"] = editor.Current.HasKeyboardFocus; row["enabled"] = editor.Current.IsEnabled;
        row["process_id"] = editor.Current.ProcessId; row["automation_id"] = editor.Current.AutomationId;
        row["text_api"] = TextApi; row["event_observer"] = EventObserver;
        Trace("state.done");
        return row;
    }
    public static object Document(string key) { Keep(key, native.Document()); return Describe(Range(key)); }
    public static object Read(string key) { return Describe(Range(key)); }
    public static object GetText(string key, int maximum) { return Range(key).Text(maximum); }
    public static object Clone(string source, string key) { Keep(key, Range(source).Clone()); return Describe(Range(key)); }
    public static object Find(string source, string key, string text, bool backwards, bool ignoreCase)
    {
        NativeTextRange found = Range(source).FindText(text, backwards, ignoreCase);
        if (found == null) return null;
        Keep(key, found); return Describe(found);
    }
    public static object Expand(string key, int unit)
    { Range(key).Expand(unit); return Describe(Range(key)); }
    public static object Move(string key, int unit, int count)
    { var row = Map(); row["moved"] = Range(key).Move(unit, count); row["range"] = Describe(Range(key)); return row; }
    public static object Endpoint(string key, int endpoint, int unit, int count)
    { var row = Map(); row["moved"] = Range(key).Endpoint(endpoint, unit, count); row["range"] = Describe(Range(key)); return row; }
    public static object ByRange(string key, int endpoint, string other, int target)
    { Range(key).ByRange(endpoint, Range(other), target); return Describe(Range(key)); }
    public static object Compare(string key, string other)
    {
        var row = Map(); row["equal"] = Range(key).Compare(Range(other));
        row["start"] = Range(key).CompareEndpoints(0, Range(other), 0);
        row["end"] = Range(key).CompareEndpoints(1, Range(other), 1);
        return row;
    }
    public static object Select(string key, string operation)
    {
        if (operation == "select") Range(key).Select();
        else if (operation == "add") Range(key).Add();
        else if (operation == "remove") Range(key).Remove();
        else throw new InvalidOperationException("Unknown selection operation.");
        return true;
    }
    public static object Scroll(string key, bool top) { Range(key).Scroll(top); return true; }
    public static object Point(string key, int x, int y)
    { Keep(key, native.Point(x, y)); return Describe(Range(key)); }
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
        watching = false;
        try { Automation.RemoveAutomationEventHandler(TextPattern.TextChangedEvent, editor, handler); }
        finally { Automation.RemoveAutomationEventHandler(TextPattern.TextSelectionChangedEvent, editor, handler); }
    }
    public static void Close()
    {
        try { Unwatch(); }
        finally
        {
            foreach (var range in ranges.Values) range.Dispose();
            ranges.Clear();
            if (native != null) { native.Dispose(); native = null; }
            root = editor = null;
        }
    }
    public static object Stale(string key)
    {
        NativeTextRange r = Range(key);
        var results = new List<object>();
        string[] names = { "clone", "compare", "compare_endpoints", "expand", "find_attribute", "find_text", "attribute",
            "rectangles", "enclosing", "text", "move", "move_endpoint", "move_by_range", "select", "add", "remove", "scroll", "children" };
        // Each lambda stops at the corresponding COM API. In particular,
        // Enclosing/Children do not query properties after a successful return.
        Action[] actions = {
            () => { using (r.Clone()) { } }, () => { r.Compare(r); },
            () => { r.CompareEndpoints(0, r, 1); }, () => { r.Expand(0); },
            () => { using (r.FindAttribute(40015, false, false)) { } },
            () => { using (r.FindText("x", false, false)) { } }, () => { r.Attribute(40015); },
            () => { r.Rectangles(); }, () => { using (r.Enclosing()) { } }, () => { r.Text(-1); },
            () => { r.Move(0, 1); }, () => { r.Endpoint(0, 0, 1); },
            () => { r.ByRange(0, r, 1); }, () => { r.Select(); }, () => { r.Add(); }, () => { r.Remove(); },
            () => { r.Scroll(true); }, () => { using (r.Children()) { } }
        };
        for (int i = 0; i < actions.Length; i++) {
            var row = Map(); row["method"] = names[i];
            try { actions[i](); row["ok"] = true; }
            catch (Exception e) { row["ok"] = false; row["error"] = e.GetType().FullName; row["hresult"] = e.HResult; }
            results.Add(row);
        }
        return results.ToArray();
    }
}
