"""Independent D02 Game MIDI proof after a current, explicitly accepted E04 Review.

Only the repository's existing nine-note exercise is used. This reader checks
SMF events and the PNMS01 generated-note receipt; it never runs the PE or sends
musical output. The separate default D02 refusal proof remains unchanged.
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
from document_export_receipt import current, export_surface, saved
from document_replace_receipt import require_ordinary, source_binding as replacement_sources
from metadata_details_receipt import decode_index
from r2_personal_assist_inputs import BANK_SHA256, CI_BANK_FIXTURE, CORRUPT_MIDI, SCHEMA as INPUT_SCHEMA, variant_bytes
from r2_personal_assist_receipt import FLAGS, ROOT, checked_binary, digest, source_tree
from score_fragment_receipt import button, library_song, owned_surface, stale_refusal
from search_rehearsal_receipt import refused_open

SCHEMA = "pianino.d02-game-export.native.v1"
PROCESS = "accepted-game"
TARGET = "accepted-game.mid"
CAPTURES = {"accepted-game-review-880x520.png": "accepted-game-review-ready",
            "accepted-game-export-880x520.png": "accepted-game-preview"}
FILES = ("focused-inputs.json", "original.mid", "variant.mid", "corrupt.mid", "skill-initial.json",
         "library-before.pnlib", TARGET, "source-after.mid", "variant-after.mid", "corrupt-after.mid", "library-after.pnlib")
GAME_METRICS = (100, 101, 102, 103, 104, 105, 106, 107, 109, 110, 111, 114, 115, 127, 350, 360, 361, 362, 363)
REVIEW = {100: 1, 101: 1, 102: 100, 103: 1, 104: 1, 105: 0, 106: 0, 107: 0, 109: 0, 110: 0,
          111: 9, 114: 0, 115: 0, 127: 1, 350: 1, 360: 1, 361: 1, 362: 8, 363: 800000}
ACOUSTIC = "Звук 2 с · непокрытых нот: 1 (до 0.80 с) · короче 2 с: 8"
NOTES = [(36, 60, 0, 400), (60, 85, 100, 120), (60, 85, 220, 240), (60, 85, 340, 360),
         (36, 60, 400, 960), (60, 85, 460, 480), (60, 85, 580, 600), (60, 85, 700, 720),
         (60, 85, 820, 840), (60, 85, 940, 960)]
ACTIONS = tuple((PROCESS + "-" + label, op, identity) for label, op, identity in (
    ("bind", "bind", None), ("open-library", "invoke", "home.music"),
    ("open-song", "invoke", "library.song.43"), ("more-adapt", "invoke", "workspace.more"),
    ("open-adapt", "invoke", "studio.game"), ("accept", "invoke", "game.apply"),
    ("more-export", "invoke", "workspace.more"), ("open-export", "invoke", "studio.export"),
    ("format", "invoke", "export.format.game-midi"), ("version", "invoke", "export.version.adapted"),
    ("destination", "invoke", "export.destination"), ("preview", "invoke", "export.preview"),
    ("disabled-save", "invoke", "export.save"), ("ack", "invoke", "export.acknowledge"),
    ("save", "invoke", "export.save"), ("close-panel", "invoke", "export.cancel"),
)) + (("client_quit", "quit", None),)
BOUNDARIES = {PROCESS + "-" + step: PROCESS + "-" + action for step, action in (
    ("home", "bind"), ("library", "open-library"), ("studio", "open-song"), ("review-ready", "open-adapt"),
    ("accepted", "accept"), ("preview", "preview"), ("save-refused", "disabled-save"),
    ("ready", "ack"), ("saved", "save"), ("returned", "close-panel"))}


def source_binding(commit):
    rows = replacement_sources(commit)
    known = {row["file"] for row in rows}
    names = ["rust/baseline/tools/" + name for name in (
        "document_game_export_window.py", "document_game_export_receipt.py", "test_document_game_export_receipt.py")]
    names += ["rust/crates/assist/src/majestic/" + name for name in (
        "file.rs", "measured.rs", "projection.rs", "projection/tests.rs", "sustain.rs", "sustain/tests.rs", "timing/dispatch.rs")]
    names += ["rust/crates/neon/src/" + name for name in (
        "win/preparation_settings.rs", "preparation_settings.rs", "win/keyboard_timing_settings.rs", "keyboard_timing_settings.rs")]
    for name in names:
        if name not in known:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", commit + ":" + name], cwd=ROOT),
                    "uncommitted accepted Game MIDI source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
            known.add(name)
    return rows


def review_ready(nodes):
    for identity, label in (("game.apply", "Применить адаптацию"), ("game.save", "Сохранить отдельный MIDI"),
            ("game.back", "Назад в Студию"), ("game.sustain", "Звучание 2 секунды · замер владельца"),
            ("game.policy", "Обычный расчёт"), ("game.tempo", "Разрешить замедление")):
        button(nodes, identity)
        require(nodes[identity].get("name") == label, "accepted Game MIDI E04 choice differs: " + identity)
    require(nodes.get("game.acoustic", {}).get("name") == ACOUSTIC
            and "game.preparing" not in nodes and "game.confirm" not in nodes and "game.restore" not in nodes,
            "accepted Game MIDI review is not the fresh measured 100-percent plan")
    require(not any(name.startswith("export.") for name in nodes), "accepted Game MIDI preview precedes Review acceptance")


def preview(nodes, acknowledged=False):
    export_surface(nodes)
    current(nodes, "export.preview")
    current(nodes, "export.save", acknowledged)
    ack = nodes[current(nodes, "export.acknowledge")]
    require(nodes[current(nodes, "export.format.game-midi")].get("name") == "Игровой MIDI · выбран"
            and nodes[current(nodes, "export.version.adapted")].get("name") == "Адаптированная · выбран",
            "accepted Game MIDI selected format/version differs")
    text = [row.get("name", "") for key, row in nodes.items() if re.fullmatch(r"export.composition.[0-9]+.[0-9]+", key)]
    require(text and text[0] == "Игровой MIDI · адаптированная версия", "accepted Game MIDI visible composition differs")
    require("Принятая игровая партия: 10 нот; проверенный темп и раскладка." in ack.get("help", "")
            and "Исходные дорожки, текстовый черновик и история проекта не входят." in ack["help"],
            "accepted Game MIDI preview omitted the actual plan or losses")
    require(ack.get("name", "").startswith("✓ ") is acknowledged, "accepted Game MIDI loss consent differs")


def midi(raw):
    """Decode this bounded SMF0 independently of Pianino's writer/reader."""
    require(26 <= len(raw) <= 4096 and raw[:18] == b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk"
            and struct.unpack_from(">I", raw, 18)[0] == len(raw) - 22, "accepted Game MIDI exact SMF0/PPQ bounds")
    at, tick, marker, ended = 22, 0, None, False
    active, notes, tempos = {}, [], []

    def take(count):
        nonlocal at
        require(0 <= count <= len(raw) - at, "accepted Game MIDI truncated event")
        result = raw[at:at+count]
        at += count
        return result

    def variable():
        value = 0
        for _ in range(4):
            byte = take(1)[0]
            value = value * 128 + (byte & 127)
            if byte < 128: return value
        raise ValueError("accepted Game MIDI overlong delta")

    while at < len(raw):
        tick += variable()
        status = take(1)[0]
        if status == 0xff:
            kind, length = take(1)[0], variable()
            start = at
            data = take(length)
            if kind == 0x51:
                require(length == 3, "accepted Game MIDI tempo payload")
                tempos.append((tick, int.from_bytes(data, "big")))
            elif kind == 0x7f:
                require(marker is None and tick == 0 and length == 41 and data[:7] == b"\x7dPNMS01",
                        "accepted Game MIDI generated-note receipt")
                unsealed = bytearray(raw)
                unsealed[start+7:start+39] = bytes(32)
                require(sha256(unsealed).digest() == data[7:39], "accepted Game MIDI generated-note digest differs")
                marker = data[39:]
            elif kind == 0x2f:
                require(length == 0 and at == len(raw), "accepted Game MIDI trailing events")
                ended = True
            else:
                raise ValueError("accepted Game MIDI unexpected source metadata")
            continue
        require(status in (0x80, 0x90), "accepted Game MIDI unexpected channel/status")
        pitch, velocity = take(2)
        if status == 0x90:
            require(0 < velocity < 128 and pitch < 128 and pitch not in active, "accepted Game MIDI overlapping/invalid attack")
            active[pitch] = tick, velocity
        else:
            require(velocity == 0 and pitch in active, "accepted Game MIDI unmatched/changed release")
            start, attack = active.pop(pitch)
            require(start < tick, "accepted Game MIDI zero hold")
            notes.append((pitch, attack, start, tick))
    notes.sort(key=lambda note: (note[2], note[0]))
    require(ended and not active and tick == 960 and tempos == [(0, 500000)], "accepted Game MIDI tempo/duration differs")
    require(notes == NOTES and marker == b"\x10\0", "accepted Game MIDI reviewed attacks/holds/generated bitmap differ")
    return dict(format=0, tracks=1, ppq=100, tempo_us=500000, duration_ticks=960, duration_ms=4800,
        notes=10, source_notes=9, generated_notes=1, generated_index=4, generated_pitch=36,
        generated_tick=400, original_velocities=[60, 85], marker="PNMS01", sha256=digest(raw))


