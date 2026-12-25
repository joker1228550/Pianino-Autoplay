"""Build a self-contained Russian guide and a local user-observation form.

The ready binding is an input, never an output of this tool. CI results and
user-entered observations remain distinct. The generated page uses no network.
"""
import argparse
import html
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent
SCENARIOS = (
    ("launch", "Запуск через Start_Test.cmd и отдельный профиль"),
    ("dialogs", "Окна распознавания, модели и параметры; Escape и повторное открытие"),
    ("playback", "Собственный MIDI: старт, пауза, продолжение и остановка"),
    ("queue", "Очередь: переходы сохраняют выделение и фокус"),
    ("assist_setup", "Assist: пять уровней, адаптивный потолок и доли перед стартом"),
    ("assist_repeat", "Assist: F2 повторяет выбранный режим; отмена настройки сохраняет результат"),
    ("assist_review", "Assist: сохранённый разбор, упражнение и возврат к исходной попытке"),
    ("manual_no_mp3", "Игра вручную без MP3: подсказка, частичный аккорд, пауза"),
    ("manual_focus", "Ручной сеанс: Stop и уход фокуса завершают сеанс"),
    ("report", "Сохранение диагностического отчёта и журнала"),
    ("import", "Отдельная копия прежней библиотеки; исходные файлы сохранены"),
    ("midi_auto", "Автоматическая игра без MP3 в выбранном окне"),
    ("vocal_auto", "Автоматическая игра с MP3: голос до посадки, синхронизация"),
    ("vocal_manual", "Ручная игра с MP3 и выбранным виртуальным кабелем"),
    ("close", "Штатное закрытие и повторный запуск кандидата"),
)


