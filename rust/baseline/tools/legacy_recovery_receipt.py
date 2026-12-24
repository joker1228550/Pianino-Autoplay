#!/usr/bin/env python3
"""Exact tiny-profile proof of explicit legacy recovery; never a user archive."""
import copy
from hashlib import sha256
import io
import json
from pathlib import Path, PurePosixPath
import re
import struct
import tempfile
import zipfile

import legacy_recovery_fixture as fixture
from notifications_receipt import _fixture_png, _png_dimensions


MIDI_SHA256 = "f1a54737b6b68650a7b27110043a0d8bf4c91d5274a5eea1c0ce07149c7fc403"
MUSIC = fixture.PROFILE + "/Music/"
INDEX = MUSIC + "music.pnlib"
QUEUE = MUSIC + "queue.pnq"
LEDGER = MUSIC + "legacy-restored.v1"
LOCK = LEDGER + ".lock"
ARCHIVE = fixture.PROFILE + "/" + fixture.ARCHIVE
FRAMES = {
    "legacy-recovery-trash-initial.png": (880, 520),
    "legacy-recovery-stale-refused.png": (880, 520),
    "legacy-recovery-corrupt-refused.png": (880, 520),
    "legacy-recovery-restored-distinct.png": (1280, 720),
    "legacy-recovery-queue-blocked.png": (880, 520),
    "legacy-recovery-queue-confirm.png": (880, 520),
    "legacy-recovery-active-queue.png": (1280, 720),
    "legacy-recovery-reopened.png": (880, 520),
}
CAPTURE = "WM_PRINTCLIENT/owned-client; submitted RGB verified"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def exact(actual, expected, label):
    """Booleans must not stand in for observed integers, including zero."""
    require(type(actual) is type(expected), label + " type differs")
    if isinstance(expected, dict):
        require(set(actual) == set(expected), label + " fields differ")
        for key, value in expected.items():
            exact(actual[key], value, label + "." + key)
    elif isinstance(expected, list):
        require(len(actual) == len(expected), label + " count differs")
        for index, value in enumerate(expected):
            exact(actual[index], value, f"{label}[{index}]")
    else:
        require(actual == expected, label + " differs")


def hash_value(value, width=64):
    require(type(value) is str and re.fullmatch(r"[0-9a-f]{" + str(width) + "}", value),
            "legacy evidence has an invalid identity")
    return value


def json_bytes(data):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate legacy evidence JSON field")
            result[key] = value
        return result

    require(len(data) <= fixture.MAX_FILE, "legacy JSON exceeds its tiny bound")
    return json.loads(data.decode("utf-8-sig"), object_pairs_hook=unique)


def studio():
    return dict(studio_state="Ready", studio_notes=83, studio_frame=0, studio_audio=0,
                studio_link=0, studio_home=0, studio_source_sha256=MIDI_SHA256)


def expected_snapshots():
    # Every field is an actual native metric, recorded only after the worker
    # exits. The sequence binds the separate prepare/confirm/cancel actions.
    row = dict(open=1, tab=0, phase=2, error=0, rows=2, current=0, marked=0,
               can_apply=0, available_only=0, result=0, legacy_id=fixture.B,
               row_state=1, native_id=0, segment=0, queue_items=0, snapshot_ready=1,
               confirmation=0, writing=0, restore_actions=0, queue_actions=0,
               library_count=1, favorites=0, checked=0, **studio())
    result = []

    def add(step, **changes):
        row.update(changes)
        result.append(dict(step=step, **row))

    add("initial-trash")
    add("initial-queue-b", tab=1, rows=3, can_apply=1, row_state=6, segment=1)
    add("initial-queue-missing", current=1, legacy_id=fixture.D, row_state=5)
    add("initial-queue-active", current=2, legacy_id=fixture.A, row_state=2, native_id=1, segment=2)
    add("restore-stale-confirm", tab=0, rows=2, current=0, legacy_id=fixture.B,
        row_state=1, native_id=0, segment=0, phase=4, marked=1, confirmation=1)
    add("restore-stale-refused", phase=2, error=1, confirmation=0)
    add("restore-archive-confirm", phase=4, error=0, confirmation=1, favorites=1)
    add("restore-archive-refused", phase=2, error=1, confirmation=0)
    add("restore-b-confirm", phase=4, error=0, confirmation=1)
    add("restore-b-cancelled", phase=2, confirmation=0)
    add("restored-b", row_state=2, native_id=2, marked=0, can_apply=0,
        result=1, restore_actions=1, library_count=2, favorites=2, checked=1)
    add("restored-c-confirm", current=1, legacy_id=fixture.C, row_state=1, native_id=0,
        phase=4, marked=1, can_apply=1, confirmation=1)
    add("restored-bc", row_state=2, native_id=3, phase=2, marked=0, can_apply=0,
        confirmation=0, restore_actions=2, library_count=3)
    add("restore-changed-confirm", current=0, legacy_id=fixture.B, native_id=2,
        phase=4, marked=1, can_apply=1, confirmation=1)
    # On-disk corruption does not rewrite the library digest. The old view
    # remains state2; the apply preflight must detect the actual changed bytes.
    add("restore-changed-refused", phase=2, error=1, confirmation=0)
    add("restored-b-retry", error=0, marked=0, can_apply=0, result=0, restore_actions=3)
    add("queue-existing-b", tab=1, rows=3, can_apply=1, segment=1, queue_items=1)
    add("queue-existing-missing", current=1, legacy_id=fixture.D, row_state=5, native_id=0)
    add("queue-existing-active", current=2, legacy_id=fixture.A, row_state=2, native_id=1, segment=2)
    add("queue-all-refused", current=0, legacy_id=fixture.B, native_id=2, segment=1, error=1)
    add("queue-available-confirm", phase=4, error=0, available_only=1, confirmation=3)
    add("queue-confirm-cancelled", phase=2, confirmation=0)
    add("queue-stale-confirm", phase=4, confirmation=3)
    add("queue-stale-refused", phase=2, error=1, confirmation=0)
    add("queue-retry-confirm", phase=4, error=0, confirmation=3)
    add("queue-applied", phase=2, confirmation=0, queue_items=2, result=2, queue_actions=1)
    add("reopened-trash-b", tab=0, rows=2, can_apply=0, segment=0, available_only=0,
        result=0, restore_actions=0, queue_actions=0)
    add("reopened-trash-c", current=1, legacy_id=fixture.C, native_id=3)
    add("reopened-queue-b", tab=1, rows=3, can_apply=1, current=0,
        legacy_id=fixture.B, native_id=2, segment=1)
    add("reopened-queue-missing", current=1, legacy_id=fixture.D, row_state=5, native_id=0)
    add("reopened-queue-active", current=2, legacy_id=fixture.A, row_state=2, native_id=1, segment=2)
    return result


