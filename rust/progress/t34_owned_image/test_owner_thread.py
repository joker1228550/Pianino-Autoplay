"""Pure/fake-native owner-thread contracts; no Windows target or UIA run."""
import copy
import ctypes as C
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import owner_thread as subject

PID, TID, HWND, THREAD_HANDLE, PROCESS_HANDLE = 121, 242, 363, 484, 605
IMAGE = "a" * 64
NONCE = "b" * 32
PROCESS_BIRTH = subject.FILETIME_UNIX_EPOCH + 10_000_000
THREAD_BIRTH = subject.FILETIME_UNIX_EPOCH + 20_000_000


class FakeClock:
    def __init__(self, *, step=1):
        self.mono, self.utc, self.step = 1000, 10_000_000_000, step

    def __call__(self):
        value = {"monotonic_ns": self.mono, "utc_ns": self.utc}
        self.mono += self.step
        return value


class FakeOwned:
    def __init__(self):
        self.process = SimpleNamespace(pid=PID)
        self.handle, self.image_sha256 = PROCESS_HANDLE, IMAGE
        self.live_calls = 0
        self.fail = False

    def live(self):
        self.live_calls += 1
        if self.fail:
            raise ValueError("owned process changed")


class FakeApi:
    def __init__(self):
        self.calls = []
        self.windows = []
        self.waits = []
        self.info = {"pid": PID, "tid": TID, "creation_filetime": THREAD_BIRTH, "handle_flags": 0}
        self.process_birth = PROCESS_BIRTH
        self.open_result = THREAD_HANDLE
        self.fail_at = None
        self.close_failure = False

    def call(self, name, handle):
        self.calls.append((name, handle))
        if self.fail_at == name:
            raise OSError(5, "controlled " + name + " failure")

    def window(self, hwnd):
        self.call("window", hwnd)
        return copy.deepcopy(self.windows.pop(0) if self.windows else {"pid": PID, "tid": TID})

    def open(self, tid):
        self.call("open", tid)
        return self.open_result

    def process_creation(self, handle):
        self.call("process_creation", handle)
        return self.process_birth

    def thread(self, handle):
        self.call("thread", handle)
        return copy.deepcopy(self.info)

    def wait(self, handle):
        self.call("wait", handle)
        return self.waits.pop(0) if self.waits else subject.WAIT_TIMEOUT

    def close(self, handle):
        self.call("close", handle)
        if self.close_failure:
            raise OSError(6, "controlled close failure")


def frame(ordinal, phase):
    return {"ordinal": ordinal, "phase": phase, "pid": PID,
            "file": f"{ordinal:02d}-{phase}.raw", "bytes": 123,
            "sha256": f"{ordinal:064x}", "records": [], "handle_types": {},
            "root_cause_proven": False}


FRAMES = [frame(1, "attached"), frame(2, "settled_50"), frame(3, "detach")]


def make_owner(*, api=None, clock=None):
    owned, api, clock = FakeOwned(), api or FakeApi(), clock or FakeClock()
    owner = subject.OwnerThread(owned, HWND, api=api, clock=clock)
    return owner, owned, api, clock


def full_report(*, clock=None):
    owner, owned, api, clock = make_owner(clock=clock)
    guards = []
    for item in FRAMES:
        owner.sample(item, lambda: guards.append(len(api.calls)), nonce=NONCE)
    owner.close()
    return owner.report(), owner, owned, api, clock, guards


def validate(report, **changed):
    values = dict(pid=PID, hwnd=HWND, image_sha256=IMAGE, nonce=NONCE, frames=FRAMES)
    values.update(changed)
    return subject.validate(report, **values)


