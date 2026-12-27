"""Read actual G9H1 child evidence without treating a clean state as an Up ACK.

Windows uses only receivers created by the ignored native test. Linux runs
the portable protocol and owner tests. The reader checks raw G9S1/G9I1 bytes,
the observed receiver order, capture frontier and durable marker separately.
Neither path enables a Studio route or claims physical-keyboard acceptance.
"""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import traceback

ROOT = Path(__file__).resolve().parents[2]
PREFIX = "acapella::input::game_supervisor::"
NATIVE = PREFIX + "native_tests::native_game_supervisor_owns_capture_output_and_cleanup_after_launcher_exit"
LAUNCHER = PREFIX + "native_tests::native_launcher_fixture"
PROTOCOL = {PREFIX + "tests::" + name for name in (
    "exact_mapping_rejects_aliases_unknown_codes_and_empty_scope",
    "envelope_rejects_downgrade_reserved_fields_and_oversize_before_body_read",
    "prepared_arm_is_single_use_and_bound_to_exact_target_mapping_generation",
    "capture_preserves_shift_up_and_equal_timestamp_sequence",
    "capture_wrong_identity_gaps_replay_and_regressing_time_commit_nothing",
    "capture_decoder_rejects_alt_reserved_pitch_and_out_of_scope_codes",
    "capture_queue_plus_pending_limit_is_exact_and_memory_bounded",
    "typed_accepted_with_revoked_boundary_and_late_ack_keeps_actual_delivery",
    "clean_terminal_cannot_acknowledge_exact_pending_up_or_revive_channel",
    "terminal_requires_exact_capture_frontier_and_consistent_durable_facts",
    "a_process_exit_alone_never_creates_ready_receipt_or_clean_final",
    "arming_failure_preserves_its_own_cleanup_and_storage_diagnostic_after_exit",
    "failure_diagnostics_are_utf8_bounded_and_cannot_invent_clean_storage",
    "terminal_storage_diagnostic_keeps_program_clean_and_refuses_malformed_suffix",
)}
OWNER = {PREFIX + "owner::tests::" + name for name in (
    "no_hot_path_commit_then_source_stop_guarded_up_and_one_terminal_commit",
    "actual_accepted_up_and_storage_failure_remain_separate_without_a_repeated_up",
    "unknown_up_keeps_the_possible_mask_and_does_not_write_clean_at_timeout",
    "a_confirmed_guarded_up_can_resolve_ambiguous_down_without_changing_its_receipt",
    "lost_capture_retains_the_active_lease_and_never_invokes_the_up_writer",
    "human_release_is_observed_by_the_same_capture_before_cleanup_can_continue",
    "cleanup_releases_notes_before_shift_and_only_then_commits_clean",
    "a_changed_capture_epoch_cannot_release_or_clean_the_old_owner",
    "stale_requests_do_not_poison_the_current_child_or_consume_its_sequence",
    "normal_completion_requires_a_healthy_target_and_no_prior_terminal_command",
    "capture_revoked_after_pre_stop_health_cannot_publish_normal_completion",
    "cleanup_lifetime_is_capped_even_when_the_parent_deadline_is_unbounded",
)}
NATIVE_LEASE = PREFIX + "owner::tests::the_real_coarse_lease_blocks_restart_after_unconfirmed_cleanup"
CASES = ("pre-arm", "arm-focus", "api-cancel", "parent-death", "lost-ack", "watchdog", "focus-loss")
EXITS = (72, 73, 0, 0, 72, 0, 73)
SHIFT, NOTE = 1 << 42, 1 << 30
MASK = SHIFT | NOTE
MAPPING = bytearray(256)
MAPPING[120:124] = bytes((30, 0, 30, 1))
MAPPING = bytes(MAPPING)
GATES = set(range(13)) | set(range(16, 21))
SCANS = set(range(2, 12)) | set(range(16, 26)) | set(range(30, 39)) | {42} | set(range(44, 51))
ALLOWED_MASK = sum(1 << code for code in SCANS)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def check_tests(text, expected):
    names = re.findall(r"^test (\S+) \.\.\.", text, re.MULTILINE)
    require(len(names) == len(expected) and set(names) == expected,
            "missing, repeated or unexpected test name")
    require(re.findall(r"^running (\d+) tests?$", text, re.MULTILINE) == [str(len(expected))],
            "empty or incorrect test selection")
    summaries = re.findall(r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;",
                           text, re.MULTILINE)
    require(summaries == [(str(len(expected)), "0", "0", "0")], "incomplete test execution")


