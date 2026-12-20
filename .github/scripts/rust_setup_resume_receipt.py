"""Independent readback of manual resume using an exclusively held ZIP object.

Uses the already signed N16/fonts15-17 from setup69d6383. No publisher key, network
access, PE execution, auto-update or production channel is provided here.
"""
import argparse
import copy
import json
from pathlib import Path
import re

import rust_setup_receipt as setup

common, contract, ROOT = setup.common, setup.contract, setup.ROOT
require, exact, digest = setup.require, setup.exact, setup.digest
UPSTREAM = dict(commit="69d6383245a256201604f4cf366a566170e8d400", run_id=50615684339,
                run_attempt=1, artifact_id=17361922633, artifact_bytes=122738610,
                artifact_sha256="fd8b5b815972b64df2447309402774f22fee9f6c69380a7a450654d03fdbb06f")
FIXTURE_ANCHOR = "473a6f5fddadccca77d7e7b5407bfb178ef27852513226361e002425f09b650b"
PRIOR_PROOF = dict(file="upstream-proof.json", bytes=208199,
                   sha256="b8ac4ce14d68ef5e500d25c7184f19cf12060e0eee8ad4485b7dc61a7c3d3082")
PINS = {
    "A": dict(commit="b256717b56b2148da06ae710f828b6b07e898fd0", sequence=16,
              portable_sha256="9b2afe5edcd9646883badfbb3876ed52fe16cdc0f8943824b96fe46123d0fe8f",
              run_id=50586012727, run_attempt=1),
    "B": dict(commit="8e0a05c98b56e9a619f29ed9d7d14486ffe1bd33", sequence=17,
              portable_sha256="c0b0b7853c541b1977c119bea8731684c376ba79eed0dd4f3c89a66f0ed471da",
              run_id=50612689036, run_attempt=1),
}
SOURCE_FILES = tuple(dict.fromkeys((*setup.SOURCE_FILES,
    ".github/scripts/rust_setup_resume_receipt.py", ".github/scripts/rust_setup_resume_trial.py",
    ".github/workflows/pianino-rust-setup-resume.yml")))
CLAIMS = dict(schema="pianino.rust-setup-resume.native.v1", passed=True,
    synthetic_profile=True, user_playlist_used=False, physical_input=False,
    physical_audio=False, inference=False, publisher_signature_verified=False,
    ordinary_channel_configured=False, production_download_channel=False,
    automatic_update=False, runtime_trust_override=False, release_accepted=False,
    resume_scope="same-living-wizard-owned-handle-explicit-retry",
    stop_discards_partial=True, adopts_orphan_stages=False,
    transport_fixture="literal-loopback-http-compile-time-test-only")
CASES = ("ordinary", "range", "restart", "bad-range", "identity", "deadline", "owner", "stop")
SUFFIXES = (".key", ".pnup4", ".sig", "")
PREFIX = 1 << 20
SUCCESS = ("range", "restart", "deadline")


def artifact(value):
    for key, expected in dict(id=UPSTREAM["artifact_id"],
        name=f"pianino-rust-setup-proof-{UPSTREAM['run_id']}-{UPSTREAM['run_attempt']}",
        size_in_bytes=UPSTREAM["artifact_bytes"], expired=False,
        digest="sha256:" + UPSTREAM["artifact_sha256"]).items():
        exact(value.get(key), expected, "fixed upstream artifact " + key)
    exact(value["workflow_run"]["id"], UPSTREAM["run_id"], "upstream run")
    exact(value["workflow_run"]["head_sha"], UPSTREAM["commit"], "upstream setup source")