EXPECTED = expected_snapshots()
QUEUE_EXPECTED = [dict(step=step, open=1, items=2, current=0, position_nonzero=0,
                       selected=2, phase=0, repeat=0, shuffle=0, speed=100, error=0,
                       first=2, second=1, third=0, position=0, **studio())
                  for step in ("activated", "reopened")]


def fixed_evidence():
    return dict(schema="pianino.legacy-recovery.native.v1", synthetic_files=True,
                physical_input=False, physical_sound=False, physical_audio=False,
                live_network=False, real_user_playlist=False, autoplay=False,
                source_and_archive_preserved=True, distinct_ids_restored=True,
                stale_index_refused=True, corrupt_archive_refused=True,
                mapped_file_overwrite_refused=True, idempotent_restart_verified=True,
                unavailable_queue_refused=True, explicit_queue_replacement_verified=True,
                stale_queue_refused=True, confirmation_cancel_preserved=True,
                native_queue_no_autoplay=True, passed=True)


def fixed_fixture():
    return dict(schema="pianino.legacy-recovery.fixture.v1", synthetic_files=True,
                active=1, trash=2, pending_queue=3, initially_unavailable=2,
                legacy_skip_unavailable=False, active_native_id=1,
                original_bytes_equal=True, original_ids_distinct=True,
                native_queue_initially_empty=True, real_migration_commands=6,
                preservation_members=6, real_user_profile=False, profile_activated=False,
                passed=True)


def fingerprint(files):
    # Matches the published directory grammar, independently from the CLI.
    body = b"pianino-revision-files-v1\0"
    for name, data in sorted(files.items()):
        encoded = name.encode("utf-8")
        body += struct.pack("<Q", len(encoded)) + encoded
        body += struct.pack("<Q", len(data)) + sha256(data).digest()
    return fixture.digest(body)


def first_start(native_hash):
    return (f"PIANINO-FIRST-START-1\nnative.sha256={native_hash}\nselection=direct\n"
            "profile=PianinoStudio/NeonPreview\nstartup=empty-studio\n"
            "active-jobs=excluded\nscope=initial-copy-only\n").encode("ascii")


def active_metadata():
    entry = dict(Id=fixture.A, FileName=fixture.A + ".autoplay", Title=fixture.TITLES[fixture.A],
                 ContentHash="7" * 64, Notes=2, DurationMs=7000.0, IsFavourite=False,
                 CheckedInStudio=False, VerifiedInGame=False, TempoPercent=100.0, Tags=[],
                 HasMetadata=False, MetadataVersion=0, TitleIsCustom=False, HasCover=False)
    row = dict(Entry=entry, FileHash=fixture.SOURCE_NAMES["active"][1], OriginalIncluded=False,
               UserTitle=False, UserCover=False, CoverHidden=False)
    return json.dumps(dict(Version=1, Songs=[row], Collections=[]), ensure_ascii=False,
                      separators=(",", ":")).encode("utf-8")


def ledger(archive_hash, identities):
    text = (f"PIANINO-LEGACY-RESTORED-1\narchive.sha256={archive_hash}\n"
            f"entries={len(identities)}\n")
    for old, native in identities:
        text += (f"song={old};native={native};source.sha256={fixture.SOURCE_NAMES['trash'][1]};"
                 f"project.sha256={fixture.digest(fixture.wrapper(old))}\n")
    return (text + f"sha256={fixture.digest(text.encode('ascii'))}\n").encode("ascii")


def inventory(rows, files, label):
    require(type(rows) is list and 0 < len(rows) <= 128, label + " inventory count differs")
    names = []
    for row in rows:
        require(type(row) is dict and set(row) == {"path", "length", "sha256", "modified_ns"},
                label + " inventory fields differ")
        name = row["path"]
        require(type(name) is str and name in files and name not in names,
                label + " inventory path differs")
        require(type(row["length"]) is int and row["length"] == len(files[name]),
                label + " inventory length differs")
        require(hash_value(row["sha256"]) == fixture.digest(files[name]),
                label + " inventory content differs")
        require(type(row["modified_ns"]) is int and row["modified_ns"] > 0,
                label + " inventory time is missing")
        names.append(name)
    require(set(names) == set(files) and names == sorted(names), label + " inventory is incomplete")
    require(sum(map(len, files.values())) <= fixture.MAX_TREE, label + " tree exceeds its bound")


def subtree(files, prefix):
    return {name[len(prefix):]: data for name, data in files.items() if name.startswith(prefix)}


