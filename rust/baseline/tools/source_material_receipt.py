"""Independent retained-byte E07 exact-source and Sound-return readback.

Only local one/two-note exercises are constructed. No provider request, music
corpus, native executable or audio device is used by this reader. Synthetic
reader controls are separate from a retained Windows producer run.
"""
import argparse
import base64
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess
import zlib

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_pixels
from document_export_receipt import STAMP, current, source_binding as export_sources
from metadata_details_receipt import decode_index
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, SCHEMA as INPUT_SCHEMA, variant_bytes
from r2_personal_assist_receipt import FLAGS, ROOT, checked_binary, digest, source_tree
from score_fragment_receipt import button, owned_surface, stale_refusal
from search_rehearsal_receipt import refused_open

SCHEMA = "pianino.e07-source-material.native.v1"
COPIES = ("txt", "autoplay", "html")
PROCESSES = (*COPIES, "sound")
SOURCE_NAMES = dict(zip(PROCESSES, ("local-source.txt", "local-source.autoplay", "local-embedded.pianino", "local-streams.autoplay")))
TITLES = {name: "E07 local " + name + " exercise" for name in PROCESSES}
OUTPUTS = dict(zip(PROCESSES, ("export-source.txt", "export-source.autoplay", "export-source.html", "unused-sound.wav")))
KINDS = dict(txt="TXT", autoplay=".autoplay", html="HTML", sound=".autoplay")
FORMAT_IDS = dict(txt="source-txt", autoplay="source-autoplay", html="source-html")
LABELS = dict(txt="Точная копия исходного TXT", autoplay="Точная копия исходных нот .autoplay",
              html="Точная копия исходной страницы HTML")
LEGACY = "Version: 3.0\r\nDELAYS\r\n0\r\nCUSTOM NOTES\r\n0\r\nSPEEDS\r\n120\r\n60\r\nNOTES\r\n1\r\nt\r\n"
HTML = b'<!doctype html>\r\n<html><body><h1>Local one-note exercise</h1><div id="sheet-content"><p>t</p></div></body></html>\r\n'
URL = "https://virtualpiano.net/music-sheet/local-one-note/"
EXISTS_REFUSAL = "Этот файл уже существует."
CAPTURES = {name + "-" + state + "-880x520.png": name + "-" + state
            for name in COPIES for state in ("selected", "preview", "existing-refused")}
CAPTURES.update({"sound-" + state + "-880x520.png": "sound-" + state for state in ("selected", "opened", "returned")})
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
    *(SOURCE_NAMES[name] for name in PROCESSES), *("after-" + SOURCE_NAMES[name] for name in PROCESSES),
    *(name + "-library-" + state + ".pnlib" for name in PROCESSES for state in ("before", "after")),
    *(OUTPUTS[name] for name in COPIES))


def document(notes="t"):
    return dict(Format="3.2", Notes=notes, NormalDelayMs=200, FastDelayMs=100, SingleKeyHoldMs=25,
        ChordInternalDelayMs=8, MaxNotesPerBurst=5, BurstGapMs=15, Delays=[], Mappings=[],
        TimingReferenceNormalMs=200, TimedNotes=[], MidiEvents=[], DurationMs=0,
        MusicWorkspace=None, ExecutionProfile=None, MajesticSustain=None)


def json_document(body):
    return ("Version: 3.2\r\n" + json.dumps(body, ensure_ascii=False, separators=(",", ":")) + "\r\n").encode("utf-8")


