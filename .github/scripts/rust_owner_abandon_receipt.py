"""Independent native Begin -> page close -> delayed Grant -> Cancel readback.

The actual ordinary C/D Portable inputs remain immutable. Only a separately
compiled Setup scheduler delays one real queued Grant for less than two
seconds. No Studio CI mode, private metric, forged packet or action retry.
"""
import argparse
import copy
import json
from pathlib import Path
import re
import sys

import rust_owner_dirty_receipt as dirty

returned, common, setup, handoff, contract, ROOT = (dirty.returned, dirty.common, dirty.setup,
    dirty.handoff, dirty.contract, dirty.ROOT)
require, exact, digest = common.require, common.exact, common.digest
PIN_SOURCE = returned.PIN_SOURCE
ROLES, STATE_STAGES, PROFILE_STAGES, STORAGE_STAGES = (dirty.ROLES, dirty.STATE_STAGES,
    dirty.PROFILE_STAGES, dirty.STORAGE_STAGES)
SCHEMA = "pianino.rust-owner.abandon.native.v1"
OPEN_ITEMS = ["owner interruption routes beyond the controlled pending-Grant page close"]
CLAIMS = dict(schema=SCHEMA, passed=True, synthetic_profile=True, protected_profile_files=9,
    application_ci_mode=False, ci_metrics_observed=False, physical_input=False,
    physical_audio=False, physical_midi=False, physical_game=False, inference=False,
    network_update_exercised=False, publisher_key_used=False, outer_packages_signed=False,
    production_installer=False, release_accepted=False, page_abandon_exercised=True,
    page_abandon_native=True, ordinary_dirty_close_cancel=False, actual_unsaved_project=False,
    helper_grant_schedule=True, action_retries=False, full_owner_acceptance=False)
COMPILE_CFG = ["current_setup", "current_setup_test", "current_owner_schedule"]
FRAME_SPECS = (("owner-abandon-plan-B.png", "B-planned", "setup"),
    ("owner-abandon-prepared.png", "prepared", "updates"),
    ("owner-abandon-after-close.png", "cancelled", "home"),
    ("owner-abandon-B-library.png", "B-first-ready", "studio"))
UI_SEQUENCE = (
    ("bind-first", "bind", "first_studio"), ("first-home", "snapshot", "home"),
    ("first-music", "invoke", "home.music"), ("first-library", "snapshot", "library"),
    ("bind-managed", "bind", "studio"), ("managed-home", "snapshot", "home"),
    ("first-controls", "invoke", "home.controls"), ("first-controls-ready", "snapshot", "controls"),
    ("first-find", "invoke", "controls.find"), ("first-find-ready", "snapshot", "search-edit"),
    ("first-query", "set-value", "controls.find"), ("first-search", "snapshot", "search"),
    ("first-open", "invoke", "controls.open-updates"),
    ("abandoned-controls-cancel", "invoke", "controls.cancel"), ("abandoned-home", "snapshot", "home"),
    ("second-controls", "invoke", "home.controls"), ("second-controls-ready", "snapshot", "controls"),
    ("second-find", "invoke", "controls.find"), ("second-find-ready", "snapshot", "search-edit"),
    ("second-query", "set-value", "controls.find"), ("second-search", "snapshot", "search"),
    ("second-open", "invoke", "controls.open-updates"),
    ("bind-update", "bind", "update_studio"), ("update-home", "snapshot", "home"),
    ("update-music", "invoke", "home.music"), ("update-library", "snapshot", "library"),
    ("client_quit", "quit", ""))


def sources():
    return tuple(dict.fromkeys((".github/scripts/rust_owner_abandon_trial.py",
        ".github/scripts/rust_owner_abandon_receipt.py", ".github/scripts/rust_owner_abandon_schedule.py",
        ".github/workflows/pianino-rust-owner-abandon.yml",
        "Release3187Upgrade/Current/owner_schedule.rs",
        "Release3187Upgrade/Current/owner_schedule/state.rs", *dirty.sources())))


