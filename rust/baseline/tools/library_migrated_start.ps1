# Combined with the pinned .NET migration scenario. Launch the exact
# executable against a separate, verified mutable copy, never the snapshot.
function Test-PianinoMigratedStartup {
    $disk=Get-Content -LiteralPath (Join-Path (Split-Path -Parent $OutputDir) 'profile-disk.json') -Raw | ConvertFrom-Json
    $receipt=[string]$disk.first_start_sha256
    $reference=Join-Path $FirstStart 'Reference'
    $working=Join-Path $FirstStart 'Working'
    $profile=Join-Path $working 'PianinoStudio/NeonPreview'
    $music=Join-Path $profile 'Music'
    $profileExe=Join-Path (Split-Path -Parent $Exe) 'pianino-profile.exe'
    function Confirm-Initial([string]$Path,[bool]$Expected) {
        & $profileExe --check-first-start $Path $receipt | Out-Host
        if (($LASTEXITCODE -eq 0) -ne $Expected) { throw 'Unexpected first-start integrity result' }
        if (!$Expected -and $LASTEXITCODE -ne 3) { throw 'Unexpected first-start failure code' }
    }
    function Get-StartStamp([string]$Path,[bool]$ExcludeRuntimeJournal=$false) {
        $lines=foreach ($file in (Get-ChildItem -LiteralPath $Path -File -Recurse | Sort-Object FullName)) {
            $relative=[IO.Path]::GetRelativePath($Path,$file.FullName)
            if ($ExcludeRuntimeJournal -and $relative -cmatch '^PianinoStudio[\\/]NeonPreview[\\/]Diagnostics[\\/]runtime[\\/]session-[0-9a-f]{32}-[0-9a-f]{8}-[0-9a-f]{2}\.pndiag$') { continue }
            "$relative|$((Get-FileHash -LiteralPath $file.FullName).Hash)|$($file.LastWriteTimeUtc.Ticks)"
        }
        $lines -join "`n"
    }
    Confirm-Initial $reference $true
    Confirm-Initial $working $true
    $referenceStamp=Get-StartStamp $reference
    $originalStamp=Get-StartStamp $working
    $proof=[ordered]@{
        receipt_sha256=$receipt
        native_sha256=$disk.first_start_native_sha256
        ordinary_launch=$false
        initial_session_absent=$true
        original_snapshot_unchanged=$false
        working_copy_changed=$false
        restored_only_on_request=$false
    }
    $evidence['migrated_startup']=$proof
    if ([IO.File]::Exists((Join-Path $music 'studio.pns'))) { throw 'Old session carried into first start' }
    $before=$evidence.notation.checks.Count
    $runs=$evidence.closed_runs.Count
    $keyProfile='Migrated F2,F3,F4'
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach ($key in @($launch.Environment.Keys)) {
        if ($key.StartsWith('PIANINO_') -and $key -notin @('PIANINO_CLIENT_FRAME','PIANINO_DIRECT_CLIENT_FRAME')) {
            [void]$launch.Environment.Remove($key)
        }
    }
    $launch.Environment['LOCALAPPDATA']=$working
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    # Ordinary home launch through the real LOCALAPPDATA resolver. No
    # document, demo, playback, fixture inputs or legacy tasks.
    $launch.ArgumentList.Add($Bank)
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $deadline=$clock.ElapsedMilliseconds+8000
        do {
            $child.Refresh()
            if ($child.HasExited) { throw "Migrated ordinary start exited $($child.ExitCode)" }
            if ($child.MainWindowTitle.StartsWith('Pianino Studio ·')) { break }
            Start-Sleep -Milliseconds 20
        } while ($clock.ElapsedMilliseconds -lt $deadline)
        if (!$child.MainWindowTitle.StartsWith('Pianino Studio ·')) { throw 'No migrated ordinary window' }
        if (!$child.CloseMainWindow() -or !$child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw 'Migrated ordinary close failed' }
        $proof.ordinary_launch=$true
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    # Only the new typed local journal is allowed to change ordinary startup.
    if ((Get-StartStamp $working $true) -cne $originalStamp) { throw 'Ordinary empty startup changed prepared data' }
    $runtimeDir=Join-Path $profile 'Diagnostics/runtime'
    $ordinaryLogs=@(Get-ChildItem -LiteralPath $runtimeDir -File)
    if ($ordinaryLogs.Count -ne 1 -or $ordinaryLogs[0].Name -cnotmatch '^session-[0-9a-f]{32}-[0-9a-f]{8}-[0-9a-f]{2}\.pndiag$') { throw 'Ordinary startup did not retain exactly one typed journal' }
    Confirm-Initial $working $false
    # CI output is clocked, but all reads/writes use the same working
    # profile paths as the ordinary launch. Never use --extended-keys.
    $launch.Environment['PIANINO_LIBRARY_DIR']=$music
    $launch.Environment['PIANINO_RECOVERY_DIR']=Join-Path $profile 'Versions'
    $launch.Environment['PIANINO_DIAGNOSTICS_DIR']=$runtimeDir
    $launch.ArgumentList.Clear()
    foreach ($arg in @('--ci',$Bank)) { $launch.ArgumentList.Add($arg) }
    $favorites=[int]$disk.initial_favorites
    $editedFavorites=$favorites + $(if ($disk.first_favorite) {-1} else {1})
    $firstId=[int]$disk.first_native_id
    $firstNotes=[int]$disk.first_notes
    if ($firstNotes -le 0 -or $firstId -le 0) { throw 'Invalid fixture identity' }
    foreach ($stage in 'Edit','Reopen') {
        $child=[Diagnostics.Process]::Start($launch)
        try {
            $window=Get-PianinoWindow
            Wait-PianinoState Ready "Migrated $stage empty studio"
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            Wait-PianinoText 'Migrated home' 315 1
            Wait-PianinoText 'Migrated no notes' 70 0
            Wait-PianinoText 'Migrated no position' 0 0
            Wait-PianinoText 'Migrated no audition' 43 0
            Wait-PianinoText 'Migrated no linked track' 286 0
            $window.Tap(0x71)
            Wait-PianinoState Ready 'Migrated F2 ignored on empty home'
            Click-PianinoHomeAction music
            Wait-PianinoText 'Migrated actual library opened' 190 1
            Wait-PianinoText 'Migrated library count' 191 2
            Wait-PianinoText 'Migrated favorites persisted' 195 $(if ($stage -eq 'Edit') {$favorites} else {$editedFavorites})
            $window.ClickSync(230,170)
            Wait-PianinoText 'Migrated first native ID' 263 $firstId
            if ($stage -eq 'Edit') {
                $window.ClickSync(205,472)
                Wait-PianinoText 'Migrated change only working favorite' 195 $editedFavorites
                Save-PianinoFrame migrated-library Ready 880 520
            }
            $window.ClickSync(735,32)
            Wait-PianinoText 'Migrated queue open' 210 1
            Wait-PianinoText 'Migrated queue empty' 211 0
            Wait-PianinoText 'Migrated queue no current' 212 0
            Wait-PianinoText 'Migrated queue ready' 215 0
            Wait-PianinoText 'Migrated queue no cue' 223 0
            Wait-PianinoText 'Migrated repeat preference' 216 $(if ($stage -eq 'Edit') {1} else {2})
            Wait-PianinoText 'Migrated shuffle preference' 217 $(if ($stage -eq 'Edit') {1} else {0})
            Wait-PianinoText 'Migrated queue healthy' 219 0
            if ($stage -eq 'Edit') {
                $window.ClickSync(100,94)
                Wait-PianinoText 'Migrated new repeat' 216 2
                $window.ClickSync(260,94)
                Wait-PianinoText 'Migrated new shuffle' 217 0
                Save-PianinoFrame migrated-empty-queue Ready 880 520
            }
            $window.Tap(27)
            Wait-PianinoText 'Migrated back to library' 210 0
            Wait-PianinoText 'Migrated library retained' 190 1
            if ($stage -eq 'Edit') {
                $window.ClickSync(230,170)
                Wait-PianinoText 'Migrated open selected ID' 263 $firstId
                $window.ClickSync(755,472)
            } else {
                $window.ClickSync(319,32)
                Wait-PianinoText 'Migrated explicit session dialog' 281 1
                Wait-PianinoText 'Migrated new session only' 282 $firstId
                Wait-PianinoText 'Migrated session zero cue' 283 0
                Save-PianinoFrame migrated-session-choice Ready 880 520
                $window.ClickSync(699,194)
            }
            Wait-PianinoText 'Migrated library closed' 190 0
            Wait-PianinoText 'Migrated document opened' 315 0
            Wait-PianinoText 'Migrated native link retained' 286 $firstId
            Wait-PianinoText 'Migrated exact score notes' 70 $firstNotes
            Wait-PianinoText 'Migrated explicit opening silent' 43 0
            Wait-PianinoText 'Migrated explicit opening position' 0 0
            Start-Sleep -Milliseconds 100
            Wait-PianinoState Ready 'Migrated no automatic playback'
            Wait-PianinoText 'Migrated position stays zero' 0 0
            if ($stage -eq 'Reopen') {
                $proof.restored_only_on_request=$true
                Save-PianinoFrame migrated-session-opened Ready 880 520
            }
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
        if (![IO.File]::Exists((Join-Path $music 'studio.pns'))) { throw 'New session not persisted in working copy' }
        if ((Get-StartStamp $reference) -cne $referenceStamp) { throw 'Working edits changed reference copy' }
    }
    Confirm-Initial $reference $true
    Confirm-Initial $working $false
    if ((Get-StartStamp $working $true) -ceq $originalStamp) { throw 'Working edits were not persisted' }
    [void]$launch.Environment.Remove('PIANINO_DIAGNOSTICS_DIR')
    # All initial files except mutable index/queue must retain exact bytes.
    $original=Join-Path $reference 'PianinoStudio/NeonPreview'
    foreach ($file in (Get-ChildItem -LiteralPath $original -File -Recurse)) {
        $relative=[IO.Path]::GetRelativePath($original,$file.FullName)
        if ($relative -in @('Music\music.pnlib','Music\queue.pnq')) { continue }
        $copy=Join-Path $profile $relative
        if (![IO.File]::Exists($copy) -or (Get-FileHash -LiteralPath $copy).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
            throw "Working edit changed immutable input bytes: $relative"
        }
    }
    $proof.original_snapshot_unchanged=$true
    $proof.working_copy_changed=$true
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_ci_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_MIGRATED_START_PASS ordinary launch, $($proof.checks) checks, $($proof.clean_ci_exits) clean exits, isolated edits and explicit session"
    # Apply recovery only in its own third copy. The regular first-start
    # control above still has no imported session or prior history.
    $recovered=Join-Path $FirstStart 'Recovered'
    $restoredProfile=Join-Path $recovered 'PianinoStudio/NeonPreview'
    $restoredMusic=Join-Path $restoredProfile 'Music'
    $restoredVersions=Join-Path $restoredProfile 'Versions'
    $manuals=@(Get-ChildItem -LiteralPath $restoredVersions -Filter '*.pnversion' -File)
    if ($manuals.Count -ne 2 -or !$disk.recovery_applied) { throw 'No verified recovery copy' }
    $manualHashes=@{}
    foreach ($manual in $manuals) {
        $manualHashes[$manual.FullName]=(Get-FileHash -LiteralPath $manual.FullName).Hash
    }
    $referenceStamp=Get-StartStamp $reference
    $recoveryChecks=$evidence.notation.checks.Count
    $recoveryRuns=$evidence.closed_runs.Count
    $evidence['applied_recovery']=[ordered]@{explicit=$false;manual_versions=2;frame=[int]$disk.proposed_frame}
    $launch.Environment['LOCALAPPDATA']=$recovered
    $launch.Environment['PIANINO_LIBRARY_DIR']=$restoredMusic
    $launch.Environment['PIANINO_RECOVERY_DIR']=$restoredVersions
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Applied recovery empty startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText 'Applied recovery home' 315 1
        Wait-PianinoText 'Applied recovery not opened' 286 0
        Wait-PianinoText 'Applied recovery no automatic cue' 0 0
        Wait-PianinoText 'Applied recovery no automatic audio' 43 0
        Click-PianinoHomeAction versions
        Wait-PianinoText 'Applied recovery real history panel' 180 1
        Wait-PianinoText 'Applied recovery both manual versions' 181 2
        Save-PianinoFrame applied-recovery-versions Ready 880 520
        $window.Tap(27)
        Wait-PianinoText 'Applied recovery history closed' 180 0
        Click-PianinoHomeAction music
        Wait-PianinoText 'Applied recovery real library' 190 1
        $window.ClickSync(319,32)
        Wait-PianinoText 'Applied recovery explicit choice' 281 1
        Wait-PianinoText 'Applied recovery mapped ID' 282 $firstId
        Wait-PianinoText 'Applied recovery mapped frame' 283 ([int]$disk.proposed_frame)
        Wait-PianinoText 'Applied recovery no imported draft pin' 284 0
        Wait-PianinoText 'Applied recovery choice valid' 285 0
        Save-PianinoFrame applied-recovery-choice Ready 880 520
        $window.ClickSync(699,194)
        Wait-PianinoText 'Applied recovery library closed' 190 0
        Wait-PianinoText 'Applied recovery document opened' 315 0
        Wait-PianinoText 'Applied recovery native link' 286 $firstId
        Wait-PianinoText 'Applied recovery exact note count' 70 $firstNotes
        Wait-PianinoText 'Applied recovery exact cue' 0 ([int]$disk.proposed_frame)
        Wait-PianinoText 'Applied recovery silent' 43 0
        Start-Sleep -Milliseconds 100
        Wait-PianinoState Ready 'Applied recovery never started playback'
        Wait-PianinoText 'Applied recovery cue remains stable' 0 ([int]$disk.proposed_frame)
        Save-PianinoFrame applied-recovery-opened Ready 880 520
        Close-PianinoRun Ready
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    foreach ($file in $manualHashes.Keys) {
        if ((Get-FileHash -LiteralPath $file).Hash -ne $manualHashes[$file]) {
            throw 'Opening the recovered session changed a protected manual version'
        }
    }
    if ((Get-StartStamp $reference) -cne $referenceStamp) { throw 'Recovery touched the independent reference' }
    $evidence.applied_recovery.explicit=$true
    $evidence.applied_recovery['checks']=$evidence.notation.checks.Count-$recoveryChecks
    $evidence.applied_recovery['clean_ci_exits']=$evidence.closed_runs.Count-$recoveryRuns
    Write-Host "M1_RECOVERY_APPLY_WINDOW_PASS $($evidence.applied_recovery.checks) checks; manual history and explicit silent cue"
    # Read the actual migrated draft as a native project, not a mock editor.
    $drafts=Join-Path $FirstStart 'Drafts'
    $draftLocal=Join-Path $FirstStart 'DraftUI'
    [void][IO.Directory]::CreateDirectory($draftLocal)
    $launch.Environment['LOCALAPPDATA']=$draftLocal
    $launch.Environment['PIANINO_LIBRARY_DIR']=Join-Path $draftLocal 'Music'
    $launch.Environment['PIANINO_RECOVERY_DIR']=Join-Path $draftLocal 'Versions'
    $draftChecks=$evidence.notation.checks.Count
    $draftRuns=$evidence.closed_runs.Count
    $evidence['migrated_draft']=[ordered]@{raw_bytes=[int]$disk.draft_raw_bytes;exact_sources=$false}
    foreach ($name in 'primary.pianino','primary-midi.pianino','backup.pianino') {
        $inputPath=Join-Path $drafts $name
        $expectedHash=[string]$disk.draft_ui_sha256.PSObject.Properties[$name].Value
        if ((Get-FileHash -LiteralPath $inputPath).Hash -ne $expectedHash) { throw 'Draft input differs from verified native copy' }
        $launch.ArgumentList.Clear()
        foreach ($arg in @('--ci',$Bank,$inputPath)) { $launch.ArgumentList.Add($arg) }
        $child=[Diagnostics.Process]::Start($launch)
        try {
            $window=Get-PianinoWindow
            Wait-PianinoState Ready "Migrated draft $name silent"
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            $notes=$window.Practice(70,0)
            if ($notes -le 0) { throw 'Migrated draft lost its last valid score' }
            Wait-PianinoText "Migrated draft $name no automatic position" 0 0
            Wait-PianinoText "Migrated draft $name no audition" 43 0
            if ($name -eq 'primary.pianino') {
                Wait-PianinoText 'Migrated raw editor reopened' 160 1
                Wait-PianinoText 'Migrated raw UTF-8 length' 162 ([int]$disk.draft_raw_bytes)
                Wait-PianinoText 'Migrated raw cursor defaults to start' 163 0
                Wait-PianinoText 'Migrated raw invalid chord' 164 ([int]$disk.draft_raw_bytes-3)
                Save-PianinoFrame migrated-draft-raw Ready 880 520
                $window.ClickSync(747,471)
                Wait-PianinoText 'Migrated invalid apply keeps raw editor' 160 1
                Wait-PianinoText 'Migrated invalid apply keeps last valid notes' 70 $notes
                Wait-PianinoText 'Migrated invalid apply remains silent' 43 0
            } else {
                Wait-PianinoText "Migrated draft $name has no raw editor" 160 0
                Save-PianinoFrame ("migrated-draft-"+[IO.Path]::GetFileNameWithoutExtension($name)) Ready 880 520
            }
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
        if ((Get-FileHash -LiteralPath $inputPath).Hash -ne $expectedHash) {
            throw 'Reading or rejected apply changed the migrated project'
        }
    }
    $evidence.migrated_draft.exact_sources=$true
    $evidence.migrated_draft['checks']=$evidence.notation.checks.Count-$draftChecks
    $evidence.migrated_draft['clean_ci_exits']=$evidence.closed_runs.Count-$draftRuns
    Write-Host "M1_DRAFT_ARCHIVE_WINDOW_PASS $($evidence.migrated_draft.checks) checks, exact raw text, valid score and separate MIDI"
    # Now use the real Versions panel to restore an explicitly selected
    # migrated manual draft. Do not open the external .pianino directly.
    $historyRoot=Join-Path $FirstStart 'RecoveredHistory'
    $historyProfile=Join-Path $historyRoot 'PianinoStudio/NeonPreview'
    $historyVersions=Join-Path $historyProfile 'Versions'
    $restoredProject=Join-Path $historyRoot 'Восстановленный черновик.pianino'
    $versionFiles=@(Get-ChildItem -LiteralPath $historyVersions -Filter '*.pnversion' -File | Sort-Object Name -Descending)
    if (!$disk.draft_history -or $versionFiles.Count -ne [int]$disk.draft_history_count) { throw 'No verified combined manual history' }
    $targetIndex=-1
    $historyHashes=@{}
    for ($i=0;$i -lt $versionFiles.Count;$i++) {
        $file=$versionFiles[$i]
        if ($file.Name -ceq [string]$disk.draft_history_ui_file) { $targetIndex=$i }
        $historyHashes[$file.FullName]=(Get-FileHash -LiteralPath $file.FullName).Hash
    }
    if ($targetIndex -lt 0) { throw 'Selected manual history row missing' }
    $checks=$evidence.notation.checks.Count
    $runs=$evidence.closed_runs.Count
    $evidence['draft_history']=[ordered]@{explicit=$false;manual_versions=$versionFiles.Count}
    $launch.Environment['LOCALAPPDATA']=$historyRoot
    $launch.Environment['PIANINO_LIBRARY_DIR']=Join-Path $historyProfile 'Music'
    $launch.Environment['PIANINO_RECOVERY_DIR']=$historyVersions
    $launch.Environment['PIANINO_RESTORE_PROJECT']=$restoredProject
    $launch.ArgumentList.Clear()
    foreach ($arg in @('--ci',$Bank)) { $launch.ArgumentList.Add($arg) }
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Draft history starts empty'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-PianinoText 'Draft history home' 315 1
        Wait-PianinoText 'Draft history no automatic link' 286 0
        Wait-PianinoText 'Draft history no automatic cue' 0 0
        Wait-PianinoText 'Draft history no automatic audio' 43 0
        Click-PianinoHomeAction versions
        Wait-PianinoText 'Draft history real panel' 180 1
        Wait-PianinoText 'Draft history all manual rows' 181 $versionFiles.Count
        $window.Tap(0x24)
        for ($i=0;$i -lt $targetIndex;$i++) { $window.Tap(0x28) }
        Wait-PianinoText 'Draft history correct selected row' 182 $targetIndex
        Save-PianinoFrame draft-history-list Ready 880 520
        [IO.File]::WriteAllText($restoredProject,'occupied')
        $window.ClickSync(747,472)
        Wait-PianinoText 'Draft history occupied target refused' 184 1
        Wait-PianinoText 'Draft history conflict keeps panel' 180 1
        if ([IO.File]::ReadAllText($restoredProject) -cne 'occupied') { throw 'History overwrote an existing project' }
        [IO.File]::Delete($restoredProject)
        $window.ClickSync(747,472)
        Wait-PianinoText 'Draft history explicit restore closes panel' 180 0
        Wait-PianinoText 'Draft history editor reopened' 160 1
        Wait-PianinoText 'Draft history exact raw text length' 162 ([int]$disk.draft_raw_bytes)
        Wait-PianinoText 'Draft history raw cursor' 163 0
        Wait-PianinoText 'Draft history exact invalid chord' 164 ([int]$disk.draft_raw_bytes-3)
        Wait-PianinoText 'Draft history clean restored document' 165 1
        Wait-PianinoText 'Draft history no imported library link' 286 0
        Wait-PianinoText 'Draft history silent' 43 0
        Wait-PianinoText 'Draft history zero cue' 0 0
        $restoredNotes=$window.Practice(70,0)
        if ($restoredNotes -le 0) { throw 'Last valid music not restored' }
        if ((Get-FileHash -LiteralPath $restoredProject).Hash -ne [string]$disk.draft_history_ui_payload_sha256) { throw 'Manual restore changed exact project bytes' }
        Save-PianinoFrame draft-history-restored Ready 880 520
        $window.ClickSync(747,471)
        Wait-PianinoText 'Draft history invalid apply refused' 160 1
        Wait-PianinoText 'Draft history last valid score retained' 70 $restoredNotes
        Wait-PianinoText 'Draft history invalid apply silent' 43 0
        Close-PianinoRun Ready
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
        [void]$launch.Environment.Remove('PIANINO_RESTORE_PROJECT')
    }
    # Verify exact persisted file by ordinary reader after a separate restart.
    $launch.ArgumentList.Clear()
    foreach ($arg in @('--ci',$Bank,$restoredProject)) { $launch.ArgumentList.Add($arg) }
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Draft history project restart'
        Set-PianinoClientSize 880 520
        Wait-PianinoText 'Draft history restarted raw editor' 160 1
        Wait-PianinoText 'Draft history restarted exact raw text' 162 ([int]$disk.draft_raw_bytes)
        Wait-PianinoText 'Draft history restarted exact score' 70 $restoredNotes
        Wait-PianinoText 'Draft history restarted silent' 43 0
        Close-PianinoRun Ready
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    foreach ($file in $historyHashes.Keys) {
        if ((Get-FileHash -LiteralPath $file).Hash -ne $historyHashes[$file]) { throw 'Manual history changed after restore' }
    }
    if ((Get-FileHash -LiteralPath $restoredProject).Hash -ne [string]$disk.draft_history_ui_payload_sha256) { throw 'Restart changed recovered draft' }
    if ((Get-StartStamp $reference) -cne $referenceStamp) { throw 'Draft history touched independent reference' }
    $evidence.draft_history.explicit=$true
    $evidence.draft_history['checks']=$evidence.notation.checks.Count-$checks
    $evidence.draft_history['clean_ci_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_DRAFT_HISTORY_WINDOW_PASS $($evidence.draft_history.checks) checks; exact manual restoration, occupied target, restart"
    # Real clocked playback, no actual keyboard injection or audio capture.
    $diagnosticRoot=Join-Path $FirstStart 'DiagnosticUI'
    [void][IO.Directory]::CreateDirectory($diagnosticRoot)
    $diagnosticProfile=Join-Path $diagnosticRoot 'PianinoStudio/NeonPreview'
    $diagLogs=Join-Path $diagnosticProfile 'Diagnostics/runtime'
    $launch.Environment['LOCALAPPDATA']=$diagnosticRoot
    $launch.Environment['PIANINO_DIAGNOSTICS_DIR']=$diagLogs
    $launch.Environment['PIANINO_LIBRARY_DIR']=Join-Path $diagnosticProfile 'Music'
    $launch.Environment['PIANINO_RECOVERY_DIR']=Join-Path $diagnosticProfile 'Versions'
    $launch.ArgumentList.Clear()
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Diagnostic transport Ready'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $window.Tap(0x71)
        Wait-PianinoState Playing 'Diagnostic transport Playing'
        $window.Tap(0x72)
        Wait-PianinoState Paused 'Diagnostic transport Paused'
        $window.Tap(0x73)
        Wait-PianinoState Stopped 'Diagnostic transport Stopped'
        Save-PianinoFrame diagnostics-stopped Stopped 880 520
        Close-PianinoRun Stopped
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    $launch.ArgumentList.Clear()
    # Bank validation still precedes window creation. Explicit score errors
    # now stay visible and are checked separately by the loader receipt.
    foreach ($arg in @('--ci',(Join-Path $diagnosticRoot 'PN_PRIVATE_TEST_PATH.bin'))) { $launch.ArgumentList.Add($arg) }
    $child=[Diagnostics.Process]::Start($launch)
    try {
        if (!$child.WaitForExit(5000) -or $child.ExitCode -ne 1) { throw 'Diagnostic startup failure not exercised' }
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
        [void]$launch.Environment.Remove('PIANINO_DIAGNOSTICS_DIR')
    }
    $output=Join-Path $FirstStart 'DiagnosticExport'
    $diagnosticJson=Join-Path $OutputDir 'diagnostic-check.json'
    python -B "$PSScriptRoot/diagnostic_disk.py" $profileExe $diagnosticProfile $profile $reference $output $diagnosticJson
    if ($LASTEXITCODE -ne 0) { throw 'Diagnostic export integration failed' }
    $evidence['diagnostic_export']=Get-Content -LiteralPath $diagnosticJson -Raw | ConvertFrom-Json
    if ((Get-StartStamp $reference) -cne $referenceStamp) { throw 'Diagnostics touched immutable reference' }
    Write-Host "M1_DIAGNOSTIC_WINDOW_PASS actual local journals, transport, failure, selected ZIP, duplicate and partial handling"
}
