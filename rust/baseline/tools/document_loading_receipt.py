#!/usr/bin/env python3
"""Strict native evidence for bounded startup, saved-catalog and session reads."""
import argparse
import copy
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import struct
import tempfile

from catalog_receipt import _equal, _strict_json
from notifications_receipt import _fixture_png, _png_dimensions


SCHEMA = "pianino.document-loading.native.v1"
CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"
FIXTURES = {
    "loading-startup.mid": ("t10-chords.mid", "966650e6c845aaaa9140508ed19bbdd28bd56e94ec0de3f7fdea18382680dc8c"),
    "loading-session.autoplay": ("t08-tail.autoplay", "a34d4c949295740f8d11ca069ad85c9537260e267759bbfdbcdaa50b04e7cf15"),
    "loading-current.mid": ("p06-dusk.mid", "17075070151d1902ff79eefd74b0b7fbb113798e0bfa3c8cc084d35ab3f91421"),
}
FILES = tuple(FIXTURES) + ("loading-session-library.pnlib", "loading-session-paused.pns", "loading-session-newer.pns")
CATALOG_FRAMES = ("loading-catalog-held.png", "loading-catalog-stale.png")
FRAMES = CATALOG_FRAMES + ("loading-startup-failed.png", "loading-startup-held.png",
                           "loading-startup-cancelled.png", "loading-session-held.png")
IDENTITIES = ("commit", "exe_sha256", "midi_sha256", "bank_sha256")
FIXED = dict(schema=SCHEMA, fixture_only=True, physical_input=False,
             physical_sound=False, live_network_verified=False)


def snapshot(step, kind, terminal, installed, cancelled, failed, notes, events,
             home, link, frame=0, phase=0):
    return dict(step=step, values=dict(
        active=int(terminal == 0), worker=int(terminal == 0), installed=installed,
        cancelled=cancelled, failed=failed, kind=kind, phase=phase, terminal=terminal,
        notes=notes, events=events, audio=0, frame=frame, home=home, link=link, state="Ready"))


CATALOG = (
    snapshot("catalog-held", 4, 0, 1, 0, 0, 83, -1, 0, 0, phase=2),
    snapshot("catalog-cancelled", 4, 2, 1, 1, 0, 83, -1, 0, 0),
    snapshot("catalog-stale-held", 4, 0, 1, 1, 0, 83, -1, 0, 0, phase=2),
    snapshot("catalog-stale-refused", 4, 3, 1, 1, 1, 83, -1, 0, 0),
    snapshot("catalog-retry-held", 4, 0, 1, 1, 1, 83, -1, 0, 0, phase=2),
    snapshot("catalog-installed", 4, 1, 2, 1, 1, 2, 4, 0, 1),
)
STARTUP = (
    snapshot("startup-missing", 3, 3, 0, 0, 1, 0, -1, 1, 0),
    snapshot("startup-release-held", 3, 0, 0, 0, 0, 0, -1, 1, 0, phase=2),
    snapshot("startup-released", 3, 1, 1, 0, 0, 6, -1, 0, 0),
    snapshot("startup-cancel-held", 3, 0, 0, 0, 0, 0, -1, 1, 0, phase=2),
    snapshot("startup-cancelled", 3, 2, 0, 1, 0, 0, -1, 1, 0),
    snapshot("startup-close-held", 3, 0, 0, 0, 0, 0, -1, 1, 0, phase=2),
)


def session_snapshots(frame):
    return (
        snapshot("session-file-refused", 5, 3, 1, 0, 1, 30, -1, 0, 0),
        snapshot("session-held", 5, 0, 1, 0, 1, 30, -1, 0, 0, phase=2),
        snapshot("session-cancelled", 5, 2, 1, 1, 1, 30, -1, 0, 0),
        snapshot("session-stale-held", 5, 0, 1, 1, 1, 30, -1, 0, 0, phase=2),
        snapshot("session-stale-refused", 5, 3, 1, 1, 2, 30, -1, 0, 0),
        snapshot("session-retry-held", 5, 0, 1, 1, 2, 30, -1, 0, 0, phase=2),
        snapshot("session-installed", 5, 1, 2, 1, 2, 2, 4, 0, 2, frame),
    )


