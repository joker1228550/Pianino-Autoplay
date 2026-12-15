import copy
import unittest

from dettato_numeric_review import BEGIN, END, KEYS, checked, collect, compare
from test_dettato_cross_platform import proof


def log():
    return BEGIN + "\n" + "\n".join("M1_NUMERIC_PROOF_V1 "+key+" "+"a"*64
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
                    good.replace(END, ""), good.replace(row, "M1_NUMERIC_PROOF_V1 other "+"a"*64)):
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

    def test_synthetic_geometry_or_source_drift_refused(self):
        a = collect(log())
        left = frontend()
        right = copy.deepcopy(left)
        right["reports"][0]["source_sha256"] = "b"*64
        with self.assertRaises(ValueError):
            compare(a,a,left,right)


if __name__ == "__main__":
    unittest.main()
