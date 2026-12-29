#!/usr/bin/env python3
"""Isolated interventions on the exact C34 42-component numeric cohort.

Run native, tuning pow2-only, PCEN denominator-only and existing combined
portable math on one actual generic test binary per OS. Read back the prior
C34 raw logs; native hashes must remain exact. No music, weights or inference.
"""
import argparse
import json
import os
from pathlib import Path
import re
import sys

import dettato_cpu_numeric_cohort as cohort
from dettato_eval import require

SCHEMA = "pianino-t18-cpu-math-policy-cohort-v1"
PRIOR = "edb2a6fbeab8cc4f4c711c869417a061fa42677d"
POLICIES = ("native", "tuning-pow2-only", "pcen-power-only", "portable-existing")
POLICY_ROW = re.compile(r"M1_T18_CPU_NUMERIC_POLICY ([a-z0-9-]+)")


def checked_log(text, policy):
    markers = [line for line in text.splitlines() if "M1_T18_CPU_NUMERIC_POLICY" in line]
    require(len(markers) == 1 and POLICY_ROW.fullmatch(markers[0].strip()) is not None
            and POLICY_ROW.fullmatch(markers[0].strip()).group(1) == policy,
            "Actual selected test math policy not confirmed")
    decoded = cohort.read_log(text, "portable")
    return decoded


def host(root, output, commit, osname):
    require(cohort.COMMIT.fullmatch(commit) and osname in cohort.HOSTS,
            "Invalid build identity")
    require((sys.platform.startswith("win")) == (osname == "windows"), "Wrong runner OS")
    output.mkdir(parents=True, exist_ok=False)
    neutral = dict(os.environ)
    for key in list(neutral):
        if key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER",
                   "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTFLAGS") or (
                       key.startswith("CARGO_TARGET_") and key.endswith("_RUSTFLAGS")):
            neutral.pop(key)
    neutral["RUSTFLAGS"] = ""
    require(cohort.execute(["git", "rev-parse", "HEAD"], neutral, root, 15).strip() == commit,
            "Build source commit mismatch")
    compiler = cohort.execute(["rustc", "-vV"], neutral, root, 30)
    cargo_version = cohort.execute(["cargo", "-V"], neutral, root, 30).strip()
    cohort.compiler_fields(compiler, osname)
    target = output.parent / "numeric-math-policy-build"
    command = ["cargo", "test", "--release", "--frozen", "-p", "pianino-recognition",
               "--lib", "--no-run", "--message-format=json", "--target-dir", str(target)]
    binaries = []
    for line in cohort.execute(command, neutral, root, 360).splitlines():
        row = json.loads(line)
        if (row.get("reason") == "compiler-artifact"
                and row.get("target", {}).get("name") == "pianino_recognition"
                and row.get("profile", {}).get("test") is True and row.get("executable")):
            binaries.append(Path(row["executable"]).resolve())
    require(len(binaries) == 1 and binaries[0].is_relative_to(target.resolve()),
            "Cannot identify exact native test binary")
    binary = binaries[0]
    checksum = cohort.digest_file(binary)
    receipt = dict(schema=SCHEMA, commit=commit, platform=osname, compiler=compiler,
                   cargo_version=cargo_version, flags="", binary_sha256=checksum,
                   binary_bytes=binary.stat().st_size, policies={}, inference=False,
                   production_dispatch_changed=False, release_accepted=False)
    for policy in POLICIES:
        require(cohort.digest_file(binary) == checksum, "Test binary changed before policy")
        env = dict(neutral, PIANINO_T18_CPU_NUMERIC_WITNESS="1", PIANINO_T18_CPU_NUMERIC_POLICY=policy)
        text = cohort.execute([str(binary), "numeric_cross_platform_components", "--ignored",
                               "--nocapture", "--test-threads=1"], env, root, 180)
        require(cohort.digest_file(binary) == checksum, "Test binary changed after policy")
        log = output / f"{policy}.log"
        log.write_text(text, encoding="utf-8", newline="\n")
        decoded = checked_log(text, policy)
        receipt["policies"][policy] = dict(binary_sha256=checksum,
                                            log_sha256=cohort.digest_file(log),
                                            actual_profile=decoded["profile"])
        cohort.write(output / "host.json", receipt)
    print("M1_T18_MATH_POLICY_HOST", json.dumps(receipt, sort_keys=True), flush=True)


