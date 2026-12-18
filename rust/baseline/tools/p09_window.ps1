# P09 native UI acceptance on an owned --ci window, without audio routing
# or game input. Called only after opening a disposable library score.
function New-P09Fixture([string]$Path) {
    $writer=[IO.BinaryWriter]::new([IO.File]::Open($Path,[IO.FileMode]::CreateNew))
    try {
        $ascii=[Text.Encoding]::ASCII
        $frames=4410
        $writer.Write($ascii.GetBytes('RIFF'))
        $writer.Write([uint32](36+2*$frames))
        $writer.Write($ascii.GetBytes('WAVEfmt '))
        $writer.Write([uint32]16)
        $writer.Write([uint16]1)
        $writer.Write([uint16]1)
        $writer.Write([uint32]44100)
        $writer.Write([uint32]88200)
        $writer.Write([uint16]2)
        $writer.Write([uint16]16)
        $writer.Write($ascii.GetBytes('data'))
        $writer.Write([uint32](2*$frames))
        for($i=0;$i -lt $frames;$i++){
            $writer.Write([int16](($i % 101)*20-1000))
        }
    } finally {
        $writer.Dispose()
    }
}

# Explicitly use the extended binding set for F9; the ordinary default
# profile intentionally binds only F2/F3/F4. Do not change user defaults.
function Wait-P09Metric([string]$Step,[int]$Metric,[int]$Expected,[switch]$Library) {
    $deadline=$clock.ElapsedMilliseconds+6000
    do {
        try {
            $value=if($Library){$window.Practice($Metric,0)}else{$window.Rehearsal($Metric)}
        } catch {
            $evidence.p09['query_failure']=[ordered]@{
                step=$Step;metric=$Metric;expected=$Expected;library=[bool]$Library
                completed=$evidence.p09.checks.Count;elapsed_ms=$clock.ElapsedMilliseconds
                detail=$_.Exception.Message
            }
            throw "P09 $Step. Query $Metric failed after $($evidence.p09.checks.Count) successful checks: $($_.Exception.Message)"
        }
        if($value -eq $Expected){
            $evidence.p09.checks.Add([ordered]@{step=$Step;metric=$Metric;value=$value;library=[bool]$Library})
            return
        }
        Start-Sleep -Milliseconds 16
    } while($clock.ElapsedMilliseconds -lt $deadline)
    $size=$window.Client()
    Save-PianinoFrame p09-failure $window.State() $size[0] $size[1]
    throw "P09 $Step. Metric $Metric expected $Expected, observed $value."
}