class OwnedThreadContracts(unittest.TestCase):
    def test_complete_lifecycle_binds_exact_frames_and_observer_handle_only(self):
        report, owner, owned, api, clock, guards = full_report()
        result = validate(report)
        self.assertEqual((result["owner_pid"], result["owner_tid"], result["samples"]), (PID, TID, 3))
        self.assertFalse(result["apartment_observed"])
        self.assertFalse(result["cache_policy_proven"])
        self.assertFalse(result["event_ownership_proven"])
        self.assertEqual([x for x in api.calls if x[0] == "close"], [("close", THREAD_HANDLE)])
        self.assertTrue(all(h == PROCESS_HANDLE for name, h in api.calls if name == "process_creation"))
        self.assertTrue(all(h == THREAD_HANDLE for name, h in api.calls if name in ("thread", "wait", "close")))
        self.assertEqual(len(guards), 6)
        self.assertTrue(all(a < b for a, b in zip(guards[::2], guards[1::2])))
        self.assertEqual(set(report["samples"][0]["frame"]), set(subject.FRAME_KEYS))

    def test_equal_monotonic_ticks_are_valid_and_do_not_invent_elapsed_time(self):
        report, *_ = full_report(clock=FakeClock(step=0))
        self.assertEqual(validate(report)["samples"], 3)
        self.assertEqual(report["initial"]["started"], report["close"]["finished"])

    def test_utc_clock_is_not_mistaken_for_monotonic_order(self):
        owner, _, _, clock = make_owner()
        clock.utc -= 1_000_000_000
        for item in FRAMES:
            owner.sample(item, lambda: None, nonce=NONCE)
        owner.close()
        self.assertEqual(validate(owner.report())["samples"], 3)

    def test_realtime_correction_does_not_reject_exact_held_object_identity(self):
        api, clock = FakeApi(), FakeClock()
        api.process_birth = THREAD_BIRTH + 1000
        api.info["creation_filetime"] = PROCESS_BIRTH
        clock.utc = 100_000_000  # Raw realtime is now before either creation timestamp.
        owner, _, _, _ = make_owner(api=api, clock=clock)
        for item in FRAMES:
            owner.sample(item, lambda: None, nonce=NONCE)
        owner.close()
        result = validate(owner.report())
        self.assertEqual(result["process_creation_filetime"], THREAD_BIRTH + 1000)
        self.assertEqual(result["thread_creation_filetime"], PROCESS_BIRTH)
        self.assertFalse(result["apartment_observed"])

    def test_initial_foreign_pid_is_refused_before_open(self):
        api = FakeApi()
        api.windows = [{"pid": PID + 1, "tid": TID}]
        with self.assertRaises(subject.OwnerThreadError) as error:
            make_owner(api=api)
        self.assertNotIn("open", [name for name, _ in api.calls])
        self.assertFalse(error.exception.report["close"]["attempted"])

    def test_invalid_open_handle_is_never_passed_to_close(self):
        for result in (None, 0, -1, (1 << 64) - 1, True, 1.0):
            api = FakeApi()
            api.open_result = result
            with self.subTest(result=result), self.assertRaises(subject.OwnerThreadError):
                make_owner(api=api)
            self.assertNotIn("close", [name for name, _ in api.calls])

    def test_open_failure_does_not_claim_an_owned_handle(self):
        api = FakeApi()
        api.fail_at = "open"
        with self.assertRaises(subject.OwnerThreadError) as error:
            make_owner(api=api)
        self.assertFalse(error.exception.report["close"]["attempted"])
        self.assertEqual(error.exception.report["error"]["operation"], "initial")

    def test_post_open_identity_or_liveness_refusal_closes_exact_original_handle(self):
        changes = [lambda a: a.info.update(pid=PID + 1), lambda a: a.info.update(tid=TID + 1),
                   lambda a: a.info.update(handle_flags=1), lambda a: a.info.update(handle_flags=True),
                   lambda a: a.info.update(creation_filetime=0),
                   lambda a: a.info.update(creation_filetime=True),
                   lambda a: setattr(a, "waits", [0]), lambda a: setattr(a, "waits", [258, 0xffffffff]),
                   lambda a: setattr(a, "windows", [{"pid": PID, "tid": TID}, {"pid": PID, "tid": TID + 1}])]
        for change in changes:
            api = FakeApi()
            change(api)
            with self.subTest(change=change), self.assertRaises(subject.OwnerThreadError) as error:
                make_owner(api=api)
            self.assertEqual([x for x in api.calls if x[0] == "close"], [("close", THREAD_HANDLE)])
            self.assertTrue(error.exception.report["close"]["success"])

    def test_constructor_query_failure_preserves_primary_and_cleanup_failure(self):
        api = FakeApi()
        api.fail_at = "thread"
        api.close_failure = True
        with self.assertRaises(subject.OwnerThreadError) as error:
            make_owner(api=api)
        report = error.exception.report
        self.assertIn("thread failure", report["error"]["message"])
        self.assertIn("close failure", report["close"]["error"]["message"])
        self.assertFalse(report["close"]["success"])

    def test_paused_guard_before_observation_prevents_native_reads(self):
        owner, _, api, _ = make_owner()
        before = list(api.calls)

        def refuse():
            raise ValueError("owned debugger not paused")

        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[0], refuse, nonce=NONCE)
        self.assertEqual(api.calls, before)
        owner.close()

    def test_paused_guard_after_observation_refuses_unbound_sample(self):
        owner, _, api, _ = make_owner()
        count = 0

        def guard():
            nonlocal count
            count += 1
            if count == 2:
                raise ValueError("lost pause after observation")

        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[0], guard, nonce=NONCE)
        self.assertEqual(owner.report()["samples"], [])
        owner.close()

    def test_revoked_process_is_refused_before_window_reads(self):
        owner, owned, api, _ = make_owner()
        owned.fail = True
        before = list(api.calls)
        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[0], lambda: None, nonce=NONCE)
        self.assertEqual(api.calls, before)
        owner.close()

    def test_changed_thread_or_process_generation_refuses_continuity(self):
        changes = [lambda a: a.info.update(creation_filetime=THREAD_BIRTH + 1),
                   lambda a: setattr(a, "process_birth", PROCESS_BIRTH + 1),
                   lambda a: a.info.update(tid=TID + 1),
                   lambda a: setattr(a, "waits", [258, 0])]
        for change in changes:
            owner, _, api, _ = make_owner()
            change(api)
            with self.subTest(change=change), self.assertRaises(subject.OwnerThreadError):
                owner.sample(FRAMES[0], lambda: None, nonce=NONCE)
            owner.close()

    def test_bad_frame_or_nonce_refused_before_any_native_observation(self):
        changes = [lambda f: f.update(pid=PID + 1), lambda f: f.update(ordinal=2),
                   lambda f: f.update(bytes=True), lambda f: f.update(file="../attached.raw"),
                   lambda f: f.update(sha256="A" * 64)]
        for change in changes:
            owner, _, api, _ = make_owner()
            item = copy.deepcopy(FRAMES[0])
            change(item)
            before = list(api.calls)
            with self.subTest(change=change), self.assertRaises(subject.OwnerThreadError):
                owner.sample(item, lambda: None, nonce=NONCE)
            self.assertEqual(api.calls, before)
            owner.close()
        owner, _, api, _ = make_owner()
        owner.sample(FRAMES[0], lambda: None, nonce=NONCE)
        before = list(api.calls)
        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[1], lambda: None, nonce="c" * 32)
        self.assertEqual(api.calls, before)
        owner.close()

    def test_failed_observation_cannot_resume_or_relabel_previous_frame(self):
        owner, _, api, _ = make_owner()
        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[1], lambda: None, nonce=NONCE)
        before = list(api.calls)
        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[0], lambda: None, nonce=NONCE)
        self.assertEqual(api.calls, before)
        owner.close()

    def test_close_is_idempotent_and_no_new_native_read_is_allowed(self):
        report, owner, _, api, _, _ = full_report()
        before = list(api.calls)
        self.assertEqual(owner.close(), report["close"])
        self.assertEqual(api.calls, before)
        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(FRAMES[0], lambda: None, nonce=NONCE)
        self.assertEqual(api.calls, before)

    def test_failed_close_is_preserved_without_reclosing_a_numeric_handle(self):
        owner, _, api, _ = make_owner()
        api.close_failure = True
        for _ in range(2):
            with self.assertRaises(subject.OwnerThreadError):
                owner.close()
        self.assertEqual([x for x in api.calls if x[0] == "close"], [("close", THREAD_HANDLE)])
        self.assertFalse(owner.report()["close"]["success"])

    def test_bad_close_clock_still_releases_the_owned_handle(self):
        owner, _, api, clock = make_owner()
        clock.mono = 0
        with self.assertRaises(subject.OwnerThreadError):
            owner.close()
        self.assertEqual([x for x in api.calls if x[0] == "close"], [("close", THREAD_HANDLE)])
        self.assertTrue(owner.report()["close"]["success"])
        self.assertEqual(owner.report()["status"], "failed")

    def test_reports_do_not_expose_mutable_internal_identity(self):
        report, owner, *_ = full_report()
        initial = owner.initial
        initial["tid"] += 1
        report["samples"][0]["tid"] += 1
        self.assertEqual(validate(owner.report())["owner_tid"], TID)

    def test_sample_count_bound_prevents_more_native_reads(self):
        owner, _, api, _ = make_owner()
        for index in range(1, 65):
            owner.sample(frame(index, "attached" if index == 1 else "probe"), lambda: None, nonce=NONCE)
        before = list(api.calls)
        with self.assertRaises(subject.OwnerThreadError):
            owner.sample(frame(65, "detach"), lambda: None, nonce=NONCE)
        self.assertEqual(api.calls, before)
        owner.close()


