"""Independent byte/UIA readback for the first music-only native import."""
import argparse
from collections import Counter
from copy import deepcopy
import io
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import tempfile
import zipfile

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from draft_profile_native_receipt import checked, inventory, sources as common_sources, FLAGS
from draft_profile_receipt import read_tree
from draft_transfer_receipt import checked_geometry
from legacy_recovery_fixture import library
from music_profile_fixture import ROOT, PROFILE, A, B, C, digest, source_files

SCHEMA = "pianino.music-profile.native.v1"
SUBDIR = "music-profile"
METRICS = (0, 43, 70, 190, 191, 195, 198, 315, 850, 852, 853, 854, 855, 892, 893, 894, 895)
STEPS = ("home", "selected", "preview_cancel", "cancelled", "preview_stale", "stale_refused",
         "preview_create", "legacy_created", "legacy_empty", "legacy_library", "legacy_favorite",
         "legacy_return", "package_selected", "package_preview", "package_created", "package_empty",
         "package_library", "package_return", "restart_ready", "restart_empty", "restart_library",
         "restart_return")
FRAMES = {"music-profile-preview.png": "preview_create", "music-profile-ready.png": "legacy_created",
          "music-profile-library.png": "legacy_favorite", "music-profile-package.png": "package_created",
          "music-profile-reopened.png": "restart_library"}


def sources():
    return (*common_sources(), *("rust/baseline/tools/" + name for name in
        ("music_profile_fixture.py", "music_profile_window.py", "music_profile_receipt.py")),
        ".github/workflows/pianino-current-bundle-focused.yml", "rust/fixtures/t08-tail.autoplay",
        "rust/fixtures/t05-streams.autoplay", "rust/fixtures/p06-dusk.mid", "rust/fixtures/neon-etude.mid")


def parent_files():
    raw = (ROOT / "rust/fixtures/neon-etude.mid").read_bytes()
    title, path = "Исходная библиотека".encode(), ("pn-import-parent/" + digest(raw) + ".mid").encode()
    index = b"PNMUSIC5PNMUSIC1" + struct.pack("<QIIQB", 2, 1, 0, 1, 0) + bytes.fromhex(digest(raw))
    index += struct.pack("<I", len(title)) + title + struct.pack("<I", len(path)) + path
    return {PROFILE + "/Music/" + path.decode(): raw,
            PROFILE + "/Music/music.pnlib": index + bytes.fromhex(digest(index)),
            "owner.txt": b"Synthetic parent remains active.\n"}


def preview(raw, published=False):
    require(isinstance(raw, bytes) and len(raw) <= 4096, "music preview bound")
    pattern = (rb"PIANINO-MUSIC-TRANSFER-1\nmanifest_sha256=([0-9a-f]{64})\nscope=music-only\n"
        rb"active=([1-9][0-9]*)\ntrash=(0|[1-9][0-9]*)\noptional_auto_missing=(0|[1-9][0-9]*)\n"
        rb"files=([1-9][0-9]*)\npublished=" + (b"true" if published else b"false")
        + rb"\nsettings_migrated=false\nautoplay=false\n")
    match = re.fullmatch(pattern, raw)
    require(match is not None, "music preview exact protocol/scope")
    pin, active, trash, missing, count = match.groups()
    values = tuple(map(int, (active, trash, missing, count)))
    require(1 <= values[0] <= 10000 and max(values[1:3]) <= 10000 and 3 <= values[3] <= 20000,
            "music preview count bound")
    return dict(manifest_sha256=pin.decode(), active=values[0], trash=values[1], missing=values[2], files=values[3])


def session(raw):
    require(isinstance(raw, bytes) and len(raw) <= 4096, "music session bound")
    head, mode, origin, body = raw.split(b"\n", 3)
    tail = b"END-PIANINO-MUSIC-PROFILE-1\n"
    require(head == b"PIANINO-MUSIC-PROFILE-1" and mode in (b"input=legacy-library", b"input=music-package")
            and re.fullmatch(rb"origin_sha256=[0-9a-f]{64}", origin) and body.endswith(tail),
            "music session envelope")
    return dict(input=mode[6:].decode(), origin=origin[14:].decode(), **preview(body[:-len(tail)], True))


