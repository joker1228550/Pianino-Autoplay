# M1.51. Call inside check_window.ps1 after the original library tests.
# Use the registered OLE target for idle intake and the genuine legacy fallback
# while the paused reader owns the library. Only a fixture number crosses the
# process boundary; the child owns the CF_HDROP medium or legacy HDROP.
function Test-PianinoLibraryDrop([switch]$AlsoCompact) {
    $root = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Перенос папки')).FullName
    $indexDir = [IO.Directory]::CreateDirectory((Join-Path $root 'Индекс')).FullName
    $index = Join-Path $indexDir 'music.pnlib'
    $source = [IO.Directory]::CreateDirectory((Join-Path $root 'Вход')).FullName
    $mixed = [IO.Directory]::CreateDirectory((Join-Path $source 'Моя папка 🎹')).FullName
    $nested = [IO.Directory]::CreateDirectory((Join-Path $mixed 'Подпапка')).FullName
    $fault = [IO.Directory]::CreateDirectory((Join-Path $source 'Ошибка в конце')).FullName
    $slow = [IO.Directory]::CreateDirectory((Join-Path $source 'Долгая проверка')).FullName
    $truncated = [byte[]](77,84,104,100,0,0,0,6,0)

    # Reverse creation order. Only the top level of the folder is eligible.
    [IO.File]::WriteAllBytes((Join-Path $nested 'Сломан.mid'),$truncated)
    [IO.File]::WriteAllBytes((Join-Path $mixed 'Чужой.pdf'),$truncated)
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),(Join-Path $mixed '04 Копия.autoplay'))
    [IO.File]::WriteAllText((Join-Path $mixed '03 Фраза.txt'),'t [uy] p',[Text.UTF8Encoding]::new($false))
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),(Join-Path $mixed '02 Ноты.autoplay'))
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),(Join-Path $mixed '01 Этюд.MiDi'))
    [IO.File]::Copy((Join-Path $fixtureDir 'p06-dusk.mid'),(Join-Path $source 'Соло.mid'))
    [IO.File]::WriteAllBytes((Join-Path $fault '03 Обрыв.mid'),$truncated)
    foreach ($folder in @($slow,$fault)) {
        [IO.File]::Copy((Join-Path $fixtureDir 't08-dense.mid'),(Join-Path $folder '01 Новинка.mid'))
        [IO.File]::Copy((Join-Path $fixtureDir 't08-majestic.mid'),(Join-Path $folder '02 Эскиз.mid'))
    }
    [IO.File]::Copy($Midi,(Join-Path $slow '03 Соната.mid'))

    function Get-IntakeSources {
        $out = [ordered]@{}
        foreach ($file in ([IO.Directory]::GetFiles($source,'*',[IO.SearchOption]::AllDirectories) | Sort-Object)) {
            $out[[IO.Path]::GetRelativePath($source,$file)] = (Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
        }
        return $out
    }
    function Get-IntakeIndex {
        (Get-FileHash -LiteralPath $index).Hash.ToLowerInvariant()
    }
    function Confirm-IntakeIndex([string]$When) {
        $hash = Get-IntakeIndex
        if ($hash -ne $saved -or [IO.File]::GetLastWriteTimeUtc($index).Ticks -ne $stamp -or
            [IO.File]::Exists("$index.writing")) {
            throw "Intake $When changed the stored library or left an unfinished index."
        }
        $proof[$When + '_sha256'] = $hash
    }
    function Send-IntakeDrop([int]$Number,[switch]$Busy) {
        $actual = if ($Busy) {
            [PianinoDropProbe]::SendLegacy($child,$Number)
        } else {
            [PianinoDropProbe]::SendLibrary($child,$Number)
        }
        $transport = [PianinoDropProbe]::LastTransport
        $expected = if ($Busy) { 'WM_DROPFILES' } else { 'OLE-full-library' }
        if ($actual -ne 1 -or $transport -cne $expected) {
            throw "Intake fixture $Number could not be delivered through $expected."
        }
        $proof.transports.Add([ordered]@{
            fixture=$Number; busy=[bool]$Busy; transport=$transport; result=$actual
            ole_enter=[PianinoDropProbe]::LastEnter; ole_drop=[PianinoDropProbe]::LastDrop
            registered=[PianinoDropProbe]::LastRegistered; legacy_style=[PianinoDropProbe]::LastLegacyStyle
        })
    }

    $first = $evidence.notation.checks.Count
    $runs = $evidence.closed_runs.Count
    $proof = [ordered]@{
        input='Child-owned HDROP through registered OLE or verified WM_DROPFILES fallback'
        transports=[Collections.Generic.List[object]]::new()
        physical_explorer=$false
        source_sha256=(Get-IntakeSources)
        scan_barrier_after=1
        scan_total=3
    }
    $evidence['intake']=$proof
    $keyProfile = 'F2,F3,F4'
    $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute = $false
    $launch.WorkingDirectory = $info.WorkingDirectory
    $launch.Environment['LOCALAPPDATA']=$root
    $launch.Environment['PIANINO_LIBRARY_DIR']=$indexDir
    $launch.Environment['PIANINO_DROP_DIR']=$source
    $launch.Environment['PIANINO_PAUSE_SCAN']='Долгая проверка'
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }

    foreach ($stage in 'Drop','Reopen') {
        $child = [Diagnostics.Process]::Start($launch)
        try {
            $window = Get-PianinoWindow
            Wait-PianinoState Ready "Intake $stage"
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            $originalNotes = $window.Practice(70,0)
            Click-PianinoStudioNav 3
            Wait-PianinoText "Intake $stage library" 190 1
            Wait-PianinoText "Intake $stage idle" 198 0
            if ($stage -eq 'Drop') {
                Wait-PianinoText 'Intake private profile empty' 191 0
                Send-IntakeDrop 6
                Wait-PianinoText 'Intake mixed folder and external MIDI' 191 4
                Wait-PianinoText 'Intake mixed worker ended' 198 0
                Wait-PianinoText 'Intake ignored child folder and PDF' 197 0
                Wait-PianinoText 'Intake four visible rows' 192 4
                Save-PianinoFrame intake-mixed Ready 880 520
                $proof['initial_sha256']=Get-IntakeIndex

                $window.ClickSync(230,170)
                $window.ClickSync(328,472)
                Wait-PianinoText 'Intake rename started' 199 1
                $window.TypeScore('Янтарный вальс')
                $window.Letter(13,[char]13)
                Wait-PianinoText 'Intake manual title' 199 0
                $saved = Get-IntakeIndex
                $stamp = [IO.File]::GetLastWriteTimeUtc($index).Ticks
                if ($saved -eq $proof.initial_sha256) { throw 'Intake rename was not saved.' }
                $proof['renamed_sha256']=$saved
                Send-IntakeDrop 6
                Wait-PianinoText 'Intake duplicate skipped' 291 1
                Wait-PianinoText 'Intake duplicate idle' 198 0
                Wait-PianinoText 'Intake duplicate count' 191 4
                Confirm-IntakeIndex 'duplicate'

                Send-IntakeDrop 7
                Wait-PianinoText 'Intake corrupt last file rejected' 197 1
                Wait-PianinoText 'Intake Russian MIDI diagnostic' 200 1
                Wait-PianinoText 'Intake failed group idle' 198 0
                Wait-PianinoText 'Intake no partial prefix' 191 4
                Confirm-IntakeIndex 'rejected'
                Save-PianinoFrame intake-rejected Ready 880 520

                Send-IntakeDrop 8
                Wait-PianinoText 'Intake processed one actual file' 288 1
                Wait-PianinoText 'Intake three candidates' 289 3
                Wait-PianinoText 'Intake reading' 198 1
                Wait-PianinoText 'Intake no premature changes' 191 4
                Save-PianinoFrame intake-scanning Ready 880 520
                Set-PianinoClientSize 1024 640
                Save-PianinoFrame intake-wide Ready 1024 640
                Set-PianinoClientSize 880 520
                Confirm-IntakeIndex 'reading'
                # A second drop while the worker is active must not replace it.
                # This is the genuine restored WM_DROPFILES fallback, not a retry after OLE refusal.
                Send-IntakeDrop 7 -Busy
                Wait-PianinoText 'Intake retained scan after second drop' 288 1
                Wait-PianinoText 'Intake no superseding error' 197 0
                $window.Tap(27)
                Wait-PianinoText 'Intake Esc completed' 198 0
                Wait-PianinoText 'Intake cancellation feedback' 292 1
                Wait-PianinoText 'Intake progress reset' 288 0
                Wait-PianinoText 'Intake total reset' 289 0
                Wait-PianinoText 'Intake Esc kept library open' 190 1
                Wait-PianinoText 'Intake Esc kept count' 191 4
                Save-PianinoFrame intake-cancelled Ready 880 520
                Confirm-IntakeIndex 'cancelled'
                Send-IntakeDrop 6
                Wait-PianinoText 'Intake scanner reusable after Esc' 291 1
                Wait-PianinoText 'Intake scanner idle again' 198 0
                Confirm-IntakeIndex 'reused'
            } else {
                Wait-PianinoText 'Intake retained four on disk' 191 4
                foreach ($term in 'Янтарный','Ноты','Фраза','Соло','Копия','Новинка','Эскиз','Соната') {
                    $expected = [int]($term -in @('Янтарный','Ноты','Фраза','Соло'))
                    $window.ClickSync(340,94)
                    $window.TypeScore($term)
                    Wait-PianinoText "Intake reopened search $term" 192 $expected
                    $window.Tap(27)
                    Wait-PianinoText "Intake clear search $term" 192 4
                }
                Confirm-IntakeIndex 'reopened'
            }
            $window.ClickSync(90,472)
            Wait-PianinoText "Intake $stage back to studio" 190 0
            Wait-PianinoText "Intake $stage score unchanged" 70 $originalNotes
            Wait-PianinoText "Intake $stage no playback" 43 0
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
    }
    $after = Get-IntakeSources
    if ($after.Count -ne $proof.source_sha256.Count) { throw 'Intake source count changed.' }
    foreach ($name in $proof.source_sha256.Keys) {
        if ($after[$name] -ne $proof.source_sha256[$name]) { throw "Intake source changed: $name" }
    }
    $expectedTransports=@('6:OLE-full-library','6:OLE-full-library','7:OLE-full-library','8:OLE-full-library','7:WM_DROPFILES','6:OLE-full-library')
    $actualTransports=@($proof.transports | ForEach-Object { "$($_.fixture):$($_.transport)" })
    if (($actualTransports -join ',') -cne ($expectedTransports -join ',')) { throw 'Intake fixture transport sequence changed.' }
    $proof['checks']=$evidence.notation.checks.Count-$first
    $proof['clean_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_INTAKE_PASS $($proof.checks) checks, $($proof.clean_exits) clean exits"

    # Separate focused check with the exact same mixed, duplicate and corrupt
    # historical fixture IDs. Do not change the full M1 proof's two runs or
    # weaken its separate bounded paused-scan cancellation barrier.
    if ($AlsoCompact) {
        $compactIndexDir=[IO.Directory]::CreateDirectory((Join-Path $root 'Компактный индекс')).FullName
        $compactIndex=Join-Path $compactIndexDir 'music.pnlib'
        $launch.Environment['PIANINO_LIBRARY_DIR']=$compactIndexDir
        [void]$launch.Environment.Remove('PIANINO_PAUSE_SCAN')
        $compactStart=$evidence.notation.checks.Count
        $compactRuns=$evidence.closed_runs.Count
        $compact=[ordered]@{fixture_ids=@(6,7,6);transports=[Collections.Generic.List[object]]::new();physical_explorer=$false}
        $evidence['compact_historical_drop']=$compact
        $child=[Diagnostics.Process]::Start($launch)
        try {
            $window=Get-PianinoWindow
            Wait-PianinoState Ready 'Intake compact'
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            $notes=$window.Practice(70,0)
            Wait-PianinoText 'Compact historical visible' 790 1
            Wait-PianinoText 'Compact historical empty' 791 0
            Wait-PianinoText 'Compact historical idle' 793 0
            foreach ($fixture in 6,7,6) {
                $actual=[PianinoDropProbe]::SendCompact($child,$fixture)
                if ($actual -ne 1 -or [PianinoDropProbe]::LastTransport -cne 'OLE-compact-library') {
                    throw "Compact historical fixture $fixture not delivered by registered OLE."
                }
                $compact.transports.Add([ordered]@{
                    fixture=$fixture;transport=[PianinoDropProbe]::LastTransport
                    ole_enter=[PianinoDropProbe]::LastEnter;ole_drop=[PianinoDropProbe]::LastDrop
                    registered=[PianinoDropProbe]::LastRegistered;legacy_style=[PianinoDropProbe]::LastLegacyStyle
                })
                Wait-PianinoText "Compact historical fixture $fixture four distinct rows" 791 4
                Wait-PianinoText "Compact historical fixture $fixture terminal" 793 0
                if ([IO.File]::Exists("$compactIndex.writing")) { throw 'Compact historical left incomplete index.' }
                $digest=(Get-FileHash -LiteralPath $compactIndex).Hash.ToLowerInvariant()
                $time=[IO.File]::GetLastWriteTimeUtc($compactIndex).Ticks
                if ($compact.transports.Count -eq 1) {
                    $compact['initial_sha256']=$digest
                    $compact['initial_stamp']=$time
                    $compact['selection']=$window.Practice(792,0)
                } elseif ($digest -ne $compact.initial_sha256 -or $time -ne $compact.initial_stamp) {
                    throw "Compact historical rejected/duplicate fixture $fixture changed index."
                }
                Wait-PianinoText 'Compact historical selection unchanged' 792 $compact.selection
                Wait-PianinoText 'Compact historical score unchanged' 70 $notes
                Wait-PianinoText 'Compact historical no playback' 43 0
            }
            Save-PianinoFrame intake-compact-historical Ready 880 520
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
        $after=Get-IntakeSources
        if ($after.Count -ne $proof.source_sha256.Count) { throw 'Compact historical source count changed.' }
        foreach ($name in $proof.source_sha256.Keys) {
            if ($after[$name] -ne $proof.source_sha256[$name]) { throw "Compact historical changed source: $name" }
        }
        $compact['checks']=$evidence.notation.checks.Count-$compactStart
        $compact['clean_exits']=$evidence.closed_runs.Count-$compactRuns
        Write-Host "M1_COMPACT_HISTORICAL_DROP_PASS $($compact.checks) checks, $($compact.clean_exits) clean exit"
    }
}
