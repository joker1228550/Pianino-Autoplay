"""Same estimator powers and all-portable Grouper front, scratch hosts only."""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

import grouper_layers as layers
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


# Fingerprint full alternate-stride inputs before the first gather/quantize.
# Hash one frame at a time. Only segment digests leave the scratch directory.
GATHER = r"""
    {
        use std::io::Write;
        let hash = pianino_midi::project_file::sha256;
        let mut file = std::fs::OpenOptions::new().create(true).append(true)
            .open("segments.tsv").unwrap();
        let mut buffer = Vec::new();
        let mut digest = Vec::new();
        for frame in maps {
            buffer.clear();
            for value in frame.as_flattened() {
                buffer.extend(value.to_le_bytes());
            }
            digest.extend(hash(&buffer));
        }
        let hex = |bytes: &[u8]| -> String {
            hash(bytes).iter().map(|n| format!("{n:02x}")).collect()
        };
        write!(file, "{} {}", frames, hex(&digest)).unwrap();
        for tap in [hidden, stem] {
            digest.clear();
            for i in 0..frames {
                check(stop)?;
                buffer.clear();
                for lane in 0..88 {
                    for v in tap.row_bits(i,lane).ok_or(INVALID)?.iter() {
                        buffer.extend(v.to_le_bytes());
                    }
                }
                digest.extend(hash(&buffer));
            }
            write!(file, " {}",hex(&digest)).unwrap();
        }
        writeln!(file).unwrap();
    }
"""


def instrument_transcriber(folder):
    instrument(folder)
    layers.inject(folder)
    for name, marker, change in [
        ("pitched.rs", "self.network.select_historical_log_research();",
         "self.network.select_portable_research();"),
        ("grouper.rs", "    for n in sorted {", GATHER + "    for n in sorted {"),
    ]:
        module = Path("crates/recognition/src/dettato")/name
        path = folder/module
        require(not path.samefile(ROOT/module), "Disposable source only")
        data = path.read_text(encoding="utf-8")
        require(data.count(marker)==1, "Transcriber probe boundary changed")
        path.write_bytes(data.replace(marker,change).encode())


def segments(path):
    lines = path.read_text(encoding="ascii").splitlines()
    require(1 <= len(lines) <= 8, "Unexpected segment count")
    output = []
    for line in lines:
        count, maps, hidden, stem = line.split()
        require(1 <= int(count) <= 1250 and all(len(bytes.fromhex(h)) == 32
                for h in (maps,hidden,stem)), "Invalid segment")
        output.append(dict(frames=int(count), maps=maps, hidden=hidden, stem=stem))
    return output


def measure(host, work, prior, output, *, portable=False):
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
        if portable:
            probes = segments(Path(tmp)/"segments.tsv")
            windows = layers.read_windows(Path(tmp)/"layers.tsv")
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
    if portable:
        facts["transcriber_portable"] = True
        facts["gather"] = probes
    print("COMMON_RESULT",json.dumps(facts,separators=(",",":")),flush=True)
    if portable:
        facts["windows"] = windows
    output.write_text(json.dumps(facts,indent=2),encoding="utf-8")


def compare(*paths, portable=False):
    a,b = [read(p) for p in paths]
    for side,record in zip(OS,[a,b],strict=True):
        require(record["host"] == side and record["commit"] == os.environ["GITHUB_SHA"]
                and record["source"]==FIXED[NEW[0]][0] and record["forced_neighbour"] is
                record["full_T18_accepted"] is record["release_accepted"] is False,"Wrong run")
    fields = {k:a[k]==b[k] for k in ("midi","quality","routes","trace","tick","steps")}
    branches = {k:a["branches"][k]==b["branches"][k] for k in COUNTS}
    if portable:
        require(all(x["transcriber_portable"] is True for x in (a,b)), "Wrong variant")
        layers.compare(a,b)
        reference = read(ROOT/"progress/Studio-3187-20261216-common.json")
        changed = {x["host"]:[k for k in ("midi","quality","trace","routes","tick")
                              if x[k]!=reference[x["host"]][k]] for x in (a,b)}
        same = [{k:x[k]==y[k] for k in ("frames","maps","hidden","stem")}
                for x,y in zip(a["gather"],b["gather"],strict=True)]
        print("GATHER_COMPARISON",json.dumps(dict(changed=changed,equal=same),separators=(",",":")))
        require(all(row["frames"] for row in same), "Segment lengths changed")
    print("COMMON_COMPARISON",json.dumps(dict(equal=fields,branches=branches,
          historical=a["historical_exact"] and b["historical_exact"]),separators=(",",":")))
    require(all(branches[k] for k in ("pcm","hcqt","pcen")), "Input controls not matched")
    require(fields["midi"] and fields["quality"] and a["historical_exact"] and b["historical_exact"],
            "Historical MIDI not reproduced on both hosts")


if __name__ == "__main__":
    mode,*args = sys.argv[1:]
    from functools import partial
    {"instrument":instrument,"measure":measure,"compare":compare,
     "instrument-transcriber":instrument_transcriber,
     "measure-transcriber":partial(measure,portable=True),
     "compare-transcriber":partial(compare,portable=True)}[mode](
        *(Path(a).resolve() for a in args))