def package(root, mode, favorite):
    files = read_tree(root)
    value = session(files["music-profile.manifest"])
    require(value["input"] == mode and (value["active"], value["trash"], value["missing"]) == (1, 2, 1)
            and files.get("session.lock") == b"", "music profile scope/count/lease")
    prefix = "Working/" + PROFILE + "/"
    original = files[prefix + "music-transfer.receipt"]
    require(digest(original) == value["origin"], "music profile immutable origin hash")
    fields = dict(line.split("=", 1) for line in original.decode().splitlines() if "=" in line)
    require(fields.get("scope") == "music-only" and fields.get("profile") == PROFILE
            and fields.get("tracks") == "1" and fields.get("trash") == "2"
            and fields.get("package.sha256") == value["manifest_sha256"], "music working origin scope")
    for field, name in (("mapping.sha256", "music-transfer.mapping"), ("initial.sha256", "music-transfer.initial.pnlib")):
        require(digest(files[prefix + name]) == fields.get(field), "music immutable mapping/index changed")
    retained = {name.removeprefix(prefix + "MusicTransferSource/"): raw for name, raw in files.items()
                if name.startswith(prefix + "MusicTransferSource/")}
    manifest = retained["music-transfer.manifest"]
    require(digest(manifest) == value["manifest_sha256"], "music retained manifest identity")
    pins = {}
    for line in manifest.decode().splitlines():
        if not line.startswith("file="):
            continue
        match = re.fullmatch(r"file=([^;]+);bytes=([1-9][0-9]*);sha256=([0-9a-f]{64})", line)
        require(match is not None, "music retained member grammar")
        name, length, hashed = match.groups()
        require(name not in pins and name in retained and len(retained[name]) == int(length)
                and digest(retained[name]) == hashed, "music retained member identity")
        pins[name] = hashed
    require(len(pins) == value["files"] and set(retained) == set(pins) | {"music-transfer.manifest"},
            "music retained complete manifest")
    originals = source_files()
    for source, raw in originals.items():
        if "/playlist/" in source:
            name = source.split("/playlist/", 1)[1]
            if name.endswith(".json"):
                require(retained["source/" + name] == raw, "music original index changed")
        else:
            require(retained["source/" + source.split("/workspace/", 1)[1]] == raw, "music metadata/original bytes changed")
    for name, identities in (("library.pianino.zip", (A,)), ("legacy-preservation.v1.zip", (B, C))):
        with zipfile.ZipFile(io.BytesIO(retained[name])) as archive:
            require(len(archive.namelist()) == len(set(archive.namelist())), "music duplicate ZIP member")
            for identity in identities:
                member = ("songs/" if name.startswith("library") else "trash/") + identity + ".autoplay"
                require(archive.read(member) == originals["App/UserData/playlist/" + identity + ".autoplay"],
                        "music exact active/trash payload changed")
    source = {name.removeprefix("Source/"): raw for name, raw in files.items() if name.startswith("Source/")}
    require(source == retained if mode == "legacy-library" else not source, "music retained source mode differs")
    rows = library(files[prefix + "Music/music.pnlib"])
    initial = library(files[prefix + "music-transfer.initial.pnlib"])
    require(len(rows) == 1 and rows[0]["favorite"] is favorite and not initial[0]["favorite"]
            and rows[0]["id"] == initial[0]["id"] == 1 and rows[0]["sha256"] == initial[0]["sha256"],
            "music mutable favorite/identity/initial index")
    require(files[prefix + "Music/" + rows[0]["path"]] == originals["App/UserData/playlist/" + A + ".autoplay"],
            "music live score bytes")
    for name in ("settings.json", "native.manifest", "shortcuts.v1", "Music/queue.pnq"):
        require(prefix + name not in files, "music-only import activated old state")
    return value, retained


