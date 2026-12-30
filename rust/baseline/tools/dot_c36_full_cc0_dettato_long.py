"""Actual C36 full CC0 author MP3 -> checkpointed original Dettato. Aggregate only.

This is one development witness, not a frozen held-out quality cohort or release gate.
No audio, reference MIDI, prediction MIDI, model weights, or per-note traces are uploaded.
"""
from collections import Counter
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request

sys.path.insert(0, str(Path.cwd() / "rust" / "baseline" / "tools"))
import dettato_eval as ev
import dettato_instrument_scope as scope
import recognition_quality as quality
import recognition_input_efficiency as counters
from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT, parse_options
import mido

SOURCE = "89df769243d461f2d7b1928cc728b744a6946131"
ROOT = "https://raw.githubusercontent.com/carf-coder/keynata-commons/v1.0.0/release/tracks/rock_standard_10001/"
TRACK = "rock_standard_10001"
META_BYTES = 3163
META_BLOB = "96bb31d99970db753802eabbef54fdb5318a2378"
MID_BYTES = 14236
MID_BLOB = "46f745a7b7336a89d14adab3078fa3a7853ca659"
MID_SHA = "8fd7047c4ed188d239d1b180fe84ca3b8303202aaeb335c2833d318fe3a8f733"
MP3_BYTES = 2806765
MP3_SHA = "ee72aba0c12284fd6b93c2c947ad4e012540330abcaf24375ea07ee2ca89052c"
NATIVE_PCM_BYTES = 48361388
NATIVE_PCM_SHA = "8466af12ecb31f932f6d2e9401e30511c945473a7664bc1be4c04c235832419d"
NATIVE_FRAMES = 6045168
FFMPEG_FRAMES = 6044032
RATE = 44100
CHANNELS = 2
BP_REV = "9991303bba609a3b93089d13ec80d1d495083596"
BP_SHA = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
BP_URL = ("https://raw.githubusercontent.com/spotify/basic-pitch/" + BP_REV +
          "/basic_pitch/saved_models/icassp_2022/nmp.onnx")
TIMEOUT = 7200  # 120-minute harness ceiling; product watchdog unchanged
CANCEL_GRACE = 180


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git_blob(data):
    return hashlib.sha1(("blob " + str(len(data)) + "\0").encode("ascii") + data).hexdigest()


def file_digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def fields(lines):
    result = {}
    for line in lines:
        key, sep, value = line.partition("=")
        require(sep and key not in result and key, "Invalid or duplicate receipt field")
        result[key] = value
    return result


def cmd(exe, *args, timeout=300):
    p = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=timeout)
    require(p.returncode == 0, f"Native {args[0]} refused ({p.returncode}): " +
            p.stderr.decode("utf-8", errors="replace")[-400:])
    return p.stdout.decode("utf-8")


def queue_state(exe, root, job=None, status=None):
    lines = cmd(exe, "--recognition-list", root).splitlines()
    require(lines[0] == "PIANINO-NATIVE-RECOGNITION-QUEUE-1" and "startup=manual" in lines
            and lines[-1] == "writes=none", "Native queue listing differs")
    jobs = [line for line in lines if line.startswith("job=")]
    if job is None:
        require(not jobs, "Unexpected automatic queue activation")
        return "empty"
    require(jobs == [f"job={job};attempt=1;status={status};current=true"], "Unexpected native queue transition")
    return status


