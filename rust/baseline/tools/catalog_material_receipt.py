#!/usr/bin/env python3
"""Strict tiny-fixture material UI evidence, separate from live-network acceptance."""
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
from notifications_receipt import _fixture_png, _png_dimensions
from document_loading_receipt import verify_catalog_loading, fixture_catalog_loading


EXPECTED = (
    ('Material opens private My Music', 'studio', 190, 1),
    ('Material opens collection picker', 'studio', 240, 1),
    ('Material names first collection', 'studio', 241, 1),
    ('Material first name accepted', 'studio', 241, 0),
    ('Material first collection exists', 'studio', 242, 1),
    ('Material first collection is empty', 'studio', 244, 0),
    ('Material names second collection', 'studio', 241, 1),
    ('Material second name accepted', 'studio', 241, 0),
    ('Material two collections exist', 'studio', 242, 2),
    ('Material second collection is empty', 'studio', 244, 0),
    ('Material closes collection picker', 'studio', 240, 0),
    ('Material returns to Studio', 'studio', 190, 0),
    ('Material catalog opens explicitly', 'catalog', 0, 1),
    ('Material is closed before Prepare', 'catalog', 20, 0),
    ('Material has no private player initially', 'catalog', 26, -1),
    ('Material initial Studio has 83 notes', 'catalog', 34, 83),
    ('Material initial Studio is clean', 'catalog', 36, 0),
    ('Material initial Studio is Ready', 'catalog', 37, 0),
    ('Material search finishes', 'catalog', 3, 0),
    ('Material search contains two cards', 'catalog', 2, 2),
    ('Material selects first item', 'catalog', 39, 318701),
    ('Material Prepare opens details', 'catalog', 20, 1),
    ('Material preparation is cancelable', 'catalog', 21, 1),
    ('Material cancel clears active generation', 'catalog', 21, 0),
    ('Material retired completion stays unaccepted', 'catalog', 22, 0),
    ('Material cancellation does not start preview', 'catalog', 26, -1),
    ('Material explicit retry is pending', 'catalog', 21, 1),
    ('Material explicit retry prepares a project', 'catalog', 22, 1),
    ('Material preparation finishes', 'catalog', 21, 0),
    ('Material preparation has no error', 'catalog', 23, 0),
    ('Material native source has two notes', 'catalog', 24, 2),
    ('Material keyboard projection has two notes', 'catalog', 25, 2),
    ('Material retains all original bytes', 'catalog', 38, 46),
    ('Material preparation never starts preview', 'catalog', 26, -1),
    ('Material first captured identity', 'catalog', 32, 318701),
    ('Material private library starts empty', 'catalog', 27, 0),
    ('Material initial destination is All', 'catalog', 28, 0),
    ('Material preparation retains Studio notes', 'catalog', 34, 83),
    ('Material preparation retains Studio phase', 'catalog', 37, 0),
    ('Material explicit raw export finishes', 'catalog', 29, 0),
    ('Material explicit raw export succeeds', 'catalog', 23, 0),
    ('Material repeated raw export finishes', 'catalog', 29, 0),
    ('Material refuses replacing an existing raw file', 'catalog', 23, 1),
    ('Material explicit preview starts privately', 'catalog', 26, 2),
    ('Material private preview pauses', 'catalog', 26, 3),
    ('Material first private owner', 'catalog', 33, 318701),
    ('Material Back returns to results', 'catalog', 20, 0),
    ('Material second card selected', 'catalog', 39, 318702),
    ('Material selection keeps old private owner', 'catalog', 33, 318701),
    ('Material selection keeps old private phase', 'catalog', 26, 3),
    ('Material second preparation becomes ready', 'catalog', 22, 1),
    ('Material second captured identity', 'catalog', 32, 318702),
    ('Material second preparation keeps private owner', 'catalog', 33, 318701),
    ('Material second preparation keeps private pause', 'catalog', 26, 3),
    ('Material second preparation preserves Studio', 'catalog', 34, 83),
    ('Material explicit preview replaces private owner', 'catalog', 33, 318702),
    ('Material second private preview starts', 'catalog', 26, 2),
    ('Material private Stop completes', 'catalog', 26, 4),
    ('Material private audition never starts Studio', 'catalog', 37, 0),
    ('Material captures first collection destination', 'catalog', 28, 1),
    ('Material changes selection before Save', 'catalog', 39, 318701),
    ('Material Resume keeps second prepared item', 'catalog', 32, 318702),
    ('Material Resume keeps captured destination', 'catalog', 28, 1),
    ('Material Save finishes', 'catalog', 29, 0),
    ('Material Save succeeds once', 'catalog', 31, 1),
    ('Material Save creates one library song', 'catalog', 27, 1),
    ('Material Save publishes song identity', 'catalog', 30, 1),
    ('Material Save preserves destination ID', 'catalog', 28, 1),
    ('Material Save preserves Studio notes', 'catalog', 34, 83),
    ('Material Save preserves Studio clean state', 'catalog', 36, 0),
    ('Material repeated Save finishes', 'catalog', 29, 0),
    ('Material repeated Save succeeds without duplication', 'catalog', 31, 2),
    ('Material repeated Save retains one song', 'catalog', 27, 1),
    ('Material repeated Save retains song ID', 'catalog', 30, 1),
    ('Material damaged source preparation finishes', 'catalog', 21, 0),
    ('Material damaged source is not playable', 'catalog', 22, 0),
    ('Material damaged source shows an error', 'catalog', 23, 1),
    ('Material damaged source bytes survive', 'catalog', 38, 3),
    ('Material damaged source has no saved identity', 'catalog', 30, 0),
    ('Material damaged source cannot create a song', 'catalog', 27, 1),
    ('Material damaged source cannot start preview', 'catalog', 26, 4),
    ('Material damaged raw export finishes', 'catalog', 29, 0),
    ('Material explicit retry recovers valid source', 'catalog', 22, 1),
    ('Material retry keeps Studio Ready', 'catalog', 37, 0),
    ('Material closes catalog explicitly', 'catalog', 0, 0),
    ('Material opens source editor', 'studio', 30, 1),
    ('Material creates one unsaved edit', 'studio', 42, 1),
    ('Material leaves dirty source editor', 'studio', 30, 0),
    ('Material restarted search finishes', 'catalog', 3, 0),
    ('Material restarted search restores cards', 'catalog', 2, 2),
    ('Material prepares beside dirty Studio', 'catalog', 22, 1),
    ('Material restart reads saved library', 'catalog', 27, 1),
    ('Material dirty Studio stays dirty', 'catalog', 36, 1),
    ('Material dirty preparation remains silent', 'catalog', 26, -1),
    ('Material dirty duplicate Save finishes', 'catalog', 29, 0),
    ('Material dirty duplicate Save finds existing song', 'catalog', 30, 1),
    ('Material dirty Open remains in catalog', 'catalog', 0, 1),
    ('Material dirty Open displays refusal', 'catalog', 23, 1),
    ('Material dirty Open preserves dirty flag', 'catalog', 36, 1),
    ('Material dirty Open preserves 83 notes', 'catalog', 34, 83),
    ('Material dirty Open preserves the edit', 'studio', 42, 1),
    ('Material Undo clears the unsaved edit', 'studio', 42, 0),
    ('Material final search finishes', 'catalog', 3, 0),
    ('Material final search has two cards', 'catalog', 2, 2),
    ('Material final prepared project is ready', 'catalog', 22, 1),
    ('Material Studio is clean before explicit Open', 'catalog', 36, 0),
    ('Material final duplicate Save finishes', 'catalog', 29, 0),
    ('Material final Save identifies the same song', 'catalog', 30, 1),
    ('Material explicit Open closes catalog', 'catalog', 0, 0),
    ('Material explicit Open installs two keyboard notes', 'studio', 70, 2),
    ('Material explicit Open retains four native events', 'studio', 46, 4),
    ('Material explicit Open does not audition', 'studio', 43, 0),
    ('Material saved Studio has two original notes', 'catalog', 34, 2),
    ('Material saved Studio is clean', 'catalog', 36, 0),
    ('Material explicit Open leaves no private preview', 'catalog', 26, -1),
    ('Material standalone project restores two notes', 'studio', 70, 2),
    ('Material standalone project restores four events', 'studio', 46, 4),
    ('Material standalone restart stays silent', 'studio', 43, 0),
    ('Material standalone Studio is clean', 'catalog', 36, 0),
)
ORIGINAL = bytes.fromhex(
    "0a0208781213083015000000001d0000803f20002d0000803f"
    "1213083c15000080401d0000004020012d0000803f")
