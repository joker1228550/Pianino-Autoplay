# Executes only the pinned 3.18.7 Build timing initialization. No player, UI,
# game input, assembly from a distribution, or private musical data is loaded.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Root,
      [Parameter(Mandatory=$true)][string]$Output)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($PSVersionTable.PSEdition -ne 'Desktop') { throw 'Use Windows PowerShell 5.1' }
$pin = [ordered]@{
    'Core/KeyboardPlaybackPlan.cs' = '8b21699330059fd1dae1f8dedb30a5fe5718474d3b770e6eb2edbe60020cae00'
    'Core/Autoplayer.cs' = '9307fb0c365a1b9fd70fda48292c1b104cf4ba1b1b0360ee4a9cb61ddc993e0b'
    'GUI/PlaybackControls.cs' = 'dc8831d72a2de9e4d4dbb8d24d5ce0624c802e7d94ee5c7ab54a3387c181c973'
    'Core/PlaybackEngine.cs' = '3bf33436a706b89d24309e39b719ecebc0307f1a4f7d3a6bd3dbbfbca6538e0f'
    'GUI/GraphicalUserInterface.Settings311.cs' = 'cbbe7be7e538564e75bb0cae09a0bab54d0ec85f6dc03e44e46e1d548b508d75'
    'Properties/Settings.settings' = '5ef838ad989e451bfb92d5a08f278444cfb1b3dbc2e5c84010bb5de4bf81a7bb'
    'GUI/GraphicalUserInterface.Designer.cs' = 'bba5074a7a0ae6db2f2b7b79b3a8fb55c93661e15492be914e9480bd503eb907'
}
function HashBytes([byte[]]$Bytes) {
    $sha=[Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($sha.ComputeHash($Bytes)).Replace('-','').ToLowerInvariant() }
    finally { $sha.Dispose() }
}
$utf8 = New-Object Text.UTF8Encoding($false)
$files = @(); $texts = @{}
foreach ($name in $pin.Keys) {
    $relative = 'Tower Unite Instrument Autoplayer/' + $name
    $path = Join-Path $Root $relative
    $bytes = [IO.File]::ReadAllBytes($path)
    $digest = HashBytes $bytes
    if ($digest -ne $pin[$name]) { throw "Changed 3.18.7 source: $relative" }
    $files += [ordered]@{ file=$relative; sha256=$digest }
    $texts[$name]=$utf8.GetString($bytes)
}
$source = $texts['Core/KeyboardPlaybackPlan.cs']
$build = $source.IndexOf('private static KeyboardPlaybackPlan Build(')
$start = $source.IndexOf('            KeyboardPlaybackPlan plan =', $build)
$end = $source.IndexOf('            double[] releasedAt =', $start)
if ($build -lt 0 -or $start -lt $build -or $end -le $start) { throw 'Pinned Build range is missing' }
$slice = $source.Substring($start, $end-$start)
$constants = [regex]::Matches($source, 'internal const int StableMinimum(?:Hold|KeyGap|ModifierLead|BurstGap)Ms = \d+;')
if ($constants.Count -ne 4) { throw 'Pinned stable minimum declarations differ' }
$constantText = ($constants | ForEach-Object { $_.Value }) -join "`n"
$designer = $texts['GUI/GraphicalUserInterface.Designer.cs']
$settings = $texts['GUI/GraphicalUserInterface.Settings311.cs']
foreach ($needle in @('this.SingleKeyHoldBox.Minimum = new decimal(new int[] { 1, 0, 0, 0 });',
    'this.MaxNotesBox.Minimum = new decimal(new int[] { 1, 0, 0, 0 });',
    'this.BurstGapBox.Minimum = new decimal(new int[] { 0, 0, 0, 0 });')) {
    if (-not $designer.Contains($needle)) { throw 'Pinned NumericUpDown minimum differs' }
}
foreach ($needle in @('SettingsNumber311("SettingsKeyHold", SingleKeyHoldBox.Minimum, 10000)',
    'SettingsNumber311("SettingsChordLead", 0, 10000)', 'SettingsNumber311("SettingsBurstSize", 1, 128)',
    'SettingsNumber311("SettingsBurstGap", 0, 10000)')) {
    if (-not $settings.Contains($needle)) { throw 'Pinned settings field bounds differ' }
}
$adapter = @'
using System;
using System.Collections.Generic;
namespace LegacyTimingInitialization {
public enum KeyboardPlaybackMode { PreserveTempo, ReliableInput }
public sealed class KeyboardExecutionProfile {
 public int MinimumHoldMs,MinimumModifierLeadMs,MinimumKeyGapMs,MaximumChordKeys,MinimumBurstGapMs;
 public double MeasuredTimerP99Ms; public string Name="";
}
public sealed class SongDocument { public KeyboardExecutionProfile ExecutionProfile; public int MaxNotesPerBurst,BurstGapMs; }
public sealed class PlaybackTimeline { public List<int> Voices=new List<int>(); }
public sealed class KeyboardTimingAnalysis {
 public KeyboardPlaybackMode PlaybackMode; public int HoldMs,ModifierLeadMs,KeyGapMs,MaxNotesPerBurst,BurstGapMs;
 public int TimerJitterBudgetMs,ProjectedNoteCount,SharedKeyConflictCount;
 public string ExecutionProfileName; public double DispatchHeadroomMs;
}
public sealed class KeyboardPlaybackPlan {
 public PlaybackTimeline Timeline;
__CONSTANTS__
 public static KeyboardTimingAnalysis Initialize(SongDocument document, int hold, int lead, KeyboardPlaybackMode keyboardMode) {
 bool automatic=false; int sharedConflicts=0; var timeline=new PlaybackTimeline();
__SLICE__
 return analysis;
 }
}
}
'@
$adapter=$adapter.Replace('__CONSTANTS__',$constantText).Replace('__SLICE__',$slice)
$adapter=$adapter.Replace("`r`n","`n")
Add-Type -TypeDefinition $adapter -Language CSharp
$cases=@()
foreach ($sample in @(
    @{id='defaults'; values=@(25,8,5,15); saved=$false},
    @{id='zeros'; values=@(1,0,128,0); saved=$false},
    @{id='maximum'; values=@(10000,10000,1,10000); saved=$false},
    @{id='profile'; values=@(25,6,5,15); saved=$true},
    @{id='reviewed'; values=@(35,6,4,12); saved=$false}
)) {
 foreach ($mode in @('PreserveTempo','ReliableInput')) {
    $document=New-Object LegacyTimingInitialization.SongDocument
    $document.MaxNotesPerBurst=$sample.values[2]; $document.BurstGapMs=$sample.values[3]
    if ($sample.saved) {
        $profile=New-Object LegacyTimingInitialization.KeyboardExecutionProfile
        $profile.MinimumHoldMs=40; $profile.MinimumKeyGapMs=21; $profile.MinimumModifierLeadMs=9
        $profile.MaximumChordKeys=3; $profile.MinimumBurstGapMs=22; $profile.MeasuredTimerP99Ms=3.1
        $profile.Name='bounded oracle'; $document.ExecutionProfile=$profile
    }
    $typed=[LegacyTimingInitialization.KeyboardPlaybackMode]([Enum]::Parse([LegacyTimingInitialization.KeyboardPlaybackMode],$mode))
    $actual=[LegacyTimingInitialization.KeyboardPlaybackPlan]::Initialize($document,$sample.values[0],$sample.values[1],$typed)
    $cases += [ordered]@{ id=($sample.id+'-'+$mode); manual=$sample.values; mode=$mode; saved_profile=$sample.saved;
        actual=[ordered]@{ hold_ms=$actual.HoldMs; key_gap_ms=$actual.KeyGapMs; modifier_lead_ms=$actual.ModifierLeadMs;
            max_notes_per_burst=$actual.MaxNotesPerBurst; burst_gap_ms=$actual.BurstGapMs;
            headroom_ms=$actual.DispatchHeadroomMs; jitter_ms=$actual.TimerJitterBudgetMs } }
 }
}
$receipt=[ordered]@{ schema='pianino-keyboard-timing-legacy-oracle-v1'; version='3.18.7.0';
    scope='actual-source-initialization-only'; source_files=$files; cases=$cases;
    executed_slice_sha256=(HashBytes ($utf8.GetBytes($slice))); adapter_sha256=(HashBytes ($utf8.GetBytes($adapter)));
    physical_input=$false; physical_sound=$false; physical_game=$false; production_acceptance=$false;
    framework=[Environment]::Version.ToString(); passed=$true }
$encoded=$utf8.GetBytes(($receipt | ConvertTo-Json -Depth 8)+"`n")
$stream=New-Object IO.FileStream($Output,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
try { $stream.Write($encoded,0,$encoded.Length); $stream.Flush($true) } finally { $stream.Dispose() }
Write-Output 'Pinned 3.18.7 initialization executed: 10 cases; no playback or input.'
