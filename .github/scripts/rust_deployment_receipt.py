"""Independent readback of the current Rust multi-update installation journal.

No execution, publisher authority, user playlist or production installation.
The original inner Portable bytes, ephemeral signatures, actual child replies,
durable records, native frames and retained profile are all checked separately.
"""
import argparse
import copy
import json
from pathlib import Path
import re
import sys
from types import SimpleNamespace

import rust_candidate_receipt as common

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "Release3187Package"))
import rust_contract as contract

require, exact, digest = common.require, common.exact, common.digest
SOURCE_FILES = tuple(dict.fromkeys((
    ".github/scripts/rust_deployment_receipt.py", ".github/scripts/rust_deployment_trial.py",
    ".github/scripts/rust_deployment_signatures.ps1", ".github/workflows/pianino-rust-deployment.yml",
    "Release3187Package/rust_deployment_inputs.json", *common.SOURCE_FILES,
)))
RELEASE_SCHEMAS = (contract.LEGACY_SCHEMA, contract.CURRENT_SCHEMA)
RELEASE_STAGES = ("staged", "main-final", "failed-B-cleanup", "failures-final")
TRIALS = (
    ("chain-A", "main", "A", "first", "Accepted"),
    ("chain-B", "main", "B", "install-first", "Accepted"),
    ("chain-C", "main", "C", "install-first", "Accepted"),
    ("chain-rollback-B", "main", "B", "launch-installed", "PreviouslyAccepted"),
    ("failure-A", "failures", "A", "first", "Accepted"),
    ("failure-B-first", "failures", "B", "install-first", "RetryManually"),
    ("failure-B-retry", "failures", "B", "install-retry", "Previous"),
    ("failure-C", "failures", "C", "install-first", "Accepted"),
    ("failure-rollback-A", "failures", "A", "launch-installed", "PreviouslyAccepted"),
)
EVENTS = {
    "main": [("Initialize", "A"), ("Offer", "B"), ("Activate", "B"),
             ("Offer", "C"), ("Activate", "C"), ("Rollback", "C")],
    "failures": [("Initialize", "A"), ("Offer", "B"), ("Reject", "B"),
                 ("Offer", "C"), ("Activate", "C"), ("Rollback", "C")],
}
COMMANDS = (
    ("initialize", "install-init", 0), ("offer-B", "offer-installed", 0),
    ("select-B", "select-installed", 0), ("offer-C", "offer-installed", 0),
    ("select-C", "select-installed", 0), ("rollback-C", "rollback-installed", 0),
    ("reject-old-single-C", "run-accepted", 3), ("reject-replay-C", "offer-installed", 3),
    ("reject-resequence-C", "offer-installed", 3), ("reject-resequence-B", "offer-installed", 3),
    ("reject-stale-current", "offer-installed", 3), ("reject-reinitialize", "install-init", 3),
    ("reject-retired-launch", "launch-installed", 3),
    ("failure-initialize", "install-init", 0), ("failure-offer-B", "offer-installed", 0),
    ("failure-reject-replay", "offer-installed", 3),
    ("failure-reject-floor", "offer-installed", 3),
    ("failure-reject-old-path", "first", 3), ("failure-offer-C", "offer-installed", 0),
    ("failure-rollback-C", "rollback-installed", 0),
)


def pins_value(value):
    exact(set(value), {"schema", "slots"}, "pin root keys")
    exact(value["schema"], "pianino.rust-deployment.inputs.v1", "pin schema")
    exact(set(value["slots"]), {"A", "B", "C"}, "three real releases")
    releases = value["slots"]
    for slot, row in releases.items():
        exact(set(row), {"commit", "portable_sha256", "run_id", "run_attempt", "sequence"}, "pin keys " + slot)
        common.identity(row["commit"], 40)
        common.identity(row["portable_sha256"])
        for name in ("run_id", "run_attempt", "sequence"):
            require(type(row[name]) is int and 0 < row[name] < 2 ** 64, "invalid pin " + name)
    require(releases["A"]["sequence"] < releases["B"]["sequence"] < releases["C"]["sequence"],
            "three sequences do not increase")
    for field in ("commit", "portable_sha256", "run_id"):
        require(len({row[field] for row in releases.values()}) == 3, "three distinct real inputs required: " + field)
    return releases


def inputs(pins_path, paths):
    pin_document = common.parse_json(contract.bounded_file(pins_path, 8192))
    pins = pins_value(pin_document)
    portable = {}
    for slot in "ABC":
        raw = contract.bounded_file(paths[slot])
        row = pins[slot]
        item = contract.inspect_portable(raw, row["portable_sha256"], row["commit"])
        release_inventory(item)
        portable[slot] = item
    return pin_document, portable