def flags(value):
    for name, expected in CLAIMS.items():
        require(type(value.get(name)) is type(expected), "page-abandon scope type " + name)
        exact(value[name], expected, "page-abandon scope " + name)
    exact(value.get("open_items"), OPEN_ITEMS, "remaining owner scope")
    require("guards" not in value and "retained_note_command" not in value and "bridge" not in value,
            "page abandonment cannot borrow dirty-dialog or CI evidence")


def schedule(value, setup_pid):
    exact({k: value[k] for k in ("budget_ms", "unnamed", "manual_reset", "initial_signalled",
        "explicit_handle_list", "inherited_by_studio", "closed")},
        dict(budget_ms=2000, unnamed=True, manual_reset=True, initial_signalled=False,
             explicit_handle_list=True, inherited_by_studio=False, closed=True), "owned bounded scheduling contract")
    generation = value["generation"]
    require(type(generation) is str and re.fullmatch(r"[0-9a-f]{32}", generation)
            and int(generation, 16) > 0, "fresh schedule generation")
    handles = value["handles"]
    exact(set(handles), {"held", "release"}, "only two scheduling events")
    require(all(type(n) is int and 0 < n < 2**63 for n in handles.values())
            and handles["held"] != handles["release"], "distinct retained event handles")
    exact([r["stage"] for r in value["bindings"]], ["initial", "held"], "compare kernel objects before and during hold")
    for row in value["bindings"]:
        exact(row["setup_pid"], setup_pid, "same retained Setup event owner")
        exact(row["events"], [dict(name=name, controller_handle=handles[name], setup_handle=handles[name],
            same_object=True, other_event_same_object=False, duplicate_inheritable=False)
            for name in ("held", "release")], "DuplicateHandle/CompareObjectHandles actual identities")
    events = value["events"]
    exact([r["stage"] for r in events], ["begin-request", "held-observed", "page-destroyed", "release-signalled"],
          "single actual action/release order")
    times = [r["elapsed_us"] for r in events]
    require(all(type(t) is int and 0 <= t < 2_000_000 for t in times) and times == sorted(times),
            "controller cannot extend the native two-second hold")
    return generation, handles


def scheduled_trace(raw, evidence, expected, *, complete=True):
    require(type(raw) is bytes and 0 < len(raw) <= 65536 and raw.endswith(b"\n") and b"\r" not in raw,
            "bounded scheduled native trace")
    lines = raw.decode("ascii").splitlines()
    hold = [i for i, line in enumerate(lines) if line.startswith("SCHEDULE_HOLD ")]
    release = [i for i, line in enumerate(lines) if line.startswith("SCHEDULE_RELEASE ")]
    exact((len(hold), len(release)), (1, 1), "exactly one native held/released Grant")
    h, r = hold[0], release[0]
    require(h >= 4 and r == h + 1 and r + 1 < len(lines), "hold/release must directly bracket real queued Grant")
    generation, handles = evidence["generation"], evidence["handles"]
    exact(lines[h].split(), ["SCHEDULE_HOLD", generation, "1", str(handles["held"]), str(handles["release"])],
          "native hold bound to own events and first actual request")
    released = lines[r].split()
    require(len(released) == 4 and released[:3] == ["SCHEDULE_RELEASE", generation, "1"]
            and re.fullmatch(r"[0-9]+", released[3]) and 0 <= int(released[3]) < 2_000_000,
            "native release deadline/generation")
    before, after = (line.split() for line in (lines[h - 1], lines[r + 1]))
    require(len(before) == len(after) == 2 and before[0] == "RX" and after[0] == "TXQ",
            "schedule did not hold an actual received Begin before sent Grant")
    request, reply = (returned.packet(bytes.fromhex(row[1])) for row in (before, after))
    exact((request["tag"], request["number"], reply["tag"], reply["number"], reply["begin"]),
          (2, 1, 103, 1, 1), "real unchanged protocol generation")
    plain = ("\n".join(line for i, line in enumerate(lines) if i not in (h, r)) + "\n").encode()
    result = returned.prepared_trace(plain, expected, complete=complete)
    result.update(held_prefix=("\n".join(lines[:h + 1]) + "\n").encode(), native_hold_us=int(released[3]))
    return result


