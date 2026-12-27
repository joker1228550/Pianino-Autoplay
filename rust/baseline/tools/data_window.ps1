# T22 actual-window proof. Every file below belongs to this synthetic fixture.
# The UI invokes the real maintenance companion; no result is injected.
function Wait-DataMetric([string]$Step,[int]$Metric,[int]$Expected,[switch]$Shortcut,[int]$Index=0) {
    $deadline=$clock.ElapsedMilliseconds+10000
    do {
        $value=if($Shortcut){$window.Practice($Metric,$Index)}else{$window.Data($Metric)}
        if($value -eq $Expected){
            $evidence.data.checks.Add([ordered]@{
                step=$Step;metric=$Metric;index=$Index;value=$value;shortcut=[bool]$Shortcut
            })
            return
        }
        Start-Sleep -Milliseconds 16
    } while($clock.ElapsedMilliseconds -lt $deadline)
    try {
        $size=$window.Client()
        Save-PianinoFrame data-failure $window.State() $size[0] $size[1]
    } catch { Write-Warning "Data failure frame unavailable: $($_.Exception.Message)" }
    throw "Data $Step. Metric $Metric expected $Expected, observed $value."
}

function Get-DataHash([byte[]]$Bytes) {
    return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant()
}

function Get-DataFixtures([bool]$Stale=$false) {
    $settings='APP:USERDATA'
    $playlist='APP:USERDATA/PLAYLIST'
    $frame='pianino-cache-scope-1'+[char]10+('{0}:{1}{2}:{3}' -f $settings.Length,$settings,$playlist.Length,$playlist)
    $scope=(Get-DataHash ([Text.Encoding]::ASCII.GetBytes($frame))).Substring(0,32)
    $area="Cache/profiles/$scope"
    $files=[ordered]@{}
    $files["$area/catalog/.pianino-cache.lock"]=[byte[]]@()
    $files["$area/covers/.pianino-cache.lock"]=[byte[]]@()
    $eligible=[Collections.Generic.List[string]]::new()
    foreach($page in @(1,2)){
        $query="https://onlinesequencer.net/sequences?search=fixture&sort=1&date=1&type=1&page=$page"
        $name="$area/catalog/$(Get-DataHash ([Text.Encoding]::ASCII.GetBytes($query))).page.json"
        $ticks=if($Stale -and $page -eq 1){2}else{1}
        $body='{"Version":1,"QueryUrl":"'+$query+'","SavedUtcTicks":'+$ticks+
            ',"Page":{"Page":'+$page+',"HasMore":false,"Items":['+
            '{"Id":17,"Title":"Fixture","Author":"Owner","CoverUrl":null,'+
            '"Duration":"","Notes":0,"Plays":12,"Downloads":3,"HasDuration":false,'+
            '"HasNotes":false,"HasPlays":true,"HasDownloads":true}]}}'
        $files[$name]=[Text.Encoding]::ASCII.GetBytes($body)
        $eligible.Add($name)
    }
    $image=[Convert]::FromBase64String('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7')
    $cover="$area/covers/auto-$('a'*64)-$((Get-DataHash $image).Substring(0,16)).image"
    $files[$cover]=$image
    $eligible.Add($cover)
    $midi=[Convert]::FromHexString('4d546864000000060000000100604d54726b0000000400ff2f00')
    $files['UserData/playlist/keep.mid']=$midi
    $files['UserData/workspace/original-midi/source.mid']=$midi
    $files['UserData/neon-ui3180.json']=[Text.Encoding]::ASCII.GetBytes('{"ForeignPanel":{"keep":[1,true,"sentinel"]}}'+[char]10)
    $files['models/protected.model']=[Text.Encoding]::ASCII.GetBytes('T22-protected-model'+[char]0+[char]1)
    $files["$area/catalog/unknown.cache"]=[Text.Encoding]::ASCII.GetBytes('T22-unknown-cache'+[char]10)
    $files["$area/catalog/$('c'*64).page.json"]=[Text.Encoding]::ASCII.GetBytes('{"Version":99,"untrusted":true}'+[char]10)
    $files["$area/covers/user-$('d'*64).image"]=$image
    $files['Cache/profiles/other/catalog/keep.page.json']=[Text.Encoding]::ASCII.GetBytes('T22-other-profile'+[char]10)
    $logical=0
    foreach($name in $eligible){$logical+=$files[$name].Length}
    $total=0
    foreach($body in $files.Values){$total+=$body.Length}
    return [pscustomobject]@{files=$files;eligible=$eligible.ToArray();logical_bytes=$logical;total_bytes=$total}
}

