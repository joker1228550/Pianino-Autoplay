#requires -Version 5.1
<#
.SYNOPSIS
Prepare a Windows CI desktop and record native .NET Framework environment evidence.
.DESCRIPTION
Run in Windows PowerShell 5.1 before launching any Piano Studio test. This helper
uses ServerCore\Set-DisplayResolution when available; otherwise it selects a
monitor-compatible mode returned by EnumDisplaySettingsExW, tests that mode,
and applies it to the current desktop. No driver installation or unsafe mode
flags are used. The API path does not persist a display setting in the registry.

The small generic form proves only environment drawing/control availability.
It does not execute or validate Piano Studio. Review windows-desktop.png before
using the resulting environment.json as a Windows test-host binding.

Output is immutable per invocation: an existing receipt or PNG is not replaced.
The helper throws on failure, after preserving a BLOCKED_ENVIRONMENT receipt.

Official references:
https://learn.microsoft.com/en-us/powershell/module/servercore/set-displayresolution?view=windowsserver2022-ps
https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaysettingsexw
https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changedisplaysettingsexw
https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-devmodew

.EXAMPLE
& .\prepare-environment.ps1 -OutputDirectory "$env:RUNNER_TEMP\pianino-windows3170"
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string] $OutputDirectory,

    [ValidateRange(1920, 8192)]
    [int] $Width = 1920,

    [ValidateRange(1080, 8192)]
    [int] $Height = 1080
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$pianinoOutput = [IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Force -Path $pianinoOutput | Out-Null
$pianinoReceiptPath = Join-Path $pianinoOutput 'environment.json'
$pianinoScreenshotPath = Join-Path $pianinoOutput 'windows-desktop.png'
if ((Test-Path -LiteralPath $pianinoReceiptPath) -or (Test-Path -LiteralPath $pianinoScreenshotPath)) {
    throw 'Environment evidence already exists. Use a fresh output directory; do not replace an earlier attempt.'
}

# A fresh process avoids returning a cached System.Windows.Forms.Screen object
# from before a display-mode change. The child only reads desktop metrics.
function Get-PianinoDesktopSnapshot {
    $pianinoProbeCode = @'
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$p = [System.Windows.Forms.Screen]::PrimaryScreen
if ($null -eq $p) { throw 'No primary screen is available.' }
$b = $p.Bounds
$w = $p.WorkingArea
$f = [System.Windows.Forms.SystemInformation]::FrameBorderSize
$g = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero)
try { $dpi = @{ x = [double]$g.DpiX; y = [double]$g.DpiY } }
finally { $g.Dispose() }
[ordered]@{
    interactive = [Environment]::UserInteractive
    device_name = $p.DeviceName
    bounds = @{ x = $b.X; y = $b.Y; width = $b.Width; height = $b.Height }
    working_area = @{ x = $w.X; y = $w.Y; width = $w.Width; height = $w.Height }
    dpi = $dpi
    window_chrome = @{ frame_width = $f.Width; frame_height = $f.Height; caption_height = [System.Windows.Forms.SystemInformation]::CaptionHeight }
} | ConvertTo-Json -Depth 5 -Compress
'@
    $pianinoProbe = New-Object System.Diagnostics.Process
    $pianinoProbe.StartInfo = New-Object System.Diagnostics.ProcessStartInfo
    $pianinoProbe.StartInfo.FileName = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $pianinoProbe.StartInfo.Arguments = '-NoLogo -NoProfile -NonInteractive -STA -EncodedCommand ' +
        [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($pianinoProbeCode))
    $pianinoProbe.StartInfo.UseShellExecute = $false
    $pianinoProbe.StartInfo.CreateNoWindow = $true
    $pianinoProbe.StartInfo.RedirectStandardOutput = $true
    $pianinoProbe.StartInfo.RedirectStandardError = $true
    try {
        if (-not $pianinoProbe.Start()) { throw 'Could not start the desktop-metrics reader.' }
        if (-not $pianinoProbe.WaitForExit(15000)) {
            $pianinoProbe.Kill()
            $pianinoProbe.WaitForExit()
            throw 'The desktop-metrics reader exceeded 15 seconds.'
        }
        $pianinoProbeOutput = $pianinoProbe.StandardOutput.ReadToEnd()
        $pianinoProbeError = $pianinoProbe.StandardError.ReadToEnd()
        if ($pianinoProbe.ExitCode -ne 0) { throw ('Desktop-metrics reader failed: ' + $pianinoProbeError.Trim()) }
        return ($pianinoProbeOutput | ConvertFrom-Json -ErrorAction Stop)
    } finally { $pianinoProbe.Dispose() }
}

