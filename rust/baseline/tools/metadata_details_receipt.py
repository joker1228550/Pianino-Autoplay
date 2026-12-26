"""Independent L04 metadata evidence: UIA transcript and exact index bytes.

Synthetic private metadata surrounds only the repository's existing exercise.
No file is loaded into the transport; this is not a physical-device acceptance.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, VARIANT_TITLE, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, ROOT, checked_binary, source_binding as personal_sources, source_tree, skill_bytes
from versions_resume_receipt import capture_pixels, owned_surface, source_state, stale_refusal

SCHEMA = "pianino.metadata-details.native.v1"
PREFIX = "library.details."
FLAGS = (*PERSONAL_FLAGS, "transport_started", "user_profile_modified", "native_manual_narrator")
PROCESS = ("metadata-first", "metadata-reopened")
CAPTURES = {"metadata-draft-880x520.png": "cancel-verified", "library-information-880x520.png": "group-saved", "metadata-reopened-880x520.png": "restart-details"}
METRICS = (190, 191, 192, 193, 194, 198, 199, 230, 231, 232, 233, 234, 235, 236, 263)
EXTRA_SOURCES = tuple("rust/crates/neon/src/" + p for p in (
    "library.rs", "library/metadata.rs", "library/tests.rs", "collection.rs", "collection/tests.rs",
    "win/music.rs", "win/music/details.rs", "win/accessibility/scene.rs", "win/accessibility/actions.rs",
    "win/accessibility/details.rs", "win/accessibility.rs", "win/accessibility/provider.rs", "win/accessibility/ffi.rs",
    "accessibility.rs", "canvas/music.rs", "canvas/accessibility.rs", "library_rows.rs", "library_rows/tests.rs",
    "win/music/rows.rs", "queue_work.rs", "notes/loading.rs")) + tuple("rust/baseline/tools/" + p for p in (
    "metadata_details_window.py", "metadata_details_receipt.py", "test_metadata_details_receipt.py",
    "versions_resume_receipt.py", "accessibility_client.cs", "accessibility_client.ps1", "accessibility_receipt.py",
    "appearance_receipt.py", "attempt_review_window.py", "browser_receipt.py", "browser_window.py", "midi_output_receipt.py"))


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in EXTRA_SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted L04 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def decode_index(raw):
    require(56 <= len(raw) <= 16384 and sha256(raw[:-32]).digest() == raw[-32:], "L04 index checksum/bounds")
    body, at = raw[:-32], 0
    def take(size):
        nonlocal at
        require(0 <= size <= len(body) - at, "L04 truncated index")
        value, at = body[at:at+size], at+size
        return value
    def number(fmt):
        return struct.unpack("<" + fmt, take(struct.calcsize("<" + fmt)))[0]
    def text():
        return take(number("I")).decode("utf-8", "strict")
    portable = body.startswith(b"PNMUSIC5")
    if portable: take(8)
    schema = take(8)
    require(schema in (b"PNMUSIC1", b"PNMUSIC2"), "L04 changed collection/order format")
    require((number("Q"), number("I"), number("I")) == (46, 3, 0), "L04 changed IDs or removed songs")
    rows = []
    for identity in (43, 44, 45):
        ident, favorite, source = number("Q"), number("B"), take(32).hex()
        require(ident == identity and favorite == 0, "L04 changed ordered identity/favorite")
        rows.append(dict(id=ident, title=text(), path=text(), digest=source, checked=False, tags=[]))
    if schema == b"PNMUSIC2":
        require(number("I") == 2, "L04 metadata affected wrong group")
        for identity in (43, 44):
            ident, verified, count = number("Q"), number("B"), number("B")
            require(ident == identity and verified in (0, 1) and count <= 16, "L04 invalid metadata scope")
            tags = [take(number("B")).decode("utf-8", "strict") for _ in range(count)]
            require(all(0 < len(tag) <= 32 and tag == tag.strip() and "," not in tag for tag in tags)
                    and len(set(tag.lower() for tag in tags)) == len(tags), "L04 invalid tags")
            rows[identity-43].update(checked=bool(verified), tags=tags)
    require(at == len(body), "L04 index trailing content")
    return dict(portable=portable, rows=rows)


INITIAL_TITLES = ("Original nine-note exercise", VARIANT_TITLE, "ZZ corrupt local fixture")


def index_state(raw, initial, stage):
    parsed, seed = decode_index(raw), decode_index(initial)
    require(stage in ("initial", "group", "tags", "single"), "L04 unknown committed stage")
    if stage == "initial": require(raw == initial, "L04 wrote uncommitted/cancelled draft")
    titles = list(INITIAL_TITLES)
    if stage != "initial": titles[:2] = ["Набор 01", "Набор 02"]
    if stage == "single": titles[0] = "Соло"
    for index, row in enumerate(parsed["rows"]):
        expected_tags = [] if index == 2 or stage == "initial" else (["Учебное", "Общий"] if stage == "group" else ["Заменено"])
        expected_checked = index != 2 and stage != "initial" and not (stage == "single" and index == 0)
        require(row["title"] == titles[index] and row["tags"] == expected_tags and row["checked"] == expected_checked,
                "L04 metadata differs from explicit Save")
        original = seed["rows"][index]
        observed_path = PureWindowsPath(row["path"])
        original_path = PureWindowsPath(original["path"])
        resolved = observed_path if observed_path.is_absolute() else original_path.parent / observed_path
        require(resolved == original_path and (observed_path.is_absolute() or parsed["portable"])
                and row["digest"] == original["digest"] == digest((fixture_bytes(), variant_bytes(), CORRUPT_MIDI)[index]),
                "L04 renamed/rebound a source file")
    return parsed


def button(nodes, identity, pattern=10000, enabled=True):
    node = nodes.get(identity, {})
    require(node.get("enabled") is enabled and node.get("offscreen") is False and pattern in node.get("patterns", []),
            "L04 unavailable real control: " + identity)
    return node


def library_surface(nodes, marked=(43, 44)):
    button(nodes, "library.action.details")
    require(not any(key.startswith(PREFIX) for key in nodes), "L04 card still covers library")
    listing = nodes.get("library.list", {})
    require(listing.get("multiple_selection") is True and sorted(listing.get("selection", [])) == [f"library.song.{i}" for i in marked],
            "L04 lost selected group")
    require(nodes.get("library.search", nodes.get("library.action.search", {})).get("value") == ".mid",
            "L04 lost library filter")


def library_information(nodes, initial, saved):
    """Read the native row text against retained metadata and known exercise time.

    The unchanged nine-note exercise ends at tick 960 with PPQN 100 and tempo
    500000 us: 4.8 seconds. Its track-name variant retains the same timing.
    This source duration is distinct from rendered audio tails or queue time.
    """
    seed, current = decode_index(initial)["rows"], decode_index(saved)["rows"]
    for old, row in zip(seed, current):
        node = nodes.get("library.song." + str(row["id"]), {})
        require(node.get("name") == row["title"] and node.get("control_type") == 50007
                and node.get("offscreen") is False and node.get("enabled") is True,
                "L01 row identity/title/type/availability differs")
        help_text = node.get("help", "")
        path, marker, detail = help_text.partition(". Формат файла: ")
        require(marker and PureWindowsPath(path) == PureWindowsPath(old["path"]),
                "L01 row source path differs from the retained local file")
        duration, source = ("неизвестна", "не удалось прочитать партитуру") if row["id"] == 45 else (
            "00:04.800", "прочитан; при открытии проверяется повторно")
        expected = (f"MIDI. Длительность партитуры: {duration}. Источник: {source}. "
                    f"Теги: {', '.join(row['tags']) or 'нет'}. "
                    f"Проверено пользователем: {'да' if row['checked'] else 'нет'}. Композиция.")
        require(detail == expected, "L01 row duration/source/tags/user check differs from committed data")


def card_surface(nodes, *, dirty, checked_count, titles, tags, field=None, value=None):
    require(not any(key.startswith(("library.song.", "library.action.")) for key in nodes), "L04 hidden library actions remained exposed")
    summary = nodes.get(PREFIX + "summary", {})
    count = 1 if len(titles) == 1 else 2
    expected = f"Выбрано: {count}. Проверено пользователем: {checked_count}. {'Есть несохранённые сведения' if dirty else 'Сведения не изменены'}. Первая запись: {titles[0]}. Последняя запись: {titles[-1]}."
    require(summary.get("name") == expected, "L04 draft summary differs")
    require(("Общие теги: " + (", ".join(tags) or "нет") + ".") in summary.get("help", ""), "L04 common tags differ")
    button(nodes, PREFIX + "back")
    if field is None:
        button(nodes, PREFIX + "save", enabled=dirty)
        toggle = button(nodes, PREFIX + "verified", 10015)
        require(toggle.get("toggle") == (1 if checked_count == count else 0), "L04 review toggle differs")
        require(PREFIX + "value" not in nodes, "L04 stale edit still visible")
    else:
        button(nodes, PREFIX + field)
        node = button(nodes, PREFIX + "value", 10002)
        require(node.get("value") == value and node.get("value_readonly") is False, "L04 actual ValuePattern differs")
        require(PREFIX + "save" not in nodes and PREFIX + "verified" not in nodes, "L04 editor exposes hidden commit/toggle")


def verify_transcript(report, root):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "L04 actual UIA transcript")
    owners = {row["label"]: row for row in report["processes"]}
    current, snapshots, kept, labels = None, {}, {}, set()
    for ordinal, (command, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        label, request = command["label"], command["request"]
        require(command.get("ordinal") == ordinal and label not in labels and command.get("response_bytes") == len(line)
                and command.get("response_sha256") == digest(line), "L04 transcript bytes/order")
        labels.add(label)
        op, result = request["op"], reply.get("result")
        if op == "snapshot" and not reply.get("ok"):
            stale_refusal(reply); continue
        if op.startswith("retained-"):
            require(request["key"] in kept and label in ("stale-value", "stale-apply", "stale-save"), "L04 stale action has no live pattern")
            expected_flag = "retained_value" if op == "retained-set-value" else "retained_invoke"
            require(kept[request["key"]].get(expected_flag) is True, "L04 wrong retained pattern")
            stale_refusal(reply)
        else:
            require(reply.get("ok") is True, "L04 native action failed")
            if op == "bind":
                current = next((owner for owner in owners.values() if owner["pid"] == request["pid"] and owner["hwnd"] == request["hwnd"]), None)
                require(current is not None and result.get("process_id") == current["pid"] and result.get("native_window_handle") == current["hwnd"], "L04 owner binding")
            elif op == "snapshot":
                require(current is not None, "L04 unbound snapshot")
                snapshots[ordinal] = tree(result, current["pid"])
                owned_surface(snapshots[ordinal], current)
            elif op == "keep":
                require(current is not None and result.get("automation_id") == request["id"] and result.get("process_id") == current["pid"]
                        and result.get("enabled") is True, "L04 captured a different provider")
                kept[request["key"]] = result
            else: require(result is True, "L04 action was not applied")
    return snapshots


# Exact expected states are kept separately from the producer's native actions.
STATES = {}
def state(name, stage="initial", **kwargs): STATES[name] = dict(stage=stage, **kwargs)
BASE = dict(dirty=False, checked_count=0, titles=INITIAL_TITLES[:2], tags=[])
DIRTY = dict(dirty=True, checked_count=2, titles=("Набор 01", "Набор 02"), tags=["Учебное", "Общий"])
for prefix in ("cancel", "save"):
    state(prefix + "-open", **BASE)
    state(prefix + "-tags-editor", **BASE, field="add-tags", value="")
    state(prefix + "-tags-value", **BASE, field="add-tags", value="Учебное, Общий")
    intermediate = dict(BASE, dirty=True, tags=["Учебное", "Общий"])
    state(prefix + "-tags-applied", **intermediate)
    state(prefix + "-title-editor", **intermediate, field="title", value="")
    state(prefix + "-title-value", **intermediate, field="title", value="Набор")
    state(prefix + "-title-applied", **dict(DIRTY, checked_count=0))
    state(prefix + "-verified", **DIRTY)
state("stale-refused", **BASE, field="add-tags", value="")
state("tags-open", "group", **dict(DIRTY, dirty=False))
state("replace-editor", "group", **dict(DIRTY, dirty=False), field="replace-tags", value="Учебное, Общий")
state("replace-value", "group", **dict(DIRTY, dirty=False), field="replace-tags", value="Заменено, Убрать")
state("replace-applied", "group", **dict(DIRTY, tags=["Заменено", "Убрать"]))
state("remove-editor", "group", **dict(DIRTY, tags=["Заменено", "Убрать"]), field="remove-tags", value="")
state("remove-value", "group", **dict(DIRTY, tags=["Заменено", "Убрать"]), field="remove-tags", value="убрать")
state("remove-applied", "group", **dict(DIRTY, tags=["Заменено"]))
ONE = dict(dirty=False, checked_count=1, titles=("Набор 01",), tags=["Заменено"])
state("single-open", "tags", **ONE)
state("single-title-editor", "tags", **ONE, field="title", value="Набор 01")
state("single-title-value", "tags", **ONE, field="title", value="Соло")
state("single-title-applied", "tags", **dict(ONE, dirty=True, titles=("Соло",)))
state("single-verified", "tags", **dict(ONE, dirty=True, titles=("Соло",), checked_count=0))
state("restart-details", "single", dirty=False, checked_count=1, titles=("Соло", "Набор 02"), tags=["Заменено"])
LIBRARY_STATES = {"selected": "initial", "cancelled": "initial", "group-saved": "group", "tags-saved": "tags", "single-saved": "single", "restart-selected": "single"}
ACTIONS = {}
BOUNDARIES = {}
def action(label, op="invoke", identity=None, *, text="", key=None, step=None):
    request = dict(op=op)
    if identity is not None: request["id"] = identity
    if op in ("invoke", "toggle", "select", "add-selection", "set-value"):
        request.update(text=text, number=0)
    if key is not None: request["key"] = key
    if op == "retained-set-value": request["text"] = text
    ACTIONS[label] = request
    if step is not None: BOUNDARIES[step] = label

action(PROCESS[0]+"-bind", "bind", step="home")
action("open-library", identity="home.music")
action("filter-fixture", "set-value", "library.search", text=".mid")
action("select-first", "select", "library.song.43")
action("mark-second", "add-selection", "library.song.44", step="selected")
for prefix in ("cancel", "save"):
    action(prefix+"-details", identity="library.action.details", step=prefix+"-open")
    action(prefix+"-tags", identity=PREFIX+"add-tags", step=prefix+"-tags-editor")
    action(prefix+"-tags-input", "set-value", PREFIX+"value", text="Учебное, Общий", step=prefix+"-tags-value")
    if prefix == "cancel":
        action("keep-value", "keep", PREFIX+"value", key="old-value")
        action("keep-apply", "keep", PREFIX+"add-tags", key="old-apply")
    action(prefix+"-tags-apply", identity=PREFIX+"add-tags", step=prefix+"-tags-applied")
    action(prefix+"-title", identity=PREFIX+"title", step=prefix+"-title-editor")
    action(prefix+"-title-input", "set-value", PREFIX+"value", text="Набор", step=prefix+"-title-value")
    action(prefix+"-title-apply", identity=PREFIX+"title", step=prefix+"-title-applied")
    action(prefix+"-verify", "toggle", PREFIX+"verified", step=prefix+"-verified")
    if prefix == "cancel":
        action("keep-save", "keep", PREFIX+"save", key="old-save")
        action("cancel-all", identity=PREFIX+"back", step="cancelled")
        action("reopen-after-cancel", identity="library.action.details")
        action("reopen-field", identity=PREFIX+"add-tags")
        action("stale-value", "retained-set-value", key="old-value", text="MUST NOT APPLY")
        action("stale-apply", "retained-invoke", key="old-apply")
        action("stale-save", "retained-invoke", key="old-save", step="stale-refused")
        action("cancel-reopened-field", identity=PREFIX+"back")
        action("cancel-reopened-card", identity=PREFIX+"back")
action("save-all", identity=PREFIX+"save", step="group-saved")
action("tags-details", identity="library.action.details", step="tags-open")
for verb, value in (("replace", "Заменено, Убрать"), ("remove", "убрать")):
    action(verb+"-tags", identity=PREFIX+verb+"-tags", step=verb+"-editor")
    action(verb+"-input", "set-value", PREFIX+"value", text=value, step=verb+"-value")
    action(verb+"-apply", identity=PREFIX+verb+"-tags", step=verb+"-applied")
action("save-tag-changes", identity=PREFIX+"save", step="tags-saved")
action("select-single", "select", "library.song.43")
action("single-details", identity="library.action.details", step="single-open")
action("single-title", identity=PREFIX+"title", step="single-title-editor")
action("single-title-input", "set-value", PREFIX+"value", text="Соло", step="single-title-value")
action("single-title-apply", identity=PREFIX+"title", step="single-title-applied")
action("single-verify", "toggle", PREFIX+"verified", step="single-verified")
action("save-single", identity=PREFIX+"save", step="single-saved")
action(PROCESS[1]+"-bind", "bind", step="restart-home")
action("restart-library", identity="home.music")
action("restart-filter", "set-value", "library.search", text=".mid")
action("restart-first", "select", "library.song.43")
action("restart-second", "add-selection", "library.song.44", step="restart-selected")
action("restart-card", identity="library.action.details", step="restart-details")
action("client_quit", "quit")
STEPS = tuple(BOUNDARIES)


def command_contract(commands):
    require([row.get("label") for row in commands if row.get("request", {}).get("op") != "snapshot"]
            == list(ACTIONS), "L04 action sequence differs")
    attempts, previous = {}, None
    for row in commands:
        label, request = row["label"], row["request"]
        op = request.get("op")
        if op == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in BOUNDARIES
                    and int(match[2]) == attempts.get(match[1], 0) < 20
                    and previous == BOUNDARIES[match[1]], "L04 snapshot limit/action boundary")
            attempts[match[1]] = int(match[2]) + 1
        else:
            expected = ACTIONS[label]
            require(op == expected["op"], "L04 operation differs: " + label)
            if op == "bind":
                require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0
                        for key in ("pid", "hwnd")), "L04 bind payload differs")
            else:
                require(request == expected and ("number" not in request or type(request["number"]) is int),
                        "L04 action payload differs: " + label)
            previous = label


def observation_order(rows, commands):
    require([row.get("step") for row in rows] == list(STEPS), "L04 observation sequence differs")
    previous = 0
    for row in rows:
        ordinal, step = row.get("command"), row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands), "L04 reused/reordered observation")
        entry = commands[ordinal - 1]
        require(entry["request"] == dict(op="snapshot") and entry["label"].startswith(step + "-snapshot-")
                and not any(other["label"].startswith(step + "-snapshot-") for other in commands[ordinal:]),
                "L04 observation is not its final current snapshot")
        prior = [entry["label"] for entry in commands[:ordinal - 1] if entry["request"]["op"] != "snapshot"]
        require(prior and prior[-1] == BOUNDARIES[step], "L04 observation crossed action boundary")
        previous = ordinal


def ordinary_launch_args(args, expected):
    # The signed-off workflow may keep the executable and the measured test
    # bank in separate directories. Their bytes are checked independently.
    # Every process must still use exactly the same resolved inputs and flags.
    require(type(args) is list and args == expected and len(args) == 6
            and all(type(value) is str for value in args)
            and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"],
            "library ordinary launch arguments changed")
    for value, name in ((args[0], "pianino-neon.exe"), (args[5], "piano.bin")):
        path = PureWindowsPath(value)
        require(path.is_absolute() and path.name == name and ".." not in path.parts,
                "library launch input is not its resolved absolute path")


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("synthetic_bank") is True and report.get("clean_exits") == 2 and report.get("cleanup_errors") == []
            and report.get("owned_keys") == [] and "failure" not in report and all(report.get(key) is False for key in FLAGS)
            and 0 < report.get("elapsed_ms", 0) <= 240000, "L04 source/completion/scope")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    inventory = {"focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
                 "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json"}
    inventory.update("index-"+step+".pnlib" for step in STEPS)
    require(len(files) == len(report["files"]) and set(files) == inventory, "L04 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "L04 changed music/profile sources")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(key) == report.get(key) for key in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == BANK_SHA256
            and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE, "L04 binary binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, launches = report.get("processes", []), report.get("launch_attempts", [])
    require([row.get("label") for row in owners] == list(PROCESS) and len(launches) == 2
            and len({owner["pid"] for owner in owners}) == 2, "L04 two real processes")
    for owner, launch in zip(owners, launches):
        require(launch.get("pid") == owner["pid"] and launch.get("args") == owner["args"]
                and launch.get("label") == owner["label"] and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE,
                "L04 launch mismatch")
        ordinary_launch_args(owner["args"], owners[0]["args"])
    require(report.get("process_exits") == [dict(label=owner["label"], pid=owner["pid"], code=0) for owner in owners],
            "L04 processes did not exit cleanly")
    snapshots = verify_transcript(report, root)
    rows = report["observations"]
    observation_order(rows, report["commands"])
    previous, by_step = 0, {}
    for row in rows:
        step, ordinal = row["step"], row["command"]
        require(previous < ordinal <= len(report["commands"]) and ordinal in snapshots
                and report["commands"][ordinal-1]["label"].startswith(step+"-snapshot-"), "L04 observation is not its exact snapshot")
        previous, by_step[step] = ordinal, row
        nodes = snapshots[ordinal]
        owner = next(owner for owner in owners if owner["label"] == row["process"])
        require(row["pid"] == owner["pid"] and row["hwnd"] == owner["hwnd"] and row["size"] == [880, 520], "L04 observation ownership")
        source_state(rows[0], row)
        geometry(nodes, [880, 520])
        values = row["metadata_metrics"]
        require(set(values) == {str(key) for key in METRICS} and all(type(value) is int for value in values.values()),
                "L04 metric inventory")
        if step not in ("home", "restart-home"):
            one = step.startswith("single-")
            require(values["190"] == 1 and values["191"] == values["192"] == 3 and values["193"] == (1 if one else 2)
                    and values["198"] == values["234"] == values["236"] == 0 and values["263"] == (43 if one else 44),
                    "L04 lost current row/group/filter or began unrelated work")
        else:
            require(values["190"] == 0 and all(value == -1 for key, value in values.items() if key != "190"),
                    "L04 unexpectedly retained an open library at Home")
        if step in STATES:
            state = dict(STATES[step]); stage = state.pop("stage")
            card_surface(nodes, **state)
            require(values["230"] == 1 and values["235"] == len(state["titles"]), "L04 wrong frozen group")
        elif step in LIBRARY_STATES:
            stage = LIBRARY_STATES[step]
            library_surface(nodes, marked=(43,) if step == "single-saved" else (43, 44))
            library_information(nodes, files["index-home.pnlib"], files["index-"+step+".pnlib"])
            require(values["230"] == 0, "L04 card remained after Save/Cancel")
        else:
            stage = "initial" if step == "home" else "single"
            button(nodes, "home.music")
        index_state(files["index-"+step+".pnlib"], files["index-home.pnlib"], stage)
    require([row.get("file") for row in report["captures"]] == list(CAPTURES), "L04 capture inventory")
    for capture in report["captures"]:
        row = by_step[CAPTURES[capture["file"]]]
        require(capture.get("step") == row["step"] and capture.get("command") == row["command"]
                and capture.get("pid") == row["pid"] and capture.get("capture_hwnd") == row["hwnd"], "L04 capture owner/boundary")
        capture_pixels(checked(root, capture), capture)
    return dict(schema=SCHEMA, passed=True, commit=commit, tree=report["tree"], native_processes=2,
        exact_draft_cancel=True, stale_value_apply_save_refused=True, atomic_group_metadata=True,
        filter_and_marks_retained=True, explicit_replace_and_remove=True, single_record_scope=True,
        persisted_after_restart=True, source_files_preserved=True, library_row_information=True,
        exact_source_duration=True, source_invalid_distinguished=True, captures=len(CAPTURES), full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path); parser.add_argument("commit"); parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root, args.commit)
    raw = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        with args.output.open("w", encoding="utf-8", newline="\n") as output: output.write(raw)
    print(raw, end="")

if __name__ == "__main__": main()
