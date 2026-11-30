# Подготовка штатного обновления 3.17.2 → 3.17.3

Этот комплект выполняет проверку только в отдельной временной установке Windows CI. Он не публикует релиз, не меняет стабильную ленту и не получает приватный ключ автора. Производственное дерево приложения остаётся отдельным замороженным входом.

## Текущее состояние

`VerifyNativeUpgrade3173.cs` компилируется против точного опубликованного EXE 3.17.2. Локальные проверки Python/CLI, native-check contract и приватности exporter проходят. Выполнение приложения, updater, health handoff и rollback требует Windows и ещё не считается пройденным на основании этих локальных проверок.

Нужны прошедшие основной native CI файлы `Evidence/source-identity.json`, `Evidence/Build/build-identity.json`, `Evidence/Build/runtime-identity.json`, `Evidence/candidate-report.json`, все gate/integration receipts, а также архив точных runtime-файлов. Новые updater ZIP и staged feed создаются только после этих проверок.

## Маршрут без лишних публикаций

1. `release_package3173.py` создаёт Update.zip из ровно 24 production-файлов проверенного runtime. В него не входят плейлист, профили, модели, записи, тестовые runner или исходники.
2. Автор размещает этот ZIP новой записью в существующей папке релизов. Стабильная лента пока указывает на 3.17.2.
3. `sign_release3173.py` локально создаёт staged `latest.json`, содержащий точный URL/размер/SHA256 ZIP. Авторский PEM остаётся вне исходников и CI.
4. Автор размещает staged feed отдельной записью. `freeze_upgrade_inputs3173.py` проверяет локальную подпись публичным ключом, связывает feed/package с прошедшей native-сборкой и фиксирует SHA256 семи файлов harness.
5. В разрешённой validation-ветке достаточно разместить эти семь файлов, `upgrade-inputs3173.json` и точную копию workflow в `.github/workflows/pianino-private-upgrade3173.yml`. Дополнительный Drive ZIP для harness не требуется.
6. После PASS нового native upgrade, проверки интерфейса и финального контроля точных байтов автор может заменить стабильную ленту уже проверенными байтами staged feed. Этот комплект такую запись не выполняет.

## Команды локальной подготовки

Используйте новые выходные каталоги, сохраняя доказательства предыдущих попыток. Обозначения в угловых скобках ниже — параметры, которые следует заменить действительными путями и полученными URL.

```text
python Release3173/release_package3173.py --source <source> --evidence <Evidence> --runtime-zip <Native_Candidate_Runtime.zip> --output <new-package-directory>

python Release3173/sign_release3173.py --package <Update.zip> --package-identity <package-identity3173.json> --channel <source/Release/update-channel.json> --previous-feed <verified-3172-latest.json> --private-key <local-author-key.pem> --package-url <observed-public-package-url> --notes-file <release-notes.txt> --output <new-signing-directory>

python Release3173/freeze_upgrade_inputs3173.py --source <source> --evidence <Evidence> --package <Update.zip> --package-identity <package-identity3173.json> --signed-feed <staged-latest.json> --signing-receipt <signing-receipt3173.json> --feed-url <observed-public-staged-feed-url> --output <Release3173/upgrade-inputs3173.json>

python Release3173/run_upgrade3173.py --inputs Release3173/upgrade-inputs3173.json --verify-only
```

Генератор pins не создаёт заглушечный «успешный» конфиг: все локальные package, signature и native evidence должны существовать и согласовываться. URL стабильной ленты отклоняется на staged этапе.

## Windows CI

Workflow `pianino-private-upgrade3173.yml` запускается на ветке `validation/pianino-3.17.3-upgrade` либо вручную. Все стадии используют точные файлы одного checkout; `persist-credentials: false`, разрешение репозитория — только `contents: read`.

`run_upgrade3173.py` анонимно получает опубликованный Update.zip 3.17.2, исходный плейлист из 128 файлов, новый signed feed и новый ZIP. Каждый вход проверяется по SHA256 и размеру. Приватный probe компилируется штатным .NET Framework `csc.exe` непосредственно против опубликованного 3.17.2 EXE.

34 проверки наблюдают:

- реальный запуск старого приложения, его оригинального updater и новой версии;
- повторную проверку подписи и точные скачанные байты через оригинальный клиент;
- настоящее подтверждение здоровья основного окна с nonce, созданным updater;
- наличие предупреждения автора и штатное закрытие окна;
- сохранение оригинальных 128 композиций, Ready/Interrupted очереди распознавания, MIDI и метаданных;
- сохранение выбранных keyboard/tempo settings, профиля исполнения, сохранённого проекта и синтетических key/model/workspace файлов;
- запуск независимого rollback helper, восстановление точных байтов 3.17.2, повторное открытие предупреждения и основного окна, сохранность данных после обратного перехода.

Клавиши в игру не отправляются. Фикстуры модели и ключа — явно синтетические нерабочие данные; они проверяют сохранность каталогов и настроек, а не загрузку модели или действительность внешнего ключа.

## Что разрешено экспортировать

Независимый `export_upgrade3173.py` заново проверяет native receipts, точные входы и исходники probe, штатный compiler/runtime, полный фиксированный список 34 проверок, private health confirmation/state и сохранность recognition fixtures. Публичный результат создаётся новым объектом из разрешённых полей: booleans, фиксированный status/failure stage, известные публичные SHA256/размеры и количество проверок.

Workflow выгружает исключительно:

```text
SafeExport/acceptance.json
```

Приватные профили, ключи/nonce, PID, пути, исходные отчёты, журналы, снимки экрана и хеши приватных файлов остаются внутри CI. Ошибки Python/PowerShell также перенаправляются в приватные журналы; наружу выходят фиксированные категории. Не добавляйте к upload-artifact wildcard для `Private`, `Acceptance`, `NativeHandoff` или всего workspace.

Даже успешный safe summary оставляет `publication_ready=false`: он доказывает только этот upgrade/rollback gate. Решение о стабильной публикации требует также основного native CI и визуальной проверки.

## Локальная проверка helpers

```text
python Release3173/test_upgrade_helpers3173.py
```

Тесты используют локальные синтетические контракты и проверяют отказ на неполные/переставленные native checks, отсутствие требуемых lifecycle flags, изменение helper SHA, приватные дополнительные input fields, traversal/symlinks/duplicate JSON, лишние файлы в update ZIP и попадание приватных markers в public output. Они не выполняют Windows acceptance, не обращаются в сеть, не подписывают и не публикуют релиз.
