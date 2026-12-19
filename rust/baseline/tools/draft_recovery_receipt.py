"""Read back raw-draft crash/close recovery evidence without executing a PE."""
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import sys

from accessibility_receipt import parse_json, require, tree
from accessibility_versions_fixture import decode_version
from browser_receipt import png_pixels

ROOT = Path(__file__).resolve().parents[3]
SUBDIR = "draft-recovery"
SCHEMA = "pianino.draft-recovery.native.v1"
RAW = "; Припев 🎹 café 日本語\n" + "; длинное имя без пробелов " + "я" * 190 + "\n[tu"
EXCERPT = ("; Припев 🎹 café 日本語 ; длинное имя без пробелов " + "я" * 190)[:159] + "…"
FRAMES = ("draft-recovery-preview.png", "draft-recovery-preview-wide.png",
          "draft-recovery-restored.png", "draft-recovery-closed-preview.png")
METRICS = (0, 43, 160, 162, 163, 164, 165, 167, 175, 185, 186, 190, 281, 282, 283, 284, 285)
STEPS = ("draft_entered", "idle_checkpoint", "crash_offer", "preview_cancelled",
         "restore_cancelled", "conflicting_target_refused", "corrupt_snapshot_refused",
         "snapshot_repaired", "crash_restored", "restored_restart", "edited_before_close",
         "close_offer", "close_restored")
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "main.rs", "win.rs", "canvas.rs", "accessibility.rs", "notes.rs",
        "session.rs", "recovery.rs", "recovery/preview.rs", "recovery/view.rs",
        "notes/writing.rs", "notes/writing/recovery.rs", "notes/writing/composition.rs",
        "notes/pad.rs", "win/versions.rs", "win/document.rs", "win/writing.rs",
        "win/source.rs", "win/music.rs", "win/music/resume.rs", "canvas/resume.rs",
        "canvas/accessibility.rs", "canvas/source/notation.rs", "win/accessibility.rs",
        "win/accessibility/scene.rs", "win/accessibility/actions.rs", "win/accessibility/provider.rs",
        "win/accessibility/ffi.rs")),
    "rust/crates/midi/src/project_file.rs", "rust/crates/midi/src/project_file/writing.rs",
    *("rust/baseline/tools/" + name for name in (
        "draft_recovery_window.py", "draft_recovery_receipt.py", "accessibility_window.py",
        "accessibility_receipt.py", "accessibility_fixture.py", "accessibility_versions_fixture.py", "accessibility_client.cs",
        "accessibility_client.ps1", "desktop_settings_window.py", "desktop_settings_receipt.py", "browser_window.py", "browser_receipt.py")),
    ".github/scripts/rust_candidate_receipt.py", "rust/fixtures/neon-etude.mid",
)


def loose(data):
    require(104 <= len(data) <= 2_000_104 and data[:12] == b"PNPROJ06TEXT", "loose draft header/bound")
    flags, source, active, size = struct.unpack_from("<4I", data, 12)
    anchor, caret, top = struct.unpack_from("<3I", data, 60)
    require(flags == 1 and source == active == 0 and data[28:60] == bytes(32), "loose draft source fields")
    require(len(data) == 104 + size and data[-32:] == sha256(data[:-32]).digest(), "loose draft checksum/size")
    raw = data[72:-32]
    text = raw.decode("utf-8")
    for value in (anchor, caret):
        require(0 <= value <= size, "loose draft selection bound")
        raw[:value].decode("utf-8")
    require(top <= len(text), "loose draft viewport bound")
    return dict(text=text, anchor=anchor, caret=caret, top=top)


def session_pin(data):
    require(73 <= len(data) <= 161 and data[:8] == b"PNSTUD01", "session envelope")
    require(data[-32:] == sha256(data[:-32]).digest(), "session checksum")
    flags, offset = data[8], 9
    require(flags & 2 and not flags & ~7, "session has no draft pin")
    opened = None
    if flags & 1:
        require(offset + 48 <= len(data) - 32, "session opened fields truncated")
        opened = struct.unpack_from("<Q", data, offset)[0]
        require(opened > 0, "session invalid opened ID")
        offset += 48
    digest = data[offset:offset + 32].hex()
    offset += 32
    link = None
    if flags & 4:
        require(offset + 40 <= len(data) - 32, "session link fields truncated")
        link = struct.unpack_from("<Q", data, offset)[0]
        require(link > 0, "session invalid linked ID")
        offset += 40
    require(offset == len(data) - 32, "session trailing fields")
    return dict(digest=digest, opened=opened, link=link)


def _file(root, row):
    name = row.get("file")
    require(isinstance(name, str) and Path(name).name == name and len(name) < 160, "unsafe evidence filename")
    data = (root / name).read_bytes()
    require(row.get("bytes") == len(data) and row.get("sha256") == sha256(data).hexdigest(), "evidence bytes differ: " + name)
    return data


