"""Replay the first original window only. No production math or model files change."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import grouper_common as baseline
from grouper_common import ROOT, require, read, digest, FIXED, NEW, OS

PIN = "d2b6324c7c746ffcac76af3ccf330e7c5969bb82"
MODES = ("native", "exp", "exp_rope")
ORDER = ["pcm","power","log","stem","down"] + [f"layer_{i}_block" for i in range(5)]
ORDER += ["layer_5_attention","layer_6_attention"]


def instrument(folder):
    baseline.instrument_transcriber(folder)
    module = Path("crates/recognition/src/dettato")
    for file, edits in {
        "network.rs": [
            ('layer_digest(&format!("layer_{i}_{}",layer.kind()),x.values());',
             'layer_digest(&format!("layer_{i}_{}",layer.kind()),x.values());\n'
             '        if i == 6 { std::process::exit(73); }'),
        ],
        "sequence.rs": [
            ("let rope = if self.axis == Axis::Time {",
             'let wide = std::env::var("REPLAY").unwrap() != "native";\n'
             '        let rope = if self.axis == Axis::Time {'),
            ("                                    *s = (*s - max).exp();",
             "                                    let arg = *s - max;\n"
             "                                    *s = if wide { f64::from(arg).exp() as f32 }"
             " else { arg.exp() };"),
            ("angles.push((pos as f32 * freq).sin_cos());",
             """if std::env::var("REPLAY").unwrap() == "exp_rope" {
                    let f = 1.0 / (10000_f64.powf(f64::from(i as f32 / half as f32)) as f32);
                    let (s, c) = f64::from(pos as f32 * f).sin_cos();
                    angles.push((s as f32, c as f32));
                } else {
                    angles.push((pos as f32 * freq).sin_cos());
                }"""),
        ]
    }.items():
        path = folder/module/file
        require(not path.samefile(ROOT/module/file), "Scratch source required")
        src = path.read_text("utf-8")
        for marker, replacement in edits:
            require(src.count(marker) == 1, "Changed attention boundary")
            src = src.replace(marker,replacement)
        path.write_bytes(src.encode())


def control(folder, side):
    archive = read(folder/"common.json")
    receipt = read(ROOT/"progress/Studio-3187-20261216-layers.json")
    data = json.dumps(archive["windows"],separators=(",",":")).encode()
    require(archive["host"] == side and archive["commit"] == PIN == receipt["commit"] and
            hashlib.sha256(data).hexdigest() == receipt["hashes"][side], "Wrong prior run")
    return {k:archive["windows"][0]["stages"][k] for k in ORDER}


def replay(host, work, folder, output):
    require(digest(work/"evidence/corpus.json") == baseline.PRIOR_CORPUS, "Bad corpus")
    case, = [r for r in baseline.source_corpus(work) if r["id"] == NEW[0]]
    wav, models = work/"corpus"/case["file"], work/"models"
    sha = FIXED[NEW[0]][0]
    require(digest(wav) == case["source_sha256"] == sha, "Wrong input")
    weights = baseline.verify_models(models)
    side = OS[int(os.name == "nt")]
    original = control(folder, side)
    variants = {}
    for mode in MODES:
        with tempfile.TemporaryDirectory(dir=work.parent) as tmp:
            p = subprocess.run([host,"--historical-log-route",models,wav],capture_output=True,
                               timeout=300,env=dict(baseline.environment(),REPLAY=mode),cwd=tmp)
            require(p.returncode == 73, "Did not reach exit after attention: "+str(p.returncode))
            lines = (Path(tmp)/"layers.tsv").read_text("ascii").splitlines()
        require(len(lines)==len(ORDER) and lines[0].startswith("pcm_0 "), "Missing stage")
        stages = {}
        for name, line in zip(ORDER, lines, strict=True):
            tag, count, value = line.split()
            require(tag == ("pcm_0" if name=="pcm" else name) and
                    int(count) == original[name][0] and len(bytes.fromhex(value))==32,
                    "Wrong stage or dimensions")
            stages[name] = [int(count),value]
        variants[mode] = stages
        require(all(stages[k] == original[k] for k in (ORDER if mode=="native" else ORDER[:-2])),
                "Window zero did not reproduce prior inputs or native layers")
    require(digest(wav)==sha and baseline.verify_models(models)==weights, "Modified source")
    result = dict(host=side,commit=os.environ["GITHUB_SHA"],source=sha,variants=variants,
                  production_engine_changed=False,full_T18_accepted=False,release_accepted=False)
    output.write_text(json.dumps(result,indent=2),encoding="utf-8")


def compare(left, right, prior):
    pair = [read(left), read(right)]
    for side,x in zip(OS,pair,strict=True):
        ref = control(prior/side,side)
        require(x["host"]==side and x["commit"]==os.environ["GITHUB_SHA"] and
                x["source"]==FIXED[NEW[0]][0] and x["production_engine_changed"] is
                x["release_accepted"] is x["full_T18_accepted"] is False, "Unexpected evidence")
        v = x["variants"]
        require(list(v)==list(MODES) and v["native"]==ref and
                all(list(row)==ORDER and all(row[k]==ref[k] for k in ORDER[:-2])
                    for row in v.values()) and v["exp"][ORDER[-2]]==v["exp_rope"][ORDER[-2]],
                "Mismatched controls")
    a,b = [x["variants"] for x in pair]
    equal = {m:[a[m][k] == b[m][k] for k in ORDER] for m in MODES}
    require(equal["native"] == [False,False]+[True]*8+[False,False], "Baseline changed")
    result = dict(commit=pair[0]["commit"],window=0,order=ORDER,equal=equal,
                  hashes={x["host"]:{m:[x["variants"][m][k][1] for k in ORDER[-2:]]
                          for m in MODES} for x in pair},
                  full_T18_accepted=False,release_accepted=False,production_engine_changed=False)
    print("ATTENTION_RESULT",json.dumps(result,separators=(",",":")),flush=True)
    require(equal["exp"][-2] and all(equal["exp_rope"][-2:]), "Attention still diverges")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"instrument":instrument, "replay":replay, "compare":compare}[mode](
        *(Path(a).resolve() for a in args))
