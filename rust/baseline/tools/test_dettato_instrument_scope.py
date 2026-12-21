"""Offline transport/identity controls; these do not simulate model quality."""
import json
from pathlib import Path
import struct
import tempfile
import unittest

import dettato_eval as ev
import dettato_instrument_scope as scope


def vlq(value):
    out = [value & 127]
    value >>= 7
    while value:
        out.append(128 | (value & 127))
        value >>= 7
    return bytes(reversed(out))


def smf(notes, seconds):
    """Small independently constructed SMF wire fixture, not a Rust writer."""
    end = round(seconds * 9600)
    chunks = [b"\0\xff\x51\x03\x07\xa1\x20" + vlq(end) + b"\xff\x2f\0"]
    groups = sorted({(n["drum"], n["program"]) for n in notes})
    for i, (drum, program) in enumerate(groups):
        channel = 9 if drum else i if i < 9 else i + 1
        body = b"\0\xff\x03\x07fixture\0\xff\x21\x01\0"
        if not drum:
            body += bytes((0, 0xc0 | channel, program))
        events = []
        for n in notes:
            if (n["drum"], n["program"]) == (drum, program):
                events.append((round(n["on"] * 9600), 0x90 | channel, n["pitch"], n["velocity"]))
                events.append((round(n["off"] * 9600), 0x80 | channel, n["pitch"], 0))
        previous = 0
        for tick, status, pitch, velocity in sorted(events):
            body += vlq(tick - previous) + bytes((status, pitch, velocity))
            previous = tick
        body += vlq(end - previous) + b"\xff\x2f\0"
        chunks.append(body)
    return (b"MThd\0\0\0\x06" + struct.pack(">HHH", 1, len(chunks), 4800)
            + b"".join(b"MTrk" + struct.pack(">I", len(c)) + c for c in chunks))


def fixture():
    rate, frames = 48000, 17 * 48000
    notes = [ev.note(.25, .75, 60, 68), ev.note(.5, .65, 36, 0, True),
             ev.note(15.7, 16.4, 64, 71), ev.note(16.4, 16.9, 67, 80)]
    candidate = [dict(n, program=0 if n["drum"] else 68) for n in notes]
    geometry = ev.source_geometry(frames, rate)
    diagnostic = dict(
        segment_receipts=[dict(g, drum_model=None, router=None, drum_hits=0) for g in geometry],
        stitch_receipt=dict(stitch_info="source-samples-v1", frames=frames, rate=rate,
                            segments=2, duplicates=0, continuations=1, notes=4),
        stages=[dict(stage="chunk_complete", segment=i, total=2) for i in (1, 2)])
    origins = [(0, 0, 0, 0), (0, 3, 0, None), (0, 1, 0, 1), (1, 1, 0, 1)]
    lineage = []
    for i, (n, after, origin) in enumerate(zip(notes, candidate, origins)):
        segment, track, row, context_row = origin
        lineage.append(dict(event=i, segment=segment, track=track, row=row, context_row=context_row,
                            onset=n["on"], offset=n["off"], pitch=n["pitch"], velocity=n["velocity"],
                            drum=n["drum"], baseline_program=n["program"], candidate_program=after["program"]))
    row = dict(
        instrument_scope=scope.SCOPE, status="candidate", reason=None,
        feature_scope="context", decision_scope="source", source_rate=rate, source_frames=frames,
        source_decisions=1, ratio_bits="3ff0000000000000", decoder_config=dict(scope.DECODER),
        limits=dict(scope.LIMITS),
        retained=dict(contexts=2, captured_rows=5, windows=2, window_visits=5, capture_bytes=4096,
                      decoder_rows=3, decoder_windows=2, decoder_window_visits=3),
        contexts=[dict(segment=i, core=g["core"], context=g["context"], ratio_bits="3ff0000000000000",
                       rows=3 if i == 0 else 2, windows=1) for i, g in enumerate(geometry)],
        lineage=lineage, windows=[dict(segment=0, origin=0., events=[0, 2]),
                                  dict(segment=1, origin=12., events=[3])],
        stitch=dict(raw_rows=6, created=4, duplicates=0, continuations=1, dropped=2),
        changed_notes=2, drum_notes=1, identity_preserved=True, midi_hex=smf(candidate, 17.).hex())
    return row, smf(notes, 17.), frames, rate, diagnostic


