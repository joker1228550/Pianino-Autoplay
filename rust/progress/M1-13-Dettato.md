# M1.13 · Dettato 2.0.1 · T18

12 декабря 2026. Реализованы отдельные этапы между входом и выходом моделей. Полный путь от записи до нот Dettato пока недоступен. Выбор движка и запуск студии не менялись.

## Что проверяется сейчас

- [Загрузка](../crates/recognition/src/dettato/assets.rs) сверяет размеры и SHA-256 четырёх пар `config.json` и `model.safetensors` с закреплёнными значениями. Проверено отклонение отсутствующего каталога, чужих байтов, неверного размера и отмена. Успешную загрузку полного комплекта ещё предстоит проверить. Байтам нужен отдельный разбор конфигурации и тензоров.
- [Разбиение и сшивка](../crates/recognition/src/dettato.rs) работают во времени моно 44 100 Гц. Каждая атака принадлежит одному интервалу по 16 с, справа и слева доступно до 4 с реального контекста. На 30 минут приходится 113 интервалов. Левый контекст может продлить удержание той же высоты, GM-программы и типа партии. Дубли на стыке сравниваются в пределах 40 мс. Доступно отдельное объяснение пропуска ударных при неизвестной частоте источника или частоте ниже 40 кГц.
- [Подготовка окон и декодирование](../crates/recognition/src/dettato/transcriber.rs) принимают уже подготовленный сигнал 16 кГц. Окно 128 000 отсчётов, старт каждые 32 000, слева 64 000 нулей, справа дополнение до размера окна. Функция обратного вызова должна заполнить шесть карт вероятностей по 400 × 88. Для уточнения нот и группировки независимо считаются средние с окном Ханна при шагах 2 и 4 с. Для двух голосов реализованы выбор пиков, подавление соседних атак, уточнение времени, поиск отпускания и повторной атаки. Пороги передаются явно. При точном равенстве пиков приоритет у раннего, порядок при равенстве в NumPy может отличаться.
- [Тесты](../crates/recognition/src/dettato/tests.rs) проверяют края, стыки, два голоса, нулевое заполнение, остановку и предел 200 000 нот. Значения обеих средних сверены в пяти позициях с NumPy на искусственных картах с допуском 10⁻⁷. Сохранён порядок вычисления `ceil(n / 16000 / 0.02)`. Например, 2 240 отсчётов дают восемь кадров в арифметике эталона. Конец MIDI ограничен фактической длиной записи.

На одном наборе **готовых событий** длиной 37 с исходные `TrackStitcher` и `midi_tracks_bytes` из 3.18.7 и Rust дали одинаковые 7 нот, 2 продления, 1 удалённый дубль и идентичный SMF 1. SHA-256 файла `40665e8b9c15294e1cbf800b7c603707f548de674bc595be7a78b1742405e722`. В наборе есть повторная атака, два инструмента, ударные и обрезка удержания по концу. Тихая концовка на 44 100 Гц в это сравнение не входит.

Из каталога `rust` пройдены 7 тестов в каждом профиле на Linux x86-64. Также прошёл Clippy для Linux и цели Windows GNU x64. Приложение Windows в этой проверке не запускалось.

~~~sh
cargo test --frozen -p pianino-recognition --lib dettato::
cargo test --frozen --release -p pianino-recognition --lib dettato::
~~~

## Какие вычисления остаются

Проверены [цепочка вызовов](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/src/dettato/pipeline.py) и исходники моделей, а также SHA-256 адаптера `dettato_worker.py` и `advanced-runtime.lock.json` по [реестру 3.18.7](../reference/sources.sha256). Локально есть описания восьми файлов с ревизиями Hugging Face. Самих конфигураций и весов в проверенном наборе нет. Значения по умолчанию в классах Python могут отличаться от опубликованных конфигураций.

