"""Compare retained .NET and Rust on shared event streams, not prepared scores."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


def scenarios():
    for level in range(5):
        for speed in (50, 70, 85, 100):
            # Use the same frozen assignments on both sides. The speed changes
            # note times but never scales the calibration or hit windows.
            offset = (-125.5, -4.25, 0, 17.75, 250)[level]
            keys = [(i+1,60+i%4,round((300+300*i)*100/speed,3),0) for i in range(56)]
            keys += [(57,67,keys[0][2],0), (58,60,keys[0][2],0),
                     (59,69,keys[5][2]+50,0), (60,69,keys[5][2]+150,0),
                     (61,44,0,1)]
            for variant, mode in enumerate(["fixed"]*6 + ["incomplete","stopped","adaptive","untimed"]):
                events = [(36,0,"paused"),(36,0,"injected"),(36,0,"repeat")]
                for i,pitch,time,owner in keys:
                    if owner or i==58 or (variant == 0 and i%3) or (variant == 1 and i%11==0):
                        continue
                    error = 0
                    if variant == 1:
                        error = (0,40,40.125,85,85.125,130,130.125)[i%7]
                    if variant == 2:
                        error = -85 if i%4==0 else 40
                    if variant == 3 and i in (59,60):
                        error = 49 if i==59 else -49
                    events.append((pitch,time+offset+error,"attack"))
                if variant in (0,2,3):
                    events.append((77,keys[12][2]+offset,"attack"))
                events.sort(key=lambda e:e[1])
                yield (level,offset,mode,len(keys),len(events)), keys, events


def check_sessions(notes, store, section, compiler):
    reference = "\n".join([
        store.split("// Exact chart identity")[0],
        section(notes, "internal enum NoteOwner3187", "// Practice uses"),
        section(notes, "internal sealed class PerformanceAssignment3187",
                "internal static class PerformancePlanner3187"),
        section(notes, "internal sealed class PerformanceSnapshot3187", "// Presentation only"),
        section(notes, "internal sealed class PerformancePoints3187", "// Existing step mode"),
        section(notes, "internal sealed class RhythmPerformance3187",
                "internal static class PerformanceCalibration3187"),
        store[store.index("internal sealed class PerformanceChartIdentity3187"):],
    ])
    scripts = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        text = root / "sessions.txt"
        rows = []
        for header,notes,events in scenarios():
            rows.extend(" ".join(map(str,row)) for row in (header,*notes,*events))
        text.write_text("\n".join(rows)+"\n", encoding="ascii")
        src = root / "Original.cs"
        src.write_text(reference,encoding="utf-8-sig")
        legacy = root/"Fixed.exe"
        subprocess.run([compiler,"/nologo","/checked+","/r:System.Web.Extensions.dll",
                        "/out:"+str(legacy),src,scripts/"FixedSessions.cs"],check=True)
        # Keep the standalone driver outside the application workspace. Cargo
        # resolves the local assist -> midi dependency and selects its own rlibs.
        manifest = root/"Cargo.toml"
        lib = json.dumps(Path("rust/crates/assist").resolve().as_posix())
        manifest.write_text('[package]\nname="fixed-replay"\nversion="0.0.0"\nedition="2024"\n'
                            '[dependencies]\npianino-assist={path='+lib+'}\n', encoding="utf-8")
        (root/"src").mkdir()
        (root/"src/main.rs").write_bytes((scripts/"fixed_sessions.rs").read_bytes())
        subprocess.run(["cargo","build","--offline","--manifest-path",manifest,
                        "--target-dir",root/"target"],check=True,timeout=120)
        native = root/"target/debug/fixed-replay.exe"
        history = root/"records"
        def run(args):
            return subprocess.check_output(args,timeout=90).decode("ascii").splitlines()
        a,b = run([legacy,text,history]),run([native,text])
        if len(a)!=200 or len(b)!=200:
            raise ValueError("Missing event streams")
        for n,(x,y) in enumerate(zip(a,b,strict=True)):
            if x!=y:
                raise ValueError(f"Session {n} differs\n.NET {x}\nRust {y}")
        source = history/"neon-performance-results3187.json"
        envelope = json.loads(source.read_bytes())
        payload = envelope["Snapshot"]
        if hashlib.sha256(payload.encode()).hexdigest()!=envelope["Sha256"]:
            raise ValueError("Unsealed original history")
        data = json.loads(payload)
        eligible = [line.split() for line in a if not line.endswith("excluded")]
        if len(eligible)!=120 or len(data["Recent"])!=120 or len(data["Records"])!=20:
            raise ValueError("Wrong number of records, duplicates or excluded attempts")
        expected = {}
        for row,entry in zip(eligible,reversed(data["Recent"]),strict=True):
            if [entry["Chart"],entry["Score"],entry["BestCombo"]] != [row[0],int(row[5]),int(row[7])]:
                raise ValueError("Wrong recent session")
            if row[-1].startswith("better-"):
                expected[row[0]] = entry
        if [expected[k] for k in sorted(expected)] != data["Records"]:
            raise ValueError("Persisted winner differs")
        print("FIXED_SESSIONS_PASS 200 paired sessions, 120 ranked, 80 excluded, 20 winners",
              hashlib.sha256("\n".join(a).encode()).hexdigest())
