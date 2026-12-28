"""Qualify captured Thread handles on live and retained exited native threads."""
import json
from pathlib import Path
import shutil
import subprocess
import time

from diagnostic_handle_types import OwnedHandleTypes
import diagnostic_thread_ownership as threads
from diagnostic_thread_handle_ownership import QUAL_SCHEMA, source_rows, verify_qualification
from diagnostic_thread_handles import ThreadHandleObserver, compare_known_sources
from t34_thread_qualification import Transcript
from t34_user_observer import Job, environment
from t34_user_receipt import image_size


def qualify(exe, output, commit, owner_session, previous_folder):
    previous_folder = Path(previous_folder)
    previous = threads.verify_qualification(previous_folder, commit)
    threads.require(previous["session"] == owner_session, "source reference qualification controller differs")
    output = Path(output)
    output.mkdir(parents=True, exist_ok=False)
    exe = Path(exe).resolve(strict=True)
    threads.require(exe.name.lower() == "t34_thread_fixture.exe", "owned source fixture filename differs")
    image_size(exe.read_bytes())
    copied = output / "t34_thread_fixture.exe"
    shutil.copyfile(exe, copied)
    report = dict(schema=QUAL_SCHEMA, commit=commit, source_files=source_rows(commit), session=owner_session,
        thread_qualification=threads.file_row(previous_folder / "thread-qualification.json"),
        fixture_exe=threads.file_row(copied), passed=False, process_exit=None, cleanup_errors=[], commands=[],
        studio_executed=False, root_cause_proven=False, strict_t34_accepted=False, physical_acceptance=False)
    process = reader = observer = job = stderr = None
    failure = None
    try:
        threads.require(report["fixture_exe"]["sha256"] == previous["fixture_process"]["image_sha256"],
                        "source reference fixture differs from same-run thread fixture")
        job = Job()
        stderr = (output / "thread-fixture.stderr.txt").open("xb")
        process = subprocess.Popen([str(copied), "--owned-thread-fixture-v1"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr, env=environment())
        job.attach(process)
        reader = Transcript(process, output / "thread-fixture.jsonl")
        ready = reader.receive(threads.PHASES[0])
        threads.require(ready.get("pid") == process.pid, "source fixture process differs")
        observer = ThreadHandleObserver(process.pid, copied, output, owner_session, previous["thread_type_index"])
        threads.require(observer.identity["created_filetime"] == ready.get("process_created_filetime"),
                        "source fixture creation generation differs")
        first, second = ready["threads"]
        report["fixture_type_input"] = dict(pid=process.pid, created_filetime=ready["process_created_filetime"],
            handle=first["original_handle"], tid=first["tid"], thread_created_filetime=first["created_filetime"])
        report["fixture_thread_type"] = OwnedHandleTypes(observer.handle)._sample({first["original_handle"]:"Thread"})
        threads.require(report["fixture_thread_type"] == {"status":"observed", "types":{"Thread":previous["thread_type_index"]}},
                        "known source Thread type differs from this controller's qualification")
        report["probe_counters_before"] = observer.api.process_counts(observer.handle)
        report["comparison_probe"] = compare_known_sources(observer.api, observer.handle,
            first["original_handle"], second["original_handle"])
        report["probe_counters_after"] = observer.api.process_counts(observer.handle)
        threads.require(report["probe_counters_before"] == report["probe_counters_after"],
                        "native object comparison changed source process counters")
        current = ready
        for index, phase in enumerate(threads.PHASES[:-1]):
            observer.sample(phase, index, {"fixture_user_objects":current["user_objects"]})
            if index == 4:
                # handles-closed is terminal; the native process may exit as
                # soon as its last receipt is flushed. No live sample follows.
                report["observer"] = observer.finish()
            threads.require(process.poll() is None, "source fixture exited before next phase")
            report["commands"].append(dict(command="next", expected_phase=threads.PHASES[index+1], at_ns=time.perf_counter_ns()))
            process.stdin.write(b"next\n")
            process.stdin.flush()
            current = reader.receive(threads.PHASES[index+1])
        process.stdin.close()
        report["process_exit"] = process.wait(timeout=10)
        reader.finish()
        threads.require(report["process_exit"] == 0 and current.get("handles_closed") is True,
                        "native source handles did not close normally")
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
        for key, name in (("fixture_transcript", "thread-fixture.jsonl"),
                          ("samples", "thread-handle-samples.jsonl"), ("stderr", "thread-fixture.stderr.txt")):
            if (output / name).is_file():
                report[key] = threads.file_row(output / name)
        report["ended_ns"] = time.perf_counter_ns()
        if report["cleanup_errors"]:
            report["passed"] = False
        (output / "thread-handle-qualification.json").write_text(
            json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False)+"\n", encoding="utf-8")
    if failure is not None:
        raise failure
    return verify_qualification(output, previous_folder, commit)