def _base(proof):
    if (not isinstance(proof, dict) or proof.get("passed") is not True
            or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False or proof.get("physical_sound") is not False):
        raise ValueError("missing successful native loader window proof")
    loading = proof.get("document_loading")
    if not isinstance(loading, dict) or any(not _equal(loading.get(key), value) for key, value in FIXED.items()):
        raise ValueError("loader evidence is incomplete or overclaims acceptance")
    for key in IDENTITIES:
        value = proof.get(key)
        length = 40 if key == "commit" else 64
        if (not isinstance(value, str) or re.fullmatch(rf"[0-9a-f]{{{length}}}", value) is None
                or loading.get(key) != value):
            raise ValueError(f"loader {key} differs from the exact window proof")
    return loading


def _captures(proof, root, rows, names):
    if not isinstance(rows, list) or [r.get("file") if isinstance(r, dict) else None for r in rows] != list(names):
        raise ValueError("loader rendered frames are missing or reordered")
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    for row, name in zip(rows, names):
        if (set(row) != fields or row["state"] != "Ready" or row["capture"] != CAPTURE
                or any(type(row[k]) is not int for k in ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"], row["dpi"]) != (880, 520, 96)
                or not 8 <= row["colors"] <= row["sampled"]
                or not 10 <= row["bright"] <= row["nonblack"] <= row["sampled"] or row["nonblack"] < 100):
            raise ValueError(f"loader frame geometry or pixels differ: {name}")
        data = (root / name).read_bytes()
        if sha256(data).hexdigest() != row["sha256"] or _png_dimensions(data) != (880, 520):
            raise ValueError(f"loader frame bytes differ: {name}")
        surfaces = [s for s in proof.get("client_surfaces", []) if isinstance(s, dict) and s.get("name") == name[:-4]]
        expected = dict(name=name[:-4], width=880, height=520, matched=880 * 520,
                        recovered=False, direct=True, same_owner_capture=True)
        if not _equal(surfaces, [expected]):
            raise ValueError(f"loader frame lacks its owned-client comparison: {name}")


def _roundtrips(rows, names):
    if not isinstance(rows, list) or len(rows) != len(names):
        raise ValueError("missing loader UI roundtrip groups")
    for row, name in zip(rows, names):
        if not isinstance(row, dict) or set(row) != {"step", "milliseconds"} or row["step"] != name:
            raise ValueError("loader UI roundtrip identity differs")
        samples = row["milliseconds"]
        if (not isinstance(samples, list) or len(samples) != 6
                or any(type(v) not in (int, float) or not math.isfinite(v) or not 0 <= v < 2000 for v in samples)):
            raise ValueError("loader UI roundtrips are missing, invalid or blocked")


def _mutated_digest(data):
    changed = bytearray(data)
    changed[-1] ^= 1
    return sha256(changed).hexdigest()


def _catalog_metadata(proof, root):
    library = (root / "catalog-material-library.pnlib").read_bytes()
    saved = (root / "catalog-material-saved.pianino").read_bytes()
    if not library or not saved:
        raise ValueError("missing saved catalog fixtures")
    index_hash = sha256(library).hexdigest()
    return dict(library_sha256_before=index_hash, saved_sha256=sha256(saved).hexdigest(),
                studio_sha256_before=proof["midi_sha256"],
                studio_sha256_after_cancel=proof["midi_sha256"],
                library_mutated_sha256=_mutated_digest(library),
                studio_sha256_after_stale=proof["midi_sha256"],
                library_sha256_after=index_hash, files_unchanged=True)


def verify_catalog_loading(proof, frame_root):
    """Also required by the focused material proof, without accepting a full run."""
    loading = _base(proof)
    root = Path(frame_root)
    snapshots = loading.get("snapshots")
    captures = loading.get("captures")
    timings = loading.get("roundtrips")
    if not all(isinstance(rows, list) and all(isinstance(r, dict) for r in rows)
               for rows in (snapshots, captures, timings)):
        raise ValueError("malformed loader catalog transcript")
    if not _equal([r for r in snapshots if str(r.get("step", "")).startswith("catalog-")], list(CATALOG)):
        raise ValueError("saved catalog loader transcript differs")
    if not _equal(loading.get("catalog"), _catalog_metadata(proof, root)):
        raise ValueError("saved catalog cancellation or stale-index identities differ")
    _roundtrips([r for r in timings if r.get("step") == "catalog-held"], ("catalog-held",))
    _captures(proof, root, [r for r in captures if str(r.get("file", "")).startswith("loading-catalog-")], CATALOG_FRAMES)
    return dict(native_checks=len(CATALOG), rendered_windows=2, cancel_verified=True,
                stale_library_refused=True, explicit_retry_installed_once=True)


def _files(loading, root):
    rows = loading.get("files")
    if not isinstance(rows, list) or len(rows) != len(FILES):
        raise ValueError("loader fixture manifest is incomplete")
    result = {}
    for row, name in zip(rows, FILES):
        if not isinstance(row, dict) or set(row) != {"file", "sha256"} or row["file"] != name:
            raise ValueError("loader fixture names differ")
        data = (root / name).read_bytes()
        if not 1 <= len(data) <= 16384 or sha256(data).hexdigest() != row["sha256"]:
            raise ValueError(f"loader fixture bytes differ: {name}")
        if name in FIXTURES and row["sha256"] != FIXTURES[name][1]:
            raise ValueError(f"loader synthetic source identity differs: {name}")
        result[name] = data
    return result


def _session_record(data, identity, digest):
    if (len(data) not in (121, 161) or data[:8] != b"PNSTUD01" or data[8] not in (3, 7)
            or len(data) != (161 if data[8] == 7 else 121)
            or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("saved session envelope differs")
    actual, = struct.unpack_from("<Q", data, 9)
    frame, = struct.unpack_from("<Q", data, 49)
    if actual != identity or data[17:49].hex() != digest:
        raise ValueError("saved session opened identity differs")
    if data[8] == 7 and struct.unpack_from("<Q", data, 89)[0] == 0:
        raise ValueError("saved session draft link is invalid")
    return frame


def _session_library(data):
    if (not 128 <= len(data) <= 16384 or data[:8] != b"PNMUSIC1"
            or sha256(data[:-32]).digest() != data[-32:]
            or struct.unpack_from("<QII", data, 8) != (3, 2, 0)):
        raise ValueError("session fixture index envelope differs")
    cursor = 24
    for identity, source in ((1, "loading-startup.mid"), (2, "loading-session.autoplay")):
        if (cursor + 41 > len(data) - 32 or struct.unpack_from("<Q", data, cursor)[0] != identity
                or data[cursor + 8] != 0 or data[cursor + 9:cursor + 41].hex() != FIXTURES[source][1]):
            raise ValueError("session fixture index song identity differs")
        cursor += 41
        for _ in range(2):
            if cursor + 4 > len(data) - 32:
                raise ValueError("truncated session library text")
            size, = struct.unpack_from("<I", data, cursor)
            cursor += 4
            if not 1 <= size <= 2048 or cursor + size > len(data) - 32:
                raise ValueError("session library text exceeds its bound")
            data[cursor:cursor + size].decode("utf-8")
            cursor += size
    if cursor != len(data) - 32:
        raise ValueError("session fixture index has unexpected records")


def verify_native_receipt(proof, frame_root):
    loading = _base(proof)
    if proof.get("schema") != "pianino.m1.window.v1":
        raise ValueError("scoped loader evidence cannot accept a portable package")
    expected_keys = set(FIXED) | set(IDENTITIES) | {
        "snapshots", "roundtrips", "captures", "files", "clean_exits", "training", "catalog", "session"}
    if set(loading) != expected_keys:
        raise ValueError("loader evidence has missing or unexpected fields")
    root = Path(frame_root)
    verify_catalog_loading(proof, root)
    files = _files(loading, root)
    _session_library(files["loading-session-library.pnlib"])
    frame = _session_record(files["loading-session-paused.pns"], 2, FIXTURES["loading-session.autoplay"][1])
    if not 13230 <= frame <= 220500 or _session_record(files["loading-session-newer.pns"], 1, FIXTURES["loading-startup.mid"][1]) != 0:
        raise ValueError("saved session fixture cue differs")
    expected = list(CATALOG + STARTUP + session_snapshots(frame))
    if not _equal(loading["snapshots"], expected):
        raise ValueError("loader native terminal, cancellation or document transcript differs")
    _roundtrips(loading["roundtrips"], ("catalog-held", "startup-held", "session-held"))
    _captures(proof, root, loading["captures"], FRAMES)
    exits = [dict(stage=f"startup-{s}", exit_code=0) for s in ("missing", "release", "cancel", "close")]
    if not _equal(loading["clean_exits"], exits) or not _equal(loading["training"], dict(speed=70, fixed=1)):
        raise ValueError("loader startup exits or fixed training options differ")
    index = files["loading-session-library.pnlib"]
    newer = sha256(files["loading-session-newer.pns"]).hexdigest()
    session = dict(library_sha256_before=sha256(index).hexdigest(), record_sha256_before=newer,
                   source_sha256=FIXTURES["loading-session.autoplay"][1],
                   current_sha256=FIXTURES["loading-current.mid"][1], record_sha256_after_cancel=newer,
                   library_mutated_sha256=_mutated_digest(index), record_sha256_after_stale=newer,
                   library_sha256_after=sha256(index).hexdigest(), record_sha256_after_open=newer)
    if not _equal(loading["session"], session):
        raise ValueError("loader session cancellation, stale index or newer global position changed")
    previous = proof.get("session", {})
    linked = dict(first_sha256=FIXTURES["loading-startup.mid"][1], second_sha256=FIXTURES["loading-session.autoplay"][1],
                  startup_sha256=FIXTURES["loading-current.mid"][1], index_sha256=sha256(index).hexdigest(),
                  paused_sha256=sha256(files["loading-session-paused.pns"]).hexdigest(),
                  newer_sha256=newer, paused_frame=frame, after_stale_close_sha256=newer)
    if any(not _equal(previous.get(key), value) for key, value in linked.items()):
        raise ValueError("loader evidence differs from the native displayed-session proof")
    return dict(native_ui_verified=True, native_snapshots=len(expected), rendered_windows=len(FRAMES),
                responsive_roundtrips=18, startup_close_while_pending_verified=True,
                startup_visible_failure_verified=True, startup_fixed_training_verified=True,
                saved_catalog_cancel_retry_verified=True, displayed_session_cancel_retry_verified=True,
                stale_library_refusal_verified=True, session_no_autoplay_verified=True,
                fixture_only=True, physical_input_verified=False, physical_sound_verified=False,
                live_network_verified=False)


def _fixture_frames(proof, root, names):
    """Validator fixtures only; never returned as native application evidence."""
    for name in names:
        data = _fixture_png(880, 520)
        (root / name).write_bytes(data)
        proof["document_loading"]["captures"].append(dict(
            file=name, width=880, height=520, dpi=96, state="Ready", capture=CAPTURE,
            sha256=sha256(data).hexdigest(), colors=9, nonblack=101, bright=11, sampled=200))
        proof.setdefault("client_surfaces", []).append(dict(name=name[:-4], width=880, height=520,
                                                            matched=880 * 520, recovered=False,
                                                            direct=True, same_owner_capture=True))


def fixture_catalog_loading(proof, root):
    loading = dict(FIXED, **{k: proof[k] for k in IDENTITIES}, snapshots=copy.deepcopy(list(CATALOG)),
                   captures=[], files=[], clean_exits=[], roundtrips=[dict(step="catalog-held", milliseconds=[1.0] * 6)])
    proof["document_loading"] = loading
    loading["catalog"] = _catalog_metadata(proof, root)
    _fixture_frames(proof, root, CATALOG_FRAMES)
    return loading


def self_test():
    from catalog_material_receipt import _project_fixture, _library_fixture
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     physical_input=False, physical_sound=False, commit="a" * 40,
                     exe_sha256="b" * 64, midi_sha256="c" * 64, bank_sha256="d" * 64,
                     client_surfaces=[])
        project = _project_fixture()
        (root / "catalog-material-saved.pianino").write_bytes(project)
        (root / "catalog-material-library.pnlib").write_bytes(_library_fixture(project))
        loading = fixture_catalog_loading(proof, root)
        fixtures = Path(__file__).resolve().parents[2] / "fixtures"
        data = {name: (fixtures / original).read_bytes() for name, (original, _) in FIXTURES.items()}
        index = b"PNMUSIC1" + struct.pack("<QII", 3, 2, 0)
        for identity, source in ((1, "loading-startup.mid"), (2, "loading-session.autoplay")):
            index += struct.pack("<QB", identity, 0) + bytes.fromhex(FIXTURES[source][1])
            for text in (f"Fixture {identity}", f"C:\\CI\\{source}"):
                encoded = text.encode()
                index += struct.pack("<I", len(encoded)) + encoded
        data["loading-session-library.pnlib"] = index + sha256(index).digest()
        for name, identity, source, frame in (("paused", 2, "loading-session.autoplay", 44100),
                                                ("newer", 1, "loading-startup.mid", 0)):
            record = (b"PNSTUD01\x07" + struct.pack("<Q", identity) + bytes.fromhex(FIXTURES[source][1])
                      + struct.pack("<Q", frame) + b"e" * 32 + struct.pack("<Q", 1)
                      + bytes.fromhex(FIXTURES["loading-startup.mid"][1]))
            data[f"loading-session-{name}.pns"] = record + sha256(record).digest()
        for name in FILES:
            (root / name).write_bytes(data[name])
            loading["files"].append(dict(file=name, sha256=sha256(data[name]).hexdigest()))
        loading["snapshots"] += copy.deepcopy(list(STARTUP + session_snapshots(44100)))
        loading["roundtrips"] += [dict(step=s, milliseconds=[1.0] * 6) for s in ("startup-held", "session-held")]
        loading["clean_exits"] = [dict(stage=f"startup-{s}", exit_code=0) for s in ("missing", "release", "cancel", "close")]
        loading["training"] = dict(speed=70, fixed=1)
        index_hash = sha256(data["loading-session-library.pnlib"]).hexdigest()
        newer = sha256(data["loading-session-newer.pns"]).hexdigest()
        loading["session"] = dict(library_sha256_before=index_hash, record_sha256_before=newer,
                                  source_sha256=FIXTURES["loading-session.autoplay"][1], current_sha256=FIXTURES["loading-current.mid"][1],
                                  record_sha256_after_cancel=newer, library_mutated_sha256=_mutated_digest(data["loading-session-library.pnlib"]),
                                  record_sha256_after_stale=newer, library_sha256_after=index_hash, record_sha256_after_open=newer)
        proof["session"] = dict(first_sha256=FIXTURES["loading-startup.mid"][1], second_sha256=FIXTURES["loading-session.autoplay"][1],
                                startup_sha256=FIXTURES["loading-current.mid"][1], index_sha256=index_hash,
                                paused_sha256=sha256(data["loading-session-paused.pns"]).hexdigest(), newer_sha256=newer,
                                paused_frame=44100, after_stale_close_sha256=newer)
        _fixture_frames(proof, root, FRAMES[2:])
        assert verify_native_receipt(proof, root)["native_snapshots"] == 19
        rejected = 0

        def refusal(changed):
            nonlocal rejected
            try:
                verify_native_receipt(changed, root)
            except (ValueError, OSError, UnicodeError, KeyError, TypeError):
                rejected += 1
            else:
                raise AssertionError("changed loader evidence was accepted")

        for key in IDENTITIES:
            changed = copy.deepcopy(proof)
            changed[key] = "f" * len(changed[key])
            refusal(changed)
        for index, row in enumerate(loading["snapshots"]):
            for key, value in row["values"].items():
                changed = copy.deepcopy(proof)
                changed["document_loading"]["snapshots"][index]["values"][key] = value + 1 if type(value) is int else "changed"
                refusal(changed)
        for field in ("snapshots", "roundtrips", "captures", "files", "clean_exits"):
            changed = copy.deepcopy(proof)
            changed["document_loading"][field].pop()
            refusal(changed)
        for value in (True, -1, 2000, float("nan"), float("inf")):
            changed = copy.deepcopy(proof)
            changed["document_loading"]["roundtrips"][0]["milliseconds"][0] = value
            refusal(changed)
        for section in ("catalog", "session", "training"):
            for key in loading[section]:
                changed = copy.deepcopy(proof)
                value = changed["document_loading"][section][key]
                changed["document_loading"][section][key] = False if value is True else 0 if type(value) is int else "0" * 64
                refusal(changed)
        for name in FILES + FRAMES:
            path = root / name
            original = path.read_bytes()
            path.write_bytes(original + b"\0")
            refusal(proof)
            path.write_bytes(original)
        changed = copy.deepcopy(proof)
        changed["schema"] = "pianino.catalog-material.window.v1"
        refusal(changed)
        print(f"DOCUMENT_LOADING_RECEIPT_SELF_TEST_PASS 19 snapshots, 6 frames, 18 roundtrips; {rejected} altered receipts rejected; synthetic fixtures only")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", type=Path)
    parser.add_argument("--frames", type=Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test or args.receipt is None:
        self_test()
    else:
        proof = _strict_json(args.receipt.read_bytes().lstrip(b"\xef\xbb\xbf"))
        print(json.dumps(verify_native_receipt(proof, args.frames or args.receipt.parent), indent=2))
