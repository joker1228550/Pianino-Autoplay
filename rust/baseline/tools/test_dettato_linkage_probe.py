import unittest

from dettato_linkage_probe import NEW, FIXED, parse, compare


def events():
    lines = [f"NN260 {n} 0 {n-1} merge 0.02 0.01 0.1 {261-n} 1"
             for n in range(260, 7, -1)]
    lines.extend(f"NN260 {n} {n-1} {n-2} cut 0.3 0 0.1 1 1" for n in (7, 5, 3))
    return lines


class Linkage(unittest.TestCase):
    def test_control_has_no_raw_row_identifiers(self):
        trace = parse("\n".join(events()), "source")
        self.assertEqual(len(trace), 256)
        self.assertEqual(set(trace[0]), {"edge", "active", "action", "distance",
                                         "runner_up_gap", "cutoff_delta", "sizes"})
        self.assertEqual(len(trace[0]["edge"]), 64)

    def test_reject_truncation_extra_window_and_invalid_distance(self):
        rows = events()
        for lines in [rows[:-1], rows + rows, rows[1:]]:
            with self.assertRaises(ValueError):
                parse("\n".join(lines), "s")
        for value in ("nan", "inf", "-0.1", "0.2"):
            with self.assertRaises(ValueError):
                parse("\n".join(rows).replace("0.02", value, 1), "s")

    def test_distinguish_changed_arithmetic_from_discrete_decision(self):
        raw = "\n".join(events())
        side = dict(commit="s", case=NEW[0], source_sha256=FIXED[NEW[0]][0])
        a = dict(side, platform="linux", midi_sha256="a", trace=parse(raw, "s"))
        raw = raw.replace("0.02", "0.03", 1).replace("0 256 merge", "0 255 merge", 1)
        b = dict(side, platform="windows", midi_sha256="b", trace=parse(raw, "s"))
        result = compare(a, b, "s")
        self.assertEqual(result["first_decision"]["index_zero_based"], 3)
        self.assertFalse(result["full_T18_accepted"])
        with self.assertRaises(ValueError):
            compare(a, b, "other")
        with self.assertRaises(ValueError):
            compare(a, dict(b, trace=a["trace"]), "s")
