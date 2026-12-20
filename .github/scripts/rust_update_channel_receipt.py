"""Independent, bounded evidence reader for the opt-in native update channel.

The reader never executes a PE or starts a network request. A and B are two
unchanged, successful Portable artifacts. Their explicit internal-test sequence
is an installation transition, not a claim about production release chronology.
Ordinary publisher/source configuration remains unavailable.
"""
import argparse
import copy
import json
from pathlib import Path, PureWindowsPath
import re
import struct
import sys

import rust_candidate_receipt as common
import rust_owner_handoff_receipt as handoff
import rust_owner_return_receipt as returned
import rust_setup_receipt as setup

ROOT, contract = common.ROOT, setup.contract
require, exact, digest = common.require, common.exact, common.digest
SCHEMA = "pianino.rust-update-channel.native.v1"
PIN_SCHEMA = "pianino.rust-update-channel.inputs.v1"
PIN_SOURCE = "Release3187Package/rust_update_channel_inputs.json"
WORKFLOW = ".github/workflows/pianino-rust-update-channel.yml"
ORIGIN_SCHEMA = "pianino.rust-update-channel.artifact.v1"
PREFERENCE = "PianinoStudio/NeonPreview/update-settings.v1"
MARKER = "work/update-channel.stage"
CLAIMS = dict(schema=SCHEMA, passed=True, synthetic_profile=True,
    application_ci_mode=True, physical_input=False, physical_audio=False,
    physical_game=False, inference=False, user_playlist_used=False,
    loopback_only=True, production_download_channel=False,
    publisher_key_used=False, private_key_exported=False,
    outer_packages_signed=False, release_accepted=False,
    sequence_transition=True, production_release_chronology=False)
PHASES = ("ordinary", "notify", "off", "manual-off", "cancel", "aba-old",
          "aba-off", "aba-new", "restart", "next-launch")
SIDECARS = (".key", ".pnup4", ".sig")
MAX_TRACE = 65536
REQUEST_TAGS = (1, 2, 3, 4, 5, 6)
REPLY_TAGS = tuple(range(101, 110))
NATIVE_TESTS = tuple("setup::update_channel::tests::" + name for name in (
    "marker_is_bounded_exact_and_cannot_invent_automatic_policy",
    "absent_policy_is_read_only_and_invalid_parent_is_not_a_default",
    "automatic_off_automatic_aba_does_not_revive_a_previous_snapshot",
    "short_policy_guard_excludes_existing_writer_and_preserves_exact_bytes",
)) + ("setup::download::tests::download_progress_requires_actual_bounded_monotonic_byte_counts",)
PANEL_STAGES = {
    "policy-return": ("notify", "off-before", "off-after", "manual-off", "cancel-held", "cancelled",
                      "aba-held", "aba-off", "staged", "staged-late"),
    "next-launch": ("off-before", "off-after", "next-staged"),
}
PANEL_EXPECTED = {
    # epoch, mode, pending-kind, offer-kind, actions, last-terminal
    "policy-return": ((1, 1, 0, 1, 0, 4), (2, 2, 0, 0, 2, 2), (2, 2, 0, 0, 2, 2),
        (2, 2, 0, 1, 3, 4), (2, 2, 5, 1, 4, 4), (2, 2, 0, 0, 5, 7),
        (3, 0, 3, 0, 7, 2), (4, 2, 0, 0, 9, 2), (5, 0, 0, 3, 11, 6), (5, 0, 0, 3, 11, 6)),
    "next-launch": ((1, 2, 0, 0, 0, 1), (1, 2, 0, 0, 0, 1), (2, 0, 0, 3, 2, 6)),
}
ACTIONS = {
    "policy-return": (("off-select", 1001, 2), ("off-apply", 1003, None),
        ("manual-off-check", 1002, None), ("manual-off-fetch", 1006, None), ("cancel-fetch", 1002, None),
        ("automatic-old-select", 1001, 0), ("automatic-old-apply", 1003, None),
        ("aba-off-select", 1001, 2), ("aba-off-apply", 1003, None),
        ("automatic-new-select", 1001, 0), ("automatic-new-apply", 1003, None), ("restart-explicit", 1007, None)),
    "next-launch": (("automatic-next-select", 1001, 0), ("automatic-next-apply", 1003, None),
                    ("close-updates", 1004, None)),
}
CAPTURES = {"policy-return": ("notify", "manual-off", "staged"), "next-launch": ("next-staged",)}


def update_panel_png(raw):
    # These captures belong to Pianino.Neon.Updates, not the Setup wizard.
    # Use the same bounded palette contract as the actual settings workflow.
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from update_settings_receipt import native_update_png
    return native_update_png(raw)


def case_stages(name):
    pages = PANEL_STAGES[name]
    extra = ("ordinary-exited",) if name == "next-launch" else ()
    return dict(
        states=("A-first-waiting", "A-first-ready", "A-accepted", "A-live", *pages, *extra,
                "B-first-waiting", "B-first-ready", "B-accepted", "final"),
        profiles=("initial", "A-accepted", *pages, *extra, "B-accepted", "final"),
        storage=("A-accepted", *pages, *extra, "B-first-waiting", "B-accepted", "final"),
        processes=("A-live", *pages, *(("ordinary-exited", "owner-exited") if extra else ("A-exited",)),
                   "B-live", "B-accepted", "final"))


def sources():
    inherited = (name for name in setup.SOURCE_FILES if not name.startswith(".github/workflows/")
                 and name not in ("Release3187Package/rust_setup_inputs.json", "Release3187Package/rust_inputs.json"))
    current = sorted(p.relative_to(ROOT).as_posix() for p in (ROOT / "Release3187Upgrade/Current").rglob("*.rs"))
    application = sorted(p.relative_to(ROOT).as_posix() for p in (ROOT / "rust/crates").rglob("*.rs"))
    return tuple(dict.fromkeys((
        ".github/scripts/rust_update_channel_trial.py", ".github/scripts/rust_update_channel_receipt.py",
        ".github/scripts/test_rust_update_channel_receipt.py", WORKFLOW, PIN_SOURCE,
        ".github/scripts/rust_owner_handoff_trial.py", ".github/scripts/rust_owner_handoff_receipt.py",
        ".github/scripts/rust_owner_return_trial.py", ".github/scripts/rust_owner_return_receipt.py",
        *inherited, *current, *application,
        *("rust/baseline/tools/" + name for name in (
            "accessibility_window.py", "accessibility_receipt.py", "accessibility_fixture.py",
            "accessibility_client.ps1", "accessibility_client.cs", "browser_window.py",
            "browser_receipt.py", "browser_lifecycle.py", "desktop_settings_window.py",
            "desktop_settings_receipt.py", "midi_output_receipt.py", "appearance_receipt.py",
            "draft_transfer_inputs.py", "update_settings_receipt.py", "update_settings_window.py",
            "webview2_loader.py", "recognition_window.py")),
    )))


def pins_value(value):
    exact(set(value), {"schema", "slots"}, "update-channel pin fields")
    exact(value["schema"], PIN_SCHEMA, "update-channel pin schema")
    # The existing contract checks distinct real commits/runs/hashes and a
    # strictly increasing internal-test sequence. It does not invent dates.
    return returned.pins_value(dict(value, schema=returned.PIN_SCHEMA))


def inputs(path, a_zip, b_zip):
    value = common.parse_json(contract.bounded_file(path, 8192))
    exact(value, common.parse_json(contract.bounded_file(ROOT / PIN_SOURCE, 8192)),
          "published actual A/B update-channel pins")
    pins, packages = pins_value(value), {}
    for slot, path in (("A", a_zip), ("B", b_zip)):
        pin = pins[slot]
        package = contract.inspect_portable(contract.bounded_file(path), pin["portable_sha256"], pin["commit"])
        exact(package.schema, common.CURRENT_SCHEMA, "unaltered font-bearing Portable " + slot)
        exact(package.inventory_sha256, common.inventory(package.files, package.schema), "original inventory " + slot)
        packages[slot] = package
    return value, packages


def signature_inputs(pins, packages, commit):
    pins_value(pins)
    value = returned.signature_inputs(dict(pins, schema=returned.PIN_SCHEMA), packages, commit)
    value["pins"] = pins
    return value


