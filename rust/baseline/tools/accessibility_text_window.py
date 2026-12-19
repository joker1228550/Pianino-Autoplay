#!/usr/bin/env python3
"""Real cross-process TextPattern proof over one isolated native editor.

UIA performs text reads, range navigation, selection and scrolling. Owned HWND
messages supply one character and Tab/Enter only; no system keyboard input.
"""
import argparse
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import queue
import re
import subprocess
import tempfile
import threading
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require
from accessibility_text_receipt import (DIAGNOSTIC_SCHEMA, FRAMES, METRICS, RAW, ROOT, SCHEMA, SOURCE_FILES, SUBDIR,
                                        fixture, units, verify)
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof


class TextClient(Client):
    def __init__(self, output, evidence):
        self.evidence = evidence
        self.path = output / "accessibility-client-transcript.jsonl"
        self.log = self.path.open("xb")
        self.errors = (output / "accessibility-client-stderr.txt").open("xb")
        self.lines = queue.Queue(maxsize=2)
        environment = os.environ.copy()
        environment["PIANINO_TEXT_DIAGNOSTIC_ONLY"] = "1" if evidence.get("diagnostic_only") is True else "0"
        self.process = subprocess.Popen(
            ["powershell.exe", "-NoLogo", "-NoProfile", "-NonInteractive", "-Mta",
             "-File", str(Path(__file__).with_name("accessibility_text_client.ps1"))],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.errors, env=environment)
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()
        try:
            ready = self.receive()
            require(ready == dict(ready=True, apartment="MTA", api="System.Windows.Automation"), "real MTA TextPattern client absent")
            self.evidence["client"] = ready
        except BaseException:
            self.cleanup()
            raise


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit, diagnostic_only=False):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "text proof output exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact text source commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.diagnostic_only = diagnostic_only
        self.evidence = dict(schema=DIAGNOSTIC_SCHEMA if diagnostic_only else SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(), bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(), main_window_bound=False, diagnostic_only=diagnostic_only,
            physical_input=False, physical_sound=False, physical_game=False, narrator_manual=False, shipped_managed_client=False,
            passed=False, clean_exits=0, processes=[], source_files=[], commands=[], observations=[], captures=[], files=[], keyboard=[])
        if diagnostic_only:
            self.evidence["native_acceptance"] = False
        else:
            main = parse_json((parent / "window-check.json").read_bytes())
            for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256"):
                require(main[key] == self.evidence[key], "main/text proof differs: " + key)
            self.evidence["main_window_bound"] = True
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            require(data == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT), "uncommitted text proof source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def capture(self, name):
        super().capture(name)
        self.evidence["captures"][-1]["command"] = len(self.evidence["commands"])

    def observe(self, step, expected, closed=False):
        self.wait(lambda: all(self.metric(k) == v for k, v in expected.items()), step, seconds=12, expected=expected)
        result = self.call(step, "snapshot" if closed else "text-state")
        values = {str(k): self.metric(k) for k in METRICS}
        require(values["0"] == values["43"] == 0, "text UIA started playback")
        self.evidence["observations"].append(dict(step=step, pid=self.process.pid,
            command=len(self.evidence["commands"]), values=values))
        return result["result"]

    def owned_key(self, kind, key):
        require(self.ui.find(self.process, MAIN_CLASS) == [self.hwnd], "text keyboard lost owned HWND")
        self.evidence["keyboard"].append(dict(kind=kind, pid=self.process.pid, hwnd=int(self.hwnd), key=key, physical=False))
        self.key(key)

    def enable(self, value):
        require(self.ui.find(self.process, MAIN_CLASS) == [self.hwnd], "text disabled test lost owned HWND")
        fn = self.ui.user.EnableWindow
        fn.restype, fn.argtypes = W.BOOL, (W.HWND, W.BOOL)
        fn(self.hwnd, value)
        require(bool(self.ui.enabled(self.hwnd)) is value, "owned window enable/disable failed")

    def run(self, work):
        self.work = work
        original = work / "owned-input.pianino"
        original.write_bytes(fixture())
        self.retain(original, original.name)
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), PIANINO_LIBRARY_DIR=str(work / "Music"),
                   PIANINO_RECOVERY_DIR=str(work / "Versions"), PIANINO_OFFLINE_METADATA="1",
                   PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"), PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(original)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "text editor startup", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous text window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(160) == self.metric(175) == 1, "independent text editor", 20)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(self.process.pid)
        self.client = TextClient(self.output, self.evidence)
        self.call("bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("text_bind", "text-bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.call("focus_initial", "focus", id="source.text")
        self.observe("initial", {162: len(RAW.encode()), 165: 1, 172: 0})
        self.capture(FRAMES[0])
        self.call("watch", "text-watch")
        self.owned_key("tab", 9)
        self.observe("keyboard_tab", {169: 0x1401})
        self.call("tab_tree", "snapshot")
        self.call("focus_search", "focus", id="source.text.search")
        self.owned_key("escape", 27)
        self.observe("search_escape", {169: 0, 171: 0})
        self.call("focus_again", "focus", id="source.text")
        self.call("document", "text-document", key="original")
        emoji = self.call("emoji", "text-find", source="original", key="emoji", text="😀", backwards=False, ignore_case=False)["result"]
        self.call("surrogate_short", "text-get", key="emoji", maximum=1)
        self.call("surrogate_pair", "text-get", key="emoji", maximum=2)
        self.call("clone", "text-clone", source="emoji", key="clone")
        self.call("clone_equal", "text-compare", key="emoji", other="clone")
        self.call("collapse_clone", "text-by-range", key="clone", endpoint=0, other="emoji", target=1)
        self.call("clone_different", "text-compare", key="emoji", other="clone")
        self.call("combining", "text-find", source="original", key="combining", text="\u0301", backwards=False, ignore_case=False)
        self.call("combining_character", "text-expand", key="combining", unit=0)
        self.call("backwards_case", "text-find", source="original", key="case", text="ЁЖ", backwards=True, ignore_case=True)
        self.call("move_character", "text-move", key="combining", unit=0, count=1)
        self.call("endpoint_character", "text-endpoint", key="clone", endpoint=1, unit=0, count=1)
        require(emoji["rectangles"], "visible emoji has no bounding rectangle")
        rect = emoji["rectangles"][0]
        self.call("point_emoji", "text-point", key="point", x=rect[0] + 1, y=rect[1] + 1)
        self.call("single_add_refused", "text-select", key="emoji", operation="add", allow_error=True)
        self.call("select_emoji", "text-select", key="emoji", operation="select")
        self.observe("selected_emoji", {167: 4, 172: units(RAW[:RAW.index("😀")]) + 2})
        self.capture(FRAMES[1])
        self.enable(False)
        try:
            self.observe("disabled", {167: 4, 165: 1})
            self.call("disabled_select", "text-select", key="emoji", operation="select", allow_error=True)
            self.call("disabled_scroll", "text-scroll", key="emoji", top=True, allow_error=True)
        finally:
            self.enable(True)
        self.ui.foreground(self.hwnd)
        self.call("focus_enabled", "focus", id="source.text")
        self.call("tail", "text-find", source="original", key="tail", text="[a", backwards=True, ignore_case=False)
        self.call("scroll_tail", "text-scroll", key="tail", top=True)
        self.observe("scrolled_tail", {167: 4, 165: 1})
        self.capture(FRAMES[2])
        self.call("collapse_tail", "text-by-range", key="tail", endpoint=0, other="tail", target=1)
        self.call("select_caret", "text-select", key="tail", operation="select")
        self.observe("caret_end", {172: units(RAW), 167: 0})
        self.evidence["keyboard"].append(dict(kind="type", pid=self.process.pid, hwnd=int(self.hwnd), unit=ord("]"), physical=False))
        self.ui.message(self.hwnd, 0x102, ord("]"), 1)
        self.observe("edited", {162: len((RAW + "]").encode()), 165: 0, 172: units(RAW + "]")})
        self.call("stale_after_edit", "text-stale", key="original")
        self.call("undo", "invoke", id="source.text.undo")
        self.observe("undo_restored", {162: len(RAW.encode()), 165: 1})
        self.call("stale_after_undo", "text-stale", key="original")
        self.call("restored_document", "text-document", key="restored")
        self.resize(1024, 640)
        self.call("scroll_restored", "text-scroll", key="restored", top=True)
        self.observe("wide", {165: 1, 168: 0})
        self.call("resize_retained", "text-read", key="restored")
        self.capture(FRAMES[3])
        def events_ready():
            result = self.call("events_wait", "text-events")["result"]
            return result["records"].count(20015) >= 2 and result["records"].count(20014) >= 2
        self.wait(events_ready, "text and selection events", seconds=5)
        self.call("events", "text-events")
        self.call("focus_back", "focus", id="source.text.back")
        self.owned_key("enter", 13)
        self.observe("closed", {160: 0}, closed=True)
        self.call("stale_after_close", "text-stale", key="restored")
        self.evidence["original_after_sha256"] = sha256(original.read_bytes()).hexdigest()
        require(original.read_bytes() == fixture(), "text route changed original file")
        self.client.finish()
        self.client = None
        self.close()
        self.evidence["passed"] = True

    def failure_state(self):
        result = dict(waiting_for=self.waiting_for, expected=self.expected,
                      child_exit_code=self.process.poll() if self.process else None,
                      diagnostic_only=self.diagnostic_only, native_acceptance=False,
                      main_window_bound=self.evidence["main_window_bound"])
        if self.client is not None:
            code = self.client.process.poll()
            result["client_pid"] = self.client.process.pid
            result["client_exit_code"] = code
            result["client_exit_code_hex"] = f"0x{code & 0xffffffff:08x}" if code is not None else None
        try:
            path = self.output / "accessibility-client-stderr.txt"
            if path.is_file():
                with path.open("rb") as stream:
                    size = stream.seek(0, os.SEEK_END)
                    stream.seek(max(0, size - 16384))
                    tail = stream.read(16384)
                result["client_stderr"] = dict(file=path.name, bytes=size, tail_bytes=len(tail),
                    truncated=size > len(tail), tail=tail.decode("utf-8", errors="replace"))
        except Exception as error:
            result["client_diagnostic_error"] = f"{type(error).__name__}: {error}"
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                result["values"] = {str(k): self.metric(k) for k in METRICS}
            except Exception as error:
                result["readback_error"] = str(error)
        return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--diagnostic-only", action="store_true",
                        help="isolated diagnosis; does not satisfy the packaged native gate")
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, args.diagnostic_only)
    with tempfile.TemporaryDirectory(prefix="pianino-text-uia-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            print("M1_ACCESSIBILITY_TEXT_FAILURE " + json.dumps(proof.evidence["failure_state"], ensure_ascii=False), flush=True)
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            if proof.client is not None:
                proof.client.cleanup()
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    summary = verify(proof.output / "check.json", proof.exe, args.commit, allow_diagnostic=args.diagnostic_only)
    prefix = "M1_ACCESSIBILITY_TEXT_DIAGNOSTIC " if args.diagnostic_only else "M1_ACCESSIBILITY_TEXT_PASS "
    print(prefix + json.dumps(summary, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
