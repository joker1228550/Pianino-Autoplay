"""One retained-client idle counterfactual on exact d780, never T34 acceptance."""
import argparse
import ctypes as C
from ctypes import wintypes as W
import json
from pathlib import Path
import re

from binding import PRODUCT, RUN, harness_binding, require, retained_binding, sha, source_binding
from capture import make_workload
from controller import inventory, self_test
from idle import anchor, run_window, summarize_idle

IDLE_PHASES = ("warmup_3", "baseline_6", "after_idle", "settled_25", "owner_26",
               "panel_26", "settled_26", "settled_50", "after_final_exit")
FILETIME_UNIX_OFFSET_100NS = 116444736000000000


def creation_record(handle, pid):
    """Only a retained handle of a process this diagnostic already launched."""
    kernel = C.WinDLL("kernel32", use_last_error=True)
    get_pid = kernel.GetProcessId
    get_pid.argtypes, get_pid.restype = [W.HANDLE], W.DWORD
    times = kernel.GetProcessTimes
    times.argtypes, times.restype = [W.HANDLE] + [C.POINTER(W.FILETIME)] * 4, W.BOOL
    require(get_pid(handle) == pid, "creation clock target PID differs")
    created, exited, system, user = (W.FILETIME() for _ in range(4))
    require(bool(times(handle, C.byref(created), C.byref(exited), C.byref(system), C.byref(user))),
            "owned process creation time unavailable")
    ticks = (created.dwHighDateTime << 32) | created.dwLowDateTime
    require(ticks >= FILETIME_UNIX_OFFSET_100NS, "invalid process creation FILETIME")
    return {"pid": pid, "created_filetime_100ns": ticks,
            "created_utc_unix_ns": (ticks - FILETIME_UNIX_OFFSET_100NS) * 100,
            "observed_at": anchor()}


