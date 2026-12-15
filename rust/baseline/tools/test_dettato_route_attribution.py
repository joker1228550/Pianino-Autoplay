import copy
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import dettato_route_attribution as audit
from dettato_routes import review

from dettato_route_attribution import attribution, bound, canonical, immutable
from test_dettato_routes import context


def attribute(a, b):
    batch = dict(phase="grouper_input", lineage="1"*64, count=5, segment=1)
    return attribution(a, b, batch, batch)


class TestAttribution(unittest.TestCase):
    def test_extrema_by_exhaustive_boolean_memberships(self):
        for n in range(8):
            counts = {}
            for a in range(1 << n):
                for b in range(1 << n):
                    counts.setdefault((a.bit_count(), b.bit_count()), set()).add((a ^ b).bit_count())
            for (left, right), sizes in counts.items():
                low, high = bound(n, left, right)
                self.assertEqual(sizes, set(range(low, high + 1, 2)))

    def test_opposing_switches_do_not_cancel(self):
        b = context()
        b["groups"][0]["gm"], b["groups"][1]["gm"] = 40, 42
        b["gm42"] = 2
        row = attribute(context(), b)
        self.assertEqual(row["gm42_linux_minus_windows_before_merge"], 1)
        self.assertEqual(row["gm42_switches_min"], 5)
        self.assertEqual(row["gm42_switches_max"], 5)

    def test_repartition_is_not_unique_note_identity(self):
        b = context()
        b["stages"][-1]["sha"] = "9"*64
        b["groups"][0]["sha"], b["groups"][1]["sha"] = "1"*64, "2"*64
        row = attribute(context(), b)
        self.assertEqual(row["changed_group_rows"], 5)
        self.assertEqual((row["gm42_switches_min"], row["gm42_switches_max"]), (0, 4))

    def test_render_loss_is_separate(self):
        b = dict(context(), gm42=2, rendered=4, duplicates=1)
        row = attribute(context(), b)
        self.assertEqual(row["gm42_switches_max"], 0)
        self.assertEqual(row["gm42_linux_minus_windows_rendered"], 1)

    def test_reject_incompatible_inputs_and_mass(self):
        with self.assertRaises(ValueError):
            bound(4, 5, 2)
        with self.assertRaises(ValueError):
            bound(1, True, 0)
        batch = dict(phase="grouper_input", lineage="1"*64, count=5, segment=1)
        with self.assertRaises(ValueError):
            attribution(context(), context(), batch, dict(batch, lineage="0"*64))
        b = context()
        b["groups"][0]["sha"] = "3"*64
        with self.assertRaises(ValueError):
            attribute(context(), b)

    def test_geometry_distinct_from_partition_and_lineage(self):
        a, b = context(), context()
        batch = dict(segment=1, phase="grouper_input", lineage="1"*64, count=5)
        b["windows"][0]["partition"]["sha"] = "9"*64
        info = audit.observations(a, b, batch, dict(batch, lineage="2"*64))
        self.assertIsNone(info["membership"])
        self.assertTrue(info["window_geometry_equal"])
        self.assertEqual(info["first_different_window_partition"]["index"], 0)
        b["windows"].append(dict(b["windows"][0], start=1))
        info = audit.observations(a, b, batch, batch)
        self.assertFalse(info["window_geometry_equal"])
        self.assertIsNone(info["first_different_window_partition"])

    def test_only_volatile_fields_may_change(self):
        old = dict(commit="1", host_sha256="A", promoted=False, results=[
            dict(case="fixture", result=dict(quality=1, process={"wall_ms": 5}))])
        new = copy.deepcopy(old)
        new.update(commit="2", host_sha256="B")
        new["results"][0]["result"]["process"]["wall_ms"] = 15
        self.assertEqual(canonical(immutable(old)), canonical(immutable(new)))
        new["results"][0]["result"]["quality"] = True
        self.assertNotEqual(canonical(immutable(old)), canonical(immutable(new)))
        self.assertIn("process", old["results"][0]["result"])

    def test_replay_binds_both_controls_and_actual_route_review(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            pins, routes, ticks = {}, [], []
            for platform in ("linux", "windows"):
                folder = root / platform
                prior = root / ("prior-" + platform)
                folder.mkdir()
                prior.mkdir()
                (folder / "commit.txt").write_text(audit.SOURCE)
                batch = dict(segment=1, phase="grouper_input", count=5, lineage="1"*64,
                             onsets="2"*64, offsets="3"*64, confidence="4"*64)
                result = dict(trace=[{}, {}, batch], process={},
                              midi_fingerprints={"without": {"program": "5"*64}})
                item = dict(case="fixture", source_sha256="6"*64, result=result,
                            previous_strict_quality_nonregression=False,
                            tick_risk={"groups": [{}, {"notes": 3}]})
                tick = dict(commit=audit.SOURCE, platform=platform, host_sha256="7"*64,
                            results=[item], release_accepted=False)
                route = dict(commit=audit.SOURCE, platform=platform, cases={"fixture": [context()]})
                ticks.append(tick)
                routes.append(route)
                (folder / "tick-risk.json").write_text(json.dumps(tick))
                (folder / "routes.json").write_text(json.dumps(route))
                path = prior / "tick-risk.json"
                path.write_text(json.dumps(dict(tick, commit=audit.PREVIOUS)))
                pins[platform] = audit.checksum(path)
            (root / "review").mkdir()
            path = root / "review" / "original-route-review.json"
            compared = review(*routes, *ticks)
            path.write_text(json.dumps(compared))
            with patch.object(audit, "PINS", pins):
                self.assertFalse(audit.verify(root)["full_T18_accepted"])
                path.write_text(json.dumps(dict(compared, release_accepted=True)))
                with self.assertRaises(ValueError):
                    audit.verify(root)
                path.write_text(json.dumps(compared))
                prior = root / "prior-linux" / "tick-risk.json"
                prior.write_text("{}")
                with self.assertRaises(ValueError):
                    audit.verify(root)
