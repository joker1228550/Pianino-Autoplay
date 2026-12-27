# Only a tiny profile made by the real companion is opened. All actions below
# use the actual Music -> Actions -> Preserved UI and the production writer.
function Invoke-LegacyFixture([object[]]$Arguments) {
    & python -B "$PSScriptRoot/legacy_recovery_fixture.py" @Arguments | Out-Host
    if($LASTEXITCODE -ne 0){throw "Legacy fixture operation failed: $($Arguments[0])"}
}

function Read-LegacyStudioHash {
    $bytes=[Collections.Generic.List[byte]]::new()
    for($i=0;$i -lt 8;$i++){
        $bytes.AddRange([BitConverter]::GetBytes([int]$window.Catalog(48+$i)))
    }
    return [Convert]::ToHexString($bytes.ToArray()).ToLowerInvariant()
}

function Get-LegacySnapshot([string]$Step) {
    $values=@{}
    for($metric=600;$metric -le 622;$metric++){$values[$metric]=[int]$window.Practice($metric)}
    $guid=''
    for($metric=610;$metric -le 613;$metric++){
        $bits=[uint32]([int64]$values[$metric] -band 4294967295L)
        $guid+=$bits.ToString('x8')
    }
    return [ordered]@{
        step=$Step;open=$values[600];tab=$values[601];phase=$values[602];error=$values[603]
        rows=$values[604];current=$values[605];marked=$values[606];can_apply=$values[607]
        available_only=$values[608];result=$values[609];legacy_id=$guid
        row_state=$values[614];native_id=$values[615];segment=$values[616]
        queue_items=$values[617];snapshot_ready=$values[618];confirmation=$values[619]
        writing=$values[620];restore_actions=$values[621];queue_actions=$values[622]
        library_count=[int]$window.Practice(191);favorites=[int]$window.Practice(195)
        checked=[int]$window.Practice(232)
        studio_state=$window.State();studio_notes=[int]$window.Practice(70)
        studio_frame=[int]$window.Practice(0);studio_audio=[int]$window.Practice(43)
        studio_link=[int]$window.Practice(286);studio_home=[int]$window.Practice(315)
        studio_source_sha256=(Read-LegacyStudioHash)
    }
}

