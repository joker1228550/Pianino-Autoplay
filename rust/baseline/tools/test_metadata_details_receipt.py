"""Portable L04 refusal controls; these synthetic cases are not native proof."""
from copy import deepcopy
from hashlib import sha256
import struct
import unittest

from metadata_details_receipt import (ACTIONS, BASE, BOUNDARIES, DIRTY, INITIAL_TITLES, PREFIX, STEPS,
    card_surface, command_contract, decode_index, index_state, library_information, library_surface, observation_order, ordinary_launch_args)
from r2_personal_assist_inputs import CORRUPT_MIDI, fixture_bytes, variant_bytes


def index(stage="initial", portable=False):
    data = bytearray((b"PNMUSIC5" if portable else b"") + (b"PNMUSIC1" if stage == "initial" else b"PNMUSIC2"))
    data.extend(struct.pack("<QII", 46, 3, 0))
    titles = list(INITIAL_TITLES)
    if stage != "initial": titles[:2] = ["Набор 01", "Набор 02"]
    if stage == "single": titles[0] = "Соло"
    for offset, raw in enumerate((fixture_bytes(), variant_bytes(), CORRUPT_MIDI)):
        data.extend(struct.pack("<QB", 43+offset, 0) + sha256(raw).digest())
        path = INITIAL_TITLES[offset] + ".mid"
        if not portable: path = "C:\\isolated\\Music\\" + path
        for value in (titles[offset], path):
            encoded = value.encode("utf-8")
            data.extend(struct.pack("<I", len(encoded)) + encoded)
    if stage != "initial":
        data.extend(struct.pack("<I", 2))
        for identity in (43, 44):
            tags = ["Учебное", "Общий"] if stage == "group" else ["Заменено"]
            data.extend(struct.pack("<QBB", identity, not (stage == "single" and identity == 43), len(tags)))
            for tag in tags:
                raw = tag.encode("utf-8"); data.extend(bytes([len(raw)]) + raw)
    return bytes(data) + sha256(data).digest()


def resign(raw):
    return bytes(raw[:-32]) + sha256(raw[:-32]).digest()


def control(pattern=10000, enabled=True):
    return dict(patterns=[pattern], enabled=enabled, offscreen=False)


def card(*, dirty, checked_count, titles, tags, field=None, value=None):
    nodes = {PREFIX+"back": control(), PREFIX+"summary": dict(
        name=f"Выбрано: {len(titles)}. Проверено пользователем: {checked_count}. "
             f"{'Есть несохранённые сведения' if dirty else 'Сведения не изменены'}. "
             f"Первая запись: {titles[0]}. Последняя запись: {titles[-1]}.",
        help="Общие теги: " + (", ".join(tags) or "нет") + ".")}
    if field is None:
        nodes[PREFIX+"save"] = control(enabled=dirty)
        nodes[PREFIX+"verified"] = dict(control(10015), toggle=int(checked_count == len(titles)))
    else:
        nodes[PREFIX+field] = control()
        nodes[PREFIX+"value"] = dict(control(10002), value=value, value_readonly=False)
    return nodes


def ordered():
    commands, observations = [], []
    for label, expected in ACTIONS.items():
        request = dict(expected)
        if request["op"] == "bind": request.update(pid=7, hwnd=17)
        commands.append(dict(label=label, request=request))
        for step, boundary in BOUNDARIES.items():
            if boundary == label:
                commands.append(dict(label=step+"-snapshot-0", request=dict(op="snapshot")))
                observations.append(dict(step=step, command=len(commands)))
    return commands, observations


