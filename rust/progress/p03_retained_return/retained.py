"""Bind one retained-934 Return proof; never rebuild or run the T35 matrix."""
import argparse
import ctypes as C
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / ".github/scripts"), str(ROOT / "rust/baseline/tools")]
import portable_lessons_retained as legacy
import attempt_review_receipt as review

BASE = "1fd9b831237d701647808b6e73ddc881663e1d22"
PRODUCT, TREE = legacy.SOURCE, legacy.TREE
OWN = (".github/workflows/pianino-p03-retained-return.yml",
       "rust/progress/p03_retained_return/retained.py",
       "rust/progress/p03_retained_return/test_retained.py",
       "rust/progress/p03_retained_return/driver.py",
       "rust/progress/p03_retained_return/receipt.py",
       "rust/progress/p03_retained_return/test_receipt.py")
IMPORTS = (*legacy.IMPORT_DIRS, "rust/progress/p03_retained_return", "rust/scripts")
TIMEOUT = 300
LOG_LIMIT = 8 << 20
need, digest, parse, record, write, git = (legacy.need, legacy.digest, legacy.parse,
                                        legacy.record, legacy.write, legacy.git)


def same(a, b):
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(same(v, b[k]) for k, v in a.items())
    if isinstance(a, (list, tuple)):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    return a == b


def bounded_json(path, maximum=8 << 20):
    info = path.lstat()
    need(path.is_file() and not path.is_symlink() and 0 < info.st_size <= maximum
         and not getattr(info, "st_file_attributes", 0) & 0x400, "Bounded ordinary JSON missing")
    raw = path.read_bytes()
    need(len(raw) == info.st_size, "JSON length changed")
    return parse(raw)


def committed_files(repo, commit, names):
    """Bind each existing file to its Git blob using one bounded batch."""
    need(re.fullmatch("[0-9a-f]{40}", commit or "") is not None, "Exact source commit required")
    need(type(names) is tuple and 0 < len(names) <= 2048 and len(names) == len(set(names))
         and all(type(n) is str and re.fullmatch(r"[A-Za-z0-9_./-]{1,256}", n)
                 and all(p not in ("", ".", "..") for p in n.split("/")) for n in names), "Source name set differs")
    request = "".join(f"{commit}:{name}\n" for name in names).encode()
    def batch(option):
        return subprocess.run(["git", "-C", str(repo), "cat-file", option], input=request,
                              check=True, capture_output=True, timeout=30).stdout
    headers = batch("--batch-check").splitlines()
    need(len(headers) == len(names), "Source blob count differs")
    sizes, total = [], 0
    for name, line in zip(names, headers):
        fields = line.split()
        need(len(fields) == 3 and re.fullmatch(rb"[0-9a-f]{40}", fields[0]) is not None
             and fields[1] == b"blob" and fields[2].isdigit(), "Missing exact source: " + name)
        count = int(fields[2]); total += count
        need(count <= 16 << 20 and total <= 64 << 20, "Source byte bound")
        sizes.append(count)
    raw = batch("--batch")
    need(len(raw) == total + sum(len(h) + 2 for h in headers), "Source batch length differs")
    cursor, rows = 0, []
    for name, header, count in zip(names, headers, sizes):
        end = raw.index(b"\n", cursor)
        need(raw[cursor:end] == header and raw[end + count + 1:end + count + 2] == b"\n", "Source framing differs")
        value = raw[end + 1:end + count + 1]; cursor = end + count + 2
        path = repo / name
        need(path.is_file() and not path.is_symlink() and not getattr(path.lstat(), "st_file_attributes", 0) & 0x400
             and path.read_bytes() == value, "Source differs from Git: " + name)
        rows.append(dict(path=name, git_blob=header.split()[0].decode(), bytes=count, sha256=digest(value)))
    need(cursor == len(raw), "Trailing source batch bytes")
    return rows


