"""Refusal controls for clear confirmation; these are not native evidence."""
from copy import deepcopy
import unittest

from shortcut_confirmation_receipt import CONFIRM, KEEP, clear_confirmation


def confirmation():
    review = ("В черновике Studio сейчас назначено: 3 из 73. "
              "Подтверждение уберёт все эти сочетания из черновика. "
              "Действующие клавиши и настройки акапеллы не изменятся. "
              "Чтобы применить пустой профиль, отдельно нажмите «Сохранить». "
              "«Шаг назад» вернёт назначения после подтверждения.")
    return {ident: dict(name=name, control_type=50000, enabled=True, offscreen=False,
                       focused=ident == KEEP, patterns=[10000], help=review)
            for ident, name in ((CONFIRM, "Убрать из черновика"), (KEEP, "Оставить назначения"))}


class ShortcutConfirmationControls(unittest.TestCase):
    def test_review_requires_exact_count_consequences_and_separate_default_keep(self):
        clear_confirmation(confirmation(), 3, 73)
        for change in (
                lambda nodes:nodes.update({"controls.save": {}}),
                lambda nodes:nodes[KEEP].update(focused=False),
                lambda nodes:nodes[CONFIRM].update(focused=True),
                lambda nodes:nodes[CONFIRM].update(enabled=False),
                lambda nodes:nodes[CONFIRM].update(offscreen=True),
                lambda nodes:nodes[CONFIRM].update(patterns=[]),
                lambda nodes:nodes[CONFIRM].update(name="Убрать все"),
                lambda nodes:nodes[CONFIRM].update(help="3 из 73"),
                lambda nodes:[node.update(help=node["help"].replace("3 из 73", "4 из 73")) for node in nodes.values()],
                lambda nodes:[node.update(help=node["help"].replace("из 73", "из 72")) for node in nodes.values()],
                lambda nodes:[node.update(help=node["help"].replace("Действующие клавиши и настройки акапеллы не изменятся.", "")) for node in nodes.values()],
                lambda nodes:[node.update(help=node["help"].replace("«Шаг назад» вернёт назначения после подтверждения.", "")) for node in nodes.values()]):
            altered = deepcopy(confirmation())
            change(altered)
            with self.assertRaises(ValueError):
                clear_confirmation(altered, 3, 73)

    def test_stale_ordinary_editor_and_missing_cancel_are_not_a_confirmation(self):
        for nodes in ({"controls.empty": {}}, {}, {CONFIRM: confirmation()[CONFIRM]}):
            with self.assertRaises(ValueError):
                clear_confirmation(nodes)


if __name__ == "__main__":
    unittest.main()
