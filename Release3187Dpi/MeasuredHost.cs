using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using System.Web.Script.Serialization;

[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8", FrameworkDisplayName=".NET Framework 4.8")]
// Only the test host needs the production manifest. Both original executable
// files remain byte-for-byte identical to those produced by the native build.
internal sealed class MeasuredHost : IMessageFilter
{
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);
    private readonly HashSet<IntPtr> observed = new HashSet<IntPtr>();
    private readonly List<object> samples = new List<object>();

    public bool PreFilterMessage(ref Message message)
    {
        if (message.Msg != 0x000F || message.HWnd == IntPtr.Zero) return false;
        Control control = Control.FromHandle(message.HWnd);
        Form form = control == null ? null : control.FindForm();
        if (form == null || !form.Visible || !form.IsHandleCreated || form.IsDisposed) return false;
        string name = form.Name;
        if (name != "PerformanceSetup3187" && name != "NeonNotificationSettings3187" &&
            name != "PerformanceCalibration3187" && name != "PerformancePlayLocal3187" &&
            name != "PerformanceHistory3187") return false;
        if (observed.Add(form.Handle))
        {
            using (Graphics dc = form.CreateGraphics())
            {
                samples.Add(new { window = name, native_dpi = GetDpiForWindow(form.Handle),
                    graphics_x = dc.DpiX, graphics_y = dc.DpiY, font_points = form.Font.SizeInPoints });
            }
        }
        return false;
    }

    [STAThread]
    public static int Main(string[] args)
    {
        var test = Assembly.LoadFrom(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Pianino.RegressionTests.exe"));
        var observer = new MeasuredHost();
        Application.AddMessageFilter(observer);
        try
        {
            return (int)test.EntryPoint.Invoke(null, new object[] { new string[] { "--performance-ui3187" } });
        }
        finally
        {
            Application.RemoveMessageFilter(observer);
            File.WriteAllText(args[0], new JavaScriptSerializer().Serialize(observer.samples));
        }
    }
}
