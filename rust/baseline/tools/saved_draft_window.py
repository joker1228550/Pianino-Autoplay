#!/usr/bin/env python3
"""Reopen relocated K/L archives through the native saved-archive route.

The input archives were created by the preceding real K/L native proofs.
Those processes and original temporary sources are gone. This proof only
copies their retained bytes, then asks the production UI to verify and open.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from accessibility_receipt import parse_json, require, tree
from browser_window import Win32
from draft_bridge_v2 import files, fixture
from draft_transfer_window import Proof as DraftProof
from import_ui_barrier import after_invoke, expected_state, transient_snapshot
from saved_draft_receipt import (CASES, FLAGS, FRAMES, METRICS, ROOT, SCHEMA,
                                 SOURCE_FILES, SUBDIR, decode, read_archive, verify)


class Proof(DraftProof):
    def __init__(self, exe, bank, midi, output, commit):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe, bank, midi))
        self.worker = self.exe.with_name("pianino-profile.exe").resolve(strict=True)
        self.output = Path(output).resolve(strict=True) / SUBDIR
        require(not self.output.exists(), "saved-archive proof already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "saved-archive exact commit required")
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=SCHEMA, commit=commit, passed=False, clean_exits=0,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(),
            worker_sha256=sha256(self.worker.read_bytes()).hexdigest(),
            bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(),
            source_files=[], processes=[], process_exits=[], commands=[], observations=[],
            captures=[], files=[], archives=[], keyboard=[], **{key: False for key in FLAGS})
        raw = (self.output.parent.parent / "inputs.json").read_bytes()
        pinned = parse_json(raw)
        require(pinned.get("schema") == "pianino.draft-transfer.focused-inputs.v1"
                and all(pinned.get(key) == self.evidence[key] for key in
                        ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
                "saved-archive pinned input identity differs")
        self.evidence["inputs_sha256"] = sha256(raw).hexdigest()
        for name in SOURCE_FILES:
            raw = (ROOT / name).read_bytes()
            require(raw == subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT),
                    "uncommitted saved-archive source: " + name)
            self.evidence["source_files"].append(dict(file=name, sha256=sha256(raw).hexdigest()))
        for family in ("draft-transfer", "history-transfer"):
            predecessor = parse_json((self.output.parent / family / "check.json").read_bytes())
            require(predecessor.get("passed") is True
                    and all(predecessor.get(key) == self.evidence[key] for key in
                            ("commit", "exe_sha256", "worker_sha256", "bank_sha256", "midi_sha256")),
                    "saved-archive fixture was not produced by the same tested native binaries")

    def prepare_archive(self, work, label):
        case = next(row for row in CASES if row[0] == label)
        _, family, name, origin = case
        source = fixture()[0] if family == "golden" else self.output.parent / family / "archives" / name
        original = files(source)
        checksum = sha256(original["draft.manifest"]).hexdigest()
        read_archive(source, checksum, origin, 1 if label == "v1" else 2)
        work.mkdir(parents=True)
        self.archive_dir = work / "Сохранённый архив Ω"
        shutil.copytree(source, self.archive_dir)
        self.archived_bytes = original
        require(files(self.archive_dir) == original, "relocated saved-archive bytes changed")
        for name, raw in sorted(original.items()):
            self.retain_bytes(raw, "archives/" + label + "/" + name)
        self.evidence["archives"].append(dict(label=label, origin=origin, sha256=checksum,
            files=sorted(original), source_unavailable=False, unchanged_after=False))
        return self.archive_dir

    def launch_saved(self, label, work):
        archive_path = self.prepare_archive(work, label)
        self.launch(label, work, saved_archive=archive_path)
        # The production process receives only this relocated archive. Its
        # legacy-source picker points to an empty fixture directory.
        require(not list(self.source.iterdir()), "saved-archive proof still has a legacy source")
        self.evidence["archives"][-1]["source_unavailable"] = True

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(key) == value for key, value in expected.items()),
                      step, 20, expected)
        self.owned()
        for attempt in range(20):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is not True:
                require(attempt < 19 and transient_snapshot(response),
                        "unexpected saved archive snapshot error: " + step)
                self.owned()
                time.sleep(.025)
                continue
            nodes = tree(response["result"], self.process.pid)
            if check is None or check(nodes):
                break
            time.sleep(.025)
        else:
            raise ValueError("saved archive semantic snapshot timeout: " + step)
        values = {str(key): self.metric(key) for key in METRICS}
        require(values["0"] == values["43"] == 0, "saved archive unexpectedly started playback")
        self.evidence["observations"].append(dict(step=step, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]),
            values=values, pauses={str(ord(c)): [self.metric(770, ord(c)), self.metric(771, ord(c))]
                                  for c in " :;"}))
        return nodes

    def open_route(self, label, keyboard=False):
        self.invoke(label + "_import", "home.import")
        self.wait(lambda: self.metric(850) == 1, "saved archive import screen")
        self.call(label + "_draft_mode", "toggle", id="import.draft_mode")
        self.wait(lambda: self.metric(851) == 1, "saved archive draft route")
        self.call(label + "_archive_mode", "toggle", id="import.archive_mode")
        self.wait(lambda: self.metric(870) == 1, "saved archive route")
        if keyboard:
            self.call(label + "_source_focus", "focus", id="import.source")
            before = self.metric(857)
            self.owned_key("current_source_enter", 13)
            self.wait(lambda: self.metric(857) > before and self.metric(852) == 0,
                      "saved archive keyboard source revision", 25)
        else:
            after_invoke(self, label + "_source", "import.source", "saved-folder", self.archive_dir.name)

    def inspect(self, label, step):
        self.invoke(label + "_inspect", "import.proceed")
        return self.observe(step, {850: 1, 851: 1, 852: 0, 853: 0, 854: 1, 855: 0,
                                   856: -1, 870: 1, 871: 1},
                            lambda nodes: "import.draft.projects" in nodes
                            and "import.destination" not in nodes and not nodes["import.open"]["enabled"])

    def refuse_open(self, label):
        self.invoke(label + "_open", "import.open")
        self.observe(label + "_refused", {852: 0, 855: 1, 315: 1},
                     lambda nodes: not nodes.get("import.open", {}).get("enabled", False))

    def run(self, work):
        self.launch_saved("current", work / "current")
        self.open_route("current", keyboard=True)
        self.observe("current_route", {850: 1, 870: 1, 871: 0},
                     lambda nodes: "import.destination" not in nodes
                     and expected_state(nodes, "import.source", "saved-folder", self.archive_dir.name))
        self.inspect("current", "current_verified")
        self.frame(FRAMES[0][0])
        self.select("current_preview", "primary.editor", "current_preview_selected")
        self.call("current_keep_open", "keep", id="import.open", key="saved-open")
        after_invoke(self, "current_reselect", "import.source", "saved-folder", self.archive_dir.name)
        self.observe("current_reset", {871: 0, 854: 0, 853: 0},
                     lambda nodes: not nodes.get("import.open", {}).get("enabled", False))
        response = self.call("current_stale_open", "retained", allow_error=True, key="saved-open")
        require(response.get("ok") is False
                and response.get("error") == "System.Windows.Automation.ElementNotAvailableException",
                "saved archive stale Open remained actionable")
        self.evidence["source_change_revoked"] = True
        self.resize(1024, 640)
        self.inspect("current_second", "current_reverified")
        self.frame(FRAMES[1][0])
        self.owned_key("current_cancel_escape", 27)
        self.observe("current_cancelled", {850: 0, 315: 1}, lambda nodes: "home.import" in nodes)
        require(not self.target.exists() and not list(self.destination.iterdir())
                and files(self.archive_dir) == self.archived_bytes, "saved archive Cancel wrote files")
        self.evidence["cancel_wrote_nothing"] = True
        self.resize()
        self.open_route("current_final")
        self.inspect("current_final", "current_final_verified")
        self.select("current", "primary.editor", "current_selected")
        self.open_selected("current", "current_opened")
        self.frame(FRAMES[2][0])
        self.invoke("current_save", "source.text.save")
        self.wait(lambda: self.metric(769) == 1 and self.target.is_file(), "saved archive working file saved")
        decode(self.target.read_bytes(), self.archived_bytes["primary.json"], resume=True)
        self.observe("current_saved", {761: 1, 769: 1})
        self.retain(self.target, "working/current-saved.pianino")
        self.archive_unchanged("current")
        project = self.target
        self.close()
        self.launch("restart", work / "restart", opened=project)
        self.observe("current_restart", {761: 1, 762: 55, 763: 95, 764: 81, 766: 1})
        self.retain(project, "working/current-restart.pianino")
        self.close()

        for label, member in (("backup", "backup.editor"), ("history", "primary.editor"),
                              ("midi", "primary.midi"), ("review", "primary.score")):
            self.launch_saved(label, work / label)
            self.open_route(label)
            self.inspect(label, label + "_verified")
            if label == "history":
                self.frame(FRAMES[3][0])
            elif label == "review":
                self.frame(FRAMES[4][0])
            self.select(label, member, label + "_selected")
            self.open_selected(label, label + "_opened")
            if label == "backup":
                self.invoke("backup_source_view", "studio.source")
                self.wait(lambda: self.metric(30) == 1, "saved backup Source view")
                self.invoke("backup_text_edit", "source.action.legacy-text")
                self.observe("backup_editor", {761: 1, 762: 55, 763: 95, 764: 81, 766: 1})
            self.archive_unchanged(label)
            self.close()

        self.launch_saved("tamper", work / "tamper")
        self.open_route("tamper")
        self.inspect("tamper", "tamper_verified")
        self.select("tamper", "primary.editor", "tamper_selected")
        damaged = bytearray(self.archived_bytes["primary.pianino"])
        damaged[-1] ^= 1
        (self.archive_dir / "primary.pianino").write_bytes(damaged)
        self.retain_bytes(bytes(damaged), "refusals/tampered.pianino")
        self.refuse_open("tamper")
        self.frame(FRAMES[5][0])
        require(not self.target.exists(), "changed saved archive created a working copy")
        self.evidence["tamper_target_absent"] = True
        (self.archive_dir / "primary.pianino").write_bytes(self.archived_bytes["primary.pianino"])
        self.archive_unchanged("tamper")
        self.close()

        self.launch_saved("occupied", work / "occupied")
        self.open_route("occupied")
        self.inspect("occupied", "occupied_verified")
        self.select("occupied", "primary.editor", "occupied_selected")
        self.target.write_bytes(b"existing user-owned working file\r\n")
        self.retain(self.target, "refusals/occupied-before.pianino")
        self.refuse_open("occupied")
        self.retain(self.target, "refusals/occupied-after.pianino")
        require(self.target.read_bytes() == b"existing user-owned working file\r\n",
                "saved archive replaced an occupied working filename")
        self.evidence["occupied_target_preserved"] = True
        self.archive_unchanged("occupied")
        self.close()

        self.launch_saved("v1", work / "v1")
        self.open_route("v1")
        self.invoke("v1_inspect", "import.proceed")
        self.observe("v1_refused", {852: 0, 855: 1, 871: 0, 315: 1},
                     lambda nodes: not nodes.get("import.open", {}).get("enabled", False))
        require(not self.target.exists(), "unsupported saved archive created a working copy")
        self.evidence["v1_target_absent"] = True
        self.archive_unchanged("v1")
        self.close()
        self.client.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = temporary = None
    try:
        proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
        temporary = tempfile.TemporaryDirectory(prefix="pianino-saved-draft-")
        proof.run(Path(temporary.name))
        proof.evidence["passed"] = True
        (proof.output / "check.json").write_bytes(
            (json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))
        summary = verify(proof.output, proof.exe, proof.worker, args.commit)
        print("PIANINO_SAVED_DRAFT_PASS " + json.dumps(summary, ensure_ascii=False), flush=True)
    except BaseException as error:
        if proof is not None:
            proof.evidence["passed"] = False
            proof.evidence["failure"] = dict(error=f"{type(error).__name__}: {error}", **proof.failure_state())
            print("PIANINO_SAVED_DRAFT_FAILURE " + json.dumps(proof.evidence["failure"], ensure_ascii=False), flush=True)
        raise
    finally:
        if proof is not None:
            if proof.client is not None:
                proof.client.cleanup()
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            (proof.output / "check.json").write_bytes(
                (json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))
        if temporary is not None:
            temporary.cleanup()


if __name__ == "__main__":
    main()