function Test-P09Window {
    $window.Tap(0x78)
    Wait-P09Metric 'P09 preparation opened' 100 1
    Wait-P09Metric 'P09 preparation ready' 101 1
    $window.ClickSync(370,32)
    Wait-P09Metric 'P09 settings page' 129 0
    Wait-P09Metric 'P09 fresh marker ready' 144 0
    Wait-P09Metric 'P09 no initial attachment' 130 0
    Wait-P09Metric 'P09 empty track control disabled' 148 0
    $window.Tap(9)
    Wait-P09Metric 'P09 Tab skips unavailable track controls' 147 2378
    $window.ClickSync(180,197)
    Wait-P09Metric 'P09 disabled click preserves focus' 147 2378
    $window.ClickSync(180,149)
    Wait-P09Metric 'P09 exact decoded PCM frames' 131 4410
    Wait-P09Metric 'P09 analysis worker joined' 140 0
    Wait-P09Metric 'P09 attachment remains disabled' 132 0
    Wait-P09Metric 'P09 attached track control available' 148 1
    $window.ClickSync(180,197)
    Wait-P09Metric 'P09 attachment enabled explicitly' 132 1
    $window.ClickSync(230,293)
    $window.ClickSync(230,293)
    $window.ClickSync(397,293)
    Wait-P09Metric 'P09 exact one millisecond offset' 133 1
    Wait-P09Metric 'P09 track draft dirty' 138 1
    $window.ClickSync(230,389)
    Wait-P09Metric 'P09 track saved' 138 0
    Wait-P09Metric 'P09 default interaction' 143 18
    $window.ClickSync(647,293)
    Wait-P09Metric 'P09 interaction changed to R' 143 19
    $window.ClickSync(759,340)
    Wait-P09Metric 'P09 waveform cue at end' 146 4410
    $window.ClickSync(454,484)
    Wait-P09Metric 'P09 relative seek clamps to start' 146 0
    $window.ClickSync(528,484)
    Wait-P09Metric 'P09 relative seek clamps to end' 146 4410
    $window.ClickSync(578,340)
    Wait-P09Metric 'P09 waveform cue at start' 146 0
    Wait-P09Metric 'P09 cue does not open a worker' 140 0
    Wait-P09Metric 'P09 cue does not dirty attachment' 138 0
    Save-PianinoFrame p09-settings Ready 880 520
    Set-PianinoClientSize 864 515
    Wait-P09Metric 'P09 compact settings page' 129 0
    Wait-P09Metric 'P09 compact settings offset retained' 133 1
    Save-PianinoFrame p09-settings-compact Ready 864 515
    Set-PianinoClientSize 880 520

    $window.ClickSync(580,32)
    Wait-P09Metric 'P09 calibration page' 129 1
    $window.ClickSync(811,157)
    Wait-P09Metric 'P09 correction step ten' 134 10
    $window.ClickSync(708,157)
    $window.ClickSync(811,157)
    Wait-P09Metric 'P09 correction step one' 134 11
    $window.ClickSync(811,231)
    Wait-P09Metric 'P09 seating changed' 135 300
    $window.ClickSync(811,305)
    Wait-P09Metric 'P09 lateness tolerance changed' 136 21
    $window.ClickSync(160,394)
    Wait-P09Metric 'P09 F5 skips conflicting commands' 137 63
    Wait-P09Metric 'P09 profile draft dirty' 139 1
    $window.ClickSync(756,484)
    Wait-P09Metric 'P09 profile saved' 139 0
    $window.ClickSync(755,86)
    Wait-P09Metric 'P09 physical cable test refused in CI' 142 1
    Wait-P09Metric 'P09 no cable test worker in CI' 140 0
    Save-PianinoFrame p09-calibration Ready 880 520
    # WM_GETMINMAXINFO enforces an outer 880x554 window. On the
    # 96-DPI Windows runner the minimum client is 864x515, not 850x500.
    Set-PianinoClientSize 864 515
    Wait-P09Metric 'P09 compact calibration page' 129 1
    Wait-P09Metric 'P09 compact correction retained' 134 11
    Save-PianinoFrame p09-calibration-compact Ready 864 515
    Set-PianinoClientSize 880 520
    $window.Tap(27)
    Wait-P09Metric 'P09 calibration back' 129 0

    $window.ClickSync(750,32)
    Wait-P09Metric 'P09 live page' 129 2
    $window.ClickSync(570,484)
    Wait-P09Metric 'P09 CI explicitly rejects live start' 142 1
    Wait-P09Metric 'P09 no live worker in CI' 141 0
    Save-PianinoFrame p09-live-blocked Ready 880 520
    Set-PianinoClientSize 864 515
    Wait-P09Metric 'P09 compact live page' 129 2
    Wait-P09Metric 'P09 compact live still blocked' 141 0
    Save-PianinoFrame p09-live-compact Ready 864 515
    Set-PianinoClientSize 880 520
    $window.Tap(27)
    Wait-P09Metric 'P09 live back' 129 0
    $window.Tap(27)
    Wait-P09Metric 'P09 settings closed' 129 -1
    $window.ClickSync(370,32)
    Wait-P09Metric 'P09 settings reopened' 129 0
    Wait-P09Metric 'P09 persisted attachment' 130 1
    Wait-P09Metric 'P09 persisted enable' 132 1
    Wait-P09Metric 'P09 persisted offset' 133 1
    Wait-P09Metric 'P09 persisted correction' 134 11
    Wait-P09Metric 'P09 persisted seating' 135 300
    Wait-P09Metric 'P09 persisted tolerance' 136 21
    Wait-P09Metric 'P09 persisted command' 137 63
    Wait-P09Metric 'P09 persisted interaction' 143 19
    Wait-P09Metric 'P09 no implicit live worker after reopen' 141 0
    $window.Tap(27)
    Wait-P09Metric 'P09 settings closed after reload' 129 -1
    $window.Tap(27)
    Wait-P09Metric 'P09 returned to ordinary player' 100 0
    # Also verify the visible mouse entry instead of relying on the F9
    # profile. Both paths must open the same preparation panel.
    $window.ClickSync(268,175)
    Wait-P09Metric 'P09 visible Majestic entry' 100 1
    Wait-P09Metric 'P09 mouse preparation ready' 101 1
    $window.Tap(27)
    Wait-P09Metric 'P09 mouse preparation closed' 100 0
}

