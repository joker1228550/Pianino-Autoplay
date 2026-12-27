# Isolated, owned profile. Exercise the actual home UI and its sibling Rust
# worker. Inject only folder picker answers; never a plan, receipt or state.
function Test-PianinoCopyWindow([int]$ParentId, [int]$Round, [string]$Root) {
    $deadline = $clock.ElapsedMilliseconds + 12000
    do {
        $owned = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $ParentId" |
            Where-Object { $_.ExecutablePath -eq $Exe })
        if ($owned.Count -eq 1) { break }
        Start-Sleep -Milliseconds 80
    } while ($clock.ElapsedMilliseconds -lt $deadline)
    if ($owned.Count -ne 1) { throw 'Missing or duplicate Studio child' }
    $child = [Diagnostics.Process]::GetProcessById($owned[0].ProcessId)
    try {
        # GetProcessById does not retain a handle until requested. Keep it
        # open across WM_CLOSE so ExitCode still belongs to this process.
        $handle = $child.SafeHandle
        if ($handle.IsInvalid -or $child.MainModule.FileName -ne $Exe) { throw 'Wrong child handle' }
        $window = Get-PianinoWindow
        Wait-PianinoState Ready "Separate session $Round"
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText 'Quiet copy home' 315 1
        Wait-PianinoText 'No audition on copy launch' 43 0
        foreach ($i in 0..2) {
            if ($window.Practice(122,$i) -ne @(117,115,114)[$i]) { throw "Wrong copied key $i" }
        }
        $lease = Join-Path $Root 'session.lock'
        try {
            $stream = [IO.File]::OpenRead($lease)
            $stream.Dispose()
            throw 'Second session could acquire working copy'
        } catch [IO.IOException] {
            if (-not [IO.File]::Exists($lease)) { throw }
        }
        Click-PianinoHomeAction music
        Wait-PianinoText 'Open library in migrated window' 190 1
        Wait-PianinoText 'Copied native track' 191 1
        Wait-PianinoText 'Working favorite persisted' 195 $Round
        if ($Round -eq 0) {
            $window.ClickSync(230,170)
            $window.ClickSync(205,472)
            Wait-PianinoText 'Edit only the working copy' 195 1
        }
        $window.Tap(27)
        Wait-PianinoText 'Return from copied library' 190 0
        $window.Close()
        if (-not $child.WaitForExit(5000)) { throw 'Timeout closing copy' }
        if ($child.ExitCode -ne 0) { throw "Copy exit code $($child.ExitCode)" }
    } finally {
        if (!$child.HasExited) { $child.Kill($true); $child.WaitForExit() }
        $child.Dispose()
    }
}

function Test-PianinoOfflineSession($Info, [string]$Batch, [string]$CopyRoot) {
    # Reopen in a new process. The old installation is unavailable and no
    # revision, plan hash or working profile is supplied by the harness.
    [void]$Info.Environment.Remove('PIANINO_OLD_APP')
    [void]$Info.Environment.Remove('PIANINO_STAGING')
    $Info.Environment['PIANINO_SAVED_COPY'] = $Batch
    $child = [Diagnostics.Process]::Start($Info)
    try {
        $window = Get-PianinoWindow
        Wait-PianinoState Ready 'Offline return'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Click-PianinoHomeAction import
        Wait-PianinoText 'Open saved copies' 317 1
        $window.ClickSync(395,460)
        Wait-PianinoText 'Preview detached copy' 321 1
        Wait-PianinoText 'No running child before confirmation' 318 0
        if (@(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($child.Id)" |
            Where-Object { $_.ExecutablePath -eq $Exe }).Count) { throw 'Unexpected automatic start' }
        $lock = [IO.File]::Open((Join-Path $CopyRoot 'session.lock'),'Open','ReadWrite','None')
        try {
            $window.Tap(13)
            Wait-PianinoText 'Refuse lock acquired after preview' 320 1
        } finally { $lock.Dispose() }
        $window.ClickSync(395,460)
        Wait-PianinoText 'Recheck after release' 321 1
        $window.Tap(13)
        Wait-PianinoText 'Launch without old installation' 318 1
        Test-PianinoCopyWindow $child.Id 1 $CopyRoot
        Wait-PianinoText 'Detached session closed' 318 0
        Wait-PianinoText 'No startup failure' 320 0
        $window.SimulateFocus($true)
        $window.Tap(27)
        Wait-PianinoText 'Back to original home' 317 0
        Close-PianinoRun Ready
        Write-Host 'OFFLINE_WINDOW_PASS restart, no old App, lock between checks, favorite and keys'
    } finally {
        if (!$child.HasExited) { $child.Kill($true); $child.WaitForExit() }
        $child.Dispose()
    }
}

