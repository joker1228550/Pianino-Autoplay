using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Reflection;
using System.Web.Script.Serialization;
using System.Windows.Forms;

// Standalone .NET Framework observation of one newly created control only.
// No Pianino assembly is loaded and no native input or message pump is used.
internal static class NativeNumericGetterProbe3180
{
    [STAThread]
    private static int Main()
    {
        var report = new Dictionary<string, object>
        {
            { "schema", "pianino-numeric-getter-probe3180-v1" },
            { "status", "ERROR" },
            { "scope", "Instrumentation observer behavior only; not a cause or fix of native08 history failures." }
        };
        int exitCode = 1;
        try
        {
            Assembly assembly = typeof(NumericUpDown).Assembly;
            report["runtimeVersion"] = Environment.Version.ToString();
            report["winformsAssembly"] = assembly.FullName;
            report["winformsFileVersion"] = FileVersionInfo.GetVersionInfo(assembly.Location).FileVersion;
            report["is64BitProcess"] = Environment.Is64BitProcess;
            using (var numeric = new NumericUpDown { Minimum = 0, Maximum = 100, Value = 25 })
            {
                FieldInfo valueField = FindRawField(numeric, "currentValue", "_currentValue");
                FieldInfo userEditField = FindRawField(numeric, "userEdit", "_userEdit");
                report["rawValueFieldAvailable"] = valueField != null;
                report["rawUserEditFieldAvailable"] = userEditField != null;
                report["rawValueField"] = Describe(valueField);
                report["rawUserEditField"] = Describe(userEditField);
                TextBox editor = numeric.Controls.OfType<TextBox>().FirstOrDefault();
                report["editorAvailable"] = editor != null;
                if (valueField == null || userEditField == null || editor == null)
                {
                    report["status"] = "UNAVAILABLE";
                    report["reason"] = "Required backing fields or child editor unavailable; no fallback property read performed.";
                    exitCode = 2;
                }
                else
                {
                    int valueChanged = 0;
                    numeric.ValueChanged += (sender, args) => valueChanged++;
                    report["initial"] = Snapshot(numeric, valueField, userEditField, valueChanged);

                    // Editing the child text stages an ordinary pending edit.
                    // Do not call numeric.Text, Value, validation or focus here.
                    editor.Text = "26";
                    object valueBefore = valueField.GetValue(numeric);
                    object pendingBefore = userEditField.GetValue(numeric);
                    int eventsBefore = valueChanged;
                    report["beforeGetter"] = Snapshot(numeric, valueField, userEditField, valueChanged);
                    if (!(pendingBefore is bool) || !(bool)pendingBefore)
                    {
                        report["status"] = "UNAVAILABLE";
                        report["reason"] = "Child edit did not leave UserEdit pending; getter behavior was not probed.";
                        exitCode = 2;
                    }
                    else
                    {
                        // The single intentional getter read under investigation.
                        decimal returned = numeric.Value;
                        object valueAfter = valueField.GetValue(numeric);
                        object pendingAfter = userEditField.GetValue(numeric);
                        int eventsDuringRead = valueChanged - eventsBefore;
                        report["getterReturnedValue"] = returned;
                        report["afterGetter"] = Snapshot(numeric, valueField, userEditField, valueChanged);
                        report["valueChangedEventsDuringGetter"] = eventsDuringRead;
                        report["rawValueChangedDuringGetter"] = !Equals(valueBefore, valueAfter);
                        report["pendingEditClearedDuringGetter"] = pendingAfter is bool && !(bool)pendingAfter;
                        report["validationObserved"] = !Equals(valueBefore, valueAfter)
                            || (pendingAfter is bool && !(bool)pendingAfter) || eventsDuringRead != 0;
                        report["status"] = "OBSERVED";
                        exitCode = 0;
                    }
                }
            }
        }
        catch (Exception error)
        {
            report["status"] = "ERROR";
            report["errorType"] = error.GetType().FullName;
            exitCode = 1;
        }
        Console.WriteLine(new JavaScriptSerializer().Serialize(report));
        return exitCode;
    }

    private static Dictionary<string, object> Snapshot(NumericUpDown numeric, FieldInfo value, FieldInfo userEdit, int events)
    {
        return new Dictionary<string, object>
        {
            { "rawValue", value.GetValue(numeric) },
            { "rawUserEdit", userEdit.GetValue(numeric) },
            { "valueChangedEvents", events }
        };
    }

    private static FieldInfo FindRawField(object target, params string[] names)
    {
        for (Type type = target.GetType(); type != null; type = type.BaseType)
            foreach (string name in names)
            {
                FieldInfo field = type.GetField(name, BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.DeclaredOnly);
                if (field != null) return field;
            }
        return null;
    }

    private static string Describe(FieldInfo field)
    { return field == null ? null : field.DeclaringType.FullName + "." + field.Name; }
}