def signatures(folder, pins, packages, commit):
    value = common.parse_json(contract.bounded_file(folder / "setup-signatures.json", 16384))
    for key, expected in dict(schema="pianino.rust-setup.signatures.v1", commit=commit,
        publisher_key_used=False, private_key_exported=False, outer_packages_signed=False,
        release_accepted=False).items():
        exact(value.get(key), expected, "existing internal-test signature scope " + key)
    public = common.load_file(folder, value["public"], 384)
    exact((value["public"]["file"], len(public)), ("setup-public.bin", 384), "existing test public key")
    wanted = signature_inputs(pins, packages, commit)
    exact(common.parse_json(common.load_file(folder, value["input"], 16384)), wanted,
          "exact signature inputs without payload replacement")
    exact([r["name"] for r in value["envelopes"]], ["A", "B"], "two unmodified original archives")
    for row, packet in zip(value["envelopes"], wanted["packets"]):
        exact((row["manifest"]["file"], row["signature"]["file"]),
              ("setup-" + row["name"] + ".manifest", "setup-" + row["name"] + ".sig"), "signature paths")
        raw = common.load_file(folder, row["manifest"], 1024)
        exact(raw, "\n".join(digest(public) if v == "@ANCHOR@" else v for v in packet["fields"]).encode("ascii"),
              "original Portable envelope identity")
        common.verify_rsa(public, raw, common.load_file(folder, row["signature"], 384))
    return value


def artifact_origin(value, pin, commit):
    exact(value.get("schema"), ORIGIN_SCHEMA, "channel source artifact schema")
    return handoff.artifact_origin(dict(value, schema="pianino.rust-owner.transport.artifact.v1"), pin, commit)


def policy(raw):
    if raw is None:
        return dict(mode=1, revision=0, epoch=1)
    require(type(raw) is bytes and len(raw) <= 64, "bounded actual preference bytes")
    if len(raw) == 9 and raw[:8] == b"PNUPREF1":
        mode, revision = raw[8], 0
    else:
        require(len(raw) == 17 and raw[:8] == b"PNUPREF2", "unknown or partial preference")
        mode, revision = raw[8], int.from_bytes(raw[9:], "little")
        require(0 < revision < 2**64 - 1, "noncanonical preference revision")
    require(mode in (0, 1, 2), "unknown update mode")
    return dict(mode=mode, revision=revision, epoch=revision + 1)


def marker(raw, *, source, installation, current, high_water, target):
    require(type(raw) is bytes and 0 < len(raw) <= 1536 and b"\r" not in raw, "bounded canonical marker")
    fields = raw.decode("ascii").split("\n")
    require(len(fields) == 14 and fields[0] == "PNUPSTG1" and fields[-1] == "", "stage marker shape")
    generation, channel, install, old, floor, automatic, pref, seq, build, length, package, inventory = fields[1:-1]
    for item, size in ((generation, 32), (channel, 64), (install, 64), (old, 64),
                       (build, 40), (package, 64), (inventory, 64)):
        common.identity(item, size)
    require(int(generation, 16) > 0, "zero stage generation")
    def number(value):
        require(re.fullmatch(r"[1-9][0-9]*", value) is not None and int(value) < 2**64,
                "noncanonical marker number")
        return int(value)
    floor, seq, length = map(number, (floor, seq, length))
    require(automatic in ("0", "1") and length <= 512 << 20, "invalid stage kind/size")
    if pref == "-":
        raw_policy = None
    else:
        require(0 < len(pref) <= 128 and len(pref) % 2 == 0 and re.fullmatch(r"[0-9a-f]+", pref) is not None,
                "invalid stage preference bytes")
        raw_policy = bytes.fromhex(pref)
    selected = policy(raw_policy)
    require(automatic == "0" or selected["mode"] == 0, "automatic stage without Automatic consent")
    exact((channel, install, old, floor), (digest(source.encode("ascii")), digest(installation), current, high_water),
          "stage belongs to exact channel, installation, accepted selection and high-water")
    exact((seq, build, length, package, inventory), target, "stage retains complete signed target identity")
    require(seq > floor and old != package, "stage cannot lower/replay the consumed sequence")
    return dict(generation=generation, automatic=automatic == "1", policy=selected,
                policy_hex=pref, sequence=seq, package=package)


def packet(raw):
    """Independently decode the closed PNUPCH1 envelope, including every zero."""
    require(type(raw) is bytes and len(raw) == 192, "exact channel frame length")
    exact(raw[:8], b"PNUPCH1\0", "channel frame magic")
    exact(struct.unpack_from("<H", raw, 8)[0], 1, "channel frame version")
    tag = struct.unpack_from("<H", raw, 10)[0]
    legacy = bytearray(raw)
    legacy[:8] = b"PNOWNER\0"
    if tag >= 1000:
        struct.pack_into("<H", legacy, 10, tag - 1000)
        value = returned.packet(bytes(legacy))
        return dict(value, envelope="return")
    identity = handoff.identity_frame(bytes(legacy))
    request, epoch = struct.unpack_from("<QQ", raw, 88)
    require(request > 0 and epoch > 0, "channel request/epoch cannot be zero")
    require(tag in REQUEST_TAGS + REPLY_TAGS, "unknown channel message")
    canonical = bytearray(192)
    canonical[:104] = raw[:104]
    value = dict(envelope="message", identity=identity, tag=tag, request=request, epoch=epoch)
    if tag in (2, 3, 4):
        require(raw[104] in (0, 1, 2), "unknown wire policy")
        value["policy"] = canonical[104] = raw[104]
    if tag == 3:
        require(raw[105] in (1, 2), "unknown update trigger")
        value["trigger"] = canonical[105] = raw[105]
    if tag in (4, 6, 104, 105):
        offer_id = int.from_bytes(raw[112:128], "little")
        sequence, length = struct.unpack_from("<Q", raw, 128)[0], struct.unpack_from("<Q", raw, 156)[0]
        require(offer_id > 0 and sequence > 0 and 0 < length <= 512 << 20, "invalid wire offer")
        canonical[112:164] = raw[112:164]
        value["offer"] = dict(id=f"{offer_id:032x}", sequence=sequence, build=raw[136:156].hex(), length=length)
    if tag == 5:
        cancelled = struct.unpack_from("<Q", raw, 112)[0]
        require(cancelled > 0, "Cancel has no original request")
        canonical[112:120] = raw[112:120]
        value["cancel"] = cancelled
    if tag in (101, 107):
        require(raw[106] in ((1, 2) if tag == 101 else range(1, 9)), "invalid channel reply code")
        value["code"] = canonical[106] = raw[106]
    if tag == 108:
        received, total = struct.unpack_from("<QQ", raw, 112)
        require(0 <= received <= total and 0 < total <= 512 << 20, "invalid progress bounds")
        canonical[112:128] = raw[112:128]
        value.update(received=received, total=total)
    if tag == 109:
        offer_id = int.from_bytes(raw[112:128], "little")
        sequence = struct.unpack_from("<Q", raw, 160)[0]
        target = raw[128:160].hex()
        require(offer_id > 0 and sequence > 0 and target != identity["package"], "invalid prepared return")
        canonical[112:168] = raw[112:168]
        value["prepared"] = dict(id=f"{offer_id:032x}", sequence=sequence, package=target)
    exact(bytes(canonical), raw, "unused channel payload/reserved bytes must be zero")
    return value


def channel_frames(raw, identity):
    require(type(raw) is bytes and len(raw) <= MAX_TRACE, "bounded actual owner trace")
    require(raw.endswith(b"\n") and b"\r" not in raw, "complete LF owner trace")
    rows = []
    for index, line in enumerate(raw.decode("ascii").splitlines()):
        if not line.startswith(("UPRX ", "UPTX ")):
            continue
        direction, encoded = line.split(" ")
        require(re.fullmatch(r"[0-9a-f]{384}", encoded) is not None, "raw channel trace frame")
        decoded = packet(bytes.fromhex(encoded))
        exact(decoded["identity"], identity, "same retained owner/helper/Studio launch")
        if decoded["envelope"] == "message":
            require(decoded["tag"] in (REQUEST_TAGS if direction == "UPRX" else REPLY_TAGS),
                    "owner cannot accept replies or send requests")
        rows.append(dict(line=index, direction=direction, **decoded))
    require(rows, "actual channel handshake/requests absent")
    return rows


