#!/usr/bin/env python3
"""Bind explicit recognition-to-Studio evidence to the exact portable package.

This gate verifies the short pinned fixture and its two edited projects. It
does not accept the historical recognition quality gates or real hardware.
"""
import argparse
import copy
from hashlib import sha256
from pathlib import Path
import re
import struct
import tempfile

from catalog_receipt import _equal
from notifications_receipt import _fixture_png, _png_dimensions
from recognition_options_receipt import (BASIC_DEFAULT, P06_INPUT_BYTES, P06_INPUT_SHA,
    P06_MODEL_SAMPLES, P06_SOURCE_FRAMES, P06_SOURCE_RATE)

SCHEMA = "pianino.recognition-studio.v1"
RESULT = "c9964dce68aa197d49202e4e5d3903f3e013832bdaba298bb87452db3defc424"
MODEL = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
SOURCE_FILES = ("job.manifest", "transcription.mid", "recognition-result.manifest")
PROJECT_FILES = ("recognition-studio-project-first.pianino", "recognition-studio-project-second.pianino")
CAPTURES = ("recognition-studio-ready.png", "recognition-studio-opened.png",
            "recognition-studio-edits-preserved.png", "recognition-studio-resumed.png")
SESSION_FILES = ("recognition-studio-library.pianino", "recognition-studio-session.pns")
SESSION_FIXED = dict(explicit_library_save=True, confirmation_required=True, restarted=True,
                     same_profile=True, saved_edits_restored=True, prior_pin_preserved=True,
                     retained_projects=True, auto_playback=False, clean_exit=True)
FIXED = dict(schema=SCHEMA, passed=True, additional_inference=0, same_process=True,
             isolated_profile=True, saved_project_preserved=True, repeated_save=True,
             foreground_result=True, attempts_preserved=True, staging_preserved=True,
             repeat_reused=True, dirty_score_preserved=True, auto_playback=False,
             queue_close_kept_studio=True, clean_exit=True, working_copies=4)


def digest(data):
    return sha256(data).hexdigest()


def snapshot(installed):
    return dict(installed=installed, active=0, worker=0, kind=1, terminal=1,
                home=0, notes=53, frame=0, audition=0)


def project_bytes(midi, velocity):
    # The native scenario applies V once, then twice to the first original
    # note: pinned track 0 / event 3, velocity 80. No mix, other edit or path.
    name = b"transcription.mid"
    payload = (b"PNPROJ01MIDI" + struct.pack("<4I", 1, len(name), len(midi), 1)
               + sha256(midi).digest() + name + midi
               + struct.pack("<HIIBBQqBB", 0, 3, 0, 0, velocity, 0, 0, 0, 0))
    return payload + sha256(payload).digest()


def resumed_snapshot():
    return dict(snapshot(1), kind=5, edits=1, velocity=82, saved=1, linked=1, transport="Ready")


def session_bytes(project_hash, previous_hash):
    # Existing PNSTUD01: the explicit saved library Choice and the earlier
    # detached Switch pin. No new state format or implicit library write.
    payload = (b"PNSTUD01\x03" + struct.pack("<Q", 1) + bytes.fromhex(project_hash)
               + struct.pack("<Q", 0) + bytes.fromhex(previous_hash))
    return payload + sha256(payload).digest()


def _manifest(data, header, keys):
    if len(data) > 4096:
        raise ValueError("oversized recognition source manifest")
    lines = data.decode("utf-8").splitlines()
    if (not data.endswith(b"\n") or len(lines) != len(keys) + 1 or lines[0] != header
            or any(not line.startswith(key + "=") for line, key in zip(lines[1:], keys))):
        raise ValueError("recognition source manifest is not canonical")
    fields = dict(zip(keys, (line.split("=", 1)[1] for line in lines[1:])))
    canonical = header + "\n" + "".join(f"{key}={fields[key]}\n" for key in keys)
    if data != canonical.encode("utf-8"):
        raise ValueError("recognition source manifest encoding differs")
    return fields


def _positive(value, maximum):
    if (not isinstance(value, str) or not re.fullmatch(r"[1-9][0-9]*", value)
            or not 1 <= int(value) <= maximum):
        raise ValueError("invalid recognition source size")


