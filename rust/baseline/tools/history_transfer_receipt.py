"""Independent readback of the bounded native historical-version route.

No Windows executable runs here. The reader binds actual UI Automation replies,
chosen row identity, immutable index/envelope bytes, detached archives and exact
working projects to the tested executables and source commit.
"""
from hashlib import sha256
import json
from pathlib import Path
import re
import sys
import tempfile

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from draft_bridge_v2 import changed, files, project, single_project, snapshot, source_bytes
from draft_transfer_receipt import (FLAGS, METRICS as DRAFT_METRICS,
                                    SOURCE_FILES as DRAFT_SOURCES,
                                    checked_geometry, decode, file_bytes)
from history_transfer_fixture import FIRST, SECOND, REVIEW, MISSING, IDS, inputs
from import_ui_barrier import owned_barriers, validate_retry, expected_state

ROOT = Path(__file__).resolve().parents[3]
SUBDIR = "history-transfer"
SCHEMA = "pianino.history-transfer.native.v1"
METRICS = (*DRAFT_METRICS, *range(860, 867))
PROCESS_LABELS = ("primary", "restart", "backup", "midi", "review",
                  "stale_index", "stale_envelope", "tamper")
BARRIERS = {
    label: [(label + "_source", "import.source", "folder", "история-🎹"),
            (label + "_destination", "import.destination", "folder", "destination")]
    for label in ("backup", "midi", "review", "stale_index", "stale_envelope", "tamper")
}
ARCHIVES = (("primary", "primary", FIRST), ("backup", "backup", SECOND),
            ("midi", "primary", SECOND), ("review", "primary", REVIEW),
            ("tamper", "primary", FIRST))
SOURCE_FILES = tuple(dict.fromkeys((*DRAFT_SOURCES,
    "rust/crates/neon/src/history_transfer.rs",
    "rust/crates/neon/src/history_transfer_tests.rs",
    "rust/crates/neon/src/history_plan_tests.rs",
    "rust/crates/neon/src/draft_transfer_tests.rs",
    "rust/crates/neon/src/bin/profile/draft_index_tests.rs",
    "rust/crates/neon/src/win/import/history.rs",
    "rust/crates/neon/src/win/import/history_tests.rs",
    "rust/crates/neon/src/win/import/drafts_tests.rs",
    "rust/baseline/tools/history_transfer_fixture.py",
    "rust/baseline/tools/history_transfer_window.py",
    "rust/baseline/tools/history_transfer_receipt.py")))
FRAMES = (("history-list.png", "primary_list", 880, 520),
          ("history-list-wide.png", "primary_list_wide", 1024, 640),
          ("history-preview.png", "primary_preview", 880, 520),
          ("history-archived.png", "primary_archived", 880, 520),
          ("history-opened.png", "primary_opened", 880, 520),
          ("history-backup-index.png", "backup_list", 880, 520),
          ("history-review.png", "review_preview", 880, 520),
          ("history-refused.png", "tamper_refused", 880, 520))
STEPS = ("primary_home", "primary_source_only", "primary_list", "primary_page2",
         "primary_list_wide", "primary_keyboard_selected", "primary_preview",
         "primary_back", "primary_index_changed", "primary_final_list",
         "primary_final_selected", "primary_final_preview", "primary_archived",
         "primary_project_selected", "primary_opened", "primary_saved", "primary_restart",
         "backup_primary_refused", "backup_list", "backup_selected", "backup_preview",
         "backup_archived", "backup_project_selected", "backup_opened", "backup_editor",
         "midi_list", "midi_selected", "midi_preview", "midi_archived", "midi_project_selected", "midi_opened",
         "review_list", "review_selected", "review_preview", "review_archived", "review_project_selected", "review_opened",
         "stale_index_list", "stale_index_selected", "stale_index_preview", "stale_index_refused",
         "stale_envelope_list", "stale_envelope_selected", "stale_envelope_preview", "stale_envelope_refused",
         "tamper_list", "tamper_selected", "tamper_preview", "tamper_archived", "tamper_project_selected", "tamper_refused")
NEGATIVE = {"primary_stale_page": "System.Windows.Automation.ElementNotAvailableException",
            "primary_stale_index": "System.Windows.Automation.ElementNotAvailableException"}


