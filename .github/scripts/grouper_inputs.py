"""Compare independent NoteNet summands without shipping weights, PCM or raw taps."""
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

from grouper_choice import probe, ROOT, require, frozen, SOURCE, PINS
from grouper_projection_review import OS, PIN

# No subtraction of accumulated tokens: each branch is evaluated from +0.
# Neutral metadata is an auxiliary control, never sent to the output heads.
HELPERS = r"""
fn mark(tag: &str, index: usize, data: impl Iterator<Item=u8>) {
    use std::io::Write;
    let bytes: Vec<_> = data.collect();
    let hash = pianino_midi::project_file::sha256(&bytes);
    let id: String = hash.iter().map(|v| format!("{v:02x}")).collect();
    let mut f = std::fs::OpenOptions::new().create(true).append(true)
        .open("inputs.tsv").unwrap();
    writeln!(f,"{tag} {index} {} {id}",bytes.len()).unwrap();
}
fn vector(tag: &str, i: usize, data: &[f32]) {
    assert!(!data.is_empty() && data.iter().all(|v| v.is_finite()));
    mark(tag,i,data.iter().flat_map(|v| v.to_le_bytes()));
}
"""
HEAD = r"""
        if n == 260 {
            vector("pcm",0,&window.audio);
            for j in 0..12 {
                mark("column",j,window.notes.iter().flat_map(|row| row[j].to_le_bytes()));
            }
            for (i,row) in window.taps.iter().enumerate() {
                mark("raw",i,row.iter().flatten().flat_map(|v| v.to_le_bytes()));
                vector("geometry",i,&window.notes[i][..4]);
                vector("metadata",i,&window.notes[i][4..]);
            }
        }
"""
BRANCHES = r"""
        if n == 260 {
            vector("hcqt",0,features.extended_power());
            vector("pcen",0,features.log_power());
            for (i,v) in tokens.chunks_exact(d).enumerate() { vector("note",i,v); }
            let mut fixed = window.notes.clone();
            for note in &mut fixed { note[4..].fill(0.5); }
            for (notes,tag) in [(&window.notes,"lane"),(&fixed,"lane_fixed")] {
                let mut lane = vec![0.; n*d];
                self.lane.add(&features,notes,&mut lane,stop)?;
                for (i,v) in lane.chunks_exact(d).enumerate() { vector(tag,i,v); }
            }
        }
"""
READERS = r"""
                if n == 260 {
                    vector("demix",i,demix);
                    vector("profile",i,profile);
                    let mut dst = vec![0.; d];
                    let mut aux = Vec::new();
                    self.demix.add(demix,&mut dst,&mut aux,stop)?;
                    vector("demix_projection",i,&dst);
                    dst.fill(0.);
                    self.profile.add(profile,&mut dst,&mut aux,stop)?;
                    vector("profile_projection",i,&dst);
                }
"""
NORM = r"""
        if n == 260 {
            mark("mean",0,means.iter().flatten().flat_map(|v| v.to_le_bytes()));
            mark("scale",0,vars.iter().flatten().flat_map(|v| v.to_le_bytes()));
        }
        let mut ordinal = 0usize;
"""
TAP = r"""
            if n == 260 {
                vector("normalized",ordinal,&flat);
                let mut aux = vec![0.; token.len()];
                self.tap.add(&flat,&mut aux,&mut Vec::new(),stop)?;
                vector("tap_projection",ordinal,&aux);
                ordinal += 1;
            }
"""
TAIL = r"""
        if n == 260 {
            for (i,v) in tokens.chunks_exact(d).enumerate() { vector("combined",i,v); }
        }
"""


