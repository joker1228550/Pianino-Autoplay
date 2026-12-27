#!/usr/bin/env python3
"""Native R2 navigation and ordinary personal Assist, using an original exercise.

Usage: python -B r2_personal_assist_window.py EXE BANK OUTPUT COMMIT INPUTS
The normal profile-picker action uses its documented CI path environment. No
external composition, model or corpus is fetched. Retained PNGs come from the
owned application window; synthetic measurement data is not real user skill.
"""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import struct
import subprocess
import time
import traceback

from accessibility_receipt import parse_json, require, tree
from accessibility_window import Client
from assist_owner_window import Proof as AssistProof, window_owner
from attempt_review_receipt import fixture_bytes
from browser_window import MAIN_CLASS, Win32
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from recognition_window import is_enabled
from r2_personal_assist_receipt import (CAPTURES, FLAGS, METRIC, SCHEMA, assessment_playing, assessment_ready, assist_entry, digest,
    canonical_preferences, completed_library_history, geometry, invalid_selection, learning_assist, learning_cancel_preserved, learning_prepared, native_tree, playing_studio, preferences, preview, skill_bytes,
    source_binding, source_tree)
from r2_personal_assist_inputs import CI_BANK_FIXTURE, CORRUPT_MIDI, VARIANT_TITLE, variant_bytes

METRICS = (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 140, 141, 286, 315, 316, 400, 402, 404,
           690, 691, 692, 693, 694, 695, 697, 719, 790, 791, 792, 793, 981)


