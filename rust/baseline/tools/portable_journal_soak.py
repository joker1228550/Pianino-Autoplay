#!/usr/bin/env python3
"""Run the unchanged mixed workload inside one real native T24 journal session.

Uses only the exact retained Portable and the existing local ten-note exercise.
60s is a smoke check; --seconds 21000 requires retained producer admission.
No build, legacy M0, external music, physical output or acceptance promotion.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from accessibility_receipt import parse_json, require
from accessibility_window import Client
from diagnostic_export_receipt import CI, CLASS, IDS
from diagnostic_export_window import get_window
import recognition_window as native
from portable_mixed_soak import Soak, execute
from portable_journal_soak_receipt import (GITHUB_LONG_SECONDS, LIMITATIONS, MODES, SCHEMA,
    digest, fixture_bytes, identity, producer, profile, retain_partial_journal, row, source_binding, verify,
    write_report)


class JournalPanel(native.Window):
    """The existing native diagnostics controls in the already-owned process."""
    def __init__(self, proof, hwnd):
        self.proof, self.hwnd, self.process = proof, hwnd, proof.process
        self.layout_dpi, self.clicks = None, 0

    def metric(self, key):
        return self.message(self.hwnd, CI, key)


class JournalSoak(Soak):
    def __init__(self, archive, product, controller, expected_sha, output, seconds, admission):
        profile(seconds, product, controller); identity(expected_sha, 64)
        closure = source_binding(controller)
        admitted = None
        if seconds == GITHUB_LONG_SECONDS:
            require(admission is not None, "long journal run requires its published retained candidate")
            admitted = parse_json(admission.read_bytes())
            producer(admitted.get("producer"), product, controller, expected_sha)
            require(admitted.get("schema") == "pianino.journal-soak.admission.v1" and admitted.get("rebuilt") is False,
                    "retained candidate admission incomplete")
        else:
            require(admission is None, "smoke has no long-run admission")
        super().__init__(archive, product, expected_sha, output)
        require(admitted is None or admitted.get("portable") == self.evidence["portable"], "admission names another Portable")
        self.client, self.panel = None, None
        self.product, self.controller = product, controller
        self.limit = seconds + 300
        self.started = time.monotonic()
        self.evidence.update(journal_schema=SCHEMA, product_commit=product, controller_commit=controller,
            controller=closure, limitations=LIMITATIONS, logger_enabled=False, admission=admitted,
            journal_states=[], commands=[], journal_cli=[], journal_files=[], cleanup_errors=[])

    def run(self, private, seconds):
        try:
            super().run(private, seconds)
        except BaseException:
            self.evidence["passed"] = False
            # The base executor removes its private directory in finally. Stop
            # the writer and retain its original partial bytes before that
            # cleanup, including a failed start, UIA action or late resource gate.
            try:
                if self.process is not None and self.process.poll() is None:
                    self.process.kill()
                    self.process.wait(timeout=10)
            except Exception as error:
                self.evidence["cleanup_errors"].append(f"journal process cleanup: {type(error).__name__}: {error}")
            try:
                self.evidence["partial_journal"] = retain_partial_journal(
                    private / "profile/Diagnostics/runtime", self.output)
            except Exception as error:
                self.evidence["cleanup_errors"].append(f"partial journal retention: {type(error).__name__}: {error}")
            raise

    def configure(self, work):
        self.journal_root = work / "Diagnostics/runtime"
        self.journal_root.mkdir(parents=True)
        self.extra_environment["PIANINO_DIAGNOSTICS_DIR"] = str(self.journal_root)
        self.evidence["logger_enabled"] = True
        self.worker = self.exe.with_name("pianino-profile.exe")
        require(self.worker.read_bytes() == self.portable.files["pianino-profile.exe"], "journal companion differs from Portable")
        self.evidence["worker_sha256"] = digest(self.worker.read_bytes())
        raw = fixture_bytes()
        (self.output / "fixture.mid").write_bytes(raw)
        self.evidence["fixture"] = row("fixture.mid", raw)

    def owned(self):
        require(time.monotonic() - self.started < self.limit, "journal proof exceeded workload plus bounded overhead")
        require(self.process is not None and self.process.poll() is None and self.ui.is_window(self.hwnd)
                and self.ui.process_id(self.handle) == self.process.pid, "original journal process/window ended")
        pid = W.DWORD()
        require(self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid, "journal main window owner changed")

    def call(self, label, op, **args):
        self.owned()
        return self.client.call(label, op, **args)

    def snapshot(self, label, check):
        for attempt in range(20):
            reply = self.call(f"{label}-snapshot-{attempt}", "snapshot")
            nodes = reply["result"].get("nodes", [])
            require(reply["result"].get("process_id") == self.process.pid, "journal snapshot process changed")
            if check({node["automation_id"]: node for node in nodes}): return reply["result"]
            time.sleep(.025)
        raise ValueError("journal UIA state did not settle: " + label)

    def open_panel(self, phase):
        self.call(phase + "-main", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.snapshot(phase + "-studio", lambda nodes: nodes.get("workspace.controls", {}).get("enabled") is True)
        self.call(phase + "-controls", "invoke", id="workspace.controls")
        self.wait(lambda: self.metric(120) == 1, "ordinary controls page")
        self.call(phase + "-find", "invoke", id="controls.find")
        self.wait(lambda: self.metric(133) == 1, "ordinary settings search")
        self.call(phase + "-query", "set-value", id="controls.find", text="диагностика отчёт")
        self.wait(lambda: self.metric(135) == 1 and self.metric(137) == 8, "unique actual diagnostics result")
        self.snapshot(phase + "-search", lambda nodes: nodes.get("controls.open-diagnostics", {}).get("enabled") is True)
        self.call(phase + "-open", "invoke", id="controls.open-diagnostics")
        self.wait(lambda: len(self.ui.find(self.process, CLASS)) == 1, "owned native diagnostics")
        hwnd = self.ui.find(self.process, CLASS)[0]
        self.panel = JournalPanel(self, hwnd)
        require(get_window(hwnd, 4) == self.hwnd and not self.ui.enabled(self.hwnd)
                and all(native.child(hwnd, ident) for ident in IDS), "diagnostics owner/control inventory")
        self.call(phase + "-panel", "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))

    def observe_journal(self, stage, active):
        label = "Ручная запись идёт" if active else "Ручная запись не идёт"
        self.wait(lambda: self.panel.text(203).startswith(label + "\r\n")
                  or self.panel.text(203).startswith(label + "\n"), "durable journal acknowledgement: " + stage)
        result = self.snapshot(stage, lambda nodes: all(nodes.get(ident, {}).get("enabled") is enabled
                      for ident, enabled in (("118", not active), ("119", active), ("120", not active), ("114", True)))
                      and nodes.get("203", {}).get("name", "").replace("\r\n", "\n").startswith(label + "\n"))
        status = next(node["name"] for node in result["nodes"] if node["automation_id"] == "203")
        self.evidence["journal_states"].append(dict(stage=stage, pid=self.process.pid,
            owner=int(self.hwnd), hwnd=int(self.panel.hwnd), owner_enabled=bool(self.ui.enabled(self.hwnd)),
            command=len(self.evidence["commands"]), status=status))

    def close_panel(self, phase):
        hwnd = self.panel.hwnd
        self.call(phase + "-close", "invoke", id="114")
        self.wait(lambda: not self.ui.is_window(hwnd) and self.ui.enabled(self.hwnd), "diagnostics close returns same owner")
        self.panel = None
        self.call(phase + "-return", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        # K01 returns the exact search editor after a native settings visit.
        # Cancel now returns to assignments; CloseSearch leaves the editor.
        # A retained pre-K01 Portable has no CloseSearch provider at all.
        current = self.product == self.controller
        returned = self.snapshot(phase + "-controls-returned", lambda nodes:
            nodes.get("controls.find", {}).get("value") == "диагностика отчёт"
            and nodes.get("controls.search.close" if current or "controls.search.close" in nodes else "controls.cancel", {}).get("enabled") is True)
        ids = {node["automation_id"] for node in returned["nodes"]}
        close = "controls.search.close" if current or "controls.search.close" in ids else "controls.cancel"
        self.call(phase + "-close-search", "invoke", id=close)
        self.wait(lambda: self.metric(120) == 0, "explicit search close returns Studio")
        self.snapshot(phase + "-studio-returned", lambda nodes: nodes.get("workspace.controls", {}).get("enabled") is True)
        self.ui.foreground(self.hwnd)

    def begin_workload(self):
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.open_panel("begin")
        self.observe_journal("before", False)
        self.call("routes", "set-value", id="120", text="T24")
        self.call("manual-start", "invoke", id="118")
        self.observe_journal("active", True)
        self.close_panel("begin")

    def end_workload(self):
        self.open_panel("end")
        self.observe_journal("running", True)
        self.call("manual-stop", "invoke", id="119")
        self.observe_journal("stopped", False)
        self.close_panel("end")
        self.client.finish(); self.client = None

    def cli(self, label, args):
        require(time.monotonic() - self.started < self.limit, "journal export overhead exceeded")
        result = subprocess.run([str(self.worker), *map(str, args)], capture_output=True, timeout=30)
        require(len(result.stdout) <= 256 << 10 and len(result.stderr) <= 256 << 10, "journal companion output bound")
        record = dict(label=label, args=list(map(str, args)), exit_code=result.returncode)
        for key, raw in (("stdout", result.stdout), ("stderr", result.stderr)):
            name = "journal-" + label + "." + key
            (self.output / name).write_bytes(raw); record[key] = row(name, raw)
        self.evidence["journal_cli"].append(record)
        require(result.returncode == 0, "actual journal companion " + label + " failed")
        return result.stdout.decode("utf-8")

    def finish_workload(self):
        # Called only after the existing ordinary WM_CLOSE and real clean exit.
        logs = sorted(self.journal_root.glob("*.pndiag"))
        resources = sorted(self.journal_root.glob("*.pnresource"))
        require(1 <= len(logs) <= 8 and len(resources) == 1, "actual journal/resource files absent")
        retained = self.output / "journal"
        retained.mkdir()
        for path in logs:
            name = "journal/" + path.name
            raw = path.read_bytes(); (self.output / name).write_bytes(raw)
            self.evidence["journal_files"].append(row(name, raw))
        path = resources[0]
        name, raw = "journal/" + path.name, path.read_bytes()
        (self.output / name).write_bytes(raw)
        self.evidence["journal_resource"] = row(name, raw)
        self.evidence["fixture_after_sha256"] = digest(self.midi.read_bytes())
        # Export the same raw files through the shipped companion. Copying to a
        # private selected profile does not rewrite or fabricate journal bytes.
        profile_root = self.output / "journal-profile"
        runtime = profile_root / "Diagnostics/runtime"
        runtime.mkdir(parents=True); (profile_root / "Music").mkdir()
        for path in retained.iterdir(): shutil.copyfile(path, runtime / path.name)
        args = [profile_root, "system,queue,runtime,p09,storage", "-", "-"]
        planned = self.cli("plan", ["--plan-diagnostics", *args])
        matches = re.findall(r"^plan.sha256=([0-9a-f]{64})$", planned, re.M)
        require(len(matches) == 1, "actual journal export plan fingerprint")
        target = self.output / "journal-export"
        self.cli("export", ["--export-diagnostics", *args, matches[0], target])
        marker = (target / "diagnostics.manifest").read_bytes()
        self.cli("check", ["--check-diagnostics", target, digest(marker)])
        self.evidence["journal_export"] = row("journal-export/diagnostics.zip", (target / "diagnostics.zip").read_bytes())
        self.evidence["journal_manifest"] = row("journal-export/diagnostics.manifest", marker)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--product-commit", required=True)
    parser.add_argument("--controller-commit", required=True)
    parser.add_argument("--portable-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--seconds", type=int, choices=MODES, required=True)
    parser.add_argument("--admission", type=Path)
    args = parser.parse_args()
    proof = JournalSoak(args.archive, args.product_commit, args.controller_commit,
                        args.portable_sha256, args.output, args.seconds, args.admission)
    failure = None
    try:
        execute(proof, args.seconds)
        value = verify(args.archive, args.output, args.product_commit, args.controller_commit,
                       args.seconds, args.portable_sha256, args.admission)
        write_report(args.output / "readback-native.json", value)
    except BaseException as error:
        failure = error
        proof.evidence["passed"] = False
        proof.evidence.setdefault("failure", f"{type(error).__name__}: {error}")
        raise
    finally:
        if proof.client is not None:
            try:
                proof.client.cleanup()
            except Exception as error:
                proof.evidence["cleanup_errors"].append(f"UIA cleanup: {type(error).__name__}: {error}")
        # Preserve the original failure if a later cleanup/write also fails.
        try:
            (proof.output / "result.json").write_text(json.dumps(proof.evidence, indent=2, allow_nan=False) + "\n", encoding="utf-8")
        except Exception as error:
            if failure is None: raise
            print(f"Failed to retain result after original error: {type(error).__name__}: {error}", file=sys.stderr)


if __name__ == "__main__":
    main()
