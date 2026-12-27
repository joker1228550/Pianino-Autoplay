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

function New-P09ReportFixture([string]$Path) {
    # Synthetic typed evidence only. No game, key or audio operation is run.
    $lines=@(
        'P09-RECEIPT-2','build=unidentified','revision=7','finalization=Confirmed',
        'mode=Continuous','monitor=false','offset_ms=-7','correction_ms=11',
        'reason=WorkerUnresponsive','frame=2205','duration=4410','audio=Stopped',
        'audio_faults=0','audio_fault_codes=none',
        'audio_cleanup=true','input_cleanup=true','cleanup_confirmed=true','cleanup_failures=1',
        'voice_ms=0','interaction_down_ms=1000','interaction_up_ms=1050',
        'manual_ready_ms=1350','transport_ms=1400','first_midi_ms=1401',
        'vocal_observed_ms=1410','cleaned_ms=1500','voice_lead_ms=1000',
        'midi_total=6','midi_processed=6','midi_delivered=6','midi_skipped=0',
        'midi_restored=0','max_due_lag_frames=2','deadline_failed=false',
        'physical_audio_verified=false','physical_game_verified=false'
    )
    $body=($lines -join "`n")+"`n"
    $hasher=[Security.Cryptography.SHA256]::Create()
    try {
        $hash=[Convert]::ToHexString($hasher.ComputeHash([Text.Encoding]::ASCII.GetBytes($body))).ToLowerInvariant()
    } finally {
        $hasher.Dispose()
    }
    [IO.File]::WriteAllBytes($Path,[Text.Encoding]::ASCII.GetBytes($body+"sha256=$hash`n"))
}

# Explicitly use the extended binding set for F9; the ordinary default
# profile intentionally binds only F2/F3/F4. Do not change user defaults.
function Wait-P09Metric([string]$Step,[int]$Metric,[int]$Expected,[switch]$Library,[int]$Index=0) {
    $deadline=$clock.ElapsedMilliseconds+6000
    do {
        try {
            $value=if($Library){$window.Practice($Metric,$Index)}else{$window.Rehearsal($Metric)}
        } catch {
            $evidence.p09['query_failure']=[ordered]@{
                step=$Step;metric=$Metric;index=$Index;expected=$Expected;library=[bool]$Library
                completed=$evidence.p09.checks.Count;elapsed_ms=$clock.ElapsedMilliseconds
                detail=$_.Exception.Message
            }
            throw "P09 $Step. Query $Metric failed after $($evidence.p09.checks.Count) successful checks: $($_.Exception.Message)"
        }
        if($value -eq $Expected){
            $evidence.p09.checks.Add([ordered]@{step=$Step;metric=$Metric;index=$Index;value=$value;library=[bool]$Library})
            return
        }
        Start-Sleep -Milliseconds 16
    } while($clock.ElapsedMilliseconds -lt $deadline)
    $size=$window.Client()
    Save-PianinoFrame p09-failure $window.State() $size[0] $size[1]
    throw "P09 $Step. Metric $Metric expected $Expected, observed $value."
}