def http_requests(rows, bodies, port):
    require(type(port) is int and 0 < port < 65536 and type(rows) is list and len(rows) <= 96,
            "bounded loopback HTTP evidence")
    for index, row in enumerate(rows):
        exact(set(row), {"index", "phase", "path", "method", "status", "content_length", "headers",
                         "body_bytes", "body_sha256", "held", "released", "finished"}, "HTTP record fields")
        require(row["phase"] in PHASES, "unknown loopback phase")
        match = re.fullmatch(r"/channel/portable\.zip(\.key|\.pnup4|\.sig)?", row["path"])
        require(match is not None, "unconfigured/foreign request path")
        suffix = match[1] or ""
        data = bodies[suffix]
        exact((row["index"], row["method"], row["status"], row["content_length"]),
              (index, "GET", 200, len(data)), "exact identity-coded original fixture response")
        exact(set(row["headers"]), {"host", "authorization", "proxy_authorization", "cookie", "range", "accept_encoding"},
              "request header evidence shape")
        exact(row["headers"]["host"], f"127.0.0.1:{port}", "compiled loopback origin")
        for field in ("authorization", "proxy_authorization", "cookie", "range"):
            exact(row["headers"][field], None, "no automatic credentials or unexpected resume")
        require(row["headers"]["accept_encoding"] in (None, "identity"), "identity transport encoding only")
        require(type(row["body_bytes"]) is int and 0 <= row["body_bytes"] <= len(data), "actual fixture prefix bound")
        exact(row["body_sha256"], digest(data[:row["body_bytes"]]), "actual prefix is unchanged signed fixture bytes")
        for field in ("held", "released", "finished"):
            require(type(row[field]) is bool, "HTTP scheduling flags must be booleans")
        require(row["finished"], "fixture worker has not terminated")
        if suffix or not row["held"]:
            exact(row["body_bytes"], len(data), "complete sidecar/ordinary body")
        if row["held"]:
            require(not suffix and row["phase"] in ("cancel", "aba-old"), "only bounded ZIP cancellation barriers")
            require(row["released"], "test barrier must be released and joined")
    grouped = {phase: [r for r in rows if r["phase"] == phase] for phase in PHASES}
    for phase in ("ordinary", "off", "aba-off", "restart"):
        exact(grouped[phase], [], "zero network during " + phase)
    for phase in ("notify", "manual-off"):
        exact([r["path"].removeprefix("/channel/portable.zip") for r in grouped[phase]], list(SIDECARS),
              "metadata-only request sequence " + phase)
    return grouped


def process_evidence(value, pins, packages, helper):
    roles = ("setup", "first_helper", "first_studio", "helper", "studio",
             *(("next_setup",) if value["name"] == "next-launch" else ()), "update_helper", "update_studio")
    exact([r["role"] for r in value["processes"]], list(roles), "exact retained process roles")
    rows = {r["role"]: r for r in value["processes"]}
    require(len({common.pid(row["pid"]) for row in rows.values()}) == len(roles), "PID reuse while exact handles retained")
    for role, row in rows.items():
        exact((row["handle_pid"], row["exit_code"]), (row["pid"], 0), "same actual handle reports clean exit")
        require(type(row["created_100ns"]) is int and type(row["exited_100ns"]) is int
                and 0 < row["created_100ns"] <= row["exited_100ns"] < 2**64, "actual GetProcessTimes interval")
        is_app = role.endswith("studio") or role == "studio"
        slot = "B" if role == "update_studio" else "A"
        raw = packages[slot].files["Pianino_Studio.exe"] if is_app else helper
        exact(row["image_sha256"], digest(raw), "actual retained executable image")
        path = handoff.windows_path(row["image_path"])
        if is_app:
            wanted = str(PureWindowsPath(value["installation"]) / "releases" / pins[slot]["portable_sha256"] / "Pianino_Studio.exe")
            exact(path, handoff.windows_path(wanted), "actual selected release executable path")
        elif role == "next_setup" or (role == "update_helper" and value["name"] == "next-launch"):
            wanted = str(PureWindowsPath(value["installation"]) / "Pianino_Studio_Setup.exe")
            exact(path, handoff.windows_path(wanted), "retained launcher/supervisor image path")
        else:
            exact(path, handoff.windows_path(rows["setup"]["image_path"]), "same source-built internal owner/helper")
    for helper_role, studio_role in (("first_helper", "first_studio"), ("helper", "studio"), ("update_helper", "update_studio")):
        manager = rows["next_setup" if helper_role == "update_helper" and "next_setup" in rows else "setup"]
        supervisor, studio = rows[helper_role], rows[studio_role]
        require(manager["created_100ns"] <= supervisor["created_100ns"] <= studio["created_100ns"]
                <= studio["exited_100ns"] <= supervisor["exited_100ns"] <= manager["exited_100ns"],
                "actual owner/supervisor/Studio process order")
    require(rows["first_helper"]["exited_100ns"] <= rows["helper"]["created_100ns"]
            and rows["helper"]["exited_100ns"] <= rows["update_helper"]["created_100ns"], "no overlapping application generation")
    if "next_setup" in rows:
        require(rows["setup"]["exited_100ns"] <= rows["next_setup"]["created_100ns"], "new launcher starts after prior owner exit")
        launch = value["retained_launch"]
        exact(launch["argv"], [str(PureWindowsPath(value["installation"]) / "Pianino_Studio_Setup.exe")], "ordinary retained launcher arguments")
        exact((launch["pid"], launch["explicit_plan_or_apply_action"]), (rows["next_setup"]["pid"], False), "no invented next-launch Apply")
    observations = value["process_observations"]
    exact([r["stage"] for r in observations], list(case_stages(value["name"])["processes"]), "process liveness checkpoints")
    for observation in observations:
        stage = observation["stage"]
        after_a = stage in ("A-exited", "ordinary-exited", "owner-exited", "B-live", "B-accepted", "final")
        after_owner = "next_setup" in rows and stage in ("owner-exited", "B-live", "B-accepted", "final")
        after_b = stage in ("B-accepted", "final")
        available = roles[:5] if stage not in ("B-live", "B-accepted", "final") else roles
        wanted = []
        for role in available:
            dead = role.startswith("first_") or stage == "final" or role in ("studio", "helper") and after_a
            dead |= role == "setup" and after_owner or role.startswith("update_") and after_b
            wanted.append(dict(role=role, pid=rows[role]["pid"], exit_code=0 if dead else None))
        exact(observation["processes"], wanted, "actual liveness checkpoint " + stage)
    return rows


def state_evidence(folder, value, pins, packages, processes):
    exact([r["stage"] for r in value["states"]], list(case_stages(value["name"])["states"]), "exact durable checkpoints")
    saved, replayed = {}, {}
    for row in value["states"]:
        names = [r["path"] for r in row["files"]]
        exact(names, sorted(set(names)), "canonical durable file inventory")
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        saved[row["stage"]], replayed[row["stage"]] = files, setup.replay(files, pins, packages)
    base = saved["A-accepted"]
    for stage, item in replayed.items():
        if stage in ("A-first-waiting", "A-first-ready"):
            exact((item["active"], item["pending"], item["events"], item["floor"]), (None, None, [], 0), "initial acceptance only after actual exit")
            counts = (1 if stage.endswith("waiting") else 2, 0)
        elif stage == "B-first-waiting":
            exact((item["active"], item["pending"], item["events"], item["floor"]),
                  ("A", "B", [("Initialize", "A"), ("Offer", "B")], pins["B"]["sequence"]), "durable Offer precedes B readiness")
            counts = (2, 1)
        elif stage in ("B-first-ready", "B-accepted", "final"):
            exact((item["active"], item["pending"], item["events"], item["floor"]),
                  ("B", None, [("Initialize", "A"), ("Offer", "B"), ("Activate", "B")], pins["B"]["sequence"]), "only actually acknowledged B activates")
            counts = (2, 2)
        else:
            exact((item["active"], item["pending"], item["events"], item["floor"]),
                  ("A", None, [("Initialize", "A")], pins["A"]["sequence"]), "checking/staging/cancelling cannot consume sequence")
            exact({k: v for k, v in saved[stage].items() if k != "launch.pending"}, base, "accepted A ledger stays byte-identical")
            counts = (2, 0)
        exact(tuple(len(item["trials"][s]) for s in "AB"), counts, "no extra speculative startup trial")
    live = ("A-first-waiting", "A-first-ready", "A-live", *PANEL_STAGES[value["name"]], "B-first-waiting", "B-first-ready")
    for stage in saved:
        require(("launch.pending" in saved[stage]) == (stage in live), "exact real live intent checkpoint " + stage)
    exact(saved["A-live"].get("launch.pending"), saved[PANEL_STAGES[value["name"]][-1]].get("launch.pending"), "channel never replaces current launch identity")
    exact(saved["B-accepted"], saved["final"], "normal owner close cannot append another selection")
    for slot, role in (("A", "first_studio"), ("B", "update_studio")):
        records = replayed["final"]["trials"][slot]
        exact([(r[0], r[1], r[3]) for r in records], [(0, processes[role]["pid"], "Started"), (1, processes[role]["pid"], "Ready")],
              "actual trial process and Ready event")
        raw = common.load_file(folder, value["ready"][slot], 160)
        common.ready_frame(raw, pins[slot]["portable_sha256"], processes[role]["pid"], records[0][2])
    return saved, replayed


