"""Refusal controls only. These synthetic records are never native evidence."""
from copy import deepcopy
import unittest

from assist_owner_receipt import LEVELS, native_tree as local_tree
from game_assist_receipt import PLACEHOLDER, choice_contract, native_tree, preview_contract, snapshot_attempts
from midi_output_receipt import STALE, STALE_HRESULT


def panel():
    rects = {
        201: [20, 14, 640, 28], 202: [20, 50, 640, 34], 203: [20, 98, 150, 24],
        204: [20, 146, 150, 24], 205: [20, 194, 150, 24],
        1001: [180, 92, 300, 28], 1002: [180, 140, 300, 28], 1003: [180, 188, 180, 28],
        1004: [20, 236, 640, 42], 1005: [20, 286, 640, 150],
        1006: [500, 460, 160, 38], 1007: [360, 460, 130, 38], 1008: [20, 460, 300, 38],
        1009: [180, 188, 300, 28], 1010: [500, 184, 160, 36],
    }
    names = {
        201: "Assist · В игре", 202: "Базовая партия.", 203: "Сложность", 204: "Уровень", 205: "Игровое окно",
        1001: "Средний", 1002: "Средний", 1003: "100%",
        1004: "На старте: ваша партия 1 из 9 нот (11.1%); сопровождение 8 (88.9%).",
        1005: "Фиксированная партия · темп 100%. Вы отправляете свои ноты, Pianino — сопровождение.",
        1006: "Подготовить", 1007: "Отмена", 1008: "Восстановить выбор",
        1009: PLACEHOLDER, 1010: "Обновить",
    }
    rows = []
    for ident, bounds in rects.items():
        role, klass, patterns = ((50003, "ComboBox", [10001, 10005]) if ident in (1001, 1002, 1003, 1009) else
                                (50000, "Button", [10000]) if ident in (1006, 1007, 1008, 1010) else
                                (50020, "Static", []))
        row = dict(automation_id=str(ident), process_id=4242, framework="Win32", parent="",
            native_window_handle=10000 + ident, runtime_id=[42, 10000 + ident],
            control_type=role, class_name=klass, name=names[ident], patterns=patterns,
            enabled=ident not in (1002, 1006, 1008), focusable=role != 50020,
            focused=False, offscreen=ident in (204, 1002, 1003, 1008), control=True, content=True,
            bounds=bounds, bounds_empty=False)
        if role == 50003:
            row["selection_names"] = [names[ident]]
        rows.append(row)
    return dict(process_id=4242, focused="1001", nodes=rows)


