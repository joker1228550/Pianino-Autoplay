"""Deterministic negative controls; these do not stand in for Windows CDB."""
import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from binding import (ARCHIVE_BYTES, ARCHIVE_SHA, ARTIFACT, ARTIFACT_NAME,
                     PRODUCT, RUN)
from controller import OwnedProcess, debugger_environment
from prepare import metadata_ok
from protocol import (MAX_PHASE_BYTES, commands, complete, markers,
                      parse_frame, require_helper_trace)
from receipt import expected_labels, raw_file, verify

NONCE = "1234567890abcdef" * 2
PID = 0x1234


def frame(body, phase="sample", ordinal=1, pid=PID):
    begin, target, end = markers(NONCE, ordinal, phase)
    # Prompt echoes deliberately contain both tokens before genuine output.
    return (f"0:001> .echo {begin}\r\n{begin}\r\n"
            f'0:001> .printf "{target} %x\\n", @$tpid\r\n'
            f"{target} {pid:x}\r\n{body}\r\n"
            f"0:001> .echo {end}\r\n{end}\r\n0:001> ").encode()


OPEN = ("Handle = 0x00000000000000a0 - OPEN\r\n"
        "Thread ID = 0x10, Process ID = 0x1234\r\n"
        "00007ff9`70000123: KERNELBASE!CreateEventW+0x18\r\n"
        "00007ff8`10000456: helper+0x456\r\n"
        "Handle a0\r\n  Type          Event")
CLOSED = ("Handle 0xA0 - CLOSE:\r\n"
          "0x00007ff970000123: KERNELBASE!CloseHandle+0x18\r\n"
          "Handle 0xA0 - OPEN:\r\n"
          "0x00007ff810000456: helper+0x456\r\n"
          "Handle b4\r\n  Type          Event")