def clean_inputs(repo):
    legacy.clean_inputs(repo)
    need(not git(repo, "ls-files", "--others", "--ignored", "--exclude-standard", "--", *IMPORTS).strip(),
         "Ignored unbound proof import")


def source_binding(repo, proof_commit):
    repo = Path(repo)
    need(re.fullmatch("[0-9a-f]{40}", proof_commit or "") is not None
         and git(repo, "rev-parse", "HEAD").decode().strip() == proof_commit, "Exact proof HEAD required")
    clean_inputs(repo)
    need(git(repo, "rev-parse", PRODUCT + "^{tree}").decode().strip() == TREE, "Retained product tree differs")
    git(repo, "merge-base", "--is-ancestor", BASE, proof_commit)
    need(set(git(repo, "diff", "--name-only", BASE, proof_commit).decode().splitlines()) == set(OWN),
         "Return proof changed existing product or helpers")
    observed = {p.relative_to(repo).as_posix() for p in (repo / "rust/progress/p03_retained_return").rglob("*") if p.is_file()}
    need(observed == {n for n in OWN if n.startswith("rust/")}, "Return import closure differs")
    product = tuple(review.sources())
    product_rows = committed_files(repo, PRODUCT, product)
    helpers = tuple(dict.fromkeys((*product, *legacy.SOURCE_FILES, *legacy.CI_FILES)))
    helper_rows = committed_files(repo, BASE, helpers)
    need(Path(legacy.__file__).resolve() == (repo / ".github/scripts/portable_lessons_retained.py").resolve()
         and legacy.ROOT.resolve() == repo.resolve() and review.ROOT.resolve() == repo.resolve(),
         "Bound helper provider differs")
    return dict(schema="pianino.retained-return.source.v1", product_commit=PRODUCT, product_tree=TREE,
                base=BASE, proof_commit=proof_commit, proof_tree=git(repo, "rev-parse", "HEAD^{tree}").decode().strip(),
                clean_inputs=True, ignored_import_directories=list(IMPORTS), product_sources=product_rows,
                frozen_helpers=helper_rows, proof_files=committed_files(repo, proof_commit, OWN))


def validate_producer(value, pin, proof_commit):
    """Keep the old M0 reader and add typed equality at the new boundary."""
    native_job = legacy.producer(value, pin, proof_commit)
    p = pin["producer"]
    need(same(value["run"], dict(id=legacy.RUN, run_attempt=1, head_sha=PRODUCT, tree_id=TREE,
        path=p["workflow_path"], status="completed", conclusion="success", repository=legacy.REPO,
        head_repository=legacy.REPO)), "Typed producer run differs")
    need(same(value["artifact"], dict(id=p["artifact_id"], name=p["artifact_name"], size_in_bytes=p["artifact_bytes"],
        digest="sha256:" + p["artifact_sha256"], expired=False, workflow_run=dict(id=legacy.RUN, head_sha=PRODUCT))),
        "Typed producer artifact differs")
    for job in value["jobs"]:
        need(type(job) is dict and set(job) == {"id", "name", "status", "conclusion"}
             and type(job["id"]) is int and job["id"] > 0
             and all(type(job[key]) is str for key in ("name", "status", "conclusion")), "Producer job fields differ")
    return native_job