def number(raw, offset, width=8):
    return int.from_bytes(raw[offset:offset + width], "little")


def envelope(raw, kind, size):
    require(len(raw) == 16 + size and raw[:4] == b"G9S1" and number(raw, 4, 4) == size
            and raw[8] == kind and raw[9:16] == bytes(7), "invalid G9S1 envelope")
    return raw[16:]


def wire(raw, expected_kind):
    require(len(raw) == 80 and raw[:4] == b"G9I1" and raw[4] == expected_kind
            and raw[37:40] == bytes(3) and raw[72:] == bytes(8), "invalid typed G9I1 frame")
    row = dict(kind=raw[4], edge=raw[5], key=number(raw, 6, 2), session=number(raw, 8),
               epoch=number(raw, 16), sequence=number(raw, 24), delivery=raw[32], result=raw[33],
               boundary=raw[34], transport=raw[35], terminal=raw[36], possible=number(raw, 40),
               received_ns=number(raw, 48), finished_ns=number(raw, 56), deadline_ns=number(raw, 64))
    require(row["session"] > 0 and row["epoch"] > 0 and row["deadline_ns"] > 0,
            "empty typed identity or deadline")
    if expected_kind == 1:
        require(row["sequence"] > 0 and row["edge"] in (1, 2) and row["key"] in SCANS
                and raw[32:64] == bytes(32), "invalid refused request")
        return row
    require(row["possible"] & ~ALLOWED_MASK == 0 and row["terminal"] in (0, 1)
            and row["boundary"] in GATES and row["transport"] in (0, 1, 2, 3),
            "invalid typed state fields")
    require(row["terminal"] or (row["boundary"] == 0 and row["transport"] == 0),
            "failed boundary revived the owner")
    require(row["finished_ns"] >= row["received_ns"] or row["transport"] == 3,
            "reversed typed clock")
    if row["transport"] == 0:
        require(row["received_ns"] < row["deadline_ns"] and row["finished_ns"] <= row["deadline_ns"],
                "current receipt passed its deadline")
    if row["transport"] == 1:
        require(row["received_ns"] >= row["deadline_ns"] or row["finished_ns"] > row["deadline_ns"],
                "false expiration")
    if expected_kind == 0x81:
        require(row["sequence"] > 0 and row["edge"] in (1, 2) and row["key"] in SCANS
                and row["delivery"] == 2 and row["result"] in GATES | {64},
                "native case lacks its exact accepted edge")
        require(bool(row["possible"] & (1 << row["key"])) == (row["edge"] == 1),
                "accepted edge disagrees with possible ownership")
        require((row["result"] == 0) == (row["boundary"] == 0) if row["edge"] == 1
                else row["result"] == 0, "accepted result disagrees with boundary")
        require(row["result"] == 0 or row["terminal"] == 1, "failed accepted edge revived the owner")
        require(row["transport"] != 2 and not (row["transport"] == 1
                and row["received_ns"] >= row["deadline_ns"]), "unsent operation claimed accepted")
    else:
        require(expected_kind == 0x90 and raw[5:8] == bytes(3) and raw[32:34] == bytes(2)
                and row["terminal"] == 1, "global final is not a typed terminal state")
    return row


def failure(raw):
    size = len(raw) - 16
    require(17 <= size <= 1040, "unbounded preparation failure")
    body = envelope(raw, 9, size)
    message_length, storage_length = number(body, 12, 2), number(body, 14, 2)
    require(number(body, 0) > 0 and body[8] in (9, 10) and body[9] in (0, 1)
            and body[10] in (0, 1) and body[11] == 0 and 1 <= message_length <= 512
            and storage_length <= 512 and 16 + message_length + storage_length == len(body)
            and (body[10] == 1) == (storage_length > 0) and not (body[9] and storage_length)
            and (body[8] != 9 or (body[9] == 0 and storage_length == 0)),
            "invalid preparation cleanup or diagnostic lengths")
    message = body[16:16 + message_length].decode("utf-8")
    storage = body[16 + message_length:].decode("utf-8")
    require("\0" not in message and "\0" not in storage, "NUL in preparation diagnostic")
    return dict(generation=number(body, 0), cause=body[8], lease_clean=bool(body[9]),
                message=message, storage_diagnostic=storage or None)


