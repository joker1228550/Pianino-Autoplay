"""Observe captured Thread references after the unchanged T34 resource hooks."""
import argparse
import json

from diagnostic_thread_handle_ownership import SCHEMA, file_row, source_rows
from diagnostic_thread_handles import ThreadHandleObserver
from diagnostic_thread_ownership_window import ThreadWindowCycles
from t34_thread_handle_qualification import qualify


class ThreadHandleWindowCycles(ThreadWindowCycles):
    def __init__(self, *args, **kwargs):
        self.thread_handle_observer = None
        super().__init__(*args, **kwargs)
        self.thread_handle_sources = source_rows(self.evidence["commit"])
        self.thread_handle_qualification_folder = self.output / "thread-handle-qualification"
        self.thread_handle_qualified = qualify(self.fixture, self.thread_handle_qualification_folder,
            self.evidence["commit"], self.thread_session, self.qualification_folder)

    def launch(self):
        super().launch()
        self.thread_handle_observer = ThreadHandleObserver(self.host.process.pid, self.exe, self.output,
            self.thread_session, self.thread_handle_qualified["thread_type_index"])

    def observe_resources(self, phase, index, sample):
        super().observe_resources(phase, index, sample)
        if self.thread_handle_observer is not None:
            self.thread_handle_observer.sample(phase, index, sample)

    def run_cycles(self):
        try:
            return super().run_cycles()
        finally:
            if self.thread_handle_observer is not None:
                receipt = dict(schema=SCHEMA, commit=self.evidence["commit"], steady=self.steady,
                    source_files=self.thread_handle_sources, observer=self.thread_handle_observer.finish(),
                    qualification=file_row(self.thread_handle_qualification_folder / "thread-handle-qualification.json"),
                    samples=file_row(self.output / "thread-handle-samples.jsonl"), root_cause_proven=False,
                    strict_t34_accepted=False, physical_acceptance=False)
                (self.output / "thread-handle-ownership.json").write_text(
                    json.dumps(receipt, ensure_ascii=False, indent=2, allow_nan=False)+"\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit", "fixture"):
        parser.add_argument(name)
    parser.add_argument("--steady", action="store_true")
    args = parser.parse_args()
    result = ThreadHandleWindowCycles(args.exe, args.bank, args.output, args.commit,
        fixture=args.fixture, steady=args.steady).run_cycles()
    print(json.dumps(result, sort_keys=True))
