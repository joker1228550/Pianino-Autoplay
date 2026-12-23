# Isolated MTA proof client, not application payload.
param([ValidateSet(256)][int]$MaxCommands = 256)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture
if ([System.Threading.Thread]::CurrentThread.GetApartmentState() -ne 'MTA') { throw 'MTA required.' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
$references = @([System.Windows.Automation.AutomationElement].Assembly.Location,
    [System.Windows.Automation.AutomationPattern].Assembly.Location,
    [System.Windows.Rect].Assembly.Location, [System.Diagnostics.Stopwatch].Assembly.Location) | Select-Object -Unique
Add-Type -Path @((Join-Path $PSScriptRoot 'accessibility_client.cs'),
    (Join-Path $PSScriptRoot 'accessibility_text_client.cs')) -ReferencedAssemblies $references
[Console]::Out.WriteLine('{"ready":true,"apartment":"MTA","api":"IUIAutomationTextPattern/IUIAutomationTextRange","event_observer":"System.Windows.Automation"}')
$count = 0
try {
    while ($null -ne ($line = [Console]::In.ReadLine())) {
        $count++
        if ($line.Length -gt 4096 -or $count -gt $MaxCommands) { throw 'Text UIA channel bound.' }
        $timer = [System.Diagnostics.Stopwatch]::StartNew()
        $r = $null
        try {
            $r = $line | ConvertFrom-Json
            $result = $null
            switch ([string]$r.op) {
                'bind' { $result = [PianinoUiaClient]::Bind([long]$r.hwnd, [int]$r.pid) }
                'snapshot' { $result = [PianinoUiaClient]::Snapshot() }
                'text-bind' { $result = [PianinoTextClient]::Bind([long]$r.hwnd, [int]$r.pid) }
                'text-state' { $result = [PianinoTextClient]::State() }
                'text-document' { $result = [PianinoTextClient]::Document([string]$r.key) }
                'text-read' { $result = [PianinoTextClient]::Read([string]$r.key) }
                'text-get' { $result = [PianinoTextClient]::GetText([string]$r.key, [int]$r.maximum) }
                'text-clone' { $result = [PianinoTextClient]::Clone([string]$r.source, [string]$r.key) }
                'text-find' { $result = [PianinoTextClient]::Find([string]$r.source, [string]$r.key, [string]$r.text, [bool]$r.backwards, [bool]$r.ignore_case) }
                'text-expand' { $result = [PianinoTextClient]::Expand([string]$r.key, [int]$r.unit) }
                'text-move' { $result = [PianinoTextClient]::Move([string]$r.key, [int]$r.unit, [int]$r.count) }
                'text-endpoint' { $result = [PianinoTextClient]::Endpoint([string]$r.key, [int]$r.endpoint, [int]$r.unit, [int]$r.count) }
                'text-by-range' { $result = [PianinoTextClient]::ByRange([string]$r.key, [int]$r.endpoint, [string]$r.other, [int]$r.target) }
                'text-compare' { $result = [PianinoTextClient]::Compare([string]$r.key, [string]$r.other) }
                'text-select' { $result = [PianinoTextClient]::Select([string]$r.key, [string]$r.operation) }
                'text-scroll' { $result = [PianinoTextClient]::Scroll([string]$r.key, [bool]$r.top) }
                'text-point' { $result = [PianinoTextClient]::Point([string]$r.key, [int]$r.x, [int]$r.y) }
                'text-watch' { $result = [PianinoTextClient]::Watch() }
                'text-events' { $result = [PianinoTextClient]::Events() }
                'text-stale' { $result = [PianinoTextClient]::Stale([string]$r.key) }
                'quit' { [PianinoTextClient]::Close(); $result = $true }
                default { $result = [PianinoUiaClient]::Action([string]$r.op, [string]$r.id, [string]$r.text, [double]$r.number) }
            }
            $response = @{ ok = $true; result = $result; elapsed_ms = $timer.Elapsed.TotalMilliseconds }
        } catch {
            $cause = $_.Exception
            while ($null -ne $cause.InnerException) { $cause = $cause.InnerException }
            $response = @{ ok = $false; error = $cause.GetType().FullName; hresult = $cause.HResult;
                message = $cause.Message; elapsed_ms = $timer.Elapsed.TotalMilliseconds }
        }
        [Console]::Out.WriteLine(($response | ConvertTo-Json -Compress -Depth 16))
        if ($null -ne $r -and $r.op -eq 'quit') { break }
    }
} finally { [PianinoTextClient]::Close(); [PianinoUiaClient]::Unwatch() }