def release_inventory(portable, actual=None):
    """Bind one complete release to its declared versioned inventory."""
    require(portable.schema in RELEASE_SCHEMAS, "unsupported deployment Portable schema")
    order = common.payload_order(portable.files, portable.schema)
    exact(portable.inventory_sha256, common.inventory(portable.files, portable.schema),
          "independent versioned deployment inventory")
    if actual is None:
        actual = portable.files
    exact(actual, portable.files, "unchanged complete deployment release")
    return dict(schema=portable.schema, inventory_sha256=common.inventory(actual, portable.schema),
                files=[dict(path=name, bytes=len(actual[name]), sha256=digest(actual[name]))
                       for name in order])


def release_evidence(folder, checkpoints, retained, portable):
    """Recheck bytes after both rollback routes and failed-child cleanup."""
    exact(set(portable), set("ABC"), "three retained deployment identities")
    expected = {slot: release_inventory(portable[slot]) for slot in "ABC"}
    exact(checkpoints, [dict(stage=stage, slots=expected) for stage in RELEASE_STAGES],
          "exact complete release checkpoint coverage")
    exact(set(retained), set("ABC"), "all three retained release slots")
    for slot, value in expected.items():
        prefix = "retained/Studio-" + slot + "/"
        exact(retained[slot], dict(value, files=[dict(row, file=prefix + row["path"])
                                               for row in value["files"]]),
              "retained release metadata " + slot)
        common.retained_files(Path(folder) / "retained" / ("Studio-" + slot),
                              portable[slot].files, portable[slot].schema)
    return expected


def signature_inputs(pin_document, portable, commit):
    common.identity(commit, 40)
    pins = pins_value(pin_document)
    packets = []
    for name, slot, sequence in (
        *((s, s, pins[s]["sequence"]) for s in "ABC"),
        ("C-resequence", "C", pins["C"]["sequence"] + 1),
        ("B-resequence", "B", pins["C"]["sequence"] + 2),
        ("C-regressive", "C", pins["B"]["sequence"]),
    ):
        item = portable[slot]
        release_inventory(item)
        fields = ["PNUP4", "PianinoStudio.Rust", "windows-x86_64", "internal-test", "portable",
                  "3.18.7", "RSA3072-SHA256-PKCS1", "@ANCHOR@", str(sequence),
                  item.source_commit, str(len(item.raw)), item.sha256, item.inventory_sha256, ""]
        packets.append(dict(name=name, slot=slot, fields=fields))
    return dict(schema="pianino.rust-deployment.signature-inputs.v1", commit=commit,
                pins=pin_document, packets=packets)


def signatures(folder, pin_document, portable, commit):
    document = common.parse_json(contract.bounded_file(folder / "deployment-signatures.json", 32768))
    for name, expected in dict(schema="pianino.rust-deployment.signatures.v1", commit=commit,
                               publisher_key_used=False, private_key_exported=False,
                               outer_packages_signed=False, release_accepted=False).items():
        exact(document.get(name), expected, "signature " + name)
    public = common.load_file(folder, document["public"], 384)
    require(len(public) == 384, "RSA3072 modulus length")
    prepared = common.parse_json(common.load_file(folder, document["input"]))
    expected = signature_inputs(pin_document, portable, commit)
    exact(prepared, expected, "signed input provenance")
    require(len(document["envelopes"]) == len(expected["packets"]) == 6, "signature scope incomplete")
    anchor = digest(public)
    for row, packet in zip(document["envelopes"], expected["packets"]):
        exact({key: row[key] for key in ("name", "slot")},
              {key: packet[key] for key in ("name", "slot")}, "signed identity")
        body = common.load_file(folder, row["manifest"], 1024)
        original = "\n".join(anchor if v == "@ANCHOR@" else v for v in packet["fields"]).encode("ascii")
        exact(body, original, "exact signed PNUP4 bytes")
        common.verify_rsa(public, body, common.load_file(folder, row["signature"], 384))
    return document


def release_fields(slot, pins, portable):
    return [str(pins[slot]["sequence"]), pins[slot]["commit"], str(len(portable[slot].raw)),
            pins[slot]["portable_sha256"], portable[slot].inventory_sha256]