def verify_migration(protected, first, receipt):
    exact(protected["App"], fixture.source_files(), "immutable tiny legacy source")
    candidate, native = protected["Candidate"], protected["Native"]
    raw = fixture.sources()
    archive = candidate[fixture.ARCHIVE]
    fixture.preservation(archive)
    require(native[fixture.ARCHIVE] == archive == first[ARCHIVE], "preservation lineage differs")
    require(receipt["preservation_sha256"] == fixture.digest(archive), "preservation receipt differs")
    require(fixture.digest(candidate["candidate.manifest"]) == receipt["candidate_sha256"],
            "candidate receipt differs")
    require(fixture.digest(native["native.manifest"]) == receipt["native_sha256"],
            "native receipt differs")
    require(first["initial-native.manifest"] == native["native.manifest"], "initial native marker differs")
    marker = first_start(receipt["native_sha256"])
    require(first["first-start.manifest"] == marker
            and fixture.digest(marker) == receipt["first_start_sha256"], "first-start lineage differs")
    expected_first = {fixture.PROFILE + "/" + key: value for key, value in native.items()
                      if key != "native.manifest"}
    expected_first.update({"first-start.manifest": marker,
                           "initial-native.manifest": native["native.manifest"]})
    exact(first, expected_first, "initial working copy")
    active_hash, trash_hash = (fixture.SOURCE_NAMES[kind][1] for kind in ("active", "trash"))
    expected_candidate = {
        "candidate.manifest", "shortcuts.v1", "settings-review.v1", fixture.ARCHIVE,
        "library.pianino.zip", f"songs/{active_hash}.autoplay", f"songs/{trash_hash}.autoplay",
    }
    require(set(candidate) == expected_candidate, "candidate fixture membership differs")
    require(candidate[f"songs/{active_hash}.autoplay"] == raw["active"]
            and candidate[f"songs/{trash_hash}.autoplay"] == raw["trash"], "candidate sources differ")
    exact(fixture.safe_zip(candidate["library.pianino.zip"], maximum=32768, max_members=2),
          {"library.json": active_metadata(), f"songs/{fixture.A}.autoplay": raw["active"]},
          "portable active-only library")
    require(fixture.digest(candidate["shortcuts.v1"]) == "2bc6eac9cbc9a0e7aec873d14a7503b9e7285a35566777249153bc2154136502"
            and fixture.digest(candidate["settings-review.v1"]) == "4940fd1ed314a4463a2f0f968963bbcbb1b1a3b2a9e1958acbdfc9726789de52",
            "fixture shortcut or default settings provenance differs")
    rows = fixture.library(native["Music/music.pnlib"])
    require(len(rows) == 1, "migration activated archived rows")
    active = rows[0]
    require(active["sha256"] == active_hash and active["title"] == fixture.TITLES[fixture.A]
            and active["favorite"] is False and active["checked"] is False and active["tags"] == [],
            "active migration metadata differs")
    path = PurePosixPath(active["path"])
    require(len(path.parts) == 2 and re.fullmatch(r"pn-import-[0-9a-f]+-[0-9a-f]+-[0-9a-f]+", path.parts[0])
            and path.name == active_hash + ".autoplay", "active managed path differs")
    folder = path.parts[0]
    native_names = {"native.manifest", "shortcuts.v1", "settings-review.v1", fixture.ARCHIVE,
                    "migration-map.v1", "Music/music.pnlib", "Music/queue.pnq",
                    "Music/" + active["path"], f"Music/{folder}/{active_hash}.info"}
    # Preserve both historical layouts, but bind the exact inert lease to
    # the sealed native index hash and to every subsequent working snapshot.
    library_lease = "Music/music.pnlib.lease"
    if library_lease in native:
        require(native[library_lease] == b"", "native library lease is not inert")
        native_names.add(library_lease)
    require(set(native) == native_names and native["Music/" + active["path"]] == raw["active"],
            "native fixture membership or active bytes differ: missing="
            + repr(sorted(native_names - set(native))) + "; added=" + repr(sorted(set(native) - native_names)))
    require(native[f"Music/{folder}/{active_hash}.info"] == active_metadata(),
            "native active sidecar lost its original identity")
    require(fixture.queue(native["Music/queue.pnq"]) == [], "legacy queue activated during migration")
    require(native["shortcuts.v1"] == candidate["shortcuts.v1"]
            and native["settings-review.v1"] == candidate["settings-review.v1"], "settings lineage differs")
    mapping = (f"PIANINO-MIGRATION-MAP-1\nsource={receipt['candidate_sha256']}\n"
               f"archive={fixture.digest(candidate['library.pianino.zip'])}\n"
               "scope=indexed-library-and-verified-shortcuts\ntracks=1\ncollections=0\ndeferred=1\n"
               f"song={fixture.A};native=1;sha256={active_hash}\ndeferred_sha256={trash_hash}\n").encode("ascii")
    require(native["migration-map.v1"] == mapping, "active ID mapping or deferred trash differs")
    candidate_text = candidate["candidate.manifest"].decode("utf-8")
    candidate_prefix = (
        f"PIANINO-INACTIVE-REVISION-5\nplan={receipt['plan_sha256']}\n"
        f"shortcuts.sha256={fixture.digest(candidate['shortcuts.v1'])}\n"
        f"shortcuts.bytes={len(candidate['shortcuts.v1'])}\n"
        f"settings_review.sha256={fixture.digest(candidate['settings-review.v1'])}; bytes={len(candidate['settings-review.v1'])}\n"
        f"ui=absent\npreservation.sha256={fixture.digest(archive)}; bytes={len(archive)}\n"
        f"library=portable; sha256={fixture.digest(candidate['library.pianino.zip'])}; bytes={len(candidate['library.pianino.zip'])}\n"
    )
    roots = {key: value for key, value in candidate.items()
             if "/" not in key and key != "candidate.manifest"}
    songs = subtree(candidate, "songs/")
    candidate_middle = "".join(f"file={name}; bytes={len(body)}\n" for name, body in sorted(songs.items()))
    for identity, hashed in ((fixture.A, active_hash), (fixture.B, trash_hash), (fixture.C, trash_hash)):
        candidate_middle += f'source="{identity}.autoplay"; sha256={hashed}\n'
    candidate_tail = (f"root_files.sha256={fingerprint(roots)}\n"
                      f"song_files.sha256={fingerprint(songs)}\n")
    require(candidate_text == candidate_prefix + candidate_middle + candidate_tail,
            "candidate source or directory identity differs")
    root_files = {key: value for key, value in native.items() if "/" not in key and key != "native.manifest"}
    music_files = {key: native["Music/" + key] for key in ("music.pnlib", "queue.pnq")}
    if library_lease in native:
        music_files["music.pnlib.lease"] = native[library_lease]
    assets = subtree(native, f"Music/{folder}/")
    native_marker = (
        f"PIANINO-NATIVE-LIBRARY-5\nsource={receipt['candidate_sha256']}\ntracks=1\ncollections=0\ndeferred=1\n"
        f"folder={folder}\nroot.sha256={fingerprint(root_files)}\nindex.sha256={fingerprint(music_files)}\n"
        f"assets.sha256={fingerprint(assets)}\nmap.sha256={fixture.digest(mapping)}\n"
        f"settings.sha256={fixture.digest(native['settings-review.v1'])}\n"
        f"preservation.sha256={fixture.digest(archive)}; bytes={len(archive)}; trash=2; pending_queue=3; unavailable_queue=2\n"
    ).encode("ascii")
    require(native["native.manifest"] == native_marker, "native marker does not bind the exact files")