def digest(raw):
    return sha256(raw).hexdigest()


def index_rows(raw):
    require(0 < len(raw) <= 1024 * 1024, "history index byte bound")
    rows = parse_json(raw)
    require(isinstance(rows, list) and len(rows) <= 1000, "history index row bound")
    seen = set()
    for row in rows:
        require(isinstance(row, dict), "history index row object")
        identity = row.get("Id")
        require(isinstance(identity, str) and re.fullmatch(r"[0-9a-f]{32}", identity)
                and identity not in seen, "history index ID/duplicate")
        seen.add(identity)
        require(all(isinstance(row.get(key), str) and re.fullmatch(r"[0-9A-Fa-f]{64}", row[key])
                    for key in ("DocumentKey", "Signature")), "history index hash fields")
        require(type(row.get("Bytes")) is int and 0 < row["Bytes"] <= 128 * 1024 * 1024,
                "history index envelope size")
    return rows


def archive(root, expected, index_kind, identity):
    """Read the existing V2 wire format without invoking its Rust producer."""
    root = Path(root)
    manifest = (root / "draft.manifest").read_bytes()
    require(len(manifest) <= 8192 and digest(manifest) == expected, "history archive manifest identity")
    lines = manifest.decode("utf-8").split("\n")
    require(lines[:3] == ["PIANINO-LEGACY-DRAFT-2", f"origin=history:{index_kind}:{identity}",
                         "policy=notation-only-legacy-text-v1"]
            and lines[-3:] == ["activation=none", "scope=detached-recovery", ""],
            "history archive origin/policy")
    inventory, fields, ordered = {}, {}, []
    for line in lines[3:-3]:
        if line.startswith("file="):
            parts = line[5:].split(";")
            require(len(parts) == 3, "history archive member fields")
            name, size, checksum = parts
            require(name in {"history-index.json", "primary.json", "backup.json", "primary.pianino",
                             "backup.pianino", "primary-score.pianino", "backup-score.pianino",
                             "primary-midi.pianino", "backup-midi.pianino"}, "history archive member name")
            require(name not in inventory and re.fullmatch(r"[0-9a-f]{64}", checksum)
                    and re.fullmatch(r"0|[1-9][0-9]*", size), "history archive duplicate/member identity")
            path = root / name
            require(path.is_file() and not path.is_symlink(), "history archive missing/linked member")
            raw = path.read_bytes()
            require(len(raw) == int(size) and digest(raw) == checksum, "history archive member bytes")
            inventory[name] = raw
            ordered.append(name)
        else:
            key, value = line.split("=", 1)
            require(key not in fields and re.fullmatch(
                r"(?:primary|backup)(?:\.(?:editor|markers|manual-count|unmatched-count))?", key),
                "history archive unknown/duplicate slot field")
            fields[key] = value
    require(ordered == sorted(ordered) and set(files(root)) == {*inventory, "draft.manifest"},
            "history archive complete ordered inventory")
    require(set(fields) == {slot + suffix for slot in ("primary", "backup")
                           for suffix in ("", ".editor", ".markers", ".manual-count", ".unmatched-count")},
            "history archive slot field coverage")
    for slot in ("primary", "backup"):
        require(fields[slot] in {"missing", "converted", "converted-separate-midi", "review-envelope",
                                "review-document", "review-markers"}
                and fields[slot + ".editor"] in {"none", "legacy-text-v1"}
                and fields[slot + ".markers"] in {"absent", "matched", "unmatched", "unsupported", "too-long", "unavailable"},
                "history archive slot state")
        require(all(re.fullmatch(r"0|[1-9][0-9]*", fields[slot + suffix])
                    and int(fields[slot + suffix]) <= 65536
                    for suffix in (".manual-count", ".unmatched-count")), "history archive marker count")
    require("history-index.json" in inventory and "primary.json" in inventory, "history archive missing indexed source")
    selected = [row for row in index_rows(inventory["history-index.json"]) if row["Id"] == identity]
    require(len(selected) == 1 and selected[0]["Bytes"] == len(inventory["primary.json"])
            and selected[0]["Signature"].lower() == digest(inventory["primary.json"]),
            "history archive selected row/envelope binding")
    return fields, inventory


