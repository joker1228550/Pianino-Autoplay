"""Small deterministic reader controls, not fabricated native acceptance."""
import copy
import io
import math
import stat
import struct
import unittest
import wave
import zipfile
from unittest.mock import patch

from recognition_options_receipt import (BASIC_CUSTOM, BASIC_DEFAULT, DETTATO_DEFAULT,
    P06_INPUT_BYTES, P06_MODEL_SAMPLES, P06_SOURCE_FRAMES, P06_SOURCE_RATE, parse_options)
from recognition_options_native_receipt import (
    BUTTONS, CLASS, OPTION_IDS, OPTIONS_CAPTION, OPTIONS_CLASS, PANEL_IDS, RESULT, STEPS,
    digest, marker, options_accessibility, options_contract, outcome, read_zip, snapshots_contract, whole,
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
                child_ids=list(OPTION_IDS), controls=controls, client_origin=[100, 100],
                geometry=dict(client=[700, 492], layout_dpi=96, controls=23, fonts_checked=23,
                              labels_fitted=17, overlaps=0))


def accessibility_fixture():
    """Win32 UIA layout from the retained native run, with test-only handles."""
    native = options_fixture()
    def value(ident, hwnd, name, kind, klass, interactive, bounds, patterns):
        return dict(automation_id=ident, native_window_handle=hwnd, name=name, control_type=kind,
                    class_name=klass, framework="Win32", process_id=native["pid"], parent="",
                    enabled=True, focused=False, focusable=interactive, control=True, content=interactive,
                    offscreen=False, bounds_empty=False, bounds=bounds, runtime_id=[42, hwnd], patterns=patterns)
    bound = value("", native["hwnd"], OPTIONS_CAPTION, 50032, OPTIONS_CLASS, True,
                  [92, 69, 716, 531], [10009, 10016])
    edits = {1001: 210, 1002: 211, 1003: 212, 1004: 214, 1005: 215, 1006: 213}
    rows = []
    for ident in OPTION_IDS:
        control = native["controls"][str(ident)]
        left, top, right, bottom = control["rect"]
        row = value(str(ident), control["hwnd"], control["text"], 50020, "Static", False,
                    [100 + left, 100 + top, right - left, bottom - top], [])
        if ident in edits:
            row.update(name=native["controls"][str(edits[ident])]["text"], control_type=50004,
                       class_name="Edit", focusable=True, content=True, patterns=[10002, 10014],
                       value=control["text"], value_readonly=False,
                       document_text=control["text"], document_readonly=False, document_complete=True)
        elif ident in (1010, 1011, 1012):
            row.update(control_type=50002, class_name="Button", focusable=True, content=True,
                       patterns=[10015], toggle=control["checked"])
        elif ident in (1020, 1021, 1022):
            row.update(control_type=50000, class_name="Button", focusable=True, content=True, patterns=[10000])
        rows.append(row)
    return bound, dict(process_id=native["pid"], nodes=rows, focused=""), native


