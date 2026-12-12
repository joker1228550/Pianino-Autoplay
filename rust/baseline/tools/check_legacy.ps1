# Requires Windows PowerShell 5.1 (.NET Framework). No application or vendor
# binary is loaded. Scope: original 3.18.7 Load + ReadJsonDocument + JSON
# accessors + BuildTimedNotation. DTOs and Prepare below are test adapters.
# No claim is made about the full application, playback, or optional profiles.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Root,
    [Parameter(Mandatory=$true)][string]$Directory
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($PSVersionTable.PSEdition -ne 'Desktop') { throw 'Use Windows PowerShell 5.1' }
$expected = '23f7defd3c37c7469267ce0202721e79def05824a4ac0d5974852267b7f872d3'
$source = $null
foreach ($file in Get-ChildItem -LiteralPath $Root -File -Filter SongDocumentCodec.cs -Recurse) {
    $text = [IO.File]::ReadAllText($file.FullName).Replace("`r`n","`n")
    $hasher = [Security.Cryptography.SHA256]::Create()
    try {
        $digest = [BitConverter]::ToString($hasher.ComputeHash([Text.Encoding]::UTF8.GetBytes($text))).Replace('-','')
    } finally { $hasher.Dispose() }
    if ($digest -eq $expected) { $source = $text; break }
}
if ($null -eq $source) { throw "Missing matching 3.18.7 SongDocumentCodec.cs under $Root" }
# The hash pins these source lines. Desktop Add-Type uses the C# 5 compiler.
$lines = $source.Split([char]10)
$imports = $lines[0..7] -join "`n"
$members = @($lines[24],$lines[159],($lines[170..203] -join "`n"),
             ($lines[240..334] -join "`n"),($lines[383..440] -join "`n"),
             ($lines[496..547] -join "`n")) -join "`n"
# C# 6 nameof compiles to the literal parameter name. Only adapt the null guard.
$members = $members.Replace('nameof(notes)', '"notes"')
$adapter = @'
namespace LegacyReadProbe {
public sealed class AutoplayerLoadFailedException : Exception {
    public AutoplayerLoadFailedException(string why) : base(why) {}
}
public sealed class SongDelay { public char Character; public int Milliseconds; }
public sealed class SongNoteMapping { public char From,To; }
public sealed class TimedNoteEvent {
    public double StartMs,DurationMs; public int MidiNoteNumber,Velocity; public char Character;
}
public sealed class TimedMidiEvent {
    public double TimeMs; public int TrackIndex,Status,Data1,Data2;
}
public sealed class KeyboardExecutionProfile {
    public static object CopyValidated(object unused) { throw new NotSupportedException(); }
}
public sealed class SongDocument {
    public string Format, Notes, MidiSourceName;
    public int NormalDelayMs, FastDelayMs, SingleKeyHoldMs, ChordInternalDelayMs,
        MaxNotesPerBurst, BurstGapMs, TimingReferenceNormalMs, KeyboardSkippedNoteCount,
        KeyboardOctaveOffset, KeyboardAdaptationVersion, KeyboardOctaveFoldedNoteCount,
        KeyboardRegisterChangedNoteCount, KeyboardMergedUnisonCount, KeyboardZeroLengthNoteCount;
    public object ExecutionProfile, MusicWorkspace, MajesticSustain;
    public double DurationMs;
    public List<SongDelay> Delays = new List<SongDelay>();
    public List<SongNoteMapping> Mappings = new List<SongNoteMapping>();
    public List<TimedNoteEvent> TimedNotes = new List<TimedNoteEvent>();
    public List<TimedMidiEvent> MidiEvents = new List<TimedMidiEvent>();
    public List<string> MidiImportWarnings = new List<string>();
}
public static class SongDocumentCodec {
    private static object ReadMusicWorkspace(object o) { throw new NotSupportedException(); }
    private static object ReadMajesticSustain3179(object o) { throw new NotSupportedException(); }
    private sealed class Parsed { public SongDocument Document; }
    private static Parsed Prepare(SongDocument doc) {
        doc.TimedNotes = doc.TimedNotes.OrderBy(x => x.StartMs).ThenBy(x => x.MidiNoteNumber).ToList();
        if (BuildTimedNotation(doc.TimedNotes) != doc.Notes) throw new Exception("Canonical Notes mismatch");
        return new Parsed { Document = doc };
    }
    private static void Voice(TimedNoteEvent n, double at, double length, int pitch, int velocity, char key) {
        if (Math.Abs(n.StartMs - at) > 0.000001 || Math.Abs(n.DurationMs - length) > 0.000001 ||
            n.MidiNoteNumber != pitch || n.Velocity != velocity || n.Character != key)
            throw new Exception("Incorrect TimedNoteEvent");
    }
    public static void Check(string path, string version, bool after) {
        SongDocument d = Load(path);
        if (d.Format != version || d.NormalDelayMs != 300 || d.TimingReferenceNormalMs != 200 ||
            d.Mappings.Count != 1 || d.Mappings[0].From != '1' || d.Mappings[0].To != 'q')
            throw new Exception("Header, timing or mapping mismatch");
        var n = d.TimedNotes;
        if (after) {
            if (n.Count != 3 || d.DurationMs != 720) throw new Exception("Edited duration or count");
            Voice(n[0], 10.0 / 3, 20, 39, 94, '"');
            Voice(n[2], 700, 20, 55, 80, 'w');
        } else {
            if (n.Count != 4 || d.DurationMs != 650) throw new Exception("Source duration or count");
            Voice(n[0], 0, 10, 36, 40, '1');
            Voice(n[2], 500, 20, 55, 80, 'w');
            Voice(n[3], 600, 40, 57, 65, 'e');
        }
        Voice(n[1], 250.125, 17.5, 72, 99, 's');
        var m = d.MidiEvents;
        if (version == "3.1") {
            if (m.Count != 0) throw new Exception("Unexpected native MIDI");
        } else if (m.Count != 2 || m[0].TimeMs != 0 || m[1].TimeMs != 400.25 ||
            m[0].Status != 144 || m[1].Status != 128 || m[0].Data1 != 60 || m[1].Data1 != 60 ||
            m[0].Data2 != 20 || m[1].Data2 != 0 || m[0].TrackIndex != 7 || m[1].TrackIndex != 7)
            throw new Exception("Raw MIDI changed");
    }
'@
$code = $imports + "`n" + $adapter + "`n" + $members + "`n}}`n"
Add-Type -AssemblyName System.Web.Extensions
$serializer = [System.Web.Script.Serialization.JavaScriptSerializer].Assembly.Location
Add-Type -TypeDefinition $code -ReferencedAssemblies @('System.dll','System.Core.dll',$serializer)
Write-Output "3.18.7 SongDocumentCodec.cs SHA256=$expected (isolated reader and notation, test DTOs)"
foreach ($version in @('3.1','3.2')) {
    foreach ($part in @('before','after')) {
        $path = (Get-Item -LiteralPath (Join-Path $Directory "$part-$version.autoplay")).FullName
        $before = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        [LegacyReadProbe.SongDocumentCodec]::Check($path,$version,($part -eq 'after'))
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $before) { throw "Unexpected mutation $path" }
        Write-Output "PASS $version $part Load ReadJsonDocument BuildTimedNotation TimedNotes MidiEvents SHA256=$before"
    }
}
