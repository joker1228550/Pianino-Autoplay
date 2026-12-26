#!/usr/bin/env python3
"""Opt-in USER API observation around the retained 25 -> 26 client handoff.

The retained product and original workload source stay at PRODUCT.  This new
driver adds one bounded initial focus barrier and a diagnostic debugger only.
"""
import argparse
import json
from pathlib import Path
import queue
import re
import shutil
import subprocess
import sys
import threading

from diagnostic_user_controller import Controller, OwnedProcess, inventory, write_json
from diagnostic_user_protocol import BOUNDS, PRODUCT, SCHEMA, canonical, digest, require
from diagnostic_user_receipt import (helper_contract, parse, pin, product_source,
    replay_session, source_pins)


class Helper:
    def __init__(self, image, output):
        self.output = Path(output)
        self.output.mkdir()
        target = self.output / "diagnostic_user_helper.exe"
        shutil.copyfile(image, target)
        self.image = target.resolve(strict=True)
        self.error_stream = (self.output / "stderr.raw").open("xb")
        self.process = subprocess.Popen([str(self.image)], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=self.error_stream)
        self.lines, self.transcript = queue.Queue(maxsize=4), []

        def read():
            try:
                while True:
                    line = self.process.stdout.readline(4097)
                    self.lines.put(line, timeout=2)
                    if not line or len(line) > 4096:
                        break
            except BaseException as error:
                self.lines.put(error, timeout=1)

        self.reader = threading.Thread(target=read, daemon=True)
        self.reader.start()

    def receive(self):
        raw = self.lines.get(timeout=20)
        require(isinstance(raw, bytes) and 0 < len(raw) <= 4096 and raw.endswith(b"\n"),
                "native USER helper response bound")
        self.transcript.append(raw)
        (self.output / "transcript.jsonl").write_bytes(b"".join(self.transcript))
        return parse(raw)

    def call(self, command):
        require(command in ("run", "quit"), "unknown helper action")
        self.process.stdin.write((command+"\n").encode("ascii"))
        self.process.stdin.flush()
        return self.receive()

    def cleanup(self):
        errors = []
        for label, action in (("terminate", lambda: self.process.kill() if self.process.poll() is None else None),
                              ("wait", lambda: self.process.wait(timeout=5)),
                              ("join-reader", lambda: self.reader.join(timeout=2)),
                              ("close-stderr", self.error_stream.close)):
            try:
                action()
            except BaseException as error:
                errors.append(dict(stage=label, error=f"{type(error).__name__}: {error}"[:1024]))
        # A secondary cleanup error must not replace the bootstrap failure.
        try:
            write_json(self.output / "cleanup.json", dict(errors=errors, exit_code=self.process.poll()))
        except OSError:
            pass


def helper_preflight(debugger, image, root):
    helper = Helper(image, root / "helper")
    owned = controller = None
    try:
        require(helper.receive() == dict(schema="pianino.user-helper.v1", ready=True, pid=helper.process.pid),
                "native USER helper bootstrap differs")
        owned = OwnedProcess(helper.process, helper.image)
        controller = Controller(debugger, owned, root / "helper/debugger", helper=True)
        controller.start()
        require(helper.call("run").get("ok") is True, "native USER helper lifecycle failed")
        controller.request("finish", "helper-complete")
        require(helper.call("quit") == dict(bye=True, pid=helper.process.pid), "native helper quit differs")
        require(helper.process.wait(timeout=10) == 0, "native USER helper did not exit cleanly")
        controller.close_files()
        session, model = replay_session(root / "helper/debugger", helper.image, helper=True)
        contract = helper_contract(session, model, [parse(line) for line in helper.transcript])
        write_json(root / "helper-result.json", dict(exit_code=0, **contract))
        return dict(helper_exit=0, helper_transcript=pin(root / "helper/transcript.jsonl"))
    finally:
        if controller is not None and not controller.closed:
            controller.abort()
        if controller is not None:
            controller.close_files()
        helper.cleanup()
        if owned is not None:
            owned.close()


