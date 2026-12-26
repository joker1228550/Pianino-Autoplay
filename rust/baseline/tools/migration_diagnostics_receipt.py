#!/usr/bin/env python3
"""Independent bounded readback of a rejected three-object migration plan.

The native process must produce the rejection, show every page and preserve the
source. This reader executes no PE and never treats a rejected plan as success.
"""
import argparse
from collections import Counter
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import tempfile

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, checked, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels
from import_ui_barrier import validate_retry, verify_barriers

SCHEMA = "pianino.migration-diagnostics.native.v1"
SUBDIR = "migration-diagnostics"
INTRO = "Pianino · предварительная инвентаризация (без записи)"
BLOCKED = "Состояние: Нужно проверить. Ни один файл не записан. План не разрешает активацию."
HEADER, END = "PIANINO-LIBRARY-CHECK-1", "END-PIANINO-LIBRARY-CHECK-1"
PAGE_LINES = 11
IDS = tuple(f"{n:032x}" for n in range(1, 4))
MISSING = "Необычный, отсутствующий или заблокированный файл."
COVER = "Сведения или обложка отсутствуют."
SUMMARY = "Записей: 3 · исходников проверено: 3 · готовы: 1 · с ошибками: 2"
SUMMARY_NOTICE = "Копия не создана. Откройте причины отказа.\n" + SUMMARY
FLAGS = ("physical_input", "physical_sound", "physical_game", "full_corpus", "user_playlist",
         "inference", "musical_acceptance", "production_acceptance", "profile_activated")
STEPS = ("home", "selected", "blocked", "page1", "page2", "key_previous", "key_next", "returned")
FRAMES = ("blocked", "page1", "page2", "returned")
METRICS = (0, 43, 315, 850, 851, 852, 853, 854, 855, 857)
ACTIONS = (("open_import", "home.import"), ("select_source", "import.source"),
           ("select_destination", "import.destination"), ("check_plan", "import.proceed"),
           ("open_details", "import.diagnostics.open"),
           ("disabled_previous", "import.diagnostics.previous_page"),
           ("next_page", "import.diagnostics.next_page"), ("back_to_plan", "import.back"))


BARRIERS = (("select_source","import.source","folder","OldApp"),
            ("select_destination","import.destination","folder","Destination"))


def sources():
    return tuple(dict.fromkeys((*appearance_sources(),
        "rust/baseline/tools/migration_diagnostics_window.py",
        "rust/baseline/tools/migration_diagnostics_receipt.py",
        "rust/baseline/tools/import_ui_barrier.py",
        "rust/fixtures/t08-tail.autoplay", "rust/fixtures/t05-streams.autoplay",
        ".github/workflows/pianino-migration-diagnostics-focused.yml")))


def fixture_files():
    first = (ROOT / "rust/fixtures/t08-tail.autoplay").read_bytes()
    second = (ROOT / "rust/fixtures/t05-streams.autoplay").read_text(encoding="utf-8").replace(
        '"SourceDurationMs"', '"OriginalMidiSha256":"' + "1" * 64 + '","SourceDurationMs"').encode()
    third = b"Version: 3.0\nDELAYS\n0\nCUSTOM NOTES\n0\nSPEEDS\n100\n50\nNOTES\n3\nabc"
    tracks = [first, second, third]
    entries = []
    for i, raw in enumerate(tracks):
        row = dict(Id=IDS[i], FileName=IDS[i] + ".autoplay", Title="Synthetic migration object",
                   ContentHash=digest(raw))
        if i < 2: row["HasCover"] = True
        if i == 1: row["OriginalMidiSha256"] = "1" * 64
        entries.append(row)
    index = dict(Version=1, LegacyImported=True, Repeat="None", Shuffle=False, Entries=entries, Trash=[])
    settings = dict(Format=1, Application="Tower_Unite_Instrument_Autoplayer.Properties.Settings",
                    Release="3.18.7", Values={})
    return {"UserData/settings.json": json.dumps(settings, separators=(",", ":")).encode(),
            "UserData/playlist/library.json": json.dumps(index, separators=(",", ":")).encode(),
            **{"UserData/playlist/" + identity + ".autoplay": raw for identity, raw in zip(IDS, tracks)}}


