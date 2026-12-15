# Disposable, unpartitioned 128 MiB file on the hosted test worker only.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:PN_RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows') { throw 'Hosted Windows worker required' }
$folder = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $folder | Out-Null
$image = Join-Path $folder 'empty.vhdx'
$script = Join-Path $folder 'create.txt'
Set-Content -LiteralPath $script -Value ('create vdisk file="' + $image + '" maximum=128 type=expandable') -Encoding ascii
diskpart.exe /s $script
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $image -PathType Leaf)) { throw 'No scratch file' }
$mounted = Mount-DiskImage -ImagePath $image -StorageType VHDX -NoDriveLetter -PassThru
try {
    if (!$mounted.Attached -or $mounted.ImagePath -ne $image) { throw 'Image mismatch' }
    $disk = @($mounted | Get-Disk)
    if ($disk.Count -ne 1 -or $disk[0].IsBoot -or $disk[0].IsSystem -or
        $disk[0].Size -ne 128MB -or $disk[0].PartitionStyle -ne 'RAW' -or
        $disk[0].NumberOfPartitions -ne 0) { throw 'Unexpected scratch image' }
    $mounted | Get-Disk | Initialize-Disk -PartitionStyle MBR
    $part = $mounted | Get-Disk | New-Partition -UseMaximumSize -AssignDriveLetter
    if (!$part.DriveLetter -or $part.DiskNumber -ne $disk[0].Number -or
        $part.Size -gt 128MB -or $part.Size -lt 100MB) { throw 'Unexpected scratch partition' }
    $volume = $part | Format-Volume -FileSystem NTFS -NewFileSystemLabel 'PN-TEST' -Confirm:$false
    if ($volume.FileSystemLabel -ne 'PN-TEST' -or $volume.DriveLetter -ne $part.DriveLetter) {
        throw 'Scratch volume unavailable'
    }
    $drive = [string]$volume.DriveLetter + ':\'
    python -B .github/scripts/portable_pressure.py "$env:RUNNER_TEMP/slots" $drive
    if ($LASTEXITCODE -ne 0) { throw 'Storage pressure check failed' }
} finally {
    Dismount-DiskImage -ImagePath $image
}