def json_value(path):
    def distinct(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate JSON field")
            result[key] = value
        return result
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=distinct)


def read_cases(text, directory):
    """Read retained actual observations; no native operations or mutation retries."""
    check_tests(text, {NATIVE})
    rows = [json.loads(raw) for raw in re.findall(r"PN_G9H1_NATIVE_CASE (\{[^\r\n]+\})", text)]
    require(text.count("PN_G9H1_NATIVE_CASE") == len(CASES)
            and [row.get("case") for row in rows] == list(CASES), "seven exact native cases missing or reordered")
    require(sorted(path.name for path in directory.iterdir()) == sorted(CASES), "unexpected case directory")
    targets = []
    result = []
    for index, (name, row) in enumerate(zip(CASES, rows)):
        root = directory / name
        require(root.is_dir() and not root.is_symlink(), "case directory is not retained data")
        require(row == json_value(root / "receipt.json"), "stdout and retained case receipt differ")
        expected_fields = {"case", "child_pid", "child_exit", "launcher_exit", "native_edges", "capture_batches",
                           "human_edges", "target_survived", "program_clean", "lease_clean", "retained_mask"}
        require(set(row) == expected_fields, "case receipt fields changed")
        for key in ("child_pid", "child_exit", "launcher_exit", "native_edges", "capture_batches", "human_edges", "retained_mask"):
            require(type(row[key]) is int and row[key] >= 0, "noninteger native receipt count")
        require(row["child_pid"] > 0 and row["child_exit"] == EXITS[index]
                and row["launcher_exit"] == (17 if name == "parent-death" else 0), "native process exit changed")
        require(row["human_edges"] == 0 and row["target_survived"] is True
                and row["program_clean"] is (name != "focus-loss")
                and row["lease_clean"] is (name not in ("focus-loss", "pre-arm"))
                and row["retained_mask"] == (MASK if name == "focus-loss" else 0),
                "native boundary or cleanup claim changed")
        no_arm = name in ("pre-arm", "arm-focus")
        edges = [] if no_arm else [[42, True], [30, True]]
        if not no_arm and name != "focus-loss":
            edges += [[30, False], [42, False]]
        observed = json_value(root / "native-edges.json")
        require(observed == edges and all(type(down) is bool and type(code) is int for code, down in observed)
                and row["native_edges"] == len(edges), "actual receiver order or edge count changed")
        caps = [int(value) for value in (root / "caps").read_text().split()]
        require(len(caps) == 4 and caps[0] == row["child_pid"] and caps[1] > 0 and caps[2] > 0
                and caps[3] == 0, "retained process/cancellation capabilities differ")
        require((root / "continue").read_bytes() == b"1", "native prepared boundary was not released")
        require((root / "launcher.stderr").read_text().strip() == "", "native launcher failed")
        launcher = (root / "launcher.stdout").read_text(encoding="utf-8")
        if name != "parent-death":
            check_tests(launcher, {LAUNCHER})
            require([int(v) for v in (root / "result").read_text().split()]
                    == [row["child_exit"], row["capture_batches"], 0], "launcher result differs from retained child")
        else:
            require(re.findall(r"^running (\d+) tests?$", launcher, re.MULTILINE) == ["1"]
                    and re.findall(r"^test (\S+) \.\.\.", launcher, re.MULTILINE) == [LAUNCHER]
                    and "test result:" not in launcher and not (root / "result").exists()
                    and int((root / "capture-pipe").read_text()) > 0, "parent-death fixture did not retain its actual exit gap")
        marker = root / "active-session.p09"
        if name == "pre-arm":
            require(not marker.exists(), "pre-arm request started a durable lease")
        else:
            require(marker.read_bytes() == (b"PNP09S01A" if name == "focus-loss" else b"PNP09S01C"),
                    "durable marker hides an unresolved output obligation")
        require((root / "target-down").exists() is (not no_arm), "target Down barrier changed")
        if not no_arm:
            require((root / "target-down").read_bytes() == b"1", "actual target Down barrier missing")
        if name in ("watchdog", "lost-ack"):
            require((root / "launcher-alive-after-cleanup").read_bytes() == b"1", "cleanup depended on launcher exit")
        raw_names = set()

        def body(file, kind, size):
            raw_names.add(file)
            return envelope((root / file).read_bytes(), kind, size)

        generation = None
        if name != "api-cancel":
            prepared = body("prepared.bin", 1, 280)
            generation = number(prepared, 0)
            target = (number(prepared, 8), number(prepared, 16, 4), number(prepared, 20, 4))
            require(generation == 100907 and 0 < target[0] <= (1 << 63) - 1
                    and target[1] > 0 and target[2] > 0 and prepared[24:] == MAPPING,
                    "prepared target, generation or immutable physical map changed")
            targets.append(target)
        else:
            require((root / "prepared-api").read_bytes() == b"1", "public preparation API was not used")
        identity = None
        ready_ns = 0
        last_note_ns = 0
        if not no_arm:
            armed = body("armed.bin", 3, 32)
            observed_generation, session, epoch, ready_ns = struct.unpack("<QQQQ", armed)
            require(observed_generation == session and session > 0 and epoch > 0
                    and (generation is None or generation == observed_generation), "ARMED identity differs from PREPARED")
            generation, identity = observed_generation, (session, epoch)
            for file, sequence, key, possible in (("shift-down.bin", 1, 42, SHIFT), ("note-down.bin", 2, 30, MASK)):
                if file == "note-down.bin" and name == "lost-ack":
                    require(not (root / file).exists(), "missing exact ACK was fabricated from global cleanup")
                    continue
                reply = wire(body(file, 5, 80), 0x81)
                require((reply["session"], reply["epoch"]) == identity and reply["sequence"] == sequence
                        and reply["edge"] == 1 and reply["key"] == key and reply["possible"] == possible
                        and reply["deadline_ns"] == ready_ns + 5_000_000_000 and reply["received_ns"] >= ready_ns,
                        "typed reply does not acknowledge the exact child-origin request")
                if name != "focus-loss" or sequence == 1:
                    require((reply["boundary"], reply["result"], reply["terminal"], reply["transport"]) == (0, 0, 0, 0),
                            "healthy native edge was revoked")
                last_note_ns = max(last_note_ns, reply["finished_ns"])
        elif name == "pre-arm":
            refused = wire(body("pre-arm-refused.bin", 8, 80), 1)
            require((refused["session"], refused["epoch"], refused["sequence"], refused["key"], refused["edge"], refused["deadline_ns"])
                    == (generation, 1, 1, 30, 1, (1 << 64) - 1), "pre-arm refusal belongs to another request")
        else:
            raw_names.add("arm-refused.bin")
            failed = failure((root / "arm-refused.bin").read_bytes())
            require(failed["generation"] == generation and failed["cause"] == 10
                    and failed["lease_clean"] is True and failed["storage_diagnostic"] is None,
                    "focus-changed ARM was not refused")
        captures = sorted(root.glob("capture-*.bin"))
        require(len(captures) == row["capture_batches"] and (not no_arm or not captures),
                "capture count differs from actual retained packets")
        if name in ("api-cancel", "parent-death", "watchdog"):
            require(captures, "native capture was not drained")
        frontier = ready_ns
        for ordinal, path in enumerate(captures, 1):
            require(path.name == f"capture-{ordinal:020}.bin", "capture batch was dropped, duplicated or reordered")
            capture = body(path.name, 6, 48)
            gen, session, epoch, sequence, through = struct.unpack("<QQQQQ", capture[:40])
            require(gen == generation and (session, epoch) == identity and sequence == ordinal
                    and through >= frontier and capture[40:] == bytes(8),
                    "captured input escaped its child identity, frontier or empty human scope")
            frontier = through
        cause = None
        if not no_arm and name != "lost-ack":
            final = body("terminal.bin", 7, 112)
            cause = final[8]
            expected_causes = {"api-cancel": {1}, "parent-death": {2, 4}, "watchdog": {3}, "focus-loss": {6, 8}}
            clean = name != "focus-loss"
            require(number(final, 0) == generation and cause in expected_causes[name]
                    and final[9:13] == bytes((name == "api-cancel", clean, clean, False))
                    and final[13:16] == bytes(3) and final[24:32] == bytes(8)
                    and number(final, 16) == len(captures), "final lifecycle, storage facts or capture frontier changed")
            state = wire(final[32:], 0x90)
            # Cancelled/Fault only: after the last accepted Up the stopped
            # hook may retire before this snapshot. Its CaptureUnknown does
            # not erase actual receiver Ups or the separate clean lease.
            require((state["session"], state["epoch"]) == identity and state["sequence"] == 2
                    and state["possible"] == (0 if clean else MASK)
                    and state["received_ns"] >= max(last_note_ns, frontier)
                    and state["boundary"] in ({1, 20} if clean else {20}),
                    "global terminal hid ownership or mismatched the exact request sequence")
            require(state["transport"] == 0 and 0 < state["deadline_ns"] - state["received_ns"] <= 2_000_000_000,
                    "native cleanup escaped its bounded current clock")
        else:
            require(not (root / "terminal.bin").exists(), "missing final was inferred from process exit or marker")
        require({path.name for path in root.glob("*.bin")} == raw_names, "unexpected raw receipt")
        result.append(dict(case=name, child_pid=row["child_pid"], native_edges=len(edges),
                           capture_batches=len(captures), capture_through_ns=frontier, human_edges=0,
                           terminal_cause=cause, exact_note_ack_available=not no_arm and name != "lost-ack",
                           raw_final_available=not no_arm and name != "lost-ack",
                           program_clean=row["program_clean"], lease_clean=row["lease_clean"],
                           retained_mask=row["retained_mask"]))
    require(len(set(targets)) == 1, "native cases changed the owned receiver")
    return result


