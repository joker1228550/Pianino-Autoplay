"""Independent readback of an ordinary, unsaved-project owner return.

The selected profile and its real recovery writer are used by three ordinary
Studio processes. A real Windows unsaved-document dialog first receives Cancel,
then a separate explicit Restart receives OK. No CI application flag, private
metric, forged packet or test-only close guard is an acceptable substitute.
Two actual bridge Portable inputs are required; this reader creates no pins.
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

import rust_owner_return_receipt as returned

ROOT, common, setup, handoff, contract = (returned.ROOT, returned.common,
    returned.setup, returned.handoff, returned.contract)
require, exact, digest = common.require, common.exact, common.digest
PIN_SOURCE = returned.PIN_SOURCE  # Same two real input releases, different native route.
SCHEMA = "pianino.rust-owner.dirty.native.v1"
OPEN_ITEMS = ["owner return interruptions outside the ordinary dirty-close route"]
CLAIMS = dict(schema=SCHEMA, passed=True, synthetic_profile=True, protected_profile_files=9,
    application_ci_mode=False, ci_metrics_observed=False, physical_input=False,
    physical_audio=False, physical_midi=False, physical_game=False, inference=False,
    network_update_exercised=False, publisher_key_used=False, outer_packages_signed=False,
    production_installer=False, release_accepted=False, prepared_return_exercised=True,
    page_abandon_exercised=False, ordinary_dirty_close_cancel=True,
    actual_unsaved_project=True, new_explicit_restart=True, rollback_exercised=False,
    full_owner_acceptance=False)
ROLES = returned.ROLES[:7]
STATE_STAGES = returned.STATE_STAGES[:9] + ("final",)
PROFILE_STAGES = ("initial", "A-accepted", "B-planned", "prepared", "cancelled",
    "before-restart", "B-first-waiting", "B-first-ready", "B-accepted", "final")
STORAGE_STAGES = returned.STORAGE_STAGES[:7]
LOG_NAMES = returned.LOG_NAMES[:5]
TRACE_NAMES = returned.TRACE_NAMES[:1]
FRAME_SPECS = (("owner-dirty-plan-B.png", "B-planned", "setup"),
    ("owner-dirty-prepared.png", "prepared", "updates"),
    ("owner-dirty-cancel-dialog.png", "cancel", "dirty-dialog"),
    ("owner-dirty-retained-note.png", "retained-note", "source"),
    ("owner-dirty-confirm-dialog.png", "confirm", "dirty-dialog"),
    ("owner-dirty-B-library.png", "B-first-ready", "studio"))
TITLE = "Проверка обновления · одна партия"
GUARD_TEXT = ("Закрыть без сохранения в рабочий файл?\n\nЧтобы вернуться и сохранить изменения, "
    "нажмите «Отмена». Перед закрытием студия создаст защитную копию, включая неприменённые правки нот и дорожек.")
PROFILE = common.PROFILE
SESSION_PATH = PROFILE + "/Music/studio.pns"
VERSION_PREFIX = PROFILE + "/Versions/"
DIAGNOSTIC_PREFIX = PROFILE + "/Diagnostics/runtime/"
VERSION_NAME = re.compile(re.escape(VERSION_PREFIX) + r"pn-([0-9a-f]{16})\.pnversion")
DIAGNOSTIC_NAME = re.compile(re.escape(DIAGNOSTIC_PREFIX) + r"session-([0-9a-f]{32})-([0-9a-f]{8})-00\.pndiag")
CONTROL_IDS = (*range(1001, 1008), *range(1011, 1016), *range(201, 205))
COMBO_ITEMS = ("Загружать автоматически", "Только уведомлять", "Не проверять")


def sources():
    return tuple(dict.fromkeys((
        ".github/scripts/rust_owner_dirty_trial.py", ".github/scripts/rust_owner_dirty_receipt.py",
        ".github/scripts/test_rust_owner_dirty_trial.py",
        ".github/workflows/pianino-rust-owner-dirty.yml",
        *returned.sources(), "rust/baseline/tools/accessibility_versions_fixture.py",
        "rust/baseline/tools/diagnostic_disk.py", "rust/baseline/tools/profile_plan.py",
    )))


def flags(value):
    for name, expected in CLAIMS.items():
        require(type(value.get(name)) is type(expected), "ordinary scope type " + name)
        exact(value.get(name), expected, "ordinary scope " + name)
    exact(value.get("open_items"), OPEN_ITEMS, "explicit remaining scope")
    require("profile_files" not in value and "bridge" not in value,
            "ordinary proof cannot inherit CI profile/metric assertions")


def project(raw, *, applied=None):
    """Read only the exact two-note source and its one permitted applied edit."""
    require(type(raw) is bytes and 92 <= len(raw) <= 4096 and raw[:12] == b"PNPROJ01NOTE"
            and raw[-32:] == bytes.fromhex(digest(raw[:-32])), "bounded ordinary project envelope")
    version, name_len, size, edits = struct.unpack_from("<4I", raw, 12)
    original = (ROOT / "rust/fixtures" / common.SCORE).read_bytes()
    exact((len(original), digest(original)), (748, common.SCORE_SHA), "unchanged tiny source fixture")
    require(version == 1 and 0 < name_len <= 128 and size == len(original) and edits in (0, 1)
            and len(raw) == 92 + name_len + size + 30 * edits, "ordinary project lengths/schema")
    exact(raw[28:60], bytes.fromhex(common.SCORE_SHA), "ordinary original source identity")
    exact(raw[60:60 + name_len].decode("utf-8"), common.SCORE_SHA + ".autoplay", "actual managed source basename")
    at = 60 + name_len
    exact(raw[at:at + size], original, "ordinary project source bytes")
    if edits:
        exact(struct.unpack_from("<HIIBBQqbB", raw, at + size),
              (0, 0, 0, 0, 64, 0, 0, 0, 0), "only the first original note changes to velocity64")
    if applied is not None:
        exact(bool(edits), applied, "required applied/unchanged project state")
    return dict(sha256=digest(raw), applied=bool(edits), source_sha256=common.SCORE_SHA)


def recovery_payload(raw):
    if raw.startswith(b"PNPROJ01"):
        return dict(project(raw, applied=True), pending=False)
    require(type(raw) is bytes and 160 <= len(raw) <= 8192 and raw[:12] == b"PNPROJ09EDIT"
            and raw[-32:] == bytes.fromhex(digest(raw[:-32])), "bounded actual pending note envelope")
    schema, base_len, state_len, reserved = struct.unpack_from("<4I", raw, 12)
    require(schema == 1 and reserved == 0 and 92 <= base_len <= 4096 and state_len == 36
            and len(raw) == 124 + base_len + state_len, "pending note schema/lengths")
    base, state = raw[92:92 + base_len], raw[92 + base_len:-32]
    decoded = project(base)
    exact((raw[28:60], raw[60:92]),
          (bytes.fromhex(common.SCORE_SHA), bytes.fromhex(decoded["sha256"])), "pending note exact applied base")
    exact(struct.unpack_from("<BBBBHI", state), (1, 0, 0, 0, 0, 0), "pending first note/base layer")
    field, linked = state[10:12]
    require(field < 8 and linked == 0, "pending edit field or linked operation")
    exact(struct.unpack_from("<IBBQqbB", state, 12), (0, 0, 64, 0, 0, 0, 0), "pending velocity64 only")
    return dict(sha256=digest(raw), pending=True, base_sha256=decoded["sha256"],
                applied=decoded["applied"], source_sha256=common.SCORE_SHA)


def session(raw, *, closed=False):
    require(type(raw) is bytes and len(raw) in (113, 161) and raw[:8] == b"PNSTUD01"
            and raw[-32:] == bytes.fromhex(digest(raw[:-32])), "bounded ordinary session envelope")
    flags = raw[8]
    require(flags in (6, 7) and len(raw) == (161 if flags == 7 else 113), "exact recovery/link/cue fields")
    if closed:
        exact(flags, 7, "accepted Close must save the actual opened cue")
    at = 9
    if flags == 7:
        exact((struct.unpack_from("<Q", raw, at)[0], raw[at + 8:at + 40], struct.unpack_from("<Q", raw, at + 40)[0]),
              (1, bytes.fromhex(common.SCORE_SHA), 0), "actual idle source/cue binding")
        at += 48
    pin = raw[at:at + 32].hex(); at += 32
    exact((struct.unpack_from("<Q", raw, at)[0], raw[at + 8:at + 40]),
          (1, bytes.fromhex(common.SCORE_SHA)), "actual original Library link")
    return dict(pin=pin, opened=flags == 7, link=1, frame=0)


def version(name, raw):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from accessibility_versions_fixture import decode_version
    match = VERSION_NAME.fullmatch(name)
    require(match is not None and 96 <= len(raw) <= 16384, "bounded native version path")
    value = decode_version(raw)
    exact(value["serial"], int(match[1], 16), "recovery filename serial")
    require(value["serial"] > 0 and value["timestamp_ms"] > 0 and value["reason"] in (1, 3), "actual idle/Close version only")
    exact(value["title"], TITLE, "actual selected Library title")
    decoded = recovery_payload(value["payload"])
    if value["reason"] == 3:
        require(decoded["pending"] is False and decoded["applied"] is True, "Close did not protect the applied edit")
    return dict(serial=value["serial"], reason=value["reason"], digest=value["digest"], **decoded)


def diagnostic(name, raw, commit, pid, *, completed):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from diagnostic_disk import records
    match = DIAGNOSTIC_NAME.fullmatch(name)
    require(match is not None and int(match[1], 16) > 0 and int(match[2], 16) == pid
            and 73 <= len(raw) <= 73 + 256 * 70, "bounded diagnostic belongs to the exact retained Studio")
    exact(raw[8:28].hex(), commit, "ordinary diagnostic actual source commit")
    exact(raw[28:33], bytes((3, 18, 7, 1, 1)), "ordinary Windows diagnostic schema")
    require(struct.unpack_from("<Q", raw, 33)[0] > 0, "diagnostic start time absent")
    events, tail = records(raw)
    require(not completed or (not tail and len(events) >= 2 and events[-1][0] == 3), "ordinary diagnostic did not close normally")
    for i, (kind, phase, dpi) in enumerate(events):
        frame = raw[73 + i * 70:143 + i * 70]
        expected = 1 if i == 0 else 3 if kind == 3 and i == len(events) - 1 and not tail else 2
        exact(kind, expected, "ordinary diagnostic startup/state/normal close sequence")
        require(phase == 0 and frame[18] == 0 and dpi in (0, 96) and frame[21] == 0
                and struct.unpack_from("<I", frame, 22)[0] == 0 and frame[26] <= 100 and frame[27] == 0
                and (frame[28], struct.unpack_from("<H", frame, 29)[0]) in ((0, 0), (255, 65535))
                and struct.unpack_from("<H", frame, 31)[0] & ~3 == 0
                and (frame[33] == 0 or 25 <= frame[33] <= 200) and struct.unpack_from("<I", frame, 34)[0] == 0,
                "ordinary run opened audio/Game/queue, used CI backend, or lost diagnostic events")
    return dict(events=len(events), completed=bool(events and events[-1][0] == 3 and not tail), trailing_bytes=tail)


def extras_kind(name):
    if name == SESSION_PATH: return "session"
    if VERSION_NAME.fullmatch(name): return "version"
    if DIAGNOSTIC_NAME.fullmatch(name): return "diagnostic"
    raise ValueError("unlisted ordinary profile file: " + name)


def profile_evidence(folder, rows, pins, processes):
    exact([r["stage"] for r in rows], list(PROFILE_STAGES), "ordinary protected profile checkpoints")
    original, prior, final_versions, final_session = setup.fixture_files(), {}, {}, None
    exact(len(original), 9, "nine original protected files")
    by_pid = {processes[role]["pid"]: ("B" if role == "update_studio" else "A", role)
              for role in ("first_studio", "studio", "update_studio")}
    for index, row in enumerate(rows):
        exact([r["path"] for r in row["files"]], sorted(original), "original profile inventory")
        exact({r["path"]: common.load_file(folder, r, 65536) for r in row["files"]}, original, "protected file changed " + row["stage"])
        extra = {r["path"]: common.load_file(folder, r, 65536) for r in row["extras"]}
        exact([r["path"] for r in row["extras"]], sorted(extra), "canonical additional profile inventory")
        require(len(extra) == len(row["extras"]) and len(extra) <= 10 and sum(map(len, extra.values())) <= 131072,
                "ordinary extra inventory bounds")
        versions, diagnostics, pointer = {}, [], None
        for name, raw in extra.items():
            kind = extras_kind(name)
            if kind == "version":
                decoded = version(name, raw); versions[decoded["digest"]] = decoded
                if name in prior: exact(raw, prior[name], "immutable version changed")
            elif kind == "session":
                pointer = session(raw, closed=index >= 6)
            else:
                pid = int(DIAGNOSTIC_NAME.fullmatch(name)[2], 16)
                require(pid in by_pid, "diagnostic from an unretained process")
                slot, role = by_pid[pid]
                completed = role == "first_studio" or index >= (6 if role == "studio" else 8)
                diagnostic(name, raw, pins[slot]["commit"], pid, completed=completed)
                diagnostics.append(pid)
                if name in prior: require(raw.startswith(prior[name]), "ordinary journal truncated or rewritten")
        expected_pids = [] if index == 0 else [processes["first_studio"]["pid"]]
        if index >= 3: expected_pids.append(processes["studio"]["pid"])
        if index >= 6: expected_pids.append(processes["update_studio"]["pid"])
        exact(sorted(diagnostics), sorted(expected_pids), "one actual diagnostic per ordinary process")
        if index < 3:
            require(pointer is None and not versions, "Home/Library unexpectedly wrote a project")
        else:
            require(pointer is not None and pointer["pin"] in versions and not versions[pointer["pin"]]["pending"],
                    "session does not point to the exact applied velocity64 project")
            require(1 <= sum(VERSION_NAME.fullmatch(n) is not None for n in extra) <= 6, "bounded actual idle/Close snapshots")
        if index >= 6:
            require(any(v["reason"] == 3 for v in versions.values()), "accepted Close protection missing")
        for name in prior:
            require(name in extra, "ordinary durable extra disappeared")
        if index >= 7:
            for name, raw in extra.items():
                if extras_kind(name) != "diagnostic": exact(raw, prior.get(name), "new B changed protected recovery data")
        prior, final_versions, final_session = extra, versions, pointer
    return dict(files=9 + len(prior), versions=sum(VERSION_NAME.fullmatch(n) is not None for n in prior),
                diagnostics=3, session_pin=final_session["pin"], applied_sha256=final_session["pin"])


def process_evidence(value, pins, packages, helper):
    exact([r["role"] for r in value["processes"]], list(ROLES), "seven retained ordinary processes")
    rows = {r["role"]: r for r in value["processes"]}
    require(len({common.pid(r["pid"]) for r in rows.values()}) == 7, "owned PID reused")
    for role, row in rows.items():
        exact((row["handle_pid"], row["exit_code"]), (row["pid"], 0), "same retained handle/normal exit")
        start, end = row["created_100ns"], row["exited_100ns"]
        require(type(start) is int and type(end) is int and 0 < start <= end < 2**64, "actual process times")
        application, slot = role.endswith("studio"), "B" if role == "update_studio" else "A"
        raw = packages[slot].files["Pianino_Studio.exe"] if application else helper
        path = (PureWindowsPath(value["installation_root"]) / "releases" / pins[slot]["portable_sha256"] /
                "Pianino_Studio.exe") if application else value["helper_path"]
        exact(row["image_sha256"], digest(raw), "owned image bytes")
        exact(handoff.windows_path(row["image_path"]), handoff.windows_path(str(path)), "actual owned executable path")
    owner = rows["setup"]
    for helper_role, role in (("first_helper", "first_studio"), ("helper", "studio"), ("update_helper", "update_studio")):
        child, app = rows[helper_role], rows[role]
        require(owner["created_100ns"] <= child["created_100ns"] <= app["created_100ns"] <= app["exited_100ns"]
                <= child["exited_100ns"] <= owner["exited_100ns"], "actual normal owned completion ordering")
    require(rows["first_helper"]["exited_100ns"] <= rows["helper"]["created_100ns"]
            and rows["helper"]["exited_100ns"] <= rows["update_helper"]["created_100ns"], "new launch overlapped its old helper")
    return rows


def state_evidence(folder, value, pins, packages, processes):
    exact([r["stage"] for r in value["states"]], list(STATE_STAGES), "ordinary durable state coverage")
    raw, replay, pending = {}, {}, {}
    for index, row in enumerate(value["states"]):
        files = {r["path"]: common.load_file(folder, r, 1024) for r in row["files"]}
        exact([r["path"] for r in row["files"]], sorted(files), "canonical state file inventory")
        require(len(files) == len(row["files"]), "duplicate durable state")
        label = row["stage"]; item = setup.replay(files, pins, packages)
        raw[label], replay[label] = files, item
        counts = (1, 0) if index == 0 else (2, 0) if index < 6 else (2, 1) if index == 6 else (2, 2)
        exact(tuple(len(item["trials"][s]) for s in "AB"), counts, "only actual startup trials")
        events = [] if index < 2 else [("Initialize", "A")]
        if index >= 6: events.append(("Offer", "B"))
        if index >= 7: events.append(("Activate", "B"))
        active = None if index < 2 else "A" if index < 7 else "B"
        exact((item["active"], item["pending"], item["events"], item["floor"]),
              (active, "B" if index == 6 else None, events,
               0 if index < 2 else pins["A" if index < 6 else "B"]["sequence"]), "durable selection " + label)
        if index in (0, 1, 4, 5, 6, 7):
            slot, kind = ("B", "Trial") if index >= 6 else ("A", "Accepted") if index >= 4 else ("A", "Trial")
            match = re.fullmatch(rb"PNLAUNCH2 ([0-9a-f]{64}) ([0-9a-f]{32}) (Trial|Accepted)\n", files.get("launch.pending", b""))
            require(match is not None and int(match[2], 16) > 0, "actual live launch intent")
            exact((match[1].decode(), match[3].decode()), (pins[slot]["portable_sha256"], kind), "exact current launch")
            pending[label] = match[2].decode()
            if kind == "Trial": exact(pending[label], item["trials"][slot][0][2], "startup journal nonce")
        else:
            require("launch.pending" not in files, "completed launch intent not cleared")
    exact(raw["B-planned"], raw["A-accepted"], "planning cannot apply B")
    exact(raw["A-return-cancelled"], raw["A-owned-waiting"], "Cancel changed launch or deployment")
    exact({k: v for k, v in raw["A-owned-waiting"].items() if k != "launch.pending"}, raw["A-accepted"], "launch changes only intent")
    exact(pending["A-first-waiting"], pending["A-first-ready"], "same first A launch")
    exact(pending["B-first-waiting"], pending["B-first-ready"], "same first B launch")
    require(len({pending[k] for k in ("A-first-waiting", "A-owned-waiting", "B-first-waiting")}) == 3, "fresh real launch nonces")
    exact(raw["B-accepted"], raw["final"], "closing Setup cannot change deployment")
    exact(replay["final"]["previous"], "A", "B retains A without silently rolling back")
    for label, files in raw.items():
        for name, data in files.items():
            if name != "launch.pending": exact(data, raw["final"].get(name), "immutable ledger prefix " + label)
    for slot, role in (("A", "first_studio"), ("B", "update_studio")):
        exact([(r[0], r[1], r[3]) for r in replay["final"]["trials"][slot]],
              [(0, processes[role]["pid"], "Started"), (1, processes[role]["pid"], "Ready")], "actual ordinary Ready PID")
    return raw, replay


def command_evidence(folder, value, pins, processes, states):
    rows = value["retained"]["logs"]
    exact([r["path"] for r in rows], list(LOG_NAMES), "five exact commands; no cancelled-ticket apply")
    logs = {r["path"]: common.load_file(folder, r, 16384) for r in rows}
    verified = {s: f"VERIFIED {p['sequence']} {p['commit']} {p['portable_sha256']}" for s, p in pins.items()}
    a, b = (pins[s]["portable_sha256"] for s in "AB"); sa, sb = (pins[s]["sequence"] for s in "AB")
    exact(set(value["ready"]), {"A", "B"}, "two real ordinary Library acknowledgements")
    for slot, mode, helper, role, stage in (("A", "first", "first_helper", "first_studio", "A-first-waiting"),
            ("B", "install-first", "update_helper", "update_studio", "B-first-waiting")):
        ready = common.load_file(folder, value["ready"][slot], 160)
        common.ready_frame(ready, pins[slot]["portable_sha256"], processes[role]["pid"], states[stage]["launch.pending"].split()[2].decode())
        wanted = [f"PNSETUP-COMMAND1 {mode} {processes[helper]['pid']}", verified[slot],
                  f"STARTED {processes[role]['pid']}", ready.decode().rstrip("\n"), "ACCEPTED", "EXIT 0"]
        exact(logs["00000000-" + mode + ".log"], ("\n".join(wanted) + "\n").encode(), "real first start " + slot)
    wanted = [f"PNSETUP-COMMAND1 launch-installed {processes['helper']['pid']}", verified["A"],
              f"INSTALLED {a} {sa} {sa} - -", f"STARTED {processes['studio']['pid']}", "EXIT 0"]
    exact(logs["00000000-launch-installed.log"], ("\n".join(wanted) + "\n").encode(), "ordinary installed launch")
    for mode, tail in (("install-init", [verified["A"], "INITIALIZATION READY " + a, f"INSTALLED {a} {sa} {sa} - -"]),
                       ("offer-installed", [verified["A"], verified["B"], f"INSTALLED {a} {sa} {sb} - {b}"])):
        raw = logs["00000000-" + mode + ".log"]
        lines = raw.decode("ascii").splitlines()
        require(raw.endswith(b"\n") and b"\r" not in raw and lines
                and re.fullmatch(r"PNSETUP-COMMAND1 " + mode + r" [1-9][0-9]*", lines[0]), "actual bounded command header")
        exact(lines[1:], tail, "actual init/offer command")


def guard(value, pid, owner):
    window = value["window"]
    exact((window["pid"], window["class"], window["caption"], window["visible"], window["iconic"], window["enabled"]),
          (pid, "#32770", "Pianino Studio", True, False, True), "real ordinary unsaved-project dialog")
    handoff.hwnd(window["hwnd"])
    exact((value["owner_hwnd"], value["main_enabled"], value["default_id"], value["dpi"]),
          (owner, False, 2, 96), "same modal owner with Cancel as the actual default")
    require(window["hwnd"] != owner, "confirmation is not a distinct native dialog")
    exact(value["text"].replace("\r\n", "\n"), GUARD_TEXT, "actual document guard, not Updates draft or recovery failure")
    width, height = value["client"]
    require(type(width) is int and type(height) is int and 200 <= width <= 1920 and 100 <= height <= 1080,
            "bounded real guard geometry")
    exact([r["id"] for r in value["buttons"]], [1, 2], "actual OK/Cancel controls")
    for row in value["buttons"]:
        exact((row["pid"], row["class"].lower(), row["visible"], row["enabled"]), (pid, "button", True, True), "owned dialog button")
        handoff.hwnd(row["hwnd"])
        require(row["hwnd"] not in (window["hwnd"], owner), "button handle aliases its owner")
        label = row["text"].replace("&", "").strip().casefold()
        require(label in (("ok", "ок") if row["id"] == 1 else ("cancel", "отмена")), "native ordinary dialog button text")
        left, top, right, bottom = row["rect"]
        require(0 <= left < right <= width and 0 <= top < bottom <= height, "guard button outside captured client")
    require(value["buttons"][0]["hwnd"] != value["buttons"][1]["hwnd"], "duplicate actual dialog child")
    return window["hwnd"]


def guard_capture(value, observed, pid, owner):
    exact(value["paint"], dict(api="RedrawWindow", flags=0x0185, succeeded=True,
          owner_ack_message=0, owner_ack_result=0), "synchronous owned modal/children repaint")
    require(value["print_succeeded"] is True, "actual modal PrintWindow did not succeed")
    exact(value["capture_flags"], 0, "native modal full-window WM_PRINT capture")
    crop = value["client_crop"]
    exact(set(crop), {"window", "offset", "client", "api"}, "actual modal crop fields")
    exact(crop["api"], "GetWindowRect+ClientToScreen", "actual modal crop origin")
    exact(crop["client"], observed["client"], "actual modal crop client")
    for key in ("window", "offset", "client"):
        require(isinstance(crop[key], list) and len(crop[key]) == 2
                and all(type(n) is int for n in crop[key]), "modal integer crop geometry")
    width, height = crop["window"]
    x, y = crop["offset"]
    client_width, client_height = crop["client"]
    require(0 < width <= 2048 and 0 < height <= 1200
            and 0 <= x <= width - client_width and 0 <= y <= height - client_height,
            "modal crop exceeds the real full window")
    guard(value["guard_after"], pid, owner)
    exact(value["guard_after"], observed, "modal owner, controls or geometry changed during capture")


def panel(value, pid, owner):
    exact((value["pid"], value["owner_hwnd"], value["class"], value["caption"], value["visible"], value["client"], value["dpi"]),
          (pid, owner, handoff.PANEL_CLASS, "Pianino Studio · Обновления", True, [720, 568], 96), "actual ordinary owned Updates page")
    handoff.hwnd(value["hwnd"])
    require("values" not in value, "ordinary page cannot report private CI metrics")
    exact(value["child_inventory"], sorted(CONTROL_IDS), "actual native page child inventory")
    exact(set(value["controls"]), {str(i) for i in CONTROL_IDS}, "native controls only")
    exact((value["combo_items"], value["combo_selection"]), (list(COMBO_ITEMS), 2), "actual saved ordinary Off preference")
    labels = {1011: "Сохранённый режим: Не проверять",
        1012: "Не проверять в фоне. Ручная проверка остаётся доступна.",
        1013: "Канал обновлений не настроен.\nПроверка и загрузка из сети сейчас недоступны.",
        # This is the actual managed A (69d6383) application's literal. The
        # proof/helper source and B may already contain the corrected explicit
        # Restart wording. This route never opens B's Updates page, and the
        # receipt requires a fresh explicit Restart regardless of A's old copy.
        1014: "Мастер подготовил проверенное обновление. Оно будет применено после закрытия Studio.",
        1015: "Выберите режим и нажмите «Применить». «Отмена» закрывает окно без записи."}
    handles = set()
    for ident in CONTROL_IDS:
        row = value["controls"][str(ident)]
        require(row["hwnd"] not in handles and row["hwnd"] != value["hwnd"], "distinct native page children")
        handles.add(handoff.hwnd(row["hwnd"]))
        exact((row["pid"], row["visible"]), (pid, True), "actual native child owner/visibility")
        expected_class = "combobox" if ident == 1001 else "button" if 1002 <= ident <= 1007 else "static"
        exact(row["class"].lower(), expected_class, "native page child class")
        if 1001 <= ident <= 1007:
            exact(row["enabled"], ident not in (1003, 1006), "ordinary idle available owner actions")
        left, top, right, bottom = row["rect"]
        require(0 <= left < right <= 720 and 0 <= top < bottom <= 568, "native page child client bounds")
        if ident in labels: exact(row["text"].replace("\r\n", "\n"), labels[ident], "actual ordinary page text")
    return value["hwnd"]


def ui_evidence(value, processes):
    pid, owner = processes["studio"]["pid"], value["studio_hwnd"]
    exact([r["stage"] for r in value["panels"]], ["prepared", "cancelled"], "two separate ordinary Updates openings")
    pages = [panel(r["panel"], pid, owner) for r in value["panels"]]
    exact([r["native_actions"] for r in value["panels"]], [0, 2], "new explicit action follows acknowledged Cancel")
    exact([r["stage"] for r in value["guards"]], ["cancel", "confirm"], "two actual unsaved-document guards")
    dialogs = [guard(r, pid, owner) for r in value["guards"]]
    exact([r["native_actions"] for r in value["guards"]], [1, 3], "guard follows its own explicit Restart")
    exact(value["cancel_result"], dict(studio_pid=pid, studio_hwnd=owner, main_enabled=True,
        dialog_destroyed=True, updates_destroyed=True, studio_exit=None, helper_exit=None, owner_exit=None,
        native_actions=2), "Cancel keeps the same actual application/helper/owner alive")
    actions = value["native_actions"]
    wanted = (("restart-cancel", pages[0], 1007), ("dirty-cancel", dialogs[0], 2),
              ("restart-confirm", pages[1], 1007), ("dirty-confirm", dialogs[1], 1))
    exact(len(actions), 4, "four native choices only")
    for index, (row, (label, hwnd, control)) in enumerate(zip(actions, wanted), 1):
        exact({k: row[k] for k in ("ordinal", "label", "pid", "hwnd", "message", "control_id", "enabled", "physical")},
              dict(ordinal=index, label=label, pid=pid, hwnd=hwnd, message="BM_CLICK", control_id=control,
                   enabled=True, physical=False), "actual native ordinary action")
        controls = value["panels"][0 if index == 1 else 1]["panel"]["controls"] if index in (1, 3) else None
        target = controls[str(control)]["hwnd"] if controls else next(r["hwnd"] for r in value["guards"][0 if index == 2 else 1]["buttons"] if r["id"] == control)
        exact(row["control_hwnd"], target, "action used the actually observed native child")
    expected = (("accept-A", 203, "Подтверждение плана"), ("launch-prepared-A", 204, None), ("close-setup", 208, None))
    exact(len(value["setup_actions"]), 3, "only explicit acceptance/launch/close Setup actions")
    for row, (stage, control, title) in zip(value["setup_actions"], expected):
        exact((row["stage"], row["pid"], row["hwnd"], row["control_id"], row["enabled"], row["physical"]),
              (stage, processes["setup"]["pid"], value["setup_hwnd"], control, True, False), "actual Setup choice")
        if title is not None:
            confirmation = row["confirmation"]
            exact((confirmation["window"]["caption"], confirmation["owner_hwnd"], confirmation["choice"]),
                  (title, value["setup_hwnd"], 6), "real initial explicit Plan confirmation")
            setup.setup_geometry(confirmation["geometry"], True)
        else:
            require("confirmation" not in row, "unexpected Setup confirmation")
    return pages, dialogs


# A fixed action/read grammar makes absence of Save, playback, injected messages
# and action retries reviewable. Only read snapshots may be repeated up to20.
UI_SEQUENCE = (
    ("bind-first", "bind", "first_studio"), ("first-home", "snapshot", "home"),
    ("first-music", "invoke", "home.music"), ("first-library", "snapshot", "library"),
    ("bind-managed", "bind", "studio"), ("managed-home", "snapshot", "home"),
    ("managed-music", "invoke", "home.music"), ("managed-library", "snapshot", "library"),
    ("choose-song", "select", "library.song.1"), ("open-song", "invoke", "library.song.1"),
    ("loaded-studio", "snapshot", "studio"), ("edit-source", "invoke", "studio.source"),
    ("source-before", "snapshot", "source"), ("choose-note", "select", "source.note.0.0"),
    ("edit-note", "invoke", "source.action.edit"), ("velocity-before", "snapshot", "velocity81"),
    ("change-velocity", "range", "source.field.velocity"), ("velocity-draft", "snapshot", "velocity64"),
    ("apply-note", "invoke", "source.action.apply"), ("applied-source", "snapshot", "source"),
    ("leave-source", "invoke", "source.action.back"), ("dirty-studio", "snapshot", "studio"),
    ("first-controls", "invoke", "studio.controls"), ("first-controls-ready", "snapshot", "controls"),
    ("first-find", "invoke", "controls.find"), ("first-find-ready", "snapshot", "search-edit"),
    ("first-query", "set-value", "controls.find"), ("first-search", "snapshot", "search"),
    ("first-open", "invoke", "controls.open-updates"),
    ("cancelled-controls", "invoke", "controls.cancel"), ("cancelled-studio", "snapshot", "studio"),
    ("retained-source", "invoke", "studio.source"), ("retained-source-ready", "snapshot", "source"),
    ("retained-choose-note", "select", "source.note.0.0"), ("retained-edit", "invoke", "source.action.edit"),
    ("retained-velocity", "snapshot", "retained-velocity64"), ("retained-cancel-draft", "invoke", "source.action.back"),
    ("retained-notes", "snapshot", "source"), ("retained-leave-source", "invoke", "source.action.back"),
    ("retained-studio", "snapshot", "studio"), ("second-controls", "invoke", "studio.controls"),
    ("second-controls-ready", "snapshot", "controls"), ("second-find", "invoke", "controls.find"),
    ("second-find-ready", "snapshot", "search-edit"), ("second-query", "set-value", "controls.find"),
    ("second-search", "snapshot", "search"), ("second-open", "invoke", "controls.open-updates"),
    ("bind-update", "bind", "update_studio"), ("update-home", "snapshot", "home"),
    ("update-music", "invoke", "home.music"), ("update-library", "snapshot", "library"),
    ("client_quit", "quit", None),
)


def view_matches(nodes, kind):
    """The same observable UI contract is checked independently at readback."""
    def active(ident, pattern=10000):
        row = nodes.get(ident, {})
        return row.get("enabled") is True and row.get("offscreen") is False and pattern in row.get("patterns", [])
    if kind == "home":
        return active("home.music") and "studio.play" not in nodes
    if kind == "library":
        ids = sorted(n for n in nodes if n.startswith("library.song."))
        return ids == ["library.song.1"] and nodes[ids[0]].get("name") == TITLE and active(ids[0]) \
            and nodes[ids[0]].get("selected") is True and nodes.get("library.list", {}).get("selection") == ids
    if kind == "studio":
        return active("studio.source") and active("studio.controls") and active("studio.play") \
            and nodes.get("studio.pause", {}).get("enabled") is False and "source.notes" not in nodes
    if kind == "source":
        return sorted(n for n in nodes if n.startswith("source.note.")) == ["source.note.0.0", "source.note.0.1"] \
            and nodes.get("source.notes", {}).get("selection") == ["source.note.0.0"] \
            and active("source.action.edit") and "source.field.velocity" not in nodes
    if kind == "retained-velocity64":
        return view_matches(nodes, "velocity64") and nodes.get("source.field.strength", {}).get("focused") is True
    if kind in ("velocity81", "velocity64"):
        row = nodes.get("source.field.velocity", {})
        return active("source.field.velocity", 10003) and row.get("range", [])[:3] == [int(kind[8:]), 1, 127] \
            and row.get("range_readonly") is False and active("source.action.apply")
    if kind in ("controls", "search-edit"):
        return returned.search_control_ready(nodes, kind == "search-edit")
    if kind == "search":
        return nodes.get("controls.find", {}).get("value") == "обновления" \
            and nodes.get("controls.open-updates", {}).get("name") == "Обновления" and active("controls.open-updates")
    raise ValueError("unknown ordinary observed view")


def accessibility(folder, value, processes):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from accessibility_receipt import tree
    from midi_output_receipt import snapshot_attempts
    report = value["accessibility"]
    raw = common.load_file(folder, report["transcript"], 16 << 20)
    lines = raw.splitlines(keepends=True); replies = [common.parse_json(line) for line in lines]
    commands = report["commands"]
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    exact((report["client"], report["client_exit"], replies[0]), (ready, 0, ready), "actual UIA MTA provider client")
    require(len(UI_SEQUENCE) <= len(commands) <= 256 and len(lines) == len(commands) + 1, "bounded ordinary UI transcript")
    for index, (command, reply) in enumerate(zip(commands, replies[1:]), 1):
        exact((command["ordinal"], command["response_bytes"], command["response_sha256"]),
              (index, len(lines[index]), digest(lines[index])), "actual UIA response byte identity")
    transient = snapshot_attempts(commands, replies[1:])
    cursor, role, snapshots, actions = 0, None, {}, {}
    for label, op, target in UI_SEQUENCE:
        if op == "snapshot":
            indices = []
            while cursor < len(commands) and commands[cursor]["request"].get("op") == "snapshot":
                command, reply = commands[cursor], replies[cursor + 1]
                exact(command["label"], label + "_snapshot_" + str(len(indices)), "exact bounded read group")
                indices.append(cursor + 1); cursor += 1
            require(indices and replies[indices[-1]].get("ok") is True, "ordinary read never completed")
            nodes = tree(replies[indices[-1]]["result"], processes[role]["pid"])
            require(view_matches(nodes, target), "actual ordinary view differs: " + label)
            snapshots[label] = dict(command=indices[-1], role=role)
            continue
        require(cursor < len(commands), "missing ordinary action")
        command, reply = commands[cursor], replies[cursor + 1]
        exact(command["label"], label, "ordinary UI action sequence")
        if op == "bind":
            role = target
            wanted = dict(op=op, hwnd=value["application_hwnds"][role], pid=processes[role]["pid"])
        elif op == "quit":
            wanted = dict(op=op)
        else:
            wanted = dict(op=op, id=target, text="обновления" if op == "set-value" else "", number=64 if op == "range" else 0)
        exact(command["request"], wanted, "only actual document/settings actions; no playback/Save/test hooks")
        require(reply.get("ok") is True, "ordinary action failed/retried")
        if op == "bind":
            exact((reply["result"]["process_id"], reply["result"]["automation_id"]),
                  (processes[role]["pid"], "pianino.studio"), "same actual Studio provider")
        else: exact(reply.get("result"), True, "ordinary UI action result")
        actions[label] = cursor + 1; cursor += 1
    exact(cursor, len(commands), "unlisted ordinary action/read")
    exact(set(value["application_hwnds"]), {"first_studio", "studio", "update_studio"}, "three ordinary windows only")
    for hwnd in value["application_hwnds"].values(): handoff.hwnd(hwnd)
    exact(value["application_hwnds"]["studio"], value["studio_hwnd"], "same dirty document owner")
    exact(value["openings"], [dict(panel_hwnd=p["panel"]["hwnd"], query_command=snapshots[g + "-search"]["command"],
        invoke_command=actions[g + "-open"]) for g, p in zip(("first", "second"), value["panels"])], "fresh actual Updates providers")
    expected = (("first-home", "A", "first_studio"), ("first-library", "A", "first_studio"),
                ("managed-home", "A", "studio"), ("update-home", "B", "update_studio"), ("update-library", "B", "update_studio"))
    exact(value["application_observations"], [dict(step=label, slot=slot, pid=processes[role]["pid"],
        hwnd=value["application_hwnds"][role], client=[960, 600], uia_command=snapshots[label]["command"],
        instrumented=False) for label, slot, role in expected], "ordinary readiness through actual UIA, not CI metrics")
    exact(value["retained_note_command"], snapshots["retained-velocity"]["command"], "post-Cancel actual velocity64 readback")
    return transient


def live_processes(value, processes):
    stages = (("prepared", 0, 5, {"setup", "helper", "studio"}),
        ("cancelled", 2, 5, {"setup", "helper", "studio"}),
        ("before-restart", 2, 5, {"setup", "helper", "studio"}),
        ("A-exited", 4, 5, {"setup"}), ("B-live", 4, 7, {"setup", "update_helper", "update_studio"}),
        ("B-exited", 4, 7, {"setup"}), ("final", 4, 7, set()))
    exact(len(value["process_observations"]), len(stages), "actual lifecycle checkpoints")
    for row, (stage, actions, count, alive) in zip(value["process_observations"], stages):
        exact(row, dict(stage=stage, native_actions=actions, processes=[dict(role=role, pid=processes[role]["pid"],
            exit_code=None if role in alive else 0) for role in ROLES[:count]]), "retained actual lifecycle " + stage)


def source_pixels(rgb, width, height):
    """Independently check the fixed Source editor scene, never Home's fill."""
    require((width, height) == (960, 600) and len(rgb) == width * height * 3,
            "ordinary Source editor raster geometry")
    colors = Counter(zip(rgb[::3], rgb[1::3], rgb[2::3]))
    palette = {name: colors[color] for name, color in (
        ("background", (8, 9, 20)), ("surface", (20, 22, 43)),
        ("border", (43, 48, 75)), ("cyan", (68, 255, 223)))}
    require(len(colors) >= 16 and palette["background"] > 1000
            and palette["border"] > 30 and palette["cyan"] > 20,
            "ordinary Source editor lost its shared Neon palette")
    # The actual post-Cancel UIA snapshot must focus field0. Its selected
    # rounded rectangle has a flat cyan-tinted fill over gradient panels.
    selected = 0
    for y in range(213, 267):
        scan = rgb[(y * width + 41) * 3:(y * width + 469) * 3]
        selected += sum(color == (25, 47, 63) for color in zip(scan[::3], scan[1::3], scan[2::3]))
    require(selected > (428 * 54) // 2, "ordinary Source editor selected field is missing or displaced")
    return dict(colors=len(colors), palette=palette,
                scene_region=dict(rect=[41, 213, 469, 267], rgb=[25, 47, 63], pixels=selected))


def captures(folder, value, processes):
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from browser_receipt import png_pixels
    exact([(r["file"], r["stage"], r["surface"]) for r in value["captures"]], list(FRAME_SPECS), "six actual ordinary surfaces")
    for row in value["captures"]:
        raw = common.load_file(folder, row, 8 << 20)
        exact(row["capture"], "PrintWindow-owned-client", "actual owned raster API")
        if row["surface"] == "setup":
            geometry = row["geometry"]; setup.setup_geometry(geometry)
            exact((row["pid"], row["hwnd"], geometry["pid"], geometry["hwnd"]),
                  (processes["setup"]["pid"], value["setup_hwnd"], processes["setup"]["pid"], value["setup_hwnd"]), "actual Plan raster owner")
            pixels, rgb = setup.native_png(raw, *geometry["client"], pixels=True)
            exact({k: row[k] for k in pixels}, pixels, "actual Setup raster")
            setup.neon_controls(rgb, *geometry["client"], geometry)
            continue
        role = "update_studio" if row["surface"] == "studio" else "studio"
        exact(row["pid"], processes[role]["pid"], "captured actual Studio process")
        if row["surface"] == "dirty-dialog":
            observed = next(g for g in value["guards"] if g["stage"] == row["stage"])
            exact((row["hwnd"], [row["width"], row["height"]]), (observed["window"]["hwnd"], observed["client"]), "real modal raster geometry")
            exact((row["theme"], row["capture_flags"]), ("native-system-dialog", 0), "actual system dialog capture")
            guard_capture(row, observed, processes[role]["pid"], value["studio_hwnd"])
        else:
            size = [720, 568] if row["surface"] == "updates" else [960, 600]
            hwnd = value["panels"][0]["panel"]["hwnd"] if row["surface"] == "updates" else value["application_hwnds"][role]
            exact((row["hwnd"], [row["width"], row["height"]], row["theme"]), (hwnd, size, "neon"), "ordinary native raster geometry")
            require(row["capture_flags"] in (1, 3), "actual PrintWindow flag")
        _, _, rgb = png_pixels(raw, (row["width"], row["height"]))
        colors = Counter(zip(rgb[::3], rgb[1::3], rgb[2::3]))
        exact(row["colors"], len(colors), "actual raster color count")
        require(len(colors) >= 8 and colors.most_common(1)[0][1] < row["width"] * row["height"] * .99, "blank actual ordinary raster")
        if row["surface"] == "studio":
            exact(row["scene"], "library-selected-one", "B actual Library scene")
            pixels = common.png(raw, 960, 600, "library-selected-one")
            exact({k: row[k] for k in pixels}, pixels, "independent B Library raster")
        elif row["surface"] == "source":
            exact(row["scene"], "source-note-editor", "actual retained Source editor scene")
            exact(row["uia_command"], value["retained_note_command"], "Source frame bound to post-Cancel velocity64 read")
            pixels = source_pixels(rgb, row["width"], row["height"])
            exact({k: row[k] for k in pixels}, pixels, "independent retained Source editor raster")
        elif row["surface"] != "dirty-dialog":
            require(colors[(8, 9, 20)] > 1000 and colors[(20, 22, 43)] > 1000 and colors[(68, 255, 223)] > 20,
                    "actual ordinary Neon application raster missing")


def verify_document(folder, value, commit):
    flags(value)
    exact(value["proof_commit"], common.identity(commit, 40), "ordinary proof source identity")
    exact(value.get("cleanup_errors"), [], "owned cleanup failed")
    pin_document = common.parse_json(common.load_file(folder, value["pins"], 8192))
    pins = returned.pins_value(pin_document)
    exact(value["application_commits"], {s: p["commit"] for s, p in pins.items()}, "two real original application commits")
    exact(set(value["inputs"]), {"A", "B"}, "two original Portable inputs")
    packages = {s: contract.inspect_portable(common.load_file(folder, value["inputs"][s], contract.MAX_ZIP),
                  pins[s]["portable_sha256"], pins[s]["commit"]) for s in "AB"}
    for package in packages.values():
        exact(package.schema, common.CURRENT_SCHEMA, "exact fifteen-file bridge input")
        exact(package.inventory_sha256, common.inventory(package.files, package.schema), "exact original inventory")
    exact(set(value["artifact_origins"]), {"A", "B"}, "two actual read-only artifact origins")
    artifacts = {s: returned.artifact_origin(common.parse_json(common.load_file(folder, value["artifact_origins"][s], 16384)),
                 pins[s], commit) for s in "AB"}
    require(artifacts["A"]["id"] != artifacts["B"]["id"], "same artifact reused as a new release")
    signed = returned.signatures(folder / "signatures", pin_document, packages, commit)
    exact([r["path"] for r in value["source_manifest"]], list(sources()), "transitive ordinary proof sources")
    for row in value["source_manifest"]:
        exact(row["file"], "source/" + row["path"], "bound source path")
        exact(common.load_file(folder, row), (ROOT / row["path"]).read_bytes(), "exact source " + row["path"])
    exact(common.parse_json((folder / "source" / PIN_SOURCE).read_bytes()), pin_document, "source-frozen actual A/B pins")
    helper = common.load_file(folder, value["helper"], 16 << 20)
    require(helper.startswith(b"MZ"), "actual internal Setup PE missing")
    setup.compiler(common.load_file(folder, value["compiler"], 16384))
    exact(common.parse_json(common.load_file(folder, value["compile"], 8192)),
          dict(schema="pianino.rust-owner.dirty.compile.v1", proof_commit=commit, rustc="1.88.0",
               target="x86_64-pc-windows-msvc", internal_cfg=["current_setup", "current_setup_test"],
               internal_anchor=signed["public"]["sha256"], publisher_key_used=False), "ordinary launch helper must not compile current_native_proof")
    processes = process_evidence(value, pins, packages, helper)
    live_processes(value, processes)
    states, _ = state_evidence(folder, value, pins, packages, processes)
    returned.retained_evidence(folder, value, pins, packages, signed, helper, states)
    command_evidence(folder, value, pins, processes, states)
    traces = value["retained"]["traces"]
    exact([r["path"] for r in traces], list(TRACE_NAMES), "one actual immutable prepared owner bridge")
    expected = returned.trace_expected(value, pins, processes)
    raw = common.load_file(folder, traces[0], 65536)
    trace = returned.prepared_trace(raw, expected)
    cancelled_raw = common.load_file(folder, value["cancel_trace"], 65536)
    cancelled = returned.prepared_trace(cancelled_raw, expected, complete=False)
    require(raw.startswith(cancelled_raw) and len(raw) > len(cancelled_raw), "actual Cancel receipt must precede the new explicit Restart")
    exact(cancelled["offer_id"], trace["offer_id"], "same retained Plan across actual dirty Cancel")
    profile = profile_evidence(folder, value["profile_inventories"], pins, processes)
    exact([r["stage"] for r in value["storage"]], list(STORAGE_STAGES), "no early B publication checkpoints")
    for index, row in enumerate(value["storage"]):
        names = sorted(pins[s]["portable_sha256"] for s in ("A" if index < 5 else "AB"))
        exact((row["releases"], row["packages"], row["work"]), (names, names, []), "no speculative update write")
    first_write = returned.publication_order(value, processes, packages, signed, folder)
    ui_evidence(value, processes)
    transient = accessibility(folder, value, processes)
    captures(folder, value, processes)
    return dict(schema="pianino.rust-owner.dirty.readback.v1", passed=True, proof_commit=commit,
        application_commits=value["application_commits"], portable_sha256={s: p.sha256 for s, p in packages.items()},
        application_ci_mode=False, ci_metrics_observed=False, application_launches=3, managed_commands=5,
        owner_requests=4, actual_unsaved_project=True, actual_dirty_guard_cancel=True,
        applied_velocity_before_and_after_cancel=64, new_explicit_restart=True, cancelled_ticket_reused=False,
        previous_processes_exited_before_first_B_write=True, first_B_creation_100ns=first_write,
        B_ready=True, rollback_exercised=False, protected_profile_files=9, ordinary_profile=profile,
        retained_payload_files=30, captures=len(FRAME_SPECS), transient_uia_reads=transient,
        status_revisions=[r[0] for r in trace["statuses"]], native_evidence_read=True,
        windows_executed_by_reader=False, full_owner_acceptance=False, open_items=OPEN_ITEMS, release_accepted=False)


def verify(path, commit):
    return verify_document(path.parent, common.parse_json(contract.bounded_file(path, common.MAX_SMALL)), commit)


def self_test():
    """Tiny parser/control regressions only; never input pins or native evidence."""
    sys.path.insert(0, str(ROOT / "rust/baseline/tools"))
    from accessibility_versions_fixture import version_bytes
    rejected = []
    def reject(label, call):
        rejected.append(returned.rejects(call, label))
    # Small raster parser controls, never submitted as a native frame. The
    # selected field must be in the expected place even when its total color
    # count is unchanged; a legitimate editor need not contain Home's fill.
    import rust_candidate_capture as capture_tools
    width, height = 960, 600
    raster = bytearray(bytes((8, 9, 20)) * (width * height))
    raster[:120] = bytes((43, 48, 75)) * 40
    raster[120:210] = bytes((68, 255, 223)) * 30
    raster[210:270] = b"".join(bytes((i, i + 1, i + 2)) for i in range(20))
    for y in range(213, 267):
        raster[(y * width + 41) * 3:(y * width + 469) * 3] = bytes((25, 47, 63)) * 428
    raster = bytes(raster)
    pixels = source_pixels(raster, width, height)
    exact(pixels["palette"]["surface"], 0, "Source editor accepts its own panel palette")
    region = capture_tools._scene_region(raster, width, height, "source-note-editor")
    exact(region, pixels["scene_region"], "independent Source region counts")
    require(capture_tools._valid(Counter(zip(raster[::3], raster[1::3], raster[2::3])), False,
                                "source-note-editor", region), "actual capture predicate accepts the Source scene")
    shifted = raster[63 * width * 3:] + raster[:63 * width * 3]
    require(Counter(zip(shifted[::3], shifted[1::3], shifted[2::3])) ==
            Counter(zip(raster[::3], raster[1::3], raster[2::3])), "displaced raster preserves every global color count")
    for label, frame, w, h in (("Source-selected-field-displaced", shifted, width, height),
        ("Source-selected-field-wrong-fill", raster.replace(bytes((25, 47, 63)), bytes((20, 22, 43))), width, height),
        ("Source-missing-cyan", raster.replace(bytes((68, 255, 223)), bytes((8, 9, 20))), width, height),
        ("Source-missing-border", raster.replace(bytes((43, 48, 75)), bytes((8, 9, 20))), width, height),
        ("Source-truncated-raster", raster[:-3], width, height),
        ("Source-wrong-client-size", raster, width + 1, height)):
        reject(label, lambda f=frame, w=w, h=h: source_pixels(f, w, h))
    for scene in ("home", "library-selected-one"):
        require(not capture_tools._valid(Counter(zip(raster[::3], raster[1::3], raster[2::3])), False,
            scene, capture_tools._scene_region(raster, width, height, scene)), "Source must not pass as " + scene)
    def envelope(body): return bytes(body) + bytes.fromhex(digest(bytes(body)))
    def changed(raw, at, data):
        body = bytearray(raw[:-32]); body[at:at+len(data)] = data
        return envelope(body)
    source = (ROOT / "rust/fixtures" / common.SCORE).read_bytes()
    name = (common.SCORE_SHA + ".autoplay").encode()
    def plain(edits):
        body = b"PNPROJ01NOTE" + struct.pack("<4I", 1, len(name), len(source), len(edits)) + bytes.fromhex(common.SCORE_SHA) + name + source
        return envelope(body + b"".join(struct.pack("<HIIBBQqbB", *edit) for edit in edits))
    base, applied = plain([]), plain([(0, 0, 0, 0, 64, 0, 0, 0, 0)])
    project(base, applied=False); project(applied, applied=True)
    edit_at = 60 + len(name) + len(source)
    for label, at, data in (("wrong-note-id", edit_at + 2, struct.pack("<I", 1)),
        ("wrong-applied-velocity", edit_at + 11, b"\x41"), ("applied-transpose", edit_at + 28, b"\x01"),
        ("huge-edit-count", 24, struct.pack("<I", 2**32-1)), ("wrong-managed-basename", 60, b"z"),
        ("changed-original", 60 + len(name), b"x"), ("future-project-schema", 7, b"2")):
        reject(label, lambda at=at, data=data: project(changed(applied, at, data)))
    reject("missing-applied-edit", lambda: project(base, applied=True))
    reject("project-checksum", lambda: project(applied[:-1] + bytes([applied[-1] ^ 1])))
    for length in (0, 8, 28, 59, 91):
        reject("short-project-" + str(length), lambda length=length: project(applied[:length]))
    state = struct.pack("<BBBBHIBBIBBQqbB", 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0, 0)
    exact(len(state), 36, "small pending fixture length")
    def pending_raw(applied_base):
        return envelope(b"PNPROJ09EDIT" + struct.pack("<4I", 1, len(applied_base), len(state), 0) +
            bytes.fromhex(common.SCORE_SHA) + bytes.fromhex(digest(applied_base)) + applied_base + state)
    pending = pending_raw(base)
    recovery_payload(pending); recovery_payload(pending_raw(applied))
    for label, at, data in (("pending-other-layer", 92 + len(base) + 1, b"\x01"),
        ("pending-other-note", 92 + len(base) + 6, struct.pack("<I", 1)),
        ("pending-other-velocity", 92 + len(base) + 17, b"\x41"),
        ("pending-unbound-base", 60, bytes(32)), ("pending-oversized-state", 20, struct.pack("<I", 2**32-1)),
        ("pending-unknown-kind", 92 + len(base), b"\x02")):
        reject(label, lambda at=at, data=data: recovery_payload(changed(pending, at, data)))
    def pin(closed):
        cue = struct.pack("<Q", 1) + bytes.fromhex(common.SCORE_SHA) + struct.pack("<Q", 0) if closed else b""
        return envelope(b"PNSTUD01" + bytes([7 if closed else 6]) + cue + bytes.fromhex(digest(applied)) +
                        struct.pack("<Q", 1) + bytes.fromhex(common.SCORE_SHA))
    idle, closed = pin(False), pin(True)
    session(idle); session(closed, closed=True)
    reject("missing-close-cue", lambda: session(idle, closed=True))
    for label, at, data in (("foreign-opened-row", 9, struct.pack("<Q", 2)),
        ("nonzero-playback-cue", 49, struct.pack("<Q", 1)), ("foreign-original-source", 17, bytes(32)),
        ("unknown-session-flags", 8, b"\x0f"), ("foreign-library-link", 89, struct.pack("<Q", 2))):
        reject(label, lambda at=at, data=data: session(changed(closed, at, data)))
    version_path = VERSION_PREFIX + "pn-0000000000000001.pnversion"
    version(version_path, version_bytes(1, TITLE, applied, 1))
    version(version_path, version_bytes(1, TITLE, applied, 3))
    version(version_path, version_bytes(1, TITLE, pending, 1))
    for label, raw in (("manual-version-outside-route", version_bytes(1, TITLE, applied, 4)),
        ("foreign-version-title", version_bytes(1, "other", applied, 1)),
        ("close-preserved-only-pending", version_bytes(1, TITLE, pending, 3)),
        ("wrong-version-filename-serial", version_bytes(2, TITLE, applied, 1))):
        reject(label, lambda raw=raw: version(version_path, raw))
    for name in (PROFILE + "/Music/saved.pianino", PROFILE + "/update-settings.v2",
                 VERSION_PREFIX + "pn-1.pnversion", DIAGNOSTIC_PREFIX + "session-test.pndiag"):
        reject("unknown-extra-" + name.rsplit("/", 1)[-1], lambda name=name: extras_kind(name))
    commit, pid = "ab" * 20, 103
    diag_name = DIAGNOSTIC_PREFIX + "session-" + "1" * 32 + "-00000067-00.pndiag"
    header = envelope(b"PNDIAG01" + bytes.fromhex(commit) + bytes((3, 18, 7, 1, 1)) + struct.pack("<Q", 1))
    def event(number, kind, *, phase=0, backend=0, flags=0):
        body = bytearray(38)
        struct.pack_into("<QQ", body, 0, number, number)
        body[16:19] = bytes((kind, phase, 0)); struct.pack_into("<H", body, 19, 96)
        body[21], body[26], body[28], body[33] = backend, 65, 255, 100
        struct.pack_into("<HH", body, 29, 65535, flags)
        return envelope(body)
    journal = header + event(1, 1) + event(2, 2) + event(3, 3)
    diagnostic(diag_name, journal, commit, pid, completed=True)
    diagnostic(diag_name, journal[:-71], commit, pid, completed=False)
    for label, raw, expected_commit, expected_pid in (
        ("CI-backend-is-not-ordinary", header + event(1, 1, backend=1) + event(2, 3), commit, pid),
        ("unexpected-audio-playback", header + event(1, 1, phase=1) + event(2, 3), commit, pid),
        ("ordinary-warning-hidden", header + event(1, 1, flags=32) + event(2, 3), commit, pid),
        ("ordinary-diagnostic-wrong-source", journal, "cd" * 20, pid),
        ("ordinary-diagnostic-wrong-owner", journal, commit, 999),
        ("ordinary-diagnostic-no-close", journal[:-70], commit, pid),
        ("ordinary-diagnostic-trailing-partial", journal + b"x", commit, pid)):
        reject(label, lambda raw=raw, c=expected_commit, p=expected_pid: diagnostic(diag_name, raw, c, p, completed=True))
    modal = dict(window=dict(hwnd=302, pid=103, **{"class": "#32770"}, caption="Pianino Studio", visible=True, iconic=False, enabled=True),
        owner_hwnd=301, main_enabled=False, default_id=2, dpi=96, client=[600, 220], text=GUARD_TEXT,
        buttons=[dict(id=i, hwnd=310+i, pid=103, **{"class": "Button"}, visible=True, enabled=True,
                      text="OK" if i == 1 else "Отмена", rect=[320+i*90, 175, 400+i*90, 205]) for i in (1, 2)])
    guard(modal, 103, 301)
    changes = (("guard-default-not-Cancel", lambda v: v.update(default_id=1)),
        ("guard-parent-still-enabled", lambda v: v.update(main_enabled=True)),
        ("guard-wrong-owner", lambda v: v.update(owner_hwnd=999)),
        ("guard-is-Updates-draft", lambda v: v.update(text="Выбранный режим обновлений не сохранён")),
        ("guard-is-recovery-failure", lambda v: v["window"].update(caption="Копия не создана")),
        ("guard-foreign-process", lambda v: v["window"].update(pid=999)),
        ("guard-hidden", lambda v: v["window"].update(visible=False)),
        ("guard-wrong-button", lambda v: v["buttons"][1].update(text="No")),
        ("guard-disabled-Cancel", lambda v: v["buttons"][1].update(enabled=False)))
    for label, mutate in changes:
        altered = copy.deepcopy(modal); mutate(altered)
        reject(label, lambda altered=altered: guard(altered, 103, 301))
    painted = dict(paint=dict(api="RedrawWindow", flags=0x0185, succeeded=True,
        owner_ack_message=0, owner_ack_result=0), print_succeeded=True, guard_after=copy.deepcopy(modal),
        capture_flags=0, client_crop=dict(window=[620, 260], offset=[10, 30], client=modal["client"],
            api="GetWindowRect+ClientToScreen"))
    guard_capture(painted, modal, 103, 301)
    for label, mutate in (
        ("guard-repaint-skipped-children", lambda v: v["paint"].update(flags=0x0105)),
        ("guard-repaint-asynchronous", lambda v: v["paint"].update(flags=0x0085)),
        ("guard-repaint-failed", lambda v: v["paint"].update(succeeded=False)),
        ("guard-print-failed", lambda v: v.update(print_succeeded=False)),
        ("guard-client-only-print", lambda v: v.update(capture_flags=1)),
        ("guard-crop-outside-window", lambda v: v["client_crop"].update(offset=[620, 260])),
        ("guard-crop-changed-client", lambda v: v["client_crop"].update(client=[1, 1])),
        ("guard-crop-negative-origin", lambda v: v["client_crop"].update(offset=[-1, 30])),
        ("guard-crop-noninteger", lambda v: v["client_crop"].update(window=[620.0, 260])),
        ("guard-changed-after-paint", lambda v: v["guard_after"]["window"].update(hwnd=303)),
        ("guard-resized-after-paint", lambda v: v["guard_after"].update(client=[601, 220])),
        ("guard-child-replaced-after-paint", lambda v: v["guard_after"]["buttons"][0].update(hwnd=330))):
        altered = copy.deepcopy(painted); mutate(altered)
        reject(label, lambda altered=altered: guard_capture(altered, modal, 103, 301))
    ordinary = dict(CLAIMS, open_items=OPEN_ITEMS)
    flags(ordinary)
    for name, bad in (("application_ci_mode", True), ("ci_metrics_observed", True), ("ordinary_dirty_close_cancel", False),
                      ("actual_unsaved_project", False), ("page_abandon_exercised", True), ("production_installer", True)):
        reject("ordinary-scope-" + name, lambda name=name, bad=bad: flags(dict(ordinary, **{name: bad})))
    raw, expected = returned.synthetic_trace()
    returned.prepared_trace(raw, expected)
    cancelled = b"\n".join(raw.splitlines()[:9]) + b"\n"
    returned.prepared_trace(cancelled, expected, complete=False)
    # A cancelled first ticket cannot become the second explicit commit.
    lines = raw.decode().splitlines()
    packet = bytearray.fromhex(lines[12].split()[1]); struct.pack_into("<Q", packet, 152, 1)
    lines[12] = "RX " + packet.hex()
    reject("cancelled-ticket-reused-by-Commit", lambda: returned.prepared_trace(("\n".join(lines) + "\n").encode(), expected))
    reject("cancel-prefix-already-committed", lambda: returned.prepared_trace(raw, expected, complete=False))
    with tempfile.TemporaryDirectory(prefix="pianino-owner-dirty-parser-") as temporary:
        folder = Path(temporary)
        def retained(name, data):
            path = folder / name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(data)
            return dict(file=name, bytes=len(data), sha256=digest(data))
        pins = {s: dict(commit=c*40, portable_sha256=c*64, sequence=i) for s, c, i in (("A", "1", 1), ("B", "2", 2))}
        processes = {role: dict(pid=process) for role, process in (("first_studio", 101), ("studio", 103), ("update_studio", 105))}
        def actual_diagnostic(role, complete):
            process = processes[role]["pid"]
            slot = "B" if role == "update_studio" else "A"
            name = DIAGNOSTIC_PREFIX + f"session-{process:032x}-{process:08x}-00.pndiag"
            header = envelope(b"PNDIAG01" + bytes.fromhex(pins[slot]["commit"]) + bytes((3, 18, 7, 1, 1)) + struct.pack("<Q", 1))
            return name, header + event(1, 1) + event(2, 2) + (event(3, 3) if complete else b"")
        original = setup.fixture_files()
        profiles = []
        for index, stage in enumerate(PROFILE_STAGES):
            extras = {}
            if index >= 1: extras.update([actual_diagnostic("first_studio", True)])
            if index >= 3:
                extras.update([actual_diagnostic("studio", index >= 6)])
                extras[version_path] = version_bytes(1, TITLE, applied, 1)
                extras[SESSION_PATH] = pin(index >= 6)
            if index >= 6:
                extras.update([actual_diagnostic("update_studio", index >= 8)])
                extras[VERSION_PREFIX + "pn-0000000000000002.pnversion"] = version_bytes(2, TITLE, applied, 3)
            profiles.append(dict(stage=stage,
                files=[dict(path=n, **retained("profiles/" + stage + "/" + n, data)) for n, data in sorted(original.items())],
                extras=[dict(path=n, **retained("profiles/" + stage + "/" + n, data)) for n, data in sorted(extras.items())]))
        checked = profile_evidence(folder, profiles, pins, processes)
        exact((checked["files"], checked["versions"], checked["diagnostics"]), (15, 2, 3), "tiny ordinary profile roundtrip")
        for label, mutate in (("original-PNREVIEW-removed", lambda v: v[4]["files"].remove(next(r for r in v[4]["files"] if r["path"] == setup.REVIEW_FILE))),
            ("ordinary-new-process-journal-omitted", lambda v: v[6]["extras"].remove(next(r for r in v[6]["extras"] if "00000069-00.pndiag" in r["path"]))),
            ("ordinary-session-disappeared", lambda v: v[9]["extras"].remove(next(r for r in v[9]["extras"] if r["path"] == SESSION_PATH))),
            ("ordinary-recovery-version-disappeared", lambda v: v[9]["extras"].remove(next(r for r in v[9]["extras"] if r["path"] == version_path))),
            ("missing-dirty-cancel-profile-checkpoint", lambda v: v.pop(4))):
            altered = copy.deepcopy(profiles); mutate(altered)
            reject(label, lambda altered=altered: profile_evidence(folder, altered, pins, processes))
        altered = copy.deepcopy(profiles)
        row = next(r for r in altered[4]["files"] if r["path"] == setup.UPDATES_FILE)
        row.update(retained("tampered-saved-mode", b"PNUPREF1\x00"))
        reject("ordinary-Off-preference-overwritten", lambda: profile_evidence(folder, altered, pins, processes))
        altered = copy.deepcopy(profiles)
        row = next(r for r in altered[5]["extras"] if r["path"] == SESSION_PATH)
        row.update(retained("unbound-session", changed(idle, 9, bytes.fromhex("ef"*32))))
        reject("ordinary-pin-has-no-applied-version", lambda: profile_evidence(folder, altered, pins, processes))
        # New ordinary route's ten actual ledger boundaries; no fabricated
        # rollback stage is used to adapt the separate prepared-return reader.
        packages = {s: SimpleNamespace(raw=s.encode(), inventory_sha256=c*64) for s, c in (("A", "3"), ("B", "4"))}
        nonce = lambda n: f"{n:032x}"
        launch = lambda s, n, kind: f"PNLAUNCH2 {pins[s]['portable_sha256']} {nonce(n)} {kind}\n".encode()
        trial = lambda s, n, kind, role, key: f"PNTRIAL1 {pins[s]['portable_sha256']} {n} {processes[role]['pid']} {nonce(key)} {kind}\n".encode()
        deployment = lambda n, kind, s: (f"PNDEPLOY1 {n} {kind} " + " ".join(setup.release_fields(s, pins, packages)) + "\n").encode()
        a, b = (pins[s]["portable_sha256"] for s in "AB")
        first = {"profile.identity": b"PNPROFILE1 " + b"5"*64 + b"\n",
            a + ".0.trial": trial("A", 0, "Started", "first_studio", 1), "launch.pending": launch("A", 1, "Trial")}
        first_ready = {**first, a + ".1.trial": trial("A", 1, "Ready", "first_studio", 1)}
        accepted = {k: v for k, v in first_ready.items() if k != "launch.pending"}
        accepted.update({"deployment.enabled": deployment(0, "Initialize", "A"), "deployment-00000000.record": deployment(0, "Initialize", "A")})
        owned = {**accepted, "launch.pending": launch("A", 2, "Accepted")}
        waiting = {**accepted, "deployment-00000001.record": deployment(1, "Offer", "B"),
            b + ".0.trial": trial("B", 0, "Started", "update_studio", 3), "launch.pending": launch("B", 3, "Trial")}
        ready = {**waiting, b + ".1.trial": trial("B", 1, "Ready", "update_studio", 3), "deployment-00000002.record": deployment(2, "Activate", "B")}
        final = {k: v for k, v in ready.items() if k != "launch.pending"}
        ledgers = dict(zip(STATE_STAGES, (first, first_ready, accepted, accepted, owned, owned, waiting, ready, final, final)))
        def state_rows(data, prefix):
            return dict(states=[dict(stage=stage, files=[dict(path=n, **retained(prefix + "/" + stage + "/" + n, body))
                for n, body in sorted(data[stage].items())]) for stage in STATE_STAGES])
        state_evidence(folder, state_rows(ledgers, "valid-ledgers"), pins, packages, processes)
        for label, mutate in (("cancel-changed-ordinary-launch", lambda v: v["A-return-cancelled"].update({"launch.pending": launch("A", 4, "Accepted")})),
            ("cancel-published-offer", lambda v: v["A-return-cancelled"].update({"deployment-00000001.record": deployment(1, "Offer", "B")})),
            ("B-ready-before-actual-Library", lambda v: v["B-first-waiting"].update({b + ".1.trial": trial("B", 1, "Ready", "update_studio", 3)})),
            ("final-ordinary-launch-still-pending", lambda v: v["final"].update({"launch.pending": launch("B", 3, "Trial")}))):
            altered = {k: dict(v) for k, v in ledgers.items()}; mutate(altered)
            evidence = state_rows(altered, label)
            reject(label, lambda evidence=evidence: state_evidence(folder, evidence, pins, packages, processes))
    require(len(rejected) == len(set(rejected)), "duplicate ordinary negative-control name")
    return dict(schema="pianino.rust-owner.dirty.self-test.v1", passed=True, negative_controls=len(rejected),
        rejected=rejected, native_executed=False, input_pins_created=False, tiny_source_notes=2)


def negative_controls(path, commit):
    value = common.parse_json(contract.bounded_file(path, common.MAX_SMALL))
    verify_document(path.parent, value, commit)
    cases = (("ordinary-replaced-with-CI", lambda v: v.update(application_ci_mode=True)),
        ("ordinary-private-metrics", lambda v: v.update(ci_metrics_observed=True)),
        ("not-an-unsaved-document", lambda v: v.update(actual_unsaved_project=False)),
        ("dirty-draft-instead-of-document", lambda v: v["guards"][0].update(text="Режим обновлений изменён")),
        ("guard-wrong-owned-HWND", lambda v: v["guards"][0].update(owner_hwnd=v["setup_hwnd"])),
        ("guard-default-OK", lambda v: v["guards"][0].update(default_id=1)),
        ("guard-paint-skipped-children", lambda v: next(r for r in v["captures"] if r["surface"] == "dirty-dialog")["paint"].update(flags=0x0105)),
        ("guard-post-capture-owner-changed", lambda v: next(r for r in v["captures"] if r["surface"] == "dirty-dialog")["guard_after"].update(owner_hwnd=v["setup_hwnd"])),
        ("guard-unsuccessful-PrintWindow", lambda v: next(r for r in v["captures"] if r["surface"] == "dirty-dialog").update(print_succeeded=False)),
        ("guard-Cancel-became-OK", lambda v: v["native_actions"][1].update(control_id=1)),
        ("cancel-killed-Studio", lambda v: v["cancel_result"].update(studio_exit=0)),
        ("missing-new-explicit-Restart", lambda v: v["native_actions"].pop(2)),
        ("missing-post-Cancel-note-read", lambda v: v.update(retained_note_command=1)),
        ("retained-note-wrong-capture-scene", lambda v: next(r for r in v["captures"] if r["surface"] == "source").update(scene="home")),
        ("retained-note-unbound-to-UIA", lambda v: next(r for r in v["captures"] if r["surface"] == "source").update(uia_command=1)),
        ("retained-note-forged-region-count", lambda v: next(r for r in v["captures"] if r["surface"] == "source")["scene_region"].update(pixels=1)),
        ("ordinary-Updates-profile-bypass", lambda v: v["panels"][0]["panel"].update(combo_selection=-1)),
        ("missing-protected-PNREVIEW", lambda v: v["profile_inventories"][4]["files"].remove(
            next(r for r in v["profile_inventories"][4]["files"] if r["path"] == setup.REVIEW_FILE))),
        ("B-write-before-old-helper-exit", lambda v: v["B_creation_times"][0].update(created_100ns=v["processes"][3]["exited_100ns"]-1)),
        ("missing-actual-B-Ready", lambda v: v["ready"].pop("B")))
    rejected = []
    for label, mutate in cases:
        altered = copy.deepcopy(value); mutate(altered)
        rejected.append(returned.rejects(lambda altered=altered: verify_document(path.parent, altered, commit), label))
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
        require(all((args.pins, args.a_zip, args.b_zip, args.output, args.commit)), "two actual Portable inputs required")
        pins, packages = returned.inputs(args.pins, args.a_zip, args.b_zip)
        result = returned.signature_inputs(pins, packages, args.commit)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(result, stream, ensure_ascii=False, indent=2, allow_nan=False); stream.write("\n")
    else:
        require(args.proof and args.commit, "ordinary readback arguments required")
        result = verify(args.proof, args.commit)
        if args.negative_controls: result["negative_controls"] = negative_controls(args.proof, args.commit)
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()


