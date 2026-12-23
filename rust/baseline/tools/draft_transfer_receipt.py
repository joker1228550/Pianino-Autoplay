"""Read bounded native draft-transfer evidence without running the application.

The checks bind real cross-process UIA replies to exact snapshots, retained
archives, independent PN07/LRT1 decoding and the two tested executables. This
synthetic route does not assert physical input, audible sound or release QA.
"""
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
import re
import struct
import sys

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from draft_bridge_v2 import archive, changed, fixture, project, snapshot, source_bytes
from legacy_timing_receipt import rules_blob, signed_payload
from import_ui_barrier import expected_state, validate_retry, verify_barriers

ROOT = Path(__file__).resolve().parents[3]
SUBDIR = "draft-transfer"
SCHEMA = "pianino.draft-transfer.native.v1"
METRICS = (0, 43, 160, 162, 164, 165, 175, 315, 690, 691, 692, 694, 695, 697,
           760, 761, 762, 763, 764, 765, 766, 769, *range(850, 859))
STEPS = ("primary_home", "primary_route", "primary_paths", "primary_preview", "primary_cancelled",
         "primary_repreview", "primary_destination_reset", "primary_final_preview", "primary_archived",
         "primary_selected", "primary_opened", "primary_saved", "primary_restart",
         "backup_preview", "backup_archived", "backup_selected", "backup_opened", "backup_editor",
         "midi_preview", "midi_archived", "midi_selected", "midi_opened",
         "review_preview", "review_archived", "review_selected", "review_opened",
         "stale_preview", "stale_refused", "tamper_archived", "tamper_selected", "tamper_refused")
