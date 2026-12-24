# Use the operating-system clipboard only on the disposable hosted Windows runner.
function Test-PianinoSystemCoverClipboard {
    $proof=[ordered]@{system_clipboard=$false; physical_input=$false}
    $evidence['system_cover_clipboard']=$proof
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        Write-Host 'M1_SYSTEM_COVER_SKIP not a hosted runner'
        return
    }
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PianinoCoverClipboardProbe {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    private static extern IntPtr CreateWindowEx(uint ex,string cls,string title,uint style,int x,int y,int w,int h,IntPtr parent,IntPtr menu,IntPtr module,IntPtr param);
    [DllImport("user32.dll")] private static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern bool OpenClipboard(IntPtr window);
    [DllImport("user32.dll")] private static extern bool CloseClipboard();
    [DllImport("user32.dll")] private static extern bool EmptyClipboard();
    [DllImport("user32.dll")] private static extern IntPtr SetClipboardData(uint format,IntPtr data);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("kernel32.dll")] private static extern IntPtr GlobalAlloc(uint flags,UIntPtr size);
    [DllImport("kernel32.dll")] private static extern IntPtr GlobalLock(IntPtr mem);
    [DllImport("kernel32.dll")] private static extern bool GlobalUnlock(IntPtr mem);
    [DllImport("kernel32.dll")] private static extern IntPtr GlobalFree(IntPtr mem);
    public static uint Set(uint format, byte[] bytes) {
        IntPtr window=CreateWindowEx(0,"STATIC","Pianino isolated fixture",0,0,0,0,0,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
        if(window==IntPtr.Zero) throw new InvalidOperationException("No clipboard owner");
        IntPtr mem=IntPtr.Zero;
        try {
            mem=GlobalAlloc(0x42,(UIntPtr)bytes.Length);
            if(mem==IntPtr.Zero) throw new InvalidOperationException("Allocation failed");
            IntPtr ptr=GlobalLock(mem);
            if(ptr==IntPtr.Zero) throw new InvalidOperationException("Lock failed");
            Marshal.Copy(bytes,0,ptr,bytes.Length);
            GlobalUnlock(mem);
            if(!OpenClipboard(window)) throw new InvalidOperationException("Clipboard busy");
            try {
                if(!EmptyClipboard() || SetClipboardData(format,mem)==IntPtr.Zero) throw new InvalidOperationException("Clipboard write failed");
                mem=IntPtr.Zero;
            } finally { CloseClipboard(); }
        } finally {
            if(mem!=IntPtr.Zero) GlobalFree(mem);
            DestroyWindow(window);
        }
        return GetClipboardSequenceNumber();
    }
}
'@
    $root=[IO.Directory]::CreateDirectory((Join-Path $profileRoot 'System Cover Clipboard')).FullName
    $library=[IO.Directory]::CreateDirectory((Join-Path $root 'Index')).FullName
    $song=Join-Path $root 'Etude.mid'
    $picture=Join-Path $root 'Mint.bmp'
    [IO.File]::Copy((Join-Path $fixtureDir 't10-chords.mid'),$song)
    New-PianinoCoverFixture $picture $true
    $bmp=[IO.File]::ReadAllBytes($picture)
    $dib=[byte[]]$bmp[14..($bmp.Length-1)]
    $proof['dib_sha256']=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($dib))
    $before=$evidence.notation.checks.Count
    $runs=$evidence.closed_runs.Count
    $keyProfile='F2,F3,F4'
    $launch=[Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.UseShellExecute=$false
    $launch.WorkingDirectory=$info.WorkingDirectory
    $launch.Environment['LOCALAPPDATA']=$root
    $launch.Environment['PIANINO_LIBRARY_DIR']=$library
    $launch.Environment['PIANINO_LIBRARY_INPUT']=$song
    $launch.Environment['PIANINO_COVER_SYSTEM_CLIPBOARD']='1'
    foreach ($arg in @('--ci',$Bank,$Midi)) { $launch.ArgumentList.Add($arg) }
    $sentinel=$null
    $child=[Diagnostics.Process]::Start($launch)
    try {
        $window=Get-PianinoWindow
        Wait-PianinoState Ready 'System cover start'
        Set-PianinoClientSize 880 520
        $window.SimulateFocus($true)
        $window.ClickSync(512,175)
        Wait-PianinoText 'System cover library' 190 1
        $window.ClickSync(84,94)
        Wait-PianinoText 'System cover imported' 191 1
        Wait-PianinoText 'System cover idle' 298 0
        $index=Join-Path $library 'music.pnlib'
        $hash=(Get-FileHash -LiteralPath $index).Hash
        $window.ClickSync(95,169)
        Wait-PianinoText 'System cover editor' 295 1
        $sentinel=[Text.Encoding]::Unicode.GetBytes("Pianino fixture"+[char]0)
        $seq=[PianinoCoverClipboardProbe]::Set(13,$sentinel)
        $window.ClickSync(645,190)
        Wait-PianinoText 'System cover text rejected' 197 1
        Wait-PianinoText 'System cover rejected idle' 298 0
        Wait-PianinoText 'System cover no preview' 302 0
        if ([PianinoCoverClipboardProbe]::GetClipboardSequenceNumber() -ne $seq) { throw 'Cover reader changed text clipboard' }
        $seq=[PianinoCoverClipboardProbe]::Set(8,$dib)
        $window.ClickSync(645,190)
        Wait-PianinoText 'System cover preview' 302 1
        Wait-PianinoText 'System cover valid' 197 0
        Wait-PianinoText 'System cover ready' 298 0
        Wait-PianinoText 'System cover manual draft' 301 1
        if (Test-Path -LiteralPath (Join-Path $library 'pn-covers')) { throw 'Clipboard preview committed a cover' }
        Save-PianinoFrame system-cover-preview Ready 880 520
        $window.Tap(27)
        Wait-PianinoText 'System cover cancelled' 295 0
        Wait-PianinoText 'System cover unchanged choice' 296 0
        $window.ClickSync(95,169)
        $window.ClickSync(645,190)
        Wait-PianinoText 'System cover second preview' 302 1
        Wait-PianinoText 'System cover second ready' 298 0
        $window.ClickSync(760,472)
        Wait-PianinoText 'System cover committed' 296 1
        Wait-PianinoText 'System cover visible' 297 1
        Wait-PianinoText 'System cover saved idle' 298 0
        if ([PianinoCoverClipboardProbe]::GetClipboardSequenceNumber() -ne $seq) { throw 'Cover reader changed image clipboard' }
        if ((Get-FileHash -LiteralPath $index).Hash -ne $hash) { throw 'Clipboard cover changed the music index' }
        Save-PianinoFrame system-cover-saved Ready 880 520
        $proof['system_clipboard']=$true
        $proof['sequence_unchanged']=$true
        $window.ClickSync(90,472)
        Wait-PianinoText 'System cover back' 190 0
        Close-PianinoRun Ready
    } finally {
        if (!$child.HasExited) { $child.Kill(); [void]$child.WaitForExit(5000) }
        $child.Dispose()
        # Replace only our synthetic fixture in this disposable CI session.
        if ($null -ne $sentinel) { [void][PianinoCoverClipboardProbe]::Set(13,$sentinel) }
    }
    $proof['checks']=$evidence.notation.checks.Count-$before
    $proof['clean_exits']=$evidence.closed_runs.Count-$runs
    Write-Host "M1_SYSTEM_COVER_PASS $($proof.checks) checks, real CF_DIB and unchanged clipboard sequence"
}
