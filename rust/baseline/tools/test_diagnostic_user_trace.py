"""Refusal controls for numeric USER tracing; native helper is a separate gate."""
import copy
import io
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from diagnostic_user_protocol import (APIS, BOUNDS, Correlator, entry_command,
    parse_event, parse_initial, return_command, token)
from diagnostic_user_controller import Controller, debugger_environment
from diagnostic_user_receipt import replay_output

NONCE = "ab" * 16


def initial():
    return dict(pid=100, interrupt=0x7001, modules=[dict(begin=0x1000, end=0x9000, name="user32")],
        groups=[dict(id=0, address=0x1100, apis=[1], kind="menu-create", argument="0", module="user32", offset=0x100),
                dict(id=1, address=0x1200, apis=[3], kind="menu-destroy", argument="@rcx", module="user32", offset=0x200)])


def enter(group=0, tid=10, rsp=0x10008, return_pc=0x3000, argument=0):
    return dict(type="E", pid=100, tid=tid, pc=0x1100+group*0x100,
                rsp=rsp, return_pc=return_pc, group=group, argument=argument)


def returned(tid=10, rsp=0x10010, pc=0x3000, rax=1):
    return dict(type="R", pid=100, tid=tid, pc=pc, rsp=rsp, rax=rax)


class Pairing(unittest.TestCase):
    def test_two_threads_share_one_return_pc(self):
        c = Correlator(initial())
        c.apply(enter())
        c.apply(enter(tid=20, rsp=0x20008))
        self.assertEqual(c.returns(), {0x3000: {(10, 0x10010), (20, 0x20010)}})
        c.apply(returned(tid=20, rsp=0x20010, rax=0x222))
        self.assertEqual(c.returns(), {0x3000: {(10, 0x10010)}})
        c.apply(returned(rax=0x111))
        self.assertEqual(c.finish()["simultaneous_threads"], 2)
        self.assertEqual([call["rax"] for call in c.calls], [0x111, 0x222])

    def test_actual_nested_lifo(self):
        c = Correlator(initial())
        c.apply(enter())
        c.apply(enter(1, rsp=0xff08, return_pc=0x4000, argument=0x123))
        c.apply(returned(rsp=0xff10, pc=0x4000))
        c.apply(returned())
        self.assertEqual(c.calls[1]["parent"], 1)
        self.assertEqual(c.finish()["max_thread_depth"], 2)

    def test_same_pc_recursive_frames_are_distinct(self):
        c = Correlator(initial())
        c.apply(enter())
        c.apply(enter(rsp=0xff08))
        self.assertEqual(c.returns()[0x3000], {(10, 0x10010), (10, 0xff10)})
        c.apply(returned(rsp=0xff10, rax=2))
        c.apply(returned(rax=1))
        self.assertEqual([call["rax"] for call in c.calls], [1, 2])

    def test_explicit_shared_tail_return(self):
        c = Correlator(initial())
        c.apply(enter())
        c.apply(enter(1, argument=5))
        c.apply(returned(rax=0x123))
        self.assertEqual(c.calls[1]["shared_tail_parent"], 1)
        self.assertEqual([call["returned"] for call in c.calls], [3, 3])
        self.assertEqual(c.finish()["calls"], 2)

    def test_unfinished_call_refused(self):
        c = Correlator(initial())
        c.apply(enter())
        with self.assertRaisesRegex(ValueError, "unfinished"):
            c.finish()

    def test_each_return_identity_component_refused(self):
        for field, value in (("tid", 11), ("rsp", 0x10018), ("pc", 0x3001), ("pid", 101)):
            with self.subTest(field=field):
                c = Correlator(initial())
                c.apply(enter())
                bad = returned()
                bad[field] = value
                with self.assertRaises(ValueError):
                    c.apply(bad)

    def test_outer_return_cannot_consume_inner(self):
        c = Correlator(initial())
        c.apply(enter())
        c.apply(enter(1, rsp=0xff08, return_pc=0x4000, argument=0x123))
        with self.assertRaisesRegex(ValueError, "top"):
            c.apply(returned())

    def test_unwind_then_entry_refused(self):
        c = Correlator(initial())
        c.apply(enter())
        with self.assertRaisesRegex(ValueError, "unwound"):
            c.apply(enter(rsp=0x20008))

    def test_same_export_tail_recursion_refused(self):
        c = Correlator(initial())
        c.apply(enter())
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            c.apply(enter())

    def test_return_entry_breakpoint_collision_refused(self):
        c = Correlator(initial())
        with self.assertRaisesRegex(ValueError, "collides"):
            c.apply(enter(return_pc=0x1200))

    def test_opaque_create_argument_not_retained(self):
        c = Correlator(initial())
        with self.assertRaisesRegex(ValueError, "argument retained"):
            c.apply(enter(argument=0xdeadbeef))

    def test_bool_uses_eax_not_undefined_upper_rax(self):
        c = Correlator(initial())
        c.apply(enter(1, argument=0x123))
        c.apply(returned(rax=0x1234567800000000))
        self.assertEqual(c.interval(0, 2)["observed_return_categories"], {"menu-destroy-failure": 1})

    def test_tail_wrapped_destroy_is_one_observed_return_category(self):
        setup = initial()
        for group in setup["groups"]:
            group.update(kind="image-destroy", argument="@rcx")
        c = Correlator(setup)
        c.apply(enter(argument=0x123))
        c.apply(enter(1, argument=0x123))
        c.apply(returned(rax=1))
        self.assertEqual(c.interval(0, 3), dict(api_call_returns={"image-destroy-success": 2},
            observed_return_categories={"image-destroy-success": 1}, shared_tail_calls=1))

    def test_return_without_entry_and_double_return_refused(self):
        c = Correlator(initial())
        with self.assertRaises(ValueError):
            c.apply(returned())
        c.apply(enter())
        c.apply(returned())
        with self.assertRaises(ValueError):
            c.apply(returned())

    def test_event_limit_is_refusal(self):
        c = Correlator(initial())
        c.events = [{}] * BOUNDS["events"]
        with self.assertRaisesRegex(ValueError, "limit"):
            c.apply(enter())

    def test_caller_module_offset_is_observed_not_invented(self):
        c = Correlator(initial())
        c.apply(enter())
        c.apply(returned())
        c.apply(enter(return_pc=0x9900))
        c.apply(returned(pc=0x9900))
        self.assertEqual((c.calls[0]["caller_module"], c.calls[0]["caller_offset"]), ("user32", 0x2000))
        self.assertEqual((c.calls[1]["caller_module"], c.calls[1]["caller_offset"]), (None, None))
        self.assertEqual(sum(row["observed_returns"] for row in c.sites(0, 4)), 2)