def profiles(folder, rows, pins, processes):
    exact([r["stage"] for r in rows], list(PROFILE_STAGES), "actual ordinary profile checkpoints")
    original = setup.fixture_files()
    final = None
    for index, row in enumerate(rows):
        files = {r["path"]: common.load_file(folder, r, 65536) for r in row["files"]}
        exact(files, original, "nine protected profile files")
        exact([r["path"] for r in row["files"]], sorted(original), "canonical protected inventory")
        extras = row["extras"]
        wanted = [] if index == 0 else ["first_studio"]
        if index >= 3: wanted.append("studio")
        if index >= 6: wanted.append("update_studio")
        require(len(extras) == len(wanted), "clean abandonment must not invent document/recovery writes")
        seen = set()
        for extra in extras:
            match = dirty.DIAGNOSTIC_NAME.fullmatch(extra["path"])
            require(match is not None, "non-diagnostic profile addition in clean page route")
            pid = int(match[2], 16)
            role = next((role for role in wanted if processes[role]["pid"] == pid), None)
            require(role is not None and role not in seen, "foreign/duplicate actual runtime journal")
            seen.add(role)
            completed = role == "first_studio" or (role == "studio" and index >= 6) or index >= 8
            dirty.diagnostic(extra["path"], common.load_file(folder, extra, 65536),
                pins["B" if role == "update_studio" else "A"]["commit"], pid, completed=completed)
        exact(seen, set(wanted), "all actual process journals retained")
        final = len(files) + len(extras)
    return dict(files=final, diagnostics=3, document_edits=False)


def ui(value, processes):
    pid, hwnd = processes["studio"]["pid"], value["studio_hwnd"]
    exact([r["stage"] for r in value["panels"]], ["prepared", "cancelled"], "two actual Updates page instances")
    pages = [dirty.panel(r["panel"], pid, hwnd) for r in value["panels"]]
    exact([r["native_actions"] for r in value["panels"]], [0, 2], "new explicit Restart follows acknowledged page Cancel")
    abandoned = value["abandon"]
    exact(abandoned["closed"], dict(studio_pid=pid, studio_hwnd=hwnd, page_hwnd=pages[0],
        main_enabled=True, page_destroyed=True, modal_windows=[], studio_exit=None, helper_exit=None,
        owner_exit=None, native_actions=2), "page close preserves the same ordinary owner and app")
    held = abandoned["held_panel"]
    exact((held["pid"], held["hwnd"], held["owner_hwnd"], held["class"], held["visible"], held["client"], held["dpi"]),
          (pid, pages[0], hwnd, handoff.PANEL_CLASS, True, [720, 568], 96), "actual held ordinary page")
    for control, enabled in ((1004, True), (1007, False)):
        row = held["controls"][str(control)]
        exact((row["pid"], row["class"].lower(), row["visible"], row["enabled"], row["hwnd"]),
              (pid, "button", True, enabled, value["panels"][0]["panel"]["controls"][str(control)]["hwnd"]),
              "actual held Cancel/Restart native controls")
    wanted = (("restart-abandon", pages[0], 1007), ("abandon-page", pages[0], 1004), ("restart-new", pages[1], 1007))
    exact(len(value["native_actions"]), len(wanted), "three native choices, no retry")
    for index, (row, (label, page, control)) in enumerate(zip(value["native_actions"], wanted), 1):
        exact({k: row[k] for k in ("ordinal", "label", "pid", "hwnd", "message", "control_id", "enabled", "physical")},
              dict(ordinal=index, label=label, pid=pid, hwnd=page, message="BM_CLICK", control_id=control,
                   enabled=True, physical=False), "real ordinary action order")
        panel = value["panels"][0 if index <= 2 else 1]["panel"]
        exact(row["control_hwnd"], panel["controls"][str(control)]["hwnd"], "actual owned button handle")
    expected = (("accept-A", 203, "Подтверждение плана"), ("launch-prepared-A", 204, None), ("close-setup", 208, None))
    exact(len(value["setup_actions"]), 3, "only explicit Setup acceptance/launch/close")
    for row, (stage, control, title) in zip(value["setup_actions"], expected):
        exact((row["stage"], row["pid"], row["hwnd"], row["control_id"], row["enabled"], row["physical"]),
              (stage, processes["setup"]["pid"], value["setup_hwnd"], control, True, False), "actual Setup choice")
        if title:
            observed = row["confirmation"]
            exact((observed["window"]["caption"], observed["owner_hwnd"], observed["choice"]),
                  (title, value["setup_hwnd"], 6), "actual Plan confirmation")
            setup.setup_geometry(observed["geometry"], True)
        else: require("confirmation" not in row, "unexpected confirmation")