SOURCE_SHA = "6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9"
BROKEN = bytes((0x12, 0x40, 0x08))
CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"
FRAMES = {
    "catalog-material-ready.png": (880, 520),
    "catalog-material-independent.png": (1040, 640),
    "catalog-material-saved.png": (880, 520),
    "catalog-material-rejected.png": (880, 520),
    "catalog-material-dirty-refused.png": (880, 520),
    "catalog-material-studio.png": (880, 520),
    "catalog-material-reopened.png": (880, 520),
}
FILE_NAMES = (
    "catalog-material-search.html", "catalog-material-source-318701.html",
    "catalog-material-source-318702.html", "catalog-material-original.sequence",
    "catalog-material-saved.pianino", "catalog-material-library.pnlib",
    "catalog-material-rejected.sequence", "catalog-material-opened.sequence",
    "catalog-material-reopened.sequence",
)
FIXTURE_HASHES = {
    "catalog-material-search.html": "049ef356ceec3fbf5b6a35b6ca888e7c616dbb3ed9ede96eab7ca09c9abb688e",
    "catalog-material-source-318701.html": "da58fb5d95461952f6a61723243d2ecc11cbcae4e7b0808821b9d4c69211e386",
    "catalog-material-source-318702.html": "0f0351484e7111740d3ee42c9c3284597c4b507804dd4eea7200986ce6d645df",
}
HASHES = (
    ("Initial Studio source", "studio", "midi"),
    ("First prepared source", "source", "original"),
    ("Studio after preparation", "studio", "midi"),
    ("Second prepared source", "source", "original"),
    ("Studio after Save", "studio", "midi"),
    ("Rejected source", "source", "broken"),
    ("Studio after refused preparation", "studio", "midi"),
    ("Studio after dirty Open refusal", "studio", "midi"),
    ("Studio after explicit Open", "studio", "saved"),
    ("Studio after standalone restart", "studio", "saved"),
)


