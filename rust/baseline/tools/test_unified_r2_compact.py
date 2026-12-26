"""Synthetic refusal controls for the reader, never native execution evidence."""
import copy
from hashlib import sha256
import json
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest

from browser_receipt import png_bytes
from playback_repeat_receipt import library_files
import unified_r2_compact_receipt as reader


COMMIT = "1" * 40


def fixture(root):
    portable = SimpleNamespace(sha256="2" * 64, files={"Pianino_Studio.exe": b"synthetic-reader-fixture"})
    owner = dict(schema="pianino.compact-uia.owner-barriers.v1", pid=42, hwnd=420,
                 selected_song=1, loaded_song=2, client=reader.READY, client_exit=0, commands=[])
    responses = [reader.READY]

    def add(label, op, ident=None, result=None, **kwargs):
        request = dict(op=op, **kwargs)
        if ident is not None:
            request["id"] = ident
        response = (dict(ok=False, error="SyntheticRefusal", hresult=-1) if label in reader.ERRORS
                    else dict(ok=True, result=result or {}))
        owner["commands"].append(dict(ordinal=len(responses), label=label, request=request))
        responses.append(response)
        return len(responses) - 1

    add("bind", "bind", pid=42, hwnd=420,
        result=dict(process_id=42, native_window_handle=420, automation_id="pianino.studio"))
    add("hidden transport", "retained-invoke")
    add("bad search", "set-value")
    add("retired search", "retained")
    add("filter deferred switch", "set-value", "studio.compact.editor.value", text="A")
    add("apply switch filter", "invoke", "studio.compact.editor.accept")
    observation = dict(schema="pianino.compact-library.filtered-deferred-open.v1",
                       filter_query="A", target_id=1, original_loaded_id=2)
    for index, name in enumerate(reader.STAGES):
        if index == 1:
            add("open filtered A while B paused", "invoke", "studio.compact.open")
        if index == 4:
            add("restore B after filtered switch", "invoke", "studio.compact.song.2")
            add("restore selected A after filtered switch", "select", "studio.compact.song.1")
        query = "A" if index < 3 else ""
        help_text = "Фильтр по названию: A" if query else ""
        ordinal = add("read " + name, "node", "studio.compact", result=dict(
            process_id=42, automation_id="studio.compact", help=help_text, offscreen=False, bounds_empty=False))
        observation[name] = dict(row_count=1 if index < 3 else 2,
            row_ids=[1] if index < 3 else [1, 2], selected_id=1,
            loaded_id=2 if index in (0, 1, 4) else 1, pending_or_import=0,
            player_phase=3 if index == 0 else 4 if index == 1 else 0,
            load_active=int(index == 1), decode_waiting=int(index == 1), load_cancellations=0,
            editor_kind=0, menu_open=0, command=ordinal, filter_query=query, filter_help=help_text)
    add("client_quit", "quit")
    (root / "compact-uia").mkdir()
    report = dict(schema=reader.SCHEMA, scope="compact-library-only", passed=True, clean_exits=1,
                  commit=COMMIT, portable_sha256=portable.sha256,
                  exe_sha256=sha256(portable.files["Pianino_Studio.exe"]).hexdigest(),
                  physical_audio=False, physical_sound=False, physical_game=False, physical_input=False,
                  fixture_clocked_output=True, full_tz_accepted=False, production_acceptance=False, forced_completion=False,
                  compact_uia=owner, filtered_deferred_open=observation, files=[], captures=[])
    raw = library_files()["music.pnlib"]
    for name in ("compact-before.pnlib", "compact-after.pnlib"):
        (root / name).write_bytes(raw)
        report["files"].append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))
    observation.update(library_before_sha256=sha256(raw).hexdigest(), library_after_sha256=sha256(raw).hexdigest())
    mode = bytearray(220)
    struct.pack_into("<HH", mode, 68, 220, 0)
    struct.pack_into("<5I", mode, 168, 32, 1920, 1080, 0, 60)
    mode = dict(public_bytes_hex=mode.hex(), width=1920, height=1080, bpp=32,
                frequency=60, display_flags=0, orientation=0, fixed_output=0, position=[0, 0])
    prepared = dict(schema="pianino-r2-display-v1", supported=True, changed=False, reason="existing_work_area",
        modes=[], test_results=[], dpi=96, client=[1464, 680], window_outer=[0, 0, 1480, 719],
        work_area=[0, 0, 1920, 1040], actual_mode=mode, selected_mode=None,
        original=dict(window=dict(pid=42, hwnd=420, client=[880, 520]), mode=mode))
    restored = dict(ok=True, errors=[], display_matches_original=True, window_restored=True, actual_mode=mode)
    report["compact_display"] = dict(prepared=prepared, restored=restored)
    width, height = prepared["client"]
    pixels = bytes((value % 256 for value in range(width * height * 3)))
    png = png_bytes(width, height, pixels)
    for name in reader.CAPTURES:
        (root / name).write_bytes(png)
        report["captures"].append(dict(file=name, width=width, height=height, dpi=96,
            sha256=sha256(png).hexdigest(), capture="WM_PRINTCLIENT/owned destination; exact submitted bytes"))
    return report, portable, responses