def accessibility(folder, value, processes):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from accessibility_receipt import tree
    from midi_output_receipt import snapshot_attempts
    report = value["accessibility"]
    lines = common.load_file(folder, report["transcript"], 16 << 20).splitlines(keepends=True)
    replies = [common.parse_json(line) for line in lines]; commands = report["commands"]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    exact((report["client"], report["client_exit"], replies[0]), (ready, 0, ready), "actual MTA UIA provider")
    require(len(UI_SEQUENCE) <= len(commands) <= 256 and len(lines) == len(commands) + 1, "bounded ordinary transcript")
    for index, (command, reply) in enumerate(zip(commands, replies[1:]), 1):
        exact((command["ordinal"], command["response_bytes"], command["response_sha256"]),
              (index, len(lines[index]), digest(lines[index])), "actual UIA response identity")
    transient = snapshot_attempts(commands, replies[1:]); cursor = 0; role = None; snapshots = {}; actions = {}
    for label, op, target in UI_SEQUENCE:
        if op == "snapshot":
            indices = []
            while cursor < len(commands) and commands[cursor]["request"].get("op") == "snapshot":
                command = commands[cursor]
                exact(command["label"], label + "_snapshot_" + str(len(indices)), "bounded exact read group")
                indices.append(cursor + 1); cursor += 1
            require(indices and replies[indices[-1]].get("ok") is True, "actual UI read never completed")
            require(dirty.view_matches(tree(replies[indices[-1]]["result"], processes[role]["pid"]), target),
                    "actual ordinary view " + label)
            snapshots[label] = indices[-1]
            continue
        require(cursor < len(commands), "missing ordinary action")
        command, reply = commands[cursor], replies[cursor + 1]
        exact(command["label"], label, "ordinary action sequence")
        if op == "bind":
            role = target; wanted = dict(op=op, hwnd=value["application_hwnds"][role], pid=processes[role]["pid"])
        elif op == "quit": wanted = dict(op=op)
        else: wanted = dict(op=op, id=target, text="обновления" if op == "set-value" else "", number=0)
        exact(command["request"], wanted, "no private hooks, edit, playback, Save or retries")
        require(reply.get("ok") is True, "ordinary action failed")
        if op == "bind":
            exact((reply["result"]["process_id"], reply["result"]["automation_id"]),
                  (processes[role]["pid"], "pianino.studio"), "same actual Studio provider")
        else: exact(reply.get("result"), True, "ordinary action result")
        actions[label] = cursor + 1; cursor += 1
    exact(cursor, len(commands), "unlisted action/read")
    exact(set(value["application_hwnds"]), {"first_studio", "studio", "update_studio"}, "three actual applications")
    for hwnd in value["application_hwnds"].values(): handoff.hwnd(hwnd)
    exact(value["application_hwnds"]["studio"], value["studio_hwnd"], "same preserved main window")
    exact(value["openings"], [dict(panel_hwnd=p["panel"]["hwnd"], query_command=snapshots[g + "-search"],
        invoke_command=actions[g + "-open"]) for g, p in zip(("first", "second"), value["panels"])], "fresh explicit Updates openings")
    observations = (("first-home", "A", "first_studio"), ("first-library", "A", "first_studio"),
                    ("managed-home", "A", "studio"), ("update-home", "B", "update_studio"), ("update-library", "B", "update_studio"))
    exact(value["application_observations"], [dict(step=label, slot=slot, pid=processes[role]["pid"],
        hwnd=value["application_hwnds"][role], client=[960, 600], uia_command=snapshots[label], instrumented=False)
        for label, slot, role in observations], "actual ordinary readiness")
    exact(value["after_abandon_command"], snapshots["abandoned-home"], "same A Home after acknowledged page cancel")
    return transient