def command_contract(commands):
    require(isinstance(commands, list) and 35 <= len(commands) <= 500, "accepted Game MIDI command budget")
    actions = [row for row in commands if row.get("request", {}).get("op") != "snapshot"]
    require(len(actions) == len(ACTIONS), "accepted Game MIDI action count")
    for row, (label, op, prefix) in zip(actions, ACTIONS):
        request = row.get("request", {})
        require(row.get("label") == label and request.get("op") == op, "accepted Game MIDI action order differs")
        if op == "invoke":
            require(set(request) == {"op", "id", "text", "number"} and request["text"] == ""
                    and type(request["number"]) is int and request["number"] == 0, "accepted Game MIDI Invoke payload")
            if prefix.startswith("export."):
                require(re.fullmatch(re.escape(prefix) + r":visit:[1-9][0-9]*:revision:[1-9][0-9]*", request["id"]),
                        "accepted Game MIDI stamped action identity")
            else:
                require(request["id"] == prefix, "accepted Game MIDI action identity")
        elif op == "bind":
            require(set(request) == {"op", "pid", "hwnd"} and all(type(request[key]) is int and request[key] > 0
                    for key in ("pid", "hwnd")), "accepted Game MIDI bind payload")
        else:
            require(request == dict(op="quit"), "accepted Game MIDI client termination payload")
    before = {label + "-before" for label, op, _ in ACTIONS if op not in ("bind", "quit")}
    for row in commands:
        if row["request"]["op"] == "snapshot":
            match = re.fullmatch(r"(.+)-snapshot-([0-9]+)", row["label"])
            require(row["request"] == dict(op="snapshot") and match is not None
                    and match[1] in (before | BOUNDARIES.keys()) and int(match[2]) < 20,
                    "accepted Game MIDI snapshot scope/bound")


