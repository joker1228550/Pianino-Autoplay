"""Independent L08 group evidence from retained UIA, original fixtures and index.

This proves a bounded read-only software route, not musical acceptance,
physical input, or unrestricted resource lifetime behavior.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from metadata_details_receipt import button, decode_index, ordinary_launch_args
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, VARIANT_TITLE, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, ROOT, checked_binary, source_binding as personal_sources, source_tree, skill_bytes
from versions_resume_receipt import capture_pixels, owned_surface, stale_refusal

SCHEMA = "pianino.duplicate-groups.native.v2"
PROCESS = "duplicate-groups"
PREFIX = "library.audit."
FLAGS = (*PERSONAL_FLAGS, "transport_started", "user_profile_modified", "full_l08_accepted")
METRICS = tuple(range(270, 277))
CAPTURES = {"duplicate-groups-880x520.png": "groups", "duplicate-members-880x520.png": "members"}
CRITERIA = "Совпадают высота, начало, конец и сила каждой ноты, а также длительность партии."
SOURCES = tuple("rust/crates/neon/src/"+name for name in (
    "audit.rs", "audit/bounded_tests.rs", "win/music/audit.rs", "canvas/audit.rs",
    "win/accessibility/audit.rs", "win/accessibility/scene.rs", "win/accessibility/actions.rs",
    "win/music.rs", "library.rs", "collection.rs")) + tuple("rust/baseline/tools/"+name for name in (
    "duplicate_groups_window.py", "duplicate_groups_receipt.py", "test_duplicate_groups_receipt.py",
    "metadata_details_receipt.py", "versions_resume_receipt.py", "accessibility_client.cs", "accessibility_client.ps1"))


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in SOURCES:
        if name not in known:
            raw = (ROOT/name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit+":"+name], cwd=ROOT), "uncommitted group source: "+name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


ACTIONS, BOUNDARIES = {}, {}
def action(label, op="invoke", identity=None, *, text="", key=None, steps=()):
    request = dict(op=op)
    if identity is not None: request["id"] = identity
    if op in ("invoke", "focus", "select", "set-value"): request.update(text=text, number=0)
    if key is not None: request["key"] = key
    ACTIONS[label] = request
    for step in steps: BOUNDARIES[step] = label


action(PROCESS+"-bind", "bind", steps=("home",))
action("open-library", identity="home.music")
action("filter-original", "set-value", "library.search", text="Original nine")
action("select-original", "select", "library.song.43", steps=("filtered",))
action("open-actions", identity="library.action.arrange", steps=("actions-open",))
action("compare-library", identity="library.action.duplicates", steps=("groups",))
action("keep-group", "keep", PREFIX+"group.1", key="old-group")
action("keep-back", "keep", PREFIX+"back", key="old-back")
action("open-group", identity=PREFIX+"group.1", steps=("members",))
action("stale-group", "retained-invoke", key="old-group", steps=("stale-group-refused",))
action("stale-back", "retained-invoke", key="old-back", steps=("stale-back-refused",))
action("back-groups", identity=PREFIX+"back", steps=("returned-groups",))
action("focus-group", "focus", PREFIX+"group.1", steps=("group-focused", "keyboard-members", "keyboard-groups"))
action("keep-visit", "keep", PREFIX+"group.1", key="old-visit")
action("leave-report", identity=PREFIX+"back", steps=("returned-library",))
action("compare-again", identity="library.action.duplicates", steps=("new-groups",))
action("stale-visit", "retained-invoke", key="old-visit", steps=("stale-visit-refused",))
action("leave-again", identity=PREFIX+"back", steps=("final-library",))
action("client_quit", "quit")
STEPS = tuple(BOUNDARIES)
MEMBERS = {"members", "stale-group-refused", "stale-back-refused", "keyboard-members"}
OVERVIEW = {"groups", "returned-groups", "group-focused", "keyboard-groups", "new-groups", "stale-visit-refused"}


def source_index(raw):
    rows = decode_index(raw)["rows"]
    for row, title, music in zip(rows, ("Original nine-note exercise", VARIANT_TITLE, "ZZ corrupt local fixture"),
                               (fixture_bytes(), variant_bytes(), CORRUPT_MIDI)):
        path = PureWindowsPath(row["path"])
        require(row["title"] == title and row["digest"] == digest(music) and not row["checked"] and row["tags"] == []
                and path.is_absolute() and ".." not in path.parts and path.name == title+".mid", "group source index differs")
    require(PureWindowsPath(rows[0]["path"]).parent == PureWindowsPath(rows[1]["path"]).parent
            == PureWindowsPath(rows[2]["path"]).parent, "group sources do not share the isolated profile")
    return rows


def surface(nodes, step, rows):
    if step == "home":
        button(nodes, "home.music")
        return
    if step in OVERVIEW | MEMBERS:
        button(nodes, PREFIX+"back")
        require(not any(key.startswith(("library.song.", "library.action.", "library.context.")) for key in nodes), "group exposed hidden library commands")
        status = nodes.get(PREFIX+"status", {})
        require(status.get("control_type") == 50020, "group summary is not read-only")
        if step in OVERVIEW:
            group = button(nodes, PREFIX+"group.1")
            require(group.get("control_type") == 50000 and group.get("name") == "Группа 1 · 2 записей · Original nine-note exercise", "wrong whole-library duplicate group")
            require(status.get("name") == "Проверено 2 · Групп 1 · В группах 2 · Пропущено 1"
                    and "всей библиотеки независимо от фильтра" in status.get("help", ""), "group counts/scope differ")
            require(not any(key.startswith(PREFIX+"member.") for key in nodes), "stale member rows on overview")
            if step in ("returned-groups", "group-focused", "keyboard-groups"):
                require(group.get("focused") is True, "group focus was not restored")
            missing = nodes.get(PREFIX+"row.2", {})
            require("№45" in missing.get("name", "") and "ZZ corrupt local fixture" in missing.get("name", ""), "skipped source is missing")
        else:
            require(status.get("name") == "Группа 1 · 2 записей" and CRITERIA in status.get("help", ""), "group comparison criteria missing")
            require({key for key in nodes if key.startswith(PREFIX+"member.")} == {PREFIX+"member.43", PREFIX+"member.44"}
                    and not any(key.startswith(PREFIX+"group.") for key in nodes), "wrong duplicate members")
            for source in rows[:2]:
                node = nodes[PREFIX+"member."+str(source["id"])]
                require(node.get("control_type") == 50020 and node.get("patterns") == []
                        and node.get("name") == f'№{source["id"]} · {source["title"]} · mid'
                        and node.get("help") == f'Файл: {source["path"]}. Сведения на момент проверки.', "member source snapshot differs")
        return
    button(nodes, "library.action.arrange")
    if step == "filtered":
        require("library.action.duplicates" not in nodes, "hidden group command published before Actions")
    else:
        button(nodes, "library.action.duplicates")
    require({key for key in nodes if key.startswith("library.song.")} == {"library.song.43"}
            and nodes.get("library.search", {}).get("value") == "Original nine"
            and nodes.get("library.list", {}).get("selection") == ["library.song.43"], "group view changed library filter or selection")
    require(not any(key.startswith(PREFIX) for key in nodes), "report still covers library")


def command_contract(commands):
    require([row.get("label") for row in commands if row.get("request", {}).get("op") != "snapshot"] == list(ACTIONS), "group exact action sequence")
    previous, attempts = None, {}
    for row in commands:
        request, label = row["request"], row["label"]
        if request.get("op") == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and match is not None and match[1] in BOUNDARIES
                    and BOUNDARIES[match[1]] == previous and int(match[2]) == attempts.get(match[1], 0) < 20, "group snapshot boundary")
            attempts[match[1]] = int(match[2])+1
        else:
            if request.get("op") == "bind":
                require(set(request) == {"op", "pid", "hwnd"} and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "group owner binding")
            else: require(request == ACTIONS[label], "group action payload")
            previous = label


def transcript(root, report, owner):
    command_contract(report["commands"])
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(len(replies) == len(report["commands"])+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "group actual transcript")
    kept, snapshots = {}, {}
    for ordinal, (command, reply, raw) in enumerate(zip(report["commands"], replies[1:], lines[1:]), 1):
        require(command.get("ordinal") == ordinal and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == digest(raw), "group transcript bytes")
        request, result = command["request"], reply.get("result")
        op = request["op"]
        if op == "retained-invoke":
            require(kept.get(request["key"], {}).get("retained_invoke") is True, "missing retained group command")
            stale_refusal(reply)
        elif op == "snapshot" and not reply.get("ok"):
            stale_refusal(reply)
        else:
            require(reply.get("ok") is True, "group native command failed")
            if op == "bind":
                require(all(request[k] == owner[k] for k in ("pid", "hwnd")) and result.get("process_id") == owner["pid"]
                        and result.get("native_window_handle") == owner["hwnd"], "group wrong process")
            elif op == "snapshot":
                snapshots[ordinal] = tree(result, owner["pid"])
                owned_surface(snapshots[ordinal], owner)
            elif op == "keep":
                require(result.get("automation_id") == request["id"] and result.get("process_id") == owner["pid"]
                        and result.get("enabled") is True, "group wrong retained provider")
                kept[request["key"]] = result
            else: require(result is True, "group action not applied")
    return snapshots


def observation_order(commands, observations):
    require([row.get("step") for row in observations] == list(STEPS), "group observation order")
    previous = 0
    for row in observations:
        ordinal, step = row["command"], row["step"]
        require(type(ordinal) is int and previous < ordinal <= len(commands) and commands[ordinal-1]["label"].startswith(step+"-snapshot-"), "group exact observation snapshot")
        actions = [c["label"] for c in commands[:ordinal-1] if c["request"]["op"] != "snapshot"]
        require(actions[-1] == BOUNDARIES[step], "group observation action boundary")
        previous = ordinal


def verify(root, commit):
    root = Path(root)
    report = parse_json((root/"check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 1 and report.get("cleanup_errors") == [] and "failure" not in report
            and report.get("synthetic_bank") is True and all(report.get(k) is False for k in FLAGS)
            and 0 < report.get("elapsed_ms", 0) <= 240000, "group completion/source/scope")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    expected = {"focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json", "library-before.pnlib",
        "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "library-after.pnlib"}
    require(set(files) == expected and len(files) == len(report["files"]), "group file inventory")
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes()
            and files["library-before.pnlib"] == files["library-after.pnlib"], "read-only group route changed retained bytes")
    rows = source_index(files["library-before.pnlib"])
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(k) == report.get(k) for k in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "group binary/input identity")
    checked_binary(root.parent/"bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent/"bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, launches = report.get("processes", []), report.get("launch_attempts", [])
    require(len(owners) == len(launches) == 1 and owners[0].get("label") == PROCESS, "group single process")
    owner, launch = owners[0], launches[0]
    ordinary_launch_args(owner["args"], launch["args"])
    require(all(owner[k] == launch[k] for k in ("label", "pid")) and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)], "group clean ordinary launch")
    snapshots = transcript(root, report, owner)
    observations = report["observations"]
    observation_order(report["commands"], observations)
    by_step = {row["step"]: row for row in observations}
    for row in observations:
        require(row["process"] == PROCESS and row["pid"] == owner["pid"] and row["hwnd"] == owner["hwnd"]
                and row["size"] == [880, 520] and row["game_open"] == row["values"]["0"] == row["values"]["43"] == 0, "group unrequested playback or wrong owner")
        nodes = snapshots[row["command"]]
        geometry(nodes, [880, 520]); surface(nodes, row["step"], rows)
        metrics = row["audit_metrics"]
        expected = [1, 2, 2, 1, 2, 1, 3] if row["step"] in OVERVIEW | MEMBERS else [-1 if row["step"] == "home" else 0]*7
        require(metrics == {str(k): v for k, v in zip(METRICS, expected)}, "group actual scan metrics")
    keys = report.get("owned_keys", [])
    require(len(keys) == 2, "group keyboard navigation missing")
    for event, key, before, after in zip(keys, (13, 27), ("group-focused", "keyboard-members"), ("keyboard-members", "keyboard-groups")):
        require(event == dict(label=after, key=key, process=PROCESS, pid=owner["pid"], hwnd=owner["hwnd"],
                command=by_step[before]["command"], physical=False,
                messages=[[0x100, key, 1], [0x101, key, 1 | (1 << 30) | (1 << 31)]]), "group keys not bound to owned native state")
    captures = report["captures"]
    require(len(captures) == 2 and {cap["file"] for cap in captures} == set(CAPTURES), "group capture inventory")
    for cap in captures:
        row = by_step[CAPTURES[cap["file"]]]
        require(cap.get("step") == row["step"] and cap.get("command") == row["command"]
                and cap.get("pid") == row["pid"] and cap.get("capture_hwnd") == row["hwnd"] and cap.get("dpi") == 96, "group capture owner")
        capture_pixels(checked(root, cap), cap)
    return dict(schema=SCHEMA+".readback", commit=commit, passed=True, whole_library_scope=True,
        exact_members=True, source_bytes_preserved=True, retired_commands_refused=True, physical_input_verified=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path); parser.add_argument("commit"); parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    body = json.dumps(verify(args.root, args.commit), ensure_ascii=False, indent=2)+"\n"
    if args.output:
        with args.output.open("w", encoding="utf-8", newline="\n") as stream: stream.write(body)
    print(body, end="")


if __name__ == "__main__": main()
