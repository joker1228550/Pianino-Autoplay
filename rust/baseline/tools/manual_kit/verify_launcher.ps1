# Windows-only proof of the kit CMD, using an owned console fixture, never Pianino.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceRoot,
    [Parameter(Mandatory)][string]$OutputDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'This launcher proof requires Windows and PowerShell 7.' }

$base = 'd9d1dfc5ea1172ae70289878c6c4cee647bc0669'
$baseTree = 'a5fd5fb6fc83512d32d766bb56be00d2e28ad4bd'
$launcherHash = 'd65531ca57cdb97fa8de8e8db41dcbcfae403dd8f3a771f80b9953750bca0ebf'
$paths = @('.github/workflows/pianino-manual-kit.yml', 'manual-kit/Start_Test.cmd',
    'rust/baseline/tools/manual_kit/verify_launcher.ps1')
$SourceRoot = (Resolve-Path -LiteralPath $SourceRoot).Path
$OutputDir = [IO.Path]::GetFullPath($OutputDir)
if ($OutputDir.Equals($SourceRoot, [StringComparison]::OrdinalIgnoreCase) -or
    $OutputDir.StartsWith($SourceRoot.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Evidence must be outside the source checkout.'
}
if ([IO.Directory]::Exists($OutputDir) -and [IO.Directory]::GetFileSystemEntries($OutputDir).Length) {
    throw 'Evidence directory must be absent or empty.'
}
[void][IO.Directory]::CreateDirectory($OutputDir)
$result = [ordered]@{
    schema = 'pianino.manual-kit.launcher-proof.v1'; passed = $false
    scope = 'native-cmd-environment-and-path-semantics-only'
    run_id = $env:GITHUB_RUN_ID; run_attempt = $env:GITHUB_RUN_ATTEMPT; job = $env:GITHUB_JOB
    windows_version = [Environment]::OSVersion.VersionString
    source = $null; launcher_sha256 = $launcherHash; fixture = $null
    cases = @(); fixture_cleanup_confirmed = $false
    product_executed = $false; product_rebuilt = $false; network_used_by_probe = $false
    user_profile_accessed = $false; game_or_keyboard_input = $false
    application_acceptance = $false; full_tz_accepted = $false; error = $null; cleanup_error = $null
}
$work = $null
$failure = $null

function Invoke-Git([string[]]$Words) {
    $lines = @(& git -C $SourceRoot @Words 2>&1)
    if ($LASTEXITCODE -ne 0) { throw "git $($Words -join ' ') failed: $($lines -join '; ')" }
    return $lines
}

function Write-Text([string]$Path, [string]$Value) {
    [IO.File]::WriteAllText($Path, $Value, [Text.UTF8Encoding]::new($false))
}

function Invoke-Bounded([Diagnostics.ProcessStartInfo]$Start, [string]$Name, [int]$LimitMs, [bool]$PauseInput = $false) {
    $Start.UseShellExecute = $false
    $Start.CreateNoWindow = $true
    $Start.RedirectStandardInput = $true
    $Start.RedirectStandardOutput = $true
    $Start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($Start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        # PAUSE on a refusal must not keep the unattended wrapper alive.
        if ($PauseInput) { $process.StandardInput.WriteLine() }
        $process.StandardInput.Close()
        if (!$process.WaitForExit($LimitMs)) {
            $process.Kill($true)
            if (!$process.WaitForExit(5000)) { throw "$Name process tree did not terminate" }
            throw "$Name exceeded its $LimitMs ms bound"
        }
        if (!$stdout.Wait(5000) -or !$stderr.Wait(5000)) { throw "$Name output did not close" }
        Write-Text (Join-Path $OutputDir "$Name.stdout.log") $stdout.Result
        Write-Text (Join-Path $OutputDir "$Name.stderr.log") $stderr.Result
        return $process.ExitCode
    } finally {
        if (!$process.HasExited) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
        }
        $process.Dispose()
    }
}

function New-OwnedEnvironment([string]$Exe, [string]$WorkingDirectory) {
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.WorkingDirectory = $WorkingDirectory
    $start.Environment.Clear()
    $start.Environment['SystemRoot'] = $env:SystemRoot
    $start.Environment['WINDIR'] = $env:WINDIR
    $start.Environment['ComSpec'] = Join-Path $env:SystemRoot 'System32/cmd.exe'
    $start.Environment['PATH'] = Join-Path $env:SystemRoot 'System32'
    $start.Environment['TEMP'] = $work
    $start.Environment['TMP'] = $work
    return $start
}

