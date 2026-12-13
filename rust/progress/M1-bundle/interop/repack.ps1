# Repack the checked test corpus in memory, without extracting archive paths.
# Only the BCL runs here. No GUI, legacy executable, CLR assembly from Full
# or external settings are loaded.
param(
    [Parameter(Mandatory)][string]$Source,
    [Parameter(Mandatory)][string]$Destination
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$archive=[IO.Compression.ZipFile]::OpenRead($Source)
try {
    if ($archive.Entries.Count -ne 129) { throw 'Expected the 128-song fixture' }
    $json=$archive.GetEntry('library.json')
    if ($null -eq $json -or $json.Length -gt 16MB) { throw 'Bad manifest' }
    $inputStream=$json.Open()
    try { $doc=[Text.Json.JsonDocument]::Parse($inputStream,[Text.Json.JsonDocumentOptions]::new()) }
    finally { $inputStream.Dispose() }
    try {
        $root=$doc.RootElement
        $songs=$root.GetProperty('Songs')
        if ($root.GetProperty('Version').GetInt32() -ne 1 -or $songs.GetArrayLength() -ne 128) { throw 'Unexpected format' }
        $outStream=[IO.File]::Open($Destination,'CreateNew','ReadWrite','None')
        try {
            $outZip=[IO.Compression.ZipArchive]::new($outStream,[IO.Compression.ZipArchiveMode]::Create,$true)
            try {
                $seen=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
                [long]$total=0
                foreach ($part in $songs.EnumerateArray()) {
                    $id=$part.GetProperty('Entry').GetProperty('Id').GetString()
                    if ($id -cnotmatch '^[0-9a-f]{32}$' -or !$seen.Add($id)) { throw 'Invalid or repeated ID' }
                    $key="songs/$id.autoplay"
                    $entry=$archive.GetEntry($key)
                    if ($null -eq $entry -or $entry.Length -gt 32MB) { throw "Bad member $id" }
                    $total+=$entry.Length
                    if ($total -gt 42838423) { throw 'Unexpected byte count' }
                    $stream=$entry.Open()
                    try { $hash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) }
                    finally { $stream.Dispose() }
                    if ($hash -ne $part.GetProperty('FileHash').GetString()) { throw "Changed member $id" }
                    $stream=$entry.Open()
                    try {
                        $target=$outZip.CreateEntry($key,[IO.Compression.CompressionLevel]::Optimal).Open()
                        try { $stream.CopyTo($target) } finally { $target.Dispose() }
                    } finally { $stream.Dispose() }
                }
                $target=$outZip.CreateEntry('library.json',[IO.Compression.CompressionLevel]::Optimal).Open()
                try {
                    $writer=[Text.Json.Utf8JsonWriter]::new($target)
                    try { $doc.WriteTo($writer) } finally { $writer.Dispose() }
                } finally { $target.Dispose() }
                if ($total -ne 42838423) { throw 'Missing song bytes' }
                "NET=$([Environment]::Version) pwsh=$($PSVersionTable.PSVersion) verified=$($seen.Count) source_bytes=$total"
            } finally { $outZip.Dispose() }
        } finally { $outStream.Dispose() }
    } finally { $doc.Dispose() }
} finally { $archive.Dispose() }
