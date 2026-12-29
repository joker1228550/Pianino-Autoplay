# T16 catalog proof. All searches use bounded local fixtures; all queue writes
# belong to a new private copy. Window messages target our --ci child only.
function Wait-CatalogMetric([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+5000
    do {
        $value=$window.Catalog($Metric)
        if($value -eq $Expected){
            $evidence.catalog.checks.Add([ordered]@{step=$Step;metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog $Step. Metric $Metric expected $Expected, observed $value."
}

function Invoke-CatalogAction([int]$Operation) {
    if($window.CatalogEvent($Operation) -ne 1){throw "Catalog action $Operation was refused"}
}

function Save-CatalogFrame([string]$Name,[int]$Width=880,[int]$Height=520) {
    $size=$window.Client()
    if($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -ne 96 -or $window.State() -ne 'Ready'){
        throw "Unexpected catalog geometry or player state before $Name"
    }
    # The existing helper compares every RGB pixel with the submitted owner
    # DIB from the same message. No desktop or other process is captured.
    $bitmap=Get-PianinoBitmap $window $Width $Height $Name -Direct
    try {
        $rect=[Drawing.Rectangle]::new(0,0,$Width,$Height)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {
            $colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,$Width,$Height)
        } finally {$bitmap.UnlockBits($data)}
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){throw "Blank catalog frame: $Name"}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate catalog frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $evidence.catalog.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Assert-CatalogBytes([string]$Path,[byte[]]$Expected,[string]$Reason) {
    $actual=[IO.File]::ReadAllBytes($Path)
    if($actual.Length -ne $Expected.Length){throw $Reason}
    for($i=0;$i -lt $Expected.Length;$i++){
        if($actual[$i] -ne $Expected[$i]){throw $Reason}
    }
}

function Save-CatalogFile([string]$Path,[string]$Name) {
    $dest=Join-Path $OutputDir $Name
    [IO.File]::Copy($Path,$dest)
    $evidence.catalog.files.Add([ordered]@{
        file=$Name;sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()
    })
}

function Confirm-CatalogCloseRefusal([string]$Case,[string]$Queue,[byte[]]$Expected) {
    Assert-CatalogBytes $Queue $Expected 'Catalog queue changed before the close warning'
    $ownedProcess=$child.Id
    $ownedWindow=$window.WindowHandle.ToInt64()
    $folder=Join-Path $OutputDir "catalog-close-$Case"
    python -B "$PSScriptRoot/catalog_close_window.py" --exe $Exe --pid $ownedProcess --hwnd $ownedWindow --queue $Queue --output $folder --commit $evidence.commit --case $Case --source-sha256 $evidence.midi_sha256 --notes $evidence.catalog.document.initial_notes
    if($LASTEXITCODE -ne 0){throw "Catalog $Case close warning was not observed on its live owned window"}
    $child.Refresh()
    if($child.HasExited -or $child.Id -ne $ownedProcess -or $window.WindowHandle.ToInt64() -ne $ownedWindow -or $window.State() -ne 'Ready'){
        throw 'Catalog close warning lost its original ready owner'
    }
    Assert-CatalogBytes $Queue $Expected 'Catalog close warning changed the saved queue'
    $receipt=Join-Path $folder 'check.json'
    $evidence.catalog.close_refusals.Add([ordered]@{
        case=$Case;file="catalog-close-$Case/check.json"
        bytes=([IO.FileInfo]::new($receipt)).Length
        sha256=(Get-FileHash -LiteralPath $receipt).Hash.ToLowerInvariant()
        second_close_pid=$ownedProcess;second_close_exit_code=$null
    })
}

function Test-CatalogIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'CatalogProof')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Local')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $catalogProfile=[IO.Directory]::CreateDirectory((Join-Path $root 'NeonPreview')).FullName
    $source=[IO.Directory]::CreateDirectory((Join-Path $root 'Legacy')).FullName
    $fetch=[IO.Directory]::CreateDirectory((Join-Path $root 'Fetch')).FullName
    $fetchSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_fetch/fixtures')).ProviderPath
    foreach($name in 'online-sequencer.html','virtual-piano.json'){
        [IO.File]::Copy((Join-Path $fetchSource $name),(Join-Path $fetch $name))
    }
    $sourceQueue=Join-Path $source 'catalog-download-queue.json'
    $sourceBackup="$sourceQueue.bak"
    [IO.File]::Copy((Join-Path $PSScriptRoot 'catalog_fixture.json'),$sourceQueue)
    [IO.File]::Copy((Join-Path $PSScriptRoot 'catalog_fixture_backup.json'),$sourceBackup)
    $sourceBytes=[IO.File]::ReadAllBytes($sourceQueue)
    $backupBytes=[IO.File]::ReadAllBytes($sourceBackup)
    $queue=Join-Path $catalogProfile 'Catalog/catalog-download-queue.json'
    $corrupt=[Text.Encoding]::ASCII.GetBytes('{"Version":1,"Jobs":')
    $beforeRuns=$evidence.closed_runs.Count
    $proof=[ordered]@{
        schema='pianino.catalog.native.v1';fixture_search=$true
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        live_network_verified=$false;download_execution_verified=$false
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new()
        close_refusals=[Collections.Generic.List[object]]::new()
        source_and_backup_preserved=$false;queue_no_autostart=$false
        queue_copy_recovered=$false;queue_cancel_retry_clear=$false
        duplicate_import_refused=$false;stale_write_refused=$false;corrupt_primary_preserved=$false
        search_history_restarted=$false;source_views_restored=$false;document_preserved=$false
        fresh_cache_navigation=$false;cache_fixture_restored=$false
        clean_exits=0;passed=$false
    }
    $evidence['catalog']=$proof
    Save-CatalogFile $sourceQueue 'catalog-source-queue.json'
    Save-CatalogFile $sourceBackup 'catalog-source-backup.json'
    Save-CatalogFile (Join-Path $fetch 'online-sequencer.html') 'catalog-online-sequencer.html'
    Save-CatalogFile (Join-Path $fetch 'virtual-piano.json') 'catalog-virtual-piano.json'
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach($arg in @('--ci',$Bank,$Midi)){$launch.ArgumentList.Add($arg)}
    $launch.Environment['LOCALAPPDATA']=$local
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $launch.Environment['PIANINO_CATALOG_FIXTURE']=$fetch
    $launch.Environment['PIANINO_CATALOG_PROFILE']=$catalogProfile
    $launch.Environment['PIANINO_CATALOG_QUEUE_SOURCE']=$source
    # An inherited offline toggle must not replace the explicitly local fixture.
    [void]$launch.Environment.Remove('PIANINO_CATALOG_OFFLINE')
    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $proof['document']=[ordered]@{
            initial_notes=$window.Practice(70);initial_position=$window.Practice(0);initial_audio=$window.Practice(43)
        }
        Wait-CatalogMetric 'Catalog closed at startup' 0 0
        Invoke-CatalogAction 0
        Wait-CatalogMetric 'Catalog opens explicitly' 0 1
        Wait-CatalogMetric 'Catalog source tab' 1 0
        Wait-CatalogMetric 'Catalog eight sources' 2 8
        Wait-CatalogMetric 'Catalog opening performs no search' 3 0
        Wait-CatalogMetric 'Catalog empty history' 5 0
        Save-CatalogFrame 'catalog-sources'
        Invoke-CatalogAction 5
        Wait-CatalogMetric 'Catalog MIDI format' 17 1
        Wait-CatalogMetric 'Catalog six MIDI sources' 2 6
        Invoke-CatalogAction 5
        Wait-CatalogMetric 'Catalog two text sources' 2 2
        Invoke-CatalogAction 5
        Wait-CatalogMetric 'Catalog one PDF source' 2 1
        Invoke-CatalogAction 9
        Wait-CatalogMetric 'Catalog source Reset restores all formats' 17 0
        Invoke-CatalogAction 19
        $window.TypeScore('Virtual Piano')
        Wait-CatalogMetric 'Catalog directory text filter' 2 1
        $window.TypeScore([string]::new([char]8,13))
        Wait-CatalogMetric 'Catalog clearing directory filter' 2 8
        Invoke-CatalogAction 100
        Invoke-CatalogAction 18
        Wait-CatalogMetric 'Catalog directory opens native search' 1 1
        Wait-CatalogMetric 'Catalog Online Sequencer source' 6 0
        Wait-CatalogMetric 'Catalog search initially has no page' 16 0
        $window.TypeScore('fixture')
        Wait-CatalogMetric 'Catalog query accepts characters' 11 7
        Invoke-CatalogAction 20
        Invoke-CatalogAction 21
        Invoke-CatalogAction 22
        Wait-CatalogMetric 'Catalog sort changes' 7 2
        Wait-CatalogMetric 'Catalog period changes' 8 1
        Wait-CatalogMetric 'Catalog author filter changes' 9 1
        Invoke-CatalogAction 9
        Wait-CatalogMetric 'Catalog Reset keeps query text' 11 7
        Wait-CatalogMetric 'Catalog Reset restores sort' 7 1
        Wait-CatalogMetric 'Catalog Reset restores period' 8 4
        Wait-CatalogMetric 'Catalog Reset restores author filter' 9 3
        Invoke-CatalogAction 6
        Wait-CatalogMetric 'Catalog OS request finishes' 3 0
        Wait-CatalogMetric 'Catalog OS fixture has two rows' 2 2
        Wait-CatalogMetric 'Catalog OS success is not an error' 4 0
        Wait-CatalogMetric 'Catalog OS creates one history entry' 5 1
        Wait-CatalogMetric 'Catalog OS page is present' 16 1
        Save-CatalogFrame 'catalog-search'
        Invoke-CatalogAction 101
        Wait-CatalogMetric 'Catalog selects second OS result' 12 1
        Invoke-CatalogAction 8
        Wait-CatalogMetric 'Catalog switches to Virtual Piano' 6 6
        Wait-CatalogMetric 'Catalog source has independent query' 11 0
        Wait-CatalogMetric 'Catalog source switch does not search' 3 0
        Wait-CatalogMetric 'Catalog source has independent result page' 16 0
        Invoke-CatalogAction 19
        $window.TypeScore('fixture')
        Invoke-CatalogAction 6
        Wait-CatalogMetric 'Catalog VP request finishes' 3 0
        Wait-CatalogMetric 'Catalog VP fixture has two rows' 2 2
        Wait-CatalogMetric 'Catalog VP success is not an error' 4 0
        Wait-CatalogMetric 'Catalog two distinct source queries in history' 5 2
        Save-CatalogFrame 'catalog-virtual-piano'
        Invoke-CatalogAction 101
        Invoke-CatalogAction 8
        Wait-CatalogMetric 'Catalog restores OS source' 6 0
        Wait-CatalogMetric 'Catalog restores OS query' 11 7
        Wait-CatalogMetric 'Catalog restores OS period' 8 4
        Wait-CatalogMetric 'Catalog restores OS author filter' 9 3
        Wait-CatalogMetric 'Catalog restores selected OS row' 12 1
        Wait-CatalogMetric 'Catalog restores OS results without request' 3 0
        $proof.source_views_restored=$true
        Invoke-CatalogAction 10
        Wait-CatalogMetric 'Catalog Next request finishes' 3 0
        Wait-CatalogMetric 'Catalog Next opens page two' 10 2
        Wait-CatalogMetric 'Catalog pages share one history query' 5 2
        Invoke-CatalogAction 10
        Wait-CatalogMetric 'Catalog last page rejects another Next' 10 2
        # The accepted page is still fresh. Remove only our private fixture
        # from the fetch path: a redundant request would now fail with Offline.
        # Preserve and restore the exact original bytes even if a check fails.
        $cacheFixture=Join-Path $fetch 'online-sequencer.html'
        $cacheHeld=Join-Path $fetch 'online-sequencer-cache-held.html'
        $cacheBytes=[IO.File]::ReadAllBytes($cacheFixture)
        [IO.File]::Move($cacheFixture,$cacheHeld)
        try {
            if([IO.File]::Exists($cacheFixture)){throw 'Catalog cache fixture was not removed from the fetch path'}
            Assert-CatalogBytes $cacheHeld $cacheBytes 'Moving the catalog cache fixture changed its bytes'
            Invoke-CatalogAction 11
            Wait-CatalogMetric 'Catalog Previous request finishes' 3 0
            Wait-CatalogMetric 'Catalog Previous restores page one' 10 1
            Wait-CatalogMetric 'Catalog Previous restores two rows without fetch fixture' 2 2
            Wait-CatalogMetric 'Catalog Previous restores selected row without fetch fixture' 12 1
            Wait-CatalogMetric 'Catalog Previous restores top row without fetch fixture' 13 0
            Wait-CatalogMetric 'Catalog Previous succeeds without fetch fixture' 4 0
            if([IO.File]::Exists($cacheFixture)){throw 'Catalog cache navigation recreated the fetch fixture'}
            $proof.fresh_cache_navigation=$true
        } finally {
            [IO.File]::Move($cacheHeld,$cacheFixture)
        }
        Assert-CatalogBytes $cacheFixture $cacheBytes 'Catalog cache fixture was not restored exactly'
        $proof.cache_fixture_restored=$true
        Invoke-CatalogAction 6
        Invoke-CatalogAction 7
        Wait-CatalogMetric 'Catalog Cancel leaves no pending request' 3 0
        Wait-CatalogMetric 'Catalog Cancel retains the accepted page' 16 1
        Wait-CatalogMetric 'Catalog Cancel retains accepted rows' 2 2
        Invoke-CatalogAction 3
        Wait-CatalogMetric 'Catalog history tab opens' 1 2
        Wait-CatalogMetric 'Catalog history shows both sources' 2 2
        Set-PianinoClientSize 1040 640
        Save-CatalogFrame 'catalog-history-wide' 1040 640
        Set-PianinoClientSize 880 520
        Invoke-CatalogAction 101
        Invoke-CatalogAction 6
        Wait-CatalogMetric 'Catalog history opens its exact query' 1 1
        Wait-CatalogMetric 'Catalog history restores Virtual Piano source' 6 6
        Wait-CatalogMetric 'Catalog history request finishes' 3 0
        Wait-CatalogMetric 'Catalog history query remains deduplicated' 5 2
        # This malformed local response proves that markup failures remain
        # errors instead of being displayed as a successful empty page.
        [IO.File]::WriteAllText((Join-Path $fetch 'virtual-piano.json'),'{}',[Text.UTF8Encoding]::new($false))
        Invoke-CatalogAction 19
        $window.TypeScore([string]::new([char]8,7))
        $window.TypeScore('broken')
        Invoke-CatalogAction 6
        Wait-CatalogMetric 'Catalog malformed response finishes' 3 0
        Wait-CatalogMetric 'Catalog malformed response is visible error' 4 1
        Wait-CatalogMetric 'Catalog malformed response has typed failure' 18 1
        Wait-CatalogMetric 'Catalog malformed response is not an empty success' 16 0
        Save-CatalogFrame 'catalog-search-refused'
        [IO.File]::Copy((Join-Path $fetchSource 'virtual-piano.json'),(Join-Path $fetch 'virtual-piano.json'),$true)
        Invoke-CatalogAction 19
        $window.TypeScore([string]::new([char]8,6))
        $window.TypeScore('fixture')
        Invoke-CatalogAction 6
        Wait-CatalogMetric 'Catalog explicit retry finishes' 3 0
        Wait-CatalogMetric 'Catalog explicit retry clears error' 4 0
        Wait-CatalogMetric 'Catalog explicit retry restores rows' 2 2
        Wait-CatalogMetric 'Catalog search history records three queries' 5 3
        Invoke-CatalogAction 4
        Wait-CatalogMetric 'Catalog empty queue read finishes' 14 0
        Wait-CatalogMetric 'Catalog queue starts empty' 2 0
        if([IO.Directory]::Exists((Split-Path -Parent $queue))){throw 'Opening an empty queue pre-created the import destination'}
        Invoke-CatalogAction 14
        Wait-CatalogMetric 'Catalog explicit queue copy finishes' 14 0
        Wait-CatalogMetric 'Catalog explicit queue copy succeeds' 4 0
        Wait-CatalogMetric 'Catalog queue imports five legacy jobs' 2 5
        Wait-CatalogMetric 'Catalog interrupted job recovers to Waiting' 15 0
        Save-CatalogFile $queue 'catalog-recovered-queue.json'
        $proof.queue_copy_recovered=$true
        Save-CatalogFrame 'catalog-queue'
        Invoke-CatalogAction 15
        Wait-CatalogMetric 'Catalog queue Cancel commits before publish' 14 0
        Wait-CatalogMetric 'Catalog queue selected job is Canceled' 15 4
        Invoke-CatalogAction 16
        Wait-CatalogMetric 'Catalog queue Retry commits before publish' 14 0
        Wait-CatalogMetric 'Catalog queue Retry returns to Waiting' 15 0
        Invoke-CatalogAction 17
        Wait-CatalogMetric 'Catalog queue Clear commits before publish' 14 0
        Wait-CatalogMetric 'Catalog queue Clear preserves active and failed jobs' 2 3
        Invoke-CatalogAction 101
        Wait-CatalogMetric 'Catalog queue Clear preserves failed state' 15 3
        Invoke-CatalogAction 100
        Wait-CatalogMetric 'Catalog queue never starts the waiting download' 15 0
        $proof.queue_cancel_retry_clear=$true
        $proof.queue_no_autostart=$true
        Save-CatalogFile $queue 'catalog-saved-queue.json'
        $savedBytes=[IO.File]::ReadAllBytes($queue)
        Invoke-CatalogAction 14
        Wait-CatalogMetric 'Catalog duplicate queue copy finishes' 14 0
        Wait-CatalogMetric 'Catalog duplicate queue copy is refused' 4 1
        Wait-CatalogMetric 'Catalog duplicate queue copy preserves snapshot' 2 3
        Assert-CatalogBytes $queue $savedBytes 'A duplicate queue import replaced the target'
        $proof.duplicate_import_refused=$true
        Invoke-CatalogAction 13
        Wait-CatalogMetric 'Catalog Back closes the panel' 0 0
        $proof.document['final_notes']=$window.Practice(70)
        $proof.document['final_position']=$window.Practice(0)
        $proof.document['final_audio']=$window.Practice(43)
        if($proof.document.initial_notes -le 0 -or $proof.document.final_notes -ne $proof.document.initial_notes -or
           $proof.document.initial_position -ne 0 -or $proof.document.final_position -ne 0 -or
           $proof.document.initial_audio -ne 0 -or $proof.document.final_audio -ne 0){throw 'Catalog changed the document or started playback'}
        $proof.document_preserved=$true
        Confirm-CatalogCloseRefusal 'duplicate-import' $queue $savedBytes
        Save-CatalogFrame 'catalog-close-duplicate-import'
        Close-PianinoRun Ready
        $proof.close_refusals[-1].second_close_exit_code=$child.ExitCode
        $child.Dispose();$child=$null;$window=$null

        $child=[Diagnostics.Process]::Start($launch)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog persisted state restart'
        Set-PianinoClientSize 880 520
        Invoke-CatalogAction 0
        Wait-CatalogMetric 'Catalog restart restores three history entries' 5 3
        Wait-CatalogMetric 'Catalog restart performs no search' 3 0
        Invoke-CatalogAction 2
        Wait-CatalogMetric 'Catalog restart restores OS query text' 11 7
        Wait-CatalogMetric 'Catalog restart restores OS period' 8 4
        Wait-CatalogMetric 'Catalog restart restores OS author filter' 9 3
        Wait-CatalogMetric 'Catalog restart has no fabricated result page' 16 0
        Invoke-CatalogAction 8
        Wait-CatalogMetric 'Catalog restart restores independent VP query' 11 7
        Wait-CatalogMetric 'Catalog restart source change does not search' 3 0
        $proof.search_history_restarted=$true
        Invoke-CatalogAction 4
        Wait-CatalogMetric 'Catalog restart queue read finishes' 14 0
        Wait-CatalogMetric 'Catalog restart restores saved jobs' 2 3
        Wait-CatalogMetric 'Catalog restart does not start a download' 15 0
        Assert-CatalogBytes $queue $savedBytes 'Queue restart changed saved Waiting or Failed jobs'
        $staleBytes=[byte[]]($savedBytes+[Text.Encoding]::ASCII.GetBytes("`n "))
        [IO.File]::WriteAllBytes($queue,$staleBytes)
        Invoke-CatalogAction 15
        Wait-CatalogMetric 'Catalog stale queue action finishes' 14 0
        Wait-CatalogMetric 'Catalog stale queue action is refused' 4 1
        Wait-CatalogMetric 'Catalog stale queue keeps published Waiting state' 15 0
        Assert-CatalogBytes $queue $staleBytes 'A stale queue action replaced external bytes'
        Save-CatalogFile $queue 'catalog-stale-queue.json'
        Save-CatalogFrame 'catalog-queue-refused'
        $proof.stale_write_refused=$true
        Confirm-CatalogCloseRefusal 'stale-write' $queue $staleBytes
        Save-CatalogFrame 'catalog-close-stale-write'
        Close-PianinoRun Ready
        $proof.close_refusals[-1].second_close_exit_code=$child.ExitCode
        $child.Dispose();$child=$null;$window=$null

        [IO.File]::WriteAllBytes($queue,$corrupt)
        [IO.File]::WriteAllBytes("$queue.bak",$backupBytes)
        $child=[Diagnostics.Process]::Start($launch)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog corrupt queue restart'
        Set-PianinoClientSize 880 520
        Invoke-CatalogAction 0
        Invoke-CatalogAction 4
        Wait-CatalogMetric 'Catalog corrupt queue read finishes' 14 0
        Wait-CatalogMetric 'Catalog corrupt queue is visible error' 4 1
        Wait-CatalogMetric 'Catalog corrupt queue publishes no fabricated jobs' 2 0
        Wait-CatalogMetric 'Catalog corrupt queue has no selected state' 15 -1
        Assert-CatalogBytes $queue $corrupt 'Corrupt queue primary was silently replaced'
        Assert-CatalogBytes "$queue.bak" $backupBytes 'Queue backup was changed without explicit recovery'
        Save-CatalogFile $queue 'catalog-corrupt-queue.json'
        Save-CatalogFile "$queue.bak" 'catalog-target-backup.json'
        Save-CatalogFile $cacheFixture 'catalog-cache-restored.html'
        Save-CatalogFrame 'catalog-queue-corrupt'
        $proof.corrupt_primary_preserved=$true
        Assert-CatalogBytes $sourceQueue $sourceBytes 'Catalog modified the legacy source queue'
        Assert-CatalogBytes $sourceBackup $backupBytes 'Catalog modified the legacy source backup'
        $proof.source_and_backup_preserved=$true
        Close-PianinoRun Ready
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 3){throw 'Catalog did not complete three clean owned-process exits'}
        $proof.passed=$true
        Write-Host "CATALOG_WINDOW_PASS $($proof.checks.Count) native checks, $($proof.captures.Count) owned-client frames, three clean exits; cached Previous succeeds with its fetch fixture absent, exact fixture restored; no live network or download worker"
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'Catalog owner unavailable during cleanup'}}
                if(!$child.WaitForExit(2000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
    }
}