def replay(files, pins, portable):
    """Parse exact on-disk records independently of the native implementation."""
    require(re.fullmatch(rb"PNPROFILE1 [0-9a-f]{64}\n", files.get("profile.identity", b"")),
            "profile identity missing")
    trials = {s: [] for s in "ABC"}
    updates = []
    allowed = {"profile.identity", "launch.pending", "deployment.enabled"}
    for name, raw in sorted(files.items()):
        if name in allowed:
            continue
        trial = re.fullmatch(r"([0-9a-f]{64})\.([0-3])\.trial", name)
        update = re.fullmatch(r"deployment-([0-9]{8})\.record", name)
        if trial:
            package, index = trial.groups()
            slots = [s for s in "ABC" if pins[s]["portable_sha256"] == package]
            require(len(slots) == 1, "trial package unknown")
            match = re.fullmatch(rb"PNTRIAL1 ([0-9a-f]{64}) ([0-3]) ([1-9][0-9]*) ([0-9a-f]{32}) (Started|Ready|EarlyExit)\n", raw)
            require(match is not None, "trial bytes malformed")
            p, i, pid, nonce, event = [v.decode("ascii") for v in match.groups()]
            require((p, i) == (package, index) and int(nonce, 16) != 0, "trial binding differs")
            common.pid(int(pid))
            trials[slots[0]].append((int(index), int(pid), nonce, event))
        elif update:
            index = int(update[1])
            parts = raw.decode("ascii").split()
            require(len(parts) == 8 and parts[0:2] == ["PNDEPLOY1", str(index)], "deployment record malformed")
            choices = [s for s in "ABC" if parts[3:] == release_fields(s, pins, portable)]
            require(len(choices) == 1 and raw == (" ".join(parts) + "\n").encode("ascii"),
                    "deployment record changes authenticated release identity")
            updates.append((index, parts[2], choices[0]))
        else:
            raise ValueError("unrecognized durable record " + name)
    routes = {}
    for slot, records in trials.items():
        records.sort()
        require([r[0] for r in records] == list(range(len(records))), "trial record gap")
        accepted, nonces = False, set()
        for index, process, nonce, event in records:
            require(not accepted, "trial appended after Ready")
            if index % 2 == 0:
                require(event == "Started" and nonce not in nonces, "trial starts out of order")
                nonces.add(nonce)
            else:
                require(records[index - 1][1:3] == (process, nonce) and event in ("Ready", "EarlyExit"),
                        "trial reply belongs to another process")
                accepted = event == "Ready"
        routes[slot] = ("Accepted" if accepted else "Waiting" if len(records) % 2 else
                        "Trial" if not records else "RetryManually" if len(records) == 2 else "Previous")
    active = candidate = None
    history, seen, floor = [], set(), 0
    require((files.get("deployment.enabled") == files.get("deployment-00000000.record") and bool(updates))
            if "deployment.enabled" in files else not updates, "partial deployment initialization")
    for expected, (index, action, slot) in enumerate(updates):
        require(index == expected, "deployment record gap")
        if action == "Initialize":
            require(index == 0 and active is None and routes[slot] == "Accepted", "unaccepted initialization")
            active, floor = slot, pins[slot]["sequence"]
            seen.add(slot)
        elif action == "Offer":
            require(active is not None and candidate is None and slot not in seen
                    and pins[slot]["sequence"] > floor, "replayed or regressive offer")
            candidate, floor = slot, pins[slot]["sequence"]
            seen.add(slot)
        elif action == "Activate":
            require(slot == candidate and routes[slot] == "Accepted", "unacknowledged activation")
            history.append(active)
            active, candidate = slot, None
        elif action == "Reject":
            require(slot == candidate and routes[slot] == "Previous", "rejection without two real exits")
            candidate = None
        elif action == "Rollback":
            require(slot == active and candidate is None and history, "rollback has no verified fallback")
            active = history.pop()
            require(routes[active] == "Accepted", "fallback is unaccepted")
        else:
            raise ValueError("unknown deployment event")
    if "launch.pending" in files:
        pending = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", files["launch.pending"])
        require(pending is not None and int(pending[2], 16) != 0, "malformed native launch intent")
        digest_ = pending[1].decode("ascii")
        known = [s for s in "ABC" if pins[s]["portable_sha256"] == digest_]
        require(len(known) == 1, "launch intent references unknown release")
        if pending[3] == b"Trial":
            require(trials[known[0]] and trials[known[0]][-1][2] == pending[2].decode("ascii"), "launch nonce differs")
    return dict(active=active, previous=history[-1] if history else None,
                pending=candidate, floor=floor, events=[(a, s) for _, a, s in updates],
                trials=trials, routes=routes)


def verified(slot, pins, sequence=None):
    row = pins[slot]
    return f"VERIFIED {sequence or row['sequence']} {row['commit']} {row['portable_sha256']}"


