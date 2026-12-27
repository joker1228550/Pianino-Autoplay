"""Independent D02 readback: three real exports and an explicit game refusal.

This reader never executes the Windows binary, renders music, or acquires a
corpus. Its only musical input is the existing original nine-note exercise.
"""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import subprocess

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import checked
from assist_owner_receipt import geometry
from attempt_review_receipt import fixture_bytes
from browser_receipt import png_pixels
from metadata_details_receipt import decode_index
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, SCHEMA as INPUT_SCHEMA, variant_bytes
from r2_personal_assist_receipt import (FLAGS, ROOT, checked_binary, digest,
    source_binding as base_sources, source_tree)
from score_fragment_receipt import button, library_song, owned_surface, stale_refusal
from search_rehearsal_receipt import refused_open

SCHEMA = "pianino.d02-document-export.native.v1"
PROCESSES = ("project", "original-midi", "wav", "game-refusal")
OUTPUTS = dict(zip(PROCESSES, ("export-project.pianino", "export-original.mid", "export-audio.wav", "export-game.mid")))
CAPTURES = {f"{name}-preview-880x520.png": name + "-preview" for name in PROCESSES[:3]}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
         "source-after.mid", "variant-after.mid", "corrupt-after.mid", "library-before.pnlib", "library-after.pnlib",
         *tuple(OUTPUTS.values())[:3])
GAME_REFUSAL = "Сначала подготовьте и примите исполнимую партию в «Адаптации»."
EXISTS_REFUSAL = "Этот файл уже существует."
STAMP = re.compile(r"(.+):visit:([1-9][0-9]*):revision:([1-9][0-9]*)\Z")
FORMATS = ("project", "original-midi", "edited-midi", "game-midi", "text", "wav")
VERSIONS = ("original", "working", "adapted")


def source_binding(commit):
    rows = base_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in (
        "document_export_window.py", "document_export_receipt.py", "test_document_export_receipt.py",
        "metadata_details_receipt.py", "score_fragment_receipt.py", "search_rehearsal_receipt.py",
        "appearance_receipt.py", "browser_receipt.py", "attempt_review_window.py")]
    names += ["rust/crates/neon/src/" + name for name in (
        "export_plan.rs", "export_plan/tests.rs", "win/workspace/export.rs", "win/workspace/export/tests.rs",
        "win/accessibility/export_tests.rs",
        "canvas/workspace/export.rs", "notes/writing.rs", "notes/writing/recovery.rs")]
    names += ["rust/crates/midi/src/project_file.rs", "rust/crates/midi/src/project_file/layers.rs",
              "rust/crates/preview/src/wav.rs", "rust/crates/preview/src/compare.rs"]
    for name in names:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted D02 proof source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def current(nodes, prefix, enabled=True):
    names = [name for name in nodes if (match := STAMP.fullmatch(name)) and match[1] == prefix]
    require(len(names) == 1, "D02 current visit/revision is missing or ambiguous: " + prefix)
    button(nodes, names[0], enabled)
    return names[0]


def export_surface(nodes):
    stamped = [STAMP.fullmatch(name) for name in nodes if name.startswith("export.") and ":visit:" in name]
    require(stamped and all(stamped), "D02 malformed stamped action")
    require(len({(match[2], match[3]) for match in stamped}) == 1, "D02 mixed visit/revision tree")
    prefixes = {match[1] for match in stamped}
    required = {"export.format." + name for name in FORMATS} | {"export.version." + name for name in VERSIONS}
    required |= {"export." + name for name in ("destination", "preview", "acknowledge", "save", "cancel")}
    require(required <= prefixes and all(prefix in required or re.fullmatch(r"export.details.page.[0-9]+", prefix)
            for prefix in prefixes), "D02 action inventory differs")
    require(not any(name in nodes for name in ("studio.play", "studio.seek", "workspace.more", "home.music")),
            "D02 exposes a covered workspace action")
    return int(stamped[0][2]), int(stamped[0][3])