def acquire_reference(root):
    # Metadata is the official author's pinned CC0 declaration, not a music lookup.
    req = urllib.request.Request(ROOT + "metadata.json", headers={"User-Agent": "Pianino-CC0-probe/1"})
    with urllib.request.urlopen(req, timeout=90) as response:
        require(response.geturl() == ROOT + "metadata.json", "Metadata URL redirected")
        raw = response.read(META_BYTES + 1)
    require(len(raw) == META_BYTES and git_blob(raw) == META_BLOB, "Official metadata blob changed")
    metadata = json.loads(raw)
    require(metadata["track_id"] == TRACK and metadata["license"]["generated_content"] == "CC0-1.0",
            "Author does not declare this exact generated recording CC0")
    inventory = {x["name"]: x for x in metadata["files"]}
    for ext, size, digest in [("mid", MID_BYTES, MID_SHA), ("mp3", MP3_BYTES, MP3_SHA)]:
        item = inventory[TRACK + "." + ext]
        require(item["role"] == "main" and item["bytes"] == size and item["sha256"] == digest,
                "Official paired source/reference identity differs")
    reference = root / "author-reference.mid"
    ev.fetch_file(ROOT + TRACK + ".mid", reference, MID_BYTES, MID_SHA)
    midi = reference.read_bytes()
    require(git_blob(midi) == MID_BLOB, "Author MIDI Git identity differs")
    # Exact original tempo clock and all full-source note intervals, untouched.
    truth = quality.parse_midi(midi, NATIVE_FRAMES / RATE)
    mf = mido.MidiFile(file=io.BytesIO(midi), clip=False)
    controls = Counter(msg.control for track in mf.tracks for msg in track if msg.type == "control_change")
    return truth, dict(metadata_blob=META_BLOB, metadata_sha256=sha(raw),
                       midi_sha256=MID_SHA, midi_git_blob=MID_BLOB, midi_bytes=MID_BYTES,
                       license="CC0-1.0", author_track=TRACK,
                       declared_score_seconds=metadata["duration_seconds"],
                       truth_notes=len(truth), truth_program_counts=program_counts(truth),
                       sustain_cc64_messages=controls[64],
                       score_midi_unchanged=True, source_timing_retuned=False)


def program_counts(notes):
    return {f"{int(drum)}:{program}": count for (drum, program), count
            in sorted(Counter((n["drum"], n["program"]) for n in notes).items())}


def native_download(exe, queue, target):
    inspect = fields(cmd(exe, "--recognition-link-inspect", ROOT + TRACK + ".mp3").splitlines())
    require(inspect == dict(status="direct-audio", format="mp3", **{"max-bytes": str(512 * 1024 * 1024),
                                                                  "writes": "none"}),
            "Native inspect did not classify direct MP3")
    raw = (ROOT + TRACK + ".mp3").encode("ascii")
    packet = b"S" + struct.pack("<H", len(raw)) + raw
    start = time.monotonic()
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        with subprocess.Popen([str(exe), "--recognition-link-download-stdin-info", str(queue), str(target)],
                              stdin=subprocess.PIPE, stdout=out, stderr=err) as p:
            try:
                p.stdin.write(packet)
                p.stdin.flush()  # EOF is cooperative cancellation; keep pipe open.
                p.wait(timeout=660)
                out.seek(0)
                err.seek(0)
                text = out.read().decode("utf-8")
                logs = err.read().decode("utf-8")
                require(p.returncode == 0, "Native public HTTPS acquisition/validation refused: " + logs[-400:])
            finally:
                if p.poll() is None:
                    p.kill()
                    p.wait(timeout=10)
    lines = text.splitlines()
    require(len(lines) == 13 and lines[6] == "PIANINO-DOWNLOADED-SOURCE-INFO-1", "Wrong private source receipt")
    require(fields(lines[:6]) == dict(status="downloaded", format="mp3", bytes=str(MP3_BYTES),
                                     sha256=MP3_SHA, readback="verified", activation="none"),
            "Native download original identity differs")
    require(fields(lines[7:]) == {"source.bytes": str(MP3_BYTES), "source.sha256": MP3_SHA,
                                  "source.rate": str(RATE), "source.channels": str(CHANNELS),
                                  "source.frames": str(NATIVE_FRAMES), "activation": "none"},
            "Native full source geometry differs from exact C36 accepted source")
    receives = []
    phases = []
    for line in logs.splitlines():
        row = re.fullmatch(r"link-progress=receive;bytes=(\d+);total=(\d+|unknown)", line)
        if row:
            count = int(row[1])
            require(not phases and (not receives or count > receives[-1])
                    and 0 <= count <= MP3_BYTES and row[2] in ("unknown", str(MP3_BYTES)),
                    "Invalid full-source receive progress")
            receives.append(count)
        elif line in (f"link-progress=validate;bytes={MP3_BYTES}", f"link-progress=publish;bytes={MP3_BYTES}"):
            phases.append(line.split("=")[1].split(";")[0])
        else:
            raise ValueError("Unexpected native download stderr")
    require(receives and receives[-1] == MP3_BYTES and phases == ["validate", "publish"],
            "Native download did not validate full source")
    require(target.stat().st_size == MP3_BYTES and file_digest(target) == MP3_SHA
            and list(target.parent.iterdir()) == [target], "Native download changed bytes or left partial")
    require(queue_state(exe, queue) == "empty", "Download automatically queued work")
    return dict(bytes=MP3_BYTES, sha256=MP3_SHA, rate=RATE, channels=CHANNELS,
                native_frames=NATIVE_FRAMES, native_seconds=NATIVE_FRAMES / RATE,
                ffmpeg_prior_frames=FFMPEG_FRAMES, native_minus_ffmpeg_frames=NATIVE_FRAMES-FFMPEG_FRAMES,
                source_alignment_shift_seconds=0, source_trimming=False,
                receive_events=len(receives), native_download_wall_seconds=time.monotonic()-start,
                private_stdin=True, no_partial=True, queue_unchanged=True)


