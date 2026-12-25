"""One fresh reuse50; held-image binding at detach and symbols after target exit.

The supervised worker owns both the image handles and the DbgHelp session.
No handle value is transferred to another process. The original capture
producer/readers and every original resource sample remain unchanged.
"""
import argparse
import ctypes as C
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parents[3]
for folder in ("t34_htrace", "t34_symbols"):
    sys.path.insert(0, str(ROOT / "rust/progress" / folder))

from binding import EXE_SHA, PRODUCT, require
import module_capture
from disk_identity import (Budget, MAX_FILES, MAX_TOTAL_FILE_BYTES, NativeFiles, hold_image, same,
                           CorrespondenceRefusal, MetadataBudget, OBSERVATION_LIMITS, error_record, request_id)
from disk_receipt import SCHEMA, digest, file_record, plan, read, source_guard, validate_target_binding, write
from symbol_receipt import canonical

MAX_CAPTURE_SECONDS = 720
MAX_RESOLVE_SECONDS = 300
MAX_LOG_BYTES = 8 << 20


class ObservationJournal:
    """Append and flush each bounded observation while its hFile is still open."""
    def __init__(self, path, context):
        self.path = path
        require(not path.exists(), "fresh image observation journal required")
        self.rows = []
        self.bytes = 0
        self.failed = False
        self.emit("start", dict(schema="pianino.t34-owned-image.observations.v1",
                                context=context, limits=OBSERVATION_LIMITS))

    def emit(self, event, fields):
        require(not self.failed, "image observation journal failed previously")
        try:
            instant = time.monotonic_ns()
            require(not self.rows or self.rows[-1]["monotonic_ns"] <= instant, "image observation clock order")
            row = dict(event=event, ordinal=len(self.rows) + 1, monotonic_ns=instant, **fields)
            raw = canonical(row) + b"\n"
            require(self.bytes + len(raw) <= OBSERVATION_LIMITS["journal_bytes"], "image observation journal byte bound")
            with self.path.open("ab") as stream:
                require(stream.write(raw) == len(raw), "short image observation journal write")
                stream.flush()
                os.fsync(stream.fileno())
            self.bytes += len(raw)
            self.rows.append(json.loads(raw))
        except BaseException:
            self.failed = True
            raise

    def attempts(self):
        return [row for row in self.rows if row["event"] == "attempt"]

    def finish(self):
        opened = {row["index"] for row in self.attempts() if row["handle_open"]}
        releases = [row for row in self.rows if row["event"] == "release"]
        closed = len(releases) == len(opened) and {row["index"] for row in releases} == opened
        closed = closed and all(row["success"] is True for row in releases)
        self.emit("end", dict(handles_closed=closed, release_count=len(releases)))
        require(closed, "observed image handle release incomplete")


