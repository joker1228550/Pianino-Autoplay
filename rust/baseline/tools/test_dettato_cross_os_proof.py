import unittest
from dettato_cross_os_proof import differences


class ExactProofComparisonTests(unittest.TestCase):
    def test_only_serialized_proof_identity_passes(self):
        a={"source_proof":{"corpus_json_sha256":"a"*64,"recordings":[{"track":"2382","notes":455}]}}
        self.assertEqual(differences(a,a),[])
        b={"source_proof":{"corpus_json_sha256":"b"*64,"recordings":[{"track":"2382","notes":455}]}}
        self.assertEqual(differences(a,b),["$.source_proof.corpus_json_sha256"])
        b["source_proof"]["recordings"][0]["notes"]=454
        self.assertEqual(differences(a,b),["$.source_proof.corpus_json_sha256","$.source_proof.recordings[0].notes"])

    def test_strict_types_structure_and_bound(self):
        self.assertEqual(differences({"v":True},{"v":1}),["$.v"])
        self.assertEqual(differences({"a":[]},{"a":[1]}),["$.a.length"])
        self.assertEqual(differences({"a":0},{"b":0}),["$.a","$.b"])
        self.assertEqual(differences(list(range(40)),list(range(1,41)),limit=3),
                         ["$[0]","$[1]","$[2]"])


if __name__=="__main__":
    unittest.main()
