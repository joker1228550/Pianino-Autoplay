"""Review fixed-input native numeric controls on the same exact commit.

No inference, model downloads, worker launch, promotion or gate relaxation.
A differing digest is a diagnostic, not a permitted tolerance.
"""
import argparse
import json
from pathlib import Path
import re

from dettato_cross_platform import compare_frontends
from dettato_corpus import write_json
from dettato_recording_summary import read
from dettato_eval import require

SHA = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
BEGIN = "M1_NUMERIC_PROOF_V2_BEGIN"
END = "M1_NUMERIC_PROOF_V2_END"
MARKER = re.compile(r"M1_NUMERIC_PROOF_V([12])_(BEGIN|END)$")
ROW = re.compile(r"M1_NUMERIC_PROOF_V([12]) ([a-z0-9_]+) ([0-9a-f]{64})")
V1_KEYS = frozenset("""
pcm_input tuning_result fft_roots fft_symmetric_window fft_periodic_window
fft_first_frame fft_first_magnitude fixed_ratio_pcm fixed_hcqt_power
fixed_hcqt_log fixed_grouper_log fixed_short_bands fixed_log_input fixed_pcen
fixed_standardise math_sin_cos math_log2 math_powf64 math_atan2 math_hypot
math_hypot_ordered_candidate math_ln32 math_exp32 math_powf32 math_harmonic_powi
math_harmonic_ordered_candidate math_pcen_tail
""".split())
STAGE_CHAINS = (
    ("tuning_plan", ("tuning_grid", "tuning_tap_indices", "tuning_tap_weights")),
    ("tuning_frames", ("tuning_spectra", "tuning_salience", "tuning_peak_indices",
                       "tuning_peak_values", "tuning_circular_vectors", "tuning_accumulator",
                       "tuning_result")),
    ("pcen_240_frames", ("fixed_pcen_long_input", "fixed_pcen_exp", "fixed_pcen_mean",
                         "fixed_pcen_denom", "fixed_pcen_prelog", "fixed_pcen_long")),
)
KEYS = V1_KEYS | frozenset(key for _, chain in STAGE_CHAINS for key in chain)
VERSION_KEYS = {"1": V1_KEYS, "2": KEYS}
ALTERNATIVES = (
    ("math_hypot", "math_hypot_ordered_candidate"),
    ("math_harmonic_powi", "math_harmonic_ordered_candidate"),
)


def collect(text):
    rows = {}
    phase = 0
    version = None
    for line in text.splitlines():
        # Rust's test harness can prefix the first println with its name.
        line = line.strip()
        marker = MARKER.search(line)
        if marker:
            v, kind = marker.groups()
            if kind == "BEGIN":
                require(phase == 0, "Duplicate numeric proof start")
                phase, version = 1, v
            else:
                require(phase == 1 and v == version and marker.start() == 0,
                        "Invalid numeric proof end")
                phase = 2
        elif "M1_NUMERIC_PROOF_V" in line:
            m = ROW.fullmatch(line)
            require(phase == 1 and m is not None, "Invalid numeric proof row")
            v, key, checksum = m.groups()
            require(v == version and key in VERSION_KEYS[version] and key not in rows,
                    "Unknown, mixed-version or duplicate numeric component")
            rows[key] = checksum
    require(phase == 2 and set(rows) == VERSION_KEYS[version], "Incomplete numeric proof")
    return dict(schema="pianino-dettato-numeric-components-v"+version, components=rows,
                scope="generated-fixed-input-test-only", inference=False,
                promoted=False, release_accepted=False)


def checked(report):
    versions = {"pianino-dettato-numeric-components-v"+v: keys
                for v, keys in VERSION_KEYS.items()}
    require(report["schema"] in versions
            and report["scope"] == "generated-fixed-input-test-only"
            and report["inference"] is False and report["promoted"] is False
            and report["release_accepted"] is False, "Wrong numeric receipt")
    rows = report["components"]
    require(isinstance(rows, dict) and set(rows) == versions[report["schema"]]
            and all(isinstance(s, str) and SHA.fullmatch(s) for s in rows.values()),
            "Invalid numeric receipt components")
    return rows


