# Native browser cache: имя профиля по умолчанию

Дата: 20 декабря 2026 года. Основа точечного native прогона:
`ea43818536f74a93105465d2ce23dce824c1e186`.

**Статус: исправление подготовлено и локально проверено; T22 и фактическая
очистка WebView2 остаются OPEN до нового Windows-прогона.**

## Что показало настоящее окно

В прогоне `50671653559` Windows-проверки directory lease уже прошли. Первое
подтверждение очистки снова не появилось. На стадии `cancel_preview` приложение
показало: «Профиль браузера не подтверждён внутри отдельной папки этого сайта.
Очистка не запущена.» Это текст самого окна, сохранённый новым ограниченным
read-only измерением, а не предположение драйвера по тайм-ауту.

В этой ревизии ошибки пути, выхода за UDF и открытия lease уже содержали
различимые пояснения. Их нет в сохранённом сообщении. ABI повторно сверено с
закреплённым официальным `WebView2.h`: порядок ProfileName, InPrivate,
ProfilePath соответствует Rust FFI. Наиболее вероятен отказ из общего
metadata gate, где вместе проверялись private flag, непустое имя и управляющие
символы. Само значение имени предыдущий артефакт не сохранил, поэтому
непосредственная причина до нового прогона не объявляется доказанной.

## Исправление

Microsoft документирует пустое имя как значение по умолчанию в
`ICoreWebView2Environment10::CreateCoreWebView2ControllerOptions`.
`ProfileName` является подписью, а `ProfilePath` — полным путём каталога.
Непустое имя не является условием безопасной очистки и не должно мешать
обычному профилю Runtime.

- `win/browser/cache_policy.rs`: отдельная проверка подписи допускает пустое
  имя обычного профиля и показывает «профиль по умолчанию». Именованный профиль
  сохраняет точное имя. Необычный private flag и управляющие символы отвергаются.
- `win/browser/cache.rs`: использует эту подпись; private/name/path отказы имеют
  отдельные короткие причины. Следующий actual preview сохраняет видимую
  подпись и тем самым отличает пустое имя от именованного профиля.
- Новый regression проверяет пустое и именованные значения, отрицательный,
  истинный и неизвестный private flag, переносы, NUL и DEL.

Границы не изменены: живой COM Profile выбранного окна, ProfilePath внутри
точного отдельного UDF, запрет ссылок и подмены каталога, удержание lease и
STA/Runtime до callback. Доступ по имени не выбирается. Сохраняется только
`DISK_CACHE=256`, без очистки cookies, localStorage, CacheStorage, service
workers, истории, музыки или другого профиля. Нового обычного журнала путей
и filesystem fallback нет.

## Локальные проверки

Из корня репозитория, Rust 1.88.0:

```text
rustc --edition=2024 --test -D warnings \
  rust/crates/neon/src/win/browser/cache_policy.rs \
  -o /tmp/pianino-help-20261220/cache_policy_tests
/tmp/pianino-help-20261220/cache_policy_tests --test-threads=1
7 passed; 0 failed

python -B rust/baseline/tools/browser_cache_tests.py
7 passed; 0 failed
```

Общий Windows GNU type/lint check текущего интегрированного дерева, включая
это исправление, завершился с кодом 0 за 37.84 с:

```text
PATH=/workspace/scratch/b91960ba6cb9/toolchain/rustup/toolchains/1.88.0-x86_64-unknown-linux-gnu/bin:$PATH
RUSTUP_HOME=/workspace/scratch/b91960ba6cb9/toolchain/rustup
CARGO_TARGET_DIR=/workspace/scratch/768dc7f4b159/cargo-target
CARGO_INCREMENTAL=0
CARGO_PROFILE_DEV_DEBUG=0
CARGO_PROFILE_TEST_DEBUG=0
cargo clippy --frozen -p pianino-neon --target x86_64-pc-windows-gnu \
  --bin pianino-neon --bin pianino-profile --tests -- -D warnings
```

Команда выполнялась из `rust/`; полный локальный лог:
`/tmp/pianino-help-20261220/windows-clippy-3.log`. Предупреждения vendored
зависимостей сохраняются. GNU type/lint check не исполняет Windows API и
не заменяет настоящий native gate.

## Следующий обязательный gate

`pianino-browser-cache.yml` на новой точной ревизии: настоящее подтверждение
с выбранной областью, Cancel по умолчанию, busy/close guards, успешный
DISK_CACHE callback, HTTP refetch, сохранность постоянных данных сайта и
другого профиля, закрытие и новый запуск. Нельзя зачесть T22 только по
исправлению имени или по локальным тестам.

## Первичные источники

- [CreateCoreWebView2ControllerOptions: empty default profile name](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2environment10)
- [ICoreWebView2Profile: ProfileName, InPrivate, ProfilePath](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile)
- [ICoreWebView2_13: default profile for the environment](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_13)
- [ICoreWebView2Profile2: ClearBrowsingData](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile2)
