"""Same-run thread qualification and passive observations during original T34."""
import argparse
import json
from pathlib import Path

from diagnostic_thread_ownership import SCHEMA, file_row, source_rows
from diagnostic_threads import ThreadObserver
from diagnostic_window_ownership_window import WindowCycles
from t34_thread_qualification import new_session, qualify


class ThreadWindowCycles(WindowCycles):
    def __init__(self, *args, fixture, **kwargs):
        self.thread_observer = None
        self.thread_session = new_session()
        # Keep qualification and Studio observation in the same controller
        # process. No numeric type index is imported from a different run/VM.
        self.fixture = Path(fixture).resolve(strict=True)
        super().__init__(*args, **kwargs)
        self.thread_sources = source_rows(self.evidence["commit"])
        self.qualification_folder = self.output / "thread-qualification"
        qualify(self.fixture, self.qualification_folder, self.evidence["commit"], self.thread_session)

    def launch(self):
        super().launch()
        self.thread_observer = ThreadObserver(self.host.process.pid, self.exe, self.output, self.thread_session)

    def observe_resources(self, phase, index, sample):
        super().observe_resources(phase, index, sample)
        if self.thread_observer is not None:
            self.thread_observer.sample(phase, index, sample)

    def run_cycles(self):
        try:
            return super().run_cycles()
        finally:
            if self.thread_observer is not None:
                receipt = dict(schema=SCHEMA, commit=self.evidence["commit"], steady=self.steady,
                    source_files=self.thread_sources, observer=self.thread_observer.finish(),
                    qualification=file_row(self.qualification_folder / "thread-qualification.json"),
                    samples=file_row(self.output / "thread-samples.jsonl"), root_cause_proven=False,
                    strict_t34_accepted=False, physical_acceptance=False)
                (self.output / "thread-ownership.json").write_text(
                    json.dumps(receipt, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit", "fixture"):
        parser.add_argument(name)
    parser.add_argument("--steady", action="store_true")
    args = parser.parse_args()
    result = ThreadWindowCycles(args.exe, args.bank, args.output, args.commit,
        fixture=args.fixture, steady=args.steady).run_cycles()
    print(json.dumps(result, sort_keys=True))
