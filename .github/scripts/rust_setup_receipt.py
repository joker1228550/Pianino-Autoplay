"""Independent readback for the native local setup and retained launcher.

Never installs or executes a PE. The ordinary kit has no configured publisher;
only a separate compile-time internal-test build can exercise signed fixtures.
"""
import argparse
from collections import Counter
import copy
import json
from pathlib import Path
import re
import struct
import sys
from types import SimpleNamespace
import zlib

import rust_candidate_receipt as common

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract

require, exact, digest = common.require, common.exact, common.digest
SOURCE_FILES = tuple(dict.fromkeys((
    ".github/scripts/rust_setup_receipt.py", ".github/scripts/rust_setup_trial.py",
    ".github/scripts/rust_setup_signatures.ps1", ".github/workflows/pianino-rust-setup.yml",
    "Release3187Package/rust_setup_inputs.json", "Release3187Upgrade/Current/SETUP_RU.md",
    "Release3187Upgrade/Current/setup.rs",
    *("Release3187Upgrade/Current/setup/" + name + ".rs" for name in ("model", "archive", "store", "ui", "tests", "download", "download_file", "download_http", "download_policy")),
    "rust/crates/neon/src/bundle/zip.rs", "rust/crates/neon/src/bundle/zip/tests.rs",
    "rust/crates/midi/src/deflate.rs", *common.SOURCE_FILES,
)))
TRIALS = (
    ("first-A", "main", "A", "first", "Accepted"),
    ("launcher-A", "main", "A", "launch-installed", "PreviouslyAccepted"),
    ("update-B", "main", "B", "install-first", "Accepted"),
    ("rollback-A", "main", "A", "launch-installed", "PreviouslyAccepted"),
    ("interrupted-A", "interrupted", "A", "first", "Interrupted"),
    ("retry-A", "interrupted", "A", "manual-retry", "Accepted"),
)
CLAIMS = dict(schema="pianino.rust-setup.native.v1", passed=True,
              synthetic_profile=True, profile_songs=1, user_playlist_used=False,
              physical_input=False, physical_audio=False, inference=False,
              publisher_signature_verified=False, outer_packages_signed=False,
              production_installer=False, release_accepted=False,
              application_ci_mode=True, ordinary_channel_configured=False)


def flags(value):
    for key, expected in CLAIMS.items():
        exact(value.get(key), expected, "setup claim " + key)


def terminated(row, interruption):
    for name in ("manager_exit_code", "helper_exit_code", "child_exit_code"):
        require(type(row.get(name)) is int and 0 <= row[name] < 2**32,
                "unobserved owned process exit: " + name)
    require(row["manager_exit_code"] != 0, "wizard was not interrupted")
    exact(set(interruption), {"label", "wait_timeout_ms", "before", "after"}, "interruption evidence fields")
    exact(interruption["label"], row["label"], "interrupted trial identity")
    require(type(interruption["wait_timeout_ms"]) is int and interruption["wait_timeout_ms"] == 5000,
            "owned process wait was not bounded")
    for phase in ("before", "after"):
        expected = []
        for role, pid_key in (("manager", "manager_pid"), ("helper", "helper_pid"), ("child", "pid")):
            expected.append(dict(role=role, pid=common.pid(row[pid_key]),
                exit_code=None if phase == "before" else row[role + "_exit_code"]))
        for item in interruption[phase]:
            require(type(item.get("pid")) is int, "unobserved interrupted process identity")
            if phase == "after":
                require(type(item.get("exit_code")) is int, "unobserved bounded process completion")
        exact(interruption[phase], expected, "same retained processes alive before and signalled after wizard kill")


def pins_value(value):
    exact(set(value), {"schema", "slots"}, "pin root fields")
    exact(value["schema"], "pianino.rust-setup.inputs.v1", "pin schema")
    exact(set(value["slots"]), {"A", "B"}, "two actual setup inputs")
    pins = value["slots"]
    for slot, row in pins.items():
        exact(set(row), {"commit", "portable_sha256", "run_id", "run_attempt", "sequence"}, "pin fields " + slot)
        common.identity(row["commit"], 40)
        common.identity(row["portable_sha256"])
        for key in ("run_id", "run_attempt", "sequence"):
            require(type(row[key]) is int and 0 < row[key] < 2**64, "invalid pin " + key)
    require(pins["A"]["sequence"] < pins["B"]["sequence"], "setup sequence does not increase")
    for key in ("commit", "portable_sha256", "run_id"):
        require(pins["A"][key] != pins["B"][key], "one app claimed as two inputs")
    return pins


