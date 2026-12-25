"""Independent bounded readback of a prepared Setup return, A -> B -> A.

The native controller uses two published bridge-capable Portable artifacts and
one explicit Restart. No input pin is synthesized here. Native page abandonment
before Grant remains a separate unproved timing case; ordinary dirty-dialog
Cancel has its own strict native proof. This reader never starts a PE, installs,
or accesses a user profile. The existing internal-test signer is reused.
"""
import argparse
from collections import Counter
import copy
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import sys
import tempfile
from types import SimpleNamespace

import rust_candidate_receipt as common
import rust_owner_handoff_receipt as handoff
import rust_setup_receipt as setup

ROOT, contract = common.ROOT, setup.contract
require, exact, digest = common.require, common.exact, common.digest
PIN_SOURCE = "Release3187Package/rust_owner_return_inputs.json"
PIN_SCHEMA = "pianino.rust-owner.return.inputs.v1"
SCHEMA = "pianino.rust-owner.return.native.v1"
OPEN_ITEMS = ["native Updates page abandonment after Begin and before ReturnGranted",
              "ordinary Studio unsaved-document Close/Cancel (separate native proof)"]
CLAIMS = dict(schema=SCHEMA, passed=True, synthetic_profile=True, profile_files=9,
    application_ci_mode=True, physical_input=False, physical_audio=False,
    inference=False, network_update_exercised=False, publisher_key_used=False,
    outer_packages_signed=False, production_installer=False, release_accepted=False,
    prepared_return_exercised=True, page_abandon_exercised=False, page_abandon_native=False,
    ordinary_dirty_close_cancel=False, full_owner_acceptance=False)
# These cancellation-route checkpoint tuples are also imported by the ordinary
# dirty-dialog proof. Keep that route's exact Cancel coverage unchanged.
STATE_STAGES = ("A-first-waiting", "A-first-ready", "A-accepted", "B-planned",
    "A-owned-waiting", "A-return-cancelled", "B-first-waiting", "B-first-ready",
    "B-accepted", "rolled-back", "rollback-waiting", "rollback-finished", "final")
PROFILE_STAGES = ("initial", "A-accepted", "B-planned", "prepared", "cancelled",
    "before-restart", "B-first-waiting", "B-first-ready", "B-accepted",
    "rolled-back", "rollback-finished", "final")
STORAGE_STAGES = ("A-accepted", "B-planned", "prepared", "cancelled", "before-restart",
    "B-first-waiting", "B-accepted", "rollback-finished")
RETURN_STATE_STAGES = tuple("A-before-return" if s == "A-return-cancelled" else s for s in STATE_STAGES)
RETURN_PROFILE_STAGES = tuple(s for s in PROFILE_STAGES if s != "cancelled")
RETURN_STORAGE_STAGES = tuple(s for s in STORAGE_STAGES if s != "cancelled")
ROLES = ("setup", "first_helper", "first_studio", "helper", "studio",
    "update_helper", "update_studio", "rollback_helper", "rollback_studio")
LOG_NAMES = ("00000000-first.log", "00000000-install-first.log", "00000000-install-init.log",
    "00000000-launch-installed.log", "00000000-offer-installed.log",
    "00000000-rollback-installed.log", "00000001-launch-installed.log")
TRACE_NAMES = ("00000000-launch-installed.pnowner", "00000001-launch-installed.pnowner")
FRAME_SPECS = (("owner-return-plan-B.png", "B-planned", "setup"),
    ("owner-return-prepared.png", "prepared", "updates"),
    ("owner-return-B-library.png", "B-first-ready", "studio"),
    ("owner-return-rollback-A.png", "rollback-library", "studio"))
PANEL_VALUES = dict(handoff.PANEL_VALUES, **{"11": 6})


def sources():
    inherited = (name for name in setup.SOURCE_FILES
        if not name.startswith(".github/workflows/") and name not in (
            "Release3187Package/rust_setup_inputs.json", "Release3187Package/rust_inputs.json"))
    application = sorted(p.relative_to(ROOT).as_posix() for p in (ROOT / "rust/crates").rglob("*.rs"))
    return tuple(dict.fromkeys((
        ".github/scripts/rust_owner_return_trial.py", ".github/scripts/rust_owner_return_receipt.py",
        ".github/workflows/pianino-rust-owner-return.yml",
        ".github/scripts/rust_owner_handoff_trial.py", ".github/scripts/rust_owner_handoff_receipt.py",
        PIN_SOURCE, *inherited, *application,
        *("rust/baseline/tools/" + name for name in (
            "accessibility_window.py", "accessibility_receipt.py", "accessibility_fixture.py",
            "accessibility_client.ps1", "accessibility_client.cs", "browser_window.py",
            "browser_receipt.py", "browser_lifecycle.py", "desktop_settings_window.py",
            "desktop_settings_receipt.py", "midi_output_receipt.py", "appearance_receipt.py",
            "draft_transfer_inputs.py", "update_settings_receipt.py", "update_settings_window.py",
            "webview2_loader.py")),
    )))


def flags(value):
    for name, expected in CLAIMS.items():
        require(type(value.get(name)) is type(expected), "prepared-return scope type " + name)
        exact(value.get(name), expected, "prepared-return scope " + name)
    exact(value.get("open_items"), OPEN_ITEMS, "cancellation routes remain explicitly separate")
    require("abandon" not in value and "cancel_trace" not in value,
            "happy return cannot inherit page-cancellation evidence")


def pins_value(value):
    exact(set(value), {"schema", "slots"}, "prepared-return input fields")
    exact(value["schema"], PIN_SCHEMA, "prepared-return pin schema")
    exact(set(value["slots"]), {"A", "B"}, "two real Portable slots")
    pins = value["slots"]
    for slot, row in pins.items():
        exact(set(row), {"commit", "portable_sha256", "run_id", "run_attempt", "sequence"}, "pin identity fields")
        common.identity(row["commit"], 40); common.identity(row["portable_sha256"])
        for name in ("run_id", "run_attempt", "sequence"):
            require(type(row[name]) is int and 0 < row[name] < 2**64, "invalid pin " + slot + "/" + name)
    require(pins["A"]["sequence"] < pins["B"]["sequence"], "offer sequence must increase")
    for name in ("commit", "portable_sha256", "run_id"):
        require(pins["A"][name] != pins["B"][name], "one release cannot fill both slots: " + name)
    return pins


def inputs(path, a_zip, b_zip):
    value = common.parse_json(contract.bounded_file(path, 8192))
    # This source pin is deliberately absent until two actual bridge Portables
    # have been built and independently accepted by their native workflows.
    published = common.parse_json(contract.bounded_file(ROOT / PIN_SOURCE, 8192))
    exact(value, published, "published prepared-return inputs")
    pins, packages = pins_value(value), {}
    for slot, path in (("A", a_zip), ("B", b_zip)):
        row = pins[slot]
        item = contract.inspect_portable(contract.bounded_file(path), row["portable_sha256"], row["commit"])
        exact(item.schema, common.CURRENT_SCHEMA, "exact fifteen-file bridge Portable " + slot)
        exact(item.inventory_sha256, common.inventory(item.files, item.schema), "exact inventory " + slot)
        packages[slot] = item
    return value, packages


def signature_inputs(pins, packages, commit):
    rows = pins_value(pins)
    common.identity(commit, 40)
    packets = []
    for slot in "AB":
        item, pin = packages[slot], rows[slot]
        exact((item.source_commit, item.sha256, item.schema),
              (pin["commit"], pin["portable_sha256"], common.CURRENT_SCHEMA), "signing exact published bytes")
        packets.append(dict(name=slot, fields=["PNUP4", "PianinoStudio.Rust", "windows-x86_64",
            "internal-test", "portable", "3.18.7", "RSA3072-SHA256-PKCS1", "@ANCHOR@",
            str(pin["sequence"]), pin["commit"], str(len(item.raw)), item.sha256, item.inventory_sha256, ""]))
    # Existing rust_setup_signatures.ps1 consumes this exact established format.
    return dict(schema="pianino.rust-setup.signature-inputs.v1", commit=commit, pins=pins, packets=packets)


def signatures(folder, pins, packages, commit):
    value = common.parse_json(contract.bounded_file(folder / "setup-signatures.json", 16384))
    for name, expected in dict(schema="pianino.rust-setup.signatures.v1", commit=commit,
        publisher_key_used=False, private_key_exported=False, outer_packages_signed=False, release_accepted=False).items():
        exact(value.get(name), expected, "internal signature scope " + name)
    public = common.load_file(folder, value["public"], 384)
    exact((value["public"]["file"], len(public)), ("setup-public.bin", 384), "internal test public key")
    expected = signature_inputs(pins, packages, commit)
    exact(common.parse_json(common.load_file(folder, value["input"], 16384)), expected, "bound signing inputs")
    exact([r["name"] for r in value["envelopes"]], ["A", "B"], "two signed original Portables")
    for row, packet in zip(value["envelopes"], expected["packets"]):
        exact((row["manifest"]["file"], row["signature"]["file"]),
              ("setup-" + row["name"] + ".manifest", "setup-" + row["name"] + ".sig"), "signature paths")
        raw = common.load_file(folder, row["manifest"], 1024)
        wanted = "\n".join(digest(public) if x == "@ANCHOR@" else x for x in packet["fields"]).encode("ascii")
        exact(raw, wanted, "exact original PNUP4 envelope")
        common.verify_rsa(public, raw, common.load_file(folder, row["signature"], 384))
    return value


