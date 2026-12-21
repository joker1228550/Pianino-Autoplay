import json
from pathlib import Path
import tempfile
import unittest

import dettato_portable_lto as p


class WindowsProcessReceipts(unittest.TestCase):
    def test_exact_integer_counters_and_peak(self):
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/"time.txt"
            row=dict(schema="pianino-win-process-times-v1",user_100ns=12345678,
                     kernel_100ns=765432,peak_working_set_bytes=1025,
                     terminal_peak_confirmed=True)
            path.write_text(json.dumps(row),encoding="ascii")
            r=p.cpu_stats(path)
            self.assertEqual(r["cpu_seconds"],12345678/10000000+765432/10000000)
            self.assertEqual(r["peak_rss_kib"],2)
            for bad in (dict(row,terminal_peak_confirmed=False),dict(row,user_100ns=True),
                        dict(row,peak_working_set_bytes=0),dict(row,kernel_100ns=-1)):
                path.write_text(json.dumps(bad),encoding="ascii")
                with self.assertRaises(ValueError):
                    p.cpu_stats(path)


if __name__=="__main__":
    unittest.main()
