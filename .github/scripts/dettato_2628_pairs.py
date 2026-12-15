"""Audit the exact same ordered T18 matches on both original Windows MIDI streams."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2] / "rust"
sys.path.insert(0, str(ROOT / "baseline/tools"))
from dettato_eval import match_notes, offset_ok
from dettato_frontend_inference_study import (
    REAL_CASE, WINDOWS_REAL, HISTORICAL_POLICY, decode_host, quality_nonregression, offset_delta,
)
from dettato_tick_risk_original import (
    FIXED, TRUTH, PRIOR_CORPUS, digest, environment, require, source_corpus, verify_models,
)


def signature(items):
    payload = json.dumps(items, separators=(",", ":"), allow_nan=False).encode()
    return hashlib.sha256(payload).hexdigest()


def identity(note):
    return (round(note["on"]*9600), note["pitch"], note["program"], note["drum"], note["velocity"])


def audit(case, clocks, scores):
    left, right = clocks
    delta = offset_delta(left, right)
    require(delta == dict(notes=407, changed_offsets=1, max_abs_ticks=1, sum_abs_ticks=1,
                          ambiguous_identity_groups=0), "Unexpected offset identity")
    observed = [{identity(n): n for n in c["notes"]} for c in clocks]
    changed, = [key for key in observed[0] if observed[0][key]["off"] != observed[1][key]["off"]]
    step = round((observed[1][changed]["off"] - observed[0][changed]["off"]) * 9600)
    require(abs(step) == 1, "Not a one-tick difference")
    result = dict(identity_sha256=signature(changed), gm=changed[2], delta_ticks=step, checks={})
    for scope in ("pitch", "program", "within_gm"):
        runs = []
        for clock, score in zip(clocks, scores, strict=True):
            truth, notes = case["truth"], clock["notes"]
            if scope == "within_gm":
                def select(seq):
                    return [r for r in seq if (r["program"],r["drum"]) == changed[2:4]]
                truth, notes = select(truth), select(notes)
                metrics, = [r["metrics"] for r in score["per_program"]
                            if (r["program"],r["drum"]) == changed[2:4]]
            else:
                metrics = score[scope]
            pairs = match_notes(truth, notes, scope != "pitch")
            keys = [(i, identity(notes[j])) for i,j in pairs]
            errors = [abs(truth[i]["off"] - notes[j]["off"]) for i,j in pairs]
            hits = [offset_ok(truth[i], notes[j]) for i,j in pairs]
            idx = next((k for k,(_,key) in enumerate(keys) if key == changed), None)
            if not pairs:
                require(metrics["matched"] == 0 and metrics["offset_mae_ms"] is None,
                        "Non-empty metric for no matched notes")
                runs.append((keys, errors, hits, idx, None))
                continue
            require(len(set(keys)) == len(keys) == metrics["matched"] and
                    metrics["offset_mae_ms"] == 1000*sum(errors)/len(pairs) and
                    metrics["offset_f1"] == 2*sum(hits)/(len(truth)+len(notes)),
                    "Recalculation changed the T18 score")
            runs.append((keys, errors, hits, idx, metrics["offset_mae_ms"]))
        (a,x,h,i,ma), (b,y,k,j,mb) = runs
        require(a == b and i == j and h == k, "Matching or offset threshold changed")
        if i is None:
            require(x == y and ma == mb, "Unmatched note changed metrics")
            result["checks"][scope] = dict(pairs=len(a), ordered_pairs_sha256=signature(a),
                offset_hits=sum(h), changed_errors=0, native_mae_ms=ma, historical_mae_ms=mb)
            continue
        require([n for n,(v,w) in enumerate(zip(x,y,strict=True)) if v != w] == [i],
                "More than one error changed")
        loss = 1000*(y[i] - x[i])
        require(mb > ma and abs(mb - ma - loss/len(a)) < 1e-10, "Unexplained MAE delta")
        result["checks"][scope] = dict(pairs=len(a), ordered_pairs_sha256=signature(a),
            offset_hits=sum(h), offset_pass=h[i], changed_errors=1, error_delta_ms=loss,
            native_mae_ms=ma, historical_mae_ms=mb, difference_ms=mb-ma)
    require(any(s["changed_errors"] for s in result["checks"].values()), "No regression explained")
    return result


def run(host, work, output):
    require(os.name == "nt" and digest(work / "evidence/corpus.json") == PRIOR_CORPUS,
            "Unexpected platform or truth")
    case, = [c for c in source_corpus(work) if c["id"] == REAL_CASE]
    source, rate, frames, historical = FIXED[REAL_CASE]
    wav = work / "corpus" / case["file"]
    require(digest(wav) == source == case["source_sha256"] and case["rate"] == rate
            and case["seconds"] == frames/rate and len(case["truth"]) == TRUTH[REAL_CASE],
            "Changed 2628 input")
    models = work / "models"
    weights = verify_models(models)
    clocks, scores = [], []
    for policy, pin in [("native", WINDOWS_REAL), (HISTORICAL_POLICY, historical)]:
        proc = subprocess.run([host, "--"+policy, models, wav], capture_output=True, timeout=1200,
                              env=environment())
        require(proc.returncode == 0, "Host failed " + policy + " " + str(proc.stderr[-200:]))
        row, clock = decode_host(proc.stdout.decode("utf-8"), case, policy, FIXED)
        require(digest(wav) == source and verify_models(models) == weights and
                row["midi_sha256"] == pin, "Original input or pinned MIDI changed")
        clocks.append(clock)
        scores.append(row["quality"])
        print("PINNED_2628", policy, pin, flush=True)
    require(not quality_nonregression(*scores), "Expected strict regression not reproduced")
    result = dict(case=REAL_CASE, source=source, corpus=PRIOR_CORPUS, host=digest(host),
                  commit=os.environ["GITHUB_SHA"], native=WINDOWS_REAL, historical=historical,
                  pairs=audit(case, clocks, scores), full_T18_accepted=False,
                  thresholds_changed=False, release_accepted=False)
    with output.open("x", encoding="utf-8") as stream:
        json.dump(result, stream, indent=2, allow_nan=False)
    print("PAIR_REPORT", json.dumps(result, separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    run(*(Path(p).resolve() for p in sys.argv[1:]))