def source_case(label, data):
    result = dict(data["contents"])
    if label == "backup":
        result["history.json"] = b'{"broken":'
    elif label == "stale_index":
        result["history.json"] += b" "
    elif label == "stale_envelope":
        result[FIRST + "/previous-studio.json"] = changed(data["primary"], RawNotation="changed after history plan")
    return result


def action_contract():
    def route(label, keyboard=False):
        result = [(label + "_import", "invoke", "home.import"),
                  (label + "_draft_mode", "toggle", "import.draft_mode"),
                  (label + "_history_mode", "toggle", "import.history_mode")]
        result.append((label + ("_source_focus" if keyboard else "_source"),
                       "focus" if keyboard else "invoke", "import.source"))
        result.append((label + "_index", "select", "import.history.index.primary"))
        return result
    rows = route("primary", True)
    rows += [("primary_read", "invoke", "import.proceed"),
             ("primary_keep_row", "keep", "import.history.row.0"),
             ("primary_next", "invoke", "import.history.next_page"),
             ("primary_stale_page", "retained-select", "page-row"),
             ("primary_previous", "invoke", "import.history.previous_page"),
             ("primary_row_focus", "focus", "import.history.row.0"),
             ("primary_destination_focus", "focus", "import.destination"),
             ("primary_plan", "invoke", "import.proceed"),
             ("primary_keep_index_row", "keep", "import.history.row.0"),
             ("primary_choose_backup_index", "select", "import.history.index.backup"),
             ("primary_stale_index", "retained-select", "index-row"),
             ("primary_restore_index", "select", "import.history.index.primary"),
             ("primary_final_read", "invoke", "import.proceed"),
             ("primary_final_row", "select", "import.history.row.0"),
             ("primary_final_plan", "invoke", "import.proceed"),
             ("primary_stage", "invoke", "import.proceed"),
             ("primary_select", "select", "import.draft.primary.editor"),
             ("primary_open", "invoke", "import.open"),
             ("primary_save", "invoke", "source.text.save")]
    rows += route("backup")
    rows += [("backup_read_primary", "invoke", "import.proceed"),
             ("backup_choose_index", "select", "import.history.index.backup"),
             ("backup_read", "invoke", "import.proceed")]
    for label, row, member in (("backup", 0, "backup.editor"), ("midi", 1, "primary.midi"),
                               ("review", 2, "primary.score"), ("stale_index", 0, None),
                               ("stale_envelope", 0, None), ("tamper", 0, "primary.editor")):
        if label != "backup":
            rows += route(label) + [(label + "_read", "invoke", "import.proceed")]
        rows += [(label + "_destination", "invoke", "import.destination"),
                 (label + "_row", "select", "import.history.row." + str(row)),
                 (label + "_plan", "invoke", "import.proceed"),
                 (label + "_stage", "invoke", "import.proceed")]
        if member:
            rows += [(label + "_select", "select", "import.draft." + member),
                     (label + "_open", "invoke", "import.open")]
        if label == "backup":
            rows += [("backup_source_view", "invoke", "studio.source"),
                     ("backup_text_edit", "invoke", "source.action.legacy-text")]
    return rows


