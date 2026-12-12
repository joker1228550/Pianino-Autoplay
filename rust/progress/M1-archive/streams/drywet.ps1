# Validate exported SMF independently, using the shipped reader only.
param([Parameter(Mandatory=$true)][string]$Folder)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$dll = Join-Path $Folder 'Melanchall.DryWetMidi.dll'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $dll).Hash -ne '4f208df5601a711fc0399c5aaf6a15b7368f41dfe9b6bc11fedae098afd00a5a') {
    throw 'DryWetMIDI hash mismatch'
}
$lib = [Reflection.Assembly]::LoadFrom($dll)
if ($lib.GetName().Version.ToString() -ne '7.2.0.0') { throw 'DryWetMIDI version mismatch' }
$settings = [Melanchall.DryWetMidi.Core.ReadingSettings]::new()
$settings.EndOfTrackStoringPolicy = 'Store'
$settings.MissedEndOfTrackPolicy = 'Abort'
$settings.UnexpectedTrackChunksCountPolicy = 'Abort'
$settings.SilentNoteOnPolicy = 'NoteOn'
Write-Output 'id,stream,drywet_messages,drywet_us'
foreach ($row in (Import-Csv -LiteralPath (Join-Path $Folder 'rust.csv'))) {
    $file = Join-Path $Folder "$($row.id)-$($row.stream).mid"
    $m = [Melanchall.DryWetMidi.Core.MidiFile]::Read($file,$settings)
    if ($m.Chunks.Count -ne 1 -or $m.TimeDivision.TicksPerQuarterNote -ne 25000 -or $m.OriginalFormat -ne 'SingleTrack') {
        throw 'Header mismatch'
    }
    $events = $m.Chunks[0].Events
    if ($events[0].EventType -ne 'SetTempo' -or $events[0].MicrosecondsPerQuarterNote -ne 500000 -or
        $events[$events.Count-1].EventType -ne 'EndOfTrack') { throw 'Tempo/EOT mismatch' }
    $count = 0
    $ticks = 0L
    foreach ($e in $events) {
        $ticks += $e.DeltaTime
        if ($e -is [Melanchall.DryWetMidi.Core.ChannelEvent]) { $count++ }
    }
    $us = $ticks * 20L
    if ($count -ne [int]$row.messages -or $us -ne [long]$row.smf_us) { throw 'Message count or duration mismatch' }
    Write-Output "$($row.id),$($row.stream),$count,$us"
}
