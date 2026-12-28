"""Read back the native, path-free P09 library transfer scenario.

The receipt covers metadata, owned GUI actions and byte identity. It makes no
claim about a real microphone, output device, game or physical key delivery.
"""
from collections import Counter
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import zipfile

from accessibility_receipt import parse_json, tree
from browser_receipt import png_pixels, require
from midi_import_settings_receipt import owned_pointer_contract

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.acapella-transfer.native.v1"
SUBDIR = "acapella-transfer"
RECEIPT = "check.json"
SOURCE_FILES = (
    "rust/crates/neon/src/acapella/binding.rs",
    "rust/crates/neon/src/acapella/metadata_writer.rs",
    "rust/crates/neon/src/acapella/binding/portable.rs",
    "rust/crates/neon/src/acapella/binding/portable_tests.rs",
    "rust/crates/neon/src/acapella/profile.rs",
    "rust/crates/neon/src/acapella/session_plan.rs",
    "rust/crates/neon/src/acapella/audio/analysis.rs",
    "rust/crates/neon/src/library.rs",
    "rust/crates/neon/src/bundle.rs",
    "rust/crates/neon/src/bundle/manifest.rs",
    "rust/crates/neon/src/bundle/manifest/disk.rs",
    "rust/crates/neon/src/bundle/manifest/vocal.rs",
    "rust/crates/neon/src/bundle/manifest/vocal_tests.rs",
    "rust/crates/neon/src/bundle/retry.rs",
    "rust/crates/neon/src/bundle/tests.rs",
    "rust/crates/neon/src/bundle/zip.rs",
    "rust/crates/neon/src/win/document.rs",
    "rust/crates/neon/src/win/music.rs",
    "rust/crates/neon/src/win/music/transfer.rs",
    "rust/crates/neon/src/win/game.rs",
    "rust/crates/neon/src/win/game/acapella.rs",
    "rust/crates/neon/src/canvas/game/acapella.rs",
    "rust/crates/neon/src/canvas/transfer.rs",
    "rust/crates/neon/src/accessibility.rs",
    "rust/crates/neon/src/canvas/accessibility.rs",
    "rust/crates/neon/src/win/accessibility.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs",
    "rust/crates/neon/src/win/accessibility/provider.rs",
    "rust/crates/neon/src/win/accessibility/ffi.rs",
    "rust/baseline/tools/browser_window.py",
    "rust/baseline/tools/browser_receipt.py",
    "rust/baseline/tools/desktop_settings_window.py",
    "rust/baseline/tools/desktop_settings_receipt.py",
    "rust/baseline/tools/accessibility_receipt.py",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/accessibility_fixture.py",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_client.ps1",
    ".github/scripts/rust_candidate_receipt.py",
    "rust/baseline/tools/acapella_transfer_window.py",
    "rust/baseline/tools/acapella_transfer_receipt.py",
    "rust/baseline/tools/midi_import_settings_window.py",
    "rust/baseline/tools/midi_import_settings_receipt.py",
    "rust/baseline/tools/preparation_settings_receipt.py",
    "rust/baseline/tools/recognition_window.py",
    "rust/baseline/tools/studio_action_point.py",
    "rust/baseline/tools/test_studio_action_point.py",
    "rust/baseline/tools/midi_output_receipt.py",
    "rust/baseline/tools/test_acapella_transfer_pointer.py",
)
POINTER_SEQUENCE = tuple((launch, "library") for launch in (1, 2, 3, 4, 4))
POINTER_POINTS = {"library": "studio.music"}


def pointer_contract(rows, processes, root):
    return owned_pointer_contract(rows, processes, POINTER_SEQUENCE, POINTER_POINTS, root, SCHEMA)


