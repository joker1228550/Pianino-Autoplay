"""Russian R2 manual instructions and an offline, initially unrun observation form.

Only the gated assembler calls documents(). This module does not bind CI,
create a candidate or promote a user's observations to product acceptance.
"""
import html
import json
from pathlib import Path

FALSE_FLAGS = ("physical_keyboard_verified", "physical_game_verified", "physical_audio_verified",
               "physical_skill_assessment", "full_m0_verified", "production_acceptance",
               "t18_accepted", "t24_accepted", "t34_accepted", "t43_accepted", "p09_accepted", "full_tz_accepted")

SCENARIOS = (
    ("isolated_launch", "Запуск через Start_Test.cmd и отдельный профиль"),
    ("home_navigation", "Главная и восемь разделов меню"),
    ("automatic", "Автоматический режим: подготовка, старт, пауза и Stop"),
    ("semi_choices", "Полуавтомат: пять уровней, адаптивный потолок, скорость и отмена"),
    ("measured_profile", "Мой профиль: измерение и явное применение совместимого Skill"),
    ("retained_take", "Смена режима сохраняет прежнюю попытку и её разбор"),
    ("earned_offer", "Заработанное повышение: предпросмотр, отмена и подготовка без старта"),
    ("restart", "Повторный запуск сохраняет следующий Assist и Skill без автозапуска"),
    ("mapping", "Несовместимая раскладка не подменяет профиль и прошлый результат"),
    ("learning_tabs", "Обучение: Мой профиль, Упражнения, Разбор, История и рекорды"),
    ("exercise", "Упражнение: явный старт, пауза, Stop и возврат"),
    ("saved_review", "Сохранённый разбор, повтор и возврат к исходной попытке"),
    ("manual", "Ручной режим и подсказка последовательных аккордов без MP3"),
    ("compact", "Компактное окно, масштаб Windows и доступность действий"),
    ("physical_audio", "Физический звук и выбранное устройство"),
    ("game", "Игра и виртуальный кабель: отдельная проверка известных ограничений"),
    ("close_report", "Штатное закрытие, диагностический отчёт и результат проверки"),
)


