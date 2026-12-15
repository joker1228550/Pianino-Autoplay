"""Hash full LaneNet activations in scratch hosts, before tap storage or averaging."""
import hashlib
import json
from pathlib import Path

from grouper_inputs import ROOT, require


PROBE = r"""
fn layer_digest(name: &str, values: &[f32]) {
    use std::io::Write;
    use pianino_midi::project_file::sha256;
    assert!(!values.is_empty());
    let mut bytes = Vec::with_capacity(65536);
    let mut chunks = Vec::new();
    for chunk in values.chunks(16384) {
        bytes.clear();
        for value in chunk {
            assert!(value.is_finite());
            bytes.extend(value.to_le_bytes());
        }
        chunks.extend(sha256(&bytes));
    }
    let sha:String = sha256(&chunks).iter().map(|x| format!("{x:02x}")).collect();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open("layers.tsv").unwrap();
    writeln!(f,"{name} {} {sha}",values.len()).unwrap();
}
"""


def inject(folder):
    module = Path("crates/recognition/src/dettato/network.rs")
    path = folder / module
    require(not path.samefile(ROOT/module), "Scratch build required")
    data = path.read_text(encoding="utf-8")
    for marker, extra in [
        ("|start, input, output| {", 'layer_digest(&format!("pcm_{start}"),input);'),
        ("self.front.compute(pcm, stop))?;", 'layer_digest("power",features.extended_power());'
         'layer_digest("log",features.log_power());'),
        ("self.stem.apply(x, stop))?;", 'layer_digest("stem",stem.values());'),
        ("self.temporal.down(&skip, stop))?;", 'layer_digest("down",x.values());'),
        ("layer.apply(x, stop)\n            })?;",
         'layer_digest(&format!("layer_{i}_{}",layer.kind()),x.values());'),
        ("self.temporal.restore(&x, skip, stop))?;", 'layer_digest("restore",x.values());'),
        ('timed(format_args!("refine_{i}"), || layer.apply(x, stop))?;',
         'layer_digest(&format!("refine_{i}"),x.values());'),
        ("self.head.probabilities(&hidden, stop))?;",
         'layer_digest("hidden",hidden.values());layer_digest("head",output.values());'),
    ]:
        require(data.count(marker) == 1, "Changed LaneNet boundary: "+marker)
        data = data.replace(marker, marker + "\n        " + extra)
    path.write_bytes((data + PROBE).encode())


def read_windows(path):
    require(0 < path.stat().st_size < 1 << 20, "Unexpected layer log size")
    windows = []
    for line in path.read_text(encoding="ascii").splitlines():
        tag, size, digest = line.split()
        if tag.startswith("pcm_"):
            windows.append(dict(start=int(tag[4:]), stages={}))
            tag = "pcm"
        stages = windows[-1]["stages"]
        require(tag not in stages and int(size)>0 and len(bytes.fromhex(digest))==32, "Bad layer")
        stages[tag] = [int(size), digest]
    validate(windows)
    return windows


def validate(windows):
    # A segment of F frames ends in ((F-1)*320, F*320] samples.
    starts = [s for f in (1019,815) for s in range(0,f*320+64000,32000)]
    require([w["start"] for w in windows]==starts, "Missing or displaced LaneNet window")
    order = list(windows[0]["stages"])
    require(order[:5]==["pcm","power","log","stem","down"] and
            order[-2:]==["hidden","head"] and "restore" in order and
            any(k.endswith("_gru") for k in order), "Incomplete LaneNet probe")
    require(all(list(w["stages"]) == order for w in windows), "Changing layer schedule")
    return order


def compare(a, b):
    frozen = json.loads((ROOT/"progress/Studio-3187-20261216-gather.json").read_text("utf-8"))
    for x in (a,b):
        control = frozen[x["host"]]
        require(all(x[k] == v for k,v in control.items() if k not in ("commit","executable")),
                "Layer probes changed previous results")
    left, right = a["windows"], b["windows"]
    order = validate(left)
    require(order == validate(right), "Mismatched layers")
    unequal = {k:[] for k in order}
    first = []
    for i,(x,y) in enumerate(zip(left,right,strict=True)):
        diff = []
        for k in order:
            u,v = x["stages"][k], y["stages"][k]
            require(u[0]==v[0] and len(bytes.fromhex(u[1]))==len(bytes.fromhex(v[1]))==32,
                    "Mismatched tensor dimensions")
            if u!=v:
                unequal[k].append(i)
                diff.append(k)
        first.append(diff[0] if diff else None)
    archive = {x["host"]:hashlib.sha256(json.dumps(x["windows"],separators=(",",":")).encode()).hexdigest()
               for x in (a,b)}
    result = dict(commit=a["commit"],windows=len(left),first=first,
                  different=unequal,hashes=archive,release_accepted=False,full_T18_accepted=False)
    print("LANE_RESULT",json.dumps(result,separators=(",",":")),flush=True)
    require(not unequal["pcm"], "Source mismatch before LaneNet")
