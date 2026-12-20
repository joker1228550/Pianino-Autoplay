# Windows checkout очереди Dettato: длинные пути доказательств

20 декабря 2026 года.

[Run 50627975078](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50627975078)
на `82674441acbc4ceac19db8bbeb1580fbdc2585e6` остановился на `actions/checkout`.
В job `156220104461` Git записал 80 ошибок `Filename too long` для уже сохранённых
материалов блока N. Сборка и inference в этом run не начинались.

В `.github/workflows/pianino-dettato-queue.yml` настройки Git перенесены в окружение
задания до checkout: `core.longpaths=true`, `core.autocrlf=false`, `core.eol=lf`.
Используется тот же способ задания конфигурации, который уже применён в остальных
native workflows проекта. Пути и байты исторических доказательств сохранены.

Схема YAML разобрана и точные значения трёх настроек проверены локально.
Native-подтверждение исправленного checkout учитывается только по следующему run.
Музыкальные критерии, исходные веса, вычисления и проверки очереди этой правкой
не изменены.

[failure.json](studio-3187-20261220-checkout-paths/failure.json) содержит привязку
run/job/commit. Декодированный журнал GitHub API сохранён без изменения его
распакованных UTF-8 байтов в
[job-log.log.gz](studio-3187-20261220-checkout-paths/job-log.log.gz): 48 578 байт,
SHA-256 `ec68436554319d4e71b94b6928fcbad4531fc5237fccd0fe7dce799bf21df07f`.
Этот источник не выдаётся за отдельный исходный файл журнала на Windows.
