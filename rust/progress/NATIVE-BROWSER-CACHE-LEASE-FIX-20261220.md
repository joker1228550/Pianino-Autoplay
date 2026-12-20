# T22 · исправление реальной Windows lease каталога браузера

Дата: 20 декабря 2026. Исходная ревизия B:
`9540bc115db9bf2e0a3b601fb202a8c7575fd6d0`.

**Статус: Windows отказ воспроизведён CI; точечное исправление подготовлено.
Повторное исполнение Windows и реального WebView2 ещё требуется.**

## Фактический отказ

Run `50669405328`, job `156349767124` остановился до GUI: 21 тест прошёл,
два теста отказали. Удерживаемый guard не запрещал переименование каталога;
существующий DELETE handle не препятствовал созданию guard. Проверка junction
прошла. Компиляция в Linux этого Windows поведения не доказывала.

Причина: запрос `FILE_READ_ATTRIBUTES = 0x80` был metadata-only. По контракту
`CreateFile` запросы атрибутов не затрагиваются share mode. Поэтому прежнее
`share_mode(3)` не обеспечивало заявленное запрещение переименования.

## Изменение

В `win/browser/runtime.rs` введён общий `pin_directory`, который запрашивает
`FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES = 0x81`, разрешает совместные
READ/WRITE и не разрешает SHARE_DELETE. Доступа DELETE или WRITE этот guard
не получает. Флаги BACKUP_SEMANTICS и OPEN_REPARSE_POINT, проверка directory
type и отказ для reparse points сохранены.

Один и тот же helper используется при создании browser Runtime и при закреплении
точного профиля перед просмотром очистки. Cache guard не имеет отдельной
metadata-only реализации. Scope операции остаётся официальным WebView2
`ClearBrowsingData(DISK_CACHE)`; файловой очистки или расширения маски нет.

Два прежних обязательных отказных теста сохранены. Дополнительно проверяются
переименование каждого закреплённого уровня, удаление пустого закреплённого
каталога, успешное создание/переименование/удаление дочернего ресурса во время
lease и успешное переименование профиля после фактического drop handles.
Последний положительный контроль не позволяет постороннему ACL выдать себя
за работающую защиту.

## Локальная проверка

- rustfmt для двух изменённых Rust-файлов: PASS.
- Из текущих файлов без изменения тел извлечены `same_profile`,
  `sdk_profile_path`, `pin_directory`, `profile`, `guard_profile` и фактический
  модуль cache tests. Standalone Windows GNU metadata compile с Rust 1.88.0,
  `--edition=2024 --test --target x86_64-pc-windows-gnu --emit=metadata
  -Dwarnings`: exit 0.
- SHA-256 standalone compile source:
  `94b633529178dc4e9415cd80bdbe6d0181461156fcf67ecd6741a5cfd23e8272`.
- Сборка полного рабочего дерева намеренно не используется как proof этого
  исправления: в общих файлах уже находятся незавершённые изменения Help.

Это компиляция Windows API usage и тестов, **не Windows execution PASS**.
Следующий gate — тот же `.github/workflows/pianino-browser-cache.yml` на
опубликованной точечной ревизии: настоящие `win::browser` tests, GUI WebView2,
независимое чтение receipt и negative controls. Никакие обязательные отказы
не ослаблены.

## Первичные источники

- CreateFileW: share mode, metadata access и DELETE/rename:
  https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew
- FILE_LIST_DIRECTORY / FILE_READ_ATTRIBUTES:
  https://learn.microsoft.com/en-us/windows/win32/fileio/file-access-rights-constants
- Rust OpenOptionsExt передаёт access_mode как dwDesiredAccess:
  https://doc.rust-lang.org/std/os/windows/fs/trait.OpenOptionsExt.html

Точечный набор: `win/browser/cache.rs`, `win/browser/runtime.rs` и этот отчёт.
Общие Help hooks, Setup, Full, индекс Git и публикация не включены.