class PureReaderContracts(unittest.TestCase):
    def setUp(self):
        self.report = full_report()[0]

    def test_reader_requires_external_owner_identity_and_frame_closure(self):
        for changed in (dict(pid=PID + 1), dict(hwnd=HWND + 1), dict(image_sha256="c" * 64),
                        dict(nonce="c" * 32), dict(frames=FRAMES[:-1]), dict(frames=list(reversed(FRAMES)))):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                validate(self.report, **changed)

    def test_reader_refuses_frame_drift_order_duplicate_and_missing(self):
        changes = [lambda r: r["samples"][0]["frame"].update(sha256="c" * 64),
                   lambda r: r["samples"][1].update(ordinal=1),
                   lambda r: r["samples"].reverse(), lambda r: r["samples"].pop(),
                   lambda r: r["samples"].append(copy.deepcopy(r["samples"][0]))]
        for change in changes:
            value = copy.deepcopy(self.report)
            change(value)
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(value)

    def test_reader_refuses_consistent_rebinding_after_original_thread(self):
        value = copy.deepcopy(self.report)
        for sample in value["samples"]:
            sample["tid"] += 1
            sample["window_before"]["tid"] += 1
            sample["window_after"]["tid"] += 1
        with self.assertRaisesRegex(ValueError, "held identity changed"):
            validate(value)

    def test_reader_requires_raw_before_after_identity_and_live_states(self):
        changes = [lambda r: r["samples"][0]["window_after"].update(pid=PID + 1),
                   lambda r: r["samples"][0].update(wait_before_result=0),
                   lambda r: r["samples"][0].update(wait_result=0xffffffff),
                   lambda r: r["samples"][0].update(handle_inheritable=True),
                   lambda r: r["samples"][0].update(thread_creation_filetime=THREAD_BIRTH + 1)]
        for change in changes:
            value = copy.deepcopy(self.report)
            change(value)
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(value)

    def test_reader_rejects_boolean_float_integer_and_scope_aliases(self):
        changes = [lambda r: r["initial"].update(opened_access=float(subject.ACCESS)),
                   lambda r: r["samples"][0].update(ordinal=True),
                   lambda r: r["samples"][0]["frame"].update(bytes=123.0),
                   lambda r: r["samples"][0]["finished"].update(monotonic_ns=True),
                   lambda r: r["samples"][0]["window_before"].update(tid=float(TID)),
                   lambda r: r["scope"].update(apartment_observed=0),
                   lambda r: r["limits"].update(samples=64.0),
                   lambda r: r["close"].update(success=1)]
        for change in changes:
            value = copy.deepcopy(self.report)
            change(value)
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(value)

    def test_reader_rejects_backwards_samples_early_close_and_invalid_birth(self):
        changes = [lambda r: r["samples"][0]["started"].update(monotonic_ns=0),
                   lambda r: r["samples"][0]["finished"].update(monotonic_ns=0),
                   lambda r: r["close"]["started"].update(monotonic_ns=0),
                   lambda r: r["initial"].update(thread_creation_filetime=0)]
        for change in changes:
            value = copy.deepcopy(self.report)
            change(value)
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(value)

    def test_failed_or_partial_report_cannot_be_promoted_to_completed(self):
        for change in (lambda r: r.update(error={"operation": "sample", "kind": "ValueError", "message": "failed"}),
                       lambda r: r.update(status="incomplete"), lambda r: r.update(close=None),
                       lambda r: r["close"].update(error={"message": "close failed"})):
            value = copy.deepcopy(self.report)
            change(value)
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate(value)


