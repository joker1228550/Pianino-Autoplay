"""Independent retained-byte reader for one explicitly confirmed D02 replacement.

The old destination is a declared local, nonmusical fixture. Only the Windows
application publishes the new project and backup. This bounded route does not
exercise a concurrent filesystem writer or cancellation during publication.
"""
import argparse
from collections import Counter
import json
from pathlib import Path, PureWindowsPath
import re
import stat
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_pixels
from document_export_receipt import (FORMATS, VERSIONS, STAMP, current, project,
    source_binding as export_sources)
from metadata_details_receipt import decode_index
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, SCHEMA as INPUT_SCHEMA, variant_bytes
from r2_personal_assist_receipt import FLAGS, ROOT, checked_binary, digest, source_tree
from score_fragment_receipt import button, library_song, owned_surface, stale_refusal

SCHEMA = "pianino.d02-document-replace.native.v1"
PROCESS = "replacement"
TARGET = "replace-target.pianino"
INITIAL = (b"Pianino D02.A003 explicit existing-target fixture.\n"
           b"These are old, nonmusical bytes; only confirmed replacement may change them.\n")
BACKUP = re.compile(r"\.pianino-export-([1-9][0-9]*)-([0-9]+)-([0-9]+)/previous\.pianino\Z")
CAPTURES = {"replacement-preview-880x520.png": "replacement-preview-ready",
            "replacement-confirm-880x520.png": "replacement-confirmation"}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
         "library-before.pnlib", "initial-target.fixture", TARGET, "source-after.mid", "variant-after.mid",
         "corrupt-after.mid", "library-after.pnlib")
RETAINED_KEY = "replacement-old-confirm"
SELECTED_MODE = "✓ Замена существующего · выбран"
ACTIONS = tuple((PROCESS + "-" + label, op, identity) for label, op, identity in (
    ("bind", "bind", None), ("open-library", "invoke", "home.music"),
    ("open-song", "invoke", "library.song.43"), ("more", "invoke", "workspace.more"),
    ("open-export", "invoke", "studio.export"), ("format", "invoke", "export.format.project"),
    ("version", "invoke", "export.version.working"), ("destination", "invoke", "export.destination"),
    ("mode", "invoke", "export.replace.select"), ("preview", "invoke", "export.preview"),
    ("review", "invoke", "export.replace"), ("keep-confirm", "keep", "export.replace.confirm"),
    ("cancel-confirm", "invoke", "export.cancel"), ("stale-confirm", "retained-invoke", None),
    ("preview-again", "invoke", "export.preview"), ("review-again", "invoke", "export.replace"),
    ("confirm", "invoke", "export.replace.confirm"), ("close-panel", "invoke", "export.cancel"),
)) + (("client_quit", "quit", None),)
BOUNDARIES = {PROCESS + "-" + step: PROCESS + "-" + action for step, action in (
    ("home", "bind"), ("library", "open-library"), ("studio", "open-song"),
    ("mode-selected", "mode"), ("preview-ready", "preview"), ("confirmation", "review"),
    ("confirmation-cancelled", "cancel-confirm"), ("stale-refused", "stale-confirm"),
    ("preview-again-ready", "preview-again"), ("confirmation-again", "review-again"),
    ("published", "confirm"), ("returned", "close-panel"))}


