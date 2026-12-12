# Invoke only the isolated MusicWorkspaceService methods on typed event lists.
param([Parameter(Mandatory)][string]$Work)
$ErrorActionPreference='Stop'
$exePath=Join-Path $Work 'Tower Unite Instrument Autoplayer.exe'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $exePath).Hash -ne 'f86e37566deddcb6c5605f01c64834c26fdee4dd4bb579a89373cc9b2113ca29') {throw 'Wrong candidate hash'}
$asm=[Reflection.Assembly]::LoadFrom($exePath)
$flags=[System.Reflection.BindingFlags]'Public,NonPublic,Instance,Static,DeclaredOnly'
$ns='Tower_Unite_Instrument_Autoplayer.Core.'
$service=$asm.GetType($ns+'MusicWorkspaceService')
$desc=$service.GetMethod('DescribeTracks',$flags)
$recommend=$service.GetMethod('RecommendTracks',$flags)
$create=$service.GetMethod('CreateState',$flags)
$token=[Threading.CancellationToken]::None
function Make-Object($name){return [Activator]::CreateInstance($asm.GetType($ns+$name),$true)}
$opt=[System.Text.Json.JsonSerializerOptions]::new()
$opt.IncludeFields=$true
$orig=Make-Object 'SongDocument'
$recordType=$orig.MidiEvents.GetType()
$fields=$desc.ReturnType.GenericTypeArguments[0].GetFields($flags)
$rows=foreach($i in 1..128) {
 $text=[IO.File]::ReadAllText((Join-Path $Work "$i"))
 if(!$text.StartsWith('Version: 3.2')){continue}
 $root=[System.Text.Json.JsonDocument]::Parse($text.Substring($text.IndexOf('{'))).RootElement
 $raw=$root.GetProperty('MidiEvents')
 $events=[System.Text.Json.JsonSerializer]::Deserialize($raw.GetRawText(),$recordType,$opt)
 if ($events.Count -ne $raw.GetArrayLength() -or $events[0].TrackIndex -ne -1 -or $events[0].Status -eq 0){throw "Bad event $i"}
 $dur=$root.GetProperty('DurationMs').GetDouble()
 $state=$create.Invoke($null,[object[]]@($events,$dur,$null,$token))
 $ids=$recommend.Invoke($null,[object[]]@($state,$token))
 $tracks=$desc.Invoke($null,[object[]]@($events,$token))
 foreach($r in $tracks) {
   $d=@{};foreach($f in $fields){$d[$f.Name]=$f.GetValue($r)}
   [pscustomobject]@{sample=$i;track=$d.Id;attacks=$d.Count;min=$d.Minimum;max=$d.Maximum;program=$d.Program;drums=$d.Percussion;recommended=[array]::IndexOf([int[]]$ids,[int]$d.Id)+1}
 }
}
$rows|Export-Csv -NoTypeInformation -Path (Join-Path $Work "reference.csv")
$rows|Select-Object -First 3|Format-Table
