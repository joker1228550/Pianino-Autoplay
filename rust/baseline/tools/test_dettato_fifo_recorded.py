"""Strict offline negative controls for independent FIFO archive readback."""
import json
import unittest

import dettato_fifo_recorded as proof
import dettato_eval as ev
from test_dettato_instrument_scope import smf


def log(rows, ordinary, duration=17.):
    header = dict(fifo_proof="raw-intervals-v1", count=len(rows),
                  duration=duration, ordinary_hex=ordinary.hex())
    return ("\n".join(json.dumps(r) for r in [header, *rows])+"\n").encode()


def row(i, on, off, velocity):
    return dict(fifo_row=i, drum=False, program=68, pitch=60, on=on, off=off, velocity=velocity)


class RawTests(unittest.TestCase):
    def setUp(self):
        self.rows = [row(0, .25, 1.5, 80), row(1, .5, 1., 90)]
        self.ordinary = smf([ev.note(.25, 1.5, 60, 68, velocity=80),
                             ev.note(.5, 1., 60, 68, velocity=90)], 17.)

    def test_raw_intervals_not_fifo_reconstructed(self):
        ordinary, intended = proof.raw_receipt(log(self.rows, self.ordinary), 17.)
        self.assertEqual(ordinary, self.ordinary)
        self.assertEqual(intended[(False, 68, 60, 2400, 14400, 80)], 1)
        self.assertEqual(intended[(False, 68, 60, 4800, 9600, 90)], 1)
        before = proof.wire(ev.inspect_native_smf(ordinary, 17.))
        self.assertNotEqual(before, intended)
        self.assertEqual(proof.attacks(before), proof.attacks(intended))
        self.assertEqual(proof.releases(before), proof.releases(intended))

    def test_duplicate_header(self):
        data = log(self.rows, self.ordinary)
        with self.assertRaises(ValueError):
            proof.raw_receipt(data.splitlines()[0]+b"\n"+data, 17.)

    def test_invalid_rows(self):
        for bad in (dict(fifo_row=1), dict(velocity=True), dict(off=18.),
                    dict(program=128), dict(drum=0), dict(on=.75, off=.5)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                proof.raw_receipt(log([dict(self.rows[0], **bad), self.rows[1]], self.ordinary), 17.)

    def test_duration_and_count(self):
        with self.assertRaises(ValueError):
            proof.raw_receipt(log(self.rows, self.ordinary, 16.), 17.)
        with self.assertRaises(ValueError):
            proof.raw_receipt(log(self.rows, self.ordinary).splitlines()[0]+b"\n", 17.)

    def test_parser_default_stays_strict_and_archive_has_separate_routes(self):
        import struct
        a = smf([ev.note(.25, 1.5, 60, 68, velocity=80)], 17.)
        b = smf([ev.note(.5, 1., 60, 68, velocity=90)], 17.)
        # Conductor is the first chunk after the 14-byte header.
        cut = 22+struct.unpack_from(">I", b, 18)[0]
        track = b[cut:]
        # Reassign the second track's program and channel events to channel 1.
        track = track.replace(b"\xc0\x44", b"\xc1\x44").replace(b"\x90\x3c", b"\x91\x3c").replace(b"\x80\x3c", b"\x81\x3c")
        data = a[:10]+b"\x00\x03"+a[12:]+track
        with self.assertRaises(ValueError):
            ev.inspect_native_smf(data, 17.)
        parsed = ev.inspect_native_smf(data, 17., allow_repeated_programs=True)
        self.assertEqual(proof.wire(parsed), proof.raw_receipt(log(self.rows, self.ordinary), 17.)[1])
        with self.assertRaises(ValueError):
            ev.inspect_native_smf(a[:10]+b"\x00\x03"+a[12:]+b[cut:], 17., allow_repeated_programs=True)


if __name__ == "__main__":
    unittest.main()
