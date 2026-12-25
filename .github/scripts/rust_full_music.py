"""Independent public Full v2 origin, restoration and native observation reader.

This module never writes a profile or invokes a producer. The public source
fixture fixes the input bytes; all installed indexes, maps and actual process
receipts must agree with those bytes independently of a producer's PASS flag.
"""
from collections import Counter
import io
from pathlib import Path, PurePosixPath
import re
import struct
import sys
import zipfile

import rust_candidate_receipt as common

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
from browser_receipt import png_pixels
from legacy_recovery_fixture import library, wrapper
from music_profile_fixture import A, B, C, source_files as base_source_files

require, exact, digest = common.require, common.exact, common.digest
SCOPE = "public-music-only-full-native-fixture-v2"
MUSIC = common.PROFILE + "/Music/"
ORIGIN = MUSIC + "MusicTransferOrigin/"
METRICS = (0, 43, 70, 190, 191, 315, *range(600, 623))


def source_files():
    # Fixed public input data only. Different current/backup bytes expose a
    # producer that accidentally overwrites a saved version with the current.
    values = base_source_files()
    backup = next(name for name in values if name.endswith(".json.bak"))
    old = values[backup]
    values[backup] = old.replace(b'"Revision":1', b'"Revision":0').replace(
        '"Artist":"Автор"'.encode(), '"Artist":"Архивный автор"'.encode())
    require(values[backup] != old, "distinct synthetic metadata revisions required")
    return values


def members(raw, names):
    require(type(raw) is bytes and 0 < len(raw) <= 2 << 20, "bounded public music archive")
    require(raw.startswith(b"PK\x03\x04") and len(raw) >= 22 and raw[-22:-18] == b"PK\x05\x06",
            "public music ZIP cannot hide prefix/trailing bytes or a comment")
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        entries = archive.infolist()
        end = struct.unpack("<4s4H2IH", raw[-22:])
        exact(end, (b"PK\x05\x06", 0, 0, len(entries), len(entries),
                    len(raw) - archive.start_dir - 22, archive.start_dir, 0), "closed public music ZIP directory")
        exact({entry.filename for entry in entries}, set(names), "closed public music ZIP inventory")
        exact(len(entries), len(names), "unique public music ZIP members")
        values = {}
        for entry in entries:
            require(not entry.is_dir() and not entry.flag_bits & 1 and entry.compress_type in (0, 8)
                    and 0 < entry.file_size <= 1 << 20 and (entry.external_attr >> 16) & 0o170000 != 0o120000,
                    "bounded ordinary public music ZIP member")
            common.safe_relative(entry.filename)
            with archive.open(entry) as stream:
                values[entry.filename] = stream.read(entry.file_size + 1)
            exact(len(values[entry.filename]), entry.file_size, "complete public music ZIP member")
    return values