def prepare(exe, queue, target, options, engine):
    require(queue_state(exe, queue) == "empty", "Nonempty queue before plan")
    lines = cmd(exe, "--recognition-options-plan", queue, target, "0", "end", options).splitlines()
    require(lines[0] == "PIANINO-RECOGNITION-ADD-PLAN-4", "Wrong full source plan version")
    plan = fields(lines[1:])
    expected = {"engine": engine, "options": options, "source.bytes": str(MP3_BYTES),
                "source.sha256": MP3_SHA, "source.rate": str(RATE), "source.channels": str(CHANNELS),
                "source.frames": str(NATIVE_FRAMES), "source.codec": "mp3",
                "source.decoder": "windows-mf-native-float-v1", "selection": "decoded-frames",
                "selection.start-us": "0", "selection.end-us": "end",
                "selection.first-frame": "0", "selection.end-frame": str(NATIVE_FRAMES),
                "input.bytes": str(NATIVE_PCM_BYTES), "input.sha256": NATIVE_PCM_SHA, "writes": "none"}
    require(all(plan.get(k) == v for k, v in expected.items()), "Full source plan input/options changed")
    approval = plan["plan.sha256"]
    require(lines[-1] == "plan.sha256=" + approval and
            approval == sha(("\n".join(lines[:-1]) + "\n").encode("ascii")), "Native plan hash differs")
    require(queue_state(exe, queue) == "empty", "Plan automatically started queue")
    job = approval[:32]
    cmd(exe, "--recognition-options-add", queue, job, target, approval, "0", "end", options)
    require(queue_state(exe, queue, job, "queued") == "queued", "Explicit Add did not queue")
    directory = queue / "jobs" / job
    attempt = directory / "attempts" / "00000001"
    require((attempt / "queued.manifest").is_file() and not (attempt / "started.manifest").exists(),
            "Explicit Add started inference")
    require((directory / "source.mp3").stat().st_size == MP3_BYTES
            and file_digest(directory / "source.mp3") == MP3_SHA
            and (directory / "input.wav").stat().st_size == NATIVE_PCM_BYTES
            and file_digest(directory / "input.wav") == NATIVE_PCM_SHA,
            "Queued original or normalized source differs")
    return directory, attempt, plan


def fetch_model(root, engine):
    require(engine == "dettato-native", "Only the unmeasured Dettato arm may run")
    model = root / "dettato-models"
    model.mkdir()
    for name, _, _, _ in ev.PINS:
        (model / name).mkdir()
    for name, revision, filename, size, checksum in ev.pinned_files():
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      model / name / filename, size, checksum)
    return model, ev.verify_models(model)


