# Отдельный комплект ручной проверки R2

`assemble_r2_candidate.py` создаёт комплект только после успешного actual Windows маршрута R2 и независимого Linux readback той же поставки. Исторические `assemble_candidate.py`, C4/M0 receipts и их тесты не меняются. Прохождение ограниченного R2 маршрута не означает прохождение полного M0, физических сценариев или всего ТЗ.

## Обязательные исходные данные

- Точный checkout product commit, на котором завершился `.github/workflows/pianino-unified-r2.yml`. `HEAD`, git tree и замороженные файлы reader должны совпадать с этим commit. Изменённые tracked файлы и незакоммиченные файлы, способные подменить импорт Python reader, запрещены.
- Оригинальный скачанный ZIP artifact `pianino-unified-r2-RUN-ATTEMPT`, включая Portable, App, исходные native наблюдения, PNG и `result-native.json`.
- Оригинальный скачанный ZIP artifact `pianino-unified-r2-readback-RUN-ATTEMPT`, содержащий ровно `result-linux.json`.
- Отдельно сохранённые фактические metadata GitHub API для точного run attempt, двух jobs и обеих artifacts. Их digest и размер проверяются по оригинальным скачанным ZIP. Собранный envelope не является самостоятельным свидетельством работы приложения: assembler заново читает все native evidence через замороженный reader.
- Полный source ZIP того же product commit с префиксом `Pianino_Studio_3.18.7_R2_Source/`. Проверяются полный git inventory, каждый blob и commit comment; одного CRC или SHA метаданных недостаточно.

Не использовать artifacts неудачных попыток и не формировать `passed` вручную. Для нового успешного run заново получить metadata; не переносить IDs и SHA из прежнего кандидата. Native и Linux jobs должны оба иметь `status=completed`, `conclusion=success`. Ручные наблюдения не служат заменой этой автоматической предпосылке.

## Формат сохранённых API metadata

Envelope `github-r2-delivery-api.json` имеет строго следующую структуру. Все значения берутся из реальных GitHub API ответов; обозначения в таблице — имена полей, не значения для готовой поставки.

| Поле | Содержимое |
|---|---|
| `schema` | `pianino.unified-r2.delivery-api.v1` |
| `repository` | `joker1228550/Pianino-Autoplay` |
| `run` | `id`, `run_attempt`, `head_sha`, `tree_id`, `path`, `status`, `conclusion`, `repository`, `head_repository` |
| `jobs` | Две записи `{id, name, status, conclusion}`: точные jobs `native` и `readback` |
| `artifacts` | Объект с ключами `native` и `readback` |
| Каждая artifact | `id`, `name`, `size_in_bytes`, `digest`, `expired`, `workflow_run` |
| `workflow_run` | `{id, head_sha}`, совпадающие с product run |

`run.tree_id` берётся из `head_commit.tree_id`, repository strings — из соответствующих API объектов. `digest` должен быть фактическим `sha256:...`, `expired` — `false`. Имена artifacts включают точный run ID и attempt. Все IDs и размеры — целые положительные числа. Чужая workflow, другой attempt, неполный/неуспешный job, просроченная artifact или отличающиеся байты приводят к отказу.

Источники metadata: endpoint run attempt, endpoint jobs того же attempt и metadata обеих artifacts из этого run. Скачивать нужно обе исходные artifacts по подтверждённым artifact IDs. Assembler не вызывает сеть и не заменяет отсутствующий API ответ самостоятельно вычисленным digest.

## Подготовка source и сборка

Если после product freeze появились только новые инструменты передачи, оставьте продукт в отдельном чистом checkout точного commit. Новый assembler можно запускать из текущего рабочего репозитория, передав `--repository` с этим checkout. Старый product reader сам проверит свой `HEAD` и source closure.

```bash
git -C "$PIANINO_PRODUCT_ROOT" archive --format=zip \
  --prefix=Pianino_Studio_3.18.7_R2_Source/ \
  --output="$PIANINO_DELIVERY_ROOT/Pianino_Studio_3.18.7_R2_Source.zip" \
  "$PIANINO_PRODUCT_COMMIT"

python -B manual-kit/assemble_r2_candidate.py \
  --repository "$PIANINO_PRODUCT_ROOT" \
  --api "$PIANINO_EVIDENCE_ROOT/github-r2-delivery-api.json" \
  --native-artifact "$PIANINO_EVIDENCE_ROOT/native-artifact.zip" \
  --linux-artifact "$PIANINO_EVIDENCE_ROOT/readback-artifact.zip" \
  --source "$PIANINO_DELIVERY_ROOT/Pianino_Studio_3.18.7_R2_Source.zip" \
  --output "$PIANINO_DELIVERY_ROOT/Pianino_Studio_3.18.7_R2_Manual_Test.zip"
```

Папка результата должна существовать, а output ZIP и его `.part` — отсутствовать. Если source ZIP содержит export-ignore пропуски или дополнительные файлы, сборка откажет: архив обязан содержать весь committed inventory. Передача пользователю состоит из двух файлов: manual-test ZIP и отдельного полного source ZIP. Исходные downloaded artifacts сохраняются в evidence разработчика; в комплект их содержимое не копируется целиком.

