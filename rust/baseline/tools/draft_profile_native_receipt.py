"""Independent readback of the bounded native archive-package profile route.

The companion/package reader lives in draft_profile_receipt. This reader
adds actual UI Automation replies, process ownership, saved frames and the
unchanged imported versions to the package's immutable byte identities.
"""
from hashlib import sha256
from collections import Counter
from pathlib import Path
import json
import re
import sys

from accessibility_receipt import parse_json, require, tree
from accessibility_versions_fixture import decode_version
from browser_receipt import png_pixels
from draft_profile_receipt import inspect_package, read_tree
from draft_profile_snapshots import compare as compare_parent_snapshot
from draft_transfer_receipt import decode, checked_geometry
from history_transfer_fixture import FIRST, SECOND, inputs as history_inputs
from history_transfer_receipt import archive as read_archive
from legacy_recovery_fixture import source_files, one_hash
from import_ui_barrier import owned_barriers, validate_retry, expected_state

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.draft-profile.native.v2"
SUBDIR = "draft-profile"
METRICS = (0, 43, 180, 181, 183, 184, 315, 690, 692, 695, 697, 850,
           880, 881, 882, 883, 884, 885, 886, 887, 888, 889, 890)
STEPS = ("empty", "basket_paths", "first_inspected", "first_added",
         "second_inspected", "second_added", "planned", "cancelled",
         "replanned", "created", "child_empty", "child_versions",
         "child_restored", "child_saved", "name_versions_ready", "name_edit_ready", "child_named", "restart_ready",
         "restart_child_empty", "restart_versions")
FLAGS = ("physical_input", "physical_sound", "physical_game", "real_user_profile",
         "full_user_corpus", "production_acceptance", "narrator_manual")
FRAMES = ("draft-profile-archive.png", "draft-profile-plan.png",
          "draft-profile-wide.png", "draft-profile-ready.png",
          "draft-profile-versions.png", "draft-profile-restored.png",
          "draft-profile-reopened.png")
NAMED_VERSION = "После переноса Ω"


def digest(raw):
    return sha256(raw).hexdigest()


def sources():
    code = sorted(p.relative_to(ROOT).as_posix()
                  for p in (ROOT / "rust/crates").rglob("*.rs"))
    tools = ["accessibility_client.cs", "accessibility_client.ps1", "accessibility_window.py",
             "accessibility_receipt.py", "accessibility_versions_fixture.py", "browser_window.py",
             "desktop_settings_window.py", "draft_transfer_window.py", "draft_profile_fixture.py",
             "draft_profile_receipt.py", "draft_profile_window.py", "draft_profile_native_receipt.py",
             "draft_profile_snapshots.py", "import_ui_barrier.py",
             "legacy_recovery_fixture.py", "history_transfer_fixture.py", "history_transfer_receipt.py",
             "draft_bridge_v2.py", "draft_transfer_receipt.py", "browser_receipt.py",
             "profile_plan.py", "legacy_timing_receipt.py", "desktop_settings_receipt.py"]
    return tuple(code + ["rust/baseline/tools/" + name for name in tools]
                 + [".github/scripts/rust_candidate_receipt.py"])


def checked(root, row):
    name = row.get("file")
    require(isinstance(name, str) and name and not Path(name).is_absolute()
            and ".." not in Path(name).parts and "\\" not in name and ":" not in name
            and Path(name).as_posix() == name,
            "draft profile retained path")
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 16 * 1024 * 1024,
            "draft profile retained file kind/bound")
    raw = path.read_bytes()
    require(len(raw) == row.get("bytes") and digest(raw) == row.get("sha256"),
            "draft profile retained file changed: " + name)
    return raw


def inventory(root):
    return {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(read_tree(root).items())}


