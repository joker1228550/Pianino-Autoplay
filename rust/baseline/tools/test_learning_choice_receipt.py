"""Refuse unrelated failures and invented before/after Learning results."""
import copy
from hashlib import sha256
import json
from pathlib import Path
import tempfile
import unittest

from learning_choice_receipt import (BASELINE, CASES, DEFAULT, native_choice,
                                     stored_choice, validate_case, verify)


def profile(selected):
    fixed, level, speed = selected
    return b"PNASST1\0" + bytes((1, int(fixed), level, speed)) + bytes(4)


def nodes(selected):
    from assist_owner_receipt import LEVELS, MODES
    fixed, level, speed = selected
    return {"1001": {"selection_names": [MODES[level if fixed else 5]]},
            "1002": {"selection_names": [LEVELS[level]]},
            "1003": {"selection_names": [f"{speed}%"]}, "1006": {"enabled": True}}


def observation(expected, actual):
    return dict(expected=list(expected), layout="studio", owner_pid=41, owner_hwnd=82,
                prepared=dict(choice=list(actual), desk_speed=actual[2], frame=0, run_id=0,
                              phase=0, training=1, audition=0, game=0),
                source_before=[1000, 100_000, 0, 0, 0], source_after=[1000, 100_000, 0, 0, 0],
                source_before_sha256="a" * 64, source_after_sha256="a" * 64)


def receipt_fixture(root, mode):
    """Synthetic reader controls only; no fixture is emitted as native evidence."""
    from test_assist_owner_receipt import panel

    def retained(name, raw):
        (root / name).write_bytes(raw)
        return dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest())

    def snapshot(selected, pid):
        fixed, level, speed = selected
        rows = panel(level if fixed else 5, level, (50, 70, 85, 100).index(speed))
        for index in range(201, 206):
            rows[str(index)] = dict(name="Native label", control_type=50020,
                bounds=[5, index - 200, 10, 2], enabled=True, offscreen=False)
        for index, (ident, row) in enumerate(rows.items()):
            role = row["control_type"]
            row.update(automation_id=ident, process_id=pid, framework="Win32", parent="",
                native_window_handle=10000 + index, runtime_id=[42, index], bounds_empty=False,
                class_name={50003: "ComboBox", 50000: "Button", 50020: "Static"}[role],
                focusable=role != 50020, focused=False, control=True, content=True,
                patterns=[10001, 10005] if role == 50003 else [10000] if role == 50000 else [])
        return dict(process_id=pid, focused="1001", nodes=list(rows.values()))

    product = BASELINE if mode == "baseline" else "c" * 40
    report = dict(schema="pianino.learning-choice.native.v1", execution_completed=True,
        passed=True, mode=mode, product_commit=product, harness_commit="c" * 40,
        product_source_unchanged=True, product_source_files=[dict(file="product.rs")],
        harness_source_files=[dict(file="harness.py")], exe_sha256=sha256(b"tested app").hexdigest(),
        bank_sha256=sha256(b"piano bank").hexdigest(), commands=[], processes=[], process_exits=[],
        client_exit=0, learning_choices=[])
    for flag in ("physical_input", "physical_sound", "physical_game", "full_tz_accepted",
                 "production_acceptance", "forced_completion"):
        report[flag] = False
    inputs = dict(commit=product, exe_sha256=report["exe_sha256"], bank_sha256=report["bank_sha256"],
        worker_sha256=sha256(b"tested worker").hexdigest(), full_corpus=False, user_playlist=False)
    report["inputs_receipt"] = retained("product-inputs.json", json.dumps(inputs).encode())
    binaries = root.parent / "bin"
    binaries.mkdir(exist_ok=True)
    (binaries / "pianino-neon.exe").write_bytes(b"tested app")
    (binaries / "pianino-profile.exe").write_bytes(b"tested worker")
    lines = [json.dumps(dict(ready=True, apartment="MTA", api="System.Windows.Automation")).encode() + b"\n"]

    def command(label, request, result=True):
        raw = json.dumps(dict(ok=True, result=result), ensure_ascii=False).encode() + b"\n"
        ordinal = len(report["commands"]) + 1
        report["commands"].append(dict(ordinal=ordinal, label=label, request=request,
            response_bytes=len(raw), response_sha256=sha256(raw).hexdigest()))
        lines.append(raw)
        return ordinal

    for index, (label, expected) in enumerate(CASES):
        actual = DEFAULT if mode == "baseline" else expected
        row = observation(expected, actual)
        row.update(case=label, seed_pid=141 + index, owner_pid=241 + index, owner_hwnd=341 + index)
        row["seed_panel_snapshot"] = command(label + "-seed", dict(op="snapshot"),
            snapshot(expected, row["seed_pid"]))
        row["accepted_start"] = command(label + "-start", dict(op="invoke", id="1006"))
        row["accepted_stop"] = command(label + "-stop", dict(op="invoke", id="studio.stop"))
        row["learning_entry"] = command(label + "-entry", dict(op="invoke", id="learning.step.2"))
        row["panel_snapshot"] = command(label + "-restored", dict(op="snapshot"),
            snapshot(actual, row["owner_pid"]))
        row["preference_before"] = retained(label + "-before.bin", profile(expected))
        row["preference_after"] = retained(label + "-after.bin", profile(expected))
        report["learning_choices"].append(row)
        for owner, pid, hwnd in ((label, row["owner_pid"], row["owner_hwnd"]),
                                  (label + "-accept", row["seed_pid"], 441 + index)):
            report["processes"].append(dict(label=owner, pid=pid, hwnd=hwnd))
            report["process_exits"].append(dict(label=owner, pid=pid, code=0))
    command("quit", dict(op="quit"))
    report["transcript"] = retained("uia.jsonl", b"".join(lines))
    (root / "check.json").write_text(json.dumps(report), encoding="utf-8")
    return report