def fixed_evidence():
    return {
        "schema": "pianino.catalog-material.native.v1", "fixture_material": True,
        "physical_input": False, "physical_sound": False,
        "physical_game": False, "physical_audio": False,
        "live_network_verified": False, "download_queue_execution_verified": False,
        "preparation_no_autoaudio": True, "preparation_preserves_studio": True,
        "canceled_generation_refused": True, "private_preview_independent": True,
        "saved_destination_pinned": True, "repeat_save_unchanged": True,
        "damaged_source_exportable": True, "export_existing_refused": True,
        "dirty_studio_refused": True, "explicit_open_verified": True,
        "restarted_source_recovered": True, "clean_exits": 3, "passed": True,
    }


def source_document():
    """Independent expected version-3.2 data for the two-note pinned fixture."""
    return {
        "Format": "3.2", "Notes": "8t", "NormalDelayMs": 200,
        "FastDelayMs": 100, "SingleKeyHoldMs": 25, "ChordInternalDelayMs": 8,
        "MaxNotesPerBurst": 5, "BurstGapMs": 15, "Delays": [], "Mappings": [],
        "TimingReferenceNormalMs": 200,
        "TimedNotes": [
            dict(Character="8", DurationMs=125, MidiNoteNumber=48, StartMs=0, Velocity=100),
            dict(Character="t", DurationMs=250, MidiNoteNumber=60, StartMs=500, Velocity=100),
        ],
        "MidiEvents": [dict(Data1=p, Data2=v, Status=s, TimeMs=t, TrackIndex=-1)
                       for t, s, p, v in ((0, 144, 48, 100), (125, 128, 48, 0),
                                          (500, 144, 60, 100), (750, 128, 60, 0))],
        "DurationMs": 750, "KeyboardSkippedNoteCount": 0, "KeyboardOctaveOffset": 0,
        "KeyboardAdaptationVersion": 1, "KeyboardOctaveFoldedNoteCount": 0,
        "KeyboardRegisterChangedNoteCount": 0, "KeyboardMergedUnisonCount": 0,
        "KeyboardZeroLengthNoteCount": 0, "MidiSourceName": "online-sequencer-318702.sequence",
        "MidiImportWarnings": ["Online Sequencer: 2 мелодических нот; карта темпа сохранена."],
        "MusicWorkspace": None, "ExecutionProfile": None, "MajesticSustain": None,
        "PianinoCatalogSource": {
            "Version": 1, "Provider": "online-sequencer",
            "Url": "https://onlinesequencer.net/318702", "Sha256": SOURCE_SHA,
            "Data": base64.b64encode(ORIGINAL).decode("ascii"),
        },
    }