class NumericProtocol(unittest.TestCase):
    def test_printed_command_not_actual_event(self):
        line = f'0:000> .printf "{token(NONCE)} E %x ..."\n'.encode()
        self.assertIsNone(parse_event(line, NONCE))

    def test_actual_numeric_entry_and_prompt(self):
        actual = f"0:001> {token(NONCE)} E 64 a 1100 10008 3000 0 0\r\n".encode()
        self.assertEqual(parse_event(actual, NONCE), enter())
        self.assertEqual(parse_event(f"{token(NONCE)} P 64 a 3000 10010\n".encode(), NONCE)["type"], "P")

    def test_malformed_numeric_fields_refused(self):
        for suffix in ("E 64 a 1100 10008 3000 0 text", "R 64 a 3000 10010 -1", "P 64 a 3000"):
            with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                parse_event(f"{token(NONCE)} {suffix}\n".encode(), NONCE)

    def test_return_command_thread_stack_conditions_are_not_one_shot(self):
        command = return_command(NONCE, 64, 0x3000, {(10, 0x10010), (20, 0x20010)})
        self.assertIn("@$tid == 0xa", command)
        self.assertIn("@rsp == 0x10010", command)
        self.assertIn("@$tid == 0x14", command)
        self.assertIn(" and ", command)
        self.assertIn(" or ", command)
        self.assertNotIn("&&", command)
        self.assertNotIn("||", command)
        self.assertIn(".else {gc}", command)
        self.assertNotIn("/1", command)
        self.assertNotIn("@$t0", command)

    def test_entry_only_reads_return_address_and_allowed_numeric_argument(self):
        command = entry_command(NONCE, initial()["groups"][0])
        self.assertIn("poi(@rsp)", command)
        self.assertNotIn("@rcx", command)
        self.assertNotIn("%s", command)
        self.assertNotIn("%mu", command)

    def test_inherited_symbol_servers_removed_case_insensitively(self):
        self.assertEqual(debugger_environment({"_nt_symbol_path": "srv*secret", "_NT_ALT_SYMBOL_PATH": "remote",
            "_NT_EXECUTABLE_IMAGE_PATH": "other", "PATH": "local"}), {"PATH": "local"})

    def bootstrap(self, aliases=False):
        mark = token(NONCE)
        rows = [mark+" BEGIN", mark+" PID 64", mark+" BREAK 7001"]
        for i, api in enumerate(APIS):
            address = 0x1100+i*0x100
            if aliases and api[0] == 7:
                address = 0x1100+5*0x100
            rows.append(f"{mark} SYMBOL {api[0]} {address:x}")
        rows += [mark+" MODULES", "start end module name", "1000 6000 user32 (export symbols)",
                 "7000 9000 ntdll (export symbols)", mark+" END"]
        return ("\n".join(rows)+"\n").encode()

    def test_export_alias_with_identical_contract_grouped(self):
        result = parse_initial(self.bootstrap(True), NONCE, 100)
        self.assertEqual(len(result["groups"]), len(APIS)-1)
        self.assertEqual(next(g for g in result["groups"] if 6 in g["apis"])["apis"], [6, 7])

    def test_incompatible_alias_refused(self):
        raw = self.bootstrap().replace(f"{token(NONCE)} SYMBOL 3 1300".encode(),
                                       f"{token(NONCE)} SYMBOL 3 1100".encode())
        with self.assertRaisesRegex(ValueError, "incompatible"):
            parse_initial(raw, NONCE, 100)

    def test_missing_symbol_refused(self):
        raw = self.bootstrap().replace(f"{token(NONCE)} SYMBOL 3 1300\n".encode(), b"")
        with self.assertRaises(ValueError):
            parse_initial(raw, NONCE, 100)

    def test_wrong_pid_and_fake_marker_command_refused(self):
        for raw in (self.bootstrap().replace(b"PID 64", b"PID 65"),
                    self.bootstrap().replace(f"{token(NONCE)} END".encode(), f".echo {token(NONCE)} END".encode())):
            with self.assertRaises(ValueError):
                parse_initial(raw, NONCE, 100)


