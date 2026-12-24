#!/usr/bin/env python3
"""Measure unchanged native settings with idle, repeated bind, or read-only snapshot."""
import argparse
import json
from pathlib import Path
import time

from accessibility_window import Client
from diagnostic_export_window import CLASS
from diagnostic_route_attribution_window import Route
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from diagnostic_api_counts import METRICS
from diagnostic_stable_tree_receipt import ARMS, COUNT, SCHEMA, FAMILIES, identity, verify, check_probe
from accessibility_receipt import tree
from portable_mixed_soak import Resources, resource_summary
from diagnostic_route_attribution import require


class Stable(Route):
    def __init__(self, exe, bank, output, commit, arm, round_index):
        super().__init__(exe, bank, output, commit, "native", round_index, True, True)
        self.evidence.update(stable_schema=SCHEMA, arm=arm, samples=[])
        self.arm = arm

    def run_stable(self):
        try:
            self.open_owner()
            e = self.evidence
            e["type_calibration"] = calibrate_known_types()
            resources, types = Resources(self.handle), OwnedHandleTypes(self.handle)
            pid, hwnd = self.host.process.pid, int(self.host.main)
            initial = None
            if self.arm != "native-idle":
                e["uia"] = dict(commands=[])
                self.client = Client(self.output, e["uia"], startup_timeout=45, command_limit=256)
                self.call("initial-bind", "bind", pid=pid, hwnd=hwnd)
                initial_tree = self.call("initial-tree", "snapshot")["result"]
                initial = identity(initial_tree, pid)
                nodes = tree(initial_tree, pid)
                require("controls.find" in initial, "settings tree absent")
                if self.arm in FAMILIES:
                    check_probe(self.call("cache", "read-only-cache")["result"],
                                pid, nodes, "enumerate")
            start = time.monotonic()
            for i in range(1, COUNT+1):
                self.owned()
                if self.arm in FAMILIES:
                    family = FAMILIES[self.arm]
                    check_probe(self.call(f"read-{i}", "read-only-probe", family=family)["result"],
                                pid, nodes, family)
                elif self.arm == "snapshot-only":
                    require(identity(self.call(f"read-{i}", "snapshot")["result"], pid) == initial,
                            "read-only UIA identity changed")
                time.sleep(.15)
                self.owned()
                row = dict(cycle=i, phase="settled", pid=pid, owner=hwnd,
                           owner_enabled=bool(self.ui.enabled(self.host.main)),
                           settings=self.host.metric(120),
                           modal_count=len(self.ui.find(self.host.process, CLASS)),
                           elapsed_ms=round((time.monotonic()-start)*1000),
                           **resources.sample(), handle_types=types.sample(),
                           providers={key:self.host.metric(984+j) for j,key in enumerate(
                               ("created","dropped","disconnected","disconnect_failed","registry","retired","last_error"))})
                require(row["settings"] == 1 and row["owner_enabled"] and row["modal_count"] == 0,
                        "unexpected mutation in stable tree")
                e["samples"].append(row)
                with (self.output/"stable-progress.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(row, allow_nan=False)+"\n")
                api = dict(cycle=i, phase="settled", pid=pid,
                           counters={key:self.host.metric(n) for key,n in METRICS.items()})
                with (self.output/"stable-api.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(api, allow_nan=False)+"\n")
            if self.client:
                require(identity(self.call("final-tree", "snapshot")["result"], pid) == initial,
                        "final read-only identity changed")
                self.client.finish()
                self.client = None
            e["resources"] = resource_summary(e["samples"])
            self.host.close()
            e["process_exit"] = self.host.process.returncode
            require(e["process_exit"] == 0, "unclean native exit")
            e["measurement_complete"] = True
        except BaseException as error:
            self.evidence["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            if self.client:
                self.client.cleanup()
            if self.host:
                self.host.abort()
            if self.handle:
                self.ui.close_handle(self.handle)
            (self.output/"stable.json").write_text(json.dumps(self.evidence, ensure_ascii=False,
                indent=2, allow_nan=False)+"\n", encoding="utf-8")
        print(json.dumps(verify(self.output, self.evidence["commit"], self.exe,
                                self.arm, self.round_index), sort_keys=True), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for k in ("exe", "bank", "output", "commit"):
        p.add_argument(k)
    p.add_argument("--arm", choices=ARMS, required=True)
    p.add_argument("--round", type=int, choices=(1,2), required=True)
    a = p.parse_args()
    Stable(a.exe, a.bank, a.output, a.commit, a.arm, a.round).run_stable()
