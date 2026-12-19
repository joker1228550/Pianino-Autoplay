// Isolated Windows CI client. This code is never shipped with Pianino.
// Calls the real cross-process System.Windows.Automation API from an MTA.
// https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;

public static class PianinoUiaClient
{
    static AutomationElement root;
    static int process;
    static readonly object gate = new object();
    static readonly List<Dictionary<string, object>> events = new List<Dictionary<string, object>>();
    static readonly Dictionary<string, AutomationElement> retained = new Dictionary<string, AutomationElement>();
    static readonly Dictionary<string, ScrollItemPattern> retainedScrollItems = new Dictionary<string, ScrollItemPattern>();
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
        string[] prefixes = { "home.", "studio.", "library.", "source.", "hud.", "controls.", "session.", "screen.", "versions." };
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
        root = AutomationElement.FromHandle(new IntPtr(handle));
        process = expectedProcess;
        if (root == null || root.Current.ProcessId != process ||
            root.Current.AutomationId != "pianino.studio")
            throw new InvalidOperationException("The owned HWND has no Pianino UI Automation provider.");
        return Read(root);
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
            if (element.Current.ProcessId == process && Ours(element.Current.AutomationId))
                nodes.Add(Read(element));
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
        AutomationElement.AutomationElementInformation info = element.Current;
        Rect rect = info.BoundingRectangle;
        bool offscreen = info.IsOffscreen;
        Dictionary<string, object> row = Map();
        row["automation_id"] = info.AutomationId;
        row["name"] = info.Name;
        row["control_type"] = info.ControlType.Id;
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
        row["help"] = info.HelpText;
        AutomationElement parent = TreeWalker.RawViewWalker.GetParent(element);
        row["parent"] = parent != null && parent.Current.ProcessId == process
            ? parent.Current.AutomationId : "";
        AutomationPattern[] patterns = element.GetSupportedPatterns();
        row["patterns"] = Array.ConvertAll(patterns, p => p.Id);
        object value;
        if (element.TryGetCurrentPattern(TogglePattern.Pattern, out value))
            row["toggle"] = (int)((TogglePattern)value).Current.ToggleState;
        if (element.TryGetCurrentPattern(ValuePattern.Pattern, out value))
        {
            ValuePattern.ValuePatternInformation p = ((ValuePattern)value).Current;
            row["value"] = p.Value;
            row["value_readonly"] = p.IsReadOnly;
        }
        if (element.TryGetCurrentPattern(RangeValuePattern.Pattern, out value))
        {
            RangeValuePattern.RangeValuePatternInformation p = ((RangeValuePattern)value).Current;
            row["range"] = new double[] { p.Value, p.Minimum, p.Maximum, p.SmallChange, p.LargeChange };
            row["range_readonly"] = p.IsReadOnly;
        }
        if (element.TryGetCurrentPattern(SelectionItemPattern.Pattern, out value))
        {
            SelectionItemPattern.SelectionItemPatternInformation p = ((SelectionItemPattern)value).Current;
            row["selected"] = p.IsSelected;
            row["selection_container"] = p.SelectionContainer == null ? "" : p.SelectionContainer.Current.AutomationId;
        }
        if (element.TryGetCurrentPattern(SelectionPattern.Pattern, out value))
        {
            SelectionPattern.SelectionPatternInformation p = ((SelectionPattern)value).Current;
            AutomationElement[] selection = p.GetSelection();
            if (selection.Length > 256) throw new InvalidOperationException("Unbounded UIA selection.");
            row["selection"] = Array.ConvertAll(selection, e => e.Current.AutomationId);
            row["multiple_selection"] = p.CanSelectMultiple;
            row["selection_required"] = p.IsSelectionRequired;
        }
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
        retained.Add(key, element);
        row["retained_scroll_item"] = scrollItem;
        return row;
    }

    public static object Retained(string key)
    {
        // A fresh property query, not a Cached value.
        retained[key].GetCurrentPropertyValue(AutomationElement.IsEnabledProperty, true);
        return Read(retained[key]);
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
            case "remove-selection": ((SelectionItemPattern)element.GetCurrentPattern(SelectionItemPattern.Pattern)).RemoveFromSelection(); break;
            case "set-value": ((ValuePattern)element.GetCurrentPattern(ValuePattern.Pattern)).SetValue(text); break;
            case "range": ((RangeValuePattern)element.GetCurrentPattern(RangeValuePattern.Pattern)).SetValue(number); break;
            default: throw new ArgumentException("Unknown UIA operation.");
        }
        return true;
    }
}
