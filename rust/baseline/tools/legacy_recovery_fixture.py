#!/usr/bin/env python3
"""Tiny owned legacy profile; real migration CLI, bounded files, no user archive."""
import argparse
from hashlib import sha256
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import struct
import subprocess
import zipfile

A, B, C, D = (f"{number:032x}" for number in range(1, 5))
ARCHIVE = "legacy-preservation.v1.zip"
PROFILE = "PianinoStudio/NeonPreview"
SOURCE_NAMES = {
    "active": ("t08-tail.autoplay", "a34d4c949295740f8d11ca069ad85c9537260e267759bbfdbcdaa50b04e7cf15"),
    "trash": ("t05-streams.autoplay", "600eb83dac4bf18f5f2ec302e73fb5374eb861d46f34f742412a27606d83cd3e"),
}
TITLES = {A: "Активная A", B: "Корзина B · одинаковые ноты", C: "Корзина C · одинаковые ноты"}
STAGES = (
    "initial", "opened", "stale-index", "stale-index-refused",
    "corrupt-archive", "corrupt-archive-refused", "archive-recovered",
    "restore-cancelled", "restored-b", "restored-bc",
    "changed-wrapper", "changed-wrapper-refused", "retry-b",
    "queue-existing", "queue-all-refused", "queue-cancelled",
    "queue-stale", "queue-stale-refused", "queue-applied", "reopened", "finished",
)
FIXTURE_NAME = "legacy-recovery-fixture.json"
FILES_NAME = "legacy-recovery-files.zip"
MAX_FILE = 512 * 1024
MAX_TREE = 2 * 1024 * 1024


def digest(data):
    return sha256(data).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sources():
    directory = Path(__file__).resolve().parents[2] / "fixtures"
    values = {kind: (directory / name).read_bytes() for kind, (name, _) in SOURCE_NAMES.items()}
    for kind, data in values.items():
        require(digest(data) == SOURCE_NAMES[kind][1], "legacy tiny source identity differs: " + kind)
    return values


def source_files():
    raw = sources()

    def entry(identity):
        title = json.dumps(TITLES[identity], ensure_ascii=False)
        # ContentHash is provenance, deliberately different from the observed
        # .autoplay file hash. The independent files.sha256 binds actual bytes.
        content = "7" * 64 if identity == A else "8" * 64
        favorite = "true" if identity == B else "false"
        checked = "true" if identity == B else "false"
        tags = '["архив"]' if identity == B else '["дубль"]' if identity == C else "[]"
        return (
            f'{{"Id":"{identity}","FileName":"{identity}.autoplay","Title":{title},'
            f'"ContentHash":"{content}","IsFavourite":{favorite},'
            f'"CheckedInStudio":{checked},"Tags":{tags},'
            '"Source":"Z:/synthetic/original.mid","Future":{"raw":1.2300e+02}}'
        )

    def removed(identity, position):
        return (
            f'{{"Entry":{entry(identity)},"BeforeId":"{A}","AfterId":"",'
            f'"Position":{position},"BatchId":"{D}",'
            '"RemovedAtUtc":"\\/Date(1794896701069)\\/","UnknownRemoval":"exact"}'
        )

    index = (
        '\ufeff{\r\n"Version":1,"LegacyImported":true,"Repeat":"None","Shuffle":false,'
        f'"Entries":[{entry(A)}],"Trash":[{removed(B, 3)}],'
        f'"ExtendedTrash3130":[{removed(C, 4)}],'
        '"UnknownIndex": [1.2300e+02,null]}\r\n'
    ).encode("utf-8")
    workspace = (
        f'{{"Version":1,"Collections":[],"Queue":["{B}","{D}"],"QueueAtEnd":["{A}"],'
        '"SkipUnavailable":false,"Session":{"Revision":3,'
        f'"SelectedId":"{A}","OpenedId":"{A}",'
        '"Search":"","Sort":1,"TopIndex":0,"PositionMs":1000.25},'
        '"UnknownWorkspace":{"exact":"\\u0410"}}'
    ).encode("utf-8")
    return {
        "UserData/settings.json": (
            b'{"Format":1,"Application":"Tower_Unite_Instrument_Autoplayer.Properties.Settings",'
            b'"Release":"3.18.7","Values":{}}'
        ),
        "UserData/playlist/library.json": index,
        "UserData/playlist/workspace.json": workspace,
        f"UserData/playlist/{A}.autoplay": raw["active"],
        f"UserData/playlist/{B}.autoplay": raw["trash"],
        f"UserData/playlist/{C}.autoplay": raw["trash"],
    }