def profile_evidence(folder, value):
    rows = value["profile_inventories"]
    exact([r["stage"] for r in rows], list(case_stages(value["name"])["profiles"]), "profile checkpoint coverage")
    original = setup.fixture_files()
    original.pop(PREFERENCE)
    by_stage = {}
    for row in rows:
        files = {r["path"]: common.load_file(folder, r) for r in row["files"]}
        exact([r["path"] for r in row["files"]], sorted(files), "exact profile inventory")
        exact({k: raw for k, raw in files.items() if k != PREFERENCE}, original, "all eight protected profile files unchanged")
        stage = row["stage"]
        if value["name"] == "policy-return":
            revision = 0 if stage in ("initial", "A-accepted", "notify") else 1 if stage in (
                "off-before", "off-after", "manual-off", "cancel-held", "cancelled") else 2 if stage == "aba-held" else 3 if stage == "aba-off" else 4
            mode = 1 if revision == 0 else 2 if revision in (1, 3) else 0
            expected = None if revision == 0 else b"PNUPREF2" + bytes((mode,)) + struct.pack("<Q", revision)
        else:
            initial = stage in ("initial", "A-accepted", "off-before", "off-after")
            mode, revision = (2, 0) if initial else (0, 1)
            expected = b"PNUPREF1\2" if initial else b"PNUPREF2\0" + struct.pack("<Q", 1)
        exact(files.get(PREFERENCE), expected, "exact user-selected policy revision " + stage)
        by_stage[stage] = dict(raw=expected, **policy(expected))
    return by_stage


def storage_evidence(folder, value, pins, packages, source, installation, profiles):
    rows = value["storage"]
    exact([r["stage"] for r in rows], list(case_stages(value["name"])["storage"]), "cache/stage/release checkpoints")
    staged = ("staged", "staged-late") if value["name"] == "policy-return" else ("next-staged", "ordinary-exited")
    a, b = pins["A"]["portable_sha256"], pins["B"]["portable_sha256"]
    identities = {}
    for row in rows:
        stage = row["stage"]
        applied = stage in ("B-first-waiting", "B-accepted", "final")
        exact(row["releases"], sorted((a, b) if applied else (a,)), "B release is not published while A is live")
        exact(row["packages"], sorted((a, b) if applied or stage in staged else (a,)), "only verified complete package may enter cache")
        work = row["work"]
        require(type(work) is list and work == sorted(set(work)) and set(work) <= {"update-channel.lock", "update-channel.stage"},
                "no unknown or partial staging file survives checkpoint")
        held = stage in ("cancel-held", "aba-held")
        require(len(row["stage_directories"]) == (1 if held else 0), "owned temporary download stages are joined/cleaned")
        for name in row["stage_directories"]:
            require(re.fullmatch(r"pianino-download-[0-9a-f]{32}", name) is not None, "temporary stage identity")
        if value["name"] == "next-launch" and stage in ("off-before", "off-after"):
            negative = value["invalid_optional"]
            exact({k: negative[k] for k in ("created_after", "removed_after", "synthetic_negative_input")},
                  dict(created_after="A-accepted", removed_after="off-after", synthetic_negative_input=True), "explicit bounded negative input provenance")
            raw = common.load_file(folder, negative["raw"], 1536)
            exact(raw, b"PNUPSTG1\nexplicit malformed optional-stage fixture\n", "actual invalid optional fixture")
            exact(common.load_file(folder, row["marker"], 1536), raw, "fallback leaves unrecognized optional bytes intact")
        elif stage in staged:
            raw = common.load_file(folder, row["marker"], 1536)
            target = (pins["B"]["sequence"], pins["B"]["commit"], len(packages["B"].raw), b, packages["B"].inventory_sha256)
            decoded = marker(raw, source=source, installation=installation, current=a,
                             high_water=pins["A"]["sequence"], target=target)
            exact(decoded["policy"], {k: profiles[stage][k] for k in ("mode", "revision", "epoch")}, "stage uses actual saved policy revision")
            require(decoded["automatic"], "completed stage has explicit Automatic policy")
            identities[stage] = raw
        else:
            exact(row["marker"], None, "no marker before complete acquisition or after consumed Offer")
        require(("update-channel.stage" in work) == (row["marker"] is not None), "raw marker and actual work inventory agree")
    exact(identities[staged[0]], identities[staged[1]], "late reply/ordinary close preserves exact generation")
    return identities


def publication_order(value, packages, processes):
    package = packages["B"]
    prefix = "releases/" + package.sha256
    directories = {prefix, prefix + "/fonts"}
    files = {prefix + "/" + name: raw for name, raw in package.files.items()}
    rows = value["release_creation_times"]
    exact([r["path"] for r in rows], sorted(directories | files.keys()), "all actual B release objects have native creation times")
    stop = max(processes[role]["exited_100ns"] for role in ("studio", "helper"))
    before = processes["update_helper"]["created_100ns"]
    for row in rows:
        name = row["path"]
        exact(row["api"], "GetFileTime", "actual release creation-time API")
        require(type(row["created_100ns"]) is int and stop <= row["created_100ns"] <= before,
                "B release publication must follow both old process exits and precede B launch")
        exact(handoff.windows_path(row["actual_path"]),
              handoff.windows_path(str(PureWindowsPath(value["installation"]) / PureWindowsPath(name))), "native publication handle path")
        require(type(row["attributes"]) is int and row["attributes"] & 0x400 == 0, "no reparse publication object")
        exact((row["directory"], bool(row["attributes"] & 0x10), row["bytes"]),
              (name in directories, name in directories, 0 if name in directories else len(files[name])), "actual object kind/size")
    return min(row["created_100ns"] for row in rows)