class LearningChoiceReadbackTests(unittest.TestCase):
    def test_baseline_requires_the_specific_default_reset_and_candidate_requires_the_accepted_choice(self):
        for _, expected in CASES:
            accepted = profile(expected)
            for mode, actual in (("baseline", DEFAULT), ("candidate", expected)):
                with self.subTest(mode=mode, expected=expected):
                    row = observation(expected, actual)
                    self.assertEqual(validate_case(row, mode, accepted, accepted, nodes(actual)), actual)
                    wrong = "candidate" if mode == "baseline" else "baseline"
                    with self.assertRaises(ValueError):
                        validate_case(row, wrong, accepted, accepted, nodes(actual))

    def test_baseline_rejects_unrelated_failure_or_changed_source(self):
        expected = CASES[0][1]
        accepted = profile(expected)
        original = observation(expected, DEFAULT)
        for key, value in (("frame", 1), ("run_id", 1), ("phase", 4), ("training", 0),
                           ("audition", 1), ("game", 1), ("desk_speed", 85)):
            with self.subTest(key=key):
                row = copy.deepcopy(original)
                row["prepared"][key] = value
                with self.assertRaises(ValueError):
                    validate_case(row, "baseline", accepted, accepted, nodes(DEFAULT))
        for key, value in (("source_after", [0, 100_000, 0, 0, 0]),
                           ("source_after_sha256", "b" * 64), ("owner_pid", 0),
                           ("owner_hwnd", 0), ("layout", "virtual")):
            with self.subTest(key=key):
                row = copy.deepcopy(original)
                row[key] = value
                with self.assertRaises(ValueError):
                    validate_case(row, "baseline", accepted, accepted, nodes(DEFAULT))
        unavailable = nodes(DEFAULT)
        unavailable["1006"]["enabled"] = False
        with self.assertRaises(ValueError):
            validate_case(original, "baseline", accepted, accepted, unavailable)

    def test_missing_damaged_or_rewritten_preferences_cannot_be_accepted_as_the_original_defect(self):
        expected = CASES[1][1]
        accepted = profile(expected)
        row = observation(expected, DEFAULT)
        for altered in (b"", b"PNASST9\0broken", b"PNASST1\0" + bytes(8), profile(DEFAULT)):
            with self.subTest(altered=altered):
                with self.assertRaises(ValueError):
                    validate_case(row, "baseline", altered, altered, nodes(DEFAULT))
                with self.assertRaises(ValueError):
                    validate_case(row, "baseline", accepted, altered, nodes(DEFAULT))
        with self.assertRaises(ValueError):
            validate_case(observation(DEFAULT, DEFAULT), "baseline", profile(DEFAULT),
                          profile(DEFAULT), nodes(DEFAULT))

    def test_actual_native_selection_and_exact_slot_are_required(self):
        expected = CASES[1][1]
        self.assertEqual(native_choice(nodes(expected)), expected)
        self.assertEqual(stored_choice(profile(expected), "studio"), expected)
        self.assertIsNone(stored_choice(profile(expected), "virtual"))
        for control in ("1001", "1002", "1003", "1006"):
            malformed = nodes(expected)
            del malformed[control]
            with self.subTest(control=control), self.assertRaises(ValueError):
                native_choice(malformed)

    def test_whole_reader_binds_two_restarted_owners_transcript_and_exact_product_binaries(self):
        for mode in ("baseline", "candidate"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as directory:
                root = Path(directory) / "proof"
                root.mkdir()
                receipt_fixture(root, mode)
                result = verify(root)
                self.assertTrue(result["passed"])
                self.assertEqual(result["cases"], 2)
                self.assertEqual(result["baseline_defect_reproduced"], mode == "baseline")

    def test_whole_reader_refuses_stale_binary_missing_real_snapshot_or_unclean_restart(self):
        mutations = (
            lambda row: row.update(product_commit="d" * 40),
            lambda row: row.update(product_source_unchanged=False),
            lambda row: row.update(client_exit=1),
            lambda row: row["learning_choices"][0].update(panel_snapshot=2),
            lambda row: row["learning_choices"][0].update(seed_panel_snapshot=2),
            lambda row: row["learning_choices"][0].update(seed_pid=241),
            lambda row: row["processes"][0].update(hwnd=1),
            lambda row: row["process_exits"][0].update(code=1),
            lambda row: row["commands"][0].update(response_sha256="0" * 64),
            lambda row: row["learning_choices"][0]["preference_after"].update(sha256="0" * 64),
        )
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "proof"
            root.mkdir()
            original = receipt_fixture(root, "baseline")
            for index, mutation in enumerate(mutations):
                report = copy.deepcopy(original)
                mutation(report)
                (root / "check.json").write_text(json.dumps(report), encoding="utf-8")
                with self.subTest(mutation=index), self.assertRaises(ValueError):
                    verify(root)
            (root / "check.json").write_text(json.dumps(original), encoding="utf-8")
            (root.parent / "bin/pianino-neon.exe").write_bytes(b"unrelated app")
            with self.assertRaisesRegex(ValueError, "executable differs"):
                verify(root)


if __name__ == "__main__":
    unittest.main()