def expected_preservation_files():
    source, raw = source_files(), sources()
    report = (
        "PIANINO-LEGACY-PRESERVATION-1\nactive=1\ntrash=2\nqueue=2\nqueue_at_end=1\n"
        "skip_unavailable=false\naction=preserved-inactive\nautoplay=disabled\n"
        f"queue[0]={B};state=trash-unavailable\n"
        f"queue[1]={D};state=missing-unavailable\n"
        f"queue_at_end[0]={A};state=active-deferred\n"
        "\nИсходные library.json и workspace.json сохранены дословно. Файлы удалённых записей "
        "находятся в trash/ с исходными ID и именами. Разные ID с одинаковыми байтами сохранены "
        "раздельно. Архив можно открыть обычным ZIP-архиватором; он не является импортом активной "
        "библиотеки. Корзина и ожидающая очередь не включены в music.pnlib/queue.pnq. "
        "Восстановление записей и продолжение очереди требуют отдельного явного действия. "
        "Метаданные могут содержать личные пути: архив предназначен только для владельца профиля.\n"
    ).encode("utf-8")
    observed = (
        "PIANINO-LEGACY-FILES-1\n"
        f"active={A};sha256={digest(raw['active'])}\n"
        f"trash={B};sha256={digest(raw['trash'])}\n"
        f"trash={C};sha256={digest(raw['trash'])}\n"
    ).encode("ascii")
    return {
        "library.json": source["UserData/playlist/library.json"],
        "workspace.json": source["UserData/playlist/workspace.json"],
        "report.txt": report,
        "files.sha256": observed,
        f"trash/{B}.autoplay": raw["trash"],
        f"trash/{C}.autoplay": raw["trash"],
    }


def safe_zip(data, maximum=8 * 1024 * 1024, max_members=2048):
    require(type(data) is bytes and len(data) <= maximum, "legacy evidence ZIP exceeds its bound")
    result = {}
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        require(0 < len(archive.infolist()) <= max_members, "legacy ZIP member count differs")
        require(not archive.comment, "legacy ZIP comment is unexpected")
        total = 0
        for info in archive.infolist():
            name = info.filename
            path = PurePosixPath(name)
            require(
                name and not info.is_dir() and not path.is_absolute()
                and ".." not in path.parts and "\\" not in name and ":" not in name
                and str(path) == name and name not in result
                and info.compress_type == zipfile.ZIP_STORED
                and info.flag_bits & 1 == 0 and (info.external_attr >> 16) & 0o170000 != 0o120000
                and not info.extra and not info.comment and info.file_size <= MAX_FILE,
                "unsafe or unexpected legacy ZIP member",
            )
            total += info.file_size
            require(total <= maximum, "legacy ZIP expanded size exceeds its bound")
            result[name] = archive.read(info)
    return result


def preservation(data):
    files = safe_zip(data, maximum=MAX_FILE, max_members=6)
    require(files == expected_preservation_files(), "legacy archive differs from exact synthetic source")
    return files


def wrapper(identity):
    require(identity in (B, C), "unknown trash identity")
    source = sources()["trash"]
    name = (identity + ".autoplay").encode("ascii")
    body = (
        b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), 0)
        + sha256(source).digest() + name + source
    )
    return body + sha256(body).digest()


class Reader:
    def __init__(self, data):
        self.data, self.offset = data, 0

    def take(self, size):
        require(0 <= size <= len(self.data) - self.offset, "truncated legacy fixture index")
        value = self.data[self.offset:self.offset + size]
        self.offset += size
        return value

    def number(self, code):
        return struct.unpack("<" + code, self.take(struct.calcsize("<" + code)))[0]

    def text(self):
        size = self.number("I")
        require(1 <= size <= 2048, "legacy fixture string exceeds its bound")
        return self.take(size).decode("utf-8")