def artifact_origin(value, pin, commit):
    exact(value.get("schema"), "pianino.rust-owner.return.artifact.v1", "return artifact provenance schema")
    # Reuse the strict read-only GitHub-origin shape with an explicit schema
    # adapter; the original document above must carry this proof's own schema.
    return handoff.artifact_origin(dict(value, schema="pianino.rust-owner.transport.artifact.v1"), pin, commit)


def packet(raw):
    identity = handoff.identity_frame(raw)
    tag, = struct.unpack_from("<H", raw, 10)
    number, = struct.unpack_from("<Q", raw, 88)
    offer = int.from_bytes(raw[96:112], "little")
    package, sequence, begin, code = raw[112:144].hex(), *struct.unpack_from("<QQH", raw, 144)
    require(tag in (2, 3, 4, 103, 104, 105, 201) and number > 0, "unexpected prepared-return packet")
    exact(raw[162:], bytes(30), "reserved packet bytes")
    require(offer > 0, "missing exact offer identity")
    if tag == 2:
        exact(raw[112:], bytes(80), "BeginReturn may carry only the offer ID")
    else:
        require(sequence > 0 and package != identity["package"], "invalid exact target release")
        if tag == 201:
            require(code in (1, 2) and begin == 0, "invalid live owner status")
        else:
            require(begin > 0 and code == 0, "canonical return ticket required")
    return dict(identity=identity, tag=tag, number=number, offer=f"{offer:032x}",
                package=package, sequence=sequence, begin=begin, code=code)


def prepared_trace(raw, expected, *, complete=True):
    """Strict ordinary route: Begin1/Cancel2, then separate Begin3/Commit4."""
    return _return_trace(raw, expected, cancel_first=True, complete=complete)


def direct_trace(raw, expected):
    """Strict happy route: one Begin1/Commit2, never a cancellation claim."""
    return _return_trace(raw, expected, cancel_first=False, complete=True)


def _return_trace(raw, expected, *, cancel_first, complete):
    """Replay a fixed route; queueing never proves client receipt or exit."""
    require(cancel_first or complete, "direct return has no cancellation checkpoint")
    begin_ids, commit_id, committed_begin = ((1, 3), 4, 3) if cancel_first else ((1,), 2, 1)
    require(type(raw) is bytes and 0 < len(raw) <= 65536 and raw.endswith(b"\n")
            and b"\r" not in raw, "bounded canonical owner trace")
    lines = raw.decode("ascii").splitlines()
    require(4 <= len(lines) <= 80, "prepared trace record bound")
    header = re.fullmatch(r"PNOWNER-TRACE1 ([1-9][0-9]*) ([1-9][0-9]*) ([1-9][0-9]*) "
        r"([0-9a-f]{32}) ([0-9a-f]{32}) ([0-9a-f]{64}) ([0-9a-f]{32}) ([1-9][0-9]*) ([0-9a-f]{64})", lines[0])
    require(header is not None, "exact prepared offer header missing")
    owner, helper, hwnd = (int(header[i]) for i in (1, 2, 3))
    exact((owner, helper, hwnd, header[6], int(header[8]), header[9]),
          (expected["owner_pid"], expected["helper_pid"], expected["owner_hwnd"], expected["current"],
           expected["sequence"], expected["target"]), "actual launch and exact target")
    require(int(header[4], 16) and int(header[5], 16) and int(header[7], 16), "zero bridge or offer nonce")
    require(re.fullmatch(r"BOOT [0-9a-f]{384}", lines[1]), "first raw bootstrap absent")
    boot = handoff.identity_frame(bytes.fromhex(lines[1][5:]), True)
    identity = {k: boot[k] for k in ("owner_pid", "helper_pid", "studio_pid", "owner_nonce", "launch_nonce", "package")}
    exact((identity["owner_pid"], identity["helper_pid"], identity["studio_pid"], boot["owner_hwnd"],
           identity["owner_nonce"], identity["launch_nonce"], identity["package"]),
          (owner, helper, expected["studio_pid"], hwnd, header[4], header[5], header[6]), "retained bootstrap identity")
    offer = header[7]
    requests, replies, statuses, operations = [], [], [], []
    phase, pending, last_request, revision = "attached", None, 0, 0
    peer_closed = exited = permitted = started = False
    for ordinal, line in enumerate(lines[2:], 2):
        fields = line.split(" ")
        if fields[0] in ("RX", "TXQ"):
            require(not peer_closed and len(fields) == 2 and re.fullmatch(r"[0-9a-f]{384}", fields[1]), "frame order/length")
            value = packet(bytes.fromhex(fields[1]))
            exact(value["identity"], identity, "foreign launch packet")
            exact(value["offer"], offer, "offer changed within retained Plan")
            tag, number = value["tag"], value["number"]
            if tag != 2:
                exact((value["package"], value["sequence"]), (expected["target"], expected["sequence"]), "ticket/status target changed")
            if tag == 201:
                require(fields[0] == "TXQ" and number == revision + 1, "owner status gap/replay/direction")
                revision = number
                exact(value["code"], 1 if phase == "attached" else 2, "owner availability contradicts phase")
                statuses.append((number, value["code"]))
            elif fields[0] == "RX":
                require(tag in (2, 3, 4) and number == last_request + 1 and pending is None,
                        "unexpected or replayed request")
                if tag == 2:
                    require(phase == "attached" and number in begin_ids, "Begin without a fresh explicit page action")
                    phase = "armed"
                elif tag == 3:
                    require(cancel_first and phase == "armed" and number == 2 and value["begin"] == 1, "wrong cancelled ticket")
                    phase = "attached"
                else:
                    require(phase == "armed" and number == commit_id and value["begin"] == committed_begin, "old or foreign consent committed")
                    phase = "committed"
                last_request, pending = number, (tag, number)
                requests.append((tag, number, value["begin"]))
                operations.append(("RX", tag, number, ordinal))
            else:
                require(pending is not None and (tag, number) == ({2: 103, 3: 104, 4: 105}[pending[0]], pending[1]),
                        "unsolicited or wrong reply")
                exact(value["begin"], 1 if number in (1, 2) else 3, "reply changed return ticket")
                replies.append((tag, number, value["begin"]))
                operations.append(("TXQ", tag, number, ordinal))
                pending = None
        elif line == "PEER_CLOSED":
            require(complete and phase == "committed" and pending is None and not peer_closed, "early or duplicate EOF")
            peer_closed = True
        elif fields[0] == "EXIT":
            require(complete and peer_closed and not exited, "exit before committed channel completion")
            exact(fields[1:], [str(expected["studio_pid"]), "0", str(helper), "0", "1", "1", "1"],
                  "actual process/Job/journal/fresh boundaries")
            exited = True
        elif fields[0] == "APPLY_PERMIT":
            require(complete and exited and not permitted, "permit before independent completion")
            exact(fields[1:], [str(committed_begin), offer], "permit is bound to the exact explicit Begin")
            permitted = True
        elif fields[0] == "APPLY_START":
            require(complete and permitted and not started, "prepare before single-use permit")
            exact(fields[1:], [str(committed_begin), offer], "apply consumed another offer")
            started = True
        else:
            raise ValueError("unexpected prepared-return trace operation: " + fields[0])
    if complete:
        expected_requests = [(2, 1, 0), (3, 2, 1), (2, 3, 0), (4, 4, 3)] if cancel_first else [(2, 1, 0), (4, 2, 1)]
        expected_replies = [(103, 1, 1), (104, 2, 1), (103, 3, 3), (105, 4, 3)] if cancel_first else [(103, 1, 1), (105, 2, 1)]
        required_statuses = [(1, 1), (2, 2), (3, 1), (4, 2)] if cancel_first else [(1, 1), (2, 2)]
        exact(requests, expected_requests, "exact native return route")
        exact(replies, expected_replies, "actual replies for the same exact return route")
        require(statuses in (required_statuses, required_statuses + [(len(required_statuses) + 1, 2)]),
                "exact immutable-offer revisions; final status may lose the post-ACK exit race")
        require(peer_closed and exited and permitted and started, "prepared return was not applied after completion")
    else:
        exact(requests, [(2, 1, 0), (3, 2, 1)], "cancel checkpoint contains a commit or another attempt")
        exact(replies, [(103, 1, 1), (104, 2, 1)], "CancelReturn was not acknowledged")
        exact(statuses, [(1, 1), (2, 2), (3, 1)], "cancel checkpoint did not return to Available")
        require(phase == "attached" and pending is None and not any((peer_closed, exited, permitted, started)), "cancel checkpoint changed launch")
    return dict(identity=identity, offer_id=offer, requests=requests, replies=replies,
                statuses=statuses, operations=operations, applied=started)


def bridge_values(processes, sent, phase=1, pending=0):
    return {str(k): v for k, v in enumerate((1, phase, processes["setup"]["pid"],
        processes["helper"]["pid"], processes["studio"]["pid"], 1, 1, pending, 0, 0, 0, sent))}


