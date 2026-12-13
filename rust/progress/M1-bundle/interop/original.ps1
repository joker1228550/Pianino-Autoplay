#requires -Version 7.3
# Exercise just the original MIDI store. No GUI, entry point or library ZIP code.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$rust = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../..'))
$key = 'Tower Unite Instrument Autoplayer/Core/OriginalMidiArchive.cs'
$sourceHash = 'b80a82b813d398c05e80305257662d5f2cda0b14fcbd69f0a00dbfcf2fb6c67f'
$registry = [IO.File]::ReadAllLines((Join-Path $rust 'reference/sources.sha256'))
if ($registry -cnotcontains "$sourceHash  $key") { throw 'Wrong 3.18.7 source registry' }
$cs = [IO.File]::ReadAllBytes((Join-Path $rust "../Release3175/Overlay/files/$key"))
if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($cs)) -ne $sourceHash) {
    throw 'Wrong OriginalMidiArchive.cs'
}

$pins = Get-Content -Raw -LiteralPath (Join-Path $rust 'progress/M1-library/reference-checks.json') | ConvertFrom-Json
$fixtureHash = $pins.sha256.'p06-dusk.mid'
$midi = [IO.File]::ReadAllBytes((Join-Path $rust 'fixtures/p06-dusk.mid'))
if ($midi.Length -ne 514 -or [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($midi)) -ne $fixtureHash) {
    throw 'Wrong MIDI fixture'
}

# Compile the exact verified bytes with one adapter in the same assembly.
# WorkspaceStorage is required by the unselected default-profile branch.
# Accessing it must fail before any real profile path can be resolved.
$adapter = @'
namespace Tower_Unite_Instrument_Autoplayer.Core
{
    internal sealed class WorkspaceStorage
    {
        internal static WorkspaceStorage Current => throw new InvalidOperationException("Default profile requested");
        internal string Originals => throw new InvalidOperationException("Default profile requested");
    }

    public static class OriginalProbe
    {
        public static void Run(string root, byte[] midi, string hash)
        {
            string folder = Path.Combine(root, "profile", "workspace", "original-midi");
            if (OriginalMidiArchive.DirectoryPath != folder || OriginalMidiArchive.Hash(midi) != hash)
                throw new InvalidOperationException("Profile or hash mismatch");

            var token = CancellationToken.None;
            string stored = Path.Combine(folder, hash + ".mid");
            OriginalMidiArchive.Store(midi, hash, token);
            File.SetLastWriteTimeUtc(stored, new DateTime(2001, 1, 1, 0, 0, 0, DateTimeKind.Utc));
            var stamp = File.GetLastWriteTimeUtc(stored);
            OriginalMidiArchive.Store(midi, hash, token);
            if (Directory.GetFileSystemEntries(folder).Length != 1 ||
                File.GetLastWriteTimeUtc(stored) != stamp ||
                !System.Linq.Enumerable.SequenceEqual(midi, File.ReadAllBytes(stored)))
                throw new InvalidDataException("Duplicate store or changed bytes");

            string output = Path.Combine(root, "export.mid");
            OriginalMidiArchive.Export(hash, output, token);
            if (!System.Linq.Enumerable.SequenceEqual(midi, File.ReadAllBytes(output)))
                throw new InvalidDataException("Export differs from source");

            // Damage only the temporary stored copy. A second export must
            // fail without replacing the successful export or leaving debris.
            byte[] damaged = (byte[])midi.Clone();
            damaged[damaged.Length - 1] ^= 1;
            File.WriteAllBytes(stored, damaged);
            try {
                OriginalMidiArchive.Export(hash, output, token);
                throw new InvalidOperationException("Damaged original accepted");
            }
            catch (InvalidDataException) { }
            if (!System.Linq.Enumerable.SequenceEqual(midi, File.ReadAllBytes(output)) ||
                !System.Linq.Enumerable.SequenceEqual(damaged, File.ReadAllBytes(stored)) ||
                Directory.GetFiles(root, "*.tmp", SearchOption.AllDirectories).Length != 0)
                throw new InvalidDataException("Failed export left unexpected changes");
        }
    }
}
'@
Add-Type -TypeDefinition ([Text.Encoding]::UTF8.GetString($cs) + [Environment]::NewLine + $adapter)

$previousSettings = $env:PIANINO_SETTINGS_PROFILE
$previousRoot = $env:PIANINO_PROFILE_ROOT
$work = [IO.Directory]::CreateTempSubdirectory('pianino-original-')
try {
    $env:PIANINO_SETTINGS_PROFILE = Join-Path $work.FullName 'profile'
    $env:PIANINO_PROFILE_ROOT = $env:PIANINO_SETTINGS_PROFILE
    [Tower_Unite_Instrument_Autoplayer.Core.OriginalProbe]::Run($work.FullName, $midi, $fixtureHash)
}
finally {
    $env:PIANINO_SETTINGS_PROFILE = $previousSettings
    $env:PIANINO_PROFILE_ROOT = $previousRoot
    $work.Delete($true)
}
"OriginalMidiArchive.cs SHA256=$sourceHash"
"p06-dusk.mid bytes=$($midi.Length) SHA256=$fixtureHash"
"PASS Store x2, one unchanged file, exact export, damaged MIDI rejected, prior export preserved"
