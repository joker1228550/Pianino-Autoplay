"""One owned retained-934 window, ordinary F6/UIA, two short Return routes.

No App mutation, profile synthesis, forced completion, helper rebuild or physical
input. Every native failure retains its boundary and all produced files.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

from receipt import (ROOT, PRODUCT, SCHEMA, METRICS, FRAMES, STAGES, need, digest, record,
                     inventory, profile, verify_native, write, review, parse, same)
from attempt_review_window import Proof as AttemptProof
from accessibility_window import Client
from accessibility_receipt import tree
from browser_window import MAIN_CLASS, Win32
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply


def bootstrap(raw, token, supervisor_pid, worker_pid):
    need(type(token) is str and re.fullmatch("[0-9a-f]{64}", token)
         and type(supervisor_pid) is int and 0 < supervisor_pid < 1 << 32
         and type(worker_pid) is int and 0 < worker_pid < 1 << 32 and worker_pid != supervisor_pid,
         "Invalid owned bootstrap identity")
    need(type(raw) is bytes and 0 < len(raw) <= 4096 and raw.endswith(b"\n"), "Bounded bootstrap line required")
    value = parse(raw)
    need(same(value, dict(start=token, supervisor_pid=supervisor_pid,
                          assigned_before_start=True, kill_on_close=True)), "Owner Job bootstrap differs")
    return dict(pid=worker_pid, supervisor_pid=supervisor_pid,
                bootstrap_sha256=digest(token.encode("ascii")), assigned_before_start=True)


class Proof(AttemptProof):
    def __init__(self, exe, bank, output, commit, driver_process):
        need(sys.platform == "win32", "Actual retained Return route requires Windows")
        need(re.fullmatch("[0-9a-f]{40}", commit or ""), "Exact proof commit required")
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        self.output = Path(output).absolute()
        self.output.mkdir()
        self.work = self.output / "sandbox"
        self.work.mkdir()
        self.practice = self.work / "Practice"
        self.practice.mkdir()
        self.midi = self.work / "attempt-review.mid"
        self.midi.write_bytes(review.fixture_bytes())
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected = "initialization", {}
        self.started, self.label = time.monotonic(), "retained-return"
        self.deadline = self.started + 240
        self.logs = []
        self.evidence = dict(schema=SCHEMA, proof_commit=commit, product_commit=PRODUCT,
            exe_sha256=digest(self.exe.read_bytes()), bank_sha256=digest(self.bank.read_bytes()),
            physical_input=False, physical_sound=False, full_acceptance=False, rebuilt=False,
            passed=False, failure=None, clean_exits=0, cleanup_errors=[], processes=[], process_exits=[],
            commands=[], observations=[], captures=[], strikes=[], keys=[], checkpoints=[],
            calibration=dict(responses=[]), fixture=self.descriptor(self.midi), driver_process=driver_process)
        records = self.practice / "Records"
        records.mkdir()
        for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
            (records / name).write_bytes(review.ranking_bytes())

    def descriptor(self, path):
        return dict(file=path.relative_to(self.output).as_posix(), **record(path))

    def wait(self, test, why, seconds=8, expected=None):
        need(time.monotonic() < self.deadline, "Overall retained native route deadline")
        super().wait(test, why, seconds=min(seconds, max(.01, self.deadline - time.monotonic())), expected=expected)

    def launch(self):
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work / "Local"), APPDATA=str(self.work / "Roaming"),
            PIANINO_PRACTICE_DIR=str(self.practice), PIANINO_LIBRARY_DIR=str(self.work / "Music"),
            PIANINO_RECOVERY_DIR=str(self.work / "Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"))
        stdout = (self.output / "app-stdout.log").open("xb")
        stderr = (self.output / "app-stderr.log").open("xb")
        self.logs.extend((stdout, stderr))
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", "--layout", "studio",
            "--part", "easy", str(self.bank), str(self.midi)], cwd=self.exe.parent, env=env,
            stdout=stdout, stderr=stderr)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "retained owned window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        need(len(windows) == 1, "Ambiguous retained owned window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690)
                  and self.metric(70) == 9 and self.metric(8) == 8 and self.phase() == "Ready",
                  "retained nine-note startup", 25)
        self.resize(*review.SIZE)
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=self.label, pid=self.process.pid, hwnd=int(self.hwnd), ci=True))
        self.client = Client(self.output, self.evidence, startup_timeout=30)
        self.call("bind_owned", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def observe(self, step, *, page=None, check=None, phase=None, values=None):
        need(step in STAGES, "Unexpected retained route stage")
        self.wait(lambda: (page is None or self.review(0) == page) and self.review(1) == 0
                  and (phase is None or self.phase() == phase)
                  and (values is None or all(self.metric(k) == v for k, v in values.items())), step, 20,
                  expected=values)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            nodes = tree(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and (check is None or check(nodes)):
                review.geometry(nodes)
                break
            time.sleep(.025)
        else:
            raise ValueError("Actual visible route did not settle: " + step)
        row = dict(step=step, pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
                   phase=self.phase(), values={str(k): self.metric(k) for k in METRICS},
                   review={str(k): self.review(k) for k in review.REVIEW_KEYS}, monotonic_ns=time.monotonic_ns())
        need(row["values"]["43"] == 0, "Route started an audition")
        self.evidence["observations"].append(row)
        return nodes

    def shot(self, name):
        need(name in FRAMES, "Unexpected retained route PNG")
        self.capture(name)
        self.evidence["captures"][-1].update(step=self.evidence["observations"][-1]["step"],
            command=len(self.evidence["commands"]), pid=self.process.pid, hwnd=int(self.hwnd))

    def key(self, label, key):
        self.owned()
        row = dict(label=label, key=key, pid=self.process.pid, hwnd=int(self.hwnd), physical=False,
                   message="WM_KEYDOWN/WM_KEYUP", keydown_lparam=1,
                   keyup_lparam=1 | (1 << 30) | (1 << 31), before_ns=time.monotonic_ns())
        self.evidence["keys"].append(row)
        self.ui.message(self.hwnd, 0x100, key, row["keydown_lparam"])
        self.ui.message(self.hwnd, 0x101, key, row["keyup_lparam"])
        row["after_ns"] = time.monotonic_ns()

    def deny(self, label, identity):
        response = self.call(label, "invoke", id=identity, allow_error=True)
        need(response.get("ok") is False and response.get("error") ==
             "System.Windows.Automation.ElementNotEnabledException", "Expected normal UIA refusal differs")

    def take(self, name, offset_us=0):
        self.owned()
        self.ui.message(self.hwnd, 7)
        self.invoke("play_" + name, "studio.play")
        self.wait(lambda: self.phase() == "Playing", "take " + name + " actual Playing")
        for ms in review.HIT_TIMES:
            before_ns = time.monotonic_ns()
            super().strike(ms + (offset_us + 500) // 1000)
            self.evidence["strikes"][-1].update(take=name, command=len(self.evidence["commands"]),
                before_ns=before_ns, after_ns=time.monotonic_ns())
        self.observe(name + "_finished", page=0, phase="Finished")
        need(self.metric(1) == 6 and self.metric(2) == 0 and self.metric(7) == 2 and self.metric(20) == 8,
             "Actual full take did not finish six hits/two misses")

    def detail_paths(self):
        return sorted((self.practice / "AttemptReviews").glob("*.pnreview"))

    def save(self, name, before, count):
        self.invoke(name + "_save", "review.save")
        self.wait(lambda: self.review(1) == 0 and len(self.detail_paths()) == count, "explicit detail saved", 20)
        self.observe(name + "_saved", page=0, phase="Finished",
                     check=lambda nodes: review.saved_action_ready(nodes, before))
        if count == 1:
            return self.detail_paths()[0]
        return max(self.detail_paths(), key=lambda p: review.decode_detail(p.read_bytes())["created_ms"])

    def checkpoint(self, name, stage, count, detail):
        before = set(self.practice.glob("practice-*.csv"))
        self.invoke(name + "_csv", "lesson.command.1792")
        self.wait(lambda: len(set(self.practice.glob("practice-*.csv")) - before) == 1,
                  "explicit CSV export " + name, 20)
        csv_path, = set(self.practice.glob("practice-*.csv")) - before
        pnh = self.practice / "practice.pnh"
        self.wait(lambda: pnh.is_file() and len(review.summary(pnh.read_bytes())) == count,
                  "exact durable summary count " + name, 20)
        self.observe(stage, page=0)
        folder = self.output / "snapshots" / name
        folder.mkdir(parents=True)
        saved = {}
        for key, original, filename in (("summary", pnh, "summary.pnh"), ("csv", csv_path, "history.csv"),
                                        ("detail", detail, "detail.pnreview")):
            raw = original.read_bytes()
            need(raw == original.read_bytes(), "Produced file changed while retaining checkpoint")
            target = folder / filename
            target.write_bytes(raw)
            saved[key] = self.descriptor(target)
        self.evidence["checkpoints"].append(dict(name=name, detail_name=detail.name,
            observation=stage, csv_origin=self.descriptor(csv_path), **saved))

    def calibration(self):
        self.key("open_f6", 0x75)
        # A blocked ordinary F6 is a retained native failure. No fallback setter.
        self.observe("f6_screen", page=0, phase="Finished", values={50: 1, 51: 0, 54: 0})
        for stage, delay in ((1, .033), (2, .155)):
            for number in range(1, 13):
                self.wait(lambda: self.metric(50) == stage and self.metric(52) == 1
                          and self.metric(51) == number - 1, "fresh calibration cue", 5)
                trial = dict(stage=stage, trial=number,
                             before={str(k): self.metric(k) for k in (50, 51, 52)},
                             key_index=len(self.evidence["keys"]), before_ns=time.monotonic_ns())
                self.evidence["calibration"]["responses"].append(trial)
                time.sleep(delay)
                self.key(f"calibration_{stage}_{number}", 32)
                self.wait(lambda: self.metric(50) == (stage + 1 if number == 12 else stage)
                          and (number == 12 or self.metric(51) == number), "calibration response accepted", 5)
                trial["after"] = {str(k): self.metric(k) for k in (50, 51, 52)}
                trial["after_ns"] = time.monotonic_ns()
        self.observe("calibration_review", page=0, phase="Finished", values={50: 3, 54: 0})
        self.shot("calibration-draft.png")
        need(not list((self.work / "Local").rglob("p04-*.bin")), "Draft was saved without explicit Enter")
        self.key("select_sound", 0x27)
        self.wait(lambda: self.metric(53) == 1, "explicit Sound selection")
        selected = self.metric(56)
        self.key("confirm_calibration", 13)
        self.observe("calibration_saved", page=0, phase="Finished", values={50: 0, 54: 1, 55: selected})
        profiles = list((self.work / "Local").rglob("p04-*.bin"))
        need(len(profiles) == 1, "Expected one explicit new calibration file")
        decoded = profile(profiles[0].read_bytes(), profiles[0].name)
        need(decoded["offset_us"] == selected, "Selected native offset differs from actual profile")
        self.evidence["calibration"].update(file=self.descriptor(profiles[0]), decoded=decoded)
        return decoded["offset_us"]

    def run(self):
        self.launch()
        self.observe("ready", page=0, phase="Ready")
        self.take("a")
        self.invoke("a_lesson", "studio.lesson")
        before = self.observe("a_live", page=0, phase="Finished")
        a = self.save("a", before, 1)
        self.shot("a-review.png")
        self.checkpoint("a_initial", "a_exported", 1, a)
        self.invoke("a_close", "review.back")
        self.observe("closed_before_f6", page=0, phase="Finished", values={12: 0, 50: 0, 54: 0})
        offset = self.calibration()
        self.invoke("a_lesson_new_profile", "studio.lesson")
        self.observe("a_live_new_profile", page=0, phase="Finished")
        self.invoke("a_saved_list", "review.saved")
        self.observe("a_list", page=1, check=lambda n: "review.item.0" in n)
        self.invoke("a_open", "review.open")
        self.observe("a_mismatch", page=2, check=lambda n: n.get("review.repeat", {}).get("enabled") is False)
        self.shot("a-profile-mismatch.png")
        self.deny("a_repeat_denied", "review.repeat")
        self.observe("a_repeat_refused", page=2)
        self.invoke("a_to_current", "review.current")
        self.observe("a_current", page=0, phase="Finished")
        self.invoke("local_prepare", "lesson.command.13")
        self.observe("local_setup", page=0, values={12: 2, 14: 176400, 15: 211680, 18: 100, 19: 0})
        self.ui.message(self.hwnd, 7)
        self.invoke("local_start", "lesson.command.13")
        self.observe("local_finished", page=0, phase="Finished", values={12: 3, 7: 2})
        self.invoke("local_return", "lesson.command.66")
        before = self.observe("local_returned", page=0, phase="Finished", values={12: 1},
                              check=lambda n: n.get("review.save", {}).get("enabled") is True)
        self.shot("a-local-return.png")
        self.invoke("a_resave", "review.save")
        self.observe("a_resaved", page=0, phase="Finished",
                     check=lambda n: review.saved_action_ready(n, before))
        self.checkpoint("a_after_local_return", "a_after_local_exported", 2, a)
        self.invoke("a_close_after_return", "review.back")
        self.observe("closed_before_b", page=0, phase="Finished", values={12: 0})
        self.take("b", offset)
        self.invoke("b_lesson", "studio.lesson")
        before = self.observe("b_live", page=0, phase="Finished")
        b = self.save("b", before, 2)
        self.checkpoint("b_initial", "b_exported", 3, b)
        self.invoke("b_saved_list", "review.saved")
        self.observe("b_list", page=1, check=lambda n: "review.item.1" in n)
        self.invoke("b_open", "review.open")
        self.observe("b_detail", page=2, check=lambda n: n.get("review.repeat", {}).get("enabled") is True)
        for index in range(1, 8):
            self.invoke(f"b_next_{index}", "review.event-next")
            self.observe(f"b_event_{index}", page=2,
                         check=lambda n, i=index: f"review.event.{i}" in n)
        self.invoke("saved_prepare", "review.repeat")
        self.observe("saved_setup", page=4, phase="Ready",
                     check=lambda n: n.get("review.return", {}).get("enabled") is True)
        self.shot("b-saved-setup.png")
        self.ui.message(self.hwnd, 7)
        self.invoke("saved_start", "lesson.command.13")
        self.observe("saved_finished", page=4, phase="Finished", values={7: 2})
        self.invoke("saved_return", "review.return")
        self.observe("saved_returned", page=2, phase="Finished",
                     check=lambda n: "review.event.7" in n)
        self.shot("b-saved-return.png")
        self.invoke("b_to_current", "review.current")
        self.observe("b_current", page=0, phase="Finished",
                     check=lambda n: n.get("review.save", {}).get("enabled") is False)
        self.deny("b_resave_denied", "review.save")
        self.observe("b_resaved", page=0, phase="Finished")
        self.checkpoint("b_after_saved_return", "b_after_saved_exported", 4, b)
        self.close()
        self.client.finish(); self.client = None
        self.evidence["passed"] = True

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected,
            child_exit_code=self.process.poll() if self.process else None,
            pid=self.process.pid if self.process else None, hwnd=int(self.hwnd) if self.hwnd else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                self.owned()
                state.update(phase=self.phase(), values={str(k): self.metric(k) for k in METRICS},
                             review={str(k): self.review(k) for k in review.REVIEW_KEYS})
            except Exception as error:
                state["readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def finish(self):
        if self.client is not None:
            try:
                self.client.cleanup()
            except Exception as error:
                self.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
        if self.process is not None and self.process.poll() is None:
            try:
                self.process.kill(); self.process.wait(timeout=10)
            except Exception as error:
                self.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
        for stream in self.logs:
            stream.close()
        self.evidence["duration_ms"] = round((time.monotonic() - self.started) * 1000)
        self.evidence["produced_files"] = inventory(self.output)
        write(self.output / "native.json", self.evidence)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "proof-commit"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--bootstrap-token", required=True)
    parser.add_argument("--supervisor-pid", required=True, type=int)
    args = parser.parse_args()
    owner = bootstrap(sys.stdin.buffer.readline(4097), args.bootstrap_token, args.supervisor_pid, os.getpid())
    from retained import source_binding
    source_binding(ROOT, args.proof_commit)
    proof = Proof(args.exe, args.bank, args.output, args.proof_commit, owner)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = f"{type(error).__name__}: {error}"
        proof.evidence["failure_state"] = proof.failure_state()
    finally:
        proof.finish()
    if not proof.evidence["passed"]:
        print(json.dumps(dict(native_passed=False, failure=proof.evidence["failure"]), ensure_ascii=False))
        return 2
    result = verify_native(proof.output, proof.evidence)
    print(json.dumps(result, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