def transcript(root, report):
    raw = file_bytes(root, report["transcript"])
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "history proof requires real cross-process UI Automation")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and len(commands) <= 256 and len(replies) == len(commands) + 1,
            "history UIA transcript command count")
    labels = set()
    for index, command in enumerate(commands, 1):
        label = command.get("label")
        require(isinstance(label, str) and label not in labels, "history duplicate UIA command label")
        labels.add(label)
        require(command.get("ordinal") == index and command.get("response_bytes") == len(lines[index])
                and command.get("response_sha256") == digest(lines[index]), "history UIA exact response identity")
        if label in NEGATIVE:
            require(replies[index].get("ok") is False and replies[index].get("error") == NEGATIVE[label],
                    "history stale Select did not refuse: " + label)
        elif replies[index].get("ok") is not True:
            validate_retry(commands, index, replies, STEPS,
                           [spec for specs in BARRIERS.values() for spec in specs])
        if label in ("primary_keep_row", "primary_keep_index_row"):
            require(replies[index].get("result", {}).get("retained_selection_item") is True,
                    "history stale action did not retain a live SelectionItem pattern")
    require(set(NEGATIVE) <= labels and report.get("client_exit") == 0, "history stale Select/client exit missing")
    actual = [(row["label"], row["request"]["op"], row["request"].get("id", row["request"].get("key")))
              for row in commands if row["request"]["op"] not in ("bind", "snapshot", "quit")]
    require(actual == action_contract(), "history production action contract differs")
    bindings = [row for row in commands if row["request"]["op"] == "bind"]
    require(len(bindings) == len(PROCESS_LABELS), "history owned process binding count")
    for command, owner in zip(bindings, report["processes"]):
        require(command["label"] == owner["label"] + "_bind"
                and command["request"].get("pid") == owner["pid"]
                and command["request"].get("hwnd") == owner["hwnd"], "history owned process binding")
    return commands, replies


