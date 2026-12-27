// Isolated Windows CI client. This code is never shipped with Pianino.
// Calls the real cross-process UI Automation APIs from an MTA.
// https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Automation;

public static class PianinoUiaClient
{
    static AutomationElement root;
    static int process;
    static IntPtr ownerWindow;
    static bool nativeSettings;
    static readonly object gate = new object();
    static readonly List<Dictionary<string, object>> events = new List<Dictionary<string, object>>();
    static readonly Dictionary<string, AutomationElement> retained = new Dictionary<string, AutomationElement>();
    static readonly Dictionary<string, ScrollItemPattern> retainedScrollItems = new Dictionary<string, ScrollItemPattern>();
    static readonly Dictionary<string, SelectionItemPattern> retainedSelections = new Dictionary<string, SelectionItemPattern>();
    static readonly Dictionary<string, InvokePattern> retainedInvokes = new Dictionary<string, InvokePattern>();
    static readonly Dictionary<string, TogglePattern> retainedToggles = new Dictionary<string, TogglePattern>();
    static readonly Dictionary<string, ValuePattern> retainedValues = new Dictionary<string, ValuePattern>();
    static bool overflow;
    static bool watching;
    static AutomationFocusChangedEventHandler focusHandler;
    static StructureChangedEventHandler structureHandler;
    static AutomationPropertyChangedEventHandler propertyHandler;

    static Dictionary<string, object> Map()
    {
        return new Dictionary<string, object>(StringComparer.Ordinal);
    }

    static bool Ours(string id)
    {
        string[] prefixes = { "home.", "studio.", "navigation.", "learning.", "settings.", "manual.", "workspace.", "export.", "data.", "calibration.", "library.", "playlist.", "source.", "selection.", "tracks.", "sound.", "appearance.", "roll.", "catalog.", "import.", "hud.", "controls.", "session.", "screen.", "versions.", "review.", "lesson.", "game.", "p09.", "rehearsal." };
        if (id == "pianino.studio") return true;
        foreach (string prefix in prefixes)
            if (id.StartsWith(prefix, StringComparison.Ordinal)) return true;
        return false;
    }

    static void Record(string kind, object sender, int eventId, int property)
    {
        try
        {
            AutomationElement element = sender as AutomationElement;
            if (element == null || element.Current.ProcessId != process) return;
            string id = element.Current.AutomationId;
            if (!Ours(id)) return;
            Dictionary<string, object> row = Map();
            row["kind"] = kind;
            row["automation_id"] = id;
            row["event_id"] = eventId;
            row["property_id"] = property;
            lock (gate)
            {
                if (events.Count >= 512) { overflow = true; return; }
                row["ordinal"] = events.Count + 1;
                events.Add(row);
            }
        }
        catch (ElementNotAvailableException) { }
        catch (InvalidOperationException) { }
        catch (System.Runtime.InteropServices.COMException) { }
    }

    public static object Bind(long handle, int expectedProcess)
    {
        Unwatch();
        nativeSettings = false;
        root = AutomationElement.FromHandle(new IntPtr(handle));
        process = expectedProcess;
        if (root == null || root.Current.ProcessId != process ||
            root.Current.AutomationId != "pianino.studio")
            throw new InvalidOperationException("The owned HWND has no Pianino UI Automation provider.");
        ownerWindow = new IntPtr(handle);
        return Read(root);
    }

    // Native settings keep the system's Win32 BUTTON provider. This bounded
    // alternate binding is CI-only and refuses every other HWND/class/process.
    public static object BindNativeSettings(long handle, int expectedProcess)
    {
        Unwatch();
        nativeSettings = false;
        root = AutomationElement.FromHandle(new IntPtr(handle));
        process = expectedProcess;
        if (root == null || root.Current.ProcessId != process ||
            (root.Current.ClassName != "Pianino.Neon.Keyboard.Timing.Settings" &&
             root.Current.ClassName != "Pianino.Neon.Midi.Import.Settings" &&
             root.Current.ClassName != "Pianino.Neon.Playback.Settings" &&
             root.Current.ClassName != "Pianino.Neon.Legacy.Timing" &&
             root.Current.ClassName != "Pianino.Neon.Catalog.Transfer" &&
             root.Current.ClassName != "Pianino.Neon.Recognition.M1" &&
             root.Current.ClassName != "Pianino.Neon.Recognition.Options" &&
             root.Current.ClassName != "Pianino.Neon.Diagnostics" &&
             root.Current.ClassName != "Pianino.Neon.Help" &&
             root.Current.ClassName != "Pianino.Neon.Audio.Diagnostics" &&
             root.Current.ClassName != "Pianino.Neon.Assist.Settings" &&
             root.Current.ClassName != "Pianino.Neon.Assist.Game" &&
             root.Current.ClassName != "Pianino.Neon.Models"))
            throw new InvalidOperationException("The owned HWND is not a supported native settings panel.");
        ownerWindow = new IntPtr(handle);
        nativeSettings = true;
        return Read(root);
    }

