"""Small deterministic reader controls, not fabricated native acceptance."""
import copy
import io
import math
import stat
import struct
import unittest
import wave
import zipfile

from recognition_options_receipt import (BASIC_CUSTOM, BASIC_DEFAULT, DETTATO_DEFAULT,
    P06_INPUT_BYTES, P06_MODEL_SAMPLES, P06_SOURCE_FRAMES, P06_SOURCE_RATE, parse_options)
from recognition_options_native_receipt import (
    BUTTONS, CLASS, OPTION_IDS, OPTIONS_CLASS, PANEL_IDS, RESULT, STEPS,
    digest, marker, options_contract, outcome, read_zip, snapshots_contract, whole,
)


def options_fixture():
    controls = {}
    for i, ident in enumerate(OPTION_IDS):
        x, y = 10 + (i % 4) * 170, 10 + (i // 4) * 55
        controls[str(ident)] = dict(pid=42, hwnd=1000 + ident, visible=True, enabled=True,
                                   text="test-only structural fixture", rect=[x, y, x + 160, y + 40])
    for ident, text in ((1001, "0.5"), (1002, "0.3"), (1003, "80"),
                        (1004, "21"), (1005, "108"), (1006, "2")):
        controls[str(ident)]["text"] = text
    for ident in (1010, 1011, 1012):
        controls[str(ident)]["checked"] = 1
    return dict(pid=42, hwnd=44, owner_hwnd=43, **{"class": OPTIONS_CLASS}, visible=True,
                child_ids=list(OPTION_IDS), controls=controls,
                geometry=dict(client=[700, 492], layout_dpi=96, controls=23, fonts_checked=23,
                              labels_fitted=17, overlaps=0))


def rows_fixture():
    rows = []
    for i, step in enumerate(STEPS):
        active = step in STEPS[3:11]
        work = step in ("queued_blocked", "idle_stopped", "worker_running", "worker_cancelled")
        playing = step in ("idle_playing", "queued_blocked", "ready_playing", "ready_resumed")
        phase = 2 if playing else 3 if step == "ready_paused" else 4
        enabled = {str(k): k in (114, 116, 124, 128, 129) for k in BUTTONS}
        enabled["130"] = phase in (2, 3)
        enabled["110"] = step == "idle_stopped"
        enabled["111"] = step == "worker_running"
        rows.append(dict(step=step, elapsed_ms=i * 300, owned_worker=int(active),
            child_pid=45 if active else None, child_alive=active,
            audition_phase=phase, audition_frame=100 if phase in (2, 3) else 0,
            panel=dict(hwnd=43, pid=42, **{"class": CLASS}, owner_hwnd=41, visible=True,
                child_ids=list(PANEL_IDS), selected_id="b" * 32 if work else "a" * 32, enabled=enabled),
            main=dict(installed=int(i >= 10), home=int(i < 10), notes=53 if i >= 10 else 0,
                source_sha256=RESULT if i >= 10 else "0" * 64, playback_frame=0, audition=0,
                loader_active=0, loader_worker=0)))
    return rows


class OptionsReaderTests(unittest.TestCase):
    def test_defaults_and_custom_binary64_are_independently_decoded(self):
        self.assertEqual(parse_options(BASIC_DEFAULT), dict(engine="basic-pitch", onset=.5, frame=.3,
            minimum_ms=80., midi_min=21, midi_max=108, infer=True, melodia=True, quiet_tail=True, threads=2))
        self.assertEqual(parse_options(BASIC_CUSTOM), dict(engine="basic-pitch", onset=.65, frame=.25,
            minimum_ms=125.5, midi_min=48, midi_max=84, infer=False, melodia=False, quiet_tail=False, threads=3))
        self.assertEqual(parse_options(DETTATO_DEFAULT), dict(engine="dettato-native", quiet_tail=True, threads=2))
        self.assertEqual(round(80 * 22050 / 1000 / 256), 7)

    def test_noncanonical_and_out_of_range_options_refuse(self):
        invalid = [None, "", BASIC_DEFAULT + "\n", BASIC_DEFAULT + ":2", BASIC_DEFAULT.replace("PNRO1", "PNRO2"),
                   BASIC_DEFAULT.replace("basic-pitch", "dettato-native"),
                   BASIC_DEFAULT.replace(":21:108:", ":108:21:"),
                   BASIC_DEFAULT.replace(":21:108:", ":20:108:"),
                   BASIC_DEFAULT.replace(":21:108:", ":21:109:"),
                   BASIC_DEFAULT.replace(":21:108:", ":021:108:"),
                   BASIC_DEFAULT[:-1] + "0", BASIC_DEFAULT[:-1] + "9", BASIC_DEFAULT[:-1] + "02",
                   BASIC_DEFAULT.replace(":1:1:1:", ":true:1:1:"),
                   DETTATO_DEFAULT.replace("pinned-config", "default"), DETTATO_DEFAULT + ":extra",
                   DETTATO_DEFAULT[:-1] + "0", DETTATO_DEFAULT[:-1] + "9"]
        for part, values in ((2, (0., .049, .951, math.inf, -math.inf, math.nan)),
                             (3, (.001, 1., math.nan)), (4, (19.9, 1000.1, math.inf))):
            for value in values:
                fields = BASIC_DEFAULT.split(":")
                fields[part] = struct.pack(">d", value).hex()
                invalid.append(":".join(fields))
        for value in invalid:
            with self.subTest(value=value), self.assertRaises(ValueError):
                parse_options(value)

    def test_exact_whole_source_and_options_change_job_approval(self):
        buffer = io.BytesIO()
        with wave.open(buffer, "wb") as out:
            out.setnchannels(1); out.setsampwidth(2); out.setframerate(22050)
            out.writeframes(b"\0\0" * 2205)
        audio = buffer.getvalue()
        one, plan, job = whole(audio, BASIC_DEFAULT)
        two, changed_plan, changed_job = whole(audio, BASIC_CUSTOM)
        self.assertNotEqual(one, two)
        self.assertNotEqual(plan, changed_plan)
        self.assertNotEqual(job, changed_job)
        self.assertIn(f"source.sha256={digest(audio)}\n".encode(), job)
        self.assertIn(f"options={BASIC_DEFAULT}\n".encode(), job)
        self.assertTrue(plan.endswith(f"plan.sha256={digest(plan.rsplit(b'plan.sha256=', 1)[0])}\n".encode()))
        self.assertIn(b"phase=started\n", marker(digest(job), 1, "started"))
        self.assertIn(b"status=cancelled\n", outcome(digest(job), 1))

    def test_real_option_geometry_contract_refuses_missing_clipped_or_foreign_controls(self):
        original = options_fixture()
        options_contract(original, parse_options(BASIC_DEFAULT))
        mutations = [lambda r: r.update(visible=False), lambda r: r.update(owner_hwnd=0),
            lambda r: r.update(child_ids=r["child_ids"][:-1]),
            lambda r: r["geometry"].update(labels_fitted=16),
            lambda r: r["controls"]["1001"].update(pid=666),
            lambda r: r["controls"]["1001"].update(text="0.65"),
            lambda r: r["controls"]["1002"].update(enabled=False),
            lambda r: r["controls"]["1012"].update(checked=0),
            lambda r: r["controls"]["1012"].update(checked=True),
            lambda r: r["controls"]["1100"].update(rect=[699, 0, 750, 20]),
            lambda r: r["controls"]["1002"].update(rect=r["controls"]["1001"]["rect"])]
        for mutate in mutations:
            changed = copy.deepcopy(original); mutate(changed)
            with self.assertRaises((ValueError, AssertionError)):
                options_contract(changed, parse_options(BASIC_DEFAULT))

    def test_native_44100_source_clock_is_distinct_from_model_sample_clock(self):
        from recognition_studio_receipt import explicit_job
        buffer = io.BytesIO()
        with wave.open(buffer, "wb") as out:
            out.setnchannels(1); out.setsampwidth(2); out.setframerate(P06_SOURCE_RATE)
            out.writeframes(b"\0\0" * P06_SOURCE_FRAMES)
        audio = buffer.getvalue()
        ident, plan, job = whole(audio, BASIC_DEFAULT)
        expected, expected_id = explicit_job(digest(audio))
        self.assertEqual(len(audio), P06_INPUT_BYTES)
        self.assertEqual((ident, job), (expected_id, expected))
        self.assertIn(f"samples={P06_MODEL_SAMPLES}\n".encode(), plan)
        self.assertIn(f"source.frames={P06_SOURCE_FRAMES}\n".encode(), plan)
        self.assertIn(b"source.rate=44100\n", plan)
        self.assertNotIn(f"samples={P06_SOURCE_FRAMES}\n".encode(), plan)

    def test_ready_actions_require_actual_worker_and_independent_preview_transport(self):
        original = rows_fixture()
        args = (dict(pid=42, hwnd=41), dict(pid=45), "a" * 32, "b" * 32, 43)
        snapshots_contract(original, *args)
        mutations = [lambda r: r[4].update(child_alive=False), lambda r: r[4].update(owned_worker=0),
            lambda r: r[4].update(owned_worker=True), lambda r: r[4].update(child_pid=999),
            lambda r: r[4]["panel"].update(hwnd=999), lambda r: r[4]["panel"].update(pid=999),
            lambda r: r[4]["panel"]["enabled"].update({"114": False}),
            lambda r: r[5]["panel"]["enabled"].update({"116": False}),
            lambda r: r[6]["panel"]["enabled"].update({"129": False}),
            lambda r: r[10]["panel"]["enabled"].update({"124": False}),
            lambda r: r[6].update(audition_phase=4), lambda r: r[6].update(audition_frame=0),
            lambda r: r[7].update(audition_phase=2), lambda r: r[8].update(audition_frame=1),
            lambda r: r[9].update(audition_frame=100), lambda r: r[1]["panel"]["enabled"].update({"110": True}),
            lambda r: r[10]["main"].update(source_sha256="0" * 64),
            lambda r: r[10]["main"].update(installed=2), lambda r: r[10]["main"].update(playback_frame=1),
            lambda r: r[10]["main"].update(audition=1), lambda r: r[11].update(child_alive=True),
            lambda r: r.reverse()]
        for mutate in mutations:
            changed = copy.deepcopy(original); mutate(changed)
            with self.assertRaises((ValueError, AssertionError)):
                snapshots_contract(changed, *args)

    def test_bounded_snapshots_refuse_links_paths_duplicate_members_and_non_zip(self):
        def archive(names):
            buf = io.BytesIO()
            with zipfile.ZipFile(buf, "w") as out:
                for name, mode in names:
                    item = zipfile.ZipInfo(name)
                    item.create_system = 3; item.external_attr = mode << 16
                    out.writestr(item, b"test")
            return buf.getvalue()
        regular = stat.S_IFREG | 0o600
        self.assertEqual(read_zip(archive([("jobs/abc/job.manifest", regular)])), {"jobs/abc/job.manifest": b"test"})
        bad = [[("../outside", regular)], [("/outside", regular)], [("drive:path", regular)],
               [("jobs/a", regular), ("jobs/A", regular)], [("link", stat.S_IFLNK | 0o777)],
               [("a\\b", regular)], [("a/./b", regular)]]
        for names in bad:
            with self.assertRaises((ValueError, AssertionError)):
                read_zip(archive(names))
        with self.assertRaises(zipfile.BadZipFile):
            read_zip(b"not-a-zip")


if __name__ == "__main__":
    unittest.main()