def captures(folder, value, processes):
    exact([(r["file"], r["stage"], r["surface"]) for r in value["captures"]], list(FRAME_SPECS), "four actual scene captures")
    for row in value["captures"]:
        raw = common.load_file(folder, row, 8 << 20)
        exact(row["capture"], "PrintWindow-owned-client", "actual owned raster API")
        surface = row["surface"]
        if surface == "setup":
            g = row["geometry"]; setup.setup_geometry(g)
            exact((row["pid"], row["hwnd"], g["pid"], g["hwnd"]),
                  (processes["setup"]["pid"], value["setup_hwnd"], processes["setup"]["pid"], value["setup_hwnd"]), "Setup raster owner")
            pixels, rgb = setup.native_png(raw, *g["client"], pixels=True)
            exact({k: row[k] for k in pixels}, pixels, "actual Setup raster")
            setup.neon_controls(rgb, *g["client"], g); continue
        role = "update_studio" if surface == "studio" else "studio"
        size = [720, 568] if surface == "updates" else [960, 600]
        hwnd = value["panels"][0]["panel"]["hwnd"] if surface == "updates" else value["application_hwnds"][role]
        exact((row["pid"], row["hwnd"], row["width"], row["height"], row["theme"]),
              (processes[role]["pid"], hwnd, *size, "neon"), "actual ordinary raster owner/size")
        require(row["capture_flags"] in (1, 3), "owned PrintWindow flag")
        if surface == "updates":
            pixels = common.png(raw, *size, "home")
            exact(row["colors"], pixels["colors"], "ordinary Updates colors")
        else:
            scene = "home" if surface == "home" else "library-selected-one"
            exact(row["scene"], scene, "explicit native scene")
            pixels = common.png(raw, *size, scene)
            exact({k: row[k] for k in pixels}, pixels, "independent actual scene raster")
            if surface == "home": exact(row["uia_command"], value["after_abandon_command"], "Home frame bound to actual post-cancel read")


