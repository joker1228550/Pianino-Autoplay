# CI-only external client. No managed code or test authority is shipped in setup.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
if ([Threading.Thread]::CurrentThread.GetApartmentState() -ne 'MTA') { throw 'UIA requires MTA.' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class SetupOwnedWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr hwnd, uint relation);
}
'@
$script:root = $null
$script:ownerPid = 0
function Read-Element($element) {
    if ($element.Current.ProcessId -ne $script:ownerPid) { throw 'UIA process differs.' }
    $r = $element.Current.BoundingRectangle
    $value = $null
    $readonly = $null
    $pattern = $null
    if ($element.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) {
        $value = $pattern.Current.Value
        $readonly = $pattern.Current.IsReadOnly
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
        invoke = $invokable; value = $value; readonly = $readonly
    }
}
function Find-Control([string]$identity) {
    if ($null -eq $script:root) { throw 'UIA is not bound.' }
    $condition = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::AutomationIdProperty, $identity)
    $found = $script:root.FindAll([Windows.Automation.TreeScope]::Descendants, $condition)
    if ($found.Count -ne 1) { throw 'UIA control is absent or ambiguous.' }
    if ($found[0].Current.ProcessId -ne $script:ownerPid) { throw 'UIA child process differs.' }
    return $found[0]
}
[Console]::Out.WriteLine('{"ready":true,"apartment":"MTA","api":"System.Windows.Automation","surface":"native-setup"}')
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