def source_binding(commit):
    rows = export_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in (
        "document_replace_window.py", "document_replace_receipt.py", "test_document_replace_receipt.py",
        "accessibility_receipt.py", "recognition_window.py", "browser_window.py", "midi_output_receipt.py")]
    names += ["rust/crates/neon/src/" + name for name in (
        "export_plan/replace.rs", "export_plan/replace/tests.rs", "file_identity.rs",
        "notes/loading.rs", "notes/writing/composition.rs", "win/accessibility/export_replace_tests.rs",
        "accessibility.rs", "accessibility/text.rs", "win/accessibility.rs", "win/accessibility/ffi.rs",
        "win/accessibility/provider.rs", "win/accessibility/provider/text.rs")]
    for name in names:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted D02 replacement source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def surface(nodes):
    stamped = [STAMP.fullmatch(name) for name in nodes if name.startswith("export.") and ":visit:" in name]
    require(stamped and all(stamped) and len({(match[2], match[3]) for match in stamped}) == 1,
            "replacement mixed or malformed action generation")
    prefixes = {match[1] for match in stamped}
    common = {"export.format." + name for name in FORMATS} | {"export.version." + name for name in VERSIONS}
    common |= {"export." + name for name in ("destination", "replace.select", "acknowledge", "cancel")}
    publication = ({"export.replace.confirm"} if "export.replace.confirm" in prefixes else
                   {"export.preview", "export.replace" if "export.replace" in prefixes else "export.save"})
    require(common | publication <= prefixes and all(prefix in common | publication
            or re.fullmatch(r"export.details.page.[0-9]+", prefix) for prefix in prefixes),
            "replacement action inventory differs")
    require(not any(name in nodes for name in ("studio.play", "studio.seek", "workspace.more", "home.music")),
            "replacement exposes a covered workspace action")
    return int(stamped[0][2]), int(stamped[0][3])


def selected(nodes):
    surface(nodes)
    row = nodes[current(nodes, "export.replace.select")]
    # The canvas supplies the check mark; the shared accessibility scene adds
    # its selected-state suffix to every selected ExportControl.
    require(row.get("name") == SELECTED_MODE, "replacement mode was not explicitly selected")


def target_summary(text, target):
    require("Проект .pianino · рабочая версия" in text
            and "Существующий файл для замены: " + target in text
            and f"Сейчас в нём {len(INITIAL)} байт." in text,
            "replacement consent is not bound to the concrete target/size/format/version")


def prepared(nodes, target):
    selected(nodes)
    current(nodes, "export.replace")
    current(nodes, "export.preview")
    current(nodes, "export.acknowledge", False)
    text = [row.get("name", "") for key, row in nodes.items() if re.fullmatch(r"export.composition.[0-9]+.[0-9]+", key)]
    require(text and text[0].startswith("Существующий файл для замены:"), "replacement visible preview differs")
    require(nodes.get("export.composition.page", {}).get("name", "").startswith("Состав и ограничения · страница 1 из "),
            "replacement composition page missing")
    target_summary(nodes[current(nodes, "export.acknowledge", False)].get("help", ""), target)


def confirming(nodes, target):
    selected(nodes)
    consent = nodes[current(nodes, "export.replace.confirm")]
    require(consent.get("name") == "Да, заменить этот файл"
            and consent.get("help", "").startswith("Подтвердите замену именно этого просмотренного файла."),
            "replacement separate consent is missing")
    target_summary(consent["help"], target)
    cancel = nodes[current(nodes, "export.cancel")]
    require(cancel.get("name") == "Не заменять" and cancel.get("focused") is True,
            "replacement confirmation must initially focus Cancel")
    current(nodes, "export.acknowledge", False)


def cancelled(nodes):
    selected(nodes)
    current(nodes, "export.save", False)
    current(nodes, "export.preview")
    current(nodes, "export.acknowledge", False)
    require(nodes.get("screen.status", {}).get("name", "").startswith("Замена отменена."),
            "replacement cancellation did not revoke the preview")


def published(nodes):
    surface(nodes)
    current(nodes, "export.save", False)
    current(nodes, "export.acknowledge", False)
    current(nodes, "export.cancel")
    require(nodes.get("screen.status", {}).get("name", "").startswith("Заменено:"),
            "replacement visible publication receipt is missing")


