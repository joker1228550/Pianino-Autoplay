"""Independent readback of explicit bank selection, UIA and exact local WAVs."""
import argparse
from collections import Counter
import copy
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import struct
import wave

from accessibility_receipt import parse_json, require, tree
from audio_profiles_receipt import sources as audio_sources, retained
from browser_receipt import png_pixels
from draft_transfer_inputs import inventory
from midi_output_receipt import snapshot_attempts

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.builtin-bank.native.v1"
SUBDIR = "builtin-bank"
SOUND = (80, 81, 85, 87, 88, 89, 90, 94, 982, 983)
# step, process, substitute chosen, unavailable source bank, render prepared
STATES = (
    ("missing", "missing", 0, 1, False),
    ("draft_cancel", "missing", 1, 1, True),
    ("cancel_restored", "missing", 0, 1, False),
    ("draft_apply", "missing", 1, 1, True),
    ("applied_reopened", "missing", 1, 1, True),
    ("playing", "missing", 1, 1, True),
    ("stopped", "missing", 1, 1, True),
    ("export_review", "missing", 1, 1, True),
    ("exported", "missing", 1, 1, True),
    ("revoked_draft", "missing", 0, 1, False),
    ("cancel_preserves_applied", "missing", 1, 1, True),
    ("source_reset", "missing", 0, 1, False),
    ("source_cancel_preserves", "missing", 1, 1, True),
    ("restart_requested", "restart", 0, 1, False),
    ("standard_bank", "standard", 0, 0, True),
    ("standard_exported", "standard", 0, 0, True),
)


def actions():
    return tuple((label, operation, identifier if identifier.startswith("studio.") else "sound." + identifier)
                 for label, operation, identifier in (
        ("missing_open", "invoke", "studio.sound"),
        ("draft_cancel_choice", "toggle", "builtin-bank"),
        ("draft_cancel", "invoke", "cancel"),
        ("cancel_restored_open", "invoke", "studio.sound"),
        ("draft_apply_choice", "toggle", "builtin-bank"),
        ("commit_bank", "invoke", "apply"),
        ("studio_explicit_play", "invoke", "studio.play"),
        ("studio_explicit_stop", "invoke", "studio.stop"),
        ("applied_open", "invoke", "studio.sound"),
        ("explicit_audition", "invoke", "variant-a"),
        ("stop_audition", "invoke", "stop"),
        ("review_export", "invoke", "export"),
        ("save_export", "invoke", "apply"),
        ("revoke_draft", "toggle", "builtin-bank"),
        ("cancel_revocation", "invoke", "cancel"),
        ("cancel_preserves_open", "invoke", "studio.sound"),
        ("change_source", "invoke", "source"),
        ("cancel_source", "invoke", "cancel"),
        ("source_preserves_open", "invoke", "studio.sound"),
        ("close_before_restart", "invoke", "cancel"),
        ("restart_open", "invoke", "studio.sound"),
        ("close_restart", "invoke", "cancel"),
        ("standard_open", "invoke", "studio.sound"),
        ("standard_export", "invoke", "export"),
        ("standard_save", "invoke", "apply"),
        ("close_standard", "invoke", "cancel"),
    ))


def sources():
    return tuple(sorted(set(audio_sources()) | {
        ".github/workflows/pianino-editor-focused.yml",
        "rust/baseline/tools/audio_profiles_window.py",
        "rust/baseline/tools/audio_profiles_receipt.py",
        "rust/baseline/tools/builtin_bank_window.py",
        "rust/baseline/tools/builtin_bank_receipt.py",
    }))


def fixture(missing):
    # Bank changes are committed by the Program event, followed by one held
    # piano note and its real pedal tail. Bank bytes are the only difference.
    body = (b"\0\xb0\0" + bytes((12 if missing else 0,))
            + b"\0\xb0\x20" + bytes((34 if missing else 0,))
            + b"\0\xc0\0\0\xb0\x40\x7f\0\x90\x3c\x60"
            + b"\x83\0\x80\x3c\0\x60\xb0\x40\0\0\xff\x2f\0")
    return b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk" + struct.pack(">I", len(body)) + body


def wav_info(raw):
    require(len(raw) <= 2 * 1024 * 1024, "bank WAV exceeds fixture bound")
    with wave.open(io.BytesIO(raw), "rb") as sound:
        require((sound.getnchannels(), sound.getsampwidth(), sound.getframerate(), sound.getcomptype())
                == (2, 2, 44100, "NONE"), "bank WAV format changed")
        count = sound.getnframes()
        pcm = sound.readframes(count)
        require(88200 <= count <= 150000 and len(pcm) == count * 4 and any(pcm),
                "bank WAV is short, empty or malformed")
        return dict(frames=count, sample_rate=44100, channels=2, bytes=len(raw))


