# Optional, passive, local observer. No keyboard hooks, game input, network,
# audio recording, profile inspection, or automated acceptance.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Bundle,
    [Parameter(Mandatory=$true)][int]$StudioPid,
    [Parameter(Mandatory=$true)][string]$Output,
    [ValidateRange(5,28800)][int]$DurationSeconds = 28800,
    [ValidateRange(5,60)][int]$IntervalSeconds = 10
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$names = @('Pianino_Studio.exe','pianino-profile.exe','bank.bin','WebView2Loader.dll',
    'README_RU.txt','build.json','THIRD_PARTY_NOTICES.txt','fonts/Manrope-Bold.ttf',
    'fonts/Manrope-OFL.txt','fonts/Manrope-Regular.ttf','fonts/Manrope-SemiBold.ttf',
    'fonts/Unbounded-Medium.ttf','fonts/Unbounded-OFL.txt','fonts/font-provenance.json')
$root = (Resolve-Path -LiteralPath $Bundle).ProviderPath
$exe = Join-Path $root 'Pianino_Studio.exe'
$manifest = Join-Path $root 'SHA256SUMS.txt'
$buildPath = Join-Path $root 'build.json'
function HashFile([string]$Path) {
    (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}
function VerifyBundle {
    if ((Get-Item -LiteralPath $manifest).Length -gt 65536 -or
        (Get-Item -LiteralPath $buildPath).Length -gt 2097152) { throw 'Unbounded bundle metadata' }
    $rows = @([IO.File]::ReadAllLines($manifest))
    if ($rows.Count -ne $names.Count) { throw 'Wrong manifest member count' }
    $seen = @{}
    foreach ($line in $rows) {
        if ($line -cnotmatch '^([a-f0-9]{64})  (.+)$') { throw 'Invalid manifest line' }
        $digest = $Matches[1]
        $name = $Matches[2]
        if ($names -cnotcontains $name -or $seen.ContainsKey($name)) { throw 'Unexpected manifest member' }
        $seen[$name] = $digest
        $path = Join-Path $root $name
        if ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Reparse-point bundle member'
        }
        if ((HashFile $path) -cne $digest) { throw 'Bundle hash mismatch' }
    }
    $build = Get-Content -LiteralPath $buildPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($build.commit -cnotmatch '^[a-f0-9]{40}$' -or $build.version -cne '3.18.7' -or
        $build.portable_schema -cne 'pianino-rust-portable-15-v1' -or
        $build.exe_sha256 -cne $seen['Pianino_Studio.exe']) { throw 'Wrong Portable identity' }
    return @{commit=$build.commit; exe_sha256=$build.exe_sha256; manifest_sha256=(HashFile $manifest)}
}
$binding = VerifyBundle
$proc = Get-Process -Id $StudioPid
$start = $proc.StartTime.ToUniversalTime().Ticks
if ($proc.HasExited -or -not [String]::Equals([IO.Path]::GetFullPath($proc.MainModule.FileName),
        [IO.Path]::GetFullPath($exe), [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Select the PID of this exact extracted Pianino Studio'
}
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class PianinoPassiveResources {
    [DllImport("user32.dll", SetLastError=true)] static extern uint GetGuiResources(IntPtr p, uint flags);
    [DllImport("kernel32.dll")] static extern void SetLastError(uint error);
    public static uint Read(IntPtr process, uint kind) {
        SetLastError(0);
        uint value=GetGuiResources(process,kind);
        int error=Marshal.GetLastWin32Error();
        if(value==0 && error!=0) throw new Win32Exception(error);
        return value;
    }
}
'@
$os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$osBuild = [int]$os.CurrentBuildNumber
$osRevision = [int]$os.UBR
if ($osBuild -lt 10240 -or $osRevision -lt 0) { throw 'Unsupported OS build' }
$utf8 = New-Object System.Text.UTF8Encoding($false)
$fullOutput = [IO.Path]::GetFullPath($Output)
if ($fullOutput.StartsWith($root.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Write evidence outside the Portable bundle'
}
$file = [IO.File]::Open($fullOutput,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
$writer = [IO.StreamWriter]::new($file,$utf8)
$writer.AutoFlush = $true
function Emit($row) { $writer.WriteLine(($row | ConvertTo-Json -Compress -Depth 5)) }
$clock = [Diagnostics.Stopwatch]::StartNew()
$number = 0
$complete = $false
$reason = 'interrupted'
$lastBinding = $null
try {
    Emit ([ordered]@{schema='pianino.owner-passive-resources.v1'; kind='header'; version='3.18.7';
        commit=$binding.commit; exe_sha256=$binding.exe_sha256; manifest_sha256=$binding.manifest_sha256;
        pid=$StudioPid; process_start_ticks=$start; os_build=$osBuild; os_revision=$osRevision;
        os_64bit=[Environment]::Is64BitOperatingSystem; requested_seconds=$DurationSeconds;
        interval_seconds=$IntervalSeconds; diagnostic_only=$true; physical_acceptance=$false})
    $first = [long]-1
    $duration = [long]$DurationSeconds * 1000
    while ($true) {
        $proc.Refresh()
        if ($proc.HasExited) { $reason='process-exited'; break }
        if ($proc.StartTime.ToUniversalTime().Ticks -ne $start) { $reason='process-changed'; break }
        $elapsed = [long]$clock.ElapsedMilliseconds
        if ($first -lt 0) { $first = $elapsed }
        $sample = [ordered]@{kind='sample'; ordinal=$number+1; elapsed_ms=$elapsed; pid=$StudioPid;
            cpu_100ns=[long]$proc.TotalProcessorTime.Ticks; private_bytes=[long]$proc.PrivateMemorySize64;
            working_set_bytes=[long]$proc.WorkingSet64; handles=[long]$proc.HandleCount;
            threads=[long]$proc.Threads.Count; gdi=[long][PianinoPassiveResources]::Read($proc.Handle,0);
            user_objects=[long][PianinoPassiveResources]::Read($proc.Handle,1)}
        Emit $sample
        $number++
        if ($elapsed - $first -ge $duration) {
            $lastBinding = VerifyBundle
            $proc.Refresh()
            if ($proc.HasExited) { $reason='process-exited'; break }
            if ($lastBinding.commit -cne $binding.commit -or
                $lastBinding.exe_sha256 -cne $binding.exe_sha256 -or
                $lastBinding.manifest_sha256 -cne $binding.manifest_sha256) {
                $reason='bundle-changed'; break
            }
            $complete=$true; $reason='elapsed'; break
        }
        # No drift accumulation, no synthetic replacement of missing samples.
        $next = $first + [Math]::Min($duration, ([long]([Math]::Floor(($elapsed-$first) / ($IntervalSeconds*1000)))+1)*$IntervalSeconds*1000)
        $delay = $next - $clock.ElapsedMilliseconds
        if ($delay -gt 0) { Start-Sleep -Milliseconds ([int]$delay) }
    }
} catch {
    $reason='observation-failed'
    throw
} finally {
    try {
        Emit ([ordered]@{kind='footer'; elapsed_ms=[long]$clock.ElapsedMilliseconds; samples=$number;
            complete=$complete; reason=$reason; binding_verified=($null -ne $lastBinding -and $complete);
            physical_acceptance=$false})
    } finally { $writer.Dispose(); $proc.Dispose() }
}
if (-not $complete) { throw 'Observation incomplete; evidence retained' }
Write-Output 'Passive observation finished. No physical or release acceptance is inferred.'
