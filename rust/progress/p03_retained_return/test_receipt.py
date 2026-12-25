"""Offline reader/route controls. Synthetic records are never native evidence."""
import copy
import csv
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import receipt as r
import driver
from browser_window import png_bytes


def calibration_bytes():
    raw = b"PNCAL001" + bytes.fromhex(r.digest(b"synthetic test display/config"))
    raw += struct.pack("<QBqqIqqI", 1700000000, 1, 33000, 1000, 12, 150000, 1000, 12)
    return raw + bytes.fromhex(r.digest(raw))


def descriptor(root, relative, data):
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return dict(file=relative, **r.record(path))


def node(name, ordinal, *, enabled=True, label=None, role=50000, help_text=""):
    return dict(automation_id=name, runtime_id=[42, ordinal], process_id=4000,
                name=label or name, control_type=role, enabled=enabled, focusable=True,
                focused=False, offscreen=False, control=True, content=True, bounds_empty=False,
                bounds=[20, 20, 880, 520] if name == "pianino.studio" else
                    [30 + ordinal % 6 * 120, 30 + ordinal % 3 * 40, 100, 25],
                patterns=[10000] if role == 50000 else [],
                parent="" if name == "pianino.studio" else "pianino.studio", help=help_text)


def fixture(root):
    golden = (r.ROOT / r.review.SELF_FIXTURE).read_bytes()
    assert r.digest(golden) == "635688bbe0997df1b7aed6dac8e45129f070524053ec626a85a74526272874f1"
    a = r.review.decode_detail(golden)
    raw_profile = calibration_bytes()
    profile_name = "p04-" + raw_profile[8:40].hex() + ".bin"
    calibrated = r.profile(raw_profile, profile_name)
    timing = (calibrated["offset_us"], calibrated["identity"])
    b = copy.deepcopy(a)
    b["id"] = 2
    b["created_ms"] += 1
    b["context"] = r.context(timing)
    b["snapshot"]["plan"].update(offset_ms=150.0, timing_identity=timing[1])
    for event in b["snapshot"]["events"][:6]:
        event["actual_frame"] += 6615
        event["error_ms"] = r.review.millis(event["actual_frame"]) - 150.0 - r.review.millis(event["expected_frame"])
    raw_b = r.review.encode_test_detail(b)
    r.review.decode_detail(raw_b)
    reports = [a, b]
    report = dict(schema=r.SCHEMA, proof_commit="a" * 40, product_commit=r.PRODUCT,
        exe_sha256="b1abdcf1ea58e19223b2ec21e6827ac62be6830cd35444c0789cf5e1345a26d4",
        bank_sha256="32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6",
        physical_input=False, physical_sound=False, full_acceptance=False, rebuilt=False,
        passed=True, failure=None, clean_exits=1, cleanup_errors=[],
        processes=[dict(label="retained-return", pid=4000, hwnd=5000, ci=True)],
        process_exits=[dict(label="retained-return", pid=4000, code=0)],
        commands=[], observations=[], captures=[], strikes=[], keys=[], checkpoints=[],
        calibration=dict(responses=[]), driver_process=dict(pid=4002, supervisor_pid=4003,
            bootstrap_sha256=r.digest(b"a" * 64), assigned_before_start=True),
        client_startup=dict(phase="client-bootstrap", timeout_ms=30000, startup_ms=100,
                            pid=4001, exit_code=None, ready=True),
        client=dict(ready=True, apartment="MTA", api="System.Windows.Automation"), client_exit=0,
        duration_ms=40000)
    report["fixture"] = descriptor(root, "sandbox/attempt-review.mid", r.review.fixture_bytes())
    report["calibration"].update(decoded=calibrated, file=descriptor(root,
        "sandbox/Local/PianinoStudio/NeonPreview/" + profile_name, raw_profile))
    for name in ("neon-performance-results3187.json", "neon-performance-results3187.json.bak"):
        descriptor(root, "sandbox/Practice/Records/" + name, r.review.ranking_bytes())
    for detail, raw in ((a, golden), (b, raw_b)):
        descriptor(root, f'sandbox/Practice/AttemptReviews/{detail["id"]:032x}.pnreview', raw)
    rows = []
    for i in range(4):
        fragment = i in (1, 3)
        selected = None if i == 0 else timing
        binding = r.review.adaptive_binding(fragment)
        binding.update(calibration=selected, timing=(0.0, 0) if i == 0 else (150.0, timing[1]))
        identity = 1700000000000000000 + i
        fields = [str(identity // 1_000_000), "Attempt review", "Отрезок" if fragment else "Пьеса", "Завершено",
                  "100", "Лёгкий", "Лёгкий", r.digest(r.review.adaptive_plan(binding)),
                  str(binding["start"]), str(binding["end"]), "0" if i == 0 else "150000", "1",
                  "2" if fragment else "8", "0" if fragment else "6", "0", "0", "2", "0",
                  "0" if fragment else "600", "0" if fragment else "6", "0.00" if fragment else "75.00",
                  "D" if fragment else "B", ""]
        rows.append(dict(id=identity, fields=fields))
        summary = r.review.encode_test_summary(rows)
        stream = io.StringIO(newline="")
        writer = csv.writer(stream, delimiter=";", lineterminator="\r\n")
        writer.writerow(r.HEADER)
        for row in reversed(rows):
            writer.writerow([f'id-{row["id"]:032x}', *row["fields"]])
        csv_raw = b"\xef\xbb\xbf" + stream.getvalue().encode()
        name = r.CHECKPOINTS[i]
        folder = "snapshots/" + name + "/"
        detail, raw = (a, golden) if i < 2 else (b, raw_b)
        report["checkpoints"].append(dict(name=name,
            detail_name=f'{detail["id"]:032x}.pnreview',
            observation=("a_exported", "a_after_local_exported", "b_exported", "b_after_saved_exported")[i],
            summary=descriptor(root, folder + "summary.pnh", summary),
            csv=descriptor(root, folder + "history.csv", csv_raw),
            csv_origin=descriptor(root, f"sandbox/Practice/practice-{i+1}.csv", csv_raw),
            detail=descriptor(root, folder + "detail.pnreview", raw)))
    descriptor(root, "sandbox/Practice/practice.pnh", summary)
    for take, offset in (("a", 0), ("b", 150)):
        for ms in r.review.HIT_TIMES:
            planned = ms + offset
            before = planned * 441 // 10
            report["strikes"].append(dict(pid=4000, hwnd=5000, key=81, planned_ms=planned,
                before_frame=before, after_frame=before + 44, physical=False, scan=16,
                keydown_lparam=1 | (16 << 16), keyup_lparam=1 | (16 << 16) | (1 << 30) | (1 << 31),
                message="WM_KEYDOWN/WM_KEYUP", take=take))
    lines = [(json.dumps(report["client"]) + "\n").encode()]
    snapshots = {}
    def command(label, request, response):
        raw = (json.dumps(response, ensure_ascii=False) + "\n").encode()
        lines.append(raw)
        row = dict(ordinal=len(report["commands"]) + 1, label=label, request=request,
                   response_bytes=len(raw), response_sha256=r.digest(raw))
        report["commands"].append(row)
        return row["ordinal"]
    command("bind_owned", dict(op="bind", pid=4000, hwnd=5000), {"ok": True})
    next_action, last_action = 0, None
    for index, (stage, predecessor) in enumerate(zip(r.STAGES, r.STAGE_ACTIONS, strict=True), 1):
        while last_action != predecessor:
            label, identity = r.ACTIONS[next_action]; next_action += 1; last_action = label
            response = dict(ok=False, error="System.Windows.Automation.ElementNotEnabledException") if label in ("a_repeat_denied", "b_resave_denied") else dict(ok=True)
            command(label, dict(op="invoke", id=identity, text="", number=0), response)
        values = {str(k): 0 for k in r.METRICS}
        values.update({"70": 9, "8": 8, "4": 1, "5": 100, "1": 6, "7": 2, "20": 8,
                       "3": 600, "14": 176400, "15": 211680, "18": 100, "12": 1})
        phase = "Finished"
        if stage in ("ready", "saved_setup"):
            phase = "Ready"
        values.update({"695": 3, "697": 1})
        if stage in ("ready", "closed_before_f6", "f6_screen", "calibration_review", "calibration_saved", "closed_before_b"):
            values["12"] = 0
        if stage in ("ready", "saved_setup"):
            values.update({"1": 0, "7": 0, "20": 0, "3": 0})
        if index >= r.STAGES.index("calibration_saved") + 1:
            values.update({"54": 1, "55": 150000})
        if stage == "f6_screen":
            values["50"] = 1
        if stage == "calibration_review":
            values.update({"50": 3, "56": 33000})
        if stage == "local_setup":
            values["12"] = 2
        if stage in ("local_finished", "saved_finished"):
            values.update({"12": 3, "1": 0, "7": 2, "20": 2, "3": 0, "8": 2})
        if stage in ("local_finished", "b_finished", "b_live", "b_saved", "b_exported", "saved_finished",
                     "saved_returned", "b_current", "b_resaved", "b_after_saved_exported"):
            values["57"] = 150000
        review = {str(k): 0 for k in r.review.REVIEW_KEYS}
        review["19"] = 1
        if stage in ("a_list", "b_list"):
            review["0"] = 1
        if stage in ("a_mismatch", "a_repeat_refused", "b_detail", "saved_returned") or stage.startswith("b_event_"):
            review["0"] = 2
        if stage in ("saved_setup", "saved_finished"):
            review["0"] = 4
            review["14"], review["15"] = 1, 123
        is_b = stage in ("b_detail", "saved_returned") or stage.startswith("b_event_")
        if is_b:
            review["3"] = 1
            review["5"] = 7 if stage == "saved_returned" else int(stage.split("_")[-1]) if stage.startswith("b_event_") else 0
        saved_stage = stage in ("a_saved", "a_resaved", "b_saved")
        disabled_save = stage in ("a_saved", "a_resaved", "b_saved", "b_current", "b_resaved")
        status = "Разбор сохранён. Он доступен после повторного открытия" if saved_stage else "Готово"
        nodes = [node("pianino.studio", index * 100, role=50033),
                 node("screen.status", index * 100 + 1, label=status, role=50020),
                 node("review.saved", index * 100 + 2), node("review.save", index * 100 + 3, enabled=not disabled_save),
                 node("review.repeat", index * 100 + 4, enabled=is_b)]
        if review["0"] == 2:
            detail, raw = (b, raw_b) if is_b else (a, golden)
            signed = lambda x: x if x < 1 << 63 else x - (1 << 64)
            review.update({str(6 + n): signed(int.from_bytes(bytes.fromhex(r.digest(raw))[n*8:(n+1)*8], "little")) for n in range(4)})
            review.update({"10": detail["id"], "11": 0, "2": 8})
            nodes.extend((node("review.current", index * 100 + 5),
                node("review.summary", index * 100 + 6, role=50020,
                     label="Завершено · 100% · попадания 6 из 8 · пропуски 2 · лишние 0 · событий 8"),
                node("review.context", index * 100 + 7, role=50020, label=(
                    "Версия партии и профиль ввода совпадают · сохранённая попытка только для просмотра" if is_b else
                    "Другая версия партии или профиль ввода · только просмотр, без применения к текущей партии"))))
            for event_index, event in enumerate(detail["snapshot"]["events"]):
                nodes.append(node(f"review.event.{event_index}", index * 100 + 10 + event_index,
                    label=r.review.event_name(event), role=50020, help_text=r.review.event_help(event)))
        snapshot = dict(process_id=4000, nodes=nodes, focused="")
        ordinal = command(stage + "_snapshot_0", {"op": "snapshot"}, dict(ok=True, result=snapshot))
        snapshots[ordinal] = {n["automation_id"]: n for n in nodes}
        report["observations"].append(dict(step=stage, pid=4000, hwnd=5000, command=ordinal,
            phase=phase, values=values, review=review, monotonic_ns=index * 1_000_000_000))
    command("client_quit", {"op": "quit"}, {"ok": True})
    report["transcript"] = descriptor(root, "accessibility-client-transcript.jsonl", b"".join(lines))
    by_step = {v["step"]: v for v in report["observations"]}
    commands = {v["label"]: v["ordinal"] for v in report["commands"]}
    for index, strike in enumerate(report["strikes"]):
        take = strike["take"]
        start = by_step["ready" if take == "a" else "closed_before_b"]["monotonic_ns"]
        before = start + (index % 6 + 1) * 50_000_000
        strike.update(command=commands["play_" + take], before_ns=before, after_ns=before + 1000)
    key_plan = [("open_f6", 117), *((f"calibration_{s}_{n}", 32) for s in (1, 2) for n in range(1, 13)),
                ("select_sound", 39), ("confirm_calibration", 13)]
    f6 = by_step["f6_screen"]["monotonic_ns"]
    for index, (label, key) in enumerate(key_plan):
        before = f6 - 500_000_000 if index == 0 else f6 + index * 20_000_000
        if index >= 25:
            before = by_step["calibration_review"]["monotonic_ns"] + (index - 24) * 20_000_000
        report["keys"].append(dict(label=label, key=key, pid=4000, hwnd=5000, physical=False,
            message="WM_KEYDOWN/WM_KEYUP", keydown_lparam=1, keyup_lparam=1 | (1 << 30) | (1 << 31),
            before_ns=before, after_ns=before + 1000))
        if 1 <= index <= 24:
            stage, count = (index - 1) // 12 + 1, (index - 1) % 12 + 1
            report["calibration"]["responses"].append(dict(stage=stage, trial=count,
                before={"50": stage, "51": count - 1, "52": 1},
                after={"50": stage + 1 if count == 12 else stage, "51": 0 if count == 12 and stage == 1 else count, "52": 0},
                key_index=index, before_ns=before - 1000, after_ns=before + 2000))
    rgb = bytes((i % 256 for i in range(880 * 520 * 3)))
    png = png_bytes(880, 520, rgb)
    colors = len(set(zip(rgb[0::3], rgb[1::3], rgb[2::3])))
    for filename, stage in zip(r.FRAMES, ("a_saved", "calibration_review", "a_mismatch", "local_returned", "saved_setup", "saved_returned"), strict=True):
        descriptor(root, filename, png)
        report["captures"].append(dict(file=filename, width=880, height=520, dpi=96,
            sha256=r.digest(png), colors=colors, capture="WM_PRINTCLIENT/owned destination; exact submitted bytes",
            step=stage, command=by_step[stage]["command"], pid=4000, hwnd=5000))
    report["produced_files"] = r.inventory(root)
    return report, snapshots


class Contracts(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pianino-return-reader-control-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.report, self.snapshots = fixture(self.root)

    def verify(self):
        return r.verify_native(self.root, self.report)

    def refuse(self, change):
        change()
        self.report["produced_files"] = r.inventory(self.root)
        with self.assertRaises((ValueError, TypeError)):
            self.verify()

    def edit_snapshot(self, stage, change):
        ordinal = next(row["command"] for row in self.report["observations"] if row["step"] == stage)
        path = self.root / self.report["transcript"]["file"]
        rows = path.read_bytes().splitlines(keepends=True)
        response = r.parse(rows[ordinal])
        change(response["result"])
        rows[ordinal] = (json.dumps(response, ensure_ascii=False) + "\n").encode()
        path.write_bytes(b"".join(rows))
        self.report["transcript"].update(r.record(path))
        self.report["commands"][ordinal - 1].update(response_bytes=len(rows[ordinal]), response_sha256=r.digest(rows[ordinal]))

    def test_complete_local_contract_and_rust_golden(self):
        result = self.verify()
        self.assertEqual(result["completed_summaries"], 4)
        self.assertEqual(result["calibration_responses"], 24)
        self.assertFalse(result["physical_sound"])

    def test_profile_payload_identity_not_whole_file(self):
        raw = calibration_bytes()
        value = r.profile(raw, "p04-" + raw[8:40].hex() + ".bin")
        self.assertEqual(value["identity"], int.from_bytes(bytes.fromhex(r.digest(raw[:-32]))[:8], "little"))
        self.assertNotEqual(value["identity"], int.from_bytes(bytes.fromhex(r.digest(raw))[:8], "little"))

    def test_profile_checksum_rejected(self):
        raw = bytearray(calibration_bytes()); raw[-1] ^= 1
        with self.assertRaises(ValueError): r.profile(bytes(raw), "p04-" + raw[8:40].hex() + ".bin")

    def test_native_failure_not_promoted(self):
        self.refuse(lambda: self.report.update(passed=False, failure="ordinary F6 unavailable"))

    def test_physical_claim_rejected(self):
        self.refuse(lambda: self.report.update(physical_sound=True))

    def test_missing_response_rejected(self):
        self.refuse(lambda: self.report["calibration"]["responses"].pop())

    def test_response_bool_rejected(self):
        self.refuse(lambda: self.report["calibration"]["responses"][0]["before"].update({"50": True}))

    def test_response_outside_f6_route_rejected(self):
        self.refuse(lambda: self.report["calibration"]["responses"][0].update(before_ns=0))

    def test_keyboard_clock_rollback_rejected(self):
        self.refuse(lambda: self.report["keys"][4].update(before_ns=self.report["keys"][3]["before_ns"] - 1))

    def test_confirm_before_comparison_rejected(self):
        self.refuse(lambda: self.report["keys"][-1].update(before_ns=1, after_ns=2))

    def test_owned_pid_substitution_rejected(self):
        self.refuse(lambda: self.report["observations"][3].update(pid=999))

    def test_driver_bootstrap_boolean_rejected(self):
        self.refuse(lambda: self.report["driver_process"].update(pid=True))

    def test_actual_applied_a_offset_survives_local_return(self):
        row = next(v for v in self.report["observations"] if v["step"] == "local_returned")
        self.refuse(lambda: row["values"].update({"57": 150000}))

    def test_saved_return_cursor_rejected(self):
        row = next(v for v in self.report["observations"] if v["step"] == "saved_returned")
        self.refuse(lambda: row["review"].update({"5": 0}))

    def test_completed_local_return_cannot_claim_visible_ready(self):
        row = next(v for v in self.report["observations"] if v["step"] == "local_returned")
        self.refuse(lambda: row.update(phase="Ready"))

    def test_full_strike_cannot_cross_another_action_boundary(self):
        ordinal = next(v["ordinal"] for v in self.report["commands"] if v["label"] == "local_start")
        self.refuse(lambda: self.report["strikes"][0].update(command=ordinal))

    def test_strike_outside_take_clock_rejected(self):
        self.refuse(lambda: self.report["strikes"][6].update(before_ns=1))

    def test_response_final_sound_count_not_reset(self):
        self.refuse(lambda: self.report["calibration"]["responses"][-1]["after"].update({"51": 0}))

    def test_raw_snapshot_float_pid_rejected(self):
        self.refuse(lambda: self.edit_snapshot("a_saved", lambda value: value.update(process_id=4000.0)))

    def test_raw_snapshot_control_overlap_rejected(self):
        def overlap(value):
            nodes = {n["automation_id"]: n for n in value["nodes"]}
            nodes["review.save"]["bounds"] = list(nodes["review.saved"]["bounds"])
        self.refuse(lambda: self.edit_snapshot("a_saved", overlap))

    def test_saved_selected_event_missing_rejected(self):
        self.refuse(lambda: self.edit_snapshot("saved_returned", lambda value: value.update(
            nodes=[n for n in value["nodes"] if n["automation_id"] != "review.event.7"])))

    def test_visible_context_cannot_contradict_actual_mismatch(self):
        def change(value):
            next(n for n in value["nodes"] if n["automation_id"] == "review.context")["name"] = "Версия партии совпадает"
        self.refuse(lambda: self.edit_snapshot("a_mismatch", change))

    def test_loaded_digest_rejected(self):
        row = next(v for v in self.report["observations"] if v["step"] == "b_detail")
        self.refuse(lambda: row["review"].update({"6": row["review"]["6"] ^ 1}))

    def test_action_boundary_cannot_be_relabelled(self):
        command = next(v for v in self.report["commands"] if v["label"] == "local_return")
        command["label"] = "local_prepare"
        with self.assertRaisesRegex(ValueError, "action boundary"):
            r.observations(self.report, self.report["processes"][0], self.snapshots)

    def test_capture_wrong_stage_rejected(self):
        self.refuse(lambda: self.report["captures"][0].update(step="b_saved"))

    def test_extra_produced_detail_rejected(self):
        extra = self.root / "sandbox/Practice/AttemptReviews/00000000000000000000000000000003.pnreview"
        self.refuse(lambda: extra.write_bytes((self.root / self.report["checkpoints"][0]["detail"]["file"]).read_bytes()))

    def test_raw_csv_cannot_change_context(self):
        cp = self.report["checkpoints"][1]
        path = self.root / cp["csv"]["file"]
        raw = path.read_bytes().replace(b"150000", b"0", 1)
        def change():
            path.write_bytes(raw)
            cp["csv"].update(r.record(path))
            original = self.root / cp["csv_origin"]["file"]
            original.write_bytes(raw); cp["csv_origin"].update(r.record(original))
        self.refuse(change)

    def test_b_context_cannot_reuse_a_input(self):
        cp = self.report["checkpoints"][2]
        detail = r.review.decode_detail((self.root / cp["detail"]["file"]).read_bytes())
        detail["context"]["input"] = r.context((0, 0))["input"]
        raw = r.review.encode_test_detail(detail)
        with self.assertRaisesRegex(ValueError, "scored context"):
            r.detail_contract(raw, (150000, self.report["calibration"]["decoded"]["identity"]), self.report["strikes"][6:])

    def test_same_offset_new_revision_cannot_alias_b(self):
        cp = self.report["checkpoints"][2]
        raw = (self.root / cp["detail"]["file"]).read_bytes()
        with self.assertRaisesRegex(ValueError, "scored context"):
            r.detail_contract(raw, (150000, self.report["calibration"]["decoded"]["identity"] + 1), self.report["strikes"][6:])

    def test_bootstrap_exact_typed_positive(self):
        token = "a" * 64
        raw = json.dumps(dict(start=token, supervisor_pid=8, assigned_before_start=True, kill_on_close=True)).encode() + b"\n"
        result = driver.bootstrap(raw, token, 8, 9)
        self.assertEqual(result["pid"], 9)
        self.assertEqual(result["bootstrap_sha256"], r.digest(token.encode()))

    def test_bootstrap_wrong_token_bool_owner_or_missing_job_refused(self):
        token = "a" * 64
        base = dict(start=token, supervisor_pid=8, assigned_before_start=True, kill_on_close=True)
        for key, value in (("start", "b" * 64), ("supervisor_pid", 8.0),
                           ("assigned_before_start", 1), ("kill_on_close", False)):
            with self.subTest(key=key):
                altered = dict(base, **{key: value})
                with self.assertRaises(ValueError):
                    driver.bootstrap(json.dumps(altered).encode() + b"\n", token, 8, 9)

    def test_f6_unavailable_has_no_mutation_fallback(self):
        proof = object.__new__(driver.Proof)
        keys = []
        proof.key = lambda label, key: keys.append((label, key))
        proof.observe = lambda *args, **kwargs: (_ for _ in ()).throw(ValueError("ordinary F6 unavailable"))
        with self.assertRaisesRegex(ValueError, "ordinary F6 unavailable"):
            proof.calibration()
        self.assertEqual(keys, [("open_f6", 117)])

    def test_failure_retains_actual_calibration_and_review_boundary(self):
        proof = object.__new__(driver.Proof)
        proof.waiting_for, proof.expected, proof.hwnd = "f6_screen", {50: 1}, 5
        proof.process = type("Owned", (), {"pid": 8, "poll": lambda self: None})()
        proof.owned = lambda: None
        proof.phase = lambda: "Finished"
        proof.metric = lambda key: 0 if key == 50 else key
        proof.review = lambda key: key
        result = proof.failure_state()
        self.assertEqual(result["values"]["50"], 0)
        self.assertEqual(result["expected"], {50: 1})
        self.assertEqual(result["review"]["5"], 5)
        self.assertEqual((result["pid"], result["hwnd"], result["phase"]), (8, 5, "Finished"))


if __name__ == "__main__":
    unittest.main()