def persist(root, report, responses):
    lines = [(json.dumps(row, ensure_ascii=False) + "\n").encode() for row in responses]
    for command, line in zip(report["compact_uia"]["commands"], lines[1:]):
        command.update(response_bytes=len(line), response_sha256=sha256(line).hexdigest())
    raw = b"".join(lines)
    (root / "compact-uia/accessibility-client-transcript.jsonl").write_bytes(raw)
    report["compact_uia"]["transcript"] = dict(file="accessibility-client-transcript.jsonl",
        bytes=len(raw), sha256=sha256(raw).hexdigest())
    (root / "check.json").write_text(json.dumps(report, ensure_ascii=False), encoding="utf-8")


class CompactReadbackRefusals(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.report, self.portable, self.responses = fixture(self.root)

    def check(self, report=None, responses=None):
        persist(self.root, report if report is not None else self.report,
                responses if responses is not None else self.responses)
        return reader.verify(self.root, self.portable, COMMIT)

    def test_complete_synthetic_fixture_is_reader_only(self):
        result = self.check()
        self.assertTrue(result["passed"])
        self.assertEqual(result["scope"], "compact-library-only")
        self.assertFalse(result["physical_input"])
        self.assertFalse(result["full_tz_accepted"])

    def test_source_distribution_and_clean_exit_are_mandatory(self):
        for field, value in (("commit", "3" * 40), ("portable_sha256", None), ("exe_sha256", "4" * 64),
                             ("passed", False), ("scope", "manual-feedback"), ("clean_exits", True),
                             ("clean_exits", 0), ("physical_audio", True), ("physical_sound", True),
                             ("fixture_clocked_output", False), ("full_tz_accepted", True)):
            invalid = copy.deepcopy(self.report)
            invalid[field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                self.check(invalid)

    def test_reproduced_filter_reset_and_wrong_open_states_are_refused(self):
        for stage, field, value in (("during_decode", "row_ids", [1, 2]), ("after_open", "filter_query", ""),
            ("before_open", "player_phase", 0), ("during_decode", "load_active", 0),
            ("during_decode", "decode_waiting", 0), ("during_decode", "player_phase", 2),
            ("after_open", "selected_id", 2), ("after_open", "loaded_id", 2),
            ("after_open", "load_cancellations", 1), ("restored", "pending_or_import", 1),
            ("after_explicit_filter_clear", "row_count", 1)):
            invalid = copy.deepcopy(self.report)
            invalid["filtered_deferred_open"][stage][field] = value
            with self.subTest(stage=stage, field=field), self.assertRaises(ValueError):
                self.check(invalid)

    def test_actual_help_reply_is_required_not_the_reported_constant(self):
        for field, value in (("help", ""), ("process_id", 7), ("automation_id", "studio.play"), ("offscreen", True)):
            responses = copy.deepcopy(self.responses)
            ordinal = self.report["filtered_deferred_open"]["after_open"]["command"]
            responses[ordinal]["result"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.check(responses=responses)

    def test_commands_cannot_be_reused_reordered_or_substituted(self):
        for stage, value in (("during_decode", 7), ("after_open", 8), ("restored", 256)):
            invalid = copy.deepcopy(self.report)
            invalid["filtered_deferred_open"][stage]["command"] = value
            with self.subTest(stage=stage), self.assertRaises(ValueError):
                self.check(invalid)
        invalid = copy.deepcopy(self.report)
        next(row for row in invalid["compact_uia"]["commands"]
             if row["label"] == "open filtered A while B paused")["request"]["id"] = "studio.play"
        with self.assertRaises(ValueError):
            self.check(invalid)

    def test_missing_client_quit_and_unexpected_success_cannot_pass(self):
        invalid = copy.deepcopy(self.report)
        invalid["compact_uia"]["client_exit"] = 1
        with self.assertRaises(ValueError):
            self.check(invalid)
        responses = copy.deepcopy(self.responses)
        responses[2] = dict(ok=True)
        with self.assertRaises(ValueError):
            self.check(responses=responses)
        invalid = copy.deepcopy(self.report)
        invalid["compact_uia"]["commands"][-1]["request"]["op"] = "node"
        with self.assertRaises(ValueError):
            self.check(invalid)

    def test_transcript_byte_mutation_is_refused(self):
        self.check()
        path = self.root / "compact-uia/accessibility-client-transcript.jsonl"
        path.write_bytes(path.read_bytes() + b"\n")
        with self.assertRaises(ValueError):
            reader.verify(self.root, self.portable, COMMIT)

    def test_saved_library_must_match_actual_retained_bytes(self):
        self.check()
        path = self.root / "compact-after.pnlib"
        path.write_bytes(path.read_bytes() + b"changed")
        with self.assertRaises(ValueError):
            reader.verify(self.root, self.portable, COMMIT)
        invalid = copy.deepcopy(self.report)
        invalid["filtered_deferred_open"]["library_before_sha256"] = "a" * 64
        invalid["filtered_deferred_open"]["library_after_sha256"] = "a" * 64
        with self.assertRaises(ValueError):
            self.check(invalid)

    def test_correct_checksum_cannot_substitute_a_different_fixture_library(self):
        raw = b"PNMUSICnot-a-library"
        raw += sha256(raw).digest()
        for row in self.report["files"]:
            (self.root / row["file"]).write_bytes(raw)
            row.update(bytes=len(raw), sha256=sha256(raw).hexdigest())
        self.report["filtered_deferred_open"].update(
            library_before_sha256=sha256(raw).hexdigest(), library_after_sha256=sha256(raw).hexdigest())
        with self.assertRaisesRegex(ValueError, "saved bytes"):
            self.check()

    def test_display_must_be_supported_owned_and_restored(self):
        for section, field, value in (("prepared", "supported", False), ("prepared", "dpi", 120),
                                     ("prepared", "window_outer", [-1, 0, 1480, 719]),
                                     ("restored", "ok", False), ("restored", "window_restored", False),
                                     ("restored", "display_matches_original", False)):
            invalid = copy.deepcopy(self.report)
            invalid["compact_display"][section][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.check(invalid)

    def test_historical_display_default_still_requires_1280_client(self):
        display = self.report["compact_display"]
        evidence = dict(wide_learning=display["prepared"], wide_learning_restore=display["restored"])
        with self.assertRaises(ValueError):
            reader.wide_scope(evidence, self.report["compact_uia"])
        evidence["wide_learning"]["original"]["window"]["client"] = [1280, 720]
        self.assertTrue(reader.wide_scope(evidence, self.report["compact_uia"]))

    def test_original_png_bytes_geometry_and_marker_are_required(self):
        for field, value in (("sha256", "a" * 64), ("width", 880), ("capture", "synthetic")):
            invalid = copy.deepcopy(self.report)
            invalid["captures"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.check(invalid)
        self.check()
        path = self.root / reader.CAPTURES[0]
        path.write_bytes(path.read_bytes()[:-1])
        with self.assertRaises(ValueError):
            reader.verify(self.root, self.portable, COMMIT)


if __name__ == "__main__":
    unittest.main()
