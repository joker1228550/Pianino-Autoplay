import copy
import unittest
from diagnostic_stable_tree_receipt import check_probe, FIELDS


class QueryFamilyControls(unittest.TestCase):
    def test_identity_scope_and_field_equivalence(self):
        row = dict(automation_id="controls.find", runtime_id=[42, 7], name="Find",
                   control_type=50004, enabled=True, focusable=True, offscreen=False,
                   help="", bounds=[0.,0.,100.,20.], parent="pianino.studio",
                   patterns=[10002,10014])
        initial = {row["automation_id"]: row}
        for family, fields in FIELDS.items():
            value = dict(process_id=7, nodes=[{k:row[k] for k in ("automation_id","runtime_id",*fields)}])
            self.assertTrue(check_probe(value,7,initial,family))
            bad = copy.deepcopy(value)
            bad["nodes"][0]["runtime_id"] = [42,8]
            with self.assertRaises(ValueError):
                check_probe(bad,7,initial,family)
            bad = copy.deepcopy(value)
            bad["nodes"].append(bad["nodes"][0])
            with self.assertRaises(ValueError):
                check_probe(bad,7,initial,family)
            bad = copy.deepcopy(value)
            bad["nodes"][0]["extra"] = False
            with self.assertRaises(ValueError):
                check_probe(bad,7,initial,family)


if __name__=="__main__":
    unittest.main()
