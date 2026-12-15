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

## Immediate exact QA readback

Commit [fe20724](https://github.com/joker1228550/Pianino-Autoplay/commit/fe20724d4e03e77a66da874d15a264cdfead481e) confirmed on the working branch, seven changed files. [49520125345](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125345): combined MusicNet/URMP/source/partition Python unit-test step SUCCESS on Ubuntu and Windows (includes five new specialized receipt tests), format job SUCCESS including offline Dettato self-tests. Native Debug/Release/Clippy and portable CLI not yet complete at observation. New [49520125298](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125298) original-weight Windows job started, specialized actual execution not yet reached. Previous [49518089208](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49518089208) actual Windows host A/B still active at observation. No duplication of standalone workflows, no acceptance or activation. Next: read exact completed job outcomes and diagnostics before further package/launcher changes.

## Completed prior development matrix

[49520125345](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125345) exact fe20724 all jobs SUCCESS (both OS, formatter, offline, Clippy and actual portable CLI). Previous real Windows A/B historical MIDI failure diagnosed separately in [cross-platform drift](M1-13-Dettato-cross-platform-drift.md). New specialized original-weight job still active at observation; no activation or T18 closure.

[49520125298/job 152457105307](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125298/job/152457105307) actual AVX2 interruption, same-target resume and export step SUCCESS. Full A/B still running at read, no release acceptance. Earlier Windows historical parity defect confirmed independently by [49523386694](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49523386694); see [cross-platform drift](M1-13-Dettato-cross-platform-drift.md).

## Final exact fe20724 readback

[49520125298/job 152457105307](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49520125298/job/152457105307), completed: raw M1_DETTATO_SPECIALIZED_QUEUE_PASS and artifact 16870218563 confirm actual AVX2 execution, exact synthetic MIDI f6d3dc5845378eb8ef02be0086d2814aa42c6d82d5fe662f4cb7e0e9efe96127, restored/computed 1/1, four notes, isolated target-specific checkpoints, both route receipts and reverse-target refusal, original portable queue unchanged. Specialized queue scope PASS; whole workflow FAIL on subsequent historical real Windows MIDI gate, not on queue execution. Repeated same-machine speedup 1.841x short and 1.809x real. T18 OPEN; [numeric portability](M1-13-Dettato-numeric-portability.md).
