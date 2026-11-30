param(
    [Parameter(Mandatory = $true)][string]$ConfigPath,
    [Parameter(Mandatory = $true)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Set-StrictMode -Version 2.0

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or -not [Environment]::Is64BitProcess) {
    throw 'This runner requires a native Windows x64 PowerShell process.'
}
$ConfigPath = (Resolve-Path -LiteralPath $ConfigPath).Path
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $OutputDirectory) { throw 'Output directory already exists; preserve previous evidence.' }
New-Item -ItemType Directory -Path $OutputDirectory | Out-Null
$assetDirectory = Join-Path $OutputDirectory 'inputs'
New-Item -ItemType Directory -Path $assetDirectory | Out-Null
$acceptance = [ordered]@{
    schema = 1; status = 'FAIL'; nativeWindowsGui = $false
    validationCommit = $env:GITHUB_SHA; workflowRunId = $env:GITHUB_RUN_ID; workflowRunAttempt = $env:GITHUB_RUN_ATTEMPT
    targeted = 'NOT_RUN'; broaderUi = 'NOT_RUN'; baselineStatus = 'NOT_RUN'; fixedStatus = 'NOT_RUN'
    baselineSHA256 = $null; fixedSHA256 = $null; errors = @()
    scope = 'Exact released baseline and candidate EXEs; synthetic native WinForms filtering, selection and layout.'
    limitations = 'No game, real cache, extraction, update installation or per-monitor DPI test. No publication is performed.'
}

function Save-Json($Value, [string]$Name) {
    $json = $Value | ConvertTo-Json -Depth 30
    [IO.File]::WriteAllText((Join-Path $OutputDirectory $Name), $json + [Environment]::NewLine, (New-Object Text.UTF8Encoding($false)))
}

function File-Hash([string]$Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Quote-OwnedArgument([string]$Value) {
    # All values below are this runner's generated file paths or fixed tokens.
    # Reject ambiguous command-line spelling instead of shell-escaping it.
    if ($Value.Contains('"') -or $Value.Contains("`r") -or $Value.Contains("`n") -or $Value.EndsWith('\')) {
        throw 'Unsupported owned argument spelling.'
    }
    return '"' + $Value + '"'
}

function Run-OwnedHarness([string]$Executable, [string[]]$HarnessArguments, [string]$Label, [int]$TimeoutSeconds) {
    $stdout = Join-Path $OutputDirectory ($Label + '.stdout.log')
    $stderr = Join-Path $OutputDirectory ($Label + '.stderr.log')
    $arguments = ($HarnessArguments | ForEach-Object { Quote-OwnedArgument $_ }) -join ' '
    # Own the native process handle directly. Windows PowerShell Start-Process
    # can return a Process wrapper whose ExitCode is null after WaitForExit.
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Executable
    $info.Arguments = $arguments
    $info.WorkingDirectory = $assetDirectory
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $info.StandardErrorEncoding = [Text.Encoding]::UTF8
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $info
    if (-not $process.Start()) { throw "Cannot start owned harness: $Label" }
    $outputTask = $process.StandardOutput.ReadToEndAsync()
    $errorTask = $process.StandardError.ReadToEndAsync()
    try {
        if (-not $process.WaitForExit($TimeoutSeconds * 1000)) {
            # This is the one owned synthetic harness, not a user's running app.
            & (Join-Path $env:WINDIR 'System32\taskkill.exe') /PID $process.Id /T /F 2>&1 | Out-Null
            throw "$Label exceeded its owned-process timeout."
        }
        $process.WaitForExit()
        $exitCode = $process.ExitCode
        if ($null -eq $exitCode) { throw "No native exit code was obtained: $Label" }
        [IO.File]::WriteAllText($stdout, $outputTask.GetAwaiter().GetResult(), (New-Object Text.UTF8Encoding($false)))
        [IO.File]::WriteAllText($stderr, $errorTask.GetAwaiter().GetResult(), (New-Object Text.UTF8Encoding($false)))
        Save-Json ([ordered]@{label = $Label; exitCode = $exitCode; timedOut = $false; harnessSHA256 = (File-Hash $Executable)}) ($Label + '.process.json')
        return $exitCode
    } finally { $process.Dispose() }
}

function Compile-Harness([string]$SourceName, [string]$OutputName) {
    $source = Join-Path $PSScriptRoot $SourceName
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "Missing reviewed harness source: $SourceName" }
    $sourceHash = File-Hash $source
    $harness = Join-Path $assetDirectory $OutputName
    $arguments = @('/nologo', '/langversion:5', '/codepage:65001', '/platform:x64', '/target:exe', '/optimize+',
        "/out:$harness", '/reference:System.dll', '/reference:System.Core.dll', '/reference:System.Drawing.dll',
        '/reference:System.Windows.Forms.dll', '/reference:System.Web.Extensions.dll', $source)
    & $script:compiler @arguments 2>&1 | Out-File -LiteralPath (Join-Path $OutputDirectory ($OutputName + '.compile.log')) -Encoding utf8
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $harness -PathType Leaf)) {
        throw "Native harness compilation failed: $SourceName"
    }
    if ((File-Hash $source) -cne $sourceHash) { throw 'Harness source changed during compilation.' }
    Save-Json ([ordered]@{source = $SourceName; sourceSHA256 = $sourceHash; executableSHA256 = (File-Hash $harness);
        compiler = $script:compiler; compilerVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo($script:compiler).FileVersion;
        purpose = 'Native test harness only; production EXEs are unchanged, targeted to .NET Framework 4.5.'}) ($OutputName + '.identity.json')
    return $harness
}

