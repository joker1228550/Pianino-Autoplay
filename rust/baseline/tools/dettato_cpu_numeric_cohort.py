#!/usr/bin/env python3
"""Bounded same-host AVX2 comparison and separate cross-OS numeric evidence.

Test binaries only; no models, song files, MIDI, worker dispatch or admission.
Every float witness is a *complete* bounded array tied to its V2 component hash.
An equality result is not production parity, and any drift is never tolerated.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

from dettato_numeric_review import collect, KEYS, compare_stages
from dettato_eval import require

SCHEMA = "pianino-t18-cpu-numeric-cohort-v1"
FLAGS = {"portable": "", "avx2-no-fma": "-C target-feature=+avx2,-fma"}
HOSTS = {"linux": "x86_64-unknown-linux-gnu", "windows": "x86_64-pc-windows-msvc"}
SHA = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
PROFILE = re.compile(r"M1_T18_CPU_NUMERIC_PROFILE arch=(\S+) avx=(true|false) "
                     r"avx2=(true|false) fma=(true|false) runtime_avx2=(true|false)")
BITS = re.compile(r"M1_T18_CPU_NUMERIC_BITS ([a-z0-9_]+) (f32|f64) (\d+) (\d+) ([0-9a-f]+)")
LIMIT = 16_384
LOG_LIMIT = 4 * 1024 * 1024
INPUTS = ("pcm_input", "fixed_log_input", "fixed_pcen_long_input")
WITNESSES = {
    "tuning_result": "f64", "fft_first_magnitude": "f32",
    "fixed_log_input": "f32", "fixed_pcen": "f32", "fixed_standardise": "f32",
    "math_ln32": "f32", "math_exp32": "f32", "math_powf32": "f32",
    "math_harmonic_powi": "f32", "math_harmonic_ordered_candidate": "f32",
    "math_sin_cos": "f64", "math_log2": "f64", "math_powf64": "f64", "math_atan2": "f64",
    "math_hypot": "f64", "math_hypot_ordered_candidate": "f64", "math_pcen_tail": "f64",
}


def digest_file(path):
    require(path.is_file() and not path.is_symlink(), "Invalid evidence file")
    h = sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def bit_digest(kind, bits):
    size = 4 if kind == "f32" else 8
    raw = b"".join(b.to_bytes(size, "little") for b in bits)
    if kind == "f64":
        return sha256(raw).hexdigest()
    # Exact Rust checkpoint::pcm_digest domain and block geometry.
    chain = b"PNDT-PCM-F32LE-65536-1" + len(bits).to_bytes(8, "little")
    chain += b"".join(sha256(raw[i:i + 65536 * 4]).digest()
                      for i in range(0, len(raw), 65536 * 4))
    return sha256(chain).hexdigest()


def floating(kind, bits):
    size, code = (4, "<f") if kind == "f32" else (8, "<d")
    value, = struct.unpack(code, bits.to_bytes(size, "little"))
    require(math.isfinite(value), "Non-finite float witness")
    return value


def profile_expected(profile, target):
    arch, avx, avx2, fma, runtime = profile
    require(arch == "x86_64" and fma == "false", "Wrong binary feature profile")
    if target == "portable":
        require(avx == avx2 == "false", "Portable test was compiled with AVX")
    else:
        require(avx == avx2 == runtime == "true", "AVX2 no-FMA profile or capability missing")
    return runtime == "true"


def read_log(text, target):
    require(len(text.encode("utf-8")) <= LOG_LIMIT, "Numeric log exceeds limit")
    require(target in FLAGS, "Unknown CPU target")
    numeric = collect(text)
    components = numeric["components"]
    require(set(components) == KEYS, "Four-way cohort requires V2")
    profiles = []
    values = {}
    lengths = {}
    for line in text.splitlines():
        if "M1_T18_CPU_NUMERIC_PROFILE" in line:
            # The native test harness may prefix the first println with
            # precisely this test's name, as in the existing V2 collector.
            line = line.strip()
            start = line.index("M1_T18_CPU_NUMERIC_PROFILE")
            prefix = line[:start]
            require(not prefix or re.fullmatch(r"test [a-z_:]+numeric_cross_platform_components \.\.\. ", prefix),
                    "Unexpected CPU profile prefix")
            match = PROFILE.fullmatch(line[start:])
            require(match is not None, "Invalid CPU profile row")
            profiles.append(match.groups())
        elif "M1_T18_CPU_NUMERIC_BITS" in line:
            match = BITS.fullmatch(line.strip())
            require(match is not None, "Malformed float witness")
            key, kind, total, offset, encoded = match.groups()
            require(WITNESSES.get(key) == kind, "Unexpected witness")
            total, offset = int(total), int(offset)
            width = 8 if kind == "f32" else 16
            require(0 < total <= LIMIT and len(encoded) % width == 0
                    and 0 < len(encoded) // width <= 128, "Wrong witness geometry")
            bits = values.setdefault(key, [])
            require(lengths.setdefault(key, total) == total and len(bits) == offset
                    and offset % 128 == 0 and len(encoded) // width == min(128, total - offset),
                    "Missing, repeated or reordered witness chunk")
            bits.extend(int(encoded[i:i + width], 16) for i in range(0, len(encoded), width))
    require(len(profiles) == 1, "Expected exactly one actual compiled CPU profile")
    runtime = profile_expected(profiles[0], target)
    require(set(values) == set(WITNESSES), "Incomplete float witness cohort")
    for key, bits in values.items():
        kind = WITNESSES[key]
        require(len(bits) == lengths[key] and bit_digest(kind, bits) == components[key],
                "Witness bytes do not reproduce component digest: " + key)
        for value in bits:
            floating(kind, value)
    require(re.search(r"test result: ok\. 1 passed; 0 failed;", text) is not None,
            "Expected one successful native numeric test")
    return dict(components=components, bits=values, profile=list(profiles[0]), runtime_avx2=runtime)


def ordered(bits, width):
    sign = 1 << (width - 1)
    return (~bits & ((1 << width) - 1)) if bits & sign else bits | sign


def float_difference(kind, left, right):
    require(len(left) == len(right), "Float witness array geometry changed")
    width = 32 if kind == "f32" else 64
    count, max_ulp, max_abs, first = 0, 0, 0., None
    for index, (a, b) in enumerate(zip(left, right)):
        if a == b:
            continue
        count += 1
        ulp = abs(ordered(a, width) - ordered(b, width))
        av, bv = floating(kind, a), floating(kind, b)
        if first is None:
            first = dict(index=index, left_bits=f"{a:0{width // 4}x}",
                         right_bits=f"{b:0{width // 4}x}", left=av, right=bv, ulp=ulp)
        max_ulp = max(max_ulp, ulp)
        max_abs = max(max_abs, abs(av - bv))
    require(math.isfinite(max_abs), "Float difference exceeds finite range")
    return dict(kind=kind, samples=len(left), different=count, max_ulp=max_ulp,
                max_abs=max_abs, first=first)


def compare_pair(left, right):
    a, b = left["components"], right["components"]
    require(all(a[k] == b[k] for k in INPUTS), "Fixed input digests differ")
    differing = sorted(k for k in KEYS if a[k] != b[k])
    bounded = {key: float_difference(kind, left["bits"][key], right["bits"][key])
               for key, kind in WITNESSES.items()}
    require(all((key in differing) == bool(row["different"]) for key, row in bounded.items()),
            "Float witness does not agree with digest comparison")
    return dict(exact=not differing, differing=differing, stages=compare_stages(a, b),
                witness_differences={k: v for k, v in bounded.items() if v["different"]},
                witnessed_components=sorted(WITNESSES),
                hash_only_differences=sorted(set(differing) - set(WITNESSES)))


def classify(values):
    lp, la, wp, wa = values
    if lp == la == wp == wa:
        return "all_exact"
    if lp == la and wp == wa:
        return "os_split"
    if lp == wp and la == wa:
        return "target_split"
    return "interaction"


def compiler_fields(text, osname):
    fields = dict(row.split(": ", 1) for row in text.splitlines() if ": " in row)
    require(fields.get("host") == HOSTS[osname]
            and COMMIT.fullmatch(fields.get("commit-hash", "")) is not None
            and fields.get("release") and fields.get("LLVM version"), "Invalid rustc provenance")
    return {key: fields[key] for key in ("host", "commit-hash", "release", "LLVM version")}


def write(path, value):
    path.write_text(json.dumps(value, sort_keys=True, allow_nan=False, indent=2) + "\n",
                    encoding="utf-8")


def execute(command, env, cwd, timeout):
    result = subprocess.run(command, cwd=cwd, env=env, capture_output=True,
                            encoding="utf-8", errors="strict", timeout=timeout)
    require(result.returncode == 0, f"Command failed: {command[0]}\n{result.stderr[-8000:]}"
            f"\n{result.stdout[-8000:]}")
    return result.stdout


def host_run(root, output, commit, osname):
    require(COMMIT.fullmatch(commit) and osname in HOSTS, "Invalid cohort identity")
    require((sys.platform.startswith("win")) == (osname == "windows"),
            "Wrong runtime operating system")
    output.mkdir(parents=True, exist_ok=False)
    neutral = dict(os.environ)
    for name in list(neutral):
        if name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER",
                    "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTFLAGS") or (
                        name.startswith("CARGO_TARGET_") and name.endswith("_RUSTFLAGS")):
            neutral.pop(name)
    require(execute(["git", "rev-parse", "HEAD"], neutral, root, 15).strip() == commit,
            "Build source commit mismatch")
    compiler = execute(["rustc", "-vV"], neutral, root, 30)
    cargo_version = execute(["cargo", "-V"], neutral, root, 30).strip()
    compiler_fields(compiler, osname)
    receipt = dict(schema=SCHEMA, commit=commit, platform=osname, compiler=compiler,
                   cargo_version=cargo_version, profiles={}, inference=False,
                   production_dispatch_changed=False, release_accepted=False)
    for target, flags in FLAGS.items():
        env = dict(neutral, RUSTFLAGS=flags, PIANINO_T18_CPU_NUMERIC_WITNESS="1")
        build = output.parent / f"numeric-build-{target}"
        command = ["cargo", "test", "--release", "--frozen", "-p", "pianino-recognition",
                   "--lib", "--no-run", "--message-format=json", "--target-dir", str(build)]
        stream = execute(command, env, root, 360)
        candidates = []
        for line in stream.splitlines():
            row = json.loads(line)
            if (row.get("reason") == "compiler-artifact"
                    and row.get("target", {}).get("name") == "pianino_recognition"
                    and row.get("profile", {}).get("test") is True and row.get("executable")):
                candidates.append(Path(row["executable"]).resolve())
        require(len(candidates) == 1 and candidates[0].is_relative_to(build.resolve()),
                "Cannot identify the exact native test binary")
        binary = candidates[0]
        before = digest_file(binary)
        text = execute([str(binary), "numeric_cross_platform_components", "--ignored",
                        "--nocapture", "--test-threads=1"], env, root, 180)
        require(digest_file(binary) == before, "Executed test binary changed")
        log = output / f"{target}.log"
        log.write_text(text, encoding="utf-8", newline="\n")
        report = read_log(text, target)
        receipt["profiles"][target] = dict(flags=flags, binary_sha256=before,
                                            binary_bytes=binary.stat().st_size,
                                            log_sha256=digest_file(log),
                                            actual_profile=report["profile"])
        write(output / "host.json", receipt)
        # The generic test is the actual runtime CPU probe. Do not even
        # build or start the specialized binary before capability is proven.
        require(report["runtime_avx2"], "Runner lacks AVX2: specialized test not admitted")
    require(receipt["profiles"]["portable"]["binary_sha256"] !=
            receipt["profiles"]["avx2-no-fma"]["binary_sha256"], "Binary identities collapsed")
    print("M1_T18_CPU_NUMERIC_HOST", json.dumps(receipt, sort_keys=True), flush=True)


def load_host(folder, commit, osname):
    path = folder / "host.json"
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 16_384,
            "Missing or oversized host receipt")
    host = json.loads(path.read_text(encoding="utf-8"))
    require(host.get("schema") == SCHEMA and host.get("commit") == commit
            and host.get("platform") == osname and host.get("inference") is False
            and host.get("production_dispatch_changed") is False and host.get("release_accepted") is False,
            "Wrong host receipt")
    compiler = compiler_fields(host["compiler"], osname)
    require(isinstance(host.get("cargo_version"), str) and host["cargo_version"].startswith("cargo "),
            "Missing cargo version")
    profiles = host["profiles"]
    require(set(profiles) == set(FLAGS), "Missing specialized or portable profile")
    rows = {}
    for target, flags in FLAGS.items():
        profile = profiles[target]
        require(set(profile) == {"flags", "binary_sha256", "binary_bytes", "log_sha256", "actual_profile"}
                and profile["flags"] == flags and SHA.fullmatch(profile["binary_sha256"])
                and type(profile["binary_bytes"]) is int and 0 < profile["binary_bytes"] <= 128 * 1024**2,
                "Invalid exact binary identity or build flags")
        log = folder / f"{target}.log"
        require(log.is_file() and not log.is_symlink() and log.stat().st_size <= LOG_LIMIT
                and digest_file(log) == profile["log_sha256"], "Raw log identity mismatch")
        row = read_log(log.read_text(encoding="utf-8"), target)
        require(row["profile"] == profile["actual_profile"] and row["runtime_avx2"],
                "Compiled/runtime CPU profile mismatch")
        rows[target] = row
    require(profiles["portable"]["binary_sha256"] != profiles["avx2-no-fma"]["binary_sha256"],
            "Duplicate worker identity")
    return host, compiler, rows


def review(linux, windows, output, commit):
    require(COMMIT.fullmatch(commit), "Invalid cohort commit")
    lh, lc, l = load_host(linux, commit, "linux")
    wh, wc, w = load_host(windows, commit, "windows")
    require(all(lc[k] == wc[k] for k in ("commit-hash", "release", "LLVM version")),
            "Different actual rustc versions")
    require(lh["cargo_version"] == wh["cargo_version"], "Different cargo versions")
    lp, la = l["portable"], l["avx2-no-fma"]
    wp, wa = w["portable"], w["avx2-no-fma"]
    pairs = dict(linux_same_host=compare_pair(lp, la), windows_same_host=compare_pair(wp, wa),
                 cross_os_portable=compare_pair(lp, wp), cross_os_specialized=compare_pair(la, wa))
    classes = {k: classify([row["components"][k] for row in (lp, la, wp, wa)]) for k in sorted(KEYS)}
    numeric_exact = pairs["linux_same_host"]["exact"] and pairs["windows_same_host"]["exact"]
    result = dict(schema=SCHEMA, commit=commit, hosts={"linux": lh, "windows": wh},
                  pairs=pairs, classification=classes, same_host_numeric_exact=numeric_exact,
                  blocked_reasons=([] if numeric_exact else ["same_host_fixed_input_numeric_drift"])
                  + ["isolated_numeric_diagnostic_is_not_real_music_parity",
                     "historical_real_midi_and_full_quality_gate_not_revalidated",
                     "production_worker_admission_not_authorized"],
                  root_cause_proven=False, historical_gate_changed=False,
                  production_dispatch_changed=False, admitted=False,
                  inference=False, release_accepted=False)
    write(output, result)
    print("M1_T18_CPU_NUMERIC_REVIEW", json.dumps(result, sort_keys=True, allow_nan=False), flush=True)
    require(numeric_exact, "Same-host fixed-input numeric divergence; candidate remains blocked")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    host = sub.add_parser("host")
    for key in ("root", "output"):
        host.add_argument("--" + key, type=Path, required=True)
    host.add_argument("--platform", choices=HOSTS, required=True)
    host.add_argument("--commit", required=True)
    aggregate = sub.add_parser("review")
    for key in ("linux", "windows", "output"):
        aggregate.add_argument("--" + key, type=Path, required=True)
    aggregate.add_argument("--commit", required=True)
    a = parser.parse_args()
    if a.action == "host":
        host_run(a.root.resolve(), a.output.resolve(), a.commit, a.platform)
    else:
        review(a.linux, a.windows, a.output, a.commit)


if __name__ == "__main__":
    main()