function Assert-DataTree([string]$Root,$Expected) {
    $actual=@([IO.Directory]::EnumerateFiles($Root,'*',[IO.SearchOption]::AllDirectories))
    if($actual.Count -ne $Expected.Count){throw "Data fixture file count differs: $($actual.Count) versus $($Expected.Count)"}
    foreach($name in $Expected.Keys){
        $path=Join-Path $Root $name
        if(-not [IO.File]::Exists($path)){throw "Data fixture lost an expected file: $name"}
        $body=[IO.File]::ReadAllBytes($path)
        if($body.Length -ne $Expected[$name].Length -or
            (Get-DataHash $body) -cne (Get-DataHash $Expected[$name])){
            throw "Data fixture changed unexpected bytes: $name"
        }
    }
}

function Save-DataInventory([string]$Root,[string]$Stage,$Expected) {
    Assert-DataTree $Root $Expected
    $paths=[string[]]@($Expected.Keys)
    [Array]::Sort($paths,[StringComparer]::Ordinal)
    $rows=[Collections.Generic.List[object]]::new()
    foreach($name in $paths){
        $body=[IO.File]::ReadAllBytes((Join-Path $Root $name))
        $rows.Add([ordered]@{path=$name;length=$body.Length;sha256=(Get-DataHash $body)})
    }
    $payload=[ordered]@{schema='pianino.data.fixture.v1';stage=$Stage;files=@($rows.ToArray())}
    $name="data-fixture-$Stage.json"
    $path=Join-Path $OutputDir $name
    [IO.File]::WriteAllText($path,($payload | ConvertTo-Json -Depth 8)+[char]10,[Text.UTF8Encoding]::new($false))
    $evidence.data.inventories.Add([ordered]@{file=$name;sha256=(Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()})
}

function Save-DataFrame([string]$Name,[int]$Width,[int]$Height) {
    Save-PianinoFrame $Name Ready $Width $Height
    $evidence.data.captures.Add((Get-PianinoCaptureReceipt $Name))
}

function Test-DataIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Data')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Profile')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $control=[IO.Directory]::CreateDirectory((Join-Path $root 'Control')).FullName
    $installation=[IO.Directory]::CreateDirectory((Join-Path $root 'Installation')).FullName
    $fixture=Get-DataFixtures
    foreach($name in $fixture.files.Keys){
        $path=Join-Path $installation $name
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
        [IO.File]::WriteAllBytes($path,$fixture.files[$name])
    }
    $native=Join-Path $local 'PianinoStudio/NeonPreview'
    $shortcutProfile=Join-Path $native 'shortcuts.v1'
    if([IO.File]::Exists($shortcutProfile)){throw 'Data proof requires an unassigned private shortcut profile'}
    $sentinel=Join-Path $native 'Music/keep.mid'
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $sentinel))
    [IO.File]::WriteAllBytes($sentinel,$fixture.files['UserData/playlist/keep.mid'])
    $sentinelHash=(Get-FileHash -LiteralPath $sentinel).Hash.ToLowerInvariant()
    $companion=Join-Path (Split-Path -Parent $Exe) 'pianino-profile.exe'
    if(-not [IO.File]::Exists($companion)){throw 'Data proof needs the exact adjacent maintenance companion'}
    $beforeRuns=$evidence.closed_runs.Count
    $keyProfile='F2,F3,F4'
    $proof=[ordered]@{
        schema='pianino.data.native.v1';synthetic_files=$true
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        allocation='not-measured';snapshot='non-atomic'
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        inventories=[Collections.Generic.List[object]]::new()
        owner_exe_sha256=(Get-FileHash -LiteralPath $Exe).Hash.ToLowerInvariant()
        companion_sha256=(Get-FileHash -LiteralPath $companion).Hash.ToLowerInvariant()
        native_sentinel_sha256=$sentinelHash;native_profile_read_only=$false;protected_files_preserved=$false
        confirmation_cancel_preserved=$false;repeated_primary_preserved=$false
        stale_plan_refused=$false;only_selected_cache_removed=$false;shortcut_profile_untouched=$false
        locked_candidate_preserved=$false;partial_result_verified=$false;fresh_retry_verified=$false
        clean_exits=0;passed=$false
    }
    $evidence['data']=$proof
    Save-DataInventory $installation before $fixture.files
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach($arg in @('--ci',$Bank,$Midi)){$launch.ArgumentList.Add($arg)}
    $launch.Environment['LOCALAPPDATA']=$local
    $launch.Environment['TEMP']=$control
    $launch.Environment['TMP']=$control
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_DATA_LEGACY_ROOT']=$installation
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Data isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Click-PianinoStudioAction 'studio.controls'
        Wait-DataMetric 'Data shortcut editor opened' 120 1 -Shortcut
        Wait-DataMetric 'Data append-only command catalog' 127 73 -Shortcut
        $window.ClickSync(590,90)
        $window.TypeScore('данные')
        Wait-DataMetric 'Data search finds one command' 132 1 -Shortcut
        Wait-DataMetric 'Data search reveals its group' 134 13 -Shortcut
        $window.Tap(13)
        Wait-DataMetric 'Data search does not capture a binding' 124 -1 -Shortcut
        Wait-DataMetric 'Data command remains unassigned' 126 0 -Shortcut -Index 72
        Wait-DataMetric 'Data search does not open maintenance' 0 0
        $window.ClickSync(380,225)
        Wait-DataMetric 'Data explicit Open button opens panel' 0 1
        Wait-DataMetric 'Data preserves the shortcut editor for Back' 120 1 -Shortcut
        Wait-DataMetric 'Data starts without a selected scope' 1 0
        Wait-DataMetric 'Data starts without pages selected' 4 0
        Wait-DataMetric 'Data starts without covers selected' 5 0
        Wait-DataMetric 'Data starts without a plan' 6 0
        Wait-DataMetric 'Data requires an explicit scope before Calculate' 36 0
        Wait-DataMetric 'Data unmeasured removal is unknown' 18 -1
        Save-DataFrame data-initial-compact 880 520
        $window.ClickSync(157,95)
        Wait-DataMetric 'Data native scope chosen explicitly' 1 1
        Wait-DataMetric 'Data native scope choice does not start a scan' 35 0
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data native readonly inventory completes' 35 1
        Wait-DataMetric 'Data native readonly worker has exited' 3 0
        Wait-DataMetric 'Data native inventory is complete' 13 1
        Wait-DataMetric 'Data native inventory creates no cleanup plan' 6 0
        Wait-DataMetric 'Data native inventory offers no confirmation' 37 0
        if((Get-FileHash -LiteralPath $sentinel).Hash.ToLowerInvariant() -cne $sentinelHash){
            throw 'Data native readonly view changed its protected MIDI sentinel'
        }
        $proof.native_profile_read_only=$true
        Save-DataFrame data-native-compact 880 520
        $window.ClickSync(468,95)
        Wait-DataMetric 'Data legacy scope chosen explicitly' 1 2
        Wait-DataMetric 'Data scope change clears pages selection' 4 0
        Wait-DataMetric 'Data scope change clears covers selection' 5 0
        Wait-DataMetric 'Data scope change clears old inventory' 35 0
        $window.ClickSync(150,190)
        $window.TypeScore('обложки')
        Wait-DataMetric 'Data category search filters actual rows' 30 1
        $window.TypeScore([string]::new([char]8,7))
        Wait-DataMetric 'Data category search can be cleared' 30 2
        $window.ClickSync(160,254)
        Wait-DataMetric 'Data pages selected explicitly' 4 1
        $window.ClickSync(160,282)
        Wait-DataMetric 'Data covers selected explicitly' 5 1
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data first plan is ready for review' 2 2
        Wait-DataMetric 'Data legacy inventory counts exact fixture files' 8 $fixture.files.Count
        Wait-DataMetric 'Data legacy inventory counts logical fixture bytes' 9 $fixture.total_bytes
        Wait-DataMetric 'Data plan includes only three allowed cache files' 14 3
        Wait-DataMetric 'Data plan records exact logical candidate bytes' 15 $fixture.logical_bytes
        Wait-DataMetric 'Data plan skips unknown invalid and user-owned cache' 16 3
        Wait-DataMetric 'Data first review has no measured removal' 18 -1
        Assert-DataTree $installation $fixture.files
        Save-DataFrame data-review-compact 880 520
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data review enters a separate confirmation' 2 3
        Wait-DataMetric 'Data old primary is disabled during confirmation' 36 0
        Wait-DataMetric 'Data distinct confirmation is enabled' 37 1
        Wait-DataMetric 'Data confirmation initially focuses Cancel' 32 8
        Save-DataFrame data-confirm-compact 880 520
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data repeated old primary keeps confirmation pending' 2 3
        Wait-DataMetric 'Data repeated old primary starts no worker' 3 0
        Assert-DataTree $installation $fixture.files
        $proof.repeated_primary_preserved=$true
        $window.Tap(13)
        Wait-DataMetric 'Data repeated Enter cancels instead of deleting' 2 2
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data confirmation can be reopened' 2 3
        $window.ClickSync(266,481)
        Wait-DataMetric 'Data explicit Cancel returns to unchanged review' 2 2
        Assert-DataTree $installation $fixture.files
        $proof.confirmation_cancel_preserved=$true
        $window.ClickSync(160,282)
        Wait-DataMetric 'Data selection change invalidates the old plan' 6 0
        Wait-DataMetric 'Data selection change clears the confirmation' 37 0
        $window.ClickSync(160,282)
        Wait-DataMetric 'Data covers can be selected again' 5 1
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data revised selection receives a fresh plan' 2 2
        # Change a valid candidate after review. No filesystem mutation is
        # authorized by the old digest, even after a separate Confirm click.
        $stale=Get-DataFixtures $true
        $changed=$stale.eligible[0]
        [IO.File]::WriteAllBytes((Join-Path $installation $changed),$stale.files[$changed])
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data stale plan still requires separate confirmation' 2 3
        $window.ClickSync(474,481)
        Wait-DataMetric 'Data changed cache makes the companion refuse the plan' 2 6
        Wait-DataMetric 'Data refused writer has exited' 3 0
        Wait-DataMetric 'Data refusal consumes the stale plan' 6 0
        Wait-DataMetric 'Data refusal does not invent a measured result' 17 0
        Wait-DataMetric 'Data refusal keeps removed files unknown' 18 -1
        Wait-DataMetric 'Data refusal is visible to the user' 26 1
        Save-DataInventory $installation stale $stale.files
        $proof.stale_plan_refused=$true
        Save-DataFrame data-stale-refused 880 520
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data changed cache can be recalculated' 2 2
        Wait-DataMetric 'Data recalculated plan has three eligible files' 14 3
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data recalculated plan requires new confirmation' 2 3
        $window.ClickSync(474,481)
        Wait-DataMetric 'Data explicit confirmation completes actual cleanup' 2 5
        Wait-DataMetric 'Data successful writer has exited' 3 0
        Wait-DataMetric 'Data cleanup has a measured companion result' 17 2
        Wait-DataMetric 'Data cleanup removes exactly three cache files' 18 3
        Wait-DataMetric 'Data cleanup reports exact logical bytes' 19 $fixture.logical_bytes
        Wait-DataMetric 'Data result retains the three preflight skips' 20 3
        Wait-DataMetric 'Data result has no changed-or-in-use skips' 21 0
        Wait-DataMetric 'Data result has no removal errors' 22 0
        Wait-DataMetric 'Data result has no unprocessed candidates' 23 0
        Wait-DataMetric 'Data successful cleanup was not cancelled' 24 0
        Wait-DataMetric 'Data successful cleanup was not interrupted' 25 0
        Wait-DataMetric 'Data successful cleanup consumes its confirmation' 37 0
        $after=[ordered]@{}
        foreach($name in $stale.files.Keys){
            if($name -notin $stale.eligible){$after[$name]=$stale.files[$name]}
        }
        Save-DataInventory $installation after $after
        if((Get-FileHash -LiteralPath $sentinel).Hash.ToLowerInvariant() -cne $sentinelHash){
            throw 'Data legacy cleanup changed the separate native sentinel'
        }
        $proof.protected_files_preserved=$true
        $proof.only_selected_cache_removed=$true
        Set-PianinoClientSize 1280 720
        Save-DataFrame data-result-wide 1280 720
        Set-PianinoClientSize 880 520
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data post-cleanup inventory is ready' 2 2
        Wait-DataMetric 'Data post-cleanup plan contains no candidates' 14 0
        Wait-DataMetric 'Data post-cleanup plan contains no candidate bytes' 15 0
        Wait-DataMetric 'Data post-cleanup plan retains protected skips' 16 3
        Wait-DataMetric 'Data empty plan cannot be confirmed' 37 0
        Assert-DataTree $installation $after
        # A read-shared handle leaves preflight identity and bytes readable,
        # but prevents the real backend's exclusive DELETE handle. This
        # exercises partial application without a timing hook or fake reply.
        foreach($name in $stale.eligible){
            [IO.File]::WriteAllBytes((Join-Path $installation $name),$stale.files[$name])
        }
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data partial scenario receives a fresh three-file plan' 2 2
        Wait-DataMetric 'Data partial plan includes all three readable candidates' 14 3
        $cover=$stale.eligible[2]
        $coverBytes=$stale.files[$cover].Length
        $locked=[IO.File]::Open((Join-Path $installation $cover),[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
        try {
            $window.ClickSync(727,481)
            Wait-DataMetric 'Data partial cleanup requires its own confirmation' 2 3
            $window.ClickSync(474,481)
            Wait-DataMetric 'Data locked candidate returns an actual partial result' 2 5
            Wait-DataMetric 'Data partial writer has exited' 3 0
            Wait-DataMetric 'Data partial result is measured' 17 2
            Wait-DataMetric 'Data partial cleanup removes only the two pages' 18 2
            Wait-DataMetric 'Data partial cleanup reports only page bytes' 19 ($fixture.logical_bytes-$coverBytes)
            Wait-DataMetric 'Data partial result retains protected preflight skips' 20 3
            Wait-DataMetric 'Data partial result reports the one locked candidate' 21 1
            Wait-DataMetric 'Data partial result has no deletion errors' 22 0
            Wait-DataMetric 'Data partial result has no unprocessed candidates' 23 0
            Wait-DataMetric 'Data partial result does not invent cancellation' 24 0
            Wait-DataMetric 'Data partial result does not invent interruption' 25 0
            Wait-DataMetric 'Data partial result consumes its confirmation' 37 0
            $partial=[ordered]@{}
            foreach($name in $stale.files.Keys){
                if($name -notin $stale.eligible -or $name -eq $cover){$partial[$name]=$stale.files[$name]}
            }
            Save-DataInventory $installation partial $partial
            $proof.locked_candidate_preserved=$true
            $proof.partial_result_verified=$true
            Save-DataFrame data-partial-compact 880 520
        } finally {
            $locked.Dispose()
        }
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data retry requires a new inventory after releasing the lock' 2 2
        Wait-DataMetric 'Data retry plan contains only the remaining cover' 14 1
        Wait-DataMetric 'Data retry plan contains only the remaining cover bytes' 15 $coverBytes
        $window.ClickSync(727,481)
        Wait-DataMetric 'Data retry requires a new separate confirmation' 2 3
        $window.ClickSync(474,481)
        Wait-DataMetric 'Data retry completes through the real companion' 2 5
        Wait-DataMetric 'Data retry worker has exited' 3 0
        Wait-DataMetric 'Data retry removes exactly the remaining cover' 18 1
        Wait-DataMetric 'Data retry reports exactly the remaining cover bytes' 19 $coverBytes
        Wait-DataMetric 'Data retry no longer has an in-use skip' 21 0
        Wait-DataMetric 'Data retry has no removal error' 22 0
        Wait-DataMetric 'Data retry has no unprocessed files' 23 0
        Wait-DataMetric 'Data retry consumes its confirmation' 37 0
        Save-DataInventory $installation retried $after
        $proof.fresh_retry_verified=$true
        $window.ClickSync(100,481)
        Wait-DataMetric 'Data Back closes the idle maintenance panel' 0 0
        Wait-DataMetric 'Data Back returns to the same shortcut group' 134 13 -Shortcut
        $window.Tap(27)
        Wait-DataMetric 'Data shortcut editor closes without saving a binding' 120 0 -Shortcut
        Close-PianinoRun Ready
        if([IO.File]::Exists($shortcutProfile)){throw 'Data navigation unexpectedly saved a shortcut profile'}
        $proof.shortcut_profile_untouched=$true
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 1){throw 'Data proof did not complete one clean owner exit'}
        if((Get-FileHash -LiteralPath $companion).Hash.ToLowerInvariant() -cne $proof.companion_sha256){
            throw 'Data companion changed during the native proof'
        }
        if((Get-FileHash -LiteralPath $Exe).Hash.ToLowerInvariant() -cne $proof.owner_exe_sha256){
            throw 'Data owner executable changed during the native proof'
        }
        $proof.passed=$true
        Write-Host "DATA_WINDOW_PASS $($proof.checks.Count) native checks, $($proof.captures.Count) main-window frames, three synthetic cache removals plus a locked-candidate retry; logical bytes only"
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'Data owner unavailable during cleanup'}}
                if(!$child.WaitForExit(5000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
    }
}