    static bool NativeControlId(string id)
    {
        // The system Win32 provider publishes child control IDs as decimal
        // strings. They are not canvas AutomationIds with a Pianino prefix.
        // This filter is used only inside the already bound native subtree.
        if (String.IsNullOrEmpty(id) || id.Length > 5 || id[0] == '0') return false;
        int value = 0;
        foreach (char digit in id)
        {
            if (digit < '0' || digit > '9') return false;
            value = value * 10 + digit - '0';
        }
        return value <= UInt16.MaxValue;
    }

    public static object Watch()
    {
        if (watching) throw new InvalidOperationException("Duplicate UIA subscription.");
        lock (gate) { events.Clear(); overflow = false; }
        focusHandler = delegate(object sender, AutomationFocusChangedEventArgs args)
        {
            Record("focus", sender, args.EventId.Id, 0);
        };
        structureHandler = delegate(object sender, StructureChangedEventArgs args)
        {
            Record("structure", sender, args.EventId.Id, (int)args.StructureChangeType);
        };
        propertyHandler = delegate(object sender, AutomationPropertyChangedEventArgs args)
        {
            Record("property", sender, args.EventId.Id, args.Property.Id);
        };
        // Registration and removal are performed on this same MTA command thread.
        // If registration partially fails, the command's finally still removes
        // the callbacks from this isolated client before it exits.
        watching = true;
        Automation.AddAutomationFocusChangedEventHandler(focusHandler);
        Automation.AddStructureChangedEventHandler(root, TreeScope.Subtree, structureHandler);
        Automation.AddAutomationPropertyChangedEventHandler(root, TreeScope.Subtree,
            propertyHandler, AutomationElement.NameProperty, AutomationElement.IsEnabledProperty,
            TogglePattern.ToggleStateProperty, SelectionItemPattern.IsSelectedProperty,
            ValuePattern.ValueProperty, RangeValuePattern.ValueProperty,
            AutomationElement.IsOffscreenProperty, ScrollPattern.VerticalScrollPercentProperty,
            ScrollPattern.VerticalViewSizeProperty, ScrollPattern.VerticallyScrollableProperty);
        return true;
    }

    public static object WatchValues(bool includeNames)
    {
        if (watching || nativeSettings) throw new InvalidOperationException("Need one owned semantic root.");
        lock (gate) { events.Clear(); overflow = false; }
        propertyHandler = delegate(object sender, AutomationPropertyChangedEventArgs args)
        {
            Record("property", sender, args.EventId.Id, args.Property.Id);
        };
        watching = true;
        AutomationProperty[] properties = includeNames
            ? new[] { ValuePattern.ValueProperty, AutomationElement.NameProperty }
            : new[] { ValuePattern.ValueProperty };
        Automation.AddAutomationPropertyChangedEventHandler(root, TreeScope.Subtree,
            propertyHandler, properties);
        return true;
    }

    public static void Unwatch()
    {
        if (!watching) return;
        // The lifetime of retained objects deliberately exceeds page/window removal.
        // RemoveAllEventHandlers affects this isolated client process only.
        Automation.RemoveAllEventHandlers();
        watching = false;
    }

    public static object Events()
    {
        Dictionary<string, object> result = Map();
        lock (gate)
        {
            result["overflow"] = overflow;
            result["records"] = events.ToArray();
        }
        return result;
    }

    static AutomationElement Find(string id)
    {
        if (id == "pianino.studio") return root;
        AutomationElementCollection matches = root.FindAll(TreeScope.Descendants,
            new PropertyCondition(AutomationElement.AutomationIdProperty, id));
        if (matches.Count != 1)
            throw new InvalidOperationException("Expected one live UIA element: " + id + " / " + matches.Count);
        return matches[0];
    }

    public static object Snapshot()
    {
        AutomationElementCollection all = root.FindAll(TreeScope.Subtree, Condition.TrueCondition);
        if (all.Count < 2 || all.Count > 512)
            throw new InvalidOperationException("Unbounded or empty accessible tree.");
        List<Dictionary<string, object>> nodes = new List<Dictionary<string, object>>();
        foreach (AutomationElement element in all)
            if (element.Current.ProcessId == process &&
                (nativeSettings ? NativeControlId(element.Current.AutomationId) : Ours(element.Current.AutomationId)))
                nodes.Add(Read(element));
        if (nativeSettings && nodes.Count == 0)
            throw new InvalidOperationException("The bound native panel has no accessible child controls.");
        Dictionary<string, object> result = Map();
        result["process_id"] = process;
        result["nodes"] = nodes.ToArray();
        AutomationElement focused = AutomationElement.FocusedElement;
        result["focused"] = focused != null && focused.Current.ProcessId == process
            ? focused.Current.AutomationId : "";
        return result;
    }

