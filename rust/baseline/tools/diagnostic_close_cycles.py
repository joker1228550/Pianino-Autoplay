#!/usr/bin/env python3
"""T34: fifty ordinary UIA reopen/close cycles on one owned Studio PID."""
import argparse
import json
from pathlib import Path
import time

from accessibility_receipt import require
from accessibility_window import Client
from diagnostic_export_window import Proof, Panel, CLASS, IDS
import recognition_window as native
from portable_mixed_soak import Resources, resource_summary
from diagnostic_cycle_receipt import verify
from diagnostic_handle_types import OwnedHandleTypes

class Cycles(Proof):
    def __init__(self, *args, steady=False, wake_metrics=False):
        super().__init__(*args)
        self.steady = steady
        self.wake_metrics = wake_metrics
        self.command_limit = 8192 if steady else 256
        self.count = 1000 if steady else 50

    def bounded(self):
        require(time.monotonic() - self.started < (1200 if self.steady else 180),
                "diagnostic cycle proof exceeded its explicit scenario deadline")

    def cycles(self):
        self.launch()
        resource_handle = self.ui.open_process(0x00101410, False, self.host.process.pid)
        require(resource_handle and self.ui.process_id(resource_handle) == self.host.process.pid,
                "owned resource handle unavailable")
        try:
            resources = Resources(resource_handle)
            handle_types = OwnedHandleTypes(resource_handle)
            self.evidence["cycle_schema"] = ("pianino.diagnostic-cycles.steady.v1"
                                             if self.steady else "pianino.diagnostic-cycles.v3")
            self.evidence["requested_cycles"] = self.count
            self.evidence["cycles"] = []
            def detailed():
                self.owned()
                return dict(**resources.sample(), handle_types=handle_types.sample(),
                    providers={key:self.host.metric(984+i) for i,key in enumerate(
                        ("created","dropped","disconnected","disconnect_failed","registry","retired","last_error"))})
            def flush_work():
                return {key:self.host.metric(1004+i) for i,key in enumerate(
                    ("idle", "deferred", "wake_only", "batch", "listener"))}
            def wake_work():
                def read():
                    return {key:self.host.metric(1020+i) for i,key in enumerate(
                        ("posted", "coalesced", "consumed", "failed", "outstanding"))}
                for _ in range(8):
                    before, after = read(), read()
                    if before == after and after["posted"] - after["consumed"] == after["outstanding"]:
                        return after
                    time.sleep(.025)
                raise ValueError("native wake counters did not reach a coherent observation")
            self.evidence["baseline"] = detailed()
            self.evidence["flush_work"] = {"before": flush_work()}
            if self.wake_metrics:
                self.evidence["wake_work"] = {"before": wake_work()}
            self.evidence["client_transition"] = {}
            active_evidence = self.evidence
            origin = time.monotonic()
            for index in range(1, self.count + 1):
                if not self.steady and index == 26:
                    # Preserve the client's 256-command bound without ever
                    # restarting the Studio process under measurement.
                    self.evidence["client_transition"]["before_exit"] = detailed()
                    self.client.finish()
                    self.client = None
                    self.evidence["client_transition"]["after_exit"] = detailed()
                    folder = self.output / "cycle-uia-2"
                    folder.mkdir()
                    active_evidence = dict(commands=[])
                    self.evidence["cycle_uia_second"] = active_evidence
                    self.client = Client(folder, active_evidence, startup_timeout=45)
                    self.evidence["client_transition"]["after_new_client"] = detailed()
                if index > 1:
                    self.call(f"owner_bind_{index}", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
                    # Selecting a settings destination intentionally leaves
                    # search focus; its previous result metric remains cached.
                    # Re-enter the ordinary search, exactly as a user would.
                    self.call(f"find_{index}", "invoke", id="controls.find")
                    self.wait(lambda: self.host.metric(133) == 1, "ordinary search focused")
                    self.call(f"query_{index}", "set-value", id="controls.find", text="диагностика отчёт")
                    self.wait(lambda: self.host.metric(133) == 1 and self.host.metric(135) == 1 and self.host.metric(137) == 8,
                              "unique diagnostics search result")
                    self.call(f"open_{index}", "invoke", id="controls.open-diagnostics")
                    def locate():
                        windows = self.ui.find(self.host.process, CLASS)
                        if len(windows) == 1:
                            self.panel = Panel(self, windows[0])
                            return all(native.child(windows[0], ident) for ident in IDS)
                        return False
                    self.wait(locate, "ordinary diagnostics reopen")
                    self.call(f"panel_bind_{index}", "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.host.process.pid)
                self.owned()
                self.wait(lambda: int(self.panel.metric(2)) == 0, "idle diagnostics panel")
                self.panel.geometry()
                panel = self.panel.hwnd
                require(panel != self.host.main and not self.ui.enabled(self.host.main), "modal owner not disabled")
                # The main HWND is deliberately disabled by the modal.
                # A direct close request to it must not kill Studio or
                # cancel this dialog. A stale deferred-close token must
                # also leave the exact current panel untouched.
                owner_guard = index % 10 == 0
                if owner_guard:
                    self.ui.message(self.host.main, 0x10)
                    self.owned()
                    require(self.ui.is_window(panel) and not self.ui.enabled(self.host.main),
                            "disabled owner bypassed its modal close guard")
                    self.ui.message(panel, 0x80f2, 0, 0)
                    self.owned()
                    require(self.ui.is_window(panel) and not self.ui.enabled(self.host.main),
                            "stale zero-generation close destroyed current dialog")
                start = time.monotonic()
                self.action(f"close_{index}", 114)
                self.wait(lambda: not self.ui.is_window(panel) and bool(self.ui.enabled(self.host.main)),
                          "dialog destroyed and original owner re-enabled")
                duration_ms = round((time.monotonic() - start) * 1000)
                self.owned()
                require(self.client.process.poll() is None, "actual UIA client exited during workload")
                require(not self.ui.find(self.host.process, CLASS), "stale diagnostics window after Close")
                # Sample always at the same settled no-panel state.
                time.sleep(.15)
                self.owned()
                sample = detailed()
                require(not self.ui.is_window(panel) and self.ui.enabled(self.host.main),
                        "owner/panel changed before measurement")
                self.evidence["cycles"].append(dict(index=index, pid=self.host.process.pid,
                    owner=int(self.host.main), panel=int(panel), owner_enabled=True, panel_destroyed=True,
                    owner_guard_checked=owner_guard, stale_close_checked=owner_guard,
                    close_ms=duration_ms, session=1 if self.steady or index <= 25 else 2,
                    client_pid=self.client.process.pid,
                    elapsed_ms=round((time.monotonic()-origin)*1000),
                    command=len(active_evidence["commands"]), **sample))
                # Preserve the actual progress if a long job fails later.
                with (self.output / "cycle-progress.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(self.evidence["cycles"][-1], allow_nan=False)+"\n")
            self.evidence["resources"] = resource_summary(self.evidence["cycles"])
            self.evidence["flush_work"]["after"] = flush_work()
            if self.wake_metrics:
                self.evidence["wake_work"]["after"] = wake_work()
            self.evidence["client_transition"]["before_final_exit"] = detailed()
            self.client.finish()
            self.client = None
            self.evidence["client_transition"]["after_final_exit"] = detailed()
            # Always finish cleanly and retain measurements, even when the
            # old strict resource threshold fails. Do not convert that
            # failure into a pass or terminate before final observation.
            self.host.close()
            self.evidence["process_exit"] = self.host.process.returncode
            require(self.evidence["process_exit"] == 0, "Studio clean exit failed")
            require(self.evidence["resources"]["private_growth_within_10_percent"] and
                    self.evidence["resources"]["handle_medians_not_increased"],
                    "T34 short repeated-close resource screen exceeded limits")
            self.evidence["passed"] = True
        finally:
            self.ui.close_handle(resource_handle)

    def run_cycles(self):
        try:
            self.cycles()
        except BaseException as error:
            self.evidence["passed"] = False
            self.evidence["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            if self.client:
                self.client.cleanup()
            if self.host:
                self.evidence["studio_exit_before_cleanup"] = self.host.process.poll()
                self.host.abort()
            if self.handle:
                self.ui.close_handle(self.handle)
            (self.output / "cycles.json").write_text(json.dumps(self.evidence, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
        return verify(self.output, self.evidence["commit"], self.exe, steady=self.steady)

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        p.add_argument(name)
    p.add_argument("--steady", action="store_true", help="1000 real cycles, one Studio and one UIA client")
    p.add_argument("--wake-metrics", action="store_true", help="verify actual owned wake accounting")
    args = p.parse_args()
    print(json.dumps(Cycles(args.exe, args.bank, args.output, args.commit,
                            steady=args.steady, wake_metrics=args.wake_metrics).run_cycles(), sort_keys=True))
