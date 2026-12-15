"""Independent arithmetic and optional raw-artifact checks. Never approve a release."""
from copy import deepcopy
import hashlib
import json
import math
from pathlib import Path
import sys

from grouper_inputs import PINS, OS, PIN, probe, require
from grouper_pcm import LOCK
from dettato_frontend_inference_study import REAL_CASE, WINDOWS_REAL, FIXED
from dettato_tick_risk_original import FIXED as ORIGINAL_CORPUS, read, digest

REPORT = Path(__file__).resolve().parents[2] / "rust/progress/Studio-3187-20261216.json"


def verify(r):
    for record in [r,r["inputs"],*r["exchange"].values(),r["pairs2628"],r["pcen"]]:
        require(record["full_T18_accepted"] is record["release_accepted"] is False,
                "Invalid approval")
    require(r["thresholds_changed"] is r["pairs2628"]["thresholds_changed"] is False,
            "Thresholds changed")
    src = r["inputs"]
    require(src["case"] == PIN["case"] and src["identical_window_pcm"] is False and
            src["comparison"]["geometry"]["different"] == 0 and
            src["comparison"]["raw"]["first"] == [11,38,205] and
            src["comparison"]["normalized"]["different"] == 260, "Lost preconditions")
    lin,win = [r["pcm"][os] for os in OS]
    require(lin["source"] == win["source"] and lin["mono"] == win["mono"] and
            lin["native"][-1] != win["native"][-1] and
            lin["weights"] == win["weights"] == win["native"] and
            lin["portable"] == win["portable"] and
            r["pcen"]["pcm"] == win["native"][-1], "PCM controls changed")
    for os in OS:
        original = src["origins"][os]
        swap = r["exchange"][os]
        other = OS[1-OS.index(os)]
        require(original["sha256"] == LOCK[os] and
                original["midi"] == swap["own"] == PINS["midi_sha256"][os] and
                swap["host"] == os and swap["opposite"] == other and
                swap["target"] == PINS["midi_sha256"][other] and
                swap["observed"] == PINS["midi_sha256"]["linux"] and
                swap["steps"] == 761 and swap["forced_neighbour"] is False and
                swap["trace_equal"] is swap["routes_equal"] is False and
                swap["differences"]["pcm"] == swap["differences"]["hcqt"] == 0 and
                swap["differences"]["pcen"] == 1, "Unverified directional result")
    song = r["pairs2628"]
    require(song["case"] == REAL_CASE and song["native"] == WINDOWS_REAL and
            song["historical"] == FIXED[REAL_CASE][-1] and song["pairs"]["gm"] == 0 and
            song["pairs"]["delta_ticks"] == 1, "Wrong 2628 identity")
    for key,n,hits in [("pitch",365,236),("program",363,235),("within_gm",290,190)]:
        m = song["pairs"]["checks"][key]
        require(m["pairs"] == n and m["offset_hits"] == hits and m["changed_errors"] == 1 and
                m["offset_pass"] is False and len(bytes.fromhex(m["ordered_pairs_sha256"])) == 32 and
                math.isclose(m["error_delta_ms"],1000/9600,abs_tol=1e-11,rel_tol=0) and
                math.isclose(m["difference_ms"],1000/9600/n,abs_tol=1e-11,rel_tol=0) and
                m["difference_ms"] == m["historical_mae_ms"]-m["native_mae_ms"],
                "Unexplained offset error")


COMMON = REPORT.with_name("Studio-3187-20261216-common.json")
HOST_HASH = {
    "linux": "b5142abe3ad96b0bcdd25de24521b5bb1acc5137cbbf259e80c95e72e8bed5bc",
    "windows": "f6b5ea6991974eb507cabb7444824fc1b0632f8f386e17baf860a8d338e86ed9",
}


