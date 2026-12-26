#!/usr/bin/env python3
"""Exercise the approved K01 search through its real Windows/UIA owners.

Usage: r2_commands_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Writes OUTPUTDIR/commands. This bounded diagnostic does not claim physical
audio, input, game, packaged acceptance or the outstanding long-duration gate.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from accessibility_receipt import require, tree
from accessibility_window import Client
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from settings_search_receipt import (
    ABSENT, BINDINGS, DOC_KEYS, FIXTURES, ROOT, SOURCE_FILES as SHARED_SOURCES,
)

SCHEMA = "pianino.r2-commands.diagnostic.v1"
SOURCES = tuple(dict.fromkeys((*SHARED_SOURCES, *(
    "rust/crates/neon/src/" + name for name in (
        "studio_shell.rs", "canvas/r2.rs", "win/r2.rs", "win/accessibility/r2.rs",
        "win/assist_settings.rs", "training/setup.rs", "win/import.rs",
        "win/accessibility/import.rs", "win/accessibility/catalog.rs",
        "win/calibrate.rs", "win/calibrate/exercise.rs", "canvas/calibrate/skills.rs",
    )), "rust/baseline/tools/r2_commands_window.py")))
ROUTES = (
    ("студия", "studio", 11, None),
    ("обучение", "learning", 12, None),
    ("Assist", "assist", 13, None),
    ("полуавтомат", "assist", 13, None),
    ("помощь", "assist", 13, None),
    ("оценить уровень", "skill", 14, None),
    ("учить фрагмент", "fragment", 15, "полуавтоматическую"),
    ("сохранённые разборы", "review", 16, "полуавтоматическую"),
    ("вокал", "acapella", 17, "библиотеки"),
    ("моя музыка", "library", 18, None),
    ("открыть каталоги", "catalog", 19, None),
    ("распознать аудио", "recognition", 20, None),
    ("перенести старый профиль", "migration", 21, None),
)
METRICS = (0, 43, *DOC_KEYS, 120, 121, 123, 124, 125, 127, 132, 133,
           134, 135, 136, 137, 138, 139, 190, 315, 317, 318, 400, 404, 405, 981)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.output = Path(output).resolve(strict=True) / "commands"
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "exact committed candidate required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.started, self.waiting_for, self.expected = time.monotonic(), "initialization", {}
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False,
            diagnostic_only=True, native_acceptance=False, production_acceptance=False,
            physical_input=False, physical_sound=False, physical_game=False,
            exe_sha256=digest(self.exe), bank_sha256=digest(self.bank), midi_sha256=digest(self.midi),
            source_files=[], observations=[], captures=[], files=[], commands=[],
            keyboard=[], native_dialogs=[], clean_exits=0)
        for name in SOURCES:
            data = (ROOT / name).read_bytes()
            pinned = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT, timeout=10)
            require(data == pinned, "uncommitted K01 source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(data).hexdigest()))

    def launch(self, work):
        self.work = work
        self.profile = work / "LocalAppData/PianinoStudio/NeonPreview"
        self.profile.mkdir(parents=True)
        self.paths = {}
        for name, raw in FIXTURES.items():
            path = (work if name in ("source.mid", "ready.pianino") else self.profile) / name
            path.write_bytes(raw)
            self.paths[name] = path
            self.retain(path, "before-" + name)
        env = {k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_CATALOG_PROFILE=str(work / "Catalog"),
            PIANINO_RECOVERY_DIR=str(work / "Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DESKTOP_PROFILE=str(self.paths["desktop-settings.v1"]),
            PIANINO_PREPARATION_PROFILE=str(self.paths["preparation-settings.v1"]),
            PIANINO_MIDI_IMPORT_PROFILE=str(self.paths["midi-import-settings.v1"]),
            PIANINO_KEYBOARD_TIMING_PROFILE=str(self.paths["keyboard-timing-settings.v1"]),
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"),
            PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        self.process = subprocess.Popen([str(self.exe), "--ci", str(self.bank), str(self.paths["ready.pianino"])],
            cwd=self.exe.parent, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "K01 owned window", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous owned K01 window")
        self.hwnd = windows[0]
        self.evidence.update(pid=self.process.pid, hwnd=int(self.hwnd))
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690),
                  "K01 synthetic document loaded", 20)
        self.resize(1120, 720)
        self.ui.foreground(self.hwnd)
        self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.call("bind_main", "bind", hwnd=int(self.hwnd), pid=self.process.pid)
        self.original_document = {str(k):self.metric(k) for k in DOC_KEYS}

    def call(self, label, op, **args):
        self.waiting_for = label
        return self.client.call(label, op, **args)

    def invoke(self, label, identity):
        return self.call(label, "invoke", id=identity)

    def read(self, label):
        # UIA publishes a new immutable tree after navigation. Retry only a
        # transient read; an invocation or a value change is never replayed.
        for attempt in range(3):
            response = self.call(label + f"_read{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is True:
                return tree(response["result"], self.process.pid)
            require(response.get("error") == "System.Windows.Automation.ElementNotAvailableException"
                    and response.get("hresult") == -2147220991,
                    "unexpected K01 snapshot failure: " + str(response))
            if attempt < 2:
                time.sleep(.05)
        raise AssertionError("K01 snapshot remained unavailable: " + label)

    def press(self, label, key):
        self.ui.foreground(self.hwnd)
        self.evidence["keyboard"].append(dict(label=label, key=key, pid=self.process.pid,
            hwnd=int(self.hwnd), message="WM_KEYDOWN/WM_KEYUP", physical=False))
        self.key(key)

    def observe(self, label, expected=None, node=None):
        expected = expected or {}
        self.wait(lambda: all(self.metric(k) == v for k,v in expected.items()), label, expected=expected)
        nodes = None
        def published():
            nonlocal nodes
            nodes = self.read(label)
            return node is None or node in nodes
        self.wait(published, label + " UIA")
        values = {str(k):self.metric(k) for k in METRICS}
        require(values["0"] == values["43"] == values["981"] == 0,
                "search started playback, audition or applied a practice profile")
        require(values["124"] == -1, "search entered a key capture")
        live = [self.metric(122, i) for i in range(73)]
        require(live == BINDINGS, "search changed live shortcuts")
        require({str(k):self.metric(k) for k in DOC_KEYS} == self.original_document,
                "search changed the loaded document")
        self.evidence["observations"].append(dict(step=label, values=values,
            command=len(self.evidence["commands"]), live_bindings=live,
            draft_bindings=[self.metric(126, i) for i in range(73)],
            visible_ids=sorted(nodes), document=self.original_document))
        return nodes

    def find(self, label, query, destination, identity, missing=None):
        if not self.metric(120):
            self.invoke(label + "_commands", "r2.commands")
        if not self.metric(133):
            self.invoke(label + "_find", "controls.find")
        self.wait(lambda: self.metric(133) == 1, "K01 search field")
        self.wait(lambda: 10002 in self.read(label + "_edit_ready").get("controls.find", {}).get("patterns", []),
                  "K01 published search ValuePattern")
        self.call(label + "_query", "set-value", id="controls.find", text=query)
        item_id = "controls.open-" + destination
        nodes = self.observe(label, {120:1, 133:1, 137:identity}, item_id)
        field, target = nodes["controls.find"], nodes[item_id]
        require(field.get("value") == query and 10002 in field.get("patterns", []), "search edit/query differs")
        require(target["enabled"] == (missing is None) and 10000 in target["patterns"]
                and target["offscreen"] is False, "search target availability differs")
        require("→" in target.get("help", ""), "search target path missing")
        if missing:
            require(missing in target["help"], "missing prerequisite is not accessible")
        require(not any(key.startswith(("controls.bind.", "controls.clear.")) for key in nodes),
                "navigation result exposes hidden key editing")
        require("controls.save" not in nodes and "controls.empty" not in nodes,
                "navigation result exposes hidden profile writes")
        self.evidence["observations"][-1]["query"] = query
        self.evidence["observations"][-1]["target"] = target
        return nodes

    def capture(self, name):
        self.ui.foreground(self.hwnd)
        super().capture(name)
        self.evidence["captures"][-1]["step"] = self.evidence["observations"][-1]["step"]

    def root(self, label):
        return self.observe(label, {120:0, 317:0}, "r2.commands")

    def run(self, work):
        self.launch(work)
        self.root("initial")
        for index, (query, destination, identity, missing) in enumerate(ROUTES):
            self.find(f"route_{index}", query, destination, identity, missing)
            if destination == "fragment":
                result = self.call("disabled_fragment", "invoke", id="controls.open-fragment", allow_error=True)
                require(result.get("ok") is False and result.get("error") ==
                        "System.Windows.Automation.ElementNotEnabledException", "disabled fragment was executable")
                self.press("blocked_fragment_enter", 13)
                nodes = self.observe("blocked_fragment_kept_query", {120:1, 133:1, 137:15, 125:1}, "controls.open-fragment")
                require(nodes["controls.find"].get("value") == query, "rejected destination lost the query")
                self.capture("missing-prerequisite.png")

        self.call("clear_focus", "focus", id="controls.clear-query")
        self.invoke("clear_query", "controls.clear-query")
        nodes = self.observe("cleared_categories", {120:1, 133:1, 136:73, 137:0, 125:0})
        require(nodes["controls.find"].get("value") == "", "clear did not clear the edit")
        self.capture("clear-categories.png")
        self.call("no_results_query", "set-value", id="controls.find", text="неизвестноек01действие")
        self.press("no_results_enter", 13)
        self.observe("no_results", {120:1, 133:1, 136:0, 137:0})
        self.press("return_to_controls", 27)
        self.invoke("dirty_draft", "controls.empty")
        self.find("dirty_assist", "Assist", "assist", 13, "сохраните")
        self.press("dirty_enter", 13)
        self.observe("dirty_refused", {120:1, 133:1, 139:1, 123:0, 125:1}, "controls.open-assist")
        self.capture("dirty-preserved.png")
        self.invoke("dirty_clear", "controls.clear-query")
        self.observe("dirty_after_clear", {120:1, 133:1, 139:1, 123:0, 136:73})
        self.press("dirty_back", 27)
        self.invoke("dirty_undo", "controls.undo")
        self.observe("draft_restored", {120:1, 139:0, 123:3})

        self.find("first_skill_query", "оценить уровень", "skill", 14)
        self.invoke("first_skill_open", "controls.open-skill")
        self.observe("first_skill_ready_without_practice", {120:0, 400:1, 981:0})
        self.capture("first-skill-ready.png")
        self.press("first_skill_cancel", 27)
        self.root("first_skill_cancelled_without_practice")

        self.find("assist_open_query", "помощь", "assist", 13)
        self.capture("assist-query.png")
        self.invoke("assist_open", "controls.open-assist")
        klass = "Pianino.Neon.Assist.Settings"
        self.wait(lambda: len(self.ui.find(self.process, klass)) == 1, "Assist real owner")
        hwnd = self.ui.find(self.process, klass)[0]
        metrics = {str(k):self.ui.message(hwnd, 0x81e4, k) for k in range(1, 11)}
        require(metrics["7"] == 0 and metrics["9"] == 1 and self.metric(981) == 0,
                "Assist search applied a profile or lost the personal mode")
        cancel = self.ui.child(hwnd, 1007)
        require(cancel and self.ui.enabled(cancel), "Assist Cancel unavailable")
        self.evidence["native_dialogs"].append(dict(destination="assist", hwnd=int(hwnd),
            pid=self.process.pid, metrics=metrics, cancel=1007))
        self.ui.message(cancel, 0xf5)
        self.wait(lambda: not self.ui.is_window(hwnd) and self.ui.enabled(self.hwnd), "Assist Cancel")
        self.root("assist_cancelled")

        for destination, query, identity, target, back in (
            ("learning", "обучение", 12, "r2.learning.assess", None),
            ("studio", "студия", 11, "r2.mode.automatic", None),
            ("library", "моя музыка", 18, "library.action.back", "library.action.back"),
            ("catalog", "открыть каталоги", 19, "catalog.back", "catalog.back"),
            ("migration", "перенести старый профиль", 21, "import.back", "import.back"),
        ):
            self.find(destination + "_query", query, destination, identity)
            self.invoke(destination + "_open", "controls.open-" + destination)
            self.observe(destination + "_opened", {120:0}, target)
            if destination in ("learning", "migration"):
                self.capture(destination + "-opened.png")
            if back:
                self.invoke(destination + "_back", back)
                self.root(destination + "_returned")

        self.find("recognition_query", "распознать аудио", "recognition", 20)
        self.invoke("recognition_open", "controls.open-recognition")
        if self.exe.with_name("pianino-profile.exe").is_file():
            klass = "Pianino.Neon.Recognition.M1"
            self.wait(lambda: len(self.ui.find(self.process, klass)) == 1, "recognition real owner")
            hwnd = self.ui.find(self.process, klass)[0]
            self.evidence["native_dialogs"].append(dict(destination="recognition", hwnd=int(hwnd), pid=self.process.pid))
            self.ui.message(hwnd, 0x10)
            self.wait(lambda: not self.ui.is_window(hwnd), "recognition closed without work")
            self.root("recognition_returned")
        else:
            nodes = self.observe("recognition_missing_worker", {120:1, 133:1, 137:20, 125:1}, "controls.open-recognition")
            require(nodes["controls.find"].get("value") == "распознать аудио", "missing worker lost query")
            self.press("recognition_search_back", 27)
            self.invoke("recognition_controls_back", "controls.cancel")
            self.root("recognition_refusal_returned")

        self.close()
        for name, expected in FIXTURES.items():
            require(self.paths[name].read_bytes() == expected, "navigation changed protected bytes: " + name)
            self.retain(self.paths[name], "after-" + name)
        require(all(not (self.profile / name).exists() for name in ABSENT), "navigation left a settings writer")
        self.client.finish()
        self.evidence.update(passed=True, distinct_destinations=11, alias_queries=len(ROUTES),
            protected_files=len(FIXTURES), binding_commands=73, query_clear_preserves_draft=True,
            first_skill_without_practice=True, no_automatic_execution=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    with tempfile.TemporaryDirectory(prefix="pianino-r2-commands-") as folder:
        try:
            proof.run(Path(folder))
        except BaseException as error:
            proof.evidence["failure"] = f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"] = proof.failure_state()
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            if proof.client is not None:
                proof.client.cleanup()
            proof.evidence["duration_ms"] = round((time.monotonic() - proof.started) * 1000)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("R2_COMMANDS_DIAGNOSTIC " + json.dumps({key:proof.evidence[key] for key in (
        "schema", "commit", "passed", "diagnostic_only", "native_acceptance", "clean_exits",
        "distinct_destinations", "alias_queries", "protected_files", "binding_commands",
        "query_clear_preserves_draft", "first_skill_without_practice", "no_automatic_execution")}, sort_keys=True))


if __name__ == "__main__":
    main()