def command_contract(commands):
    require(isinstance(commands, list) and 40 <= len(commands) <= 600, "replacement command budget")
    actions = [row for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(len(actions) == len(ACTIONS), "replacement action count")
    for row, (label, op, prefix) in zip(actions, ACTIONS):
        request = row.get("request", {})
        require(row.get("label") == label and request.get("op") == op, "replacement action order differs")
        if op == "invoke":
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0, "replacement Invoke payload")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0
                    for key in ("pid", "hwnd")), "replacement process binding payload")
        elif op in ("keep", "retained-invoke"):
            require(request.get("key") == RETAINED_KEY and set(request) == (
                {"op", "key", "id"} if op == "keep" else {"op", "key"}), "replacement retained consent payload")
        else:
            require(request == dict(op="quit"), "replacement unexpected client operation")
        if prefix is not None:
            match = STAMP.fullmatch(request.get("id", ""))
            require((match is not None and match[1] == prefix) if prefix.startswith("export.") else request.get("id") == prefix,
                    "replacement action identity differs")
    before = {label + "-before" for label, op, _ in ACTIONS if op not in ("bind", "quit")}
    for row in commands:
        if row["request"]["op"] == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", row["label"])
            require(row["request"] == dict(op="snapshot") and match is not None
                    and match[1] in (before | BOUNDARIES.keys()) and int(match[2]) < 20,
                    "replacement snapshot scope/bound")


def transcript(root, report, owner):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(replies) == len(commands) + 1 and report.get("client") == replies[0] == ready
            and report.get("client_exit") == 0, "replacement actual UIA transcript framing")
    bound, snapshots, labels, retained = False, {}, set(), None
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels
                and row.get("response_bytes") == len(line) and row.get("response_sha256") == digest(line),
                "replacement exact UIA response bytes/sequence")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        op = request["op"]
        if op == "bind":
            require(not bound and reply.get("ok") is True and request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "replacement actual process/HWND binding")
            bound = True
        elif op == "snapshot":
            require(bound, "replacement unbound snapshot")
            if reply.get("ok") is False:
                stale_refusal(reply)
                continue
            require(reply.get("ok") is True, "replacement snapshot failed")
            nodes = tree(result, owner["pid"])
            owned_surface(nodes, owner)
            geometry(nodes, (880, 520))
            if any(name.startswith("export.format.") for name in nodes): surface(nodes)
            snapshots[ordinal] = nodes
        elif op == "quit":
            require(reply.get("ok") is True and result is True, "replacement client termination")
        else:
            require(ordinal - 1 in snapshots and commands[ordinal - 2]["label"].startswith(row["label"] + "-before-snapshot-"),
                    "replacement action did not reread the current UIA tree")
            nodes = snapshots[ordinal - 1]
            if op == "retained-invoke":
                require(retained is not None, "replacement no retained enabled consent provider")
                cancelled(nodes)
                old, now = STAMP.fullmatch(retained), STAMP.fullmatch(current(nodes, "export.save", False))
                require(old[2] == now[2] and int(old[3]) < int(now[3]), "replacement stale consent did not cross cancellation revision")
                stale_refusal(reply)
                continue
            identity = request["id"]
            if identity.startswith("export."):
                require(current(nodes, STAMP.fullmatch(identity)[1]) == identity, "replacement action used a stale current ID")
            elif identity == "library.song.43": library_song(nodes, identity)
            else: button(nodes, identity)
            if op == "keep":
                require(reply.get("ok") is True and result.get("process_id") == owner["pid"]
                        and result.get("automation_id") == identity and result.get("retained_invoke") is True
                        and 10000 in result.get("patterns", []), "replacement did not retain the actual consent provider")
                retained = identity
            else:
                require(reply.get("ok") is True and result is True, "replacement action failed")
    return snapshots


