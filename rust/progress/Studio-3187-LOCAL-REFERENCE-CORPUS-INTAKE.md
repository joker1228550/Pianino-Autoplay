# §13.4: локальная подготовка эталонного корпуса

Это инструмент подготовки данных, **не распознавание и не допуск модели**.
Не нужно публиковать аудио, MIDI или разметку в GitHub: CLI работает только с локальным каталогом.

## Минимальный комплект

- 30–64 различные фрагмента с явно разрешённым использованием: собственные записи/исходники, согласованная запись исполнителя или локальная пара, которую владелец вправе предоставить для анализа.
- WAV mono/stereo PCM16, 8–192 kHz, длительность каждого не более 128 секунд, суммарный объём до 4 GiB.
- Не менее 10 фрагментов в каждом независимом наборе (development/final); один исходный источник должен оставаться в одном наборе. Для final — отложенные до настройки случаи, без известного пересечения с обучением.
- В **обоих** наборах: чистое пианино, тихие хвосты, быстрые повторы, педальные аккорды, вокал с сопровождением, смешанный оркестр, ударные, шум, сжатый источник, тишина, повтор ноты через 16-секундную границу.
- Времена начала/окончания, MIDI pitch, GM program, признак ударных, velocity (или явное отсутствие эталонной velocity). Для акустически определённых окончаний, педали и тишины необходима ручная разметка; MIDI note-off не равен затуханию звука.
- Желательно несколько разных записей/инструментов в каждом классе. Для оценки известны прежние и Rust Basic Pitch и Dettato: нельзя выдавать точность одной модели на синтетическом сигнале за прохождение §13.4.

## Локальный запуск

Из корня репозитория:
```powershell
python -m pip install mido==1.3.3
python rust/baseline/tools/recognition_corpus_intake.py --recipe D:/Corpus/recipe.json --plan D:/Corpus/plan.json
python rust/baseline/tools/recognition_corpus_freeze.py freeze --manifest D:/Corpus/plan.json --receipt D:/Corpus/freeze.json
python rust/baseline/tools/recognition_corpus_freeze.py verify --manifest D:/Corpus/plan.json --receipt D:/Corpus/freeze.json
```

Все WAV, эталонные MIDI, recipe и plan лежат в одном каталоге. Существующий plan не перезаписывается. SHA-256 можно вычислить через `Get-FileHash -Algorithm SHA256 <path>` (нужен lowercase hex). Никакой загрузки и автоматического совмещения нет.

Формат recipe — JSON объект с `schema: pianino-recognition-corpus-intake-v1`, массивом `cases`. Пример одного элемента (**это шаблон, не полный набор**):
```json
{
  "id": "piano-01",
  "file": "piano-01.wav",
  "source_sha256": "<точный SHA-256 WAV>",
  "source_group": "performer-recording-01",
  "kind": "recorded",
  "permission": "<действительное разрешение>",
  "provenance": "<владелец, запись, откуда получена>",
  "annotation": "<кто подтвердил соответствие MIDI и WAV>",
  "training_exposure": "unverified",
  "development_history": "new-development",
  "split": "development",
  "classes": ["clean-piano"],
  "velocity_truth": "annotation",
  "reference": {
    "file": "piano-01.mid",
    "sha256": "<точный SHA-256 MIDI>",
    "clock": "human-confirmed-zero-origin-note-on-off"
  }
}
```

Укажите clock только если человек подтвердил, что начало WAV совпадает с нулём MIDI и note-on/off корректно задаёт требуемый эталон, а не просто «эта же песня». Входной SMF0/1 проверяется существующим независимым парсером; порт, GM, ударные и темп учитываются. Неоднозначные пересекающиеся атаки, неподдерживаемые контроллеры (включая CC64 sustain), pitch bends, неверная длительность и изменённые SHA отклоняются. Тишина, педальные случаи и всякая неоднозначная разметка задаются вручную в обычном формате `recognition_corpus_freeze.py`: вместо `reference` заполнить `truth` массивом `{"on": 0.1, "off": 0.2, "pitch": 60, "program": 0, "drum": false, "velocity": 64}`; у тишины — пустой массив. Если velocity не размечена, `velocity_truth: not-annotated` хранит placeholder 64 (не измеренная velocity).

По завершении обычного freeze остаётся запустить **раздельные фактические** legacy/Rust inference обоих движков на тех же локальных WAV, оформить существующий `pianino-recognition-quality-input-v1` (по 4 привязанных runs, точные SHA исполнителя, модели и MIDI, wall/RSS/cache, статус) и независимо прочитать:
```powershell
python rust/baseline/tools/recognition_quality.py --manifest D:/Corpus/plan.json --receipt D:/Corpus/freeze.json --predictions D:/Corpus/PRED/predictions.json --report D:/Corpus/quality.json
```

Запускайте для development, а final — только после замораживания кандидата. Сам intake не выполняет inference и не доказывает разрешение, совмещение, разметку или независимость holdout. Непрерывный длинный прогон, физические проверки, слуховая оценка и production acceptance остаются отдельными.