PROCESS_LABELS = ("primary", "restart", "backup", "midi", "review", "stale", "tamper")
FRAMES = (("draft-transfer-preview.png", "primary_preview", 880, 520),
          ("draft-transfer-preview-wide.png", "primary_repreview", 1024, 640),
          ("draft-transfer-archived.png", "primary_archived", 880, 520),
          ("draft-transfer-primary.png", "primary_opened", 880, 520),
          ("draft-transfer-review.png", "review_preview", 880, 520),
          ("draft-transfer-refused.png", "tamper_refused", 880, 520))
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "main.rs", "lib.rs", "win.rs", "draft_transfer.rs", "canvas.rs", "canvas/import.rs",
        "notes.rs", "notes/loading.rs", "notes/loading/selection.rs", "notes/writing/recovery.rs",
        "notes/writing.rs", "notes/writing/timing.rs", "win/import.rs", "win/import/drafts.rs",
        "win/document.rs", "win/document/loading.rs", "win/versions.rs", "win/recognition.rs",
        "win/accessibility.rs", "win/accessibility/scene.rs", "win/accessibility/import.rs", "win/accessibility/actions.rs",
        "win/accessibility/provider.rs", "accessibility.rs",
        "bin/pianino-profile.rs", "bin/profile/plan.rs", "bin/profile/draft_archive.rs",
        "bin/profile/draft_archive_v2.rs", "bin/profile/publication.rs", "bin/profile/destination.rs")),
    "rust/crates/midi/src/project_file/writing.rs",
    *("rust/baseline/tools/" + name for name in (
        "draft_transfer_window.py", "draft_transfer_receipt.py", "draft_transfer_inputs.py", "draft_bridge_v2.py",
        "import_ui_barrier.py",
        "legacy_timing_receipt.py", "accessibility_window.py", "accessibility_receipt.py",
        "accessibility_client.cs", "accessibility_client.ps1", "accessibility_fixture.py",
        "accessibility_versions_fixture.py", "desktop_settings_window.py", "desktop_settings_receipt.py",
        "browser_window.py", "browser_receipt.py", "preparation_settings_receipt.py",
        "webview2_loader.py", "package_portable.py")),
    ".github/scripts/rust_candidate_receipt.py", ".github/workflows/pianino-draft-transfer-focused.yml",
    ".github/workflows/pianino-rust3187-reference.yml",
    "rust/fixtures/draft-bridge-v1/provenance.json",
    "rust/fixtures/draft-bridge-v1/archive/primary.json", "rust/fixtures/draft-bridge-v1/archive/backup.json",
)
NEGATIVE = {"primary_stale_preview": "System.Windows.Automation.ElementNotAvailableException"}
BARRIERS = {
    "primary": [("primary_reselect_destination", "import.destination", "folder", "destination")],
    **{label: [(label + "_source", "import.source", "folder", "old-profile"),
               (label + "_destination", "import.destination", "folder", "destination")]
       for label in ("backup", "midi", "review", "stale", "tamper")},
}
ACTIONS = (
    ("primary_import", "invoke", "home.import"),
    ("primary_draft_mode", "toggle", "import.draft_mode"),
    ("primary_source_focus", "focus", "import.source"),
    ("primary_initial_plan", "invoke", "import.proceed"),
    ("primary_keep_preview", "keep", "import.proceed"),
    ("primary_stale_preview", "retained", "preview"),
    ("primary_second_plan", "invoke", "import.proceed"),
    ("primary_reselect_destination", "invoke", "import.destination"),
    ("primary_final_plan", "invoke", "import.proceed"),
    ("primary_stage", "invoke", "import.proceed"),
    ("primary_select", "select", "import.draft.primary.editor"),
    ("primary_open", "invoke", "import.open"),
    ("primary_save", "invoke", "source.text.save"),
    *((label + suffix, op, identity)
      for label, member in (("backup", "backup.editor"), ("midi", "primary.midi"), ("review", "primary.score"))
      for suffix, op, identity in (
          ("_import", "invoke", "home.import"), ("_draft_mode", "toggle", "import.draft_mode"),
          ("_source", "invoke", "import.source"), ("_destination", "invoke", "import.destination"),
          ("_plan", "invoke", "import.proceed"), ("_stage", "invoke", "import.proceed"),
          ("_select", "select", "import.draft." + member), ("_open", "invoke", "import.open"),
          *((("_source_view", "invoke", "studio.source"), ("_text_edit", "invoke", "source.action.legacy-text"))
            if label == "backup" else ()))),
    *((label + suffix, op, identity)
      for label in ("stale", "tamper")
      for suffix, op, identity in (
          ("_import", "invoke", "home.import"), ("_draft_mode", "toggle", "import.draft_mode"),
          ("_source", "invoke", "import.source"), ("_destination", "invoke", "import.destination"),
          ("_plan", "invoke", "import.proceed"), ("_stage", "invoke", "import.proceed"),
          *((("_select", "select", "import.draft.primary.editor"), ("_open", "invoke", "import.open"))
            if label == "tamper" else ()))),
)
FLAGS = ("physical_input", "physical_sound", "physical_game", "narrator_manual", "user_playlist",
         "full_corpus", "production_acceptance", "live_network")


def digest(raw):
    return sha256(raw).hexdigest()


def file_bytes(root, row, maximum=8 * 1024 * 1024):
    name = row.get("file")
    require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_./-]+", name)
            and not PurePosixPath(name).is_absolute()
            and all(part not in (".", "..") for part in name.split("/")), "unsafe draft proof filename")
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= maximum, "missing/large draft proof file")
    raw = path.read_bytes()
    require(type(row.get("bytes")) is int and row["bytes"] == len(raw)
            and row.get("sha256") == digest(raw), "draft proof file mismatch: " + name)
    return raw


