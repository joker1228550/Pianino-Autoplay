"""Cross-OS tuning A/B on original pinned MusicNet audio, without inference.

The WAVs are immutable mirror excerpts, not independent held-out recordings.
Derived pitch shifts are separate diagnostic controls; neither MIDI nor GM
quality is inferred here. Strict input hashes/geometry cannot be overridden.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys

PREFIX = "M1_TUNING_REAL_RECORDING "
SCHEMA = "pianino-dettato-tuning-real-v1"
CORPUS = "64001825123e2c84c56325b23f75c57c0eae6614062948715d089720b61907e7"
# Previously independently measured original source identities (not new pins).
FIXED = {
    "musicnet-2382-10206-1244126": ("a14340b3a3c055780af1867ec7756f48b569791b1713190d97223b0679dfda08", 1233920, 455),
    "musicnet-2416-10206-1242078": ("ce74cea8c56d1b38ed7b30572a376e2867e0984c4bce8dd344d46cec3a2a3e37", 1231872, 295),
    "musicnet-2628-10718-1249246": ("1c95c433cba47e4ead7719871c3875fc83c02e728efca665026eb4d2c9fdb45e", 1238528, 408),
}
KINDS = (("original", 16000, False), ("derived-15750", 15750, True),
         ("derived-16250", 16250, True))
SHA = re.compile(r"[0-9a-f]{64}\Z")
COMMIT = re.compile(r"[0-9a-f]{40}\Z")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def digest(path):
    sha = hashlib.sha256()
    with Path(path).open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            sha.update(chunk)
    return sha.hexdigest()


def read(path):
    path = Path(path)
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 1024 * 1024,
            "Missing, oversized or linked evidence")
    return json.loads(path.read_text(encoding="utf-8"))


def h(value):
    return type(value) is str and bool(SHA.fullmatch(value))


def f64(s):
    require(type(s) is str and bool(re.fullmatch(r"[0-9a-f]{16}", s)), "Invalid tuning bits")
    value = struct.unpack(">d", bytes.fromhex(s))[0]
    require(math.isfinite(value), "Nonfinite tuning")
    return value


def tuning(row, frames, pcm_sha):
    require(set(row) == {"tuning_bits", "retuned_frames", "retuned_pcm"}
            and isinstance(row["tuning_bits"], list) and len(row["tuning_bits"]) == 4
            and h(row["retuned_pcm"]), "Invalid tuning result receipt")
    c, strength, shift, ratio = map(f64, row["tuning_bits"])
    require(-50 <= c <= 50 and 0 <= strength <= 1 and .9 <= ratio <= 1.1,
            "Invalid tuning estimate")
    expected_shift = -c if abs(c) >= 10 and strength >= .12 else 0.
    require(shift == expected_shift and math.isclose(ratio, 2 ** (shift / 1200), rel_tol=1e-14),
            "Contradictory tuning decision")
    require(type(row["retuned_frames"]) is int and
            row["retuned_frames"] == round(frames / ratio), "Changed source clock")
    if ratio == 1:
        require(row["retuned_pcm"] == pcm_sha and row["retuned_frames"] == frames,
                "Inactive tuning changed PCM")
    return ratio != 1


def checked(record, name):
    expected, frames, _ = FIXED[name]
    require(set(record) == {"schema", "source_sha256", "rate", "frames", "window_seconds",
                             "windows", "source_original", "derived_controls_distinct", "inference",
                             "midi_identity_verified", "production_dispatch_changed", "promoted",
                             "release_accepted"} and record["schema"] == SCHEMA
            and record["source_sha256"] == expected and record["rate"] == 44100
            and record["frames"] == frames and record["window_seconds"] == 8
            and record["source_original"] is True and record["derived_controls_distinct"] is True
            and all(record[k] is False for k in ("inference", "midi_identity_verified",
                                                  "production_dispatch_changed", "promoted",
                                                  "release_accepted")), "Wrong original recording or scope")
    windows = record["windows"]
    require(type(windows) is list and len(windows) == 3, "Incomplete original source windows")
    for window, start in zip(windows, (0, 441000, frames - 8 * 44100)):
        require(set(window) == {"start_frame", "end_frame", "source_pcm", "mono_pcm",
                                "mono_frames", "cases"}
                and window["start_frame"] == start
                and window["end_frame"] == start + 8 * 44100
                and h(window["source_pcm"]) and h(window["mono_pcm"])
                and window["mono_frames"] == 128000,
                "Wrong source window or unmodified PCM")
        cases = window["cases"]
        require(type(cases) is list and len(cases) == 3, "Missing tuning variant")
        for case, (kind, target, derived) in zip(cases, KINDS):
            count = round(128000 * target / 16000)
            require(set(case) == {"kind", "derived", "target_rate", "frames", "pcm",
                                  "native", "portable", "repeatable"}
                    and (case["kind"], case["derived"], case["target_rate"], case["frames"])
                    == (kind, derived, target, count) and h(case["pcm"])
                    and case["repeatable"] is True, "Wrong derived tuning control geometry")
            if not derived:
                require(case["pcm"] == window["mono_pcm"], "Original source was changed")
            for key in ("native", "portable"):
                tuning(case[key], count, case["pcm"])
    return windows


def collect(log, name):
    matches = [line.split(PREFIX, 1)[1] for line in log.splitlines() if PREFIX in line]
    require(len(matches) == 1, "Missing or duplicate tuning measurement")
    record = json.loads(matches[0])
    checked(record, name)
    return record


def source_corpus(work):
    work = Path(work)
    corpus = work / "evidence" / "corpus.json"
    require(digest(corpus) == CORPUS, "Pinned corpus JSON changed")
    proof = read(work / "evidence" / "musicnet-mirror-proof.json")
    require(proof["schema"] == "pianino-dettato-musicnet-mirror-v1"
            and proof["source_proof"]["corpus_json_sha256"] == CORPUS
            and proof["official_archive_equivalence_verified"] is False
            and proof["heldout_confirmed"] is False and proof["release_accepted"] is False,
            "Unverified or incorrectly promoted MusicNet mirror")
    rows = read(corpus)
    require(type(rows) is list and len(rows) == 3
            and {c["id"] for c in rows} == set(FIXED), "Incomplete original-source cohort")
    for case in rows:
        name = case["id"]
        source, frames, truth = FIXED[name]
        path = work / "corpus" / case["file"]
        require(case["file"] == name + ".wav" and path.is_file() and not path.is_symlink()
                and case["source_sha256"] == source and digest(path) == source
                and case["rate"] == 44100 and case["seconds"] == frames / 44100
                and case["kind"] == "recorded" and case["dataset"] == "musicnet"
                and len(case["truth"]) == truth and case["velocity_truth"] == "not-annotated",
                "Changed original source, metadata or annotations: " + name)
    return rows


def run(work, rust, output, commit):
    require(bool(COMMIT.fullmatch(commit)), "Expected full commit")
    require(not output.exists(), "Cannot overwrite completed measurements")
    sources = source_corpus(work)
    platform = "windows" if sys.platform == "win32" else "linux"
    results = []
    for case in sorted(sources, key=lambda c: c["id"]):
        name, expected = case["id"], case["source_sha256"]
        wav = (work / "corpus" / case["file"]).resolve(strict=True)
        env = dict(os.environ, PIANINO_TUNING_REAL_WAV=str(wav),
                   PIANINO_TUNING_REAL_SHA256=expected)
        cmd = ["cargo", "test", "--release", "--frozen", "-p", "pianino-recognition", "--lib",
               "measured_original_recording_tuning", "--", "--ignored", "--nocapture"]
        proc = subprocess.run(cmd, cwd=rust, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, timeout=900, check=False)
        require(proc.returncode == 0, f"Native {name} test failed: {proc.stdout[-4000:]}")
        result = collect(proc.stdout, name)
        require(digest(wav) == expected, "Original recording mutated after study")
        results.append(dict(case=name, receipt=result))
        print("M1_TUNING_REAL_CASE", name, len(result["windows"]), "windows", flush=True)
    report = dict(schema="pianino-dettato-tuning-real-platform-v1", platform=platform,
                  commit=commit, corpus_sha256=CORPUS, complete=True, recordings=results,
                  raw_audio_retained=False, original_audio_unchanged=True,
                  midi_identity_verified=False, heldout_confirmed=False,
                  production_dispatch_changed=False, promoted=False, release_accepted=False)
    require(not output.exists(), "Result already exists")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + "\n",
                      encoding="utf-8")


def checked_platform(report, platform):
    require(report["schema"] == "pianino-dettato-tuning-real-platform-v1"
            and report["platform"] == platform and bool(COMMIT.fullmatch(report["commit"]))
            and report["corpus_sha256"] == CORPUS and report["complete"] is True
            and report["raw_audio_retained"] is False
            and report["original_audio_unchanged"] is True
            and all(report[k] is False for k in ("midi_identity_verified", "heldout_confirmed",
                                                  "production_dispatch_changed", "promoted",
                                                  "release_accepted")), "Invalid complete tuning audit")
    rows = report["recordings"]
    require(type(rows) is list and len(rows) == 3
            and [r["case"] for r in rows] == sorted(FIXED), "Missing recording in platform receipt")
    for row in rows:
        checked(row["receipt"], row["case"])
    return rows


def review(linux, windows):
    left, right = checked_platform(linux, "linux"), checked_platform(windows, "windows")
    require(linux["commit"] == windows["commit"], "Different source commit across OS")
    rows = []
    for l, w in zip(left, right):
        for n, (a, b) in enumerate(zip(l["receipt"]["windows"], w["receipt"]["windows"])):
            require(a["source_pcm"] == b["source_pcm"], "Original source frames differ across OS")
            mono_exact = a["mono_pcm"] == b["mono_pcm"]
            for x, y in zip(a["cases"], b["cases"]):
                same_input = x["pcm"] == y["pcm"] and mono_exact
                portable_bits = x["portable"]["tuning_bits"] == y["portable"]["tuning_bits"]
                portable_pcm = (x["portable"]["retuned_frames"] == y["portable"]["retuned_frames"]
                                and x["portable"]["retuned_pcm"] == y["portable"]["retuned_pcm"])
                native_bits = x["native"]["tuning_bits"] == y["native"]["tuning_bits"]
                native_pcm = (x["native"]["retuned_frames"] == y["native"]["retuned_frames"]
                              and x["native"]["retuned_pcm"] == y["native"]["retuned_pcm"])
                def active(c):
                    return f64(c["tuning_bits"][3]) != 1.
                rows.append(dict(case=l["case"], window=n, kind=x["kind"], derived=x["derived"],
                                 original_source_exact=True, mono_exact=mono_exact,
                                 input_exact=same_input, portable_bits_exact=same_input and portable_bits,
                                 portable_pcm_exact=same_input and portable_pcm,
                                 native_bits_exact=same_input and native_bits,
                                 native_pcm_exact=same_input and native_pcm,
                                 active_portable_linux=active(x["portable"]),
                                 active_portable_windows=active(y["portable"]),
                                 candidate_native_same_decision=(active(x["native"]) == active(x["portable"])
                                                               and (active(y["native"]) == active(y["portable"])))))
    require(len(rows) == 27, "Incomplete original and detuned-cohort comparison")
    exact = all(r["portable_bits_exact"] and r["portable_pcm_exact"] for r in rows)
    return dict(schema="pianino-dettato-tuning-real-review-v1", commit=linux["commit"],
                corpus_sha256=CORPUS, recordings=3, original_windows=9, derived_controls=18,
                cases=rows, portable_all_exact=exact,
                active_derived_controls=sum(r["active_portable_linux"] and
                                            r["active_portable_windows"] for r in rows if r["derived"]),
                candidate_for_further_validation=exact and all(r["candidate_native_same_decision"] for r in rows),
                actual_music_quality_verified=False, historical_midi_verified=False,
                heldout_confirmed=False, production_dispatch_changed=False,
                promoted=False, release_accepted=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    actions = p.add_subparsers(dest="action", required=True)
    r = actions.add_parser("run")
    r.add_argument("--work", type=Path, required=True)
    r.add_argument("--rust", type=Path, required=True)
    r.add_argument("--output", type=Path, required=True)
    r.add_argument("--commit", required=True)
    c = actions.add_parser("review")
    c.add_argument("--linux", type=Path, required=True)
    c.add_argument("--windows", type=Path, required=True)
    c.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    if args.action == "run":
        run(args.work, args.rust, args.output, args.commit)
    else:
        require(not args.output.exists(), "Do not replace an earlier review")
        result = review(read(args.linux), read(args.windows))
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2,
                                          allow_nan=False) + "\n", encoding="utf-8")
        print("M1_TUNING_REAL_REVIEW", json.dumps({k: v for k, v in result.items() if k != "cases"},
                                                    allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