class FakeFunction:
    def __init__(self, name, calls):
        self.name, self.calls = name, calls

    def __call__(self, *args):
        self.calls.append((self.name, args))
        if self.name == "GetWindowThreadProcessId":
            args[1]._obj.value = PID
            return TID
        if self.name == "OpenThread":
            return THREAD_HANDLE
        if self.name == "GetThreadId":
            return TID
        if self.name == "GetProcessIdOfThread":
            return PID
        if self.name in ("GetThreadTimes", "GetProcessTimes"):
            birth = THREAD_BIRTH if self.name == "GetThreadTimes" else PROCESS_BIRTH
            args[1]._obj.low, args[1]._obj.high = birth & 0xffffffff, birth >> 32
            args[2]._obj.low, args[2]._obj.high = 0xDEADBEEF, 0x12345678
            return 1
        if self.name == "GetHandleInformation":
            args[1]._obj.value = 0
            return 1
        if self.name == "WaitForSingleObject":
            return subject.WAIT_TIMEOUT
        if self.name == "CloseHandle":
            return 1
        raise AssertionError(self.name)


class NativeDeclarationContracts(unittest.TestCase):
    def test_fixed_width_declarations_and_exact_query_only_calls(self):
        calls, functions = [], {}

        class Library:
            def __getattr__(self, name):
                functions.setdefault(name, FakeFunction(name, calls))
                return functions[name]

        with patch.object(subject.os, "name", "nt"), patch.object(subject.C, "WinDLL", lambda *a, **kw: Library(), create=True):
            api = subject.NativeThreadApi()
            owner, _, _, _ = make_owner(api=api)
            for item in FRAMES:
                owner.sample(item, lambda: None, nonce=NONCE)
            owner.close()
        self.assertEqual(validate(owner.report())["thread_creation_filetime"], THREAD_BIRTH)
        self.assertEqual((C.sizeof(subject.U32), C.sizeof(subject.BOOL), C.sizeof(subject.FILETIME)), (4, 4, 8))
        self.assertEqual((subject.FILETIME.low.offset, subject.FILETIME.high.offset), (0, 4))
        self.assertEqual(functions["OpenThread"].argtypes, [subject.U32, subject.BOOL, subject.U32])
        self.assertIs(functions["OpenThread"].restype, subject.HANDLE)
        self.assertEqual([args for name, args in calls if name == "OpenThread"], [(subject.ACCESS, False, TID)])
        self.assertEqual([args for name, args in calls if name == "CloseHandle"], [(THREAD_HANDLE,)])
        self.assertTrue(all(args == (THREAD_HANDLE, 0) for name, args in calls if name == "WaitForSingleObject"))
        self.assertEqual(set(functions), {"GetWindowThreadProcessId", "OpenThread", "GetThreadId", "GetProcessIdOfThread",
                                         "GetThreadTimes", "GetProcessTimes", "GetHandleInformation", "WaitForSingleObject", "CloseHandle"})

    def test_native_wait_failure_preserves_win32_error_and_closes_owned_handle(self):
        calls = []

        class Library:
            def __getattr__(self, name):
                return FakeFunction(name, calls)

        with patch.object(subject.os, "name", "nt"), patch.object(subject.C, "WinDLL", lambda *a, **kw: Library(), create=True), \
             patch.object(subject.C, "get_last_error", lambda: 5, create=True):
            api = subject.NativeThreadApi()
            api._wait = lambda handle, timeout: 0xffffffff
            with self.assertRaises(subject.OwnerThreadError) as error:
                make_owner(api=api)
        self.assertIsInstance(error.exception.__cause__, OSError)
        self.assertEqual(error.exception.__cause__.errno, 5)
        self.assertEqual(error.exception.report["error"]["kind"], type(error.exception.__cause__).__name__)
        self.assertIn("0xffffffff", error.exception.report["error"]["message"])
        self.assertIn("5", error.exception.report["error"]["message"])
        self.assertEqual([args for name, args in calls if name == "CloseHandle"], [(THREAD_HANDLE,)])

    def test_non_windows_native_path_is_explicit_unavailable(self):
        with patch.object(subject.os, "name", "posix"), self.assertRaisesRegex(ValueError, "Windows thread observation unavailable"):
            subject.NativeThreadApi()


if __name__ == "__main__":
    unittest.main()
