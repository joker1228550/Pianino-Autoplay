"""Whole CC0 author track acquisition proof only. Never infer MIDI or upload audio."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time

BASE = "c93ead567b7360d22d45aea4da3d1199ad59de94"
SOURCE = "89df769243d461f2d7b1928cc728b744a6946131"
EXPECTED_NATIVE_FRAMES = 6045168
EXPECTED_NATIVE_PCM = "8466af12ecb31f932f6d2e9401e30511c945473a7664bc1be4c04c235832419d"
URL = "https://raw.githubusercontent.com/carf-coder/keynata-commons/v1.0.0/release/tracks/rock_standard_10001/rock_standard_10001.mp3"
SIZE = 2806765
SHA = "ee72aba0c12284fd6b93c2c947ad4e012540330abcaf24375ea07ee2ca89052c"
AUTHOR_METADATA_BLOB = "96bb31d99970db753802eabbef54fdb5318a2378"
OPTIONS = "PNRO1:dettato-native:pinned-config:1:2"
REFERENCE_FRAMES = 6044032  # independent FFmpeg PCM16 readback of the exact same MP3
RATE = 44100
CHANNELS = 2


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def hash_file(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def fields(lines):
    pairs = [line.split("=", 1) for line in lines]
    require(all(len(pair) == 2 for pair in pairs), "Invalid native receipt field")
    result = dict(pairs)
    require(len(result) == len(pairs), "Duplicate native receipt field")
    return result


def cmd(exe, *args):
    process = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=240)
    require(process.returncode == 0, "Native command refused: " + process.stderr.decode("utf-8", "replace")[-500:])
    return process.stdout.decode("utf-8")


def private_download(exe, queue, target, packet):
    started = time.monotonic()
    # Keep stdin open until native process exits; EOF is cancellation.
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        with subprocess.Popen(
            [str(exe), "--recognition-link-download-stdin-info", str(queue), str(target)],
            stdin=subprocess.PIPE, stdout=out, stderr=err,
        ) as process:
            try:
                process.stdin.write(packet)
                process.stdin.flush()
                process.wait(timeout=660)
                out.seek(0)
                err.seek(0)
                return (process.returncode, out.read().decode("utf-8", "replace"),
                        err.read().decode("utf-8", "replace"), round(time.monotonic() - started, 3))
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait(timeout=10)


def tree_snapshot(root):
    return {p.relative_to(root).as_posix(): ("dir" if p.is_dir() else (p.stat().st_size, hash_file(p)))
            for p in root.rglob("*")}


def verify_download(text):
    lines = text.splitlines()
    require(len(lines) == 13 and lines[6] == "PIANINO-DOWNLOADED-SOURCE-INFO-1",
            "Native private source receipt shape changed")
    receipt = fields(lines[:6])
    require(receipt == dict(status="downloaded", format="mp3", bytes=str(SIZE), sha256=SHA,
                            readback="verified", activation="none"), "Native download identity differs")
    info = fields(lines[7:])
    require(set(info) == {"source.bytes", "source.sha256", "source.rate", "source.channels",
                          "source.frames", "activation"}, "Native source geometry fields differ")
    require(info["source.bytes"] == str(SIZE) and info["source.sha256"] == SHA
            and info["activation"] == "none", "Native source geometry is not byte-bound")
    rate, channels, frames = [int(info[k]) for k in ("source.rate", "source.channels", "source.frames")]
    require(rate == RATE and channels == CHANNELS and 0 < frames <= 1800 * rate,
            "Native source geometry invalid or rate/channels differ")
    return rate, channels, frames


def verify_progress(stderr):
    progress = stderr.splitlines()
    receives, phases = [], []
    for line in progress:
        if line.startswith("link-progress=receive;"):
            require(not phases, "Receive after validation/publish")
            match = re.fullmatch(r"link-progress=receive;bytes=(\d+);total=(\d+|unknown)", line)
            require(match is not None, "Invalid native progress")
            count = int(match[1])
            require(0 <= count <= SIZE and (not receives or count > receives[-1]),
                    "Nonmonotonic native progress")
            require(match[2] == "unknown" or int(match[2]) == SIZE, "Wrong native transfer total")
            receives.append(count)
        elif line in (f"link-progress=validate;bytes={SIZE}", f"link-progress=publish;bytes={SIZE}"):
            phases.append(line.split("=")[1].split(";")[0])
        else:
            raise ValueError("Unexpected native success stderr")
    require(len(receives) >= 2 and receives[-1] == SIZE and phases == ["validate", "publish"],
            "Native full receive/validate/publish progress incomplete")
    return dict(receive_events=len(receives), first_receive_bytes=receives[0],
                final_receive_bytes=receives[-1], validate_then_publish=True)


def verify_plan(exe, queue, target, geometry):
    text = cmd(exe, "--recognition-options-plan", queue, target, "0", "end", OPTIONS)
    lines = text.splitlines()
    require(lines[0] == "PIANINO-RECOGNITION-ADD-PLAN-4", "Wrong native plan version")
    item = fields(lines[1:])
    rate, channels, frames = geometry
    expected = {"source.bytes": str(SIZE), "source.sha256": SHA, "source.rate": str(rate),
                "source.channels": str(channels), "source.frames": str(frames),
                "source.codec": "mp3", "selection": "decoded-frames",
                "selection.start-us": "0", "selection.end-us": "end",
                "selection.first-frame": "0", "selection.end-frame": str(frames),
                "engine": "dettato-native", "options": OPTIONS, "writes": "none"}
    require(all(item.get(k) == v for k, v in expected.items()), "Full native plan does not bind source geometry/options")
    require(lines[-1].startswith("plan.sha256=") and
            item["plan.sha256"] == digest(("\n".join(lines[:-1]) + "\n").encode("ascii")),
            "Plan digest differs")
    require(re.fullmatch(r"[0-9a-f]{64}", item["input.sha256"]) is not None
            and int(item["input.bytes"]) > 0 and int(item["samples"]) > 0,
            "Invalid planned decoded input identity")
    return {k: item[k] for k in ("source.decoder", "input.bytes", "input.sha256",
                                "samples", "plan.sha256", "selection.first-frame",
                                "selection.end-frame", "writes")}


def independent_decoder(target):
    """Optional second, local decoder. No network, no audio output on disk."""
    ffprobe, ffmpeg = shutil.which("ffprobe"), shutil.which("ffmpeg")
    if not (ffprobe and ffmpeg):
        return dict(runner_decoder_available=False, prior_exact_source_ffmpeg_frames=REFERENCE_FRAMES)
    raw = subprocess.check_output([ffprobe, "-v", "error", "-select_streams", "a:0",
                                  "-show_entries", "stream=codec_name,sample_rate,channels,duration,start_time",
                                  "-of", "json", str(target)], timeout=30)
    stream = json.loads(raw)["streams"][0]
    require(stream["codec_name"] == "mp3" and int(stream["sample_rate"]) == RATE
            and int(stream["channels"]) == CHANNELS, "Independent decoder stream geometry differs")
    with tempfile.TemporaryFile() as err:
        with subprocess.Popen([ffmpeg, "-nostdin", "-v", "error", "-i", str(target), "-map", "0:a:0",
                               "-f", "s16le", "-acodec", "pcm_s16le", "pipe:1"],
                              stdout=subprocess.PIPE, stderr=err) as proc:
            count = 0
            pcm_hash = hashlib.sha256()
            try:
                while chunk := proc.stdout.read(256 * 1024):
                    count += len(chunk)
                    require(count <= 1800 * RATE * CHANNELS * 2, "Independent decoded output exceeds bound")
                    pcm_hash.update(chunk)
                proc.wait(timeout=60)
                require(proc.returncode == 0 and count % (CHANNELS * 2) == 0,
                        "Independent decoder incomplete")
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=10)
    frames = count // (CHANNELS * 2)
    require(frames == REFERENCE_FRAMES, "Independent FFmpeg frame count differs from prior exact-file readback")
    return dict(runner_decoder_available=True, rate=RATE, channels=CHANNELS, frames=frames,
                pcm16_bytes=count, pcm16_sha256=pcm_hash.hexdigest(),
                container_duration=stream.get("duration"), encoder_start=stream.get("start_time"),
                version=subprocess.check_output([ffmpeg, "-version"], text=True, timeout=10).splitlines()[0])


def native_early_drop(target, build_json):
    messages = [json.loads(line) for line in build_json.read_text(encoding="utf-8").splitlines()
                if line.startswith("{")]
    executables = {row["executable"] for row in messages
                   if row.get("reason") == "compiler-artifact" and row.get("executable")
                   and row.get("profile", {}).get("test") is True
                   and row.get("target", {}).get("name") == "pianino_output"}
    require(len(executables) == 1, "Native output test executable not uniquely bound")
    executable = Path(executables.pop()).resolve()
    env = dict(os.environ, PIANINO_MF_EARLY_DROP_SOURCE=str(target))
    result = subprocess.run([str(executable),
                             "wasapi::media::native::tests::native_oversized_partial_drop_releases_before_runtime",
                             "--exact", "--ignored", "--nocapture"], env=env,
                            capture_output=True, timeout=180)
    logs = (result.stdout + result.stderr).decode("utf-8", "replace")
    require(result.returncode == 0 and "1 passed; 0 failed" in logs,
            "Native early-drop regression failed: " + logs[-500:])
    matches = re.findall(r"mf-early-drop:frames_before=(\d+);remaining_bytes=(\d+);retained_buffers=(\d+);reopen_prefix_frames=(\d+);prefix_bit_exact=true", logs)
    require(len(matches) == 1 and all(int(v) > 0 for v in matches[0]),
            "No actual retained oversized buffer early-drop witness")
    before, remaining, buffers, prefix = map(int, matches[0])
    return dict(test_executable_sha256=hash_file(executable), frames_before_drop=before,
                remaining_bytes=remaining, retained_buffers=buffers, reopen_prefix_frames=prefix,
                prefix_bit_exact=True, normal_partial_drop=True, cancellation_or_eos=False)


def run(exe, report, build_json):
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == SOURCE,
            "Exact production source not checked out")
    report.update(source=SOURCE, baseline=BASE, prior_native_proof_run=52621286343, source_tree=subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"],
                                                                    text=True).strip(),
                  binary_sha256=hash_file(exe), binary_bytes=exe.stat().st_size,
                  rustc=subprocess.check_output(["rustc", "+1.88.0", "--version"], text=True).strip(),
                  artifact_input_permission="CC0 author release", source_metadata_blob=AUTHOR_METADATA_BLOB,
                  expected_source_sha256=SHA, expected_source_bytes=SIZE,
                  production_changed=False, quality_accepted=False, inference_runs=0,
                  physical_audio=False, no_media_artifact=True)
    with tempfile.TemporaryDirectory(prefix="pn-full-link-") as directory:
        root = Path(directory)
        queue = root / "Queue"
        destination = root / "Source"
        destination.mkdir()
        target = destination / "author.mp3"
        cmd(exe, "--recognition-dettato-audio-init", queue)
        initial = tree_snapshot(queue)
        require(not list((queue / "jobs").iterdir()), "Initial queue is not empty")
        inspection = fields(cmd(exe, "--recognition-link-inspect", URL).splitlines())
        require(inspection == {"status": "direct-audio", "format": "mp3",
                               "max-bytes": str(512 * 1024 * 1024), "writes": "none"},
                "Native inspect did not classify direct MP3")
        require(tree_snapshot(queue) == initial and not list(destination.iterdir()), "Inspect wrote data")
        report["inspection"] = inspection
        raw = URL.encode("ascii")
        packet = b"S" + struct.pack("<H", len(raw)) + raw
        code, out, err, elapsed = private_download(exe, queue, target, packet)
        report.update(download_exit=code, download_wall_seconds=elapsed,
                      queue_unchanged_after_download=tree_snapshot(queue) == initial)
        if code:
            report.update(native_refusal=err[-500:], destination_empty=not list(destination.iterdir()))
            require(report["queue_unchanged_after_download"] and report["destination_empty"],
                    "Native refusal left partial or queued data")
            raise ValueError("Native acquisition refused; no alternative transport attempted")
        geometry = verify_download(out)
        report.update(download_progress=verify_progress(err), native_rate=geometry[0],
                      native_channels=geometry[1], native_frames=geometry[2],
                      native_duration_seconds=geometry[2] / geometry[0],
                      native_minus_reference_frames=geometry[2] - REFERENCE_FRAMES,
                      exact_source_readback=target.stat().st_size == SIZE and hash_file(target) == SHA,
                      no_partial_after_download=list(destination.iterdir()) == [target])
        require(report["exact_source_readback"] and report["queue_unchanged_after_download"]
                and report["no_partial_after_download"], "Native acquisition changed queue/source identity")
        report["full_plan"] = verify_plan(exe, queue, target, geometry)
        require(tree_snapshot(queue) == initial, "Read-only plan changed queue state")
        require(geometry[2] == EXPECTED_NATIVE_FRAMES and
                report["full_plan"]["input.sha256"] == EXPECTED_NATIVE_PCM,
                "Clean integration decoded different full PCM/geometry than proven diagnostic candidate")
        report["queue_unchanged_after_full_plan"] = True
        decoded = cmd(exe, "--recognition-source-inspect", target, "0", "end").splitlines()
        require(decoded[0] == "PIANINO-SOURCE-INSPECTION-1" and decoded[-1] == "writes=none",
                "Second source scan receipt changed")
        require(fields(decoded[1:6]) == {"source.sha256": SHA,
                    "input.sha256": EXPECTED_NATIVE_PCM, "source.frames": str(geometry[2]),
                    "selection.first-frame": "0", "selection.end-frame": str(geometry[2])},
                "Independently reopened native source changed full PCM hash/geometry")
        require(tree_snapshot(queue) == initial, "Second native readback changed queue")
        report["native_full_pcm_reopen_exact"] = True
        report["matches_prior_bounded_candidate_pcm"] = True
        report["independent_decoder"] = independent_decoder(target)
        report["native_early_drop"] = native_early_drop(target, build_json)
        # Same private route; native destination guard must refuse before network.
        code, out, err, _ = private_download(exe, queue, target, packet)
        require(code != 0 and "link-progress=" not in err and "status=downloaded" not in out
                and target.stat().st_size == SIZE and hash_file(target) == SHA
                and list(destination.iterdir()) == [target], "Overwrite refusal failed or left a partial")
        require("новый локальный файл" in err, "Refusal did not reach native existing-target guard")
        report.update(overwrite_refused=True, overwrite_exit=code, overwrite_attempted_network=False,
                      no_partial_after_overwrite=True)
        # Wrong authorization byte; no alternative fetch or output.
        cancelled = destination / "cancelled.mp3"
        code, out, err, _ = private_download(exe, queue, cancelled, b"X\0\0")
        require(code != 0 and "link-progress=" not in err and "status=downloaded" not in out
                and not cancelled.exists() and list(destination.iterdir()) == [target],
                "Preflight cancellation left output or initiated network")
        require(tree_snapshot(queue) == initial and not list((queue / "jobs").iterdir()),
                "Queue unexpectedly activated")
        report.update(cancel_preflight_refused=True, no_partial_after_cancel=True,
                      queue_final_unchanged=True, jobs_created=0, started_jobs=0)


if __name__ == "__main__":
    require(len(sys.argv) == 4, "usage: dot_c35_mf_lifecycle_native.py EXACT_PROFILE.exe REPORT.json NATIVE_TEST_BUILD.json")
    target_report = Path(sys.argv[2]).resolve()
    result = {"schema": "pianino.c35.integration-mf-lifecycle-v1", "status": "failed"}
    try:
        run(Path(sys.argv[1]).resolve(), result, Path(sys.argv[3]).resolve())
        result["status"] = "passed"
    except Exception as error:
        result["error"] = str(error)
        raise
    finally:
        target_report.write_text(json.dumps(result, sort_keys=True, indent=2), encoding="utf-8")
        print(json.dumps(result, sort_keys=True, ensure_ascii=True))
