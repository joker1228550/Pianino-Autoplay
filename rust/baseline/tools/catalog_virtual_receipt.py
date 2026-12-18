#!/usr/bin/env python3
"""Strict Virtual Piano fixture UI receipt; no live provider or physical-device claim."""
import argparse
import base64
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile

from catalog_receipt import _equal, _strict_json
from catalog_material_receipt import Reader
from notifications_receipt import _fixture_png, _png_dimensions

EXPECTED = (
    ('Virtual opens private My Music', 'studio', 190, 1),
    ('Virtual opens collection picker', 'studio', 240, 1),
    ('Virtual names first collection', 'studio', 241, 1),
    ('Virtual first name accepted', 'studio', 241, 0),
    ('Virtual first collection exists', 'studio', 242, 1),
    ('Virtual names second collection', 'studio', 241, 1),
    ('Virtual second name accepted', 'studio', 241, 0),
    ('Virtual two collections exist', 'studio', 242, 2),
    ('Virtual closes collection picker', 'studio', 240, 0),
    ('Virtual returns to Studio', 'studio', 190, 0),
    ('Virtual catalog opens explicitly', 'catalog', 0, 1),
    ('Virtual initial Studio has 83 notes', 'catalog', 34, 83),
    ('Virtual initial Studio is clean', 'catalog', 36, 0),
    ('Virtual initial Studio is Ready', 'catalog', 37, 0),
    ('Virtual selects VP search source', 'catalog', 6, 6),
    ('Virtual search finishes', 'catalog', 3, 0),
    ('Virtual search contains two cards', 'catalog', 2, 2),
    ('Virtual first row selected', 'catalog', 12, 0),
    ('Virtual selected provider is VP', 'catalog', 78, 2),
    ('Virtual selected card opens queue draft', 'catalog', 68, 1),
    ('Virtual selected draft captures VP provider', 'catalog', 85, 2),
    ('Virtual opening draft never starts queue', 'catalog', 60, 0),
    ('Virtual opening draft never publishes a job', 'catalog', 65, 0),
    ('Virtual selected draft cancels explicitly', 'catalog', 68, 0),
    ('Virtual Prepare opens details', 'catalog', 20, 1),
    ('Virtual preparation is cancelable', 'catalog', 21, 1),
    ('Virtual cancel clears active generation', 'catalog', 21, 0),
    ('Virtual canceled completion stays unaccepted', 'catalog', 22, 0),
    ('Virtual cancellation stays silent', 'catalog', 26, -1),
    ('Virtual explicit retry is pending', 'catalog', 21, 1),
    ('Virtual explicit retry prepares a project', 'catalog', 22, 1),
    ('Virtual first preparation finishes', 'catalog', 21, 0),
    ('Virtual first preparation has no error', 'catalog', 23, 0),
    ('Virtual prepared provider is VP', 'catalog', 79, 2),
    ('Virtual source text has fourteen notes', 'catalog', 24, 14),
    ('Virtual first keyboard party has fourteen notes', 'catalog', 25, 14),
    ('Virtual duration estimate uses target length', 'catalog', 82, 11994),
    ('Virtual prepared card opens queue draft', 'catalog', 68, 1),
    ('Virtual prepared draft captures VP provider', 'catalog', 85, 2),
    ('Virtual prepared draft leaves queue empty', 'catalog', 65, 0),
    ('Virtual prepared draft preserves the prepared score', 'catalog', 22, 1),
    ('Virtual prepared draft cancels explicitly', 'catalog', 68, 0),
    ('Virtual canceled draft returns to prepared card', 'catalog', 20, 1),
    ('Virtual preparation never starts preview', 'catalog', 26, -1),
    ('Virtual private library starts empty', 'catalog', 27, 0),
    ('Virtual preparation retains Studio notes', 'catalog', 34, 83),
    ('Virtual first HTML export finishes', 'catalog', 29, 0),
    ('Virtual first HTML export succeeds', 'catalog', 23, 0),
    ('Virtual repeated HTML export finishes', 'catalog', 29, 0),
    ('Virtual refuses replacing existing HTML', 'catalog', 23, 1),
    ('Virtual explicit preview starts privately', 'catalog', 26, 2),
    ('Virtual private preview pauses', 'catalog', 26, 3),
    ('Virtual private preview provider is VP', 'catalog', 80, 2),
    ('Virtual first preview matches prepared source', 'catalog', 81, 1),
    ('Virtual second row selected', 'catalog', 12, 1),
    ('Virtual selection keeps old preview paused', 'catalog', 26, 3),
    ('Virtual second preparation is ready', 'catalog', 22, 1),
    ('Virtual second keyboard party has seven notes', 'catalog', 25, 7),
    ('Virtual duration estimate uses page tempo', 'catalog', 82, 3500),
    ('Virtual second source is not old preview', 'catalog', 81, 0),
    ('Virtual second preparation keeps old pause', 'catalog', 26, 3),
    ('Virtual explicit preview replaces owner', 'catalog', 81, 1),
    ('Virtual second private preview starts', 'catalog', 26, 2),
    ('Virtual private Stop completes', 'catalog', 26, 4),
    ('Virtual preview never starts Studio', 'catalog', 37, 0),
    ('Virtual second HTML export finishes', 'catalog', 29, 0),
    ('Virtual second HTML export succeeds', 'catalog', 23, 0),
    ('Virtual captures first collection destination', 'catalog', 28, 1),
    ('Virtual changes selection before Save', 'catalog', 12, 0),
    ('Virtual Resume keeps prepared VP provider', 'catalog', 79, 2),
    ('Virtual Resume keeps captured destination', 'catalog', 28, 1),
    ('Virtual Save finishes', 'catalog', 29, 0),
    ('Virtual Save succeeds once', 'catalog', 31, 1),
    ('Virtual Save creates one song', 'catalog', 27, 1),
    ('Virtual Save publishes song identity', 'catalog', 30, 1),
    ('Virtual Save preserves Studio notes', 'catalog', 34, 83),
    ('Virtual Save preserves Studio clean state', 'catalog', 36, 0),
    ('Virtual repeated Save finishes', 'catalog', 29, 0),
    ('Virtual repeated Save succeeds', 'catalog', 31, 2),
    ('Virtual repeated Save retains one song', 'catalog', 27, 1),
    ('Virtual repeated Save retains song ID', 'catalog', 30, 1),
    ('Virtual challenge preparation finishes', 'catalog', 21, 0),
    ('Virtual challenge is not playable', 'catalog', 22, 0),
    ('Virtual challenge shows an error', 'catalog', 23, 1),
    ('Virtual challenge has no saved identity', 'catalog', 30, 0),
    ('Virtual challenge cannot start preview', 'catalog', 26, 4),
    ('Virtual returns to valid second page', 'catalog', 22, 1),
    ('Virtual final preparation has seven notes', 'catalog', 25, 7),
    ('Virtual restores the same collection', 'catalog', 28, 1),
    ('Virtual final duplicate Save finishes', 'catalog', 29, 0),
    ('Virtual final Save identifies the same song', 'catalog', 30, 1),
    ('Virtual explicit Open closes catalog', 'catalog', 0, 0),
    ('Virtual explicit Open installs seven keyboard notes', 'studio', 70, 7),
    ('Virtual explicit Open has no native MIDI events', 'studio', 46, 0),
    ('Virtual explicit Open stays silent', 'studio', 43, 0),
    ('Virtual saved Studio is clean', 'catalog', 36, 0),
    ('Virtual explicit Open leaves no private preview', 'catalog', 26, -1),
    ('Virtual standalone restores seven notes', 'studio', 70, 7),
    ('Virtual standalone has no native MIDI events', 'studio', 46, 0),
    ('Virtual standalone restart stays silent', 'studio', 43, 0),
    ('Virtual standalone Studio is clean', 'catalog', 36, 0),
)

