"""Change two unpacked values solely inside the temporary distance calculation."""
import json
import os
from pathlib import Path
import struct
import sys

from grouper_choice import (ROOT, CASE, SOURCE, PIVOT, PINS, frozen, probe, read, require,
                            validate, digest, decode_tick)
from grouper_projection_review import ARCHIVE, OS, analyse

SIDE = "windows" if os.name == "nt" else "linux"


def intervention():
    replay = analyse([ARCHIVE / (side + ".json") for side in OS])
    changes, = replay["row41"]["smallest"]
    require(changes["indices"] == [3, 29] and replay["one_coordinate_flips"] == [],
            "Unexpected minimal exchange")
    values = replay["row41"]["coordinates"]
    return [(i, *(struct.unpack("<I", struct.pack("<f", values[str(i)][side][1]))[0]
                  for side in OS)) for i in changes["indices"]]


def instrument(folder):
    probe.instrument(folder)
    module = Path("crates/recognition/src/dettato/grouper_decode.rs")
    path = folder / module
    require(not path.samefile(ROOT / module), "Scratch tree required")
    data = path.read_text(encoding="utf-8")
    marker = "    let embeddings: Vec<_> = w.embeddings.iter().map(|&v| unpack(v)).collect();"
    require(data.count(marker) == 1, "Unexpected decoder source")
    patch = marker.replace("let embeddings:", "let mut embeddings:") + """
    if n == 260 {
        assert_eq!(e, 32);
        for (column, linux, windows) in SWAP_COORDINATES {
            let item = &mut embeddings[41 * e + column];
            let (native, other) = if cfg!(windows) { (windows, linux) } else { (linux, windows) };
            assert_eq!(item.to_bits(), native);
            *item = f32::from_bits(other);
            eprintln!("EXCHANGED {column} {native} {other}");
        }
    }
"""
    patch = patch.replace("SWAP_COORDINATES", repr(intervention()))
    path.write_bytes(data.replace(marker, patch).encode())


def measure(host, work, prior):
    import subprocess
    platform = SIDE
    for name in ("tick-risk.json", "routes.json"):
        require(digest(prior / name) == probe.CONTROL["sha256"][platform + "/" + name],
                "Changed platform control")
    ref = next(r for r in read(prior / "tick-risk.json")["results"] if r["case"] == CASE)
    routes = read(prior / "routes.json")["cases"][CASE]
    case = next(c for c in probe.source_corpus(work) if c["id"] == CASE)
    wav = work / "corpus" / case["file"]
    models = work / "models"
    require(digest(wav) == probe.FIXED[CASE][0] and
            digest(work / "evidence/corpus.json") == probe.PRIOR_CORPUS, "Source mismatch")
    before = probe.verify_models(models)
    proc = subprocess.run([host, "--historical-log-route", models, wav],
                          capture_output=True, timeout=1200, env=probe.environment())
    require(proc.returncode == 0 and len(proc.stdout) <= 34 << 20 and len(proc.stderr) <= 8 << 20,
            "Research host failed")
    require(probe.verify_models(models) == before and digest(wav) == probe.FIXED[CASE][0],
            "Input modified")
    payload = json.loads(proc.stdout)
    changed = payload.pop("routing")
    row, study, _ = decode_tick(json.dumps(payload, allow_nan=False), case)
    expected = ref["result"]
    require(row["trace"] == expected["trace"] and changed[0] == routes[0]
            and len(changed) == len(routes) == 2, "Earlier phases changed")
    for w, old in zip(changed[1]["windows"], routes[1]["windows"], strict=True):
        require(all(w[k] == old[k] for k in ("embedding","prob","start","end")), "Model drift")
    validate(changed[1], 260)
    lines = proc.stderr.decode()
    actual = [tuple(map(int, line.split()[1:])) for line in lines.splitlines()
              if line.startswith("EXCHANGED ")]
    wanted = [(i, a, b) if SIDE == "linux" else (i, b, a) for i, a, b in intervention()]
    require(actual == wanted, "Exchange not applied exactly once")
    stream = probe.parse(lines, SOURCE)
    original = frozen(platform)["trace"]
    def decisions(rows):
        return [(r["edge"], r["action"], r["active"], r["sizes"]) for r in rows]
    native, trial = decisions(original), decisions(stream)
    first = next((i for i,(x,y) in enumerate(zip(native,trial)) if x != y), None)
    return dict(platform=SIDE, commit=os.environ["GITHUB_SHA"], host=digest(host),
                before=routes[1], after=changed[1], gm42=study["groups"][1]["notes"],
                midi=row["midi_sha256"], original=expected["midi_sha256"],
                same_nonprogram=row["midi_fingerprints"]["without"]["program"] ==
                    expected["midi_fingerprints"]["without"]["program"],
                exchanged=actual, steps=len(stream), first=first,
                pivot=stream[PIVOT]["edge"])


def review(linux, windows):
    result = dict(commit=os.environ["GITHUB_SHA"], case=CASE, release_accepted=False,
                  full_T18_accepted=False, numerical_root_proven=False,
                  changes=intervention(), forced_neighbour=False)
    for k, data, other, peer in (("linux",linux,"windows",windows),
                                ("windows",windows,"linux",linux)):
        require(data["platform"] == k and data["commit"] == result["commit"]
                and data["original"] == PINS["midi_sha256"][k], "Control mismatch")
        before, after, target = data["before"], data["after"], peer["before"]
        result[k] = dict(first_changed=data["first"], steps=data["steps"],
                         opposite_edge=data["pivot"] == frozen(other)["trace"][PIVOT]["edge"],
                         source_window=before["gm42"], trial_window=after["gm42"],
                         gm42=data["gm42"], host=data["host"], midi=data["midi"],
                         opposite_midi=data["midi"] == peer["original"],
                         opposite_partition=after["windows"][0]["partition"] ==
                             target["windows"][0]["partition"],
                         opposite_stages=after["stages"] == target["stages"],
                         opposite_groups=after["groups"] == target["groups"],
                         same_nonprogram=data["same_nonprogram"])
    print("EXCHANGE_REPORT", json.dumps(result, allow_nan=False))


if __name__ == "__main__":
    mode, *rest = sys.argv[1:]
    args = [Path(s).resolve() for s in rest]
    if mode == "instrument":
        instrument(*args)
    elif mode == "measure":
        result = measure(*args[:3])
        with args[3].open("x", encoding="utf-8") as f:
            json.dump(result, f, allow_nan=False)
        print("EXCHANGE_MEASURED", SIDE, result["first"], result["gm42"], result["midi"])
    elif mode == "review":
        review(*(read(p) for p in args))
    else:
        raise ValueError(mode)
