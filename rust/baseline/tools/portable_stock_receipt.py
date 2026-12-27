"""Read the complete owned stock/history keyboard route without running an EXE.

V2 records the observed Home Tab cycle. Historical V1 receipts and their exact
seven-Tab reader are unchanged. Read retries can observe retired UIA providers;
they never repeat a key, change focus, invoke a control or select a destination.
"""
from hashlib import sha256
import json
from pathlib import Path
import re

from accessibility_receipt import parse_json, require, tree

SCHEMA = "pianino.stock-transfer.keyboard.v2"
TARGET = "home.import"
MAX_TABS = 32
SNAPSHOT_ATTEMPTS = 20
CLIENT_COMMAND_LIMIT = 8192
OWNERS = (("Pianino128", 1), ("PianinoResults", 2))
STEPS = ("tab", "source", "destination_tab", "preview", "preview_ready", "cancelled",
         "proceed_tab", "copied", "overwrite", "overwrite_refused", "returned_home")
KEYS_AFTER_HOME = (13, 13, 13, 9, 13, 13, 27, 9, 13, 13, 13, 13, 13, 27)
METRICS = (0, 43, 315, 317, 318, 319, 320, 321, 323)
HOME_METRICS = (0, 43, 315, 317)
HOME_VALUES = {"0": 0, "43": 0, "315": 1, "317": 0}
STALE = "System.Windows.Automation.ElementNotAvailableException"
STALE_HRESULT = -2147220991
# Per owner: bind, four focused controls, eleven transfer reads, plus at most
# thirty-three Home observations with twenty reads each. One final client quit.
MAX_UIA_COMMANDS = len(OWNERS) * (16 + (MAX_TABS + 1) * SNAPSHOT_ATTEMPTS) + 1


def bounds():
    return dict(tabs=MAX_TABS, snapshot_attempts=SNAPSHOT_ATTEMPTS,
                maximum_commands=MAX_UIA_COMMANDS, client_commands=CLIENT_COMMAND_LIMIT)


def snapshot_reply(reply):
    if reply.get("ok") is True:
        require(isinstance(reply.get("result"), dict), "Stock Home snapshot is missing")
        return True
    require(reply.get("ok") is False and reply.get("error") == STALE
            and reply.get("hresult") == STALE_HRESULT and "result" not in reply,
            "Stock Home read failed for a non-transient reason")
    return False


def home_focus(snapshot, pid):
    nodes = tree(snapshot, pid)
    target = nodes.get(TARGET, {})
    require(target.get("enabled") is True and target.get("offscreen") is False
            and target.get("focusable") is True and target.get("control_type") == 50000
            and 10000 in target.get("patterns", []),
            "Stock Import is not an enabled visible Home keyboard action")
    require(not any(name.startswith("import.") for name in nodes),
            "Stock Home Tab navigation opened Transfer early")
    focused = [name for name, node in nodes.items()
               if name != "pianino.studio" and node.get("focused") is True]
    require(len(focused) <= 1, "Stock Home exposes ambiguous semantic focus")
    if not focused:
        require(snapshot["focused"] in ("", "pianino.studio"),
                "Stock Home focus is absent from its owned tree")
        return None
    identity = focused[0]
    node = nodes[identity]
    require(snapshot["focused"] == identity and node.get("enabled") is True
            and node.get("offscreen") is False and node.get("focusable") is True,
            "Stock Home focus is not an enabled visible owned control")
    return identity


def _descriptor(row, raw, filename):
    require(isinstance(row, dict) and row.get("file") == filename
            and type(row.get("bytes")) is int and row["bytes"] == len(raw)
            and row.get("sha256") == sha256(raw).hexdigest(),
            "Stock client log bytes or filename differ")


