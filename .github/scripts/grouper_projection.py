"""Inspect the exact FP32 -> FP16 boundary, on a disposable build only."""
import json
import os
from pathlib import Path
import sys
import tempfile

from grouper_choice import probe, ROOT, require, frozen, SOURCE, PINS

# Save selected derived rows and fingerprints only. Never export PCM, taps or weights.
HEAD = r"""
        let mut projection = String::new();
        let selected = [54usize,122,20,39,41,47,166,203,221,227,230];
        let sample = |log: &mut String, tag: &str, i: usize, data: &[f32]| {
            use std::fmt::Write;
            write!(log, "{tag} {i}").unwrap();
            for v in data { write!(log, " {}", v.to_bits()).unwrap(); }
            writeln!(log).unwrap();
        };
        let observe = |log: &mut String, tag: &str, data: &[f32]| {
            if n == 260 {
                for &i in &[41usize,54,122] {
                    sample(log, tag, i, &data[i*d..(i+1)*d]);
                }
            }
        };
        if n == 260 {
            use std::fmt::Write;
            for &i in &[41usize,54,122] {
                sample(&mut projection, "notes", i, &window.notes[i]);
                let bytes: Vec<_> = window.taps[i].iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
                let hash = pianino_midi::project_file::sha256(&bytes);
                write!(&mut projection, "taps {i}").unwrap();
                for v in hash { write!(&mut projection, " {v}").unwrap(); }
                writeln!(&mut projection).unwrap();
            }
        }
"""
END = r"""
        if n == 260 {
            use std::io::Write;
            for i in selected {
                sample(&mut projection,"embedding",i,&out[i].embedding);
                sample(&mut projection,"prob",i,&out[i].probabilities);
            }
            std::fs::OpenOptions::new().create_new(true).write(true)
                .open("projection.tsv").unwrap().write_all(projection.as_bytes()).unwrap();
        }
"""


def instrument(folder):
    probe.instrument(folder)
    module = Path("crates/recognition/src/dettato/grouper_model.rs")
    path = folder / module
    require(not path.samefile(ROOT / module), "Scratch source required")
    data = path.read_text(encoding="utf-8")

    def before(marker, addition):
        nonlocal data
        require(data.count(marker) == 1, "Unexpected projection boundary " + marker)
        data = data.replace(marker, addition + marker)

    before("        let mut tokens = vec![0.; n * d];", HEAD)
    for tag, marker in [
        ("features", "let features = self.front.compute_grouper"),
        ("readers", "self.lane.add(&features"),
        ("lane", "self.add_taps(window,"),
        ("tapped", "let mut normal = vec![0.; d];"),
        ("normal", "let positions: Vec<_> = window"),
    ]:
        before("        " + marker, f'        observe(&mut projection,"{tag}",&tokens);\n')
    before("        for block in &self.blocks {", "        let mut depth = 0;\n")
    before("        }\n        let mut out = Vec::with_capacity(window.real_count);",
           '            observe(&mut projection,&format!("layer{depth}"),&tokens);\n            depth+=1;\n')
    before("        Ok(out)\n    }\n\n    pub fn predict_song", END)
    path.write_bytes(data.encode())


def measure(host, work, prior, output):
    commit = os.environ["GITHUB_SHA"]
    cwd = Path.cwd()
    with tempfile.TemporaryDirectory(dir=work.parent) as folder:
        try:
            os.chdir(folder)
            report = probe.measure(host, work, prior, SOURCE)
            side = report["platform"]
            control = frozen(side)
            require(report["trace"] == control["trace"] and report["midi_sha256"] ==
                    PINS["midi_sha256"][side], "Reference changed")
            raw = Path("projection.tsv").read_bytes()
        finally:
            os.chdir(cwd)
    require(0 < len(raw) <= 2 << 20, "Unexpected vector payload")
    samples = {}
    for line in raw.decode("ascii").splitlines():
        tag, row, *values = line.split()
        table = samples.setdefault(tag, {})
        require(row not in table and values, "Duplicate or empty projection")
        table[row] = list(map(int, values))
    result = dict(commit=commit, platform=side, case=report["case"], host=report["host_sha256"],
                  midi=report["midi_sha256"], data=samples, full_T18_accepted=False,
                  release_accepted=False)
    with output.open("x", encoding="utf-8") as file:
        json.dump(result, file, allow_nan=False, separators=(",", ":"))
    print("PROJECTION_PASS", side, result["midi"], len(report["trace"]), list(samples))


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    {"instrument": instrument, "measure": measure}[mode](*(Path(p).resolve() for p in args))
