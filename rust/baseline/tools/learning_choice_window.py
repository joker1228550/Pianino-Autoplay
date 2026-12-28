"""Actual accepted Assist choice -> restart -> direct Learning -> exact source return.

The same two cases run against an unchanged baseline or candidate executable.
Product and harness commits are bound separately. A baseline succeeds only by
reproducing Medium/fixed/100 while both previously accepted choices stay intact.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import subprocess
import traceback

from accessibility_receipt import parse_json, require
from assist_owner_window import Proof as AssistProof
from draft_transfer_inputs import inventory as font_inventory
from learning_choice_receipt import (BASELINE, CASES, DEFAULT, native_choice,
                                     stored_choice, validate_case, verify)

ROOT = Path(__file__).resolve().parents[3]
SOURCES = (
    "rust/crates/neon/src/win/lesson.rs",
    "rust/crates/neon/src/win/assist_settings.rs",
    "rust/crates/neon/src/win/source.rs",
    "rust/crates/neon/src/win/practice_history.rs",
    "rust/crates/neon/src/win/accessibility/lesson.rs",
    "rust/crates/neon/src/canvas/lesson.rs",
    "rust/crates/neon/src/training.rs",
    "rust/crates/neon/src/training/entry.rs",
    "rust/crates/neon/src/training/setup.rs",
    "rust/crates/neon/src/training/setup/preferences.rs",
    "rust/crates/neon/src/training/saved_clip.rs",
    "rust/crates/neon/src/desk.rs",
    "rust/crates/neon/src/runtime.rs",
)
HARNESS = (
    "rust/baseline/tools/learning_choice_window.py",
    "rust/baseline/tools/learning_choice_receipt.py",
    "rust/baseline/tools/test_learning_choice_receipt.py",
    ".github/workflows/pianino-learning-choice.yml",
)


def inventory(root, commit, names):
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() == commit,
            "Product source checkout differs from the requested commit")
    rows = []
    for name in names:
        raw = (root / name).read_bytes()
        require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=root),
                "Uncommitted proof input: " + name)
        rows.append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))
    return rows


class LearningChoiceFlow:
    def learning_source(self, label, layout="studio", from_game=False):
        self.launch(label)
        self.observe(label + "-home", check=lambda n: "home.music" in n)
        self.invoke(label + "-library", "home.music")
        self.observe(label + "-library-ready", check=lambda n: "library.song.43" in n)
        self.invoke(label + "-song", "library.song.43")
        self.observe(label + "-source", phase="Ready", check=lambda n:
                     "studio.learning" in n and self.metric(981) == 0 and self.metric(70) == 9)
        if layout == "virtual":
            self.invoke(label + "-virtual-layout", "studio.mapping")
            self.observe(label + "-virtual-ready", check=lambda n:
                         "Virtual Piano" in n.get("studio.mapping", {}).get("name", ""))
        self.call(label + "-cue", "range", id="studio.seek", number=0.125)
        self.wait(lambda: self.metric(0) > 0, label + " nonzero original cue")
        if from_game:
            source = [self.metric(key) for key in (0, 316, 741, 740, 981)]
            self.invoke(label + "-game-place", "studio.place.game")
            self.observe(label + "-game-settings", phase="Ready", check=lambda n:
                         "p09.back" in n)
            self.invoke(label + "-leave-game-settings", "p09.back")
            self.observe(label + "-game-source-draft", phase="Ready", check=lambda n:
                         "game.back" in n)
            self.invoke(label + "-leave-game-draft", "game.back")
            self.observe(label + "-game-place-ready", phase="Ready", check=lambda n:
                         n.get("studio.place.game", {}).get("selected") is True
                         and n.get("studio.learning", {}).get("enabled") is True)
            require([self.metric(key) for key in (0, 316, 741, 740, 981)] == source
                    and self.sound(141) in (-1, 0),
                    "Cancelled Game setup changed or started the original source")

    def learning_choice_visit(self, label, expected, *, layout="studio", from_game=False,
                              mode="candidate", seed=None):
        self.learning_source(label, layout, from_game)
        accepted = self.preference.read_bytes()
        self.retain(self.preference, label + "-preference-before.bin")
        preference_before = self.evidence["files"][-1]
        original = sha256(self.midi.read_bytes()).hexdigest()
        source = [self.metric(key) for key in (0, 316, 741, 740, 981)]
        self.invoke(label + "-learning", "studio.learning")
        self.observe(label + "-learning-ready", check=lambda n:
                     n.get("learning.step.2", {}).get("enabled") is True)
        entry = len(self.evidence["commands"]) + 1
        self.invoke(label + "-fragment", "learning.step.2")
        self.observe(label + "-setup", phase="Ready", check=lambda n:
                     "lesson.command.1795" in n and self.metric(981) == 1 and self.metric(12) == 2)
        prepared = dict(choice=[bool(self.metric(29)), self.metric(11), self.metric(5)],
                        desk_speed=self.metric(18), frame=self.metric(0), run_id=self.metric(741),
                        phase=self.metric(740), training=self.metric(981), audition=self.metric(43),
                        game=self.sound(141))
        self.capture(label + "-setup.png")
        self.invoke(label + "-difficulty", "lesson.command.1795")
        self.bind_panel(label + "-difficulty-bind")
        nodes = self.observe(label + "-actual-choice", phase="Ready", check=lambda n:
                             bool(n.get("1001", {}).get("selection_names"))
                             and bool(n.get("1003", {}).get("selection_names"))
                             and n.get("1006", {}).get("enabled") is True)
        ordinal = self.evidence["observations"][-1]["command"]
        self.evidence["captures"].append(self.panel.capture(self.output / (label + "-choice.png")))
        row = dict(case=label, expected=list(expected), layout=layout,
                   source_before=source, source_before_sha256=original, prepared=prepared,
                   panel_snapshot=ordinal, actual=list(native_choice(nodes)),
                   owner_pid=self.process.pid, owner_hwnd=int(self.hwnd),
                   preference_before=preference_before, learning_entry=entry, **(seed or {}))
        self.evidence.setdefault("learning_choices", []).append(row)
        self.panel_close(label + "-cancel-difficulty", 1007)
        self.observe(label + "-setup-returned", phase="Ready", check=lambda n: "review.back" in n)
        self.invoke(label + "-back", "review.back")
        self.observe(label + "-source-returned", phase="Ready", check=lambda n:
                     "studio.learning" in n and self.metric(981) == 0
                     and n.get("studio.place.game" if from_game else "studio.place.computer", {}).get("selected") is True)
        row["source_after"] = [self.metric(key) for key in (0, 316, 741, 740, 981)]
        row["source_after_sha256"] = sha256(self.midi.read_bytes()).hexdigest()
        self.retain(self.preference, label + "-preference-after.bin")
        row["preference_after"] = self.evidence["files"][-1]
        self.close()
        validate_case(row, mode, accepted, self.preference.read_bytes(), nodes)
        require(self.preference.read_bytes() == accepted, "Shutdown rewrote the accepted choice")
        return row


class Proof(LearningChoiceFlow, AssistProof):
    def __init__(self, exe, bank, output, source_root, product_commit, harness_commit, mode):
        super().__init__(exe, bank, output, harness_commit)
        self.source_root, self.product_commit = source_root, product_commit
        harness = self.evidence.pop("source_files") + inventory(ROOT, harness_commit, HARNESS)
        product = inventory(source_root, product_commit, SOURCES)
        require(mode in ("baseline", "candidate")
                and product_commit == (BASELINE if mode == "baseline" else harness_commit),
                "The exact baseline/candidate source is required")
        inputs_path = self.output.parent / "inputs.json"
        inputs = parse_json(inputs_path.read_bytes())
        require(inputs.get("commit") == product_commit
                and inputs.get("exe_sha256") == self.evidence["exe_sha256"]
                and inputs.get("bank_sha256") == self.evidence["bank_sha256"]
                and inputs.get("worker_sha256") == sha256(self.exe.with_name("pianino-profile.exe").read_bytes()).hexdigest()
                and inputs.get("fonts") == font_inventory(self.exe.parent / "fonts")
                and inputs.get("loader_sha256") == sha256((self.exe.parent / "WebView2Loader.dll").read_bytes()).hexdigest()
                and inputs.get("full_corpus") is False and inputs.get("user_playlist") is False,
                "Prepared product binaries/assets differ from their exact source-only receipt")
        self.retain(inputs_path, "product-inputs.json")
        inputs_receipt = self.evidence["files"][-1]
        self.evidence.update(schema="pianino.learning-choice.native.v1", mode=mode,
            commit=product_commit, product_commit=product_commit, harness_commit=harness_commit,
            source_files=product, product_source_files=product, harness_source_files=harness,
            inputs_receipt=inputs_receipt,
            product_source_unchanged=False, learning_choices=[], passed=False,
            scope="two accepted local choices after restart, silent direct Learning and exact source return")
        self.mode = mode
        self.preference = None

    def launch(self, label):
        super().launch(label, assist_profile=self.preference)

    def accept(self, label, expected):
        self.preference = self.output / "accepted" / label / "assist-settings.v1"
        fixed, level, speed = expected
        self.ordinary(label + "-accept")
        self.choose(label + "-choose-mode", 1001, level if fixed else 5)
        if not fixed:
            self.choose(label + "-choose-ceiling", 1002, level)
        self.choose(label + "-choose-speed", 1003, (50, 70, 85, 100).index(speed))
        selected = self.choices(label + "-chosen", level if fixed else 5, level, (50, 70, 85, 100).index(speed))
        require(native_choice(selected) == expected, "Accepted native preview differs from the intended choice")
        seed_panel = self.evidence["observations"][-1]["command"]
        start = len(self.evidence["commands"]) + 1
        self.panel_close(label + "-accepted-start", 1006)
        self.observe(label + "-accepted-playing", phase="Playing")
        require(self.metric(741) > 0 and self.metric(981) == 1, "Accepted choice never started its take")
        stop = len(self.evidence["commands"]) + 1
        self.invoke(label + "-accepted-stop", "studio.stop")
        self.observe(label + "-accepted-stopped", phase="Stopped")
        require(stored_choice(self.preference.read_bytes(), "studio") == expected,
                "The ordinary native Start did not save the requested choice")
        seed = dict(accepted_start=start, accepted_stop=stop, seed_pid=self.process.pid,
                    seed_panel_snapshot=seed_panel)
        self.close()
        return seed

    def run(self):
        for label, expected in CASES:
            seed = self.accept(label, expected)
            self.learning_choice_visit(label, expected, mode=self.mode, seed=seed)
        self.client.finish()
        self.evidence["product_source_unchanged"] = (
            inventory(self.source_root, self.product_commit, SOURCES) == self.evidence["product_source_files"])
        require(self.evidence["product_source_unchanged"], "Product source changed during native proof")
        self.evidence.update(execution_completed=True, passed=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "output", "source_root"):
        parser.add_argument(name, type=Path)
    parser.add_argument("product_commit")
    parser.add_argument("harness_commit")
    parser.add_argument("--mode", required=True, choices=("baseline", "candidate"))
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.output, args.source_root.resolve(strict=True),
                  args.product_commit, args.harness_commit, args.mode)
    try:
        proof.run()
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
            waiting_for=proof.waiting_for, traceback=traceback.format_exc())
        raise
    finally:
        proof.cleanup()
    result = verify(proof.output)
    import json
    (proof.output / "readback.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