def progress_from_file(path, begin, observed):
    # A worker flushes each graph stage. Read complete UTF-8 lines only;
    # report no raw source, note rows, checkpoint payload, or MIDI.
    raw = path.read_bytes()
    end = raw.rfind(b"\n")
    if end < 0:
        return
    lines = raw[:end + 1].decode("utf-8", errors="replace").splitlines()
    stages = Counter()
    last = None
    sequence = []
    for line in lines:
        if line.startswith("stage=segment;"):
            row = re.fullmatch(r"stage=segment;done=(\d+);total=(\d+);source=(computed|restored)", line)
            if not row:
                observed["parse_error"] = "malformed-context-progress"
                continue
            done, total, source = int(row[1]), int(row[2]), row[3]
            if done != len(sequence) + 1 or not 1 <= done <= total <= 113 or source != "computed" \
                    or sequence and total != sequence[0][1]:
                observed["parse_error"] = "noncontiguous-or-restored-fresh-context"
                continue
            sequence.append((done, total, source))
        else:
            stage = re.fullmatch(r"stage=([A-Za-z][A-Za-z0-9]*);segment=(\d+);total=(\d+)", line)
            if stage:
                stages[stage[1]] += 1
                last = dict(stage=stage[1], segment=int(stage[2]), total=int(stage[3]))
    observed["stage_counts"] = dict(stages)
    observed["last_graph_stage"] = last
    observed["checkpoint_route_started"] = "checkpoint.mode=new;segments.available=0" in lines
    done_rows = observed["contexts"]
    for done, total, source in sequence[len(done_rows):]:
        receipt = dict(done=done, total=total, source=source,
                       observed_wall_seconds=round((time.perf_counter_ns()-begin)/1e9, 3))
        done_rows.append(receipt)
        print("aggregate-context-progress " + json.dumps(receipt, sort_keys=True), flush=True)


def measure(exe, args, directory, label, queue, job):
    """Actual Windows high-water working set, CPU and real context progress."""
    stdout, stderr = directory / (label + ".stdout"), directory / (label + ".stderr")
    begin = time.perf_counter_ns()
    deadline = time.monotonic() + TIMEOUT
    peak = 0
    cap_reached = False
    cancel = None
    grace_deadline = None
    forced_kill = False
    cpu = None
    observed = dict(contexts=[], stage_counts={}, last_graph_stage=None,
                    checkpoint_route_started=False, parse_error=None)
    last_progress_poll = 0.
    with stdout.open("xb") as out, stderr.open("xb") as err:
        p = subprocess.Popen([str(exe), *map(str, args)], stdout=out, stderr=err)
        try:
            handle = int(p._handle)
            while True:
                peak = max(peak, counters.memory(handle))
                now = time.monotonic()
                if now - last_progress_poll >= 2.:
                    progress_from_file(stdout, begin, observed)
                    last_progress_poll = now
                if p.poll() is not None:
                    cpu = counters.cpu_time(handle)
                    break
                if not cap_reached and now >= deadline:
                    cap_reached = True
                    # Respect the queue's normal cooperative cancellation first;
                    # never disable or extend the real product watchdog.
                    try:
                        reply = subprocess.run([str(exe), "--recognition-cancel", str(queue), job, "1"],
                                               capture_output=True, timeout=30)
                        cancel = dict(exit_code=reply.returncode,
                                      status=reply.stdout.decode("utf-8", "replace").strip()[:128])
                    except Exception as error:
                        cancel = dict(error=type(error).__name__)
                    grace_deadline = time.monotonic() + CANCEL_GRACE
                if grace_deadline is not None and now >= grace_deadline:
                    forced_kill = True
                    p.kill()
                    p.wait(timeout=10)
                    cpu = counters.cpu_time(handle)
                    break
                time.sleep(.2)
        finally:
            if p.poll() is None:
                forced_kill = True
                p.kill()
                p.wait(timeout=10)
    progress_from_file(stdout, begin, observed)
    stats = dict(exit_code=p.returncode, harness_cap_seconds=TIMEOUT, harness_cap_reached=cap_reached,
                 harness_cancel=cancel, forced_kill=forced_kill,
                 wall_seconds=(time.perf_counter_ns()-begin)/1e9,
                 peak_working_set_bytes=peak, cpu_seconds=None if cpu is None else cpu/1e9,
                 progress=observed)
    return stats, stdout, stderr