class Pool:
    def __init__(self, output=None, supervisor_pid=None):
        self.held = []
        self.errors = []
        self.plan = None
        self.owned_target_image = None
        self.resources_completed_ns = self.terminal_identity_ns = self.qd_completed_ns = 0
        self.target_exit_ns = 0
        self.pid = None
        self.client_exited = False
        self.output = output
        self.supervisor_pid = supervisor_pid
        self.events = []
        self.journal = None
        self.proof_context = self.source = None
        self.owner_thread = None
        self.owner_thread_failure = None

    def mark(self, name, details):
        instant = time.monotonic_ns()
        # A monotonic clock may return the same Windows tick twice. The raw
        # ordinal and this serialized callback preserve causal order.
        require(not self.events or self.events[-1]["monotonic_ns"] <= instant, "lifecycle clock order")
        row = {"ordinal": len(self.events) + 1, "event": name, "monotonic_ns": instant,
               "worker_pid": os.getpid(), "supervisor_pid": self.supervisor_pid,
               "target_pid": self.pid, "details": details}
        self.events.append(row)
        if self.output is not None:
            with (self.output / "owned-lifecycle.jsonl").open("ab") as out:
                out.write(canonical(row) + b"\n")
                out.flush()
        setattr(self, name, instant)
        return instant

    def collect(self, controller):
        require(self.resources_completed_ns > 0 and self.client_exited and self.plan is None,
                "image collection before final resource completion or repeated")
        controller.verify_paused()
        fatal = None
        try:
            self.plan = plan(controller.output, detached=False)
            require(self.pid == self.plan["pid"], "post-measurement owned PID differs")
            api = NativeFiles(controller.owned)
            self.owned_target_image = {"path": api.application_path, "sha256": api.application_sha256}
            validate_target_binding(self.owned_target_image, self.plan["owned_target_image"])
            require(self.proof_context is not None and self.source is not None and self.output is not None,
                    "image observation source context absent")
            header = {**self.proof_context, "worker_pid": os.getpid(), "supervisor_pid": self.supervisor_pid,
                **{key: self.plan[key] for key in ("pid", "capture_nonce", "exe_sha256", "owned_target_image",
                                                  "terminal_frame", "terminal_sidecar")},
                "source_sha256": digest(canonical(self.source)), "resources_completed_ns": self.resources_completed_ns,
                "resource_anchor_sha256": digest(canonical(self.events[0]))}
            self.journal = ObservationJournal(self.output / "image-observations.jsonl", header)
            budget = Budget()
            metadata_budget = MetadataBudget()
            total = 0
            for index, module in enumerate(self.plan["modules"]):
                require(len(self.held) < MAX_FILES, "held image count bound")
                def observe(event, fields, index=index, module=module):
                    data = dict(index=index, request_id=request_id(module), **fields)
                    if event == "attempt":
                        data["module"] = module
                    self.journal.emit(event, data)
                try:
                    held = hold_image(api, module, controller.verify_paused, budget,
                                      observe=observe, metadata_budget=metadata_budget)
                except CorrespondenceRefusal as error:
                    self.errors.append("ValueError: " + str(error))
                    continue
                self.held.append(held)
                total += held.record["file"]["file_bytes"]
                require(total <= MAX_TOTAL_FILE_BYTES, "held file total size bound")
            controller.verify_paused()
        except BaseException as error:
            fatal = error_record(error)
            self.errors.append(f"{type(error).__name__}: {error}"[:512])
        if self.journal is not None:
            try:
                attempts = self.journal.attempts()
                counts = {status: sum(row["status"] == status for row in attempts)
                          for status in ("held", "refused", "aborted")}
                self.journal.emit("collection-finished", dict(attempted=len(attempts), **counts,
                    remaining=len(self.plan["modules"]) - len(attempts), error=fatal))
            except BaseException as error:
                self.errors.append(f"{type(error).__name__}: {error}"[:512])
        self.mark("terminal_identity_ns", {"available": not self.errors,
            "terminal_frame": self.plan["terminal_frame"] if self.plan else None,
            "terminal_sidecar": self.plan["terminal_sidecar"] if self.plan else None,
            "held_records_sha256": digest(canonical([held.record for held in self.held]))})

    def close(self):
        errors = []
        for held in reversed(self.held):
            try:
                held.close()
            except BaseException as error:
                errors.append(f"{type(error).__name__}: {error}"[:256])
        if self.journal is not None:
            try:
                self.journal.finish()
            except BaseException as error:
                errors.append(f"{type(error).__name__}: {error}"[:256])
        try:
            self.close_owner_thread()
        except BaseException as error:
            errors.append(f"{type(error).__name__}: {error}"[:256])
        require(not errors, "held image cleanup failed: " + "; ".join(errors))

    def close_owner_thread(self):
        if self.owner_thread is not None:
            self.owner_thread.close()

    def owner_thread_report(self):
        observation = self.owner_thread.report() if self.owner_thread is not None else self.owner_thread_failure
        return {"schema": "pianino.t34-owned-image.owner-thread-envelope.v1",
                **(self.proof_context or {}), "source_sha256": digest(canonical(self.source)),
                "worker_pid": os.getpid(), "supervisor_pid": self.supervisor_pid,
                "target_pid": self.pid, "exe_sha256": EXE_SHA,
                "capture_nonce": self.plan["capture_nonce"] if self.plan is not None else None,
                "observation": observation}


