// Isolated CI instrumentation, never shipped. Uses the real Windows UIA client
// on its MTA. Retained ranges deliberately cross the process boundary.
using System;
using System.Collections.Generic;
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
    public static object Bind(long hwnd, int pid)
    {
        Unwatch(); process = pid;
        root = AutomationElement.FromHandle(new IntPtr(hwnd));
        if (root.Current.ProcessId != pid || root.Current.AutomationId != "pianino.studio")
            throw new InvalidOperationException("Not an owned Pianino root.");
        editor = root.FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.AutomationIdProperty, "source.text"));
        if (editor == null || editor.Current.ProcessId != pid || editor.Current.ControlType != ControlType.Edit)
            throw new InvalidOperationException("Text editor is absent.");
        pattern = (TextPattern)editor.GetCurrentPattern(TextPattern.Pattern);
        return State();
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
        var row = Map(); row["text"] = Text(range, -1);
        TextPatternRange prefix = pattern.DocumentRange;
        prefix.MoveEndpointByRange(TextPatternRangeEndpoint.End, range, TextPatternRangeEndpoint.Start);
        row["start"] = Text(prefix, -1).Length;
        prefix = pattern.DocumentRange;
        prefix.MoveEndpointByRange(TextPatternRangeEndpoint.End, range, TextPatternRangeEndpoint.End);
        row["end"] = Text(prefix, -1).Length;
        Rect[] rectangles = range.GetBoundingRectangles();
        if (rectangles.Length > 128) throw new InvalidOperationException("Text rectangle bound.");
        row["rectangles"] = Array.ConvertAll(rectangles, r => new double[] { r.X, r.Y, r.Width, r.Height });
        row["enclosing"] = range.GetEnclosingElement().Current.AutomationId;
        row["children"] = range.GetChildren().Length;
        return row;
    }
    public static object State()
    {
        var row = Map(); TextPatternRange doc = pattern.DocumentRange;
        row["document"] = Text(doc, -1); row["utf16_length"] = Text(doc, -1).Length;
        row["selection"] = Array.ConvertAll(pattern.GetSelection(), r => Describe(r));
        row["visible"] = Array.ConvertAll(pattern.GetVisibleRanges(), r => Describe(r));
        row["supported_selection"] = (int)pattern.SupportedTextSelection;
        row["readonly"] = doc.GetAttributeValue(TextPattern.IsReadOnlyAttribute);
        row["hidden"] = doc.GetAttributeValue(TextPattern.IsHiddenAttribute);
        row["unsupported_font"] = Object.ReferenceEquals(doc.GetAttributeValue(TextPattern.FontNameAttribute), AutomationElement.NotSupported);
        object unused; row["value_pattern"] = editor.TryGetCurrentPattern(ValuePattern.Pattern, out unused);
        row["focused"] = editor.Current.HasKeyboardFocus; row["enabled"] = editor.Current.IsEnabled;
        row["process_id"] = editor.Current.ProcessId; row["automation_id"] = editor.Current.AutomationId;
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
