#!/usr/bin/env python3
"""Independent readback of the small current-collection copy UI.

The software wrapper is a deliberately controlled fixture. Only its companion
and the separately bound Studio are real binaries. No PE is executed here and
this proof never establishes a release, musical or private-playlist acceptance.
"""
import argparse
from collections import Counter
from contextlib import contextmanager
import copy
import json
from pathlib import Path, PureWindowsPath
import re
import shutil
import sys
import tempfile
from unittest.mock import patch

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, checked, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels

sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / ".github/scripts"))
from Release3187Package import current_delivery as delivery
from Release3187Package import rust_contract as contract
from Release3187Package import test_current_delivery as resource_fixture
from Release3187Package import test_rust_candidate as software_fixture
from rust_candidate_receipt import PROFILE, fixture_files as profile_files

SCHEMA = "pianino.current-bundle.native.v1"
SUBDIR = "current-bundle"
FLAGS = ("physical_input", "physical_sound", "physical_game", "full_corpus", "user_playlist",
         "inference", "musical_acceptance", "production_acceptance", "profile_activated",
         "portable_accepted", "full_release_accepted")
METRICS = (0, 43, 70, 315, 850, 851, 852, 853, 854, 855, 857)
STEPS = ("home", "historical_default", "current_selected", "preview_cancel", "cancelled",
         "historical_reset", "current_reselected", "preview_copy", "copied",
         "repeat_selected", "repeat_preview", "collision")
FRAMES = ("historical_default", "current_selected", "preview_copy", "copied", "collision")
ACTIONS = (("open_import", "home.import"), ("choose_stock", "import.stock"),
           ("choose_current", "import.stock.current"), ("select_source", "import.source"),
           ("select_destination", "import.destination"), ("preview_to_cancel", "import.proceed"),
           ("cancel_preview", "import.back"), ("choose_historical", "import.stock.historical"),
           ("choose_current_again", "import.stock.current"), ("reselect_source", "import.source"),
           ("preview_to_copy", "import.proceed"), ("create_copy", "import.proceed"),
           ("new_check", "import.proceed"), ("preview_existing", "import.proceed"),
           ("reject_existing", "import.proceed"))
CHECK = "Проверим исходные данные без изменения активного профиля."
PREVIEW = "Комплект проверен. Создать отдельную копию в выбранной папке?"
COPIED = "Скопировано партий: 1. Активная библиотека не изменена.\n" \
         "PianinoCurrent · Откройте current.pianino.zip через «Моя музыка → Импорт»."
COLLISION = "Выберите новое имя папки вне исходной поставки. Существующая папка не заменяется."


def sources():
    extra = ("rust/baseline/tools/current_bundle_window.py", "rust/baseline/tools/current_bundle_receipt.py",
             "rust/baseline/tools/test_current_bundle_barriers.py",
             ".github/workflows/pianino-current-bundle-focused.yml", "rust/fixtures/neon-etude.mid",
             ".github/workflows/pianino-c9.yml", ".github/scripts/c9_retained_inputs.py",
             "rust/fixtures/t08-tail.autoplay", "Release3187Package/current_delivery.py",
             "Release3187Package/test_current_delivery.py", "Release3187Package/rust_candidate.py",
             "Release3187Package/test_rust_candidate.py", "Release3187Package/rust_contract.py")
    return tuple(dict.fromkeys((*appearance_sources(), *extra)))


@contextmanager
def controlled_package_pins():
    """Test-only pins; the real GUI uses recovered production bank/fonts."""
    with patch.object(contract, "BANK_SHA256", digest(software_fixture.BANK)), \
         patch.object(contract, "LOADER_SHA256", digest(software_fixture.LOADER)), \
         patch.object(contract, "FONT_ASSETS", {name: dict(bytes=len(raw), sha256=digest(raw))
              for name, raw in software_fixture.SMALL_FONTS.items()}):
        yield