def sections(binding):
    product, portable = binding["product"], binding["original_portable"]
    run = binding["github"]["run"]
    return (
        ("Перед началом", (
            "Это кандидат Pianino Studio 3.18.7 по утверждённому интерфейсу R2. Автоматическая проверка подтвердила ограниченный обычный маршрут Windows и независимое чтение тех же байтов в Linux. Она не заменяет вашу проверку клавиатуры, звука, игры и всего ТЗ.",
            "Все сценарии ручной проверки ниже изначально имеют статус «Не проверено». Отмечайте только то, что вы действительно выполнили. Если нет нужного устройства, игры или своего входного файла, укажите причину пропуска.",
            "Полностью распакуйте Pianino_Test_R2 в новую отдельную папку. Рядом с Start_Test.cmd должны находиться App, Profile, Imported и Evidence. Не запускайте программу внутри ZIP. Папки Profile, Imported и Evidence поставляются пустыми.",
            "Запускайте Start_Test.cmd. Он задаёт LOCALAPPDATA и APPDATA только для этого процесса и открывает App/Pianino_Studio.exe без дополнительных режимов проверки. Рабочие настройки появятся в Profile/PianinoStudio/NeonPreview. Для первого окна MIDI, прежняя установка и модели распознавания не нужны.",
            "Исходный код передаётся отдельным полным архивом, имя и SHA-256 которого приведены в Candidate_Binding_R2.json. Он не нужен для обычного запуска. Из-за сохранения проверенного launcher в одном его сообщении об ошибке осталось техническое имя Pianino_Manual_Test_C4_RU.md; этот файл в комплекте направляет к данной инструкции R2.",
        )),
        ("Главная, меню и три режима", (
            "После запуска откройте меню. Проверьте восемь разделов: Студия, Обучение, Каталог MIDI, Каталог нот, Импорт, Аудио → MIDI, Настройки и Помощь. Переходы и выбор режима сами по себе не должны включать воспроизведение.",
            "Проверьте общую шапку: Звук, Управление и уведомления находятся в одних местах на Главной, в Студии и Обучении. Откройте Звук и Управление, затем отмените изменения; закройте центр уведомлений. Возврат должен сохранить выбранную композицию и готовую попытку без старта. Во время исполнения настройки звука и управления недоступны. Команды библиотеки и ручного режима находятся в строках своих разделов.",
            "В Студии откройте «Ещё» → «Подготовка к игре». В настройке должны быть доступны «Калибровка» и «Запуск в игре», а после возврата — «Акапелла и запуск» и «Что изменилось». На этой проверке только открывайте разделы и возвращайтесь назад. Исходная композиция и готовая попытка сохраняются; запуск в игре проверяется отдельно по разделу P09.",
            "Добавьте через библиотеку свой короткий MIDI или другой собственный поддерживаемый музыкальный материал. При проверке используйте копию; сохраните исходный файл и сравните его после работы. Полный музыкальный каталог в этот тестовый комплект не входит.",
            "В Студии по очереди выберите Автоматически, Полуавтоматически и Вручную. Убедитесь, что выбранный режим виден и действия соответствуют ему. В автоматическом режиме явно нажмите старт, затем проверьте паузу, продолжение и Stop на собственном файле.",
            "В полуавтомате откройте настройку следующего исполнения. Проверьте все пять фиксированных уровней и адаптивный режим с доступным потолком, скорость, количество нот вашей партии и сопровождения. Подготовить создаёт готовую попытку; звук начинается только после отдельного старта. Отмена оставляет текущую попытку без замены.",
            "В Студии подпись «Сейчас» показывает помощь, уровень и скорость текущей подготовленной попытки. Отдельный следующий профиль относится к новой подготовке. Изменение сохранённого выбора или отмена настроек не должны переписывать подпись и результат старой попытки; учебный фрагмент помечается отдельно.",
            "После уверенного завершения адаптивной попытки может появиться «Показать» с названием следующего уровня. Для короткого фрагмента нужны две сопоставимые уверенно сыгранные завершённые попытки; при одинаковых партиях, остановке или недостаточном результате предложения быть не должно. Откройте предпросмотр: он показывает прежнее и новое число нот человека и долю сопровождения. Сначала отмените — завершённый результат и сохранённый разбор должны остаться прежними. Откройте снова и явно нажмите «Подготовить»: новая попытка должна быть готова, без звука и без автоматического старта. Обычный повтор без принятия предложения сохраняет прежний выбранный уровень.",
            "Ручной режим проверьте отдельно без MP3. При неполном аккорде подсказка должна ждать оставшиеся нужные клавиши. Для следующего аккорда нужна новая последовательность нажатий; один считанный набор клавиш не должен пропускать несколько последовательных позиций. Пауза, Stop и уход фокуса не должны оставлять зажатые ноты.",
        )),
        ("Мой профиль и сохранение следующего Assist", (
            "Откройте Обучение → Мой профиль. Выполните доступную оценку либо выберите ранее сохранённый совместимый профиль. Проверьте показатели и раскладку, затем явно примените профиль. В автоматической CI-проверке использован синтетический профиль: реальные способности пользователя ею не измерялись.",
            "Подготовьте полуавтоматическую попытку с выбранным профилем и выполните короткий фрагмент. Сохраните разбор. Его партия, оценка и параметры относятся к этой попытке и не должны измениться после выбора другого профиля или настроек следующего старта.",
            "Переключитесь в автоматический режим и вернитесь в полуавтомат. Совместимая текущая попытка может восстановиться вместе с её прежним результатом; это ожидаемое поведение. Для новой попытки откройте настройку явно. Убедитесь, что выбранный профиль не исчез, укажите уровень, скорость и подсказки, затем нажмите Подготовить.",
            "Закройте окно штатно и снова запустите тот же Start_Test.cmd из той же папки. Главная должна открыться без воспроизведения и без автоматического запуска старой попытки. Снова выберите свой файл и совместимую раскладку, откройте полуавтоматическую настройку. Последние сохранённые параметры и выбранный Skill должны остаться. Старый разбор должен открываться с прежними результатами.",
            "Проверьте другую раскладку, несовместимую с измеренным профилем. Программа должна объяснить несовместимость и отказаться готовить такую партию; она не должна сама подменять раскладку, делать профиль базовым или менять старую оценку. Верните совместимую раскладку и повторите подготовку.",
            "Настройки следующего Assist сохраняются в assist-settings.v1 внутри рабочего профиля. При отказе записи или повреждённом файле ожидается понятное сообщение и сохранение прежней попытки. Не удаляйте этот файл для обычной проверки перезапуска и не переносите его между разными тестовыми папками.",
        )),
        ("Четыре страницы обучения", (
            "Откройте по очереди Мой профиль, Упражнения, Разбор, История и рекорды. Проверьте выделение активной страницы, читаемые подписи и соответствующее содержимое. Существующие результаты должны использоваться по своему назначению, без выдуманных завершённых занятий.",
            "На странице Упражнения выберите фрагмент, руку, скорость, цель и отсчёт в доступных элементах. Сам выбор ничего не проигрывает. Явно начните, приостановите или остановите упражнение и вернитесь к исходной попытке. Проверьте, что остановленное упражнение не стало завершённым само по себе.",
            "На странице Разбор откройте сохранённый результат, подготовьте повтор проблемного фрагмента и вернитесь к исходному разбору. Проверьте неизменность сохранённых показателей и исходной партии. В Истории и рекордах откройте доступную запись; отсутствие результатов у нового профиля должно быть понятно.",
            "Сужайте окно примерно до 880×520 клиентских точек и проверьте компактное меню. Проверьте также ваш обычный масштаб Windows. Элементы, вкладки и кнопки должны оставаться различимыми и доступными; длинный текст не должен скрывать важные действия.",
        )),
        ("Границы проверки P09, звука и игры", (
            "Этот набор подтверждает локальную полуавтоматическую подготовку и обычный интерфейс. Адаптивный Assist для игрового SendInput в эту реализацию не включён. Не считайте успешный локальный запуск доказательством работы полуавтомата в игре.",
            "Проверка ручной подсказки без MP3 отдельно покрывает последовательность позиций и обработку нажатий. Она не подтверждает весь P09, посадку в игре, запуск вокала до посадки, физическую синхронизацию MP3 или работу виртуального аудиокабеля. Эти сценарии требуют собственных отдельных наблюдений с указанной игрой, устройством и способом подключения.",
            "Если проверяете игру, выбирайте реальное окно явно и записывайте фактический маршрут. Если нужный режим пока недоступен, отметьте «Есть препятствие» и сообщение программы. Автоматические результаты R2 не превращаются в physical_input, physical_sound, physical_game или full_tz_accepted.",
            "Проверьте звук на своём выбранном выходе и обычной громкости. Зафиксируйте названия устройств, версию Windows, масштаб экрана и при наличии версию виртуального кабеля. Физическая оценка навыка, T18, T24, T34, T43, P09 и всё ТЗ остаются непринятыми до отдельной фактической проверки.",
        )),
        ("Как передать результат", (
            "Откройте Pianino_Manual_Test_R2_RU.html в браузере. Для выполненных сценариев выберите «Прошло», «Сбой» или «Есть препятствие» и добавьте короткое наблюдение. Невыполненные оставьте «Не проверено». В этой форме нет автоматического повышения приёмки.",
            "Нажмите «Сохранить результат JSON» перед закрытием страницы и положите файл в Evidence. Приложите диагностический отчёт Pianino, важные журналы и при необходимости снимок экрана. Опишите шаги, ожидаемое поведение и фактический результат, укажите имя вашего входного файла без необходимости пересылать саму музыку.",
            "Форма работает локально без сети и не отправляет данные автоматически. Отметки остаются только на открытой странице до экспорта JSON. В исходном комплекте Evidence пустая; ваши материалы появляются там после проверки.",
        )),
        ("Точная проверяемая сборка", (
            "Commit продукта: " + product["commit"],
            "Git tree: " + product["tree"],
            "Оригинальный Portable: " + portable["filename"],
            "SHA-256 Portable: " + portable["sha256"],
            f'GitHub R2 run: {run["id"]}, attempt: {run["run_attempt"]}; native и readback завершены успешно.',
            "Проверка: result-native.json, result-linux.json и новое независимое чтение исходной artifact совпали по байтам. Подробности сохранены рядом в Automation_Readback_R2.json и Automation_GitHub_R2.json.",
            "Статус комплекта: готов к ручной проверке; manual_smoke=not_run; full_m0_verified=false; physical_keyboard_verified=false; physical_game_verified=false; physical_audio_verified=false; full_tz_accepted=false.",
        )),
    )