function Set-P09Shortcut([string]$Name,[string]$Search,[int]$Index,[int]$Key) {
    Wait-P09Metric "P09 $Name extended binding" 122 (256+$Key) -Library -Index $Index
    # This is the same Editor::find path as Ctrl+K, reached with its mouse
    # button. The probe changes no desktop modifier or global key state.
    $window.ClickSync(574,90)
    $window.TypeScore($Search)
    Wait-P09Metric "P09 $Name shortcut search" 132 1 -Library
    Wait-P09Metric "P09 $Name shortcut group" 134 10 -Library
    if($Name -eq 'calibration'){Save-PianinoFrame p09-shortcuts-search Ready 864 515}
    $window.Tap(13)
    $window.Tap(13)
    Wait-P09Metric "P09 $Name shortcut capture" 124 $Index -Library
    $window.Tap($Key)
    Wait-P09Metric "P09 $Name shortcut assigned" 126 $Key -Library -Index $Index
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
    $window.Click(180,149)
    $evidence.p09.native_dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Vocal -Cancel))
    Wait-P09Metric 'P09 cancelled attachment remains empty' 130 0
    Wait-P09Metric 'P09 cancelled attachment has no worker' 140 0
    Wait-P09Metric 'P09 cancelled attachment stays clean' 138 0
    $window.Click(180,149)
    $evidence.p09.native_dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Vocal -Paths @($vocal)))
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
    Wait-P09Metric 'P09 default voice Alt' 152 56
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
    $window.ClickSync(519,293)
    Wait-P09Metric 'P09 voice changed to F1' 152 59
    Wait-P09Metric 'P09 voice change preserves F5 start' 137 63
    Wait-P09Metric 'P09 voice change dirties profile' 139 1
    $window.ClickSync(647,405)
    Wait-P09Metric 'P09 voice profile saved' 139 0

    $window.ClickSync(750,32)
    Wait-P09Metric 'P09 live page' 129 2
    $window.ClickSync(249,484)
    Wait-P09Metric 'P09 missing report keeps target focus' 147 2359
    Wait-P09Metric 'P09 missing report opens no worker' 140 0
    if([IO.File]::Exists($reportOutput)){throw 'P09 exported a missing report'}
    $window.ClickSync(570,484)
    Wait-P09Metric 'P09 CI explicitly rejects live start' 142 1
    Wait-P09Metric 'P09 no live worker in CI' 141 0
    Save-PianinoFrame p09-live-blocked Ready 880 520
    $window.Tap(27)
    Wait-P09Metric 'P09 manual preparation back' 129 0
    $window.ClickSync(750,32)
    Wait-P09Metric 'P09 manual preparation live' 129 2
    Wait-P09Metric 'P09 manual preparation fresh focus' 147 2359
    Wait-P09Metric 'P09 manual preparation clears old error' 142 0
    $window.ClickSync(675,484)
    Wait-P09Metric 'P09 manual button receives focus' 147 2388
    Wait-P09Metric 'P09 CI explicitly rejects manual start' 142 1
    Wait-P09Metric 'P09 manual button opens no live worker in CI' 141 0
    Wait-P09Metric 'P09 manual button opens no audio worker in CI' 140 0
    Save-PianinoFrame p09-manual-blocked Ready 880 520
    Set-PianinoClientSize 864 515
    Wait-P09Metric 'P09 compact live page' 129 2
    Wait-P09Metric 'P09 compact live still blocked' 141 0
    Save-PianinoFrame p09-live-compact Ready 864 515
    $window.Tap(27)
    Wait-P09Metric 'P09 compact manual preparation back' 129 0
    $window.ClickSync(750,32)
    Wait-P09Metric 'P09 compact manual preparation live' 129 2
    Wait-P09Metric 'P09 compact manual preparation fresh focus' 147 2359
    Wait-P09Metric 'P09 compact manual preparation clears old error' 142 0
    $window.ClickSync(659,479)
    Wait-P09Metric 'P09 compact manual button receives focus' 147 2388
    Wait-P09Metric 'P09 compact manual start stays blocked in CI' 142 1
    Wait-P09Metric 'P09 compact manual opens no live worker in CI' 141 0
    Wait-P09Metric 'P09 compact manual opens no audio worker in CI' 140 0
    Save-PianinoFrame p09-manual-compact Ready 864 515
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
    Wait-P09Metric 'P09 persisted voice F1' 152 59
    Wait-P09Metric 'P09 no implicit live worker after reopen' 141 0
    $window.Tap(27)
    Wait-P09Metric 'P09 settings closed after reload' 129 -1
    $window.Tap(27)
    Wait-P09Metric 'P09 returned to ordinary player' 100 0
    # Also verify the visible mouse entry instead of relying on the F9
    # profile. Both paths must open the same preparation panel.
    Click-PianinoStudioNav 1
    Wait-P09Metric 'P09 visible Majestic entry' 100 1
    Wait-P09Metric 'P09 mouse preparation ready' 101 1
    $window.Tap(27)
    Wait-P09Metric 'P09 mouse preparation closed' 100 0
}