def inventory(folder):
    root = Path(folder)
    require(root.is_dir() and not root.is_symlink(), "current bundle retained directory")
    result = {}
    for path in sorted(root.rglob("*")):
        require(not path.is_symlink(), "current bundle linked proof member")
        if path.is_file():
            require(path.stat().st_size <= 64 * 1024 * 1024, "current bundle fixture file bound")
            raw = path.read_bytes()
            result[path.relative_to(root).as_posix()] = dict(bytes=len(raw), sha256=digest(raw))
    require(len(result) <= 32, "current bundle fixture inventory bound")
    return result


def expected_profile():
    return {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(profile_files().items())}


def expected_resources():
    manifest, archive, pin = resource_fixture.prepared_bytes()
    summary = delivery.inspect_resources(delivery._json({"current_bundle": pin}), manifest, archive)
    return manifest, archive, pin, summary


def receipt(raw, summary, published):
    wanted = "PNCURRENT1\n" + "".join(f"{key}={value}\n" for key, value in summary.items())
    wanted += f"published={'true' if published else 'false'}\nEND PNCURRENT1\n"
    require(raw == wanted.encode("ascii"), "current bundle exact semantic receipt")


def startup_contract(value):
    require(isinstance(value, dict) and set(value) == {"phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"}
            and value["phase"] == "client-bootstrap" and type(value["timeout_ms"]) is int
            and value["timeout_ms"] == 45000 and type(value["startup_ms"]) is int
            and 0 <= value["startup_ms"] <= value["timeout_ms"] and type(value["pid"]) is int
            and value["pid"] > 0 and value["exit_code"] is None and value["ready"] is True,
            "current bundle separately bounded actual UIA startup")


def geometry(nodes):
    rx, ry, rw, rh = nodes["pianino.studio"]["bounds"]
    require((rw, rh) == (880, 520), "current bundle compact client geometry")
    active = []
    for key, node in nodes.items():
        if key == "pianino.studio" or node["offscreen"]:
            continue
        x, y, w, h = node["bounds"]
        require(w > 0 and h > 0 and rx <= x and ry <= y and x+w <= rx+rw+1 and y+h <= ry+rh+1,
                "current bundle visible control outside client: " + key)
        if node["control_type"] in (50000, 50002):
            active.append((key, node["parent"], node["bounds"]))
    for index, (key, parent, (x, y, w, h)) in enumerate(active):
        for other, other_parent, (a, b, c, d) in active[:index]:
            if parent == other_parent:
                require(x+w <= a or a+c <= x or y+h <= b or b+d <= y,
                        "current bundle actionable controls overlap: " + key + "/" + other)


def verifier_source(argv):
    # The manifest is under resources/current-bundle, not one directory deep.
    # Derive the actual Full root from both exact verifier arguments.
    require(isinstance(argv, list) and len(argv) == 5
            and argv[1] == "--verify-current-bundle"
            and all(isinstance(v, str) for v in argv), "invalid verifier source arguments")
    manifest, archive = map(PureWindowsPath, argv[3:5])
    resource = PureWindowsPath(delivery.RESOURCE_DIRECTORY)
    require(manifest.is_absolute() and archive.is_absolute()
            and ".." not in manifest.parts and ".." not in archive.parts
            and len(manifest.parents) > len(resource.parts), "invalid Full resource path")
    source = manifest.parents[len(resource.parts)]
    require(source.name == "Full" and manifest == source / resource / delivery.MANIFEST
            and archive == source / resource / delivery.ARCHIVE, "verifier inputs outside exact Full resource directory")
    return source