def build(stage):
    binding = json.loads((stage / "Candidate_Binding_C4.json").read_text(encoding="utf-8"))
    assert binding["binding_state"] == "ready_for_manual_test", "Guide binding is still pending"
    assert all(binding[key]["passed"] is True
               for key in ("verified_m0", "native_assist"))
    assert binding["acceptance"]["manual_smoke"] == "not_run"
    assert binding["acceptance"]["full_tz_accepted"] is False
    commit = binding["product"]["commit"]
    portable_sha = binding["original_portable"]["sha256"]
    source = stage / "Pianino_Manual_Test_C4_RU.md"
    markdown = source.read_text(encoding="utf-8")
    assert commit in markdown and portable_sha in markdown
    assert "НЕ ПРИВЯЗАНО" not in markdown and "черновик будущей передачи" not in markdown
    pinned = {
        "product": binding["product"],
        "portable": {key: binding["original_portable"][key]
                     for key in ("filename", "bytes", "sha256", "studio_exe_sha256")},
        "verified_m0": {key: binding["verified_m0"][key] for key in ("run_id", "run_attempt", "result_sha256")},
    }
    encoded = json.dumps(pinned, ensure_ascii=False).replace("<", "\\u003c").replace(">", "\\u003e").replace("&", "\\u0026")
    choices = '<option value="not_run">Не проверено</option><option value="passed">Прошло</option><option value="failed">Сбой</option><option value="blocked">Есть препятствие</option>'
    rows = []
    for key, title in SCENARIOS:
        rows.append(f'<fieldset class="case"><legend>{html.escape(title)}</legend>'
                    f'<label for="state-{key}">Результат</label><select id="state-{key}" data-case="{key}">{choices}</select>'
                    f'<label for="note-{key}">Наблюдение, ошибка или причина пропуска</label>'
                    f'<textarea id="note-{key}" rows="2" maxlength="12000"></textarea></fieldset>')
    form = '''<section id="local-checklist" aria-labelledby="checklist-title">
<h2 id="checklist-title">Лист ручной проверки</h2>
<p>Отметьте только фактически выполненные сценарии. По умолчанию каждый пункт — «Не проверено».
Файл результата содержит ваши наблюдения; окончательная приёмка полного ТЗ проводится отдельно.</p>
<p>Отметки сохраняются в этом браузере, если доступно локальное хранилище. Перед закрытием страницы
нажмите «Сохранить результат JSON». Отчёты и журналы самого Pianino приложите отдельно.</p>
<form id="observations"><label for="environment">Windows, масштаб экрана, устройства и версия VAC</label>
<textarea id="environment" rows="2" maxlength="12000" placeholder="Например: Windows 10 x64, 125%; реальные названия устройств"></textarea>
<label for="profile">Фактический путь профиля проверенного окна</label>
<input id="profile" type="text" maxlength="2048" placeholder="D:\\Pianino_Test_C4\\Profile\\PianinoStudio\\NeonPreview">
<label for="general">Дата проверки, общие замечания и имена приложенных отчётов</label>
<textarea id="general" rows="3" maxlength="24000"></textarea>''' + ''.join(rows) + '''
<div class="actions"><button id="export-result" type="button">Сохранить результат JSON</button>
<button id="print-guide" type="button">Печать инструкции и отметок</button></div>
<p id="form-status" role="status" aria-live="polite">Все пункты ещё не проверены.</p></form></section>'''
    script = '''<script>
"use strict";
(() => {
  const binding = __BINDING__;
  const cases = __CASES__;
  const storageKey = "pianino-manual-observations:" + binding.product.commit;
  const statuses = new Set(["not_run", "passed", "failed", "blocked"]);
  const status = document.getElementById("form-status");
  const fields = ["environment", "profile", "general"];
  const get = id => document.getElementById(id);
  function collect() {
    const result = {schema: "pianino.manual-user-observations.v1", binding,
      saved_at_utc: new Date().toISOString(), timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
      full_tz_accepted: false, observation_scope: "user_entered_manual_observations",
      observations: cases.map(([id, title]) => ({id, title,
        status: get("state-" + id).value, note: get("note-" + id).value}))};
    fields.forEach(id => { result[id] = get(id).value; });
    return result;
  }
  try {
    const old = JSON.parse(localStorage.getItem(storageKey) || "null");
    if (old && old.schema === "pianino.manual-user-observations.v1"
        && old.binding?.product?.commit === binding.product.commit
        && old.binding?.portable?.sha256 === binding.portable.sha256) {
      fields.forEach(id => { if (typeof old[id] === "string") get(id).value = old[id].slice(0, get(id).maxLength); });
      if (Array.isArray(old.observations)) for (const row of old.observations) {
        if (!row || !cases.some(([id]) => id === row.id) || !statuses.has(row.status)) continue;
        get("state-" + row.id).value = row.status;
        if (typeof row.note === "string") get("note-" + row.id).value = row.note.slice(0, 12000);
      }
      status.textContent = "Восстановлены отметки для этой сборки из этого браузера.";
    }
  } catch (_) { status.textContent = "Локальное сохранение недоступно. Сохраните результат JSON перед закрытием."; }
  get("observations").addEventListener("submit", event => event.preventDefault());
  get("observations").addEventListener("input", () => {
    try { localStorage.setItem(storageKey, JSON.stringify(collect())); status.textContent = "Отметки сохранены в этом браузере."; }
    catch (_) { status.textContent = "Отметки остаются на странице. Сохраните результат JSON перед закрытием."; }
  });
  get("export-result").addEventListener("click", () => {
    const result = collect();
    const url = URL.createObjectURL(new Blob([JSON.stringify(result, null, 2) + "\\n"], {type: "application/json;charset=utf-8"}));
    const link = document.createElement("a"); link.href = url;
    link.download = "Pianino_Manual_Result_" + binding.product.commit.slice(0, 8) + "_" + new Date().toISOString().slice(0, 10) + ".json";
    document.body.append(link); link.click(); link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    status.textContent = "Файл результата подготовлен. Сохраните его вместе с отчётами и журналами Pianino.";
  });
  get("print-guide").addEventListener("click", () => window.print());
})();
</script>'''.replace("__BINDING__", encoded).replace("__CASES__", json.dumps(SCENARIOS, ensure_ascii=False))
    destination = stage / "Pianino_Manual_Test_C4_RU.html"
    assert not destination.exists(), "Guide output already exists"
    with tempfile.TemporaryDirectory(prefix="pianino-guide-") as temporary:
        footer = Path(temporary) / "form.html"
        footer.write_text(form + script, encoding="utf-8")
        subprocess.run(["pandoc", str(source), "--standalone", "--embed-resources", "--toc", "--toc-depth=2",
                        "--metadata=lang:ru-RU", "--metadata=pagetitle:Pianino — инструкция ручной проверки",
                        "--css", str(ROOT / "guide.css"), "--include-after-body", str(footer),
                        "--output", str(destination)], check=True)
    print(json.dumps({"file": str(destination), "bytes": destination.stat().st_size,
                      "product_commit": commit, "scenarios": len(SCENARIOS),
                      "manual_results_default": "not_run", "full_tz_accepted": False}, ensure_ascii=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", type=Path, required=True)
    build(parser.parse_args().stage.resolve(strict=True))
