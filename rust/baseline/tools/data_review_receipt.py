"""Independent U05 byte/tree/UIA reader. Never executes the application."""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from browser_receipt import png_pixels
from data_receipt import fixture_files
from document_replace_receipt import require_ordinary
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, SCHEMA as INPUT_SCHEMA, fixture_bytes, variant_bytes
from r2_personal_assist_receipt import FLAGS, ROOT, checked_binary, source_binding as personal_sources, source_tree
from score_fragment_receipt import owned_surface, stale_refusal

SCHEMA, PROCESS = "pianino.data-review.native.v1", "data-review"
DATA_METRICS = tuple(range(41))
CAPTURES = {"data-manifest-880x520.png": "manifest-ready",
            "data-stale-refused-880x520.png": "changed-input-refused",
            "data-result-880x520.png": "cleanup-completed",
            "data-related-880x520.png": "related-actions",
            "data-migration-880x520.png": "migration-ready"}
BOUNDARIES = {"data-initial": "open-data", "native-readonly": "native-calculate",
    "legacy-chosen": "legacy-scope", "review-ready": "calculate", "manifest-ready": "show-manifest",
    "confirmation-first": "begin-confirmation", "confirmation-cancelled": "cancel-confirmation",
    "confirmation-second": "begin-again", "stale-provider-refused": "stale-confirmation",
    "changed-input-refused": "apply-stale-plan", "fresh-review": "recalculate",
    "fresh-confirmation-ready": "fresh-confirmation", "cleanup-completed": "apply-fresh-plan",
    "empty-review": "verify-empty-plan", "related-actions": "open-related",
    "backup-ready": "open-backup", "backup-returned": "leave-backup",
    "migration-ready": "open-migration", "migration-returned": "leave-migration",
    "browser-choices": "open-browser", "browser-no-window": "focus-unopened-online",
    "related-again": "browser-back", "data-returned": "related-back",
    "settings-returned": "data-back", "studio-returned": "return-studio"}
ACTIONS = ((PROCESS + "-bind", "bind", None),
    (PROCESS + "-open-library", "invoke", "home.music"),
    (PROCESS + "-open-song", "invoke", "library.song.43"),
    ("open-settings-navigation-menu", "invoke", "navigation.menu"),
    ("open-settings", "invoke", "navigation.settings"),
    ("open-data", "invoke", "settings.data"), ("native-scope", "invoke", "data.native"),
    ("native-calculate", "invoke", "data.primary"), ("legacy-scope", "invoke", "data.legacy"),
    ("select-pages", "toggle", "data.category.pages"), ("select-covers", "toggle", "data.category.covers"),
    ("calculate", "invoke", "data.primary"), ("show-manifest", "invoke", "data.contents"),
    ("begin-confirmation", "invoke", "data.primary"), ("keep-confirmation", "keep", "data.confirm"),
    ("cancel-confirmation", "invoke", "data.cancel"), ("begin-again", "invoke", "data.primary"),
    ("stale-confirmation", "retained-invoke", None), ("apply-stale-plan", "invoke", "data.confirm"),
    ("recalculate", "invoke", "data.primary"), ("fresh-confirmation", "invoke", "data.primary"),
    ("apply-fresh-plan", "invoke", "data.confirm"), ("verify-empty-plan", "invoke", "data.primary"),
    ("open-related", "invoke", "data.related"), ("open-backup", "invoke", "data.backup"),
    ("leave-backup", "invoke", "library.transfer.leave"), ("open-migration", "invoke", "data.migrate"),
    ("leave-migration", "invoke", "import.back"), ("open-browser", "invoke", "data.browser"),
    ("focus-unopened-online", "invoke", "data.browser.online-sequencer"),
    ("browser-back", "invoke", "data.back"), ("related-back", "invoke", "data.back"),
    ("data-back", "invoke", "data.back"),
    ("return-studio-navigation-menu", "invoke", "navigation.menu"),
    ("return-studio", "invoke", "navigation.studio"), ("client_quit", "quit", None))


def digest(raw):
    return sha256(raw).hexdigest()


