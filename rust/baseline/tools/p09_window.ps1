# P09 native UI acceptance on an owned --ci window, without audio routing
# or game input. Called only after opening a disposable library score.
function New-P09Fixture([string]$Path) {
    $writer=[IO.BinaryWriter]::new([IO.File]::Open($Path,[IO.FileMode]::CreateNew))
    try {
        $ascii=[Text.Encoding]::ASCII
        $frames=4410
        $writer.Write($ascii.GetBytes('RIFF'))
        $writer.Write([uint32](36+2*$frames))
        $writer.Write($ascii.GetBytes('WAVEfmt '))
        $writer.Write([uint32]16)
        $writer.Write([uint16]1)
        $writer.Write([uint16]1)
        $writer.Write([uint32]44100)
        $writer.Write([uint32]88200)
        $writer.Write([uint16]2)
        $writer.Write([uint16]16)
        $writer.Write($ascii.GetBytes('data'))
        $writer.Write([uint32](2*$frames))
        for($i=0;$i -lt $frames;$i++){
            $writer.Write([int16](($i % 101)*20-1000))
        }
    } finally {
        $writer.Dispose()
    }
}

function Test-P09Window {
    $window.Tap(0x78)
    Wait-PianinoGame 'P09 preparation opened' 100 1
    Wait-PianinoGame 'P09 preparation ready' 101 1
    $window.ClickSync(370,32)
    Wait-PianinoGame 'P09 settings page' 129 0
    Wait-PianinoGame 'P09 no initial attachment' 130 0
    $window.ClickSync(180,149)
    Wait-PianinoGame 'P09 exact decoded PCM frames' 131 4410
    Wait-PianinoGame 'P09 analysis worker joined' 140 0
    Wait-PianinoGame 'P09 attachment remains disabled' 132 0
    $window.ClickSync(180,197)
    Wait-PianinoGame 'P09 attachment enabled explicitly' 132 1
    $window.ClickSync(230,293)
    $window.ClickSync(230,293)
    $window.ClickSync(397,293)
    Wait-PianinoGame 'P09 exact one millisecond offset' 133 1
    Wait-PianinoGame 'P09 track draft dirty' 138 1
    $window.ClickSync(230,389)
    Wait-PianinoGame 'P09 track saved' 138 0
    Save-PianinoFrame p09-settings Ready 880 520

    $window.ClickSync(580,32)
    Wait-PianinoGame 'P09 calibration page' 129 1
    $window.ClickSync(811,157)
    Wait-PianinoGame 'P09 correction step ten' 134 10
    $window.ClickSync(708,157)
    $window.ClickSync(811,157)
    Wait-PianinoGame 'P09 correction step one' 134 11
    $window.ClickSync(811,231)
    Wait-PianinoGame 'P09 seating changed' 135 300
    $window.ClickSync(811,305)
    Wait-PianinoGame 'P09 lateness tolerance changed' 136 21
    $window.ClickSync(160,394)
    Wait-PianinoGame 'P09 F5 skips conflicting commands' 137 63
    Wait-PianinoGame 'P09 profile draft dirty' 139 1
    $window.ClickSync(756,484)
    Wait-PianinoGame 'P09 profile saved' 139 0
    Save-PianinoFrame p09-calibration Ready 880 520
    Set-PianinoClientSize 850 500
    Save-PianinoFrame p09-calibration-compact Ready 850 500
    Set-PianinoClientSize 880 520
    $window.Tap(27)
    Wait-PianinoGame 'P09 calibration back' 129 0

    $window.ClickSync(750,32)
    Wait-PianinoGame 'P09 live page' 129 2
    $window.ClickSync(570,484)
    Wait-PianinoGame 'P09 CI explicitly rejects live start' 142 1
    Wait-PianinoGame 'P09 no live worker in CI' 141 0
    Save-PianinoFrame p09-live-blocked Ready 880 520
    $window.Tap(27)
    Wait-PianinoGame 'P09 live back' 129 0
    $window.Tap(27)
    Wait-PianinoGame 'P09 settings closed' 129 -1
    $window.ClickSync(370,32)
    Wait-PianinoGame 'P09 settings reopened' 129 0
    Wait-PianinoGame 'P09 persisted attachment' 130 1
    Wait-PianinoGame 'P09 persisted enable' 132 1
    Wait-PianinoGame 'P09 persisted offset' 133 1
    Wait-PianinoGame 'P09 persisted correction' 134 11
    Wait-PianinoGame 'P09 persisted seating' 135 300
    Wait-PianinoGame 'P09 persisted tolerance' 136 21
    Wait-PianinoGame 'P09 persisted command' 137 63
    Wait-PianinoGame 'P09 no implicit live worker after reopen' 141 0
    $window.Tap(27)
    Wait-PianinoGame 'P09 settings closed after reload' 129 -1
    $window.Tap(27)
    Wait-PianinoGame 'P09 returned to ordinary player' 100 0
    Write-Host 'P09_WINDOW_PASS native settings, exact offsets, profile persistence and blocked CI live start'
}