PRACTICE = (0, 43, 190, 191, 198, 250, 251, 252, 253, 254, 255, 257, 260, 287)
SOUND = (100, 101, 129, 130, 131, 132, 133, 134, 137, 138, 139, 140, 141, 142, 143, 144, 145, 147)
FRAMES = ("export-preview.png", "pending-file-choice.png", "wrong-audio-refused.png", "relinked-saved.png")
FILES = (
    "source-index.pnlib", "source-binding.pnv", "source-profile.v1", "target-profile-before.v1",
    "source-audio.wav", "wrong-audio.wav", "source-export.pianino.zip", "imported-index.pnlib",
    "pending-binding.pnv", "pending-reexport.pianino.zip", "relinked-binding.pnv",
    "restart-binding.pnv", "reimport-binding.pnv", "target-profile-after.v1",
    "final-reexport.pianino.zip", "target-midi.mid",
)
SETTINGS = dict(Enabled=True, Volume=43, OffsetMs=-1327, Normalize=True)
PENDING = {100:1, 101:1, 129:0, 130:1, 131:0, 132:1, 133:-1327,
           134:11, 137:60, 138:0, 139:0, 140:0, 141:0, 142:0, 143:18, 144:0}
PENDING_ENTRY = {**PENDING, 147:0x949}
PENDING_HINT = "Параметры акапеллы перенесены. Нажмите «Найти» и выберите тот же аудиофайл."
STATUS = {step: PENDING_HINT for step in (
    "pending_open", "pending_saved_track", "pending_saved_profile", "pending_catalog_return",
    "pending_calibration_return", "pending_live_return", "wrong_attach_ready", "wrong_relocate_ready",
    "pending_restart",
)}
STATUS.update(correct_relocate_unsaved="Исходная дорожка найдена по SHA-256. Сохраните новый путь.",
              correct_relocate_saved="Привязка сохранена. Исходные файлы не изменены.",
              resolved_restart="Настройки акапеллы.")
EXPECTED = (
    ("source_library", 1, {190:1, 191:1, 198:0}, {}),
    ("source_export_preview", 1, {250:1, 251:2, 252:1, 253:0, 260:0, 287:0}, {}),
    ("source_export_done", 1, {251:4, 287:0}, {}),
    ("target_import_preview", 2, {251:2, 252:1, 254:1, 255:0, 287:0}, {}),
    ("target_import_done", 2, {251:4, 191:1, 287:0}, {}),
    ("pending_reexport_done", 2, {251:4, 252:1, 287:0}, {}),
    ("pending_open", 2, {190:0}, PENDING_ENTRY),
    ("pending_saved_track", 2, {}, PENDING),
    ("pending_saved_profile", 2, {}, PENDING),
    ("pending_catalog_empty", 2, {}, {129:3, 130:1, 138:0, 140:0, 141:0, 145:0}),
    ("pending_catalog_return", 2, {}, PENDING_ENTRY),
    ("pending_calibration_return", 2, {}, PENDING_ENTRY),
    ("pending_live_return", 2, {}, PENDING_ENTRY),
    ("pending_analysis_refused", 2, {}, {**PENDING, 142:1}),
    ("wrong_attach_ready", 2, {}, PENDING_ENTRY),
    ("wrong_attach_refused", 2, {}, {**PENDING, 142:1}),
    ("wrong_relocate_ready", 2, {}, PENDING_ENTRY),
    ("wrong_relocate_refused", 2, {}, {**PENDING, 142:1}),
    ("pending_restart", 3, {190:0}, PENDING_ENTRY),
    ("correct_relocate_unsaved", 3, {}, {**PENDING, 131:4410, 138:1}),
    ("correct_relocate_saved", 3, {}, {**PENDING, 131:4410}),
    ("resolved_restart", 4, {190:0}, {**PENDING, 147:0x921}),
    ("local_reimport_preview", 4, {251:2, 252:1, 254:0, 255:1, 287:0}, {}),
    ("local_reimport_done", 4, {251:4, 191:1, 287:0}, {}),
    ("final_reexport_done", 4, {251:4, 252:1, 287:0}, {}),
)
PROTECTED = ("source_export", "target_preview", "target_import", "pending_export", "pending_analysis",
             "wrong_attach", "wrong_relocate", "relink_unsaved", "relink_saved", "restart",
             "reimport", "final_export")