FRAMES = {
    "catalog-virtual-ready.png": (880, 520),
    "catalog-virtual-independent.png": (1040, 640),
    "catalog-virtual-saved.png": (880, 520),
    "catalog-virtual-challenge.png": (880, 520),
    "catalog-virtual-studio.png": (880, 520),
    "catalog-virtual-reopened.png": (880, 520),
}
FILE_NAMES = (
    "catalog-virtual-search.json", "catalog-virtual-source-one.html",
    "catalog-virtual-source-two.html", "catalog-virtual-original-one.html",
    "catalog-virtual-original-two.html", "catalog-virtual-saved.pianino",
    "catalog-virtual-library.pnlib", "catalog-virtual-opened.html",
    "catalog-virtual-reopened.html",
)
CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"
SEARCH = b'[{"id":318711,"title":"Virtual Fixture One","url":"https://virtualpiano.net/music-sheet/fixture-vp-one/"},{"id":318712,"title":"Virtual Fixture Two","url":"https://virtualpiano.net/music-sheet/fixture-vp-two/"}]'
SOURCE_ONE_SHA = "60c055f255b0359f68165487b6e1798b02fe4c7aad1d8919f014cff1dfa10456"
SOURCE_TWO_SHA = "39706ba62cc7b55a67faede9d183627d4eedfe6aca561ca0a908c29fe31c8e6e"
HASHES = (
    ("Initial Studio source", "studio", "midi"),
    ("First prepared HTML", "source", "one"),
    ("Studio after preparation", "studio", "midi"),
    ("Second prepared HTML", "source", "two"),
    ("Prepared source after selection changes", "source", "two"),
    ("Studio after Save", "studio", "midi"),
    ("Studio after challenge refusal", "studio", "midi"),
    ("Studio after explicit Open", "studio", "saved"),
    ("Studio after standalone restart", "studio", "saved"),
)


