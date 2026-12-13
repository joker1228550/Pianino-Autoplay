# Synthetic 3.1 documents. Only the 3.18.7 preparation and playback methods
# are the reference. No entry point, UI, audio device or keyboard is used.
# System.Text.Json binds the 13 fixture fields to the actual SongDocument
# type because PowerShell 7 lacks Desktop's System.Web.Extensions reader.
[CmdletBinding()]
param(
    [string]$Full = $env:FULL,
    [switch]$WriteReference
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$exeHash = 'f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29'
$inputHash = 'aa0c1983aa95d6ef88d5fd56ef9e4fdb497b336f6b5fca54328e66164700a143'
function Import-ReferenceAssembly([string]$Name, [string]$Expected) {
    $entry = $archive.GetEntry("Pianino_Studio_3.18.7_Neon/App/$Name")
    if (!$entry -or $entry.Length -gt 32MB) { throw "Missing or invalid assembly: $Name" }
    $source = $entry.Open()
    $buffer = [IO.MemoryStream]::new()
    try {
        $source.CopyTo($buffer)
        $buffer.Position = 0
        if ((Get-FileHash -InputStream $buffer -Algorithm SHA256).Hash -ne $Expected) {
            throw "Reference SHA-256 mismatch: $Name"
        }
        $buffer.Position = 0
        [Runtime.Loader.AssemblyLoadContext]::Default.LoadFromStream($buffer)
    } finally {
        $buffer.Dispose()
        $source.Dispose()
    }
}

if (!$Full) { throw 'Supply -Full with the original 3.18.7 Neon Full ZIP.' }
$archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Full).Path)
try {
    $null = Import-ReferenceAssembly 'WindowsInput.dll' $inputHash
    $assembly = Import-ReferenceAssembly 'Tower Unite Instrument Autoplayer.exe' $exeHash
} finally {
    $archive.Dispose()
}

$flags = [Reflection.BindingFlags]'Public,NonPublic,Static,Instance,DeclaredOnly'
function Get-CoreType([string]$Name) {
    $assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.$Name", $true)
}
function Get-ReferenceField($Object, [string]$Name) {
    # Preserve typed collections, even when a list has zero or one element.
    return ,$Object.GetType().GetField($Name, $flags).GetValue($Object)
}
$docType = Get-CoreType 'SongDocument'
$prepare = (Get-CoreType 'SongDocumentCodec').GetMethod('Prepare', $flags)
$create = (Get-CoreType 'PlaybackTimeline').GetMethod('Create', $flags)
$options = [Text.Json.JsonSerializerOptions]::new()
$options.IncludeFields = $true
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$required = @('Format','Notes','NormalDelayMs','FastDelayMs','SingleKeyHoldMs',
              'ChordInternalDelayMs','MaxNotesPerBurst','BurstGapMs','Delays',
              'Mappings','TimedNotes','DurationMs','TimingReferenceNormalMs')

function Read-SyntheticSong([string]$File) {
    $path = Join-Path $PSScriptRoot "fixtures/$File"
    $bytes = [IO.File]::ReadAllBytes($path)
    $header, $json = $utf8.GetString($bytes) -split "`n", 2
    if ($header -cne 'Version: 3.1') { throw "Wrong fixture header: $File" }
    $fields = ConvertFrom-Json -InputObject $json -AsHashtable
    if ($fields.Format -cne '3.1' -or (Compare-Object $required @($fields.Keys) -CaseSensitive)) {
        throw "Expected only the 13 required fields: $File"
    }
    $doc = [Text.Json.JsonSerializer]::Deserialize($json, $docType, $options)
    if ($doc.MidiEvents.Count -or $doc.MidiImportWarnings.Count -or $doc.MidiSourceName -or
        $doc.ExecutionProfile -or $doc.MusicWorkspace -or $doc.MajesticSustain) {
        throw "Unexpected optional data in $File"
    }
    $prepared = $prepare.Invoke($null, @($doc))
    $copy = Get-ReferenceField $prepared 'Document'
    $timeline = $create.Invoke($null, @($prepared, $false, [Threading.CancellationToken]::None))
    $voices = Get-ReferenceField $timeline 'Voices'
    $attacks = foreach ($voice in $voices) {
        $note = Get-ReferenceField $voice 'Event'
        $key = Get-ReferenceField $voice 'Key'
        if ($key.Character -cne $note.Character) { throw "Playback key mismatch in $File" }
        [ordered]@{
            start_ms = $note.StartMs
            duration_ms = $note.DurationMs
            midi = $note.MidiNoteNumber
            velocity = $note.Velocity
            key = [string]$note.Character
        }
    }
    # Prepare creates a fresh object whose Format defaults to 3.2.
    # Preserve the independent 3.1 input label and digest for comparison.
    [ordered]@{
        file = $File
        source_sha256 = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
        source_format = $fields.Format
        prepared_format = $copy.Format
        notes = $copy.Notes
        duration_ms = Get-ReferenceField $timeline 'DurationMs'
        midi_events = (Get-ReferenceField $timeline 'MidiEvents').Count
        has_original_midi = Get-ReferenceField $timeline 'HasOriginalMidi'
        attacks = @($attacks)
    }
}

$reference = [ordered]@{
    synthetic = $true
    assembly_sha256 = $exeHash
    windows_input_sha256 = $inputHash
    cases = @(
        Read-SyntheticSong 'manual.autoplay'
        Read-SyntheticSong 'timed.autoplay'
    )
}
$expected = Join-Path $PSScriptRoot 'reference.json'
$output = ($reference | ConvertTo-Json -Depth 8).Replace("`r`n", "`n") + "`n"
if ($WriteReference) {
    [IO.File]::WriteAllText($expected, $output, $utf8)
} elseif ([IO.File]::ReadAllText($expected, $utf8) -cne $output) {
    throw 'Synthetic 3.1 observations differ from reference.json'
}
foreach ($row in $reference.cases) {
    Write-Host "PASS synthetic $($row.file) $($row.source_format) -> $($row.prepared_format), $($row.attacks.Count) voices, $($row.duration_ms) ms"
}
