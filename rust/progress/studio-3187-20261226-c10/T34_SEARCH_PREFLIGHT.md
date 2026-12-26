# T34: ожидание готовности поля поиска

## Сохранённый исходный отказ

Источник `3c561e2fd6fc40672778194826e55873c55a9edc`, run `51999963938`,
short artifact `17931734393`. ZIP SHA-256:
`f07b1a54916303f0fc3c107dd52f37e7b226c578a360a10cda625304bf03b83c`.

Исходный `proof/window/diagnostic-export/accessibility-client-transcript.jsonl`
содержит 821 байт, SHA-256
`dc83de23e2bf81b22c894834ac2be9469ac5f2ba72c5520952f2362cc3a40bc1`.
Он сохранён без изменений вместе с `cycles.json`.

Владелец — PID 3412, HWND 131224. Первые три команды успешны:
`bind`, Invoke `home.controls`, Invoke `controls.find`. Четвёртая команда,
единственный SetValue `controls.find` со строкой «диагностика отчёт», получила
`System.Windows.Automation.ElementNotAvailableException`, HRESULT
`-2147220991`. Наблюдений, циклов и ресурсной baseline ещё нет. Это исходный
**preflight FAIL до циклов**, а не результат измерения роста ресурсов.

## Причина и ограниченная поправка

`win/accessibility.rs::request` / `enqueue_invoke` подтверждают Invoke после
постановки в очередь владельца; это ещё не подтверждение завершения команды.
`canvas/shortcuts.rs` и `win/accessibility/scene.rs::Builder::controls`
меняют поиск из кнопки Invoke в Edit/Value при `Control::Find`.
`accessibility.rs::Published::replace_scene_checked` намеренно меняет serial
при изменении роли или набора provider patterns. Старый provider становится
недоступным. C# `Action` получает элемент через `Find`, затем получает его
pattern. Немедленный следующий SetValue может пересечь эту смену. Исходный
transcript согласуется с такой гонкой; точная внутренняя строка исключения
в нём не записана.

В `rust/baseline/tools/diagnostic_export_window.py::Proof.launch` между Invoke
`controls.find` и единственным SetValue добавлено существующее ограниченное
ожидание:

```python
self.wait(lambda: self.host.metric(133) == 1, "ordinary search focused")
```

Такое же ожидание уже применялось в
`diagnostic_close_cycles.py::Cycles.cycles` перед запросами следующих циклов.
Метрика `0x8152/133` читает `Control::Find`, относится к Transient capture и не
создаёт UIA providers. Проверка владельца остаётся внутри `Proof.wait`;
предел — прежние 15 секунд, интервал 25 мс. Команды действия не повторяются.
Это ожидание выполняется до первоначальной ресурсной baseline.

`Cycles`, `run_cycles`, readers, исходные 50/1000 циклов и пороги не изменены.
Сохраняется отказ старых UIA tickets. Дополнительных текстовых или mock tests
для одной строки ожидания нет; новую последовательность должен выполнить
реальный Windows-прогон следующего исходника. Успех T34 и аппаратная приёмка
этой поправкой не объявляются.
