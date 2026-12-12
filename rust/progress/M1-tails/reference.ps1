# Read the pinned .NET document codec and sustain planner only. No executable entry point.
param(
    [Parameter(Mandatory)][string]$Runtime,
    [Parameter(Mandatory)][string]$Work
)
$ErrorActionPreference='Stop'
$exe=(Get-Item -LiteralPath (Join-Path $Runtime 'Tower Unite Instrument Autoplayer.exe')).FullName
$Work=(Get-Item -LiteralPath $Work).FullName
if ((Get-FileHash -LiteralPath $exe).Hash -ne 'f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29') {throw 'Wrong reference'}
$asm=[Reflection.Assembly]::LoadFrom($exe)
$flags=[Reflection.BindingFlags]'Public,NonPublic,Instance,Static,DeclaredOnly'
$ns='Tower_Unite_Instrument_Autoplayer.Core.'
$prepare=$asm.GetType($ns+'SongDocumentCodec').GetMethod('Prepare',$flags)
$sustain=$asm.GetType($ns+'MajesticSustain3179').GetMethod('Prepare',$flags)
$prepared=$asm.GetType($ns+'PreparedSongDocument').GetField('Document',$flags)
$token=[Threading.CancellationToken]::None
$opt=[System.Text.Json.JsonSerializerOptions]::new()
$opt.IncludeFields=$true
$review=$asm.GetType($ns+'KeyboardArrangement3175').GetMethod('PrepareForReview',$flags)
$mode=[Enum]::Parse($asm.GetType($ns+'KeyboardPlaybackMode'),'PreserveTempo')
function Test-Notes([string]$name,[string[]]$music,[bool]$midi=$true) {
    $notes=@()
    $events=@()
    $chars=''
    $end=0
    $symbols=@{60='t';61='T';64='u';65='i'}
    $index=0
    foreach($n in $music) {
        $pitch,$start,$duration=[int[]]$n.Split(' ')
        $velocity=if ($index -eq 0){81}else{72}
        $char=$symbols[$pitch]
        if(!$char){throw "Unsupported pitch $pitch"}
        $notes+=@{StartMs=$start;DurationMs=$duration;Velocity=$velocity;Character=$char;MidiNoteNumber=$pitch}
        $chars+=$char
        if ($midi) {
            $events+=@{TimeMs=$start;Status=(144+$index);Data1=$pitch;Data2=$velocity;TrackIndex=$index}
            $events+=@{TimeMs=($start+$duration);Status=(128+$index);Data1=$pitch;Data2=0;TrackIndex=$index}
        }
        $end=[math]::Max($end,($start+$duration))
        ++$index
    }
    if ($name -in 'chord','shortChord') { $chars="[$chars]" }
    $body=[ordered]@{
        Format='3.2';Notes=$chars;NormalDelayMs=200;FastDelayMs=100;SingleKeyHoldMs=25
        ChordInternalDelayMs=8;MaxNotesPerBurst=5;BurstGapMs=15;Delays=@();Mappings=@()
        TimingReferenceNormalMs=200;DurationMs=$end;TimedNotes=$notes;MidiEvents=@($events|Sort-Object -Stable {$_.TimeMs})
    } | ConvertTo-Json -Depth 8 -Compress
    [IO.File]::WriteAllText((Join-Path $Work "$name.autoplay"),"Version: 3.2`n$body")
    $doc=[System.Text.Json.JsonSerializer]::Deserialize($body,$asm.GetType($ns+'SongDocument'),$opt)
    $p0=$prepare.Invoke($null,[object[]]@($doc))
    $q=[object[]]@($p0,$token,0)
    $result=$prepared.GetValue($sustain.Invoke($null,$q))
    $a=@($result.TimedNotes|ForEach-Object {"$($_.MidiNoteNumber)@$($_.StartMs)+$($_.DurationMs)"})
    $repeats=@($result.MajesticSustain.Spans|Where-Object {$_}|ForEach-Object {$_.RepeatsMs})
    $reviewed=foreach($auto in $false,$true) {
        $doc=[System.Text.Json.JsonSerializer]::Deserialize($body,$asm.GetType($ns+'SongDocument'),$opt)
        $r=$review.Invoke($null,[object[]]@($doc,$token,$mode,$auto))
        $copy=$prepared.GetValue($r.GetType().GetField('Prepared',$flags).GetValue($r))
        $ans=@($copy.TimedNotes|ForEach-Object {"$($_.MidiNoteNumber)@$($_.StartMs)+$($_.DurationMs)"})
        $times=@($copy.MajesticSustain.Spans|Where-Object {$_}|ForEach-Object {$_.RepeatsMs}|Sort-Object)
        [pscustomobject]@{count=$r.GetType().GetField('AddedSustainAttacks',$flags).GetValue($r);times=($times -join ' ');notes=($ans -join ' ')}
    }
    foreach($field in 'count','times','notes') {
        if ($reviewed[0].$field -cne $reviewed[1].$field) {
            throw "Review differs by mode for $name ($field)"
        }
    }
    [pscustomobject]@{
        case=$name
        source=($music -join ' / ')
        added=$q[2]
        repeats_ms=($repeats -join ' ')
        result=($a -join ' ')
        review_added=$reviewed[0].count
        review_times=$reviewed[0].times
        review_notes=$reviewed[0].notes
    }
}
function Test-Cases {
    $c='60 0 7000'
    Test-Notes absolute @($c,'64 1000 250')
    Test-Notes noMidi @($c,'64 1000 250') $false
    Test-Notes solo @($c)
    Test-Notes e2 @($c,'64 2000 250')
    Test-Notes e3 @($c,'64 3000 250')
    Test-Notes e24 @($c,'64 2000 250','64 4000 250')
    Test-Notes rest @($c,'64 9000 250')
    Test-Notes late @('60 1250 7000')
    Test-Notes chord @($c,'64 0 7000')
    Test-Notes same @($c,'60 2000 250')
    Test-Notes same3 @($c,'64 2000 250','60 3000 250')
    Test-Notes same5 @($c,'64 2000 250','60 5000 250')
    Test-Notes sharp @($c,'61 2000 250')
    Test-Notes sharp3 @($c,'64 2000 250','61 3000 250')
    Test-Notes thresholdMinus @($c,'64 1999 250')
    Test-Notes tail @($c,'64 4750 250')
    Test-Notes tailPlus @($c,'64 4751 250')
    Test-Notes sameTail @($c,'64 2000 250','60 4250 250')
    Test-Notes sameTailMinus @($c,'64 2000 250','60 4249 250')
    Test-Notes sameThen @($c,'60 1000 250','64 3000 250')
    Test-Notes shortChord @($c,'64 0 250')
    Test-Notes gap @($c,'64 2000 250','65 3999 250')
    Test-Notes gap2 @($c,'64 2000 250','65 4001 250')
    Test-Notes afterPause @('64 0 250','60 2000 7000')
    Test-Notes slightRoll @($c,'64 5 250')
    Test-Notes slight10 @($c,'64 10 250')
    Test-Notes slight11 @($c,'64 11 250')
}
$rows=Test-Cases
$rows | Export-Csv -NoTypeInformation -LiteralPath (Join-Path $Work 'reference.csv')