| Модель | Конфигурация и веса, байт | Что сверить на CPU |
|---|---:|---|
| dettato | 915 и 61 227 952 | Пересчёт 44,1 → 16 кГц с качеством soxr HQ, оценка строя и возврат времени, HCQT, свёртки, внимание, двунаправленная GRU, шесть карт и признаки hidden/stem |
| dettato-evidence | 251 и 19 731 388 | 769 признаков на ноту, трансформер, сохранение, правка и вставка нот |
| dettato-grouper | 2 229 и 11 603 972 | Признаки через окно, группировка и классификация инструментов, идентичность GM |
| dettato-drums | 1 539 и 20 195 244 | 280 полос на 44,1 кГц, выбор между ударной установкой и оркестровой перкуссией, пики и динамика |

В [Candle 0.9.1](https://github.com/huggingface/candle/tree/0.9.1) найдены `load_buffer` с `SafeTensors::deserialize`, свёртки CPU и GRU. Применимость к точным формам, направлениям GRU, маскам и округлению ещё не доказана. Зависимости не добавлялись. Три буфера признаков float16 для 24 с при 50 кадрах/с, 88 клавишах и 368 каналах потребуют около 222 МиБ без учёта весов и промежуточных тензоров. Это расчёт, замеры памяти и времени четырёх графов открыты.

**Следующий шаг** — получить восемь закреплённых файлов (112 763 490 байт), проверить их и снять эталон одного окна на CPU в окружении 3.18.7. Сверить сигнал после коррекции строя, шесть карт и оба набора внутренних признаков. Затем проверить остальные стадии, фильтр тихого окончания, полные композиции, скорость и память. Подписанный манифест установки и восстановление задач остаются открытыми.

## Атрибуция

Dettato, Copyright 2026 KobiMusic. Авторы указывают Apache-2.0 для кода и весов. Для поставки сохранить [LICENSE](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/LICENSE), [NOTICE](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/NOTICE) и сведения об изменениях. [Авторы](https://github.com/kobimusic/dettato/blob/097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a/README.md) отдельно отмечают некоммерческие ограничения части обучающих наборов группировки и ударных. Перед распространением нужна проверка карточек конкретных ревизий.


## M1.105–107 · Контрольные точки, очередь и загрузка моделей (14 декабря 2026)

Native Engine реализован как экспериментальный. PNDTCHK1 сохраняет контекстные партии до общего stitch, привязывает job/source/model lock/PCM digest и не подменяет Basic Pitch. Очередь Neon создаётся отдельно, активируется явно; доступны проверка и восстановление, retry, cancel и экспорт полного SMF1. Синтетический процессный тест принудительного завершения на Windows/Ubuntu прошёл в 3442361, полный оконный стенд M1.106 проверяется. Последовательное чтение исходных пар M1.107 уменьшает теоретический максимум их одновременного хранения до 61 228 867 байт; реальные RSS и время не измерены. Полная приёмка на восьми закреплённых файлах и реальных композициях по-прежнему не закрыта. Текущий CI и результаты — в [журнале](../../RUST_PROGRESS_RU.md).


## M1.108 · Независимая проверка исходных моделей

Диагностический стенд [dettato_eval.py](../baseline/tools/dettato_eval.py) работает отдельно от приложения. Восемь исходных файлов скачиваются только по неизменяемым ревизиям и проверяются по размеру и SHA-256. Затем native graph verification, оригинальный upstream CPU и Rust на одних и тех же синтетических WAV. Измеряются precision/recall/F1, ошибки времени и velocity, GM parity, wall time/RTF и peak RSS. Порог 50 мс для атак, max(50 мс, 20% длительности) для отпусканий; совпадения one-to-one. Pinned upstream 097b0bd не считается полным эталоном конкретного legacy worker 3.18.7 на длинных записях. Проверка реальных композиций, multi-segment parity и окончательная приёмка остаются открытыми. Workflow smoke запускается при изменениях инструмента; полный синтетический набор вручную. Отдельно сохраняется факт прохождения или отказа, не подменяется synthetic weights.

### Локальный аннотированный корпус (без сети)

`python -B rust/baseline/tools/dettato_corpus.py prepare --work NEW --models VERIFIED_MODELS --manifest corpus.json` создаёт отдельную копию только проверенных файлов. Затем `dettato_eval.py graph --work NEW --host HOST` и `dettato_eval.py evaluate --work NEW --host HOST --source PINNED_UPSTREAM`. На этой стадии не более 16 с на фрагмент, mono/stereo PCM16 WAV, 8–192 kHz, максимум 64 cases. Не подменять полную музыкальную приёмку короткими фрагментами.

Манифест `pianino-dettato-local-corpus-v1`: object с `schema` и `cases`. Каждый case: id (строчные ASCII, цифры, дефисы), file (basename WAV рядом с manifest), source_sha256, kind (recorded или sampled-render), provenance и annotation (непустые описания происхождения и полной независимой разметки), truth (массив записей on/off секунды от начала, pitch 0–127, program 0–127, drum bool, velocity 1–127). Пример note: `{"on":0.2,"off":0.6,"pitch":60,"program":0,"drum":false,"velocity":80}`. Для 8–39,999 kHz пропуск drums — известное ограничение; оценивать его отдельно. Не помещать приватные пути/данные в provenance/annotation. Локальный корпус не загружается в Actions, оригинальные записи не распространяются. Источник kind задаёт владелец корпуса; tool не выводит его из сигнала.


## M1.109 · CPU partitions

Conv разбивается по независимым строкам времени, axial attention и LaneGRU — по независимым последовательностям. Не более четырёх потоков, serial для небольших задач, без дополнительных копий полного float grid и без изменения порядка суммирования внутри результата. Точные тесты сравнивают один и несколько потоков, включая нечётные размеры, разные оси, grouped/dilated kernels и отмену. Реальные замеры original-weight inference и сравнение скорости обязательны. Отдельный Windows стенд 49365063362 прошёл вместе с внутренней упаковкой; stable не опубликован.


## M1.110 · Измеренная первая проверка и оптимизация

Исходный original-weight smoke 49365645927: 2/2 ноты совпали с upstream, F1 по атакам, отпусканиям и GM = 1, MAE атак 0,0146 мс, отпусканий 0,0271 мс, velocity 0. На 1,5 с искусственного звука Rust занял 502,037 с при peak RSS 415 424 KiB, upstream 16,652 с при 1 240 568 KiB. Это не соответствует приемлемой скорости, несмотря на точность в одном тесте. Новый packed layout (16 независимых outputs) сохраняет исходный порядок суммирования и число весов, тестируется побитово F32/F64. Повторная проверка должна показать фактические wall/RSS и идентичность MIDI. Переменная PIANINO_DETTATO_CPU_LIMIT (1–4) только уменьшает доступный лимит, отдельная ручная CI опция compare_workers сравнивает один и автоматическое число потоков на том же runner. Реальные записи и полные композиции ещё не приняты.


## M1.111 · Локальность вычислений CPU

Независимые выходы 16/8/4 имеют фиксированные аккумуляторы, точечные свёртки обрабатывают до четырёх строк одним блоком весов. В GRU входные линейные проекции вычисляются по 32 позиции, рекуррентные ворота и порядок времени не меняются. Depthwise/pitch-mix хранят коэффициенты по tap, channel, без дополнительных постоянных копий. Все операции сохраняют отдельное умножение и сложение и исходный порядок вкладов в каждый выход. Потребуется сравнение исходного MIDI и времени на оригинальных весах; ни ускорение, ни готовность к релизу не заявляются заранее.


## M1.113 · Streaming pointwise projection

M1.112 measured 53.211s and profiled 55.554s on the identical 1.5s synthetic excerpt, exact MIDI unchanged. Across CI runners, not a controlled hardware comparison. LaneBlock now processes 64-row panels using the checked packed kernels with unchanged GELU/residual arithmetic. It reuses mixed storage and avoids full expanded hidden/result grids. Tests compare the original full-grid chain bit-for-bit at multiple worker counts and partial panels. Opt-in nested lane timings are reported separately from parent layer timings. Production remains experimental until full musical/throughput acceptance.


## M1.114 · Контролируемое сравнение CPU kernels и расширенный synthetic corpus

M1.113 original-weight smoke: 45,771 с/345 944 KiB peak RSS, formatted build 35,073 с/346 136 KiB; exact MIDI сохранился. Измерения на разных runner. На pointwise pair приходится примерно половина времени, поэтому новый portable split tile уменьшает число одновременно живых аккумуляторов, сохраняя порядок операций. Старый wide tile доступен только явным diagnostic env PIANINO_DETTATO_DENSE_KERNEL=wide. Оба сравниваются одним release бинарником, отдельно в полном inference и microbench. Новый default push проверяет пять синтетических фрагментов; drum router decision и числовая ошибка <=0,05 входят в диагностическую приёмку. Реальные записи/длинные композиции/итоговая производительность остаются открытыми.


## M1.115 · Музыкальный sampled-render

Повторно используется исходный P06-dusk (30 нот; 10,97 с, 44,1 кГц) из предыдущей приёмки Basic Pitch: pinned WAV/MIDI/quality.json. Разметка берётся из оригинального MIDI, сверяется независимым mido-парсером с прежними результатами до запуска моделей. Это более сложная полифоническая композиция с реальными фортепианными сэмплами, но не live recording. Full включает все шесть случаев; sampled запускает только P06, пока уже идут полные synthetic прогоны M1.114. Пороги parity и router не ослаблены.


## M1.116 · Реальное восстановление с оригинальными весами

Отдельная Windows-проверка запускает два сегмента на реальных pinned моделях, убивает собственный worker после подтверждённой публикации первого сегмента и начала второго. Восстановление живого процесса должно быть запрещено; после kill выполняются явные recover/retry, read-only inspect, resume и export. Итог сравнивается побитово с новым непрерванным запуском того же native graph на неизменённом источнике. Проверяются старые attempt/cache hashes, отсутствие WAV в экспорте и отсутствие повторного вычисления первого сегмента. Это синтетический источник с оригинальными весами, не подтверждение музыкальной точности реальных записей. CI evidence обязателен.


## M1.117 · Результаты расширенных проверок и атрибуция ошибок

Два независимых full synthetic прогона дали F1=1,0 по совпадению native/upstream на всех пяти случаях, включая тишину и ударные. Однако истинная разметка mixed-44k: F1=0,444 у обоих движков. P06-dusk: 30/30 истинных атак Rust, 28/30 upstream; parity F1=0,9655, истинный F1 по отпусканиям Rust 0,6667, MAE 136,8 мс. Native 98,45 с/431 МиБ против upstream 43,71 с/1529 МиБ. Приёмка не закрыта. Добавлен отдельный индексный отчёт о shared/upstream-only/native-only misses, timing, program, velocity и percussion, не изменены прежние правила matching. A/B wide/split побитово точен, но не гарантирует ускорение на каждом CPU. Windows ZIP timeout устранён изменением bounded budgets и явными prerequisites UI/packaging, без пропуска обязательных проверок.


## M1.118 · Адаптивное CPU ядро

Предыдущий controlled A/B показал, что split выгоден не на каждом процессоре. Однократная калибровка двух основных pointwise размеров на синтетических данных выбирает один из побитово одинаковых portable kernels с медианой пяти чередующихся пар измерений и запасом 3%. Нет сетевых вызовов, новых зависимостей или сохранения пользовательских данных. При явном wide/split калибровка отключена. В receipt видны выбранный алгоритм и фактические измерения. Trained-model smoke сравнивает выбранное ядро с противоположным; exact MIDI требуется. Приёмка скорости и реальных композиций остаётся открыта.


## M1.119 · Поэтапная диагностика нот

Оригинальная Windows queue acceptance 49374459957 завершена успешно (прерванный двухсегментный native inference, 1 восстановленный и 1 новый сегмент, MIDI побитово равен непрерывному, точный экспорт). Для точной локализации musical errors добавлена отдельная команда --dettato-native-trace (до 16 секунд, не более 4096 нот на фазу). Она сохраняет исходный граф/математический путь, выдаёт три ограниченные партии нот в stderr только при явном диагностическом запуске, с обратным преобразованием времени и связями source index. В evaluator сравнение с исходной разметкой на каждой фазе и отдельный JSON lineage; уверенность распознавания и MIDI velocity proxy не выдаются за физическую громкость. На P06-dusk 9 из 30 отпусканий не прошли допуск одновременно у обоих движков; нужны измерения по фазам и более широкий независимый корпус до изменения модели/порогов.


## M1.120 · Акустический эксперимент

P06-dusk trace verified: 30/30 атак, transcriber release F1 0,60, Evidence 0,6667, GrouperInput 0,70, итог 0,6667; 25 поздних отпусканий, средняя signed +89,13 мс. Добавлена отдельная явная команда --dettato-native-acoustic: ограниченный контекст, общая harmonic envelope по высоте, относительная динамика по инструменту и осторожное сокращение длительности только при локальном падении энергии. Воздержание при неоднозначном звуке, отсутствующем контрасте или пересечении гармоник. Базовая модель, кэш, очередь, обычный экспорт и Basic Pitch не изменены. Медианный MIDI anchor — эвристика, не восстановление исходной силы нажатия; нужны сравнения на независимых материалах и полный quality gate.


## M1.121 · Проверка акустической динамики и отдельный release experiment

Два M1.120 original-weight A/B прогона совпали побитово. Синтетическая динамика velocity MAE 28,8→13,6, P06-dusk 38,833→26,2; атак не потеряно, длительность не изменилась. Поэтому release-v2 — не заявленное исправление, а отдельная проверяемая гипотеза: ускорение локального затухания в log envelope, сравнение модели с постоянным наклоном, воздержание при неубедительном результате. Новая команда study выполняет одну модель и один спектральный анализ, передаёт четыре точных SMF варианта в ограниченных JSON receipts; обычный MIDI сохраняет исходный результат. Никакого изменения кэша, UI или выбора движка. Оценка по независимо заданным synthetic decay envelopes и прежнему P06, exact v1 regression, velocity-only/release-only сравнения. Публиковать результаты только после получения evidence.

Локальные записи: после прежнего `dettato_corpus.py prepare` и `dettato_eval.py graph` явно запустить `dettato_eval.py evaluate --work NEW --host HOST --source PINNED_UPSTREAM --compare-acoustic`. Команда использует один baseline inference, возвращает 4 экспериментальных MIDI-варианта и сравнение с независимой разметкой; ограничение ≤16 секунд и ≤4096 найденных нот на диагностику. Никаких загрузок частных аудиофайлов в GitHub Actions; локальные logs/MIDI содержат производные от записи данные, не публиковать их без разрешения.


## M1.122 · Ошибка release-fit и строгая оценка качества

M1.121 study действительно прошёл на четырёх источниках, но обе матрицы обнаружили 20ms bias hinge-fit на контрольной функции. Дополнительно F1=1 маскировал рост MAE отпускания 24,625→54 мс и 2,995→30 мс. Исправлена функция оценки локального излома: доля объяснённого остатка линейной модели; после поиска применяется консервативная зона неопределённости 64мс (половина 2048 FFT / 16kHz). Порог F1 не ослаблен. Gate отдельно проверяет отсутствие роста MAE и ухудшения относительного порядка динамики, не разрешает компенсировать ошибку отпускания улучшением velocity. v1 сохранён побитово, эксперимент не активирован по умолчанию. Повторная приёмка обязательна.


## M1.123 · Пакет независимых GRU lanes

На одном временном шаге объединены вычисления скрытых состояний до четырёх независимых pitch lanes, сохраняя прежние gates, порядок сложения и forward/reverse зависимости. Бounded scratch, без дополнительного параллелизма. Старый одиночный путь сохранён для точного A/B. В тестах сравнение битов всех промежуточных состояний на неполных группах/тайлах, full residual и worker counts; CI сравнивает оригинальные веса, SMF, segment receipts и суммы фактических GRU timings с тем же CPU kernel. Скорость и память требуют измерений.


## M1.124–M1.125 · Проверенные решения и interior convolution panels

M1.122 strict study 4/4: guard исключил ранее обнаруженное ухудшение release MAE, но не улучшил длительность. Оценка динамики сохранена. M1.123 exact A/B: GRU batch4 не даёт стабильной прибавки (1,79% и -0,87% на уровне GRU) и увеличивает RSS примерно на 3,5 МиБ; default возвращён к single-lane, batch4 остаётся диагностическим. Не смешивать результаты разных машин. Исправлена race в Windows CI между direct print и поздним запросом DIB на анимированном экране: пара снимается внутри одного owner message, все RGB пиксели проверяются даже после продвижения реального playback clock. M1.125 использует bounded lowering только внутренних свёрточных точек с полностью существующими taps, без умножения на искусственные нули; 32-строчные панели используют прежние packed weights и arithmetic. Сравниваются точные результаты и stem timings с row-at-a-time на одном runner. Новые CI gates обязательны; production throughput и live recordings открыты.

## M1.126 · Анализ свёртки и точная пара проекций

[49390041166](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49390041166) и [49390234359](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49390234359) завершены успешно, оба original-weight A/B bit-exact по SMF и segment receipts. Stem (панель/строки) 2.033393/2.068690 с и 3.050095/3.381216 с, сокращение 1,71%/9,79%; wall 28.671520/28.280854 с и 44.628087/44.763438 с, нет стабильного ускорения полного процесса; RSS 346076/346028 и 345880/345980 KiB. Оставить interior panel; не объявлять ускорение всего Dettato. [49390234369](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49390234369) Linux/Windows unit/release/lint/fmt success. [49390041220](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49390041220) интегрированный Windows success: live playing-direct 1 049 088 RGB pixels matched after real clock advance; 100 session checks/4 clean exits. Финальный sibling [49390234361](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49390234361) ещё выполнялся при проверке. Новый hotspot lane_projection_pair (57 вызовов, 14.468020 и 22.294129 с): устранён отдельный выходной буфер pw2, запись в уже потреблённую панель, сохраняются finite gates и порядок residual. Добавлен безопасный, диагностический forced pair (2 независимые 16-lane строки): меньше одновременно живущих аккумуляторов против wide, один проход весов против split; auto остаётся calibrated wide/split. Unit oracle охватывает tails, signed zero, nonfinite и отмену. Smoke сравнивает два forced процесса на одном runner с одинаковым kernel policy для остальных параметров, точным SMF, segment receipts и полными сериализованными note traces; layer calls/time, wall и peak RSS. Full сохраняет предыдущие A/B. Новые изменения требуют CI, нет принятого нового ускорения или полной приёмки; main/stable unchanged.

**M1.126 · Exact formatter and Windows regression receipts.** Prior final [49390234361](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49390234361) completed SUCCESS: playing-direct 1 049 088 exact pixels, 100 session checks/4 clean exits, full integrated Windows package gate passed. New [49392397425](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49392397425) evaluator self-test PASS, formatting job 152019824669 failed only on tile2 signature; exact formatter artifact 16809377098 applied after matching source SHA, hunk line/context and target blob SHA dcc0907e37372ff16326eff0804f012de9597f28. [New projection A/B](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49392397231) and [combined Windows QA](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49392397562) launched; no speed claim until results, full Dettato acceptance open. Main/stable untouched.

## M1.127 · Три CPU-ядра, остаточные панели и атрибуция длительности

**M1.127 · Three-way CPU evidence, exact tail tiles and duration attribution.** M1.126 format [49392581510](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49392581510) passed after exact patch; other jobs still running when checked. Source review found exact_variant requested untraced --dettato-native despite requiring full note traces; fixed to --dettato-native-trace (no relaxing checks). Balanced 6-permutation microbenchmark of wide/split/pair (same four production-shaped matrices), actual original-weight A/B now three separately forced processes on same runner; full reuses that matrix instead of an extra redundant wide/split run. Identical note traces, SMF, segment receipts, worker count, GRU/conv settings. Candidate nomination requires >=3% improvement in both hotspot and wall with <=1% peak RSS growth; auto remains wide/split until repeated evidence. Full-width dense tail of 2/3 rows reuses exact tile2; scalar residual/partial output lanes retained, tests cover 2/3/6/7 rows. Added release-attribution artifact per annotated case: signed duration error, actual stage lineage (introduced/resolved/worsened/improved; distinguish inserted/unlinked matches), final MIDI separately matched by onset, late vs early/missing and mathematically feasible shortening bound <=200ms/25% (not an acoustic proposal, never feeds truth into engine). Existing acoustic v1/v2 and ordinary export unchanged. Combined CI pending; no new speed, release quality or promotion claim. Main/stable unchanged.

**M1.127 · Подтверждённая причина сбоя и анализ предыдущего study.** M1.126 [49392397231](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49392397231) и [49392581509](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49392581509) оба завершились FAIL с `Incomplete note trace` после успешного выхода 0 portable inference; pair не был измерен, не считать это численной регрессией или успехом pair. Исправление флага trace уже в ad03d051. [49393232702](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49393232702) format job 152022799196 SUCCESS, evaluator/corpus/queue self-tests passed, exact formatter diff empty; Linux/Windows unit/release/lint ещё выполняются. [49393232710](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49393232710) three-kernel original-weight diagnostics и [49393232656](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49393232656) единый Windows integrated gate запущены на том же коде. Разбор [M1.122 study 49387133028](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49387133028): dynamics-16k 5/5 ранних offsets, MAE transcriber→final 19.604→24.625 мс (F1=1); damped-22k 1.272→2.995 мс (F1=1); long-decay-16k 4/4 поздних offsets, 243.347→248.359 мс (F1=0); sampled-dusk 25 поздних/5 ранних, 129.322→136.795 мс (F1=0.6667, 30/30 onsets). Первичная ошибка присутствует уже до evidence, небольшое дополнительное ухудшение в последующих стадиях; не приписывать причинность одному слою без per-note lineage. Все release variants в том study оставили длительность неизменной. Следующий эксперимент — применить новый release-attribution к study/real annotated material, не расширять лимит 200мс/25% и не менять default по агрегатному MAE. Стабильная ветка не изменена.

## M1.128–M1.129 · Медленное затухание и расширенный корпус

**M1.128–M1.129 · Slow-release v3 / expanded original-weight study.** M1.127 [49393232702](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49393232702) formatter and both OS unit tests passed, release/lint in progress; [49393232710](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49393232710) three-way forced matrix still running at source read, no promotion. New experimental v3 uses the existing harmonic envelopes, two independent 80/120ms half-support log-slope fits across a wider observation interval, rejects smooth decay/low contrast/insufficient real support/interference/disagreeing fits, stays on the later side of the edge plus 64ms FFT uncertainty, caps edits at unchanged <=200ms/25%, never lengthens. Only where v1/v2 abstain; default engine/queue/cache/export unchanged. One model inference and spectral pass produce six explicit MIDI variants; old v1/v2 exact gates retained. Evaluator adds per-changed-note error attribution and rejects candidate nomination for any worsened or unmatched changed note even if aggregate MAE improves. Expanded release suite retains prior 4 inputs plus two distinct synthetic slow/gentle decay signals (44.1/16kHz); full manual retains other comparisons. Current push runs release suite while M1.127 CPU matrix runs independently; one combined Linux/Windows and integrated GUI gate for acoustic changes. No claim of improved release quality before receipts; real recordings remain open. Main/stable untouched.

**M1.128–M1.129 · Three-way exact CPU result / formatter.** [49393232710](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49393232710) SUCCESS: all three forced kernels exact SMF (21e0e205…c3905a), full note traces and segment receipts. 57 projection calls: Wide 19.445063s / wall 38.192405s / RSS 346064KiB; Split 18.844313s / 37.052985s / 346084KiB; Pair 18.337321s / 36.311083s / 346052KiB. Pair fastest, but vs calibrated Split only 2.69% hotspot and 2.00% wall, below predeclared 3%; no default promotion. Four microbench shapes Wide/Split/Pair medians us: 8288/7465/6626, 8201/7016/6693, 12445/11201/9961, 3421/3078/2766. Do not substitute microbench for original-weight threshold. M1.127 Ubuntu full success, Windows still in progress at last read. [49394123485](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49394123485) offline self-tests passed; format job 152025976591 failed only on two acoustic.rs formatting hunks. Applied exact artifact 16807984850 with source SHA and target c333ddf708cf8abdc8b24963f83bbc7c2db8581f. Per-note identity counting is linear in note count; added corpus-level conservative candidate summary (all changed notes and all measured cases nonregressing, at least one improving case; never accepted). [Expanded original-weight study](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49394123495) and [integrated Windows](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49394123522) still running. No speed or release improvement claim for v3. Main/stable unchanged.