function Wait-LegacySnapshot([string]$Step,[hashtable]$Expected,[switch]$Unrecorded) {
    $wanted=@{open=1;phase=2;error=0;snapshot_ready=1;writing=0}
    foreach($name in $Expected.Keys){$wanted[$name]=$Expected[$name]}
    $deadline=$clock.ElapsedMilliseconds+8000
    do {
        $actual=Get-LegacySnapshot $Step
        $sameSnapshot=$true
        foreach($name in $wanted.Keys){
            if($actual[$name] -cne $wanted[$name]){$sameSnapshot=$false;break}
        }
        if($sameSnapshot){
            if($actual.studio_state -cne 'Ready' -or $actual.studio_notes -ne 83 -or
               $actual.studio_frame -ne 0 -or $actual.studio_audio -ne 0 -or
               $actual.studio_link -ne 0 -or $actual.studio_home -ne 0 -or
               $actual.studio_source_sha256 -cne $evidence.midi_sha256){
                throw "Legacy $Step changed the current Studio or started playback"
            }
            if(-not $Unrecorded){$evidence.legacy_recovery.snapshots.Add($actual)}
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Legacy $Step did not reach its expected state: $($actual | ConvertTo-Json -Compress)"
}

function Wait-LegacyMetric([int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+6000
    do {
        $actual=$window.Practice($Metric)
        if($actual -eq $Expected){return}
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Legacy navigation metric $Metric expected $Expected, observed $actual"
}

function Open-LegacyPane {
    # Studio actions reflow with R2 navigation and applied text scaling.
    # Read the owned My Music button before sending ordinary pointer input.
    Click-PianinoStudioNav 3
    Wait-LegacyMetric 190 1
    $window.ClickSync(782,130)
    Wait-LegacyMetric 261 1
    $window.ClickSync(640,130)
    Wait-LegacySnapshot 'pane-ready' @{tab=0;rows=2;current=0} -Unrecorded
}

function Refresh-LegacyPane([int]$Tab,[int]$Rows,[int]$LibraryCount) {
    $window.ClickSync(770,94)
    Wait-LegacySnapshot 'refresh-ready' @{
        tab=$Tab;rows=$Rows;marked=0;library_count=$LibraryCount;confirmation=0
    } -Unrecorded
}

function Confirm-LegacyPlan {
    $window.ClickSync(710,472)
}

function Save-LegacyFrame([string]$Name,[int]$Width=880,[int]$Height=520) {
    $size=$window.Client()
    if($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -ne 96 -or $window.State() -cne 'Ready'){
        throw "Legacy capture has an unexpected client geometry or player state: $Name"
    }
    $bitmap=Get-PianinoBitmap $window $Width $Height $Name -Direct
    try {
        $rect=[Drawing.Rectangle]::new(0,0,$Width,$Height)
        $pixels=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {
            $colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($pixels.Scan0,$pixels.Stride,$Width,$Height)
        } finally {$bitmap.UnlockBits($pixels)}
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){throw "Blank legacy frame: $Name"}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate legacy frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $evidence.legacy_recovery.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Read-LegacyQueue([string]$Step) {
    Wait-LegacyMetric 210 1
    $row=[ordered]@{
        step=$Step;open=[int]$window.Practice(210);items=[int]$window.Practice(211)
        current=[int]$window.Practice(212);position_nonzero=[int]$window.Practice(213)
        selected=[int]$window.Practice(214);phase=[int]$window.Practice(215)
        repeat=[int]$window.Practice(216);shuffle=[int]$window.Practice(217)
        speed=[int]$window.Practice(218);error=[int]$window.Practice(219)
        first=[int]$window.Practice(220);second=[int]$window.Practice(221)
        third=[int]$window.Practice(222);position=[int]$window.Practice(223)
        studio_state=$window.State();studio_notes=[int]$window.Practice(70)
        studio_frame=[int]$window.Practice(0);studio_audio=[int]$window.Practice(43)
        studio_link=[int]$window.Practice(286);studio_home=[int]$window.Practice(315)
        studio_source_sha256=(Read-LegacyStudioHash)
    }
    if($row.items -ne 2 -or $row.current -ne 0 -or $row.phase -ne 0 -or
       $row.first -ne 2 -or $row.second -ne 1 -or $row.third -ne 0 -or
       $row.position -ne 0 -or $row.studio_frame -ne 0 -or $row.studio_audio -ne 0 -or
       $row.studio_source_sha256 -cne $evidence.midi_sha256){
        throw "Legacy $Step did not install the explicit inactive queue in the real queue panel"
    }
    $evidence.legacy_recovery.queue_snapshots.Add($row)
}

function Test-LegacyRecoveryIsolated {
    $sourceCommit=$evidence.commit
    if($sourceCommit -isnot [string] -or -not [regex]::IsMatch($sourceCommit,'\A[0-9a-f]{40}\z')){
        throw 'Legacy proof requires the exact source SHA recorded by the main window host'
    }
    $root=Join-Path $profileRoot 'LegacyRecoveryProof'
    $companion=Join-Path (Split-Path -Parent $Exe) 'pianino-profile.exe'
    if(-not [IO.File]::Exists($companion)){throw 'Legacy proof requires the exact adjacent companion'}
    # check_window captures GITHUB_SHA once in the shared main receipt.
    Invoke-LegacyFixture @('create',$companion,$root,$OutputDir,$sourceCommit)
    $working=Join-Path $root 'Working'
    $profile=Join-Path $working 'PianinoStudio/NeonPreview'
    $music=Join-Path $profile 'Music'
    $control=Join-Path $root 'Control'
    $runs=$evidence.closed_runs.Count
    $keyProfile='F2,F3,F4'
    $proof=[ordered]@{
        schema='pianino.legacy-recovery.native.v1';synthetic_files=$true
        physical_input=$false;physical_sound=$false;physical_audio=$false;live_network=$false
        real_user_playlist=$false;autoplay=$false
        commit=$sourceCommit;owner_exe_sha256=$evidence.exe_sha256;bank_sha256=$evidence.bank_sha256
        midi_sha256=$evidence.midi_sha256
        companion_sha256=(Get-FileHash -LiteralPath $companion).Hash.ToLowerInvariant()
        snapshots=[Collections.Generic.List[object]]::new()
        queue_snapshots=[Collections.Generic.List[object]]::new()
        captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new()
        clean_exits=[Collections.Generic.List[object]]::new()
        source_and_archive_preserved=$false;distinct_ids_restored=$false
        stale_index_refused=$false;corrupt_archive_refused=$false
        mapped_file_overwrite_refused=$false;idempotent_restart_verified=$false
        unavailable_queue_refused=$false;explicit_queue_replacement_verified=$false
        stale_queue_refused=$false;confirmation_cancel_preserved=$false
        native_queue_no_autoplay=$false;passed=$false
    }
    $evidence['legacy_recovery']=$proof
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach($name in @($launch.Environment.Keys)){
        if($name.StartsWith('PIANINO_') -and $name -notin @('PIANINO_CLIENT_FRAME','PIANINO_DIRECT_CLIENT_FRAME')){
            [void]$launch.Environment.Remove($name)
        }
    }
    foreach($argument in @('--ci',$Bank,$Midi)){$launch.ArgumentList.Add($argument)}
    $launch.Environment['LOCALAPPDATA']=$working
    $launch.Environment['TEMP']=$control
    $launch.Environment['TMP']=$control
    $launch.Environment['PIANINO_LIBRARY_DIR']=$music
    $launch.Environment['PIANINO_RECOVERY_DIR']=Join-Path $control 'Versions'
    $launch.Environment['PIANINO_DIAGNOSTICS_DIR']=Join-Path $control 'Diagnostics'
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Legacy preserved profile startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Open-LegacyPane
        Wait-LegacySnapshot 'initial-trash' @{tab=0;rows=2;current=0;row_state=1;native_id=0;library_count=1}
        Invoke-LegacyFixture @('capture',$root,'opened')
        Save-LegacyFrame legacy-recovery-trash-initial
        $window.ClickSync(315,94)
        Wait-LegacySnapshot 'initial-queue-b' @{tab=1;rows=3;current=0;row_state=6;native_id=0}
        $window.Tap(0x28)
        Wait-LegacySnapshot 'initial-queue-missing' @{tab=1;current=1;row_state=5;native_id=0}
        $window.Tap(0x23)
        Wait-LegacySnapshot 'initial-queue-active' @{tab=1;current=2;row_state=2;native_id=1}
        $window.ClickSync(115,94)
        $window.ClickSync(58,177)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-stale-confirm' @{tab=0;phase=4;current=0;marked=1;confirmation=1}
        Invoke-LegacyFixture @('change-index',$root)
        Invoke-LegacyFixture @('capture',$root,'stale-index')
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-stale-refused' @{error=1;marked=1;confirmation=0;restore_actions=0;library_count=1}
        Invoke-LegacyFixture @('capture',$root,'stale-index-refused')
        Save-LegacyFrame legacy-recovery-stale-refused
        $proof.stale_index_refused=$true

        Refresh-LegacyPane 0 2 1
        $window.ClickSync(58,177)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-archive-confirm' @{phase=4;marked=1;confirmation=1;favorites=1}
        Invoke-LegacyFixture @('corrupt',$root,'archive')
        try {
            Invoke-LegacyFixture @('capture',$root,'corrupt-archive')
            Confirm-LegacyPlan
            Wait-LegacySnapshot 'restore-archive-refused' @{error=1;marked=1;confirmation=0;restore_actions=0}
            Invoke-LegacyFixture @('capture',$root,'corrupt-archive-refused')
            Save-LegacyFrame legacy-recovery-corrupt-refused
        } finally {Invoke-LegacyFixture @('restore',$root,'archive')}
        $proof.corrupt_archive_refused=$true
        Refresh-LegacyPane 0 2 1
        Invoke-LegacyFixture @('capture',$root,'archive-recovered')
        $window.ClickSync(58,177)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-b-confirm' @{phase=4;marked=1;confirmation=1}
        $window.ClickSync(95,472)
        Wait-LegacySnapshot 'restore-b-cancelled' @{marked=1;confirmation=0;restore_actions=0}
        Invoke-LegacyFixture @('capture',$root,'restore-cancelled')
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-b-reconfirmed' @{phase=4;marked=1;confirmation=1} -Unrecorded
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restored-b' @{
            current=0;marked=0;row_state=2;native_id=2;result=1;restore_actions=1;library_count=2
        }
        Invoke-LegacyFixture @('capture',$root,'restored-b')
        $window.ClickSync(58,225)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restored-c-confirm' @{
            phase=4;current=1;marked=1;row_state=1;native_id=0;confirmation=1;restore_actions=1
        }
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restored-bc' @{
            current=1;marked=0;row_state=2;native_id=3;result=1;restore_actions=2;library_count=3
        }
        Invoke-LegacyFixture @('capture',$root,'restored-bc')
        Set-PianinoClientSize 1280 720
        Save-LegacyFrame legacy-recovery-restored-distinct 1280 720
        Set-PianinoClientSize 880 520
        $proof.distinct_ids_restored=$true

        # A mapped file changes after confirmation. The old plan must neither
        # overwrite that file nor create a second B under a new native ID.
        $window.ClickSync(58,177)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-changed-confirm' @{
            phase=4;current=0;marked=1;row_state=2;native_id=2;confirmation=1;restore_actions=2
        }
        Invoke-LegacyFixture @('corrupt',$root,'wrapper')
        try {
            Invoke-LegacyFixture @('capture',$root,'changed-wrapper')
            Confirm-LegacyPlan
            Wait-LegacySnapshot 'restore-changed-refused' @{
                error=1;marked=1;confirmation=0;restore_actions=2;library_count=3
            }
            Invoke-LegacyFixture @('capture',$root,'changed-wrapper-refused')
        } finally {Invoke-LegacyFixture @('restore',$root,'wrapper')}
        $proof.mapped_file_overwrite_refused=$true
        Refresh-LegacyPane 0 2 3
        $window.ClickSync(58,177)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restore-idempotent-confirm' @{phase=4;marked=1;confirmation=1} -Unrecorded
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'restored-b-retry' @{
            current=0;marked=0;row_state=2;native_id=2;result=0;restore_actions=3;library_count=3
        }
        Invoke-LegacyFixture @('capture',$root,'retry-b')

        # Replace an actual one-item native queue, not an empty stand-in.
        Invoke-LegacyFixture @('seed-queue',$root,100)
        $window.ClickSync(315,94)
        Refresh-LegacyPane 1 3 3
        Wait-LegacySnapshot 'queue-existing-b' @{
            tab=1;current=0;row_state=2;native_id=2;queue_items=1;available_only=0
        }
        Invoke-LegacyFixture @('capture',$root,'queue-existing')
        $window.Tap(0x28)
        Wait-LegacySnapshot 'queue-existing-missing' @{tab=1;current=1;row_state=5;native_id=0;queue_items=1}
        $window.Tap(0x23)
        Wait-LegacySnapshot 'queue-existing-active' @{tab=1;current=2;row_state=2;native_id=1;queue_items=1}
        $window.Tap(0x24)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'queue-all-refused' @{
            tab=1;error=1;current=0;confirmation=0;queue_items=1;queue_actions=0;available_only=0
        }
        Invoke-LegacyFixture @('capture',$root,'queue-all-refused')
        Save-LegacyFrame legacy-recovery-queue-blocked
        $proof.unavailable_queue_refused=$true
        $window.ClickSync(452,472)
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'queue-available-confirm' @{tab=1;phase=4;available_only=1;confirmation=3;queue_items=1}
        $window.ClickSync(95,472)
        Wait-LegacySnapshot 'queue-confirm-cancelled' @{tab=1;available_only=1;confirmation=0;queue_items=1;queue_actions=0}
        Invoke-LegacyFixture @('capture',$root,'queue-cancelled')
        $proof.confirmation_cancel_preserved=$true
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'queue-stale-confirm' @{tab=1;phase=4;available_only=1;confirmation=3;queue_items=1}
        Invoke-LegacyFixture @('seed-queue',$root,95)
        Invoke-LegacyFixture @('capture',$root,'queue-stale')
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'queue-stale-refused' @{
            tab=1;error=1;available_only=1;confirmation=0;queue_items=1;queue_actions=0
        }
        Invoke-LegacyFixture @('capture',$root,'queue-stale-refused')
        $proof.stale_queue_refused=$true
        Refresh-LegacyPane 1 3 3
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'queue-retry-confirm' @{tab=1;phase=4;available_only=1;confirmation=3;queue_items=1}
        Save-LegacyFrame legacy-recovery-queue-confirm
        Confirm-LegacyPlan
        Wait-LegacySnapshot 'queue-applied' @{
            tab=1;available_only=1;confirmation=0;queue_items=2;result=2;queue_actions=1;restore_actions=3
        }
        Invoke-LegacyFixture @('capture',$root,'queue-applied')
        $proof.explicit_queue_replacement_verified=$true
        $window.Tap(27)
        Wait-LegacyMetric 600 0
        $window.Tap(27)
        Wait-LegacyMetric 261 0
        $window.ClickSync(760,32)
        Read-LegacyQueue 'activated'
        Set-PianinoClientSize 1280 720
        Save-LegacyFrame legacy-recovery-active-queue 1280 720
        Close-PianinoRun Ready
        $proof.clean_exits.Add([ordered]@{stage='edit';exit_code=$child.ExitCode})
    } finally {
        if(-not $child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}
        $child.Dispose()
    }

    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Legacy preserved profile restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Open-LegacyPane
        Wait-LegacySnapshot 'reopened-trash-b' @{
            tab=0;current=0;row_state=2;native_id=2;library_count=3;queue_items=2;restore_actions=0
        }
        $window.Tap(0x23)
        Wait-LegacySnapshot 'reopened-trash-c' @{tab=0;current=1;row_state=2;native_id=3;queue_items=2}
        $window.ClickSync(315,94)
        Wait-LegacySnapshot 'reopened-queue-b' @{tab=1;rows=3;current=0;row_state=2;native_id=2;queue_items=2}
        $window.Tap(0x28)
        Wait-LegacySnapshot 'reopened-queue-missing' @{tab=1;current=1;row_state=5;native_id=0;queue_items=2}
        $window.Tap(0x23)
        Wait-LegacySnapshot 'reopened-queue-active' @{tab=1;current=2;row_state=2;native_id=1;queue_items=2}
        Save-LegacyFrame legacy-recovery-reopened
        Invoke-LegacyFixture @('capture',$root,'reopened')
        $window.Tap(27)
        Wait-LegacyMetric 600 0
        $window.Tap(27)
        Wait-LegacyMetric 261 0
        $window.ClickSync(760,32)
        Read-LegacyQueue 'reopened'
        Close-PianinoRun Ready
        $proof.clean_exits.Add([ordered]@{stage='reopen';exit_code=$child.ExitCode})
    } finally {
        if(-not $child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}
        $child.Dispose()
    }
    if($evidence.closed_runs.Count-$runs -ne 2){throw 'Legacy proof missed a clean process exit'}
    Invoke-LegacyFixture @('capture',$root,'finished')
    Invoke-LegacyFixture @('pack',$root,$OutputDir)
    foreach($name in @('legacy-recovery-fixture.json','legacy-recovery-files.zip')){
        $proof.files.Add([ordered]@{file=$name;sha256=(Get-FileHash -LiteralPath (Join-Path $OutputDir $name)).Hash.ToLowerInvariant()})
    }
    $proof.source_and_archive_preserved=$true
    $proof.idempotent_restart_verified=$true
    $proof.native_queue_no_autoplay=$true
    $proof.passed=$true
    Write-Host "LEGACY_RECOVERY_NATIVE_PASS $($proof.snapshots.Count) observations, $($proof.queue_snapshots.Count) real queue observations, $($proof.captures.Count) PNG, 2 clean exits"
}
