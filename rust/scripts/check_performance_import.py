"""Exercise the built pianino-profile, independent of its JSON and SHA-256 code."""
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

MAIN = "neon-performance-results3187.json"
BACKUP = MAIN + ".bak"
ROOT = Path(__file__).resolve().parents[2]
CS = ROOT / "Release3187/Overlay/files/Tower Unite Instrument Autoplayer/Core/PerformanceHistory3187.cs"


def entry(i):
    return dict(
        Id=f"{i:032x}", Chart=f"{i:064x}", Song='Этюд "№1" 🎹',
        CompletedUtc="2024-02-29T12:34:56.7654321Z", Level=i % 5, Score=100,
        BestCombo=1, Perfect=1, Great=0, Good=0, Miss=0, Wrong=0,
        UserNotes=1, ProgramNotes=1, ExpectedAttacks=1,
    )


def encoded(recent, records):
    data = json.dumps(dict(Recent=recent, Records=records), ensure_ascii=False)
    digest = hashlib.sha256(data.encode("utf-8")).hexdigest()
    return json.dumps(dict(Version=1, Snapshot=data, Sha256=digest)).encode("ascii")


def dotnet_versions(folder):
    # Run the actual Append/Load/Validate code on .NET Framework. Omit only the
    # chart producer and gameplay factory, whose dependencies are unrelated.
    command = r"""
$ErrorActionPreference = 'Stop'
$src = [IO.File]::ReadAllText($env:PN_HISTORY_CS)
$src = $src.Substring(0, $src.IndexOf('internal sealed class PerformanceChartIdentity3187')) +
       $src.Substring($src.IndexOf('internal sealed class PerformanceHistoryEntry3187'))
$src = $src.Substring(0, $src.IndexOf('internal static PerformanceHistoryEntry3187 FromCompleted')) +
       $src.Substring($src.IndexOf('internal static void Validate(PerformanceHistoryEntry3187'))
$src += @'
namespace Tower_Unite_Instrument_Autoplayer.Core {
    public static class Fixture {
        public static void Write(string folder) {
            var store = new PerformanceHistoryStore3187(folder);
            var item = new PerformanceHistoryEntry3187 {
                Id = new string('1', 32), Chart = new string('a', 64), Song = "Этюд 🎹",
                CompletedUtc = "2024-02-29T12:34:56.7654321Z", Level = 2, Score = 100,
                BestCombo = 1, Perfect = 1, UserNotes = 1, ProgramNotes = 1, ExpectedAttacks = 1
            };
            if (!store.Append(item)) throw new Exception("First entry missing");
            item.Id = new string('2', 32);
            item.Score = 50;
            if (store.Append(item)) throw new Exception("Lower score replaced record");
            var data = store.Load();
            if (data.Recent.Length != 2 || data.Records.Length != 1 || data.Recovered)
                throw new Exception("Invalid original history");
        }
    }
}
'@
Add-Type -TypeDefinition $src -ReferencedAssemblies System.Core,System.Web.Extensions,System
[Tower_Unite_Instrument_Autoplayer.Core.Fixture]::Write($env:PN_HISTORY_OUT)
"""
    payload = base64.b64encode(command.encode("utf-16le")).decode("ascii")
    subprocess.run(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", payload],
        env=dict(os.environ, PN_HISTORY_CS=str(CS), PN_HISTORY_OUT=str(folder)),
        check=True, timeout=90,
    )
    return (folder / MAIN).read_bytes(), (folder / BACKUP).read_bytes()


