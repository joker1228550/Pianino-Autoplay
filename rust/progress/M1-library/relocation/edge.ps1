$ErrorActionPreference = 'Stop'
# Compile the exact owner-window probe without launching Windows or opening any window.
$probe = Join-Path $PSScriptRoot '../../../baseline/tools/check_window.ps1'
$tokens = $null
$errors = $null
$tree = [Management.Automation.Language.Parser]::ParseFile((Resolve-Path -LiteralPath $probe).Path, [ref]$tokens,[ref]$errors)
if ($errors.Count) { throw $errors[0] }
$class = $tree.Find({
    param($node)
    $node -is [Management.Automation.Language.StringConstantExpressionAst] -and
        $node.Value.Contains("public sealed class PianinoWindowProbe")
}, $true)
if ($null -eq $class) { throw 'Missing client probe' }
Add-Type -TypeDefinition $class.Value
$script:pass=0
function Check([byte[]]$a,[byte[]]$b,[int]$w,[int]$h,[bool]$clip,[int]$expect){
  $pa = [Convert]::ToBase64String($a)
  $pb = [Convert]::ToBase64String($b)
  try { $got=[PianinoWindowProbe]::VerifyClient($a,$b,$w,$h,$clip) }
  catch { if ($_.Exception.InnerException -isnot [InvalidOperationException]) { throw }; $got=-1 }
  if ($got -ne $expect) { throw "test $script:pass expected $expect, got $got" }
  if ($pa -ne [Convert]::ToBase64String($a) -or $pb -ne [Convert]::ToBase64String($b)) { throw 'mutation' }
  ++$script:pass
}
$b=[byte[]]::new(9*8*4)
for($i=0;$i -lt $b.Length;$i+=4){$b[$i]=1+$i/4; $b[$i+1]=42; $b[$i+2]=108; $b[$i+3]=225}
function Make([int]$right,[int]$bottom,[bool]$marker){
  $arr=[byte[]]::new($b.Length)
  for($i=0;$i -lt $bottom;$i++){ [Array]::Copy($b,$i*36,$arr,$i*36,$right*4) }
  for($i=3;$i -lt $arr.Length;$i+=4){$arr[$i]=12}
  if($marker){$arr[-3]=255}
  return ,$arr
}
Check (Make 9 8 $false) $b 9 8 $false 72
Check (Make 9 8 $false) $b 9 8 $true -1
foreach ($m in @($false,$true)){
  Check (Make 6 8 $m) $b 9 8 $true 48
  Check (Make 9 6 $m) $b 9 8 $true 54
  Check (Make 5 6 $m) $b 9 8 $true 30
  Check (Make 3 8 $m) $b 9 8 $true 24
  Check (Make 3 7 $m) $b 9 8 $true -1
  Check (Make 0 0 $m) $b 9 8 $true -1
  Check (Make 6 7 $m) $b 9 8 $false -1
}
foreach ($i in @(0,1,2,85,112,270,284,285,286)) {
  $a=Make 6 7 $false; $a[$i]=222; Check $a $b 9 8 $true -1
  $a=Make 9 8 $false; $a[$i]=222; Check $a $b 9 8 $false -1
}
$a=Make 6 7 $false; $a[129]=255; Check $a $b 9 8 $true -1
$a=Make 6 7 $false; [Array]::Clear($a,88,4); Check $a $b 9 8 $true -1
$a=Make 6 7 $false; [Array]::Copy($a,0,$a,4,$a.Length-4); Check $a $b 9 8 $true -1
$a=Make 6 7 $false; [Array]::Copy($b,24,$a,24,4); Check $a $b 9 8 $true -1
$a=Make 0 0 $false; Check $a $a 9 8 $false -1
Check $a $b 0 8 $false -1
Check $a $b 9 9 $false -1
Check $a $b 2147483647 2147483647 $false -1
Check $a ([byte[]]::new(2)) 9 8 $false -1
Write-Host "$script:pass checks passed"