def process_evidence(value, pins, packages, helper):
    exact([r["role"] for r in value["processes"]], list(ROLES), "nine retained actual processes")
    rows = {r["role"]: r for r in value["processes"]}
    require(len({common.pid(r["pid"]) for r in rows.values()}) == len(ROLES), "process PID reused while handles retained")
    for role, row in rows.items():
        exact((row["handle_pid"], row["exit_code"]), (row["pid"], 0), "actual normal exit on the same retained handle")
        start, end = row["created_100ns"], row["exited_100ns"]
        require(type(start) is int and type(end) is int and 0 < start <= end < 2**64, "actual GetProcessTimes required")
        app = role.endswith("studio") or role == "studio"
        slot = "B" if role == "update_studio" else "A"
        raw = packages[slot].files["Pianino_Studio.exe"] if app else helper
        expected_path = (PureWindowsPath(value["installation_root"]) / "releases" /
            pins[slot]["portable_sha256"] / "Pianino_Studio.exe") if app else value["helper_path"]
        exact(row["image_sha256"], digest(raw), "actual process image identity")
        exact(handoff.windows_path(row["image_path"]), handoff.windows_path(str(expected_path)), "owned executable path")
    owner = rows["setup"]
    for helper_role, studio_role in (("first_helper", "first_studio"), ("helper", "studio"),
                                    ("update_helper", "update_studio"), ("rollback_helper", "rollback_studio")):
        child_helper, app = rows[helper_role], rows[studio_role]
        require(owner["created_100ns"] <= child_helper["created_100ns"] <= app["created_100ns"]
                <= app["exited_100ns"] <= child_helper["exited_100ns"] <= owner["exited_100ns"], "real owned exit ordering")
    require(rows["first_helper"]["exited_100ns"] <= rows["helper"]["created_100ns"]
            and rows["helper"]["exited_100ns"] <= rows["update_helper"]["created_100ns"]
            and rows["update_helper"]["exited_100ns"] <= rows["rollback_helper"]["created_100ns"], "update/rollback overlapped a live preceding launch")
    return rows


def birth_paths(package):
    prefix, release = "packages/" + package.sha256, "releases/" + package.sha256
    directories = {prefix, release, release + "/fonts"}
    files = {release + "/" + name: raw for name, raw in package.files.items()}
    return directories, files


def publication_order(value, processes, packages, signed, folder):
    package = packages["B"]
    directories, payloads = birth_paths(package)
    prefix = "packages/" + package.sha256
    envelope = next(r for r in signed["envelopes"] if r["name"] == "B")
    payloads.update({prefix + "/portable.zip": package.raw,
        prefix + "/portable.zip.key": common.load_file(folder / "signatures", signed["public"], 384),
        prefix + "/portable.zip.pnup4": common.load_file(folder / "signatures", envelope["manifest"], 1024),
        prefix + "/portable.zip.sig": common.load_file(folder / "signatures", envelope["signature"], 384)})
    rows = value["B_creation_times"]
    exact([r["path"] for r in rows], sorted(directories | payloads.keys()), "complete first publication file-time coverage")
    stop = max(processes[r]["exited_100ns"] for r in ("studio", "helper"))
    start = processes["update_helper"]["created_100ns"]
    for row in rows:
        name, stamp = row["path"], row["created_100ns"]
        exact(row["api"], "GetFileTime", "real first publication timestamp API")
        require(type(stamp) is int and stop <= stamp <= start, "B was created before old owned processes exited or after its launch")
        exact(row["directory"], name in directories, "actual file/directory kind")
        exact(handoff.windows_path(row["actual_path"]),
              handoff.windows_path(str(PureWindowsPath(value["installation_root"]) / PureWindowsPath(name))), "publication handle path")
        require(type(row["attributes"]) is int and row["attributes"] & 0x400 == 0, "reparse publication evidence")
        exact(bool(row["attributes"] & 0x10), row["directory"], "publication attributes")
        exact(row["bytes"], 0 if name in directories else len(payloads[name]), "published object length")
    return min(r["created_100ns"] for r in rows)


def profile_evidence(folder, rows):
    exact([r["stage"] for r in rows], list(RETURN_PROFILE_STAGES), "protected happy-return profile checkpoints")
    expected = setup.fixture_files()
    exact(len(expected), 9, "nine independent preserved profile fixtures")
    for row in rows:
        exact([r["path"] for r in row["files"]], sorted(expected), "profile inventory changed")
        exact({r["path"]: common.load_file(folder, r) for r in row["files"]}, expected,
              "profile bytes changed at " + row["stage"])


def storage_evidence(value, pins):
    exact([r["stage"] for r in value["storage"]], list(RETURN_STORAGE_STAGES), "publication checkpoints")
    for row in value["storage"]:
        expected = sorted(pins[s]["portable_sha256"] for s in ("AB" if row["stage"] in STORAGE_STAGES[5:] else "A"))
        exact(row["releases"], expected, "early or unlisted release directory")
        exact(row["packages"], expected, "early or unlisted package directory")
        exact(row["work"], [], "uncompleted staging file survived checkpoint")


