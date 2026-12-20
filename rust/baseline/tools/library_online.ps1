# M1.59–60. The real child owns the modal picker and renders all screens.
# MusicBrainz, source pages, HTTPS bodies and DIB input use synthetic replies.
function Test-PianinoLibraryOnline {
    $root = [IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Редактор обложек 🎹')).FullName
    $local = [IO.Directory]::CreateDirectory((Join-Path $root 'Картинки')).FullName
    $library = [IO.Directory]::CreateDirectory((Join-Path $root 'Индекс')).FullName
    $index = Join-Path $library 'music.pnlib'
    $song = Join-Path $root '01 Этюд.mid'
    $mint = Join-Path $local 'Летний вечер.bmp'
    $warm = Join-Path $root 'Закат.bmp'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$song)
    New-PianinoCoverFixture $mint $true
    New-PianinoCoverFixture $warm $false
    function Get-OnlineHash([string]$Path) {
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $before = $evidence.notation.checks.Count
    $runs = $evidence.closed_runs.Count
    $proof = [ordered]@{
        physical_input=$false
        system_clipboard=$false
        simulated_replies=$true
        song_sha256=(Get-OnlineHash $song)
        local_sha256=(Get-OnlineHash $mint)
        fixture_sha256=(Get-OnlineHash $warm)
        dialogs=[Collections.Generic.List[object]]::new()
    }
    $evidence['online']=$proof
    function Test-OnlineList([string]$Step,[int]$Saved) {
        Wait-PianinoText "Online $Step list" 295 0
        Wait-PianinoText "Online $Step stored mode" 296 $Saved
        Wait-PianinoText "Online $Step thumbnail" 297 $Saved
        Wait-PianinoText "Online $Step idle" 298 0
        Wait-PianinoText "Online $Step selected ID" 263 1
        Wait-PianinoText "Online $Step selection" 193 1
    }
    function Open-OnlineEditor([string]$Step,[int]$Origin) {
        $window.ClickSync(95,169)
        Wait-PianinoText "Online $Step editor" 295 1
        Wait-PianinoText "Online $Step editor ready" 298 0
        Wait-PianinoText "Online $Step editor origin" 308 $Origin
    }
    function Test-OnlineDraft([string]$Step,[int]$Origin) {
        Wait-PianinoText "Online $Step in editor" 304 0
        Wait-PianinoText "Online $Step draft" 301 1
        Wait-PianinoText "Online $Step preview" 302 1
        Wait-PianinoText "Online $Step ready" 298 0
        Wait-PianinoText "Online $Step origin" 308 $Origin
        Wait-PianinoText "Online $Step healthy" 197 0
    }
    function Test-OnlineFile([int]$Origin) {
        $dir = Join-Path $library 'pn-covers'
        $paths = @(if ([IO.Directory]::Exists($dir)) { [IO.Directory]::GetFiles($dir) })
        if ($Origin -eq 0) {
            if ($paths) { throw 'Preview wrote a cover before confirmation.' }
            return
        }
        if ($paths.Count -ne 1 -or [IO.Path]::GetExtension($paths[0]) -ne '.pncover') {
            throw 'Expected exactly one committed cover file.'
        }
        $raw = [IO.File]::ReadAllBytes($paths[0])
        if ($raw.Length -lt 83 -or [Text.Encoding]::ASCII.GetString($raw,0,8) -cne 'PNCOVER2' -or
            [BitConverter]::ToUInt64($raw,8) -ne 1 -or $raw[48] -ne 1 -or
            [Convert]::ToHexString($raw,16,32) -ne $proof.song_sha256) {
            throw 'Unexpected stored song or mode.'
        }
        $length = [BitConverter]::ToUInt16($raw,49)
        $png = 51 + $length
        $size = $raw.Length - 32 - $png
        if ($length -gt 4096 -or $size -lt 57 -or $size -gt 2MB -or
            [Convert]::ToHexString($raw,$png,8) -ne '89504E470D0A1A0A') {
            throw 'Invalid cover payload.'
        }
        $label = [Text.UTF8Encoding]::new($false,$true).GetString($raw,51,$length)
        if (($Origin -eq 1 -and $label -cne 'MusicBrainz · Piano · Вечерние этюды · 11111111-1111-1111-1111-111111111111') -or
            ($Origin -eq 2 -and $label -cne 'HTTPS · art.example.org') -or
            ($Origin -eq 3 -and $label -cne 'Изображение страницы · onlinesequencer.net') -or
            $label.Contains('://') -or $label.Contains($root)) {
            throw 'Unexpected persisted origin or private source path.'
        }
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $body = [Convert]::ToHexString($sha.ComputeHash($raw,0,$raw.Length-32))
            if ($body -ne [Convert]::ToHexString($raw,$raw.Length-32,32)) { throw 'Cover checksum mismatch.' }
            $hash = [Convert]::ToHexString($sha.ComputeHash($raw,$png,$size)).ToLowerInvariant()
            if ($proof.Contains('png_sha256') -and $proof.png_sha256 -ne $hash) {
                throw 'The same image changed after an origin-only edit.'
            }
            $proof['png_sha256']=$hash
        } finally {
            $sha.Dispose()
        }
        # Retain the validated value actually read from the committed PNCOVER2.
        if ($Origin -eq 3) { $proof['page_origin']=$label }
        Get-OnlineHash $paths[0]
    }
    function Open-OnlineLink([string]$Step,[string]$Address,[switch]$Page) {
        $window.ClickSync(645,300)
        Wait-PianinoText "Online $Step link" 304 2
        if ($Page) {
            $window.ClickSync(480,170)
            Wait-PianinoText "Online $Step page" 304 3
        }
        Wait-PianinoText "Online $Step no old preview" 306 0
        $window.ClickSync(100,120)
        $window.TypeScore($Address)
        $window.ClickSync(770,120)
    }

    $keyProfile = 'F2,F3,F4'
    $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute = $false
    $launch.WorkingDirectory = $info.WorkingDirectory
    $launch.Environment['LOCALAPPDATA']=$root
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_LIBRARY_INPUT']=$song
    $launch.Environment['PIANINO_COVER_NATIVE_PICKER']=$local
    $launch.Environment['PIANINO_ONLINE_FIXTURE']=$warm
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }
    foreach ($stage in 'Search','Link','Restore') {
        $child = [Diagnostics.Process]::Start($launch)
        try {
            $window = Get-PianinoWindow
            Wait-PianinoState Ready "Online $stage"
            Set-PianinoClientSize 880 520
            $window.SimulateFocus($true)
            $notes=$window.Practice(70,0)
            $window.ClickSync(620,175)
            Wait-PianinoText "Online $stage library" 190 1
            if ($stage -eq 'Search') {
                Wait-PianinoText 'Online empty library' 191 0
                $window.ClickSync(84,94)
                Wait-PianinoText 'Online imported title' 191 1
                Wait-PianinoText 'Online import complete' 198 0
                $proof['index_sha256']=Get-OnlineHash $index
                $stamp=[IO.File]::GetLastWriteTimeUtc($index)
                Test-OnlineList initial 0

                # Click asynchronously so the owned shell modal can run.
                Open-OnlineEditor local 0
                $window.Click(430,190)
                $proof.dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Cover -Cancel))
                Wait-PianinoText 'Online picker cancelled' 302 0
                Wait-PianinoText 'Online picker idle' 298 0
                Wait-PianinoText 'Online picker clean' 197 0
                $window.Click(430,190)
                $proof.dialogs.Add((Invoke-PianinoLibraryDialog -Process $child -Owner $window.WindowHandle -Cover -Paths @($mint)))
                Test-OnlineDraft native 0
                Save-PianinoFrame online-native Ready 880 520
                $window.Tap(27)
                Test-OnlineList nativeCancel 0
                Open-OnlineEditor clipboard 0
                $window.ClickSync(645,190)
                Test-OnlineDraft dib 0
                Save-PianinoFrame online-dib Ready 880 520
                $window.Tap(27)
                Test-OnlineList dibCancel 0
                Test-OnlineFile 0

                Open-OnlineEditor artist 0
                $window.ClickSync(430,300)
                Wait-PianinoText 'Online search entered' 304 1
                $window.ClickSync(770,120)
                Wait-PianinoText 'Online ambiguous rows' 305 2
                Wait-PianinoText 'Online ambiguous confirm' 309 1
                Wait-PianinoText 'Online ambiguous idle' 298 0
                Wait-PianinoText 'Online ambiguous no preview' 306 0
                Save-PianinoFrame online-choices Ready 880 520
                # The second edition deliberately completes late. Cancel before
                # waiting for the worker and check the unmodified draft.
                $window.ClickSync(500,236)
                Wait-PianinoText 'Online delayed selection' 307 2
                $window.Tap(27)
                Wait-PianinoText 'Online cancelled search' 304 0
                Wait-PianinoText 'Online cancelled idle' 298 0
                Wait-PianinoText 'Online cancelled no draft' 302 0
                Wait-PianinoText 'Online cancelled no origin' 308 0
                Test-OnlineFile 0

                $window.ClickSync(430,300)
                Wait-PianinoText 'Online exact entered' 304 1
                $window.ClickSync(390,120)
                $window.TypeScore('Piano')
                $window.ClickSync(770,120)
                Wait-PianinoText 'Online exact rows' 305 2
                Wait-PianinoText 'Online exact automatic' 309 0
                Wait-PianinoText 'Online exact selected' 307 1
                Wait-PianinoText 'Online exact preview' 306 1
                Wait-PianinoText 'Online exact ready' 298 0
                Save-PianinoFrame online-exact Ready 880 520
                Set-PianinoClientSize 1280 720
                Save-PianinoFrame online-wide Ready 1280 720
                Set-PianinoClientSize 880 520
                $window.ClickSync(760,472)
                Test-OnlineDraft brainz 1
                Wait-PianinoText 'Online not committed' 296 0
                Save-PianinoFrame online-draft Ready 880 520
                Test-OnlineFile 0
                $window.ClickSync(760,472)
                Test-OnlineList saved 1
                $proof['musicbrainz_sha256']=Test-OnlineFile 1
            } elseif ($stage -eq 'Link') {
                Test-OnlineList reopened 1
                Open-OnlineEditor reopened 1
                Save-PianinoFrame online-reopened Ready 880 520
                $addresses=[ordered]@{
                    private='https://127.0.0.1/test'
                    redirect='https://art.example.org/moved.bmp'
                    missing='https://art.example.org/absent.bmp'
                    noArt='https://virtualpiano.net/music-sheet/empty/'
                }
                foreach ($case in $addresses.Keys) {
                    Open-OnlineLink $case $addresses[$case] -Page:($case -eq 'noArt')
                    Wait-PianinoText "Online $case rejected" 197 1
                    Wait-PianinoText "Online $case idle" 298 0
                    Wait-PianinoText "Online $case empty" 306 0
                    if ($case -eq 'redirect') { Save-PianinoFrame online-rejected Ready 880 520 }
                    $window.ClickSync(90,472)
                    Wait-PianinoText "Online $case back" 304 0
                    Wait-PianinoText "Online $case kept draft" 308 1
                    if ((Test-OnlineFile 1) -ne $proof.musicbrainz_sha256) { throw 'Failed download replaced the committed cover.' }
                }
                Open-OnlineLink source 'https://onlinesequencer.net/318601' -Page
                Wait-PianinoText 'Online source successful' 306 1
                Wait-PianinoText 'Online source complete' 298 0
                Wait-PianinoText 'Online source healthy' 197 0
                Save-PianinoFrame online-page Ready 880 520
                $window.ClickSync(760,472)
                Test-OnlineDraft sequence 3
                if ((Test-OnlineFile 1) -ne $proof.musicbrainz_sha256) { throw 'Page preview changed the committed origin.' }
                $window.ClickSync(760,472)
                Test-OnlineList pageSaved 1
                $proof['page_sha256']=Test-OnlineFile 3
                if ($proof.page_sha256 -eq $proof.musicbrainz_sha256) { throw 'Page origin was not persisted.' }
                Open-OnlineEditor pageReopened 3
                Save-PianinoFrame online-page-origin Ready 880 520

                Open-OnlineLink direct 'https://art.example.org/cover.bmp'
                Wait-PianinoText 'Online direct successful' 306 1
                Wait-PianinoText 'Online direct complete' 298 0
                Wait-PianinoText 'Online direct healthy' 197 0
                Save-PianinoFrame online-link Ready 880 520
                $window.ClickSync(760,472)
                Test-OnlineDraft website 2
                Save-PianinoFrame online-link-draft Ready 880 520
                if ((Test-OnlineFile 3) -ne $proof.page_sha256) { throw 'Link preview changed the committed origin.' }
                $window.ClickSync(760,472)
                Test-OnlineList replaced 1
                $proof['direct_sha256']=Test-OnlineFile 2
                if ($proof.direct_sha256 -eq $proof.page_sha256) { throw 'Same pixels lost a change of origin.' }
            } else {
                Test-OnlineList persisted 1
                Open-OnlineEditor restored 2
                Save-PianinoFrame online-restored Ready 880 520
                $window.Tap(27)
                Test-OnlineList unchanged 1
                $proof['restored_sha256']=Test-OnlineFile 2
                if ($proof.direct_sha256 -ne $proof.restored_sha256) { throw 'Reopen changed the persisted cover.' }
            }
            Wait-PianinoText "Online $stage healthy" 197 0
            $window.ClickSync(90,472)
            Wait-PianinoText "Online $stage back" 190 0
            Wait-PianinoText "Online $stage score" 70 $notes
            Wait-PianinoText "Online $stage silent" 43 0
            Close-PianinoRun Ready
        } finally {
            if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
            $child.Dispose()
        }
        $proof['final_index_sha256']=Get-OnlineHash $index
        if ($proof.final_index_sha256 -ne $proof.index_sha256 -or
            [IO.File]::GetLastWriteTimeUtc($index) -ne $stamp -or
            (Get-OnlineHash $song) -ne $proof.song_sha256 -or
            (Get-OnlineHash $mint) -ne $proof.local_sha256 -or
            (Get-OnlineHash $warm) -ne $proof.fixture_sha256) {
            throw "Online $stage changed the index or input files."
        }
    }
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_ONLINE_PASS $($proof.checks) checks, $($proof.dialogs.Count) native dialogs, $($proof.clean_exits) clean exits"
}