def transcript(root, report, owner):
    commands = report["commands"]
    command_contract(commands)
    raw = checked(root, report["transcript"]).splitlines(keepends=True)
    replies = [parse_json(line) for line in raw]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    require(len(replies) == len(commands) + 1 and report.get("client") == replies[0] == ready
            and report.get("client_exit") == 0, "accepted Game MIDI UIA transcript framing")
    bound, snapshots, labels = False, {}, set()
    for ordinal, (row, reply, line) in enumerate(zip(commands, replies[1:], raw[1:]), 1):
        require(row.get("ordinal") == ordinal and row["label"] not in labels
                and row.get("response_bytes") == len(line) and row.get("response_sha256") == digest(line),
                "accepted Game MIDI exact UIA response bytes/sequence")
        labels.add(row["label"])
        request, result = row["request"], reply.get("result")
        if request["op"] == "bind":
            require(not bound and reply.get("ok") is True and request["pid"] == result.get("process_id") == owner["pid"]
                    and request["hwnd"] == result.get("native_window_handle") == owner["hwnd"]
                    and result.get("automation_id") == "pianino.studio", "accepted Game MIDI actual owner binding")
            bound = True
        elif request["op"] == "snapshot":
            require(bound, "accepted Game MIDI unbound snapshot")
            if reply.get("ok") is False:
                stale_refusal(reply)
                continue
            require(reply.get("ok") is True, "accepted Game MIDI failed snapshot")
            nodes = tree(result, owner["pid"])
            owned_surface(nodes, owner)
            geometry(nodes, (880, 520))
            if any(name.startswith("export.format.") for name in nodes): export_surface(nodes)
            snapshots[ordinal] = nodes
        elif request["op"] == "quit":
            require(reply.get("ok") is True and result is True, "accepted Game MIDI client termination")
        else:
            require(ordinal - 1 in snapshots and commands[ordinal - 2]["label"].startswith(row["label"] + "-before-snapshot-"),
                    "accepted Game MIDI action did not reread the current UIA tree")
            nodes, identity = snapshots[ordinal - 1], request["id"]
            enabled = row["label"] != PROCESS + "-disabled-save"
            if identity.startswith("export."):
                prefix = identity.split(":visit:")[0]
                require(current(nodes, prefix, enabled) == identity, "accepted Game MIDI stale action identity")
            elif identity == "library.song.43": library_song(nodes, identity)
            else: button(nodes, identity)
            if enabled:
                require(reply.get("ok") is True and result is True, "accepted Game MIDI action failed")
            else:
                refused_open(reply)
    return snapshots