    static double[] Bounds(Rect rect, bool offscreen)
    {
        // Rect.Empty uses infinities in .NET, but JSON has no such numbers.
        // Preserve that state explicitly instead of serializing its coordinates.
        // https://learn.microsoft.com/en-us/dotnet/api/system.windows.rect.empty
        if (rect.IsEmpty)
        {
            if (!offscreen)
                throw new InvalidOperationException("Visible UIA element has an empty rectangle.");
            return new double[] { 0, 0, 0, 0 };
        }
        double[] bounds = { rect.X, rect.Y, rect.Width, rect.Height };
        if (Array.Exists(bounds, value => Double.IsNaN(value) || Double.IsInfinity(value)) ||
            rect.Width < 0 || rect.Height < 0 || (!offscreen && (rect.Width == 0 || rect.Height == 0)))
            throw new InvalidOperationException("UIA bounding rectangle is non-finite or has invalid area.");
        return bounds;
    }

    static Dictionary<string, object> Read(AutomationElement element)
    {
        // Preserve the original exception and HRESULT. A failed enumeration
        // never becomes a successful row or a new retry category. Context is
        // bounded to this owned client's numeric PID, ID and read operation;
        // names, values, document text and foreign windows are not included.
        Dictionary<string, object> context = Map();
        context["process_id"] = process;
        context["automation_id"] = "";
        context["stage"] = "current-info";
        try { return ReadCore(element, context); }
        catch (Exception error)
        {
            error.Data["pianino_uia_read"] = context;
            throw;
        }
    }

    static Dictionary<string, object> ReadCore(AutomationElement element, Dictionary<string, object> context)
    {
        AutomationElement.AutomationElementInformation info = element.Current;
        context["stage"] = "bounds";
        Rect rect = info.BoundingRectangle;
        bool offscreen = info.IsOffscreen;
        Dictionary<string, object> row = Map();
        context["stage"] = "identity";
        row["automation_id"] = info.AutomationId;
        string readId = row["automation_id"] as string;
        context["automation_id"] = readId == null ? "" : readId.Substring(0, Math.Min(readId.Length, 256));
        row["name"] = info.Name;
        context["stage"] = "control-type";
        row["control_type"] = info.ControlType.Id;
        context["stage"] = "properties";
        row["enabled"] = info.IsEnabled;
        row["focusable"] = info.IsKeyboardFocusable;
        row["focused"] = info.HasKeyboardFocus;
        row["offscreen"] = offscreen;
        row["control"] = info.IsControlElement;
        row["content"] = info.IsContentElement;
        row["process_id"] = info.ProcessId;
        row["bounds_empty"] = rect.IsEmpty;
        row["bounds"] = Bounds(rect, offscreen);
        row["runtime_id"] = element.GetRuntimeId();
        row["framework"] = info.FrameworkId;
        // NativeWindowHandle is an Int32 UIA property even in the x64 client.
        // Preserve its unsigned HWND bits in a JSON integer instead of
        // inferring a handle from the provider's opaque runtime identifier.
        row["native_window_handle"] = (long)unchecked((uint)info.NativeWindowHandle);
        row["class_name"] = info.ClassName;
        row["help"] = info.HelpText;
        context["stage"] = "parent";
        AutomationElement parent = TreeWalker.RawViewWalker.GetParent(element);
        row["parent"] = parent != null && parent.Current.ProcessId == process
            ? parent.Current.AutomationId : "";
        context["stage"] = "supported-patterns";
        AutomationPattern[] patterns = element.GetSupportedPatterns();
        row["patterns"] = Array.ConvertAll(patterns, p => p.Id);
        object value;
        context["stage"] = "toggle-pattern";
        if (element.TryGetCurrentPattern(TogglePattern.Pattern, out value))
            row["toggle"] = (int)((TogglePattern)value).Current.ToggleState;
        context["stage"] = "value-pattern";
        if (element.TryGetCurrentPattern(ValuePattern.Pattern, out value))
        {
            ValuePattern.ValuePatternInformation p = ((ValuePattern)value).Current;
            row["value"] = p.Value;
            row["value_readonly"] = p.IsReadOnly;
        }
        context["stage"] = "text-pattern";
        if (nativeSettings && element.TryGetCurrentPattern(TextPattern.Pattern, out value))
        {
            // A multiline Win32 EDIT exposes Document/TextPattern, not
            // ValuePattern. Read the actual complete UIA document, never a
            // window message, accessible name, visible fragment or selection.
            // https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.valuepattern.valuepatterninformation.value
            var range = ((TextPattern)value).DocumentRange;
            string content = range.GetText(32769);
            if (content == null || content.Length > 32768)
                throw new InvalidOperationException("Unbounded native UIA document.");
            object readOnly = range.GetAttributeValue(TextPattern.IsReadOnlyAttribute);
            row["document_text"] = content;
            row["document_readonly"] = readOnly is bool ? (object)(bool)readOnly : null;
            row["document_complete"] = true;
        }
        context["stage"] = "range-pattern";
        if (element.TryGetCurrentPattern(RangeValuePattern.Pattern, out value))
        {
            RangeValuePattern.RangeValuePatternInformation p = ((RangeValuePattern)value).Current;
            row["range"] = new double[] { p.Value, p.Minimum, p.Maximum, p.SmallChange, p.LargeChange };
            row["range_readonly"] = p.IsReadOnly;
        }
        context["stage"] = "selection-item-pattern";
        if (element.TryGetCurrentPattern(SelectionItemPattern.Pattern, out value))
        {
            SelectionItemPattern.SelectionItemPatternInformation p = ((SelectionItemPattern)value).Current;
            row["selected"] = p.IsSelected;
            // This is a live cross-process getter. Repeating it after a null
            // check can observe a retired tree and dereference a new null.
            context["stage"] = "selection-container";
            AutomationElement container = p.SelectionContainer;
            row["selection_container"] = container == null ? "" : container.Current.AutomationId;
        }
        context["stage"] = "selection-pattern";
        if (element.TryGetCurrentPattern(SelectionPattern.Pattern, out value))
        {
            SelectionPattern.SelectionPatternInformation p = ((SelectionPattern)value).Current;
            AutomationElement[] selection = p.GetSelection();
            if (selection.Length > 256) throw new InvalidOperationException("Unbounded UIA selection.");
            row["selection"] = Array.ConvertAll(selection, e => e.Current.AutomationId);
            if (nativeSettings && (root.Current.ClassName == "Pianino.Neon.Assist.Settings" ||
                                   root.Current.ClassName == "Pianino.Neon.Assist.Game"))
                row["selection_names"] = Array.ConvertAll(selection, e => e.Current.Name);
            row["multiple_selection"] = p.CanSelectMultiple;
            row["selection_required"] = p.IsSelectionRequired;
        }
        context["stage"] = "scroll-pattern";
        if (element.TryGetCurrentPattern(ScrollPattern.Pattern, out value))
        {
            ScrollPattern.ScrollPatternInformation p = ((ScrollPattern)value).Current;
            Dictionary<string, object> scroll = Map();
            scroll["horizontal_percent"] = p.HorizontalScrollPercent;
            scroll["horizontal_view_size"] = p.HorizontalViewSize;
            scroll["horizontal_scrollable"] = p.HorizontallyScrollable;
            scroll["vertical_percent"] = p.VerticalScrollPercent;
            scroll["vertical_view_size"] = p.VerticalViewSize;
            scroll["vertical_scrollable"] = p.VerticallyScrollable;
            row["scroll"] = scroll;
        }
        return row;
    }

