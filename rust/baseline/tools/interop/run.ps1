# Reference lab only. The application and its standalone tests have no CLR dependency.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceRoot,
    [Parameter(Mandatory)][string]$Receipt,
    [string]$FirstStart
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Run with Windows PowerShell Core on a .NET Framework 4.8 build host.' }
$work = [IO.Directory]::CreateTempSubdirectory('pn-exchange-').FullName
$clock = [Diagnostics.Stopwatch]::StartNew()
$oldDir = $env:PIANINO_INTEROP_DIR
$oldPhase = $env:PIANINO_INTEROP_PHASE
function Invoke-PianinoExchange([string]$Phase) {
    $env:PIANINO_INTEROP_PHASE = $Phase
    $test = 'bundle::attachments::interop::legacy_exchange'
    $lines = @(cargo test --release --frozen -p pianino-neon --bin pianino-neon -- --exact $test --ignored --nocapture)
    $lines | ForEach-Object { Write-Host $_ }
    if ($LASTEXITCODE -ne 0 -or !($lines -match 'test result: ok\. 1 passed')) {
        throw "Rust exchange failed at $Phase"
    }
    if ($Phase -in @('receive','disk')) {
        $result = @($lines -match '^INTEROP_OK legacy=true ')
        if ($result.Count -ne 1) { throw 'Missing Rust receipt' }
        return $result[0]
    }
}
function Get-ExchangeDigest([string]$Name) {
    (Get-FileHash -LiteralPath (Join-Path $work $Name) -Algorithm SHA256).Hash.ToLowerInvariant()
}
Push-Location (Join-Path $PSScriptRoot '../../..')
try {
    $env:PIANINO_INTEROP_DIR = $work
    & "$PSScriptRoot/compile.ps1" -SourceRoot $SourceRoot -OutputDir "$work/bin"
    Invoke-PianinoExchange 'send'
    $v1 = Get-ExchangeDigest 'rust.zip'
    $v2 = Get-ExchangeDigest 'neon2.zip'
    $legacy = @(& "$work/bin/LegacyProbe.exe" "$work/profile" "$work/rust.zip" "$work/legacy.zip" "$work/neon2.zip")
    $legacy | ForEach-Object { Write-Host $_ }
    if ($LASTEXITCODE -ne 0 -or @($legacy -match '^PASS LegacyProbe 3\.18\.7 ').Count -ne 1) {
        throw 'Legacy library exchange failed'
    }
    if ((Get-ExchangeDigest 'rust.zip') -ne $v1 -or (Get-ExchangeDigest 'neon2.zip') -ne $v2) {
        throw '3.18.7 modified a source ZIP'
    }
    $back = Get-ExchangeDigest 'legacy.zip'
    $rust = Invoke-PianinoExchange 'receive'
    if ((Get-ExchangeDigest 'legacy.zip') -ne $back) { throw 'Rust modified the legacy ZIP' }
    $diskArgs=@((Join-Path (Get-Location) 'target/release/pianino-profile.exe'), $work, (Join-Path (Split-Path -Parent $Receipt) 'profile-disk.json'))
    if ($FirstStart) { $diskArgs += $FirstStart }
    python -B "$PSScriptRoot/../profile_disk.py" @diskArgs
    if ($LASTEXITCODE -ne 0) { throw 'Direct legacy disk migration failed' }
    $reports = Split-Path -Parent $Receipt
    python -B "$PSScriptRoot/../profile_versions.py" $diskArgs[0] $work (Join-Path $reports 'profile-plan.json') (Join-Path $reports 'profile-versions.json')
    if ($LASTEXITCODE -ne 0) { throw 'Eight profile migrations failed' }
    $disk = Invoke-PianinoExchange 'disk'
    & "$work/bin/LegacyProbe.exe" --metadata "$work/profile-meta" "$work/rust.zip" "$work/metadata-reference.json"
    if ($LASTEXITCODE -ne 0) { throw 'Legacy metadata fixture failed' }
    python -B "$PSScriptRoot/../profile_metadata.py" (Join-Path (Get-Location) 'target/release/pianino-profile.exe') $work (Join-Path (Split-Path -Parent $Receipt) 'profile-metadata.json')
    if ($LASTEXITCODE -ne 0) { throw 'Legacy metadata migration failed' }
    [ordered]@{
        commit=$env:GITHUB_SHA
        probe_sha256=(Get-ExchangeDigest 'bin/LegacyProbe.exe')
        rust_sha256=$v1
        neon2_sha256=$v2
        legacy_sha256=$back
        legacy=($legacy -match '^PASS LegacyProbe ')[0]
        rust=$rust
        disk=$disk
        elapsed_ms=$clock.ElapsedMilliseconds
    } | ConvertTo-Json | Set-Content -LiteralPath $Receipt -Encoding utf8
} finally {
    Pop-Location
    $env:PIANINO_INTEROP_DIR = $oldDir
    $env:PIANINO_INTEROP_PHASE = $oldPhase
    [IO.Directory]::Delete($work, $true)
}
