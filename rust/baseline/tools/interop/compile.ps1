# CI only. Build a console entry point into the verified net48 application.
# No production executable, installer, updater or regression runner is started.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceRoot,
    [Parameter(Mandatory)][string]$OutputDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'The legacy probe needs a Windows .NET Framework 4.8 build host.' }
$SourceRoot = (Resolve-Path -LiteralPath $SourceRoot).Path
$OutputDir = [IO.Directory]::CreateDirectory($OutputDir).FullName
if (Get-ChildItem -LiteralPath $OutputDir -Force) { throw 'Expected a clean probe directory.' }

# Work on a private copy. In particular, restore and compilation may not put
# bin/obj under CandidateA. SDK source globs see only pinned files and the probe.
$work = [IO.Directory]::CreateTempSubdirectory('pn3187-').FullName
try {
    $app = 'Tower Unite Instrument Autoplayer'
    $index = Join-Path $PSScriptRoot '../../../reference/sources.sha256'
    foreach ($line in [IO.File]::ReadLines($index)) {
        $name = $line.Substring(66)
        if (!$name.StartsWith("$app/") -and !$name.StartsWith('ThirdParty/DarkUI-2.0.2/DarkUI/') -and
            $name -notmatch '^SongRecognitionWorker/(LICENSES/[^/]+|[^/]+\.(py|json|md))$' -and
            $name -cne 'Release/update-channel.json') { continue }
        $dest = Join-Path $work $name
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
        [IO.File]::Copy((Join-Path $SourceRoot $name), $dest)
        if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $line.Substring(0,64)) {
            throw "Legacy input differs: $name"
        }
    }
    $project = Join-Path $work "$app/$app.csproj"
    [xml]$spec = [IO.File]::ReadAllText($project)
    # Keep the real project references, resources and every C# module intact.
    $props = $spec.Project.PropertyGroup
    $props.AssemblyName = 'LegacyProbe'
    $props.OutputType = 'Exe'
    foreach ($pair in @{StartupObject='LegacyProbe'; DisableWinExeOutputInference='true'; CodePage='65001'}.GetEnumerator()) {
        $node = $spec.CreateElement($pair.Key)
        $node.InnerText = $pair.Value
        [void]$props.AppendChild($node)
    }
    $spec.Save($project)
    [IO.File]::Copy((Join-Path $PSScriptRoot 'LegacyProbe.cs'), (Join-Path $work "$app/LegacyProbe.cs"))
    [IO.File]::Copy((Join-Path $PSScriptRoot '../../../crates/neon/src/catalog_virtual/LegacyVirtualProbe.cs'), (Join-Path $work "$app/LegacyVirtualProbe.cs"))

    # The original projects reference DarkUI, WebView2 and net48 assemblies.
    # Use the runner SDK, keeping its state out of the user's profile.
    $start = [Diagnostics.ProcessStartInfo]::new((Get-Command dotnet.exe -CommandType Application).Source)
    $start.WorkingDirectory = $work
    $start.UseShellExecute = $false
    $start.Environment['DOTNET_CLI_HOME'] = Join-Path $work 'cli'
    $start.Environment['DOTNET_CLI_TELEMETRY_OPTOUT'] = '1'
    $start.Environment['DOTNET_GENERATE_ASPNET_CERTIFICATE'] = 'false'
    $start.Environment['NUGET_PACKAGES'] = Join-Path $work 'packages'
    $start.Environment['NUGET_HTTP_CACHE_PATH'] = Join-Path $work 'http'
    foreach ($arg in @('build', $project, '-c', 'Release', '-o', $OutputDir, '--nologo',
            '--source', 'https://api.nuget.org/v3/index.json', '-nr:false', '-p:UseSharedCompilation=false')) {
        $start.ArgumentList.Add($arg)
    }
    $build = [Diagnostics.Process]::Start($start)
    try {
        $build.WaitForExit()
        if ($build.ExitCode -ne 0) { throw "Legacy probe build failed with exit code $($build.ExitCode)" }
    } finally { $build.Dispose() }
    foreach ($name in @('LegacyProbe.exe.config','DarkUI.dll','Melanchall.DryWetMidi.dll','WindowsInput.dll')) {
        if (![IO.File]::Exists((Join-Path $OutputDir $name))) { throw "Missing probe dependency: $name" }
    }
    $exe = Join-Path $OutputDir 'LegacyProbe.exe'
    if ([Reflection.AssemblyName]::GetAssemblyName($exe).Version.ToString() -ne '3.18.7.0') {
        throw 'Incorrect legacy assembly version'
    }
    Write-Host "LegacyProbe 3.18.7.0 SHA256 $((Get-FileHash -LiteralPath $exe).Hash)"
} finally {
    [IO.Directory]::Delete($work, $true)
}