class Frames(unittest.TestCase):
    def parse(self, raw=None):
        return parse_frame(raw if raw is not None else frame(OPEN), NONCE, 1, "sample", PID)

    def test_actual_command_echo_does_not_complete_output(self):
        _, _, end = markers(NONCE, 1, "sample")
        raw = f"0:001> .echo {end}\r\n".encode()
        self.assertFalse(complete(raw, NONCE, 1, "sample"))
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.parse(raw)

    def test_real_output_with_prompt_and_64_bit_stack(self):
        data = self.parse()
        self.assertTrue(complete(frame(OPEN), NONCE, 1, "sample"))
        self.assertEqual(data["handle_types"], {"160": "Event"})
        self.assertEqual(data["records"][0]["stack"][0]["address"], 0x7ff970000123)
        self.assertEqual(data["records"][0]["operation"], "OPEN")
        self.assertFalse(data["root_cause_proven"])

    def test_retained_native_multiword_types_preserve_every_existing_stack_and_handle(self):
        folder = Path(__file__).with_name("fixtures")
        expected = json.loads((folder / "after_client_exit.json").read_text())
        raw = (folder / "after_client_exit.raw").read_bytes()
        self.assertEqual(len(raw), expected["raw_bytes"])
        self.assertEqual(hashlib.sha256(raw).hexdigest(), expected["raw_sha256"])
        data = parse_frame(raw, expected["nonce"], expected["ordinal"], expected["phase"], expected["pid"])
        self.assertEqual(len(data["records"]), expected["record_count"])
        self.assertEqual(hashlib.sha256(json.dumps(data["records"], sort_keys=True,
            separators=(",", ":")).encode()).hexdigest(), expected["records_sha256"])
        for handle, kind in expected["prior_handle_types"].items():
            self.assertEqual(data["handle_types"][handle], kind)
        added = {k: v for k, v in data["handle_types"].items() if k not in expected["prior_handle_types"]}
        self.assertEqual(added, {str(h): expected["added_type"] for h in expected["added_handles"]})
        self.assertEqual(len(data["handle_types"]), expected["full_handle_count"])

    def test_redirected_prompt_without_command_echo_is_supported(self):
        raw = frame(OPEN)
        begin, target, end = markers(NONCE, 1, "sample")
        for line in (begin, f"{target} {PID:x}", end):
            raw = raw.replace(("\r\n" + line + "\r\n").encode(),
                              ("\r\n0:001> " + line + "\r\n").encode())
        self.assertTrue(complete(raw, NONCE, 1, "sample"))
        self.assertEqual(self.parse(raw)["handle_types"], {"160": "Event"})

    def test_helper_open_and_close_are_both_required(self):
        opened, closed = self.parse(), self.parse(frame(CLOSED))
        require_helper_trace(opened, closed, 160)
        with self.assertRaisesRegex(ValueError, "CLOSE"):
            require_helper_trace(opened, opened, 160)
        with self.assertRaisesRegex(ValueError, "Event"):
            require_helper_trace(closed, closed, 160)

    def test_raw_handle_reuse_keeps_open_close_order(self):
        body = CLOSED + "\r\nHandle 0xA0 - OPEN:\r\n0x00007ff810000789: helper+0x789"
        data = self.parse(frame(body))
        self.assertEqual([r["operation"] for r in data["records"]], ["CLOSE", "OPEN", "OPEN"])
        self.assertEqual([r["handle"] for r in data["records"]], [160, 160, 160])

    def test_helper_empty_stack_cannot_be_called_a_trace(self):
        empty = self.parse(frame("Handle a0 - OPEN:\r\nHandle a0\r\nType Event"))
        with self.assertRaisesRegex(ValueError, "OPEN stack"):
            require_helper_trace(empty, self.parse(frame(CLOSED)), 160)

    def test_foreign_pid_rejected(self):
        with self.assertRaisesRegex(ValueError, "PID"):
            self.parse(frame(OPEN, pid=PID + 1))

    def test_replayed_nonce_rejected(self):
        with self.assertRaisesRegex(ValueError, "frame"):
            self.parse(frame(OPEN).replace(NONCE.encode(), b"f" * 32))

    def test_replayed_ordinal_or_phase_rejected(self):
        for raw in (frame(OPEN, ordinal=2), frame(OPEN, phase="other")):
            with self.subTest(raw=raw[:40]), self.assertRaisesRegex(ValueError, "frame"):
                self.parse(raw)

    def test_missing_or_duplicate_target_identity_rejected(self):
        _, target, _ = markers(NONCE, 1, "sample")
        for body in (frame(OPEN).replace(f"{target} {PID:x}\r\n".encode(), b""),
                     frame(OPEN + f"\r\n{target} {PID:x}")):
            with self.subTest(body=body[:40]), self.assertRaisesRegex(ValueError, "PID"):
                self.parse(body)

    def test_duplicate_end_rejected(self):
        _, _, end = markers(NONCE, 1, "sample")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.parse(frame(OPEN) + ("\r\n" + end + "\r\n").encode())

    def test_truncation_rejected(self):
        raw = frame(OPEN)
        _, _, end = markers(NONCE, 1, "sample")
        with self.assertRaisesRegex(ValueError, "incomplete"):
            self.parse(raw[:raw.rfind(end.encode())])

    def test_disabled_tracing_and_unknown_extension_rejected(self):
        for error in ("Handle tracing is not enabled", "No export htrace found",
                      "Syntax error at '!htrace -diff'"):
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, "command failed"):
                self.parse(frame(error))

    def test_unresolved_symbols_are_preserved_as_unknown(self):
        raw = frame(OPEN.replace("KERNELBASE!CreateEventW+0x18", "<unknown>"))
        self.assertEqual(self.parse(raw)["records"][0]["stack"][0]["text"], "<unknown>")

    def test_duplicate_current_handle_is_not_merged(self):
        with self.assertRaisesRegex(ValueError, "duplicate current handle"):
            self.parse(frame(OPEN + "\r\nHandle a0\r\nType Thread"))

    def test_missing_and_unbounded_types_cannot_be_silently_omitted(self):
        for body in ("Handle a0\r\nHandle b0\r\nType Event", "Handle a0"):
            with self.subTest(body=body), self.assertRaisesRegex(ValueError, "type is missing"):
                self.parse(frame(body))
        for kind in ("A" * 65, "ALPC\tPort", "Event\x00", ""):
            with self.subTest(kind=kind), self.assertRaisesRegex(ValueError, "invalid current handle type"):
                self.parse(frame("Handle a0\r\nType " + kind))

    def test_phase_and_stack_bounds(self):
        with self.assertRaisesRegex(ValueError, "byte bound"):
            self.parse(b"x" * (MAX_PHASE_BYTES + 1))
        with self.assertRaisesRegex(ValueError, "depth bound"):
            self.parse(frame("Handle a0 - OPEN:\r\n" + "0x00007ff810000456: helper+0x456\r\n" * 65))

    def test_oversized_native_handle_rejected(self):
        with self.assertRaisesRegex(ValueError, "invalid traced handle"):
            self.parse(frame("Handle 0x10000000000000000 - OPEN:"))

    def test_command_identity_cannot_inject_cdb_commands(self):
        for nonce, phase, body in (("a" * 31, "phase", ["lm"]),
                                   (NONCE, "phase;qd", ["lm"]),
                                   (NONCE, "phase", ["lm\nqd"])):
            with self.subTest(phase=phase), self.assertRaises(ValueError):
                commands(nonce, 1, phase, body)


