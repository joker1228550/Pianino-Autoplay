#!/usr/bin/env python3
"""Ordinary Learning entry and nested return on the original nine-note fixture.

Uses a real isolated Studio window. Navigation never starts the clock; the
one scored performance is started explicitly through its native Assist panel.
The saved source Player must survive both direct and nested review visits.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import traceback
import time

from accessibility_receipt import require
from browser_window import MAIN_CLASS
from learning_startup_probe import initial_document_probe
from accessibility_window import Client
from assist_owner_window import AssistPanel
from assist_owner_receipt import PANEL_CLASS
from attempt_review_receipt import fixture_bytes
from learning_selection_window import SelectionLearning
from studio_owner_workflow_window import Proof as OwnerProof


class Proof(SelectionLearning, OwnerProof):
    def wait(self, test, why, seconds=8, expected=None):
        if why != "initial document":
            return super().wait(test, why, seconds, expected)
        events = self.evidence.setdefault("initial_document_probe_timeouts", [])
        started = time.monotonic()
        def same_owner():
            return (self.process is not None and self.process.poll() is None
                    and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd])
        def observed():
            ready = initial_document_probe(test, same_owner, events)
            elapsed = time.monotonic() - started
            if events:
                events[-1].setdefault("elapsed_at_timeout_s", elapsed)
            if ready:
                self.evidence["initial_document_ready_s"] = elapsed
                return elapsed <= seconds
            return False
        return super().wait(observed, why, seconds, expected)

    def phase(self):
        return self.ui.text(self.hwnd).split(" | ")[-1].strip()

    def review(self, key):
        return self.ui.message(self.hwnd, 0x816a, key)

    def failure_state(self):
        state = super().failure_state()
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state["startup_document"] = {str(key): self.metric(key) for key in (695, 697, 690)}
                state["learning"] = {str(key): self.metric(key) for key in (0, 12, 43, 316, 740, 741, 981)}
                state["review"] = {str(key): self.review(key) for key in range(15)}
            except Exception as error:
                state["learning_readback_error"] = f"{type(error).__name__}: {error}"
        return state

    def quiet(self, step, *, source=None):
        require(self.metric(740) in (0, 4, 5), "navigation started the real transport: " + step)
        require(self.metric(43) == 0 and self.sound(141) in (-1, 0),
                "navigation started audition or game: " + step)
        if source is not None:
            actual = (self.metric(0), self.metric(316), self.metric(741), self.metric(740))
            require(actual == source, "source player/cue/duration/run was replaced: " + step)
            require(self.metric(981) == 0, "temporary training owner survived Back: " + step)
        else:
            require(self.metric(0) == 0 and self.metric(741) == 0,
                    "prepared learning changed the idle clock/run: " + step)
        self.evidence["observations"].append(dict(step=step, frame=self.metric(0),
            duration=self.metric(316), run_id=self.metric(741), player_phase=self.metric(740),
            training=self.metric(981), source_restored=source is not None))

    def source_snapshot(self):
        return (self.metric(0), self.metric(316), self.metric(741), self.metric(740))

    def learning(self, step):
        self.invoke("studio.learning", step)
        rows = self.until(step + " visible", lambda n: "learning.step.4" in n)
        require(rows["learning.step.2"]["enabled"] and rows["learning.step.4"]["enabled"],
                "opened source still requires a previous Assist performance")
        return rows

    def back_to_source(self, step, source):
        self.invoke("review.back", step)
        self.until(step + " source", lambda n: "studio.mode.automatic" in n and self.metric(981) == 0)
        self.quiet(step, source=source)

    def local_retry_returns_source(self, label, interrupted=False):
        source = self.source_snapshot()
        score = tuple(self.metric(key) for key in (1, 2, 3, 5, 7, 8, 20))
        require(source[3] == 5 and source[2] > 0 and self.metric(12) == 1,
                "local retry did not retain a real completed source")
        self.invoke("lesson.command.13", label + " prepare fragment")
        self.until(label + " setup", lambda n: "lesson.command.13" in n and self.metric(12) == 2)
        require(self.source_snapshot() == source, "fragment setup changed the source player")
        self.invoke("lesson.command.13", label + " explicit Start")
        if interrupted:
            self.until(label + " playing", lambda n: self.phase() == "Playing"
                       and n.get("studio.stop", {}).get("enabled") is True)
            self.invoke("studio.stop", label + " explicit Stop")
            self.until(label + " stopped", lambda n: self.phase() == "Stopped"
                       and n.get("lesson.command.66", {}).get("enabled") is True)
        else:
            self.until(label + " completed", lambda n: self.phase() == "Finished"
                       and self.metric(12) == 3
                       and n.get("lesson.command.66", {}).get("enabled") is True)
        self.invoke("lesson.command.66", label + " return to source review")
        rows = self.until(label + " original review", lambda n: self.metric(12) == 1
                          and "lesson.command.13" in n)
        require(self.source_snapshot() == source,
                "Return fabricated a finished UI over a reset source player")
        require(tuple(self.metric(key) for key in (1, 2, 3, 5, 7, 8, 20)) == score,
                "local retry overwrote the source score, speed or detailed events")
        require(not rows.get("review.save", {}).get("enabled", True),
                "Return forgot that the original detail was already saved")
        self.evidence["observations"].append(dict(step=label,
            interrupted=interrupted, source=list(source), restored=list(self.source_snapshot()),
            score=list(score), original_detail_still_saved=True))
        self.capture(label + ".png")

    def run(self):
        self.evidence.update(schema="pianino.learning-entry.native.v3",
            scope="selected notes and direct fragment, retained completed Assist, explicit local retry and Stop, history to exact saved review, nested return",
            physical_sound=False, physical_input=False, full_acceptance=False)
        work = self.output / "work"
        work.mkdir()
        self.practice = work / "Practice"
        self.extra_environment = {"PIANINO_PRACTICE_DIR": str(self.practice)}
        source = fixture_bytes()
        self.midi = work / "Original-nine-note-exercise.mid"
        self.midi.write_bytes(source)
        self.evidence["fixture_sha256"] = sha256(source).hexdigest()
        self.work = work  # Preserve the startup work path even before sizing.
        self.launch(work, work / "desktop-settings.v1")
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind ordinary Studio", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        rows = self.until("ordinary source", lambda n: "studio.learning" in n)
        require(self.metric(981) == 0, "fixture started with Assist already enabled")
        if "Virtual Piano" not in rows["studio.mapping"]["name"]:
            self.invoke("studio.mapping", "choose compatible Virtual Piano layout")
            self.until("compatible layout", lambda n: "Virtual Piano" in n["studio.mapping"]["name"])
        self.call("nonzero original cue", "range", id="studio.seek", number=0.125)
        self.wait(lambda: self.metric(0) > 0, "selected original cue")
        saved_source = self.source_snapshot()
        self.quiet("original cue before direct Learning", source=saved_source)
        self.selected_learning(saved_source)
        self.learning("direct fragment from ordinary source")
        self.invoke("learning.step.2", "open fragment setup without Assist Start")
        self.until("actual fragment setup", lambda n: "lesson.command.13" in n and self.metric(12) == 2)
        self.quiet("fragment setup is silent")
        self.capture("direct-fragment.png")
        self.back_to_source("cancel fragment", saved_source)

        self.learning("direct started fragment from ordinary source")
        self.invoke("learning.step.2", "prepare nested local fragment")
        self.until("nested local setup", lambda n: "lesson.command.13" in n and self.metric(12) == 2)
        self.invoke("lesson.command.13", "start the direct local fragment")
        self.until("nested local playing", lambda n: self.phase() == "Playing"
                   and n.get("studio.stop", {}).get("enabled") is True)
        self.invoke("studio.stop", "stop the direct local fragment")
        self.until("nested local stopped", lambda n: self.phase() == "Stopped"
                   and n.get("lesson.command.66", {}).get("enabled") is True)
        self.invoke("lesson.command.66", "return to the retained Learning setup")
        self.until("retained Learning setup", lambda n: self.metric(12) == 2 and "review.back" in n)
        self.quiet("returned Learning setup kept its idle player")
        self.back_to_source("leave started direct local fragment", saved_source)

        self.learning("direct saved list from ordinary source")
        from practice_history_window import (HistoryPanel, Proof as HistoryProof,
                                             PANEL_CLASS as HISTORY_CLASS)

        def saved_history(step, count):
            self.invoke("learning.step.4", step)
            self.wait(lambda: len(self.ui.find(self.process, HISTORY_CLASS)) == 1, step + " window", 20)
            hwnd = self.ui.find(self.process, HISTORY_CLASS)[0]
            panel = HistoryPanel(self.process, hwnd, self.hwnd)
            panel.geometry()
            self.call(step + " bind", "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))
            self.history_native = True
            self.invoke("1002", step + " saved details section")
            self.wait(lambda: self.ui.message(hwnd, 0x81e9, 0) == 0
                      and self.ui.message(hwnd, 0x81e9, 1) == 1
                      and self.ui.message(hwnd, 0x81e9, 2) == count, step + " loaded", 20)
            return panel, HistoryProof.read(self, step + " actual controls")

        history, rows = saved_history("open saved list without Assist Start", 0)
        require(not rows["1013"]["enabled"] and "Подробных разборов пока нет" in rows["202"]["name"],
                "new profile invented a saved performance")
        self.quiet("empty saved list is silent", source=saved_source)
        self.evidence["captures"].append(history.capture(self.output / "empty-saved-list.png"))
        self.invoke("1014", "close empty history")
        self.wait(lambda: not self.ui.find(self.process, HISTORY_CLASS), "history closed", 20)
        self.call("bind after empty history", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.history_native = False
        rows = self.until("empty history returned", lambda n: "learning.step.6" in n or "studio.mode.automatic" in n)
        if "learning.step.6" in rows:
            self.invoke("learning.step.6", "return from empty history to Studio")
        self.until("empty history source", lambda n: "studio.mode.automatic" in n and self.metric(981) == 0)
        self.quiet("empty history preserved source", source=saved_source)

        # Produce one real completed attempt through the ordinary explicit
        # Start. With no human attacks its missed notes form actual problems.
        self.call("reset source cue for explicit take", "range", id="studio.seek", number=0)
        self.invoke("studio.mode.assisted", "prepare full local Assist")
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, "ordinary Assist choices", 20)
        panel = AssistPanel(self.process, self.ui.find(self.process, PANEL_CLASS)[0], self.hwnd)
        self.call("bind ordinary Assist", "bind-native-settings", pid=self.process.pid, hwnd=int(panel.hwnd))
        self.assist_native = True
        self.until("explicit Start available", lambda n: n.get("1006", {}).get("enabled") is True)
        self.invoke("1006", "explicit full performance Start")
        self.wait(lambda: not self.ui.find(self.process, PANEL_CLASS), "ordinary choices retired", 20)
        self.call("rebind Studio after Start", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.assist_native = False
        self.wait(lambda: self.phase() == "Finished", "actual completed fixture performance", 40)
        require(self.metric(7) > 0 and self.metric(20) > 0, "no scored misses were recorded")
        completed = dict(hits=self.metric(1), wrong=self.metric(2), misses=self.metric(7), events=self.metric(20))
        rows = self.learning("completed attempt from Learning")
        require(rows["learning.step.3"]["enabled"], "completed result missing from Learning")
        self.invoke("learning.step.3", "open the completed result")
        self.until("completed review", lambda n: n.get("review.save", {}).get("enabled") is True
                   and self.metric(12) == 1)
        self.capture("completed-review.png")
        self.invoke("review.save", "explicitly retain completed detail")
        self.until("completed detail committed", lambda n: self.review(1) == 0
                   and not n.get("review.save", {}).get("enabled", True)
                   and n.get("review.saved", {}).get("enabled") is True)
        details = list((self.practice / "AttemptReviews").glob("*.pnreview"))
        require(len(details) == 1, "explicit save did not create exactly one detail")
        original_detail = details[0].read_bytes()
        self.evidence["completed_attempt"] = completed
        self.retain(details[0], "completed-detail.pnreview")
        self.local_retry_returns_source("local-completed-return")
        self.local_retry_returns_source("local-stopped-return", interrupted=True)
        require(details[0].read_bytes() == original_detail,
                "local retry changed the original saved detail")
        self.invoke("review.back", "close completed result")
        self.until("completed studio", lambda n: "studio.mode.automatic" in n)
        self.completed_selection_learning(details[0])
        self.invoke("studio.mode.automatic", "return to ordinary automatic preview")
        self.until("ordinary preview again", lambda n: self.metric(981) == 0 and "studio.learning" in n)
        self.call("nonzero cue before nested saved visit", "range", id="studio.seek", number=0.25)
        self.wait(lambda: self.metric(0) > 0, "nested original cue")
        saved_source = self.source_snapshot()
        self.quiet("original cue before nested saved visit", source=saved_source)

        self.learning("direct existing saved review without Assist")
        history, rows = saved_history("read saved reviews from an ordinary source", 1)
        require(rows["1013"]["enabled"], "matching source lost the existing saved-repeat route")
        self.quiet("history retained the exact source cue", source=saved_source)
        self.invoke("1013", "open retained completed detail in Learning")
        self.wait(lambda: not self.ui.find(self.process, HISTORY_CLASS), "selected history closed", 20)
        self.call("bind selected Learning", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.history_native = False
        rows = self.until("retained detail", lambda n: "review.context" in n and self.review(0) == 2)
        require(rows["review.repeat"]["enabled"], "same source/profile saved repeat refused")
        event = self.review(5)
        problem = self.review(12)
        receipt = tuple(self.review(key) for key in range(6, 12))
        self.quiet("saved detail is read-only")
        self.capture("direct-saved-detail.png")
        self.invoke("review.repeat", "prepare nested saved fragment")
        self.until("nested setup", lambda n: n.get("review.return", {}).get("enabled") is True
                   and self.review(0) == 4)
        self.quiet("nested fragment is silent")
        self.capture("nested-fragment.png")
        self.invoke("review.return", "return to exact retained detail")
        self.until("retained detail restored", lambda n: "review.context" in n and self.review(0) == 2)
        require(self.review(5) == event and self.review(12) == problem
                and tuple(self.review(key) for key in range(6, 12)) == receipt,
                "saved return changed the selected event/problem")
        require(details[0].read_bytes() == original_detail, "saved repeat rewrote its receipt")
        self.quiet("nested return kept the idle owner")
        self.invoke("review.current", "leave saved detail")
        self.until("outer setup restored", lambda n: "review.back" in n and self.review(0) == 0)
        self.back_to_source("leave outer Learning owner", saved_source)
        require(self.midi.read_bytes() == source, "Learning changed the original MIDI")
        require(details[0].read_bytes() == original_detail, "Learning changed saved detail")
        self.capture("source-restored.png")
        self.close()
        self.evidence["passed"] = True


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit, "assist")
    try:
        proof.run()
    except BaseException:
        proof.evidence["failure"] = traceback.format_exc()
        proof.evidence["failure_state"] = proof.failure_state()
        if proof.process is not None and proof.process.poll() is None and proof.hwnd:
            try:
                proof.capture("failure.png")
            except Exception as error:
                proof.evidence["failure_capture_error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        if proof.process is not None and proof.process.poll() is None:
            try:
                proof.close()
            except BaseException:
                proof.process.kill()
                proof.process.wait(timeout=10)
        if proof.client is not None:
            proof.client.cleanup()
        (proof.output / "learning-entry.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
