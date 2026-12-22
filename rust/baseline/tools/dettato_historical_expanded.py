"""Original-weight, three-recording historical MIDI audit: new 2382/2416 pairs.

The previous 2628 original-weight evidence is *revalidated*, not represented
as same-commit inference. Each new WAV runs native/historical-log on the same
host with its original model graphs, trace and independent MusicNet annotations.
No MIDI/PCM/note data is retained. Neither research policy is promoted.
"""
import argparse
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

from dettato_build_comparison import environment, measured_host
from dettato_corpus import write_json
from dettato_cross_os_proof import PRIOR_CORPUS
from dettato_cross_platform import valid_sha
from dettato_eval import LOCK, digest, verify_models
from dettato_frontend_extension import (FIXED, TRUTH, proof, process_ok,
                                        validate_build, compare_pair, check_delta)
from dettato_frontend_inference_study import (
    HISTORICAL_POLICY, LOG_CAPABILITY, checked as checked_old,
    decode_host, identity_except_offset, offset_delta, quality_nonregression,
)
from dettato_musicnet_verified import bounded_read
from dettato_recording_summary import read, require
from dettato_tuning_recordings import source_corpus

PREVIOUS = "c5b1384f31c9887af099d48688522869bfc74ebc"
PREVIOUS_2628 = "musicnet-2628-10718-1249246"
NEW = tuple(sorted(k for k in FIXED if k != PREVIOUS_2628))
SCHEMA = "pianino-dettato-historical-expanded-platform-v1"
REVIEW_SCHEMA = "pianino-dettato-historical-expanded-review-v1"
POLICIES = ("native", HISTORICAL_POLICY)


def quality_failures(native, candidate):
    """Exact pre-existing quality predicate, with bounded failure witnesses.

    No tolerance/rounding and no score-based acceptance override. This is a
    reporting layer only; the original quality_nonregression stays the gate.
    """
    bad = []
    x, y = native, candidate
    a = [(k, x[k], y[k]) for k in ("pitch", "program")]
    if [(p["drum"], p["program"]) for p in x["per_program"]] != [
        (p["drum"], p["program"]) for p in y["per_program"]
    ]:
        return [{"scope": "per_program", "metric": "identities"}]
    for p, q in zip(x["per_program"], y["per_program"]):
        a.append((f"program-{int(p['drum'])}-{p['program']}", p["metrics"], q["metrics"]))
    for scope, left, right in a:
        for metric in ("onset_f1", "offset_f1", "onset_mae_ms", "offset_mae_ms"):
            v, w = left[metric], right[metric]
            fails = ((v is not None and w is None)
                     or (v is not None and w is not None and
                         (w < v if metric.endswith("_f1") else w > v)))
            if fails:
                bad.append(dict(scope=scope, metric=metric, native=v, candidate=w))
    require(bool(bad) is (not quality_nonregression(native, candidate)),
            "Quality witness contradicts unchanged strict nonregression gate")
    return bad


def pair(case, builds, clocks):
    name = case["id"]
    source, rate, frames, historical = FIXED[name]
    require(name in NEW and case["source_sha256"] == source
            and case["rate"] == rate and case["seconds"] == frames / rate
            and len(case["truth"]) == TRUTH[name]
            and set(builds) == set(POLICIES) and set(clocks) == set(POLICIES),
            "Wrong pinned MusicNet source, truth or policy")
    for policy in POLICIES:
        validate_build(builds[policy], name, policy, "windows" if sys.platform == "win32" else "linux")
    a, b = (builds[p] for p in POLICIES)
    same_midi = a["midi_sha256"] == b["midi_sha256"]
    if same_midi:
        require(a["midi_fingerprints"] == b["midi_fingerprints"]
                and a["quality"] == b["quality"],
                "Identical native MIDI has contradictory notes or quality")
    delta = offset_delta(clocks["native"], clocks[HISTORICAL_POLICY])
    if identity_except_offset(a["midi_fingerprints"], b["midi_fingerprints"]):
        require(delta is not None, "Comparable releases lack an offset delta")
        check_delta(delta, a, b)
    else:
        require(delta is None, "Different musical events claim comparable offset")
    failures = quality_failures(a["quality"], b["quality"])
    return dict(case=name, source_sha256=source, policies=builds,
                native_historical_exact=a["midi_sha256"] == historical,
                candidate_historical_exact=b["midi_sha256"] == historical,
                identity_except_offset=identity_except_offset(
                    a["midi_fingerprints"], b["midi_fingerprints"]),
                offset_delta=delta, quality_nonregression=not failures,
                quality_failures=failures)


def validate_row(row, case, policy, platform):
    require(row["policy"] == policy and case in NEW and policy in POLICIES,
            "Unexpected persisted partial result")
    validate_build(row, case, policy, platform)
    require("midi_hex" not in row, "Raw MIDI leaked into evidence")