def package(files):
    sources = source_files()
    raw_sources = {}
    for name, raw in sources.items():
        if "/playlist/" in name:
            tail = name.split("/playlist/", 1)[1]
            if tail.endswith(".json"):
                raw_sources["source/" + tail] = raw
        else:
            raw_sources["source/" + name.split("/workspace/", 1)[1]] = raw
    exact(set(files), set(raw_sources) | {"music-transfer.manifest", "music-transfer.txt",
        "library.pianino.zip", "legacy-preservation.v1.zip"}, "complete public music-only source")
    for name, raw in raw_sources.items():
        exact(files[name], raw, "retained original metadata/index/MIDI bytes: " + name)
    body = ("PIANINO-MUSIC-TRANSFER-1\nscope=music-only\ntracks=1\ntrash=2\n"
            f"optional_auto_missing=1\nfiles={len(files) - 1}\n")
    for name, raw in sorted(files.items()):
        require(type(raw) is bytes and 0 < len(raw) <= 1 << 20, "bounded public music source bytes")
        if name != "music-transfer.manifest":
            body += f"file={name};bytes={len(raw)};sha256={digest(raw)}\n"
    exact(files["music-transfer.manifest"], (body + "END-PIANINO-MUSIC-TRANSFER-1\n").encode(),
          "canonical complete retained source manifest")
    active = members(files["library.pianino.zip"], ("library.json", f"songs/{A}.autoplay"))
    score = sources[f"App/UserData/playlist/{A}.autoplay"]
    exact(active[f"songs/{A}.autoplay"], score, "original active score")
    index = common.parse_json(active["library.json"])
    require(type(index.get("Songs")) is list and len(index["Songs"]) == 1 and index.get("Collections") == [],
            "one active song, no imported queue or collection")
    entry = index["Songs"][0]["Entry"]
    exact((entry["Id"], entry["FileName"], entry["ContentHash"], entry["Title"]),
          (A, A + ".autoplay", digest(score), "Партия Ω"), "exact active source identity")
    preserved = members(files["legacy-preservation.v1.zip"], ("library.json", "workspace.json",
        "files.sha256", "report.txt", f"trash/{B}.autoplay", f"trash/{C}.autoplay"))
    for name in ("library.json", "workspace.json"):
        exact(preserved[name], files["source/" + name], "saved trash retains original index/queue")
    hashes = "PIANINO-LEGACY-FILES-1\n"
    for kind, identity in (("active", A), ("trash", B), ("trash", C)):
        raw = sources[f"App/UserData/playlist/{identity}.autoplay"]
        hashes += f"{kind}={identity};sha256={digest(raw)}\n"
        if kind == "trash":
            exact(preserved[f"trash/{identity}.autoplay"], raw, "distinct original trash identity")
    exact(preserved["files.sha256"], hashes.encode(), "observed original active/trash hashes")
    require(preserved["report.txt"].startswith(("PIANINO-LEGACY-PRESERVATION-1\nactive=1\ntrash=2\n"
        "queue=1\nqueue_at_end=0\nskip_unavailable=false\naction=preserved-inactive\nautoplay=disabled\n"
        f"queue[0]={B};state=trash-unavailable\n\n").encode()), "retained inactive queue semantics")
    require(files["music-transfer.txt"].startswith(b"PIANINO-MUSIC-TRANSFER-RECEIPT-1\nscope=music-only\n"
        b"active=1\ntrash=2\nsettings=not-included\nactivation=none\nqueue=preserved-inactive\n"
        b"native-migration=not-claimed\n"), "music origin cannot claim profile/settings migration")
    return active, entry


