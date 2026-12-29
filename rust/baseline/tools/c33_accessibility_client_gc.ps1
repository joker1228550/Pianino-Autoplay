# Only a cross-process CI probe; this script and its managed client are not shipped.
# The product implements its provider in Rust and uses the system UIAutomationCore.
param([ValidateSet(256,8192)][int]$MaxCommands = 256)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture
if ([System.Threading.Thread]::CurrentThread.GetApartmentState() -ne 'MTA') {
    throw 'The isolated UIA client must run in an MTA.'
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
$references = @(
    [System.Windows.Automation.AutomationElement].Assembly.Location,
    [System.Windows.Automation.AutomationPattern].Assembly.Location,
    [System.Windows.Rect].Assembly.Location,
    [System.Diagnostics.Stopwatch].Assembly.Location
) | Select-Object -Unique
Add-Type -Path (Join-Path $PSScriptRoot 'accessibility_client.cs') -ReferencedAssemblies $references
[Console]::Out.WriteLine('{"ready":true,"apartment":"MTA","api":"System.Windows.Automation"}')
$commandCount = 0
try {
    while ($null -ne ($line = [Console]::In.ReadLine())) {
        $commandCount++
        if ($line.Length -gt 4096 -or $commandCount -gt $MaxCommands) {
            throw 'UIA command channel exceeded its bound.'
        }
        $timer = [System.Diagnostics.Stopwatch]::StartNew()
        $request = $null
        try {
            $request = $line | ConvertFrom-Json
            $result = $null
            switch ([string]$request.op) {
                'bind' { $result = [PianinoUiaClient]::Bind([long]$request.hwnd, [int]$request.pid) }
                'bind-native-settings' { $result = [PianinoUiaClient]::BindNativeSettings([long]$request.hwnd, [int]$request.pid) }
                'watch' { $result = [PianinoUiaClient]::Watch() }
                'watch-values' { $result = [PianinoUiaClient]::WatchValues($false) }
                'watch-values-and-names' { $result = [PianinoUiaClient]::WatchValues($true) }
                'snapshot' { $result = [PianinoUiaClient]::Snapshot() }
                'node' { $result = [PianinoUiaClient]::Node([string]$request.id) }
                'keep' { $result = [PianinoUiaClient]::Keep([string]$request.id, [string]$request.key) }
                'retained' { $result = [PianinoUiaClient]::Retained([string]$request.key) }
                'retained-select' { $result = [PianinoUiaClient]::RetainedSelect([string]$request.key) }
                'retained-invoke' { $result = [PianinoUiaClient]::RetainedInvoke([string]$request.key) }
                'retained-toggle' { $result = [PianinoUiaClient]::RetainedToggle([string]$request.key) }
                'scroll' { $result = [PianinoUiaClient]::Scroll([string]$request.id, [int]$request.horizontal, [int]$request.vertical) }
                'scroll-percent' { $result = [PianinoUiaClient]::ScrollPercent([string]$request.id, [double]$request.horizontal, [double]$request.vertical) }
                'scroll-item' { $result = [PianinoUiaClient]::ScrollItem([string]$request.id) }
                'retained-scroll-item' { $result = [PianinoUiaClient]::RetainedScrollItem([string]$request.key) }
                'point' { $result = [PianinoUiaClient]::Point([double]$request.x, [double]$request.y) }
                'events' { $result = [PianinoUiaClient]::Events() }
                'unwatch' { [PianinoUiaClient]::Unwatch(); $result = $true }
                'diagnostic-client-gc' {
                    # Isolated CI client only: no product process actions,
                    # retained UIA root and explicit retained objects untouched.
                    $before = [GC]::GetTotalMemory($false)
                    [GC]::Collect()
                    [GC]::WaitForPendingFinalizers()
                    [GC]::Collect()
                    $result = @{ before_bytes = $before; after_bytes = [GC]::GetTotalMemory($false) }
                }
                'quit' { [PianinoUiaClient]::Unwatch(); $result = $true }
                default {
                    $result = [PianinoUiaClient]::Action([string]$request.op, [string]$request.id,
                        [string]$request.text, [double]$request.number)
                }
            }
            $response = @{ ok = $true; result = $result; elapsed_ms = $timer.Elapsed.TotalMilliseconds }
        } catch {
            $cause = $_.Exception
            while ($null -ne $cause.InnerException) { $cause = $cause.InnerException }
            $response = @{ ok = $false; error = $cause.GetType().FullName; hresult = $cause.HResult;
                message = $cause.Message; elapsed_ms = $timer.Elapsed.TotalMilliseconds }
            if ($cause.Data.Contains('pianino_uia_selection')) {
                $response.native_selection = $cause.Data['pianino_uia_selection']
            }
        }
        [Console]::Out.WriteLine(($response | ConvertTo-Json -Compress -Depth 16))
        if ($null -ne $request -and $request.op -eq 'quit') { break }
    }
} finally {
    [PianinoUiaClient]::Unwatch()
}
