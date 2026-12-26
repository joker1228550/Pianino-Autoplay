"""Refusal controls for numeric USER tracing; native helper is a separate gate."""
import base64
import copy
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from diagnostic_user_protocol import (APIS, BOUNDS, HELPER_APIS, Correlator, digest, entry_command,
    initial_commands, output_line, parse_event, parse_initial, return_command, token)
from diagnostic_user_controller import Controller, debugger_environment
from diagnostic_user_receipt import helper_contract, replay_output, return_updates

NONCE = "ab" * 16

# Exact native failure, not a manufactured successful transcript.  Run
# 52003135159, artifact17933317330, helper/debugger/cdb.stdout.raw; 8126 bytes,
# SHA f2fac0452a76d6c9970af1903cb616b58ba9d5c5e665ee07474052624fb4f0d8.
# The original run still lacks successful helper execution and Studio trace.
NATIVE_BOOTSTRAP_ZLIB = (
    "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"
    "mO5L1CdtK71hVzmm72qS/wBMUQT1"
)


# Exact second native refusal: run52004678623, artifact17933802112,
# helper/debugger/cdb.stdout.raw.  The numeric bootstrap passed, but thirteen
# un-echoed command prompts preceded the real initial ACK on one physical line.
# This remains a failed run with no measured helper operations or Studio trace.
NATIVE_PROMPTS_ZLIB = (
    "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"
    "PSNqrkfxP29Jw3o="
)


# Exact third native refusal: run52005231868, artifact17934715006.  Seven
# entry/return events were retained; the second thread's shared-PC return was
# missed and the next DestroyMenu correctly failed the unchanged LIFO guard.
NATIVE_MISSED_RETURN_ZLIB = (
    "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"
    "eFxwvAy1gtMpRD2A05ULL3WX/wJr+1fv"
)


