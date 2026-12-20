#!/usr/bin/env python3
"""Independent retained-byte gate for native options and concurrent ready actions.

The ready MIDI is the existing real P06 output. The only extra inference is a
separate, deliberately cancelled synthetic job. This is a lifecycle/output
test; neither model quality nor a physical audio device is accepted here.
"""
from collections import Counter
import copy
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import shutil
import stat
import struct
import tempfile
import wave
import zipfile

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from catalog_receipt import _equal
from recognition_options_receipt import (BASIC_CUSTOM, BASIC_DEFAULT, P06_INPUT_BYTES, P06_INPUT_SHA,
    P06_MODEL_SAMPLES, P06_SOURCE_FRAMES, P06_SOURCE_RATE, parse_options)

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.recognition-options.native.v1"
SUBDIR = "recognition-options"
CLASS = "Pianino.Neon.Recognition.M1"
OPTIONS_CLASS = "Pianino.Neon.Recognition.Options"
MAIN_CLASS = "Pianino.Neon.Preview.M1"
RESULT = "c9964dce68aa197d49202e4e5d3903f3e013832bdaba298bb87452db3defc424"
MODEL = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
SECONDS = 600
FRAMES = SECONDS * 22050
OPTION_IDS = tuple(sorted([201, 202, 203, *range(210, 216), *range(1001, 1007),
                          1010, 1011, 1012, 1020, 1021, 1022, 1100, 1101]))
PANEL_IDS = tuple(range(101, 131)) + tuple(range(201, 209))
BUTTONS = (110, 111, 114, 116, 121, 122, 124, 128, 129, 130)
STEPS = ("idle_playing", "queued_blocked", "idle_stopped", "worker_running",
         "ready_verified", "ready_exported", "ready_playing", "ready_paused",
         "ready_resumed", "ready_stopped", "ready_opened", "worker_cancelled")
CAPTURES = ("options-default.png", "options-custom.png", "ready-worker.png",
            "ready-listening.png", "ready-opened.png")
FALSE_FLAGS = ("physical_audio", "model_quality_accepted", "dettato_oracle_accepted",
               "injected_application_state", "synthetic_ready_result", "live_devices",
               "external_activation", "automatic_playback")


def digest(raw):
    return sha256(raw).hexdigest()


def row(name, raw):
    return dict(file=name, bytes=len(raw), sha256=digest(raw))


def sources():
    return (
        "rust/baseline/tools/recognition_options_receipt.py",
        "rust/baseline/tools/recognition_options_native_receipt.py",
        "rust/baseline/tools/recognition_options_window.py",
        "rust/baseline/tools/recognition_window.py",
        "rust/baseline/tools/recognition_queue_disk.py",
        "rust/baseline/tools/accessibility_client.cs",
        "rust/crates/recognition/src/options.rs",
        "rust/crates/recognition/src/decode.rs",
        "rust/crates/recognition/src/quiet_tail.rs",
        "rust/crates/neon/src/recognition_ui.rs",
        "rust/crates/neon/src/bin/profile/recognition_queue.rs",
        "rust/crates/neon/src/bin/profile/recognition_result.rs",
        "rust/crates/neon/src/win/recognition.rs",
        "rust/crates/neon/src/win/recognition/options.rs",
    )


def inventory(files):
    return [row(name, raw) for name, raw in sorted(files.items())]


def read_zip(raw):
    require(len(raw) <= 8 * 1024 * 1024, "recognition snapshot compressed bound")
    result, total, folded = {}, 0, set()
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        require(0 < len(archive.infolist()) <= 160, "recognition snapshot member count")
        for member in archive.infolist():
            name = member.filename
            require(not member.is_dir() and not member.flag_bits & 1
                    and member.compress_type in (0, 8)
                    and re.fullmatch(r"[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*", name)
                    and all(p not in (".", "..") for p in name.split("/"))
                    and len(name) <= 240 and name.casefold() not in folded
                    and stat.S_IFMT(member.external_attr >> 16) in (0, stat.S_IFREG),
                    "recognition snapshot unsafe or duplicate member")
            total += member.file_size
            require(member.file_size <= 28 * 1024 * 1024 and total <= 64 * 1024 * 1024,
                    "recognition snapshot decompressed bound")
            raw_member = archive.read(member)
            require(len(raw_member) == member.file_size, "recognition snapshot incomplete member")
            result[name] = raw_member
            folded.add(name.casefold())
    return result


