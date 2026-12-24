#!/usr/bin/env python3
"""One actual window/binary per arm; no simulated resource observations."""
import argparse
import json
from pathlib import Path
import tempfile
import time

from accessibility_receipt import require
from accessibility_window import Client
from diagnostic_handle_types import OwnedHandleTypes
from portable_mixed_soak import Resources, resource_summary
from workspace_native_window import Proof
from workspace_allocation_receipt import ARMS, CARDS, FIELDS, PAGES, SCHEMA, verify


class Attribution(Proof):
    def run_arm(self, work, count, arm):
        self.evidence.update(schema=SCHEMA, count=count, arm=arm, complete=False,
                             cycles=[], full_T34_accepted=False)
        self.launch(work, work / "desktop-settings.v1")
        self.resize(1440, 810)
        self.ui.foreground(self.hwnd)
        self.evidence.update(pid=self.process.pid, hwnd=int(self.hwnd))
        if arm != "pointer":
            self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
            self.client.call("owned bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        handle = self.ui.open_process(0x00101410, False, self.process.pid)
        require(handle and self.ui.process_id(handle) == self.process.pid,
                "owned process handle unavailable")
        try:
            resources = Resources(handle)
            handle_types = OwnedHandleTypes(handle)
            def sample():
                require(self.process.poll() is None and self.ui.enabled(self.hwnd), "owner closed or disabled")
                self.wait(lambda: self.metric(989) == 0, "settled retirement")
                first = -1
                def captured():
                    nonlocal first
                    first = self.metric(1063)
                    return first >= 0
                self.wait(captured, "coherent diagnostic allocator snapshot")
                a = dict(zip(FIELDS, [first] + [self.metric(k) for k in range(1064, 1071)], strict=True))
                return dict(**resources.sample(), handle_types=handle_types.sample(), rust=a,
                            providers={key:self.metric(984+i) for i,key in enumerate(
                                ("created","dropped","disconnected","disconnect_failed",
                                 "registry","retired","last_error"))})
            def go(page):
                before = self.metric(1060)
                target = PAGES[page]
                point = None
                invoked = None
                ordinal = None
                require(before != target, "already on requested page")
                if arm == "uia-invoke":
                    self.invoke("workspace."+page)
                    invoked = len(self.evidence["commands"])
                else:
                    point = [self.metric(k, target) for k in (1061, 1062)]
                    require(all(v >= 0 for v in point), "native navigation target unavailable")
                    self.click(*point)
                self.wait(lambda: self.metric(1060) == target, "actual destination")
                if self.client is not None:
                    self.snapshot(page, lambda n:
                        n.get(CARDS[page], {}).get("enabled") and
                        CARDS["preview" if page == "help" else "help"] not in n)
                    ordinal = len(self.evidence["commands"])
                return dict(page=page, before=before, after=self.metric(1060),
                            method="invoke" if arm == "uia-invoke" else "pointer",
                            point=point, invoke=invoked, snapshot=ordinal)
            self.evidence["initial"] = go("preview")
            self.evidence["initial_run_id"] = self.metric(741)
            self.evidence["baseline"] = sample()
            for index in range(1, count+1):
                require(time.monotonic()-self.started < (1200 if count == 1000 else 180),
                        "bounded arm deadline exceeded")
                visits = [go("help"), go("preview")]
                time.sleep(.05)
                row = dict(index=index, pid=self.process.pid, hwnd=int(self.hwnd),
                           visits=visits, frame=self.metric(0), audition=self.metric(43),
                           phase=self.metric(979), run_id=self.metric(741), **sample())
                self.evidence["cycles"].append(row)
                with (self.output/"cycle-progress.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(row, allow_nan=False)+"\n")
            self.evidence["resources"] = result = resource_summary(self.evidence["cycles"])
            self.evidence["strict_screen_passed"] = (
                result["private_growth_within_10_percent"] and result["handle_medians_not_increased"])
            if self.client is not None:
                self.client.finish()
                self.client = None
            self.close()
            self.evidence["complete"] = True
        finally:
            self.ui.close_handle(handle)

    def run_saved(self, work, count, arm):
        try:
            self.run_arm(work, count, arm)
        except BaseException as error:
            self.evidence["failure"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            if self.client is not None:
                self.client.cleanup()
            if self.process is not None and self.process.poll() is None:
                self.process.kill()
                self.process.wait(timeout=10)
            (self.output/"allocation.json").write_text(
                json.dumps(self.evidence, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        p.add_argument(name)
    p.add_argument("count", type=int, choices=(50, 1000))
    a = p.parse_args()
    root = Path(a.output).resolve()
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pn-allocation-attribution-") as tmp:
        for arm in ARMS if a.count == 50 else reversed(ARMS):
            work = Path(tmp)/arm
            work.mkdir()
            Attribution(a.exe, a.bank, a.midi, root/arm, a.commit).run_saved(work, a.count, arm)
    result = verify(root, a.commit, a.count)
    (root/"allocation-summary.json").write_text(json.dumps(result, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(result, sort_keys=True))
    require(all(x["strict_screen_passed"] for x in result["arms"]), "unchanged scoped resource screen failed")