class Refusals(unittest.TestCase):
    def test_adaptive_preview_requires_visible_exact_ceiling_and_future_phrase_scope(self):
        nodes = native_tree(panel(), 4242)
        nodes["1001"]["selection_names"] = ["Адаптивный"]
        nodes["1002"].update(enabled=True, offscreen=False)
        nodes["204"]["offscreen"] = False
        nodes["1005"]["name"] = (
            "Адаптивная помощь · темп 100%. Меняются только будущие фразы, "
            "выше выбранного потолка сложность не поднимется.")
        preview_contract(nodes, 2, PLACEHOLDER, adaptive=True)
        for ident, field, value in (
            ("1001", "selection_names", [LEVELS[2]]),
            ("1002", "offscreen", True), ("1002", "enabled", False),
            ("1002", "selection_names", [LEVELS[4]]), ("204", "offscreen", True),
            ("1003", "selection_names", ["85%"]), ("1006", "enabled", True),
            ("1005", "name", "Адаптивная помощь · темп 100%. Меняются текущие ноты."),
        ):
            bad = deepcopy(nodes)
            bad[ident][field] = value
            with self.subTest(ident=ident, field=field), self.assertRaises(ValueError):
                preview_contract(bad, 2, PLACEHOLDER, adaptive=True)
        for ident in ("1002", "204"):
            bad = deepcopy(nodes)
            del bad[ident]
            with self.subTest(missing=ident), self.assertRaises(ValueError):
                preview_contract(bad, 2, PLACEHOLDER, adaptive=True)
        with self.assertRaises(ValueError):
            preview_contract(nodes, 2, PLACEHOLDER, adaptive=1)

    def test_adaptive_ceiling_receipt_is_independent_of_mode_and_target_inventory(self):
        result = dict(process_id=4242, api="ExpandCollapsePattern/SelectionItemPattern", automation_id="1002",
                      index=3, items=list(LEVELS), after=[LEVELS[3]])
        choice_contract(result, "1002", 3, 4242)
        for field, value in (("items", [*LEVELS, "Адаптивный"]), ("items", list(reversed(LEVELS))),
                             ("after", [LEVELS[4]]), ("automation_id", "1001"), ("index", 5)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                choice_contract(dict(result, **{field: value}), "1002", 3, 4242)

    def test_game_and_local_native_control_contracts_are_distinct(self):
        snapshot = panel()
        nodes = native_tree(snapshot, 4242)
        preview_contract(nodes, 2, PLACEHOLDER)
        with self.assertRaises(ValueError):
            local_tree(snapshot, 4242)
        for missing in ("1009", "1010", "1006", "205"):
            bad = deepcopy(snapshot)
            bad["nodes"] = [row for row in bad["nodes"] if row["automation_id"] != missing]
            with self.subTest(missing=missing), self.assertRaises(ValueError):
                native_tree(bad, 4242)

    def test_native_target_controls_require_owned_unique_handles_and_real_patterns(self):
        for field, value in (("process_id", 4243), ("control_type", 50020), ("class_name", "Static"),
                             ("framework", "WinForm"), ("parent", "forged"), ("native_window_handle", 0),
                             ("runtime_id", [1]), ("patterns", [10001]), ("enabled", 1),
                             ("selection_names", []), ("bounds", [0, 0, 0, 0])):
            snapshot = panel()
            next(row for row in snapshot["nodes"] if row["automation_id"] == "1009")[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                native_tree(snapshot, 4242)
        for field in ("native_window_handle", "runtime_id", "automation_id"):
            snapshot = panel()
            snapshot["nodes"][-1][field] = snapshot["nodes"][-2][field]
            with self.subTest(duplicate=field), self.assertRaises(ValueError):
                native_tree(snapshot, 4242)

    def test_game_preview_cannot_offer_adaptive_tempo_or_an_unselected_start(self):
        for ident, field, value in (
            ("1001", "selection_names", ["Адаптивный"]),
            ("1002", "offscreen", False), ("1002", "enabled", True),
            ("1003", "offscreen", False), ("1003", "selection_names", ["85%"]),
            ("1006", "enabled", True), ("1006", "name", "Начать"),
            ("1004", "name", "На старте: ваша партия 8 из 9 нот (88.9%); сопровождение 1 (11.1%)."),
            ("1005", "name", "Адаптивный игровой Assist готов"),
        ):
            nodes = native_tree(panel(), 4242)
            nodes[ident][field] = value
            with self.subTest(ident=ident, field=field), self.assertRaises(ValueError):
                preview_contract(nodes, 2, PLACEHOLDER)
        nodes = native_tree(panel(), 4242)
        target = "alt:V owned target · PID 1234"
        nodes["1009"]["selection_names"] = [target]
        nodes["1006"]["enabled"] = True
        preview_contract(nodes, 2, target)

    def test_selection_receipts_require_five_fixed_levels_and_one_explicit_adaptive_choice(self):
        result = dict(process_id=4242, api="ExpandCollapsePattern/SelectionItemPattern", automation_id="1001",
                      index=2, items=[*LEVELS, "Адаптивный"], after=[LEVELS[2]])
        choice_contract(result, "1001", 2, 4242)
        choice_contract(dict(result, index=5, after=["Адаптивный"]), "1001", 5, 4242)
        for field, value in (("process_id", 4243), ("api", "SendMessage"), ("index", 1),
                             ("items", list(LEVELS)), ("items", [*LEVELS, "Адаптивный", "Авто"]),
                             ("after", [LEVELS[3]])):
            bad = dict(result, **{field: value})
            with self.subTest(field=field), self.assertRaises(ValueError):
                choice_contract(bad, "1001", 2, 4242)
        target = dict(result, automation_id="1009", index=1,
                      items=[PLACEHOLDER, "alt:V own window · PID 1234"], after=["alt:V own window · PID 1234"])
        choice_contract(target, "1009", 1, 4242)
        for items in (["Automatically selected game", target["items"][1]], [PLACEHOLDER] * 66):
            with self.assertRaises(ValueError):
                choice_contract(dict(target, items=items), "1009", 1, 4242)

    def test_recovery_requires_explicit_visible_damaged_explanation(self):
        snapshot = panel()
        recovery = next(row for row in snapshot["nodes"] if row["automation_id"] == "1008")
        recovery.update(enabled=True, offscreen=False)
        with self.assertRaisesRegex(ValueError, "recovery"):
            native_tree(snapshot, 4242)
        next(row for row in snapshot["nodes"] if row["automation_id"] == "1005")["name"] += \
            " Сохранённый выбор Assist повреждён."
        # Real recovery and Cancel share a row but do not overlap.
        native_tree(snapshot, 4242)

    def test_preparation_rejects_a_visible_or_enabled_saved_review_action(self):
        snapshot = panel()
        review = deepcopy(next(row for row in snapshot["nodes"] if row["automation_id"] == "1008"))
        review.update(automation_id="1011", native_window_handle=11011, runtime_id=[42, 11011],
                      name="Открыть разбор", enabled=False, offscreen=True)
        snapshot["nodes"].append(review)
        native_tree(snapshot, 4242)
        for field, value in (("enabled", True), ("offscreen", False), ("name", "Начать")):
            bad = deepcopy(snapshot)
            bad["nodes"][-1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                native_tree(bad, 4242)

    def test_stale_read_is_retained_and_cannot_authorize_an_action_or_change_read_groups(self):
        first = dict(label="first-snapshot-0", request=dict(op="snapshot"))
        next_read = dict(label="first-snapshot-1", request=dict(op="snapshot"))
        stale = dict(ok=False, error=STALE, hresult=STALE_HRESULT)
        complete = dict(ok=True, result=panel())
        snapshot_attempts([first, next_read], [stale, complete])
        for following, reply in (
            (dict(label="invoke", request=dict(op="invoke", id="1006")), dict(ok=True, result=True)),
            (dict(label="other-snapshot-0", request=dict(op="snapshot")), complete),
            (dict(label="first-snapshot-2", request=dict(op="snapshot")), complete),
        ):
            with self.subTest(following=following["label"]), self.assertRaises(ValueError):
                snapshot_attempts([first, following], [stale, reply])
        with self.assertRaises(ValueError):
            snapshot_attempts([first], [stale])
        with self.assertRaises(ValueError):
            snapshot_attempts([first], [dict(ok=False, error="AccessDenied", hresult=STALE_HRESULT)])


if __name__ == "__main__":
    unittest.main()