def synthetic_cases(base):
    """Reader-only mutation fixture. It never runs a process or native input."""
    def tests(name, extra="", complete=True):
        return (f"running 1 test\ntest {name} ... " + extra +
                ("ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
                 if complete else ""))

    def pack(kind, body):
        return b"G9S1" + struct.pack("<I", len(body)) + bytes((kind,)) + bytes(7) + body

    def typed(kind, generation, seq, key=0, possible=0, boundary=0, deadline=5_000_000_010):
        raw = bytearray(80)
        raw[:4] = b"G9I1"
        raw[4:8] = bytes((kind, 1 if key else 0)) + struct.pack("<H", key)
        struct.pack_into("<QQQ", raw, 8, generation, 7 if kind != 1 else 1, seq)
        struct.pack_into("<Q", raw, 64, deadline)
        if kind != 1:
            raw[32:37] = bytes((2 if kind == 0x81 else 0, 0, boundary, 0, kind == 0x90))
            struct.pack_into("<QQQ", raw, 40, possible, 40 if kind == 0x90 else 30, 41 if kind == 0x90 else 31)
        return bytes(raw)

    rows = []
    for index, name in enumerate(CASES):
        root = base / name
        root.mkdir(parents=True)
        no_arm = name in ("pre-arm", "arm-focus")
        generation = 1 if name == "api-cancel" else 100907
        edges = [] if no_arm else [[42, True], [30, True]]
        if not no_arm and name != "focus-loss":
            edges += [[30, False], [42, False]]
        row = dict(case=name, child_pid=1000 + index, child_exit=EXITS[index],
                   launcher_exit=17 if name == "parent-death" else 0, native_edges=len(edges),
                   capture_batches=0 if no_arm else 1, human_edges=0, target_survived=True,
                   program_clean=name != "focus-loss", lease_clean=name not in ("focus-loss", "pre-arm"),
                   retained_mask=MASK if name == "focus-loss" else 0)
        data = {"receipt.json": json.dumps(row).encode(), "native-edges.json": json.dumps(edges).encode(),
                "caps": f"{row['child_pid']} 40 44 0".encode(), "continue": b"1", "launcher.stderr": b"",
                "launcher.stdout": tests(LAUNCHER, complete=name != "parent-death").encode()}
        if name != "parent-death":
            data["result"] = f"{row['child_exit']} {row['capture_batches']} 0".encode()
        else:
            data["capture-pipe"] = b"48"
        if name != "pre-arm":
            data["active-session.p09"] = b"PNP09S01A" if name == "focus-loss" else b"PNP09S01C"
        if name == "api-cancel":
            data["prepared-api"] = b"1"
        else:
            data["prepared.bin"] = pack(1, struct.pack("<QQII", generation, 1234, 5678, 9012) + MAPPING)
        if name in ("lost-ack", "watchdog"):
            data["launcher-alive-after-cleanup"] = b"1"
        if not no_arm:
            data["target-down"] = b"1"
            data["armed.bin"] = pack(3, struct.pack("<QQQQ", generation, generation, 7, 10))
            data["shift-down.bin"] = pack(5, typed(0x81, generation, 1, 42, SHIFT))
            data["capture-00000000000000000001.bin"] = pack(6, struct.pack("<QQQQQ", generation, generation, 7, 1, 20) + bytes(8))
            if name != "lost-ack":
                data["note-down.bin"] = pack(5, typed(0x81, generation, 2, 30, MASK))
                cause = {"api-cancel": 1, "parent-death": 2, "watchdog": 3, "focus-loss": 6}[name]
                clean = name != "focus-loss"
                final = struct.pack("<Q", generation) + bytes((cause, name == "api-cancel", clean, clean, 0)) + bytes(3)
                final += struct.pack("<Q", 1) + bytes(8)
                final += typed(0x90, generation, 2, possible=0 if clean else MASK, boundary=1 if clean else 20,
                               deadline=2_000_000_030)
                data["terminal.bin"] = pack(7, final)
        elif name == "pre-arm":
            data["pre-arm-refused.bin"] = pack(8, typed(1, generation, 1, 30, deadline=(1 << 64) - 1))
        else:
            message = "Окно утратило фокус.".encode("utf-8")
            data["arm-refused.bin"] = pack(9, struct.pack("<Q", generation) + bytes((10, 1, 0, 0))
                                            + struct.pack("<HH", len(message), 0) + message)
        for file, raw in data.items():
            (root / file).write_bytes(raw)
        rows.append(row)
    return tests(NATIVE, "\n" + "".join("PN_G9H1_NATIVE_CASE " + json.dumps(row) + "\n" for row in rows))


