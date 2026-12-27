"""Negative reader controls; constructed UIA records are not native evidence."""
from copy import deepcopy
from pathlib import Path
import os
import tempfile
import unittest

import data_review_receipt as reader
from data_receipt import fixture_files


def nodes(confirm=False, stale=False):
    files, eligible = fixture_files(stale)
    result = {}
    for identity in ("data.native", "data.legacy", "data.contents", "data.path", "data.primary", "data.back", "data.related"):
        result[identity] = dict(control_type=50000, patterns=[10000], offscreen=False, enabled=True)
    result["data.search"] = dict(control_type=50004, patterns=[10002], value_readonly=False)
    result["data.list"] = dict(control_type=50008, name="Состав плана очистки")
    result["data.scope"] = dict(control_type=50020)
    result["data.report"] = dict(control_type=50020)
    ordered = sorted(eligible, key=lambda path: ("/covers/" in path, Path(path).name))
    for index, name in enumerate(ordered):
        result[f"data.file.{index}"] = dict(name=Path(name).name, parent="data.list", control_type=50000,
            enabled=True, help=f"C:\\isolated\\{name} Логические байты: {len(files[name])} {reader.digest(files[name])}")
    if confirm:
        result["data.primary"]["enabled"] = False
        result["data.cancel"] = dict(enabled=True, focused=True)
        result["data.confirm"] = dict(enabled=True, focused=False,
            help=f"плану {'a' * 64}: 3 файлов, {sum(len(files[name]) for name in eligible)} логических байт; "
                 "композиции не удаляются; отмена не восстанавливает уже удалённое")
    return result


class ExactManifestControls(unittest.TestCase):
    def test_real_fixture_names_bytes_and_content_digests_are_required(self):
        for stale in (False, True):
            files, eligible = fixture_files(stale)
            reader.manifest_surface(nodes(stale=stale), files, eligible)
            reader.manifest_surface(nodes(confirm=True, stale=stale), files, eligible, True)

    def test_missing_extra_retargeted_and_falsely_named_files_fail(self):
        files, eligible = fixture_files()
        changes = [lambda n: n.pop("data.file.1"),
                   lambda n: n.update({"data.file.9": n["data.file.1"]}),
                   lambda n: n["data.file.0"].update(name="private.mid"),
                   lambda n: n["data.file.0"].update(help=n["data.file.0"]["help"].replace("catalog/", "private/")),
                   lambda n: n["data.file.0"].update(parent="other-list")]
        for change in changes:
            with self.subTest(change=change):
                value = nodes(); change(value)
                with self.assertRaises(ValueError): reader.manifest_surface(value, files, eligible)

    def test_same_size_changed_input_cannot_be_reported_as_original_manifest(self):
        files, eligible = fixture_files(True)
        with self.assertRaises(ValueError): reader.manifest_surface(nodes(), files, eligible)

    def test_wrong_hash_wrong_length_and_disabled_file_fail(self):
        files, eligible = fixture_files()
        value = nodes()
        key = "data.file.2"
        for edit in (dict(help=value[key]["help"].replace("Логические байты:", "Физические байты:")),
                     dict(help=value[key]["help"].replace(reader.digest(files[eligible[2]]), "0" * 64)),
                     dict(enabled=False), dict(control_type=50020)):
            broken = deepcopy(value); broken[key].update(edit)
            with self.assertRaises(ValueError): reader.manifest_surface(broken, files, eligible)

    def test_consent_requires_safe_focus_disabled_old_action_and_real_consequences(self):
        files, eligible = fixture_files()
        for key, edit in (("data.cancel", dict(focused=False)), ("data.confirm", dict(focused=True)),
                          ("data.confirm", dict(enabled=False)), ("data.primary", dict(enabled=True)),
                          ("data.confirm", dict(help="Вы уверены?"))):
            broken = nodes(True); broken[key].update(edit)
            with self.assertRaises(ValueError): reader.manifest_surface(broken, files, eligible, True)

    def test_semantic_search_and_readonly_report_are_required(self):
        for key in ("data.search", "data.list", "data.scope", "data.report", "data.native"):
            broken = nodes(); broken.pop(key)
            with self.assertRaises(ValueError): reader.surface(broken)