class OwnedJob:
    """A fresh driver waits on stdin until its descendant-killing Job is bound."""
    @staticmethod
    def api(dll, name, args, result):
        function = getattr(dll, name)
        function.argtypes, function.restype = args, result
        return function

    def __init__(self):
        need(sys.platform == "win32" and C.sizeof(C.c_void_p) == 8, "Native x64 Job unavailable")
        kernel = C.WinDLL("kernel32", use_last_error=True)
        create = self.api(kernel, "CreateJobObjectW", [C.c_void_p, C.c_wchar_p], C.c_void_p)
        self.set_info = self.api(kernel, "SetInformationJobObject", [C.c_void_p, C.c_int, C.c_void_p, C.c_uint32], C.c_int)
        self.assign_api = self.api(kernel, "AssignProcessToJobObject", [C.c_void_p, C.c_void_p], C.c_int)
        self.member = self.api(kernel, "IsProcessInJob", [C.c_void_p, C.c_void_p, C.POINTER(C.c_int)], C.c_int)
        self.query = self.api(kernel, "QueryInformationJobObject", [C.c_void_p, C.c_int, C.c_void_p, C.c_uint32, C.c_void_p], C.c_int)
        self.close_api = self.api(kernel, "CloseHandle", [C.c_void_p], C.c_int)
        self.handle = create(None, None)
        need(self.handle not in (None, 0), "Owned Job create failed")
        try:
            class Basic(C.Structure):
                _fields_ = [("per_process", C.c_int64), ("per_job", C.c_int64), ("flags", C.c_uint32),
                    ("min_working", C.c_size_t), ("max_working", C.c_size_t), ("active", C.c_uint32),
                    ("affinity", C.c_size_t), ("priority", C.c_uint32), ("scheduling", C.c_uint32)]
            class Extended(C.Structure):
                _fields_ = [("basic", Basic), ("io", C.c_uint64 * 6), ("process_memory", C.c_size_t),
                    ("job_memory", C.c_size_t), ("peak_process", C.c_size_t), ("peak_job", C.c_size_t)]
            need(C.sizeof(Basic) == 64 and C.sizeof(Extended) == 144, "Owned Job ABI differs")
            value = Extended(); value.basic.flags = 0x2000
            need(bool(self.set_info(self.handle, 9, C.byref(value), C.sizeof(value))), "Owned Job limit setup failed")
            self.structure = Extended
        except BaseException:
            self.close()
            raise

    def assign(self, process):
        need(process.poll() is None and hasattr(process, "_handle")
             and bool(self.assign_api(self.handle, int(process._handle))), "Owned driver Job assignment failed")
        member, value = C.c_int(), self.structure()
        need(bool(self.member(int(process._handle), self.handle, C.byref(member))) and member.value == 1
             and bool(self.query(self.handle, 9, C.byref(value), C.sizeof(value), None))
             and value.basic.flags == 0x2000, "Owned Job membership or limits differ")

    def close(self):
        if self.handle:
            need(bool(self.close_api(self.handle)), "Owned Job close failed")
            self.handle = None


