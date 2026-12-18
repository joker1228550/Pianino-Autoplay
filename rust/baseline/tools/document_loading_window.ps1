# Bounded native document-loader proof. Holds follow the actual file decoder;
# no fabricated completion, physical input, audio device or public network.
function Initialize-PianinoLoadingProof {
    $evidence['document_loading']=[ordered]@{
        schema='pianino.document-loading.native.v1';fixture_only=$true
        commit=$evidence.commit;exe_sha256=$evidence.exe_sha256
        midi_sha256=$evidence.midi_sha256;bank_sha256=$evidence.bank_sha256
        physical_input=$false;physical_sound=$false;live_network_verified=$false
        snapshots=[Collections.Generic.List[object]]::new()
        roundtrips=[Collections.Generic.List[object]]::new()
        captures=[Collections.Generic.List[object]]::new()
        files=[Collections.Generic.List[object]]::new()
        clean_exits=[Collections.Generic.List[object]]::new()
    }
}

function Read-PianinoLoadingState {
    return [ordered]@{
        active=$window.Practice(690,0);worker=$window.Practice(691,0)
        installed=$window.Practice(692,0);cancelled=$window.Practice(693,0);failed=$window.Practice(694,0)
        kind=$window.Practice(695,0);phase=$window.Practice(696,0);terminal=$window.Practice(697,0)
        notes=$window.Practice(70,0);events=$window.Practice(46,0)
        audio=$window.Practice(43,0);frame=$window.Practice(0,0)
        home=$window.Practice(315,0);link=$window.Practice(286,0);state=$window.State()
    }
}

