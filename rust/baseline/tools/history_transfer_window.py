#!/usr/bin/env python3
"""Four-row historical recovery through actual native UIA and owned keys.

The companion is invoked only by the application. This harness supplies tiny
old indexes/envelopes and observes production list, plan, archive and opening
actions; it never manufactures a successful native result.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, require, tree
from browser_window import Win32
from draft_bridge_v2 import changed, files
from draft_transfer_window import Proof as DraftProof
from import_ui_barrier import after_invoke, expected_state, transient_snapshot
from history_transfer_fixture import FIRST, SECOND, REVIEW, MISSING, inputs, materialize
from history_transfer_receipt import (FLAGS, FRAMES, METRICS, ROOT, SCHEMA, SOURCE_FILES,
                                     SUBDIR, archive, decode, source_case, verify)


class Proof(DraftProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.worker = self.exe.with_name("pianino-profile.exe").resolve(strict=True)
        self.output = Path(output).resolve(strict=True) / SUBDIR
        require(not self.output.exists(), "history-transfer proof already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "history-transfer exact commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(), worker_sha256=sha256(self.worker.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(), midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            source_files=[], processes=[], process_exits=[], commands=[], observations=[], captures=[], files=[],
            archives=[], keyboard=[], **{key: False for key in FLAGS})
        raw = (self.output.parent.parent / "inputs.json").read_bytes()
        pinned = parse_json(raw)
        require(pinned.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
                and all(pinned.get(key) == self.evidence[key] for key in
                        ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
                "history-transfer pinned input identity differs")
        self.evidence["inputs_sha256"] = sha256(raw).hexdigest()
        for name in SOURCE_FILES:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "uncommitted history-transfer source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(raw).hexdigest()))
        self.fixture = inputs()
        self.primary, self.backup = self.fixture["primary"], self.fixture["backup"]
        for name, raw in self.fixture["contents"].items():
            self.retain_bytes(raw, "fixture/" + name)
        self.last_nodes = {}
        self.selected_history = None

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()), step, 20, expected)
        self.owned()
        for attempt in range(20):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is not True:
                require(attempt < 19 and transient_snapshot(response),
                        "unexpected history snapshot error: " + step)
                self.owned()
                time.sleep(.025)
                continue
            nodes = tree(response["result"], self.process.pid)
            if check is None or check(nodes):
                break
            time.sleep(.025)
        else:
            raise ValueError("history semantic snapshot timeout: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == 0, "history transfer unexpectedly started playback")
        self.evidence["observations"].append(dict(step=step, process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), values=values,
            pauses={str(ord(c)): [self.metric(770, ord(c)), self.metric(771, ord(c))] for c in " :;"}))
        self.last_nodes = nodes
        return nodes

    def open_route(self, label, keyboard=False):
        self.invoke(label + "_import", "home.import")
        self.wait(lambda: self.metric(850) == 1, "history import screen")
        self.call(label + "_draft_mode", "toggle", id="import.draft_mode")
        self.wait(lambda: self.metric(851) == 1, "draft route")
        self.call(label + "_history_mode", "toggle", id="import.history_mode")
        self.wait(lambda: self.metric(860) == 1, "history route")
        if keyboard:
            self.call(label + "_source_focus", "focus", id="import.source")
            before = self.metric(857)
            self.owned_key("primary_source_enter", 13)
            self.wait(lambda: self.metric(857) > before and self.metric(852) == 0,
                      "history keyboard source revision", 25)
            self.owned_key("primary_destination_tab", 9)
            self.observe("primary_source_only", {860: 1, 866: 0},
                         lambda nodes: nodes["import.destination"]["focused"]
                         and expected_state(nodes, "import.source", "folder", self.source.name))
        else:
            after_invoke(self, label + "_source", "import.source", "folder", self.source.name)
        self.call(label + "_index", "select", id="import.history.index.primary")
        self.index_kind = "primary"

    def read_index(self, label, step):
        self.invoke(label + "_read", "import.proceed")
        return self.observe(step, {852: 0, 853: 0, 854: 0, 855: 0, 860: 1, 862: 4,
                                   863: -1, 864: 0, 865: 1, 866: 1},
            lambda nodes: "import.history.row.2" in nodes and not nodes["import.proceed"]["enabled"])

    def choose_row(self, label, identity, step, keyboard=False):
        # Locate by the complete identity exposed by production UIA; a visual
        # row number is never treated as the historical version identifier.
        matches = [key for key, node in self.last_nodes.items()
                   if key.startswith("import.history.row.") and identity in node["name"]]
        require(len(matches) == 1, "history row ID is not uniquely visible")
        key = matches[0]
        if keyboard:
            self.call(label + "_row_focus", "focus", id=key)
            self.owned_key("primary_row_enter", 13)
        else:
            self.call(label + "_row", "select", id=key)
        order = [SECOND, FIRST, REVIEW, MISSING] if self.index_kind == "backup" else [FIRST, SECOND, REVIEW, MISSING]
        nodes = self.observe(step, {852: 0, 853: 0, 863: order.index(identity), 865: 1},
                             lambda values: values[key].get("selected") is True)
        self.selected_history = (self.index_kind, identity)
        return nodes

    def plan(self, label, step):
        require(self.selected_history is not None, "history plan without explicit row")
        self.invoke(label + "_plan", "import.proceed")
        return self.observe(step, {852: 0, 853: 1, 854: 0, 855: 0, 860: 1, 865: 0},
                            lambda nodes: "import.draft.projects" in nodes and nodes["import.proceed"]["enabled"])

    def stage(self, label, step):
        self.invoke(label + "_stage", "import.proceed")
        self.observe(step, {852: 0, 854: 1, 855: 0, 856: -1},
                     lambda nodes: "import.open" in nodes and not nodes["import.open"]["enabled"])
        children = list(self.destination.iterdir())
        require(len(children) == 1 and children[0].is_dir()
                and re.fullmatch(r"PianinoDraft-[0-9a-f]{64}", children[0].name), "history detached destination differs")
        self.archive_dir = children[0]
        checksum = children[0].name.removeprefix("PianinoDraft-")
        kind, identity = self.selected_history
        _, inventory = archive(self.archive_dir, checksum, kind, identity)
        self.archived_bytes = files(self.archive_dir)
        for name, raw in sorted(self.archived_bytes.items()):
            self.retain_bytes(raw, "archives/" + label + "/" + name)
        self.evidence["archives"].append(dict(label=label, index=kind, id=identity, sha256=checksum,
                                              files=sorted(inventory), unchanged_after=False))

    def source_unchanged(self, label):
        expected = source_case(label, self.fixture)
        require(files(self.source) == expected, "history operation modified the old source")
        for name, raw in expected.items():
            self.retain_bytes(raw, "sources-after/" + label + "/" + name)

    def refused_without_files(self, label):
        self.observe(label + "_refused", {852: 0, 855: 1, 315: 1},
                     lambda nodes: isinstance(nodes.get("import.status", {}).get("name"), str)
                     and not nodes.get("import.open", {}).get("enabled", False))
        require(not list(self.destination.iterdir()) and not self.target.exists(), "refused history request wrote output")
        self.evidence[label + "_wrote_nothing"] = True
        self.source_unchanged(label)

    def usual_selection(self, work, label, identity):
        case = work / label
        self.launch(label, case, materialize(case))
        self.open_route(label)
        self.read_index(label, label + "_list")
        after_invoke(self, label + "_destination", "import.destination", "folder", self.destination.name)
        # The actual revision and new tree have been observed before Select.
        self.choose_row(label, identity, label + "_selected")
        self.plan(label, label + "_preview")

    def run(self, work):
        primary_work = work / "primary"
        self.launch("primary", primary_work, materialize(primary_work))
        self.observe("primary_home", {315: 1}, lambda nodes: "home.import" in nodes)
        self.open_route("primary", keyboard=True)
        self.read_index("primary", "primary_list")
        self.frame(FRAMES[0][0])
        require(not (self.source / MISSING).exists() and not list(self.destination.iterdir()),
                "history list preloaded a missing row or wrote files")
        self.evidence["list_did_not_read_missing_envelope"] = True
        kept = self.call("primary_keep_row", "keep", id="import.history.row.0", key="page-row")
        require(kept["result"].get("retained_selection_item") is True, "history row has no real SelectionItem pattern")
        self.invoke("primary_next", "import.history.next_page")
        self.observe("primary_page2", {862: 4, 863: -1, 864: 1, 865: 1},
                     lambda nodes: MISSING in nodes["import.history.row.0"]["name"])
        response = self.call("primary_stale_page", "retained-select", allow_error=True, key="page-row")
        require(response.get("ok") is False and response.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "history stale page Select remained actionable")
        self.resize(1024, 640)
        self.invoke("primary_previous", "import.history.previous_page")
        self.observe("primary_list_wide", {862: 4, 863: -1, 864: 0, 865: 1},
                     lambda nodes: FIRST in nodes["import.history.row.0"]["name"])
        self.frame(FRAMES[1][0])
        nodes = self.choose_row("primary", FIRST, "primary_keyboard_selected", keyboard=True)
        require(not nodes["import.proceed"]["enabled"], "history plan enabled before choosing an archive destination")
        self.call("primary_destination_focus", "focus", id="import.destination")
        before = self.metric(857)
        self.owned_key("primary_destination_enter", 13)
        self.wait(lambda: self.metric(857) > before and self.metric(852) == 0,
                  "history keyboard destination revision", 25)
        self.resize()
        self.plan("primary", "primary_preview")
        self.frame(FRAMES[2][0])
        self.owned_key("primary_back_escape", 27)
        self.observe("primary_back", {853: 0, 854: 0, 863: 0, 864: 0, 865: 1},
                     lambda nodes: nodes["import.history.row.0"].get("selected") is True)
        require(not list(self.destination.iterdir()) and not self.target.exists(), "history preview cancellation wrote files")
        self.evidence["preview_cancel_wrote_nothing"] = True
        self.call("primary_keep_index_row", "keep", id="import.history.row.0", key="index-row")
        self.call("primary_choose_backup_index", "select", id="import.history.index.backup")
        self.observe("primary_index_changed", {853: 0, 861: 1, 863: -1, 866: 0})
        self.evidence["index_change_cleared_selection"] = True
        response = self.call("primary_stale_index", "retained-select", allow_error=True, key="index-row")
        require(response.get("ok") is False and response.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "history old index Select remained actionable")
        self.call("primary_restore_index", "select", id="import.history.index.primary")
        self.index_kind = "primary"
        self.read_index("primary_final", "primary_final_list")
        self.choose_row("primary_final", FIRST, "primary_final_selected")
        self.plan("primary_final", "primary_final_preview")
        self.stage("primary", "primary_archived")
        self.frame(FRAMES[3][0])
        self.select("primary", "primary.editor", "primary_project_selected")
        self.open_selected("primary", "primary_opened")
        self.frame(FRAMES[4][0])
        self.invoke("primary_save", "source.text.save")
        self.wait(lambda: self.metric(769) == 1 and self.target.is_file(), "historical draft saved")
        decode(self.target.read_bytes(), self.primary, resume=True)
        self.observe("primary_saved", {761: 1, 769: 1})
        self.retain(self.target, "working/primary-saved.pianino")
        self.archive_unchanged("primary")
        self.source_unchanged("primary")
        saved = self.target
        self.close()
        self.launch("restart", work / "restart", opened=saved)
        self.observe("primary_restart", {761: 1, 762: 55, 763: 95, 764: 81, 766: 1})
        self.retain(saved, "working/primary-restart.pianino")
        self.close()

        backup_work = work / "backup"
        self.launch("backup", backup_work, materialize(backup_work, broken_primary=True))
        self.open_route("backup")
        self.invoke("backup_read_primary", "import.proceed")
        self.observe("backup_primary_refused", {852: 0, 855: 1, 861: 0, 866: 0, 315: 1})
        require(not list(self.destination.iterdir()) and not self.target.exists(), "malformed primary auto-restored backup")
        self.call("backup_choose_index", "select", id="import.history.index.backup")
        self.index_kind = "backup"
        self.read_index("backup", "backup_list")
        self.frame(FRAMES[5][0])
        after_invoke(self, "backup_destination", "import.destination", "folder", self.destination.name)
        self.choose_row("backup", SECOND, "backup_selected")
        self.plan("backup", "backup_preview")
        self.stage("backup", "backup_archived")
        self.select("backup", "backup.editor", "backup_project_selected")
        self.open_selected("backup", "backup_opened")
        self.invoke("backup_source_view", "studio.source")
        self.wait(lambda: self.metric(30) == 1, "history backup source view")
        self.invoke("backup_text_edit", "source.action.legacy-text")
        self.observe("backup_editor", {761: 1, 762: 55, 763: 95, 764: 81, 766: 1})
        self.archive_unchanged("backup")
        self.source_unchanged("backup")
        self.close()

        for label, identity, member in (("midi", SECOND, "primary.midi"), ("review", REVIEW, "primary.score")):
            self.usual_selection(work, label, identity)
            if label == "review":
                self.frame(FRAMES[6][0])
            self.stage(label, label + "_archived")
            self.select(label, member, label + "_project_selected")
            self.open_selected(label, label + "_opened")
            self.archive_unchanged(label)
            self.source_unchanged(label)
            self.close()

        self.usual_selection(work, "stale_index", FIRST)
        changed_index = self.fixture["primary_index"] + b" "
        (self.source / "history.json").write_bytes(changed_index)
        self.retain_bytes(changed_index, "refusals/stale-index.json")
        self.invoke("stale_index_stage", "import.proceed")
        self.refused_without_files("stale_index")
        self.close()

        self.usual_selection(work, "stale_envelope", FIRST)
        altered = changed(self.primary, RawNotation="changed after history plan")
        (self.source / FIRST / "previous-studio.json").write_bytes(altered)
        self.retain_bytes(altered, "refusals/stale-primary.json")
        self.invoke("stale_envelope_stage", "import.proceed")
        self.refused_without_files("stale_envelope")
        self.close()

        self.usual_selection(work, "tamper", FIRST)
        self.stage("tamper", "tamper_archived")
        self.select("tamper", "primary.editor", "tamper_project_selected")
        damaged = bytearray((self.archive_dir / "primary.pianino").read_bytes())
        damaged[-1] ^= 1
        (self.archive_dir / "primary.pianino").write_bytes(damaged)
        self.retain_bytes(bytes(damaged), "refusals/tampered.pianino")
        self.invoke("tamper_open", "import.open")
        self.observe("tamper_refused", {852: 0, 855: 1, 315: 1},
                     lambda nodes: not nodes.get("import.open", {}).get("enabled", False))
        self.frame(FRAMES[7][0])
        require(not self.target.exists(), "changed history archive created a working copy")
        self.evidence["tamper_target_absent"] = True
        (self.archive_dir / "primary.pianino").write_bytes(self.archived_bytes["primary.pianino"])
        self.archive_unchanged("tamper")
        self.source_unchanged("tamper")
        self.close()
        self.client.finish()

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected,
                     child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(key): self.metric(key) for key in METRICS}, title=self.ui.text(self.hwnd))
                if self.client is not None:
                    state["snapshot"] = self.call("failure_snapshot", "snapshot", allow_error=True)
            except Exception as error:
                state["readback_error"] = str(error)
        return state


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = temporary = None
    try:
        proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
        temporary = tempfile.TemporaryDirectory(prefix="pianino-history-transfer-")
        proof.run(Path(temporary.name))
        proof.evidence["passed"] = True
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print("PIANINO_HISTORY_TRANSFER_PASS " + json.dumps(verify(proof.output, proof.exe, proof.worker, args.commit),
                                                             ensure_ascii=False), flush=True)
    except BaseException as error:
        if proof is not None:
            proof.evidence["passed"] = False
            proof.evidence["failure"] = dict(error=f"{type(error).__name__}: {error}", **proof.failure_state())
            print("PIANINO_HISTORY_TRANSFER_FAILURE " + json.dumps(proof.evidence["failure"], ensure_ascii=False), flush=True)
        raise
    finally:
        if proof is not None:
            if proof.client is not None:
                proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill(); proof.process.wait(timeout=10)
            (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        if temporary is not None:
            temporary.cleanup()


if __name__ == "__main__":
    main()
