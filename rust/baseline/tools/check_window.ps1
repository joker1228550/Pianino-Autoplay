# Windows-only CI host. The test process receives private window messages.
# No desktop capture, global key state changes, or real audio devices.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Bank,
    [Parameter(Mandatory)][string]$Midi,
    [Parameter(Mandatory)][string]$OutputDir
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $IsWindows) { throw 'Run in PowerShell 7 on Windows.' }
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public sealed class PianinoWindowProbe {
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int L,T,R,B; }
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr w);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr w, IntPtr z, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] private static extern bool PrintWindow(IntPtr w, IntPtr dc, uint flags);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern bool PostMessageW(IntPtr w, uint msg, UIntPtr key, IntPtr data);
    [DllImport("user32.dll", ExactSpelling=true)] private static extern uint MapVirtualKeyW(uint code, uint type);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    private static extern int GetWindowTextW(IntPtr w, StringBuilder title, int size);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    private readonly IntPtr handle;
    private readonly Process child;

    public PianinoWindowProbe(Process p, IntPtr w) {
        child = p;
        handle = w;
        CheckOwner();
    }
    private void CheckOwner() {
        uint pid;
        if (child.HasExited || handle == IntPtr.Zero || GetWindowThreadProcessId(handle, out pid) == 0 || pid != child.Id)
            throw new InvalidOperationException("Window is no longer owned by the test process.");
    }
    private string Title() {
        CheckOwner();
        var title = new StringBuilder(256);
        GetWindowTextW(handle, title, title.Capacity);
        return title.ToString();
    }
    public bool IsVideo() { return Title().EndsWith(" | Video", StringComparison.Ordinal); }
    public string State() {
        var text = Title();
        const string prefix = "Pianino Studio | M1 | ";
        if (!text.StartsWith(prefix, StringComparison.Ordinal)) return "Unknown";
        return text.Substring(prefix.Length).Split('|')[0].Trim();
    }
    public int[] Client() {
        CheckOwner();
        Rect client;
        if (!GetClientRect(handle, out client)) throw new InvalidOperationException("GetClientRect failed.");
        return new int[]{client.R-client.L, client.B-client.T, (int)GetDpiForWindow(handle)};
    }
    public void Resize(int width, int height) {
        Rect outer;
        var size = Client();
        if (!GetWindowRect(handle, out outer)) throw new InvalidOperationException("GetWindowRect failed.");
        // Preserve the actual non-client margins. Never change desktop resolution.
        if (!SetWindowPos(handle, IntPtr.Zero, 0, 0,
                outer.R-outer.L+width-size[0], outer.B-outer.T+height-size[1],
                0x4000 | 0x0200 | 0x0010 | 0x0004 | 0x0002))
            throw new InvalidOperationException("SetWindowPos failed.");
    }
    public void Capture(IntPtr dc) {
        CheckOwner();
        // PrintWindow is synchronous. Bound a stalled WM_PRINT handler by
        // terminating only the child whose Process object we created.
        using (var guard = new Timer(_ => {
            try { if (!child.HasExited) child.Kill(); } catch (InvalidOperationException) {}
        }, null, 5000, Timeout.Infinite)) {
            if (!PrintWindow(handle, dc, 1)) throw new InvalidOperationException("PW_CLIENTONLY failed.");
            CheckOwner();
        }
    }
    private void Post(uint msg, uint key, uint data) {
        CheckOwner();
        if (!PostMessageW(handle, msg, new UIntPtr(key), new IntPtr(unchecked((int)data))))
            throw new InvalidOperationException("PostMessageW failed.");
    }
    public void Key(uint key, bool repeat, bool up) {
        uint data = 1u | (MapVirtualKeyW(key, 0) << 16);
        if (repeat || up) data |= (1u << 30);
        if (up) data |= (1u << 31);
        Post(up ? 0x0101u : 0x0100u, key, data);
    }
    public void Click(int x, int y) {
        var s = Client();
        if (x < 0 || x >= s[0] || y < 0 || y >= s[1]) throw new ArgumentOutOfRangeException();
        uint xy = (uint)(x | (y << 16));
        Post(0x0200, 0, xy);
        Post(0x0201, 1, xy);
        Post(0x0200, 1, xy);
        Post(0x0202, 0, xy);
    }
    public void Close() { Post(0x0010, 0, 0); }
}
'@

