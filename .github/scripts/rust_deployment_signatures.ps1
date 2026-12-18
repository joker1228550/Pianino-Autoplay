# Internal PNUP4 authority for three exact existing Portable builds. It never
# reads an owner key, exports a private key, or signs the outer Full/Update ZIP.
param(
    [Parameter(Mandatory)][string]$Inputs,
    [Parameter(Mandatory)][string]$OutputDir,
    [Parameter(Mandatory)][string]$ProofCommit
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($ProofCommit -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Invalid source commit' }
$inputBytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Inputs))
if ($inputBytes.Length -gt 32768) { throw 'Oversized signature inputs' }
$document = [Text.Encoding]::UTF8.GetString($inputBytes) | ConvertFrom-Json
if ($document.schema -cne 'pianino.rust-deployment.signature-inputs.v1' -or
    $document.commit -cne $ProofCommit -or $document.packets.Count -ne 6) {
    throw 'Signature inputs are not the bounded deployment fixture'
}
if (Test-Path -LiteralPath $OutputDir) { throw 'Signature output must be a new directory' }
$root = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutputDir)).FullName
[IO.File]::WriteAllBytes((Join-Path $root 'deployment-signature-inputs.json'), $inputBytes)
$rsaTest = [Security.Cryptography.RSA]::Create(3072)
try {
    $public = $rsaTest.ExportParameters($false)
    if ([Convert]::ToHexString($public.Exponent) -cne '010001') { throw 'Unexpected RSA exponent' }
    [IO.File]::WriteAllBytes((Join-Path $root 'deployment-public.bin'), $public.Modulus)
    $anchor = (Get-FileHash -LiteralPath (Join-Path $root 'deployment-public.bin') -Algorithm SHA256).Hash.ToLowerInvariant()
    $rows = [Collections.Generic.List[object]]::new()
    foreach ($packet in $document.packets) {
        $name = [string]$packet.name
        if ($name -cnotmatch '\A(?:[ABC]|[BC]-resequence|C-regressive)\z' -or $packet.fields.Count -ne 14 -or
            $packet.fields[0] -cne 'PNUP4' -or $packet.fields[3] -cne 'internal-test' -or
            $packet.fields[7] -cne '@ANCHOR@') { throw 'Unexpected signing scope' }
        $fields = @($packet.fields | ForEach-Object { [string]$_ })
        $fields[7] = $anchor
        $payload = [Text.Encoding]::ASCII.GetBytes(($fields -join [char]10))
        $signature = $rsaTest.SignData($payload, [Security.Cryptography.HashAlgorithmName]::SHA256,
                                     [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        $manifestName = "deployment-$name.manifest"
        $signatureName = "deployment-$name.sig"
        if ((Test-Path -LiteralPath (Join-Path $root $manifestName)) -or
            (Test-Path -LiteralPath (Join-Path $root $signatureName))) { throw 'Duplicate envelope' }
        [IO.File]::WriteAllBytes((Join-Path $root $manifestName), $payload)
        [IO.File]::WriteAllBytes((Join-Path $root $signatureName), $signature)
        $rows.Add([ordered]@{
            name = $name; slot = [string]$packet.slot
            manifest = [ordered]@{ file = $manifestName; bytes = $payload.Length;
                sha256 = (Get-FileHash -LiteralPath (Join-Path $root $manifestName) -Algorithm SHA256).Hash.ToLowerInvariant() }
            signature = [ordered]@{ file = $signatureName; bytes = $signature.Length;
                sha256 = (Get-FileHash -LiteralPath (Join-Path $root $signatureName) -Algorithm SHA256).Hash.ToLowerInvariant() }
        })
    }
    $receipt = [ordered]@{
        schema = 'pianino.rust-deployment.signatures.v1'; commit = $ProofCommit
        publisher_key_used = $false; private_key_exported = $false
        outer_packages_signed = $false; release_accepted = $false
        public = [ordered]@{ file = 'deployment-public.bin'; bytes = $public.Modulus.Length; sha256 = $anchor }
        input = [ordered]@{ file = 'deployment-signature-inputs.json'; bytes = $inputBytes.Length;
            sha256 = (Get-FileHash -LiteralPath $Inputs -Algorithm SHA256).Hash.ToLowerInvariant() }
        envelopes = @($rows.ToArray())
    }
    [IO.File]::WriteAllText((Join-Path $root 'deployment-signatures.json'),
        ($receipt | ConvertTo-Json -Depth 14) + "`n", [Text.UTF8Encoding]::new($false))
    if ($env:GITHUB_ENV) {
        Add-Content -LiteralPath $env:GITHUB_ENV -Value "PN_CURRENT_ANCHOR=$anchor" -Encoding ascii
    }
    Write-Host 'DEPLOYMENT_SIGNATURES_READY three releases, three policy controls, ephemeral authority'
} finally {
    $rsaTest.Dispose()
}
