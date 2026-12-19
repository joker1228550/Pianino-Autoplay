# CI-only external client. No managed code or test authority is shipped in setup.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
if ([Threading.Thread]::CurrentThread.GetApartmentState() -ne 'MTA') { throw 'UIA requires MTA.' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
$references = @(
    [Windows.Automation.AutomationElement].Assembly.Location,
    [Windows.Automation.AutomationPattern].Assembly.Location,
    [Windows.Rect].Assembly.Location
) | Select-Object -Unique
Add-Type -ReferencedAssemblies $references @'
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Automation;
public static class SetupOwnedWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr hwnd, uint relation);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hwnd, int identity);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr hwnd, StringBuilder value, int maximum);
    public static string ClassName(IntPtr hwnd) {
        StringBuilder value = new StringBuilder(128);
        if (GetClassName(hwnd, value, value.Capacity) == 0) throw new InvalidOperationException("Native class absent.");
        return value.ToString();
    }
    public static void RegisterSystemProviders() {
        // Register only the Microsoft proxy assembly matching the loaded UIA
        // runtime, before any AutomationElement call from dynamic PowerShell.
        var identity = typeof(AutomationElement).Assembly.GetName();
        identity.Name = "UIAutomationClientsideProviders";
        ClientSettings.RegisterClientSideProviderAssembly(identity);
        var assembly = System.Reflection.Assembly.Load(identity);
        var type = assembly.GetType(identity.Name + ".UIAutomationClientSideProviders", true);
        var providers = (ClientSideProviderDescription[])type.GetField("ClientSideProviderDescriptionTable").GetValue(null);
        bool edit = false, button = false;
        foreach (var provider in providers) {
            edit |= String.Equals(provider.ClassName, "edit", StringComparison.OrdinalIgnoreCase);
            button |= String.Equals(provider.ClassName, "button", StringComparison.OrdinalIgnoreCase);
        }
        if (!edit || !button) throw new InvalidOperationException("System Win32 proxies absent.");
    }
}
'@
[SetupOwnedWindow]::RegisterSystemProviders()
$script:root = $null
$script:ownerPid = 0
function Read-Element($element) {
    if ($element.Current.ProcessId -ne $script:ownerPid) { throw 'UIA process differs.' }
    $r = $element.Current.BoundingRectangle
    $value = $null
    $readonly = $null
    $pattern = $null
    $hasValue = $element.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)
    if ($hasValue) {
        $value = $pattern.Current.Value
        $readonly = $pattern.Current.IsReadOnly
    }
    $text = $null
    $textReadonly = $null
    $textPattern = $null
    $hasText = $element.TryGetCurrentPattern([Windows.Automation.TextPattern]::Pattern, [ref]$textPattern)
    if ($hasText) {
        $range = $textPattern.DocumentRange
        $text = $range.GetText(-1)
        $attribute = $range.GetAttributeValue([Windows.Automation.TextPattern]::IsReadOnlyAttribute)
        if ($attribute -is [bool]) { $textReadonly = $attribute }
    }
    $invoke = $null
    $invokable = $element.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$invoke)
    return @{
        id = $element.Current.AutomationId; name = $element.Current.Name
        class = $element.Current.ClassName; framework = $element.Current.FrameworkId
        control_type = $element.Current.ControlType.ProgrammaticName
        hwnd = $element.Current.NativeWindowHandle; pid = $element.Current.ProcessId
        enabled = $element.Current.IsEnabled; focused = $element.Current.HasKeyboardFocus
        focusable = $element.Current.IsKeyboardFocusable
        bounds = @($r.X, $r.Y, $r.Width, $r.Height)
        invoke = $invokable; value_pattern = $hasValue; value = $value; readonly = $readonly
        text_pattern = $hasText; text = $text; text_readonly = $textReadonly
    }
}
function Find-Control([string]$identity) {
    if ($null -eq $script:root) { throw 'UIA is not bound.' }
    $condition = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::AutomationIdProperty, $identity)
    $found = $script:root.FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
    if ($found.Count -ne 1) { throw 'UIA control is absent or ambiguous.' }
    if ($found[0].Current.ProcessId -ne $script:ownerPid) { throw 'UIA child process differs.' }
    $native = [SetupOwnedWindow]::GetDlgItem([IntPtr]$script:root.Current.NativeWindowHandle, [int]$identity)
    [uint32]$nativePid = 0
    $null = [SetupOwnedWindow]::GetWindowThreadProcessId($native, [ref]$nativePid)
    if ($native -eq [IntPtr]::Zero -or $nativePid -ne $script:ownerPid -or
        $found[0].Current.NativeWindowHandle -ne $native.ToInt64() -or
        $found[0].Current.ClassName -ine [SetupOwnedWindow]::ClassName($native)) { throw 'UIA/native child identity differs.' }
    return $found[0]
}
[Console]::Out.WriteLine('{"ready":true,"apartment":"MTA","api":"System.Windows.Automation","surface":"native-setup","win32_proxies":"registered-system-defaults"}')
$count = 0
while ($null -ne ($line = [Console]::In.ReadLine())) {
    $count++
    if ($count -gt 128 -or $line.Length -gt 4096) { throw 'UIA request bound exceeded.' }
    $request = $null
    try {
        $request = $line | ConvertFrom-Json
        $result = $null
        switch ([string]$request.op) {
            'bind' {
                $script:root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr][long]$request.hwnd)
                $script:ownerPid = [int]$request.pid
                if ($script:root.Current.ClassName -cne 'PianinoNativeSetup1' -or $script:root.Current.NativeWindowHandle -ne [long]$request.hwnd) { throw 'Wrong setup HWND.' }
                $result = Read-Element $script:root
            }
            'bind-dialog' {
                $script:root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr][long]$request.hwnd)
                $script:ownerPid = [int]$request.pid
                if ($script:root.Current.ClassName -cne '#32770' -or [SetupOwnedWindow]::GetWindow([IntPtr][long]$request.hwnd, 4).ToInt64() -ne [long]$request.owner) { throw 'Wrong owned confirmation HWND.' }
                $result = Read-Element $script:root
            }
            'node' { $result = Read-Element (Find-Control ([string]$request.id)) }
            'snapshot' {
                $result = @()
                foreach ($identity in $request.ids) { $result += Read-Element (Find-Control ([string]$identity)) }
            }
            'focus' { (Find-Control ([string]$request.id)).SetFocus(); $result = $true }
            'invoke' {
                $element = Find-Control ([string]$request.id)
                $pattern = $element.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
                $pattern.Invoke(); $result = $true
            }
            'set-value' {
                $element = Find-Control ([string]$request.id)
                $pattern = $element.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
                $pattern.SetValue([string]$request.value); $result = $true
            }
            'quit' { $result = $true }
            default { throw 'Unknown UIA operation.' }
        }
        $response = @{ ok = $true; result = $result }
    } catch {
        $cause = $_.Exception
        while ($null -ne $cause.InnerException) { $cause = $cause.InnerException }
        $response = @{ ok = $false; error = $cause.GetType().FullName; hresult = $cause.HResult; message = $cause.Message }
    }
    [Console]::Out.WriteLine(($response | ConvertTo-Json -Compress -Depth 12))
    if ($null -ne $request -and $request.op -eq 'quit') { break }
}
