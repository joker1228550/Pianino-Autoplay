# Actual UIA raw tree and direct HWND readback from a separate MTA process.
param([long]$Owner,[int]$PidExpected,[long]$Child)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
if([Threading.Thread]::CurrentThread.GetApartmentState() -ne 'MTA'){throw 'Expected MTA observer'}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
function Read-Node($e) {
    if($e.Current.ProcessId -ne $PidExpected){throw 'foreign target'}
    [ordered]@{
      automation_id=$e.Current.AutomationId
      name=$e.Current.Name
      control_type=$e.Current.ControlType.Id
      hwnd=[long][uint32]$e.Current.NativeWindowHandle
      patterns=@($e.GetSupportedPatterns() | ForEach-Object {$_.Id})
      runtime=@($e.GetRuntimeId())
      enabled=$e.Current.IsEnabled
      focused=$e.Current.HasKeyboardFocus
      offscreen=$e.Current.IsOffscreen
    }
}
$root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Owner)
$direct=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Child)
if($null -eq $root -or $null -eq $direct){throw 'Missing actual root or child'}
$all=$root.FindAll([System.Windows.Automation.TreeScope]::Subtree,[System.Windows.Automation.Condition]::TrueCondition)
if($all.Count -gt 128){throw 'Unbounded actual tree'}
$nodes=@(foreach($element in $all){if($element.Current.ProcessId -eq $PidExpected){Read-Node $element}})
$rootNode=Read-Node $root
$directNode=Read-Node $direct
$attempted=($directNode.control_type -eq 50000 -and $directNode.patterns -contains 10000 -and $directNode.enabled -and -not $directNode.offscreen)
if($attempted){
    $pattern=$direct.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    $pattern.Invoke()
}
[ordered]@{root=$rootNode;direct=$directNode;tree=$nodes;attempted=$attempted} | ConvertTo-Json -Depth 10 -Compress