def fixture(folder):
    info = common.parse_json(contract.bounded_file(folder / "fixture.json", 8192))
    exact(info["upstream"], UPSTREAM, "immutable successful setup input")
    artifact(common.parse_json(contract.bounded_file(folder / "artifact.json", 16384)))
    pins, packages = setup.inputs(folder / "pins.json", {s: folder / ("portable-" + s + ".zip") for s in "AB"})
    exact(pins, dict(schema="pianino.rust-setup.inputs.v1", slots=PINS), "fixed tested N16/fonts15-17 payloads")
    signatures = setup.signatures(folder / "signatures", pins, packages, UPSTREAM["commit"])
    exact(signatures["public"]["sha256"], FIXTURE_ANCHOR, "fixed pre-existing CI public key")
    exact(info["anchor"], signatures["public"]["sha256"], "compiled fixture anchor")
    exact(info["prior_proof"], PRIOR_PROOF, "fixed successful prior receipt")
    upstream = common.parse_json(contract.bounded_file(folder / "upstream-proof.json", common.MAX_SMALL))
    setup.flags(upstream)
    exact(upstream["setup_commit"], UPSTREAM["commit"], "prior proof source")
    exact(upstream["application_commits"], {s: PINS[s]["commit"] for s in "AB"}, "prior payload commits")
    exact(common.load_file(folder, info["prior_proof"], common.MAX_SMALL),
          (folder / "upstream-proof.json").read_bytes(), "prior proof bytes")
    return info, pins, packages, signatures