def trace_evidence(raw, value, pins, packages, processes):
    require(type(raw) is bytes and 0 < len(raw) <= MAX_TRACE and raw.endswith(b"\n") and b"\r" not in raw,
            "bounded canonical actual channel owner trace")
    lines = raw.decode("ascii").splitlines()
    header = re.fullmatch(r"PNOWNER-TRACE1 ([1-9][0-9]*) ([1-9][0-9]*) ([1-9][0-9]*) "
        r"([0-9a-f]{32}) ([0-9a-f]{32}) ([0-9a-f]{64}) 0 0 -", lines[0])
    require(header is not None and 8 <= len(lines) <= 180, "unprepared launch trace header/bound")
    exact((int(header[1]), int(header[2]), int(header[3]), header[6]),
          (processes["setup"]["pid"], processes["helper"]["pid"], value["setup_hwnd"], pins["A"]["portable_sha256"]),
          "actual original owner/helper/window/current binding")
    exact(lines[1], "CHANNEL_CAPABILITY PNUPCH1", "opt-in channel declaration before child bootstrap")
    require(re.fullmatch(r"BOOT [0-9a-f]{384}", lines[2]) is not None, "actual retained child bootstrap")
    boot = handoff.identity_frame(bytes.fromhex(lines[2][5:]), True)
    identity = {k: boot[k] for k in ("owner_pid", "helper_pid", "studio_pid", "owner_nonce", "launch_nonce", "package")}
    exact((identity["owner_pid"], identity["helper_pid"], identity["studio_pid"], boot["owner_hwnd"],
           identity["owner_nonce"], identity["launch_nonce"], identity["package"]),
          (int(header[1]), int(header[2]), processes["studio"]["pid"], int(header[3]), header[4], header[5], header[6]),
          "complete same-process launch identity")
    frames = channel_frames(raw, identity)
    messages = [row for row in frames if row["envelope"] == "message"]
    requests = [row for row in messages if row["direction"] == "UPRX"]
    if value["name"] == "policy-return":
        wanted = ((1, 1, None, None), (3, 1, 1, 1), (2, 2, 2, None), (3, 2, 2, 2),
                  (4, 2, 2, None), (5, 2, None, None), (2, 3, 0, None), (3, 3, 0, 1),
                  (2, 4, 2, None), (2, 5, 0, None), (3, 5, 0, 1), (6, 5, None, None))
        terminals = {1: 101, 2: 104, 3: 102, 4: 104, 6: 106, 7: 102, 9: 102, 10: 102, 11: 105, 12: 109}
        progress_ids = {5, 8, 11}
    else:
        wanted = ((1, 1, None, None), (2, 2, 0, None), (3, 2, 0, 1))
        terminals, progress_ids = {1: 101, 2: 102, 3: 105}, {3}
    exact([(row["tag"], row["epoch"], row.get("policy"), row.get("trigger")) for row in requests], list(wanted),
          "exact check/download/policy/return request route")
    exact([row["request"] for row in requests], list(range(1, len(wanted) + 1)), "launch-local request sequence cannot replay")
    by_id = {row["request"]: row for row in requests}
    hello_ack = next((row for row in messages if row["direction"] == "UPTX" and row["tag"] == 101), None)
    require(hello_ack is not None and hello_ack["code"] == 1, "configured exact HelloAck is mandatory")
    require(all(row["line"] > hello_ack["line"] for row in requests[1:]), "requests cannot use an unacknowledged capability")
    observed, progress = {}, {}
    for row in messages:
        if row["direction"] != "UPTX":
            continue
        request = by_id.get(row["request"])
        require(request is not None and request["line"] < row["line"], "response to absent/future request")
        exact(row["epoch"], request["epoch"], "response belongs to exact original policy epoch")
        if row["tag"] == 108:
            require(row["request"] in progress_ids and row["request"] not in observed, "no Notify/off/terminal progress")
            exact(row["total"], len(packages["B"].raw), "progress total is signed original ZIP length")
            previous = progress.get(row["request"], [])
            require(not previous or row["received"] >= previous[-1]["received"], "actual download byte count cannot decrease")
            progress.setdefault(row["request"], []).append(row)
            require(len(progress[row["request"]]) <= 22, "bounded coalesced progress frames")
            continue
        require(row["request"] not in observed and terminals.get(row["request"]) == row["tag"], "unknown/duplicate/stale terminal response")
        observed[row["request"]] = row
        if "offer" in row:
            exact((row["offer"]["sequence"], row["offer"]["build"], row["offer"]["length"]),
                  (pins["B"]["sequence"], pins["B"]["commit"], len(packages["B"].raw)), "complete display identity of retained B")
    exact(set(observed), set(terminals), "every required terminal reply must exist")
    if value["name"] == "policy-return":
        exact(by_id[5]["offer"], observed[4]["offer"], "explicit Fetch consumes the exact manual Off observation")
        exact(by_id[6]["cancel"], 5, "Cancel targets the exact in-flight Fetch")
        exact(by_id[12]["offer"], observed[11]["offer"], "PrepareReturn consumes the exact new staged offer")
        require(len({observed[i]["offer"]["id"] for i in (2, 4, 11)}) == 3, "fresh observations are not replayed offer handles")
        prepared = observed[12]["prepared"]
        exact(prepared, dict(id=observed[11]["offer"]["id"], sequence=pins["B"]["sequence"], package=pins["B"]["portable_sha256"]),
              "ReturnReady binds the exact same staged offer and authenticated target")
    else:
        prepared = None
    # Decode the separate wrapped original return protocol through its existing
    # strict reader. This is an in-memory semantic view of retained raw frames,
    # never a rewritten evidence file or an acknowledgement of queued output.
    original = [lines[0], lines[2]]
    wrapped = []
    legacy_status = 0
    for index, line in enumerate(lines[3:], 3):
        if line.startswith("TXQ "):
            require(re.fullmatch(r"TXQ [0-9a-f]{384}", line) is not None, "legacy owner output length")
            decoded = handoff.packet(bytes.fromhex(line[4:]))
            exact(decoded["identity"], identity, "unchanged legacy session identity")
            exact((decoded["tag"], decoded["number"], decoded["code"]), (201, 1, 1), "single initial legacy owner status")
            legacy_status += 1
            original.append(line)
        elif line.startswith(("UPRX ", "UPTX ")):
            direction, encoded = line.split(" ")
            item = packet(bytes.fromhex(encoded))
            if item["envelope"] == "return":
                require(prepared is not None and index > observed[12]["line"], "wrapped return requires the matching prior ReturnReady")
                converted = bytearray.fromhex(encoded)
                converted[:8] = b"PNOWNER\0"
                struct.pack_into("<H", converted, 10, struct.unpack_from("<H", converted, 10)[0] - 1000)
                wrapped.append(("RX" if direction == "UPRX" else "TXQ") + " " + converted.hex())
        elif line == "PEER_CLOSED" or line.startswith("EXIT "):
            original.append(line)
            wrapped.append(line)
        elif line.startswith(("CHANNEL_APPLY_PERMIT ", "CHANNEL_APPLY_START ")):
            require(prepared is not None, "ordinary exit cannot grant/apply an update")
            wrapped.append(line.removeprefix("CHANNEL_"))
        elif line == "NO_APPLY":
            require(prepared is None, "explicit successful return cannot end without apply")
            original.append(line)
        else:
            raise ValueError("unlisted or late owner trace event: " + line[:60])
    exact(legacy_status, 1, "old peer session remains separate")
    if prepared is None:
        passive = setup.passive_owner_trace(("\n".join(original) + "\n").encode(),
            dict(pid=processes["studio"]["pid"], helper_pid=processes["helper"]["pid"], manager_pid=processes["setup"]["pid"],
                 manager_hwnd=value["setup_hwnd"], child_exit_code=0, helper_exit_code=0), pins["A"]["portable_sha256"])
        require(passive["requests"] == 0 and passive["update_applied"] is False, "ordinary A exit grants no return consent")
    else:
        expected = dict(owner_pid=processes["setup"]["pid"], helper_pid=processes["helper"]["pid"], studio_pid=processes["studio"]["pid"],
                        owner_hwnd=value["setup_hwnd"], current=pins["A"]["portable_sha256"], target=prepared["package"], sequence=prepared["sequence"])
        prepared_header = " ".join(lines[0].split()[:7]) + f" {prepared['id']} {prepared['sequence']} {prepared['package']}"
        returned.direct_trace(("\n".join((prepared_header, lines[2], *wrapped)) + "\n").encode(), expected)
    return dict(identity=identity, frames=frames, requests=requests, terminals=observed, progress=progress,
                explicit_return=prepared is not None)