def verify_files(data, receipt):
    files = fixture.safe_zip(data)
    protected = {name: subtree(files, f"protected/{name}/") for name in ("App", "Candidate", "Native")}
    used = {"protected/" + name + "/" + path for name, rows in protected.items() for path in rows}
    states, inventories, baseline_protected = {}, {}, None
    for stage in fixture.STAGES:
        prefix = "states/" + stage + "/"
        state = subtree(files, prefix + "working/")
        name = prefix + "inventory.json"
        require(name in files, "legacy stage inventory is missing: " + stage)
        observed = json_bytes(files[name])
        require(type(observed) is dict and set(observed) == {"schema", "stage", "protected", "working"}
                and observed["schema"] == "pianino.legacy-recovery.inventory.v1" and observed["stage"] == stage,
                "legacy stage inventory schema differs")
        require(type(observed["protected"]) is dict and set(observed["protected"]) == set(protected),
                "legacy protected inventory is incomplete")
        for key, raw in protected.items():
            inventory(observed["protected"][key], raw, "protected " + key)
        if baseline_protected is None:
            baseline_protected = observed["protected"]
        else:
            exact(observed["protected"], baseline_protected, "preserved source timestamps")
        inventory(observed["working"], state, stage)
        states[stage], inventories[stage] = state, {row["path"]: row for row in observed["working"]}
        used.add(name)
        used.update(prefix + "working/" + path for path in state)
    require(set(files) == used, "legacy raw evidence has missing or unclaimed members")
    verify_migration(protected, states["initial"], receipt)

    def same(before, after):
        exact(states[after], states[before], after + " file bytes")
        exact(inventories[after], inventories[before], after + " file timestamps")

    def changes(before, after, changed, added=()):
        old, new = states[before], states[after]
        require(set(new) == set(old) | set(added) and not set(old) & set(added),
                after + " has unexpected new, missing or overwritten files")
        for name, body in old.items():
            if name not in changed:
                require(new[name] == body, after + " altered a protected file: " + name)
                exact(inventories[after][name], inventories[before][name], after + " protected metadata")
        for name in changed:
            require(name in old and new[name] != old[name], after + " mutation is missing")

    same("initial", "opened")
    changes("opened", "stale-index", {INDEX})
    initial = bytearray(states["opened"][INDEX])
    initial[fixture.library(bytes(initial))[0]["favorite_offset"]] = 1
    initial[-32:] = sha256(initial[:-32]).digest()
    require(states["stale-index"][INDEX] == bytes(initial), "stale index mutation was not the exact valid edit")
    same("stale-index", "stale-index-refused")
    changes("stale-index-refused", "corrupt-archive", {ARCHIVE})
    flipped = bytearray(states["stale-index-refused"][ARCHIVE])
    flipped[-1] ^= 1
    require(states["corrupt-archive"][ARCHIVE] == bytes(flipped), "archive fixture mutation differs")
    same("corrupt-archive", "corrupt-archive-refused")
    same("stale-index-refused", "archive-recovered")
    same("archive-recovered", "restore-cancelled")
    archive_hash = receipt["preservation_sha256"]
    active_row = fixture.library(states["stale-index"][INDEX])[0]
    paths = {}
    for stage, count in (("restored-b", 2), ("restored-bc", 3)):
        rows = fixture.library(states[stage][INDEX])
        require(len(rows) == count, "restored library row count differs")
        # Offsets change with the schema; all actual song metadata must survive.
        clean = lambda row: {key: value for key, value in row.items() if key != "favorite_offset"}
        exact(clean(rows[0]), clean(active_row), stage + " active song")
        for old, native in ((fixture.B, 2), (fixture.C, 3))[:count - 1]:
            row = rows[native - 1]
            require(re.fullmatch(r"pn-song-" + str(native) + r"-[0-9a-f]+-[0-9]+\.pianino", row["path"]),
                    "restored path is not its new managed native file")
            if old in paths:
                require(paths[old] == row["path"], "restored native path was replaced")
            paths[old] = row["path"]
            expected = dict(id=native, favorite=old == fixture.B, sha256=fixture.digest(fixture.wrapper(old)),
                            title=fixture.TITLES[old], path=row["path"], checked=old == fixture.B,
                            tags=["архив" if old == fixture.B else "дубль"])
            exact(clean(row), expected, stage + " restored metadata")
            require(states[stage][MUSIC + row["path"]] == fixture.wrapper(old), "restored exact original bytes differ")
        require(states[stage][LEDGER] == ledger(archive_hash, [(fixture.B, 2), (fixture.C, 3)][:count - 1]),
                "legacy-to-native restoration ledger differs")
        require(states[stage][LOCK] == b"", "legacy writer lease is not the inert empty file")
    changes("restore-cancelled", "restored-b", {INDEX}, {LEDGER, LOCK, MUSIC + paths[fixture.B]})
    changes("restored-b", "restored-bc", {INDEX, LEDGER}, {MUSIC + paths[fixture.C]})
    b_path = MUSIC + paths[fixture.B]
    changes("restored-bc", "changed-wrapper", {b_path})
    flipped = bytearray(fixture.wrapper(fixture.B))
    flipped[-1] ^= 1
    require(states["changed-wrapper"][b_path] == bytes(flipped), "mapped-file mutation differs")
    same("changed-wrapper", "changed-wrapper-refused")
    same("restored-bc", "retry-b")
    changes("retry-b", "queue-existing", {QUEUE})
    expected_queue = fixture.queue_bytes([(3, fixture.digest(fixture.wrapper(fixture.C)), 100)])
    require(states["queue-existing"][QUEUE] == expected_queue, "pre-existing real native queue differs")
    same("queue-existing", "queue-all-refused")
    same("queue-existing", "queue-cancelled")
    changes("queue-cancelled", "queue-stale", {QUEUE})
    expected_queue = fixture.queue_bytes([(3, fixture.digest(fixture.wrapper(fixture.C)), 95)])
    require(states["queue-stale"][QUEUE] == expected_queue, "stale native queue edit differs")
    same("queue-stale", "queue-stale-refused")
    # The newer cooperating writer creates one persistent inert OS lease
    # on its first successful changed save. A stale refusal must not create
    # it. Accept the original exact legacy fixture or the exact new layout;
    # do not ignore arbitrary files, changed metadata, or other mutations.
    queue_lease = MUSIC + "queue.pnq.lease"
    added_lease = {queue_lease} if queue_lease in states["queue-applied"] else set()
    changes("queue-stale-refused", "queue-applied", {QUEUE}, added_lease)
    if added_lease:
        require(states["queue-applied"][queue_lease] == b"",
                "queue writer lease is not inert")
    expected_queue = fixture.queue_bytes([(2, fixture.digest(fixture.wrapper(fixture.B)), 100),
                                          (1, fixture.SOURCE_NAMES["active"][1], 100)])
    require(states["queue-applied"][QUEUE] == expected_queue, "explicit queue replacement/order/cursor differs")
    same("queue-applied", "reopened")
    same("queue-applied", "finished")
    return len(files)