def reader_negative_checks():
    """Reject corrupt evidence without claiming that synthetic data ran natively."""
    count = 0
    with tempfile.TemporaryDirectory(prefix="pianino-g9h1-reader-") as tmp:
        root = Path(tmp) / "cases"
        text = synthetic_cases(root)
        read_cases(text, root)

        def refused(changed=text):
            nonlocal count
            try:
                read_cases(changed, root)
            except (ValueError, OSError, KeyError, TypeError):
                count += 1
                return
            raise ValueError("G9H1 reader accepted corrupted evidence")

        for changed in (text.replace("running 1 test", "running 0 tests"),
                        text.replace("1 passed", "0 passed"), text + text,
                        text.replace('"human_edges": 0', '"human_edges": 1', 1),
                        text.replace('"case": "pre-arm"', '"case": "arm-focus"', 1)):
            refused(changed)
        mutations = (
            ("api-cancel/armed.bin", 16 + 16, 0),
            ("api-cancel/armed.bin", 9, 1),
            ("parent-death/prepared.bin", 16 + 8, 0),
            ("parent-death/prepared.bin", 16 + 24 + 121, 1),
            ("pre-arm/pre-arm-refused.bin", 0, ord("P")),
            ("arm-focus/arm-refused.bin", 16 + 8, 1),
            ("arm-focus/arm-refused.bin", 16 + 9, 0),
            ("arm-focus/arm-refused.bin", 16 + 10, 1),
            ("arm-focus/arm-refused.bin", 16 + 11, 1),
            ("arm-focus/arm-refused.bin", 16 + 12, 0),
            ("arm-focus/arm-refused.bin", 16 + 13, 3),
            ("arm-focus/arm-refused.bin", 16 + 16, 255),
            ("arm-focus/arm-refused.bin", 16 + 16, 0),
            ("api-cancel/shift-down.bin", 16 + 32, 1),
            ("api-cancel/note-down.bin", 16 + 6, 31),
            ("api-cancel/note-down.bin", 16 + 24, 1),
            ("api-cancel/note-down.bin", 16 + 64, 0),
            ("api-cancel/note-down.bin", 16 + 40 + 3, 0),
            ("watchdog/capture-00000000000000000001.bin", 16 + 24, 2),
            ("watchdog/capture-00000000000000000001.bin", 16 + 32, 1),
            ("watchdog/capture-00000000000000000001.bin", 16 + 40, 1),
            ("watchdog/terminal.bin", 16 + 16, 0),
            ("parent-death/terminal.bin", 16 + 8, 1),
            ("focus-loss/terminal.bin", 16 + 10, 1),
            ("focus-loss/terminal.bin", 16 + 11, 1),
            ("focus-loss/terminal.bin", 16 + 32 + 40 + 3, 0),
            ("api-cancel/terminal.bin", 16 + 32 + 4, 0x81),
            ("api-cancel/terminal.bin", 16 + 32 + 24, 0),
            ("api-cancel/terminal.bin", 16 + 13, 1),
            ("api-cancel/terminal.bin", 16 + 12, 1),
            ("api-cancel/terminal.bin", 16 + 32 + 71, 255),
            ("api-cancel/terminal.bin", 16 + 32 + 35, 3),
            ("api-cancel/terminal.bin", 16 + 32 + 56, 1),
            ("watchdog/capture-00000000000000000001.bin", 16 + 32, 41),
            ("api-cancel/terminal.bin", 16 + 32 + 34, 2),
            ("focus-loss/terminal.bin", 16 + 32 + 34, 2),
        )
        for file, offset, value in mutations:
            path = root / file
            original = path.read_bytes()
            changed = bytearray(original)
            require(changed[offset] != value, "negative control did not mutate bytes")
            changed[offset] = value
            path.write_bytes(changed)
            try:
                refused()
            finally:
                path.write_bytes(original)
        for file, data in (
            ("focus-loss/native-edges.json", b"[[42,true],[30,true],[30,false],[42,false]]"),
            ("focus-loss/active-session.p09", b"PNP09S01C"),
            ("parent-death/result", b"0 1 0"),
            ("lost-ack/note-down.bin", (root / "watchdog/note-down.bin").read_bytes()),
            ("lost-ack/terminal.bin", (root / "watchdog/terminal.bin").read_bytes()),
            ("watchdog/capture-00000000000000000002.bin", (root / "watchdog/capture-00000000000000000001.bin").read_bytes()),
            ("pre-arm/active-session.p09", b"PNP09S01C"),
            ("api-cancel/caps", b"9999 40 44 0"),
        ):
            path = root / file
            original = path.read_bytes() if path.exists() else None
            path.write_bytes(data)
            try:
                refused()
            finally:
                if original is None:
                    path.unlink()
                else:
                    path.write_bytes(original)
        path = root / "watchdog/capture-00000000000000000001.bin"
        original = path.read_bytes()
        path.unlink()
        try:
            refused()
        finally:
            path.write_bytes(original)
        retired = {}
        for case in ("api-cancel", "parent-death", "watchdog"):
            path = root / case / "terminal.bin"
            retired[path] = path.read_bytes()
            changed = bytearray(retired[path])
            changed[16 + 32 + 34] = 20
            path.write_bytes(changed)
        try:
            read_cases(text, root)
            path = root / "watchdog/terminal.bin"
            original = path.read_bytes()
            changed = bytearray(original)
            struct.pack_into("<Q", changed, 16 + 32 + 40, MASK)
            path.write_bytes(changed)
            try:
                refused()
            finally:
                path.write_bytes(original)
            path = root / "watchdog/native-edges.json"
            original = path.read_bytes()
            path.write_bytes(b"[[42,true],[30,true],[30,false]]")
            try:
                refused()
            finally:
                path.write_bytes(original)
        finally:
            for path, original in retired.items():
                path.write_bytes(original)
    return count


