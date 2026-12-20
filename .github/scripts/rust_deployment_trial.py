"""Bounded real Windows A -> B -> C -> B and failed-update recovery proof."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import rust_candidate_trial as native
import rust_deployment_receipt as proof


class DeploymentProof(native.NativeProof):
    # Reuse the existing owned process/Win32 capture and immutable file writers.
    # No monkey-patching of the historical A/B proof or its pinned identities.
    def __init__(self, args):
        proof.require(sys.platform == "win32", "deployment proof requires actual Windows")
        self.args = args
        self.output = args.output.resolve()
        self.work = self.output.with_name(self.output.name + "-work")
        proof.require(not self.output.exists() and not self.work.exists(), "new proof/work directories required")
        self.output.mkdir(parents=True)
        self.work.mkdir()
        self.pin_document, self.portables_parsed = proof.inputs(args.pins, {s.upper(): getattr(args, s + "_zip") for s in "abc"})
        self.pins = self.pin_document["slots"]
        self.signatures = proof.signatures(args.signatures, self.pin_document, self.portables_parsed, args.commit)
        self.signing = self.output / "signatures"
        shutil.copytree(args.signatures, self.signing)
        self.slots, self.portables = {}, {}
        self.record = dict(schema="pianino.rust-deployment.native.v1", commit=args.commit,
                           synthetic_profile=True, profile_songs=1, user_playlist_used=False,
                           inference=False, physical_audio=False, physical_input=False,
                           publisher_signature_verified=False, outer_packages_signed=False,
                           production_installer=False, release_accepted=False, passed=False,
                           inputs={}, observations=[], commands=[], trials=[], captures=[], states=[],
                           profile_inventories=[], clean_exits=[], source_manifest=[],
                           release_checkpoints=[], retained_releases={})
        self.record["pins"] = self.file("deployment-inputs.json", args.pins.read_bytes())
        for slot, value in self.portables_parsed.items():
            proof.release_inventory(value)
            folder = self.work / ("Studio-" + slot)
            folder.mkdir()
            for name in proof.common.payload_order(value.files, value.schema):
                native.write_new(folder / name, value.files[name])
            row = self.file("inputs/portable-" + slot + ".zip", value.raw)
            self.record["inputs"][slot] = row
            self.portables[slot] = self.output / row["file"]
            self.slots[slot] = folder
        self.profile = self.work / "Profile"
        for name, raw in proof.common.fixture_files().items():
            native.write_new(self.profile / name, raw)
        self.initial_profile = self.expected_profile = native.inventory(self.profile)
        self.Owned, self.View, self.sharing_denial = native.windows_api()
        self.journals = {}
        self.last_stage = {}
        for name in ("main", "failures"):
            path = self.work / ("journal-" + name)
            path.mkdir()
            self.journals[name] = path
        self.record["helper"] = self.file("deployment-supervisor.exe", args.helper.read_bytes())
        self.record["compiler"] = self.file("deployment-rustc.txt", (args.helper.parent / "rustc.txt").read_bytes())
        for name in proof.SOURCE_FILES:
            raw = (proof.ROOT / name).read_bytes()
            frozen = subprocess.check_output(["git", "show", args.commit + ":" + name], cwd=proof.ROOT)
            proof.exact(raw, frozen, "source changed after checkout: " + name)
            self.record["source_manifest"].append(dict(path=name, **self.file("source/" + name, raw)))
        self.save_profile("initial")
        self.save_releases("staged")

    def save_releases(self, stage):
        proof.exact(stage, proof.RELEASE_STAGES[len(self.record["release_checkpoints"])],
                    "release checkpoint order")
        slots = {}
        for slot in "ABC":
            portable = self.portables_parsed[slot]
            actual = proof.common.retained_files(self.slots[slot], portable.files, portable.schema)
            slots[slot] = proof.release_inventory(portable, actual)
            if stage == "failures-final":
                proof.exact(proof.contract.bounded_file(self.portables[slot]), portable.raw,
                            "original Portable changed during deployment")
                files = []
                for row in slots[slot]["files"]:
                    name = row["path"]
                    files.append(dict(path=name, **self.file(
                        "retained/Studio-" + slot + "/" + name, actual[name])))
                self.record["retained_releases"][slot] = dict(slots[slot], files=files)
        self.record["release_checkpoints"].append(dict(stage=stage, slots=slots))

    def cleanup_work(self):
        # This private directory was created once by this controller. Every
        # native trial has already reaped its owned Job; retained bytes and
        # journals live in the separate proof directory.
        proof.require(not self.record.get("process_failures"), "owned child cleanup is incomplete")
        proof.exact([row["stage"] for row in self.record["release_checkpoints"]],
                    list(proof.RELEASE_STAGES), "release bytes must be checked before cleanup")
        shutil.rmtree(self.work)
        proof.require(not self.work.exists(), "synthetic deployment work remains")
        self.record["work_cleanup"] = dict(scope="owned-deployment-work", removed=True)

    def envelope(self, name):
        slot = name[0]
        return [self.signing / "deployment-public.bin", self.signing / f"deployment-{name}.manifest",
                self.signing / f"deployment-{name}.sig", self.portables[slot]]

    def single(self, mode, journal, slot):
        return [self.args.helper, mode, self.journals[journal], self.profile, self.slots[slot],
                *self.envelope(slot), "0"]

    def pair(self, mode, journal, a, b):
        left, right = self.envelope(a), self.envelope(b)
        return [self.args.helper, mode, self.journals[journal], self.profile, left[0],
                self.slots[a[0]], *left[1:], self.slots[b[0]], *right[1:]]

    def save_state(self, stage, journal):
        # NativeProof.finish_owned passes the exact Path during a failed cleanup.
        path = self.journals[journal] if isinstance(journal, str) else journal
        super().save_state(stage, path)
        name = next(n for n, p in self.journals.items() if p == path)
        self.last_stage[name] = stage

    def action(self, label, mode, a, b=None, journal="main", expected=0):
        before = self.last_stage[journal]
        argv = self.pair(mode, journal, a, b) if b else self.single(mode, journal, a)
        super().command(label, argv, expected)
        row = self.record["commands"][-1]
        row.update(mode=mode, before=before, journal=journal, envelopes=[a, b] if b else [a])
        self.save_state(label, journal)

    def trial(self, label, journal, slot, mode, terminal, capture=None):
        command = self.single(mode, journal, slot)
        child = None
        ordinary = mode == "launch-installed"
        acknowledge = terminal == "Accepted"
        with subprocess.Popen([str(value) for value in command], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=self.env()) as manager:
            lines = native.Lines(manager.stdout)
            try:
                proof.exact(lines.next(), proof.verified(slot, self.pins), "signed trial identity")
                if ordinary:
                    selected = lines.next()
                    proof.require(selected.startswith("INSTALLED " + self.pins[slot]["portable_sha256"] + " "),
                                  "ordinary launch uses another selected release")
                started = lines.next().split()
                proof.require(len(started) == 2 and started[0] == "STARTED" and started[1].isdigit(), "missing owned PID")
                child = self.Owned(int(started[1]), self.slots[slot] / "Pianino_Studio.exe")
                view = self.View(child)
                view.wait(view.locate, label + " real main window")
                self.observe(label + "-home", view, slot)
                expected_lines = 3 if ordinary else 2
                proof.require(len(lines.records) == expected_lines, "window alone acknowledged startup")
                self.save_state(label + "-waiting", journal)
                frame = None
                if acknowledge or ordinary:
                    view.library()
                    view.wait(lambda: view.metric(190) == 1 and view.metric(191) == 1, label + " opened actual library")
                    self.observe(label + "-library", view, slot, capture)
                if acknowledge:
                    reply = lines.next()
                    parts = reply.split()
                    proof.require(len(parts) == 7, "missing real startup reply")
                    frame = next(raw for raw in lines.records if raw.startswith(b"PNREADY1 "))
                    proof.common.ready_frame(frame, self.pins[slot]["portable_sha256"], child.pid, parts[3])
                    proof.exact(lines.next(), "ACCEPTED", "startup was not accepted")
                if acknowledge or ordinary:
                    view.close()
                    code = 0
                    self.record["clean_exits"].append(dict(label=label, slot=slot, pid=child.pid, code=0))
                else:
                    proof.require(len(lines.records) == expected_lines, "unrequested Ready accepted")
                    child.kill()
                    code = child.wait(timeout=5)
                    proof.require(code != 0, "early exit did not stop the owned child")
                    proof.exact(lines.next(), terminal, "early exit policy")
                proof.exact(lines.next(), f"EXIT {code}", "actual child exit")
                proof.require(manager.wait(timeout=8) == 0, "helper failed")
                stdout, stderr = lines.finish(), manager.stderr.read(8193)
                proof.exact(stderr, b"", "helper stderr")
                row = dict(label=label, journal=journal, slot=slot, mode=mode, terminal=terminal,
                           pid=child.pid, helper_pid=manager.pid, child_exit_code=code,
                           helper_exit_code=manager.returncode, application_ci_mode=True,
                           argv=[str(value) for value in command],
                           image_sha256=proof.digest(child.image.read_bytes()),
                           stdout=self.file("raw/" + label + ".stdout", stdout),
                           stderr=self.file("raw/" + label + ".stderr", stderr))
                if frame is not None:
                    row["ready"] = self.file("raw/" + label + ".ready", frame)
                self.record["trials"].append(row)
            finally:
                self.finish_owned(label, manager, child, lines, self.journals[journal], sys.exc_info()[1])
        self.save_state(label + "-finished", journal)
        self.save_profile(label)

    def run(self):
        self.trial("chain-A", "main", "A", "first", "Accepted")
        self.action("initialize", "install-init", "A")
        self.action("offer-B", "offer-installed", "A", "B")
        self.trial("chain-B", "main", "B", "install-first", "Accepted")
        self.action("select-B", "select-installed", "A", "B")
        self.action("offer-C", "offer-installed", "B", "C")
        self.trial("chain-C", "main", "C", "install-first", "Accepted", "deployment-C-library.png")
        self.action("select-C", "select-installed", "B", "C")
        self.action("rollback-C", "rollback-installed", "B", "C")
        self.trial("chain-rollback-B", "main", "B", "launch-installed", "PreviouslyAccepted", "deployment-rollback-B-library.png")
        self.action("reject-old-single-C", "run-accepted", "C", expected=3)
        self.action("reject-replay-C", "offer-installed", "B", "C", expected=3)
        self.action("reject-resequence-C", "offer-installed", "B", "C-resequence", expected=3)
        self.action("reject-resequence-B", "offer-installed", "B", "B-resequence", expected=3)
        self.action("reject-stale-current", "offer-installed", "A", "B", expected=3)
        self.action("reject-reinitialize", "install-init", "A", expected=3)
        self.action("reject-retired-launch", "launch-installed", "C", expected=3)
        self.save_state("main-final", "main")
        self.save_releases("main-final")

        self.trial("failure-A", "failures", "A", "first", "Accepted")
        self.action("failure-initialize", "install-init", "A", journal="failures")
        self.action("failure-offer-B", "offer-installed", "A", "B", journal="failures")
        self.trial("failure-B-first", "failures", "B", "install-first", "RetryManually")
        self.trial("failure-B-retry", "failures", "B", "install-retry", "Previous")
        self.save_releases("failed-B-cleanup")
        self.action("failure-reject-replay", "offer-installed", "A", "B", journal="failures", expected=3)
        self.action("failure-reject-floor", "offer-installed", "A", "C-regressive", journal="failures", expected=3)
        self.action("failure-reject-old-path", "first", "B", journal="failures", expected=3)
        self.action("failure-offer-C", "offer-installed", "A", "C", journal="failures")
        self.trial("failure-C", "failures", "C", "install-first", "Accepted")
        self.action("failure-rollback-C", "rollback-installed", "A", "C", journal="failures")
        self.trial("failure-rollback-A", "failures", "A", "launch-installed", "PreviouslyAccepted")
        self.save_state("failures-final", "failures")
        self.save_releases("failures-final")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("pins", "a-zip", "b-zip", "c-zip", "signatures", "helper", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    for name in ("pins", "a_zip", "b_zip", "c_zip", "signatures", "helper", "output"):
        setattr(args, name, getattr(args, name).resolve())
    controller = DeploymentProof(args)
    try:
        controller.run()
        controller.cleanup_work()
        controller.record["passed"] = True
        path = args.output / "deployment-check.json"
        native.write_json(path, controller.record)
        summary = proof.verify(path, args.commit)
        native.write_json(args.output / "deployment-summary.json", summary)
        print("DEPLOYMENT_NATIVE_PASS " + json.dumps(summary, sort_keys=True), flush=True)
    except BaseException as error:
        native.write_json(args.output / "deployment-failure.json", dict(
            controller.record, passed=False, failure_type=type(error).__name__, failure=str(error)))
        raise


if __name__ == "__main__":
    main()