def skills(binary, root):
    profile = "neon-performance3187.json"
    receipt = Path(__file__).resolve().parents[1]/"progress/Studio-3187-20261216-skills.json"
    versions = json.loads(receipt.read_bytes())["profiles"]
    origin = root/"skills"
    origin.mkdir()
    other = origin/MAIN
    other.write_bytes(b"must not be imported")
    raw = origin/profile
    def copy(target, ok):
        snapshot = {p.name:p.read_bytes() for p in origin.iterdir() if p.is_file()}
        proc = subprocess.run([binary,"--import-skill",origin,target],capture_output=True,timeout=10)
        assert proc.returncode in (0,2,3) and (proc.returncode==0)==ok, (target,proc.stdout,proc.stderr)
        assert snapshot=={p.name:p.read_bytes() for p in origin.iterdir() if p.is_file()}
    copy(root/"empty-skill",False)
    for name, data in versions.items():
        target = root/("skill-"+name)
        content = json.dumps(data).encode()
        if name=="stable":
            content = (b"\xef\xbb\xbf"+content).ljust(128*1024,b" ")
        raw.write_bytes(content)
        copy(target,True)
        copy(target,False)
        assert list(target.iterdir())==[target/profile] and (target/profile).read_bytes()==content
    copy(origin/"nested",False)
    for i, data in enumerate([b"{}", b"\xff", raw.read_bytes().ljust(131073,b" "),
            json.dumps(dict(versions["stable"],Layout="studio")).encode(),
            json.dumps(dict(versions["stable"],Correct=11)).encode(),
            json.dumps(dict(versions["stable"],VerifiedChords=["0:69,69"])).encode()]):
        raw.write_bytes(data)
        target = root/("denied-"+str(i))
        copy(target,False)
        assert not target.exists()
    assert not list(root.glob(".pianino-skill-*"))
    print("SKILL_IMPORT_PASS 7 originals, exact BOM and size boundary, 15 refusals")


def run(binary, root):
    def check(name, main=None, backup=None, expected=None):
        origin = root / name
        origin.mkdir()
        before = {}
        for file, raw in [(MAIN, main), (BACKUP, backup)]:
            if raw is not None:
                (origin / file).write_bytes(raw)
                before[file] = raw
        target = root / (name + "-new")

        def invoke(dst, ok):
            proc = subprocess.run(
                [binary, "--import-performance", origin, dst],
                capture_output=True, timeout=60,
            )
            if (proc.returncode == 0) != ok or proc.returncode not in (0, 2, 3):
                raise AssertionError((name, proc.returncode, proc.stdout, proc.stderr))
            assert {p.name: p.read_bytes() for p in origin.iterdir()} == before

        invoke(target, expected is not None)
        if expected is None:
            assert not target.exists(), name
            return
        wanted = dict(zip((MAIN, BACKUP), expected))
        assert {p.name: p.read_bytes() for p in target.iterdir()} == wanted
        invoke(target, False)
        assert {p.name: p.read_bytes() for p in target.iterdir()} == wanted
        invoke(origin / "nested", False)

    skills(binary,root)
    prev = encoded([entry(1)], [entry(1)])
    newer = dict(entry(1), Id=entry(2)["Id"], Score=50)
    now = b"\xef\xbb\xbf" + encoded([newer, entry(1)], [entry(1)])
    broken = now.replace(b'"Score\\": 50', b'"Score\\": 51')
    assert broken != now
    check("two", now, prev, (now, prev))
    check("missing", now, None, (now, now))
    check("backup-only", None, prev, (prev, prev))
    check("recovered", broken, prev, (prev, prev))
    check("damaged-backup", prev, broken, (prev, prev))
    check("neither", broken, b"{}")
    check("absent")
    check("invalid-utf8", prev + b"\xff")
    check("invalid-score", encoded([dict(entry(1), Score=401)], []))
    check("duplicate-id", encoded([entry(1), dict(entry(2), Id=entry(1)["Id"])], []))
    check("duplicate-chart", encoded([], [entry(1), newer]))
    check("title-too-long", encoded([dict(entry(1), Song="🎹" * 513)], []))
    records = [entry(i) for i in range(4097)]
    full = encoded(records[:500], records[:4096])
    check("limits", full, None, (full, full))
    check("recent-limit", encoded(records[:501], []))
    check("record-limit", encoded([], records))
    boundary = prev.ljust(8 << 20, b" ")
    check("max-size", boundary, None, (boundary, boundary))
    check("too-large", boundary + b" ")
    if os.name == "nt":
        current, old = dotnet_versions(root / "original")
        assert current != old
        check("dotnet", current, old, (current, old))
        check("dotnet-recovery", current[:-1], old, (old, old))
        print("Original .NET 3.18.7 Append/Load and recovery passed")
    else:
        origin = root / "linked"
        origin.mkdir()
        (origin / MAIN).symlink_to(root / "two" / MAIN)
        target = root / "linked-new"
        result = subprocess.run([binary, "--import-performance", origin, target], timeout=10)
        assert result.returncode in (2, 3) and not target.exists()
    print("Performance import checks passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pn-history-", dir=Path.cwd()) as work:
        run(Path(sys.argv[1]).resolve(strict=True), Path(work))