def observations(report, snapshots, owner, files):
    rows, previous, seen, baseline = {}, 0, set(), None
    commands = report["commands"]
    indices = {row["label"]: i for i, row in enumerate(commands, 1) if row["request"]["op"] != "snapshot"}
    expected = set(BOUNDARIES) | {label + "-before" for label, op, _ in ACTIONS if op not in ("bind", "quit")}
    for row in report.get("observations", []):
        step, ordinal = row.get("step"), row.get("command")
        require(step in expected and step not in seen and type(ordinal) is int and previous < ordinal <= len(commands)
                and ordinal in snapshots and commands[ordinal - 1]["label"].startswith(step + "-snapshot-"),
                "accepted Game MIDI observation boundary/order")
        nodes = snapshots[ordinal]
        require(row.get("process") == PROCESS and row.get("pid") == owner["pid"] and row.get("hwnd") == owner["hwnd"]
                and row.get("kind") == "studio" and row.get("size") == [880, 520], "accepted Game MIDI observation owner/geometry")
        if step in BOUNDARIES:
            prior = [item["label"] for item in commands[:ordinal-1] if item["request"]["op"] != "snapshot"]
            require(prior and prior[-1] == BOUNDARIES[step], "accepted Game MIDI observation crossed another action")
        reviewing = indices[PROCESS + "-open-adapt"] < ordinal < indices[PROCESS + "-accept"]
        accepted = ordinal > indices[PROCESS + "-accept"]
        require(row.get("phase") == "Ready" and all(row.get("values", {}).get(str(key)) == 0 for key in (0, 43, 981)),
                "accepted Game MIDI started output or an Assist take")
        metrics = row.get("game_metrics", {})
        require(set(metrics) == {str(key) for key in GAME_METRICS} and all(type(value) is int for value in metrics.values()),
                "accepted Game MIDI review metric inventory")
        require(row.get("game_open") == metrics["100"] == int(reviewing) and metrics["106"] == int(accepted)
                and metrics["107"] == metrics["109"] == metrics["110"] == metrics["114"] == metrics["115"] == 0
                and metrics["127"] == metrics["350"] == 1, "accepted Game MIDI accepted state or explicit tempo/policy changed")
        if reviewing:
            require(metrics == {str(key): value for key, value in REVIEW.items()}, "accepted Game MIDI current Review differs")
            review_ready(nodes)
        else:
            require(metrics["101"] == metrics["105"] == 0 and all(metrics[str(key)] == -1 for key in (102, 103, 104, 360, 361, 362, 363)),
                    "accepted Game MIDI retained an unaccepted draft after leaving Review")
        if step == PROCESS + "-studio":
            baseline = row
            require(row.get("document_metrics", {}).get("18") == 0, "accepted Game MIDI initial document is dirty")
        if baseline is not None:
            require(row.get("project_sha256") == baseline.get("project_sha256")
                    and re.fullmatch(r"[0-9a-f]{64}", row["project_sha256"])
                    and row.get("document_metrics") == baseline.get("document_metrics")
                    and row["values"].get("70") == 9 and row["values"].get("286") == 43
                    and metrics["111"] == (10 if accepted else 9), "accepted Game MIDI changed Book/source/savepoint or failed to apply the reviewed score")
        state = row.get("file_state", {})
        exists = ordinal > indices[PROCESS + "-save"]
        require(state.get("source_sha256") == digest(fixture_bytes())
                and state.get("library_sha256") == digest(files["library-before.pnlib"]), "accepted Game MIDI modified source/PNlib")
        require(state.get("target") == TARGET and state.get("exists") is exists and state.get("regular") is exists,
                "accepted Game MIDI wrote before explicit Save or omitted output")
        if exists:
            raw = files[TARGET]
            require(state.get("bytes") == len(raw) and state.get("sha256") == digest(raw), "accepted Game MIDI published bytes changed")
        else:
            require("bytes" not in state and "sha256" not in state, "accepted Game MIDI fabricated absent output bytes")
        rows[step] = row, nodes
        previous, seen = ordinal, seen | {step}
    require(seen == expected, "accepted Game MIDI missing actual observations")
    button(rows[PROCESS + "-accepted"][1], "workspace.more")
    for step in ("preview", "save-refused"): preview(rows[PROCESS + "-" + step][1])
    preview(rows[PROCESS + "-ready"][1], True)
    saved(rows[PROCESS + "-saved"][1])
    returned = rows[PROCESS + "-returned"][1]
    button(returned, "workspace.more")
    require(not any(key.startswith("export.") for key in returned), "accepted Game MIDI did not return to Studio")
    return rows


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
            and report.get("owned_keys") == [] and report.get("preference_checks") == [], "accepted Game MIDI scope/completion/budget")
    require(report.get("source_files") == source_binding(commit), "accepted Game MIDI exact source closure")
    retained = report.get("files", [])
    require(len(retained) == len(FILES) and {row.get("file") for row in retained} == set(FILES), "accepted Game MIDI retained inventory")
    files = {}
    for row in retained:
        require_ordinary(root / row["file"])
        files[row["file"]] = checked(root, row)
    require(files["original.mid"] == files["source-after.mid"] == fixture_bytes()
            and files["variant.mid"] == files["variant-after.mid"] == variant_bytes()
            and files["corrupt.mid"] == files["corrupt-after.mid"] == CORRUPT_MIDI
            and files["library-before.pnlib"] == files["library-after.pnlib"], "accepted Game MIDI source/library changed")
    result = midi(files[TARGET])
    index = decode_index(files["library-before.pnlib"])
    require(index["portable"] is False and [row["digest"] for row in index["rows"]] == [digest(files[name]) for name in
            ("original.mid", "variant.mid", "corrupt.mid")], "accepted Game MIDI source/PNlib binding")
    inputs = parse_json(files["focused-inputs.json"])
    require(inputs.get("schema") == INPUT_SCHEMA and inputs.get("commit") == commit and inputs.get("tree") == source_tree(commit)
            and inputs.get("midi_sha256") == digest(fixture_bytes()) and inputs.get("bank_sha256") == report.get("bank_sha256") == BANK_SHA256
            and inputs.get("exe_sha256") == report.get("exe_sha256"), "accepted Game MIDI exact input binding")
    checked_binary(root.parent / "bin", "pianino-neon.exe", inputs, "exe")
    require(digest((root.parent / "bin/piano.bin").read_bytes()) == BANK_SHA256, "accepted Game MIDI bank bytes")
    require(len(report.get("processes", [])) == len(report.get("launch_attempts", [])) == 1, "accepted Game MIDI one process")
    owner, launch = report["processes"][0], report["launch_attempts"][0]
    args = owner.get("args")
    require(owner.get("label") == PROCESS and type(owner.get("pid")) is int and owner["pid"] > 0
            and type(owner.get("hwnd")) is int and owner["hwnd"] > 0
            and report.get("process_exits") == [dict(label=PROCESS, pid=owner["pid"], code=0)]
            and isinstance(args, list) and len(args) == 6 and args[1:-1] == ["--ci", "--extended-keys", "--layout", "virtual"],
            "accepted Game MIDI ordinary launch/exit")
    require(PureWindowsPath(args[0]).name == "pianino-neon.exe" and PureWindowsPath(args[-1]).name == "piano.bin"
            and launch.get("label") == PROCESS and launch.get("pid") == owner["pid"] and launch.get("args") == args
            and launch.get("ci_bank_fixture") == CI_BANK_FIXTURE and PureWindowsPath(launch.get("export_target", "")).is_absolute()
            and PureWindowsPath(launch["export_target"]).name == TARGET, "accepted Game MIDI target/launch binding")
    snapshots = transcript(root, report, owner)
    rows = observations(report, snapshots, owner, files)
    require(tuple(row.get("file") for row in report["captures"]) == tuple(CAPTURES), "accepted Game MIDI PNG inventory")
    for capture in report["captures"]:
        step = CAPTURES[capture["file"]]
        observed = rows[step][0]
        require(capture.get("step") == step and capture.get("command") == observed["command"]
                and capture.get("process") == PROCESS and capture.get("pid") == owner["pid"]
                and capture.get("hwnd") == capture.get("capture_hwnd") == owner["hwnd"]
                and capture.get("kind") == "studio" and (capture.get("width"), capture.get("height"), capture.get("dpi")) == (880, 520, 96)
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "accepted Game MIDI PNG ownership/state")
        _, _, pixels = png_pixels(checked(root, capture), (880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require(len(colors) == capture.get("colors") and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100, "accepted Game MIDI blank PNG")
    require(sorted(path.name for path in root.glob("accepted-game*.mid*")) == [TARGET]
            and not any(root.glob(".pianino-export-*")), "accepted Game MIDI unexpected output or publication stage")
    return dict(schema=SCHEMA, commit=commit, tree=report["tree"], passed=True, processes=1, captures=len(CAPTURES),
        game_midi=result, actual_review_accepted=True, preview_did_not_write=True, save_requires_loss_acknowledgement=True,
        original_and_library_preserved=True, picker_environment_fixture=True, synthetic_bank=True,
        **dict.fromkeys(FLAGS, False))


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