def decode(raw, envelope, *, resume):
    """Independent reader accepts saved editor positions but never a changed score."""
    payload = signed_payload(raw, 108)
    require(payload[:12] == b"PNPROJ07LTXT", "draft transfer legacy dialect absent")
    flags, source_len, active_len, text_len = struct.unpack_from("<4I", payload, 12)
    anchor, caret, top, rule_len = struct.unpack_from("<4I", payload, 60)
    require(flags == int(resume) and 0 < source_len <= 4 * 1024 * 1024 and active_len == 0
            and text_len <= 2_000_000 and 24 <= rule_len <= 460824
            and len(payload) == 76 + source_len + text_len + rule_len, "draft transfer editable bounds/activation")
    original = source_bytes(envelope)
    source = payload[76:76 + source_len]
    from draft_bridge_v2 import single_project
    single_project(source, original)
    require(payload[28:60] == sha256(original).digest(), "draft transfer source identity changed")
    raw_text = payload[76 + source_len:76 + source_len + text_len]
    content = snapshot(envelope)
    expected = content["RawNotation"] if content["HasRawDraft"] else content["Document"]["Notes"]
    require(raw_text.decode("utf-8") == expected and anchor <= text_len and caret <= text_len
            and top <= len(expected), "draft transfer raw text/position")
    raw_text[:anchor].decode("utf-8"); raw_text[:caret].decode("utf-8")
    rules = rules_blob(payload[-rule_len:])
    markers = content.get("CustomizedPauses") or ""
    require(rules == dict(normal=55, fast=95, hold=81, mappings=[[113, 119]],
                         pauses=[[32, 20, int(" " in markers)], [58, 0, int(":" in markers)],
                                 [59, 55, int(";" in markers)]]), "draft transfer rule/manual ownership")
    return dict(text=expected, rules=rules, source_sha256=digest(source), active=False, resume=resume)


def checked_geometry(nodes):
    rx, ry, rw, rh = nodes["pianino.studio"]["bounds"]
    visible = []
    for key, node in nodes.items():
        if key.startswith("import.") and node["focusable"] and not node["offscreen"]:
            x, y, w, h = node["bounds"]
            require(rx <= x and ry <= y and x + w <= rx + rw + 1 and y + h <= ry + rh + 1,
                    "draft transfer action escaped client: " + key)
            for previous, (px, py, pw, ph) in visible:
                require(max(x, px) >= min(x + w, px + pw) or max(y, py) >= min(y + h, py + ph),
                        "draft transfer action overlap: " + previous + "/" + key)
            visible.append((key, (x, y, w, h)))


def _transcript(root, report):
    raw = file_bytes(root, report["transcript"], 8 * 1024 * 1024)
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "draft transfer requires actual cross-process UIA")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and len(commands) <= 256 and len(replies) == len(commands) + 1,
            "draft transfer UIA transcript count")
    labels = set()
    for index, row in enumerate(commands, 1):
        label = row.get("label")
        require(isinstance(label, str) and label not in labels, "duplicate draft UIA command label")
        labels.add(label)
        require(row.get("ordinal") == index and row.get("response_sha256") == digest(lines[index])
                and row.get("response_bytes") == len(lines[index]), "draft transfer UIA receipt mismatch")
        if label in NEGATIVE:
            require(replies[index].get("ok") is False and replies[index].get("error") == NEGATIVE[label],
                    "draft transfer negative UIA call did not refuse")
        elif replies[index].get("ok") is not True:
            validate_retry(commands, index, replies, STEPS,
                           [spec for specs in BARRIERS.values() for spec in specs])
    require(set(NEGATIVE) <= labels and report.get("client_exit") == 0, "draft transfer stale UIA/client exit missing")
    actual = [(row["label"], row["request"]["op"], row["request"].get("id", row["request"].get("key")))
              for row in commands if row["request"]["op"] not in ("bind", "snapshot", "quit")]
    require(actual == list(ACTIONS), "draft transfer production action contract differs")
    bindings = [row for row in commands if row["request"]["op"] == "bind"]
    require(len(bindings) == len(PROCESS_LABELS), "draft transfer process binding count")
    for command, owner in zip(bindings, report["processes"]):
        require(command["label"] == owner["label"] + "_bind"
                and command["request"].get("pid") == owner["pid"]
                and command["request"].get("hwnd") == owner["hwnd"], "draft transfer process binding differs")
    return commands, replies


