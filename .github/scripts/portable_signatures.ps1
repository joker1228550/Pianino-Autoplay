# Ephemeral internal test authority. No persisted private key, no certificate,
# no change to installed application channels or to the two input archives.
param([string]$Root,[string]$Previous,[string]$Candidate)
$ErrorActionPreference = 'Stop'
$dir = [IO.Directory]::CreateDirectory((Join-Path $Root 'SignedTest')).FullName
$verify = Join-Path $dir 'signed.exe'
$src = 'Release3187Upgrade/Rust/signed.rs'
rustfmt --edition 2024 $src
if ($LASTEXITCODE -ne 0) { throw 'Could not format standalone verifier' }
Write-Host 'PN_RUSTFMT_PATCH_BEGIN'
git diff -- $src
Write-Host 'PN_RUSTFMT_PATCH_END'
rustc --edition=2024 -Dwarnings $src -o $verify
if ($LASTEXITCODE -ne 0) { throw 'Cannot compile Windows signature verifier' }
$public = Join-Path $dir 'public.bin'
$manifest = Join-Path $dir 'payload'
$signature = Join-Path $dir 'signature'
function Test-InternalEnvelope([string]$Zip,[int]$Floor,[bool]$Accept) {
    $result = & $verify $anchor $public $manifest $signature $Zip $Floor
    if ($Accept) {
        if ($LASTEXITCODE -ne 0 -or $result -cne "VERIFIED $seq $commit $hash") {
            throw "Expected signed internal build $seq. Got $result, $LASTEXITCODE"
        }
    } elseif ($LASTEXITCODE -ne 3 -or $null -ne $result) {
        throw "Unexpected result for invalid or stale signed data. $result, $LASTEXITCODE"
    }
}
function Set-InternalEnvelope([string]$Body) {
    $bytes = [Text.Encoding]::ASCII.GetBytes($Body)
    [IO.File]::WriteAllBytes($manifest, $bytes)
    $signed = $rsa.SignData($bytes,[Security.Cryptography.HashAlgorithmName]::SHA256,
                             [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    [IO.File]::WriteAllBytes($signature, $signed)
}
$rsa = [Security.Cryptography.RSA]::Create(3072)
try {
    $parameters = $rsa.ExportParameters($false)
    if ([Convert]::ToHexString($parameters.Exponent) -cne '010001') { throw 'Unexpected exponent' }
    [IO.File]::WriteAllBytes($public, $parameters.Modulus)
    $anchor = (Get-FileHash -LiteralPath $public -Algorithm SHA256).Hash.ToLowerInvariant()
    $archives = @('previous','candidate') | ForEach-Object {
        Join-Path $Root "$_/Pianino_Studio_3.18.7_Rust_Portable.zip"
    }
    foreach ($seq in 1..2) {
        $commit = @($Previous,$Candidate)[$seq-1]
        $package = $archives[$seq-1]
        $hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
        $length = (Get-Item -LiteralPath $package).Length
        $lines = @('PNUP2','PianinoStudio.Rust','windows-x86_64','internal-test','portable','3.18.7',
                   'RSA3072-SHA256-PKCS1',$anchor,$seq,$commit,$length,$hash,'')
        $body = $lines -join [char]10
        Set-InternalEnvelope $body
        Test-InternalEnvelope $package ($seq-1) $true
        Test-InternalEnvelope $package $seq $false
        Test-InternalEnvelope ($archives[2-$seq]) 0 $false
        [IO.File]::AppendAllText($manifest,' ')
        Test-InternalEnvelope $package 0 $false
        Set-InternalEnvelope $body
        $bad = [IO.File]::ReadAllBytes($signature)
        $bad[3] = $bad[3] -bxor 1
        [IO.File]::WriteAllBytes($signature,$bad)
        Test-InternalEnvelope $package 0 $false
        Set-InternalEnvelope $body
        $other = $parameters.Modulus.Clone()
        $other[5] = $other[5] -bxor 1
        [IO.File]::WriteAllBytes($public,$other)
        Test-InternalEnvelope $package 0 $false
        [IO.File]::WriteAllBytes($public,$parameters.Modulus)
        foreach ($wrong in @($body.Replace('PNUP2','PNUP1'), $body.Replace('internal-test','official'),
               $body.Replace('windows-x86_64','windows-arm64'), $body.Replace('portable','update'),
               $body.Replace('PianinoStudio.Rust','PianinoStudio'), $body.Replace('SHA256','SHA1'),
               $body.Replace($anchor,('0'*64)), $body.Replace($hash,('0'*64)),
               $body.Replace([string]$length,[string]($length+1)))) {
            Set-InternalEnvelope $wrong
            Test-InternalEnvelope $package 0 $false
        }
        Set-InternalEnvelope $body
        Test-InternalEnvelope $package ($seq-1) $true
        Write-Host "INTERNAL_SIGNATURE_PASS sequence=$seq digest=$hash refusals=14 ephemeral-key"
    }
} finally {
    $rsa.Dispose()
}