def verify_native_receipt(proof, receipt_dir):
    """Require exact-source window observations and independently checked bytes."""
    require(type(proof) is dict and proof.get("schema") == "pianino.m1.window.v1"
            and proof.get("passed") is True and proof.get("closed_cleanly") is True
            and proof.get("physical_input") is False and proof.get("physical_sound") is False,
            "missing successful native main-window receipt")
    for name, width in (("commit", 40), ("exe_sha256", 64), ("bank_sha256", 64), ("midi_sha256", 64)):
        hash_value(proof.get(name), width)
    require(proof["midi_sha256"] == MIDI_SHA256, "legacy current-studio source is not the pinned tiny score")
    data, fixed = proof.get("legacy_recovery"), fixed_evidence()
    variable = {"commit", "owner_exe_sha256", "bank_sha256", "midi_sha256", "companion_sha256",
                "snapshots", "queue_snapshots", "captures", "files", "clean_exits"}
    require(type(data) is dict and set(data) == set(fixed) | variable, "legacy native evidence fields differ")
    for key, value in fixed.items():
        exact(data[key], value, key)
    for name, parent in (("commit", "commit"), ("owner_exe_sha256", "exe_sha256"),
                         ("bank_sha256", "bank_sha256"), ("midi_sha256", "midi_sha256")):
        exact(data[name], proof[parent], "native owner " + name)
    hash_value(data["companion_sha256"])
    exact(data["snapshots"], EXPECTED, "legacy native observations")
    exact(data["queue_snapshots"], QUEUE_EXPECTED, "real native queue observations")
    exact(data["clean_exits"], [dict(stage=stage, exit_code=0) for stage in ("edit", "reopen")],
          "legacy clean process exits")
    root = Path(receipt_dir)
    file_rows = data["files"]
    require(type(file_rows) is list and len(file_rows) == 2, "legacy fixture artifacts are incomplete")
    payloads = {}
    for row, name in zip(file_rows, (fixture.FIXTURE_NAME, fixture.FILES_NAME)):
        require(type(row) is dict and set(row) == {"file", "sha256"} and row["file"] == name,
                "legacy artifact name or fields differ")
        path = root / name
        require(path.is_file() and not path.is_symlink(), "legacy artifact missing or redirected")
        body = path.read_bytes()
        require(len(body) <= 8 * 1024 * 1024 and fixture.digest(body) == hash_value(row["sha256"]),
                "legacy artifact bytes differ: " + name)
        payloads[name] = body
    receipt, fixed = json_bytes(payloads[fixture.FIXTURE_NAME]), fixed_fixture()
    hashes = {"plan_sha256", "candidate_sha256", "native_sha256", "first_start_sha256", "preservation_sha256"}
    require(type(receipt) is dict and set(receipt) == set(fixed) | hashes | {"commit", "companion_sha256"},
            "legacy migration fixture fields differ")
    for key, value in fixed.items():
        exact(receipt[key], value, "migration " + key)
    exact(receipt["commit"], data["commit"], "fixture source commit")
    exact(receipt["companion_sha256"], data["companion_sha256"], "fixture companion identity")
    for name in hashes:
        hash_value(receipt[name])
    members = verify_files(payloads[fixture.FILES_NAME], receipt)
    captures = data["captures"]
    require(type(captures) is list and len(captures) == len(FRAMES), "legacy native images are incomplete")
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    for row, (name, dimensions) in zip(captures, FRAMES.items()):
        require(type(row) is dict and set(row) == fields and row["file"] == name
                and row["state"] == "Ready" and row["capture"] == CAPTURE,
                "legacy capture fields or ownership differ")
        require(all(type(row[key]) is int for key in ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                and (row["width"], row["height"]) == dimensions and row["dpi"] == 96
                and 8 <= row["colors"] <= row["sampled"] and 10 <= row["bright"] <= row["nonblack"] <= row["sampled"]
                and row["nonblack"] >= 100, "legacy capture geometry or RGB observation differs")
        path = root / name
        require(path.is_file() and not path.is_symlink(), "legacy image missing or redirected")
        body = path.read_bytes()
        require(fixture.digest(body) == hash_value(row["sha256"]) and _png_dimensions(body) == dimensions,
                "legacy image bytes differ")
    return dict(native_ui_verified=True, native_snapshots=len(EXPECTED), queue_snapshots=len(QUEUE_EXPECTED),
                rendered_windows=len(FRAMES), fixture_stages=len(fixture.STAGES), evidence_members=members,
                clean_exits=2, real_migration_commands=6, companion_sha256=data["companion_sha256"],
                original_trash_ids=2, distinct_native_ids=2, active_queue_items=2,
                source_and_archive_preserved=True, explicit_restore_confirmed=True,
                stale_index_refused=True, corrupt_archive_refused=True, changed_mapped_file_refused=True,
                idempotent_restart_verified=True, unavailable_queue_refused=True,
                explicit_queue_replacement_verified=True, stale_queue_refused=True,
                confirmation_cancel_preserved=True, native_queue_no_autoplay=True,
                physical_input_verified=False, physical_audio_verified=False, user_archive_verified=False)


def _test_zip(files):
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_STORED) as archive:
        for name, data in sorted(files.items()):
            info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
            info.external_attr = 0o100600 << 16
            archive.writestr(info, data)
    return output.getvalue()


