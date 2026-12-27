"""Focused package materialization and keyboard-observer guards; no PE execution."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import stat
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "rust/baseline/tools"), str(ROOT / "Release3187Package")]
import portable_stock
import rust_contract as contract
import test_rust_candidate as fixture


def load_practice():
    # Only the native import boundary is substituted. The production observer,
    # bounded UIA decoder, route selection and Enter guard run unchanged.
    win = types.ModuleType("recognition_window")
    for name in ("C", "W", "ENUM", "api", "class_name", "enum_windows", "get_client",
                 "get_dpi", "is_visible", "window_pid"):
        setattr(win, name, None)
    win.Window = object
    win.W = types.SimpleNamespace(BOOL=bool, HWND=int)
    win.api = lambda *args: lambda hwnd: True

    def check(ok, message):
        if not ok:
            raise AssertionError(message)

    win.check = check
    spec = importlib.util.spec_from_file_location("consumer_practice", Path(__file__).with_name("portable_practice.py"))
    module = importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules, {"recognition_window": win}):
        spec.loader.exec_module(module)
    return module


practice = load_practice()
ranked_spec = importlib.util.spec_from_file_location("consumer_ranked", Path(__file__).with_name("portable_ranked.py"))
ranked = importlib.util.module_from_spec(ranked_spec)
with patch.dict(sys.modules, {"portable_practice": practice}):
    ranked_spec.loader.exec_module(ranked)


class Materialization(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        for key, value in (
                ("BANK_SHA256", contract.digest(fixture.BANK)),
                ("LOADER_SHA256", contract.digest(fixture.LOADER)),
                ("FONT_ASSETS", {name: dict(bytes=len(raw), sha256=contract.digest(raw))
                                 for name, raw in fixture.SMALL_FONTS.items()})):
            self.enterContext(patch.object(contract, key, value))

    def stage(self, files, name="tree", *, commit=fixture.A, alter=None):
        archive = self.root / (name + ".zip")
        archive.write_bytes(fixture.zip_bytes(files, alter=alter))
        return portable_stock.stage_portable(archive, self.root / name, commit)

    def test_complete_legacy_and_current_runtime_trees(self):
        for legacy in (True, False):
            with self.subTest(legacy=legacy):
                files = fixture.files_for(fixture.A, b"consumer", legacy=legacy)
                name = "legacy" if legacy else "current"
                value = self.stage(files, name)
                self.assertEqual(value.schema, contract.LEGACY_SCHEMA if legacy else contract.CURRENT_SCHEMA)
                self.assertEqual(fixture.tree_files(self.root / name), files)
                self.assertTrue((self.root / name / "WebView2Loader.dll").is_file())
                self.assertEqual((self.root / name / "fonts").exists(), not legacy)
                self.assertFalse((self.root / name / "Manrope-Regular.ttf").exists())

    def test_bad_inventories_and_font_substitution_never_create_destination(self):
        good = fixture.files_for(fixture.A, b"consumer")
        font = "fonts/Manrope-Regular.ttf"
        cases = {}
        for replacement in ("Manrope-Regular.ttf", "fonts/nested/Manrope-Regular.ttf",
                            "../escaped.ttf", "fonts\\Manrope-Regular.ttf"):
            changed = dict(good)
            changed[replacement] = changed.pop(font)
            fixture.refresh_sums(changed)
            cases[replacement] = changed
        missing = dict(good)
        missing.pop(font)
        fixture.refresh_sums(missing)
        cases["missing font"] = missing
        replaced = dict(good)
        replaced[font] += b"different bytes with matching declared sums"
        fixture.refresh_sums(replaced)
        cases["replaced font"] = replaced
        unknown = dict(good, unexpected=b"extra")
        fixture.refresh_sums(unknown)
        cases["extra member"] = unknown
        cases["implicit historical6"] = fixture.files_for(fixture.A, b"old", historical=True)
        for index, (label, files) in enumerate(cases.items()):
            with self.subTest(label=label), self.assertRaises(ValueError):
                self.stage(files, f"bad-{index}")
            self.assertFalse((self.root / f"bad-{index}").exists())
        self.assertFalse((self.root / "escaped.ttf").exists())

    def test_commit_schema_and_symlink_members_are_rejected(self):
        files = fixture.files_for(fixture.A, b"consumer")
        with self.assertRaises(ValueError):
            self.stage(files, "commit", commit=fixture.B)
        changed = dict(files)
        metadata = json.loads(changed["build.json"])
        metadata["portable_schema"] = contract.LEGACY_SCHEMA
        changed["build.json"] = json.dumps(metadata).encode()
        fixture.refresh_sums(changed)
        with self.assertRaises(ValueError):
            self.stage(changed, "schema")

        def linked(entry):
            if entry.filename == "fonts/Manrope-Regular.ttf":
                entry.external_attr = (stat.S_IFLNK | 0o777) << 16

        with self.assertRaises(ValueError):
            self.stage(files, "linked", alter=linked)
        self.assertFalse(any((self.root / name).exists() for name in ("commit", "schema", "linked")))

    def test_destination_collision_and_redirected_parent_preserve_existing_data(self):
        files = fixture.files_for(fixture.A, b"consumer")
        self.stage(files)
        before = fixture.tree_files(self.root / "tree")
        with self.assertRaises(FileExistsError):
            self.stage(files)
        self.assertEqual(fixture.tree_files(self.root / "tree"), before)
        redirected = self.root / "redirected"
        try:
            redirected.symlink_to(self.root / "tree", target_is_directory=True)
        except OSError:
            self.skipTest("Host cannot create a directory symlink")
        with self.assertRaises(ValueError):
            portable_stock.stage_portable(self.root / "tree.zip", redirected / "new", fixture.A)
        self.assertFalse((self.root / "tree/new").exists())

    def test_no_external_commit_means_consistency_only(self):
        files = fixture.files_for(fixture.A, b"local", legacy=True)
        value = self.stage(files, commit=None)
        self.assertEqual(value.source_commit, fixture.A)
        self.assertEqual(fixture.tree_files(self.root / "tree"), files)

    def test_historical_ranked_requires_explicit_external_bindings(self):
        files = fixture.files_for(fixture.A, b"historical", historical=True)
        raw = fixture.zip_bytes(files)
        archive = self.root / "Pianino_Studio_3.18.7_Rust_Portable.zip"
        archive.write_bytes(raw)
        with patch.dict("os.environ", {"GITHUB_SHA": fixture.A}), self.assertRaises(ValueError):
            ranked.stage_ranked(archive, self.root / "implicit")
        self.assertFalse((self.root / "implicit").exists())
        sys.path.insert(0, str(ROOT / "Release3187"))
        import portable_check
        with patch.object(portable_check, "BANK", contract.digest(fixture.BANK)), \
                patch.object(portable_stock, "stage_portable", side_effect=AssertionError("New reader used for historical6")), \
                contextlib.redirect_stdout(io.StringIO()):
            ranked.stage_ranked(archive, self.root / "explicit",
                                historical=(contract.digest(raw), fixture.A))
            self.assertEqual(fixture.tree_files(self.root / "explicit"), files)
            for pins in (("0" * 64, fixture.A), (contract.digest(raw), fixture.B)):
                with self.assertRaises(ValueError):
                    ranked.stage_ranked(archive, self.root / "rejected", historical=pins)
                self.assertFalse((self.root / "rejected").exists())


class KeyboardRoutes(unittest.TestCase):
    def app(self, *, modern=True, fixed=False):
        app = object.__new__(practice.Studio)
        app.hwnd = 41
        app.process = types.SimpleNamespace(pid=81, poll=lambda: None)
        app.keys = []
        app.tap = app.keys.append
        app.metric = lambda key: {12: 2, 28: 0, 29: int(fixed)}[key]
        app.message = lambda hwnd, message, key: -1 if modern else 0
        return app

    def client(self, app, *, wrong=False, missing=False):
        controls = ["review.back", "lesson.command.13", "lesson.command.1792",
                    "lesson.command.1793", "lesson.command.1795", "review.saved"]
        if missing or app.metric(29):
            controls.remove("lesson.command.1793")
        commands = []

        class Client:
            def __init__(self, output, evidence):
                pass

            def call(self, label, operation, **args):
                commands.append(operation)
                if operation == "bind":
                    assert (args["hwnd"], args["pid"]) == (41, 81)
                    return {"ok": True}
                assert operation == "snapshot", "UIA cannot mutate focus or invoke this action"
                count = app.keys.count(9)
                focused = controls[0 if wrong else count - 1] if count else ""
                nodes = []
                for i, name in enumerate(["pianino.studio", *controls]):
                    nodes.append(dict(automation_id=name, runtime_id=[42, i], process_id=81,
                        name=name, parent="" if i == 0 else "pianino.studio",
                        control_type=50000 if i else 50033, enabled=True, focusable=True,
                        focused=name == focused, offscreen=False, control=True, content=True,
                        bounds_empty=False, bounds=[0, 0, 10, 10], patterns=[10000] if i else []))
                return {"ok": True, "result": dict(process_id=81, focused=focused, nodes=nodes)}

            def finish(self):
                commands.append("quit")

            def cleanup(self):
                pass

        module = types.ModuleType("accessibility_window")
        module.Client = Client
        return patch.dict(sys.modules, {"accessibility_window": module}), commands

    def test_live_control_order_and_focus_gate_real_enter_then_cached_sampling(self):
        for command, fixed, tabs in ((0x701, False, 4), (0x703, False, 5), (0x703, True, 4)):
            with self.subTest(command=command, fixed=fixed):
                app = self.app(fixed=fixed)
                client, commands = self.client(app)
                with client, contextlib.redirect_stdout(io.StringIO()):
                    app.lesson_action(command)
                self.assertEqual(app.keys, [9] * tabs + [13])
                self.assertEqual(commands, ["bind", "snapshot", "snapshot", "quit"])
                app.keys.clear()
                with patch.object(practice, "lesson_keyboard_focus", side_effect=AssertionError("UIA inside timing")):
                    app.lesson_action(command, verify_focus=False)
                self.assertEqual(app.keys, [9] * tabs + [13])

    def test_missing_or_wrong_focus_never_press_enter(self):
        for variant in (dict(wrong=True), dict(missing=True)):
            app = self.app()
            client, _ = self.client(app, **variant)
            with client, self.assertRaises(AssertionError):
                app.lesson_action(0x701)
            self.assertNotIn(13, app.keys)

    def test_unverified_modern_sample_and_invalid_fixed_clear_are_refused(self):
        app = self.app()
        with self.assertRaises(AssertionError):
            app.lesson_action(0x701, verify_focus=False)
        self.assertEqual(app.keys, [])
        app = self.app(fixed=True)
        with self.assertRaises(AssertionError):
            app.lesson_action(0x701)
        self.assertEqual(app.keys, [])

    def test_immutable_historical_keyboard_routes_remain_unchanged(self):
        for command, fixed, tabs in ((0x701, False, 2), (0x703, False, 3), (0x703, True, 2)):
            app = self.app(modern=False, fixed=fixed)
            with patch.object(practice, "lesson_keyboard_focus", side_effect=AssertionError("Historical UIA")):
                app.lesson_action(command)
            self.assertEqual(app.keys, [9] * tabs + [13])


class HomeKeyboardRoutes(unittest.TestCase):
    controls = tuple("navigation." + name for name in
        ("studio", "learning", "midi", "notes", "import", "recognition", "settings", "help")) + tuple(
        "home." + name for name in ("open", "new", "music", "versions", "controls", "recognition", "import"))

    def app(self, capability=-1):
        class Home:
            hwnd = 41
            process = types.SimpleNamespace(pid=81, poll=lambda: None)

            def __init__(self):
                self.keys, self.opened = [], False

            def message(self, hwnd, message, key):
                assert (hwnd, message, key) == (41, 0x816a, 6)
                return capability

            def metric(self, key):
                return {0: 0, 43: 0, 315: 1, 317: int(self.opened), 318: 0}[key]

            def tap(self, key):
                self.keys.append(key)
                if key == 13:
                    self.opened = True
                elif key == 27:
                    self.opened = False

            def wait(self, predicate, label):
                assert predicate(), label

            def locate(self):
                return True

            def __enter__(self):
                return self

            def __exit__(self, *args):
                pass

        return Home()

    def client(self, app, *, wrong=False, missing=False):
        commands, controls = [], self.controls
        if missing:
            controls = controls[:-1]

        class Client:
            def __init__(self, output, evidence, **options):
                assert options == dict(startup_timeout=45, command_limit=8192)
                self.evidence = evidence

            def call(self, label, operation, **args):
                commands.append(operation)
                self.evidence["commands"].append(dict(label=label, request=dict(op=operation)))
                if operation == "bind":
                    assert (args["hwnd"], args["pid"]) == (41, 81)
                    return {"ok": True}
                assert operation == "snapshot", "Home must not mutate UIA focus or invoke a control"
                tabs = app.keys.count(9)
                focused = controls[0 if wrong else tabs - 1] if tabs else ""
                nodes = []
                for index, name in enumerate(("pianino.studio", *controls)):
                    nodes.append(dict(automation_id=name, runtime_id=[42, index + 1], process_id=81,
                        name=name, parent="pianino.studio" if index else "",
                        control_type=50000 if index else 50033, enabled=True, focusable=bool(index),
                        focused=focused == name, offscreen=False, control=True, content=True,
                        bounds_empty=False, bounds=[0, 0, 20, 20], patterns=[10000] if index else []))
                return dict(ok=True, result=dict(process_id=81, focused=focused, nodes=nodes))

            def finish(self):
                commands.append("quit")

            def cleanup(self):
                commands.append("cleanup")

        module = types.ModuleType("accessibility_window")
        module.Client = Client
        return patch.dict(sys.modules, {"accessibility_window": module}), commands

    def test_home_observes_the_full_r2_keyboard_order(self):
        app = self.app()
        client, commands = self.client(app)
        with client, contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(practice.home_keyboard_focus(app), 15)
        self.assertEqual(app.keys, [9] * 15)
        self.assertEqual(commands, ["bind"] + ["snapshot"] * 16 + ["quit", "cleanup"])

    def test_pressure_starts_only_after_owned_focus_and_client_cleanup(self):
        app = self.app()
        client, commands = self.client(app)
        sampled = []

        def pressure(owner, label, count, enter, leave):
            self.assertIs(owner, app)
            self.assertEqual((label, count), ("cancel_import", 100))
            self.assertEqual(commands[-2:], ["quit", "cleanup"])
            self.assertEqual(app.keys, [9] * 15)
            before = len(commands)
            enter()
            leave()
            self.assertEqual(len(commands), before, "A UIA client entered resource sampling")
            sampled.append(True)

        with tempfile.TemporaryDirectory() as directory, client, \
                patch.object(practice, "Home", return_value=app), \
                patch.object(practice, "pressure", side_effect=pressure), \
                contextlib.redirect_stdout(io.StringIO()):
            practice.cancel_imports(Path(directory) / "Pianino_Studio.exe", Path(directory) / "local")
        self.assertEqual(sampled, [True])
        self.assertEqual(app.keys, [9] * 15 + [13, 27])

    def test_wrong_or_missing_home_focus_never_reaches_pressure(self):
        for variant in (dict(wrong=True), dict(missing=True)):
            app = self.app()
            client, commands = self.client(app, **variant)
            with tempfile.TemporaryDirectory() as directory, client, \
                    patch.object(practice, "Home", return_value=app), \
                    patch.object(practice, "pressure") as pressure, \
                    patch.object(portable_stock.time, "sleep"), self.assertRaises(ValueError):
                practice.cancel_imports(Path(directory) / "Pianino_Studio.exe", Path(directory) / "local")
            pressure.assert_not_called()
            self.assertNotIn(13, app.keys)
            self.assertEqual(commands[-1], "cleanup")

    def test_immutable_historical_home_keeps_seven_tabs_without_uia(self):
        app = self.app(capability=0)
        with patch.object(portable_stock, "reach_home_import", side_effect=AssertionError("Historical UIA")):
            self.assertEqual(practice.home_keyboard_focus(app), 7)
        self.assertEqual(app.keys, [9] * 7)

    def test_unknown_capability_is_rejected_before_navigation(self):
        app = self.app(capability=1)
        with self.assertRaises(AssertionError):
            practice.home_keyboard_focus(app)
        self.assertEqual(app.keys, [])


if __name__ == "__main__":
    unittest.main()