def fixed_evidence():
    return {
        "schema": "pianino.catalog-virtual.native.v2", "fixture_material": True,
        "physical_input": False, "physical_sound": False,
        "physical_game": False, "physical_audio": False,
        "live_network_verified": False, "download_queue_execution_verified": False,
        "browser_session_verified": False, "timing_is_estimated": True,
        "preparation_no_autoaudio": True, "preparation_preserves_studio": True,
        "canceled_generation_refused": True, "private_preview_independent": True,
        "saved_destination_pinned": True, "repeat_save_unchanged": True,
        "challenge_refused": True, "export_existing_refused": True,
        "vp_queue_draft_available": True, "explicit_open_verified": True,
        "restarted_source_recovered": True, "clean_exits": 2, "passed": True,
    }


def source_document(original):
    """Independent legacy text-document contract for the synthetic tempo sheet."""
    return {
        "Format": "3.2", "Notes": '{asd}{!"#},e\n', "NormalDelayMs": 500,
        "FastDelayMs": 250, "SingleKeyHoldMs": 25, "ChordInternalDelayMs": 8,
        "MaxNotesPerBurst": 5, "BurstGapMs": 15,
        "Delays": [dict(Character=c, Milliseconds=t) for c, t in ((";", 375), (":", 875), (",", 1500))],
        "Mappings": [], "TimingReferenceNormalMs": 500, "TimedNotes": [], "MidiEvents": [],
        "DurationMs": 0, "KeyboardSkippedNoteCount": 0, "KeyboardOctaveOffset": 0,
        "KeyboardAdaptationVersion": 0,
        "MidiImportWarnings": [
            "Тайминги буквенных нот Virtual Piano приблизительные: индивидуальные длительности нот на странице не заданы.",
            "оценка по TEMPO страницы; текст нот не содержит точной MIDI-шкалы · обычный шаг 500 мс, быстрый 250 мс; паузы 375/875/1500 мс.",
        ],
        "MusicWorkspace": None, "ExecutionProfile": None, "MajesticSustain": None,
        "PianinoVirtualPiano": {
            "Version": 1, "Timing": "estimated",
            "RequestedUrl": "https://virtualpiano.net/music-sheet/fixture-vp-two/",
            "Title": "Synthetic VP Two", "Artist": None, "Difficulty": "Easy",
            "RawNotation": "[a s d] !@# | e",
        },
        "PianinoCatalogSource": {
            "Version": 1, "Provider": "virtual-piano",
            "Url": "https://virtualpiano.net/music-sheet/fixture-vp-two/", "Sha256": SOURCE_TWO_SHA,
            "Data": base64.b64encode(original).decode("ascii"),
        },
    }