def whole(audio, options):
    """Canonical whole-WAV plan/job, built without the application parser."""
    parse_options(options)
    with wave.open(io.BytesIO(audio)) as source:
        require(source.getnchannels() == 1 and source.getsampwidth() == 2
                and source.getframerate() in (22050, 44100) and source.getcomptype() == "NONE",
                "recognition proof WAV format")
        frames, rate = source.getnframes(), source.getframerate()
    require(len(audio) == frames * 2 + 44 and 0 < frames <= FRAMES,
            "recognition proof canonical WAV length")
    fields = f"input.bytes={len(audio)}\ninput.sha256={digest(audio)}\n"
    selection = (f"selection=wav-frames\nsource.bytes={len(audio)}\nsource.sha256={digest(audio)}\n"
                 f"source.rate={rate}\nsource.frames={frames}\nselection.start-us=0\n"
                 f"selection.end-us=end\nselection.first-frame=0\nselection.end-frame={frames}\n")
    plan = ("PIANINO-RECOGNITION-ADD-PLAN-4\n" + fields
            + f"samples={(frames + rate // 22050 - 1) // (rate // 22050)}\nengine=basic-pitch\noptions={options}\n" + selection + "writes=none\n").encode()
    approval = digest(plan)
    job = (f"PIANINO-RECOGNITION-JOB-4\nid={approval[:32]}\n" + fields
           + f"engine=basic-pitch\nmodel.sha256={MODEL}\noptions={options}\n" + selection).encode()
    return approval[:32], plan + f"plan.sha256={approval}\n".encode(), job


def marker(job_hash, attempt, phase):
    return ("PIANINO-RECOGNITION-ATTEMPT-1\n"
            f"job.sha256={job_hash}\nattempt={attempt}\nphase={phase}\n").encode()


def outcome(job_hash, attempt, *, ready=None, phase="cancelled"):
    return ("PIANINO-RECOGNITION-OUTCOME-1\n"
            f"job.sha256={job_hash}\nattempt={attempt}\n"
            + (f"status=ready\nsamples={P06_MODEL_SAMPLES}\nnotes=53\nresult.bytes={len(ready)}\nresult.sha256={digest(ready)}\n"
               if ready is not None else
               f"status={phase}\nsamples=0\nnotes=0\nresult.bytes=0\nresult.sha256=" + "0" * 64 + "\n")).encode()


