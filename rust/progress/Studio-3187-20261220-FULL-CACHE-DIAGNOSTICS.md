# Full, кэш, диагностика и экспорт распознавания — общий блок

## Что изменено

Реализованы три ранее незавершённых пользовательских маршрута и исправлен обнаруженный дефект экспорта распознавания. Программные проверки ниже завершены локально. Новая интегрированная Windows-сборка и focused native gates выполняются после фиксации этой ревизии; их результаты не переносятся автоматически с Portable61af.

| Направление | Получившееся поведение | Локальное подтверждение |
|---|---|---|
| [Full → Setup → начальная музыка](../../Release3187Package/FULL_DISTRIBUTION_RU.md) | Новый Full содержит Setup, неизменённый Portable и закреплённый комплект музыки. Подтверждённый план создаёт только отсутствующую Music через точный companion; existing Music сохраняется. Ошибка останавливает установку до Studio. Update не добавляет музыку. Старый вход «Актуальный комплект» понимает оба формата. | 21 current_bundle tests, 2 Setup contract, 21 Python packaging/legacy tests; 2 native-only tests ожидают предоставленного Windows worker. Full reader 7 controls PASS; Windows GNU Setup metadata -Dwarnings PASS. |
| [Дисковый кэш браузера](NATIVE-BROWSER-CACHE-20261220.md) | Кнопка «Кэш…», точный WebView2 Profile, явное подтверждение и только DISK_CACHE. Cookies, site storage и музыка сохраняются. Результат следует фактическому callback. Исправлен busy после завершившегося retired parser. | 6 state tests, 7 групп/37 reader refusals, HTTP fixture, Windows GNU Clippy PASS. Windows boundary/lease/junction/thread и реальный Runtime ещё проверяются native gate. |
| [Диагностика и отчёт](DIAGNOSTIC-EXPORT-20261220.md) | Поиск настроек открывает окно Preview → подтверждённый local ZIP → независимая проверка. Отдельный opt-in recognition root даёт только bounded агрегаты, без источников аудио/MIDI, моделей, приватных ID и путей. Изменение выбора отзывает подтверждение. | diagnostics 14, export 8, report model 3, shortcut regressions 26 PASS; reader 6 controls и Windows GNU compile PASS. Эти группы частично пересекаются и не суммируются как уникальные тесты. |
| [Готовые WAV-range и compressed results](RECOGNITION-RESULT-SOURCES-20261220.md) | Убрана преждевременная проверка только JOB-1; единственным version authority остаётся строгий Spec::decode для v1/v2/v3. Экспорт, проверка и подготовка Studio работают для версий источника; unknown/malformed по-прежнему отвергаются. | Новые regression tests сначала воспроизвели ошибку экспорта, после исправления dual_result: 9 PASS, один штатный ignored fixture producer. Windows GNU profile/tests Clippy PASS; Windows MP3/FLAC execution ещё обязателен. |

Root отдельно повторил Windows GNU Clippy `pianino-neon --all-targets --target x86_64-pc-windows-gnu -- -D warnings`: exit 0. Python AST/YAML и `git diff --check` прошли. Это проверка общей рабочей копии перед фиксацией, а не исполнение Windows EXE в Linux.

## Доказательства доставки

Portable61af прошёл [46 основных Windows-шагов и полное raw-совпадение ZIP](Studio-3187-20261220-PORTABLE-61AF-RESULT.md). При independent readback обнаружено, что транспорт GitHub artifacts не сохраняет пустые directories. Новый native draft-profile receipt v2 сохраняет отдельные bounded ZIP-снимки родителей, включая пустой архив; отсутствие непустого каталога всё ещё отвергается. Четыре transport regression tests PASS. User profile formats не изменены.

Первый A/B run50667850129 завершился FAIL на reader изображения: фактическое окно Updates было проверено по доле поверхности другого окна, Setup wizard. Исходный FAIL и четыре исходных PNG сохранены. Общий helper теперь использует тот же строгий набор цветов и границ, что существующая проверка Updates, дополнительно отвергая почти пустой кадр. Владелец окна, текст, геометрия, действия, network/protocol/durable state остаются проверяемыми. 22 channel reader tests и 56 settings controls PASS. Повтор `33535e9f` проверяет те же неизменённые A/B Portable; Windows native и отдельный Linux readback50668714235 завершились SUCCESS; локальное чтение нового artifact ещё выполняется.

## Следующие подтверждённые программные задачи

Независимый аудит полного актуального ТЗ выявил ещё реализуемые маршруты. Их нельзя подменить будущим аппаратным тестом:

1. **§13.5: окно WASAPI loopback и связанный анализ.** Сейчас есть terminal CLI, но нет native consent/start/stop/recovery, настоящей привязки sender timestamps и явного checked capture → heard.mid маршрута.
2. **§11.1/13.2/13.3: параметры и прослушивание распознавания.** Нужны явные параметры с прежними default, версионируемая immutable привязка к задаче/checkpoint/result и просмотр готовой задачи независимо от другой работающей задачи.
3. **§11.1: помощь.** Нужен доступный пользовательский маршрут с первыми тремя шагами, клавишами и сохраняемым скрытием/возвратом подсказок.
4. **§13.1: YouTube/URL.** Полный согласованный маршрут YouTube ещё не подтверждён. Локальный файл и прямой HTTPS не объявляются заменой этой строки; исключение требует решения владельца по ТЗ. Независимые программные задачи продолжаются.

Отдельно сохраняются реальные Windows10/11, устройства MIDI/аудио, Majestic, Narrator/IME/DPI и длительный прогон; выбранные настоящие legacy profiles/settings; production publisher/feed; оригинальная численная и музыкальная приёмка Dettato. Публичная синтетическая партия Full не является личной библиотекой65active; 90trash и исторические metadata не активируются и не публикуются в CI.

Общий блок не объявляет финальный release, не меняет main/stable и не назначает владельцу промежуточные ручные тесты.
