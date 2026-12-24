# An ephemeral CI authority for exact inner Portable bytes only. The outer
# Full/Update candidates remain unsigned. No publisher key is read or exported.
param(
    [Parameter(Mandatory)][string]$PreviousFull,
    [Parameter(Mandatory)][string]$Full,
    [Parameter(Mandatory)][string]$Update,
    [Parameter(Mandatory)][string]$OutputDir,
    [Parameter(Mandatory)][string]$ProofCommit,
    [string]$ApplicationPins
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($ProofCommit -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Invalid proof source commit' }
if (Test-Path -LiteralPath $OutputDir) { throw 'Signature output must be a new directory' }
$signatureRoot = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutputDir)).FullName
$inputPath = Join-Path $signatureRoot 'rust-candidate-signature-inputs.json'
$checker = Join-Path $PSScriptRoot 'rust_candidate_receipt.py'
$pinArgs = @()
if ($ApplicationPins) { $pinArgs = @('--application-pins', $ApplicationPins) }
python -B $checker --signature-inputs --previous-full $PreviousFull --full $Full --update $Update --commit $ProofCommit --output $inputPath @pinArgs
if ($LASTEXITCODE -ne 0) { throw 'Exact candidate/signature inputs rejected' }
$inputsDoc = [IO.File]::ReadAllText($inputPath) | ConvertFrom-Json
if ($inputsDoc.commit -cne $ProofCommit -or $inputsDoc.packets.Count -ne 22) {
    throw 'Signature input identities or policy-control count differ'
}
$rsaTest = [Security.Cryptography.RSA]::Create(3072)
try {
    $publicParameters = $rsaTest.ExportParameters($false)
    if ([Convert]::ToHexString($publicParameters.Exponent) -cne '010001') {
        throw 'Unexpected RSA exponent'
    }
    $publicPath = Join-Path $signatureRoot 'rust-candidate-public.bin'
    [IO.File]::WriteAllBytes($publicPath, $publicParameters.Modulus)
    $anchorDigest = (Get-FileHash -LiteralPath $publicPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $signedRows = [Collections.Generic.List[object]]::new()
    foreach ($packetRow in $inputsDoc.packets) {
        $packetName = [string]$packetRow.name
        if ($packetName -cnotmatch '\A[A-Za-z0-9-]{1,60}\z' -or $packetRow.fields.Count -ne 14) {
            throw 'Unexpected envelope name or field count'
        }
        $bodyFields = @($packetRow.fields | ForEach-Object { [string]$_ })
        if ($bodyFields[7] -ceq '@ANCHOR@') { $bodyFields[7] = $anchorDigest }
        $payloadBytes = [Text.Encoding]::ASCII.GetBytes(($bodyFields -join [char]10))
        $manifestName = "rust-candidate-$packetName.manifest"
        $signatureName = "rust-candidate-$packetName.sig"
        $manifestPath = Join-Path $signatureRoot $manifestName
        $signedPath = Join-Path $signatureRoot $signatureName
        if ((Test-Path -LiteralPath $manifestPath) -or (Test-Path -LiteralPath $signedPath)) {
            throw 'Duplicate envelope output'
        }
        [IO.File]::WriteAllBytes($manifestPath, $payloadBytes)
        $signedBytes = $rsaTest.SignData($payloadBytes, [Security.Cryptography.HashAlgorithmName]::SHA256,
                                      [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        [IO.File]::WriteAllBytes($signedPath, $signedBytes)
        $signedRows.Add([ordered]@{
            name = $packetName
            slot = [string]$packetRow.slot
            policy = [string]$packetRow.policy
            manifest = [ordered]@{ file = $manifestName; bytes = $payloadBytes.Length;
                sha256 = (Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash.ToLowerInvariant() }
            signature = [ordered]@{ file = $signatureName; bytes = $signedBytes.Length;
                sha256 = (Get-FileHash -LiteralPath $signedPath -Algorithm SHA256).Hash.ToLowerInvariant() }
        })
    }
    $receipt = [ordered]@{
        schema = 'pianino.rust-candidate.signatures.v1'
        commit = $ProofCommit
        scope = 'ephemeral-internal-PNUP4-inner-portable-only'
        outer_packages_signed = $false
        publisher_key_used = $false
        private_key_exported = $false
        publication_ready = $false
        public = [ordered]@{ file = 'rust-candidate-public.bin'; bytes = $publicParameters.Modulus.Length;
            sha256 = $anchorDigest }
        input = [ordered]@{ file = 'rust-candidate-signature-inputs.json'; bytes = (Get-Item -LiteralPath $inputPath).Length;
            sha256 = (Get-FileHash -LiteralPath $inputPath -Algorithm SHA256).Hash.ToLowerInvariant() }
        envelopes = @($signedRows.ToArray())
    }
    $receiptPath = Join-Path $signatureRoot 'rust-candidate-signatures.json'
    [IO.File]::WriteAllText($receiptPath, ($receipt | ConvertTo-Json -Depth 12) + "`n", [Text.UTF8Encoding]::new($false))
    if ($env:GITHUB_ENV) {
        Add-Content -LiteralPath $env:GITHUB_ENV -Value "PN_CURRENT_ANCHOR=$anchorDigest" -Encoding ascii
    }
    Write-Host "RUST_CANDIDATE_SIGNATURES_READY 2 positive, 20 signed policy controls; ephemeral key; native checks pending"
} finally {
    $rsaTest.Dispose()
}