def workload(repo, pool):
    from owner_thread import OwnerThread
    Base = module_capture.workload(repo)

    class ImageController(module_capture.MetadataController):
        def _collect(self, start, phase, seconds=30):
            frame = super()._collect(start, phase, seconds)
            require(pool.owner_thread is not None, "owner thread was not held before debugger attachment")
            pool.owner_thread.sample(frame, self.verify_paused, nonce=self.nonce)
            if phase == "detach":
                pool.collect(self)
            return frame

        def finish(self):
            try:
                super().finish()
                pool.mark("qd_completed_ns", {"debugger_exit": self.process.returncode, "detached": self.closed})
            except BaseException:
                # Retain the original detach exception. Pool.close separately
                # retries the idempotent observation of any failed cleanup.
                try:
                    pool.close_owner_thread()
                except BaseException:
                    pass
                raise
            pool.close_owner_thread()

    class ImageCycles(Base):
        def open_debugger(self):
            pool.pid = self.debug_target.process.pid
            require(pool.owner_thread is None and pool.owner_thread_failure is None,
                    "owner thread capture cannot restart")
            try:
                # The held thread generation exists before !htrace is enabled.
                pool.owner_thread = OwnerThread(self.debug_target, int(self.host.main))
            except BaseException as error:
                pool.owner_thread_failure = getattr(error, "report", None)
                raise
            return ImageController(self.cdb, self.debug_target, self.output / "debugger")

        def checkpoint(self, phase, *, snapshot=False):
            super().checkpoint(phase, snapshot=snapshot)
            if phase == "after_final_exit":
                require(len(self.evidence["cycles"]) == 50 and self.client is None,
                        "final resource completion requires all cycles and client exit")
                pool.client_exited = True
                pool.mark("resources_completed_ns", {"cycle_count": len(self.evidence["cycles"]),
                    "checkpoints_sha256": digest(canonical(self.evidence["checkpoints"])),
                    "cycles_sha256": file_record(self.output / "cycle-progress.jsonl")["sha256"],
                    "last_phase": phase, "client_exited": True})

        def run(self):
            result = super().run()
            require(result["normal_detach"] is True and result["process_exit"] == 0
                    and self.host.process.poll() == 0, "target exit/qd incomplete")
            pool.mark("target_exit_ns", {"target_exit_code": self.host.process.returncode,
                                        "normal_detach": result["normal_detach"]})
            return result

    return ImageCycles


def context(args):
    require(os.environ.get("GITHUB_SHA") == args.commit, "owned proof GitHub SHA differs")
    run, attempt = os.environ.get("GITHUB_RUN_ID", ""), os.environ.get("GITHUB_RUN_ATTEMPT", "")
    require(run.isdecimal() and attempt.isdecimal() and int(run) > 0 and int(attempt) > 0,
            "exact same-run context missing")
    return {"proof_commit": args.commit, "product_commit": PRODUCT,
            "run_id": int(run), "run_attempt": int(attempt)}


def manifest(args, source, pool, job):
    current = plan(args.output / "capture/reuse/diagnostic-export/debugger", detached=True)
    require(same(current, pool.plan) and not pool.errors and len(pool.held) == len(current["requests"]),
            "complete fresh held-image set unavailable")
    require(pool.owned_target_image is not None and pool.owned_target_image["sha256"] == EXE_SHA
            and pool.owned_target_image["path"].casefold() ==
                str((args.retained / "bin/pianino-neon.exe").resolve(strict=True)).casefold(),
            "owned target path differs from exact retained input")
    validate_target_binding(pool.owned_target_image, current["owned_target_image"])
    debug = args.output / "capture/reuse/diagnostic-export/debugger"
    refs = {"frames": file_record(debug / "frames.json"),
            "module_index": file_record(debug / "module-identities/index.json"),
            "arm": file_record(debug.parent / "htrace-arm.json"),
            "capture_result": file_record(args.output / "capture/result.json"),
            "terminal_frame": current["terminal_frame"], "terminal_sidecar": current["terminal_sidecar"]}
    pool.mark("resolver_begin_ns", {"held_count": len(pool.held),
                                   "requests_sha256": digest(canonical(current["requests"]))})
    refs["lifecycle"] = file_record(args.output / "owned-lifecycle.jsonl")
    times = {"resources_completed_ns": pool.resources_completed_ns,
             "terminal_identity_ns": pool.terminal_identity_ns, "qd_completed_ns": pool.qd_completed_ns,
             "target_exit_ns": pool.target_exit_ns, "resolver_begin_ns": pool.resolver_begin_ns}
    require(all(type(t) is int and t > 0 for t in times.values())
            and all(a <= b for a, b in zip(times.values(), list(times.values())[1:])), "phase timing order")
    return {"schema": SCHEMA, **context(args), **{key: current[key] for key in
            ("pid", "capture_nonce", "exe_sha256", "requests", "references")},
            "worker_pid": os.getpid(), "supervisor_pid": args.supervisor_pid, "job": job,
            "resource_samples_complete": True, "resource_sample_count": 50,
            "normal_detach": True, "target_exit_code": 0, "client_exited": True,
            "phase_timestamps": times, "source": source, "capture_refs": refs,
            "owned_target_image": pool.owned_target_image,
            "images": [held.record for held in pool.held],
            "invocation": {"adapter": "module_capture.workload-subclass", "worker_job_added": True,
                           "zero_instrumentation_influence_claimed": False}}


