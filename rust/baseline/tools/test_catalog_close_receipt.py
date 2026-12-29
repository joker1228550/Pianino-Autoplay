"""Synthetic reader controls only; these records are never Windows evidence."""
from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from catalog_close_receipt import (CASES, MAIN_CLASS, PREFIX, READY, SCHEMA, SUFFIX,
                                   file_row, source_rows, verify, verify_pair)


def node(identifier, pid, hwnd, index, name):
    return dict(automation_id=identifier, name=name, process_id=pid,
                native_window_handle=hwnd if index == 0 else 0,
                class_name="Pianino.Semantic", runtime_id=[42, hwnd, index],
                parent="" if index == 0 else "pianino.studio", control_type=50033 if index == 0 else 50020,
                enabled=True, focusable=False, focused=False, offscreen=False, control=True,
                content=True, bounds_empty=False, bounds=[0, 0, 880, 520] if index == 0 else [20, 470, 800, 30],
                patterns=[])


def write(root, report, replies):
    lines = [(json.dumps(reply, ensure_ascii=False) + "\n").encode() for reply in [READY, *replies]]
    path = root / "accessibility-client-transcript.jsonl"
    path.write_bytes(b"".join(lines))
    report["transcript"] = file_row(path)
    for row, raw in zip(report["commands"], lines[1:]):
        row["response_bytes"], row["response_sha256"] = len(raw), sha256(raw).hexdigest()
    (root / "check.json").write_text(json.dumps(report, ensure_ascii=False), encoding="utf-8")


def fixture(root, case="duplicate-import", *, pid=4242, hwnd=1001, commit="a" * 40,
            exe_sha256="b" * 64, source_sha256="c" * 64, queue_sha256="d" * 64, notes=83):
    root.mkdir(parents=True, exist_ok=True)
    text = PREFIX + "synthetic write refusal" + SUFFIX
    owner, status = node("pianino.studio", pid, hwnd, 0, "Pianino Studio"), node("screen.status", pid, hwnd, 1, text)
    replies = [dict(ok=True, result=owner),
               dict(ok=True, result=dict(process_id=pid, focused="", nodes=[owner, status])),
               dict(ok=True, result=True)]
    report = dict(schema=SCHEMA, case=case, commit=commit, exe_sha256=exe_sha256, pid=pid, hwnd=hwnd,
                  passed=True, physical_input=False, physical_audio=False, full_acceptance=False,
                  source_files=source_rows(), warning=text, client=READY, client_exit=0,
                  dispatch=dict(api="SendMessageTimeoutW", message=0x10, wp=0, lp=0,
                                timeout_ms=1500, requests=1, result=0), observations=[], commands=[])
    for phase in ("before", "after-close", "after-uia"):
        report["observations"].append(dict(phase=phase, pid=pid, hwnd=hwnd, **{"class": MAIN_CLASS},
            visible=True, enabled=True, wait_result=258, state="Ready", notes=notes, frame=0,
            audition=0, dirty=0, catalog_open=int(case == "stale-write"), queue_sha256=queue_sha256,
            source_sha256=source_sha256))
    for number, (label, request) in enumerate((
            ("bind", dict(op="bind", pid=pid, hwnd=hwnd)), ("warning", dict(op="snapshot")),
            ("client_quit", dict(op="quit"))), 1):
        report["commands"].append(dict(ordinal=number, label=label, request=request))
    write(root, report, replies)
    return report, replies


def fixture_pair(root, proof):
    rows = []
    for index, (case, queue) in enumerate(zip(CASES, ("catalog-saved-queue.json", "catalog-stale-queue.json"))):
        directory = root / f"catalog-close-{case}"
        report, _ = fixture(directory, case, pid=4242 + index, hwnd=1001 + index,
            commit=proof["commit"], exe_sha256=proof["exe_sha256"], source_sha256=proof["midi_sha256"],
            queue_sha256=sha256((root / queue).read_bytes()).hexdigest(), notes=proof["catalog"]["document"]["initial_notes"])
        row = file_row(directory / "check.json")
        row.update(case=case, file=directory.name + "/check.json", second_close_pid=report["pid"], second_close_exit_code=0)
        rows.append(row)
    return rows


class CloseWarningReaderTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="pianino-close-reader-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def read(self, case="duplicate-import"):
        return verify(self.root, "a" * 40, "b" * 64, case, "d" * 64, "c" * 64, 83)

    def test_both_exact_read_only_warning_contracts_pass(self):
        for case in CASES:
            fixture(self.root, case)
            self.assertTrue(self.read(case)["passed"])

    def test_missing_wrong_hidden_or_empty_warning_is_not_a_close_refusal(self):
        changes = (lambda s: s.update(automation_id="unrelated.status"),
                   lambda s: s.update(name="A different error"),
                   lambda s: s.update(name=PREFIX + " " + SUFFIX),
                   lambda s: s.update(name=PREFIX + "reason without the queue review suffix"),
                   lambda s: s.update(name="Одно из действий очереди завершилось с ошибкой: synthetic write refusal Проверьте очередь. Чтобы выйти, повторите закрытие."),
                   lambda s: s.update(offscreen=True), lambda s: s.update(bounds_empty=True, bounds=[0, 0, 0, 0]),
                   lambda s: s.update(process_id=9999), lambda s: s.update(parent="unrelated"))
        for change in changes:
            report, replies = fixture(self.root)
            change(replies[1]["result"]["nodes"][1])
            report["warning"] = replies[1]["result"]["nodes"][1]["name"]
            write(self.root, report, replies)
            with self.assertRaises(ValueError):
                self.read()

    def test_early_exit_foreign_owner_and_changed_document_cannot_pass(self):
        for phase in range(3):
            for key, value in (("wait_result", 0), ("pid", 9999), ("hwnd", 9999),
                               ("class", "Foreign.Window"), ("visible", False), ("enabled", False),
                               ("state", "Playing"), ("frame", 1), ("notes", 84), ("audition", 1),
                               ("dirty", 1), ("catalog_open", 1), ("queue_sha256", "e" * 64),
                               ("source_sha256", "e" * 64), ("frame", False)):
                report, replies = fixture(self.root)
                report["observations"][phase][key] = value
                write(self.root, report, replies)
                with self.subTest(phase=phase, key=key), self.assertRaises(ValueError):
                    self.read()

    def test_uia_root_cannot_be_another_window_of_the_same_process(self):
        for at in (0, 1):
            report, replies = fixture(self.root)
            owner = replies[0]["result"] if at == 0 else replies[1]["result"]["nodes"][0]
            owner["native_window_handle"] = 9999
            write(self.root, report, replies)
            with self.assertRaises(ValueError):
                self.read()

    def test_missing_repeated_posted_or_failed_close_dispatch_is_rejected(self):
        for key, value in (("requests", 0), ("requests", 2), ("api", "PostMessageW"),
                           ("message", 0x12), ("result", 1), ("result", False), ("timeout_ms", 5000)):
            report, replies = fixture(self.root)
            report["dispatch"][key] = value
            write(self.root, report, replies)
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.read()

    def test_uia_errors_actions_or_unbound_reply_bytes_are_rejected(self):
        mutations = (lambda r, p: p[1].update(ok=False),
                     lambda r, p: r["commands"][1].update(request={"op": "invoke", "id": "catalog.back"}),
                     lambda r, p: r["commands"][0]["request"].update(hwnd=9999),
                     lambda r, p: r.update(client_exit=1), lambda r, p: r.update(warning="substituted"))
        for mutate in mutations:
            report, replies = fixture(self.root)
            mutate(report, replies)
            write(self.root, report, replies)
            with self.assertRaises(ValueError):
                self.read()
        fixture(self.root)
        with (self.root / "accessibility-client-transcript.jsonl").open("ab") as stream:
            stream.write(b"{}\n")
        with self.assertRaises(ValueError):
            self.read()

    def test_source_executable_or_failed_producer_cannot_be_rebound(self):
        for key, value in (("source_files", []), ("commit", "e" * 40),
                           ("exe_sha256", "e" * 64), ("passed", False), ("physical_audio", True)):
            report, replies = fixture(self.root)
            report[key] = value
            write(self.root, report, replies)
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.read()

    def test_pair_requires_two_bound_receipts_and_second_clean_explicit_closes(self):
        proof = dict(commit="a" * 40, exe_sha256="b" * 64, midi_sha256="c" * 64,
                     catalog=dict(document=dict(initial_notes=83)))
        (self.root / "catalog-saved-queue.json").write_bytes(b'{"Version":1,"Jobs":[]}')
        (self.root / "catalog-stale-queue.json").write_bytes(b'{"Version":1,"Jobs":[]}\n ')
        proof["catalog"]["close_refusals"] = fixture_pair(self.root, proof)
        verify_pair(proof, self.root)
        for mutate in (lambda p: p["catalog"]["close_refusals"].pop(),
                       lambda p: p["catalog"]["close_refusals"].reverse(),
                       lambda p: p["catalog"]["close_refusals"][0].update(second_close_exit_code=101),
                       lambda p: p["catalog"]["close_refusals"][0].update(second_close_exit_code=False),
                       lambda p: p["catalog"]["close_refusals"][1].update(second_close_pid=4242),
                       lambda p: p["catalog"]["close_refusals"][1].update(sha256="0" * 64)):
            altered = deepcopy(proof)
            mutate(altered)
            with self.assertRaises(ValueError):
                verify_pair(altered, self.root)


if __name__ == "__main__":
    unittest.main()
