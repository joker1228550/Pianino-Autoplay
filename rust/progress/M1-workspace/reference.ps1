# Use only the pinned 3.18.7 assembly and the two repository fixtures.
param([Parameter(Mandatory)][string]$Work)
$ErrorActionPreference='Stop'
$exe=Join-Path $Work 'Tower Unite Instrument Autoplayer.exe'
if ((Get-FileHash -LiteralPath $exe).Hash -ne 'f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29') {throw 'Wrong reference'}
$asm=[Reflection.Assembly]::LoadFrom($exe)
$flags=[System.Reflection.BindingFlags]'Public,NonPublic,Instance,Static,DeclaredOnly'
$ns='Tower_Unite_Instrument_Autoplayer.Core.'
$service=$asm.GetType($ns+'MusicWorkspaceService')
$apply=$service.GetMethod('ApplyTracks',$flags)
$offset=$service.GetMethod('TrackOctaveOffset',$flags)
$token=[Threading.CancellationToken]::None
$opt=[System.Text.Json.JsonSerializerOptions]::new()
$opt.IncludeFields=$true
$rows=foreach($name in 't05-streams','t05-profile'){
    $raw=[IO.File]::ReadAllText((Join-Path $PSScriptRoot "../../fixtures/$name.autoplay"))
    $body=$raw.Substring($raw.IndexOf('{'))
    $doc=[System.Text.Json.JsonSerializer]::Deserialize($body,$asm.GetType($ns+'SongDocument'),$opt)
    foreach($n in -3..3){
        $state=$doc.MusicWorkspace
        $state.Tracks[0].OctaveOffset=$n
        # Feed the previous output back twice to catch compounded shifts.
        foreach($pass in 1..3){
            $doc=$apply.Invoke($null,[object[]]@($doc,$state,$token))
            $actual=$offset.Invoke($null,[object[]]@($doc,$doc.MidiEvents[0]))
            $rawNotes=@($doc.MidiEvents|Where-Object {($_.Status -band 240) -eq 144 -and $_.Data2 -gt 0})
            $keys=[string]::Join(' ',[int[]]$doc.TimedNotes.MidiNoteNumber)
            $notes=[string]::Join(' ',[int[]]$rawNotes.Data1)
            $ws=$doc.MusicWorkspace
            $start=[int64][math]::Round($ws.RangeStartMs*1000)
            $end=[int64][math]::Round($ws.RangeEndMs*1000)
            $point=[int64][math]::Round($ws.Bookmarks[0].PositionMs*1000)
            "$name,$n,$pass,$actual,$start,$end,$point,$notes,$keys"
        }
    }
}
$header='fixture,octaves,pass,stored,start_us,end_us,bookmark_us,original,keyboard'
[IO.File]::WriteAllLines((Join-Path $Work 'reference.csv'),[string[]](@($header)+$rows))

# Second fixture. The value 4 in the table denotes a muted track.
$raw=[IO.File]::ReadAllText((Join-Path $Work 'two.autoplay'))
$body=$raw.Substring($raw.IndexOf('{'))
$rows=foreach($lo in -3..4){
    foreach($hi in -3..4){
        if($lo -eq 4 -and $hi -eq 4){continue}
        $doc=[System.Text.Json.JsonSerializer]::Deserialize($body,$asm.GetType($ns+'SongDocument'),$opt)
        $state=$doc.MusicWorkspace
        foreach($row in $state.Tracks){
            $n=if($row.Id -eq 1){$lo}else{$hi}
            $row.Enabled=($n -ne 4)
            if($row.Enabled){$row.OctaveOffset=$n}
        }
        $doc=$apply.Invoke($null,[object[]]@($doc,$state,$token))
        $keys=[string]::Join(' ',[int[]]$doc.TimedNotes.MidiNoteNumber)
        "$lo,$hi,$keys"
    }
}
[IO.File]::WriteAllLines((Join-Path $Work 'two.csv'),[string[]](@("low_octave_4_is_off,high_octave_4_is_off,keyboard")+$rows))
