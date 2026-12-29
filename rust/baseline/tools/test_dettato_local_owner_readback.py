"""Research local-owner receipt controls on original transport events."""
import unittest
import struct

import dettato_eval as ev

import dettato_instrument_scope as scope
from test_dettato_instrument_scope import fixture, refuse, smf, vlq


def local_fixture():
    data = fixture()
    data[0].update(instrument_scope=scope.LOCAL_SCOPE, decision_scope="local-owner",
                   local_policy="distinct-evidence-v1", source_decisions=2,
                   local_owner_programs=[[68, 68, 26], [0, 68]])
    return data


class LocalOwnerReadbackTests(unittest.TestCase):
    def test_exact_local_projection_and_ordinary_gate_unchanged(self):
        data = local_fixture()
        report, midi, notes = scope.validate_scope(*data, local_owner=True)
        self.assertEqual(len(notes), 4)
        self.assertEqual(midi.hex(), data[0]["midi_hex"])
        self.assertEqual(report["changed_notes"], 2)
        self.assertTrue(report["source_lineage_and_projected_coverage_verified"])
        self.assertFalse(report["feature_tensor_values_verified"])
        with self.assertRaises(ValueError):
            scope.validate_scope(*data)
        with self.assertRaises(ValueError):
            scope.validate_scope(*fixture(), local_owner=True)

    def test_local_labels_are_bound_to_exact_owner_not_track_name(self):
        for mutation in (
            lambda r: r["local_owner_programs"][0].__setitem__(1, 33),
            lambda r: r["local_owner_programs"][1].pop(),
            lambda r: r["local_owner_programs"][0].__setitem__(2, 29),
            lambda r: r.update(local_policy="min1-unverified"),
            lambda r: r.update(source_decisions=1),
        ):
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                data = local_fixture()
                mutation(data[0])
                scope.validate_scope(*data, local_owner=True)

    def test_ambiguity_refusal_does_not_publish(self):
        data = refuse(local_fixture(), True)
        data[0]["reason"] = "local-ambiguous-owner"
        report, midi, notes = scope.validate_scope(*data, local_owner=True)
        self.assertEqual(report["reason"], "local-ambiguous-owner")
        self.assertIsNone(midi)
        self.assertIsNone(notes)
        self.assertEqual(report["changed_notes"], 0)

    def test_early_refusal_no_labels(self):
        data = refuse(local_fixture())
        data[0]["local_owner_programs"] = []
        report, midi, notes = scope.validate_scope(*data, local_owner=True)
        self.assertIsNone(midi)
        self.assertEqual(report["source_decisions"], 0)

def routed_smf(groups, seconds=17.):
    """Independent wire construction with one explicit route per supplied group."""
    end = round(seconds * 9600)
    chunks = [b"\\0\\xff\\x51\\x03\\x07\\xa1\\x20" + vlq(end) + b"\\xff\\x2f\\0"]
    for port, channel, program, notes in groups:
        body = b"\\0\\xff\\x03\\x07fixture\\0\\xff\\x21\\x01" + bytes((port,))
        if channel != 9:
            body += bytes((0, 0xc0 | channel, program))
        events = []
        for n in notes:
            events += [(round(n["on"] * 9600), 0x90 | channel, n["pitch"], n["velocity"]),
                       (round(n["off"] * 9600), 0x80 | channel, n["pitch"], 0)]
        previous = 0
        for tick, status, pitch, velocity in sorted(events):
            body += vlq(tick - previous) + bytes((status, pitch, velocity))
            previous = tick
        chunks.append(body + vlq(end - previous) + b"\\xff\\x2f\\0")
    return (b"MThd\\0\\0\\0\\x06" + struct.pack(">HHH", 1, len(chunks), 4800)
            + b"".join(b"MTrk" + struct.pack(">I", len(c)) + c for c in chunks))


def archive_fixture():
    data = list(local_fixture())
    row = data[0]
    row.update(instrument_scope=scope.LOCAL_ARCHIVE_SCOPE, archive_route=scope.LOCAL_ARCHIVE_ROUTE)
    row["lineage"][0]["offset"] = 16.8
    row["lineage"][2]["pitch"] = 60
    baseline = [ev.note(n["onset"], n["offset"], n["pitch"], n["baseline_program"],
                        n["drum"], n["velocity"]) for n in row["lineage"]]
    candidate = [dict(n, program=link["candidate_program"])
                 for n, link in zip(baseline, row["lineage"])]
    data[1] = smf(baseline, 17.)
    groups = [(0, 0, 68, [candidate[0], candidate[3]]), (0, 1, 68, [candidate[2]]),
              (0, 9, 0, [candidate[1]])]
    row["midi_hex"] = routed_smf(groups).hex()
    return data, groups


class LocalOwnerArchiveTests(unittest.TestCase):
    def test_nested_candidate_archive_only_explicit_and_exact(self):
        data, _ = archive_fixture()
        report, midi, notes = scope.validate_scope(*data, local_owner=True, local_archive=True)
        self.assertEqual(len(notes), 4)
        self.assertEqual(midi.hex(), data[0]["midi_hex"])
        self.assertEqual(scope.fifo_route_counts(notes), {(False, 68): 2, (True, 0): 1})
        self.assertEqual(report["changed_notes"], 2)
        self.assertTrue(report["source_lineage_and_projected_coverage_verified"])
        with self.assertRaises(ValueError):
            scope.validate_scope(*data, local_owner=True)
        with self.assertRaises(ValueError):
            scope.validate_scope(*data, local_archive=True)
        with self.assertRaises(ValueError):
            scope.validate_scope(*local_fixture(), local_owner=True, local_archive=True)

    def test_archive_rejects_duplicate_route_wrong_drum_and_bad_interval(self):
        for problem in ("duplicate", "drum", "velocity", "offset", "program", "extra", "merged"):
            data, groups = archive_fixture()
            if problem == "duplicate":
                groups[1] = (0, 0, 68, groups[1][3])
            elif problem == "drum":
                groups[2] = (1, 9, 0, groups[2][3])
            elif problem == "velocity":
                groups[1][3][0]["velocity"] += 1
            elif problem == "offset":
                groups[1][3][0]["off"] += .01
            elif problem == "program":
                groups[1] = (0, 1, 71, groups[1][3])
            elif problem == "extra":
                groups[1][3].append(dict(groups[1][3][0], pitch=61))
            elif problem == "merged":
                groups[0][3].extend(groups[1][3])
                del groups[1]
            data[0]["midi_hex"] = routed_smf(groups).hex()
            with self.subTest(problem=problem), self.assertRaises(ValueError):
                scope.validate_scope(*data, local_owner=True, local_archive=True)

    def test_archive_refuses_unnecessary_routes_and_preserves_refusal(self):
        data = local_fixture()
        data[0].update(instrument_scope=scope.LOCAL_ARCHIVE_SCOPE, archive_route=scope.LOCAL_ARCHIVE_ROUTE)
        with self.assertRaisesRegex(ValueError, "did not require"):
            scope.validate_scope(*data, local_owner=True, local_archive=True)
        data = refuse(data, True)
        data[0]["reason"] = "lossless-archive-not-needed"
        report, midi, notes = scope.validate_scope(*data, local_owner=True, local_archive=True)
        self.assertEqual(report["reason"], "lossless-archive-not-needed")
        self.assertIsNone(midi)
        self.assertIsNone(notes)
        with self.assertRaises(ValueError):
            scope.validate_scope(*data, local_owner=True)


if __name__ == "__main__":
    unittest.main()
