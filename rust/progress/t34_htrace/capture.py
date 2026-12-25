"""Trace the actual d780 client-replacement boundary; no T34 acceptance."""
import argparse
import json
from pathlib import Path
import re
import sys
import time

from binding import (EXE_SHA, PRODUCT, RUN, harness_binding, require, retained_binding,
                     sha, source_binding)
from controller import Controller, OwnedProcess, inventory, self_test
from failure import observe_failure
from stage_client import client_class

PHASES = ("warmup_3", "baseline_6", "before_client_exit", "after_client_exit",
          "new_client_ready", "owner_rebound", "panel_rebound", "settled_26",
          "settled_50", "after_final_exit")


def make_workload(repo):
    sys.path.insert(0, str(Path(repo) / "rust/baseline/tools"))
    from accessibility_window import Client as BaselineClient
    import diagnostic_export_window as ordinary
    from diagnostic_export_window import Proof, Panel, CLASS, IDS
    from diagnostic_handle_types import OwnedHandleTypes
    from portable_mixed_soak import Resources, resource_summary
    import recognition_window as native

    Client = client_class(BaselineClient, Path(repo) / "rust/baseline/tools")
    # Select only the Client dependency of the inherited ordinary launch in
    # this diagnostic process. The original source file stays byte-identical;
    # its launch/call behavior and all actual UIA commands remain unchanged.
    ordinary.Client = Client

    class TraceCycles(Proof):
        checkpoint_phases = PHASES

        def __init__(self, retained, output, cdb, arm, proof_commit, delays=None):
            self.command_limit = 256 if arm == "replace" else 8192
            super().__init__(retained / "bin/pianino-neon.exe", retained / "bin/piano.bin",
                             output, PRODUCT)
            self.cdb, self.arm, self.delays = cdb, arm, delays
            self.debug_target = self.debugger = None
            self.evidence.update(trace_schema="pianino.t34-htrace-arm.v2", trace_status="incomplete",
                                 proof_commit=proof_commit, arm=arm, checkpoints=[], cycles=[],
                                 diagnostic_only=True, full_T34_accepted=False,
                                 original_strict_run=RUN, root_cause_proven=False)

        def bounded(self):
            # The original strict runner remains 180/1200 seconds. Only this
            # separate instrumented diagnostic has debugger-command overhead.
            require(time.monotonic() - self.started < 600, "htrace arm exceeded diagnostic deadline")

        def detailed(self):
            self.owned()
            return dict(**self.resources.sample(), handle_types=self.types.sample(),
                        providers={key: self.host.metric(984 + i) for i, key in enumerate(
                            ("created", "dropped", "disconnected", "disconnect_failed",
                             "registry", "retired", "last_error"))})

        def checkpoint(self, phase, *, snapshot=False):
            self.bounded()
            require(phase == self.checkpoint_phases[len(self.evidence["checkpoints"])], "htrace checkpoint order")
            before = self.detailed()
            started = time.monotonic()
            frame = self.debugger.checkpoint(phase,
                       ["!htrace -snapshot" if snapshot else "!htrace -diff", "!handle 0 1"])
            # Studio is stopped only inside Controller. No SendMessage or UIA
            # operation is issued until the explicit Go command is written.
            self.debugger.resume()
            after = self.detailed()
            self.evidence["checkpoints"].append({"phase": phase,
                "before": before, "after": after, "frame": frame["file"],
                "frame_sha256": frame["sha256"], "pid": self.host.process.pid,
                "client_pid": self.client.process.pid if self.client else None,
                "elapsed_ms": round((time.monotonic() - started) * 1000)})
            self.save()

        def open_debugger(self):
            return Controller(self.cdb, self.debug_target, self.output / "debugger")

        def save(self):
            (self.output / "htrace-arm.json").write_text(
                json.dumps(self.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

        def transition(self):
            if self.arm == "replace":
                start = time.monotonic()
                self.client.finish()
                self.client = None
                exit_ms = round((time.monotonic() - start) * 1000)
            else:
                exit_ms = self.delays["exit_ms"]
                time.sleep(exit_ms / 1000)
            self.checkpoint("after_client_exit")
            if self.arm == "replace":
                start = time.monotonic()
                folder = self.output / "second-client"
                folder.mkdir()
                second = {"commands": []}
                self.evidence["second_client"] = second
                self.client = Client(folder, second, startup_timeout=45)
                ready_ms = round((time.monotonic() - start) * 1000)
            else:
                ready_ms = self.delays["ready_ms"]
                time.sleep(ready_ms / 1000)
            require(0 <= exit_ms <= 11000 and 0 <= ready_ms <= 46000,
                    "client transition diagnostic bound")
            self.evidence["transition"] = {"replaced": self.arm == "replace",
                                          "exit_ms": exit_ms, "ready_ms": ready_ms}
            self.checkpoint("new_client_ready")

        def reopen(self, index):
            self.call(f"owner_bind_{index}", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
            if index == 26:
                self.checkpoint("owner_rebound")
            self.call(f"find_{index}", "invoke", id="controls.find")
            self.wait(lambda: self.host.metric(133) == 1, "ordinary search focused")
            self.call(f"query_{index}", "set-value", id="controls.find", text="диагностика отчёт")
            self.wait(lambda: self.host.metric(133) == 1 and self.host.metric(135) == 1
                      and self.host.metric(137) == 8, "unique diagnostics search result")
            self.call(f"open_{index}", "invoke", id="controls.open-diagnostics")

            def locate():
                windows = self.ui.find(self.host.process, CLASS)
                if len(windows) == 1:
                    self.panel = Panel(self, windows[0])
                    return all(native.child(windows[0], ident) for ident in IDS)
                return False

            self.wait(locate, "ordinary diagnostics reopen")
            self.call(f"panel_bind_{index}", "bind-native-settings",
                      hwnd=int(self.panel.hwnd), pid=self.host.process.pid)
            if index == 26:
                self.checkpoint("panel_rebound")

        def run(self):
            try:
                self.launch()
                self.debug_target = OwnedProcess(self.host.process, self.exe)
                require(self.debug_target.image_sha256 == EXE_SHA, "owned retained EXE changed")
                self.resources = Resources(self.debug_target.handle)
                self.types = OwnedHandleTypes(self.debug_target.handle)
                self.evidence["before_attach"] = self.detailed()
                self.debugger = self.open_debugger()
                self.debugger.resume()
                self.evidence["after_attach"] = self.detailed()
                self.evidence["client_pids"] = [self.client.process.pid]
                origin = time.monotonic()
                for index in range(1, 51):
                    if index == 26:
                        self.transition()
                        if self.arm == "replace":
                            self.evidence["client_pids"].append(self.client.process.pid)
                    if index > 1:
                        self.reopen(index)
                    self.wait(lambda: int(self.panel.metric(2)) == 0, "idle diagnostics panel")
                    self.panel.geometry()
                    panel = self.panel.hwnd
                    require(panel != self.host.main and not self.ui.enabled(self.host.main),
                            "modal owner not disabled")
                    guarded = index % 10 == 0
                    if guarded:
                        self.ui.message(self.host.main, 0x10)
                        self.owned()
                        require(self.ui.is_window(panel) and not self.ui.enabled(self.host.main),
                                "disabled owner bypassed modal close guard")
                        self.ui.message(panel, 0x80f2, 0, 0)
                        self.owned()
                        require(self.ui.is_window(panel) and not self.ui.enabled(self.host.main),
                                "stale close token destroyed current dialog")
                    start = time.monotonic()
                    self.action(f"close_{index}", 114)
                    self.wait(lambda: not self.ui.is_window(panel) and bool(self.ui.enabled(self.host.main)),
                              "dialog destroyed and original owner re-enabled")
                    close_ms = round((time.monotonic() - start) * 1000)
                    require(self.client.process.poll() is None, "UIA client exited during cycles")
                    require(not self.ui.find(self.host.process, CLASS), "stale diagnostics panel")
                    time.sleep(.15)
                    sample = self.detailed()
                    self.evidence["cycles"].append(dict(index=index, pid=self.host.process.pid,
                        owner=int(self.host.main), panel=int(panel), owner_enabled=True,
                        panel_destroyed=True, guarded=guarded, client_pid=self.client.process.pid,
                        close_ms=close_ms, elapsed_ms=round((time.monotonic() - origin) * 1000), **sample))
                    with (self.output / "cycle-progress.jsonl").open("a", encoding="utf-8") as stream:
                        stream.write(json.dumps(self.evidence["cycles"][-1], allow_nan=False) + "\n")
                    if index == 3:
                        self.checkpoint("warmup_3", snapshot=True)
                    elif index == 6:
                        self.checkpoint("baseline_6")
                    elif index == 25:
                        self.checkpoint("before_client_exit")
                    elif index == 26:
                        self.checkpoint("settled_26")
                    elif index == 50:
                        self.checkpoint("settled_50")
                self.evidence["resources"] = resource_summary(self.evidence["cycles"])
                self.client.finish()
                self.client = None
                self.checkpoint("after_final_exit")
                self.debugger.finish()
                self.evidence["normal_detach"] = True
                self.host.close()
                self.evidence["process_exit"] = self.host.process.returncode
                require(self.evidence["process_exit"] == 0, "diagnostic Studio did not exit cleanly")
                self.evidence["trace_status"] = "complete"
                return self.evidence
            except BaseException as error:
                self.evidence["trace_status"] = "failed"
                self.evidence["trace_error"] = f"{type(error).__name__}: {error}"
                try:
                    observe_failure(self)
                except BaseException as observation_error:
                    self.evidence["failure_observation_error"] = (
                        f"{type(observation_error).__name__}: {observation_error}")[:1024]
                raise
            finally:
                def cleanup(label, operation):
                    try:
                        operation()
                    except BaseException as error:
                        self.evidence["cleanup_errors"].append(f"{label}: {type(error).__name__}: {error}")
                if self.debugger and not self.debugger.closed:
                    cleanup("debugger", self.debugger.abort)
                if self.client:
                    cleanup("UIA client", self.client.cleanup)
                if self.host:
                    self.evidence["studio_exit_before_cleanup"] = self.host.process.poll()
                    cleanup("Studio", self.host.abort)
                if self.handle:
                    cleanup("owner handle", lambda: self.ui.close_handle(self.handle))
                if self.debug_target:
                    cleanup("debug handle", self.debug_target.close)
                self.save()

    return TraceCycles


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("retained", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("proof_commit")
    args = parser.parse_args()
    require(re.fullmatch(r"[0-9a-f]{40}", args.proof_commit), "exact proof commit required")
    args.output.mkdir(parents=True, exist_ok=True)
    require(not (args.output / "result.json").exists(), "diagnostic output already used")
    result = {"schema": "pianino.t34-htrace.v2", "status": "incomplete",
              "proof_commit": args.proof_commit, "product_commit": PRODUCT,
              "diagnostic_only": True, "root_cause_proven": False,
              "full_T34_accepted": False, "strict_gate_unchanged": True,
              "build_performed": False, "installation_performed": False, "arms": []}
    exit_code = 1
    try:
        result["source"] = source_binding(args.repo)
        result["harness_manifest"] = harness_binding(args.repo)
        result["retained"] = retained_binding(args.retained)
        result["harness_files"] = {p.name: sha(p) for p in sorted(Path(__file__).parent.glob("*.py"))}
        cdb, debugger = inventory(args.output)
        result["debugger"] = debugger
        if cdb is None:
            result.update(status="unavailable", reason="native x64 CDB is not installed")
            exit_code = 2
        else:
            result["helper"] = self_test(cdb, args.output)
            Workload = make_workload(args.repo)
            delays = None
            for arm in ("replace", "reuse"):
                folder = args.output / arm
                folder.mkdir()
                value = Workload(args.retained, folder, cdb, arm, args.proof_commit, delays).run()
                if arm == "replace":
                    delays = {key: value["transition"][key] for key in ("exit_ms", "ready_ms")}
                result["arms"].append({"arm": arm,
                    "file": f"{arm}/diagnostic-export/htrace-arm.json",
                    "sha256": sha(folder / "diagnostic-export/htrace-arm.json"),
                    "status": value["trace_status"]})
            retained_binding(args.retained)
            result["status"] = "complete"
            exit_code = 0
    except BaseException as error:
        result.update(status="failed", error=f"{type(error).__name__}: {error}")
    finally:
        (args.output / "result.json").write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n",
                                                encoding="utf-8")
    print(json.dumps({key: result[key] for key in ("status", "product_commit", "proof_commit",
                                                  "root_cause_proven", "full_T34_accepted")}))
    raise SystemExit(exit_code)


if __name__ == "__main__":
    main()