def panel_evidence(folder, value, pins, trace):
    rows, name = value["panels"], value["name"]
    exact([r["stage"] for r in rows], list(PANEL_STAGES[name]), "exact visible policy/stage checkpoints")
    from_ids = set(handoff.CONTROL_IDS)
    handles = None
    previous_count = previous_polls = -1
    modes = ("Загружать автоматически", "Только уведомлять", "Не проверять")
    for row, expected in zip(rows, PANEL_EXPECTED[name]):
        epoch, mode, pending, offer, actions, terminal = expected
        channel, panel = row["channel"], row["panel"]
        require(set(channel) == {str(i) for i in range(17)} and all(type(v) is int for v in channel.values()), "readonly actual channel metric shape")
        wanted = {"0": 1, "1": 1, "2": epoch, "3": pending, "5": offer, "8": mode,
                  "11": terminal, "12": 0, "15": -1, "16": 0}
        exact({k: channel[k] for k in wanted}, wanted, "actual received channel state " + row["stage"])
        require(channel["4"] > 0 if pending else channel["4"] == 0, "pending request ID matches live state")
        require(channel["9"] >= previous_polls > -2 and row["http_count"] >= previous_count, "monotonic real polling/network inventory")
        previous_polls, previous_count = channel["9"], row["http_count"]
        prefix = common.load_file(folder, row["trace"], MAX_TRACE)
        require(trace["raw"].startswith(prefix) and prefix.endswith(b"\n"), "checkpoint binds a complete actual owner trace prefix")
        prefix_frames = channel_frames(prefix, trace["identity"])
        prefix_requests = [r for r in prefix_frames if r["envelope"] == "message" and r["direction"] == "UPRX"]
        exact(channel["10"], len(prefix_requests), "UI sent count agrees with actual owner received requests")
        if pending:
            require(prefix_requests, "actual pending request is absent")
            request = prefix_requests[-1]
            exact((channel["4"], request["epoch"], request["tag"], request.get("trigger")),
                  (request["request"], epoch, 4 if pending == 5 else 3, None if pending == 5 else 1),
                  "pending ID/kind binds the latest actual Fetch or automatic Check")
            require(request["request"] not in {r["request"] for r in prefix_frames
                    if r["envelope"] == "message" and r["direction"] == "UPTX" and r["tag"] != 108},
                    "already completed request cannot appear in flight")
        if offer:
            candidates = [r for r in prefix_frames if r["envelope"] == "message" and r["direction"] == "UPTX"
                          and r["tag"] == (104 if offer == 1 else 105) and r["epoch"] == epoch]
            require(candidates, "visible offer has no exact owner metadata result")
            actual = candidates[-1]["offer"]
            exact((channel["6"], channel["7"]), (int(actual["id"], 16) & (2**63 - 1), pins["B"]["sequence"]),
                  "readonly OfferId projection and exact sequence")
        else:
            exact((channel["6"], channel["7"]), (0, 0), "retired offer is not still exposed")
        require(0 <= channel["13"] <= channel["14"], "UI byte progress bounds")
        if row["stage"] in ("cancel-held", "aba-held"):
            require(0 < channel["13"] < channel["14"], "held response is partially read by the actual downloader")
        if channel["14"]:
            require(any(r["envelope"] == "message" and r["direction"] == "UPTX" and r["tag"] == 108
                        and (r["received"], r["total"], r["epoch"]) == (channel["13"], channel["14"], epoch)
                        for r in prefix_frames), "UI progress comes from an actual retained byte-count frame")
        exact(row["actions"], actions, "UI choice/result ordering")
        exact((panel["pid"], panel["owner_hwnd"], panel["class"], panel["caption"], panel["visible"], panel["client"], panel["dpi"]),
              (trace["identity"]["studio_pid"], value["studio_hwnd"], handoff.PANEL_CLASS, handoff.PANEL_CAPTION, True, [720, 568], 96),
              "actual owned Updates native window")
        exact(panel["hwnd"], value["opening"]["panel_hwnd"], "same native settings page")
        exact((panel["combo_items"], panel["combo_selection"]), (list(modes), mode), "saved actual native combo state")
        exact(panel["child_inventory"], sorted(from_ids), "exact native child inventory")
        exact(set(panel["controls"]), {str(i) for i in from_ids}, "every actual native child retained")
        current_handles = {key: item["hwnd"] for key, item in panel["controls"].items()}
        if handles is None:
            handles = current_handles
        exact(current_handles, handles, "native child handles remain owned by this page")
        require(len(set(handles.values())) == len(handles), "duplicate native child handle")
        for key, item in panel["controls"].items():
            ident = int(key)
            exact((item["pid"], item["visible"]), (panel["pid"], True), "visible owned native child")
            klass = "combobox" if ident == 1001 else "button" if 1002 <= ident <= 1007 else "static"
            exact(item["class"].lower(), klass, "native child role")
            require(type(item["enabled"]) is bool and type(item["text"]) is str, "native child state/text type")
            left, top, right, bottom = item["rect"]
            require(0 <= left < right <= 720 and 0 <= top < bottom <= 568, "native control inside client")
            measured = item["measured"]
            require(len(measured) == 2 and all(type(x) is int and x >= 0 for x in measured)
                    and measured[0] <= right - left + 2 and measured[1] <= bottom - top + 2,
                    "actual selected-font text fits native control")
        controls = panel["controls"]
        if pending and channel["14"]:
            expected_progress = f"Загружаю проверенный пакет: {channel['13'] // 1024} из {channel['14'] // 1024} КБ.\n"
            require(controls["1013"]["text"].startswith(expected_progress), "visible actual download caption uses authenticated byte counts")
        expected_check = "Отменить запрос" if pending else "Отменить обновление" if offer == 3 else "Проверить сейчас"
        exact(controls["1002"]["text"], expected_check, "explicit check/cancel action label")
        exact(controls["1006"]["text"], "Загрузить обновление", "configured download action")
        exact(controls["1007"]["text"], "Перезапустить и обновить", "explicit return action")
        exact(controls["1006"]["enabled"], bool(offer == 1 and not pending), "metadata offer permits only explicit download")
        exact(controls["1007"]["enabled"], offer == 3 and not pending, "restart requires completed stage")
        require(controls["1001"]["enabled"] and controls["1002"]["enabled"], "policy choice and cancellation stay usable")
    before, after = (next(r for r in rows if r["stage"] == "off-" + part) for part in ("before", "after"))
    require(after["channel"]["9"] >= before["channel"]["9"] + 8, "Off has eight actual scheduler opportunities")
    exact(after["http_count"], before["http_count"], "Off remains network-free through those opportunities")
    actions = value["native_actions"]
    exact([(r["label"], r["control_id"], r["selection"]) for r in actions], list(ACTIONS[name]), "exact ordinary UI actions")
    for ordinal, row in enumerate(actions, 1):
        exact((row["ordinal"], row["pid"], row["hwnd"], row["enabled"], row["physical"]),
              (ordinal, trace["identity"]["studio_pid"], value["opening"]["panel_hwnd"], True, False), "owned native UI action")
        exact(row["control_hwnd"], handles[str(row["control_id"])], "action uses actual native child handle")
        exact(row["message"], "BM_CLICK" if row["selection"] is None else "CB_SETCURSEL/CBN_SELCHANGE", "single ordinary UI invocation")
        if row["control_id"] != 1001:
            label = {1003: "Применить", 1004: "Отмена", 1006: "Загрузить обновление", 1007: "Перезапустить и обновить"}.get(row["control_id"])
            if row["label"] == "manual-off-check": label = "Проверить сейчас"
            if row["label"] == "cancel-fetch": label = "Отменить запрос"
            exact(row["text"], label, "reviewable exact action label")
    returned.client_bootstrap(value["accessibility"].get("client_startup"))
    selected, transient = handoff.read_search(folder, value["accessibility"], trace["identity"]["studio_pid"], value["studio_hwnd"],
        prefix="channel", search_label="channel_search", open_label="channel_open")
    exact(value["opening"], dict(panel_hwnd=rows[0]["panel"]["hwnd"], query_command=selected,
          invoke_command=selected + 1, search_values=handoff.SEARCH_VALUES), "real accessibility route to native Updates")
    exact([r["stage"] for r in value["captures"]], list(CAPTURES[name]), "actual native visual checkpoints")
    for row in value["captures"]:
        raw = common.load_file(folder, row, 8 << 20)
        exact((row["hwnd"], row["pid"], row["capture"], row["width"], row["height"]),
              (value["opening"]["panel_hwnd"], trace["identity"]["studio_pid"], "PrintWindow-owned-client", 720, 568), "actual owned client capture")
        update_panel_png(raw)
    return transient


def retained_evidence(folder, value, pins, packages, signed, signature_folder, helper, states, processes):
    item = value["retained"]
    identity = common.load_file(folder, item["identity"], 131400)
    exact(common.load_file(folder, item["intent"], 131400), identity, "immutable installation intent/commit")
    profile = setup.setup_identity(identity, signed["public"]["sha256"], pins["A"]["portable_sha256"], digest(helper))
    exact(profile, states["final"]["profile.identity"], "actual profile and immutable installation binding")
    exact(common.load_file(folder, item["launcher"], 16 << 20), helper, "retained launcher keeps exact source-built owner bytes")
    exact([r["slot"] for r in item["releases"]], ["A", "B"], "actual retained release inventory")
    exact([r["slot"] for r in item["packages"]], ["A", "B"], "actual retained original package inventory")
    for release, envelope in zip(item["releases"], item["packages"]):
        slot, package = release["slot"], packages[release["slot"]]
        exact([r["path"] for r in release["files"]], sorted(package.files), "all original retained payloads")
        for row in release["files"]:
            exact(common.load_file(folder, row, 64 << 20), package.files[row["path"]], "actual retained payload " + slot + "/" + row["path"])
        signature = next(r for r in signed["envelopes"] if r["name"] == slot)
        original = {"portable.zip": package.raw,
            "portable.zip.key": common.load_file(signature_folder, signed["public"], 384),
            "portable.zip.pnup4": common.load_file(signature_folder, signature["manifest"], 1024),
            "portable.zip.sig": common.load_file(signature_folder, signature["signature"], 384)}
        exact([r["path"] for r in envelope["files"]], list(original), "original signed transport inventory")
        for row in envelope["files"]:
            exact(common.load_file(folder, row, contract.MAX_ZIP), original[row["path"]], "actual unchanged retained package envelope")
    log_names = ("00000000-first.log", "00000000-install-first.log", "00000000-install-init.log",
                 "00000000-launch-installed.log", "00000000-launch-installed.pnowner", "00000000-offer-installed.log")
    exact([r["path"] for r in item["logs"]], list(log_names), "no unlisted command or speculative trial")
    logs = {r["path"]: common.load_file(folder, r, MAX_TRACE) for r in item["logs"]}
    verified = {slot: f"VERIFIED {pin['sequence']} {pin['commit']} {pin['portable_sha256']}" for slot, pin in pins.items()}
    for slot, mode, supervisor, studio in (("A", "first", "first_helper", "first_studio"),
                                         ("B", "install-first", "update_helper", "update_studio")):
        ready = common.load_file(folder, value["ready"][slot], 160).decode("ascii").rstrip("\n")
        wanted = [f"PNSETUP-COMMAND1 {mode} {processes[supervisor]['pid']}", verified[slot],
                  f"STARTED {processes[studio]['pid']}", ready, "ACCEPTED", "EXIT 0"]
        exact(logs["00000000-" + mode + ".log"], ("\n".join(wanted) + "\n").encode(), "real first trial and acknowledgement " + slot)
    a, b, sa, sb = pins["A"]["portable_sha256"], pins["B"]["portable_sha256"], pins["A"]["sequence"], pins["B"]["sequence"]
    wanted = [f"PNSETUP-COMMAND1 launch-installed {processes['helper']['pid']}", verified["A"],
              f"INSTALLED {a} {sa} {sa} - -", f"STARTED {processes['studio']['pid']}", "EXIT 0"]
    exact(logs["00000000-launch-installed.log"], ("\n".join(wanted) + "\n").encode(), "ordinary accepted A launch cannot forge readiness")
    for mode, output in (("install-init", [verified["A"], "INITIALIZATION READY " + a, f"INSTALLED {a} {sa} {sa} - -"]),
                         ("offer-installed", [verified["A"], verified["B"], f"INSTALLED {a} {sa} {sb} - {b}"])):
        raw = logs["00000000-" + mode + ".log"]
        lines = raw.decode("ascii").splitlines()
        require(raw.endswith(b"\n") and b"\r" not in raw and lines, "canonical actual native command")
        match = re.fullmatch(r"PNSETUP-COMMAND1 " + mode + r" ([1-9][0-9]*)", lines[0])
        require(match is not None, "actual short command process identity")
        common.pid(int(match[1]))
        exact(lines[1:], output, "exact durable initialization/Offer command")
    return identity, logs["00000000-launch-installed.pnowner"]