def prepared(nodes, name, acknowledged=False, version=None):
    export_surface(nodes)
    limited = name != "project"
    current(nodes, "export.save", not limited or acknowledged)
    current(nodes, "export.acknowledge", limited)
    current(nodes, "export.preview")
    current(nodes, "export.cancel")
    version = version or ("original" if name == "original-midi" else "working")
    label = {"project": "Проект .pianino", "original-midi": "Копия исходного MIDI", "wav": "WAV"}[name]
    version_label = {"original": "исходная", "working": "рабочая"}[version]
    text = [row.get("name", "") for key, row in nodes.items() if re.fullmatch(r"export.composition.[0-9]+.[0-9]+", key)]
    require(text and text[0] == f"{label} · {version_label} версия", "D02 preview format/version composition differs")
    require(nodes.get("export.composition.page", {}).get("name", "").startswith("Состав и ограничения · страница 1 из "),
            "D02 actual composition page missing")
    if acknowledged:
        require(nodes[current(nodes, "export.acknowledge")].get("name", "").startswith("✓ "),
                "D02 loss acknowledgement did not become visible")


def saved(nodes):
    export_surface(nodes)
    require(nodes.get("screen.status", {}).get("name", "").startswith("Сохранено:"), "D02 visible save completion missing")
    current(nodes, "export.save", False)
    current(nodes, "export.acknowledge", False)
    current(nodes, "export.cancel")


def refused(nodes, reason):
    export_surface(nodes)
    status = nodes.get("screen.status", {}).get("name", "")
    # At 880px a long sentence may be wrapped; its first actual line remains
    # the status. The game refusal fits the available width with normal text.
    expected = EXISTS_REFUSAL if reason == "exists" else "Сначала подготовьте и примите исполнимую партию"
    require(status.startswith(expected), "D02 wrong visible refusal: " + reason)
    current(nodes, "export.save", False)
    current(nodes, "export.acknowledge", False)
    current(nodes, "export.preview")


def action_plan():
    actions = []
    for name in PROCESSES:
        actions.extend((name + "-" + label, op, identity) for label, op, identity in (
            ("bind", "bind", None), ("open-library", "invoke", "home.music"),
            ("open-song", "invoke", "library.song.43"), ("more", "invoke", "workspace.more"),
            ("open-export", "invoke", "studio.export"),
            ("format", "invoke", "export.format." + ("game-midi" if name == "game-refusal" else name)),
            ("destination", "invoke", "export.destination"), ("preview", "invoke", "export.preview")))
        if name in ("original-midi", "wav"):
            actions.append((name + "-ack", "invoke", "export.acknowledge"))
        if name == "wav":
            actions.extend(("wav-" + label, op, identity) for label, op, identity in (
                ("keep-save", "keep", "export.save"), ("version-original", "invoke", "export.version.original"),
                ("stale-save", "retained-invoke", None), ("preview-original", "invoke", "export.preview"),
                ("ack-original", "invoke", "export.acknowledge")))
        if name != "game-refusal":
            actions.append((name + "-save", "invoke", "export.save"))
        else:
            actions.append((name + "-disabled-save", "invoke", "export.save"))
        actions.append((name + "-cancel", "invoke", "export.cancel"))
        if name == "project":
            actions.extend(("project-" + label, "invoke", identity) for label, identity in (
                ("more-existing", "workspace.more"), ("open-existing", "studio.export"),
                ("destination-existing", "export.destination"), ("preview-existing", "export.preview"),
                ("disabled-save", "export.save"), ("cancel-existing", "export.cancel")))
    return tuple(actions + [("client_quit", "quit", None)])