def verify_document(folder, value, commit):
    flags(value); exact(value["proof_commit"], common.identity(commit, 40), "actual proof source")
    exact(value.get("cleanup_errors"), [], "owned cleanup failed")
    pin_document = common.parse_json(common.load_file(folder, value["pins"], 8192)); pins = returned.pins_value(pin_document)
    exact(value["application_commits"], {s: p["commit"] for s, p in pins.items()}, "two real source commits")
    exact(set(value["inputs"]), {"A", "B"}, "two original Portables")
    packages = {s: contract.inspect_portable(common.load_file(folder, value["inputs"][s], contract.MAX_ZIP),
        pins[s]["portable_sha256"], pins[s]["commit"]) for s in "AB"}
    for package in packages.values():
        exact(package.schema, common.CURRENT_SCHEMA, "complete fifteen-file Portable")
        exact(package.inventory_sha256, common.inventory(package.files, package.schema), "original inventory")
    exact(set(value["artifact_origins"]), {"A", "B"}, "two successful original artifact origins")
    origins = {s: returned.artifact_origin(common.parse_json(common.load_file(folder, value["artifact_origins"][s], 16384)), pins[s], commit) for s in "AB"}
    require(origins["A"]["id"] != origins["B"]["id"], "same artifact passed as two releases")
    signed = returned.signatures(folder / "signatures", pin_document, packages, commit)
    exact([r["path"] for r in value["source_manifest"]], list(sources()), "exact transitive scheduler/controller source closure")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "bound source path")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source " + row["path"])
    exact(common.parse_json((folder / "source" / PIN_SOURCE).read_bytes()), pin_document, "source-frozen real pins")
    helper = common.load_file(folder, value["helper"], 16 << 20); require(helper.startswith(b"MZ"), "actual Setup PE")
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    exact(common.parse_json(common.load_file(folder, value["compile"], 8192)), dict(schema="pianino.rust-owner.abandon.compile.v1",
        proof_commit=commit, rustc="1.88.0", target="x86_64-pc-windows-msvc", internal_cfg=COMPILE_CFG,
        internal_anchor=signed["public"]["sha256"], publisher_key_used=False), "separate ordinary scheduling helper only")
    processes = dirty.process_evidence(value, pins, packages, helper)
    schedule(value["schedule"], processes["setup"]["pid"])
    stages = (("prepared", 0, 5, {"setup", "helper", "studio"}), ("cancelled", 2, 5, {"setup", "helper", "studio"}),
        ("before-restart", 2, 5, {"setup", "helper", "studio"}), ("A-exited", 3, 5, {"setup"}),
        ("B-live", 3, 7, {"setup", "update_helper", "update_studio"}), ("B-exited", 3, 7, {"setup"}), ("final", 3, 7, set()))
    exact(len(value["process_observations"]), len(stages), "ordinary lifecycle checkpoints")
    for row, (stage, actions, count, alive) in zip(value["process_observations"], stages):
        exact(row, dict(stage=stage, native_actions=actions, processes=[dict(role=role, pid=processes[role]["pid"],
            exit_code=None if role in alive else 0) for role in ROLES[:count]]), "actual retained lifecycle")
    states, _ = dirty.state_evidence(folder, value, pins, packages, processes)
    returned.retained_evidence(folder, value, pins, packages, signed, helper, states)
    dirty.command_evidence(folder, value, pins, processes, states)
    traces = value["retained"]["traces"]; exact([r["path"] for r in traces], list(dirty.TRACE_NAMES), "one actual owner bridge")
    expected = returned.trace_expected(value, pins, processes)
    raw = common.load_file(folder, traces[0], 65536); trace = scheduled_trace(raw, value["schedule"], expected)
    held = common.load_file(folder, value["abandon"]["held_trace"], 65536)
    closed = common.load_file(folder, value["abandon"]["closed_trace"], 65536)
    exact(held, trace["held_prefix"], "actual Begin received and Grant held")
    exact(closed, held, "same unsent Grant after actual page destruction")
    cancelled = common.load_file(folder, value["cancel_trace"], 65536)
    scheduled_trace(cancelled, value["schedule"], expected, complete=False)
    require(raw.startswith(cancelled) and len(raw) > len(cancelled), "fresh new explicit Restart follows Cancel ACK")
    profile = profiles(folder, value["profile_inventories"], pins, processes)
    exact([r["stage"] for r in value["storage"]], list(STORAGE_STAGES), "no early B publication")
    for i, row in enumerate(value["storage"]):
        names = sorted(pins[s]["portable_sha256"] for s in ("A" if i < 5 else "AB"))
        exact((row["releases"], row["packages"], row["work"]), (names, names, []), "no speculative B write")
    first_write = returned.publication_order(value, processes, packages, signed, folder)
    ui(value, processes); transient = accessibility(folder, value, processes); captures(folder, value, processes)
    return dict(schema="pianino.rust-owner.abandon.readback.v1", passed=True, proof_commit=commit,
        application_commits=value["application_commits"], portable_sha256={s: p.sha256 for s, p in packages.items()},
        application_ci_mode=False, ci_metrics_observed=False, application_launches=3, owner_requests=4,
        actual_pending_grant_page_close=True, cancelled_ticket_reused=False, fresh_explicit_restart=True,
        native_hold_us=trace["native_hold_us"], hold_budget_ms=2000, original_studio_deadline_ms=5000,
        retained_event_objects_verified=True, protected_profile_files=9, ordinary_profile=profile,
        previous_processes_exited_before_first_B_write=True, first_B_creation_100ns=first_write, B_ready=True,
        captures=len(FRAME_SPECS), transient_uia_reads=transient, retained_payload_files=30,
        native_evidence_read=True, windows_executed_by_reader=False, full_owner_acceptance=False,
        open_items=OPEN_ITEMS, release_accepted=False)