def verify(folder, exe, bank, commit, *, report=None):
    folder = Path(folder)
    if report is None:
        require((folder / "check.json").stat().st_size < 2 * 1024 * 1024, "bank receipt bound")
        report = parse_json((folder / "check.json").read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "bank source identity")
    require(report.get("passed") is True and report.get("clean_exits") == 3
            and report.get("cleanup_errors") == [] and "failure" not in report,
            "bank native scenario incomplete")
    require(all(report.get(key) is False for key in (
        "physical_input", "physical_sound", "physical_game", "acoustic_latency_measured", "release_accepted"))
            and report.get("fixture_device_only") is True, "bank acceptance scope changed")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest()
            and report.get("bank_sha256") == sha256(Path(bank).read_bytes()).hexdigest(),
            "bank tested binary/assets differ")
    source_rows = report.get("source_files", [])
    require([item.get("file") for item in source_rows] == list(sources()), "bank source closure differs")
    for item in source_rows:
        raw = (ROOT / item["file"]).read_bytes()
        require(item.get("bytes") == len(raw) and item.get("sha256") == sha256(raw).hexdigest(), "bank source changed")
    files = report.get("files", [])
    require(len(files) == 5 and {item.get("file") for item in files} == {
        "focused-inputs.json", "missing-bank.mid", "standard-bank.mid", "substitute.wav", "standard.wav"},
        "bank retained file inventory differs")
    payloads = {item["file"]: retained(folder, item, 2 * 1024 * 1024) for item in files}
    inputs = parse_json(payloads["focused-inputs.json"])
    require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
            and all(inputs.get(key) == report.get(key) for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")),
            "bank exact focused inputs differ")
    executable = Path(exe)
    require(inputs.get("fonts") == inventory(executable.parent / "fonts")
            and inputs.get("loader_sha256") == sha256((executable.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
            and inputs.get("worker_sha256") == sha256(executable.with_name("pianino-profile.exe").read_bytes()).hexdigest(),
            "bank actual fonts/loader/worker differ")
    require(payloads.get("missing-bank.mid") == fixture(True)
            and payloads.get("standard-bank.mid") == fixture(False), "bank fixture source changed")
    require(payloads.get("substitute.wav") == payloads.get("standard.wav")
            and "substitute.wav" in payloads, "bank substitution WAV bytes differ")
    audio = wav_info(payloads["substitute.wav"])
    processes = report.get("processes", [])
    require([x.get("label") for x in processes] == ["missing", "restart", "standard"]
            and all(p.get("ci") is True and type(p.get("pid")) is int and p["pid"] > 0
                    and type(p.get("hwnd")) is int and p["hwnd"] > 0 for p in processes)
            and len({p["pid"] for p in processes}) == 3, "bank process isolation differs")
    owners = {p["label"]: p for p in processes}
    require(report.get("process_exits") == [dict(label=p["label"], pid=p["pid"], hwnd=p["hwnd"], exit_code=0)
            for p in processes], "bank process lifecycle incomplete")
    commands = report.get("commands", [])
    require(isinstance(commands, list) and 1 <= len(commands) <= 256, "bank UIA command bound")
    raw_lines = retained(folder, report.get("transcript"), 16 * 1024 * 1024).splitlines(keepends=True)
    require(len(raw_lines) == len(commands) + 1 and parse_json(raw_lines[0]) ==
            dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "bank actual UIA bootstrap")
    replies, bound, seen_actions, bindings = [], None, [], []
    for index, (command, raw) in enumerate(zip(commands, raw_lines[1:]), 1):
        require(command.get("ordinal") == index and command.get("response_bytes") == len(raw)
                and command.get("response_sha256") == sha256(raw).hexdigest(), "bank raw UIA reply binding")
        reply = parse_json(raw)
        replies.append(reply)
        request = command.get("request", {})
        operation = request.get("op")
        if operation == "bind":
            label = command.get("label", "").removesuffix("_bind")
            require(label in owners, "bank unknown process bind")
            bound = owners[label]
            bindings.append(label)
            require(request == dict(op="bind", pid=bound["pid"], hwnd=bound["hwnd"]), "bank bind escaped owner")
        elif operation in ("invoke", "toggle"):
            seen_actions.append((command.get("label"), operation, request.get("id")))
            require(bound is not None and request == dict(op=operation, id=request.get("id"), text="", number=0),
                    "bank action arguments")
        elif operation == "snapshot":
            require(bound is not None, "bank snapshot without an owner")
            if reply.get("ok") is True:
                tree(reply.get("result"), bound["pid"])
        else:
            require(operation == "quit" and index == len(commands) and request == {"op": "quit"}, "bank unexpected UIA operation")
        if operation != "snapshot":
            require(reply.get("ok") is True, "bank UIA action failed")
    require(tuple(seen_actions) == actions() and bindings == list(owners), "bank action sequence/repeated action")
    transient_reads = snapshot_attempts(commands, replies)
    require(report.get("client_exit") == 0 and report.get("client") == parse_json(raw_lines[0]), "bank UIA client exit")
    observations = report.get("observations", [])
    require(len(observations) == len(STATES), "bank observation sequence incomplete")
    previous, observed = 0, {}
    for observation, (step, label, selection, issue, ready) in zip(observations, STATES):
        require(observation.get("step") == step and observation.get("process") == label, "bank observation ordering")
        ordinal = observation.get("command")
        require(type(ordinal) is int and previous < ordinal <= len(commands), "bank observation command order")
        previous = ordinal
        command = commands[ordinal - 1]
        require(command["request"] == {"op": "snapshot"} and command["label"].startswith(step + "_snapshot_"),
                "bank observation snapshot binding")
        nodes = tree(replies[ordinal - 1].get("result"), owners[label]["pid"])
        expected = fixture(label != "standard")
        require(observation.get("source_sha256") == sha256(expected).hexdigest()
                and observation.get("profile_created") is False
                and observation.get("main_frame") == observation.get("main_audition") == 0,
                "bank changed source/profile or started main transport")
        values = observation["sound"]
        require(set(values) == {str(k) for k in SOUND}
                and all(type(value) is int for value in values.values()), "bank observation metric shape")
        require(values["80"] == 1 and values["81"] == values["88"] == 0
                and values["982"] == selection and values["983"] == issue
                and (values["94"] > 0) is ready and values["89"] == int(not ready), "bank choice/render state differs")
        require(values["87"] == int(step == "export_review"), "bank export was not reviewed")
        if step == "playing":
            require(values["85"] == 2, "bank audition never played")
        else:
            require(values["85"] in (0, 4), "bank choice unexpectedly started or paused audio")
        controls = {key: {k: value[k] for k in ("bounds", "enabled", "offscreen", "process_id", "toggle", "control_type", "patterns") if k in value}
                    for key, value in nodes.items() if key.startswith("sound.")
                    and any(pattern in value.get("patterns", []) for pattern in (10000, 10015))}
        require(observation.get("controls") == controls, "bank controls differ from actual UIA snapshot")
        choice = controls.get("sound.builtin-bank")
        require((choice is not None) is bool(issue and step != "export_review"), "bank contextual action visibility")
        if choice is not None:
            require(choice.get("toggle") == selection and choice.get("enabled") is (step != "playing")
                    and choice.get("control_type") == 50002 and 10015 in choice.get("patterns", []),
                    "bank choice state changed")
        require(controls["sound.apply"].get("enabled") is ready, "bank Apply admission differs")
        for key, control in controls.items():
            require(control.get("process_id") == owners[label]["pid"] and control.get("offscreen") is False,
                    "bank control is stale/offscreen")
        observed[step] = observation
    studio = report.get("studio_observations", [])
    require(len(studio) == 2, "bank actual Studio playback was not observed")
    previous = observed["draft_apply"]["command"]
    for row, step, phase in zip(studio, ("studio_playing", "studio_stopped"), (2, 4)):
        ordinal = row.get("command")
        require(row.get("step") == step and row.get("process") == "missing"
                and type(ordinal) is int and previous < ordinal < observed["applied_reopened"]["command"],
                "bank Studio playback order differs")
        previous = ordinal
        command = commands[ordinal - 1]
        require(command["request"] == {"op": "snapshot"} and command["label"].startswith(step + "_snapshot_"),
                "bank Studio snapshot binding")
        nodes = tree(replies[ordinal - 1].get("result"), owners["missing"]["pid"])
        require(row.get("phase") == phase and type(row.get("frame")) is int
                and (row["frame"] > 0 if phase == 2 else row["frame"] == 0)
                and row.get("sound_open") == 0 and row.get("profile_created") is False
                and "sound.apply" not in nodes and nodes.get("studio.stop", {}).get("enabled") is (phase == 2),
                "bank Studio failed to play/stop the explicitly applied choice")
    captures = report.get("captures", [])
    require([x.get("step") for x in captures] == ["missing", "draft_apply", "export_review"], "bank captured views incomplete")
    for capture in captures:
        step = capture["step"]
        owner = owners[observed[step]["process"]]
        require(capture.get("file") == step + ".png" and capture.get("command") == observed[step]["command"]
                and capture.get("process") == owner["label"] and capture.get("pid") == owner["pid"]
                and capture.get("hwnd") == owner["hwnd"] and capture.get("dpi") == 96
                and capture.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes",
                "bank capture owner/origin")
        raw = retained(folder, capture, 4 * 1024 * 1024)
        width, height, pixels = png_pixels(raw, frame_size=(880, 520))
        colors = Counter(zip(pixels[0::3], pixels[1::3], pixels[2::3]))
        require((capture.get("width"), capture.get("height")) == (width, height)
                and capture.get("colors") == len(colors) and len(colors) >= 8
                and sum(count for color, count in colors.items() if max(color) > 150) >= 100,
                "bank native raster invalid")
    return dict(passed=True, observations=len(observations), studio_observations=len(studio), clean_exits=3,
                exe_sha256=report["exe_sha256"], worker_sha256=inputs["worker_sha256"],
                bank_sha256=report["bank_sha256"], commit=commit,
                source_files=len(source_rows), exact_wav=audio, captures=len(captures),
                uia_actions=len(seen_actions), uia_commands=len(commands), transient_reads=transient_reads,
                physical_sound=False, release_accepted=False)


def negative_controls(folder, exe, bank, commit):
    original = parse_json((Path(folder) / "check.json").read_bytes())
    changes = (
        lambda r: r.update(passed=False), lambda r: r.update(physical_sound=True),
        lambda r: r.update(clean_exits=2), lambda r: r["observations"].pop(),
        lambda r: r["observations"][0]["sound"].update({"982": 1}),
        lambda r: r["observations"][2]["sound"].update({"982": 1}),
        lambda r: r["observations"][13]["sound"].update({"982": 1}),
        lambda r: r["observations"][4].update(profile_created=True),
        lambda r: r["observations"][4].update(main_frame=1),
        lambda r: r["observations"][5]["sound"].update({"85": 0}),
        lambda r: r["observations"][0].update(source_sha256="0" * 64),
        lambda r: r["observations"][3]["controls"]["sound.builtin-bank"].update(enabled=False),
        lambda r: r["captures"].pop(),
        lambda r: r["source_files"].pop(),
        lambda r: r.update(exe_sha256="0" * 64),
        lambda r: r["commands"][0].update(response_sha256="0" * 64),
        lambda r: r["observations"][1].update(command=1),
        lambda r: r["captures"][0].update(pid=0),
        lambda r: r["process_exits"][0].update(exit_code=1),
        lambda r: r["studio_observations"][0].update(phase=6),
        lambda r: r["studio_observations"][1].update(frame=1),
    )
    for change in changes:
        altered = copy.deepcopy(original)
        change(altered)
        try:
            verify(folder, exe, bank, commit, report=altered)
        except (ValueError, KeyError, TypeError):
            pass
        else:
            raise AssertionError("bank reader accepted altered observations")
    return len(changes)


def self_test():
    a, b = fixture(True), fixture(False)
    require(len(a) == len(b) and len(a) == 22 + struct.unpack_from(">I", a, 18)[0], "bank fixture SMF length")
    require([(i, x, y) for i, (x, y) in enumerate(zip(a, b)) if x != y] == [(25, 12, 0), (29, 34, 0)], "bank fixture isolates two bank bytes")
    for raw in (b"", b"RIFF\0\0\0\0WAVE", b"x" * (2 * 1024 * 1024 + 1)):
        try:
            wav_info(raw)
        except (ValueError, wave.Error, EOFError):
            pass
        else:
            raise AssertionError("invalid bank WAV accepted")
    return dict(fixture=True, malformed_wav=3, native_acceptance=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("args", nargs="*")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        print(json.dumps(self_test()))
    else:
        require(len(args.args) == 4, "expected FOLDER EXE BANK COMMIT")
        result = verify(*args.args)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(*args.args)
        print(json.dumps(result))
