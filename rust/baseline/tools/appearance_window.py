#!/usr/bin/env python3
"""Small owned-window proof of actual system and synthetic forced colours.

Usage: python -B appearance_window.py EXE BANK OUTPUTDIR COMMIT
       python -B appearance_window.py EXE BANK OUTPUTDIR COMMIT --standalone
The parent window-check.json binds the EXE/bank. This proof creates its own
three-note MIDI and isolated profiles. SPI_GETHIGHCONTRAST/GetSysColor only
read Windows; the two fixture palettes affect one owned --ci app thread.
Standalone explicitly binds OUTPUTDIR/../inputs.json from draft_transfer_inputs
and reports main_window_bound=false. It cannot satisfy a Portable main gate.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_transfer_inputs import inventory as font_inventory
from appearance_receipt import (ROOT, SCHEMA, SUBDIR, CI, CONTROLS, DARK, LIGHT, NEON,
                                METRICS, FLAGS, fixture_bytes, frame_contract, geometry,
                                negative_controls, origin, sources, system_value, verify, view_identity)


class HighContrast(C.Structure):
    _fields_ = [("size", W.UINT), ("flags", W.DWORD), ("scheme", W.LPWSTR)]


class Proof(NativeProof):
    def __init__(self, exe, bank, output, commit, *, standalone=False):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        parent = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "appearance exact commit required")
        self.output = parent / SUBDIR
        self.output.mkdir()  # A previous proof is never merged or overwritten.
        self.midi = self.output / "appearance-fixture.mid"
        self.midi.write_bytes(fixture_bytes())
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            passed=False, cleanup_errors=[], clean_exits=0, process_exits=[], processes=[],
            source_files=[], commands=[], observations=[], captures=[], invalid_mode=[],
            main_window_bound=not standalone, origin="focused-inputs" if standalone else "main-window",
            text_scale_percent=100, **dict.fromkeys(FLAGS, False))
        self.evidence["fixture"] = self.file_row(self.midi)
        if standalone:
            raw = (parent.parent / "inputs.json").read_bytes()
            inputs = parse_json(raw)
            self.evidence["worker_sha256"] = sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
            require(font_inventory(self.exe.parent / "fonts") == inputs.get("fonts")
                    and sha256((self.exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
                        == inputs.get("loader_sha256"), "appearance prepared assets changed")
            retained = self.output / "focused-inputs.json"
            retained.write_bytes(raw)
            self.evidence["focused_inputs"] = self.file_row(retained)
        else:
            raw = (parent / "window-check.json").read_bytes()
            retained = self.output / "parent-window-check.json"
            retained.write_bytes(raw)
            self.evidence["parent_proof"] = self.file_row(retained)
        origin(self.output, self.evidence, self.exe, self.bank, commit)
        names = sources()
        request = "".join(f"{commit}:{name}\n" for name in names).encode("utf-8")
        stream = subprocess.check_output(["git", "cat-file", "--batch"], input=request, cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor)
            header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted appearance source: " + name)
            size = int(header[2]); cursor = end + 1
            raw = stream[cursor:cursor + size]; cursor += size + 1
            require(raw == (ROOT / name).read_bytes(), "uncommitted appearance source: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))
        require(cursor == len(stream), "appearance source stream bound")
        self.get_hc = self.ui.user.SystemParametersInfoW
        self.get_hc.argtypes = (W.UINT, W.UINT, C.c_void_p, W.UINT)
        self.get_hc.restype = W.BOOL
        self.get_color = self.ui.user.GetSysColor
        self.get_color.argtypes, self.get_color.restype = (C.c_int,), W.DWORD

    @staticmethod
    def file_row(path):
        raw = path.read_bytes()
        return dict(file=path.name, bytes=len(raw), sha256=sha256(raw).hexdigest())

    def system_read(self):
        value = HighContrast()
        value.size = C.sizeof(value)
        ok = bool(self.get_hc(0x42, value.size, C.byref(value), 0))
        def rgb(index):
            bgr = self.get_color(index)
            return ((bgr & 255) << 16) | (bgr & 0xff00) | ((bgr >> 16) & 255)
        observation = dict(api="SPI_GETHIGHCONTRAST/GetSysColor", query_ok=ok,
            flags=int(value.flags), high_contrast=bool(value.flags & 1),
            colors=[rgb(index) for index in (5, 8, 15, 18, 17, 13, 14)])
        system_value(observation)
        return observation

    def appearance(self, key, value=0):
        self.owned()
        return self.ui.message(self.hwnd, CI, key, value)

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd,
                "appearance process has exited")
        pid = W.DWORD()
        require(self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and self.ui.is_window(self.hwnd), "appearance window ownership changed")

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def key(self, *args):
        raise AssertionError("Appearance route must use the visible UIA action")

    def click(self, *args):
        raise AssertionError("Appearance route must use the visible UIA action")

    def launch(self, work, label, song=False, ci=True):
        self.work, self.label = work, label
        work.mkdir(parents=True)
        env = {key: value for key, value in os.environ.items()
               if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), APPDATA=str(work / "Roaming"),
                   PIANINO_DESKTOP_PROFILE=str(work / "desktop-settings.v1"),
                   PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(work / "Versions"),
                   PIANINO_OFFLINE_METADATA="1", PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
                   PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        args = [str(self.exe)] + (["--ci"] if ci else []) + ["--extended-keys", str(self.bank)]
        if song:
            args.append(str(self.midi))
        self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "appearance window creation", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned appearance window")
        self.hwnd = windows[0]
        if ci:
            if song:
                self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690),
                          "appearance synthetic document", 25)
            else:
                self.wait(lambda: self.metric(315) == 1, "appearance empty Home", 15)
            require(self.appearance(0) == 1, "appearance CI protocol missing")
        self.resize()
        self.ui.foreground(self.hwnd)
        self.owned()
        self.evidence["processes"].append(dict(label=label, ci=ci,
            pid=self.process.pid, hwnd=int(self.hwnd)))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def snapshot(self, step, page):
        for attempt in range(20):
            response = self.call(step + f"_snapshot_{attempt}", "snapshot")
            nodes = tree(response["result"], self.process.pid)
            if all(key in nodes for key in CONTROLS[page]):
                geometry(nodes, page)
                return nodes
            time.sleep(.025)
        raise ValueError("appearance visible surface did not settle: " + step)

    def palette_state(self):
        return dict(mode=self.appearance(2), colors=[self.appearance(k) for k in range(10, 17)])

    def cycle(self, page):
        baseline, first_frame, values_before = None, None, None
        system_before = self.evidence["system_before"]
        actual = system_before["colors"] if system_before["high_contrast"] else NEON
        for mode, number, palette in (("actual", 0, actual), ("dark", 1, DARK),
                                      ("light", 2, LIGHT), ("restored", 0, actual)):
            step = page + "_" + mode
            self.waiting_for = step
            applied = self.appearance(1, number)
            require(applied == 1, "appearance fixture mode refused: " + step)
            self.wait(lambda: self.appearance(2) == number, step)
            nodes = self.snapshot(step, page)
            observed = self.palette_state()
            require(observed == dict(mode=number, colors=palette), "appearance palette differs")
            system_now = self.system_read()
            require(system_now == system_before, "actual OS colours changed during fixture")
            app_system = dict(high_contrast=self.appearance(20),
                              colors=[self.appearance(k) for k in range(21, 28)])
            require(app_system == dict(high_contrast=int(system_before["high_contrast"]),
                                       colors=system_before["colors"]), "app/system query disagreement")
            values = {str(k): self.metric(k) for k in METRICS}
            require(values["0"] == values["43"] == 0, "appearance activated playback")
            identity = view_identity(nodes)
            if baseline is None:
                baseline, values_before = identity, values
            require(identity == baseline and values == values_before, "appearance changed page/document/UIA")
            command = len(self.evidence["commands"])
            row = dict(step=step, pid=self.process.pid, hwnd=int(self.hwnd), command=command,
                       values=values, system=system_now, app_system=app_system,
                       set_result=applied, high_contrast=self.appearance(3),
                       mode=observed["mode"], palette=observed["colors"])
            self.evidence["observations"].append(row)
            self.capture(step + ".png")
            capture = self.evidence["captures"][-1]
            path = self.output / capture["file"]
            capture.update(step=step, bytes=path.stat().st_size, command=command,
                           pid=self.process.pid, hwnd=int(self.hwnd))
            raw = path.read_bytes()
            frame_contract(raw, nodes, page, palette, bool(row["high_contrast"]))
            if mode == "actual":
                first_frame = raw
            elif mode == "restored":
                require(raw == first_frame, "appearance actual frame was not restored exactly")
        before = self.palette_state()
        refused = self.appearance(1, 3)
        after = self.palette_state()
        self.evidence["invalid_mode"].append(dict(surface=page, before=before, result=refused, after=after))
        require(refused == -1 and before == after, "appearance invalid mode was accepted")

    def close(self):
        self.owned()
        owner = dict(label=self.label, pid=self.process.pid, code=0)
        super().close()
        self.evidence["process_exits"].append(owner)

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected,
                     child_exit=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(pid=self.process.pid, hwnd=int(self.hwnd), palette=self.palette_state(),
                             values={str(k): self.metric(k) for k in METRICS})
            except Exception as error:
                state["readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def run(self, work):
        self.evidence["system_before"] = self.system_read()
        self.launch(work / "home", "home")
        self.cycle("home")
        self.close()
        self.launch(work / "document", "document", song=True)
        self.cycle("studio")
        self.call("open_source", "invoke", id="studio.source")
        self.wait(lambda: self.metric(30) == 1, "appearance Source open")
        self.cycle("source")
        self.close()
        # This ordinary empty process cannot use the CI presentation override.
        # No transport, audition, output setting or physical input is invoked.
        self.launch(work / "ordinary", "ordinary", ci=False)
        before = self.system_read()
        protocol = self.appearance(0)
        result = self.appearance(1, 1)
        self.snapshot("ordinary_guard", "home")
        self.evidence["ordinary_guard"] = dict(pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), protocol_result=protocol, fixture_result=result,
            system_before=before, system_after=self.system_read())
        require(protocol == result == 0, "ordinary process accepted CI fixture")
        self.close()
        self.evidence["system_after"] = self.system_read()
        require(self.evidence["system_after"] == self.evidence["system_before"],
                "appearance proof changed actual Windows colours")
        self.evidence["fixture_after_sha256"] = sha256(self.midi.read_bytes()).hexdigest()
        require(self.midi.read_bytes() == fixture_bytes(), "appearance changed MIDI bytes")
        created = list(work.rglob("appearance-settings.v1"))
        self.evidence["appearance_settings_created"] = bool(created)
        require(not created, "system colour observation wrote application preferences")
        self.client.finish()
        self.client = None
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--standalone", action="store_true")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, standalone=args.standalone)
    with tempfile.TemporaryDirectory(prefix="pianino-appearance-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.client is not None:
                try:
                    proof.client.cleanup()
                except Exception as error:
                    proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try:
                    proof.process.kill()
                    proof.process.wait(timeout=10)
                except Exception as error:
                    proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(
                json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    result = verify(proof.output, proof.exe, proof.bank, args.commit,
                    require_main_window=not args.standalone)
    result["negative_controls"] = negative_controls(proof.output, proof.exe, proof.bank, args.commit)
    (proof.output / "readback.json").write_text(
        json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
