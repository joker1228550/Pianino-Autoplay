# Real client, independent generated files, no physical input.
function Test-PianinoLargeLibrary {
    $root = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Large Library')).FullName
    python -B "$PSScriptRoot/library_scale_fixture.py" $root
    if ($LASTEXITCODE -ne 0) { throw 'Large library fixture failed' }
    $library = Join-Path $root 'Index'
    $index = Join-Path $library 'music.pnlib'
    $hash = (Get-FileHash -LiteralPath $index).Hash
    $stamp = [IO.File]::GetLastWriteTimeUtc($index).Ticks
    $before = $evidence.notation.checks.Count
    $runs = $evidence.closed_runs.Count
    $proof = [ordered]@{rows=10000; physical_input=$false; index_sha256=$hash; pages=[Collections.Generic.List[object]]::new()}
    $evidence['library_scale']=$proof
    $keyProfile='F2,F3,F4'
    $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=$info.WorkingDirectory
    $launch.Environment['LOCALAPPDATA']=$root
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Scale start'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $window.ClickSync(512,175)
        function Test-ScalePage([string]$Name,[int]$Id,[int]$Visible,[int]$Images) {
            Wait-PianinoText "Scale $Name selected" 263 $Id
            Wait-PianinoText "Scale $Name idle" 298 0
            Wait-PianinoText "Scale $Name visible" 310 $Visible
            Wait-PianinoText "Scale $Name images" 312 $Images
            Wait-PianinoText "Scale $Name healthy" 197 0
            $cache=$window.Practice(311,0)
            if ($cache -gt 96 -or $cache -lt $Images) { throw "Scale cache bound: $cache" }
            $proof.pages.Add([ordered]@{name=$Name;id=$Id;visible=$Visible;images=$Images;cache=$cache;requested=$window.Practice(313,0);decoded=$window.Practice(314,0)})
        }
        Wait-PianinoText 'Scale all rows' 191 10000
        Wait-PianinoText 'Scale all visible matches' 192 10000
        Test-ScalePage first 1 6 6
        Wait-PianinoText 'Scale initial requests' 313 6
        Wait-PianinoText 'Scale initial decodes' 314 6
        Save-PianinoFrame scale-first Ready 880 520
        $window.Tap(0x22)
        Test-ScalePage second 7 6 6
        Wait-PianinoText 'Scale second requests' 313 12
        Wait-PianinoText 'Scale second decodes' 314 12
        $window.Tap(0x24)
        Test-ScalePage revisit 1 6 6
        Wait-PianinoText 'Scale revisit requests' 313 18
        Wait-PianinoText 'Scale revisit no decode' 314 12
        $window.Tap(0x23)
        Test-ScalePage last 10000 4 4
        Save-PianinoFrame scale-last Ready 880 520
        $window.Tap(0x24)
        Test-ScalePage firstAgain 1 6 6
        for ($i=1; $i -le 21; ++$i) {
            $window.Tap(0x22)
            Test-ScalePage "page$i" (1+6*$i) 6 6
        }
        Wait-PianinoText 'Scale cache at capacity' 311 96
        $window.Tap(0x24)
        Test-ScalePage evicted 1 6 6
        Set-PianinoClientSize 1280 720
        Test-ScalePage wide 1 11 11
        Save-PianinoFrame scale-wide Ready 1280 720
        Set-PianinoClientSize 880 520
        Test-ScalePage compact 1 6 6
        $window.ClickSync(49,210)
        Wait-PianinoText 'Scale marked two' 193 2
        $focus=$window.Practice(263,0)
        $position=$window.Practice(194,0)
        $changes=$window.Practice(299,0)
        $reads=$window.Practice(313,0)
        $decodes=$window.Practice(314,0)
        Save-PianinoFrame scale-stable-before Ready 880 520
        $frame=$evidence.captures[-1].sha256
        for ($i=1; $i -le 50; ++$i) {
            $prior=$window.Practice(303,0)
            if ($window.RefreshCovers() -ne 1) { throw 'Scale refresh refused' }
            Wait-PianinoText "Scale refresh $i complete" 303 ($prior+1)
            Wait-PianinoText "Scale refresh $i idle" 298 0
            if ($window.Practice(263,0) -ne $focus -or $window.Practice(194,0) -ne $position -or
                $window.Practice(193,0) -ne 2 -or $window.Practice(299,0) -ne $changes -or
                $window.Practice(312,0) -ne 6 -or $window.Practice(314,0) -ne $decodes) {
                throw "Scale refresh $i changed selection, pixels or decoded a cached cover"
            }
        }
        $proof['refreshes']=50
        $proof['refresh_reads']=$window.Practice(313,0)-$reads
        if ($proof.refresh_reads -ne 300) { throw 'Scale refresh did not read exactly six rows each time' }
        Save-PianinoFrame scale-stable-after Ready 880 520
        if ($frame -ne $evidence.captures[-1].sha256) { throw 'Scale unchanged refresh changed the frame' }
        $proof['stable_frame_sha256']=$frame
        # Change the page while a refresh is outstanding, then filter to one row.
        if ($window.RefreshCovers() -ne 1) { throw 'Scale transition refresh refused' }
        $window.Tap(0x23)
        Test-ScalePage afterTransition 10000 4 4
        $window.ClickSync(320,94)
        $window.TypeScore('Партия 10000')
        Wait-PianinoText 'Scale one filtered row' 192 1
        Test-ScalePage filtered 10000 1 1
        Save-PianinoFrame scale-filtered Ready 880 520
        $window.ClickSync(330,130)
        Wait-PianinoText 'Scale reset all rows' 192 10000
        Test-ScalePage reset 10000 4 4
        $window.ClickSync(90,472)
        Wait-PianinoText 'Scale back to studio' 190 0
        Wait-PianinoText 'Scale silent' 43 0
        Close-PianinoRun Ready
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
    }
    if ((Get-FileHash -LiteralPath $index).Hash -ne $hash -or [IO.File]::GetLastWriteTimeUtc($index).Ticks -ne $stamp) {
        throw 'Scale read-only scenario rewrote the index'
    }
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_SCALE_WINDOW_PASS $($proof.checks) checks, $($proof.refreshes) refreshes, 10000 rows"
}