def inventory(folder):
    folder = Path(folder)
    require(folder.is_dir() and not folder.is_symlink(), "migration retained directory")
    found = {}
    for path in sorted(folder.rglob("*")):
        require(not path.is_symlink(), "migration linked fixture")
        if path.is_file():
            require(path.stat().st_size <= 1024 * 1024, "migration fixture file bound")
            raw = path.read_bytes()
            found[path.relative_to(folder).as_posix()] = dict(bytes=len(raw), sha256=digest(raw))
    return found


def expected_records():
    files = fixture_files()
    rows = []
    for i, identity in enumerate(IDS):
        raw = files["UserData/playlist/" + identity + ".autoplay"]
        notes = len(parse_json(raw.split(b"\n", 1)[1])["TimedNotes"]) if i < 2 else 3
        issues = ([] if i == 2 else [("metadata", COVER)] if i == 0 else
                  [("original", MISSING), ("metadata", COVER)])
        rows.append(dict(id=identity, bytes=len(raw), sha256=digest(raw), notes=notes, issues=issues))
    return rows


def report_wire():
    lines = [HEADER, "index=ready", "notes=0", "records=3"]
    for row in expected_records():
        lines.append("record={id};{bytes};{sha256};{notes};".format(**row) + str(len(row["issues"])))
        lines.extend(f"issue={kind};{reason}" for kind, reason in row["issues"])
    return lines + [END]


def decode_plan(raw, exit_code):
    require(type(exit_code) is int and exit_code == 3 and isinstance(raw, bytes)
            and 0 < len(raw) <= 16 * 1024 * 1024 and raw.endswith(b"\n"), "migration expected rejected outcome")
    lines = raw.decode("utf-8").splitlines()
    require(lines[0] == INTRO and lines[-1] == BLOCKED
            and sum(s.startswith("Состояние: ") for s in lines) == 1
            and sum(s.startswith("План SHA-256: ") for s in lines) == 1
            and re.fullmatch("План SHA-256: [0-9a-f]{64}", lines[-2]), "migration full plan protocol")
    require(lines.count(HEADER) == lines.count(END) == 1, "migration unique report")
    start, stop = lines.index(HEADER), lines.index(END)
    require(0 < start < stop < len(lines) - 2 and lines[start:stop+1] == report_wire(),
            "migration every source/dependency and complete valid record")
    require(SUMMARY in lines and not any("Нет проверенного активного индекса" in s for s in lines),
            "migration dependency failure is not missing index")
    return lines[-2].split(": ", 1)[1]


def pages():
    rows = expected_records()
    def heading(index):
        row = rows[index]
        return [f"Запись {index+1} · ID {row['id']}",
                f"Исходник проверен: {row['bytes']} байт; {row['notes']} нот."]
    # Explicit native expectations, independent of the Rust pagination code.
    # The final record must start on page two together with all its details.
    metadata = ["Сведения и обложка: Сведения или обложка", "отсутствуют."]
    return [heading(0) + metadata + heading(1) +
            ["Оригинал MIDI: Необычный, отсутствующий или", "заблокированный файл."] + metadata,
            heading(2) + ["Все необходимые вложения проверены."]]


def geometry(nodes):
    rx, ry, rw, rh = nodes["pianino.studio"]["bounds"]
    require((rw, rh) == (880, 520), "migration compact client size")
    active = []
    for key, node in nodes.items():
        if key == "pianino.studio" or node["offscreen"]: continue
        x, y, w, h = node["bounds"]
        require(w > 0 and h > 0 and rx <= x and ry <= y and x+w <= rx+rw+1 and y+h <= ry+rh+1,
                "migration visible control is outside client: " + key)
        if node["control_type"] in (50000, 50002): active.append((key, node["parent"], node["bounds"]))
    for i, (key, parent, (x, y, w, h)) in enumerate(active):
        for other, other_parent, (a, b, c, d) in active[:i]:
            if parent != other_parent: continue
            require(x+w <= a or a+c <= x or y+h <= b or b+d <= y,
                    "migration actionable controls overlap: " + key + "/" + other)