def selection_state(nodes, next_id, paths):
    next_node = nodes[next_id]
    require(next_node["enabled"] and not next_node["offscreen"] and 10000 in next_node["patterns"],
            "music next ordinary action not published: " + next_id)
    for identity, expected in paths.items():
        help_text = nodes[identity]["help"]
        if expected is None:
            require(help_text == "Папка не выбрана", "music unexpected previous folder")
        else:
            require(isinstance(help_text, str) and PureWindowsPath(help_text) == PureWindowsPath(expected),
                    "music selected folder differs: " + identity)


def selection_boundaries(report, commands, replies, owners):
    fixtures = report["fixture_commands"]
    require(len(fixtures) == 2 and [len(x.get("argv", [])) for x in fixtures] == [4, 6],
            "music fixture argv missing")
    preview_args, export_args = (row["argv"] for row in fixtures)
    require(preview_args[1] == "--preview-legacy-music" and export_args[1] == "--export-legacy-music"
            and preview_args[2:4] == export_args[2:4], "music inconsistent fixture input folders")
    app, local = map(PureWindowsPath, preview_args[2:4])
    require(app.is_absolute() and local == app.parent/"Local" and app.name == "App"
            and app.parent.name == "sources"
            and PureWindowsPath(export_args[5]) == app.parent/"Package", "music fixture paths differ")
    destination = app.parent.parent/"destination"
    expected = (
        ("open_import", "import.stock", {}),
        ("stock", "import.music", {}),
        ("music", "import.source", {"import.source": None, "import.music.local": None, "import.destination": None}),
        ("source", "import.music.local", {"import.source": app}),
        ("local", "import.destination", {"import.source": app, "import.music.local": local}),
        ("destination", "import.proceed", {"import.source": app, "import.music.local": local, "import.destination": destination}),
        ("package_mode", "import.source", {"import.source": None, "import.destination": destination}),
        ("package_source", "import.proceed", {"import.source": app.parent/"Package", "import.destination": destination}),
        ("restart_import", "import.stock", {}),
        ("restart_stock", "import.music", {}),
        ("restart_music", "import.open", {"import.source": None, "import.music.local": None, "import.destination": None}),
    )
    boundaries = report.get("selection_barriers", [])
    require(len(boundaries) == len(expected), "music selection barriers missing")
    ordinals = {row["label"]: i for i,row in enumerate(commands, 1)}
    action_labels = [row[0] for row in action_contract()]
    for barrier, (label, next_id, paths) in zip(boundaries, expected):
        index, before, after = (barrier.get(k) for k in ("command", "before", "after"))
        owner = owners[3 if label.startswith("restart_") else 0]
        next_label = action_labels[action_labels.index(label)+1]
        require(barrier.get("action") == label and barrier.get("process") == owner["label"]
                and barrier.get("pid") == owner["pid"] and barrier.get("hwnd") == owner["hwnd"]
                and type(before) is int and before >= 0 and type(after) is int and after == before+1
                and type(index) is int and ordinals[label] < index < ordinals[next_label]
                and commands[index-1]["request"] == dict(op="snapshot")
                and commands[index-1]["label"].startswith(label + "_barrier_"),
                "music actual selection boundary")
        selection_state(tree(replies[index]["result"], owner["pid"]), next_id, paths)


def action_contract():
    actions = []
    def add(label, identity, op="invoke"):
        actions.append((label, op, identity))
    for label, identity in (("open_import", "home.import"), ("stock", "import.stock"), ("music", "import.music"),
        ("source", "import.source"), ("local", "import.music.local"), ("destination", "import.destination"),
        ("preview_cancel", "import.proceed")):
        add(label, identity)
    add("keep_create", "import.proceed", "keep")
    add("cancel_preview", "import.back")
    add("stale_create", "music-create", "retained")
    for label in ("preview_stale", "create_stale", "preview_create", "create_legacy"):
        add(label, "import.proceed")
    add("open_legacy", "import.open")
    add("legacy_library", "home.music")
    add("select_song", "library.song.1", "select")
    add("favorite", "library.action.favorite")
    add("package_mode", "import.music.package")
    add("package_source", "import.source")
    add("package_preview", "import.proceed")
    add("create_package", "import.proceed")
    add("open_package", "import.open")
    add("package_library", "home.music")
    for label, identity in (("restart_import", "home.import"), ("restart_stock", "import.stock"),
        ("restart_music", "import.music"), ("inspect_saved", "import.open"), ("open_restart", "import.open"),
        ("restart_library", "home.music")):
        add(label, identity)
    return actions


