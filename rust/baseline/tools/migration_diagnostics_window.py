#!/usr/bin/env python3
"""Three synthetic legacy objects -> actual blocked-plan details and paging.

No active user profile, playback, inference or full playlist is used. The
production companion is independently observed and then invoked by the GUI.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from import_ui_barrier import after_invoke
from appearance_receipt import origin
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_transfer_inputs import inventory as font_inventory
from migration_diagnostics_receipt import (ROOT, SCHEMA, SUBDIR, FLAGS, METRICS, FRAMES,
    decode_plan, digest, fixture_files, geometry, inventory, sources, status_contract,
    verify, negative_controls)


class Proof(NativeProof):
    def __init__(self, exe, bank, output, commit):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        self.worker = self.exe.with_name("pianino-profile.exe").resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "migration exact source commit")
        parent = Path(output).resolve(strict=True); self.output = parent / SUBDIR
        self.output.mkdir()
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.started, self.waiting_for, self.expected = time.monotonic(), "initialization", {}
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, clean_exits=0,
            main_window_bound=False, origin="focused-inputs", cleanup_errors=[],
            exe_sha256=digest(self.exe.read_bytes()), worker_sha256=digest(self.worker.read_bytes()),
            bank_sha256=digest(self.bank.read_bytes()), commands=[], observations=[], captures=[],
            keyboard=[], source_files=[], **dict.fromkeys(FLAGS, False))
        raw = (parent.parent / "inputs.json").read_bytes(); inputs = parse_json(raw)
        self.retain(raw, "focused-inputs.json"); self.evidence["focused_inputs"] = self.file_row("focused-inputs.json")
        require(font_inventory(self.exe.parent / "fonts") == inputs.get("fonts") and
                digest((self.exe.parent / "WebView2Loader.dll").read_bytes()) == inputs.get("loader_sha256"),
                "migration focused assets differ")
        origin(self.output, self.evidence, self.exe, self.bank, commit)
        names = sources(); request = "".join(f"{commit}:{name}\n" for name in names).encode()
        stream = subprocess.check_output(["git", "cat-file", "--batch"], input=request, cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor); header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted migration source: " + name)
            size = int(header[2]); cursor = end + 1; raw = stream[cursor:cursor+size]; cursor += size+1
            require(raw == (ROOT/name).read_bytes(), "migration source differs from commit: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(raw), sha256=digest(raw)))
        require(cursor == len(stream), "migration bounded source stream")

    def file_row(self, name):
        raw = (self.output/name).read_bytes()
        return dict(file=name, bytes=len(raw), sha256=digest(raw))

    def retain(self, raw, name):
        target = self.output / name; require(not target.exists(), "migration duplicate evidence")
        target.write_bytes(raw)

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def invoke(self, label, identity):
        self.call(label, "invoke", id=identity)

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd, "migration Studio exited")
        pid = W.DWORD()
        require(self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and self.ui.is_window(self.hwnd), "migration owned HWND differs")

    def launch(self, work):
        self.work = work
        self.source = work / "OldApp"; self.source.mkdir()
        for name, raw in fixture_files().items():
            path = self.source / name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(raw)
        self.destination = work / "Destination"; self.destination.mkdir()
        local = work / "LocalAppData"; local.mkdir()
        target = work / "DetachedTarget"
        shutil.copytree(self.source, self.output / "before")
        self.evidence["source_before"] = inventory(self.source)
        env = {k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(local), APPDATA=str(work / "Roaming"),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(work / "Versions"),
            PIANINO_DESKTOP_PROFILE=str(work / "desktop-settings.v1"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_OLD_APP=str(self.source), PIANINO_STAGING=str(self.destination),
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"), PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        self.waiting_for = "independent rejected production plan"
        stdout, stderr = self.output / "plan.stdout.log", self.output / "plan.stderr.log"
        started = time.monotonic()
        with stdout.open("xb") as out, stderr.open("xb") as err:
            argv = [str(self.worker), str(self.source), str(local), "--plan", str(target)]
            child = subprocess.Popen(argv, cwd=self.exe.parent, env=env, stdout=out, stderr=err)
            try: code = child.wait(timeout=30)
            except BaseException:
                child.kill(); child.wait(timeout=5); raise
        self.evidence["cli"] = dict(pid=child.pid, exit_code=code, argv=argv, mode="--plan",
            duration_ms=round((time.monotonic()-started)*1000), worker_sha256=self.evidence["worker_sha256"],
            stdout=self.file_row(stdout.name), stderr=self.file_row(stderr.name))
        decode_plan(stdout.read_bytes(), code)
        require(stderr.read_bytes() == b"" and not target.exists(), "migration preview wrote target or stderr")
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank)],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "migration Studio creation", 25)
        windows = self.ui.find(self.process, MAIN_CLASS); require(len(windows) == 1, "migration ambiguous Studio")
        self.hwnd = windows[0]; self.wait(lambda: self.metric(315) == 1, "migration empty home", 25)
        self.resize(); self.ui.foreground(self.hwnd); self.owned()
        handle = self.ui.open_process(0x1000, False, self.process.pid)
        require(handle, "migration cannot inspect owned process image")
        try:
            name, size = C.create_unicode_buffer(32768), W.DWORD(32768)
            require(self.ui.process_image(handle, 0, name, C.byref(size))
                    and Path(name.value).resolve() == self.exe, "migration actual process image differs")
            image_sha = digest(Path(name.value).read_bytes())
        finally: self.ui.close_handle(handle)
        self.evidence["process"] = dict(pid=self.process.pid, hwnd=int(self.hwnd), ci=True, image_sha256=image_sha)
        self.waiting_for = "UIA client bootstrap"
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.call("home_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def observe(self, step, page=None):
        if step not in ("home", "selected"):
            self.wait(lambda: self.metric(852) == 0 and self.metric(855) == 1, "migration rejected worker completion", 25)
        self.owned()
        for attempt in range(20):
            # UIA FindAll may contain a provider retired during this
            # read-only walk. Never retry an action or stale retained
            # handle; record every failed snapshot and demand a fresh one.
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is not True:
                require(attempt < 19 and response.get("error") ==
                        "System.Windows.Automation.ElementNotAvailableException"
                        and response.get("hresult") == -2147220991,
                        "migration snapshot failed: " + str(response))
                self.owned()
                time.sleep(.025)
                continue
            nodes = tree(response["result"], self.process.pid)
            try:
                geometry(nodes)
                if step == "home": require("home.import" in nodes, "home not published")
                elif step == "selected": require(nodes.get("import.proceed", {}).get("enabled"), "selected folders not published")
                else: status_contract(nodes, page)
                break
            except ValueError:
                if attempt == 19: raise
                time.sleep(.025)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == 0, "migration activated music")
        row = dict(step=step, command=len(self.evidence["commands"]), pid=self.process.pid,
                   hwnd=int(self.hwnd), values=values)
        self.evidence["observations"].append(row)
        if step in FRAMES:
            self.capture(step + ".png")
            self.evidence["captures"][-1].update(step=step, command=row["command"], pid=row["pid"],
                hwnd=row["hwnd"], bytes=(self.output/(step+".png")).stat().st_size)
        return nodes

    def owned_key(self, label, key):
        self.owned(); self.key(key)
        self.evidence["keyboard"].append(dict(label=label, key=key, pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False))

    def run(self, work):
        self.launch(work); self.observe("home")
        self.invoke("open_import", "home.import")
        self.wait(lambda: self.metric(850) == 1, "migration import page")
        after_invoke(self,"select_source","import.source","folder","OldApp")
        after_invoke(self,"select_destination","import.destination","folder","Destination")
        self.observe("selected")
        self.call("retain_plan_action", "keep", id="import.proceed", key="old-plan")
        self.invoke("check_plan", "import.proceed"); self.observe("blocked")
        reply = self.call("stale_plan_action", "retained", key="old-plan", allow_error=True)
        require(reply.get("ok") is False and reply.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "migration stale plan action was accepted")
        self.invoke("open_details", "import.diagnostics.open"); self.observe("page1", 0)
        reply = self.call("disabled_previous", "invoke", id="import.diagnostics.previous_page", allow_error=True)
        require(reply.get("ok") is False and reply.get("error") == "System.Windows.Automation.ElementNotEnabledException",
                "migration disabled previous page was accepted")
        self.invoke("next_page", "import.diagnostics.next_page"); self.observe("page2", 1)
        self.owned_key("page_up", 33); self.observe("key_previous", 0)
        self.owned_key("page_down", 34); self.observe("key_next", 1)
        self.invoke("back_to_plan", "import.back"); self.observe("returned")
        require(inventory(self.source) == self.evidence["source_before"], "migration source changed")
        shutil.copytree(self.source, self.output / "after")
        self.evidence["source_after"] = inventory(self.source)
        self.evidence["destination_files"] = sorted(p.relative_to(self.destination).as_posix() for p in self.destination.rglob("*"))
        self.evidence["candidate_created"] = bool(self.evidence["destination_files"])
        require(not self.evidence["candidate_created"], "migration rejected route created a copy")
        self.client.finish(); pid = self.process.pid
        self.close(); self.evidence["process_exit"] = dict(pid=pid, code=0)
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"): parser.add_argument(name)
    args = parser.parse_args(); proof = Proof(args.exe, args.bank, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-migration-") as directory:
        try: proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state(); raise
        finally:
            if proof.client is not None:
                try: proof.client.cleanup()
                except Exception as error: proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try: proof.process.kill(); proof.process.wait(timeout=10)
                except Exception as error: proof.evidence["cleanup_errors"].append(f"Studio: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"] = round((time.monotonic()-proof.started)*1000)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    result = verify(proof.output, proof.exe, proof.bank, args.commit)
    result["negative_controls"] = negative_controls(proof.output, proof.exe, proof.bank, args.commit)
    (proof.output / "readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__": main()
