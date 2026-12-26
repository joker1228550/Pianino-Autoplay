# T21 native notification proof in two owned --ci processes. The foreground
# context is explicitly synthetic; no desktop input or sound is authorized.
function Wait-NoticeMetric([string]$Step,[int]$Metric,[int]$Expected) {
    $deadline=$clock.ElapsedMilliseconds+5000
    do {
        $value=$window.Notice($Metric)
        if($value -eq $Expected){
            $evidence.notifications.checks.Add([ordered]@{step=$Step;metric=$Metric;value=$value})
            return
        }
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Notifications $Step. Metric $Metric expected $Expected, observed $value."
}

function Invoke-NoticeFixture([int]$Operation,[int]$Index=0) {
    if($window.NoticeEvent($Operation,$Index) -ne 1){throw "Notification fixture $Operation was refused"}
}

function Get-NoticePanel([string]$Page) {
    $deadline=$clock.ElapsedMilliseconds+3000
    do {
        $panel=$window.OwnedNotice($Page)
        if($null -ne $panel){return $panel}
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "No owned notification window: $Page"
}

function Set-NoticeSize($Panel,[int]$Width,[int]$Height) {
    $Panel.Resize($Width,$Height)
    $deadline=$clock.ElapsedMilliseconds+3000
    do {
        $size=$Panel.Client()
        if($size[0] -eq $Width -and $size[1] -eq $Height -and $size[2] -eq 96){return}
        Start-Sleep -Milliseconds 12
    } while($clock.ElapsedMilliseconds -lt $deadline)
    throw "Notification client geometry differs: $($size -join ',')"
}

function Save-NoticeFrame([string]$Name,$Panel,[int]$Width,[int]$Height) {
    $size=$Panel.Client()
    if($size[0] -ne $Width -or $size[1] -ne $Height -or $size[2] -ne 96 -or $window.State() -ne 'Ready'){
        throw "Unexpected notification geometry or player state before $Name"
    }
    $bitmap=[Drawing.Bitmap]::new($Width,$Height,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try {
        $graphics=[Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc=$graphics.GetHdc()
            try {$Panel.PrintOwnedClient($dc)} finally {$graphics.ReleaseHdc($dc)}
        } finally {$graphics.Dispose()}
        $rect=[Drawing.Rectangle]::new(0,0,$Width,$Height)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
        try {
            $colors,$nonblack,$bright,$sampled=[PianinoWindowProbe]::SampleRgb($data.Scan0,$data.Stride,$Width,$Height)
        } finally {$bitmap.UnlockBits($data)}
        $file=Join-Path $OutputDir "$Name.png"
        if([IO.File]::Exists($file)){throw "Duplicate notification frame: $Name"}
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        if($colors -lt 8 -or $nonblack -lt 100 -or $bright -lt 10){
            throw "Blank notification frame: $Name colors=$colors nonblack=$nonblack bright=$bright sampled=$sampled"
        }
        $evidence.notifications.captures.Add([ordered]@{
            file="$Name.png";width=$Width;height=$Height;dpi=$size[2];state='Ready'
            capture='PrintWindow/PW_CLIENTONLY';sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
            colors=$colors;nonblack=$nonblack;bright=$bright;sampled=$sampled
        })
    } finally {$bitmap.Dispose()}
}

function Assert-NoticeProfile([string]$Path,[string]$Expected,[string]$Reason) {
    $actual=[IO.File]::ReadAllBytes($Path)
    $bytes=[Text.Encoding]::ASCII.GetBytes($Expected)
    if($actual.Length -ne $bytes.Length){throw $Reason}
    for($i=0;$i -lt $bytes.Length;$i++){
        if($actual[$i] -ne $bytes[$i]){throw $Reason}
    }
}

function Test-NotificationsIsolated {
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'Notifications')).FullName
    $local=[IO.Directory]::CreateDirectory((Join-Path $root 'Profile')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Music')).FullName
    $noticeProfile=Join-Path $root 'notice-ui.json'
    # Keep a foreign value's whitespace, escape spelling and decimal token.
    # The two mask high bits belong to another version and must also survive.
    $foreign='{ "nested" : [ 1, true, {"label":"\u0041"} ], "ratio":1.20e+2 }'
    $source='{"ForeignPanel":'+$foreign+',"NoticePopupMask3187":263,"NoticeHistoryMask3187":647}'+"`n"
    $savedLines=@(
        '{',('  "ForeignPanel": '+$foreign+','),'  "NoticePopupMask3187": 504,',
        '  "NoticeHistoryMask3187": 634,','  "NoticeCorner3187": 3,','  "NoticeSeconds3187": 7,',
        '  "NoticeSound3187": true,','  "NoticeQuietDuringPlayback3187": false','}'
    )
    $savedExpected=($savedLines -join "`n")+"`n"
    $corrupt='{"NoticePopupMask3187":'
    [IO.File]::WriteAllBytes($noticeProfile,[Text.Encoding]::ASCII.GetBytes($source))
    [IO.File]::Copy($noticeProfile,(Join-Path $OutputDir 'notifications-source-profile.json'))
    $beforeRuns=$evidence.closed_runs.Count
    $proof=[ordered]@{
        schema='pianino.notifications.native.v2';synthetic_context=$true
        physical_input=$false;physical_sound=$false;physical_game=$false;physical_audio=$false
        checks=[Collections.Generic.List[object]]::new();captures=[Collections.Generic.List[object]]::new()
        source_profile_sha256=(Get-FileHash -LiteralPath $noticeProfile).Hash.ToLowerInvariant()
        reset_cancel_preserved=$false;foreign_values_preserved=$false;upper_masks_preserved=$false
        saved_and_restarted=$false;corrupt_source_preserved=$false;toast_focus_preserved=$false
        typed_action_navigation_only=$false;clean_exits=0;passed=$false
    }
    $evidence['notifications']=$proof
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=Split-Path -Parent $Exe
    foreach($arg in @('--ci',$Bank,$Midi)){$launch.ArgumentList.Add($arg)}
    $launch.Environment['LOCALAPPDATA']=$local
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_NOTICE_PROFILE']=$noticeProfile
    $launch.Environment['PIANINO_OFFLINE_METADATA']='1'
    $child=[Diagnostics.Process]::Start($launch)
    $window=$null
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Notifications isolated startup'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Wait-NoticeMetric 'Notifications startup profile accepted' 19 0
        Wait-NoticeMetric 'Notifications startup history empty' 0 0
        Wait-NoticeMetric 'Notifications default popup mask' 8 7
        Wait-NoticeMetric 'Notifications default history mask' 9 135
        Wait-NoticeMetric 'Notifications default sound off' 12 0
        Wait-NoticeMetric 'Notifications default quiet on' 13 1
        Wait-NoticeMetric 'Notifications idle timer absent' 14 0
        Invoke-NoticeFixture 8
        Invoke-NoticeFixture 1
        Wait-NoticeMetric 'Notifications fifty loads and selections stay out of history' 0 0
        Wait-NoticeMetric 'Notifications fifty loads and selections show no popup' 5 0
        $focusBefore=$window.FocusState()
        Invoke-NoticeFixture 2
        Invoke-NoticeFixture 2
        Wait-NoticeMetric 'Notifications repeated error has one entry' 0 1
        Wait-NoticeMetric 'Notifications repeated error has one unread entry' 1 1
        Wait-NoticeMetric 'Notifications repeated error increments count' 35 2
        Wait-NoticeMetric 'Notifications error popup visible' 5 1
        Wait-NoticeMetric 'Notifications fixture emits no physical beep' 17 0
        $toast=Get-NoticePanel 'Toast'
        Save-NoticeFrame 'notifications-toast' $toast 368 148
        if($window.FocusState() -cne $focusBefore){throw 'Notification toast changed owner activation or focus'}
        $proof.toast_focus_preserved=$true
        Invoke-NoticeFixture 9
        Wait-NoticeMetric 'Notifications background context hides popup' 5 0
        Invoke-NoticeFixture 8
        # The existing visible bell opens the real center.
        Invoke-NoticeFixture 10
        Wait-NoticeMetric 'Notifications owner focus is ready before center' 44 1
        $window.ClickSync(839,32)
        Wait-NoticeMetric 'Notifications bell opens center' 6 1
        Wait-NoticeMetric 'Notifications center delivers owner focus loss' 44 0
        Wait-NoticeMetric 'Notifications opening center preserves unread events' 1 1
        $center=Get-NoticePanel 'Center'
        Set-NoticeSize $center 560 490
        $center.ClickSync(120,86)
        $query='проверка источник'
        $center.TypeScore($query)
        Wait-NoticeMetric 'Notifications center searches source and message' 29 1
        $center.ClickSync(461,28)
        Wait-NoticeMetric 'Notifications unread filter is explicitly selected' 45 1
        Wait-NoticeMetric 'Notifications unread filter retains query' 41 17
        Wait-NoticeMetric 'Notifications filtered selection identifies the exact event' 20 1
        Wait-NoticeMetric 'Notifications selected event includes the second occurrence' 47 2
        Save-NoticeFrame 'notifications-center-compact' $center 560 490
        $center.ClickSync(438,295)
        Wait-NoticeMetric 'Notifications explicit MarkRead acknowledges only selected event' 1 0
        Wait-NoticeMetric 'Notifications read event leaves unread results' 29 0
        Wait-NoticeMetric 'Notifications MarkRead preserves the query' 41 17
        Wait-NoticeMetric 'Notifications empty unread result cannot be cleared' 49 0
        $center.Tap(27)
        Wait-NoticeMetric 'Notifications filtered center closes normally' 6 0
        $window.ClickSync(839,32)
        Wait-NoticeMetric 'Notifications center reopens without altering read state' 6 1
        $center=Get-NoticePanel 'Center'
        Wait-NoticeMetric 'Notifications reopen retains unread filter' 45 1
        Wait-NoticeMetric 'Notifications reopen retains exact query length' 41 17
        Wait-NoticeMetric 'Notifications reopen retains empty unread result' 29 0
        $center.ClickSync(341,28)
        Wait-NoticeMetric 'Notifications All restores the same filtered event' 20 1
        Wait-NoticeMetric 'Notifications read action advances selected event revision' 47 3
        Wait-NoticeMetric 'Notifications restored selected event is read' 48 0
        $center.ClickSync(120,86)
        $center.TypeScore([string]::new([char]8,$query.Length))
        Wait-NoticeMetric 'Notifications query clears by ordinary editing' 41 0
        $center.Tap(27)
        Invoke-NoticeFixture 3
        Wait-NoticeMetric 'Notifications update joins ordinary history' 0 2
        Wait-NoticeMetric 'Notifications update action pending' 30 1
        $window.ClickSync(839,32)
        $center=Get-NoticePanel 'Center'
        $center.ClickSync(378,86)
        Wait-NoticeMetric 'Notifications Clear shows one exact removable event' 46 1
        Wait-NoticeMetric 'Notifications Clear does not erase before confirmation' 0 2
        Wait-NoticeMetric 'Notifications confirmation initially focuses Cancel' 37 416
        Save-NoticeFrame 'notifications-center-confirm-compact' $center 560 490
        $center.Tap(27)
        Wait-NoticeMetric 'Notifications Escape cancels only confirmation' 46 -1
        Wait-NoticeMetric 'Notifications Cancel keeps center open' 6 1
        Wait-NoticeMetric 'Notifications Cancel preserves both events' 0 2
        Wait-NoticeMetric 'Notifications Cancel preserves exact selected ID' 20 1
        Invoke-NoticeFixture 5 2
        Wait-NoticeMetric 'Notifications fresh warning joins the existing history' 0 3
        $center.ClickSync(120,138)
        Wait-NoticeMetric 'Notifications changed-entry test selects the fresh warning' 20 3
        Wait-NoticeMetric 'Notifications fresh warning has its initial revision' 47 1
        $center.ClickSync(378,86)
        Wait-NoticeMetric 'Notifications second Clear captures two exact event revisions' 46 2
        Invoke-NoticeFixture 5 2
        Invoke-NoticeFixture 5 7
        Wait-NoticeMetric 'Notifications late events arrive while confirmation is open' 0 4
        Wait-NoticeMetric 'Notifications late occurrence advances the selected revision' 47 2
        Wait-NoticeMetric 'Notifications pending clear plan never expands' 46 2
        $center.ClickSync(118,384)
        Wait-NoticeMetric 'Notifications explicit confirmation consumes its plan once' 46 -1
        Wait-NoticeMetric 'Notifications confirmed old plan preserves changed and new events' 0 3
        Wait-NoticeMetric 'Notifications retained repeated event keeps its full count' 35 2
        Wait-NoticeMetric 'Notifications retained warning keeps exact selected ID' 20 3
        Wait-NoticeMetric 'Notifications old confirmation preserves current update' 30 1
        $center.ClickSync(378,86)
        Wait-NoticeMetric 'Notifications new Clear captures the current two ordinary events' 46 2
        $center.ClickSync(118,384)
        Wait-NoticeMetric 'Notifications clear retains only update' 0 1
        Wait-NoticeMetric 'Notifications clear retains update action' 30 1
        Wait-NoticeMetric 'Notifications clearing history does not acknowledge update' 1 1
        Wait-NoticeMetric 'Notifications current update is not a clearable event' 49 0
        $center.ClickSync(144,457)
        Wait-NoticeMetric 'Notifications typed action opens settings' 7 1
        Wait-NoticeMetric 'Notifications typed action closes center' 6 0
        Wait-NoticeMetric 'Notifications typed action queue drains' 15 0
        if($window.State() -ne 'Ready'){throw 'Notification action started an operation'}
        $proof.typed_action_navigation_only=$true
        $settings=Get-NoticePanel 'Settings'
        Set-NoticeSize $settings 560 490
        $settings.ClickSync(404,131)
        Wait-NoticeMetric 'Notifications edit changes only popup draft' 21 6
        Wait-NoticeMetric 'Notifications applied popup mask unchanged during edit' 8 7
        $settings.ClickSync(252,457)
        Wait-NoticeMetric 'Notifications reset restores popup defaults in draft' 21 7
        $settings.ClickSync(479,457)
        Wait-NoticeMetric 'Notifications cancel closes settings' 7 0
        Assert-NoticeProfile $noticeProfile $source 'Notification Reset or Cancel wrote the profile'
        $proof.reset_cancel_preserved=$true
        Invoke-NoticeFixture 4
        Wait-NoticeMetric 'Notifications history capped at one hundred' 0 100
        Wait-NoticeMetric 'Notifications bounded history preserves update' 30 1
        Invoke-NoticeFixture 6
        Wait-NoticeMetric 'Notifications center exposes bounded history' 29 100
        $center=Get-NoticePanel 'Center'
        Set-NoticeSize $center 800 620
        Save-NoticeFrame 'notifications-center-bounded' $center 800 620
        $center.Tap(27)
        Invoke-NoticeFixture 7
        Wait-NoticeMetric 'Notifications settings reopened for save' 7 1
        Wait-NoticeMetric 'Notifications all eight categories available' 28 8
        $settings=Get-NoticePanel 'Settings'
        Set-NoticeSize $settings 560 490
        $popup=7
        for($category=0;$category -lt 8;$category++){
            $settings.ClickSync(404,(131+25*$category))
            $popup=$popup -bxor (1 -shl $category)
            Wait-NoticeMetric "Notifications popup category $category toggles in draft" 21 $popup
        }
        $history=135
        for($category=0;$category -lt 8;$category++){
            $settings.ClickSync(502,(131+25*$category))
            if($category -ne 1){$history=$history -bxor (1 -shl $category)}
            Wait-NoticeMetric "Notifications history category $category preserves update rule" 22 $history
        }
        $settings.ClickSync(459,388)
        Wait-NoticeMetric 'Notifications sound can be enabled in draft' 25 1
        $settings.ClickSync(170,388)
        Wait-NoticeMetric 'Notifications quiet can be disabled in draft' 26 0
        for($corner=0;$corner -lt 3;$corner++){$settings.ClickSync(148,348)}
        Wait-NoticeMetric 'Notifications corner cycles through all choices' 23 3
        $settings.ClickSync(524,348)
        $settings.Tap(13)
        Wait-NoticeMetric 'Notifications duration accepts mouse and focused Enter' 24 7
        Wait-NoticeMetric 'Notifications changed settings remain a draft' 27 1
        Save-NoticeFrame 'notifications-settings-compact' $settings 560 490
        Set-NoticeSize $settings 800 620
        Save-NoticeFrame 'notifications-settings-wide' $settings 800 620
        $settings.ClickSync(95,587)
        Wait-NoticeMetric 'Notifications Save closes settings' 7 0
        Wait-NoticeMetric 'Notifications one successful explicit Save' 32 1
        Wait-NoticeMetric 'Notifications enabled sound still emits no physical beep in CI' 17 0
        Assert-NoticeProfile $noticeProfile $savedExpected 'Notification Save changed a foreign JSON token or mask high bit'
        $proof.foreign_values_preserved=$true
        $proof.upper_masks_preserved=$true
        $proof['saved_profile_sha256']=(Get-FileHash -LiteralPath $noticeProfile).Hash.ToLowerInvariant()
        [IO.File]::Copy($noticeProfile,(Join-Path $OutputDir 'notifications-saved-profile.json'))
        Close-PianinoRun Ready
        $child.Dispose()
        $child=$null
        $window=$null

        $child=[Diagnostics.Process]::Start($launch)
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'Notifications saved profile restart'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        Invoke-NoticeFixture 8
        Wait-NoticeMetric 'Notifications restart restores popup mask' 8 248
        Wait-NoticeMetric 'Notifications restart restores history mask' 9 122
        Wait-NoticeMetric 'Notifications restart restores corner' 10 3
        Wait-NoticeMetric 'Notifications restart restores duration' 11 7
        Wait-NoticeMetric 'Notifications restart restores sound choice' 12 1
        Wait-NoticeMetric 'Notifications restart restores quiet choice' 13 0
        Wait-NoticeMetric 'Notifications restart emits no physical beep' 17 0
        $proof.saved_and_restarted=$true
        Invoke-NoticeFixture 7
        $settings=Get-NoticePanel 'Settings'
        Set-NoticeSize $settings 560 490
        # Corrupt only this private source after the real editor has opened.
        # A stale draft must neither overwrite it nor report a successful Save.
        [IO.File]::WriteAllBytes($noticeProfile,[Text.Encoding]::ASCII.GetBytes($corrupt))
        $settings.ClickSync(95,457)
        Wait-NoticeMetric 'Notifications corrupt source refuses stale draft Save' 33 1
        Wait-NoticeMetric 'Notifications refused Save leaves settings open' 7 1
        Wait-NoticeMetric 'Notifications refused Save records no success' 32 0
        Save-NoticeFrame 'notifications-settings-refused' $settings 560 490
        $settings.Tap(27)
        Invoke-NoticeFixture 7
        Wait-NoticeMetric 'Notifications reopening reports corrupt source' 19 1
        Wait-NoticeMetric 'Notifications corrupt source disables Save' 34 0
        Assert-NoticeProfile $noticeProfile $corrupt 'Notification refusal changed the corrupt source'
        $proof.corrupt_source_preserved=$true
        $proof['corrupt_profile_sha256']=(Get-FileHash -LiteralPath $noticeProfile).Hash.ToLowerInvariant()
        [IO.File]::Copy($noticeProfile,(Join-Path $OutputDir 'notifications-corrupt-profile.json'))
        Close-PianinoRun Ready
        $proof.clean_exits=$evidence.closed_runs.Count-$beforeRuns
        if($proof.clean_exits -ne 2){throw 'Notifications did not complete two clean owned-process exits'}
        $proof.passed=$true
        Write-Host "NOTIFICATIONS_WINDOW_PASS $($proof.checks.Count) native checks, $($proof.captures.Count) owned-window frames, two clean exits; synthetic context, no physical input or sound"
    } finally {
        if($null -ne $child){
            if(!$child.HasExited){
                if($null -ne $window){try{$window.Close()}catch{Write-Warning 'Notification owner unavailable during cleanup'}}
                if(!$child.WaitForExit(2000)){$child.Kill();[void]$child.WaitForExit(5000)}
            }
            $child.Dispose()
        }
    }
}
