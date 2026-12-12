param([Parameter(Mandatory)][string]$Cases, [Parameter(Mandatory)][string]$App)
$ErrorActionPreference='Stop'
$context=[System.Runtime.Loader.AssemblyLoadContext]::Default
function Import-Verified([string]$name, [string]$digest) {
    $path = (Resolve-Path -LiteralPath (Join-Path $App $name)).Path
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $digest) {
        throw "Unexpected SHA256 of $name"
    }
    return $context.LoadFromAssemblyPath($path)
}
$dep=Import-Verified 'WindowsInput.dll' 'aa0c1983aa95d6ef88d5fd56ef9e4fdb497b336f6b5fca54328e66164700a143'
$assembly=Import-Verified 'Tower Unite Instrument Autoplayer.exe' 'f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29'
$flags=[Reflection.BindingFlags]'Static,Public,NonPublic,Instance,DeclaredOnly'
function Get-CoreClass($n) { $assembly.GetType("Tower_Unite_Instrument_Autoplayer.Core.$n",$true) }
$parser=Get-CoreClass 'SongNotationParser'
$codec=Get-CoreClass 'SongDocumentCodec'
$timeline=Get-CoreClass 'PlaybackTimeline'
$ct=[Threading.CancellationToken]::None
$planner=Get-CoreClass 'KeyboardPlaybackPlan'
$dispatch=Get-CoreClass 'KeyboardDispatchFeasibility'
$code=@{36='1';37='!';38='2';39='@';40='3';41='4';42='$';43='5';44='%';45='6';46='^';47='7';48='8';49='*'}
foreach ($line in [IO.File]::ReadLines($Cases)) {
 $num,$hold,$gap,$lead,$burst,$delay,$p99,$notes=$line.Split(' ')
 $doc=[Activator]::CreateInstance((Get-CoreClass 'SongDocument'))
 $p=[Activator]::CreateInstance((Get-CoreClass 'KeyboardExecutionProfile'))
 $p.MinimumHoldMs=[int]$hold; $p.MinimumModifierLeadMs=[int]$lead;$p.MinimumKeyGapMs=[int]$gap;$p.MaximumChordKeys=[int]$burst;$p.MinimumBurstGapMs=[int]$delay
 $p.MeasuredTimerP99Ms=[double]$p99;$p.MeasuredTimerMaxMs=100
 $doc.ExecutionProfile=$p
 foreach($row in $notes) {
  $at,$duration,$pitch=$row.Split(',')
  $ev=[Activator]::CreateInstance((Get-CoreClass 'TimedNoteEvent'))
  $ev.StartMs=[double]$at / 1000;$ev.DurationMs=[double]$duration / 1000;$ev.Character=[char]$code[[int]$pitch]
  $n=$parser.GetMethod('CreateNote',$flags).Invoke($null,@($ev.Character))
  $ev.MidiNoteNumber=$codec.GetMethod('GetMidiNumber',$flags).Invoke($null,@($n))
  if ($ev.MidiNoteNumber -ne [int]$pitch) {throw "$pitch bad key $($ev.Character)"}
  $ev.Character=$n.Character
  $ev.Velocity=80
  $doc.TimedNotes.Add($ev)
 }
 $doc.Notes=$codec.GetMethod('BuildTimedNotation',$flags).Invoke($null,(,$doc.TimedNotes))
 $doc.DurationMs=13000
 $prepared=$codec.GetMethod('Prepare',$flags).Invoke($null,@($doc))
 $t=$timeline.GetMethod('Create',$flags).Invoke($null,@($prepared,$false,$ct))
 $argt=[object[]]@($t,$ct,0)
 $groups=$planner.GetMethod('GroupOnce',$flags).Invoke($null,$argt)
 $visual=$dispatch.GetMethod('CreateObservers',$flags).Invoke($null,@($t,$true,$ct))
 foreach($m in 0,1) {
  $mode=[Enum]::ToObject((Get-CoreClass 'KeyboardPlaybackMode'),$m)
  $plan=$planner.GetMethod('BuildAutomaticCandidate',$flags).Invoke($null,@($t,$groups,$doc,[int]$hold,[int]$lead,1.0,$argt[2],$ct,$mode))
  $ok=$planner.GetMethod('Verify',$flags).Invoke($null,@($plan,$visual,1.0,$ct))
  $a=$planner.GetField('Analysis',$flags).GetValue($plan)
  "$num $m $($a.HoldMs) $($a.MaxOnsetLatenessMs) $($a.EstimatedDispatchLatenessMs) $ok $($a.SharedKeyConflictCount)"
 }
}