class RawReplay(unittest.TestCase):
    def output(self):
        mark = token(NONCE)
        return ("\n".join((mark+" END", mark+" A 0 64",
            mark+" E 64 a 1100 10008 3000 0 0", mark+" P 64 a 1100 10008", mark+" A 1 64",
            mark+" R 64 a 3000 10010 123", mark+" P 64 a 3000 10010",
            mark+" C 1 64", mark+" DETACH"))+"\n").encode()

    def replay(self, raw):
        return replay_output(raw, NONCE, initial(),
            [dict(event=0), dict(event=2), dict(event=2)])

    def test_replay_reconstructs_entry_return_install_clear_and_qd(self):
        model, commands, interrupts = self.replay(self.output())
        self.assertEqual(model.calls[0]["rax"], 0x123)
        self.assertIn(b"bp64 0x3000 ", commands)
        self.assertIn(b"bc 64\n", commands)
        self.assertTrue(commands.endswith((f"bc *\n.pcmd -c\n.echo {token(NONCE)} DETACH\nqd\n").encode()))
        self.assertEqual(interrupts, [])

    def test_actual_prompt_must_match_entry_tid_and_stack(self):
        for altered in (b"P 64 b 1100 10008", b"P 64 a 1100 10010", b"P 65 a 1100 10008"):
            with self.subTest(altered=altered), self.assertRaises(ValueError):
                self.replay(self.output().replace(b"P 64 a 1100 10008", altered))

    def test_missing_return_unfinished_detach_refused(self):
        mark = token(NONCE).encode()
        raw = self.output().replace(mark+b" R 64 a 3000 10010 123\n", b"")
        with self.assertRaises(ValueError):
            self.replay(raw)

    def test_missing_prompt_or_resume_acknowledgement_refused(self):
        for cut in (" P 64 a 1100 10008\n", " A 1 64\n"):
            raw = self.output().replace((token(NONCE)+cut).encode(), b"")
            with self.subTest(cut=cut), self.assertRaises(ValueError):
                self.replay(raw)

    def test_repeated_or_missing_checkpoint_refused(self):
        line = (token(NONCE)+" C 1 64\n").encode()
        for replacement in (line+line, b""):
            with self.assertRaises(ValueError):
                self.replay(self.output().replace(line, replacement))

    def test_unexpected_exception_prompt_refused(self):
        raw = self.output().replace(b"P 64 a 1100 10008", b"P 64 a 7777 10008")
        with self.assertRaises(ValueError):
            self.replay(raw)

    def test_additional_marker_after_detach_refused(self):
        with self.assertRaises(ValueError):
            self.replay(self.output()+(token(NONCE)+" A 2 64\n").encode())


