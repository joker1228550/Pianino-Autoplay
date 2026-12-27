"""Require the real U02 review before the separate destructive draft action."""
import re

from accessibility_receipt import require

CONFIRM = "controls.empty.confirm"
KEEP = "controls.empty.keep"


def clear_confirmation(nodes, assigned=None, count=None):
    require({key for key in nodes if key.startswith("controls.")} == {CONFIRM, KEEP},
            "shortcut confirmation exposes hidden editor actions")
    for ident, name in ((CONFIRM, "Убрать из черновика"), (KEEP, "Оставить назначения")):
        node = nodes[ident]
        require(node.get("name") == name and node.get("control_type") == 50000
                and node.get("enabled") is True and node.get("offscreen") is False
                and 10000 in node.get("patterns", []), "shortcut confirmation action unavailable")
        require(node.get("focused") is (ident == KEEP), "shortcut confirmation did not default to Keep")
    help_text = nodes[CONFIRM].get("help", "")
    require(isinstance(help_text, str) and help_text == nodes[KEEP].get("help"),
            "shortcut confirmation lacks the same full accessible review")
    match = re.search(r"В черновике Studio сейчас назначено: (\d+) из (\d+)\.", help_text)
    require(match is not None, "shortcut confirmation omits the exact draft count")
    actual_assigned, actual_count = map(int, match.groups())
    require(0 < actual_assigned <= actual_count <= 256
            and (assigned is None or actual_assigned == assigned)
            and (count is None or actual_count == count), "shortcut confirmation draft count differs")
    for text in ("Подтверждение уберёт все эти сочетания из черновика.",
                 "Действующие клавиши и настройки акапеллы не изменятся.",
                 "Чтобы применить пустой профиль, отдельно нажмите «Сохранить».",
                 "«Шаг назад» вернёт назначения после подтверждения."):
        require(text in help_text, "shortcut confirmation omits consequence or undo")
    return True
