# T16 material proof. Two tiny local sequences, owned window messages and the
# simulated --ci player; no live request, desktop input or audio device.
function Wait-MaterialMetric([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+6000
    do {
        $value=$window.Catalog($Metric)
        if($value -eq $Expected){
            $evidence.catalog_material.checks.Add([ordered]@{step=$Step;surface='catalog';metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog material $Step. Metric $Metric expected $Expected, observed $value."
}

function Wait-MaterialStudio([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+5000
    do {
        $value=$window.Practice($Metric)
        if($value -eq $Expected){
            $evidence.catalog_material.checks.Add([ordered]@{step=$Step;surface='studio';metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog material $Step. Studio metric $Metric expected $Expected, observed $value."
}

function Invoke-Material([int]$Operation) {
    if($window.CatalogEvent($Operation) -ne 1){throw "Catalog material action $Operation was refused"}
}

function Start-MaterialChild([string]$Stage) {
    # E opens the editor only in the explicitly requested extended preset.
    # Ordinary startup intentionally assigns just the transport shortcuts.
    if($launch.ArgumentList.Count -ne 4 -or $launch.ArgumentList[0] -ne '--ci' -or
       $launch.ArgumentList[1] -ne '--extended-keys'){
        throw 'Material probe requires the explicit extended shortcut preset'
    }
    $evidence.catalog_material.launches.Add([ordered]@{
        stage=$Stage;ci=$true;shortcut_profile='extended'
        input_sha256=(Get-FileHash -LiteralPath $launch.ArgumentList[3]).Hash.ToLowerInvariant()
    })
    return [Diagnostics.Process]::Start($launch)
}

function Read-MaterialHash([string]$Step,[string]$Kind,[int]$First) {
    $bytes=[Collections.Generic.List[byte]]::new()
    for($i=0;$i -lt 8;$i++){
        # Query returns a signed Int32; preserve its exact little-endian bits.
        $bytes.AddRange([BitConverter]::GetBytes([int]$window.Catalog($First+$i)))
    }
    $hash=[Convert]::ToHexString($bytes.ToArray()).ToLowerInvariant()
    $evidence.catalog_material.hashes.Add([ordered]@{step=$Step;kind=$Kind;sha256=$hash})
    return $hash
}

function Save-MaterialFrame([string]$Name,[int]$Width=880,[int]$Height=520) {
    $size=$window.Client()
    if($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -ne 96 -or $window.State() -ne 'Ready'){
        throw "Unexpected material geometry or Studio state before $Name"
    }
    $bitmap=Get-PianinoBitmap $window $Width $Height $Name -Direct
    try {
        $rect=[Drawing.Rectangle]::new(0,0,$Width,$Height)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {
            $colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,$Width,$Height)
        } finally {$bitmap.UnlockBits($data)}
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){throw "Blank material frame: $Name"}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate material frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $evidence.catalog_material.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Save-MaterialFile([string]$Path,[string]$Name) {
    $dest=Join-Path $OutputDir $Name
    [IO.File]::Copy($Path,$dest)
    $evidence.catalog_material.files.Add([ordered]@{
        file=$Name;sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()
    })
}

function Get-MaterialStamp([string]$Directory) {
    $files=@(Get-ChildItem -LiteralPath $Directory -File | Where-Object {$_.Name -eq 'music.pnlib' -or $_.Extension -eq '.pianino'} | Sort-Object Name)
    return (($files | ForEach-Object {
        "$($_.Name)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)|$((Get-FileHash -LiteralPath $_.FullName).Hash)"
    }) -join "`n")
}

function Wait-MaterialExport([string]$Path,[string]$Hash) {
    $deadline=$clock.ElapsedMilliseconds+5000
    while(-not [IO.File]::Exists($Path)){
        if($clock.ElapsedMilliseconds -ge $deadline){throw 'Material original export was not created'}
        Start-Sleep -Milliseconds 12
    }
    if((Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant() -ne $Hash){throw 'Material exported original bytes differ'}
}

function Test-CatalogMaterialIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'CatalogMaterialProof')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Local')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $profile=[IO.Directory]::CreateDirectory((Join-Path $root 'NeonPreview')).FullName
    $fetch=[IO.Directory]::CreateDirectory((Join-Path $root 'Fetch')).FullName
    $material=[IO.Directory]::CreateDirectory((Join-Path $root 'Material')).FullName
    $fetchSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_fetch/fixtures')).ProviderPath
    $materialSource=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_material/fixtures')).ProviderPath
    [IO.File]::Copy((Join-Path $fetchSource 'online-sequencer.html'),(Join-Path $fetch 'online-sequencer.html'))
    foreach($name in 'online-sequencer-318701.html','online-sequencer-318701-r7.sequence','online-sequencer-318702.html','online-sequencer-318702-r8.sequence'){
        [IO.File]::Copy((Join-Path $materialSource $name),(Join-Path $material $name))
    }
    $originalHash='6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9'
    $raw=Join-Path $root 'explicit.sequence'
    # E07 now opens the same reviewed D02 export as ordinary users. Keep
    # its explicit new destination separate from the catalog-card raw copy.
    $recovered=Join-Path $root 'reviewed-recovered.sequence'
    $broken=[byte[]](0x12,0x40,0x08)
    $brokenHash=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($broken)).ToLowerInvariant()
    $beforeRuns=$evidence.closed_runs.Count
    $proof=[ordered]@{
        schema='pianino.catalog-material.native.v1';fixture_material=$true
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        live_network_verified=$false;download_queue_execution_verified=$false
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new();hashes=[Collections.Generic.List[object]]::new()
        launches=[Collections.Generic.List[object]]::new()
        preparation_no_autoaudio=$false;preparation_preserves_studio=$false
        canceled_generation_refused=$false;private_preview_independent=$false
        saved_destination_pinned=$false;repeat_save_unchanged=$false
        damaged_source_exportable=$false;export_existing_refused=$false
        dirty_studio_refused=$false;explicit_open_verified=$false;restarted_source_recovered=$false
        clean_exits=0;passed=$false
    }
    $evidence['catalog_material']=$proof
    Save-MaterialFile (Join-Path $fetch 'online-sequencer.html') 'catalog-material-search.html'
    Save-MaterialFile (Join-Path $material 'online-sequencer-318701.html') 'catalog-material-source-318701.html'
    Save-MaterialFile (Join-Path $material 'online-sequencer-318702.html') 'catalog-material-source-318702.html'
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
    $launch.Environment['PIANINO_CATALOG_MATERIAL_DELAY_MS']='400'
    $launch.Environment['PIANINO_CATALOG_ORIGINAL_OUTPUT']=$raw
    $launch.Environment['PIANINO_EXPORT_TARGET']=$recovered
    [void]$launch.Environment.Remove('PIANINO_CATALOG_OFFLINE')
    $child=Start-MaterialChild 'initial'
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog material isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        # Create actual existing collections through the same UI as a user.
        # R2 compact Studio: the visible Compositions button is in the
        # score toolbar (y=186..218 at this explicitly owned 880x520 size).
        $window.ClickSync(512,202)
        Wait-MaterialStudio 'Material opens private My Music' 190 1
        # R2 workspace puts the library filter row at y=142. The collection
        # picker itself keeps its Create button at y=94.
        $window.ClickSync(435,142)
        Wait-MaterialStudio 'Material opens collection picker' 240 1
        $window.ClickSync(95,94)
        Wait-MaterialStudio 'Material names first collection' 241 1
        $window.TypeScore('Соло');$window.Letter(13,[char]13)
        Wait-MaterialStudio 'Material first name accepted' 241 0
        Wait-MaterialStudio 'Material first collection exists' 242 1
        Wait-MaterialStudio 'Material first collection is empty' 244 0
        $window.ClickSync(95,94)
        Wait-MaterialStudio 'Material names second collection' 241 1
        $window.TypeScore('Позже');$window.Letter(13,[char]13)
        Wait-MaterialStudio 'Material second name accepted' 241 0
        Wait-MaterialStudio 'Material two collections exist' 242 2
        Wait-MaterialStudio 'Material second collection is empty' 244 0
        $window.Tap(27)
        Wait-MaterialStudio 'Material closes collection picker' 240 0
        $window.Tap(27)
        Wait-MaterialStudio 'Material returns to Studio' 190 0
        Invoke-Material 0
        Wait-MaterialMetric 'Material catalog opens explicitly' 0 1
        Wait-MaterialMetric 'Material is closed before Prepare' 20 0
        Wait-MaterialMetric 'Material has no private player initially' 26 -1
        Wait-MaterialMetric 'Material initial Studio has 83 notes' 34 83
        Wait-MaterialMetric 'Material initial Studio is clean' 36 0
        Wait-MaterialMetric 'Material initial Studio is Ready' 37 0
        $studioHash=Read-MaterialHash 'Initial Studio source' 'studio' 48
        if($studioHash -ne $evidence.midi_sha256){throw 'Material initial Studio source identity differs'}
        Invoke-Material 2
        Invoke-Material 19
        $window.TypeScore('fixture')
        Invoke-Material 6
        Wait-MaterialMetric 'Material search finishes' 3 0
        Wait-MaterialMetric 'Material search contains two cards' 2 2
        Invoke-Material 100
        Wait-MaterialMetric 'Material selects first item' 39 318701
        Invoke-Material 24
        Wait-MaterialMetric 'Material Prepare opens details' 20 1
        Wait-MaterialMetric 'Material preparation is cancelable' 21 1
        Invoke-Material 26
        Wait-MaterialMetric 'Material cancel clears active generation' 21 0
        Start-Sleep -Milliseconds 150
        Wait-MaterialMetric 'Material retired completion stays unaccepted' 22 0
        Wait-MaterialMetric 'Material cancellation does not start preview' 26 -1
        $proof.canceled_generation_refused=$true
        Invoke-Material 26
        Wait-MaterialMetric 'Material explicit retry is pending' 21 1
        Wait-MaterialMetric 'Material explicit retry prepares a project' 22 1
        Wait-MaterialMetric 'Material preparation finishes' 21 0
        Wait-MaterialMetric 'Material preparation has no error' 23 0
        Wait-MaterialMetric 'Material native source has two notes' 24 2
        Wait-MaterialMetric 'Material keyboard projection has two notes' 25 2
        Wait-MaterialMetric 'Material retains all original bytes' 38 46
        Wait-MaterialMetric 'Material preparation never starts preview' 26 -1
        Wait-MaterialMetric 'Material first captured identity' 32 318701
        Wait-MaterialMetric 'Material private library starts empty' 27 0
        Wait-MaterialMetric 'Material initial destination is All' 28 0
        Wait-MaterialMetric 'Material preparation retains Studio notes' 34 83
        Wait-MaterialMetric 'Material preparation retains Studio phase' 37 0
        if((Read-MaterialHash 'First prepared source' 'source' 40) -ne $originalHash){throw 'Prepared original hash differs'}
        if((Read-MaterialHash 'Studio after preparation' 'studio' 48) -ne $studioHash){throw 'Preparation replaced Studio'}
        $proof.preparation_no_autoaudio=$true
        Save-MaterialFrame 'catalog-material-ready'
        Invoke-Material 32
        Wait-MaterialMetric 'Material explicit raw export finishes' 29 0
        Wait-MaterialMetric 'Material explicit raw export succeeds' 23 0
        Wait-MaterialExport $raw $originalHash
        Save-MaterialFile $raw 'catalog-material-original.sequence'
        Invoke-Material 32
        Wait-MaterialMetric 'Material repeated raw export finishes' 29 0
        Wait-MaterialMetric 'Material refuses replacing an existing raw file' 23 1
        Wait-MaterialExport $raw $originalHash
        $proof.export_existing_refused=$true
        Invoke-Material 27
        Wait-MaterialMetric 'Material explicit preview starts privately' 26 2
        Invoke-Material 27
        Wait-MaterialMetric 'Material private preview pauses' 26 3
        Wait-MaterialMetric 'Material first private owner' 33 318701
        Invoke-Material 25
        Wait-MaterialMetric 'Material Back returns to results' 20 0
        Invoke-Material 101
        Wait-MaterialMetric 'Material second card selected' 39 318702
        Wait-MaterialMetric 'Material selection keeps old private owner' 33 318701
        Wait-MaterialMetric 'Material selection keeps old private phase' 26 3
        Invoke-Material 24
        Wait-MaterialMetric 'Material second preparation becomes ready' 22 1
        Wait-MaterialMetric 'Material second captured identity' 32 318702
        Wait-MaterialMetric 'Material second preparation keeps private owner' 33 318701
        Wait-MaterialMetric 'Material second preparation keeps private pause' 26 3
        Wait-MaterialMetric 'Material second preparation preserves Studio' 34 83
        if((Read-MaterialHash 'Second prepared source' 'source' 40) -ne $originalHash){throw 'Second source bytes differ'}
        Set-PianinoClientSize 1040 640
        Save-MaterialFrame 'catalog-material-independent' 1040 640
        Set-PianinoClientSize 880 520
        Invoke-Material 27
        Wait-MaterialMetric 'Material explicit preview replaces private owner' 33 318702
        Wait-MaterialMetric 'Material second private preview starts' 26 2
        Invoke-Material 28
        Wait-MaterialMetric 'Material private Stop completes' 26 4
        Wait-MaterialMetric 'Material private audition never starts Studio' 37 0
        $proof.private_preview_independent=$true
        Invoke-Material 29
        Wait-MaterialMetric 'Material captures first collection destination' 28 1
        Invoke-Material 25
        Invoke-Material 100
        Wait-MaterialMetric 'Material changes selection before Save' 39 318701
        Invoke-Material 34
        Wait-MaterialMetric 'Material Resume keeps second prepared item' 32 318702
        Wait-MaterialMetric 'Material Resume keeps captured destination' 28 1
        Invoke-Material 30
        Wait-MaterialMetric 'Material Save finishes' 29 0
        Wait-MaterialMetric 'Material Save succeeds once' 31 1
        Wait-MaterialMetric 'Material Save creates one library song' 27 1
        Wait-MaterialMetric 'Material Save publishes song identity' 30 1
        Wait-MaterialMetric 'Material Save preserves destination ID' 28 1
        Wait-MaterialMetric 'Material Save preserves Studio notes' 34 83
        Wait-MaterialMetric 'Material Save preserves Studio clean state' 36 0
        if((Read-MaterialHash 'Studio after Save' 'studio' 48) -ne $studioHash){throw 'Save replaced Studio'}
        $songs=@(Get-ChildItem -LiteralPath $library -Filter '*.pianino' -File)
        if($songs.Count -ne 1){throw 'Material Save wrote an unexpected project count'}
        $savedPath=$songs[0].FullName
        $savedStamp=Get-MaterialStamp $library
        Invoke-Material 30
        Wait-MaterialMetric 'Material repeated Save finishes' 29 0
        Wait-MaterialMetric 'Material repeated Save succeeds without duplication' 31 2
        Wait-MaterialMetric 'Material repeated Save retains one song' 27 1
        Wait-MaterialMetric 'Material repeated Save retains song ID' 30 1
        if((Get-MaterialStamp $library) -cne $savedStamp){throw 'Material duplicate Save rewrote project or index'}
        $proof.repeat_save_unchanged=$true
        $proof.saved_destination_pinned=$true
        Save-MaterialFrame 'catalog-material-saved'
        Save-MaterialFile $savedPath 'catalog-material-saved.pianino'
        Save-MaterialFile (Join-Path $library 'music.pnlib') 'catalog-material-library.pnlib'
        # A received but invalid sequence remains available as exact raw bytes.
        [IO.File]::WriteAllBytes((Join-Path $material 'online-sequencer-318701-r7.sequence'),$broken)
        Invoke-Material 25
        Invoke-Material 100
        Invoke-Material 24
        Wait-MaterialMetric 'Material damaged source preparation finishes' 21 0
        Wait-MaterialMetric 'Material damaged source is not playable' 22 0
        Wait-MaterialMetric 'Material damaged source shows an error' 23 1
        Wait-MaterialMetric 'Material damaged source bytes survive' 38 3
        Wait-MaterialMetric 'Material damaged source has no saved identity' 30 0
        if((Read-MaterialHash 'Rejected source' 'source' 40) -ne $brokenHash){throw 'Rejected source hash differs'}
        Invoke-Material 27
        Invoke-Material 30
        Wait-MaterialMetric 'Material damaged source cannot create a song' 27 1
        Wait-MaterialMetric 'Material damaged source cannot start preview' 26 4
        Save-MaterialFrame 'catalog-material-rejected'
        [IO.File]::Delete($raw)
        Invoke-Material 32
        Wait-MaterialMetric 'Material damaged raw export finishes' 29 0
        Wait-MaterialExport $raw $brokenHash
        Save-MaterialFile $raw 'catalog-material-rejected.sequence'
        $proof.damaged_source_exportable=$true
        [IO.File]::Copy((Join-Path $materialSource 'online-sequencer-318701-r7.sequence'),(Join-Path $material 'online-sequencer-318701-r7.sequence'),$true)
        Invoke-Material 26
        Wait-MaterialMetric 'Material explicit retry recovers valid source' 22 1
        Wait-MaterialMetric 'Material retry keeps Studio Ready' 37 0
        if((Read-MaterialHash 'Studio after refused preparation' 'studio' 48) -ne $studioHash){throw 'Rejected preparation changed Studio'}
        $proof.preparation_preserves_studio=$true
        Invoke-Material 25
        Invoke-Material 13
        Wait-MaterialMetric 'Material closes catalog explicitly' 0 0
        Close-PianinoRun Ready
        $child.Dispose();$child=$null;$window=$null

        $launch.Environment['PIANINO_PAUSE_LOCAL_LOAD']=[IO.Path]::GetFileName($savedPath)
        $child=Start-MaterialChild 'dirty'
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog material dirty Studio restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $window.Tap(0x45)
        Wait-MaterialStudio 'Material opens source editor' 30 1
        $beforeVelocity=$window.Practice(33)
        $window.Tap(13);$window.Tap(0x56);$window.Tap(13)
        Wait-MaterialStudio 'Material creates one unsaved edit' 42 1
        $afterVelocity=$window.Practice(33)
        if($beforeVelocity -lt 1 -or $beforeVelocity -ge 127 -or $afterVelocity -ne $beforeVelocity+1){throw 'Material dirty fixture did not change velocity'}
        $proof['dirty']=[ordered]@{before_velocity=$beforeVelocity;after_velocity=$afterVelocity}
        $window.Tap(27)
        Wait-MaterialStudio 'Material leaves dirty source editor' 30 0
        Invoke-Material 0
        Invoke-Material 2
        Invoke-Material 6
        Wait-MaterialMetric 'Material restarted search finishes' 3 0
        Wait-MaterialMetric 'Material restarted search restores cards' 2 2
        Invoke-Material 101
        Invoke-Material 24
        Wait-MaterialMetric 'Material prepares beside dirty Studio' 22 1
        Wait-MaterialMetric 'Material restart reads saved library' 27 1
        Wait-MaterialMetric 'Material dirty Studio stays dirty' 36 1
        Wait-MaterialMetric 'Material dirty preparation remains silent' 26 -1
        Invoke-Material 30
        Wait-MaterialMetric 'Material dirty duplicate Save finishes' 29 0
        Wait-MaterialMetric 'Material dirty duplicate Save finds existing song' 30 1
        if((Get-MaterialStamp $library) -cne $savedStamp){throw 'Dirty duplicate Save rewrote the library'}
        Invoke-Material 31
        Wait-MaterialMetric 'Material dirty Open remains in catalog' 0 1
        Wait-MaterialMetric 'Material dirty Open displays refusal' 23 1
        Wait-MaterialMetric 'Material dirty Open preserves dirty flag' 36 1
        Wait-MaterialMetric 'Material dirty Open preserves 83 notes' 34 83
        Wait-MaterialStudio 'Material dirty Open preserves the edit' 42 1
        if($window.Practice(33) -ne $afterVelocity){throw 'Material refused Open lost edited velocity'}
        if((Read-MaterialHash 'Studio after dirty Open refusal' 'studio' 48) -ne $studioHash){throw 'Refused Open replaced the archived source'}
        $proof.dirty_studio_refused=$true
        Save-MaterialFrame 'catalog-material-dirty-refused'
        Invoke-Material 25
        Invoke-Material 13
        $window.Tap(0x45);$window.Tap(0x5a);$window.Tap(27)
        Wait-MaterialStudio 'Material Undo clears the unsaved edit' 42 0
        Invoke-Material 0
        Invoke-Material 2
        Invoke-Material 6
        Wait-MaterialMetric 'Material final search finishes' 3 0
        Wait-MaterialMetric 'Material final search has two cards' 2 2
        Invoke-Material 101
        Invoke-Material 24
        Wait-MaterialMetric 'Material final prepared project is ready' 22 1
        Wait-MaterialMetric 'Material Studio is clean before explicit Open' 36 0
        Invoke-Material 30
        Wait-MaterialMetric 'Material final duplicate Save finishes' 29 0
        Wait-MaterialMetric 'Material final Save identifies the same song' 30 1
        $loading=[ordered]@{
            library_sha256_before=(Get-FileHash -LiteralPath (Join-Path $library 'music.pnlib')).Hash.ToLowerInvariant()
            saved_sha256=(Get-FileHash -LiteralPath $savedPath).Hash.ToLowerInvariant()
            studio_sha256_before=Read-PianinoLoadingSourceHash
        }
        $evidence.document_loading['catalog']=$loading
        Invoke-Material 31
        Wait-PianinoLoadingState 'catalog-held' 4 0 1 0 0 83 -1 0 0 0 2
        Measure-PianinoLoading 'catalog-held'
        Save-PianinoLoadingFrame 'loading-catalog-held'
        $window.Tap(27)
        Wait-PianinoLoadingState 'catalog-cancelled' 4 2 1 1 0 83 -1 0 0
        if($window.Catalog(0) -ne 1 -or $window.Catalog(26) -ne -1 -or
            (Get-MaterialStamp $library) -cne $savedStamp){throw 'Cancelled saved Open closed the panel, started audio or wrote the library'}
        $loading['studio_sha256_after_cancel']=Read-PianinoLoadingSourceHash
        # The worker already owns the original, valid library revision. A
        # changed index must prevent publication even after decode succeeds.
        Invoke-Material 31
        Wait-PianinoLoadingState 'catalog-stale-held' 4 0 1 1 0 83 -1 0 0 0 2
        $indexPath=Join-Path $library 'music.pnlib'
        $indexBytes=[IO.File]::ReadAllBytes($indexPath)
        $indexTime=[IO.File]::GetLastWriteTimeUtc($indexPath)
        $changedIndex=[byte[]]$indexBytes.Clone()
        $changedIndex[-1]=$changedIndex[-1] -bxor 1
        try {
            [IO.File]::WriteAllBytes($indexPath,$changedIndex)
            $loading['library_mutated_sha256']=(Get-FileHash -LiteralPath $indexPath).Hash.ToLowerInvariant()
            [void]$window.Practice(690,1)
            Wait-PianinoLoadingState 'catalog-stale-refused' 4 3 1 1 1 83 -1 0 0
            if($window.Catalog(0) -ne 1 -or $window.Catalog(23) -ne 1 -or $window.Catalog(26) -ne -1){
                throw 'Stale saved Open did not retain a silent catalog with an explicit refusal'
            }
            $loading['studio_sha256_after_stale']=Read-PianinoLoadingSourceHash
            Save-PianinoLoadingFrame 'loading-catalog-stale'
        } finally {
            [IO.File]::WriteAllBytes($indexPath,$indexBytes)
            [IO.File]::SetLastWriteTimeUtc($indexPath,$indexTime)
        }
        $loading['library_sha256_after']=(Get-FileHash -LiteralPath $indexPath).Hash.ToLowerInvariant()
        if((Get-MaterialStamp $library) -cne $savedStamp){throw 'Stale saved Open changed the project or restored index'}
        $loading['files_unchanged']=$true
        Invoke-Material 31
        Wait-PianinoLoadingState 'catalog-retry-held' 4 0 1 1 1 83 -1 0 0 0 2
        [void]$window.Practice(690,1)
        Wait-PianinoLoadingState 'catalog-installed' 4 1 2 1 1 2 4 0 1
        Wait-MaterialMetric 'Material explicit Open closes catalog' 0 0
        Wait-MaterialStudio 'Material explicit Open installs two keyboard notes' 70 2
        Wait-MaterialStudio 'Material explicit Open retains four native events' 46 4
        Wait-MaterialStudio 'Material explicit Open does not audition' 43 0
        Wait-PianinoState Ready 'Material explicit saved document Ready'
        Save-MaterialFrame 'catalog-material-studio'
        Invoke-Material 0
        Wait-MaterialMetric 'Material saved Studio has two original notes' 34 2
        Wait-MaterialMetric 'Material saved Studio is clean' 36 0
        Wait-MaterialMetric 'Material explicit Open leaves no private preview' 26 -1
        $savedSourceHash=Read-MaterialHash 'Studio after explicit Open' 'studio' 48
        if($savedSourceHash -eq $studioHash){throw 'Explicit Open did not install the saved source'}
        Invoke-Material 13
        $window.Tap(0x45);$window.Tap(0x49)
        $handle=$window.WindowHandle.ToInt64()
        & python -B (Join-Path $PSScriptRoot 'catalog_source_export.py') $child.Id $handle $recovered $originalHash (Join-Path $OutputDir 'source-opened')
        if($LASTEXITCODE -ne 0){throw 'Material restored source D02 review and save failed'}
        Wait-MaterialExport $recovered $originalHash
        Save-MaterialFile $recovered 'catalog-material-opened.sequence'
        $window.Tap(27)
        $proof.explicit_open_verified=$true
        Close-PianinoRun Ready
        $child.Dispose();$child=$null;$window=$null

        # Reopen the standalone saved file, with its original fixture absent.
        [IO.File]::Delete($recovered)
        [IO.Directory]::Delete($material,$true)
        $launch.ArgumentList.Clear()
        foreach($arg in @('--ci','--extended-keys',$Bank,$savedPath)){$launch.ArgumentList.Add($arg)}
        [void]$launch.Environment.Remove('PIANINO_PAUSE_LOCAL_LOAD')
        $child=Start-MaterialChild 'standalone'
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Catalog material standalone restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-MaterialStudio 'Material standalone project restores two notes' 70 2
        Wait-MaterialStudio 'Material standalone project restores four events' 46 4
        Wait-MaterialStudio 'Material standalone restart stays silent' 43 0
        Invoke-Material 0
        Wait-MaterialMetric 'Material standalone Studio is clean' 36 0
        if((Read-MaterialHash 'Studio after standalone restart' 'studio' 48) -ne $savedSourceHash){throw 'Restart changed the saved source'}
        Invoke-Material 13
        $window.Tap(0x45);$window.Tap(0x49)
        $handle=$window.WindowHandle.ToInt64()
        & python -B (Join-Path $PSScriptRoot 'catalog_source_export.py') $child.Id $handle $recovered $originalHash (Join-Path $OutputDir 'source-reopened')
        if($LASTEXITCODE -ne 0){throw 'Material standalone source D02 review and save failed'}
        Wait-MaterialExport $recovered $originalHash
        Save-MaterialFile $recovered 'catalog-material-reopened.sequence'
        Save-MaterialFrame 'catalog-material-reopened'
        $window.Tap(27)
        if((Get-MaterialStamp $library) -cne $savedStamp){throw 'Opening or exporting a saved material rewrote its library'}
        $proof.restarted_source_recovered=$true
        Close-PianinoRun Ready
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 3){throw 'Material did not complete three clean process exits'}
        $proof.passed=$true
        Write-Host "CATALOG_MATERIAL_WINDOW_PASS $($proof.checks.Count) checks, $($proof.captures.Count) owned-client frames, three clean exits; local material only"
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'Material owner unavailable during cleanup'}}
                if(!$child.WaitForExit(2000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
    }
}
