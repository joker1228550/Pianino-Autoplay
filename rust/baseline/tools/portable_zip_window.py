#!/usr/bin/env python3
"""Two owned Windows processes from the just-packaged Portable ZIP.

Usage: python -B portable_zip_window.py ZIP OUTPUT COMMIT
OUTPUT is a new evidence directory. No dependencies are copied into the
extraction; the isolated profile and ten-note synthetic MIDI are outside it.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from accessibility_receipt import require, tree
from accessibility_window import Client
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from portable_zip_receipt import (ROOT, SCHEMA, SIZE, CI, FLAGS, METRICS, SETTINGS_BYTES,
    contract, payload, digest, fixture_bytes, portable_input, zip_binding, inventory, fonts,
    geometry, glyph_contract, sources, verify, negative_controls)


class Proof(NativeProof):
    def __init__(self, archive, output, commit):
        self.archive = Path(archive).resolve(strict=True)
        self.portable = portable_input(self.archive, commit)
        self.output = Path(output).absolute()
        require(not self.output.exists() and ".." not in self.output.parts, "Portable proof output must be new")
        self.output.mkdir(parents=True)
        self.commit = commit
        self.ui, self.process, self.handle, self.hwnd, self.client = Win32(), None, None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, origin="delivered-portable-zip",
            glyph_measurement_origin="extracted-application-same-submitted-paint",
            portable=zip_binding(self.portable), fonts=fonts(self.portable.files),
            exe_sha256=digest(self.portable.files["Pianino_Studio.exe"]),
            bank_sha256=digest(self.portable.files["bank.bin"]), passed=False, cleanup_errors=[],
            clean_exits=0, processes=[], process_exits=[], commands=[], observations=[], captures=[],
            source_files=[], **dict.fromkeys(FLAGS, False))
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"],
            input="".join(f"{commit}:{name}\n" for name in names).encode(), cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted Portable proof source: " + name)
            size = int(header[2]); cursor = end + 1
            raw = stream[cursor:cursor + size]; cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "uncommitted Portable proof source: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        require(cursor == len(stream), "Portable source stream bound")

    @staticmethod
    def file_row(path):
        raw = path.read_bytes()
        return dict(file=path.name, bytes=len(raw), sha256=digest(raw))

    def extract(self, private):
        self.bundle, self.work = private / "bundle", private / "profile"
        self.bundle.mkdir(); self.work.mkdir()
        (self.bundle / "fonts").mkdir()
        for name in payload.payload_order(self.portable.files, self.portable.schema):
            with (self.bundle / name).open("xb") as stream:
                stream.write(self.portable.files[name])
        actual = payload.retained_files(self.bundle, self.portable.files, self.portable.schema)
        self.evidence["inventory_before"] = inventory(actual)
        self.exe, self.bank = self.bundle / "Pianino_Studio.exe", self.bundle / "bank.bin"
        self.midi = private / "fixture.mid"
        self.midi.write_bytes(fixture_bytes())
        retained = self.output / "fixture.mid"
        retained.write_bytes(self.midi.read_bytes())
        self.evidence["fixture"] = self.file_row(retained)
        self.settings = self.work / "LocalAppData/PianinoStudio/NeonPreview/appearance-settings.v1"
        require(not self.settings.exists(), "Portable own profile must begin empty")
        self.evidence["extraction"] = dict(private_root=str(private), bundle=str(self.bundle), profile=str(self.work),
            fixture=str(self.midi), new_private_directory=True,
            method="strict-inspect-then-create-new-known-members", copied_dependency_files=0)

    def deadline(self):
        require(time.monotonic() - self.started < 180, "Portable short native proof deadline")

    def wait(self, test, why, seconds=8, expected=None):
        self.deadline()
        super().wait(test, why, min(seconds, max(.01, 180 - (time.monotonic() - self.started))), expected)

    def owned(self):
        self.deadline()
        require(self.process is not None and self.process.poll() is None and self.handle and self.hwnd,
                "Portable owned process exited")
        pid = W.DWORD()
        require(self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and self.ui.process_id(self.handle) == self.process.pid and self.ui.is_window(self.hwnd),
                "Portable actual process/HWND identity changed")
        return pid.value

    def appearance(self, key):
        self.owned()
        return self.ui.message(self.hwnd, CI, key)

    def call(self, label, op, **args):
        self.owned()
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def launch(self, label, *, song=False):
        self.label = label
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        local, roaming = self.work / "LocalAppData", self.work / "Roaming"
        scratch = self.work / "Temp"
        scratch.mkdir(exist_ok=True)
        env.update(LOCALAPPDATA=str(local), APPDATA=str(roaming), TEMP=str(scratch), TMP=str(scratch),
            PIANINO_DESKTOP_PROFILE=str(self.work / "desktop-settings.v1"),
            PIANINO_LIBRARY_DIR=str(self.work / "Music"), PIANINO_RECOVERY_DIR=str(self.work / "Versions"),
            PIANINO_OFFLINE_METADATA="1", PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"),
            PIANINO_TEXT_LAYOUT=str(self.work / "text-layout.json"))
        args = [str(self.exe), "--ci", "--extended-keys", str(self.bank)] + ([str(self.midi)] if song else [])
        self.process = subprocess.Popen(args, cwd=self.bundle, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.handle = self.ui.open_process(0x00101000, False, self.process.pid)
        require(self.handle and self.ui.process_id(self.handle) == self.process.pid, "Portable retained process handle")
        size, buffer = W.DWORD(32768), C.create_unicode_buffer(32768)
        require(self.ui.process_image(self.handle, 0, buffer, C.byref(size)), "Portable actual executable path unavailable")
        image = Path(buffer.value).resolve(strict=True)
        require(image == self.exe.resolve(strict=True), "Portable launched another executable")
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "Portable main window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "Portable main window is ambiguous")
        self.hwnd = windows[0]
        if song:
            self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1
                      and self.metric(690) == 0 and self.metric(70) == 10, "Portable ten-note Studio", 25)
        else:
            self.wait(lambda: self.metric(315) == 1, "Portable empty Home", 15)
        require(self.appearance(0) == 1, "Portable read-only appearance protocol absent")
        self.resize(*SIZE)
        self.ui.foreground(self.hwnd)
        owner = self.owned()
        initial_scale = self.appearance(31)
        require(initial_scale == (125 if song else 100), "Portable persisted scale did not match actual startup")
        window_class = C.create_unicode_buffer(128)
        require(self.ui.class_name(self.hwnd, window_class, len(window_class)) and window_class.value == MAIN_CLASS,
                "Portable actual owned window class")
        self.evidence["processes"].append(dict(label=label, ci=True, pid=self.process.pid, hwnd=int(self.hwnd),
            window_pid=owner, process_handle_pid=self.ui.process_id(self.handle), window_class=window_class.value,
            image_path=str(image), image_sha256=digest(contract.bounded_file(image, 64 << 20)),
            identity_api="GetProcessId/QueryFullProcessImageNameW/GetWindowThreadProcessId",
            cwd=str(self.bundle), argv=args, local_app_data=str(local), roaming_app_data=str(roaming),
            initial_scale=initial_scale))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def snapshot(self, step, predicate):
        for attempt in range(SNAPSHOT_ATTEMPTS):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            nodes = tree(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and predicate(nodes):
                return nodes
            time.sleep(.025)
        raise ValueError("Portable visible state did not settle: " + step)

    def save_scale(self):
        self.snapshot("home_initial", lambda nodes: "home.controls" in nodes)
        require(not self.settings.exists() and self.appearance(31) == 100, "Portable initial profile is not empty/default")
        self.evidence["scale_change"] = dict(before=dict(file_exists=False, applied=100))
        self.call("scale_controls", "invoke", id="home.controls")
        self.snapshot("scale_controls", lambda nodes: "controls.find" in nodes)
        self.call("scale_find", "invoke", id="controls.find")
        self.snapshot("scale_find", lambda nodes: nodes.get("controls.find", {}).get("value") == "")
        self.call("scale_query", "set-value", id="controls.find", text="масштаб текст")
        self.snapshot("scale_query", lambda nodes: "controls.open-appearance" in nodes)
        self.call("scale_open", "invoke", id="controls.open-appearance")
        self.snapshot("scale_open", lambda nodes: "appearance.save" in nodes)
        self.call("scale_choose", "select", id="appearance.scale.125")
        self.snapshot("scale_chosen", lambda nodes: nodes.get("appearance.scales", {}).get("selection") == ["appearance.scale.125"])
        self.wait(lambda: self.appearance(34) == 125, "Portable actual scale draft")
        self.evidence["scale_change"]["draft"] = dict(command=len(self.evidence["commands"]),
            pid=self.process.pid, hwnd=int(self.hwnd), appearance={str(key): self.appearance(key) for key in (31, 34, 35, 36)})
        require(not self.settings.exists(), "Portable draft wrote settings before Save")
        self.call("scale_save", "invoke", id="appearance.save")
        self.snapshot("scale_saved", lambda nodes: "controls.cancel" in nodes and "appearance.save" not in nodes)
        self.call("scale_return", "invoke", id="controls.cancel")
        self.snapshot("scale_returned", lambda nodes: "home.controls" in nodes)
        self.wait(lambda: self.settings.exists() and contract.bounded_file(self.settings, 9) == SETTINGS_BYTES,
                  "Portable actual committed settings")
        retained = self.output / "appearance-settings.v1"
        retained.write_bytes(contract.bounded_file(self.settings, 9))
        self.evidence["saved_settings"] = self.file_row(retained)

    def observe(self, step, page):
        expected = {31: 125, 32: 125, 33: {"home": 1, "studio": 2, "source": 3}[page], 34: 0, 35: 0, 36: 0}
        self.wait(lambda: all(self.appearance(key) == value for key, value in expected.items()), step)
        key = {"home": "home.controls", "studio": "studio.play", "source": "source.notes"}[page]
        nodes = self.snapshot(step, lambda value: key in value)
        geometry(nodes, page, 125)
        row = dict(step=step, pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
            appearance={str(key): self.appearance(key) for key in expected},
            values={str(key): self.metric(key) for key in METRICS}, sound_open=self.sound(80),
            settings_sha256=digest(contract.bounded_file(self.settings, 9)))
        require(all(row["values"][str(key)] == 0 for key in (0, 43, 740, 741, 743, 744)) and row["sound_open"] == 0,
                "Portable unexpectedly activated playback/audio")
        layout = self.work / "text-layout.json"
        layout.unlink(missing_ok=True)
        self.capture(step + ".png")
        self.owned()
        capture = self.evidence["captures"][-1]
        capture.update(step=step, command=row["command"], pid=self.process.pid, hwnd=int(self.hwnd),
                       bytes=(self.output / capture["file"]).stat().st_size)
        raw = contract.bounded_file(layout, 256 << 10)
        retained = self.output / (step + ".layout.json")
        retained.write_bytes(raw)
        row["layout"] = dict(capture=capture["file"], **self.file_row(retained))
        glyph_contract(raw, nodes, page, 125)
        self.evidence["observations"].append(row)

    def close(self):
        self.owned()
        row = dict(label=self.label, pid=self.process.pid, hwnd=int(self.hwnd), code=0)
        super().close()
        require(self.ui.wait_process(self.handle, 0) == 0, "Portable retained process handle did not signal exit")
        require(self.ui.close_handle(self.handle), "Portable process handle could not close")
        self.handle = None
        self.evidence["process_exits"].append(row)

    def failure_state(self):
        value = dict(step=self.waiting_for, expected=self.expected, child_exit=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                value.update(pid=self.process.pid, hwnd=int(self.hwnd), values={str(key): self.metric(key) for key in METRICS})
            except Exception as error:
                value["readback_error"] = f"{type(error).__name__}: {error}"
        return value

    def run(self, private):
        self.extract(private)
        self.launch("home")
        self.save_scale()
        self.observe("home_125", "home")
        self.close()
        self.launch("document", song=True)
        self.observe("studio_125", "studio")
        self.call("source_open", "invoke", id="studio.source")
        self.observe("source_125", "source")
        self.close()
        actual = payload.retained_files(self.bundle, self.portable.files, self.portable.schema)
        self.evidence["inventory_after"] = inventory(actual)
        require(self.midi.read_bytes() == fixture_bytes(), "Portable changed its synthetic source")
        self.evidence["fixture_after_sha256"] = digest(self.midi.read_bytes())
        self.client.finish(); self.client = None
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("zip", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.zip, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-portable-zip-") as directory:
        try:
            proof.run(Path(directory).resolve(strict=True))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.client is not None:
                try: proof.client.cleanup()
                except Exception as error: proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try: proof.process.kill(); proof.process.wait(timeout=10)
                except Exception as error: proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
            if proof.handle is not None:
                try:
                    require(proof.ui.close_handle(proof.handle), "process handle cleanup failed")
                    proof.handle = None
                except Exception as error: proof.evidence["cleanup_errors"].append(f"handle: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    result = verify(proof.output, proof.archive, args.commit)
    result["negative_controls"] = negative_controls(proof.output, proof.archive, args.commit)
    (proof.output / "readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    main()