def wav_bytes(wrong=False):
    values = [(i % 101) * 20 - 1000 for i in range(4410)]
    if wrong:
        values[0] += 1
    pcm = struct.pack("<4410h", *values)
    return (b"RIFF" + struct.pack("<I", 36 + len(pcm)) + b"WAVEfmt "
            + struct.pack("<IHHIIHH", 16, 1, 1, 44100, 88200, 2, 16)
            + b"data" + struct.pack("<I", len(pcm)) + pcm)


def profile_bytes(source):
    if source:
        values = (0x57, 0x13, 0x3f, 0x3d, 0x40, 1, 300, 0, 27, 23)
        endpoints = (b"source-private-vocal", b"source-private-monitor")
    else:
        values = (0x38, 0x12, 0x3c, 0x3d, 0x40, 1, 250, 0, 11, 20)
        endpoints = (b"target-private-vocal", b"target-private-monitor")
    body = b"PNACAP01" + struct.pack("<5HBQBqH", *values)
    for endpoint in endpoints:
        body += struct.pack("<I", len(endpoint)) + endpoint
    return body + sha256(body).digest()


def binding(data):
    require(len(data) >= 134 and data[:8] in (b"PNVOCAL1", b"PNVOCAL2"), "vocal record schema differs")
    require(sha256(data[:-32]).digest() == data[-32:], "vocal record checksum differs")
    identity = struct.unpack_from("<Q", data, 8)[0]
    size = struct.unpack_from("<Q", data, 48)[0]
    offset = struct.unpack_from("<q", data, 89)[0]
    length = struct.unpack_from("<I", data, 98)[0]
    require(identity > 0 and size > 0 and len(data) == 134 + length
            and data[88] <= 100 and data[97] <= 3, "vocal record shape differs")
    name = data[102:-32].decode("utf-8")
    require(name and not any(ord(c) < 32 for c in name), "invalid vocal reference")
    return dict(schema=data[:8].decode(), id=identity, song_sha256=data[16:48].hex(),
                audio_bytes=size, audio_sha256=data[56:88].hex(), path=name,
                Enabled=bool(data[97] & 1), Volume=data[88], OffsetMs=offset, Normalize=bool(data[97] & 2))


def index_song(data):
    require(sha256(data[:-32]).digest() == data[-32:], "library index checksum differs")
    raw = data[:-32]
    portable = raw.startswith(b"PNMUSIC5")
    if portable:
        raw = raw[8:]
    require(raw[:8] == b"PNMUSIC1", "unexpected focused library schema")
    next_id, active, removed = struct.unpack_from("<QII", raw, 8)
    require(active == 1 and removed == 0, "library contains unexpected songs")
    identity, favorite = struct.unpack_from("<QB", raw, 24)
    digest, at = raw[33:65].hex(), 65
    strings = []
    for _ in range(2):
        length = struct.unpack_from("<I", raw, at)[0]
        at += 4
        strings.append(raw[at:at + length].decode("utf-8"))
        at += length
    require(at == len(raw) and 0 < identity < next_id and favorite == 0, "library row shape differs")
    return dict(id=identity, next=next_id, digest=digest, title=strings[0], path=strings[1], portable=portable)