def load_host(folder, commit, osname):
    path = folder / "host.json"
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 16384,
            "Missing policy host receipt")
    receipt = json.loads(path.read_text(encoding="utf-8"))
    require(receipt.get("schema") == SCHEMA and receipt.get("commit") == commit
            and receipt.get("platform") == osname and receipt.get("flags") == ""
            and receipt.get("inference") is False and receipt.get("production_dispatch_changed") is False
            and receipt.get("release_accepted") is False
            and cohort.SHA.fullmatch(receipt["binary_sha256"])
            and type(receipt["binary_bytes"]) is int and 0 < receipt["binary_bytes"] <= 128 * 1024**2,
            "Invalid same-binary host proof")
    compiler = cohort.compiler_fields(receipt["compiler"], osname)
    require(set(receipt["policies"]) == set(POLICIES), "Missing math policy")
    rows = {}
    for policy in POLICIES:
        entry = receipt["policies"][policy]
        require(entry["binary_sha256"] == receipt["binary_sha256"], "Policy binary substitution")
        log = folder / f"{policy}.log"
        require(log.is_file() and not log.is_symlink() and log.stat().st_size <= cohort.LOG_LIMIT
                and cohort.digest_file(log) == entry["log_sha256"], "Raw policy log mismatch")
        row = checked_log(log.read_text(encoding="utf-8"), policy)
        require(row["profile"] == entry["actual_profile"], "Actual compiled profile mismatch")
        rows[policy] = row
    require(all(row["profile"] == rows["native"]["profile"] for row in rows.values()),
            "Policies have different compiled features")
    return receipt, compiler, rows


def policy_result(native, candidate, same_linux, same_windows):
    already = set(native["differing"])
    remaining = set(candidate["differing"])
    return dict(cross_os=candidate, resolved=sorted(already - remaining),
                remaining=sorted(remaining), newly_cross_os_different=sorted(remaining - already),
                historic_exact_changed_linux=sorted(set(same_linux["differing"]) - already),
                historic_exact_changed_windows=sorted(set(same_windows["differing"]) - already),
                linux_native_to_candidate=same_linux, windows_native_to_candidate=same_windows)


def compare(linux, windows, prior_linux, prior_windows, output, commit):
    require(cohort.COMMIT.fullmatch(commit), "Invalid candidate commit")
    lh, lc, l = load_host(linux, commit, "linux")
    wh, wc, w = load_host(windows, commit, "windows")
    plh, plc, pl = cohort.load_host(prior_linux, PRIOR, "linux")
    pwh, pwc, pw = cohort.load_host(prior_windows, PRIOR, "windows")
    require(lc == plc and wc == pwc
            and lh["cargo_version"] == plh["cargo_version"] == wh["cargo_version"] == pwh["cargo_version"],
            "Toolchain differs from exact C34 reference")
    # Re-validate both historical portable/specialized native pair receipts,
    # then prove the current native policy still has the same 42 hashes.
    require(cohort.compare_pair(pl["portable"], pl["avx2-no-fma"])["exact"]
            and cohort.compare_pair(pw["portable"], pw["avx2-no-fma"])["exact"],
            "Prior native reference not same-host exact")
    reference_l = cohort.compare_pair(pl["portable"], l["native"])
    reference_w = cohort.compare_pair(pw["portable"], w["native"])
    require(reference_l["exact"] and reference_w["exact"],
            "Native policy changed C34 historical fixed-input fingerprints")
    native = cohort.compare_pair(l["native"], w["native"])
    require(len(native["differing"]) == 21, "Unexpected C34 baseline cross-OS geometry")
    candidates = {}
    for policy in POLICIES[1:]:
        candidates[policy] = policy_result(
            native, cohort.compare_pair(l[policy], w[policy]),
            cohort.compare_pair(l["native"], l[policy]),
            cohort.compare_pair(w["native"], w[policy]))
    combined = candidates["portable-existing"]
    improved = len(combined["remaining"]) < len(native["differing"]) and not combined["newly_cross_os_different"]
    result = dict(schema=SCHEMA, commit=commit, prior_commit=PRIOR, hosts={"linux": lh, "windows": wh},
                  native_exact_against_C34=True, native_cross_os=native, candidates=candidates,
                  combined_strict_cross_os_reduction=improved,
                  root_cause_real_midi_proven=False, historical_gate_changed=False,
                  production_dispatch_changed=False, admitted=False, inference=False,
                  release_accepted=False)
    cohort.write(output, result)
    print("M1_T18_MATH_POLICY_REVIEW", json.dumps(result, sort_keys=True, allow_nan=False), flush=True)
    require(improved, "Combined fixed-input candidate did not strictly reduce cross-OS drift")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest="action", required=True)
    h = sub.add_parser("host")
    for name in ("root", "output"):
        h.add_argument("--" + name, type=Path, required=True)
    h.add_argument("--commit", required=True)
    h.add_argument("--platform", choices=cohort.HOSTS, required=True)
    r = sub.add_parser("review")
    for name in ("linux", "windows", "prior-linux", "prior-windows", "output"):
        r.add_argument("--" + name, type=Path, required=True)
    r.add_argument("--commit", required=True)
    a = p.parse_args()
    if a.action == "host":
        host(a.root.resolve(), a.output.resolve(), a.commit, a.platform)
    else:
        compare(a.linux, a.windows, a.prior_linux, a.prior_windows, a.output, a.commit)


if __name__ == "__main__":
    main()
