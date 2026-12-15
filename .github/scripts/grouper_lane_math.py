"""Run the validated window-zero treatment through all of 2382, including its head."""
import json
import os
from pathlib import Path
import sys

import grouper_attention as replay
import grouper_common as baseline
from grouper_common import require, read, ROOT, OS, NEW, FIXED


def instrument(folder):
    replay.instrument(folder)
    module = Path("crates/recognition/src/dettato")
    for file, edits in {
        "network.rs": [(" std::process::exit(73);", "", 1)],
        "sequence.rs": [('std::env::var("REPLAY").unwrap()', 'String::from("both")', 3)],
        "lane.rs": [
            ("Norm, gelu, param, sigmoid", "Norm, gelu, param", 1),
            ("out.activate(sigmoid, stop)?;", """out.activate(|x:f32| {
            if x >= 0. { 1. / (1. + f64::from(-x).exp() as f32) }
            else { let e = f64::from(x).exp() as f32; e / (1. + e) }
        }, stop)?;""", 1),
        ],
    }.items():
        path = folder/module/file
        require(not path.samefile(ROOT/module/file), "Scratch source required")
        src = path.read_text("utf-8")
        for marker, replacement, count in edits:
            require(src.count(marker) == count, "Changed window replay")
            src = src.replace(marker,replacement)
        path.write_bytes(src.encode())


def measure(*args):
    baseline.measure(*args, portable=True)


def compare(left, right):
    pair = [read(left),read(right)]
    ref = read(ROOT/"progress/Studio-3187-20261216-gather.json")
    prior = read(ROOT/"progress/Studio-3187-20261216-attention.json")
    same = {}
    for side,data in zip(OS,pair,strict=True):
        require(data["host"] == side and data["commit"] == os.environ["GITHUB_SHA"]
                and data["source"] == FIXED[NEW[0]][0] and
                data["forced_neighbour"] is data["full_T18_accepted"] is
                data["release_accepted"] is False and data["transcriber_portable"] is True,
                "Wrong study")
        windows = data["windows"]
        require(baseline.layers.validate(windows) == replay.ORDER and len(windows) == 24,
                "Wrong network")
        first = windows[0]["stages"]
        require([first[k][1] for k in prior["hash_order"][:-1]] ==
                prior["hashes"][side]["both"][:-1], "First hidden state changed")
        same[side] = {k:data[k] == ref[side][k] for k in
                      ("midi","quality","tick","trace","routes","steps","gather")}
    a,b = pair
    unequal = {k:[] for k in replay.ORDER}
    for i,(x,y) in enumerate(zip(a["windows"],b["windows"],strict=True)):
        for k in replay.ORDER:
            u,v = x["stages"][k],y["stages"][k]
            require(u[0]==v[0]>0 and len(bytes.fromhex(u[1]))==len(bytes.fromhex(v[1]))==32,
                    "Bad shape")
            if u[1]!=v[1]:
                unequal[k].append(i)
    old = read(ROOT/"progress/Studio-3187-20261216-layers.json")["different"]
    require(all(unequal[k] == old[k] for k in replay.ORDER[:10]), "Input differences changed")
    equal = {k:a[k] == b[k] for k in ("midi","quality","tick","trace","routes","steps")}
    segments = [{k:x[k] == y[k] for k in ("frames","maps","stem","hidden")}
                for x,y in zip(a["gather"],b["gather"],strict=True)]
    receipts = {x["host"]:{k:x[k] for k in ("midi","quality","historical_exact",
                "comparison_to_previous_log_policy","same_edges","steps")} for x in pair}
    result = dict(commit=a["commit"],different=unequal,equal=equal,segments=segments,
                  unchanged=same,results=receipts,release_accepted=False,
                  full_T18_accepted=False,production_engine_changed=False,thresholds_changed=False)
    print("LANE_MATH_RESULT",json.dumps(result,separators=(",",":")),flush=True)
    require(all(set(indices) <= set(unequal["log"]) for indices in
                (unequal[k] for k in replay.ORDER[3:])), "Equal logs still diverge")
    require(all(x["historical_exact"] for x in pair) and equal["quality"],
            "Historical MIDI or joint quality changed")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"instrument":instrument,"measure":measure,"compare":compare}[mode](
        *(Path(a).resolve() for a in args))