def observation_form(binding):
    pinned = {key: binding[key] for key in ("product", "original_portable", "automation", "acceptance")}
    pinned["github_run"] = binding["github"]["run"]
    encoded = json.dumps(pinned, ensure_ascii=False).replace("<", "\\u003c").replace(">", "\\u003e").replace("&", "\\u0026")
    choices = '<option value="not_run">Не проверено</option><option value="passed">Прошло</option><option value="failed">Сбой</option><option value="blocked">Есть препятствие</option>'
    rows = []
    for key, title in SCENARIOS:
        rows.append(f'<fieldset class="case"><legend>{html.escape(title)}</legend>'
                    f'<label for="state-{key}">Результат</label><select id="state-{key}" data-case="{key}">{choices}</select>'
                    f'<label for="note-{key}">Наблюдение, ошибка или причина пропуска</label>'
                    f'<textarea id="note-{key}" rows="2" maxlength="12000"></textarea></fieldset>')
    form = '''<section id="local-checklist"><h2>Лист ручной проверки</h2>
<p>Все пункты изначально не проверены. Сохраните JSON перед закрытием: страница не отправляет и не сохраняет отметки автоматически.</p>
<form id="observations"><label for="environment">Windows, масштаб, устройства, игра и версия виртуального кабеля</label>
<textarea id="environment" rows="2" maxlength="12000"></textarea>
<label for="profile">Фактический путь профиля</label><input id="profile" type="text" maxlength="2048">
<label for="general">Дата, общие замечания и имена приложенных отчётов</label><textarea id="general" rows="3" maxlength="24000"></textarea>'''
    form += ''.join(rows) + '''<div class="actions"><button id="export-result" type="button">Сохранить результат JSON</button>
<button id="print-guide" type="button">Печать инструкции и отметок</button></div>
<p id="form-status" role="status" aria-live="polite">Все пункты ещё не проверены.</p></form></section>'''
    script = '''<script>
"use strict";
(() => {
  const binding = __BINDING__;
  const cases = __CASES__;
  const get = id => document.getElementById(id);
  get("observations").addEventListener("submit", event => event.preventDefault());
  get("export-result").addEventListener("click", () => {
    const result = {schema: "pianino.manual-r2.user-observations.v1", binding,
      observation_scope: "user_entered_manual_observations", saved_at_utc: new Date().toISOString(),
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone, acceptance: binding.acceptance,
      observations: cases.map(([id, title]) => ({id, title, status: get("state-" + id).value, note: get("note-" + id).value}))};
    ["environment", "profile", "general"].forEach(id => { result[id] = get(id).value; });
    const url = URL.createObjectURL(new Blob([JSON.stringify(result, null, 2) + "\\n"], {type: "application/json;charset=utf-8"}));
    const link = document.createElement("a"); link.href = url;
    link.download = "Pianino_Manual_Result_R2_" + binding.product.commit.slice(0, 8) + "_" + new Date().toISOString().slice(0, 10) + ".json";
    document.body.append(link); link.click(); link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    get("form-status").textContent = "Результат подготовлен. Сохраните его в Evidence вместе с отчётами Pianino.";
  });
  get("print-guide").addEventListener("click", () => window.print());
})();
</script>'''.replace("__BINDING__", encoded).replace("__CASES__", json.dumps(SCENARIOS, ensure_ascii=False))
    return form + script


