"""Bounded, retained cross-process UIA messages for the native setup only."""
import json
from pathlib import Path
import queue
import subprocess
import threading

import rust_setup_receipt as proof


class Client:
    def __init__(self, output, evidence):
        self.evidence = evidence
        self.path = output / "setup-uia-transcript.jsonl"
        self.log = self.path.open("xb")
        self.errors = (output / "setup-uia-stderr.txt").open("xb")
        self.lines = queue.Queue(maxsize=2)
        self.process = subprocess.Popen(
            ["powershell.exe", "-NoLogo", "-NoProfile", "-NonInteractive", "-Mta", "-File",
             str(Path(__file__).with_suffix(".ps1"))],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.errors)
        threading.Thread(target=self.read, daemon=True).start()
        try:
            ready = self.receive()
            proof.exact(ready, dict(ready=True, apartment="MTA", api="System.Windows.Automation", surface="native-setup"), "real setup UIA client")
            evidence["client"] = ready
        except BaseException:
            self.cleanup()
            raise

    def read(self):
        try:
            while True:
                raw = self.process.stdout.readline((1 << 20) + 1)
                self.lines.put(raw, timeout=12)
                if not raw or len(raw) > 1 << 20:
                    return
        except Exception as error:
            self.lines.put(error, timeout=12)

    def receive(self):
        try:
            raw = self.lines.get(timeout=12)
        except queue.Empty as error:
            raise ValueError("setup UIA timed out") from error
        proof.require(isinstance(raw, bytes) and 0 < len(raw) <= 1 << 20 and raw.endswith(b"\n"), "setup UIA exited or exceeded bound")
        self.log.write(raw); self.log.flush(); self.raw = raw
        return proof.uia_json(raw)

    def call(self, label, op, allow_error=False, **args):
        commands = self.evidence["commands"]
        proof.require(len(commands) < 128 and label not in {r["label"] for r in commands}, "setup UIA command bound or duplicate label")
        request = dict(op=op, **args)
        raw = (json.dumps(request, ensure_ascii=False) + "\n").encode("utf-8")
        proof.require(len(raw) <= 4096, "setup UIA input bound")
        self.process.stdin.write(raw); self.process.stdin.flush()
        response = self.receive()
        commands.append(dict(label=label, ordinal=len(commands) + 1, request=request,
                             response_bytes=len(self.raw), response_sha256=proof.digest(self.raw)))
        if not allow_error:
            proof.require(response.get("ok") is True, "setup UIA " + label + ": " + str(response))
        return response

    def finish(self):
        self.call("quit", "quit")
        self.process.stdin.close()
        self.evidence["exit_code"] = self.process.wait(timeout=10)
        proof.exact(self.evidence["exit_code"], 0, "setup UIA client exit")
        self.cleanup()

    def cleanup(self):
        if self.process.poll() is None:
            self.process.kill(); self.process.wait(timeout=10)
        self.log.close(); self.errors.close()
        raw = self.path.read_bytes()
        self.evidence["transcript"] = dict(file=self.path.name, bytes=len(raw), sha256=proof.digest(raw))