def inputs(path, paths):
    value = common.parse_json(contract.bounded_file(path, 8192))
    pins = pins_value(value)
    packages = {}
    for slot in "AB":
        row = pins[slot]
        packages[slot] = contract.inspect_portable(contract.bounded_file(paths[slot]), row["portable_sha256"], row["commit"])
        exact(packages[slot].inventory_sha256, common.inventory(packages[slot].files), "Portable inventory " + slot)
    return value, packages


def signature_inputs(pins, packages, commit):
    common.identity(commit, 40)
    values = pins_value(pins)
    packets = []
    for slot in "AB":
        item = packages[slot]
        fields = ["PNUP4", "PianinoStudio.Rust", "windows-x86_64", "internal-test", "portable",
                  "3.18.7", "RSA3072-SHA256-PKCS1", "@ANCHOR@", str(values[slot]["sequence"]),
                  item.source_commit, str(len(item.raw)), item.sha256, item.inventory_sha256, ""]
        packets.append(dict(name=slot, fields=fields))
    return dict(schema="pianino.rust-setup.signature-inputs.v1", commit=commit, pins=pins, packets=packets)


def signatures(folder, pins, packages, commit):
    value = common.parse_json(contract.bounded_file(folder / "setup-signatures.json", 16384))
    for key, expected in dict(schema="pianino.rust-setup.signatures.v1", commit=commit,
                              publisher_key_used=False, private_key_exported=False,
                              outer_packages_signed=False, release_accepted=False).items():
        exact(value.get(key), expected, "signature " + key)
    public = common.load_file(folder, value["public"], 384)
    require(len(public) == 384 and value["public"]["file"] == "setup-public.bin", "test public key differs")
    anchor = digest(public)
    expected = signature_inputs(pins, packages, commit)
    exact(common.parse_json(common.load_file(folder, value["input"])), expected, "exact signing inputs")
    exact([r["name"] for r in value["envelopes"]], ["A", "B"], "signed setup scope")
    for row, packet in zip(value["envelopes"], expected["packets"]):
        payload = "\n".join(anchor if v == "@ANCHOR@" else v for v in packet["fields"]).encode("ascii")
        raw = common.load_file(folder, row["manifest"], 1024)
        exact(raw, payload, "original signed manifest")
        common.verify_rsa(public, raw, common.load_file(folder, row["signature"], 384))
    return value


def release_fields(slot, pins, packages):
    row, item = pins[slot], packages[slot]
    return [str(row["sequence"]), row["commit"], str(len(item.raw)), row["portable_sha256"], item.inventory_sha256]


