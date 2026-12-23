import struct
from hashlib import sha256
import unittest

import recognition_long_queue as gate


class LongQueueContracts(unittest.TestCase):
    def test_geometry(self):
        self.assertEqual(gate.SAMPLES,39690000)
        self.assertEqual(gate.WINDOWS,1098)
        self.assertLessEqual(gate.WINDOWS* (84+142*704),gate.MAX_CACHE)

    def test_progress_strict(self):
        one=f"stage=checkpoint;done=1;total={gate.WINDOWS};source=computed\n".encode()
        self.assertEqual(gate.progress(one),["computed"])
        for bad in (one+one,one.replace(b"done=1",b"done=2"),
                    one.replace(b"computed",b"unknown"),one.replace(b"total=1098",b"total=1097")):
            with self.assertRaises(ValueError):
                gate.progress(bad)

    def test_block_corruption_and_identity(self):
        m=b"actual identity"
        payload=struct.pack("<f",0.5)*(142*176)
        block=b"PNBPCHK1"+sha256(m).digest()+struct.pack("<III",0,142,len(payload))+sha256(payload).digest()+payload
        row=gate.block_record(block,m,0)
        self.assertEqual(row["bytes"],len(block))
        for raw,identity,index in [(block[:-1],m,0),(block[:-1]+b"\xff",m,0),
                                    (block,b"other identity",0),(block,m,1)]:
            with self.assertRaises(ValueError):
                gate.block_record(raw,identity,index)
        self.assertEqual(gate.check_inventory([row],m,1),len(m)+len(block))
        with self.assertRaises(ValueError):
            gate.check_inventory([row,row],m,1)


if __name__=="__main__":
    unittest.main()