function Test-P09Isolated {
    . "$PSScriptRoot/library_dialog.ps1"
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'P09')).FullName
    $index=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Profile')).FullName
    $score=Join-Path $root 'P09 score.mid'
    $vocal=Join-Path $root 'P09 вокал.wav'
    $mp3=Join-Path $root 'P09 вокал MP3.mp3'
    [IO.File]::Copy((Join-Path $fixtureDir 'p09/synthetic.mp3'),$mp3)
    $reportOutput=Join-Path $root 'P09 report.txt'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$score)
    New-P09Fixture $vocal
    $proof=[ordered]@{
        checks=[Collections.Generic.List[object]]::new()
        native_dialogs=[Collections.Generic.List[object]]::new()
        mp3_sha256=(Get-FileHash -LiteralPath $mp3).Hash.ToLowerInvariant()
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
    $launch.Environment['PIANINO_P09_NATIVE']='1'
    [void]$launch.Environment.Remove('PIANINO_P09_VOCAL')
    $launch.Environment['PIANINO_P09_REPORT_OUTPUT']=$reportOutput
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try{
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'P09 isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Click-PianinoStudioNav 3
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
        $reportSource=Join-Path $index 'P09/last-performance.p09log'
        New-P09ReportFixture $reportSource
        $reportHash=(Get-FileHash -LiteralPath $reportSource).Hash.ToLowerInvariant()
        $moved=Join-Path $root 'P09 relocated.wav'
        [IO.File]::Move($vocal,$moved)
        $child=[Diagnostics.Process]::Start($launch)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'P09 restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Click-PianinoStudioNav 3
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
        Wait-P09Metric 'P09 restart saved voice F1' 152 59
        $window.Click(282,149)
        $proof.native_dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Vocal -Cancel))
        Wait-P09Metric 'P09 cancelled relocation keeps attachment' 130 1
        Wait-P09Metric 'P09 cancelled relocation has no worker' 140 0
        Wait-P09Metric 'P09 cancelled relocation stays clean' 138 0
        $window.Click(282,149)
        $proof.native_dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Vocal -Paths @($moved)))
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

        # The saved receipt was loaded at Panel::open. Export goes through
        # the real button and the CI dialog seam; no live authorization.
        $window.ClickSync(249,484)
        Wait-P09Metric 'P09 report button receives focus' 147 2383
        Wait-P09Metric 'P09 typed report exported' 142 0
        Wait-P09Metric 'P09 report opens no worker' 140 0
        Wait-P09Metric 'P09 report opens no live worker' 141 0
        if(!(Test-Path -LiteralPath $reportOutput -PathType Leaf) -or
            (Get-FileHash -LiteralPath $reportOutput).Hash.ToLowerInvariant() -ne $reportHash -or
            (Get-FileHash -LiteralPath $reportSource).Hash.ToLowerInvariant() -ne $reportHash){
            throw 'P09 report export changed the source or typed content'
        }
        Save-PianinoFrame p09-report-exported Ready 880 520
        $window.ClickSync(249,484)
        Wait-P09Metric 'P09 existing report destination refused' 142 1
        if((Get-FileHash -LiteralPath $reportOutput).Hash.ToLowerInvariant() -ne $reportHash -or
            (Get-FileHash -LiteralPath $reportSource).Hash.ToLowerInvariant() -ne $reportHash){
            throw 'P09 existing report destination or source was changed'
        }
        # Clear the prior error through a successful real retry. Keep the
        # same panel open so export must revalidate its cached availability.
        [IO.File]::Delete($reportOutput)
        $window.ClickSync(249,484)
        Wait-P09Metric 'P09 report retry after destination removal' 142 0
        Wait-P09Metric 'P09 report retry opens no worker' 140 0
        if((Get-FileHash -LiteralPath $reportOutput).Hash.ToLowerInvariant() -ne $reportHash -or
            (Get-FileHash -LiteralPath $reportSource).Hash.ToLowerInvariant() -ne $reportHash){
            throw 'P09 report retry changed the source or typed content'
        }
        # Keep the successful artifact outside the disposable profile.
        [IO.File]::Move($reportOutput,(Join-Path $OutputDir 'p09-report.txt'))
        [IO.File]::WriteAllBytes($reportSource,[Text.Encoding]::ASCII.GetBytes("P09-RECEIPT-2`nbroken`n"))
        $corruptHash=(Get-FileHash -LiteralPath $reportSource).Hash.ToLowerInvariant()
        $window.ClickSync(249,484)
        Wait-P09Metric 'P09 corrupt report button receives focus' 147 2383
        Wait-P09Metric 'P09 corrupt report source refused' 142 1
        Wait-P09Metric 'P09 corrupt report opens no live worker' 141 0
        if([IO.File]::Exists($reportOutput) -or
            (Get-FileHash -LiteralPath $reportSource).Hash.ToLowerInvariant() -ne $corruptHash){
            throw 'P09 corrupt report was exported or changed'
        }
        Save-PianinoFrame p09-report-refused Ready 880 520
        $proof['report']=[ordered]@{
            schema='pianino.p09.report-export.v1';synthetic_fixture=$true
            file='p09-report.txt';source_sha256=$reportHash;exported_sha256=$reportHash
            source_preserved=$true;existing_destination_preserved=$true
            corrupt_source_sha256=$corruptHash;corrupt_source_preserved=$true
            corrupt_destination_absent=$true;physical_audio=$false;physical_game=$false
        }
        $window.Tap(27)
        Wait-P09Metric 'P09 recovery back to settings' 129 0
        $window.Tap(27)
        Wait-P09Metric 'P09 recovery settings closed' 129 -1
        $window.Tap(27)
        Wait-P09Metric 'P09 recovery preparation closed' 100 0

        # Configure through actual controls in the private profile. The
        # appended group remains reachable at both full and minimum size.
        Set-PianinoClientSize 1280 720
        Click-PianinoStudioAction 'studio.controls'
        Wait-P09Metric 'P09 shortcut editor opened' 120 1 -Library
        Wait-P09Metric 'P09 all shortcut actions present' 127 73 -Library
        # Select P09 by its stable group index, independent of later groups.
        for($group=0;$group -lt 10;$group++){$window.Tap(0x27)}
        $window.ClickSync(137,589)
        Wait-P09Metric 'P09 full shortcut group reachable' 134 10 -Library
        Set-PianinoClientSize 864 515
        $window.ClickSync(137,399)
        Wait-P09Metric 'P09 compact shortcut group reachable' 134 10 -Library
        Set-P09Shortcut 'settings' 'кабель микрофон' 66 0x78
        Set-P09Shortcut 'calibration' 'задержка смещение' 67 0x79
        Set-P09Shortcut 'performance' 'исполнение пианино' 68 0x7a
        Wait-P09Metric 'P09 custom shortcuts keep extended count' 123 69 -Library
        Save-PianinoFrame p09-shortcuts-compact Ready 864 515
        $window.ClickSync(777,477)
        Wait-P09Metric 'P09 shortcut profile saved' 120 0 -Library
        $shortcutFile=Join-Path $local 'PianinoStudio/NeonPreview/shortcuts.v1'
        $shortcutBytes=[IO.File]::ReadAllBytes($shortcutFile)
        if($shortcutBytes.Length -ne 178 -or
            [Text.Encoding]::ASCII.GetString($shortcutBytes,0,8) -cne 'PNSHORT5'){
            throw 'P09 shortcuts did not use the appended version 5 layout'
        }
        $shortcutHash=(Get-FileHash -LiteralPath $shortcutFile).Hash.ToLowerInvariant()
        [IO.File]::Copy($shortcutFile,(Join-Path $OutputDir 'p09-shortcuts.bin'))
        Close-PianinoRun Ready
        $child.Dispose()
        $child=$null
        $window=$null

        # No extended preset on restart: these are persisted user choices.
        $launch.ArgumentList.Clear()
        foreach($arg in @('--ci',$Bank,$Midi)){$launch.ArgumentList.Add($arg)}
        $child=[Diagnostics.Process]::Start($launch)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'P09 shortcut restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-P09Metric 'P09 saved shortcut profile accepted' 129 0 -Library
        Wait-P09Metric 'P09 saved shortcut count restored' 121 69 -Library
        Wait-P09Metric 'P09 settings shortcut restored' 122 0x78 -Library -Index 66
        Wait-P09Metric 'P09 calibration shortcut restored' 122 0x79 -Library -Index 67
        Wait-P09Metric 'P09 performance shortcut restored' 122 0x7a -Library -Index 68
        Click-PianinoStudioNav 3
        Wait-P09Metric 'P09 shortcut restart library opened' 190 1 -Library
        Wait-P09Metric 'P09 shortcut restart same score' 191 1 -Library
        $window.ClickSync(230,170)
        $window.Tap(13)
        Wait-P09Metric 'P09 shortcut restart library closed' 190 0 -Library
        $window.Tap(0x78)
        Wait-P09Metric 'P09 shortcut preparation ready' 101 1
        $window.Tap(0x78)
        Wait-P09Metric 'P09 assigned key opens settings' 129 0
        $window.Tap(0x79)
        Wait-P09Metric 'P09 assigned key opens calibration' 129 1
        $window.Tap(0x7a)
        Wait-P09Metric 'P09 assigned key opens performance' 129 2
        Wait-P09Metric 'P09 page shortcuts open no worker' 140 0
        Wait-P09Metric 'P09 page shortcuts open no live worker' 141 0
        Save-PianinoFrame p09-shortcuts-route Ready 880 520
        if((Get-FileHash -LiteralPath $shortcutFile).Hash.ToLowerInvariant() -ne $shortcutHash -or
            (Get-FileHash -LiteralPath $marker).Hash -ne $markerHash -or
            (Get-FileHash -LiteralPath $manifest).Hash -ne $indexHash -or
            (Get-FileHash -LiteralPath $moved).Hash.ToLowerInvariant() -ne $proof.source_sha256 -or
            (Get-FileHash -LiteralPath $score).Hash.ToLowerInvariant() -ne $proof.midi_sha256){
            throw 'P09 page shortcuts changed saved inputs or recovery evidence'
        }
        $proof['shortcuts']=[ordered]@{
            format='PNSHORT5';file='p09-shortcuts.bin';sha256=$shortcutHash
            saved_and_restarted=$true;custom_keys=@(120,121,122)
            physical_audio=$false;physical_game=$false
        }
        $window.Tap(27)
        Wait-P09Metric 'P09 shortcut performance back' 129 0
        $window.Click(180,149)
        $proof.native_dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Vocal -Paths @($mp3)))
        Wait-P09Metric 'P09 native MP3 decoded frames' 131 7536
        Wait-P09Metric 'P09 native MP3 worker joined' 140 0
        Wait-P09Metric 'P09 native MP3 draft dirty' 138 1
        $window.ClickSync(230,389)
        Wait-P09Metric 'P09 native MP3 saved' 138 0
        $window.Tap(27)
        Wait-P09Metric 'P09 native MP3 panel closed' 129 -1
        $window.Tap(0x78)
        Wait-P09Metric 'P09 native MP3 panel reopened' 129 0
        Wait-P09Metric 'P09 native MP3 attachment retained' 130 1
        Wait-P09Metric 'P09 native MP3 offset retained' 133 1
        Wait-P09Metric 'P09 native MP3 voice retained' 152 59
        Wait-P09Metric 'P09 native MP3 start retained' 137 63
        $window.ClickSync(510,341)
        Wait-P09Metric 'P09 native MP3 reopened decoded frames' 131 7536
        Wait-P09Metric 'P09 native MP3 reopened worker joined' 140 0
        Wait-P09Metric 'P09 native MP3 still no live worker' 141 0
        if((Get-FileHash -LiteralPath $mp3).Hash.ToLowerInvariant() -ne $proof.mp3_sha256 -or
           (Get-FileHash -LiteralPath $moved).Hash.ToLowerInvariant() -ne $proof.source_sha256 -or
           (Get-FileHash -LiteralPath $score).Hash.ToLowerInvariant() -ne $proof.midi_sha256){
            throw 'P09 native file chooser changed an original'
        }
        Save-PianinoFrame p09-native-mp3 Ready 880 520
        $window.Tap(27)
        Wait-P09Metric 'P09 shortcut settings closed' 129 -1
        $window.Tap(27)
        Wait-P09Metric 'P09 shortcut preparation closed' 100 0
        Close-PianinoRun Ready
        $proof.passed=$true
        Write-Host "P09_WINDOW_PASS $($proof.checks.Count) native checks, exact offsets, profile restart, relocation, typed report export, saved page shortcuts and blocked CI live start"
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
