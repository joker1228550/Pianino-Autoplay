"""Read owned L08 UIA commands, archive bytes and the persisted receiver index.

The native scenario uses two existing original exercises. Worker cancellation
boundaries are tested by Rust regressions; this receipt does not claim physical
input, cancellation during a particular disk write, or final product acceptance.
"""
import argparse
from hashlib import sha256
import io
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess
import zipfile

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from metadata_details_receipt import button
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, VARIANT_TITLE, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS as PERSONAL_FLAGS, ROOT, checked_binary, source_binding as personal_sources, source_tree, skill_bytes
from versions_resume_receipt import capture_pixels, owned_surface, stale_refusal

SCHEMA = "pianino.transfer-operation.native.v1"
PREFIX = "library.transfer."
PROCESS = ("transfer-sender", "transfer-receiver", "transfer-reopened")
FLAGS = (*PERSONAL_FLAGS, "transport_started", "user_profile_modified", "physical_cancel_verified", "full_l08_accepted")
METRICS = tuple(range(250, 261)) + (287,)
CAPTURES = {"transfer-preview-880x520.png": "shown-preview", "transfer-report-880x520.png": "report-saved"}
SOURCES = tuple("rust/crates/neon/src/" + p for p in (
    "bundle.rs", "bundle/retry.rs", "bundle/zip.rs", "bundle/cancellation_tests.rs", "file_identity.rs", "library.rs",
    "win/music.rs", "win/music/transfer.rs", "canvas/transfer.rs", "win/accessibility/transfer.rs",
    "win/accessibility/scene.rs", "win/accessibility/actions.rs")) + tuple("rust/baseline/tools/" + p for p in (
    "transfer_operation_window.py", "transfer_operation_receipt.py", "test_transfer_operation_receipt.py",
    "metadata_details_receipt.py", "versions_resume_receipt.py", "accessibility_client.cs", "accessibility_client.ps1"))


def digest(raw):
    return sha256(raw).hexdigest()


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    for name in SOURCES:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT), "uncommitted L08 source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def index_rows(raw, identities):
    require(56 <= len(raw) <= 16384 and sha256(raw[:-32]).digest() == raw[-32:], "L08 index bounds/digest")
    body, at = raw[:-32], 0
    def take(n):
        nonlocal at
        require(0 <= n <= len(body) - at, "L08 index truncated")
        result, at = body[at:at+n], at+n
        return result
    def number(fmt):
        return struct.unpack("<"+fmt, take(struct.calcsize("<"+fmt)))[0]
    def text():
        return take(number("I")).decode("utf-8", "strict")
    portable = body.startswith(b"PNMUSIC5")
    if portable: take(8)
    schema = take(8)
    require(schema in (b"PNMUSIC1", b"PNMUSIC2"), "L08 unexpected index schema")
    require((number("Q"), number("I"), number("I")) == (max(identities)+1, len(identities), 0), "L08 index scope/identity")
    rows = []
    for ident in identities:
        require((number("Q"), number("B")) == (ident, 0), "L08 changed row identity/favorite")
        source = take(32).hex()
        rows.append(dict(id=ident, digest=source, title=text(), path=text(), portable=portable))
    if schema == b"PNMUSIC2":
        count = number("I")
        require(count <= len(identities), "L08 unexpected annotations")
        seen = set()
        for _ in range(count):
            ident = number("Q")
            require(ident in identities and ident not in seen and number("B") == 0 and number("B") == 0, "L08 changed checked/tags")
            seen.add(ident)
    require(at == len(body), "L08 index trailing content")
    require({(r["title"], r["digest"]) for r in rows} == {
        ("Original nine-note exercise", digest(fixture_bytes())), (VARIANT_TITLE, digest(variant_bytes()))}, "L08 changed source/title")
    return rows


