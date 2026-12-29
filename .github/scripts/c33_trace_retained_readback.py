"""Read exact former trace with only the two direct Client.finish lifecycle bounds corrected.
All original source, artifact, span, counter, and transcript validation remains in use.
This analyzes retained evidence; it does not turn the original strict failure into success.
"""
import sys
import argparse
from pathlib import Path
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--source",required=True)
parser.add_argument("--folder",required=True)
parser.add_argument("--commit",required=True)
parser.add_argument("--exe",required=True)
args=parser.parse_args()
sys.path.insert(0,str(Path(args.source).resolve()/"rust/baseline/tools"))
from diagnostic_uia_trace_receipt import *
def validate_actions(actions, sessions, phases, initial):
    # The recorded controller wraps Proof.call, but the two direct Client.finish()
    # calls use Client.command and are independently transcript-verified by the
    # original cycle reader. Do not invent exact timestamps for those calls.
    require(type(actions) is list and type(sessions) is list and len(sessions) == 2,
            "retained action/session schema")
    phase_map = {(p["phase"], p["index"]): p for p in phases}
    require(len(phase_map) == len(phases), "duplicate phase")
    expected_bounds = (("before_exit", "after_exit", 25),
                       ("before_final_exit", "after_final_exit", 50))
    commands, bounds = [], []
    for number, (session, (before, after, index)) in enumerate(zip(sessions, expected_bounds), 1):
        require(type(session) is list and len(session) > 1, "empty transcript")
        require(session[-1]["label"] == "client_quit" and session[-1]["request"] == {"op": "quit"},
                "expected final direct client quit")
        require(all(c["label"] != "client_quit" and c["request"]["op"] != "quit" for c in session[:-1]),
                "unexpected or repeated quit")
        lo, hi = phase_map[(before, index)]["after_qpc"], phase_map[(after, index)]["before_qpc"]
        require(integer(lo, initial) and integer(hi, lo + 1), "quit phase interval not bounded")
        commands.extend(session[:-1])
        bounds.append(dict(client_session=number, command_label="client_quit", cycle=index,
                           lower_phase_hook_qpc=lo, upper_phase_hook_qpc=hi,
                           exact_command_timestamp_observed=False, scope="outer phase-hook bounds only"))
    require(len(commands) == len(actions), "changed nonquit transcript coverage")
    previous = initial
    split = len(sessions[0])-1
    for i, (action, command) in enumerate(zip(actions, commands, strict=True)):
        require(set(action) == {"label", "operation", "before_qpc", "after_qpc", "succeeded"}
                and action["label"] == command["label"] and action["operation"] == command["request"]["op"]
                and action["succeeded"] is True and integer(action["before_qpc"], previous)
                and integer(action["after_qpc"], action["before_qpc"]), "trace action source/clock differs")
        if i < split:
            require(action["after_qpc"] <= bounds[0]["lower_phase_hook_qpc"], "first action crosses quit")
        else:
            require(action["before_qpc"] >= phase_map[("after_new_client", 25)]["after_qpc"]
                    and action["after_qpc"] <= bounds[1]["lower_phase_hook_qpc"], "second action crosses lifecycle")
        previous = action["after_qpc"]
    return bounds