def test_evidence(folder, value):
    exact(value["compile_exit"], 0, "focused test PE actually compiled")
    common.load_file(folder, value["compile_log"], 65536)
    binary = common.load_file(folder, value["binary"], 32 << 20)
    require(binary.startswith(b"MZ"), "actual source-built native test PE")
    argv = value["compile_argv"]
    exact(argv[:-1], ["rustc", "--edition=2024", "-Dwarnings", "--test", "--cfg", "current_setup",
        "--cfg", "current_setup_test", "--cfg", "current_native_proof",
        "../Release3187Upgrade/Current/supervisor.rs", "-o"], "same bounded source test compile command")
    require(PureWindowsPath(handoff.windows_path(argv[-1])).name == "pianino_channel_tests.exe", "test PE output path")
    catalogue = value["catalogue"]
    exact(catalogue["exit_code"], 0, "real cfg-expanded test catalogue exit")
    exact(common.load_file(folder, catalogue["stderr"], 65536), b"", "test catalogue stderr")
    raw = common.load_file(folder, catalogue["stdout"], 65536).decode("utf-8-sig").replace("\r\n", "\n")
    names = re.findall(r"^([A-Za-z0-9_:]+): test$", raw, re.M)
    require(len(set(names)) == len(names) and 5 <= len(names) <= 256, "bounded unique actual test catalogue")
    require(re.search(rf"\n{len(names)} tests?, 0 benchmarks?\n?\Z", raw) is not None, "actual catalogue summary agrees")
    require(set(NATIVE_TESTS) <= set(names), "exact required native tests are compiled")
    exact([row["name"] for row in value["runs"]], list(NATIVE_TESTS), "only five relevant native tests executed")
    for row in value["runs"]:
        exact(row["argv"], [argv[-1], row["name"], "--exact", "--nocapture", "--test-threads=1"], "single exact native test invocation")
        exact(row["exit_code"], 0, "native test process exited successfully")
        exact(common.load_file(folder, row["stderr"], 65536), b"", "native test stderr")
        text = common.load_file(folder, row["stdout"], 65536).decode("utf-8-sig").replace("\r\n", "\n")
        require(text.count("running 1 test\n") == 1 and text.count("test " + row["name"] + " ... ok\n") == 1,
                "exact native test actually ran once")
        summary = rf"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; {len(names) - 1} filtered out; finished in [0-9.]+s"
        require(len(re.findall(summary, text)) == 1, "no empty/filtered/native test failure masquerades as pass")
    return len(names)


def compile_evidence(folder, value, commit, signed):
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    build = value["compile"]
    exact(set(build), {"schema", "proof_commit", "listener_bound_before_compile", "port", "source", "builds"}, "native compile evidence shape")
    exact((build["schema"], build["proof_commit"], build["listener_bound_before_compile"]),
          ("pianino.rust-update-channel.compile.v1", commit, True), "bound compile-time fixture configuration")
    require(type(build["port"]) is int and 0 < build["port"] < 65536, "literal private loopback port")
    exact(build["source"], f"http://127.0.0.1:{build['port']}/channel/portable.zip", "exact compiled loopback URL")
    exact([row["role"] for row in build["builds"]], ["ordinary", "internal"], "separate ordinary/internal helper builds")
    exact(set(value["helpers"]), {"ordinary", "internal"}, "two exact retained owner helpers")
    helpers = {}
    for row in build["builds"]:
        role = row["role"]
        cfg = ["current_setup"] + (["current_setup_test", "current_native_proof"] if role == "internal" else [])
        argv = ["rustc", "--edition=2024", "-Dwarnings", "-Copt-level=2"]
        for flag in cfg:
            argv.extend(["--cfg", flag])
        argv.extend(["../Release3187Upgrade/Current/supervisor.rs", "-o"])
        exact(row["argv"][:-1], argv, "unchanged source-frozen owner compile command")
        require(PureWindowsPath(handoff.windows_path(row["argv"][-1])).name == ("Pianino_Setup_" + role + ".exe").lower(), "helper output identity")
        exact((row["cfg"], row["exit_code"], row["anchor"], row["source"]),
              (cfg, 0, signed["public"]["sha256"] if role == "internal" else None,
               build["source"] if role == "internal" else None), "test authority configured only in separate internal helper")
        common.load_file(folder, row["log"], 65536)
        helpers[role] = common.load_file(folder, value["helpers"][role], 16 << 20)
        require(helpers[role].startswith(b"MZ"), "actual compiled PE bytes")
    require(helpers["ordinary"] != helpers["internal"], "ordinary helper cannot be the configured test binary")
    ordinary = value["ordinary"]
    exact((ordinary["exit_code"], ordinary["output_exists"], ordinary["requests"]), (3, False, 0), "ordinary helper refuses before any network/output")
    raw = common.load_file(folder, ordinary["stdout"], 4096)
    match = re.fullmatch(rb"PNDOWNLOAD1 ERROR ([0-9a-f]+)\n", raw)
    require(match is not None and "Доверенный издатель не задан" in bytes.fromhex(match[1].decode()).decode(),
            "actual ordinary helper reports missing configured publisher")
    common.load_file(folder, ordinary["stderr"], 4096)
    return helpers, test_evidence(folder, value["native_tests"])