def compare_stages(a, b):
    return [dict(chain=name, first_different=next((key for key in chain if a[key] != b[key]), None),
                 differing=[key for key in chain if a[key] != b[key]])
            for name, chain in STAGE_CHAINS]



def synthetic_report(report):
    require(report["schema"] == "pianino-dettato-frontend-synthetic-v1"
            and report["repeatable"] is True and report["release_accepted"] is False,
            "Wrong synthetic frontend proof")
    rows = report["reports"]
    require(isinstance(rows, list) and len(rows) == 2, "Incomplete synthetic proof")
    lookup = {(r["proof"]["source_rate"], r["proof"]["source_frames"]): r for r in rows}
    require(set(lookup) == {(16000, 272000), (44100, 88200)}, "Wrong fixed frontend cohort")
    return lookup


def compare(linux, windows, linux_synthetic, windows_synthetic):
    a, b = checked(linux), checked(windows)
    require(set(a) == set(b), "Different numeric proof versions")
    expanded = set(a) == KEYS
    inputs = ["pcm_input", "fixed_log_input"]
    if expanded:
        inputs.append("fixed_pcen_long_input")
    require(all(a[key] == b[key] for key in inputs), "Numeric inputs differ across platforms")
    same = sorted(k for k in a if a[k] == b[k])
    different = sorted(k for k in a if a[k] != b[k])
    alternatives = [dict(original=x, candidate=y,
                        original_cross_os_exact=a[x] == b[x],
                        candidate_cross_os_exact=a[y] == b[y],
                        candidate_linux_exact=a[x] == a[y],
                        candidate_windows_exact=b[x] == b[y],
                        promoted=False)
                    for x, y in ALTERNATIVES]
    left, right = synthetic_report(linux_synthetic), synthetic_report(windows_synthetic)
    contexts = [dict(rate=rate, frames=frames, **compare_frontends(left[rate, frames],
                                                                  right[rate, frames]))
                for rate, frames in sorted(left)]
    return dict(schema="pianino-dettato-numeric-review-v"+("2" if expanded else "1"),
                same_components=same, differing_components=different,
                stage_chains=compare_stages(a, b) if expanded else None,
                alternatives=alternatives, synthetic_frontend=contexts,
                inputs_exact=True, root_cause_proven=False,
                historical_gate_changed=False, production_dispatch_changed=False,
                promoted=False, release_accepted=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action", required=True)
    c = sub.add_parser("collect")
    c.add_argument("--log", type=Path, required=True)
    c.add_argument("--output", type=Path, required=True)
    r = sub.add_parser("compare")
    for key in ("linux", "windows", "output"):
        r.add_argument("--"+key, type=Path, required=True)
    r.add_argument("--commit", required=True)
    a = p.parse_args()
    if a.action == "collect":
        require(a.log.is_file() and a.log.stat().st_size <= 4*1024*1024, "Invalid numeric log")
        result = collect(a.log.read_text(encoding="utf-8"))
    else:
        require(COMMIT.fullmatch(a.commit), "Invalid expected commit")
        for folder in (a.linux, a.windows):
            require((folder/"commit.txt").read_text(encoding="utf-8-sig").strip() == a.commit,
                    "Artifacts do not share the expected exact commit")
        result = compare(read(a.linux/"dettato-numeric-components.json"),
                         read(a.windows/"dettato-numeric-components.json"),
                         read(a.linux/"dettato-frontend-synthetic.json"),
                         read(a.windows/"dettato-frontend-synthetic.json"))
        result["commit"] = a.commit
        print("M1_NUMERIC_REVIEW", json.dumps(result, separators=(",", ":"), allow_nan=False),
              flush=True)
    write_json(a.output, result)


if __name__ == "__main__":
    main()
