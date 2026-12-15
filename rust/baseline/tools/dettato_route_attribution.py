"""Replay original Grouper decisions against the frozen per-OS MIDI receipts.

Compute bounds on changes of GM42 membership, not just net program counts.
These are overlapping decoder contexts. They are never added across contexts.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path

from dettato_recording_summary import read, require
from dettato_routes import review, validate

SOURCE = "64293f7ae090c913ac15fa96e147ca50c1a6dff2"
PREVIOUS = "9f2fdc6d0d82106a3697a7a6437aff607de5899a"
PINS = {
    "linux": "b28970ac97d880c753efc8e58b22ef2fbfd8a5031a226b845061c289d673eff8",
    "windows": "3ec5e5230c090914a751270b25b5a46bfe96d233c0006a437f2d4558f58a6ce1",
}


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def canonical(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(",", ":"))


def bound(universe, left, right):
    """Symmetric difference with unknown intersection in a shared universe."""
    require(all(type(n) is int for n in (universe, left, right))
            and 0 <= left <= universe and 0 <= right <= universe, "Invalid group mass")
    return abs(left - right), min(left + right, 2 * universe - left - right)


def attribution(left, right, a, b):
    require(a["phase"] == b["phase"] == "grouper_input"
            and a["segment"] == b["segment"] and a["count"] == b["count"]
            and a["lineage"] == b["lineage"], "Cannot match different input lineages")
    n = a["count"]
    before = [validate(row, n) for row in (left, right)]
    x, y = [{g["sha"]: g for g in row["groups"]} for row in (left, right)]
    common = x.keys() & y.keys()
    require(all(x[k]["size"] == y[k]["size"] for k in common),
            "Same membership with different size")
    moved = n - sum(x[k]["size"] for k in common)
    require((moved == 0) == (left["stages"][-1] == right["stages"][-1]),
            "Contradictory final partition")
    residual = [sum(g["size"] for k, g in groups.items() if k not in common and g["gm"] == 42)
                for groups in (x, y)]
    lower, upper = bound(moved, *residual)
    lost = gained = 0
    for k in common:
        if x[k]["gm"] == 42 and y[k]["gm"] != 42:
            lost += x[k]["size"]
        if x[k]["gm"] != 42 and y[k]["gm"] == 42:
            gained += x[k]["size"]
    require(lost - gained + residual[0] - residual[1] == before[0] - before[1],
            "GM42 decomposition does not balance")
    return dict(segment=a["segment"], rows=n, changed_group_rows=moved,
                common_groups_gm42_lost=lost, common_groups_gm42_gained=gained,
                changed_groups_gm42_linux_windows=residual,
                gm42_switches_min=lost + gained + lower, gm42_switches_max=lost + gained + upper,
                gm42_linux_minus_windows_before_merge=before[0] - before[1],
                gm42_linux_minus_windows_rendered=left["gm42"] - right["gm42"])


def observations(left, right, a, b):
    geometry = [[(w["start"], w["end"]) for w in row["windows"]] for row in (left, right)]
    same = geometry[0] == geometry[1]
    window = None
    if same:
        for i, (x, y) in enumerate(zip(left["windows"], right["windows"], strict=True)):
            if x["partition"] != y["partition"]:
                window = dict(index=i, rows=x["end"] - x["start"],
                              clusters=[w["partition"]["count"] for w in (x, y)])
                break
    aligned = a["lineage"] == b["lineage"] and a["count"] == b["count"]
    return dict(segment=a["segment"], input_lineage_equal=aligned,
                window_geometry_equal=same, first_different_window_partition=window,
                stage_counts=[[s["count"] for s in row["stages"]] for row in (left, right)],
                membership=attribution(left, right, a, b) if aligned else None)


def immutable(report):
    # Only the binary, commit and process measurements may vary.
    stable = copy.deepcopy(report)
    del stable["commit"], stable["host_sha256"]
    for item in stable["results"]:
        del item["result"]["process"]
    return stable


def verify(root):
    files = {}
    routes, ticks = [], []
    for platform, pin in PINS.items():
        prior = root / ("prior-" + platform) / "tick-risk.json"
        require(checksum(prior) == pin, "Wrong original platform control")
        old = read(prior)
        folder = root / platform
        data = read(folder / "tick-risk.json")
        require((folder / "commit.txt").read_text(encoding="utf-8-sig").strip() == SOURCE
                and old["commit"] == PREVIOUS and data["commit"] == SOURCE
                and old["platform"] == data["platform"] == platform
                and canonical(immutable(old)) == canonical(immutable(data)),
                "Host output, pinned model, quality, source or route provenance changed")
        ticks.append(data)
        routes.append(read(folder / "routes.json"))
        for name in ("tick-risk.json", "routes.json"):
            files[platform + "/" + name] = checksum(folder / name)
    proof = root / "review" / "original-route-review.json"
    require(canonical(review(*routes, *ticks)) == canonical(read(proof)),
            "Cross-platform receipt does not reproduce")
    files[proof.name] = checksum(proof)
    cases = []
    for x, y in zip(ticks[0]["results"], ticks[1]["results"], strict=True):
        name = x["case"]
        a, b = x["result"], y["result"]
        fp = [row["midi_fingerprints"]["without"]["program"] for row in (a, b)]
        segments = [observations(*pair) for pair in zip(
            *(r["cases"][name] for r in routes),
            a["trace"][2::3], b["trace"][2::3], strict=True)]
        for seg in segments:
            mismatch = name == "musicnet-2628-10718-1249246" and seg["segment"] == 1
            require(seg["input_lineage_equal"] is not mismatch, "Unexpected input alignment")
        cases.append(dict(case=name, source_sha256=x["source_sha256"], segments=segments,
                          midi_equal_without_program=fp[0] == fp[1],
                          windows_strict_quality=y["previous_strict_quality_nonregression"],
                          stitched_gm42=[row["tick_risk"]["groups"][1]["notes"] for row in (x, y)]))
    return dict(schema="pianino-original-route-attribution-v1", source=SOURCE,
                original_controls=PINS, sha256=files, cases=cases,
                individual_final_note_identity_proven=False, numerical_root_proven=False,
                full_T18_accepted=False, release_accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    print("M1_ROUTE_ATTRIBUTION", canonical(verify(parser.parse_args().root)))
