# Generated offline importer for the original local 3.18.7 score set.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Source,
    [Parameter(Mandatory)][string]$Destination
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
$manifest = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('__CATALOG__')) | ConvertFrom-Json
$catalog = @{}
foreach ($row in $manifest.scores) { $catalog[$row.sha256] = $row }
if ($catalog.Count -ne 128) { throw 'Неполный каталог.' }
$inputPath = (Get-Item -LiteralPath $Source -Force).FullName
$target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
$parent = [IO.Path]::GetDirectoryName($target)
if ($target -notmatch '^[A-Za-z]:\\' -or $inputPath -notmatch '^[A-Za-z]:\\' -or
    -not [IO.Directory]::Exists($parent) -or (Test-Path -LiteralPath $target)) {
    throw 'Укажите локальный источник и новое имя папки в существующем каталоге.'
}
function Assert-StockPath([string]$Path) {
    while ($Path) {
        if ([IO.File]::GetAttributes($Path) -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Ссылки в пути не поддерживаются.'
        }
        $Path = [IO.Path]::GetDirectoryName($Path)
    }
}
Assert-StockPath $inputPath
Assert-StockPath $parent
$stage = [IO.Path]::Combine($parent, '.pianino-' + [Guid]::NewGuid().ToString('N'))
$created = [Collections.Generic.List[string]]::new()
function Copy-StockScore([IO.Stream]$Stream, [long]$Length) {
    if ($Length -lt 1 -or $Length -gt 16777216) { throw 'Недопустимая длина партии.' }
    $bytes = [byte[]]::new([int]$Length)
    $offset = 0
    while ($offset -lt $Length) {
        $n = $Stream.Read($bytes, $offset, ($Length - $offset))
        if ($n -eq 0) { throw 'Документ обрезан.' }
        $offset += $n
    }
    if ($Stream.ReadByte() -ne -1) { throw 'Длина документа изменилась.' }
    $hash = [Security.Cryptography.SHA256]::Create()
    try { $key = [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant() }
    finally { $hash.Dispose() }
    if (-not $catalog.ContainsKey($key) -or $catalog[$key].bytes -ne $Length) {
        throw 'Лишний, повторный или изменённый документ.'
    }
    # Source names are never used to construct output paths.
    $name = $catalog[$key].name
    if ([IO.Path]::GetFileName($name) -cne $name -or $name -notmatch '^\d{3} .+\.autoplay$' -or $name.Contains(':')) {
        throw 'Недопустимое имя в каталоге.'
    }
    $dest = [IO.Path]::Combine($stage, $name)
    $file = [IO.File]::Open($dest, 'CreateNew', 'Write', 'None')
    try {
        $created.Add($dest)
        $file.Write($bytes, 0, $bytes.Length)
        $file.Flush($true)
    } finally { $file.Dispose() }
    if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $key) {
        throw 'Не совпала контрольная сумма сохранённой партии.'
    }
    $catalog.Remove($key)
}
$published = $false
$zip = $null
$sourceFile = $null
$null = New-Item -Path $stage -ItemType Directory
try {
    if ([IO.Directory]::Exists($inputPath)) {
        foreach ($row in $manifest.scores) {
            $path = [IO.Path]::Combine($inputPath, $row.original)
            Assert-StockPath $path
            $stream = [IO.File]::OpenRead($path)
            try { Copy-StockScore $stream $stream.Length }
            finally { $stream.Dispose() }
        }
    } else {
        $sourceFile = [IO.File]::OpenRead($inputPath)
        $key = (Get-FileHash -InputStream $sourceFile -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($key -notin $manifest.archives.PSObject.Properties.Name) {
            throw 'Требуется исходный архив Full без изменений.'
        }
        $prefix = $manifest.archives.$key
        $sourceFile.Position = 0
        $zip = [IO.Compression.ZipArchive]::new($sourceFile, [IO.Compression.ZipArchiveMode]::Read, $true)
        foreach ($entry in $zip.Entries) {
            if ($entry.Name -and $entry.FullName.StartsWith($prefix, [StringComparison]::Ordinal)) {
                $stream = $entry.Open()
                try { Copy-StockScore $stream $entry.Length }
                finally { $stream.Dispose() }
            }
        }
    }
    if ($catalog.Count -ne 0 -or $created.Count -ne 128) { throw 'Отсутствуют партии.' }
    [IO.Directory]::Move($stage, $target)
    $published = $true
    Write-Output "Проверено и сохранено 128 партий в $target"
} finally {
    if ($zip) { $zip.Dispose() }
    if ($sourceFile) { $sourceFile.Dispose() }
    if (-not $published) {
        Assert-StockPath $stage
        foreach ($path in $created) { [IO.File]::Delete($path) }
        [IO.Directory]::Delete($stage, $false)
    }
}

