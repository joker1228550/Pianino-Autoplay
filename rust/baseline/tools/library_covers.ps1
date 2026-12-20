# M1.55. Run under check_window.ps1, with isolated indexes and no desktop input.
# Produce a 24-bit, bottom-up, 192px bitmap so both the file decoder and the
# 96px thumbnail path must run. The two palettes are distinguishable on screen.
function New-PianinoCoverFixture([string]$Path, [bool]$Mint) {
    $side = 192
    $pixels = [byte[]]::new($side * $side * 3)
    for ($y=0; $y -lt $side; ++$y) {
        $at = ($side - 1 - $y) * $side * 3
        for ($x=0; $x -lt $side; ++$x) {
            # Sky, sun, hills and piano keys.
            $r = 32 + [int]($y * 0.85)
            $g = 27 + [int]($y * 0.45)
            $b = 92 + [int]($y * 0.6)
            if (($x-111)*($x-111) + ($y-74)*($y-74) -le 48*48) {
                if ($Mint) { $r=87; $g=249; $b=104 }
                else { $r=250; $g=92; $b=42 }
            }
            if ($y -gt 112 - [int](22*[Math]::Cos(($x-8)/29.0))) { $r=48; $g=36; $b=94 }
            if ($y -gt 120 - [int](13*[Math]::Cos(($x+43)/29.0))) { $r=21; $g=16; $b=54 }
            if ($y -ge 147) {
                $n = [int][Math]::Floor(($x+12)/24)
                if ($x%24 -gt 1 -and ($y -gt 172 -or $n -in 0,3,7,8 -or [Math]::Abs($x-$n*24) -gt 6)) {
                    $r=242; $g=240; $b=255
                } else { $r=18; $g=16; $b=42 }
            }
            $pixels[$at++] = $b
            $pixels[$at++] = $g
            $pixels[$at++] = $r
        }
    }
    $writer = [IO.BinaryWriter]::new([IO.File]::Create($Path))
    try {
        $writer.Write([uint16]0x4d42)
        foreach ($v in @((54+$pixels.Length),0,54,40,$side,$side)) { $writer.Write([int]$v) }
        $writer.Write([uint16]1)
        $writer.Write([uint16]24)
        foreach ($v in @(0,$pixels.Length,2835,2835,0,0)) { $writer.Write([int]$v) }
        $writer.Write($pixels)
    } finally { $writer.Dispose() }
}