def selection_contract(nodes, source, destination):
    require(nodes["import.stock.current"]["help"].startswith("Выбранный комплект.")
            and nodes["import.stock.historical"]["help"].startswith("Выбрать этот вид комплекта."),
            "current stock mode not published")
    for identity, expected in (("import.source", source), ("import.destination", destination)):
        node = nodes[identity]
        require(node["enabled"] and 10000 in node["patterns"], "folder selector lacks Invoke")
        help_text = node["help"]
        if expected is None:
            require(help_text == "Папка не выбрана", "unexpected retained folder")
        else:
            require(isinstance(help_text, str) and PureWindowsPath(help_text) == PureWindowsPath(expected),
                    "selected folder was not published: " + identity)


def state_contract(nodes, step, summary):
    geometry(nodes)
    if step == "home":
        require("home.import" in nodes and "import.proceed" not in nodes, "current bundle explicit Home entry")
        return
    historical = step in ("historical_default", "historical_reset")
    require(nodes["import.stock.current"]["name"] == "Актуальный комплект"
            and nodes["import.stock.historical"]["name"] == "Исторический · 128"
            and nodes["import.stock.historical" if historical else "import.stock.current"]["help"].startswith("Выбранный комплект.")
            and nodes["import.stock.current" if historical else "import.stock.historical"]["help"].startswith("Выбрать этот вид комплекта.")
            and "import.custom_profile" not in nodes and "import.open" not in nodes,
            "current and historical stock choices must stay distinct")
    title = ("Продолжить" if historical else "Новая проверка" if step == "copied" else
             "Создать копию" if step.startswith("preview_") or step == "repeat_preview" else "Проверить комплект")
    require(nodes["import.proceed"]["enabled"] and nodes["import.proceed"]["name"] == title,
            "current bundle visible action does not match its state")
    status = nodes["import.status"]["name"]
    if step.startswith("preview_") or step == "repeat_preview":
        detail = f"Партий: 1 · оригиналов MIDI: 0 · обложек: 0 · {summary['bytes']/(1024*1024):.2f} МиБ"
        require(status == PREVIEW + "\n" + detail and nodes["import.back"]["name"] == "Отмена   Esc",
                "current bundle complete preview without early publication")
    elif step == "copied":
        require(status == COPIED, "current bundle copied result and explicit later library import")
    elif step == "collision":
        require(COLLISION in status, "current bundle existing destination refusal")
    elif step == "historical_reset":
        require(status == "Исторический комплект 128 партий. Нужна его исходная папка App\\playlist."
                and nodes["import.source"]["help"] == "Папка не выбрана", "historical switch discarded current approval")
    else:
        require(status == CHECK, "current bundle plan reset")


def transition_barriers_contract(barriers, stages, labels, opening):
    require(isinstance(opening, dict) and set(opening) == {"before", "after", "command"}
            and type(opening["before"]) is int and opening["before"] == stages["home"]["values"]["857"] == 0
            and type(opening["after"]) is int and opening["after"] == opening["before"] + 1
            and type(opening["command"]) is int and opening["command"] == labels["open_import"]
            and stages["home"]["command"] < opening["command"] < labels["choose_stock"],
            "current bundle initial import revision boundary")
    expected = (("choose_stock", "home", "historical_default", "choose_current"),
                ("choose_historical", "cancelled", "historical_reset", "choose_current_again"))
    require(isinstance(barriers, list) and len(barriers) == len(expected),
            "current bundle tab-transition barriers missing")
    for row, (action, previous, step, following) in zip(barriers, expected):
        before, after, command = row.get("before"), row.get("after"), row.get("command")
        previous_revision = opening["after"] if previous == "home" else stages[previous]["values"]["857"]
        require(set(row) == {"action", "before", "after", "command"}
                and row.get("action") == action
                and type(before) is int and before >= 0 and type(after) is int and after == before + 1
                and before == previous_revision
                and after == stages[step]["values"]["857"]
                and type(command) is int and command == stages[step]["command"]
                and stages[previous]["command"] < labels[action] < command < labels[following],
                "current bundle actual tab-transition boundary: " + action)