def options_contract(value, expected, *, invalid=False):
    require(isinstance(value, dict) and value.get("class") == OPTIONS_CLASS
            and type(value.get("pid")) is int and value["pid"] > 0
            and type(value.get("hwnd")) is int and value["hwnd"] > 0
            and type(value.get("owner_hwnd")) is int and value["owner_hwnd"] > 0
            and value.get("visible") is True and value.get("child_ids") == list(OPTION_IDS),
            "native recognition options ownership or inventory")
    geo = value.get("geometry", {})
    dpi = geo.get("layout_dpi")
    require(type(dpi) is int and 48 <= dpi <= 192
            and _equal(geo.get("client"), [700 * dpi // 96, 492 * dpi // 96])
            and _equal(geo.get("controls"), len(OPTION_IDS))
            and _equal(geo.get("fonts_checked"), len(OPTION_IDS))
            and _equal(geo.get("labels_fitted"), 17) and _equal(geo.get("overlaps"), 0),
            "native recognition options text or geometry")
    controls = value.get("controls", {})
    require(set(controls) == set(map(str, OPTION_IDS)), "native recognition options child closure")
    rectangles = []
    for ident in OPTION_IDS:
        control = controls[str(ident)]
        require(control.get("pid") == value["pid"] and control.get("visible") is True
                and control.get("enabled") is True and type(control.get("hwnd")) is int
                and control["hwnd"] > 0, "native recognition option child ownership")
        box = control.get("rect")
        require(isinstance(box, list) and len(box) == 4 and all(type(n) is int for n in box)
                and 0 <= box[0] < box[2] <= geo["client"][0]
                and 0 <= box[1] < box[3] <= geo["client"][1], "recognition options control clipping")
        for prior in rectangles:
            require(max(box[0], prior[0]) >= min(box[2], prior[2])
                    or max(box[1], prior[1]) >= min(box[3], prior[3]), "recognition options overlap")
        rectangles.append(box)
    if not invalid:
        numbers = {1001: expected["onset"], 1002: expected["frame"], 1003: expected["minimum_ms"],
                   1004: expected["midi_min"], 1005: expected["midi_max"], 1006: expected["threads"]}
        for ident, number in numbers.items():
            text = controls[str(ident)].get("text")
            require(isinstance(text, str) and len(text) <= 32 and float(text.replace(",", ".")) == number,
                    "recognition visible option differs")
        for ident, name in ((1010, "infer"), (1011, "melodia"), (1012, "quiet_tail")):
            require(type(controls[str(ident)].get("checked")) is int
                    and controls[str(ident)]["checked"] == int(expected[name]),
                    "recognition visible checkbox differs")


def snapshots_contract(rows, process, worker, ready_id, work_id, panel_hwnd):
    require(isinstance(rows, list) and [v.get("step") for v in rows] == list(STEPS),
            "recognition observed lifecycle sequence")
    ticks = []
    for value in rows:
        step = value["step"]
        require(type(value.get("elapsed_ms")) is int and 0 <= value["elapsed_ms"] <= 300000,
                "recognition observation time bound")
        ticks.append(value["elapsed_ms"])
        panel, main = value.get("panel", {}), value.get("main", {})
        require(panel.get("class") == CLASS and panel.get("pid") == process["pid"]
                and panel.get("hwnd") == panel_hwnd and type(panel_hwnd) is int and panel_hwnd > 0
                and panel.get("owner_hwnd") == process["hwnd"]
                and panel.get("visible") is True and panel.get("child_ids") == list(PANEL_IDS)
                and set(panel.get("enabled", {})) == set(map(str, BUTTONS)),
                "recognition panel ownership or actions changed")
        require(type(main.get("installed")) is int and main["installed"] == (1 if step in STEPS[10:] else 0)
                and _equal(main.get("home"), 0 if step in STEPS[10:] else 1)
                and _equal(main.get("playback_frame"), 0) and _equal(main.get("audition"), 0)
                and _equal(main.get("loader_active"), 0) and _equal(main.get("loader_worker"), 0),
                "ready result actions changed the original document or started Studio playback")
        if step in STEPS[10:]:
            require(main.get("source_sha256") == RESULT and _equal(main.get("notes"), 53),
                    "Studio did not open the exact existing ready MIDI")
        selected_work = step in ("queued_blocked", "idle_stopped", "worker_running", "worker_cancelled")
        require(panel.get("selected_id") == (work_id if selected_work else ready_id),
                "recognition selected row does not match the user action")
        active = step in STEPS[3:11]
        require(_equal(value.get("owned_worker"), int(active)), "recognition owned worker observation")
        if active:
            require(value.get("child_pid") == worker["pid"] and value.get("child_alive") is True,
                    "ready actions ran without the actual retained inference child")
        else:
            require(value.get("child_alive") is False, "unexpected inference child in idle observation")
        phase = value.get("audition_phase")
        require(type(phase) is int and -1 <= phase <= 9 and type(value.get("audition_frame")) is int
                and 0 <= value["audition_frame"] <= 60 * 48000, "recognition audition transport bound")
        if step in ("idle_playing", "queued_blocked", "ready_playing", "ready_resumed"):
            require(phase == 2 and value["audition_frame"] > 0, "recognition preview did not actually progress")
        elif step == "ready_paused":
            require(phase == 3 and value["audition_frame"] > 0, "recognition preview was not paused")
        else:
            require(phase == 4 and value["audition_frame"] == 0,
                    "recognition stopped preview leaked or advanced")
        enabled = panel["enabled"]
        for key, state in enabled.items():
            require(type(state) is bool, "recognition button state is not boolean")
        if step == "queued_blocked":
            require(not enabled["110"] and not enabled["121"] and not enabled["122"] and enabled["130"],
                    "heavy inference may start over active audition")
        if step == "idle_stopped":
            require(enabled["110"] and not enabled["130"], "Stop did not return worker admission")
        if step in STEPS[4:11]:
            require(all(enabled[str(ident)] for ident in (114, 116, 124, 129)),
                    "ready Verify/Export/Open/audition disabled by another worker")
        if step == "worker_running":
            require(enabled["111"] and not enabled["110"], "actual worker cancellation is unavailable")
    require(ticks == sorted(ticks), "recognition observation order is not monotonic")
    require(rows[8]["audition_frame"] >= rows[7]["audition_frame"], "audition resume reset the same result")


def verify(folder, exe_sha, worker_sha, bank_sha, commit, native=None):
    root = Path(folder)
    raw_report = (root / "check.json").read_bytes()
    require(len(raw_report) <= 1024 * 1024, "recognition options report bound")
    report = parse_json(raw_report)
    require(report.get("schema") == SCHEMA and report.get("passed") is True
            and report.get("commit") == commit and re.fullmatch("[0-9a-f]{40}", commit or "")
            and report.get("ci") is True and _equal(report.get("clean_exits"), 1)
            and _equal(report.get("additional_inference"), 1)
            and report.get("additional_inference_scope") == "one-cancelled-synthetic-basic-pitch-job"
            and _equal(report.get("home_stop_key"), 0x73)
            and all(report.get(key) is False for key in FALSE_FLAGS), "recognition proof scope changed")
    for key, expected in (("exe_sha256", exe_sha), ("worker_sha256", worker_sha),
                          ("bank_sha256", bank_sha), ("model_sha256", MODEL)):
        require(re.fullmatch("[0-9a-f]{64}", expected or "") and report.get(key) == expected,
                "recognition actual input binding changed: " + key)
    require(_equal(report.get("source_files"), [row(name, (ROOT / name).read_bytes()) for name in sources()]),
            "recognition proof sources do not match the independent reader revision")
    descriptors = report.get("files")
    require(isinstance(descriptors, list) and descriptors == sorted(descriptors, key=lambda x: x["file"])
            and len(descriptors) <= 20 and len({d["file"] for d in descriptors}) == len(descriptors),
            "recognition evidence inventory")
    files = {}
    for descriptor in descriptors:
        name = descriptor.get("file")
        require(isinstance(name, str) and re.fullmatch(r"[a-z0-9-]+\.(?:zip|png|txt|jsonl)", name),
                "recognition evidence path")
        data = (root / name).read_bytes()
        require(_equal(row(name, data), descriptor), "recognition retained evidence bytes changed")
        files[name] = data
    required = {"queue-before.zip", "queue-after.zip", "export.zip", "custom-plan.txt",
                "default-plan.txt", "verified-result.txt", "accessibility-client-transcript.jsonl",
                "accessibility-client-stderr.txt", *CAPTURES}
    require(set(files) == required, "recognition retained evidence closure")
    before, after, exported = (read_zip(files[name]) for name in ("queue-before.zip", "queue-after.zip", "export.zip"))
    require(_equal(report.get("before"), inventory(before)) and _equal(report.get("after"), inventory(after))
            and _equal(report.get("export"), inventory(exported)), "recognition byte snapshot inventory")
    ready_id, work_id = report.get("ready_id"), report.get("work_id")
    require(all(isinstance(s, str) and re.fullmatch("[0-9a-f]{32}", s) for s in (ready_id, work_id))
            and ready_id != work_id, "recognition task identities")
    ready_prefix, work_prefix = f"jobs/{ready_id}/", f"jobs/{work_id}/"
    original = {name: raw for name, raw in before.items() if name.startswith(ready_prefix)}
    require(original and original == {name: raw for name, raw in after.items() if name.startswith(ready_prefix)},
            "ready job, source or attempts changed while another worker ran")
    ready_source = before[ready_prefix + "input.wav"]
    ident, _, ready_spec = whole(ready_source, BASIC_DEFAULT)
    ready_midi = before[ready_prefix + "attempts/00000003/transcription.mid"]
    ready_outcome = outcome(digest(ready_spec), 3, ready=ready_midi)
    require(ident == ready_id and before[ready_prefix + "job.manifest"] == ready_spec
            and before[ready_prefix + "source.wav"] == ready_source
            and len(ready_source) == P06_INPUT_BYTES and digest(ready_source) == P06_INPUT_SHA
            and digest(ready_midi) == RESULT
            and before[ready_prefix + "attempts/00000003/outcome.manifest"] == ready_outcome,
            "ready baseline is not the exact immutable real P06 job/result")
    with wave.open(io.BytesIO(ready_source)) as audio:
        require((audio.getframerate(), audio.getnframes()) == (P06_SOURCE_RATE, P06_SOURCE_FRAMES),
                "ready source clock differs from the pinned native P06 clock")
    ready_hash = digest(ready_spec)
    expected_ready = {ready_prefix + name: raw for name, raw in
                      (("input.wav", ready_source), ("source.wav", ready_source), ("job.manifest", ready_spec))}
    for number in (1, 2, 3):
        prefix = ready_prefix + f"attempts/{number:08}/"
        expected_ready[prefix + "transition.lock"] = b"PIANINO-RECOGNITION-ATTEMPT-LOCK-1\n"
        expected_ready[prefix + "queued.manifest"] = marker(ready_hash, number, "queued")
        expected_ready[prefix + ("cancel" if number == 1 else "started") + ".manifest"] = marker(
            ready_hash, number, "cancel" if number == 1 else "started")
        if number == 2:
            expected_ready[prefix + "recovered.manifest"] = outcome(ready_hash, number, phase="interrupted")
        else:
            expected_ready[prefix + "outcome.manifest"] = outcome(ready_hash, number, ready=ready_midi if number == 3 else None)
        if number == 3:
            expected_ready[prefix + "transcription.mid"] = ready_midi
    require(original == expected_ready, "ready baseline attempt history differs from the existing native lifecycle")
    if native is not None:
        require(native.get("job_id") == ready_id and native.get("source_sha256") == digest(ready_source)
                and native.get("result_sha256") == RESULT and _equal(native.get("attempts"), 3),
                "options proof reused a different source or result than the main recognition run")
    synthetic = before[work_prefix + "input.wav"]
    ident, custom_plan, work_spec = whole(synthetic, BASIC_CUSTOM)
    _, default_plan, _ = whole(synthetic, BASIC_DEFAULT)
    require(ident == work_id and len(synthetic) == FRAMES * 2 + 44 and not any(synthetic[44:])
            and before[work_prefix + "source.wav"] == synthetic
            and before[work_prefix + "job.manifest"] == work_spec
            and files["custom-plan.txt"] == custom_plan and files["default-plan.txt"] == default_plan,
            "custom options did not bind the exact synthetic audio and approval")
    for name in ("input.wav", "source.wav", "job.manifest"):
        require(after[work_prefix + name] == before[work_prefix + name], "inference changed its captured source/options")
    attempt = work_prefix + "attempts/00000001/"
    work_hash = digest(work_spec)
    expected_before = dict(expected_ready)
    expected_before.update({"recognition-queue.manifest": b"PIANINO-RECOGNITION-QUEUE-2\nengine=basic-pitch\nsource=local-audio\nstartup=manual\n",
                            "queue.lock": b"PIANINO-RECOGNITION-QUEUE-LOCK-1\n",
                            work_prefix + "input.wav": synthetic, work_prefix + "source.wav": synthetic,
                            work_prefix + "job.manifest": work_spec,
                            attempt + "queued.manifest": marker(work_hash, 1, "queued"),
                            attempt + "transition.lock": b"PIANINO-RECOGNITION-ATTEMPT-LOCK-1\n"})
    require(before == expected_before, "recognition captured queue contains extra or missing mutable inputs")
    for name in ("queued", "started", "cancel"):
        require(after[attempt + name + ".manifest"] == marker(work_hash, 1, name),
                "synthetic actual worker lifecycle marker changed")
    require(after[attempt + "outcome.manifest"] == outcome(work_hash, 1)
            and not any(n.startswith(attempt) and n.endswith(".mid") for n in after)
            and attempt + "started.manifest" not in before
            and attempt + "outcome.manifest" not in before,
            "extra inference did not start manually and end as Cancelled")
    detached = {"job.manifest": ready_spec, "recognition-result.manifest": ready_outcome,
                "transcription.mid": ready_midi}
    require(exported == detached, "ready full export changed its immutable receipt or MIDI")
    stem = f"{ready_id}-3-{RESULT}"
    for prefix in (f"recognition-auditions/{stem}/", f"studio-results/{stem}/"):
        require({name[len(prefix):]: raw for name, raw in after.items() if name.startswith(prefix)} == detached,
                "audition/Studio staging does not contain the checked ready result")
    project_prefix = f"studio-projects/{stem}/"
    projects = {name[len(project_prefix):]: raw for name, raw in after.items() if name.startswith(project_prefix)}
    require(len(projects) == 3 and len({name.split("/")[0] for name in projects}) == 1
            and {name.split("/", 1)[1]: raw for name, raw in projects.items()} == detached,
            "Open did not create an independent verified working copy")
    added = {attempt + "started.manifest", attempt + "cancel.manifest", attempt + "outcome.manifest"}
    added.update(f"recognition-auditions/{stem}/{name}" for name in detached)
    added.update(f"studio-results/{stem}/{name}" for name in detached)
    added.update(project_prefix + name for name in projects)
    require(set(after) == set(before) | added and all(after[name] == raw for name, raw in before.items()),
            "recognition lifecycle changed or published unrelated queue files")
    expected_check = (f"status=verified\nnotes=53\nsamples={P06_MODEL_SAMPLES}\nresult.sha256={RESULT}\n"
                      f"outcome.sha256={digest(ready_outcome)}\njob.sha256={digest(ready_spec)}\n"
                      f"options={BASIC_DEFAULT}\nwrites=none\n").encode()
    require(files["verified-result.txt"] == expected_check, "independent result readback lost the immutable options")
    process, worker = report.get("process", {}), report.get("worker", {})
    require(process.get("class") == MAIN_CLASS and type(process.get("pid")) is int and process["pid"] > 0
            and type(process.get("hwnd")) is int and process["hwnd"] > 0
            and process.get("image_sha256") == exe_sha and process.get("handle_pid") == process["pid"]
            and worker.get("parent_pid") == process["pid"] and type(worker.get("pid")) is int
            and worker["pid"] > 0 and worker["pid"] != process["pid"]
            and worker.get("handle_pid") == worker["pid"] and worker.get("image_sha256") == worker_sha
            and _equal(worker.get("exit_code"), 0), "native inference process ownership or clean exit differs")
    options = report.get("options", {})
    require(set(options) == {"default", "custom", "invalid", "cancel_preserved", "defaults_revoked_plan"}
            and options["cancel_preserved"] is True and options["defaults_revoked_plan"] is True,
            "recognition draft apply/cancel/default semantics")
    for key, wire in (("default", BASIC_DEFAULT), ("custom", BASIC_CUSTOM)):
        options_contract(options[key], parse_options(wire))
        require(options[key]["pid"] == process["pid"] and options[key]["owner_hwnd"] == report["panel_hwnd"],
                "recognition options editor belongs to another panel")
    require(isinstance(options["invalid"], list) and len(options["invalid"]) == 3,
            "recognition invalid numeric/MIDI controls were not exercised")
    for invalid in options["invalid"]:
        options_contract(invalid, parse_options(BASIC_DEFAULT), invalid=True)
        require(invalid["controls"]["1100"]["text"] not in
                (options["default"]["controls"]["1100"]["text"], ""),
                "invalid recognition option did not visibly report refusal")
    snapshots_contract(report.get("observations"), process, worker, ready_id, work_id, report.get("panel_hwnd"))
    captures = report.get("captures")
    require(isinstance(captures, list) and [c.get("file") for c in captures] == list(CAPTURES),
            "recognition native frames absent")
    for frame in captures:
        raw = files[frame["file"]]
        require(frame.get("sha256") == digest(raw) and frame.get("theme") == "neon", "recognition capture identity")
        width, height, rgb = png_pixels(raw, frame_size=(frame["width"], frame["height"]))
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) >= 16 and len(colors) == frame.get("colors") and colors[(8, 9, 20)] > 1000,
                "recognition native frame is blank or not its actual theme")
        if frame["file"].startswith("options-"):
            require([width, height] == options["default"]["geometry"]["client"], "recognition options raster size")
        elif frame["file"] == "ready-opened.png":
            require(frame.get("same_owner_capture") is True and frame.get("foreground") is True
                    and frame.get("visible") is True and _equal(frame.get("matched_pixels"), width * height),
                    "recognition Studio raster is not the actual owned destination")
        else:
            require(400 <= width <= 1600 and 300 <= height <= 1200, "recognition panel raster size")
    commands = report.get("commands")
    transcript = files["accessibility-client-transcript.jsonl"].splitlines(keepends=True)
    require(files["accessibility-client-stderr.txt"] == b"" and isinstance(commands, list)
            and [c.get("label") for c in commands] == ["options_bind", "options_snapshot", "client_quit"]
            and len(transcript) == len(commands) + 1
            and parse_json(transcript[0]) == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and _equal(report.get("client_exit"), 0), "recognition options independent UIA transcript")
    replies = []
    for index, (command, raw) in enumerate(zip(commands, transcript[1:]), 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == digest(raw), "recognition options UIA response binding")
        reply = parse_json(raw)
        require(reply.get("ok") is True, "recognition options UIA call failed")
        replies.append(reply)
    require(commands[0].get("request") == dict(op="bind-native-settings", pid=process["pid"], hwnd=options["default"]["hwnd"])
            and commands[1].get("request") == dict(op="snapshot")
            and commands[2].get("request") == dict(op="quit"), "recognition options UIA command changed")
    nodes = tree(replies[1]["result"], process["pid"])
    for ident in (1001, 1002, 1003, 1004, 1005, 1006):
        require(nodes.get(str(ident), {}).get("value") == options["default"]["controls"][str(ident)]["text"],
                "recognition option lacks its independent native ValuePattern")
    for ident in (1010, 1011, 1012):
        require(_equal(nodes.get(str(ident), {}).get("toggle"), 1), "recognition option lacks native TogglePattern")
    return dict(schema=SCHEMA, passed=True, evidence_sha256=digest(raw_report), immutable_options=True,
                ready_result_sha256=RESULT, custom_options=BASIC_CUSTOM, default_options=BASIC_DEFAULT,
                ready_actions_during_other_worker=True, preview_pause_resume_stop=True,
                ordinary_home_stop_verified=True,
                preview_preserves_document=True, preview_blocks_new_inference=True,
                exact_detached_export=True, independent_studio_copy=True,
                extra_inference="one-cancelled-synthetic-basic-pitch-job", physical_audio=False,
                model_quality_accepted=False, dettato_oracle_accepted=False)