def checkpoint_readback(exe, queue, job):
    result = subprocess.run([str(exe), "--recognition-dettato-checkpoints", str(queue), job, "1"],
                            capture_output=True, timeout=300)
    report = dict(exit_code=result.returncode)
    if result.returncode == 0:
        receipt = fields(result.stdout.decode("utf-8").splitlines())
        require(receipt["writes"] == "none" and receipt["activation"] == "none",
                "Checkpoint readback changed work")
        report["status"] = receipt["status"]
        if receipt["status"] == "checkpoint-verified":
            report.update(completed=int(receipt["segments.completed"]), total=int(receipt["segments.total"]),
                          cache_bytes=int(receipt["cache.bytes"]))
        else:
            require(receipt["status"] == "checkpoint-absent", "Unknown checkpoint status")
    return report


def aggregate_scores(truth, notes, engine):
    case = dict(truth=truth, seconds=NATIVE_FRAMES / RATE, velocity_truth="annotated",
                classes=["mixed-orchestra", "drums"])
    scores = quality.metrics(case, notes, "basic-pitch" if engine == "basic-pitch" else "dettato")
    # Existing detailed seam reader includes raw musical events; never export them.
    scores["seams"].pop("boundaries")
    scores["predicted_program_counts"] = program_counts(notes)
    scores["false_attacks_after_author_last_note"] = sum(n["on"] > max(t["off"] for t in truth) for n in notes)
    scores["development_witness_only"] = True
    if engine == "dettato-native":
        scores["strict_existing_thresholds"] = scope.strict_scores(truth, notes)
    else:
        # No instrument-admission metric is attributed to Basic Pitch.
        pitched_truth = quality.pitch_only([n for n in truth if not n["drum"]])
        scores["pitched_reference_only_diagnostic"] = ev.compare(pitched_truth, quality.pitch_only(notes))
        scores["instrument_labels_applicable"] = False
    return scores


def identity(n):
    return (n["drum"], n["program"], n["pitch"], round(n["on"] * 9600),
            round(n["off"] * 9600), n["velocity"])


