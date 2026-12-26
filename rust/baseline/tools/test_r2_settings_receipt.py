"""Refusal controls for Settings readback, not native Windows evidence."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest

from r2_settings_receipt import (APPEARANCE_NAME, COMPACT_APPEARANCE, DRAWER, EDITORS, EXECUTION, GENERAL,
    NAVIGATION_ACTIONS, NAVIGATION_EDITORS, PROFILE_DIRECTORY, PROFILES, appearance_file,
    editor_ready, native_panel, navigation_actions, navigation_editor, navigation_surface,
    preserved, profiles_absent, settings, settings_drawer, settings_surface, verify)


def nodes(*, home=False, execution=False):
    result = {"screen.status": dict(name="Звук доступен после открытия композиции.")}
    for name in (EXECUTION if execution else GENERAL):
        result["settings." + name] = dict(control_type=50000, patterns=[10000], offscreen=False,
            enabled=not (home and name == "sound"), help="Откройте композицию для настройки звука.")
    return result


class Refusals(unittest.TestCase):
    @staticmethod
    def navigation_nodes(compact):
        result = {"navigation." + name: dict(enabled=True, offscreen=False, patterns=[10000])
                  for name in (("menu",) if compact else DRAWER)}
        result["pianino.studio"] = dict(bounds=[0, 0, 1366, 768])
        for name in ("studio.compact", "studio.compact.song.43", "studio.compact.more"):
            result[name] = dict(enabled=True, offscreen=False, bounds=[1100, 220, 230, 400])
        return result

    def test_saved_compact_navigation_keeps_wide_right_library_and_hides_the_rail(self):
        for compact in (False, True):
            good = self.navigation_nodes(compact)
            navigation_surface(good, compact=compact, library=True)
            for identity, field, value in (("studio.compact", "enabled", False),
                    ("studio.compact.song.43", "offscreen", True),
                    ("studio.compact.more", "enabled", False),
                    ("studio.compact", "bounds", [0, 220, 230, 400])):
                bad = deepcopy(good)
                bad[identity][field] = value
                with self.subTest(compact=compact, identity=identity, field=field), self.assertRaises(ValueError):
                    navigation_surface(bad, compact=compact, library=True)
            good["navigation.studio" if compact else "navigation.menu"] = dict(enabled=True, offscreen=False)
            with self.assertRaises(ValueError):
                navigation_surface(good, compact=compact, library=True)

    def test_navigation_draft_requires_exact_selected_groups_and_explicit_save_cancel(self):
        for step, choice in NAVIGATION_EDITORS.items():
            scale, compact, applied_scale, applied_compact = choice
            good = self.navigation_nodes(applied_compact)
            good["appearance.scales"] = dict(selection=["appearance.scale." + str(scale)])
            selected_id = "appearance.navigation." + ("compact" if compact else "labelled")
            good["appearance.navigation"] = dict(selection=[selected_id])
            for value in (100, 110, 125):
                good["appearance.scale." + str(value)] = dict(selected=value == scale,
                    enabled=True, offscreen=False, patterns=[10000])
            for name, selected in (("compact", compact), ("labelled", not compact)):
                good["appearance.navigation." + name] = dict(selected=selected, enabled=True,
                    offscreen=False, patterns=[10000], parent="appearance.navigation")
            for name in ("save", "cancel"):
                good["appearance." + name] = dict(enabled=True, offscreen=False, patterns=[10000])
            self.assertEqual(navigation_editor(good, *choice), {"31": applied_scale, "34": scale,
                "35": 1, "37": int(applied_compact), "38": int(compact)})
            for identity, field, value in ((selected_id, "selected", False),
                    (selected_id, "parent", "pianino.studio"),
                    ("appearance.navigation", "selection", []),
                    ("appearance.save", "patterns", []), ("appearance.cancel", "enabled", False)):
                bad = deepcopy(good)
                bad[identity][field] = value
                with self.subTest(step=step, identity=identity, field=field), self.assertRaises(ValueError):
                    navigation_editor(bad, *choice)

    def test_navigation_file_cannot_appear_on_cancel_or_change_after_restart(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            profile = root / PROFILE_DIRECTORY
            profile.mkdir(parents=True)
            path = profile / APPEARANCE_NAME
            self.assertEqual(appearance_file(root, saved=False)["bytes"], 0)
            with self.assertRaises(ValueError):
                appearance_file(root, saved=True)
            path.write_bytes(COMPACT_APPEARANCE)
            self.assertEqual(appearance_file(root, saved=True)["bytes"], 10)
            with self.assertRaises(ValueError):
                appearance_file(root, saved=False)
            for raw in (b"PNAPPR1\0\x7d", b"PNAPPR2\0\x64\x01", b"PNAPPR2\0\x7d\x00", COMPACT_APPEARANCE+b"x"):
                path.write_bytes(raw)
                with self.subTest(raw=raw), self.assertRaises(ValueError):
                    appearance_file(root, saved=True)
            path.write_bytes(COMPACT_APPEARANCE)
            stage = profile / (APPEARANCE_NAME + ".writing")
            stage.write_bytes(COMPACT_APPEARANCE)
            with self.assertRaises(ValueError):
                appearance_file(root, saved=True)

    def test_navigation_publication_requires_ordered_actual_invoke_payloads(self):
        commands = [dict(label=label, ordinal=2 * (index+1),
            request=dict(op="invoke", id=identity, text="", number=0))
            for index, (label, identity) in enumerate(NAVIGATION_ACTIONS)]
        by_label = {row["label"]: row for row in commands}
        observations = {}
        for action, before, after in (
                ("navigation-draft-cancel", "navigation-draft-compact", "navigation-cancelled-settings"),
                ("navigation-save", "navigation-save-draft", "navigation-saved-settings"),
                ("close-settings-cancel-draft", "close-settings-draft", "close-settings-page")):
            observations[before] = dict(command=by_label[action]["ordinal"]-1)
            observations[after] = dict(command=by_label[action]["ordinal"]+1)
        navigation_actions(commands, observations)
        for field, value in (("op", "focus"), ("text", "unexpected"), ("number", False), ("number", 0.0)):
            bad = deepcopy(commands)
            bad[10]["request"][field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                navigation_actions(bad, observations)
        for change in ("duplicate", "missing", "order", "extra"):
            bad = deepcopy(commands)
            if change == "duplicate": bad.append(deepcopy(bad[10]))
            elif change == "missing": bad.pop(10)
            elif change == "order": bad[10]["ordinal"] = 1
            else: bad[10]["request"]["extra"] = 1
            with self.subTest(change=change), self.assertRaises(ValueError):
                navigation_actions(bad, observations)
        bad = deepcopy(observations)
        bad["navigation-saved-settings"]["command"] = by_label["navigation-save"]["ordinal"]
        with self.assertRaises(ValueError):
            navigation_actions(commands, bad)
        for identity in ("appearance.save", "appearance.scale.110", "navigation.studio"):
            bad = deepcopy(commands)
            bad.insert(10, dict(label="unlisted-action", ordinal=21,
                request=dict(op="invoke", id=identity, text="", number=0)))
            with self.subTest(unlisted=identity), self.assertRaises(ValueError):
                navigation_actions(bad, observations)

    def test_resize_cannot_keep_the_old_drawer_or_invisible_compact_targets(self):
        for wide in (False, True):
            good = nodes(home=True)
            good.update({"navigation." + name: {} for name in (DRAWER if wide else ("menu",))})
            settings_surface(good, wide=wide)
            stale = "navigation.menu" if wide else "navigation.learning"
            good[stale] = {}
            with self.subTest(wide=wide), self.assertRaises(ValueError):
                settings_surface(good, wide=wide)

    def test_drawer_hides_retained_settings_and_keeps_keyboard_focus_in_navigation(self):
        good = {"navigation." + name: dict(control_type=50000, patterns=[10000], offscreen=False,
                enabled=True, selected=name == "settings", focused=name == "midi_catalog")
                for name in (*DRAWER, "menu")}
        settings_drawer(good, focused="navigation.midi_catalog")
        for ident in ("settings.sound", "settings.shortcuts", "import.back", "studio.play", "piano.key.60", "appearance.cancel"):
            bad = deepcopy(good)
            bad[ident] = dict(control_type=50000, patterns=[10000], offscreen=False, enabled=False)
            with self.subTest(ident=ident), self.assertRaises(ValueError):
                settings_drawer(bad)
        for ident, field, value in (("navigation.settings", "selected", False),
                ("navigation.midi_catalog", "focused", False), ("navigation.learning", "enabled", False),
                ("navigation.import", "offscreen", True)):
            bad = deepcopy(good)
            bad[ident][field] = value
            with self.subTest(ident=ident, field=field), self.assertRaises(ValueError):
                settings_drawer(bad, focused="navigation.midi_catalog")
        del good["navigation.help"]
        with self.assertRaises(ValueError):
            settings_drawer(good)

    def test_home_sound_is_disabled_with_a_reason_and_other_categories_are_operable(self):
        good = nodes(home=True)
        settings(good, home=True)
        for key, field, value in (("settings.sound", "enabled", True),
                ("settings.sound", "help", ""), ("settings.updates", "enabled", False),
                ("settings.shortcuts", "enabled", None), ("settings.appearance", "patterns", []),
                ("settings.execution", "offscreen", True), ("screen.status", "name", "")):
            bad = deepcopy(good)
            bad[key][field] = value
            with self.subTest(key=key, field=field), self.assertRaises(ValueError):
                settings(bad, home=True)

    def test_execution_has_only_its_four_editors_and_return(self):
        good = nodes(execution=True)
        settings(good, execution=True)
        for ident in EXECUTION:
            bad = deepcopy(good)
            del bad["settings." + ident]
            with self.subTest(missing=ident), self.assertRaises(ValueError):
                settings(bad, execution=True)
        bad = deepcopy(good)
        bad["settings.sound"] = dict(good["settings.playback"])
        with self.assertRaises(ValueError):
            settings(bad, execution=True)

    def test_loaded_settings_cannot_expose_hidden_transport_or_piano(self):
        good = nodes()
        settings(good)
        for ident in ("studio.play", "studio.pause", "studio.stop", "studio.mode.assist", "piano.key.60"):
            bad = deepcopy(good)
            bad[ident] = dict(control_type=50000, patterns=[10000], enabled=False)
            with self.subTest(ident=ident), self.assertRaises(ValueError):
                settings(bad)

    def test_measured_stopped_take_keeps_source_profile_and_score_on_return(self):
        values = {str(key): 0 for key in (0, 1, 2, 3, 5, 7, 8, 9, 11, 20, 29, 43, 70, 286, 404, 981)}
        values.update({"981": 1, "286": 43, "404": 12250, "70": 9, "5": 100, "11": 2})
        before = dict(phase="Stopped", values=values)
        preserved(before, deepcopy(before))
        for field, value in (("981", 0), ("286", 44), ("404", 0), ("5", 70), ("1", 1), ("29", 1)):
            after = deepcopy(before)
            after["values"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                preserved(before, after)
        with self.assertRaises(ValueError):
            preserved(before, dict(before, phase="Playing"))

    def test_native_panels_keep_the_exact_owner_and_actual_modality_on_cancel(self):
        owner = dict(pid=17, hwnd=100)
        for modal in (False, True):
            good = dict(**{"class": "fixture.panel"}, pid=17, hwnd=200, owner=100,
                parent_enabled=not modal, closed=True, parent_enabled_after=True, close_message=0x10)
            native_panel(good, owner, "fixture.panel", modal)
            for field, value in (("pid", 18), ("owner", 101), ("hwnd", 100),
                    ("parent_enabled", modal), ("parent_enabled_after", False),
                    ("closed", False), ("close_message", 0x12), ("class", "other.panel")):
                with self.subTest(modal=modal, field=field), self.assertRaises(ValueError):
                    native_panel(dict(good, **{field: value}), owner, "fixture.panel", modal)

    def test_error_panels_and_disabled_or_foreign_editor_controls_are_not_accepted(self):
        for category in ("playback", "updates"):
            message, saved, error, controls = EDITORS[category]
            row = dict(hwnd=100, pid=17, editor=dict(message=message,
                values={"1": 1, "2": 1, str(saved): 0, str(error): 0},
                controls=[dict(id=ident, hwnd=200+index, pid=17, enabled=True)
                    for index, ident in enumerate(controls)]))
            editor_ready(row, category)
            for key, value in (("2", 0), (str(error), 1), (str(saved), 1)):
                bad = deepcopy(row)
                bad["editor"]["values"][key] = value
                with self.subTest(category=category, key=key), self.assertRaises(ValueError):
                    editor_ready(bad, category)
            for key, value in (("enabled", False), ("hwnd", 100), ("pid", 18)):
                bad = deepcopy(row)
                bad["editor"]["controls"][0][key] = value
                with self.subTest(category=category, control=key), self.assertRaises(ValueError):
                    editor_ready(bad, category)

    def test_cancel_cannot_create_a_profile_or_leave_a_staging_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            profile = root / PROFILE_DIRECTORY
            profile.mkdir(parents=True)
            self.assertEqual(profiles_absent(root), list(PROFILES.values()))
            for name in PROFILES.values():
                for suffix in ("", ".writing", ".lock"):
                    file = profile / (name + suffix)
                    file.write_bytes(b"unexpected publication")
                    with self.subTest(name=name, suffix=suffix), self.assertRaises(ValueError):
                        profiles_absent(root)
                    file.unlink()

    def test_boolean_pass_without_actual_execution_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "check.json").write_text(json.dumps(dict(passed=True, execution_completed=False)))
            with self.assertRaisesRegex(ValueError, "execution/scope"):
                verify(root, "a" * 40)


if __name__ == "__main__":
    unittest.main()
