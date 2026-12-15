# Dettato · фактическое исполнение специализированной очереди

15.12.2026. Родитель `80bead184a6c92a60f5618fb3915674648e1ab46`. T18 OPEN.

## Readback до изменения

- Exact 5c026ee: [49518089222](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49518089222), Ubuntu, Windows и format SUCCESS: Debug/Release, Clippy, offline source tests, portable CLI, component labs.
- [49518089208/job 152449972985](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49518089208/job/152449972985): source proof, реальные portable interruption/resume/export, сборка специализированного хоста, actual dual inventory/tamper и отказ specialized restore portable checkpoint SUCCESS. Whole-host Windows AVX2 A/B in progress при чтении. Не считать завершённым.
- Отдельная ранняя ветка recording-summary не является текущей точкой продолжения. Работа ведётся в рабочей Neon-ветке.

## Новый функциональный блок

В существующем объединённом Windows original-weight сценарии добавлен actual AVX2/no-FMA durable queue probe, не только выбор по инвентарю. Повторно используется штатный probe с optional read-only route callback и теми же восьмью verified original files. Портативная очередь и её receipt не изменяются; специализированная очередь изолирована, копия того же synthetic WAV, свой каталог и реальные checkpoint bytes.

Portable planner на фактической очереди специализированного worker подтверждает target и hash до первого checkpoint и после interruption/recover/retry, ровно один доступный segment при resume; portable worker должен отказать в чтении specialized checkpoint. Сам specialized worker запускается в тестовой среде, реально прерывается, восстанавливает один segment и вычисляет другой, экспортирует точный MIDI и сверяет его с independent direct host. Сравниваются исторические source/MIDI, четыре ноты, качество synthetic seam, identity обоих executable и различные target-bound checkpoint receipts. Проверяются неизменность исходной portable queue, модели, fixture и бинарников.

Добавлено пять unit cases (generated receipts, не реальные веса): exact, неверные source/MIDI, отсутствие resume, общая identity/подменённый worker, недопустимая acceptance/seam. Включены в существующую двух-OS матрицу. Никакого нового отдельного Windows workflow, повторного download weights внутри probe, UI auto-dispatch или release.

## Приёмка

Новый код и тесты подготовлены через GitHub API; локальный checkout Rust и Windows в текущем чате недоступны. Новый exact CI и actual specialized original-weight execution OPEN. Прежний Windows A/B также не закрыт на момент readback. Не активировать optimized worker автоматически, не публиковать пакет или каналы. После завершения прочитать exact CI, исправить обнаруженное и только затем рассматривать trusted package binding и execution policy; T18 остаётся OPEN.