def observations(report, snapshots, owner, files, backup):
    rows, previous, seen, baseline = {}, 0, set(), None
    commands = report["commands"]
    confirm_at = next(i for i, row in enumerate(commands, 1) if row["label"] == "replacement-confirm")
    expected = set(BOUNDARIES) | {label + "-before" for label, op, _ in ACTIONS if op not in ("bind", "quit")}
    for row in report.get("observations", []):
        step, ordinal = row.get("step"), row.get("command")
        require(step in expected and step not in seen and type(ordinal) is int and previous < ordinal <= len(commands)
                and ordinal in snapshots and commands[ordinal - 1]["label"].startswith(step + "-snapshot-"),
                "replacement observation boundary/order")
        nodes = snapshots[ordinal]
        require(row.get("process") == PROCESS and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("kind") == "studio" and row.get("size") == [880, 520], "replacement observation owner/geometry")
        if step in BOUNDARIES:
            prior = [item["label"] for item in commands[:ordinal-1] if item["request"]["op"] != "snapshot"]
            require(prior and prior[-1] == BOUNDARIES[step], "replacement observation crossed another action")
        require(row.get("game_open") == 0 and row.get("phase") == "Ready"
                and all(row.get("values", {}).get(str(key)) == 0 for key in (0, 43, 981)), "replacement started output or a take")
        if step == "replacement-studio":
            baseline = row
            require(row.get("document_metrics", {}).get("18") == 0
                    and type(row["document_metrics"].get("19")) is int, "replacement initial savepoint")
        if baseline is not None:
            require(row.get("project_sha256") == baseline.get("project_sha256")
                    and re.fullmatch(r"[0-9a-f]{64}", row["project_sha256"])
                    and row.get("document_metrics") == baseline.get("document_metrics")
                    and row["values"].get("70") == 9 and row["values"].get("286") == 43,
                    "replacement changed the active Book/source/savepoint")
        state = row.get("file_state", {})
        require(state.get("source_sha256") == digest(fixture_bytes())
                and state.get("library_sha256") == digest(files["library-before.pnlib"]), "replacement modified source/PNlib")
        after = ordinal > confirm_at
        raw = files[TARGET] if after else INITIAL
        require(state.get("target") == TARGET and state.get("exists") is True and state.get("regular") is True
                and state.get("bytes") == len(raw) and state.get("sha256") == digest(raw),
                "replacement changed the target before consent or lost the published result")
        expected_stage = [dict(directory=backup["file"].split("/")[0], regular=True, files=["previous.pianino"])] if after else []
        require(state.get("stages") == expected_stage and state.get("backups") == ([backup] if after else []),
                "replacement backup/staging timing or retained old bytes differs")
        rows[step] = row, nodes
        previous, seen = ordinal, seen | {step}
    require(seen == expected, "replacement missing actual observations")
    target = report["launch_attempts"][0]["export_target"]
    selected(rows["replacement-mode-selected"][1])
    for step in ("replacement-preview-ready", "replacement-preview-again-ready"): prepared(rows[step][1], target)
    for step in ("replacement-confirmation", "replacement-confirmation-again"): confirming(rows[step][1], target)
    for step in ("replacement-confirmation-cancelled", "replacement-stale-refused"): cancelled(rows[step][1])
    first = rows["replacement-preview-ready"][1]
    consent = rows["replacement-confirmation"][1]
    require(first[current(first, "export.replace")]["bounds"][0] > consent[current(consent, "export.replace.confirm")]["bounds"][0],
            "replacement review and consent share the same activation slot")
    published(rows["replacement-published"][1])
    returned = rows["replacement-returned"][1]
    button(returned, "workspace.more")
    require(not any(key.startswith("export.") for key in returned), "replacement published Cancel did not return to Studio")
    return rows


def require_ordinary(path, *, directory=False):
    info = path.lstat()
    kind = stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode)
    require(kind and not (getattr(info, "st_file_attributes", 0) & 0x400)
            and (directory or info.st_nlink == 1), "replacement retained path is not an ordinary unlinked object: " + str(path))


def checked_backup(root, row, pid):
    name = row.get("file", "")
    match = BACKUP.fullmatch(name) if isinstance(name, str) else None
    require(match is not None and int(match[1]) == pid, "replacement backup path/owner")
    directory, leaf = name.split("/")
    parent = root / directory
    require_ordinary(parent, directory=True)
    require(sorted(path.name for path in parent.iterdir()) == [leaf], "replacement unexpected recovery files")
    require_ordinary(parent / leaf)
    raw = checked(parent, dict(row, file=leaf))
    require(raw == INITIAL, "replacement backup does not contain the exact old fixture bytes")
    require(sorted(path.name for path in root.glob(".pianino-export-*")) == [directory], "replacement extra publication stages")
    return raw


