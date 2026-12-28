#!/usr/bin/env python3
"""Real local exercises: owned key edges, confirmed feedback and retained history.

The application starts at Home and every navigation uses ordinary UIA actions.
The only software key input is paired WM_KEYDOWN/WM_KEYUP to its owned HWND.
Neither the scoring clock nor grades are injected. No physical-input claim.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import time
import traceback

from accessibility_receipt import parse_json, require
from assist_owner_receipt import ROOT, source_binding
from assist_owner_window import Proof as AssistProof
from attempt_review_receipt import fixture_bytes, ranking_bytes, summary
from draft_transfer_inputs import inventory as font_inventory
from fragment_feedback_receipt import EXTRA_SOURCES, SCHEMA, target_frame, verify


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit):
        super().__init__(exe, bank, output, commit)
        self.evidence.update(schema=SCHEMA, passed=False, cases=[], returns=[],
            scope="ordinary direct Learning; same local fragment gain and tempo ladder; history and source preservation")
        self.evidence["source_files"] = self.sources(commit)
        inputs = self.output.parent / "inputs.json"
        receipt = parse_json(inputs.read_bytes())
        require(receipt.get("commit") == commit
                and receipt.get("exe_sha256") == self.evidence["exe_sha256"]
                and receipt.get("bank_sha256") == self.evidence["bank_sha256"]
                and receipt.get("worker_sha256") == sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
                and receipt.get("fonts") == font_inventory(self.exe.parent / "fonts")
                and receipt.get("loader_sha256") == sha256((self.exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
                and receipt.get("full_corpus") is False and receipt.get("user_playlist") is False,
                "Exact source-only executable/assets receipt differs")
        self.retain(inputs, "product-inputs.json")
        self.evidence["inputs"] = self.evidence["files"][-1]

    def sources(self, commit):
        rows = source_binding(commit)
        for name in EXTRA_SOURCES:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "Uncommitted fragment proof source: " + name)
            rows.append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))
        return rows

    def observe(self, step, **kwargs):
        nodes = super().observe(step, **kwargs)
        row = self.evidence["observations"][-1]
        row["status"] = nodes.get("screen.status", {}).get("name")
        row["transport"] = [self.metric(key) for key in (0, 316, 741, 740, 981)]
        row["exercise"] = {str(key): self.metric(key) for key in (14, 15, 16, 18, 19, 23)}
        return nodes

    def shot(self, name):
        self.capture(name)
        row = self.evidence["captures"][-1]
        stage = self.evidence["observations"][-1]
        row.update(bytes=(self.output / name).stat().st_size, step=stage["step"],
                   command=stage["command"], pid=self.process.pid, hwnd=int(self.hwnd), kind=self.kind)

    def source(self, label):
        self.launch(label)
        self.observe(label + "-home", check=lambda n: "home.music" in n)
        self.invoke(label + "-library", "home.music")
        self.observe(label + "-library-ready", check=lambda n: "library.song.43" in n)
        self.invoke(label + "-song", "library.song.43")
        self.observe(label + "-source", phase="Ready", check=lambda n:
                     "studio.learning" in n and self.metric(981) == 0 and self.metric(70) == 9)
        self.call(label + "-cue", "range", id="studio.seek", number=0.125)
        self.wait(lambda: self.metric(0) > 0, label + " original cue")
        self.source_state = [self.metric(key) for key in (0, 316, 741, 740, 981)]
        require(self.source_state[2:] == [0, 0, 0], "Source was not idle before Learning")
        require(self.midi.read_bytes() == fixture_bytes(), "Original synthetic exercise differs")
        self.retain(self.midi, label + "-original.mid")

    def setup(self, label, automatic=False):
        self.invoke(label + "-learning", "studio.learning")
        self.observe(label + "-learning-ready", check=lambda n: "learning.step.2" in n)
        self.invoke(label + "-fragment", "learning.step.2")
        self.observe(label + "-setup", check=lambda n:
                     "lesson.command.13" in n and self.metric(12) == 2)
        for attempt in range(3):
            if self.metric(15) == 211680:
                break
            self.invoke(f"{label}-extend-{attempt}", "lesson.command.187")
            self.observe(f"{label}-extended-{attempt}", check=lambda n: "lesson.command.13" in n)
        for attempt in range(3):
            if self.metric(18) == 70:
                break
            self.invoke(f"{label}-slower-{attempt}", "lesson.command.34")
            self.observe(f"{label}-slowed-{attempt}", check=lambda n: "lesson.command.13" in n)
        if self.metric(23):
            self.invoke(label + "-without-count", "lesson.command.77")
            self.observe(label + "-count-disabled", check=lambda n: "lesson.command.13" in n)
        if automatic:
            for index in range(2):
                self.invoke(f"{label}-target-{index}", "lesson.command.84")
                self.observe(f"{label}-target-ready-{index}", check=lambda n: "lesson.command.13" in n)
        require([self.metric(key) for key in (14, 15, 18, 19, 23)]
                == [0, 211680, 70, 85 if automatic else 0, 0], "Prepared fragment bounds/speed/target differ")
        require([self.metric(key) for key in (0, 741, 740, 981)] == [0, 0, 0, 1],
                "Preparing an exercise started transport")
        self.observe(label + "-prepared", phase="Ready")

    def playing(self, step, speed, previous_run=0):
        self.wait(lambda: self.phase() == "Playing" and self.metric(741) > previous_run
                  and self.metric(5) == speed, step, 20)
        self.observe(step, phase="Playing")
        require(self.evidence["observations"][-1]["status"] == "Воспроизведение",
                "Live scoring announced a completed fact")
        require(self.metric(8) == 8 and self.metric(981) == 1 and self.metric(43) == 0,
                "Real exercise target or ownership differs")
        return self.metric(741)

    def strike(self, step, speed, index, run_id):
        wanted, deadline = target_frame(index, speed), time.monotonic() + 10
        while (before := self.metric(0)) < wanted:
            self.owned()
            require(time.monotonic() < deadline and self.metric(741) == run_id,
                    "Exercise clock stalled or restarted before its input")
            time.sleep(.01 if wanted - before > 4400 else .002)
        require(self.phase() == "Playing" and self.metric(741) == run_id,
                "Owned input escaped its current take")
        down = 1 | (16 << 16)
        up = down | (1 << 30) | (1 << 31)
        self.ui.message(self.hwnd, 0x100, 0x51, down)
        self.ui.message(self.hwnd, 0x101, 0x51, up)
        after = self.metric(0)
        accepted = self.ui.message(self.hwnd, 0x8152, 27, index)
        require(self.metric(1) == index + 1 and self.metric(2) == 0 and accepted >= 0,
                "Key edge did not produce exactly one actual human hit")
        self.evidence["strikes"].append(dict(step=step, index=index, speed=speed, run_id=run_id,
            pid=self.process.pid, hwnd=int(self.hwnd), key=0x51, scan=16,
            target_frame=wanted, before_frame=before, after_frame=after, accepted_frame=accepted,
            physical=False, keydown_lparam=down, keyup_lparam=up, message="WM_KEYDOWN/WM_KEYUP"))

    def history(self, label, count):
        path = self.practice / "practice.pnh"
        def ready():
            try:
                return len(summary(path.read_bytes())) == count
            except (OSError, ValueError):
                return False
        self.wait(ready, label + " committed summaries", 20)
        self.retain(path, label + "-history.pnh")
        return self.evidence["files"][-1]

    def result(self, label, speed, hits, run_id):
        self.observe(label, phase="Finished")
        actual = {str(key): self.metric(key) for key in (1, 2, 3, 5, 7, 8, 20)}
        require([actual[str(key)] for key in (1, 2, 5, 7, 8, 20)] == [hits, 0, speed, 8-hits, 8, 8],
                "Completed fragment score does not match actual supplied key edges")
        return dict(step=label, speed=speed, hits=hits, run_id=run_id,
                    command=self.evidence["observations"][-1]["command"], values=actual)

    def return_source(self, label):
        self.invoke(label + "-return-learning", "lesson.command.66")
        self.observe(label + "-learning-restored", phase="Ready", check=lambda n:
                     self.metric(12) == 2 and "review.back" in n)
        self.invoke(label + "-return-source", "review.back")
        self.observe(label + "-source-restored", phase="Ready", check=lambda n:
                     "studio.learning" in n and self.metric(981) == 0)
        returned = [self.metric(key) for key in (0, 316, 741, 740, 981)]
        require(returned == self.source_state and self.midi.read_bytes() == fixture_bytes(),
                "Exercise return changed the exact original source or cue")
        records = self.practice / "Records"
        for suffix in ("json", "json.bak"):
            path = records / ("neon-performance-results3187." + suffix)
            require(path.read_bytes() == ranking_bytes(), "Local feedback rewrote a fixed record")
            self.retain(path, label + "-record." + suffix)
        self.evidence["returns"].append(dict(step=label, before=self.source_state, after=returned,
            source_sha256=sha256(self.midi.read_bytes()).hexdigest(), records_unchanged=True))
        self.shot(label + "-returned.png")

    def run(self):
        self.source("gain")
        self.setup("gain")
        case = dict(name="gain", attempts=[])
        previous = 0
        for index, hits in enumerate((6, 7)):
            label = f"gain-{hits}"
            self.invoke(label + "-start", "lesson.command.13" if index == 0 else "studio.play")
            run_id = self.playing(label + "-playing", 70, previous)
            for note in range(hits):
                self.strike(label, 70, note, run_id)
            row = self.result(label + "-finished", 70, hits, run_id)
            row["history"] = self.history(label, index + 1)
            case["attempts"].append(row)
            self.shot(label + "-finished.png")
            previous = run_id
        require("На одну ноту больше. Уже 7 из 8" in self.evidence["observations"][-1]["status"],
                "The actual completed UIA result lost the confirmed gain")
        self.invoke("gain-stop-start", "studio.play")
        run_id = self.playing("gain-stop-playing", 70, previous)
        self.strike("gain-stop", 70, 0, run_id)
        self.invoke("gain-explicit-stop", "studio.stop")
        self.observe("gain-stopped", phase="Stopped")
        require("На одну ноту" not in self.evidence["observations"][-1]["status"],
                "Stop announced the preceding completed success")
        case["stopped_history"] = self.history("gain-stopped", 3)
        self.evidence["cases"].append(case)
        self.return_source("gain")
        self.close()

        self.source("ladder")
        self.setup("ladder", automatic=True)
        self.invoke("ladder-start", "lesson.command.13")
        case = dict(name="ladder", attempts=[])
        previous = 0
        for index, speed in enumerate((70, 70, 85, 85)):
            label = f"ladder-{index+1}"
            run_id = self.playing(label + "-playing", speed, previous)
            for note in range(8):
                self.strike(label, speed, note, run_id)
            case["attempts"].append(dict(step=label, speed=speed, hits=8, run_id=run_id))
            previous = run_id
        self.result("ladder-finished", 85, 8, previous)
        require(self.metric(16) == 4 and "Цель достигнута" in self.evidence["observations"][-1]["status"],
                "The original two-clean-repeats ladder rule changed")
        case["history"] = self.history("ladder-finished", 4)
        self.evidence["cases"].append(case)
        self.shot("ladder-finished.png")
        self.return_source("ladder")

        # Whole-song scoring is a separate control: this change publishes no
        # invented fragment fact for an ordinary finished Studio attempt.
        self.invoke("whole-open-assist", "studio.assist")
        self.bind_panel("whole-bind-assist")
        self.choose("whole-adaptive", 1001, 5)
        self.choices("whole-options", 5, 2, 3)
        self.panel_close("whole-start", 1006)
        self.observe("whole-playing", phase="Playing")
        require(self.evidence["observations"][-1]["status"] == "Воспроизведение", "Whole take live status changed")
        self.observe("whole-finished", phase="Finished")
        require(self.evidence["observations"][-1]["status"] == "Завершено", "Ordinary Finished acquired a fragment fact")
        self.shot("whole-finished.png")
        self.close()
        self.client.finish()
        self.evidence["source_preserved"] = self.sources(self.evidence["commit"]) == self.evidence["source_files"]
        require(self.evidence["source_preserved"], "Proof source changed during execution")
        self.evidence.update(execution_completed=True, passed=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()
    result = verify(proof.output)
    (proof.output / "readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