function Test-PianinoLibraryCovers {
    $root = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Обложки 🎹')).FullName
    $source = [IO.Directory]::CreateDirectory((Join-Path $root 'Мои композиции')).FullName
    $primary = [IO.Directory]::CreateDirectory((Join-Path $root 'Индекс')).FullName
    $imported = [IO.Directory]::CreateDirectory((Join-Path $root 'Из архива')).FullName
    $automatic = [IO.Directory]::CreateDirectory((Join-Path $root 'Без выбранной обложки')).FullName
    $picture = Join-Path $root 'Вечер за роялем.bmp'
    $zip = Join-Path $root 'С обложкой.pianino.zip'
    $autoZip = Join-Path $root 'Изображение страницы.pianino.zip'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),(Join-Path $source '01 Этюд.mid'))
    [IO.File]::Copy((Join-Path $fixtureDir 't08-tail.autoplay'),(Join-Path $source '02 Архив.autoplay'))
    [IO.File]::WriteAllText((Join-Path $source '03 Буквы.txt'),'t [uy] p',[Text.UTF8Encoding]::new($false))
    function Get-CoverHash([string]$File) { (Get-FileHash -LiteralPath $File).Hash.ToLowerInvariant() }
    $before = $evidence.notation.checks.Count
    $runs = $evidence.closed_runs.Count
    $proof = [ordered]@{
        physical_input=$false
        native_picker=$false
        song_sha256=[ordered]@{}
        pixels=[Collections.Generic.List[object]]::new()
    }
    $evidence['covers']=$proof
    foreach ($file in [IO.Directory]::GetFiles($source)) {
        $proof.song_sha256[[IO.Path]::GetFileName($file)] = Get-CoverHash $file
    }

    function Save-CoverList([string]$Name,[string]$Color,[int]$Width=880,[int]$Height=520) {
        Save-PianinoFrame $Name Ready $Width $Height
        $shot = [Drawing.Bitmap]::new((Join-Path $OutputDir "$Name.png"))
        try {
            $warm = $mint = $stray = 0
            # Only inspect the thumbnail column. Do not count status text,
            # the selection checkbox or any part of the studio background.
            for ($y=150; $y -lt 267; ++$y) {
                for ($x=74; $x -lt 120; ++$x) {
                    $p = $shot.GetPixel($x,$y)
                    if ($p.R -gt 212 -and $p.G -ge 60 -and $p.G -lt 136 -and $p.B -lt 82) {
                        if ($y -lt 187) { ++$warm } else { ++$stray }
                    }
                    if ($p.G -gt 206 -and $p.R -ge 44 -and $p.R -lt 132 -and $p.B -lt 144) {
                        if ($y -lt 187) { ++$mint } else { ++$stray }
                    }
                }
            }
            $proof.pixels.Add([ordered]@{name=$Name; warm=$warm; mint=$mint; stray=$stray})
            if ($stray -or ($Color -eq 'warm' -and ($warm -lt 30 -or $mint)) -or
                ($Color -eq 'mint' -and ($mint -lt 30 -or $warm)) -or
                ($Color -eq 'none' -and ($warm -or $mint))) {
                throw "Unexpected cover in $Name. Warm $warm, mint $mint, other rows $stray."
            }
        } finally { $shot.Dispose() }
    }

    function Open-CoverPanel([string]$Step) {
        $window.ClickSync(95,169)
        Wait-PianinoText "Covers $Step panel open" 295 1
        Wait-PianinoText "Covers $Step panel ready" 298 0
    }
    function Confirm-CoverList([string]$Step,[int]$Mode,[int]$Visible) {
        Wait-PianinoText "Covers $Step list" 295 0
        Wait-PianinoText "Covers $Step stored mode" 296 $Mode
        Wait-PianinoText "Covers $Step thumbnail" 297 $Visible
        Wait-PianinoText "Covers $Step worker idle" 298 0
        Wait-PianinoText "Covers $Step selected ID" 263 1
        Wait-PianinoText "Covers $Step focused index" 194 0
        Wait-PianinoText "Covers $Step selection" 193 1
    }
    function Select-CoverFile([string]$Step) {
        $window.ClickSync(430,190)
        Wait-PianinoText "Covers $Step manual candidate" 301 1
        Wait-PianinoText "Covers $Step preview ready" 298 0
        Wait-PianinoText "Covers $Step preview pixels" 302 1
        Wait-PianinoText "Covers $Step valid" 197 0
    }
    function Hide-Cover([string]$Step) {
        Open-CoverPanel $Step
        $window.ClickSync(430,248)
        Wait-PianinoText "Covers $Step hide candidate" 301 2
        Wait-PianinoText "Covers $Step hidden preview" 302 0
        $window.ClickSync(760,472)
        Confirm-CoverList $Step 2 0
    }
    function Restore-Cover([string]$Step,[int]$Visible) {
        Open-CoverPanel $Step
        $window.ClickSync(645,248)
        Wait-PianinoText "Covers $Step auto candidate" 301 0
        Wait-PianinoText "Covers $Step auto preview" 302 $Visible
        Wait-PianinoText "Covers $Step resolved" 298 0
        $window.ClickSync(760,472)
        Confirm-CoverList $Step 0 $Visible
    }
    function Test-CoverTransfer([string]$Step,[int]$X) {
        $window.ClickSync(615,32)
        Wait-PianinoText "Covers $Step archive panel" 250 1
        $window.ClickSync($X,94)
        Wait-PianinoText "Covers $Step archive preview" 251 2
        Wait-PianinoText "Covers $Step all tracks" 252 3
        $window.ClickSync(742,472)
        Wait-PianinoText "Covers $Step archive complete" 251 4
        $window.ClickSync(100,472)
        Wait-PianinoText "Covers $Step archive closed" 250 0
    }
    function Test-CoverZip {
        $archive = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            $reader = [IO.StreamReader]::new($archive.GetEntry('library.json').Open(),[Text.Encoding]::UTF8)
            try { $manifest=$reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
            $covers = @($archive.Entries | Where-Object { $_.FullName.StartsWith('covers/') })
            $one = @($manifest.Songs | Where-Object { $_.Entry.Title -ceq '01 Этюд' })
            if ($manifest.Songs.Count -ne 3 -or $covers.Count -ne 1 -or $one.Count -ne 1 -or
                !$one[0].Entry.HasCover -or $covers[0].FullName -cne "covers/$($one[0].Entry.Id).image" -or
                $covers[0].Length -gt 2MB) { throw 'Cover not attached to correct ZIP row.' }
            $stream = $covers[0].Open()
            try { $hash=(Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant() }
            finally { $stream.Dispose() }
            if ($hash -ne $one[0].CoverHash) { throw 'Cover bytes do not match ZIP manifest.' }
            $proof['png_sha256']=$hash
            $proof['png_bytes']=$covers[0].Length
        } finally { $archive.Dispose() }
        $proof['zip_sha256']=Get-CoverHash $zip
    }
    function New-UnverifiedCoverArchive {
        # Keep the exact image/song payloads. Only the independently supplied
        # legacy UserCover flag differs: AUTO does not prove song-art identity.
        $sourceArchive = [IO.Compression.ZipFile]::OpenRead($zip)
        $targetArchive = [IO.Compression.ZipFile]::Open($autoZip,[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($entry in $sourceArchive.Entries) {
                $memory = [IO.MemoryStream]::new()
                $stream = $entry.Open()
                try { $stream.CopyTo($memory); $bytes = $memory.ToArray() }
                finally { $stream.Dispose(); $memory.Dispose() }
                if ($entry.FullName -ceq 'library.json') {
                    $text = [Text.Encoding]::UTF8.GetString($bytes)
                    if ([regex]::Matches($text,'"UserCover":true').Count -ne 1) {
                        throw 'Expected one explicitly selected source cover.'
                    }
                    $bytes = [Text.Encoding]::UTF8.GetBytes($text.Replace('"UserCover":true','"UserCover":false'))
                }
                $target = $targetArchive.CreateEntry($entry.FullName).Open()
                try { $target.Write($bytes,0,$bytes.Length) } finally { $target.Dispose() }
            }
        } finally { $targetArchive.Dispose(); $sourceArchive.Dispose() }
        $proof['unverified_archive_sha256']=Get-CoverHash $autoZip
    }
    function Test-CoverRefresh {
        $firstFrame = $evidence.captures[-1].sha256
        $changed = $window.Practice(299,0)
        $started = $window.Practice(300,0)
        $cycles = $window.Practice(303,0)
        for ($round=1; $round -le 50; ++$round) {
            $prior = $window.Practice(303,0)
            if ($window.RefreshCovers() -ne 1) { throw "Cover refresh $round not accepted." }
            $deadline = $clock.ElapsedMilliseconds + 3500
            while ($window.Practice(298,0) -ne 0 -or $window.Practice(303,0) -le $prior) {
                if ($clock.ElapsedMilliseconds -ge $deadline) { throw "Cover refresh $round not completed." }
                Start-Sleep -Milliseconds 12
            }
            if ($window.Practice(299,0) -ne $changed -or $window.Practice(263,0) -ne 1 -or
                $window.Practice(194,0) -ne 0 -or $window.Practice(193,0) -ne 1 -or
                $window.Practice(297,0) -ne 1 -or $window.Practice(197,0)) {
                throw "Unchanged refresh $round moved selection, dropped a cover or dirtied a row."
            }
        }
        $proof['unchanged_refreshes']=50
        $proof['completed_cycles']=$window.Practice(303,0)-$cycles
        $proof['new_reads']=$window.Practice(300,0)-$started
        $proof['extra_row_changes']=$window.Practice(299,0)-$changed
        if ($proof.completed_cycles -lt 50 -or $proof.new_reads -lt 50) {
            throw 'Missing completed cover rereads.'
        }
        Save-CoverList covers-repeat warm
        if ($firstFrame -ne $evidence.captures[-1].sha256) { throw 'Unchanged cover requests changed the list pixels.' }
        $proof['unchanged_frame_sha256']=$firstFrame
    }

    $keyProfile = 'F2,F3,F4'
    $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute = $false
    $launch.WorkingDirectory = $info.WorkingDirectory
    $launch.Environment['LOCALAPPDATA']=$root
    $launch.Environment['PIANINO_LIBRARY_INPUT']=$source
    $launch.Environment['PIANINO_COVER_INPUT']=$picture
    $launch.Environment['PIANINO_BUNDLE_FULL']=$zip
    $launch.Environment['PIANINO_BUNDLE_IMPORT']=$zip
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }
    $index = Join-Path $primary 'music.pnlib'
    foreach ($stage in 'Install','Replace','Restore','Import','AutoImport','AutoReopen') {
        $launch.Environment['PIANINO_LIBRARY_DIR'] = if ($stage -in 'AutoImport','AutoReopen') { $automatic } elseif ($stage -eq 'Import') { $imported } else { $primary }
        $launch.Environment['PIANINO_BUNDLE_IMPORT'] = if ($stage -in 'AutoImport','AutoReopen') { $autoZip } else { $zip }
        if ($stage -eq 'AutoImport') { New-UnverifiedCoverArchive }
        if ($stage -eq 'Install') {
            [IO.File]::WriteAllBytes($picture,[byte[]](66,77,1,2,3))
        } elseif ($stage -eq 'Replace') {
            New-PianinoCoverFixture $picture $true
            $proof['mint_bmp_sha256']=Get-CoverHash $picture
        }
        $child = [Diagnostics.Process]::Start($launch)
        try {
            $window = Get-PianinoWindow
            Wait-PianinoState Ready "Covers $stage"
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            $notes=$window.Practice(70,0)
            $window.ClickSync(620,175)
            Wait-PianinoText "Covers $stage library" 190 1
            if ($stage -eq 'Install') {
                Wait-PianinoText 'Covers initial empty' 191 0
                $window.ClickSync(84,94)
                Wait-PianinoText 'Covers imported three' 191 3
                Wait-PianinoText 'Covers import complete' 198 0
                $proof['index_sha256']=Get-CoverHash $index
                $stamp=[IO.File]::GetLastWriteTimeUtc($index).Ticks
                Confirm-CoverList initial 0 0
                Save-CoverList covers-before none

                Open-CoverPanel broken
                $window.ClickSync(430,190)
                Wait-PianinoText 'Covers broken input rejected' 197 1
                Wait-PianinoText 'Covers broken decoder idle' 298 0
                Wait-PianinoText 'Covers broken no preview' 302 0
                Wait-PianinoText 'Covers broken retained list mode' 296 0
                Save-PianinoFrame covers-invalid Ready 880 520
                $window.ClickSync(760,472)
                if ($window.Practice(295,0) -ne 1 -or $window.Practice(298,0) -ne 0) {
                    throw 'A broken image enabled Apply.'
                }
                $window.Tap(27)
                Confirm-CoverList broken 0 0

                New-PianinoCoverFixture $picture $false
                $proof['warm_bmp_sha256']=Get-CoverHash $picture
                Open-CoverPanel first
                Select-CoverFile first
                Wait-PianinoText 'Covers preview has not committed' 296 0
                Save-PianinoFrame covers-preview Ready 880 520
                $window.ClickSync(760,472)
                Confirm-CoverList committed 1 1
                Save-CoverList covers-manual warm
                Test-CoverRefresh
                Set-PianinoClientSize 1280 720
                Save-CoverList covers-wide warm 1280 720
                Set-PianinoClientSize 880 520
                Test-CoverTransfer export 340
                Test-CoverZip
                if ((Get-CoverHash $picture) -ne $proof.warm_bmp_sha256) { throw 'Manual choice changed BMP.' }
            } elseif ($stage -eq 'Replace') {
                Wait-PianinoText 'Covers saved three' 191 3
                Confirm-CoverList reopened 1 1
                Save-CoverList covers-reopened warm
                Open-CoverPanel cancel
                Select-CoverFile cancel
                Save-PianinoFrame covers-replace-preview Ready 880 520
                $window.Tap(27)
                Confirm-CoverList cancelled 1 1
                Save-CoverList covers-cancelled warm
                Open-CoverPanel second
                Select-CoverFile second
                $window.ClickSync(760,472)
                Confirm-CoverList replaced 1 1
                Save-CoverList covers-replaced mint
                Hide-Cover hide
                Save-CoverList covers-hidden none
                if ((Get-CoverHash $picture) -ne $proof.mint_bmp_sha256) { throw 'Replacement changed BMP.' }
                [IO.File]::Delete($picture)
            } elseif ($stage -eq 'Restore') {
                Wait-PianinoText 'Covers hidden three' 191 3
                Confirm-CoverList persisted 2 0
                Restore-Cover original 0
                Save-CoverList covers-auto-empty none
            } elseif ($stage -eq 'Import') {
                Wait-PianinoText 'Covers clean target' 191 0
                Test-CoverTransfer import 550
                Wait-PianinoText 'Covers imported all' 191 3
                Confirm-CoverList imported 0 1
                Save-CoverList covers-import warm
                Hide-Cover archived
                Restore-Cover recovered 1
                Save-CoverList covers-archive-auto warm
                if ($proof.zip_sha256 -ne (Get-CoverHash $zip)) { throw 'Import changed the source archive.' }
            } elseif ($stage -eq 'AutoImport') {
                Wait-PianinoText 'Covers AUTO clean target' 191 0
                Test-CoverTransfer unverified 550
                Wait-PianinoText 'Covers AUTO imported all' 191 3
                Confirm-CoverList unverified 0 0
                Save-CoverList covers-unverified none
                $autoIndex = Join-Path $automatic 'music.pnlib'
                $proof['unverified_index_sha256']=Get-CoverHash $autoIndex

                Open-CoverPanel unverified-preview
                $window.ClickSync(166,338)
                Wait-PianinoText 'Covers AUTO explicit manual draft' 301 1
                Wait-PianinoText 'Covers AUTO preview ready' 298 0
                Wait-PianinoText 'Covers AUTO preview image' 302 1
                Wait-PianinoText 'Covers AUTO honest archive origin' 308 4
                Wait-PianinoText 'Covers AUTO preview not applied' 296 0
                Save-PianinoFrame covers-unverified-preview Ready 880 520
                $window.Tap(27)
                Confirm-CoverList unverified-cancel 0 0
                if ([IO.Directory]::Exists((Join-Path $automatic 'pn-covers'))) {
                    throw 'Archive preview/Cancel wrote a cover choice.'
                }
                Save-CoverList covers-unverified-cancel none

                Open-CoverPanel unverified-apply
                $window.ClickSync(166,338)
                Wait-PianinoText 'Covers AUTO chosen manual draft' 301 1
                Wait-PianinoText 'Covers AUTO chosen preview ready' 298 0
                Wait-PianinoText 'Covers AUTO chosen image' 302 1
                $window.ClickSync(760,472)
                Confirm-CoverList unverified-applied 1 1
                Save-CoverList covers-unverified-applied warm
            } else {
                Wait-PianinoText 'Covers explicit archive choice reopened' 191 3
                Confirm-CoverList unverified-reopened 1 1
                Save-CoverList covers-unverified-reopened warm
                Open-CoverPanel unverified-origin
                Wait-PianinoText 'Covers archive origin persisted' 308 4
                $window.Tap(27)
                Confirm-CoverList unverified-origin 1 1
                Restore-Cover unverified-reset 0
                Save-CoverList covers-unverified-reset none
            }
            if ($stage -in 'AutoImport','AutoReopen') {
                if ((Get-CoverHash $autoZip) -ne $proof.unverified_archive_sha256 -or
                    (Get-CoverHash (Join-Path $automatic 'music.pnlib')) -ne $proof.unverified_index_sha256) {
                    throw 'Explicit cover selection changed the source archive or library index.'
                }
            }
            Wait-PianinoText "Covers $stage healthy" 197 0
            $window.ClickSync(90,472)
            Wait-PianinoText "Covers $stage back to studio" 190 0
            Wait-PianinoText "Covers $stage score unchanged" 70 $notes
            Wait-PianinoText "Covers $stage no playback" 43 0
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
        $proof['final_index_sha256']=Get-CoverHash $index
        if ($proof.final_index_sha256 -ne $proof.index_sha256 -or
            [IO.File]::GetLastWriteTimeUtc($index).Ticks -ne $stamp -or [IO.File]::Exists("$index.writing")) {
            throw "Cover stage $stage changed the primary index."
        }
        foreach ($name in $proof.song_sha256.Keys) {
            if ($proof.song_sha256[$name] -ne (Get-CoverHash (Join-Path $source $name))) {
                throw "Cover stage $stage changed the song $name."
            }
        }
    }
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_COVERS_PASS $($proof.checks) checks, $($proof.unchanged_refreshes) refreshes, $($proof.clean_exits) clean exits"
    . "$PSScriptRoot/library_scale.ps1"
    Test-PianinoLargeLibrary
    . "$PSScriptRoot/library_clipboard.ps1"
    Test-PianinoSystemCoverClipboard
}