def source_paths():
    paths = {Path(__file__).resolve(), ROOT / ".github/workflows/pianino-game-assist-supervisor.yml",
             ROOT / "rust/Cargo.toml", ROOT / "rust/Cargo.lock", ROOT / "rust/rust-toolchain.toml",
             ROOT / "rust/.cargo/config.toml"}
    for folder in (ROOT / "rust/crates", ROOT / "rust/vendor"):
        paths.update(folder.rglob("*.rs"))
        paths.update(folder.rglob("Cargo.toml"))
    return sorted(paths)


def source_hashes(paths):
    return {path.relative_to(ROOT).as_posix(): digest(path) for path in paths}


def run(command, output, timeout, env=None, expected=None):
    with output.open("wb") as stream:
        outcome = subprocess.run(command, cwd=ROOT / "rust", stdout=stream,
                                 stderr=subprocess.STDOUT, env=env, timeout=timeout)
    require(outcome.returncode == 0, f"command exited {outcome.returncode}: {output.name}")
    text = output.read_text(encoding="utf-8", errors="replace")
    if expected is not None:
        check_tests(text, expected)
    return text


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    parser.add_argument("--commit")
    parser.add_argument("--rust-only", action="store_true")
    parser.add_argument("--self-test-only", action="store_true")
    parser.add_argument("--allow-dirty", action="store_true")
    parser.add_argument("--cargo", default=os.environ.get("CARGO", "cargo"))
    args = parser.parse_args()
    if args.self_test_only:
        print(f"G9H1_READER_NEGATIVES_PASS checks={reader_negative_checks()} native_executed=false")
        return
    require(args.output is not None and args.commit is not None, "output and exact source commit are required")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    evidence = dict(schema="pianino.game-assist.supervisor.v1", source_commit=args.commit, passed=False,
                    native_executed=False, physical_keyboard=False, physical_game=False,
                    live_integration=False, production_acceptance=False, same_child_scoring=False,
                    normal_completion_supported=False, scope="independent production child with owned test receivers")
    try:
        require(re.fullmatch(r"[0-9a-f]{40}", args.commit), "full source commit required")
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
        require(head == args.commit, "checked-out source differs from requested commit")
        dirty = subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip()
        evidence["working_tree_modified"] = bool(dirty)
        require(args.allow_dirty or not dirty, "native proof requires exact committed source")
        require(args.rust_only or os.name == "nt", "native proof requires Windows")
        paths = source_paths()
        before = source_hashes(paths)
        evidence["source_sha256"] = before
        evidence["reader_negative_checks"] = reader_negative_checks()
        base = [args.cargo, "test", "--frozen", "-p", "pianino-neon", "--lib"]
        owner = OWNER if args.rust_only else OWNER | {NATIVE_LEASE}
        for label, prefix, expected in (("protocol", PREFIX + "tests::", PROTOCOL),
                                         ("owner", PREFIX + "owner::tests::", owner)):
            command = [*base, prefix, "--", "--nocapture", "--test-threads=1"]
            evidence[label + "_command"] = command
            run(command, output / (label + ".txt"), 600, expected=expected)
            evidence[label + "_tests_passed"] = len(expected)
        if not args.rust_only:
            command = [args.cargo, "build", "--frozen", "-p", "pianino-neon", "--bin", "pianino-neon"]
            evidence["build_command"] = command
            run(command, output / "build.txt", 600)
            target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
            if not target.is_absolute():
                target = ROOT / "rust" / target
            executable = (target / "debug/pianino-neon.exe").resolve()
            require(executable.is_file(), "built production helper is absent")
            before_exe = digest(executable)
            native = output / "native"
            native.mkdir()
            env = dict(os.environ, PIANINO_GAME_SUPERVISOR_EXE=str(executable),
                       PIANINO_GAME_SUPERVISOR_ARTIFACTS=str(native))
            command = [*base, NATIVE, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
            evidence["native_command"] = command
            evidence["executable_sha256"] = before_exe
            evidence["native_attempted"] = True
            text = run(command, output / "native.txt", 180, env, {NATIVE})
            evidence["native_cases"] = read_cases(text, native / "cases")
            require(digest(executable) == before_exe, "production helper changed during native observation")
            evidence["native_executed"] = True
        require(source_paths() == paths and source_hashes(paths) == before, "source changed during verification")
        require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() == args.commit,
                "checked-out commit changed during verification")
        require(args.allow_dirty or not subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True).strip(),
                "verification changed committed source")
        evidence["source_unchanged"] = True
        evidence["passed"] = True
        print("G9H1_" + ("NATIVE_PASS" if evidence["native_executed"] else "CORE_PASS"),
              f"protocol={len(PROTOCOL)} owner={len(owner)} cases={len(evidence.get('native_cases', []))} commit={args.commit}")
    except BaseException:
        evidence["failure"] = traceback.format_exc()
        raise
    finally:
        evidence["files_sha256"] = {path.relative_to(output).as_posix(): digest(path)
                                     for path in sorted(output.rglob("*")) if path.is_file() and path.name != "evidence.json"}
        (output / "evidence.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
