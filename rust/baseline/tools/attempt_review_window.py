#!/usr/bin/env python3
"""Short owned-window save/reopen/delete proof for selected practice details.

Usage: python -B attempt_review_window.py EXE BANK OUTPUTDIR COMMIT [--standalone]
The nine-note MIDI is synthetic. Product actions use UIA, and six synthetic
keyboard strikes use the existing owned HWND path against the real test clock.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from appearance_receipt import origin
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_transfer_inputs import inventory as font_inventory
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from attempt_review_receipt import (FLAGS, FRAMES, HIT_TIMES, METRICS, REVIEW_KEYS, ROOT,
    SCHEMA, SIZE, SUBDIR, fixture_bytes, geometry, ranking_bytes, sources,
    verify, negative_controls, saved_action_ready, summary)

REVIEW = 0x816a


class Proof(NativeProof):
    def __init__(self, exe, bank, output, commit, *, standalone=False):
        self.exe, self.bank = (Path(p).resolve(strict=True) for p in (exe, bank))
        parent = Path(output).resolve(strict=True)
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "attempt-review exact source required")
        self.output = parent / SUBDIR
        self.output.mkdir()
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, cleanup_errors=[],
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(), clean_exits=0,
            processes=[], process_exits=[], commands=[], observations=[], captures=[],
            source_files=[], files=[], strikes=[], preservation=[],
            main_window_bound=not standalone, origin="focused-inputs" if standalone else "main-window",
            fixture_clocked_output=True, **dict.fromkeys(FLAGS, False))
        if standalone:
            raw = (parent.parent / "inputs.json").read_bytes()
            inputs = parse_json(raw)
            self.evidence["worker_sha256"] = sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
            require(font_inventory(self.exe.parent / "fonts") == inputs.get("fonts")
                    and sha256((self.exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest() == inputs.get("loader_sha256"),
                    "attempt-review prepared assets differ")
            name, key = "focused-inputs.json", "focused_inputs"
        else:
            raw = (parent / "window-check.json").read_bytes()
            name, key = "parent-window-check.json", "parent_proof"
        retained = self.output / name
        retained.write_bytes(raw)
        self.evidence[key] = self.file_row(retained)
        origin(self.output, self.evidence, self.exe, self.bank, commit)
        names = sources()
        stream = subprocess.check_output(["git", "cat-file", "--batch"],
            input="".join(f"{commit}:{name}\n" for name in names).encode(), cwd=ROOT)
        cursor = 0
        for name in names:
            end = stream.index(b"\n", cursor); header = stream[cursor:end].split()
            require(len(header) == 3 and header[1] == b"blob", "uncommitted attempt-review source: " + name)
            size = int(header[2]); cursor = end + 1
            data = stream[cursor:cursor+size]; cursor += size + 1
            require(data == (ROOT / name).read_bytes(), "uncommitted attempt-review source: " + name)
            self.evidence["source_files"].append(dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest()))
        require(cursor == len(stream), "attempt-review source stream bound")

    @staticmethod
    def file_row(path):
        data = path.read_bytes()
        return dict(file=path.name, bytes=len(data), sha256=sha256(data).hexdigest())

    def owned(self):
        require(self.process is not None and self.process.poll() is None and self.hwnd,
                "attempt-review process exited")
        pid = W.DWORD()
        require(self.ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and self.ui.is_window(self.hwnd), "attempt-review ownership changed")

    def phase(self):
        self.owned()
        return self.ui.text(self.hwnd).split(" | ")[-1].strip()

    def review(self, key):
        self.owned()
        return self.ui.message(self.hwnd, REVIEW, key)

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def invoke(self, label, identity):
        self.call(label, "invoke", id=identity)

    def launch(self, label):
        self.label = label
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work / "Local"), APPDATA=str(self.work / "Roaming"),
            PIANINO_PRACTICE_DIR=str(self.practice), PIANINO_LIBRARY_DIR=str(self.work / "Music"),
            PIANINO_RECOVERY_DIR=str(self.work / "Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"))
        self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", "--layout", "studio",
            "--part", "easy", str(self.bank), str(self.midi)], cwd=self.exe.parent, env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "attempt-review owned window", 25)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous attempt-review window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690)
                  and self.metric(70) == 9 and self.metric(8) == 8 and self.phase() == "Ready",
                  "attempt-review short practice startup", 25)
        self.resize(*SIZE)
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd), ci=True))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.call(label + "_bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))

    def observe(self, step, *, page=None, check=None, phase=None):
        self.wait(lambda: (page is None or self.review(0) == page) and self.review(1) == 0
                  and (phase is None or self.phase() == phase), step, 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            nodes = tree(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes)
                break
            time.sleep(.025)
        else:
            raise ValueError("attempt-review visible state did not settle: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        review = {str(key): self.review(key) for key in REVIEW_KEYS}
        self.evidence["observations"].append(dict(step=step, process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), phase=self.phase(),
            values=values, review=review))
        require(values["43"] == 0, "attempt-review started audition")
        return nodes

    def shot(self, name):
        require(name in FRAMES, "unexpected attempt-review capture")
        self.capture(name)
        item = self.evidence["captures"][-1]
        item.update(bytes=(self.output / name).stat().st_size, step=self.evidence["observations"][-1]["step"],
            command=len(self.evidence["commands"]), pid=self.process.pid, hwnd=int(self.hwnd))

    def strike(self, ms):
        wanted, end = ms * 441 // 10, time.monotonic() + 10
        while (before := self.metric(0)) < wanted:
            self.owned()
            require(time.monotonic() < end, "attempt-review playback clock stalled")
            time.sleep(.01 if wanted - before > 4400 else .002)
        self.owned()
        down = 1 | (16 << 16)  # Physical-position Q (C4 in Studio), owned messages only.
        up = down | (1 << 30) | (1 << 31)
        self.ui.message(self.hwnd, 0x100, 0x51, down)
        self.ui.message(self.hwnd, 0x101, 0x51, up)
        self.evidence["strikes"].append(dict(pid=self.process.pid, hwnd=int(self.hwnd), key=0x51,
            planned_ms=ms, before_frame=before, after_frame=self.metric(0), physical=False,
            scan=16, keydown_lparam=down, keyup_lparam=up, message="WM_KEYDOWN/WM_KEYUP"))

    def preserve(self, step):
        paths = {"summary": self.practice / "practice.pnh",
                 "record": self.practice / "Records/neon-performance-results3187.json",
                 "record_backup": self.practice / "Records/neon-performance-results3187.json.bak"}
        row = dict(step=step, files={})
        for key, path in paths.items():
            require(path.is_file() and not path.is_symlink(), "missing preserved practice data: " + key)
            name = f"{step}-{key}.bin"
            self.retain(path, name)
            row["files"][key] = self.evidence["files"][-1]
        self.evidence["preservation"].append(row)

    def detail_path(self):
        entries = list((self.practice / "AttemptReviews").glob("*.pnreview"))
        require(len(entries) == 1 and not entries[0].is_symlink(), "attempt-review expected one detail")
        return entries[0]

    def saved(self, prefix):
        self.invoke(prefix + "_lesson", "studio.lesson")
        self.wait(lambda: self.metric(12) in (1, 2), prefix + " current review")
        self.invoke(prefix + "_saved", "review.saved")
        self.observe(prefix + "_list", page=1, check=lambda nodes: "review.open" in nodes and "review.item.0" in nodes)
        self.invoke(prefix + "_open", "review.open")
        return self.observe(prefix + "_detail", page=2, check=lambda nodes: "review.context" in nodes)

    def close(self):
        self.owned()
        row = dict(label=self.label, pid=self.process.pid, code=0)
        super().close()
        self.evidence["process_exits"].append(row)

    def run(self, work):
        self.work, self.practice = work, work / "Practice"
        records = self.practice / "Records"
        records.mkdir(parents=True)
        for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
            (records / name).write_bytes(ranking_bytes())
        self.midi = work / "attempt-review.mid"
        self.midi.write_bytes(fixture_bytes())
        self.retain(self.midi, "original.mid")
        self.launch("record")
        self.observe("record_ready", page=0, phase="Ready")
        self.ui.message(self.hwnd, 7)
        self.invoke("record_play", "studio.play")
        self.wait(lambda: self.phase() == "Playing", "attempt-review real playback")
        for ms in HIT_TIMES:
            self.strike(ms)
        self.observe("record_finished", page=0, phase="Finished")
        require(self.metric(1) == 6 and self.metric(2) == 0 and self.metric(7) == 2
                and self.metric(20) == 8, "attempt-review short performance result")
        self.wait(lambda: (self.practice / "practice.pnh").exists(), "attempt-review actual summary")
        self.preserve("finished")
        self.invoke("record_lesson", "studio.lesson")
        live = self.observe("live_review", page=0, check=lambda nodes: "review.save" in nodes)
        self.shot("review-live.png")
        self.invoke("save_details", "review.save")
        self.wait(lambda: self.review(1) == 0 and len(list((self.practice / "AttemptReviews").glob("*.pnreview"))) == 1,
                  "attempt-review explicit detail saved", 20)
        self.retain(self.detail_path(), "saved-detail.pnreview")
        self.evidence["detail_name"] = self.detail_path().name
        # UIA Invoke acknowledges a queued action. The file can appear before
        # the main thread consumes its completion, so busy/file reads alone
        # cannot authorize the next action. Retry only this fresh UIA read.
        self.observe("record_saved_ready", page=0, phase="Finished",
                     check=lambda nodes: saved_action_ready(nodes, live))
        self.invoke("record_saved", "review.saved")
        self.observe("record_list", page=1, check=lambda nodes: "review.item.0" in nodes)
        self.invoke("record_open", "review.open")
        self.observe("saved_detail", page=2, check=lambda nodes: "review.context" in nodes)
        self.shot("review-saved.png")
        self.preserve("saved")
        self.invoke("completed_exercise_prepare", "review.repeat")
        self.observe("completed_exercise_setup", page=4, phase="Ready",
                     check=lambda nodes: nodes.get("review.return", {}).get("enabled") is True)
        self.invoke("completed_exercise_return", "review.return")
        self.observe("completed_exercise_returned", page=2, phase="Finished")
        self.shot("review-completed-return.png")
        self.preserve("completed_return")
        self.close()

        self.launch("reopen")
        self.observe("reopen_ready", page=0, phase="Ready")
        self.saved("reopen")
        for index in range(1, 8):
            self.invoke(f"reopen_next_{index}", "review.event-next")
            self.observe(f"reopen_event_{index}", page=2,
                         check=lambda nodes, at=index: f"review.event.{at}" in nodes)
        self.shot("review-reopened.png")
        self.retain(self.detail_path(), "reopened-detail.pnreview")
        self.preserve("reopened")

        # Preparation alone must not start audio or create a new attempt. The
        # selected historical detail and its event cursor survive the visit.
        self.invoke("exercise_prepare", "review.repeat")
        self.observe("exercise_setup", page=4, phase="Ready",
                     check=lambda nodes: nodes.get("review.return", {}).get("enabled") is True)
        self.shot("review-exercise-setup.png")
        self.invoke("exercise_back_without_start", "review.return")
        self.observe("exercise_returned", page=2, phase="Ready",
                     check=lambda nodes: "review.event.7" in nodes)
        self.preserve("prepared_return")

        # A separate normal Start plays only this short local exercise. No
        # synthetic hits are sent: its two expected attacks become two misses.
        self.invoke("exercise_prepare_again", "review.repeat")
        self.observe("exercise_play_setup", page=4, phase="Ready")
        self.ui.message(self.hwnd, 7)
        self.invoke("exercise_explicit_start", "lesson.command.13")
        self.observe("exercise_finished", page=4, phase="Finished",
                     check=lambda nodes: nodes.get("review.return", {}).get("enabled") is True)
        self.shot("review-exercise-finished.png")
        self.wait(lambda: len(summary((self.practice / "practice.pnh").read_bytes())) == 2,
                  "separate local exercise summary", 20)
        self.preserve("exercise_finished")
        self.invoke("exercise_back_after_finish", "review.return")
        self.observe("exercise_play_returned", page=2, phase="Ready",
                     check=lambda nodes: "review.event.7" in nodes)
        self.shot("review-exercise-returned.png")
        self.retain(self.detail_path(), "exercise-detail.pnreview")
        self.preserve("exercise_returned")
        self.close()

        self.midi.write_bytes(fixture_bytes(True))
        self.retain(self.midi, "changed.mid")
        self.launch("changed")
        self.observe("changed_ready", page=0, phase="Ready")
        self.saved("changed")
        self.shot("review-mismatch.png")
        refusal = self.call("changed_repeat_denied", "invoke", id="review.repeat", allow_error=True)
        require(refusal.get("ok") is False and refusal.get("error") ==
                "System.Windows.Automation.ElementNotEnabledException",
                "changed saved context allowed a new exercise")
        self.observe("changed_repeat_refused", page=2, phase="Ready")
        self.retain(self.detail_path(), "mismatch-detail.pnreview")
        self.preserve("mismatch")
        self.invoke("delete_proposal", "review.delete")
        self.observe("delete_confirm", page=3, check=lambda nodes: "review.confirm-delete" in nodes)
        self.shot("review-delete.png")
        self.invoke("delete_cancel", "review.cancel-delete")
        self.observe("delete_cancelled", page=2)
        self.retain(self.detail_path(), "cancelled-detail.pnreview")
        self.invoke("delete_again", "review.delete")
        self.observe("delete_confirm_again", page=3)
        self.invoke("delete_confirm_action", "review.confirm-delete")
        self.observe("deleted_list", page=1, check=lambda nodes: "review.item.0" not in nodes)
        require(not list((self.practice / "AttemptReviews").glob("*.pnreview")), "attempt-review detail not removed")
        self.evidence["remaining_details"] = []
        self.preserve("deleted")
        self.close()
        self.client.finish(); self.client = None
        self.evidence["passed"] = True

    def failure_state(self):
        result = dict(step=self.waiting_for, expected=self.expected,
                      child_exit=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                result.update(phase=self.phase(), review={str(k): self.review(k) for k in REVIEW_KEYS},
                              values={str(k): self.metric(k) for k in METRICS})
            except Exception as error:
                result["readback_error"] = f"{type(error).__name__}: {error}"
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "commit"):
        parser.add_argument(name)
    parser.add_argument("--standalone", action="store_true")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, standalone=args.standalone)
    with tempfile.TemporaryDirectory(prefix="pianino-attempt-review-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.client is not None:
                try: proof.client.cleanup()
                except Exception as error: proof.evidence["cleanup_errors"].append(f"client: {type(error).__name__}: {error}")
            if proof.process is not None and proof.process.poll() is None:
                try: proof.process.kill(); proof.process.wait(timeout=10)
                except Exception as error: proof.evidence["cleanup_errors"].append(f"process: {type(error).__name__}: {error}")
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    result = verify(proof.output, proof.exe, proof.bank, args.commit, require_main_window=not args.standalone)
    result["negative_controls"] = negative_controls(proof.output, proof.exe, proof.bank, args.commit)
    (proof.output / "readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
