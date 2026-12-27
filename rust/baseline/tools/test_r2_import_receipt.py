"""Import reader refusal controls; these fixtures are not native UI evidence."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest

from r2_import_receipt import (LIBRARY_METRICS, NATIVE_NAMES, ancestry, chooser, digest, hub,
    import_prepared_start, interrupted_scrub, preserved, scan_close, verify)
from r2_personal_assist_inputs import CORRUPT_MIDI, fixture_bytes, variant_bytes
from r2_settings_receipt import editor_ready, native_panel


IMPORT_ACTIONS = (
    "open-file", "new", "add-files", "add-folder", "archive", "midi-settings",
    "catalog", "recognition", "legacy", "save-current", "back",
)
REPLACEMENTS = ("open-file", "new", "add-files", "add-folder", "archive", "catalog")
OWNER = dict(pid=17, hwnd=100)
TITLE = "Открыть партию"
FILES = {"original.mid": fixture_bytes(), "corrupt.mid": CORRUPT_MIDI, "scan.mid": fixture_bytes(changed=True)}


def hub_nodes(*, assist=False):
    nodes = {"screen.status": dict(name="Текущая партия сохранена.")}
    for name in IMPORT_ACTIONS:
        nodes["import." + name] = dict(control_type=50000, patterns=[10000], offscreen=False,
            enabled=name != "save-current" and not (assist and name in REPLACEMENTS),
            help="Вернитесь в Студию перед сменой текущей партии.")
    return nodes


def stopped_document(*, assist=False, phase=None):
    values = {str(key): 0 for key in (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 286, 404, 981)}
    values["70"] = 9
    if assist:
        values.update({"5": 100, "8": 9, "9": 2, "11": 2, "29": 1, "404": 12250, "981": 1})
    return dict(phase=phase or ("Stopped" if assist else "Ready"), values=values,
        project_sha256=digest(fixture_bytes()), document_metrics={"18": 0, "19": 0})


def native_chooser(selected=None):
    row = dict(**{"class": "#32770"}, title=TITLE, pid=17, hwnd=200, owner=100,
        parent_enabled=False, visible=True, enabled=True, closed=True, parent_enabled_after=True,
        physical=False, message=0x111, choice=1 if selected else 2, button=210, button_pid=17,
        button_class="Button", button_descendant=True, button_visible=True, button_enabled=True,
        button_ancestors=[200], selection=None, filename=None)
    if selected:
        name = NATIVE_NAMES[selected]
        path = "C:\\proof\\import\\work\\profile\\Music\\" + name
        row["selection"] = dict(file=selected, path=path, sha256=digest(FILES[selected]))
        row["filename"] = dict(hwnd=240, pid=17, dialog=200, parent=301, ancestors=[301, 200],
            **{"class": "Edit"}, readback=path, descendant=True, visible=True, enabled=True)
    return row


def scan_proof():
    owner = dict(label="close-library-scan", pid=17, hwnd=100)
    reopened = dict(label="reopen-library-scan", pid=18, hwnd=200)
    observations = {
        step: dict(process=process["label"], pid=process["pid"], hwnd=process["hwnd"], command=command,
            phase="Ready", library_metrics=dict(zip(map(str, LIBRARY_METRICS), values)))
        for step, process, command, values in (
            ("scan-reading", owner, 3, (1, 3, 0, 1, 1, 1)),
            ("scan-reopened", reopened, 6, (1, 3, 0, 0, 0, 0)))
    }
    snapshots = {command: ({"library.action.back": dict(enabled=True)},) for command in (3, 6)}
    actions = {"scan-add-files": ("import.add-files", 2, owner["label"]),
               "scan-reopen-library": ("home.music", 5, reopened["label"])}
    files = {name: b"retained previous index" for name in ("library-before.bin", "library-after.bin",
        "library-scanning.bin", "library-scan-closed.bin", "library-scan-reopened.bin")}
    files.update({"scan.mid": fixture_bytes(changed=True), "scan-after.mid": fixture_bytes(changed=True)})
    row = dict(process=owner["label"], pid=17, hwnd=100, command=3, message=0x10, wparam=0, lparam=0,
        physical=False, code=0, elapsed_ms=80, before_mtime_ns=100, closed_mtime_ns=100, reopened_mtime_ns=100)
    return row, owner, reopened, observations, snapshots, files, actions


class Refusals(unittest.TestCase):
    def test_actual_c9_prepare_wire_defaults_keep_modal_close_ready_and_start_separate(self):
        # Exact C9 command order and native window identity; the original
        # producer completed. The old reader rejected Client's wire defaults.
        commands = [
            dict(label="assist-prepare", ordinal=63, request=dict(op="invoke", id="1006", text="", number=0)),
            dict(label="assist-prepare-rebind", ordinal=64, request=dict(op="bind", pid=5376, hwnd=917664)),
            dict(label="assist-prepared-snapshot-0", ordinal=65, request=dict(op="snapshot")),
            dict(label="assist-start", ordinal=66, request=dict(op="invoke", id="studio.play", text="", number=0)),
        ]
        base = dict(process="import", pid=5376, hwnd=917664, phase="Ready", game_open=0,
                    project_sha256=digest(fixture_bytes()), document_metrics={"18": 0, "19": 0})
        selected = dict(base, command=62, kind="panel", panel_hwnd=197340, panel_owner=917664,
                        parent_enabled=False, panel_size=[680, 510],
                        panel_metrics=dict(zip(map(str, range(1, 11)), (1, 2, 2, 100, 1, 8, 0, 96, 1, 1))),
                        values={"0": 0, "43": 0, "981": 0})
        prepared = dict(base, command=65, kind="studio", values={"0": 0, "43": 0, "981": 1})
        playing = dict(prepared, command=67, phase="Playing", values={"0": 13780, "43": 0, "981": 1})
        observations = {"assist-preview": selected, "assist-prepared": prepared, "assist-playing": playing}
        snapshots = {65: ({"studio.play": dict(enabled=True), "studio.mode.semi": dict(selected=True)},)}
        import_prepared_start(commands, observations, snapshots)
        for index, field, value in ((0, "text", "start"), (0, "number", 1), (1, "pid", 5377),
                                    (1, "hwnd", 197340), (3, "id", "1006")):
            wrong = deepcopy(commands)
            wrong[index]["request"][field] = value
            with self.subTest(command=index, field=field), self.assertRaises(ValueError):
                import_prepared_start(wrong, observations, snapshots)
        for commands_override in (commands[:1] + commands[2:],
                                  [commands[1], commands[0], *commands[2:]],
                                  [*commands[:2], dict(commands[3], ordinal=64), *commands[2:]]):
            with self.subTest(route=commands_override), self.assertRaises(ValueError):
                import_prepared_start(commands_override, observations, snapshots)
        for field, value in (("pid", 5377), ("panel_owner", 197340), ("parent_enabled", True),
                             ("kind", "studio"), ("panel_hwnd", 917664), ("phase", "Playing"),
                             ("project_sha256", digest(variant_bytes()))):
            wrong = deepcopy(observations)
            wrong["assist-preview"][field] = value
            with self.subTest(preview=field), self.assertRaises(ValueError):
                import_prepared_start(commands, wrong, snapshots)
        for key, value in (("9", 0), ("10", 0), ("5", 0), ("6", 0), ("7", 1)):
            wrong = deepcopy(observations)
            wrong["assist-preview"]["panel_metrics"][key] = value
            with self.subTest(metric=key), self.assertRaises(ValueError):
                import_prepared_start(commands, wrong, snapshots)

    def test_home_and_loaded_hub_expose_the_complete_invokable_inventory(self):
        good = hub_nodes()
        hub(good)
        for missing in IMPORT_ACTIONS:
            wrong = deepcopy(good)
            del wrong["import." + missing]
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                hub(wrong)
        for field, value in (("control_type", 50020), ("patterns", []),
                ("offscreen", True), ("enabled", False)):
            wrong = deepcopy(good)
            wrong["import.open-file"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                hub(wrong)
        wrong = deepcopy(good)
        wrong["import.unapproved"] = dict(good["import.new"])
        with self.assertRaises(ValueError):
            hub(wrong)

    def test_prepared_assist_keeps_nonreplacing_actions_and_explains_refusals(self):
        good = hub_nodes(assist=True)
        hub(good, assist=True)
        for name in IMPORT_ACTIONS:
            wrong = deepcopy(good)
            wrong["import." + name]["enabled"] = not wrong["import." + name]["enabled"]
            with self.subTest(name=name), self.assertRaises(ValueError):
                hub(wrong, assist=True)
        for name in (*REPLACEMENTS, "save-current"):
            wrong = deepcopy(good)
            wrong["import." + name]["help"] = ""
            with self.subTest(unexplained=name), self.assertRaises(ValueError):
                hub(wrong, assist=True)
        wrong = deepcopy(good)
        wrong["screen.status"]["name"] = ""
        with self.assertRaises(ValueError):
            hub(wrong, assist=True)

    def test_import_cannot_expose_hidden_transport_or_piano_even_when_disabled(self):
        for ident in ("studio.play", "studio.pause", "studio.stop", "studio.seek", "studio.mode.assist", "piano.key.60"):
            wrong = hub_nodes(assist=True)
            wrong[ident] = dict(control_type=50000, patterns=[10000], enabled=False)
            with self.subTest(ident=ident), self.assertRaises(ValueError):
                hub(wrong, assist=True)

    def test_cancel_preserves_ready_or_stopped_source_and_explicit_measured_take(self):
        for assist, phase in ((False, "Ready"), (False, "Stopped"), (True, "Stopped")):
            before = stopped_document(assist=assist, phase=phase)
            preserved(before, deepcopy(before), assist=assist)
            for field, value in (("0", 4410), ("1", 1), ("2", 1), ("3", 100),
                    ("7", 1), ("8", 8), ("20", 1), ("43", 1), ("70", 8), ("286", 44)):
                wrong = deepcopy(before)
                wrong["values"][field] = value
                with self.subTest(assist=assist, phase=phase, field=field), self.assertRaises(ValueError):
                    preserved(before, wrong, assist=assist)
            for phase_after in ("Playing", "CountIn", "Finished"):
                with self.subTest(phase_after=phase_after), self.assertRaises(ValueError):
                    preserved(before, dict(before, phase=phase_after), assist=assist)
        before = stopped_document(assist=True)
        for field, value in (("5", 70), ("9", 1), ("11", 1), ("29", 0), ("404", 0), ("981", 0)):
            wrong = deepcopy(before)
            wrong["values"][field] = value
            with self.subTest(changed_choice=field), self.assertRaises(ValueError):
                preserved(before, wrong, assist=True)

    def test_unchanged_source_archive_cannot_mask_document_edits(self):
        before = stopped_document()
        for metrics in ({"18": 1, "19": 0}, {"18": 0, "19": 1}, {"18": 1, "19": 1}, None):
            wrong = deepcopy(before)
            wrong["document_metrics"] = metrics
            self.assertEqual(before["project_sha256"], wrong["project_sha256"])
            with self.subTest(metrics=metrics), self.assertRaisesRegex(ValueError, "dirty state or edit revision"):
                preserved(before, wrong)
            # Identical changed observations are not a clean-fixture baseline.
            with self.subTest(changed_baseline=metrics), self.assertRaises(ValueError):
                preserved(wrong, deepcopy(wrong))
        wrong = deepcopy(before)
        wrong["project_sha256"] = digest(variant_bytes())
        with self.assertRaisesRegex(ValueError, "source archive"):
            preserved(before, wrong)

    def test_preservation_requires_the_selected_measured_profile_not_two_wrong_baselines(self):
        for field, value in (("5", 70), ("11", 1), ("29", 0), ("404", 0), ("981", 0), ("70", 8)):
            wrong = stopped_document(assist=True)
            wrong["values"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                preserved(wrong, deepcopy(wrong), assist=True)

    def test_native_cancel_and_both_owned_files_have_real_dialog_controls(self):
        for selected in (None, "original.mid", "corrupt.mid", "scan.mid"):
            chooser(native_chooser(selected), OWNER, TITLE, selected, FILES)
        for field, value in (("pid", 18), ("owner", 101), ("hwnd", 100), ("class", "Canvas"),
                ("title", "Other chooser"), ("parent_enabled", True), ("visible", False),
                ("enabled", False), ("closed", False), ("parent_enabled_after", False),
                ("physical", True), ("message", 0x10), ("choice", 1)):
            wrong = native_chooser()
            wrong[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                chooser(wrong, OWNER, TITLE, None, FILES)

    def test_native_button_must_belong_to_the_live_owned_dialog(self):
        for field, value in (("button", 100), ("button", 200), ("button", 0), ("button_pid", 18),
                ("button_class", "Edit"), ("button_descendant", False), ("button_visible", False),
                ("button_enabled", False), ("button_ancestors", [100]), ("button_ancestors", [201])):
            wrong = native_chooser()
            wrong[field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                chooser(wrong, OWNER, TITLE, None, FILES)

    def test_native_filename_requires_readback_and_actual_nested_ownership(self):
        good = native_chooser("original.mid")
        for field, value in (("pid", 18), ("dialog", 201), ("parent", 200), ("hwnd", 100),
                ("hwnd", 200), ("hwnd", 210), ("class", "Static"), ("descendant", False),
                ("visible", False), ("enabled", False), ("readback", "C:\\unrelated.mid"),
                ("ancestors", [301, 201])):
            wrong = deepcopy(good)
            wrong["filename"][field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                chooser(wrong, OWNER, TITLE, "original.mid", FILES)

    def test_native_control_chain_rejects_cycles_aliases_and_unbounded_ancestry(self):
        ancestry([200], 210, 200, 100)
        ancestry([301, 200], 240, 200, 100)
        for chain in (None, [], [301], [100, 200], [240, 200], [301, 301, 200],
                [0, 200], [True, 200], ["301", 200], list(range(300, 316)) + [200]):
            with self.subTest(chain=chain), self.assertRaises(ValueError):
                ancestry(chain, 240, 200, 100)

    def test_native_selection_is_bound_to_the_owned_fixture_and_cancel_is_empty(self):
        good = native_chooser("original.mid")
        for field, value in (("file", "corrupt.mid"), ("sha256", "0" * 64),
                ("path", "Original nine-note exercise.mid"),
                ("path", "C:\\outside\\Original nine-note exercise.mid"),
                ("path", "C:\\proof\\work\\profile\\Music\\unrelated.mid")):
            wrong = deepcopy(good)
            wrong["selection"][field] = value
            wrong["filename"]["readback"] = wrong["selection"]["path"]
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                chooser(wrong, OWNER, TITLE, "original.mid", FILES)
        for field in ("selection", "filename"):
            wrong = native_chooser()
            wrong[field] = deepcopy(good[field])
            with self.subTest(cancel_field=field), self.assertRaises(ValueError):
                chooser(wrong, OWNER, TITLE, None, FILES)

    def test_import_midi_settings_is_a_usable_modeless_editor_without_saving(self):
        good = dict(**{"class": "Pianino.Neon.Midi.Import.Settings"}, pid=17, hwnd=400, owner=100,
            parent_enabled=True, closed=True, parent_enabled_after=True, close_message=0x10,
            editor=dict(message=0x817b, values={"1": 1, "2": 1, "9": 0, "10": 0},
                controls=[dict(id=ident, hwnd=500+index, pid=17, enabled=True)
                          for index, ident in enumerate((1001, 1004, 1005))]))
        native_panel(good, OWNER, "Pianino.Neon.Midi.Import.Settings", False)
        editor_ready(good, "midi-import")
        for metric, value in (("1", 0), ("2", 0), ("9", 1), ("10", 1)):
            wrong = deepcopy(good)
            wrong["editor"]["values"][metric] = value
            with self.subTest(metric=metric), self.assertRaises(ValueError):
                editor_ready(wrong, "midi-import")
        for index in range(3):
            wrong = deepcopy(good)
            wrong["editor"]["controls"][index]["enabled"] = False
            with self.subTest(control=index), self.assertRaises(ValueError):
                editor_ready(wrong, "midi-import")

    def test_interrupted_scrub_requires_actual_preview_then_refuses_hidden_seek(self):
        observations = {}
        for step, command in (("original-opened", 10), ("loaded-scrub-preview", 11),
                ("loaded-import-before-release", 13), ("loaded-import-scrub-blocked", 14)):
            observations[step] = dict(stopped_document(), step=step, command=command,
                process="import", pid=17, hwnd=100, size=[880, 520])
        source = {"pianino.studio": dict(bounds=[20, 30, 880, 520]), "studio.seek":
            dict(bounds=[100, 400, 600, 20], enabled=True, control_type=50015, patterns=[10003],
                range_readonly=False, range=[0, 0, 12, 5, 5])}
        down = deepcopy(source)
        down["studio.seek"]["range"][0] = 6
        snapshots = {10: (source,), 11: (down,), 13: (hub_nodes(),), 14: (hub_nodes(),)}
        packed = 380 | (380 << 16)
        row = dict(step="loaded-import-scrub-blocked", process="import", pid=17, hwnd=100,
            physical=False, source_command=10, preview_command=11, navigation_command=12,
            entered_command=13, released_command=14, point=[380, 380],
            down=[0x201, 1, packed], up=[0x202, 0, packed])
        interrupted_scrub(row, observations, snapshots)
        for field, value in (("hwnd", 101), ("physical", True), ("navigation_command", 10),
                ("point", [0, 0]), ("down", [0x202, 0, packed]), ("up", [0x201, 1, packed])):
            with self.subTest(field=field), self.assertRaises(ValueError):
                interrupted_scrub(dict(row, **{field: value}), observations, snapshots)
        no_preview = deepcopy(snapshots)
        no_preview[11][0]["studio.seek"]["range"][0] = 0
        with self.assertRaises(ValueError):
            interrupted_scrub(row, observations, no_preview)
        sought = deepcopy(observations)
        sought["loaded-import-scrub-blocked"]["values"]["0"] = 264600
        with self.assertRaises(ValueError):
            interrupted_scrub(row, sought, snapshots)
        hidden = deepcopy(snapshots)
        hidden[13][0]["studio.seek"] = deepcopy(source["studio.seek"])
        with self.assertRaises(ValueError):
            interrupted_scrub(row, observations, hidden)

    def test_boolean_pass_without_actual_execution_cannot_be_import_evidence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "check.json").write_text(json.dumps(dict(passed=True, execution_completed=False)))
            with self.assertRaisesRegex(ValueError, "execution/scope"):
                verify(root, "a" * 40)

    def test_scan_close_requires_a_real_reading_boundary_and_a_separate_idle_restart(self):
        proof = scan_proof()
        scan_close(*proof)
        for step, key, value in (("scan-reading", "190", 0), ("scan-reading", "191", 4),
                ("scan-reading", "197", 1), ("scan-reading", "198", 0),
                ("scan-reading", "288", 0), ("scan-reading", "289", 2),
                ("scan-reopened", "198", 1), ("scan-reopened", "191", 4),
                ("scan-reopened", "288", 1)):
            wrong = deepcopy(proof)
            wrong[3][step]["library_metrics"][key] = value
            with self.subTest(step=step, metric=key), self.assertRaises(ValueError):
                scan_close(*wrong)
        for field, value in (("pid", 99), ("hwnd", 300), ("process", "import"), ("phase", "Playing")):
            wrong = deepcopy(proof)
            wrong[3]["scan-reopened"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                scan_close(*wrong)
        for command in (3, 6):
            wrong = deepcopy(proof)
            wrong[4][command][0]["library.action.back"]["enabled"] = False
            with self.subTest(command=command), self.assertRaises(ValueError):
                scan_close(*wrong)
        for entry in ("scan-add-files", "scan-reopen-library"):
            wrong = deepcopy(proof)
            del wrong[6][entry]
            with self.subTest(entry=entry), self.assertRaises(ValueError):
                scan_close(*wrong)

    def test_scan_close_refuses_foreign_or_synthetic_close_and_replayed_command_order(self):
        proof = scan_proof()
        for field, value in (("pid", 18), ("hwnd", 200), ("process", "reopen-library-scan"),
                ("command", 2), ("message", 0x233), ("wparam", 1), ("lparam", 1),
                ("physical", True), ("code", 1), ("elapsed_ms", 10_000), ("elapsed_ms", -1)):
            wrong = deepcopy(proof)
            wrong[0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                scan_close(*wrong)
        for value in (("home.music", 3, "close-library-scan"),
                      ("import.add-files", 4, "close-library-scan"),
                      ("import.add-files", 2, "reopen-library-scan")):
            wrong = deepcopy(proof)
            wrong[6]["scan-add-files"] = value
            with self.subTest(entry=value), self.assertRaises(ValueError):
                scan_close(*wrong)

    def test_cancelled_scan_never_publishes_or_rewrites_and_uses_an_unindexed_source(self):
        proof = scan_proof()
        for name in ("library-scanning.bin", "library-scan-closed.bin", "library-scan-reopened.bin",
                     "scan.mid", "scan-after.mid"):
            wrong = deepcopy(proof)
            wrong[5][name] += b"changed"
            with self.subTest(file=name), self.assertRaises(ValueError):
                scan_close(*wrong)
        wrong = deepcopy(proof)
        from hashlib import sha256
        for name in tuple(wrong[5]):
            if name.startswith("library-"):
                wrong[5][name] += sha256(wrong[5]["scan.mid"]).digest()
        with self.assertRaisesRegex(ValueError, "already indexed"):
            scan_close(*wrong)
        for field in ("before_mtime_ns", "closed_mtime_ns", "reopened_mtime_ns"):
            wrong = deepcopy(proof)
            wrong[0][field] += 1
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "rewrote"):
                scan_close(*wrong)


if __name__ == "__main__":
    unittest.main()
