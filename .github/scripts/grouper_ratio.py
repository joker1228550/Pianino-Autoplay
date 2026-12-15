"""Change only the final cents-to-ratio power in the complete LaneNet replay."""
import json
import os
from pathlib import Path
import sys

import grouper_lane_math as lane
from grouper_common import ROOT, require, read, OS, FIXED, NEW, layers


def instrument(folder):
    lane.instrument(folder)
    module = Path("crates/recognition/src/dettato")
    for file, target, replacement, n in [
        ("tuning_math.rs", "#[cfg(test)]\n", "", 2),
        ("tuning.rs", "ratio: M::pow2(shift / 1200.),",
         "ratio: super::tuning_math::Portable::pow2(shift / 1200.),", 1),
    ]:
        src = folder/module/file
        require(not src.samefile(ROOT/module/file), "Scratch sources only")
        data = src.read_text("utf-8")
        require(data.count(target)==n, "Changed estimator")
        src.write_bytes(data.replace(target,replacement).encode())


def compare(left, right, control):
    a,b = [read(p) for p in (left,right)]
    previous = read(ROOT/"progress/Studio-3187-20261216-lane-math.json")
    reference = read(ROOT/"progress/Studio-3187-20261216-lane-input.json")
    fields = ("midi","quality","tick","trace","routes","steps","gather")
    unchanged = {}
    for side,r in zip(OS,[a,b],strict=True):
        require(r["commit"]==os.environ["GITHUB_SHA"] and r["host"]==side
                and r["source"]==FIXED[NEW[0]][0] and r["transcriber_portable"] is True
                and r["full_T18_accepted"] is r["release_accepted"] is r["forced_neighbour"] is False,
                "Wrong host or intervention")
        require(layers.validate(r["windows"])==lane.replay.ORDER, "Wrong stages")
        archive = read(control/side/"lane-input.json")
        require(archive["side"]==side and archive["commit"]==reference["commit"],"Wrong control")
        wide = [w for seg in archive["segments"] for w in seg["wide"]["windows"]]
        for row,w in zip(r["windows"],wide,strict=True):
            require(list(w)==["pcm","power","log"] and all(row["stages"][k]==w[k] for k in w),
                    "Final power alone did not reproduce wide inputs")
        unchanged[side] = {k:r[k]==previous[side][k] for k in fields}
    unequal = {}
    for k in lane.replay.ORDER:
        unequal[k] = []
        for i,(x,y) in enumerate(zip(a["windows"],b["windows"],strict=True)):
            u,v = x["stages"][k],y["stages"][k]
            require(u[0]==v[0]>0 and len(bytes.fromhex(u[1]))==len(bytes.fromhex(v[1]))==32,
                    "Activation size changed")
            if u!=v:
                unequal[k].append(i)
    equal = {k:a[k]==b[k] for k in fields}
    branches = {k:x==b["branches"][k] for k,x in a["branches"].items()}
    print("RATIO_RESULT",json.dumps(dict(commit=a["commit"],different=unequal,
          equal=equal,branches=branches,unchanged=unchanged,full_T18_accepted=False,
          release_accepted=False,thresholds_changed=False,production_engine_changed=False),
          separators=(",",":")),flush=True)
    require(all(not v for k,v in unequal.items() if k!="power") and equal["gather"],
            "Different model inputs, activations or maps")
    require(a["historical_exact"] and b["historical_exact"] and equal["midi"] and equal["quality"],
            "Did not reproduce historical MIDI or shared quality")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"instrument":instrument,"measure":lane.measure,"compare":compare}[mode](
        *(Path(a).resolve() for a in args))