$Exe = (Resolve-Path -LiteralPath $Exe).ProviderPath
$Bank = (Resolve-Path -LiteralPath $Bank).ProviderPath
$Midi = (Resolve-Path -LiteralPath $Midi).ProviderPath
$OutputDir = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)).FullName
$evidence = [ordered]@{
    schema = 'pianino.m1.window.v1'
    commit = $env:GITHUB_SHA
    exe_sha256 = (Get-FileHash -LiteralPath $Exe).Hash.ToLowerInvariant()
    midi_sha256 = (Get-FileHash -LiteralPath $Midi).Hash.ToLowerInvariant()
    bank_sha256 = (Get-FileHash -LiteralPath $Bank).Hash.ToLowerInvariant()
    capture = 'PrintWindow/PW_CLIENTONLY'
    input = 'Window messages to the child process only'
    physical_input = $false
    physical_sound = $false
    actions = [Collections.Generic.List[object]]::new()
    captures = [Collections.Generic.List[object]]::new()
    closed_runs = [Collections.Generic.List[object]]::new()
    closed_cleanly = $false
    passed = $false
}
$clock = [Diagnostics.Stopwatch]::StartNew()
$child = $null
$window = $null
$priorDpi = [IntPtr]::Zero
$keyProfile = 'F2,F3,F4'