def state_evidence(folder, value, pins, packages, processes):
    exact([r["stage"] for r in value["states"]], list(RETURN_STATE_STAGES), "durable happy-return checkpoint coverage")
    raw, replay = {}, {}
    for row in value["states"]:
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        exact([r["path"] for r in row["files"]], sorted(files), "canonical durable inventory")
        require(len(files) == len(row["files"]), "duplicate durable state member")
        raw[row["stage"]], replay[row["stage"]] = files, setup.replay(files, pins, packages)
    for index, label in enumerate(RETURN_STATE_STAGES):
        counts = (1, 0) if index == 0 else (2, 0) if index < 6 else (2, 1) if index == 6 else (2, 2)
        exact(tuple(len(replay[label]["trials"][s]) for s in "AB"), counts, "no invented/early startup trial at " + label)
    for label, current, pending, events in (
        ("A-accepted", "A", None, [("Initialize", "A")]),
        ("B-planned", "A", None, [("Initialize", "A")]),
        ("A-owned-waiting", "A", None, [("Initialize", "A")]),
        ("A-before-return", "A", None, [("Initialize", "A")]),
        ("B-first-waiting", "A", "B", [("Initialize", "A"), ("Offer", "B")]),
        ("B-first-ready", "B", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B")]),
        ("B-accepted", "B", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B")]),
        ("rolled-back", "A", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B")]),
        ("rollback-waiting", "A", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B")]),
        ("rollback-finished", "A", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B")]),
        ("final", "A", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"), ("Rollback", "B")]),
    ):
        item = replay[label]
        exact((item["active"], item["pending"], item["events"]), (current, pending, events), "durable selection " + label)
        exact(item["floor"], pins["A" if len(events) == 1 else "B"]["sequence"], "monotonic consumed sequence")
    exact(raw["B-planned"], raw["A-accepted"], "planning wrote B or changed accepted A")
    exact(raw["A-before-return"], raw["A-owned-waiting"], "pre-return inspection changed original launch/selection")
    for label, count in (("A-first-waiting", 1), ("A-first-ready", 2)):
        item = replay[label]
        exact((item["active"], item["pending"], item["events"], item["floor"]),
              (None, None, [], 0), "initial trial cannot initialize before exit")
        exact((len(item["trials"]["A"]), item["trials"]["B"]), (count, []), "initial A trial only")
    exact({k: v for k, v in raw["A-owned-waiting"].items() if k != "launch.pending"},
          raw["A-accepted"], "launch must change only its pending intent")
    pending = {}
    for label, slot, kind in (("A-first-waiting", "A", "Trial"), ("A-first-ready", "A", "Trial"),
        ("A-owned-waiting", "A", "Accepted"), ("A-before-return", "A", "Accepted"),
        ("B-first-waiting", "B", "Trial"), ("B-first-ready", "B", "Trial"),
        ("rollback-waiting", "A", "Accepted")):
        match = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", raw[label].get("launch.pending", b""))
        require(match is not None and int(match[2], 16), "missing exact live launch intent")
        exact((match[1].decode(), match[3].decode()), (pins[slot]["portable_sha256"], kind), "pending launch binding")
        pending[label] = match[2].decode()
        if kind == "Trial":
            exact(pending[label], replay[label]["trials"][slot][0][2], "actual trial nonce")
    exact(pending["A-first-waiting"], pending["A-first-ready"], "first A launch identity")
    exact(pending["B-first-waiting"], pending["B-first-ready"], "first B launch identity")
    require(len({pending[k] for k in ("A-first-waiting", "A-owned-waiting", "B-first-waiting", "rollback-waiting")}) == 4,
            "fresh launch identities required")
    for label in ("A-accepted", "B-accepted", "rolled-back", "rollback-finished", "final"):
        require("launch.pending" not in raw[label], "owned launch still pending at " + label)
    final = raw["final"]
    exact(raw["rollback-finished"], final, "closing Setup changes no durable state")
    exact({k: v for k, v in raw["rollback-waiting"].items() if k != "launch.pending"}, final, "rollback launch changes only intent")
    exact(raw["rolled-back"], final, "rollback launcher must not append another startup trial")
    exact(len(replay["B-first-waiting"]["trials"]["B"]), 1, "B not acknowledged before Library")
    for label, files in raw.items():
        for name, data in files.items():
            if name != "launch.pending": exact(data, final.get(name), "immutable ledger changed " + label + "/" + name)
    for slot, role in (("A", "first_studio"), ("B", "update_studio")):
        trial = replay["final"]["trials"][slot]
        exact(len(trial), 2, "only one real startup trial per release")
        exact([(r[0], r[1], r[3]) for r in trial], [(0, processes[role]["pid"], "Started"),
              (1, processes[role]["pid"], "Ready")], "exact real Ready trial")
    exact(replay["final"]["previous"], None, "rollback completed without a false fallback")
    return raw, replay


def trace_expected(value, pins, processes):
    return dict(owner_pid=processes["setup"]["pid"], helper_pid=processes["helper"]["pid"],
        studio_pid=processes["studio"]["pid"], owner_hwnd=value["setup_hwnd"],
        current=pins["A"]["portable_sha256"], target=pins["B"]["portable_sha256"], sequence=pins["B"]["sequence"])


def retained_evidence(folder, value, pins, packages, signed, helper, states):
    root = value["retained"]
    marker = common.load_file(folder, root["identity"], 131400)
    exact(marker, common.load_file(folder, root["intent"], 131400), "immutable installation identity")
    profile_binding = setup.setup_identity(marker, signed["public"]["sha256"], pins["A"]["portable_sha256"], digest(helper))
    encoded = marker.decode("ascii").split("\n")[2]
    actual_profile = b"".join(int(encoded[i:i + 4], 16).to_bytes(2, "little") for i in range(0, len(encoded), 4)).decode("utf-16-le")
    exact(handoff.windows_path(actual_profile), handoff.windows_path(value["selected_profile"]), "actual selected profile")
    for files in states.values():
        exact(files["profile.identity"], profile_binding, "same selected profile throughout return")
    exact(common.load_file(folder, root["launcher"], 16 << 20), helper, "retained Setup executable")
    dirs = sorted(p["portable_sha256"] for p in pins.values())
    exact(root["release_directories"], dirs, "both original software slots retained after rollback")
    exact(root["package_directories"], dirs, "both signed input packages retained after rollback")
    exact(set(root["slots"]), {"A", "B"}, "exact retained software slots")
    for slot in "AB":
        rows, package = root["slots"][slot], packages[slot]
        exact([r["path"] for r in rows["payloads"]], sorted(common.payload_order(package.files, package.schema)), "retained fifteen-file inventory")
        for row in rows["payloads"]:
            exact(common.load_file(folder, row, 128 << 20), package.files[row["path"]], "unchanged release bytes " + slot + "/" + row["path"])
        exact([r["path"] for r in rows["envelope"]], ["portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig"], "original transport inventory")
        signature = next(r for r in signed["envelopes"] if r["name"] == slot)
        expected = (package.raw, common.load_file(folder / "signatures", signed["public"], 384),
                    common.load_file(folder / "signatures", signature["manifest"], 1024),
                    common.load_file(folder / "signatures", signature["signature"], 384))
        for row, raw in zip(rows["envelope"], expected):
            exact(common.load_file(folder, row, contract.MAX_ZIP), raw, "unchanged original update envelope " + slot)


def command_evidence(folder, value, pins, processes, states):
    rows = value["retained"]["logs"]
    exact([r["path"] for r in rows], list(LOG_NAMES), "seven exact native commands; no speculative apply")
    logs = {r["path"]: common.load_file(folder, r, 16384) for r in rows}
    verified = {s: f"VERIFIED {p['sequence']} {p['commit']} {p['portable_sha256']}" for s, p in pins.items()}
    a, b = (pins[s]["portable_sha256"] for s in "AB")
    sa, sb = (pins[s]["sequence"] for s in "AB")
    ready = {}
    exact(set(value["ready"]), {"A", "B"}, "two actual first-start acknowledgements")
    for slot, mode, helper, studio, stage in (
        ("A", "first", "first_helper", "first_studio", "A-first-waiting"),
        ("B", "install-first", "update_helper", "update_studio", "B-first-waiting")):
        raw = common.load_file(folder, value["ready"][slot], 160)
        nonce = states[stage]["launch.pending"].split()[2].decode()
        common.ready_frame(raw, pins[slot]["portable_sha256"], processes[studio]["pid"], nonce)
        ready[slot] = raw.decode("ascii").rstrip("\n")
        expected = [f"PNSETUP-COMMAND1 {mode} {processes[helper]['pid']}", verified[slot],
                    f"STARTED {processes[studio]['pid']}", ready[slot], "ACCEPTED", "EXIT 0"]
        exact(logs["00000000-" + mode + ".log"], ("\n".join(expected) + "\n").encode(), "actual first trial " + slot)
    for stem, mode, helper, studio, floor in (
        ("00000000", "launch-installed", "helper", "studio", sa),
        ("00000001", "launch-installed", "rollback_helper", "rollback_studio", sb)):
        expected = [f"PNSETUP-COMMAND1 {mode} {processes[helper]['pid']}", verified["A"],
                    f"INSTALLED {a} {sa} {floor} - -", f"STARTED {processes[studio]['pid']}", "EXIT 0"]
        exact(logs[stem + "-" + mode + ".log"], ("\n".join(expected) + "\n").encode(), "accepted launch without invented Ready")
    native_pids = []
    for mode, expected in (
        ("install-init", [verified["A"], "INITIALIZATION READY " + a, f"INSTALLED {a} {sa} {sa} - -"]),
        ("offer-installed", [verified["A"], verified["B"], f"INSTALLED {a} {sa} {sb} - {b}"]),
        ("rollback-installed", [verified["A"], verified["B"], f"INSTALLED {a} {sa} {sb} - -"])):
        raw = logs["00000000-" + mode + ".log"]
        lines = raw.decode("ascii").splitlines()
        require(raw.endswith(b"\n") and b"\r" not in raw and lines, "canonical native command log")
        match = re.fullmatch(r"PNSETUP-COMMAND1 " + mode + r" ([1-9][0-9]*)", lines[0])
        require(match is not None, "actual command identity missing")
        native_pids.append(common.pid(int(match[1])))
        exact(lines[1:], expected, "exact initialization/offer/rollback operation " + mode)
    # Short-lived command PIDs may be recycled after exit; they are not claimed
    # as retained process handles. The four actual Studio/helper pairs above are.
    return ready


def panel_evidence(value, processes):
    exact([r["stage"] for r in value["panels"]], ["prepared"], "one actual prepared page")
    owner, studio = handoff.hwnd(value["setup_hwnd"]), handoff.hwnd(value["studio_hwnd"])
    pages = []
    for row in value["panels"]:
        exact(row["native_actions"], 0, "prepared page precedes the only Restart")
        exact(row["bridge"], bridge_values(processes, 0), "attached immutable prepared offer")
        exact(row["main_values"], {"0": 0, "43": 0, "120": 1, "133": 0, "139": 0, "315": 1}, "idle Home document preserved")
        page = row["panel"]
        handle = handoff.hwnd(page["hwnd"])
        require(handle not in (owner, studio), "crossed native window roles")
        exact((page["pid"], page["owner_hwnd"], page["class"], page["caption"]),
              (processes["studio"]["pid"], studio, handoff.PANEL_CLASS, handoff.PANEL_CAPTION), "actual prepared Updates ownership")
        exact((page["client"], page["dpi"], page["visible"]), ([720, 568], 96, True), "actual prepared Updates size")
        exact(page["values"], PANEL_VALUES, "prepared owner with read-only CI preferences")
        exact((page["combo_selection"], page["combo_items"]),
              (-1, ["Загружать автоматически", "Только уведомлять", "Не проверять"]), "no profile override")
        exact(page["child_inventory"], sorted(handoff.CONTROL_IDS), "actual prepared page children")
        exact(set(page["controls"]), {str(i) for i in handoff.CONTROL_IDS}, "complete native page controls")
        controls = page["controls"]
        require(len({handoff.hwnd(c["hwnd"]) for c in controls.values()}) == len(handoff.CONTROL_IDS), "crossed child window handles")
        for key, control in controls.items():
            ident = int(key)
            exact((control["pid"], control["visible"]), (processes["studio"]["pid"], True), "actual visible child ownership")
            klass = "combobox" if ident == 1001 else "button" if 1002 <= ident <= 1007 else "static"
            exact(control["class"].lower(), klass, "native page child class")
            exact(control["enabled"], ident not in (1001, 1003, 1006), "exact prepared action availability")
            x, y, right, bottom = control["rect"]
            require(all(type(n) is int for n in control["rect"]) and 0 <= x < right <= 720 and 0 <= y < bottom <= 568,
                    "page control outside actual client")
        for key, text in {"1005": "Открыть мастер…", "1007": "Перезапустить и обновить",
            "1011": "Сохранённый режим: недоступен", "1012": handoff.NO_PROFILE,
            "1013": "Канал обновлений не настроен.\nПроверка и загрузка из сети сейчас недоступны.",
            # The prepared page belongs to retained A944, which already names
            # the explicit Restart action. Old implicit-close wording is not valid.
            "1014": "Обновление проверено. Для установки нажмите «Перезапустить и обновить».",
            "1015": handoff.NO_PROFILE}.items():
            exact(controls[key]["text"], text, "actual prepared page explanation " + key)
        window = row["setup"]
        handoff.actual_window(window, processes["setup"], handoff.SETUP_CLASS, owner)
        exact((window["visible"], window["iconic"], window["enabled"]), (True, False, True), "same live Setup owner")
        exact(window["controls"], {"203": False, "204": False, "208": False, "209": True}, "Setup still owns accepted A")
        pages.append(page)
    return pages


def action_evidence(value, processes, pages):
    expected = (("restart-explicit", pages[0], "BM_CLICK", 1007),)
    exact([r["label"] for r in value["native_actions"]], [r[0] for r in expected], "exactly one explicit native restart")
    for ordinal, (row, (label, page, message, control)) in enumerate(zip(value["native_actions"], expected), 1):
        exact({k: row[k] for k in ("ordinal", "label", "pid", "hwnd", "message", "control_id", "physical", "enabled", "control_hwnd")},
              dict(ordinal=ordinal, label=label, pid=processes["studio"]["pid"], hwnd=page["hwnd"],
                   message=message, control_id=control, physical=False, enabled=True,
                   control_hwnd=page["controls"][str(control)]["hwnd"]), "actual enabled action target")
    exact([r["stage"] for r in value["setup_actions"]], ["accept-A", "launch-prepared-A", "rollback-B", "launch-rollback-A", "close-setup"],
          "explicit setup choices")
    for row, control in zip(value["setup_actions"], (203, 204, 205, 204, 208)):
        exact((row["pid"], row["hwnd"], row["control_id"], row["enabled"], row["physical"]),
              (processes["setup"]["pid"], value["setup_hwnd"], control, True, False), "actual Setup action")
        handoff.hwnd(row["control_hwnd"])
        if control in (203, 205):
            dialog = row["confirmation"]
            handoff.actual_window(dialog["window"], processes["setup"], "#32770")
            exact((dialog["owner_hwnd"], dialog["choice"], dialog["window"]["caption"]),
                  (value["setup_hwnd"], 6, "Подтверждение плана" if control == 203 else "Подтверждение возврата"), "actual explicit confirmation")
            setup.setup_geometry(dialog["geometry"], True)
            exact((dialog["geometry"]["hwnd"], dialog["geometry"]["pid"]),
                  (dialog["window"]["hwnd"], processes["setup"]["pid"]), "real confirmation geometry")
            yes = next(c for c in dialog["geometry"]["controls"] if c["id"] == "6")
            exact((dialog["choice_hwnd"], yes["enabled"]), (yes["hwnd"], True), "actual Yes choice")


search_control_ready = handoff.search_control_ready


def client_bootstrap(value):
    """The instrumentation startup has its own budget, before UI actions."""
    require(isinstance(value, dict) and set(value) == {
        "phase", "timeout_ms", "startup_ms", "pid", "exit_code", "ready"},
        "prepared-return bootstrap fields")
    exact((value["phase"], value["timeout_ms"], value["ready"], value["exit_code"]),
          ("client-bootstrap", 45000, True, None), "prepared-return bootstrap contract")
    require(type(value["timeout_ms"]) is int and type(value["startup_ms"]) is int
            and 0 <= value["startup_ms"] <= 45000 and value["ready"] is True,
            "prepared-return bounded bootstrap duration")
    common.pid(value["pid"])


def accessibility(folder, value, processes):
    selected, transient = handoff.read_search(folder, value["accessibility"], processes["studio"]["pid"],
        value["studio_hwnd"], prefix="return", search_label="return_first", open_label="return_open_first")
    exact(len(value["openings"]), 1, "one actual page opening")
    for opening, page in zip(value["openings"], value["panels"]):
        exact(opening, dict(panel_hwnd=page["panel"]["hwnd"], query_command=selected,
                           invoke_command=selected + 1, search_values=handoff.SEARCH_VALUES), "actual destination7 opening")
    return transient


def captures(folder, value, processes):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from browser_receipt import png_pixels
    exact([(r["file"], r["stage"], r["surface"]) for r in value["captures"]], list(FRAME_SPECS), "four actual captured surfaces")
    for row in value["captures"]:
        raw = common.load_file(folder, row, 8 << 20)
        exact(row["capture"], "PrintWindow-owned-client", "actual native capture API")
        if row["surface"] == "setup":
            geometry = row["geometry"]
            setup.setup_geometry(geometry)
            exact((row["pid"], row["hwnd"], geometry["pid"], geometry["hwnd"]),
                  (processes["setup"]["pid"], value["setup_hwnd"], processes["setup"]["pid"], value["setup_hwnd"]), "actual retained Plan window")
            pixels, rgb = setup.native_png(raw, *geometry["client"], pixels=True)
            exact({k: row[k] for k in pixels}, pixels, "actual Plan PNG readback")
            setup.neon_controls(rgb, *geometry["client"], geometry)
            controls = {r["id"]: r for r in geometry["controls"]}
            exact([controls[str(i)]["enabled"] for i in (203, 204, 208, 209)], [True, True, True, False], "Plan retained before Launch")
        elif row["surface"] == "updates":
            page = next(p["panel"] for p in value["panels"] if p["stage"] == row["stage"])
            exact((row["pid"], row["hwnd"], row["width"], row["height"], row["theme"]),
                  (processes["studio"]["pid"], page["hwnd"], 720, 568, "neon"), "actual prepared Updates frame")
            _, _, rgb = png_pixels(raw, (720, 568))
            colors = Counter(zip(rgb[::3], rgb[1::3], rgb[2::3]))
            require(len(colors) == row["colors"] and colors[(8, 9, 20)] > 1000 and colors[(20, 22, 43)] > 1000
                    and colors[(43, 48, 75)] > 30 and colors[(68, 255, 223)] > 20, "blank/wrong native prepared page")
            require(row["capture_flags"] in (1, 3), "unexpected Updates capture flags")
        else:
            role = "update_studio" if row["stage"] == "B-first-ready" else "rollback_studio"
            exact((row["pid"], row["hwnd"], row["width"], row["height"], row["theme"], row["scene"]),
                  (processes[role]["pid"], value["application_hwnds"][role], 960, 600, "neon", "library-selected-one"), "actual selected release Library")
            handoff.hwnd(row["hwnd"])
            result = common.png(raw, 960, 600, "library-selected-one")
            exact({k: row[k] for k in result}, result, "independent selected Library PNG")
            require(row["capture_flags"] in (1, 3), "unexpected Library capture flags")


def live_processes(value, processes):
    rows = value["process_observations"]
    stages = ("prepared", "before-restart", "A-exited", "B-live", "B-exited", "rollback-live", "rollback-exited", "final")
    exact([r["stage"] for r in rows], list(stages), "retained process observation coverage")
    for index, row in enumerate(rows):
        roles = ROLES[:5 if index < 3 else 7 if index < 5 else 9]
        exact(row["native_actions"], 0 if index < 2 else 1, "single native action/exit ordering")
        expected = []
        for role in roles:
            dead = (role.startswith("first_") or index == 7
                    or role in ("helper", "studio") and index >= 2
                    or role.startswith("update_") and index >= 4
                    or role.startswith("rollback_") and index >= 6)
            expected.append(dict(role=role, pid=processes[role]["pid"], exit_code=0 if dead else None))
        exact(row["processes"], expected, "same actual handles remain live or exit normally")


def verify_document(folder, value, commit):
    client_bootstrap(value.get("accessibility", {}).get("client_startup"))
    flags(value)
    exact(value["proof_commit"], common.identity(commit, 40), "prepared-return source identity")
    exact(value.get("cleanup_errors"), [], "owned cleanup failed")
    pin_document = common.parse_json(common.load_file(folder, value["pins"], 8192))
    pins = pins_value(pin_document)
    exact(value["application_commits"], {s: p["commit"] for s, p in pins.items()}, "two real original application commits")
    exact(set(value["inputs"]), {"A", "B"}, "exact original ZIP slots")
    packages = {s: contract.inspect_portable(common.load_file(folder, value["inputs"][s], contract.MAX_ZIP),
                  pins[s]["portable_sha256"], pins[s]["commit"]) for s in "AB"}
    for package in packages.values():
        exact(package.schema, common.CURRENT_SCHEMA, "full fifteen-file original Portable")
        exact(package.inventory_sha256, common.inventory(package.files, package.schema), "exact original payload inventory")
    exact(set(value["artifact_origins"]), {"A", "B"}, "two real artifact origins")
    artifacts = {s: artifact_origin(common.parse_json(common.load_file(folder, value["artifact_origins"][s], 16384)), pins[s], commit) for s in "AB"}
    require(artifacts["A"]["id"] != artifacts["B"]["id"], "same source artifact reused as another release")
    signed = signatures(folder / "signatures", pin_document, packages, commit)
    exact([r["path"] for r in value["source_manifest"]], list(sources()), "transitive prepared-return source closure")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "source path binding")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source " + row["path"])
    exact(common.parse_json((folder / "source" / PIN_SOURCE).read_bytes()), pin_document, "source-frozen real A/B pins")
    helper = common.load_file(folder, value["helper"], 16 << 20)
    require(helper.startswith(b"MZ"), "actual internal Setup PE absent")
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    exact(common.parse_json(common.load_file(folder, value["compile"], 8192)),
          dict(schema="pianino.rust-owner.return.compile.v1", proof_commit=commit, rustc="1.88.0", target="x86_64-pc-windows-msvc",
               internal_cfg=["current_setup", "current_setup_test", "current_native_proof"],
               internal_anchor=signed["public"]["sha256"], publisher_key_used=False), "internal CI owner build contract")
    processes = process_evidence(value, pins, packages, helper)
    live_processes(value, processes)
    states, replay = state_evidence(folder, value, pins, packages, processes)
    retained_evidence(folder, value, pins, packages, signed, helper, states)
    command_evidence(folder, value, pins, processes, states)
    traces = value["retained"]["traces"]
    exact([r["path"] for r in traces], list(TRACE_NAMES), "prepared and passive launch trace inventory")
    raw = common.load_file(folder, traces[0], 65536)
    expected = trace_expected(value, pins, processes)
    trace = direct_trace(raw, expected)
    passive = setup.passive_owner_trace(common.load_file(folder, traces[1], 65536),
        dict(pid=processes["rollback_studio"]["pid"], helper_pid=processes["rollback_helper"]["pid"],
             manager_pid=processes["setup"]["pid"], manager_hwnd=value["setup_hwnd"], child_exit_code=0, helper_exit_code=0),
        pins["A"]["portable_sha256"])
    require(passive["requests"] == 0 and passive["update_applied"] is False, "rollback must not issue another return")
    profile_evidence(folder, value["profile_inventories"])
    storage_evidence(value, pins)
    first_write = publication_order(value, processes, packages, signed, folder)
    observations = value["application_observations"]
    expected_observations = (("first-home", "A", "first_studio", False), ("first-library", "A", "first_studio", True),
        ("owned-home", "A", "studio", False), ("update-home", "B", "update_studio", False),
        ("update-library", "B", "update_studio", True), ("rollback-home", "A", "rollback_studio", False),
        ("rollback-library", "A", "rollback_studio", True))
    exact([r["step"] for r in observations], [r[0] for r in expected_observations], "actual four application launches")
    exact(set(value["application_hwnds"]), {r for r in ROLES if r.endswith("studio") or r == "studio"}, "actual application window inventory")
    exact(value["application_hwnds"]["studio"], value["studio_hwnd"], "same managed Studio window")
    for row, (_, slot, role, library) in zip(observations, expected_observations):
        setup.observation(row, slot, processes[role]["pid"], library)
        handoff.hwnd(value["application_hwnds"][role])
    pages = panel_evidence(value, processes)
    action_evidence(value, processes, pages)
    transient = accessibility(folder, value, processes)
    captures(folder, value, processes)
    return dict(schema="pianino.rust-owner.return.readback.v1", passed=True, proof_commit=commit,
        application_commits=value["application_commits"], portable_sha256={s: p.sha256 for s, p in packages.items()},
        application_launches=4, managed_commands=7, owner_requests=2, acknowledged_page_abandon=False, page_abandon_native=False,
        explicit_restart=True, previous_processes_exited_before_first_B_write=True, first_B_creation_100ns=first_write,
        B_ready=True, rollback_A=True, profile_files=9, profile_stages=len(RETURN_PROFILE_STAGES),
        retained_payload_files=30, captures=len(FRAME_SPECS), transient_uia_reads=transient,
        status_revisions=[r[0] for r in trace["statuses"]], native_evidence_read=True, windows_executed_by_reader=False,
        ordinary_dirty_close_cancel=False, full_owner_acceptance=False, open_items=OPEN_ITEMS, release_accepted=False)


def verify(path, commit):
    return verify_document(path.parent, common.parse_json(contract.bounded_file(path, common.MAX_SMALL)), commit)


def rejects(call, label):
    try:
        call()
    except (ValueError, KeyError, TypeError, UnicodeError, struct.error, IndexError):
        return label
    raise ValueError("negative control accepted: " + label)


def synthetic_trace(*, cancelled=True):
    """Small parser-only fixture; never an input pin or claimed native receipt."""
    expected = dict(owner_pid=101, helper_pid=102, studio_pid=103, owner_hwnd=201,
                    current="45" * 32, target="67" * 32, sequence=12)
    owner_nonce, launch_nonce, offer = 0x1234, 0x5678, 0x9abc
    boot = bytearray(192)
    boot[:8] = b"PNOWNB1\0"
    struct.pack_into("<III", boot, 8, 101, 102, 103)
    struct.pack_into("<Q", boot, 24, 201)
    boot[32:48], boot[48:64] = owner_nonce.to_bytes(16, "little"), launch_nonce.to_bytes(16, "little")
    boot[64:96] = bytes.fromhex(expected["current"])
    struct.pack_into("<Q", boot, 96, 305)
    def frame(tag, number, begin=0, code=0):
        raw = bytearray(192)
        raw[:8] = b"PNOWNER\0"
        struct.pack_into("<HHIII", raw, 8, 1, tag, 101, 102, 103)
        raw[24:40], raw[40:56], raw[56:88] = boot[32:48], boot[48:64], boot[64:96]
        struct.pack_into("<Q", raw, 88, number)
        raw[96:112] = offer.to_bytes(16, "little")
        if tag != 2:
            raw[112:144] = bytes.fromhex(expected["target"])
            struct.pack_into("<QQH", raw, 144, expected["sequence"], begin, code)
        return raw.hex()
    lines = [f"PNOWNER-TRACE1 101 102 201 {owner_nonce:032x} {launch_nonce:032x} {expected['current']} {offer:032x} 12 {expected['target']}",
        "BOOT " + boot.hex(), "TXQ " + frame(201, 1, code=1),
        "RX " + frame(2, 1), "TXQ " + frame(103, 1, begin=1), "TXQ " + frame(201, 2, code=2)]
    if cancelled:
        lines += ["RX " + frame(3, 2, begin=1), "TXQ " + frame(104, 2, begin=1), "TXQ " + frame(201, 3, code=1),
            "RX " + frame(2, 3), "TXQ " + frame(103, 3, begin=3), "TXQ " + frame(201, 4, code=2)]
    begin, commit, revision = (3, 4, 5) if cancelled else (1, 2, 3)
    lines += ["RX " + frame(4, commit, begin=begin), "TXQ " + frame(105, commit, begin=begin),
        "TXQ " + frame(201, revision, code=2), "PEER_CLOSED", "EXIT 103 0 102 0 1 1 1",
        f"APPLY_PERMIT {begin} {offer:032x}", f"APPLY_START {begin} {offer:032x}"]
    return ("\n".join(lines) + "\n").encode(), expected


def self_test():
    raw, expected = synthetic_trace()
    parsed = prepared_trace(raw, expected)
    exact(parsed["requests"], [(2, 1, 0), (3, 2, 1), (2, 3, 0), (4, 4, 3)], "fixture requests")
    lines = raw.decode().splitlines()
    cancelled = ("\n".join(lines[:9]) + "\n").encode()
    prepared_trace(cancelled, expected, complete=False)
    without_last_status = ("\n".join(lines[:14] + lines[15:]) + "\n").encode()
    prepared_trace(without_last_status, expected)
    failures = []
    startup = dict(phase="client-bootstrap", timeout_ms=45000, startup_ms=15000,
                   pid=99, exit_code=None, ready=True)
    client_bootstrap(startup)
    for label, change in (
        ("bootstrap-old-deadline", dict(timeout_ms=12000)),
        ("bootstrap-late", dict(startup_ms=45001)),
        ("bootstrap-negative-time", dict(startup_ms=-1)),
        ("bootstrap-noninteger-time", dict(startup_ms=1.5)),
        ("bootstrap-no-process", dict(pid=0)),
        ("bootstrap-not-ready", dict(ready=False)),
        ("bootstrap-numeric-ready", dict(ready=1)),
        ("bootstrap-client-exited", dict(exit_code=0)),
        ("bootstrap-extra-field", dict(error="timed out")),
    ):
        candidate = dict(startup, **change)
        failures.append(rejects(lambda c=candidate: client_bootstrap(c), label))
    failures.append(rejects(lambda: client_bootstrap(None), "bootstrap-missing"))
    def bad(label, data=raw, wanted=expected, complete=True):
        failures.append(rejects(lambda: prepared_trace(data, wanted, complete=complete), label))
    bad("missing-final-LF", raw[:-1])
    bad("CRLF", raw.replace(b"\n", b"\r\n"))
    bad("oversize", raw + b"x" * 65536)
    for field in ("owner_pid", "helper_pid", "studio_pid", "owner_hwnd", "sequence"):
        bad("wrong-" + field, wanted=dict(expected, **{field: expected[field] + 1}))
    for field in ("current", "target"):
        bad("wrong-" + field, wanted=dict(expected, **{field: "ef" * 32}))
    for label, index in (("missing-BOOT", 1), ("missing-initial-status", 2), ("missing-Begin", 3),
        ("missing-grant", 4), ("missing-Busy", 5), ("missing-Cancel", 6), ("missing-Cancel-ACK", 7),
        ("missing-Available", 8), ("missing-new-Begin", 9), ("missing-Commit", 12),
        ("missing-Commit-ACK", 13), ("missing-EOF", 15), ("missing-EXIT", 16),
        ("missing-permit", 17), ("missing-apply-start", 18)):
        bad(label, ("\n".join(lines[:index] + lines[index + 1:]) + "\n").encode())
    failures.extend(handoff.search_readiness_self_test(prepared=True, reader=accessibility))
    for label, index, offset, data in (
        ("foreign-bootstrap-handle", 1, 96, bytes(8)), ("bootstrap-reserved", 1, 104, b"x"),
        ("wrong-version", 3, 8, b"\x02\0"), ("unknown-tag", 3, 10, b"\xff\0"),
        ("foreign-owner", 3, 12, struct.pack("<I", 999)), ("foreign-launch", 3, 40, b"z"),
        ("foreign-current", 3, 56, b"z"), ("request-replay", 6, 88, struct.pack("<Q", 1)),
        ("zero-offer", 3, 96, bytes(16)), ("foreign-offer", 6, 96, b"z"),
        ("Begin-with-target", 3, 112, b"z"), ("wrong-ticket-target", 7, 112, b"z"),
        ("wrong-ticket-sequence", 7, 144, struct.pack("<Q", 13)), ("wrong-cancel-ticket", 6, 152, struct.pack("<Q", 2)),
        ("reuse-cancelled-consent", 12, 152, struct.pack("<Q", 1)), ("wrong-reply-ticket", 13, 152, struct.pack("<Q", 1)),
        ("in-flight-Available", 5, 160, b"\x01\0"), ("cancel-still-Busy", 8, 160, b"\x02\0"),
        ("ticket-nonzero-code", 7, 160, b"\x01\0"), ("nonzero-padding", 3, 162, b"x")):
        mutated = lines.copy()
        prefix, encoded = mutated[index].split(" ")
        frame = bytearray.fromhex(encoded)
        frame[offset:offset + len(data)] = data
        mutated[index] = prefix + " " + frame.hex()
        bad(label, ("\n".join(mutated) + "\n").encode())
    for label, old, new in (
        ("Studio-error-exit", "EXIT 103 0 102 0 1 1 1", "EXIT 103 9 102 0 1 1 1"),
        ("helper-error-exit", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 9 1 1 1"),
        ("Job-still-active", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 0 0 1 1"),
        ("journal-still-pending", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 0 1 0 1"),
        ("changed-selection", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 0 1 1 0"),
        ("old-ticket-permit", "APPLY_PERMIT 3", "APPLY_PERMIT 1"),
        ("old-ticket-apply", "APPLY_START 3", "APPLY_START 1")):
        bad(label, raw.replace(old.encode(), new.encode()))
    for label, order in (("exit-before-EOF", lines[:15] + [lines[16], lines[15]] + lines[17:]),
        ("write-before-permit", lines[:17] + [lines[18], lines[17]]),
        ("duplicate-permit", lines[:18] + [lines[17]] + lines[18:]),
        ("extra-apply", lines + [lines[18]]), ("unrelated-request", lines[:9] + [lines[3]] + lines[9:])):
        bad(label, ("\n".join(order) + "\n").encode())
    bad("cancel-is-not-full-return", cancelled)
    bad("full-return-is-not-cancel", raw, complete=False)
    # A direct happy return cannot silently stand in for the ordinary Cancel
    # proof, nor may a cancelled ticket be accepted by the happy reader.
    direct_raw, direct_expected = synthetic_trace(cancelled=False)
    direct = direct_trace(direct_raw, direct_expected)
    exact(direct["requests"], [(2, 1, 0), (4, 2, 1)], "one explicit Begin/Commit")
    direct_lines = direct_raw.decode().splitlines()
    direct_trace(("\n".join(direct_lines[:8] + direct_lines[9:]) + "\n").encode(), direct_expected)
    failures.append(rejects(lambda: direct_trace(raw, expected), "happy-rejects-cancel-route"))
    failures.append(rejects(lambda: prepared_trace(direct_raw, direct_expected), "dirty-rejects-no-Cancel"))
    failures.append(rejects(lambda: prepared_trace(direct_raw, direct_expected, complete=False), "dirty-cancel-prefix-rejects-direct"))
    for label, index in (("BOOT", 1), ("initial-status", 2), ("Begin", 3), ("Grant", 4), ("Busy", 5),
                        ("Commit", 6), ("Commit-ACK", 7), ("EOF", 9), ("EXIT", 10), ("permit", 11), ("apply", 12)):
        data = ("\n".join(direct_lines[:index] + direct_lines[index+1:]) + "\n").encode()
        failures.append(rejects(lambda data=data: direct_trace(data, direct_expected), "direct-missing-" + label))
    for label, index, offset, data in (
        ("foreign-current", 3, 56, b"z"), ("foreign-offer", 6, 96, b"z"),
        ("Commit-replayed-Begin", 6, 88, struct.pack("<Q", 1)),
        ("Commit-foreign-ticket", 6, 152, struct.pack("<Q", 3)),
        ("ACK-foreign-ticket", 7, 152, struct.pack("<Q", 3)),
        ("Commit-became-Cancel", 6, 10, struct.pack("<H", 3)),
        ("Busy-became-Available", 5, 160, b"\x01\0")):
        changed = direct_lines.copy(); prefix, encoded = changed[index].split(" ")
        frame = bytearray.fromhex(encoded); frame[offset:offset+len(data)] = data
        changed[index] = prefix + " " + frame.hex()
        candidate = ("\n".join(changed) + "\n").encode()
        failures.append(rejects(lambda candidate=candidate: direct_trace(candidate, direct_expected), "direct-" + label))
    for label, old, new in (
        ("Studio-error-exit", "EXIT 103 0 102 0 1 1 1", "EXIT 103 9 102 0 1 1 1"),
        ("helper-error-exit", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 9 1 1 1"),
        ("Job-still-active", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 0 0 1 1"),
        ("journal-pending", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 0 1 0 1"),
        ("changed-snapshot", "EXIT 103 0 102 0 1 1 1", "EXIT 103 0 102 0 1 1 0"),
        ("wrong-permit", "APPLY_PERMIT 1", "APPLY_PERMIT 3"),
        ("wrong-apply", "APPLY_START 1", "APPLY_START 3")):
        candidate = direct_raw.replace(old.encode(), new.encode())
        failures.append(rejects(lambda candidate=candidate: direct_trace(candidate, direct_expected), "direct-" + label))
    for label, order in (("exit-before-EOF", direct_lines[:9] + [direct_lines[10], direct_lines[9]] + direct_lines[11:]),
                        ("write-before-permit", direct_lines[:11] + [direct_lines[12], direct_lines[11]]),
                        ("duplicate-apply", direct_lines + [direct_lines[12]])):
        candidate = ("\n".join(order) + "\n").encode()
        failures.append(rejects(lambda candidate=candidate: direct_trace(candidate, direct_expected), "direct-" + label))
    for name in ("page_abandon_exercised", "page_abandon_native", "ordinary_dirty_close_cancel", "full_owner_acceptance", "physical_audio", "release_accepted"):
        altered = dict(CLAIMS, open_items=OPEN_ITEMS)
        altered[name] = True
        failures.append(rejects(lambda a=altered: flags(a), "overclaim-" + name))
    failures.append(rejects(lambda: flags(dict(CLAIMS, open_items=[])), "hidden-cancellation-gaps"))
    failures.append(rejects(lambda: flags(dict(CLAIMS, open_items=OPEN_ITEMS, abandon={})), "false-abandon-evidence"))
    failures.append(rejects(lambda: flags(dict(CLAIMS, open_items=OPEN_ITEMS, cancel_trace={})), "false-cancel-trace"))
    parser_pins = dict(schema=PIN_SCHEMA, slots={s: dict(commit=c * 40, portable_sha256=c * 64,
        run_id=i, run_attempt=1, sequence=i) for s, c, i in (("A", "1", 1), ("B", "2", 2))})
    pins_value(parser_pins)
    for key in ("commit", "portable_sha256", "run_id", "sequence"):
        altered = copy.deepcopy(parser_pins)
        altered["slots"]["B"][key] = altered["slots"]["A"][key]
        failures.append(rejects(lambda a=altered: pins_value(a), "same-release-" + key))
    for name, value in (("zero-sequence", 0), ("overflow-sequence", 2**64), ("bool-sequence", True)):
        altered = copy.deepcopy(parser_pins)
        altered["slots"]["B"]["sequence"] = value
        failures.append(rejects(lambda a=altered: pins_value(a), name))
    # These tiny bytes exercise ordering/coverage only. They never pass Portable
    # inspection and are never written to the source-frozen input pin path.
    with tempfile.TemporaryDirectory(prefix="pianino-owner-return-parser-") as temporary:
        folder = Path(temporary)
        def file(name, data):
            path = folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            return dict(file=name, bytes=len(data), sha256=digest(data))
        package = SimpleNamespace(sha256="2" * 64, raw=b"parser-only-not-a-zip",
            files={name: b"small parser fixture" for name in common.CURRENT_PAYLOAD_ORDER})
        signed = dict(public=file("key", b"test key"), envelopes=[dict(name="B",
            manifest=file("manifest", b"test manifest"), signature=file("signature", b"test signature"))])
        # publication_order reads retained signer paths under signatures/.
        (folder / "signatures").mkdir()
        for name in ("key", "manifest", "signature"):
            (folder / "signatures" / name).write_bytes((folder / name).read_bytes())
        directories, payloads = birth_paths(package)
        prefix = "packages/" + package.sha256
        payloads.update({prefix + "/portable.zip": package.raw, prefix + "/portable.zip.key": b"test key",
            prefix + "/portable.zip.pnup4": b"test manifest", prefix + "/portable.zip.sig": b"test signature"})
        doc = dict(installation_root="C:\\test\\new", B_creation_times=[dict(path=n, api="GetFileTime",
            actual_path=str(PureWindowsPath("C:\\test\\new") / PureWindowsPath(n)), directory=n in directories,
            attributes=16 if n in directories else 32, bytes=0 if n in directories else len(payloads[n]), created_100ns=1000)
            for n in sorted(directories | payloads.keys())])
        processes = dict(studio=dict(exited_100ns=990), helper=dict(exited_100ns=999), update_helper=dict(created_100ns=1001))
        exact(len(doc["B_creation_times"]), 22, "full fifteen-file plus transport publication inventory")
        publication_order(doc, processes, {"B": package}, signed, folder)
        for label, change in (
            ("early-first-B-directory", lambda d: d["B_creation_times"][0].update(created_100ns=998)),
            ("late-B-object", lambda d: d["B_creation_times"][-1].update(created_100ns=1002)),
            ("missing-B-object", lambda d: d["B_creation_times"].pop()),
            ("wrong-B-handle-path", lambda d: d["B_creation_times"][0].update(actual_path="C:\\foreign")),
            ("reparse-publication", lambda d: d["B_creation_times"][0].update(attributes=0x410)),
            ("wrong-B-byte-count", lambda d: d["B_creation_times"][-1].update(bytes=999)),
            ("wrong-timestamp-API", lambda d: d["B_creation_times"][0].update(api="mtime"))):
            altered = copy.deepcopy(doc); change(altered)
            failures.append(rejects(lambda a=altered: publication_order(a, processes, {"B": package}, signed, folder), label))
        profiles = [dict(stage=stage, files=[dict(path=name, **file(f"profiles/{stage}/{name}", data))
                    for name, data in sorted(setup.fixture_files().items())]) for stage in RETURN_PROFILE_STAGES]
        profile_evidence(folder, profiles)
        for name in (setup.REVIEW_FILE, setup.UPDATES_FILE):
            altered = copy.deepcopy(profiles)
            rows = altered[4]["files"]
            original = next(r for r in rows if r["path"] == name)
            changed = common.load_file(folder, original) + b"x"
            original.update(file("tampered-" + digest(name.encode()), changed))
            failures.append(rejects(lambda a=altered: profile_evidence(folder, a), "changed-preserved-" + Path(name).name))
        altered = copy.deepcopy(profiles); altered.pop(4)
        failures.append(rejects(lambda: profile_evidence(folder, altered), "missing-before-return-profile-checkpoint"))
        pins = parser_pins["slots"]
        inventory = dict(storage=[dict(stage=s, releases=sorted(pins[x]["portable_sha256"] for x in ("A" if i < 4 else "AB")),
            packages=sorted(pins[x]["portable_sha256"] for x in ("A" if i < 4 else "AB")), work=[]) for i, s in enumerate(RETURN_STORAGE_STAGES)])
        storage_evidence(inventory, pins)
        altered = copy.deepcopy(inventory); altered["storage"][3]["releases"].append(pins["B"]["portable_sha256"])
        failures.append(rejects(lambda: storage_evidence(altered, pins), "before-return-published-B"))
        # Hand-authored append-only ledger boundaries retain the unchanged live
        # A intent immediately before its only explicit Restart.
        packages = {s: SimpleNamespace(raw=s.encode(), inventory_sha256=c * 64)
                    for s, c in (("A", "3"), ("B", "4"))}
        processes = dict(first_studio=dict(pid=111), update_studio=dict(pid=222))
        a, b = (pins[s]["portable_sha256"] for s in "AB")
        nonce = lambda n: f"{n:032x}"
        launch = lambda s, n, kind: f"PNLAUNCH2 {pins[s]['portable_sha256']} {nonce(n)} {kind}\n".encode()
        trial = lambda s, n, event, process, key: f"PNTRIAL1 {pins[s]['portable_sha256']} {n} {process} {nonce(key)} {event}\n".encode()
        deployment = lambda n, event, s: (f"PNDEPLOY1 {n} {event} " + " ".join(setup.release_fields(s, pins, packages)) + "\n").encode()
        first = {"profile.identity": b"PNPROFILE1 " + b"5" * 64 + b"\n",
                 a + ".0.trial": trial("A", 0, "Started", 111, 1), "launch.pending": launch("A", 1, "Trial")}
        ready_a = {**first, a + ".1.trial": trial("A", 1, "Ready", 111, 1)}
        accepted_a = {k: v for k, v in ready_a.items() if k != "launch.pending"}
        accepted_a.update({"deployment.enabled": deployment(0, "Initialize", "A"), "deployment-00000000.record": deployment(0, "Initialize", "A")})
        owned_a = {**accepted_a, "launch.pending": launch("A", 2, "Accepted")}
        waiting_b = {**accepted_a, "deployment-00000001.record": deployment(1, "Offer", "B"),
                     b + ".0.trial": trial("B", 0, "Started", 222, 3), "launch.pending": launch("B", 3, "Trial")}
        ready_b = {**waiting_b, b + ".1.trial": trial("B", 1, "Ready", 222, 3), "deployment-00000002.record": deployment(2, "Activate", "B")}
        accepted_b = {k: v for k, v in ready_b.items() if k != "launch.pending"}
        rolled_back = {**accepted_b, "deployment-00000003.record": deployment(3, "Rollback", "B")}
        state_bytes = dict(zip(RETURN_STATE_STAGES, (first, ready_a, accepted_a, accepted_a, owned_a, owned_a,
            waiting_b, ready_b, accepted_b, rolled_back, {**rolled_back, "launch.pending": launch("A", 4, "Accepted")}, rolled_back, rolled_back)))
        def state_document(data, prefix):
            return dict(states=[dict(stage=stage, files=[dict(path=name, **file(prefix + "/" + stage + "/" + name, body))
                for name, body in sorted(data[stage].items())]) for stage in RETURN_STATE_STAGES])
        state_evidence(folder, state_document(state_bytes, "ledger-valid"), pins, packages, processes)
        mutations = (
            ("B-trial-before-owned-return", lambda d: d["A-accepted"].update({b + ".0.trial": trial("B", 0, "Started", 222, 3)})),
            ("before-return-changed-live-intent", lambda d: d["A-before-return"].update({"launch.pending": launch("A", 5, "Accepted")})),
            ("before-return-offered-B", lambda d: d["A-before-return"].update({"deployment-00000001.record": deployment(1, "Offer", "B")})),
            ("early-B-ready", lambda d: d["B-first-waiting"].update({b + ".1.trial": trial("B", 1, "Ready", 222, 3)})),
            ("reused-rollback-launch", lambda d: d["rollback-waiting"].update({"launch.pending": launch("A", 2, "Accepted")})),
            ("uncleared-final-journal", lambda d: d["final"].update({"launch.pending": launch("A", 4, "Accepted")})),
            ("rollback-lost-original-trial", lambda d: d["final"].pop(a + ".1.trial")),
            ("rollback-reset-floor", lambda d: d["final"].pop("deployment-00000001.record")),
        )
        for label, mutate in mutations:
            changed = copy.deepcopy(state_bytes)
            # Shared stages deliberately represent identical bytes, not aliasing
            # receipt objects; break aliases before one negative mutation.
            changed = {k: dict(v) for k, v in changed.items()}
            mutate(changed)
            evidence = state_document(changed, label)
            failures.append(rejects(lambda v=evidence: state_evidence(folder, v, pins, packages, processes), label))
    require(len(failures) == len(set(failures)), "duplicate negative-control name")
    return dict(passed=True, negative_controls=len(failures), rejected=failures,
                fixture_only=True, native_executed=False, input_pins_created=False)


def negative_controls(path, commit):
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    verify_document(path.parent, value, commit)
    cases = (
        ("missing-client-bootstrap", lambda v: v["accessibility"].pop("client_startup")),
        ("client-bootstrap-over-budget", lambda v: v["accessibility"]["client_startup"].update(startup_ms=45001)),
        ("client-bootstrap-not-ready", lambda v: v["accessibility"]["client_startup"].update(ready=False)),
        ("false-native-page-abandon", lambda v: v.update(page_abandon_native=True)),
        ("false-page-abandon-evidence", lambda v: v.update(abandon={})),
        ("false-ordinary-dirty-close", lambda v: v.update(ordinary_dirty_close_cancel=True)),
        ("false-full-owner-acceptance", lambda v: v.update(full_owner_acceptance=True)),
        ("missing-ordinary-open-item", lambda v: v.update(open_items=[])),
        ("second-Restart-action", lambda v: v["native_actions"].append(copy.deepcopy(v["native_actions"][0]))),
        ("wrong-live-owner", lambda v: v["panels"][0]["bridge"].update({"2": 999})),
        ("foreign-Updates-HWND", lambda v: v["panels"][0]["panel"].update(owner_hwnd=v["setup_hwnd"])),
        ("prepared-owner-old-implicit-close", lambda v: v["panels"][0]["panel"]["controls"]["1014"].update(
            text="Мастер подготовил проверенное обновление. Оно будет применено после закрытия Studio.")),
        ("prepared-owner-empty-explanation", lambda v: v["panels"][0]["panel"]["controls"]["1014"].update(text="")),
        ("prepared-owner-no-offer-explanation", lambda v: v["panels"][0]["panel"]["controls"]["1014"].update(text=handoff.OWNER_AVAILABLE)),
        ("wrong-search-destination", lambda v: v["openings"][0]["search_values"].update({"137": 6})),
        ("B-write-before-helper-exit", lambda v: v["B_creation_times"][0].update(created_100ns=v["processes"][3]["exited_100ns"] - 1)),
        ("missing-B-object-time", lambda v: v["B_creation_times"].pop()),
        ("dropped-previous-release", lambda v: v["retained"]["release_directories"].pop()),
        ("missing-PNREVIEW", lambda v: v["profile_inventories"][4]["files"].remove(next(r for r in v["profile_inventories"][4]["files"] if r["path"] == setup.REVIEW_FILE))),
    )
    rejected = []
    for label, mutate in cases:
        altered = copy.deepcopy(value); mutate(altered)
        rejected.append(rejects(lambda a=altered: verify_document(path.parent, a, commit), label))
    return dict(passed=True, negative_controls=len(rejected), rejected=rejected, native_executed=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--signature-inputs", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    for name in ("proof", "pins", "a-zip", "b-zip", "output"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.self_test:
        result = self_test()
    elif args.signature_inputs:
        require(all((args.pins, args.a_zip, args.b_zip, args.output, args.commit)), "two real Portable signing arguments required")
        pins, packages = inputs(args.pins, args.a_zip, args.b_zip)
        result = signature_inputs(pins, packages, args.commit)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(result, stream, ensure_ascii=False, indent=2, allow_nan=False)
            stream.write("\n")
    else:
        require(args.proof and args.commit, "prepared-return readback arguments required")
        result = verify(args.proof, args.commit)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()

