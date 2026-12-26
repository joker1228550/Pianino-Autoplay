"""Read the ordinary G05 filename search, native Cancel and explicit-save proof.

Only retained bytes are read. No executable, audio output or user library is opened.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from r2_import_receipt import ancestry
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, ROOT, checked_binary, skill_bytes, source_binding as personal_sources, source_tree

SCHEMA = "pianino.vocal-library.native.v2"
TITLE = "Выберите вокальную дорожку"
QUERY = "ГОЛОС"
# Exact existing P09 synthetic.mp3 output through Windows Media Foundation at
# 44.1 kHz. This independent fixture oracle also pins P09's MP3 decode/reopen.
PCM_FRAMES = 7536
NAMES = ("01 Local tone.mp3", "02 Голос B.mp3", "03 Голос C.mp3", "00 Голос A.mp3", "Added Local.mp3")
STEPS = ("home", "library", "studio", "more", "settings", "tracks-initial", "links-keyboard", "links-next",
    "links-last", "links-return", "links-first", "filtered", "selected",
    "filtered-picker", "picker-cancelled", "refreshed", "search-typed", "search-cleared",
    "search-restored", "bound-draft", "bound-saved", "tracks-returned", "add-cancelled",
    "add-draft", "add-saved", "restart-home", "restart-library", "restart-studio", "restart-more", "reopened")
CAPTURES = {"vocal-library-filtered-880x520.png": "refreshed",
            "vocal-library-added-880x520.png": "add-saved",
            "vocal-library-links-880x520.png": "links-last"}
FLAGS = (*PERSONAL_FLAGS, "transport_started", "voice_held", "user_profile_modified", "full_g05_accepted")
METRICS = (129, 130, 131, 132, 133, 138, 139, 140, 141, 142, 145, 147, 149, 153, 154, 155, 156, 157, 158)
LINKED = (43, 100, 103, 105, 106, 107, 108)
DONORS = (100, 101, 102, 103, 104, 105, 106, 107, 108)
ACTIONS = (
    ("vocal-library-bind", "bind", None), ("open-library", "invoke", "home.music"),
    ("open-song", "invoke", "library.song.43"), ("open-more", "invoke", "workspace.more"),
    ("open-settings", "invoke", "studio.performance"),
    ("open-tracks", "invoke", "p09.tracks"), ("focus-links", "focus", "p09.track-choose"),
    ("links-next", "invoke", "p09.track-links-next"), ("links-last", "invoke", "p09.track-links-next"),
    ("links-return", "invoke", "p09.track-links-prev"), ("links-first", "invoke", "p09.track-links-prev"),
    ("keep-search-bind", "keep", "p09.track-use"),
    ("search", "set-value", "p09.track-search"), ("stale-search-bind", "retained-invoke", None),
    ("next-track", "invoke", "p09.track-next"), ("open-filtered-picker", "invoke", "p09.track-choose"),
    ("cancel-filtered-picker", "invoke", "p09.picker.cancel"), ("keep-refresh-bind", "keep", "p09.track-use"),
    ("refresh-catalog", "invoke", "p09.track-refresh"), ("stale-refresh-bind", "retained-invoke", None),
    ("focus-search", "focus", "p09.track-search"), ("restore-search", "set-value", "p09.track-search"),
    ("attach-selected", "invoke", "p09.track-use"), ("save-selected", "invoke", "p09.save-track"),
    ("return-tracks", "invoke", "p09.tracks"), ("add-cancel", "invoke", "p09.track-add"),
    ("add-accept", "invoke", "p09.track-add"), ("save-added", "invoke", "p09.save-track"),
    ("vocal-restart-bind", "bind", None), ("restart-open-library", "invoke", "home.music"),
    ("restart-open-song", "invoke", "library.song.43"), ("restart-open-more", "invoke", "workspace.more"),
    ("restart-open-settings", "invoke", "studio.performance"),
    ("client_quit", "quit", None),
)
RECORD_STAGES = ("before", "search", "refreshed", "draft", "saved", "add-cancel", "add-draft", "added", "reopened")
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
    "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json",
    "library-before.pnlib", "library-after.pnlib", "synthetic.mp3",
    *(f"binding-{stage}.pnv" for stage in RECORD_STAGES),
    *(f"donor-{ident}-{stage}.pnv" for ident in DONORS for stage in ("before", "after")))
EXTRA_SOURCES = tuple("rust/baseline/tools/" + name for name in (
    "vocal_library_window.py", "vocal_library_receipt.py", "test_vocal_library_receipt.py",
    "r2_import_window.py", "r2_import_receipt.py", "r2_settings_receipt.py",
    "accessibility_receipt.py", "appearance_receipt.py", "browser_receipt.py", "browser_window.py",
    "midi_output_receipt.py", "attempt_review_window.py")) + tuple("rust/crates/neon/src/" + name for name in (
    "acapella.rs", "acapella/binding.rs", "acapella/catalog_view.rs", "acapella/catalog_details.rs", "acapella/metadata_writer.rs",
    "canvas/game/acapella.rs", "win.rs", "win/game.rs", "win/game/acapella.rs",
    "win/game/acapella/tracks.rs", "win/game/acapella/picker.rs", "win/accessibility/actions.rs",
    "win/accessibility/scene.rs", "win/accessibility.rs", "win/accessibility/provider.rs", "win/document.rs")) + (
    "rust/fixtures/p09/synthetic.mp3",)


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted G05 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def binding_bytes(ident, song_digest, path, audio):
    encoded = str(path).encode("utf-8")
    body = (b"PNVOCAL1" + struct.pack("<Q", ident) + song_digest + struct.pack("<Q", len(audio))
            + sha256(audio).digest() + struct.pack("<BqBI", 73, -123, 0, len(encoded)) + encoded)
    return body + sha256(body).digest()


def binding(raw):
    require(len(raw) >= 135 and raw[:8] == b"PNVOCAL1" and sha256(raw[:-32]).digest() == raw[-32:],
            "G05 saved binding envelope/checksum")
    length = struct.unpack_from("<I", raw, 98)[0]
    require(0 < length <= 32768 and len(raw) == 134 + length, "G05 binding path length")
    path = PureWindowsPath(raw[102:102+length].decode("utf-8"))
    require(path.is_absolute() and ".." not in path.parts, "G05 absolute local audio path")
    return dict(id=int.from_bytes(raw[8:16], "little"), song=raw[16:48].hex(),
        bytes=int.from_bytes(raw[48:56], "little"), audio=raw[56:88].hex(),
        volume=raw[88], offset=struct.unpack_from("<q", raw, 89)[0], flags=raw[97], path=str(path))


def check_binding(raw, filename, audio):
    value = binding(raw)
    require({key: value[key] for key in ("id", "song", "bytes", "audio", "volume", "offset", "flags")} ==
            dict(id=43, song=digest(fixture_bytes()), bytes=len(audio), audio=digest(audio),
                 volume=73, offset=-123, flags=0), "G05 changed song identity, fingerprint or per-song settings")
    path = PureWindowsPath(value["path"])
    require(path.name == filename and path.parts[-4:-1] == ("work", "profile", "Vocals"),
            "G05 attached an unexpected source")
    return value


def button(nodes, ident, enabled=True):
    row = nodes.get(ident, {})
    require(row.get("control_type") == 50000 and row.get("enabled") is enabled
            and row.get("offscreen") is False and 10000 in row.get("patterns", []),
            "G05 button state: " + ident)


def library_surface(nodes, query, filename, position, count, total):
    field = nodes.get("p09.track-search", {})
    require(field.get("control_type") == 50004 and field.get("value") == query
            and field.get("value_readonly") is False and field.get("focusable") is True
            and field.get("enabled") is True and field.get("offscreen") is False
            and 10002 in field.get("patterns", []), "G05 live editable search/value differs")
    require(nodes.get("p09.track-count", {}).get("name") == f"{position} / {count} · всего {total}"
            and nodes.get("p09.track-name", {}).get("name") == filename,
            "G05 selected filename/filtered count differs")
    path = PureWindowsPath(nodes.get("p09.track-path", {}).get("name", ""))
    require(path.is_absolute() and path.name == filename
            and nodes.get("p09.track-use", {}).get("help") == str(path), "G05 selected source identity differs")
    for name in ("track-add", "track-refresh", "track-choose", "track-use", "back"):
        button(nodes, "p09." + name)
    for name in ("track-prev", "track-next"):
        button(nodes, "p09." + name, count > 1)
    # Include the Edit rectangle in the hit-target non-overlap contract.
    a, b, c, d = field["bounds"]
    for name, row in nodes.items():
        if name != "p09.track-search" and row.get("control_type") == 50000 and not row["offscreen"]:
            x, y, w, h = row["bounds"]
            require(a+c <= x or x+w <= a or b+d <= y or y+h <= b, "G05 search overlaps a button")


def detail_surface(nodes, frames, links, first=0):
    require(type(frames) is int and frames in (0, PCM_FRAMES)
            and type(first) is int and first >= 0 and first % 3 == 0
            and first <= (len(links)-1)//3*3, "G05 invalid source detail bounds")
    millis = frames * 1000 // 44100
    duration = (f"Длительность: {millis//60000:02}:{millis//1000%60:02}.{millis%1000:03} · PCM"
                if frames else "Длительность: не рассчитана · Обновить")
    availability = "Доступность: файл и PCM проверены" if frames else "Доступность: файл доступен"
    labels = {"track-availability": availability, "track-duration": duration,
        "track-related": f"Связанные композиции: {first+1}–{min(first+3, len(links))} из {len(links)}"}
    for name, label in labels.items():
        node = nodes.get("p09."+name, {})
        require(node.get("control_type") == 50020 and node.get("offscreen") is False
                and node.get("name") == label and node.get("patterns") == [], "G05 detail text differs: " + name)
    expected = {f"p09.track-related.{index}":
        (f"Original nine-note exercise · #{ident}" if ident == 43 else f"Композиция #{ident} · нет в текущей библиотеке")
        for index, ident in enumerate(links) if first <= index < first+3}
    actual = {key: row.get("name") for key, row in nodes.items() if key.startswith("p09.track-related.")}
    require(actual == expected, "G05 paged linked composition identities/names differ")
    for key in expected:
        node = nodes[key]
        require(node.get("control_type") == 50020 and node.get("offscreen") is False
                and node.get("patterns") == [], "G05 linked composition invented an action")
        x, y, w, h = node["bounds"]
        require(w > 0 and h > 0, "G05 link has no visible bounds")
        for name in ("p09.track-links-prev", "p09.track-links-next"):
            a, b, c, d = nodes[name]["bounds"]
            require(x+w <= a or a+c <= x or y+h <= b or b+d <= y, "G05 link overlaps pagination")
    button(nodes, "p09.track-links-prev", first > 0)
    button(nodes, "p09.track-links-next", first+3 < len(links))


def stale(reply):
    require(reply.get("ok") is False and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException"
            and reply.get("hresult") == -2147220991, "G05 stale Bind was not refused")


def command_contract(commands):
    actual = [(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
        for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(actual == list(ACTIONS), "G05 ordinary action inventory/order differs")


def native_dialog(row, owner, audio, selected):
    require(row.get("class") == "#32770" and row.get("title") == TITLE and row.get("pid") == owner["pid"]
            and row.get("owner") == owner["hwnd"] and type(row.get("hwnd")) is int and row["hwnd"] > 0
            and row["hwnd"] != owner["hwnd"] and row.get("parent_enabled") is False
            and all(row.get(key) is True for key in ("visible", "enabled", "closed", "parent_enabled_after"))
            and row.get("physical") is False and row.get("message") == 0x111
            and row.get("choice") == (1 if selected else 2), "G05 native chooser ownership/result")
    require(type(row.get("button")) is int and row["button"] > 0
            and row.get("button_pid") == owner["pid"] and row.get("button_class") == "Button"
            and all(row.get("button_"+key) is True for key in ("descendant", "visible", "enabled")),
            "G05 native chooser button")
    ancestry(row.get("button_ancestors"), row["button"], row["hwnd"], owner["hwnd"])
    if not selected:
        require(row.get("selection") is None and row.get("filename") is None, "G05 Cancel supplied a file")
        return
    chosen, field = row.get("selection", {}), row.get("filename", {})
    path = PureWindowsPath(chosen.get("path", ""))
    require(path.is_absolute() and path.parts[-4:] == ("work", "profile", "Vocals", NAMES[4])
            and chosen.get("sha256") == digest(audio) and chosen.get("file") == "synthetic.mp3",
            "G05 native chooser selected unrelated audio")
    require(field.get("readback") == str(path) and field.get("class") == "Edit" and field.get("pid") == owner["pid"]
            and field.get("dialog") == row["hwnd"] and type(field.get("hwnd")) is int and field["hwnd"] > 0
            and all(field.get(key) is True for key in ("descendant", "visible", "enabled")),
            "G05 native filename readback")
    ancestry(field.get("ancestors"), field["hwnd"], row["hwnd"], owner["hwnd"])
    require(field.get("parent") == field["ancestors"][0], "G05 filename ancestry")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("cleanup_errors") == [] and "failure" not in report
            and report.get("clean_exits") == 2 and report.get("native_file_dialog_verified") is True
            and all(report.get(key) is False for key in FLAGS if key != "native_file_dialog_verified")
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 180000,
            "G05 execution, deadline or acceptance scope")
    require(report.get("source_files") == source_binding(commit), "G05 exact source binding")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "G05 retained file inventory")
    audio = files["synthetic.mp3"]
    require(audio == (ROOT / "rust/fixtures/p09/synthetic.mp3").read_bytes(), "G05 existing synthetic audio changed")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "G05 changed source, skill or music library")
    for stage in ("before", "search", "refreshed", "draft"):
        require(files[f"binding-{stage}.pnv"] == files["binding-before.pnv"], "G05 browsing/attachment wrote before Save")
        check_binding(files[f"binding-{stage}.pnv"], NAMES[0], audio)
    for stage in ("saved", "add-cancel", "add-draft"):
        require(files[f"binding-{stage}.pnv"] == files["binding-saved.pnv"], "G05 Cancel/unsaved Add wrote metadata")
        check_binding(files[f"binding-{stage}.pnv"], NAMES[2], audio)
    for stage in ("added", "reopened"):
        require(files[f"binding-{stage}.pnv"] == files["binding-added.pnv"], "G05 restart changed explicit saved binding")
        check_binding(files[f"binding-{stage}.pnv"], NAMES[4], audio)
    for ident in DONORS:
        require(files[f"donor-{ident}-before.pnv"] == files[f"donor-{ident}-after.pnv"], "G05 changed another song's binding")
        donor = binding(files[f"donor-{ident}-before.pnv"])
        filename = NAMES[{101: 1, 102: 2, 104: 3}.get(ident, 0)]
        require(donor["id"] == ident and donor["song"] == digest(f"G05 fixture song {ident}".encode())
                and donor["audio"] == digest(audio) and donor["bytes"] == len(audio)
                and PureWindowsPath(donor["path"]).name == filename,
                "G05 linked donor exact audio/song identity differs")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "G05 executable/input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners = report.get("processes", [])
    require(len(owners) == 2 and [row.get("label") for row in owners] == ["vocal-library", "vocal-restart"]
            and len({row.get("pid") for row in owners}) == 2
            and report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in owners],
            "G05 owned process/restart exits")
    attempts = report.get("launch_attempts", [])
    require(len(attempts) == 2, "G05 startup attempt count")
    for owner, attempt in zip(owners, attempts):
        args = owner.get("args", [])
        require(len(args) == 6 and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and PureWindowsPath(args[0]).name == "pianino-neon.exe"
                and all(attempt.get(key) == owner[key] for key in ("label", "pid", "args"))
                and attempt.get("vocal_environment") == {"PIANINO_P09_NATIVE": "1"}
                and attempt.get("ci_bank_fixture") == CI_BANK_FIXTURE, "G05 ordinary native launch")
        for stream in ("stdout", "stderr"):
            name = owner["label"] + "-" + stream + ".log"
            require(attempt.get(stream) == name and (root/name).is_file() and (root/name).stat().st_size <= 4*1024*1024,
                    "G05 bounded startup log")
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies, commands = [parse_json(line) for line in raw], report["commands"]
    command_contract(commands)
    require(len(replies) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "G05 actual UIA transcript")
    snapshots, actions, kept, labels, current = {}, {}, {}, set(), None
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = command["label"], command["request"]
        require(command["ordinal"] == ordinal and label not in labels and command["response_bytes"] == len(line)
                and command["response_sha256"] == digest(line), "G05 command ordinal/response bytes")
        labels.add(label)
        op = request["op"]
        require(op in ("bind", "snapshot", "invoke", "keep", "retained-invoke", "set-value", "focus", "quit"),
                "G05 unexpected action capability")
        if op == "snapshot" and reply.get("ok") is False:
            stale(reply)
            continue
        if op == "retained-invoke":
            require(label in ("stale-search-bind", "stale-refresh-bind") and request.get("key") in kept,
                    "G05 stale test lacks captured authority")
            stale(reply)
            actions[label] = (request, ordinal)
            continue
        require(reply.get("ok") is True, "G05 native operation failed")
        result = reply.get("result")
        if op == "bind":
            current = next((row for row in owners if row["pid"] == request.get("pid") and row["hwnd"] == request.get("hwnd")), None)
            require(current is not None and result.get("process_id") == current["pid"]
                    and result.get("native_window_handle") == current["hwnd"] and result.get("automation_id") == "pianino.studio",
                    "G05 bound another native owner")
        elif op == "snapshot":
            require(current is not None, "G05 snapshot before binding")
            nodes = tree(result, current["pid"])
            require(nodes["pianino.studio"]["native_window_handle"] == current["hwnd"], "G05 snapshot HWND changed")
            snapshots[ordinal] = (nodes, current)
        elif op == "keep":
            require(current is not None and request.get("id") == "p09.track-use" and request["key"] not in kept
                    and result.get("automation_id") == request["id"] and result.get("process_id") == current["pid"]
                    and result.get("retained_invoke") is True, "G05 retained wrong Bind provider")
            kept[request["key"]] = result
        else:
            require(current is not None and result is True, "G05 native action result")
        if op != "snapshot": actions[label] = (request, ordinal)
    required = {
        "search": ("set-value", "p09.track-search"), "next-track": ("invoke", "p09.track-next"),
        "open-filtered-picker": ("invoke", "p09.track-choose"), "cancel-filtered-picker": ("invoke", "p09.picker.cancel"),
        "refresh-catalog": ("invoke", "p09.track-refresh"), "restore-search": ("set-value", "p09.track-search"),
        "attach-selected": ("invoke", "p09.track-use"), "save-selected": ("invoke", "p09.save-track"),
        "add-cancel": ("invoke", "p09.track-add"), "add-accept": ("invoke", "p09.track-add"),
        "save-added": ("invoke", "p09.save-track"),
    }
    for label, expected in required.items():
        require(label in actions and (actions[label][0]["op"], actions[label][0].get("id")) == expected,
                "G05 required ordinary action missing: " + label)
    require(actions["search"][0].get("text") == actions["restore-search"][0].get("text") == QUERY
            and all(label in actions for label in ("stale-search-bind", "stale-refresh-bind"))
            and commands[-1]["request"] == {"op": "quit"}, "G05 search/stale/quit actions incomplete")
    forbidden = ("p09.arm", "p09.arm-midi", "p09.arm-manual", "p09.preview", "p09.cable-test", "p09.voice", "p09.target", "p09.vocal", "p09.monitor", "studio.play")
    require(not any(request.get("id") in forbidden for request, _ in actions.values()), "G05 used a transport/device capability")
    observations = report["observations"]
    require([row.get("step") for row in observations] == list(STEPS), "G05 observation order/inventory")
    rows = {row["step"]: row for row in observations}
    for row in observations:
        require(row["command"] in snapshots, "G05 observation lacks original snapshot")
        nodes, owner = snapshots[row["command"]]
        require(all(row.get(key) == owner[key] for key in ("pid", "hwnd")) and row.get("process") == owner["label"]
                and row.get("kind") == "studio" and row.get("size") == [880, 520]
                and row.get("phase") in ("Ready", "Stopped") and row.get("frame") == row.get("audition") == 0
                and row.get("active") in (-1, 0) and row.get("target") in (-1, 0), "G05 observation ownership or silent state")
        geometry(nodes, row["size"])
        if row["step"] not in ("home", "library", "restart-home", "restart-library"):
            require(row.get("source_id") == 43 and row.get("notes") == 9
                    and row.get("project_sha256") == digest(fixture_bytes())
                    and row.get("document_metrics") == {"18": 0, "19": 0}, "G05 changed the opened source")
    for prefix in ("", "restart-"):
        button(snapshots[rows[prefix+"studio"]["command"]][0], "workspace.more")
        button(snapshots[rows[prefix+"more"]["command"]][0], "studio.performance")
        require(rows[prefix+"studio"]["command"] < actions[prefix+"open-more"][1]
                < rows[prefix+"more"]["command"] < actions[prefix+"open-settings"][1],
                "G05 compact More menu did not precede the performance entry")
    surfaces = {
        **{step: ("", NAMES[0], 1, 3, 3) for step in
            ("tracks-initial", "links-keyboard", "links-next", "links-last", "links-return", "links-first")},
        "filtered": (QUERY, NAMES[1], 1, 2, 3),
        "selected": (QUERY, NAMES[2], 2, 2, 3), "picker-cancelled": (QUERY, NAMES[2], 2, 2, 3),
        "refreshed": (QUERY, NAMES[2], 3, 3, 4), "search-typed": (QUERY, NAMES[2], 3, 3, 4),
        "search-cleared": ("", NAMES[2], 4, 4, 4), "search-restored": (QUERY, NAMES[2], 3, 3, 4),
        "tracks-returned": (QUERY, NAMES[2], 3, 3, 4), "add-cancelled": (QUERY, NAMES[2], 3, 3, 4),
    }
    for step, expected in surfaces.items():
        library_surface(snapshots[rows[step]["command"]][0], *expected)
        require(rows[step]["vocal"]["140"] == 0 and rows[step]["vocal"]["138"] == 0, "G05 browsing changed attachment draft")
    frames = rows["tracks-initial"]["vocal"]["155"]
    require(type(frames) is int and frames == PCM_FRAMES, "G05 selected source differs from exact fixture PCM")
    for step in surfaces:
        linked = (43, 102) if step in ("tracks-returned", "add-cancelled") else (
            LINKED if step.startswith("links-") or step == "tracks-initial" else (101,) if step == "filtered" else (102,))
        first = {"links-next": 3, "links-last": 6, "links-return": 3}.get(step, 0)
        measured = step != "filtered"
        metric = rows[step]["vocal"]
        require({key: metric[key] for key in ("155", "156", "157", "158")} ==
                {"155": frames if measured else 0, "156": 4 if measured else 0, "157": len(linked), "158": first},
                "G05 detail state does not belong to this source/page")
        detail_surface(snapshots[rows[step]["command"]][0], frames if measured else 0, linked, first)
    require(snapshots[rows["links-keyboard"]["command"]][0]["p09.track-links-next"].get("focused") is True,
            "G05 Tab did not skip the disabled previous-links button")
    for before, action, after in (("links-keyboard", "links-next", "links-next"),
            ("links-next", "links-last", "links-last"), ("links-last", "links-return", "links-return"),
            ("links-return", "links-first", "links-first")):
        require(rows[before]["command"] < actions[action][1] < rows[after]["command"], "G05 link paging event order")
    picker = snapshots[rows["filtered-picker"]["command"]][0]
    require(picker.get("p09.picker.count", {}).get("name") == "1–2 из 2"
            and sorted(key for key in picker if key.startswith("p09.picker.row.")) == ["p09.picker.row.0", "p09.picker.row.1"]
            and NAMES[1] in picker["p09.picker.row.0"]["name"] and NAMES[2] in picker["p09.picker.row.1"]["name"],
            "G05 picker escaped the filename filter")
    for step, dirty, filename in (("bound-draft", 1, NAMES[2]), ("bound-saved", 0, NAMES[2]),
                                 ("add-draft", 1, NAMES[4]), ("add-saved", 0, NAMES[4]), ("reopened", 0, NAMES[4])):
        row = rows[step]
        nodes = snapshots[row["command"]][0]
        require(row["vocal"]["129"] == 0 and row["vocal"]["138"] == dirty and row["vocal"]["140"] == 0
                and row["vocal"]["132"] == 0 and row["vocal"]["133"] == -123
                and filename in nodes.get("p09.attach", {}).get("help", ""), "G05 explicit draft/save/reopen differs")
        if step != "reopened": require(row["vocal"]["131"] == frames, "G05 bound PCM differs from measured source duration")
    for before, action, after in (("search-restored", "attach-selected", "bound-draft"),
            ("bound-draft", "save-selected", "bound-saved"), ("add-cancelled", "add-accept", "add-draft"),
            ("add-draft", "save-added", "add-saved")):
        require(rows[before]["command"] < actions[action][1] < rows[after]["command"], "G05 explicit publication event order")
    dialogs = report.get("native_dialogs", [])
    require([row.get("step") for row in dialogs] == ["add-cancel", "add-accept"], "G05 native dialog inventory")
    for row, selected in zip(dialogs, (False, True)):
        native_dialog(row, owners[0], audio, selected)
        require(row.get("command") == actions[row["step"]][1], "G05 dialog detached from Add action")
    keys = report.get("owned_keys", [])
    require([(row.get("step"), row.get("message"), row.get("key")) for row in keys] ==
            [("links-tab", 0x100, 9), ("search-end", 0x100, 0x23), ("search-backspace", 0x100, 8),
             ("search-letter", 0x102, ord("С")), ("search-escape", 0x100, 27)]
            and all(row.get("physical") is False and row.get("pid") == owners[0]["pid"] and row.get("hwnd") == owners[0]["hwnd"] for row in keys),
            "G05 owned native text/clear input")
    inventory = report.get("audio_inventory", [])
    require(len(inventory) == 2 and inventory[0].get("stage") == "before" and inventory[1].get("stage") == "after"
            and inventory[0].get("files") == inventory[1].get("files")
            and [row.get("file") for row in inventory[0]["files"]] == sorted(NAMES)
            and all(row.get("bytes") == len(audio) and row.get("sha256") == digest(audio)
                    and type(row.get("mtime_ns")) is int for row in inventory[0]["files"]), "G05 source audio bytes/timestamps changed")
    captures = report.get("captures", [])
    require(len(captures) == len(CAPTURES) and {row.get("file") for row in captures} == set(CAPTURES), "G05 capture inventory")
    for row in captures:
        state = rows[CAPTURES[row["file"]]]
        require(row.get("step") == state["step"] and row.get("command") == state["command"]
                and row.get("pid") == state["pid"] and row.get("capture_hwnd") == row.get("hwnd") == state["hwnd"]
                and row.get("width") == 880 and row.get("height") == 520 and row.get("dpi") == 96, "G05 capture owner/state")
        width, height, pixels = png_pixels(checked(root, row), (880, 520))
        require((width, height) == (880, 520) and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8,
                "G05 blank or wrong-sized native PNG")
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"],
        filename_search_and_filtered_picker=True, exact_source_survives_refresh=True,
        native_add_cancel_preserves_bytes=True, explicit_verified_binding_save_and_restart=True,
        exact_pcm_duration_and_availability=True, all_linked_compositions_pageable=True,
        disabled_link_navigation_skipped_by_keyboard=True,
        source_audio_bytes_and_timestamps_preserved=True, captures=3, clean_exits=2,
        physical_audio=False, transport_started=False, voice_held=False, full_g05_accepted=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    encoded = json.dumps(verify(args.folder, args.commit), ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")


if __name__ == "__main__":
    main()
