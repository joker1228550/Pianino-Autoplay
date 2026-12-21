# Pianino 3.18.7 · фиксация корпуса качества §13.4

Добавлена независимая офлайн-проверка структуры корпуса: `rust/baseline/tools/recognition_corpus_freeze.py`.
Она не загружает музыку, не запускает модели и не подтверждает музыкальную приёмку.
Формат отдельный от существующего пятитрекового recorded-development evaluator.

## Контракт

JSON: schema = pianino-recognition-corpus-plan-v1, cases = массив 30–64 объектов.
У каждого объекта обязательны id, file, source_sha256, source_group, kind, permission,
provenance, annotation, training_exposure, development_history, split, classes, velocity_truth, truth.
file — безопасное имя PCM16 WAV рядом с манифестом; 8–192 кГц, mono/stereo, до 128 с.
Общий лимит 4 GiB. truth — независимая разметка с on/off (секунды от начала файла),
pitch/program (0–127), drum (bool), velocity (1–127). При velocity_truth=not-annotated
используется только placeholder 64, а не измеренная громкость.
kind: recorded / sampled-render. permission, provenance и annotation — непустые
описания оснований использования, происхождения и разметки.
source_group — устойчивый ID исходной записи (одинаков для её фрагментов, перекодировок
и производных). Он не может пересекать development и final.

Проверка требует минимум 30 фрагментов, минимум 10 в каждой части и все 11 классов
в каждой части: clean-piano, quiet-tail, fast-repeat, pedal-chords, vocal-accompaniment,
mixed-orchestra, drums, noise, compressed-source, silence, repeat-seam-16s.
Последний класс требует повтор одного инструмента/высоты до и после 16 с в пределах
секунды от границы. Тишина имеет пустую разметку; проверяются согласованность
меток пианино/ударных и точные границы нот. Остальные акустические свойства требуют
внешней проверки по аудио; метка класса сама по себе их не доказывает.

Разделение: split = development / final. training_exposure = known-overlap /
unverified / declared-unseen. development_history = previously-used /
new-development / reserved-before-tuning. final требует reserved-before-tuning и
не допускает known-overlap; development не допускает reserved-before-tuning.
Это проверка заявленных сведений, а не доказательство реальной независимости:
ложные source_group, иные нарезки, перекодировка с изменённым PCM и скрытое
использование данных при настройке не определяются автоматически.

Дубликаты отклоняются по SHA-256 целого WAV и SHA-256 PCM с геометрией, даже при
разном контейнере; проверяются исходные байты и канонический хэш разметки.
Файл фиксации не содержит аудио или полной разметки и не перезаписывается.
Изменение манифеста, аудио или receipt после фиксации приводит к отказу verify.

## Локальное использование

```sh
python -B rust/baseline/tools/recognition_corpus_freeze.py freeze --manifest plan.json --receipt freeze.json
python -B rust/baseline/tools/recognition_corpus_freeze.py verify --manifest plan.json --receipt freeze.json
cd rust/baseline/tools
python -B -m unittest -v test_recognition_corpus_freeze
```

Локально **17/17** тестов на генерируемых транспортных PCM-фикстурах прошли.
Две исходные версии подтверждены точными Git blob SHA:
f56490f4d7e7ee673d52a387e3131bed83e592a9 и 1cb010498777de5e6de1b5cb982c05a6de3cb505.
Добавлена отдельная проверочная ветка CI и тест в общую матрицу.
Ограничения 10+10, 64 случая, 128 секунд — технический выбор этого валидатора, а
не замена требований ТЗ. 30-минутная задача, ненулевой старт, край окна, обрыв,
нагрузка, кеш, оба движка, независимое прослушивание и подтверждение происхождения
остаются отдельными проверками. Настоящий размеченный набор 30+ здесь не собран;
генерируемые unit-фикстуры не засчитываются как музыкальный корпус. Статусы
accepted, independent_holdout_verified и recognition_measured всегда false.