def _project(data, original):
    if (not 92 <= len(data) <= 32768 or data[:12] != b"PNPROJ01NOTE"
            or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("VP project envelope or revision differs")
    version, name_len, source_len, edits = struct.unpack_from("<4I", data, 12)
    if (version != 1 or edits != 0 or not 1 <= name_len <= 128
            or 60 + name_len + source_len + 32 != len(data)):
        raise ValueError("VP project lengths or edits differ")
    if data[60:60 + name_len] != b"virtual-piano-fixture-vp-two.autoplay":
        raise ValueError("VP saved the selected card instead of captured identity")
    source = data[60 + name_len:-32]
    if sha256(source).digest() != data[28:60] or not source.startswith(b"Version: 3.2\n"):
        raise ValueError("VP embedded source checksum differs")
    document = _strict_json(source[len(b"Version: 3.2\n"):])
    if not _equal(document, source_document(original)):
        raise ValueError("VP notation, estimated delays or exact source attachment differ")
    return sha256(source).hexdigest()


def _library(data, project):
    if (not 96 <= len(data) <= 16384 or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("VP library checksum differs")
    r = Reader(data[:-32])
    if r.take(16) != b"PNMUSIC5PNMUSIC3":
        raise ValueError("VP library is not a portable collection index")
    if (r.number("Q"), r.number("I"), r.number("I")) != (2, 1, 0):
        raise ValueError("VP library duplicated or removed a song")
    if (r.number("Q"), r.number("B")) != (1, 0) or r.take(32) != sha256(project).digest():
        raise ValueError("VP library identity differs from saved project")
    if r.text() != "Virtual Fixture Two":
        raise ValueError("VP save used current selection instead of captured title")
    if re.fullmatch(r"pn-song-1-[0-9a-f]+-[0-9]+\.pianino", r.text()) is None:
        raise ValueError("VP library contains a nonportable project path")
    if (r.number("I"), r.number("Q"), r.number("I")) != (0, 3, 2):
        raise ValueError("VP library metadata or collection count differs")
    for identity, title, members in ((1, "Соло", [1]), (2, "Позже", [])):
        if (r.number("Q"), r.text(), r.number("I")) != (identity, title, len(members)):
            raise ValueError("VP save changed captured destination identity")
        if [r.number("Q") for _ in members] != members:
            raise ValueError("VP saved song membership differs")
    if r.number("Q") != 0 or r.pos != len(r.data):
        raise ValueError("VP library contains unexpected exclusion or trailing data")


def _read_files(material, root):
    rows = material["files"]
    if not isinstance(rows, list) or len(rows) != len(FILE_NAMES):
        raise ValueError("incomplete VP file manifest")
    files = {}
    for row, name in zip(rows, FILE_NAMES):
        if not isinstance(row, dict) or set(row) != {"file", "sha256"} or row["file"] != name:
            raise ValueError("VP file manifest differs")
        data = (root / name).read_bytes()
        if not 1 <= len(data) <= 32768 or sha256(data).hexdigest() != row["sha256"]:
            raise ValueError(f"VP file bytes differ: {name}")
        files[name] = data
    if files[FILE_NAMES[0]] != SEARCH:
        raise ValueError("VP search fixture differs")
    if (sha256(files[FILE_NAMES[1]]).hexdigest() != SOURCE_ONE_SHA
            or sha256(files[FILE_NAMES[2]]).hexdigest() != SOURCE_TWO_SHA):
        raise ValueError("VP source fixtures differ from pinned HTML")
    if files[FILE_NAMES[3]] != files[FILE_NAMES[1]]:
        raise ValueError("VP first HTML export differs")
    original = files[FILE_NAMES[2]]
    if any(files[FILE_NAMES[i]] != original for i in (4, 7, 8)):
        raise ValueError("VP original recovery differs from exact HTML bytes")
    project = files[FILE_NAMES[5]]
    saved = _project(project, original)
    _library(files[FILE_NAMES[6]], project)
    return saved


def _captures(material, proof, root):
    rows = material["captures"]
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    if not isinstance(rows, list) or len(rows) != len(FRAMES):
        raise ValueError("incomplete VP captures")
    surfaces = proof.get("client_surfaces")
    if not isinstance(surfaces, list):
        raise ValueError("missing VP submitted-client comparisons")
    for row, (name, dimensions) in zip(rows, FRAMES.items()):
        if (not isinstance(row, dict) or set(row) != fields or row["file"] != name
                or row["state"] != "Ready" or row["capture"] != CAPTURE
                or any(type(row[key]) is not int for key in
                       ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"]) != dimensions or row["dpi"] != 96
                or row["colors"] < 8 or row["nonblack"] < 100 or row["bright"] < 10
                or row["colors"] > row["sampled"]
                or not row["bright"] <= row["nonblack"] <= row["sampled"]):
            raise ValueError(f"VP capture differs: {name}")
        data = (root / name).read_bytes()
        if sha256(data).hexdigest() != row["sha256"] or _png_dimensions(data) != dimensions:
            raise ValueError(f"VP PNG bytes differ: {name}")
        found = [s for s in surfaces if isinstance(s, dict) and s.get("name") == name[:-4]]
        expected = dict(name=name[:-4], width=dimensions[0], height=dimensions[1],
                        matched=dimensions[0] * dimensions[1], recovered=False,
                        direct=True, same_owner_capture=True)
        if len(found) != 1 or not _equal(found[0], expected):
            raise ValueError(f"VP frame lacks exact owner-client comparison: {name}")


def verify_native_receipt(proof, frame_root, *, allow_scoped=False):
    root = Path(frame_root)
    schemas = {"pianino.m1.window.v1"}
    if allow_scoped:
        schemas.add("pianino.catalog-virtual.window.v1")
    if (not isinstance(proof, dict) or proof.get("schema") not in schemas
            or proof.get("passed") is not True or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False or proof.get("physical_sound") is not False
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or any(re.fullmatch(r"[0-9a-f]{64}", str(proof.get(k, ""))) is None
                   for k in ("exe_sha256", "midi_sha256"))):
        raise ValueError("missing successful exact-source VP window receipt")
    material = proof.get("catalog_virtual")
    fixed = fixed_evidence()
    if (not isinstance(material, dict)
            or set(material) != set(fixed) | {"checks", "captures", "files", "hashes", "launches"}
            or any(type(material[k]) is not type(v) or material[k] != v for k, v in fixed.items())):
        raise ValueError("VP evidence is incomplete or overclaims acceptance")
    checks = [dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED]
    if not _equal(material["checks"], checks):
        raise ValueError("VP native controller transcript differs")
    saved = _read_files(material, root)
    launches = [dict(stage=stage, ci=True, shortcut_profile="extended", input_sha256=value)
                for stage, value in (("initial", proof["midi_sha256"]),
                                     ("standalone", material["files"][5]["sha256"]))]
    if not _equal(material["launches"], launches):
        raise ValueError("VP process inputs or explicit shortcut preset differ")
    identities = dict(midi=proof["midi_sha256"], one=SOURCE_ONE_SHA,
                      two=SOURCE_TWO_SHA, saved=saved)
    if saved == identities["midi"] or SOURCE_ONE_SHA == SOURCE_TWO_SHA:
        raise ValueError("VP test sources do not have distinct identities")
    hashes = [dict(step=s, kind=k, sha256=identities[i]) for s, k, i in HASHES]
    if not _equal(material["hashes"], hashes):
        raise ValueError("VP source or Studio identities differ")
    _captures(material, proof, root)
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED),
        "rendered_windows": len(FRAMES), "exact_identity_observations": len(HASHES),
        "fixture_preparation_verified": True, "cancel_retry_verified": True,
        "private_preview_ownership_verified": True, "pinned_destination_verified": True,
        "deduplicated_save_verified": True, "challenge_refusal_verified": True,
        "exact_html_recovery_verified": True, "estimated_notation_timing": True,
        "explicit_studio_open_verified": True, "standalone_original_recovery_verified": True,
        "live_network_verified": False, "download_queue_execution_verified": False,
        "browser_session_verified": False, "physical_input_verified": False,
        "physical_sound_verified": False,
    }


def _project_fixture(original, document=None):
    source = b"Version: 3.2\n" + (json.dumps(document or source_document(original), ensure_ascii=False,
                                             separators=(",", ":")) + "\n").encode()
    name = b"virtual-piano-fixture-vp-two.autoplay"
    data = (b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), 0)
            + sha256(source).digest() + name + source)
    return data + sha256(data).digest()