def verify(path, exe, bank, commit):
    root = Path(path)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("passed") is True and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit) and all(report.get(key) is False for key in FLAGS)
            and report.get("controlled_package_fixture") is True and report.get("cleanup_errors") == [],
            "current bundle exact source/status/scope")
    require(origin(root, report, exe, bank, commit) is False, "current bundle focused input origin")
    require(report.get("source_files") == [dict(file=name, bytes=len((ROOT/name).read_bytes()),
            sha256=digest((ROOT/name).read_bytes())) for name in sources()], "current bundle complete source closure")
    manifest, archive, pin, summary = expected_resources()
    require(checked(root, report.get("installed_build", {})) == delivery._json({"current_bundle": pin}),
            "current bundle installed pin was not derived from this resource contract")
    full = root / "source"
    with controlled_package_pins():
        software = (full / delivery.SOFTWARE).read_bytes()
        candidate = contract.read_candidate(full / delivery.SOFTWARE, digest(software), expected_commit=software_fixture.B)
        require(candidate.manifest["kind"] == "full" and candidate.manifest["release_sequence"] == 2
                and candidate.portable.schema == contract.CURRENT_SCHEMA and len(candidate.portable.files) == 15
                and len(contract.archive_files(software, contract.OUTER_LIMITS)) == 3,
                "current bundle controlled candidate preserves strict software contracts")
        require(candidate.portable.files["pianino-profile.exe"] == Path(exe).with_name("pianino-profile.exe").read_bytes()
                and delivery.package_pin(candidate.portable.files["build.json"]) == pin,
                "current bundle wrapper used the actual exact companion")
        require((full / "delivery.json").read_bytes() == delivery.delivery_bytes("full", software, pin),
                "current bundle canonical Full wrapper")
    resources = full / delivery.RESOURCE_DIRECTORY
    require(delivery.prepared_resources(resources) == (manifest, archive), "current bundle synthetic source bytes")
    expected_source = inventory(full)
    require(set(expected_source) == {"delivery.json", delivery.SOFTWARE,
            f"{delivery.RESOURCE_DIRECTORY}/{delivery.MANIFEST}", f"{delivery.RESOURCE_DIRECTORY}/{delivery.ARCHIVE}"}
            and report.get("source_before") == report.get("source_after") == expected_source,
            "current bundle source preserved")
    require(report.get("wrapper") == dict(schema=delivery.DELIVERY_SCHEMA, kind="full", passed=True,
            software_sha256=digest(software), current_bundle=pin, semantic_summary=summary,
            files=sorted(expected_source), signed=False, installed=False, activated=False, full_release_accepted=False),
            "current bundle actual controlled Full writer receipt")
    expected_target = {f"PianinoCurrent/{name}": dict(bytes=len(raw), sha256=digest(raw))
                       for name, raw in ((delivery.MANIFEST, manifest), (delivery.ARCHIVE, archive))}
    require(inventory(root / "destination") == expected_target
            and report.get("destination_after") == expected_target, "current bundle exact two-file copy")
    require(inventory(root / "profile") == expected_profile()
            and report.get("profile_before") == report.get("profile_after") == expected_profile(),
            "current bundle active profile stayed byte-identical")
    cli = report.get("cli", [])
    require([row.get("mode") for row in cli] == ["--prepare-current-bundle", "--verify-current-bundle"],
            "current bundle actual producer and semantic verification")
    for row, published, argc in zip(cli, (True, False), (4, 5)):
        require(type(row.get("pid")) is int and row["pid"] > 0 and row.get("exit_code") == 0
                and type(row.get("duration_ms")) is int and 0 <= row["duration_ms"] < 30000
                and row.get("worker_sha256") == report["worker_sha256"] and len(row.get("argv", [])) == argc
                and row["argv"][1] == row["mode"] and checked(root, row.get("stderr", {})) == b"",
                "current bundle bounded actual companion process")
        receipt(checked(root, row.get("stdout", {})), summary, published)
    owner = report.get("process", {})
    require(owner.get("ci") is True and type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and owner.get("image_sha256") == report["exe_sha256"]
            and report.get("clean_exits") == 1 and report.get("process_exit") == dict(pid=owner["pid"], code=0),
            "current bundle owned Studio clean lifetime")
    startup_contract(report.get("client_startup"))
    lines = checked(root, report.get("transcript", {})).splitlines(keepends=True)
    replies = [parse_json(raw) for raw in lines]
    commands = report.get("commands", [])
    require(30 <= len(commands) <= 256 and len(replies) == len(commands)+1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            and report.get("client") == replies[0] and report.get("client_exit") == 0,
            "current bundle actual UIA transcript")
    require(commands[0]["request"] == dict(op="bind", pid=owner["pid"], hwnd=owner["hwnd"])
            and commands[-1]["request"] == dict(op="quit"), "current bundle sole process binding")
    snapshots, labels, actions = {}, {}, []
    for index, row in enumerate(commands, 1):
        request = row.get("request", {}); label = row.get("label"); op = request.get("op")
        require(row.get("ordinal") == index and isinstance(label, str) and label not in labels
                and row.get("response_bytes") == len(lines[index]) and row.get("response_sha256") == digest(lines[index]),
                "current bundle exact UIA response binding")
        labels[label] = index
        require(op in ("bind", "snapshot", "invoke", "keep", "retained", "quit")
                and (op != "bind" or index == 1) and (op != "quit" or index == len(commands)), "current bundle bounded UIA operations")
        stale = label == "cancelled_action_is_stale"
        require(replies[index].get("ok") is (not stale) and (not stale or
                replies[index].get("error") == "System.Windows.Automation.ElementNotAvailableException"),
                "current bundle actual stale approval refusal")
        if op == "invoke": actions.append((label, request.get("id")))
        if op == "snapshot": snapshots[index] = tree(replies[index]["result"], owner["pid"])
        if op == "keep": require(label == "retain_copy_action" and request == dict(op="keep", id="import.proceed", key="copy-action"), "current bundle retained action")
        if op == "retained": require(stale and request == dict(op="retained", key="copy-action"), "current bundle stale action identity")
    require(actions == list(ACTIONS) and labels.get("retain_copy_action", 0) < labels.get("cancel_preview", 0)
            < labels.get("cancelled_action_is_stale", 0) < labels.get("choose_historical", 0),
            "current bundle ordered explicit product actions")
    # Bind the post-Invoke state to an actual snapshot before the next command,
    # and validate the folder choices against the real CLI input paths.
    source_folder = verifier_source(cli[1]["argv"])
    destination_folder = source_folder.parent / "Destination"
    expected_barriers = (
        ("choose_current", None, None),
        ("select_source", source_folder, None),
        ("select_destination", source_folder, destination_folder),
        ("choose_current_again", None, destination_folder),
        ("reselect_source", source_folder, destination_folder),
    )
    barriers = report.get("selection_barriers", [])
    require(len(barriers) == len(expected_barriers), "current bundle selection barriers missing")
    for barrier, (label, source, destination) in zip(barriers, expected_barriers):
        index = barrier.get("command")
        before, after = barrier.get("before"), barrier.get("after")
        next_action = ACTIONS[[action[0] for action in ACTIONS].index(label) + 1][0]
        require(barrier.get("action") == label and type(before) is int and type(after) is int
                and before > 0 and after == before + 1 and type(index) is int
                and labels[label] < index < labels[next_action] and index in snapshots
                and commands[index-1]["label"].startswith(label + "_barrier_"),
                "current bundle actual selection boundary")
        selection_contract(snapshots[index], source, destination)
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "current bundle complete UI state sequence")
    previous = 0
    for row in observations:
        step, command = row["step"], row.get("command")
        require(type(command) is int and command > previous and command in snapshots
                and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and commands[command-1]["label"].startswith(step + "_snapshot_"), "current bundle observation provenance")
        previous = command
        state_contract(snapshots[command], step, summary)
        values = row.get("values", {})
        ready = step.startswith("preview_") or step == "repeat_preview"
        require(set(values) == set(map(str, METRICS)) and all(type(v) is int for v in values.values())
                and values["0"] == values["43"] == values["70"] == values["851"] == values["852"] == 0
                and values["315"] == 1 and values["850"] == int(step != "home")
                and values["853"] == int(ready) and values["854"] == int(step == "copied")
                and values["855"] == int(step == "collision"), "current bundle no playback/activation or premature copy")
        require(row.get("profile") == expected_profile() and row.get("source") == expected_source
                and row.get("destination") == (expected_target if STEPS.index(step) >= STEPS.index("copied") else {}),
                "current bundle per-state source/profile/copy boundary")
    stages = {row["step"]: row for row in observations}
    transition_barriers_contract(report.get("transition_barriers"), stages, labels, report.get("opening_barrier"))
    # An action receipt alone cannot substitute for its observed before/after state.
    transitions = (("preview_to_cancel", "current_selected", "preview_cancel"),
                   ("cancel_preview", "preview_cancel", "cancelled"),
                   ("preview_to_copy", "current_reselected", "preview_copy"),
                   ("create_copy", "preview_copy", "copied"),
                   ("new_check", "copied", "repeat_selected"),
                   ("preview_existing", "repeat_selected", "repeat_preview"),
                   ("reject_existing", "repeat_preview", "collision"))
    for label, before, after in transitions:
        require(stages[before]["command"] < labels[label] < stages[after]["command"],
                "current bundle real action/state boundary: " + label)
    frames = report.get("captures", [])
    require([frame.get("step") for frame in frames] == list(FRAMES), "current bundle actual retained frames")
    for frame in frames:
        require(frame.get("file") == frame["step"] + ".png" and frame.get("command") == stages[frame["step"]]["command"]
                and frame.get("pid") == owner["pid"] and frame.get("hwnd") == owner["hwnd"]
                and (frame.get("width"), frame.get("height"), frame.get("dpi")) == (880, 520, 96)
                and frame.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "current bundle actual frame ownership")
        _, _, rgb = png_pixels(checked(root, frame), (880, 520))
        require(len(Counter(zip(rgb[0::3], rgb[1::3], rgb[2::3]))) >= 8, "current bundle blank frame")
    return dict(schema="pianino.current-bundle.readback.v1", passed=True, commit=commit, native=True,
                tracks=1, frames=len(frames), commands=len(commands), source_files=len(sources()),
                source_preserved=True, active_profile_preserved=True, copy_after_preview_only=True,
                collision_preserved=True, controlled_package_fixture=True, portable_accepted=False,
                full_release_accepted=False, musical_acceptance=False)