def archive(data, midi_hash, descriptor, forbidden=()):
    require(len(data) <= 8 * 1024 * 1024, "large transfer archive")
    with zipfile.ZipFile(BytesIO(data)) as bundle:
        entries = bundle.infolist()
        require(len(entries) == 2 and len({item.filename for item in entries}) == 2,
                "archive unexpectedly contains audio, profile or duplicate members")
        require(sum(item.file_size for item in entries) <= 8 * 1024 * 1024, "large expanded transfer archive")
        members = {item.filename: bundle.read(item) for item in entries}
    manifest_bytes = members.get("library.json")
    require(manifest_bytes is not None, "missing transfer manifest")
    doc = parse_json(manifest_bytes)
    require(type(doc.get("Version")) is int and doc["Version"] == 3
            and len(doc.get("Songs", [])) == 1 and doc.get("Collections") == [], "transfer manifest version/count differs")
    song = doc["Songs"][0]
    require(song.get("Vocal") == descriptor and set(song["Vocal"]) == set(descriptor), "portable vocal descriptor differs")
    entry = song.get("Entry", {})
    require(song.get("FileHash", "").lower() == midi_hash and entry.get("Id") == midi_hash[:32]
            and entry.get("FileName") == midi_hash[:32] + ".mid", "archive song identity differs")
    music = members.get("songs/" + entry["FileName"])
    require(music is not None and sha256(music).hexdigest() == midi_hash, "archive MIDI differs")
    require(b"PNVOCAL" not in manifest_bytes and b"PNACAP" not in manifest_bytes, "local record leaked into manifest")
    def strings(value):
        if isinstance(value, str):
            yield value
        elif isinstance(value, dict):
            for key, item in value.items():
                yield key
                yield from strings(item)
        elif isinstance(value, list):
            for item in value:
                yield from strings(item)
    values = tuple(strings(doc))
    for token in forbidden:
        require(all(token not in value for value in values), "local path/device leaked into ZIP")
    return members


def checked(root, row, maximum=8 * 1024 * 1024):
    require(type(row) is dict and type(row.get("file")) is str, "missing transfer evidence file")
    name = row["file"]
    require(Path(name).name == name and not name.startswith(".") and "\\" not in name, "unsafe transfer evidence path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= maximum,
            "missing or excessive transfer evidence: " + name)
    data = path.read_bytes()
    require(sha256(data).hexdigest() == row.get("sha256"), "transfer file hash differs: " + name)
    if "bytes" in row:
        require(type(row["bytes"]) is int and row["bytes"] == len(data), "transfer file size differs")
    return data


