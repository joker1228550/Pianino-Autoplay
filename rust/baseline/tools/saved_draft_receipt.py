"""Independent readback for reopening a saved V2 legacy archive.

Reuse the existing archive and project readers. Bind the new native route to
actual UIA replies, exact preserved input/output bytes and tested executables.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from draft_bridge_v2 import archive as current_archive, files, fixture
from draft_transfer_receipt import FLAGS, checked_geometry, decode, file_bytes
from history_transfer_fixture import FIRST, SECOND, REVIEW
from history_transfer_receipt import (METRICS as HISTORY_METRICS, SOURCE_FILES as HISTORY_SOURCES,
                                      archive as history_archive)

ROOT = Path(__file__).resolve().parents[3]
SUBDIR = "saved-draft"
SCHEMA = "pianino.saved-draft.native.v1"
METRICS = (*HISTORY_METRICS, 870, 871)
PROCESS_LABELS = ("current", "restart", "backup", "history", "midi", "review",
                  "tamper", "occupied", "v1")
CASES = (
    ("current", "draft-transfer", "primary", "previous"),
    ("backup", "draft-transfer", "primary", "previous"),
    ("history", "history-transfer", "primary", "history:primary:" + FIRST),
    ("midi", "history-transfer", "midi", "history:primary:" + SECOND),
    ("review", "history-transfer", "review", "history:primary:" + REVIEW),
    ("tamper", "draft-transfer", "primary", "previous"),
    ("occupied", "draft-transfer", "primary", "previous"),
    ("v1", "golden", "archive", "previous"),
)
SOURCE_FILES = tuple(dict.fromkeys((*HISTORY_SOURCES,
    "rust/crates/neon/src/saved_draft.rs",
    "rust/crates/neon/src/saved_draft_tests.rs",
    "rust/crates/neon/src/bin/profile/saved_archive_tests.rs",
    "rust/crates/neon/src/win/import/archives.rs",
    "rust/crates/neon/src/win/import/archives_tests.rs",
    "rust/baseline/tools/saved_draft_window.py",
    "rust/baseline/tools/saved_draft_receipt.py")))
STEPS = (
    "current_route", "current_verified", "current_preview_selected", "current_reset",
    "current_reverified", "current_cancelled", "current_final_verified", "current_selected",
    "current_opened", "current_saved", "current_restart",
    "backup_verified", "backup_selected", "backup_opened", "backup_editor",
    "history_verified", "history_selected", "history_opened",
    "midi_verified", "midi_selected", "midi_opened",
    "review_verified", "review_selected", "review_opened",
    "tamper_verified", "tamper_selected", "tamper_refused",
    "occupied_verified", "occupied_selected", "occupied_refused", "v1_refused",
)
FRAMES = (
    ("saved-draft-verified.png", "current_verified", 880, 520),
    ("saved-draft-wide.png", "current_reverified", 1024, 640),
    ("saved-draft-opened.png", "current_opened", 880, 520),
    ("saved-draft-history.png", "history_verified", 880, 520),
    ("saved-draft-review.png", "review_verified", 880, 520),
    ("saved-draft-refused.png", "tamper_refused", 880, 520),
)
NEGATIVE = {"current_stale_open": "System.Windows.Automation.ElementNotAvailableException"}
from import_ui_barrier import expected_state, owned_barriers, validate_retry

BARRIERS = {
    "current": [(label, "import.source", "saved-folder", "Сохранённый архив Ω")
                for label in ("current_reselect", "current_final_source")],
    **{label: [(label + "_source", "import.source", "saved-folder", "Сохранённый архив Ω")]
       for label in ("backup", "history", "midi", "review", "tamper", "occupied", "v1")},
}


def digest(raw):
    return sha256(raw).hexdigest()


def read_archive(path, expected, origin, version=2):
    if origin == "previous":
        return current_archive(path, expected, version)
    parts = origin.split(":")
    require(version == 2 and len(parts) == 3 and parts[0] == "history",
            "saved archive origin")
    return history_archive(path, expected, parts[1], parts[2])


def action_contract():
    rows = []

    def route(label, keyboard=False):
        rows.extend(((label + "_import", "invoke", "home.import"),
                     (label + "_draft_mode", "toggle", "import.draft_mode"),
                     (label + "_archive_mode", "toggle", "import.archive_mode"),
                     (label + ("_source_focus" if keyboard else "_source"),
                      "focus" if keyboard else "invoke", "import.source")))

    route("current", True)
    rows.extend((
        ("current_inspect", "invoke", "import.proceed"),
        ("current_preview_select", "select", "import.draft.primary.editor"),
        ("current_keep_open", "keep", "import.open"),
        ("current_reselect", "invoke", "import.source"),
        ("current_stale_open", "retained", "saved-open"),
        ("current_second_inspect", "invoke", "import.proceed"),
    ))
    route("current_final")
    rows.extend((
        ("current_final_inspect", "invoke", "import.proceed"),
        ("current_select", "select", "import.draft.primary.editor"),
        ("current_open", "invoke", "import.open"),
        ("current_save", "invoke", "source.text.save"),
    ))
    for label, member in (("backup", "backup.editor"), ("history", "primary.editor"),
                          ("midi", "primary.midi"), ("review", "primary.score"),
                          ("tamper", "primary.editor"), ("occupied", "primary.editor")):
        route(label)
        rows.extend(((label + "_inspect", "invoke", "import.proceed"),
                     (label + "_select", "select", "import.draft." + member),
                     (label + "_open", "invoke", "import.open")))
        if label == "backup":
            rows.extend((("backup_source_view", "invoke", "studio.source"),
                         ("backup_text_edit", "invoke", "source.action.legacy-text")))
    route("v1")
    rows.append(("v1_inspect", "invoke", "import.proceed"))
    return rows


def transcript(root, report):
    raw = file_bytes(root, report["transcript"])
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    commands = report.get("commands", [])
    require(replies and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and isinstance(commands, list) and 0 < len(commands) <= 256
            and len(replies) == len(commands) + 1, "saved archive UIA transcript bound")
    labels = set()
    for index, row in enumerate(commands, 1):
        label = row.get("label")
        require(isinstance(label, str) and label not in labels
                and row.get("ordinal") == index
                and row.get("response_sha256") == digest(lines[index])
                and row.get("response_bytes") == len(lines[index]), "saved archive UIA command identity")
        labels.add(label)
        if label in NEGATIVE:
            require(replies[index].get("ok") is False and replies[index].get("error") == NEGATIVE[label],
                    "saved archive stale provider did not refuse")
        elif replies[index].get("ok") is not True:
            validate_retry(commands, index, replies, STEPS,
                           [spec for specs in BARRIERS.values() for spec in specs])
    actual = [(row["label"], row["request"]["op"],
               row["request"].get("id", row["request"].get("key")))
              for row in commands if row["request"]["op"] not in ("bind", "snapshot", "quit")]
    require(actual == action_contract() and set(NEGATIVE) <= labels
            and report.get("client_exit") == 0, "saved archive action coverage/client exit")
    bindings = [row for row in commands if row["request"]["op"] == "bind"]
    require(len(bindings) == len(PROCESS_LABELS), "saved archive process binding count")
    for command, owner in zip(bindings, report["processes"]):
        require(command["label"] == owner["label"] + "_bind"
                and command["request"].get("pid") == owner["pid"]
                and command["request"].get("hwnd") == owner["hwnd"], "saved archive binding owner")
    return commands, replies


def verify(path, exe, worker, commit):
    receipt = Path(path)
    if receipt.name != "check.json":
        receipt /= "check.json"
    root = receipt.parent
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "saved archive source/schema")
    require(report.get("passed") is True and report.get("clean_exits") == len(PROCESS_LABELS),
            "saved archive native route incomplete")
    require(all(report.get(key) is False for key in FLAGS), "saved archive unsupported acceptance")
    require(report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()),
            "saved archive tested executable identity")
    input_bytes = (root.parent.parent / "inputs.json").read_bytes()
    inputs = parse_json(input_bytes)
    require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and report.get("inputs_sha256") == digest(input_bytes)
            and all(inputs.get(key) == report.get(key) for key in
                    ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256"))
            and inputs.get("production_acceptance") is False and inputs.get("portable_built") is False,
            "saved archive pinned input identity")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "saved archive source coverage")
    for row in sources:
        require(row.get("sha256") == digest((ROOT / row["file"]).read_bytes()),
                "saved archive source changed: " + row["file"])
    owners = report.get("processes", [])
    require([row.get("label") for row in owners] == list(PROCESS_LABELS)
            and all(type(row.get("pid")) is int and row["pid"] > 0
                    and type(row.get("hwnd")) is int and row["hwnd"] > 0 for row in owners),
            "saved archive owned process coverage")
    require(report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0)
                                           for row in owners], "saved archive abnormal process exit")
    rows = report.get("files", [])
    require(len({row.get("file") for row in rows}) == len(rows), "saved archive duplicate retained file")
    retained = {row["file"]: file_bytes(root, row) for row in rows}
    archives = report.get("archives", [])
    require([row.get("label") for row in archives] == [case[0] for case in CASES],
            "saved archive retained coverage")
    inventory = {}
    required = set()
    golden, _ = fixture()
    for row, (label, family, case, origin) in zip(archives, CASES):
        expected_dir = golden if family == "golden" else root.parent / family / "archives" / case
        original = files(expected_dir)
        require(row.get("origin") == origin and row.get("sha256") == digest(original["draft.manifest"])
                and row.get("source_unavailable") is True and row.get("unchanged_after") is True,
                "saved archive provenance/protection")
        directory = root / "archives" / label
        read_archive(directory, row["sha256"], origin, 1 if label == "v1" else 2)
        require(files(directory) == original and files(root / "after" / label) == original,
                "saved archive copy or source was changed")
        require(row.get("files") == sorted(original), "saved archive retained exact inventory")
        inventory[label] = original
        required.update(prefix + "/" + label + "/" + name for prefix in ("archives", "after") for name in original)
    for name in ("current-open", "current-saved", "current-restart", "backup-open", "history-open",
                 "midi-open", "review-open"):
        required.add("working/" + name + ".pianino")
    required.update(("refusals/tampered.pianino", "refusals/occupied-before.pianino",
                     "refusals/occupied-after.pianino"))
    require(set(retained) == required, "saved archive proof file coverage")
    for label, slot, resume in (("current", "primary", True), ("backup", "backup", False),
                               ("history", "primary", True)):
        decode(retained["working/" + label + "-open.pianino"], inventory[label][slot + ".json"], resume=resume)
    for suffix in ("saved", "restart"):
        decode(retained["working/current-" + suffix + ".pianino"], inventory["current"]["primary.json"], resume=True)
    require(retained["working/current-saved.pianino"] == retained["working/current-restart.pianino"],
            "saved draft changed on restart")
    require(retained["working/midi-open.pianino"] == inventory["midi"]["primary-midi.pianino"]
            and retained["working/review-open.pianino"] == inventory["review"]["primary-score.pianino"],
            "saved archive opened a different project")
    require(retained["refusals/tampered.pianino"] != inventory["tamper"]["primary.pianino"]
            and retained["refusals/occupied-before.pianino"] == retained["refusals/occupied-after.pianino"],
            "saved archive mutation/occupied output control missing")
    require(all(report.get(name) is True for name in
                ("cancel_wrote_nothing", "source_change_revoked", "tamper_target_absent",
                 "occupied_target_preserved", "v1_target_absent")), "saved archive refusal missing")
    commands, replies = transcript(root, report)
    owned_barriers(report, commands, replies, BARRIERS)
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "saved archive observation coverage")
    by_owner = {row["label"]: row for row in owners}
    observed = {}
    for row in observations:
        owner = by_owner[row["process"]]
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"],
                "saved archive observation owner")
        values = row.get("values", {})
        require(set(values) == {str(key) for key in METRICS} and all(type(v) is int for v in values.values())
                and values["0"] == values["43"] == 0, "saved archive unexpected playback/metrics")
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(commands)
                and commands[index - 1]["request"]["op"] == "snapshot", "saved archive snapshot binding")
        nodes = tree(replies[index]["result"], row["pid"])
        checked_geometry(nodes)
        observed[row["step"]] = values, nodes
    require(expected_state(observed["current_route"][1], "import.source", "saved-folder", "Сохранённый архив Ω"),
            "saved archive keyboard source and fresh Invoke were not observed")
    for step in ("current_verified", "current_reverified", "current_final_verified",
                 "backup_verified", "history_verified", "midi_verified", "review_verified",
                 "tamper_verified", "occupied_verified"):
        values, nodes = observed[step]
        require(values["870"] == values["871"] == values["854"] == 1
                and values["852"] == values["855"] == 0 and values["856"] == -1
                and not nodes["import.open"]["enabled"] and "import.destination" not in nodes,
                "saved archive auto-selection, destination or verification state")
    for label, member in (("current_preview", "primary.editor"), ("current", "primary.editor"),
                          ("backup", "backup.editor"), ("history", "primary.editor"),
                          ("midi", "primary.midi"), ("review", "primary.score"),
                          ("tamper", "primary.editor"), ("occupied", "primary.editor")):
        values, nodes = observed[label + "_selected"]
        key = "import.draft." + member
        require(nodes[key].get("selected") is True and nodes["import.open"]["enabled"]
                and nodes["import.draft.projects"].get("selection") == [key], "saved archive explicit selection")
    require(FIRST in observed["history_verified"][1]["import.status"]["name"],
            "saved history origin is not available")
    require(not observed["review_verified"][1]["import.draft.primary.editor"]["enabled"],
            "saved review-only draft became editable")
    for step in ("current_opened", "current_saved", "current_restart", "backup_opened",
                 "backup_editor", "history_opened", "midi_opened", "review_opened"):
        values, _ = observed[step]
        require(values["850"] == values["690"] == 0 and values["697"] == 1,
                "saved archive bypassed protected working-copy loader")
    for step in ("tamper_refused", "occupied_refused", "v1_refused"):
        values, nodes = observed[step]
        require(values["855"] == values["315"] == 1 and values["852"] == 0
                and not nodes.get("import.open", {}).get("enabled", False), "saved archive failed to refuse")
    require(observed["current_reset"][0]["871"] == 0
            and observed["current_cancelled"][0]["850"] == 0, "saved archive reset/cancel ignored")
    keyboard = report.get("keyboard", [])
    require([(row.get("label"), row.get("key")) for row in keyboard]
            == [("current_source_enter", 13), ("current_cancel_escape", 27)]
            and all(row.get("pid") == owners[0]["pid"] and row.get("hwnd") == owners[0]["hwnd"]
                    for row in keyboard), "saved archive owned keyboard coverage")
    captures = report.get("captures", [])
    require([(row.get("file"), row.get("step"), row.get("width"), row.get("height")) for row in captures]
            == list(FRAMES), "saved archive screenshot coverage")
    for row in captures:
        observation = next(item for item in observations if item["step"] == row["step"])
        raw = (root / row["file"]).read_bytes()
        require(row.get("sha256") == digest(raw) and row.get("dpi") == 96
                and row.get("pid") == observation["pid"] and row.get("hwnd") == observation["hwnd"]
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "saved archive screenshot identity")
        png_pixels(raw, (row["width"], row["height"]))
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"],
                worker_sha256=report["worker_sha256"], bank_sha256=report["bank_sha256"],
                receipt_sha256=digest(receipt.read_bytes()), native_passed=True,
                observations=len(observations), commands=len(commands), clean_exits=len(owners),
                archives=len(archives), screenshots=len(captures), retained_files=len(retained),
                physical_input=False, physical_sound=False, physical_game=False, production_acceptance=False)


def self_test():
    # Existing golden bytes exercise the independent inventory reader, not the
    # new native route. Native acceptance requires its actual Windows receipt.
    golden, provenance = fixture()
    expected = provenance["manifest_sha256"]
    current_archive(golden, expected, 1)
    refusals = 0
    with tempfile.TemporaryDirectory(prefix="saved-archive-reader-") as folder:
        copied = Path(folder) / "archive"
        shutil.copytree(golden, copied)
        for operation in ("digest", "extra", "changed"):
            if operation == "extra":
                (copied / "unlisted.txt").write_bytes(b"unlisted")
            if operation == "changed":
                (copied / "unlisted.txt").unlink()
                (copied / "primary.pianino").write_bytes(b"changed")
            try:
                current_archive(copied, "0" * 64 if operation == "digest" else expected, 1)
            except (ValueError, KeyError, UnicodeError):
                refusals += 1
    require(refusals == 3, "saved archive independent inventory reader accepted changed bytes")
    return dict(reader_only=True, positive_archives=1, negative_controls=refusals, native_acceptance=False)


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        print(json.dumps(self_test(), sort_keys=True))
    else:
        require(len(sys.argv) == 5, "usage: saved_draft_receipt.py CHECK EXE PROFILE COMMIT")
        print(json.dumps(verify(*sys.argv[1:]), ensure_ascii=False, sort_keys=True))