function Test-PianinoDesktopSize($Snapshot) {
    return $null -ne $Snapshot -and $Snapshot.interactive -and
        $Snapshot.bounds.width -ge $Width -and $Snapshot.bounds.height -ge $Height -and
        $Snapshot.working_area.width -ge (1180 + 2 * $Snapshot.window_chrome.frame_width) -and
        $Snapshot.working_area.height -ge (760 + 2 * $Snapshot.window_chrome.frame_height + $Snapshot.window_chrome.caption_height)
}

function Get-PianinoFileIdentity([string] $Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw ('Required Windows host file is missing: ' + $Path) }
    $pianinoFullPath = [IO.Path]::GetFullPath($Path)
    return [ordered]@{ path = $pianinoFullPath; sha256 = (Get-FileHash -LiteralPath $pianinoFullPath -Algorithm SHA256).Hash.ToLowerInvariant() }
}

$pianinoReceipt = [ordered]@{
    schema = 'pianino-windows-environment3170-v1'
    status = 'STARTED'
    scope = 'ENVIRONMENT_ONLY_NO_PRODUCT_EXECUTION'
    native_windows = $false
    mono = $null
    is_mono = $null
    os = $null
    clr = $null
    framework_release = $null
    interactive = $null
    host = $null
    host_files = [ordered]@{}
    desktop = [ordered]@{
        required = @{ width = $Width; height = $Height; client_width = 1180; client_height = 760 }
        before = $null; after = $null; method = $null
        native_before = $null; native_after = $null; offered_modes = @(); selected_mode = $null
        test_result = $null; apply_result = $null; cmdlet_output = @()
    }
    desktop_bounds = $null
    working_area = $null
    dpi = $null
    client_screen_bounds = $null
    screenshot = $null
    screenshot_sha256 = $null
    console_output_code_page = $null
    console_input_code_page = $null
    runner_image = $env:ImageVersion
    source_commit = $env:GITHUB_SHA
    run_id = $env:GITHUB_RUN_ID
    run_attempt = $env:GITHUB_RUN_ATTEMPT
    job = $env:GITHUB_JOB
    script_sha256 = (Get-FileHash -LiteralPath $PSCommandPath -Algorithm SHA256).Hash.ToLowerInvariant()
    started_utc = [DateTime]::UtcNow.ToString('o')
    completed_utc = $null
    error = $null
    post_probe_error = $null
}