def library(data):
    require(
        96 <= len(data) <= 32768 and sha256(data[:-32]).digest() == data[-32:],
        "legacy fixture library checksum differs",
    )
    reader = Reader(data[:-32])
    require(reader.take(8) == b"PNMUSIC5", "legacy fixture library is not portable")
    schema = reader.take(8)
    require(schema in (b"PNMUSIC1", b"PNMUSIC2"), "unexpected legacy fixture library layout")
    next_id, count, removed = reader.number("Q"), reader.number("I"), reader.number("I")
    require(1 <= count <= 3 and removed == 0 and next_id == count + 1, "legacy native IDs/count differ")
    rows = []
    for identity in range(1, count + 1):
        require(reader.number("Q") == identity, "legacy native identity was replaced")
        favorite_offset = reader.offset
        favorite = reader.number("B")
        require(favorite in (0, 1), "legacy favorite is not boolean")
        hashed = reader.take(32).hex()
        title, path = reader.text(), reader.text()
        rel = PurePosixPath(path)
        require(
            not rel.is_absolute() and ".." not in rel.parts and "\\" not in path and ":" not in path
            and str(rel) == path and (path.startswith("pn-import-") or path.startswith("pn-song-")),
            "legacy library contains a nonmanaged path",
        )
        rows.append(dict(id=identity, favorite=bool(favorite), sha256=hashed, title=title, path=path,
                         checked=False, tags=[], favorite_offset=favorite_offset))
    if schema == b"PNMUSIC2":
        size = reader.number("I")
        require(1 <= size <= count, "legacy library annotation count differs")
        previous = 0
        for _ in range(size):
            identity, checked, count_tags = reader.number("Q"), reader.number("B"), reader.number("B")
            require(previous < identity <= count and checked in (0, 1) and count_tags <= 4,
                    "legacy library annotation identity differs")
            previous = identity
            tags = []
            for _ in range(count_tags):
                length = reader.number("B")
                require(1 <= length <= 64, "legacy tag exceeds its bound")
                tags.append(reader.take(length).decode("utf-8"))
            rows[identity - 1].update(checked=bool(checked), tags=tags)
    require(reader.offset == len(reader.data), "unexpected legacy library trailing data")
    require(len({row["sha256"] for row in rows}) == count, "restored native rows were merged")
    return rows


def queue_bytes(items):
    body = b"PNQUEUE1" + struct.pack("<IQQBB", len(items), 0, 0, 0, 0)
    for identity, hashed, speed in items:
        body += struct.pack("<Q", identity) + bytes.fromhex(hashed) + bytes([speed])
    return body + sha256(body).digest()


def queue(data):
    require(62 <= len(data) <= 256 and data[:8] == b"PNQUEUE1"
            and sha256(data[:-32]).digest() == data[-32:], "legacy native queue checksum differs")
    count, current, position, repeat, shuffle = struct.unpack_from("<IQQBB", data, 8)
    require(count <= 3 and len(data) == 62 + count * 41 and current == position == repeat == shuffle == 0,
            "legacy queue acquired a cursor, playback position or unexpected preferences")
    items = []
    for offset in range(30, 30 + count * 41, 41):
        identity = struct.unpack_from("<Q", data, offset)[0]
        hashed = data[offset + 8:offset + 40].hex()
        speed = data[offset + 40]
        require(1 <= identity <= 3 and speed in (95, 100), "legacy queue fixture identity/speed differs")
        items.append((identity, hashed, speed))
    require(len({row[0] for row in items}) == count, "legacy queue duplicated an ID")
    return items