Assembler безопасно распаковывает artifacts во временные папки с ограничениями размера и имён, запускает **только Python verify** из точного product checkout и сравнивает три JSON побайтно: actual native, Linux и свежее чтение. Windows EXE, игра, музыка и любые файлы кода из artifact не запускаются. Затем проверяются обычный fifteen-file Portable, полный source ZIP и оригинальный `Start_Test.cmd`.

## Состав готового комплекта

| Путь | Назначение |
|---|---|
| `Pianino_Test_R2/Start_Test.cmd` | Неизменный обычный launcher; только изоляция APPDATA/LOCALAPPDATA и обычный старт |
| `App/` | Ровно 15 byte-identical файлов проверенного Portable |
| `Profile/`, `Imported/`, `Evidence/` | Явно присутствуют в ZIP и пусты |
| `Pianino_Manual_Test_R2_RU.md`, `.html` | Русские шаги Home, трёх режимов, четырёх страниц Learning, Skill retention и P09 limitations |
| `Pianino_Manual_Test_C4_RU.md` | Короткое направление к R2 для прежнего технического имени в неизменном launcher |
| `Candidate_Binding_R2.json` | Product, exact run/artifacts, Portable, source и непринятая ручная часть |
| `App_Manifest_R2.json` | Все 15 файлов, размеры и hashes |
| `Automation_Readback_R2.json`, `Automation_GitHub_R2.json` | Успешный ограниченный automated scope и точная исходная API identity |
| `Source_Readback_R2.json` | Полное чтение source ZIP относительно git blobs |
| `README_KIT_LAYOUT_R2.md` | Как запустить и где сохранять наблюдения |

HTML работает без сети, внешних ресурсов и дополнительных зависимостей вроде pandoc. Все 17 ручных сценариев начнутся с `not_run`, включая заработанное предложение следующего уровня, его отмену и подготовку без автозапуска. Пользователь экспортирует только свои наблюдения в JSON; embedded acceptance flags остаются `false`. Автоматические CI results не записываются в пользовательскую папку Evidence, чтобы она изначально оставалась пустой.

Автоматический scope включает три обычных процесса приложения. Третий использует отдельное синтетическое упражнение и подтверждает две чистые завершённые попытки, после которых заработанное предложение изменяет партию с четырёх на восемь назначенных нот. Проверяются явный preview, сохранение результата при отмене и Ready после подготовки; прежняя попытка с промахом остаётся отрицательным контролем незаработанного предложения. Старый receipt только с двумя процессами или без этих свидетельств не допускается к новой поставке.

Обязательный `common_header_controls_checked` подтверждает общую геометрию и доступность шапки в фактических состояниях Home/Studio/Learning, а также три обычных маршрута: Звук → Отмена, Управление → Отмена, открытие и закрытие принадлежащего приложению центра уведомлений. Проверяются возвращённая Ready-попытка, источник, Player, настройки звука и неизменность двух profile-файлов. Receipt без этой проверки также отклоняется.

Следующий исходник требует `current_assistance_caption_checked`: действующие адаптивный потолок и скорость берутся из Session текущей попытки, а следующий выбранный профиль показан отдельно. Наблюдения проверяют Hard до принятия предложения и Expert после явной подготовки. Ранее уже собранный комплект 845e остаётся привязан к своему точному reader и не переименовывается в новую проверку.

Обязательный `game_preparation_navigation_checked` подтверждает обычную навигацию из Студии в подготовку игры и акапеллы и обратно. Шесть UIA-действий и семь наблюдений проверяют доступность команд «Что изменилось», «Калибровка» и «Запуск в игре» ниже общей шапки, сохранность исходного Ready/Player/Skill, профилей и MIDI. Маршрут не выбирает окно или устройство, не привязывает дорожку, не применяет настройки и не включает игровой ввод. Это проверка доступности интерфейса, а не физическая приёмка игры или акапеллы.

Финальный ZIP открывается повторно: проверяются полный inventory, отсутствие дубликатов, CRC, исходные байты каждого файла и пустые папки. `.part` публикуется под окончательным именем только после успешного readback. Новая инструкция и метаданные находятся рядом с `App`, ни один файл приложения не переписывается.

## Проверка самого assembler

```bash
python -B -m unittest discover -s manual-kit -p 'test_r2_delivery_guards.py' -v
python -B -m unittest discover -s manual-kit -p 'test_delivery_guards.py' -v
```

Это unit fixtures, не product evidence. Они проверяют отказ при неверных GitHub identity/bytes, failed/skipped jobs, отсутствии Linux proof, опасной ZIP структуре, рассинхроне трёх readbacks, старом неполном R2 scope и повышении acceptance. Отдельно проверяются offline инструкция, `not_run` defaults, byte-preserving ZIP и пустые папки. Исторические C4/source tests выполняются без изменения их контрактов.
