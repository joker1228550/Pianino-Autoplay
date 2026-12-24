# Native Windows dialogs, input restricted to a single child and its private files.
function Test-PianinoLibraryChoice {
    $root = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Выбор через Проводник')).FullName
    $source = [IO.Directory]::CreateDirectory((Join-Path $root 'Мои ноты 🎹')).FullName
    $indexDir = [IO.Directory]::CreateDirectory((Join-Path $root 'Индекс')).FullName
    $index = Join-Path $indexDir 'music.pnlib'
    $one = Join-Path $source '01 Этюд для двух рук.mid'
    $two = Join-Path $source '02 Из архива.autoplay'
    $three = Join-Path $source '03 Финал сольный.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$one)
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),$two)
    [IO.File]::Copy((Join-Path $fixtureDir 'p06-dusk.mid'),$three)
    $paths = @($one,$two,$three)
    $original = @($paths | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash.ToLowerInvariant() })
    $before = $evidence.notation.checks.Count
    $runs = $evidence.closed_runs.Count
    $proof = [ordered]@{
        physical_input=$false
        source_sha256=$original
        dialogs=[Collections.Generic.List[object]]::new()
    }
    $evidence['choice']=$proof
    $keyProfile = 'F2,F3,F4'
    $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute = $false
    $launch.WorkingDirectory = $info.WorkingDirectory
    $launch.Environment['LOCALAPPDATA']=$root
    $launch.Environment['PIANINO_LIBRARY_DIR']=$indexDir
    $launch.Environment['PIANINO_LIBRARY_NATIVE_PICKER']=$source
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }
    $child = [Diagnostics.Process]::Start($launch)
    try {
        $window = Get-PianinoWindow
        $owner = $window.WindowHandle
        Wait-PianinoState Ready 'Choice launch'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $notes=$window.Practice(70,0)
        $window.ClickSync(512,175)
        Wait-PianinoText 'Choice library opened' 190 1
        Wait-PianinoText 'Choice empty list' 191 0
        $window.Click(84,94)
        $proof.dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $owner -Cancel))
        Wait-PianinoText 'Choice cancelled files keeps focus' 294 1
        Wait-PianinoText 'Choice cancelled files idle' 198 0
        Wait-PianinoText 'Choice cancelled files clean' 197 0
        Wait-PianinoText 'Choice cancelled files still empty' 191 0
        if ([IO.File]::Exists($index)) { throw 'Cancelling file selection created an index.' }
        Write-Host 'M1_CHOICE_CANCEL_FILES_PASS'
        # The picker runs its own modal loop. Post the action so this
        # process can drive its child while the Rust owner is disabled.
        $window.Key(13,$false,$false)
        $proof.dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $owner -Paths @($one,$two)))
        $window.Key(13,$false,$true)
        Wait-PianinoText 'Choice only two selected files' 191 2
        Wait-PianinoText 'Choice two visible' 192 2
        Wait-PianinoText 'Choice files complete' 198 0
        Wait-PianinoText 'Choice files clean' 197 0
        $proof['files_sha256'] = (Get-FileHash -LiteralPath $index).Hash.ToLowerInvariant()
        $stamp=[IO.File]::GetLastWriteTimeUtc($index)
        Save-PianinoFrame chooser-files Ready 880 520
        Write-Host 'M1_CHOICE_FILES_PASS'
        $window.Click(185,94)
        $proof.dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $owner -Folder -Cancel))
        Wait-PianinoText 'Choice cancelled folder keeps focus' 293 1
        Wait-PianinoText 'Choice cancelled folder idle' 198 0
        Wait-PianinoText 'Choice cancelled folder clean' 197 0
        Wait-PianinoText 'Choice cancelled folder kept both' 191 2
        $proof['cancelled_sha256'] = (Get-FileHash -LiteralPath $index).Hash.ToLowerInvariant()
        if ($proof.files_sha256 -ne $proof.cancelled_sha256 -or [IO.File]::GetLastWriteTimeUtc($index) -ne $stamp) {
            throw 'Cancelling folder selection changed the index.'
        }
        Write-Host 'M1_CHOICE_CANCEL_FOLDER_PASS'
        $window.Key(13,$false,$false)
        $proof.dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $owner -Folder))
        $window.Key(13,$false,$true)
        Wait-PianinoText 'Choice third file from folder' 191 3
        Wait-PianinoText 'Choice no duplicate rows' 192 3
        Wait-PianinoText 'Choice folder complete' 198 0
        Wait-PianinoText 'Choice folder clean' 197 0
        $proof['folder_sha256'] = (Get-FileHash -LiteralPath $index).Hash.ToLowerInvariant()
        if ($proof.files_sha256 -eq $proof.folder_sha256) { throw 'Folder addition not saved.' }
        Save-PianinoFrame chooser-folder Ready 880 520
        foreach ($word in 'Этюд','архива','Финал') {
            $window.ClickSync(340,94)
            $window.TypeScore($word)
            Wait-PianinoText "Choice found $word" 192 1
            $window.Tap(27)
            Wait-PianinoText "Choice restored after $word" 192 3
        }
        $window.ClickSync(90,472)
        Wait-PianinoText 'Choice returned to studio' 190 0
        Wait-PianinoText 'Choice score unchanged' 70 $notes
        Wait-PianinoText 'Choice no playback' 43 0
        Close-PianinoRun Ready
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    $after = @($paths | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash.ToLowerInvariant() })
    if (($after -join ',') -cne ($original -join ',')) { throw 'File selection changed the source material.' }
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_CHOICE_PASS $($proof.checks) checks, $($proof.dialogs.Count) native dialogs, $($proof.clean_exits) clean exits"
}