def archive(raw, count):
    require(0 < len(raw) <= 128000, "L08 archive size")
    with zipfile.ZipFile(io.BytesIO(raw)) as z:
        names = z.namelist()
        require(len(names) == len(set(names)) and "library.json" in names and z.testzip() is None, "L08 archive integrity")
        doc = parse_json(z.read("library.json"))
        songs = doc.get("Songs", [])
        require(doc.get("Version") in (1, 2) and len(songs) == count and doc.get("Collections") == [], "L08 archive scope")
        music = [z.read(n) for n in names if n.startswith("songs/") and n.endswith(".mid")]
        require(len(music) == count and sorted(map(digest, music)) == sorted(map(digest, (fixture_bytes(), variant_bytes())[:count])), "L08 archive music differs")
        require(all(n == "library.json" or re.fullmatch(r"songs/[0-9a-f]{32}\.mid", n) for n in names), "L08 unrequested archive members")
        expected = {digest(raw): title for title, raw in (
            ("Original nine-note exercise", fixture_bytes()), (VARIANT_TITLE, variant_bytes()))[:count]}
        identities = set()
        for song in songs:
            entry = song.get("Entry", {})
            ident = entry.get("Id", "")
            require(re.fullmatch(r"[0-9a-f]{32}", ident) is not None and ident not in identities
                    and entry.get("FileName") == ident+".mid", "L08 archive song identity")
            identities.add(ident)
            source = digest(z.read("songs/"+ident+".mid"))
            require(song.get("FileHash") == entry.get("ContentHash") == source and source in expected
                    and entry.get("Title") == expected[source] and entry.get("Tags") == []
                    and entry.get("IsFavourite") is False and entry.get("CheckedInStudio") is False, "L08 archive metadata differs")
    return doc


ACTIONS, BOUNDARIES, STAGES = {}, {}, {}
def action(label, op="invoke", identity=None, *, text="", key=None, step=None, stage=None):
    request = dict(op=op)
    if identity is not None: request["id"] = identity
    if op in ("invoke", "select", "set-value"): request.update(text=text, number=0)
    if key is not None: request["key"] = key
    ACTIONS[label] = request
    if step is not None:
        BOUNDARIES[step] = label
        if stage is not None: STAGES[step] = stage

action(PROCESS[0]+"-bind", "bind", step="sender-home")
action("sender-library", identity="home.music")
action("sender-filter", "set-value", "library.search", text="Original nine")
action("sender-select", "select", "library.song.43", step="sender-filtered")
action("sender-transfer", identity="library.action.archive", step="sender-idle", stage=0)
action("shown-plan", identity=PREFIX+"shown", step="shown-preview", stage=2)
action("keep-apply", "keep", PREFIX+"apply", key="old-apply")
action("cancel-plan", identity=PREFIX+"leave", step="shown-cancelled", stage=0)
action("shown-again", identity=PREFIX+"shown", step="shown-reopened", stage=2)
action("stale-apply", "retained-invoke", key="old-apply", step="stale-refused", stage=2)
action("save-shown", identity=PREFIX+"apply", step="shown-saved", stage=4)
action("full-plan", identity=PREFIX+"full", step="full-preview", stage=2)
action("save-full", identity=PREFIX+"apply", step="full-saved", stage=4)
action("sender-back", identity=PREFIX+"leave", step="sender-returned")
action(PROCESS[1]+"-bind", "bind", step="receiver-home")
action("receiver-library", identity="home.music", step="receiver-empty")
action("receiver-transfer", identity="library.action.archive", step="receiver-idle", stage=0)
action("import-plan", identity=PREFIX+"import", step="import-preview", stage=2)
action("cancel-import", identity=PREFIX+"leave", step="import-cancelled", stage=0)
action("import-again", identity=PREFIX+"import", step="import-reopened", stage=2)
action("commit-import", identity=PREFIX+"apply", step="imported", stage=4)
action("open-report", identity=PREFIX+"last", step="report", stage=6)
action("save-report", identity=PREFIX+"apply", step="report-saved", stage=6)
action("receiver-back", identity=PREFIX+"leave", step="receiver-saved")
action(PROCESS[2]+"-bind", "bind", step="restart-home")
action("restart-library", identity="home.music", step="restart-library")
action("client_quit", "quit")
STEPS = tuple(BOUNDARIES)


def surface(nodes, step):
    if step in STAGES:
        button(nodes, PREFIX+"leave")
        require(PREFIX+"status" in nodes and "library.action.remove" not in nodes, "L08 owned transfer surface")
        if STAGES[step] in (2, 6): button(nodes, PREFIX+"apply")
    elif step.endswith("home"):
        button(nodes, "home.music")
    else:
        button(nodes, "library.action.archive")
        expected = (43,) if step in ("sender-filtered", "sender-returned") else (() if step == "receiver-empty" else (1, 2))
        require({key for key in nodes if key.startswith("library.song.")} == {"library.song."+str(i) for i in expected}, "L08 library rows")
        if expected == (43,):
            require(nodes["library.search"].get("value") == "Original nine", "L08 lost original search")