def fixtures():
    """Deterministic fixture codecs, including one complete PNPROJ01 NOTE.

    The workspace uses one stored DEFLATE block so gzip bytes do not depend
    on the host zlib version. Both streams contain only a basic exercise.
    """
    html = document()
    html["PianinoCatalogSource"] = dict(Version=1, Provider="virtual-piano", Url=URL,
        Sha256=digest(HTML), Data=base64.b64encode(HTML).decode("ascii"))
    source, name = json_document(html), b"local-html.autoplay"
    payload = b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), 0) + sha256(source).digest() + name + source
    embedded = payload + sha256(payload).digest()
    sound = document("tu")
    sound["TimedNotes"] = [dict(StartMs=0, DurationMs=100, MidiNoteNumber=60, Velocity=64, Character="t"),
                           dict(StartMs=200, DurationMs=100, MidiNoteNumber=64, Velocity=72, Character="u")]
    sound["DurationMs"] = 500
    sound["MidiEvents"] = [dict(TimeMs=0, Status=144, Data1=60, Data2=64, TrackIndex=0),
                           dict(TimeMs=100, Status=128, Data1=60, Data2=0, TrackIndex=0)]
    records = ((0., 146, 62, 68, 2), (125., 130, 62, 0, 2), (250., 146, 64, 72, 2), (375., 130, 64, 0, 2))
    raw = b"MSW1" + struct.pack("<I", len(records)) + b"".join(struct.pack("<dBBBi", *row) for row in records)
    packed = b"\x1f\x8b\x08\x00" + bytes(4) + b"\x00\x03\x01" + struct.pack("<HH", len(raw), 65535-len(raw)) + raw
    packed += struct.pack("<II", zlib.crc32(raw), len(raw))
    sound["MusicWorkspace"] = dict(Version=1, SourceData=base64.b64encode(packed).decode("ascii"), SourceDurationMs=500,
        PositionMs=0, RangeStartMs=0, RangeEndMs=500, RepeatRange=False,
        Tracks=[dict(Id=2, Name="Local exercise", Program=0, Enabled=True, OctaveOffset=0)], Bookmarks=[])
    return dict(txt=b"\xff\xfe" + LEGACY.encode("utf-16-le"), autoplay=LEGACY.encode("utf-8"),
                html=embedded, sound=json_document(sound))


def source_binding(commit):
    rows = export_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in ("source_material_window.py", "source_material_receipt.py",
        "test_source_material_receipt.py", "browser_window.py", "midi_output_receipt.py", "accessibility_receipt.py")]
    names += ["rust/crates/neon/src/" + name for name in ("export_plan/source.rs", "export_plan/tests/source_material.rs",
        "catalog_project.rs", "catalog_project/archive.rs", "catalog_project/codec.rs", "catalog_project/virtual_piano.rs",
        "catalog_virtual_fetch.rs", "catalog_virtual_fetch/html.rs", "catalog_virtual_fetch/page.rs", "catalog_virtual_fetch/entities.rs",
        "notes/archive.rs", "canvas/archive.rs",
        "win/sound.rs", "win/accessibility/sound.rs", "win/accessibility/source_archive_tests.rs",
        "win/accessibility/source_archive/material_tests.rs")]
    names += ["rust/crates/midi/src/" + name for name in ("legacy.rs", "legacy/text.rs", "legacy/json.rs", "legacy/json/reader.rs",
        "legacy/json/settings.rs", "legacy/json/source.rs")]
    for name in names:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT), "uncommitted E07 proof source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def library_item(nodes, name):
    row = nodes.get("library.song.43", {})
    require(row.get("name") == TITLES[name] and row.get("control_type") == 50007
            and row.get("focusable") is True and row.get("enabled") is True and row.get("offscreen") is False
            and all(pattern in row.get("patterns", []) for pattern in (10000, 10010, 10017))
            and row.get("parent") == row.get("selection_container") == "library.list", "E07 wrong local library source")


def export_surface(nodes, name):
    stamped = [STAMP.fullmatch(key) for key in nodes if key.startswith("export.") and ":visit:" in key]
    require(stamped and all(stamped) and len({(match[2], match[3]) for match in stamped}) == 1, "E07 mixed/missing export visit/revision")
    expected = {"export.format." + FORMAT_IDS[name]} | {"export.version." + version for version in ("original", "working", "adapted")}
    expected |= {"export." + control for control in ("destination", "preview", "acknowledge", "save", "cancel")}
    prefixes = {match[1] for match in stamped}
    require(expected <= prefixes and all(key in expected or re.fullmatch(r"export.details.page.[0-9]+", key) for key in prefixes)
            and not any(key.startswith("export.replace") for key in nodes), "E07 context exposed another format or replacement")
    require(not any(key.startswith("source.archive.") or key in ("workspace.more", "studio.play", "home.music") for key in nodes),
            "E07 export exposes a covered source/workspace action")
    return int(stamped[0][2]), int(stamped[0][3])


def context(nodes, name):
    export_surface(nodes, name)
    current(nodes, "export.format." + FORMAT_IDS[name])
    selected = nodes[current(nodes, "export.version.original")]
    require(selected.get("name", "").endswith(" · выбран"), "E07 context did not select original version")
    current(nodes, "export.version.working", False)
    current(nodes, "export.version.adapted", False)
    current(nodes, "export.destination")
    current(nodes, "export.cancel")