def public_resources(manifest, archive):
    value = common.parse_json(manifest)
    exact(value["schema"], "pianino-current-bundle-v2", "public Full v2 schema")
    exact((value["tracks"], value["trash"], value["optional_auto_missing"]), (1, 2, 1),
          "public fixture active/trash/missing optional cover scope")
    rows = value["files"]
    files = members(archive, [row["path"] for row in rows])
    exact((len(archive), digest(archive)), (value["archive_bytes"], value["archive_sha256"]),
          "public archive binding")
    exact(rows, [dict(path=name, bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(files.items())],
          "public resource inventory and raw pins")
    exact(value["package_manifest_sha256"], digest(files["music-transfer.manifest"]), "music package pin")
    package(files)
    return files


def initial_marker(summary, index):
    return ("PNINITIAL2\n" + summary["manifest_sha256"] + "\n" + summary["archive_sha256"] + "\n"
        + summary["package_manifest_sha256"] + "\n1\n2\n" + digest(index) + "\nEND PNINITIAL2\n").encode()


def profile(files, summary, retained, sentinels, restored=False):
    active, entry = package(retained)
    exact((summary["tracks"], summary["trash"], summary["optional_auto_missing"], summary["metadata_files"]),
          (1, 2, 1, 2), "actual Full v2 source scope")
    exact(summary["package_manifest_sha256"], digest(retained["music-transfer.manifest"]), "installed source identity")
    original = {name.removeprefix(ORIGIN + "MusicTransferSource/"): raw for name, raw in files.items()
                if name.startswith(ORIGIN + "MusicTransferSource/")}
    exact(original, retained, "complete embedded origin survives installation/restoration")
    initial = files[ORIGIN + "music-transfer.initial.pnlib"]
    start = library(initial)
    exact(len(start), 1, "immutable initial index cannot include trash")
    first = start[0]
    exact((first["id"], first["sha256"], first["title"], first["favorite"], first["checked"], first["tags"]),
          (1, entry["ContentHash"], entry["Title"], False, False, []), "initial active song mapping")
    exact(files[MUSIC + first["path"]], active[f"songs/{A}.autoplay"], "installed original score")
    info = str(PurePosixPath(first["path"]).with_suffix(".info"))
    sidecar = common.parse_json(files[MUSIC + info])
    exact(sidecar, common.parse_json(active["library.json"]), "installed active metadata round trip")
    mapping = ("PIANINO-MIGRATION-MAP-1\nsource=" + summary["package_manifest_sha256"]
        + "\narchive=" + digest(retained["library.pianino.zip"])
        + "\nscope=indexed-library-and-verified-shortcuts\ntracks=1\ncollections=0\ndeferred=0\n"
        + f"song={A};native=1;sha256={first['sha256']}\n").encode()
    exact(files[ORIGIN + "music-transfer.mapping"], mapping, "immutable original ID mapping")
    receipt = ("PIANINO-MUSIC-WORKING-1\nscope=music-only\nprofile=" + common.PROFILE
        + "\npackage.sha256=" + summary["package_manifest_sha256"] + "\nmapping.sha256=" + digest(mapping)
        + "\ninitial.sha256=" + digest(initial) + "\ntracks=1\ntrash=2\nEND-PIANINO-MUSIC-WORKING-1\n").encode()
    exact(files[ORIGIN + "music-transfer.receipt"], receipt, "explicit embedded music-only origin")
    exact(files[MUSIC + "initial-full.v2"], initial_marker(summary, initial), "atomic Full v2 marker")
    # The current library publisher retains this exact empty writer lease.
    exact(files.get(MUSIC + "music.pnlib.lease"), b"", "empty retained native library lease")
    expected = set(sentinels) | {MUSIC + "music.pnlib", MUSIC + "music.pnlib.lease",
        MUSIC + "initial-full.v2", MUSIC + first["path"],
        MUSIC + info, ORIGIN + "music-transfer.mapping", ORIGIN + "music-transfer.receipt",
        ORIGIN + "music-transfer.initial.pnlib"} | {ORIGIN + "MusicTransferSource/" + name for name in retained}
    rows = library(files[MUSIC + "music.pnlib"])
    exact(rows[0], first, "restoration cannot change the initial active row")
    exact(len(rows), 3 if restored else 1, "explicit restoration is the only active count change")
    if restored:
        body = ("PIANINO-LEGACY-RESTORED-1\narchive.sha256=" + digest(retained["legacy-preservation.v1.zip"])
                + "\nentries=2\n")
        source = source_files()[f"App/UserData/playlist/{B}.autoplay"]
        for row, identity in zip(rows[1:], (B, C)):
            raw = wrapper(identity)
            exact((row["sha256"], row["favorite"], row["checked"], row["tags"]),
                  (digest(raw), False, False, []), "distinct restored native project")
            exact(files[MUSIC + row["path"]], raw, "restored project keeps its original legacy ID and bytes")
            expected.add(MUSIC + row["path"])
            body += f"song={identity};native={row['id']};source.sha256={digest(source)};project.sha256={digest(raw)}\n"
        ledger = body + "sha256=" + digest(body.encode()) + "\n"
        exact(files[MUSIC + "legacy-restored.v1"], ledger.encode(), "two distinct durable restoration bindings")
        expected.add(MUSIC + "legacy-restored.v1")
        # The production writer deliberately retains this inode after unlock,
        # preventing two owners from locking different files at the same path.
        exact(files[MUSIC + "legacy-restored.v1.lock"], b"", "empty retained native restore-owner lock")
        expected.add(MUSIC + "legacy-restored.v1.lock")
    else:
        exact(files[MUSIC + "music.pnlib"], initial, "initial trash cannot activate implicitly")
    exact(set(files), expected, "exact music-only profile: no active queue/settings/native migration")
    for name, raw in sentinels.items():
        exact(files[name], raw, "unrelated profile bytes survive Full and restoration")
    return dict(origin_sha256=digest(receipt), rows=rows)


def trash_list(raw, origin, restored):
    text = f"music_origin_sha256={origin}\ntrash=2\npending_queue=1\nautoplay=false\n"
    for identity, native in ((B, 2), (C, 3)):
        status = f"Restored({native})" if restored else "Archived"
        text += f"entry={identity};status={status}\n"
    exact(raw, text.encode(), "actual companion independently sees both preserved/restored IDs")


def action_contract():
    rows = []
    def click(prefix, name, x, y):
        rows.append((prefix + "-" + name, dict(kind="click", point=[x, y])))
    def key(prefix, name, code):
        rows.append((prefix + "-" + name, dict(kind="key", key=code)))
    for prefix in ("r1", "r2"):
        click(prefix, "actions", 800, 130)
        click(prefix, "saved", 640, 130)
        if prefix == "r2":
            key(prefix, "read-last", 0x23)
        click(prefix, "queue", 300, 94)
        click(prefix, "trash", 100, 94)
        key(prefix, "first", 0x24)
        key(prefix, "mark-first", 32)
        key(prefix, "last", 0x23)
        key(prefix, "mark-last", 32)
        click(prefix, "plan-cancel" if prefix == "r1" else "plan-repeat", 800, 552)
        if prefix == "r1":
            key(prefix, "cancel", 27)
            click(prefix, "plan-restore", 800, 552)
        key(prefix, "confirm", 13)
        if prefix == "r1":
            key(prefix, "read-first", 0x24)
            key(prefix, "read-last", 0x23)
        key(prefix, "back", 27)
    return rows


# Each observation must follow this actual native input, not a reported PASS.
OBSERVATIONS = (
    ("r1-trash-initial", "r1-saved"), ("r1-queue-inactive", "r1-queue"),
    ("r1-selected-b", "r1-mark-first"), ("r1-selected-both", "r1-mark-last"),
    ("r1-confirm-cancel", "r1-plan-cancel"), ("r1-cancelled", "r1-cancel"),
    ("r1-confirm-restore", "r1-plan-restore"), ("r1-restored", "r1-confirm"),
    ("r1-restored-b", "r1-read-first"), ("r1-restored-c", "r1-read-last"),
    ("r2-reopened-b", "r2-saved"), ("r2-reopened-c", "r2-read-last"),
    ("r2-queue-inactive", "r2-queue"), ("r2-selected-b", "r2-mark-first"),
    ("r2-selected-both", "r2-mark-last"), ("r2-confirm-repeat", "r2-plan-repeat"),
    ("r2-retry-completed", "r2-confirm"),
)
FRAMES = {"r1-confirm-cancel": True, "r1-restored-c": False,
          "r2-reopened-c": False, "r2-confirm-repeat": True}


def observation(row):
    step, values = row["step"], row["values"]
    exact(set(values), set(map(str, METRICS)), "complete actual saved-music metric read")
    require(all(type(value) is int for value in values.values()), "integer native metrics")
    repeat = step.startswith("r2-")
    restored = repeat or step.startswith("r1-restored")
    queue = step.endswith("queue-inactive")
    confirm = "-confirm-" in step
    second = step.endswith(("selected-both", "confirm-cancel", "cancelled", "confirm-restore",
        "restored", "restored-c", "reopened-c", "confirm-repeat", "retry-completed"))
    marked = 1 if step.endswith("selected-b") else 2 if step.endswith(("selected-both",
        "confirm-cancel", "cancelled", "confirm-restore", "confirm-repeat")) else 0
    writes = int(step.startswith("r1-restored") or step == "r2-retry-completed")
    expected = {0: 0, 43: 0, 70: 0, 190: 1, 191: 3 if restored else 1, 315: 1,
        600: 1, 601: int(queue), 602: 4 if confirm else 2, 603: 0, 604: 1 if queue else 2,
        605: int(second), 606: marked, 607: int(queue or marked > 0), 608: 0,
        609: 2 if step.startswith("r1-restored") else 0, 610: 0, 611: 0, 612: 0,
        613: 3 if second else 2, 614: (2 if restored else 6) if queue else (2 if restored else 1),
        615: (3 if second else 2) if restored else 0, 616: int(queue), 617: 0, 618: 1,
        619: int(confirm), 620: 0, 621: writes, 622: 0}
    exact(values, {str(key): value for key, value in expected.items()}, "actual restore/cancel/queue state " + step)
    exact(row["client"], [960, 600], "actual saved-music client")


def native(folder, evidence, trials, profile_path, worker_sha, origin, package_sha):
    owners = {"r1": trials["reopen-restore"], "r2": trials["reopen-restored"]}
    commands = evidence["commands"]
    contract = action_contract()
    exact([row["label"] for row in commands], [label for label, _ in contract], "explicit restore native action order")
    by_label, windows = {}, {}
    for ordinal, (row, (label, expected)) in enumerate(zip(commands, contract), 1):
        prefix = label[:2]
        exact(row["ordinal"], ordinal, "actual music action ordinal")
        exact(row["pid"], owners[prefix]["pid"], "action belongs to the launched installed process")
        require(type(row["hwnd"]) is int and row["hwnd"] > 0, "actual native music HWND")
        windows.setdefault(prefix, row["hwnd"])
        exact(row["hwnd"], windows[prefix], "same native window throughout each reopen")
        exact(row["client"], [960, 600], "actual input client bounds")
        exact({key: row[key] for key in expected}, expected, "actual message/input contract")
        require(type(row["replies"]) is list and len(row["replies"]) == 2
                and all(type(result) is int for result in row["replies"]), "both window messages completed")
        by_label[label] = row
    observations = evidence["observations"]
    exact([row["step"] for row in observations], [step for step, _ in OBSERVATIONS], "all native music states observed")
    for row, (_step, action) in zip(observations, OBSERVATIONS):
        command = by_label[action]
        exact((row["pid"], row["hwnd"], row["after_command"]),
              (command["pid"], command["hwnd"], command["ordinal"]), "observation follows its owned actual input")
        observation(row)
    exact([row["stage"] for row in evidence["listings"]], ["initial", "restored", "retried"],
          "independent installed companion readback stages")
    from pathlib import PureWindowsPath
    for row in evidence["listings"]:
        exact((row["image_sha256"], row["exit_code"]), (worker_sha, 0), "exact installed companion succeeded")
        require(type(row["argv"]) is list and len(row["argv"]) == 3, "bounded actual read-only companion argv")
        path = PureWindowsPath(row["argv"][0])
        require(path.name == "pianino-profile.exe" and path.parent.name == package_sha
                and path.parent.parent.name == "releases", "actual retained companion location")
        exact(row["argv"][1:], ["--list-music-trash", profile_path], "only the actual installed profile is listed")
        exact(common.load_file(folder, row["stderr"], 4096), b"", "saved music companion stderr")
        trash_list(common.load_file(folder, row["stdout"], 4096), origin, row["stage"] != "initial")
    return {row["step"]: row for row in observations}


def png(raw, marked):
    require(type(marked) is bool, "explicit saved-trash image stage")
    width, height, rgb = png_pixels(raw, (960, 600))
    colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    require(len(colors) >= 16 and colors[(8, 9, 20)] > 1000
            and colors[(20, 22, 43)] > 1000 and colors[(68, 255, 223)] > 20,
            "saved-trash screenshot must be a real nonblank Neon client")
    # This pane's checked boxes use CYAN in place of BORDER. Validate their
    # exact locations and the enabled confirmation action independently of
    # the producer, rather than requiring a color used by another window.
    palette = {"background": colors[(8, 9, 20)], "surface": colors[(20, 22, 43)],
        "border": colors[(43, 48, 75)], "cyan": colors[(68, 255, 223)], "marked": colors[(40, 39, 75)]}
    color = (40, 39, 75) if marked else (20, 22, 43)
    regions = []
    def region(name, rect, ink, minimum):
        left, top, right, bottom = rect
        count = sum(tuple(rgb[(y * width + x) * 3:(y * width + x) * 3 + 3]) == ink
                    for y in range(top, bottom) for x in range(left, right))
        require(count > minimum, "saved-trash actual region differs: " + name)
        regions.append(dict(name=name, rect=list(rect), rgb=list(ink), pixels=count))
        return count
    counts = [region("row-" + str(i), (82, y, 920, y + 42), color, 17598)
              for i, y in enumerate((156, 204), 1)]
    for i, y in enumerate((170, 218), 1):
        region("checkbox-" + str(i), (51, y, 65, y + 14),
               (68, 255, 223) if marked else (20, 22, 43), 98)
    for i, y in enumerate((168, 216), 1):
        region("outline-" + str(i), (49, y, 67, y + 18),
               (68, 255, 223) if marked else (43, 48, 75), 162 if marked else 20)
    region("apply", (668, 538, 916, 566), (68, 255, 223) if marked else (20, 22, 43), 3472)
    region("back", (44, 538, 154, 566), (20, 22, 43), 1540)
    return dict(colors=len(colors), palette=palette, regions=regions, row_rgb=list(color), row_pixels=counts)


def capture_geometry(value):
    exact(set(value), {"client", "dpi", "origin", "virtual"}, "saved-trash capture geometry fields")
    require(type(value["client"]) is list and all(type(n) is int for n in value["client"])
            and type(value["dpi"]) is int, "integer saved-trash client and DPI")
    exact((value["client"], value["dpi"]), ([960, 600], 96), "saved-trash native client and DPI")
    require(type(value["origin"]) is list and len(value["origin"]) == 2
            and type(value["virtual"]) is list and len(value["virtual"]) == 4
            and all(type(n) is int for n in value["origin"] + value["virtual"]),
            "measured saved-trash screen coordinates")
    x, y = value["origin"]
    left, top, width, height = value["virtual"]
    require(left <= x and top <= y and x + 960 <= left + width and y + 600 <= top + height,
            "saved-trash client must fit the measured virtual desktop")
