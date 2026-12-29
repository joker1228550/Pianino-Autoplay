#!/usr/bin/env python3
"""Diagnostic: four UIA client lifetimes on one exact C33 Studio; measured cooldown each Quit. Not T34 acceptance."""
import argparse
import json
from pathlib import Path
import time

from accessibility_receipt import require
from accessibility_window import Client
from diagnostic_export_window import Proof, Panel, CLASS, IDS
from diagnostic_search import find_diagnostics
import recognition_window as native
from portable_mixed_soak import Resources, resource_summary
from diagnostic_cycle_receipt import verify
from diagnostic_handle_types import OwnedHandleTypes

class MultiClient(Proof):
    def __init__(self, *args):
        super().__init__(*args)
        self.steady = False
        self.command_limit = 256
        self.count = 100
        self.evidence["diagnostic_only"] = True
        self.evidence["strict_T34_accepted"] = False

    def bounded(self):
        require(time.monotonic() - self.started < 600,
                "diagnostic cycle proof exceeded its explicit scenario deadline")

    def observe_resources(self, phase, index, sample):
        """Optional read-only diagnostic hook; ordinary strict runs do nothing."""

    def cycles(self):
        self.launch()
        resource_handle = self.ui.open_process(0x00101410, False, self.host.process.pid)
        require(resource_handle and self.ui.process_id(resource_handle) == self.host.process.pid,
                "owned resource handle unavailable")
        try:
            resources = Resources(resource_handle)
            handle_types = OwnedHandleTypes(resource_handle)
            self.evidence["cycle_schema"] = "pianino.diagnostic-multiclient-cooldown.v1"
            self.evidence["requested_cycles"] = self.count
            self.evidence["cycles"] = []
            def detailed(phase, index):
                self.owned()
                sample = dict(**resources.sample(), handle_types=handle_types.sample(),
                    providers={key:self.host.metric(984+i) for i,key in enumerate(
                        ("created","dropped","disconnected","disconnect_failed","registry","retired","last_error"))})
                self.observe_resources(phase, index, sample)
                return sample
            def flush_work():
                return {key:self.host.metric(1004+i) for i,key in enumerate(
                    ("idle", "deferred", "wake_only", "batch", "listener"))}
            self.evidence["baseline"] = detailed("baseline", 0)
            self.evidence["flush_work"] = {"before": flush_work()}
            self.evidence["client_transition"] = {}
            self.evidence["additional_clients"] = []
            def cooldown(label,index):
                assert self.client is None
                start=time.monotonic()
                samples=[]
                for target in (0,10,30,60):
                    time.sleep(max(0,start+target-time.monotonic()))
                    samples.append(dict(target_seconds=target,actual_ms=round((time.monotonic()-start)*1000),**detailed(label,index)))
                return samples
            active_evidence = self.evidence
            origin = time.monotonic()
            for index in range(1, self.count + 1):
                if index in (26,51,76):
                    epoch=(index-1)//25
                    transition={}
                    self.evidence["client_transition"][str(epoch)]=transition
                    transition["before_exit"]=detailed("before_exit",index-1)
                    self.client.finish()
                    self.client=None
                    transition["cooldown"]=cooldown("after_exit",index-1)
                    folder=self.output / f"cycle-uia-{epoch+1}"
                    folder.mkdir()
                    active_evidence=dict(commands=[])
                    self.evidence["additional_clients"].append(active_evidence)
                    self.client=Client(folder,active_evidence,startup_timeout=45)
                    transition["after_new_client"]=detailed("after_new_client",index-1)
                if index > 1:
                    self.call(f"owner_bind_{index}", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
                    # Selecting a settings destination intentionally leaves
                    # search focus; its previous result metric remains cached.
                    # Re-enter the ordinary search, exactly as a user would.
                    find_diagnostics(self.call, self.wait, self.host.metric,
                                     find_label=f"find_{index}", query_label=f"query_{index}")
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
                sample = detailed("cycle", index)
                require(not self.ui.is_window(panel) and self.ui.enabled(self.host.main),
                        "owner/panel changed before measurement")
                self.evidence["cycles"].append(dict(index=index, pid=self.host.process.pid,
                    owner=int(self.host.main), panel=int(panel), owner_enabled=True, panel_destroyed=True,
                    owner_guard_checked=owner_guard, stale_close_checked=owner_guard,
                    close_ms=duration_ms, session=(index-1)//25+1,
                    client_pid=self.client.process.pid,
                    elapsed_ms=round((time.monotonic()-origin)*1000),
                    command=len(active_evidence["commands"]), **sample))
                # Preserve the actual progress if a long job fails later.
                with (self.output / "cycle-progress.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(self.evidence["cycles"][-1], allow_nan=False)+"\n")
            self.evidence["resources"] = resource_summary(self.evidence["cycles"])
            self.evidence["flush_work"]["after"] = flush_work()
            transition={}
            self.evidence["client_transition"]["4"]=transition
            transition["before_exit"]=detailed("before_final_exit",self.count)
            self.client.finish()
            self.client=None
            transition["cooldown"]=cooldown("after_final_exit",self.count)
            # Always finish cleanly and retain measurements, even when the
            # old strict resource threshold fails. Do not convert that
            # failure into a pass or terminate before final observation.
            self.host.close()
            self.evidence["process_exit"] = self.host.process.returncode
            require(self.evidence["process_exit"] == 0, "Studio clean exit failed")
            self.evidence["diagnostic_complete"] = True
            self.evidence["passed"] = False  # This 100-cycle contrast never claims strict acceptance.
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
        require(self.evidence.get("diagnostic_complete") is True and self.evidence["process_exit"]==0,"incomplete contrast")
        return dict(diagnostic_only=True,strict_T34_accepted=False,cycles=len(self.evidence["cycles"]),
                    cooldown_handles=[[r["handles"] for r in t["cooldown"]] for t in self.evidence["client_transition"].values()])

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("exe","bank","output","commit"):p.add_argument(name)
    a=p.parse_args()
    print(json.dumps(MultiClient(a.exe,a.bank,a.output,a.commit).run_cycles(),sort_keys=True))