def _library_fixture(project, first=True):
    def text(value):
        encoded = value.encode()
        return struct.pack("<I", len(encoded)) + encoded
    data = (b"PNMUSIC5PNMUSIC3" + struct.pack("<QIIQB", 2, 1, 0, 1, 0)
            + sha256(project).digest() + text("Virtual Fixture Two")
            + text("pn-song-1-a1-0.pianino") + struct.pack("<IQI", 0, 3, 2))
    for identity, title, members in ((1, "Соло", [1] if first else []),
                                      (2, "Позже", [] if first else [1])):
        data += struct.pack("<Q", identity) + text(title) + struct.pack("<I", len(members))
        data += b"".join(struct.pack("<Q", i) for i in members)
    data += struct.pack("<Q", 0)
    return data + sha256(data).digest()


def self_test():
    # These synthetic validator fixtures are never native UI evidence and
    # never satisfy the package gate for any real executable.
    controller = Path(__file__).with_name("catalog_virtual_window.ps1").read_text(encoding="utf-8")
    calls = re.findall(r"^\s*Wait-Virtual(Metric|Studio) '([^']+)' (\d+) (-?\d+)\s*$",
                       controller, re.MULTILINE)
    assert tuple((s, "catalog" if f == "Metric" else "studio", int(m), int(v))
                 for f, s, m, v in calls) == EXPECTED
    assert "@('--ci','--extended-keys',$Bank,$Midi)" in controller
    assert "@('--ci','--extended-keys',$Bank,$savedPath)" in controller
    assert controller.count("$child=Start-VirtualChild '") == 2
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        material = fixed_evidence()
        material.update(checks=[dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED],
                        captures=[], files=[], hashes=[], launches=[])
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     commit="a" * 40, exe_sha256="b" * 64, midi_sha256="c" * 64,
                     physical_input=False, physical_sound=False,
                     catalog_virtual=material, client_surfaces=[])
        fixtures = Path(__file__).resolve().parents[2] / "crates/neon/src/catalog_virtual_fetch/fixtures"
        one = (fixtures / "virtual-piano-fixture-vp-one.html").read_bytes()
        two = (fixtures / "virtual-piano-fixture-vp-two.html").read_bytes()
        project = _project_fixture(two)
        material["launches"] = [dict(stage=stage, ci=True, shortcut_profile="extended", input_sha256=value)
                                for stage, value in (("initial", proof["midi_sha256"]),
                                                     ("standalone", sha256(project).hexdigest()))]
        files = dict(zip(FILE_NAMES, (SEARCH, one, two, one, two, project,
                                     _library_fixture(project), two, two)))
        for name, data in files.items():
            (root / name).write_bytes(data)
            material["files"].append(dict(file=name, sha256=sha256(data).hexdigest()))
        identities = dict(midi=proof["midi_sha256"], one=SOURCE_ONE_SHA, two=SOURCE_TWO_SHA,
                          saved=_project(project, two))
        material["hashes"] = [dict(step=s, kind=k, sha256=identities[i]) for s, k, i in HASHES]
        for name, (width, height) in FRAMES.items():
            data = _fixture_png(width, height)
            (root / name).write_bytes(data)
            material["captures"].append(dict(file=name, width=width, height=height, dpi=96,
                                            state="Ready", capture=CAPTURE,
                                            sha256=sha256(data).hexdigest(), colors=9,
                                            nonblack=101, bright=11, sampled=200))
            proof["client_surfaces"].append(dict(name=name[:-4], width=width, height=height,
                                                 matched=width * height, recovered=False,
                                                 direct=True, same_owner_capture=True))
        assert verify_native_receipt(proof, root)["native_checks"] == len(EXPECTED)
        failures = 0

        def rejected(changed, *, scoped=False):
            nonlocal failures
            try:
                verify_native_receipt(changed, root, allow_scoped=scoped)
            except (ValueError, OSError, UnicodeError):
                failures += 1
            else:
                raise AssertionError("changed VP evidence was accepted")

        for key in ("physical_audio", "live_network_verified", "download_queue_execution_verified",
                    "browser_session_verified"):
            changed = copy.deepcopy(proof); changed["catalog_virtual"][key] = True; rejected(changed)
        for key in ("canceled_generation_refused", "private_preview_independent", "saved_destination_pinned",
                    "repeat_save_unchanged", "challenge_refused", "restarted_source_recovered", "timing_is_estimated"):
            changed = copy.deepcopy(proof); changed["catalog_virtual"][key] = False; rejected(changed)
        for field, value in (("metric", True), ("value", True), ("surface", "other"), ("step", "fabricated")):
            changed = copy.deepcopy(proof); changed["catalog_virtual"]["checks"][0][field] = value; rejected(changed)
        for field in ("checks", "captures", "files", "hashes", "launches"):
            changed = copy.deepcopy(proof); changed["catalog_virtual"][field].pop(); rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual"]["launches"][1]["shortcut_profile"] = "default"; rejected(changed)
        changed = copy.deepcopy(proof); changed["catalog_virtual"]["hashes"][-1]["sha256"] = proof["midi_sha256"]; rejected(changed)
        for field, value in (("matched", 1), ("same_owner_capture", False), ("recovered", True)):
            changed = copy.deepcopy(proof); changed["client_surfaces"][0][field] = value; rejected(changed)
        for schema in ("pianino.catalog.window.v1", "pianino.catalog-material.window.v1", "pianino.p09.window.v1"):
            changed = copy.deepcopy(proof); changed["schema"] = schema; rejected(changed, scoped=True)
        changed = copy.deepcopy(proof); changed["schema"] = "pianino.catalog-virtual.window.v1"; rejected(changed)
        assert verify_native_receipt(changed, root, allow_scoped=True)["native_ui_verified"]
        for name in (FILE_NAMES[8], FILE_NAMES[6], FILE_NAMES[5], "catalog-virtual-ready.png"):
            path = root / name; data = path.read_bytes(); path.write_bytes(data + b"\0")
            rejected(proof); path.write_bytes(data)
        # Recomputed checksums must not bless a changed destination or a
        # fabricated MIDI payload, timing claim or source attachment.
        changed = copy.deepcopy(proof)
        replacement = _library_fixture(project, first=False)
        (root / FILE_NAMES[6]).write_bytes(replacement)
        changed["catalog_virtual"]["files"][6]["sha256"] = sha256(replacement).hexdigest()
        rejected(changed)
        (root / FILE_NAMES[6]).write_bytes(files[FILE_NAMES[6]])
        for key, value in (("Url", "https://virtualpiano.net/music-sheet/fixture-vp-one/"),
                           ("Sha256", "0" * 64), ("Data", base64.b64encode(one).decode()),
                           ("Version", True), ("Provider", "online-sequencer")):
            doc = source_document(two); doc["PianinoCatalogSource"][key] = value
            try:
                _project(_project_fixture(two, doc), two)
            except ValueError:
                failures += 1
            else:
                raise AssertionError("changed VP source attachment was accepted")
        for key, value in (("Notes", "asdf"), ("NormalDelayMs", 777), ("MidiEvents", [dict(TimeMs=0)])):
            doc = source_document(two); doc[key] = value
            try:
                _project(_project_fixture(two, doc), two)
            except ValueError:
                failures += 1
            else:
                raise AssertionError("changed VP score was accepted")
        print(f"CATALOG_VIRTUAL_RECEIPT_SELF_TEST_PASS {len(EXPECTED)} checks, {len(FRAMES)} frames; {failures} altered receipts rejected; synthetic fixtures only")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", type=Path)
    parser.add_argument("--frames", type=Path)
    parser.add_argument("--allow-scoped", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test or args.receipt is None:
        self_test()
    else:
        result = verify_native_receipt(_strict_json(args.receipt.read_bytes()),
                                       args.frames or args.receipt.parent, allow_scoped=args.allow_scoped)
        print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