def supervise(command, output, token):
    need(re.fullmatch(r"[0-9a-f]{64}", token or "") is not None, "Bounded driver bootstrap required")
    started = time.monotonic()
    result = dict(schema="pianino.retained-return.supervisor.v1", supervisor_pid=os.getpid(), driver_pid=None,
        bootstrap_sha256=digest(token.encode("ascii")), assigned_before_start=False,
        job_membership_observed=False, job_limit_flags=None, job_closed=False,
        timeout_seconds=TIMEOUT, reason=None, driver_exit_code=None, completed=False,
        job_assigned_ns=None, bootstrap_sent_ns=None, driver_exit_ns=None, finished_ns=None)
    job = process = None
    try:
        job = OwnedJob()
        with (output / "stdout.log").open("xb") as stdout, (output / "stderr.log").open("xb") as stderr:
            process = subprocess.Popen(command, cwd=ROOT, stdin=subprocess.PIPE, stdout=stdout, stderr=stderr,
                close_fds=True, env=dict(os.environ, PYTHONUTF8="1", PYTHONDONTWRITEBYTECODE="1"))
            result["driver_pid"] = process.pid
            job.assign(process)
            result.update(assigned_before_start=True, job_membership_observed=True, job_limit_flags=0x2000,
                          job_assigned_ns=time.monotonic_ns())
            line = (json.dumps(dict(start=token, supervisor_pid=os.getpid(), assigned_before_start=True,
                                   kill_on_close=True)) + "\n").encode()
            need(process.stdin.write(line) == len(line), "Short driver bootstrap write")
            process.stdin.close()
            result["bootstrap_sent_ns"] = time.monotonic_ns()
            while process.poll() is None:
                need(time.monotonic() - started <= TIMEOUT, "Driver time bound exceeded")
                need(all((output / name).stat().st_size <= LOG_LIMIT for name in ("stdout.log", "stderr.log")),
                     "Driver log bound exceeded")
                time.sleep(.1)
            result.update(driver_exit_code=process.wait(timeout=15), driver_exit_ns=time.monotonic_ns())
            result["completed"] = result["driver_exit_code"] == 0
    except BaseException as error:
        result.update(completed=False, reason=f"{type(error).__name__}: {error}"[:512])
    finally:
        if job is not None:
            try:
                job.close(); result["job_closed"] = True
            except BaseException as error:
                result.update(completed=False, reason="Owned Job cleanup failed: " + str(error)[:256])
        if process is not None:
            try:
                if process.poll() is None:
                    process.kill()
                code = process.wait(timeout=15)
                if result["driver_exit_code"] is None:
                    result.update(driver_exit_code=code, driver_exit_ns=time.monotonic_ns())
            except BaseException as error:
                result.update(completed=False, reason="Owned driver cleanup failed: " + str(error)[:256])
        result["finished_ns"] = time.monotonic_ns()
        result["elapsed_ms"] = round((time.monotonic() - started) * 1000)
    write(output / "supervisor.json", result)
    return result