try {
    $pianinoReceipt.native_windows = [Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT
    $pianinoReceipt.mono = $null -ne ('Mono.Runtime' -as [type])
    $pianinoReceipt.is_mono = $pianinoReceipt.mono
    if (-not $pianinoReceipt.native_windows -or $pianinoReceipt.mono) { throw 'A native Windows .NET Framework host is required.' }
    if ($PSVersionTable.PSEdition -ne 'Desktop' -or $PSVersionTable.PSVersion.Major -ne 5) {
        throw 'Run this helper with Windows PowerShell 5.1 (shell: powershell), not PowerShell Core.'
    }
    if ([Threading.Thread]::CurrentThread.ApartmentState -ne [Threading.ApartmentState]::STA) { throw 'The environment check requires an STA PowerShell thread.' }
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    [Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
    $pianinoReceipt.console_output_code_page = [Console]::OutputEncoding.CodePage
    $pianinoReceipt.console_input_code_page = [Console]::InputEncoding.CodePage
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $pianinoReceipt.os = [Environment]::OSVersion.VersionString
    $pianinoReceipt.clr = [Environment]::Version.ToString()
    $pianinoReceipt.framework_release = [int](Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full').Release
    $pianinoReceipt.interactive = [Environment]::UserInteractive
    if ($pianinoReceipt.framework_release -lt 528040) { throw '.NET Framework 4.8 or later is required.' }
    if (-not $pianinoReceipt.interactive) { throw 'An interactive Windows desktop is required.' }

    $pianinoFrameworkRoot = Join-Path $env:SystemRoot 'Microsoft.NET'
    $pianinoRoles = [ordered]@{
        clr32 = Get-PianinoFileIdentity (Join-Path $pianinoFrameworkRoot 'Framework\v4.0.30319\clr.dll')
        clr64 = Get-PianinoFileIdentity (Join-Path $pianinoFrameworkRoot 'Framework64\v4.0.30319\clr.dll')
        mscorlib32 = Get-PianinoFileIdentity (Join-Path $pianinoFrameworkRoot 'Framework\v4.0.30319\mscorlib.dll')
        mscorlib64 = Get-PianinoFileIdentity (Join-Path $pianinoFrameworkRoot 'Framework64\v4.0.30319\mscorlib.dll')
        winforms = Get-PianinoFileIdentity ([System.Windows.Forms.Form].Assembly.Location)
        drawing = Get-PianinoFileIdentity ([System.Drawing.Graphics].Assembly.Location)
    }
    foreach ($pianinoRole in $pianinoRoles.Keys) {
        $pianinoFile = $pianinoRoles[$pianinoRole]
        $pianinoReceipt.host_files[$pianinoFile.path] = $pianinoFile.sha256
    }
    $pianinoReceipt.host = [ordered]@{
        kind = 'Windows .NET Framework'; os = $pianinoReceipt.os; clr = $pianinoReceipt.clr
        framework_release = $pianinoReceipt.framework_release
        files = $pianinoRoles
        loaded_mscorlib = Get-PianinoFileIdentity ([object].Assembly.Location)
        powershell_version = $PSVersionTable.PSVersion.ToString()
        probe_process_bitness = [IntPtr]::Size * 8
    }
    $pianinoReceipt.desktop.before = Get-PianinoDesktopSnapshot

    if (-not ('PianinoWindowsEnvironment3170.Display' -as [type])) {
        Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace PianinoWindowsEnvironment3170 {
    // Display branch of the documented DEVMODEW union; Unicode structure size220.
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    internal struct DevMode {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
        public ushort SpecVersion, DriverVersion, Size, DriverExtra;
        public uint Fields;
        public int PositionX, PositionY;
        public uint DisplayOrientation, DisplayFixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
        public ushort LogPixels;
        public uint BitsPerPel, PelsWidth, PelsHeight, DisplayFlags, DisplayFrequency;
        public uint ICMMethod, ICMIntent, MediaType, DitherType, Reserved1, Reserved2, PanningWidth, PanningHeight;
    }
    public sealed class Mode {
        public uint Index { get; set; }
        public int Width { get; set; }
        public int Height { get; set; }
        public int BitsPerPixel { get; set; }
        public int Frequency { get; set; }
    }
    public sealed class Rect {
        public int x { get; set; }
        public int y { get; set; }
        public int width { get; set; }
        public int height { get; set; }
        public static Rect From(Rectangle r) { return new Rect { x = r.X, y = r.Y, width = r.Width, height = r.Height }; }
    }
    public sealed class Capture {
        public Rect client_screen_bounds { get; set; }
        public Rect primary_screen_bounds { get; set; }
        public int image_width { get; set; }
        public int image_height { get; set; }
        public float dpi_x { get; set; }
        public float dpi_y { get; set; }
        public int managed_clicks { get; set; }
    }
    public static class Display {
        [DllImport("user32.dll", EntryPoint = "EnumDisplaySettingsExW", CharSet = CharSet.Unicode, ExactSpelling = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool EnumMode(string device, uint index, ref DevMode mode, uint flags);
        [DllImport("user32.dll", EntryPoint = "ChangeDisplaySettingsExW", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern int ChangeMode(string device, ref DevMode mode, IntPtr window, uint flags, IntPtr parameters);
        private static DevMode EmptyMode() {
            int size = Marshal.SizeOf(typeof(DevMode));
            if (size != 220) throw new InvalidOperationException("Unexpected DEVMODEW layout: " + size);
            return new DevMode { Size = (ushort)size, DriverExtra = 0 };
        }
        private static Mode Describe(uint index, DevMode m) {
            return new Mode { Index = index, Width = (int)m.PelsWidth, Height = (int)m.PelsHeight,
                BitsPerPixel = (int)m.BitsPerPel, Frequency = (int)m.DisplayFrequency };
        }
        public static Mode Current() {
            DevMode mode = EmptyMode();
            if (!EnumMode(null, 0xffffffff, ref mode, 0)) throw new InvalidOperationException("Could not read the current primary display mode.");
            return Describe(0xffffffff, mode);
        }
        public static Mode[] OfferedModes() {
            var modes = new List<Mode>();
            for (uint index = 0; index < 4096; index++) {
                DevMode mode = EmptyMode();
                // flags0 excludes EDS_RAWMODE and incompatible rotated modes.
                if (!EnumMode(null, index, ref mode, 0)) return modes.ToArray();
                modes.Add(Describe(index, mode));
            }
            throw new InvalidOperationException("The display reported an unexpectedly large mode list.");
        }
        public static int Change(uint index, bool testOnly) {
            DevMode mode = EmptyMode();
            if (!EnumMode(null, index, ref mode, 0)) throw new InvalidOperationException("The selected display mode is no longer available.");
            if (mode.DriverExtra != 0) throw new InvalidOperationException("The selected mode requires driver-specific data not handled by this environment helper.");
            // Use the actual driver-returned DEVMODE; CDS_TEST or dynamic flags0.
            return ChangeMode(null, ref mode, IntPtr.Zero, testOnly ? 2u : 0u, IntPtr.Zero);
        }
        public static string ResultName(int value) {
            switch (value) {
                case 0: return "DISP_CHANGE_SUCCESSFUL";
                case 1: return "DISP_CHANGE_RESTART";
                case -1: return "DISP_CHANGE_FAILED";
                case -2: return "DISP_CHANGE_BADMODE";
                case -3: return "DISP_CHANGE_NOTUPDATED";
                case -4: return "DISP_CHANGE_BADFLAGS";
                case -5: return "DISP_CHANGE_BADPARAM";
                case -6: return "DISP_CHANGE_BADDUALVIEW";
                default: return "UNKNOWN_" + value;
            }
        }
        public static Capture DrawEnvironmentForm(string png) {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using (var form = new Form())
            using (var label = new Label())
            using (var button = new Button()) {
                Rectangle working = Screen.PrimaryScreen.WorkingArea;
                form.Text = "Pianino Studio - Windows environment only";
                form.StartPosition = FormStartPosition.Manual;
                form.Location = new Point(working.X + 30, working.Y + 30);
                form.ClientSize = new Size(640, 240);
                label.Text = "Windows Forms desktop";
                label.SetBounds(24, 24, 560, 48);
                button.Text = "Check controls";
                button.SetBounds(24, 92, 180, 44);
                int clicks = 0;
                button.Click += delegate { clicks++; label.Text = "Drawing and controls: ready"; };
                form.Controls.Add(label); form.Controls.Add(button);
                form.Show();
                for (int i = 0; i < 5; i++) { Application.DoEvents(); Thread.Sleep(40); }
                button.PerformClick(); form.Refresh(); Application.DoEvents();
                if (clicks != 1 || !form.Visible || !button.Visible) throw new InvalidOperationException("Environment control interaction did not complete.");
                Rectangle screen = Screen.PrimaryScreen.Bounds;
                Rectangle capture = new Rectangle(form.PointToScreen(Point.Empty), form.ClientSize);
                if (capture.Width <= 0 || capture.Height <= 0 || !screen.Contains(capture))
                    throw new InvalidOperationException("The actual environment capture rectangle is outside the primary screen.");
                var result = new Capture { client_screen_bounds = Rect.From(capture), primary_screen_bounds = Rect.From(screen),
                    image_width = capture.Width, image_height = capture.Height, managed_clicks = clicks };
                using (var target = new Bitmap(capture.Width, capture.Height)) {
                    using (var graphics = Graphics.FromImage(target))
                        graphics.CopyFromScreen(capture.Location, Point.Empty, capture.Size);
                    target.Save(png, ImageFormat.Png);
                }
                using (var graphics = form.CreateGraphics()) { result.dpi_x = graphics.DpiX; result.dpi_y = graphics.DpiY; }
                form.Close();
                return result;
            }
        }
    }
}
'@
    }
    $pianinoReceipt.desktop.native_before = [PianinoWindowsEnvironment3170.Display]::Current()
    if (Test-PianinoDesktopSize $pianinoReceipt.desktop.before) {
        $pianinoReceipt.desktop.method = 'already_sufficient'
    } else {
        $pianinoModes = @([PianinoWindowsEnvironment3170.Display]::OfferedModes())
        $pianinoReceipt.desktop.offered_modes = $pianinoModes
        $pianinoMode = $pianinoModes | Where-Object { $_.Width -ge $Width -and $_.Height -ge $Height -and $_.BitsPerPixel -eq 32 } |
            Sort-Object @{ Expression = { [long]$_.Width * $_.Height } }, @{ Expression = { [Math]::Abs($_.Frequency - 60) } } |
            Select-Object -First 1
        if ($null -eq $pianinoMode) { throw ('No offered 32bpp display mode meets ' + $Width + 'x' + $Height + '.') }
        $pianinoReceipt.desktop.selected_mode = $pianinoMode
        $pianinoTest = [PianinoWindowsEnvironment3170.Display]::Change($pianinoMode.Index, $true)
        $pianinoReceipt.desktop.test_result = @{ code = $pianinoTest; name = [PianinoWindowsEnvironment3170.Display]::ResultName($pianinoTest) }
        if ($pianinoTest -ne 0) { throw ('Display-mode test failed: ' + $pianinoReceipt.desktop.test_result.name) }
        $pianinoSetResolution = Get-Command -Name 'ServerCore\Set-DisplayResolution' -ErrorAction SilentlyContinue
        if ($null -ne $pianinoSetResolution) {
            $pianinoReceipt.desktop.method = 'ServerCore\Set-DisplayResolution'
            $pianinoReceipt.desktop.cmdlet_output = @(& $pianinoSetResolution -Width $pianinoMode.Width -Height $pianinoMode.Height -Force -ErrorAction Stop | Out-String)
        } else {
            $pianinoReceipt.desktop.method = 'EnumDisplaySettingsExW + CDS_TEST + ChangeDisplaySettingsExW(flags0)'
            $pianinoApply = [PianinoWindowsEnvironment3170.Display]::Change($pianinoMode.Index, $false)
            $pianinoReceipt.desktop.apply_result = @{ code = $pianinoApply; name = [PianinoWindowsEnvironment3170.Display]::ResultName($pianinoApply) }
            if ($pianinoApply -ne 0) { throw ('Display-mode change failed: ' + $pianinoReceipt.desktop.apply_result.name) }
        }
    }
    # Re-read from a new process; do not trust a pre-change cached Screen instance.
    for ($pianinoPoll = 0; $pianinoPoll -lt 5; $pianinoPoll++) {
        $pianinoReceipt.desktop.after = Get-PianinoDesktopSnapshot
        if (Test-PianinoDesktopSize $pianinoReceipt.desktop.after) { break }
        Start-Sleep -Milliseconds 250
    }
    $pianinoReceipt.desktop.native_after = [PianinoWindowsEnvironment3170.Display]::Current()
    if (-not (Test-PianinoDesktopSize $pianinoReceipt.desktop.after)) {
        throw ('The real Windows Forms desktop is smaller than ' + $Width + 'x' + $Height + ', or its working area cannot contain an 1180x760 client window with window chrome.')
    }
    $pianinoReceipt.desktop_bounds = $pianinoReceipt.desktop.after.bounds
    $pianinoReceipt.working_area = $pianinoReceipt.desktop.after.working_area
    $pianinoReceipt.dpi = $pianinoReceipt.desktop.after.dpi
    $pianinoCapture = [PianinoWindowsEnvironment3170.Display]::DrawEnvironmentForm($pianinoScreenshotPath)
    $pianinoReceipt.client_screen_bounds = $pianinoCapture.client_screen_bounds
    $pianinoReceipt.screenshot = $pianinoCapture
    $pianinoReceipt.screenshot_sha256 = (Get-FileHash -LiteralPath $pianinoScreenshotPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $pianinoActualBounds = $pianinoCapture.primary_screen_bounds
    if ($pianinoActualBounds.width -lt $Width -or $pianinoActualBounds.height -lt $Height) {
        throw 'The screen used by the actual form capture does not meet the required desktop size.'
    }
    foreach ($pianinoDimension in @('x', 'y', 'width', 'height')) {
        if ($pianinoActualBounds.$pianinoDimension -ne $pianinoReceipt.desktop_bounds.$pianinoDimension) {
            throw 'Primary screen bounds changed between the post-change probe and the actual form capture.'
        }
    }
    $pianinoReceipt.status = 'PASS_ENVIRONMENT_ONLY'
} catch {
    $pianinoReceipt.status = 'BLOCKED_ENVIRONMENT'
    $pianinoReceipt.error = $_.Exception.Message
    throw
} finally {
    if ($pianinoReceipt.native_windows -and $null -eq $pianinoReceipt.desktop.after) {
        try { $pianinoReceipt.desktop.after = Get-PianinoDesktopSnapshot }
        catch { $pianinoReceipt.post_probe_error = $_.Exception.Message }
    }
    if ($null -ne $pianinoReceipt.desktop.after) {
        $pianinoReceipt.desktop_bounds = $pianinoReceipt.desktop.after.bounds
        $pianinoReceipt.working_area = $pianinoReceipt.desktop.after.working_area
        $pianinoReceipt.dpi = $pianinoReceipt.desktop.after.dpi
    }
    $pianinoReceipt.completed_utc = [DateTime]::UtcNow.ToString('o')
    $pianinoJson = $pianinoReceipt | ConvertTo-Json -Depth 12
    [IO.File]::WriteAllText($pianinoReceiptPath, $pianinoJson + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
    Write-Output $pianinoJson
}


