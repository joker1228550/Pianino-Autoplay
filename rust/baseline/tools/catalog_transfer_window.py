#!/usr/bin/env python3
"""Bounded actual VP-card -> LegacyTextV1 native proof.

Usage: catalog_transfer_window.py EXE BANK MIDI OUTPUTDIR COMMIT
Only two owned HTML fixtures, an isolated profile and owned --ci windows.
Search, preparation, preview, publication, history and Save use production UIA
routes. One existing CI route probes MIDI refusal; it cannot mutate a draft.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from legacy_timing_window import Panel as TimingPanel
import recognition_window as native
from catalog_transfer_receipt import (
    CATALOG_ACTION, CATALOG_KEYS, CATALOG_METRIC, CHARACTERS, FILES, PANEL_BOUNDS,
    PANEL_CLASS, PANEL_KEYS, PANEL_LABELS, PANEL_METRIC, PRACTICE, PREVIEWS,
    PROFILE, PROJECT_EXPECTATIONS, ROOT, SCHEMA, SEARCH, SOURCE, SOURCE_FILES, SOURCE_ONLINE_SEQUENCER,
    SOURCE_VIRTUAL_PIANO, SUBDIR, TIMED_HTML,
    UNTIMED_HTML, decode_project, expected_editor, expected_panel, expected_rules, row_id, verify,
)

get_owner = native.api("GetWindow", W.HWND, W.HWND, W.UINT)


def digest(metric, start):
    words = [metric(key) for key in range(start, start + 8)]
    if words == [-1] * 8:
        return None
    require(all(type(word) is int and 0 <= word <= 0xffffffff for word in words), "invalid native digest words")
    return struct.pack("<8I", *words).hex()


class Panel(native.Window):
    def __init__(self, proof, hwnd):
        self.proof, self.hwnd, self.process = proof, hwnd, proof.process
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        ui, rect, pid = self.proof.ui, W.RECT(), W.DWORD()
        require(ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid
                and int(get_owner(self.hwnd, 4) or 0) == int(self.proof.hwnd), "transfer panel owner changed")
        require(ui.get_client(self.hwnd, C.byref(rect)) and (rect.right, rect.bottom) == (720, 620)
                and ui.get_dpi(self.hwnd) == 96, "transfer native panel geometry")
        return dict(client=[720, 620], dpi=96)

    def metric(self, key, part=0):
        return self.proof.ui.message(self.hwnd, PANEL_METRIC, key, part)

    def pauses(self):
        return {str(ord(c)): [self.metric(20, ord(c)), self.metric(21, ord(c))] for c in CHARACTERS}

    def read(self):
        self.geometry()
        ui, klass, origin = self.proof.ui, C.create_unicode_buffer(128), W.POINT()
        require(ui.class_name(self.hwnd, klass, len(klass)) and native.client_to_screen(self.hwnd, C.byref(origin)),
                "transfer native panel disappeared")
        labels, pids, handles, bounds, enabled = {}, {}, {}, {}, {}
        for ident in PANEL_LABELS:
            control, pid, rect = ui.child(self.hwnd, ident), W.DWORD(), W.RECT()
            require(control and ui.pid(control, C.byref(pid)) and pid.value == self.process.pid
                    and ui.get_rect(control, C.byref(rect)), "foreign transfer control")
            key = str(ident)
            labels[key], pids[key], handles[key] = ui.text(control), pid.value, int(control)
            bounds[key] = [rect.left - origin.x, rect.top - origin.y, rect.right - rect.left, rect.bottom - rect.top]
            enabled[key] = bool(ui.enabled(control))
        require(bounds == {str(i): value for i, value in PANEL_BOUNDS.items()}, "transfer preview layout changed")
        return dict(hwnd=int(self.hwnd), pid=self.process.pid, owner_hwnd=int(get_owner(self.hwnd, 4) or 0),
                    **{"class": klass.value}, caption=ui.text(self.hwnd), client=[720, 620], dpi=96,
                    visible=bool(ui.visible(self.hwnd)), owner_enabled=bool(ui.enabled(self.proof.hwnd)),
                    client_origin=[origin.x, origin.y], labels=labels, child_pids=pids, child_hwnds=handles,
                    bounds=bounds, enabled=enabled, values={str(k): self.metric(k) for k in PANEL_KEYS}, pauses=self.pauses(),
                    checks={str(i): ui.message(ui.child(self.hwnd, i), 0xf0) for i in (1301, 1302)},
                    captured_sha256=digest(self.metric, 40), live_sha256=digest(self.metric, 48))


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "transfer proof output already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "transfer exact commit required")
        self.ui, self.process, self.hwnd, self.panel, self.client = Win32(), None, None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        main_raw = (parent / "window-check.json").read_bytes()
        main = parse_json(main_raw)
        require(main.get("schema") == "pianino.m1.window.v1" and main.get("passed") is True
                and main.get("closed_cleanly") is True, "transfer requires ordinary native parent proof")
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(), bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(), main_window_bound=True,
            main_window_sha256=sha256(main_raw).hexdigest(), fixture_clocked_output=True,
            physical_input=False, physical_sound=False, physical_game=False, narrator_manual=False,
            production_acceptance=False, diagnostic_only=False, live_network=False, user_playlist=False,
            full_corpus=False, rules_only_stale_native=False, source_files=[], processes=[], process_exits=[],
            commands=[], native_actions=[], observations=[], timing_panels=[], captures=[], files=[])
        require(all(self.evidence[k] == main.get(k) for k in ("commit", "exe_sha256", "bank_sha256", "midi_sha256")),
                "transfer parent build differs")
        for name in SOURCE_FILES:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT), "uncommitted transfer source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(raw).hexdigest()))

    def prepare(self, work):
        self.work = work
        profile_dir = work / "LocalAppData/PianinoStudio/NeonPreview"
        profile_dir.mkdir(parents=True)
        self.profile = profile_dir / "legacy-timing-settings.v1"
        self.source, self.project = work / "source.autoplay", work / "editable-copy.pianino"
        self.profile.write_bytes(PROFILE)
        self.source.write_bytes(SOURCE)
        (work / "Fetch").mkdir(); (work / "Material").mkdir(); (work / "CatalogProfile").mkdir()
        (work / "Fetch/virtual-piano.json").write_bytes(SEARCH)
        (work / "Material/virtual-piano-fixture-transfer-timed.html").write_bytes(TIMED_HTML)
        (work / "Material/virtual-piano-fixture-transfer-plain.html").write_bytes(UNTIMED_HTML)
        for path, name in ((self.source, "source.autoplay"), (self.profile, "profile-before.v1"),
                           (work / "Fetch/virtual-piano.json", "search.json"),
                           (work / "Material/virtual-piano-fixture-transfer-timed.html", "timed.html"),
                           (work / "Material/virtual-piano-fixture-transfer-plain.html", "untimed.html")):
            self.retain(path, name)

    def launch(self, label, source):
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(self.work / "LocalAppData"), PIANINO_LEGACY_TIMING_PROFILE=str(self.profile),
            PIANINO_LIBRARY_DIR=str(self.work / "Music"), PIANINO_RECOVERY_DIR=str(self.work / "Versions"),
            PIANINO_COPY_PROJECT=str(self.project), PIANINO_OFFLINE_METADATA="1",
            PIANINO_CATALOG_FIXTURE=str(self.work / "Fetch"), PIANINO_CATALOG_PROFILE=str(self.work / "CatalogProfile"),
            PIANINO_CATALOG_MATERIAL_FIXTURE=str(self.work / "Material"),
            PIANINO_DIRECT_CLIENT_FRAME=str(self.work / "direct.bgra"), PIANINO_CLIENT_FRAME=str(self.work / "submitted.bgra"))
        env["RUST_BACKTRACE"] = "1"
        with (self.output / (label + ".studio.stdout.log")).open("xb") as stdout, \
             (self.output / (label + ".studio.stderr.log")).open("xb") as stderr:
            self.process = subprocess.Popen([str(self.exe), "--ci", "--extended-keys", str(self.bank), str(source)],
                cwd=self.exe.parent, env=env, stdout=stdout, stderr=stderr)
        self.label = label
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "transfer owned main window", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous transfer main window")
        self.hwnd = windows[0]
        self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690), "transfer document startup", 20)
        self.resize(); self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd)))
        if self.client is None:
            self.client = Client(self.output, self.evidence)
        self.bind("bind_" + label)

    def owned(self):
        require(self.process.poll() is None and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd], "transfer main ownership changed")

    def call(self, label, op, **kwargs):
        self.waiting_for = label
        return self.client.call(label, op, **kwargs)

    def invoke(self, label, identity):
        return self.call(label, "invoke", id=identity)

    def bind(self, label):
        self.call(label, "bind", hwnd=int(self.hwnd), pid=self.process.pid)

    def cat(self, key):
        return self.ui.message(self.hwnd, CATALOG_METRIC, key)

    def pauses(self):
        return {str(ord(c)): [self.metric(770, ord(c)), self.metric(771, ord(c))] for c in CHARACTERS}

    def observe(self, step):
        expected, pauses = expected_editor(step)
        def reached():
            if not all(self.metric(k) == value for k, value in expected.items()) or self.pauses() != pauses:
                return False
            if step in PREVIEWS:
                values, table = expected_panel(step)
                return self.panel is not None and all(self.panel.metric(k) == v for k, v in values.items()) and self.panel.pauses() == table
            return self.panel is None
        self.wait(reached, step, 20, expected)
        self.owned()
        row = dict(step=step, process=self.label, pid=self.process.pid, hwnd=int(self.hwnd),
            ms=int((time.monotonic() - self.started) * 1000), values={str(k): self.metric(k) for k in PRACTICE},
            pauses=self.pauses(), catalog={str(k): self.cat(k) for k in CATALOG_KEYS},
            project_sha256=digest(self.cat, 48), prepared_sha256=digest(self.cat, 40),
            profile_sha256=sha256(self.profile.read_bytes()).hexdigest(), source_sha256=sha256(self.source.read_bytes()).hexdigest(),
            transfer_hwnds=[int(hwnd) for hwnd in self.ui.find(self.process, PANEL_CLASS)],
            owner_enabled=bool(self.ui.enabled(self.hwnd)), panel=self.panel.read() if self.panel else None)
        if self.panel:
            indices = []
            for suffix, ident in (("text", "1303"), ("apply", "1305")):
                self.call(step + "_" + suffix, "node", id=ident)
                indices.append(len(self.evidence["commands"]))
            row["uia_commands"] = indices
        self.evidence["observations"].append(row)

    def timing(self, label):
        self.invoke(label + "_open", "source.text.timing")
        self.wait(lambda: len(self.ui.find(self.process, "Pianino.Neon.Legacy.Timing")) == 1, "production timing panel")
        panel = TimingPanel(self, self.ui.find(self.process, "Pianino.Neon.Legacy.Timing")[0])
        row = panel.read(); row["label"] = label
        self.evidence["timing_panels"].append(row)
        self.call(label + "_bind", "bind-native-settings", hwnd=int(panel.hwnd), pid=self.process.pid)
        return panel

    def timing_close(self, label, panel):
        self.invoke(label + "_apply", "1115")
        self.wait(lambda: panel.metric(11) == 1, "production timing Apply")
        self.invoke(label + "_cancel", "1116")
        self.wait(lambda: not self.ui.is_window(panel.hwnd) and self.ui.enabled(self.hwnd), "timing panel closed")
        self.bind(label + "_main")

    def prepare_card(self, label, index, midi=False):
        if midi:
            # studio.catalog is a quick entry in the production controls panel,
            # not an entry in the ordinary Studio tree after leaving Source.
            self.wait(lambda: self.metric(30) == 0, "MIDI source closed")
            self.invoke(label + "_controls_open", "studio.controls")
            self.wait(lambda: all(self.metric(key) == value for key, value in
                      ((120, 1), (124, -1), (133, 0), (134, 0), (139, 0))), "MIDI catalog controls ready")
        self.invoke(label + "_open", "studio.catalog" if midi else "source.text.catalog")
        self.wait(lambda: self.cat(0) == 1 and (not midi or self.metric(120) == 0), "catalog opened")
        self.invoke(label + "_tab", "catalog.tab.1")
        self.wait(lambda: self.cat(1) == 1 and self.cat(6) == SOURCE_ONLINE_SEQUENCER and self.cat(20) == 0,
                  "Online Sequencer search tab ready")
        # The production Source action toggles Online Sequencer (0) to
        # Virtual Piano (6). A second click would switch back to the former.
        self.invoke(label + "_source", "catalog.source")
        self.wait(lambda: self.cat(6) == SOURCE_VIRTUAL_PIANO, "Virtual Piano source selected")
        self.call(label + "_query", "set-value", id="catalog.search", text="fixture")
        self.wait(lambda: self.cat(6) == SOURCE_VIRTUAL_PIANO and self.cat(11) == 7, "exact VP query set")
        self.invoke(label + "_search", "catalog.go")
        self.wait(lambda: self.cat(6) == SOURCE_VIRTUAL_PIANO and self.cat(2) == 2 and self.cat(3) == 0 and self.cat(4) == 0,
                  "two owned VP search results", 20)
        self.call(label + "_row", "select", id=row_id(index))
        self.wait(lambda: self.cat(6) == SOURCE_VIRTUAL_PIANO and self.cat(12) == index, "exact VP result selected")
        self.invoke(label + "_prepare", "catalog.prepare")
        self.wait(lambda: self.cat(20) == 1 and self.cat(21) == 0 and self.cat(22) == 1 and self.cat(23) == 0,
                  "owned HTML material prepared", 20)
        html = TIMED_HTML if index == 0 else UNTIMED_HTML
        require(self.cat(6) == SOURCE_VIRTUAL_PIANO and self.cat(12) == index and self.cat(78) == 2 and self.cat(79) == 2
                and digest(self.cat, 40) == sha256(html).hexdigest(), "selected/prepared VP card identity differs")
        require(self.cat(87) == int(not midi) and self.cat(26) == -1, "transfer availability/private playback differs")

    def preview(self, step, append=False):
        require(self.panel is None, "previous transfer preview not closed")
        self.invoke(step + "_open", "catalog.material.transfer")
        self.wait(lambda: len(self.ui.find(self.process, PANEL_CLASS)) == 1, "native transfer preview")
        self.panel = Panel(self, self.ui.find(self.process, PANEL_CLASS)[0])
        self.call(step + "_bind", "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.process.pid)
        self.wait(lambda: self.panel.metric(2) == 0 and self.panel.metric(3) == 1, "compiled transfer proposal", 20)
        if append:
            self.call(step + "_mode", "select", id="1302")
        self.observe(step)

    def close_preview(self, label, apply=False):
        hwnd = self.panel.hwnd
        self.invoke(label, "1305" if apply else "1306")
        self.wait(lambda: not self.ui.is_window(hwnd), "transfer preview closed")
        self.panel = None
        if apply:
            self.wait(lambda: self.cat(0) == 0 and self.metric(160) == 1, "transfer returned existing draft")

    def catalog_back(self, label):
        self.invoke(label + "_back_material", "catalog.material.back")
        self.wait(lambda: self.cat(20) == 0, "prepared card closed")
        self.invoke(label + "_back_catalog", "catalog.back")
        self.wait(lambda: self.cat(0) == 0, "catalog closed")

    def save(self, label, name=None, save_as=False):
        require(name is not None or label == "append_undo_save", "save needs an explicit expected stage")
        self.invoke(label, "source.text.save-as" if save_as else "source.text.save")
        text, stage = PROJECT_EXPECTATIONS[name or "undo.pianino"]
        active = name in ("applied.pianino", "invalid.pianino")
        def written():
            if self.metric(769) != 1:
                return False
            try:
                saved = decode_project(self.project.read_bytes())
            except (OSError, ValueError, UnicodeError, struct.error):
                return False
            return (saved["resume"] and saved["text"] == text and saved["rules"] == expected_rules(stage)
                    and bool(saved["active"]) == active)
        # Invoke is queued. A prior saved=true can precede both Undo and Save,
        # and reopening an applied project can precede its resume=true write.
        # Wait for exact disk bytes rather than copying that earlier snapshot.
        self.wait(written, "saved exact editable project", 20)
        if name:
            self.retain(self.project, name)

    def native_message(self, label, msg, wp, lp=1):
        self.owned()
        result = self.ui.message(self.hwnd, msg, wp, lp)
        self.evidence["native_actions"].append(dict(label=label, process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), message=msg, wp=wp, lp=lp, result=result))
        return result

    def owned_key(self, label, key):
        self.native_message(label + "_down", 0x100, key)
        self.native_message(label + "_up", 0x101, key, 0xc0000001)

    def frame(self, name):
        observation = self.evidence["observations"][-1]
        if self.panel:
            row = self.panel.capture(self.output / name)
            row.update(capture="PrintWindow/owned native catalog transfer", dpi=96)
            self.evidence["captures"].append(row)
            hwnd = self.panel.hwnd
        else:
            super().capture(name)
            row, hwnd = self.evidence["captures"][-1], self.hwnd
        row.update(step=observation["step"], pid=self.process.pid, hwnd=int(hwnd), bytes=(self.output / name).stat().st_size)

    def retain(self, path, name):
        require(name in FILES and not (self.output / name).exists(), "duplicate/unknown retained transfer file")
        super().retain(path, name)

    def close(self):
        require(self.panel is None, "transfer preview still open on close")
        pid, label = self.process.pid, self.label
        super().close()
        self.evidence["process_exits"].append(dict(label=label, pid=pid, code=0))

    def run(self, work):
        self.prepare(work)
        self.launch("ordinary", self.source)
        self.invoke("source_open", "studio.source")
        self.observe("source_ready")
        self.call("legacy_entry", "node", id="source.action.legacy-text")
        self.invoke("legacy_edit", "source.action.legacy-text")
        self.observe("legacy_open")
        self.call("transfer_entry", "node", id="source.text.catalog")
        panel = self.timing("prepare_rules")
        self.call("pause_character", "set-value", id="1104", text=";")
        self.call("pause_milliseconds", "set-value", id="1105", text="55")
        self.invoke("pause_set", "1106")
        # Set selects this existing table row using the production UI; simply
        # typing ',' would leave the previous ';' row selected for Remove.
        self.call("remove_character", "set-value", id="1104", text=",")
        self.call("remove_milliseconds", "set-value", id="1105", text="100")
        self.invoke("remove_select", "1106")
        self.invoke("pause_remove", "1107")
        self.timing_close("prepare_rules", panel)
        self.save("baseline_save_as", "before.pianino", True)
        self.observe("baseline_saved")

        self.prepare_card("cancel_catalog", 0)
        self.observe("timed_ready")
        self.preview("preview_cancel")
        self.close_preview("cancel_preview")
        self.bind("cancel_main")
        self.catalog_back("cancel")
        self.save("cancel_save", "cancel.pianino")
        self.observe("cancelled")

        # Append precedes Replace so its current 55/95 and missing comma
        # differ from the metadata's 500/250 and recommended pauses.
        self.prepare_card("append_catalog", 0)
        self.preview("preview_append", True)
        self.frame("transfer-append.png")
        self.close_preview("append_preview_apply", True)
        self.bind("append_main")
        self.save("append_save", "append.pianino")
        self.observe("appended")
        self.invoke("append_undo", "source.text.undo")
        self.save("append_undo_save")
        self.observe("undo_append")

        self.prepare_card("replace_catalog", 0)
        self.preview("preview_replace")
        self.frame("transfer-preview.png")
        self.close_preview("replace_preview_apply", True)
        self.bind("replace_main")
        self.save("replace_save", "replace.pianino")
        self.observe("replaced")
        self.invoke("replace_undo", "source.text.undo")
        self.save("replace_undo_save", "undo.pianino")
        self.observe("undo_replace")
        self.invoke("replace_redo", "source.text.redo")
        self.save("replace_redo_save", "redo.pianino")
        self.observe("redo_replace")
        self.frame("transfer-editor.png")

        self.prepare_card("untimed_catalog", 1)
        self.observe("untimed_ready")
        self.preview("preview_untimed")
        self.frame("transfer-no-timing.png")
        self.close_preview("untimed_preview_apply", True)
        self.bind("untimed_main")
        self.save("untimed_save", "untimed.pianino")
        self.observe("untimed")

        self.prepare_card("stale_catalog", 0)
        self.observe("timed_stale_ready")
        self.preview("preview_stale")
        self.bind("stale_main")
        self.catalog_back("stale")
        panel = self.timing("stale_rules_edit")
        self.call("stale_normal", "set-value", id="1101", text="501")
        self.timing_close("stale_rules_edit", panel)
        self.call("stale_preview_rebind", "bind-native-settings", hwnd=int(self.panel.hwnd), pid=self.process.pid)
        self.observe("stale_rules")
        self.invoke("stale_preview_apply", "1305")
        self.observe("stale_refused")
        self.frame("transfer-stale.png")
        self.close_preview("stale_preview_cancel")
        self.bind("stale_saved_main")
        self.save("stale_save", "stale-refused.pianino")
        self.observe("stale_saved")
        self.invoke("stale_rule_undo", "source.text.undo")
        self.observe("rule_restored")

        self.invoke("music_apply", "source.text.apply")
        self.observe("music_applied")
        self.invoke("active_save", "source.action.save")
        self.wait(lambda: self.metric(760) == 1, "applied music can reopen as legacy text")
        self.invoke("active_reopen", "source.action.legacy-text")
        self.wait(lambda: self.metric(160) == 1, "applied legacy draft reopened")
        self.save("active_resume_save", "applied.pianino")
        self.observe("applied_saved")
        applied = self.project.read_bytes()
        self.close()

        self.launch("valid_restart", self.project)
        self.observe("valid_restart")
        require(self.project.read_bytes() == applied, "valid restart rewrote project")
        self.call("append_invalid_focus", "focus", id="source.text")
        self.owned_key("append_invalid_end", 0x23)
        self.native_message("append_invalid_character", 0x102, ord("["))
        self.save("invalid_save", "invalid.pianino")
        self.observe("invalid_saved")
        invalid = self.project.read_bytes()
        self.close()

        self.launch("invalid_restart", self.project)
        self.observe("invalid_restart")
        require(self.project.read_bytes() == invalid, "invalid restart rewrote last-good project")
        self.frame("transfer-restored.png")
        self.close()

        self.launch("midi", self.midi)
        self.invoke("midi_source_open", "studio.source")
        self.observe("midi_source")
        self.call("midi_source_tree", "snapshot")
        self.owned_key("midi_source_close", 27)
        self.prepare_card("midi_catalog", 0, True)
        self.observe("midi_ready")
        self.call("midi_catalog_tree", "snapshot")
        require(self.native_message("midi_transfer_refused", CATALOG_ACTION, 44, 0) == 1,
                "MIDI guard route missing")
        # activate refuses a control absent from the actual layout before it
        # reaches material handling. Recognized CI dispatch returns 1, while
        # the source, editor, error state and popup inventory stay unchanged.
        require(self.cat(23) == 0 and self.cat(87) == 0 and self.metric(160) == 0,
                "hidden MIDI transfer changed catalog/editor state")
        require(not self.ui.find(self.process, PANEL_CLASS), "MIDI opened a legacy transfer preview")
        self.observe("midi_refused")
        self.close()
        self.retain(self.profile, "profile-after.v1")
        self.retain(self.source, "source-after.autoplay")
        self.client.finish()
        self.evidence["files"].sort(key=lambda row: FILES.index(row["file"]))

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected, child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(k): self.metric(k) for k in PRACTICE}, pauses=self.pauses(),
                    catalog={str(k): self.cat(k) for k in CATALOG_KEYS}, panel=self.panel.read() if self.panel else None,
                    window_title=self.ui.text(self.hwnd))
            except Exception as error:
                state["readback_error"] = str(error)
        try:
            state["studio_stderr_tail"] = (self.output / (self.label + ".studio.stderr.log")).read_bytes()[-8192:].decode("utf-8", errors="replace")
        except (AttributeError, OSError):
            pass
        if self.client is not None:
            state["uia_client_exit"] = self.client.process.poll()
            try:
                state["uia_stderr_tail"] = (self.output / "accessibility-client-stderr.txt").read_bytes()[-4096:].decode("utf-8", errors="replace")
            except OSError:
                pass
        return state


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = work = None
    try:
        proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
        work = tempfile.TemporaryDirectory(prefix="pianino-catalog-transfer-")
        proof.run(Path(work.name))
        proof.evidence["passed"] = True
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        summary = verify(proof.output, proof.exe, args.commit)
        print("PIANINO_CATALOG_TRANSFER_PASS " + json.dumps(summary, ensure_ascii=False))
    except BaseException as error:
        if proof is not None:
            proof.evidence["passed"] = False
            proof.evidence["failure"] = dict(error=f"{type(error).__name__}: {error}", **proof.failure_state())
            print("PIANINO_CATALOG_TRANSFER_FAILURE " + json.dumps(proof.evidence["failure"], ensure_ascii=False), flush=True)
        raise
    finally:
        if proof is not None:
            if proof.client is not None:
                proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill(); proof.process.wait(timeout=10)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        if work is not None:
            work.cleanup()


if __name__ == "__main__":
    main()