def verify(report, transcript, stderr):
    require(report.get("schema") == SCHEMA and report.get("passed") is True
            and "failure" not in report, "Stock V2 native proof did not complete")
    require(isinstance(report.get("commit"), str)
            and re.fullmatch(r"[0-9a-f]{40}", report["commit"]), "Stock source commit is invalid")
    for key in ("exe_sha256", "worker_sha256", "portable_sha256"):
        require(isinstance(report.get(key), str) and re.fullmatch(r"[0-9a-f]{64}", report[key]),
                "Stock executable or Portable binding is missing")
    require(all(report.get(key) is False for key in
                ("physical_input", "physical_playback_verified", "release_accepted")),
            "Stock proof escalates its software-only scope")
    require(report.get("bounds") == bounds() and MAX_UIA_COMMANDS <= CLIENT_COMMAND_LIMIT,
            "Stock Home or client bound differs")
    require(type(report.get("clean_exits")) is int and report["clean_exits"] == len(OWNERS)
            and type(report.get("client_exit")) is int and report["client_exit"] == 0,
            "Stock processes did not exit cleanly")
    owners = report.get("processes", [])
    require(isinstance(owners, list) and
            [(row.get("name"), row.get("tab")) for row in owners] == list(OWNERS),
            "Stock GUI process coverage differs")
    require(all(type(row.get(key)) is int and row[key] > 0
                for row in owners for key in ("pid", "hwnd")), "Stock GUI owner is invalid")
    require(all(type(row.get("tab")) is int for row in owners), "Stock GUI tab type differs")
    require(len({row["pid"] for row in owners}) == len(OWNERS), "Stock GUI process was reused")
    startup = report.get("client_startup", {})
    require(startup.get("phase") == "client-bootstrap" and startup.get("ready") is True
            and type(startup.get("timeout_ms")) is int and startup["timeout_ms"] == 45000
            and type(startup.get("startup_ms")) is int and 0 <= startup["startup_ms"] <= 45000
            and type(startup.get("pid")) is int and startup["pid"] > 0
            and startup.get("exit_code") is None and "error" not in startup,
            "Stock client bootstrap differs")
    _descriptor(report.get("transcript"), transcript,
                "accessibility-client-portable-stock-transcript.jsonl")
    _descriptor(report.get("stderr"), stderr, "accessibility-client-portable-stock-stderr.txt")
    require(0 < len(transcript) <= 32 << 20 and len(stderr) <= 1 << 20,
            "Stock client log bound exceeded")
    lines = transcript.splitlines(keepends=True)
    require(lines and all(line.endswith(b"\n") and len(line) <= 1 << 20 for line in lines),
            "Stock client transcript framing differs")
    replies = [parse_json(line) for line in lines]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(replies[0] == report.get("client") == ready, "Stock proof lacks the actual UIA client")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and 0 < len(commands) <= MAX_UIA_COMMANDS
            and len(replies) == len(commands) + 1, "Stock UIA reply count differs")
    for index, command in enumerate(commands, 1):
        require(type(command.get("ordinal")) is int and command["ordinal"] == index
                and type(command.get("response_bytes")) is int
                and command["response_bytes"] == len(lines[index])
                and command.get("response_sha256") == sha256(lines[index]).hexdigest(),
                "Stock command ordinal or response bytes differ")
    cursor = 0

    def consume(label, request, *, transient=False):
        nonlocal cursor
        require(cursor < len(commands), "Stock command is missing: " + label)
        command = commands[cursor]
        require(command.get("label") == label and command.get("request") == request,
                "Stock command order or operation differs: " + label)
        cursor += 1
        reply = replies[cursor]
        if not transient:
            require(reply.get("ok") is True, "Stock UIA command failed: " + label)
        return reply

    navigation = report.get("navigation", [])
    require(isinstance(navigation, list) and len(navigation) == len(OWNERS),
            "Stock Home navigation coverage differs")
    observations = report.get("observations", [])
    require(isinstance(observations, list) and
            [(row.get("name"), row.get("step")) for row in observations] ==
            [(owner["name"], step) for owner in owners for step in STEPS],
            "Stock transfer observation coverage differs")
    expected_keyboard = []
    transient_reads = 0
    for owner, route in zip(owners, navigation, strict=True):
        name, pid, hwnd, tab = (owner[key] for key in ("name", "pid", "hwnd", "tab"))
        bound = consume(name + "_bind", dict(op="bind", hwnd=hwnd, pid=pid)).get("result", {})
        require(bound.get("process_id") == pid and bound.get("automation_id") == "pianino.studio",
                "Stock client bound another native window")
        require({key: route.get(key) for key in ("name", "pid", "hwnd")} ==
                {key: owner[key] for key in ("name", "pid", "hwnd")},
                "Stock Home navigation owner differs")
        visits = route.get("observations", [])
        require(isinstance(visits, list) and 1 <= len(visits) <= MAX_TABS + 1,
                "Stock Home navigation is missing or unbounded")
        previous, seen = None, set()
        for ordinal, visit in enumerate(visits):
            require(type(visit.get("ordinal")) is int and visit["ordinal"] == ordinal
                    and type(visit.get("command")) is int and cursor < visit["command"] <= len(commands)
                    and type(visit.get("keyboard")) is int
                    and visit["keyboard"] == len(expected_keyboard) + ordinal
                    and visit.get("values") == HOME_VALUES
                    and all(type(value) is int for value in visit["values"].values()),
                    "Stock Home observation is not bound to its key and snapshot")
            last = visit["command"]
            attempts = last - cursor
            require(1 <= attempts <= SNAPSHOT_ATTEMPTS, "Stock Home snapshot attempt bound differs")
            focused = None
            for attempt in range(attempts):
                reply = consume(f"{name}_home_{ordinal}_snapshot_{attempt}", dict(op="snapshot"),
                                transient=True)
                accepted = snapshot_reply(reply)
                if not accepted:
                    transient_reads += 1
                    require(cursor != last, "Stock Home navigation ended on a retired provider")
                    continue
                focused = home_focus(reply["result"], pid)
                if cursor != last:
                    require(ordinal > 0 and focused == previous,
                            "Stock Home navigation ignored an already changed focus")
            require(focused == visit.get("focused") and
                    (ordinal == 0 or focused is not None and focused != previous),
                    "Stock Tab did not change the observed semantic focus")
            require(focused is None or focused not in seen, "Stock Home Tab focus cycled")
            if focused is not None:
                seen.add(focused)
            require((focused == TARGET) == (ordinal == len(visits) - 1),
                    "Stock Enter was not gated by the final Home Import focus")
            previous = focused
        keys = (9,) * (len(visits) - 1) + KEYS_AFTER_HOME
        expected_keyboard.extend(dict(name=name, pid=pid, hwnd=hwnd, key=key) for key in keys)
        focus = {"tab": "import.stock" if tab == 1 else "import.results",
                 "source": "import.source", "preview": "import.proceed", "overwrite": "import.proceed"}
        for row in (row for row in observations if row["name"] == name):
            step = row["step"]
            require(row.get("pid") == pid and row.get("hwnd") == hwnd,
                    "Stock transfer observation owner differs")
            if step in focus:
                reply = consume(name + "_" + step + "_focus",
                                dict(op="focus", id=focus[step], text="", number=0))
                require(reply.get("result") is True, "Stock focus was not acknowledged")
            snapshot = consume(name + "_" + step, dict(op="snapshot"))["result"]
            require(type(row.get("command")) is int and row["command"] == cursor,
                    "Stock transfer observation uses another snapshot")
            nodes = tree(snapshot, pid)
            values = row.get("values", {})
            require(set(values) == {str(key) for key in METRICS}
                    and all(type(value) is int for value in values.values()),
                    "Stock metric inventory or type differs")
            require(values["0"] == values["43"] == 0 and values["315"] == 1,
                    "Stock transfer started playback or activated a document")
            if step == "returned_home":
                require(values["317"] == 0 and TARGET in nodes
                        and not any(key.startswith("import.") for key in nodes),
                        "Stock transfer failed to return Home")
                continue
            require(values["317"] == 1 and values["318"] == 0
                    and values["323"] == (0 if step == "tab" else tab),
                    "Stock transfer tab or worker ownership differs")
            require((values["319"], values["320"], values["321"]) ==
                    (int(step == "preview_ready"), int(step == "overwrite_refused"),
                     int(step in ("copied", "overwrite"))),
                    "Stock preview, cancellation, copy or overwrite refusal differs")
            require(not any(key.startswith("import.draft.") for key in nodes),
                    "Stock transfer entered the draft route")
            expected_focus = dict(focus, destination_tab="import.destination",
                                  proceed_tab="import.proceed").get(step)
            if expected_focus:
                node = nodes.get(expected_focus, {})
                require(snapshot["focused"] == expected_focus and node.get("focused") is True
                        and node.get("enabled") is True and node.get("focusable") is True
                        and node.get("offscreen") is False, "Stock transfer keyboard focus differs")
    require(consume("client_quit", dict(op="quit")).get("result") is True,
            "Stock client did not acknowledge quit")
    require(cursor == len(commands) and report.get("keyboard") == expected_keyboard,
            "Stock Enter, Tab or Escape route differs")
    return dict(schema="pianino.stock-transfer.keyboard-readback.v2", passed=True,
                commit=report["commit"], portable_sha256=report["portable_sha256"],
                processes=len(owners), commands=len(commands), observations=len(observations),
                home_tabs=[len(route["observations"]) - 1 for route in navigation],
                transient_reads=transient_reads, keyboard_events=len(expected_keyboard),
                physical_input=False, physical_playback_verified=False, release_accepted=False)


def verify_files(path):
    path = Path(path)
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 2 << 20,
            "Stock report is absent, linked or oversized")
    report = parse_json(path.read_bytes())
    raw = {}
    for key, maximum in (("transcript", 32 << 20), ("stderr", 1 << 20)):
        name = report.get(key, {}).get("file")
        require(isinstance(name, str) and Path(name).name == name and name not in (".", ".."),
                "Stock log filename is invalid")
        source = path.parent / name
        require(source.is_file() and not source.is_symlink() and source.stat().st_size <= maximum,
                "Stock client log is absent, linked or oversized")
        raw[key] = source.read_bytes()
    return verify(report, raw["transcript"], raw["stderr"])


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify_files(args.report), sort_keys=True))
