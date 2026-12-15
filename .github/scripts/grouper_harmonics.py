"""One intervention in a disposable host: six estimator weights before inference."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from grouper_inputs import instrument as observe, ROOT, probe, frozen, SOURCE, PINS, OS, COUNTS
from grouper_pcm import LOCK, validate, SOURCE as INPUTS
from dettato_tick_risk_original import (
    NEW, FIXED, TRUTH, PRIOR_CORPUS, decode_tick, digest, environment,
    read, require, source_corpus, verify_models,
)

# Nearest binary32 power vs rounded intermediate multiplies. Replace only
# the native power expression, without introducing OS or song branches in Rust.
WEIGHTS = {
    "windows": [0x3f800000,0x3f59999a,0x3f38f5c3,0x3f1d374d,0x3f05a235,0x3ee32d5a],
    "linux":   [0x3f800000,0x3f59999a,0x3f38f5c3,0x3f1d374c,0x3f05a234,0x3ee32d59],
}
HOST = "windows" if os.name == "nt" else "linux"
TARGET = OS[1-OS.index(HOST)]


def instrument(folder):
    observe(folder)
    module = Path("crates/recognition/src/dettato/tuning_math.rs")
    path = folder / module
    require(not path.samefile(ROOT / module), "Scratch host only")
    text = path.read_text(encoding="utf-8")
    marker = "0.85f32.powi(exponent)"
    require(text.count(marker) == 1, "Estimator changed")
    expression = "f32::from_bits(" + str(WEIGHTS[TARGET]) + "[exponent as usize])"
    path.write_bytes(text.replace(marker, expression).encode())


def measure(host, work, prior, evidence, output):
    for name in ("tick-risk.json","routes.json"):
        require(digest(prior/name) == probe.CONTROL["sha256"][TARGET+"/"+name], "Prior mismatch")
    require(digest(evidence) == LOCK[TARGET], "Wrong projection artifact")
    observed = validate(read(evidence), TARGET, INPUTS)
    name = NEW[0]
    tick = read(prior/"tick-risk.json")
    routes = read(prior/"routes.json")["cases"][name]
    old, = [r for r in tick["results"] if r["case"] == name]
    require(tick["commit"] == probe.CONTROL["source"] and tick["platform"] == TARGET and
            digest(work/"evidence/corpus.json") == PRIOR_CORPUS, "Changed source or platform")
    case, = [c for c in source_corpus(work) if c["id"] == name]
    wav = work/"corpus"/case["file"]
    sha, rate, frames, _ = FIXED[name]
    require(digest(wav) == sha == case["source_sha256"] and case["rate"] == rate and
            case["seconds"] == frames/rate and len(case["truth"]) == TRUTH[name], "Wrong 2382")
    models = work/"models"
    before = verify_models(models)
    with tempfile.TemporaryDirectory(dir=work.parent) as cwd:
        proc = subprocess.run([host,"--historical-log-route",models,wav], cwd=cwd,
                              capture_output=True,timeout=1200,env=environment())
        require(proc.returncode == 0 and len(proc.stdout) <= 34 << 20 and
                len(proc.stderr) <= 8 << 20, "Incomplete study")
        raw = (Path(cwd)/"inputs.tsv").read_bytes()
    require(digest(wav) == sha and verify_models(models) == before and
            0 < len(raw) <= 1 << 20, "Model, source or output size changed")
    table = {tag: [] for tag in COUNTS}
    for line in raw.decode("ascii").splitlines():
        tag, index, size, h = line.split()
        require(int(index) == len(table[tag]), "Bad observation order")
        table[tag].append([int(size),h])
    diff = {tag:sum(a != b for a,b in zip(table[tag],observed[tag],strict=True)) for tag in COUNTS}
    payload = json.loads(proc.stdout)
    actual_routes = payload.pop("routing")
    row, study, _ = decode_tick(json.dumps(payload,allow_nan=False), case)
    expected = old["result"].copy()
    del expected["process"]
    trace = probe.parse(proc.stderr.decode(),SOURCE)
    match = frozen(TARGET)["trace"]
    actual = row["midi_sha256"]
    facts = dict(commit=os.environ["GITHUB_SHA"], source=sha, host=HOST, opposite=TARGET,
                 executable=digest(host), bits=WEIGHTS[TARGET], differences=diff,
                 own=PINS["midi_sha256"][HOST], observed=actual, target=PINS["midi_sha256"][TARGET],
                 trace_equal=trace==match, steps=len(trace), routes_equal=actual_routes==routes,
                 scores_equal=row["quality"]==expected["quality"], all_fields_equal=row==expected,
                 tick_study_equal=study==old["tick_risk"], forced_neighbour=False,
                 full_T18_accepted=False, release_accepted=False)
    print("HARMONIC_RESULT",json.dumps(facts,separators=(",",":")),flush=True)
    output.write_text(json.dumps(facts,indent=2)+"\n",encoding="utf-8")
    require(actual != facts["own"] and actual == facts["target"] and facts["routes_equal"]
            and facts["scores_equal"] and trace == match, "Full opposite outcome not reproduced")


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    {"instrument":instrument,"measure":measure}[mode](*(Path(p).resolve() for p in args))
