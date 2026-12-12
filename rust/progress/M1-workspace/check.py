"""M1.27 compatibility check, optionally re-create the table from the pinned Runtime."""
from pathlib import Path
import argparse
import base64
import gzip
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
import zipfile


def split_voices(work):
    """Put the upper register in track 13 and reverse the order of preset rows."""
    text = (work / 't05-streams.autoplay').read_text(encoding='utf-8-sig')
    head = text[:text.index('{')]
    doc = json.loads(text[len(head):])
    ws = doc['MusicWorkspace']
    data = bytearray(gzip.decompress(base64.b64decode(ws['SourceData'])))
    assert data[:4] == b'MSW1' and len(data) == 728
    for off in range(8, len(data), 15):
        # The fixture contains note-ons and matching releases only.
        assert data[off + 8] in (128, 144)
        if data[off + 9] >= 65:
            data[off + 11:off + 15] = (13).to_bytes(4, 'little')
    ws['SourceData'] = base64.b64encode(gzip.compress(data, mtime=0)).decode('ascii')
    ws['Tracks'].append(dict(ws['Tracks'][0], Id=13, Name='Верх'))
    ws['TrackPresets'][0]['Tracks'].insert(0, dict(Id=13, Enabled=True, OctaveOffset=0))
    (work / 'two.autoplay').write_text(head + json.dumps(doc, ensure_ascii=False), encoding='utf-8')


HERE = Path(__file__).resolve().parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--runtime", type=Path, help="3.18.7 Native Candidate Runtime ZIP")
args = parser.parse_args()
with tempfile.TemporaryDirectory() as directory:
    work = Path(directory)
    for name in ["t05-profile.autoplay", "t05-streams.autoplay"]:
        shutil.copyfile(HERE.parent.parent / "fixtures" / name, work / name)
    split_voices(work)
    if args.runtime:
        if hashlib.sha256(args.runtime.read_bytes()).hexdigest() != "c392cb6107eced5f3a380891ab8733ed8e405ff634fb73f2da428a64f2b9c87a":
            raise SystemExit("Expected the pinned 3.18.7 Native Candidate Runtime ZIP")
        with zipfile.ZipFile(args.runtime) as ref:
            for name in ["Tower Unite Instrument Autoplayer.exe", "Melanchall.DryWetMidi.dll", "WindowsInput.dll"]:
                (work / name).write_bytes(ref.read("Runtime/" + name))
        subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                        HERE / "reference.ps1", "-Work", work], check=True)
        if (work / "reference.csv").read_text() != (HERE / "reference.csv").read_text():
            raise SystemExit("Unexpected .NET track or range results")
        if (work / "two.csv").read_text() != (HERE / "two.csv").read_text():
            raise SystemExit("Unexpected .NET two-track result")
    target = work / "target"
    release = target / "release"
    probe = work / ("probe.exe" if os.name == "nt" else "probe")
    subprocess.run(["cargo", "build", "--frozen", "-p", "pianino-midi", "-p", "pianino-assist",
                    "--release", "--manifest-path", HERE.parent.parent / "Cargo.toml",
                    "--target-dir", target], check=True)
    subprocess.run(["rustc", "--edition", "2024", "-O", "-D", "warnings",
                    "--extern", f"pianino_midi={release / 'libpianino_midi.rlib'}",
                    "--extern", f"pianino_assist={release / 'libpianino_assist.rlib'}",
                    "-L", f"dependency={release / 'deps'}", HERE / "check.rs", "-o", probe], check=True)
    subprocess.run([probe, work], check=True)