def prepared(nodes, name, acknowledged=False):
    context(nodes, name)
    current(nodes, "export.preview")
    current(nodes, "export.save", acknowledged)
    ack = nodes[current(nodes, "export.acknowledge")]
    require(ack.get("name", "").startswith("✓ ") is acknowledged, "E07 acknowledgement state differs")
    lines = [row.get("name", "") for key, row in nodes.items() if re.fullmatch(r"export.composition.[0-9]+.[0-9]+", key)]
    require(lines and lines[0] == LABELS[name] + " · исходная версия", "E07 preview is not the selected exact original material")
    require(nodes.get("export.composition.page", {}).get("name", "").startswith("Состав и ограничения · страница 1 из "),
            "E07 actual composition page missing")


def saved(nodes, name):
    context(nodes, name)
    require(nodes.get("screen.status", {}).get("name", "").startswith("Сохранено:"), "E07 Save did not finish visibly")
    current(nodes, "export.save", False)
    current(nodes, "export.acknowledge", False)


def refused(nodes, name):
    context(nodes, name)
    require(nodes.get("screen.status", {}).get("name", "").startswith(EXISTS_REFUSAL), "E07 wrong existing-target refusal")
    current(nodes, "export.save", False)
    current(nodes, "export.acknowledge", False)
    current(nodes, "export.preview")


def material_menu(nodes, name):
    button(nodes, "source.archive.exact-source")
    require(nodes["source.archive.exact-source"].get("name") == LABELS[name], "E07 wrong material export entry")
    button(nodes, "source.archive.save-stream", False)
    button(nodes, "source.archive.project")
    button(nodes, "source.archive.material")
    button(nodes, "source.archive.back")
    require("source.archive.summary" not in nodes and not any(key.startswith("export.") for key in nodes), "E07 did not restore material menu")


def archive(nodes, name, selected=1, cursor=0, focused=None):
    for key in ("document", "workspace", "material", "sound", "back"):
        button(nodes, "source.archive." + key)
    require(nodes["source.archive.document"].get("selected") is (selected == 0)
            and nodes["source.archive.workspace"].get("selected") is (selected == 1), "E07 selected the wrong source stream")
    require(nodes.get("source.archive.material-kind", {}).get("name") ==
            f"Исходный материал: {KINDS[name]}. Правки клавишной партии не меняют эти события.", "E07 source material kind differs")
    require(not any(key.startswith("export.") or key.startswith("sound.") for key in nodes), "E07 source has another active owner")
    details = [nodes.get(f"source.archive.event.{index}", {}).get("name") for index in range(3)]
    summary = nodes.get("source.archive.summary", {}).get("name")
    if name == "sound":
        count = 4 if selected == 1 else 2
        require(summary == f"Сообщений: {count}   ·   Нажатий: {count//2}   ·   Дорожек: 1   ·   Каналов: 1", "E07 stream summary differs")
        title = "Отпускание ноты" if cursor % 2 else "Нажатие ноты"
        require(details == [f"Событие {cursor+1} / {count}   ·   {title}",
            f"Позиция: {cursor*125 if selected == 1 else cursor*100:.3f} мс   ·   Дорожка {3 if selected == 1 else 1}",
            f"Порт: не сохранён в документе   ·   Канал: {3 if selected == 1 else 1}"], "E07 selected event/time/channel changed")
        button(nodes, "source.archive.previous", cursor > 0)
        button(nodes, "source.archive.next", cursor + 1 < count)
        button(nodes, "source.archive.listen")
    else:
        require(summary == "Сообщений: 0   ·   Нажатий: 0   ·   Дорожек: 0   ·   Каналов: 0"
                and details == ["В документе нет выбранного потока", "Выберите другой источник событий.", "Порт: —   ·   Канал: —"],
                "E07 absent stream is missing/empty instead of a valid source view")
        for key in ("previous", "next", "listen"): button(nodes, "source.archive." + key, False)
    if focused is not None:
        require(nodes["source.archive." + focused].get("focused") is True, "E07 did not preserve source focus")
    return dict(selected=selected, summary=summary, detail=details,
                focused=[key for key, row in nodes.items() if key.startswith("source.archive.") and row.get("focused") is True])


