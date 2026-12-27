# Launch the actual release EXE from a clean two-file portable directory.
# No physical keyboard, network or audio playback. The ordinary launch is
# also exercised without --ci or any arguments.
function Test-PianinoPortableStartup {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Первый запуск 🎹')).FullName
    $portable=[IO.Directory]::CreateDirectory((Join-Path $root 'Программа')).FullName
    $working=[IO.Directory]::CreateDirectory((Join-Path $root 'Другая папка')).FullName
    $clean=[IO.Directory]::CreateDirectory((Join-Path $root 'Профиль')).FullName
    $exePath=Join-Path $portable 'Pianino Studio.exe'
    $bankPath=Join-Path $portable 'bank.bin'
    $externalEtude=Join-Path $portable 'neon-etude.mid'
    [IO.File]::Copy($Exe,$exePath)
    [IO.File]::Copy($Bank,$bankPath)
    $bankHash=(Get-FileHash -LiteralPath $bankPath).Hash
    $before=$evidence.notation.checks.Count
    $runs=$evidence.closed_runs.Count
    $proof=[ordered]@{physical_input=$false;external_midi=$false;bank_sha256=$bankHash;exe_sha256=(Get-FileHash -LiteralPath $exePath).Hash.ToLowerInvariant();ordinary_launch=$false;rejected=[Collections.Generic.List[object]]::new();rejection_modes=[Collections.Generic.List[object]]::new()}
    $evidence['portable_startup']=$proof
    $keyProfile='F2,F3,F4'
    $launch=[Diagnostics.ProcessStartInfo]::new($exePath)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=$working
    $launch.Environment['LOCALAPPDATA']=$clean
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Библиотека')).FullName
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_LIBRARY_INPUT']=(Join-Path $fixtureDir 't10-chords.mid')
    if ($proof.exe_sha256 -ne $evidence.exe_sha256) { throw 'Portable copied a different executable' }
    # Without --ci, the ready window has a normal title. No playback is sent.
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $deadline=$clock.ElapsedMilliseconds+8000
        do {
            $child.Refresh()
            if ($child.HasExited) { throw "Ordinary portable start exited $($child.ExitCode)" }
            if ($child.MainWindowTitle.StartsWith('Pianino Studio ·')) { break }
            Start-Sleep -Milliseconds 20
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        if (!$child.MainWindowTitle.StartsWith('Pianino Studio ·')) { throw 'No ordinary studio window' }
        if (!$child.CloseMainWindow() -or !$child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Ordinary close failed' }
        $proof.ordinary_launch=$true
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    # Keep the same bank and no external demo, including a conflicting file
    # in the current working directory. The implicit score is embedded.
    $foreignEtude=Join-Path $working 'neon-etude.mid'
    [IO.File]::WriteAllBytes($foreignEtude,[byte[]](1,2,3))
    $foreignHash=(Get-FileHash -LiteralPath $foreignEtude).Hash
    foreach ($stage in 'Default','New','BankOnly','Explicit','Demo') {
        $launch.ArgumentList.Clear()
        $launch.ArgumentList.Add('--ci')
        if ($stage -eq 'New') { $launch.ArgumentList.Add('--new') }
        if ($stage -eq 'Demo') { $launch.ArgumentList.Add('--demo') }
        if ($stage -eq 'BankOnly') { $launch.ArgumentList.Add($bankPath) }
        if ($stage -eq 'Explicit') { $launch.ArgumentList.Add((Join-Path $fixtureDir 't10-chords.mid')) }
        $child=[Diagnostics.Process]::Start($launch)
        try {
            $window=Get-PianinoWindow
            Wait-PianinoState Ready "Portable $stage"
            Set-PianinoClientSize 880 520
            $expectedNotes=switch ($stage) { 'Explicit' { 6 }; 'Demo' { 83 }; default { 0 } }
            Wait-PianinoText "Portable $stage notes" 70 $expectedNotes
            Wait-PianinoText "Portable $stage silent" 43 0
            Wait-PianinoText "Portable $stage home" 315 ([int]($expectedNotes -eq 0))
            if ($stage -eq 'New') {
                Wait-PianinoText 'Portable independent draft' 175 1
                Wait-PianinoText 'Portable blank draft' 162 0
                Save-PianinoFrame portable-new Ready 880 520
                $window.Tap(27)
                Wait-PianinoText 'Portable cancelled blank draft' 30 0
                Wait-PianinoText 'Portable cancelled draft notes' 70 0
            } elseif ($stage -eq 'Default') {
                Save-PianinoFrame portable-default Ready 880 520
                Set-PianinoClientSize 1280 720
                Save-PianinoFrame portable-home-wide Ready 1280 720
                Set-PianinoClientSize 880 520
                $window.Tap(0x71)
                $window.Tap(0x72)
                $window.Tap(0x73)
                Wait-PianinoState Ready 'Portable transport ignored without a document'
                Wait-PianinoText 'Portable empty duration' 316 0
                Wait-PianinoText 'Portable empty position' 0 0
                Click-PianinoHomeAction new
                Wait-PianinoText 'Portable new from home' 175 1
                $window.Tap(27)
                Wait-PianinoText 'Portable home after cancel' 315 1
                Click-PianinoHomeAction music
                Wait-PianinoText 'Portable library from home' 190 1
                $window.ClickSync(84,94)
                Wait-PianinoText 'Portable library imported' 191 1
                Wait-PianinoText 'Portable library idle' 198 0
                $window.ClickSync(90,472)
                Wait-PianinoText 'Portable back from library' 315 1
                Wait-PianinoText 'Portable closed library' 190 0
                Click-PianinoHomeAction music
                Wait-PianinoText 'Portable reopened library' 190 1
                $window.ClickSync(742,472)
                Wait-PianinoText 'Portable real document' 315 0
                Wait-PianinoText 'Portable opened six notes' 70 6
                Wait-PianinoText 'Portable opened silent' 0 0
                Save-PianinoFrame portable-home-opened Ready 880 520
            }
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
    }
    # Explicit file errors stay visible in an empty, responsive Studio. Invalid
    # bank/configuration arguments still fail before an owned window exists.
    foreach ($stage in 'MissingScore','WrongBank','MissingBank','NewWithScore') {
        $launch.ArgumentList.Clear()
        $launch.ArgumentList.Add('--ci')
        switch ($stage) {
            'MissingScore' { $launch.ArgumentList.Add((Join-Path $root 'Не существует.mid')) }
            'WrongBank' {
                $wrong=Join-Path $root 'wrong.bin'
                [IO.File]::WriteAllBytes($wrong,[byte[]](1,2,3))
                $launch.ArgumentList.Add($wrong)
            }
            'MissingBank' { $launch.ArgumentList.Add((Join-Path $root 'missing.bin')) }
            'NewWithScore' {
                $launch.ArgumentList.Add('--new')
                $launch.ArgumentList.Add((Join-Path $fixtureDir 't10-chords.mid'))
            }
        }
        $child=[Diagnostics.Process]::Start($launch)
        try {
            if($stage -eq 'MissingScore'){
                $window=Get-PianinoWindow -AllowStartupFailure
                Wait-PianinoLoadingState 'startup-missing' 3 3 0 0 1 0 -1 1 0
                Set-PianinoClientSize 880 520
                Save-PianinoLoadingFrame 'loading-startup-failed'
                Close-PianinoRun Ready
                $evidence.document_loading.clean_exits.Add([ordered]@{stage='startup-missing';exit_code=$child.ExitCode})
                $proof.rejection_modes.Add([ordered]@{stage=$stage;mode='visible-empty-failure';exit_code=$child.ExitCode})
            }else{
                if (!$child.WaitForExit(5000) -or $child.ExitCode -ne 1) { throw "Portable $stage unexpectedly accepted" }
                $proof.rejection_modes.Add([ordered]@{stage=$stage;mode='pre-window-exit';exit_code=$child.ExitCode})
            }
            $proof.rejected.Add($stage)
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
    }
    if ([IO.File]::Exists($externalEtude) -or [IO.Directory]::GetFiles($portable).Count -ne 2 -or
        (Get-FileHash -LiteralPath $bankPath).Hash -ne $bankHash -or
        (Get-FileHash -LiteralPath $exePath).Hash.ToLowerInvariant() -ne $proof.exe_sha256 -or
        (Get-FileHash -LiteralPath $foreignEtude).Hash -ne $foreignHash) {
        throw 'Portable startup wrote its program directory or changed the bank'
    }
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_ci_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_PORTABLE_PASS ordinary startup, $($proof.clean_ci_exits) CI starts, $($proof.rejected.Count) rejected inputs"
}