class Progress:
    def __init__(self, path, platform, host, corpus):
        require(platform in ("linux", "windows") and valid_sha(host) and corpus == PRIOR_CORPUS,
                "Invalid original-weight source provenance")
        self.root = path
        path.mkdir(exist_ok=False)
        self.meta = dict(schema="pianino-dettato-historical-expanded-progress-v1",
                         platform=platform, host_sha256=host, corpus_sha256=corpus,
                         model_lock_sha256=LOCK, complete=False, raw_midi_retained=False,
                         production_dispatch_changed=False, promoted=False,
                         release_accepted=False)
        self._new(path/"identity.json", self.meta)

    @staticmethod
    def _new(path, row):
        # Exclusive creation: never overwrite, never use prior progress as a
        # resume signal, and never publish partial results as completed.
        with path.open("x", encoding="utf-8") as out:
            json.dump(row, out, ensure_ascii=False, allow_nan=False)
            out.write("\n")

    def record(self, case, policy, row):
        validate_row(row, case, policy, self.meta["platform"])
        self._new(self.root/(case+"."+policy+".json"),
                  dict(self.meta, case=case, policy=policy, result=row))


def run(host, work, output, commit):
    require(len(commit) == 40 and all(c in "0123456789abcdef" for c in commit),
            "Missing exact source commit")
    require(not output.exists(), "Cannot overwrite previous evidence")
    source, _ = proof(output.parent)
    require(source["corpus_json_sha256"] == PRIOR_CORPUS
            and source["original_pairs_and_pcm_reverified"] is True, "Missing pinned source proof")
    cases = {c["id"]: c for c in source_corpus(work)}
    require(set(cases) == set(FIXED), "Incomplete pinned original corpus")
    platform = "windows" if sys.platform == "win32" else "linux"
    exe = digest(host)
    weights = verify_models(work/"models")
    capability = subprocess.run([str(host), "--historical-log-capability"],
                                capture_output=True, text=True, timeout=30)
    require(capability.returncode == 0 and capability.stdout.strip() == LOG_CAPABILITY,
            "Research-only historical log capability absent")
    progress = Progress(output.parent/(output.stem+"-progress"), platform, exe, PRIOR_CORPUS)
    results = []
    with tempfile.TemporaryDirectory(prefix="pn-historical-expanded-") as temp:
        for name in NEW:
            case = cases[name]
            path = work/"corpus"/case["file"]
            expected, rate, frames, _ = FIXED[name]
            require(case["source_sha256"] == expected and digest(path) == expected
                    and case["rate"] == rate and case["seconds"] == frames/rate,
                    "Source mutated before original-weight inference")
            builds, clocks = {}, {}
            order = POLICIES[::-1] if "2416" in name else POLICIES
            for policy in order:
                proc, stdout = measured_host(
                    [host, "--"+policy, work/"models", path], Path(temp),
                    name+"-"+policy, 1200, environment())
                require(process_ok(proc, platform), "Incomplete process memory measurement")
                row, clock = decode_host(stdout, case, policy, FIXED)
                row["process"] = proc
                validate_row(row, name, policy, platform)
                builds[policy], clocks[policy] = row, clock
                require(digest(path) == expected, "Source mutated during original-weight inference")
                progress.record(name, policy, row)
            result = pair(case, builds, clocks)
            results.append(result)
            print("M1_HISTORICAL_EXPANDED_CASE", json.dumps({
                k:v for k,v in result.items() if k not in ("policies","quality_failures")},
                allow_nan=False), flush=True)
    require(digest(host) == exe and verify_models(work/"models") == weights
            and digest(work/"evidence"/"corpus.json") == PRIOR_CORPUS,
            "Weights, host or corpus changed during original-weight analysis")
    report = dict(schema=SCHEMA, platform=platform, commit=commit, host_sha256=exe,
                  source_proof_sha256=digest(output.parent/"source-proof.json"),
                  model_lock_sha256=LOCK, corpus_sha256=PRIOR_CORPUS,
                  complete=True, results=results, raw_midi_retained=False,
                  heldout_confirmed=False, historical_policy_promoted=False,
                  production_dispatch_changed=False, promoted=False, release_accepted=False)
    checked_platform(report, platform)
    write_json(output, report)