def explicit_job(source_hash):
    inputs = f"input.bytes={P06_INPUT_BYTES}\ninput.sha256={source_hash}\n"
    selection = (f"selection=wav-frames\nsource.bytes={P06_INPUT_BYTES}\nsource.sha256={source_hash}\n"
                 f"source.rate={P06_SOURCE_RATE}\nsource.frames={P06_SOURCE_FRAMES}\nselection.start-us=0\n"
                 f"selection.end-us=end\nselection.first-frame=0\nselection.end-frame={P06_SOURCE_FRAMES}\n")
    plan = ("PIANINO-RECOGNITION-ADD-PLAN-4\n" + inputs
            + f"samples={P06_MODEL_SAMPLES}\nengine=basic-pitch\noptions={BASIC_DEFAULT}\n" + selection + "writes=none\n").encode()
    ident = digest(plan)[:32]
    return (f"PIANINO-RECOGNITION-JOB-4\nid={ident}\n" + inputs
            + f"engine=basic-pitch\nmodel.sha256={MODEL}\noptions={BASIC_DEFAULT}\n" + selection).encode(), ident


def verify(native, frame_root, exe_sha, worker_sha, bank_sha):
    proof = native.get("studio_result")
    if not isinstance(proof, dict) or any(not _equal(proof.get(key), value) for key, value in FIXED.items()):
        raise ValueError("missing successful same-process recognition Studio proof")
    for field, expected in (("neon_sha256", exe_sha), ("worker_sha256", worker_sha),
                            ("bank_sha256", bank_sha), ("result_sha256", RESULT)):
        if not re.fullmatch(r"[0-9a-f]{64}", expected) or proof.get(field) != expected:
            raise ValueError(f"recognition Studio {field} differs from tested package")
    if (native.get("result_sha256") != RESULT or native.get("notes") != 53
            or native.get("attempts") != 3
            or not _equal(proof.get("working_midi_sha256"), [RESULT] * 4)
            or not _equal(proof.get("snapshots"), [snapshot(n) for n in (1, 2, 3)])):
        raise ValueError("recognition Studio result/playback observations differ")
    root = Path(frame_root)
    source_root = root / "recognition-studio-source"
    source = {name: (source_root / name).read_bytes() for name in SOURCE_FILES}
    if (set(path.name for path in source_root.iterdir()) != set(SOURCE_FILES)
            or not _equal(proof.get("source_files"), {name: digest(data) for name, data in source.items()})
            or digest(source["transcription.mid"]) != RESULT):
        raise ValueError("recognition immutable source publication differs")
    source_hash = native.get("source_sha256", "")
    expected_job, expected_id = explicit_job(source_hash)
    if (source_hash != P06_INPUT_SHA or source["job.manifest"] != expected_job
            or native.get("job_id") != expected_id or native.get("options") != BASIC_DEFAULT):
        raise ValueError("recognition immutable job identity differs")
    outcome = _manifest(source["recognition-result.manifest"], "PIANINO-RECOGNITION-OUTCOME-1",
                        ("job.sha256", "attempt", "status", "samples", "notes", "result.bytes", "result.sha256"))
    expected = dict(outcome, **{"job.sha256": digest(source["job.manifest"]), "attempt": "3",
                               "status": "ready", "notes": "53", "result.sha256": RESULT,
                               "result.bytes": str(len(source["transcription.mid"]))})
    if outcome != expected:
        raise ValueError("recognition outcome no longer binds the exact job/attempt/result")
    if outcome["samples"] != str(P06_MODEL_SAMPLES):
        raise ValueError("recognition result source frames/inference sample clock differs")
    projects = {name: (root / name).read_bytes() for name in PROJECT_FILES}
    if not _equal(proof.get("project_files"), {name: digest(data) for name, data in projects.items()}):
        raise ValueError("recognition edited project checksums differ")
    for name, velocity in zip(PROJECT_FILES, (81, 82)):
        if projects[name] != project_bytes(source["transcription.mid"], velocity):
            raise ValueError("recognition Save lost the original MIDI or an independent edit")
    session = proof.get("session")
    if not isinstance(session, dict) or any(not _equal(session.get(key), value)
                                           for key, value in SESSION_FIXED.items()):
        raise ValueError("missing explicit recognition library Save/Close/Continue proof")
    choice = dict(id=1, sha256=digest(projects[PROJECT_FILES[1]]), frame=0)
    pin = dict(sha256=digest(projects[PROJECT_FILES[0]]), link=None)
    if (not _equal(session.get("choice"), choice) or not _equal(session.get("prior_pin"), pin)
            or not _equal(session.get("readback"), dict(opened=choice, draft=pin))
            or not _equal(session.get("snapshot"), resumed_snapshot())):
        raise ValueError("continued recognition Choice, previous pin or saved edits differ")
    session_files = {name: (root / name).read_bytes() for name in SESSION_FILES}
    if (not _equal(session.get("files"), {name: digest(data) for name, data in session_files.items()})
            or session_files[SESSION_FILES[0]] != projects[PROJECT_FILES[1]]
            or session_files[SESSION_FILES[1]] != session_bytes(choice["sha256"], pin["sha256"])):
        raise ValueError("recognition session readback lost the exact project or previous pin")
    geometry = proof.get("geometry", {})
    dpi = geometry.get("layout_dpi")
    if (type(dpi) is not int or not 1 <= dpi <= 768
            or any(not _equal(geometry.get(key), value) for key, value in
                   dict(controls=38, overlaps=0, labels_fitted=28, fonts_checked=38,
                        preview_only=False, client=[764 * dpi // 96, 570 * dpi // 96]).items())):
        raise ValueError("recognition Studio controls are missing or clipped")
    captures = proof.get("captures")
    if (not isinstance(captures, list) or len(captures) != len(CAPTURES)
            or [p.get("file") if isinstance(p, dict) else None for p in captures] != list(CAPTURES)):
        raise ValueError("recognition Studio rendered frames are missing")
    for row, name in zip(captures, CAPTURES):
        data = (root / name).read_bytes()
        dimensions = _png_dimensions(data)
        if (digest(data) != row.get("sha256") or list(dimensions) != [row.get("width"), row.get("height")]
                or type(row.get("colors")) is not int or row["colors"] < 8
                or row.get("theme") not in ("neon", "system-high-contrast")):
            raise ValueError("recognition Studio frame bytes differ")
        if name in (CAPTURES[1], CAPTURES[3]):
            if (row.get("capture") != "WM_PRINTCLIENT/owned destination; exact submitted bytes"
                    or not _equal(row.get("matched_pixels"), dimensions[0] * dimensions[1])
                    or any(row.get(key) is not True for key in ("same_owner_capture", "foreground", "visible"))
                    or row["colors"] < 16
                    or not 400 <= dimensions[0] <= 4096 or not 300 <= dimensions[1] <= 2160):
                raise ValueError("recognition result lacks its actual Studio client raster")
        elif list(dimensions) != geometry["client"] or row.get("capture_flags") not in (1, 3):
            raise ValueError("recognition queue frame geometry differs")
    return dict(schema=SCHEMA, explicit_open_verified=True, same_process=True,
                no_extra_inference=True, no_autoplay=True, dirty_score_preserved=True,
                independent_project_saves_verified=True, result_sha256=RESULT,
                source_files=proof["source_files"], project_files=proof["project_files"],
                session_continuation_verified=True, prior_session_pin_preserved=True,
                session_files=session["files"],
                musical_quality_accepted=False)


def self_test():
    midi = (Path(__file__).resolve().parents[2] / "fixtures/p06-transcribed.mid").read_bytes()
    assert digest(midi) == RESULT
    source_hash = P06_INPUT_SHA
    job, job_id = explicit_job(source_hash)
    outcome = (f"PIANINO-RECOGNITION-OUTCOME-1\njob.sha256={digest(job)}\nattempt=3\n"
               f"status=ready\nsamples={P06_MODEL_SAMPLES}\nnotes=53\nresult.bytes={len(midi)}\nresult.sha256={RESULT}\n").encode()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        source_root = root / "recognition-studio-source"
        source_root.mkdir()
        source = dict(zip(SOURCE_FILES, (job, midi, outcome)))
        projects = dict(zip(PROJECT_FILES, (project_bytes(midi, 81), project_bytes(midi, 82))))
        for name, data in source.items():
            (source_root / name).write_bytes(data)
        for name, data in projects.items():
            (root / name).write_bytes(data)
        choice = dict(id=1, sha256=digest(projects[PROJECT_FILES[1]]), frame=0)
        pin = dict(sha256=digest(projects[PROJECT_FILES[0]]), link=None)
        session_files = dict(zip(SESSION_FILES, (projects[PROJECT_FILES[1]],
                             session_bytes(choice["sha256"], pin["sha256"]))))
        for name, data in session_files.items():
            (root / name).write_bytes(data)
        session = dict(SESSION_FIXED, choice=choice, prior_pin=pin,
                       readback=dict(opened=choice, draft=pin), snapshot=resumed_snapshot(),
                       files={name: digest(data) for name, data in session_files.items()})
        captures = []
        for name in CAPTURES:
            main = name in (CAPTURES[1], CAPTURES[3])
            width, height = (880, 520) if main else (764, 570)
            data = _fixture_png(width, height)
            (root / name).write_bytes(data)
            captures.append(dict(file=name, sha256=digest(data), width=width, height=height,
                                 colors=16, theme="neon", **({"capture": "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                                 "matched_pixels": width * height, "same_owner_capture": True,
                                 "foreground": True, "visible": True}
                                 if main else {"capture_flags": 1})))
        proof = dict(FIXED, neon_sha256="b" * 64, worker_sha256="c" * 64, bank_sha256="d" * 64,
                     result_sha256=RESULT, source_files={name: digest(data) for name, data in source.items()},
                     project_files={name: digest(data) for name, data in projects.items()},
                     geometry=dict(layout_dpi=96, controls=38, overlaps=0, labels_fitted=28,
                                   fonts_checked=38, preview_only=False, client=[764, 570]),
                     working_midi_sha256=[RESULT] * 4, snapshots=[snapshot(n) for n in (1, 2, 3)],
                     captures=captures, session=session)
        native = dict(studio_result=proof, result_sha256=RESULT, source_sha256=source_hash, notes=53, attempts=3,
                      job_id=job_id, options=BASIC_DEFAULT)
        negatives = 0

        def check(value):
            return verify(value, root, "b" * 64, "c" * 64, "d" * 64)

        def refused(value):
            nonlocal negatives
            try:
                check(value)
            except (ValueError, OSError):
                negatives += 1
                return
            raise AssertionError("changed recognition Studio proof accepted")

        assert check(native)["musical_quality_accepted"] is False
        refused({key: value for key, value in native.items() if key != "studio_result"})
        for key, wrong in (("additional_inference", 1), ("auto_playback", True),
                           ("neon_sha256", "e" * 64), ("repeated_save", False),
                           ("snapshots", [snapshot(1)]), ("working_copies", 3)):
            changed = copy.deepcopy(native)
            changed["studio_result"][key] = wrong
            refused(changed)
        for name in PROJECT_FILES:
            path = root / name
            path.write_bytes(project_bytes(midi, 83))
            changed = copy.deepcopy(native)
            changed["studio_result"]["project_files"][name] = digest(path.read_bytes())
            refused(changed)
            path.write_bytes(projects[name])
        for key, wrong in (("capture", "cross-process memory HDC"), ("matched_pixels", 0),
                           ("same_owner_capture", False), ("foreground", False), ("visible", False)):
            changed = copy.deepcopy(native)
            changed["studio_result"]["captures"][1][key] = wrong
            refused(changed)
        for key, wrong in (("explicit_library_save", False), ("confirmation_required", False),
                           ("restarted", False), ("same_profile", False), ("saved_edits_restored", False),
                           ("prior_pin_preserved", False), ("retained_projects", False),
                           ("auto_playback", True), ("clean_exit", False),
                           ("choice", dict(choice, id=2)), ("prior_pin", dict(pin, sha256="e" * 64)),
                           ("readback", dict(opened=choice, draft=None)),
                           ("snapshot", dict(resumed_snapshot(), velocity=80))):
            changed = copy.deepcopy(native)
            changed["studio_result"]["session"][key] = wrong
            refused(changed)
        for name, wrong in ((SESSION_FILES[0], project_bytes(midi, 83)),
                            (SESSION_FILES[1], session_bytes(choice["sha256"], "e" * 64)),
                            (SESSION_FILES[1], session_files[SESSION_FILES[1]][:-1])):
            path = root / name
            path.write_bytes(wrong)
            changed = copy.deepcopy(native)
            changed["studio_result"]["session"]["files"][name] = digest(wrong)
            refused(changed)
            path.write_bytes(session_files[name])
        changed = copy.deepcopy(native)
        changed["studio_result"]["captures"][3]["foreground"] = False
        refused(changed)
        path = source_root / "recognition-result.manifest"
        path.write_bytes(outcome.replace(b"attempt=3", b"attempt=2"))
        changed = copy.deepcopy(native)
        changed["studio_result"]["source_files"][path.name] = digest(path.read_bytes())
        refused(changed)
        path.write_bytes(outcome)
        (source_root / "input.wav").write_bytes(b"unexpected private attachment")
        refused(native)
    print(f"RECOGNITION_STUDIO_RECEIPT_PASS exact package/source, repeated saves, explicit session, {negatives} negative checks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", required=True)
    parser.parse_args()
    self_test()
