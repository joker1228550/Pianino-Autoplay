"""Read-only 2382 nearest-neighbour experiment, never part of a production build.

Apply a single observation point to a disposable copy of the exact Rust module.
Only aggregate margins, counts and decision fingerprints survive the process.
"""
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys

from dettato_tick_risk_original import (
    NEW, FIXED, TRUTH, PRIOR_CORPUS, decode_tick, digest, environment,
    read, require, source_corpus, verify_models,
)

BLOB = "92a0914502f8b584ef0c51e94b387eaa9327eec1"
ROOT = Path(__file__).resolve().parents[2]
CONTROL = read(ROOT / "progress/M1-13-Dettato-original-Grouper-attribution.json")["receipt"]
HOOK = """        if n == 260 {
            let best = distances.get(i, nearest);
            let second = active.iter().enumerate()
                .filter(|&(j, &on)| on && j != i && j != nearest)
                .map(|(j, _)| distances.get(i, j))
                .min_by(f64::total_cmp).map_or(-1., |d| d - best);
            let action = if Some(nearest) != previous { "follow" }
                else if best > tau { "cut" } else { "merge" };
            eprintln!("NN260 {remaining} {i} {nearest} {action} {best} {second} {tau} {} {}",
                      weights[i], weights[nearest]);
        }
"""


def instrument(folder):
    path = folder / "crates/recognition/src/dettato/grouper_cluster.rs"
    require(folder.resolve() != ROOT and not path.samefile(ROOT / path.relative_to(folder)),
            "A separate scratch tree is required")
    raw = path.read_bytes().replace(b"\r\n", b"\n")
    header = f"blob {len(raw)}\0".encode()
    require(hashlib.sha1(header + raw).hexdigest() == BLOB, "Unreviewed linkage source")
    marker = "        if Some(nearest) == previous {"
    text = raw.decode()
    require(text.count(marker) == 1, "Ambiguous linkage branch")
    path.write_bytes(text.replace(marker, HOOK + marker).encode())


def parse(stderr, commit):
    steps = []
    remaining = 260
    for line in stderr.splitlines():
        if not line.startswith("NN260 "):
            continue
        _, n, i, j, action, d, gap, tau, wi, wj = line.split()
        d, gap, tau = map(float, (d, gap, tau))
        require(int(n) == remaining and 2 <= remaining <= 260
                and 0 <= int(i) < 260 and 0 <= int(j) < 260 and i != j
                and all(math.isfinite(v) for v in (d, gap, tau))
                and d >= 0 and tau > 0 and (gap >= 0 or (remaining == 2 and gap == -1))
                and action in ("follow", "cut" if d > tau else "merge")
                and 1 <= int(wi) and 1 <= int(wj) and int(wi) + int(wj) <= 260,
                "Impossible nearest-neighbour decision")
        key = hashlib.sha256(f"{commit}/{i}/{j}".encode()).hexdigest()
        steps.append(dict(edge=key, active=remaining, action=action, distance=d,
                          runner_up_gap=gap if gap >= 0 else None,
                          cutoff_delta=d - tau, sizes=[int(wi), int(wj)]))
        remaining -= {"follow": 0, "cut": 2, "merge": 1}[action]
    require(remaining == 1 and sum(s["action"] == "merge" for s in steps) == 253
            and len(steps) <= 260 * 260, "Expected one complete 260 to 7 linkage trace")
    return steps


def measure(host, work, prior, commit):
    platform = "windows" if os.name == "nt" else "linux"
    for name in ("tick-risk.json", "routes.json"):
        require(digest(prior / name) == CONTROL["sha256"][platform + "/" + name],
                "Wrong frozen control")
    name = NEW[0]
    tick = read(prior / "tick-risk.json")
    old = next(r for r in tick["results"] if r["case"] == name)
    routes = read(prior / "routes.json")["cases"][name]
    require(tick["commit"] == CONTROL["source"] and tick["platform"] == platform
            and digest(work / "evidence" / "corpus.json") == PRIOR_CORPUS,
            "Wrong corpus, platform or source")
    case = next(c for c in source_corpus(work) if c["id"] == name)
    wav = work / "corpus" / case["file"]
    sha, rate, frames, _ = FIXED[name]
    require(digest(wav) == sha == case["source_sha256"] and case["rate"] == rate
            and case["seconds"] == frames / rate and len(case["truth"]) == TRUTH[name],
            "Wrong 2382 source")
    models = work / "models"
    before = verify_models(models)
    proc = subprocess.run([host, "--historical-log-route", models, wav],
                          capture_output=True, timeout=1200, env=environment())
    require(proc.returncode == 0 and len(proc.stdout) <= 34 << 20 and len(proc.stderr) <= 8 << 20,
            "Incomplete bounded 2382 run")
    payload = json.loads(proc.stdout)
    require(payload.pop("routing") == routes, "Changed windows, partitions or GM choices")
    row, study, _ = decode_tick(json.dumps(payload, allow_nan=False), case)
    expected = old["result"].copy()
    del expected["process"]
    require(row == expected and study == old["tick_risk"] and verify_models(models) == before
            and digest(wav) == sha, "Original measurements or model changed")
    return dict(commit=commit, platform=platform, case=name, source_sha256=sha,
                midi_sha256=row["midi_sha256"], host_sha256=digest(host),
                trace=parse(proc.stderr.decode(), commit))


def compare(a, b, commit):
    require(a["commit"] == b["commit"] == commit and a["case"] == b["case"] == NEW[0]
            and (a["platform"], b["platform"]) == ("linux", "windows")
            and a["source_sha256"] == b["source_sha256"] == FIXED[NEW[0]][0]
            and a["midi_sha256"] != b["midi_sha256"], "Unmatched probes")
    result = dict(commit=commit, case=NEW[0], pairs=33670, numerical_root_proven=False,
                  full_T18_accepted=False, release_accepted=False)
    for key, action in (("first_decision", None), ("first_merge", "merge")):
        x, y = [[r for r in side["trace"] if action is None or r["action"] == action]
                for side in (a, b)]
        index = next((i for i, (p, q) in enumerate(zip(x, y))
                      if (p["edge"], p["action"]) != (q["edge"], q["action"])), None)
        require(index is not None, "Different memberships require a different merge")
        result[key] = dict(index_zero_based=index, linux=x[index], windows=y[index])
    return result


if __name__ == "__main__":
    mode, *args = sys.argv[1:]
    commit = os.environ["GITHUB_SHA"]
    if mode == "instrument":
        instrument(Path(args[0]))
    elif mode == "measure":
        report = measure(*(Path(p).resolve() for p in args[:3]), commit)
        with Path(args[3]).open("x", encoding="utf-8") as out:
            json.dump(report, out, allow_nan=False)
        print("LINKAGE_CHECK", report["platform"], report["midi_sha256"], len(report["trace"]))
    elif mode == "review":
        print("LINKAGE_REVIEW", json.dumps(compare(*(read(Path(p)) for p in args), commit),
                                            allow_nan=False))
    else:
        raise ValueError("unknown mode")