def run_engine(exe, root, queue, target, truth, engine, report):
    require(engine == "dettato-native", "Previous Basic Pitch arm is reused, not rerun")
    options = DETTATO_DEFAULT
    report.update(engine=engine, options=parse_options(options), status="failed")
    directory, attempt, plan = prepare(exe, queue, target, options, engine)
    report.update(plan_sha256=plan["plan.sha256"], normalized_input_sha256=plan["input.sha256"],
                  model_samples_planned=int(plan["samples"]), full_source_plan=True,
                  queue_before_run="queued", explicit_add=True, auto_start=False)
    model, pins = fetch_model(root, engine)
    report["verified_original_model_files"] = pins
    if engine == "dettato-native":
        report["pinned_model_lock_sha256"] = ev.LOCK
    command = "--recognition-dettato-run-checkpoint"
    report["checkpointed_native"] = True
    stats, stdout, stderr = measure(exe, (command, queue, directory.name, 1, model), root, engine, queue, directory.name)
    report["native_process"] = stats
    listing = cmd(exe, "--recognition-list", queue).splitlines()
    jobs = [line for line in listing if line.startswith("job=")]
    require(len(jobs) == 1, "Native terminal queue listing ambiguous")
    match = re.fullmatch(r"job=" + directory.name + r";attempt=1;status=([a-z-]+);current=true", jobs[0])
    require(match is not None, "Native queue terminal state invalid")
    phase = match[1]
    report["queue_after_run"] = phase
    report["product_watchdog_terminal"] = phase == "timed-out"
    report["checkpoint_readback"] = checkpoint_readback(exe, queue, directory.name)
    report["computed_segments"] = len(stats["progress"]["contexts"])
    require(stats["peak_working_set_bytes"] > 0 and stats["cpu_seconds"] is not None,
            "Native process counters unavailable")
    require(not stats["harness_cap_reached"] and stats["exit_code"] == 0,
            "Native worker reached harness cap or process failed")
    log = stdout.read_text(encoding="utf-8", errors="replace").splitlines()
    require("status=" + phase in log, "Worker state differs from independent queue readback")
    report["worker_final_status"] = phase
    if engine == "dettato-native":
        progress = [re.fullmatch(r"stage=segment;done=(\d+);total=(\d+);source=(computed|restored)", line)
                    for line in log if line.startswith("stage=segment;")]
        require(all(progress), "Invalid Dettato source context progress")
        require(len(progress) == report["computed_segments"] and not stats["progress"]["parse_error"],
                "Recorded aggregate context progress differs from complete native receipt")
        if phase in ("ready", "no-notes"):
            verified = report["checkpoint_readback"]
            require(progress and all(int(row[1]) == i+1 and int(row[2]) == len(progress)
                                     and row[3] == "computed" for i, row in enumerate(progress))
                    and verified.get("status") == "checkpoint-verified"
                    and verified.get("completed") == verified.get("total") == len(progress)
                    and stats["progress"]["checkpoint_route_started"],
                    "Dettato did not compute and independently verify full source context sequence")
    quiet = [line for line in log if line.startswith("quiet-tail.removed=")]
    if quiet:
        report["quiet_tail_removed"] = int(quiet[-1].split("=", 1)[1])
    if phase not in ("ready", "no-notes"):
        report["native_declared_failure"] = True
        raise ValueError("Original native worker finished in " + phase)
    require((attempt / "started.manifest").is_file() and (attempt / "outcome.manifest").is_file(),
            "Actual native attempt receipt absent")
    if phase == "ready":
        checked = fields(cmd(exe, "--recognition-check-result", queue, directory.name, 1).splitlines())
        require(checked["status"] == "verified" and checked["writes"] == "none"
                and checked["options"] == options and int(checked["samples"]) == int(plan["samples"]),
                "Native result not bound to full planned source/options")
        midi = attempt / "transcription.mid"
        raw = midi.read_bytes()
        require(sha(raw) == checked["result.sha256"] and sha((attempt / "outcome.manifest").read_bytes()) ==
                checked["outcome.sha256"] and sha((directory / "job.manifest").read_bytes()) ==
                checked["job.sha256"], "Native result/outcome/job byte identity differs")
        notes = quality.parse_midi(raw, NATIVE_FRAMES / RATE)
        require(len(notes) == int(checked["notes"]), "Independent MIDI parsed count differs from native result")
        fmt, tracks, ppq = quality.smf_chunks(raw)
        if engine == "dettato-native":
            native = ev.inspect_native_smf(raw, NATIVE_FRAMES / RATE)
            require(Counter(map(identity, native["notes"])) == Counter(map(identity, notes)),
                    "Independent Dettato canonical SMF clock/notes disagree")
            report["canonical_native_smf_readback"] = True
        else:
            require(fmt == 0 and tracks == 1 and ppq == 4800, "Basic Pitch native SMF clock differs")
        report.update(result_sha256=checked["result.sha256"], result_bytes=len(raw),
                      outcome_sha256=checked["outcome.sha256"], midi_format=fmt, midi_tracks=tracks,
                      midi_ppq=ppq, result_notes=len(notes), independent_midi_readback=True)
    else:
        require(not (attempt / "transcription.mid").exists(), "No-notes outcome invented MIDI")
        notes = []
        report.update(result_notes=0, independent_midi_readback=False, explicit_no_notes=True)
    report["quality"] = aggregate_scores(truth, notes, engine)
    require(file_digest(directory / "source.mp3") == MP3_SHA and
            file_digest(directory / "input.wav") == NATIVE_PCM_SHA and file_digest(target) == MP3_SHA,
            "Original/normalized bytes changed during actual inference")
    if engine == "basic-pitch":
        ev.verify_file(model, 230444, BP_SHA)
    else:
        require(ev.verify_models(model) == pins, "Original weight inventory changed")
    report["source_and_weights_still_exact"] = True
    report["status"] = "measured"
    print(engine + " " + json.dumps(report, sort_keys=True, allow_nan=False), flush=True)


