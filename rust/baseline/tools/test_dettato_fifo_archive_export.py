"""Independent RIFF reader negative controls."""
from pathlib import Path
import struct
import tempfile
import unittest
import wave

import dettato_fifo_archive_export as p


class WavReadbackTests(unittest.TestCase):
    def setUp(self):
        self.root=tempfile.TemporaryDirectory()
        self.addCleanup(self.root.cleanup)
        self.path=Path(self.root.name)/"test.wav"

    def write(self,values,channels=2,rate=44100):
        with wave.open(str(self.path),"wb") as stream:
            stream.setnchannels(channels)
            stream.setsampwidth(2)
            stream.setframerate(rate)
            stream.writeframes(struct.pack("<"+"h"*len(values),*values))

    def test_actual_peak_count_and_length(self):
        self.write([0,-10,20,0,29491,-10])
        report=p.inspect_wav(self.path,3)
        self.assertEqual((report["peak"],report["nonzero_samples"],report["bytes"]),(29491,4,56))
        self.assertEqual(len(report["sha256"]),64)
        self.assertNotEqual(report["sha256"],report["pcm_sha256"])

    def test_silence_and_ceiling(self):
        for values in ([0,0],[29492,0],[-32768,0]):
            self.write(values)
            with self.assertRaises(ValueError):
                p.inspect_wav(self.path,1)

    def test_wrong_geometry_and_trailing_bytes(self):
        for channels,rate in ((1,44100),(2,48000)):
            self.write([1,2,3,4],channels,rate)
            with self.assertRaises(ValueError):
                p.inspect_wav(self.path,2)
        self.write([1,2,3,4])
        self.path.write_bytes(self.path.read_bytes()+b"\0")
        with self.assertRaises(ValueError):
            p.inspect_wav(self.path,2)

    def test_truncated_or_wrong_header(self):
        self.write([1,2,3,4])
        original=self.path.read_bytes()
        for data in (original[:-1],b"RIFX"+original[4:]):
            self.path.write_bytes(data)
            with self.assertRaises(ValueError):
                p.inspect_wav(self.path,2)


if __name__=="__main__":
    unittest.main()