def check_transition_barriers(report, commands, replies):
    owners = {row["label"]: row for row in report["processes"]}
    active = None
    bindings, snapshots = {}, {}
    for index, command in enumerate(commands, 1):
        request = command["request"]
        if request["op"] == "bind":
            active = (request["pid"], request["hwnd"])
        if active is not None:
            bindings[index] = active
        if command["label"].startswith("barrier_") and replies[index].get("ok") is True:
            require(request["op"] == "snapshot" and active is not None,
                    "draft barrier did not observe actual owner")
            snapshots[index] = tree(replies[index]["result"], active[0])
    rows = report.get("transition_barriers", [])
    require([row.get("label") for row in rows] ==
            [spec[0] for specs in BARRIERS.values() for spec in specs],
            "draft transfer barrier coverage or order differs")
    for label, specs in BARRIERS.items():
        names = {spec[0] for spec in specs}
        verify_barriers({"transition_barriers": [row for row in rows if row["label"] in names]},
                        commands, snapshots, owners[label], specs, bindings=bindings)


def client_bootstrap(value):
    require(isinstance(value, dict)
            and set(value) == {"phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"}
            and value["phase"] == "client-bootstrap"
            and type(value["timeout_ms"]) is int and value["timeout_ms"] == 45000
            and type(value["startup_ms"]) is int and 0 <= value["startup_ms"] <= 45000
            and type(value["pid"]) is int and value["pid"] > 0
            and value["exit_code"] is None and value["ready"] is True,
            "draft transfer bounded UIA bootstrap was not observed")


def bootstrap_self_test():
    observed = dict(phase="client-bootstrap", timeout_ms=45000, startup_ms=14000,
                    pid=17, exit_code=None, ready=True)
    client_bootstrap(observed)
    variants = [None, {}, {**observed, "extra": True}]
    for key, value in (("phase", "client"), ("timeout_ms", 12000), ("timeout_ms", 45000.0),
                       ("startup_ms", -1), ("startup_ms", 45001), ("startup_ms", True),
                       ("pid", 0), ("pid", True), ("exit_code", 0), ("ready", False), ("ready", 1)):
        variants.append({**observed, key: value})
    for value in variants:
        try:
            client_bootstrap(value)
        except ValueError:
            continue
        raise ValueError("draft transfer accepted an invalid UIA bootstrap")
    return len(variants)


