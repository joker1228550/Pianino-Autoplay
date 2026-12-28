#!/usr/bin/env python3
"""Control continuous four-API entry probes on the unchanged owned USER fixture.

The original allocation/return control is independently qualified. This new
capture mode observes entries without replacing their hardware breakpoints.
It does not observe return registers and does not yet launch Studio.
"""
import argparse
import json
from pathlib import Path
import secrets
import shutil
import sys
import time
import traceback

from t34_user_observer import Debugger, Fixture, Job, Owned, debugger, quoted, record, write_json
from t34_user_receipt import APIS, PLAN, fixture_ready, image_size, parse_entry, parse_stack, prefix, require
from t34_user_entries_receipt import API_ORDER, FALSE_FLAGS, SCHEMA, source_binding, verify


def entry_commands(nonce):
    commands = [".expr /s masm", "bc *", "r @$t0 = 0"]
    for slot, api in enumerate(API_ORDER):
        body = ("r @$t0 = @$t0 + 1; "
            f'.printf "{prefix(nonce, "ENTRY")} %u {api} %x %x %p %p %p %p %p %p\\n", '
            '@$t0, @$tpid, @$tid, @rsp, @rip, @rcx, @rdx, @r8, poi(@rsp); '
            f'.echo {prefix(nonce, "STACK")}; knL 0x40; '
            f'.printf "{prefix(nonce, "ENTRY_DONE")} %u\\n", @$t0; gc')
        commands.append(f"ba{slot} e1 user32!{api} " + quoted(body))
    return [*commands, "bl"]


def run(exe, output, commit):
    require(sys.platform == "win32", "continuous entry qualification requires actual Windows")
    exe = Path(exe).resolve(strict=True)
    require(exe.name == "t34_user_fixture.exe", "continuous control launches only the owned fixture")
    output = Path(output).resolve(); output.mkdir(parents=True, exist_ok=False)
    report = dict(schema=SCHEMA, commit=commit, nonce=secrets.token_hex(16), status="unsupported",
        entry_control_qualified=False, execution_completed=False, capture_kind="continuous-hardware-api-entries",
        captures=[], calls=[], cleanup_errors=[], **dict.fromkeys(FALSE_FLAGS, False))
    fixture = owned = controller = job = None
    started = time.monotonic()
    try:
        report["source_files"] = source_binding(commit)
        cdb, report["debugger"] = debugger(output)
        retained = output / "t34_user_fixture.exe"; shutil.copyfile(exe, retained)
        report["fixture_exe"] = record(retained)
        job = Job(); fixture = Fixture(exe, output, job); owned = Owned(fixture.process, exe)
        ready = fixture_ready(fixture.receive(), fixture.process.pid)
        require(ready["created_filetime"] == owned.birth, "continuous control process birth differs")
        report["process"] = dict(pid=fixture.process.pid, args=[str(exe), "--owned-user-fixture-v1"],
            created_filetime=owned.birth, image_sha256=owned.image_sha256, debugger_detached=False)
        controller = Debugger(cdb, owned, output, report, job)
        image = (ready["image_base"], ready["image_base"] + image_size(exe.read_bytes()))
        controller.checkpoint("continuous-arm", entry_commands(report["nonce"]))
        controller.resume()
        for ordinal, (lane, operation, slot) in enumerate(PLAN, 1):
            require(time.monotonic() - started < 300, "continuous control total deadline")
            with controller.condition: start = len(controller.buffer)
            fixture.send(f"{ordinal} {lane} {operation} {slot}")
            raw, span = controller.collect(start, prefix(report["nonce"], "ENTRY_DONE") + f" {ordinal}")
            entry = parse_entry(raw, report["nonce"], ordinal, APIS[operation], ready["pid"],
                                ready["owner_tids"][lane], ready["apis"][APIS[operation]], image)
            parse_stack(raw, report["nonce"], entry)
            path = output / f"call-{ordinal:02d}-entry.raw"; path.write_bytes(raw)
            report["calls"].append(dict(ordinal=ordinal, api=APIS[operation], entry=record(path), span=span))
            # gc in the breakpoint command resumes the same call. Reading its
            # independent fixture reply does not replace or disarm any probe.
            require(fixture.receive().get("ordinal") == ordinal, "continuous fixture command/reply differs")
        report["debugger_exit_code"] = controller.finish()
        report["process"]["debugger_detached"] = True
        fixture.send("quit"); require(fixture.receive().get("done") is True, "continuous fixture did not join owners")
        report["process"]["exit_code"] = fixture.process.wait(timeout=10)
        require(report["process"]["exit_code"] == 0, "continuous fixture normal exit failed")
        report.update(status="complete", entry_control_qualified=True, execution_completed=True)
    except BaseException:
        report["failure"] = traceback.format_exc()
    finally:
        if controller is not None and not controller.closed:
            try: controller.abort()
            except BaseException as error: report["cleanup_errors"].append("debugger: " + str(error))
        if fixture is not None:
            try: fixture.close()
            except BaseException as error: report["cleanup_errors"].append("fixture: " + str(error))
        if owned is not None: owned.close()
        if job is not None:
            try: job.close(); report["job_closed"] = True
            except BaseException as error: report["cleanup_errors"].append("job: " + str(error))
        if (output / "fixture.jsonl").is_file(): report["fixture_transcript"] = record(output / "fixture.jsonl")
        report["supporting_files"] = [record(output / name) for name in
            ("debugger-version.txt", "cdb.stdout.raw", "cdb.commands.jsonl") if (output / name).is_file()]
        write_json(output / "check.json", report)
    try:
        result = verify(output, commit)
    except BaseException:
        report.update(status="unsupported", entry_control_qualified=False, execution_completed=False)
        report.setdefault("failure", traceback.format_exc()); write_json(output / "check.json", report)
        raise
    write_json(output / "verified.json", result)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe"); parser.add_argument("output"); parser.add_argument("commit")
    args = parser.parse_args()
    print(json.dumps(run(args.exe, args.output, args.commit), indent=2))