def command_contract(commands):
    require([c.get("label") for c in commands if c.get("request", {}).get("op") != "snapshot"] == list(ACTIONS), "L08 action sequence")
    attempts, previous = {}, None
    for command in commands:
        label, request = command["label"], command["request"]
        if request.get("op") == "snapshot":
            m = re.fullmatch(r"(.+)-snapshot-([0-9]+)", label)
            require(request == dict(op="snapshot") and m is not None and m[1] in BOUNDARIES
                    and int(m[2]) == attempts.get(m[1], 0) < 20 and previous == BOUNDARIES[m[1]], "L08 snapshot boundary")
            attempts[m[1]] = int(m[2])+1
        else:
            expected = ACTIONS[label]
            if expected["op"] == "bind":
                require(set(request) == {"op", "pid", "hwnd"} and request["op"] == "bind"
                        and all(type(request[k]) is int and request[k] > 0 for k in ("pid", "hwnd")), "L08 bind request")
            else: require(request == expected, "L08 action payload")
            previous = label


def verify_transcript(root, report):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    require(len(replies) == len(commands)+1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "L08 actual transcript")
    current, kept, snapshots = None, None, {}
    for ordinal, (cmd, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        request, result = cmd["request"], reply.get("result")
        require(cmd.get("ordinal") == ordinal and cmd.get("response_bytes") == len(line) and cmd.get("response_sha256") == digest(line), "L08 transcript bytes")
        op = request["op"]
        if op == "retained-invoke":
            require(kept is not None and kept.get("retained_invoke") is True, "L08 retained Apply missing")
            stale_refusal(reply)
        elif op == "snapshot" and not reply.get("ok"):
            stale_refusal(reply)
        else:
            require(reply.get("ok") is True, "L08 native command failed")
            if op == "bind":
                current = next((p for p in report["processes"] if p["label"]+"-bind" == cmd["label"]), None)
                require(current is not None and all(request[k] == current[k] for k in ("pid", "hwnd"))
                        and result.get("process_id") == current["pid"] and result.get("native_window_handle") == current["hwnd"], "L08 owner bind")
            elif op == "snapshot":
                require(current is not None, "L08 unowned snapshot")
                snapshots[ordinal] = tree(result, current["pid"])
                owned_surface(snapshots[ordinal], current)
            elif op == "keep":
                require(current is not None and result.get("automation_id") == PREFIX+"apply"
                        and result.get("process_id") == current["pid"] and result.get("enabled") is True, "L08 wrong retained control")
                kept = result
            else: require(result is True, "L08 action not applied")
    return snapshots


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("source_files") == source_binding(commit) and report.get("execution_completed") is True
            and report.get("clean_exits") == 3 and report.get("cleanup_errors") == [] and report.get("owned_keys") == []
            and report.get("synthetic_bank") is True and "failure" not in report
            and all(report.get(key) is False for key in FLAGS) and 0 < report.get("elapsed_ms", 0) <= 240000, "L08 completion/source/scope")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    expected_files = {"focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
        "source-after.mid", "variant-after.mid", "corrupt-after.mid", "skill-after.json", "sender-before.pnlib", "sender-after.pnlib",
        "shown.zip", "full.zip", "receiver-saved.pnlib", "receiver-reopened.pnlib", "received-original.mid", "received-variant.mid", "report.txt"}
    require(set(files) == expected_files and len(files) == len(report["files"]), "L08 file inventory")
    require(files["original.mid"] == files["source-after.mid"] == files["received-original.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == files["received-variant.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["skill-initial.json"] == files["skill-after.json"] == skill_bytes(), "L08 source changed")
    require(files["sender-before.pnlib"] == files["sender-after.pnlib"] and files["receiver-saved.pnlib"] == files["receiver-reopened.pnlib"], "L08 persisted index changed")
    index_rows(files["sender-before.pnlib"], (43, 44))
    rows = index_rows(files["receiver-saved.pnlib"], (1, 2))
    require(all(PureWindowsPath(row["path"]).stem == row["digest"] for row in rows), "L08 receiver path does not own exact imported source")
    archive(files["shown.zip"], 1); archive(files["full.zip"], 2)
    text = files["report.txt"].decode("utf-8", "strict")
    require(text.startswith("Pianino Studio · Импорт библиотеки\r\n") and "Новых  2" in text and "Уже есть  0" in text, "L08 report counts")
    inputs = parse_json(files["focused-inputs.json"])
    require(all(inputs.get(k) == report.get(k) for k in ("commit", "tree", "exe_sha256", "bank_sha256"))
            and inputs.get("bank_sha256") == BANK_SHA256 and inputs.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and inputs.get("midi_sha256") == digest(fixture_bytes()), "L08 exact binary inputs")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked(root.parent / "bin", dict(file="piano.bin", bytes=3984, sha256=BANK_SHA256))
    owners, launches = report.get("processes", []), report.get("launch_attempts", [])
    require([p.get("label") for p in owners] == list(PROCESS) and len(launches) == 3 and len({p["pid"] for p in owners}) == 3, "L08 three processes")
    for owner, launch in zip(owners, launches):
        require(all(launch.get(k) == owner.get(k) for k in ("label", "pid", "args"))
                and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE and len(owner["args"]) == 6
                and owner["args"][1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
                and owner["args"] == owners[0]["args"]
                and PureWindowsPath(owner["args"][0]).name == "pianino-neon.exe"
                and PureWindowsPath(owner["args"][5]).name == "piano.bin"
                and all(PureWindowsPath(owner["args"][i]).is_absolute()
                        and ".." not in PureWindowsPath(owner["args"][i]).parts for i in (0, 5)), "L08 launch identity")
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], code=0) for p in owners], "L08 clean exits")
    snapshots = verify_transcript(root, report)
    observations = report["observations"]
    require([r.get("step") for r in observations] == list(STEPS), "L08 observation order")
    by_step, previous = {}, 0
    for row in observations:
        step, ordinal = row["step"], row["command"]
        require(type(ordinal) is int and previous < ordinal <= len(report["commands"]) and ordinal in snapshots
                and report["commands"][ordinal-1]["label"].startswith(step+"-snapshot-"), "L08 exact observation snapshot")
        prior = [c["label"] for c in report["commands"][:ordinal-1] if c["request"]["op"] != "snapshot"]
        require(prior[-1] == BOUNDARIES[step], "L08 observation action boundary")
        previous, by_step[step] = ordinal, row
        owner = next(p for p in owners if p["label"] == row["process"])
        require(row["pid"] == owner["pid"] and row["hwnd"] == owner["hwnd"] and row["size"] == [880, 520]
                and row["values"]["0"] == row["values"]["43"] == row["game_open"] == 0, "L08 unexpected transport/owner")
        geometry(snapshots[ordinal], [880, 520]); surface(snapshots[ordinal], step)
        metrics = row["transfer_metrics"]
        require(set(metrics) == {str(k) for k in METRICS} and all(type(v) is int for v in metrics.values()), "L08 metric inventory")
        if step in STAGES:
            require(metrics["250"] == 1 and metrics["251"] == STAGES[step] and metrics["260"] == metrics["287"] == 0, "L08 actual stage/error")
        if step in ("shown-preview", "shown-reopened", "stale-refused", "shown-saved"): require(metrics["252"] == 1, "L08 shown scope")
        if step in ("full-preview", "full-saved", "import-preview", "import-reopened", "imported", "report", "report-saved"): require(metrics["252"] == 2, "L08 complete scope")
        if step in ("imported", "report", "report-saved"): require(metrics["254"] == 2 and metrics["255"] == 0 and metrics["258"] == 1, "L08 actual saved counts")
    require(by_step["report-saved"]["transfer_metrics"]["259"] == 1, "L08 report did not save")
    captures = report["captures"]
    require({c["file"] for c in captures} == set(CAPTURES) and len(captures) == 2, "L08 captures")
    for cap in captures:
        row = by_step[CAPTURES[cap["file"]]]
        require(cap.get("step") == row["step"] and cap.get("command") == row["command"]
                and cap.get("pid") == row["pid"] and cap.get("capture_hwnd") == row["hwnd"] and cap.get("dpi") == 96, "L08 capture owner")
        capture_pixels(checked(root, cap), cap)
    return dict(schema=SCHEMA+".readback", commit=commit, passed=True, scoped_export=True,
        explicit_import=True, preview_cancel_preserved=True, retired_apply_refused=True,
        receiver_reopened=True, physical_cancel_verified=False, full_tz_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path); parser.add_argument("commit"); parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = verify(args.root, args.commit)
    body = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        with args.output.open("w", encoding="utf-8", newline="\n") as stream: stream.write(body)
    print(body, end="")


if __name__ == "__main__": main()