def verify(path, exe, worker, commit):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / "check.json"
    root = receipt.parent
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "draft transfer source/schema")
    require(report.get("passed") is True and report.get("clean_exits") == len(PROCESS_LABELS),
            "draft transfer proof incomplete")
    client_bootstrap(report.get("client_startup"))
    require(report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()), "draft transfer tested binaries differ")
    require(all(report.get(key) is False for key in FLAGS), "draft transfer unsupported acceptance claim")
    input_bytes = (root.parent.parent / "inputs.json").read_bytes()
    inputs = parse_json(input_bytes)
    require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and report.get("inputs_sha256") == digest(input_bytes)
            and all(inputs.get(key) == report.get(key) for key in
                    ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256"))
            and inputs.get("production_acceptance") is False and inputs.get("portable_built") is False,
            "draft transfer pinned input readback differs")
    sources = report.get("source_files", [])
    require([row.get("file") for row in sources] == list(SOURCE_FILES), "draft transfer source inventory differs")
    for row in sources:
        require(row.get("sha256") == digest((ROOT / row["file"]).read_bytes()), "draft source differs: " + row["file"])
    process_rows = report.get("processes", [])
    require([row.get("label") for row in process_rows] == list(PROCESS_LABELS)
            and all(type(row.get("pid")) is int and row["pid"] > 0 and type(row.get("hwnd")) is int and row["hwnd"] > 0
                    for row in process_rows), "draft process inventory differs")
    require(report.get("process_exits") == [dict(label=row["label"], pid=row["pid"], code=0) for row in process_rows],
            "draft processes did not close normally")
    files = report.get("files", [])
    require(len({row.get("file") for row in files}) == len(files), "draft evidence duplicate file")
    retained = {row["file"]: file_bytes(root, row) for row in files}
    golden, _ = fixture()
    primary = (golden / "primary.json").read_bytes(); backup = (golden / "backup.json").read_bytes()
    require(retained.get("fixture/primary.json") == primary and retained.get("fixture/backup.json") == backup,
            "draft transfer owned fixtures changed")
    review = changed(primary, CustomizedPauses="@")
    require(retained.get("fixture/review-primary.json") == review, "draft transfer review fixture changed")
    archive_rows = report.get("archives", [])
    require([row.get("label") for row in archive_rows] == ["primary", "backup", "midi", "review", "tamper"],
            "draft transfer archive coverage")
    archives = {}
    for row in archive_rows:
        label = row["label"]
        directory = root / "archives" / label
        fields, inventory = archive(directory, row["sha256"], 2)
        require(row.get("files") == sorted(inventory) and row.get("unchanged_after") is True,
                "draft transfer archive inventory/protection")
        require(inventory["primary.json"] == (review if label == "review" else primary)
                and inventory["backup.json"] == backup, "draft transfer archived raw originals changed")
        require(fields["backup"] == "converted" and fields["backup.markers"] == "matched"
                and fields["backup.manual-count"] == "1", "draft transfer backup semantic state")
        if label == "review":
            require(fields["primary"] == "review-markers" and fields["primary.markers"] == "unmatched"
                    and fields["primary.unmatched-count"] == "1" and fields["primary.editor"] == "none"
                    and "primary.pianino" not in inventory and "primary-score.pianino" in inventory,
                    "draft transfer review did not preserve exact score separately")
        else:
            require(fields["primary"] == "converted-separate-midi" and fields["primary.editor"] == "legacy-text-v1"
                    and fields["primary.manual-count"] == "1" and "primary-midi.pianino" in inventory,
                    "draft transfer primary semantic state")
            project(inventory["primary.pianino"], source_bytes(primary), snapshot(primary)["RawNotation"], True, ";")
        project(inventory["backup.pianino"], source_bytes(backup), snapshot(backup)["Document"]["Notes"], False, ":")
        archives[label] = inventory
    required_files = {"fixture/primary.json", "fixture/backup.json", "fixture/review-primary.json",
                      "working/primary-open.pianino", "working/primary-saved.pianino", "working/primary-restart.pianino",
                      "working/backup-open.pianino", "working/midi-open.pianino", "working/review-open.pianino", "refusals/tampered.pianino",
                      "refusals/stale-primary.json"}
    for label, inventory in archives.items():
        required_files.update("archives/" + label + "/" + name for name in (*inventory, "draft.manifest"))
        required_files.update("after/" + label + "/" + name for name in (*inventory, "draft.manifest"))
        for name, original in inventory.items():
            require(retained.get("after/" + label + "/" + name) == original, "archive changed after native action")
        require(retained.get("after/" + label + "/draft.manifest") == retained.get("archives/" + label + "/draft.manifest"),
                "archive manifest changed after native action")
        for slot, expected in (("primary", review if label == "review" else primary), ("backup", backup)):
            name = "sources-after/" + label + "/" + slot + ".json"
            required_files.add(name)
            require(retained.get(name) == expected, "native transfer changed old JSON")
    require(set(retained) == required_files, "draft transfer retained file set differs")
    require(retained["working/primary-open.pianino"] == archives["primary"]["primary.pianino"], "primary opened different bytes")
    for name in ("primary-open.pianino", "primary-saved.pianino", "primary-restart.pianino"):
        decode(retained["working/" + name], primary, resume=True)
    require(retained["working/backup-open.pianino"] == archives["backup"]["backup.pianino"], "backup opened different bytes")
    decode(retained["working/backup-open.pianino"], backup, resume=False)
    require(retained["working/midi-open.pianino"] == archives["midi"]["primary-midi.pianino"] == (golden / "primary-midi.pianino").read_bytes(), "independent MIDI copy changed")
    require(retained["working/review-open.pianino"] == archives["review"]["primary-score.pianino"], "review score opened different bytes")
    require(retained["refusals/tampered.pianino"] != archives["tamper"]["primary.pianino"], "tamper was not performed")
    require(retained["refusals/stale-primary.json"] == changed(primary, RawNotation="changed after plan"), "stale source was not changed")
    for key in ("cancel_wrote_nothing", "destination_reset_wrote_nothing", "stale_wrote_nothing", "tamper_target_absent",
                "primary_source_unchanged", "backup_source_unchanged", "midi_source_unchanged", "review_source_unchanged", "tamper_source_unchanged"):
        require(report.get(key) is True, "draft transfer required preservation check absent: " + key)
    commands, replies = _transcript(root, report)
    check_transition_barriers(report, commands, replies)
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "draft transfer observation coverage")
    observed = {}
    owners = {row["label"]: row for row in process_rows}
    for row in observations:
        owner = owners[row["process"]]
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"], "draft observation owner differs")
        values = row.get("values", {})
        require(set(values) == {str(key) for key in METRICS} and all(type(v) is int for v in values.values())
                and values["0"] == 0 and values["43"] == 0, "draft transfer metric type or unexpected autoplay")
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(commands) and commands[index - 1]["request"]["op"] == "snapshot",
                "draft transfer observation not bound to UIA snapshot")
        nodes = tree(replies[index]["result"], row["pid"])
        checked_geometry(nodes)
        observed[row["step"]] = (values, nodes)
    _, primary_paths = observed["primary_paths"]
    require(expected_state(primary_paths, "import.source", "folder", "old-profile")
            and expected_state(primary_paths, "import.destination", "folder", "destination")
            and primary_paths["import.proceed"]["enabled"], "keyboard-selected draft paths not proven")
    for step in ("primary_preview", "primary_repreview", "primary_final_preview", "backup_preview", "midi_preview", "review_preview", "stale_preview"):
        values, nodes = observed[step]
        require(values["850"] == values["851"] == values["853"] == 1 and values["852"] == values["854"] == values["855"] == 0,
                "draft preview state: " + step)
        require(nodes["import.proceed"]["enabled"] and not nodes["import.open"]["enabled"], "preview enabled unconfirmed opening")
    for step in ("primary_archived", "backup_archived", "midi_archived", "review_archived", "tamper_archived"):
        values, nodes = observed[step]
        require(values["854"] == 1 and values["852"] == 0 and values["856"] == -1
                and not nodes["import.open"]["enabled"], "archived draft auto-selected a project")
    for step, selected in (("primary_selected", "primary.editor"), ("backup_selected", "backup.editor"),
                           ("midi_selected", "primary.midi"), ("review_selected", "primary.score"), ("tamper_selected", "primary.editor")):
        values, nodes = observed[step]
        key = "import.draft." + selected
        require(nodes[key].get("selected") is True and nodes["import.open"]["enabled"]
                and nodes["import.draft.projects"].get("selection") == [key], "explicit member choice missing")
    for step in ("primary_opened", "primary_saved", "primary_restart", "backup_opened", "backup_editor", "midi_opened", "review_opened"):
        values, nodes = observed[step]
        require(values["850"] == 0 and values["697"] == 1 and values["690"] == 0,
                "draft working copy not installed through guarded loader: " + step)
    for step in ("primary_opened", "primary_saved", "primary_restart", "backup_editor"):
        values, _ = observed[step]
        require((values["761"], values["762"], values["763"], values["764"], values["765"], values["766"]) == (1, 55, 95, 81, 3, 1),
                "native migrated timing fields differ")
        marker = ":" if step == "backup_editor" else ";"
        require(observations[STEPS.index(step)]["pauses"] == {"32": [20, 0], "58": [0, int(marker == ":")], "59": [55, int(marker == ";")]},
                "native migrated manual markers differ")
    _, review_nodes = observed["review_preview"]
    require(not review_nodes["import.draft.primary.editor"]["enabled"]
            and isinstance(review_nodes.get("import.status", {}).get("name"), str)
            and "пауз" in review_nodes["import.status"]["name"].lower(), "review explanation unavailable")
    for step in ("stale_refused", "tamper_refused"):
        values, nodes = observed[step]
        require(values["855"] == 1 and values["315"] == 1 and values["852"] == 0
                and not nodes["import.open"]["enabled"], "unsafe draft request did not refuse: " + step)
    keyboard = report.get("keyboard", [])
    require([(row.get("label"), row.get("key")) for row in keyboard] ==
            [("primary_source_enter", 13), ("primary_destination_tab", 9), ("primary_destination_enter", 13), ("primary_cancel_escape", 27)],
            "draft keyboard scenario differs")
    primary_owner = owners["primary"]
    require(all(row.get("pid") == primary_owner["pid"] and row.get("hwnd") == primary_owner["hwnd"] for row in keyboard),
            "draft keyboard targeted a foreign window")
    captures = report.get("captures", [])
    require([(row.get("file"), row.get("step"), row.get("width"), row.get("height")) for row in captures] == list(FRAMES),
            "draft transfer screenshot coverage")
    for row in captures:
        raw = (root / row["file"]).read_bytes()
        require(row.get("sha256") == digest(raw) and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "draft transfer frame identity")
        png_pixels(raw, (row["width"], row["height"]))
    return dict(schema=SCHEMA, commit=commit, exe_sha256=report["exe_sha256"],
                worker_sha256=report["worker_sha256"], bank_sha256=report["bank_sha256"],
                receipt_sha256=digest(receipt.read_bytes()),
                native_passed=True, observations=len(observations), commands=len(commands),
                clean_exits=len(PROCESS_LABELS), archives=len(archives), screenshots=len(captures),
                retained_files=len(retained), physical_input=False, physical_sound=False,
                physical_game=False, production_acceptance=False)


