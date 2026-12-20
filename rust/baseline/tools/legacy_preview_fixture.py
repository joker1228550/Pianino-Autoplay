#!/usr/bin/env python3
"""Serialize the actual pinned legacy .NET audio preference type on Windows."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess

SOURCE = "Tower Unite Instrument Autoplayer/Core/PreviewAudioPreferences.cs"
PIN = "2e76e5041006783b7eafb8b3a5cc61a410bc21b01a85886f12ae281f86a420e6"
ROOT = Path(__file__).resolve().parents[3]
FILES = ("PreviewAudioPreferences.cs", "Fixture.cs", "legacy-preview-fixture.exe",
         "compile.stdout.log", "compile.stderr.log", "run.stdout.log", "run.stderr.log",
         "preview-audio.json", "preview-default.json")
HARNESS = r'''
using System;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;
namespace Tower_Unite_Instrument_Autoplayer.Core {
    internal sealed class FixtureStorage { internal string Settings = "unused"; }
    internal static class WorkspaceStorage { internal static FixtureStorage Current = new FixtureStorage(); }
}
namespace Tower_Unite_Instrument_Autoplayer.Core.Updates {
    internal static class UpdatePackageService {
        internal static T ReadJsonFile<T>(string path) { throw new NotSupportedException(); }
        internal static void AssertNoReparseAncestors(string path) { throw new NotSupportedException(); }
        internal static void WriteJsonAtomic<T>(string path, T value) { throw new NotSupportedException(); }
    }
}
internal static class LegacyPreviewFixture {
    static int Main(string[] args) {
        var value = new Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferences {
            SchemaVersion = 1, DeviceKey = "interface:old-waveout-id",
            DeviceName = "Наушники · USB", VolumePercent = 37
        };
        Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value);
        File.WriteAllText(Path.Combine(args[0], "preview-audio.json"),
            new JavaScriptSerializer().Serialize(value), new UTF8Encoding(true));
        value.DeviceKey = null; value.DeviceName = null; value.VolumePercent = 100;
        Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value);
        File.WriteAllText(Path.Combine(args[0], "preview-default.json"),
            new JavaScriptSerializer().Serialize(value), new UTF8Encoding(true));
        int rejected = 0;
        value.SchemaVersion = 2;
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        value.SchemaVersion = 1; value.VolumePercent = 101;
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        value.VolumePercent = 37; value.DeviceKey = new string('x', 4097);
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        value.DeviceKey = ""; value.DeviceName = new string('x', 513);
        try { Tower_Unite_Instrument_Autoplayer.Core.PreviewAudioPreferencesStore.Validate(value); } catch (InvalidDataException) { rejected++; }
        Console.WriteLine("original_validator_rejections=" + rejected);
        return rejected == 4 ? 0 : 1;
    }
}
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate")
    parser.add_argument("output")
    args = parser.parse_args()
    output = Path(args.output).resolve()
    output.mkdir(parents=True, exist_ok=False)
    source = (Path(args.candidate) / SOURCE).read_bytes()
    assert sha256(source).hexdigest() == PIN
    assert f"{PIN}  {SOURCE}" in (ROOT / "rust/reference/sources.sha256").read_text(encoding="utf-8")
    (output / "PreviewAudioPreferences.cs").write_bytes(source)
    (output / "Fixture.cs").write_text(HARNESS, encoding="utf-8")
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    found = subprocess.check_output([str(vswhere), "-latest", "-products", "*", "-requires",
        "Microsoft.Component.MSBuild", "-find", "MSBuild/**/Roslyn/csc.exe"], text=True).splitlines()
    assert found and Path(found[0]).is_file(), "installed Windows C# compiler unavailable"
    exe = output / "legacy-preview-fixture.exe"
    compiled = subprocess.run([found[0], "/nologo", "/target:exe", "/codepage:65001", "/r:System.Core.dll",
        "/r:System.Web.Extensions.dll", "/out:" + str(exe), str(output / "PreviewAudioPreferences.cs"),
        str(output / "Fixture.cs")], capture_output=True, timeout=60)
    (output / "compile.stdout.log").write_bytes(compiled.stdout)
    (output / "compile.stderr.log").write_bytes(compiled.stderr)
    assert compiled.returncode == 0, compiled.stdout.decode(errors="replace")
    executed = subprocess.run([str(exe), str(output)], capture_output=True, timeout=15)
    (output / "run.stdout.log").write_bytes(executed.stdout)
    (output / "run.stderr.log").write_bytes(executed.stderr)
    assert executed.returncode == 0 and b"original_validator_rejections=4" in executed.stdout
    files = {p.name: dict(bytes=p.stat().st_size, sha256=sha256(p.read_bytes()).hexdigest())
             for p in output.iterdir() if p.is_file()}
    assert set(files) == set(FILES), "unexpected CLR fixture output inventory"
    report = dict(schema="pianino.legacy-preview.clr-fixture.v1", passed=True,
        original_source=SOURCE, original_sha256=PIN, compile_exit=compiled.returncode,
        run_exit=executed.returncode, files=files, hardware=False, source_modified=False)
    (output / "fixture.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report))


if __name__ == "__main__":
    main()
