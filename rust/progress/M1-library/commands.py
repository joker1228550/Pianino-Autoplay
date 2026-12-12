"""Reconcile the original 41 command IDs with the actual M1.40 Windows run."""
import json
from pathlib import Path
import sys

root = Path(__file__).resolve().parent
source = json.loads((root / "../../baseline/commands.json").read_text(encoding="utf-8"))
proof = json.loads((root / "../M1-selection/checkpoint.json").read_text(encoding="utf-8"))
checks = {c["step"]: c["value"] for key in ["library_checks", "workspace_checks"]
          for c in proof[key]}
assert [x["id"] for x in source["items"]] == list(range(1, 42))
assert proof["library"]["before_removal_sha256"] == proof["library"]["after_undo_sha256"]
assert proof["library"]["before_removal_sha256"] == proof["library"]["after_rejection_sha256"]
assert proof["workspace"]["source_sha256"] == proof["workspace"]["exported_midi_sha256"]
# Only report a route when the corresponding runtime checks are present.
paths = {
    1: ("Сценарий", "Enter на MIDI, кнопка на старой партии, Enter на TXT. Нет автозапуска.",
        {"Library six original notes": 6, "Library legacy attacks": 2,
         "Library independent text": 1, "Library no implicit playback": 0}),
    2: ("Сценарий", "Новое название найдено после перезапуска. Имя исходного файла сохранено.",
        {"Library rename committed": 0, "Library alias survived restart single match": 1}),
    3: ("Часть", "Есть отказ при отсутствии файла и повторная привязка через добавление. Отдельный поиск пути открыт.",
        {"Library Missing refuses stale open": 1, "Library Changed refuses stale open": 1}),
    4: ("Сценарий", "После второго нажатия из трёх строк осталась одна. Источники на месте.",
        {"Library removal requires confirmation": 3, "Library removed exactly two": 1}),
    5: ("Сценарий", "После перезапуска восстановлена группа и совпали все байты индекса.",
        {"Library undo after restart": 1, "Library both rows restored": 3}),
    7: ("Часть", "Восстановлена отдельная копия из истории. Возврат студии после очереди открыт.",
        {"History newer text brought back": 0, "History return to original six notes": 6}),
    20: ("Сценарий", "Отметка сохранилась после повторного открытия, фильтр оставил одну строку.",
         {"Library favorites filter": 1, "Library favorite persisted": 1}),
    26: ("Сценарий", "Группа сохраняется при сортировке. Скрытые записи исключены.",
         {"Library select all visible songs": 3, "Library second select all clears group": 0,
          "Library group survives return to insertion order": 3,
          "Library recheck visible only for архив": 0, "Library recheck visible only for янтарный": 1}),
    27: ("Сценарий", "Общий сброс очищает оба фильтра даже при отсутствии результатов.",
         {"Library inactive reset retains selected group": 3, "Library Esc retains favorites": 1,
          "Library one click clears both filters for янтарный": 3,
          "Library one click clears both filters for архив": 3, "Library one selection after clearing архив": 1}),
    39: ("Часть", "Проверен отказ всей группы при ошибке. Ручной выбор в Проводнике открыт.",
         {"Library import error shown in Russian without technical English": 1,
          "Library invalid batch reports error": 1, "Library valid prefix not searchable": 0}),
    40: ("Часть", "Из папки приняты три уникальные записи. Путь передан стендом.",
         {"Library three distinct inputs": 3, "Library no duplicate rows": 3}),
}
lines = [
    "# M1.40 · Сверка действий «Моей музыки»",
    "",
    "[Исходные ID](../../baseline/commands.json) · [Оконный протокол](../M1-selection/checkpoint.json) · [Масштабирование](scale/README.md)",
    "",
    "«Сценарий» означает проверку указанного действия в окне. «Часть» отмечает неполный путь. "
    "«Открыто» означает, что проверка команды в контексте библиотеки ещё нужна. Обычный транспорт "
    "студии и сравнение байтов при импорте не подтверждают переходы в очереди и поиск одинаковых клавиатурных партий.",
    "",
    "Ни один из статусов сам по себе не подтверждает равенство всех меню, доступности и назначений. "
    "Для сверки с исходным реестром и протоколом выполните `python3 -B progress/M1-library/commands.py` из каталога rust.",
    "",
    "| ID | Действие | Проверка | Наблюдение |",
    "|---:|---|---|---|",
]
for item in source["items"]:
    i = item["id"]
    status, summary, required = paths.get(i, ("Открыто", "—", {}))
    for step, expected in required.items():
        if checks.get(step) != expected:
            raise ValueError((i, step, checks.get(step), expected))
    lines.append(f"| {i} | {item['action_ru']} | {status} | {summary} |")
out = root / "commands.md"
result = "\n".join(lines) + "\n"
if sys.argv[1:] == ["--write"]:
    out.write_text(result, encoding="utf-8")
elif out.read_text(encoding="utf-8") != result:
    raise ValueError("Command coverage table differs")
print("Verified 41 command IDs and", sum(len(a[2]) for a in paths.values()), "runtime observations")