ACTIONS = action_plan()
BOUNDARIES = {}
for _name in PROCESSES:
    BOUNDARIES.update({_name + "-" + step: _name + "-" + action for step, action in (
        ("home", "bind"), ("library", "open-library"), ("studio", "open-song"), ("preview", "preview"))})
    BOUNDARIES[_name + "-returned"] = _name + ("-cancel-existing" if _name == "project" else "-cancel")
    if _name != "game-refusal": BOUNDARIES[_name + "-saved"] = _name + "-save"
    if _name in ("original-midi", "wav"): BOUNDARIES[_name + "-ready"] = _name + "-ack"
BOUNDARIES.update({"project-existing-refused": "project-preview-existing",
    "project-existing-save-refused": "project-disabled-save", "wav-version-changed": "wav-version-original",
    "wav-stale-refused": "wav-stale-save", "wav-original-preview": "wav-preview-original",
    "wav-original-ready": "wav-ack-original", "game-refusal-save-refused": "game-refusal-disabled-save"})


def command_contract(commands):
    require(isinstance(commands, list) and 100 <= len(commands) <= 1000, "D02 command budget")
    actions = [row for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(len(actions) == len(ACTIONS), "D02 action count")
    for row, (label, op, prefix) in zip(actions, ACTIONS):
        request = row.get("request", {})
        require(row.get("label") == label and request.get("op") == op, "D02 action order differs")
        if op == "invoke":
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0, "D02 Invoke payload")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0
                    for key in ("pid", "hwnd")), "D02 process binding payload")
        elif op in ("keep", "retained-invoke"):
            require(request.get("key") == "wav-old-save" and set(request) == (
                {"op", "key", "id"} if op == "keep" else {"op", "key"}), "D02 retained Save payload")
        else:
            require(request == dict(op="quit"), "D02 unexpected client operation")
        if prefix is not None:
            match = STAMP.fullmatch(request.get("id", ""))
            require((match is not None and match[1] == prefix) if prefix.startswith("export.") else request.get("id") == prefix,
                    "D02 action identity differs")
    before = {label + "-before" for label, op, _ in ACTIONS if op in ("invoke", "keep", "retained-invoke")}
    for row in commands:
        if row["request"]["op"] == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", row["label"])
            require(row["request"] == dict(op="snapshot") and match is not None
                    and match[1] in (before | BOUNDARIES.keys()) and int(match[2]) < 20, "D02 snapshot scope/bound")