def _test_library(count, favorite=True):
    active = fixture.SOURCE_NAMES["active"][1]
    paths = [f"pn-import-1-1-0/{active}.autoplay", "pn-song-2-1-0.pianino", "pn-song-3-1-0.pianino"]
    hashes = [active, fixture.digest(fixture.wrapper(fixture.B)), fixture.digest(fixture.wrapper(fixture.C))]
    body = b"PNMUSIC5" + (b"PNMUSIC1" if count == 1 else b"PNMUSIC2")
    body += struct.pack("<QII", count + 1, count, 0)
    for index, old in enumerate((fixture.A, fixture.B, fixture.C)[:count]):
        body += struct.pack("<QB", index + 1, favorite if index == 0 else index == 1)
        body += bytes.fromhex(hashes[index])
        for value in (fixture.TITLES[old], paths[index]):
            encoded = value.encode("utf-8")
            body += struct.pack("<I", len(encoded)) + encoded
    if count > 1:
        body += struct.pack("<I", count - 1)
        for identity in range(2, count + 1):
            tag = ("архив" if identity == 2 else "дубль").encode("utf-8")
            body += struct.pack("<QBBB", identity, identity == 2, 1, len(tag)) + tag
    return body + sha256(body).digest()


def _test_migration(*, durable=False):
    """Validator inputs only: no fabricated claim of companion/UI execution."""
    raw = fixture.sources()
    active, trash = (fixture.SOURCE_NAMES[kind][1] for kind in ("active", "trash"))
    shortcuts = b"PNSHORT1" + struct.pack("<3H", 0x71, 0x72, 0x73) + b"\0" * 100
    shortcuts += sha256(shortcuts).digest()
    fields = ("SettingsMigrationVersion GetSongBpmApiKey SpeedMultiplier SingleKeyHoldMs "
              "ChordInternalDelayMs MaxNotesPerBurst BurstGapMs HasRunBefore StartHotkey StopHotkey "
              "PauseHotkey PauseHotkeyMigrationVersion31710 LoopEnabled CustomizedPauseCharacters "
              "LastSongTitle LastSongSource LastSongSourceKind CurrentPlaylistEntryPath AutoMidiOctave "
              "MidiOctaveOffset ApplyTempoToCustomization DraftNotation OutputChoice "
              "LastExternalOutputRoute MidiOutputDeviceName AutoTuneKeyboard KeyboardMode "
              "TempoChangesExplicitlyAllowed").split()
    review = ("PIANINO-SETTINGS-REVIEW-1\nscope=shortcuts-and-empty-queue-options\nrelease=3.18.7\n"
              "backup=0\nunknown=0\nplayback=None;shuffle=0\n" + "".join(name + "=absent\n" for name in fields)
              + "active-jobs=excluded\nremaining-profile-data=deferred\n").encode("ascii")
    archive = _test_zip(fixture.expected_preservation_files())
    portable = _test_zip({"library.json": active_metadata(), f"songs/{fixture.A}.autoplay": raw["active"]})
    candidate = {"shortcuts.v1": shortcuts, "settings-review.v1": review,
                 fixture.ARCHIVE: archive, "library.pianino.zip": portable,
                 f"songs/{active}.autoplay": raw["active"], f"songs/{trash}.autoplay": raw["trash"]}
    receipt = dict(fixed_fixture(), commit="a" * 40, companion_sha256="c" * 64, plan_sha256="d" * 64,
                   preservation_sha256=fixture.digest(archive))
    marker = (f"PIANINO-INACTIVE-REVISION-5\nplan={receipt['plan_sha256']}\n"
              f"shortcuts.sha256={fixture.digest(shortcuts)}\nshortcuts.bytes={len(shortcuts)}\n"
              f"settings_review.sha256={fixture.digest(review)}; bytes={len(review)}\n"
              f"ui=absent\npreservation.sha256={fixture.digest(archive)}; bytes={len(archive)}\n"
              f"library=portable; sha256={fixture.digest(portable)}; bytes={len(portable)}\n")
    songs = subtree(candidate, "songs/")
    marker += "".join(f"file={name}; bytes={len(data)}\n" for name, data in sorted(songs.items()))
    for identity, hashed in ((fixture.A, active), (fixture.B, trash), (fixture.C, trash)):
        marker += f'source="{identity}.autoplay"; sha256={hashed}\n'
    marker += (f"root_files.sha256={fingerprint({k: v for k, v in candidate.items() if '/' not in k})}\n"
               f"song_files.sha256={fingerprint(songs)}\n")
    candidate["candidate.manifest"] = marker.encode("utf-8")
    receipt["candidate_sha256"] = fixture.digest(candidate["candidate.manifest"])
    mapping = (f"PIANINO-MIGRATION-MAP-1\nsource={receipt['candidate_sha256']}\narchive={fixture.digest(portable)}\n"
               "scope=indexed-library-and-verified-shortcuts\ntracks=1\ncollections=0\ndeferred=1\n"
               f"song={fixture.A};native=1;sha256={active}\ndeferred_sha256={trash}\n").encode("ascii")
    native = {"shortcuts.v1": shortcuts, "settings-review.v1": review, fixture.ARCHIVE: archive,
              "migration-map.v1": mapping, "Music/music.pnlib": _test_library(1, favorite=False),
              "Music/queue.pnq": fixture.queue_bytes([]),
              f"Music/pn-import-1-1-0/{active}.autoplay": raw["active"],
              f"Music/pn-import-1-1-0/{active}.info": active_metadata()}
    root_hash = fingerprint({k: v for k, v in native.items() if "/" not in k})
    if durable:
        native["Music/music.pnlib.lease"] = b""
    music_hash = fingerprint({k[6:]: v for k, v in native.items()
                              if k.startswith("Music/") and "/" not in k[6:]})
    asset_hash = fingerprint(subtree(native, "Music/pn-import-1-1-0/"))
    marker = (f"PIANINO-NATIVE-LIBRARY-5\nsource={receipt['candidate_sha256']}\ntracks=1\ncollections=0\ndeferred=1\n"
              f"folder=pn-import-1-1-0\nroot.sha256={root_hash}\nindex.sha256={music_hash}\nassets.sha256={asset_hash}\n"
              f"map.sha256={fixture.digest(mapping)}\nsettings.sha256={fixture.digest(review)}\n"
              f"preservation.sha256={fixture.digest(archive)}; bytes={len(archive)}; trash=2; pending_queue=3; unavailable_queue=2\n")
    native["native.manifest"] = marker.encode("ascii")
    receipt["native_sha256"] = fixture.digest(native["native.manifest"])
    initial = {fixture.PROFILE + "/" + key: value for key, value in native.items() if key != "native.manifest"}
    initial["initial-native.manifest"] = native["native.manifest"]
    initial["first-start.manifest"] = first_start(receipt["native_sha256"])
    receipt["first_start_sha256"] = fixture.digest(initial["first-start.manifest"])
    return {"App": fixture.source_files(), "Candidate": candidate, "Native": native}, initial, receipt