    public static object Node(string id) { return Read(Find(id)); }

    public static object Keep(string id, string key)
    {
        if (retained.Count >= 16 || retained.ContainsKey(key))
            throw new InvalidOperationException("Retained UIA identity limit.");
        AutomationElement element = Find(id);
        Dictionary<string, object> row = Read(element);
        object pattern;
        bool scrollItem = element.TryGetCurrentPattern(ScrollItemPattern.Pattern, out pattern);
        if (scrollItem)
            retainedScrollItems.Add(key, (ScrollItemPattern)pattern);
        bool selectionItem = element.TryGetCurrentPattern(SelectionItemPattern.Pattern, out pattern);
        if (selectionItem)
            retainedSelections.Add(key, (SelectionItemPattern)pattern);
        bool invoke = element.TryGetCurrentPattern(InvokePattern.Pattern, out pattern);
        if (invoke)
            retainedInvokes.Add(key, (InvokePattern)pattern);
        bool toggle = element.TryGetCurrentPattern(TogglePattern.Pattern, out pattern);
        if (toggle)
            retainedToggles.Add(key, (TogglePattern)pattern);
        bool value = element.TryGetCurrentPattern(ValuePattern.Pattern, out pattern);
        if (value)
        {
            retainedValues.Add(key, (ValuePattern)pattern);
            row["retained_value"] = true;
        }
        retained.Add(key, element);
        row["retained_scroll_item"] = scrollItem;
        row["retained_selection_item"] = selectionItem;
        row["retained_invoke"] = invoke;
        row["retained_toggle"] = toggle;
        return row;
    }

    public static object RetainedInvoke(string key)
    {
        // Exercise the exact pattern captured while live, including after the
        // panel has changed. A fresh lookup could hide a stale action defect.
        InvokePattern pattern;
        if (!retainedInvokes.TryGetValue(key, out pattern))
            throw new InvalidOperationException("No Invoke pattern was retained while the element was live.");
        pattern.Invoke();
        return true;
    }

    public static object RetainedSetValue(string key, string text)
    {
        // Call the ValuePattern captured in Keep; never reacquire a provider
        // from the current screen when checking a retired metadata edit.
        ValuePattern pattern;
        if (!retainedValues.TryGetValue(key, out pattern))
            throw new InvalidOperationException("No Value pattern was retained while the element was live.");
        pattern.SetValue(text);
        return true;
    }