def run(exe, report):
    require(os.name == "nt" and subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == SOURCE,
            "Expected exact C36 Windows source")
    report.update(source=SOURCE, source_tree=subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"],
                                                                    text=True).strip(),
                  companion_sha256=file_digest(exe), companion_bytes=exe.stat().st_size,
                  rustc=subprocess.check_output(["rustc", "+1.88.0", "--version"], text=True).strip(),
                  full_source_not_clipped=True, same_native_normalized_audio_required=True,
                  production_changed=False, model_admission_changed=False, quality_gate_changed=False,
                  release_accepted=False, independent_heldout=False, physical_audio=False,
                  no_media_or_midi_artifacts=True, timing_retuned=False)
    with tempfile.TemporaryDirectory(prefix="pianino-c36-full-cc0-") as tmp:
        root = Path(tmp)
        truth, ref = acquire_reference(root)
        report["author_reference"] = ref
        source_dir = root / "original"
        source_dir.mkdir()
        target = source_dir / "author.mp3"
        queue = root / "Dettato-Queue"
        cmd(exe, "--recognition-dettato-audio-init", queue)
        report["native_download"] = native_download(exe, queue, target)
        report["prior_basic_pitch"] = dict(
            reused=True, no_new_inference=True, prior_run=52639331420, artifact_id=18195434589,
            artifact_sha256="0d46e984531c3564e16ac57fbf50c8a5c2fcdbbcd0f308cffb520a143191256a",
            source_sha256=MP3_SHA, reference_midi_sha256=MID_SHA, normalized_input_sha256=NATIVE_PCM_SHA,
            result_sha256="256c31f53fd44cc06c88d9a297fcf476ebbe21096485026c4c8b78aa56311556",
            result_notes=1411, truth_notes=1596, pitch_onset_f1=0.31459926837379454,
            pitch_offset_f1=0.14233455271034254, wall_seconds=4.5187346, peak_working_set_bytes=45903872)
        report["product_watchdog"] = dict(idle_seconds=1800, hard_seconds=21600,
            renews_only_on_new_nonfinal_context=True, altered=False)
        report["prior_dettato_harness_cap"] = dict(run=52639331420, wall_seconds=2100.0899871,
            cpu_seconds=4033.09375, peak_working_set_bytes=486584320,
            queue_state="running-or-interrupted", completed_context_count_unavailable=True)
        arm = {}
        report["dettato_native"] = arm
        try:
            run_engine(exe, root, queue, target, truth, "dettato-native", arm)
        except Exception as error:
            arm["error"] = str(error)
            arm["status"] = "failed"
            raise
        require(arm["normalized_input_sha256"] == report["prior_basic_pitch"]["normalized_input_sha256"],
                "Compared engines did not receive the same normalized source")
        report["measurement_complete"] = True
    report["status"] = "measured"


if __name__ == "__main__":
    require(len(sys.argv) == 3, "usage: dot_c36_full_cc0_dettato_long.py EXACT_PROFILE.exe REPORT.json")
    dest = Path(sys.argv[2]).resolve()
    report = dict(schema="pianino.c36.full-cc0-dettato-long-development-witness-v1", status="failed")
    try:
        run(Path(sys.argv[1]).resolve(), report)
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        dest.write_text(json.dumps(report, sort_keys=True, indent=2, allow_nan=False), encoding="utf-8")
        print(json.dumps(report, sort_keys=True, ensure_ascii=True, allow_nan=False))
