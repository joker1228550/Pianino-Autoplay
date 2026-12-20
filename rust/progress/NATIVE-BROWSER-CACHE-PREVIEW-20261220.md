# Native browser cache: диагностика отказа подготовки подтверждения

Дата: 20 декабря 2026 года. Основа: `fafb2bb3b9f76b681484a872279dca6019f97cbc`.

**Статус: Windows-проверки закрепления каталога прошли; полный native gate остаётся OPEN.**

Повторный прогон `50670562736` дошёл до настоящих окон WebView2 131.0.2903.86.
Проверки запрета переименования и конфликтующего DELETE lease теперь PASS.
Драйвер остановился перед первым подтверждением очистки: `cancel_preview`.
До нажатия кнопки два профиля работали, HTTP cache и постоянные данные сайта
были созданы настоящим Runtime. После нажатия основной error metric стал 1,
при этом окно оставалось готово и музыкальный материал не терялся. Это отказ
подготовки плана до `MessageBoxW`, а не доказательство отказа completion API.

Исходный драйвер сохранял первые 20 метрик, но не сохранял видимый текст
отказа. По этому артефакту невозможно честно назвать конкретную причину
проверки каталога либо HRESULT, поэтому защита не ослаблена.

## Следующая точечная ревизия

- `win/browser_window.rs`: read-only CI метрики 49 и 50–1073 возвращают длину
  и не более 1024 UTF-16 единиц той же строки статуса, которую видит пользователь.
  Произвольный указатель, путь для чтения и команда этим интерфейсом не принимаются.
- `win/browser/runtime.rs`: отказ открытия directory lease сохраняет числовую
  причину Windows; режим доступа 0x81 и запрет SHARE_DELETE остаются прежними.
- `win/browser/cache.rs`: boundary refusal различает неподходящий путь,
  выход за выбранную область и недоступный lease. Точный источник по-прежнему
  получается у выбранного живого WebView2 Profile.
- `browser_cache_window.py`: явно записывает стадию подтверждения, немедленно
  останавливается при реальном отказе плана, сохраняет видимый статус, полные
  49 метрик и кадр отказа. Ожидание не превращается в success, подтверждение
  не обходится, API не подменяется.

ABI повторно сверено с закреплённым официальным `WebView2.h`, SHA-256
`048394849ecbb20f1c60f1f6adfe08d0b78bf9ab17d22193f8876d911db2b17d`:
`ICoreWebView2_13::get_Profile` — слот 105, `Profile::get_ProfilePath` — слот 5,
`Profile2::ClearBrowsingData` — слот 10. Несоответствия нет.

## Локальные проверки

Из корня репозитория:

```text
python -B rust/baseline/tools/browser_cache_tests.py
7/7 PASS: независимый reader отвергает исчезновение подтверждения, отмены,
busy/close guard, подмену вида данных, результатов и сохранности профилей.

python -B rust/baseline/tools/browser_cache_window.py --self-test
BROWSER_CACHE_FIXTURE_PASS server plumbing only; no native acceptance

rustfmt --edition 2024 rust/crates/neon/src/win/browser/cache.rs 
  rust/crates/neon/src/win/browser/runtime.rs 
  rust/crates/neon/src/win/browser_window.rs
PASS
```

Обязательный следующий gate: заново собрать эту точную ревизию на Windows
и пройти `pianino-browser-cache.yml` до фактического DISK_CACHE completion,
HTTP refetch, сохранения cookies/localStorage/CacheStorage/service workers,
другого профиля и повторного запуска. Диагностическое улучшение само по себе
не закрывает T22.

## Официальные источники

- [ICoreWebView2_13::Profile](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_13)
- [ICoreWebView2Profile: путь и свойства профиля](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile)
- [ICoreWebView2Profile2: ClearBrowsingData](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile2)
- [CreateFileW: share modes](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)

