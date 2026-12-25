# 25 декабря 2026 · исправление колокольчика, retained c835, T34 и T18

## Замечание владельца: пиксельная иконка уведомлений

`57b5b0601a3ee401ac07bf9c3afb4a89d888a3b2` (initial 78005e69, rustfmt-only FAIL 51696839989, точное исправление). Заменены layered GDI округления на кэшированное покрытие в фактическом размере DIB; контур и точка непрочитанных раздельны, фон шапки не закрашивается, фокус отдельный, системная палитра и hit rectangle прежние. [Нативная проверка](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51697181558) SUCCESS: 1 coverage test на восьми масштабах 100–400%, 3 notification tests, exact native performance. Скачан 17812399701, CRC и SHA архива, 107 ответов, 9 PNG и 2 файла независимо сверены, 1 clean exit. Визуально просмотрены фактические before/after crops из launch-880. EXE 7799f3806c8b37308807d527abe05e5a87797e19b07b03ee7124cbac690015bc. Это не новый принятый Portable. Та же проверенная source tree поставлена в отдельную integrated ветку `verification/current-retirement-transfer-combined-owner-workflow-20261225-notification-icon`, без пересборки источника вручную.

## c835 · подтверждённые программные контуры

[Базовый M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907112) verify SUCCESS, 6 первоначальных closure jobs SKIPPED; [Rust](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907158) 6/6, [native](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907098) 5/5, [UIA](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907040) 3/3, [migration](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51692907073) 2/2. Артефакт 17812788909 outer CRC 2324, nested ZIP 15 файлов и 14 SHA verified, 128 stock, manual-feedback PASS. Все пять native архивов: 379 raw response SHA (CRLF), 25 frame SHA/dimensions, 5 saved files, 5 clean exits. Portable 30273152 bytes, SHA 3efcfc7745d6d3b15f34c6063de82de441af20de8148115abfd0e3ef9921e296. Не выдавать предыдущий c835 как новый icon build.

## T23/T35 · точный retained c835 без повторной сборки

[7765240ce0f93575796d42bb9d78c71ec97ab6bb](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51697081411) 5/5 SUCCESS. Из original c835 и прежнего 66944a2b test-only sequence20 собраны unsigned Full/Update sequence21; ephemeral internal signature, actual helper interruption/rollback, independent Linux delivery. Скачаны четыре ZIP, outer CRC/SHA, три вложенных packet CRC, точный nested Portable в Full и Update, 100 actual synthetic lessons. Native trial receipt: 13 trials, 21 observations, 82 commands, 3 helper crashes, 10 clean exits, 16 lease refusals, 2 directory lease refusals. Full 30277860 SHA a9d40dfd72dfa45f55e8c54c1acd8b03f418aab63ddb4aa57e134fb3f3299586; Update 30278263 SHA 89e868ccda39c1804a796802e38a1be383dbfd8518d98a4d768c7f54ca0dc961. Производственный ключ, published channel, физическая приёмка и full_T35 не изменены.

## T34 · изоляция жизненного цикла клиента

[0b1f0cadaafc544754b5ed5600667d6c16b893bd](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51697564711) native + независимый Linux readback 2/2 SUCCESS. На exact retained c835, 4 arms × 2 reversed rounds × 6 cycles, 8 Studio, 256 actual resource samples, 106 exact response hashes, все original runtime identities стабильны. Idle handles 260→260 / 254→254; unbound 255→255 / 254→254; reuse-bound 254→256 / 254→256; recreate-bound 254→255 / 256→256. Ready unbound +0; bind временно +4–5, quit обычно −4; остаётся +1/+2 Event без изменения числа created/dropped providers. Архив 17814155373 CRC SHA d888501fc0157da66b6f8f3a8feac743538029835183c938a232c27e2f1f6673, independent 17814165939 SHA 3dd879c5d3f6310b723d205e6108e34cb848745a16e2f52507a50306b3f3095f, exact JSON equality. Это связь с реальным binding, а не установление allocation stack или устранение утечки. Original strict 50/1000 FAIL остаются; критерии и notification/disconnect не менялись.

## T18

[25ae1ce8d0db5d87f79ab08a0c13ed5221ecf6c1](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51691470684) retry 2628 после HTTP503 завершён, aggregate SUCCESS. 5/5 baseline/reference exact, strict before/after 5/5, changed notes 0, eligible 0. Независимо сверены новый архив 17812530355 и summary 17812670073; 272 notes 2628, MIDI identical dc989d45aa81247327a3b26adfdbd0a869413cc579192e837179b83db665f412. Историческая расширенная 26/30 strict не заменена этой ограниченной проверкой. Нет улучшения, independent holdout и production policy неизменны.

## Текущие проверки icon source

- [51697181558](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51697181558) Pianino native smooth notification icon: success
- [51697997818](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51697997818) Pianino owner first-use native workflow: in_progress
- [51697997834](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51697997834) Pianino exact owned UIA publication and rejected wake: in_progress

Working registry 5380ad1c108e77fdc87c7394012090a729c45fb1; стабильная ветка, production signing и final acceptance не менялись. Все исходные physical/owner/corpus gates остаются открытыми.