def replay(files, pins, packages):
    """Read the existing PNUP4 ledgers without trusting controller conclusions."""
    require(re.fullmatch(rb"PNPROFILE1 [0-9a-f]{64}\n", files.get("profile.identity", b"")), "profile binding missing")
    trials, updates = {s: [] for s in "AB"}, []
    for name, raw in sorted(files.items()):
        if name in ("profile.identity", "deployment.enabled", "launch.pending"):
            continue
        trial = re.fullmatch(r"([0-9a-f]{64})\.([0-3])\.trial", name)
        update = re.fullmatch(r"deployment-([0-9]{8})\.record", name)
        if trial:
            package, index = trial.groups()
            slots = [s for s in "AB" if pins[s]["portable_sha256"] == package]
            require(len(slots) == 1, "unrecognized trial release")
            match = re.fullmatch(rb"PNTRIAL1 ([0-9a-f]{64}) ([0-3]) ([1-9][0-9]*) ([0-9a-f]{32}) (Started|Ready|EarlyExit)\n", raw)
            require(match is not None, "trial record malformed")
            p, i, pid, nonce, event = [v.decode("ascii") for v in match.groups()]
            require((p, i) == (package, index) and int(nonce, 16) > 0, "trial identity differs")
            common.pid(int(pid))
            trials[slots[0]].append((int(index), int(pid), nonce, event))
        elif update:
            index = int(update[1])
            parts = raw.decode("ascii").split()
            require(len(parts) == 8 and parts[:2] == ["PNDEPLOY1", str(index)], "deployment record malformed")
            slots = [s for s in "AB" if parts[3:] == release_fields(s, pins, packages)]
            require(len(slots) == 1 and raw == (" ".join(parts) + "\n").encode("ascii"), "deployment identity differs")
            updates.append((index, parts[2], slots[0]))
        else:
            raise ValueError("unknown state member " + name)
    routes = {}
    for slot, records in trials.items():
        require([r[0] for r in records] == list(range(len(records))), "trial record gap")
        accepted, nonces = False, set()
        for index, process, nonce, event in records:
            require(not accepted, "trial appended after Ready")
            if index % 2 == 0:
                require(event == "Started" and nonce not in nonces, "invalid trial start")
                nonces.add(nonce)
            else:
                require(records[index - 1][1:3] == (process, nonce) and event in ("Ready", "EarlyExit"), "crossed trial reply")
                accepted = event == "Ready"
        routes[slot] = "Accepted" if accepted else "Waiting" if len(records) % 2 else "Trial" if not records else "RetryManually" if len(records) == 2 else "Previous"
    active = pending = None
    history, seen, floor = [], set(), 0
    require((files.get("deployment.enabled") == files.get("deployment-00000000.record") and bool(updates))
            if "deployment.enabled" in files else not updates, "partial or unbound initialization")
    for expected, (index, action, slot) in enumerate(updates):
        require(index == expected, "deployment record gap")
        if action == "Initialize":
            require(index == 0 and active is None and routes[slot] == "Accepted", "unacknowledged initial installation")
            active, floor = slot, pins[slot]["sequence"]
            seen.add(slot)
        elif action == "Offer":
            require(active is not None and pending is None and slot not in seen and pins[slot]["sequence"] > floor, "invalid update offer")
            pending, floor = slot, pins[slot]["sequence"]
            seen.add(slot)
        elif action == "Activate":
            require(slot == pending and routes[slot] == "Accepted", "activation without actual Ready")
            history.append(active)
            active, pending = slot, None
        elif action == "Reject":
            require(slot == pending and routes[slot] == "Previous", "rejection without two exits")
            pending = None
        elif action == "Rollback":
            require(slot == active and pending is None and history, "invalid explicit rollback")
            active = history.pop()
            require(routes[active] == "Accepted", "unaccepted rollback destination")
        else:
            raise ValueError("unknown installation action")
    if "launch.pending" in files:
        frame = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", files["launch.pending"])
        require(frame is not None and int(frame[2], 16) > 0, "launch intent malformed")
        slots = [s for s in "AB" if pins[s]["portable_sha256"] == frame[1].decode("ascii")]
        require(len(slots) == 1, "unknown launch intent")
        if frame[3] == b"Trial":
            require(trials[slots[0]] and trials[slots[0]][-1][2] == frame[2].decode("ascii"), "launch nonce differs")
    return dict(active=active, previous=history[-1] if history else None, pending=pending, floor=floor,
                events=[(action, slot) for _, action, slot in updates], trials=trials, routes=routes)


def setup_identity(raw, anchor, first, launcher):
    parts = raw.decode("ascii").split("\n")
    require(len(parts) == 6 and parts[0] == "PNSETUP1" and parts[-1] == "", "setup marker format")
    exact((parts[1], parts[3], parts[4]), (anchor, first, launcher), "immutable setup identity")
    require(re.fullmatch(r"(?:[0-9a-f]{4}){1,32767}", parts[2]), "profile path encoding")
    profile = b"".join(int(parts[2][i:i + 4], 16).to_bytes(2, "little") for i in range(0, len(parts[2]), 4))
    text = profile.decode("utf-16-le")
    require(text.startswith("\\\\?\\") and "\0" not in text, "canonical profile path differs")
    return b"PNPROFILE1 " + digest(profile).encode("ascii") + b"\n"


def compiler(raw):
    lines = raw.decode("utf-8-sig").splitlines()
    require(lines and lines[0].split()[:2] == ["rustc", "1.88.0"] and "host: x86_64-pc-windows-msvc" in lines,
            "setup compiler must be pinned Rust 1.88.0 Windows MSVC")


