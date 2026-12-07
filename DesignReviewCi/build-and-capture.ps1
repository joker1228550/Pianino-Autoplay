#requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $RepositoryRoot,
    [Parameter(Mandatory = $true)][string] $OutputDirectory
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$reviewRepo = [IO.Path]::GetFullPath($RepositoryRoot)
$reviewOutput = [IO.Path]::GetFullPath($OutputDirectory)
$reviewSource = Join-Path $reviewRepo 'DesignReview'
$reviewAssets = Join-Path $reviewSource 'Assets'
$reviewCi = Join-Path $reviewRepo 'DesignReviewCi'
$reviewCaptures = Join-Path $reviewOutput 'Captures'
New-Item -ItemType Directory -Force -Path $reviewOutput,$reviewCaptures | Out-Null
$reviewReceiptPath = Join-Path $reviewOutput 'native-capture-receipt.json'
if (Test-Path -LiteralPath $reviewReceiptPath) { throw 'Review evidence already exists; choose a fresh output directory.' }

function Save-ReviewJson([string] $Path, $Value) {
    [IO.File]::WriteAllText($Path, ($Value | ConvertTo-Json -Depth 15) + "`n", [Text.UTF8Encoding]::new($false))
}
function Get-ReviewHash([string] $Path) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

$reviewReceipt = [ordered]@{
    schema = 'pianino-neon-review-native-v2'
    status = 'STARTED'
    scope = 'STANDALONE_NATIVE_DESIGN_PREVIEW_FOR_APPROVAL'
    application_release = $false
    update_feed_written = $false
    private_inputs_used = $false
    native_windows = $false
    source_commit = $env:GITHUB_SHA
    source_branch = $env:GITHUB_REF_NAME
    workflow_run = $env:GITHUB_RUN_ID
    workflow_attempt = $env:GITHUB_RUN_ATTEMPT
    environment_receipt_sha256 = $null
    source_manifest_sha256 = $null
    compiler_sha256 = $null
    compiler_file_version = $null
    references_sha256 = [ordered]@{}
    exe_sha256 = $null
    embedded_fonts = @()
    capture_exit_code = $null
    captures = @()
    all_required_captures_present = $false
    transparent_overlay_buffers_verified = $false
    animation = $null
    semantic_checks_passed = $false
    started_utc = [DateTime]::UtcNow.ToString('o')
    completed_utc = $null
    error = $null
}