def request_windows(cases, rows):
    """Join network records to actual visible terminal/pending checkpoints."""
    first, second = (entry["value"] for entry in cases)
    panels = {r["stage"]: r for r in first["panels"]}
    wanted = {"notify": 3, "off-before": 3, "off-after": 3, "manual-off": 6, "cancel-held": 10,
              "cancelled": 10, "aba-held": 17, "aba-off": 17, "staged": 24, "staged-late": 24}
    for stage, count in wanted.items():
        exact(panels[stage]["http_count"], count, "actual HTTP prefix at " + stage)
    exact([r["phase"] for r in rows],
          ["notify"] * 3 + ["manual-off"] * 3 + ["cancel"] * 4 + ["aba-old"] * 7 + ["aba-new"] * 7 + ["next-launch"] * 7,
          "exact bounded sidecar/acquisition phase sequence")
    for phase, sequence in (("cancel", (*SIDECARS, "")),
                            ("aba-old", (*SIDECARS, *SIDECARS, "")),
                            ("aba-new", (*SIDECARS, *SIDECARS, "")),
                            ("next-launch", (*SIDECARS, *SIDECARS, ""))):
        exact([r["path"].removeprefix("/channel/portable.zip") for r in rows if r["phase"] == phase], list(sequence),
              "metadata authenticates before any ZIP acquisition " + phase)
    for phase in ("cancel", "aba-old"):
        item = next(r for r in rows if r["phase"] == phase and r["path"].endswith(".zip"))
        require(item["held"] and item["released"] and item["finished"]
                and item["body_bytes"] >= min(max(65536, item["content_length"] // 10), item["content_length"] - 1),
                "actual original ZIP prefix and cancelled response barrier")
    other = {r["stage"]: r for r in second["panels"]}
    exact((other["off-before"]["http_count"], other["off-after"]["http_count"], other["next-staged"]["http_count"],
           second["retained_launch"]["prior_requests"]), (24, 24, 31, 31), "next launch reuses completed authenticated bytes")


def verify_document(folder, value, commit):
    for key, expected in CLAIMS.items():
        require(type(value.get(key)) is type(expected), "native channel scope type " + key)
        exact(value[key], expected, "native channel scope " + key)
    exact(value["proof_commit"], common.identity(commit, 40), "exact proof source commit")
    exact(value["cleanup_errors"], [], "native owned cleanup result")
    document = common.parse_json(common.load_file(folder, value["pins"], 8192))
    pins = pins_value(document)
    exact(set(value["inputs"]), {"A", "B"}, "two unchanged original inputs")
    packages = {slot: contract.inspect_portable(common.load_file(folder, value["inputs"][slot], contract.MAX_ZIP),
                pins[slot]["portable_sha256"], pins[slot]["commit"]) for slot in "AB"}
    for package in packages.values():
        exact(package.schema, common.CURRENT_SCHEMA, "actual original fifteen-payload Portable")
        exact(package.inventory_sha256, common.inventory(package.files, package.schema), "original complete Portable inventory")
    exact(set(value["artifact_origins"]), {"A", "B"}, "actual successful source artifact origins")
    artifacts = {slot: artifact_origin(common.parse_json(common.load_file(folder, value["artifact_origins"][slot], 16384)), pins[slot], commit) for slot in "AB"}
    require(artifacts["A"]["id"] != artifacts["B"]["id"], "same source artifact cannot be relabeled as two actual builds")
    signed = signatures(folder / "signatures", document, packages, commit)
    exact([r["path"] for r in value["source_manifest"]], list(sources()), "complete exact producer/reader/product source inventory")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "source binding path")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source-bound native proof " + row["path"])
    exact(common.parse_json((folder / "source" / PIN_SOURCE).read_bytes()), document, "published frozen actual A/B pins")
    helpers, catalogue_count = compile_evidence(folder, value, commit, signed)
    envelope = next(row for row in signed["envelopes"] if row["name"] == "B")
    bodies = {"": packages["B"].raw, ".key": common.load_file(folder / "signatures", signed["public"], 384),
              ".pnup4": common.load_file(folder / "signatures", envelope["manifest"], 1024),
              ".sig": common.load_file(folder / "signatures", envelope["signature"], 384)}
    requests = common.parse_json(common.load_file(folder, value["http_requests"], 131072))
    http_requests(requests, bodies, value["compile"]["port"])
    exact([r["directory"] for r in value["cases"]], ["cases/policy-return", "cases/next-launch"], "two complete independent actual installations")
    results = []
    for entry in value["cases"]:
        case, local = entry["value"], folder / entry["directory"]
        exact(entry["directory"], "cases/" + case["name"], "case directory identity")
        exact(case["cleanup_errors"], [], "case owned cleanup")
        processes = process_evidence(case, pins, packages, helpers["internal"])
        states, replay = state_evidence(local, case, pins, packages, processes)
        profiles = profile_evidence(local, case)
        installation, raw_trace = retained_evidence(local, case, pins, packages, signed, folder / "signatures", helpers["internal"], states, processes)
        storage_evidence(local, case, pins, packages, value["compile"]["source"], installation, profiles)
        first_write = publication_order(case, packages, processes)
        trace = trace_evidence(raw_trace, case, pins, packages, processes)
        trace["raw"] = raw_trace
        transient = panel_evidence(local, case, pins, trace)
        exact([r["stage"] for r in case["application_observations"]], ["A-home", "A-library", "B-home", "B-library"], "two actual trial libraries")
        for row, slot, role, library in zip(case["application_observations"], ("A", "A", "B", "B"),
            ("first_studio", "first_studio", "update_studio", "update_studio"), (False, True, False, True)):
            setup.observation(row, slot, processes[role]["pid"], library)
            handoff.hwnd(row["hwnd"])
        results.append(dict(name=case["name"], actual_processes=len(processes), checkpoints=len(states),
            ui_actions=len(case["native_actions"]), channel_requests=len(trace["requests"]),
            actual_progress_frames=sum(map(len, trace["progress"].values())), captures=len(case["captures"]),
            first_B_release_creation_100ns=first_write, prior_processes_exited_before_first_B_release=True,
            actual_B_ready=True, final_sequence=replay["final"]["floor"], explicit_return=trace["explicit_return"],
            transient_uia_reads=transient, invalid_optional_stage_fallback=case["name"] == "next-launch"))
    request_windows(value["cases"], requests)
    return dict(schema="pianino.rust-update-channel.readback.v1", passed=True, proof_commit=commit,
        application_commits={slot: pins[slot]["commit"] for slot in "AB"},
        portable_sha256={slot: pins[slot]["portable_sha256"] for slot in "AB"},
        scope="unchanged-artifact internal-test sequence transition", http_requests=len(requests),
        notify_zip_requests=0, off_background_requests=0, manual_off_checked=True,
        cancelled_acquisition_joined=True, changed_policy_aba_did_not_replace_new_stage=True,
        automatic_next_launch=True, ordinary_helper_unconfigured=True, native_tests=len(NATIVE_TESTS),
        cfg_test_catalogue=catalogue_count, source_bindings=len(value["source_manifest"]), cases=results,
        windows_executed_by_reader=False, publisher_key_used=False, production_download_channel=False,
        physical_input=False, physical_audio=False, inference=False, release_accepted=False)


def verify(path, commit):
    return verify_document(path.parent, common.parse_json(contract.bounded_file(path, 2 << 20)), commit)


def negative_controls(path, commit):
    original = common.parse_json(contract.bounded_file(path, 2 << 20))
    mutations = (
        ("false-release-acceptance", lambda value: value.update(release_accepted=True)),
        ("missing-source", lambda value: value["source_manifest"].pop()),
        ("missing-native-test", lambda value: value["native_tests"]["runs"].pop()),
        ("early-B-publication", lambda value: value["cases"][0]["value"]["release_creation_times"][0].update(created_100ns=1)),
        ("old-policy-revived", lambda value: value["cases"][0]["value"]["panels"][-1]["channel"].update({"2": 3})),
        ("metadata-claimed-as-stage", lambda value: value["cases"][0]["value"]["panels"][-1]["channel"].update({"5": 1})),
        ("Off-network-count", lambda value: value["cases"][0]["value"]["panels"][2].update(http_count=4)),
        ("Off-without-polling", lambda value: value["cases"][0]["value"]["panels"][2]["channel"].update({"9": 0})),
        ("unowned-action", lambda value: value["cases"][0]["value"]["native_actions"][-1].update(pid=1)),
        ("wrong-next-launch-argv", lambda value: value["cases"][1]["value"]["retained_launch"].update(argv=["foreign.exe"])),
        ("invented-early-selection", lambda value: value["cases"][0]["value"]["states"][4].update(
            files=copy.deepcopy(value["cases"][0]["value"]["states"][-1]["files"]))),
        ("missing-retained-payload", lambda value: value["cases"][1]["value"]["retained"]["releases"][1]["files"].pop()),
    )
    failures = []
    for label, mutate in mutations:
        changed = copy.deepcopy(original)
        mutate(changed)
        try:
            verify_document(path.parent, changed, commit)
        except (ValueError, KeyError, TypeError, IndexError):
            failures.append(label)
        else:
            raise ValueError("false native claim was accepted: " + label)
    return failures


def extract_artifacts(folder, commit):
    import hashlib
    import zipfile
    document = common.parse_json(contract.bounded_file(ROOT / PIN_SOURCE, 8192))
    pins = pins_value(document)
    for slot in "AB":
        metadata = common.parse_json(contract.bounded_file(folder / ("artifact-" + slot + ".json"), 16384))
        origin = artifact_origin(metadata, pins[slot], commit)
        archive = folder / ("source-" + slot + ".zip")
        require(archive.is_file() and not archive.is_symlink() and archive.stat().st_size == origin["bytes"], "source artifact size changed")
        hashed = hashlib.sha256()
        with archive.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1 << 20), b""):
                hashed.update(chunk)
        exact(hashed.hexdigest(), origin["sha256"], "source artifact bytes match recorded GitHub digest")
        with zipfile.ZipFile(archive) as source:
            entries = source.infolist()
            require(0 < len(entries) <= 10000, "bounded source artifact entries")
            found = [entry for entry in entries if entry.filename == "Pianino_Studio_3.18.7_Rust_Portable.zip"]
            require(len(found) == 1, "exact Portable member absent or ambiguous")
            entry = found[0]
            require(not entry.is_dir() and not entry.flag_bits & 1 and 0 < entry.file_size <= contract.MAX_ZIP
                    and entry.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED), "invalid Portable member")
            with source.open(entry) as stream:
                raw = stream.read(entry.file_size + 1)
            exact(len(raw), entry.file_size, "complete original Portable bytes")
        package = contract.inspect_portable(raw, pins[slot]["portable_sha256"], pins[slot]["commit"])
        exact(package.schema, common.CURRENT_SCHEMA, "unchanged complete Portable")
        with (folder / ("portable-" + slot + ".zip")).open("xb") as target:
            target.write(raw)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--signature-inputs", action="store_true")
    parser.add_argument("--extract-artifacts", type=Path)
    parser.add_argument("--proof", type=Path)
    parser.add_argument("--negative-controls", action="store_true")
    for name in ("pins", "a-zip", "b-zip", "output"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.self_test:
        import unittest
        import test_rust_update_channel_receipt
        suite = unittest.defaultTestLoader.loadTestsFromModule(test_rust_update_channel_receipt)
        result = unittest.TextTestRunner(verbosity=2).run(suite)
        require(result.wasSuccessful(), "independent reader negative controls failed")
        print(json.dumps(dict(reader_controls=result.testsRun, native_evidence=False, release_accepted=False)))
        return
    common.identity(args.commit, 40)
    if args.extract_artifacts is not None:
        extract_artifacts(args.extract_artifacts, args.commit)
        return
    if args.signature_inputs:
        require(all(v is not None for v in (args.pins, args.a_zip, args.b_zip, args.output)), "exact signature input arguments")
        document, packages = inputs(args.pins, args.a_zip, args.b_zip)
        raw = (json.dumps(signature_inputs(document, packages, args.commit), ensure_ascii=False, indent=2) + "\n").encode()
        with args.output.open("xb") as target:
            target.write(raw)
        return
    require(args.proof is not None, "actual native proof path required")
    result = verify(args.proof, args.commit)
    if args.negative_controls:
        result["negative_controls"] = negative_controls(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
