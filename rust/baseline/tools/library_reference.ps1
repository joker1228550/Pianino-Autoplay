# Optional live service measurement in the Windows reference lab only.
# Keep external availability independent of the deterministic window tests.
function Test-PianinoPublicReference {
    . "$PSScriptRoot/library_startup.ps1"
    Test-PianinoPortableStartup
    if ($env:GITHUB_ACTIONS -ne 'true') { return }
    Push-Location (Join-Path $PSScriptRoot '../..')
    try {
        $test = 'network::tests::public_reference'
        $lines = @(cargo test --release --frozen -p pianino-neon --bin pianino-neon -- --exact $test --ignored --nocapture)
        $lines | ForEach-Object { Write-Host $_ }
        if ($LASTEXITCODE -ne 0 -or !($lines -match 'test result: ok\. 1 passed')) {
            throw 'Rust public reference probe failed to execute.'
        }
        $results = @($lines -match '^M1_LIVE_')
        if (!$results.Count) { throw 'Missing service result.' }
        $evidence['public_reference']=[ordered]@{
            results=$results
            metadata=[bool]($results -match '^M1_LIVE_RESULTS ')
            decoded_front=[bool]($results -match '^M1_LIVE_FRONT ')
        }
        $test = 'network::tests::public_page_reference'
        $lines = @(cargo test --release --frozen -p pianino-neon --bin pianino-neon -- --exact $test --ignored --nocapture)
        $lines | ForEach-Object { Write-Host $_ }
        if ($LASTEXITCODE -ne 0 -or !($lines -match 'test result: ok\. 1 passed')) {
            throw 'Rust public source page probe failed to execute.'
        }
        $results = @($lines -match '^M1_PAGE_')
        if ($results.Count -ne 2) { throw 'Missing provider observations.' }
        $evidence['public_pages']=[ordered]@{results=$results;decoded=@($results -match '^M1_PAGE_FRONT ').Count}
    } finally { Pop-Location }
}
