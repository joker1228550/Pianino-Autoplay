# One exact existing Portable for the first native owner-channel proof.
# Uses the established ephemeral PNUP4 internal-test signing scheme. This is
# separate from the two-package Setup acceptance and is never shipped in a kit.
param(
    [Parameter(Mandatory)][string]$Inputs,
    [Parameter(Mandatory)][string]$OutputDir,
    [Parameter(Mandatory)][string]$ProofCommit
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($ProofCommit -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Invalid source commit' }
$bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Inputs))
if ($bytes.Length -gt 16384) { throw 'Oversized owner signature inputs' }
$document = [Text.Encoding]::UTF8.GetString($bytes) | ConvertFrom-Json
if ($document.schema -cne 'pianino.rust-owner.transport.signature-inputs.v1' -or
    $document.commit -cne $ProofCommit -or @($document.packets).Count -ne 1) {
    throw 'Unexpected single-C signature scope'
}
$packet = $document.packets[0]
if ($packet.name -cne 'C' -or $packet.fields.Count -ne 14 -or
    $packet.fields[0] -cne 'PNUP4' -or $packet.fields[1] -cne 'PianinoStudio.Rust' -or
    $packet.fields[2] -cne 'windows-x86_64' -or $packet.fields[3] -cne 'internal-test' -or
    $packet.fields[4] -cne 'portable' -or $packet.fields[5] -cne '3.18.7' -or
    $packet.fields[6] -cne 'RSA3072-SHA256-PKCS1' -or $packet.fields[7] -cne '@ANCHOR@' -or
    $packet.fields[8] -cnotmatch '\A[1-9][0-9]*\z' -or
    $packet.fields[9] -cnotmatch '\A[0-9a-f]{40}\z' -or
    $packet.fields[10] -cnotmatch '\A[1-9][0-9]*\z' -or
    $packet.fields[11] -cnotmatch '\A[0-9a-f]{64}\z' -or
    $packet.fields[12] -cnotmatch '\A[0-9a-f]{64}\z' -or $packet.fields[13] -cne '') {
    throw 'Unexpected exact PNUP4 envelope'
}
if (Test-Path -LiteralPath $OutputDir) { throw 'Signature output must be new' }
$root = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutputDir)).FullName
[IO.File]::WriteAllBytes((Join-Path $root 'owner-signature-inputs.json'), $bytes)
$rsaTest = [Security.Cryptography.RSA]::Create(3072)
try {
    $public = $rsaTest.ExportParameters($false)
    if ([Convert]::ToHexString($public.Exponent) -cne '010001' -or $public.Modulus.Length -ne 384) {
        throw 'Wrong test public key'
    }
    [IO.File]::WriteAllBytes((Join-Path $root 'owner-public.bin'), $public.Modulus)
    $anchor = (Get-FileHash -LiteralPath (Join-Path $root 'owner-public.bin') -Algorithm SHA256).Hash.ToLowerInvariant()
    $fields = @($packet.fields | ForEach-Object { [string]$_ })
    $fields[7] = $anchor
    $raw = [Text.Encoding]::ASCII.GetBytes(($fields -join [char]10))
    $signature = $rsaTest.SignData($raw, [Security.Cryptography.HashAlgorithmName]::SHA256,
                                 [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    [IO.File]::WriteAllBytes((Join-Path $root 'owner-C.manifest'), $raw)
    [IO.File]::WriteAllBytes((Join-Path $root 'owner-C.sig'), $signature)
    $receipt = [ordered]@{
        schema = 'pianino.rust-owner.transport.signatures.v1'; commit = $ProofCommit
        publisher_key_used = $false; private_key_exported = $false
        outer_packages_signed = $false; release_accepted = $false
        public = [ordered]@{ file = 'owner-public.bin'; bytes = $public.Modulus.Length; sha256 = $anchor }
        input = [ordered]@{ file = 'owner-signature-inputs.json'; bytes = $bytes.Length;
            sha256 = (Get-FileHash -LiteralPath $Inputs -Algorithm SHA256).Hash.ToLowerInvariant() }
        envelopes = @([ordered]@{
            name = 'C'
            manifest = [ordered]@{ file = 'owner-C.manifest'; bytes = $raw.Length;
                sha256 = (Get-FileHash -LiteralPath (Join-Path $root 'owner-C.manifest') -Algorithm SHA256).Hash.ToLowerInvariant() }
            signature = [ordered]@{ file = 'owner-C.sig'; bytes = $signature.Length;
                sha256 = (Get-FileHash -LiteralPath (Join-Path $root 'owner-C.sig') -Algorithm SHA256).Hash.ToLowerInvariant() }
        })
    }
    [IO.File]::WriteAllText((Join-Path $root 'owner-signatures.json'),
        ($receipt | ConvertTo-Json -Depth 14) + "`n", [Text.UTF8Encoding]::new($false))
    if ($env:GITHUB_ENV) { Add-Content -LiteralPath $env:GITHUB_ENV -Value "PN_CURRENT_ANCHOR=$anchor" -Encoding ascii }
    Write-Host 'OWNER_SIGNATURE_READY one exact Portable, internal-test transport proof only'
} finally { $rsaTest.Dispose() }
