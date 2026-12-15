"""Controlled intervention on a disposable copy only. Never load this in a shipping build."""
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2] / "rust"
sys.path.insert(0, str(ROOT / "baseline/tools"))
import dettato_linkage_probe as probe
from dettato_linkage_replay import replay
from dettato_recording_summary import read, require
from dettato_routes import validate
from dettato_tick_risk_original import digest, decode_tick

PINS = read(ROOT / "progress/M1-13-Dettato-2382-linkage.json")
SOURCE = PINS["receipt"]["commit"]
CASE = probe.NEW[0]
PIVOT = 453
# Use the original native choice for the trace prefix. Substitute a single
# successor only after recording that choice and checking the exact chain.
OVERRIDE = """
        if n == 260 {
            if observation == 453 {
                assert_eq!(remaining, 110);
                assert_eq!(chain.as_slice(), &[0,126,74,22,54]);
                let (native, alternate) = if cfg!(windows) {(166,20)} else {(20,166)};
                assert_eq!(nearest,native);
                assert!(active[alternate]);
                assert_eq!((weights[i], weights[20], weights[166]), (2,4,5));
                eprintln!("CHOICE {} {}", distances.get(i,20), distances.get(i,166));
                nearest = alternate;
            }
            observation += 1;
        }
"""
PAIRS = """
        if n == 260 && (([54,122].contains(&i) && [20,39,41,47,166,203,221,227,230].contains(&j))
                     || ([54,122].contains(&j) && [20,39,41,47,166,203,221,227,230].contains(&i))) {
            eprintln!("PAIR {} {} {} {} {}", i, j, de, dp, cfg.lam as f32);
        }
"""
INPUT = """
        if n == 260 {
            let fingerprint = |key: &str, bytes: Vec<u8>| {
                let hex = pianino_midi::project_file::sha256(&bytes)
                    .iter().map(|v| format!("{v:02x}")).collect::<String>();
                eprintln!("INPUT {key} {hex}");
            };
            fingerprint("audio", window.audio.iter().flat_map(|v| v.to_le_bytes()).collect());
            fingerprint("taps", window.taps.iter().flatten().flatten().flat_map(|v| v.to_le_bytes()).collect());
            for column in 0..12 {
                fingerprint(&format!("col{column}"), window.notes.iter()
                    .flat_map(|v| v[column].to_le_bytes()).collect());
            }
        }
"""


def instrument(folder):
    probe.instrument(folder)
    base = Path("crates/recognition/src/dettato")
    def add(name, marker, code):
        file = base / (name + ".rs")
        path = folder / file
        require(not path.samefile(ROOT / file), "Scratch copy required")
        data = path.read_text(encoding="utf-8")
        require(data.count(marker) == 1, "Unexpected Rust source")
        path.write_bytes(data.replace(marker, code + marker).encode())
    add("grouper_cluster", "    while remaining > 1 {", "    let mut observation = 0usize;\n")
    add("grouper_cluster", "        if Some(nearest) == previous {", OVERRIDE)
    add("grouper_decode", "        f64::from((de + cfg.lam as f32 * dp).max(0.))", PAIRS)
    add("grouper_model", "        let mut tokens = vec![0.; n * d];", INPUT)


def frozen(platform):
    path = ROOT / "progress/Studio-3187-linkage" / (platform + ".json")
    require(hashlib.sha256(path.read_bytes().rstrip(b"\r\n")).hexdigest()
            == PINS["trace_sha256"][platform], "Changed original stream")
    return read(path)