def documents(binding):
    if binding.get("schema") != "pianino.manual-r2.binding.v1" or binding.get("binding_state") != "ready_for_manual_test":
        raise ValueError("Only a bound R2 candidate can generate a guide")
    acceptance = binding.get("acceptance", {})
    if (binding.get("automation", {}).get("native_linux_fresh_same_bytes") is not True
            or binding.get("automation", {}).get("passed") is not True
            or set(acceptance) != {"manual_smoke", *FALSE_FLAGS}
            or acceptance.get("manual_smoke") != "not_run"
            or any(acceptance.get(key) is not False for key in FALSE_FLAGS)
            or binding.get("manual_observations") != {name: "not_run" for name, _ in SCENARIOS}):
        raise ValueError("R2 guide cannot substitute missing automation or promote acceptance")
    title = "Pianino Studio R2 — ручная проверка кандидата"
    markdown = ["# " + title, ""]
    body = ["<h1>" + html.escape(title) + "</h1>"]
    for heading, paragraphs in sections(binding):
        markdown.extend(["## " + heading, "", *[paragraph + "\n" for paragraph in paragraphs]])
        body.append("<section><h2>" + html.escape(heading) + "</h2>")
        body.extend("<p>" + html.escape(paragraph) + "</p>" for paragraph in paragraphs)
        body.append("</section>")
    css = (Path(__file__).resolve().parent / "guide.css").read_text(encoding="utf-8")
    page = ('<!doctype html><html lang="ru"><head><meta charset="utf-8">'
            '<meta name="viewport" content="width=device-width, initial-scale=1">'
            '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; '
            'script-src \'unsafe-inline\'; connect-src \'none\'; form-action \'none\'; base-uri \'none\'">'
            '<title>' + html.escape(title) + '</title><style>' + css + '</style></head><body>'
            + ''.join(body) + observation_form(binding) + '</body></html>\n')
    layout = ("# Pianino Test R2 — состав комплекта\n\n"
              "Запуск: Start_Test.cmd. Инструкция и локальная форма: Pianino_Manual_Test_R2_RU.html.\n\n"
              "- App: ровно 15 исходных файлов проверенного Portable, без изменения байтов.\n"
              "- Profile: пустой отдельный корень LOCALAPPDATA/APPDATA; заполняется самим приложением.\n"
              "- Imported: пустая папка для ваших копий входных материалов.\n"
              "- Evidence: пустая папка для ваших наблюдений, диагностических отчётов и снимков.\n"
              "- Candidate_Binding_R2.json: точные product/run/artifact/Portable/source identities.\n"
              "- Automation_Readback_R2.json и Automation_GitHub_R2.json: автоматическое доказательство ограниченного R2 scope.\n"
              "- App_Manifest_R2.json и Source_Readback_R2.json: исходные байты приложения и полного source ZIP.\n\n"
              "Полный source ZIP передаётся отдельно. Служебное имя Pianino_Manual_Test_C4_RU.md сохранено только для неизменного launcher и направляет к R2.\n\n"
              "Ручные и физические сценарии ещё не выполнены. Полный M0 и всё ТЗ не объявлены принятыми.\n")
    redirect = ("# Инструкция этого комплекта — R2\n\n"
                "Откройте [Pianino_Manual_Test_R2_RU.html](Pianino_Manual_Test_R2_RU.html) "
                "или [Pianino_Manual_Test_R2_RU.md](Pianino_Manual_Test_R2_RU.md).\n\n"
                "Это техническое имя сохранено для байтовой неизменности Start_Test.cmd. "
                "Комплект относится к R2; историческая приёмка C4 сюда не переносится.\n")
    return {"Pianino_Manual_Test_R2_RU.md": ("\n".join(markdown) + "\n").encode("utf-8"),
            "Pianino_Manual_Test_R2_RU.html": page.encode("utf-8"),
            "Pianino_Manual_Test_C4_RU.md": redirect.encode("utf-8"),
            "README_KIT_LAYOUT_R2.md": layout.encode("utf-8")}
