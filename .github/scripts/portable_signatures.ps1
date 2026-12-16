# Ephemeral internal test authority. No persisted private key, no certificate,
# no change to installed application channels or to the three input archives.
param([string]$Root,[string]$Previous,[string]$Middle,[string]$Candidate)
$ErrorActionPreference = 'Stop'
$dir = [IO.Directory]::CreateDirectory((Join-Path $Root 'SignedTest')).FullName
$verify = Join-Path $dir 'signed.exe'
$src = 'Release3187Upgrade/Rust/signed.rs'
rustfmt --edition 2024 --check $src
if ($LASTEXITCODE -ne 0) { throw 'Standalone verifier formatting differs' }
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
    $archives = @('previous','middle','candidate') | ForEach-Object {
        Join-Path $Root "$_/Pianino_Studio_3.18.7_Rust_Portable.zip"
    }
    foreach ($seq in 1..3) {
        $commit = @($Previous,$Middle,$Candidate)[$seq-1]
        $package = $archives[$seq-1]
        $hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
        $length = (Get-Item -LiteralPath $package).Length
        $inventory = python -B -c 'from Release3187.portable_check import inventory,Path; import sys; print(inventory(Path(sys.argv[1]), *sys.argv[2:]))' $package $hash $commit
        if ($LASTEXITCODE -ne 0 -or $inventory -cnotmatch '^[a-f0-9]{64}$') { throw 'Cannot bind inventory' }
        $lines = @('PNUP3','PianinoStudio.Rust','windows-x86_64','internal-test','portable','3.18.7',
                   'RSA3072-SHA256-PKCS1',$anchor,$seq,$commit,$length,$hash,$inventory,'')
        $body = $lines -join [char]10
        Set-InternalEnvelope $body
        Test-InternalEnvelope $package ($seq-1) $true
        Test-InternalEnvelope $package $seq $false
        Test-InternalEnvelope ($archives[($seq % 3)]) 0 $false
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
        foreach ($wrong in @($body.Replace('PNUP3','PNUP2'), $body.Replace($inventory,'UNBOUND'), $body.Replace('internal-test','official'),
               $body.Replace('windows-x86_64','windows-arm64'), $body.Replace('portable','update'),
               $body.Replace('PianinoStudio.Rust','PianinoStudio'), $body.Replace('SHA256','SHA1'),
               $body.Replace($anchor,('0'*64)), $body.Replace($hash,('0'*64)),
               $body.Replace([string]$length,[string]($length+1)))) {
            Set-InternalEnvelope $wrong
            Test-InternalEnvelope $package 0 $false
        }
        Set-InternalEnvelope $body
        Test-InternalEnvelope $package ($seq-1) $true
        # Pass the public envelopes to the separate launch step. The key
        # digest travels through the runner, outside the untrusted slots.
        [IO.File]::Copy($manifest, (Join-Path $dir "payload-$seq"))
        [IO.File]::Copy($signature, (Join-Path $dir "signature-$seq"))
        Write-Host "INTERNAL_SIGNATURE_PASS sequence=$seq digest=$hash refusals=15 ephemeral-key"
    }
    if ($env:GITHUB_ENV) {
        Add-Content -LiteralPath $env:GITHUB_ENV -Value "PN_INTERNAL_ANCHOR=$anchor" -Encoding ascii
    }
} finally {
    $rsa.Dispose()
}
