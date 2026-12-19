#!/usr/bin/env python3
"""Synthetic rejection controls for the independent reader, never native proof."""
from copy import deepcopy
import ast
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile
import unittest

import catalog_transfer_receipt as r


def signed(raw):
    return raw + sha256(raw).digest()


def single(kind, source):
    name = b"source.autoplay"
    return signed(b"PNPROJ01" + kind + struct.pack("<4I", 1, len(name), len(source), 0)
                  + sha256(source).digest() + name + source)


def rule_bytes(stage="after", mutate=None):
    rules = r.expected_rules(stage)
    if mutate:
        mutate(rules)
    out = bytearray(b"LRT1" + struct.pack("<5I", rules["normal"], rules["fast"], rules["hold"],
                                       len(rules["pauses"]), len(rules["mappings"])))
    for row in rules["pauses"]:
        out += struct.pack("<HIB", *row)
    for row in rules["mappings"]:
        out += struct.pack("<HH", *row)
    return bytes(out)


def vlq(value):
    out = [value & 127]
    while value >> 7:
        value >>= 7
        out.append(128 | (value & 127))
    return bytes(reversed(out))


def active(duration=1055000, second_start=555000, first_pitch=57, second_pitch=76):
    body = bytearray(b"\0\xff\x51\x03\x07\xa1\x20\0\xff\x7f\x0f\x7dPNTR01" + b"\0\x01" * 4)
    cursor = 0
    for pitch, start in ((first_pitch, 0), (second_pitch, second_start)):
        tick = start // 20
        body += vlq(tick - cursor) + bytes((144, pitch, 90))
        body += vlq(1250) + bytes((128, pitch, 0))
        cursor = tick + 1250
    body += vlq(duration // 20 - cursor) + b"\xff\x2f\0"
    midi = b"MThd\0\0\0\x06\0\0\0\x01\x61\xa8MTrk" + struct.pack(">I", len(body)) + body
    return single(b"MIDI", midi)


def project(text=r.UNTIMED_TEXT, stage="after", music=b"", rules=None, caret=None, original=r.SOURCE):
    text = text.encode()
    source = single(b"NOTE", original)
    rules = rule_bytes(stage) if rules is None else rules
    caret = len(text) if caret is None else caret
    return signed(b"PNPROJ07LTXT" + struct.pack("<4I", 1, len(source), len(music), len(text))
                  + sha256(original).digest() + struct.pack("<4I", caret, caret, 0, len(rules))
                  + source + music + text + rules)


def files():
    out = {"source.autoplay": r.SOURCE, "source-after.autoplay": r.SOURCE, "search.json": r.SEARCH,
           "timed.html": r.TIMED_HTML, "untimed.html": r.UNTIMED_HTML,
           "profile-before.v1": r.PROFILE, "profile-after.v1": r.PROFILE}
    for name, text, stage in (
        ("before", r.TEXT, "before"), ("cancel", r.TEXT, "before"),
        ("replace", r.TIMED_TEXT, "after"), ("undo", r.TEXT, "before"), ("redo", r.TIMED_TEXT, "after"),
        ("append", r.TEXT + r.TIMED_TEXT, "before"), ("untimed", r.UNTIMED_TEXT, "after"),
        ("stale-refused", r.UNTIMED_TEXT, "stale"),
    ):
        out[name + ".pianino"] = project(text, stage)
    out["applied.pianino"] = project(music=active())
    out["invalid.pianino"] = project(r.UNTIMED_TEXT + "[", music=active())
    return out


def save_files(root, data):
    rows = []
    for name in r.FILES:
        raw = data[name]
        (root / name).write_bytes(raw)
        rows.append(dict(file=name, bytes=len(raw), sha256=sha256(raw).hexdigest()))
    return rows


def decoded():
    return {name: r.decode_project(raw) for name, raw in files().items() if name.endswith(".pianino")}


def owners():
    return {label: dict(label=label, pid=1000 + i, hwnd=2000 + i) for i, label in enumerate(r.PROCESS_LABELS)}


def states():
    rows, processes = {}, owners()
    active_digest = sha256(r.single_project(active())[1]).hexdigest()
    for index, step in enumerate(r.STEPS):
        expected, pauses = r.expected_editor(step)
        values = {str(k): -1 for k in r.PRACTICE}
        values.update({str(k): v for k, v in expected.items()})
        process = ("midi" if step.startswith("midi_") else "invalid_restart" if step == "invalid_restart"
                   else "valid_restart" if step in ("valid_restart", "invalid_saved") else "ordinary")
        row = dict(step=step, ms=index * 100, process=process, pid=processes[process]["pid"], hwnd=processes[process]["hwnd"],
                   values=values, pauses=deepcopy(pauses), source_sha256=sha256(r.SOURCE).hexdigest(),
                   transfer_hwnds=[3000] if step in r.PREVIEWS else [],
                   profile_sha256=sha256(r.PROFILE).hexdigest(), panel=None, owner_enabled=True,
                   project_sha256=("a" * 64 if process == "midi" else active_digest if index >= r.STEPS.index("music_applied")
                                   else sha256(r.SOURCE).hexdigest()),
                   catalog={str(k): 0 if k == 0 else -1 for k in r.CATALOG_KEYS}, prepared_sha256=None)
        source = r.catalog_source(step)
        if source:
            html = r.TIMED_HTML if source == "timed" else r.UNTIMED_HTML
            row["catalog"].update({str(k): v for k, v in {0: 1, 1: 1, 2: 2, 3: 0, 4: 0, 6: 6, 11: 7,
                12: int(source == "untimed"), 20: 1, 21: 0, 22: 1, 23: 0,
                24: 3 if source == "timed" else 2, 26: -1, 29: 0, 32: -1, 37: 0,
                38: len(html), 78: 2, 79: 2, 82: 2750 if source == "timed" else 550, 86: 1,
                87: int(process != "midi")}.items()})
            row["prepared_sha256"] = sha256(html).hexdigest()
        if step in r.PREVIEWS:
            pvalues, table = r.expected_panel(step)
            pvalues.update({13: 1, 14: -1 if step in ("stale_rules", "stale_refused") else 1})
            source = r.PREVIEWS[step][4]
            html = r.TIMED_HTML if source == "timed" else r.UNTIMED_HTML
            mode, text, _, _, _ = r.PREVIEWS[step]
            labels = {str(k): "native" for k in r.PANEL_LABELS}
            labels.update({"1301": "Заменить текст", "1302": "Добавить к тексту", "1303": text.replace("\n", "\r\n"),
                           "1304": "Удержание 25 мс и подстановки (0); ручная пауза сохранена; существующей партии; нет рекомендации времени",
                           "1305": "Перенести в черновик", "1306": "Отмена", "1307": "редактор изменился",
                           "1308": r.TIMED_URL if source == "timed" else r.UNTIMED_URL})
            row["panel"] = dict(values={str(k): v for k, v in pvalues.items()}, pauses=deepcopy(table), hwnd=3000,
                pid=row["pid"], owner_hwnd=row["hwnd"], **{"class": r.PANEL_CLASS}, caption=r.PANEL_CAPTION,
                client=[720, 620], dpi=96, visible=True, owner_enabled=True, client_origin=[20, 20], labels=labels,
                child_pids={str(k): row["pid"] for k in r.PANEL_LABELS}, child_hwnds={str(k): 5000 + k for k in r.PANEL_LABELS},
                bounds={str(k): deepcopy(v) for k, v in r.PANEL_BOUNDS.items()}, enabled={str(k): True for k in r.PANEL_LABELS},
                checks={"1301": int(mode == 0), "1302": int(mode == 1)}, captured_sha256=sha256(html).hexdigest(),
                live_sha256=None if step in ("stale_rules", "stale_refused") else sha256(html).hexdigest())
        rows[step] = row
    return rows


def transcript(root, rows, processes, timing):
    ready = dict(ready=True, apartment="MTA", api="System.Windows.Automation")
    lines = [(json.dumps(ready) + "\n").encode()]
    commands = []
    for ordinal, (label, request) in enumerate(r.expected_actions(rows, processes, timing), 1):
        result = {}
        for step in r.PREVIEWS:
            if label in (step + "_text", step + "_apply"):
                ident = request["id"]
                x, y, w, h = r.PANEL_BOUNDS[int(ident)]
                result = dict(automation_id=ident, process_id=processes["ordinary"]["pid"], framework="Win32",
                              control_type=50030 if ident == "1303" else 50000, enabled=True,
                              patterns=[10004, 10014] if ident == "1303" else [10000], bounds=[20 + x, 20 + y, w, h],
                              runtime_id=[71, int(ident)], offscreen=False, bounds_empty=False)
                if ident == "1303":
                    result["name"] = "Текст после переноса · просмотр"
                else:
                    result["name"] = "Перенести в черновик"
                rows[step].setdefault("uia_commands", []).append(ordinal)
        if label in ("legacy_entry", "transfer_entry"):
            result = dict(automation_id=request["id"], process_id=processes["ordinary"]["pid"], enabled=True, patterns=[10000])
        if label in ("midi_source_tree", "midi_catalog_tree"):
            nodes = []
            identities = (("pianino.studio", "catalog.material.back", "catalog.material.preview")
                          if label == "midi_catalog_tree" else ("pianino.studio", "source.action.back"))
            for index, name in enumerate(identities):
                nodes.append(dict(automation_id=name, runtime_id=[42, index + 1], process_id=processes["midi"]["pid"],
                                  parent="" if index == 0 else "pianino.studio",
                                  name=name, control_type=50033 if index == 0 else 50000, enabled=True, focusable=True, focused=False,
                                  offscreen=False, control=True, content=True, bounds_empty=False,
                                  bounds=[20, 20, 80, 30], patterns=[10000]))
            result = dict(process_id=processes["midi"]["pid"], nodes=nodes, focused="pianino.studio")
        raw = (json.dumps(dict(ok=True, result=result)) + "\n").encode()
        lines.append(raw)
        commands.append(dict(ordinal=ordinal, label=label, request=request, response_bytes=len(raw),
                             response_sha256=sha256(raw).hexdigest()))
    raw = b"".join(lines)
    (root / "uia.jsonl").write_bytes(raw)
    native = [dict(row, result=1 if row["label"] == "midi_transfer_refused" else 0)
              for row in r.expected_native_actions(processes)]
    report = dict(client=ready, client_exit=0, commands=commands, native_actions=native,
                  transcript=dict(file="uia.jsonl", bytes=len(raw), sha256=sha256(raw).hexdigest()))
    return report, lines


class ReaderControls(unittest.TestCase):
    def verify_fixture(self, data):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            return r.verify_files(root, save_files(root, data))

    def reject_files(self, mutate):
        data = files(); mutate(data)
        with self.assertRaises((ValueError, AssertionError, UnicodeError)):
            self.verify_fixture(data)

    def reject_state(self, mutate):
        rows = states(); mutate(rows)
        with self.assertRaises((ValueError, AssertionError)):
            r.verify_states(rows, decoded(), "a" * 64)

    def test_complete_independent_binary_control(self):
        projects = self.verify_fixture(files())
        self.assertEqual(len(projects), 10)
        self.assertEqual(r.performance(projects["applied.pianino"]["active"]),
                         dict(duration_us=1055000, notes=[(57, 0, 25000), (76, 555000, 580000)]))

    def test_consistent_observation_control(self):
        r.verify_states(states(), decoded(), "a" * 64)
        for step in r.PREVIEWS:
            r.panel_state(states()[step], owners()["ordinary"])

    def test_append_must_preserve_different_preexisting_timing(self):
        self.reject_files(lambda d: d.update({"append.pianino": project(r.TEXT + r.TIMED_TEXT)}))

    def test_manual_short_pause_cannot_be_overwritten(self):
        self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT,
            rules=rule_bytes(mutate=lambda x: x["pauses"][3].__setitem__(1, 375)))}))

    def test_manual_bit_cannot_be_cleared_with_same_milliseconds(self):
        self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT,
            rules=rule_bytes(mutate=lambda x: x["pauses"][3].__setitem__(2, 0)))}))

    def test_removed_extended_pause_must_be_recreated(self):
        self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT,
            rules=rule_bytes(mutate=lambda x: x["pauses"].pop(1)))}))

    def test_zero_automatic_long_pause_must_be_recommended(self):
        self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT,
            rules=rule_bytes(mutate=lambda x: x["pauses"][2].__setitem__(1, 0)))}))

    def test_unrelated_alias_and_space_are_preserved(self):
        for index in (0, 4):
            with self.subTest(index=index):
                self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT,
                    rules=rule_bytes(mutate=lambda x: x["pauses"][index].__setitem__(1, 123)))}))

    def test_absent_timing_cannot_apply_execution_defaults(self):
        for key, value in (("normal", 200), ("fast", 100)):
            with self.subTest(key=key):
                self.reject_files(lambda d: d.update({"untimed.pianino": project(
                    rules=rule_bytes(mutate=lambda x: x.__setitem__(key, value)))}))

    def test_undo_cannot_restore_text_without_rules(self):
        self.reject_files(lambda d: d.update({"undo.pianino": project(r.TEXT)}))

    def test_redo_cannot_restore_rules_without_text(self):
        self.reject_files(lambda d: d.update({"redo.pianino": project(r.TEXT)}))

    def test_cancel_preserves_exact_saved_bytes_including_view(self):
        self.reject_files(lambda d: d.update({"cancel.pianino": project(r.TEXT, "before", caret=0)}))

    def test_preview_cannot_publish_active_music(self):
        self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT, music=active())}))

    def test_stale_refusal_preserves_intervening_rule_edit(self):
        self.reject_files(lambda d: d.update({"stale-refused.pianino": project()}))

    def test_stale_refusal_cannot_replace_text(self):
        self.reject_files(lambda d: d.update({"stale-refused.pianino": project(r.TIMED_TEXT, "stale")}))

    def test_invalid_draft_cannot_replace_last_good_even_with_valid_checksums(self):
        self.reject_files(lambda d: d.update({"invalid.pianino": project(r.UNTIMED_TEXT + "[", music=active(second_pitch=65))}))

    def test_same_wrong_performance_in_both_projects_is_still_rejected(self):
        def change(d):
            music = active(second_start=550000)
            d["applied.pianino"] = project(music=music)
            d["invalid.pianino"] = project(r.UNTIMED_TEXT + "[", music=music)
        self.reject_files(change)

    def test_original_cannot_be_swapped_and_all_envelopes_resigned(self):
        self.reject_files(lambda d: d.update({"replace.pianino": project(r.TIMED_TEXT, original=r.SOURCE + b"q")}))

    def test_source_html_and_profile_are_checked_as_bytes(self):
        for name in ("timed.html", "untimed.html", "search.json", "profile-after.v1", "source-after.autoplay"):
            with self.subTest(name=name):
                self.reject_files(lambda d: d.__setitem__(name, d[name] + b" "))

    def test_old_draft_envelope_cannot_claim_explicit_legacy_rules(self):
        raw = project()
        with self.assertRaises(ValueError):
            r.decode_project(signed(b"PNPROJ05" + raw[8:-32]))

    def test_rule_bounds_and_manual_tags_are_independently_validated(self):
        for offset, value in ((24, 0xd800), (24 + 6, 2)):
            raw = bytearray(rule_bytes())
            if value > 255:
                struct.pack_into("<H", raw, offset, value)
            else:
                raw[offset] = value
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                r.decode_project(project(rules=bytes(raw)))

    def test_declared_lengths_and_hashes_cannot_disagree(self):
        raw = bytearray(project())
        raw[24] ^= 1
        for candidate in (bytes(raw), signed(bytes(raw[:-32]))):
            with self.assertRaises(ValueError):
                r.decode_project(candidate)

    def test_ready_preview_must_not_be_pending(self):
        self.reject_state(lambda rows: rows["preview_replace"]["panel"]["values"].__setitem__("2", 1))

    def test_stale_identity_must_really_be_invalid(self):
        self.reject_state(lambda rows: rows["stale_refused"]["panel"]["values"].__setitem__("16", 1))

    def test_stale_preview_must_be_the_same_owned_window(self):
        self.reject_state(lambda rows: rows["stale_refused"]["panel"].__setitem__("hwnd", 3001))

    def test_native_no_metadata_flag_cannot_claim_defaults_were_suggested(self):
        self.reject_state(lambda rows: rows["preview_untimed"]["panel"]["values"].__setitem__("18", 1))

    def test_transfer_must_not_activate_music_before_explicit_apply(self):
        self.reject_state(lambda rows: rows["replaced"].__setitem__("project_sha256", "b" * 64))

    def test_prepared_card_must_be_exact_own_html(self):
        self.reject_state(lambda rows: rows["preview_replace"].__setitem__("prepared_sha256", "b" * 64))

    def test_restart_cannot_autoplay_main_or_private_audio(self):
        for key in (0, 43):
            with self.subTest(key=key):
                self.reject_state(lambda rows: rows["valid_restart"]["values"].__setitem__(str(key), 1))
        self.reject_state(lambda rows: rows["preview_replace"]["catalog"].__setitem__("26", 0))

    def test_midi_exclusion_is_verified_in_live_state(self):
        self.reject_state(lambda rows: rows["midi_ready"]["catalog"].__setitem__("87", 1))
        self.reject_state(lambda rows: rows["midi_refused"].__setitem__("transfer_hwnds", [9876]))

    def test_midi_source_presence_follows_the_actual_navigation_lifecycle(self):
        # Literal lifecycle contract independent of states() and its generated
        # observations: Source snapshot -> leave Source -> ordinary catalog.
        for step, source_open in (("midi_source", 1), ("midi_ready", 0), ("midi_refused", 0)):
            with self.subTest(step=step):
                values, pauses = r.expected_editor(step)
                self.assertEqual(values[30], source_open)
                self.assertEqual({key: values[key] for key in (0, 43, 160, 774)},
                                 {0: 0, 43: 0, 160: 0, 774: 1})
                self.assertTrue(all(values[key] == -1 for key in (761, 762, 763, 764, 765, 766, 767, 768, 769, 772, 775)))
                self.assertEqual(pauses, {str(ord(c)): [-1, -1] for c in r.CHARACTERS})

    def test_midi_catalog_cannot_claim_source_still_open(self):
        for step in ("midi_ready", "midi_refused"):
            with self.subTest(step=step):
                rows = states()
                # Establish both real post-Back values independently before
                # corrupting one; do not derive the reference from the helper.
                rows["midi_ready"]["values"]["30"] = 0
                rows["midi_refused"]["values"]["30"] = 0
                rows[step]["values"]["30"] = 1
                with self.assertRaisesRegex(ValueError, "transfer state differs: " + step):
                    r.verify_states(rows, decoded(), "a" * 64)

    def test_prepared_source_must_still_be_exact_virtual_piano(self):
        for source in (0, 5, 7):
            with self.subTest(source=source):
                self.reject_state(lambda rows: rows["preview_replace"]["catalog"].__setitem__("6", source))

    def test_panel_cannot_claim_other_process_or_changed_text(self):
        for field, value in (("pid", 9999), ("class", "Unowned.Window"), ("owner_enabled", False)):
            row = states()["preview_replace"]; row["panel"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                r.panel_state(row, owners()["ordinary"])
        row = states()["preview_replace"]; row["panel"]["labels"]["1303"] = "q"
        with self.assertRaises(ValueError):
            r.panel_state(row, owners()["ordinary"])

    def test_action_contract_is_bounded_and_uses_real_routes(self):
        timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
        actions = r.expected_actions(states(), owners(), timing)
        self.assertLess(len(actions), 256)
        self.assertEqual(sum(q.get("id") == "catalog.material.transfer" for _, q in actions), 5)
        self.assertEqual(sum(q.get("id") == "catalog.search" and q["op"] == "set-value" for _, q in actions), 6)
        self.assertEqual([q["id"] for _, q in actions if q.get("id", "").startswith("catalog.row")],
                         [r.row_id(0), r.row_id(0), r.row_id(0), r.row_id(1), r.row_id(0), r.row_id(0)])
        opening = next(i for i, (label, _) in enumerate(actions) if label == "midi_catalog_open")
        self.assertEqual(actions[opening - 1][0], "midi_catalog_controls_open")
        self.assertEqual(actions[opening - 1][1]["id"], "studio.controls")
        self.assertEqual(len(actions), 134)
        self.assertEqual(len(r.expected_native_actions(owners())), 6)

    def test_source_closure_is_exact_unique_and_present(self):
        self.assertEqual(len(r.SOURCE_FILES), len(set(r.SOURCE_FILES)))
        self.assertIn("rust/crates/neon/src/catalog_transfer.rs", r.SOURCE_FILES)
        self.assertIn("rust/crates/neon/src/win/catalog/transfer.rs", r.SOURCE_FILES)
        self.assertIn("rust/crates/neon/src/win/shortcuts.rs", r.SOURCE_FILES)
        self.assertIn("rust/crates/neon/src/canvas/shortcuts.rs", r.SOURCE_FILES)
        self.assertTrue(all((r.ROOT / name).is_file() for name in r.SOURCE_FILES))

    def test_consistent_actual_reply_binding_control(self):
        with tempfile.TemporaryDirectory() as temporary:
            root, rows, processes = Path(temporary), states(), owners()
            timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
            report, _ = transcript(root, rows, processes, timing)
            r.verify_transcript(root, report, rows, processes, timing)

    def test_reply_bytes_cannot_be_replaced_by_boolean_success(self):
        with tempfile.TemporaryDirectory() as temporary:
            root, rows, processes = Path(temporary), states(), owners()
            timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
            report, _ = transcript(root, rows, processes, timing)
            report["commands"][5]["response_sha256"] = "0" * 64
            with self.assertRaisesRegex(ValueError, "transcript identity"):
                r.verify_transcript(root, report, rows, processes, timing)

    def test_writable_or_wrong_candidate_replies_fail_after_hashes_are_rebuilt(self):
        for field, value in (("value_readonly", False), ("value", "wrong notation"), ("process_id", 12345)):
            with tempfile.TemporaryDirectory() as temporary, self.subTest(field=field):
                root, rows, processes = Path(temporary), states(), owners()
                timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
                report, lines = transcript(root, rows, processes, timing)
                command = next(c for c in report["commands"] if c["label"] == "preview_replace_text")
                ordinal = command["ordinal"]
                reply = json.loads(lines[ordinal]); reply["result"][field] = value
                lines[ordinal] = (json.dumps(reply) + "\n").encode()
                command.update(response_bytes=len(lines[ordinal]), response_sha256=sha256(lines[ordinal]).hexdigest())
                raw = b"".join(lines); (root / "uia.jsonl").write_bytes(raw)
                report["transcript"].update(bytes=len(raw), sha256=sha256(raw).hexdigest())
                with self.assertRaises(ValueError):
                    r.verify_transcript(root, report, rows, processes, timing)

    def test_native_document_requires_exact_patterns_identity_and_visibility(self):
        changes = (
            dict(control_type=50004, patterns=[10002], value_readonly=True, value=r.TIMED_TEXT),
            dict(patterns=[10014]), dict(patterns=[10004]), dict(patterns=[10004, 10014, 10002]),
            dict(automation_id="1304"), dict(framework="WPF"), dict(enabled=False),
            dict(name="different document"), dict(bounds=[0, 0, 680, 124]),
            dict(runtime_id=[]), dict(runtime_id=[True]), dict(runtime_id=[71, 1305]),
            dict(offscreen=True), dict(bounds_empty=True),
        )
        for change in changes:
            with tempfile.TemporaryDirectory() as temporary, self.subTest(change=change):
                root, rows, processes = Path(temporary), states(), owners()
                timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
                report, lines = transcript(root, rows, processes, timing)
                command = next(c for c in report["commands"] if c["label"] == "preview_replace_text")
                ordinal = command["ordinal"]
                reply = json.loads(lines[ordinal]); reply["result"].update(change)
                lines[ordinal] = (json.dumps(reply) + "\n").encode()
                command.update(response_bytes=len(lines[ordinal]), response_sha256=sha256(lines[ordinal]).hexdigest())
                raw = b"".join(lines); (root / "uia.jsonl").write_bytes(raw)
                report["transcript"].update(bytes=len(raw), sha256=sha256(raw).hexdigest())
                with self.assertRaises(ValueError):
                    r.verify_transcript(root, report, rows, processes, timing)

    def test_document_candidate_remains_bound_to_exact_native_child_text(self):
        with tempfile.TemporaryDirectory() as temporary:
            root, rows, processes = Path(temporary), states(), owners()
            timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
            report, _ = transcript(root, rows, processes, timing)
            rows["preview_replace"]["panel"]["labels"]["1303"] = "q"
            with self.assertRaisesRegex(ValueError, "Document/native candidate text"):
                r.verify_transcript(root, report, rows, processes, timing)

    def test_preview_action_cannot_be_replaced_by_direct_music_apply(self):
        with tempfile.TemporaryDirectory() as temporary:
            root, rows, processes = Path(temporary), states(), owners()
            timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
            report, _ = transcript(root, rows, processes, timing)
            command = next(c for c in report["commands"] if c["label"] == "preview_replace_open")
            command["request"]["id"] = "source.text.apply"
            with self.assertRaisesRegex(ValueError, "transcript identity"):
                r.verify_transcript(root, report, rows, processes, timing)

    def test_midi_exclusion_rejects_empty_truncated_or_noncatalog_trees(self):
        for variant in ("empty", "root_only", "noncatalog", "missing_preview", "disabled", "offscreen", "not_invokable"):
            with tempfile.TemporaryDirectory() as temporary, self.subTest(variant=variant):
                root, rows, processes = Path(temporary), states(), owners()
                timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
                report, lines = transcript(root, rows, processes, timing)
                command = next(c for c in report["commands"] if c["label"] == "midi_catalog_tree")
                ordinal = command["ordinal"]
                reply = json.loads(lines[ordinal]); nodes = reply["result"]["nodes"]
                if variant == "empty":
                    nodes.clear()
                elif variant == "root_only":
                    del nodes[1:]
                elif variant == "noncatalog":
                    for index, node in enumerate(nodes[1:]):
                        node["automation_id"] = "source.action.back" if index == 0 else "studio.play"
                elif variant == "missing_preview":
                    nodes.pop()
                elif variant == "disabled":
                    nodes[-1]["enabled"] = False
                elif variant == "offscreen":
                    nodes[-1]["offscreen"] = True
                else:
                    nodes[-1]["patterns"] = []
                lines[ordinal] = (json.dumps(reply) + "\n").encode()
                command.update(response_bytes=len(lines[ordinal]), response_sha256=sha256(lines[ordinal]).hexdigest())
                raw = b"".join(lines); (root / "uia.jsonl").write_bytes(raw)
                report["transcript"].update(bytes=len(raw), sha256=sha256(raw).hexdigest())
                with self.assertRaises(ValueError):
                    r.verify_transcript(root, report, rows, processes, timing)

    def test_midi_transfer_presence_fails_even_with_valid_catalog_anchors(self):
        with tempfile.TemporaryDirectory() as temporary:
            root, rows, processes = Path(temporary), states(), owners()
            timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
            report, lines = transcript(root, rows, processes, timing)
            command = next(c for c in report["commands"] if c["label"] == "midi_catalog_tree")
            ordinal = command["ordinal"]
            reply = json.loads(lines[ordinal])
            wrong = deepcopy(reply["result"]["nodes"][-1])
            wrong.update(automation_id="catalog.material.transfer", runtime_id=[42, 4])
            reply["result"]["nodes"].append(wrong)
            lines[ordinal] = (json.dumps(reply) + "\n").encode()
            command.update(response_bytes=len(lines[ordinal]), response_sha256=sha256(lines[ordinal]).hexdigest())
            raw = b"".join(lines); (root / "uia.jsonl").write_bytes(raw)
            report["transcript"].update(bytes=len(raw), sha256=sha256(raw).hexdigest())
            with self.assertRaisesRegex(ValueError, "offered for exact MIDI"):
                r.verify_transcript(root, report, rows, processes, timing)

    def test_midi_catalog_cannot_omit_actual_controls_entry(self):
        with tempfile.TemporaryDirectory() as temporary:
            root, rows, processes = Path(temporary), states(), owners()
            timing = {label: dict(hwnd=4000 + i) for i, label in enumerate(("prepare_rules", "stale_rules_edit"))}
            report, lines = transcript(root, rows, processes, timing)
            command = next(c for c in report["commands"] if c["label"] == "midi_catalog_controls_open")
            ordinal = command["ordinal"]
            report["commands"].remove(command)
            lines.pop(ordinal)
            for index, remaining in enumerate(report["commands"], 1):
                remaining["ordinal"] = index
            raw = b"".join(lines); (root / "uia.jsonl").write_bytes(raw)
            report["transcript"].update(bytes=len(raw), sha256=sha256(raw).hexdigest())
            with self.assertRaisesRegex(ValueError, "command coverage"):
                r.verify_transcript(root, report, rows, processes, timing)

    def test_public_reader_refuses_false_scope_before_accepting_booleans(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); output = root / r.SUBDIR; output.mkdir()
            exe = root / "synthetic.exe"; exe.write_bytes(b"synthetic-reader-control-not-a-PE")
            commit = "1" * 40
            main = dict(schema="pianino.m1.window.v1", commit=commit, passed=True, closed_cleanly=True,
                        exe_sha256=sha256(exe.read_bytes()).hexdigest(), bank_sha256="b" * 64, midi_sha256="a" * 64)
            main_raw = json.dumps(main).encode(); (root / "window-check.json").write_bytes(main_raw)
            report = dict(main, schema=r.SCHEMA, main_window_bound=True, main_window_sha256=sha256(main_raw).hexdigest(),
                          clean_exits=4, fixture_clocked_output=True)
            fields = ("physical_input", "physical_sound", "physical_game", "narrator_manual", "production_acceptance",
                      "diagnostic_only", "live_network", "user_playlist", "full_corpus", "rules_only_stale_native")
            report.update({name: False for name in fields})
            for field in fields:
                bad = dict(report); bad[field] = True
                (output / "check.json").write_text(json.dumps(bad))
                with self.subTest(field=field), self.assertRaisesRegex(ValueError, "scope"):
                    r.verify(output, exe, commit)


def orchestration_method(name):
    # Execute the actual method without importing Win32-only dependencies.
    # The queued stub checks script ordering, never native acceptance.
    path = Path(__file__).with_name("catalog_transfer_window.py")
    module = ast.parse(path.read_text())
    proof = next(node for node in module.body if isinstance(node, ast.ClassDef) and node.name == "Proof")
    method = next(node for node in proof.body if isinstance(node, ast.FunctionDef) and node.name == name)
    digest = next(node for node in module.body if isinstance(node, ast.FunctionDef) and node.name == "digest")
    namespace = dict(vars(r))
    exec(compile(ast.Module(body=[digest, method], type_ignores=[]), str(path), "exec"), namespace)
    return namespace[name]


class QueuedCatalog:
    def __init__(self, index=0, midi=False, initial=0, blocked_source=False, blocked_row=False, wrong_html=False,
                 source_open=False, blocked_controls=False, bad_controls=None, keep_controls=False):
        self.index, self.midi = index, midi
        self.blocked_source, self.blocked_row, self.wrong_html = blocked_source, blocked_row, wrong_html
        self.blocked_controls, self.bad_controls, self.keep_controls = blocked_controls, bad_controls or {}, keep_controls
        self.main = {30: int(source_open), 120: 0, 124: -1, 133: 0, 134: -1, 139: 0}
        self.values = {0: 0, 1: 0, 2: 0, 3: 0, 4: 0, 6: initial, 11: 0, 12: 0,
                       20: 0, 21: 0, 22: 0, 23: 0, 26: -1, 78: 0, 79: 0, 87: int(not midi)}
        self.pending, self.calls = [], []

    def cat(self, key):
        return self.values.get(key, -1)

    def metric(self, key):
        return self.main.get(key, -1)

    def wait(self, check, why, seconds=8):
        for _ in range(8):
            if check():
                return
            if self.pending:
                target, change = self.pending.pop(0)
                target.update(change)
        raise ValueError("queued contract did not reach: " + why)

    def invoke(self, label, identity):
        self.calls.append(("invoke", identity))
        if identity == "studio.controls":
            assert self.main[30] == 0 and self.main[120] == 0
            change = {} if self.blocked_controls else {120: 1, 124: -1, 133: 0, 134: 0, 139: 0, **self.bad_controls}
            self.pending.append((self.main, change))
            return
        if identity == "studio.catalog":
            assert self.main[120] == 1 and self.main[134] == 0, "catalog entry absent from ordinary Studio tree"
            if not self.keep_controls:
                self.pending.append((self.main, {120: 0, 134: -1}))
            change = {0: 1}
        elif identity == "source.text.catalog":
            change = {0: 1}
        elif identity == "catalog.tab.1":
            change = {1: 1}
        elif identity == "catalog.source":
            assert self.values[1] == 1
            change = {} if self.blocked_source else {6: 6 if self.values[6] == 0 else 0}
        elif identity == "catalog.go":
            assert self.values[6] == 6 and self.values[11] == 7
            change = {2: 2}
        elif identity == "catalog.prepare":
            assert self.values[6] == 6 and self.values[12] == self.index
            html = (r.TIMED_HTML, r.UNTIMED_HTML)[self.index ^ int(self.wrong_html)]
            change = {20: 1, 21: 0, 22: 1, 23: 0, 78: 2, 79: 2}
            change.update({40 + i: word for i, word in enumerate(struct.unpack("<8I", sha256(html).digest()))})
        else:
            raise AssertionError("unexpected catalog invocation: " + identity)
        self.pending.append((self.values, change))

    def call(self, label, operation, **args):
        self.calls.append((operation, args["id"]))
        assert self.values[6] == 6, "query/selection preceded asynchronous source change"
        if operation == "set-value":
            assert args == dict(id="catalog.search", text="fixture")
            self.values[11] = len(args["text"])
        else:
            assert operation == "select" and args["id"] == r.row_id(self.index) and self.values[2] == 2
            if not self.blocked_row:
                self.values[12] = self.index


class QueuedSave:
    def __init__(self, path, before, after):
        self.project, self.after = path, after
        self.project.write_bytes(before)
        self.before_completed = None
        self.retained = None

    def invoke(self, label, identity):
        assert identity in ("source.text.save", "source.text.save-as")

    def metric(self, key):
        assert key == 769
        return 1  # The old live saved bit is true before queued actions run.

    def wait(self, check, why, seconds=8):
        self.before_completed = check()
        if self.before_completed:
            return
        self.project.write_bytes(self.after)
        if not check():
            raise ValueError("queued save never reached exact disk snapshot")

    def retain(self, path, name):
        self.retained = path.read_bytes()


class PreparationContractControls(unittest.TestCase):
    def test_named_source_discriminants_match_actual_rust_enum(self):
        source = (r.ROOT / "rust/crates/neon/src/catalog/sources.rs").read_text()
        block = re.search(r"pub enum SourceId\s*\{([^}]+)\}", source).group(1)
        names = [line.strip().rstrip(",") for line in block.splitlines()
                 if re.fullmatch(r"\s*[A-Za-z][A-Za-z0-9_]*,?\s*", line)]
        self.assertEqual(names.index("OnlineSequencer"), r.SOURCE_ONLINE_SEQUENCER)
        self.assertEqual(names.index("VirtualPiano"), r.SOURCE_VIRTUAL_PIANO)
        self.assertEqual(names[5], "ClassicalArchives")

    def test_real_prepare_method_waits_for_one_queued_zero_to_six_toggle(self):
        for index, midi in ((0, False), (1, False), (0, True)):
            with self.subTest(index=index, midi=midi):
                client = QueuedCatalog(index, midi)
                orchestration_method("prepare_card")(client, "contract", index, midi)
                self.assertEqual(client.values[6], 6)
                self.assertEqual(client.calls.count(("invoke", "catalog.source")), 1)
                self.assertEqual(client.calls[-1], ("invoke", "catalog.prepare"))

    def test_midi_catalog_opens_controls_before_its_quick_entry(self):
        client = QueuedCatalog(midi=True)
        orchestration_method("prepare_card")(client, "contract", 0, True)
        self.assertEqual(client.calls[:2], [("invoke", "studio.controls"), ("invoke", "studio.catalog")])
        self.assertEqual(client.main[120], 0)
        self.assertEqual(client.values[87], 0)

    def test_open_source_cannot_skip_back_to_studio(self):
        client = QueuedCatalog(midi=True, source_open=True)
        with self.assertRaisesRegex(ValueError, "MIDI source closed"):
            orchestration_method("prepare_card")(client, "contract", 0, True)
        self.assertEqual(client.calls, [])

    def test_missing_or_unready_controls_cannot_invoke_hidden_catalog(self):
        for args in (dict(blocked_controls=True), dict(bad_controls={124: 0}),
                     dict(bad_controls={133: 1}), dict(bad_controls={134: 1}), dict(bad_controls={139: 1})):
            with self.subTest(args=args):
                client = QueuedCatalog(midi=True, **args)
                with self.assertRaisesRegex(ValueError, "MIDI catalog controls ready"):
                    orchestration_method("prepare_card")(client, "contract", 0, True)
                self.assertNotIn(("invoke", "studio.catalog"), client.calls)

    def test_catalog_must_leave_controls_before_search(self):
        client = QueuedCatalog(midi=True, keep_controls=True)
        with self.assertRaisesRegex(ValueError, "catalog opened"):
            orchestration_method("prepare_card")(client, "contract", 0, True)
        self.assertNotIn(("invoke", "catalog.tab.1"), client.calls)

    def test_wrong_initial_source_is_not_reinterpreted_as_online_sequencer(self):
        client = QueuedCatalog(initial=5)
        with self.assertRaises(ValueError):
            orchestration_method("prepare_card")(client, "contract", 0)
        self.assertNotIn(("invoke", "catalog.source"), client.calls)

    def test_ignored_source_action_cannot_send_query_to_another_provider(self):
        client = QueuedCatalog(blocked_source=True)
        with self.assertRaises(ValueError):
            orchestration_method("prepare_card")(client, "contract", 0)
        self.assertNotIn(("set-value", "catalog.search"), client.calls)

    def test_unselected_row_cannot_prepare_previous_card(self):
        client = QueuedCatalog(index=1, blocked_row=True)
        with self.assertRaises(ValueError):
            orchestration_method("prepare_card")(client, "contract", 1)
        self.assertNotIn(("invoke", "catalog.prepare"), client.calls)

    def test_prepared_other_fixture_cannot_pass_identity_guard(self):
        client = QueuedCatalog(wrong_html=True)
        with self.assertRaisesRegex(ValueError, "card identity"):
            orchestration_method("prepare_card")(client, "contract", 0)

    def test_save_waits_for_queued_undo_redo_and_append_undo_bytes(self):
        data = files()
        for label, name, before, after in (
            ("replace_undo_save", "undo.pianino", data["replace.pianino"], data["undo.pianino"]),
            ("replace_redo_save", "redo.pianino", data["undo.pianino"], data["redo.pianino"]),
            ("append_undo_save", None, data["append.pianino"], data["before.pianino"]),
        ):
            with tempfile.TemporaryDirectory() as temporary, self.subTest(label=label):
                client = QueuedSave(Path(temporary) / "project.pianino", before, after)
                orchestration_method("save")(client, label, name)
                self.assertFalse(client.before_completed)
                self.assertEqual(client.project.read_bytes(), after)
                self.assertEqual(client.retained, after if name else None)

    def test_reopened_saved_bit_cannot_precede_resume_flag_publication(self):
        after = project(music=active())
        before = bytearray(after[:-32]); struct.pack_into("<I", before, 12, 0)
        with tempfile.TemporaryDirectory() as temporary:
            client = QueuedSave(Path(temporary) / "project.pianino", signed(bytes(before)), after)
            orchestration_method("save")(client, "active_resume_save", "applied.pianino")
            self.assertFalse(client.before_completed)
            self.assertEqual(client.retained, after)

    def test_save_rejects_invalid_or_wrong_rule_publication(self):
        for after in (b"partial snapshot", project(r.TEXT, "before", rules=rule_bytes("after"))):
            with tempfile.TemporaryDirectory() as temporary, self.subTest(after=after[:12]):
                client = QueuedSave(Path(temporary) / "project.pianino", project(r.TIMED_TEXT), after)
                with self.assertRaises(ValueError):
                    orchestration_method("save")(client, "replace_undo_save", "undo.pianino")
                self.assertIsNone(client.retained)


if __name__ == "__main__":
    unittest.main()