# Exact fourth native refusal: run52005884259, artifact17933949184.  Pairing
# completed, but one real DestroyMenu was absent from the trace.  The helper's
# independent numeric handshake must still refuse that whole-call omission.
NATIVE_MISSING_DESTROY = {
    "raw": (
        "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"
        "+0h83rRIg4JLgjyNq6XMqGHFmXYKOi6HXYk8gLdsHncqzrc6eeRR537HLUefim9+q6lOCrG3eVVSM+H6LUJ3RSZ9lq/zhqRQ4seT"
        "Ai4JomMFT76mIJyS+iiIsnESrJnvqG9oWENlv/QC36rsZ1nZJcuSNlnCKlxqLGW+DJrnPVDBSvPe2plP1WHLV858FrWsmszH35Yy"
        "X4GalPVUom2a9RpM11vTaf90V3U2y2oNrtSjOwaXZVWCC+D/u4KrZr69hVDwkEq4msRMl5UwzU4VOU9zWkUJgBcVn77UoqHi4yrs"
        "xKSu5tt8V9xp3psWBIoyoDB8c1QmaEnC6DrtKozlysJw+M1DhAwXInXz3VgQddASreQyabdGDhXja4YKp7T5HrbbxPs3+Hr1GJo0"
        "KXtN2uGUo8T9mlHCKTkDls11E+6vhd5Hi6xOs8r3m/CbnArMdM8z5GaeaRKkycu8tEst3nVV3qimI/AI4fWa0h4hiogQW44Qzkq1"
        "Nl5MukxdWBWnouC1RFm2DtY471xmtjR5mVl5WznBiqt1jQ+DEDlAOD6XxIKk5WZfr2jSBB9atWmLs/KGFKV56v1FMfuIUhcp6Q13"
        "qyLFxtk9hM2Rkt6IJW1pBHYeIx1abPURkuUr1bbJhNoT1dssQhqm3F+MyZARYsvMyhFiwF7S6xwhHq5EiI2XEYJXRUj9wi4iZPMa"
        "uMvU+4tiDRUh6b2LqyLEMbJbResi5PEeSmkJEcCghkYdzcoXdLawxTMosKNZNxsuBrXc+1t1OqSrO0arqys85Lu6uomNiqsDfu7q"
        "2MJKm6vDlrjJ1c1BV+jmqfcWRcXDuTq/E3aVq7sku+24ydWze3IlZxfQX9bZa9n3t6sypLO77ZUP987OlY+pVCsfd1n5ZHAtzt6Y"
        "1031C+T1mqn3F0UdzNnF7fKrnN2zkVHUKa1Qy73cmtInA7dJqgSWtgfUvd9Zu0XRhX1/u2pDOrtntzq7cPjOzq5VrlZw/NTVbT03"
        "b25aaQ+MX+rg67S2hnH1vhvhTjPur4X+pD4+USQfT2vM/0EfH3IrO1GG9HGj4uMcP/NxvNLHcbOP9272dJpxfy0G28Gm349Z5eMa"
        "RZYsj7yD5V+FqdyNQL9w0VLPvr9dh9yMcqsN5+MTWvFxrorwcZI3axp9fN9q9HHHGs7Ha2bcX4vh9qDiO1arfNwwsu+11fl48fte"
        "kpML7PSWG02xaL9bbiyncuFZtWsvPMPb9ReeBTf5fhu7z5XnLsbrL+uQm2Au2nAhNq1sgjl+FmLOyhA7aA4xZ7gQq5lxby200t5X"
        "/PzOxMBf+ed31jSQsfxOxyP40kAQltbyBumu0AflO9ezp5Zf5XF9VvpZnoMZTX9LVPqqxmmIosq3NdZld3h0uX/wc37WnwsfDHxK"
        "kg8+Q8yJfQBeBLOQuNRFHgyEvj3YuzqLw+uYzNErf0YZ2rq3zO38Gy3ojZ+wKwVf5b+bya7uTf0K4Bbid0HhNUlmc88ZByS59dm3"
        "X3iwd/YfVPya7cETDeiEgSN+3cl5eKoRo+hTDFn7iYZjyeyJRsqOHB+ShIx/YWHw1OPSW9+hbPyahrPsF1K/EgNY32HHx5549BMK"
        "a90TjXmXjflko8XLePkPCUkvrg=="
    ),
    "transcript": (
        "eJxt0MtqwzAQBdB9oT8xazV4lMh6/EoJRrUGbBJLQY8GE/rvlZKmpI+NYA5Xd3EvkMaJFgsGTrP1sw+bkii+THQ8Udy8IzCIZN0K"
        "JsdCrKYcGC6V+nh+ukA4/HEGi539kNuNmtf7HOKBYpME5lWg6hgqrvatOZVjborYIasPr7qQL1fTsusF4z3fdfLLB0cpx7CSawGG"
        "lecxeDA7oTlqBmOJKUQwWy61QAZpspHccAv1Qkj9bfdo1a2+9TzW473sN9bPeRjrKvmHPKau47yt9N9qn7Zqc+w="
    ),
    "commands": (
        "eJzdmV1r2zAUhu/9K0TYIBlZkGR92BeFlK6wq1G67S4wZH10gS3xkl5klP732e7a2YlSW0K7sMCJQwLnvH6kc95jZ1HKnwq834PJ"
        "otytN/cGrCY3n75+vr79JjUXmnJIlOZI0VQopqVUOcZCC8kKcAPeHpqjrI7VarOazMHyzX25Vs25Oe3WZf2+LydJUUIAD9yYLNMa"
        "YgOhT9LrdtL6gAOSz0G5XU/rT7M5gLUU9CJFGa1lGCnISwpuUSE0kBTsKmW5k4daTfoPjM4lDaMm9QJD2ttFoDBSiJcU2touRZUv"
        "iBTqu0astUaUBaoj5gWGt6SwUGC4l5SsU9I6jJTMS0rekmJIFkZK7tfo/jZdjqBU1StQp3Puus97F6GOnkCbFzm33ic9z6kHZ76s"
        "/eaw2rzkSe7qgiTti0JEVRe1NmA6nTYiwMVF9TsiqZwBsVGg0fD0paqC58YoAWezGXhwR3F7hKIfwnInDo9goX/sNXi4k49eFJCN"
        "Au0srUqdKbCRUcA2CqxDARXOFPDIKKSnFCRgZGhdcEysKIQxIqtQgO0OxFtIxAqPDi2n1+ARZ3hjqz9qhceGVuFr8KAzvLGVLfu/"
        "8MaEgp9B4REq67eELIudZx6OJ7LMWy4NMqp+hyxjl4vVRuWcyDJ9NTvDJ9a5GcYnlsXSj5aHMWFtAVlmXR1iDB2buyC7N/sRtVjV"
        "MdECRk/U7lJ+RK021SUqafRE7T7lRRT3PxdgKvqqx+cMyieW9e66S9TYR9OYiAZ0JtzvTPzMsB8T0YDOhPudiac6eqIBnQn3OxOn"
        "0TsTDuhM6akzOUe5OnngW8l5lyyKcv97IwGsIjb/I8tkoeX3LRga98P1l8urj8kvlfwBM7TSzA=="
    ),
}


# Exact fifth native refusal: run52006844834, artifact17935505596.  In-place
# bs updates observed both CreatePopupMenu returns, but DestroyMenu's return
# was missing before its caller returned.  This raw trace must remain refused.
NATIVE_MISSING_DESTROY_RETURN_ZLIB = (
    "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"
    "KMTBOuKkqqTo/YCSosLutUv/B8YYoks="
)


# Exact sixth native refusal: persistent-PC driver f187f10b, run52007580522,
# artifact17935006783.  No measured bc or ID reuse occurred, but one shared
# CreatePopupMenu return was absent.  Additional I observability cannot turn
# that original partial output into a successful trace.
NATIVE_PERSISTENT_MISS_ZLIB = (
    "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"
)


def native_persistent_miss():
    return zlib.decompress(base64.b64decode(NATIVE_PERSISTENT_MISS_ZLIB))