def accessible_node(snapshot, ident):
    return next(value for value in snapshot["nodes"] if value["automation_id"] == str(ident))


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
    def test_native_settings_accessibility_uses_its_bound_window_not_the_canvas_root(self):
        bound, snapshot, native = accessibility_fixture()
        self.assertEqual(set(options_accessibility(bound, snapshot, native)), set(map(str, OPTION_IDS)))
        self.assertEqual(bound["automation_id"], "")
        self.assertNotIn("pianino.studio", [row["automation_id"] for row in snapshot["nodes"]])
        # Runtime IDs are opaque. HWND ownership is read from its own property;
        # a large unsigned native handle is preserved without a signed cast.
        bound["runtime_id"] = [7, 123, 456]
        bound["native_window_handle"] = native["hwnd"] = 0xF0000001
        options_accessibility(bound, snapshot, native)

    def test_native_accessibility_refuses_foreign_stale_missing_or_retyped_window(self):
        mutations = (
            ("foreign-pid", lambda b, s, n: b.update(process_id=999)),
            ("foreign-hwnd", lambda b, s, n: b.update(native_window_handle=999)),
            ("missing-hwnd", lambda b, s, n: b.pop("native_window_handle")),
            ("different-class", lambda b, s, n: b.update(class_name=CLASS)),
            ("invalid-class", lambda b, s, n: b.update(class_name=None)),
            ("stale-name", lambda b, s, n: b.update(name="Closed settings")),
            ("canvas-root", lambda b, s, n: b.update(automation_id="pianino.studio")),
            ("canvas-role", lambda b, s, n: b.update(control_type=50033)),
            ("wrong-framework", lambda b, s, n: b.update(framework="WPF")),
            ("hidden-root", lambda b, s, n: b.update(offscreen=True)),
            ("disabled-root", lambda b, s, n: b.update(enabled=False)),
            ("duplicate-runtime", lambda b, s, n: b.update(runtime_id=s["nodes"][0]["runtime_id"])),
            ("absent-window-pattern", lambda b, s, n: b.update(patterns=[10016])),
            ("missing-origin", lambda b, s, n: n.pop("client_origin")),
            ("client-outside-window", lambda b, s, n: b.update(bounds=[92, 69, 400, 531])),
            ("nonfinite-window", lambda b, s, n: b.update(bounds=[math.nan, 69, 716, 531])),
        )
        for label, mutate in mutations:
            bound, snapshot, native = accessibility_fixture()
            mutate(bound, snapshot, native)
            with self.subTest(label=label), self.assertRaises(ValueError):
                options_accessibility(bound, snapshot, native)

    def test_native_accessibility_refuses_foreign_controls_patterns_values_and_geometry(self):
        mutations = (
            ("foreign-tree-pid", lambda s: s.update(process_id=999)),
            ("missing-child", lambda s: s["nodes"].pop()),
            ("extra-child", lambda s: s["nodes"].append(copy.deepcopy(s["nodes"][0]))),
            ("duplicate-control-id", lambda s: s["nodes"][1].update(automation_id=s["nodes"][0]["automation_id"])),
            ("foreign-child-pid", lambda s: accessible_node(s, 1001).update(process_id=999)),
            ("foreign-child-hwnd", lambda s: accessible_node(s, 1001).update(native_window_handle=999)),
            ("duplicate-child-hwnd", lambda s: accessible_node(s, 1001).update(native_window_handle=accessible_node(s, 1002)["native_window_handle"])),
            ("duplicate-runtime", lambda s: accessible_node(s, 1001).update(runtime_id=accessible_node(s, 1002)["runtime_id"])),
            ("orphan-parent", lambda s: accessible_node(s, 1001).update(parent="foreign")),
            ("wrong-edit-class", lambda s: accessible_node(s, 1001).update(class_name="Static")),
            ("wrong-edit-role", lambda s: accessible_node(s, 1001).update(control_type=50020)),
            ("missing-value-pattern", lambda s: accessible_node(s, 1001).update(patterns=[10014])),
            ("readonly-value", lambda s: accessible_node(s, 1001).update(value_readonly=True)),
            ("different-value", lambda s: accessible_node(s, 1001).update(value="0.65")),
            ("different-document", lambda s: accessible_node(s, 1001).update(document_text="0.65")),
            ("missing-toggle-pattern", lambda s: accessible_node(s, 1010).update(patterns=[])),
            ("changed-toggle", lambda s: accessible_node(s, 1010).update(toggle=0)),
            ("boolean-toggle", lambda s: accessible_node(s, 1010).update(toggle=True)),
            ("missing-invoke-pattern", lambda s: accessible_node(s, 1020).update(patterns=[])),
            ("changed-label", lambda s: accessible_node(s, 1020).update(name="Other")),
            ("changed-geometry", lambda s: accessible_node(s, 1001).update(bounds=[100, 100, 10, 10])),
            ("wrong-content-state", lambda s: accessible_node(s, 1001).update(content=False)),
            ("focus-escaped", lambda s: s.update(focused="foreign-window")),
        )
        for label, mutate in mutations:
            bound, snapshot, native = accessibility_fixture()
            mutate(snapshot)
            with self.subTest(label=label), self.assertRaises(ValueError):
                options_accessibility(bound, snapshot, native)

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
        def archive(names, creator):
            buf = io.BytesIO()
            with zipfile.ZipFile(buf, "w") as out:
                for name, mode in names:
                    item = zipfile.ZipInfo("member")
                    # Encode the exact hostile spelling on every host. Passing
                    # it to ZipInfo(name) would repair backslashes on Windows.
                    item.filename = item.orig_filename = name
                    item.create_system = creator; item.external_attr = mode << 16
                    out.writestr(item, b"test")
            raw = buf.getvalue()
            with zipfile.ZipFile(io.BytesIO(raw)) as saved:
                self.assertEqual([item.orig_filename for item in saved.infolist()],
                                 [name for name, _ in names])
            return raw
        regular = stat.S_IFREG | 0o600
        bad = [[("../outside", regular)], [("/outside", regular)], [("drive:path", regular)],
               [("jobs/a", regular), ("jobs/A", regular)], [("link", stat.S_IFLNK | 0o777)],
               [("a\\b", regular)], [("a/./b", regular)], [("a\0hidden", regular)]]
        # Exercise the standard library's actual Windows/POSIX normalization
        # even when this memory-only test runs on the other platform.
        for separator, alternate in (("/", None), ("\\", "/")):
            for creator in (0, 3):
                with self.subTest(separator=separator, creator=creator), \
                        patch.multiple(zipfile.os, sep=separator, altsep=alternate):
                    self.assertEqual(read_zip(archive([("jobs/abc/job.manifest", regular)], creator)),
                                     {"jobs/abc/job.manifest": b"test"})
                    for names in bad:
                        with self.subTest(names=names):
                            raw = archive(names, creator)
                            with self.assertRaises((ValueError, AssertionError)):
                                read_zip(raw)
        with self.assertRaises(zipfile.BadZipFile):
            read_zip(b"not-a-zip")


if __name__ == "__main__":
    unittest.main()
