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
BEGIN = "M1_NUMERIC_PROOF_V1_BEGIN"
END = "M1_NUMERIC_PROOF_V1_END"
ROW = re.compile(r"M1_NUMERIC_PROOF_V1 ([a-z0-9_]+) ([0-9a-f]{64})")
KEYS = frozenset("""
pcm_input tuning_result fft_roots fft_symmetric_window fft_periodic_window
fft_first_frame fft_first_magnitude fixed_ratio_pcm fixed_hcqt_power
fixed_hcqt_log fixed_grouper_log fixed_short_bands fixed_log_input fixed_pcen
fixed_standardise math_sin_cos math_log2 math_powf64 math_atan2 math_hypot
math_hypot_ordered_candidate math_ln32 math_exp32 math_powf32 math_harmonic_powi
math_harmonic_ordered_candidate math_pcen_tail
""".split())
ALTERNATIVES = (
    ("math_hypot", "math_hypot_ordered_candidate"),
    ("math_harmonic_powi", "math_harmonic_ordered_candidate"),
)


def collect(text):
    rows = {}
    phase = 0
    for line in text.splitlines():
        # Rust's test harness can prefix the first println with its name.
        if BEGIN in line:
            require(phase == 0 and line.endswith(BEGIN), "Duplicate numeric proof start")
            phase = 1
        elif END in line:
            require(phase == 1 and line.strip() == END, "Invalid numeric proof end")
            phase = 2
        elif "M1_NUMERIC_PROOF_V1 " in line:
            m = ROW.fullmatch(line.strip())
            require(phase == 1 and m is not None, "Invalid numeric proof row")
            key, checksum = m.groups()
            require(key in KEYS and key not in rows, "Unknown or duplicate numeric component")
            rows[key] = checksum
    require(phase == 2 and set(rows) == KEYS, "Incomplete numeric proof")
    return dict(schema="pianino-dettato-numeric-components-v1", components=rows,
                scope="generated-fixed-input-test-only", inference=False,
                promoted=False, release_accepted=False)


def checked(report):
    require(report["schema"] == "pianino-dettato-numeric-components-v1"
            and report["scope"] == "generated-fixed-input-test-only"
            and report["inference"] is False and report["promoted"] is False
            and report["release_accepted"] is False, "Wrong numeric receipt")
    rows = report["components"]
    require(set(rows) == KEYS and all(isinstance(s, str) and SHA.fullmatch(s)
                for s in rows.values()), "Invalid numeric receipt components")
    return rows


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
    require(a["pcm_input"] == b["pcm_input"] and a["fixed_log_input"] == b["fixed_log_input"],
            "Numeric inputs differ across platforms")
    same = sorted(k for k in KEYS if a[k] == b[k])
    different = sorted(k for k in KEYS if a[k] != b[k])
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
    return dict(schema="pianino-dettato-numeric-review-v1",
                same_components=same, differing_components=different,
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