def negative_controls(path, exe, bank, commit):
    original = parse_json((Path(path) / "check.json").read_bytes())
    changes = [lambda value: value.update(passed=False), lambda value: value.update(commit="0"*40),
        lambda value: value.update(full_release_accepted=True), lambda value: value["source_files"].pop(),
        lambda value: value["cli"][0].update(exit_code=3), lambda value: value["cli"][1].update(pid=0),
        lambda value: value.update(source_after={}), lambda value: value.update(profile_after={}),
        lambda value: value.update(destination_after={}), lambda value: value.update(clean_exits=0),
        lambda value: value["process"].update(pid=0), lambda value: value.update(commands=value["commands"][:-1]),
        lambda value: value.update(observations=value["observations"][:-1]), lambda value: value.update(captures=[]),
        lambda value: value["client_startup"].update(timeout_ms=12000),
        lambda value: value["client_startup"].update(startup_ms=45001),
        lambda value: value["client_startup"].update(ready=False),
        lambda value: value["observations"][3].update(destination=value["destination_after"]),
        lambda value: value["observations"][4]["values"].update({"853": 1}),
        lambda value: value["observations"][7].update(command=value["observations"][8]["command"]),
        lambda value: value["observations"][8]["values"].update({"0": 1}),
        lambda value: value["observations"][11].update(destination={}),
        lambda value: value["selection_barriers"].pop(),
        lambda value: value["selection_barriers"][0].update(after=0),
        lambda value: value["selection_barriers"][1].update(command=value["selection_barriers"][0]["command"]),
        lambda value: value["transition_barriers"].pop(),
        lambda value: value.update(opening_barrier=None),
        lambda value: value["opening_barrier"].update(after=0),
        lambda value: value["transition_barriers"][0].update(after=0),
        lambda value: value["transition_barriers"][1].update(command=value["transition_barriers"][0]["command"])]
    with tempfile.TemporaryDirectory(prefix="pianino-current-reader-") as directory:
        clone = Path(directory) / "proof"
        shutil.copytree(path, clone)
        for change in changes:
            value = copy.deepcopy(original); change(value)
            (clone / "check.json").write_text(json.dumps(value), encoding="utf-8")
            try: verify(clone, exe, bank, commit)
            except (ValueError, KeyError, AssertionError, contract.CandidateError): continue
            raise AssertionError("current bundle reader accepted a contradictory receipt")
    return len(changes)