def installed(state, pins):
    package = lambda slot: "-" if slot is None else pins[slot]["portable_sha256"]
    return (f"INSTALLED {package(state['active'])} {pins[state['active']]['sequence']} {state['floor']} "
            f"{package(state['previous'])} {package(state['pending'])}")


def invocation(argv, mode, envelopes, journal):
    require(type(argv) is list and all(type(a) is str for a in argv), "native argv missing")
    require(common.basename(argv[0]) == "deployment-supervisor.exe" and argv[1] == mode,
            "native helper or mode differs")
    require(common.basename(argv[2]) == "journal-" + journal and common.basename(argv[3]) == "Profile",
            "native journal or profile differs")
    if len(envelopes) == 1:
        exact(len(argv), 10, "single-slot argv length")
        slot, = envelopes
        exact([common.basename(p) for p in argv[4:9]], ["Studio-" + slot[0], "deployment-public.bin",
              "deployment-" + slot + ".manifest", "deployment-" + slot + ".sig", "portable-" + slot[0] + ".zip"],
              "single-slot pinned paths")
        exact(argv[9], "0", "read-only manifest lower bound; durable journal carries the update floor")
    else:
        exact(len(argv), 13, "two-slot argv length")
        exact(common.basename(argv[4]), "deployment-public.bin", "pair authority")
        for slot, at in zip(envelopes, (5, 9)):
            exact([common.basename(p) for p in argv[at:at + 4]], ["Studio-" + slot[0],
                  "deployment-" + slot + ".manifest", "deployment-" + slot + ".sig", "portable-" + slot[0] + ".zip"],
                  "two-slot pinned paths")


def verify_compiler(raw):
    lines = raw.decode("utf-8-sig").splitlines()
    require(lines and lines[0].split()[:2] == ["rustc", "1.88.0"]
            and "host: x86_64-pc-windows-msvc" in lines,
            "native helper compiler identity differs")