def verify(folder, commit, exe):
    folder, exe = Path(folder), Path(exe)
    receipt = parse_json((folder / "uia-trace-controller.json").read_bytes())
    require(receipt.get("schema") == CONTROLLER_SCHEMA and receipt.get("commit") == commit
            and receipt.get("source_files") == source_rows(commit), "UIA trace source receipt")
    require(receipt.get("exe_sha256") == digest(exe.read_bytes())
            and receipt.get("trace_file_absent_at_each_phase") is True
            and type(receipt.get("source_process_exit")) is int and receipt["source_process_exit"] == 0
            and receipt.get("trace_observed_after_process_exit") is True
            and all(receipt.get(k) is False for k in ("strict_t34_accepted", "root_cause_proven", "physical_acceptance")),
            "UIA trace scope, output timing or image changed")
    cycles = parse_json(checked_file(folder, receipt["cycles"]))
    original = verify_cycles(folder, commit, exe, steady=False, diagnose=True)
    header, spans, drains, footer = read_trace(checked_file(folder, receipt["trace"]), require_sites=True)
    process = receipt.get("process", {})
    require(set(process) == {"pid", "created_filetime", "owner_tid", "owner_created_filetime", "opened_threads", "closed_threads"}
            and process["pid"] == header["pid"] == cycles["process"]["pid"]
            and process["created_filetime"] == header["process_created_filetime"]
            and process["owner_tid"] == header["owner_tid"]
            and process["owner_created_filetime"] == header["owner_created_filetime"]
            and process["opened_threads"] == process["closed_threads"] == 1
            and receipt.get("qpc_frequency") == header["qpc_frequency"], "trace target identity/clock differs")
    expected = expected_samples(cycles, False)
    phases = receipt.get("phases", [])
    require(len(phases) == len(expected), "trace phase count changed original workload")
    previous = header["preallocation_after"]["qpc"]
    for phase, (name, index, resources) in zip(phases, expected):
        require(set(phase) == {"phase", "index", "before_qpc", "after_qpc", "resources", "trace_absent"}
                and phase["phase"] == name and type(phase["index"]) is int and phase["index"] == index
                and phase["resources"] == resources and phase["trace_absent"] is True
                and integer(phase["before_qpc"], previous) and integer(phase["after_qpc"], phase["before_qpc"]),
                "trace phase resource/clock binding differs")
        previous = phase["after_qpc"]
    sessions = [cycles["commands"], cycles["cycle_uia_second"]["commands"]]
    actions = receipt.get("actions")
    initial = header["preallocation_after"]["qpc"]
    quit_bounds = validate_actions(actions, sessions, phases, initial)
    import copy
    changed_quit = copy.deepcopy(sessions); changed_quit[1][-1]["request"] = {"op":"quit","extra":True}
    missing_quit = copy.deepcopy(sessions); missing_quit[0].pop()
    reordered = copy.deepcopy(actions); reordered[0],reordered[1]=reordered[1],reordered[0]
    crossed = copy.deepcopy(actions); crossed[len(sessions[0])-1]["before_qpc"]=quit_bounds[0]["lower_phase_hook_qpc"]
    wrong_phase=copy.deepcopy(phases)
    for p in wrong_phase:
        if p["phase"]=="after_exit":
            p["before_qpc"]=quit_bounds[0]["lower_phase_hook_qpc"]
    negatives = ((actions[:-1],sessions,phases),(actions,changed_quit,phases),
                 (actions,missing_quit,phases),(reordered,sessions,phases),
                 (crossed,sessions,phases),(actions,sessions,wrong_phase))
    for a,s,p in negatives:
        try:
            validate_actions(a,s,p,initial)
        except ValueError:
            continue
        raise ValueError("retained action negative control unexpectedly accepted")

    require(original.get("strict_screen_passed") is False, "retained strict failure differs")
    result = summarize(header, spans, drains, footer)
    result.update(commit=commit, source_files=len(receipt["source_files"]), phases=len(phases), original_screen=original)
    result["client_replacement_bounds"] = [p for p in phases if p["phase"] in
        ("before_exit", "after_exit", "after_new_client") or p["phase"] == "cycle" and p["index"] in (25, 26)]
    result["direct_quit_bounds"] = quit_bounds
    result["timed_nonquit_actions"] = len(receipt["actions"])
    result["retained_lifecycle_negative_controls"] = len(negatives)
    result["independently_transcript_verified_direct_quits"] = 2
    result["resource_phase_clock_scope"] = "Phase-hook timestamps follow the original counter acquisition; they do not bracket it. Native span and UIA command clocks bracket their own observed operations."
    return result

if __name__=="__main__":
    print(json.dumps(verify(args.folder,args.commit,args.exe),sort_keys=True,allow_nan=False))