def native_png(raw, width, height):
    require(raw.startswith(b"\x89PNG\r\n\x1a\n") and 640 <= width <= 1920 and 400 <= height <= 1080, "native setup PNG missing")
    at, kinds, compressed = 8, [], bytearray()
    while at < len(raw):
        require(at + 12 <= len(raw), "truncated PNG")
        length, = struct.unpack_from(">I", raw, at)
        require(at + length + 12 <= len(raw), "truncated PNG chunk")
        kind, body = raw[at + 4:at + 8], raw[at + 8:at + 8 + length]
        crc, = struct.unpack_from(">I", raw, at + 8 + length)
        require(zlib.crc32(kind + body) & 0xffffffff == crc, "PNG CRC differs")
        kinds.append(kind)
        if kind == b"IHDR": exact(struct.unpack(">IIBBBBB", body), (width, height, 8, 2, 0, 0, 0), "native PNG format")
        elif kind == b"IDAT": compressed.extend(body)
        elif kind == b"IEND": require(length == 0 and at + 12 == len(raw), "PNG trailing bytes")
        else: raise ValueError("unrecognized PNG chunk")
        at += length + 12
    require(kinds and kinds[0] == b"IHDR" and kinds[-1] == b"IEND" and kinds.count(b"IHDR") == kinds.count(b"IEND") == 1, "PNG structure differs")
    limit = height * (width * 3 + 1)
    decoder = zlib.decompressobj()
    data = decoder.decompress(compressed, limit + 1)
    require(len(data) == limit and decoder.eof and not decoder.unused_data and not decoder.unconsumed_tail, "PNG raster differs")
    colors = Counter()
    for row in range(height):
        scan = data[row * (width * 3 + 1):(row + 1) * (width * 3 + 1)]
        require(scan[0] == 0, "unexpected PNG filter")
        colors.update(zip(scan[1::3], scan[2::3], scan[3::3]))
    require(len(colors) >= 16 and colors.most_common(1)[0][1] < width * height * .97, "blank native wizard image")
    return dict(width=width, height=height, colors=len(colors))


def observation(row, slot, process, library):
    expected = dict(slot=slot, pid=process, home=1, notes=0, frame=0, audio=0,
                    library_open=int(library), library_count=1 if library else -1,
                    library_rows=1 if library else -1, library_marked=1 if library else -1,
                    library_current=0 if library else -1, binding_error=0,
                    bindings=[117, 115, 114], client=[960, 600])
    exact({k: row[k] for k in expected}, expected, "real stopped application observation")


