import unittest
import dense_stop_receipt as p


def rows():
    return [dict(mode=n%4,chunk=n//4%4+1,channels=n//16%2+1,cancel_ns=10,cleanup_ns=1000,
                 rendered_frames=(n//4%4+1)*512,submits=n//4%4+1-int(n%2==0),
                 voices=96,stale_submits=0,queued_after=0) for n in range(1000)]


class DenseStopReceiptTests(unittest.TestCase):
    def test_complete_fixed_population(self):
        report=p.verify(rows())
        self.assertEqual(len(report["groups"]),8)
        self.assertEqual(sum(r["count"] for r in report["groups"]),1000)
        self.assertFalse(report["physical_latency_measured"])
        self.assertFalse(report["output_48000_measured"])

    def test_stale_queued_and_incomplete_render_rejected(self):
        for field,value in (("stale_submits",1),("queued_after",512),("rendered_frames",0),
                            ("voices",95),("submits",20),("cleanup_ns",9),("channels",3)):
            data=rows()
            data[100][field]=value
            with self.assertRaises(ValueError):
                p.verify(data)
        with self.assertRaises(ValueError):
            p.verify(rows()[:-1])


if __name__=="__main__":
    unittest.main()