def native_missing_destroy_return():
    return zlib.decompress(base64.b64decode(NATIVE_MISSING_DESTROY_RETURN_ZLIB))


def native_missing_destroy(key):
    return zlib.decompress(base64.b64decode(NATIVE_MISSING_DESTROY[key]))


def native_missed_return():
    return zlib.decompress(base64.b64decode(NATIVE_MISSED_RETURN_ZLIB))


def native_prompts():
    return zlib.decompress(base64.b64decode(NATIVE_PROMPTS_ZLIB))


def native_bootstrap():
    return zlib.decompress(base64.b64decode(NATIVE_BOOTSTRAP_ZLIB))


def initial():
    return dict(pid=100, interrupt=0x7001, modules=[dict(begin=0x1000, end=0x9000, name="user32")],
        groups=[dict(id=0, address=0x1100, apis=[1], kind="menu-create", argument="0", module="user32", offset=0x100),
                dict(id=1, address=0x1200, apis=[3], kind="menu-destroy", argument="@rcx", module="user32", offset=0x200)])


def enter(group=0, tid=10, rsp=0x10008, return_pc=0x3000, argument=0):
    return dict(type="E", pid=100, tid=tid, pc=0x1100+group*0x100,
                rsp=rsp, return_pc=return_pc, group=group, argument=argument)


def returned(tid=10, rsp=0x10010, pc=0x3000, rax=1):
    return dict(type="R", pid=100, tid=tid, pc=pc, rsp=rsp, rax=rax)


def inactive(tid=20, rsp=0x20010, pc=0x3000, rax=1):
    return dict(type="I", pid=100, tid=tid, pc=pc, rsp=rsp, rax=rax)


