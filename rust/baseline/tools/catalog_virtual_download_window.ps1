# T16 VP queue proof: two tiny local HTML pages, one collection, two owned
# --ci processes. No live HTTP, desktop input, real audio or playlist load.
function Wait-VirtualDownloadMetric([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+8000
    $idleSince=-1L
    do {
        $value=$window.Catalog($Metric)
        if($value -eq $Expected){
            # A no-op command can keep the same job state. Let the accepted
            # FIFO settle before reading its durable bytes or the next state.
            if($Metric -ne 74 -or $Expected -ne 0 -or
               ($idleSince -ge 0 -and $clock.ElapsedMilliseconds-$idleSince -ge 100)){
                $evidence.catalog_virtual_download.checks.Add([ordered]@{step=$Step;surface='catalog';metric=$Metric;value=$value})
                return
            }
            if($idleSince -lt 0){$idleSince=$clock.ElapsedMilliseconds}
        } else {$idleSince=-1L}
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog download $Step. Metric $Metric expected $Expected, observed $value."
}

function Wait-VirtualDownloadStudio([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+5000
    do {
        $value=$window.Practice($Metric)
        if($value -eq $Expected){
            $evidence.catalog_virtual_download.checks.Add([ordered]@{step=$Step;surface='studio';metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog download $Step. Studio metric $Metric expected $Expected, observed $value."
}

function Invoke-VirtualDownload([int]$Operation) {
    if($window.CatalogEvent($Operation) -ne 1){throw "Catalog download action $Operation was refused"}
}

function Start-VirtualDownloadChild([string]$Stage) {
    if($launch.ArgumentList.Count -ne 4 -or $launch.ArgumentList[0] -ne '--ci' -or
       $launch.ArgumentList[1] -ne '--extended-keys'){
        throw 'VP queue probe requires the explicit extended shortcut preset'
    }
    if($launch.Environment['PIANINO_CATALOG_DOWNLOAD_GATE'] -ne $gates -or
       -not [IO.Path]::IsPathFullyQualified($gates) -or
       $launch.Environment['PIANINO_CATALOG_MATERIAL_DELAY_MS'] -ne '0'){
        throw 'VP queue probe requires its owned per-attempt release gate'
    }
    $evidence.catalog_virtual_download.launches.Add([ordered]@{
        stage=$Stage;ci=$true;shortcut_profile='extended'
        fixture_gate='owned-per-attempt-release-v1';material_delay_ms=0
        input_sha256=(Get-FileHash -LiteralPath $launch.ArgumentList[3]).Hash.ToLowerInvariant()
    })
    return [Diagnostics.Process]::Start($launch)
}

function Read-VirtualDownloadStudioHash([string]$Step) {
    $bytes=[Collections.Generic.List[byte]]::new()
    for($i=0;$i -lt 8;$i++){$bytes.AddRange([BitConverter]::GetBytes([int]$window.Catalog(48+$i)))}
    $hash=[Convert]::ToHexString($bytes.ToArray()).ToLowerInvariant()
    if($hash -ne $evidence.midi_sha256){throw "Queue changed the Studio source: $Step"}
    $evidence.catalog_virtual_download.hashes.Add([ordered]@{step=$Step;sha256=$hash})
}

function Save-VirtualDownloadFrame([string]$Name,[int]$Width=880,[int]$Height=520) {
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
        $evidence.catalog_virtual_download.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Save-VirtualDownloadFile([string]$Path,[string]$Name) {
    $dest=Join-Path $OutputDir $Name
    [IO.File]::Copy($Path,$dest)
    $evidence.catalog_virtual_download.files.Add([ordered]@{
        file=$Name;sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()
    })
}

function Read-VirtualDownloadStamp([string]$Step) {
    $files=@(Get-ChildItem -LiteralPath $library -File |
        Where-Object {$_.Name -eq 'music.pnlib' -or $_.Extension -eq '.pianino'} |
        Sort-Object Name | ForEach-Object {
            [ordered]@{file=$_.Name;bytes=$_.Length;ticks=$_.LastWriteTimeUtc.Ticks
                sha256=(Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()}
        })
    $evidence.catalog_virtual_download.stamps.Add([ordered]@{step=$Step;files=$files})
    return ConvertTo-Json -InputObject $files -Depth 4 -Compress
}

function Read-VirtualDownloadOsStamp([string]$Step) {
    $file=Get-Item -LiteralPath $osQueue
    $stamp=[ordered]@{file=$file.Name;bytes=$file.Length;ticks=$file.LastWriteTimeUtc.Ticks
        sha256=(Get-FileHash -LiteralPath $osQueue).Hash.ToLowerInvariant()}
    $evidence.catalog_virtual_download.os_stamps.Add([ordered]@{step=$Step;file=$stamp})
    return ConvertTo-Json -InputObject $stamp -Compress
}

function Remove-VirtualDownloadBlocker {
    if(-not $script:virtualDownloadBlockerOwned){return}
    if(-not [IO.File]::Exists($blocker) -or
       (Get-FileHash -LiteralPath $blocker).Hash.ToLowerInvariant() -ne $blockerHash){
        throw 'VP queue receipt sentinel changed; the harness will not delete it'
    }
    [IO.File]::Delete($blocker)
    $script:virtualDownloadBlockerOwned=$false
}

function Get-VirtualDownloadGate([int]$Row,[int]$Attempt) {
    $snapshot=[IO.File]::ReadAllText($queue) | ConvertFrom-Json -AsHashtable
    if($snapshot.Version -ne 2 -or $snapshot.Provider -cne 'virtual-piano' -or $Row -ge $snapshot.Jobs.Count){throw 'Gate cannot identify the durable queue job'}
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

function Assert-VirtualDownloadHeld([string]$Stage,[int]$Row,[int]$Attempt) {
    $gate=Get-VirtualDownloadGate $Row $Attempt
    if([IO.File]::Exists($gate.path) -or [IO.Directory]::Exists($gate.path)){
        throw "Queue attempt was already released before $Stage"
    }
    $evidence.catalog_virtual_download.gate_holds.Add([ordered]@{
        stage=$Stage;row=$Row;job_id=$gate.job_id;attempt=$Attempt
        marker=$gate.marker;key_sha256=$gate.key_sha256;marker_sha256=$gate.marker_sha256
    })
    return $gate
}

function Release-VirtualDownloadGate([string]$Stage,[int]$Row,[int]$Attempt) {
    $gate=Assert-VirtualDownloadHeld $Stage $Row $Attempt
    $stagePath="$($gate.path).writing"
    $owned=[IO.File]::Open($stagePath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {$owned.Write($gate.bytes,0,$gate.bytes.Length);$owned.Flush($true)} finally {$owned.Dispose()}
    # Same-directory atomic publication; an existing release is never replaced.
    [IO.File]::Move($stagePath,$gate.path)
    if((Get-FileHash -LiteralPath $gate.path).Hash.ToLowerInvariant() -ne $gate.marker_sha256){
        throw 'Published queue release marker differs from the owned bytes'
    }
    $evidence.catalog_virtual_download.gate_releases.Add([ordered]@{
        stage=$Stage;row=$Row;job_id=$gate.job_id;attempt=$Attempt
        marker=$gate.marker;key_sha256=$gate.key_sha256;marker_sha256=$gate.marker_sha256
    })
}

function Save-VirtualDownloadFailure([string]$Reason) {
    # Capture before child shutdown and private-profile cleanup. This evidence
    # never converts a failed run into a passing receipt.
    $diagnostic=[ordered]@{schema='pianino.catalog-virtual-download.failure.v1';reason=$Reason
        elapsed_ms=$clock.ElapsedMilliseconds;completed_checks=$proof.checks.Count
        metrics=[Collections.Generic.List[object]]::new();files=[Collections.Generic.List[object]]::new()
        library=[Collections.Generic.List[object]]::new();errors=[Collections.Generic.List[string]]::new()}
    if($null -ne $window){
        foreach($metric in (@(0,2,12,13)+@(60..77)+@(83..85))){
            try {$diagnostic.metrics.Add([ordered]@{metric=$metric;value=$window.Catalog($metric)})}
            catch {$diagnostic.errors.Add("metric ${metric}: $($_.Exception.Message)");break}
        }
    }
    foreach($source in @(
        @($queue,'catalog-virtual-download-failure-queue.json'),
        @($osQueue,'catalog-virtual-download-failure-os-queue.json'),
        @($intent,'catalog-virtual-download-failure-intent.bin'),
        @((Join-Path (Split-Path -Parent $intent) 'catalog-download-prepared.writing'),'catalog-virtual-download-failure-intent-writing.bin')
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
    $path=Join-Path $OutputDir 'catalog-virtual-download-failure.json'
    $bytes=[Text.Encoding]::UTF8.GetBytes($json+"`n")
    $owned=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {$owned.Write($bytes,0,$bytes.Length);$owned.Flush($true)} finally {$owned.Dispose()}
    Write-Host "CATALOG_VIRTUAL_DOWNLOAD_FAILURE_DIAGNOSTICS $($json -replace '[\r\n]+',' ')"
}

function Test-CatalogVirtualDownloadIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'CatalogVirtualDownloadProof')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Local')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $profile=[IO.Directory]::CreateDirectory((Join-Path $root 'NeonPreview')).FullName
    $fetch=[IO.Directory]::CreateDirectory((Join-Path $root 'Fetch')).FullName
    $material=[IO.Directory]::CreateDirectory((Join-Path $root 'Material')).FullName
    $gates=[IO.Directory]::CreateDirectory((Join-Path $root 'Gates')).FullName
    $fetchSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_fetch/fixtures')).ProviderPath
    $materialSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_virtual_fetch/fixtures')).ProviderPath
    [IO.File]::Copy((Join-Path $fetchSource 'online-sequencer.html'),(Join-Path $fetch 'online-sequencer.html'))
    foreach($name in 'virtual-piano-fixture-vp-one.html','virtual-piano-fixture-vp-two.html'){
        [IO.File]::Copy((Join-Path $materialSource $name),(Join-Path $material $name))
    }
    $search='[{"id":318711,"title":"Virtual Fixture One","url":"https://virtualpiano.net/music-sheet/fixture-vp-one/"},{"id":318712,"title":"Virtual Fixture Two","url":"https://virtualpiano.net/music-sheet/fixture-vp-two/"}]'
    [IO.File]::WriteAllText((Join-Path $fetch 'virtual-piano.json'),$search,[Text.UTF8Encoding]::new($false))
    $osQueue=Join-Path $profile 'Catalog/catalog-download-queue.json'
    $queue=Join-Path $profile 'Catalog/virtual-piano-download-queue.json'
    $intent=Join-Path $profile 'Catalog/catalog-download-prepared.bin'
    $blocker="$queue.queue-writing"
    $blockerBytes=[Text.Encoding]::ASCII.GetBytes('pianino-owned-queue-receipt-probe-v1')
    $blockerHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($blockerBytes)).ToLowerInvariant()
    $script:virtualDownloadBlockerOwned=$false
    $sourceB=Join-Path $material 'virtual-piano-fixture-vp-two.html'
    $validB=[IO.File]::ReadAllBytes($sourceB)
    $broken=[Text.Encoding]::UTF8.GetBytes('<div id="sheet-content"><p class="wp-block-paragraph">[a</p></div>')
    $beforeRuns=$evidence.closed_runs.Count
    $proof=[ordered]@{
        schema='pianino.catalog-virtual-download.native.v1';fixture_download_queue=$true
        gate_mode='owned-per-attempt-release-v1'
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        live_network_verified=$false;current_user_playlist_verified=$false
        browser_session_verified=$false;timing_is_estimated=$true
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new();hashes=[Collections.Generic.List[object]]::new()
        os_stamps=[Collections.Generic.List[object]]::new()
        stamps=[Collections.Generic.List[object]]::new();launches=[Collections.Generic.List[object]]::new()
        gate_holds=[Collections.Generic.List[object]]::new();gate_releases=[Collections.Generic.List[object]]::new()
        enqueue_no_autostart=$false;pause_finishes_current=$false;panel_close_keeps_owner=$false
        waiting_cancel_retry=$false;fetch_cancel_no_publication=$false;receipt_retry_without_refetch=$false
        destination_pinned=$false;duplicate_library_unchanged=$false;corrupt_source_failed=$false
        restart_waiting_no_autostart=$false;studio_preserved=$false
        os_store_unchanged=$false;receipt_retry_without_html=$false
        clean_exits=0;passed=$false
    }
    $evidence['catalog_virtual_download']=$proof
    Save-VirtualDownloadFile (Join-Path $fetch 'online-sequencer.html') 'catalog-virtual-download-search.html'
    Save-VirtualDownloadFile (Join-Path $material 'virtual-piano-fixture-vp-one.html') 'catalog-virtual-download-source-one.html'
    Save-VirtualDownloadFile (Join-Path $material 'virtual-piano-fixture-vp-two.html') 'catalog-virtual-download-source-two.html'
    Save-VirtualDownloadFile (Join-Path $fetch 'virtual-piano.json') 'catalog-virtual-download-search.json'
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
    $child=Start-VirtualDownloadChild 'initial'
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog queue isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        # R2 compact Studio: use the visible Compositions toolbar button.
        $window.ClickSync(512,202)
        Wait-VirtualDownloadStudio 'VP queue opens private My Music' 190 1
        # R2 workspace puts the library filter row at y=142. The collection
        # picker itself keeps its Create button at y=94.
        $window.ClickSync(435,142)
        Wait-VirtualDownloadStudio 'VP queue opens collection picker' 240 1
        $window.ClickSync(95,94)
        Wait-VirtualDownloadStudio 'VP queue names collection' 241 1
        $window.TypeScore('Соло');$window.Letter(13,[char]13)
        Wait-VirtualDownloadStudio 'VP queue collection name accepted' 241 0
        Wait-VirtualDownloadStudio 'VP queue has one existing collection' 242 1
        Wait-VirtualDownloadStudio 'VP queue collection starts empty' 244 0
        $window.Tap(27)
        Wait-VirtualDownloadStudio 'VP queue closes collection picker' 240 0
        $window.Tap(27)
        Wait-VirtualDownloadStudio 'VP queue returns to Studio' 190 0
        $emptyStamp=Read-VirtualDownloadStamp 'empty'
        Save-VirtualDownloadFile (Join-Path $library 'music.pnlib') 'catalog-virtual-download-library-empty.pnlib'
        Invoke-VirtualDownload 0
        Wait-VirtualDownloadMetric 'VP queue catalog opens explicitly' 0 1
        Wait-VirtualDownloadMetric 'VP queue initial read finishes' 63 0
        Wait-VirtualDownloadMetric 'VP queue initial commands settle' 74 0
        Wait-VirtualDownloadMetric 'VP queue initial profile is available' 64 1
        Wait-VirtualDownloadMetric 'VP queue initial library is available' 67 1
        Wait-VirtualDownloadMetric 'VP queue initial owner is stopped' 60 0
        Wait-VirtualDownloadMetric 'VP queue initial owner has no active job' 61 0
        Wait-VirtualDownloadMetric 'VP queue initial profile has no jobs' 65 0
        Wait-VirtualDownloadMetric 'VP queue initial Studio has 83 notes' 34 83
        Wait-VirtualDownloadMetric 'VP queue initial Studio is clean' 36 0
        Wait-VirtualDownloadMetric 'VP queue initial Studio is Ready' 37 0
        Wait-VirtualDownloadMetric 'VP queue initial private preview is absent' 26 -1
        Read-VirtualDownloadStudioHash 'initial'
        Invoke-VirtualDownload 2
        Invoke-VirtualDownload 19
        $window.TypeScore('fixture')
        Invoke-VirtualDownload 6
        Wait-VirtualDownloadMetric 'VP queue OS sentinel search finishes' 3 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel search has two cards' 2 2
        Invoke-VirtualDownload 100
        Wait-VirtualDownloadMetric 'VP queue OS sentinel selection is visible' 12 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel source is OS' 78 1
        Invoke-VirtualDownload 39
        Wait-VirtualDownloadMetric 'VP queue OS sentinel draft opens' 68 1
        Wait-VirtualDownloadMetric 'VP queue OS sentinel draft provider is OS' 85 1
        Invoke-VirtualDownload 41
        Wait-VirtualDownloadMetric 'VP queue OS sentinel enqueue settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel adds one job' 65 1
        Wait-VirtualDownloadMetric 'VP queue OS sentinel draft closes' 68 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel appears in panel' 2 1
        Wait-VirtualDownloadMetric 'VP queue OS sentinel remains selected' 12 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel job provider is OS' 83 1
        Wait-VirtualDownloadMetric 'VP queue OS sentinel is Waiting' 15 0
        Invoke-VirtualDownload 15
        Wait-VirtualDownloadMetric 'VP queue OS sentinel cancellation settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel becomes Canceled' 15 4
        Wait-VirtualDownloadMetric 'VP queue OS sentinel never starts a fetch' 70 0
        Wait-VirtualDownloadMetric 'VP queue OS sentinel never publishes music' 73 0
        $osStamp=Read-VirtualDownloadOsStamp 'baseline'
        Save-VirtualDownloadFile $osQueue 'catalog-virtual-download-os-baseline.json'
        if([IO.File]::Exists($queue)){throw 'VP store was written before the first VP enqueue'}
        Invoke-VirtualDownload 2
        Invoke-VirtualDownload 8
        Wait-VirtualDownloadMetric 'VP queue switches to VP search source' 6 6
        Invoke-VirtualDownload 19
        $window.TypeScore('fixture')
        Invoke-VirtualDownload 6
        Wait-VirtualDownloadMetric 'VP queue search finishes' 3 0
        Wait-VirtualDownloadMetric 'VP queue search has two cards' 2 2
        Invoke-VirtualDownload 100
        Wait-VirtualDownloadMetric 'VP queue source A row selection is visible' 12 0
        Wait-VirtualDownloadMetric 'VP queue selects source A provider' 78 2
        Invoke-VirtualDownload 39
        Wait-VirtualDownloadMetric 'VP queue draft opens explicitly' 68 1
        Wait-VirtualDownloadMetric 'VP queue draft captures provider A' 85 2
        Wait-VirtualDownloadMetric 'VP queue draft starts at All' 69 0
        Invoke-VirtualDownload 40
        Wait-VirtualDownloadMetric 'VP queue draft selects existing collection' 69 1
        Save-VirtualDownloadFrame 'catalog-virtual-download-draft'
        Invoke-VirtualDownload 42
        Wait-VirtualDownloadMetric 'VP queue canceled draft closes' 68 0
        Wait-VirtualDownloadMetric 'VP queue canceled draft adds no job' 65 1
        Invoke-VirtualDownload 39
        Invoke-VirtualDownload 40
        Wait-VirtualDownloadMetric 'VP queue confirmed A captures collection one' 69 1
        Invoke-VirtualDownload 41
        Wait-VirtualDownloadMetric 'VP queue first enqueue settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue first enqueue publishes one job' 65 2
        Wait-VirtualDownloadMetric 'VP queue first enqueue closes its draft' 68 0
        Wait-VirtualDownloadMetric 'VP queue first enqueue reaches panel rows' 2 2
        Wait-VirtualDownloadMetric 'VP queue first enqueue opens queue tab' 1 3
        Invoke-VirtualDownload 101
        Wait-VirtualDownloadMetric 'VP queue first VP job is visibly selected' 12 1
        Wait-VirtualDownloadMetric 'VP queue first selected job has VP provider' 83 2
        Wait-VirtualDownloadMetric 'VP queue first job waits' 15 0
        Wait-VirtualDownloadMetric 'VP queue first job has no attempt' 70 0
        Invoke-VirtualDownload 2
        Invoke-VirtualDownload 101
        Wait-VirtualDownloadMetric 'VP queue source B row selection is visible' 12 1
        Wait-VirtualDownloadMetric 'VP queue selects source B provider' 78 2
        Invoke-VirtualDownload 39
        Wait-VirtualDownloadMetric 'VP queue B draft captures provider' 85 2
        Wait-VirtualDownloadMetric 'VP queue B destination is explicitly All' 69 0
        Invoke-VirtualDownload 41
        Wait-VirtualDownloadMetric 'VP queue second enqueue settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue second enqueue publishes two jobs' 65 3
        Wait-VirtualDownloadMetric 'VP queue second enqueue closes its draft' 68 0
        Wait-VirtualDownloadMetric 'VP queue second enqueue reaches panel rows' 2 3
        Wait-VirtualDownloadMetric 'VP queue enqueuing does not start owner' 60 0
        Wait-VirtualDownloadMetric 'VP queue enqueuing does not start worker' 61 0
        Wait-VirtualDownloadMetric 'VP queue enqueuing publishes no song' 73 0
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-waiting.json'
        $waitingHash=(Get-FileHash -LiteralPath $queue).Hash
        Invoke-VirtualDownload 101
        Wait-VirtualDownloadMetric 'VP queue active duplicate selects A row' 12 1
        Wait-VirtualDownloadMetric 'VP queue active duplicate selects A row belongs to VP' 83 2
        Invoke-VirtualDownload 39
        Invoke-VirtualDownload 40
        Invoke-VirtualDownload 41
        Wait-VirtualDownloadMetric 'VP queue active duplicate enqueue settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue active duplicate keeps two jobs' 65 3
        Wait-VirtualDownloadMetric 'VP queue active duplicate closes its draft' 68 0
        Wait-VirtualDownloadMetric 'VP queue active duplicate reaches panel rows' 2 3
        if((Get-FileHash -LiteralPath $queue).Hash -ne $waitingHash){throw 'Active duplicate rewrote the durable queue'}
        if((Read-VirtualDownloadStamp 'enqueued') -ne $emptyStamp){throw 'Draft or enqueue changed the Library'}
        $proof.enqueue_no_autostart=$true
        Save-VirtualDownloadFrame 'catalog-virtual-download-waiting'
        Invoke-VirtualDownload 101
        Wait-VirtualDownloadMetric 'VP queue first Start selects A row' 12 1
        Wait-VirtualDownloadMetric 'VP queue first Start selects A row belongs to VP' 83 2
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue explicit Start begins A fetch' 62 1
        Wait-VirtualDownloadMetric 'VP queue worker owns VP provider A' 84 2
        Wait-VirtualDownloadMetric 'VP queue A first fetch increments attempt' 70 1
        # Only metric15 reads panel.jobs(); Runner metrics62/70 cannot prove
        # that the visible Pause control has received its enabled snapshot.
        Wait-VirtualDownloadMetric 'VP queue A Downloading reaches Pause controls' 15 1
        Invoke-VirtualDownload 38
        Wait-VirtualDownloadMetric 'VP queue Pause stops taking new jobs' 60 0
        Invoke-VirtualDownload 13
        Wait-VirtualDownloadMetric 'VP queue closes panel during acquisition' 0 0
        Wait-VirtualDownloadMetric 'VP queue closed panel still owns active work' 61 1
        Wait-VirtualDownloadMetric 'VP queue closed panel retains VP worker provider' 84 2
        Release-VirtualDownloadGate 'panel-close' 0 1
        Wait-VirtualDownloadMetric 'VP queue A completes with panel closed' 72 1
        Wait-VirtualDownloadMetric 'VP queue paused worker finishes' 61 0
        Wait-VirtualDownloadMetric 'VP queue closed owner remains paused' 60 0
        Wait-VirtualDownloadMetric 'VP queue A publishes first library result' 73 1
        Invoke-VirtualDownload 0
        Invoke-VirtualDownload 4
        Wait-VirtualDownloadMetric 'VP queue reopen has two VP jobs and the OS sentinel' 65 3
        Invoke-VirtualDownload 101
        Wait-VirtualDownloadMetric 'VP queue reopen selects completed A row' 12 1
        Wait-VirtualDownloadMetric 'VP queue reopen selects completed A row belongs to VP' 83 2
        Wait-VirtualDownloadMetric 'VP queue A has durable Complete state' 15 2
        Wait-VirtualDownloadMetric 'VP queue A exposes result song one' 75 1
        Invoke-VirtualDownload 102
        Wait-VirtualDownloadMetric 'VP queue paused list selects Waiting B row' 12 2
        Wait-VirtualDownloadMetric 'VP queue paused list selects Waiting B row belongs to VP' 83 2
        Wait-VirtualDownloadMetric 'VP queue Pause leaves B Waiting' 15 0
        Wait-VirtualDownloadMetric 'VP queue Pause leaves B unattempted' 70 0
        Wait-VirtualDownloadMetric 'VP queue A leaves Studio notes intact' 34 83
        Wait-VirtualDownloadMetric 'VP queue A never starts Studio audio' 37 0
        Read-VirtualDownloadStudioHash 'after-panel-close'
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-after-a.json'
        Save-VirtualDownloadFile (Join-Path $library 'music.pnlib') 'catalog-virtual-download-library-a.pnlib'
        $projectA=@(Get-ChildItem -LiteralPath $library -Filter 'pn-song-1-*.pianino' -File)
        if($projectA.Count -ne 1){throw 'VP queue A did not create exactly one managed project'}
        Save-VirtualDownloadFile $projectA[0].FullName 'catalog-virtual-download-song-a.pianino'
        $afterAStamp=Read-VirtualDownloadStamp 'after-a'
        $proof.pause_finishes_current=$true;$proof.panel_close_keeps_owner=$true
        Set-PianinoClientSize 1040 640
        Save-VirtualDownloadFrame 'catalog-virtual-download-paused' 1040 640
        Set-PianinoClientSize 880 520
        Invoke-VirtualDownload 15
        Wait-VirtualDownloadMetric 'VP queue Waiting cancel settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue Waiting cancellation is durable' 15 4
        Wait-VirtualDownloadMetric 'VP queue Waiting cancel preserves zero attempts' 70 0
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-waiting-canceled.json'
        Invoke-VirtualDownload 16
        Wait-VirtualDownloadMetric 'VP queue Waiting retry settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue Waiting retry returns to Waiting' 15 0
        Wait-VirtualDownloadMetric 'VP queue Waiting retry does not fetch' 61 0
        Wait-VirtualDownloadMetric 'VP queue Waiting retry preserves attempts' 70 0
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-waiting-retried.json'
        $proof.waiting_cancel_retry=$true
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue B starts first fetch explicitly' 62 1
        Wait-VirtualDownloadMetric 'VP queue second worker provider is VP' 84 2
        Wait-VirtualDownloadMetric 'VP queue B first attempt is durable' 70 1
        Wait-VirtualDownloadMetric 'VP queue B first Downloading reaches Pause controls' 15 1
        [void](Assert-VirtualDownloadHeld 'fetch-cancel' 1 1)
        Invoke-VirtualDownload 38
        Invoke-VirtualDownload 15
        Wait-VirtualDownloadMetric 'VP queue active cancel commands settle' 74 0
        Wait-VirtualDownloadMetric 'VP queue active cancellation reaches Canceled' 15 4
        Wait-VirtualDownloadMetric 'VP queue active canceled worker retires' 61 0
        Wait-VirtualDownloadMetric 'VP queue active cancellation keeps one completion' 72 1
        Wait-VirtualDownloadMetric 'VP queue active cancellation has no result ID' 75 0
        Wait-VirtualDownloadMetric 'VP queue active cancellation publishes no song' 73 1
        if((Read-VirtualDownloadStamp 'fetch-canceled') -ne $afterAStamp){throw 'Canceled Fetch changed Library bytes or timestamps'}
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-fetch-canceled.json'
        Save-VirtualDownloadFrame 'catalog-virtual-download-canceled'
        $proof.fetch_cancel_no_publication=$true
        Invoke-VirtualDownload 16
        Wait-VirtualDownloadMetric 'VP queue canceled Fetch retry settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue canceled Fetch retry returns Waiting' 15 0
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue B explicit retry starts second fetch' 62 1
        Wait-VirtualDownloadMetric 'VP queue B retry has second durable attempt' 70 2
        Wait-VirtualDownloadMetric 'VP queue B retry Downloading reaches Pause controls' 15 1
        Invoke-VirtualDownload 38
        # Only this exact newly-created sentinel may be deleted by this probe.
        $owned=[IO.File]::Open($blocker,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try {$owned.Write($blockerBytes,0,$blockerBytes.Length);$owned.Flush($true)} finally {$owned.Dispose()}
        $script:virtualDownloadBlockerOwned=$true
        Release-VirtualDownloadGate 'receipt-pending' 1 2
        Wait-VirtualDownloadMetric 'VP queue published result waits for receipt' 62 5
        Wait-VirtualDownloadMetric 'VP queue receipt refusal is visible' 66 1
        Wait-VirtualDownloadMetric 'VP queue receipt failure reaches panel controls' 4 1
        Wait-VirtualDownloadMetric 'VP queue receipt refusal stops owner' 60 0
        Wait-VirtualDownloadMetric 'VP queue receipt has published second result' 73 2
        Wait-VirtualDownloadMetric 'VP queue receipt keeps job Downloading' 15 1
        Wait-VirtualDownloadMetric 'VP queue receipt keeps same attempt' 70 2
        Wait-VirtualDownloadMetric 'VP queue receipt does not invent completion' 72 1
        Wait-VirtualDownloadMetric 'VP queue receipt does not invent EntryId' 75 0
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-receipt-pending.json'
        Save-VirtualDownloadFile $intent 'catalog-virtual-download-published-intent.bin'
        Save-VirtualDownloadFile (Join-Path $library 'music.pnlib') 'catalog-virtual-download-library-b.pnlib'
        $projectB=@(Get-ChildItem -LiteralPath $library -Filter 'pn-song-2-*.pianino' -File)
        if($projectB.Count -ne 1){throw 'VP queue B did not publish exactly one second project'}
        Save-VirtualDownloadFile $projectB[0].FullName 'catalog-virtual-download-song-b.pianino'
        $afterBStamp=Read-VirtualDownloadStamp 'published-before-receipt'
        $receiptHash=(Get-FileHash -LiteralPath $queue).Hash
        Invoke-VirtualDownload 15
        Wait-VirtualDownloadMetric 'VP queue published result rejects late Cancel' 76 0
        Wait-VirtualDownloadMetric 'VP queue rejected Cancel preserves Downloading' 15 1
        if((Get-FileHash -LiteralPath $queue).Hash -ne $receiptHash){throw 'Late Cancel changed a published queue result'}
        Set-PianinoClientSize 1040 640
        Save-VirtualDownloadFrame 'catalog-virtual-download-receipt' 1040 640
        Set-PianinoClientSize 880 520
        [IO.File]::Delete($sourceB)
        if([IO.File]::Exists($sourceB)){throw 'VP source remains before receipt-only Retry'}
        Remove-VirtualDownloadBlocker
        Invoke-VirtualDownload 16
        Wait-VirtualDownloadMetric 'VP queue receipt retry commands settle' 74 0
        Wait-VirtualDownloadMetric 'VP queue receipt retry reaches Complete' 15 2
        Wait-VirtualDownloadMetric 'VP queue receipt retry has no active work' 61 0
        Wait-VirtualDownloadMetric 'VP queue receipt retry exposes song two' 75 2
        Wait-VirtualDownloadMetric 'VP queue receipt retry never adds an attempt' 70 2
        Wait-VirtualDownloadMetric 'VP queue receipt retry keeps publication count' 73 2
        Wait-VirtualDownloadMetric 'VP queue receipt retry has two completions' 72 2
        Wait-VirtualDownloadMetric 'VP queue receipt retry clears error' 66 0
        if((Read-VirtualDownloadStamp 'after-receipt-retry') -ne $afterBStamp){throw 'Receipt-only Retry changed Library bytes or timestamps'}
        if([IO.File]::Exists($intent)){throw 'Completed receipt left a prepared project'}
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-receipt-complete.json'
        if([IO.File]::Exists($sourceB)){throw 'Receipt-only Retry recreated its missing HTML page'}
        [IO.File]::WriteAllBytes($sourceB,$validB)
        if((Get-FileHash -LiteralPath $sourceB).Hash -ne (Get-FileHash -LiteralPath (Join-Path $materialSource 'virtual-piano-fixture-vp-two.html')).Hash){throw 'VP fixture restoration changed HTML bytes'}
        $proof.receipt_retry_without_refetch=$true;$proof.receipt_retry_without_html=$true;$proof.destination_pinned=$true
        if((Read-VirtualDownloadOsStamp 'after-publication') -cne $osStamp){throw 'VP publication or receipt retry changed the OS store'}
        Invoke-VirtualDownload 101
        Wait-VirtualDownloadMetric 'VP queue completed duplicate selects original A row' 12 1
        Wait-VirtualDownloadMetric 'VP queue completed duplicate selects original A row belongs to VP' 83 2
        Invoke-VirtualDownload 39
        Invoke-VirtualDownload 40
        Wait-VirtualDownloadMetric 'VP queue duplicate draft retains target Set1' 69 1
        Invoke-VirtualDownload 41
        Wait-VirtualDownloadMetric 'VP queue completed source enqueue settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue completed source creates third job' 65 4
        Wait-VirtualDownloadMetric 'VP queue completed source closes its draft' 68 0
        Wait-VirtualDownloadMetric 'VP queue completed source reaches panel rows' 2 4
        # The canceled OS record is row zero. End scrolls to the VP duplicate.
        Send-PianinoKey 0x23
        Wait-VirtualDownloadMetric 'VP queue duplicate End selects the fourth row' 12 3
        Wait-VirtualDownloadMetric 'VP queue duplicate End scrolls to the fourth row' 13 1
        Wait-VirtualDownloadMetric 'VP queue duplicate row belongs to VP' 83 2
        Wait-VirtualDownloadMetric 'VP queue new duplicate job starts Waiting' 15 0
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue duplicate explicitly fetches' 62 1
        Wait-VirtualDownloadMetric 'VP queue duplicate publishes Downloading to panel' 15 1
        Invoke-VirtualDownload 38
        Release-VirtualDownloadGate 'duplicate' 2 1
        Wait-VirtualDownloadMetric 'VP queue duplicate completes successfully' 15 2
        Wait-VirtualDownloadMetric 'VP queue duplicate worker retires' 61 0
        Wait-VirtualDownloadMetric 'VP queue duplicate resolves existing song one' 75 1
        Wait-VirtualDownloadMetric 'VP queue duplicate uses one attempt' 70 1
        Wait-VirtualDownloadMetric 'VP queue duplicate records one save call' 73 3
        Wait-VirtualDownloadMetric 'VP queue duplicate has three completed jobs' 72 3
        if((Read-VirtualDownloadStamp 'after-duplicate') -ne $afterBStamp){throw 'Duplicate result changed Library bytes or timestamps'}
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-duplicate-complete.json'
        $proof.duplicate_library_unchanged=$true
        Invoke-VirtualDownload 102
        Wait-VirtualDownloadMetric 'VP queue damaged-source draft selects original B row' 12 2
        Wait-VirtualDownloadMetric 'VP queue damaged-source draft selects original B row belongs to VP' 83 2
        Invoke-VirtualDownload 39
        Wait-VirtualDownloadMetric 'VP queue damaged-source draft captures provider B' 85 2
        Wait-VirtualDownloadMetric 'VP queue damaged-source destination stays All' 69 0
        Invoke-VirtualDownload 41
        Wait-VirtualDownloadMetric 'VP queue damaged-source enqueue settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue damaged-source creates fourth job' 65 5
        Wait-VirtualDownloadMetric 'VP queue damaged-source closes its draft' 68 0
        Wait-VirtualDownloadMetric 'VP queue damaged-source reaches five panel rows' 2 5
        # At 880x520 only three queue rows are visible. End follows the real
        # owned-window keyboard path and scrolls to the fifth row.
        Send-PianinoKey 0x23
        Wait-VirtualDownloadMetric 'VP queue End selects the new fifth row' 12 4
        Wait-VirtualDownloadMetric 'VP queue End scrolls the fifth row into view' 13 2
        Wait-VirtualDownloadMetric 'VP queue final VP row has VP provider' 83 2
        Wait-VirtualDownloadMetric 'VP queue new fourth VP job is Waiting before corruption' 15 0
        Wait-VirtualDownloadMetric 'VP queue new fourth VP job is unattempted before corruption' 70 0
        Wait-VirtualDownloadMetric 'VP queue new fourth VP job has no prior result' 75 0
        [IO.File]::WriteAllBytes($sourceB,$broken)
        Save-VirtualDownloadFile $sourceB 'catalog-virtual-download-rejected.html'
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue damaged-source starts bounded HTML fetch' 62 1
        Wait-VirtualDownloadMetric 'VP queue damaged-source has durable first attempt' 70 1
        Wait-VirtualDownloadMetric 'VP queue damaged-source Downloading reaches Pause controls' 15 1
        Invoke-VirtualDownload 38
        Release-VirtualDownloadGate 'corrupt-source' 3 1
        Wait-VirtualDownloadMetric 'VP queue damaged-source becomes Failed' 15 3
        Wait-VirtualDownloadMetric 'VP queue damaged-source worker retires' 61 0
        Wait-VirtualDownloadMetric 'VP queue damaged-source failure is visible' 66 1
        Wait-VirtualDownloadMetric 'VP queue damaged-source records one attempt' 70 1
        Wait-VirtualDownloadMetric 'VP queue damaged-source has no result' 75 0
        Wait-VirtualDownloadMetric 'VP queue damaged-source never saves Library' 73 3
        if((Read-VirtualDownloadStamp 'after-corrupt-source') -ne $afterBStamp){throw 'Invalid HTML changed Library bytes or timestamps'}
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-failed.json'
        Save-VirtualDownloadFrame 'catalog-virtual-download-failed'
        $proof.corrupt_source_failed=$true
        [IO.File]::WriteAllBytes($sourceB,$validB)
        Invoke-VirtualDownload 16
        Wait-VirtualDownloadMetric 'VP queue failed-source retry settles' 74 0
        Wait-VirtualDownloadMetric 'VP queue failed-source retry waits explicitly' 15 0
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue shutdown scenario reaches Fetch' 62 1
        Wait-VirtualDownloadMetric 'VP queue shutdown scenario persists second attempt' 70 2
        [void](Assert-VirtualDownloadHeld 'process-close' 3 2)
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-before-close.json'
        # Closing the application cancels acquisition, retaining Downloading
        # for Queue::open recovery. Closing only its panel was tested above.
        Close-PianinoRun Ready
        $child.Dispose();$child=$null;$window=$null
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-after-close.json'
        if((Read-VirtualDownloadStamp 'after-process-close') -ne $afterBStamp){throw 'Shutdown acquisition published a late Library result'}
        $child=Start-VirtualDownloadChild 'recovery'
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog queue process recovery'
        Set-PianinoClientSize 880 520
        Invoke-VirtualDownload 0
        Invoke-VirtualDownload 4
        Wait-VirtualDownloadMetric 'VP queue recovery read finishes' 63 0
        Wait-VirtualDownloadMetric 'VP queue recovery commands settle' 74 0
        Wait-VirtualDownloadMetric 'VP queue recovery retains four VP jobs and the OS sentinel' 65 5
        Wait-VirtualDownloadMetric 'VP queue recovery reaches five panel rows' 2 5
        Wait-VirtualDownloadMetric 'VP queue recovery does not start owner' 60 0
        Wait-VirtualDownloadMetric 'VP queue recovery does not acquire worker' 61 0
        Wait-VirtualDownloadMetric 'VP queue restart has no active provider' 84 0
        Wait-VirtualDownloadMetric 'VP queue recovery has three completed jobs' 72 3
        Wait-VirtualDownloadMetric 'VP queue recovery has no new save call' 73 0
        Send-PianinoKey 0x23
        Wait-VirtualDownloadMetric 'VP queue recovery End selects fifth row' 12 4
        Wait-VirtualDownloadMetric 'VP queue recovery End restores visible last row' 13 2
        Wait-VirtualDownloadMetric 'VP queue recovered row has VP provider' 83 2
        Wait-VirtualDownloadMetric 'VP queue recovery turns Downloading into Waiting' 15 0
        Wait-VirtualDownloadMetric 'VP queue recovery retains second attempt' 70 2
        Wait-VirtualDownloadMetric 'VP queue recovery has no fabricated result' 75 0
        Wait-VirtualDownloadMetric 'VP queue recovery preserves Studio notes' 34 83
        Wait-VirtualDownloadMetric 'VP queue recovery preserves clean Studio' 36 0
        Wait-VirtualDownloadMetric 'VP queue recovery keeps Studio silent' 37 0
        Wait-VirtualDownloadMetric 'VP queue recovery creates no private preview' 26 -1
        Read-VirtualDownloadStudioHash 'after-recovery'
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-recovered.json'
        if((Read-VirtualDownloadOsStamp 'after-recovery') -cne $osStamp){throw 'VP recovery changed the OS store'}
        if((Read-VirtualDownloadStamp 'after-recovery') -ne $afterBStamp){throw 'VP queue recovery changed Library bytes or timestamps'}
        Save-VirtualDownloadFrame 'catalog-virtual-download-recovered'
        $proof.restart_waiting_no_autostart=$true
        Invoke-VirtualDownload 37
        Wait-VirtualDownloadMetric 'VP queue recovered job starts only explicitly' 62 1
        Wait-VirtualDownloadMetric 'VP queue resumed Fetch increments third attempt' 70 3
        Release-VirtualDownloadGate 'recovery' 3 3
        Wait-VirtualDownloadMetric 'VP queue recovered job completes' 15 2
        Wait-VirtualDownloadMetric 'VP queue recovered worker retires' 61 0
        Wait-VirtualDownloadMetric 'VP queue drained owner stops automatically' 60 0
        Wait-VirtualDownloadMetric 'VP queue recovered result retains song two' 75 2
        Wait-VirtualDownloadMetric 'VP queue recovered run has four completions' 72 4
        Wait-VirtualDownloadMetric 'VP queue recovery records one verified save' 73 1
        Wait-VirtualDownloadMetric 'VP queue recovery finishes without error' 66 0
        Wait-VirtualDownloadMetric 'VP queue final Studio still has 83 notes' 34 83
        Wait-VirtualDownloadMetric 'VP queue final Studio stays clean' 36 0
        Wait-VirtualDownloadMetric 'VP queue final Studio stays Ready' 37 0
        Read-VirtualDownloadStudioHash 'final'
        if((Read-VirtualDownloadStamp 'final') -ne $afterBStamp){throw 'Recovered duplicate rewrote Library bytes or timestamps'}
        if([IO.File]::Exists($intent) -or [IO.File]::Exists($blocker)){throw 'VP queue final state left an owned publication stage'}
        Save-VirtualDownloadFile $queue 'catalog-virtual-download-final.json'
        Save-VirtualDownloadFile (Join-Path $library 'music.pnlib') 'catalog-virtual-download-library-final.pnlib'
        if((Read-VirtualDownloadOsStamp 'final') -cne $osStamp){throw 'VP queue work changed OS bytes or timestamps'}
        Save-VirtualDownloadFile $osQueue 'catalog-virtual-download-os-final.json'
        $proof.os_store_unchanged=$true;$proof.studio_preserved=$true
        Close-PianinoRun Ready
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 2){throw 'VP queue probe did not complete two clean owned-process exits'}
        $proof.passed=$true
        Write-Host "CATALOG_VIRTUAL_DOWNLOAD_WINDOW_PASS $($proof.checks.Count) native checks, $($proof.captures.Count) owned-client frames, two clean exits; local HTML fixtures, no live HTTP or physical audio"
    } catch {
        $failure=$_
        try {Save-VirtualDownloadFailure $failure.Exception.Message}
        catch {Write-Warning "Queue failure diagnostics unavailable: $($_.Exception.Message)"}
        throw $failure
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'VP queue owner unavailable during cleanup'}}
                if(!$child.WaitForExit(3000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
        Remove-VirtualDownloadBlocker
    }
}
