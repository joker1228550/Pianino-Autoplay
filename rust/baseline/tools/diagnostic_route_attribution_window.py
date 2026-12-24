#!/usr/bin/env python3
"""Actual owned-window comparison; each invocation uses one fresh process."""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import time

from accessibility_receipt import require
from accessibility_window import Client
from diagnostic_export_window import Proof, Panel, CLASS, IDS
import recognition_window as native
from portable_mixed_soak import Resources, resource_summary
from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from diagnostic_slot_cohorts import SlotCohorts
from diagnostic_client_lifetime import TARGETS
from diagnostic_route_attribution import SCHEMA, ALL_ARMS, COUNT, QUERY, verify, digest, route_plan


class Route(Proof):
    def __init__(self, exe, bank, output, commit, arm, round_index, calibrate=False, slot_cohorts=False, client_tail=False):
        super().__init__(exe, bank, output, commit)
        self.arm = arm
        self.round_index = round_index
        self.plan = route_plan(arm)
        self.calibrate = calibrate
        self.slot_cohorts = slot_cohorts
        self.client_tail = client_tail
        require(not client_tail or (slot_cohorts and calibrate and arm in ("native", "full-uia")),
                "Lifetime tail requires calibrated matched cohort routes")
        self.evidence.update(route_schema=SCHEMA, arm=arm, round=round_index, phases=[],
                             diagnostic_only=True, measurement_complete=False,
                             full_T24_accepted=False, full_T34_accepted=False)
        # Full UIA route has 303 commands including startup and Quit.
        # Use the existing allowed large-probe budget; the reader requires
        # the exact 303/203 transcript commands, not arbitrary extra calls.
        self.command_limit = 8192

    def bounded(self):
        require(time.monotonic() - self.started < 240, "resource route deadline")

    def open_owner(self):
        self.journal_root = self.output / "owned-runtime"
        self.journal_root.mkdir()
        self.host = native.HostedWindow(self.exe, self.bank, self.output / "running-studio-profile",
                                        open_queue=False, diagnostics_dir=self.journal_root)
        self.handle = self.ui.open_process(0x00101410, False, self.host.process.pid)
        require(self.handle and self.ui.process_id(self.handle) == self.host.process.pid,
                "owned process handle missing")
        image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        require(self.ui.process_image(self.handle, 0, image, C.byref(size))
                and Path(image.value).resolve(strict=True) == self.exe,
                "actual Studio image differs")
        self.evidence["process"] = dict(pid=self.host.process.pid, hwnd=int(self.host.main),
                                       image_sha256=digest(Path(image.value).read_bytes()))
        if self.plan["client"]:
            session = dict(commands=[])
            self.evidence["uia"] = session
            self.client = Client(self.output, session, startup_timeout=45,
                                 command_limit=self.command_limit)
            self.call("home-bind", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
        if self.plan["home_uia"]:
            self.call("home-controls", "invoke", id="home.controls")
        else:
            # Home Controls is the third button of the second row.
            width, height = self.host.logical_size()
            span = min(width - 80, 720)
            third = (span - 24) // 3
            self.host.click_main((width-span)//2 + 2*(third+12) + third//2,
                                 height//2 - 4 + 72 + 22)
        self.wait(lambda: self.host.metric(120) == 1, "ordinary settings ready")

    def run_route(self):
        try:
            self.open_owner()
            resources = Resources(self.handle)
            types = OwnedHandleTypes(self.handle, SlotCohorts() if self.slot_cohorts else None)
            if self.calibrate:
                self.evidence["type_calibration"] = calibrate_known_types()
            origin = time.monotonic()

            def sample(index, phase, panel=0):
                self.owned()
                row = dict(cycle=index, phase=phase, pid=self.host.process.pid,
                           owner=int(self.host.main), panel=int(panel),
                           owner_enabled=bool(self.ui.enabled(self.host.main)),
                           panel_exists=bool(panel and self.ui.is_window(panel)),
                           elapsed_ms=round((time.monotonic()-origin)*1000),
                           **resources.sample(), handle_types=types.sample(),
                           providers={key:self.host.metric(984+i) for i,key in enumerate(
                               ("created","dropped","disconnected","disconnect_failed",
                                "registry","retired","last_error"))})
                if self.slot_cohorts:
                    require(types.cohort is not None, "Owned cohort observation unavailable")
                    with (self.output / "slot-cohorts.jsonl").open("a", encoding="utf-8") as out:
                        out.write(json.dumps(dict(cycle=index, phase=phase, pid=row["pid"],
                                                  counts=types.cohort), allow_nan=False)+"\n")
                self.evidence["phases"].append(row)
                with (self.output / "route-progress.jsonl").open("a", encoding="utf-8") as out:
                    out.write(json.dumps(row, allow_nan=False)+"\n")
                return row

            for index in range(1, COUNT + 1):
                self.panel = None
                require(not self.ui.find(self.host.process, CLASS), "unexpected old modal")
                sample(index, "before")
                if self.plan["rebind"]:
                    self.call(f"bind-{index}", "bind", hwnd=int(self.host.main), pid=self.host.process.pid)
                if not self.plan["search"]:
                    width, _ = self.host.logical_size()
                    self.host.click_main(width-360, 90)
                    self.wait(lambda: self.host.metric(133) == 1, "native search focused")
                    for ch in QUERY:
                        self.host.message(self.host.main, 0x102, ord(ch), 1)
                else:
                    self.call(f"find-{index}", "invoke", id="controls.find")
                    self.wait(lambda: self.host.metric(133) == 1, "UIA search focused")
                    self.call(f"query-{index}", "set-value", id="controls.find", text=QUERY)
                self.wait(lambda: self.host.metric(133) == 1 and self.host.metric(135) == 1
                          and self.host.metric(137) == 8, "exact ordinary diagnostic search")
                sample(index, "search")
                if not self.plan["invoke"]:
                    self.host.tap(13)
                else:
                    self.call(f"open-{index}", "invoke", id="controls.open-diagnostics")

                def locate():
                    windows = self.ui.find(self.host.process, CLASS)
                    if len(windows) == 1:
                        self.panel = Panel(self, windows[0])
                        return all(native.child(windows[0], ident) for ident in IDS)
                    return False
                self.wait(locate, "actual diagnostic window")
                panel = self.panel.hwnd
                self.wait(lambda: self.panel.metric(2) == 0 and not self.ui.enabled(self.host.main),
                          "idle owned dialog")
                self.panel.geometry()
                sample(index, "opened", panel)
                if self.plan["child_bind"]:
                    self.call(f"panel-{index}", "bind-native-settings",
                              hwnd=int(panel), pid=self.host.process.pid)
                sample(index, "bound", panel)
                if self.plan["child"]:
                    self.action(f"close-{index}", 114)
                else:
                    # Real native push-button notification; never a CI
                    # command that hides, destroys or bypasses the dialog.
                    self.panel.click(114)
                self.wait(lambda: not self.ui.is_window(panel) and self.ui.enabled(self.host.main),
                          "destroyed modal and restored owner")
                require(not self.ui.find(self.host.process, CLASS), "stale modal")
                sample(index, "closed", panel)
                time.sleep(.15)
                sample(index, "settled", panel)
            self.evidence["resources"] = resource_summary(
                [r for r in self.evidence["phases"] if r["phase"] == "settled"])
            summary = self.evidence["resources"]
            self.evidence["strict_screen_passed"] = (summary["private_growth_within_10_percent"]
                                                     and summary["handle_medians_not_increased"])
            if self.client_tail:
                client = self.client
                client_pid = client.process.pid if client else None

                def tail_sample(phase, target=None, boundary=None):
                    self.owned()
                    exit_code = client.process.poll() if client else None
                    require(exit_code == (0 if client and target is not None else None),
                            "Unexpected client lifetime")
                    histogram = types.sample()
                    require(types.cohort is not None, "Lifetime cohort unavailable")
                    row = dict(cycle=COUNT+1, phase=phase, pid=self.host.process.pid,
                               owner=int(self.host.main), client_pid=client_pid,
                               client_exit=exit_code, target_ms=target,
                               after_ms=None if boundary is None else int((time.monotonic()-boundary)*1000),
                               elapsed_ms=round((time.monotonic()-origin)*1000),
                               handle_types=histogram, counts=types.cohort, **resources.sample())
                    with (self.output / "client-lifetime-tail.jsonl").open("a", encoding="utf-8") as out:
                        out.write(json.dumps(row, allow_nan=False)+"\n")

                tail_sample("before-quit")
                if client:
                    client.finish()
                    self.client = None
                boundary = time.monotonic()
                for target in TARGETS:
                    delay = boundary + target/1000 - time.monotonic()
                    if delay > 0:
                        time.sleep(delay)
                    tail_sample(f"after-{target}ms", target, boundary)
            elif self.client:
                self.client.finish()
                self.client = None
            self.host.close()
            self.evidence["process_exit"] = self.host.process.returncode
            require(self.evidence["process_exit"] == 0, "unclean Studio exit")
            self.evidence["measurement_complete"] = True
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
            (self.output / "route.json").write_text(
                json.dumps(self.evidence, ensure_ascii=False, indent=2, allow_nan=False)+"\n",
                encoding="utf-8")
        print(json.dumps(verify(self.output, self.evidence["commit"], self.exe,
                                self.arm, self.round_index), sort_keys=True), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("exe", "bank", "output", "commit"):
        p.add_argument(key)
    p.add_argument("--arm", choices=ALL_ARMS, required=True)
    p.add_argument("--round", type=int, choices=(1, 2), required=True)
    p.add_argument("--calibrate", action="store_true")
    p.add_argument("--slot-cohorts", action="store_true")
    p.add_argument("--client-tail", action="store_true")
    a = p.parse_args()
    Route(a.exe, a.bank, a.output, a.commit, a.arm, a.round, a.calibrate, a.slot_cohorts, a.client_tail).run_route()