class InactiveObservations(unittest.TestCase):
    def test_unmatched_hit_does_not_consume_a_live_frame(self):
        model = Correlator(initial())
        model.apply(enter())
        recorded = model.inactive(inactive())
        self.assertEqual(recorded, dict(inactive(), ordinal=1, after_event=1))
        self.assertEqual((len(model.events), len(model.calls), len(model.pending())), (1, 1, 1))
        self.assertIsNone(model.calls[0]["returned"])
        model.apply(returned())
        self.assertEqual(model.finish()["trace_markers"], 3)

    def test_cdb_cannot_reject_any_active_pair(self):
        model = Correlator(initial())
        model.apply(enter())
        model.apply(enter(tid=20, rsp=0x20008))
        for hit in (inactive(tid=10, rsp=0x10010), inactive()):
            with self.subTest(hit=hit), self.assertRaisesRegex(ValueError, "CDB rejected an active return pair"):
                model.inactive(hit)
        self.assertEqual(model.inactive_hits, [])
        self.assertEqual(len(model.pending()), 2)

    def test_only_owned_numeric_hits_at_known_return_sites_are_observations(self):
        model = Correlator(initial())
        model.apply(enter())
        for changes in (dict(pid=101), dict(type="R"), dict(pc=0x4000), dict(rsp=0x20011),
                        dict(tid=0), dict(rax=-1), dict(rax=True)):
            hit = dict(inactive(), **changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                model.inactive(hit)
        self.assertEqual(model.inactive_hits, [])

    def test_inactive_and_entry_return_markers_share_the_original_limit(self):
        model = Correlator(initial())
        model.apply(enter())
        model.apply(returned())
        self.assertEqual(BOUNDS["events"], 2048)
        for _ in range(2046):
            model.inactive(inactive())
        with self.assertRaisesRegex(ValueError, "USER event limit exceeded"):
            model.inactive(inactive())
        with self.assertRaisesRegex(ValueError, "USER event limit exceeded"):
            model.apply(enter())
        self.assertEqual((model.finish()["trace_markers"], model.finish()["inactive_hits"]), (2048, 2046))
        self.assertEqual((len(model.calls), len(model.events)), (1, 2))

    def test_host_requires_running_acknowledged_state_without_api_stop(self):
        broker = Controller.__new__(Controller)
        broker.model = Correlator(initial())
        broker.model.apply(enter())
        broker.running, broker.stop_event, broker.last_ack = True, None, 1
        broker._inactive(inactive())
        self.assertEqual(len(broker.model.inactive_hits), 1)
        with self.assertRaisesRegex(ValueError, "CDB rejected an active return pair"):
            broker._inactive(inactive(tid=10, rsp=0x10010))
        for running, stopped, ack in ((False, None, 1), (True, enter(), 1), (True, None, 0)):
            broker.running, broker.stop_event, broker.last_ack = running, stopped, ack
            with self.subTest(running=running, stopped=stopped, ack=ack), self.assertRaisesRegex(
                    ValueError, "inactive hit outside an acknowledged running state"):
                broker._inactive(inactive())
        self.assertEqual((len(broker.model.events), len(broker.model.calls)), (1, 1))


class Pairing(unittest.TestCase):
    def test_shared_return_pc_changes_use_bs_through_inactive_state(self):
        broker = Controller.__new__(Controller)
        broker.nonce, broker.model, broker.return_breakpoints = NONCE, Correlator(initial()), {}
        prior = {}
        events = [enter(), enter(tid=20, rsp=0x20008), returned(),
                  returned(tid=20, rsp=0x20010)]
        prefixes = ["bp64 0x3000 ", "bs 64 ", "bs 64 ", "bs 64 "]
        for event, prefix in zip(events, prefixes):
            broker.model.apply(event)
            actual = broker._update_returns()
            prior, independent = return_updates(broker.model, prior, NONCE)
            self.assertEqual(actual, independent)
            self.assertEqual(len(actual), 1)
            self.assertTrue(actual[0].startswith(prefix))
            if len(broker.model.events) in (2, 3):
                self.assertNotIn("bp64", actual[0])
                self.assertNotIn("bc 64", actual[0])
                self.assertIn("@$tid == 0x14", actual[0])
                self.assertIn("@rsp == 0x20010", actual[0])
        self.assertEqual(actual, [return_command(NONCE, 64, 0x3000, set(), update=True)])
        self.assertEqual(broker.return_breakpoints, {0x3000: (64, set())})
        self.assertEqual(prior, broker.return_breakpoints)
        self.assertEqual(broker.model.finish()["calls"], 2)

    def test_retired_pc_id_is_never_reused_and_can_reactivate(self):
        broker = Controller.__new__(Controller)
        broker.nonce, broker.model, broker.return_breakpoints = NONCE, Correlator(initial()), {}
        previous, commands = {}, []
        for pc in (0x3000, 0x4000, 0x3000):
            for event in (enter(return_pc=pc), returned(pc=pc)):
                broker.model.apply(event)
                actual = broker._update_returns()
                previous, independent = return_updates(broker.model, previous, NONCE)
                self.assertEqual(actual, independent)
                self.assertEqual(broker.return_breakpoints, previous)
                commands += actual
        self.assertEqual([line.split()[0:2] for line in commands],
            [["bp64", "0x3000"], ["bs", "64"], ["bp65", "0x4000"],
             ["bs", "65"], ["bs", "64"], ["bs", "64"]])
        self.assertEqual(previous, {0x3000: (64, set()), 0x4000: (65, set())})
        self.assertEqual(broker.model.finish()["calls"], 3)
        self.assertFalse(any(line.startswith("bc ") for line in commands))

    def test_return_pc_bound_counts_distinct_sites_across_the_session(self):
        broker = Controller.__new__(Controller)
        broker.nonce, broker.model, broker.return_breakpoints = NONCE, Correlator(initial()), {}
        previous = {}
        self.assertEqual(BOUNDS["return_pcs"], 32)
        for index in range(32):
            pc = 0x3000 + index * 0x10
            for event in (enter(return_pc=pc), returned(pc=pc)):
                broker.model.apply(event)
                actual = broker._update_returns()
                previous, independent = return_updates(broker.model, previous, NONCE)
                self.assertEqual(actual, independent)
        self.assertEqual(len(previous), 32)
        self.assertEqual({row[0] for row in previous.values()}, set(range(64, 96)))
        self.assertTrue(all(not row[1] for row in previous.values()))
        self.assertEqual(broker.model.pending(), [])
        with self.assertRaisesRegex(ValueError, "distinct return PC session bound"):
            broker.model.apply(enter(return_pc=0x4000))
        self.assertEqual((len(broker.model.calls), len(broker.model.events)), (32, 64))
        # Both command builders independently retain the cap even if handed
        # an inconsistent model that tries to allocate a thirty-third ID.
        broker.model = type("Model", (), {"returns": lambda self: {0x4000: {(10, 0x10010)}}})()
        with self.assertRaisesRegex(ValueError, "distinct return PC session bound"):
            broker._update_returns()
        with self.assertRaisesRegex(ValueError, "distinct return PC session bound"):
            return_updates(broker.model, previous, NONCE)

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
    def test_actual_persistent_pc_missed_return_remains_refused(self):
        raw = native_persistent_miss()
        nonce = "59d99406a7fbdca347fc92fe8af05e9f"
        self.assertEqual((len(raw), digest(raw)),
            (13018, "347e3050d0efbe0fe9fd2386f587246c561014d40077d21af51fd97dbe7c8da5"))
        setup = parse_initial(raw[:8809], nonce, 5724, True)
        events = [event for line in raw.splitlines() if (event := parse_event(line, nonce))
                  is not None and event["type"] in ("E", "R", "I")]
        self.assertEqual(len(events), 9)
        self.assertFalse(any(event["type"] == "I" for event in events))
        model = Correlator(setup)
        for event in events[:8]:
            model.apply(event)
        creates = [call for call in model.calls if call["group"] == 1]
        self.assertEqual([(call["tid"], call["returned"], call["rax"]) for call in creates],
                         [(5896, None, None), (5764, 7, 131521)])
        self.assertEqual((events[-1]["tid"], events[-1]["group"], events[-1]["argument"]),
                         (5896, 2, 131517))
        with self.assertRaisesRegex(ValueError, "entry stack unwound"):
            model.apply(events[-1])
        with self.assertRaisesRegex(ValueError, "entry stack unwound"):
            replay_output(raw, nonce, setup, [])
        self.assertEqual(model.inactive_hits, [])

    def test_actual_destroy_return_omission_stays_a_strict_refusal(self):
        raw = native_missing_destroy_return()
        nonce = "c364da6c071accbf6303c2211ee4048e"
        self.assertEqual((len(raw), digest(raw)),
            (13296, "dce57f03eeeca81276d2308ef0ed686b929ac55188553d44a7391c35ed125e7b"))
        setup = parse_initial(raw[:8806], nonce, 1320, True)
        events = [event for line in raw.splitlines() if (event := parse_event(line, nonce))
                  is not None and event["type"] in ("E", "R")]
        self.assertEqual(len(events), 10)
        model = Correlator(setup)
        for event in events[:9]:
            model.apply(event)
        creates = [call for call in model.calls if call["group"] == 1]
        self.assertEqual([(call["tid"], call["rax"]) for call in creates],
                         [(3564, 131521), (1268, 131529)])
        destroy = model.calls[-1]
        self.assertEqual((destroy["tid"], destroy["argument"], destroy["return_pc"]),
                         (1268, 131529, 0x7ff6c7a81088))
        self.assertIsNone(destroy["returned"])
        self.assertEqual((events[-1]["type"], events[-1]["tid"], events[-1]["pc"], events[-1]["rax"]),
                         ("R", 1268, 0x7ff6c7a810d3, 102))
        with self.assertRaisesRegex(ValueError, "top TID/RSP/PC"):
            model.apply(events[-1])
        with self.assertRaisesRegex(ValueError, "top TID/RSP/PC"):
            replay_output(raw, nonce, setup, [])

    def test_actual_balanced_trace_with_missing_whole_destroy_stays_refused(self):
        raw, commands, transcript = (native_missing_destroy(key) for key in ("raw", "commands", "transcript"))
        self.assertEqual((len(raw), digest(raw)), (23501, "7d1a57b247d0e6ec48d2f9ace1d0c698326d9a2752afa87f43dbdbc747096509"))
        self.assertEqual((len(commands), digest(commands)), (7817, "2bc6585f5a47b59b4221dd75092374548735ae3008c8a767f6e87d20bf11d93b"))
        self.assertEqual((len(transcript), digest(transcript)), (371, "d16575eed54ff97291b87cc21cb89b6b0c9879abd8879afb0946653e57d2b903"))
        nonce = "ce7ae5704de71d53ad6eccd922aeac6b"
        setup = parse_initial(raw[:9408], nonce, 2788, True)
        model, rebuilt, _ = replay_output(raw, nonce, setup,
            [dict(event=0), dict(event=30), dict(event=30)])
        self.assertEqual((len(model.events), len(model.calls)), (30, 15))
        self.assertEqual(model.max_threads, 2)
        self.assertIn(b"bs 66 ", rebuilt)
        # The changed driver also refuses the original clear/reinstall stream.
        self.assertNotEqual(rebuilt, commands)
        self.assertNotIn(b"bs 66 ", commands)
        handshake = [json.loads(line) for line in transcript.splitlines()]
        self.assertEqual(handshake[1]["menu_destroyed"], [1, 1])
        destroys = [c for c in model.calls if 3 in model.groups[c["group"]]["apis"]]
        self.assertEqual([(c["tid"], c["argument"]) for c in destroys], [(1828, 262407)])
        with self.assertRaisesRegex(ValueError, "helper menu actual create/destroy not observed"):
            helper_contract(dict(pid=2788), model, handshake)

    def test_actual_missing_shared_pc_return_remains_a_strict_refusal(self):
        raw = native_missed_return()
        nonce = "7ba758e4ecf8439f03090008eca6d61f"
        self.assertEqual(len(raw), 13122)
        self.assertEqual(digest(raw), "62f1c959a8226e6056e6a535eff4f8cdf0ccda9ea339a4f0aeed38c6b876d9a9")
        setup = parse_initial(raw[:9358], nonce, 7888, True)
        events = [event for line in raw.splitlines() if (event := parse_event(line, nonce))
                  is not None and event["type"] in ("E", "R")]
        self.assertEqual(len(events), 8)
        model = Correlator(setup)
        for event in events[:7]:
            model.apply(event)
        self.assertEqual(model.max_threads, 2)
        self.assertEqual(model.max_depth, 3)
        first, second = model.calls[2], model.calls[5]
        self.assertEqual(first["return_pc"], second["return_pc"])
        self.assertNotEqual(first["tid"], second["tid"])
        self.assertEqual(first["returned"], 7)
        self.assertIsNone(second["returned"])
        self.assertEqual(events[7]["tid"], second["tid"])
        self.assertEqual(events[7]["rsp"], second["entry_rsp"])
        self.assertNotEqual(events[7]["return_pc"], second["return_pc"])
        with self.assertRaisesRegex(ValueError, "entry stack unwound"):
            model.apply(events[7])
        with self.assertRaisesRegex(ValueError, "entry stack unwound"):
            replay_output(raw, nonce, setup, [])

    def test_shared_pc_synchronization_is_installed_before_resume(self):
        for helper in (False, True):
            lines = initial_commands(NONCE, helper).decode().splitlines()
            self.assertEqual(lines.count(".bpsync 1"), 1)
            self.assertLess(lines.index(".bpsync 1"), lines.index(".echo " + token(NONCE) + " BEGIN"))
            self.assertNotIn(".bpsync 0", lines)
            self.assertNotIn("g", lines)
        self.assertEqual(BOUNDS["seconds"], 45)
        self.assertEqual(BOUNDS["events"], 2048)

    def test_exact_native_prompt_prefix_delivers_ack_without_extending_deadline(self):
        raw = native_prompts()
        nonce = "2bce0bcf12aa471c812e84fa3ce3ec97"
        self.assertEqual(len(raw), 9649)
        self.assertEqual(digest(raw), "74e9433ea2f47fd0616ae0938da6ae80b0006e914e1eb85fd9308131cf0038de")
        bootstrap = parse_initial(raw[:9359], nonce, 4580, True)
        self.assertEqual(len(bootstrap["groups"]), 12)
        ack = token(nonce) + " A 0 11e4"
        line = next(line for line in raw.splitlines() if b" A 0 " in line)
        self.assertEqual(line, b"0:004> " * 13 + ack.encode())
        self.assertEqual(output_line(line), ack)
        broker = Controller.__new__(Controller)
        broker.buffer, broker.cursor = bytearray(raw), 9359
        broker.reader_error, broker.eof = None, True
        broker.condition = threading.Condition()
        broker.process = type("Process", (), {"poll": lambda self: None})()
        result = broker._until(ack, .1)
        self.assertTrue(result.endswith(line + b"\n"))
        # Finding an existing ACK cannot turn the retained abort into a pass.
        with self.assertRaisesRegex(ValueError, "incomplete debugger output"):
            replay_output(raw, nonce, bootstrap, [])

    def test_prompt_prefix_never_unquotes_echoes_or_skips_other_output(self):
        mark = token(NONCE)
        payload = mark + " E 64 a 1100 10008 3000 0 0"
        for prefix in ("0:000> 0:001> ", " \t0:000> \t0:001> "):
            self.assertEqual(parse_event((prefix + payload + "\r\n").encode(), NONCE), enter())
            for value in ('.echo "' + payload + '"', '.printf "' + payload + '"',
                          "other output 0:000> " + payload):
                with self.subTest(value=value):
                    self.assertEqual(output_line((prefix + value + "\n").encode()), value)
                    self.assertIsNone(parse_event((prefix + value + "\n").encode(), NONCE))
        with self.assertRaisesRegex(ValueError, "invalid debugger numeric field"):
            parse_event(("0:000> 0:001> " + mark + " E 64 a 1100 10008 3000 0 text\n").encode(), NONCE)

    def test_original_native_lazy_warning_stays_an_incomplete_bootstrap(self):
        raw = native_bootstrap()
        self.assertEqual(len(raw), 8126)
        self.assertEqual(digest(raw), "f2fac0452a76d6c9970af1903cb616b58ba9d5c5e665ee07474052624fb4f0d8")
        self.assertIn(b"SYMBOL 101 *** WARNING: Unable to verify checksum", raw)
        with self.assertRaisesRegex(ValueError, "API symbol identity/order"):
            parse_initial(raw, "241c3a4ea6fe5121e74ec50c9a030235", 6520, True)

    def test_first_lookup_diagnostics_are_outside_the_numeric_frame(self):
        commands = initial_commands(NONCE, True).decode().splitlines()
        boundary = commands.index(".echo " + token(NONCE) + " BEGIN")
        for _, symbol, _, _ in APIS + HELPER_APIS:
            self.assertEqual(commands.count("? " + symbol), 1)
            self.assertLess(commands.index("? " + symbol), boundary)
        self.assertNotIn("@$t0", "\n".join(commands))
        self.assertNotIn(".call", "\n".join(commands))

    def test_printed_command_not_actual_event(self):
        line = f'0:000> .printf "{token(NONCE)} E %x ..."\n'.encode()
        self.assertIsNone(parse_event(line, NONCE))

    def test_actual_numeric_entry_and_prompt(self):
        actual = f"0:001> {token(NONCE)} E 64 a 1100 10008 3000 0 0\r\n".encode()
        self.assertEqual(parse_event(actual, NONCE), enter())
        self.assertEqual(parse_event(f"{token(NONCE)} P 64 a 3000 10010\n".encode(), NONCE)["type"], "P")

    def test_malformed_numeric_fields_refused(self):
        for suffix in ("E 64 a 1100 10008 3000 0 text", "R 64 a 3000 10010 -1", "P 64 a 3000",
                       "I 64 a 3000 10010 -1", "I 64 a 3000 10010 0 extra"):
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
        self.assertIn('.else {.printf', command)
        self.assertIn(' I %x %x %p %p %p', command)
        self.assertTrue(command.endswith('; gc}"'))
        self.assertNotIn("/1", command)
        self.assertNotIn("@$t0", command)

    def test_inactive_pc_uses_exact_false_condition_and_cannot_log_a_return(self):
        command = return_command(NONCE, 64, 0x3000, set(), update=True)
        self.assertTrue(command.startswith('bs 64 ".if (0) {'))
        self.assertTrue(command.endswith('; gc}"'))
        self.assertIn(' I %x %x %p %p %p', command)
        self.assertNotIn("@$tid ==", command)
        self.assertNotIn("@rsp ==", command)
        model = Correlator(initial())
        model.apply(enter())
        model.apply(returned())
        with self.assertRaisesRegex(ValueError, "top TID/RSP/PC"):
            model.apply(returned())
        self.assertEqual((len(model.calls), len(model.events)), (1, 2))

    def test_empty_return_pc_can_only_update_an_existing_breakpoint(self):
        for arguments in ({}, {"update": False}, {"update": 1}, {"update": "true"}):
            with self.subTest(arguments=arguments), self.assertRaisesRegex(ValueError, "return breakpoint bound"):
                return_command(NONCE, 64, 0x3000, set(), **arguments)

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
    def test_inactive_hit_is_replayed_separately_without_stop_or_extra_command(self):
        line = (token(NONCE) + " I 64 14 3000 20010 456\n").encode()
        boundary = (token(NONCE) + " A 1 64\n").encode()
        base, expected, _ = self.replay(self.output())
        model, commands, _ = self.replay(self.output().replace(boundary, boundary + line))
        self.assertEqual(model.events, base.events)
        self.assertEqual(model.calls, base.calls)
        self.assertEqual(commands, expected)
        self.assertEqual(model.inactive_hits, [dict(inactive(rax=0x456), ordinal=1, after_event=1)])
        self.assertEqual(model.finish()["trace_markers"], 3)

    def test_reader_refuses_inactive_marker_for_an_active_pair(self):
        boundary = (token(NONCE) + " A 1 64\n").encode()
        line = (token(NONCE) + " I 64 a 3000 10010 123\n").encode()
        with self.assertRaisesRegex(ValueError, "CDB rejected an active return pair"):
            self.replay(self.output().replace(boundary, boundary + line))

    def test_inactive_hit_cannot_appear_at_a_stopped_or_unacknowledged_boundary(self):
        line = (token(NONCE) + " I 64 14 3000 20010 456\n").encode()
        for suffix in (" END\n", " E 64 a 1100 10008 3000 0 0\n", " P 64 a 1100 10008\n"):
            boundary = (token(NONCE) + suffix).encode()
            with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                self.replay(self.output().replace(boundary, boundary + line))

    def test_two_thread_replay_rebuilds_exact_in_place_bs_stream(self):
        mark = token(NONCE)
        lines = (mark+" END", mark+" A 0 64",
            mark+" E 64 a 1100 10008 3000 0 0", mark+" P 64 a 1100 10008", mark+" A 1 64",
            mark+" E 64 14 1100 20008 3000 0 0", mark+" P 64 14 1100 20008", mark+" A 2 64",
            mark+" R 64 a 3000 10010 123", mark+" P 64 a 3000 10010", mark+" A 3 64",
            mark+" R 64 14 3000 20010 456", mark+" P 64 14 3000 20010", mark+" C 1 64", mark+" DETACH")
        model, commands, _ = replay_output(("\n".join(lines)+"\n").encode(), NONCE, initial(),
            [dict(event=0), dict(event=4), dict(event=4)])
        updates = [line for line in commands.decode().splitlines()
                   if line.startswith(("bp64 ", "bs 64 ", "bc 64"))]
        self.assertEqual(updates, [return_command(NONCE, 64, 0x3000, {(10, 0x10010)}),
            return_command(NONCE, 64, 0x3000, {(10, 0x10010), (20, 0x20010)}, update=True),
            return_command(NONCE, 64, 0x3000, {(20, 0x20010)}, update=True),
            return_command(NONCE, 64, 0x3000, set(), update=True)])
        self.assertEqual([call["rax"] for call in model.calls], [0x123, 0x456])
        self.assertEqual(commands.count(b"bp64 "), 1)
        self.assertEqual(commands.count(b"bs 64 "), 3)
        self.assertEqual(commands.count(b"bc 64\n"), 0)
        self.assertEqual(commands.count(b"bc *\n"), 1)

    def output(self):
        mark = token(NONCE)
        return ("\n".join((mark+" END", mark+" A 0 64",
            mark+" E 64 a 1100 10008 3000 0 0", mark+" P 64 a 1100 10008", mark+" A 1 64",
            mark+" R 64 a 3000 10010 123", mark+" P 64 a 3000 10010",
            mark+" C 1 64", mark+" DETACH"))+"\n").encode()

    def replay(self, raw):
        return replay_output(raw, NONCE, initial(),
            [dict(event=0), dict(event=2), dict(event=2)])

    def test_replay_reconstructs_entry_return_inactive_and_qd(self):
        model, commands, interrupts = self.replay(self.output())
        self.assertEqual(model.calls[0]["rax"], 0x123)
        self.assertIn(b"bp64 0x3000 ", commands)
        self.assertIn(b'bs 64 ".if (0) {', commands)
        self.assertNotIn(b"bc 64\n", commands)
        self.assertTrue(commands.endswith((f"bc *\n.bpsync 0\n.pcmd -c\n.echo {token(NONCE)} DETACH\nqd\n").encode()))
        self.assertEqual(commands.count(b".bpsync 0\n"), 1)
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


class AbortRetention(unittest.TestCase):
    def broker(self, directory, *, stuck_target=False):
        calls, state = [], dict(debugger_released=False, target_requested=False)

        class Target:
            pid = 6520

            def poll(self):
                return None

            def kill(self):
                calls.append("terminate-target")
                state["target_requested"] = True

            def wait(self, timeout):
                calls.append("wait-target")
                if stuck_target or not state["debugger_released"]:
                    raise subprocess.TimeoutExpired("owned-helper", timeout)
                return 1

        class Debugger:
            def poll(self):
                return None

            def kill(self):
                calls.append("terminate-debugger")
                state["debugger_released"] = True

            def wait(self, timeout):
                calls.append("wait-debugger")
                return 1

        class Reader:
            def join(self, timeout):
                calls.append("join-reader")

        broker = Controller.__new__(Controller)
        broker.output = Path(directory)
        broker.owned = type("Owned", (), dict(process=Target(), creation=1,
            image_pin=dict(bytes=1, sha256="0"*64, stack_reserve=1048576)))()
        broker.process, broker.reader, broker.worker = Debugger(), Reader(), None
        broker.abort_lock = threading.Lock()
        broker.closed = broker.aborted = False
        broker.error, broker.cleanup_errors = None, []
        broker.nonce, broker.helper, broker.model = "241c3a4ea6fe5121e74ec50c9a030235", True, None
        broker.started = time.monotonic()
        broker.checkpoints, broker.interrupts = [], []
        broker.interrupt_pending, broker.command_bytes = False, 0
        (broker.output / "cdb.stdout.raw").write_bytes(native_bootstrap())
        broker.command_file = (broker.output / "commands.raw").open("xb")
        broker.progress = (broker.output / "events.jsonl").open("xb")
        return broker, calls

    def test_abort_releases_debugger_before_waiting_for_debuggee(self):
        with tempfile.TemporaryDirectory() as directory:
            broker, calls = self.broker(directory)
            broker.fail(ValueError("debugger API symbol identity/order differs"))
            self.assertEqual(calls, ["terminate-target", "terminate-debugger", "wait-debugger", "wait-target", "join-reader"])
            saved = json.loads((Path(directory) / "session.json").read_bytes())
            self.assertEqual(saved["error"], "ValueError: debugger API symbol identity/order differs")
            self.assertTrue(saved["aborted"])
            self.assertFalse(saved["normal_detach"])
            self.assertFalse(saved["complete"])
            self.assertEqual(saved["cleanup_errors"], [])
            self.assertEqual(saved["files"]["cdb.stdout.raw"]["sha256"],
                "f2fac0452a76d6c9970af1903cb616b58ba9d5c5e665ee07474052624fb4f0d8")

    def test_cleanup_timeout_does_not_mask_first_error_or_lose_partial_session(self):
        with tempfile.TemporaryDirectory() as directory:
            broker, _ = self.broker(directory, stuck_target=True)
            broker.fail(ValueError("debugger API symbol identity/order differs"))
            saved = json.loads((Path(directory) / "session.json").read_bytes())
            self.assertEqual(saved["error"], "ValueError: debugger API symbol identity/order differs")
            self.assertEqual([e["stage"] for e in saved["cleanup_errors"]], ["wait-target"])
            self.assertIn("TimeoutExpired", saved["cleanup_errors"][0]["error"])
            self.assertFalse(saved["normal_detach"])
            self.assertFalse(saved["complete"])

    def test_first_failure_survives_an_early_receipt_write_error(self):
        with tempfile.TemporaryDirectory() as directory:
            broker, _ = self.broker(directory)
            save, calls = broker._save, []
            def fail_once():
                calls.append(1)
                if len(calls) == 1:
                    raise OSError("test write failure")
                save()
            broker._save = fail_once
            broker.fail(ValueError("first bootstrap error"))
            saved = json.loads((Path(directory) / "session.json").read_bytes())
            self.assertEqual(saved["error"], "ValueError: first bootstrap error")
            self.assertEqual([e["stage"] for e in saved["cleanup_errors"]], ["save-before-abort"])


if __name__ == "__main__":
    unittest.main()