def _test_files(protected, initial, receipt):
    files, stages, times = {}, {}, {}
    protected_inventory = {}
    for name, tree in protected.items():
        protected_inventory[name] = []
        for path, data in sorted(tree.items()):
            files[f"protected/{name}/{path}"] = data
            protected_inventory[name].append(dict(path=path, length=len(data), sha256=fixture.digest(data), modified_ns=1))

    def add(stage, changes=None, base=None):
        before = base or (list(stages)[-1] if stages else None)
        current = dict(stages[before] if before else initial)
        clock = dict(times[before] if before else {key: 1 for key in initial})
        for name, value in (changes or {}).items():
            current[name] = value
            clock[name] = len(stages) + 2
        stages[stage], times[stage] = current, clock
        observed = dict(schema="pianino.legacy-recovery.inventory.v1", stage=stage,
                        protected=protected_inventory, working=[dict(path=key, length=len(value),
                        sha256=fixture.digest(value), modified_ns=clock[key]) for key, value in sorted(current.items())])
        prefix = "states/" + stage + "/"
        files[prefix + "inventory.json"] = json.dumps(observed).encode("utf-8")
        files.update({prefix + "working/" + key: value for key, value in current.items()})

    add("initial")
    add("opened")
    add("stale-index", {INDEX: _test_library(1)})
    add("stale-index-refused")
    changed = bytearray(initial[ARCHIVE])
    changed[-1] ^= 1
    add("corrupt-archive", {ARCHIVE: bytes(changed)})
    add("corrupt-archive-refused")
    add("archive-recovered", base="stale-index-refused")
    add("restore-cancelled")
    b, c = fixture.wrapper(fixture.B), fixture.wrapper(fixture.C)
    add("restored-b", {INDEX: _test_library(2), MUSIC + "pn-song-2-1-0.pianino": b,
                      LEDGER: ledger(receipt["preservation_sha256"], [(fixture.B, 2)]), LOCK: b""})
    add("restored-bc", {INDEX: _test_library(3), MUSIC + "pn-song-3-1-0.pianino": c,
                       LEDGER: ledger(receipt["preservation_sha256"], [(fixture.B, 2), (fixture.C, 3)])})
    changed = bytearray(b)
    changed[-1] ^= 1
    add("changed-wrapper", {MUSIC + "pn-song-2-1-0.pianino": bytes(changed)})
    add("changed-wrapper-refused")
    add("retry-b", base="restored-bc")
    add("queue-existing", {QUEUE: fixture.queue_bytes([(3, fixture.digest(c), 100)])})
    add("queue-all-refused")
    add("queue-cancelled")
    add("queue-stale", {QUEUE: fixture.queue_bytes([(3, fixture.digest(c), 95)])})
    add("queue-stale-refused")
    add("queue-applied", {QUEUE: fixture.queue_bytes([(2, fixture.digest(b), 100),
                                                    (1, fixture.SOURCE_NAMES["active"][1], 100)])})
    add("reopened")
    add("finished")
    require(tuple(stages) == fixture.STAGES, "self-test stage model differs")
    return files