def trace_class():
    # This import is deliberately delayed until the exact clean product source
    # directory has been selected.  It never uses another product revision.
    from diagnostic_close_cycles import Cycles

    class UserTrace(Cycles):
        def __init__(self, *args, debugger, root, diagnostic_commit, helper_result, **kwargs):
            self.user_controller = self.user_owner = None
            self.user_key = None
            self.user_points = []
            self.before_attach = None
            self.trace_error = None
            self.initial_barriers = 0
            self.trace_root, self.debugger = Path(root), debugger
            self.diagnostic_commit, self.helper_result = diagnostic_commit, helper_result
            self.user_sources = source_pins(diagnostic_commit)
            super().__init__(*args, **kwargs)
            require(not self.steady and self.count == 50, "USER diagnostic is scoped to original fifty cycles")

        def call(self, label, operation, **arguments):
            if label == "query" and operation == "set-value" and arguments.get("id") == "controls.find":
                require(self.initial_barriers == 0, "initial focus barrier repeated")
                self.wait(lambda: self.host.metric(133) == 1, "ordinary initial search focused")
                self.initial_barriers += 1
            return super().call(label, operation, **arguments)

        def owned(self):
            # The original 180-second deadline, HWND and retained-process
            # checks run first and remain unchanged.
            super().owned()
            if self.user_controller is not None:
                self.user_controller.check()
            rows = self.evidence.get("cycles", [])
            cycle = len(rows)
            client = self.client.process.pid if self.client is not None else 0
            key = cycle, client
            if key == self.user_key or cycle < BOUNDS["first_cycle"] or cycle > BOUNDS["last_cycle"]:
                return
            if self.user_controller is not None and self.user_controller.closed:
                return
            require(rows and rows[-1]["index"] == cycle, "USER boundary has no actual preceding cycle")
            if self.user_controller is None:
                require(cycle == BOUNDS["first_cycle"], "USER trace missed its exact attach boundary")
                self.user_owner = OwnedProcess(self.host.process, self.exe)
                self.before_attach = self.user_owner.sample()
                self.user_controller = Controller(self.debugger, self.user_owner,
                                                  self.output / "user-debugger")
                checkpoint = 0
                self.user_controller.start()
            else:
                checkpoint = len(self.user_controller.checkpoints)
                finish = cycle == BOUNDS["last_cycle"]
                self.user_controller.request("finish" if finish else "sample", f"cycle-{cycle}-client-{client}")
            point = dict(cycle=cycle, client_pid=client, checkpoint=checkpoint,
                         cycle_sha256=digest(canonical(rows[-1])), original_user_objects=rows[-1]["user_objects"])
            self.user_points.append(point)
            self.user_key = key
            write_json(self.output / "user-cycle-progress.json", self.user_points)

        def write_trace(self):
            controller = self.user_controller
            complete = bool(controller is not None and controller.closed and controller.error is None
                            and len(self.user_points) == 13 and self.initial_barriers == 1)
            if controller is not None and not controller.closed:
                self.trace_error = controller.error or "USER trace did not reach normal detach"
                controller.abort()
                controller.error = self.trace_error
                controller._save()
            if controller is not None:
                controller.close_files()
            if self.user_owner is not None:
                self.user_owner.close()
            original = parse((self.trace_root / "original-short-cycles.json").read_bytes())
            trace = dict(schema=SCHEMA, product_commit=PRODUCT, workload_source_commit=PRODUCT,
                diagnostic_commit=self.diagnostic_commit, bounds=BOUNDS, source_files=self.user_sources,
                diagnostic_only=True, original_gate_unchanged=True, root_cause_proven=False,
                full_user_coverage=False, product_rebuilt=False,
                preflight_barrier="metric-133-before-single-initial-query",
                origin=pin(self.trace_root / "origin.json"),
                original_short_cycles=pin(self.trace_root / "original-short-cycles.json"),
                original_short_outcome=dict(passed=original["passed"], cycles=len(original.get("cycles", [])),
                                            error=original.get("error")),
                instrumented_cycles=pin(self.output / "cycles.json"),
                original_workload_passed=self.evidence["passed"],
                original_workload_error=self.evidence.get("error"),
                complete=complete, error=None if complete else self.trace_error or "USER diagnostic incomplete",
                before_attach=self.before_attach, cycle_points=self.user_points, **self.helper_result)
            write_json(self.trace_root / "user-trace.json", trace)

    return UserTrace


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--helper", type=Path, required=True)
    parser.add_argument("--product-source", type=Path, required=True)
    parser.add_argument("--diagnostic-commit", required=True)
    parser.add_argument("--observe-owned-user-api", action="store_true", required=True)
    args = parser.parse_args()
    require(sys.platform == "win32", "USER diagnostic needs native Windows")
    root = args.root.resolve(strict=True)
    product_source(args.product_source)
    from c9_retained_inputs import verify as verify_inputs
    verify_inputs(root / "proof/portable", root, PRODUCT)
    source_pins(args.diagnostic_commit)
    debugger = inventory(root)
    helper_result = helper_preflight(debugger, args.helper.resolve(strict=True), root)
    proof = trace_class()(root / "proof/bin/pianino-neon.exe", root / "proof/bin/piano.bin",
        root / "proof/window", PRODUCT, debugger=debugger, root=root,
        diagnostic_commit=args.diagnostic_commit, helper_result=helper_result)
    try:
        result = proof.run_cycles()
    finally:
        proof.write_trace()
    # An original strict resource failure still raises from run_cycles, after
    # both original evidence and the independent trace have been retained.
    print(json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
