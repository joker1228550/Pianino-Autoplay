# Нативная диагностика: исправление сбора UIA-снимка

Дата: 20 декабря 2026. База: `9540bc115db9bf2e0a3b601fb202a8c7575fd6d0`.

## Наблюдаемый отказ

Workflow `Pianino local diagnostic export focused`, run `50669429537`, job
`156349846349` прошёл domain-тесты и все действия GUI, но независимый reader
отклонил результат: `diagnostics real UIA/native state differs`.

Сохранённый artifact `17384210372`: 30 071 916 байт,
SHA-256 `adaa06d6679a65708e19eedf6c6a7ef0a3034a9612db9db26adb2e371f46690b`.
Root проверил архив и материализовал 70 файлов в
`/workspace/scratch/3fc8936ccba5/integrated-b/diag-failure/extracted`.

`window/diagnostic-export/check.json` содержит восемь наблюдений нужных
стадий, PID `2516`, owner HWND `262310`. В реальном
`accessibility-client-transcript.jsonl` каждый из восьми соответствующих
`snapshot` вернул правильный `process_id`, но `nodes: []`. Например, первый
снимок содержит `focused: "109"`: элементы Windows существуют и были доступны
действиям клиента, однако сбор снимка их отбросил.

Причина находится в CI-клиенте, не в Rust-окне: `Snapshot()` применял
`Ours()`, допускающий только префиксы canvas AutomationId, после
`BindNativeSettings()` тоже. Системный Win32 UIA provider использует десятичные
ID `111`–`115`, которые не проходят этот префиксный фильтр.

## Точечный состав изменения

1. `rust/baseline/tools/accessibility_client.cs`: успешный native bind включает
   отдельный режим снимка. Прежняя проверка точного HWND/class/PID и предел
   дерева 512 элементов сохранены. В уже привязанном native subtree допускаются
   канонические числовые IDs `1..65535`, только для ожидаемого процесса. Пустое
   дерево теперь отклоняет сам collector. Обычный `Bind()` сбрасывает режим;
   canvas-фильтр и поведение подписок не изменены.
2. `rust/baseline/tools/diagnostic_export_receipt.py`: существующая строгая
   сверка выделена в `accessible_panel()`. Дополнительно проверяются PID всего
   снимка, непустой ограниченный список словарей и точный boolean состояния.
   Добавлены 12 отрицательных UIA parser controls. Reader не принимает пустое
   дерево и не заменяет UIA-доказательства наблюдениями Win32.
3. Этот отчёт.

Production Rust, workflow, producer-сценарий и исходный неуспешный artifact
не изменены. Текущий незавершённый WASAPI/Help/options код к этому исправлению
не относится и не должен входить в его verification commit.

## Проверено локально

Команда из корня репозитория:

```text
python -B rust/baseline/tools/diagnostic_export_receipt.py --self-test
```

Результат: `passed=true`, `reader_controls=18`, `archive_controls=6`,
`uia_controls=12`, `native_execution=false`.

UIA controls отклоняют пустые/слишком большие/некорректные списки, чужой PID
снимка или элемента, пропавший и дублированный элемент, неверное состояние
кнопки, число вместо boolean, редактируемый отчёт, подменённый либо отсутствующий
полный текст. Положительный parser control допускает только эквивалентность
CRLF/LF; это не подменяет настоящий native transcript.

Отдельный read-only разбор сохранённого artifact штатными `panel()`,
`accessible_panel()`, `checked()` и `archive_bytes()` подтвердил:

- 8 наблюдений геометрии, владения и состояний настоящих Win32 controls корректны;
- все 8 исходных пустых UIA-снимков по-прежнему отклоняются;
- 3 сохранённых ZIP независимо проходят inventory/CRC/receipt/privacy и проверку
  реальных recorded queue phases (`cancelled=0/1/2` соответственно);
- Python AST и `git diff --check` проходят.

В Linux не установлен C#/.NET runtime. Исправленный Windows collector ещё не
выполнялся; исходный run не переобозначен успешным.

## Обязательный следующий gate

Опубликовать только эти три файла поверх B (при необходимости вместе с отдельным
точечным cache lease fix) в `verification/diagnostic-export-*` и повторить
существующий workflow. Нужен новый настоящий UIA transcript со всеми пятью
проверяемыми controls на каждом из восьми этапов и успешный независимый Linux
readback. Физическая слышимость, игра, пользовательская библиотека и полная
производственная приёмка этим сценарием не подтверждаются.
