#!/usr/bin/env python3
"""Reconcile six original and four recovered shards, never rerun inference."""
import argparse
import json
from pathlib import Path
import subprocess

import dettato_eval as ev
import dettato_musicnet_expanded as expanded
import dettato_distinct_cohort as distinct

PIN = Path(__file__).resolve().parents[1] / "fixtures" / "distinct-reconciliation-20261223.json"
require = ev.require


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


def verify(pins, work):
    work.mkdir()
    a, b = pins["original"], pins["recovery"]
    # The recovery changed only network staging / tests / workflow / journal.
    # No neural, decoder, reference or evaluator source changed between jobs.
    changed = set(git("diff", "--name-only", a["head"], b["head"]).splitlines())
    require(changed == {
        ".github/workflows/pianino-dettato-distinct-recovery.yml",
        "rust/baseline/tools/dettato_distinct_download.py",
        "rust/baseline/tools/test_dettato_distinct_download.py",
        "rust/progress/Studio-3187-20261223-DISTINCT-RECOVERY.md",
    }, "Unexpected producer source difference")
    seen = set()
    for label, run in (("original", a), ("recovery", b)):
        base = "repos/{owner}/{repo}/actions/runs/" + str(run["run"])
        info = api(base)
        require(info["head_sha"] == run["head"] and info["status"] == "completed"
                and info["conclusion"] == ("failure" if label == "original" else "success"),
                "Producer identity or outcome differs")
        jobs = api(base + "/jobs?per_page=100")["jobs"]
        artifacts = api(base + "/artifacts?per_page=100")["artifacts"]
        for name, ident, digest in run["artifacts"]:
            matches = [x for x in artifacts if x["id"] == ident and x["name"] == name]
            require(len(matches) == 1 and not matches[0]["expired"]
                    and matches[0]["digest"] == "sha256:" + digest,
                    "Artifact pin differs: " + name)
            job_name = "freeze" if name == "expanded-frozen-cohort" else "measure (" + name.rsplit("-", 1)[-1] + ")"
            require(sum(j["name"] == job_name and j["conclusion"] == "success" for j in jobs) == 1,
                    "Producer job not successful: " + job_name)
            require(name not in seen, "Duplicate artifact")
            seen.add(name)
    ev.write_json(work / "reconciliation.json", dict(pins=pins, exact_producer_source=True,
                  successful_producer_jobs_verified=True, artifact_metadata_pins_verified=True,
                  archive_bytes_independently_rehashed=False, no_new_inference=True,
                  complete=False, promoted=False, release_accepted=False))


def reconcile(work, pins):
    proof = ev.read_json(work / "reconciliation.json")
    require(proof["pins"] == pins and proof["exact_producer_source"] is True
            and proof["successful_producer_jobs_verified"] is True, "Missing exact provenance")
    expected = {x[0] for label in ("original", "recovery") for x in pins[label]["artifacts"]}
    require({p.name for p in work.iterdir() if p.is_dir()} == expected,
            "Unexpected or missing downloaded shard")
    for name, _, _ in pins["recovery"]["artifacts"]:
        source = work / name
        target = work / ("expanded-" + name.rsplit("-", 1)[-1])
        require(not target.exists(), "Duplicate track result")
        source.rename(target)
    expanded.aggregate(work, work / "expanded-frozen-cohort" / "expanded-stage.json")
    distinct.aggregate(work)
    original = ev.read_json(work / "expanded-summary.json")
    candidate = ev.read_json(work / "distinct-summary.json")
    old = {row["id"]: row for row in original["rows"]}
    for row in candidate["rows"]:
        base = old[row["id"]]
        print("PN_DISTINCT_CASE", json.dumps(dict(
            id=row["id"], exact=row["note_identity_exact"],
            before=base["scores"]["parity_program"]["onset_f1"],
            after=row["parity_program"]["onset_f1"],
            truth_before=base["gm_annotation"]["native"]["onset_f1"],
            truth_after=row["source_program"]["onset_f1"],
            strict=row["strict_candidate_accepted"],
            source_nonregression=row["quality"].get("annotation_nonregression", False),
            upstream_nonregression=row["quality"].get("upstream_nonregression", False),
        ), allow_nan=False), flush=True)
    proof.update(complete=True, case_count=30, original_strict_count=original["strict_parity_pass_count"],
                 candidate_strict_parity=candidate["strict_parity_pass_count"],
                 candidate_strict_accepted=candidate["strict_candidate_accepted_count"],
                 exact_event_count=candidate["exact_event_count"],
                 original_summary_sha256=ev.digest(work/"expanded-summary.json"),
                 candidate_summary_sha256=ev.digest(work/"distinct-summary.json"))
    ev.write_json(work / "reconciliation-final.json", proof)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--verify", action="store_true")
    p.add_argument("--work", type=Path, required=True)
    a = p.parse_args()
    pins = ev.read_json(PIN)
    if a.verify:
        verify(pins, a.work)
    else:
        reconcile(a.work, pins)
