"""Qualify sampled thread identity/GUI/start-PC on this run's owned fixture."""
import ctypes as C
import json
import os
from pathlib import Path
import queue
import secrets
import shutil
import subprocess
import threading
import time

from diagnostic_handle_types import OwnedHandleTypes, calibrate_known_types
from diagnostic_thread_ownership import (PHASES, QUAL_SCHEMA, file_row, parse_json,
    require, source_rows, verify_qualification)
from diagnostic_threads import ThreadApi, ThreadObserver
from t34_user_observer import Job, environment
from t34_user_receipt import image_size


def new_session():
    api = ThreadApi()
    handle = api.open_process(0x00101000, False, os.getpid())
    require(handle, "retain observer process identity")
    try:
        return dict(**api.process_identity(handle), nonce=secrets.token_hex(16), origin_ns=time.perf_counter_ns())
    finally:
        api.close(handle)


class Transcript:
    def __init__(self, process, path):
        self.process, self.path = process, path
        self.rows, self.error = queue.Queue(maxsize=8), None
        self.thread = threading.Thread(target=self.read, name="owned-thread-fixture-reader", daemon=True)
        self.thread.start()

    def read(self):
        try:
            total, count = 0, 0
            with self.path.open("xb") as stream:
                while True:
                    raw = self.process.stdout.readline(8193)
                    if not raw:
                        break
                    count += 1
                    total += len(raw)
                    require(len(raw) <= 8192 and raw.endswith(b"\n") and total <= 65536 and count <= len(PHASES),
                            "owned thread fixture transcript bound")
                    stream.write(raw)
                    stream.flush()
                    self.rows.put(raw, timeout=2)
        except BaseException as error:
            self.error = str(error)

    def receive(self, phase):
        row = parse_json(self.rows.get(timeout=10))
        require(self.error is None and row.get("phase") == phase, "native fixture phase/reader differs")
        return row

    def finish(self):
        self.thread.join(timeout=5)
        require(not self.thread.is_alive() and self.error is None and self.rows.empty(),
                "fixture transcript did not drain normally")


def qualify(exe, output, commit, owner_session):
    output = Path(output)
    output.mkdir(parents=True, exist_ok=False)
    exe = Path(exe).resolve(strict=True)
    require(exe.name.lower() == "t34_thread_fixture.exe", "owned thread fixture filename differs")
    image_size(exe.read_bytes())
    copied = output / "t34_thread_fixture.exe"
    shutil.copyfile(exe, copied)
    report = dict(schema=QUAL_SCHEMA, commit=commit, source_files=source_rows(commit),
        session=owner_session, fixture_exe=file_row(copied), passed=False,
        process_exit=None, cleanup_errors=[], commands=[], studio_executed=False,
        root_cause_proven=False, strict_t34_accepted=False)
    process = reader = observer = job = stderr = None
    failure = None
    try:
        report["local_types"] = calibrate_known_types()
        require(report["local_types"].get("status") == "observed", "same-run owned type calibration unavailable")
        job = Job()
        stderr = (output / "thread-fixture.stderr.txt").open("xb")
        process = subprocess.Popen([str(copied), "--owned-thread-fixture-v1"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr, env=environment())
        job.attach(process)
        reader = Transcript(process, output / "thread-fixture.jsonl")
        ready = reader.receive(PHASES[0])
        require(ready.get("pid") == process.pid, "native thread fixture process differs")
        observer = ThreadObserver(process.pid, copied, output, owner_session)
        require(observer.identity["created_filetime"] == ready.get("process_created_filetime"),
                "fixture native creation identity differs")
        # This is the exact CreateThread handle retained by our native fixture.
        # The read-only process table query never duplicates a target handle.
        known = {ready["threads"][0]["original_handle"]: "Thread"}
        report["fixture_type_input"] = dict(pid=process.pid,
            created_filetime=ready["process_created_filetime"], tid=ready["threads"][0]["tid"],
            thread_created_filetime=ready["threads"][0]["created_filetime"], handle=ready["threads"][0]["original_handle"])
        report["fixture_thread_type"] = OwnedHandleTypes(observer.handle)._sample(known)
        require(report["fixture_thread_type"].get("status") == "observed"
                and report["fixture_thread_type"]["types"].get("Thread") == report["local_types"]["types"].get("Thread"),
                "owned fixture Thread type does not match this run's calibration")
        current = ready
        for index, phase in enumerate(PHASES[:-1]):
            observer.sample(phase, index, {"fixture_user_objects":current["user_objects"]})
            if index == len(PHASES)-2:
                # The last native receipt may immediately precede process
                # exit. Finish the live-process observer before requesting it.
                report["observer"] = observer.finish()
            require(process.poll() is None, "owned fixture exited before its next phase")
            report["commands"].append(dict(command="next", expected_phase=PHASES[index+1], at_ns=time.perf_counter_ns()))
            process.stdin.write(b"next\n")
            process.stdin.flush()
            current = reader.receive(PHASES[index+1])
        process.stdin.close()
        report["process_exit"] = process.wait(timeout=10)
        reader.finish()
        require(report["process_exit"] == 0 and current.get("handles_closed") is True,
                "native fixture did not close its owned handles and exit")
        report["passed"] = True
    except BaseException as error:
        failure = error
        report["error"] = f"{type(error).__name__}: {error}"
    finally:
        if process is not None:
            try:
                if process.poll() is None:
                    process.kill()
                process.wait(timeout=10)
                if reader is not None:
                    reader.finish()
                for pipe in (process.stdin, process.stdout):
                    if pipe is not None and not pipe.closed:
                        pipe.close()
            except BaseException as error:
                report["cleanup_errors"].append(str(error))
        if observer is not None and not observer.closed:
            try:
                report["observer"] = observer.finish()
            except BaseException as error:
                report["cleanup_errors"].append(str(error))
        if stderr is not None:
            stderr.close()
        if job is not None:
            try:
                job.close()
            except BaseException as error:
                report["cleanup_errors"].append(str(error))
        for key, name in (("fixture_transcript", "thread-fixture.jsonl"), ("samples", "thread-samples.jsonl"),
                          ("stderr", "thread-fixture.stderr.txt")):
            if (output / name).is_file():
                report[key] = file_row(output / name)
        report["ended_ns"] = time.perf_counter_ns()
        if report["cleanup_errors"]:
            report["passed"] = False
        (output / "thread-qualification.json").write_text(
            json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    if failure is not None:
        raise failure
    return verify_qualification(output, commit)