try {
    $reviewReceipt.native_windows = [Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT -and $null -eq ('Mono.Runtime' -as [type])
    if (-not $reviewReceipt.native_windows) { throw 'Native Windows .NET Framework is required.' }
    $reviewEnvironmentPath = Join-Path $reviewOutput 'Environment/environment.json'
    if (-not (Test-Path -LiteralPath $reviewEnvironmentPath)) { throw 'Desktop environment receipt is missing.' }
    $reviewEnvironment = Get-Content -LiteralPath $reviewEnvironmentPath -Raw | ConvertFrom-Json
    if ($reviewEnvironment.status -ne 'PASS_ENVIRONMENT_ONLY') { throw ('Desktop environment is not ready: ' + $reviewEnvironment.status) }
    if (-not $reviewEnvironment.native_windows -or -not $reviewEnvironment.interactive) { throw 'Interactive native Windows desktop was not proven.' }
    $reviewReceipt.environment_receipt_sha256 = Get-ReviewHash $reviewEnvironmentPath

    $reviewFiles = @(Get-ChildItem -LiteralPath $reviewSource -Filter '*.cs' -File -Recurse | Sort-Object FullName)
    if ($reviewFiles.Count -lt 1) { throw 'No design review C# source was found.' }
    $reviewAssetFiles = @(Get-ChildItem -LiteralPath $reviewAssets -File -Recurse | Sort-Object FullName)
    $reviewFonts = @($reviewAssetFiles | Where-Object Extension -eq '.ttf')
    if ($reviewFonts.Count -ne 4) { throw 'The preview requires the four reviewed embedded static TTF files.' }
    $reviewInputs = @($reviewFiles) + @($reviewAssetFiles) + @(Get-ChildItem -LiteralPath $reviewCi -File -Recurse | Sort-Object FullName) + @(Get-Item -LiteralPath (Join-Path $reviewRepo '.github/workflows/pianino-design-review.yml'))
    $reviewInventory = @()
    foreach ($reviewInput in $reviewInputs) {
        $relative = $reviewInput.FullName.Substring($reviewRepo.Length).TrimStart('\','/').Replace('\','/')
        $reviewInventory += ((Get-ReviewHash $reviewInput.FullName) + '  ' + $relative)
    }
    $reviewManifestPath = Join-Path $reviewOutput 'source-files.sha256'
    [IO.File]::WriteAllText($reviewManifestPath, (($reviewInventory | Sort-Object) -join "`n") + "`n", [Text.UTF8Encoding]::new($false))
    $reviewReceipt.source_manifest_sha256 = Get-ReviewHash $reviewManifestPath

    $reviewVswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (-not (Test-Path -LiteralPath $reviewVswhere)) { throw 'The preinstalled Visual Studio locator was not found.' }
    $reviewCompilers = @(& $reviewVswhere -latest -products '*' -requires Microsoft.Component.MSBuild -find 'MSBuild\**\Bin\Roslyn\csc.exe')
    if ($LASTEXITCODE -ne 0 -or $reviewCompilers.Count -lt 1) { throw 'The preinstalled Roslyn compiler was not found.' }
    $reviewCompiler = [IO.Path]::GetFullPath($reviewCompilers[0].Trim())
    $reviewReceipt.compiler_sha256 = Get-ReviewHash $reviewCompiler
    $reviewReceipt.compiler_file_version = (Get-Item -LiteralPath $reviewCompiler).VersionInfo.FileVersion
    $reviewFramework = Join-Path ${env:ProgramFiles(x86)} 'Reference Assemblies/Microsoft/Framework/.NETFramework/v4.8'
    $reviewReferenceNames = @('mscorlib.dll','System.dll','System.Core.dll','System.Drawing.dll','System.Windows.Forms.dll','System.Xml.dll','System.Configuration.dll','System.Web.Extensions.dll','System.Runtime.Serialization.dll')
    $reviewExe = Join-Path $reviewOutput 'DesignReview.exe'
    $reviewRsp = @('/nologo','/nostdlib+','/target:winexe','/platform:anycpu','/langversion:7.3','/optimize+','/deterministic+','/codepage:65001','/utf8output','/main:Pianino.DesignReview.Program',('/out:"' + $reviewExe + '"'),('/win32manifest:"' + (Join-Path $reviewCi 'DesignReview.manifest') + '"'))
    foreach ($reviewReferenceName in $reviewReferenceNames) {
        $reviewReference = Join-Path $reviewFramework $reviewReferenceName
        if (-not (Test-Path -LiteralPath $reviewReference)) { throw ('Missing local .NET Framework 4.8 reference: ' + $reviewReferenceName) }
        $reviewReceipt.references_sha256[$reviewReferenceName] = Get-ReviewHash $reviewReference
        $reviewRsp += '/reference:"' + $reviewReference + '"'
    }
    foreach ($reviewFont in $reviewFonts) {
        if ($reviewFont.Name -notmatch '^[A-Za-z0-9_.-]+\.ttf$') { throw ('Unsupported embedded font filename: ' + $reviewFont.Name) }
        $reviewResource = 'Pianino.DesignReview.Assets.' + $reviewFont.Name
        $reviewRsp += '/resource:"' + $reviewFont.FullName + '",' + $reviewResource
        $reviewReceipt.embedded_fonts += [ordered]@{ resource = $reviewResource; bytes = $reviewFont.Length; sha256 = (Get-ReviewHash $reviewFont.FullName) }
    }
    $reviewLicenseDirectory = Join-Path $reviewOutput 'FontLicenses'
    New-Item -ItemType Directory -Force -Path $reviewLicenseDirectory | Out-Null
    foreach ($reviewLicenseName in @('Manrope-OFL.txt','Unbounded-OFL.txt','font-provenance.json')) {
        $reviewLicenseSource = Join-Path $reviewAssets $reviewLicenseName
        if (-not (Test-Path -LiteralPath $reviewLicenseSource)) { throw ('Embedded font license/provenance is missing: ' + $reviewLicenseName) }
        Copy-Item -LiteralPath $reviewLicenseSource -Destination (Join-Path $reviewLicenseDirectory $reviewLicenseName)
    }
    foreach ($reviewFile in $reviewFiles) { $reviewRsp += '"' + $reviewFile.FullName + '"' }
    $reviewRspPath = Join-Path $reviewOutput 'csc.rsp'
    [IO.File]::WriteAllLines($reviewRspPath, $reviewRsp, [Text.UTF8Encoding]::new($false))
    $reviewBuildLines = @(& $reviewCompiler '/noconfig' ('@' + $reviewRspPath) 2>&1)
    $reviewBuildExit = $LASTEXITCODE
    [IO.File]::WriteAllLines((Join-Path $reviewOutput 'compile.log'), [string[]]$reviewBuildLines, [Text.UTF8Encoding]::new($false))
    foreach ($reviewBuildLine in $reviewBuildLines) { Write-Host $reviewBuildLine }
    if ($reviewBuildExit -ne 0 -or -not (Test-Path -LiteralPath $reviewExe)) { throw ('C# compilation failed with exit code ' + $reviewBuildExit) }
    $reviewReceipt.exe_sha256 = Get-ReviewHash $reviewExe
    [IO.File]::WriteAllText(($reviewExe + '.config'), '<?xml version="1.0" encoding="utf-8"?><configuration><startup useLegacyV2RuntimeActivationPolicy="true"><supportedRuntime version="v4.0" sku=".NETFramework,Version=v4.8" /></startup><runtime><AppContextSwitchOverrides value="Switch.System.Windows.Forms.DoNotSupportDpiChanges=false;Switch.System.Windows.Forms.EnableWindowsFormsHighDpiAutoResizing=true" /></runtime></configuration>', [Text.UTF8Encoding]::new($false))

    $reviewProcess = New-Object Diagnostics.Process
    $reviewProcess.StartInfo = New-Object Diagnostics.ProcessStartInfo
    $reviewProcess.StartInfo.FileName = $reviewExe
    $reviewProcess.StartInfo.Arguments = '--capture "' + $reviewCaptures + '"'
    $reviewProcess.StartInfo.WorkingDirectory = $reviewOutput
    $reviewProcess.StartInfo.UseShellExecute = $false
    $reviewProcess.StartInfo.CreateNoWindow = $true
    $reviewProcess.StartInfo.RedirectStandardOutput = $true
    $reviewProcess.StartInfo.RedirectStandardError = $true
    $reviewProcess.StartInfo.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $reviewProcess.StartInfo.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    try {
        if (-not $reviewProcess.Start()) { throw 'Could not start the owned design review executable.' }
        $reviewStdoutTask = $reviewProcess.StandardOutput.ReadToEndAsync()
        $reviewStderrTask = $reviewProcess.StandardError.ReadToEndAsync()
        if (-not $reviewProcess.WaitForExit(180000)) {
            $reviewProcess.Kill()
            $reviewProcess.WaitForExit()
            [IO.File]::WriteAllText((Join-Path $reviewOutput 'capture.stdout.log'), $reviewStdoutTask.GetAwaiter().GetResult(), [Text.UTF8Encoding]::new($false))
            [IO.File]::WriteAllText((Join-Path $reviewOutput 'capture.stderr.log'), $reviewStderrTask.GetAwaiter().GetResult(), [Text.UTF8Encoding]::new($false))
            throw 'The owned design preview exceeded its three-minute capture limit.'
        }
        [IO.File]::WriteAllText((Join-Path $reviewOutput 'capture.stdout.log'), $reviewStdoutTask.GetAwaiter().GetResult(), [Text.UTF8Encoding]::new($false))
        [IO.File]::WriteAllText((Join-Path $reviewOutput 'capture.stderr.log'), $reviewStderrTask.GetAwaiter().GetResult(), [Text.UTF8Encoding]::new($false))
        $reviewReceipt.capture_exit_code = $reviewProcess.ExitCode
        if ($reviewProcess.ExitCode -ne 0) { throw ('The design capture failed with exit code ' + $reviewProcess.ExitCode) }
    } finally { $reviewProcess.Dispose() }

    Add-Type -AssemblyName System.Drawing
    $reviewExpected = @('01_main1920.png','02_main1366.png','03_menu.png','04_overlaysettings.png','05_overlayQ-P744x337.png','05b_overlay854x387.png','05c_overlay608x275.png','06_overlay61.png','07_overlayconfigure.png','07b_overlay_configure854x387.png','08_previewmanual.png','09_empty_studio.png','10_menu_edit.png','11_collection_menu.png','12_settings_visible.png','13_overlay_paused.png','14_overlay_waiting.png','15_catalog_playing.png','16_main_playing_from_catalog.png','17_main_paused.png','18_main_error.png','19_main_reduced_motion.png','20_catalog_waiting.png','21_background_status.png')
    $reviewTransparent = @('05_overlayQ-P744x337.png','06_overlay61.png')
    $reviewImages = @()
    foreach ($reviewName in $reviewExpected) {
        $reviewImagePath = Join-Path $reviewCaptures $reviewName
        if (-not (Test-Path -LiteralPath $reviewImagePath)) { throw ('Required review image is missing: ' + $reviewName) }
        $reviewImage = [Drawing.Bitmap]::new($reviewImagePath)
        try {
            if ($reviewImage.Width -lt 320 -or $reviewImage.Height -lt 160) { throw ('Unexpectedly small review image: ' + $reviewName) }
            if ($reviewName -eq '05_overlayQ-P744x337.png' -and ($reviewImage.Width -ne 744 -or $reviewImage.Height -ne 337)) { throw 'Reference-size overlay must be exactly 744 x 337 pixels.' }
            $reviewAlpha = $null
            if ($reviewTransparent -contains $reviewName) {
                $reviewAlpha = [ordered]@{ corner_alpha = $reviewImage.GetPixel(0,0).A; has_translucent_content = $false }
                if ($reviewAlpha.corner_alpha -ne 0) { throw ('Overlay PNG does not retain its transparent outer corner: ' + $reviewName) }
                for ($reviewY = 8; $reviewY -lt $reviewImage.Height; $reviewY += 7) {
                    for ($reviewX = 8; $reviewX -lt $reviewImage.Width; $reviewX += 7) {
                        $reviewPixelAlpha = $reviewImage.GetPixel($reviewX,$reviewY).A
                        if ($reviewPixelAlpha -gt 0 -and $reviewPixelAlpha -lt 255) { $reviewAlpha.has_translucent_content = $true; break }
                    }
                    if ($reviewAlpha.has_translucent_content) { break }
                }
                if (-not $reviewAlpha.has_translucent_content) { throw ('Overlay PNG lacks translucent rendered content: ' + $reviewName) }
            }
            $reviewImages += [ordered]@{ file = $reviewName; bytes = (Get-Item -LiteralPath $reviewImagePath).Length; sha256 = (Get-ReviewHash $reviewImagePath); width = $reviewImage.Width; height = $reviewImage.Height; alpha = $reviewAlpha }
        } finally { $reviewImage.Dispose() }
    }
    $reviewReceipt.captures = $reviewImages
    $reviewReceipt.all_required_captures_present = $true
    $reviewReceipt.transparent_overlay_buffers_verified = $true
    $reviewDesignPath = Join-Path $reviewCaptures 'design-review.json'
    $reviewDesign = Get-Content -LiteralPath $reviewDesignPath -Raw | ConvertFrom-Json
    if ($reviewDesign.status -ne 'PASS_NATIVE_REVIEW_CAPTURE' -or @($reviewDesign.checks | Where-Object { -not $_.passed }).Count -ne 0) { throw 'Native semantic review checks did not pass.' }
    if (@($reviewDesign.checks).Count -lt 40) { throw 'The expected baseline and navigation-state review checks are incomplete.' }
    if (-not $reviewDesign.fonts.embedded_ready -or $reviewDesign.fonts.ui_family -notlike '*Manrope*' -or $reviewDesign.fonts.display_family -notlike '*Unbounded*') { throw 'The embedded fonts were not proven inside the running native application.' }
    foreach ($reviewEmbeddedFont in $reviewReceipt.embedded_fonts) {
        $reviewRuntimeFont = @($reviewDesign.fonts.resources | Where-Object name -eq $reviewEmbeddedFont.resource)
        if ($reviewRuntimeFont.Count -ne 1 -or $reviewRuntimeFont[0].sha256 -ne $reviewEmbeddedFont.sha256 -or $reviewRuntimeFont[0].bytes -ne $reviewEmbeddedFont.bytes) { throw ('The runtime embedded font differs from the reviewed source binary: ' + $reviewEmbeddedFont.resource) }
    }
    $reviewReceipt.semantic_checks_passed = $true
    $reviewSequencePath = Join-Path $reviewCaptures 'animation-sequence.json'
    $reviewSequence = Get-Content -LiteralPath $reviewSequencePath -Raw | ConvertFrom-Json
    if ($reviewSequence.status -ne 'PASS_NATIVE_NAVIGATION_SEQUENCE' -or @($reviewSequence.frames).Count -ne 72) { throw 'The 72-frame native animation sequence is incomplete.' }
    foreach ($reviewFrame in $reviewSequence.frames) {
        if ($reviewFrame.file -notmatch '^Frames/frame-[0-9]{3}\.png$') { throw 'Unexpected animation frame path.' }
        $reviewFramePath = Join-Path $reviewCaptures $reviewFrame.file
        if (-not (Test-Path -LiteralPath $reviewFramePath) -or (Get-ReviewHash $reviewFramePath) -ne $reviewFrame.sha256) { throw ('Animation frame is missing or differs from its capture receipt: ' + $reviewFrame.file) }
    }
    $reviewReceipt.animation = [ordered]@{ frame_count = @($reviewSequence.frames).Count; nominal_fps = $reviewSequence.nominal_fps; receipt_sha256 = (Get-ReviewHash $reviewSequencePath); native_desktop_screenshots = $true; reconstructed_frames = $false }
    $reviewReceipt.status = 'PASS_NATIVE_DESIGN_CAPTURE'
    Write-Host 'Native design preview captured. This is an approval prototype; no application release or update-channel action was performed.'
} catch {
    $reviewReceipt.status = 'FAILED_NATIVE_DESIGN_CAPTURE'
    $reviewReceipt.error = $_.Exception.ToString()
    throw
} finally {
    $reviewReceipt.completed_utc = [DateTime]::UtcNow.ToString('o')
    Save-ReviewJson $reviewReceiptPath $reviewReceipt
}