class Proof(AssistProof):
    def __init__(self, exe, bank, output, commit, inputs, *, variant_data=None):
        self.exe, self.bank, inputs = (Path(p).resolve(strict=True) for p in (exe, bank, inputs))
        self.output = Path(output).resolve()
        self.output.mkdir(parents=True, exist_ok=False)
        self.ui, self.process, self.hwnd, self.client, self.panel = Win32(), None, None, None, None
        self.kind, self.waiting_for, self.expected = "studio", "initialization", {}
        self.started = time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, tree=source_tree(commit),
            execution_completed=False, exe_sha256=digest(self.exe.read_bytes()),
            bank_sha256=digest(self.bank.read_bytes()), clean_exits=0,
            processes=[], process_exits=[], launch_attempts=[], commands=[], observations=[], captures=[],
            source_files=source_binding(commit), files=[], cleanup_errors=[],
            preference_checks=[], owned_keys=[], fixture_clocked_output=True,
            picker_environment_fixture=True, synthetic_bank=True, **dict.fromkeys(FLAGS, False))
        supplied = parse_json(inputs.read_bytes())
        require(all(supplied.get(key) == self.evidence[key] for key in ("commit", "exe_sha256", "bank_sha256"))
                and supplied.get("midi_sha256") == digest(fixture_bytes()), "native R2 executable/input mismatch")
        self.retain(inputs, "focused-inputs.json")
        self.work = self.output / "work/profile"
        self.practice, self.music = self.work / "Practice", self.work / "Music"
        self.music.mkdir(parents=True)
        self.practice.mkdir()
        self.midi = self.music / "Original nine-note exercise.mid"
        self.midi.write_bytes(fixture_bytes())
        self.variant = self.music / (VARIANT_TITLE + ".mid")
        self.corrupt = self.music / "ZZ corrupt local fixture.mid"
        self.variant.write_bytes(variant_bytes() if variant_data is None else variant_data)
        self.corrupt.write_bytes(CORRUPT_MIDI)
        index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 46, 3, 0))
        for ident, title, path in ((43, "Original nine-note exercise", self.midi),
                                  (44, VARIANT_TITLE, self.variant), (45, "ZZ corrupt local fixture", self.corrupt)):
            index.extend(struct.pack("<QB", ident, 0) + sha256(path.read_bytes()).digest())
            for value in (title, str(path)):
                encoded = value.encode("utf-8")
                index.extend(struct.pack("<I", len(encoded)) + encoded)
        (self.music / "music.pnlib").write_bytes(index + sha256(index).digest())
        self.profile = self.work / "measured-skill.json"
        self.profile.write_bytes(skill_bytes())
        self.preference = self.work / "Local/PianinoStudio/NeonPreview/assist-settings.v1"
        self.retain(self.midi, "original.mid")
        self.retain(self.variant, "variant.mid")
        self.retain(self.corrupt, "corrupt.mid")
        self.retain(self.profile, "skill-initial.json")

    def environment(self):
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work / "Local"), APPDATA=str(self.work / "Roaming"),
            PIANINO_PRACTICE_DIR=str(self.practice), PIANINO_LIBRARY_DIR=str(self.music),
            PIANINO_RECOVERY_DIR=str(self.work / "Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"),
            PIANINO_ASSIST_PREFERENCES=str(self.preference), PIANINO_SKILL_INPUT=str(self.profile),
            PIANINO_CI_BANK_FIXTURE=CI_BANK_FIXTURE, RUST_BACKTRACE="1")
        return env

    def launch(self, label):
        self.label = label
        env = self.environment()
        args = [str(self.exe), "--ci", "--extended-keys", "--layout", "virtual", str(self.bank)]
        stdout, stderr = self.output / (label + "-stdout.log"), self.output / (label + "-stderr.log")
        with stdout.open("xb") as out, stderr.open("xb") as err:
            self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env, stdout=out, stderr=err)
        self.evidence["launch_attempts"].append(dict(label=label, pid=self.process.pid, args=args,
            stdout=stdout.name, stderr=stderr.name, ci_bank_fixture=CI_BANK_FIXTURE))
        self.wait(lambda: len(self.ui.find(self.process, MAIN_CLASS)) == 1, "ordinary Home window", 25)
        self.hwnd = self.ui.find(self.process, MAIN_CLASS)[0]
        self.wait(lambda: self.metric(315) == 1 and self.metric(981) == 0, "empty Home without auto-start", 25)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd), args=args))
        if self.client is None:
            self.client = Client(self.output, self.evidence, startup_timeout=45, command_limit=8192)
        self.call(label + "-bind", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.kind, self.panel = "studio", None

    def observe(self, step, *, check=None, phase=None):
        self.wait(lambda: phase is None or self.phase() == phase, step, 20)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            read = native_tree if self.kind == "panel" else tree
            nodes = read(response["result"], self.process.pid) if snapshot_reply(response) else None
            if nodes is not None and (check is None or check(nodes)):
                geometry(nodes, self.size if self.kind == "studio" else None)
                break
            time.sleep(.025)
        else:
            raise ValueError("R2 native visible state did not settle: " + step)
        item = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind=self.kind, size=list(self.size), phase=self.phase(),
            values={str(key): self.metric(key) for key in METRICS}, game_open=self.sound(100),
            project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                for key in range(48, 56)).hex(),
            document_metrics={str(key): self.ui.message(self.hwnd, 0x816a, key) for key in (18, 19)})
        if self.kind == "panel":
            item.update(panel_hwnd=int(self.panel.hwnd), panel_owner=int(window_owner(self.panel.hwnd, 4)),
                parent_enabled=bool(is_enabled(self.hwnd)), panel_size=self.panel.geometry()["client"],
                panel_metrics={str(key): self.ui.message(self.panel.hwnd, METRIC, key) for key in range(1, 11)})
        require(item["values"]["43"] == 0 and item["game_open"] == 0, "unexpected audition or game output")
        self.evidence["observations"].append(item)
        return nodes

    def choices(self, step, mode, level, speed, measured=False, selected=False):
        def ready(nodes):
            try:
                preview(nodes, mode, level, speed, measured, selected)
                return True
            except ValueError:
                return False

        return self.observe(step, check=ready)

    def invalid(self, step, mode):
        def ready(nodes):
            try:
                invalid_selection(nodes, mode)
                return True
            except ValueError:
                return False
        self.observe(step, check=ready)

    def shot(self, name):
        require(name in CAPTURES, "unexpected R2 capture")
        self.owned()
        if self.kind == "panel":
            self.evidence["captures"].append(self.panel.capture(self.output / name))
        else:
            self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output / name).stat().st_size,
            step=self.evidence["observations"][-1]["step"], command=len(self.evidence["commands"]),
            process=self.label, pid=self.process.pid, hwnd=int(self.hwnd), kind=self.kind,
            capture_hwnd=int(self.panel.hwnd if self.kind == "panel" else self.hwnd),
            dpi=int(self.ui.get_dpi(self.panel.hwnd if self.kind == "panel" else self.hwnd)))

    def check_preferences(self, step, expected=None, retain=None):
        stage = self.preference.with_name(self.preference.name + ".writing")
        exists = self.preference.exists()
        row = dict(step=step, command=len(self.evidence["commands"]), exists=exists, stage_exists=stage.exists())
        require(not stage.exists() and exists == (expected is not None), "preference publication timing: " + step)
        if exists:
            raw = self.preference.read_bytes()
            require(canonical_preferences(raw, expected.get("profile", skill_bytes()))
                    == {key: expected[key] for key in ("level", "fixed", "speed")},
                    "unexpected persisted Assist choice/profile: " + step)
            row.update(bytes=len(raw), sha256=digest(raw))
        self.evidence["preference_checks"].append(row)
        if retain:
            self.retain(self.preference, retain)

    def invoke(self, label, identity):
        if self.kind == "studio" and identity.startswith("navigation.") and identity != "navigation.menu":
            # Only the drawn compact menu exposes its destinations. Read the
            # owned tree first, invoke the drawer once, and read it afresh.
            nodes = self.observe(label + "-navigation-before")
            if identity not in nodes:
                require(nodes.get("navigation.menu", {}).get("enabled") is True,
                        "navigation destination has no visible compact menu: " + identity)
                super().invoke(label + "-navigation-menu", "navigation.menu")
                nodes = self.observe(label + "-navigation-drawer", check=lambda n: identity in n)
            require(nodes[identity].get("enabled") is True and nodes[identity].get("offscreen") is False,
                    "navigation destination is not available: " + identity)
        super().invoke(label, identity)

    def prepare(self, label, step, *, learning_preferences=None):
        self.panel_close(label + "-prepare", 1006)
        if learning_preferences is not None:
            def ready_learning(nodes):
                try:
                    learning_prepared(nodes)
                    return self.metric(981) == 1 and self.metric(0) == 0
                except ValueError:
                    return False
            self.observe(label + "-prepared-learning", phase="Ready", check=ready_learning)
            self.check_preferences(label + "-prepared-learning", learning_preferences)
            self.invoke(label + "-return-studio", "learning.back")
        self.observe(step, phase="Ready", check=lambda n:
            n.get("studio.play", {}).get("enabled") is True
            and n.get("studio.mode.semi", {}).get("selected") is True
            and self.metric(981) == 1 and self.metric(0) == 0)
        if learning_preferences is not None:
            self.check_preferences(step, learning_preferences)
        self.invoke(label + "-start", "studio.play")

    def load_library(self):
        self.observe(self.label + "-home", check=lambda n: "home.music" in n)
        self.invoke(self.label + "-open-library", "home.music")
        self.observe(self.label + "-library", check=lambda n: "library.song.43" in n)
        self.invoke(self.label + "-open-song", "library.song.43")
        self.observe(self.label + "-studio", phase="Ready", check=lambda n:
            "studio.mode.semi" in n and self.metric(286) == 43 and self.metric(70) == 9 and not self.metric(981))

    def open_assist(self, label):
        nodes = self.observe(label + "-assist-entry")
        self.invoke(label + "-open-assist", assist_entry(nodes))
        self.bind_panel(label + "-panel-bind")

    def learning(self, step, *, enabled=True, phase=None):
        def ready(nodes):
            try:
                learning_assist(nodes, enabled=enabled)
                return True
            except ValueError:
                return False
        return self.observe(step, check=ready, phase=phase)

    def cancel_from_learning(self, preferences):
        self.invoke("learning-retained-open", "navigation.learning")
        self.learning("learning-retained-before", phase="Stopped")
        before = self.evidence["observations"][-1]
        self.invoke("learning-retained-open-assist", "learning.assist")
        self.bind_panel("learning-retained-panel-bind")
        self.choices("learning-retained-preview", 4, 4, 2, True, False)
        self.panel_close("learning-retained-cancel", 1007)
        self.learning("learning-retained-after", phase="Stopped")
        learning_cancel_preserved(before, self.evidence["observations"][-1])
        self.check_preferences("learning-retained-cancelled", preferences)
        self.invoke("learning-retained-return-studio", "navigation.studio")
        self.observe("learning-retained-studio", phase="Stopped", check=lambda n: "studio.play" in n)
        learning_cancel_preserved(before, self.evidence["observations"][-1])

    def navigation(self):
        self.observe("studio-compact", phase="Ready")
        self.shot("studio-880x520.png")
        self.resize(1366, 768)
        self.observe("studio-wide", phase="Ready")
        self.shot("studio-1366x768.png")
        self.resize()
        self.invoke("open-learning", "navigation.learning")
        self.observe("learning-ready", phase="Ready", check=lambda n:
            "learning.review" in n and not n["learning.review"]["enabled"])
        self.shot("learning-880x520.png")
        self.invoke("return-to-studio", "navigation.studio")
        self.observe("navigation-returned", phase="Ready", check=lambda n: "studio.mode.manual" in n)
        self.invoke("open-local-manual", "studio.mode.manual")
        self.wait(lambda: self.metric(140) == 0 and self.metric(141) == 9, "stopped local manual Guide")
        self.observe("manual-ready")
        self.shot("manual-stopped-880x520.png")
        self.owned()
        self.key(27)
        self.evidence["owned_keys"].append(dict(step="leave-local-manual", key=27, physical=False))
        self.observe("manual-returned", phase="Ready", check=lambda n: "studio.mode.semi" in n and self.metric(140) == -1)

    def empty_assessment(self):
        def ready(nodes):
            try:
                assessment_ready(nodes)
                return True
            except ValueError:
                return False

        def playing(nodes):
            try:
                assessment_playing(nodes)
                return True
            except ValueError:
                return False

        self.invoke("empty-open-learning", "navigation.learning")
        self.learning("empty-learning", enabled=False)
        self.invoke("empty-open-assessment", "learning.assess")
        self.wait(lambda: self.metric(400) == 1 and self.metric(981) == 0, "assessment admission from empty Home")
        self.observe("empty-assessment-ready", check=ready)
        self.shot("assessment-ready-880x520.png")
        self.call("empty-focus-assessment-cancel", "focus", id="learning.assessment.cancel")
        self.observe("empty-assessment-cancel-focused", check=lambda n:
            ready(n) and n["learning.assessment.cancel"].get("focused") is True)
        self.invoke("empty-start-assessment", "learning.assessment.start")
        self.wait(lambda: self.metric(400) == 2 and self.metric(402) == 0 and self.metric(981) == 0,
                  "actual assessment Start after Cancel focus", 20)
        self.observe("empty-assessment-playing", check=playing)
        self.invoke("empty-cancel-assessment", "learning.assessment.cancel")
        self.observe("empty-assessment-cancelled", check=lambda n:
            "learning.assist" in n and self.metric(400) == 0)
        self.invoke("empty-reopen-learning", "navigation.learning")
        self.learning("empty-learning-again", enabled=False)
        self.invoke("empty-reopen-assessment", "learning.assess")
        self.wait(lambda: self.metric(400) == 1 and self.metric(981) == 0, "assessment readmission from empty Home")
        self.observe("empty-assessment-reopened", check=ready)
        self.owned()
        self.key(27)
        self.evidence["owned_keys"].append(dict(step="leave-empty-assessment", key=27, physical=False))
        self.observe("empty-assessment-returned", check=lambda n:
            "learning.assist" in n and self.metric(400) == 0)
        self.invoke("empty-return-studio", "navigation.studio")

    def library_switch(self, adaptive):
        self.resize(1366, 768)
        def list_ready(nodes):
            return ("studio.compact" in nodes and all(nodes.get(f"studio.compact.song.{ident}", {}).get("enabled")
                    and not nodes[f"studio.compact.song.{ident}"]["offscreen"] for ident in (43, 44, 45)))
        self.observe("assist-library-ready", phase="Stopped", check=list_ready)
        installed = self.metric(692)
        self.invoke("assist-library-open-variant", "studio.compact.song.44")
        self.wait(lambda: self.metric(692) == installed+1 and self.metric(286) == 44
                  and self.metric(690) == self.metric(691) == 0, "atomic Assist library source switch", 20)
        self.observe("assist-library-switched", phase="Ready", check=list_ready)
        require(self.metric(0) == 0 and self.metric(981) == 1 and self.metric(404) == 13250,
                "source switch started output or lost the selected profile")
        self.check_preferences("library-switched", adaptive)
        self.shot("assist-library-switched-1366x768.png")
        # Explicitly complete this synthetic take so the refusal must preserve
        # non-empty real attempt history and meaningful score counters.
        self.invoke("assist-library-history-play", "studio.play")
        self.observe("assist-library-playing", phase="Playing")
        self.observe("assist-library-finished", phase="Finished")
        history = self.practice / "practice.pnh"
        self.wait(lambda: history.is_file() and completed_library_history(history.read_bytes()),
                  "completed local Assist history publication", 20)
        self.retain(history, "history-before-library-refusal.bin")
        self.observe("assist-library-before-refusal", phase="Finished", check=list_ready)
        before = self.evidence["observations"][-1]["values"]
        self.invoke("assist-library-open-corrupt", "studio.compact.song.45")
        self.wait(lambda: self.metric(694) == before["694"]+1
                  and self.metric(690) == self.metric(691) == 0 and self.metric(697) == 3,
                  "corrupt library document refusal", 20)
        self.observe("assist-library-refused", phase="Finished", check=list_ready)
        self.check_preferences("library-refused", adaptive)
        self.retain(history, "history-after-library-refusal.bin")
        self.shot("assist-library-refused-1366x768.png")

    def run(self):
        fixed = dict(level=4, fixed=True, speed=85, profile=skill_bytes())
        adaptive = dict(level=1, fixed=False, speed=70, profile=skill_bytes(13.25))
        self.launch("first")
        self.observe("initial-home", check=lambda n: "home.music" in n)
        self.shot("home-880x520.png")
        self.check_preferences("loaded")
        self.empty_assessment()
        self.load_library()
        self.navigation()
        self.open_assist("cancel")
        self.choices("cancel-default", 2, 2, 3)
        # A refused picker result must stay refused through another difficulty
        # selection, until the user explicitly chooses Base or a valid profile.
        self.profile.write_bytes(b'{"Schema":999}\n')
        self.invoke("select-invalid-profile", "1009")
        self.invalid("invalid-selected", 2)
        self.choose("invalid-change-difficulty", 1001, 4)
        self.invalid("invalid-after-difficulty", 4)
        self.check_preferences("invalid-profile")
        self.invoke("clear-invalid-with-base", "1010")
        self.choices("invalid-cleared", 4, 4, 3)
        self.profile.write_bytes(skill_bytes())
        self.choose("cancel-adaptive", 1001, 5)
        self.choose("cancel-ceiling", 1002, 2)
        self.choose("cancel-speed", 1003, 2)
        self.choices("cancel-adaptive-base", 5, 2, 2)
        self.invoke("cancel-select-profile", "1009")
        self.choices("cancel-selected", 5, 2, 2, True, True)
        self.panel_close("cancel-choice", 1007)
        self.observe("cancelled", phase="Ready")
        self.check_preferences("cancelled")

        self.invoke("fixed-open-learning", "navigation.learning")
        self.learning("fixed-learning", phase="Ready")
        self.invoke("fixed-open-assist", "learning.assist")
        self.bind_panel("fixed-panel-bind")
        self.choose("fixed-difficulty", 1001, 4)
        self.choose("fixed-speed", 1003, 2)
        self.choices("fixed-base", 4, 4, 2)
        self.invoke("fixed-select-profile", "1009")
        self.choices("fixed-selected", 4, 4, 2, True, True)
        self.shot("personal-fixed-panel.png")
        self.check_preferences("fixed-preview")
        self.prepare("fixed", "fixed-prepared", learning_preferences=fixed)
        self.observe("fixed-playing", phase="Playing", check=playing_studio)
        self.invoke("fixed-stop", "studio.stop")
        self.observe("fixed-stopped", phase="Stopped")
        self.check_preferences("fixed-started", fixed, "preferences-fixed.bin")
        self.shot("fixed-stopped-880x520.png")
        self.cancel_from_learning(fixed)

        self.open_assist("stale")
        self.choose("stale-adaptive", 1001, 5)
        self.choose("stale-ceiling", 1002, 1)
        self.choose("stale-speed", 1003, 1)
        self.invoke("stale-select-profile", "1009")
        self.choices("stale-selected", 5, 1, 1, True, True)
        self.profile.write_bytes(skill_bytes(13.25))
        self.retain(self.profile, "skill-changed.json")
        self.panel_close("stale-start", 1006)
        self.observe("stale-rejected", phase="Stopped", check=lambda n: self.metric(719) == 1)
        self.check_preferences("stale-rejected", fixed)
        self.open_assist("retained")
        self.choices("retained-fixed", 4, 4, 2, True, False)
        self.choose("adaptive-difficulty", 1001, 5)
        self.choose("adaptive-ceiling", 1002, 1)
        self.choose("adaptive-speed", 1003, 1)
        self.invoke("adaptive-select-profile", "1009")
        self.choices("adaptive-selected", 5, 1, 1, True, True)
        self.shot("personal-adaptive-panel.png")
        self.prepare("adaptive", "adaptive-prepared")
        self.observe("adaptive-playing", phase="Playing")
        self.invoke("adaptive-stop", "studio.stop")
        self.observe("adaptive-stopped", phase="Stopped")
        self.check_preferences("adaptive-started", adaptive, "preferences-adaptive.bin")
        self.resize(1366, 768)
        self.observe("adaptive-stopped-wide", phase="Stopped")
        self.shot("adaptive-stopped-1366x768.png")
        self.resize()
        self.open_assist("replacement")
        self.choose("replacement-difficulty", 1001, 0)
        self.choose("replacement-speed", 1003, 0)
        self.panel_close("cancel-replacement", 1007)
        self.observe("replacement-cancelled", phase="Stopped")
        self.check_preferences("replacement-cancelled", adaptive)
        self.library_switch(adaptive)
        self.close()

        self.launch("restart")
        self.check_preferences("restarted", adaptive, "preferences-restarted.bin")
        self.load_library()
        self.open_assist("restart")
        self.choices("restart-saved", 5, 1, 1, True, False)
        self.shot("restarted-choice-panel.png")
        self.panel_close("restart-cancel", 1007)
        self.observe("restart-cancelled", phase="Ready")
        self.check_preferences("restart-cancelled", adaptive)
        self.retain(self.midi, "source-after.mid")
        self.retain(self.variant, "variant-after.mid")
        self.retain(self.corrupt, "corrupt-after.mid")
        self.retain(self.profile, "skill-after.json")
        self.close()
        self.client.finish()
        self.evidence["execution_completed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    parser.add_argument("inputs", type=Path)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.commit, args.inputs)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc(),
            child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()


if __name__ == "__main__":
    main()
