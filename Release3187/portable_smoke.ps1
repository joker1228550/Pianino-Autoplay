# Only run on the two folders written by portable_check.py on an isolated runner.
param([Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PortableMetric {
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", SetLastError=true)]
    private static extern IntPtr Query(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp,
                                      uint flags, uint timeout, out IntPtr result);
    public static long Read(IntPtr hwnd, int metric, int index) {
        IntPtr result;
        if (Query(hwnd, 0x8152, (IntPtr)metric, (IntPtr)index, 2, 5000, out result) == IntPtr.Zero)
            throw new InvalidOperationException("Window receipt unavailable");
        return result.ToInt64();
    }
}
'@
$local = Join-Path $Root 'Профиль'
$keys = Join-Path $local 'PianinoStudio/NeonPreview/shortcuts.v1'
$before = (Get-FileHash -LiteralPath $keys).Hash
function Test-PortableWindow([string]$Slot, [bool]$Demo, [string]$Mode = 'custom') {
    $dir = Join-Path $Root "Студия $Slot"
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = Join-Path $dir 'Pianino_Studio.exe'
    $start.WorkingDirectory = $Root
    $start.UseShellExecute = $false
    $profileDir = $local
    if ($Mode -ne 'custom') {
        $profileDir = Join-Path $Root $Mode
        $prefs = Join-Path $profileDir 'PianinoStudio/NeonPreview/shortcuts.v1'
        New-Item -ItemType Directory -Path (Split-Path -Parent $prefs) | Out-Null
        if ($Mode -eq 'damaged') { [IO.File]::WriteAllText($prefs, 'damaged') }
    }
    $start.Environment['LOCALAPPDATA'] = $profileDir
    $start.Environment['APPDATA'] = $profileDir
    $start.ArgumentList.Add('--ci')
    if ($Demo) { $start.ArgumentList.Add('--demo') }
    $child = [Diagnostics.Process]::Start($start)
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ($child.HasExited -or $timer.Elapsed.TotalSeconds -gt 20) {
                throw "Startup failed for $Slot"
            }
            Start-Sleep -Milliseconds 50
            $child.Refresh()
            $hwnd = $child.MainWindowHandle
        } while ($hwnd -eq [IntPtr]::Zero)
        $notes = if ($Demo) { 83 } else { 0 }
        $empty = if ($Demo) { 0 } else { 1 }
        $expected = @{70=$notes; 315=$empty; 121=3; 129=[int]($Mode -eq 'damaged'); 43=0}
        foreach ($item in $expected.GetEnumerator()) {
            $actual = [PortableMetric]::Read($hwnd, $item.Key, 0)
            if ($actual -ne $item.Value) { throw "Slot $Slot metric $($item.Key) = $actual" }
        }
        $custom = if ($Mode -eq 'custom') { @(117,115,114) } else { @(113,114,115) }
        foreach ($i in 0..2) {
            if ([PortableMetric]::Read($hwnd, 122, $i) -ne $custom[$i]) {
                throw "Wrong transport binding $i"
            }
        }
        if (!$child.CloseMainWindow() -or !$child.WaitForExit(10000) -or $child.ExitCode -ne 0) {
            throw "Unclean shutdown $Slot"
        }
        if ((Get-FileHash -LiteralPath $keys).Hash -ne $before) { throw 'Settings changed' }
        if ($Mode -eq 'damaged' -and [IO.File]::ReadAllText($prefs) -ne 'damaged') {
            throw 'Damaged settings overwritten'
        }
        Write-Host "PORTABLE_START_OK slot=$Slot notes=$notes mode=$Mode"
    } finally {
        if (!$child.HasExited) { $child.Kill($true); $child.WaitForExit() }
        $child.Dispose()
    }
}
Test-PortableWindow B $false 'clean'
Test-PortableWindow B $false 'damaged'
Test-PortableWindow A $false
Test-PortableWindow B $false
Test-PortableWindow B $true
Test-PortableWindow A $true
Test-PortableWindow A $false