def status_contract(nodes, page=None):
    geometry(nodes)
    if page is None:
        require(nodes["import.status"]["name"] == SUMMARY_NOTICE
                and nodes["import.diagnostics.open"]["enabled"]
                and nodes["import.proceed"]["name"] == "Проверить план"
                and "import.diagnostics.next_page" not in nodes, "migration rejected summary still offers checking only")
    else:
        expected = f"Причины отказа · страница {page+1} из 2\n" + "\n".join(pages()[page])
        require(nodes["import.status"]["name"] == expected and "import.proceed" not in nodes
                and "import.diagnostics.open" not in nodes and nodes["import.back"]["enabled"]
                and nodes["import.diagnostics.previous_page"]["enabled"] == (page == 1)
                and nodes["import.diagnostics.next_page"]["enabled"] == (page == 0),
                "migration complete bounded report page and blocked staging")


def startup_contract(value):
    require(isinstance(value, dict) and set(value) == {"phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"}
            and value["phase"] == "client-bootstrap" and type(value["timeout_ms"]) is int
            and value["timeout_ms"] == 45000 and type(value["startup_ms"]) is int
            and 0 <= value["startup_ms"] <= value["timeout_ms"] and type(value["pid"]) is int
            and value["pid"] > 0 and value["exit_code"] is None and value["ready"] is True,
            "migration separately bounded actual UIA bootstrap")


