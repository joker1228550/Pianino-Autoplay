#!/usr/bin/env python3
"""Run exact pinned legacy HUD settings/range/placement code in an isolated CLR fixture.

The complete original files are retained. Compilation uses an unchanged
contiguous prefix of Model.cs through Layout, followed only by its namespace
closing brace, plus the complete original PianoKeyboardLayout.cs. No legacy
algorithm or keyboard mapping is rewritten, and no original application runs.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess

SOURCE = "Tower Unite Instrument Autoplayer/GUI/PianoManualOverlay31710.Model.cs"
PIN = "de6a8165c6fe9e1cb986f661bac5e3063aaec306e37a0cb83e2651066875a893"
KEYBOARD_SOURCE = "Tower Unite Instrument Autoplayer/Core/PianoKeyboardLayout.cs"
KEYBOARD_PIN = "a7f7541f6e2b103d0850a54df6e7b4252236253b96a9be7c47c6efcd2bc904c5"
SCHEMA = "pianino.legacy-hud.clr-fixture.v1"
VECTORS_SCHEMA = "pianino.legacy-hud.clr-vectors.v1"
ROOT = Path(__file__).resolve().parents[3]
SLICE_END = b"    // P/E/H are runtime intentions, never serialized. AutoShow alone is a preference.\n"
SLICE_SUFFIX = b"}\n"
INPUT = dict(Version=2, Enabled=True, AllKeys=False, CenterX=.51, Top=.23,
             Width=.62, Height=.58, Scale=1.125, Opacity=.375, LookAheadMs=5250)
SETTING_NAMES = ("default", "import", "versionless-factory", "versionless-custom",
                 "clamp-low", "clamp-high", "nonfinite", "invalid-json", "missing-file")
RANGE_NAMES = ("empty", "middle", "complete", "upper", "black", "middle-reordered")
FILES = ("Model.cs", "Model.SettingsRangeLayout.cs", "PianoKeyboardLayout.cs", "Fixture.cs",
         "legacy-hud-fixture.exe", "compile.stdout.log", "compile.stderr.log",
         "run.stdout.log", "run.stderr.log", "hud-import.json", "hud-default.json",
         "hud-versionless-factory.json", "hud-versionless-custom.json",
         "hud-clamp-low.json", "hud-clamp-high.json", "hud-invalid.json", "vectors.json")

HARNESS = r'''
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Text;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.GUI;

internal sealed class SettingVector {
    public string name, origin, file;
    public PianoManualOverlaySettings31710 value;
}
internal static class LegacyHudFixture {
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer { MaxJsonLength = 65536 };
    static void Write(string root, string name, object value) {
        File.WriteAllText(Path.Combine(root, name), Json.Serialize(value), new UTF8Encoding(true));
    }
    static SettingVector Loaded(string root, string name, string file) {
        return new SettingVector { name = name, origin = "original-Load", file = file,
            value = PianoManualOverlaySettings31710.Load(Path.Combine(root, file)) };
    }
    static int[] Bounds(Rectangle r) { return new [] { r.X, r.Y, r.Width, r.Height }; }
    static object Range(string name, int[] pitches) {
        var r = PianoManualOverlayRange31710.ForPitches(pitches);
        return new { name = name, pitches = pitches, first_white = r.FirstWhite,
            white_count = r.WhiteCount, width_factor = r.WidthFactor };
    }
    static int Main(string[] args) {
        if (args.Length != 1) return 2;
        string root = args[0];
        var input = new PianoManualOverlaySettings31710 {
            Version = 2, Enabled = true, AllKeys = false, CenterX = .51, Top = .23,
            Width = .62, Height = .58, Scale = 1.125, Opacity = .375, LookAheadMs = 5250
        };
        Write(root, "hud-import.json", input);
        Write(root, "hud-default.json", new PianoManualOverlaySettings31710());
        Write(root, "hud-versionless-factory.json", new {
            Enabled = true, AllKeys = false, CenterX = .45, Top = .085,
            Width = .45, Height = .36, Scale = 1.0, Opacity = .9, LookAheadMs = 4000.0
        });
        Write(root, "hud-versionless-custom.json", new {
            Enabled = false, AllKeys = true, CenterX = .51, Top = .23,
            Width = .62, Height = .58, Scale = 1.125, Opacity = .375, LookAheadMs = 5250.0
        });
        Write(root, "hud-clamp-low.json", new PianoManualOverlaySettings31710 {
            Enabled = false, AllKeys = false, CenterX = -1, Top = -1,
            Width = 0, Height = 0, Scale = 0, Opacity = 0, LookAheadMs = 0
        });
        Write(root, "hud-clamp-high.json", new PianoManualOverlaySettings31710 {
            Enabled = true, AllKeys = true, CenterX = 9, Top = 9,
            Width = 9, Height = 9, Scale = 9, Opacity = 9, LookAheadMs = 90000
        });
        File.WriteAllText(Path.Combine(root, "hud-invalid.json"), "{invalid", new UTF8Encoding(true));
        var settings = new List<SettingVector> {
            Loaded(root, "default", "hud-default.json"),
            Loaded(root, "import", "hud-import.json"),
            Loaded(root, "versionless-factory", "hud-versionless-factory.json"),
            Loaded(root, "versionless-custom", "hud-versionless-custom.json"),
            Loaded(root, "clamp-low", "hud-clamp-low.json"),
            Loaded(root, "clamp-high", "hud-clamp-high.json"),
            new SettingVector { name = "nonfinite", origin = "original-ValidatedCopy", file = null,
                value = new PianoManualOverlaySettings31710 {
                    CenterX = Double.NaN, Top = Double.PositiveInfinity, Width = Double.NegativeInfinity,
                    Height = Double.NaN, Scale = Double.NaN, Opacity = Double.NaN, LookAheadMs = Double.NaN
                }.ValidatedCopy() },
            Loaded(root, "invalid-json", "hud-invalid.json"),
            Loaded(root, "missing-file", "hud-missing.json")
        };
        var viewports = new [] { new Rectangle(0, 0, 880, 520), new Rectangle(0, 0, 1673, 940),
            new Rectangle(-1920, -1080, 1920, 1080) };
        var ranges = new [] { PianoManualOverlayRange31710.Reference, PianoManualOverlayRange31710.Complete };
        var bounds = new List<object>();
        foreach (var setting in settings) foreach (var viewport in viewports) foreach (var range in ranges) {
            var placed = PianoManualOverlayLayout31710.Place(viewport, setting.value, range);
            bounds.Add(new { setting = setting.name, viewport = Bounds(viewport), first_white = range.FirstWhite,
                white_count = range.WhiteCount, width_factor = range.WidthFactor, bounds = Bounds(placed),
                readable = PianoManualOverlayLayout31710.IsReadable(placed, range) });
        }
        var rangeValues = new [] {
            Range("empty", new int[0]), Range("middle", new [] { 60, 64 }),
            Range("complete", new [] { 36, 96 }), Range("upper", new [] { 84, 94 }),
            Range("black", new [] { 37, 39, 61 }), Range("middle-reordered", new [] { 64, 60, 64, 60 })
        };
        int rejected = 0;
        foreach (int pitch in new [] { 35, 97 }) {
            try { PianoManualOverlayRange31710.ForPitches(new [] { pitch }); }
            catch (InvalidOperationException) { rejected++; }
        }
        if (rejected != 2 || File.Exists(Path.Combine(root, "hud-missing.json"))) return 1;
        Write(root, "vectors.json", new {
            schema = "pianino.legacy-hud.clr-vectors.v1", settings = settings,
            bounds = bounds, ranges = rangeValues, invalid_pitch_rejections = rejected,
            original_load = true, original_placement = true, original_pitch_range = true,
            hardware = false, original_application_started = false
        });
        Console.WriteLine("original_hud_settings=" + settings.Count + ";bounds=" + bounds.Count
            + ";ranges=" + rangeValues.Length + ";invalid_pitch_rejections=" + rejected);
        return 0;
    }
}
'''


def digest(raw):
    return sha256(raw).hexdigest()


def extract(source):
    """Return only original settings/range/layout bytes and the syntax-only wrapper."""
    if digest(source) != PIN or source.count(SLICE_END) != 1:
        raise ValueError("pinned original HUD model or exact extraction boundary differs")
    end = source.index(SLICE_END)
    prefix = source[:end]
    expected = (b"internal sealed class PianoManualOverlaySettings31710",
                b"internal sealed class PianoManualOverlayRange31710",
                b"internal sealed class PianoManualOverlayKey31710",
                b"internal sealed class PianoManualOverlayLayout31710")
    if any(prefix.count(name) != 1 for name in expected) or b"PianoManualOverlayIntent31710" in prefix:
        raise ValueError("original HUD class extraction differs")
    compiled = prefix + SLICE_SUFFIX
    metadata = dict(source_file="Model.cs", offset=0, length=end, sha256=digest(prefix),
                    end_marker=SLICE_END.decode("ascii"), suffix=SLICE_SUFFIX.decode("ascii"),
                    compiled_file="Model.SettingsRangeLayout.cs", compiled_sha256=digest(compiled),
                    algorithms_modified=False, full_model_compiled=False)
    return compiled, metadata


def verify_vectors(root):
    """Validate output shape/identity without reproducing the legacy algorithms."""
    raw = (root / "vectors.json").read_bytes()
    if len(raw) > 65536:
        raise ValueError("oversized original CLR HUD vectors")
    vectors = json.loads(raw.decode("utf-8-sig"))
    if (vectors.get("schema") != VECTORS_SCHEMA
            or [v.get("name") for v in vectors.get("settings", [])] != list(SETTING_NAMES)
            or [v.get("name") for v in vectors.get("ranges", [])] != list(RANGE_NAMES)
            or len(vectors.get("bounds", [])) != 54
            or type(vectors.get("invalid_pitch_rejections")) is not int
            or vectors["invalid_pitch_rejections"] != 2
            or vectors.get("original_load") is not True
            or vectors.get("original_placement") is not True
            or vectors.get("original_pitch_range") is not True
            or vectors.get("hardware") is not False
            or vectors.get("original_application_started") is not False):
        raise ValueError("incomplete original CLR HUD vector scope")
    for name in ("hud-import.json", "hud-default.json"):
        if not (root / name).read_bytes().startswith(b"\xef\xbb\xbf"):
            raise ValueError("original CLR serializer fixture omitted its BOM")
    if json.loads((root / "hud-import.json").read_text(encoding="utf-8-sig")) != INPUT:
        raise ValueError("original CLR serialized a different import fixture")
    return vectors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    source = (args.candidate / SOURCE).read_bytes()
    keyboard = (args.candidate / KEYBOARD_SOURCE).read_bytes()
    reference = (ROOT / "rust/reference/sources.sha256").read_text(encoding="utf-8")
    if (digest(source) != PIN or digest(keyboard) != KEYBOARD_PIN
            or f"{PIN}  {SOURCE}" not in reference
            or f"{KEYBOARD_PIN}  {KEYBOARD_SOURCE}" not in reference):
        raise ValueError("actual pinned legacy HUD source identity differs")
    compiled_source, extraction = extract(source)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    (output / "Model.cs").write_bytes(source)
    (output / "PianoKeyboardLayout.cs").write_bytes(keyboard)
    (output / "Model.SettingsRangeLayout.cs").write_bytes(compiled_source)
    (output / "Fixture.cs").write_text(HARNESS, encoding="utf-8")
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    found = subprocess.check_output([str(vswhere), "-latest", "-products", "*", "-requires",
        "Microsoft.Component.MSBuild", "-find", "MSBuild/**/Roslyn/csc.exe"], text=True).splitlines()
    if not found or not Path(found[0]).is_file():
        raise RuntimeError("installed Windows C# compiler unavailable")
    exe = output / "legacy-hud-fixture.exe"
    compiled = subprocess.run([found[0], "/nologo", "/target:exe", "/codepage:65001",
        "/r:System.Core.dll", "/r:System.Drawing.dll", "/r:System.Web.Extensions.dll",
        "/out:" + str(exe), str(output / "Model.SettingsRangeLayout.cs"),
        str(output / "PianoKeyboardLayout.cs"), str(output / "Fixture.cs")],
        capture_output=True, timeout=60)
    (output / "compile.stdout.log").write_bytes(compiled.stdout)
    (output / "compile.stderr.log").write_bytes(compiled.stderr)
    if compiled.returncode != 0:
        raise RuntimeError(compiled.stdout.decode(errors="replace") + compiled.stderr.decode(errors="replace"))
    executed = subprocess.run([str(exe), str(output)], capture_output=True, timeout=15)
    (output / "run.stdout.log").write_bytes(executed.stdout)
    (output / "run.stderr.log").write_bytes(executed.stderr)
    expected = b"original_hud_settings=9;bounds=54;ranges=6;invalid_pitch_rejections=2"
    if executed.returncode != 0 or executed.stdout.strip() != expected or executed.stderr:
        raise RuntimeError("original CLR HUD fixture execution failed")
    verify_vectors(output)
    files = {p.name: dict(bytes=p.stat().st_size, sha256=digest(p.read_bytes()))
             for p in output.iterdir() if p.is_file()}
    if set(files) != set(FILES):
        raise ValueError("unexpected CLR HUD fixture inventory")
    report = dict(schema=SCHEMA, passed=True, original_source=SOURCE, original_sha256=PIN,
        keyboard_source=KEYBOARD_SOURCE, keyboard_sha256=KEYBOARD_PIN,
        extraction=extraction, compile_exit=compiled.returncode, run_exit=executed.returncode,
        files=files, settings=9, bounds=54, ranges=6, invalid_pitch_rejections=2,
        hardware=False, original_application_started=False, source_modified=False,
        compilation_mode="original-contiguous-model-prefix-and-complete-keyboard")
    (output / "fixture.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report))


if __name__ == "__main__":
    main()
