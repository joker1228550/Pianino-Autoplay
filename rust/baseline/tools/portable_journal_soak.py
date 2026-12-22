#!/usr/bin/env python3
"""T24: actual explicit manual journal throughout a single owned Portable run.

The CI-only environment selects an isolated output directory; ordinary UIA
actions begin/stop the manual check. No injected log or clock, no physical
input, no game or microphone access. Raw synthetic-fixture evidence is retained
even if a run is interrupted; an interrupted run is never accepted.
"""
import argparse
import hashlib
from pathlib import Path

from accessibility_receipt import require
from accessibility_window import Client
from portable_mixed_soak import Soak, execute

DIALOG = "Pianino.Neon.Diagnostics"


class JournalSoak(Soak):
    def configure(self, work):
        self.runtime = self.output / "runtime"
        self.runtime.mkdir()
        self.extra_environment["PIANINO_DIAGNOSTICS_DIR"] = str(self.runtime)
        self.evidence["manual_journal"] = dict(schema="pianino.t24.manual-journal.v1",
                                               actions={}, files=[],
                                               physical_acceptance=False)

    def owned(self):
        require(self.process is not None and self.process.poll() is None
                and self.ui.is_window(self.hwnd)
                and self.ui.process_id(self.handle) == self.evidence["pid"],
                "T24 original Studio process or window disappeared")

    def diagnostic_boundary(self, start):
        self.owned()
        tag = "begin" if start else "end"
        folder = self.output / ("journal-uia-" + tag)
        folder.mkdir()
        session = dict(commands=[], pid=self.process.pid, owner=int(self.hwnd))
        self.evidence["manual_journal"]["actions"][tag] = session
        client = Client(folder, session, startup_timeout=45)
        finished = False
        try:
            client.call("owner_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            client.call("controls", "invoke", id="studio.controls")
            self.wait(lambda: self.metric(120) == 1, "T24 ordinary controls")
            client.call("find", "invoke", id="controls.find")
            self.wait(lambda: self.metric(133) == 1, "T24 settings search focus")
            client.call("query", "set-value", id="controls.find", text="диагностика отчёт")
            self.wait(lambda: self.metric(133) == 1 and self.metric(135) == 1
                      and self.metric(137) == 8, "T24 exact diagnostics search")
            client.call("open", "invoke", id="controls.open-diagnostics")
            def locate():
                windows = self.ui.find(self.process, DIALOG)
                return len(windows) == 1 and all(self.ui.child(windows[0], ident)
                                                for ident in (114,117,118,119,120,124,203))
            self.wait(locate, "T24 actual diagnostic panel")
            panel = self.ui.find(self.process, DIALOG)[0]
            session["panel"] = int(panel)
            require(panel != self.hwnd and not self.ui.enabled(self.hwnd),
                    "T24 dialog ownership changed")
            client.call("panel_bind", "bind-native-settings", hwnd=int(panel), pid=self.process.pid)
            status = lambda: self.ui.text(self.ui.child(panel, 203))
            initial = "Ручная запись не идёт" if start else "Ручная запись идёт"
            self.wait(lambda: initial in status(), "T24 durable initial journal state")
            session["status_before"] = status()
            if start:
                client.call("routes", "set-value", id="120", text="T24,T34")
                client.call("start", "invoke", id="118")
                self.wait(lambda: "Ручная запись идёт" in status()
                          and not self.ui.enabled(self.ui.child(panel, 120)),
                          "T24 durable manual start")
            else:
                # Hosted software coverage is not independent hardware
                # acceptance. Record the real user-facing unverified result.
                client.call("physical_unverified", "invoke", id="124")
                client.call("stop", "invoke", id="119")
                self.wait(lambda: "Ручная запись не идёт" in status(),
                          "T24 durable manual stop")
            session["status_after"] = status()
            client.call("close", "invoke", id="114")
            self.wait(lambda: not self.ui.is_window(panel) and bool(self.ui.enabled(self.hwnd)),
                      "T24 diagnostic close retains original owner")
            self.owned()
            client.call("return_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
            client.call("leave_controls", "invoke", id="controls.cancel")
            self.wait(lambda: self.metric(120) == 0, "T24 return to Studio")
            self.owned()
            client.finish()
            finished = True
        finally:
            if not finished:
                client.cleanup()

    def begin_workload(self):
        self.diagnostic_boundary(True)

    def end_workload(self):
        self.diagnostic_boundary(False)

    def finish_workload(self):
        # Read only our own synthetic session. No private comment is entered.
        paths = sorted(self.runtime.iterdir())
        require(2 <= len(paths) <= 9 and all(
            p.is_file() and not p.is_symlink() and p.suffix in (".pndiag",".pnresource")
            and 0 < p.stat().st_size <= 4*1024*1024 for p in paths),
            "T24 unexpected journal contents")
        self.evidence["manual_journal"]["files"] = [
            dict(file=p.name, bytes=p.stat().st_size,
                 sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for p in paths]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive", type=Path)
    p.add_argument("commit")
    p.add_argument("sha256")
    p.add_argument("output", type=Path)
    p.add_argument("--seconds", type=int, choices=(600,21000), required=True)
    a = p.parse_args()
    execute(JournalSoak(a.archive,a.commit,a.sha256,a.output),a.seconds)


if __name__ == "__main__":
    main()
