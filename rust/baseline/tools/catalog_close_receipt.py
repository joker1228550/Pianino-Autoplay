"""Read the two observed catalog write-failure close warnings, never retry a close."""
from hashlib import sha256
from pathlib import Path
import re

from accessibility_receipt import parse_json, require, tree

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.catalog-close-refusal.v1"
CASES = ("duplicate-import", "stale-write")
MAIN_CLASS = "Pianino.Neon.Preview.M1"
PREFIX = "Одно из действий очереди завершилось с ошибкой: "
SUFFIX = " Проверьте очередь. Чтобы выйти, повторите закрытие."
READY = {"ready": True, "apartment": "MTA", "api": "System.Windows.Automation"}
SOURCES = (
    "rust/baseline/tools/catalog_close_window.py",
    "rust/baseline/tools/catalog_close_receipt.py",
    "rust/baseline/tools/catalog_window.ps1",
    "rust/baseline/tools/catalog_receipt.py",
    "rust/baseline/tools/check_window.ps1",
    "rust/baseline/tools/accessibility_window.py",
    "rust/baseline/tools/accessibility_receipt.py",
    "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/accessibility_client.ps1",
    "rust/baseline/tools/browser_window.py",
    "rust/baseline/tools/browser_receipt.py",
    "rust/baseline/tools/desktop_settings_window.py",
    "rust/crates/neon/src/catalog_download.rs",
    "rust/crates/neon/src/win/catalog/downloads.rs",
    "rust/crates/neon/src/win/catalog.rs",
    "rust/crates/neon/src/win/catalog/material.rs",
    "rust/crates/neon/src/win/accessibility/catalog.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs",
    "rust/crates/neon/src/canvas/catalog.rs",
    "rust/crates/neon/src/canvas/catalog/downloads.rs",
)


def file_row(path):
    raw = path.read_bytes()
    return dict(file=path.name, bytes=len(raw), sha256=sha256(raw).hexdigest())


def source_rows():
    return [dict(file=name, sha256=sha256((ROOT / name).read_bytes()).hexdigest())
            for name in SOURCES]


def retained(root, row, name, limit):
    require(isinstance(row, dict) and set(row) == {"file", "bytes", "sha256"}
            and row["file"] == name and type(row["bytes"]) is int
            and 0 <= row["bytes"] <= limit, "Catalog close retained-file identity differs")
    raw = (root / name).read_bytes()
    require(len(raw) == row["bytes"] and sha256(raw).hexdigest() == row["sha256"],
            "Catalog close retained bytes differ: " + name)
    return raw


def warning(snapshot, pid, hwnd):
    nodes = tree(snapshot, pid)
    owner, status = nodes.get("pianino.studio", {}), nodes.get("screen.status", {})
    require(owner.get("native_window_handle") == (hwnd & 0xffffffff)
            and owner.get("class_name") == "Pianino.Semantic",
            "Catalog close UIA root is another window")
    text = status.get("name", "")
    require(status.get("parent") == "pianino.studio" and status.get("control_type") == 50020
            and status.get("offscreen") is False and status.get("bounds_empty") is False
            and text.startswith(PREFIX) and text.endswith(SUFFIX)
            and text[len(PREFIX):-len(SUFFIX)].strip(),
            "Catalog close must expose its exact warning and a nonempty reason")
    return text


