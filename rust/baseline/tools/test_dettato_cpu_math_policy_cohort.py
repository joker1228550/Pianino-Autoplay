"""No model inputs: exact policy marker and reduction accounting."""
import unittest

import dettato_cpu_math_policy_cohort as math_policy
from test_dettato_cpu_numeric_cohort import fixture


class MathPolicyTests(unittest.TestCase):
    def test_actual_native_marker_required(self):
        log = fixture() + "\nM1_T18_CPU_NUMERIC_POLICY native"
        self.assertTrue(math_policy.checked_log(log, "native")["runtime_avx2"])
        for invalid in [fixture(), log + "\nM1_T18_CPU_NUMERIC_POLICY native",
                        log.replace("POLICY native", "POLICY portable-existing")]:
            with self.assertRaises(Exception):
                math_policy.checked_log(invalid, "native")

    def test_resolved_remaining_and_new_divergence(self):
        native = {"differing": ["a", "b"]}
        candidate = {"differing": ["b", "c"]}
        linux = {"differing": ["a", "d"]}
        windows = {"differing": ["b", "e"]}
        result = math_policy.policy_result(native, candidate, linux, windows)
        self.assertEqual(result["resolved"], ["a"])
        self.assertEqual(result["remaining"], ["b", "c"])
        self.assertEqual(result["newly_cross_os_different"], ["c"])
        self.assertEqual(result["historic_exact_changed_linux"], ["d"])
        self.assertEqual(result["historic_exact_changed_windows"], ["e"])

    def test_all_four_test_only_modes_explicit(self):
        self.assertEqual(math_policy.POLICIES,
                         ("native", "tuning-pow2-only", "pcen-power-only", "portable-existing"))


if __name__ == "__main__":
    unittest.main()
