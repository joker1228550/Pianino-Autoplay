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


class ObservedRuntimeBoundary(unittest.TestCase):
    def test_refused_pending_invocation_keeps_actual_generation_and_live_ledger(self):
        from calibrate import journal_ledger
        from ledger import Ledger
        ledger = Ledger(10, 0x123456789, 20)
        observed = entry()
        ledger.begin(observed, p.parse_stack(stack(), NONCE, observed))
        report = {"status": "unsupported", "strict_T34_accepted": False}
        journal_ledger(report, ledger)
        self.assertEqual(report["process_creation_filetime"], 0x123456789)
        self.assertEqual(report["ledger"]["pending_ordinal"], 1)
        self.assertEqual(report["ledger"]["events"][0]["state"], "entered")
        self.assertEqual(report["status"], "unsupported")
        self.assertFalse(report["strict_T34_accepted"])
        ledger.finish(p.parse_return(raw_return(), NONCE, observed))
        self.assertIsNone(report["ledger"]["events"][0]["return"])
        self.assertFalse(report["ledger"]["strict_T34_accepted"])

    def test_explicit_handle_trace_state_requires_its_actual_acknowledgement(self):
        p.htrace_acknowledged(b"0:000> Handle tracing disabled.\n", False)
        p.htrace_acknowledged(b"0:000> Handle tracing enabled.\nHandle tracing information snapshot successfully taken.\n", True)

    def test_echoed_missing_repeated_or_conflicting_trace_ack_is_refused(self):
        for raw in (b".echo Handle tracing disabled.\n", b"command completed\n",
                    b"Handle tracing disabled.\nHandle tracing disabled.\n",
                    b"Handle tracing disabled.\nHandle tracing enabled.\n",
                    b"Handle tracing enabled.\n"):
            with self.subTest(raw=raw), self.assertRaisesRegex(ValueError, "acknowledgement"):
                p.htrace_acknowledged(raw, False)

    def test_masm_guard_predicates_do_not_use_cpp_boolean_operators(self):
        commands = [p.return_command(NONCE, entry()),
                    p.entry_command(NONCE, "NtClose", 20, (0x44, 0x48)),
                    p.entry_command(NONCE, "NtDuplicateObject", 20, (0x44, 0x48))]
        for command in commands:
            with self.subTest(command=command):
                self.assertNotIn("&&", command)
                self.assertNotIn("||", command)
        self.assertIn(") and (", commands[0])
        self.assertTrue(all(") or (" in command for command in commands[1:]))

    def test_every_hardware_arm_binds_the_masm_evaluator(self):
        for handles in ((), (0x44, 0x48)):
            commands = p.arm_commands(NONCE, 20, handles)
            self.assertEqual(commands[:2], [".expr /s masm", "bc *"])
            self.assertEqual(commands[2:-1], [p.entry_command(NONCE, api, 20, handles) for api in p.APIS])
            self.assertEqual(commands[-1], "bl")

    def test_actual_numeric_expression_error_is_not_command_completion(self):
        actual = b"0:000> Numeric expression missing from '& (@$tid == 0x1198) && (@rsp == 0x647553f300))'\n"
        raw = (p.tag(NONCE, "BEGIN") + " 1\n").encode() + actual + (p.tag(NONCE, "END") + " 1\n").encode()
        with self.assertRaisesRegex(ValueError, "unsupported"):
            p.command_frame(raw, NONCE, 1)

    def test_fixture_wait_reports_native_error_before_waiting_for_output(self):
        from calibrate import Fixture
        from unittest.mock import Mock
        fixture = Fixture.__new__(Fixture)
        fixture.lines = Mock()
        actual = b"0:000> Numeric expression missing from '& (@$tid == 0x1198)'\n"
        with self.assertRaisesRegex(ValueError, "Numeric expression missing"):
            fixture.receive(check=lambda: p.check_native(actual))
        fixture.lines.get.assert_not_called()

    def test_native_stop_wait_reports_expression_error_without_a_deadline(self):
        from calibrate import Debugger
        from types import SimpleNamespace
        from unittest.mock import Mock
        import threading
        debugger = Debugger.__new__(Debugger)
        condition = threading.Condition()
        condition.wait = Mock(side_effect=AssertionError("must fail before waiting"))
        debugger.control = SimpleNamespace(condition=condition, reader_error=None,
            buffer=bytearray(b"0:000> Numeric expression missing from '& (@$tid == 0x1198)'\n"))
        with self.assertRaisesRegex(ValueError, "Numeric expression missing"):
            debugger.wait(0, lambda raw: False, "native return")
        condition.wait.assert_not_called()

    def test_live_stack_requests_physical_frames_before_the_stack_marker(self):
        commands = p.stack_commands(NONCE)
        self.assertEqual(commands, [".inline 0", ".echo " + p.tag(NONCE, "STACK"), "knL 0x40"])

    def test_inline_display_cannot_be_admitted_as_a_physical_frame(self):
        raw = stack(3).decode().splitlines()
        raw.insert(3, "01 (Inline Function) --------`-------- allocation_fixture!invoke_main+0x22")
        raw[4] = "02" + raw[4][2:]
        raw[5] = "03" + raw[5][2:]
        with self.assertRaisesRegex(ValueError, "ordinal/depth"):
            p.parse_stack(("\n".join(raw) + "\n").encode(), NONCE, entry())

    def test_printf_newline_survives_the_outer_breakpoint_command_layer(self):
        import json
        import re
        commands = [p.entry_command(NONCE, api, 20) for api in p.APIS]
        commands += [p.return_command(NONCE, entry()),
                     p.return_command(NONCE, entry(api="NtClose", rcx=0x44)),
                     p.return_command(NONCE, entry(api="NtDuplicateObject", rcx=p.U64,
                                                  rdx=0x44, r8=p.U64, r9=0x5000))]
        for command in commands:
            with self.subTest(command=command):
                # JSON and the documented ba CommandString C escapes have the
                # same quote/backslash/newline subset used by this protocol.
                body = json.loads(command[command.index('"'):])
                self.assertNotIn("\n", body)
                formats = re.findall(r'\.printf "([^"]*)",', body)
                self.assertTrue(formats)
                self.assertTrue(all(value.endswith(r"\n") for value in formats))

    def test_actual_second_run_joined_entry_remains_a_refusal(self):
        actual = (
            b'0:002> PN_ALLOC_3dc5adca1fafbbc1139a93fd613eaa79_ENTRY NtCreateEvent '
            b'1e00 53c 0000002bed4ff748 00007ffef0320c70 0000002bed4ffe28 '
            b'00000000001f0003 0000000000000000 0000000000000001 '
            b'0000000000000000 0000000000000000 0000000000000000 '
            b'00007ff7b9691036 ntdll!NtCreateEvent:\n'
        )
        with self.assertRaisesRegex(ValueError, "entry field count"):
            p.parse_entry(actual, "3dc5adca1fafbbc1139a93fd613eaa79", 0x1e00)
        with self.assertRaisesRegex(ValueError, "return field count"):
            p.parse_return(raw_return().rstrip() + b' fixture!deep_create:\n', NONCE, entry())

    def test_outer_breakpoint_command_refuses_physical_newlines(self):
        for body in ('first\nsecond', 'first\rsecond'):
            with self.subTest(body=body), self.assertRaisesRegex(ValueError, "one command line"):
                p.quoted_breakpoint_body(body)

    def test_actual_double_prompt_end_from_first_windows_run(self):
        from calibrate import Debugger
        actual = b'0:002> 0:002> PN_ALLOC_83d87785cbdd866048f0a79d35f638df_END 3\n'
        self.assertEqual(Debugger.output_lines(actual), ['PN_ALLOC_83d87785cbdd866048f0a79d35f638df_END 3'])
        begin = b'PN_ALLOC_83d87785cbdd866048f0a79d35f638df_BEGIN 3\n'
        p.command_frame(begin + actual, '83d87785cbdd866048f0a79d35f638df', 3)

    def test_repeated_prompt_does_not_admit_echoed_end(self):
        begin, end = p.tag(NONCE, 'BEGIN') + ' 3', p.tag(NONCE, 'END') + ' 3'
        raw = (begin + '\n0:002> 0:002> .echo ' + end + '\n').encode()
        with self.assertRaisesRegex(ValueError, 'markers'):
            p.command_frame(raw, NONCE, 3)

    def test_repeated_or_extra_native_markers_still_refuse(self):
        begin, end = p.tag(NONCE, 'BEGIN') + ' 3', p.tag(NONCE, 'END') + ' 3'
        for markers in ([begin, end, end], [begin, p.tag(NONCE, 'END') + ' 4', end],
                        [begin, p.tag('34' * 16, 'BEGIN') + ' 3', end], [end, begin]):
            with self.subTest(markers=markers), self.assertRaisesRegex(ValueError, 'markers'):
                p.command_frame(('\n'.join('0:002> 0:002> ' + marker for marker in markers) + '\n').encode(), NONCE, 3)

    def test_prompt_prefix_has_a_bound(self):
        with self.assertRaisesRegex(ValueError, 'prefix bound'):
            p.output_line('0:002> ' * 17 + 'message')

    def test_cleanup_releases_debugger_before_waiting_for_paused_fixture(self):
        from calibrate import abort_controller
        from types import SimpleNamespace
        actions = []
        class Process:
            def __init__(self, name):
                self.name, self.stopped = name, False
            def poll(self):
                return 0 if self.stopped else None
            def kill(self):
                actions.append('kill-' + self.name)
                self.stopped = True
            def wait(self, timeout):
                if self.name == 'fixture' and not debugger.stopped:
                    raise TimeoutError('paused fixture waits for debugger exit event')
                actions.append('wait-' + self.name)
                return 0
        debugger, fixture = Process('debugger'), Process('fixture')
        result = abort_controller(SimpleNamespace(process=debugger, owned=SimpleNamespace(process=fixture)))
        self.assertEqual(result, [])
        self.assertEqual(actions, ['kill-debugger', 'wait-debugger', 'kill-fixture', 'wait-fixture'])

    def test_temporary_cleanup_retains_a_final_refusal(self):
        from calibrate import cleanup_temporary
        from types import SimpleNamespace
        def locked():
            raise PermissionError('actual owned EXE remains locked')
        result = cleanup_temporary(SimpleNamespace(name='unused-test-path', cleanup=locked), attempts=3, delay=0)
        self.assertEqual(result['attempts'], 3)
        self.assertFalse(result['removed'])
        self.assertIn('PermissionError', result['last_error'])


if __name__ == "__main__":
    unittest.main()