def tree(directory):
    result, total = [], 0
    for path in sorted(directory.rglob("*"), key=lambda value: value.relative_to(directory).as_posix()):
        require(not path.is_symlink(), "legacy fixture contains an unexpected symlink")
        if not path.is_file():
            continue
        data = path.read_bytes()
        total += len(data)
        require(len(data) <= MAX_FILE and total <= MAX_TREE and len(result) < 128,
                "legacy fixture tree exceeds its tiny bound")
        result.append(dict(path=path.relative_to(directory).as_posix(), length=len(data),
                           sha256=digest(data), modified_ns=path.stat().st_mtime_ns))
    return result


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def copy_tree(source, destination):
    inventory = tree(source)
    require(not destination.exists(), "legacy fixture would replace an evidence tree")
    for row in inventory:
        target = destination / row["path"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((source / row["path"]).read_bytes())
    return inventory


def command(exe, args, expected=0):
    env = dict(os.environ)
    # The fixture chooses all roots explicitly, without inheriting application
    # profile overrides or a CI publication-interruption hook.
    env = {key: value for key, value in env.items() if not key.startswith("PIANINO_")}
    run = subprocess.run([str(exe), *map(str, args)], capture_output=True, encoding="utf-8",
                         errors="strict", env=env, timeout=30)
    require(run.returncode == expected,
            f"legacy fixture companion exit {run.returncode}, expected {expected}: {run.stderr[-500:]}")
    return run.stdout


def one_hash(text, prefix):
    found = re.findall(r"^" + re.escape(prefix) + r"([0-9a-f]{64})$", text, re.MULTILINE)
    require(len(found) == 1, "missing or ambiguous legacy fixture companion receipt")
    return found[0]


def control(root):
    value = json.loads((root / "Control/control.json").read_text(encoding="utf-8"))
    require(value["schema"] == "pianino.legacy-recovery.control.v1", "unknown fixture control")
    return value


def check_protected(root, state):
    for name, expected in state["protected"].items():
        require(tree(root / name) == expected, "legacy source/reference tree changed: " + name)


def capture(root, stage):
    require(stage in STAGES, "unknown legacy evidence stage")
    state = control(root)
    check_protected(root, state)
    destination = root / "Evidence/states" / stage
    require(not destination.exists(), "duplicate legacy evidence stage")
    destination.mkdir(parents=True)
    inventory = copy_tree(root / "Working", destination / "working")
    write_json(destination / "inventory.json",
               dict(schema="pianino.legacy-recovery.inventory.v1", stage=stage,
                    protected=state["protected"], working=inventory))


def create(exe, root, output, commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "invalid fixture source commit")
    require(exe.is_file() and output.is_dir() and not root.exists(),
            "legacy fixture requires an existing companion/output and a new private root")
    require(not (output / FIXTURE_NAME).exists() and not (output / FILES_NAME).exists(),
            "legacy fixture output already exists")
    root.mkdir(parents=True)
    for name in ("App", "Local", "Control", "Evidence/protected"):
        (root / name).mkdir(parents=True)
    for name, data in source_files().items():
        path = root / "App" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    app, local, target = root / "App", root / "Local", root / "UnusedActive"
    candidate, native, working = (root / name for name in ("Candidate", "Native", "Working"))
    base = [app, local, "--plan", target]
    plan = one_hash(command(exe, base), "План SHA-256: ")
    require(not target.exists(), "legacy fixture planning activated a profile")
    candidate_hash = one_hash(command(exe, [*base, "--stage", candidate, plan]), "Ревизия SHA-256: ")
    require(digest((candidate / "candidate.manifest").read_bytes()) == candidate_hash,
            "legacy candidate receipt differs")
    native_hash = one_hash(command(exe, ["--materialize-library", candidate, candidate_hash, native]),
                           "Нативная ревизия SHA-256: ")
    require(digest((native / "native.manifest").read_bytes()) == native_hash,
            "legacy native receipt differs")
    command(exe, ["--check-native", native, native_hash])
    first_hash = one_hash(command(exe, ["--prepare-first-start", native, native_hash, working]),
                          "Первый запуск SHA-256: ")
    command(exe, ["--check-first-start", working, first_hash])
    require(digest((working / "first-start.manifest").read_bytes()) == first_hash,
            "legacy first-start receipt differs")
    profile = working / PROFILE
    preserved = (profile / ARCHIVE).read_bytes()
    preservation(preserved)
    require(preserved == (native / ARCHIVE).read_bytes() == (candidate / ARCHIVE).read_bytes(),
            "legacy archive changed across real migration steps")
    rows = library((profile / "Music/music.pnlib").read_bytes())
    require(len(rows) == 1 and rows[0]["id"] == 1 and rows[0]["sha256"] == SOURCE_NAMES["active"][1],
            "migration activated a trash row or changed the active source")
    require((profile / "Music" / rows[0]["path"]).read_bytes() == sources()["active"],
            "active source differs from the exact tiny fixture")
    require(queue((profile / "Music/queue.pnq").read_bytes()) == [],
            "migration activated the preserved queue")
    require(not (profile / "Music/studio.pns").exists() and not target.exists(),
            "migration restored the old session or selected a real target")
    protected = {name: copy_tree(root / name, root / "Evidence/protected" / name)
                 for name in ("App", "Candidate", "Native")}
    state = dict(schema="pianino.legacy-recovery.control.v1", protected=protected)
    write_json(root / "Control/control.json", state)
    proof = dict(
        schema="pianino.legacy-recovery.fixture.v1", commit=commit, synthetic_files=True,
        companion_sha256=digest(exe.read_bytes()), active=1, trash=2, pending_queue=3,
        initially_unavailable=2, legacy_skip_unavailable=False, active_native_id=1,
        original_bytes_equal=True, original_ids_distinct=True, native_queue_initially_empty=True,
        real_migration_commands=6, plan_sha256=plan, candidate_sha256=candidate_hash,
        native_sha256=native_hash, first_start_sha256=first_hash,
        preservation_sha256=digest(preserved), preservation_members=6,
        real_user_profile=False, profile_activated=False, passed=True,
    )
    write_json(output / FIXTURE_NAME, proof)
    capture(root, "initial")
    print("LEGACY_RECOVERY_FIXTURE_PASS 1 active, 2 distinct trash IDs, 3 inactive queue links")


def change_index(root):
    path = root / "Working" / PROFILE / "Music/music.pnlib"
    data = bytearray(path.read_bytes())
    rows = library(bytes(data))
    require(len(rows) == 1 and not rows[0]["favorite"], "stale-index fixture is not pristine")
    data[rows[0]["favorite_offset"]] = 1
    data[-32:] = sha256(data[:-32]).digest()
    library(bytes(data))
    path.write_bytes(data)


def corrupt(root, kind):
    require(kind in ("archive", "wrapper"), "unknown legacy corruption fixture")
    profile = root / "Working" / PROFILE
    if kind == "archive":
        path = profile / ARCHIVE
        preservation(path.read_bytes())
    else:
        rows = library((profile / "Music/music.pnlib").read_bytes())
        matching = [row for row in rows if row["sha256"] == digest(wrapper(B))]
        require(len(matching) == 1, "restored B identity is missing or ambiguous")
        path = profile / "Music" / matching[0]["path"]
        require(path.read_bytes() == wrapper(B), "restored B bytes differ before corruption")
    saved = root / "Control" / (kind + ".original")
    receipt = root / "Control" / (kind + ".json")
    require(not saved.exists() and not receipt.exists(), "legacy mutation already pending")
    data, stat = path.read_bytes(), path.stat()
    saved.write_bytes(data)
    write_json(receipt, dict(path=path.relative_to(root).as_posix(), sha256=digest(data),
                             atime_ns=stat.st_atime_ns, mtime_ns=stat.st_mtime_ns))
    changed = bytearray(data)
    changed[-1] ^= 1
    path.write_bytes(changed)


def restore(root, kind):
    saved = root / "Control" / (kind + ".original")
    receipt = root / "Control" / (kind + ".json")
    row = json.loads(receipt.read_text(encoding="utf-8"))
    data = saved.read_bytes()
    require(digest(data) == row["sha256"], "legacy mutation backup changed")
    rel = PurePosixPath(row["path"])
    require(not rel.is_absolute() and ".." not in rel.parts, "legacy backup path escaped its fixture")
    path = root / row["path"]
    path.write_bytes(data)
    os.utime(path, ns=(row["atime_ns"], row["mtime_ns"]))
    saved.unlink()
    receipt.unlink()


def seed_queue(root, speed):
    require(speed in (95, 100), "unknown synthetic queue speed")
    music = root / "Working" / PROFILE / "Music"
    rows = library((music / "music.pnlib").read_bytes())
    require(len(rows) == 3 and rows[2]["sha256"] == digest(wrapper(C)),
            "queue precondition needs distinct restored C")
    data = queue_bytes([(3, digest(wrapper(C)), speed)])
    queue(data)
    (music / "queue.pnq").write_bytes(data)


def pack(root, output):
    state = control(root)
    check_protected(root, state)
    require(not any((root / "Control").glob("*.original")), "unrestored fixture mutation")
    actual = sorted(path.name for path in (root / "Evidence/states").iterdir())
    require(actual == sorted(STAGES), "missing or unexpected legacy fixture stage")
    target = output / FILES_NAME
    require(not target.exists(), "legacy evidence archive already exists")
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_STORED) as archive:
        for path in sorted((root / "Evidence").rglob("*")):
            if not path.is_file():
                continue
            info = zipfile.ZipInfo(path.relative_to(root / "Evidence").as_posix(), (2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED
            info.external_attr = 0o100600 << 16
            archive.writestr(info, path.read_bytes())
    safe_zip(target.read_bytes())
    print("LEGACY_RECOVERY_FILES_PASS " + digest(target.read_bytes()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    create_parser = commands.add_parser("create")
    for name in ("exe", "root", "output"):
        create_parser.add_argument(name, type=Path)
    create_parser.add_argument("commit")
    for operation in ("capture", "change-index", "corrupt", "restore", "seed-queue", "pack"):
        sub = commands.add_parser(operation)
        sub.add_argument("root", type=Path)
        if operation == "capture":
            sub.add_argument("stage", choices=STAGES)
        if operation in ("corrupt", "restore"):
            sub.add_argument("kind", choices=("archive", "wrapper"))
        if operation == "seed-queue":
            sub.add_argument("speed", type=int, choices=(95, 100))
        if operation == "pack":
            sub.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    if args.operation == "create":
        create(args.exe.resolve(), root, args.output.resolve(), args.commit)
    elif args.operation == "capture":
        capture(root, args.stage)
    elif args.operation == "change-index":
        change_index(root)
    elif args.operation == "corrupt":
        corrupt(root, args.kind)
    elif args.operation == "restore":
        restore(root, args.kind)
    elif args.operation == "seed-queue":
        seed_queue(root, args.speed)
    else:
        pack(root, args.output.resolve())


if __name__ == "__main__":
    main()