def worker(args):
    # This exact child is assigned to the kill-on-close Job before it may start.
    line = sys.stdin.buffer.readline(256)
    require(line.endswith(b"\n") and len(line) <= 256, "bounded worker bootstrap absent")
    start = json.loads(line)
    require(same(start, {"start": args.token, "supervisor_pid": args.supervisor_pid,
                      "assigned_before_start": True, "kill_on_close": True}), "owned Job bootstrap differs")
    require(args.supervisor_pid > 0 and args.supervisor_pid != os.getpid(), "worker parent identity")
    pool = Pool(args.output, args.supervisor_pid)
    result = {"schema": "pianino.t34-owned-image.capture.v1", "status": "incomplete",
              "held_handles_closed": False, "cache_deleted": False,
              "root_cause_proven": False, "full_T34_accepted": False,
              "full_mapped_image_byte_match": False, "allocation_time_module_generation_proven": False,
              "zero_instrumentation_influence_claimed": False, "image_files_saved": False, "pdb_files_saved": False}
    code = 1
    try:
        source = source_guard(args.repo, args.commit)
        result.update(source=source, **context(args))
        pool.source, pool.proof_context = source, context(args)
        abi = read(args.output / "sdk-abi.json", 64 << 10)
        original_factory = module_capture.workload
        original_argv = sys.argv
        Base = workload(args.repo, pool)
        try:
            module_capture.workload = lambda _: Base
            sys.argv = [module_capture.__file__, str(args.repo), str(args.retained),
                        str(args.output / "capture"), args.commit]
            try:
                module_capture.main()
            except SystemExit as error:
                require(error.code == 0, "original module capture did not complete")
        finally:
            module_capture.workload = original_factory
            sys.argv = original_argv
        result["disk_errors"] = pool.errors
        result["disk_images_observed"] = len(pool.held)
        import module_receipt
        original_readback = module_receipt.verify(args.output / "capture", args.retained, args.repo, args.commit)
        result["original_module_readback_status"] = original_readback["status"]
        if original_readback["status"] != "complete":
            pool.errors.append("original-module-metadata-unavailable")
        require(not pool.errors and pool.plan is not None, "held image metadata unavailable")
        from owner_thread import validate as validate_owner_thread
        debug = args.output / "capture/reuse/diagnostic-export/debugger"
        frames = read(debug / "frames.json")
        arm = read(debug.parent / "htrace-arm.json")
        validate_owner_thread(pool.owner_thread.report(), pid=pool.pid, hwnd=arm["process"]["hwnd"],
                              image_sha256=EXE_SHA, nonce=frames["nonce"], frames=frames["frames"])
        proof = manifest(args, source, pool, {"assigned_before_start": True, "kill_on_close": True})
        write(args.output / "owned-manifest.json", proof)
        from image_resolver import resolve_owned_images
        lookup = resolve_owned_images(tuple(pool.held), proof, args.output / "image-symbols.json",
                                      cache=args.cache, sdk_abi=abi)
        require((args.output / "image-symbols.json").is_file(), "resolver output absent")
        result["lookup"] = file_record(args.output / "image-symbols.json")
        result["lookup_status"] = lookup["summary"]["lookup_status"]
        result["status"] = "complete"
        code = 0
    except BaseException as error:
        result.update(status="unavailable" if pool.errors else "failed",
                      error=f"{type(error).__name__}: {error}"[:1024], disk_errors=pool.errors)
        code = 2 if pool.errors else 1
    finally:
        try:
            pool.close()
            result["held_handles_closed"] = True
        except BaseException as error:
            result.update(status="failed", cleanup_error=f"{type(error).__name__}: {error}"[:512])
            code = 1
        try:
            shutil.rmtree(args.cache)
            result["cache_deleted"] = not args.cache.exists()
        except BaseException as error:
            result.update(status="failed", cache_cleanup_error=f"{type(error).__name__}: {error}"[:512])
            code = 1
        journal = args.output / "image-observations.jsonl"
        if journal.is_file():
            result["observations"] = file_record(journal)
        try:
            owner_path = args.output / "owner-thread.json"
            write(owner_path, pool.owner_thread_report())
            result["owner_thread"] = file_record(owner_path)
        except BaseException as error:
            result.update(status="failed", owner_thread_evidence_error=f"{type(error).__name__}: {error}"[:512])
            code = 1
        write(args.output / "owned-result.json", result)
    return code