    public static object RetainedToggle(string key)
    {
        TogglePattern pattern;
        if (!retainedToggles.TryGetValue(key, out pattern))
            throw new InvalidOperationException("No Toggle pattern was retained while the element was live.");
        pattern.Toggle();
        return true;
    }

    public static object Retained(string key)
    {
        // A fresh property query, not a Cached value.
        retained[key].GetCurrentPropertyValue(AutomationElement.IsEnabledProperty, true);
        return Read(retained[key]);
    }

    public static object RetainedSelect(string key)
    {
        // Capture the real pattern while live. Reacquiring it after retirement
        // could fail before Select and would not exercise the stale action.
        SelectionItemPattern pattern;
        if (!retainedSelections.TryGetValue(key, out pattern))
            throw new InvalidOperationException("No SelectionItem pattern was retained while the element was live.");
        pattern.Select();
        return true;
    }

    public static object Point(double x, double y)
    {
        AutomationElement element = AutomationElement.FromPoint(new Point(x, y));
        if (element == null || element.Current.ProcessId != process)
            throw new InvalidOperationException("UIA hit point escaped the owned process.");
        return Read(element);
    }

    public static object Scroll(string id, int horizontal, int vertical)
    {
        ((ScrollPattern)Find(id).GetCurrentPattern(ScrollPattern.Pattern)).Scroll(
            (ScrollAmount)horizontal, (ScrollAmount)vertical);
        return true;
    }

    public static object ScrollPercent(string id, double horizontal, double vertical)
    {
        ((ScrollPattern)Find(id).GetCurrentPattern(ScrollPattern.Pattern)).SetScrollPercent(
            horizontal, vertical);
        return true;
    }

    public static object ScrollItem(string id)
    {
        ((ScrollItemPattern)Find(id).GetCurrentPattern(ScrollItemPattern.Pattern)).ScrollIntoView();
        return true;
    }

    public static object RetainedScrollItem(string key)
    {
        // Acquire while live in Keep, then exercise that same provider even
        // after retirement. Reacquiring a pattern can mask the stale-provider
        // exception as .NET's "Unsupported Pattern" before invoking it.
        ScrollItemPattern pattern;
        if (!retainedScrollItems.TryGetValue(key, out pattern))
            throw new InvalidOperationException("No ScrollItem pattern was retained while the element was live.");
        pattern.ScrollIntoView();
        return true;
    }