def verify_common(c):
    require(c["common_run"] == 49660521629 and c["control_run"] == 49660323230 and
            c["thresholds_changed"] is c["production_engine_changed"] is
            c["full_T18_accepted"] is c["release_accepted"] is False, "Incorrect run or decision")
    for os in OS:
        row = c[os]
        data = json.dumps(row, separators=(",", ":"), sort_keys=True, allow_nan=False)
        require(hashlib.sha256(data.encode()).hexdigest() == HOST_HASH[os], "Different host")
        require(row["host"] == os and row["source"] == ORIGINAL_CORPUS[PIN["case"]][0] and
                row["midi"] == PINS["midi_sha256"]["linux"] and row["historical_exact"] is True and
                row["forced_neighbour"] is row["release_accepted"] is row["full_T18_accepted"] is False
                and row["comparison_to_previous_log_policy"] == {"linux": True, "windows": False},
                "Unsupported inference")
    a, b = c["linux"], c["windows"]
    fields = {k: a[k] == b[k] for k in ("midi", "quality", "routes", "trace", "tick", "steps")}
    branches = {k: v == b["branches"][k] for k, v in a["branches"].items()}
    require(c["comparison"] == dict(equal=fields, branches=branches, historical=True) and
            fields["midi"] and fields["quality"] and not fields["routes"] and not fields["trace"]
            and all(branches[k] for k in ("pcm", "hcqt", "pcen", "profile_projection"))
            and not branches["combined"], "Wrong branch attribution")
    gm = c["control_gm"]
    require(gm["linux"]["matched"] == 127 and gm["windows"]["matched"] == 128 and
            all(gm["linux"][k] < gm["windows"][k] for k in ("onset_f1", "offset_f1")),
            "Reference quality changed")


def archived(r, root, common):
    require(read(root/"pairs/pairs.json") == r["pairs2628"] and
            read(root/"review/input-report.json") == r["inputs"], "Different original review")
    grids, scores = [], {}
    for os in OS:
        folder = root/os
        require(read(folder/"common/common.json") == common[os], "Different common archive")
        require(read(folder/"exchange/harmonics.json") == r["exchange"][os],
                "Different harmonic probe")
        recorded = read(folder/"pcen/pcm.json")
        require(recorded["side"] == os and recorded["evidence"] == LOCK[os] and
                all(recorded["values"][k] == r["pcm"][os][k] for k in recorded["values"]),
                "Different waveform")
        grids.append(recorded["grid"])
        tick = folder/"prior/tick-risk.json"
        require(digest(tick) == probe.CONTROL["sha256"][os + "/tick-risk.json"],
                "Wrong reference")
        row, = [x for x in read(tick)["results"] if x["case"] == PIN["case"]]
        require(row["result"]["midi_sha256"] == r["exchange"][os]["own"], "MIDI mismatch")
        scores[os] = {k:row["result"]["quality"]["program"][k] for k in
                      ("matched","onset_f1","offset_f1","onset_mae_ms","offset_mae_ms")}
        scores[os]["historical_exact"] = row["midi_historical_exact"]
        scores[os]["strict_prior"] = row["previous_strict_quality_nonregression"]
    require(scores == common["control_gm"], "Modified control measurements")
    print("MEASURED_GM",json.dumps(scores,separators=(",",":")))
    equal = {k:[m for m in range(16) if grids[0][m][i]==grids[1][m][i]]
             for i,k in enumerate(("power","initial_log","pcen","standardised"))}
    require(r["pcen"]["equal"] == equal and grids[0][15][-1] == r["pcen"]["final"],
            "Changed PCEN report")


def reject_changes(validator, source, changes):
    validator(source)
    for path, value in changes:
        changed = deepcopy(source)
        dst = changed
        *fields, key = path.split(".")
        for field in fields:
            dst = dst[field]
        dst[key] = value
        try:
            validator(changed)
        except ValueError:
            continue
        raise ValueError("Accepted alteration: "+path)


if __name__ == "__main__":
    report = read(REPORT)
    common = read(COMMON)
    reject_changes(verify, report, [
        ("inputs.identical_window_pcm",True), ("exchange.windows.trace_equal",True),
        ("exchange.linux.observed","0"*64), ("inputs.comparison.raw.first",[]),
        ("pcm.windows.mono",[]), ("pairs2628.pairs.delta_ticks",0),
        ("pairs2628.pairs.checks.program.pairs",365), ("pairs2628.pairs.checks.pitch.difference_ms",0),
        ("thresholds_changed",True), ("release_accepted",True), ("pcen.full_T18_accepted",True),
    ])
    reject_changes(verify_common, common, [
        ("linux.midi", "0"*64), ("windows.source", "0"*64), ("windows.forced_neighbour", True),
        ("windows.comparison_to_previous_log_policy.windows", True),
        ("comparison.equal.routes", True), ("comparison.branches.pcen", False),
        ("comparison.branches.combined", True), ("control_gm.linux.matched", 128),
        ("production_engine_changed", True), ("full_T18_accepted", True), ("release_accepted", True),
    ])
    if len(sys.argv) > 1:
        archived(report, Path(sys.argv[1]), common)
    print("COMMON_REVIEW_PASS 11 negative controls, strict Windows regression preserved")
    print("STUDIO_REVIEW_PASS 11 negative controls, scientific rejections preserved")
