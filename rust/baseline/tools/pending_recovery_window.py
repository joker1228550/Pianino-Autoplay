#!/usr/bin/env python3
"""Three tiny pending operations in real production-created independent profiles.

Preparation uses the real profile CLI and existing synthetic legacy inputs.
All editor/recovery actions then go through native UIA or ordinary navigation
messages to verified owned HWNDs. A CI-only gate delays delivery of an actual
completed version write to make cancellation races deterministic.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import shutil
import tempfile
import time

from accessibility_receipt import require, tree
from import_ui_barrier import transient_snapshot
from accessibility_versions_fixture import decode_version
from draft_profile_fixture import command, create_inputs
from draft_profile_receipt import inspect_package, parse_plan
from draft_profile_window import Proof as ProfileProof
from pending_recovery_receipt import (KINDS, METRICS, SCHEMA, SUBDIR, inventory,
                                      no_pin, pending, session_pin, sources, verify)


class Proof(ProfileProof):
    def __init__(self, *args):
        super().__init__(*args, subdir=SUBDIR, schema=SCHEMA, source_names=sources())
        self.evidence.update(forced_exits=0, cases=[], package_commands=[],
            fault_injection="CI-only delivery hold after real Store::put; bounded at 20 seconds")

    def observe(self, step, expected=None, check=None):
        if expected:
            self.wait(lambda: all(self.metric(k) == v for k, v in expected.items()), step, 25, expected)
        self.owned()
        for attempt in range(20):
            response = self.call(f"{step}_snapshot_{attempt}", "snapshot", allow_error=True)
            if response.get("ok") is not True:
                require(attempt < 19 and transient_snapshot(response),
                        "unexpected pending recovery snapshot error: " + step)
                self.owned()
                time.sleep(.025)
                continue
            nodes = tree(response["result"], self.process.pid)
            if check is None or check(nodes):
                break
            time.sleep(.025)
        else:
            raise ValueError("pending UI did not settle: " + step)
        values = {str(k): self.metric(k) for k in METRICS}
        require(values["0"] == values["43"] == 0, "pending route started playback")
        self.evidence["observations"].append(dict(step=step, process=self.label,
            pid=self.process.pid, hwnd=int(self.hwnd), command=len(self.evidence["commands"]), values=values))
        return nodes

    def package(self, inputs, destination, kind):
        args = [inputs["base"], *inputs["selection_args"]]
        record = self.evidence["package_commands"].append
        plan = parse_plan(command(self.worker, ["--plan-draft-profile", *args],
                                  record=record, label=kind + "-plan"))
        command(self.worker, ["--create-draft-profile", inputs["base"], destination,
                             plan["sha256"], *inputs["selection_args"]],
                record=record, label=kind + "-create")
        inspect_package(destination, inputs)
        self.package_snapshot(destination, kind + "-initial")

    def saved(self, label, initial=False):
        if initial:
            self.invoke(label + "_import", "home.import")
            self.call(label + "_mode", "toggle", id="import.batch_mode")
        self.invoke(label + "_saved", "import.batch.saved")
        self.observe(label + "_ready", {885: 1, 886: 0, 887: 0},
                     lambda n: n.get("import.batch.open", {}).get("enabled") is True)

    def end_child(self, crash=False):
        self.owned()
        child_label, child_pid, child_hwnd = self.label, self.process.pid, int(self.hwnd)
        if crash:
            self.process.kill()
            code = self.process.wait(timeout=10)
            require(code != 0, "owned crash unexpectedly clean")
            self.evidence["forced_exits"] += 1
            self.evidence["process_exits"].append(dict(label=child_label, pid=child_pid,
                hwnd=child_hwnd, code=code, forced=True))
        else:
            self.close()
        self.process, self.hwnd, self.work, self.label, self.size = self.parent
        self.parent = None
        self.call(child_label + "_return_parent", "bind", pid=self.process.pid, hwnd=int(self.hwnd))
        self.wait(lambda: self.metric(890) == self.metric(886) == 0,
                  child_label + " parent drain", 20, {890: 0, 886: 0})
        require(self.metric(887) == int(crash), "profile parent child outcome differs")
        self.evidence.setdefault("drain_observations", []).append(dict(process=self.label,
            pid=self.process.pid, child_pid=child_pid, expected_crash=crash,
            values={str(k): self.metric(k) for k in (886, 887, 890)}))

    def open_song(self, kind):
        self.invoke(kind + "_music", "home.music")
        nodes = self.observe(kind + "_library", check=lambda n: "library.list" in n)
        ids = [k for k in nodes if k.startswith("library.song.")]
        require(len(ids) == 1 and nodes[ids[0]]["name"] == "Активная A", "pending tiny library differs")
        self.call(kind + "_choose_song", "select", id=ids[0])
        self.invoke(kind + "_open_song", "library.action.open")
        self.wait(lambda: self.metric(315) == 0 and self.metric(70) == 2, "pending two-note source", 25)
        self.invoke(kind + "_source", "studio.source")
        self.observe(kind + "_source_ready", {30: 1, 70: 2, 38: 0, 42: 0, 76: 0},
                     lambda n: "source.notes" in n)

    def edit(self, kind, prefix):
        if kind == "tracks":
            self.invoke(prefix + "_tracks", "source.command.4608")
            self.wait(lambda: self.metric(64) == 1 and self.metric(65) == 2, "two track pending pane")
            self.owned_key(prefix + "_octave", 0x27)
            self.observe(prefix + "_pending", {64: 1, 67: 1, 77: 1, 38: 0, 42: 0, 76: 0})
            return
        if kind == "batch":
            self.invoke(prefix + "_selection", "source.command.4352")
            self.owned_key(prefix + "_next_note", 0x28)
            self.owned_key(prefix + "_select_second", 32)
            self.wait(lambda: self.metric(60) == 2, "two stable selected notes")
            self.owned_key(prefix + "_begin_batch", 13)
            self.wait(lambda: self.metric(61) == 1, "batch edit pane")
            for i in range(7):
                self.invoke(prefix + "_velocity_" + str(i + 1), "source.command.4101")
        else:
            self.invoke(prefix + "_edit", "source.action.edit")
            self.call(prefix + "_velocity", "range", id="source.field.velocity", number=91)
        self.observe(prefix + "_pending", {30: 2, 61: int(kind == "batch"), 38: 0, 42: 0},
                     lambda n: "source.field.velocity" in n)

    def current_pin(self, kind):
        path = self.profile / "Music/studio.pns"
        if not path.exists() or not path.read_bytes()[8] & 2:
            return None
        pin = session_pin(path.read_bytes())
        for p in (self.profile / "Versions").glob("*.pnversion"):
            value = decode_version(p.read_bytes())
            if value["digest"] == pin["digest"]:
                if not value["payload"].startswith(b"PNPROJ09"):
                    return None
                parsed, base = pending(value["payload"], kind)
                wanted = (parsed.get("velocity") == (91 if kind == "note" else 7)
                          if kind != "tracks" else parsed.get("mixes") ==
                          [dict(light=False, muted=[], octaves=[[0, 1]])])
                return (p, value, base) if wanted else None
        return None

    def late_cancel(self):
        epochs = []
        for i in range(3):
            self.observe("read_only_" + str(i), {30: 1, 38: 0, 42: 0})
            epochs.append(self.metric(188))
        self.evidence["read_only_epoch"] = epochs
        require(len(set(epochs)) == 1, "UIA snapshot changed checkpoint generation")
        self.owned()
        require(self.ui.message(self.hwnd, 0x8167, 1, 0) == 1, "CI late-delivery gate refused")
        self.edit("note", "late")
        self.observe("late_held", {187: 2, 38: 0, 42: 0})
        candidates = [(p, decode_version(p.read_bytes())) for p in (self.profile / "Versions").glob("*.pnversion")]
        candidates = [(p, v) for p, v in candidates if v["payload"].startswith(b"PNPROJ09")]
        require(len(candidates) == 1, "held worker did not write exactly one real pending version")
        self.retain(candidates[0][0], "late-cancel-version.pnversion")
        self.invoke("late_cancel", "source.action.back")
        require(self.ui.message(self.hwnd, 0x8167, 0, 0) == 1, "CI held delivery release refused")
        self.observe("late_discarded", {187: 0, 189: 1, 30: 1, 38: 0, 42: 0})
        self.retired_session("late-cancel", require_absent=True)

    def retired_session(self, stage, require_absent=False):
        # An empty production session has no file. Read back the Music store;
        # the active production launcher exclusively holds package/session.lock.
        # Do not copy, release or fabricate that lock for this observation.
        session = self.profile / "Music/studio.pns"
        present = session.exists()
        require(not require_absent or not present, "late rejected write published a session")
        if present:
            no_pin(session.read_bytes())
            self.retain(session, stage + "-session.pns")
        music = self.profile / "Music"
        before = inventory(music)
        target = self.output / "retired" / stage
        require(not target.exists(), "duplicate retired music snapshot")
        shutil.copytree(music, target)
        require(inventory(target) == before == inventory(music), "retired Music store changed during capture")
        self.evidence.setdefault("retired_sessions", []).append(dict(stage=stage, present=present, files=before))

    def saved_base(self, label, base):
        # UIA Invoke acknowledges a queued owner command, not completed I/O.
        # Observe the actual named file before retaining its authoritative bytes.
        path = self.profile / "Recovered.pianino"
        def complete():
            try:
                return path.read_bytes() == base
            except OSError:
                return False
        self.wait(complete, label + " exact saved base", 25)
        require(path.read_bytes() == base, label + " saved base changed after completion")

    def offer(self, kind):
        self.invoke(kind + "_recovery_music", "home.music")
        self.invoke(kind + "_session", "library.action.session")
        self.observe(kind + "_offer", {281: 1}, lambda n:
            n.get("session.draft", {}).get("enabled") is True
            and n.get("session.draft-preview", {}).get("name", "").startswith("Правки: "))

    def negatives(self, version):
        target = self.profile / "Recovered.pianino"
        sentinel = b"owned pending-recovery target"
        require(not target.exists(), "pending target unexpectedly exists")
        target.write_bytes(sentinel)
        self.invoke("occupied_restore", "session.draft")
        self.observe("occupied_refused", {281: 1, 315: 1}, lambda n: "session.draft" in n)
        require(target.read_bytes() == sentinel, "restore overwrote occupied target")
        self.retain(target, "occupied-target.bin")
        target.unlink()
        original = version.read_bytes()
        damaged = original[:-1] + bytes((original[-1] ^ 1,))
        try:
            version.write_bytes(damaged)
            self.invoke("corrupt_refresh", "session.refresh")
            self.observe("corrupt_refused", {281: 1, 315: 1}, lambda n:
                n.get("session.draft", {}).get("enabled") is False and "session.draft-preview" not in n)
        finally:
            version.write_bytes(original)
        self.invoke("repaired_refresh", "session.refresh")
        self.observe("repaired_offer", {281: 1}, lambda n: n.get("session.draft", {}).get("enabled") is True)
        self.repaint()
        self.frame("pending-preview.png")

    def restored(self, kind, stage):
        expected = {38: 0, 42: 0, 76: 0, 315: 0}
        expected.update({64: 1, 67: 1, 77: 1} if kind == "tracks" else {30: 2, 61: int(kind == "batch")})
        self.observe(kind + "_" + stage, expected)
        self.retain(self.profile / "Recovered.pianino", kind + "-" + stage.replace("_", "-") + ".pianino")

    def run_case(self, inputs, work, kind):
        package = work / (kind + "-package")
        self.package(inputs, package, kind)
        self.profile = package / "Working/PianinoStudio/NeonPreview"
        parent_work = work / (kind + "-parent")
        self.launch_parent(parent_work, kind + "-parent", saved=package)
        self.saved(kind + "_initial", initial=True)
        self.open_child(kind + "-initial", kind + "_initial_open")
        self.observe(kind + "_initial_empty", {315: 1, 70: 0})
        self.open_song(kind)
        if kind == "note":
            self.late_cancel()
        self.edit(kind, kind)
        self.wait(lambda: self.metric(187) == 0 and self.metric(186) == 0
                  and self.current_pin(kind) is not None, kind + " exact idle checkpoint", 25)
        version_path, version, base = self.current_pin(kind)
        self.observe(kind + "_checkpoint", {187: 0, 186: 0, 38: 0, 42: 0, 76: 0})
        self.retain(version_path, kind + "-checkpoint.pnversion")
        self.retain(self.profile / "Music/studio.pns", kind + "-crash-session.pns")
        self.evidence["cases"].append(dict(kind=kind, version=version_path.name,
            payload_sha256=version["digest"], base_sha256=sha256(base).hexdigest()))
        self.end_child(crash=True)
        self.saved(kind + "_restart")
        self.open_child(kind + "-restored", kind + "_reopen")
        self.observe(kind + "_reopen_empty", {315: 1, 70: 0})
        self.offer(kind)
        if kind == "note":
            self.negatives(version_path)
        self.invoke(kind + "_restore", "session.draft")
        self.restored(kind, "restored")
        require((self.profile / "Recovered.pianino").read_bytes() == version["payload"], "pending restore bytes differ")
        self.repaint()
        self.frame(kind + "-restored.png")
        if kind == "tracks":
            self.owned_key(kind + "_cancel", 27)
        else:
            self.invoke(kind + "_cancel", "source.action.back")
        if kind == "batch":
            self.owned_key(kind + "_leave_selection", 27)
        self.observe(kind + "_cancelled", {30: 1, 61: 0, 64: 0, 38: 0, 42: 0, 76: 0},
                     lambda n: "source.notes" in n)
        self.retired_session(kind + "-cancel")
        self.invoke(kind + "_save_cancelled", "source.action.save")
        self.observe(kind + "_cancel_saved", {38: 0, 42: 0, 64: 0, 61: 0, 76: 0})
        self.saved_base(kind + " Cancel", base)
        self.retain(self.profile / "Recovered.pianino", kind + "-cancelled.pianino")
        self.repaint()
        self.frame(kind + "-cancelled.png")
        self.end_child()
        # The CI launcher deliberately permits only this one destination. Move
        # only our exact, retained file inside the same owned profile to free it.
        recovered = self.profile / "Recovered.pianino"
        require(recovered.read_bytes() == base, "owned Cancel output changed before archival")
        recovered.rename(self.profile / "Cancelled-base.pianino")
        self.saved(kind + "_apply_restart")
        self.open_child(kind + "-apply", kind + "_apply_reopen")
        self.observe(kind + "_apply_empty", {315: 1, 70: 0})
        self.invoke(kind + "_versions", "home.versions")
        self.wait(lambda: self.metric(180) == 1 and self.metric(184) == 0, "pending history pane")
        self.call(kind + "_choose_pending", "select", id="versions.item." + version_path.name)
        self.invoke(kind + "_apply_restore", "versions.action.restore")
        self.restored(kind, "apply_restored")
        if kind == "tracks":
            self.owned_key(kind + "_apply", 13)
        else:
            self.invoke(kind + "_apply", "source.action.apply")
        self.observe(kind + "_applied", {38: 1, 39: 0, 61: 0, 64: 0}, lambda n: "source.notes" in n)
        self.invoke(kind + "_undo", "source.action.undo")
        self.observe(kind + "_undone", {38: 0, 39: 1, 42: 0, 76: 0})
        self.invoke(kind + "_save_undone", "source.action.save")
        self.saved_base(kind + " Undo", base)
        self.retain(self.profile / "Recovered.pianino", kind + "-undone.pianino")
        self.end_child()
        self.close()
        self.package_snapshot(package, kind + "-final")

    def run(self, work):
        inputs = create_inputs(self.worker, work / "Sources", self.evidence["fixture_commands"].append)
        self.fixture_snapshot(inputs)
        for kind in KINDS:
            self.run_case(inputs, work, kind)
        self.evidence["fixture_after"] = inventory(inputs["root"])
        require(self.evidence["fixture_after"] == inputs["protected"], "pending route changed synthetic original sources")


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "bank", "midi", "output", "commit"):
        parser.add_argument(name)
    args = parser.parse_args()
    proof = Proof(args.exe, args.bank, args.midi, args.output, args.commit)
    temporary = tempfile.TemporaryDirectory(prefix="pianino-pending-recovery-")
    try:
        proof.run(Path(temporary.name).resolve())
        proof.client.finish()
        proof.evidence["passed"] = True
    except BaseException as error:
        proof.evidence["failure"] = dict(type=type(error).__name__, message=str(error),
                                         step=proof.waiting_for, expected=proof.expected)
        raise
    finally:
        errors = proof.cleanup()
        try:
            temporary.cleanup()
        except Exception as error:
            errors.append(dict(operation="temporary-directory", error=str(error)))
        proof.evidence["cleanup_errors"] = errors
        if errors:
            proof.evidence["passed"] = False
        proof.evidence["elapsed_seconds"] = round(time.monotonic() - proof.started, 3)
        (proof.output / "check.json").write_text(json.dumps(proof.evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    result = verify(proof.output / "check.json", proof.exe, proof.worker, args.commit)
    (proof.output / "independent-readback.json").write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