class MetadataDetailsControls(unittest.TestCase):
    def test_library_row_information_is_bound_to_each_retained_save_and_original_timing(self):
        initial = index()
        paths = [row["path"] for row in decode_index(initial)["rows"]]
        for stage in ("initial", "group", "tags", "single"):
            saved = index(stage, stage != "initial")
            nodes = {}
            for number, row in enumerate(decode_index(saved)["rows"]):
                duration, source = ("неизвестна", "не удалось прочитать партитуру") if number == 2 else (
                    "00:04.800", "прочитан; при открытии проверяется повторно")
                nodes["library.song."+str(row["id"])] = dict(control(), control_type=50007, name=row["title"],
                    help=f"{paths[number]}. Формат файла: MIDI. Длительность партитуры: {duration}. "
                         f"Источник: {source}. Теги: {', '.join(row['tags']) or 'нет'}. "
                         f"Проверено пользователем: {'да' if row['checked'] else 'нет'}. Композиция.")
            library_information(nodes, initial, saved)
            for field, value in (("name", "Другой источник"), ("control_type", 50000), ("offscreen", True), ("enabled", False)):
                changed = deepcopy(nodes); changed["library.song.43"][field] = value
                with self.subTest(stage=stage, field=field), self.assertRaises(ValueError):
                    library_information(changed, initial, saved)
            for before, after in (("00:04.800", "00:04.801"), ("MIDI.", "TXT."), ("Теги: ", "Теги: скрытые, "),
                                  ("проверяется повторно", "всегда доступен"), ("C:\\isolated", "C:\\other"),
                                  ("Проверено пользователем: да", "Проверено пользователем: нет") if stage != "initial" else
                                  ("Проверено пользователем: нет", "Проверено пользователем: да")):
                identity = "library.song.44" if stage == "single" else "library.song.43"
                changed = deepcopy(nodes)
                self.assertIn(before, changed[identity]["help"])
                changed[identity]["help"] = changed[identity]["help"].replace(before, after)
                with self.subTest(stage=stage, before=before), self.assertRaises(ValueError):
                    library_information(changed, initial, saved)
            changed = deepcopy(nodes)
            changed["library.song.45"]["help"] = nodes["library.song.43"]["help"].replace(paths[0], paths[2])
            with self.assertRaises(ValueError): library_information(changed, initial, saved)

    def test_separate_executable_and_bank_paths_keep_exact_absolute_launch_binding(self):
        args = [r"D:\a\Pianino-Autoplay\Pianino-Autoplay\rust\target\release\pianino-neon.exe",
                "--ci", "--extended-keys", "--layout", "virtual", r"D:\a\_temp\r2-personal-assist\piano.bin"]
        ordinary_launch_args(args, list(args))
        colocated = [*args[:5], r"D:\a\Pianino-Autoplay\Pianino-Autoplay\rust\target\release\piano.bin"]
        ordinary_launch_args(colocated, list(colocated))
        for index, value in ((0, "pianino-neon.exe"), (0, r"D:\a\wrong.exe"),
                             (5, "piano.bin"), (5, r"D:\a\_temp\..\piano.bin"),
                             (5, r"D:\a\_temp\different.bin"), (3, "--part"), (4, "physical")):
            changed = list(args); changed[index] = value
            with self.subTest(index=index, value=value), self.assertRaises(ValueError):
                ordinary_launch_args(changed, list(changed))
        changed = list(args); changed[5] = r"D:\another-profile\piano.bin"
        with self.assertRaises(ValueError): ordinary_launch_args(changed, args)
        changed = list(args); changed[0] = r"D:\another-build\pianino-neon.exe"
        with self.assertRaises(ValueError): ordinary_launch_args(changed, args)

    def test_index_reader_checks_each_save_and_keeps_original_source_paths_and_hashes(self):
        original = index()
        for stage in ("initial", "group", "tags", "single"):
            raw = index(stage, stage != "initial")
            parsed = index_state(raw, original, stage)
            self.assertEqual([row["id"] for row in parsed["rows"]], [43, 44, 45])
            for wrong in ("initial", "group", "tags", "single"):
                if wrong != stage:
                    with self.subTest(stage=stage, wrong=wrong), self.assertRaises(ValueError):
                        index_state(raw, original, wrong)
        # Even equivalent re-serialization is a write before Save or after Cancel.
        with self.assertRaises(ValueError): index_state(index(portable=True), original, "initial")

    def test_index_checksum_truncation_scope_and_rebound_digest_are_refused(self):
        raw = index("group")
        for damaged in (raw[:-1], b"PNMUSIC2", raw + b"extra", bytes(16385)):
            with self.subTest(bytes=len(damaged)), self.assertRaises(ValueError): decode_index(damaged)
        # Re-signing cannot make changed group IDs, favorites or a different
        # source hash into authorized metadata.
        for offset in (8, 16, 20, 24, 32, 33):
            damaged = bytearray(raw); damaged[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                index_state(resign(damaged), index(), "group")
        damaged = bytearray(raw); damaged[-1] ^= 1
        with self.assertRaises(ValueError): decode_index(damaged)

    def test_dirty_and_clean_cards_expose_only_the_owned_visible_controls(self):
        for expected in (BASE, DIRTY, dict(DIRTY, checked_count=1)):
            card_surface(card(**expected), **expected)
        nodes = card(**DIRTY)
        for identity, key, value in ((PREFIX+"save", "enabled", False),
                (PREFIX+"verified", "toggle", 0), (PREFIX+"verified", "patterns", [10000]),
                (PREFIX+"back", "offscreen", True), (PREFIX+"summary", "name", "Сохранено"),
                (PREFIX+"summary", "help", "Общие теги: нет.")):
            changed = deepcopy(nodes); changed[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): card_surface(changed, **DIRTY)
        for hidden in ("library.action.remove", "library.song.43", PREFIX+"value"):
            changed = deepcopy(nodes); changed[hidden] = control()
            with self.subTest(hidden=hidden), self.assertRaises(ValueError): card_surface(changed, **DIRTY)

    def test_actual_value_pattern_and_editing_payload_are_required(self):
        expected = dict(BASE, field="add-tags", value="Учебное, Общий")
        nodes = card(**expected)
        card_surface(nodes, **expected)
        for key, value in (("value", "MUST NOT APPLY"), ("value_readonly", True),
                           ("patterns", [10000]), ("enabled", False)):
            changed = deepcopy(nodes); changed[PREFIX+"value"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError): card_surface(changed, **expected)
        for hidden in ("save", "verified"):
            changed = deepcopy(nodes); changed[PREFIX+hidden] = control()
            with self.subTest(hidden=hidden), self.assertRaises(ValueError): card_surface(changed, **expected)

    def test_returned_library_keeps_exact_group_and_nonempty_search(self):
        nodes = {"library.action.details": control(), "library.list": dict(multiple_selection=True,
            selection=["library.song.43", "library.song.44"]), "library.search": dict(value=".mid")}
        library_surface(nodes)
        for identity, key, value in (("library.search", "value", ""),
                ("library.list", "multiple_selection", False), ("library.list", "selection", ["library.song.43"]),
                ("library.list", "selection", ["library.song.43", "library.song.45"])):
            changed = deepcopy(nodes); changed[identity][key] = value
            with self.subTest(identity=identity, key=key), self.assertRaises(ValueError): library_surface(changed)
        changed = deepcopy(nodes); changed[PREFIX+"save"] = control()
        with self.assertRaises(ValueError): library_surface(changed)

    def test_command_contract_refuses_rebound_patterns_wrong_text_or_extra_action(self):
        commands, rows = ordered()
        command_contract(commands); observation_order(rows, commands)
        for label, key, value in (("save-all", "id", "studio.play"), ("cancel-title-input", "text", "Другой заголовок"),
                ("stale-value", "key", "new-value"), ("stale-apply", "op", "invoke"),
                ("keep-apply", "id", PREFIX+"save"), ("single-verify", "number", True),
                ("filter-fixture", "text", ""), ("save-tag-changes", "op", "bind")):
            changed = deepcopy(commands)
            next(row for row in changed if row["label"] == label)["request"][key] = value
            with self.subTest(label=label), self.assertRaises(ValueError): command_contract(changed)
        changed = deepcopy(commands); changed.insert(1, deepcopy(changed[-1]))
        with self.assertRaises(ValueError): command_contract(changed)

    def test_observations_cannot_reuse_or_move_a_snapshot_across_save_or_cancel(self):
        commands, rows = ordered()
        self.assertEqual([row["step"] for row in rows], list(STEPS))
        for step in ("cancelled", "stale-refused", "group-saved", "tags-saved", "single-saved", "restart-details"):
            changed = deepcopy(rows)
            at = next(i for i, row in enumerate(changed) if row["step"] == step)
            changed[at]["command"] = changed[at-1]["command"]
            with self.subTest(step=step), self.assertRaises(ValueError): observation_order(changed, commands)
        for name in ("cancel-open-snapshot-20", "save-open-snapshot-0", "unobserved-snapshot-0"):
            changed = deepcopy(commands)
            next(row for row in changed if row["label"] == "cancel-open-snapshot-0")["label"] = name
            with self.subTest(name=name), self.assertRaises(ValueError): command_contract(changed)


if __name__ == "__main__":
    unittest.main()