def inventory(root):
    root = Path(root)
    require_ordinary(root, directory=True)
    rows = []
    for path in sorted(root.rglob("*")):
        if path.is_dir():
            require_ordinary(path, directory=True)
            continue
        require_ordinary(path)
        require(path.stat().st_size <= 2 * 1024 * 1024, "U05 fixture file exceeds size bound")
        raw = path.read_bytes()
        rows.append(dict(path=path.relative_to(root).as_posix(), length=len(raw), sha256=digest(raw)))
    require(len(rows) <= 20, "U05 fixture tree exceeds file bound")
    return sorted(rows, key=lambda row: row["path"])


def expected_inventory(files):
    return [dict(path=name, length=len(raw), sha256=digest(raw)) for name, raw in sorted(files.items())]


def source_binding(commit):
    rows = personal_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in (
        "data_review_window.py", "data_review_receipt.py", "test_data_review_receipt.py", "data_receipt.py")]
    names += ["rust/crates/neon/src/" + name for name in (
        "maintenance.rs", "maintenance/parse.rs", "maintenance/manifest.rs", "maintenance/manifest/tests.rs",
        "win/data.rs", "win/data/access.rs", "win/data/interaction.rs", "win/data/linked.rs", "win/data/worker.rs", "win/data/process.rs",
        "win/accessibility/data.rs", "win/accessibility/data_tests.rs", "canvas/data.rs",
        "win/browser_window.rs", "win/music.rs", "win/music/transfer.rs", "win/import.rs",
        "win/accessibility/import.rs", "win/accessibility/transfer.rs",
        "bin/profile/cache_cleanup.rs", "bin/profile/storage.rs", "bin/profile/plan.rs")]
    for name in names:
        if name in known:
            continue
        raw = (ROOT / name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                "uncommitted U05 source: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        known.add(name)
    return rows



def checked_relative(root, row, maximum=16 * 1024 * 1024):
    """Read one retained relative file without relaxing the basename reader.

    Producers retain cache trees under cache-<boundary>/Cache/... . Every
    directory and the leaf must be an ordinary object beneath this root;
    path normalization, links, hardlinks and Windows alternate streams fail.
    """
    require(isinstance(row, dict), "U05 retained file record")
    name = row.get("file")
    require(isinstance(name, str) and 0 < len(name) <= 1024
            and not any(character in name for character in ("\\", ":", "\0")),
            "U05 retained relative path syntax")
    parts = name.split("/")
    require(len(parts) <= 16 and all(part and part not in (".", "..") for part in parts)
            and PurePosixPath(name).as_posix() == name and not PurePosixPath(name).is_absolute(),
            "U05 retained relative path normalization")
    require(type(row.get("bytes")) is int and 0 <= row["bytes"] <= maximum,
            "U05 retained file byte bound")
    root = Path(root)
    require_ordinary(root, directory=True)
    anchor = root.resolve(strict=True)
    parent = root
    for part in parts[:-1]:
        parent /= part
        require_ordinary(parent, directory=True)
    path = parent / parts[-1]
    require_ordinary(path)
    require(path.resolve(strict=True).is_relative_to(anchor), "U05 retained file escaped root")
    return checked(parent, dict(row, file=parts[-1]), maximum=maximum)


def retained_files(root, rows):
    require(isinstance(rows, list), "U05 retained file list")
    files = {}
    for row in rows:
        raw = checked_relative(root, row)
        name = row["file"]
        require(name not in files, "U05 duplicate retained file path")
        files[name] = raw
    return files


def surface(nodes):
    for identity in ("data.native", "data.legacy", "data.contents", "data.path", "data.primary", "data.back", "data.related"):
        row = nodes.get(identity, {})
        require(row.get("control_type") == 50000 and row.get("offscreen") is False
                and 10000 in row.get("patterns", []), "U05 semantic action missing: " + identity)
    search = nodes.get("data.search", {})
    require(search.get("control_type") == 50004 and 10002 in search.get("patterns", [])
            and search.get("value_readonly") is False, "U05 searchable categories/manifest missing")
    require(nodes.get("data.list", {}).get("control_type") == 50008
            and nodes.get("data.scope", {}).get("control_type") == 50020
            and nodes.get("data.report", {}).get("control_type") == 50020, "U05 readable scope/report missing")


def linked_surface(nodes, kind):
    expected = {
        "related": ("data.backup", "data.migrate", "data.browser", "data.back"),
        "browser": ("data.browser.online-sequencer", "data.browser.virtual-piano", "data.back"),
        "backup": ("library.transfer.full", "library.transfer.leave"),
        "migration": ("import.source", "import.destination", "import.back"),
    }[kind]
    for identity in expected:
        row = nodes.get(identity, {})
        require(row.get("control_type") == 50000 and row.get("offscreen") is False
                and row.get("enabled") is True and 10000 in row.get("patterns", []),
                "U05 connected route control missing: " + identity)
    require("data.confirm" not in nodes and "data.primary" not in nodes and "data.list" not in nodes,
            "U05 connected destination retained actionable cleanup controls")
    if kind == "migration":
        require(nodes.get("import.proceed", {}).get("name") == "Проверить план",
                "U05 migration unexpectedly has an accepted input plan")
    if kind in ("backup", "migration"):
        require(not any(key.startswith("data.") for key in nodes), "U05 hidden parent is actionable")


def manifest_surface(nodes, files, eligible, confirm=False):
    surface(nodes)
    require(nodes["data.list"]["name"] == "Состав плана очистки", "U05 did not show exact manifest")
    ordered = sorted(eligible, key=lambda name: ("/covers/" in name, PurePosixPath(name).name))
    rows = {name: row for name, row in nodes.items() if name.startswith("data.file.")}
    require(set(rows) == {f"data.file.{n}" for n in range(len(ordered))}, "U05 missing/extra exact plan files")
    for index, path in enumerate(ordered):
        row, raw = rows[f"data.file.{index}"], files[path]
        help_text = row.get("help", "")
        require(row.get("name") == PurePosixPath(path).name and row.get("control_type") == 50000
                and row.get("parent") == "data.list" and row.get("enabled") is True
                and path.replace("/", "\\") in help_text.replace("/", "\\")
                and f"Логические байты: {len(raw)}" in help_text and digest(raw) in help_text,
                "U05 exact file name/path/bytes/digest mismatch")
    if confirm:
        confirm_node, cancel = nodes.get("data.confirm", {}), nodes.get("data.cancel", {})
        require(confirm_node.get("enabled") is True and cancel.get("enabled") is True
                and cancel.get("focused") is True and confirm_node.get("focused") is False,
                "U05 confirmation lacks safe initial focus")
        require(nodes["data.primary"].get("enabled") is False, "U05 old primary remains active on confirmation")
        text = confirm_node.get("help", "")
        require(f"{len(eligible)} файлов, {sum(len(files[name]) for name in eligible)} логических байт" in text
                and re.search(r"плану [0-9a-f]{64}", text) and "не удаляются" in text
                and "не восстанавливает уже удалённое" in text, "U05 concrete consent omits scope/consequences")


def transcript(root, report, owner):
    commands = report.get("commands", [])
    require(isinstance(commands, list) and 50 <= len(commands) <= 600, "U05 command count")
    actions = [row for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require([(row.get("label"), row.get("request", {}).get("op"), row.get("request", {}).get("id"))
             for row in actions] == list(ACTIONS), "U05 native action order differs")
    lines = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(len(replies) == len(commands) + 1 and report.get("client_exit") == 0
            and replies[0] == report.get("client") == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "U05 UIA client/transcript mismatch")
    snapshots, labels = {}, set()
    for ordinal, (command, reply, raw) in enumerate(zip(commands, replies[1:], lines[1:]), 1):
        label, request = command.get("label"), command.get("request", {})
        require(command.get("ordinal") == ordinal and label not in labels
                and command.get("response_bytes") == len(raw) and command.get("response_sha256") == digest(raw),
                "U05 response bytes/order mismatch")
        labels.add(label)
        op = request.get("op")
        if op == "snapshot":
            require(request == dict(op="snapshot") and re.fullmatch(r".+-snapshot-[0-9]+", label), "U05 snapshot payload")
            if reply.get("ok") is False:
                stale_refusal(reply)
                continue
            require(reply.get("ok") is True, "U05 failed snapshot")
            nodes = tree(reply["result"], owner["pid"])
            owned_surface(nodes, owner)
            geometry(nodes, (880, 520))
            snapshots[ordinal] = nodes
        elif op == "bind":
            require(request == dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"])
                    and reply.get("ok") is True and reply["result"].get("process_id") == owner["pid"]
                    and reply["result"].get("native_window_handle") == owner["hwnd"]
                    and reply["result"].get("automation_id") == "pianino.studio", "U05 owner bind")
        elif op == "retained-invoke":
            require(request == dict(op=op, key="old-data-confirm"), "U05 stale consent payload")
            stale_refusal(reply)
        else:
            require(reply.get("ok") is True, "U05 native action failed: " + label)
            if op in ("invoke", "toggle"):
                require(set(request) == {"op", "id", "text", "number"}
                        and request["text"] == "" and type(request["number"]) is int and request["number"] == 0,
                        "U05 native action payload")
            elif op == "keep":
                require(request == dict(op=op, id="data.confirm", key="old-data-confirm"), "U05 retained consent payload")
            else:
                require(request == dict(op="quit"), "U05 unexpected action")
    return snapshots


def observations(report, snapshots):
    before, eligible = fixture_files()
    changed, _ = fixture_files(True)
    after = {name: raw for name, raw in changed.items() if name not in eligible}
    by_action = {row["label"]: row["ordinal"] for row in report["commands"] if row["request"]["op"] != "snapshot"}
    rows, baseline, previous = {}, None, 0
    for row in report.get("observations", []):
        step, ordinal = row.get("step"), row.get("command")
        require(step not in rows and type(ordinal) is int and previous < ordinal and ordinal in snapshots,
                "U05 observation sequence")
        previous, rows[step] = ordinal, row
        require(row.get("process") == PROCESS and row.get("kind") == "studio" and row.get("size") == [880, 520],
                "U05 observation process/geometry")
        if step in BOUNDARIES:
            require(max(index for index in by_action.values() if index < ordinal) == by_action[BOUNDARIES[step]],
                    "U05 observation moved across an action: " + step)
        expected = before if ordinal < by_action["apply-stale-plan"] else changed if ordinal < by_action["apply-fresh-plan"] else after
        # The producer's pre-Invoke read observes the deliberately changed input.
        if step == "apply-stale-plan-before":
            expected = changed
        require(row.get("cache_files") == expected_inventory(expected), "U05 file tree changed outside the explicit action: " + step)
        metrics = row.get("data_metrics", {})
        require(set(metrics) == {str(key) for key in DATA_METRICS} and all(type(value) is int for value in metrics.values()),
                "U05 measured data metric inventory")
        if step == PROCESS + "-studio":
            baseline = row
        if baseline is not None:
            require(row.get("phase") == "Ready" and row.get("project_sha256") == baseline["project_sha256"]
                    and row.get("document_metrics") == baseline["document_metrics"]
                    and all(row.get("values", {}).get(str(key)) == 0 for key in (0, 43, 981))
                    and row.get("game_open") == 0, "U05 changed current document or started playback")
    require(set(BOUNDARIES).issubset(rows), "U05 missing required observations")
    expected_metrics = {
        "data-initial": {0: 1, 1: 0, 2: 0, 3: 0, 4: 0, 5: 0, 6: 0, 18: -1},
        "native-readonly": {1: 1, 2: 0, 3: 0, 6: 0, 13: 1, 35: 1, 37: 0},
        "legacy-chosen": {1: 2, 2: 0, 4: 0, 5: 0, 6: 0, 35: 0},
        "review-ready": {2: 2, 3: 0, 4: 1, 5: 1, 14: 3, 15: sum(len(before[n]) for n in eligible), 16: 3},
        "confirmation-first": {2: 3, 3: 0, 32: 8, 36: 0, 37: 1},
        "confirmation-cancelled": {2: 2, 3: 0, 37: 0},
        "stale-provider-refused": {2: 3, 3: 0, 37: 1},
        "changed-input-refused": {2: 6, 3: 0, 6: 0, 17: 0, 18: -1, 26: 1, 37: 0},
        "cleanup-completed": {2: 5, 3: 0, 6: 0, 17: 2, 18: 3, 19: sum(len(changed[n]) for n in eligible),
                              20: 3, 21: 0, 22: 0, 23: 0, 24: 0, 25: 0, 37: 0},
        "empty-review": {2: 2, 3: 0, 14: 0, 15: 0, 16: 3, 37: 0},
        "related-actions": {2: 0, 3: 0, 4: 1, 5: 1, 6: 0, 37: 0, 39: 1, 40: 0},
        "backup-ready": {2: 0, 3: 0, 6: 0, 37: 0, 39: 1, 40: 1},
        "backup-returned": {2: 0, 3: 0, 4: 1, 5: 1, 6: 0, 39: 1, 40: 0},
        "migration-ready": {2: 0, 3: 0, 6: 0, 37: 0, 39: 1, 40: 2},
        "migration-returned": {2: 0, 3: 0, 4: 1, 5: 1, 6: 0, 39: 1, 40: 0},
        "browser-choices": {2: 0, 3: 0, 6: 0, 39: 2, 40: 0},
        "browser-no-window": {2: 0, 3: 0, 6: 0, 39: 2, 40: 0},
        "related-again": {2: 0, 3: 0, 6: 0, 39: 1, 40: 0},
        "data-returned": {2: 0, 3: 0, 4: 1, 5: 1, 6: 0, 36: 1, 37: 0, 39: 0, 40: 0},
        "settings-returned": {0: 0}, "studio-returned": {0: 0}}
    for step, values in expected_metrics.items():
        require(all(rows[step]["data_metrics"][str(key)] == value for key, value in values.items()),
                "U05 observed metric differs: " + step)
    for step in ("manifest-ready", "confirmation-first", "confirmation-second", "fresh-confirmation-ready"):
        manifest_surface(snapshots[rows[step]["command"]], changed if step.startswith("fresh") else before,
                         eligible, confirm=step != "manifest-ready")
    for step, kind in (("related-actions", "related"), ("backup-ready", "backup"),
                       ("backup-returned", "related"), ("migration-ready", "migration"),
                       ("migration-returned", "related"), ("browser-choices", "browser"),
                       ("browser-no-window", "browser"), ("related-again", "related")):
        linked_surface(snapshots[rows[step]["command"]], kind)
    require(rows["migration-ready"].get("migration_metrics") == {"318": 0, "319": 0, "321": 0, "323": 0},
            "U05 migration started a job or retained a ready plan without user input")
    missing_browser = snapshots[rows["browser-no-window"]["command"]].get("data.report", {})
    require("Сначала откройте" in missing_browser.get("help", "")
            and "Online Sequencer" in missing_browser.get("help", ""), "U05 absent browser did not explain the required context")
    surface(snapshots[rows["data-returned"]["command"]])
    return rows


def verify(root, commit):
    root = Path(root)
    require_ordinary(root, directory=True)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == 1
            and report.get("cleanup_errors") == [] and "failure" not in report
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 240000
            and all(report.get(key) is False for key in FLAGS) and report.get("owned_keys") == []
            and report.get("preference_checks") == []
            and all(report.get(key) is True for key in ("fixture_clocked_output", "picker_environment_fixture", "synthetic_bank")),
            "U05 completion/physical scope")
    require(report.get("source_files") == source_binding(commit), "U05 source closure")
    files = retained_files(root, report.get("files", []))
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["library-before.pnlib"] == files["library-after.pnlib"]
            and files["native-before.dat"] == files["native-after.dat"] == b"U05 native working profile remains protected\n",
            "U05 changed music/current library/native profile")
    before, eligible = fixture_files()
    changed, _ = fixture_files(True)
    stages = dict(before=before, cancelled=before, refused=changed,
                  after={name: raw for name, raw in changed.items() if name not in eligible})
    require([row.get("stage") for row in report.get("cache_inventories", [])] == list(stages), "U05 retained tree stages")
    for row, (stage, expected) in zip(report["cache_inventories"], stages.items()):
        require(row.get("files") == expected_inventory(expected) and inventory(root / ("cache-" + stage)) == row["files"],
                "U05 retained file inventory differs: " + stage)
        for name, raw in expected.items():
            require(files.get("cache-" + stage + "/" + name) == raw, "U05 retained cache/protected bytes differ")
    require(inventory(root / "work/profile/Legacy") == expected_inventory(stages["after"]), "U05 actual final tree differs")
    mutations = report.get("fixture_mutations")
    require(isinstance(mutations, list) and len(mutations) == 1 and mutations[0].get("path") == eligible[0]
            and mutations[0].get("before") == digest(before[eligible[0]])
            and mutations[0].get("after") == digest(changed[eligible[0]]), "U05 input mutation scope")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("schema") == INPUT_SCHEMA and inputs.get("commit") == commit and inputs.get("tree") == source_tree(commit)
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("exe_sha256") == report.get("exe_sha256"), "U05 exact compiled inputs")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    checked_binary(root.parent / "bin", "pianino-profile.exe", inputs, "worker")
    require(inputs.get("worker_sha256") == report.get("companion_sha256"), "U05 companion byte identity")
    require(len(report.get("processes", [])) == len(report.get("launch_attempts", [])) == 1, "U05 one native process")
    owner, launch = report["processes"][0], report["launch_attempts"][0]
    require(owner.get("label") == PROCESS and type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)]
            and launch.get("args") == owner.get("args") and launch.get("pid") == owner["pid"]
            and PureWindowsPath(launch.get("legacy_root", "")).is_absolute(), "U05 ordinary launch/exit/root")
    args = owner.get("args", [])
    require(len(args) == 6 and all(isinstance(arg, str) for arg in args)
            and args[1:5] == ["--ci", "--extended-keys", "--layout", "virtual"]
            and PureWindowsPath(args[0]).is_absolute() and PureWindowsPath(args[0]).name == "pianino-neon.exe"
            and PureWindowsPath(args[5]).is_absolute() and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE
            and launch.get("label") == PROCESS, "U05 ordinary launch arguments/fixture differ")
    snapshots = transcript(root, report, owner)
    rows = observations(report, snapshots)
    require(mutations[0]["command"] == rows["stale-provider-refused"]["command"], "U05 mutation crossed consent boundary")
    require(tuple(row.get("file") for row in report["captures"]) == tuple(CAPTURES), "U05 capture inventory")
    for capture in report["captures"]:
        row = rows[CAPTURES[capture["file"]]]
        require(capture.get("step") == row["step"] and capture.get("command") == row["command"]
                and capture.get("pid") == owner["pid"] and capture.get("hwnd") == capture.get("capture_hwnd") == owner["hwnd"]
                and (capture.get("width"), capture.get("height"), capture.get("dpi")) == (880, 520, 96)
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "U05 capture ownership")
        _, _, pixels = png_pixels(checked(root, capture), (880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(len(colors) == capture.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "U05 blank capture")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True, processes=1, captures=len(CAPTURES),
        exact_manifest_files=3, removed_only_reviewed_cache=True, original_and_library_preserved=True,
        stale_confirmation_refused=True, changed_input_refused=True, native_profile_read_only=True,
        library_and_migration_return_preserved=True, unopened_browser_refused_without_navigation=True,
        allocation="not-measured", **dict.fromkeys(FLAGS, False))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    text = json.dumps(verify(args.root, args.commit), ensure_ascii=False, indent=2, sort_keys=True, allow_nan=False) + "\n"
    if args.output:
        args.output.write_text(text, encoding="utf-8", newline="\n")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
