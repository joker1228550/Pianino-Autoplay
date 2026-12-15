"""Matched 2x2 study of harmonic weights and log energy in one scratch host."""
import json
import os
from pathlib import Path
import sys

import grouper_ratio as ratio
from grouper_common import ROOT, read, require, OS, COUNTS

MODES = ("native","shares","energy")
TAGS = [f"{m}_{k}" for m in MODES for k in ("demix","projection")]


def instrument(folder):
    ratio.instrument(folder)
    module = Path("crates/recognition/src/dettato")
    path = folder/module/"grouper_audio.rs"
    require(not path.samefile(ROOT/module/path.name),"Scratch source only")
    src = path.read_text("utf-8")
    # Two flags passed by value. Never change the callback's input features.
    for old,new in [
        ("pub fn readers(\n","pub fn readers(\n    variant: u8,\n"),
        ("    raw(\n        &Spectra","    raw(\n        variant,\n        &Spectra"),
        ("fn raw(\n","fn raw(\n    variant: u8,\n"),
        ("    raw_mode(f, notes","    raw_mode(variant, f, notes"),
        ("fn raw_mode(\n","fn raw_mode(\n    variant: u8,\n"),
        ("x.max(0.) + (-x.abs()).exp().ln_1p()",
         """x.max(0.) + if variant & 1 == 0 { (-x.abs()).exp().ln_1p() }
                         else { f64::from(-x.abs()).exp().ln_1p() as f32 }"""),
        ("(f.power[t * f.bins + bin] * share + 1e-7).ln()",
         """{ let arg = f.power[t * f.bins + bin] * share + 1e-7;
             if variant & 2 == 0 { arg.ln() } else { f64::from(arg).ln() as f32 } }"""),
    ]:
        require(src.count(old)==1, "Unexpected demix boundary: "+old)
        src = src.replace(old,new)
    path.write_bytes(src.encode())
    model = folder/module/"grouper_model.rs"
    require(not model.samefile(ROOT/module/model.name),"Scratch model only")
    src = model.read_text("utf-8")
    start = "        grouper_audio::readers(\n"
    controls = """
        if n == 260 {
            for (variant, label) in ["native","shares","energy"].iter().enumerate() {
                grouper_audio::readers(variant as u8, &features, &window.notes, &self.prior,
                    self.cfg.sustain, stop, |i, v, _| {
                        vector(&format!("{label}_demix"),i,v);
                        let mut dst = vec![0.; d];
                        self.demix.add(v,&mut dst,&mut Vec::new(),stop)?;
                        vector(&format!("{label}_projection"),i,&dst);
                        Ok(())
                    })?;
            }
        }
"""
    require(src.count(start)==1, "Reader caller changed")
    model.write_bytes(src.replace(start, controls+start+"            3,\n").encode())


def measure(*args):
    COUNTS.update(dict.fromkeys(TAGS,260))
    ratio.lane.measure(*args)


def compare(left,right,control):
    a,b = [read(p) for p in (left,right)]
    prior = read(ROOT/"progress/Studio-3187-20261216-ratio.json")
    same = {}
    for side,row in zip(OS,(a,b),strict=True):
        ref = prior[side]
        before = read(control/side/"ratio.json")
        windows = before.pop("windows")
        require(before==ref and windows==row["windows"] and row["gather"]==ref["gather"],
                "Different upstream inference")
        require(row["host"]==side and row["commit"]==os.environ["GITHUB_SHA"] and
                row["source"]==ref["source"] and row["forced_neighbour"] is
                row["release_accepted"] is row["full_T18_accepted"] is False,"Wrong receipt")
        branch = row["branches"]
        require(set(branch)==set(ref["branches"])|set(TAGS) and
                branch["native_demix"]==ref["branches"]["demix"] and
                branch["native_projection"]==ref["branches"]["demix_projection"],
                "Original demix not reproduced")
        same[side] = {k:row[k]==ref[k] for k in ("quality","midi","routes","trace","tick","steps")}
    branches = {k:v==b["branches"][k] for k,v in a["branches"].items()}
    equal = {k:a[k]==b[k] for k in same["linux"]}
    print("DEMIX_RESULT",json.dumps(dict(commit=a["commit"],branches=branches,equal=equal,
          unchanged=same,production_engine_changed=False,thresholds_changed=False,
          full_T18_accepted=False,release_accepted=False),separators=(",",":")),flush=True)
    require(not branches["native_demix"] and all(branches[k] for k in prior["branches"]),
            "Model inputs still differ")
    require(a["historical_exact"] and b["historical_exact"] and equal["quality"] and equal["midi"],
            "Historical reproduction changed")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"instrument":instrument,"measure":measure,"compare":compare}[mode](
        *(Path(a).resolve() for a in args))