function Wait-PianinoState([string]$State, [string]$Action, [bool]$Video = $false) {
    $deadline = $clock.ElapsedMilliseconds + 5000
    do {
        $current = $window.State()
        if ($current -eq 'Error') { throw "Rust reported Error after $Action" }
        $currentVideo = $window.IsVideo()
        if ($current -eq $State -and $currentVideo -eq $Video) {
            $evidence.actions.Add([ordered]@{
                ms=$clock.ElapsedMilliseconds; action=$Action; state=$current; keys=$keyProfile; video=$currentVideo
            })
            Write-Host "$Action -> $current (video=$currentVideo)"
            return
        }
        Start-Sleep -Milliseconds 20
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "Timeout after $Action. Expected $State video=$Video, observed $current video=$currentVideo."
}

function Set-PianinoClientSize([int]$Width, [int]$Height) {
    $window.Resize($Width, $Height)
    $deadline = $clock.ElapsedMilliseconds + 4500
    do {
        $size = $window.Client()
        if ($size[0] -eq $Width -and $size[1] -eq $Height) {
            Start-Sleep -Milliseconds 130
            return
        }
        Start-Sleep -Milliseconds 30
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw "Expected client ${Width}x${Height}, observed $($size[0])x$($size[1])."
}

function Save-PianinoFrame([string]$Name, [string]$State, [int]$Width, [int]$Height, [bool]$Video = $false) {
    $size = $window.Client()
    if ($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -le 0 -or
        $window.State() -ne $State -or $window.IsVideo() -ne $Video) {
        throw "Unexpected state or client size before $Name."
    }
    $bitmap = [Drawing.Bitmap]::new($Width, $Height, [Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try {
        $canvas = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc = $canvas.GetHdc()
            try { $window.Capture($dc) } finally { $canvas.ReleaseHdc($dc) }
        } finally { $canvas.Dispose() }
        if ($window.State() -ne $State -or $window.IsVideo() -ne $Video) {
            throw "Unexpected transition during $Name."
        }
        $colors = [Collections.Generic.HashSet[int]]::new()
        $nonblack = 0
        $bright = 0
        $sampled = 0
        for ($y = 3; $y -lt $Height; $y += 9) {
            for ($x = 3; $x -lt $Width; $x += 9) {
                $pixel = $bitmap.GetPixel($x, $y)
                $rgb = $pixel.ToArgb() -band 0xFFFFFF
                [void]$colors.Add($rgb)
                if ($rgb -ne 0) { $nonblack++ }
                if ($pixel.R -gt 128 -or $pixel.G -gt 128 -or $pixel.B -gt 128) { $bright++ }
                $sampled++
            }
        }
        if ($colors.Count -lt 8 -or $nonblack -lt 100 -or $bright -lt 10) {
            throw "Blank or incomplete image for $Name. Sampled colors $($colors.Count), bright pixels $bright."
        }
        $file = Join-Path $OutputDir "$Name.png"
        $bitmap.Save($file, [Drawing.Imaging.ImageFormat]::Png)
        $hash = (Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
        if ($Name -eq 'playing' -and $hash -eq $evidence.captures[0].sha256) {
            throw 'Client did not change between ready and playing.'
        }
        $evidence.captures.Add([ordered]@{
            file="$Name.png"; state=$State; width=$Width; height=$Height; dpi=$size[2]
            keys=$keyProfile; video=$Video
            sha256=$hash; sampled=$sampled; colors=$colors.Count; nonblack=$nonblack; bright=$bright
        })
        Write-Host "Captured $Name ${Width}x${Height} at $($size[2]) DPI."
    } finally { $bitmap.Dispose() }
}

function Test-PianinoPaint {
    $bitmap = [Drawing.Bitmap]::new(1024, 640, [Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc = $graphics.GetHdc()
            try {
                for ($i = 0; $i -lt 3; $i++) { $window.Capture($dc) }
                $before = [PianinoWindowProbe]::GetGuiResources($child.Handle, 0)
                $timer = [Diagnostics.Stopwatch]::StartNew()
                for ($i = 0; $i -lt 50; $i++) { $window.Capture($dc) }
                $timer.Stop()
                $after = [PianinoWindowProbe]::GetGuiResources($child.Handle, 0)
                $evidence['paint_test'] = [ordered]@{
                    state='Paused'; width=1024; height=640; warmup=3; captures=50
                    total_ms=[Math]::Round($timer.Elapsed.TotalMilliseconds, 2)
                    gdi_before=$before; gdi_after=$after
                }
                if ($before -eq 0 -or $after -eq 0 -or $after -gt ($before + 2)) {
                    throw "Unexpected GDI handle counts $before -> $after"
                }
            } finally { $graphics.ReleaseHdc($dc) }
        } finally { $graphics.Dispose() }
        $copy = Join-Path $OutputDir 'pause-repeat.png'
        $bitmap.Save($copy, [Drawing.Imaging.ImageFormat]::Png)
        if ((Get-FileHash -LiteralPath $copy).Hash -ne $evidence.captures[3].sha256) {
            throw 'Paused image changed during repeated paint.'
        }
        Remove-Item -LiteralPath $copy
        $evidence.paint_test['identical'] = $true
        Write-Host "50 paused renders, GDI objects $before -> $after"
    } finally { $bitmap.Dispose() }
}

function Send-PianinoKey([int]$Code) {
    $window.Key($Code, $false, $false)
    $window.Key($Code, $false, $true)
}

function Get-PianinoWindow {
    $deadline = $clock.ElapsedMilliseconds + 8000
    do {
        $child.Refresh()
        if ($child.HasExited) { throw "Rust exited before Ready, code $($child.ExitCode)." }
        $handle = $child.MainWindowHandle
        if ($handle -ne [IntPtr]::Zero) {
            $candidate = [PianinoWindowProbe]::new($child, $handle)
            if ($candidate.State() -ne 'Unknown') { return $candidate }
        }
        Start-Sleep -Milliseconds 40
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    throw 'No owned Pianino M1 top-level window.'
}

function Close-PianinoRun([string]$Expected) {
    if ($window.State() -ne $Expected) { throw "Unexpected state before closing $keyProfile" }
    $window.Close()
    if (-not $child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Unclean exit after WM_CLOSE.' }
    $evidence.closed_runs.Add([ordered]@{
        ms=$clock.ElapsedMilliseconds; keys=$keyProfile; state=$Expected; exit_code=$child.ExitCode
    })
}

try {
    $priorDpi = [PianinoWindowProbe]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
    if ($priorDpi -eq [IntPtr]::Zero) { throw 'Unable to use physical pixel coordinates.' }
    $info = [Diagnostics.ProcessStartInfo]::new($Exe)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = Split-Path -Parent $Exe
    foreach ($item in @('--ci', $Bank, $Midi)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready Launch
    Set-PianinoClientSize 1366 768
    Send-PianinoKey 0x73
    Start-Sleep -Milliseconds 100
    Wait-PianinoState Ready 'Stop disabled before start'
    Save-PianinoFrame ready Ready 1366 768
    Send-PianinoKey 0x71
    Wait-PianinoState Playing F2
    Start-Sleep -Milliseconds 1100
    Save-PianinoFrame playing Playing 1366 768

    $window.Key(0x72, $false, $false)
    Wait-PianinoState Paused F3
    $window.Key(0x72, $true, $false)
    $window.Key(0x72, $false, $true)
    Start-Sleep -Milliseconds 280
    if ($window.State() -ne 'Paused') { throw 'Held F3 resumed playback.' }
    Wait-PianinoState Paused 'F3 repeat ignored'
    Save-PianinoFrame paused Paused 1366 768
    Set-PianinoClientSize 1024 640
    Save-PianinoFrame compact Paused 1024 640
    Test-PianinoPaint
    Send-PianinoKey 0x72
    Wait-PianinoState Playing 'F3 resume'
    Send-PianinoKey 0x73
    Wait-PianinoState Stopped F4
    Start-Sleep -Milliseconds 150
    Save-PianinoFrame stopped Stopped 1024 640

    $compact = $window.Client()
    if ($compact[2] -ne 96) { throw "These button coordinates require 96 DPI. Observed $($compact[2])." }
    $buttonY = $compact[1] - 57
    $window.Click(115, $buttonY)
    Wait-PianinoState Playing 'Click play'
    $window.Click(310, $buttonY)
    Wait-PianinoState Paused 'Click pause'
    $window.Click(310, $buttonY)
    Wait-PianinoState Playing 'Click resume'
    $window.Click(485, $buttonY)
    Wait-PianinoState Stopped 'Click stop'
    Send-PianinoKey 0x09
    Send-PianinoKey 0x0D
    Wait-PianinoState Playing 'Tab Enter play'
    Send-PianinoKey 0x09
    Send-PianinoKey 0x20
    Wait-PianinoState Paused 'Tab Space pause'
    Send-PianinoKey 0x09
    Send-PianinoKey 0x0D
    Wait-PianinoState Stopped 'Tab Enter stop'
    Close-PianinoRun Stopped
    $window = $null
    $child.Dispose()
    $child = $null

    # Launch a second owned window with a different transport key layout.
    $keyProfile = 'F6,F4,F3'
    $info.ArgumentList.Clear()
    foreach ($item in @('--ci', '--keys', $keyProfile, $Bank, $Midi)) { $info.ArgumentList.Add($item) }
    $child = [Diagnostics.Process]::Start($info)
    $window = Get-PianinoWindow
    Wait-PianinoState Ready 'Remapped launch'
    Set-PianinoClientSize 1280 720
    Send-PianinoKey 0x71
    Start-Sleep -Milliseconds 200
    if ($window.State() -ne 'Ready') { throw 'Default F2 started playback in the F6 profile.' }
    Wait-PianinoState Ready 'F2 ignored'
    Send-PianinoKey 0x75
    Wait-PianinoState Playing 'F6 start'
    $playStart = $clock.ElapsedMilliseconds
    # Two distinct taps. They must not collapse into one pause or a held key.
    Send-PianinoKey 0x73
    Send-PianinoKey 0x73
    Start-Sleep -Milliseconds 200
    Wait-PianinoState Playing 'Rapid F4 pair'
    $remaining = 1250 - ($clock.ElapsedMilliseconds - $playStart)
    if ($remaining -gt 0) { Start-Sleep -Milliseconds $remaining }
    Send-PianinoKey 0x56
    Wait-PianinoState Playing 'V enter video' $true
    Send-PianinoKey 0x73
    Wait-PianinoState Paused 'F4 pause in video' $true
    Save-PianinoFrame video Paused 1280 720 $true
    Send-PianinoKey 0x1B
    Wait-PianinoState Paused 'Escape restore while paused'
    Send-PianinoKey 0x56
    Wait-PianinoState Paused 'V return to video' $true
    Send-PianinoKey 0x72
    Wait-PianinoState Stopped 'F3 stop in video' $true
    Send-PianinoKey 0x1B
    Wait-PianinoState Stopped 'Escape restore after stop'
    Send-PianinoKey 0x75
    Wait-PianinoState Playing 'F6 restart'
    Close-PianinoRun Playing
    $evidence.closed_cleanly = $true
    $evidence.passed = $true
    Write-Host 'M1_WINDOW_PASS 6 client images, mouse, remapped controls, video and both clean exits.'
} catch {
    $evidence.failure = $_.Exception.Message
    throw
} finally {
    if ($null -ne $child) {
        try {
            if (-not $child.HasExited -and $null -ne $window) { $window.Close() }
        } catch { Write-Warning 'Window not available during cleanup.' }
        if (-not $child.HasExited -and -not $child.WaitForExit(2000)) { $child.Kill() }
        $child.Dispose()
    }
    if ($priorDpi -ne [IntPtr]::Zero) {
        [void][PianinoWindowProbe]::SetThreadDpiAwarenessContext($priorDpi)
    }
    $evidence['elapsed_ms'] = $clock.ElapsedMilliseconds
    $evidence | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $OutputDir 'window-check.json') -Encoding utf8
}
