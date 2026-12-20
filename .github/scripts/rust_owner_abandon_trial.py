"""Close the ordinary Updates page while its real Grant is held by Setup.

The test-only helper has an explicit two-second event barrier. Studio is the
original ordinary Portable, with no --ci or private metrics. Cancel is pressed
once, before release; delayed Grant must cause the real CancelReturn/ACK.
Only a separately opened page and a new explicit Restart may then apply B.
"""
import argparse
import json
from pathlib import Path
import subprocess
import time

import rust_candidate_trial as native
import rust_owner_abandon_receipt as proof
import rust_owner_abandon_schedule as scheduling
import rust_owner_dirty_trial as ordinary
import rust_owner_return_trial as returned_native


class AbandonProof(returned_native.ReturnProof):
    metric = ordinary.DirtyProof.metric
    bridge = ordinary.DirtyProof.bridge
    save_profile = ordinary.DirtyProof.save_profile
    wait = ordinary.DirtyProof.wait
    attach = ordinary.DirtyProof.attach
    snapshot = ordinary.DirtyProof.snapshot
    application_observation = ordinary.DirtyProof.application_observation
    ready = ordinary.DirtyProof.ready
    bootstrap = ordinary.DirtyProof.bootstrap
    final_processes = ordinary.DirtyProof.final_processes
    retain = ordinary.DirtyProof.retain
    failure_evidence = ordinary.DirtyProof.failure_evidence

    def env(self, **extra):
        values = super().env(**extra)
        values.pop("PIANINO_LIBRARY_DIR", None)
        proof.require(not any(k.startswith("PIANINO_") for k in values), "ordinary application has a private override")
        return values

    def __init__(self, args):
        self.schedule = None
        super().__init__(args)
        for name in returned_native.proof.CLAIMS:
            self.record.pop(name, None)
        self.record.update(proof.CLAIMS, passed=False, open_items=proof.OPEN_ITEMS, abandon={})
        compile_value = proof.common.parse_json((args.helpers / "compile.json").read_bytes())
        proof.exact(compile_value, dict(schema="pianino.rust-owner.abandon.compile.v1", proof_commit=args.commit,
            rustc="1.88.0", target="x86_64-pc-windows-msvc", internal_cfg=proof.COMPILE_CFG,
            internal_anchor=self.signatures["public"]["sha256"], publisher_key_used=False), "ordinary scheduling helper contract")
        self.Panel = ordinary.ordinary_panel_type(self.Panel)
        self.latest_snapshots = {}
        self.schedule = scheduling.Schedule(self)
        self.Wizard = scheduling.wizard_type(self.Wizard, self, self.schedule)

    def freeze_sources(self):
        names = proof.sources()
        raw = subprocess.check_output(["git", "cat-file", "--batch"], cwd=proof.ROOT,
            input="".join(f"{self.args.commit}:{name}\n" for name in names).encode())
        cursor = 0
        for name in names:
            end = raw.index(b"\n", cursor); header = raw[cursor:end].split()
            proof.require(len(header) == 3 and header[1] == b"blob", "uncommitted page-abandon source: " + name)
            size = int(header[2]); cursor = end + 1
            content = raw[cursor:cursor + size]; cursor += size + 1
            proof.exact(content, (proof.ROOT / name).read_bytes(), "modified page-abandon source: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, content)))
        proof.exact(cursor, len(raw), "bounded exact scheduler source stream")

    def open_updates(self, group):
        self.call(group + "-controls", "invoke", id="home.controls")
        self.snapshot(group + "-controls-ready", "controls")
        self.call(group + "-find", "invoke", id="controls.find")
        self.snapshot(group + "-find-ready", "search-edit")
        self.call(group + "-query", "set-value", id="controls.find", text="обновления")
        self.snapshot(group + "-search", "search")
        query = len(self.record["accessibility"]["commands"])
        self.call(group + "-open", "invoke", id="controls.open-updates")
        invoked = len(self.record["accessibility"]["commands"])
        self.wait(lambda: bool(self.ui.find(self.process, proof.handoff.PANEL_CLASS)), "actual ordinary Updates page")
        windows = self.ui.find(self.process, proof.handoff.PANEL_CLASS)
        proof.exact(len(windows), 1, "one actual ordinary page")
        self.panel = self.Panel(self, windows[0])
        self.record["openings"].append(dict(panel_hwnd=int(windows[0]), query_command=query, invoke_command=invoked))

    def observe_panel(self, stage):
        self.wait(lambda: self.panel.enabled(1007), "actual idle ordinary Restart")
        page = self.panel.read(); proof.dirty.panel(page, self.process.pid, int(self.hwnd))
        self.record["panels"].append(dict(stage=stage, native_actions=len(self.record["native_actions"]), panel=page))

    def abandon(self, log):
        page = int(self.panel.hwnd)
        self.schedule.begin()
        self.action("restart-abandon", "studio", page, "BM_CLICK", 1007)
        self.schedule.await_held()
        trace = log.with_suffix(".pnowner")
        held = proof.contract.bounded_file(trace, 65536)
        wanted = f"SCHEDULE_HOLD {self.schedule.record['generation']} 1 {self.schedule.handles['held']} {self.schedule.handles['release']}\n".encode()
        proof.require(held.endswith(wanted) and b"SCHEDULE_RELEASE " not in held, "actual Begin is held before Grant delivery")
        self.record["abandon"]["held_trace"] = self.file("raw/page-grant-held.pnowner", held)
        self.record["abandon"]["held_panel"] = self.panel.read()
        proof.require(self.panel.enabled(1004) and not self.panel.enabled(1007), "held page retains Cancel and blocks duplicate Restart")
        self.schedule.bounded()
        self.action("abandon-page", "studio", page, "BM_CLICK", 1004)
        while self.ui.is_window(page) or not self.ui.enabled(self.hwnd):
            self.schedule.bounded()
            time.sleep(.005)
        self.schedule.closed()
        self.record["abandon"]["closed"] = dict(studio_pid=self.process.pid, studio_hwnd=int(self.hwnd),
            page_hwnd=page, main_enabled=bool(self.ui.enabled(self.hwnd)), page_destroyed=not bool(self.ui.is_window(page)),
            modal_windows=[int(hwnd) for hwnd in self.ui.find(self.process, "#32770")], studio_exit=self.process.poll(),
            helper_exit=self.owned_processes["helper"].poll(), owner_exit=self.owned_processes["setup"].poll(),
            native_actions=len(self.record["native_actions"]))
        closed = proof.contract.bounded_file(trace, 65536)
        proof.exact(closed, held, "no Grant sent before actual page destruction")
        self.record["abandon"]["closed_trace"] = self.file("raw/page-closed-before-grant.pnowner", closed)
        self.panel = None
        self.schedule.release()
        expected = proof.returned.trace_expected(self.record, self.pins,
            {k: dict(pid=v.pid) for k, v in self.owned_processes.items()})
        cancelled = None
        def acknowledged():
            nonlocal cancelled
            cancelled = proof.contract.bounded_file(trace, 65536)
            try:
                proof.scheduled_trace(cancelled, self.schedule.record, expected, complete=False)
                return True
            except ValueError:
                return False  # Only bounded observations of an appending trace.
        self.wait(acknowledged, "actual delayed Grant caused CancelReturn and ACK")
        self.record["cancel_trace"] = self.file("raw/page-cancelled-owner.pnowner", cancelled)
        self.owned()
        proof.require(self.owned_processes["helper"].poll() is None and self.owned_processes["setup"].poll() is None,
                      "page abandonment must keep the original ordinary launch alive")

    def run(self):
        self.bootstrap()
        self.wizard.plan(self.sources["B"])
        self.save_state("B-planned"); self.save_profile("B-planned"); self.storage("B-planned")
        self.capture("owner-abandon-plan-B.png", "B-planned", "setup")
        before = self.logs("main", "launch-installed")
        self.setup_action("launch-prepared-A", 204)
        log, helper, app = self.attach("launch-installed", before, "helper", "studio", "A")
        self.record["studio_hwnd"] = int(app.hwnd)
        self.save_state("A-owned-waiting")
        proof.require(b"PNREADY1 " not in log.read_bytes(), "ordinary accepted A invented another startup trial")
        self.open_updates("first"); self.observe_panel("prepared")
        self.capture("owner-abandon-prepared.png", "prepared", "updates")
        self.save_profile("prepared"); self.storage("prepared"); self.process_snapshot("prepared")
        self.abandon(log)
        self.save_state("A-return-cancelled"); self.save_profile("cancelled"); self.storage("cancelled"); self.process_snapshot("cancelled")
        self.call("abandoned-controls-cancel", "invoke", id="controls.cancel")
        self.snapshot("abandoned-home", "home")
        self.record["after_abandon_command"] = self.latest_snapshots["abandoned-home"]
        row = app.capture(self.output / "owner-abandon-after-close.png", "home")
        row.update(bytes=(self.output / row["file"]).stat().st_size, stage="cancelled", surface="home",
            pid=app.process.pid, hwnd=int(app.hwnd), capture="PrintWindow-owned-client",
            uia_command=self.record["after_abandon_command"])
        self.record["captures"].append(row)
        self.open_updates("second"); self.observe_panel("cancelled")
        self.save_profile("before-restart"); self.storage("before-restart"); self.process_snapshot("before-restart")
        before_b = self.logs("main", "install-first")
        self.action("restart-new", "studio", self.panel.hwnd, "BM_CLICK", 1007)
        proof.exact(self.process.wait(timeout=15), 0, "ordinary fresh Restart closes A normally")
        proof.exact(helper.wait(timeout=8), 0, "actual old helper exits normally")
        self.process_snapshot("A-exited"); self.panel = None
        log_b, helper_b, app_b = self.attach("install-first", before_b, "update_helper", "update_studio", "B")
        self.save_state("B-first-waiting"); self.save_profile("B-first-waiting"); self.storage("B-first-waiting")
        self.process_snapshot("B-live"); self.publication_times()
        self.ready("B", log_b, app_b)
        self.save_state("B-first-ready"); self.save_profile("B-first-ready")
        self.library_capture("owner-abandon-B-library.png", "B-first-ready", app_b)
        app_b.close(); proof.exact(helper_b.wait(timeout=8), 0, "ordinary B helper normal exit")
        self.wizard.finish()
        self.wizard.wait(lambda: self.wizard.enabled(204) and self.wizard.enabled(205) and not self.wizard.enabled(203),
                         "same retained Plan consumed once after fresh Restart")
        self.process_snapshot("B-exited")
        self.save_state("B-accepted"); self.save_profile("B-accepted"); self.storage("B-accepted")
        self.client.finish()
        self.setup_action("close-setup", 208)
        proof.exact(self.wizard.process.wait(timeout=5), 0, "ordinary scheduled Setup normal close")
        proof.exact(self.owned_processes["setup"].wait(timeout=5), 0, "retained actual Setup process exit")
        self.process_snapshot("final"); self.save_state("final"); self.save_profile("final")
        self.retain(); self.final_processes(); self.schedule.cleanup()

    def cleanup(self):
        errors = super().cleanup()
        if self.schedule is not None:
            # A constructor/binding failure can occur after Popen but before
            # the fully initialized Wizard is assigned to this proof. Retain
            # and clean that exact spawned process as well; never use a PID.
            process = self.schedule.process
            if process is not None and process.poll() is None:
                try: process.kill(); process.wait(timeout=5)
                except BaseException as error:
                    errors.append(str(error)); self.record["cleanup_errors"].append(str(error))
            try: self.schedule.cleanup()
            except BaseException as error:
                errors.append(str(error)); self.record["cleanup_errors"].append(str(error))
        return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "artifact-a", "artifact-b", "signatures", "internal", "helpers", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True); args = parser.parse_args(); proof.common.identity(args.commit, 40)
    trial = AbandonProof(args); error = None
    try:
        trial.run(); trial.record["passed"] = True
        trial.record["readback"] = proof.verify_document(trial.output, trial.record, args.commit)
    except BaseException as caught:
        error = caught; trial.record.update(passed=False, failure=str(caught))
        try: trial.failure_evidence()
        except BaseException as nested: trial.record["failure_retention_error"] = str(nested)
    finally:
        if trial.cleanup(): trial.record["passed"] = False
        native.write_json(trial.output / "rust-owner-abandon-native.json", trial.record)
    if error is not None: raise error
    proof.require(trial.record["passed"], "owned schedule cleanup failed")
    print(json.dumps(trial.record["readback"], ensure_ascii=False, indent=2))


if __name__ == "__main__": main()