def verify(path, exe, worker, commit):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / "check.json"
    root = receipt.parent
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "history proof source/schema")
    require(report.get("passed") is True and report.get("clean_exits") == len(PROCESS_LABELS), "history proof incomplete")
    require(report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()), "history tested binaries differ")
    require(all(report.get(key) is False for key in FLAGS), "history unsupported acceptance claim")
    input_bytes = (root.parent.parent / "inputs.json").read_bytes()
    pinned = parse_json(input_bytes)
    require(pinned.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and report.get("inputs_sha256") == digest(input_bytes)
            and all(pinned.get(key) == report.get(key) for key in
                    ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256"))
            and pinned.get("production_acceptance") is False and pinned.get("portable_built") is False,
            "history pinned input readback differs")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "history source inventory differs")
    for row in sources:
        require(row.get("sha256") == digest((ROOT / row["file"]).read_bytes()), "history source differs: " + row["file"])
    processes = report.get("processes", [])
    require([row.get("label") for row in processes] == list(PROCESS_LABELS)
            and all(type(row.get("pid")) is int and row["pid"] > 0
                    and type(row.get("hwnd")) is int and row["hwnd"] > 0 for row in processes),
            "history process inventory")
    require(report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in processes],
            "history processes did not close normally")
    descriptors = report.get("files", [])
    require(len({row.get("file") for row in descriptors}) == len(descriptors), "history duplicate retained file")
    retained = {row["file"]: file_bytes(root, row) for row in descriptors}
    data = inputs()
    required = {"fixture/" + name for name in data["contents"]}
    for name, raw in data["contents"].items():
        require(retained.get("fixture/" + name) == raw, "history owned fixture differs: " + name)
    require(not any(name.startswith(MISSING + "/") for name in data["contents"]), "history lazy row has an envelope")
    archive_rows = report.get("archives", [])
    require([(row.get("label"), row.get("index"), row.get("id")) for row in archive_rows] == list(ARCHIVES),
            "history archive origin coverage")
    archives = {}
    for row in archive_rows:
        label, kind, identity = row["label"], row["index"], row["id"]
        fields, inventory = archive(root / "archives" / label, row["sha256"], kind, identity)
        expected_index = data[kind + "_index"]
        primary = data["review"] if identity == REVIEW else data["primary"]
        require(row.get("files") == sorted(inventory) and row.get("unchanged_after") is True
                and inventory["history-index.json"] == expected_index
                and inventory["primary.json"] == primary and inventory["backup.json"] == data["backup"],
                "history archive exact original identity")
        expected_fields = {"primary": "converted-separate-midi", "primary.editor": "legacy-text-v1",
                           "primary.markers": "matched", "primary.manual-count": "1", "primary.unmatched-count": "0",
                           "backup": "converted", "backup.editor": "legacy-text-v1", "backup.markers": "matched",
                           "backup.manual-count": "1", "backup.unmatched-count": "0"}
        if identity == REVIEW:
            expected_fields.update({"primary": "review-markers", "primary.editor": "none", "primary.markers": "unmatched",
                                    "primary.manual-count": "0", "primary.unmatched-count": "1"})
        expected_members = {"history-index.json", "primary.json", "backup.json", "backup.pianino", "primary-midi.pianino",
                            "primary-score.pianino" if identity == REVIEW else "primary.pianino"}
        require(fields == expected_fields and set(inventory) == expected_members, "history fixture slot/inventory contract")
        require(inventory["primary-midi.pianino"] == (data["golden"] / "primary-midi.pianino").read_bytes(),
                "history fixture independent MIDI differs")
        require(fields["backup"] == "converted" and fields["backup.markers"] == "matched"
                and fields["backup.manual-count"] == "1", "history backup slot semantics")
        project(inventory["backup.pianino"], source_bytes(data["backup"]),
                snapshot(data["backup"])["Document"]["Notes"], False, ":")
        if identity == REVIEW:
            require(fields["primary"] == "review-markers" and fields["primary.markers"] == "unmatched"
                    and fields["primary.editor"] == "none" and fields["primary.unmatched-count"] == "1"
                    and "primary.pianino" not in inventory and "primary-score.pianino" in inventory,
                    "history review slot lost the separate score/refusal")
            single_project(inventory["primary-score.pianino"], source_bytes(primary))
        else:
            require(fields["primary"] == "converted-separate-midi" and fields["primary.editor"] == "legacy-text-v1"
                    and fields["primary.manual-count"] == "1", "history primary slot semantics")
            project(inventory["primary.pianino"], source_bytes(primary), snapshot(primary)["RawNotation"], True, ";")
        for name in (*inventory, "draft.manifest"):
            original = (root / "archives" / label / name).read_bytes()
            required.update(("archives/" + label + "/" + name, "after/" + label + "/" + name))
            require(retained.get("after/" + label + "/" + name) == original, "history detached archive changed after operation")
        archives[label] = inventory
    require(archives["primary"]["primary.pianino"] == archives["midi"]["primary.pianino"]
            and archive_rows[0]["sha256"] != archive_rows[2]["sha256"], "history distinct IDs merged identical music")
    for label in PROCESS_LABELS:
        if label == "restart":
            continue
        for name, raw in source_case(label, data).items():
            target = "sources-after/" + label + "/" + name
            required.add(target)
            require(retained.get(target) == raw, "history source changed by native operation: " + target)
    working = {"primary-open.pianino": ("primary", "primary.pianino"),
               "backup-open.pianino": ("backup", "backup.pianino"),
               "midi-open.pianino": ("midi", "primary-midi.pianino"),
               "review-open.pianino": ("review", "primary-score.pianino")}
    for name, (label, member) in working.items():
        required.add("working/" + name)
        require(retained.get("working/" + name) == archives[label][member], "history opened different selected project")
    for name in ("primary-open.pianino", "primary-saved.pianino", "primary-restart.pianino"):
        required.add("working/" + name)
        decode(retained["working/" + name], data["primary"], resume=True)
    decode(retained["working/backup-open.pianino"], data["backup"], resume=False)
    require(retained["working/midi-open.pianino"] == (data["golden"] / "primary-midi.pianino").read_bytes(),
            "history independent MIDI changed")
    mutations = {"stale-index.json": data["primary_index"] + b" ",
                 "stale-primary.json": changed(data["primary"], RawNotation="changed after history plan")}
    for name, raw in mutations.items():
        required.add("refusals/" + name)
        require(retained.get("refusals/" + name) == raw, "history required source mutation absent")
    required.add("refusals/tampered.pianino")
    expected_tamper = bytearray(archives["tamper"]["primary.pianino"])
    expected_tamper[-1] ^= 1
    require(retained.get("refusals/tampered.pianino") == bytes(expected_tamper), "history archive tamper absent")
    require(set(retained) == required, "history retained file set differs")
    required_guards = ("preview_cancel_wrote_nothing", "index_change_cleared_selection", "list_did_not_read_missing_envelope",
                       "stale_index_wrote_nothing", "stale_envelope_wrote_nothing", "tamper_target_absent")
    require(all(report.get(key) is True for key in required_guards), "history required preservation guard missing")
    commands, replies = transcript(root, report)
    owned_barriers(report, commands, replies, BARRIERS)
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "history observation coverage")
    owners = {row["label"]: row for row in processes}
    observed = {}
    for row in observations:
        owner = owners[row["process"]]
        values, command = row.get("values", {}), row.get("command")
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"], "history observation owner")
        require(set(values) == {str(key) for key in METRICS} and all(type(v) is int for v in values.values())
                and values["0"] == values["43"] == 0, "history metrics/unexpected autoplay")
        require(type(command) is int and 1 <= command <= len(commands)
                and commands[command - 1]["request"]["op"] == "snapshot", "history observation lacks actual UIA snapshot")
        nodes = tree(replies[command]["result"], row["pid"])
        checked_geometry(nodes)
        observed[row["step"]] = (values, nodes)
    _, keyboard_source = observed["primary_source_only"]
    require(expected_state(keyboard_source, "import.source", "folder", "история-🎹"),
            "history keyboard source path not proven")
    for step in ("primary_list", "primary_list_wide", "primary_final_list", "backup_list", "midi_list", "review_list",
                 "stale_index_list", "stale_envelope_list", "tamper_list"):
        values, nodes = observed[step]
        require(values["860"] == values["865"] == values["866"] == 1 and values["862"] == 4
                and values["852"] == values["853"] == values["854"] == 0 and values["863"] == -1,
                "history listing state: " + step)
        kind = "backup" if step == "backup_list" else "primary"
        rows = index_rows(data[kind + "_index"])
        for n, row in enumerate(rows[:3]):
            node = nodes["import.history.row." + str(n)]
            require(row["Id"] in node["name"] and row["DocumentKey"].lower() in node["name"].lower()
                    and not node.get("selected", False), "history displayed row identity: " + step)
        require(nodes["import.history.index." + kind].get("selected") is True, "history explicit index selection")
        require(digest(data[kind + "_index"]) in nodes["import.status"]["name"],
                "history full index identity is not readable through production UIA")
    values, nodes = observed["primary_page2"]
    require(values["864"] == 1 and values["863"] == -1 and MISSING in nodes["import.history.row.0"]["name"],
            "history actual second page/missing unverified row absent")
    values, _ = observed["primary_back"]
    require(values["865"] == 1 and values["863"] == 0 and values["853"] == 0, "history Back did not preserve row/list")
    require(not observed["primary_keyboard_selected"][1]["import.proceed"]["enabled"],
            "history preview enabled without an archive destination")
    for step, kind, identity, position in (("primary_keyboard_selected", "primary", FIRST, 0),
            ("primary_final_selected", "primary", FIRST, 0), ("backup_selected", "backup", SECOND, 0),
            ("midi_selected", "primary", SECOND, 1), ("review_selected", "primary", REVIEW, 2),
            ("stale_index_selected", "primary", FIRST, 0), ("stale_envelope_selected", "primary", FIRST, 0),
            ("tamper_selected", "primary", FIRST, 0)):
        values, nodes = observed[step]
        key = "import.history.row." + str(position)
        require(values["863"] == position and values["861"] == int(kind == "backup")
                and nodes[key].get("selected") is True and identity in nodes[key]["name"]
                and nodes["import.history.versions"].get("selection") == [key], "history selected row identity")
        primary = data["review"] if identity == REVIEW else data["primary"]
        require(identity in nodes["import.status"]["name"] and digest(primary) in nodes["import.status"]["name"],
                "history selected signature/identity unavailable")
    values, _ = observed["primary_index_changed"]
    require(values["861"] == 1 and values["866"] == 0 and values["863"] == -1 and values["853"] == 0,
            "history index switch did not clear old identity")
    for step in ("primary_preview", "primary_final_preview", "backup_preview", "midi_preview", "review_preview",
                 "stale_index_preview", "stale_envelope_preview", "tamper_preview"):
        values, nodes = observed[step]
        require(values["853"] == 1 and values["852"] == values["854"] == values["855"] == values["865"] == 0
                and nodes["import.proceed"]["enabled"] and not nodes["import.open"]["enabled"], "history preview state")
    for label, _, _ in ARCHIVES:
        values, nodes = observed[label + "_archived"]
        require(values["854"] == 1 and values["852"] == 0 and values["856"] == -1
                and not nodes["import.open"]["enabled"], "history archive automatically selected a member")
    for label, member in (("primary", "primary.editor"), ("backup", "backup.editor"),
                          ("midi", "primary.midi"), ("review", "primary.score"), ("tamper", "primary.editor")):
        _, nodes = observed[label + "_project_selected"]
        key = "import.draft." + member
        require(nodes[key].get("selected") is True and nodes["import.open"]["enabled"]
                and nodes["import.draft.projects"].get("selection") == [key], "history explicit project selection")
    for step in ("primary_opened", "primary_saved", "primary_restart", "backup_opened", "backup_editor", "midi_opened", "review_opened"):
        values, _ = observed[step]
        require(values["850"] == 0 and values["697"] == 1 and values["690"] == 0, "history guarded working-copy installation")
    for step in ("primary_opened", "primary_saved", "primary_restart", "backup_editor"):
        values, _ = observed[step]
        require(tuple(values[str(key)] for key in (761, 762, 763, 764, 765, 766)) == (1, 55, 95, 81, 3, 1),
                "history native timing/manual state")
    for step in ("backup_primary_refused", "stale_index_refused", "stale_envelope_refused", "tamper_refused"):
        values, nodes = observed[step]
        require(values["855"] == values["315"] == 1 and values["852"] == 0
                and not nodes.get("import.open", {}).get("enabled", False)
                and isinstance(nodes.get("import.status", {}).get("name"), str), "history unsafe request did not refuse")
    require(observed["backup_primary_refused"][0]["861"] == 0
            and observed["backup_primary_refused"][0]["866"] == 0, "history malformed primary auto-fell back")
    require(not observed["review_preview"][1]["import.draft.primary.editor"]["enabled"], "history review opened unsupported editor")
    keyboard = report.get("keyboard", [])
    require([(row.get("label"), row.get("key")) for row in keyboard] == [
        ("primary_source_enter", 13), ("primary_destination_tab", 9),
        ("primary_row_enter", 13), ("primary_destination_enter", 13), ("primary_back_escape", 27)],
        "history keyboard route differs")
    require(all(row.get("pid") == owners["primary"]["pid"] and row.get("hwnd") == owners["primary"]["hwnd"]
                for row in keyboard), "history keyboard escaped owned window")
    captures = report.get("captures", [])
    require([(row.get("file"), row.get("step"), row.get("width"), row.get("height")) for row in captures] == list(FRAMES),
            "history screenshot coverage")
    for row in captures:
        raw = (root / row["file"]).read_bytes()
        require(row.get("sha256") == digest(raw) and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "history frame identity")
        png_pixels(raw, (row["width"], row["height"]))
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"], worker_sha256=report["worker_sha256"],
                bank_sha256=report["bank_sha256"], receipt_sha256=digest(receipt.read_bytes()), native_passed=True,
                observations=len(observations), commands=len(commands), clean_exits=len(processes), archives=len(archives),
                screenshots=len(captures), retained_files=len(retained), index_rows=4, lazy_missing_envelope=True,
                stale_selection_refusals=len(NEGATIVE), physical_input=False, physical_sound=False,
                physical_game=False, production_acceptance=False)


