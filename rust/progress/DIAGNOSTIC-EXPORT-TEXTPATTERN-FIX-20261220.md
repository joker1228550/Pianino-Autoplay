# Нативная диагностика: полный текст через UIA TextPattern

Дата: 20 декабря 2026. База проверки:
`e970afbe303597422d878437d35b314d15d19637`.

Run `50670970310`, job `156354688486`, artifact `17383964492`.
Архив: 30 073 791 байт, SHA-256
`70c6a5152bc47b941328c1ac0bc839cef565e705597cf53af91f437e94279324`.
Root проверил SHA и извлёк 70 файлов в
`/workspace/scratch/3fc8936ccba5/integrated-b/diag-second-failure/extracted`.

Первое исправление подтверждено настоящим transcript: все необходимые числовые
IDs теперь присутствуют. Новый отказ — `diagnostics complete accessible report
differs`. В каждой из восьми стадий control `115` имеет `control_type=50030`
(`Document`), `framework=Win32`, `patterns=[10004,10014]` (`ScrollPattern`,
`TextPattern`). `ValuePattern` отсутствует. Ни `value`, ни полный текст документа
предыдущий collector не считывал, поэтому reader обоснованно отказал.

Это соответствует официальному контракту Microsoft: текст многострочного
редактора читается через [TextPattern, а не ValuePattern](https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.valuepattern.valuepatterninformation.value?view=netframework-4.8.1).
Атрибут [TextPattern.IsReadOnlyAttribute](https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.textpattern.isreadonlyattribute?view=netframework-4.8.1)
описывает доступность изменения текста всего диапазона и имеет тип Boolean.

## Минимальное исправление

- `rust/baseline/tools/accessibility_client.cs`: после проверенного native bind
  читать настоящий `TextPattern.DocumentRange.GetText(32769)`; отказ при результате
  длиннее 32768 UTF-16 units. Сохранить полный текст, Boolean
  `IsReadOnlyAttribute` и явную полноту чтения. Unsupported/mixed атрибут сохраняется
  как null, а не преобразуется в подтверждённый readonly.
- `rust/baseline/tools/diagnostic_export_receipt.py`: для нативного многострочного
  отчёта требовать реальный Document/TextPattern, readonly=true, complete=true и
  полный текст длиной до 4096 символов. Сравнивается весь текст с наблюдением
  Win32; разрешается только эквивалентность CRLF/LF/CR. Префикс, видимая область,
  обрезанный текст, дополнительная пустая строка и accessible Name не заменяют
  полный документ.
- Этот отчёт.

WM_GETTEXT не используется как источник UIA-текста. Production Rust и исходные
artifacts не менялись. В общей копии C# содержит отдельную строку разрешения
`Pianino.Neon.Help` от параллельного блока; её следует исключить из точечного
diagnostics commit, сохранив в рабочей копии для общего C.

## Проверки и оставшийся gate

`python -B rust/baseline/tools/diagnostic_export_receipt.py --self-test` проходит
с 26 отрицательными контролями: 6 ZIP и 20 UIA. Среди новых отказов: неподтверждённый
readonly, отсутствующий TextPattern, неверный framework, обрезка документа,
дополнительный перенос строки, отсутствие или превышение лимита текста.
Python AST и `git diff --check` проходят. Исходные восемь снимков второго run
по-прежнему отклоняются: в них нет фактически прочитанного UIA-документа.

Исправленный C# здесь не выполнялся: требуется следующий настоящий Windows run
и независимый Linux readback. Предыдущие runs не переобозначены успешными.