def fixture(root, report):
    """Bind the package to the retained real input archives, not a flag."""
    value = report.get("fixture", {})
    require(value.get("directory") == "fixture", "draft profile retained fixture location")
    directory = root / "fixture"
    require(inventory(directory) == value.get("files") == report.get("fixture_after"),
            "draft profile source tree changed or missing")
    require(read_tree(directory / "App") == source_files()
            and read_tree(directory / "история-🎹") == history_inputs()["contents"],
            "draft profile synthetic source identity")
    plan_hash, revision = value.get("plan_sha256"), value.get("base_revision")
    require(isinstance(plan_hash, str) and re.fullmatch(r"[0-9a-f]{64}", plan_hash)
            and isinstance(revision, str) and re.fullmatch(r"[0-9a-f]{64}", revision)
            and value.get("base") == "Published/pianino-" + plan_hash,
            "draft profile published base identity")
    candidate = directory / value["base"] / "attempt-00"
    require(digest((candidate / "candidate.manifest").read_bytes()) == revision,
            "draft profile base revision bytes")
    rows = value.get("archives", [])
    require([row.get("label") for row in rows] == ["first", "second"], "draft profile input archive coverage")
    archives = []
    for row, identity in zip(rows, (FIRST, SECOND)):
        require(row.get("path") == "Archives/" + row["label"]
                and row.get("origin") == "history:primary:" + identity
                and row.get("members") == ["primary.pianino"], "draft profile selected archive identity")
        path = directory / row["path"]
        _, payloads = read_archive(path, row["sha256"], "primary", identity)
        decode(payloads["primary.pianino"], payloads["primary.json"], resume=True)
        archives.append(dict(row, path=path, payloads=payloads))
    require(archives[0]["sha256"] != archives[1]["sha256"]
            and archives[0]["payloads"]["primary.pianino"] == archives[1]["payloads"]["primary.pianino"],
            "draft profile equal projects/distinct archive identities")
    commands = report.get("fixture_commands", [])
    require([row.get("label") for row in commands] ==
            ["base-plan", "base-stage-once", "first-archive-plan", "first-archive-stage",
             "second-archive-plan", "second-archive-stage"], "draft profile fixture command coverage")
    for row in commands:
        require(row.get("exit") == row.get("expected") == 0, "draft profile fixture command failure")
        for stream in ("stdout", "stderr"):
            raw = row[stream].encode("utf-8")
            require(len(raw) == row.get(stream + "_bytes") and digest(raw) == row.get(stream + "_sha256"),
                    "draft profile fixture command bytes")
    require(one_hash(commands[0]["stdout"], "План SHA-256: ") == plan_hash
            and one_hash(commands[1]["stdout"], "Ревизия SHA-256: ") == revision,
            "draft profile fixture companion base receipts")
    for row, archive in zip((commands[2], commands[4]), archives):
        require(one_hash(row["stdout"], "Черновики SHA-256: ") == archive["sha256"],
                "draft profile companion archive receipt")
    return dict(plan_sha256=plan_hash, base_revision=revision, archives=archives)


def action_contract(restored):
    actions = [("open_import", "invoke", "home.import"), ("batch_mode", "toggle", "import.batch_mode"),
               ("pick_base", "invoke", "import.batch.base"),
               ("destination_focus", "focus", "import.batch.destination")]
    for label in ("first", "second"):
        actions.extend((label + "_" + suffix, op, "import.batch." + key) for suffix, op, key in
                       (("choose", "invoke", "choose_archive"), ("source", "invoke", "source"),
                        ("inspect", "invoke", "inspect"), ("select", "toggle", "primary.editor"),
                        ("add", "invoke", "add")))
    actions += [("plan", "invoke", "import.batch.proceed"),
                ("keep_create", "keep", "import.batch.proceed"),
                ("stale_create", "retained", "create-profile"),
                ("replan", "invoke", "import.batch.proceed"), ("create", "invoke", "import.batch.proceed"),
                ("open_child", "invoke", "import.batch.open"), ("child_versions", "invoke", "home.versions"),
                ("choose_version", "select", restored), ("restore_version", "invoke", "versions.action.restore"),
                ("save_restored", "invoke", "source.text.save"), ("name_versions", "invoke", "source.text.versions"),
                ("new_name", "invoke", "versions.action.name"), ("type_name", "set-value", "versions.name"),
                ("save_name", "invoke", "versions.action.save"), ("restart_import", "invoke", "home.import"),
                ("restart_batch_mode", "toggle", "import.batch_mode"),
                ("inspect_saved_profile", "invoke", "import.batch.saved"),
                ("open_restarted_child", "invoke", "import.batch.open"),
                ("restart_versions", "invoke", "home.versions")]
    return actions