def _bind_main(report, main, fixture_sha256):
    for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
        value = report.get(key)
        length = 40 if key == "commit" else 64
        require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{%d}" % length, value)
                and value == main.get(key), "draft/main proof identity differs: " + key)
    require(report["midi_sha256"] == fixture_sha256, "draft fixture differs from exact source fixture")


def verify(path, exe, commit):
    path = Path(path)
    receipt = path if path.name == "check.json" else path / SUBDIR / "check.json"
    root = receipt.parent
    report = parse_json(receipt.read_bytes())
    require(report.get("schema") == SCHEMA and report.get("commit") == commit
            and re.fullmatch(r"[0-9a-f]{40}", commit), "draft proof source/schema")
    require(report.get("passed") is True and report.get("main_window_bound") is True, "draft native route incomplete")
    require(report.get("exe_sha256") == sha256(Path(exe).read_bytes()).hexdigest(), "draft EXE differs")
    main = parse_json((root.parent / "window-check.json").read_bytes())
    _bind_main(report, main, sha256((ROOT / "rust/fixtures/neon-etude.mid").read_bytes()).hexdigest())
    for key in ("physical_input", "physical_sound", "physical_game", "narrator_manual"):
        require(report.get(key) is False, "draft unsupported hardware acceptance")
    require(report.get("clean_exits") == 4 and report.get("forced_exits") == 1
            and len(report.get("processes", [])) == 5, "draft process lifecycle differs")
    sources = report.get("source_files", [])
    require([r.get("file") for r in sources] == list(SOURCE_FILES), "draft source inventory")
    for row in sources:
        require(row.get("sha256") == sha256((ROOT / row["file"]).read_bytes()).hexdigest(), "draft reader/source mismatch: " + row["file"])
    files = report.get("files", [])
    require(len({row.get("file") for row in files}) == len(files), "duplicate retained draft evidence")
    data = {row["file"]: _file(root, row) for row in files}
    required = {"owned-input.mid", "crash-idle.pnversion", "crash-session.pns", "restored-draft.pianino",
                "close-draft.pnversion", "close-session.pns", "closed-restored.pianino", "conflicting-target.bin"}
    require(set(data) == required, "draft evidence file inventory")
    require(sha256(data["owned-input.mid"]).hexdigest() == report["midi_sha256"] == report.get("original_after_sha256"), "draft changed original MIDI")
    require(data["conflicting-target.bin"] == b"owned concurrent target", "conflicting target was overwritten")
    first = decode_version(data["crash-idle.pnversion"])
    last = decode_version(data["close-draft.pnversion"])
    require(first["reason"] == 1 and last["reason"] == 3, "draft crash/close reasons differ")
    require(loose(first["payload"])["text"] == RAW and loose(last["payload"])["text"] == RAW + "]", "draft raw text differs")
    for prefix, version, target in (("crash", first, "restored-draft.pianino"), ("close", last, "closed-restored.pianino")):
        pin = session_pin(data[prefix + "-session.pns"])
        require(pin == dict(digest=version["digest"], opened=None, link=None), "independent draft adopted another song")
        require(data[target] == version["payload"], "restore differs from exact captured payload")
    require(report.get("original_working_file_absent") is True
            and report.get("viewing_preserved_session") is True
            and report.get("viewing_preserved_versions") is True, "draft preview/cancel changed protected state")
    transcript = _file(root, report["transcript"])
    replies = [parse_json(line) for line in transcript.splitlines()]
    require(replies[0] == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "draft real UIA client missing")
    commands = report.get("commands", [])
    require(len(replies) == len(commands) + 1 and len(commands) <= 256, "draft transcript count/bound")
    for i, command in enumerate(commands, 1):
        raw = transcript.splitlines(keepends=True)[i]
        require(command.get("ordinal") == i and command.get("response_sha256") == sha256(raw).hexdigest()
                and command.get("response_bytes") == len(raw), "draft response/transcript mismatch")
        require(replies[i].get("ok") is True, "draft UIA command failed")
    require(report.get("client_exit") == 0, "draft UIA client did not exit cleanly")
    observations = report.get("observations", [])
    require([row.get("step") for row in observations] == list(STEPS), "draft observation coverage differs")
    observed = {}
    for row in observations:
        values = row.get("values", {})
        require(set(values) == {str(k) for k in METRICS} and all(type(v) is int for v in values.values()), "draft metric schema")
        require(values["0"] == 0 and values["43"] == 0, "recovery started playback")
        index = row.get("command")
        require(type(index) is int and 1 <= index <= len(commands)
                and commands[index - 1]["request"]["op"] == "snapshot", "draft observation not bound to UIA snapshot")
        nodes = tree(replies[index]["result"], row["pid"])
        observed[row["step"]] = (values, nodes)
    for step in ("draft_entered", "idle_checkpoint"):
        values, _ = observed[step]
        require((values["160"], values["175"], values["162"], values["165"]) == (1, 1, len(RAW.encode()), 0), "autosave marked raw text as saved")
    require(observed["idle_checkpoint"][0]["185"] >= 1 and observed["idle_checkpoint"][0]["186"] == 0, "idle checkpoint was not acknowledged")
    for step in ("crash_offer", "restore_cancelled", "snapshot_repaired", "close_offer"):
        values, nodes = observed[step]
        require(values["281"] == 1 and values["284"] == 1 and values["285"] == 0
                and nodes["session.draft"]["enabled"] is True, "valid draft recovery offer absent")
        require(nodes["session.draft-preview"]["name"] == "Текст: " + EXCERPT, "bounded Unicode excerpt differs")
        require("Отдельный текстовый черновик" in nodes["session.draft"]["help"], "draft type unavailable to UIA")
    require(observed["preview_cancelled"][0]["281"] == 0, "Cancel left preview open")
    require(observed["conflicting_target_refused"][0]["285"] == 1, "existing target not refused")
    bad_values, bad_nodes = observed["corrupt_snapshot_refused"]
    require(bad_values["285"] == 1 and bad_nodes["session.draft"]["enabled"] is False
            and "session.draft-preview" not in bad_nodes, "corrupt payload was offered as a valid preview")
    for step, expected in (("crash_restored", RAW), ("restored_restart", RAW), ("close_restored", RAW + "]")):
        values, _ = observed[step]
        require((values["160"], values["175"], values["162"], values["165"]) == (1, 1, len(expected.encode()), 1), "restored raw editor state differs")
    require(observed["restored_restart"][0]["164"] >= 0, "incomplete restored chord was not diagnosed")
    require(observed["edited_before_close"][0]["162"] == len((RAW + "]").encode())
            and observed["edited_before_close"][0]["165"] == 0, "second unsaved edit missing")
    captures = report.get("captures", [])
    require([row.get("file") for row in captures] == list(FRAMES), "draft screenshot coverage differs")
    for row, size in zip(captures, ((880, 520), (1024, 640), (880, 520), (880, 520))):
        raw = (root / row["file"]).read_bytes()
        require(row.get("sha256") == sha256(raw).hexdigest() and row.get("dpi") == 96
                and row.get("capture") == "WM_PRINTCLIENT/owned destination; exact submitted bytes", "draft frame identity")
        width, height, pixels = png_pixels(raw, size)
        require((width, height) == size == (row.get("width"), row.get("height"))
                and len(set(zip(pixels[0::3], pixels[1::3], pixels[2::3]))) >= 8, "draft blank or wrong-size frame")
    return dict(schema=SCHEMA, native_passed=True, observations=len(observations), commands=len(commands),
                clean_exits=4, forced_exits=1, screenshots=4, retained_files=len(data),
                raw_utf8_bytes=len(RAW.encode()), preview_chars=len(EXCERPT), physical_input=False,
                physical_sound=False, physical_game=False)