def _project(data):
    if (not 92 <= len(data) <= 16384 or data[:12] != b"PNPROJ01NOTE"
            or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("material project envelope or revision differs")
    version, name_len, source_len, edits = struct.unpack_from("<4I", data, 12)
    if (version != 1 or edits != 0 or not 1 <= name_len <= 128
            or 60 + name_len + source_len + 32 != len(data)):
        raise ValueError("material project lengths or edits differ")
    if data[60:60 + name_len] != b"online-sequencer-318702.autoplay":
        raise ValueError("material saved the selected card instead of captured identity")
    source = data[60 + name_len:-32]
    if sha256(source).digest() != data[28:60] or not source.startswith(b"Version: 3.2\n"):
        raise ValueError("material embedded source checksum differs")
    document = _strict_json(source[len(b"Version: 3.2\n"):])
    if not _equal(document, source_document()):
        raise ValueError("material keyboard projection, raw events or exact source attachment differ")
    return sha256(source).hexdigest()


class Reader:
    def __init__(self, data):
        self.data, self.pos = data, 0

    def take(self, size):
        if size < 0 or size > len(self.data) - self.pos:
            raise ValueError("truncated material library index")
        result = self.data[self.pos:self.pos + size]
        self.pos += size
        return result

    def number(self, code):
        return struct.unpack("<" + code, self.take(struct.calcsize("<" + code)))[0]

    def text(self):
        size = self.number("I")
        if size > 512:
            raise ValueError("oversized material library text")
        return self.take(size).decode("utf-8")


def _library(data, project):
    if (not 96 <= len(data) <= 16384 or sha256(data[:-32]).digest() != data[-32:]):
        raise ValueError("material library checksum differs")
    r = Reader(data[:-32])
    if r.take(16) != b"PNMUSIC5PNMUSIC3":
        raise ValueError("material library is not a portable collection index")
    if (r.number("Q"), r.number("I"), r.number("I")) != (2, 1, 0):
        raise ValueError("material library duplicated or removed a song")
    if (r.number("Q"), r.number("B")) != (1, 0) or r.take(32) != sha256(project).digest():
        raise ValueError("material library identity differs from saved project")
    if r.text() != "Fixture No Metrics":
        raise ValueError("material save used current selection instead of prepared title")
    if re.fullmatch(r"pn-song-1-[0-9a-f]+-[0-9]+\.pianino", r.text()) is None:
        raise ValueError("material library contains a nonportable project path")
    if (r.number("I"), r.number("Q"), r.number("I")) != (0, 3, 2):
        raise ValueError("material library metadata or collection count differs")
    for identity, title, members in ((1, "Соло", [1]), (2, "Позже", [])):
        if (r.number("Q"), r.text(), r.number("I")) != (identity, title, len(members)):
            raise ValueError("material Save changed captured destination identity")
        if [r.number("Q") for _ in members] != members:
            raise ValueError("material saved song membership differs")
    if r.number("Q") != 0 or r.pos != len(r.data):
        raise ValueError("material library contains unexpected exclusion or trailing data")


def _read_files(material, root):
    rows = material["files"]
    if not isinstance(rows, list) or len(rows) != len(FILE_NAMES):
        raise ValueError("incomplete material file manifest")
    files = {}
    for row, name in zip(rows, FILE_NAMES):
        if not isinstance(row, dict) or set(row) != {"file", "sha256"} or row["file"] != name:
            raise ValueError("material file manifest differs")
        data = (root / name).read_bytes()
        if not 1 <= len(data) <= 16384 or sha256(data).hexdigest() != row["sha256"]:
            raise ValueError(f"material file bytes differ: {name}")
        files[name] = data
    for name, expected in FIXTURE_HASHES.items():
        if sha256(files[name]).hexdigest() != expected:
            raise ValueError(f"material fixture identity differs: {name}")
    for stage in ("original", "opened", "reopened"):
        if files[f"catalog-material-{stage}.sequence"] != ORIGINAL:
            raise ValueError("material original recovery differs from exact source bytes")
    if files["catalog-material-rejected.sequence"] != BROKEN:
        raise ValueError("material decode refusal lost the original malformed bytes")
    project = files["catalog-material-saved.pianino"]
    saved = _project(project)
    _library(files["catalog-material-library.pnlib"], project)
    return saved


def _captures(material, proof, root):
    rows = material["captures"]
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    if not isinstance(rows, list) or len(rows) != len(FRAMES):
        raise ValueError("incomplete material captures")
    surfaces = proof.get("client_surfaces")
    if not isinstance(surfaces, list):
        raise ValueError("missing material submitted-client comparisons")
    for row, (name, dimensions) in zip(rows, FRAMES.items()):
        if (not isinstance(row, dict) or set(row) != fields or row["file"] != name
                or row["state"] != "Ready" or row["capture"] != CAPTURE
                or any(type(row[key]) is not int for key in
                       ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"]) != dimensions or row["dpi"] != 96
                or row["colors"] < 8 or row["nonblack"] < 100 or row["bright"] < 10
                or row["colors"] > row["sampled"]
                or not row["bright"] <= row["nonblack"] <= row["sampled"]):
            raise ValueError(f"material capture differs: {name}")
        data = (root / name).read_bytes()
        if sha256(data).hexdigest() != row["sha256"] or _png_dimensions(data) != dimensions:
            raise ValueError(f"material PNG bytes differ: {name}")
        found = [s for s in surfaces if isinstance(s, dict) and s.get("name") == name[:-4]]
        expected = dict(name=name[:-4], width=dimensions[0], height=dimensions[1],
                        matched=dimensions[0] * dimensions[1], recovered=False,
                        direct=True, same_owner_capture=True)
        if len(found) != 1 or not _equal(found[0], expected):
            raise ValueError(f"material frame lacks exact owner-client comparison: {name}")


def verify_native_receipt(proof, frame_root, *, allow_scoped=False):
    root = Path(frame_root)
    schemas = {"pianino.m1.window.v1"}
    if allow_scoped:
        schemas.add("pianino.catalog-material.window.v1")
    if (not isinstance(proof, dict) or proof.get("schema") not in schemas
            or proof.get("passed") is not True or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False or proof.get("physical_sound") is not False
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or any(re.fullmatch(r"[0-9a-f]{64}", str(proof.get(k, ""))) is None
                   for k in ("exe_sha256", "midi_sha256"))):
        raise ValueError("missing successful exact-source material window receipt")
    material = proof.get("catalog_material")
    fixed = fixed_evidence()
    if (not isinstance(material, dict)
            or set(material) != set(fixed) | {"checks", "captures", "files", "hashes", "dirty", "launches"}
            or any(type(material[k]) is not type(v) or material[k] != v for k, v in fixed.items())):
        raise ValueError("material evidence is incomplete or overclaims acceptance")
    dirty = material["dirty"]
    if (not isinstance(dirty, dict) or set(dirty) != {"before_velocity", "after_velocity"}
            or any(type(v) is not int for v in dirty.values())
            or not 1 <= dirty["before_velocity"] < 127
            or dirty["after_velocity"] != dirty["before_velocity"] + 1):
        raise ValueError("material dirty Studio fixture did not change velocity")
    checks = [dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED]
    if not _equal(material["checks"], checks):
        raise ValueError("material native controller transcript differs")
    saved = _read_files(material, root)
    launches = [dict(stage=stage, ci=True, shortcut_profile="extended", input_sha256=value)
                for stage, value in (("initial", proof["midi_sha256"]), ("dirty", proof["midi_sha256"]),
                                     ("standalone", material["files"][4]["sha256"]))]
    if not _equal(material["launches"], launches):
        raise ValueError("material process inputs or explicit shortcut preset differ")
    identities = dict(midi=proof["midi_sha256"], original=SOURCE_SHA,
                      broken=sha256(BROKEN).hexdigest(), saved=saved)
    if saved == identities["midi"]:
        raise ValueError("material explicit Open did not change Studio source")
    hashes = [dict(step=s, kind=k, sha256=identities[i]) for s, k, i in HASHES]
    if not _equal(material["hashes"], hashes):
        raise ValueError("material source or Studio identities differ")
    _captures(material, proof, root)
    verify_catalog_loading(proof, root)
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED),
        "rendered_windows": len(FRAMES), "exact_identity_observations": len(HASHES),
        "fixture_preparation_verified": True, "cancel_retry_verified": True,
        "private_preview_ownership_verified": True, "pinned_destination_verified": True,
        "deduplicated_save_verified": True, "dirty_open_refusal_verified": True,
        "explicit_studio_open_verified": True, "standalone_original_recovery_verified": True,
        "async_saved_open_cancel_retry_verified": True, "stale_library_open_refusal_verified": True,
        "live_network_verified": False, "download_queue_execution_verified": False,
        "physical_input_verified": False, "physical_sound_verified": False,
    }