def make_idle_workload(repo):
    Base = make_workload(repo)
    import diagnostic_export_window as ordinary

    class IdleCycles(Base):
        checkpoint_phases = IDLE_PHASES

        def __init__(self, retained, output, cdb, proof_commit):
            super().__init__(retained, output, cdb, "reuse", proof_commit)
            self.evidence.update(idle_schema="pianino.t34-idle-arm.v1", idle_anchors={},
                                 uia_timeline=[], debugger_timeline=[], comparative_performance_accepted=False,
                                 same_vm_match_to_prior_run=False)

        def launch(self):
            anchors = self.evidence["idle_anchors"]
            timeline = self.evidence["uia_timeline"]
            original = ordinary.Client

            class TimedClient(original):
                def __init__(client, *args, **kwargs):
                    anchors["client_bootstrap_begin"] = anchor()
                    super().__init__(*args, **kwargs)
                    anchors["client_bootstrap_end"] = anchor()
                    # Popen retains this handle until process object cleanup;
                    # no foreign PID is opened and no client UIA call is added.
                    try:
                        client.evidence["client_creation"] = creation_record(
                            int(client.process._handle), client.process.pid)
                    except BaseException:
                        try:
                            client.cleanup()
                        except BaseException as cleanup_error:
                            client.evidence["cleanup_errors"].append(
                                f"creation-clock client cleanup: {type(cleanup_error).__name__}: {cleanup_error}")
                        raise

                def call(client, label, op, allow_error=False, **args):
                    before = anchor()
                    count = len(client.evidence["commands"])
                    if label == "home_bind":
                        anchors["first_bind_begin"] = before
                    try:
                        return super().call(label, op, allow_error=allow_error, **args)
                    finally:
                        after = anchor()
                        commands = client.evidence["commands"]
                        completed = len(commands) == count + 1
                        timeline.append({"label": label, "op": op, "client_pid": client.process.pid,
                            "before": before, "after": after, "response_received": completed,
                            "ordinal": commands[-1]["ordinal"] if completed else None,
                            "response_sha256": commands[-1]["response_sha256"] if completed else None})
                        if label == "home_bind":
                            anchors["first_bind_end"] = after

            anchors["launch_begin"] = anchor()
            ordinary.Client = TimedClient
            try:
                super().launch()
            finally:
                ordinary.Client = original
                anchors["launch_end"] = anchor()

        def open_debugger(self):
            self.evidence["process_creation"] = creation_record(
                self.debug_target.handle, self.host.process.pid)
            self.evidence["idle_anchors"]["attach_begin"] = anchor()
            result = super().open_debugger()
            self.evidence["idle_anchors"]["attach_complete_stopped"] = anchor()
            return result

        def detailed(self):
            result = super().detailed()
            anchors = self.evidence["idle_anchors"]
            if self.debugger is not None and "resumed_observation_complete" not in anchors:
                require(self.debugger.running, "cannot observe native state before debugger resume")
                anchors["resumed_observation_complete"] = anchor()
            return result

        def transition(self):
            # This experiment has one retained client throughout. There is no
            # synthetic exit/bootstrap delay at cycle 26 and no replacement.
            self.evidence["transition"] = {"replaced": False, "exit_ms": 0, "ready_ms": 0,
                                          "reason": "single-client idle counterfactual"}

        def checkpoint(self, phase, *, snapshot=False):
            mapped = {"before_client_exit": "settled_25", "owner_rebound": "owner_26",
                      "panel_rebound": "panel_26"}.get(phase, phase)
            self.observe_checkpoint(mapped, snapshot=snapshot)
            if mapped == "baseline_6":
                self.idle_window()
                self.observe_checkpoint("after_idle")

        def observe_checkpoint(self, phase, *, snapshot=False):
            before = anchor()
            super().checkpoint(phase, snapshot=snapshot)
            after = anchor()
            record = self.evidence["checkpoints"][-1]
            self.evidence["debugger_timeline"].append({"phase": phase, "before": before, "after": after,
                "frame": record["frame"], "frame_sha256": record["frame_sha256"]})

        def idle_window(self):
            require("idle" not in self.evidence and len(self.evidence["cycles"]) == 6,
                    "idle window must occur exactly once after baseline six")
            count = len(self.client.evidence["commands"])
            require(count == 38, "idle must follow the original close_6 response")
            client_pid = self.client.process.pid

            def verify():
                self.debug_target.live()
                require(self.debugger.running and not self.debugger.closed
                        and self.debugger.process.poll() is None, "idle debugger not resumed")
                require(self.client.process.pid == client_pid and self.client.process.poll() is None
                        and len(self.client.evidence["commands"]) == count, "idle client identity or command count changed")
                owner_pid = W.DWORD()
                require(self.ui.pid(self.host.main, C.byref(owner_pid))
                        and owner_pid.value == self.host.process.pid
                        and self.ui.is_window(self.host.main) and self.ui.enabled(self.host.main),
                        "idle original owner is not live and enabled")

            before_begin = anchor()
            before = self.detailed()
            before_end = anchor()
            self.evidence["idle"] = {"status": "incomplete", "pid": self.host.process.pid,
                "client_pid": client_pid, "owner_hwnd": int(self.host.main), "commands_before": count,
                "before_boundary": {"begin": before_begin, "end": before_end, "detail": before}}
            self.save()
            # No detailed()/host.metric/Client.call/debugger operation inside:
            # these callbacks use owned process handles and resource APIs only.
            window = run_window(lambda: dict(**self.resources.sample(), handle_types=self.types.sample()), verify)
            after_begin = anchor()
            after = self.detailed()
            after_end = anchor()
            verify()
            self.evidence["idle"].update(status="complete", window=window,
                commands_after=len(self.client.evidence["commands"]),
                after_boundary={"begin": after_begin, "end": after_end, "detail": after},
                explicit_uia_requests_in_window=0, target_messages_in_window=0,
                debugger_operations_in_window=0,
                summary=summarize_idle(window, before["providers"], after["providers"]))
            self.save()

    return IdleCycles


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("retained", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("proof_commit")
    args = parser.parse_args()
    require(re.fullmatch(r"[0-9a-f]{40}", args.proof_commit), "exact proof commit required")
    args.output.mkdir(parents=True, exist_ok=True)
    require(not (args.output / "result.json").exists(), "idle diagnostic output already used")
    result = {"schema": "pianino.t34-idle.v1", "status": "incomplete", "proof_commit": args.proof_commit,
              "product_commit": PRODUCT, "original_strict_run": RUN, "diagnostic_only": True,
              "root_cause_proven": False, "full_T34_accepted": False, "strict_gate_unchanged": True,
              "comparative_performance_accepted": False, "same_vm_match_to_prior_run": False,
              "build_performed": False, "installation_performed": False}
    code = 1
    try:
        result["source"] = source_binding(args.repo)
        result["retained"] = retained_binding(args.retained)
        result["harness_manifest"] = harness_binding(args.repo)
        result["harness_files"] = {p.name: sha(p) for p in sorted(Path(__file__).parent.glob("*.py"))}
        cdb, result["debugger"] = inventory(args.output)
        if cdb is None:
            result.update(status="unavailable", reason="native x64 CDB is not installed")
            code = 2
        else:
            result["helper"] = self_test(cdb, args.output)
            folder = args.output / "reuse"
            folder.mkdir()
            evidence = make_idle_workload(args.repo)(args.retained, folder, cdb, args.proof_commit).run()
            result["arm"] = {"file": "reuse/diagnostic-export/htrace-arm.json",
                "sha256": sha(folder / "diagnostic-export/htrace-arm.json"), "status": evidence["trace_status"]}
            retained_binding(args.retained)
            result["status"] = "complete"
            code = 0
    except BaseException as error:
        result.update(status="failed", error=f"{type(error).__name__}: {error}")
    finally:
        (args.output / "result.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({k: result[k] for k in ("status", "product_commit", "proof_commit",
                                            "root_cause_proven", "full_T34_accepted")}))
    raise SystemExit(code)


if __name__ == "__main__":
    main()
