#!/usr/bin/env python3
"""Exercise ordinary L08 export/import, plan Cancel, report and receiver reopen.

Usage: transfer_operation_window.py EXE BANK OUTPUT COMMIT INPUTS_JSON
Only the two original repository exercises and isolated profiles are used.
File paths use the existing documented --ci picker environment, not a user file.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import struct
import time
import traceback

from accessibility_receipt import require
from r2_personal_assist_window import Proof as PersonalProof
from transfer_operation_receipt import (CAPTURES, FLAGS, METRICS, PREFIX, PROCESS, SCHEMA,
    STAGES, archive, digest, index_rows, source_binding, stale_refusal, surface)


class Proof(PersonalProof):
    def __init__(self, exe, bank, output, commit, inputs):
        super().__init__(exe, bank, output, commit, inputs)
        self.deadline = self.started + 240
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit), **dict.fromkeys(FLAGS, False))
        self.sender = self.music
        self.receiver = self.work / "Receiver"
        self.receiver.mkdir()
        # The corrupt file remains retained and unchanged, but this bounded
        # transfer fixture contains exactly two valid source documents.
        raw = bytearray(b"PNMUSIC1" + struct.pack("<QII", 45, 2, 0))
        for ident, path in ((43, self.midi), (44, self.variant)):
            raw.extend(struct.pack("<QB", ident, 0) + sha256(path.read_bytes()).digest())
            for text in (path.stem, str(path)):
                encoded = text.encode("utf-8")
                raw.extend(struct.pack("<I", len(encoded)) + encoded)
        self.initial = bytes(raw + sha256(raw).digest())
        (self.sender / "music.pnlib").write_bytes(self.initial)
        index_rows(self.initial, (43, 44))
        self.retain(self.sender / "music.pnlib", "sender-before.pnlib")
        self.shown_path, self.full_path, self.report_path = (self.work / n for n in ("shown.zip", "full.zip", "report.txt"))

    def environment(self):
        env = super().environment()
        env.update(PIANINO_BUNDLE_SHOWN=str(self.shown_path), PIANINO_BUNDLE_FULL=str(self.full_path),
            PIANINO_BUNDLE_IMPORT=str(self.full_path), PIANINO_BUNDLE_REPORT=str(self.report_path))
        return env

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline-time.monotonic()
        require(remaining > 0, "L08 exceeded its 240 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic()+12 < self.deadline, "L08 call cannot fit deadline")
        return super().call(label, op, **args)

    def observe(self, step):
        if step in STAGES:
            self.wait(lambda: self.metric(250) == 1 and self.metric(251) == STAGES[step]
                and (step != "report-saved" or self.metric(259) == 1), step+" actual transfer stage", 30)
        def ready(nodes):
            try:
                surface(nodes, step)
                return True
            except (ValueError, KeyError):
                return False
        nodes = super().observe(step, check=ready)
        self.evidence["observations"][-1]["transfer_metrics"] = {str(k): self.metric(k) for k in METRICS}
        require((self.sender / "music.pnlib").read_bytes() == self.initial, "L08 changed sender index")
        if step in ("sender-idle", "shown-preview", "shown-cancelled", "shown-reopened", "stale-refused"):
            require(not self.shown_path.exists() and not self.full_path.exists(), "L08 export before explicit Apply")
        if step in ("receiver-idle", "import-preview", "import-cancelled", "import-reopened"):
            require(not (self.receiver / "music.pnlib").exists()
                    and not any(p.suffix == ".mid" for p in self.receiver.rglob("*")), "L08 import before explicit Apply")
        return nodes

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(CAPTURES.get(name) == row["step"] and self.size == (880, 520), "L08 unexpected capture stage")
        self.owned(); self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def run(self):
        self.launch(PROCESS[0]); self.observe("sender-home")
        self.invoke("sender-library", "home.music")
        self.call("sender-filter", "set-value", id="library.search", text="Original nine")
        self.call("sender-select", "select", id="library.song.43")
        self.observe("sender-filtered")
        self.invoke("sender-transfer", "library.action.archive"); self.observe("sender-idle")
        self.invoke("shown-plan", PREFIX+"shown"); self.observe("shown-preview")
        self.shot("transfer-preview-880x520.png")
        self.call("keep-apply", "keep", id=PREFIX+"apply", key="old-apply")
        self.invoke("cancel-plan", PREFIX+"leave"); self.observe("shown-cancelled")
        self.invoke("shown-again", PREFIX+"shown"); self.observe("shown-reopened")
        stale_refusal(self.call("stale-apply", "retained-invoke", key="old-apply", allow_error=True))
        self.observe("stale-refused")
        self.invoke("save-shown", PREFIX+"apply"); self.observe("shown-saved")
        archive(self.shown_path.read_bytes(), 1)
        self.invoke("full-plan", PREFIX+"full"); self.observe("full-preview")
        self.invoke("save-full", PREFIX+"apply"); self.observe("full-saved")
        archive(self.full_path.read_bytes(), 2)
        self.invoke("sender-back", PREFIX+"leave"); self.observe("sender-returned")
        self.retain(self.sender / "music.pnlib", "sender-after.pnlib")
        self.retain(self.shown_path, "shown.zip"); self.retain(self.full_path, "full.zip")
        self.close()
        self.music = self.receiver
        self.launch(PROCESS[1]); self.observe("receiver-home")
        self.invoke("receiver-library", "home.music"); self.observe("receiver-empty")
        self.invoke("receiver-transfer", "library.action.archive"); self.observe("receiver-idle")
        self.invoke("import-plan", PREFIX+"import"); self.observe("import-preview")
        self.invoke("cancel-import", PREFIX+"leave"); self.observe("import-cancelled")
        self.invoke("import-again", PREFIX+"import"); self.observe("import-reopened")
        self.invoke("commit-import", PREFIX+"apply"); self.observe("imported")
        rows = index_rows((self.receiver / "music.pnlib").read_bytes(), (1, 2))
        self.retain(self.receiver / "music.pnlib", "receiver-saved.pnlib")
        for row in rows:
            path = Path(row["path"])
            if not path.is_absolute(): path = self.receiver / path
            path = path.resolve(strict=True)
            require(path.is_relative_to(self.receiver.resolve()), "L08 receiver escaped owned profile")
            self.retain(path, "received-original.mid" if row["digest"] == digest(self.midi.read_bytes()) else "received-variant.mid")
        self.invoke("open-report", PREFIX+"last"); self.observe("report")
        self.invoke("save-report", PREFIX+"apply"); self.observe("report-saved")
        self.shot("transfer-report-880x520.png")
        self.retain(self.report_path, "report.txt")
        self.invoke("receiver-back", PREFIX+"leave"); self.observe("receiver-saved")
        self.close()
        self.launch(PROCESS[2]); self.observe("restart-home")
        self.invoke("restart-library", "home.music"); self.observe("restart-library")
        self.retain(self.receiver / "music.pnlib", "receiver-reopened.pnlib")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                           (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json")):
            self.retain(path, name)
        self.close(); self.client.finish()
        require(time.monotonic() < self.deadline, "L08 exceeded deadline")
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"): parser.add_argument(name, type=Path)
    parser.add_argument("commit"); parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try: proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally: proof.cleanup()


if __name__ == "__main__": main()