def verify(path, commit):
    folder = path.parent
    document = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    flags = dict(schema="pianino.rust-deployment.native.v1", commit=commit, passed=True,
                 synthetic_profile=True, profile_songs=1, user_playlist_used=False,
                 inference=False, physical_audio=False, physical_input=False,
                 publisher_signature_verified=False, outer_packages_signed=False,
                 production_installer=False, release_accepted=False)
    for key, value in flags.items():
        exact(document.get(key), value, "native receipt " + key)
    common.identity(commit, 40)
    pin_document = common.parse_json(common.load_file(folder, document["pins"]))
    pins = pins_value(pin_document)
    exact(document["inputs"].keys(), pins.keys(), "input keys")
    portable = {}
    for slot, row in document["inputs"].items():
        raw = common.load_file(folder, row, contract.MAX_ZIP)
        portable[slot] = contract.inspect_portable(raw, pins[slot]["portable_sha256"], pins[slot]["commit"])
    release_slots = release_evidence(folder, document["release_checkpoints"],
                                     document["retained_releases"], portable)
    exact(document["work_cleanup"], dict(scope="owned-deployment-work", removed=True),
          "bounded synthetic deployment work cleanup")
    signatures(folder / "signatures", pin_document, portable, commit)
    sources = document["source_manifest"]
    exact([r["path"] for r in sources], list(SOURCE_FILES), "transitive proof sources")
    for row in sources:
        raw = common.load_file(folder, row)
        require(row["file"] == "source/" + row["path"], "source path rebound")
        exact(raw, (ROOT / row["path"]).read_bytes(), "frozen source " + row["path"])
    exact(common.parse_json((folder / "source/Release3187Package/rust_deployment_inputs.json").read_bytes()),
          pin_document, "versioned input pins")
    helper = common.load_file(folder, document["helper"], 32 << 20)
    require(helper.startswith(b"MZ"), "native helper PE missing")
    verify_compiler(common.load_file(folder, document["compiler"], 16384))
    require(not document.get("process_failures"), "native cleanup failed")
    states = {}
    file_states = {}
    for row in document["states"]:
        require(row["stage"] not in states, "duplicate state stage")
        values = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        require(len(values) == len(row["files"]), "duplicate state file")
        states[row["stage"]] = replay(values, pins, portable)
        file_states[row["stage"]] = values
    expected_states = {label + ending for label, *_ in TRIALS for ending in ("-waiting", "-finished")}
    expected_states.update(label for label, *_ in COMMANDS)
    expected_states.update(("main-final", "failures-final"))
    exact(set(states), expected_states, "exact durable snapshot coverage")
    require(len({values["profile.identity"] for values in file_states.values()}) == 1,
            "deployment journal silently changed its profile")
    for journal, expected in EVENTS.items():
        state = states[journal + "-final"]
        exact(state["events"], expected, journal + " installation history")
        exact(state["active"], "B" if journal == "main" else "A", journal + " restored version")
        exact(state["floor"], pins["C"]["sequence"], journal + " permanent release floor")
        exact(state["pending"], None, journal + " pending candidate")
        require("launch.pending" not in file_states[journal + "-final"], "owned launch still active")
    exact([(r["label"], r["journal"], r["slot"], r["mode"], r["terminal"]) for r in document["trials"]],
          list(TRIALS), "real native trial sequence")
    trials = {r["label"]: r for r in document["trials"]}
    nonces = set()
    for row in trials.values():
        label, slot = row["label"], row["slot"]
        invocation(row["argv"], row["mode"], [slot], row["journal"])
        process = common.pid(row["pid"])
        require(row["helper_exit_code"] == 0 and row["application_ci_mode"] is True,
                "native trial did not complete")
        exact(row["image_sha256"], digest(portable[slot].files["Pianino_Studio.exe"]), "actual launched PE")
        stdout = common.load_file(folder, row["stdout"], 8192).decode("ascii").splitlines()
        exact(common.load_file(folder, row["stderr"], 8192), b"", "native stderr")
        exact(stdout[0], verified(slot, pins), "trial verified identity")
        waiting = states[label + "-waiting"]
        finished = states[label + "-finished"]
        offset = 2 if row["mode"] == "launch-installed" else 1
        if offset == 2:
            exact(stdout[1], installed(waiting, pins), "launch current selection")
            exact(waiting["active"], slot, "ordinary installed launch")
            exact(waiting["routes"][slot], "Accepted", "ordinary launch lacks prior acceptance")
        elif row["mode"] != "first":
            exact(waiting["pending"], slot, "offered candidate before Ready")
            require(waiting["active"] != slot, "pending window committed without Ready")
        if offset == 1:
            exact(waiting["routes"][slot], "Waiting", "window alone accepted a trial")
            attempt = waiting["trials"][slot][-1]
            exact((attempt[1], attempt[3]), (process, "Started"), "observed owned trial start")
        exact(stdout[offset], f"STARTED {process}", "actual child PID")
        if row["terminal"] == "Accepted":
            frame = common.load_file(folder, row["ready"], 256)
            parts = frame.decode("ascii").split()
            require(len(parts) == 7, "ready frame field count")
            common.ready_frame(frame, pins[slot]["portable_sha256"], process, parts[3])
            require(parts[3] not in nonces, "trial nonce reused")
            nonces.add(parts[3])
            exact(stdout[offset + 1:offset + 3], [frame.decode("ascii").strip(), "ACCEPTED"], "actual acknowledgement output")
            exact(finished["trials"][slot][-1][1:], (process, parts[3], "Ready"), "durable Ready binding")
            exact(waiting["trials"][slot][-1][1:3], (process, parts[3]), "Ready belongs to the observed pending attempt")
            if row["mode"] != "first":
                exact(finished["active"], slot, "successful installation activation")
            expected_tail = offset + 3
        elif row["terminal"] == "PreviouslyAccepted":
            require("ready" not in row, "ordinary start fabricated new trial")
            expected_tail = offset + 1
        else:
            exact(stdout[offset + 1], row["terminal"], "early exit policy")
            require(row["child_exit_code"] != 0 and "ready" not in row, "failed child reported acceptance")
            exact(finished["routes"][slot], row["terminal"], "durable early exit route")
            exact(finished["trials"][slot][-1][1:],
                  (process, waiting["trials"][slot][-1][2], "EarlyExit"), "early exit closes the actual observed attempt")
            expected_tail = offset + 2
        if row["terminal"] in ("Accepted", "PreviouslyAccepted"):
            exact(row["child_exit_code"], 0, "ordinary native exit")
        exact(stdout[expected_tail:], [f"EXIT {row['child_exit_code']}"], "child exit output")
    exact([(r["label"], r["mode"], r["exit_code"]) for r in document["commands"]], list(COMMANDS), "command coverage")
    for row in document["commands"]:
        invocation(row["argv"], row["mode"], row["envelopes"], row["journal"])
        stdout = common.load_file(folder, row["stdout"], 8192).decode("ascii").splitlines()
        stderr = common.load_file(folder, row["stderr"], 8192)
        state = states[row["label"]]
        envelope_names = row["envelopes"]
        expected = []
        for name in envelope_names:
            slot = name[0]
            extra = {"C-resequence": 1, "B-resequence": 2}.get(name)
            sequence = pins["C"]["sequence"] + extra if extra else (pins["B"]["sequence"] if name == "C-regressive" else None)
            expected.append(verified(slot, pins, sequence))
        if row["label"] == "reject-resequence-B":
            expected = []  # Equal inner packages are rejected before any selection/launch.
        if row["exit_code"] == 0:
            if row["mode"] == "install-init":
                expected.append("INITIALIZATION READY " + pins[envelope_names[0]]["portable_sha256"])
            exact(stdout, expected + [installed(state, pins)], "successful command output")
            exact(stderr, b"", "successful command diagnostic")
        else:
            exact(stdout, expected, "refused command verified inputs")
            require(stderr.startswith(b"PNUP4 refused:"), "refusal diagnostic missing")
            exact(file_states[row["label"]], file_states[row["before"]], "refusal changed durable installation")
    fixture = common.fixture_files()
    for row in document["profile_inventories"]:
        values = {r["path"]: common.load_file(folder, r) for r in row["files"]}
        exact(values, fixture, "preserved profile " + row["stage"])
    exact([r["stage"] for r in document["profile_inventories"]], ["initial", *(r[0] for r in TRIALS)], "profile snapshot coverage")
    expected_observations = []
    for label, _, slot, _, terminal in TRIALS:
        expected_observations.append((label + "-home", label, slot, False))
        if terminal in ("Accepted", "PreviouslyAccepted"):
            expected_observations.append((label + "-library", label, slot, True))
    exact(len(document["observations"]), len(expected_observations), "native observation coverage")
    for row, (step, label, slot, library) in zip(document["observations"], expected_observations):
        expected = dict(step=step, slot=slot, home=1, notes=0, frame=0, audio=0,
                        library_open=int(library), library_count=1 if library else -1,
                        library_rows=1 if library else -1, library_marked=1 if library else -1,
                        library_current=0 if library else -1, binding_error=0, bindings=[117, 115, 114],
                        pid=trials[label]["pid"], client=[960, 600])
        exact({key: row[key] for key in expected}, expected, "observed owned window")
    expected_exits = [(label, slot, trials[label]["pid"], 0) for label, _, slot, _, terminal in TRIALS
                      if terminal in ("Accepted", "PreviouslyAccepted")]
    exact([(r["label"], r["slot"], r["pid"], r["code"]) for r in document["clean_exits"]],
          expected_exits, "actual ordinary window closes")
    exact([r["file"] for r in document["captures"]], ["deployment-C-library.png", "deployment-rollback-B-library.png"], "actual native captures")
    for image, label in zip(document["captures"], ("chain-C", "chain-rollback-B")):
        require(image["pid"] == trials[label]["pid"] and image["capture"] == "PrintWindow-owned-client", "capture owner differs")
        raw = common.load_file(folder, image, 8 << 20)
        pixels = common.png(raw, image["width"], image["height"], "library-selected-one")
        exact({k: image[k] for k in pixels}, pixels, "native scene raster")
    return dict(passed=True, commit=commit, real_releases=3, native_launches=len(trials),
                commands=len(document["commands"]), durable_snapshots=len(states),
                profile_snapshots=len(document["profile_inventories"]), native_pngs=2,
                sequential_updates=2, rollback_preserves_high_water=True,
                release_schemas={slot: value["schema"] for slot, value in release_slots.items()},
                release_checkpoints=len(RELEASE_STAGES),
                retained_release_files=sum(len(value["files"]) for value in release_slots.values()),
                retained_font_assets=sum(row["path"].startswith("fonts/")
                                         for value in release_slots.values() for row in value["files"]),
                owned_work_removed=True,
                production_installer=False, publisher_trust=False, release_accepted=False)