def self_test():
    from accessibility_versions_fixture import version_bytes
    raw = RAW.encode()
    payload = b"PNPROJ06TEXT" + struct.pack("<4I", 1, 0, 0, len(raw)) + bytes(32)
    payload += struct.pack("<3I", len(raw), len(raw), 0) + raw
    payload += sha256(payload).digest()
    require(loose(payload)["text"] == RAW, "reader fixture mismatch")
    require(decode_version(version_bytes(1, payload=payload, reason=1))["payload"] == payload, "version reader mismatch")
    pin = b"PNSTUD01\x02" + sha256(payload).digest()
    pin += sha256(pin).digest()
    require(session_pin(pin) == dict(digest=sha256(payload).hexdigest(), opened=None, link=None), "pin reader mismatch")
    failures = 0
    for candidate in (payload[:-1], payload + b"x", payload[:-1] + bytes([payload[-1] ^ 1])):
        try:
            loose(candidate)
        except (ValueError, UnicodeError, struct.error):
            failures += 1
    for candidate in (pin[:-1], pin + b"x", pin[:-1] + bytes([pin[-1] ^ 1])):
        try:
            session_pin(candidate)
        except (ValueError, UnicodeError, struct.error):
            failures += 1
    identity = dict(commit="a" * 40, exe_sha256="b" * 64, bank_sha256="c" * 64, midi_sha256="d" * 64)
    _bind_main(identity, identity, identity["midi_sha256"])
    for key in identity:
        changed = dict(identity, **{key: "e" * len(identity[key])})
        try:
            _bind_main(identity, changed, identity["midi_sha256"])
        except ValueError:
            failures += 1
    try:
        _bind_main(identity, identity, "f" * 64)
    except ValueError:
        failures += 1
    require(failures == 11, "negative reader controls did not fail")
    return dict(negative_controls=failures, raw_utf8_bytes=len(raw), preview_chars=len(EXCERPT))


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        print(json.dumps(self_test(), sort_keys=True))
    else:
        require(len(sys.argv) == 4, "usage: draft_recovery_receipt.py CHECK_OR_OUTPUT EXE COMMIT")
        print(json.dumps(verify(*sys.argv[1:]), sort_keys=True))
