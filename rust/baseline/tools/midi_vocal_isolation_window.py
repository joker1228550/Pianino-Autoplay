#!/usr/bin/env python3
"""Actual owned Windows UIA proof of optional-vocal isolation.

Only two synthetic local profiles. CI never selects a game, opens an audio
endpoint, sends game input or repairs the damaged records.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import tempfile

from accessibility_window import Client
from browser_receipt import require
from browser_window import MAIN_CLASS
from manual_feedback_window import LONG_MIDI, Proof
from playback_repeat_receipt import MIDI_A, library_files


def inventory(root):
    if not root.exists():
        return {}
    result = {}
    for path in root.rglob("*"):
        require(not path.is_symlink(), "linked fixture")
        if path.is_file():
            raw = path.read_bytes()
            require(len(raw) <= 1024 * 1024, "unexpected fixture size")
            result[path.relative_to(root).as_posix()] = dict(bytes=len(raw), sha256=sha256(raw).hexdigest())
    return result


def run(exe, bank, output, commit):
    require(re.fullmatch(r"[0-9a-f]{40}", commit) and
            subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == commit,
            "exact source commit required")
    output.mkdir(parents=True, exist_ok=False)
    result = dict(commit=commit, exe_sha256=sha256(exe.read_bytes()).hexdigest(),
                  physical_game=False, physical_input=False, physical_audio=False,
                  passed=False, cases=[])
    try:
        for linked in (False, True):
            label = "linked-corrupt" if linked else "unlinked"
            target = output / label
            target.mkdir()
            with tempfile.TemporaryDirectory(prefix="pn-midi-isolation-") as tmp:
                work = Path(tmp)
                score = work / "standalone.mid"
                score.write_bytes(LONG_MIDI)
                music = work / "Music"
                root = music / "P09"
                if linked:
                    for name, raw in library_files().items():
                        dest = music / name
                        dest.parent.mkdir(parents=True, exist_ok=True)
                        dest.write_bytes(raw)
                    records = root / "vocals.v1"
                    records.mkdir(parents=True)
                    (root / "acapella.v1").write_bytes(b"owned-invalid-profile")
                    (records / f"{1:016x}-{sha256(MIDI_A).hexdigest()}.pnv").write_bytes(b"owned-invalid-binding")
                before = inventory(root)
                proof = Proof(exe, bank, score, target, commit, None)
                proof.evidence.update(commands=[], case=label, vocal_before=before)
                result["cases"].append(proof.evidence)
                client = None
                try:
                    profile = work / "LocalAppData/PianinoStudio/NeonPreview/desktop-settings.v1"
                    proof.launch(work, profile)
                    proof.ui.foreground(proof.hwnd)
                    client = Client(target, proof.evidence, startup_timeout=30)
                    client.call("bind", "bind", hwnd=int(proof.hwnd), pid=proof.process.pid)
                    if linked:
                        client.call("open-linked", "invoke", id="studio.compact.song.1")
                        proof.wait(lambda: proof.metric(286) == 1 and not proof.metric(690), "owned linked song")
                    else:
                        require(proof.metric(286) == 0, "standalone score unexpectedly linked")
                    client.call("game", "invoke", id="studio.game")
                    proof.expect_performance(100, 1, "game preparation opened")
                    proof.expect_performance(101, 1, "reviewed party ready")
                    client.call("settings", "invoke", id="game.acapella")
                    proof.expect_performance(129, 0, "optional vocal settings open")
                    for ident in ("attach", "save-track"):
                        node = client.call("blocked-" + ident, "node", id="p09." + ident)["result"]
                        require(node["enabled"] is False, "unavailable binding offered a write")
                        denied = client.call("refuse-" + ident, "invoke", id="p09." + ident, allow_error=True)
                        require(denied["ok"] is False, "unavailable binding invoked")
                    profile_node = client.call("profile", "node", id="p09.save-profile")["result"]
                    require(profile_node["enabled"] is (not linked), "corrupt profile offered a write")
                    if linked:
                        denied = client.call("refuse-profile", "invoke", id="p09.save-profile", allow_error=True)
                        require(denied["ok"] is False, "corrupt profile invoked")
                    proof.capture("isolated-settings.png")
                    client.call("live", "invoke", id="p09.live")
                    proof.expect_performance(129, 2, "independent performance chooser")
                    voice = client.call("voice-arm", "node", id="p09.arm")["result"]
                    notes = client.call("midi-arm", "node", id="p09.arm-midi")["result"]
                    require(not voice["enabled"] and notes["enabled"] and "окно" in notes["help"].lower(),
                            "MIDI-only authority incorrectly tied to vocal records")
                    denied = client.call("refuse-voice", "invoke", id="p09.arm", allow_error=True)
                    require(denied["ok"] is False, "invalid vocal session invoked")
                    proof.capture("isolated-performance.png")
                    client.call("midi-ci-guard", "invoke", id="p09.arm-midi")
                    proof.wait(lambda: "тестовом" in client.call(
                        "guard-status", "node", id="screen.status")["result"]["name"],
                        "native CI guard rejected game activation")
                    require(proof.performance_metric(141) == 0 and proof.performance_metric(153) == 0,
                            "CI activated game or selected a target")
                    client.finish()
                    client = None
                    proof.close()
                    after = inventory(root)
                    require(after == before, "opening MIDI-only rewrote vocal records")
                    proof.evidence.update(vocal_after=after, passed=True)
                finally:
                    if client is not None:
                        client.cleanup()
                    if proof.process is not None and proof.process.poll() is None:
                        if proof.ui.find(proof.process, MAIN_CLASS):
                            proof.process.terminate()
                        proof.process.wait(timeout=10)
                    (target / "check.json").write_text(
                        json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        result["passed"] = True
    finally:
        (output / "check.json").write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(dict(passed=True, cases=len(result["cases"]), physical=False)))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=Path)
    p.add_argument("bank", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("commit")
    a = p.parse_args()
    run(a.exe.resolve(strict=True), a.bank.resolve(strict=True), a.output.resolve(), a.commit)
