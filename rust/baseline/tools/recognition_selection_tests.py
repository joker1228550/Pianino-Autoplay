#!/usr/bin/env python3
"""Synthetic rejection controls for the range reader; never native evidence."""
import copy
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
import wave

from browser_receipt import png_bytes
import recognition_selection_receipt as r


def wav(pcm):
    stream = io.BytesIO()
    with wave.open(stream, "wb") as out:
        out.setnchannels(2)
        out.setsampwidth(2)
        out.setframerate(48000)
        out.writeframes(pcm)
    return stream.getvalue()


def fixture(root):
    pcm = b"".join(struct.pack("<hh", n % 30000, -(n % 20000)) for n in range(96000))
    source, selected = wav(pcm), wav(pcm[24000 * 4:60000 * 4])
    source_hash, input_hash = r.digest(source), r.digest(selected)
    selection = (f"selection=wav-frames\nsource.bytes={len(source)}\nsource.sha256={source_hash}\n"
                 "source.rate=48000\nsource.frames=96000\nselection.start-us=500000\n"
                 "selection.end-us=1250000\nselection.first-frame=24000\nselection.end-frame=60000\n")
    plan = (f"PIANINO-RECOGNITION-ADD-PLAN-4\ninput.bytes={len(selected)}\ninput.sha256={input_hash}\n"
            f"samples=36000\nengine=dettato-native\noptions={r.DETTATO_DEFAULT}\n" + selection + "writes=none\n").encode("ascii")
    approval = r.digest(plan)
    job = (f"PIANINO-RECOGNITION-JOB-4\nid={approval[:32]}\ninput.bytes={len(selected)}\n"
           f"input.sha256={input_hash}\nengine=dettato-native\nmodel.sha256={r.MODEL}\noptions={r.DETTATO_DEFAULT}\n"
           + selection).encode("ascii")
    for name, raw in (("source.wav", source), ("input.wav", selected), ("job.manifest", job),
                      ("plan.txt", plan + f"plan.sha256={approval}\n".encode("ascii"))):
        (root / name).write_bytes(raw)
    palette = [(8, 9, 20), (20, 22, 43), (43, 48, 75), (68, 255, 223)]
    palette += [(n, n + 1, n + 2) for n in range(12)]
    row = bytes(v for color in palette for v in color)
    rgb = (row * (764 * 570 // len(palette) + 1))[:764 * 570 * 3]
    frame = png_bytes(764, 570, rgb)
    captures = []
    for name in ("range-preview.png", "range-queued.png"):
        (root / name).write_bytes(frame)
        captures.append(dict(file=name, sha256=r.digest(frame), width=764, height=570,
                             colors=16, theme="neon", capture_flags=1))
    report = dict(schema="pianino.recognition-selection.native.v1", passed=True,
                  neon_sha256="b" * 64, worker_sha256="c" * 64, stale_range_disabled=True,
                  reopened_queued=True, clean_exits=2, source_preserved=True,
                  additional_inference=0, activation=False, captures=captures,
                  geometry=dict(dpi=96, layout_dpi=96, client=[764, 570], controls=38,
                                overlaps=0, labels_fitted=28, fonts_checked=38, preview_only=False))
    (root / "check.json").write_text(json.dumps(report), encoding="utf-8")
    return report


class SelectionReader(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.report = fixture(self.root)

    def tearDown(self):
        self.temp.cleanup()

    def verify(self):
        return r.verify(self.root, "b" * 64, "c" * 64)

    def refused(self):
        with self.assertRaises((ValueError, KeyError, TypeError, OSError, EOFError, wave.Error)):
            self.verify()

    def test_reader_baseline_is_not_a_native_run(self):
        result = self.verify()
        self.assertEqual(result["frames"], 36000)
        self.assertTrue(result["exact_encoded_pcm"])
        self.assertFalse(result["physical_input"])
        self.assertFalse(result["musical_acceptance"])

    def test_canonical_job_model_and_every_field_are_required(self):
        path = self.root / "job.manifest"
        original = path.read_bytes()
        changes = [original.replace(r.MODEL.encode(), b"0" * 64),
                   original + b"unknown=1\n", original[:-1], original.replace(b"\n", b"\r\n"),
                   original.replace(b"source.rate=48000\n", b""),
                   original.replace(b"source.rate=48000", b"source.rate=048000"),
                   original.replace(b"source.rate=48000", b"source.rate=44100"),
                   original.replace(b"selection.first-frame=24000", b"selection.first-frame=24001"),
                   original.replace(b"source.rate=48000\nsource.frames=96000\n",
                                    b"source.frames=96000\nsource.rate=48000\n")]
        for raw in changes:
            with self.subTest(raw=raw[:60]):
                path.write_bytes(raw)
                self.refused()
        path.write_bytes(original)
        self.verify()

    def test_plan_approval_rejects_altered_and_extra_fields_even_if_rehashed(self):
        path = self.root / "plan.txt"
        original = path.read_bytes()
        prefix = original.rsplit(b"plan.sha256=", 1)[0]
        for raw in (prefix + b"unknown=1\n",
                    prefix.replace(b"selection.end-us=1250000", b"selection.end-us=1500000"),
                    prefix.replace(b"writes=none", b"writes=allowed"),
                    prefix.replace(b"samples=36000\n", b""),
                    prefix.replace(b"samples=36000\n", b"samples=36000\nsamples=36000\n")):
            path.write_bytes(raw + f"plan.sha256={r.digest(raw)}\n".encode())
            self.refused()
        path.write_bytes(original.replace(b"plan.sha256=", b"plan.sha256=0"))
        self.refused()

    def test_retained_source_and_prepared_pcm_cannot_change(self):
        for name in ("source.wav", "input.wav"):
            path = self.root / name
            original = path.read_bytes()
            for raw in (original[:-1], original[:100] + bytes([original[100] ^ 1]) + original[101:]):
                path.write_bytes(raw)
                self.refused()
            path.write_bytes(original)
        self.verify()

    def test_observed_scope_and_control_geometry_cannot_be_relaxed(self):
        for key, value in (("additional_inference", 1), ("additional_inference", False),
                           ("neon_sha256", "d" * 64), ("worker_sha256", "d" * 64),
                           ("stale_range_disabled", False), ("reopened_queued", False),
                           ("activation", True), ("source_preserved", False), ("clean_exits", 1)):
            report = dict(self.report, **{key: value})
            (self.root / "check.json").write_text(json.dumps(report), encoding="utf-8")
            self.refused()
        for key, value in (("controls", 29), ("labels_fitted", 21), ("fonts_checked", 29),
                           ("overlaps", 1), ("client", [880, 520]), ("preview_only", True)):
            report = copy.deepcopy(self.report)
            report["geometry"][key] = value
            (self.root / "check.json").write_text(json.dumps(report), encoding="utf-8")
            self.refused()

    def test_blank_or_changed_capture_is_refused(self):
        path = self.root / "range-preview.png"
        original = path.read_bytes()
        path.write_bytes(original[:-4])
        self.refused()
        black = png_bytes(764, 570, b"\0" * (764 * 570 * 3))
        path.write_bytes(black)
        report = copy.deepcopy(self.report)
        report["captures"][0].update(sha256=r.digest(black), colors=1)
        (self.root / "check.json").write_text(json.dumps(report), encoding="utf-8")
        self.refused()


if __name__ == "__main__":
    unittest.main(verbosity=2)
