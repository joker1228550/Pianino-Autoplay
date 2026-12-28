#!/usr/bin/env python3
"""Observe owned window lifetimes during the unchanged strict T34 workload."""
import argparse
import json

from diagnostic_close_cycles import Cycles
from diagnostic_window_ownership import SCHEMA, file_row, source_rows
from diagnostic_windows import WindowObserver


class WindowCycles(Cycles):
    def __init__(self, *args, **kwargs):
        self.window_observer = None
        super().__init__(*args, **kwargs)
        self.window_sources = source_rows(self.evidence["commit"])

    def launch(self):
        super().launch()
        # The first native panel already exists. Subsequent native CREATE
        # and every repeated CLOSE are observed on the same Studio PID.
        self.window_observer = WindowObserver(self.host.process.pid, self.output)

    def observe_resources(self, phase, index, sample):
        if self.window_observer is not None:
            self.window_observer.sample(phase, index, sample)

    def call(self, label, operation, **args):
        observer = self.window_observer
        started = observer.elapsed_us() if observer else None
        succeeded = False
        try:
            response = super().call(label, operation, **args)
            succeeded = True
            return response
        finally:
            if observer is not None:
                observer.action(label, operation, started, succeeded)

    def run_cycles(self):
        try:
            # Every original count, timeout, resource sample, close guard,
            # clean exit and strict failure propagates without substitution.
            return super().run_cycles()
        finally:
            if self.window_observer is not None:
                observer = self.window_observer.finish()
                receipt = dict(schema=SCHEMA, commit=self.evidence["commit"], steady=self.steady,
                    process=self.evidence["process"], source_files=self.window_sources,
                    observer=observer, samples=file_row(self.output / "window-samples.jsonl"),
                    events=file_row(self.output / "window-events.jsonl"))
                (self.output / "window-ownership.json").write_text(
                    json.dumps(receipt, ensure_ascii=False, indent=2, allow_nan=False) + "\n",
                    encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--steady", action="store_true")
    args = parser.parse_args()
    print(json.dumps(WindowCycles(args.exe, args.bank, args.output, args.commit,
                                  steady=args.steady).run_cycles(), sort_keys=True))