def self_test():
    # Reuse already committed J bytes. This is a reader control only; no PE,
    # application state, Windows or production acceptance is inferred here.
    bootstrap_controls = bootstrap_self_test()
    source = ROOT / "rust/progress/studio-3187-20261219-j/local/cli-proof/v2-incomplete/archive"
    primary = (source / "primary.json").read_bytes()
    backup = (source / "backup.json").read_bytes()
    raw = (source / "primary.pianino").read_bytes()
    decode(raw, primary, resume=True)
    decode((source / "backup.pianino").read_bytes(), backup, resume=False)
    def signed(changed):
        return bytes(changed) + sha256(changed).digest()
    variants = [raw[:-1], raw + b"x"]
    payload = bytearray(raw[:-32]); payload[12] = 0; variants.append(signed(payload))
    payload = bytearray(raw[:-32]); payload[28] ^= 1; variants.append(signed(payload))
    payload = bytearray(raw[:-32]); payload[-1] ^= 1; variants.append(signed(payload))
    payload = bytearray(raw[:-32]); payload[20] = 1; variants.append(signed(payload))
    payload = bytearray(raw[:-32]); payload[60:64] = struct.pack("<I", 2_000_001); variants.append(signed(payload))
    refused = 0
    for candidate in variants:
        try:
            decode(candidate, primary, resume=True)
        except (ValueError, UnicodeError, struct.error):
            refused += 1
    try:
        decode(raw, backup, resume=True)
    except (ValueError, UnicodeError, struct.error):
        refused += 1
    require(refused == 8, "independent draft reader controls accepted a changed project")
    return dict(reader_only=True, positive_projects=2, negative_controls=refused,
                bootstrap_negative_controls=bootstrap_controls, native_acceptance=False)


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        print(json.dumps(self_test(), sort_keys=True))
    else:
        require(len(sys.argv) == 5, "usage: draft_transfer_receipt.py CHECK EXE PROFILE COMMIT")
        print(json.dumps(verify(*sys.argv[1:]), ensure_ascii=False, sort_keys=True))