def self_test():
    """Negative controls for false activation/floor claims, without native claims."""
    exact(RELEASE_SCHEMAS, (common.LEGACY_SCHEMA, common.CURRENT_SCHEMA),
          "independent deployment schema constants")
    require(len(SOURCE_FILES) == len(set(SOURCE_FILES)), "duplicate deployment source binding")
    for name in common.FONT_PAYLOAD_ORDER:
        source = "Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180/" + name.removeprefix("fonts/")
        require(source in SOURCE_FILES and (ROOT / source).is_file(), "missing font source closure")
    pins = {s: dict(sequence=i, commit=s.lower() * 40, portable_sha256=s.lower() * 64,
                    run_id=i, run_attempt=1) for i, s in enumerate("ABC", 1)}
    portable = {s: SimpleNamespace(raw=b"test-only", inventory_sha256="f" * 64) for s in "ABC"}
    base = {"profile.identity": b"PNPROFILE1 " + b"f" * 64 + b"\n"}
    for index, slot in enumerate("ABC", 1):
        package = pins[slot]["portable_sha256"]
        for number, event in enumerate(("Started", "Ready")):
            base[f"{package}.{number}.trial"] = f"PNTRIAL1 {package} {number} {index} {index:032x} {event}\n".encode("ascii")
    for index, (action, slot) in enumerate(EVENTS["main"]):
        base[f"deployment-{index:08}.record"] = (f"PNDEPLOY1 {index} {action} " + " ".join(release_fields(slot, pins, portable)) + "\n").encode("ascii")
    base["deployment.enabled"] = base["deployment-00000000.record"]
    good = replay(base, pins, portable)
    exact((good["active"], good["previous"], good["floor"]), ("B", "A", 3), "replayed high-water rollback")
    mutations = []
    missing = dict(base)
    del missing["deployment-00000001.record"]
    mutations.append(missing)
    unknown = dict(base)
    unknown["deployment-00000005.record"] = unknown["deployment-00000005.record"].replace(b"Rollback", b"ResetFloor")
    mutations.append(unknown)
    wrong = dict(base)
    wrong["deployment-00000003.record"] = wrong["deployment-00000003.record"].replace(b" 3 " + b"c" * 40, b" 2 " + b"c" * 40)
    mutations.append(wrong)
    ready = dict(base)
    package = pins["C"]["portable_sha256"]
    ready[f"{package}.1.trial"] = ready[f"{package}.1.trial"].replace(b"Ready", b"EarlyExit")
    mutations.append(ready)
    crossed = dict(base)
    crossed[f"{package}.1.trial"] = crossed[f"{package}.1.trial"].replace(b" 3 000000", b" 99 000000")
    mutations.append(crossed)
    enabled = dict(base)
    enabled["deployment.enabled"] = b"PNDEPLOY2\n"
    mutations.append(enabled)
    bad_frame = dict(base)
    bad_frame["deployment-00000000.record"] = bad_frame["deployment-00000000.record"].replace(b"\n", b"\r\n")
    mutations.append(bad_frame)
    partial = {"profile.identity": base["profile.identity"], "deployment.enabled": b"PNDEPLOY1\n"}
    mutations.append(partial)
    for index, files in enumerate(mutations):
        try:
            replay(files, pins, portable)
        except (ValueError, UnicodeError):
            pass
        else:
            raise AssertionError("malformed or false deployment accepted: " + str(index))
    pin_document = dict(schema="pianino.rust-deployment.inputs.v1", slots=pins)
    pins_value(pin_document)
    duplicated = copy.deepcopy(pin_document)
    duplicated["slots"]["C"]["commit"] = duplicated["slots"]["B"]["commit"]
    try:
        pins_value(duplicated)
    except ValueError:
        pass
    else:
        raise AssertionError("one PE source claimed as two actual releases")
    compiler = b"rustc 1.88.0 (6b00bc388 2025-06-23)\nhost: x86_64-pc-windows-msvc\n"
    verify_compiler(compiler)
    wrong_compilers = (compiler.replace(b"1.88.0", b"1.88.1"),
                       compiler.replace(b"x86_64-pc-windows-msvc", b"x86_64-unknown-linux-gnu"))
    for wrong in wrong_compilers:
        try:
            verify_compiler(wrong)
        except ValueError:
            pass
        else:
            raise AssertionError("wrong native helper compiler accepted")
    release_controls = release_self_test()
    return dict(passed=True, negative_controls=len(mutations) + 1 + len(wrong_compilers) + release_controls,
                release_negative_controls=release_controls,
                scope="independent-journal-and-release-readers-only-no-native-claim")