class OwnedJob:
    """Only this freshly spawned worker and its descendants enter this Job."""
    def __init__(self):
        require(os.name == "nt" and C.sizeof(C.c_void_p) == 8, "native owned Job unavailable")
        kernel = C.WinDLL("kernel32", use_last_error=True)
        self.create = NativeFiles.api(kernel, "CreateJobObjectW", [C.c_void_p, C.c_wchar_p], C.c_void_p)
        self.set_info = NativeFiles.api(kernel, "SetInformationJobObject",
                                        [C.c_void_p, C.c_int, C.c_void_p, C.c_uint32], C.c_int)
        self.assign_api = NativeFiles.api(kernel, "AssignProcessToJobObject", [C.c_void_p, C.c_void_p], C.c_int)
        self.member = NativeFiles.api(kernel, "IsProcessInJob", [C.c_void_p, C.c_void_p, C.POINTER(C.c_int)], C.c_int)
        self.query = NativeFiles.api(kernel, "QueryInformationJobObject",
            [C.c_void_p, C.c_int, C.c_void_p, C.c_uint32, C.c_void_p], C.c_int)
        self.close_api = NativeFiles.api(kernel, "CloseHandle", [C.c_void_p], C.c_int)
        self.handle = self.create(None, None)
        require(self.handle not in (None, 0), "owned Job create failed")
        try:
            class Basic(C.Structure):
                _fields_ = [("per_process", C.c_int64), ("per_job", C.c_int64), ("flags", C.c_uint32),
                            ("min_working", C.c_size_t), ("max_working", C.c_size_t),
                            ("active", C.c_uint32), ("affinity", C.c_size_t),
                            ("priority", C.c_uint32), ("scheduling", C.c_uint32)]
            class Extended(C.Structure):
                _fields_ = [("basic", Basic), ("io", C.c_uint64 * 6), ("process_memory", C.c_size_t),
                            ("job_memory", C.c_size_t), ("peak_process", C.c_size_t), ("peak_job", C.c_size_t)]
            value = Extended()
            require(C.sizeof(Basic) == 64 and C.sizeof(Extended) == 144, "owned Job ABI differs")
            value.basic.flags = 0x2000
            require(bool(self.set_info(self.handle, 9, C.byref(value), C.sizeof(value))), "owned Job limit setup failed")
            self.structure = Extended
        except BaseException:
            self.close()
            raise

    def assign(self, process):
        require(process.poll() is None and hasattr(process, "_handle")
                and bool(self.assign_api(self.handle, int(process._handle))), "owned worker Job assignment failed")
        membership = C.c_int()
        value = self.structure()
        require(bool(self.member(int(process._handle), self.handle, C.byref(membership))) and membership.value == 1
                and bool(self.query(self.handle, 9, C.byref(value), C.sizeof(value), None))
                and value.basic.flags == 0x2000, "owned Job membership/limits readback failed")

    def close(self):
        if self.handle:
            require(bool(self.close_api(self.handle)), "owned Job close failed")
            self.handle = None