def verify(path, exe, bank, commit):
    root = Path(path); report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and all(report.get(k) is False for k in FLAGS)
            and report.get("cleanup_errors") == [], "migration source/status/scope")
    require(origin(root, report, exe, bank, commit) is False, "migration focused origin")
    require(report.get("source_files") == [dict(file=name, bytes=len((ROOT/name).read_bytes()),
            sha256=digest((ROOT/name).read_bytes())) for name in sources()], "migration exact dynamic source closure")
    expected = {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in fixture_files().items()}
    for stage in ("before", "after"):
        require(inventory(root / stage) == expected and report.get("source_" + stage) == expected,
                "migration exact preserved source: " + stage)
    require(report.get("destination_files") == [] and report.get("candidate_created") is False,
            "migration rejected UI wrote a candidate")
    cli = report.get("cli", {})
    require(type(cli.get("pid")) is int and cli["pid"] > 0 and type(cli.get("duration_ms")) is int
            and 0 <= cli["duration_ms"] < 30000 and cli.get("worker_sha256") == report["worker_sha256"]
            and cli.get("mode") == "--plan" and checked(root, cli.get("stderr", {})) == b"",
            "migration actual bounded production CLI")
    plan_hash = decode_plan(checked(root, cli.get("stdout", {})), cli.get("exit_code"))
    owner = report.get("process", {})
    require(owner.get("ci") is True and type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and owner.get("image_sha256") == report["exe_sha256"]
            and report.get("clean_exits") == 1 and report.get("process_exit") == dict(pid=owner["pid"], code=0),
            "migration owned process clean lifetime")
    startup_contract(report.get("client_startup"))
    lines = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]; commands = report.get("commands", [])
    require(20 <= len(commands) <= 128 and len(replies) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0, "migration real UIA transcript")
    require(commands[0]["request"] == dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"])
            and commands[-1]["request"] == dict(op="quit"), "migration sole process binding")
    snapshots, labels, invokes = {}, set(), []
    for i, row in enumerate(commands, 1):
        request = row.get("request", {}); label = row.get("label"); op = request.get("op")
        require(row.get("ordinal") == i and isinstance(label, str) and label not in labels
                and row.get("response_bytes") == len(lines[i]) and row.get("response_sha256") == digest(lines[i]),
                "migration exact observed UIA response")
        labels.add(label)
        require(op in ("bind", "snapshot", "invoke", "keep", "retained", "quit")
                and (op != "bind" or i == 1) and (op != "quit" or i == len(commands)), "migration UIA operations")
        error = {"disabled_previous": "System.Windows.Automation.ElementNotEnabledException",
                 "stale_plan_action": "System.Windows.Automation.ElementNotAvailableException"}.get(label)
        if op == "snapshot" and replies[i].get("ok") is False:
            validate_retry(commands,i,replies,STEPS,BARRIERS)
            continue
        require(replies[i].get("ok") is (error is None) and (error is None or replies[i].get("error") == error),
                "migration actual negative action outcome")
        if op == "invoke": invokes.append((label, request.get("id")))
        if op == "snapshot": snapshots[i] = tree(replies[i]["result"], owner["pid"])
        if op == "keep": require(label == "retain_plan_action" and request == dict(op="keep", id="import.proceed", key="old-plan"), "migration retained original action")
        if op == "retained": require(label == "stale_plan_action" and request == dict(op="retained", key="old-plan"), "migration stale action identity")
    require(invokes == list(ACTIONS) and {"retain_plan_action", "stale_plan_action"} <= labels, "migration explicit product action sequence")
    verify_barriers(report,commands,snapshots,owner,BARRIERS)
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "migration complete navigation sequence")
    previous = 0
    for row in observations:
        command = row.get("command"); step = row["step"]
        require(type(command) is int and command > previous and command in snapshots
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and commands[command-1]["label"].startswith(step + "_snapshot_"), "migration observation provenance")
        previous = command; nodes = snapshots[command]; geometry(nodes)
        values = row.get("values", {})
        require(set(values) == set(map(str, METRICS)) and all(type(v) is int for v in values.values())
                and values["0"] == values["43"] == 0, "migration no playback")
        if step == "home": require("home.import" in nodes and values["850"] == 0, "migration home entry")
        elif step == "selected": require(values["850"] == 1 and values["853"] == values["854"] == values["855"] == 0, "migration no prior approval")
        else:
            require(values["850"] == values["855"] == 1 and values["851"] == values["852"] == values["853"] == values["854"] == 0,
                    "migration rejected plan never ready/created")
            page = {"page1": 0, "page2": 1, "key_previous": 0, "key_next": 1}.get(step)
            status_contract(nodes, page)
    keyboard = report.get("keyboard", [])
    require([(r.get("label"), r.get("key")) for r in keyboard] == [("page_up", 33), ("page_down", 34)], "migration real keyboard navigation")
    stages = {r["step"]: r for r in observations}
    for row, before, after in zip(keyboard, ("page2", "key_previous"), ("key_previous", "key_next")):
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"] and row.get("physical") is False
                and stages[before]["command"] <= row.get("command", -1) < stages[after]["command"], "migration owned keyboard boundary")
    frames = report.get("captures", [])
    require([r.get("step") for r in frames] == list(FRAMES), "migration actual report frames")
    for frame in frames:
        require(frame.get("file") == frame["step"] + ".png" and frame.get("command") == stages[frame["step"]]["command"]
                and frame.get("pid") == owner["pid"] and frame.get("hwnd") == owner["hwnd"]
                and (frame.get("width"), frame.get("height"), frame.get("dpi")) == (880, 520, 96)
                and frame.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "migration frame ownership")
        _, _, rgb = png_pixels(checked(root, frame), (880, 520))
        require(len(Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 8, "migration blank frame")
    return dict(schema="pianino.migration-diagnostics.readback.v1", passed=True, commit=commit,
                objects=3, valid=1, independent_dependency_failures=3, pages=2, frames=len(frames),
                commands=len(commands), plan_sha256=plan_hash, source_files=len(sources()),
                native=True, source_preserved=True, staging_blocked=True, musical_acceptance=False)


def negative_controls(path, exe, bank, commit):
    root = Path(path); original = parse_json((root / "check.json").read_bytes())
    changes = [lambda v: v.update(passed=False), lambda v: v.update(commit="0"*40),
        lambda v: v.update(production_acceptance=True), lambda v: v["source_files"].pop(),
        lambda v: v["cli"].update(exit_code=0), lambda v: v["cli"].update(pid=0),
        lambda v: v.update(source_after={}), lambda v: v.update(candidate_created=True),
        lambda v: v.update(destination_files=["candidate"]), lambda v: v.update(clean_exits=0),
        lambda v: v["process"].update(pid=0), lambda v: v.update(commands=v["commands"][:-1]),
        lambda v: v.update(observations=v["observations"][:-1]), lambda v: v.update(captures=v["captures"][:-1]),
        lambda v: v.update(keyboard=[]), lambda v: v["client_startup"].update(timeout_ms=12000),
        lambda v: v["client_startup"].update(startup_ms=45001), lambda v: v["client_startup"].update(ready=False),
        lambda v: v["observations"][2]["values"].update({"853": 1}),
        lambda v: v["observations"][3].update(command=v["observations"][2]["command"]),
        lambda v: v["transition_barriers"].pop(),
        lambda v: v["transition_barriers"][0].update(after=0)]
    count = 0
    with tempfile.TemporaryDirectory(prefix="pn-migration-reader-") as directory:
        clone = Path(directory) / "proof"; shutil.copytree(root, clone)
        for change in changes:
            value = copy.deepcopy(original); change(value)
            (clone / "check.json").write_text(json.dumps(value), encoding="utf-8")
            try: verify(clone, exe, bank, commit)
            except (ValueError, KeyError, TypeError, IndexError): count += 1
            else: raise ValueError("migration corrupt report accepted")
        (clone / "check.json").write_text(json.dumps(original), encoding="utf-8")
        for name in (original["cli"]["stdout"]["file"], original["transcript"]["file"], FRAMES[1]+".png"):
            target = clone / name; saved = target.read_bytes(); target.write_bytes(saved[:-1] + bytes([saved[-1] ^ 1]))
            try: verify(clone, exe, bank, commit)
            except (ValueError, KeyError, TypeError, IndexError): count += 1
            else: raise ValueError("migration corrupt retained bytes accepted")
            finally: target.write_bytes(saved)
    return count


def self_test():
    wire = "\n".join([INTRO, SUMMARY, *report_wire(),
        "Активный индекс выбран, но его записи или вложения не прошли проверку.",
        "План SHA-256: " + "a"*64, BLOCKED]) + "\n"
    raw = wire.encode(); require(decode_plan(raw, 3) == "a"*64 and len(pages()) == 2, "migration synthetic control")
    require(list(map(len, pages())) == [10, 3] and all(len(s) <= 48 for page in pages() for s in page)
            and pages()[1][0] == f"Запись 3 · ID {IDS[2]}", "migration explicit native page identities")
    mutations = [(raw, code) for code in (None, 0, 1, 2, 4)] + [(v.encode(), 3) for v in (
        wire.replace(INTRO, "wrong"), wire.replace(BLOCKED, "success"), wire + "extra\n",
        wire.replace("records=3", "records=2"), wire.replace("index=ready", "index=missing"),
        wire.replace("issue=original;" + MISSING + "\n", ""),
        wire.replace("issue=metadata;" + COVER + "\n", "", 1),
        wire.replace(IDS[2], IDS[1]), wire.replace(HEADER, HEADER + "\n" + HEADER),
        wire.replace("готовы: 1", "готовы: 3"), wire[:-1])]
    for value, code in mutations:
        try: decode_plan(value, code)
        except (ValueError, IndexError): pass
        else: raise ValueError("migration negative plan protocol accepted")
    return dict(passed=True, synthetic_protocol_negatives=len(mutations), native_executed=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("args", nargs="*"); parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.self_test: result = self_test()
    else:
        require(len(args.args) == 4, "receipt requires DIRECTORY EXE BANK COMMIT")
        result = verify(*args.args)
        if args.negative_controls: result["negative_controls"] = negative_controls(*args.args)
    encoded = json.dumps(result, ensure_ascii=False, sort_keys=True) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")