def sound_surface(nodes):
    for key in ("cancel", "output", "apply", "source", "export"): button(nodes, "sound." + key)
    require(not any(key.startswith("source.archive.") or key.startswith("export.") or key == "studio.play" for key in nodes),
            "E07 Sound exposes a covered source action")


def action_plan():
    actions = []
    for name in PROCESSES:
        base = (("bind", "bind", None), ("open-library", "invoke", "home.music"), ("open-song", "invoke", "library.song.43"),
            ("more", "invoke", "workspace.more"), ("source", "invoke", "studio.source"), ("events", "invoke", "source.action.midi-events"),
            ("workspace", "invoke", "source.archive.workspace"))
        actions += [(name + "-" + label, op, identity) for label, op, identity in base]
        if name == "sound":
            tail = (("next", "invoke", "source.archive.next"), ("focus", "focus", "source.archive.next"),
                ("keep-next", "keep", "source.archive.next"), ("open", "invoke", "source.archive.sound"),
                ("stale-next", "retained-invoke", None), ("cancel", "invoke", "sound.cancel"),
                ("fresh-next", "invoke", "source.archive.next"))
        else:
            tail = (("material", "invoke", "source.archive.material"), ("open-exact", "invoke", "source.archive.exact-source"),
                ("destination", "invoke", "export.destination"), ("preview", "invoke", "export.preview"),
                ("disabled-unack", "invoke", "export.save"), ("ack", "invoke", "export.acknowledge"),
                ("keep-save", "keep", "export.save"), ("save", "invoke", "export.save"), ("cancel", "invoke", "export.cancel"),
                ("open-existing", "invoke", "source.archive.exact-source"), ("destination-existing", "invoke", "export.destination"),
                ("preview-existing", "invoke", "export.preview"), ("disabled-existing", "invoke", "export.save"),
                ("stale-save", "retained-invoke", None), ("cancel-existing", "invoke", "export.cancel"),
                ("back-events", "invoke", "source.archive.material"))
        actions += [(name + "-" + label, op, identity) for label, op, identity in tail]
    return tuple(actions + [("client_quit", "quit", None)])


ACTIONS = action_plan()
BOUNDARIES = {}
for _name in PROCESSES:
    BOUNDARIES.update({_name + "-" + state: _name + "-" + action for state, action in (
        ("home", "bind"), ("library", "open-library"), ("studio", "open-song"), ("source-ready", "source"), ("archive", "events"))})
    if _name in COPIES:
        BOUNDARIES.update({_name + "-" + state: _name + "-" + action for state, action in (
            ("selected", "workspace"), ("menu", "material"), ("context", "open-exact"), ("preview", "preview"),
            ("unack-refused", "disabled-unack"), ("ready", "ack"), ("saved", "save"), ("restored-menu", "cancel"),
            ("existing-refused", "preview-existing"), ("existing-save-refused", "disabled-existing"),
            ("old-save-refused", "stale-save"), ("returned-menu", "cancel-existing"), ("returned", "back-events"))})
BOUNDARIES.update({"sound-" + state: "sound-" + action for state, action in (
    ("workspace-selected", "workspace"), ("next-selected", "next"), ("selected", "focus"), ("opened", "open"),
    ("old-next-refused", "stale-next"), ("returned", "cancel"), ("progressed", "fresh-next"))})


def command_contract(commands):
    require(isinstance(commands, list) and 150 <= len(commands) <= 1600, "E07 UIA command budget")
    actions = [row for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(len(actions) == len(ACTIONS), "E07 action count")
    for row, (label, op, prefix) in zip(actions, ACTIONS):
        request = row.get("request", {})
        require(row.get("label") == label and request.get("op") == op, "E07 action order differs")
        if op in ("invoke", "focus"):
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0, "E07 normalized UIA action payload")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0 for key in ("pid", "hwnd")),
                    "E07 bind payload")
        elif op in ("keep", "retained-invoke"):
            key = "sound-old-next" if label.startswith("sound-") else label.split("-", 1)[0] + "-old-save"
            require(request.get("key") == key and set(request) == ({"op", "id", "key"} if op == "keep" else {"op", "key"}), "E07 retained provider payload")
        else:
            require(request == dict(op="quit"), "E07 unexpected UIA operation")
        if prefix is not None:
            match = STAMP.fullmatch(request.get("id", ""))
            require((match is not None and match[1] == prefix) if prefix.startswith("export.") else request.get("id") == prefix, "E07 action identity differs")
    before = {label + "-before" for label, op, _ in ACTIONS if op not in ("bind", "quit")}
    for row in commands:
        if row["request"]["op"] == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", row["label"])
            require(row["request"] == dict(op="snapshot") and match and match[1] in before | BOUNDARIES.keys()
                    and int(match[2]) < 20, "E07 snapshot scope/bound")