def review(data):
    return scope.validate_scope(*data)


def refuse(data, after_projection=False):
    row = data[0]
    row.update(status="refused", reason="decoder-refused" if after_projection else "mixed-tuning-ratios",
               identity_preserved=False, changed_notes=0, midi_hex=None)
    for link in row["lineage"]:
        link["candidate_program"] = link["baseline_program"]
    if not after_projection:
        row.update(source_decisions=0, ratio_bits=None, contexts=[], lineage=[], windows=[])
        row["retained"].update(contexts=0, decoder_rows=0, decoder_windows=0, decoder_window_visits=0)
    return data


class ScopeReadbackTests(unittest.TestCase):
    def test_complete_lineage_preserves_drum_and_cross_boundary_sustain(self):
        data = fixture()
        report, midi, notes = review(data)
        self.assertEqual(midi.hex(), data[0]["midi_hex"])
        self.assertEqual(len(notes), 4)
        self.assertEqual(report["stitch"]["continuations"], 1)
        self.assertEqual(report["changed_notes"], 2)
        self.assertTrue(report["source_lineage_and_projected_coverage_verified"])
        self.assertFalse(report["feature_tensor_values_verified"])
        self.assertFalse(report["capture_budget_is_process_rss"])

    def test_early_refusal_discards_capture_without_fabricating_candidate(self):
        report, midi, notes = review(refuse(fixture()))
        self.assertEqual(report["reason"], "mixed-tuning-ratios")
        self.assertGreater(report["retained"]["captured_rows"], 0)
        self.assertIsNone(midi)
        self.assertIsNone(notes)

    def test_decoder_refusal_retains_auditable_owner_map_without_candidate(self):
        report, midi, _ = review(refuse(fixture(), True))
        self.assertEqual(report["source_decisions"], 1)
        self.assertEqual(len(report["lineage"]), 4)
        self.assertIsNone(midi)

    def test_refusal_is_not_success_and_cancellation_is_not_a_refusal(self):
        mutations = [dict(reason=None), dict(reason="cancelled"), dict(reason="unknown"),
                     dict(reason="no-result"),
                     dict(reason="source-limit"), dict(reason="incompatible-probe"),
                     dict(midi_hex="00"), dict(identity_preserved=True), dict(changed_notes=1),
                     dict(source_decisions=1)]
        for mutation in mutations:
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                data = refuse(fixture())
                data[0].update(mutation)
                review(data)

    def test_source_clock_and_feature_scope_are_bound(self):
        mutations = [dict(instrument_scope="other"), dict(feature_scope="source"),
                     dict(decision_scope="context"), dict(source_rate=44100), dict(source_frames=815999),
                     dict(source_decisions=2), dict(source_decisions=True), dict(identity_preserved=False)]
        for mutation in mutations:
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                data = fixture()
                data[0].update(mutation)
                review(data)

    def test_each_original_decoder_parameter_is_fixed(self):
        for name, value in scope.DECODER.items():
            with self.subTest(name=name), self.assertRaises(ValueError):
                data = fixture()
                data[0]["decoder_config"][name] = not value if type(value) is bool else value + .01
                review(data)

    def test_each_capture_limit_is_fixed_and_counters_are_bounded(self):
        for name in scope.LIMITS:
            with self.subTest(limit=name), self.assertRaises(ValueError):
                data = fixture()
                data[0]["limits"][name] += 1
                review(data)
        for name in fixture()[0]["retained"]:
            with self.subTest(counter=name), self.assertRaises(ValueError):
                data = fixture()
                data[0]["retained"][name] = 2 ** 30
                review(data)

    def test_contexts_must_cover_source_and_share_exact_ratio_bits(self):
        for change in ("core", "context", "segment", "ratio", "rows", "windows"):
            with self.subTest(change=change), self.assertRaises(ValueError):
                data = fixture()
                context = data[0]["contexts"][1]
                if change in ("core", "context"):
                    context[change][0] += 1
                elif change == "ratio":
                    context["ratio_bits"] = "3ff0000000000001"
                else:
                    context[change] += 1
                review(data)
        for ratio in ("7ff0000000000000", "3ff000000000000A", "3ff199999999999a", "0"):
            with self.subTest(ratio=ratio), self.assertRaises(ValueError):
                data = fixture()
                data[0]["ratio_bits"] = ratio
                review(data)

    def test_every_final_event_has_one_original_owner_and_prediction(self):
        for change in ("event", "origin", "prediction", "missing", "out-of-core", "track"):
            with self.subTest(change=change), self.assertRaises(ValueError):
                data = fixture()
                rows = data[0]["lineage"]
                if change == "event":
                    rows[2]["event"] = 0
                elif change == "origin":
                    rows[2].update(track=0, row=0)
                elif change == "prediction":
                    rows[2]["context_row"] = 0
                elif change == "missing":
                    rows.pop()
                elif change == "out-of-core":
                    rows[3]["onset"] = 15.99
                else:
                    rows[3]["track"] = 129
                review(data)

    def test_lineage_timing_pitch_velocity_and_program_match_actual_smf(self):
        for field, value in (("onset", .25 + 1 / 9600), ("offset", .75 + 1 / 9600),
                             ("pitch", 61), ("velocity", 79), ("baseline_program", 69),
                             ("onset", float("nan"))):
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                data = fixture()
                data[0]["lineage"][0][field] = value
                review(data)

    def test_drum_lineage_cannot_be_reclassified(self):
        for mutation in (dict(drum=False), dict(candidate_program=68), dict(context_row=2), dict(baseline_program=1)):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                data = fixture()
                data[0]["lineage"][1].update(mutation)
                review(data)

    def test_window_coverage_is_not_replaceable_by_matching_counters(self):
        data = fixture()
        data[0]["windows"][0]["events"] = [0]
        data[0]["retained"]["decoder_window_visits"] = 2
        with self.assertRaisesRegex(ValueError, "cover"):
            review(data)

    def test_windows_reject_foreign_noncontiguous_or_duplicate_owners(self):
        for events in ([2, 0], [0, 0], [0, 1], [0, 3], [0, 99]):
            with self.subTest(events=events), self.assertRaises(ValueError):
                data = fixture()
                data[0]["windows"][0]["events"] = events
                review(data)
        for field, value in (("segment", 1), ("origin", -1.)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                data = fixture()
                data[0]["windows"][0][field] = value
                review(data)

    def test_stitch_and_changed_counts_cannot_hide_missing_events(self):
        for field in ("raw_rows", "created", "duplicates", "continuations", "dropped"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                data = fixture()
                data[0]["stitch"][field] += 1
                review(data)
        for field in ("changed_notes", "drum_notes"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                data = fixture()
                data[0][field] += 1
                review(data)

    def test_candidate_bytes_must_match_lineage_and_preserve_musical_events(self):
        for field, value in (("on", .25 + 1 / 9600), ("off", .75 + 1 / 9600),
                             ("pitch", 61), ("velocity", 79), ("program", 69)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                data = fixture()
                notes = ev.inspect_native_smf(bytes.fromhex(data[0]["midi_hex"]), 17.)["notes"]
                next(n for n in notes if n["pitch"] == 60)[field] = value
                data[0]["midi_hex"] = smf(notes, 17.).hex()
                review(data)

    def test_nested_unison_gm_merge_changes_fifo_pairs_and_must_refuse_candidate(self):
        # Separate programs preserve these two nested note pairs. Merging
        # the GM tracks keeps all raw MIDI events but FIFO parsing connects
        # the first attack to the first release, changing both durations.
        data = fixture()
        row, _, frames, rate, diagnostic = data
        notes = [ev.note(.25, 1.5, 60, 68, velocity=80), ev.note(.5, 1., 60, 71, velocity=90)]
        proposed = [dict(n, program=68) for n in notes]
        baseline, merged = smf(notes, 17.), smf(proposed, 17.)
        parsed = ev.inspect_native_smf(merged, 17.)["notes"]
        self.assertEqual([(n["on"], n["off"]) for n in parsed], [(.25, 1.), (.5, 1.5)])
        row["lineage"] = [dict(event=i, segment=0, track=i, row=0, context_row=i,
                               onset=n["on"], offset=n["off"], pitch=n["pitch"], velocity=n["velocity"],
                               drum=False, baseline_program=n["program"], candidate_program=68)
                          for i, n in enumerate(notes)]
        row["contexts"][0].update(rows=2, windows=1)
        row["contexts"][1].update(rows=0, windows=0)
        row["retained"].update(captured_rows=2, windows=1, window_visits=2,
                               decoder_rows=2, decoder_windows=1, decoder_window_visits=2)
        row["windows"] = [dict(segment=0, origin=0., events=[0, 1])]
        row["stitch"].update(raw_rows=2, created=2, duplicates=0, continuations=0, dropped=0)
        row.update(changed_notes=1, drum_notes=0, midi_hex=merged.hex())
        diagnostic["stitch_receipt"].update(notes=2, continuations=0)
        data = row, baseline, frames, rate, diagnostic
        with self.assertRaisesRegex(ValueError, "actual MIDI"):
            review(data)
        refused = refuse(data, True)
        refused[0]["reason"] = "midi-pairing-ambiguity"
        report, candidate_bytes, candidate_notes = review(refused)
        self.assertEqual(report["status"], "refused")
        self.assertFalse(report["identity_preserved"])
        self.assertIsNone(candidate_bytes)
        self.assertIsNone(candidate_notes)
        # If the ordinary baseline itself already has nested unisons on a
        # single GM track, its raw owner durations cannot be claimed equal
        # to FIFO-read SMF. Keep that gate strict; an early refusal may omit
        # the unavailable raw lineage instead of claiming identity for it.
        for link in refused[0]["lineage"]:
            link["baseline_program"] = link["candidate_program"] = 68
        ambiguous_baseline = refused[0], merged, frames, rate, diagnostic
        with self.assertRaisesRegex(ValueError, "actual baseline MIDI"):
            review(ambiguous_baseline)
        early = refuse(ambiguous_baseline)
        early[0]["reason"] = "midi-pairing-ambiguity"
        report, candidate_bytes, _ = review(early)
        self.assertEqual(report["source_decisions"], 0)
        self.assertEqual(report["lineage"], [])
        self.assertFalse(report["identity_preserved"])
        self.assertIsNone(candidate_bytes)

    def test_existing_owned_segment_cannot_be_replayed_as_fresh(self):
        data = fixture()
        data[4]["stages"][0]["stage"] = "chunk_restored"
        with self.assertRaisesRegex(ValueError, "Fresh"):
            review(data)

    def test_raw_log_requires_one_receipt_and_strict_json(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "stderr.txt"
            raw = json.dumps(fixture()[0])
            path.write_text("native status\n" + raw + "\n", encoding="utf-8")
            self.assertEqual(scope.scope_receipt(path)["instrument_scope"], scope.SCOPE)
            for text in (raw + "\n" + raw, '{}\n',
                         '{"instrument_scope":"a","instrument_scope":"b"}',
                         '{"instrument_scope":NaN}', '{"instrument_scope":1e999}'):
                path.write_text(text, encoding="utf-8")
                with self.subTest(text=text[:80]), self.assertRaises(ValueError):
                    scope.scope_receipt(path)


class ScopeRouteTests(unittest.TestCase):
    def test_new_suite_keeps_all_three_pinned_wav_identities(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            (work / "evidence").mkdir()
            ev.create_corpus(work, "instrument-scope")
            corpus = scope.checked_corpus(work)
            self.assertEqual([c["id"] for c in corpus], list(scope.COHORT))
            manifest = work / "evidence" / "corpus.json"
            original_manifest = manifest.read_bytes()
            corpus[0]["truth"][0]["program"] = 71
            manifest.write_text(json.dumps(corpus), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "annotation"):
                scope.checked_corpus(work)
            manifest.write_bytes(original_manifest)
            wav = work / "corpus" / corpus[-1]["file"]
            with wav.open("r+b") as stream:
                stream.seek(-1, 2)
                stream.write(b"\xff")
            with self.assertRaisesRegex(ValueError, "pinned"):
                scope.checked_corpus(work)

    def test_unknown_experiments_are_removed_from_both_native_environments(self):
        base = dict(PIANINO_DETTATO_GLOBAL_PROBE="1", PIANINO_DETTATO_FUTURE_SWITCH="1",
                    OMP_NUM_THREADS="64", PATH="/example", SECRET_TOKEN="not-evidence")
        env = scope.clean_environment(base)
        self.assertNotIn("PIANINO_DETTATO_GLOBAL_PROBE", env)
        self.assertNotIn("PIANINO_DETTATO_FUTURE_SWITCH", env)
        self.assertEqual(env["OMP_NUM_THREADS"], "2")
        self.assertEqual(env["PATH"], "/example")
        self.assertNotIn("SECRET_TOKEN", scope.environment_binding(env))
        self.assertEqual(base["OMP_NUM_THREADS"], "64")

    def test_strict_quality_threshold_is_the_original_point_nine_program_gate(self):
        reference = [ev.note(i * .1, i * .1 + .075, 60) for i in range(100)]
        for wrong, accepted in ((0, True), (10, True), (11, False)):
            candidate = [dict(n, program=1 if i < wrong else 0) for i, n in enumerate(reference)]
            with self.subTest(wrong=wrong):
                result = scope.strict_scores(reference, candidate)
                self.assertEqual(result["passed"], accepted)
                self.assertEqual(result["pitch"]["onset_f1"], 1)
        self.assertFalse(scope.strict_scores(reference, reference[:90])["passed"])

    def test_refusal_stays_in_complete_cohort_without_candidate_quality_pass(self):
        rows = [dict(case=name, measured=True, scope=dict(status="candidate"),
                     baseline_strict_gate_pass=False, candidate_strict_gate_pass=True) for name in scope.COHORT]
        rows[-1]["ordinary_control"] = dict(passed=True)
        summary = scope.summarize(rows)
        self.assertTrue(summary["measurement_complete"])
        self.assertFalse(summary["baseline_strict_gate_pass"])
        self.assertTrue(summary["candidate_strict_gate_pass"])
        rows[0].update(scope=dict(status="refused", reason="mixed-tuning-ratios"), candidate_strict_gate_pass=False)
        summary = scope.summarize(rows)
        self.assertTrue(summary["measurement_complete"])
        self.assertFalse(summary["candidate_strict_gate_pass"])
        self.assertEqual(summary["measured_cases"], 3)
        self.assertEqual(len(summary["candidate_refusals"]), 1)
        rows[0]["candidate_strict_gate_pass"] = True
        with self.assertRaisesRegex(ValueError, "Refused"):
            scope.summarize(rows)
        rows[0]["candidate_strict_gate_pass"] = False
        for key in ("accepted", "promoted", "real_recordings_accepted", "release_accepted", "production_default_changed"):
            self.assertFalse(summary[key])
        rows[-1]["ordinary_control"]["passed"] = False
        self.assertFalse(scope.summarize(rows)["measurement_complete"])
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            scope.summarize(rows[:-1])

    def test_process_timeout_or_missing_rss_never_means_a_completed_measurement(self):
        good = dict(exit_code=0, timeout=False, wall_seconds=1.2, peak_rss_kib=100)
        scope.process_succeeded(good, "fixture")
        for mutation in (dict(exit_code=3), dict(exit_code=130), dict(exit_code=False), dict(timeout=True),
                         dict(peak_rss_kib=None), dict(wall_seconds=float("nan")), dict(wall_seconds=0)):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                scope.process_succeeded(dict(good, **mutation), "fixture")


class CliPreflightControls(unittest.TestCase):
    def test_late_model_rejection_cannot_masquerade_as_source_preflight(self):
        # This is the concrete ordering regression: main opens the model
        # before rejecting a 129s source. Exit code and absent MIDI still look
        # correct, so the harness must inspect the actual stable error.
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stdout, stderr = root / "stdout.txt", root / "stderr.txt"
            stdout.write_text('{"status":"error"}\n', encoding="utf-8")
            stderr.write_text("Нет каталога модели Dettato dettato\n", encoding="utf-8")
            process = dict(exit_code=1, timeout=False)
            with self.assertRaisesRegex(ValueError, "expected preflight boundary"):
                scope.inspect_cli_preflight("source-limit", process, stdout, stderr,
                                            root / "result.mid", root / "missing-models")

    def test_error_message_cannot_hide_a_partial_output_write(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stdout, stderr = root / "stdout.txt", root / "stderr.txt"
            stdout.write_text('{"status":"error"}\n', encoding="utf-8")
            stderr.write_text("source-limit\n", encoding="utf-8")
            (root / "result.mid.partial").write_bytes(b"unexpected output")
            with self.assertRaisesRegex(ValueError, "wrote a MIDI or partial"):
                scope.inspect_cli_preflight("source-limit", dict(exit_code=1, timeout=False),
                                            stdout, stderr, root / "result.mid", root / "missing-models")


class MixedClockTests(unittest.TestCase):
    def fixture(self):
        data = fixture()
        row = data[0]
        row["instrument_scope"] = scope.MIXED_SCOPE
        row["base_window_seconds"] = 24.
        row["contexts"][0]["ratio_bits"] = struct.pack(">d", .98).hex()
        row["contexts"][1]["ratio_bits"] = struct.pack(">d", 1.02).hex()
        for w in row["windows"]:
            seg = w["segment"]
            r = scope.ratio_value(row["contexts"][seg]["ratio_bits"])
            local = 1.
            w.update(local_origin=local, seconds=24. * r,
                     origin=row["contexts"][seg]["context"][0] / data[3] + local * r)
        return data

    def test_distinct_ratios_have_separate_checked_window_clocks(self):
        report, midi, notes = review(self.fixture())
        self.assertEqual(report["instrument_scope"], scope.MIXED_SCOPE)
        self.assertIsNotNone(midi)
        self.assertIsNotNone(notes)

    def test_mixed_clock_rejects_tampering(self):
        for field in ("origin", "local_origin", "seconds"):
            data = self.fixture()
            data[0]["windows"][1][field] += .01
            with self.subTest(field=field), self.assertRaises(ValueError):
                review(data)
        data = self.fixture()
        data[0]["contexts"][1]["ratio_bits"] = data[0]["contexts"][0]["ratio_bits"]
        with self.assertRaises(ValueError):
            review(data)
        data = self.fixture()
        data[0]["ratio_bits"] = data[0]["contexts"][0]["ratio_bits"]
        with self.assertRaises(ValueError):
            review(data)


if __name__ == "__main__":
    unittest.main()