def self_test():
    _, _, _, summary = expected_resources()
    good = resource_fixture.semantic_report(summary)
    receipt(good, summary, False)
    bad = (good.replace(b"tracks=1", b"tracks=2"), good.replace(b"published=false", b"published=true"),
           good[:-1], good + b"extra\n", good.replace(b"originals=0", b"originals=1"))
    count = 0
    for raw in bad:
        try: receipt(raw, summary, False)
        except ValueError: count += 1
        else: raise AssertionError("current bundle semantic reader accepted mutation")
    startup = dict(phase="client-bootstrap", timeout_ms=45000, startup_ms=42, pid=1, exit_code=None, ready=True)
    startup_contract(startup)
    for update in ({"timeout_ms": 12000}, {"startup_ms": 45001}, {"ready": False}, {"pid": 0}, {"extra": True}):
        try: startup_contract({**startup, **update})
        except ValueError: count += 1
        else: raise AssertionError("current bundle reader accepted bad startup")
    source = PureWindowsPath("C:/fixture/Full")
    resource = source / PureWindowsPath(delivery.RESOURCE_DIRECTORY)
    argv = ["pianino-profile.exe", "--verify-current-bundle", "C:/fixture/bin/build.json",
            str(resource / delivery.MANIFEST), str(resource / delivery.ARCHIVE)]
    require(verifier_source(argv) == source, "nested Full root derivation failed")
    for bad in ([*argv[:3], str(source / delivery.MANIFEST), argv[4]],
                [*argv[:4], str(resource.parent / delivery.ARCHIVE)],
                [*argv[:3], str(PureWindowsPath("Full") / delivery.MANIFEST), argv[4]]):
        try: verifier_source(bad)
        except ValueError: count += 1
        else: raise AssertionError("current bundle reader accepted wrong nested resource path")
    return dict(schema="pianino.current-bundle.reader-unit.v1", passed=True, negative_controls=count,
                native=False, production_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--output", type=Path)
    for name in ("proof", "exe", "bank", "commit"): parser.add_argument(name, nargs="?")
    args = parser.parse_args()
    if args.self_test:
        result = self_test()
    else:
        require(all((args.proof, args.exe, args.bank, args.commit)), "current bundle reader arguments")
        result = verify(args.proof, args.exe, args.bank, args.commit)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(args.proof, args.exe, args.bank, args.commit)
    encoded = json.dumps(result, ensure_ascii=False) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8", newline="\n")
    print(encoded, end="")