def verify(path, commit):
    return verify_document(path.parent, common.parse_json(contract.bounded_file(path, common.MAX_SMALL)), commit)


def self_test():
    rejected = []
    def reject(label, call): rejected.append(returned.rejects(call, label))
    generation, handles = "ab" * 16, dict(held=101, release=102)
    evidence = dict(generation=generation, handles=handles, budget_ms=2000, unnamed=True,
        manual_reset=True, initial_signalled=False, explicit_handle_list=True, inherited_by_studio=False,
        closed=True, bindings=[dict(stage=stage, setup_pid=111, events=[dict(name=name, controller_handle=handles[name],
        setup_handle=handles[name], same_object=True, other_event_same_object=False, duplicate_inheritable=False)
        for name in ("held", "release")]) for stage in ("initial", "held")],
        events=[dict(stage=s, elapsed_us=i*10) for i,s in enumerate(("begin-request", "held-observed", "page-destroyed", "release-signalled"))])
    schedule(evidence, 111)
    for label, mutate in (("late-release", lambda v: v["events"][-1].update(elapsed_us=2_000_000)),
        ("foreign-event", lambda v: v["bindings"][1]["events"][0].update(same_object=False)),
        ("event-roles-alias", lambda v: v["bindings"][1]["events"][0].update(other_event_same_object=True)),
        ("foreign-Setup-event-owner", lambda v: v["bindings"][1].update(setup_pid=999)),
        ("missing-closed-page-before-release", lambda v: v["events"].pop(2)),
        ("clock-order-reversed", lambda v: v["events"][2].update(elapsed_us=5)),
        ("event-cleanup-missing", lambda v: v.update(closed=False)),
        ("budget-extended", lambda v: v.update(budget_ms=5000))):
        changed = copy.deepcopy(evidence); mutate(changed); reject(label, lambda v=changed: schedule(v,111))
    raw, expected = returned.synthetic_trace(); lines = raw.decode().splitlines()
    held = f"SCHEDULE_HOLD {generation} 1 101 102"
    release = f"SCHEDULE_RELEASE {generation} 1 1000"
    lines[4:4] = [held, release]; scheduled = ("\n".join(lines)+"\n").encode()
    checked = scheduled_trace(scheduled, evidence, expected)
    require(checked["held_prefix"].endswith((held+"\n").encode()), "real held prefix parser")
    for label, frame in (("wrong-schedule-generation", scheduled.replace(generation.encode(), b"cd"*16,1)),
        ("wrong-held-request", scheduled.replace((generation+" 1 101").encode(), (generation+" 3 101").encode())),
        ("wrong-release-request", scheduled.replace((generation+" 1 1000").encode(), (generation+" 3 1000").encode())),
        ("late-native-release", scheduled.replace(b" 1 1000\n",b" 1 2000000\n")),
        ("missing-hold", scheduled.replace((held+"\n").encode(),b"")),
        ("missing-release", scheduled.replace((release+"\n").encode(),b"")),
        ("duplicate-release", scheduled.replace((release+"\n").encode(),((release+"\n")*2).encode())),
        ("grant-before-release", ("\n".join(lines[:5]+[lines[6],lines[5]]+lines[7:])+"\n").encode())):
        reject(label, lambda frame=frame: scheduled_trace(frame,evidence,expected))
    flags(dict(CLAIMS, open_items=OPEN_ITEMS))
    for name in ("application_ci_mode", "ci_metrics_observed", "action_retries", "actual_unsaved_project", "release_accepted"):
        reject("scope-"+name, lambda name=name: flags(dict(CLAIMS, open_items=OPEN_ITEMS, **{name:True})))
    require(len(rejected)==len(set(rejected)), "duplicate schedule negative-control name")
    return dict(schema="pianino.rust-owner.abandon.self-test.v1", passed=True, negative_controls=len(rejected),
        rejected=rejected, native_executed=False, input_pins_created=False)