def checked_platform(report, platform):
    require(report["schema"] == SCHEMA and report["platform"] == platform
            and valid_sha(report["host_sha256"]) and valid_sha(report["source_proof_sha256"])
            and report["model_lock_sha256"] == LOCK and report["corpus_sha256"] == PRIOR_CORPUS
            and len(report["commit"]) == 40 and report["complete"] is True
            and all(report[k] is False for k in
                    ("raw_midi_retained","heldout_confirmed","historical_policy_promoted",
                     "production_dispatch_changed","promoted","release_accepted")),
            "Wrong original-weight expanded report scope")
    rows = report["results"]
    require(type(rows) is list and len(rows) == len(NEW)
            and [r["case"] for r in rows] == list(NEW), "Missing or reordered original recording")
    for result in rows:
        name = result["case"]
        require(result["source_sha256"] == FIXED[name][0]
                and set(result["policies"]) == set(POLICIES), "Wrong source/policy binding")
        a, b = (result["policies"][policy] for policy in POLICIES)
        for policy in POLICIES:
            validate_row(result["policies"][policy], name, policy, platform)
        expected = FIXED[name][3]
        require(result["native_historical_exact"] is (a["midi_sha256"] == expected)
                and result["candidate_historical_exact"] is (b["midi_sha256"] == expected)
                and result["identity_except_offset"] is identity_except_offset(
                    a["midi_fingerprints"], b["midi_fingerprints"])
                and result["quality_nonregression"] is quality_nonregression(
                    a["quality"], b["quality"])
                and result["quality_failures"] == quality_failures(
                    a["quality"], b["quality"]), "Contradictory historical music acceptance")
        if a["midi_sha256"] == b["midi_sha256"]:
            require(a["midi_fingerprints"] == b["midi_fingerprints"]
                    and a["quality"] == b["quality"], "Same MIDI claims different metrics")
        delta = result["offset_delta"]
        if result["identity_except_offset"]:
            check_delta(delta, a, b)
        else:
            require(delta is None, "Uncomparable clocks claimed offset delta")
    return {r["case"]:r for r in rows}


def check_previous(linux, windows):
    out = []
    for folder, platform in ((linux, "linux"), (windows, "windows")):
        require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip() == PREVIOUS,
                "Wrong prior exact original-weight reference commit")
        data = read(folder/"inference.json")
        old = checked_old(data, platform, HISTORICAL_POLICY)
        result = old[PREVIOUS_2628]
        require(result["native_reproduced"] is True
                and result["candidate_historical_exact"] is True
                and result["identity_except_offset"] is True
                and result["source_sha256"] == FIXED[PREVIOUS_2628][0],
                "Historical 2628 positive result not independently reproduced")
        out.append(result)
    a, b = out
    require(a["policies"][HISTORICAL_POLICY]["midi_sha256"]
            == b["policies"][HISTORICAL_POLICY]["midi_sha256"]
            == FIXED[PREVIOUS_2628][3], "Old original-weight historical MIDI not reproducible")
    return dict(reference_commit=PREVIOUS,
                original_weight_historical_midi_exact_both=True,
                original_weight_quality_nonregression_both=
                a["quality_nonregression"] and b["quality_nonregression"],
                original_weight_quality_failures={
                    p:quality_failures(r["policies"]["native"]["quality"],
                                       r["policies"][HISTORICAL_POLICY]["quality"])
                    for p,r in (("linux",a),("windows",b))},
                same_commit_as_new=False)


def checked_source_proofs(linux_folder, windows_folder, linux, windows):
    """Verify byte digests per host, and exact parsed original source facts.

    This is a *generated evidence* JSON receipt, not original WAV bytes.
    Windows may encode the JSON with CRLF and Linux with LF. Preserve both
    actual byte hashes, compare every decoded proof field, and keep the
    original WAV and corpus SHA requirements fully strict.
    """
    left, left_sha = proof(linux_folder)
    right, right_sha = proof(windows_folder)
    require(left_sha == linux["source_proof_sha256"]
            and right_sha == windows["source_proof_sha256"],
            "Source proof file does not match its own measured host receipt")
    require(left == right,
            "Actual verified original source proof differs between OS")
    require(left["corpus_json_sha256"] == PRIOR_CORPUS
            and linux["corpus_sha256"] == windows["corpus_sha256"] == PRIOR_CORPUS
            and linux["model_lock_sha256"] == windows["model_lock_sha256"] == LOCK,
            "Original PCM, annotations, corpus or model lock differs")
    return dict(cross_os_original_source_proof_exact=True,
                generated_proof_bytes_identical=left_sha == right_sha,
                original_source_proof_sha256_by_os=dict(linux=left_sha,windows=right_sha))