def negative_controls(folder, exe_sha, worker_sha, bank_sha, commit, native=None):
    """Mutate retained evidence only; never start a PE, worker or model."""
    root = Path(folder)
    original = parse_json((root / "check.json").read_bytes())
    # First require a real successful positive read, so malformed input cannot
    # make all negative cases look as if they exercised their intended checks.
    verify(root, exe_sha, worker_sha, bank_sha, commit, native)
    mutations = (
        ("scope", lambda r: r.update(physical_audio=True)),
        ("no-started-inference", lambda r: r.update(additional_inference=0)),
        ("unrelated-executable", lambda r: r.update(exe_sha256="0" * 64)),
        ("wrong-source-revision", lambda r: r.update(commit="0" * 40)),
        ("missing-source-binding", lambda r: r["source_files"].pop()),
        ("foreign-child", lambda r: r["worker"].update(parent_pid=r["worker"]["pid"])),
        ("unreaped-child", lambda r: r["worker"].update(exit_code=259)),
        ("no-running-child", lambda r: r["observations"][4].update(child_alive=False)),
        ("no-owned-worker", lambda r: r["observations"][4].update(owned_worker=0)),
        ("blocked-ready-export", lambda r: r["observations"][5]["panel"]["enabled"].update({"116": False})),
        ("blocked-ready-open", lambda r: r["observations"][10]["panel"]["enabled"].update({"124": False})),
        ("preview-never-started", lambda r: r["observations"][6].update(audition_phase=4)),
        ("preview-reset-on-resume", lambda r: r["observations"][8].update(audition_frame=0)),
        ("preview-started-document", lambda r: r["observations"][6]["main"].update(installed=1)),
        ("heavy-start-over-preview", lambda r: r["observations"][1]["panel"]["enabled"].update({"110": True})),
        ("no-defaults-revocation", lambda r: r["options"].update(defaults_revoked_plan=False)),
        ("wrong-visible-custom-option", lambda r: r["options"]["custom"]["controls"]["1001"].update(text="0.5")),
        ("no-native-options-raster", lambda r: r["captures"].pop(0)),
    )
    refused = []
    with tempfile.TemporaryDirectory(prefix="pianino-options-negative-") as temporary:
        trial = Path(temporary)
        for descriptor in original["files"]:
            shutil.copyfile(root / descriptor["file"], trial / descriptor["file"])
        for label, mutate in mutations:
            report = copy.deepcopy(original)
            mutate(report)
            (trial / "check.json").write_text(json.dumps(report, ensure_ascii=False), encoding="utf-8")
            try:
                verify(trial, exe_sha, worker_sha, bank_sha, commit, native)
            except (ValueError, AssertionError, KeyError, TypeError):
                refused.append(label)
            else:
                raise ValueError("recognition options negative control accepted: " + label)
        # Alter the retained plan and honestly update its file descriptor. This
        # must fail on independently rebuilt semantics, not on a stale checksum.
        report = copy.deepcopy(original)
        changed = (trial / "custom-plan.txt").read_bytes().replace(BASIC_CUSTOM.encode(), BASIC_DEFAULT.encode())
        (trial / "custom-plan.txt").write_bytes(changed)
        report["files"] = [row(d["file"], changed) if d["file"] == "custom-plan.txt" else d for d in report["files"]]
        (trial / "check.json").write_text(json.dumps(report, ensure_ascii=False), encoding="utf-8")
        try:
            verify(trial, exe_sha, worker_sha, bank_sha, commit, native)
        except (ValueError, AssertionError):
            refused.append("rehashed-plan-with-wrong-options")
        else:
            raise ValueError("recognition options rehashed wrong plan accepted")
    return dict(count=len(refused), refused=refused, evidence_sha256=digest((root / "check.json").read_bytes()),
                executes_pe=False, starts_inference=False)


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("exe_sha256")
    parser.add_argument("worker_sha256")
    parser.add_argument("bank_sha256")
    parser.add_argument("commit")
    parser.add_argument("--native", type=Path)
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    native = parse_json(args.native.read_bytes()) if args.native else None
    result = verify(args.folder, args.exe_sha256, args.worker_sha256, args.bank_sha256, args.commit, native)
    if args.negative_controls:
        result["negative_controls"] = negative_controls(args.folder, args.exe_sha256,
            args.worker_sha256, args.bank_sha256, args.commit, native)
    print(json.dumps(result, ensure_ascii=False, indent=2))