function Test-P09Isolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'P09')).FullName
    $index=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Profile')).FullName
    $score=Join-Path $root 'P09 score.mid'
    $vocal=Join-Path $root 'P09 fixture.wav'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$score)
    New-P09Fixture $vocal
    $proof=[ordered]@{
        checks=[Collections.Generic.List[object]]::new()
        midi_sha256=(Get-FileHash -LiteralPath $score).Hash.ToLowerInvariant()
        source_sha256=(Get-FileHash -LiteralPath $vocal).Hash.ToLowerInvariant()
        physical_game=$false;physical_audio=$false;passed=$false
    }
    $evidence['p09']=$proof
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach($arg in @('--ci','--extended-keys',$Bank,$Midi)){$launch.ArgumentList.Add($arg)}
    $launch.Environment['LOCALAPPDATA']=$local
    $launch.Environment['PIANINO_LIBRARY_DIR']=$index
    $launch.Environment['PIANINO_LIBRARY_INPUT']=$score
    $launch.Environment['PIANINO_P09_VOCAL']=$vocal
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try{
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'P09 isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $window.ClickSync(620,175)
        Wait-P09Metric 'P09 library opened' 190 1 -Library
        $window.ClickSync(108,94)
        Wait-P09Metric 'P09 one imported score' 191 1 -Library
        Wait-P09Metric 'P09 library idle' 198 0 -Library
        $window.ClickSync(230,170)
        $window.Tap(13)
        Wait-P09Metric 'P09 library closed after open' 190 0 -Library
        Wait-P09Metric 'P09 six notes from library' 70 6 -Library
        Wait-P09Metric 'P09 no automatic playback' 43 0 -Library
        $manifest=Join-Path $index 'music.pnlib'
        $indexHash=(Get-FileHash -LiteralPath $manifest).Hash
        Test-P09Window
        if((Get-FileHash -LiteralPath $manifest).Hash -ne $indexHash){throw 'P09 changed the library index'}
        if((Get-FileHash -LiteralPath $score).Hash.ToLowerInvariant() -ne $proof.midi_sha256 -or
           (Get-FileHash -LiteralPath $vocal).Hash.ToLowerInvariant() -ne $proof.source_sha256){
            throw 'P09 changed the source MIDI or WAV'
        }
        Close-PianinoRun Ready
        $child.Dispose()
        $child=$null
        $window=$null

        # Restart the actual child with the same private profile and library.
        # Simulate a stale marker (no real device/key was ever acquired).
        $marker=Join-Path $index 'P09/active-session.p09'
        [IO.File]::WriteAllBytes($marker,[Text.Encoding]::ASCII.GetBytes('PNP09S01A'))
        $markerHash=(Get-FileHash -LiteralPath $marker).Hash
        $moved=Join-Path $root 'P09 relocated.wav'
        [IO.File]::Move($vocal,$moved)
        $launch.Environment['PIANINO_P09_VOCAL']=$moved
        $child=[Diagnostics.Process]::Start($launch)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'P09 restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $window.ClickSync(620,175)
        Wait-P09Metric 'P09 restart library opened' 190 1 -Library
        Wait-P09Metric 'P09 restart same indexed score' 191 1 -Library
        $window.ClickSync(230,170)
        $window.Tap(13)
        Wait-P09Metric 'P09 restart library closed' 190 0 -Library
        Wait-P09Metric 'P09 restart original notes' 70 6 -Library
        $window.Tap(0x78)
        Wait-P09Metric 'P09 restart preparation ready' 101 1
        $window.ClickSync(370,32)
        Wait-P09Metric 'P09 restart settings' 129 0
        Wait-P09Metric 'P09 restart detects interrupted marker' 144 1
        Wait-P09Metric 'P09 restart saved attachment' 130 1
        Wait-P09Metric 'P09 restart saved enable' 132 1
        Wait-P09Metric 'P09 restart saved offset' 133 1
        Wait-P09Metric 'P09 restart saved correction' 134 11
        Wait-P09Metric 'P09 restart saved seating' 135 300
        Wait-P09Metric 'P09 restart saved tolerance' 136 21
        Wait-P09Metric 'P09 restart saved command' 137 63
        Wait-P09Metric 'P09 restart saved interaction' 143 19
        $window.ClickSync(282,149)
        Wait-P09Metric 'P09 relocated exact decoded frames' 131 4410
        Wait-P09Metric 'P09 relocated worker joined' 140 0
        Wait-P09Metric 'P09 relocated settings retained' 133 1
        Wait-P09Metric 'P09 relocated path dirty' 138 1
        $window.ClickSync(230,389)
        Wait-P09Metric 'P09 relocated path saved' 138 0
        $window.ClickSync(360,341)
        Wait-P09Metric 'P09 vocal catalog page' 129 3
        Wait-P09Metric 'P09 catalog worker joined' 140 0
        Wait-P09Metric 'P09 one unique saved vocal' 145 1
        Wait-P09Metric 'P09 single track navigation disabled' 149 0
        Save-PianinoFrame p09-vocal-library Ready 880 520
        Set-PianinoClientSize 864 515
        Wait-P09Metric 'P09 compact library page' 129 3
        Wait-P09Metric 'P09 compact library count retained' 145 1
        Save-PianinoFrame p09-vocal-library-compact Ready 864 515
        Set-PianinoClientSize 880 520
        $window.ClickSync(758,484)
        Wait-P09Metric 'P09 reuse returns to settings' 129 0
        Wait-P09Metric 'P09 reuse decode completed' 140 0
        Wait-P09Metric 'P09 reuse exact PCM length' 131 4410
        Wait-P09Metric 'P09 reuse keeps current offset' 133 1
        Wait-P09Metric 'P09 reuse keeps enable state' 132 1
        Wait-P09Metric 'P09 reuse identical binding not dirty' 138 0
        $window.ClickSync(750,32)
        Wait-P09Metric 'P09 recovery live page' 129 2
        $window.ClickSync(570,484)
        Wait-P09Metric 'P09 CI recovery acknowledgement refused' 142 1
        Wait-P09Metric 'P09 recovery marker remains interrupted' 144 1
        Wait-P09Metric 'P09 recovery no live worker' 141 0
        Save-PianinoFrame p09-recovery-blocked Ready 880 520
        if((Get-FileHash -LiteralPath $marker).Hash -ne $markerHash){throw 'P09 implicitly cleared the interrupted marker'}
        if((Get-FileHash -LiteralPath $moved).Hash.ToLowerInvariant() -ne $proof.source_sha256 -or
            (Get-FileHash -LiteralPath $manifest).Hash -ne $indexHash){throw 'P09 recovery changed original audio or library'}
        $window.Tap(27)
        Wait-P09Metric 'P09 recovery back to settings' 129 0
        $window.Tap(27)
        Wait-P09Metric 'P09 recovery settings closed' 129 -1
        $window.Tap(27)
        Wait-P09Metric 'P09 recovery preparation closed' 100 0
        Close-PianinoRun Ready
        $proof.passed=$true
        Write-Host "P09_WINDOW_PASS $($proof.checks.Count) native checks, exact offsets, profile restart, relocation and blocked CI live start"
    }finally{
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'P09 window unavailable during cleanup'}}
                if(!$child.WaitForExit(2000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
    }
}