def review(linux, windows, previous):
    left, right = checked_platform(linux, "linux"), checked_platform(windows, "windows")
    require(linux["commit"] == windows["commit"]
            and linux["model_lock_sha256"] == windows["model_lock_sha256"]
            and linux["corpus_sha256"] == windows["corpus_sha256"] == PRIOR_CORPUS,
            "Original-weight commit, model lock or pinned source corpus differs")
    require(previous["reference_commit"] == PREVIOUS
            and previous["original_weight_historical_midi_exact_both"] is True
            and previous["same_commit_as_new"] is False
            and previous["original_weight_quality_nonregression_both"] is False,
            "Previous strict historical quality refusal must remain binding")
    rows = []
    for case in NEW:
        a,b = left[case], right[case]
        x,y = (row["policies"][HISTORICAL_POLICY] for row in (a,b))
        candidate_exact = x["midi_sha256"] == y["midi_sha256"]
        if candidate_exact:
            require(x["midi_fingerprints"] == y["midi_fingerprints"]
                    and x["quality"] == y["quality"], "Contradictory same MIDI across OS")
        rows.append(dict(case=case, source_sha256=FIXED[case][0],
                         historical_both=a["candidate_historical_exact"] and b["candidate_historical_exact"],
                         native_reproduced_both=a["native_historical_exact"] and b["native_historical_exact"],
                         candidate_cross_os_exact=candidate_exact,
                         identity_except_offset_both=a["identity_except_offset"] and b["identity_except_offset"],
                         quality_nonregression_both=a["quality_nonregression"] and b["quality_nonregression"],
                         linux_quality_failures=a["quality_failures"],
                         windows_quality_failures=b["quality_failures"],
                         windows_candidate_trace_differences=compare_pair(x,y)["trace"],
                         note_count={"linux":x["notes"], "windows":y["notes"]},
                         native_vs_candidate_offset={"linux":a["offset_delta"],
                                                     "windows":b["offset_delta"]},
                         wall_ratio={p: v["policies"][HISTORICAL_POLICY]["process"]["wall_seconds"]/
                                       v["policies"]["native"]["process"]["wall_seconds"]
                                     for p,v in (("linux",a),("windows",b))}))
    additional_pass = all(all(r[k] for k in (
        "historical_both","native_reproduced_both","candidate_cross_os_exact",
        "identity_except_offset_both","quality_nonregression_both")) for r in rows)
    return dict(schema=REVIEW_SCHEMA, commit=linux["commit"], prior=previous,
                additional_recordings=rows, additional_strict_gate=additional_pass,
                recordings_measured_this_commit=len(NEW), previous_recordings_reused=1,
                same_commit_full_three_recording_gate=False,
                full_three_recording_quality_accepted=False,
                historical_same_os_only=False, real_inference=True,
                historical_root_cause_proven=False, heldout_confirmed=False,
                full_T18_accepted=False, automatic_dispatch_changed=False,
                promoted=False, release_accepted=False)


def checked_review_commit(linux_folder, windows_folder, linux, windows, expected=None):
    """Bind aggregate evidence to the requested measured commit and its checkout receipts."""
    if expected is not None:
        require(isinstance(expected, str) and len(expected) == 40
                and all(c in "0123456789abcdef" for c in expected), "Invalid expected measured commit")
    measured = linux["commit"]
    require(isinstance(measured, str) and len(measured) == 40
            and all(c in "0123456789abcdef" for c in measured)
            and windows["commit"] == measured, "Different measured commits")
    if expected is not None:
        require(expected == measured, "Wrong requested measured commit")
    for folder in (linux_folder, windows_folder):
        require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip() == measured,
                "Measured report differs from checkout commit receipt")
    return measured


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action", required=True)
    runner = sub.add_parser("run")
    for name in ("host","work","output"):
        runner.add_argument("--"+name, type=Path, required=True)
    runner.add_argument("--commit", required=True)
    audit = sub.add_parser("review")
    for name in ("linux","windows","prior-linux","prior-windows","output"):
        audit.add_argument("--"+name, type=Path, required=True)
    audit.add_argument("--commit", help="Expected exact measured commit SHA")
    args = p.parse_args()
    if args.action == "run":
        run(args.host.resolve(strict=True), args.work.resolve(strict=True), args.output, args.commit)
        return
    require(not args.output.exists(), "Refuse previous aggregate overwrite")
    prior = check_previous(args.prior_linux, args.prior_windows)
    linux, windows = read(args.linux/"expanded.json"), read(args.windows/"expanded.json")
    checked_review_commit(args.linux, args.windows, linux, windows, args.commit)
    verified = checked_source_proofs(args.linux, args.windows, linux, windows)
    result = review(linux, windows, prior)
    result.update(verified)
    write_json(args.output, result)
    print("M1_HISTORICAL_EXPANDED_REVIEW", json.dumps(
        {k:v for k,v in result.items() if k not in ("additional_recordings","prior")},
        allow_nan=False), flush=True)
    for row in result["additional_recordings"]:
        print("M1_HISTORICAL_EXPANDED_CASE", json.dumps({
            k:v for k,v in row.items() if k not in (
                "linux_quality_failures","windows_quality_failures",
                "windows_candidate_trace_differences")}, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