def negative_controls(path, commit):
    value=common.parse_json(contract.bounded_file(path,common.MAX_SMALL)); verify_document(path.parent,value,commit)
    cases=(("Studio-replaced-with-CI",lambda v:v.update(application_ci_mode=True)),
        ("native-page-close-not-claimed",lambda v:v.update(page_abandon_native=False)),
        ("ordinary-replaced-with-dirty-dialog",lambda v:v.update(guards=[])),
        ("foreign-event-object",lambda v:v["schedule"]["bindings"][1]["events"][0].update(same_object=False)),
        ("release-before-page-close",lambda v:v["schedule"]["events"].pop(2)),
        ("extended-hold-deadline",lambda v:v["schedule"].update(budget_ms=5000)),
        ("foreign-schedule-generation",lambda v:v["schedule"].update(generation="cd"*16)),
        ("closed-page-remained-live",lambda v:v["abandon"]["closed"].update(page_destroyed=False)),
        ("closing-page-killed-Studio",lambda v:v["abandon"]["closed"].update(studio_exit=0)),
        ("abandon-cancel-became-Restart",lambda v:v["native_actions"][1].update(control_id=1007)),
        ("missing-new-explicit-Restart",lambda v:v["native_actions"].pop()),
        ("B-written-before-old-helper-exit",lambda v:v["B_creation_times"][0].update(created_100ns=v["processes"][3]["exited_100ns"]-1)),
        ("B-Ready-missing",lambda v:v["ready"].pop("B")))
    rejected=[]
    for label,mutate in cases:
        changed=copy.deepcopy(value);mutate(changed)
        rejected.append(returned.rejects(lambda changed=changed:verify_document(path.parent,changed,commit),label))
    return dict(passed=True,negative_controls=len(rejected),rejected=rejected,native_executed=False)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for flag in ("self-test","signature-inputs","negative-controls"):parser.add_argument("--"+flag,action="store_true")
    for name in ("proof","pins","a-zip","b-zip","output"):parser.add_argument("--"+name,type=Path)
    parser.add_argument("--commit");args=parser.parse_args()
    if args.self_test: result=self_test()
    elif args.signature_inputs:
        require(all((args.pins,args.a_zip,args.b_zip,args.output,args.commit)),"two actual Portable inputs required")
        pins,packages=returned.inputs(args.pins,args.a_zip,args.b_zip);result=returned.signature_inputs(pins,packages,args.commit)
        args.output.parent.mkdir(parents=True,exist_ok=True)
        with args.output.open("x",encoding="utf-8",newline="\n") as stream:
            json.dump(result,stream,ensure_ascii=False,indent=2,allow_nan=False);stream.write("\n")
    else:
        require(args.proof and args.commit,"actual native readback arguments required")
        result=verify(args.proof,args.commit)
        if args.negative_controls:result["negative_controls"]=negative_controls(args.proof,args.commit)
    print(json.dumps(result,ensure_ascii=False,indent=2,allow_nan=False))


if __name__=="__main__":main()