def verify(window_dir, exe, commit):
    path = Path(window_dir)
    receipt = path if path.name == RECEIPT else path / SUBDIR / RECEIPT
    root = receipt.parent
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size <= 512 * 1024,
            "transfer receipt missing or excessive")
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "transfer source identity differs")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "transfer EXE differs")
    main = parse_json((root.parent / "window-check.json").read_bytes())
    require(all(report.get(key) == main.get(key) for key in
                ("commit", "exe_sha256", "bank_sha256", "midi_sha256")), "transfer/main build differs")
    require(report.get("passed") is True and report.get("clean_exits") == 4,
            "native transfer did not finish")
    require(all(report.get(key) is False for key in ("physical_input", "physical_sound", "physical_game")),
            "transfer evidence overclaims physical coverage")
    processes = report.get("processes", [])
    require(len(processes) == 4 and all(type(pid) is int and pid > 0 for pid in processes)
            and report.get("process_exits") == [dict(pid=pid, code=0) for pid in processes], "transfer processes differ")
    pointers = pointer_contract(report.get("pointers"), processes, root)
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "transfer source closure differs")
    for row in sources:
        source = ROOT / row["file"]
        require(source.is_file() and not source.is_symlink()
                and sha256(source.read_bytes()).hexdigest() == row.get("sha256"), "transfer source changed: " + row["file"])
    observations = report.get("observations", [])
    require(len(observations) == len(EXPECTED), "transfer observation inventory differs")
    transcript = checked(root, report.get("transcript"), 1024 * 1024).splitlines(keepends=True)
    commands = report.get("commands", [])
    require(1 < len(commands) <= 256 and len(transcript) == len(commands) + 1
            and parse_json(transcript[0]) == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client_exit") == 0, "transfer UIA client/transcript incomplete")
    replies, bound, bindings, labels = {}, None, [], set()
    for index, (command, raw) in enumerate(zip(commands, transcript[1:]), 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == sha256(raw).hexdigest()
                and command.get("label") not in labels, "transfer UIA response identity differs")
        labels.add(command["label"])
        reply = parse_json(raw)
        require(reply.get("ok") is True, "transfer UIA command failed")
        request = command.get("request", {})
        if request.get("op") == "bind":
            require(set(request) == {"op", "hwnd", "pid"} and type(request["hwnd"]) is int and request["hwnd"] > 0
                    and request["pid"] in processes[1:] and reply["result"].get("process_id") == request["pid"]
                    and reply["result"].get("automation_id") == "pianino.studio", "transfer UIA bound another window")
            bound = request["pid"]
            bindings.append(bound)
        elif request.get("op") == "snapshot":
            require(request == dict(op="snapshot") and bound is not None, "transfer status read was not bound")
            replies[index] = tree(reply["result"], bound)
        else:
            require(index == len(commands) and request == dict(op="quit") and command["label"] == "client_quit",
                    "unexpected transfer UIA action")
    require(bindings == processes[1:], "transfer status process order differs")
    count = 0
    status_reads = []
    for row, (step, process, practice, sound) in zip(observations, EXPECTED):
        require(row.get("step") == step and row.get("pid") == processes[process - 1], "transfer observation identity differs")
        for key, keys, expected in (("practice", PRACTICE, practice), ("sound", SOUND, sound)):
            actual = row.get(key, {})
            require(set(actual) == {str(k) for k in keys} and all(type(v) is int for v in actual.values()),
                    "transfer metrics shape differs")
            for metric, value in expected.items():
                require(actual[str(metric)] == value, f"transfer metric differs: {step}/{key}/{metric}")
                count += 1
        require(row["practice"]["0"] == row["practice"]["43"] == 0
                and row["sound"]["141"] in (-1, 0), "transfer started playback or a live session")
        if step in STATUS:
            command = row.get("status_command")
            require(type(command) is int and command in replies
                    and commands[command - 1].get("label") == step + "_status", "transfer status snapshot differs")
            nodes = replies[command]
            root_node, status = nodes.get("pianino.studio", {}), nodes.get("screen.status", {})
            require(root_node.get("process_id") == status.get("process_id") == row["pid"]
                    and status.get("name") == STATUS[step] and status.get("control_type") == 50020
                    and status.get("offscreen") is False and status.get("content") is True,
                    "pending or resolved instruction differs from exposed UIA text: " + step)
            x, y, width, height = root_node["bounds"]
            require((width, height) == (880, 520) and status["bounds"] == [x + 34, y + 445, 812, 17],
                    "P09 accessible status does not share the painted text region")
            status_reads.append(command)
        else:
            require(row.get("status_command") is None, "unexpected transfer status association")
    require(status_reads == sorted(replies) and len(status_reads) == len(STATUS), "transfer status read coverage/order differs")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "transfer capture inventory differs")
    for row in captures:
        width, height, pixels = png_pixels(checked(root, row, 4 * 1024 * 1024), frame_size=(880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(row.get("width") == width and row.get("height") == height and row.get("dpi") == 96
                and row.get("colors") == len(colors) and len(colors) >= 8
                and sum(v for c, v in colors.items() if max(c) > 150) >= 100
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "transfer capture differs")
    rows = report.get("files", [])
    require([row.get("file") for row in rows] == list(FILES), "transfer retained inventory differs")
    data = {row["file"]: checked(root, row) for row in rows}
    midi_hash = report["midi_sha256"]
    require(data["source-audio.wav"] == wav_bytes() and data["wrong-audio.wav"] == wav_bytes(True), "synthetic WAV fixture differs")
    require(sha256(data["target-midi.mid"]).hexdigest() == midi_hash, "import changed MIDI")
    source_index, target_index = (index_song(data[name]) for name in ("source-index.pnlib", "imported-index.pnlib"))
    require(source_index["id"] == 41 and source_index["next"] == 42
            and target_index["id"] == 1 and target_index["next"] == 2
            and source_index["digest"] == target_index["digest"] == midi_hash, "local song ID was not remapped")
    records = {name: binding(data[name]) for name in ("source-binding.pnv", "pending-binding.pnv",
               "relinked-binding.pnv", "restart-binding.pnv", "reimport-binding.pnv")}
    paths = report.get("audio_paths", {})
    require(set(paths) == {"source", "wrong", "matching"} and len(set(paths.values())) == 3
            and all(type(p) is str and PureWindowsPath(p).is_absolute() for p in paths.values()), "local audio fixture paths differ")
    filename = "portable-vocal.wav"
    require(all(PureWindowsPath(path).name == filename for path in paths.values()), "same-name audio test differs")
    for name, row in records.items():
        wanted_id = 41 if name == "source-binding.pnv" else 1
        wanted_schema = "PNVOCAL2" if name == "pending-binding.pnv" else "PNVOCAL1"
        wanted_path = filename if wanted_schema == "PNVOCAL2" else paths["source" if wanted_id == 41 else "matching"]
        require(row["id"] == wanted_id and row["schema"] == wanted_schema and row["path"] == wanted_path
                and row["song_sha256"] == midi_hash and row["audio_bytes"] == len(wav_bytes())
                and row["audio_sha256"] == sha256(wav_bytes()).hexdigest()
                and all(type(row[k]) is type(v) and row[k] == v for k, v in SETTINGS.items()), "retained binding differs: " + name)
    require(data["relinked-binding.pnv"] == data["restart-binding.pnv"] == data["reimport-binding.pnv"], "restart/reimport changed local attachment")
    require(data["source-profile.v1"] == profile_bytes(True)
            and data["target-profile-before.v1"] == data["target-profile-after.v1"] == profile_bytes(False),
            "transfer changed local devices or voice key")
    descriptor = dict(FileName=filename, Bytes=len(wav_bytes()), Sha256=sha256(wav_bytes()).hexdigest(), **SETTINGS)
    forbidden = tuple(paths.values()) + ("source-private-vocal", "source-private-monitor", "target-private-vocal", "target-private-monitor")
    archives = [archive(data[name], midi_hash, descriptor, forbidden) for name in
                ("source-export.pianino.zip", "pending-reexport.pianino.zip", "final-reexport.pianino.zip")]
    require(archives[0] == archives[1] == archives[2], "re-export changed transferred library metadata")
    protected = report.get("protected", [])
    require([row.get("step") for row in protected] == list(PROTECTED), "protected transfer checkpoints differ")
    pins = dict(source_index=sha256(data["source-index.pnlib"]).hexdigest(), source_midi=midi_hash,
                source_binding=sha256(data["source-binding.pnv"]).hexdigest(), source_profile=sha256(profile_bytes(True)).hexdigest(),
                target_profile=sha256(profile_bytes(False)).hexdigest(), matching_audio=sha256(wav_bytes()).hexdigest(),
                wrong_audio=sha256(wav_bytes(True)).hexdigest())
    for row in protected:
        expected = None if row["step"] in ("source_export", "target_preview") else sha256(
            data["relinked-binding.pnv" if PROTECTED.index(row["step"]) >= PROTECTED.index("relink_saved") else "pending-binding.pnv"]).hexdigest()
        require(row.get("hashes") == pins and row.get("source_audio_absent") is True
                and row.get("target_binding") == expected, "protected transfer bytes changed: " + row["step"])
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"], passed=True,
                observations=len(EXPECTED), checked_values=count, captures=len(FRAMES), archives=3,
                uia_status_reads=len(STATUS), uia_commands=len(commands),
                pointers=pointers, metadata_only=True, remapped_ids=[41, 1], clean_exits=4, protected_checkpoints=len(PROTECTED),
                receipt_sha256=sha256(receipt.read_bytes()).hexdigest())


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser()
    for name in ("window_dir", "exe", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    print(json.dumps(verify(args.window_dir, args.exe, args.commit), ensure_ascii=False, sort_keys=True))
