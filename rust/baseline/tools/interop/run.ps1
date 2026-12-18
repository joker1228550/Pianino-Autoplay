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
$oldCatalogOracle = $env:PIANINO_CATALOG_SEQUENCE_ORACLE_DIR
$oldVirtualOracle = $env:PIANINO_CATALOG_VIRTUAL_ORACLE_DIR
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
    # Reuse this exact compiled CLR assembly for two pure 46-byte cases.
    # 110 BPM exercises non-integer clocks. Neither initializes a profile.
    $oracle=[IO.Directory]::CreateDirectory((Join-Path $work 'catalog-oracle')).FullName
    foreach($bpm in 120,110){
        $case=[IO.Directory]::CreateDirectory((Join-Path $oracle "$bpm")).FullName
        $oracleInput=Join-Path $case 'original.sequence'
        $sequence=[IO.File]::ReadAllBytes((Join-Path (Get-Location) 'crates/neon/src/catalog_material/fixtures/online-sequencer-318701-r7.sequence'))
        $sequence[3]=[byte]$bpm
        [IO.File]::WriteAllBytes($oracleInput,$sequence)
        & "$work/bin/LegacyProbe.exe" --catalog-sequence $oracleInput (Join-Path $case 'catalog-sequence-legacy.json') 'https://onlinesequencer.net/318701'
        if ($LASTEXITCODE -ne 0) { throw "Original catalog parser oracle failed at $bpm BPM" }
    }
    $env:PIANINO_CATALOG_SEQUENCE_ORACLE_DIR=$oracle
    cargo test --release --frozen -p pianino-neon --test catalog_sequence_legacy -- --exact catalog_sequence_native_oracle --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Native catalog parser oracle failed' }
    $reports=Split-Path -Parent $Receipt
    foreach($bpm in 120,110){
        $case=Join-Path $oracle "$bpm"
        $oracleInput=Join-Path $case 'original.sequence'
        $oracleLegacy=Join-Path $case 'catalog-sequence-legacy.json'
        $oracleNative=Join-Path $case 'catalog-sequence-native.json'
        python -B "$PSScriptRoot/../catalog_sequence_oracle.py" --legacy $oracleLegacy --native $oracleNative --source-root $SourceRoot --source $oracleInput --probe "$work/bin/LegacyProbe.exe" --output (Join-Path $reports "catalog-sequence-$bpm-comparison.json")
        if ($LASTEXITCODE -ne 0) { throw "Original and native catalog parser results differ at $bpm BPM" }
        [IO.File]::Copy($oracleLegacy,(Join-Path $reports "catalog-sequence-$bpm-legacy.json"))
        [IO.File]::Copy($oracleNative,(Join-Path $reports "catalog-sequence-$bpm-native.json"))
        [IO.File]::Copy($oracleInput,(Join-Path $reports "catalog-sequence-$bpm.sequence"))
    }
    # Compare the notation converter and estimated timing with the pinned C#
    # implementation. This pure probe neither opens a profile nor requests HTTP.
    $virtualOracle=[IO.Directory]::CreateDirectory((Join-Path $work 'virtual-oracle')).FullName
    $virtualInput=Join-Path $virtualOracle 'oracle-cases.tsv'
    [IO.File]::Copy((Join-Path (Get-Location) 'crates/neon/src/catalog_virtual/oracle-cases.tsv'),$virtualInput)
    $virtualLegacy=Join-Path $virtualOracle 'catalog-virtual-legacy.json'
    $virtualNative=Join-Path $virtualOracle 'catalog-virtual-native.json'
    & "$work/bin/LegacyProbe.exe" --catalog-virtual $virtualInput $virtualLegacy 'https://virtualpiano.net/music-sheet/fixture-vp-two/'
    if ($LASTEXITCODE -ne 0) { throw 'Original VP notation oracle failed' }
    $env:PIANINO_CATALOG_VIRTUAL_ORACLE_DIR=$virtualOracle
    cargo test --release --frozen -p pianino-neon --lib -- --exact catalog_virtual::oracle::native_legacy_oracle --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Native VP notation oracle failed' }
    python -B "$PSScriptRoot/../catalog_virtual_oracle.py" --legacy $virtualLegacy --native $virtualNative --source-root $SourceRoot --source $virtualInput --probe "$work/bin/LegacyProbe.exe" --output (Join-Path $reports 'catalog-virtual-comparison.json')
    if ($LASTEXITCODE -ne 0) { throw 'Original and native VP notation or timing differ' }
    [IO.File]::Copy($virtualLegacy,(Join-Path $reports 'catalog-virtual-legacy.json'))
    [IO.File]::Copy($virtualNative,(Join-Path $reports 'catalog-virtual-native.json'))
    [IO.File]::Copy($virtualInput,(Join-Path $reports 'catalog-virtual-oracle-cases.tsv'))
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
    $env:PIANINO_CATALOG_SEQUENCE_ORACLE_DIR = $oldCatalogOracle
    $env:PIANINO_CATALOG_VIRTUAL_ORACLE_DIR = $oldVirtualOracle
    [IO.Directory]::Delete($work, $true)
}