def scores(lines, platform):
    states = []
    original = frozen(platform)
    replay(original, states=states)
    sets = [sorted(c) for c in states[PIVOT][0][0].values() if min(c) in (20, 54, 166)]
    a, source, b = sorted(sets)
    require(list(map(len, (source, a, b))) == [2, 4, 5], "Wrong input groups")
    pairs, inputs, choices, trace = {}, {}, [], []
    for line in lines:
        fields = line.split()
        if line.startswith("PAIR "):
            _, i, j, *values = fields
            key = tuple(sorted((int(i), int(j))))
            require(key not in pairs and len(values) == 3, "Unexpected pair")
            pairs[key] = list(map(float, values))
        elif line.startswith("INPUT "):
            _, key, value = fields
            require(key not in inputs and len(value) == 64, "Repeated input")
            inputs[key] = value
        elif line.startswith("CHOICE "):
            choices.append(list(map(float, fields[1:])))
        elif line.startswith("NN260 ") and not choices:
            trace.append(line)
    require(len(trace) == PIVOT + 1 and len(choices) == 1 and len(pairs) == 18
            and set(inputs) == {"audio", "taps", *("col" + str(i) for i in range(12))},
            "Incomplete intervention evidence")
    for index, line in enumerate(trace):
        _, active, i, j, action, d, gap, tau, wi, wj = line.split()
        edge = hashlib.sha256(f"{SOURCE}/{i}/{j}".encode()).hexdigest()
        require(original["trace"][index] == dict(edge=edge, active=int(active), action=action,
                distance=float(d), runner_up_gap=float(gap), cutoff_delta=float(d)-float(tau),
                sizes=[int(wi), int(wj)]), "Prefix drift before intervention")
    raw = [[pairs[tuple(sorted((i, j)))] for i in source for j in group] for group in (a, b)]
    for group, distance in zip(raw, choices[0], strict=True):
        require(all(math.isfinite(v) for row in group for v in row), "Non-finite distance")
        mean = sum(max(de + lam * dp, 0) for de, dp, lam in group) / len(group)
        require(abs(mean-distance) < 1e-7, "Observed average disagrees with raw scores")
    return dict(inputs=inputs, components=raw, distances=choices[0])


def measure(host, work, prior):
    platform = "windows" if os.name == "nt" else "linux"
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
    return dict(platform=platform, commit=os.environ["GITHUB_SHA"], host=digest(host),
                before=routes[1], after=changed[1], gm42=study["groups"][1]["notes"],
                midi=row["midi_sha256"], original=expected["midi_sha256"],
                same_nonprogram=row["midi_fingerprints"]["without"]["program"] ==
                    expected["midi_fingerprints"]["without"]["program"],
                **scores(proc.stderr.decode().splitlines(), platform))


def review(linux, windows):
    result = dict(commit=os.environ["GITHUB_SHA"], case=CASE, choice_zero_based=PIVOT,
                  release_accepted=False, full_T18_accepted=False, numerical_root_proven=False)
    for key, side, opposite in [("linux", linux, windows), ("windows", windows, linux)]:
        require(side["platform"] == key and side["commit"] == result["commit"]
                and side["original"] == PINS["midi_sha256"][key], "Source mismatch")
        after, target = side["after"], opposite["before"]
        result[key] = dict(distances=side["distances"], gm42=side["gm42"],
            gm42_before=side["before"]["gm42"], gm42_after=after["gm42"],
            opposite_partition=after["windows"][0]["partition"] == target["windows"][0]["partition"],
            opposite_stages=[x == y for x, y in zip(after["stages"], target["stages"], strict=True)],
            opposite_groups=after["groups"] == target["groups"],
            opposite_midi=side["midi"] == opposite["original"], midi=side["midi"],
            same_nonprogram=side["same_nonprogram"], host=side["host"])
    result["changed_model_inputs"] = sorted(k for k in linux["inputs"]
                                           if linux["inputs"][k] != windows["inputs"][k])
    result["component_deltas"] = []
    for a, b in zip(linux["components"], windows["components"], strict=True):
        require(len(a) == len(b) and all(i[2] == j[2] for i, j in zip(a,b)), "Weight changed")
        result["component_deltas"].append(dict(pairs=len(a),
            embedding=sum(j[0]-i[0] for i,j in zip(a,b)) / len(a),
            weighted_probability=sum(j[2]*(j[1]-i[1]) for i,j in zip(a,b)) / len(a)))
    return result


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    if mode == "instrument":
        instrument(Path(args[0]))
    elif mode == "measure":
        report = measure(*(Path(p).resolve() for p in args[:3]))
        with Path(args[3]).open("x", encoding="utf-8") as stream:
            json.dump(report, stream, allow_nan=False)
        print("INTERVENTION", report["platform"], report["gm42"], report["midi"])
    elif mode == "review":
        print("CHOICE_REVIEW", json.dumps(review(*(read(Path(p)) for p in args)), allow_nan=False))
    else:
        raise ValueError(mode)