def resized_geometry(nodes, shape):
    checked_geometry(nodes)
    root = nodes["pianino.studio"]["bounds"]
    require(tuple(root[2:]) == shape, "draft profile resized UIA client differs")
    if shape == (1024, 640):
        action = nodes["import.batch.proceed"]["bounds"]
        require(action[0] + action[2] - root[0] > 880
                and action[1] + action[3] - root[1] > 520,
                "draft profile controls retained the old client geometry")


def wide_render_extent(rgb, shape=(1024, 640)):
    """Reject the observed old 880x520 frame padded into a larger DIB."""
    width, height = shape
    require(shape == (1024, 640) and len(rgb) == width * height * 3,
            "draft profile wide RGB dimensions")
    coverage = {}
    for name, left, top, right, bottom in (("right", 880, 0, width, height),
                                          ("bottom", 0, 520, width, height)):
        nonblack = sum(any(rgb[(y * width + x) * 3:(y * width + x) * 3 + 3])
                       for y in range(top, bottom) for x in range(left, right))
        require(nonblack >= (right - left) * (bottom - top) // 4,
                "draft profile wide frame has an unpainted " + name + " band")
        coverage[name] = nonblack
    return coverage


def verify(path, exe, worker, commit):
    path = Path(path)
    if path.name != "check.json":
        path /= "check.json"
    root = path.parent
    report = parse_json(path.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "draft profile source/schema")
    require(report.get("passed") is True and report.get("cleanup_errors") == []
            and all(report.get(key) is False for key in FLAGS),
            "draft profile unsupported acceptance claim")
    require(report.get("exe_sha256") == digest(Path(exe).read_bytes())
            and report.get("worker_sha256") == digest(Path(worker).read_bytes()),
            "draft profile executable identity")
    expected_sources = sources()
    require([row.get("file") for row in report.get("source_files", [])] == list(expected_sources),
            "draft profile source coverage")
    for row in report["source_files"]:
        require(row.get("sha256") == digest((ROOT / row["file"]).read_bytes()),
                "draft profile source changed: " + row["file"])
    input_bytes = (root.parent.parent / "inputs.json").read_bytes()
    inputs = parse_json(input_bytes)
    require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and report.get("inputs_sha256") == digest(input_bytes)
            and all(inputs.get(key) == report.get(key) for key in
                    ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256"))
            and inputs.get("production_acceptance") is False and inputs.get("portable_built") is False,
            "draft profile pinned inputs")
    expected_inputs = fixture(root, report)
    base_name = "pianino-" + expected_inputs["plan_sha256"]
    barriers = {"parent": [
        ("pick_base", "import.batch.base", "folder", base_name),
        *((label + suffix, ident, kind, value)
          for label in ("first", "second")
          for suffix, ident, kind, value in (
              ("_choose", "import.batch.choose_archive", "opens-field", "import.batch.source"),
              ("_source", "import.batch.source", "folder", label))),
    ]}

    owners = report.get("processes", [])
    require([p.get("label") for p in owners] == ["parent", "child", "restart", "restart-child"]
            and all(type(p.get("pid")) is int and p["pid"] > 0
                    and type(p.get("hwnd")) is int and p["hwnd"] > 0 for p in owners),
            "draft profile owned processes")
    require(owners[1].get("parent_pid") == owners[0]["pid"]
            and owners[3].get("parent_pid") == owners[2]["pid"], "draft profile child ownership")
    require(report.get("clean_exits") == 4
            and report.get("process_exits") == [dict(label=owners[i]["label"], pid=owners[i]["pid"], code=0)
                                                for i in (1, 0, 3, 2)], "draft profile clean exits")
    rows = report.get("commands", [])
    raw = checked(root, report.get("transcript", {}))
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(1 <= len(rows) <= 256 and len(replies) == len(rows) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"),
            "draft profile UIA transcript")
    require(len({row.get("label") for row in rows}) == len(rows), "draft profile duplicate command")
    for n, row in enumerate(rows, 1):
        require(row.get("ordinal") == n and row.get("response_bytes") == len(lines[n])
                and row.get("response_sha256") == digest(lines[n]), "draft profile command reply identity")
        if row["label"] == "stale_create":
            require(replies[n].get("ok") is False
                    and replies[n].get("error") == "System.Windows.Automation.ElementNotAvailableException",
                    "draft profile retained stale action did not refuse")
        elif replies[n].get("ok") is not True:
            validate_retry(rows, n, replies, STEPS, barriers["parent"])
    require(report.get("client_exit") == 0, "draft profile client exit")
    actions = [(r["label"], r["request"]["op"], r["request"].get("id", r["request"].get("key")))
               for r in rows if r["request"]["op"] not in ("bind", "snapshot", "quit")]
    require(actions == action_contract(report.get("restored_version")), "draft profile explicit native action sequence")
    require(next(row for row in rows if row["label"] == "type_name")["request"].get("text") == NAMED_VERSION,
            "draft profile submitted version name")
    bindings = [row for row in rows if row["request"]["op"] == "bind"]
    require(len(bindings) == 6, "draft profile UIA binding count")
    for row, owner in zip(bindings, (owners[0], owners[1], owners[0], owners[2], owners[3], owners[2])):
        require(row["request"].get("pid") == owner["pid"] and row["request"].get("hwnd") == owner["hwnd"],
                "draft profile UIA binding owner")
    owned_barriers(report, rows, replies, barriers)
    drains = report.get("drain_observations", [])
    require([row.get("process") for row in drains] == ["parent", "restart"],
            "draft profile child outcome drain coverage")
    for row, parent_index, binding in zip(drains, (0, 2), (bindings[2], bindings[5])):
        owner, child = owners[parent_index], owners[parent_index + 1]
        index = row.get("command")
        require(row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("child_pid") == child["pid"]
                and row.get("values") == {"886": 0, "887": 0, "890": 0}
                and type(index) is int and binding["ordinal"] < index <= len(rows)
                and rows[index - 1]["request"]["op"] == "snapshot",
                "draft profile parent job not observed drained")
        nodes = tree(replies[index]["result"], owner["pid"])
        require(nodes.get("import.batch.open", {}).get("enabled", False),
                "draft profile drained parent cannot reopen its profile")
    require(report.get("keyboard") == [dict(label=label, key=key, pid=owners[0]["pid"], hwnd=owners[0]["hwnd"])
                                        for label, key in (("destination_keyboard_enter", 13), ("cancel_plan_escape", 27))],
            "draft profile explicit owned keyboard actions")
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "draft profile observation coverage")
    for row in observations:
        owner = next((p for p in owners if p["label"] == row.get("process")), None)
        require(owner is not None and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"],
                "draft profile observation owner")
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(rows)
                and rows[index - 1]["request"]["op"] == "snapshot", "draft profile observation reply")
        nodes = tree(replies[index]["result"], row["pid"])
        values = row.get("values", {})
        require(set(values) == {str(m) for m in METRICS}
                and all(type(value) is int for value in values.values())
                and values["0"] == values["43"] == 0, "draft profile automatic playback")
        if row["step"] in ("name_versions_ready", "name_edit_ready"):
            naming = row["step"] == "name_edit_ready"
            identity = "versions.name" if naming else "versions.action.name"
            pattern = 10002 if naming else 10000
            require(row["process"] == "child" and values["180"] == 1
                    and values["183"] == int(naming)
                    and nodes.get(identity, {}).get("enabled") is True
                    and pattern in nodes[identity].get("patterns", []),
                    "draft profile naming control was not actually published")
            labels = {item["label"]: item["ordinal"] for item in rows}
            first, following = ("new_name", "type_name") if naming else ("name_versions", "new_name")
            require(labels[first] < index < labels[following],
                    "draft profile naming publication/action order differs")
        if row["step"] == "basket_paths":
            require(expected_state(nodes, "import.batch.base", "folder", base_name)
                    and expected_state(nodes, "import.batch.destination", "folder", "output"),
                    "profile keyboard-selected paths not proven")
        if row["step"] in ("basket_paths", "first_inspected", "first_added", "second_inspected", "second_added",
                           "planned", "cancelled", "replanned", "created", "restart_ready"):
            checked_geometry(nodes)
        if row["step"] in ("planned", "replanned"):
            require(values["884"] == 1 and values["885"] == values["886"] == values["887"] == 0,
                    "draft profile proposal state")
        if row["step"] == "cancelled":
            require(values["884"] == values["885"] == 0 and values["882"] == 2,
                    "draft profile cancel lost selection or retained confirmation")
        if row["step"] in ("child_empty", "restart_child_empty"):
            require(values["315"] == 1 and "home.versions" in nodes, "profile startup selected a document")
        if row["step"] in ("child_versions", "restart_versions"):
            titles = [n["name"] for key, n in nodes.items() if key.startswith("versions.item.")]
            require(any("1" * 32 in title for title in titles)
                    and any("2" * 32 in title for title in titles), "distinct archive history identity lost")
            if row["step"] == "restart_versions":
                require(NAMED_VERSION in titles, "new named version lost on reopen")
        if row["step"] == "created":
            require(values["885"] == 1 and values["887"] == 0
                    and nodes["import.batch.open"]["enabled"], "created profile not explicitly openable")
        if row["step"] in ("child_restored", "child_saved"):
            require(values["690"] == 0 and "source.text" in nodes and "source.text.save" in nodes,
                    "draft profile Restore did not open the legacy editor")

    require([row.get("file") for row in report.get("captures", [])] == list(FRAMES),
            "draft profile frame coverage")
    frame_steps = ("first_inspected", "planned", "planned", "created", "child_versions", "child_restored", "restart_versions")
    by_step = {row["step"]: row for row in observations}
    resizes = report.get("resize_observations", [])
    require([row.get("step") for row in resizes] == ["planned_wide", "planned_return"],
            "draft profile observed resize coverage")
    for row, shape in zip(resizes, ((1024, 640), (880, 520))):
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(rows)
                and rows[index - 1]["request"]["op"] == "snapshot"
                and row.get("pid") == owners[0]["pid"] and row.get("hwnd") == owners[0]["hwnd"]
                and (row.get("width"), row.get("height")) == shape,
                "draft profile resize snapshot owner")
        resized_geometry(tree(replies[index]["result"], row["pid"]), shape)
    for index, (row, step) in enumerate(zip(report["captures"], frame_steps)):
        frame = (root / row["file"]).read_bytes()
        shape = (1024, 640) if index == 2 else (880, 520)
        owner = by_step[step]
        require(digest(frame) == row.get("sha256") and row.get("dpi") == 96
                and (row.get("width"), row.get("height")) == shape
                and row.get("step") == step and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("capture") == "PrintWindow owned client", "draft profile frame identity/owner/bounds")
        command = row.get("command")
        require(type(command) is int and 1 <= command <= len(rows)
                and rows[command - 1]["request"]["op"] == "snapshot", "draft profile frame snapshot binding")
        frame_nodes = tree(replies[command]["result"], row["pid"])
        require(tuple(frame_nodes["pianino.studio"]["bounds"][2:]) == shape,
                "draft profile frame and actual UIA client dimensions differ")
        width, height, rgb = png_pixels(frame, shape)
        colors = Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
        require(len(colors) == row.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100,
                "draft profile blank frame")
        if index == 2:
            require(command == resizes[0]["command"], "draft profile wide frame used another observation")
            resized_geometry(frame_nodes, shape)
            wide_render_extent(rgb, shape)

    checkpoints = report.get("packages", [])
    require([row.get("stage") for row in checkpoints] == ["initial", "edited", "reopened"],
            "draft profile package snapshots")
    packages = []
    for row in checkpoints:
        directory = root / "packages" / row["stage"]
        require(inventory(directory) == row.get("files"), "draft profile package inventory")
        packages.append(inspect_package(directory, expected_inputs, initial=row["stage"] == "initial"))
    immutable = [inventory(root / "packages" / stage / "Reference") for stage in ("initial", "edited", "reopened")]
    require(immutable[0] == immutable[1] == immutable[2], "draft profile immutable Reference was edited")
    markers = [(root / "packages" / stage / "draft-profile.manifest").read_bytes()
               for stage in ("initial", "edited", "reopened")]
    require(markers[0] == markers[1] == markers[2], "draft profile receipt changed")
    initial = root / "packages/initial/Working/PianinoStudio/NeonPreview/Versions"
    edited = root / "packages/edited/Working/PianinoStudio/NeonPreview/Versions"
    reopened = root / "packages/reopened/Working/PianinoStudio/NeonPreview/Versions"
    for file in initial.glob("*.pnversion"):
        require(file.read_bytes() == (edited / file.name).read_bytes() == (reopened / file.name).read_bytes(),
                "profile reimport replaced a historical version")
    named = [decode_version(p.read_bytes()) for p in edited.glob("*.pnversion")]
    require(sum(row["reason"] == 4 and row["title"] == NAMED_VERSION for row in named) == 1,
            "explicit new manual version absent")
    require(inventory(edited) == inventory(reopened), "profile reopen reimported or duplicated Versions")
    require([row.get("file") for row in report.get("files", [])] ==
            ["duplicate-open.stdout.txt", "duplicate-open.stderr.txt", "restored.pianino", "saved.pianino"],
            "draft profile retained control/file coverage")
    for row in report["files"]:
        checked(root, row)
    restore = root / "restored.pianino"
    require(report["restored_file"] == report["files"][2] and report["saved_file"] == report["files"][3],
            "draft profile restored/saved descriptor binding")
    chosen = packages[0]["selected_manual_files"][0]
    require(report["restored_version"] == "versions.item." + chosen, "draft profile restored another historical identity")
    recovered = decode_version((initial / chosen).read_bytes())["payload"]
    require(restore.read_bytes() == recovered, "native Restore changed chosen project")
    saved = checked(root, report["saved_file"])
    decode(saved, expected_inputs["archives"][0]["payloads"]["primary.json"], resume=True)
    require(next(row for row in named if row["reason"] == 4 and row["title"] == NAMED_VERSION)["payload"] == saved,
            "new manual version is not the saved working project")
    require(report.get("duplicate_open") == dict(exit=3, parent_pid=owners[0]["pid"], child_pid=owners[1]["pid"],
                                                 session_sha256=digest(markers[0]))
            and report.get("duplicate_stdout") == report["files"][0]
            and report.get("duplicate_stderr") == report["files"][1]
            and checked(root, report["duplicate_stdout"]) == b""
            and checked(root, report["duplicate_stderr"]).strip(), "draft profile live lease refusal evidence")
    require(report.get("sources_unavailable") is True and report.get("package_relocated") is True
            and report.get("duplicate_open_refused") is True and report.get("cancel_wrote_nothing") is True,
            "draft profile lifecycle incomplete")
    before = report.get("parent_before")
    snapshots = []
    for stage in ("before", "after"):
        row = report.get("parent_snapshot_" + stage)
        require(isinstance(row, dict) and row.get("file") == "parent-" + stage + ".snapshot.zip",
                "explicit retained parent snapshot is missing")
        snapshots.append(compare_parent_snapshot(root / "parents" / stage, checked(root, row),
                                                  report.get("parent_" + stage)))
    require(before == report.get("parent_after") == snapshots[0] == snapshots[1],
            "profile creation changed the running parent")
    return dict(schema="pianino.draft-profile.native.readback.v1", commit=commit,
                exe_sha256=report["exe_sha256"], worker_sha256=report["worker_sha256"], bank_sha256=report["bank_sha256"],
                observations=len(observations), commands=len(rows), clean_exits=4,
                frames=len(FRAMES), native_route=True, physical_acceptance=False,
                receipt_sha256=digest(path.read_bytes()))


if __name__ == "__main__":
    if len(sys.argv) != 5:
        raise SystemExit("usage: draft_profile_native_receipt.py check.json neon.exe profile.exe commit")
    print(json.dumps(verify(*sys.argv[1:]), ensure_ascii=False, sort_keys=True))
