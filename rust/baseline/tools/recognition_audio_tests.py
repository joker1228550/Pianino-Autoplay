#!/usr/bin/env python3
"""Synthetic negative controls for compressed receipts; not decoder evidence."""
import copy
import json
from pathlib import Path
import struct
import tempfile
import unittest

from browser_receipt import png_bytes
import recognition_audio_receipt as r


def wav(pcm, rate, channels):
    return (b"RIFF" + struct.pack("<I", len(pcm) + 36) + b"WAVEfmt "
            + struct.pack("<IHHIIHH", 16, 3, channels, rate, rate * channels * 4, channels * 4, 32)
            + b"data" + struct.pack("<I", len(pcm)) + pcm)


def fixture(root):
    """Known encoded files with synthetic float PCM solely exercise the reader."""
    fixtures = Path(__file__).resolve().parents[2] / "fixtures/p09"
    cases = []
    captures = []
    palette = [(8, 9, 20), (20, 22, 43), (43, 48, 75), (68, 255, 223)]
    palette += [(n, n + 1, n + 2) for n in range(12)]
    row = bytes(v for color in palette for v in color)
    rgb = (row * (764 * 570 // len(palette) + 1))[:764 * 570 * 3]
    frame = png_bytes(764, 570, rgb)
    for codec, (name, decoder, rate, channels, original_sha) in r.CASES.items():
        folder = root / codec
        folder.mkdir()
        file = "stereo-22050.ogg" if codec == "ogg-vorbis" else f"synthetic.{codec}"
        source = (fixtures / file).read_bytes()
        assert r.digest(source) == original_sha
        total = 24255 if codec == "ogg-vorbis" else 1764
        pcm = b"".join(struct.pack("<f", (i % 1024 - 512) / 512)
                       for i in range(total * channels))
        first, end = ((us * rate + 999999) // 1000000 for us in (10001, 30001))
        selected = wav(pcm[first * channels * 4:end * channels * 4], rate, channels)
        source_fields = (f"selection=decoded-frames\nsource.codec={codec}\nsource.decoder={decoder}\n"
                         f"source.channels={channels}\nsource.bytes={len(source)}\n"
                         f"source.sha256={original_sha}\nsource.rate={rate}\nsource.frames={total}\n"
                         f"selection.start-us=10001\nselection.end-us=30001\n"
                         f"selection.first-frame={first}\nselection.end-frame={end}\n")
        inputs = f"input.bytes={len(selected)}\ninput.sha256={r.digest(selected)}\n"
        plan = ("PIANINO-RECOGNITION-ADD-PLAN-4\n" + inputs + f"samples={end - first}\n"
                f"engine=dettato-native\noptions={r.DETTATO_DEFAULT}\n" + source_fields + "writes=none\n").encode()
        approval = r.digest(plan)
        job = (f"PIANINO-RECOGNITION-JOB-4\nid={approval[:32]}\n" + inputs
               + f"engine=dettato-native\nmodel.sha256={r.MODEL}\noptions={r.DETTATO_DEFAULT}\n" + source_fields).encode()
        queued = (f"PIANINO-RECOGNITION-ATTEMPT-1\njob.sha256={r.digest(job)}\n"
                  "attempt=1\nphase=queued\n").encode()
        for filename, raw in ((name, source), ("whole.wav", wav(pcm, rate, channels)),
                              ("input.wav", selected), ("job.manifest", job),
                              ("queued.manifest", queued),
                              ("plan.txt", plan + f"plan.sha256={approval}\n".encode()),
                              ("recognition-queue.manifest", b"PIANINO-RECOGNITION-QUEUE-2\n"
                               b"engine=dettato-native\nsource=local-audio\nstartup=manual\n")):
            (folder / filename).write_bytes(raw)
        cases.append(r.read_case(folder, codec))
        image = f"{codec}.png"
        (root / image).write_bytes(frame)
        captures.append(dict(file=image, sha256=r.digest(frame), width=764, height=570,
                             colors=16, theme="neon", capture_flags=1,
                             geometry=dict(dpi=96, layout_dpi=96, client=[764, 570], controls=38,
                                           overlaps=0, labels_fitted=28, fonts_checked=38, preview_only=False)))
    report = dict(schema="pianino.recognition-compressed.native.v1", passed=True,
                  neon_sha256="b" * 64, worker_sha256="c" * 64,
                  additional_inference=0, activation=False, clean_exits=6, stale_range_disabled=True,
                  external_source_removed=True, source_tamper_refused=True, cases=cases, captures=captures)
    (root / "check.json").write_text(json.dumps(report), encoding="utf-8")
    return report


class AudioReader(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.report = fixture(self.root)

    def tearDown(self):
        self.temp.cleanup()

    def verify(self):
        return r.verify(self.root, "b" * 64, "c" * 64)

    def refused(self, codec=None):
        with self.assertRaises((ValueError, KeyError, TypeError, OSError, EOFError, struct.error)):
            self.verify() if codec is None else r.read_case(self.root / codec, codec)

    def test_reader_baseline_is_synthetic_not_native_decoding(self):
        result = self.verify()
        self.assertEqual(len(result["cases"]), 3)
        self.assertEqual(result["cases"][2]["source_rate"], 22050)
        self.assertEqual(result["cases"][2]["source_channels"], 2)
        self.assertFalse(result["physical_audio"])
        self.assertFalse(result["musical_acceptance"])

    def test_every_original_and_selected_native_pcm_byte_is_bound(self):
        for codec, (name, _, _, _, _) in r.CASES.items():
            for filename in (name, "input.wav", "whole.wav"):
                path = self.root / codec / filename
                original = path.read_bytes()
                # Whole PCM is compared only over the selected interval.
                offset = 44 + self.report["cases"][list(r.CASES).index(codec)]["first_frame"] * r.CASES[codec][3] * 4
                offset = offset if filename == "whole.wav" else len(original) - 1
                wrong = bytearray(original)
                wrong[offset] ^= 1
                for raw in (original[:-1], wrong):
                    path.write_bytes(raw)
                    self.refused(codec)
                path.write_bytes(original)

    def test_native_format_rate_channels_finiteness_and_precision_are_exact(self):
        path = self.root / "ogg-vorbis/input.wav"
        original = path.read_bytes()
        for offset, value in ((20, struct.pack("<H", 1)), (22, struct.pack("<H", 1)),
                              (24, struct.pack("<I", 44100)), (34, struct.pack("<H", 16)),
                              (44, struct.pack("<f", float("nan"))),
                              (44, struct.pack("<f", float("inf")))):
            wrong = bytearray(original)
            wrong[offset:offset + len(value)] = value
            path.write_bytes(wrong)
            self.refused("ogg-vorbis")
        path.write_bytes(original)
        self.assertEqual(r.read_case(self.root / "ogg-vorbis", "ogg-vorbis")["source_rate"], 22050)

    def test_job_and_queue_versions_decoder_layout_and_attempt_binding_are_required(self):
        folder = self.root / "ogg-vorbis"
        path = folder / "job.manifest"
        original = path.read_bytes()
        for before, after in ((b"JOB-4", b"JOB-3"), (r.MODEL.encode(), b"0" * 64),
                              (b"source.channels=2", b"source.channels=1"),
                              (b"source.codec=ogg-vorbis", b"source.codec=mp3"),
                              (b"source.decoder=lewton-native-float-v1", b"source.decoder=other"),
                              (b"source.rate=22050", b"source.rate=022050"),
                              (b"selection.first-frame=221", b"selection.first-frame=220"),
                              (b"selection.start-us=10001", b"selection.start-us=10002")):
            path.write_bytes(original.replace(before, after))
            self.refused("ogg-vorbis")
        path.write_bytes(original + b"extra=1\n")
        self.refused("ogg-vorbis")
        path.write_bytes(original)
        for name, before, after in (("recognition-queue.manifest", b"QUEUE-2", b"QUEUE-1"),
                                    ("recognition-queue.manifest", b"local-audio", b"local-wav"),
                                    ("queued.manifest", b"attempt=1", b"attempt=2"),
                                    ("queued.manifest", b"phase=queued", b"phase=ready")):
            path = folder / name
            original = path.read_bytes()
            path.write_bytes(original.replace(before, after))
            self.refused("ogg-vorbis")
            path.write_bytes(original)

    def test_plan_rehash_cannot_change_requested_microseconds_or_field_order(self):
        path = self.root / "ogg-vorbis/plan.txt"
        original = path.read_bytes()
        prefix = original.rsplit(b"plan.sha256=", 1)[0]
        for raw in (prefix.replace(b"start-us=10001", b"start-us=10002"),
                    prefix.replace(b"writes=none", b"writes=allowed"), prefix + b"unknown=1\n",
                    prefix.replace(b"source.rate=22050\nsource.frames=24255\n",
                                   b"source.frames=24255\nsource.rate=22050\n")):
            path.write_bytes(raw + f"plan.sha256={r.digest(raw)}\n".encode())
            self.refused("ogg-vorbis")

    def test_native_scope_and_reported_descriptors_cannot_be_relaxed(self):
        for key, value in (("additional_inference", 1), ("additional_inference", False),
                           ("clean_exits", 5), ("clean_exits", 6.0), ("activation", True),
                           ("stale_range_disabled", False), ("external_source_removed", False),
                           ("source_tamper_refused", False), ("neon_sha256", "d" * 64),
                           ("worker_sha256", "d" * 64), ("cases", [])):
            report = dict(self.report, **{key: value})
            (self.root / "check.json").write_text(json.dumps(report), encoding="utf-8")
            self.refused()

    def test_geometry_wrong_theme_and_blank_capture_are_refused(self):
        for key, value in (("controls", 34), ("fonts_checked", 34), ("labels_fitted", 24),
                           ("preview_only", True), ("overlaps", 1), ("client", [880, 520])):
            report = copy.deepcopy(self.report)
            report["captures"][0]["geometry"][key] = value
            (self.root / "check.json").write_text(json.dumps(report), encoding="utf-8")
            self.refused()
        black = png_bytes(764, 570, b"\0" * (764 * 570 * 3))
        path = self.root / "mp3.png"
        path.write_bytes(black)
        report = copy.deepcopy(self.report)
        report["captures"][0].update(sha256=r.digest(black), colors=1)
        (self.root / "check.json").write_text(json.dumps(report), encoding="utf-8")
        self.refused()


if __name__ == "__main__":
    unittest.main(verbosity=2)