def verify(root, commit):
    root = Path(root)
    require_ordinary(root, directory=True)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and "failure" not in report
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 240000
            and all(report.get(key) is False for key in FLAGS) and report.get("fixture_clocked_output") is True
            and report.get("synthetic_bank") is True and report.get("picker_environment_fixture") is True
            and report.get("late_cancel_race_verified") is False and report.get("concurrent_writer_verified") is False
            and report.get("owned_keys") == [] and report.get("preference_checks") == [], "replacement scope/completion/budget")
    require(report.get("source_files") == source_binding(commit), "replacement exact source closure")
    retained = report.get("files", [])
    require(len(retained) == len(FILES) and {row.get("file") for row in retained} == set(FILES), "replacement retained file inventory")
    files = {}
    for row in retained:
        require_ordinary(root / row["file"])
        files[row["file"]] = checked(root, row)
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["library-before.pnlib"] == files["library-after.pnlib"]
            and files["initial-target.fixture"] == INITIAL, "replacement original fixtures/PNlib changed")
    result = project(files[TARGET])
    require(files[TARGET] != INITIAL, "replacement fixture was never replaced")
    index = decode_index(files["library-before.pnlib"])
    require(index["portable"] is False and [row["digest"] for row in index["rows"]] == [digest(files[name]) for name in
            ("original.mid", "variant.mid", "corrupt.mid")], "replacement source/PNlib binding")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("schema") == INPUT_SCHEMA and inputs.get("commit") == commit and inputs.get("tree") == source_tree(commit)
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("exe_sha256") == report.get("exe_sha256"), "replacement exact native input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    require(digest((root.parent / "bin/piano.bin").read_bytes()) == BANK_SHA256, "replacement synthetic bank bytes")
    require(len(report.get("processes", [])) == len(report.get("launch_attempts", [])) == 1, "replacement one owned process")
    owner, launch = report["processes"][0], report["launch_attempts"][0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)]
            and isinstance(args, list) and len(args) == 6 and args[1:-1] == ["--ci", "--extended-keys", "--layout", "virtual"],
            "replacement ordinary launch/exit")
    target = PureWindowsPath(launch.get("export_target", ""))
    require(PureWindowsPath(args[0]).name == "pianino-neon.exe" and PureWindowsPath(args[-1]).name == "piano.bin"
            and launch.get("label") == PROCESS and launch.get("pid") == owner["pid"] and launch.get("args") == args
            and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE and target.is_absolute() and target.name == TARGET
            and target.parent == PureWindowsPath(launch.get("proof_directory", "")), "replacement target/launch binding")
    require(report.get("existing_target_fixture") == dict(file=TARGET, bytes=len(INITIAL), sha256=digest(INITIAL),
            origin="producer-local-fixture-before-launch", command=0, processes=0), "replacement existing file must be a declared input fixture")
    backup = report.get("backup", {})
    checked_backup(root, backup, owner["pid"])
    snapshots = transcript(root, report, owner)
    rows = observations(report, snapshots, owner, files, backup)
    require(tuple(row.get("file") for row in report["captures"]) == tuple(CAPTURES), "replacement actual PNG inventory")
    for capture in report["captures"]:
        step = CAPTURES[capture["file"]]
        observed = rows[step][0]
        require(capture.get("step") == step and capture.get("command") == observed["command"]
                and capture.get("process") == PROCESS and capture.get("pid") == owner["pid"]
                and capture.get("hwnd") == capture.get("capture_hwnd") == owner["hwnd"]
                and capture.get("kind") == "studio" and (capture.get("width"), capture.get("height"), capture.get("dpi")) == (880, 520, 96)
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "replacement PNG ownership/state")
        _, _, pixels = png_pixels(checked(root, capture), (880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(len(colors) == capture.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "replacement blank PNG")
    require(sorted(path.name for path in root.glob("replace-target*")) == [TARGET], "replacement unexpected target sidecars")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True, processes=1, captures=len(CAPTURES),
        project=result, backup=backup, existing_target_origin="declared-local-fixture", preview_did_not_write=True,
        cancellation_before_confirmation_preserved_old_bytes=True, stale_confirmation_refused=True,
        explicit_confirmation_published=True, post_publication_close_preserved=True, original_and_library_preserved=True,
        late_cancel_race_verified=False, concurrent_writer_verified=False, picker_environment_fixture=True,
        synthetic_bank=True, **dict.fromkeys(FLAGS, False))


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
