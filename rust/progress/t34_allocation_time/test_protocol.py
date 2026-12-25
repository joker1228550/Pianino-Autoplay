"""Refuse observations that cannot prove the actual native invocation."""
import unittest

import allocation_protocol as p

NONCE = "12" * 16


def raw_entry(api="NtCreateEvent", tid=20, rcx=0x4000, rdx=0, r8=0, r9=0, flags=0):
    return (f'{p.tag(NONCE, "ENTRY")} {api} a {tid:x} 1000 7000 {rcx:x} {rdx:x} '
            f'{r8:x} {r9:x} 0 0 {flags:x} 8000\n').encode()


def entry(**args):
    return p.parse_entry(raw_entry(**args), NONCE, 10)


def raw_return(api="NtCreateEvent", status=0, handle=0x44, tid=20, rsp=0x1008, rip=0x8000, read=1):
    return (f'{p.tag(NONCE, "RETURN")} {api} a {tid:x} {rsp:x} {rip:x} {status:x} {read:x} {handle:x}\n').encode()


def stack(count=20, terminal=True):
    rows = [p.tag(NONCE, "STACK"), " # Child-SP RetAddr Call Site"]
    rows += [f'{i:02x} {0x1000 + i * 32:016x} {0 if terminal and i == count - 1 else 0x8000 + i:016x} fixture!frame{i}'
             for i in range(count)]
    return ("\n".join(rows) + "\n").encode()


class NativeProtocol(unittest.TestCase):
    def test_real_entry_and_successful_return_are_paired(self):
        observed = entry()
        returned = p.parse_return(raw_return(), NONCE, observed)
        self.assertTrue(returned["success"])
        self.assertEqual(returned["handle"], 0x44)

    def test_command_echo_is_not_an_observation(self):
        with self.assertRaises(ValueError):
            p.parse_entry(b'.printf "' + raw_entry().rstrip() + b'"\n', NONCE, 10)

    def test_foreign_pid_nonce_and_repeated_entry_are_refused(self):
        for raw, nonce, pid in [(raw_entry(), NONCE, 11), (raw_entry(), "34" * 16, 10),
                                (raw_entry() * 2, NONCE, 10)]:
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                p.parse_entry(raw, nonce, pid)

    def test_wrong_thread_stack_or_address_cannot_consume_return(self):
        for changed in ({"tid": 21}, {"rsp": 0x1010}, {"rip": 0x8001}):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                p.parse_return(raw_return(**changed), NONCE, entry())

    def test_failed_call_never_dereferences_or_invents_output_handle(self):
        observed = entry()
        failure = p.parse_return(raw_return(status=0xc00000f2, read=0, handle=0), NONCE, observed)
        self.assertFalse(failure["success"])
        for args in ({"read": 1, "handle": 0x44}, {"read": 0, "handle": 0x44}):
            with self.subTest(args=args), self.assertRaises(ValueError):
                p.parse_return(raw_return(status=0xc00000f2, **args), NONCE, observed)

    def test_success_with_null_handle_is_refused(self):
        with self.assertRaises(ValueError):
            p.parse_return(raw_return(handle=0), NONCE, entry())

    def test_close_has_no_output_pointer(self):
        observed = entry(api="NtClose", rcx=0x44)
        result = p.parse_return(raw_return(api="NtClose", read=0, handle=0), NONCE, observed)
        self.assertFalse(result["out_read"])

    def test_extended_live_stack_retains_all_observed_frames(self):
        observed = p.parse_stack(stack(), NONCE, entry())
        self.assertEqual(observed["observed_frames"], 20)
        self.assertEqual(observed["frames"][1]["pc"], 0x8000)
        self.assertFalse(observed["symbol_ownership_proven"])

    def test_depth_cap_without_terminator_is_refused(self):
        with self.assertRaisesRegex(ValueError, "depth limit"):
            p.parse_stack(stack(64, False), NONCE, entry())

    def test_short_truncated_stack_is_not_mislabeled_complete(self):
        with self.assertRaisesRegex(ValueError, "termination"):
            p.parse_stack(stack(14, False), NONCE, entry())

    def test_unwind_warning_overflow_and_nonmonotonic_stack_are_refused(self):
        invalid = [stack() + b'WARNING: Stack unwind information not available\n', stack(65),
                   stack().replace(b'0000000000001020', b'0000000000001000')]
        for raw in invalid:
            with self.subTest(raw=raw[:60]), self.assertRaises(ValueError):
                p.parse_stack(raw, NONCE, entry())

    def test_64_complete_frames_are_not_silently_reduced(self):
        self.assertEqual(p.parse_stack(stack(64), NONCE, entry())["observed_frames"], 64)

    def test_missing_native_export_is_explicit_refusal(self):
        with self.assertRaises(ValueError):
            p.parse_entry(raw_entry() + b"Couldn't resolve error at ntdll!NtCreateEvent\n", NONCE, 10)

    def test_commands_use_only_hardware_and_persistent_conditional_return(self):
        created = p.entry_command(NONCE, "NtCreateEvent", 20)
        returned = p.return_command(NONCE, entry())
        self.assertTrue(created.startswith("ba0 e1 ntdll!NtCreateEvent"))
        self.assertIn("@$tid == 0x14", created)
        self.assertTrue(returned.startswith("ba3 e1 0x8000"))
        self.assertIn("@rsp == 0x1008", returned)
        self.assertIn("@$tpid == 0xa", returned)
        self.assertIn(".else { gc; }", returned)
        self.assertNotIn("/1", returned)
        self.assertNotIn("bp ", returned)

    def test_boolean_tid_and_oversized_tracking_set_are_refused(self):
        for tid, handles in [(True, ()), (20, list(range(1, 130)))]:
            with self.subTest(tid=tid), self.assertRaises(ValueError):
                p.entry_command(NONCE, "NtClose", tid, handles)


class IndependentFixtureReadback(unittest.TestCase):
    def test_independent_child_handle_and_status_must_match_native_return(self):
        from calibrate import validate_fixture
        observed = entry()
        returned = p.parse_return(raw_return(), NONCE, observed)
        row = {"ok": True, "ordinal": 1, "op": "create", "tid": 20, "status": 0, "handle": 0x44}
        validate_fixture(row, observed, returned)
        for key, value in (("handle", 0x48), ("tid", 21), ("status", 1), ("status", False), ("op", "duplicate")):
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate_fixture(dict(row, **{key: value}), observed, returned)

    def test_close_source_label_requires_observed_native_flag(self):
        from calibrate import validate_fixture
        observed = entry(api="NtDuplicateObject", rcx=p.U64, rdx=0x44, r8=p.U64, r9=0x5000, flags=2)
        returned = p.parse_return(raw_return(api="NtDuplicateObject", handle=0x48), NONCE, observed)
        with self.assertRaisesRegex(ValueError, "options"):
            validate_fixture({"ok": True, "ordinal": 2, "op": "close_source", "tid": 20, "status": 0, "handle": 0x48}, observed, returned)


if __name__ == "__main__":
    unittest.main()
