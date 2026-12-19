#!/usr/bin/env python3
"""Focused native raw-draft recovery through owned windows and real UIA.

One test-owned process is terminated after its idle checkpoint is acknowledged.
The other four exit normally. No user profile, game, audio endpoint or global
keyboard is used; raw text enters only the owned editor through WM_CHAR.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require, tree
from accessibility_versions_fixture import decode_version
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_recovery_receipt import (EXCERPT, FRAMES, METRICS, RAW, ROOT, SCHEMA, SOURCE_FILES,
                                    SUBDIR, loose, session_pin, verify)


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "draft recovery output exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact source commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            physical_input=False, physical_sound=False, physical_game=False, narrator_manual=False,
            passed=False, main_window_bound=True, clean_exits=0, forced_exits=0,
            source_files=[], commands=[], observations=[], captures=[], files=[], processes=[], keyboard=[])
        main = parse_json((parent / "window-check.json").read_bytes())
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
            require(main[key] == self.evidence[key], f"main/draft proof {key} differs")
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT)
            require(data == pinned, f"uncommitted draft source: {name}")
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def launch(self, work, path, restore=None):
        self.work = work
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(work / "Versions"),
            PIANINO_OFFLINE_METADATA="1", PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        if restore is not None:
            env["PIANINO_RESTORE_PROJECT"] = str(restore)
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(path)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "draft window creation", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned draft window")
        self.hwnd = windows[0]
        if Path(path).read_bytes().startswith(b"PNPROJ06"):
            self.wait(lambda: self.metric(160) == 1 and self.metric(175) == 1, "restored editor startup", 20)
        else:
            self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690),
                      "document startup", 20)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(self.process.pid)
        self.client.call("bind_" + str(len(self.evidence["processes"])), "bind", hwnd=int(self.hwnd), pid=self.process.pid)

    def snapshot(self, label):
        response = self.client.call(label, "snapshot")
        return tree(response["result"], self.process.pid)

    def observe(self, step, expected, check=lambda nodes: True):
        nodes = None
        def matches():
            nonlocal nodes
            if not all(self.metric(key) == value for key, value in expected.items()):
                return False
            nodes = self.snapshot(step)
            return check(nodes)
        self.wait(matches, step, seconds=12, expected=expected)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == 0 and values["43"] == 0, "draft recovery started playback")
        self.evidence["observations"].append(dict(step=step, pid=self.process.pid,
            command=len(self.evidence["commands"]), values=values))
        return nodes

    def invoke(self, label, identity):
        self.client.call(label, "invoke", id=identity)

    def type_text(self, text):
        require(self.ui.find(self.process, MAIN_CLASS) == [self.hwnd], "text input escaped owned window")
        # WM_CHAR is UTF-16. Production Editor::char_unit handles surrogate pairs;
        # carriage returns use the ordinary platform newline normalization.
        data = text.replace("\n", "\r").encode("utf-16-le")
        self.evidence["keyboard"].append(dict(pid=self.process.pid, hwnd=int(self.hwnd),
            text_sha256=sha256(text.encode()).hexdigest(), utf16_units=len(data) // 2,
            message="WM_CHAR", physical=False))
        for (unit,) in struct.iter_unpack("<H", data):
            self.ui.message(self.hwnd, 0x102, unit, 1)

    def pin(self, reason=None, text=None):
        pin = session_pin((self.work / "Music/studio.pns").read_bytes())
        require(pin["link"] is None and pin["opened"] is None, "new draft adopted old library association")
        for path in sorted((self.work / "Versions").glob("*.pnversion"), reverse=True):
            row = decode_version(path.read_bytes())
            if row["digest"] == pin["digest"] and (reason is None or row["reason"] == reason):
                require(text is None or loose(row["payload"])["text"] == text, "pinned text differs")
                return path, row
        raise ValueError("session does not reference the expected protected draft")

    def protected(self):
        return {p.name: sha256(p.read_bytes()).hexdigest() for p in (self.work / "Versions").glob("*.pnversion")}

    def open_offer(self, label):
        self.invoke(label + "_music", "studio.music")
        self.wait(lambda: self.metric(190) == 1, "library for recovery")
        self.invoke(label + "_session", "library.action.session")
        self.wait(lambda: self.metric(281) == 1, "session recovery offer")

    def offer(self, nodes):
        return (nodes.get("session.draft", {}).get("enabled") is True
                and nodes.get("session.draft-preview", {}).get("name") == "Текст: " + EXCERPT)

    def retain(self, path, name):
        data = Path(path).read_bytes()
        require(not (self.output / name).exists(), "duplicate retained draft bytes")
        (self.output / name).write_bytes(data)
        self.evidence["files"].append(dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest()))

    def crash(self):
        require(self.process.poll() is None and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd],
                "crash target is not the owned live child")
        self.process.kill()
        self.process.wait(timeout=10)
        self.evidence["forced_exits"] += 1
        self.process, self.hwnd = None, None

    def run(self, work):
        (work / "Music").mkdir()
        (work / "Versions").mkdir()
        original = self.midi.read_bytes()
        source = work / "owned-input.mid"
        source.write_bytes(original)
        copy = work / "restored-draft.pianino"
        close_copy = work / "closed-restored.pianino"
        self.client = Client(self.output, self.evidence)
        self.launch(work, source)
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690), "initial document", 20)
        self.invoke("new_independent_draft", "studio.new")
        self.wait(lambda: self.metric(160) == 1 and self.metric(175) == 1, "new draft editor")
        self.type_text(RAW)
        self.observe("draft_entered", {160:1, 175:1, 162:len(RAW.encode()), 165:0})
        self.wait(lambda: self.metric(185) >= 1 and not self.metric(186), "idle draft saved", 8)
        pin_path, pinned = self.pin(1, RAW)
        self.observe("idle_checkpoint", {160:1, 175:1, 162:len(RAW.encode()), 165:0, 186:0})
        self.retain(pin_path, "crash-idle.pnversion")
        self.retain(work / "Music/studio.pns", "crash-session.pns")
        self.crash()

        # No restore target is supplied: the actual restore path must cancel.
        self.launch(work, source)
        self.open_offer("after_crash")
        session = (work / "Music/studio.pns").read_bytes()
        versions = self.protected()
        self.observe("crash_offer", {281:1, 284:1, 285:0}, self.offer)
        self.capture(FRAMES[0])
        self.resize(1024, 640)
        self.capture(FRAMES[1])
        self.resize()
        self.invoke("cancel_preview", "session.back")
        self.observe("preview_cancelled", {190:1, 281:0})
        self.invoke("reopen_preview", "library.action.session")
        self.wait(lambda: self.metric(281) == 1, "reopened draft preview")
        self.invoke("cancel_restore_picker", "session.draft")
        # Invoke is asynchronous, and cancellation deliberately has no changing
        # metric. Give the owned dispatcher a short quiet interval before taking
        # the stable snapshot and the protected on-disk inventory.
        time.sleep(.15)
        self.observe("restore_cancelled", {281:1, 284:1, 285:0}, self.offer)
        require(not copy.exists() and not source.with_suffix(".pianino").exists(), "cancel published a project")
        require((work / "Music/studio.pns").read_bytes() == session and self.protected() == versions,
                "viewing/cancelling changed session or history")
        self.evidence["viewing_preserved_session"] = True
        self.evidence["viewing_preserved_versions"] = True
        self.close()

        self.launch(work, source, copy)
        self.open_offer("restore_after_crash")
        copy.write_bytes(b"owned concurrent target")
        self.invoke("refuse_existing_target", "session.draft")
        self.observe("conflicting_target_refused", {281:1, 284:1, 285:1})
        self.retain(copy, "conflicting-target.bin")
        require(copy.read_bytes() == b"owned concurrent target", "existing target overwritten")
        copy.unlink()  # Only this proof removes its own unchanged sentinel.
        pin_path, pinned = self.pin(1, RAW)
        raw_version = pin_path.read_bytes()
        broken = raw_version[:-1] + bytes([raw_version[-1] ^ 1])
        try:
            pin_path.write_bytes(broken)
            self.invoke("show_corrupt_snapshot", "session.refresh")
            self.observe("corrupt_snapshot_refused", {281:1, 284:1, 285:1},
                         lambda nodes: nodes["session.draft"]["enabled"] is False
                         and "session.draft-preview" not in nodes)
            require(not copy.exists(), "corrupt snapshot published a project")
        finally:
            pin_path.write_bytes(raw_version)
        self.invoke("refresh_repaired_snapshot", "session.refresh")
        self.observe("snapshot_repaired", {281:1, 284:1, 285:0}, self.offer)
        self.invoke("restore_crash_draft", "session.draft")
        self.observe("crash_restored", {190:0, 160:1, 175:1, 162:len(RAW.encode()), 165:1})
        require(copy.read_bytes() == pinned["payload"], "restored copy differs from exact idle image")
        self.capture(FRAMES[2])
        self.retain(copy, "restored-draft.pianino")
        self.close()

        # Open the restored loose project, edit again, and close normally without
        # saving the working file. This must preserve another exact raw draft.
        self.launch(work, copy)
        self.observe("restored_restart", {160:1, 175:1, 162:len(RAW.encode()), 165:1})
        self.type_text("]")
        self.observe("edited_before_close", {160:1, 175:1, 162:len((RAW + "]").encode()), 165:0})
        self.close()
        pin_path, closed = self.pin(3, RAW + "]")
        self.retain(pin_path, "close-draft.pnversion")
        self.retain(work / "Music/studio.pns", "close-session.pns")
        require(copy.read_bytes() == pinned["payload"], "normal close overwrote the previous recovered draft")

        self.launch(work, source, close_copy)
        self.open_offer("after_normal_close")
        self.observe("close_offer", {281:1, 284:1, 285:0}, self.offer)
        self.capture(FRAMES[3])
        self.invoke("restore_close_draft", "session.draft")
        self.observe("close_restored", {190:0, 160:1, 175:1, 162:len((RAW + "]").encode()), 165:1})
        require(close_copy.read_bytes() == closed["payload"], "close recovery bytes differ")
        self.retain(close_copy, "closed-restored.pianino")
        self.close()
        require(source.read_bytes() == original and not source.with_suffix(".pianino").exists(), "recovery changed original")
        self.retain(source, "owned-input.mid")
        self.evidence["original_after_sha256"] = sha256(source.read_bytes()).hexdigest()
        self.evidence["original_working_file_absent"] = True
        self.client.finish()
        self.evidence["passed"] = True

    def failure_state(self):
        state = dict(step=self.waiting_for, expected={str(k): v for k, v in self.expected.items()},
                     child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state["values"] = {str(key): self.metric(key) for key in METRICS}
            except Exception as error:
                state["readback_error"] = str(error)
        return state


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-draft-recovery-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            print("M1_DRAFT_RECOVERY_FAILURE " + json.dumps(proof.evidence["failure_state"], ensure_ascii=False), flush=True)
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            if proof.client is not None:
                proof.client.cleanup()
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("M1_DRAFT_RECOVERY_PASS " + json.dumps(verify(proof.output / "check.json", proof.exe, args.commit), sort_keys=True))


if __name__ == "__main__":
    main()