def transcript(root, report, owners):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(replies) == len(commands)+1 and report.get("client") == replies[0] == ready and report.get("client_exit") == 0,
            "E07 actual UIA transcript framing")
    bound, snapshots, labels, retained = None, {}, set(), {}
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels and row.get("response_bytes") == len(line)
                and row.get("response_sha256") == digest(line), "E07 exact UIA response bytes/order")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        op = request["op"]
        if op == "bind":
            bound = owners[row["label"].removesuffix("-bind")]
            require(reply.get("ok") is True and request["pid"] == result.get("process_id") == bound["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == bound["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "E07 process/HWND bind differs")
        elif op == "snapshot":
            require(bound is not None, "E07 unbound snapshot")
            if reply.get("ok") is False:
                stale_refusal(reply)
                continue
            require(reply.get("ok") is True, "E07 snapshot failed")
            nodes = tree(result, bound["pid"])
            owned_surface(nodes, bound)
            geometry(nodes, (880, 520))
            if any(key.startswith("export.format.") for key in nodes): export_surface(nodes, bound["label"])
            snapshots[ordinal] = nodes, bound["label"]
        elif op == "quit":
            require(reply.get("ok") is True and result is True, "E07 client termination")
        else:
            require(ordinal-1 in snapshots and commands[ordinal-2]["label"].startswith(row["label"] + "-before-snapshot-"),
                    "E07 action lacks a fresh actual UIA read")
            nodes, name = snapshots[ordinal-1]
            require(bound is not None and name == bound["label"], "E07 cross-process action")
            if op == "retained-invoke":
                old = retained.get(request["key"])
                require(old is not None and old[0] == name, "E07 retained action has no current process owner")
                if name == "sound":
                    sound_surface(nodes)
                    require(old[1] == "source.archive.next", "E07 wrong covered source provider")
                else:
                    latest = current(nodes, "export.save", False)
                    require(int(STAMP.fullmatch(old[1])[2]) < int(STAMP.fullmatch(latest)[2]), "E07 stale Save did not cross a closed visit")
                stale_refusal(reply)
                continue
            identity, enabled = request["id"], "-disabled-" not in row["label"]
            if identity.startswith("export."):
                require(current(nodes, STAMP.fullmatch(identity)[1], enabled) == identity, "E07 stale current export identity")
            elif identity == "library.song.43": library_item(nodes, name)
            else: button(nodes, identity, enabled)
            if not enabled:
                refused_open(reply)
            elif op == "keep":
                require(reply.get("ok") is True and result.get("process_id") == bound["pid"]
                        and result.get("automation_id") == identity and result.get("retained_invoke") is True
                        and 10000 in result.get("patterns", []), "E07 retained provider is not the real enabled control")
                retained[request["key"]] = name, identity
            else:
                require(reply.get("ok") is True and result is True, "E07 actual UIA action failed")
    return snapshots


def observations(report, snapshots, owners, files):
    expected = set(BOUNDARIES) | {label + "-before" for label, op, _ in ACTIONS if op not in ("bind", "quit")}
    commands, previous, rows, baseline = report["commands"], 0, {}, {}
    saved_at = {name: next(i for i, row in enumerate(commands, 1) if row["label"] == name + "-save") for name in COPIES}
    source = fixtures()
    for row in report.get("observations", []):
        step, ordinal, name = row.get("step"), row.get("command"), row.get("process")
        require(step in expected and step not in rows and type(ordinal) is int and previous < ordinal <= len(commands)
                and ordinal in snapshots and commands[ordinal-1]["label"].startswith(step + "-snapshot-"), "E07 observation boundary/order")
        nodes, process = snapshots[ordinal]
        require(name == process and row.get("pid") == owners[name]["pid"] and row.get("hwnd") == owners[name]["hwnd"]
                and row.get("kind") == "studio" and row.get("size") == [880, 520], "E07 observation owner/geometry")
        if step in BOUNDARIES:
            prior = [item["label"] for item in commands[:ordinal-1] if item["request"]["op"] != "snapshot"]
            require(prior and prior[-1] == BOUNDARIES[step], "E07 observation crossed another action")
        sound_open = any(key.startswith("sound.") for key in nodes)
        sound_metrics = row.get("sound_metrics", {})
        require(row.get("phase") == "Ready" and row.get("game_open") == 0
                and all(row.get("values", {}).get(str(key)) == 0 for key in (0, 43, 981))
                and set(sound_metrics) == {"80", "85", "87", "88", "90"}
                and all(type(value) is int for value in sound_metrics.values())
                and sound_metrics["80"] == int(sound_open)
                and sound_metrics["85"] in ((0,) if sound_open else (0, 4))
                and all(sound_metrics[key] == 0 for key in ("87", "88", "90")), "E07 started output, a take or Sound export")
        if step == name + "-studio": baseline[name] = row
        if name in baseline:
            original = baseline[name]
            require(row.get("project_sha256") == original.get("project_sha256") and re.fullmatch(r"[0-9a-f]{64}", row["project_sha256"])
                    and row.get("document_metrics") == original.get("document_metrics")
                    and row["values"].get("70") == (2 if name == "sound" else 1) and row["values"].get("286") == 43,
                    "E07 changed the active Book/source/savepoint")
        state = row.get("file_state", {})
        require(state.get("source_sha256") == digest(source[name]) and state.get("library_sha256") == digest(files[name + "-library-before.pnlib"]),
                "E07 modified source/PNlib")
        exists = name in saved_at and ordinal > saved_at[name]
        require(state.get("target") == OUTPUTS[name] and state.get("exists") is exists and state.get("regular") is exists,
                "E07 wrote before Save, omitted output or followed a link")
        if exists:
            raw = files[OUTPUTS[name]]
            require(state.get("bytes") == len(raw) and state.get("sha256") == digest(raw), "E07 published/existing target was changed")
        else:
            require("bytes" not in state and "sha256" not in state, "E07 fabricated absent output bytes")
        rows[step], previous = (row, nodes), ordinal
    require(set(rows) == expected, "E07 missing actual observations")
    for name in PROCESSES:
        button(rows[name + "-home"][1], "home.music")
        library_item(rows[name + "-library"][1], name)
        button(rows[name + "-studio"][1], "workspace.more")
        button(rows[name + "-source-ready"][1], "source.action.midi-events")
        archive(rows[name + "-archive"][1], name, 0)
    for name in COPIES:
        archive(rows[name + "-selected"][1], name)
        archive(rows[name + "-returned"][1], name)
        for step in ("menu", "restored-menu", "returned-menu"): material_menu(rows[name + "-" + step][1], name)
        context(rows[name + "-context"][1], name)
        for step in ("preview", "unack-refused"): prepared(rows[name + "-" + step][1], name)
        prepared(rows[name + "-ready"][1], name, True)
        saved(rows[name + "-saved"][1], name)
        for step in ("existing-refused", "existing-save-refused", "old-save-refused"): refused(rows[name + "-" + step][1], name)
    archive(rows["sound-workspace-selected"][1], "sound")
    archive(rows["sound-next-selected"][1], "sound", cursor=1)
    selected = archive(rows["sound-selected"][1], "sound", cursor=1, focused="next")
    require(selected == archive(rows["sound-returned"][1], "sound", cursor=1, focused="next"), "E07 Sound return changed stream/event/focus")
    for step in ("sound-opened", "sound-old-next-refused"): sound_surface(rows[step][1])
    archive(rows["sound-progressed"][1], "sound", cursor=2, focused="next")
    return rows


def retained_files(files):
    require(set(files) == set(FILES), "E07 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"], "E07 modified unrelated fixture material")
    source = fixtures()
    for name in PROCESSES:
        require(files[SOURCE_NAMES[name]] == files["after-" + SOURCE_NAMES[name]] == source[name], "E07 original material bytes changed")
        before = files[name + "-library-before.pnlib"]
        require(before == files[name + "-library-after.pnlib"], "E07 source visit changed the PNlib")
        index = decode_index(before)
        require(index["portable"] is False and index["rows"][0]["title"] == TITLES[name]
                and PureWindowsPath(index["rows"][0]["path"]).name == SOURCE_NAMES[name]
                and [row["digest"] for row in index["rows"]] == [digest(source[name]), digest(variant_bytes()), digest(CORRUPT_MIDI)],
                "E07 PNlib did not bind the selected local source")
    expected = dict(txt=source["txt"], autoplay=source["autoplay"], html=HTML)
    for name in COPIES:
        require(files[OUTPUTS[name]] == expected[name], "E07 export is not the exact original bytes: " + name)
    return {name: dict(bytes=len(expected[name]), sha256=digest(expected[name])) for name in COPIES}