try {
    $head = (Invoke-Git @('rev-parse', 'HEAD')) -join ''
    $tree = (Invoke-Git @('rev-parse', 'HEAD^{tree}')) -join ''
    if ($head -notmatch '^[0-9a-f]{40}$' -or $tree -notmatch '^[0-9a-f]{40}$') { throw 'Invalid source identity' }
    if ($env:GITHUB_SHA -and $head -cne $env:GITHUB_SHA) { throw 'Checkout differs from the workflow commit' }
    if (((Invoke-Git @('rev-parse', 'HEAD^')) -join '') -cne $base -or
        ((Invoke-Git @('rev-parse', "$base^{tree}")) -join '') -cne $baseTree) {
        throw 'Verification must be one commit directly above the frozen product B'
    }
    if (@(Invoke-Git @('status', '--porcelain=v1', '--untracked-files=all')).Count) { throw 'Dirty source checkout' }
    $changes = @(Invoke-Git @('diff', '--name-status', $base, 'HEAD', '--'))
    $expected = @($paths | ForEach-Object { "A`t$_" })
    if (($changes -join "`n") -cne ($expected -join "`n")) { throw 'Expected exactly the three proof additions' }
    $sourceFiles = @()
    foreach ($relative in $paths) {
        $path = Join-Path $SourceRoot $relative
        if (![IO.File]::Exists($path) -or ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Expected an ordinary proof source file: $relative"
        }
        $blob = (Invoke-Git @('rev-parse', "HEAD:$relative")) -join ''
        if (((Invoke-Git @('hash-object', '--no-filters', '--', $path)) -join '') -cne $blob) {
            throw "Checkout bytes differ from the committed source: $relative"
        }
        $sourceFiles += [ordered]@{ path = $relative; blob = $blob; sha256 = (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant() }
    }
    $launcher = Join-Path $SourceRoot 'manual-kit/Start_Test.cmd'
    if ((Get-FileHash -LiteralPath $launcher).Hash.ToLowerInvariant() -cne $launcherHash) { throw 'Launcher differs from the handoff kit' }
    $result.source = [ordered]@{ commit = $head; tree = $tree; product_commit = $base; product_tree = $baseTree; additions = $sourceFiles }
    Write-Text (Join-Path $OutputDir 'launcher.sha256') "$launcherHash  Start_Test.cmd`n"

    if (!$env:RUNNER_TEMP -or ![IO.Directory]::Exists($env:RUNNER_TEMP)) { throw 'An existing runner temporary root is required' }
    $workCandidate = Join-Path $env:RUNNER_TEMP ('pianino-manual-kit-owned-' + [Guid]::NewGuid().ToString('N'))
    if ([IO.Directory]::Exists($workCandidate) -or [IO.File]::Exists($workCandidate)) { throw 'Owned fixture root already exists' }
    $work = [IO.Directory]::CreateDirectory($workCandidate).FullName
    if ($work -match '[%"\r\n]') { throw 'Temporary root is not a supported literal CMD path' }
    $csc = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    if (![IO.File]::Exists($csc)) { throw 'The installed .NET Framework compiler is unavailable' }
    $code = Join-Path $work 'LauncherProbe.cs'
    $fixture = Join-Path $work 'LauncherProbe.exe'
    Write-Text $code @'
using System;
using System.IO;
using System.Text;
internal static class LauncherProbe {
    private static string B64(string value) {
        return Convert.ToBase64String(Encoding.UTF8.GetBytes(value ?? "<UNSET>"));
    }
    private static int Main() {
        string output = Environment.GetEnvironmentVariable("PIANINO_KIT_PROBE_OUTPUT");
        if (String.IsNullOrEmpty(output) || File.Exists(output)) return 91;
        File.WriteAllLines(output, new [] {
            "pianino-manual-kit-probe-v1",
            B64(Environment.GetEnvironmentVariable("LOCALAPPDATA")),
            B64(Environment.GetEnvironmentVariable("APPDATA")),
            B64(Environment.CurrentDirectory)
        }, new UTF8Encoding(false));
        return 11;
    }
}
'@
    $compile = New-OwnedEnvironment $csc $work
    foreach ($arg in @('/nologo', '/target:exe', '/optimize+', '/warnaserror+', "/out:$fixture", $code)) {
        $compile.ArgumentList.Add($arg)
    }
    if ((Invoke-Bounded $compile 'compiler' 30000) -ne 0 -or ![IO.File]::Exists($fixture)) { throw 'Owned fixture compilation failed' }
    $result.fixture = [ordered]@{
        kind = 'own-trivial-console-env-recorder'; expected_exit = 11
        compiler = $csc; compiler_sha256 = (Get-FileHash -LiteralPath $csc).Hash.ToLowerInvariant()
        exe_sha256 = (Get-FileHash -LiteralPath $fixture).Hash.ToLowerInvariant()
    }

    foreach ($case in @('success-spaces-bang', 'missing-app', 'missing-profile')) {
        $caseRoot = [IO.Directory]::CreateDirectory((Join-Path $work "$case with spaces ! literal")).FullName
        $kit = [IO.Directory]::CreateDirectory((Join-Path $caseRoot 'Pianino Test ! C3')).FullName
        $record = Join-Path $caseRoot 'child-record.txt'
        $app = Join-Path $kit 'App'
        $kitProfile = Join-Path $kit 'Profile'
        foreach ($dir in @('App', 'Profile', 'Imported', 'Evidence')) { [void][IO.Directory]::CreateDirectory((Join-Path $kit $dir)) }
        [IO.File]::Copy($launcher, (Join-Path $kit 'Start_Test.cmd'))
        [IO.File]::Copy($fixture, (Join-Path $app 'Pianino_Studio.exe'))
        Write-Text (Join-Path $app 'pianino-profile.exe') 'Owned existence-only companion; never executed.'
        if ($case -ceq 'missing-app') { [IO.Directory]::Delete($app, $true) }
        if ($case -ceq 'missing-profile') { [IO.Directory]::Delete($kitProfile) }
        $expectedExit = if ($case -ceq 'success-spaces-bang') { 11 } else { 2 }
        $wrapper = Join-Path $caseRoot 'outer wrapper !.cmd'
        $before = Join-Path $caseRoot 'parent-before.txt'
        $after = Join-Path $caseRoot 'parent-after.txt'
        $lines = @('@echo off', 'setlocal EnableExtensions DisableDelayedExpansion',
            "set `"PIANINO_KIT_EXIT=$expectedExit`"", "set > `"$before`"",
            "call `"$(Join-Path $kit 'Start_Test.cmd')`"", 'set "PIANINO_KIT_EXIT=%ERRORLEVEL%"',
            "set > `"$after`"", 'exit /b %PIANINO_KIT_EXIT%')
        [IO.File]::WriteAllText($wrapper, ($lines -join "`r`n") + "`r`n", [Text.Encoding]::ASCII)
        $start = New-OwnedEnvironment (Join-Path $env:SystemRoot 'System32/cmd.exe') $caseRoot
        $start.Arguments = "/d /v:off /s /c `"`"$wrapper`"`""
        $parentLocal = Join-Path $caseRoot 'parent local ! unchanged'
        $parentRoaming = Join-Path $caseRoot 'parent roaming ! unchanged'
        $start.Environment['LOCALAPPDATA'] = $parentLocal
        $start.Environment['APPDATA'] = $parentRoaming
        $start.Environment['PIANINO_KIT_PROBE_OUTPUT'] = $record
        $exitCode = Invoke-Bounded $start $case 15000 $true
        if ($exitCode -ne $expectedExit) { throw "$case returned $exitCode instead of $expectedExit" }
        $beforeText = [IO.File]::ReadAllText($before)
        $afterText = [IO.File]::ReadAllText($after)
        if ($beforeText -cne $afterText -or $afterText -match '(?im)^PIANINO_TEST_') { throw "$case leaked or changed parent environment" }
        if ($beforeText -cnotmatch [regex]::Escape("LOCALAPPDATA=$parentLocal") -or
            $beforeText -cnotmatch [regex]::Escape("APPDATA=$parentRoaming")) { throw 'Parent sentinels were not established' }
        $observed = $null
        if ($expectedExit -eq 11) {
            $raw = [IO.File]::ReadAllLines($record)
            if ($raw.Length -ne 4 -or $raw[0] -cne 'pianino-manual-kit-probe-v1') { throw 'Invalid child observation' }
            $values = @($raw[1..3] | ForEach-Object { [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_)) })
            if ($values[0] -cne $kitProfile -or $values[1] -cne $kitProfile -or $values[2] -cne $app) { throw 'Child profile or working directory escaped the kit' }
            $observed = [ordered]@{ local_app_data = $values[0]; app_data = $values[1]; cwd = $values[2] }
        } elseif ([IO.File]::Exists($record)) { throw "$case executed the child despite its missing path" }
        Write-Text (Join-Path $OutputDir "$case.parent-before.log") $beforeText
        Write-Text (Join-Path $OutputDir "$case.parent-after.log") $afterText
        $result.cases += [ordered]@{
            name = $case; exit_code = $exitCode; expected_exit_code = $expectedExit
            path_contains_spaces_and_bang = $kit.Contains(' ') -and $kit.Contains('!')
            parent_environment_unchanged = $true; parent_cwd_preservation_claimed = $false
            child_executed = ($expectedExit -eq 11); child = $observed
            refusal_completed_without_interaction = ($expectedExit -eq 2)
        }
    }
    $result.passed = $true
} catch {
    $failure = $_
    $result.error = $_.Exception.Message
} finally {
    try {
        if ($work -and [IO.Directory]::Exists($work)) { [IO.Directory]::Delete($work, $true) }
        $result.fixture_cleanup_confirmed = !$work -or ![IO.Directory]::Exists($work)
    } catch {
        $result.fixture_cleanup_confirmed = $false
        $result.cleanup_error = $_.Exception.Message
        if (!$failure) {
            $result.error = "Fixture cleanup failed: $($_.Exception.Message)"
            $failure = $_
        }
    }
    if (!$result.fixture_cleanup_confirmed -or $failure) { $result.passed = $false }
    Write-Text (Join-Path $OutputDir 'result.json') ($result | ConvertTo-Json -Depth 12)
}
if ($failure) { throw $failure }
if (!$result.passed) { throw 'Manual kit launcher proof did not pass' }
Write-Host "Launcher proof passed: 3 cases; SHA256 $launcherHash; owned fixture removed."
