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

from accessibility_receipt import node_bounds, parse_json, require
from browser_receipt import png_pixels
from catalog_receipt import _equal
from recognition_options_receipt import (BASIC_CUSTOM, BASIC_DEFAULT, P06_INPUT_BYTES, P06_INPUT_SHA,
    P06_MODEL_SAMPLES, P06_SOURCE_FRAMES, P06_SOURCE_RATE, parse_options)

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.recognition-options.native.v1"
SUBDIR = "recognition-options"
CLASS = "Pianino.Neon.Recognition.M1"
OPTIONS_CLASS = "Pianino.Neon.Recognition.Options"
OPTIONS_CAPTION = "Pianino Studio · Параметры распознавания"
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
        "rust/baseline/tools/accessibility_receipt.py",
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
            # ZipInfo normalizes separators on Windows and truncates NULs.
            # Validate the archived spelling, never a repaired path alias.
            require(name == member.orig_filename
                    and not member.is_dir() and not member.flag_bits & 1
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


def options_accessibility(bound, snapshot, native):
    """Compare the real Win32 provider with independently captured HWNDs.

    BindNativeSettings returns the native Window separately; Snapshot includes
    its decimal child IDs only. Neither is the custom canvas provider rooted
    at ``pianino.studio``. Runtime IDs stay opaque and are checked for uniqueness;
    the explicit UIA NativeWindowHandle and ClassName bind the actual HWNDs.
    """
    pid = native.get("pid")
    require(type(pid) is int and pid > 0 and native.get("class") == OPTIONS_CLASS
            and isinstance(bound, dict) and isinstance(snapshot, dict)
            and snapshot.get("process_id") == pid, "recognition native UIA root process differs")
    identities, handles = set(), set()

    def node(value, control, kind, klass, name, interactive):
        require(isinstance(value, dict) and value.get("process_id") == pid
                and value.get("framework") == "Win32" and isinstance(value.get("class_name"), str)
                and value["class_name"].casefold() == klass.casefold()
                and value.get("control_type") == kind and value.get("name") == name
                and value.get("parent") == "", "recognition native UIA role, label or parent differs")
        hwnd, identity = value.get("native_window_handle"), value.get("runtime_id")
        require(type(hwnd) is int and hwnd > 0 and hwnd == control.get("hwnd") and hwnd not in handles,
                "recognition native UIA HWND differs or is duplicated")
        require(isinstance(identity, list) and 2 <= len(identity) <= 16
                and all(type(part) is int for part in identity) and tuple(identity) not in identities,
                "recognition native UIA runtime identity differs or is duplicated")
        handles.add(hwnd); identities.add(tuple(identity))
        require(value.get("enabled") is control.get("enabled", True) and value.get("enabled") is True
                and value.get("focusable") is interactive and type(value.get("focused")) is bool
                and value.get("control") is True and value.get("content") is interactive
                and value.get("offscreen") is False and value.get("bounds_empty") is False,
                "recognition native UIA state differs")
        patterns = value.get("patterns")
        require(isinstance(patterns, list) and len(patterns) <= 32
                and all(type(pattern) is int and 10000 <= pattern <= 10100 for pattern in patterns)
                and len(set(patterns)) == len(patterns), "recognition native UIA pattern inventory differs")
        return node_bounds(value), set(patterns)

    require(bound.get("automation_id") == "", "recognition native UIA root was replaced by another provider")
    outer, patterns = node(bound, native, 50032, OPTIONS_CLASS, OPTIONS_CAPTION, True)
    require({10009, 10016} <= patterns, "recognition native UIA window patterns are absent")
    origin = native.get("client_origin")
    require(isinstance(origin, list) and len(origin) == 2 and all(type(n) is int for n in origin),
            "recognition native client origin is missing")
    width, height = native["geometry"]["client"]
    require(outer[0] <= origin[0] and outer[1] <= origin[1]
            and origin[0] + width <= outer[0] + outer[2]
            and origin[1] + height <= outer[1] + outer[3],
            "recognition native UIA root does not contain the captured client")
    rows = snapshot.get("nodes")
    require(isinstance(rows, list) and len(rows) == len(OPTION_IDS)
            and all(isinstance(value, dict) and isinstance(value.get("automation_id"), str) for value in rows)
            and sorted(value.get("automation_id", "") for value in rows) == sorted(map(str, OPTION_IDS)),
            "recognition native UIA child closure differs")
    result = {value["automation_id"]: value for value in rows}
    edits = {1001: 210, 1002: 211, 1003: 212, 1004: 214, 1005: 215, 1006: 213}
    for ident in OPTION_IDS:
        key = str(ident)
        value, control = result[key], native["controls"][key]
        editable, checkbox, button = ident in edits, ident in (1010, 1011, 1012), ident in (1020, 1021, 1022)
        kind, klass = (50004, "Edit") if editable else (50002, "Button") if checkbox else (
            (50000, "Button") if button else (50020, "Static"))
        label = native["controls"][str(edits[ident])]["text"] if editable else control["text"]
        bounds, patterns = node(value, control, kind, klass, label, editable or checkbox or button)
        left, top, right, bottom = control["rect"]
        require(bounds == [origin[0] + left, origin[1] + top, right - left, bottom - top],
                "recognition native UIA control geometry differs from Win32")
        if editable:
            require(10002 in patterns and value.get("value") == control["text"]
                    and value.get("value_readonly") is False,
                    "recognition option lacks its independent native ValuePattern")
            if 10014 in patterns:
                require(value.get("document_text") == control["text"] and value.get("document_complete") is True
                        and value.get("document_readonly") is False,
                        "recognition native option TextPattern disagrees with its value")
        if checkbox:
            require(10015 in patterns and type(value.get("toggle")) is int
                    and value["toggle"] == control["checked"],
                    "recognition option lacks its independent native TogglePattern")
        if button:
            require(10000 in patterns, "recognition native option button lacks InvokePattern")
    require(isinstance(snapshot.get("focused"), str) and snapshot["focused"] in {"", *result},
            "recognition native UIA focus escaped its bound panel")
    return result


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
    options_accessibility(replies[0]["result"], replies[1]["result"], options["default"])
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
    # Exercise the native-window contract on copies of the actual successful
    # UIA replies. This tests semantics directly, independently of file hashes;
    # the original full report and transcript were verified above.
    transcript = [parse_json(raw) for raw in
                  (root / "accessibility-client-transcript.jsonl").read_bytes().splitlines()]
    bound, snapshot = transcript[1]["result"], transcript[2]["result"]
    def option(snapshot, ident):
        return next(value for value in snapshot["nodes"] if value["automation_id"] == str(ident))
    uia_mutations = (
        ("uia-foreign-root-pid", lambda b, s: b.update(process_id=b["process_id"] + 1)),
        ("uia-foreign-root-hwnd", lambda b, s: b.update(native_window_handle=b["native_window_handle"] + 1)),
        ("uia-foreign-root-class", lambda b, s: b.update(class_name=CLASS)),
        ("uia-wrong-root-role", lambda b, s: b.update(control_type=50033)),
        ("uia-wrong-root-id", lambda b, s: b.update(automation_id="pianino.studio")),
        ("uia-foreign-child-hwnd", lambda b, s: option(s, 1001).update(native_window_handle=1)),
        ("uia-foreign-child-pid", lambda b, s: option(s, 1001).update(process_id=b["process_id"] + 1)),
        ("uia-missing-child", lambda b, s: s["nodes"].pop()),
        ("uia-duplicate-id", lambda b, s: option(s, 1001).update(automation_id="1002")),
        ("uia-duplicate-runtime", lambda b, s: option(s, 1001).update(runtime_id=option(s, 1002)["runtime_id"])),
        ("uia-missing-value-pattern", lambda b, s: option(s, 1001).update(patterns=[10014])),
        ("uia-wrong-value", lambda b, s: option(s, 1001).update(value="0.65")),
        ("uia-wrong-toggle", lambda b, s: option(s, 1010).update(toggle=0)),
        ("uia-missing-invoke-pattern", lambda b, s: option(s, 1020).update(patterns=[])),
        ("uia-changed-geometry", lambda b, s: option(s, 1001).update(bounds=[0, 0, 1, 1])),
        ("uia-stale-parent", lambda b, s: option(s, 1001).update(parent="closed-window")),
    )
    for label, mutate in uia_mutations:
        changed_bound, changed_snapshot = copy.deepcopy(bound), copy.deepcopy(snapshot)
        mutate(changed_bound, changed_snapshot)
        try:
            options_accessibility(changed_bound, changed_snapshot, original["options"]["default"])
        except ValueError:
            refused.append(label)
        else:
            raise ValueError("recognition options native UIA negative control accepted: " + label)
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
