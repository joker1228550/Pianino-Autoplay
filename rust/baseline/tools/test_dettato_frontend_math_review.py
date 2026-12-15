import copy
import json
import unittest

from dettato_frontend_math_review import CASES, POLICIES, PREFIX, checked, collect, compare


def receipt():
    rows=[]
    for rate,frames,mono in CASES:
        native=dict(power="a"*64,log="b"*64,group="c"*64,
            log_changed=0,group_changed=0,log_max_abs=0.,group_max_abs=0.)
        policies={k:copy.deepcopy(native) for k in POLICIES}
        for k in ("log_only","all_portable"):
            policies[k].update(log="d"*64,log_changed=10,log_max_abs=.00001)
        policies["all_portable"].update(group="e"*64,group_changed=20,group_max_abs=.00002)
        rows.append(dict(rate=rate,frames=frames,mono_frames=mono,source_pcm="1"*64,
                         mono_pcm="1"*64,values=9*(mono//160)*288,policies=policies))
    return dict(schema="pianino-dettato-frontend-math-study-v1",scope="fixed-clock-unpadded-no-retune",
                cases=rows,repeatable=True,inference=False,promoted=False,release_accepted=False)


class FrontendMathReviewTests(unittest.TestCase):
    def test_candidates_not_musical_acceptance(self):
        a=receipt()
        b=copy.deepcopy(a)
        for row in b["cases"]:
            for key in ("native","power_only"):
                row["policies"][key]["log"]="f"*64
            row["policies"]["native"]["group"]="0"*64
            for key in POLICIES[1:]:
                row["policies"][key].update(group_changed=1,group_max_abs=.00001)
        r=compare(a,b)
        self.assertEqual(r["candidate_cross_os_exact"],["log_only","all_portable"])
        self.assertTrue(r["candidate_requires_musical_ab"])
        self.assertFalse(r["release_accepted"])

    def test_refuse_input_power_and_metric_substitution(self):
        a=receipt()
        for field,value in (("power","0"*64),("log_changed",0),("log_max_abs",float("nan"))):
            b=copy.deepcopy(a)
            b["cases"][0]["policies"]["log_only"][field]=value
            with self.assertRaises(ValueError):
                checked(b)
        b=copy.deepcopy(a)
        b["cases"][0]["source_pcm"]=b["cases"][0]["mono_pcm"]="2"*64
        with self.assertRaises(ValueError):
            compare(a,b)

    def test_collector_requires_one_complete_receipt(self):
        line=PREFIX+json.dumps(receipt())
        self.assertEqual(collect(line),receipt())
        for bad in ("",line+"\n"+line):
            with self.assertRaises(ValueError):
                collect(bad)


if __name__=="__main__":
    unittest.main()