def verify(path, commit):
    folder = path.parent
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    flags(value)
    exact(value["setup_commit"], common.identity(commit, 40), "setup source identity")
    require(not value.get("process_failures"), "native cleanup failed")
    pin_document = common.parse_json(common.load_file(folder, value["pins"], 8192))
    pins = pins_value(pin_document)
    exact(value["application_commits"], {s: pins[s]["commit"] for s in "AB"}, "app sources separated from setup source")
    packages = {s: contract.inspect_portable(common.load_file(folder, value["inputs"][s], contract.MAX_ZIP),
                 pins[s]["portable_sha256"], pins[s]["commit"]) for s in "AB"}
    signed = signatures(folder / "signatures", pin_document, packages, commit)
    anchor = signed["public"]["sha256"]
    exact([r["path"] for r in value["source_manifest"]], list(SOURCE_FILES), "transitive setup source coverage")
    for row in value["source_manifest"]:
        require(row["file"] == "source/" + row["path"], "rebound source path")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "source " + row["path"])
    exact(common.parse_json((folder / "source/Release3187Package/rust_setup_inputs.json").read_bytes()), pin_document, "frozen setup pins")
    compiler(common.load_file(folder, value["compiler"], 16384))
    helpers = {name: common.load_file(folder, value["helpers"][name], 16 << 20) for name in ("ordinary", "internal")}
    require(all(raw.startswith(b"MZ") for raw in helpers.values()) and helpers["ordinary"] != helpers["internal"], "distinct native setup executables required")
    build = common.parse_json(common.load_file(folder, value["compile"], 8192))
    exact(build, dict(schema="pianino.rust-setup.compile.v1", setup_commit=commit, rustc="1.88.0",
                     target="x86_64-pc-windows-msvc", ordinary_cfg=["current_setup"], ordinary_anchor=None,
                     internal_cfg=["current_setup", "current_setup_test", "current_native_proof"],
                     internal_anchor=anchor, publisher_key_used=False), "native compile contract")
    for name, count, ignored in (("current", 19, 1), ("model", 4, 0), ("archive", 3, 0), ("job", 1, 0), ("publication", 1, 0), ("paths", 1, 0)):
        raw = common.load_file(folder, value["test_logs"][name], 65536).decode("utf-8-sig")
        require(f"test result: ok. {count} passed; 0 failed; {ignored} ignored;" in raw, "real helper test log " + name)
    states, raw_states = {}, {}
    for row in value["states"]:
        require(row["stage"] not in states, "duplicate state snapshot")
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        require(len(files) == len(row["files"]), "duplicate state member")
        states[row["stage"]], raw_states[row["stage"]] = replay(files, pins, packages), files
    expected_stages = {label + ending for label, _, _, _, _ in TRIALS for ending in ("-waiting", "-finished")}
    expected_stages.update(label + "-ready" for label, _, _, _, terminal in TRIALS if terminal == "Accepted")
    expected_stages.update(("interrupted-recovered", "rollback-cancelled", "after-rollback", "main-final", "interrupted-final"))
    exact(set(states), expected_stages, "exact durable coverage")
    stage_roots = {label + ending: root for label, root, _, _, _ in TRIALS
                   for ending in ("-waiting", "-ready", "-finished")}
    stage_roots.update({"interrupted-recovered": "interrupted", "interrupted-final": "interrupted",
                       "rollback-cancelled": "main", "after-rollback": "main", "main-final": "main"})
    for stage, files in raw_states.items():
        final = raw_states[stage_roots[stage] + "-final"]
        for name, raw in files.items():
            if name != "launch.pending":
                exact(raw, final.get(name), "immutable record changed or disappeared: " + stage + "/" + name)
    for name, expected, active, floor in (("main-final", [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B")], "A", pins["B"]["sequence"]),
                                        ("interrupted-final", [("Initialize", "A")], "A", pins["A"]["sequence"])):
        state = states[name]
        exact((state["events"], state["active"], state["previous"], state["pending"], state["floor"]),
              (expected, active, None, None, floor), "final retained selection " + name)
        require("launch.pending" not in raw_states[name], "owned launch still pending")
    for root in ("main", "interrupted"):
        data = value["roots"][root]
        raw = common.load_file(folder, data["intent"], 131400)
        exact(raw, common.load_file(folder, data["identity"], 131400), "immutable root commit")
        binding = setup_identity(raw, anchor, pins["A"]["portable_sha256"], digest(helpers["internal"]))
        exact(raw_states[root + "-final"]["profile.identity"], binding, "journal bound to selected profile")
        exact(common.load_file(folder, data["launcher"], 16 << 20), helpers["internal"], "retained launcher bytes")
        wanted = "AB" if root == "main" else "A"
        exact(set(data["releases"]), set(wanted), "retained real releases")
        exact(set(data["retained_packages"]), set(wanted), "retained signed transports")
        for slot in wanted:
            rows = data["releases"][slot]
            exact([r["path"] for r in rows], sorted(common.PAYLOAD_ORDER), "retained eight-file inventory")
            for row in rows:
                exact(common.load_file(folder, row, 128 << 20), packages[slot].files[row["path"]], "retained payload " + slot + "/" + row["path"])
            retained = data["retained_packages"][slot]
            exact([r["path"] for r in retained], ["portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig"], "complete retained envelope")
            envelope = next(row for row in signed["envelopes"] if row["name"] == slot)
            expected = [packages[slot].raw, common.load_file(folder / "signatures", signed["public"], 384),
                        common.load_file(folder / "signatures", envelope["manifest"], 1024),
                        common.load_file(folder / "signatures", envelope["signature"], 384)]
            for row, raw in zip(retained, expected):
                exact(common.load_file(folder, row, contract.MAX_ZIP), raw, "actual retained transport/sidecar " + row["path"])
        modes, raw_logs = Counter(), []
        expected_modes = ({"first": 1, "install-init": 1, "launch-installed": 2, "offer-installed": 1,
                           "install-first": 1, "rollback-installed": 1} if root == "main" else
                          {"first": 1, "recover": 1, "manual-retry": 1, "install-init": 1})
        for row in data["logs"]:
            match = re.fullmatch(r"([0-9]{8})-([a-z-]+)\.log", row["path"])
            require(match is not None, "unexpected helper log path")
            mode = match[2]
            raw = common.load_file(folder, row, 16384)
            lines = raw.decode("ascii").splitlines()
            require(lines and re.fullmatch(r"PNSETUP-COMMAND1 " + re.escape(mode) + r" [1-9][0-9]*", lines[0]), "helper log identity")
            require(int(match[1]) == modes[mode], "helper log sequence gap")
            modes[mode] += 1
            raw_logs.append(raw)
            verified = lambda slot: f"VERIFIED {pins[slot]['sequence']} {pins[slot]['commit']} {pins[slot]['portable_sha256']}"
            installed = lambda floor, pending="-": f"INSTALLED {pins['A']['portable_sha256']} {pins['A']['sequence']} {floor} - {pending}"
            if mode == "install-init":
                exact(lines[1:], [verified("A"), "INITIALIZATION READY " + pins["A"]["portable_sha256"], installed(pins["A"]["sequence"])], "actual initialization helper")
            elif mode == "offer-installed":
                exact(lines[1:], [verified("A"), verified("B"), installed(pins["B"]["sequence"], pins["B"]["portable_sha256"])], "actual offer helper")
            elif mode == "rollback-installed":
                exact(lines[1:], [verified("A"), verified("B"), installed(pins["B"]["sequence"])], "actual rollback helper")
            elif mode == "recover":
                exact(lines[1:], [verified("A"), "RetryManually"], "actual abandoned Job recovery helper")
        exact(dict(modes), expected_modes, "complete native helper log coverage")
        for row in value["trials"]:
            if row["root"] == root:
                require(common.load_file(folder, row["log"], 16384) in raw_logs, "trial transcript absent from actual root logs")
    require(len({files["profile.identity"] for files in raw_states.values()}) == 1, "profile rebound between roots")
    exact([(r["label"], r["root"], r["slot"], r["mode"], r["terminal"]) for r in value["trials"]], list(TRIALS), "actual setup launch sequence")
    trial_rows = {r["label"]: r for r in value["trials"]}
    nonces = set()
    for row in value["trials"]:
        label, slot = row["label"], row["slot"]
        process, helper = common.pid(row["pid"]), common.pid(row["helper_pid"])
        common.pid(row["manager_pid"])
        for name in ("helper_exit_code", "child_exit_code"):
            require(type(row.get(name)) is int and 0 <= row[name] < 2**32, "missing exact Windows process exit code")
        exact(row["image_sha256"], digest(packages[slot].files["Pianino_Studio.exe"]), "actual launched app bytes")
        raw = common.load_file(folder, row["log"], 16384)
        lines = raw.decode("ascii").splitlines()
        exact(lines[0], f"PNSETUP-COMMAND1 {row['mode']} {helper}", "actual managed helper")
        exact(lines[1], f"VERIFIED {pins[slot]['sequence']} {pins[slot]['commit']} {pins[slot]['portable_sha256']}", "pinned inner Portable")
        start = 3 if row["terminal"] == "PreviouslyAccepted" else 2
        exact(lines[start], f"STARTED {process}", "owned application PID")
        waiting, finished = states[label + "-waiting"], states[label + "-finished"]
        if row["terminal"] == "Accepted":
            records = waiting["trials"][slot]
            require(records and records[-1][1] == process and records[-1][3] == "Started", "unobserved pending launch")
            nonce = records[-1][2]
            require(nonce not in nonces, "reused process challenge")
            nonces.add(nonce)
            actual = common.load_file(folder, row["ready"], 160)
            common.ready_frame(actual, pins[slot]["portable_sha256"], process, nonce)
            exact(lines[start + 1:], [actual.decode("ascii").rstrip("\n"), "ACCEPTED", "EXIT 0"], "actual helper Ready/exit bytes")
            ready = states[label + "-ready"]
            exact(ready["trials"][slot][-1][1:], (process, nonce, "Ready"), "durable reply matches actual frame")
            if label == "update-B":
                exact((waiting["active"], waiting["pending"]), ("A", "B"), "old version retained until actual Ready")
                exact(ready["active"], "B", "accepted update activation")
            else:
                require(waiting["active"] is None and ready["active"] is None, "first install committed before app closed")
            exact(finished["active"], slot, "completed accepted version")
        elif row["terminal"] == "PreviouslyAccepted":
            exact(lines[start + 1:], ["EXIT 0"], "ordinary launcher must not forge a Ready")
            exact((waiting["active"], finished["active"]), (slot, slot), "ordinary retained choice")
        else:
            exact(lines[start + 1:], [], "interrupted wizard cannot emit Ready")
            terminated(row, value["interruption"])
            require(finished["active"] is None and finished["routes"][slot] == "Waiting", "crash invented an accepted first install")
            exact(waiting["trials"][slot][-1][1::2], (process, "Started"), "interrupted actual PID")
            exact(raw_states[label + "-finished"], raw_states[label + "-waiting"], "Job closure changed an unacknowledged trial")
        if row["terminal"] != "Interrupted":
            exact((row["helper_exit_code"], row["child_exit_code"]), (0, 0), "native helper/application completion")
            exact(row["manager_exit_code"], None, "wizard remains available after action")
    recovery = states["interrupted-recovered"]
    exact((recovery["active"], recovery["routes"]["A"]), (None, "RetryManually"), "explicit abandoned Job recovery")
    require("launch.pending" not in raw_states["interrupted-recovered"], "recovery retained stale intent")
    interrupted = states["interrupted-A-waiting"]["trials"]["A"][-1]
    exact(recovery["trials"]["A"][-1][1:], (interrupted[1], interrupted[2], "EarlyExit"), "recovery closed the exact abandoned attempt")
    exact(value["clean_exits"], [dict(label=label, slot=slot, pid=trial_rows[label]["pid"], code=0)
          for label, _, slot, _, terminal in TRIALS if terminal != "Interrupted"], "five observed clean application closes")
    expected_observations = [(label + "-" + part, label, slot, part == "library")
                             for label, _, slot, _, terminal in TRIALS
                             for part in (["home"] if terminal == "Interrupted" else ["home", "library"])]
    exact(len(value["observations"]), len(expected_observations), "owned window observation coverage")
    for row, (step, label, slot, library) in zip(value["observations"], expected_observations):
        exact(row["step"], step, "observed phase")
        observation(row, slot, trial_rows[label]["pid"], library)
    expected_profiles = ["initial"] + [r[0] for r in TRIALS] + ["final"]
    exact([r["stage"] for r in value["profile_inventories"]], expected_profiles, "profile readback coverage")
    fixture = common.fixture_files()
    for snapshot in value["profile_inventories"]:
        files = {row["path"]: common.load_file(folder, row) for row in snapshot["files"]}
        exact(files, fixture, "unchanged selected profile " + snapshot["stage"])
    ui = {row["label"]: row for row in value["ui"]}
    exact(set(ui), {"ordinary-refused", "initial-plan", "confirmation-cancelled", "edited-plan-invalidated", "update-plan", "rollback-cancelled", "after-rollback", "interrupted-recovery", "retry-plan"}, "native wizard page coverage")
    for row in ui.values():
        common.pid(row["pid"])
        exact(row["class"], "PianinoNativeSetup1", "real wizard class")
        body = common.load_file(folder, row["body"], 131400).decode("utf-8")
        require(bool(body.strip()), "wizard page is empty")
    ordinary = ui["ordinary-refused"]
    require("Доверенный издатель не задан" in common.load_file(folder, ordinary["body"]).decode("utf-8")
            and ordinary["apply_enabled"] is False and ordinary["root_exists"] is False, "ordinary setup accepted a test authority")
    for label in ("initial-plan", "confirmation-cancelled", "edited-plan-invalidated"):
        require(ui[label]["root_exists"] is False, "inspection or cancelled confirmation wrote an installation")
    require(ui["initial-plan"]["apply_enabled"] is True and ui["edited-plan-invalidated"]["apply_enabled"] is False,
            "edited fields retained an executable stale plan")
    for label, slot in (("initial-plan", "A"), ("update-plan", "B"), ("retry-plan", "A")):
        body = common.load_file(folder, ui[label]["body"]).decode("utf-8")
        require(pins[slot]["commit"] in body and pins[slot]["portable_sha256"] in body, "displayed plan identity differs")
    exact(states["after-rollback"]["active"], "A", "confirmed rollback selection")
    exact(states["rollback-cancelled"]["active"], "B", "cancelled rollback retained current version")
    exact(raw_states["rollback-cancelled"], raw_states["update-B-finished"], "cancelled rollback preserves every durable byte")
    for image in value["wizard_captures"]:
        require(image["label"] in ui and image["pid"] == ui[image["label"]]["pid"], "wizard capture owner differs")
        pixels = native_png(common.load_file(folder, image, 8 << 20), image["width"], image["height"])
        exact({k: image[k] for k in pixels}, pixels, "actual wizard raster")
    exact([r["label"] for r in value["wizard_captures"]], ["ordinary-refused", "initial-plan"], "two actual wizard frames")
    exact(len(value["captures"]), 1, "actual updated app frame")
    image = value["captures"][0]
    require(image["pid"] == trial_rows["update-B"]["pid"] and image["capture"] == "PrintWindow-owned-client", "app capture owner differs")
    pixels = common.png(common.load_file(folder, image, 8 << 20), image["width"], image["height"], "library-selected-one")
    exact({k: image[k] for k in pixels}, pixels, "real updated app scene")
    return dict(passed=True, setup_commit=commit, application_commits=value["application_commits"],
                native_launches=6, native_helper_commands=11, actual_ready_frames=3, durable_snapshots=len(states),
                profile_snapshots=len(expected_profiles), native_pngs=3, tests=29,
                local_wizard=True, retained_launcher=True, explicit_confirmation=True,
                owned_wizard_crash_recovered=True, rollback_preserves_high_water=True,
                ordinary_channel_configured=False, publisher_trust=False, release_accepted=False)


def self_test():
    pins = {s: dict(sequence=i, commit=s.lower()*40, portable_sha256=s.lower()*64,
                    run_id=i, run_attempt=1) for i, s in enumerate("AB", 1)}
    packages = {s: SimpleNamespace(raw=b"fixture-only", inventory_sha256="f"*64) for s in "AB"}
    files = {"profile.identity": b"PNPROFILE1 " + b"f"*64 + b"\n"}
    for i, slot in enumerate("AB", 1):
        for index, event in enumerate(("Started", "Ready")):
            package = pins[slot]["portable_sha256"]
            files[f"{package}.{index}.trial"] = f"PNTRIAL1 {package} {index} {i} {i:032x} {event}\n".encode()
    for i, (action, slot) in enumerate((("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B"))):
        files[f"deployment-{i:08}.record"] = (f"PNDEPLOY1 {i} {action} " + " ".join(release_fields(slot, pins, packages)) + "\n").encode()
    files["deployment.enabled"] = files["deployment-00000000.record"]
    exact((replay(files, pins, packages)["active"], replay(files, pins, packages)["floor"]), ("A", 2), "valid bounded rollback fixture")
    controls = []
    for name, before, after in (("deployment-00000002.record", b"Activate", b"ResetFloor"),
                                (pins["B"]["portable_sha256"] + ".1.trial", b"Ready", b"EarlyExit"),
                                (pins["B"]["portable_sha256"] + ".1.trial", b" 2 000000", b" 99 000000")):
        bad = dict(files); bad[name] = bad[name].replace(before, after)
        controls.append(lambda bad=bad: replay(bad, pins, packages))
    bad = dict(files); del bad["deployment-00000001.record"]
    controls.append(lambda: replay(bad, pins, packages))
    for field in ("ordinary_channel_configured", "publisher_signature_verified", "production_installer"):
        changed = dict(CLAIMS, **{field: True})
        controls.append(lambda changed=changed: flags(changed))
    controls.append(lambda: compiler(b"rustc 1.88.1\nhost: x86_64-pc-windows-msvc\n"))
    controls.append(lambda: compiler(b"rustc 1.88.0\nhost: x86_64-unknown-linux-gnu\n"))
    interrupted = dict(label="interrupted-A", manager_pid=1, helper_pid=2, pid=3,
                       manager_exit_code=1, helper_exit_code=0, child_exit_code=0)
    lifecycle = dict(label="interrupted-A", wait_timeout_ms=5000,
        before=[dict(role=role, pid=i, exit_code=None) for i, role in enumerate(("manager", "helper", "child"), 1)],
        after=[dict(role=role, pid=i, exit_code=1 if role == "manager" else 0)
               for i, role in enumerate(("manager", "helper", "child"), 1)])
    terminated(interrupted, lifecycle)
    for field, invalid in (("manager_exit_code", True), ("helper_exit_code", None), ("child_exit_code", "0"),
                           ("manager_exit_code", 0)):
        changed = dict(interrupted, **{field: invalid})
        controls.append(lambda changed=changed: terminated(changed, lifecycle))
    for phase, field, invalid in (("before", "exit_code", 0), ("after", "pid", 99), ("after", "exit_code", False)):
        changed = copy.deepcopy(lifecycle); changed[phase][-1][field] = invalid
        controls.append(lambda changed=changed: terminated(interrupted, changed))
    for index, run in enumerate(controls):
        try: run()
        except (ValueError, UnicodeError): pass
        else: raise AssertionError("false setup claim accepted: " + str(index))
    return dict(passed=True, negative_controls=len(controls), scope="bounded-reader-only-no-native-claim")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--signature-inputs", action="store_true")
    for name in ("pins", "a-zip", "b-zip", "output", "proof"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.self_test:
        result = self_test()
    elif args.signature_inputs:
        require(args.pins and args.a_zip and args.b_zip and args.output, "signature input paths missing")
        pins, packages = inputs(args.pins, {"A": args.a_zip, "B": args.b_zip})
        value = signature_inputs(pins, packages, args.commit)
        with args.output.open("xb") as stream:
            stream.write((json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode())
        return
    else:
        require(args.proof is not None, "readback proof missing")
        result = verify(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