def prepare(source, metadata, output):
    require(not output.exists(), "fixture output must be new")
    value = common.parse_json(contract.bounded_file(metadata, 16384))
    artifact(value)
    prior = source / "proof"
    raw = contract.bounded_file(prior / "rust-setup-native.json", common.MAX_SMALL)
    exact((len(raw), digest(raw)), (PRIOR_PROOF["bytes"], PRIOR_PROOF["sha256"]), "fixed upstream proof bytes")
    receipt = common.parse_json(raw)
    setup.flags(receipt)
    exact(receipt["setup_commit"], UPSTREAM["commit"], "fixed successful setup source")
    pins = common.parse_json(common.load_file(prior, receipt["pins"], 8192))
    exact(pins, dict(schema="pianino.rust-setup.inputs.v1", slots=PINS), "fixed fixture pins")
    packages = {s: contract.inspect_portable(common.load_file(prior, receipt["inputs"][s], contract.MAX_ZIP),
                 PINS[s]["portable_sha256"], PINS[s]["commit"]) for s in "AB"}
    signed = setup.signatures(prior / "signatures", pins, packages, UPSTREAM["commit"])
    exact(signed["public"]["sha256"], FIXTURE_ANCHOR, "pre-existing signed fixture key")
    output.mkdir(parents=True)
    (output / "artifact.json").write_bytes(metadata.read_bytes())
    (output / "upstream-proof.json").write_bytes(raw)
    (output / "pins.json").write_bytes(common.load_file(prior, receipt["pins"], 8192))
    for slot in "AB":
        (output / ("portable-" + slot + ".zip")).write_bytes(packages[slot].raw)
    # Only referenced, bounded public evidence is copied, never an executable
    # or a private signing key from the previous artifact.
    destination = output / "signatures"
    destination.mkdir()
    (destination / "setup-signatures.json").write_bytes((prior / "signatures/setup-signatures.json").read_bytes())
    for row in [signed["public"], signed["input"],
                *(r[key] for r in signed["envelopes"] for key in ("manifest", "signature"))]:
        data = common.load_file(prior / "signatures", row, 16384)
        (destination / row["file"]).write_bytes(data)
    info = dict(schema="pianino.rust-setup-resume.fixture.v1", upstream=UPSTREAM,
                anchor=signed["public"]["sha256"],
                prior_proof=dict(file="upstream-proof.json", bytes=len(raw), sha256=digest(raw)))
    (output / "fixture.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
    fixture(output)
    return dict(prepared=True, internal_anchor=info["anchor"], publisher_key_used=False)


def flags(value):
    for key, expected in CLAIMS.items():
        exact(value.get(key), expected, "resume claim " + key)


def worker(row):
    common.pid(row["pid"])
    exact(row["before"], None, "owned worker alive before release/cancel")
    require(type(row["after"]) is int and 0 <= row["after"] < 2**32, "owned worker completion absent")
    exact(row["wait_timeout_ms"], 5000, "bounded retained-handle wait")
    require(type(row["wait_elapsed_ms"]) is int and 0 <= row["wait_elapsed_ms"] <= 5500, "unbounded owned completion")
    exact(row["reported_pid_after"], 0, "completed worker still reported running")


def response_range(status, content_range, length, offset, total, restart=False):
    require(type(length) is int and type(offset) is int and 0 < offset < total, "invalid observed offset")
    exact((status, content_range, length), (200, None, total) if restart else
          (206, f"bytes {offset}-{total - 1}/{total}", total - offset), "exact observed range response")


def requests(rows, outcomes, packages, signed, folder, port):
    require(type(rows) is list and len(rows) <= 64, "unbounded resume HTTP log")
    original = {}
    for slot in "AB":
        envelope = next(row for row in signed["envelopes"] if row["name"] == slot)
        original[slot] = {"": packages[slot].raw,
            ".key": common.load_file(folder / "fixtures/signatures", signed["public"], 384),
            ".pnup4": common.load_file(folder / "fixtures/signatures", envelope["manifest"], 1024),
            ".sig": common.load_file(folder / "fixtures/signatures", envelope["signature"], 384)}
    grouped = {name: [] for name in CASES}
    for index, row in enumerate(rows):
        exact(row["index"], index, "HTTP observation order")
        require(row["case"] in grouped and row["suffix"] in SUFFIXES, "unexpected resume request")
        name, suffix = row["case"], row["suffix"]
        exact(row["method"], "GET", "read-only transport")
        exact(row["path"], f"/{name}/portable.zip{suffix}", "direct observed path")
        require(type(row["attempt"]) is int and row["attempt"] in (1, 2), "unexpected automatic retry")
        offset = outcomes[name]["partial"]["bytes"] if row["attempt"] == 2 else 0
        exact(row["request_headers"], dict(authorization=None, proxy_authorization=None, cookie=None,
              accept_encoding="identity", host=f"127.0.0.1:{port}",
              range=f"bytes={offset}-" if offset and not suffix else None, if_range=None), "bounded explicit range and no ambient credentials")
        exact(row["content_encoding"], None, "identity-coded response")
        require(type(row["body_bytes"]) is int and 0 <= row["body_bytes"] <= len(packages["B"].raw), "unbounded response bytes")
        slot = "A" if name == "identity" and row["attempt"] == 2 else "B"
        raw = original[slot][suffix]
        if suffix:
            exact((row["status"], row["content_range"], row["content_length"], row["body_bytes"], row["body_sha256"]),
                  (200, None, len(raw), len(raw), digest(raw)), "fresh exact signed sidecar")
        elif row["attempt"] == 1:
            exact((row["status"], row["content_range"], row["content_length"]), (200, None, len(raw)), "first advertised signed ZIP")
            if name == "deadline":
                require(PREFIX <= offset + row["body_bytes"] <= PREFIX + 256, "bounded live deadline prefix")
                require(outcomes[name]["partial"]["bytes"] <= row["body_bytes"], "worker claims unsent prefix")
            else:
                exact(row["body_bytes"], PREFIX, "exact interrupted prefix")
            exact(row["body_sha256"], digest(raw[:row["body_bytes"]]), "actual signed-package prefix bytes")
        elif name == "bad-range":
            exact((row["status"], row["content_range"], row["content_length"]),
                  (206, f"bytes {offset + 1}-{len(raw) - 1}/{len(raw)}", len(raw) - offset), "observed wrong range")
            require(row["body_bytes"] <= 1, "range refusal fixture wrote excessive data")
            exact(row["body_sha256"], digest(b"x"[:row["body_bytes"]]), "wrong-range response bytes")
        else:
            response_range(row["status"], row["content_range"], row["content_length"], offset, len(raw), name == "restart")
            expected = raw if name == "restart" else raw[offset:]
            if name == "stop": expected = expected[:4096]
            exact((row["body_bytes"], row["body_sha256"]), (len(expected), digest(expected)), "actual resumed or restarted response bytes")
        grouped[name].append(row)
    for name, group in grouped.items():
        expected = [] if name == "ordinary" else [(1, suffix) for suffix in SUFFIXES]
        if name not in ("ordinary", "owner"):
            expected += [(2, suffix) for suffix in (SUFFIXES[:3] if name == "identity" else SUFFIXES)]
        exact([(r["attempt"], r["suffix"]) for r in group], expected, "signature-before-range/no-automatic-retry " + name)
        exact(outcomes[name]["requests"], len(group), "actual requests " + name)
    return grouped


def verify(path, commit):
    folder = path.parent
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    flags(value)
    exact(value["setup_commit"], common.identity(commit, 40), "resume source commit")
    require(not value.get("process_failures"), "native cleanup failed")
    info, pins, packages, signed = fixture(folder / "fixtures")
    exact(value["application_commits"], {slot: PINS[slot]["commit"] for slot in "AB"}, "fixed tested applications")
    exact([r["path"] for r in value["source_manifest"]], list(SOURCE_FILES), "complete resume source binding")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "frozen source path")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source " + row["path"])
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    build = common.parse_json(common.load_file(folder, value["compile"], 8192))
    exact(build, dict(schema="pianino.rust-setup-resume.compile.v1", setup_commit=commit,
        rustc="1.88.0", target="x86_64-pc-windows-msvc", ordinary_cfg=["current_setup"], ordinary_anchor=None,
        internal_cfg=["current_setup", "current_setup_test", "current_native_proof"], internal_anchor=info["anchor"],
        publisher_key_used=False, runtime_trust_override=False), "compile-time fixture authority only")
    helpers = {name: common.load_file(folder, value["helpers"][name], 16 << 20) for name in ("ordinary", "internal")}
    require(all(raw.startswith(b"MZ") for raw in helpers.values()) and helpers["ordinary"] != helpers["internal"], "distinct actual executables")
    for name in ("ordinary-policy", "internal-policy"):
        require("test result: ok. 3 passed; 0 failed; 0 ignored;" in common.load_file(folder, value["test_logs"][name], 65536).decode("utf-8-sig"), "actual header/range/URL tests")
    exact([row["case"] for row in value["outcomes"]], list(CASES), "eight bounded native scenarios")
    outcomes = {row["case"]: row for row in value["outcomes"]}
    ui_labels = ["ordinary"]
    for name in CASES[1:]:
        ui_labels.append(name + "-partial")
        ui_labels.append(name + ("-edited" if name == "owner" else "-plan" if name in SUCCESS else "-rejected"))
    exact([row["label"] for row in value["ui"]], ui_labels, "ordered native wizard observations")
    ui = {row["label"]: row for row in value["ui"]}
    inventory = {name: dict(bytes=len(raw), sha256=digest(raw)) for name, raw in common.fixture_files().items()}
    for name in CASES:
        row = outcomes[name]
        exact(row["profile_before"], inventory, "profile before " + name)
        exact(row["profile_after"], inventory, "profile after " + name)
        exact(row["root_before"], False, "network created installation")
        exact(row["root_after"], name == "range", "only separately confirmed plan installed")
        exact(row["stage_after"], [], "normal close/cancel cleaned owned stage")
        if name == "ordinary":
            exact(row["helper_exit_code"], 3, "ordinary helper trust guard")
            raw = common.load_file(folder, row["helper_stdout"], 2048)
            match = re.fullmatch(rb"PNDOWNLOAD1 ERROR ([0-9a-f]+)\n", raw)
            require(match is not None and "Доверенный издатель не задан" in bytes.fromhex(match[1].decode()).decode(), "ordinary helper failed for wrong reason")
            require("Доверенный издатель не задан" in common.load_file(folder, ui[name]["body"]).decode(), "ordinary UI trust refusal")
            continue
        partial = row["partial"]
        require(re.fullmatch(r"pianino-download-[0-9a-f]{32}", partial["directory"]), "owned partial directory")
        require(type(partial["bytes"]) is int and PREFIX <= partial["bytes"] <= PREFIX + (256 if name == "deadline" else 0), "actual retained positive prefix")
        exact(partial["button"], "Продолжить", "manual retry action")
        exact(partial["apply_enabled"], False, "partial exposed installation")
        exact(partial["worker_pid"], 0, "paused worker still alive")
        exact(partial["files"], ["portable.zip.key", "portable.zip.part", "portable.zip.pnup4", "portable.zip.sig"], "own incomplete envelope only")
        worker(row["first_worker"])
        if name == "deadline":
            require(type(row["first_elapsed_ms"]) is int and 11000 <= row["first_elapsed_ms"] <= 18000, "actual total deadline missing")
            require("Превышено общее время" in common.load_file(folder, ui[name + "-partial"]["body"]).decode(), "deadline was another refusal")
        if name != "owner":
            worker(row["second_worker"])
            require(row["first_worker"]["pid"] != row["second_worker"]["pid"], "retry did not use a new owned worker")
            if name in SUCCESS: exact(row["second_worker"]["after"], 0, "successful download worker exit")
            elif name != "stop": exact(row["second_worker"]["after"], 3, "rejected resume worker exit")
        if name != "deadline": exact(row["first_worker"]["after"], 3, "interrupted transfer exit")
        if name in SUCCESS:
            files = row["stage_files"]
            exact([r["path"] for r in files], ["portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig"], "complete reviewed stage")
            envelope = next(r for r in signed["envelopes"] if r["name"] == "B")
            expected = [packages["B"].raw, common.load_file(folder / "fixtures/signatures", signed["public"], 384),
                        common.load_file(folder / "fixtures/signatures", envelope["manifest"], 1024),
                        common.load_file(folder / "fixtures/signatures", envelope["signature"], 384)]
            for item, raw in zip(files, expected):
                exact((item["bytes"], item["sha256"]), (len(raw), digest(raw)), "exact resumed ZIP/sidecar bytes")
            exact(row["confirmation"], "accepted" if name == "range" else "cancelled", "separate native confirmation")
        if name == "owner":
            guards = row["owner_guard"]
            exact([g["operation"] for g in guards], ["write-open", "replace", "delete"], "exclusive object guards")
            exact({key: guards[0][key] for key in ("file", "proof_api", "desired_access", "share_mode", "creation_disposition", "winerror")},
                  dict(file="portable.zip.part", proof_api="CreateFileW", desired_access=0xC0000000,
                       share_mode=7, creation_disposition=3, winerror=32), "raw non-mutating write-open probe")
            for guard in guards:
                exact(guard["denied"], True, "foreign mutation was permitted")
                require(type(guard["winerror"]) is int and guard["winerror"] in (5, 32, 33), "unobserved Windows sharing refusal")
            before = common.load_file(folder, row["sentinel_before"], 1024)
            exact(before, b"Pianino resume owner guard: independent foreign file.\n", "exact independent sentinel")
            exact(common.load_file(folder, row["sentinel_after"], 1024), before, "foreign file preserved")
            exact(row["edit_discards_partial"], True, "field edit retained stale resume")
            require("Частичный файл удалён" in common.load_file(folder, ui["owner-edited"]["body"]).decode(), "stale paused description after edit")
        if name == "stop":
            exact(row["stop_clicked"], True, "explicit Stop missing")
            require("отмен" in common.load_file(folder, ui["stop-rejected"]["body"]).decode().lower(), "Stop did not cancel acquisition")
    port = value["fixture_port"]
    require(type(port) is int and 0 < port < 65536, "literal fixture port")
    rows = common.parse_json(common.load_file(folder, value["http_log"], 65536))
    requests(rows, outcomes, packages, signed, folder, port)
    for label, row in ui.items():
        common.pid(row["pid"])
        exact(row["class"], "PianinoNativeSetup1", "actual wizard class")
        require(row["label"] == label, "UI label binding")
        name = label.removesuffix("-partial").removesuffix("-plan").removesuffix("-rejected").removesuffix("-edited")
        exact(row["source"], f"http://127.0.0.1:{port}/{name}/portable.zip", "exact manually selected source")
        exact(row["root_exists"], False, "planning wrote installation")
        exact(row["apply_enabled"], label.endswith("-plan"), "reviewed plan only")
        exact(row["clicks"], 3 if label == "stop-rejected" else 2 if label.endswith(("-plan", "-rejected")) else 1,
              "explicit first action, retry and Stop clicks")
        body = common.load_file(folder, row["body"], 131400).decode()
        if label.endswith("-partial"):
            require(f"Сохранено {outcomes[name]['partial']['bytes']} из" in body and "Продолжить" in body, "visible partial state differs")
        if label.endswith("-plan"):
            require(PINS["B"]["commit"] in body and PINS["B"]["portable_sha256"] in body, "displayed E plan identity")
        if label.endswith("-rejected"):
            require("План не разрешён" in body, "failed resume exposed plan")
    exact([r["label"] for r in value["wizard_captures"]], ["range-partial", "range-plan"], "two real resume wizard captures")
    for image in value["wizard_captures"]:
        exact(image["pid"], ui[image["label"]]["pid"], "capture ownership")
        pixels = setup.native_png(common.load_file(folder, image, 8 << 20), image["width"], image["height"])
        exact({key: image[key] for key in pixels}, pixels, "actual captured raster")
    exact(value["captures"], [], "no unobserved app screenshots")


    # One downloaded and independently inspected archive reaches real PNREADY1
    # only after a separate native confirmation. Reconstruct its durable state.
    exact(len(value["trials"]), 1, "one actual downloaded launch")
    trial = value["trials"][0]
    exact((trial["label"], trial["slot"], trial["mode"], trial["terminal"]), ("resume-E", "B", "first", "Accepted"), "downloaded application route")
    process, helper = common.pid(trial["pid"]), common.pid(trial["helper_pid"])
    exact(common.pid(trial["manager_pid"]), ui["range-plan"]["pid"], "download plan and launch wizard ownership")
    require(len({process, helper, trial["manager_pid"]}) == 3, "manager/helper/application process identities overlap")
    exact((trial["helper_exit_code"], trial["child_exit_code"], trial["manager_exit_code"]), (0, 0, None), "real app/helper completion")
    exact(trial["image_sha256"], digest(packages["B"].files["Pianino_Studio.exe"]), "executed pinned application")
    states, raw_states = {}, {}
    exact([r["stage"] for r in value["states"]], ["resume-E-waiting", "resume-E-ready", "resume-E-finished"], "ordered durable checkpoints")
    for row in value["states"]:
        require(len({r["path"] for r in row["files"]}) == len(row["files"]), "duplicate durable file evidence")
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        raw_states[row["stage"]], states[row["stage"]] = files, setup.replay(files, PINS, packages)
    exact(set(states), {"resume-E-waiting", "resume-E-ready", "resume-E-finished"}, "actual durable checkpoints")
    waiting, ready, finished = [states["resume-E-" + n] for n in ("waiting", "ready", "finished")]
    require(waiting["active"] is None and ready["active"] is None and finished["active"] == "B", "application ready and close boundary violated")
    exact((finished["events"], finished["previous"], finished["pending"], finished["floor"]),
          ([("Initialize", "B")], None, None, PINS["B"]["sequence"]), "exact first-install durable selection")
    require("launch.pending" not in raw_states["resume-E-finished"], "completed download install retained a pending launch")
    attempt = waiting["trials"]["B"][-1]
    exact(attempt[1::2], (process, "Started"), "owned trial PID")
    frame = common.load_file(folder, trial["ready"], 160)
    common.ready_frame(frame, PINS["B"]["portable_sha256"], process, attempt[2])
    exact(ready["trials"]["B"][-1][1:], (process, attempt[2], "Ready"), "durable reply identity")
    lines = common.load_file(folder, trial["log"], 16384).decode("ascii").splitlines()
    exact(lines, [f"PNSETUP-COMMAND1 first {helper}", f"VERIFIED {PINS['B']['sequence']} {PINS['B']['commit']} {PINS['B']['portable_sha256']}",
                  f"STARTED {process}", frame.decode().rstrip("\n"), "ACCEPTED", "EXIT 0"], "actual downloaded app transcript")
    for row, library in zip(value["observations"], (False, True)):
        setup.observation(row, "B", process, library)
    exact(len(value["observations"]), 2, "home and explicit library observations")
    exact([r["step"] for r in value["observations"]], ["resume-E-home", "resume-E-library"], "observed application phases")
    exact(value["clean_exits"], [dict(label="resume-E", slot="B", pid=process, code=0)], "actual app clean close")
    fixture_files = common.fixture_files()
    for row in value["profile_inventories"]:
        require(len({r["path"] for r in row["files"]}) == len(row["files"]), "duplicate profile file evidence")
        exact({r["path"]: common.load_file(folder, r) for r in row["files"]}, fixture_files, "unchanged five-file synthetic profile")
    exact([r["stage"] for r in value["profile_inventories"]], ["initial", "resume-E", "final"], "profile evidence coverage")
    retained = value["retained"]
    exact([r["path"] for r in retained["files"]], sorted(common.payload_order(packages["B"].files, packages["B"].schema)),
          "downloaded exact versioned install")
    for row in retained["files"]:
        exact(common.load_file(folder, row, 128 << 20), packages["B"].files[row["path"]], "retained downloaded payload")
    identity = common.load_file(folder, retained["identity"], 131400)
    exact(common.load_file(folder, retained["launcher"], 16 << 20), helpers["internal"], "retained current source launcher")
    exact(identity, common.load_file(folder, retained["intent"], 131400), "completed setup identity")
    bound = setup.setup_identity(identity, info["anchor"], PINS["B"]["portable_sha256"], digest(helpers["internal"]))
    exact(raw_states["resume-E-finished"]["profile.identity"], bound, "selected profile remains bound")
    return dict(passed=True, setup_commit=commit, application_commits=value["application_commits"],
        upstream_setup_commit=UPSTREAM["commit"], native_resume_cases=len(CASES), actual_http_requests=len(rows),
        policy_tests=6, actual_ready_frames=1, native_pngs=2, owned_file_guards=3,
        explicit_continuation=True, explicit_confirmation=True, restart_200_exact_zip=True,
        cancellation_discards_partial=True, bounded_deadline=True, signature_before_range=True,
        ordinary_channel_configured=False, production_download_channel=False, release_accepted=False)