function Wait-PianinoLoadingState([string]$Step,[int]$Kind,[int]$Terminal,
    [int]$Installed,[int]$Cancelled,[int]$Failed,[int]$Notes,[int]$Events,
    [int]$HomeScreen,[int]$Link,[long]$Frame=0,[int]$Phase=0) {
    $pending=[int]($Terminal -eq 0)
    $expected=[ordered]@{
        active=$pending;worker=$pending;installed=$Installed;cancelled=$Cancelled;failed=$Failed
        kind=$Kind;phase=$Phase;terminal=$Terminal;notes=$Notes;events=$Events
        audio=0;frame=$Frame;home=$HomeScreen;link=$Link;state='Ready'
    }
    $deadline=$clock.ElapsedMilliseconds+6000
    do {
        $observed=Read-PianinoLoadingState
        $sameSnapshot=$true
        foreach($key in $expected.Keys){if($observed[$key] -cne $expected[$key]){$sameSnapshot=$false;break}}
        # Phase is published just before the hold flag. Both observations
        # belong to the polling predicate, so preemption cannot cause a
        # spurious refusal between those two worker stores.
        if($sameSnapshot -and $pending -eq 1 -and $window.Practice(691,1) -ne 1){$sameSnapshot=$false}
        if($sameSnapshot){
            $evidence.document_loading.snapshots.Add([ordered]@{step=$Step;values=$observed})
            return
        }
        if($child.HasExited){throw "Loader $Step exited before its expected state"}
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Loader $Step differs. Expected $($expected|ConvertTo-Json -Compress), observed $($observed|ConvertTo-Json -Compress)."
}

function Measure-PianinoLoading([string]$Step) {
    $samples=[Collections.Generic.List[double]]::new()
    for($i=0;$i -lt 6;$i++){
        $timer=[Diagnostics.Stopwatch]::StartNew()
        $active=$window.Practice(690,0)
        $reached=$window.Practice(691,1)
        $state=$window.State()
        $timer.Stop()
        if($active -ne 1 -or $reached -ne 1 -or $state -ne 'Ready'){
            throw "Loader $Step did not keep the UI responsive with its decoded file held"
        }
        $samples.Add($timer.Elapsed.TotalMilliseconds)
    }
    $evidence.document_loading.roundtrips.Add([ordered]@{step=$Step;milliseconds=$samples.ToArray()})
}

function Save-PianinoLoadingFrame([string]$Name) {
    $size=$window.Client()
    if($size[0] -ne 880 -or $size[1] -ne 520 -or $size[2] -ne 96 -or $window.State() -ne 'Ready'){
        throw "Unexpected loader geometry or state before $Name"
    }
    $bitmap=Get-PianinoBitmap $window 880 520 $Name -Direct
    try {
        $rect=[Drawing.Rectangle]::new(0,0,880,520)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {$colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,880,520)}
        finally {$bitmap.UnlockBits($data)}
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){throw "Blank loader frame: $Name"}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate loader frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $evidence.document_loading.captures.Add([ordered]@{
            file="$Name.png";width=880;height=520;dpi=96;state='Ready'
            capture='WM_PRINTCLIENT/owned-client; submitted RGB verified'
            sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Save-PianinoLoadingFile([string]$Path,[string]$Name) {
    $dest=Join-Path $OutputDir $Name
    [IO.File]::Copy($Path,$dest)
    $evidence.document_loading.files.Add([ordered]@{
        file=$Name;sha256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()
    })
}

function Read-PianinoLoadingSourceHash {
    $bytes=[Collections.Generic.List[byte]]::new()
    for($i=0;$i -lt 8;$i++){$bytes.AddRange([BitConverter]::GetBytes([int]$window.Catalog(48+$i)))}
    return [Convert]::ToHexString($bytes.ToArray()).ToLowerInvariant()
}

function Test-PianinoLoadingStartup {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'ResponsiveStartup')).FullName
    $song=Join-Path $root 'Открытие 🎹.mid'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$song)
    Save-PianinoLoadingFile $song 'loading-startup.mid'
    $before=(Get-FileHash -LiteralPath $song).Hash
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    $launch.Environment['LOCALAPPDATA']=(Join-Path $root 'Profile')
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $launch.Environment['PIANINO_PAUSE_LOCAL_LOAD']=[IO.Path]::GetFileName($song)
    foreach($stage in 'release','cancel','close'){
        $launch.ArgumentList.Clear()
        foreach($arg in @('--ci','--extended-keys')){$launch.ArgumentList.Add($arg)}
        if($stage -eq 'release'){
            foreach($arg in @('--part','easy','--speed','70','--fixed','--quiet')){$launch.ArgumentList.Add($arg)}
        }
        foreach($arg in @($Bank,$song)){$launch.ArgumentList.Add($arg)}
        $child=[Diagnostics.Process]::Start($launch)
        $window=$null
        try {
            $window=Get-PianinoWindow -AllowLoading
            Wait-PianinoLoadingState "startup-$stage-held" 3 0 0 0 0 0 -1 1 0 0 2
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            if($stage -eq 'release'){
                Measure-PianinoLoading 'startup-held'
                Save-PianinoLoadingFrame 'loading-startup-held'
                [void]$window.Practice(690,1)
                Wait-PianinoLoadingState 'startup-released' 3 1 1 0 0 6 -1 0 0
                $training=[ordered]@{speed=$window.Practice(5,0);fixed=$window.Practice(29,0)}
                if($training.speed -ne 70 -or $training.fixed -ne 1){throw 'Async startup lost the requested fixed training or speed'}
                $evidence.document_loading['training']=$training
            }elseif($stage -eq 'cancel'){
                $window.Tap(27)
                Wait-PianinoLoadingState 'startup-cancelled' 3 2 0 1 0 0 -1 1 0
                Save-PianinoLoadingFrame 'loading-startup-cancelled'
            }
            # The close case deliberately keeps the real decoded worker held.
            Close-PianinoRun Ready
            $evidence.document_loading.clean_exits.Add([ordered]@{stage="startup-$stage";exit_code=$child.ExitCode})
        } finally {
            if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}
            $child.Dispose()
        }
    }
    if((Get-FileHash -LiteralPath $song).Hash -ne $before){throw 'Startup cancellation changed the fixture'}
    Write-Host 'DOCUMENT_STARTUP_LOAD_PASS decoded hold; fixed training release; Escape cancellation; clean close while held'
}