class BreakGuard(unittest.TestCase):
    def test_debugger_environment_removes_implicit_lookup_paths(self):
        source = {"_NT_SYMBOL_PATH": "srv*https://symbols.invalid",
                  "_nt_alt_symbol_path": "srv*https://alternate.invalid",
                  "_Nt_Executable_Image_Path": "https://images.invalid",
                  "PATH": "local-tools", "SystemRoot": "C:\\Windows", "TEMP": "scratch"}
        before = source.copy()
        self.assertEqual(debugger_environment(source),
                         {"PATH": "local-tools", "SystemRoot": "C:\\Windows", "TEMP": "scratch"})
        self.assertEqual(source, before)

    def target(self, attached=True):
        calls = []
        owned = OwnedProcess.__new__(OwnedProcess)
        owned.handle = 7
        owned.debugged = lambda: attached
        owned.break_process = lambda handle: calls.append(handle) or 1
        debugger = type("Debugger", (), {"poll": lambda self: None})()
        return owned, debugger, calls

    def test_no_break_api_without_attached_debugger(self):
        owned, debugger, calls = self.target(False)
        with self.assertRaisesRegex(ValueError, "live owned debugger"):
            owned.interrupt(debugger)
        self.assertEqual(calls, [])

    def test_no_break_api_after_debugger_exit(self):
        owned, debugger, calls = self.target()
        debugger.poll = lambda: 0
        with self.assertRaisesRegex(ValueError, "live owned debugger"):
            owned.interrupt(debugger)
        self.assertEqual(calls, [])

    def test_guarded_break_uses_only_retained_handle(self):
        owned, debugger, calls = self.target()
        owned.interrupt(debugger)
        self.assertEqual(calls, [7])


class Bindings(unittest.TestCase):
    def test_exact_retained_actions_metadata(self):
        data = {"id": ARTIFACT, "name": ARTIFACT_NAME, "size_in_bytes": ARCHIVE_BYTES,
                "digest": "sha256:" + ARCHIVE_SHA, "expired": False,
                "workflow_run": {"id": RUN, "head_sha": PRODUCT}}
        metadata_ok(data)
        for key, value in (("id", ARTIFACT + 1), ("size_in_bytes", ARCHIVE_BYTES + 1),
                           ("expired", True), ("digest", "sha256:" + "0" * 64)):
            altered = copy.deepcopy(data)
            altered[key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "metadata"):
                metadata_ok(altered)
        altered = copy.deepcopy(data)
        altered["workflow_run"]["head_sha"] = "0" * 40
        with self.assertRaises(ValueError):
            metadata_ok(altered)

    def test_matched_workload_has_fifty_actual_close_commands(self):
        for replaced in (False, True):
            sessions = expected_labels(replaced)
            self.assertEqual(len(sessions), 2 if replaced else 1)
            self.assertEqual(sum(label.startswith("close_") for s in sessions for label in s), 50)
            self.assertTrue(all(s[-1] == "client_quit" for s in sessions))
            if replaced:
                self.assertEqual(sessions[1][0], "owner_bind_26")

    def test_unavailable_cannot_pass_independent_reader(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            (root / "result.json").write_text(json.dumps({"schema": "pianino.t34-htrace.v2",
                                                        "status": "unavailable"}))
            with self.assertRaisesRegex(ValueError, "unavailable"):
                verify(root, root, root, PRODUCT)

    def test_raw_evidence_path_cannot_escape(self):
        for name in ("../secret", "/secret", "C:/secret", "..\\secret"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "unsafe"):
                raw_file(Path("."), name, 1024)


if __name__ == "__main__":
    unittest.main()
