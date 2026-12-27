#!/usr/bin/env python3
"""Real K01 navigation through UIA search and the existing route handlers.

All source notes are the original nine-note technical fixture. Opening a
destination never authorizes Start; one completed review is produced by a
separate native Start button. No physical keyboard, audio or game is claimed.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import traceback

from accessibility_receipt import require
from accessibility_window import Client
from assist_owner_receipt import PANEL_CLASS
from assist_owner_window import AssistPanel
from attempt_review_receipt import fixture_bytes
from browser_window import MAIN_CLASS
from help_receipt import search_edit_ready
from help_window import Proof as KeyboardProof
from learning_entry_window import Proof as LearningProof

ROOT = Path(__file__).resolve().parents[3]
SOURCE_FILES = (
    "rust/crates/neon/src/shortcuts.rs", "rust/crates/neon/src/shortcut_bindings.rs",
    "rust/crates/neon/src/win/shortcuts.rs", "rust/crates/neon/src/canvas/shortcuts.rs",
    "rust/crates/neon/src/win/accessibility/scene.rs", "rust/crates/neon/src/win/accessibility/actions.rs",
    "rust/crates/neon/src/win/studio_mode.rs", "rust/crates/neon/src/win/lesson.rs",
    "rust/crates/neon/src/win/assist_settings.rs", "rust/crates/neon/src/win/manual.rs",
    "rust/crates/neon/src/win/practice_history.rs", "rust/crates/neon/src/win/practice_history/reader.rs",
    "rust/crates/neon/src/win/practice_history/ui.rs", "rust/crates/neon/src/win/rehearsal.rs",
    "rust/crates/neon/src/win/accessibility/rehearsal.rs", "rust/crates/neon/src/canvas/rehearsal.rs",
    "rust/crates/neon/src/training/entry.rs", "rust/crates/neon/src/win/source.rs",
    "rust/baseline/tools/k01_search_window.py", "rust/baseline/tools/learning_entry_window.py",
    "rust/baseline/tools/studio_owner_workflow_window.py", "rust/baseline/tools/desktop_settings_window.py",
    "rust/baseline/tools/accessibility_window.py", "rust/baseline/tools/accessibility_client.cs",
    "rust/baseline/tools/help_window.py", "rust/baseline/tools/help_receipt.py",
    "rust/baseline/tools/practice_history_window.py",
    "rust/baseline/tools/browser_window.py", "rust/baseline/tools/recognition_window.py",
    "rust/baseline/tools/attempt_review_receipt.py", ".github/workflows/pianino-k01-search.yml",
)


class Proof(LearningProof):
    def owned(self):
        # The shared Help keyboard harness calls this before attaching its
        # queue. This stage owns one foreground Studio and no native dialog.
        require(self.process is not None and self.process.poll() is None
                and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd]
                and self.ui.get_foreground() == self.hwnd and self.ui.enabled(self.hwnd),
                "K01 keyboard target is not the owned foreground Studio")

    def pin_sources(self):
        commit = self.evidence["commit"]
        require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT).decode().strip() == commit,
                "K01 proof requires the exact checked-out commit")
        self.evidence["source_files"] = []
        for name in SOURCE_FILES:
            data = (ROOT / name).read_bytes()
            require(data == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "uncommitted K01 source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def bindings(self, draft=False):
        return [self.metric(126 if draft else 122, i) for i in range(self.metric(127))]

    def query(self, step, value, target):
        if self.metric(120) != 1:
            self.invoke("studio.controls", step + " open controls")
            self.until(step + " controls", lambda n: "controls.find" in n)
        if self.metric(133) != 1:
            self.invoke("controls.find", step + " open search")
            self.until(step + " search field", lambda n: n.get("controls.find", {}).get("value") == "")
        self.call(step + " query", "set-value", id="controls.find", text=value)
        rows = self.until(step + " result", lambda n: target in n
                          and n["controls.find"].get("value") == value)
        self.check_visible(step + " route", rows, (target,))
        require(self.bindings() == self.original_bindings and self.metric(124) == -1,
                "search changed live bindings or began key capture")
        return rows

    def close_search(self, step):
        self.key(27)
        self.until(step + " editor", lambda n: self.metric(120) == 1 and self.metric(133) == 0)
        self.key(27)
        return self.until(step + " Studio", lambda n: self.metric(120) == 0 and "studio.seek" in n)

    def refused(self, step, query, target, text, source):
        before = self.bindings(draft=True)
        self.invoke(target, step + " invoke")
        rows = self.until(step + " retained search", lambda n: n.get("controls.find", {}).get("value") == query
                          and text in n.get("screen.status", {}).get("name", ""))
        require(target in rows and self.bindings(draft=True) == before,
                "refusal lost the current result or bindings draft")
        self.quiet(step, source=source)
        self.evidence["observations"].append(dict(step=step + " refusal", query=query,
            status=rows["screen.status"]["name"], draft=before, live=self.bindings()))

    def assist_panel(self, step):
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, step, 20)
        panel = AssistPanel(self.process, self.ui.find(self.process, PANEL_CLASS)[0], self.hwnd)
        panel.geometry()
        self.call(step + " bind", "bind-native-settings", pid=self.process.pid, hwnd=int(panel.hwnd))
        self.assist_native = True
        self.until(step + " explicit Start", lambda n: n.get("1006", {}).get("enabled") is True
                   and n.get("1007", {}).get("enabled") is True)
        return panel

    def close_assist(self, step, key):
        self.invoke(str(key), step)
        self.wait(lambda: not self.ui.find(self.process, PANEL_CLASS), step + " retired", 20)
        self.call(step + " bind Studio", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.assist_native = False

    def history_from_search(self, step, source):
        from practice_history_window import (HistoryPanel, Proof as HistoryProof,
                                             PANEL_CLASS as HISTORY_CLASS)
        self.query(step, "история и прогресс", "controls.open-practice-history")
        self.invoke("controls.open-practice-history", step + " explicit navigation")
        self.wait(lambda: len(self.ui.find(self.process, HISTORY_CLASS)) == 1, step + " actual window", 20)
        hwnd = self.ui.find(self.process, HISTORY_CLASS)[0]
        panel = HistoryPanel(self.process, hwnd, self.hwnd)
        panel.geometry()
        self.call(step + " bind", "bind-native-settings", pid=self.process.pid, hwnd=int(hwnd))
        self.history_native = True
        self.wait(lambda: self.ui.message(hwnd, 0x81e9, 0) == 0, step + " loaded", 20)
        rows = HistoryProof.read(self, step + " actual controls")
        require(rows["1014"]["enabled"] and not rows["1013"]["enabled"],
                "search history invented an exercise from an empty store")
        self.quiet(step + " source and transport retained", source=source)
        self.evidence["captures"].append(panel.capture(self.output / (step + ".png")))
        self.invoke("1014", step + " close")
        self.wait(lambda: not self.ui.find(self.process, HISTORY_CLASS) and self.ui.enabled(self.hwnd),
                  step + " owner restored", 20)
        self.call(step + " bind source", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.history_native = False
        self.quiet(step + " return retained", source=source)
        require(self.bindings() == self.original_bindings, "history search changed live bindings")

    def run(self):
        self.evidence.update(schema="pianino.k01-search.native.v1",
            scope="typed navigation, refusal atomicity, source cue and focus, explicit completed review",
            physical_sound=False, physical_input=False, physical_game=False, full_acceptance=False,
            keyboard=[], native_ctrl_k_tested=False,
            ctrl_k_scope="owned GUI modifier state and paired native key messages; physical input is not claimed")
        self.pin_sources()
        work = self.output / "work"
        work.mkdir()
        self.extra_environment = {"PIANINO_PRACTICE_DIR": str(work / "Practice")}
        self.midi = work / "Original-nine-note-exercise.mid"
        source_bytes = fixture_bytes()
        self.midi.write_bytes(source_bytes)
        self.evidence["fixture_sha256"] = sha256(source_bytes).hexdigest()
        self.launch(work, work / "desktop-settings.v1")
        self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call("bind ordinary Studio", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        rows = self.until("ordinary source", lambda n: "studio.mapping" in n)
        if "Virtual Piano" not in rows["studio.mapping"]["name"]:
            self.invoke("studio.mapping", "explicit Virtual Piano layout")
            self.until("Virtual layout", lambda n: "Virtual Piano" in n["studio.mapping"]["name"])
        self.original_bindings = self.bindings()
        self.call("select source cue", "range", id="studio.seek", number=.125)
        self.wait(lambda: self.metric(0) == 5513, "0.125 second source cue at 44100 Hz")
        source = self.source_snapshot()
        # Reuse the existing owned keyboard harness, including its bounded
        # confirmation and finally restoration/detachment of modifier state.
        require(self.ui.foreground(self.hwnd), "cannot foreground owned K01 Studio")
        self.call("focus source seek before Ctrl+K", "focus", id="studio.seek")
        self.until("source seek focused before Ctrl+K", lambda n: n["studio.seek"]["focused"])
        KeyboardProof.chord(self, "direct search Ctrl+K", 0x4b,
                            lambda: self.metric(120) == 1 and self.metric(133) == 1,
                            ctrl=True, target=self.hwnd)
        self.until("Ctrl+K search Edit provider ready", lambda n:
                   search_edit_ready(n.get("controls.find"), self.process.pid)
                   and n["controls.find"].get("value") == "")
        self.query("native Ctrl+K result", "учить фрагмент", "controls.open-fragment")
        self.capture("ctrl-k-search.png")
        KeyboardProof.chord(self, "direct search one Escape", 27,
                            lambda: self.metric(120) == 0, target=self.hwnd)
        self.until("single Escape restored focused source seek", lambda n:
                   n.get("studio.seek", {}).get("focused") is True and self.metric(120) == 0)
        self.quiet("Ctrl+K and one Escape kept source seek and cue", source=source)
        require(len(self.evidence["keyboard"]) == 2 and all(
            event["pid"] == self.process.pid and event["restored"] and event["detached"]
            and event["confirmed"] for event in self.evidence["keyboard"]),
            "K01 native shortcut did not restore its owned modifier state")
        self.evidence["native_ctrl_k_tested"] = True
        self.capture("ctrl-k-source-restored.png")
        # UIA may legitimately focus an invoked button before InvokePattern.
        # Establish that exact visible control as the return destination,
        # independently of the retained nonzero timeline cue.
        self.call("focus source controls", "focus", id="studio.controls")
        self.until("controls focused before search", lambda n: n["studio.controls"]["focused"])
        self.query("assistance synonym", "помощь", "controls.open-assisted")
        self.capture("search-route.png")
        rows = self.close_search("cancel search")
        require(rows["studio.controls"]["focused"], "closing search lost the original control focus")
        self.quiet("search cancel kept focus and source cue", source=source)

        query = "разбор завершённой игры"
        self.query("no completed attempt", query, "controls.open-completed-review")
        self.refused("missing completed attempt", query, "controls.open-completed-review",
                     "Завершённого разбора пока нет", source)
        self.close_search("close unavailable result")

        self.invoke("studio.controls", "edit bindings explicitly")
        self.until("binding editor", lambda n: "controls.group.0" in n)
        self.invoke("controls.group.0", "transport bindings")
        self.invoke("controls.clear.0", "prepare unsaved binding change")
        self.wait(lambda: self.metric(139) == 1 and self.metric(126, 0) == 0, "dirty bindings draft")
        self.query("dirty source route", "учить фрагмент", "controls.open-fragment")
        self.refused("dirty draft", "учить фрагмент", "controls.open-fragment",
                     "Сначала сохраните или отмените изменения клавиш", source)
        self.capture("dirty-refusal.png")
        self.key(27)
        self.until("dirty editor retained", lambda n: n.get("controls.undo", {}).get("enabled") is True)
        self.invoke("controls.undo", "undo only the unsaved binding change")
        self.wait(lambda: self.metric(139) == 0 and self.bindings(draft=True) == self.original_bindings,
                  "original bindings draft restored")
        self.key(27)
        self.until("original Studio after dirty refusal", lambda n: "studio.seek" in n)
        self.quiet("dirty refusal and Undo kept original source", source=source)

        self.query("direct fragment", "учить фрагмент", "controls.open-fragment")
        self.key(13)
        self.until("actual fragment setup", lambda n: "lesson.command.13" in n and self.metric(12) == 2)
        self.quiet("search fragment prepared without Start")
        self.capture("fragment-setup.png")
        self.back_to_source("return from searched fragment", source)

        self.query("direct saved reviews", "сохранённые разборы", "controls.open-saved-reviews")
        self.invoke("controls.open-saved-reviews", "open actual saved list")
        self.until("actual empty saved list", lambda n: "review.empty" in n and self.review(0) == 1)
        self.quiet("search saved list prepared without Start")
        self.capture("saved-list.png")
        self.invoke("review.back", "leave searched list")
        self.until("outer searched setup", lambda n: "lesson.command.13" in n and self.review(0) == 0)
        self.back_to_source("return from searched saved list", source)

        self.history_from_search("searched-history", source)
        self.until("history returned to original Studio", lambda n: "studio.seek" in n)
        self.query("MIDI rehearsal route", "запись дубля", "controls.open-rehearsal")
        self.invoke("controls.open-rehearsal", "open actual MIDI input choices")
        self.until("actual unarmed rehearsal", lambda n: "rehearsal.open" in n and "rehearsal.back" in n)
        require(self.ui.message(self.hwnd, 0x8153, 60) == 1
                and self.ui.message(self.hwnd, 0x8153, 69) == 0,
                "search rehearsal started recording or comparison")
        self.quiet("rehearsal route retained source and cue", source=source)
        self.capture("searched-rehearsal.png")
        self.invoke("rehearsal.back", "leave searched MIDI setup")
        self.until("MIDI setup returned to source", lambda n: "studio.seek" in n)
        self.quiet("MIDI setup return retained source", source=source)

        self.query("manual route", "ручной режим", "controls.open-manual")
        self.invoke("controls.open-manual", "open actual manual page")
        self.until("actual manual page", lambda n: "manual.back" in n and self.metric(140) == 0)
        self.quiet("manual setup kept a stopped clock")
        self.capture("manual-setup.png")
        self.invoke("manual.back", "return from searched manual mode")
        self.until("manual source restored", lambda n: "studio.seek" in n)
        self.quiet("manual return kept original source", source=source)

        self.query("automatic route", "автоматический режим", "controls.open-automatic")
        self.invoke("controls.open-automatic", "choose automatic explicitly")
        self.until("actual automatic mode", lambda n: n.get("studio.mode.automatic", {}).get("selected") is True)
        self.quiet("automatic mode did not Start", source=source)
        self.query("learning overview", "обзор обучения", "controls.open-learning")
        self.invoke("controls.open-learning", "open actual Learning overview")
        self.until("actual Learning overview", lambda n: "learning.step.4" in n)
        self.quiet("Learning overview did not Start", source=source)
        self.invoke("learning.step.6", "return from Learning overview")
        self.until("Learning overview source", lambda n: "studio.seek" in n)

        self.query("assisted route", "полуавтомат", "controls.open-assisted")
        self.invoke("controls.open-assisted", "open native Assist setup")
        panel = self.assist_panel("real Assist setup")
        self.quiet("Assist setup preserves source before confirmation", source=source)
        self.evidence["captures"].append(panel.capture(self.output / "assist-setup.png"))
        self.close_assist("cancel native Assist setup", 1007)
        self.until("Assist cancel restored Studio", lambda n: "studio.seek" in n)
        self.quiet("Assist cancellation kept original source", source=source)

        self.query("explicit completed route preparation", "ASSIST", "controls.open-assisted")
        self.invoke("controls.open-assisted", "prepare an actual complete attempt")
        self.assist_panel("explicit native performance settings")
        self.close_assist("explicit Start for completed result", 1006)
        self.wait(lambda: self.phase() == "Finished", "actual completed technical attempt", 40)
        require(self.metric(7) > 0 and self.metric(20) > 0, "completed result has no real scored events")
        finished = self.source_snapshot()
        finished_counts = (self.metric(7), self.metric(20))
        self.query("completed result", "разбор завершённой игры", "controls.open-completed-review")
        self.invoke("controls.open-completed-review", "open actual completed review")
        self.until("actual completed review", lambda n: "review.save" in n and self.metric(12) == 1)
        require(self.source_snapshot() == finished and self.metric(43) == 0,
                "opening completed review restarted or replaced the scored take")
        self.capture("completed-review.png")
        self.invoke("review.back", "return from completed review")
        # A completed Assist take keeps its scoring owner. Its ordinary
        # timeline is visible, but seek is intentionally available only
        # outside practice; Back must retain this exact finished take.
        self.until("completed Assist source", lambda n:
                   n.get("studio.mode.assisted", {}).get("selected") is True
                   and n.get("studio.play", {}).get("name") == "Повторить"
                   and "studio.lesson" in n and "review.back" not in n and "studio.seek" not in n
                   and self.metric(12) == 0 and self.metric(981) == 1)
        require(self.source_snapshot() == finished, "completed review Back changed the finished take")
        require((self.metric(7), self.metric(20)) == finished_counts,
                "completed review Back changed the retained score or event journal")
        self.evidence["observations"].append(dict(step="completed Assist source retained",
            frame=finished[0], duration=finished[1], run_id=finished[2], player_phase=finished[3],
            training=self.metric(981), misses=finished_counts[0], events=finished_counts[1]))
        self.capture("completed-source-restored.png")
        require(self.midi.read_bytes() == source_bytes and self.bindings() == self.original_bindings,
                "search routes changed original file bytes or live bindings")
        self.close()

        empty = self.output / "empty"
        empty.mkdir()
        self.extra_environment = {"PIANINO_PRACTICE_DIR": str(empty / "Practice")}
        self.launch(empty, empty / "desktop-settings.v1", song=False)
        self.call("bind empty Home", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.until("actual empty Home", lambda n: "navigation.settings" in n and self.metric(315) == 1)
        self.original_bindings = self.bindings()
        self.invoke("navigation.settings", "search without source")
        self.until("empty Home controls", lambda n: "controls.find" in n)
        self.query("missing source", "учить фрагмент", "controls.open-fragment")
        source = self.source_snapshot()
        self.refused("missing source", "учить фрагмент", "controls.open-fragment", "Сначала откройте композицию", source)
        self.capture("missing-source-refusal.png")
        self.query("missing MIDI source", "запись дубля", "controls.open-rehearsal")
        self.refused("missing MIDI source", "запись дубля", "controls.open-rehearsal",
                     "Сначала откройте композицию", source)
        self.history_from_search("home-searched-history", source)
        self.until("history returned to empty Home", lambda n: "home.music" in n and self.metric(315) == 1)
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
        (proof.output / "k01-search.json").write_text(
            json.dumps(proof.evidence, ensure_ascii=False, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
