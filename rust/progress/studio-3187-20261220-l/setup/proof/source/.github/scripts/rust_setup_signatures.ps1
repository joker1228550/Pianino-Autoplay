# Ephemeral internal-test envelopes for two exact existing Portable archives.
# This script is CI-only and is never included in the native setup kit.
param(
    [Parameter(Mandatory)][string]$Inputs,
    [Parameter(Mandatory)][string]$OutputDir,
    [Parameter(Mandatory)][string]$ProofCommit
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($ProofCommit -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Invalid source commit' }
$bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Inputs))
if ($bytes.Length -gt 16384) { throw 'Oversized setup signature inputs' }
$document = [Text.Encoding]::UTF8.GetString($bytes) | ConvertFrom-Json
if ($document.schema -cne 'pianino.rust-setup.signature-inputs.v1' -or
    $document.commit -cne $ProofCommit -or $document.packets.Count -ne 2) {
    throw 'Unexpected setup signature scope'
}
if (Test-Path -LiteralPath $OutputDir) { throw 'Signature output must be new' }
$root = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutputDir)).FullName
[IO.File]::WriteAllBytes((Join-Path $root 'setup-signature-inputs.json'), $bytes)
$rsaTest = [Security.Cryptography.RSA]::Create(3072)
try {
    $public = $rsaTest.ExportParameters($false)
    if ([Convert]::ToHexString($public.Exponent) -cne '010001') { throw 'Wrong RSA exponent' }
    [IO.File]::WriteAllBytes((Join-Path $root 'setup-public.bin'), $public.Modulus)
    $anchor = (Get-FileHash -LiteralPath (Join-Path $root 'setup-public.bin') -Algorithm SHA256).Hash.ToLowerInvariant()
    $rows = [Collections.Generic.List[object]]::new()
    foreach ($packet in $document.packets) {
        $name = [string]$packet.name
        if ($name -cnotmatch '\A[AB]\z' -or $packet.fields.Count -ne 14 -or
            $packet.fields[0] -cne 'PNUP4' -or $packet.fields[3] -cne 'internal-test' -or
            $packet.fields[4] -cne 'portable' -or $packet.fields[7] -cne '@ANCHOR@') { throw 'Unexpected envelope' }
        $fields = @($packet.fields | ForEach-Object { [string]$_ })
        $fields[7] = $anchor
        $raw = [Text.Encoding]::ASCII.GetBytes(($fields -join [char]10))
        $signature = $rsaTest.SignData($raw, [Security.Cryptography.HashAlgorithmName]::SHA256,
                                     [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        $manifestName = "setup-$name.manifest"
        $signatureName = "setup-$name.sig"
        if (Test-Path -LiteralPath (Join-Path $root $manifestName)) { throw 'Duplicate envelope' }
        [IO.File]::WriteAllBytes((Join-Path $root $manifestName), $raw)
        [IO.File]::WriteAllBytes((Join-Path $root $signatureName), $signature)
        $rows.Add([ordered]@{
            name = $name
            manifest = [ordered]@{ file = $manifestName; bytes = $raw.Length;
                sha256 = (Get-FileHash -LiteralPath (Join-Path $root $manifestName) -Algorithm SHA256).Hash.ToLowerInvariant() }
            signature = [ordered]@{ file = $signatureName; bytes = $signature.Length;
                sha256 = (Get-FileHash -LiteralPath (Join-Path $root $signatureName) -Algorithm SHA256).Hash.ToLowerInvariant() }
        })
    }
    $receipt = [ordered]@{
        schema = 'pianino.rust-setup.signatures.v1'; commit = $ProofCommit
        publisher_key_used = $false; private_key_exported = $false
        outer_packages_signed = $false; release_accepted = $false
        public = [ordered]@{ file = 'setup-public.bin'; bytes = $public.Modulus.Length; sha256 = $anchor }
        input = [ordered]@{ file = 'setup-signature-inputs.json'; bytes = $bytes.Length;
            sha256 = (Get-FileHash -LiteralPath $Inputs -Algorithm SHA256).Hash.ToLowerInvariant() }
        envelopes = @($rows.ToArray())
    }
    [IO.File]::WriteAllText((Join-Path $root 'setup-signatures.json'),
        ($receipt | ConvertTo-Json -Depth 14) + "`n", [Text.UTF8Encoding]::new($false))
    if ($env:GITHUB_ENV) { Add-Content -LiteralPath $env:GITHUB_ENV -Value "PN_CURRENT_ANCHOR=$anchor" -Encoding ascii }
    Write-Host 'SETUP_SIGNATURES_READY two real Portable inputs, internal-test only'
} finally { $rsaTest.Dispose() }
