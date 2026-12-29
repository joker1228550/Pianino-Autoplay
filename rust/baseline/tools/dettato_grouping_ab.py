#!/usr/bin/env python3
"""Exact original-weight grouping A/B on three frozen recording classes."""
import argparse
import json
from pathlib import Path

import dettato_eval as ev
from dettato_integrated_ab import measure
from recognition_transkun_study import stage_track


def validate_pair(a, b):
    for key in ("receipt", "segments", "stitch", "midi_sha256", "worker_cap"):
        ev.require(a[key] == b[key], "Grouping changed " + key)
    for item, candidate in ((a, False), (b, True)):
        rows = item["grouping"]
        ev.require({"linkage", "overlap"} <= {r["grouping_stage"] for r in rows}
                   and all(r["candidate"] is candidate for r in rows)
                   and item["segments"] and item["stitch"], "Missing actual grouping route")
    ev.require([(r["grouping_stage"], r["rows"]) for r in a["grouping"]]
               == [(r["grouping_stage"], r["rows"]) for r in b["grouping"]],
               "Grouping invocation scope changed")


def run(host, work):
    work.mkdir(parents=True, exist_ok=False)
    model = work / "models"
    model.mkdir()
    for name, rev, filename, size, sha in ev.pinned_files():
        folder = model / name
        folder.mkdir(exist_ok=True)
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{rev}/{filename}",
                      folder / filename, size, sha)
    pins = ev.verify_models(model)
    host_sha = ev.digest(host)
    cases = []
    for index, track in enumerate(("1759", "2628", "2191")):
        folder = work / track
        folder.mkdir()
        lock, source_pair, selected = stage_track(folder, track)
        case = selected[0]
        source = folder / case["file"]
        variants = {}
        for mode in ([False, True] if index % 2 == 0 else [True, False]):
            key = "candidate" if mode else "reference"
            variants[key] = measure(host, model, source, folder / (key + ".mid"),
                                    False, False, 4, grouping=mode)
        a, b = variants["reference"], variants["candidate"]
        validate_pair(a, b)
        ev.require((folder / "reference.mid").read_bytes() == (folder / "candidate.mid").read_bytes(),
                   "Changed actual MIDI bytes")
        ev.require(ev.digest(source) == case["source_sha256"], "Changed source")
        ev.require(ev.verify_models(model) == pins and ev.digest(host) == host_sha,
                   "Changed weights or executable")
        cases.append(dict(case=case["id"], classification=case["classification"],
                          source_sha256=case["source_sha256"], cohort_lock=lock,
                          source_pair=source_pair, variants=variants,
                          ratios={k:b[k]/a[k] for k in ("wall_ns","cpu_ns","peak_bytes")},
                          exact_midi=True))
    report = dict(schema="pianino.dettato.grouping-ab.v1", host_sha256=host_sha,
                  pins=pins, cases=cases, inference_runs=6, default_changed=False,
                  real_recordings_accepted=False, release_accepted=False)
    ev.write_json(work / "check.json", report)
    print(json.dumps(report, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--host", type=Path, required=True)
    p.add_argument("--work", type=Path, required=True)
    a = p.parse_args()
    run(a.host.resolve(strict=True), a.work.resolve())
