import copy
import unittest
from manual_physical_receipt import validate, SCHEMA


def fixture():
    h=dict(schema=SCHEMA,kind="header",version="3.18.7",commit="a"*40,exe_sha256="b"*64,
           manifest_sha256="c"*64,pid=42,process_start_ticks=123,os_build=19045,os_revision=1,
           os_64bit=True,requested_seconds=30,interval_seconds=5,diagnostic_only=True,physical_acceptance=False)
    samples=[dict(kind="sample",ordinal=i+1,elapsed_ms=i*5000,pid=42,cpu_100ns=i*12345,
                  private_bytes=123456,working_set_bytes=234567,handles=42,threads=4,gdi=12,user_objects=8)
             for i in range(7)]
    f=dict(kind="footer",elapsed_ms=30020,samples=7,complete=True,reason="elapsed",
           binding_verified=True,physical_acceptance=False)
    return [h,*samples,f]


class PhysicalReadback(unittest.TestCase):
    def read(self, rows):
        return validate(rows,"a"*40,"b"*64,"c"*64)

    def test_real_schema_does_not_claim_physical_acceptance(self):
        r=self.read(fixture())
        self.assertTrue(r["complete"] and r["gap_free"])
        self.assertFalse(r["eight_hour_observation"] or r["full_T34_accepted"] or r["release_accepted"])
        self.assertEqual(r["first_medians"]["handles"],42)

    def test_refuse_changed_bundle_process_time_and_false_completion(self):
        for index,key,value in ((0,"commit","d"*40),(1,"pid",11),(2,"elapsed_ms",0),
                                (2,"cpu_100ns",-1),(-1,"samples",99),(-1,"physical_acceptance",True)):
            bad=fixture()
            bad[index][key]=value
            with self.assertRaises(ValueError):
                self.read(bad)
        bad=fixture()
        bad[0]["requested_seconds"]=28800
        with self.assertRaises(ValueError):
            self.read(bad)

    def test_gap_and_interruption_are_preserved(self):
        rows=fixture()
        rows[3]["elapsed_ms"]=19000
        rows[4]["elapsed_ms"]=20000
        rows[5]["elapsed_ms"]=25000
        rows[6]["elapsed_ms"]=29000
        self.assertFalse(self.read(rows)["gap_free"])
        rows=fixture()[:-2]+[dict(kind="footer",elapsed_ms=26000,samples=6,complete=False,
             reason="process-exited",binding_verified=False,physical_acceptance=False)]
        self.assertFalse(self.read(rows)["complete"])


if __name__=="__main__":
    unittest.main()