class InterruptRace(unittest.TestCase):
    def broker(self):
        broker = Controller.__new__(Controller)
        broker.model = Correlator(initial())
        broker.owned = type("Owned", (), {"process": type("Process", (), {"pid": 100})()})()
        broker.nonce, broker.return_breakpoints = NONCE, {}
        broker.progress = io.BytesIO()
        broker.stop_event = None
        broker.active_request = dict(kind="sample", label="cycle-25-client-0")
        broker.interrupt_pending = True
        broker.request_interrupted = False
        broker.interrupts = []
        broker.actions = []
        broker._ack_resume = lambda commands: broker.actions.append(("resume", commands))
        broker._checkpoint = lambda request, commands: broker.actions.append(("checkpoint", request, commands))
        return broker

    def test_api_stop_racing_interrupt_does_not_drop_call_or_detach_early(self):
        broker = self.broker()
        broker.stop_event = enter()
        broker._stop(dict(type="P", pid=100, tid=10, pc=0x1100, rsp=0x10008))
        self.assertEqual(broker.actions[-1][0], "resume")
        self.assertTrue(broker.interrupt_pending)
        self.assertEqual(len(broker.model.pending()), 1)
        broker._stop(dict(type="P", pid=100, tid=99, pc=0x7002, rsp=0x50008))
        self.assertEqual(broker.actions[-1][0], "resume")
        self.assertFalse(broker.interrupt_pending)
        broker.stop_event = returned(rax=0x123)
        broker._stop(dict(type="P", pid=100, tid=10, pc=0x3000, rsp=0x10010))
        self.assertEqual(broker.actions[-1][0], "checkpoint")
        self.assertEqual(broker.model.finish()["calls"], 1)

    def test_injected_break_is_consumed_before_checkpoint_even_after_return(self):
        broker = self.broker()
        broker.model.apply(enter())
        broker.stop_event = returned()
        broker._stop(dict(type="P", pid=100, tid=10, pc=0x3000, rsp=0x10010))
        self.assertEqual(broker.actions[-1][0], "resume")
        broker._stop(dict(type="P", pid=100, tid=99, pc=0x7001, rsp=0x50008))
        self.assertEqual(broker.actions[-1][0], "checkpoint")

    def test_unrequested_or_unexplained_stop_refused(self):
        for requested, pc in ((False, 0x7001), (True, 0x7100)):
            broker = self.broker()
            broker.interrupt_pending = requested
            with self.subTest(requested=requested, pc=pc), self.assertRaises(ValueError):
                broker._stop(dict(type="P", pid=100, tid=99, pc=pc, rsp=0x50008))


if __name__ == "__main__":
    unittest.main()