def verify(path, exe, worker, commit):
    path, exe, worker = map(Path, (path, exe, worker))
    root, report = path.parent, parse_json(path.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "music exact source commit")
    require(report.get("passed") is True and report.get("cleanup_errors") == []
            and all(report.get(key) is False for key in FLAGS), "music unsupported acceptance claim")
    require(report.get("exe_sha256") == digest(exe.read_bytes()) and report.get("worker_sha256") == digest(worker.read_bytes()),
            "music exact native executables")
    require(report.get("source_files") == [dict(file=name, sha256=digest((ROOT/name).read_bytes())) for name in sources()],
            "music source coverage/identity")
    raw_inputs = (root.parent.parent / "inputs.json").read_bytes()
    inputs = parse_json(raw_inputs)
    require(report.get("inputs_sha256") == digest(raw_inputs)
            and all(report.get(key) == inputs.get(key) for key in ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256"))
            and inputs.get("production_acceptance") is False, "music focused binary/asset pins")
    fixture = read_tree(root / "fixture")
    require({name: raw for name, raw in fixture.items() if not name.startswith("Package/")} == source_files(),
            "music synthetic source identity")
    require(report.get("fixture_before") == report.get("fixture_after") == inventory(root / "fixture"),
            "music GUI changed original source")
    for stage in ("before", "after"):
        require(read_tree(root / "parents" / stage) == parent_files(), "music GUI changed parent profile")
    require(report.get("sources_unavailable") is True and report.get("package_relocated") is True
            and report.get("destination_before_create") == {} and report.get("destination_after_cancel") == {}
            and report.get("destination_after_stale") == {}, "music write authority/source detachment")
    owners = report.get("processes", [])
    labels = ("parent", "legacy-child", "package-child", "restart", "restart-child")
    require([row.get("label") for row in owners] == list(labels) and all(type(row.get("pid")) is int and row["pid"] > 0
            and type(row.get("hwnd")) is int and row["hwnd"] > 0 for row in owners), "music owned process coverage")
    require(owners[1].get("parent_pid") == owners[2].get("parent_pid") == owners[0]["pid"]
            and owners[4].get("parent_pid") == owners[3]["pid"], "music production child ownership")
    require(report.get("clean_exits") == 5 and report.get("process_exits") ==
            [dict(label=owners[i]["label"], pid=owners[i]["pid"], code=0) for i in (1, 2, 0, 4, 3)], "music child exits")
    require(report.get("lease") == dict(child_pid=owners[1]["pid"], while_open_error=32, after_close_error=0),
            "music actual Windows exclusive session lease")
    commands = report.get("commands", [])
    raw = checked(root, report.get("transcript", {}))
    lines = raw.splitlines(keepends=True)
    replies = [parse_json(line) for line in lines]
    require(1 <= len(commands) <= 256 and len(replies) == len(commands) + 1
            and replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "music actual UIA transcript")
    for index, command in enumerate(commands, 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(lines[index])
                and command.get("response_sha256") == digest(lines[index]), "music command reply identity")
        if command.get("label") == "stale_create":
            require(replies[index].get("ok") is False and replies[index].get("error") ==
                    "System.Windows.Automation.ElementNotAvailableException", "music cancelled UIA action still valid")
        else:
            require(replies[index].get("ok") is True, "music UIA command failed")
    actions = [(row["label"], row["request"]["op"], row["request"].get("id", row["request"].get("key")))
               for row in commands if row["request"]["op"] not in ("bind", "snapshot", "quit")]
    require(actions == action_contract() and report.get("client_exit") == 0, "music explicit user action sequence")
    bindings = [row["request"] for row in commands if row["request"]["op"] == "bind"]
    require(bindings == [dict(op="bind", pid=owners[i]["pid"], hwnd=owners[i]["hwnd"]) for i in (0, 1, 0, 2, 0, 3, 4, 3)],
            "music actual UIA HWND bindings")
    selection_boundaries(report, commands, replies, owners)
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "music observation coverage")
    snapshots = {}
    for row in observations:
        owner = next((owner for owner in owners if owner["label"] == row.get("process")), {})
        ordinal = row.get("command")
        require(row.get("pid") == owner.get("pid") and row.get("hwnd") == owner.get("hwnd")
                and type(ordinal) is int and 1 <= ordinal <= len(commands)
                and commands[ordinal-1]["request"] == dict(op="snapshot"), "music observation binding")
        nodes = tree(replies[ordinal]["result"], row["pid"])
        values, step = row.get("values", {}), row["step"]
        require(set(values) == set(map(str, METRICS)) and all(type(value) is int for value in values.values())
                and values["0"] == values["43"] == values["70"] == 0, "music unexpected playback/document")
        if values["850"] == 1:
            checked_geometry(nodes)
            require(values["892"] == 1 and values["852"] == 0 and values["895"] == 0
                    and all(key not in nodes for key in ("import.recover.settings", "import.recover.library", "import.recover.history")),
                    "music mode leaked full migration or pending child")
            ready = step in ("preview_cancel", "preview_stale", "preview_create", "package_preview")
            done = step in ("legacy_created", "legacy_return", "package_created", "package_return", "restart_ready", "restart_return")
            require(values["893"] == values["853"] == int(ready) and values["894"] == values["854"] == int(done)
                    and values["855"] == int(step == "stale_refused"), "music exact preview/publication state")
            require(nodes["import.open"]["enabled"] and nodes["import.proceed"]["enabled"] == (step != "restart_ready" or done),
                    "music explicit copy/open actions")
            if ready:
                status = nodes["import.status"]["name"]
                require(all(part in status for part in ("Активных: 1", "в корзине: 2", "нет автокартинок: 1")),
                        "music preview counts not visible")
                require(nodes["import.proceed"]["name"] == "Создать копию", "music preview action label")
            if step.startswith("package_"):
                require("import.music.local" not in nodes, "music package incorrectly requires old settings root")
        if step.endswith("_library") or step == "legacy_favorite":
            require(values["190"] == values["191"] == 1 and values["198"] == 0
                    and values["195"] == int(step in ("legacy_favorite", "restart_library"))
                    and "library.song.1" in nodes, "music actual library/favorite persistence")
        if step == "home" or step.endswith("_empty"):
            require(values["315"] == 1 and "home.music" in nodes, "music child starts without autoplay")
        snapshots[step] = (row, nodes)
    require([row.get("file") for row in report.get("captures", [])] == list(FRAMES), "music frame coverage")
    for row in report["captures"]:
        step = FRAMES[row["file"]]
        observation, nodes = snapshots[step]
        raw = (root / row["file"]).read_bytes()
        require(row.get("sha256") == digest(raw) and row.get("step") == step
                and all(row.get(key) == observation[key] for key in ("pid", "hwnd", "command"))
                and row.get("capture") == "PrintWindow owned client" and row.get("dpi") == 96
                and (row.get("width"), row.get("height")) == (880, 520)
                and tuple(nodes["pianino.studio"]["bounds"][2:]) == (880, 520), "music frame owner/UIA bounds")
        _, _, pixels = png_pixels(raw, (880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(len(colors) == row.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "music blank frame")
    states = (("legacy_initial", "legacy-library", False), ("legacy_edited", "legacy-library", True),
              ("package_initial", "music-package", False), ("reopened", "legacy-library", True))
    require([row.get("stage") for row in report.get("packages", [])] == [row[0] for row in states], "music retained checkpoints")
    values = []
    for row, (stage, mode, favorite) in zip(report["packages"], states):
        directory = root / "packages" / stage
        require(inventory(directory) == row["files"], "music package inventory changed")
        values.append(package(directory, mode, favorite))
    require(all(value[1] == values[0][1] for value in values), "music origins diverged between inputs/reopen")
    require(values[0][0] == values[1][0] == values[3][0], "music session marker changed after mutable edit/move")
    require(inventory(root / "packages/legacy_edited") == inventory(root / "packages/reopened"), "music reopen imported twice or rewrote profile")
    for row in report.get("files", []):
        checked(root, row)
    fixture_commands = report.get("fixture_commands", [])
    require([row.get("mode") for row in fixture_commands] == ["--preview-legacy-music", "--export-legacy-music"],
            "music fixture producer coverage")
    for index, row in enumerate(fixture_commands):
        require(row.get("exit") == 0 and row.get("worker_sha256") == report["worker_sha256"]
                and checked(root, row["stderr"]) == b"", "music production fixture command refused")
        actual = preview(checked(root, row["stdout"]), bool(index))
        require(actual == {key: values[0][0][key] for key in actual}, "music production preview/input package pin")
    return dict(schema="pianino.music-profile.native.readback.v1", commit=commit, commands=len(commands),
                observations=len(observations), frames=len(FRAMES), active=1, trash=2, missing_optional_auto=1,
                native_route=True, settings_migrated=False, physical_acceptance=False,
                receipt_sha256=digest(path.read_bytes()))


def self_test():
    raw = ("PIANINO-MUSIC-TRANSFER-1\nmanifest_sha256=" + "a"*64 + "\nscope=music-only\nactive=1\ntrash=2\n"
           "optional_auto_missing=1\nfiles=8\npublished=false\nsettings_migrated=false\nautoplay=false\n").encode()
    require(preview(raw)["active"] == 1, "music reader positive control")
    for changed in (raw + b"extra\n", raw.replace(b"active=1", b"active=01"), raw.replace(b"autoplay=false", b"autoplay=true"),
                    raw.replace(b"published=false", b"published=true"), raw.replace(b"settings_migrated=false", b"settings_migrated=true")):
        try: preview(changed)
        except ValueError: continue
        raise ValueError("music reader accepted malformed preview")
    sealed = b"PIANINO-MUSIC-PROFILE-1\ninput=legacy-library\norigin_sha256=" + b"b"*64 + b"\n" + raw.replace(b"published=false", b"published=true") + b"END-PIANINO-MUSIC-PROFILE-1\n"
    require(session(sealed)["origin"] == "b"*64, "music session positive control")
    for changed in (sealed.replace(b"legacy-library", b"full-profile"), sealed[:-1], sealed.replace(b"published=true", b"published=false")):
        try: session(changed)
        except ValueError: continue
        raise ValueError("music reader accepted incomplete session")
    return dict(passed=True, refused=8)


def negative_controls(path, exe, worker, commit):
    path = Path(path)
    original = path.read_bytes()
    value = parse_json(original)
    mutations = (lambda v: v.update(production_acceptance=True), lambda v: v.update(lease={}),
        lambda v: v["observations"][0]["values"].update({"43": 1}),
        lambda v: v["observations"][2]["values"].update({"893": 0}),
        lambda v: v["captures"][0].update(pid=0), lambda v: v.update(destination_after_cancel={"unexpected": {}}),
        lambda v: v["selection_barriers"].pop(),
        lambda v: v["selection_barriers"][2].update(after=0),
        lambda v: v["fixture_commands"][1]["argv"].__setitem__(5, "C:/wrong/Package"))
    rejected = 0
    try:
        for mutate in mutations:
            changed = deepcopy(value); mutate(changed)
            path.write_text(json.dumps(changed, ensure_ascii=False), encoding="utf-8")
            try: verify(path, exe, worker, commit)
            except (ValueError, KeyError): rejected += 1
            else: raise ValueError("music native reader accepted a negative control")
    finally:
        path.write_bytes(original)
    return rejected


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("paths", nargs="*")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.self_test:
        print(json.dumps(self_test(), sort_keys=True))
    if args.paths:
        require(len(args.paths) == 4, "usage: check.json neon.exe profile.exe commit")
        result = verify(*args.paths)
        if args.negative_controls:
            result["negative_controls_refused"] = negative_controls(*args.paths)
        encoded = json.dumps(result, ensure_ascii=False, sort_keys=True) + "\n"
        if args.output:
            args.output.write_text(encoded, encoding="utf-8", newline="\n")
        print(encoded, end="")


if __name__ == "__main__":
    main()