function Assert-Asset([string]$Path, $Identity) {
    if ((Get-Item -LiteralPath $Path).Length -ne [long]$Identity.bytes -or (File-Hash $Path) -cne [string]$Identity.sha256) {
        throw 'Test executable differs from the configured exact bytes.'
    }
    $version = [Reflection.AssemblyName]::GetAssemblyName($Path).Version.ToString()
    if ($version -cne [string]$Identity.productVersion) { throw 'Test executable assembly version differs.' }
}

try {
    $config = [IO.File]::ReadAllText($ConfigPath) | ConvertFrom-Json
    if ($config.schema -ne 1 -or $config.harnessTimeoutSeconds -lt 30 -or $config.harnessTimeoutSeconds -gt 300) {
        throw 'Invalid native validation configuration.'
    }
    if ($config.runBroaderUi -isnot [bool]) { throw 'runBroaderUi must be an explicit boolean.' }
    $script:compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    if (-not (Test-Path -LiteralPath $script:compiler -PathType Leaf)) { throw 'Native Framework64 csc.exe is unavailable.' }
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $framework = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full'
    $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $desktop = [Windows.Forms.Screen]::PrimaryScreen
    Save-Json ([ordered]@{
        platform = [Environment]::OSVersion.Platform.ToString(); process64Bit = [Environment]::Is64BitProcess
        userInteractive = [Environment]::UserInteractive; clrVersion = [Environment]::Version.ToString()
        frameworkRelease = $framework.Release; frameworkVersion = $framework.Version
        osProductName = $os.ProductName; osBuild = $os.CurrentBuildNumber; osUBR = $os.UBR
        kernelFileVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $env:WINDIR 'System32\kernel32.dll')).FileVersion
        winformsFileVersion = [Diagnostics.FileVersionInfo]::GetVersionInfo([Windows.Forms.DataGridView].Assembly.Location).FileVersion
        primaryScreen = @{width = $desktop.Bounds.Width; height = $desktop.Bounds.Height; bitsPerPixel = $desktop.BitsPerPixel}
        configSHA256 = File-Hash $ConfigPath
    }) 'environment.json'

    $download = Join-Path $PSScriptRoot 'Download-ExactDriveAsset.py'
    foreach ($role in @('baseline', 'fixed')) {
        $asset = Join-Path $assetDirectory ($role + '.exe')
        python $download --config $ConfigPath --role $role --output $asset 2>&1 |
            Out-File -LiteralPath (Join-Path $OutputDirectory ($role + '.download.log')) -Encoding utf8
        if ($LASTEXITCODE -ne 0) { throw "Exact $role EXE download failed." }
        Assert-Asset $asset $config.$role
    }
    $acceptance.baselineSHA256 = [string]$config.baseline.sha256
    $acceptance.fixedSHA256 = [string]$config.fixed.sha256
    Save-Json ([ordered]@{baseline = $config.baseline; fixed = $config.fixed; validationCommit = $env:GITHUB_SHA}) 'inputs-receipt.json'

    $targeted = Compile-Harness 'CacheSelectionFilterRegression.cs' 'CacheSelectionFilterRegression.exe'
    foreach ($role in @('baseline', 'fixed')) {
        $asset = Join-Path $assetDirectory ($role + '.exe')
        $reportPath = Join-Path $OutputDirectory ($role + '.json')
        $screenshots = Join-Path $OutputDirectory ($role + '-screenshots')
        $code = Run-OwnedHarness $targeted @($asset, $role, $reportPath, $screenshots) $role $config.harnessTimeoutSeconds
        if (-not (Test-Path -LiteralPath $reportPath -PathType Leaf)) { throw "Missing $role targeted report." }
        $report = [IO.File]::ReadAllText($reportPath) | ConvertFrom-Json
        if ($report.mode -cne $role -or -not $report.nativeWindowsGui -or $report.executableSha256 -cne [string]$config.$role.sha256 `
            -or $report.productVersion -cne [string]$config.$role.productVersion -or $report.fixtureRows -ne 1021) {
            throw "The $role native report is not bound to the expected exact executable and fixture."
        }
        Assert-Asset $asset $config.$role
        if ($role -eq 'baseline') {
            $acceptance.baselineStatus = [string]$report.status
            if ($code -ne 0 -or @('REPRODUCED', 'NOT_REPRODUCED') -cnotcontains $report.status -or $null -ne $report.fatalError) {
                throw 'Baseline probe encountered an infrastructure/fatal error; its report is preserved.'
            }
        } else {
            $acceptance.fixedStatus = [string]$report.status
            if ($code -ne 0 -or $report.status -cne 'PASS' -or $report.failed -ne 0 -or $report.passed -ne 8 `
                -or @($report.cases).Count -ne 8 -or $report.filterTransitions -lt 80 -or $report.dirtyCheckboxEvents -lt 1) {
                throw 'The corrected executable did not pass every required native regression.'
            }
            if (@($report.screenshots).Count -ne 7) { throw 'The corrected native run lacks its seven required screenshots.' }
            foreach ($capture in $report.screenshots) {
                if ([IO.Path]::GetFileName($capture.file) -cne $capture.file -or [IO.Path]::GetExtension($capture.file) -cne '.png') {
                    throw 'Invalid owned screenshot name.'
                }
                $png = Join-Path $screenshots $capture.file
                if ((File-Hash $png) -cne $capture.sha256 -or $capture.capture -cne 'native-shown-WinForms-DrawToBitmap') {
                    throw 'The screenshot identity or native capture origin differs.'
                }
                $bitmap = [Drawing.Image]::FromFile($png)
                try {
                    if ($bitmap.Width -ne $capture.width -or $bitmap.Height -ne $capture.height) { throw 'Screenshot dimensions differ.' }
                } finally { $bitmap.Dispose() }
            }
            $acceptance.targeted = 'PASS'
            $acceptance.nativeWindowsGui = $true
        }
    }

    if ($config.runBroaderUi) {
        $broader = Compile-Harness 'PortableUiRegression.cs' 'PortableUiRegression.exe'
        $fixedAsset = Join-Path $assetDirectory 'fixed.exe'
        $code = Run-OwnedHarness $broader @($fixedAsset, (Join-Path $OutputDirectory 'broader-screenshots')) 'broader' $config.harnessTimeoutSeconds
        $broaderResult = [IO.File]::ReadAllText((Join-Path $OutputDirectory 'broader.stdout.log')) | ConvertFrom-Json
        Save-Json $broaderResult 'broader.json'
        if ($code -ne 0 -or $broaderResult.status -cne 'PASS' -or $broaderResult.failed -ne 0 -or -not $broaderResult.nativeWindowsGui) {
            $acceptance.broaderUi = 'FAIL'
            throw 'Existing broader native UI checks failed; evidence is preserved.'
        }
        Assert-Asset $fixedAsset $config.fixed
        $acceptance.broaderUi = 'PASS'
    } else { $acceptance.broaderUi = 'NOT_REQUESTED' }
    $acceptance.status = 'PASS'
} catch {
    $acceptance.errors = @($_.Exception.Message)
    throw
} finally {
    Save-Json $acceptance 'acceptance.json'
}
