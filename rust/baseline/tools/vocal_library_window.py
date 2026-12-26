#!/usr/bin/env python3
"""Exercise G05 through ordinary UIA/text input and the actual native file chooser.

The existing original MIDI and synthetic MP3 are copied into an isolated local
library. No music is generated, no endpoint/target/voice is selected, and neither
preview nor performance is started. The whole producer has a 180 second budget.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import time
import traceback

from accessibility_receipt import require, tree
from assist_owner_receipt import geometry
from assist_owner_window import window_owner
from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_reply
from r2_import_window import Proof as ImportProof
from r2_personal_assist_window import Proof as PersonalProof
from vocal_library_receipt import (CAPTURES, FLAGS, LINKED, METRICS, NAMES, PCM_FRAMES, QUERY, ROOT, SCHEMA, TITLE,
    binding_bytes, button, check_binding, detail_surface, digest, library_surface, source_binding, stale)


class Proof(ImportProof):
    def __init__(self, exe, bank, output, commit, inputs):
        PersonalProof.__init__(self, exe, bank, output, commit, inputs)
        self.deadline = self.started + 180
        self.nodes = {}
        self.evidence.update(schema=SCHEMA, source_files=source_binding(commit),
            native_dialogs=[], audio_inventory=[], **dict.fromkeys(FLAGS, False))
        self.vocals = self.work / "Vocals"
        self.vocals.mkdir()
        self.audio = (ROOT / "rust/fixtures/p09/synthetic.mp3").read_bytes()
        for name in NAMES:
            (self.vocals / name).write_bytes(self.audio)
        self.retain(self.vocals / NAMES[0], "synthetic.mp3")
        self.library = self.music / "music.pnlib"
        self.retain(self.library, "library-before.pnlib")
        self.records = self.music / "P09/vocals.v1"
        self.records.mkdir(parents=True)
        self.current = self.record(43, sha256(self.midi.read_bytes()).digest(), NAMES[0])
        self.donors = {}
        for ident, name in ((100, NAMES[0]), (101, NAMES[1]), (102, NAMES[2])):
            self.add_donor(ident, name)
        for ident in LINKED[2:]:
            self.add_donor(ident, NAMES[0])
        self.retain(self.current, "binding-before.pnv")
        self.audio_inventory("before")

    def record(self, ident, source, name):
        path = self.records / f"{ident:016x}-{source.hex()}.pnv"
        with path.open("xb") as stream:
            stream.write(binding_bytes(ident, source, self.vocals / name, self.audio))
        return path

    def add_donor(self, ident, name):
        path = self.record(ident, sha256(f"G05 fixture song {ident}".encode()).digest(), name)
        self.donors[ident] = path
        self.retain(path, f"donor-{ident}-before.pnv")

    def audio_inventory(self, stage):
        self.evidence["audio_inventory"].append(dict(stage=stage, files=[dict(file=name,
            bytes=(self.vocals/name).stat().st_size, sha256=digest((self.vocals/name).read_bytes()),
            mtime_ns=(self.vocals/name).stat().st_mtime_ns) for name in sorted(NAMES)]))

    def environment(self):
        env = PersonalProof.environment(self)
        env["PIANINO_P09_NATIVE"] = "1"
        return env

    def launch(self, label):
        try:
            PersonalProof.launch(self, label)
        finally:
            if self.evidence["launch_attempts"] and self.evidence["launch_attempts"][-1]["label"] == label:
                self.evidence["launch_attempts"][-1]["vocal_environment"] = {"PIANINO_P09_NATIVE": "1"}

    def wait(self, test, why, seconds=8, expected=None):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "G05 exceeded its 180 second budget")
        return super().wait(test, why, min(seconds, remaining), expected)

    def call(self, label, op, **args):
        require(time.monotonic() + 12 < self.deadline, "G05 UIA call cannot fit its deadline")
        return super().call(label, op, **args)

    def observe(self, step, *, predicate=None, expected=None, **unused):
        if expected:
            self.wait(lambda: all(self.sound(key) == value for key, value in expected.items()), step, 20, expected)
        for attempt in range(SNAPSHOT_ATTEMPTS):
            self.owned()
            response = self.call(f"{step}-snapshot-{attempt}", "snapshot", allow_error=True)
            nodes = tree(response["result"], self.process.pid) if snapshot_reply(response) else None
            ready = nodes is not None
            if ready and predicate:
                try:
                    predicate(nodes)
                except (ValueError, KeyError):
                    ready = False
            if ready:
                geometry(nodes, self.size)
                break
            time.sleep(.025)
        else:
            raise ValueError("G05 visible state did not settle: " + step)
        self.nodes = nodes
        item = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            command=len(self.evidence["commands"]), kind="studio", size=list(self.size), phase=self.phase(),
            frame=self.metric(0), audition=self.metric(43), source_id=self.metric(286), notes=self.metric(70),
            active=self.sound(141), target=self.sound(153), vocal={str(key): self.sound(key) for key in METRICS},
            project_sha256=b"".join((self.ui.message(self.hwnd, 0x8165, key) & 0xffffffff).to_bytes(4, "little")
                for key in range(48, 56)).hex(),
            document_metrics={str(key): self.ui.message(self.hwnd, 0x816a, key) for key in (18, 19)})
        require(item["frame"] == item["audition"] == 0 and item["active"] in (-1, 0)
                and item["target"] in (-1, 0), "G05 navigation started transport or acquired a target")
        self.evidence["observations"].append(item)
        return nodes

    def invoke(self, label, identity):
        if identity.startswith("library.song."):
            self.song_row(self.nodes, identity)
        else:
            button(self.nodes, identity)
        self.owned()
        self.call(label, "invoke", id=identity)

    def tracks(self, step, query, name, position, count, total, *, detail=None, focused=None):
        expected = {129: 3, 140: 0, 145: total}
        if detail is not None:
            frames, links, first = detail
            expected.update({155: frames, 156: 4 if frames else 0, 157: len(links), 158: first})

        def visible(nodes):
            library_surface(nodes, query, name, position, count, total)
            if detail is not None:
                detail_surface(nodes, *detail)
            if focused is not None:
                require(nodes.get(focused, {}).get("focused") is True,
                        "G05 expected keyboard focus has not settled")

        return self.observe(step, predicate=visible, expected=expected)

    def record_stage(self, stage, name, expected=None):
        raw = self.current.read_bytes()
        check_binding(raw, name, self.audio)
        if expected:
            require(raw == (self.output / f"binding-{expected}.pnv").read_bytes(), "G05 wrote metadata before explicit Save")
        require(not list(self.records.glob("*.writing")), "G05 left a binding publication stage")
        self.retain(self.current, f"binding-{stage}.pnv")

    def open_song(self, prefix):
        self.observe(prefix+"home", predicate=lambda nodes: button(nodes, "home.music"))
        self.invoke(prefix+"open-library", "home.music")
        self.observe(prefix+"library", predicate=lambda nodes: self.song_row(nodes, "library.song.43"))
        self.invoke(prefix+"open-song", "library.song.43")
        self.wait(lambda: self.metric(286) == 43 and self.metric(690) == 0, "G05 original source opened", 20)
        self.observe(prefix+"studio", predicate=lambda nodes: button(nodes, "workspace.more"))
        self.invoke(prefix+"open-more", "workspace.more")
        self.observe(prefix+"more", predicate=lambda nodes: button(nodes, "studio.performance"))
        self.invoke(prefix+"open-settings", "studio.performance")

    @staticmethod
    def song_row(nodes, identity):
        row = nodes.get(identity, {})
        require(row.get("control_type") == 50007 and row.get("enabled") is True
                and row.get("offscreen") is False and 10000 in row.get("patterns", []), "G05 ordinary library row")

    def press(self, step, key, message=0x100):
        self.owned()
        if message == 0x100:
            self.key(key)
        else:
            self.ui.message(self.hwnd, message, key, 1)
        self.evidence["owned_keys"].append(dict(step=step, key=key, message=message,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), physical=False))

    def shot(self, name):
        row = self.evidence["observations"][-1]
        require(name in CAPTURES and row["step"] == CAPTURES[name] and self.size == (880, 520), "G05 capture state")
        self.owned()
        self.capture(name)
        self.evidence["captures"][-1].update(bytes=(self.output/name).stat().st_size,
            step=row["step"], command=row["command"], process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), capture_hwnd=int(self.hwnd), kind="studio", dpi=int(self.ui.get_dpi(self.hwnd)))

    def choose(self, step, selected):
        self.invoke(step, "p09.track-add")
        command, state = len(self.evidence["commands"]), {}
        def ready():
            for hwnd in self.ui.find(self.process, "#32770"):
                if window_owner(hwnd, 4) != self.hwnd or self.ui.text(hwnd) != TITLE:
                    continue
                if not self.ui.enabled(hwnd) or self.ui.enabled(self.hwnd):
                    continue
                edit = self.filename(hwnd) if selected else None
                if selected and not edit:
                    continue
                state.update(hwnd=hwnd, edit=edit)
                return True
            return False
        self.wait(ready, "G05 native audio chooser: " + step, 20)
        hwnd = state["hwnd"]
        time.sleep(.18)
        self.owned()
        require(self.pid_of(hwnd) == self.process.pid and window_owner(hwnd, 4) == self.hwnd
                and self.class_of(hwnd) == "#32770" and self.ui.text(hwnd) == TITLE
                and self.ui.visible(hwnd) and self.ui.enabled(hwnd) and not self.ui.enabled(self.hwnd),
                "G05 chooser ownership changed")
        row = dict(step=step, command=command, **{"class": "#32770"}, title=TITLE, pid=self.process.pid,
            hwnd=int(hwnd), owner=int(self.hwnd), parent_enabled=False, visible=True, enabled=True,
            physical=False, message=0x111, choice=1 if selected else 2, selection=None, filename=None)
        self.evidence["native_dialogs"].append(row)
        if selected:
            path, edit = self.vocals / NAMES[4], state["edit"]
            ancestors = self.child_ancestors(hwnd, edit)
            require(self.class_of(edit) == "Edit" and path.read_bytes() == self.audio, "G05 native filename/source")
            self.ui.set_text(edit, str(path))
            actual = self.ui.text(edit)
            require(actual == str(path), "G05 native filename readback")
            row.update(selection=dict(file="synthetic.mp3", path=str(path), sha256=digest(path.read_bytes())),
                filename=dict(hwnd=int(edit), pid=self.process.pid, dialog=int(hwnd), parent=ancestors[0],
                    ancestors=ancestors, descendant=True, visible=True, enabled=True, **{"class": "Edit"}, readback=actual))
        child = self.ui.child(hwnd, row["choice"])
        ancestors = self.child_ancestors(hwnd, child)
        row.update(button=int(child or 0), button_pid=self.pid_of(child), button_class=self.class_of(child),
            button_descendant=True, button_visible=True, button_enabled=True, button_ancestors=ancestors)
        require(row["button_class"] == "Button" and self.ui.post(hwnd, 0x111, row["choice"], int(child)),
                "G05 native chooser action failed")
        self.wait(lambda: not self.ui.is_window(hwnd) and bool(self.ui.enabled(self.hwnd)), "G05 chooser returned", 20)
        row.update(closed=True, parent_enabled_after=True)

    def run(self):
        self.launch("vocal-library")
        self.open_song("")
        self.observe("settings", predicate=lambda nodes: button(nodes, "p09.tracks"), expected={129: 0, 138: 0})
        self.invoke("open-tracks", "p09.tracks")
        self.tracks("tracks-initial", "", NAMES[0], 1, 3, 3, detail=(PCM_FRAMES, LINKED, 0))
        frames = self.sound(155)
        require(frames == PCM_FRAMES, "G05 selected duration differs from exact fixture PCM")
        self.call("focus-links", "focus", id="p09.track-choose")
        self.press("links-tab", 9)
        self.tracks("links-keyboard", "", NAMES[0], 1, 3, 3,
                    detail=(frames, LINKED, 0), focused="p09.track-links-next")
        for step, button_id, first in (("links-next", "p09.track-links-next", 3),
                ("links-last", "p09.track-links-next", 6), ("links-return", "p09.track-links-prev", 3),
                ("links-first", "p09.track-links-prev", 0)):
            self.invoke(step, button_id)
            self.tracks(step, "", NAMES[0], 1, 3, 3, detail=(frames, LINKED, first))
            if step == "links-last":
                self.shot("vocal-library-links-880x520.png")
        self.call("keep-search-bind", "keep", id="p09.track-use", key="search-bind")
        self.call("search", "set-value", id="p09.track-search", text=QUERY)
        self.tracks("filtered", QUERY, NAMES[1], 1, 2, 3)
        stale(self.call("stale-search-bind", "retained-invoke", key="search-bind", allow_error=True))
        self.invoke("next-track", "p09.track-next")
        self.tracks("selected", QUERY, NAMES[2], 2, 2, 3)
        self.record_stage("search", NAMES[0], "before")
        self.invoke("open-filtered-picker", "p09.track-choose")
        self.observe("filtered-picker", predicate=lambda nodes: button(nodes, "p09.picker.cancel"))
        self.invoke("cancel-filtered-picker", "p09.picker.cancel")
        self.tracks("picker-cancelled", QUERY, NAMES[2], 2, 2, 3)
        self.call("keep-refresh-bind", "keep", id="p09.track-use", key="refresh-bind")
        # One new canonical metadata record moves the old selected row from
        # index 2 to 3. Refresh must follow its exact audio source identity.
        self.add_donor(104, NAMES[3])
        self.invoke("refresh-catalog", "p09.track-refresh")
        self.tracks("refreshed", QUERY, NAMES[2], 3, 3, 4)
        stale(self.call("stale-refresh-bind", "retained-invoke", key="refresh-bind", allow_error=True))
        self.record_stage("refreshed", NAMES[0], "before")
        self.shot("vocal-library-filtered-880x520.png")
        self.call("focus-search", "focus", id="p09.track-search")
        self.press("search-end", 0x23)
        self.press("search-backspace", 8)
        self.press("search-letter", ord("С"), 0x102)
        self.tracks("search-typed", QUERY, NAMES[2], 3, 3, 4)
        self.press("search-escape", 27)
        self.tracks("search-cleared", "", NAMES[2], 4, 4, 4)
        self.call("restore-search", "set-value", id="p09.track-search", text=QUERY)
        self.tracks("search-restored", QUERY, NAMES[2], 3, 3, 4)
        self.invoke("attach-selected", "p09.track-use")
        self.observe("bound-draft", predicate=lambda nodes: button(nodes, "p09.save-track"), expected={129: 0, 140: 0, 138: 1})
        self.record_stage("draft", NAMES[0], "before")
        self.invoke("save-selected", "p09.save-track")
        self.observe("bound-saved", predicate=lambda nodes: button(nodes, "p09.tracks"), expected={138: 0})
        self.record_stage("saved", NAMES[2])
        self.invoke("return-tracks", "p09.tracks")
        self.tracks("tracks-returned", QUERY, NAMES[2], 3, 3, 4)
        self.choose("add-cancel", False)
        self.tracks("add-cancelled", QUERY, NAMES[2], 3, 3, 4)
        self.record_stage("add-cancel", NAMES[2], "saved")
        self.choose("add-accept", True)
        self.observe("add-draft", predicate=lambda nodes: button(nodes, "p09.save-track"), expected={129: 0, 140: 0, 138: 1})
        self.record_stage("add-draft", NAMES[2], "saved")
        self.invoke("save-added", "p09.save-track")
        self.observe("add-saved", predicate=lambda nodes: button(nodes, "p09.tracks"), expected={138: 0})
        self.record_stage("added", NAMES[4])
        self.shot("vocal-library-added-880x520.png")
        self.close()
        self.launch("vocal-restart")
        self.open_song("restart-")
        self.observe("reopened", predicate=lambda nodes: button(nodes, "p09.tracks"), expected={129: 0, 138: 0})
        self.record_stage("reopened", NAMES[4], "added")
        self.audio_inventory("after")
        for ident, path in self.donors.items():
            self.retain(path, f"donor-{ident}-after.pnv")
        for path, name in ((self.midi, "source-after.mid"), (self.variant, "variant-after.mid"),
                (self.corrupt, "corrupt-after.mid"), (self.profile, "skill-after.json"), (self.library, "library-after.pnlib")):
            self.retain(path, name)
        self.close()
        self.client.finish()
        require(time.monotonic() < self.deadline, "G05 proof exceeded deadline")
        self.evidence["native_file_dialog_verified"] = True
        self.evidence["execution_completed"] = True


if __name__ == "__main__":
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
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error), waiting_for=proof.waiting_for,
            traceback=traceback.format_exc(), child_exit=proof.process.poll() if proof.process is not None else None)
        raise
    finally:
        proof.cleanup()
