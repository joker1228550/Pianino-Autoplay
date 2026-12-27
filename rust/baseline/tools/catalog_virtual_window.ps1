# T16 Virtual Piano proof. Tiny local HTML pages, owned window messages and the
# simulated --ci player; no live request, desktop input or audio device.
function Wait-VirtualMetric([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+6000
    do {
        $value=$window.Catalog($Metric)
        if($value -eq $Expected){
            $evidence.catalog_virtual.checks.Add([ordered]@{step=$Step;surface='catalog';metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog virtual $Step. Metric $Metric expected $Expected, observed $value."
}

function Wait-VirtualStudio([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+5000
    do {
        $value=$window.Practice($Metric)
        if($value -eq $Expected){
            $evidence.catalog_virtual.checks.Add([ordered]@{step=$Step;surface='studio';metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Catalog virtual $Step. Studio metric $Metric expected $Expected, observed $value."
}

function Invoke-Virtual([int]$Operation) {
    if($window.CatalogEvent($Operation) -ne 1){throw "Catalog virtual action $Operation was refused"}
}

function Start-VirtualChild([string]$Stage) {
    # E opens the editor only in the explicitly requested extended preset.
    # Ordinary startup intentionally assigns just the transport shortcuts.
    if($launch.ArgumentList.Count -ne 4 -or $launch.ArgumentList[0] -ne '--ci' -or
       $launch.ArgumentList[1] -ne '--extended-keys'){
        throw 'Virtual probe requires the explicit extended shortcut preset'
    }
    $evidence.catalog_virtual.launches.Add([ordered]@{
        stage=$Stage;ci=$true;shortcut_profile='extended'
        input_sha256=(Get-FileHash -LiteralPath $launch.ArgumentList[3]).Hash.ToLowerInvariant()
    })
    return [Diagnostics.Process]::Start($launch)
}

function Read-VirtualHash([string]$Step,[string]$Kind,[int]$First) {
    $bytes=[Collections.Generic.List[byte]]::new()
    for($i=0;$i -lt 8;$i++){
        # Query returns a signed Int32; preserve its exact little-endian bits.
        $bytes.AddRange([BitConverter]::GetBytes([int]$window.Catalog($First+$i)))
    }
    $hash=[Convert]::ToHexString($bytes.ToArray()).ToLowerInvariant()
    $evidence.catalog_virtual.hashes.Add([ordered]@{step=$Step;kind=$Kind;sha256=$hash})
    return $hash
}

function Save-VirtualFrame([string]$Name,[int]$Width=880,[int]$Height=520) {
    $size=$window.Client()
    if($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -ne 96 -or $window.State() -ne 'Ready'){
        throw "Unexpected virtual geometry or Studio state before $Name"
    }
    $bitmap=Get-PianinoBitmap $window $Width $Height $Name -Direct
    try {
        $rect=[Drawing.Rectangle]::new(0,0,$Width,$Height)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {
            $colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,$Width,$Height)
        } finally {$bitmap.UnlockBits($data)}
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){throw "Blank virtual frame: $Name"}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate virtual frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $evidence.catalog_virtual.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Save-VirtualFile([string]$Path,[string]$Name) {
    $dest=Join-Path $OutputDir $Name
    [IO.File]::Copy($Path,$dest)
    $evidence.catalog_virtual.files.Add([ordered]@{
        file=$Name;sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()
    })
}

function Get-VirtualStamp([string]$Directory) {
    $files=@(Get-ChildItem -LiteralPath $Directory -File | Where-Object {$_.Name -eq 'music.pnlib' -or $_.Extension -eq '.pianino'} | Sort-Object Name)
    return (($files | ForEach-Object {
        "$($_.Name)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)|$((Get-FileHash -LiteralPath $_.FullName).Hash)"
    }) -join "`n")
}

function Wait-VirtualExport([string]$Path,[string]$Hash) {
    $deadline=$clock.ElapsedMilliseconds+5000
    while(-not [IO.File]::Exists($Path)){
        if($clock.ElapsedMilliseconds -ge $deadline){throw 'Virtual original export was not created'}
        Start-Sleep -Milliseconds 12
    }
    if((Get-FileHash -LiteralPath $Path).Hash.ToLowerInvariant() -ne $Hash){throw 'Virtual exported original bytes differ'}
}

function Test-CatalogVirtualIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'CatalogVirtualProof')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Local')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $profile=[IO.Directory]::CreateDirectory((Join-Path $root 'NeonPreview')).FullName
    $fetch=[IO.Directory]::CreateDirectory((Join-Path $root 'Fetch')).FullName
    $material=[IO.Directory]::CreateDirectory((Join-Path $root 'Material')).FullName
    $source=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../crates/neon/src/catalog_virtual_fetch/fixtures')).ProviderPath
    foreach($name in 'virtual-piano-fixture-vp-one.html','virtual-piano-fixture-vp-two.html'){
        [IO.File]::Copy((Join-Path $source $name),(Join-Path $material $name))
    }
    $search='[{"id":318711,"title":"Virtual Fixture One","url":"https://virtualpiano.net/music-sheet/fixture-vp-one/"},{"id":318712,"title":"Virtual Fixture Two","url":"https://virtualpiano.net/music-sheet/fixture-vp-two/"}]'
    [IO.File]::WriteAllText((Join-Path $fetch 'virtual-piano.json'),$search,[Text.UTF8Encoding]::new($false))
    $first=Join-Path $material 'virtual-piano-fixture-vp-one.html'
    $second=Join-Path $material 'virtual-piano-fixture-vp-two.html'
    $firstHash=(Get-FileHash -LiteralPath $first).Hash.ToLowerInvariant()
    $secondHash=(Get-FileHash -LiteralPath $second).Hash.ToLowerInvariant()
    if($firstHash -eq $secondHash){throw 'VP fixtures must have distinct exact source identities'}
    $raw=Join-Path $root 'explicit.html'
    $beforeRuns=$evidence.closed_runs.Count
    $proof=[ordered]@{
        schema='pianino.catalog-virtual.native.v2';fixture_material=$true
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        live_network_verified=$false;download_queue_execution_verified=$false
        browser_session_verified=$false;timing_is_estimated=$true
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new();hashes=[Collections.Generic.List[object]]::new()
        launches=[Collections.Generic.List[object]]::new()
        preparation_no_autoaudio=$false;preparation_preserves_studio=$false
        canceled_generation_refused=$false;private_preview_independent=$false
        saved_destination_pinned=$false;repeat_save_unchanged=$false
        challenge_refused=$false;export_existing_refused=$false
        vp_queue_draft_available=$false;explicit_open_verified=$false;restarted_source_recovered=$false
        clean_exits=0;passed=$false
    }
    $evidence['catalog_virtual']=$proof
    Save-VirtualFile (Join-Path $fetch 'virtual-piano.json') 'catalog-virtual-search.json'
    Save-VirtualFile $first 'catalog-virtual-source-one.html'
    Save-VirtualFile $second 'catalog-virtual-source-two.html'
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
    [void]$launch.Environment.Remove('PIANINO_CATALOG_OFFLINE')
    $child=Start-VirtualChild 'initial'
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Virtual isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        # R2 compact Studio: use the visible Compositions toolbar button.
        $window.ClickSync(512,202)
        Wait-VirtualStudio 'Virtual opens private My Music' 190 1
        # R2 workspace puts the library filter row at y=142. The collection
        # picker itself keeps its Create button at y=94.
        $window.ClickSync(435,142)
        Wait-VirtualStudio 'Virtual opens collection picker' 240 1
        $window.ClickSync(95,94)
        Wait-VirtualStudio 'Virtual names first collection' 241 1
        $window.TypeScore('Соло');$window.Letter(13,[char]13)
        Wait-VirtualStudio 'Virtual first name accepted' 241 0
        Wait-VirtualStudio 'Virtual first collection exists' 242 1
        $window.ClickSync(95,94)
        Wait-VirtualStudio 'Virtual names second collection' 241 1
        $window.TypeScore('Позже');$window.Letter(13,[char]13)
        Wait-VirtualStudio 'Virtual second name accepted' 241 0
        Wait-VirtualStudio 'Virtual two collections exist' 242 2
        $window.Tap(27)
        Wait-VirtualStudio 'Virtual closes collection picker' 240 0
        $window.Tap(27)
        Wait-VirtualStudio 'Virtual returns to Studio' 190 0
        Invoke-Virtual 0
        Wait-VirtualMetric 'Virtual catalog opens explicitly' 0 1
        Wait-VirtualMetric 'Virtual initial Studio has 83 notes' 34 83
        Wait-VirtualMetric 'Virtual initial Studio is clean' 36 0
        Wait-VirtualMetric 'Virtual initial Studio is Ready' 37 0
        $studioHash=Read-VirtualHash 'Initial Studio source' 'studio' 48
        if($studioHash -ne $evidence.midi_sha256){throw 'VP initial Studio source identity differs'}
        Invoke-Virtual 2
        Invoke-Virtual 8
        Wait-VirtualMetric 'Virtual selects VP search source' 6 6
        Invoke-Virtual 19
        $window.TypeScore('fixture')
        Invoke-Virtual 6
        Wait-VirtualMetric 'Virtual search finishes' 3 0
        Wait-VirtualMetric 'Virtual search contains two cards' 2 2
        Invoke-Virtual 100
        Wait-VirtualMetric 'Virtual first row selected' 12 0
        Wait-VirtualMetric 'Virtual selected provider is VP' 78 2
        Invoke-Virtual 39
        Wait-VirtualMetric 'Virtual selected card opens queue draft' 68 1
        Wait-VirtualMetric 'Virtual selected draft captures VP provider' 85 2
        Wait-VirtualMetric 'Virtual opening draft never starts queue' 60 0
        Wait-VirtualMetric 'Virtual opening draft never publishes a job' 65 0
        Invoke-Virtual 42
        Wait-VirtualMetric 'Virtual selected draft cancels explicitly' 68 0
        Invoke-Virtual 24
        Wait-VirtualMetric 'Virtual Prepare opens details' 20 1
        Wait-VirtualMetric 'Virtual preparation is cancelable' 21 1
        Invoke-Virtual 26
        Wait-VirtualMetric 'Virtual cancel clears active generation' 21 0
        Start-Sleep -Milliseconds 150
        Wait-VirtualMetric 'Virtual canceled completion stays unaccepted' 22 0
        Wait-VirtualMetric 'Virtual cancellation stays silent' 26 -1
        $proof.canceled_generation_refused=$true
        Invoke-Virtual 26
        Wait-VirtualMetric 'Virtual explicit retry is pending' 21 1
        Wait-VirtualMetric 'Virtual explicit retry prepares a project' 22 1
        Wait-VirtualMetric 'Virtual first preparation finishes' 21 0
        Wait-VirtualMetric 'Virtual first preparation has no error' 23 0
        Wait-VirtualMetric 'Virtual prepared provider is VP' 79 2
        Wait-VirtualMetric 'Virtual source text has fourteen notes' 24 14
        Wait-VirtualMetric 'Virtual first keyboard party has fourteen notes' 25 14
        Wait-VirtualMetric 'Virtual duration estimate uses target length' 82 11994
        Invoke-Virtual 39
        Wait-VirtualMetric 'Virtual prepared card opens queue draft' 68 1
        Wait-VirtualMetric 'Virtual prepared draft captures VP provider' 85 2
        Wait-VirtualMetric 'Virtual prepared draft leaves queue empty' 65 0
        Wait-VirtualMetric 'Virtual prepared draft preserves the prepared score' 22 1
        Invoke-Virtual 42
        Wait-VirtualMetric 'Virtual prepared draft cancels explicitly' 68 0
        Wait-VirtualMetric 'Virtual canceled draft returns to prepared card' 20 1
        $proof.vp_queue_draft_available=$true
        Wait-VirtualMetric 'Virtual preparation never starts preview' 26 -1
        Wait-VirtualMetric 'Virtual private library starts empty' 27 0
        Wait-VirtualMetric 'Virtual preparation retains Studio notes' 34 83
        if((Read-VirtualHash 'First prepared HTML' 'source' 40) -ne $firstHash){throw 'VP first original hash differs'}
        if((Read-VirtualHash 'Studio after preparation' 'studio' 48) -ne $studioHash){throw 'VP preparation replaced Studio'}
        $proof.preparation_no_autoaudio=$true
        Save-VirtualFrame 'catalog-virtual-ready'
        Invoke-Virtual 32
        Wait-VirtualMetric 'Virtual first HTML export finishes' 29 0
        Wait-VirtualMetric 'Virtual first HTML export succeeds' 23 0
        Wait-VirtualExport $raw $firstHash
        Save-VirtualFile $raw 'catalog-virtual-original-one.html'
        Invoke-Virtual 32
        Wait-VirtualMetric 'Virtual repeated HTML export finishes' 29 0
        Wait-VirtualMetric 'Virtual refuses replacing existing HTML' 23 1
        Wait-VirtualExport $raw $firstHash
        $proof.export_existing_refused=$true
        Invoke-Virtual 27
        Wait-VirtualMetric 'Virtual explicit preview starts privately' 26 2
        Invoke-Virtual 27
        Wait-VirtualMetric 'Virtual private preview pauses' 26 3
        Wait-VirtualMetric 'Virtual private preview provider is VP' 80 2
        Wait-VirtualMetric 'Virtual first preview matches prepared source' 81 1
        Invoke-Virtual 25
        Invoke-Virtual 101
        Wait-VirtualMetric 'Virtual second row selected' 12 1
        Wait-VirtualMetric 'Virtual selection keeps old preview paused' 26 3
        Invoke-Virtual 24
        Wait-VirtualMetric 'Virtual second preparation is ready' 22 1
        Wait-VirtualMetric 'Virtual second keyboard party has seven notes' 25 7
        Wait-VirtualMetric 'Virtual duration estimate uses page tempo' 82 3500
        Wait-VirtualMetric 'Virtual second source is not old preview' 81 0
        Wait-VirtualMetric 'Virtual second preparation keeps old pause' 26 3
        if((Read-VirtualHash 'Second prepared HTML' 'source' 40) -ne $secondHash){throw 'VP second original hash differs'}
        Set-PianinoClientSize 1040 640
        Save-VirtualFrame 'catalog-virtual-independent' 1040 640
        Set-PianinoClientSize 880 520
        Invoke-Virtual 27
        Wait-VirtualMetric 'Virtual explicit preview replaces owner' 81 1
        Wait-VirtualMetric 'Virtual second private preview starts' 26 2
        Invoke-Virtual 28
        Wait-VirtualMetric 'Virtual private Stop completes' 26 4
        Wait-VirtualMetric 'Virtual preview never starts Studio' 37 0
        $proof.private_preview_independent=$true
        [IO.File]::Delete($raw)
        Invoke-Virtual 32
        Wait-VirtualMetric 'Virtual second HTML export finishes' 29 0
        Wait-VirtualMetric 'Virtual second HTML export succeeds' 23 0
        Wait-VirtualExport $raw $secondHash
        Save-VirtualFile $raw 'catalog-virtual-original-two.html'
        Invoke-Virtual 29
        Wait-VirtualMetric 'Virtual captures first collection destination' 28 1
        Invoke-Virtual 25
        Invoke-Virtual 100
        Wait-VirtualMetric 'Virtual changes selection before Save' 12 0
        Invoke-Virtual 34
        Wait-VirtualMetric 'Virtual Resume keeps prepared VP provider' 79 2
        Wait-VirtualMetric 'Virtual Resume keeps captured destination' 28 1
        if((Read-VirtualHash 'Prepared source after selection changes' 'source' 40) -ne $secondHash){throw 'VP current selection replaced captured source'}
        Invoke-Virtual 30
        Wait-VirtualMetric 'Virtual Save finishes' 29 0
        Wait-VirtualMetric 'Virtual Save succeeds once' 31 1
        Wait-VirtualMetric 'Virtual Save creates one song' 27 1
        Wait-VirtualMetric 'Virtual Save publishes song identity' 30 1
        Wait-VirtualMetric 'Virtual Save preserves Studio notes' 34 83
        Wait-VirtualMetric 'Virtual Save preserves Studio clean state' 36 0
        if((Read-VirtualHash 'Studio after Save' 'studio' 48) -ne $studioHash){throw 'VP Save replaced Studio'}
        $songs=@(Get-ChildItem -LiteralPath $library -Filter '*.pianino' -File)
        if($songs.Count -ne 1){throw 'VP Save wrote an unexpected project count'}
        $savedPath=$songs[0].FullName
        $savedStamp=Get-VirtualStamp $library
        Invoke-Virtual 30
        Wait-VirtualMetric 'Virtual repeated Save finishes' 29 0
        Wait-VirtualMetric 'Virtual repeated Save succeeds' 31 2
        Wait-VirtualMetric 'Virtual repeated Save retains one song' 27 1
        Wait-VirtualMetric 'Virtual repeated Save retains song ID' 30 1
        if((Get-VirtualStamp $library) -cne $savedStamp){throw 'VP duplicate Save rewrote project or index'}
        $proof.repeat_save_unchanged=$true
        $proof.saved_destination_pinned=$true
        Save-VirtualFrame 'catalog-virtual-saved'
        Save-VirtualFile $savedPath 'catalog-virtual-saved.pianino'
        Save-VirtualFile (Join-Path $library 'music.pnlib') 'catalog-virtual-library.pnlib'
        [IO.File]::WriteAllText($first,'<!doctype html><title>Just a moment</title><div id="sheet-content">[asdf]</div>',[Text.UTF8Encoding]::new($false))
        Invoke-Virtual 25
        Invoke-Virtual 100
        Invoke-Virtual 24
        Wait-VirtualMetric 'Virtual challenge preparation finishes' 21 0
        Wait-VirtualMetric 'Virtual challenge is not playable' 22 0
        Wait-VirtualMetric 'Virtual challenge shows an error' 23 1
        Wait-VirtualMetric 'Virtual challenge has no saved identity' 30 0
        Invoke-Virtual 27
        Invoke-Virtual 30
        Wait-VirtualMetric 'Virtual challenge cannot start preview' 26 4
        if((Get-VirtualStamp $library) -cne $savedStamp){throw 'VP challenge changed the Library'}
        if((Read-VirtualHash 'Studio after challenge refusal' 'studio' 48) -ne $studioHash){throw 'VP challenge changed Studio'}
        Save-VirtualFrame 'catalog-virtual-challenge'
        $proof.challenge_refused=$true
        $proof.preparation_preserves_studio=$true
        Invoke-Virtual 25
        Invoke-Virtual 101
        Invoke-Virtual 24
        Wait-VirtualMetric 'Virtual returns to valid second page' 22 1
        Wait-VirtualMetric 'Virtual final preparation has seven notes' 25 7
        Invoke-Virtual 29
        Wait-VirtualMetric 'Virtual restores the same collection' 28 1
        Invoke-Virtual 30
        Wait-VirtualMetric 'Virtual final duplicate Save finishes' 29 0
        Wait-VirtualMetric 'Virtual final Save identifies the same song' 30 1
        Invoke-Virtual 31
        Wait-VirtualMetric 'Virtual explicit Open closes catalog' 0 0
        Wait-VirtualStudio 'Virtual explicit Open installs seven keyboard notes' 70 7
        Wait-VirtualStudio 'Virtual explicit Open has no native MIDI events' 46 0
        Wait-VirtualStudio 'Virtual explicit Open stays silent' 43 0
        Wait-PianinoState Ready 'Virtual saved document Ready'
        Save-VirtualFrame 'catalog-virtual-studio'
        Invoke-Virtual 0
        Wait-VirtualMetric 'Virtual saved Studio is clean' 36 0
        Wait-VirtualMetric 'Virtual explicit Open leaves no private preview' 26 -1
        $savedSourceHash=Read-VirtualHash 'Studio after explicit Open' 'studio' 48
        if($savedSourceHash -eq $studioHash){throw 'VP explicit Open did not install the saved source'}
        Invoke-Virtual 13
        $recovered=[IO.Path]::ChangeExtension($savedPath,'original.html')
        $window.Tap(0x45);$window.Tap(0x49)
        Wait-VirtualExport $recovered $secondHash
        Save-VirtualFile $recovered 'catalog-virtual-opened.html'
        $window.Tap(27)
        $proof.explicit_open_verified=$true
        Close-PianinoRun Ready
        $child.Dispose();$child=$null;$window=$null
        [IO.File]::Delete($recovered)
        [IO.Directory]::Delete($material,$true)
        $launch.ArgumentList.Clear()
        foreach($arg in @('--ci','--extended-keys',$Bank,$savedPath)){$launch.ArgumentList.Add($arg)}
        $child=Start-VirtualChild 'standalone'
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Virtual standalone restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-VirtualStudio 'Virtual standalone restores seven notes' 70 7
        Wait-VirtualStudio 'Virtual standalone has no native MIDI events' 46 0
        Wait-VirtualStudio 'Virtual standalone restart stays silent' 43 0
        Invoke-Virtual 0
        Wait-VirtualMetric 'Virtual standalone Studio is clean' 36 0
        if((Read-VirtualHash 'Studio after standalone restart' 'studio' 48) -ne $savedSourceHash){throw 'VP restart changed the saved source'}
        Invoke-Virtual 13
        $window.Tap(0x45);$window.Tap(0x49)
        Wait-VirtualExport $recovered $secondHash
        Save-VirtualFile $recovered 'catalog-virtual-reopened.html'
        Save-VirtualFrame 'catalog-virtual-reopened'
        $window.Tap(27)
        if((Get-VirtualStamp $library) -cne $savedStamp){throw 'VP open or source export rewrote its Library'}
        $proof.restarted_source_recovered=$true
        Close-PianinoRun Ready
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 2){throw 'VP did not complete two clean process exits'}
        $proof.passed=$true
        Write-Host "CATALOG_VIRTUAL_WINDOW_PASS $($proof.checks.Count) checks, $($proof.captures.Count) owned-client frames, two clean exits; local HTML only"
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'VP owner unavailable during cleanup'}}
                if(!$child.WaitForExit(2000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
    }
}
