using System;
using System.Drawing;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Windows.Forms;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Only documented per-window DWM attributes; native caption buttons,
    // resize borders, system menu and hit-testing remain owned by Windows.
    // Microsoft documents attributes 20/34/35/36 from Windows 11 build 22000:
    // https://learn.microsoft.com/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute
    // https://learn.microsoft.com/windows/win32/api/dwmapi/nf-dwmapi-dwmsetwindowattribute
    // Older Windows may reject individual attributes. Their HRESULT is kept
    // for native diagnostics; no undocumented ordinals/attribute 19 fallback.
    internal static class StudioWindowChrome3180
    {
        private const int UseImmersiveDarkMode = 20, BorderColor = 34, CaptionColor = 35, TextColor = 36;
        private const int SystemDefaultColor = -1;
        private static readonly ConditionalWeakTable<Form, Binding> bindings = new ConditionalWeakTable<Form, Binding>();

        internal static void Attach(Form form)
        {
            if (form == null || form.IsDisposed || form.Disposing) return;
            // Literal R2 colors deliberately avoid Settings/StudioTheme access:
            // the migration window runs before the user's profile is loaded.
            bindings.GetValue(form, value => new Binding(value)).Apply();
        }

        internal static string Report3180(Form form)
        {
            Binding value;
            return form != null && bindings.TryGetValue(form, out value) ? value.Report : "Not attached";
        }

        private sealed class Binding
        {
            private readonly Form form;
            private bool applying, active;
            internal string Report = "Waiting for native window";

            internal Binding(Form owner)
            {
                form = owner; active = Form.ActiveForm == form;
                form.HandleCreated += OnChanged;
                form.Shown += OnChanged;
                form.SystemColorsChanged += OnChanged;
                form.Activated += OnActivated;
                form.Deactivate += OnDeactivated;
                form.Disposed += OnDisposed;
            }

            private void OnChanged(object sender, EventArgs args) { Apply(); }
            private void OnActivated(object sender, EventArgs args) { active = true; Apply(); }
            private void OnDeactivated(object sender, EventArgs args) { active = false; Apply(); }
            private void OnDisposed(object sender, EventArgs args)
            {
                form.HandleCreated -= OnChanged; form.Shown -= OnChanged; form.SystemColorsChanged -= OnChanged;
                form.Activated -= OnActivated; form.Deactivate -= OnDeactivated; form.Disposed -= OnDisposed;
                bindings.Remove(form);
            }

            internal void Apply()
            {
                if (applying || form.IsDisposed || form.Disposing || !form.IsHandleCreated || form.InvokeRequired) return;
                if (Environment.OSVersion.Platform != PlatformID.Win32NT)
                { Report = "System caption: non-Windows platform"; return; }
                if (!form.TopLevel || form.FormBorderStyle == FormBorderStyle.None)
                { Report = "Skipped embedded/borderless window"; return; }
                applying = true;
                try
                {
                    IntPtr handle = form.Handle;
                    uint process;
                    if (GetWindowThreadProcessId(handle, out process) == 0 || process != GetCurrentProcessId())
                    { Report = "Skipped window outside the application process"; return; }
                    bool contrast = SystemInformation.HighContrast;
                    int dark = contrast ? 0 : 1;
                    int caption = contrast ? SystemDefaultColor : ColorRef(Color.FromArgb(8, 13, 25));
                    int text = contrast ? SystemDefaultColor : ColorRef(active ? Color.FromArgb(244, 247, 255) : Color.FromArgb(161, 178, 205));
                    int border = contrast ? SystemDefaultColor : ColorRef(active ? Color.FromArgb(47, 65, 92) : Color.FromArgb(31, 46, 70));
                    int darkResult = DwmSetWindowAttribute(handle, UseImmersiveDarkMode, ref dark, sizeof(int));
                    int captionResult = DwmSetWindowAttribute(handle, CaptionColor, ref caption, sizeof(int));
                    int textResult = DwmSetWindowAttribute(handle, TextColor, ref text, sizeof(int));
                    int borderResult = DwmSetWindowAttribute(handle, BorderColor, ref border, sizeof(int));
                    Report = (contrast ? "System high-contrast caption" : "Own native caption")
                        + "; dark=" + Result(darkResult) + "; caption=" + Result(captionResult)
                        + "; text=" + Result(textResult) + "; border=" + Result(borderResult);
                }
                catch (DllNotFoundException) { Report = "System caption: DWM unavailable"; }
                catch (EntryPointNotFoundException) { Report = "System caption: DWM entry point unavailable"; }
                catch (BadImageFormatException) { Report = "System caption: unsupported DWM library"; }
                finally { applying = false; }
            }
        }

        private static int ColorRef(Color color) { return color.R | color.G << 8 | color.B << 16; }
        private static string Result(int value) { return value == 0 ? "S_OK" : "0x" + unchecked((uint)value).ToString("X8"); }

        [DllImport("dwmapi.dll", ExactSpelling = true)]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);
        [DllImport("user32.dll", ExactSpelling = true)]
        private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
        [DllImport("kernel32.dll", ExactSpelling = true)]
        private static extern uint GetCurrentProcessId();
    }
}
