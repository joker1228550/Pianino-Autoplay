import copy
import unittest

from dettato_numeric_review import BEGIN, END, KEYS, V1_KEYS, checked, collect, compare
from test_dettato_cross_platform import proof


def log():
    return BEGIN + "\n" + "\n".join("M1_NUMERIC_PROOF_V2 "+key+" "+"a"*64
                                      for key in sorted(KEYS)) + "\n" + END


def frontend():
    rows = []
    for rate, frames in ((16000, 272000), (44100, 88200)):
        row = proof()
        p = row["proof"]
        p["source_rate"] = rate
        p["source_frames"] = frames
        base = p["contexts"][0]
        p["contexts"] = []
        for start in range(0, frames, rate*16):
            end = min(start+rate*16, frames)
            left, right = max(0, start-rate*4), min(frames, end+rate*4)
            r = copy.deepcopy(base)
            r["core"], r["context"] = [start, end], [left, right]
            r["mono_frames"] = round((right-left)*16000/rate)
            r["retuned_frames"] = r["mono_frames"]
            r["lane_shape"][1] = r["grouper_shape"][1] = r["mono_frames"]//160
            p["contexts"].append(r)
        rows.append(row)
    return dict(schema="pianino-dettato-frontend-synthetic-v1", reports=rows,
                repeatable=True, release_accepted=False)


class NumericTests(unittest.TestCase):
    def test_collect_requires_exact_unique_complete_rows(self):
        good = log()
        self.assertEqual(set(checked(collect(good))), KEYS)
        row = good.splitlines()[1]
        for bad in (good.replace(row+"\n", ""), good.replace(END, row+"\n"+END),
                    good.replace(END, ""), good.replace(row, "M1_NUMERIC_PROOF_V2 other "+"a"*64)):
            with self.assertRaises(ValueError):
                collect(bad)

    def test_report_independent_candidates_and_preserve_gate(self):
        a = collect(log())
        b = copy.deepcopy(a)
        b["components"]["math_hypot"] = "b"*64
        b["components"]["tuning_result"] = "c"*64
        out = compare(a,b,frontend(),frontend())
        self.assertEqual(out["differing_components"], ["math_hypot", "tuning_result"])
        candidate = out["alternatives"][0]
        self.assertTrue(candidate["candidate_cross_os_exact"])
        self.assertFalse(candidate["candidate_windows_exact"])
        self.assertFalse(out["historical_gate_changed"])
        self.assertFalse(out["release_accepted"])

    def test_refuse_different_input_or_missing_component(self):
        a = collect(log())
        b = copy.deepcopy(a)
        b["components"]["pcm_input"] = "b"*64
        with self.assertRaises(ValueError):
            compare(a,b,frontend(),frontend())
        b = copy.deepcopy(a)
        del b["components"]["math_hypot"]
        with self.assertRaises(ValueError):
            checked(b)

    def test_previous_version_readable_but_cannot_mix(self):
        old = log().replace("V2", "V1")
        old = "\n".join(line for line in old.splitlines()
                        if not line.startswith("M1_NUMERIC_PROOF_V1 ") or line.split()[1] in V1_KEYS)
        a = collect(old)
        self.assertEqual(set(checked(a)), V1_KEYS)
        self.assertIsNone(compare(a, a, frontend(), frontend())["stage_chains"])
        with self.assertRaises(ValueError):
            compare(a, collect(log()), frontend(), frontend())
        with self.assertRaises(ValueError):
            collect(log().replace("V2 tuning_grid", "V1 tuning_grid"))

    def test_stage_order_and_new_fixed_input(self):
        a = collect(log())
        b = copy.deepcopy(a)
        b["components"]["tuning_peak_values"] = "b"*64
        b["components"]["tuning_accumulator"] = "c"*64
        b["components"]["fixed_pcen_denom"] = "d"*64
        out = compare(a, b, frontend(), frontend())
        self.assertEqual(out["schema"], "pianino-dettato-numeric-review-v2")
        chains = {r["chain"]: r for r in out["stage_chains"]}
        self.assertIsNone(chains["tuning_plan"]["first_different"])
        self.assertEqual(chains["tuning_frames"]["first_different"], "tuning_peak_values")
        self.assertEqual(chains["tuning_frames"]["differing"],
                         ["tuning_peak_values", "tuning_accumulator"])
        self.assertEqual(chains["pcen_240_frames"]["first_different"], "fixed_pcen_denom")
        b["components"]["fixed_pcen_long_input"] = "e"*64
        with self.assertRaises(ValueError):
            compare(a, b, frontend(), frontend())

    def test_synthetic_geometry_or_source_drift_refused(self):
        a = collect(log())
        left = frontend()
        right = copy.deepcopy(left)
        right["reports"][0]["source_sha256"] = "b"*64
        with self.assertRaises(ValueError):
            compare(a,a,left,right)


if __name__ == "__main__":
    unittest.main()
