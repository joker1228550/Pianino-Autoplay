# Only the disposable Actions VM is eligible for a display change.
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:HOST_KIND -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'HOSTED_WINDOWS_RUNNER_REQUIRED'
}
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:RUNNER_TEMP 'pianino3187'
$out = Join-Path $root 'Safe'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$facts = [ordered]@{ requested_dpi = 120; observed_system_dpi_before = 0; observed_system_dpi_after = 0; selected_scale = $false; host_125_available = $false; method = 'Windows Settings UI Automation'; phase = 'INIT'; release_acceptance_verified = $false }
try {
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PianinoDpiHostProbe {
  [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
  [DllImport("user32.dll")] private static extern uint GetDpiForSystem();
  public static uint Measure() {
    IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4));
    if (previous == IntPtr.Zero) throw new InvalidOperationException();
    try { return GetDpiForSystem(); }
    finally { SetThreadDpiAwarenessContext(previous); }
  }
}
'@
  $facts.phase = 'MEASURE_BEFORE'
  $facts.observed_system_dpi_before = [PianinoDpiHostProbe]::Measure()
  if ($facts.observed_system_dpi_before -ne 120) {
    $facts.phase = 'FIND_DISPLAY_SCALE_CONTROL'
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    Start-Process 'ms-settings:display'
    $desktop = [System.Windows.Automation.AutomationElement]::RootElement
    $scope = [System.Windows.Automation.TreeScope]::Descendants
    $children = [System.Windows.Automation.TreeScope]::Children
    $combo = $null
    for ($i=0; $i -lt 12 -and $null -eq $combo; $i++) {
      Start-Sleep -Seconds 1
      $p = @(Get-Process SystemSettings -ErrorAction SilentlyContinue)
      if ($p.Count -eq 0) { continue }
      $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::ComboBox)
      foreach ($window in $desktop.FindAll($children,[System.Windows.Automation.Condition]::TrueCondition)) {
        if (($p.Id -notcontains $window.Current.ProcessId) -and $window.Current.Name -ne 'Settings') { continue }
        foreach ($c in $window.FindAll($scope,$condition)) {
          if ($c.Current.IsEnabled -and $c.Current.Name -match '(?i)^Scale$|change the size of text, apps|^Scale \(') {
            $combo = $c
            break
          }
        }
        if ($null -ne $combo) { break }
      }
    }
    if ($null -ne $combo) {
      $facts.phase = 'FIND_EXACT_125_PERCENT'
      $expand = $combo.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
      $expand.Expand()
      Start-Sleep -Milliseconds 500
      $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::ListItem)
      foreach ($item in $combo.FindAll($scope,$condition)) {
        if ($item.Current.IsEnabled -and $item.Current.Name -match '^125%\s*(\(Recommended\))?$') {
          $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
          $facts.selected_scale = $true
          break
        }
      }
    }
  }
  $facts.phase = 'MEASURE_AFTER'
  for ($i=0; $i -lt 10; $i++) {
    $facts.observed_system_dpi_after = [PianinoDpiHostProbe]::Measure()
    if ($facts.observed_system_dpi_after -eq 120) { break }
    Start-Sleep -Milliseconds 500
  }
  # A pre-existing PowerShell process may retain its launch DPI. Measure a new
  # per-monitor-aware native window after the selection; do not infer DPI from the setting.
  $facts.phase = 'MEASURE_FRESH_NATIVE_WINDOW'
  $probeSource = Join-Path $root 'FreshDpiHostProbe.cs'
  $probeExe = Join-Path $root 'FreshDpiHostProbe.exe'
  @'
using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
public static class FreshDpiHostProbe {
  [DllImport("user32.dll")] private static extern bool SetProcessDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] private static extern uint GetDpiForSystem();
  [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);
  [STAThread] public static int Main(string[] args) {
    if (!SetProcessDpiAwarenessContext(new IntPtr(-4))) return 3;
    Application.EnableVisualStyles();
    Application.SetCompatibleTextRenderingDefault(false);
    using (var form = new Form()) {
      form.Text = "Pianino synthetic DPI host probe";
      form.StartPosition = FormStartPosition.CenterScreen;
      form.Size = new Size(480, 320);
      form.Show(); Application.DoEvents();
      using (var g = form.CreateGraphics()) {
        File.WriteAllText(args[0], GetDpiForSystem().ToString(System.Globalization.CultureInfo.InvariantCulture)+","+
          GetDpiForWindow(form.Handle).ToString(System.Globalization.CultureInfo.InvariantCulture)+","+
          g.DpiX.ToString(System.Globalization.CultureInfo.InvariantCulture));
      }
    }
    return 0;
  }
}
'@ | Set-Content -LiteralPath $probeSource -Encoding UTF8
  $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
  & $compiler /nologo /target:exe /r:System.Windows.Forms.dll /r:System.Drawing.dll "/out:$probeExe" $probeSource *> (Join-Path $root 'fresh-dpi-compile-private.log')
  if ($LASTEXITCODE -ne 0) { throw 'FRESH_DPI_PROBE_COMPILE_FAILED' }
  $probeResult = Join-Path $root 'fresh-dpi-measurement.txt'
  & $probeExe $probeResult
  if ($LASTEXITCODE -ne 0) { throw 'FRESH_DPI_PROBE_FAILED' }
  $m = (Get-Content -LiteralPath $probeResult -Raw).Trim()
  if ($m -notmatch '^\d+,\d+,\d+(\.\d+)?$') { throw 'FRESH_DPI_MEASUREMENT_INVALID' }
  $values = $m.Split(',')
  $facts.fresh_system_dpi = [int]$values[0]
  $facts.fresh_window_dpi = [int]$values[1]
  $facts.fresh_graphics_dpi = [double]::Parse($values[2],[System.Globalization.CultureInfo]::InvariantCulture)
  $facts.host_125_available = ($facts.fresh_window_dpi -eq 120 -and $facts.fresh_graphics_dpi -eq 120)
  $facts.phase = if ($facts.host_125_available) { 'FRESH_WINDOW_DPI_120_OBSERVED' } else { 'HOST_SCALE_NOT_AVAILABLE' }
} catch {
  $facts.failure_type = $_.Exception.GetType().Name
  $facts.host_125_available = $false
} finally {
  $facts | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $out 'scale-host.json') -Encoding UTF8
  Write-Host ('Actual DPI probe phase: ' + $facts.phase)
}
if (-not $facts.host_125_available) { throw 'ACTUAL_125_PERCENT_HOST_SCALE_UNAVAILABLE' }
