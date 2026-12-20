"""Independent bytes-only reader for the small selected-archive profile proof.

This module does not execute the companion or infer acceptance from its stdout.
It checks the canonical proposal/session, immutable Reference fingerprints and
the actual PNRCOV01 header and project payload of every retained manual version.
Initial-copy equality and later mutable-profile checks are deliberately separate.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import stat
import struct

from profile_plan import require

SCHEMA = "pianino.draft-profile.bytes.v1"
PROFILE = "PianinoStudio/NeonPreview"
PLAN_HEADER = "PIANINO-DRAFT-PROFILE-PLAN-1"
SESSION_HEADER = "PIANINO-DRAFT-PROFILE-1"
REPORT_LIMIT = 16 * 1024
TREE_LIMIT = 64 * 1024 * 1024
FILE_LIMIT = 16 * 1024 * 1024
MEMBERS = {
    "primary.pianino": "основной текст и партия",
    "primary-score.pianino": "основная партия",
    "primary-midi.pianino": "основной MIDI",
    "backup.pianino": "резервный текст и партия",
    "backup-score.pianino": "резервная партия",
    "backup-midi.pianino": "резервный MIDI",
}


def digest(raw):
    return sha256(raw).hexdigest()


def checksum(value):
    require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value)
            and value != "0" * 64, "draft-profile invalid checksum")
    return value


def number(value, limit):
    require(isinstance(value, str) and re.fullmatch(r"0|[1-9][0-9]*", value)
            and len(value) <= 20 and int(value) <= limit, "draft-profile invalid number")
    return int(value)


def parse_plan(raw):
    require(type(raw) is bytes and 0 < len(raw) <= REPORT_LIMIT, "draft-profile plan size")
    lines = raw.decode("utf-8").split("\n")
    require(len(lines) >= 8 and lines[0] == PLAN_HEADER
            and lines[1].startswith("base.plan=") and lines[2].startswith("base.revision=")
            and lines[-4:] == ["startup=empty-studio", "activation=explicit",
                               "scope=new-profile", ""], "draft-profile plan layout")
    base_plan, revision = checksum(lines[1][10:]), checksum(lines[2][14:])
    selections, seen, origins = [], set(), {}
    for index, line in enumerate(lines[3:-4], 1):
        fields = line.split(";")
        require(len(fields) == 6 and fields[0] == f"selection={index:02}",
                "draft-profile selection order")
        _, archive, origin, member, size, project = fields
        checksum(archive)
        checksum(project)
        require(origin == "previous" or re.fullmatch(r"history:(?:primary|backup):[0-9a-f]{32}", origin),
                "draft-profile selected origin")
        require(member in MEMBERS and (archive, member) not in seen,
                "draft-profile invalid/duplicate selection")
        require(archive not in origins or origins[archive] == origin,
                "draft-profile inconsistent archive origin")
        size = number(size, 128 * 1024 * 1024)
        require(0 < size <= FILE_LIMIT, "draft-profile selected member size")
        origins[archive] = origin
        seen.add((archive, member))
        selections.append(dict(archive=archive, origin=origin, member=member, bytes=size, project=project))
    require(1 <= len(selections) <= 32 and 1 <= len(origins) <= 8
            and sum(row["bytes"] for row in selections) <= 128 * 1024 * 1024,
            "draft-profile selection limits")
    return dict(base_plan=base_plan, revision=revision, selections=selections,
                archives=len(origins), bytes=len(raw), sha256=digest(raw))


def parse_session(raw):
    require(type(raw) is bytes and 0 < len(raw) <= REPORT_LIMIT, "draft-profile session size")
    parts = raw.split(b"\n", 9)
    require(len(parts) == 10, "draft-profile session header")
    lines = [part.decode("ascii") for part in parts[:9]]
    require(lines[0] == SESSION_HEADER
            and all(lines[index].startswith(prefix) for index, prefix in
                    ((1, "plan.bytes="), (2, "plan.sha256="),
                     (3, "native.sha256="), (4, "applied.sha256=")))
            and lines[5:] == ["profile=" + PROFILE, "startup=empty-studio",
                              "activation=explicit", "scope=mutable-profile"],
            "draft-profile session fields")
    body = parts[9]
    require(number(lines[1][11:], REPORT_LIMIT) == len(body)
            and checksum(lines[2][12:]) == digest(body), "draft-profile embedded plan identity")
    return dict(plan=parse_plan(body), native=checksum(lines[3][14:]),
                applied=checksum(lines[4][15:]), bytes=len(raw), sha256=digest(raw))


def _linked(path):
    info = path.lstat()
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_file_attributes", 0) & 0x400)


def read_tree(root):
    """Bounded, exact file tree without following links or Windows junctions."""
    root = Path(root).absolute()
    require(root.is_dir() and not _linked(root), "draft-profile root is missing or linked")
    for parent in root.parents:
        require(not _linked(parent), "draft-profile ancestor is linked")
    result, total, directories = {}, 0, 0
    pending = [root]
    while pending:
        folder = pending.pop()
        for path in sorted(folder.iterdir()):
            require(not _linked(path), "draft-profile linked file or directory")
            info = path.stat()
            if stat.S_ISDIR(info.st_mode):
                directories += 1
                require(directories <= 256, "draft-profile directory bound")
                pending.append(path)
                continue
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                    and info.st_size <= FILE_LIMIT and len(result) < 1024,
                    "draft-profile file kind or bound")
            data = path.read_bytes()
            require(len(data) == info.st_size, "draft-profile file changed while reading")
            total += len(data)
            require(total <= TREE_LIMIT, "draft-profile tree size")
            result[path.relative_to(root).as_posix()] = data
    return result


def inventory(root):
    return {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(read_tree(root).items())}


def tree_fingerprint(values):
    raw = bytearray(b"pianino-revision-files-v1\0")
    for name, data in sorted(values.items()):
        encoded = name.encode("utf-8")
        raw.extend(struct.pack("<Q", len(encoded)))
        raw.extend(encoded)
        raw.extend(struct.pack("<Q", len(data)))
        raw.extend(sha256(data).digest())
    return digest(raw)


def native_reference(values, revision):
    require("native.manifest" in values, "draft-profile Reference has no native receipt")
    marker = values["native.manifest"]
    require(0 < len(marker) <= 4096 and marker.endswith(b"\n"), "draft-profile native receipt size")
    lines = marker.decode("utf-8").splitlines()
    require(lines[0] == "PIANINO-NATIVE-LIBRARY-5", "draft-profile fixture native schema")
    fields = {}
    for line in lines[1:]:
        key, value = line.split("=", 1)
        require(key not in fields, "draft-profile duplicate native field")
        fields[key] = value
    require(list(fields)[:10] == ["source", "tracks", "collections", "deferred", "folder",
                                  "root.sha256", "index.sha256", "assets.sha256",
                                  "map.sha256", "settings.sha256"]
            and list(fields)[10:] in (["preservation.sha256"], ["ui.sha256", "preservation.sha256"])
            and checksum(fields["source"]) == revision, "draft-profile native origin/field coverage")
    require(number(fields["tracks"], 32) == 1 and number(fields["collections"], 32) == 0,
            "draft-profile tiny native library counts")
    number(fields["deferred"], 32)
    folder = fields["folder"]
    require(re.fullmatch(r"pn-import-[0-9a-f]{1,32}-[0-9a-f]{1,32}-[0-9a-f]{1,32}", folder),
            "draft-profile immutable native folder")
    root_files = {name: raw for name, raw in values.items() if "/" not in name and name != "native.manifest"}
    music_files = {name[6:]: raw for name, raw in values.items()
                   if name.startswith("Music/") and "/" not in name[6:]}
    prefix = "Music/" + folder + "/"
    assets = {name[len(prefix):]: raw for name, raw in values.items() if name.startswith(prefix)}
    require(set(values) == {"native.manifest", *root_files, *("Music/" + name for name in music_files),
                            *(prefix + name for name in assets)}
            and assets and all("/" not in name for name in assets), "draft-profile Reference membership")
    for group, key in ((root_files, "root.sha256"), (music_files, "index.sha256"), (assets, "assets.sha256")):
        require(tree_fingerprint(group) == checksum(fields[key]), "draft-profile immutable fingerprint: " + key)
    for name, key in (("migration-map.v1", "map.sha256"), ("settings-review.v1", "settings.sha256")):
        require(name in root_files and digest(root_files[name]) == checksum(fields[key]),
                "draft-profile native subsidiary receipt: " + name)
    # Those optional size-bearing lines are themselves bound by the session.
    for key, name in (("preservation.sha256", "legacy-preservation.v1.zip"),):
        match = re.fullmatch(r"([0-9a-f]{64}); bytes=([1-9][0-9]*); trash=([0-9]+); pending_queue=([0-9]+); unavailable_queue=([0-9]+)", fields[key])
        require(match is not None and name in root_files and len(root_files[name]) == int(match[2])
                and digest(root_files[name]) == match[1], "draft-profile preservation bytes")
    return dict(sha256=digest(marker), files=len(values), fingerprint=tree_fingerprint(values),
                tracks=int(fields["tracks"]), source=revision)


def version(raw, name=None, *, require_manual=False):
    require(type(raw) is bytes and 96 <= len(raw) <= FILE_LIMIT + 4191 and raw[:8] == b"PNRCOV01",
            "draft-profile version header")
    serial, timestamp, size = struct.unpack_from("<QQI", raw, 8)
    kind, hashed = raw[28], raw[29:61].hex()
    title_size = struct.unpack_from("<H", raw, 61)[0]
    end = 63 + title_size
    require(1 <= title_size <= 4096 and 1 <= size <= FILE_LIMIT and len(raw) == end + 32 + size
            and kind in (1, 2, 3, 4, 5) and (not require_manual or kind == 4)
            and sha256(raw[:end]).digest() == raw[end:end + 32], "draft-profile version header checksum/kind")
    title = raw[63:end].decode("utf-8")
    require(title and all(not (ord(char) < 32 or 127 <= ord(char) < 160) for char in title),
            "draft-profile version title")
    payload = raw[end + 32:]
    require(digest(payload) == hashed, "draft-profile version payload checksum")
    if name is not None:
        require(name == f"pn-{serial:016x}.pnversion", "draft-profile version filename identity")
    return dict(file=name, serial=serial, timestamp=timestamp, kind=kind, title=title,
                bytes=size, sha256=hashed, file_sha256=digest(raw), payload=payload)


def selection_title(selection, ordinal):
    origin = selection["origin"]
    if origin == "previous":
        label = "Прежний черновик"
    else:
        _, index, identity = origin.split(":")
        label = f"Версия {identity} · " + ("основной индекс" if index == "primary" else "резервный индекс")
    return f"Архив {ordinal:02} · {label} · {MEMBERS[selection['member']]}"


def inspect_package(package, expected_inputs=None, *, initial=True):
    values = read_tree(package)
    require({name.split("/", 1)[0] for name in values} ==
            {"Reference", "Working", "session.lock", "draft-profile.manifest"},
            "draft-profile root membership")
    require(values["session.lock"] == b"", "draft-profile lock bytes")
    marker = values["draft-profile.manifest"]
    session = parse_session(marker)
    plan = session["plan"]
    reference = {name[10:]: raw for name, raw in values.items() if name.startswith("Reference/")}
    native = native_reference(reference, plan["revision"])
    require(native["sha256"] == session["native"]
            and values.get("Working/initial-native.manifest") == reference["native.manifest"],
            "draft-profile initial native receipt binding")
    applied = ("PIANINO-APPLIED-DRAFT-PROFILE-1\nnative.sha256=" + session["native"]
               + "\nplan.sha256=" + plan["sha256"] + "\n"
               + "".join("manual={archive};{member};{project}\n".format(**row) for row in plan["selections"])
               + "startup=empty-studio\nactivation=none\nscope=initial-copy-only\n").encode("utf-8")
    require(values.get("Working/applied-recovery.manifest") == applied and digest(applied) == session["applied"],
            "draft-profile applied receipt binding")
    if expected_inputs is not None:
        require(plan["base_plan"] == expected_inputs["plan_sha256"]
                and plan["revision"] == expected_inputs["base_revision"], "draft-profile unexpected base")
        wanted = [dict(archive=item["sha256"], origin=item["origin"], member=member,
                       bytes=len(item["payloads"][member]), project=digest(item["payloads"][member]))
                  for item in expected_inputs["archives"] for member in item["members"]]
        require(plan["selections"] == wanted, "draft-profile chosen identity/order changed")
    profile_prefix = "Working/" + PROFILE + "/"
    profile = {name[len(profile_prefix):]: raw for name, raw in values.items() if name.startswith(profile_prefix)}
    require(profile and all(name in ("Working/initial-native.manifest", "Working/applied-recovery.manifest")
                            or name.startswith(profile_prefix) for name in values if name.startswith("Working/")),
            "draft-profile unexpected Working members")
    versions = []
    for name, raw in sorted(profile.items()):
        if name.startswith("Versions/"):
            short = name[9:]
            require("/" not in short and short.endswith(".pnversion"), "draft-profile unexpected Versions member")
            versions.append(version(raw, short))
    if initial:
        require({name: raw for name, raw in profile.items() if not name.startswith("Versions/")} ==
                {name: raw for name, raw in reference.items() if name != "native.manifest"},
                "draft-profile initial Working differs from immutable Reference")
        require(len(versions) == len(plan["selections"]), "draft-profile initial manual count")
    selected, archive_order = [], []
    for selection in plan["selections"]:
        if selection["archive"] not in archive_order:
            archive_order.append(selection["archive"])
        title = selection_title(selection, archive_order.index(selection["archive"]) + 1)
        matches = [row for row in versions if row["title"] == title and row["kind"] == 4
                   and row["bytes"] == selection["bytes"] and row["sha256"] == selection["project"]]
        require(len(matches) <= 1 and (not initial or len(matches) == 1),
                "draft-profile manual identity duplicated or missing")
        if matches:
            if expected_inputs is not None:
                source = next(item for item in expected_inputs["archives"] if item["sha256"] == selection["archive"])
                require(matches[0]["payload"] == source["payloads"][selection["member"]],
                        "draft-profile manual payload differs from selected project bytes")
            selected.append(matches[0]["file"])
    require(len(set(selected)) == len(selected), "draft-profile distinct origins collapsed")
    # Check the two mutable native stores without equating them to initial bytes.
    from legacy_recovery_fixture import library
    require("shortcuts.v1" in profile and "Music/music.pnlib" in profile, "draft-profile missing live stores")
    shortcuts = profile["shortcuts.v1"]
    shortcut_counts = {f"PNSHORT{index}".encode(): count for index, count in
                       enumerate((53, 64, 65, 66, 69, 71, 72, 73), 1)}
    require(shortcuts[:8] in shortcut_counts and len(shortcuts) == 40 + 2 * shortcut_counts[shortcuts[:8]]
            and sha256(shortcuts[:-32]).digest() == shortcuts[-32:], "draft-profile live shortcuts checksum")
    library_rows = library(profile["Music/music.pnlib"])
    for row in library_rows:
        path = "Music/" + row["path"]
        require(path in profile and digest(profile[path]) == row["sha256"], "draft-profile live library content")
    immutable = {name: raw for name, raw in values.items() if name.startswith("Reference/")
                 or name in ("draft-profile.manifest", "session.lock", "Working/initial-native.manifest",
                             "Working/applied-recovery.manifest")}
    return dict(schema=SCHEMA, passed=True, initial=initial, session_sha256=session["sha256"],
                plan=plan, native=native, applied_sha256=session["applied"],
                immutable_sha256=tree_fingerprint(immutable), selected_manual_files=selected,
                versions=[{key: value for key, value in row.items() if key != "payload"} for row in versions],
                library=library_rows, files=len(values), bytes=sum(map(len, values.values())),
                production_acceptance=False, physical_audio=False, physical_game=False)


def main():
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("--live", action="store_true")
    args = parser.parse_args()
    print(json.dumps(inspect_package(args.package, initial=not args.live), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
