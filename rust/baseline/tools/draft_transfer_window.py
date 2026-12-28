#!/usr/bin/env python3
"""Small legacy-draft migration route through real native UI Automation.

All inputs, outputs, windows and keyboard messages belong to this fixture.
The application and its actual companion perform planning, staging and opening;
this harness never invokes the companion to synthesize a successful UI result.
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

from accessibility_window import Client
from accessibility_receipt import parse_json, require, tree
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
from draft_bridge_v2 import archive, changed, files, fixture
from import_ui_barrier import after_invoke, expected_state, transient_snapshot
from draft_transfer_receipt import (FLAGS, FRAMES, METRICS, ROOT, SCHEMA, SOURCE_FILES,
                                    SUBDIR, decode, verify)


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.worker = self.exe.with_name("pianino-profile.exe").resolve(strict=True)
        self.output = Path(output).resolve(strict=True) / SUBDIR
        require(not self.output.exists(), "draft-transfer proof already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "draft-transfer exact commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            worker_sha256=sha256(self.worker.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(), midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            source_files=[], processes=[], process_exits=[], commands=[], observations=[], captures=[], files=[],
            archives=[], keyboard=[], **{key: False for key in FLAGS})
        input_bytes = (self.output.parent.parent / "inputs.json").read_bytes()
        inputs = parse_json(input_bytes)
        require(inputs.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
                and all(inputs.get(key) == self.evidence[key] for key in
                        ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
                "draft-transfer pinned input identity differs")
        self.evidence["inputs_sha256"] = sha256(input_bytes).hexdigest()
        for name in SOURCE_FILES:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "uncommitted draft-transfer source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(raw).hexdigest()))
        golden, _ = fixture()
        self.primary = (golden / "primary.json").read_bytes()
        self.backup = (golden / "backup.json").read_bytes()
        self.review = changed(self.primary, CustomizedPauses="@")
        for name, raw in (("primary.json", self.primary), ("backup.json", self.backup),
                          ("review-primary.json", self.review)):
            self.retain_bytes(raw, "fixture/" + name)

    def retain_bytes(self, raw, name):
        target = self.output / name
        require(not target.exists(), "duplicate draft-transfer retained file")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(raw)
        self.evidence["files"].append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))

    def retain(self, path, name):
        self.retain_bytes(path.read_bytes(), name)

    def launch(self, label, work, source=None, opened=None, *, saved_archive=None):
        self.work, self.label = work, label
        work.mkdir(parents=True, exist_ok=True)
        self.source = source or work / "old-profile"
        self.source.mkdir(exist_ok=True)
        self.destination = work / "destination"
        self.destination.mkdir(exist_ok=True)
        self.target = work / "working-copy.pianino" if opened is None else opened
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work / "LocalAppData"), APPDATA=str(work / "AppData"),
            PIANINO_LIBRARY_DIR=str(work / "Music"), PIANINO_RECOVERY_DIR=str(work / "Versions"),
            PIANINO_OFFLINE_METADATA="1", PIANINO_DRAFT_SOURCE=str(self.source),
            PIANINO_DRAFT_DESTINATION=str(self.destination), PIANINO_DRAFT_OPEN=str(self.target),
            PIANINO_DIRECT_CLIENT_FRAME=str(work / "direct.bgra"), PIANINO_CLIENT_FRAME=str(work / "submitted.bgra"))
        if saved_archive is not None:
            env["PIANINO_SAVED_DRAFT"] = str(saved_archive)
        args = [str(self.exe), "--ci", "--extended-keys", str(self.bank)]
        if opened is not None:
            args.append(str(opened))
        if os.environ.get("PIANINO_CI_DRAFT_TRACE") == "1":
            env["PIANINO_CI_CAPTURE_TRACE"] = "1"
            traces = self.output / "capture-trace"
            traces.mkdir(exist_ok=True)
            with (traces / (label + ".stdout.log")).open("xb") as stdout, \
                    (traces / (label + ".stderr.log")).open("xb") as stderr:
                self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env,
                                                stdout=stdout, stderr=stderr)
        else:
            self.process = subprocess.Popen(args, cwd=self.exe.parent, env=env,
                                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process, MAIN_CLASS)), "draft-transfer owned main", 20)
        windows = self.ui.find(self.process, MAIN_CLASS)
        require(len(windows) == 1, "ambiguous draft-transfer process window")
        self.hwnd = windows[0]
        if opened is None:
            self.wait(lambda: self.metric(315) == 1, "draft-transfer empty Studio", 20)
        else:
            self.wait(lambda: self.metric(695) == 3 and self.metric(697) == 1 and not self.metric(690),
                      "draft-transfer restart guarded load", 20)
        self.resize(); self.ui.foreground(self.hwnd)
        self.evidence["processes"].append(dict(label=label, pid=self.process.pid, hwnd=int(self.hwnd)))
        if self.client is None:
            self.client = Client(self.output, self.evidence, startup_timeout=45)
        self.call(label + "_bind", "bind", hwnd=int(self.hwnd), pid=self.process.pid)

    def call(self, label, op, **kwargs):
        self.waiting_for = label
        return self.client.call(label, op, **kwargs)

    def invoke(self, label, identity):
        return self.call(label, "invoke", id=identity)

    def owned(self):
        require(self.process.poll() is None and self.ui.find(self.process, MAIN_CLASS) == [self.hwnd],
                "draft-transfer main ownership changed")

    def owned_key(self, label, key):
        self.owned()
        super().key(key)
        self.evidence["keyboard"].append(dict(label=label, key=key, pid=self.process.pid, hwnd=int(self.hwnd)))

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()), step, 20, expected)
        self.owned()
        # Snapshot publication follows worker/timer completion; at most 20
        # polls are needed, never a free-running UIA transcript flood.
        last = None
        for attempt in range(20):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is not True:
                require(attempt < 19 and transient_snapshot(response),
                        "unexpected draft-transfer snapshot error: " + step)
                self.owned()
                time.sleep(.025)
                continue
            last = tree(response["result"], self.process.pid)
            if check is None or check(last):
                break
            time.sleep(.025)
        else:
            raise ValueError("draft-transfer semantic snapshot timeout: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == 0, "draft-transfer unexpectedly started playback")
        self.evidence["observations"].append(dict(step=step, process=self.label, pid=self.process.pid,
            hwnd=int(self.hwnd), command=len(self.evidence["commands"]), values=values,
            pauses={str(ord(c)): [self.metric(770, ord(c)), self.metric(771, ord(c))] for c in " :;"}))
        return last

    def frame(self, name):
        super().capture(name)
        self.evidence["captures"][-1].update(step=self.evidence["observations"][-1]["step"],
                                             pid=self.process.pid, hwnd=int(self.hwnd))

    def open_route(self, label, keyboard=False):
        self.invoke(label + "_import", "home.import")
        self.wait(lambda: self.metric(850) == 1, "draft-transfer import screen")
        self.call(label + "_draft_mode", "toggle", id="import.draft_mode")
        self.wait(lambda: self.metric(851) == 1, "draft route")
        if label == "primary":
            self.observe("primary_route", {850: 1, 851: 1, 853: 0, 854: 0})
        if keyboard:
            self.call(label + "_source_focus", "focus", id="import.source")
            before = self.metric(857)
            self.owned_key("primary_source_enter", 13)
            self.wait(lambda: self.metric(857) > before and self.metric(852) == 0,
                      "primary keyboard source revision", 25)
            self.owned_key("primary_destination_tab", 9)
            focus = self.call(label + "_destination_focus", "snapshot")["result"]
            nodes = tree(focus, self.process.pid)
            require(nodes["import.destination"]["focused"], "Tab did not reach destination")
            before = self.metric(857)
            self.owned_key("primary_destination_enter", 13)
            self.wait(lambda: self.metric(857) > before and self.metric(852) == 0,
                      "primary keyboard destination revision", 25)
        else:
            after_invoke(self, label + "_source", "import.source", "folder", self.source.name)
            after_invoke(self, label + "_destination", "import.destination", "folder", self.destination.name)

    def plan(self, label, step):
        self.invoke(label + "_plan", "import.proceed")
        return self.observe(step, {850: 1, 851: 1, 852: 0, 853: 1, 854: 0, 855: 0},
            lambda nodes: "import.draft.projects" in nodes and nodes["import.proceed"]["enabled"])

    def stage(self, label, step):
        self.invoke(label + "_stage", "import.proceed")
        self.observe(step, {850: 1, 851: 1, 852: 0, 854: 1, 855: 0, 856: -1},
            lambda nodes: "import.open" in nodes and not nodes["import.open"]["enabled"])
        children = list(self.destination.iterdir())
        require(len(children) == 1 and children[0].is_dir() and
                re.fullmatch(r"PianinoDraft-[0-9a-f]{64}", children[0].name), "unexpected detached draft destination")
        self.archive_dir = children[0]
        checksum = children[0].name.removeprefix("PianinoDraft-")
        _, inventory = archive(self.archive_dir, checksum, 2)
        self.archived_bytes = files(self.archive_dir)
        for name, raw in sorted(self.archived_bytes.items()):
            self.retain_bytes(raw, "archives/" + label + "/" + name)
        self.evidence["archives"].append(dict(label=label, sha256=checksum, files=sorted(inventory), unchanged_after=False))

    def select(self, label, member, step):
        identity = "import.draft." + member
        self.call(label + "_select", "select", id=identity)
        return self.observe(step, {852: 0, 854: 1}, lambda nodes: nodes[identity].get("selected") is True
                            and nodes["import.open"]["enabled"])

    def open_selected(self, label, step):
        installed = self.metric(692)
        self.invoke(label + "_open", "import.open")
        self.wait(lambda: self.metric(850) == 0 and self.metric(692) == installed + 1 and self.metric(697) == 1
                  and self.metric(690) == 0, "draft working copy installation", 25)
        self.observe(step)
        require(self.target.exists(), "explicit working copy was not created")
        self.retain(self.target, "working/" + label + "-open.pianino")

    def archive_unchanged(self, label):
        require(files(self.archive_dir) == self.archived_bytes, "editable operation modified detached archive")
        for name, raw in sorted(files(self.archive_dir).items()):
            self.retain_bytes(raw, "after/" + label + "/" + name)
        for row in self.evidence["archives"]:
            if row["label"] == label:
                row["unchanged_after"] = True
                return
        raise ValueError("unrecorded archive")

    def source_unchanged(self, label, primary):
        require(files(self.source) == {"previous-studio.json": primary, "previous-studio.json.bak": self.backup},
                "UI migration changed legacy source")
        self.retain(self.source / "previous-studio.json", "sources-after/" + label + "/primary.json")
        self.retain(self.source / "previous-studio.json.bak", "sources-after/" + label + "/backup.json")
        self.evidence[label + "_source_unchanged"] = True

    def close(self):
        label, pid = self.label, self.process.pid
        super().close()
        self.evidence["process_exits"].append(dict(label=label, pid=pid, code=0))

    def make_source(self, work, primary=None):
        source = work / "old-profile"
        source.mkdir(parents=True)
        (source / "previous-studio.json").write_bytes(self.primary if primary is None else primary)
        (source / "previous-studio.json.bak").write_bytes(self.backup)
        return source

    def run(self, work):
        primary_work = work / "primary"
        source = self.make_source(primary_work)
        self.launch("primary", primary_work, source)
        self.observe("primary_home", {315: 1}, lambda nodes: "home.import" in nodes)
        self.open_route("primary", keyboard=True)
        self.observe("primary_paths", {850: 1, 851: 1, 853: 0, 854: 0},
                     lambda nodes: expected_state(nodes, "import.source", "folder", self.source.name)
                     and expected_state(nodes, "import.destination", "folder", self.destination.name)
                     and nodes["import.proceed"]["enabled"])
        self.plan("primary_initial", "primary_preview")
        self.frame(FRAMES[0][0])
        self.call("primary_keep_preview", "keep", id="import.proceed", key="preview")
        self.owned_key("primary_cancel_escape", 27)
        self.observe("primary_cancelled", {850: 1, 851: 1, 853: 0, 854: 0})
        require(not list(self.destination.iterdir()), "Cancel wrote an archive")
        self.evidence["cancel_wrote_nothing"] = True
        response = self.call("primary_stale_preview", "retained", allow_error=True, key="preview")
        require(response.get("ok") is False and response.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "cancelled preview element remained actionable")
        self.resize(1024, 640)
        self.plan("primary_second", "primary_repreview")
        self.frame(FRAMES[1][0])
        after_invoke(self, "primary_reselect_destination", "import.destination", "folder", self.destination.name)
        self.observe("primary_destination_reset", {853: 0, 854: 0})
        require(not list(self.destination.iterdir()), "Resetting the destination wrote files")
        self.evidence["destination_reset_wrote_nothing"] = True
        self.resize()
        self.plan("primary_final", "primary_final_preview")
        self.stage("primary", "primary_archived")
        self.frame(FRAMES[2][0])
        self.select("primary", "primary.editor", "primary_selected")
        self.open_selected("primary", "primary_opened")
        self.frame(FRAMES[3][0])
        self.invoke("primary_save", "source.text.save")
        self.wait(lambda: self.metric(769) == 1 and self.target.is_file(), "migrated draft saved")
        decode(self.target.read_bytes(), self.primary, resume=True)
        self.observe("primary_saved", {761: 1, 769: 1})
        self.retain(self.target, "working/primary-saved.pianino")
        self.archive_unchanged("primary"); self.source_unchanged("primary", self.primary)
        project = self.target
        self.close()
        self.launch("restart", work / "restart", opened=project)
        self.observe("primary_restart", {761: 1, 762: 55, 763: 95, 764: 81, 766: 1})
        self.retain(project, "working/primary-restart.pianino")
        self.close()

        backup_work = work / "backup"
        self.launch("backup", backup_work, self.make_source(backup_work))
        self.open_route("backup")
        self.plan("backup", "backup_preview")
        self.stage("backup", "backup_archived")
        self.select("backup", "backup.editor", "backup_selected")
        self.open_selected("backup", "backup_opened")
        self.invoke("backup_source_view", "studio.source")
        self.wait(lambda: self.metric(30) == 1, "backup Source open")
        self.invoke("backup_text_edit", "source.action.legacy-text")
        self.observe("backup_editor", {761: 1, 762: 55, 763: 95, 764: 81, 766: 1})
        self.archive_unchanged("backup"); self.source_unchanged("backup", self.primary)
        self.close()

        midi_work = work / "midi"
        self.launch("midi", midi_work, self.make_source(midi_work))
        self.open_route("midi")
        self.plan("midi", "midi_preview")
        self.stage("midi", "midi_archived")
        self.select("midi", "primary.midi", "midi_selected")
        self.open_selected("midi", "midi_opened")
        self.archive_unchanged("midi"); self.source_unchanged("midi", self.primary)
        self.close()

        review_work = work / "review"
        self.launch("review", review_work, self.make_source(review_work, self.review))
        self.open_route("review")
        self.plan("review", "review_preview")
        self.frame(FRAMES[4][0])
        self.stage("review", "review_archived")
        self.select("review", "primary.score", "review_selected")
        self.open_selected("review", "review_opened")
        self.archive_unchanged("review"); self.source_unchanged("review", self.review)
        self.close()

        stale_work = work / "stale"
        self.launch("stale", stale_work, self.make_source(stale_work))
        self.open_route("stale")
        self.plan("stale", "stale_preview")
        altered = changed(self.primary, RawNotation="changed after plan")
        (self.source / "previous-studio.json").write_bytes(altered)
        self.retain_bytes(altered, "refusals/stale-primary.json")
        self.invoke("stale_stage", "import.proceed")
        self.observe("stale_refused", {852: 0, 855: 1, 315: 1})
        require(not list(self.destination.iterdir()) and not self.target.exists(), "stale proposal wrote files")
        self.evidence["stale_wrote_nothing"] = True
        self.close()

        tamper_work = work / "tamper"
        self.launch("tamper", tamper_work, self.make_source(tamper_work))
        self.open_route("tamper")
        self.invoke("tamper_plan", "import.proceed")
        self.wait(lambda: self.metric(852) == 0 and self.metric(853) == 1, "tamper valid preview", 20)
        self.stage("tamper", "tamper_archived")
        self.select("tamper", "primary.editor", "tamper_selected")
        damaged = bytearray((self.archive_dir / "primary.pianino").read_bytes())
        damaged[-1] ^= 1
        (self.archive_dir / "primary.pianino").write_bytes(damaged)
        self.retain_bytes(bytes(damaged), "refusals/tampered.pianino")
        self.invoke("tamper_open", "import.open")
        self.observe("tamper_refused", {852: 0, 855: 1, 315: 1})
        self.frame(FRAMES[5][0])
        require(not self.target.exists(), "damaged archive created working copy")
        self.evidence["tamper_target_absent"] = True
        # Restore only the synthetic byte changed by this proof, then verify
        # that the refused operation did not modify any other member.
        (self.archive_dir / "primary.pianino").write_bytes(self.archived_bytes["primary.pianino"])
        self.archive_unchanged("tamper"); self.source_unchanged("tamper", self.primary)
        self.close()
        self.client.finish()

    def failure_state(self):
        state = dict(step=self.waiting_for, expected=self.expected,
                     child_exit_code=self.process.poll() if self.process else None)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(k): self.metric(k) for k in METRICS}, title=self.ui.text(self.hwnd))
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
        temporary = tempfile.TemporaryDirectory(prefix="pianino-draft-transfer-")
        proof.run(Path(temporary.name))
        proof.evidence["passed"] = True
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        summary = verify(proof.output, proof.exe, proof.worker, args.commit)
        print("PIANINO_DRAFT_TRANSFER_PASS " + json.dumps(summary, ensure_ascii=False), flush=True)
    except BaseException as error:
        if proof is not None:
            proof.evidence["passed"] = False
            proof.evidence["failure"] = dict(error=f"{type(error).__name__}: {error}", **proof.failure_state())
            print("PIANINO_DRAFT_TRANSFER_FAILURE " + json.dumps(proof.evidence["failure"], ensure_ascii=False), flush=True)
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