def supervise(args):
    source = source_guard(args.repo, args.commit)
    current = context(args)
    args.output.mkdir(parents=True, exist_ok=True)
    require(set(p.name for p in args.output.iterdir()) == {"sdk-abi.json"}, "new owned output required")
    result = {"schema": "pianino.t34-owned-image.supervisor.v1", **current, "source": source,
              "supervisor_pid": os.getpid(), "worker_pid": None, "assigned_before_start": False,
              "kill_on_close": True, "job_closed": False, "status": "incomplete", "reason": None,
              "job_membership_observed": False, "job_limit_flags_observed": None,
              "capture_seconds_limit": MAX_CAPTURE_SECONDS, "resolve_seconds_limit": MAX_RESOLVE_SECONDS,
              "zero_instrumentation_influence_claimed": False, "cache_deleted": False}
    if os.name != "nt":
        result.update(status="unavailable", reason="native-platform-unavailable")
        write(args.output / "supervisor.json", result)
        return 2
    job = process = None
    code = 1
    from resolve import cache_usage, sanitized_environment
    started = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="pianino-owned-image-") as temporary:
        cache = Path(temporary) / "cache"
        cache.mkdir()
        token = uuid.uuid4().hex
        try:
            job = OwnedJob()
            with (args.output / "worker.stdout.log").open("xb") as stdout, (args.output / "worker.stderr.log").open("xb") as stderr:
                command = [sys.executable, "-u", "-B", str(Path(__file__).resolve()), "worker",
                    str(args.repo), str(args.retained), str(args.output), args.commit,
                    "--cache", str(cache), "--supervisor-pid", str(os.getpid()), "--token", token]
                process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=stdout, stderr=stderr,
                                           cwd=args.repo, env=sanitized_environment(), close_fds=True)
                result["worker_pid"] = process.pid
                job.assign(process)
                result["assigned_before_start"] = True
                result["job_membership_observed"] = True
                result["job_limit_flags_observed"] = 0x2000
                result["job_assigned_ns"] = time.monotonic_ns()
                process.stdin.write((json.dumps({"start": token, "supervisor_pid": os.getpid(),
                    "assigned_before_start": True, "kill_on_close": True}) + "\n").encode())
                process.stdin.close()
                result["bootstrap_sent_ns"] = time.monotonic_ns()
                resolve_started = None
                while process.poll() is None:
                    now = time.monotonic()
                    if resolve_started is None and (args.output / "owned-manifest.json").is_file():
                        resolve_started = now
                    if ((resolve_started is None and now - started > MAX_CAPTURE_SECONDS)
                            or (resolve_started is not None and now - resolve_started > MAX_RESOLVE_SECONDS)):
                        result["reason"] = "time-bound"
                        break
                    try:
                        if cache.exists():
                            try:
                                cache_usage(cache)
                            except FileNotFoundError:
                                # The owned worker removes its cache in finally.
                                # Deletion cannot exceed this upper bound; the
                                # resolver also verifies usage before cleanup.
                                pass
                        require(all((args.output / name).stat().st_size <= MAX_LOG_BYTES
                                    for name in ("worker.stdout.log", "worker.stderr.log")), "worker log bound")
                    except BaseException:
                        result["reason"] = "cache-or-log-bound"
                        break
                    time.sleep(.1)
                if result["reason"] is not None:
                    job.close()
                code = process.wait(timeout=15)
                result["exit_code"] = code
                result["status"] = "complete" if code == 0 and result["reason"] is None else "unavailable"
        except BaseException as error:
            result.update(status="failed", reason=f"{type(error).__name__}: {error}"[:512])
            code = 1
        finally:
            if job is not None:
                try:
                    job.close()
                    result["job_closed"] = True
                except BaseException as error:
                    result.update(status="failed", reason="owned Job cleanup failed: " + str(error)[:256])
                    code = 1
            if process is not None and process.poll() is None:
                try:
                    process.kill()
                    process.wait(timeout=15)
                except BaseException as error:
                    result.update(status="failed", reason="owned worker cleanup failed: " + str(error)[:256])
                    code = 1
            result["elapsed_ms"] = round((time.monotonic() - started) * 1000)
    result["cache_deleted"] = not Path(temporary).exists()
    write(args.output / "supervisor.json", result)
    return 0 if result["status"] == "complete" else (2 if code == 2 else 1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("run", "worker"))
    for name in ("repo", "retained", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("commit")
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--supervisor-pid", type=int)
    parser.add_argument("--token")
    args = parser.parse_args()
    require(args.output.resolve() != args.repo.resolve() and args.repo.resolve() not in args.output.resolve().parents,
            "output must be outside source checkout")
    return worker(args) if args.mode == "worker" else supervise(args)


if __name__ == "__main__":
    raise SystemExit(main())
