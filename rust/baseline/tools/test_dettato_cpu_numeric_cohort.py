"""Small independent receipt controls; no model weights or audio fixtures."""
import unittest

import dettato_cpu_numeric_cohort as c


def fixture(target="portable", hypothetical_drift=False):
    components = {key: "a" * 64 for key in c.KEYS}
    lines = ["test dettato::tuning::numeric_proof::numeric_cross_platform_components ... "
             "M1_T18_CPU_NUMERIC_PROFILE arch=x86_64 avx={0} avx2={0} fma=false runtime_avx2=true"
             .format("true" if target == "avx2-no-fma" else "false")]
    for key, kind in c.WITNESSES.items():
        values = [0, 0x3f800000 if kind == "f32" else 0x3ff0000000000000]
        if hypothetical_drift and key == "math_ln32":
            values[1] += 1
        components[key] = c.bit_digest(kind, values)
        width = 8 if kind == "f32" else 16
        encoded = "".join(f"{value:0{width}x}" for value in values)
        lines.append(f"M1_T18_CPU_NUMERIC_BITS {key} {kind} 2 0 {encoded}")
    lines.append("M1_NUMERIC_PROOF_V2_BEGIN")
    lines += [f"M1_NUMERIC_PROOF_V2 {key} {digest}" for key, digest in sorted(components.items())]
    lines += ["M1_NUMERIC_PROOF_V2_END", "test result: ok. 1 passed; 0 failed; 20 filtered out;"]
    return "\n".join(lines)


class CohortTests(unittest.TestCase):
    def test_equal_targets(self):
        portable = c.read_log(fixture(), "portable")
        specialized = c.read_log(fixture("avx2-no-fma"), "avx2-no-fma")
        self.assertTrue(c.compare_pair(portable, specialized)["exact"])

    def test_single_ulp_localized_not_tolerated(self):
        left = c.read_log(fixture(), "portable")
        right = c.read_log(fixture("avx2-no-fma", True), "avx2-no-fma")
        report = c.compare_pair(left, right)
        self.assertFalse(report["exact"])
        self.assertEqual(report["differing"], ["math_ln32"])
        self.assertEqual(report["witness_differences"]["math_ln32"]["max_ulp"], 1)
        self.assertEqual(report["witness_differences"]["math_ln32"]["first"]["index"], 1)

    def test_signed_zero_and_negative_adjacent(self):
        self.assertEqual(c.float_difference("f32", [0], [0x80000000])["max_ulp"], 1)
        self.assertEqual(c.float_difference("f64", [0xbff0000000000000],
                                            [0xbff0000000000001])["max_ulp"], 1)
        with self.assertRaises(Exception):
            c.float_difference("f32", [0x7f800000], [0])

    def test_wrong_profile_or_missing_capability(self):
        for text, target in [(fixture(), "avx2-no-fma"),
                             (fixture("avx2-no-fma"), "portable"),
                             (fixture("avx2-no-fma").replace("fma=false", "fma=true"), "avx2-no-fma"),
                             (fixture("avx2-no-fma").replace("runtime_avx2=true", "runtime_avx2=false"),
                              "avx2-no-fma")]:
            with self.subTest(target=target), self.assertRaises(Exception):
                c.read_log(text, target)
        self.assertFalse(c.read_log(fixture().replace("runtime_avx2=true", "runtime_avx2=false"),
                                    "portable")["runtime_avx2"])

    def test_missing_duplicate_forged_witness(self):
        lines = fixture().splitlines()
        row = next(s for s in lines if "BITS math_ln32 " in s)
        for text in [fixture().replace(row, ""), fixture().replace(row, row + "\n" + row),
                     fixture().replace(row, row[:-1] + "1"),
                     fixture().replace(row, row.replace(" 2 0 ", " 2 1 "))]:
            with self.subTest(text=text[-100:]), self.assertRaises(Exception):
                c.read_log(text, "portable")

    def test_changed_input_never_compared(self):
        a = c.read_log(fixture(), "portable")
        b = c.read_log(fixture("avx2-no-fma"), "avx2-no-fma")
        b["components"]["pcm_input"] = "b" * 64
        with self.assertRaises(Exception):
            c.compare_pair(a, b)

    def test_hash_only_difference_explicit(self):
        a = c.read_log(fixture(), "portable")
        b = c.read_log(fixture("avx2-no-fma"), "avx2-no-fma")
        b["components"]["tuning_spectra"] = "b" * 64
        report = c.compare_pair(a, b)
        self.assertEqual(report["hash_only_differences"], ["tuning_spectra"])
        self.assertFalse(report["exact"])

    def test_factorial_classification(self):
        self.assertEqual(c.classify([1, 1, 1, 1]), "all_exact")
        self.assertEqual(c.classify([1, 1, 2, 2]), "os_split")
        self.assertEqual(c.classify([1, 2, 1, 2]), "target_split")
        self.assertEqual(c.classify([1, 1, 1, 2]), "interaction")


if __name__ == "__main__":
    unittest.main()