def verify(root, commit, exe_sha256, case, queue_sha256, source_sha256, notes):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(case in CASES and re.fullmatch(r"[0-9a-f]{40}", commit)
            and type(notes) is int and notes > 0,
            "Catalog close expected owner contract is invalid")
    require(report.get("schema") == SCHEMA and report.get("case") == case
            and report.get("commit") == commit and report.get("exe_sha256") == exe_sha256
            and report.get("passed") is True and report.get("physical_input") is False
            and report.get("physical_audio") is False and report.get("full_acceptance") is False
            and report.get("source_files") == source_rows(),
            "Catalog close must bind the successful exact source and executable")
    pid, hwnd = report.get("pid"), report.get("hwnd")
    require(type(pid) is int and pid > 0 and type(hwnd) is int and hwnd > 0,
            "Catalog close owner identity is missing")
    expected = dict(pid=pid, hwnd=hwnd, **{"class": MAIN_CLASS}, visible=True,
                    enabled=True, wait_result=258, state="Ready", notes=notes,
                    frame=0, audition=0, dirty=0, catalog_open=int(case == "stale-write"),
                    queue_sha256=queue_sha256, source_sha256=source_sha256)
    observations = report.get("observations")
    require(isinstance(observations, list) and len(observations) == 3,
            "Catalog close needs observations before, immediately after and after UIA")
    for row, phase in zip(observations, ("before", "after-close", "after-uia")):
        require(isinstance(row, dict) and set(row) == set(expected) | {"phase"}
                and row["phase"] == phase
                and all(type(row[key]) is type(value) and row[key] == value
                        for key, value in expected.items()),
                "Catalog close lost its live owner, Ready state, queue or document: " + phase)
    dispatch = dict(api="SendMessageTimeoutW", message=0x10, wp=0, lp=0,
                    timeout_ms=1500, requests=1, result=0)
    require(report.get("dispatch") == dispatch
            and all(type(report["dispatch"][key]) is type(value) for key, value in dispatch.items()),
            "Catalog close must send exactly one synchronous WM_CLOSE")
    raw = retained(root, report.get("transcript"), "accessibility-client-transcript.jsonl", 2 * 1024 * 1024)
    lines = raw.splitlines(keepends=True)
    require(len(lines) == 4 and all(line.endswith(b"\n") for line in lines)
            and parse_json(lines[0]) == READY and report.get("client") == READY
            and report.get("client_exit") == 0 and type(report.get("client_exit")) is int,
            "Catalog close UIA client did not finish its bounded read")
    requests = (("bind", {"op": "bind", "pid": pid, "hwnd": hwnd}),
                ("warning", {"op": "snapshot"}), ("client_quit", {"op": "quit"}))
    commands = report.get("commands")
    require(isinstance(commands, list) and len(commands) == 3,
            "Catalog close UIA transcript has missing or extra actions")
    replies = []
    for index, (row, (label, request), line) in enumerate(zip(commands, requests, lines[1:]), 1):
        require(row == dict(ordinal=index, label=label, request=request,
                            response_bytes=len(line), response_sha256=sha256(line).hexdigest())
                and type(row.get("ordinal")) is int,
                "Catalog close UIA request/reply binding differs")
        reply = parse_json(line)
        require(reply.get("ok") is True, "Catalog close UIA read was refused")
        replies.append(reply)
    bound = replies[0]["result"]
    require(bound.get("process_id") == pid and bound.get("automation_id") == "pianino.studio"
            and bound.get("native_window_handle") == (hwnd & 0xffffffff),
            "Catalog close bound another UIA owner")
    text = warning(replies[1]["result"], pid, hwnd)
    require(report.get("warning") == text, "Catalog close substituted its displayed warning")
    return dict(case=case, pid=pid, hwnd=hwnd, warning=text, passed=True,
                physical_input=False, physical_audio=False, full_acceptance=False)


def verify_pair(proof, root):
    root = Path(root)
    rows = proof["catalog"].get("close_refusals")
    require(isinstance(rows, list) and len(rows) == 2,
            "Catalog requires both explicit write-failure close warnings")
    owners = []
    for row, case, queue in zip(rows, CASES, ("catalog-saved-queue.json", "catalog-stale-queue.json")):
        name = f"catalog-close-{case}"
        require(isinstance(row, dict) and set(row) == {"case", "file", "bytes", "sha256",
                                                    "second_close_pid", "second_close_exit_code"}
                and row["case"] == case and row["file"] == name + "/check.json",
                "Catalog close receipt list was replaced or reordered")
        reference = {key: row[key] for key in ("file", "bytes", "sha256")}
        reference["file"] = "check.json"
        retained(root / name, reference, "check.json", 256 * 1024)
        result = verify(root / name, proof["commit"], proof["exe_sha256"], case,
                        sha256((root / queue).read_bytes()).hexdigest(), proof["midi_sha256"],
                        proof["catalog"]["document"]["initial_notes"])
        require(type(row["second_close_pid"]) is int and row["second_close_pid"] == result["pid"]
                and type(row["second_close_exit_code"]) is int and row["second_close_exit_code"] == 0,
                "Catalog second explicit close did not cleanly exit the same process")
        owners.append(result["pid"])
    require(owners[0] != owners[1], "Catalog restart reused the original process")
