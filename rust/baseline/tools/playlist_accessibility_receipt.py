"""Independent retained-byte reader for the ordinary L05 queue UIA route."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess
import legacy_recovery_fixture as legacy_fixture

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_personal_assist_receipt import (FLAGS as PERSONAL_FLAGS, ROOT, checked_binary,
    source_binding as personal_sources, source_tree, skill_bytes)
from r2_personal_assist_inputs import (BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI,
    VARIANT_TITLE, fixture_bytes, variant_bytes)
from attempt_review_receipt import vlq

SCHEMA = "pianino.playlist-accessibility.native.v3"
FLAGS = (*PERSONAL_FLAGS, "narrator_manual", "physical_monitor_dpi")
METRICS = (0, 43, 70, 286, 315, 316, 979, 981, *range(210, 228))
LEGACY_METRICS = (600, 601, 602, 603, 604, 607, 609, 617, 618, 619, 620, 621, 622)
LEGACY_FILES = ("native.manifest", "migration-map.v1", legacy_fixture.ARCHIVE)
RATE, VARIANT_SECONDS = 44100, 240
VARIANT_SHA256 = "0300b9c1961beca3e0a7013cccb2db7d2b51dfba3ac9442ea53afabf96138b62"
STEPS = ("playlist-home", "playlist-library", "playlist-studio", "library", "library-two",
    "queue-empty", "queue-appended", "queue-duplicate", "queue-ready", "selected-second", "selected-first", "playing-first",
    "paused-second", "speed-up", "repeat-one", "saved-options", "queue-wide", "queue-closed",
    "reopened", "reselected", "stale-refused", "queue-compact", "resumed-second",
    "playing-hidden", "hidden-actions", "legacy-opened", "legacy-refreshed", "legacy-returned",
    "hidden-returned", "playing-returned", "paused-return", "stopped", "final-library", "final-studio",
    "closing-library", "closing-ready", "closing-playing", "closing-hidden")
CONTROLS = ("back", "previous", "next", "play", "pause", "stop", "remove", "repeat", "shuffle", "slower", "faster", "insert", "append")
TEXTS = ("summary", "transport", "position", "notice", "library-selection")
CAPTURES = {"playlist-wide-1366x768.png": ("queue-wide", (1366, 768)),
            "playlist-compact-880x520.png": ("queue-compact", (880, 520))}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "library-before.pnlib", "library-after.pnlib", "queue-appended.pnq", "queue-duplicated.pnq", "queue-selected.pnq", "queue-saved.pnq",
    "queue-reopened.pnq", "queue-stopped.pnq", "queue-before-close.pnq", "queue-window-closed.pnq",
    "source-after.mid", "variant-after.mid", "skill-after.json", legacy_fixture.FIXTURE_NAME,
    *("legacy-" + phase + "-" + name for phase in ("before", "after") for name in LEGACY_FILES))
EXTRA_SOURCES = tuple("rust/crates/neon/src/" + name for name in (
    "canvas/playlist.rs", "win/playlist.rs", "win/playlist/tests.rs", "win/playlist/reader.rs",
    "win/accessibility/playlist.rs", "queue.rs", "runtime.rs", "accessibility.rs",
    "win/accessibility/provider.rs", "win/music/legacy.rs", "win/accessibility/legacy.rs",
    "legacy_restore.rs", "catalog_destination.rs")) + tuple("rust/baseline/tools/" + name for name in (
    "playlist_accessibility_window.py", "playlist_accessibility_receipt.py", "playlist_accessibility_barriers.py",
    "test_playlist_accessibility_receipt.py", "test_playlist_accessibility_barriers.py",
    "accessibility_receipt.py", "appearance_receipt.py",
    "attempt_review_window.py", "browser_window.py", "browser_receipt.py", "midi_output_receipt.py",
    "legacy_recovery_fixture.py", "r2_personal_assist_window.py", "desktop_settings_window.py")) + tuple(
        "rust/fixtures/" + row[0] for row in legacy_fixture.SOURCE_NAMES.values())

# Exact user operations. Snapshot retries may read again, but cannot replay an
# action, add an invisible Start, or substitute a fresh row for a retained one.
ACTIONS = (
    ("playlist-bind", "bind", None),
    ("playlist-open-library", "invoke", "home.music"),
    ("playlist-open-song", "invoke", "library.song.43"),
    ("open-manager", "invoke", "studio.music"),
    ("select-first", "select", "library.song.43"),
    ("add-second", "add-selection", "library.song.44"),
    ("open-queue", "invoke", "library.action.queue"),
    ("append-selected", "invoke", "playlist.append"),
    ("duplicate-append", "invoke", "playlist.append"),
    ("insert-selected", "invoke", "playlist.insert"),
    ("select-second", "select", "playlist.song.44"),
    ("select-start", "select", "playlist.song.43"),
    ("play-first", "invoke", "playlist.play"),
    ("pause-second", "invoke", "playlist.pause"),
    ("keep-row", "keep", "playlist.song.44"),
    ("speed-up", "invoke", "playlist.faster"),
    ("repeat-one", "invoke", "playlist.repeat"),
    ("shuffle-on", "toggle", "playlist.shuffle"),
    ("back-to-library", "invoke", "playlist.back"),
    ("reopen-queue", "invoke", "library.action.queue"),
    ("browse-reopened", "select", "playlist.song.43"),
    ("stale-select", "retained-select", None),
    ("stale-invoke", "retained-invoke", None),
    ("resume-current", "invoke", "playlist.pause"),
    ("hide-playing", "invoke", "playlist.back"),
    ("open-hidden-actions", "invoke", "library.action.arrange"),
    ("open-hidden-legacy", "invoke", "library.action.preserved"),
    ("refresh-hidden-legacy", "invoke", "library.preserved.refresh"),
    ("close-hidden-legacy", "invoke", "library.preserved.back"),
    ("close-hidden-actions", "invoke", "library.action.arrange"),
    ("reopen-playing", "invoke", "library.action.queue"),
    ("pause-return", "invoke", "playlist.pause"),
    ("stop-queue", "invoke", "playlist.stop"),
    ("final-back", "invoke", "playlist.back"),
    ("return-studio", "invoke", "library.action.back"),
    ("reopen-closing-library", "invoke", "studio.music"),
    ("open-closing-queue", "invoke", "library.action.queue"),
    ("play-before-close", "invoke", "playlist.play"),
    ("hide-before-close", "invoke", "playlist.back"),
    ("client_quit", "quit", None),
)
BOUNDARIES = dict(zip(STEPS, (
    "playlist-bind", "playlist-open-library", "playlist-open-song", "open-manager", "add-second",
    "open-queue", "append-selected", "duplicate-append", "insert-selected", "select-second", "select-start", "play-first", "pause-second",
    "speed-up", "repeat-one", "shuffle-on", "shuffle-on", "back-to-library", "reopen-queue",
    "browse-reopened", "stale-invoke", "stale-invoke", "resume-current", "hide-playing",
    "open-hidden-actions", "open-hidden-legacy", "refresh-hidden-legacy", "close-hidden-legacy",
    "close-hidden-actions", "reopen-playing", "pause-return", "stop-queue", "final-back", "return-studio",
    "reopen-closing-library", "open-closing-queue", "play-before-close", "hide-before-close"), strict=True))


def digest(raw):
    return sha256(raw).hexdigest()


def queue_variant_bytes():
    """Extend only the existing synthetic bass hold beyond the whole proof budget."""
    original = variant_bytes()
    tail = b"\x14\x80\x24\0\0\x80\x3c\0\0\xff\x2f\0"
    require(original.endswith(tail), "queue fixture endpoint no longer matches the original exercise")
    # At tick 960 release the last C4 as before. Only C2 continues to 240s;
    # all nine note-ons, pitches, velocities and short-note clocks are intact.
    track = original[22:-len(tail)] + b"\x14\x80\x3c\0"
    track += vlq(VARIANT_SECONDS * 200 - 960) + b"\x80\x24\0\0\xff\x2f\0"
    result = original[:18] + struct.pack(">I", len(track)) + track
    require(len(result) == 130 and digest(result) == VARIANT_SHA256, "queue synthetic variant pin")
    return result


def library_seed(raw):
    require(type(raw) is bytes and 56 <= len(raw) <= 32768 and raw[:8] == b"PNMUSIC1"
            and sha256(raw[:-32]).digest() == raw[-32:]
            and struct.unpack_from("<QII", raw, 8) == (46, 3, 0), "queue initial library layout/checksum")
    at = 24
    for identity, title, data in ((43, "Original nine-note exercise", fixture_bytes()),
            (44, VARIANT_TITLE, queue_variant_bytes()), (45, "ZZ corrupt local fixture", CORRUPT_MIDI)):
        require(at + 41 <= len(raw) - 32 and struct.unpack_from("<QB", raw, at) == (identity, 0)
                and raw[at+9:at+41] == sha256(data).digest(), "queue library source identity/override digest")
        at += 41
        texts = []
        for _ in range(2):
            require(at + 4 <= len(raw) - 32, "queue truncated library string")
            length = struct.unpack_from("<I", raw, at)[0]; at += 4
            require(0 < length <= 8192 and at + length <= len(raw) - 32, "queue library string bound")
            texts.append(raw[at:at+length].decode("utf-8")); at += length
        path = PureWindowsPath(texts[1])
        require(texts[0] == title and path.is_absolute() and path.name == title + ".mid",
                "queue library title/source path")
    require(at == len(raw) - 32, "queue initial library trailing payload")


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name in known:
            continue
        raw = (ROOT / name).read_bytes()
        pinned = subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT)
        require(raw == pinned, "uncommitted queue proof source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
    return rows


def queue_file(raw):
    """Read the existing PNQUEUE1 wire format independently of the product."""
    require(type(raw) is bytes and 62 <= len(raw) <= 256 and raw[:8] == b"PNQUEUE1"
            and sha256(raw[:-32]).digest() == raw[-32:], "queue checksum/header")
    count, current, position, repeat, shuffle = struct.unpack_from("<IQQBB", raw, 8)
    require(count == 2 and current in (0, 43, 44) and repeat in (0, 1, 2) and shuffle in (0, 1)
            and len(raw) == 62 + count * (41 + 8 * shuffle), "queue record layout")
    expected = {43: digest(fixture_bytes()), 44: digest(queue_variant_bytes())}
    items = []
    for offset in (30, 71):
        identity = struct.unpack_from("<Q", raw, offset)[0]
        hashed, speed = raw[offset + 8:offset + 40].hex(), raw[offset + 40]
        require(identity in expected and hashed == expected[identity] and 50 <= speed <= 150,
                "queue source identity/digest/speed")
        items.append(dict(id=identity, sha256=hashed, speed=speed))
    require({item["id"] for item in items} == {43, 44}, "queue duplicate/missing source")
    original = list(struct.unpack_from("<QQ", raw, 112)) if shuffle else []
    require(not shuffle or original == [43, 44], "queue saved original order")
    return dict(current=current, position=position, repeat=repeat, shuffle=shuffle,
                items=items, original=original)


def saved_queues(files):
    selected, saved, reopened, stopped = (queue_file(files["queue-" + key + ".pnq"])
                                        for key in ("selected", "saved", "reopened", "stopped"))
    require(selected["current"] == selected["position"] == selected["repeat"] == selected["shuffle"] == 0
            and [item["id"] for item in selected["items"]] == [43, 44]
            and all(item["speed"] == 100 for item in selected["items"]), "SelectItem started or saved a take")
    require(files["queue-appended.pnq"] == files["queue-duplicated.pnq"] == files["queue-selected.pnq"],
            "library selection append duplicated, started or changed the queue")
    require(files["queue-saved.pnq"] == files["queue-reopened.pnq"] and saved == reopened,
            "Back/reopen changed saved queue preferences/cursor")
    require(saved["current"] == 44 and saved["position"] > 0 and saved["repeat"] == saved["shuffle"] == 1
            and [item["id"] for item in saved["items"]] == [44, 43]
            and {item["id"]: item["speed"] for item in saved["items"]} == {43: 105, 44: 100},
            "queue repeat/shuffle/selected speed save")
    expected = dict(saved, position=0)
    require(stopped == expected, "explicit Stop changed queue identity/preferences or kept cursor")
    return saved


def queue_surface(nodes, values, *, fast=False, selection=2):
    expected = {"playlist." + name for name in (*CONTROLS, *TEXTS, "list", "song.43", "song.44")}
    require({name for name in nodes if name.startswith("playlist.")} == expected, "queue UIA inventory")
    require(values["210"] == 1 and values["211"] == 2 and values["219"] == 0, "queue visible/size/error")
    selected, current, phase = (values[str(key)] for key in (214, 212, 215))
    require(selected in (43, 44) and current in (0, 43, 44) and phase in (0, 2, 3, 4), "queue transport state")
    listing = nodes["playlist.list"]
    require(listing.get("control_type") == 50008 and {10001, 10004} <= set(listing.get("patterns", []))
            and listing.get("multiple_selection") is False and listing.get("selection_required") is True
            and listing.get("selection") == [f"playlist.song.{selected}"], "queue mandatory single selection")
    speeds = {43: 105 if fast else 100, 44: 100}
    require(values["218"] == speeds[selected], "queue selected speed metric")
    for identity, title in ((43, "Original nine-note exercise"), (44, VARIANT_TITLE)):
        row = nodes[f"playlist.song.{identity}"]
        require(row.get("name") == title and row.get("control_type") == 50007
                and {10000, 10010, 10017} <= set(row.get("patterns", []))
                and row.get("parent") == row.get("selection_container") == "playlist.list"
                and row.get("selected") is (identity == selected)
                and row.get("enabled") is True and row.get("offscreen") is False,
                "queue row role/selection/source: " + str(identity))
        help_text = row.get("help", "")
        require(f"Темп {speeds[identity]} %." in help_text
                and ("Текущая запись транспорта." in help_text) == (identity == current)
                and "Выбор не запускает музыку" in help_text, "queue current differs from selected row")
    for name in CONTROLS:
        control = nodes["playlist." + name]
        enabled = phase in (2, 3) if name == "pause" else (
            phase in (2, 3) or values["223"] > 0 if name == "stop" else True)
        require(control.get("control_type") == (50002 if name == "shuffle" else 50000)
                and 10000 in control.get("patterns", []) and control.get("offscreen") is False
                and control.get("enabled") is enabled and control.get("name"), "queue control state: " + name)
    repeat = ("Без повтора", "Повтор одной", "Повтор всех")[values["216"]]
    require(nodes["playlist.repeat"]["name"] == repeat
            and nodes["playlist.shuffle"].get("toggle") == values["217"]
            and 10015 in nodes["playlist.shuffle"].get("patterns", [])
            and nodes["playlist.shuffle"]["name"] == ("Вернуть порядок" if values["217"] else "Перемешать")
            and nodes["playlist.pause"]["name"] == ("Продолжить" if phase == 3 else "Пауза"),
            "queue named preference/pause state")
    require(nodes["playlist.play"]["name"] == (
        "С начала" if phase in (2, 3) and selected == current else "Играть"), "queue Play destination label")
    require(nodes["playlist.insert"]["name"] == "Играть следующими"
            and nodes["playlist.append"]["name"] == "Добавить в конец"
            and nodes["playlist.library-selection"]["name"] ==
                f"Выбрано в библиотеке: {selection}. Для изменения выбора вернитесь к моей музыке.",
            "queue library selection actions or ownership explanation differs")
    state = {0: "Готово" if values["223"] == 0 else "Сохранено", 2: "Звучит", 3: "Пауза", 4: "Остановлено"}[phase]
    title = {0: "Выберите композицию", 43: "Original nine-note exercise", 44: VARIANT_TITLE}[current]
    require(nodes["playlist.transport"]["name"] == f"{state} · {title}", "queue truthful transport status")
    for name in TEXTS:
        require(nodes["playlist." + name].get("control_type") == 50020
                and nodes["playlist." + name].get("name"), "queue read-only status missing")
    if values["224"] == 1:
        seconds = values["226"] // 1000
        clock = f"{seconds // 60:02}:{seconds % 60:02}"
        require(values["225"] == 2 and VARIANT_SECONDS * 1000 < values["226"] < (VARIANT_SECONDS + 12) * 1000
                and nodes["playlist.summary"]["name"] == f"Доступно 2 из 2. Общая длительность доступных записей {clock}.",
                "queue measured duration summary differs")
    else:
        require(values["224"] == 0 and nodes["playlist.summary"]["name"] in (
            "Очередь: 2 записей. Считаем длительность…",
            "Очередь: 2 записей. Общая длительность неизвестна."), "queue invented unmeasured duration")


def empty_queue_surface(nodes, values):
    expected = {"playlist." + name for name in (*CONTROLS, *TEXTS, "list")}
    require({name for name in nodes if name.startswith("playlist.")} == expected,
            "empty queue UIA inventory")
    require(tuple(values[str(key)] for key in (210, 211, 212, 214, 215, 219, 223)) == (1, 0, 0, 0, 0, 0, 0),
            "empty queue started or has unexpected entries")
    require(nodes["playlist.library-selection"].get("name") ==
            "Выбрано в библиотеке: 2. Для изменения выбора вернитесь к моей музыке.",
            "empty queue lost the two selected library sources")
    for name in CONTROLS:
        node = nodes["playlist." + name]
        require(node.get("control_type") == (50002 if name == "shuffle" else 50000)
                and node.get("enabled") is (name in ("back", "repeat", "insert", "append"))
                and node.get("offscreen") is False and 10000 in node.get("patterns", []),
                "empty queue control authority differs: " + name)
    require(nodes["playlist.insert"].get("name") == "Играть следующими"
            and nodes["playlist.append"].get("name") == "Добавить в конец"
            and nodes["playlist.list"].get("selection_required") is False
            and nodes["playlist.list"].get("selection") == [], "empty queue commands or selection")



def hidden_queue_states(by_step):
    paused = by_step["queue-wide"]["values"]
    for step in ("queue-closed", "reopened"):
        values = by_step[step]["values"]
        require(tuple(values[str(key)] for key in (212, 214, 215, 223))
                == (44, 43, 3, paused["223"]), "Back/reopen stopped or reset the paused queue")
    hidden = by_step["playing-hidden"]["values"]
    require((hidden["210"], hidden["212"], hidden["214"], hidden["215"])
            == (0, 44, 43, 2) and hidden["223"] > paused["223"],
            "hidden queue did not keep its current source and advance")
    previous = hidden["223"]
    for step in ("hidden-actions", "legacy-opened", "legacy-refreshed", "legacy-returned", "hidden-returned"):
        values = by_step[step]["values"]
        require(tuple(values[str(key)] for key in (210, 212, 214, 215, 216, 217))
                == (0, 44, 43, 2, 1, 1) and values["223"] >= previous,
                "read-only legacy navigation replaced/stopped the live queue: " + step)
        previous = values["223"]
    require(previous > hidden["223"], "hidden legacy refresh did not retain a progressing player")
    returned = by_step["playing-returned"]["values"]
    require((returned["210"], returned["212"], returned["214"], returned["215"])
            == (1, 44, 43, 2) and returned["223"] >= previous,
            "reopening restarted or paused the active queue")


def legacy_snapshot(row, nodes):
    expected = (1, 0, 2, 0, 2, 0, 0, 2, 1, 0, 0, 0, 0)
    require(row.get("legacy_values") == dict(zip(map(str, LEGACY_METRICS), expected)),
            "queue legacy refresh did not complete a real read-only snapshot")
    for identity in ("library.preserved.refresh", "library.preserved.back"):
        node = nodes.get(identity, {})
        require(node.get("enabled") is True and node.get("offscreen") is False
                and node.get("control_type") == 50000 and 10000 in node.get("patterns", []),
                "queue legacy controls are unavailable")
    require(not any(key.startswith("playlist.") for key in nodes)
            and "library.preserved.list" in nodes, "legacy snapshot did not own the visible surface")


def legacy_files(files, commit, inputs):
    migrated = parse_json(files[legacy_fixture.FIXTURE_NAME])
    require(migrated.get("schema") == "pianino.legacy-recovery.fixture.v1"
            and migrated.get("commit") == commit and migrated.get("passed") is True
            and migrated.get("synthetic_files") is True and migrated.get("real_migration_commands") == 6
            and migrated.get("companion_sha256") == inputs.get("worker_sha256")
            and migrated.get("real_user_profile") is False and migrated.get("profile_activated") is False,
            "queue legacy metadata was not prepared by its bound synthetic migration")
    for name in LEGACY_FILES:
        require(files["legacy-before-" + name] == files["legacy-after-" + name],
                "read-only legacy refresh rewrote preserved metadata")
    native = files["legacy-before-native.manifest"]
    archive = files["legacy-before-" + legacy_fixture.ARCHIVE]
    mapping = files["legacy-before-migration-map.v1"]
    legacy_fixture.preservation(archive)
    require(digest(native) == migrated.get("native_sha256")
            and digest(archive) == migrated.get("preservation_sha256")
            and ("map.sha256=" + digest(mapping) + "\n").encode() in native
            and ("preservation.sha256=" + digest(archive) + "; bytes=" + str(len(archive)) + ";").encode() in native,
            "queue preserved archive/map differ from their real native seal")


def window_close(report, by_step, files, owner):
    closing = report.get("window_close", {})
    before, after = (queue_file(files[name]) for name in ("queue-before-close.pnq", "queue-window-closed.pnq"))
    values = closing.get("values", {})
    require(set(closing) == {"pid", "hwnd", "message", "wp", "lp", "command", "values", "after_hide_ms", "elapsed_ms"}
            and (closing["pid"], closing["hwnd"], closing["message"], closing["wp"], closing["lp"])
                == (owner["pid"], owner["hwnd"], 0x10, 0, 0)
            and closing["command"] == by_step["closing-hidden"]["command"]
            and type(closing["after_hide_ms"]) is int and 0 <= closing["after_hide_ms"] < 14000
            and type(closing["elapsed_ms"]) is int and 0 <= closing["elapsed_ms"] <= 10000,
            "queue window close owner/action or pre-autosave boundary differs")
    require(set(values) == {str(key) for key in METRICS} and all(type(v) is int for v in values.values())
            and tuple(values[str(key)] for key in (210, 211, 212, 214, 215, 216, 217, 219))
                == (0, 2, 44, 44, 2, 1, 1, 0), "WM_CLOSE did not target the actual hidden playing queue")
    require(before["current"] == 44 and before["position"] > 0 and before["repeat"] == before["shuffle"] == 1
            and values["223"] >= by_step["closing-hidden"]["values"]["223"]
            and before["position"] < values["223"] <= after["position"]
            <= values["223"] + RATE * (closing["elapsed_ms"] + 150) // 1000
            and after == dict(before, position=after["position"]),
            "successful WM_CLOSE failed to persist the live cursor or changed queue preferences")


def preserved(before, after):
    require(re.fullmatch(r"[0-9a-f]{64}", before.get("project_sha256", ""))
            and after.get("project_sha256") == before["project_sha256"]
            and after.get("document_metrics") == before.get("document_metrics"), "queue replaced/edited Studio source")
    for key in (0, 43, 70, 286, 315, 316, 979, 981):
        require(after["values"][str(key)] == before["values"][str(key)], "queue changed Studio metric: " + str(key))


def command_contract(commands):
    actual = [(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
              for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(actual == list(ACTIONS), "queue ordinary action sequence differs")
    for row in commands:
        request = row["request"]
        op = request["op"]
        if op in ("invoke", "select", "add-selection", "toggle"):
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0,
                    "queue action payload differs")
        elif op == "snapshot":
            require(request == dict(op="snapshot"), "queue snapshot payload differs")
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", row["label"])
            require(match is not None and match[1] in STEPS and int(match[2]) < 20,
                    "queue snapshot read bound")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int
                    and request[key] > 0 for key in ("pid", "hwnd")), "queue bind payload differs")
        elif op == "keep":
            require(set(request) == {"op", "id", "key"}, "queue retained capture payload differs")
        elif op in ("retained-select", "retained-invoke"):
            require(set(request) == {"op", "key"}, "queue retained action payload differs")
        elif op == "quit":
            require(request == dict(op="quit"), "queue client shutdown payload differs")
        if request["op"] in ("retained-select", "retained-invoke", "keep"):
            require(request.get("key") == "old-queue-row", "queue retained request rebound")


def capture_pixels(raw, capture, size):
    _, _, rgb = png_pixels(raw, size)
    colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    require(capture.get("colors") == len(colors) and len(colors) >= 8
            and sum(count for color, count in colors.items() if max(color) > 150) >= 100,
            "queue capture is blank or its pixel content differs")


def observation_order(rows, commands):
    require([row.get("step") for row in rows] == list(STEPS), "queue observation sequence")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "queue reused/reordered observation")
        command = commands[ordinal - 1]
        require(command["request"]["op"] == "snapshot" and command["label"].startswith(step + "-snapshot-"),
                "queue observation rebound to another read")
        actions = [entry["label"] for entry in commands[:ordinal - 1] if entry["request"]["op"] != "snapshot"]
        require(actions and actions[-1] == BOUNDARIES[step], "queue observation crossed its action boundary: " + step)
        previous = ordinal
    return {row["step"]: row for row in rows}


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and report.get("tree") == source_tree(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == []
            and "failure" not in report and all(report.get(key) is False for key in FLAGS)
            and report.get("fixture_clocked_output") is True and report.get("synthetic_bank") is True
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 180000,
            "queue execution/scope/bound")
    require(report.get("source_files") == source_binding(commit), "queue exact source binding")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "queue retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == queue_variant_bytes()
            and files["corrupt.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "queue changed source/library/profile")
    library_seed(files["library-before.pnlib"])
    saved = saved_queues(files)
    inputs = parse_json(files["focused-inputs.json"])
    require(report.get("queue_fixture") == dict(variant_seconds=VARIANT_SECONDS,
                variant_sha256=VARIANT_SHA256, original_nine_attacks=True), "queue long synthetic fixture binding")
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE,
            "queue executable/input binding")
    require(inputs.get("midi_sha256") == digest(fixture_bytes())
            and inputs.get("variant_midi_sha256") == digest(variant_bytes()),
            "queue shared inputs no longer bind the original variant used for the local extension")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked_binary(root.parent / "bin", "pianino-profile.exe", inputs, "worker")
    checked(root.parent / "bin", dict(file="piano.bin", sha256=BANK_SHA256, bytes=3984))
    legacy_files(files, commit, inputs)
    owners = report.get("processes", [])
    require(len(owners) == 1 and owners[0].get("label") == "playlist", "queue isolated process")
    owner = owners[0]
    require(type(owner.get("pid")) is int and owner["pid"] > 0 and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and report.get("process_exits") == [dict(label="playlist", pid=owner["pid"], code=0)], "queue owned clean exit")
    args = owner.get("args")
    require(isinstance(args, list) and len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).name == "pianino-neon.exe", "queue ordinary launch")
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == 1 and all(attempts[0].get(key) == owner.get(key) for key in ("label", "pid", "args"))
            and attempts[0].get("ci_bank_fixture") == CI_BANK_FIXTURE, "queue launch attempt binding")
    for stream in ("stdout", "stderr"):
        name = "playlist-" + stream + ".log"
        require(attempts[0].get(stream) == name and (root / name).is_file()
                and (root / name).stat().st_size <= 4*1024*1024, "queue startup log")
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies, commands = [parse_json(line) for line in raw], report["commands"]
    require(len(replies) == len(commands) + 1 and replies[0] == report.get("client") == dict(
        ready=True, apartment="MTA", api="System.Windows.Automation") and report.get("client_exit") == 0,
        "queue real UIA transcript")
    command_contract(commands)
    snapshots, labels, bound, retained = {}, set(), False, None
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = row["label"], row["request"]
        require(label not in labels and row.get("ordinal") == ordinal and row.get("response_bytes") == len(line)
                and row.get("response_sha256") == digest(line), "queue raw command identity")
        labels.add(label)
        op, result = request["op"], reply.get("result")
        if op == "snapshot" and reply.get("ok") is False:
            require(reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and reply.get("hresult") == -2147220991, "queue unrelated snapshot failure")
            continue
        if op in ("retained-select", "retained-invoke"):
            require(bound and retained is not None and reply.get("ok") is False
                    and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and reply.get("hresult") == -2147220991, "queue stale prior-visit row accepted")
            continue
        require(reply.get("ok") is True, "queue native operation failed")
        if op == "bind":
            require(not bound and request.get("pid") == result.get("process_id") == owner["pid"]
                    and request.get("hwnd") == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "queue UIA owner binding")
            bound = True
        elif op == "snapshot":
            require(bound, "queue unbound snapshot")
            snapshots[ordinal] = tree(result, owner["pid"])
        elif op == "keep":
            require(bound and result.get("automation_id") == "playlist.song.44" and result.get("process_id") == owner["pid"]
                    and result.get("retained_selection_item") is True and result.get("retained_invoke") is True,
                    "queue retained actual row patterns")
            retained = result
        else:
            require(bound and result is True, "queue action result")
    rows = report.get("observations", [])
    by_step = observation_order(rows, commands)
    for row in rows:
        require(row.get("command") in snapshots and row.get("process") == "playlist"
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"], "queue observation owner")
        require(set(row.get("values", {})) == {str(key) for key in METRICS}
                and all(type(value) is int for value in row["values"].values()), "queue metric inventory")
        require(set(row.get("legacy_values", {})) == {str(key) for key in LEGACY_METRICS}
                and all(type(value) is int for value in row["legacy_values"].values()), "queue legacy metric inventory")
        geometry(snapshots[row["command"]], row["size"])
        require(row["values"]["43"] == row["values"]["981"] == 0 and row.get("game_open") == 0,
                "queue opened audition/practice/game")
    before = by_step["playlist-studio"]
    require(before["values"]["0"] == before["values"]["979"] == 0 and before["values"]["286"] == 43
            and before["values"]["70"] == 9 and before["values"]["316"] > 0, "queue starting Studio source")
    for row in rows[3:]:
        preserved(before, row)
    require(snapshots[by_step["library-two"]["command"]]["library.list"]["selection"] == ["library.song.43", "library.song.44"],
            "queue ordinary multi-selection missing")
    require(snapshots[by_step["hidden-returned"]["command"]]["library.list"]["selection"] == ["library.song.44"],
            "legacy rebuild did not expose the actual current library selection")
    expected = {
        "queue-appended": (0, 43, 0, 0, 0, False), "queue-duplicate": (0, 43, 0, 0, 0, False),
        "queue-ready": (0, 43, 0, 0, 0, False), "selected-second": (0, 44, 0, 0, 0, False),
        "selected-first": (0, 43, 0, 0, 0, False), "playing-first": (43, 43, 2, 0, 0, False),
        "paused-second": (44, 43, 3, 0, 0, False), "speed-up": (44, 43, 3, 0, 0, True),
        "repeat-one": (44, 43, 3, 1, 0, True), "saved-options": (44, 43, 3, 1, 1, True),
        "queue-wide": (44, 43, 3, 1, 1, True), "reopened": (44, 43, 3, 1, 1, True),
        "reselected": (44, 43, 3, 1, 1, True), "stale-refused": (44, 43, 3, 1, 1, True),
        "queue-compact": (44, 43, 3, 1, 1, True),
        "resumed-second": (44, 43, 2, 1, 1, True), "playing-returned": (44, 43, 2, 1, 1, True),
        "paused-return": (44, 43, 3, 1, 1, True), "stopped": (44, 43, 4, 1, 1, True),
        "closing-ready": (44, 44, 0, 1, 1, True), "closing-playing": (44, 44, 2, 1, 1, True),
    }
    empty_queue_surface(snapshots[by_step["queue-empty"]["command"]], by_step["queue-empty"]["values"])
    for step, (current, selected, phase, repeat, shuffle, fast) in expected.items():
        row = by_step[step]
        values = row["values"]
        require(tuple(values[str(key)] for key in (212, 214, 215, 216, 217)) == (current, selected, phase, repeat, shuffle),
                "queue observed state: " + step)
        queue_surface(snapshots[row["command"]], values, fast=fast,
                      selection=1 if step in ("playing-returned", "paused-return", "stopped",
                          "closing-ready", "closing-playing") else 2)
        require((values["223"] == 0) if current == 0 or step in ("stopped", "closing-ready") else values["223"] > 0,
                "queue selection/start/Stop position: " + step)
    for step in ("saved-options", "queue-wide", "reopened", "reselected", "stale-refused", "queue-compact"):
        require(by_step[step]["values"]["223"] == saved["position"], "queue paused/saved position drift: " + step)
    hidden_queue_states(by_step)
    for step in ("legacy-opened", "legacy-refreshed"):
        legacy_snapshot(by_step[step], snapshots[by_step[step]["command"]])
    for step in ("queue-closed", "playing-hidden", "hidden-actions", "legacy-opened", "legacy-refreshed",
                 "legacy-returned", "hidden-returned", "final-library", "final-studio", "closing-library", "closing-hidden"):
        require(by_step[step]["values"]["210"] == 0 and not any(
            key.startswith("playlist.") for key in snapshots[by_step[step]["command"]]), "closed queue provider survived")
    window_close(report, by_step, files, owner)
    captures = report.get("captures", [])
    require({row.get("file") for row in captures} == set(CAPTURES) and len(captures) == len(CAPTURES), "queue capture inventory")
    for capture in captures:
        step, size = CAPTURES[capture["file"]]
        observed = by_step[step]
        require(capture.get("step") == step and capture.get("command") == observed["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == owner["hwnd"]
                and capture.get("dpi") == 96 and tuple(observed["size"]) == size
                and (capture.get("width"), capture.get("height")) == size
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "queue capture owner/geometry")
        capture_pixels(checked(root, capture), capture, size)
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        selected_without_start=True, automatic_transition_preserved_selection=True,
        library_selection_add_without_start=True, duplicate_append_retained_exact_queue=True,
        queue_preferences_saved_and_reopened=True, stale_prior_visit_refused=True,
        hidden_legacy_refresh_preserved_player=True, live_window_close_cursor_saved=True,
        studio_preserved=True, captures=len(captures), native_manual_narrator=False,
        physical_audio=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.folder, args.commit)
    encoded = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")


if __name__ == "__main__":
    main()