def self_test():
    controls = []
    for field in ("publisher_signature_verified", "ordinary_channel_configured", "production_download_channel",
                  "automatic_update", "runtime_trust_override", "release_accepted", "adopts_orphan_stages"):
        bad = dict(CLAIMS, **{field: True})
        controls.append(lambda bad=bad: flags(bad))
    good = dict(pid=12, before=None, after=0, wait_timeout_ms=5000, wait_elapsed_ms=0, reported_pid_after=0)
    worker(good)
    for key, invalid in (("pid", True), ("before", 0), ("after", None), ("after", True),
                         ("wait_timeout_ms", 10000), ("wait_elapsed_ms", 5501), ("reported_pid_after", 12)):
        bad = dict(good, **{key: invalid})
        controls.append(lambda bad=bad: worker(bad))
    response_range(206, "bytes 4-11/12", 8, 4, 12)
    response_range(200, None, 12, 4, 12, True)
    for status, header, length, offset in ((206,"bytes 5-11/12",8,4), (206,"bytes 4-11/13",8,4),
                                         (206,"bytes 4-11/12",9,4), (200,None,12,4), (206,"bytes 4-11/12",8,True)):
        controls.append(lambda status=status,header=header,length=length,offset=offset: response_range(status,header,length,offset,12))
    good = dict(id=UPSTREAM["artifact_id"], name=f"pianino-rust-setup-proof-{UPSTREAM['run_id']}-1",
        size_in_bytes=UPSTREAM["artifact_bytes"], expired=False, digest="sha256:"+UPSTREAM["artifact_sha256"],
        workflow_run=dict(id=UPSTREAM["run_id"], head_sha=UPSTREAM["commit"]))
    artifact(good)
    for key, invalid in (("expired", True), ("digest", "sha256:"+"0"*64), ("id", 1)):
        bad=copy.deepcopy(good);bad[key]=invalid
        controls.append(lambda bad=bad: artifact(bad))
    for index, run in enumerate(controls):
        try:run()
        except (ValueError, UnicodeError):pass
        else:raise AssertionError("false resume reader claim accepted: "+str(index))
    return dict(passed=True, negative_controls=len(controls), scope="bounded-reader-only-no-native-claim")


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test",action="store_true")
    parser.add_argument("--prepare",action="store_true")
    for name in ("source","metadata","output","proof"):parser.add_argument("--"+name,type=Path)
    parser.add_argument("--commit")
    args=parser.parse_args()
    if args.self_test:result=self_test()
    elif args.prepare:
        require(args.source and args.metadata and args.output,"fixture preparation paths missing")
        result=prepare(args.source,args.metadata,args.output)
    else:
        require(args.proof and args.commit,"actual proof/commit missing")
        result=verify(args.proof,args.commit)
    print(json.dumps(result,sort_keys=True))


if __name__=="__main__":main()