def transcript(root, report, owners):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(replies) == len(commands) + 1 and report.get("client") == replies[0] == ready
            and report.get("client_exit") == 0, "D02 actual UIA transcript framing")
    bound, snapshots, labels, retained = None, {}, set(), None
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels
                and row.get("response_bytes") == len(line) and row.get("response_sha256") == digest(line),
                "D02 exact UIA response bytes/sequence")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        op = request["op"]
        if op == "bind":
            name = row["label"].removesuffix("-bind")
            bound = owners[name]
            require(reply.get("ok") is True and request["pid"] == result.get("process_id") == bound["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == bound["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "D02 actual process/HWND binding")
        elif op == "snapshot":
            require(bound is not None, "D02 unbound snapshot")
            if reply.get("ok") is False:
                stale_refusal(reply)
                continue
            require(reply.get("ok") is True, "D02 snapshot failed")
            nodes = tree(result, bound["pid"])
            owned_surface(nodes, bound)
            geometry(nodes, (880, 520))
            if any(name.startswith("export.format.") for name in nodes): export_surface(nodes)
            snapshots[ordinal] = nodes, bound["label"]
        elif op == "quit":
            require(reply.get("ok") is True and result is True, "D02 client termination")
        else:
            require(ordinal - 1 in snapshots and commands[ordinal - 2]["label"].startswith(row["label"] + "-before-snapshot-"),
                    "D02 action did not reread the actual current UIA tree")
            nodes, process = snapshots[ordinal - 1]
            require(bound is not None and process == bound["label"], "D02 cross-process action")
            if op == "retained-invoke":
                require(retained is not None and bound["label"] == "wav", "D02 no retained WAV Save")
                latest = current(nodes, "export.save", False)
                old, now = STAMP.fullmatch(retained), STAMP.fullmatch(latest)
                require(old[2] == now[2] and int(old[3]) < int(now[3]), "D02 stale Save did not cross a version revision")
                stale_refusal(reply)
                continue
            identity = request["id"]
            enabled = not row["label"].endswith("disabled-save")
            if identity.startswith("export."):
                require(current(nodes, STAMP.fullmatch(identity)[1], enabled) == identity, "D02 action used a stale current ID")
            elif identity == "library.song.43": library_song(nodes, identity)
            else: button(nodes, identity)
            if not enabled:
                refused_open(reply)
            elif op == "keep":
                require(reply.get("ok") is True and result.get("process_id") == bound["pid"]
                        and result.get("automation_id") == identity and result.get("retained_invoke") is True
                        and 10000 in result.get("patterns", []), "D02 did not retain the real enabled Save provider")
                retained = identity
            else:
                require(reply.get("ok") is True and result is True, "D02 action failed")
    return snapshots


def observations(report, snapshots, owners, files):
    rows, previous, seen = {}, 0, set()
    commands = report["commands"]
    baseline = {}
    saved_at = {name: next((i for i, row in enumerate(commands, 1) if row["label"] == name + "-save"), len(commands) + 1)
                for name in PROCESSES}
    expected = set(BOUNDARIES) | {label + "-before" for label, op, _ in ACTIONS if op in ("invoke", "keep", "retained-invoke")}
    for row in report.get("observations", []):
        step, ordinal, name = row.get("step"), row.get("command"), row.get("process")
        require(step in expected and step not in seen and type(ordinal) is int and previous < ordinal <= len(commands)
                and ordinal in snapshots and commands[ordinal - 1]["label"].startswith(step + "-snapshot-"),
                "D02 observation boundary/order")
        nodes, process = snapshots[ordinal]
        require(name == process and row.get("pid") == owners[name]["pid"] and row.get("hwnd") == owners[name]["hwnd"]
                and row.get("kind") == "studio" and row.get("size") == [880, 520], "D02 observation owner/geometry")
        if step in BOUNDARIES:
            prior = [item["label"] for item in commands[:ordinal-1] if item["request"]["op"] != "snapshot"]
            require(prior and prior[-1] == BOUNDARIES[step], "D02 observation crossed another action")
        require(row.get("game_open") == 0 and row.get("phase") == "Ready"
                and all(row.get("values", {}).get(str(key)) == 0 for key in (0, 43, 981)), "D02 started output or a take")
        if step == name + "-studio": baseline[name] = row
        if name in baseline:
            initial = baseline[name]
            require(row.get("project_sha256") == initial.get("project_sha256")
                    and re.fullmatch(r"[0-9a-f]{64}", row["project_sha256"])
                    and row.get("document_metrics") == initial.get("document_metrics")
                    and row["values"].get("70") == 9 and row["values"].get("286") == 43,
                    "D02 export changed the active Book/source/savepoint")
        state = row.get("file_state", {})
        require(state.get("source_sha256") == digest(fixture_bytes())
                and state.get("library_sha256") == digest(files["library-before.pnlib"]), "D02 modified source/PNlib")
        exists = ordinal > saved_at[name]
        require(state.get("target") == OUTPUTS[name] and state.get("exists") is exists
                and state.get("regular") is exists, "D02 wrote before Save, omitted output, or followed a link")
        if exists:
            raw = files[OUTPUTS[name]]
            require(state.get("bytes") == len(raw) and state.get("sha256") == digest(raw), "D02 existing/published target was changed")
        else:
            require("bytes" not in state and "sha256" not in state, "D02 fabricated absent output bytes")
        rows[step] = row, nodes
        previous, seen = ordinal, seen | {step}
    require(seen == expected, "D02 missing actual observations")
    for name in PROCESSES[:3]:
        prepared(rows[name + "-preview"][1], name)
        saved(rows[name + "-saved"][1])
    prepared(rows["original-midi-ready"][1], "original-midi", True)
    prepared(rows["wav-ready"][1], "wav", True)
    prepared(rows["wav-original-preview"][1], "wav", version="original")
    prepared(rows["wav-original-ready"][1], "wav", True, "original")
    for step in ("wav-version-changed", "wav-stale-refused"):
        nodes = rows[step][1]
        export_surface(nodes)
        current(nodes, "export.save", False)
        current(nodes, "export.acknowledge", False)
        require(nodes.get("screen.status", {}).get("name", "").startswith("Параметры изменены."), "D02 version did not invalidate preview")
    for step in ("project-existing-refused", "project-existing-save-refused"): refused(rows[step][1], "exists")
    for step in ("game-refusal-preview", "game-refusal-save-refused"): refused(rows[step][1], "game")
    for name in PROCESSES:
        nodes = rows[name + "-returned"][1]
        button(nodes, "workspace.more")
        require(not any(key.startswith("export.") for key in nodes), "D02 Cancel did not return to Studio")
    return rows


def project(raw):
    require(92 < len(raw) <= 1024 * 1024 and raw[:12] == b"PNPROJ01MIDI"
            and sha256(raw[:-32]).digest() == raw[-32:], "D02 project envelope/checksum")
    plan, name_len, source_len, edits = struct.unpack_from("<4I", raw, 12)
    require(plan == 1 and edits == 0 and 0 < name_len <= 1024 and len(raw) == 92 + name_len + source_len,
            "D02 project payload bounds")
    name = raw[60:60+name_len].decode("utf-8")
    source = raw[60+name_len:-32]
    require(name == "Original nine-note exercise.mid" and source == fixture_bytes()
            and raw[28:60] == sha256(source).digest(), "D02 project did not preserve the exact original archive")
    return dict(schema="PNPROJ01", source_sha256=digest(source), notes=9, edits=0)


def wav(raw):
    require(44 <= len(raw) <= 4 * 44100 * 15 + 44 and raw[:4] == b"RIFF" and raw[8:20] == b"WAVEfmt \x10\0\0\0"
            and raw[36:40] == b"data", "D02 PCM RIFF structure")
    require(struct.unpack_from("<I", raw, 4)[0] == len(raw) - 8
            and struct.unpack_from("<HHIIHH", raw, 20) == (1, 2, 44100, 176400, 4, 16)
            and struct.unpack_from("<I", raw, 40)[0] == len(raw) - 44 and (len(raw) - 44) % 4 == 0,
            "D02 stereo PCM16 44.1kHz length/format")
    frames = (len(raw) - 44) // 4
    require(211680 <= frames <= 661500, "D02 whole exercise duration differs")
    peak, energy = [0, 0], [0, 0]
    for left, right in struct.iter_unpack("<hh", raw[44:]):
        for i, sample in enumerate((left, right)):
            peak[i] = max(peak[i], abs(sample))
            energy[i] += sample * sample
    require(all(0 < value <= 32768 for value in peak) and all(value > frames for value in energy), "D02 silent/missing WAV channel")
    return dict(frames=frames, channels=2, rate=44100, bits=16, peak=peak, sum_squares=energy)


def verify(root, commit):
    root = Path(root)
    report = parse_json((root / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit and report.get("tree") == source_tree(commit)
            and report.get("execution_completed") is True and report.get("clean_exits") == 4
            and report.get("cleanup_errors") == [] and "failure" not in report
            and type(report.get("elapsed_ms")) is int and 0 < report["elapsed_ms"] <= 300000
            and all(report.get(key) is False for key in FLAGS) and report.get("fixture_clocked_output") is True
            and report.get("synthetic_bank") is True and report.get("picker_environment_fixture") is True
            and report.get("owned_keys") == [] and report.get("preference_checks") == [], "D02 scope/completion/budget")
    require(report.get("source_files") == source_binding(commit), "D02 exact source closure")
    files = {row["file"]: checked(root, row) for row in report["files"]}
    require(set(files) == set(FILES) and len(files) == len(report["files"]), "D02 retained file inventory")
    require(files["original.mid"] == files["source-after.mid"] == files["export-original.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["library-before.pnlib"] == files["library-after.pnlib"], "D02 source/library/original MIDI differs")
    index = decode_index(files["library-before.pnlib"])
    require(index["portable"] is False and [row["digest"] for row in index["rows"]] == [digest(files[name]) for name in
            ("original.mid", "variant.mid", "corrupt.mid")], "D02 source/PNlib binding")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("schema") == INPUT_SCHEMA and inputs.get("commit") == commit and inputs.get("tree") == source_tree(commit)
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("exe_sha256") == report.get("exe_sha256"), "D02 exact native input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    require(digest((root.parent / "bin/piano.bin").read_bytes()) == BANK_SHA256, "D02 retained synthetic bank bytes")
    owners = {row["label"]: row for row in report["processes"]}
    require(tuple(owners) == PROCESSES and len(report["processes"]) == 4
            and len({row["pid"] for row in owners.values()}) == 4, "D02 four owned process launches")
    require(report.get("process_exits") == [dict(label=name, pid=owners[name]["pid"], code=0) for name in PROCESSES]
            and len(report.get("launch_attempts", [])) == 4, "D02 ordinary clean exits")
    for launch, name in zip(report["launch_attempts"], PROCESSES):
        owner, args = owners[name], owners[name].get("args")
        require(isinstance(args, list) and len(args) == 6 and args[1:-1] == ["--ci", "--extended-keys", "--layout", "virtual"],
                "D02 ordinary isolated launch arguments")
        require(PureWindowsPath(args[0]).name == "pianino-neon.exe" and PureWindowsPath(args[-1]).name == "piano.bin"
                and launch.get("label") == name and launch.get("pid") == owner["pid"] and launch.get("args") == args
                and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE
                and PureWindowsPath(launch.get("export_target", "")).is_absolute()
                and PureWindowsPath(launch["export_target"]).name == OUTPUTS[name], "D02 target/launch owner binding")
    snapshots = transcript(root, report, owners)
    rows = observations(report, snapshots, owners, files)
    require(tuple(row.get("file") for row in report["captures"]) == tuple(CAPTURES), "D02 actual preview PNG inventory")
    for capture in report["captures"]:
        name, step = capture["file"], CAPTURES[capture["file"]]
        observed = rows[step][0]
        require(capture.get("step") == step and capture.get("command") == observed["command"]
                and capture.get("process") == observed["process"] and capture.get("pid") == observed["pid"]
                and capture.get("hwnd") == capture.get("capture_hwnd") == observed["hwnd"]
                and capture.get("kind") == "studio" and (capture.get("width"), capture.get("height"), capture.get("dpi")) == (880, 520, 96)
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "D02 PNG ownership/state")
        _, _, pixels = png_pixels(checked(root, capture), (880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(len(colors) == capture.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "D02 blank preview PNG")
    require(sorted(path.name for path in root.glob("export-*")) == sorted(tuple(OUTPUTS.values())[:3]),
            "D02 unexpected output or leftover publication stage")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True, processes=4, captures=3,
        actual_success_formats=["project", "original-midi", "wav"], actual_game_midi="refused-without-accepted-plan",
        project=project(files["export-project.pianino"]), original_midi_sha256=digest(files["export-original.mid"]),
        wav=wav(files["export-audio.wav"]), preview_did_not_write=True, existing_target_preserved=True,
        stale_version_save_refused=True, original_and_library_preserved=True,
        picker_environment_fixture=True, synthetic_bank=True, **dict.fromkeys(FLAGS, False))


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