def release_self_test():
    """Small owned 8 -> 15 -> 8 byte trees; no PE execution or signed fixture."""
    from tempfile import TemporaryDirectory

    count = 0

    def reject(label, operation):
        nonlocal count
        try:
            operation()
        except (ValueError, OSError):
            count += 1
        else:
            raise AssertionError("invalid deployment release accepted: " + label)

    portable = {}
    for slot, schema in zip("ABC", (contract.LEGACY_SCHEMA, contract.CURRENT_SCHEMA, contract.LEGACY_SCHEMA)):
        files = {name: ("owned deployment fixture " + slot + ":" + name + "\n").encode("ascii")
                 for name in contract.payload_limits(schema)}
        portable[slot] = SimpleNamespace(schema=schema, files=files,
                                        inventory_sha256=common.inventory(files, schema))
    expected = {slot: release_inventory(item) for slot, item in portable.items()}
    checkpoints = [dict(stage=stage, slots=copy.deepcopy(expected)) for stage in RELEASE_STAGES]
    retained = {
        slot: dict(value, files=[dict(row, file="retained/Studio-" + slot + "/" + row["path"])
                                for row in value["files"]]) for slot, value in expected.items()
    }
    with TemporaryDirectory(prefix="pianino-deployment-fonts-") as temporary:
        folder = Path(temporary)
        for slot, item in portable.items():
            for name, raw in item.files.items():
                path = folder / "retained" / ("Studio-" + slot) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(raw)
        release_evidence(folder, checkpoints, retained, portable)
        for path in ("fonts/Manrope-Regular.ttf", "fonts/font-provenance.json"):
            target = folder / "retained/Studio-B" / path
            original = target.read_bytes()
            target.write_bytes(bytes([original[0] ^ 1]) + original[1:])
            reject("changed " + path, lambda: release_evidence(folder, checkpoints, retained, portable))
            target.unlink()
            reject("missing " + path, lambda: release_evidence(folder, checkpoints, retained, portable))
            target.write_bytes(original)
        extra = folder / "retained/Studio-B/fonts/other.ttf"
        extra.write_bytes(b"unlisted font")
        reject("extra font", lambda: release_evidence(folder, checkpoints, retained, portable))
        extra.unlink()
        for path in ("Studio-B/fonts/deeper", "Studio-A/fonts"):
            extra = folder / "retained" / path
            extra.mkdir()
            reject("unexpected directory " + path, lambda: release_evidence(folder, checkpoints, retained, portable))
            extra.rmdir()
        fonts = folder / "retained/Studio-B/fonts"
        held = folder / "owned-fonts-held"
        fonts.rename(held)
        fonts.write_bytes(b"a regular file cannot replace the font directory")
        reject("font directory replaced by file", lambda: release_evidence(folder, checkpoints, retained, portable))
        fonts.unlink()
        held.rename(fonts)
        for change in ("missing-checkpoint", "duplicate-checkpoint", "partial-checkpoint", "wrong-schema"):
            changed = copy.deepcopy(checkpoints)
            if change == "missing-checkpoint":
                changed.pop(2)
            elif change == "duplicate-checkpoint":
                changed[2] = copy.deepcopy(changed[1])
            elif change == "partial-checkpoint":
                changed[2]["slots"]["B"]["files"].pop()
            else:
                changed[1]["slots"]["B"]["schema"] = contract.LEGACY_SCHEMA
            reject(change, lambda changed=changed: release_evidence(folder, changed, retained, portable))
        for change in ("missing-slot", "partial-retained", "rebound-font"):
            changed = copy.deepcopy(retained)
            if change == "missing-slot":
                del changed["C"]
            elif change == "partial-retained":
                changed["B"]["files"].pop()
            else:
                changed["B"]["files"][7]["file"] = "retained/Studio-A/fonts/Manrope-Bold.ttf"
            reject(change, lambda changed=changed: release_evidence(folder, checkpoints, changed, portable))
        for change in ("partial-inventory", "stripped-fonts", "mislabeled-inventory", "wrong-ledger"):
            changed = copy.deepcopy(portable["B"])
            if change == "partial-inventory":
                changed.files.pop("fonts/Manrope-Regular.ttf")
            elif change == "stripped-fonts":
                changed.files = {name: raw for name, raw in changed.files.items() if not name.startswith("fonts/")}
            elif change == "mislabeled-inventory":
                changed.schema = contract.LEGACY_SCHEMA
            else:
                changed.inventory_sha256 = "0" * 64
            reject(change, lambda changed=changed: release_inventory(changed))
        release_evidence(folder, checkpoints, retained, portable)
    require(not folder.exists(), "owned release fixture cleanup left fonts behind")
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--signature-inputs", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--pins", type=Path)
    for slot in "abc":
        parser.add_argument("--" + slot + "-zip", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--proof", type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.self_test:
        print(json.dumps(self_test(), sort_keys=True))
    elif args.signature_inputs:
        require(args.pins is not None and args.output is not None and all(getattr(args, s + "_zip") for s in "abc"), "signature inputs missing")
        pin_document, portable = inputs(args.pins, {s.upper(): getattr(args, s + "_zip") for s in "abc"})
        value = signature_inputs(pin_document, portable, args.commit)
        with args.output.open("xb") as stream:
            stream.write((json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))
    else:
        require(args.proof is not None, "readback proof missing")
        print(json.dumps(verify(args.proof, args.commit), ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