def validate_supervisor(value, driver):
    fields = {"schema", "supervisor_pid", "driver_pid", "bootstrap_sha256", "assigned_before_start",
        "job_membership_observed", "job_limit_flags", "job_closed", "timeout_seconds", "reason",
        "driver_exit_code", "completed", "job_assigned_ns", "bootstrap_sent_ns", "driver_exit_ns", "finished_ns", "elapsed_ms"}
    need(type(value) is dict and set(value) == fields and value["schema"] == "pianino.retained-return.supervisor.v1",
         "Supervisor fields differ")
    for key in ("supervisor_pid", "driver_pid"):
        need(type(value[key]) is int and 0 < value[key] <= 0xffffffff, "Supervisor PID differs")
    need(value["driver_pid"] != value["supervisor_pid"] and value["completed"] is True and value["reason"] is None
         and same(value["driver_exit_code"], 0) and same(value["timeout_seconds"], TIMEOUT)
         and same(value["job_limit_flags"], 0x2000) and all(value[k] is True for k in
             ("assigned_before_start", "job_membership_observed", "job_closed")), "Native driver/Job did not complete")
    need(type(value["bootstrap_sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", value["bootstrap_sha256"]),
         "Bootstrap digest differs")
    times = [value[k] for k in ("job_assigned_ns", "bootstrap_sent_ns", "driver_exit_ns", "finished_ns")]
    need(all(type(t) is int and 0 < t < 1 << 63 for t in times)
         and all(a <= b for a, b in zip(times, times[1:]))
         and type(value["elapsed_ms"]) is int and 0 <= value["elapsed_ms"] <= (TIMEOUT + 30) * 1000,
         "Supervisor timing differs")
    need(same(driver, dict(pid=value["driver_pid"], supervisor_pid=value["supervisor_pid"],
        bootstrap_sha256=value["bootstrap_sha256"], assigned_before_start=True)), "Actual driver bootstrap identity differs")


def package_input(work, pin):
    archive = work / "source-artifact.zip"
    raw = legacy.portable_bytes(archive, pin)
    return raw, legacy.inspect_portable(raw, pin)


def native_lifetime(report, supervisor):
    """The assignment is before stdin write; its post-write stamp may race."""
    owner, = report["processes"]
    need(owner["pid"] not in (supervisor["supervisor_pid"], supervisor["driver_pid"]),
         "Application and supervision process roles overlap")
    anchors = [row["monotonic_ns"] for row in report["observations"]]
    anchors.extend(row[key] for row in report["keys"] for key in ("before_ns", "after_ns"))
    anchors.extend(row[key] for row in report["strikes"] for key in ("before_ns", "after_ns"))
    anchors.extend(row[key] for row in report["calibration"]["responses"] for key in ("before_ns", "after_ns"))
    need(anchors and all(type(value) is int and supervisor["job_assigned_ns"] <= value <= supervisor["driver_exit_ns"]
                        for value in anchors), "Native anchors outside owned driver lifetime")
    need(type(report["duration_ms"]) is int and 0 <= report["duration_ms"] <= supervisor["elapsed_ms"] + 1,
         "Native duration outside supervisor interval")


def verify(work, output, pin, closure):
    from receipt import verify_native
    _, package = package_input(work, pin)
    wanted = {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in sorted(package.files.items())}
    for name in ("source-binding-before.json", "source-binding-after.json"):
        need(same(bounded_json(output / name), closure), "Source before/after binding differs")
    need(same(bounded_json(output / "pins.json"), pin), "Retained input pins drift")
    invocation = bounded_json(output / "invocation.json")
    need(type(invocation) is dict and set(invocation) == {"schema", "proof_commit", "product_commit", "run_id", "run_attempt"}
         and invocation["schema"] == "pianino.retained-return.invocation.v1"
         and invocation["proof_commit"] == closure["proof_commit"] and invocation["product_commit"] == PRODUCT
         and all(type(invocation[key]) is int and 0 < invocation[key] < 1 << 63 for key in ("run_id", "run_attempt")),
         "Actual proof run context differs")
    native_job = validate_producer(bounded_json(output / "producer-api.json"), pin, closure["proof_commit"])
    need(same(bounded_json(output / "source-artifact.json"), record(work / "source-artifact.zip")),
         "Original M0 archive record drift")
    for name in ("inventory-before.json", "inventory-after.json"):
        need(same(bounded_json(output / name), wanted), "Before/after fifteen-file inventory differs")
    report = bounded_json(output / "native/native.json")
    need(report["proof_commit"] == closure["proof_commit"] and report["product_commit"] == PRODUCT,
         "Actual native proof/product identity differs")
    supervisor = bounded_json(output / "supervisor.json")
    validate_supervisor(supervisor, report["driver_process"])
    native = verify_native(output / "native", report)
    native_lifetime(report, supervisor)
    stdout, stderr = (output / "stdout.log").read_bytes(), (output / "stderr.log").read_bytes()
    need(0 < len(stdout) <= LOG_LIMIT and len(stderr) <= LOG_LIMIT and same(parse(stdout), native)
         and b"Traceback (most recent call last)" not in stderr, "Actual driver stdout/exit differs")
    descriptors = {name: record(output / name) for name in ("source-binding-before.json", "source-binding-after.json",
        "pins.json", "invocation.json", "producer-api.json", "source-artifact.json", "inventory-before.json", "inventory-after.json",
        "supervisor.json", "stdout.log", "stderr.log", "native/native.json")}
    top = {name.split("/")[0] for name in descriptors} | {"result.json"}
    need({path.name for path in output.iterdir()} <= top and (output / "native").is_dir(), "Unexpected proof output")
    return dict(schema="pianino.retained-return.result.v1", passed=True, product_commit=PRODUCT,
        product_tree=TREE, proof_commit=closure["proof_commit"], proof_run=invocation,
        producer=pin["producer"], producer_native_job=native_job,
        portable=pin["portable"], portable_files=15, native=native, evidence=descriptors,
        rebuilt=False, production_changed=False, prior_T35_matrix_repeated=False,
        physical_input=False, physical_sound=False, full_acceptance=False)


def run(work, output, pin, closure):
    need(sys.platform == "win32", "Actual retained Return driver requires Windows")
    need(os.environ.get("GITHUB_SHA") == closure["proof_commit"], "CI proof commit differs")
    run_id, attempt = os.environ.get("GITHUB_RUN_ID", ""), os.environ.get("GITHUB_RUN_ATTEMPT", "")
    need(run_id.isdecimal() and attempt.isdecimal() and 0 < int(run_id) < 1 << 63 and 0 < int(attempt) < 1 << 63,
         "Actual proof run identifiers absent")
    need(not output.exists(), "Fresh proof directory required")
    output.mkdir()
    write(output / "source-binding-before.json", closure)
    write(output / "pins.json", pin)
    write(output / "invocation.json", dict(schema="pianino.retained-return.invocation.v1",
        proof_commit=closure["proof_commit"], product_commit=PRODUCT, run_id=int(run_id), run_attempt=int(attempt)))
    try:
        api = bounded_json(work / "producer-api.json")
        validate_producer(api, pin, closure["proof_commit"])
        write(output / "producer-api.json", api)
        raw, package = package_input(work, pin)
        write(output / "source-artifact.json", record(work / "source-artifact.zip"))
        portable = work / legacy.PACKAGE
        with portable.open("xb") as stream:
            stream.write(raw)
        from portable_stock import stage_portable
        folder = work / "portable"
        staged = stage_portable(portable, folder, PRODUCT)
        need(staged.sha256 == package.sha256, "Staged another retained Portable")
        write(output / "inventory-before.json", legacy.inventory(folder, package.files))
        token = secrets.token_hex(32)
        command = [sys.executable, "-u", "-B", str(ROOT / "rust/progress/p03_retained_return/driver.py"),
            "--exe", str(folder / "Pianino_Studio.exe"), "--bank", str(folder / "bank.bin"),
            "--output", str(output / "native"), "--proof-commit", closure["proof_commit"],
            "--bootstrap-token", token, "--supervisor-pid", str(os.getpid())]
        result = supervise(command, output, token)
        write(output / "inventory-after.json", legacy.inventory(folder, package.files))
        after = source_binding(ROOT, closure["proof_commit"])
        write(output / "source-binding-after.json", after)
        need(same(after, closure), "Source changed during native proof")
        need(result["completed"] is True, "Actual native Return driver failed; original evidence retained")
        actual = verify(work, output, pin, closure)
        write(output / "result.json", actual)
        print(json.dumps(dict(passed=True, native=actual["native"], rebuilt=False), ensure_ascii=False))
    except BaseException as error:
        write(output / "wrapper-failure.json", dict(passed=False, error=f"{type(error).__name__}: {error}"[:1024],
              product_commit=PRODUCT, proof_commit=closure["proof_commit"], full_acceptance=False))
        raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("preflight", "run", "verify"))
    parser.add_argument("--proof-commit", required=True)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--receipt", type=Path)
    args = parser.parse_args()
    pin = legacy.pins(bounded_json(ROOT / legacy.PIN_FILE))
    closure = source_binding(ROOT, args.proof_commit)
    if args.mode == "preflight":
        print(json.dumps(dict(pins_complete=True, product_sources=len(closure["product_sources"]),
              frozen_helpers=len(closure["frozen_helpers"]), proof_files=len(closure["proof_files"]),
              proof_commit=args.proof_commit, product_commit=PRODUCT)))
        return
    need(args.work is not None and args.output is not None, "Work and output required")
    work, output = args.work.absolute(), args.output.absolute()
    need(ROOT.resolve() not in output.resolve().parents and ROOT.resolve() != output.resolve(), "Output inside source checkout")
    if args.mode == "run":
        run(work, output, pin, closure)
    else:
        result = verify(work, output, pin, closure)
        need(same(bounded_json(output / "result.json"), result), "Derived native proof result differs")
        if args.receipt:
            write(args.receipt, result)
        else:
            print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
