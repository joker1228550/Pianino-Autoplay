param([int]$MaxCommands=256)
$ErrorActionPreference='Stop'
[Console]::InputEncoding=[System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
function Send($value) { [Console]::WriteLine(($value | ConvertTo-Json -Depth 5 -Compress)); [Console]::Out.Flush() }
if ($MaxCommands -ne 256 -and $MaxCommands -ne 8192) { throw 'invalid command bound' }
Send @{ready=$true;apartment=[System.Threading.Thread]::CurrentThread.GetApartmentState().ToString();api='System.Windows.Automation'}
$root=$null; $ownerPid=0; $count=0
while ($null -ne ($line=[Console]::ReadLine())) {
    $count++
    if ($line.Length -gt 4096 -or $count -gt $MaxCommands) { throw 'command bound' }
    $r=$line | ConvertFrom-Json
    try {
        switch ($r.op) {
            'bind-native-settings' {
                $root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][long]$r.hwnd)
                $ownerPid=[int]$r.pid
                if ($null -eq $root -or $root.Current.ProcessId -ne $ownerPid -or $root.Current.ClassName -ne 'PianinoT34StandardModal') { throw 'not exact owned standard modal' }
                Send @{ok=$true;result=@{pid=$ownerPid;class_name=$root.Current.ClassName;hwnd=[long]$r.hwnd}}
            }
            'inspect' {
                if ($null -eq $root -or $r.id -ne '1' -or $root.Current.ProcessId -ne $ownerPid -or $root.Current.ClassName -ne 'PianinoT34StandardModal') { throw 'not exact owned bound root' }
                $condition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'1')
                $button=$root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
                if ($null -eq $button -or $button.Current.ProcessId -ne $ownerPid -or $button.Current.AutomationId -ne '1' -or $button.Current.ClassName -ne 'Button' -or -not $button.Current.IsEnabled) { throw 'not owned native OK button' }
                $patterns=@($button.GetSupportedPatterns() | ForEach-Object { [int]$_.Id })
                Send @{ok=$true;result=@{pid=$ownerPid;id='1';class_name=$button.Current.ClassName;hwnd=[long]$button.Current.NativeWindowHandle;enabled=$button.Current.IsEnabled;patterns=$patterns}}
            }
            'quit' {
                Send @{ok=$true;result=$true}
                exit 0
            }
            default { throw 'unsupported operation' }
        }
    } catch {
        Send @{ok=$false;error=$_.Exception.Message}
        exit 2
    }
}
exit 3