def _project_fixture(document=None):
    source = b"Version: 3.2\n" + (json.dumps(document or source_document(), ensure_ascii=False,
                                             separators=(",", ":")) + "\n").encode()
    name = b"online-sequencer-318702.autoplay"
    data = (b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), 0)
            + sha256(source).digest() + name + source)
    return data + sha256(data).digest()


def _library_fixture(project, first=True):
    def text(value):
        encoded = value.encode()
        return struct.pack("<I", len(encoded)) + encoded
    data = (b"PNMUSIC5PNMUSIC3" + struct.pack("<QIIQB", 2, 1, 0, 1, 0)
            + sha256(project).digest() + text("Fixture No Metrics")
            + text("pn-song-1-a1-0.pianino") + struct.pack("<IQI", 0, 3, 2))
    for identity, title, members in ((1, "Соло", [1] if first else []),
                                      (2, "Позже", [] if first else [1])):
        data += struct.pack("<Q", identity) + text(title) + struct.pack("<I", len(members))
        data += b"".join(struct.pack("<Q", i) for i in members)
    data += struct.pack("<Q", 0)
    return data + sha256(data).digest()


def self_test():
    # Validator fixtures only. These synthetic PNGs and envelopes are never
    # emitted as native application evidence or used for packaging.
    controller = Path(__file__).with_name("catalog_material_window.ps1").read_text(encoding="utf-8")
    calls = re.findall(r"^\s*Wait-Material(Metric|Studio) '([^']+)' (\d+) (-?\d+)\s*$",
                       controller, re.MULTILINE)
    assert tuple((s, "catalog" if f == "Metric" else "studio", int(m), int(v))
                 for f, s, m, v in calls) == EXPECTED
    assert "@('--ci','--extended-keys',$Bank,$Midi)" in controller
    assert "@('--ci','--extended-keys',$Bank,$savedPath)" in controller
    assert controller.count("$child=Start-MaterialChild '") == 3
    assert sha256(ORIGINAL).hexdigest() == SOURCE_SHA
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        material = fixed_evidence()
        material.update(checks=[dict(step=s, surface=f, metric=m, value=v) for s, f, m, v in EXPECTED],
                        captures=[], files=[], hashes=[], launches=[],
                        dirty=dict(before_velocity=89, after_velocity=90))
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     commit="a" * 40, exe_sha256="b" * 64, midi_sha256="c" * 64, bank_sha256="d" * 64,
                     physical_input=False, physical_sound=False,
                     catalog_material=material, client_surfaces=[])
        crate = Path(__file__).resolve().parents[2] / "crates/neon/src"
        project = _project_fixture()
        material["launches"] = [dict(stage=stage, ci=True, shortcut_profile="extended", input_sha256=value)
                                for stage, value in (("initial", proof["midi_sha256"]), ("dirty", proof["midi_sha256"]),
                                                     ("standalone", sha256(project).hexdigest()))]
        files = {
            "catalog-material-search.html": (crate / "catalog_fetch/fixtures/online-sequencer.html").read_bytes(),
            "catalog-material-source-318701.html": (crate / "catalog_material/fixtures/online-sequencer-318701.html").read_bytes(),
            "catalog-material-source-318702.html": (crate / "catalog_material/fixtures/online-sequencer-318702.html").read_bytes(),
            "catalog-material-original.sequence": ORIGINAL,
            "catalog-material-saved.pianino": project,
            "catalog-material-library.pnlib": _library_fixture(project),
            "catalog-material-rejected.sequence": BROKEN,
            "catalog-material-opened.sequence": ORIGINAL,
            "catalog-material-reopened.sequence": ORIGINAL,
        }
        for name, data in files.items():
            (root / name).write_bytes(data)
            material["files"].append(dict(file=name, sha256=sha256(data).hexdigest()))
        identities = dict(midi=proof["midi_sha256"], original=SOURCE_SHA,
                          broken=sha256(BROKEN).hexdigest(), saved=_project(project))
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
        fixture_catalog_loading(proof, root)
        assert verify_native_receipt(proof, root)["native_checks"] == len(EXPECTED)
        failures = 0

        def rejected(changed, *, scoped=False):
            nonlocal failures
            try:
                verify_native_receipt(changed, root, allow_scoped=scoped)
            except (ValueError, OSError, UnicodeError):
                failures += 1
            else:
                raise AssertionError("changed material evidence was accepted")

        for key in ("physical_audio", "live_network_verified", "download_queue_execution_verified"):
            altered = copy.deepcopy(proof)
            altered["catalog_material"][key] = True
            rejected(altered)
        for key in ("canceled_generation_refused", "private_preview_independent", "saved_destination_pinned",
                    "repeat_save_unchanged", "dirty_studio_refused", "restarted_source_recovered"):
            altered = copy.deepcopy(proof)
            altered["catalog_material"][key] = False
            rejected(altered)
        for field, value in (("metric", True), ("value", True), ("surface", "other"), ("step", "fabricated")):
            altered = copy.deepcopy(proof)
            altered["catalog_material"]["checks"][0][field] = value
            rejected(altered)
        for field in ("checks", "captures", "files", "hashes", "launches"):
            altered = copy.deepcopy(proof)
            altered["catalog_material"][field].pop()
            rejected(altered)
        altered = copy.deepcopy(proof)
        altered["catalog_material"]["launches"][1]["shortcut_profile"] = "default"
        rejected(altered)
        altered = copy.deepcopy(proof)
        altered["catalog_material"]["dirty"]["after_velocity"] = 89
        rejected(altered)
        altered = copy.deepcopy(proof)
        altered["catalog_material"]["hashes"][-1]["sha256"] = proof["midi_sha256"]
        rejected(altered)
        for field, value in (("matched", 1), ("same_owner_capture", False), ("recovered", True)):
            altered = copy.deepcopy(proof)
            altered["client_surfaces"][0][field] = value
            rejected(altered)
        for schema in ("pianino.catalog.window.v1", "pianino.p09.window.v1"):
            altered = copy.deepcopy(proof)
            altered["schema"] = schema
            rejected(altered, scoped=True)
        altered = copy.deepcopy(proof)
        altered["schema"] = "pianino.catalog-material.window.v1"
        rejected(altered)
        assert verify_native_receipt(altered, root, allow_scoped=True)["native_ui_verified"]
        for name in ("catalog-material-reopened.sequence", "catalog-material-library.pnlib",
                     "catalog-material-saved.pianino", "catalog-material-ready.png"):
            path = root / name
            original = path.read_bytes()
            path.write_bytes(original + b"\0")
            rejected(proof)
            path.write_bytes(original)
        # Recomputed checksums cannot bless a different destination or source.
        altered = copy.deepcopy(proof)
        replacement = _library_fixture(project, first=False)
        (root / FILE_NAMES[5]).write_bytes(replacement)
        altered["catalog_material"]["files"][5]["sha256"] = sha256(replacement).hexdigest()
        rejected(altered)
        (root / FILE_NAMES[5]).write_bytes(files[FILE_NAMES[5]])
        for key, value in (("Url", "https://onlinesequencer.net/318701"), ("Sha256", "0" * 64),
                           ("Data", base64.b64encode(BROKEN).decode()), ("Version", True)):
            doc = source_document()
            doc["PianinoCatalogSource"][key] = value
            replacement = _project_fixture(doc)
            try:
                _project(replacement)
            except ValueError:
                failures += 1
            else:
                raise AssertionError("changed source attachment was accepted")
        print(f"CATALOG_MATERIAL_RECEIPT_SELF_TEST_PASS {len(EXPECTED)} checks, {len(FRAMES)} frames; {failures} altered receipts rejected; synthetic fixtures only")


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
        proof = _strict_json(args.receipt.read_bytes().lstrip(b"\xef\xbb\xbf"))
        result = verify_native_receipt(proof, args.frames or args.receipt.parent,
                                       allow_scoped=args.allow_scoped)
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