function Test-PianinoImportPanel {
    $sourceRoot = Join-Path $profileRoot 'App'
    $old = Join-Path $sourceRoot 'UserData'
    $playlist = [IO.Directory]::CreateDirectory((Join-Path $old 'playlist')).FullName
    $local = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Local')).FullName
    $out = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Копии')).FullName
    $id = '00000000000000000000000000000001'
    $name = "$id.autoplay"
    $song = Join-Path $playlist $name
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$song)
    $songHash = (Get-FileHash -LiteralPath $song).Hash.ToLowerInvariant()
    $entry = @{Id=$id; FileName=$name; Title='Старая'; ContentHash=$songHash}
    $library = @{Version=1; Entries=@($entry); LegacyImported=$true; Repeat='None'; Shuffle=$false}
    [IO.File]::WriteAllText((Join-Path $playlist 'library.json'),($library | ConvertTo-Json -Depth 5 -Compress))
    [IO.File]::WriteAllText((Join-Path $playlist 'workspace.json'),'{"Version":1,"Collections":[],"Queue":[]}')
    $settings = Join-Path $old 'settings.json'
    $config = '{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings","Release":"3.18.7","Values":{"StartHotkey":"F6","PauseHotkey":"F4","StopHotkey":"F3","PauseHotkeyMigrationVersion31710":"1"}}'
    [IO.File]::WriteAllText($settings,'{')
    [IO.File]::WriteAllText("$settings.bak",$config)
    $info = [Diagnostics.ProcessStartInfo]::new($Exe)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = Split-Path -Parent $Exe
    $info.Environment['LOCALAPPDATA']=$local
    $info.Environment['PIANINO_OLD_APP']=$sourceRoot
    $info.Environment['PIANINO_STAGING']=$out
    $info.Environment['PIANINO_IMPORT_BANK']=$Bank
    foreach ($arg in @('--ci',$Bank)) { $info.ArgumentList.Add($arg) }
    $child = [Diagnostics.Process]::Start($info)
    try {
        $window = Get-PianinoWindow
        Wait-PianinoState Ready 'Profile transfer'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText 'Empty book before migration' 315 1
        Save-PianinoFrame transfer-home-compact Ready 880 520
        Click-PianinoHomeAction import
        Wait-PianinoText 'Open transfer' 317 1
        $window.ClickSync(440,98)
        Wait-PianinoText 'Stock tab' 323 1
        $window.ClickSync(710,98)
        Wait-PianinoText 'Results tab' 323 2
        $window.ClickSync(150,98)
        Wait-PianinoText 'Profile tab' 323 0
        $window.ClickSync(210,184)
        $window.ClickSync(210,280)
        $window.ClickSync(730,460)
        Wait-PianinoText 'Refuse damaged settings' 320 1
        if (@(Get-ChildItem -LiteralPath $out -Force).Count) { throw 'Preview wrote data' }
        Save-PianinoFrame transfer-blocked Ready 880 520
        $window.ClickSync(165,356)
        $window.ClickSync(730,460)
        Wait-PianinoText 'Explicit backup preview' 319 1
        Save-PianinoFrame transfer-compact Ready 880 520
        $window.Tap(27)
        Wait-PianinoText 'Discard confirmation' 319 0
        $window.ClickSync(730,460)
        Wait-PianinoText 'Preview again' 319 1
        [IO.File]::WriteAllText("$settings.bak",$config+' ')
        $window.Tap(13)
        Wait-PianinoText 'Refuse changed plan' 320 1
        if (@(Get-ChildItem -LiteralPath $out -Force).Count) { throw 'Stale plan wrote data' }
        [IO.File]::WriteAllText("$settings.bak",$config)
        $window.Tap(13)
        Wait-PianinoText 'Original plan restored' 319 1
        Set-PianinoClientSize 1280 720
        Save-PianinoFrame transfer Ready 1280 720
        $window.Tap(13)
        Wait-PianinoText 'Create inactive revision' 321 1
        Wait-PianinoText 'New revision' 322 0
        $manifest = @(Get-ChildItem -LiteralPath $out -Filter 'candidate.manifest' -Recurse -File)
        if ($manifest.Count -ne 1) { throw 'Missing or duplicate revision' }
        $sealed = (Get-FileHash -LiteralPath $manifest[0].FullName).Hash
        $window.Tap(13)
        Wait-PianinoText 'Reset completed request' 321 0
        $window.Tap(13)
        Wait-PianinoText 'Same plan preview' 319 1
        $window.Tap(13)
        Wait-PianinoText 'Verify without duplicating' 322 1
        Save-PianinoFrame transfer-verified Ready 1280 720
        $copyRoot = Join-Path $out ('Studio-' + $sealed.Substring(0,16).ToLowerInvariant())
        foreach ($round in 0..1) {
            if ($round -eq 0) { $window.ClickSync(600,565) } else { $window.Tap(13) }
            Wait-PianinoText 'Separate session started' 318 1
            Test-PianinoCopyWindow $child.Id $round $copyRoot
            Wait-PianinoText 'Return from separate Studio' 318 0
            Wait-PianinoText 'Successful return' 320 0
            Wait-PianinoText 'Ready to reopen' 321 1
            $window.SimulateFocus($true)
        }
        Write-Host 'M1_COPY_SESSION_PASS launch, edit, exclusive lease, return, reopen'
        $window.Tap(27)
        Wait-PianinoText 'Return home' 317 0
        Save-PianinoFrame transfer-home Ready 1280 720
        Wait-PianinoText 'No activation' 315 1
        $before = Get-PianinoResources
        $times = @(for ($cycle=1; $cycle -le 50; $cycle++) {
            # Return focus to the home button, open again, cycle the tabs and exit.
            $watch = [Diagnostics.Stopwatch]::StartNew()
            $window.Tap(13)
            Wait-PianinoText "Transfer opened $cycle" 317 1
            $watch.Stop()
            $window.ClickSync(640,198)
            Wait-PianinoText "Stock $cycle" 323 1
            $window.ClickSync(940,198)
            Wait-PianinoText "History $cycle" 323 2
            $window.Tap(27)
            Wait-PianinoText "Transfer closed $cycle" 317 0
            [Math]::Round($watch.Elapsed.TotalMilliseconds,3)
        })
        $after = Get-PianinoResources
        $sorted = @($times | Sort-Object)
        if ($sorted.Count -ne 50 -or $after.gdi -gt ($before.gdi + 4) -or
            $after.user -gt ($before.user + 4) -or $after.handles -gt ($before.handles + 8)) {
            throw "T34 transfer regression. $($before | ConvertTo-Json -Compress) -> $($after | ConvertTo-Json -Compress)"
        }
        $evidence['transfer_cycles'] = [ordered]@{
            before=$before; after=$after; samples_ms=$times
            p95_ms=$sorted[47]; p99_ms=$sorted[49]; command_to_ready=$true
        }
        Write-Host "T34_TRANSFER_PASS 50 p95=$($sorted[47]) p99=$($sorted[49]) handles=$($before.handles)->$($after.handles) GDI=$($before.gdi)->$($after.gdi) USER=$($before.user)->$($after.user) private=$($before.private_bytes)->$($after.private_bytes)"
        Close-PianinoRun Ready
        $detached = Join-Path $profileRoot 'Detached-legacy'
        [IO.Directory]::Move($sourceRoot, $detached)
        try {
            Test-PianinoOfflineSession $info $manifest[0].Directory.Parent.FullName $copyRoot
        } finally {
            [IO.Directory]::Move($detached, $sourceRoot)
        }
        if (@(Get-ChildItem -LiteralPath $out -Filter 'attempt-*' -Recurse -Directory).Count -ne 1 -or
            (Get-FileHash -LiteralPath $manifest[0].FullName).Hash -ne $sealed -or
            (Get-FileHash -LiteralPath $song).Hash.ToLowerInvariant() -ne $songHash -or
            [IO.File]::ReadAllText($settings) -cne '{' -or [IO.File]::ReadAllText("$settings.bak") -cne $config -or
            (Test-Path -LiteralPath (Join-Path $local 'PianinoStudio/NeonPreview/shortcuts.v1'))) {
            throw 'Source, active preferences or sealed revision changed'
        }
        Write-Host "M1_IMPORT_WINDOW_PASS backup preview, stale plan, explicit stage, idempotent restart, unchanged source"
    } finally {
        if (!$child.HasExited) { $child.Kill($true); $child.WaitForExit() }
        $child.Dispose()
    }
}
