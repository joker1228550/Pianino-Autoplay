"""Same estimator powers and all-portable Grouper front, scratch hosts only."""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from grouper_harmonics import (observe, ROOT, probe, HOST, WEIGHTS, FIXED, NEW, TRUTH,
    PRIOR_CORPUS, digest, environment, source_corpus, verify_models, decode_tick, require,
    SOURCE, COUNTS, frozen, read)
from grouper_inputs import OS
from dettato_frontend_inference_study import quality_nonregression


def key(value):
    return hashlib.sha256(json.dumps(value,allow_nan=False,sort_keys=True,
        separators=(",",":")).encode()).hexdigest()


def instrument(folder):
    observe(folder)
    # Reference semantics: round each intermediate binary32 multiplication.
    def f(x):
        return struct.unpack("<f",struct.pack("<f",x))[0]
    x = f(.85)
    x2 = f(x*x)
    x4 = f(x2*x2)
    table = [1.,x,x2,f(x*x2),x4,f(x*x4)]
    bits = [struct.unpack("<I",struct.pack("<f",n))[0] for n in table]
    require(bits == WEIGHTS["linux"], "Unexpected powers")
    for file, marker, replacement in [
        ("tuning_math.rs","0.85f32.powi(exponent)","f32::from_bits("+str(bits)+"[exponent as usize])"),
        ("pitched.rs","        self.network.select_historical_log_research();",
         "        self.network.select_historical_log_research();\n        self.grouper.select_portable_research();")
    ]:
        module = Path("crates/recognition/src/dettato")/file
        path = folder/module
        require(not path.samefile(ROOT/module), "Disposable host only")
        text = path.read_text(encoding="utf-8")
        require(text.count(marker) == 1, "Research boundary changed")
        path.write_bytes(text.replace(marker,replacement).encode())


def measure(host, work, prior, output):
    name = NEW[0]
    sha, rate, frames, historical = FIXED[name]
    require(digest(work/"evidence/corpus.json") == PRIOR_CORPUS, "Changed truth")
    controls = {}
    for side in OS:
        path = prior/side/"tick-risk.json"
        require(digest(path)==probe.CONTROL["sha256"][side+"/tick-risk.json"],"Bad control")
        controls[side], = [r["result"] for r in read(path)["results"] if r["case"]==name]
    case, = [r for r in source_corpus(work) if r["id"]==name]
    wav, models = work/"corpus"/case["file"], work/"models"
    require(digest(wav) == sha == case["source_sha256"] and case["rate"]==rate and
            case["seconds"] == frames/rate and len(case["truth"])==TRUTH[name],"Bad source")
    weights = verify_models(models)
    with tempfile.TemporaryDirectory(dir=work.parent) as tmp:
        p = subprocess.run([host,"--historical-log-route",models,wav],capture_output=True,
                           timeout=1200,env=environment(),cwd=tmp)
        require(p.returncode == 0 and len(p.stdout) <= 34 << 20 and len(p.stderr) <= 8 << 20,
                "Incomplete host result")
        observations = (Path(tmp)/"inputs.tsv").read_bytes()
    require(digest(wav)==sha and verify_models(models)==weights and 0 < len(observations) <= 1<<20,
            "Inputs changed")
    trace = probe.parse(p.stderr.decode(),SOURCE)
    payload = json.loads(p.stdout)
    routes = payload.pop("routing")
    row, risk, _ = decode_tick(json.dumps(payload,allow_nan=False),case)
    table = {tag:[] for tag in COUNTS}
    for line in observations.decode("ascii").splitlines():
        tag, index, size, h = line.split()
        require(int(index)==len(table[tag]) and int(size)>0 and len(bytes.fromhex(h))==32,"Bad row")
        table[tag].append(h)
    require(all(len(table[k])==n for k,n in COUNTS.items()),"Missing rows")
    facts = dict(host=HOST,commit=os.environ["GITHUB_SHA"],source=sha,executable=digest(host),
        midi=row["midi_sha256"],historical_exact=row["midi_sha256"]==historical,
        quality=key(row["quality"]),routes=key(routes),trace=key(trace),tick=key(risk),
        steps=len(trace),comparison_to_previous_log_policy={
            side:quality_nonregression(controls[side]["quality"],row["quality"]) for side in OS},
        same_edges={side:[s["edge"] for s in trace]==[s["edge"] for s in frozen(side)["trace"]]
                    for side in OS},
        branches={tag:key(values) for tag,values in table.items()},forced_neighbour=False,
        full_T18_accepted=False,release_accepted=False)
    print("COMMON_RESULT",json.dumps(facts,separators=(",",":")),flush=True)
    output.write_text(json.dumps(facts,indent=2),encoding="utf-8")


def compare(*paths):
    a,b = [read(p) for p in paths]
    for side,record in zip(OS,[a,b],strict=True):
        require(record["host"] == side and record["commit"] == os.environ["GITHUB_SHA"]
                and record["source"]==FIXED[NEW[0]][0] and record["forced_neighbour"] is
                record["full_T18_accepted"] is record["release_accepted"] is False,"Wrong run")
    fields = {k:a[k]==b[k] for k in ("midi","quality","routes","trace","tick","steps")}
    branches = {k:a["branches"][k]==b["branches"][k] for k in COUNTS}
    print("COMMON_COMPARISON",json.dumps(dict(equal=fields,branches=branches,
          historical=a["historical_exact"] and b["historical_exact"]),separators=(",",":")))
    require(all(branches[k] for k in ("pcm","hcqt","pcen")), "Input controls not matched")
    require(fields["midi"] and fields["quality"] and a["historical_exact"] and b["historical_exact"],
            "Historical MIDI not reproduced on both hosts")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    {"instrument":instrument,"measure":measure,"compare":compare}[mode](
        *(Path(a).resolve() for a in args))
