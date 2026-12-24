#!/usr/bin/env python3
"""Paired native UIA navigation on exact same --ci binary and isolated profiles."""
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
from workspace_common_cycle_receipt import CARDS, COMMON, SCHEMA, identities, rail_identities, verify


class Cycles(Proof):
    def run_arm(self, work, count, arm):
        self.evidence.update(schema=SCHEMA, count=count, arm=arm, complete=False,
                             cycles=[], full_T34_accepted=False)
        if arm == "reference":
            self.extra_environment["PIANINO_WORKSPACE_COMMON_AUTHORITY_REFERENCE"] = "1"
        self.launch(work, work/"desktop-settings.v1")
        self.resize(1440, 810)
        self.ui.foreground(self.hwnd)
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.evidence.update(pid=self.process.pid, hwnd=int(self.hwnd))
        self.client.call("owned bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        handle = self.ui.open_process(0x00101410, False, self.process.pid)
        require(handle and self.ui.process_id(handle) == self.process.pid,
                "exact owned resource handle unavailable")
        try:
            resources = Resources(handle)
            handle_types = OwnedHandleTypes(handle)
            def sample():
                require(self.process.poll() is None and self.ui.enabled(self.hwnd),
                        "owner closed or disabled")
                self.wait(lambda: self.metric(989) == 0, "settled provider retirement")
                return dict(**resources.sample(), handle_types=handle_types.sample(),
                            providers={key:self.metric(984+i) for i,key in enumerate(
                                ("created","dropped","disconnected","disconnect_failed",
                                 "registry","retired","last_error"))})
            def go(page):
                self.invoke("workspace."+page)
                return self.snapshot(page, lambda n: n.get(CARDS[page], {}).get("enabled")
                    and CARDS["preview" if page == "help" else "help"] not in n)
            initial = go("preview")
            previous = identities(initial)
            rails = rail_identities(initial)
            self.evidence["initial_snapshot"] = len(self.evidence["commands"])
            self.evidence["initial_run_id"] = self.metric(741)
            self.evidence["baseline"] = sample()
            replacements = 0
            for index in range(1, count+1):
                require(time.monotonic()-self.started < (1200 if count == 1000 else 180),
                        "bounded arm deadline exceeded")
                snapshots = []
                for page in ("help", "preview"):
                    nodes = go(page)
                    require(rail_identities(nodes) == rails, "both arms retain original sidebar")
                    current = identities(nodes)
                    changed = sum(a != b for a,b in zip(previous, current, strict=True))
                    require(changed == (len(COMMON) if arm == "reference" else 0),
                            "unexpected native common-control ticket replacement")
                    previous = current
                    replacements += changed
                    snapshots.append(len(self.evidence["commands"]))
                time.sleep(.05)
                row = dict(index=index, pid=self.process.pid, hwnd=int(self.hwnd),
                           snapshots=snapshots, frame=self.metric(0), audition=self.metric(43),
                           phase=self.metric(979), run_id=self.metric(741), **sample())
                self.evidence["cycles"].append(row)
                with (self.output/"cycle-progress.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(row, allow_nan=False)+"\n")
            self.evidence["common_replacements"] = replacements
            result = resource_summary(self.evidence["cycles"])
            self.evidence["resources"] = result
            self.evidence["strict_screen_passed"] = (
                result["private_growth_within_10_percent"] and result["handle_medians_not_increased"])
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
            (self.output/"common-cycles.json").write_text(
                json.dumps(self.evidence, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        p.add_argument(name)
    p.add_argument("count", type=int, choices=(50, 1000))
    a = p.parse_args()
    root = Path(a.output).resolve()
    root.mkdir(parents=True, exist_ok=True)
    arms = ("reference", "stable") if a.count == 50 else ("stable", "reference")
    with tempfile.TemporaryDirectory(prefix="pn-common-cycles-") as tmp:
        for arm in arms:
            work = Path(tmp)/arm
            work.mkdir()
            Cycles(a.exe, a.bank, a.midi, root/arm, a.commit).run_saved(work, a.count, arm)
    result = verify(root, a.commit, a.count)
    (root/"paired-summary.json").write_text(json.dumps(result, indent=2)+"\n", encoding="utf-8")
    print(json.dumps(result, sort_keys=True))
    require(result["stable"]["strict_screen_passed"], "unchanged scoped resource screen failed")