def captures(root, report, rows):
    require(tuple(row.get("file") for row in report["captures"]) == tuple(CAPTURES), "E07 actual PNG inventory")
    for capture in report["captures"]:
        step = CAPTURES[capture["file"]]
        row = rows[step][0]
        require(capture.get("step") == step and capture.get("command") == row["command"] and capture.get("process") == row["process"]
                and capture.get("pid") == row["pid"] and capture.get("hwnd") == capture.get("capture_hwnd") == row["hwnd"]
                and capture.get("kind") == "studio" and (capture.get("width"), capture.get("height"), capture.get("dpi")) == (880, 520, 96)
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "E07 PNG owner/state differs")
        _, _, pixels = png_pixels(checked(root, capture), (880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(len(colors) == capture.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "E07 blank PNG")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == len(PROCESSES)
            and report.get("cleanup_errors") == [] and "failure" not in report
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 450000
            and all(report.get(key) is False for key in FLAGS) and report.get("fixture_clocked_output") is True
            and report.get("synthetic_bank") is True and report.get("picker_environment_fixture") is True
            and report.get("owned_keys") == [] and report.get("preference_checks") == [], "E07 scope/completion/budget")
    require(report.get("source_files") == source_binding(commit), "E07 exact source closure")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(len(files) == len(report["files"]), "E07 duplicate retained file")
    exports = retained_files(files)
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("schema") == INPUT_SCHEMA and inputs.get("commit") == commit and inputs.get("tree") == source_tree(commit)
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("exe_sha256") == report.get("exe_sha256"), "E07 native input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    require(digest((root.parent / "bin/piano.bin").read_bytes()) == BANK_SHA256, "E07 retained synthetic bank bytes")
    owners = {row["label"]: row for row in report["processes"]}
    require(tuple(owners) == PROCESSES and len(report["processes"]) == len(PROCESSES)
            and len({row["pid"] for row in owners.values()}) == len(PROCESSES), "E07 four isolated process owners")
    require(report.get("process_exits") == [dict(label=name, pid=owners[name]["pid"], code=0) for name in PROCESSES]
            and len(report.get("launch_attempts", [])) == len(PROCESSES), "E07 ordinary clean process exits")
    for launch, name in zip(report["launch_attempts"], PROCESSES):
        owner, args = owners[name], owners[name].get("args")
        require(isinstance(args, list) and len(args) == 6 and args[1:-1] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe" and PureWindowsPath(args[-1]).name == "piano.bin"
                and launch.get("label") == name and launch.get("pid") == owner["pid"] and launch.get("args") == args
                and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE and PureWindowsPath(launch.get("export_target", "")).is_absolute()
                and PureWindowsPath(launch["export_target"]).name == OUTPUTS[name]
                and launch.get("source_sha256") == digest(fixtures()[name]), "E07 source/destination/launch binding")
    snapshots = transcript(root, report, owners)
    rows = observations(report, snapshots, owners, files)
    captures(root, report, rows)
    require(sorted(path.name for path in root.glob("export-*")) == sorted(OUTPUTS[name] for name in COPIES)
            and not (root / OUTPUTS["sound"]).exists(), "E07 unexpected output/publication stage")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True, processes=len(PROCESSES), captures=len(CAPTURES),
        exact_copies=exports, utf16_bom_and_crlf_preserved=True, embedded_html_preserved=True,
        preview_did_not_write=True, acknowledgement_required=True, existing_target_preserved=True,
        closed_visit_save_refused=True, source_and_library_preserved=True, covered_source_action_refused=True,
        sound_return=dict(stream="workspace", event=2, focus="source.archive.next", automatically_played=False),
        picker_environment_fixture=True, synthetic_bank=True, **dict.fromkeys(FLAGS, False))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root, args.commit)
    text = json.dumps(result, ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n"
    if args.output: args.output.write_text(text, encoding="utf-8", newline="\n")
    else: print(text, end="")


if __name__ == "__main__":
    main()