def self_test():
    # These are serialized validator inputs, not native screenshots or proof
    # that a Windows process performed the operations. Native CI is separate.
    protected, initial, receipt = _test_migration()
    raw_files = _test_files(protected, initial, receipt)
    verify_files(_test_zip(raw_files), receipt)
    new_protected, new_initial, new_receipt = _test_migration(durable=True)
    new_files = _test_files(new_protected, new_initial, new_receipt)
    verify_files(_test_zip(new_files), new_receipt)
    for field, value in (("Music/music.pnlib.lease", b"not inert"),
                         ("Music/foreign.lease", b"")):
        changed = copy.deepcopy(new_protected)
        changed["Native"][field] = value
        try:
            verify_migration(changed, new_initial, new_receipt)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted altered native lease")
    # Rehashing the outer archive must not bypass the sealed index identity.
    removed = copy.deepcopy(new_protected)
    removed["Native"].pop("Music/music.pnlib.lease")
    removed_initial = dict(new_initial)
    removed_initial.pop(MUSIC + "music.pnlib.lease")
    try:
        verify_migration(removed, removed_initial, new_receipt)
    except ValueError:
        pass
    else:
        raise AssertionError("accepted removed sealed lease")
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        data = dict(fixed_evidence(), commit="a" * 40, owner_exe_sha256="b" * 64, bank_sha256="e" * 64,
                    midi_sha256=MIDI_SHA256, companion_sha256="c" * 64,
                    snapshots=copy.deepcopy(EXPECTED), queue_snapshots=copy.deepcopy(QUEUE_EXPECTED),
                    captures=[], files=[], clean_exits=[dict(stage=name, exit_code=0) for name in ("edit", "reopen")])
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True, physical_input=False,
                     physical_sound=False, commit=data["commit"], exe_sha256=data["owner_exe_sha256"],
                     bank_sha256=data["bank_sha256"], midi_sha256=MIDI_SHA256, legacy_recovery=data)
        for name, body in ((fixture.FIXTURE_NAME, json.dumps(receipt).encode("utf-8")),
                           (fixture.FILES_NAME, _test_zip(raw_files))):
            (root / name).write_bytes(body)
            data["files"].append(dict(file=name, sha256=fixture.digest(body)))
        for name, (width, height) in FRAMES.items():
            body = _fixture_png(width, height)
            (root / name).write_bytes(body)
            data["captures"].append(dict(file=name, width=width, height=height, dpi=96, state="Ready",
                                         capture=CAPTURE, sha256=fixture.digest(body),
                                         colors=9, nonblack=101, bright=11, sampled=200))
        summary = verify_native_receipt(proof, root)
        require(summary["native_snapshots"] == 31 and summary["fixture_stages"] == 21
                and summary["user_archive_verified"] is False, "self-test summary overclaims")

        def rejects(value):
            try:
                verify_native_receipt(value, root)
            except (ValueError, KeyError, OSError, zipfile.BadZipFile):
                return
            raise AssertionError("accepted altered legacy recovery proof")

        mutations = (
            lambda p: p.update(commit=""), lambda p: p.update(exe_sha256="f" * 64),
            lambda p: p.update(bank_sha256="f" * 64), lambda p: p.update(midi_sha256="f" * 64),
            lambda p: p.update(physical_input=True), lambda p: p.update(closed_cleanly=False),
            lambda p: p["legacy_recovery"].update(companion_sha256="f" * 64),
            lambda p: p["legacy_recovery"].update(source_and_archive_preserved=1),
            lambda p: p["legacy_recovery"].update(autoplay=True),
            lambda p: p["legacy_recovery"]["snapshots"].pop(),
            lambda p: p["legacy_recovery"]["snapshots"][0].update(open=True),
            lambda p: p["legacy_recovery"]["snapshots"][13].update(legacy_id=fixture.C),
            lambda p: p["legacy_recovery"]["snapshots"][15].update(result=1),
            lambda p: p["legacy_recovery"]["snapshots"][23].update(error=0),
            lambda p: p["legacy_recovery"]["queue_snapshots"].pop(),
            lambda p: p["legacy_recovery"]["queue_snapshots"][0].update(first=1),
            lambda p: p["legacy_recovery"]["queue_snapshots"][0].update(current=2),
            lambda p: p["legacy_recovery"]["queue_snapshots"][1].update(studio_audio=1),
            lambda p: p["legacy_recovery"]["clean_exits"].pop(),
            lambda p: p["legacy_recovery"]["captures"].pop(),
            lambda p: p["legacy_recovery"]["captures"][0].update(capture="simulated"),
            lambda p: p["legacy_recovery"]["files"][1].update(file="../elsewhere.zip"),
        )
        for mutate in mutations:
            wrong = copy.deepcopy(proof)
            mutate(wrong)
            rejects(wrong)
        # Recompute ZIP and inventory hashes after each semantic corruption.
        # A valid outer digest must not hide a changed result or missing file.
        def changed_file(members, stage, path, body):
            prefix = "states/" + stage + "/"
            members[prefix + "working/" + path] = body
            observed = json_bytes(members[prefix + "inventory.json"])
            for row in observed["working"]:
                if row["path"] == path:
                    row.update(length=len(body), sha256=fixture.digest(body))
            members[prefix + "inventory.json"] = json.dumps(observed).encode("utf-8")

        raw_mutations = (
            lambda m: m.pop("states/reopened/inventory.json"),
            lambda m: m.update({"states/finished/working/unclaimed.writing": b"junk"}),
            lambda m: changed_file(m, "stale-index-refused", INDEX, _test_library(1, favorite=False)),
            lambda m: changed_file(m, "changed-wrapper-refused", MUSIC + "pn-song-2-1-0.pianino", fixture.wrapper(fixture.B)),
            lambda m: changed_file(m, "retry-b", LEDGER, ledger(receipt["preservation_sha256"], [(fixture.C, 3)])),
            lambda m: changed_file(m, "queue-all-refused", QUEUE, fixture.queue_bytes([])),
            lambda m: changed_file(m, "queue-applied", QUEUE, fixture.queue_bytes([(1, fixture.SOURCE_NAMES["active"][1], 100)])),
            lambda m: changed_file(m, "finished", LOCK, b"not-empty"),
        )
        original = (root / fixture.FILES_NAME).read_bytes()
        for mutate in raw_mutations:
            changed = dict(raw_files)
            mutate(changed)
            body = _test_zip(changed)
            (root / fixture.FILES_NAME).write_bytes(body)
            wrong = copy.deepcopy(proof)
            wrong["legacy_recovery"]["files"][1]["sha256"] = fixture.digest(body)
            rejects(wrong)
        (root / fixture.FILES_NAME).write_bytes(original)
        name = next(iter(FRAMES))
        body = (root / name).read_bytes()[:-5]
        (root / name).write_bytes(body)
        wrong = copy.deepcopy(proof)
        wrong["legacy_recovery"]["captures"][0]["sha256"] = fixture.digest(body)
        rejects(wrong)
    print(f"LEGACY_RECOVERY_RECEIPT_SELF_TEST_PASS {len(EXPECTED)} native snapshots; "
          f"{len(QUEUE_EXPECTED)} queue snapshots; {len(fixture.STAGES)} stages; "
          f"{len(mutations) + len(raw_mutations) + 1} mutations rejected")


if __name__ == "__main__":
    self_test()