def self_test():
    data = inputs()
    require([row["Id"] for row in index_rows(data["primary_index"])] == list(IDS), "history fixture index")
    require([row["Id"] for row in index_rows(data["backup_index"])] == [SECOND, FIRST, REVIEW, MISSING], "history backup index order")
    variants = [b"{}", b"[", b"[null]", b"x" * (1024 * 1024 + 1)]
    for field, value in (("Id", "../outside"), ("Bytes", 0), ("Bytes", True),
                         ("Signature", "bad"), ("DocumentKey", "bad")):
        row = dict(data["rows"][0]); row[field] = value
        variants.append(json.dumps([row]).encode())
    variants.extend((json.dumps([data["rows"][0]] * 2).encode(),
                     json.dumps([data["rows"][0]] * 1001).encode()))
    refused = 0
    for raw in variants:
        try:
            index_rows(raw)
        except (ValueError, UnicodeError):
            refused += 1
    require(refused == len(variants), "history index reader accepted a negative control")
    # Adapt the preserved, already verified K archive only for this reader
    # control. It is never called a newly executed native/CLI proof.
    original = ROOT / "rust/progress/studio-3187-20261219-k/native/window/draft-transfer/archives/primary"
    with tempfile.TemporaryDirectory(prefix="history-reader-control-") as temporary:
        root = Path(temporary)
        for name, raw in files(original).items():
            (root / name).write_bytes(raw)
        index = data["primary_index"]
        (root / "history-index.json").write_bytes(index)
        lines = (root / "draft.manifest").read_text(encoding="utf-8").splitlines()
        lines[1] = "origin=history:primary:" + FIRST
        position = next(i for i, line in enumerate(lines) if line.startswith("file=primary"))
        lines.insert(position, f"file=history-index.json;{len(index)};{digest(index)}")
        manifest = ("\n".join(lines) + "\n").encode()
        (root / "draft.manifest").write_bytes(manifest)
        archive(root, digest(manifest), "primary", FIRST)
        for kind, identity in (("backup", FIRST), ("primary", SECOND)):
            try:
                archive(root, digest(manifest), kind, identity)
            except ValueError:
                refused += 1
        require(refused == len(variants) + 2, "history archive accepted another origin")
        (root / "history-index.json").write_bytes(index + b" ")
        try:
            archive(root, digest(manifest), "primary", FIRST)
        except ValueError:
            refused += 1
    require(refused == len(variants) + 3, "history archive accepted changed raw index")
    # Synthetic reader controls, explicitly not Windows observations. Rehash
    # each changed transcript so failures must come from its semantic contract,
    # rather than merely noticing an out-of-date checksum.
    owners = [dict(label=label, pid=n + 1, hwnd=100 + n) for n, label in enumerate(PROCESS_LABELS)]
    control = [(dict(label=row["label"] + "_bind", request=dict(op="bind", pid=row["pid"], hwnd=row["hwnd"])),
                dict(ok=True, result=None)) for row in owners]
    for label, op, identity in action_contract():
        request = dict(op=op, **({"key": identity} if op.startswith("retained") else {"id": identity}))
        reply = (dict(ok=False, error=NEGATIVE[label]) if label in NEGATIVE else
                 dict(ok=True, result={"retained_selection_item": True} if op == "keep" else None))
        control.append((dict(label=label, request=request), reply))
    control.append((dict(label="client_quit", request=dict(op="quit")), dict(ok=True, result=True)))
    with tempfile.TemporaryDirectory(prefix="history-transcript-control-") as temporary:
        root = Path(temporary)
        def written(rows):
            ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            lines = [(json.dumps(ready) + "\n").encode()]
            commands = []
            for n, (command, reply) in enumerate(rows, 1):
                raw = (json.dumps(reply) + "\n").encode()
                lines.append(raw)
                commands.append(dict(command, ordinal=n, response_bytes=len(raw), response_sha256=digest(raw)))
            raw = b"".join(lines)
            (root / "control.jsonl").write_bytes(raw)
            return dict(commands=commands, processes=owners, client_exit=0,
                        transcript=dict(file="control.jsonl", bytes=len(raw), sha256=digest(raw)))
        transcript(root, written(control))
        changed_success = [(command, dict(ok=True, result=True) if command["label"] == "primary_stale_page" else reply)
                           for command, reply in control]
        missing_refusal = [(command, reply) for command, reply in control if command["label"] != "primary_stale_index"]
        no_retained_pattern = [(command, dict(ok=True, result={"retained_selection_item": False})
                               if command["label"] == "primary_keep_row" else reply) for command, reply in control]
        for rows in (changed_success, missing_refusal, no_retained_pattern):
            try:
                transcript(root, written(rows))
            except ValueError:
                refused += 1
    require(refused == len(variants) + 6, "history transcript reader accepted missing/false refusal")
    return dict(reader_only=True, positive_indexes=2, positive_archives=1, positive_transcripts=1,
                negative_controls=refused, native_acceptance=False)


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        print(json.dumps(self_test(), sort_keys=True))
    else:
        require(len(sys.argv) == 5, "usage: history_transfer_receipt.py CHECK EXE PROFILE COMMIT")
        print(json.dumps(verify(*sys.argv[1:]), ensure_ascii=False, sort_keys=True))
