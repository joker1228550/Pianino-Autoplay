"""Independent readback for one real Portable's private Setup/Studio channel.

This first transport proof does not exercise an upgrade or a Return ticket.
It reads retained bytes only; it never executes a PE or restores a user profile.
The internal signature covers one exact existing Portable, not a publisher.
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
import rust_setup_receipt as setup

ROOT, contract = setup.ROOT, setup.contract
require, exact, digest = common.require, common.exact, common.digest
SCHEMA = "pianino.rust-owner.transport.native.v1"
PIN_SCHEMA = "pianino.rust-owner.transport.inputs.v1"
PIN_SOURCE = "Release3187Package/rust_owner_handoff_inputs.json"
WORKFLOW_SOURCE = ".github/workflows/pianino-rust-owner-handoff.yml"
SOURCE_WORKFLOW = ".github/workflows/pianino-rust3187-reference.yml"
CLAIMS = dict(schema=SCHEMA, passed=True, single_package=True, full_upgrade=False,
              return_ticket_cancel_exercised=False, owner_close_cancel_exercised=True,
              application_ci_mode=True, preferences_ui_editable=False,
              updates_file_read_by_page=False, synthetic_profile=True, profile_songs=1,
              user_playlist_used=False, physical_input=False, physical_audio=False,
              inference=False, network_update_exercised=False, publisher_key_used=False,
              outer_packages_signed=False, production_installer=False, release_accepted=False)
PROFILE_STAGES = ("initial", "accepted", "shown-first", "close-cancelled", "shown-second", "launch-finished", "final")
STATE_STAGES = ("first-waiting", "first-ready", "accepted", "launch-waiting", "close-cancelled", "launch-finished", "final")
PROCESS_STAGES = ("launch", "attached", "shown-first", "close-dialog", "close-cancelled",
                  "shown-second", "updates-closed", "studio-exited", "helper-exited", "setup-idle", "setup-closed")
PANEL_STAGES = ("attached", "shown-first", "close-cancelled", "shown-second")
NATIVE_ACTIONS = ("minimize-first", "show-first", "close-setup", "cancel-setup-close",
                  "minimize-second", "show-second", "close-updates", "close-studio", "close-owner")
FRAMES = (("owner-updates-attached.png", "attached", "updates"),
          ("owner-setup-shown.png", "shown-first", "setup"),
          ("owner-setup-close-no.png", "close-dialog", "dialog"),
          ("owner-setup-shown-again.png", "shown-second", "setup"))
MAIN_CLASS = "Pianino.Neon.Preview.M1"
SETUP_CLASS = "PianinoNativeSetup1"
PANEL_CLASS = "Pianino.Neon.Updates"
PANEL_CAPTION = "Pianino Studio · Обновления"
NO_PROFILE = "Папка настроек обновлений недоступна. Закройте окно и проверьте выбранный профиль."
OWNER_AVAILABLE = "Связанный мастер установки доступен. Проверенное обновление пока не подготовлено."
PANEL_VALUES = {str(k): v for k, v in enumerate((1, 0, -1, -1, 0, 0, 0, 1, 96, 100, 5, 1), 1)}
SEARCH_VALUES = {str(k): v for k, v in {132: 0, 133: 1, 135: 1, 136: 1, 137: 7, 139: 0}.items()}
CONTROL_IDS = (*range(201, 205), *range(1001, 1008), *range(1011, 1016))


def sources():
    # The Setup helper is built at proof_commit; the real application keeps its
    # separately pinned Portable source_commit. Retain the actual controller,
    # server, shared protocol and all application Rust for honest comparison.
    inherited = (name for name in setup.SOURCE_FILES
                 if not name.startswith(".github/workflows/")
                 and name not in ("Release3187Package/rust_setup_inputs.json", "Release3187Package/rust_inputs.json"))
    application = sorted(p.relative_to(ROOT).as_posix() for p in (ROOT / "rust/crates").rglob("*.rs"))
    return tuple(dict.fromkeys((
        ".github/scripts/rust_owner_handoff_trial.py",
        ".github/scripts/rust_owner_handoff_receipt.py",
        ".github/scripts/rust_owner_handoff_signatures.ps1",
        PIN_SOURCE, WORKFLOW_SOURCE, "Release3187Upgrade/Current/owner.rs", *inherited, *application,
        *("rust/baseline/tools/" + name for name in (
            "accessibility_window.py", "accessibility_receipt.py", "accessibility_fixture.py",
            "accessibility_client.ps1", "accessibility_client.cs", "browser_window.py",
            "browser_receipt.py", "browser_lifecycle.py", "desktop_settings_window.py",
            "desktop_settings_receipt.py", "midi_output_receipt.py", "appearance_receipt.py",
            "draft_transfer_inputs.py", "update_settings_receipt.py", "update_settings_window.py",
            "webview2_loader.py")),
    )))


def flags(value):
    for key, expected in CLAIMS.items():
        exact(value.get(key), expected, "transport scope " + key)


def pins_value(value):
    exact(set(value), {"schema", "slots"}, "single-C pin fields")
    exact(value["schema"], PIN_SCHEMA, "single-C pin schema")
    exact(set(value["slots"]), {"C"}, "one actual Portable only")
    row = value["slots"]["C"]
    exact(set(row), {"commit", "portable_sha256", "run_id", "run_attempt", "sequence"}, "single-C identity fields")
    common.identity(row["commit"], 40)
    common.identity(row["portable_sha256"])
    for key in ("run_id", "run_attempt", "sequence"):
        require(type(row[key]) is int and 0 < row[key] < 2**64, "invalid single-C " + key)
    return row


def inputs(path, archive):
    value = common.parse_json(contract.bounded_file(path, 8192))
    # The actual C pin is published only after its native Portable exists.
    # There is intentionally no default/fabricated package in these scripts.
    published = common.parse_json(contract.bounded_file(ROOT / PIN_SOURCE, 8192))
    exact(value, published, "published single-C input pin")
    pin = pins_value(value)
    package = contract.inspect_portable(contract.bounded_file(archive), pin["portable_sha256"], pin["commit"])
    exact(package.schema, common.CURRENT_SCHEMA, "owner package includes its seven pinned fonts")
    exact(package.inventory_sha256, common.inventory(package.files, package.schema), "owner Portable inventory")
    return value, package


def signature_inputs(pins, package, commit):
    common.identity(commit, 40)
    pin = pins_value(pins)
    exact((package.source_commit, package.sha256), (pin["commit"], pin["portable_sha256"]), "exact single-C signing input")
    exact(package.schema, common.CURRENT_SCHEMA, "single-C signing schema")
    exact(package.inventory_sha256, common.inventory(package.files, package.schema), "independent signing inventory")
    fields = ["PNUP4", "PianinoStudio.Rust", "windows-x86_64", "internal-test", "portable",
              "3.18.7", "RSA3072-SHA256-PKCS1", "@ANCHOR@", str(pin["sequence"]),
              pin["commit"], str(len(package.raw)), package.sha256, package.inventory_sha256, ""]
    return dict(schema="pianino.rust-owner.transport.signature-inputs.v1", commit=commit,
                pins=pins, packets=[dict(name="C", fields=fields)])


def artifact_origin(value, pin, commit):
    """Read the retained result of the workflow's read-only GitHub API fetch.

    The API response is CI evidence, not a publisher signature. The Portable's
    bytes and source are independently rechecked against the frozen pin below.
    """
    exact(set(value), {"schema", "proof_commit", "repository", "source_commit", "run_id", "run_attempt",
                       "workflow_path", "source_status", "source_conclusion", "artifact"}, "artifact origin fields")
    exact({key: value[key] for key in ("schema", "proof_commit", "source_commit", "run_id", "run_attempt",
                                      "workflow_path", "source_status", "source_conclusion")},
          dict(schema="pianino.rust-owner.transport.artifact.v1", proof_commit=commit,
               source_commit=pin["commit"], run_id=pin["run_id"], run_attempt=pin["run_attempt"],
               workflow_path=SOURCE_WORKFLOW, source_status="completed", source_conclusion="success"),
          "exact successful native source run/attempt")
    require(type(value["repository"]) is str and re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", value["repository"]),
            "source repository identity missing")
    item = value["artifact"]
    exact(set(item), {"id", "name", "source_run_id", "source_commit", "bytes", "sha256", "api_digest", "expired"},
          "bounded source artifact fields")
    require(type(item["id"]) is int and 0 < item["id"] < 2**64 and type(item["bytes"]) is int
            and 0 < item["bytes"] <= 1 << 30, "artifact identity/size bound")
    common.identity(item["sha256"])
    exact({key: item[key] for key in ("name", "source_run_id", "source_commit", "api_digest", "expired")},
          dict(name=f"windows-piano-proof-{pin['run_id']}-{pin['run_attempt']}", source_run_id=pin["run_id"],
               source_commit=pin["commit"], api_digest="sha256:" + item["sha256"], expired=False),
          "downloaded artifact source and API digest")
    return item


def signatures(folder, pins, package, commit):
    value = common.parse_json(contract.bounded_file(folder / "owner-signatures.json", 16384))
    for key, expected in dict(schema="pianino.rust-owner.transport.signatures.v1", commit=commit,
            publisher_key_used=False, private_key_exported=False, outer_packages_signed=False, release_accepted=False).items():
        exact(value.get(key), expected, "single-C signature " + key)
    public = common.load_file(folder, value["public"], 384)
    exact((value["public"]["file"], len(public)), ("owner-public.bin", 384), "test public key")
    expected = signature_inputs(pins, package, commit)
    exact(common.parse_json(common.load_file(folder, value["input"], 16384)), expected, "single-C signature inputs")
    exact(value["input"]["file"], "owner-signature-inputs.json", "signature input path")
    exact([r["name"] for r in value["envelopes"]], ["C"], "single signed Portable scope")
    row = value["envelopes"][0]
    exact((row["manifest"]["file"], row["signature"]["file"]), ("owner-C.manifest", "owner-C.sig"), "single envelope paths")
    raw = common.load_file(folder, row["manifest"], 1024)
    expected_raw = "\n".join(digest(public) if field == "@ANCHOR@" else field
                             for field in expected["packets"][0]["fields"]).encode("ascii")
    exact(raw, expected_raw, "original PNUP4 signed bytes")
    common.verify_rsa(public, raw, common.load_file(folder, row["signature"], 384))
    return value


def identity_frame(raw, boot=False):
    require(len(raw) == 192, "owner frame must be exactly 192 bytes")
    if boot:
        exact(raw[:8], b"PNOWNB1\0", "owner bootstrap magic")
        exact(raw[20:24] + raw[104:], bytes(92), "owner bootstrap reserved bytes")
        pids = struct.unpack_from("<III", raw, 8)
        owner_nonce, launch_nonce, package = raw[32:48], raw[48:64], raw[64:96]
        hwnd, handle = struct.unpack_from("<Q", raw, 24)[0], struct.unpack_from("<Q", raw, 96)[0]
        require(0 < hwnd < 2**63 and 0 < handle < 2**63, "actual owner HWND/duplicated process handle absent")
    else:
        exact(raw[:8], b"PNOWNER\0", "owner packet magic")
        exact(struct.unpack_from("<H", raw, 8)[0], 1, "owner packet version")
        pids = struct.unpack_from("<III", raw, 12)
        owner_nonce, launch_nonce, package = raw[24:40], raw[40:56], raw[56:88]
    for value in pids:
        common.pid(value)
    require(len(set(pids)) == 3, "owner/helper/Studio process identities crossed")
    owner_nonce, launch_nonce = int.from_bytes(owner_nonce, "little"), int.from_bytes(launch_nonce, "little")
    require(owner_nonce and launch_nonce, "owner nonce is zero")
    result = dict(owner_pid=pids[0], helper_pid=pids[1], studio_pid=pids[2],
                  owner_nonce=f"{owner_nonce:032x}", launch_nonce=f"{launch_nonce:032x}", package=package.hex())
    if boot:
        result.update(owner_hwnd=hwnd, duplicated_handle=handle)
    return result


def packet(raw):
    """Independent, deliberately narrow decoder for the no-offer transport."""
    identity = identity_frame(raw)
    tag, = struct.unpack_from("<H", raw, 10)
    number, = struct.unpack_from("<Q", raw, 88)
    code, = struct.unpack_from("<H", raw, 160)
    require(tag in (1, 101, 201) and number > 0, "unexpected owner operation or zero sequence")
    exact(raw[96:160] + raw[162:], bytes(94), "no-offer/canonical owner packet")
    if tag == 201:
        require(code in (1, 2), "owner status unavailable in successful no-offer route")
    else:
        exact(code, 0, "unused owner packet code")
    return dict(identity=identity, tag=tag, number=number, code=code)


def owner_trace(raw, expected):
    """TXQ is queueing, not delivery. Client readbacks are checked separately."""
    require(type(raw) is bytes and 0 < len(raw) <= 65536 and raw.endswith(b"\n")
            and b"\r" not in raw, "owner trace bound/canonical lines")
    lines = raw.decode("ascii").splitlines()
    require(9 <= len(lines) <= 80, "owner trace record bound")
    match = re.fullmatch(r"PNOWNER-TRACE1 ([1-9][0-9]*) ([1-9][0-9]*) ([1-9][0-9]*) "
                        r"([0-9a-f]{32}) ([0-9a-f]{32}) ([0-9a-f]{64}) 0 0 -", lines[0])
    require(match is not None, "owner trace header or unexpected prepared offer")
    owner, helper, hwnd = map(int, match.group(1, 2, 3))
    header = dict(owner_pid=owner, helper_pid=helper, owner_hwnd=hwnd,
                  owner_nonce=match[4], launch_nonce=match[5], package=match[6])
    exact({key: header[key] for key in ("owner_pid", "helper_pid", "owner_hwnd", "package")},
          {key: expected[key] for key in ("owner_pid", "helper_pid", "owner_hwnd", "package")}, "actual trace owner")
    require(header["launch_nonce"] != expected["journal_nonce"], "bridge nonce reused the journal nonce")
    require(lines[1].startswith("BOOT "), "bootstrap must precede protocol packets")
    require(re.fullmatch(r"BOOT [0-9a-f]{384}", lines[1]), "raw bootstrap frame absent")
    bootstrap = identity_frame(bytes.fromhex(lines[1][5:]), True)
    identity = {key: bootstrap[key] for key in ("owner_pid", "helper_pid", "studio_pid", "owner_nonce", "launch_nonce", "package")}
    exact({key: bootstrap[key] for key in header}, header, "bootstrap and retained trace identity")
    exact(identity["studio_pid"], expected["studio_pid"], "bootstrap actual Studio")
    requests, shows, replies, revisions, availability = [], [], [], [], []
    pending, shown, peer_closed, ended, no_apply = None, False, False, False, False
    for ordinal, line in enumerate(lines[2:], 2):
        parts = line.split(" ")
        if parts[0] in ("RX", "TXQ"):
            require(not ended and not peer_closed and len(parts) == 2
                    and re.fullmatch(r"[0-9a-f]{384}", parts[1]), "raw protocol frame order/bound")
            value = packet(bytes.fromhex(parts[1]))
            exact(value["identity"], identity, "foreign owner frame")
            tag, number = value["tag"], value["number"]
            if tag == 201:
                require(parts[0] == "TXQ" and (not revisions or number > revisions[-1]), "status direction/revision")
                revisions.append(number)
                availability.append(value["code"])
            elif tag == 1:
                require(parts[0] == "RX" and revisions and pending is None and len(requests) < 2,
                        "unattached, repeated or extra ShowManager")
                exact(number, len(requests) + 1, "ShowManager sequence")
                pending, shown = number, False
                requests.append(dict(id=number, line=ordinal))
            else:
                require(parts[0] == "TXQ" and pending == number and shown, "Shown queued before actual window observation")
                replies.append(dict(id=number, line=ordinal))
                pending, shown = None, False
        elif parts[0] == "SHOW":
            require(not ended and not peer_closed and len(parts) == 6 and pending is not None and not shown,
                    "unexpected actual Show observation")
            exact(parts[1:], [str(pending), str(owner), str(hwnd), "1", "0"], "same visible restored owner")
            shows.append(dict(id=pending, line=ordinal))
            shown = True
        elif line == "PEER_CLOSED":
            require(not ended and not peer_closed and pending is None and len(replies) == 2, "early/late/duplicate peer close")
            peer_closed = True
        elif parts[0] == "EXIT":
            require(not ended and peer_closed and len(replies) == 2 and pending is None,
                    "exit before the two actual Shows and observed channel EOF")
            exact(parts[1:], [str(expected["studio_pid"]), "0", str(helper), "0", "1", "1", "1"],
                  "actual Studio/helper exit, Job, journal and snapshot")
            ended = True
        elif line == "NO_APPLY":
            require(ended and not no_apply, "no-apply verdict before actual completion")
            no_apply = True
        else:
            raise ValueError("unexpected owner trace operation: " + line.split(" ", 1)[0])
    require(ended and no_apply and peer_closed and len(requests) == len(shows) == len(replies) == 2 and revisions,
            "incomplete owner no-offer completion")
    exact((revisions, availability), ([1, 2, 3, 4, 5], [1, 2, 1, 2, 1]), "exact immutable no-offer status transitions")
    return dict(identity=identity, owner_hwnd=hwnd, requests=requests, shows=shows, replies=replies,
                status_revisions=revisions, peer_closed=peer_closed, no_apply=True)


def state(files, pin, package):
    """Single-C durable replay; Offer/Activate/rollback cannot occur here."""
    profile = files.get("profile.identity", b"")
    require(re.fullmatch(rb"PNPROFILE1 [0-9a-f]{64}\n", profile), "selected profile binding absent")
    records, pending, initialized = [], None, False
    fields = [str(pin["sequence"]), pin["commit"], str(len(package.raw)), pin["portable_sha256"], package.inventory_sha256]
    deployment = ("PNDEPLOY1 0 Initialize " + " ".join(fields) + "\n").encode("ascii")
    for name, raw in sorted(files.items()):
        if name == "profile.identity":
            continue
        if name in ("deployment.enabled", "deployment-00000000.record"):
            exact(raw, deployment, "single initialization only")
            initialized = True
        elif name == "launch.pending":
            match = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", raw)
            require(match is not None and int(match[2], 16) > 0, "malformed owned launch intent")
            exact(match[1].decode(), pin["portable_sha256"], "launch intent package")
            pending = dict(nonce=match[2].decode(), kind=match[3].decode())
        else:
            match = re.fullmatch(re.escape(pin["portable_sha256"]) + r"\.([01])\.trial", name)
            require(match is not None, "unknown or extra durable operation: " + name)
            frame = re.fullmatch(rb"PNTRIAL1 ([0-9a-f]{64}) ([01]) ([1-9][0-9]*) ([0-9a-f]{32}) (Started|Ready)\n", raw)
            require(frame is not None and int(frame[4], 16) > 0, "trial record malformed")
            exact((frame[1].decode(), frame[2].decode()), (pin["portable_sha256"], match[1]), "trial filename identity")
            records.append(dict(index=int(frame[2]), pid=common.pid(int(frame[3])), nonce=frame[4].decode(), event=frame[5].decode()))
    require(len(records) in (1, 2) and [r["index"] for r in records] == list(range(len(records)))
            and records[0]["event"] == "Started", "single trial sequence")
    if len(records) == 2:
        exact({k: records[1][k] for k in ("pid", "nonce", "event")},
              dict(pid=records[0]["pid"], nonce=records[0]["nonce"], event="Ready"), "exact accepted startup")
    if initialized:
        require(len(records) == 2 and all(n in files for n in ("deployment.enabled", "deployment-00000000.record")),
                "incomplete or unacknowledged initialization")
    if pending:
        exact(pending["kind"], "Accepted" if initialized else "Trial", "launch kind")
        if not initialized:
            exact(pending["nonce"], records[0]["nonce"], "actual first trial nonce")
    return dict(initialized=initialized, pending=pending, records=records)


def profile_evidence(folder, snapshots):
    exact([r["stage"] for r in snapshots], list(PROFILE_STAGES), "seven profile preservation stages")
    fixture = setup.fixture_files()
    exact(len(fixture), 9, "nine protected profile files")
    for row in snapshots:
        exact([r["path"] for r in row["files"]], sorted(fixture), "exact nine profile paths")
        actual = {r["path"]: common.load_file(folder, r) for r in row["files"]}
        exact(actual, fixture, "profile byte preservation " + row["stage"])
    return fixture


def bridge_values(processes, sent):
    return {str(k): v for k, v in enumerate((1, 1, processes["setup"]["pid"],
        processes["helper"]["pid"], processes["studio"]["pid"], 1, 0, 0, 0, 0, 0, sent))}


def hwnd(value):
    require(type(value) is int and 0 < value < 2**63, "invalid retained window identity")
    return value


def windows_path(value):
    require(type(value) is str and 0 < len(value) <= 32767 and "\0" not in value, "invalid actual Windows path")
    value = value.removeprefix("\\\\?\\")
    path = PureWindowsPath(value)
    require(path.is_absolute() and ".." not in path.parts, "relative or escaping native path")
    return str(path).casefold()


def process_evidence(value, pin, package, helper):
    rows = value["processes"]
    roles = ("setup", "first_helper", "first_studio", "helper", "studio")
    exact([r["role"] for r in rows], list(roles), "five retained process handles")
    processes = {r["role"]: r for r in rows}
    require(len({common.pid(r["pid"]) for r in rows}) == 5, "process PID reused while handles retained")
    for row in rows:
        exact(row["handle_pid"], row["pid"], "retained process handle identity")
        exact(row["exit_code"], 0, "actual normal process exit")
        require(type(row["created_100ns"]) is int and type(row["exited_100ns"]) is int
                and 0 < row["created_100ns"] <= row["exited_100ns"] < 2**64, "actual GetProcessTimes missing")
        app = row["role"].endswith("studio")
        exact(row["image_sha256"], digest(package.files["Pianino_Studio.exe"] if app else helper), "actual process image bytes")
        if app:
            expected = str(PureWindowsPath(value["installation_root"]) / "releases" / pin["portable_sha256"] / "Pianino_Studio.exe")
        else:
            expected = value["helper_path"]
        exact(windows_path(row["image_path"]), windows_path(expected), "owned process image path")
    owner, first_helper, first, child_helper, child = (processes[r] for r in roles)
    require(owner["created_100ns"] <= first_helper["created_100ns"] <= first["created_100ns"]
            <= first["exited_100ns"] <= first_helper["exited_100ns"] <= child_helper["created_100ns"]
            <= child["created_100ns"] <= child["exited_100ns"] <= child_helper["exited_100ns"]
            <= owner["exited_100ns"], "real process creation/exit ordering")
    samples = value["process_observations"]
    exact([r["stage"] for r in samples], list(PROCESS_STAGES), "process observation coverage")
    counts = (0, 0, 2, 3, 4, 6, 7, 8, 8, 8, 9)
    for row, actions in zip(samples, counts):
        exact(row["native_actions"], actions, "process/action order")
        exact([r["role"] for r in row["processes"]], ["setup", "helper", "studio"], "actual observed process roles")
        for observed in row["processes"]:
            role, code = observed["role"], observed["exit_code"]
            exact(observed["pid"], processes[role]["pid"], "observed retained process")
            if row["stage"] == "setup-closed" or role != "setup" and row["stage"] in ("helper-exited", "setup-idle"):
                exact(code, 0, "observed normal process completion")
            elif row["stage"] == "studio-exited" and role == "studio":
                exact(code, 0, "Studio exited before waiting on helper")
            elif row["stage"] == "studio-exited" and role == "helper":
                require(code is None or type(code) is int and code == 0, "helper failed during Studio close")
            else:
                exact(code, None, "owned process stopped before explicit normal close")
    return processes


def actual_window(row, process, klass, handle=None):
    exact(row["pid"], process["pid"], "actual window process")
    exact(row["class"], klass, "actual window class")
    hwnd(row["hwnd"])
    if handle is not None:
        exact(row["hwnd"], handle, "same owned HWND")
    for key in ("visible", "iconic", "enabled"):
        require(type(row[key]) is bool, "native window boolean missing")
    require(isinstance(row["caption"], str) and 0 < len(row["caption"]) < 32768, "native caption missing")
    return row["hwnd"]


def panel_evidence(value, processes):
    rows = value["panels"]
    exact([r["stage"] for r in rows], list(PANEL_STAGES), "four actual owner page observations")
    owner_hwnd, studio_hwnd = hwnd(value["setup_hwnd"]), hwnd(value["studio_hwnd"])
    panel_hwnd = hwnd(rows[0]["panel"]["hwnd"])
    require(len({owner_hwnd, studio_hwnd, panel_hwnd}) == 3, "crossed owner/Studio/page window")
    for row, sent, count in zip(rows, (0, 1, 1, 2), (0, 2, 4, 6)):
        exact(row["native_actions"], count, "owner page/action order")
        exact(row["bridge"], bridge_values(processes, sent), "received owner protocol state")
        exact(row["main_values"], {"0": 0, "43": 0, "120": 1, "133": 0, "139": 0, "315": 1},
              "Show did not replace/start the inactive Home document")
        page = row["panel"]
        exact((page["pid"], page["hwnd"], page["owner_hwnd"], page["class"], page["caption"]),
              (processes["studio"]["pid"], panel_hwnd, studio_hwnd, PANEL_CLASS, PANEL_CAPTION), "actual native Updates ownership")
        exact((page["client"], page["dpi"], page["visible"]), ([720, 568], 96, True), "actual Updates size")
        exact(page["values"], PANEL_VALUES, "read-only profile with attached no-offer owner")
        exact((page["combo_selection"], page["combo_items"]),
              (-1, ["Загружать автоматически", "Только уведомлять", "Не проверять"]), "no hidden profile override")
        exact(page["child_inventory"], sorted(CONTROL_IDS), "actual Updates controls")
        exact(set(page["controls"]), {str(i) for i in CONTROL_IDS}, "complete native controls")
        controls = page["controls"]
        require(len({hwnd(r["hwnd"]) for r in controls.values()}) == len(CONTROL_IDS), "native child reused")
        for key, control in controls.items():
            ident = int(key)
            exact(control["pid"], processes["studio"]["pid"], "Updates child owner")
            exact(control["visible"], True, "Updates native child visible")
            expected_class = "combobox" if ident == 1001 else "button" if 1002 <= ident <= 1007 else "static"
            exact(control["class"].lower(), expected_class, "Updates native child class")
            expected_enabled = ident not in (1001, 1003, 1006, 1007)
            exact(control["enabled"], expected_enabled, "no-offer Updates action availability")
            x, y, right, bottom = control["rect"]
            require(all(type(n) is int for n in control["rect"]) and 0 <= x < right <= 720
                    and 0 <= y < bottom <= 568, "native Updates child outside client")
        for key, text in {"1005": "Открыть мастер…", "1007": "Перезапустить и обновить",
                "1011": "Сохранённый режим: недоступен", "1012": NO_PROFILE,
                "1013": "Канал обновлений не настроен.\nПроверка и загрузка из сети сейчас недоступны.",
                "1014": OWNER_AVAILABLE,
                "1015": NO_PROFILE if sent == 0 else "Связанный мастер установки открыт."}.items():
            exact(controls[key]["text"], text, "actual owner page explanation " + key)
        setup_window = row["setup"]
        actual_window(setup_window, processes["setup"], SETUP_CLASS, owner_hwnd)
        exact((setup_window["visible"], setup_window["iconic"], setup_window["enabled"]),
              (True, False, True), "same available Setup after Show/cancel")
        exact(setup_window["controls"], {"203": False, "204": False, "208": False, "209": True}, "Setup remains busy with live Studio")
    dialog = value["dialog"]
    actual_window(dialog["window"], processes["setup"], "#32770")
    exact((dialog["window"]["caption"], dialog["owner_hwnd"]), ("Остановить действие", owner_hwnd), "real busy-close confirmation owner")
    exact((dialog["window"]["visible"], dialog["window"]["iconic"], dialog["window"]["enabled"]), (True, False, True), "live close confirmation")
    setup.setup_geometry(dialog["geometry"], True)
    exact((dialog["geometry"]["pid"], dialog["geometry"]["hwnd"], dialog["geometry"]["default_id"]),
          (processes["setup"]["pid"], dialog["window"]["hwnd"], 7), "default No in same Setup confirmation")
    # MessageBox supplies localized system labels. The observed Windows-2022
    # image uses Yes/No; the native command identity/default remains 7 in both.
    require(isinstance(dialog["buttons"], dict) and set(dialog["buttons"]) == {"6", "7"}
            and all(type(v) is str for v in dialog["buttons"].values()), "actual native choices missing")
    labels = {key: label.removeprefix("&") for key, label in dialog["buttons"].items()}
    require(labels in ({"6": "Yes", "7": "No"}, {"6": "Да", "7": "Нет"}),
            "actual native Yes/No choices")
    exact(dialog["native_actions"], 3, "dialog observed after ordinary WM_CLOSE")
    exact(value["dialog_closed_after_no"], True, "cancelled close dialog remains open")
    return panel_hwnd


def action_evidence(value, processes, panel_hwnd):
    actions = value["native_actions"]
    exact([r["label"] for r in actions], list(NATIVE_ACTIONS), "exact ordinary native actions")
    owner, studio = value["setup_hwnd"], value["studio_hwnd"]
    dialog = value["dialog"]["window"]["hwnd"]
    expected = (("setup", owner, "ShowWindow/SW_MINIMIZE", None),
                ("studio", panel_hwnd, "BM_CLICK", 1005),
                ("setup", owner, "WM_CLOSE", None),
                ("setup", dialog, "BM_CLICK", 7),
                ("setup", owner, "ShowWindow/SW_MINIMIZE", None),
                ("studio", panel_hwnd, "BM_CLICK", 1005),
                ("studio", panel_hwnd, "BM_CLICK", 1004),
                ("studio", studio, "WM_CLOSE", None),
                ("setup", owner, "BM_CLICK", 208))
    for index, (row, (role, handle, message, control)) in enumerate(zip(actions, expected), 1):
        exact({key: row[key] for key in ("ordinal", "pid", "hwnd", "message", "control_id", "physical")},
              dict(ordinal=index, pid=processes[role]["pid"], hwnd=handle, message=message, control_id=control, physical=False),
              "actual action ownership/order")
        if control is not None:
            hwnd(row["control_hwnd"])
            exact(row["enabled"], True, "actual enabled native control")
            if control in (1004, 1005):
                exact(row["control_hwnd"], value["panels"][0]["panel"]["controls"][str(control)]["hwnd"], "same actual Updates button")
            if control == 7:
                no = next(r for r in value["dialog"]["geometry"]["controls"] if r["id"] == "7")
                exact(row["control_hwnd"], no["hwnd"], "actual No button")
        if message == "ShowWindow/SW_MINIMIZE":
            exact(row["iconic_after"], True, "Setup was not minimized before its Show request")


def search_control_ready(nodes, editing):
    """Observe the completed Button -> Edit transition before the next action."""
    node = nodes.get("controls.find", {})
    return (node.get("automation_id") == "controls.find"
            and node.get("enabled") is True and node.get("offscreen") is False
            and node.get("control_type") == (50004 if editing else 50000)
            and (10002 if editing else 10000) in node.get("patterns", [])
            and (not editing or (node.get("value") == "" and node.get("value_readonly") is False)))


def read_search(folder, report, pid, hwnd, *, prefix, search_label, open_label):
    """Read the shared settings route, retaining every bounded snapshot reply."""
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from accessibility_receipt import tree
    from midi_output_receipt import SNAPSHOT_ATTEMPTS, snapshot_attempts
    raw = common.load_file(folder, report["transcript"], 8 << 20)
    lines = raw.splitlines(keepends=True)
    replies = [common.parse_json(line) for line in lines]
    commands = report["commands"]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    exact((report["client"], report["client_exit"], replies[0]), (ready, 0, ready), "real UIA MTA client")
    require(9 <= len(commands) <= 6 + 3 * SNAPSHOT_ATTEMPTS and len(lines) == len(commands) + 1,
            "bounded exact UIA transcript")
    expected = [(prefix + "_bind", dict(op="bind", hwnd=hwnd, pid=pid)),
        (prefix + "_controls", dict(op="invoke", id="home.controls", text="", number=0)),
        (prefix + "_controls_ready", None),
        (prefix + "_find", dict(op="invoke", id="controls.find", text="", number=0)),
        (prefix + "_find_ready", None),
        (prefix + "_query", dict(op="set-value", id="controls.find", text="обновления", number=0)),
        (search_label, None),
        (open_label, dict(op="invoke", id="controls.open-updates", text="", number=0)),
        ("client_quit", dict(op="quit"))]
    for index, (command, reply) in enumerate(zip(commands, replies[1:]), 1):
        exact((command["ordinal"], command["response_bytes"], command["response_sha256"]),
              (index, len(lines[index]), digest(lines[index])), "retained UIA response binding")
    transient = snapshot_attempts(commands, replies[1:])
    cursor, snapshots = 0, {}
    for label, wanted in expected:
        if wanted is None:
            indices = []
            while cursor < len(commands) and commands[cursor]["request"].get("op") == "snapshot":
                command = commands[cursor]
                exact(command["label"], label + "_snapshot_" + str(len(indices)), "ordered fresh readiness group")
                indices.append(cursor + 1); cursor += 1
            require(indices and replies[indices[-1]].get("ok") is True, "readiness read did not complete")
            nodes = tree(replies[indices[-1]]["result"], pid)
            if label != search_label:
                require(search_control_ready(nodes, label == prefix + "_find_ready"), "settings action is not ready: " + label)
            snapshots[label] = (indices[-1], nodes)
            continue
        require(cursor < len(commands), "missing ordinary Updates action")
        command, reply = commands[cursor], replies[cursor + 1]
        exact((command["label"], command["request"]), (label, wanted), "one ordinary Updates action after its readiness read")
        require(reply.get("ok") is True, "UIA action failed; no action retry allowed")
        if cursor == 0:
            exact((reply["result"]["process_id"], reply["result"]["automation_id"]),
                  (pid, "pianino.studio"), "actual Studio automation provider")
        else:
            exact(reply.get("result"), True, "actual UIA action result")
        cursor += 1
    exact(cursor, len(commands), "unlisted ordinary Updates action/read")
    selected, nodes = snapshots[search_label]
    require(nodes.get("controls.find", {}).get("value") == "обновления", "wrong settings query")
    result = nodes.get("controls.open-updates", {})
    require(result.get("name") == "Обновления" and result.get("enabled") is True
            and result.get("offscreen") is False, "ordinary update settings result absent")
    return selected, transient


def accessibility(folder, value, processes):
    selected, transient = read_search(folder, value["accessibility"], processes["studio"]["pid"],
        value["studio_hwnd"], prefix="owner", search_label="owner_search", open_label="owner_open")
    exact(value["opening"], dict(panel_hwnd=value["panels"][0]["panel"]["hwnd"],
          query_command=selected, invoke_command=selected + 1, search_values=SEARCH_VALUES), "exact settings destination7")
    return transient


def search_readiness_self_test(*, prepared=False, reader=None):
    """Ten bounded transcript controls; no input packages or native execution."""
    reader = accessibility if reader is None else reader
    failures = []
    # A successful Invoke acknowledges queuing, not the next page/ValuePattern.
    # Recompute a tiny complete transcript so missing/early reads cannot hide
    # behind otherwise-correct command response hashes.
    with tempfile.TemporaryDirectory(prefix="pianino-owner-search-readiness-") as temporary:
        folder, pid, hwnd = Path(temporary), 107, 301
        def node(ident, role, patterns, **extra):
            return dict(automation_id=ident, process_id=pid, runtime_id=[42, len(ident), role],
                name=ident, control_type=role, enabled=True, focusable=True, focused=False,
                offscreen=False, control=True, content=True, bounds_empty=False,
                bounds=[0, 0, 40, 20], patterns=patterns,
                parent="" if ident == "pianino.studio" else "pianino.studio", **extra)
        def snapshot(editing, query=""):
            find = node("controls.find", 50004 if editing else 50000, [10002] if editing else [10000])
            if editing: find.update(value=query, value_readonly=False)
            nodes = [node("pianino.studio", 50033, []), find]
            if query:
                result = node("controls.open-updates", 50000, [10000]); result["name"] = "Обновления"
                nodes.append(result)
            return dict(ok=True, result=dict(process_id=pid, focused="controls.find", nodes=nodes))
        def action(label, op, identity=None):
            request = dict(op=op) if identity is None else dict(op=op, id=identity, text="", number=0)
            return [label, request, dict(ok=True, result=True)]
        route = [["return_bind", dict(op="bind", pid=pid, hwnd=hwnd),
                  dict(ok=True, result=dict(process_id=pid, automation_id="pianino.studio"))],
            action("return_controls", "invoke", "home.controls"),
            ["return_controls_ready_snapshot_0", dict(op="snapshot"), snapshot(False)],
            action("return_find", "invoke", "controls.find"),
            ["return_find_ready_snapshot_0", dict(op="snapshot"), snapshot(True)],
            action("return_query", "set-value", "controls.find"),
            ["return_first_snapshot_0", dict(op="snapshot"), snapshot(True, "обновления")],
            action("return_open_first", "invoke", "controls.open-updates"), action("client_quit", "quit")]
        route[5][1]["text"] = "обновления"
        if not prepared:
            for entry in route:
                entry[0] = entry[0].replace("return_", "owner_")
            route[6][0], route[7][0] = "owner_search_snapshot_0", "owner_open"
        selected_label = "return_first_snapshot_0" if prepared else "owner_search_snapshot_0"
        def check_route(entries):
            ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
            raw = [(json.dumps(ready) + "\n").encode()]
            commands = []
            for index, (label, request, reply) in enumerate(entries, 1):
                data = (json.dumps(reply, ensure_ascii=False) + "\n").encode()
                commands.append(dict(ordinal=index, label=label, request=request,
                    response_bytes=len(data), response_sha256=digest(data))); raw.append(data)
            data = b"".join(raw); (folder / "search.jsonl").write_bytes(data)
            selected = next(i for i, entry in enumerate(entries, 1) if entry[0] == selected_label)
            value = dict(studio_hwnd=hwnd, panels=[dict(panel=dict(hwnd=302))],
                openings=[dict(panel_hwnd=302, query_command=selected, invoke_command=selected+1,
                               search_values=SEARCH_VALUES)],
                accessibility=dict(client=ready, client_exit=0, commands=commands,
                    transcript=dict(file="search.jsonl", bytes=len(data), sha256=digest(data))))
            if not prepared: value["opening"] = value.pop("openings")[0]
            return reader(folder, value, dict(studio=dict(pid=pid)))
        exact(check_route(route), 0, "tiny observed settings transitions")
        for label, mutate in (
            ("search-missing-controls-read", lambda r: r.pop(2)),
            ("search-missing-edit-read", lambda r: r.pop(4)),
            ("search-edit-before-find", lambda r: r.__setitem__(slice(3,5), [r[4], r[3]])),
            ("search-button-still-old", lambda r: r[4].__setitem__(2, snapshot(False))),
            ("search-disabled-edit", lambda r: r[4][2]["result"]["nodes"][1].update(enabled=False)),
            ("search-offscreen-edit", lambda r: r[4][2]["result"]["nodes"][1].update(offscreen=True)),
            ("search-readonly-edit", lambda r: r[4][2]["result"]["nodes"][1].update(value_readonly=True)),
            ("search-without-value-pattern", lambda r: r[4][2]["result"]["nodes"][1].update(patterns=[])),
            ("search-unreset-query", lambda r: r[4][2]["result"]["nodes"][1].update(value="previous")),
            ("search-repeated-Find", lambda r: r.insert(4, copy.deepcopy(r[3])))):
            changed_route = copy.deepcopy(route); mutate(changed_route)
            failures.append(rejects(lambda r=changed_route: check_route(r), label))
    return failures


def captures(folder, value, processes):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from browser_receipt import png_pixels
    exact([(r["file"], r["stage"], r["surface"]) for r in value["captures"]], list(FRAMES), "four actual captured surfaces")
    for row in value["captures"]:
        raw = common.load_file(folder, row, 8 << 20)
        exact(row["capture"], "PrintWindow-owned-client", "actual window capture API")
        if row["surface"] == "updates":
            page = value["panels"][0]["panel"]
            exact((row["pid"], row["hwnd"], row["width"], row["height"], row["theme"]),
                  (processes["studio"]["pid"], page["hwnd"], 720, 568, "neon"), "captured actual Updates page")
            width, height, rgb = png_pixels(raw, (720, 568))
            colors = Counter(zip(rgb[::3], rgb[1::3], rgb[2::3]))
            require(len(colors) == row["colors"] and colors[(8, 9, 20)] > 1000
                    and colors[(20, 22, 43)] > 1000 and colors[(43, 48, 75)] > 30
                    and colors[(68, 255, 223)] > 20, "blank or wrong native Updates frame")
            require(row["capture_flags"] in (1, 3), "unexpected capture flags")
        else:
            dialog = row["surface"] == "dialog"
            geometry = row["geometry"]
            setup.setup_geometry(geometry, dialog)
            expected_hwnd = value["dialog"]["window"]["hwnd"] if dialog else value["setup_hwnd"]
            exact((row["pid"], row["hwnd"], geometry["pid"], geometry["hwnd"]),
                  (processes["setup"]["pid"], expected_hwnd, processes["setup"]["pid"], expected_hwnd), "captured same actual Setup")
            result, rgb = setup.native_png(raw, *geometry["client"], dialog=dialog, pixels=True)
            exact({k: row[k] for k in result}, result, "native Setup pixel readback")
            setup.neon_controls(rgb, *geometry["client"], geometry)


def verify_document(folder, value, commit):
    flags(value)
    exact(value["proof_commit"], common.identity(commit, 40), "owner helper/controller source identity")
    exact(value.get("cleanup_errors"), [], "owned cleanup failed")
    pins = common.parse_json(common.load_file(folder, value["pins"], 8192))
    pin = pins_value(pins)
    source_artifact = artifact_origin(common.parse_json(common.load_file(folder, value["artifact_origin"], 16384)), pin, commit)
    exact(value["application_commit"], pin["commit"], "real Portable source separate from proof source")
    package = contract.inspect_portable(common.load_file(folder, value["portable"], contract.MAX_ZIP),
                                        pin["portable_sha256"], pin["commit"])
    exact(package.schema, common.CURRENT_SCHEMA, "current complete owner Portable")
    signed = signatures(folder / "signatures", pins, package, commit)
    anchor = signed["public"]["sha256"]
    exact([r["path"] for r in value["source_manifest"]], list(sources()), "transitive owner proof sources")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "rebound owner source")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source " + row["path"])
    exact(common.parse_json((folder / "source" / PIN_SOURCE).read_bytes()), pins, "source-frozen actual C pin")
    helper = common.load_file(folder, value["helper"], 16 << 20)
    require(helper.startswith(b"MZ"), "actual internal Setup executable missing")
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    build = common.parse_json(common.load_file(folder, value["compile"], 8192))
    exact(build, dict(schema="pianino.rust-owner.transport.compile.v1", proof_commit=commit,
        rustc="1.88.0", target="x86_64-pc-windows-msvc",
        internal_cfg=["current_setup", "current_setup_test", "current_native_proof"],
        internal_anchor=anchor, publisher_key_used=False), "internal CI owner compile contract")
    processes = process_evidence(value, pin, package, helper)
    raw_states, states = {}, {}
    exact([r["stage"] for r in value["states"]], list(STATE_STAGES), "exact durable owner states")
    for row in value["states"]:
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        require(len(files) == len(row["files"]), "duplicate journal snapshot member")
        raw_states[row["stage"]], states[row["stage"]] = files, state(files, pin, package)
    first, ready, accepted = (states[name] for name in STATE_STAGES[:3])
    exact((first["initialized"], ready["initialized"], accepted["initialized"]), (False, False, True), "first acceptance before installation commit")
    exact((len(first["records"]), len(ready["records"]), len(accepted["records"])), (1, 2, 2), "single real PNREADY trial")
    for row in states.values():
        for record in row["records"]:
            exact(record["pid"], processes["first_studio"]["pid"], "no hidden later startup trial")
    require(first["pending"] is not None and ready["pending"] == first["pending"]
            and accepted["pending"] is None, "first launch completion journal")
    waiting = states["launch-waiting"]
    require(waiting["initialized"] and waiting["pending"] is not None
            and waiting["pending"]["kind"] == "Accepted"
            and waiting["pending"]["nonce"] != first["pending"]["nonce"], "fresh ordinary owned launch")
    exact(raw_states["close-cancelled"], raw_states["launch-waiting"], "Setup No changed live journal")
    baseline = raw_states["accepted"]
    exact({k: v for k, v in raw_states["launch-waiting"].items() if k != "launch.pending"}, baseline,
          "ordinary launch altered accepted records")
    for stage in ("launch-finished", "final"):
        exact(raw_states[stage], baseline, "ordinary close must clear only the launch intent")
    root = value["retained"]
    marker = common.load_file(folder, root["identity"], 131400)
    exact(marker, common.load_file(folder, root["intent"], 131400), "immutable installation root")
    profile_binding = setup.setup_identity(marker, anchor, pin["portable_sha256"], digest(helper))
    encoded_profile = marker.decode("ascii").split("\n")[2]
    actual_profile = b"".join(int(encoded_profile[i:i + 4], 16).to_bytes(2, "little")
                              for i in range(0, len(encoded_profile), 4)).decode("utf-16-le")
    exact(windows_path(actual_profile), windows_path(value["selected_profile"]), "actual selected profile path")
    exact(baseline["profile.identity"], profile_binding, "selected profile binding")
    exact(common.load_file(folder, root["launcher"], 16 << 20), helper, "retained Setup bytes")
    exact(root["release_directories"], [pin["portable_sha256"]], "no second release materialized")
    exact(root["package_directories"], [pin["portable_sha256"]], "no additional update package staged")
    exact([r["path"] for r in root["payloads"]], sorted(common.payload_order(package.files, package.schema)), "exact fifteen retained payloads")
    for row in root["payloads"]:
        exact(common.load_file(folder, row, 128 << 20), package.files[row["path"]], "actual retained payload " + row["path"])
    exact([r["path"] for r in root["envelope"]], ["portable.zip", "portable.zip.key", "portable.zip.pnup4", "portable.zip.sig"], "exact retained transport")
    envelope = signed["envelopes"][0]
    expected = (package.raw, common.load_file(folder / "signatures", signed["public"], 384),
                common.load_file(folder / "signatures", envelope["manifest"], 1024),
                common.load_file(folder / "signatures", envelope["signature"], 384))
    for row, raw in zip(root["envelope"], expected):
        exact(common.load_file(folder, row, contract.MAX_ZIP), raw, "retained original envelope")
    logs = root["logs"]
    exact([r["path"] for r in logs], ["00000000-first.log", "00000000-install-init.log", "00000000-launch-installed.log"], "exact three native commands; no Apply/Offer/new launch")
    logs = {r["path"]: common.load_file(folder, r, 16384) for r in logs}
    verified = f"VERIFIED {pin['sequence']} {pin['commit']} {pin['portable_sha256']}"
    ready_raw = common.load_file(folder, value["ready"], 160)
    common.ready_frame(ready_raw, pin["portable_sha256"], processes["first_studio"]["pid"], first["pending"]["nonce"])
    first_lines = [f"PNSETUP-COMMAND1 first {processes['first_helper']['pid']}", verified,
                   f"STARTED {processes['first_studio']['pid']}", ready_raw.decode("ascii").rstrip("\n"), "ACCEPTED", "EXIT 0"]
    exact(logs["00000000-first.log"], ("\n".join(first_lines) + "\n").encode(), "raw real first acknowledgement/exit")
    init = logs["00000000-install-init.log"].decode("ascii").splitlines()
    require(init and re.fullmatch(r"PNSETUP-COMMAND1 install-init [1-9][0-9]*", init[0]), "initialization command identity")
    exact(init[1:], [verified, "INITIALIZATION READY " + pin["portable_sha256"],
                    f"INSTALLED {pin['portable_sha256']} {pin['sequence']} {pin['sequence']} - -"], "single accepted initialization")
    launch = [f"PNSETUP-COMMAND1 launch-installed {processes['helper']['pid']}", verified,
              f"INSTALLED {pin['portable_sha256']} {pin['sequence']} {pin['sequence']} - -",
              f"STARTED {processes['studio']['pid']}", "EXIT 0"]
    exact(logs["00000000-launch-installed.log"], ("\n".join(launch) + "\n").encode(), "ordinary launch has no invented Ready")
    exact(root["trace"]["path"], "00000000-launch-installed.pnowner", "same command-stem owner trace")
    trace = owner_trace(common.load_file(folder, root["trace"], 65536), dict(
        owner_pid=processes["setup"]["pid"], helper_pid=processes["helper"]["pid"], studio_pid=processes["studio"]["pid"],
        owner_hwnd=value["setup_hwnd"], package=pin["portable_sha256"], journal_nonce=waiting["pending"]["nonce"]))
    observations = value["application_observations"]
    exact([r["step"] for r in observations], ["first-home", "first-library", "launch-home"], "real app bootstrap and launch observations")
    for row, role, library in zip(observations, ("first_studio", "first_studio", "studio"), (False, True, False)):
        setup.observation(row, "C", processes[role]["pid"], library)
    profile_evidence(folder, value["profile_inventories"])
    panel_hwnd = panel_evidence(value, processes)
    action_evidence(value, processes, panel_hwnd)
    transient = accessibility(folder, value, processes)
    captures(folder, value, processes)
    return dict(schema="pianino.rust-owner.transport.readback.v1", passed=True,
        proof_commit=commit, application_commit=pin["commit"], portable_sha256=package.sha256,
        application_launches=2, managed_commands=3, owner_show_requests=2, owner_close_cancel_exercised=True,
        full_upgrade=False, return_ticket_cancel_exercised=False, no_apply=True,
        profile_files=9, profile_stages=len(PROFILE_STAGES), captures=len(FRAMES),
        source_artifact_id=source_artifact["id"], source_artifact_sha256=source_artifact["sha256"],
        transient_uia_reads=transient, status_revisions=trace["status_revisions"],
        native_evidence_read=True, windows_executed_by_reader=False, release_accepted=False)


def verify(path, commit):
    return verify_document(path.parent, common.parse_json(contract.bounded_file(path, common.MAX_SMALL)), commit)


def rejects(call, label):
    try:
        call()
    except (ValueError, KeyError, TypeError, UnicodeError, struct.error, IndexError):
        return label
    raise ValueError("negative control accepted: " + label)


def synthetic_trace():
    """Parser fixture only. Never a Portable pin or claimed Windows evidence."""
    expected = dict(owner_pid=101, helper_pid=102, studio_pid=103, owner_hwnd=201,
                    package="45" * 32, journal_nonce="7" * 32)
    owner_nonce, nonce = 0x1234, 0x5678
    boot = bytearray(192)
    boot[:8] = b"PNOWNB1\0"
    struct.pack_into("<III", boot, 8, 101, 102, 103)
    struct.pack_into("<Q", boot, 24, 201)
    boot[32:48], boot[48:64] = owner_nonce.to_bytes(16, "little"), nonce.to_bytes(16, "little")
    boot[64:96] = bytes.fromhex(expected["package"])
    struct.pack_into("<Q", boot, 96, 305)

    def frame(tag, number, code=0):
        raw = bytearray(192)
        raw[:8] = b"PNOWNER\0"
        struct.pack_into("<HHIII", raw, 8, 1, tag, 101, 102, 103)
        raw[24:40], raw[40:56] = boot[32:48], boot[48:64]
        raw[56:88] = boot[64:96]
        struct.pack_into("<Q", raw, 88, number)
        struct.pack_into("<H", raw, 160, code)
        return bytes(raw).hex()

    lines = [f"PNOWNER-TRACE1 101 102 201 {owner_nonce:032x} {nonce:032x} {expected['package']} 0 0 -",
             "BOOT " + boot.hex(), "TXQ " + frame(201, 1, 1)]
    for request in (1, 2):
        lines += ["RX " + frame(1, request), "TXQ " + frame(201, request * 2, 2),
                  f"SHOW {request} 101 201 1 0", "TXQ " + frame(101, request),
                  "TXQ " + frame(201, request * 2 + 1, 1)]
    lines += ["PEER_CLOSED", "EXIT 103 0 102 0 1 1 1", "NO_APPLY"]
    return ("\n".join(lines) + "\n").encode(), expected


def self_test():
    raw, expected = synthetic_trace()
    accepted = owner_trace(raw, expected)
    exact(accepted["status_revisions"], [1, 2, 3, 4, 5], "independent fixture status revisions")
    failures = []

    def bad(label, data, wanted=expected):
        failures.append(rejects(lambda: owner_trace(data, wanted), label))

    bad("trace-truncated", raw[:-1])
    bad("trace-crlf", raw.replace(b"\n", b"\r\n"))
    bad("wrong-owner", raw, dict(expected, owner_pid=999))
    bad("wrong-helper", raw, dict(expected, helper_pid=999))
    bad("wrong-studio", raw, dict(expected, studio_pid=999))
    bad("wrong-hwnd", raw, dict(expected, owner_hwnd=999))
    bad("wrong-package", raw, dict(expected, package="f" * 64))
    bad("journal-is-not-bridge-nonce", raw, dict(expected, journal_nonce=f"{0x5678:032x}"))
    for label, before, after in (("prepared-offer", b" 0 0 -\n", b" 1 1 -\n"),
            ("foreign-shown-pid", b"SHOW 1 101 201", b"SHOW 1 999 201"),
            ("foreign-shown-hwnd", b"SHOW 1 101 201", b"SHOW 1 101 999"),
            ("not-visible", b"SHOW 1 101 201 1 0", b"SHOW 1 101 201 0 0"),
            ("still-minimized", b"SHOW 1 101 201 1 0", b"SHOW 1 101 201 1 1"),
            ("failed-studio", b"EXIT 103 0 102 0 1 1 1", b"EXIT 103 7 102 0 1 1 1"),
            ("failed-helper", b"EXIT 103 0 102 0 1 1 1", b"EXIT 103 0 102 7 1 1 1"),
            ("job-still-active", b"EXIT 103 0 102 0 1 1 1", b"EXIT 103 0 102 0 0 1 1"),
            ("pending-not-cleared", b"EXIT 103 0 102 0 1 1 1", b"EXIT 103 0 102 0 1 0 1"),
            ("snapshot-changed", b"EXIT 103 0 102 0 1 1 1", b"EXIT 103 0 102 0 1 1 0"),
            ("unexpected-apply", b"NO_APPLY", b"APPLY_START 1 00000000000000000000000000000001"),
            ("missing-pipe-EOF", b"PEER_CLOSED\n", b""),
            ("missing-completion", b"NO_APPLY\n", b"")):
        bad(label, raw.replace(before, after, 1))
    lines = raw.decode().splitlines()
    missing = [line for line in lines if not line.startswith("SHOW 1 ")]
    bad("queued-reply-without-show", ("\n".join(missing) + "\n").encode())
    crossed = lines[:]
    crossed[3], crossed[5] = crossed[5], crossed[3]
    bad("show-before-request", ("\n".join(crossed) + "\n").encode())
    for label, index, at, replacement in (("foreign-frame", 3, 12, (999).to_bytes(4, "little")),
            ("stale-request", 8, 88, (1).to_bytes(8, "little")),
            ("status-replay", 7, 88, (1).to_bytes(8, "little")),
            ("noncanonical-reserved", 3, 191, b"\x01"),
            ("begin-return-not-exercised", 3, 10, (2).to_bytes(2, "little")),
            ("hidden-offer", 2, 96, b"\x01"),
            ("zero-duplicated-handle", 1, 96, bytes(8)),
            ("bootstrap-reserved", 1, 20, b"\x01")):
        changed = lines[:]
        prefix, hexdata = changed[index].split(" ", 1)
        frame = bytearray.fromhex(hexdata)
        frame[at:at + len(replacement)] = replacement
        changed[index] = prefix + " " + frame.hex()
        bad(label, ("\n".join(changed) + "\n").encode())
    missing_status = lines[:4] + lines[5:]
    bad("missing-in-flight-status", ("\n".join(missing_status) + "\n").encode())
    changed = lines[:]
    status = bytearray.fromhex(changed[4].split(" ", 1)[1])
    struct.pack_into("<H", status, 160, 1)
    changed[4] = "TXQ " + status.hex()
    bad("wrong-in-flight-availability", ("\n".join(changed) + "\n").encode())
    document = dict(CLAIMS)
    flags(document)
    for key in ("full_upgrade", "return_ticket_cancel_exercised", "release_accepted", "updates_file_read_by_page"):
        bad_flags = dict(document, **{key: not document[key]})
        failures.append(rejects(lambda b=bad_flags: flags(b), "false-claim-" + key))
    pin = dict(schema=PIN_SCHEMA, slots={"C": dict(commit="1" * 40, portable_sha256="2" * 64,
               run_id=1, run_attempt=1, sequence=1)})
    pins_value(pin)
    origin = dict(schema="pianino.rust-owner.transport.artifact.v1", proof_commit="9" * 40,
        repository="fixture/parser-only", source_commit="1" * 40, run_id=1, run_attempt=1,
        workflow_path=SOURCE_WORKFLOW, source_status="completed", source_conclusion="success",
        artifact=dict(id=1, name="windows-piano-proof-1-1", source_run_id=1, source_commit="1" * 40,
                      bytes=100, sha256="a" * 64, api_digest="sha256:" + "a" * 64, expired=False))
    artifact_origin(origin, pins_value(pin), "9" * 40)
    for label, mutate in (("failed-source-run", lambda v: v.update(source_conclusion="failure")),
            ("wrong-source-attempt", lambda v: v.update(run_attempt=2)),
            ("wrong-source-workflow", lambda v: v.update(workflow_path="another.yml")),
            ("artifact-from-another-commit", lambda v: v["artifact"].update(source_commit="4" * 40)),
            ("expired-source-artifact", lambda v: v["artifact"].update(expired=True)),
            ("downloaded-artifact-digest-mismatch", lambda v: v["artifact"].update(api_digest="sha256:" + "b" * 64))):
        changed = copy.deepcopy(origin)
        mutate(changed)
        failures.append(rejects(lambda c=changed: artifact_origin(c, pins_value(pin), "9" * 40), label))
    for label, mutation in (("AB-schema-is-not-single-C", lambda p: p.update(schema="pianino.rust-setup.inputs.v1")),
            ("two-packages-not-this-proof", lambda p: p["slots"].update(B=p["slots"]["C"])),
            ("unbuilt-C-run", lambda p: p["slots"]["C"].update(run_id=0)),
            ("bool-is-not-run-id", lambda p: p["slots"]["C"].update(run_id=True))):
        changed = copy.deepcopy(pin)
        mutation(changed)
        failures.append(rejects(lambda c=changed: pins_value(c), label))
    package = SimpleNamespace(raw=b"synthetic-parser-only-package", inventory_sha256="3" * 64,
                              files={"Pianino_Studio.exe": b"MZ parser-only Studio"})
    single = pins_value(pin)
    digest_name, nonce = single["portable_sha256"], "4" * 32
    initial = {"profile.identity": b"PNPROFILE1 " + b"5" * 64 + b"\n",
        digest_name + ".0.trial": f"PNTRIAL1 {digest_name} 0 100 {nonce} Started\n".encode(),
        "launch.pending": f"PNLAUNCH2 {digest_name} {nonce} Trial\n".encode()}
    require(not state(initial, single, package)["initialized"], "parser first trial incorrectly initialized")
    initial[digest_name + ".1.trial"] = f"PNTRIAL1 {digest_name} 1 100 {nonce} Ready\n".encode()
    require(len(state(initial, single, package)["records"]) == 2, "parser Ready absent")
    initial.pop("launch.pending")
    deployment = f"PNDEPLOY1 0 Initialize 1 {'1'*40} {len(package.raw)} {digest_name} {'3'*64}\n".encode()
    initial.update({"deployment.enabled": deployment, "deployment-00000000.record": deployment})
    require(state(initial, single, package)["initialized"], "parser accepted C not initialized")
    for label, mutate in (
            ("hidden-Offer-record", lambda f: f.update({"deployment-00000001.record": deployment.replace(b"Initialize", b"Offer")})),
            ("new-unaccepted-trial", lambda f: f.update({digest_name + ".2.trial": b"extra"})),
            ("Ready-for-another-process", lambda f: f.update({digest_name + ".1.trial": f"PNTRIAL1 {digest_name} 1 999 {nonce} Ready\n".encode()})),
            ("Ready-for-another-nonce", lambda f: f.update({digest_name + ".1.trial": f"PNTRIAL1 {digest_name} 1 100 {'6'*32} Ready\n".encode()})),
            ("partial-initialization", lambda f: f.pop("deployment.enabled")),
            ("wrong-pending-kind", lambda f: f.update({"launch.pending": f"PNLAUNCH2 {digest_name} {'7'*32} Trial\n".encode()})),
            ("initialization-before-Ready", lambda f: f.pop(digest_name + ".1.trial"))):
        changed = dict(initial)
        mutate(changed)
        failures.append(rejects(lambda c=changed: state(c, single, package), label))
    helper = b"MZ parser-only Setup"
    fixture = dict(installation_root=r"C:\OwnerFixture", helper_path=r"C:\OwnerFixture\Setup.exe",
                   processes=[], process_observations=[])
    for role, pid, start, end in (("setup", 501, 10, 120), ("first_helper", 502, 20, 60),
                                ("first_studio", 503, 30, 50), ("helper", 504, 70, 110), ("studio", 505, 80, 100)):
        app = role.endswith("studio")
        image = str(PureWindowsPath(fixture["installation_root"]) / "releases" / digest_name / "Pianino_Studio.exe") if app else fixture["helper_path"]
        fixture["processes"].append(dict(role=role, pid=pid, handle_pid=pid, image_path=image,
            image_sha256=digest(package.files["Pianino_Studio.exe"] if app else helper),
            created_100ns=start, exited_100ns=end, exit_code=0))
    for index, (stage, count) in enumerate(zip(PROCESS_STAGES, (0, 0, 2, 3, 4, 6, 7, 8, 8, 8, 9))):
        samples = [dict(role=role, pid=pid, exit_code=0 if index == 10 or role == "studio" and index >= 7
                       or role == "helper" and index >= 8 else None)
                   for role, pid in (("setup", 501), ("helper", 504), ("studio", 505))]
        fixture["process_observations"].append(dict(stage=stage, native_actions=count, processes=samples))
    process_evidence(fixture, single, package, helper)
    for label, mutate in (
            ("foreign-process-handle", lambda f: f["processes"][4].update(handle_pid=999)),
            ("reused-PID", lambda f: f["processes"][4].update(pid=503, handle_pid=503)),
            ("foreign-executable-path", lambda f: f["processes"][4].update(image_path=r"C:\Elsewhere\Pianino_Studio.exe")),
            ("helper-exits-first", lambda f: f["processes"][3].update(exited_100ns=90)),
            ("owner-exits-first", lambda f: f["processes"][0].update(exited_100ns=95)),
            ("No-terminated-Studio", lambda f: f["process_observations"][4]["processes"][2].update(exit_code=0)),
            ("abnormal-exit-code", lambda f: f["processes"][4].update(exit_code=91))):
        changed = copy.deepcopy(fixture)
        mutate(changed)
        failures.append(rejects(lambda c=changed: process_evidence(c, single, package, helper), label))
    with tempfile.TemporaryDirectory(prefix="pianino-owner-reader-") as temporary:
        folder = Path(temporary)
        fixture = setup.fixture_files()
        rows = []
        for stage in PROFILE_STAGES:
            files = []
            for name, data in sorted(fixture.items()):
                relative = f"profiles/{stage}/{name}"
                path = folder / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                files.append(dict(path=name, file=relative, bytes=len(data), sha256=digest(data)))
            rows.append(dict(stage=stage, files=files))
        profile_evidence(folder, rows)
        for path_name in (setup.REVIEW_FILE, setup.UPDATES_FILE):
            changed = copy.deepcopy(rows)
            target = next(r for r in changed[-1]["files"] if r["path"] == path_name)
            target["path"] += ".renamed"
            failures.append(rejects(lambda c=changed: profile_evidence(folder, c), "missing-protected-" + path_name.rsplit("/", 1)[1]))
        changed = copy.deepcopy(rows)
        changed.pop(3)
        failures.append(rejects(lambda: profile_evidence(folder, changed), "missing-No-profile-stage"))
        for name, new_bytes in ((setup.UPDATES_FILE, b"PNUPREF1\0"),
                                (setup.REVIEW_FILE, fixture_review_changed(fixture=setup.fixture_files()[setup.REVIEW_FILE]))):
            changed = copy.deepcopy(rows)
            item = next(r for r in changed[-1]["files"] if r["path"] == name)
            alternate = "changed-" + name.rsplit("/", 1)[1]
            (folder / alternate).write_bytes(new_bytes)
            item.update(file=alternate, bytes=len(new_bytes), sha256=digest(new_bytes))
            failures.append(rejects(lambda c=changed: profile_evidence(folder, c), "changed-valid-" + name.rsplit("/", 1)[1]))
    failures.extend(search_readiness_self_test())
    exact(len(failures), len(set(failures)), "unique meaningful negative controls")
    return dict(schema="pianino.rust-owner.transport.self-test.v1", passed=True,
                negative_controls=len(failures), rejected=failures,
                native_executed=False, actual_portable_pin_created=False,
                full_upgrade=False, return_ticket_cancel_exercised=False)


def fixture_review_changed(*, fixture):
    # A self-consistent replacement with a valid footer must still fail the
    # original bytes contract, rather than only a corruption/CRC check.
    raw = bytearray(fixture)
    struct.pack_into("<Q", raw, 25, struct.unpack_from("<Q", raw, 25)[0] + 1)
    raw[-32:] = bytes.fromhex(digest(raw[:-32]))
    return bytes(raw)


def negative_controls(path, commit):
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    verify_document(path.parent, value, commit)
    cases = (
        ("upgrade-overclaim", lambda v: v.update(full_upgrade=True)),
        ("ticket-cancel-overclaim", lambda v: v.update(return_ticket_cancel_exercised=True)),
        ("wrong-C-source", lambda v: v.update(application_commit="0" * 40)),
        ("wrong-owner-hwnd", lambda v: v.update(setup_hwnd=v["setup_hwnd"] + 1)),
        ("missing-close-cancel", lambda v: v["native_actions"].pop(3)),
        ("client-still-pending", lambda v: v["panels"][1]["bridge"].update({"7": 1})),
        ("unreceived-second-show", lambda v: v["panels"][-1]["bridge"].update({"11": 1})),
        ("restart-enabled-without-offer", lambda v: v["panels"][0]["panel"]["controls"]["1007"].update(enabled=True)),
        ("hidden-profile-override", lambda v: v["panels"][0]["panel"]["values"].update({"2": 1})),
        ("new-package-materialized", lambda v: v["retained"]["package_directories"].append("f" * 64)),
        ("missing-profile-stage", lambda v: v["profile_inventories"].pop(3)),
        ("helper-before-child-exit", lambda v: v["processes"][3].update(exited_100ns=v["processes"][4]["created_100ns"] - 1)),
        ("missing-real-close-dialog", lambda v: v["dialog"]["window"].update(caption="synthetic")),
        ("wrong-settings-destination", lambda v: v["opening"]["search_values"].update({"137": 6})),
    )
    rejected = []
    for label, mutate in cases:
        changed = copy.deepcopy(value)
        mutate(changed)
        rejected.append(rejects(lambda c=changed: verify_document(path.parent, c, commit), label))
    return dict(passed=True, negative_controls=len(rejected), rejected=rejected, native_executed=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--signature-inputs", action="store_true")
    parser.add_argument("--negative-controls", action="store_true")
    parser.add_argument("--proof", type=Path)
    parser.add_argument("--pins", type=Path)
    parser.add_argument("--c-zip", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.self_test:
        result = self_test()
    elif args.signature_inputs:
        require(all((args.pins, args.c_zip, args.commit, args.output)), "single-C signature arguments missing")
        pins, package = inputs(args.pins, args.c_zip)
        result = signature_inputs(pins, package, args.commit)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(result, stream, ensure_ascii=False, indent=2, allow_nan=False)
            stream.write("\n")
    else:
        require(args.proof and args.commit, "owner readback arguments missing")
        result = verify(args.proof, args.commit)
        if args.negative_controls:
            result["negative_controls"] = negative_controls(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()