class ConnectedRouteControls(unittest.TestCase):
    def test_connected_routes_require_actual_visible_enabled_destinations(self):
        for kind, names in (("related", ("data.backup", "data.migrate", "data.browser", "data.back")),
                            ("browser", ("data.browser.online-sequencer", "data.browser.virtual-piano", "data.back")),
                            ("backup", ("library.transfer.full", "library.transfer.leave")),
                            ("migration", ("import.source", "import.destination", "import.back"))):
            value = {name: dict(control_type=50000, offscreen=False, enabled=True, patterns=[10000]) for name in names}
            if kind == "migration": value["import.proceed"] = dict(enabled=True, name="Проверить план")
            reader.linked_surface(value, kind)
            for name in names:
                broken = deepcopy(value); broken[name]["enabled"] = False
                with self.assertRaises(ValueError): reader.linked_surface(broken, kind)
            for stale in ("data.confirm", "data.primary", "data.list"):
                broken = deepcopy(value); broken[stale] = {}
                with self.assertRaises(ValueError): reader.linked_surface(broken, kind)

    def test_migration_cannot_arrive_with_a_ready_mutation_plan(self):
        value = {name: dict(control_type=50000, offscreen=False, enabled=True, patterns=[10000])
                 for name in ("import.source", "import.destination", "import.back")}
        value["import.proceed"] = dict(enabled=True, name="Создать копию")
        with self.assertRaises(ValueError): reader.linked_surface(value, "migration")


class RetainedRelativeFileControls(unittest.TestCase):
    def row(self, name, raw):
        return dict(file=name, bytes=len(raw), sha256=reader.digest(raw))

    def test_actual_retained_cache_boundaries_read_without_mocking_basename_checker(self):
        before, eligible = fixture_files()
        changed, _ = fixture_files(True)
        stages = dict(before=before, cancelled=before, refused=changed,
                      after={name: raw for name, raw in changed.items() if name not in eligible})
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rows, expected = [], {"native-before.dat": b"protected native profile"}
            for stage, files in stages.items():
                expected.update({"cache-" + stage + "/" + name: raw for name, raw in files.items()})
            for name, raw in expected.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(raw)
                rows.append(self.row(name, raw))
            self.assertEqual(reader.retained_files(root, rows), expected)
            with self.assertRaises(ValueError): reader.retained_files(root, rows + rows[:1])
            nested = next(row for row in rows if "/" in row["file"])
            (root / nested["file"]).write_bytes(b"changed retained bytes")
            with self.assertRaises(ValueError): reader.retained_files(root, rows)

    def test_absolute_traversal_normalized_and_windows_alias_paths_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "leaf").write_bytes(b"x")
            for name in ("", "/leaf", "../leaf", "child/../../leaf", "./leaf", "child/./leaf",
                         "child//leaf", "child/", "C:/leaf", "C:leaf", "child\\leaf", "leaf:stream", "leaf\0"):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    reader.checked_relative(root, self.row(name, b"x"))

    def test_parent_leaf_and_root_links_and_hardlinked_files_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            ordinary = root / "ordinary"
            ordinary.mkdir()
            (ordinary / "leaf").write_bytes(b"x")
            (root / "parent-link").symlink_to(ordinary, target_is_directory=True)
            (root / "leaf-link").symlink_to(ordinary / "leaf")
            for name in ("parent-link/leaf", "leaf-link"):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    reader.checked_relative(root, self.row(name, b"x"))
            with self.assertRaises(ValueError): reader.checked_relative(root / "parent-link", self.row("leaf", b"x"))
            os.link(ordinary / "leaf", root / "hardlink")
            with self.assertRaises(ValueError): reader.checked_relative(root, self.row("hardlink", b"x"))
            with self.assertRaises(ValueError): reader.checked_relative(root, self.row("ordinary/leaf", b"x"))

    def test_declared_and_actual_sizes_remain_bounded_and_digest_is_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "file").write_bytes(b"12345")
            row = self.row("file", b"12345")
            with self.assertRaises(ValueError): reader.checked_relative(root, row, maximum=4)
            for edit in (dict(bytes=True), dict(bytes=0), dict(bytes=-1), dict(bytes=17*1024*1024), dict(sha256="0"*64)):
                with self.subTest(edit=edit), self.assertRaises(ValueError):
                    reader.checked_relative(root, dict(row, **edit))
            # A false small declaration cannot bypass the real file size check.
            with self.assertRaises(ValueError): reader.checked_relative(root, dict(row, bytes=4), maximum=4)


class FileInventoryControls(unittest.TestCase):
    def test_inventory_reads_actual_bytes_and_has_portable_sort_order(self):
        files, _ = fixture_files()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, raw in files.items():
                path = root / name; path.parent.mkdir(parents=True, exist_ok=True); path.write_bytes(raw)
            self.assertEqual(reader.inventory(root), reader.expected_inventory(files))
            path = root / "UserData/neon-ui3180.json"
            path.write_bytes(path.read_bytes() + b"changed")
            self.assertNotEqual(reader.inventory(root), reader.expected_inventory(files))

    def test_links_and_unbounded_fixture_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "target").write_bytes(b"private")
            (root / "linked").symlink_to(root / "target")
            with self.assertRaises(ValueError): reader.inventory(root)
            (root / "linked").unlink()
            for index in range(21): (root / f"extra-{index}").write_bytes(b"x")
            with self.assertRaises(ValueError): reader.inventory(root)


if __name__ == "__main__":
    unittest.main()