def instrument(folder):
    probe.instrument(folder)
    module = Path("crates/recognition/src/dettato/grouper_model.rs")
    path = folder / module
    require(not path.samefile(ROOT / module), "Disposable tree required")
    text = path.read_text(encoding="utf-8")
    for marker, addition in [
        ("        let mut tokens = vec![0.; n * d];", HEAD),
        ("        grouper_audio::readers(", BRANCHES),
        ("                let token = &mut tokens[i * d..(i + 1) * d];", READERS),
        ("        let mut input = [0.; CHANNELS];", NORM),
        ("            self.tap.add(&flat, token,", TAP),
        ("        let mut normal = vec![0.; d];", TAIL),
    ]:
        require(text.count(marker) == 1, "Unexpected boundary: " + marker)
        text = text.replace(marker, addition + marker)
    path.write_bytes((text + HELPERS).encode())


ROWS = ("raw geometry metadata note lane lane_fixed demix profile demix_projection "
        "profile_projection normalized tap_projection combined").split()
COUNTS = {**dict.fromkeys(ROWS, 260), **dict.fromkeys("pcm hcqt pcen mean scale".split(), 1),
          "column": 12}


def validate(result, side, commit):
    require(result["commit"] == commit and result["platform"] == side and
            result["case"] == PIN["case"] and result["midi"] == PINS["midi_sha256"][side] and
            result["full_T18_accepted"] is result["release_accepted"] is False, "Identity changed")
    table = result["rows"]
    require(table.keys() == COUNTS.keys(), "Missing branch")
    for tag, count in COUNTS.items():
        require(len(table[tag]) == count and all(type(n) is int and n > 0 and
                len(h) == 64 and len(bytes.fromhex(h)) == 32 for n,h in table[tag]), tag)
    return table


def measure(host, work, prior, output):
    cwd = Path.cwd()
    with tempfile.TemporaryDirectory(dir=work.parent) as folder:
        try:
            os.chdir(folder)
            report = probe.measure(host, work, prior, SOURCE)
            side = report["platform"]
            require(report["trace"] == frozen(side)["trace"], "Original cluster history changed")
            raw = Path("inputs.tsv").read_bytes()
        finally:
            os.chdir(cwd)
    require(0 < len(raw) <= 1 << 20, "Oversized report")
    table = {tag: [] for tag in COUNTS}
    for line in raw.decode("ascii").splitlines():
        tag, index, size, digest = line.split()
        require(int(index) == len(table[tag]), "Out of order or duplicate")
        table[tag].append([int(size),digest])
    result = dict(commit=os.environ["GITHUB_SHA"], platform=side, case=report["case"],
                  host=report["host_sha256"], midi=report["midi_sha256"], rows=table,
                  full_T18_accepted=False, release_accepted=False)
    validate(result, side, os.environ["GITHUB_SHA"])
    with output.open("x", encoding="utf-8") as stream:
        json.dump(result, stream, separators=(",", ":"))
    print("INPUT_PASS", side, report["midi_sha256"], len(report["trace"]))


def compare(*paths):
    report = {"commit": os.environ["GITHUB_SHA"], "case": PIN["case"],
              "full_T18_accepted": False, "release_accepted": False,
              "numerical_root_proven": False, "evidence": {}, "differences": {}}
    data = []
    for side, path in zip(OS, paths, strict=True):
        raw = path.read_bytes()
        result = json.loads(raw)
        data.append(validate(result, side, report["commit"]))
        report["evidence"][side] = [hashlib.sha256(raw).hexdigest(), result["host"], result["midi"]]
    for tag, count in COUNTS.items():
        pairs = list(zip(data[0][tag], data[1][tag], strict=True))
        require(all(a[0] == b[0] for a,b in pairs), "Shape mismatch")
        diff = [i for i,(a,b) in enumerate(pairs) if a != b]
        report["differences"][tag] = dict(total=count, changed=len(diff), first=diff[:12],
                                           focus=[i for i in (41,54,122) if i in diff])
    require(report["differences"]["pcm"]["changed"] == 0, "PCM differs")
    print("INPUT_COMPARISON", json.dumps(report, separators=(",", ":")))
    Path("input-report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    {"instrument": instrument, "measure": measure, "compare": compare}[mode](
        *(Path(s).resolve() for s in args))