    // Request and read back AutoSetFocus=false on this isolated COM client.
    // Windows can still deliver provider Focus before AddToSelection, as the
    // bounded provider trace records. Application focus must not select a row;
    // the strict Add refusal must preserve the observed single selection.
    // https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-selectionitempattern_addtoselection
    // https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomation2-put_autosetfocus
    // ABI slots/GUIDs: Microsoft SDK UIAutomationClient.h (IUnknown included).
    static class NativeSelection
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
        delegate int PropertyCondition(IntPtr self, int property,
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
        delegate int RuntimeId(IntPtr self,
            [MarshalAs(UnmanagedType.SafeArray, SafeArraySubType = VarEnum.VT_I4)] out int[] value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int PatternAs(IntPtr self, int pattern, ref Guid iid, out IntPtr value);
        [UnmanagedFunctionPointer(CallingConvention.StdCall)]
        delegate int Action(IntPtr self);

        static T Method<T>(IntPtr instance, int slot) where T : class
        {
            if (instance == IntPtr.Zero) throw new InvalidOperationException("Missing COM UIA interface.");
            IntPtr address = Marshal.ReadIntPtr(Marshal.ReadIntPtr(instance), slot * IntPtr.Size);
            return (T)(object)Marshal.GetDelegateForFunctionPointer(address, typeof(T));
        }

        static void Check(int hresult)
        {
            if (hresult < 0) Marshal.ThrowExceptionForHR(hresult);
        }

        public static object Add(AutomationElement expected, string id)
        {
            if (!id.StartsWith("versions.item.", StringComparison.Ordinal))
                throw new ArgumentException("The focused COM probe accepts Versions items only.");
            int[] expectedRuntime = expected.GetRuntimeId();
            Guid clsid = new Guid("e22ad333-b25f-460c-83d0-0581107395c9");
            Guid automationIid = new Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a");
            Guid patternIid = new Guid("a8efa66a-0fda-421a-9194-38021f3578ea");
            IntPtr automation = IntPtr.Zero, nativeRoot = IntPtr.Zero, condition = IntPtr.Zero;
            IntPtr matches = IntPtr.Zero, element = IntPtr.Zero, pattern = IntPtr.Zero;
            bool initialized = false;
            try
            {
                int initialization = CoInitializeEx(IntPtr.Zero, 0);
                Check(initialization);
                initialized = true;
                if (initialization != 0 && initialization != 1)
                    throw new InvalidOperationException("Unexpected COM initialization result.");
                Check(CoCreateInstance(ref clsid, IntPtr.Zero, 1, ref automationIid, out automation));
                Check(Method<SetBoolean>(automation, 59)(automation, 0));
                int autoFocus;
                Check(Method<Integer>(automation, 58)(automation, out autoFocus));
                if (autoFocus != 0)
                    throw new InvalidOperationException("COM UIA automatic focus was not disabled.");
                Check(Method<FromHandle>(automation, 6)(automation, ownerWindow, out nativeRoot));
                int ownerPid;
                Check(Method<Integer>(nativeRoot, 20)(nativeRoot, out ownerPid));
                if (ownerPid != process) throw new InvalidOperationException("COM UIA owner changed.");
                Check(Method<PropertyCondition>(automation, 23)(automation, 30011, id, out condition));
                Check(Method<FindAll>(nativeRoot, 6)(nativeRoot, 4, condition, out matches));
                int count;
                Check(Method<Integer>(matches, 3)(matches, out count));
                if (count != 1) throw new InvalidOperationException("Expected one COM UIA target.");
                Check(Method<ElementAt>(matches, 4)(matches, 0, out element));
                int targetPid;
                Check(Method<Integer>(element, 20)(element, out targetPid));
                int[] runtime;
                Check(Method<RuntimeId>(element, 4)(element, out runtime));
                if (targetPid != process || runtime == null || runtime.Length == 0 || runtime.Length > 16 ||
                    expectedRuntime == null || runtime.Length != expectedRuntime.Length)
                    throw new InvalidOperationException("COM UIA target identity differs.");
                for (int index = 0; index < runtime.Length; index++)
                    if (runtime[index] != expectedRuntime[index])
                        throw new InvalidOperationException("COM UIA runtime identity changed.");
                Check(Method<PatternAs>(element, 14)(element, 10010, ref patternIid, out pattern));
                int selected;
                Check(Method<Integer>(pattern, 6)(pattern, out selected));
                if (selected != 0 && selected != 1)
                    throw new InvalidOperationException("Invalid COM UIA selection state.");
                int result = Method<Action>(pattern, 4)(pattern);
                Dictionary<string, object> evidence = Map();
                evidence["api"] = "IUIAutomationSelectionItemPattern";
                evidence["method"] = "AddToSelection";
                evidence["initialization_hresult"] = initialization;
                evidence["automation_clsid"] = clsid.ToString();
                evidence["automation_iid"] = automationIid.ToString();
                evidence["auto_set_focus"] = autoFocus != 0;
                evidence["owner_hwnd"] = ownerWindow.ToInt64();
                evidence["owner_pid"] = ownerPid;
                evidence["target_pid"] = targetPid;
                evidence["automation_id"] = id;
                evidence["runtime_id"] = runtime;
                evidence["matched_elements"] = count;
                evidence["pattern_id"] = 10010;
                evidence["pattern_iid"] = patternIid.ToString();
                evidence["selected_before"] = selected != 0;
                evidence["native_hresult"] = result;
                if (result < 0)
                {
                    Exception error = Marshal.GetExceptionForHR(result);
                    error.Data["pianino_uia_selection"] = evidence;
                    throw error;
                }
                return evidence;
            }
            finally
            {
                foreach (IntPtr value in new IntPtr[] { pattern, element, matches, condition, nativeRoot, automation })
                    if (value != IntPtr.Zero) Marshal.Release(value);
                if (initialized) CoUninitialize();
            }
        }
    }

    static bool AssistChoiceId(string id)
    {
        return nativeSettings &&
            ((root.Current.ClassName == "Pianino.Neon.Assist.Settings" &&
              (id == "1001" || id == "1002" || id == "1003")) ||
             (root.Current.ClassName == "Pianino.Neon.Assist.Game" &&
              (id == "1101" || id == "1102")));
    }

    static AutomationElement OwnedAssistChoice(string id, int handle)
    {
        AutomationElement element = Find(id);
        if (!AssistChoiceId(id) ||
            root.Current.ProcessId != process || new IntPtr(root.Current.NativeWindowHandle) != ownerWindow ||
            element.Current.ProcessId != process || element.Current.ControlType != ControlType.ComboBox ||
            element.Current.NativeWindowHandle != handle || element.Current.IsOffscreen)
            throw new InvalidOperationException("The Assist choice lost its owned native identity.");
        if (!element.Current.IsEnabled) throw new ElementNotEnabledException();
        return element;
    }

    static string[] ReadAssistSelection(string id, int handle)
    {
        var selection = (SelectionPattern)OwnedAssistChoice(id, handle).GetCurrentPattern(SelectionPattern.Pattern);
        return Array.ConvertAll(selection.Current.GetSelection(), e => e.Current.Name);
    }

    // Diagnostic queries only. Retain both the system provider's selection
    // and the actual combo/list state at each boundary; a discrepancy must
    // remain a failed action, never be repaired with CB_SETCURSEL.
    static class AssistNativeState
    {
        [StructLayout(LayoutKind.Sequential)]
        struct NativeRect { public int Left, Top, Right, Bottom; }
        [StructLayout(LayoutKind.Sequential)]
        struct ComboInfo
        {
            public uint Size;
            public NativeRect Item, Button;
            public uint ButtonState;
            public IntPtr Combo, Edit, List;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct NativePoint { public int X, Y; }
        [DllImport("user32.dll")]
        static extern bool GetComboBoxInfo(IntPtr hwnd, ref ComboInfo info);
        [DllImport("user32.dll")]
        static extern IntPtr SendMessageW(IntPtr hwnd, uint message, IntPtr wp, IntPtr lp);
        [DllImport("user32.dll")]
        static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")]
        static extern bool GetCursorPos(out NativePoint point);

        internal static object Read(string id, int handle)
        {
            OwnedAssistChoice(id, handle);
            ComboInfo info = new ComboInfo();
            info.Size = (uint)Marshal.SizeOf(typeof(ComboInfo));
            if (!GetComboBoxInfo(new IntPtr(handle), ref info) || info.Combo != new IntPtr(handle) || info.List == IntPtr.Zero)
                throw new InvalidOperationException("Assist native selection diagnostic lost its combo.");
            Dictionary<string, object> row = Map();
            row["combo_index"] = SendMessageW(info.Combo, 0x147, IntPtr.Zero, IntPtr.Zero).ToInt64();
            row["list_index"] = SendMessageW(info.List, 0x188, IntPtr.Zero, IntPtr.Zero).ToInt64();
            row["list_top"] = SendMessageW(info.List, 0x18e, IntPtr.Zero, IntPtr.Zero).ToInt64();
            row["expanded"] = SendMessageW(info.Combo, 0x157, IntPtr.Zero, IntPtr.Zero) != IntPtr.Zero;
            row["foreground_hwnd"] = GetForegroundWindow().ToInt64();
            row["owner_hwnd"] = ownerWindow.ToInt64();
            row["focused"] = OwnedAssistChoice(id, handle).Current.HasKeyboardFocus;
            NativePoint cursor;
            row["cursor"] = GetCursorPos(out cursor) ? new int[] { cursor.X, cursor.Y } : null;
            return row;
        }
    }

    static string[] AwaitAssistSelection(string id, int handle, string expected, Dictionary<string, object> evidence)
    {
        Stopwatch timer = Stopwatch.StartNew();
        string[] names;
        do
        {
            names = ReadAssistSelection(id, handle);
            evidence["after"] = names;
            evidence["selection_reads"] = (int)evidence["selection_reads"] + 1;
            if (names.Length == 1 && names[0] == expected) return names;
            System.Threading.Thread.Sleep(20);
        } while (timer.ElapsedMilliseconds < 2000);
        throw new InvalidOperationException("Assist choice did not settle on the requested item.");
    }

    // Select only an exact local difficulty/tempo or game difficulty control.
    // The game target selector is intentionally excluded. The
    // normal system patterns perform the interaction; no application state or
    // CB_SETCURSEL/WM_COMMAND shortcut is used. Retain actual selected names.
    // https://learn.microsoft.com/en-us/dotnet/framework/ui-automation/ui-automation-support-for-the-combobox-control-type
    static object SelectAssistIndex(AutomationElement element, string id, double number)
    {
        if (!AssistChoiceId(id) ||
            element.Current.ProcessId != process || element.Current.ControlType != ControlType.ComboBox)
            throw new InvalidOperationException("The owned element is not an Assist choice.");
        if (Double.IsNaN(number) || Double.IsInfinity(number) || number != Math.Floor(number) ||
            number < 0 || number > 5)
            throw new ArgumentOutOfRangeException("number");
        if (!element.Current.IsEnabled) throw new ElementNotEnabledException();
        int handle = element.Current.NativeWindowHandle;
        Dictionary<string, object> result = Map();
        result["api"] = "ExpandCollapsePattern/SelectionItemPattern";
        result["process_id"] = process;
        result["automation_id"] = id;
        result["index"] = (int)number;
        result["selection_reads"] = 0;
        result["focused_before_expand"] = false;
        result["after_collapse"] = false;
        Stopwatch elapsed = Stopwatch.StartNew();
        ExpandCollapsePattern dropdown = null;
        bool collapseRequested = false;
        try
        {
            // Focus the actual owned control before opening its list. Read
            // readiness only; no Select or Expand action is ever replayed.
            element = OwnedAssistChoice(id, handle);
            element.SetFocus();
            Stopwatch focus = Stopwatch.StartNew();
            while (!OwnedAssistChoice(id, handle).Current.HasKeyboardFocus)
            {
                if (focus.ElapsedMilliseconds >= 2000)
                    throw new InvalidOperationException("Assist choice did not receive keyboard focus.");
                System.Threading.Thread.Sleep(20);
            }
            result["focused_before_expand"] = true;
            result["before"] = ReadAssistSelection(id, handle);
            dropdown = (ExpandCollapsePattern)element.GetCurrentPattern(ExpandCollapsePattern.Pattern);
            dropdown.Expand();
            Stopwatch expanded = Stopwatch.StartNew();
            while (dropdown.Current.ExpandCollapseState != ExpandCollapseState.Expanded)
            {
                OwnedAssistChoice(id, handle);
                if (expanded.ElapsedMilliseconds >= 2000)
                    throw new InvalidOperationException("Assist choice list did not expand.");
                System.Threading.Thread.Sleep(20);
            }
            AutomationElementCollection items = element.FindAll(TreeScope.Descendants,
                new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.ListItem));
            if (items.Count < 1 || items.Count > 6 || number >= items.Count)
                throw new InvalidOperationException("Assist choice item count or index differs.");
            string[] names = new string[items.Count];
            for (int i = 0; i < items.Count; ++i)
            {
                if (items[i].Current.ProcessId != process || String.IsNullOrEmpty(items[i].Current.Name))
                    throw new InvalidOperationException("Assist choice escaped its owned process.");
                names[i] = items[i].Current.Name;
            }
            result["items"] = names;
            result["native_before_select"] = AssistNativeState.Read(id, handle);
            Rect selectedBounds = items[(int)number].Current.BoundingRectangle;
            result["selected_item_bounds"] = Bounds(selectedBounds, items[(int)number].Current.IsOffscreen);
            ((SelectionItemPattern)items[(int)number].GetCurrentPattern(SelectionItemPattern.Pattern)).Select();
            result["native_after_select"] = AssistNativeState.Read(id, handle);
            result["before_collapse"] = AwaitAssistSelection(id, handle, names[(int)number], result);
            collapseRequested = true;
            dropdown.Collapse();
            Stopwatch closed = Stopwatch.StartNew();
            while (dropdown.Current.ExpandCollapseState != ExpandCollapseState.Collapsed)
            {
                OwnedAssistChoice(id, handle);
                if (closed.ElapsedMilliseconds >= 2000)
                    throw new InvalidOperationException("Assist choice list did not collapse.");
                System.Threading.Thread.Sleep(20);
            }
            // A native list can restore its old selection when it collapses.
            // Only the fresh selected name after that boundary is evidence.
            result["after"] = AwaitAssistSelection(id, handle, names[(int)number], result);
            result["after_collapse"] = true;
            result["native_after_collapse"] = AssistNativeState.Read(id, handle);
            result["selection_elapsed_ms"] = elapsed.ElapsedMilliseconds;
            return result;
        }
        catch (Exception error)
        {
            try { result["native_failure"] = AssistNativeState.Read(id, handle); }
            catch (Exception diagnostic) { result["native_diagnostic_error"] = diagnostic.GetType().FullName + ": " + diagnostic.Message; }
            result["selection_elapsed_ms"] = elapsed.ElapsedMilliseconds;
            error.Data["pianino_uia_selection"] = result;
            throw;
        }
        finally
        {
            if (dropdown != null && !collapseRequested)
            {
                // Diagnostic cleanup must not replace the original failure.
                try { dropdown.Collapse(); }
                catch (Exception cleanup) { result["collapse_cleanup_error"] = cleanup.GetType().FullName + ": " + cleanup.Message; }
            }
        }
    }

    public static object Action(string operation, string id, string text, double number)
    {
        AutomationElement element = Find(id);
        switch (operation)
        {
            case "focus": element.SetFocus(); break;
            case "invoke": ((InvokePattern)element.GetCurrentPattern(InvokePattern.Pattern)).Invoke(); break;
            case "toggle": ((TogglePattern)element.GetCurrentPattern(TogglePattern.Pattern)).Toggle(); break;
            case "select": ((SelectionItemPattern)element.GetCurrentPattern(SelectionItemPattern.Pattern)).Select(); break;
            case "add-selection": ((SelectionItemPattern)element.GetCurrentPattern(SelectionItemPattern.Pattern)).AddToSelection(); break;
            case "com-add-selection": return NativeSelection.Add(element, id);
            case "remove-selection": ((SelectionItemPattern)element.GetCurrentPattern(SelectionItemPattern.Pattern)).RemoveFromSelection(); break;
            case "set-value": ((ValuePattern)element.GetCurrentPattern(ValuePattern.Pattern)).SetValue(text); break;
            case "range": ((RangeValuePattern)element.GetCurrentPattern(RangeValuePattern.Pattern)).SetValue(number); break;
            case "select-index": return SelectAssistIndex(element, id, number);
            default: throw new ArgumentException("Unknown UIA operation.");
        }
        return true;
    }
}
