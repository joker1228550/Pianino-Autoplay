# T16 queue proof: two tiny local sources, one real collection, two owned
# --ci processes. No live HTTP, desktop input, real audio or playlist load.
function Wait-DownloadMetric([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+8000
    $idleSince=-1L
    do {
        $value=$window.Catalog($Metric)
        if($value -eq $Expected){
            # A no-op command can keep the same job state. Let the accepted
            # FIFO settle before reading its durable bytes or the next state.
            if($Metric -ne 74 -or $Expected -ne 0 -or
               ($idleSince -ge 0 -and $clock.ElapsedMilliseconds-$idleSince -ge 100)){
                $evidence.catalog_download.checks.Add([ordered]@{step=$Step;surface='catalog';metric=$Metric;value=$value})
                return
            }
            if($idleSince -lt 0){$idleSince=$clock.ElapsedMilliseconds}
        } else {$idleSince=-1L}
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog download $Step. Metric $Metric expected $Expected, observed $value."
}

function Wait-DownloadStudio([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+5000
    do {
        $value=$window.Practice($Metric)
        if($value -eq $Expected){
            $evidence.catalog_download.checks.Add([ordered]@{step=$Step;surface='studio';metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog download $Step. Studio metric $Metric expected $Expected, observed $value."
}

function Invoke-Download([int]$Operation) {
    if($window.CatalogEvent($Operation) -ne 1){throw "Catalog download action $Operation was refused"}
}

function Start-DownloadChild([string]$Stage) {
    if($launch.ArgumentList.Count -ne 4 -or $launch.ArgumentList[0] -ne '--ci' -or
       $launch.ArgumentList[1] -ne '--extended-keys'){
        throw 'Queue probe requires the explicit extended shortcut preset'
    }
    if($launch.Environment['PIANINO_CATALOG_DOWNLOAD_GATE'] -ne $gates -or
       -not [IO.Path]::IsPathFullyQualified($gates) -or
       $launch.Environment['PIANINO_CATALOG_MATERIAL_DELAY_MS'] -ne '0'){
        throw 'Queue probe requires its owned per-attempt release gate'
    }
    $evidence.catalog_download.launches.Add([ordered]@{
        stage=$Stage;ci=$true;shortcut_profile='extended'
        fixture_gate='owned-per-attempt-release-v1';material_delay_ms=0
        input_sha256=(Get-FileHash -LiteralPath $launch.ArgumentList[3]).Hash.ToLowerInvariant()
    })
    return [Diagnostics.Process]::Start($launch)
}

function Read-DownloadStudioHash([string]$Step) {
    $bytes=[Collections.Generic.List[byte]]::new()
    for($i=0;$i -lt 8;$i++){$bytes.AddRange([BitConverter]::GetBytes([int]$window.Catalog(48+$i)))}
    $hash=[Convert]::ToHexString($bytes.ToArray()).ToLowerInvariant()
    if($hash -ne $evidence.midi_sha256){throw "Queue changed the Studio source: $Step"}
    $evidence.catalog_download.hashes.Add([ordered]@{step=$Step;sha256=$hash})
}

function Save-DownloadFrame([string]$Name,[int]$Width=880,[int]$Height=520) {
    $size=$window.Client()
    if($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -ne 96 -or $window.State() -ne 'Ready'){
        throw "Unexpected queue geometry or Studio state before $Name"
    }
    $bitmap=Get-PianinoBitmap $window $Width $Height $Name -Direct
    try {
        $rect=[Drawing.Rectangle]::new(0,0,$Width,$Height)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {$colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,$Width,$Height)}
        finally {$bitmap.UnlockBits($data)}
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){throw "Blank queue frame: $Name"}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate queue frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $evidence.catalog_download.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Save-DownloadFile([string]$Path,[string]$Name) {
    $dest=Join-Path $OutputDir $Name
    [IO.File]::Copy($Path,$dest)
    $evidence.catalog_download.files.Add([ordered]@{
        file=$Name;sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()
    })
}

function Read-DownloadStamp([string]$Step) {
    $files=@(Get-ChildItem -LiteralPath $library -File |
        Where-Object {$_.Name -eq 'music.pnlib' -or $_.Extension -eq '.pianino'} |
        Sort-Object Name | ForEach-Object {
            [ordered]@{file=$_.Name;bytes=$_.Length;ticks=$_.LastWriteTimeUtc.Ticks
                sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()}
        })
    $evidence.catalog_download.stamps.Add([ordered]@{step=$Step;files=$files})
    return ConvertTo-Json -InputObject $files -Depth 4 -Compress
}

function Remove-DownloadBlocker {
    if(-not $script:downloadBlockerOwned){return}
    if(-not [IO.File]::Exists($blocker) -or
       (Get-FileHash -LiteralPath $blocker).Hash.ToLowerInvariant() -ne $blockerHash){
        throw 'Queue receipt sentinel changed; the harness will not delete it'
    }
    [IO.File]::Delete($blocker)
    $script:downloadBlockerOwned=$false
}

function Get-DownloadGate([int]$Row,[int]$Attempt) {
    $snapshot=[IO.File]::ReadAllText($queue) | ConvertFrom-Json -AsHashtable
    if($snapshot.Version -ne 1 -or $Row -ge $snapshot.Jobs.Count){throw 'Gate cannot identify the durable queue job'}
    $job=$snapshot.Jobs[$Row]
    if($job.State -ne 1 -or $job.Attempts -ne $Attempt -or $job.Id -cnotmatch '^[0-9a-f]{64}$'){
        throw 'Gate requires the exact durable Downloading attempt'
    }
    $keyText='pianino-catalog-download-release-v1'+[char]0+$job.Id+[char]0+$Attempt.ToString([Globalization.CultureInfo]::InvariantCulture)
    $key=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($keyText))).ToLowerInvariant()
    $bytes=[Text.Encoding]::UTF8.GetBytes("pianino-catalog-download-release-v1`n$key`n")
    return [ordered]@{row=$Row;job_id=$job.Id;attempt=$Attempt;key_sha256=$key
        marker="$key.release";bytes=$bytes;path=(Join-Path $gates "$key.release")
        marker_sha256=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()}
}

function Assert-DownloadHeld([string]$Stage,[int]$Row,[int]$Attempt) {
    $gate=Get-DownloadGate $Row $Attempt
    if([IO.File]::Exists($gate.path) -or [IO.Directory]::Exists($gate.path)){
        throw "Queue attempt was already released before $Stage"
    }
    $evidence.catalog_download.gate_holds.Add([ordered]@{
        stage=$Stage;row=$Row;job_id=$gate.job_id;attempt=$Attempt
        marker=$gate.marker;key_sha256=$gate.key_sha256;marker_sha256=$gate.marker_sha256
    })
    return $gate
}

function Release-DownloadGate([string]$Stage,[int]$Row,[int]$Attempt) {
    $gate=Assert-DownloadHeld $Stage $Row $Attempt
    $stagePath="$($gate.path).writing"
    $owned=[IO.File]::Open($stagePath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {$owned.Write($gate.bytes,0,$gate.bytes.Length);$owned.Flush($true)} finally {$owned.Dispose()}
    # Same-directory atomic publication; an existing release is never replaced.
    [IO.File]::Move($stagePath,$gate.path)
    if((Get-FileHash -LiteralPath $gate.path).Hash.ToLowerInvariant() -ne $gate.marker_sha256){
        throw 'Published queue release marker differs from the owned bytes'
    }
    $evidence.catalog_download.gate_releases.Add([ordered]@{
        stage=$Stage;row=$Row;job_id=$gate.job_id;attempt=$Attempt
        marker=$gate.marker;key_sha256=$gate.key_sha256;marker_sha256=$gate.marker_sha256
    })
}

function Save-DownloadFailure([string]$Reason) {
    # Capture before child shutdown and private-profile cleanup. This evidence
    # never converts a failed run into a passing receipt.
    $diagnostic=[ordered]@{schema='pianino.catalog-download.failure.v1';reason=$Reason
        elapsed_ms=$clock.ElapsedMilliseconds;completed_checks=$proof.checks.Count
        metrics=[Collections.Generic.List[object]]::new();files=[Collections.Generic.List[object]]::new()
        library=[Collections.Generic.List[object]]::new();errors=[Collections.Generic.List[string]]::new()}
    if($null -ne $window){
        foreach($metric in (@(0,2,12,13)+@(60..77))){
            try {$diagnostic.metrics.Add([ordered]@{metric=$metric;value=$window.Catalog($metric)})}
            catch {$diagnostic.errors.Add("metric ${metric}: $($_.Exception.Message)");break}
        }
    }
    foreach($source in @(
        @($queue,'catalog-download-failure-queue.json'),
        @($intent,'catalog-download-failure-intent.bin'),
        @((Join-Path (Split-Path -Parent $intent) 'catalog-download-prepared.writing'),'catalog-download-failure-intent-writing.bin')
    )){
        try {
            if([IO.File]::Exists($source[0])){
                $dest=Join-Path $OutputDir $source[1]
                [IO.File]::Copy($source[0],$dest)
                $diagnostic.files.Add([ordered]@{file=$source[1];bytes=([IO.FileInfo]$dest).Length
                    sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()})
            }
        } catch {$diagnostic.errors.Add("snapshot $($source[1]): $($_.Exception.Message)")}
    }
    try {
        foreach($file in @(Get-ChildItem -LiteralPath $library -File | Where-Object {$_.Name -eq 'music.pnlib' -or $_.Extension -eq '.pianino'} | Sort-Object Name)){
            $diagnostic.library.Add([ordered]@{file=$file.Name;bytes=$file.Length;ticks=$file.LastWriteTimeUtc.Ticks
                sha256=(Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()})
        }
    } catch {$diagnostic.errors.Add("library: $($_.Exception.Message)")}
    $proof['failure_diagnostics']=$diagnostic
    $json=ConvertTo-Json -InputObject $diagnostic -Depth 6
    $path=Join-Path $OutputDir 'catalog-download-failure.json'
    $bytes=[Text.Encoding]::UTF8.GetBytes($json+"`n")
    $owned=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {$owned.Write($bytes,0,$bytes.Length);$owned.Flush($true)} finally {$owned.Dispose()}
    Write-Host "CATALOG_DOWNLOAD_FAILURE_DIAGNOSTICS $($json -replace '[\r\n]+',' ')"
}

function Test-CatalogDownloadIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'CatalogDownloadProof')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Local')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $profile=[IO.Directory]::CreateDirectory((Join-Path $root 'NeonPreview')).FullName
    $fetch=[IO.Directory]::CreateDirectory((Join-Path $root 'Fetch')).FullName
    $material=[IO.Directory]::CreateDirectory((Join-Path $root 'Material')).FullName
    $gates=[IO.Directory]::CreateDirectory((Join-Path $root 'Gates')).FullName
    $fetchSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_fetch/fixtures')).ProviderPath
    $materialSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_material/fixtures')).ProviderPath
    [IO.File]::Copy((Join-Path $fetchSource 'online-sequencer.html'),(Join-Path $fetch 'online-sequencer.html'))
    foreach($name in 'online-sequencer-318701.html','online-sequencer-318701-r7.sequence','online-sequencer-318702.html','online-sequencer-318702-r8.sequence'){
        [IO.File]::Copy((Join-Path $materialSource $name),(Join-Path $material $name))
    }
    $queue=Join-Path $profile 'Catalog/catalog-download-queue.json'
    $intent=Join-Path $profile 'Catalog/catalog-download-prepared.bin'
    $blocker="$queue.queue-writing"
    $blockerBytes=[Text.Encoding]::ASCII.GetBytes('pianino-owned-queue-receipt-probe-v1')
    $blockerHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($blockerBytes)).ToLowerInvariant()
    $script:downloadBlockerOwned=$false
    $sourceB=Join-Path $material 'online-sequencer-318702-r8.sequence'
    $validB=[IO.File]::ReadAllBytes($sourceB)
    $broken=[byte[]](0x12,0x40,0x08)
    $beforeRuns=$evidence.closed_runs.Count
    $proof=[ordered]@{
        schema='pianino.catalog-download.native.v1';fixture_download_queue=$true
        gate_mode='owned-per-attempt-release-v1'
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        live_network_verified=$false;current_user_playlist_verified=$false
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new();hashes=[Collections.Generic.List[object]]::new()
        stamps=[Collections.Generic.List[object]]::new();launches=[Collections.Generic.List[object]]::new()
        gate_holds=[Collections.Generic.List[object]]::new();gate_releases=[Collections.Generic.List[object]]::new()
        enqueue_no_autostart=$false;pause_finishes_current=$false;panel_close_keeps_owner=$false
        waiting_cancel_retry=$false;fetch_cancel_no_publication=$false;receipt_retry_without_refetch=$false
        destination_pinned=$false;duplicate_library_unchanged=$false;corrupt_source_failed=$false
        restart_waiting_no_autostart=$false;studio_preserved=$false
        clean_exits=0;passed=$false
    }
    $evidence['catalog_download']=$proof
    Save-DownloadFile (Join-Path $fetch 'online-sequencer.html') 'catalog-download-search.html'
    Save-DownloadFile (Join-Path $material 'online-sequencer-318701.html') 'catalog-download-source-318701.html'
    Save-DownloadFile (Join-Path $material 'online-sequencer-318702.html') 'catalog-download-source-318702.html'
    Save-DownloadFile $sourceB 'catalog-download-original.sequence'
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach($arg in @('--ci','--extended-keys',$Bank,$Midi)){$launch.ArgumentList.Add($arg)}
    $launch.Environment['LOCALAPPDATA']=$local
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $launch.Environment['PIANINO_CATALOG_FIXTURE']=$fetch
    $launch.Environment['PIANINO_CATALOG_PROFILE']=$profile
    $launch.Environment['PIANINO_CATALOG_MATERIAL_FIXTURE']=$material
    $launch.Environment['PIANINO_CATALOG_MATERIAL_DELAY_MS']='0'
    $launch.Environment['PIANINO_CATALOG_DOWNLOAD_GATE']=$gates
    [void]$launch.Environment.Remove('PIANINO_CATALOG_OFFLINE')
    [void]$launch.Environment.Remove('PIANINO_CATALOG_QUEUE_SOURCE')
    $child=Start-DownloadChild 'initial'
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog queue isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        # R2 compact Studio shares this visible toolbar rectangle with UIA:
        # Compositions occupies y=186..218 at the owned 880x520 size.
        $window.ClickSync(512,202)
        Wait-DownloadStudio 'Queue opens private My Music' 190 1
        # R2 workspace puts the library filter row at y=142. The collection
        # picker itself keeps its Create button at y=94.
        $window.ClickSync(435,142)
        Wait-DownloadStudio 'Queue opens collection picker' 240 1
        $window.ClickSync(95,94)
        Wait-DownloadStudio 'Queue names collection' 241 1
        $window.TypeScore('Соло');$window.Letter(13,[char]13)
        Wait-DownloadStudio 'Queue collection name accepted' 241 0
        Wait-DownloadStudio 'Queue has one existing collection' 242 1
        Wait-DownloadStudio 'Queue collection starts empty' 244 0
        $window.Tap(27)
        Wait-DownloadStudio 'Queue closes collection picker' 240 0
        $window.Tap(27)
        Wait-DownloadStudio 'Queue returns to Studio' 190 0
        $emptyStamp=Read-DownloadStamp 'empty'
        Save-DownloadFile (Join-Path $library 'music.pnlib') 'catalog-download-library-empty.pnlib'
        Invoke-Download 0
        Wait-DownloadMetric 'Queue catalog opens explicitly' 0 1
        Wait-DownloadMetric 'Queue initial read finishes' 63 0
        Wait-DownloadMetric 'Queue initial commands settle' 74 0
        Wait-DownloadMetric 'Queue initial profile is available' 64 1
        Wait-DownloadMetric 'Queue initial library is available' 67 1
        Wait-DownloadMetric 'Queue initial owner is stopped' 60 0
        Wait-DownloadMetric 'Queue initial owner has no active job' 61 0
        Wait-DownloadMetric 'Queue initial profile has no jobs' 65 0
        Wait-DownloadMetric 'Queue initial Studio has 83 notes' 34 83
        Wait-DownloadMetric 'Queue initial Studio is clean' 36 0
        Wait-DownloadMetric 'Queue initial Studio is Ready' 37 0
        Wait-DownloadMetric 'Queue initial private preview is absent' 26 -1
        Read-DownloadStudioHash 'initial'
        Invoke-Download 2
        Invoke-Download 19
        $window.TypeScore('fixture')
        Invoke-Download 6
        Wait-DownloadMetric 'Queue search finishes' 3 0
        Wait-DownloadMetric 'Queue search has two cards' 2 2
        Invoke-Download 100
        Wait-DownloadMetric 'Queue source A row selection is visible' 12 0
        Wait-DownloadMetric 'Queue selects source A' 39 318701
        Invoke-Download 39
        Wait-DownloadMetric 'Queue draft opens explicitly' 68 1
        Wait-DownloadMetric 'Queue draft captures source A' 77 318701
        Wait-DownloadMetric 'Queue draft starts at All' 69 0
        Invoke-Download 40
        Wait-DownloadMetric 'Queue draft selects existing collection' 69 1
        Save-DownloadFrame 'catalog-download-draft'
        Invoke-Download 42
        Wait-DownloadMetric 'Queue canceled draft closes' 68 0
        Wait-DownloadMetric 'Queue canceled draft adds no job' 65 0
        Invoke-Download 39
        Invoke-Download 40
        Wait-DownloadMetric 'Queue confirmed A captures collection one' 69 1
        Invoke-Download 41
        Wait-DownloadMetric 'Queue first enqueue settles' 74 0
        Wait-DownloadMetric 'Queue first enqueue publishes one job' 65 1
        Wait-DownloadMetric 'Queue first enqueue closes its draft' 68 0
        Wait-DownloadMetric 'Queue first enqueue reaches panel rows' 2 1
        Wait-DownloadMetric 'Queue first enqueue opens queue tab' 1 3
        Wait-DownloadMetric 'Queue first job waits' 15 0
        Wait-DownloadMetric 'Queue first job has no attempt' 70 0
        Invoke-Download 2
        Invoke-Download 101
        Wait-DownloadMetric 'Queue source B row selection is visible' 12 1
        Wait-DownloadMetric 'Queue selects source B' 39 318702
        Invoke-Download 39
        Wait-DownloadMetric 'Queue B draft captures second source' 77 318702
        Wait-DownloadMetric 'Queue B destination is explicitly All' 69 0
        Invoke-Download 41
        Wait-DownloadMetric 'Queue second enqueue settles' 74 0
        Wait-DownloadMetric 'Queue second enqueue publishes two jobs' 65 2
        Wait-DownloadMetric 'Queue second enqueue closes its draft' 68 0
        Wait-DownloadMetric 'Queue second enqueue reaches panel rows' 2 2
        Wait-DownloadMetric 'Queue enqueuing does not start owner' 60 0
        Wait-DownloadMetric 'Queue enqueuing does not start worker' 61 0
        Wait-DownloadMetric 'Queue enqueuing publishes no song' 73 0
        Save-DownloadFile $queue 'catalog-download-waiting.json'
        $waitingHash=(Get-FileHash -LiteralPath $queue).Hash
        Invoke-Download 100
        Wait-DownloadMetric 'Queue active duplicate selects A row' 12 0
        Invoke-Download 39
        Invoke-Download 40
        Invoke-Download 41
        Wait-DownloadMetric 'Queue active duplicate enqueue settles' 74 0
        Wait-DownloadMetric 'Queue active duplicate keeps two jobs' 65 2
        Wait-DownloadMetric 'Queue active duplicate closes its draft' 68 0
        Wait-DownloadMetric 'Queue active duplicate reaches panel rows' 2 2
        if((Get-FileHash -LiteralPath $queue).Hash -ne $waitingHash){throw 'Active duplicate rewrote the durable queue'}
        if((Read-DownloadStamp 'enqueued') -ne $emptyStamp){throw 'Draft or enqueue changed the Library'}
        $proof.enqueue_no_autostart=$true
        Save-DownloadFrame 'catalog-download-waiting'
        Invoke-Download 100
        Wait-DownloadMetric 'Queue first Start selects A row' 12 0
        Invoke-Download 37
        Wait-DownloadMetric 'Queue explicit Start begins A fetch' 62 1
        Wait-DownloadMetric 'Queue A first fetch increments attempt' 70 1
        # Only metric15 reads panel.jobs(); Runner metrics62/70 cannot prove
        # that the visible Pause control has received its enabled snapshot.
        Wait-DownloadMetric 'Queue A Downloading reaches Pause controls' 15 1
        Invoke-Download 38
        Wait-DownloadMetric 'Queue Pause stops taking new jobs' 60 0
        Invoke-Download 13
        Wait-DownloadMetric 'Queue closes panel during acquisition' 0 0
        Wait-DownloadMetric 'Queue closed panel still owns active work' 61 1
        Release-DownloadGate 'panel-close' 0 1
        Wait-DownloadMetric 'Queue A completes with panel closed' 72 1
        Wait-DownloadMetric 'Queue paused worker finishes' 61 0
        Wait-DownloadMetric 'Queue closed owner remains paused' 60 0
        Wait-DownloadMetric 'Queue A publishes first library result' 73 1
        Invoke-Download 0
        Invoke-Download 4
        Wait-DownloadMetric 'Queue reopen has exact two jobs' 65 2
        Invoke-Download 100
        Wait-DownloadMetric 'Queue reopen selects completed A row' 12 0
        Wait-DownloadMetric 'Queue A has durable Complete state' 15 2
        Wait-DownloadMetric 'Queue A exposes result song one' 75 1
        Invoke-Download 101
        Wait-DownloadMetric 'Queue paused list selects Waiting B row' 12 1
        Wait-DownloadMetric 'Queue Pause leaves B Waiting' 15 0
        Wait-DownloadMetric 'Queue Pause leaves B unattempted' 70 0
        Wait-DownloadMetric 'Queue A leaves Studio notes intact' 34 83
        Wait-DownloadMetric 'Queue A never starts Studio audio' 37 0
        Read-DownloadStudioHash 'after-panel-close'
        Save-DownloadFile $queue 'catalog-download-after-a.json'
        Save-DownloadFile (Join-Path $library 'music.pnlib') 'catalog-download-library-a.pnlib'
        $projectA=@(Get-ChildItem -LiteralPath $library -Filter 'pn-song-1-*.pianino' -File)
        if($projectA.Count -ne 1){throw 'Queue A did not create exactly one managed project'}
        Save-DownloadFile $projectA[0].FullName 'catalog-download-song-a.pianino'
        $afterAStamp=Read-DownloadStamp 'after-a'
        $proof.pause_finishes_current=$true;$proof.panel_close_keeps_owner=$true
        Set-PianinoClientSize 1040 640
        Save-DownloadFrame 'catalog-download-paused' 1040 640
        Set-PianinoClientSize 880 520
        Invoke-Download 15
        Wait-DownloadMetric 'Queue Waiting cancel settles' 74 0
        Wait-DownloadMetric 'Queue Waiting cancellation is durable' 15 4
        Wait-DownloadMetric 'Queue Waiting cancel preserves zero attempts' 70 0
        Save-DownloadFile $queue 'catalog-download-waiting-canceled.json'
        Invoke-Download 16
        Wait-DownloadMetric 'Queue Waiting retry settles' 74 0
        Wait-DownloadMetric 'Queue Waiting retry returns to Waiting' 15 0
        Wait-DownloadMetric 'Queue Waiting retry does not fetch' 61 0
        Wait-DownloadMetric 'Queue Waiting retry preserves attempts' 70 0
        Save-DownloadFile $queue 'catalog-download-waiting-retried.json'
        $proof.waiting_cancel_retry=$true
        Invoke-Download 37
        Wait-DownloadMetric 'Queue B starts first fetch explicitly' 62 1
        Wait-DownloadMetric 'Queue B first attempt is durable' 70 1
        Wait-DownloadMetric 'Queue B first Downloading reaches Pause controls' 15 1
        [void](Assert-DownloadHeld 'fetch-cancel' 1 1)
        Invoke-Download 38
        Invoke-Download 15
        Wait-DownloadMetric 'Queue active cancel commands settle' 74 0
        Wait-DownloadMetric 'Queue active cancellation reaches Canceled' 15 4
        Wait-DownloadMetric 'Queue active canceled worker retires' 61 0
        Wait-DownloadMetric 'Queue active cancellation keeps one completion' 72 1
        Wait-DownloadMetric 'Queue active cancellation has no result ID' 75 0
        Wait-DownloadMetric 'Queue active cancellation publishes no song' 73 1
        if((Read-DownloadStamp 'fetch-canceled') -ne $afterAStamp){throw 'Canceled Fetch changed Library bytes or timestamps'}
        Save-DownloadFile $queue 'catalog-download-fetch-canceled.json'
        Save-DownloadFrame 'catalog-download-canceled'
        $proof.fetch_cancel_no_publication=$true
        Invoke-Download 16
        Wait-DownloadMetric 'Queue canceled Fetch retry settles' 74 0
        Wait-DownloadMetric 'Queue canceled Fetch retry returns Waiting' 15 0
        Invoke-Download 37
        Wait-DownloadMetric 'Queue B explicit retry starts second fetch' 62 1
        Wait-DownloadMetric 'Queue B retry has second durable attempt' 70 2
        Wait-DownloadMetric 'Queue B retry Downloading reaches Pause controls' 15 1
        Invoke-Download 38
        # Only this exact newly-created sentinel may be deleted by this probe.
        $owned=[IO.File]::Open($blocker,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try {$owned.Write($blockerBytes,0,$blockerBytes.Length);$owned.Flush($true)} finally {$owned.Dispose()}
        $script:downloadBlockerOwned=$true
        Release-DownloadGate 'receipt-pending' 1 2
        Wait-DownloadMetric 'Queue published result waits for receipt' 62 5
        Wait-DownloadMetric 'Queue receipt refusal is visible' 66 1
        Wait-DownloadMetric 'Queue receipt failure reaches panel controls' 4 1
        Wait-DownloadMetric 'Queue receipt refusal stops owner' 60 0
        Wait-DownloadMetric 'Queue receipt has published second result' 73 2
        Wait-DownloadMetric 'Queue receipt keeps job Downloading' 15 1
        Wait-DownloadMetric 'Queue receipt keeps same attempt' 70 2
        Wait-DownloadMetric 'Queue receipt does not invent completion' 72 1
        Wait-DownloadMetric 'Queue receipt does not invent EntryId' 75 0
        Save-DownloadFile $queue 'catalog-download-receipt-pending.json'
        Save-DownloadFile $intent 'catalog-download-published-intent.bin'
        Save-DownloadFile (Join-Path $library 'music.pnlib') 'catalog-download-library-b.pnlib'
        $projectB=@(Get-ChildItem -LiteralPath $library -Filter 'pn-song-2-*.pianino' -File)
        if($projectB.Count -ne 1){throw 'Queue B did not publish exactly one second project'}
        Save-DownloadFile $projectB[0].FullName 'catalog-download-song-b.pianino'
        $afterBStamp=Read-DownloadStamp 'published-before-receipt'
        $receiptHash=(Get-FileHash -LiteralPath $queue).Hash
        Invoke-Download 15
        Wait-DownloadMetric 'Queue published result rejects late Cancel' 76 0
        Wait-DownloadMetric 'Queue rejected Cancel preserves Downloading' 15 1
        if((Get-FileHash -LiteralPath $queue).Hash -ne $receiptHash){throw 'Late Cancel changed a published queue result'}
        Set-PianinoClientSize 1040 640
        Save-DownloadFrame 'catalog-download-receipt' 1040 640
        Set-PianinoClientSize 880 520
        Remove-DownloadBlocker
        Invoke-Download 16
        Wait-DownloadMetric 'Queue receipt retry commands settle' 74 0
        Wait-DownloadMetric 'Queue receipt retry reaches Complete' 15 2
        Wait-DownloadMetric 'Queue receipt retry has no active work' 61 0
        Wait-DownloadMetric 'Queue receipt retry exposes song two' 75 2
        Wait-DownloadMetric 'Queue receipt retry never adds an attempt' 70 2
        Wait-DownloadMetric 'Queue receipt retry keeps publication count' 73 2
        Wait-DownloadMetric 'Queue receipt retry has two completions' 72 2
        Wait-DownloadMetric 'Queue receipt retry clears error' 66 0
        if((Read-DownloadStamp 'after-receipt-retry') -ne $afterBStamp){throw 'Receipt-only Retry changed Library bytes or timestamps'}
        if([IO.File]::Exists($intent)){throw 'Completed receipt left a prepared project'}
        Save-DownloadFile $queue 'catalog-download-receipt-complete.json'
        $proof.receipt_retry_without_refetch=$true;$proof.destination_pinned=$true
        Invoke-Download 100
        Wait-DownloadMetric 'Queue completed duplicate selects original A row' 12 0
        Invoke-Download 39
        Invoke-Download 40
        Wait-DownloadMetric 'Queue duplicate draft retains target Set1' 69 1
        Invoke-Download 41
        Wait-DownloadMetric 'Queue completed source enqueue settles' 74 0
        Wait-DownloadMetric 'Queue completed source creates third job' 65 3
        Wait-DownloadMetric 'Queue completed source closes its draft' 68 0
        Wait-DownloadMetric 'Queue completed source reaches panel rows' 2 3
        Invoke-Download 102
        Wait-DownloadMetric 'Queue duplicate selects the new third row' 12 2
        Wait-DownloadMetric 'Queue new duplicate job starts Waiting' 15 0
        Invoke-Download 37
        Wait-DownloadMetric 'Queue duplicate explicitly fetches' 62 1
        Wait-DownloadMetric 'Queue duplicate publishes Downloading to panel' 15 1
        Invoke-Download 38
        Release-DownloadGate 'duplicate' 2 1
        Wait-DownloadMetric 'Queue duplicate completes successfully' 15 2
        Wait-DownloadMetric 'Queue duplicate worker retires' 61 0
        Wait-DownloadMetric 'Queue duplicate resolves existing song one' 75 1
        Wait-DownloadMetric 'Queue duplicate uses one attempt' 70 1
        Wait-DownloadMetric 'Queue duplicate records one save call' 73 3
        Wait-DownloadMetric 'Queue duplicate has three completed jobs' 72 3
        if((Read-DownloadStamp 'after-duplicate') -ne $afterBStamp){throw 'Duplicate result changed Library bytes or timestamps'}
        Save-DownloadFile $queue 'catalog-download-duplicate-complete.json'
        $proof.duplicate_library_unchanged=$true
        Invoke-Download 101
        Wait-DownloadMetric 'Queue damaged-source draft selects original B row' 12 1
        Invoke-Download 39
        Wait-DownloadMetric 'Queue damaged-source draft captures B' 77 318702
        Wait-DownloadMetric 'Queue damaged-source destination stays All' 69 0
        Invoke-Download 41
        Wait-DownloadMetric 'Queue damaged-source enqueue settles' 74 0
        Wait-DownloadMetric 'Queue damaged-source creates fourth job' 65 4
        Wait-DownloadMetric 'Queue damaged-source closes its draft' 68 0
        Wait-DownloadMetric 'Queue damaged-source reaches four panel rows' 2 4
        # At 880x520 only three queue rows are visible. End follows the real
        # owned-window keyboard path and scrolls to the fourth row.
        Send-PianinoKey 0x23
        Wait-DownloadMetric 'Queue End selects the new fourth row' 12 3
        Wait-DownloadMetric 'Queue End scrolls the fourth row into view' 13 1
        Wait-DownloadMetric 'Queue new fourth row is Waiting before corruption' 15 0
        Wait-DownloadMetric 'Queue new fourth row is unattempted before corruption' 70 0
        Wait-DownloadMetric 'Queue new fourth row has no prior result' 75 0
        [IO.File]::WriteAllBytes($sourceB,$broken)
        Save-DownloadFile $sourceB 'catalog-download-rejected.sequence'
        Invoke-Download 37
        Wait-DownloadMetric 'Queue damaged-source starts bounded fetch' 62 1
        Wait-DownloadMetric 'Queue damaged-source has durable first attempt' 70 1
        Wait-DownloadMetric 'Queue damaged-source Downloading reaches Pause controls' 15 1
        Invoke-Download 38
        Release-DownloadGate 'corrupt-source' 3 1
        Wait-DownloadMetric 'Queue damaged-source becomes Failed' 15 3
        Wait-DownloadMetric 'Queue damaged-source worker retires' 61 0
        Wait-DownloadMetric 'Queue damaged-source failure is visible' 66 1
        Wait-DownloadMetric 'Queue damaged-source records one attempt' 70 1
        Wait-DownloadMetric 'Queue damaged-source has no result' 75 0
        Wait-DownloadMetric 'Queue damaged-source never saves Library' 73 3
        if((Read-DownloadStamp 'after-corrupt-source') -ne $afterBStamp){throw 'Invalid source changed Library bytes or timestamps'}
        Save-DownloadFile $queue 'catalog-download-failed.json'
        Save-DownloadFrame 'catalog-download-failed'
        $proof.corrupt_source_failed=$true
        [IO.File]::WriteAllBytes($sourceB,$validB)
        Invoke-Download 16
        Wait-DownloadMetric 'Queue failed-source retry settles' 74 0
        Wait-DownloadMetric 'Queue failed-source retry waits explicitly' 15 0
        Invoke-Download 37
        Wait-DownloadMetric 'Queue shutdown scenario reaches Fetch' 62 1
        Wait-DownloadMetric 'Queue shutdown scenario persists second attempt' 70 2
        [void](Assert-DownloadHeld 'process-close' 3 2)
        Save-DownloadFile $queue 'catalog-download-before-close.json'
        # Closing the application cancels acquisition, retaining Downloading
        # for Queue::open recovery. Closing only its panel was tested above.
        Close-PianinoRun Ready
        $child.Dispose();$child=$null;$window=$null
        Save-DownloadFile $queue 'catalog-download-after-close.json'
        if((Read-DownloadStamp 'after-process-close') -ne $afterBStamp){throw 'Shutdown acquisition published a late Library result'}
        $child=Start-DownloadChild 'recovery'
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog queue process recovery'
        Set-PianinoClientSize 880 520
        Invoke-Download 0
        Invoke-Download 4
        Wait-DownloadMetric 'Queue recovery read finishes' 63 0
        Wait-DownloadMetric 'Queue recovery commands settle' 74 0
        Wait-DownloadMetric 'Queue recovery retains all four jobs' 65 4
        Wait-DownloadMetric 'Queue recovery reaches four panel rows' 2 4
        Wait-DownloadMetric 'Queue recovery does not start owner' 60 0
        Wait-DownloadMetric 'Queue recovery does not acquire worker' 61 0
        Wait-DownloadMetric 'Queue recovery has three completed jobs' 72 3
        Wait-DownloadMetric 'Queue recovery has no new save call' 73 0
        Send-PianinoKey 0x23
        Wait-DownloadMetric 'Queue recovery End selects fourth row' 12 3
        Wait-DownloadMetric 'Queue recovery End restores visible last row' 13 1
        Wait-DownloadMetric 'Queue recovery turns Downloading into Waiting' 15 0
        Wait-DownloadMetric 'Queue recovery retains second attempt' 70 2
        Wait-DownloadMetric 'Queue recovery has no fabricated result' 75 0
        Wait-DownloadMetric 'Queue recovery preserves Studio notes' 34 83
        Wait-DownloadMetric 'Queue recovery preserves clean Studio' 36 0
        Wait-DownloadMetric 'Queue recovery keeps Studio silent' 37 0
        Wait-DownloadMetric 'Queue recovery creates no private preview' 26 -1
        Read-DownloadStudioHash 'after-recovery'
        Save-DownloadFile $queue 'catalog-download-recovered.json'
        if((Read-DownloadStamp 'after-recovery') -ne $afterBStamp){throw 'Queue recovery changed Library bytes or timestamps'}
        Save-DownloadFrame 'catalog-download-recovered'
        $proof.restart_waiting_no_autostart=$true
        Invoke-Download 37
        Wait-DownloadMetric 'Queue recovered job starts only explicitly' 62 1
        Wait-DownloadMetric 'Queue resumed Fetch increments third attempt' 70 3
        Release-DownloadGate 'recovery' 3 3
        Wait-DownloadMetric 'Queue recovered job completes' 15 2
        Wait-DownloadMetric 'Queue recovered worker retires' 61 0
        Wait-DownloadMetric 'Queue drained owner stops automatically' 60 0
        Wait-DownloadMetric 'Queue recovered result retains song two' 75 2
        Wait-DownloadMetric 'Queue recovered run has four completions' 72 4
        Wait-DownloadMetric 'Queue recovery records one verified save' 73 1
        Wait-DownloadMetric 'Queue recovery finishes without error' 66 0
        Wait-DownloadMetric 'Queue final Studio still has 83 notes' 34 83
        Wait-DownloadMetric 'Queue final Studio stays clean' 36 0
        Wait-DownloadMetric 'Queue final Studio stays Ready' 37 0
        Read-DownloadStudioHash 'final'
        if((Read-DownloadStamp 'final') -ne $afterBStamp){throw 'Recovered duplicate rewrote Library bytes or timestamps'}
        if([IO.File]::Exists($intent) -or [IO.File]::Exists($blocker)){throw 'Queue final state left an owned publication stage'}
        Save-DownloadFile $queue 'catalog-download-final.json'
        Save-DownloadFile (Join-Path $library 'music.pnlib') 'catalog-download-library-final.pnlib'
        $proof.studio_preserved=$true
        Close-PianinoRun Ready
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 2){throw 'Queue probe did not complete two clean owned-process exits'}
        $proof.passed=$true
        Write-Host "CATALOG_DOWNLOAD_WINDOW_PASS $($proof.checks.Count) native checks, $($proof.captures.Count) owned-client frames, two clean exits; local source fixtures, no live HTTP or physical audio"
    } catch {
        $failure=$_
        try {Save-DownloadFailure $failure.Exception.Message}
        catch {Write-Warning "Queue failure diagnostics unavailable: $($_.Exception.Message)"}
        throw $failure
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'Queue owner unavailable during cleanup'}}
                if(!$child.WaitForExit(3000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
        Remove-DownloadBlocker
    }
}
