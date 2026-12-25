# Цель проекта · завершить полное ТЗ Pianino Studio 3.18.7 на Rust

## Опубликованная рабочая точка · 25 декабря 2026 · продолжение C3

После прямого разрешения владельца опубликован `944f51d4fdb05e626276927faf7b96e5b7910b17` в `implementation/autonomous-cycle-20261225-c3`; полное дерево точно соответствует сохранённому `6e88db2`. [Нативное Windows-сравнение](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51824565975) **SUCCESS**, скачанный артефакт независимо проверен: оба ожидаемых старых сбоя воспроизведены, оба исправленных сценария завершились успешно. [Точные результаты](rust/progress/studio-3187-20261225-autonomous-c3/native-audio-944f51d4.json) и [журнал](rust/progress/studio-3187-20261225-autonomous-c3/README.md). Основные Rust/M0/current-bundle/signed-models прогоны продолжаются. Следующий блок: время жизни окна моделей, сохранение выделения/фокуса очереди и короткие проверки учебных режимов/обновления на точном Portable. Это не приёмка полного ТЗ или готовый выпуск; main/stable и постоянный канал обновлений не менялись. Ниже сохранена история предыдущих точек.

## Локальная точка · 25 декабря 2026 · автономный цикл C3

[Полный журнал и ограничения](rust/progress/studio-3187-20261225-autonomous-c3/README.md) · [точные локальные проверки](rust/progress/studio-3187-20261225-autonomous-c3/evidence.json). Новые программные изменения — `62e645e7032f2b5491eaa36ac37552f28270962e`, ветка `implementation/autonomous-cycle-20261225-c3`, база `934dd23f`. P09 проверяет отказ источника на границах подачи PCM, Start/Resume и завершения; фильтр тихого хвоста сохраняет исходную шкалу и отмену; учебные повторы сохраняют попытку при отказе и точную поправку Virtual Piano; очистка окна проверки звучания отложена до выхода из нативного callback. Linux debug/release — по 2769 passed, 0 failed, 83 ignored. Строгий Clippy для Linux и Windows MSVC target пройден; это не исполнение Windows.

**Новая ветка не отправлена.** Автоматическая проверка дважды отклонила push и потребовала прямого разрешения пользователя на публикацию этой новой рабочей ветки, в том числе после подтверждения владельца и прав подключённого GitHub. Новые Windows CI и M0 не запускались, полного выпуска нет. Продолжить с сохранённых коммитов после такого разрешения; main/stable и постоянный канал обновлений не менять. Канонический удалённый журнал остаётся на `16c241f0`, это отдельная локальная точка. Полное ТЗ и прежние критерии приёмки открыты. Актуальный T24 — один процесс 21000 секунд (5 часов 50 минут), прежние 8 часов исторические.

## Рабочая точка · 24 декабря 2026 · T43 точное сокращение PCM, T18 кластер, T23/T35 retained closure

[Фактический журнал](rust/progress/Studio-3187-20261224-CLUSTER-WAVEFORM-API-CLOSURE.md) · [реестр](rust/progress/CURRENT-OPEN-TZ-20261224.json). Точный Portable `369afaf9`: [T23/T35](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51557305764) 5/5 SUCCESS без пересборки, 100 starts/stops, 13 native trials, rollback and independent delivery; тестовый signer only. [PCM](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51556981289) 2/2 OS, 2892 ordinary tests total (Windows 1612/Linux 1280), 5 exact pairs each OS; median component Windows 7.608→6.682 ms, Linux 10.285→6.807 ms. Exact source staged `405af19d` on independent combined branch, not promoted before combined proof; current `f3cfa2c2` 17/19 SUCCESS at observation. [T18 cluster](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555803861) corrected core+format pass and [original](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555389794) four exact real MIDI pairs; no established full-engine improvement, keep isolated. [T34 API](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51556144312) diagnostic success, all four UIA strict screens FAIL, no causal repair. Long soak not restarted. No production acceptance/publishing.

## Рабочая точка · 24 декабря 2026 · исправление UIA dispatch, проверенный Portable и границы T34

[Фактический журнал](rust/progress/Studio-3187-20261224-DISPATCH-CONTENT-API-RESULTS.md) · [реестр](rust/progress/CURRENT-OPEN-TZ-20261224.json). Предыдущий комбинированный код `369afaf9b8dd11cf6f7c27ef731816c75ac3f9dd`: 15/15 SUCCESS, [M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550229193) actual verify, скачанный ZIP и независимый CRC/SHA readback; 128 stock imports, 161 clean exits. Текущий код `f3cfa2c2db34ee0cc010cbd790b47a9e9e15c927`: точное проверенное дерево `f903db74f6a040ab07362de4822dc33c8120930a`, исправлены stale capture kind и явные native mutations, [core](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555029600) 2/2, [focused](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555029587) SUCCESS, новый combined 15/19 success на момент записи. [T18 component](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51554180935) 2/2, [original model](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555244622) coverage FAIL на обеих ОС, четыре MIDI пары точны, но shortcut=0, кандидаты не включены. [T34 atomic API](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555728920) 2/2 diagnostic, full UIA medians 256→260/256→258 FAIL. Long 21000s soak не перезапускался. Full acceptance и публикация не разрешены.

## Рабочая точка · 24 декабря 2026 · реальная 1800s durable queue завершена

[Журнал](rust/progress/Studio-3187-20261224-SEMANTIC-INTEGRATION-AND-COHORTS.md) · [реестр](rust/progress/CURRENT-OPEN-TZ-20261224.json). [51498571988](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51498571988) 5/5 SUCCESS including independent readback: 1800s actual source, 113 contexts, 3 actual attempts with interruptions 38/76, 338 notes, detached export and historical partition MIDI exact. Ordinary uninterrupted and full T18 not accepted. Combined `369afaf9b8dd11cf6f7c27ef731816c75ac3f9dd` current suites 12/15 success so far; [P09 paused CPU](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550229134) median cycles 44118282→2190994 and polls 779→37, component only. [T34 actual UIA-client exit tail](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550944666) new diagnostic-only experiment, previous strict FAIL unchanged. Long T24 21000s not restarted. No final acceptance or publishing.

## Рабочая точка · 24 декабря 2026 · обе независимые группы интегрированы, T34 cohort readback

[Фактический журнал](rust/progress/Studio-3187-20261224-SEMANTIC-INTEGRATION-AND-COHORTS.md) · [единый реестр](rust/progress/CURRENT-OPEN-TZ-20261224.json). Новый рабочий код `369afaf9b8dd11cf6f7c27ef731816c75ac3f9dd`: точные три исходника P09/atomic settings search admitted after dual OS and [51547903335](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51547903335) native main+settings+transfer SUCCESS (150 clean exits; 290 transfer values). Ранее точная семантическая оптимизация интегрирована c33dc448. Новый combined набор 15 suites, exact M0 [51550229193](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550229193), interaction [51550229393](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550229393). Новый [T34 51549531643](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51549531643) диагностический 2/2 SUCCESS, 200 циклов, 1200 наблюдений; native stable 241→241/235→235, full UIA FAIL 256→269/257→259. Ни одной наблюдаемой потери Event signatures между пробами; не доказано тождество объектов или причина. Старые строгие FAIL сохраняются. Никакой публикации/физической или окончательной приёмки.

## Рабочая точка · 24 декабря 2026 · семантика T33, точный Portable и новый T34 эксперимент

[Журнал фактических результатов](rust/progress/Studio-3187-20261224-SEMANTIC-INTEGRATION-AND-COHORTS.md) · [реестр незакрытых требований](rust/progress/CURRENT-OPEN-TZ-20261224.json). Предыдущий интегрированный e97848f1: [Windows M0 verify 51542740071](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51542740071) SUCCESS, 15-файловый Portable, 128 stock imports, 4 ranked speeds; зависимые closure jobs SKIPPED. Новый рабочий код `c33dc4487dae6346b5d4ab0dab2c431fd33a3b8a`: точные проверенные исходники T33 после двух OS и focused Windows SUCCESS; 10066 nodes, median 30 validations Linux 40.034→12.420 ms / Windows 79.838→18.538 ms; только измеренный компонент. [51547903335](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51547903335) исправлен отсутствующий pinned legacy compatibility source для retained settings/P09 transfer; [51549531643](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51549531643) новый diagnostic-only cohort experiment, прежний строгий T34 FAIL не закрыт. Длительные T18/T24 не перезапускались. Состояния полной приёмки не повышены, production release не разрешён.

## Рабочая точка · 24 декабря 2026 · M0, T16, T18, T23, T34, T43

Единый [реестр незакрытых требований](rust/progress/CURRENT-OPEN-TZ-20261224.json) фиксирует 9 этапов, 42 маршрута, 46 сценариев P09, 65 исторических групп и 20 условий финальной поставки. Состояния полной приёмки не повышены. Рабочий код `66944a2b04e07202f47d2b12a7ba67f70e3d3de4`, [исправление упаковки и интеграция P09](rust/progress/Studio-3187-20261224-RETAINED-PACKAGER-AND-CLOSURE.md); актуальная общая проверка [51529635541](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51529635541), [Rust 51529635476](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51529635476). Отдельный кандидат T16/T34 `c602e11a7222638eca11ac8b6dfe949f39c4c2db` (ветка verification/catalog-durable-current-20261224), фактические проверки и следующие действия указаны в реестре. Старый T18 [51498571988](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51498571988) не отменён. Не публиковать промежуточный релиз и не менять ключи, stable/main.

## Рабочая точка · завершены 113 контекстов и непрерывный программный прогон 21 000 с · 23 декабря 2026

[Журнал фактических результатов и новых кандидатов](rust/progress/Studio-3187-20261223-LONG-RESULTS-AND-NEXT-CANDIDATES.md) — T18 12/12 jobs SUCCESS, 113 реальных вычисленных контекстов, MIDI assembled; uninterrupted/resume/strict musical gates still open. T24 5/5 SUCCESS, 21000.016 s/4200 cycles independent resource screen, not physical eight-hour. Current 27fdf34d full Rust + native M0 PASS. T34 strict actual 50/1000 FAIL; new exact half-tap safe optimization, current A/B internal Update and corrected nested Full reader running. No release or lowered criteria.

## Рабочая точка · 28/28 программных комплексов, интеграция оптимизации и параллельные контексты · 23 декабря 2026

[Подробный журнал](rust/progress/Studio-3187-20261223-INTEGRATED-OWNED-AND-LONG-PARTITIONS.md) — обе группы 16+12 SUCCESS; exact owned UIA integration aa7ef06b, 3.58x Windows/3.32x Linux measured component, strict T34 not closed. c49469ee full/focused/Portable PASS; current combined 53810941 five checks running. Original maximum-duration Dettato 51306759934 fresh/resume deadline FAIL; new shared exact evaluator and eight actual full-source context jobs [51380179852](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51380179852) dual-OS controls PASS, all eight started, 113 contexts plus exact short A/B required. No uninterrupted/queue/music/physical acceptance substitution. No release.

## Рабочая точка · все 16 текущих suites PASS, native T23 и перенос PASS · 23 декабря 2026

[Подробный журнал](rust/progress/Studio-3187-20261223-TRANSFER-UPDATE-OWNED-BATCH.md) — 16/16 software suites on exact integrated P09 owner source 685dab0e, all actual focused native migration/archive/profile/pending recovery and independent readback 51372643551 SUCCESS on isolated c49469ee; candidate full matrix/M0 still active. T23 [51371290837](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51371290837) 3/3 SUCCESS on exact prior integrated 49fe28dd Portable, internal sequence17/18 only. New twelve current complementary suites launched, independent T34 owned-scene/failed-Invoke rollback code 38f88d7c tests pending. T18 strict 0/12, T34 total handles open, long jobs retained; no physical/publisher acceptance or release.

## Рабочая точка · библиотека интегрирована, актуальный native Update PASS, новая проверка T34 · 23 декабря 2026

[#58](https://github.com/joker1228550/Pianino-Autoplay/pull/58) exact 871d047b [51320704368](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51320704368) Windows/Linux 2/2 SUCCESS, merged 4ea69b65. Actual five balanced 10000-file pairs, exact reports 8000 checked/2000 invalid skipped/3 groups. Windows reference 563.494500→two workers 341.464800 ms (1.65x; streaming serial 566.448200); Linux 87.935396→48.147565 ms (1.83x; streaming serial 94.350362). 8+8 audit, 4+4 worker, 79+80 bundle test executions, native build/Clippy passed. No full-app or peak-memory improvement claim. Current integrated M0 51322602755 / full matrix 51322602702 pending; focused current bundle 51322602679 SUCCESS. Prior full 51319030215 cancelled by newer merge, not PASS.

T23 exact current candidate [51321757018](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51321757018) 3/3 SUCCESS on isolated 921371b8, full native startup acknowledgement, interruption/retry/rollback/preservation and independent Linux delivery readback. Candidate Portable from 826799a9, internal sequence17→18; no production signature/release. [#60](https://github.com/joker1228550/Pianino-Autoplay/pull/60) brought only the tested versioned V1/V2 startup journal reader into development, retaining historical fixture pins; exact 9e5435f5 [51324119108](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51324119108) both OS controls SUCCESS, merged bd4896d6. New current test fixture remains pinned separately.

T34 strict [51316116331](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51316116331) native and independent strict readback FAIL: actual 50-cycle handles 258→270, 1000-cycle 257→268; private growth .81%/7.39%; all 1653/33003 retired custom providers disconnected/dropped, zero failed disconnects, 13 live, 0 retired. Main/native route attribution native stable 235→235 both rounds; UIA routes increase. Previously calibrated Event remains an observed type, not proven allocation origin. [#59](https://github.com/joker1228550/Pianino-Autoplay/pull/59) separate diagnostic-only candidate: one STA-local generation-bound native host ref (CI opt-in only), correct native IUnknown AddRef/Release, no event suppression or changed stale authority; original reference route unchanged. Explicit same-binary 400 balanced modal cycles and original strict 50/1000 candidate cycles, actual host factory/hit counts and independent negative controls. Initial fmt refused, corrected 094db27e; [51324253701](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51324253701) controls SUCCESS, native pending. No resource fix claimed.

MusicNet [51315339111](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315339111): freeze SUCCESS, 8/10 three-fragment groups completed SUCCESS; 2416 and 2628 still running, aggregate and strict quality pending. Expanded historical original-weight [51314209807](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51314209807) 4/4 workflow SUCCESS as diagnostic, additional_strict_gate false; 2382 Windows historical/quality mismatch retained, 2416 exact and nonregression both. No mathematical promotion. Current long [51315082924](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315082924) M0, 100 lessons and unsigned packaging PASS; one continuous 21000-second soak still running. Dettato fresh/resume maximum-duration [51306759934](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51306759934) two controls PASS, both actual native arms running. No restart of long jobs or weakened quality/handle gates. Physical Windows 10/11, device/cable/game, real historical profiles and 8h continuous physical acceptance remain open. Stable/main/publisher key unchanged.

## Рабочая точка · подтверждённый актуальный Portable, восстановление historical CI и повтор T23 · 23 декабря 2026

Initial 37 workflow batch last snapshot: 30 SUCCESS, 4 FAIL, 3 still running (one native M0+soak, one MusicNet, one strict resource group). These counts are original workflow-level results, not T acceptance. Do not restart successful/in-flight independent tasks. T31 excluded; 42 active routes, 46 P09, 20 conditions retain their actual partial/open statuses.

Current exact M0 [51314209799](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51314209799) SUCCESS; source 21ed18eb, Portable SHA256 7a1f9e0de1cf2575bd53a41f7a8f3500551d011b22724ba4382f3a90876599b6. Separate same-product all-open [51315082924](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315082924) verify and 100 actual T35 lesson starts/stops SUCCESS, unsigned Full/Update assembly SUCCESS, continuous 21000s software soak still running. Source 826799a9, exact tested Portable SHA 3a6a66b47f219193646ac2395cbe48ad8ef3a537fb3467fe553f440d56a27921, bytes 30173798, artifact 17656524607. Full unsigned SHA 8f8c0e30dec4b628f2dcc64f9186b0a9f034d8d1b45859e301f84de68e4f98d9; Update unsigned SHA 055a8e8b921dbfd449b4cab6c63ca2893ba0f9db83836bb9308210efd80b985a. These are test artifacts only.

Current T23 native signed internal proof isolated branch verification/current-native-update-all-open-20261223. Exact previous/current input artifacts and actual successful producer job verified; [51321104617](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51321104617) package and temporary internal signatures plus 59 supervisor tests passed, failed ordinary startup journal independent reader (old 70B frame step on actual PNDIAG02 96B records). Downloaded actual retained artifact 17657477202, actual journal 553B = 73+5*96. Corrected exact V1/V2 parser and 256 record bound; original source/PID/hash/event ordering and absence of manual routes enforced; expanded self-tests PASS. [51321757018](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51321757018) running on exact 921371b8, no current native final admission yet. No production signature or release; internal 17→18 only.

[#57](https://github.com/joker1228550/Pianino-Autoplay/pull/57) merged 92039dc4. [51317964030](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51317964030) 5/5 SUCCESS including historical producer reconstruction, both native original-weight arms and independent reader. Historical 2628 407 notes and exact cross-OS candidate MIDI reproduced, native Windows differs by one tick of one offset, quality_nonregression_both false; no mathematical/default promotion or T18 quality acceptance. Expired evidence recovered by exact source reproduction only.

[#58](https://github.com/joker1228550/Pianino-Autoplay/pull/58) exact 871d047b corrected test selectors (previous --lib audit matched zero tests and was correctly refused). [51320704368](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51320704368) Linux actual 8 audit+4 worker+80 bundle tests SUCCESS, 10000 real file pairs reference 87.935396ms, streaming serial 94.350362ms, dual workers 48.147565ms (1.83x on this Linux runner; serial slower); exact reports, 8000 checked/2000 invalid skipped/3 groups. Windows formatting PASS, actual Windows core/measure pending. No merge or Windows speed claim yet.

Current-bundle and migration corrected rechecks [51318121129](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51318121129) and [51319343273](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51319343273) SUCCESS with independent readers. T24 corrected compatible native smoke [51319165051](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51319165051) actual strict FAIL (median handles 273→274; private bytes 51789824→51757056); separate localization 268→268 PASS does not waive original fail. [51316116331](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51316116331) current overlay strict 50/1000 cycle steps both FAIL, native P09 picker and ordinary journal proof PASS, final diagnostic readback pending. No leak fix. URMP [51315339199](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315339199) diverse SUCCESS, Jupiter actual original-weight native 143 notes vs upstream145, program onset F1 .597222, merged truth groups, strict full-composition gate FAIL; preserve quality criteria. MusicNet [51315339111](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315339111) freeze and 5/10 three-fragment source jobs SUCCESS, remaining 5 in progress. Dettato 1800s fresh/resume [51306759934](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51306759934) still running. Physical audio/keyboard/MIDI, clean Windows10/11, real historical user profiles, authorized game, eight-hour continuous physical acceptance and production publisher remain open; main/stable/public release/key unchanged.

## Рабочая точка · повторная массовая приёмка, восстановление CI и полный аудит библиотеки · 23 декабря 2026

Original batch 37 workflow runs: latest readback 29 SUCCESS, 3 FAIL (all incomplete diagnostic overlay dependencies), 3 in progress, 2 queued. Native group 13/14 SUCCESS: pending current exact M0 [51315082924](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315082924), with 100 lessons, continuous 21000s software soak and current unsigned Full/Update dependent on its success. Recognition/update group 15/17 SUCCESS; pending frozen 30-fragment MusicNet 51315339111 and actual URMP 51315339199. Original resource group strict cycles 51316116331 still running after both cheap gates SUCCESS; models 51316116382 queued. All existing runs preserved, no blanket duplicate relaunch. Integrated #55 full matrix [51314209684](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51314209684) 6/6 SUCCESS. No claim of full T acceptance from software workflow completion.

[#56](https://github.com/joker1228550/Pianino-Autoplay/pull/56) exact 28c5c4f5 [51316860319](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51316860319) Windows/Linux 2/2 SUCCESS; merged ead258ad. All 42 active routes, 46 P09 scenarios and 20 final conditions mapped, T31 excluded as owner decision, no automatic closure. New integrated full matrix 51319030215 queued.

[#57](https://github.com/joker1228550/Pianino-Autoplay/pull/57) adf03669: actual historical frontend FAIL due expired artifacts fixed without bypassing original controls; original exact source and arithmetic producer commits are rebuilt in same run. [51317964030](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51317964030) both reconstructed producer jobs SUCCESS; current native comparisons pending. Fresh reproduction, not recovery of deleted old artifact bytes; extension-only old controls remain external.

Three failed diagnostic overlay routes corrected on isolated refs, keeping failures and strict gates: current bundle 51316116279 missing async import transition barriers, exact matching previous GUI+reader+barrier restored, [51318121129](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51318121129) rerun; T24 smoke 51316116408 ImportError before actual workload (missing execute and development smoke reader mode), matching helper pair restored, [51319165051](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51319165051) rerun; migration 51316116330 selected_snapshot_0 ElementNotAvailableException, matching async GUI+reader restored, [51319343273](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51319343273) rerun. These are harness compatibility corrections, no claimed production resource/behavior fix. Original failures retained.

[#58](https://github.com/joker1228550/Pianino-Autoplay/pull/58) new T15/T17/T34 read-only whole-library duplicate audit: one-pass bounded file SHA/read, canonical PNKEYS01 digest streamed in 256-note blocks, preserve sort/domain/timing, one owner and at most one scoped partition worker, exact group/skip order, reused latest-request lane per Panel; cancellation and panic join before any report. No automatic index edits, deletes or merging. 10000 actual files, original-reference vs streaming serial vs two workers, five balanced comparisons requested. Initial Windows rustfmt corrected exact 965192b0; rerun [51319586346](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51319586346) queued. No performance or memory win claimed yet; dual parse workspace may increase peak memory. Native/physical acceptance still separate.

Dettato full 1800s fresh/resume 51306759934 running. Physical virtual cable and audio/MIDI/keyboard, clean Windows10/11, actual historic profiles, allowed game session, continuous 8h acceptance and authorized publisher release remain open. Production keys/stable/main unchanged.

## Рабочая точка · P09 exact PCM и массовая приёмка всех открытых маршрутов · 23 декабря 2026

[#55](https://github.com/joker1228550/Pianino-Autoplay/pull/55), exact 4bfad5bf [51313040266](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51313040266) 2/2 SUCCESS, merge 21ed18eb. Actual 79 380 000-frame 1800s stereo WAV, 317520044 bytes, five paired scan medians Windows 1935.652200→234.219100 ms (8.26x), Linux 889.249345→166.067237 ms (5.35x), exact report/peak/square_sum/303 waveform bins. 48/96/192k→44.1k cached rational phase interpolation Windows 22.307→7.559 / 39.7766→15.5325 / 75.264→32.3067 ms, exact f32 bits, table 130536/259896/518616 B. Linux 20.466348→7.622181 / 36.667031→15.151966 / 69.148776→30.362533 ms. Full mandatory verified PCM preflight, source SHA/lease, original rounding, physical authorization unchanged. Component measurements exclude source SHA and full performance admission; no whole-session or physical claim. Integrated M0 51314209799 and full matrix 51314209684 pending; current P09 focused 51314209594 and Dettato durable queue 51314209795 SUCCESS. Historical frontend A/B 51314209676 FAIL before inference: artifact 49553123443 missing, independent historical proof unavailable (also 49506896850 artifact inventory empty). No bypass.

[#54](https://github.com/joker1228550/Pianino-Autoplay/pull/54) [51311056711](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51311056711) 4/4 SUCCESS: actual same-binary full original graphs, 1759-1 and 2628-1 exact five tensor digests and exact MIDI on each OS. Paired window wall Windows 110.579→111.517 / 113.524→111.361 s, Linux 113.629→111.673 / 113.936→111.846 s. Peak paired Windows 367841280→571265024 / 370294784→573906944 B, Linux 393940992→630235136 / 397131776→633618432 B. No meaningful speed benefit; memory ~55–60% higher. Owner-only also no consistent gain. Do not promote either candidate or count as optimization admission. Keep reference default. [#49](https://github.com/joker1228550/Pianino-Autoplay/pull/49) long Dettato watchdog actual 1800s fresh/resume 51306759934 still in progress.

### Массовый запуск по запросу владельца — 36 suites + 1 inventory workflow

Actual GitHub launch confirmation, not completed acceptance:
* Native group [826799a9](https://github.com/joker1228550/Pianino-Autoplay/tree/verification/all-open-tz-native-20261223), 14 workflows. Current exact M0 [51315082924](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51315082924) with dependent 100 actual lesson starts/stops, continuous 21000-second hosted Windows software soak, independent readback, current unsigned Full/Update packet assembly. Dependent jobs cannot use an old package if current producer fails. Focused picker 51315082983, accessibility 51315082935 and editor 51315082947 already SUCCESS at readback; other suites pending.
* Recognition/update group [afdceb2e](https://github.com/joker1228550/Pianino-Autoplay/tree/verification/all-open-tz-recognition-20261223), 17 workflows, actual Basic Pitch maximum 1800s, frozen MusicNet 30 excerpts, URMP, quality, codecs/link/dual output, signed fixture model channel, P09 and bounded internal update/rollback/owner recovery. Historical update fixtures retain their original pins; not current signed package acceptance.
* Strict resource diagnostic overlay [1ad48098](https://github.com/joker1228550/Pianino-Autoplay/tree/verification/diagnostic-endurance-all-open-20261223), 5 workflows incl [51316116331](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51316116331) strict native 50/1000 cycles and [51316116408](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51316116408) actual T24 short mixed-journal smoke. Exact earlier diagnostic overlay on current product; 3 win.rs edits reconciled without losing current modal owner; not production merge or claimed resource fix.
* [#56](https://github.com/joker1228550/Pianino-Autoplay/pull/56) launch ledger exact 28c5c4f5, [51316860319](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51316860319) queued. Correct stale checklist count 18→20 (actual §19.2 contains 20 conditions, none removed); reject extra/duplicate/missing items and enumerate all partial/open P09. [Machine-readable mapping](https://github.com/joker1228550/Pianino-Autoplay/blob/28c5c4f5e321d52834bceb06768edd76d785c29d/rust/progress/OPEN-TZ-BATCH-20261223.json) covers 42 active T routes and 46 P09 cases; 36 real run IDs in three batch refs. T31 remains owner-removed. Mapping is related software proof, never full acceptance or completion status.
* Full eight-hour single-session physical test, actual Windows 10/11 clean installations, hardware/virtual cable/game, real historical user profiles and explicit owner production publisher authorization remain external. Hosted soak 5h50 != 8h. No changes to T acceptance thresholds, stable/main, actual production key or public release.

## Рабочая точка · завершённое восстановление очереди, LaneNet CPU и доказанный класс UIA-ресурсов · 23 декабря 2026

[#48](https://github.com/joker1228550/Pianino-Autoplay/pull/48) corrected exact ba52af7f: focused [51303264511](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303264511) 2/2 SUCCESS and full native package/Portable [51303264600](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303264600) SUCCESS. The prior stale-refusal failure remains recorded. Mechanically resolve conflict with later development at aee870ac, preserving #47 workflow branch filter, #51 worker lanes and #52 queue timing; exact transaction/receipt/test blobs unchanged. Combined [51310578448](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51310578448) 2/2 SUCCESS, migration diagnostics [51310578594](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51310578594) 2/2 SUCCESS. Merged 134de1b5. Combined branch native [51310578466](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51310578466) still running; integrated development full matrix [51311551735](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51311551735) and native [51311551630](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51311551630) pending. No release/power-loss guarantee.

[#52](https://github.com/joker1228550/Pianino-Autoplay/pull/52) integrated 2dae0b91: [full matrix 51305339398](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51305339398) 6/6 SUCCESS and [M0 51305339928](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51305339928) SUCCESS including package/extracted Portable. Prior measured exact timing gains remain unchanged.

[#53](https://github.com/joker1228550/Pianino-Autoplay/pull/53) exact c9b73dd3 [51307567760](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51307567760) diagnostic controls/native/readback SUCCESS. Actual 600 cycles (12 sessions), numeric type 18 calibrated Event on same runner, all settled histogram growth in those sessions Event. Total handle medians round1/round2: native 241→241 / 235→235; bind-only 253→254 / 253→254; search-only 256→259 / 256→259; invoke-only 256→258 / 256→258; root reuse 256→258 / 257→257; repeated main UIA 256→259 / 257→259. Strict resource screen 3/12 PASS (both native, one root reuse), 9/12 FAIL; all retired custom providers dropped, zero disconnect failures/retired remaining. Rebinding alone is not sufficient explanation; allocation origin unproven, no resource fix/admission. #32/#43/#53 remain diagnostic only.

[#54](https://github.com/joker1228550/Pianino-Autoplay/pull/54) new T18 work on dominant LaneNet graph cost (previous real 1759-1 Transcriber Windows 123.46s of 130.32s). Two explicit CPU scheduling candidates: caller owns one exclusive partition (N−1 spawned workers), and bounded two adjacent padded windows with cap/2 per graph, one buffered result, strictly chronological original probability/half-tap accumulation. No changed weights, input, arithmetic, checkpoint identity or default; pair may raise peak memory. Initial workspace sparse checkout missing signed.rs fixed, exact formatter patch applied. Exact 0c4f82c0 [51311056711](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51311056711) both core jobs SUCCESS: 206 recognition tests and 167 Dettato tests with caller partition enabled per OS (21/18 ignored), bit-exact synthetic window/padding/caps/order, join/cancel/panic and Clippy. Actual same-binary full four-graph comparison of three arms on two frozen MusicNet excerpts per OS now running, including five tensor digests, exact MIDI and resource counters. No original-model parity or speedup claim yet. [Журнал](https://github.com/joker1228550/Pianino-Autoplay/blob/0c4f82c0076ea6aab03d3a54b5972cdfb3287fc8/rust/progress/Studio-3187-20261223-DETTATO-WINDOW-WORKERS.md).

[#49](https://github.com/joker1228550/Pianino-Autoplay/pull/49) [51306759934](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51306759934) both controls and native builds SUCCESS; fresh/resume 1800s still running. Old resume failure at fixed 30min/10 of 113 remains recorded; watchdog candidate not yet integrated. Full real musical T18, strict T24/T34, physical T43 and release OPEN. Stable/main/public release/keys unchanged.

## Рабочая точка · быстрый расчёт очереди, исправление Dettato timeout, изоляция UIA · 23 декабря 2026

[#52](https://github.com/joker1228550/Pianino-Autoplay/pull/52) exact f54005c1, [51304314521](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51304314521) 2/2 SUCCESS, merged 2dae0b91. Both OS 84 renderer tests (1 ignored benchmark), exact timing for 1134 combinations and invalid/cancel controls, 4 queue worker tests, Clippy/native build. Five paired 150000-note median Windows 79.665700→12.795600 ms (−83.94% component wall), Linux 45.383747→7.105725 ms (−84.34%); exact source frames 75004842, playback frames 60004932. No claim about audio throughput or overall UI latency. Integrated matrix [51305339398](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51305339398) Linux/format/historical SUCCESS, Windows/final readback pending; M0 [51305339928](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51305339928) pending. Previous 51810616 full matrix cancelled when new merge started; do not count it as PASS.

[#49](https://github.com/joker1228550/Pianino-Autoplay/pull/49): downloaded exact actual resume artifact 17651245310 from [51298410836](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51298410836). Plan 44.1 kHz/79 380 000 frames/113 segments, live recover refused, first checkpoint committed/forced exit/recovered, 1 restored and 9 computed. Native terminal timed-out at 1800.9988854s (CPU 6724.359375s, peak 492199936 B); read-only inspect verified 10/113. Root cause of this failure: fixed wall limit, not mismatching prefix. Implemented bounded native runtime watchdog 090ff61d: Basic Pitch unchanged 30min wall; multi-context Dettato 30min inactivity renewed only after sequential newly computed nonfinal context, absolute 6h per attempt, restored/duplicate/skipped/invalid/late progress cannot extend. Source 1800s, original weights, quality, cancellation and explicit retry unchanged. Capture terminal state and prefix/history even on failure, independently verify. [51306759934](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51306759934) both controls SUCCESS: 5 clock tests each OS + 41 Windows/40 Linux queue tests (5 ignored each), formatter, Clippy, reader controls. Native 1800s fresh/resume still running; no completed long MIDI or quality admission claimed. Earlier fresh arm also pending. Keep draft.

[#53](https://github.com/joker1228550/Pianino-Autoplay/pull/53) diagnostic-only on #43 exact c9b73dd3: six matched native/UIA routes × 50 cycles × 2 reversed rounds (600 planned); separate root bind-only, UIA search, invoke, stable root reuse, original native and repeated UIA route. Calibrate numeric handle type indexes with known observer-owned kernel objects, no target handle duplication/object names/addresses. Original strict resource criteria untouched. Retained prior actual native 235→235 both rounds, main/full UIA growth; numeric type 18 not yet identified. [51307567760](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51307567760) independent reader controls 4/4 SUCCESS, pinned asset recovery SUCCESS, actual matched sessions pending. Do not infer root cause from correlation. [Журнал](https://github.com/joker1228550/Pianino-Autoplay/blob/c9b73dd34cd938a02a311daf186f357f0d4785f1/rust/progress/Studio-3187-20261223-UIA-RESOURCE-ISOLATION.md).

[#48](https://github.com/joker1228550/Pianino-Autoplay/pull/48) corrected focused core 2/2 SUCCESS, [51303264600](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303264600) exact native recheck still pending at final package stage. No merge before actual receipt. T18 real recordings, full T24/T34 resource/hardware, physical T43 and release OPEN. Stable/main/public release/keys unchanged.

## Рабочая точка · native inventory admission, bounded queue integration and exact duration plan · 23 декабря 2026

[#50](https://github.com/joker1228550/Pianino-Autoplay/pull/50) exact 6cf6cf45, [51300997914](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51300997914) 2/2 SUCCESS, merged 9dd1290b. Actual Windows five paired 10000-file median 5981.306100→291.630500 ms (−95.12% component wall, 20.51x), exact stable report, Unicode/hardlink/junction, 6 storage/2 destination/4 cleanup/12 reader/15 native data tests, Clippy. Linux portable parser/fallback tests SUCCESS. This is read-only enumeration on CI, not full application startup or atomic snapshot. Integrated native M0 still required.

[#51](https://github.com/joker1228550/Pianino-Autoplay/pull/51) exact e47676d3, [51300898652](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51300898652) 2/2 SUCCESS, merged 51810616. Four actual worker tests each OS, queue regression 9 Linux/10 Windows, native release build and Clippy PASS. 1000 pending replacements under blocked active request → only active+latest actually executed, independent play/duration lane, cancellation/panic/drop verified. Bound per Deck, blocked OS reads still cooperative. Integrated matrix [51303656491](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303656491), M0 [51303656568](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303656568) running. General UIA handle leak remains unresolved.

[#48](https://github.com/joker1228550/Pianino-Autoplay/pull/48) native M0 [51297147266](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51297147266) FAIL at independent package reader: stale queue refusal created empty lease, violating exact no-write inventory. Code fixed in ba52af7f, preflight CAS before any lease creation, second CAS under lease preserved; regression test seeded existing queue without lease. Reader permits only exact inert queue.pnq.lease on successful explicit replacement, retains exact stale/cancel/reopen inventories and previous fixture compatibility. New [51303264511](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303264511) 2/2 SUCCESS; [M0 51303264600](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51303264600) running, do not merge until native readback.

[#52](https://github.com/joker1228550/Pianino-Autoplay/pull/52) new T12/T30/T34: one read-only cancellable dual-tempo duration preflight instead of two full preview compilations, shared note/bank/lifetime/pedal/voice-budget policy, no waveform or seek index allocation for duration. Actual playback renderer retained. 1134 exact duration comparisons plus negative/cancellation controls and all renderer regression, five paired 150000-note measurements requested. Initial formatter refused; exact f54005c1 [51304314521](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51304314521) rerun, no measured speed claim or native acceptance yet. [Журнал](rust/progress/Studio-3187-20261223-QUEUE-TIMING.md).

[#49](https://github.com/joker1228550/Pianino-Autoplay/pull/49) [51298410836](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51298410836) reader controls and actual Windows builds PASS, two long native inference arms still running, no long-result claim. Prior merge 4310ed3b full matrix [51299297989](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51299297989) 6/6 SUCCESS. Strict #32/#43 resource gates remain FAIL. Physical T43, T24/T34, real musical T18 and final release OPEN; stable/main/keys unchanged.

## Рабочая точка · T22 native metadata inventory, bounded queue workers · 23 декабря 2026

[#47](https://github.com/joker1228550/Pianino-Autoplay/pull/47) exact 32e6cb9b: [core 51292820869](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51292820869) 2/2 SUCCESS, [native M0 51292820901](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51292820901) SUCCESS. Интегрирован merge 4310ed3b. Gain предыдущего combined review менее 1%, существенное ускорение не доказано. На merge full matrix [51299297989](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51299297989) и M0 [51299297767](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51299297767) выполняются. Предыдущая full matrix на merge 57186af1 [51295696720](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51295696720) 6/6 SUCCESS; её длительный M0 отменён при новой сборке, не считать PASS.

[#50](https://github.com/joker1228550/Pianino-Autoplay/pull/50) новый T22: Windows guarded handle-based directory metadata enumeration вместо повторных per-file pathname probes, bounded 64 KiB parser, ancestor/child identity, safe fallback для unsupported class/filesystem, no reparse traversal. Старая очистка, V1 report, limits, CAS unchanged; read-only non-atomic enumeration snapshot, не atomic. Cross-platform parser tests, native Unicode/hardlink/junction fixture and five paired 10000-file measurements. Exact 6cf6cf45 [51300997914](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51300997914): initial rustfmt failures corrected, latest formatter PASS both OS; functional/benchmark still OPEN. No measured speedup yet. [Журнал](rust/progress/Studio-3187-20261223-STORAGE-HANDLE-SCAN.md).

[#51](https://github.com/joker1228550/Pianino-Autoplay/pull/51) T12/T34: два независимых ленивых read-only worker lanes на Deck, one active + one replaceable pending per lane, cancellation at stages and final result consumption, no UI join, no new thread per request; 1000 replacement/independent play/panic/close tests. Exact e47676d3 [51300898652](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51300898652) initial formatter corrected, latest both format PASS, remaining core/native compile/Clippy OPEN. Bound per Deck, not guaranteed instantaneous OS I/O cancellation or resolution of general UIA leak. [Журнал](rust/progress/Studio-3187-20261223-QUEUE-READER-LANES.md).

[#48](https://github.com/joker1228550/Pianino-Autoplay/pull/48) exact 48986859 [51298630805](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51298630805) 2/2 SUCCESS after correcting migration selector to nonzero music_transfer. [M0 51297147266](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51297147266) still in progress; integration pending. [#49](https://github.com/joker1228550/Pianino-Autoplay/pull/49) [51298410836](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51298410836) reader controls 2/2 and native builds both SUCCESS; fresh/resume 1800s actual inference running, independent readback not yet available. Strict T34 handle failure #32/#43 not resolved. T18 real recordings, full T24/T34, physical T43 and release OPEN. Stable/main/keys unchanged.

## Рабочая точка · подтверждённое многопоточное распознавание и восстановление очереди · 23 декабря 2026

[#46](https://github.com/joker1228550/Pianino-Autoplay/pull/46) exact e6a3668a [51291894242](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51291894242) 3/3 SUCCESS, принят merge 57186af1. Windows 7 checkpoint / 60 queue tests, Linux 7/59, Clippy; оригинальная Basic Pitch, 1/2/4/8 CPU caps побитово exact. Windows 5 paired 13-window median 852.297400→536.814100 ms (−37.02% wall), Linux 762.512674→424.815172 ms (−44.29%). Windows 1800s/5s offset, 1098 windows, 10 restored/1088 computed; Linux 8/1090. Оба native fresh/resumed/exported MIDI 435 нот SHA 0403007d… exact. Windows fresh 41.247 s, CPU 81.547 s, peak 292917248 B; resume 48.433 s, CPU 88.094 s, peak 295583744 B. Это не paired whole-process comparison; суммарный CPU/RSS может вырасти. Linux counterpart recorded below. Combined signed-model 51295696807 and Dettato dual-output 51295696464 SUCCESS; [full matrix 51295696720](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51295696720) final readback and [M0 51295696611](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51295696611) still required.

[#47](https://github.com/joker1228550/Pianino-Autoplay/pull/47) exact 32e6cb9b [51292820869](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51292820869) 2/2 SUCCESS: 10 066 files/64 candidates, exact old/new reports, Windows paired 6148.5918→6098.5201 ms, Linux 136.323636→135.129313 ms. Component gain under 1%, meaningful speedup not demonstrated. One child instead of two; [M0 51292820901](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51292820901) in progress, no merge yet.

[#48](https://github.com/joker1228550/Pianino-Autoplay/pull/48) новый T04/T12: V1 queue bytes/CAS, OS lease, recoverable directory stage, bounded preservation of abandoned bytes, no auto-promotion/playback. [51297147165](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51297147165) exact fbd47dc8: Linux 13+53 / Windows 13+54 tests in Studio and companion; both real forced exits before/after publish, Clippy PASS. Initial rustfmt refusal fixed. Additional old migration selector ran zero tests; corrected to nonzero music_transfer:: in 48986859, requires rerun. [M0 51297147266](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51297147266) still pending. Legacy regular-file stage/unknown data refused, 64 recovery slot cap, no power-loss guarantee. [Журнал](rust/progress/Studio-3187-20261223-PLAYBACK-QUEUE-RECOVERY.md).

[#49](https://github.com/joker1228550/Pianino-Autoplay/pull/49) T18 actual maximum duration Dettato acceptance candidate c9aa811f: 44.1 kHz, 1800s/5s offset, 113 segments; two independent Windows jobs fresh/resume, pinned weights and full checkpoint/SMF readback. Initial Linux import of Windows counters failed; fixed platform-local import. [51298410836](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51298410836) both reader controls PASS, long native jobs not complete. No new inference result or broad musical acceptance claimed. [Журнал](rust/progress/Studio-3187-20261223-DETTATO-1800S-ACCEPTANCE.md).

#32/#43 strict resource FAIL, root cause not proven. Full T18 real musical quality, T24/T34, physical T43 and final release OPEN. Stable/main/keys unchanged.

## Рабочая точка · CPU-потоки распознавания, T22 и инфраструктура · 23 декабря 2026

[#45](https://github.com/joker1228550/Pianino-Autoplay/pull/45) интегрирован merge 6a284b2f. Exact cache admission [51290086294](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51290086294) 3/3 SUCCESS: actual Actions cache restore, 26 002 596 B exact public source, independent copy, 1017-file recovered tree 0a8b1616…; [signed-model 51289897051](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51289897051) 2/2 SUCCESS. Последняя правка 0ed9a74d только устранила Windows checkout длинных путей. На merge повтор M0 [51291783496](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51291783496) и signed-model [51291783536](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51291783536) OPEN; прежний отдельный legacy 3.18.0 workflow 51291783543 FAIL на checkout long paths до сборки. Не считать его проверкой Rust или релизом.

[#46](https://github.com/joker1228550/Pianino-Autoplay/pull/46) exact e6a3668a, [51291894242](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51291894242): Basic Pitch реально исполняет заданный CPU cap 1–8 (default 2), scoped persistent workers, ordered owner-only checkpoint commit, no stale work. Linux SUCCESS: 7 checkpoint tests, 59 queue tests/6 ignored, Clippy; real original-weight 13-window A/B 5 pairs 762.512674→424.815172 ms (−44.29% wall), exact activation bits and MIDI caps 1/2/4/8. Native 1800 s 1098 windows, restored 8/computed 1090, fresh/resumed/exported 435 notes and historical SHA 0403007d… exact. Linux fresh wall 33.081 s, CPU 65.654 s, peak 293601280 B; resume 44.002 s, CPU 70.370 s, peak 296292352 B. These are not paired whole-process comparisons; possible CPU/RSS increase. Windows scheduler/core/Clippy step SUCCESS, actual weights and independent readback pending. Keep draft until exact acceptance. [Журнал](rust/progress/Studio-3187-20261223-BASIC-PITCH-PARALLEL-WINDOWS.md).

[#47](https://github.com/joker1228550/Pianino-Autoplay/pull/47) exact 32e6cb9b: T22 combined read-only storage review and cache plan from one owned companion, independent concurrent scans, same root guard/plan digest/strict original V1 reports, no deletion without revalidation. [51292820869](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51292820869) formatter PASS both OS; actual 10066-file paired component benchmark, parser/core/native checks pending. [51292820901](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51292820901) source restore/map PASS, native M0 pending. Initial formatting failures in #46/#47 fixed using exact CI formatter output. Do not merge until checks pass; no measured speed claim for T22 yet. [Журнал](rust/progress/Studio-3187-20261223-STORAGE-REVIEW.md).

Strict resource gates #32/#43 remain FAIL; full Dettato/musical T18, T24/T34, physical T43 and final release OPEN. Main/stable/keys unchanged.

## Рабочая точка · объединённые блоки Modal / T18 / инфраструктура · 23 декабря 2026

[#42](https://github.com/joker1228550/Pianino-Autoplay/pull/42) exact e21b2d3e: [M0 51282579738](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51282579738) SUCCESS, включая три повторных native timing/Virtual Piano transfer; [full Rust 51282579852](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51282579852) 6/6 SUCCESS; signed-model focused 51282579792 SUCCESS. Включён merge abb02a1e. На combined M0/матрице идёт повтор; signed models на merge 51287942858 FAIL до тестов из-за external exact source download (не доказанная регрессия модели).

[#44](https://github.com/joker1228550/Pianino-Autoplay/pull/44) exact 1a6d37b3 [51288746966](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51288746966) все 3 jobs SUCCESS: 128 синтетических комбинаций полного decoder, bit-level dense/masked oracle, 5 paired release tests на ОС (155845 строк, 5393 события). Компонент extraction: Linux 29.349359→24.057577 ms (−18.03%), Windows 20.545400→18.517400 ms (−9.87%). Mutable energy payload 54 857 440→2 493 520 B (−95.45%); не RSS всей программы. Native 1800 s/5 s offset, 1098 окон, 8 restored/1090 computed, fresh/resumed/exported MIDI exact на обеих ОС, 435 нот, SHA 0403007d54325efed005250ca9c75f8fb62cc24350f4d1afbebe5c21bbcf9c65. Full inference wall/RSS не объявлены ускоренными по компонентному A/B. Интегрирован merge a9815258; [объединённая матрица 51290121689](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51290121689) и [M0 51290121673](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51290121673) ещё необходимы. [Исходный журнал](rust/progress/Studio-3187-20261223-BASIC-PITCH-MASKED-ENERGY.md).

[#43](https://github.com/joker1228550/Pianino-Autoplay/pull/43) exact b142ac6c [51285546939](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51285546939): formatter/semantic PASS, native 50/1000 resource FAIL (median handles 257→280 и 258→269); native counters подтвердили 5069/102922 idle flush без listener calls и 283/5131 active batches. T24 [51285547002](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51285547002) FAIL 272→277, localization 267→268. Не интегрировать #32/#43; системная причина не доказана, критерии неизменны.

[#45](https://github.com/joker1228550/Pianino-Autoplay/pull/45) — независимый CI-кандидат: cache only verified public source archive 26 002 596 bytes; полный SHA/tree/overlay, no private playlist/model/profile cache, сохранять логи отказа. Первые Linux/Windows synthetic controls [51289897162](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51289897162) SUCCESS; native FAIL при checkout (long paths, не проверка cache); исправлено в 0ed9a74d, [51290086294](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51290086294) ещё проверяется. [Signed-model 51289897051](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51289897051) OPEN. Не считать ускорение CI измеренным. Stable/main, ключи и release без изменений. Полное T18/T24/T34/physical T43 OPEN.

## Рабочая точка · T18/T34 полный ограниченный вход распознавания · 22 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261222-STREAMING-PIPELINE-INTEGRATION.md): PR #26 `9a823280` [51169141051](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51169141051) все 3 jobs SUCCESS, обе ОС, оригинальный Dettato interruption/resume с историческим MIDI SHA f6d3dc58… exact; Windows оригинальный Basic Pitch 3/3 исторических MIDI, 5 actual inference, 48/96 kHz 51/53 ноты. PR #27 `f57e8fc0` [51170347438](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51170347438) все 3 jobs SUCCESS, Windows 91/Linux 89 обычных исполнений, реальные MP3/FLAC/OGG/M4A/MP4 codec fixtures и forced spill, точные selected bytes, очередь, Clippy. В development объединены исходные проверенные blobs; новый full matrix/M0 ещё обязателен. Последний spool SHA не является повтором original-weight inference. Память compressed scratch ограничена 8 MiB до spill, не измеренный RSS всей программы. T18 полная независимая музыкальная приёмка/T24/T34/T43/physical/release OPEN.


## Рабочая точка · T18/T34, потоковое сохранение WAV и CPU · 22 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261222-STREAMING-RECOGNITION-INTEGRATION.md): исходник `fc251d17` [51161514936](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51161514936) все 3 jobs SUCCESS, Windows 93 / Linux 91 обычных функциональных исполнений (включая реальный CNG-тест в Windows recognition_queue), Clippy/formatter PASS; 88 измеренных plan/Add-процессов, точные квитанции и все файлы. Windows 600s/96kHz range Add peak 237256704→7688192 bytes (−96.76%), CPU 8.4375→2.046875s (−75.74%), wall 9.0880192→2.8312605s (−68.85%). Linux range Add CPU +8.63%; это целевой Windows выигрыш, не ускорение всей inference. Проверенный блок PR #25 включён в development, не релиз. Полная общая матрица после объединения ещё нужна. Следующий verified streaming inference остаётся отдельным кандидатом. T18 historical quality/T24/T34/T43/physical и final release OPEN.


## Рабочая точка · T18 воспроизводимость оригинального аудита · 22 декабря 2026

База 5a1abfc1: [Rust matrix](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51088373213) и [Windows M0](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51088373406) SUCCESS, [expanded](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51088373249) FAIL из-за удалённого source artifact. Восстановлен граф двухплатформенного исторического аудита через исходные pinned commits, раздельное измерение 2628 и проверку точной привязки readback. [Журнал](rust/progress/Studio-3187-20261222-HISTORICAL-AUDIT-RECOVERY.md). Новый CI OPEN. Отдельный global-probe сохраняет строгий GM FAIL; качество, T18, T43 и release не закрыты.

## Рабочая точка · §15.4 доверенный сетевой канал · 22 декабря 2026

[PR #9](https://github.com/joker1228550/Pianino-Autoplay/pull/9) merged `2558767d`: exact [51026314997](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51026314997), [51026314971](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51026314971), [51026315310](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51026315310) SUCCESS. 82 focused Windows/Linux functional executions + real CNG/HTTPS signed Basic Pitch metadata + injected positive signed archive staging; 24 actual manager controls/0 overlaps. Separate engine checks, signed version/manifest, real progress, exact ZIP staging, separate Install/Use, old local model manager and bundle evidence passed. No production channel/key, no admitted different weights; real external ZIP positive proof remains OPEN (test endpoint intentionally invalid). [Журнал](rust/progress/Studio-3187-20261222-SIGNED-MODEL-CHANNEL.md). T18/15.4 partial, independent quality/Auto/YouTube remain OPEN. Separate full-size streaming source candidate not counted as merged.

## Рабочая точка · §15.4, локальный выбор и возврат моделей · 22 декабря 2026

[PR #8](https://github.com/joker1228550/Pianino-Autoplay/pull/8) merged `714ff8f3`, exact [51022117674](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51022117674) и [51022117684](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51022117684) SUCCESS. Windows: 31 CLI scenario, 9 native model observations, 9 independent evidence negative controls, 8 selected native test suites; two per-engine persisted histories, profile CAS and explicit signed readback before rollback. Повреждённая прежняя генерация отклоняется, текущий путь не меняется; проверенный возврат не запускает inference. Повтор после объединения [51023749842](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51023749842) SUCCESS. [Журнал](rust/progress/Studio-3187-20261222-MODEL-ROLLBACK.md). Полный нативный restart route, производственный ключ/канал и обновление отличающихся весов остаются OPEN. Отдельный кандидат сетевого канала не входит в эту приёмку.

## Рабочая точка · T18, оптимизация и сравнение движков · 22 декабря 2026

PR [#5](https://github.com/joker1228550/Pianino-Autoplay/pull/5) и [#6](https://github.com/joker1228550/Pianino-Autoplay/pull/6) объединены (`e85c703d`, `e80e7628`), exact [51015955140](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51015955140) / [51016226388](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51016226388) SUCCESS. На Windows при добавлении 60s PCM16 96 kHz stereo: CPU −55,6%, peak working set −55,8%, wall −48,8%; 6/6 A/B с одинаковыми квитанциями/файлами и 3/3 исходных MIDI hash. Это только подготовка и публикация, не полная inference. Реальные HTTPS MP3/FLAC/OGG/M4A/MP4, потоковая запись, действительный byte progress и отдельный SHA/readback. [PR #7](https://github.com/joker1228550/Pianino-Autoplay/pull/7) merged `d611a3ac`: [51018169905](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51018169905) и [51020349042](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51020349042) SUCCESS, два сравнения по 10 размеченных MusicNet отрывков и 30 реальных inference. На соло Dettato onset/offset F1 78,96%/45,65%, Transkun V2 78,63%/37,97%, Basic Pitch 69,67%/34,70%; независимый holdout и педальная разметка отсутствуют, Transkun/Auto не допущены. [Отчёт](rust/progress/Studio-3187-20261222-TRANSKUN-STUDY.md). T18/15.4 остаются частичными, отдельный кандидат выбора/возврата моделей не включён. YouTube extraction и production signing OPEN.

## Рабочая точка · T18, M4A/MP4 и диагностика частот · 22 декабря 2026

[PR #3](https://github.com/joker1228550/Pianino-Autoplay/pull/3) merged `4af3b4a3`: [50975383111](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50975383111) SUCCESS, 162 функциональных исполнения Windows/Linux и оригинальная Basic Pitch (старый эталон MIDI побайтно, 48/96 кГц 51/53 ноты, отдельная музыкальная приёмка OPEN). [PR #4](https://github.com/joker1228550/Pianino-Autoplay/pull/4) merged `3774db00`: [51010896458](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51010896458) SUCCESS, 89 функциональных исполнений, две реальные HTTPS AAC загрузки M4A/MP4, точный выбранный PCM, повтор и отказ после повреждения оригинала, Win32 38 controls/0 overlaps. [Отчёт](rust/progress/Studio-3187-20261222-RECOGNITION-MEDIA-CONTAINERS.md). Режим получения непосредственно с YouTube, независимый музыкальный holdout и полная T18 OPEN. Новый отдельный блок оптимизации ввода не включён в этот результат.

## Рабочая точка · T18, прямые HTTPS-источники · 22 декабря 2026

[PR #2](https://github.com/joker1228550/Pianino-Autoplay/pull/2) объединён в `db5ddd80` после [50973309106](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50973309106) SUCCESS; повтор на точной объединённой ветке [50973751560](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50973751560) SUCCESS (Windows/Linux focused, actual HTTPS MP3/FLAC/OGG и native Win32). Сохранение точных исходных байтов, выбор диапазона, приватный stdin, отдельное явное добавление, отказ от автозапуска и подтверждённая геометрия 38 controls/0 overlaps. [Журнал](rust/progress/Studio-3187-20261222-RECOGNITION-LINK-INTAKE.md). YouTube retrieval, классификатор, качество полного музыкального корпуса и формальная T18 OPEN. Combined Rust matrix [50973751526](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50973751526) и M0 [50973751594](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50973751594) проверяются отдельно; новая ветка расширения частот не входит в этот результат.

## Рабочая точка · полный архивный цикл / T15, T17, T22 · 22 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261222-ARCHIVE-INTEGRATION.md): [50912104514](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50912104514) обе ОС SUCCESS, 3606 обычных исполнений + 12 A/B. Exact ZIP 134219708 bytes, peak working set Windows 276713472→142503936 (−48.50%), Linux 257314816→123170816 (−52.13%); Windows elapsed +4.70%, не ускорение всей программы. Отмена в кодеке, потоковая запись, hash-only confirm, selective retry. [50912104581](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50912104581) bundle SUCCESS, [50912104465](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50912104465) signed models SUCCESS. Parent full [50906001619](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50906001619) / [50906001687](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50906001687) SUCCESS, ZIP 29675955 bytes SHA 6b05e6cab517f82d7ea2c7234f0110b77c51fcbbd584f277ceab01c6109fff0e. T18 [50912239953](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50912239953) 9/10 strict, exact geometry; quality FAIL, 2382/reference OPEN. Final acceptance OPEN.


## Рабочая точка · real context scope / 24s bounded candidate / recorded CPU · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-CONTEXT-SCOPE-RESULT.md): [50840956324](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50840956324) SUCCESS 4 actual excerpts/8 contexts; 22/25 whole-source GM disagreements in failed 1819/2106 reproduced by same-context original upstream. Verified expanded+observer QA blobs integrated. Explicit 24s whole-context candidate `566e949` with fixed ten-fragment strict/nonregression study in separate branch; CI OPEN after exact formatter fix. Real Linux CPU 1288.385→1174.535 s (8.84%), Windows first source staging failed, corrected [50845311309](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50845311309) OPEN. Default unchanged, release OPEN.

## Рабочая точка · MusicNet 30/30 measured / Windows CPU / полный CI PASS · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-MUSICNET30-WINDOWSCPU-RESULT.md): full matrix [50835216090](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50835216090) SUCCESS 10064 executions, M0 [50835216205](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50835216205) SUCCESS exact `3dca4056`. MusicNet [50829654678](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50829654678) all 30/10 recordings measured/readback, 26 strict passes, strict quality FAIL 4 GM, annotation onset .705080/.705840. Windows [50837168255](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50837168255) exact CPU reduction 5.84%/6.06%, one 2.02% wall <3% so no promotion. Recorded A/B [50840571956](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50840571956) OPEN. Upstream observer -1 assignment contract repaired [50840956324](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50840956324) OPEN; no musical quality claim. Full acceptance OPEN.

## Рабочая точка · ThinLTO CPU PASS Linux / Full+Setup PASS · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-LTO-FULL-CONTEXT-RESULT.md): [50833000849](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50833000849) SUCCESS Linux 8 exact original-weight runs/readback, actual CPU 167.44→152.53 / 445.865→406.49 s (~8.9/8.8%), all four gates PASS; Windows [50837168255](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50837168255) OPEN. Internal Full v2 [50835358339](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50835358339) and Setup rollback [50835358488](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50835358488) SUCCESS Windows/Linux readback exact runtime ec84c1ce, no publisher. Expanded corpus 27/30 measured, 23/27 strict; targeted same-PCM context [50836161948](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50836161948) OPEN. Full acceptance OPEN, no promotion.

## Рабочая точка · M0 PASS / exact fixture rustfmt · 21 декабря 2026

[M0 50830023161](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50830023161) SUCCESS на `2a5830c7`: exact Portable 29 649 032 bytes, SHA `8a2b18c65c73605cf9f97b6fa0ed8cd814c6fee342f3aa2f1ce0359d6b8832ef`, 15 files/128 imports, ranked 9 rows, artifact 17452542149. Точный rustfmt blob 24da5c3e интегрирован после окончания M0; исправление только тестового форматирования, новая combined gate требуется. 15/30 MusicNet measured across 5 completed shards, 13/15 strict parity (new 1819 third GM .868035), actual CPU study OPEN. Full acceptance OPEN.

## Рабочая точка · Windows isolation PASS / первые 9 MusicNet / ThinLTO · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-MUSICNET-LTO-RESULT.md): [50830023146](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50830023146) Linux/Windows Rust + numeric SUCCESS, 2369/2663 passed per profile, 16-thread regression PASS, formatter-only FAIL исправлен exact blob отдельно, M0 OPEN. [50829654678](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50829654678) 9/30 actual measured in 3 completed shards, strict 8/9; 2106 first GM .873449 despite pitch .997519. Новый opt-in portable ThinLTO `1e8786c3`, [50833000849](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50833000849) offline PASS обе ОС; actual CPU/trace OPEN. Full acceptance OPEN; ~93% historical.

## Рабочая точка · Windows test isolation / 30 real MusicNet PCM · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-TEST-DIRECTORY-COLLISION.md): QA integration [50828506184](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50828506184) Linux/formatter PASS, Windows FAIL ERROR_ALREADY_EXISTS в тестовой ExportDir до рендера. Exclusive allocation с atomic ticket и 16 same-tick regression; повтор OPEN. MusicNet [50829654678](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50829654678) freeze PASS: 10 реальных source groups, 30 PCM, 6214 annotated notes, 7 GM. Actual inference shards OPEN, development only. Full acceptance OPEN.

## Рабочая точка · 600s soak PASS / quality QA интеграция · 21 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261221-QUALITY-SOAK-INTEGRATION.md): full matrix [50820788359](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50820788359) SUCCESS, 2368 Linux / 2662 Windows per profile, 0 failed; M0 [50820788186](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50820788186) SUCCESS, 15 files/128 imports. Ten-minute native+readback [50822230466](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50822230466) SUCCESS 120 cycles/600 s, private −0.164%, handles 214→207. Точные QA blobs интегрированы. Реальный 30+ corpus, full §13.4, eight-hour T24, physical/release OPEN.

## Рабочая точка · оба движка: frozen quality reader / длительный soak · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-QUALITY-SOAK-RESULT.md): `ec84c1ce` интегрировал 15 verified WAV/QA blobs; combined Linux PASS, Windows/M0 OPEN. Frozen quality `7b62b5b0` [50821773798](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50821773798) SUCCESS 24 tests/OS, 4 arms, actual SMF/PCM binding, pitch/onset/offset/GM, 1/3 pp nonregression, silence/seam/lost-group. Real cohort 30+ и реальный inference OPEN. Ten-minute soak `26e26e50` [50822230466](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50822230466) OPEN, pinned prior Portable ae91e200. Full acceptance OPEN; ~93% historical estimate unchanged.

## Рабочая точка · WAV readback и release QA интегрированы · 21 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261221-WAV-READBACK-QA-INTEGRATION.md): M0 [50815777897](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777897) SUCCESS на `ae91e200`, 15 файлов/128 legacy imports, ZIP 29 634 077 bytes. WAV readback [50818423807](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50818423807) SUCCESS обе ОС, actual PCM/SHA, same-stat tamper/truncation/refusal, native Cancel PASS. Release QA [50819406500](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50819406500) SUCCESS, matrix + 12 cycles/60 s, private −0.137%, handles stable. Точные проверенные blobs интегрированы; новый combined CI OPEN. §13.4, physical, final checklist, release OPEN.

## Рабочая точка · готовность к релизу / software soak · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-RELEASE-STATUS-RESULT.md): [50815777762](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777762) SUCCESS Linux 2365 / Windows 2659 passed на профиль, 0 failed; combined 10 048 executions. WAV readback `fef2ca18` Linux PASS, Windows OPEN [50818423807](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50818423807). Строгий inventory [50819406500](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50819406500) matrix PASS both OS, 41 partial + 1 open из 42, P09 41 partial + 5 open, 0/18 final checks; исторический ориентир ~93% не формальная приёмка. Native short soak [50819213477](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50819213477) 12 cycles / 60.015 s, 214→214 handles, private −0.129%, T24 OPEN. Полная Windows M0 `50815777897` ещё OPEN; production release, physical/Ordinary не приняты.

## Рабочая точка · CPU caller blocks измерен / WAV readback · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-CALLER-WAV-READBACK-RESULT.md): [50813743566](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50813743566) SUCCESS exact 8 inference/readback: 660→495 / 2108→1581 запусков потоков (−25%), CPU 167.185→167.310 / 444.865→445.335 s; wall не улучшен, 3% gate FAIL, не продвигать. Новый staged WAV SHA/PCM readback `32a76a0a`, [50816868249](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50816868249) OPEN. Main native durable queue [50815777744](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50815777744) SUCCESS, full matrix/M0 OPEN. Full acceptance OPEN.

## Рабочая точка · WAV UI и Cancel интегрированы · 21 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261221-WAV-UI-CANCEL-INTEGRATION.md): M0/Portable [50808800063](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800063) SUCCESS на `486c5d5`, 15 файлов, 128 legacy imports, ZIP 29 568 790 bytes. Точные проверенные исходники `67c6efde` ([50812380934](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50812380934) SUCCESS) перенесены в ветку разработки: полный WAV из Ready Dettato, UI Cancel, cleanup, исходный Ready неизменён. Новый combined CI OPEN; CPU-кандидат отдельно, physical/release/Full acceptance OPEN.

## Рабочая точка · отмена WAV PASS / снижение числа потоков CPU · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-CANCEL-CPU-RESULT.md): `67c6efde`, [50812380934](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50812380934) SUCCESS Linux/Windows: 120 s / 64 ноты, EOF до старта и во время actual partial, файл не опубликован, partial удалён, Ready SHA unchanged, actual Win32 Cancel/retry PASS. Short WAV hashes unchanged, 38 controls/0 overlap. Global-probe [50800763026](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763026) 3/3 измерено, full quality FAIL (GM parity 3/7 на three-segments; truth 0/25). Новый forced caller-worker `e8045fd5` [50813743566](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50813743566) offline PASS, native/CPU OPEN; 8 original-weight processes planned, no promotion. M0 [50808800063](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800063) ещё выполняется; проверенные UI/cancel blobs остаются в ветке до его окончания. Full acceptance OPEN, Ordinary UNCONFIGURED.

## Рабочая точка · native WAV UI PASS / кооперативная отмена · 21 декабря 2026

[Результаты](rust/progress/Studio-3187-20261221-RECOGNITION-WAV-RESULT.md): [50808800002](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50808800002) full matrix SUCCESS, Linux 2362 / Windows 2654 passed на профиль, 0 failed; 33/38 ignored. UI `6b0b814f`, [50809999035](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50809999035) SUCCESS, full Multiport 21 / Drums 2, PCM/WAV SHA exact Windows/Linux и actual Win32 button; 38 controls, 0 overlaps, 28 labels fit, 2 PNG automated (manual view OPEN). Новый private-pipe Cancel `3dc72448`, [50811624476](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50811624476) CI OPEN. Repair parallel exact, 32.806→32.950 / 88.960→89.021 s wall, ускорение не доказано. M0/Portable и global-probe ещё OPEN; не отменять. Full acceptance OPEN.

## Рабочая точка · интеграция проверенного WAV export · 21 декабря 2026

[Интеграция](rust/progress/Studio-3187-20261221-WAV-INTEGRATION.md): Windows M0/Portable [50800762973](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800762973) SUCCESS на прежнем `ccc9700`, 15 файлов, 128 stock imports; Portable 29 568 217 bytes, SHA-256 97538744343715df42c9ecf09a0e639dec87a54695b875a792b6d35c76feeec4. Точные исходники headroom/WAV из `54978646` перенесены в ветку разработки, без изменения нейросети. Новый combined CI OPEN; обычный режим, UI, physical acceptance, release не повышены.

## Рабочая точка · WAV export PASS, source-scope transport PASS / quality FAIL · 21 декабря 2026

[Подробные результаты](rust/progress/Studio-3187-20261221-WAV-SCOPE-RESULT.md): full matrix [50800763007](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800763007) SUCCESS, Linux 2358 / Windows 2650 passed на профиль, 0 failed, 33/38 ignored. На `54978646` [50804683381](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50804683381) SUCCESS: stereo PCM16 44.1 kHz, 16 WAV рендеров, 4/4 cross-OS WAV/PCM SHA exact, 8 Rust tests на профиль и 4 Python на ОС; 821 нота, 0 clipped/shortened, неизменные MIDI/банк. Новый явный CLI, не штатный UI. Scope `130ebe8d` [50802751326](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802751326): оба кандидата, 24/1 relabelings, 821 raw intervals exact; исправленный [readback 50805398528](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50805398528) PASS 17 файлов, 0 новых inference, отдельный quality FAIL (annotation F1 ухудшился на обеих записях). WAV/headroom проверены в отдельной ветке, интеграция после действующих долгих M0/global-probe. Full acceptance OPEN, Ordinary UNCONFIGURED.

## Рабочая точка · headroom PASS и CPU panel без ускорения · 21 декабря 2026

[Измеренные результаты](rust/progress/Studio-3187-20261221-HEADROOM-CPU-RESULT.md): [50801781830](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50801781830) SUCCESS Windows/Linux, 6 тестов на профиль, 2382 unity сохранён; 2628 клиппинг Classic 658→0, Expressive 252→0 при явном постоянном gain, все 821 нота и длительность сохранены, seek точный. [50800904690](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50800904690) SUCCESS measurement/readback, pair-panel 36.445 s wall / 70.010 CPU против Wide 36.174 / 69.385; порог 3% не выполнен, эксперимент не продвигается. Новый scope-archive в `130ebe8d`, [50802751326](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50802751326) OPEN; старые guards/пороги сохранены. Headroom source подтверждён в отдельной ветке, интеграция отложена до завершения уже запущенной матрицы (не отменять длительные прогоны). Production default / физический звук / Full acceptance OPEN.

## Рабочая точка · реальный FIFO и программное воспроизведение · 21 декабря 2026

[Итог интеграции](rust/progress/Studio-3187-20261221-FIFO-INTEGRATION.md). Real proof [50797678048](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50797678048) SUCCESS measure/readback: MusicNet 2382 — 414 нот, 2628 — 407, все 821 исходных квантованных интервалов сохранены, ordinary MIDI совпал побайтно, 3→4 трека в каждом архиве. Preview [50799771290](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50799771290) SUCCESS Linux/Windows: 4 integration tests на профиль debug/release, 81 existing preview tests per OS, 3 ignored; formatter/Clippy PASS. Первоначальные checkout/rustfmt FAIL сохранены. Обе проверенные реализации объединены; отдельный прогон реальных архивов с проверенным штатным bank.bin и полная интеграционная матрица ещё OPEN. Обычный экспорт, production default, качество §13.4, физический звук и релиз не повышены. Ordinary UNCONFIGURED.

## Рабочая точка · интервалы MIDI и профиль LaneNet · 21 декабря 2026

[Результат проверенных блоков](rust/progress/Studio-3187-20261221-FIFO-LANE-RESULT.md). Прежняя полная матрица [50786328849](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50786328849) SUCCESS: Linux 2347 / Windows 2639 Rust passed на профиль, 0 failed; [Windows/Portable 50786328801](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50786328801) SUCCESS, 15 файлов, 14 checksum, 2 выхода, 22 UIA, 3 кадра просмотрены. [Synthetic 50785150463](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785150463) SUCCESS; [recorded mixed v2 50785724933](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785724933) — измерено 5/5, 3 кандидата (Jupiter v2, Spring и 2416 v1), 2 FIFO отказа 2382/2628, candidate-quality FAIL. Все пять baseline MIDI совпали побайтно с прошлым прогоном, 9 SMF и 44 хэша проверены, реальные FIFO пары подтверждены. Jupiter GM onset F1 vs upstream .597222→.986111; annotation .588235→.892734, partition gate всё ещё не пройден. [LaneNet 50793479995](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50793479995) SUCCESS, 48 Python tests на ОС, 7 inference, точный MIDI/trace; Pair 28.546 с median против Split 29.397 с, критерий >=3% в обоих раундах не выполнен. Экспериментальный архив с разделением одинакового GM по FIFO-совместимым каналам: `c2ae67cf`, [50795605148](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50795605148) SUCCESS formatter/Linux/Windows, 205 passed на профиль, 4096 комбинаций release. Обычный экспорт/production default не изменены; CLI `--dettato-native-lossless` пока отдельный режим, реальные 2382/2628 и плеер ещё требуют проверки. Full acceptance OPEN, Ordinary UNCONFIGURED.

## Рабочая точка · смешанная настройка Dettato · 21 декабря 2026

[Новый экспериментальный блок](rust/progress/Studio-3187-20261221-MIXED-CLOCK.md) на `d9bfa4d8`: общая физическая шкала при разных коэффициентах настройки, отдельная длительность каждого окна и проверяемая v2-квитанция. Для одинаковых ratio сохраняется прежняя v1-арифметика. При неоднозначном FIFO обычной MIDI-партии выводится первая фактическая конфликтующая пара; исходный отказ и тайминги не изменены. Прежняя [полная матрица 50745984741](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50745984741) SUCCESS. [Целевые native jobs 50785150463](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785150463) SUCCESS на обеих ОС: по 198 Rust passed / 0 failed / 15 ignored на профиль, 46 Python tests, 3 CLI preflight, formatter/Clippy PASS. Измерения синтетической и [пятитрековой recorded cohort 50785724933](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50785724933) начаты, качество не подтверждено. В старых логах five-case transcriber 2856,733 с из 2994,640 с wall; вложенный lane_post_depthwise 1563,059 с, не складывать с этапом. Ускорение не доказано. Full acceptance OPEN, production default и Ordinary UNCONFIGURED не повышены.

## Рабочая точка · пять записей Dettato · 21 декабря 2026

[Recorded scope: итог](rust/progress/Studio-3187-20261221-INSTRUMENT-SCOPE-RECORDED-RESULT.md) — измерение 5/5, **candidate-quality FAIL**. На de99e691 выполнены 11 inference-процессов без timeout; три отказа: Jupiter и MusicNet 2382 — mixed-tuning-ratios, MusicNet 2628 — midi-pairing-ambiguity. Два кандидата (Spring и 2416) сохраняют все 487 нот, но не проходят nonregression/partition gates. Независимо разобраны 8 SMF, пересчитаны 38 наборов метрик и сверены 56 файлов по хэшам. Обычный контроль Jupiter побайтно совпадает с baseline. Результаты [50733848855](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50733848855) и [матрица 50734241641](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50734241641) сохранены; обычный режим не изменён. Native RTF 16,482 на этом runner — ускорение не подтверждено. Full §13.4, release и аппаратные проверки остаются OPEN; предыдущие статусы не повышены.

## Рабочая точка · общее определение инструментов · 21 декабря 2026

Исходник приложения — [`6c7b031e`](https://github.com/joker1228550/Pianino-Autoplay/commit/6c7b031ecc8f96963fa233a53a7d81e9fb2ad0aa);
[`3d883110`](https://github.com/joker1228550/Pianino-Autoplay/commit/3d883110d44274520401cd49fa41bd989ccccaa7)
добавляет только исправление подготовки threshold CI. Новый явный режим
`--dettato-native-instrument-scope` принимает одно общее решение об инструментах
по исходным контекстным признакам и владельцам окончательных нот.
Обычный MIDI сохраняется отдельно. Повторных AMT/Grouper, render/stitch нет;
пустой результат и неоднозначное MIDI-объединение получают явный отказ.

[Измерение на исходных весах](rust/progress/Studio-3187-20261221-INSTRUMENT-SCOPE-RESULT.md)
подтвердило исправление **3/7 → 7/7** назначений GM относительно whole-source
upstream в three-segments; контроли **6/6 и 12/12** сохранены. Сохранены
MIDI-времена, высоты, velocity и кратность нот; отдельный ordinary
dual-контроль совпал побайтно. Это экспериментальная совместимость:
GM относительно разметки по-прежнему **0/7, 0/6, 0/12**; две партии
в disjoint/dual всё ещё объединяются. Качество реальной музыки не принято.

[Полная Rust matrix](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883054)
на `6c7b031e` — SUCCESS: Linux debug/release каждый **2344 passed / 0 failed /
33 ignored**, Windows каждый **2636 / 0 / 38**, по 50 test targets;
formatter, Clippy и numeric-review PASS. Ignored не засчитаны выполненными.
[Windows M0/Portable 50722883114](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50722883114)
на том же исходнике — SUCCESS. Независимо проверены 15 файлов / 14 сумм,
два процесса, два clean exit и 22 UIA-команды; три кадра 880×520 при
96 DPI и тексте 125% просмотрены, блокирующих перекрытий нет.

Веса, исходные пороги и production default не изменены. Полная приёмка
остаётся **OPEN: 43 строки / 42 действующих маршрута / 0 полностью принятых**.
Ordinary — **UNCONFIGURED**. Предыдущие Full v2 и личный music-only результат
ниже сохраняют свои точные SHA и область доказательств.

## Предыдущая рабочая точка · Full v2 · 21 декабря 2026

Исходник нового программного блока —
[`d170aa18`](https://github.com/joker1228550/Pianino-Autoplay/commit/d170aa182f0221fb625c3890f0a61fe97b38227f).
[Personal music Full v2](rust/progress/Studio-3187-20261221-PERSONAL-FULL-RESULT.md)
прошёл полный свежий Linux music-only цикл на настоящем музыкальном пакете.
Prepared сохраняет **65 активных + 90 неактивных** композиций; только отдельный
тестовый профиль после явного восстановления содержит **155 активных**.
Повтор добавил 0. Исходный пакет, retained source и Prepared не изменились;
155 музыкальных файлов и исходные метаданные обратного экспорта сверены побайтово.
Музыка, голос и очередь автоматически не запускаются.

[Rust matrix d170](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50691903710):
Linux debug/release каждый **2331 passed / 0 failed / 33 ignored**, Windows
debug/release каждый **2623 / 0 / 38**, по 50 test targets. Clippy обеих ОС
и numeric-review PASS; ignored не засчитаны выполненными.
Основной [M0/Portable d170](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50691906373)
и все **7 workflows d170 — SUCCESS**. Независимый reader подтвердил
15 файлов, 14 checksum-строк, два запуска извлечённого ZIP, два чистых
завершения, 22 UIA-команды и три просмотренных кадра.

Публичный [Windows/Linux Full v2](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50695609886)
на исходнике проверки `5b52eba7`, с тем же B=`d170`, завершился **SUCCESS**:
27 действий, 17 наблюдений, 26 отрицательных контролей, восстановление двух
различных сохранённых ID, отмена без изменений и повтор без дублей.
Визуальная проверка **9 кадров Full при 96 DPI — PASS**: 5 Studio 960×600
и 4 Setup 924×665; управляющие подписи читаемы, перекрытий не обнаружено.
[Повторный read-only reader 50696785886](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50696785886/job/156436318798)
снова прошёл с 26 отрицательными контролями. Это не физическая проверка
разных DPI или Narrator. Первый capture FAIL
run 50694515294 сохранён в истории. Синтетическая fixture не является личным Full.

[Сравнение контекстов Dettato](rust/progress/Studio-3187-20261221-DETTATO-CONTEXT-PARITY.md)
подтвердило одинаковые labels и partitions на 7 контекстах. Для three-segments
native/upstream на одинаковых контекстах совпали **7/7**; исходный whole-song
результат **3/7 остаётся FAIL**. Все четыре отличия от full-source повторяются
у upstream на тех же контекстах. Численная причина не доказана; truth GM
**0/7, 0/6 и 0/12** и качество на реальных записях остаются OPEN.
[Общая сводка](rust/progress/Studio-3187-20261221-FULL-V2-INTEGRATION.md)
разделяет эти доказательства; исторический результат `b458` сохранён ниже.

Полная приёмка **OPEN**: **43 основные строки / 42 действующих маршрута /
0 полностью принятых**. Личный Windows Full и выбранный legacy `settings.json`,
качество Dettato, произвольный YouTube URL, физические Windows 10/11,
звук/MIDI/игра, Narrator/IME/DPI, длительная нагрузка и production publisher/feed
остаются отдельными условиями. Ordinary — **UNCONFIGURED**, итоговый Release не принят.

### Предыдущая рабочая точка · b45877bc · 21 декабря 2026

Контрольный исходник —
[`b45877bc`](https://github.com/joker1228550/Pianino-Autoplay/commit/b45877bc698e0f39061944a00f3ed63ff872cb31).
[Штатный банк](rust/progress/Studio-3187-20261221-BANK-RESULT.md) прошёл
Windows native и независимое чтение: 26 действий, 21 отрицательный контроль,
три просмотренных кадра и побайтное совпадение двух WAV. Выбор явный,
действует для текущего локального проигрывателя и сбрасывается для нового.

[Новая учебная попытка](rust/progress/Studio-3187-20261221-PRACTICE-RESULT.md)
сохраняет параметры старта, точную рабочую партию и применённую калибровку.
PNLEARN1 и старые строки совместимы; native сохранение/повтор/возврат и
56 отрицательных контролей прошли на b45877bc. [Исправления Windows](rust/progress/Studio-3187-20261221-STABILITY.md)
и [Ready/выбор распознавания](rust/progress/Studio-3187-20261221-RECOGNITION-RESULT.md)
подтверждены отдельными доказательствами, с сохранением первоначальных FAIL.

Общая [Rust matrix](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50684020407)
b45877bc прошла: Linux debug/release по 2321 тесту, Windows debug/release
по 2612, без ошибок; formatter и Clippy также PASS. Стандартные cargo-прогоны
имеют 33/38 ignored соответственно; они не включены в PASS.
Основной [Portable](rust/progress/Studio-3187-20261221-PORTABLE-RESULT.md)
прошёл [50684020397](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50684020397),
включая запуск извлечённого ZIP и оба режима. Все 17 workflows этой
ревизии SUCCESS; [общий итог](rust/progress/Studio-3187-20261221-INTEGRATION-RESULT.md)
связывает код, проверки и открытые условия. Исторические успехи
Full и других сборок ниже относятся к своим точным SHA.

Полная приёмка остаётся **OPEN**. [Dettato](rust/progress/Studio-3187-20261221-DETTATO-SCOPE.md)
имеет нерешённое различие program parity 3/7 в отдельном синтетическом
случае; это не оценка точности на реальной музыке. Нет одинакового
upstream/native context-reference для доказательства причины.
Произвольный YouTube URL, физическая Windows 10/11 и устройства, игра,
Narrator/IME/DPI, длительная нагрузка, полный выбранный legacy-профиль
и production publisher/feed также остаются открытыми.

### Предыдущий срез · 20 декабря 2026


Последняя подтверждённая основная Windows-сборка —
[`9540bc11`](https://github.com/joker1228550/Pianino-Autoplay/commit/9540bc115db9bf2e0a3b601fb202a8c7575fd6d0).
[Portable](rust/progress/Studio-3187-20261220-PORTABLE-9540-RESULT.md) прошёл основной
run 50669405234; отдельное чтение извлечённого ZIP подтвердило 15 файлов,
два настоящих запуска, UIA, три просмотренных кадра и сохранённые snapshots
профилей. Полное побайтное совпадение перепакованного ZIP доказано для
предшествующего A `61af43a3`; этот результат не переносится автоматически на B.

| Программный маршрут | Фактический результат |
|---|---|
| [Режимы обновления A/B](rust/progress/Studio-3187-20261220-UPDATE-CHANNEL-RESULT.md) | 50668714235: Windows, отдельный Linux и локальный readback PASS; 796 source bindings, 12 отрицательных контролей, четыре просмотренных PNG. Ordinary остаётся UNCONFIGURED. |
| [Обычное закрытие с правками](rust/progress/Studio-3187-20261220-OWNER-DIRTY-TRACE-RESULT.md) | 50670364946: Windows/Linux/локальный reader PASS, 20 отрицательных контролей и шесть PNG. Этот маршрут использует закреплённые прежние A/B приложения. |
| [Full и начальная библиотека](rust/progress/Studio-3187-20261220-FULL-NATIVE-RESULT.md) | 50673831544: Windows/Linux/локальный reader PASS, четыре настоящих запуска Studio, пять clean exit мастера, 13 отрицательных контролей и пять просмотренных PNG. Синтетическая одна композиция; существующий профиль сохраняется, обновление не добавляет музыку повторно. |
| [Локальный экспорт диагностики](rust/progress/Studio-3187-20261220-DIAGNOSTIC-EXPORT-RESULT.md) | 50672141855: Windows/Linux/локальный reader PASS; 14 CLI-сценариев, восемь native наблюдений, три независимо прочитанных ZIP, 26 отрицательных контролей и два PNG. |
| [Очистка кэша браузера](rust/progress/NATIVE-BROWSER-CACHE-RESIZE-20261220.md) | 50673335470 подтвердил DISK_CACHE, сохранность десяти защищённых файлов и два clean exit в Windows/Linux/локальном reader. Просмотр выявил обрезанные кнопки при ширине 850; исправление WM_WINDOWPOSCHANGED требует нового native прохода с фактической геометрией и тремя PNG. Визуальная приёмка пока OPEN. |

Следующий интегрированный блок реализует
[явные параметры распознавания и независимое прослушивание Ready](rust/progress/RECOGNITION-OPTIONS-READY-RESULTS-20261220.md),
[запись выбранного выхода, связанный анализ и сравнение отправленных/услышанных нот](rust/progress/AUDIO-DIAGNOSTICS-20261220.md),
[встроенную помощь с действующими клавишами](rust/progress/BUILTIN-HELP-20261220.md).
Локальные проверки проходят; новые нативные gates этих трёх функций ещё
обязательны. Windows GNU compilation не считается исполнением окна Windows.

Следующие подтверждённые программные пробелы: явный выбор штатного банка
при отсутствующем внешнем банке (§8.3) и полная привязка новой записи PNLEARN
к рабочему проекту, раскладке, навыку и калибровке. Они остаются в работе.
[Получение произвольного YouTube URL](rust/progress/YOUTUBE-URL-FEASIBILITY-20261220.md)
не объявлено готовым. Физическая Windows 10/11, звук/MIDI/игра, Narrator/IME,
мониторный DPI, длительная нагрузка, выбранный legacy settings.json,
численная приёмка Dettato и production publisher/feed остаются открытыми.

Замечание владельца об обложках учтено: прежние AUTO с нотами не запрашиваются
повторно и не блокируют перенос музыки. Картинка страницы MIDI не назначается
обложкой песни без явного выбора; ручные изображения и скрытые обложки
сохраняют своё значение. Промежуточные ручные проверки владельцу не назначаются.
Публичный финальный релиз, main и stable в этом цикле не изменяются.

Ниже сохранены прежние этапы и исходные отказы с их историческими границами.
Они не повышают текущую полную приёмку задним числом.

### История: HUD, воспроизводимая сборка и автоматические обновления

Контрольная ревизия блока HUD и чистых сборок —
[`7b939fee`](https://github.com/joker1228550/Pianino-Autoplay/commit/7b939feec57de2375fcf53621c532b9efb36623f),
дерево `8973e02f80e25a42a2cdd02caa6f30b354df8dfd`; локальный Git tree и GitHub совпали.
Реализован [полный перенос прежнего HUD](rust/progress/Studio-3187-20261220-LEGACY-HUD.md):
10 исходных настроек, геометрия и округление оригинального CLR, диапазон клавиш,
горизонт подсказки, отдельное управление автопоказом и явное сохранение.
Локальные тесты, rustfmt и Windows GNU Clippy прошли. Собственный native-прогон
[50659092024](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50659092024)
завершился SUCCESS: оригинальный CLR, production oracle, 24 состояния,
38 UIA-действий / 75 команд, 2 чистых завершения. Независимое чтение и все
11 отрицательных контролей прошли; все 9 PNG просмотрены. Это owned-window
CI при 96 DPI; физическая читаемость и композиция реального рабочего стола
этим не объявляются подтверждёнными.

[Основной Portable на `07e7420`](rust/progress/Studio-3187-20261220-PORTABLE-07E-RESULT.md)
прошёл все 46 основных Windows-шагов, строгие читатели упаковщика и отдельный
запуск извлечённого ZIP: 2 процесса, 22 команды UIA, 2 чистых завершения,
9 отвергнутых отрицательных контролей. Шесть новых кадров просмотрены.
Независимая перепаковка подтвердила **13/15 побайтно одинаковых файлов**:
значения `build.json` совпали полностью, но порядок шести ключей отличался,
а вместе с ним — строка его суммы. Этот отказ не переименован в 15/15 PASS.
В `7b939fee` опубликована каноническая сериализация JSON. Его focused editor
[50659091970](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50659091970)
обнаружил [несогласованную подпись кнопки между масштабами](rust/progress/Studio-3187-20261220-HOME-LABELS.md).
Исправление использует один источник всех семи подписей Home. Следующий
main/Portable run должен подтвердить и этот маршрут, и 15/15 raw-совпадений;
результат старой ревизии не переносится на новую автоматически.

[Две чистые Windows-сборки](rust/progress/Studio-3187-20261220-CLEAN-BUILD.md)
на `e51a5ec9` прошли Cargo, но честно не прошли сравнение EXE: 83 различающихся
байта относились только к COFF/debug timestamps и RSDS GUID. Секции кода
совпали; исходный FAIL сохранён. В `7b939fee` добавлен общий MSVC `/Brepro`
и проверка уникального SMBIOS UUID виртуальных машин. Новый независимый
[run 50659096152](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50659096152)
завершился SUCCESS на обеих Windows VM и в отдельном Linux reader:
**4/4 EXE и 25/25 ресурсов совпали побайтно**, окружения и состав совпали,
нормализация и исключения не применялись. Это проверка указанной команды
Cargo; весь внешний комплект Full/Update ею не объявляется воспроизводимым.

Следующий подтверждённый программный пробел — **сквозное исполнение режимов
автоматического обновления**. Сейчас реализуются проверка подписанных
метаданных, загрузка только в разрешённом режиме, отмена/смена политики,
связь с текущим владельцем Studio и отложенная подготовка установки.
Существующее сохранение настройки само по себе не объявляется выполнением
этого маршрута. Обычная сборка без production publisher/channel остаётся
`UNCONFIGURED`; доверие и действующие проверки установщика не ослабляются.

### Подтверждённые предшествующие блоки

[Музыкальный мастер](rust/progress/studio-3187-20261220-native-build-repair/music-gui-f675.json)
прошёл Windows и отдельный Linux readback: 22 наблюдения, 61 команда, 5 PNG.
Это контролируемый набор 1 active + 2 trash; реальные **65 active + 90 trash**
и их точные исходники подтверждены отдельными production CLI-протоколами.
[Прежнее аудио](rust/progress/Studio-3187-20261220-LEGACY-PREVIEW.md) и
[подписанный ZIP моделей](rust/progress/Studio-3187-20261220-MODEL-ZIP-NATIVE-RESULT.md)
на `9941657` прошли native-проверки и независимые readbacks. Audio: 25 Windows
тестов, оригинальный CLR serializer, 12 UI-состояний, 6 просмотренных кадров,
7 отрицательных контролей. Model ZIP: 28 Windows тестов в 7 запусках,
31 CLI-сценарий, 6 UI-наблюдений, 9 отрицательных контролей.
[Сводка 9941657](rust/progress/Studio-3187-20261220-INTEGRATED-RESULT.md) сохраняет
исходный отказ старого Portable на подписи источника обложки; последующий
успешный `07e7420` приведён отдельно и не переписывает этот отказ.

Прежние автоматические обложки повторно не требуются. Изображение MIDI-страницы
не назначается обложкой песни без явного выбора. Независимый перенос музыки
работает без старого `settings.json`; полный личный перенос настроек остаётся
отдельным условием. Полная приёмка релиза открыта.

### Новый блок: музыка, обложки, исходный звук и буфер

[Роль обложки](rust/progress/Studio-3187-20261220-COVER-ROLES.md): автоматическая картинка MIDI-страницы сохраняется во вложениях, но не назначается обложкой песни сама. «Из архива» даёт предпросмотр, «Применить» — явный выбор. Ручные и скрытые обложки сохраняют свой смысл; повреждённое вложение не маскируется отсутствующей картинкой. 14 core-тестов и 2 сетевых offline-теста прошли. Отсутствующий перестраиваемый AUTO cache больше не блокирует музыку; отсутствие ручного изображения остаётся ошибкой. Это соответствует разделению рабочих данных и кэша в §14 ТЗ и уточнению пользователя; новый архив covers больше не требуется.

[Отдельный перенос музыки](rust/progress/Studio-3187-20261220-MUSIC-TRANSFER.md) реализован в production CLI и проверен на **65 активных + 90 удалённых** записях. Одиннадцать фактических команд прошли: preview/export/import, выборочные 8 и полный набор 90, повтор без новых дублей, повторное открытие и обратный экспорт. Все 155 партитур и оба выбранных индекса обратного экспорта побайтно совпали; 24 оригинальных MIDI и 1 214 primary/backup metadata сохранены точно. Исходные архивы и файлы не изменены. Доставка содержит исходный package с 65 активными и отдельной неактивной корзиной; тестовая копия после восстановления всех 90 пользователю как начальный профиль не выдаётся.

Это новый строгий `music-only` origin; он не выдаётся за native-перенос всей установки и не создаёт старые настройки. В существующей Studio корзина читается через «Моя музыка → Сохранённое… → Корзина». Первое создание музыкальной копии теперь подключено к штатному мастеру в новом блоке выше; его нативный прогон ещё ожидается. Полный legacy plan по тем же данным имеет **один обнаруженный global blocker: отсутствующий выбранный settings.json**, exit3 без создания назначения. Автоматические обложки больше не являются этим blocker. Исторические raw metadata всех старых файлов сохраняются отдельно; их неподключённые/backup overrides не объявляются автоматически применёнными к корзине.

[Фрагмент WAV](rust/progress/Studio-3187-20261220-WAV-RANGE.md): поля «От, с»/«До, с», точные целочисленные границы, полная копия исходника, отдельная копия исходных PCM-кадров и отзыв устаревшего подтверждения. Прежний whole-WAV v1 сохранён. Сканер использует общий RIFF-контракт; исходник ограничен 512 МиБ/3 часами, участок — 30 минутами. Core6, прежний audio11, очередь18 и UI-протокол1 PASS; 3 прежних ignored-сценария не запущены. Новый независимый reader прошёл 6 групп/36 отказов; прежние readers — 33/96 отрицательных проверок. Два новых нативных окна добавлены в основной workflow без дополнительных расчётов модели.

[Профили WASAPI](rust/progress/Studio-3187-20261220-WASAPI-BUFFER-PROFILES.md): «Устойчивый» сохраняет прежние параметры, байты настроек и ключ калибровки; «Малая задержка» запрашивает минимальный shared-буфер и читает фактически принятый размер. Устройство и профиль захватываются одной структурой; изменение профиля отзывает прежнюю P04-привязку. 80 focused Linux tests и Windows metadata check прошли. Новый Windows-сценарий проверит выбор/Cancel/Apply/отказ записи/перезапуск: 23 UIA-действия, 14 состояний, 5 PNG, 3 процесса. Физическая задержка не измерена.

[Общий gate](rust/progress/studio-3187-20261220-music-audio-block/validation.json): Windows GNU Clippy всех целей PASS, итоговый `cargo fmt --all --check` PASS. Исходные неудачные попытки и исправления сохранены. После Clippy форматирование переставило только объявление модуля companion. Матрица35d имеет Linux/format SUCCESS; Windows выполнил все шаги, но получил общий cancelled на 901-й секунде при job-budget15минут. Для следующего запуска запас сборки увеличен до20минут; бюджеты действий приложения и критерии приёмки не изменены.

### Dettato: подтверждённая диагностика и открытый критерий

[Windows/Linux trace](rust/progress/Studio-3187-20261220-DETTATO-NATIVE-TRACE-RESULT.md): Linux50640617200 SUCCESS; Windows50640617191 остановлен известным historical-MIDI gate. Диагностический trace получен на обеих платформах, generic/AVX2 внутри каждой платформы совпадают. Windows сохраняет прежний MIDI092a3413…, Linux — historical6d391602…. Первое диагностическое межплатформенное различие найдено в Transcriber; после Evidence onset совпадает, в итоговых407 событиях остаётся offset-различие. Это локализация диагностического executable, а не доказанная первопричина или trace обычного production-процесса. `ordinary fulltrace=false`, `admission=false`; эталоны и численная политика не изменены. Противоречие exact historical MIDI и strict no-increase Windows quality, а также GM42 на2382 остаются открытыми.

### Границы текущей приёмки

Предыдущие нативные доказательства сохраняются: [c05 Portable](rust/progress/Studio-3187-20261220-C05-PORTABLE-RESULT.md), [owner dirty/page-abandon](rust/progress/Studio-3187-20261220-NATIVE-OWNER-REPAIR-RESULT.md), [current bundle](rust/progress/Studio-3187-20261220-CURRENT-BUNDLE-RESULT.md) и [Piano Roll/диагностика переноса](rust/progress/Studio-3187-20261220-C05-UI-READBACK.md). Они не объявляются исполнением нового блока.

**43 основные строки, 42 действующих маршрута, 0 полностью принятых.** Статусы полной приёмки не повышены. Исторический ориентир 93% не является долей принятой матрицы. Музыкальный мастер, MP3/FLAC/OGG, прежнее аудио и подписанные ZIP-модели имеют фактические native-доказательства указанных выше ревизий. Подпись Home и 15/15 raw-файлов подтверждены отдельным Portable 2e82bc04. Сейчас открыты собственный Portable нового канала обновлений, его нативный A/B-маршрут и перечисленные выше программные блоки. Физические Windows 10/11, звук/MIDI/игра, Narrator/IME/мониторный DPI, длительные аппаратные проверки, полный личный профиль и производственная конфигурация подписи/канала остаются отдельными условиями.

### Подтверждённый предшественник · блок N


Подтверждён ограниченный программный [блок N: проекты нескольких сохранённых архивов в отдельном профиле](rust/progress/Studio-3187-20261220-N.md).

В «Переносе данных» можно выбрать проекты из нескольких V2-архивов, сверить общий план и явно создать самостоятельный пакет. Ограничения: **8 архивов, 32 проекта, 128 МиБ выбранных данных**. Отдельное окно получает собственную библиотеку, настройки и историю версий. После удаления источников и перемещения всей папки пакет открывается снова; сохранённые изменения остаются, удалённая версия не импортируется повторно. Музыка и голос автоматически не запускаются.

Приложение и Portable — [`b256717b`](https://github.com/joker1228550/Pianino-Autoplay/commit/b256717b56b2148da06ae710f828b6b07e898fd0). [Windows/Portable 50586012727](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50586012727), [Rust 50586012725](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50586012725) и [focused 50586012765](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50586012765) — **SUCCESS**. Новый маршрут в каждом Windows-прогоне: **18 наблюдений, 62 команды UIA, 7 PNG, 4 штатных завершения**, отдельно 2 наблюдения размера и 2 ожидания завершения фоновой операции. CLI — **31 команда**. Windows Debug/Release: по **2 103 passed**, Linux: по **1 880 passed**, во всех четырёх секциях **0 failed**. Целевые повторы не прибавлены к totals.

Portable: **27 891 458 байт**, SHA-256 `9b2afe5edcd9646883badfbb3876ed52fe16cdc0f8943824b96fe46123d0fe8f`; проверены **7 внутренних сумм, все 8 файлов повторной упаковки и 618 исходных файлов**. [Setup 50588267335](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50588267335) на [`5f2b5535`](https://github.com/joker1228550/Pianino-Autoplay/commit/5f2b553552d820bc7a306f59bc88514ab62ddb96) подтвердил **M → N → M**, sequence **15 → 16 → 15**, сохранив **7 файлов стандартного профиля в 8 снимках**. Это проверка стандартного профиля установщика; жизненный цикл нового N-пакета подтверждён его собственными CLI/native-проверками. Обычный канал остаётся **UNCONFIGURED**.

Все 7 кадров каждого успешного N-прогона просмотрены двумя проверяющими. Перекрытий элементов управления не обнаружено; у широкого кадра сохранено ограничение захвата последних 28 столбцов внешнего фона. [Итоговый readback N](rust/progress/Studio-3187-20261220-N-READBACK.json) связывает точные исходники, артефакты, Portable, setup и неуспешные первые проверки. [Правила повторной сверки](rust/progress/studio-3187-20261220-n/readback/README.md) объясняют сохранение байтов Windows, происхождение декодированных журналов GitHub и восстановление только двух явно пустых каталогов после переноса ZIP.

Инженерный ориентир — **около 93%**; **43 основные строки / 42 действующих маршрута / 0 полностью принятых**. Статусы сквозной приёмки сохранены. Следующий установленный [пробел](rust/progress/studio-3187-20261220-n/review/next-gap-review.md) — восстановление ещё не применённых изменений отдельной ноты, группы нот и микса дорожек с сохранением явных «Применить»/«Отмена». Физические Windows 10/11, слышимый звук, игровой ввод, ручные Narrator/IME, физический DPI, полный пользовательский набор и производственный выпуск остаются открытыми.

### Подтверждённый предшественник · блок M

Подтверждён ограниченный программный [блок M: повторное открытие сохранённого архива](rust/progress/Studio-3187-20261220-M.md).

Пользователь выбирает папку готового V2-архива, проверяет её и отдельно открывает выбранный редактор, партию либо MIDI в новой рабочей копии. Прежняя папка приложения не нужна. Смена архива и повторная проверка отзывают старые команды; подмена содержимого и занятое имя дают явный отказ. Архив сохраняется, музыка и голос автоматически не запускаются.

Приложение и Portable — [`b064b10d`](https://github.com/joker1228550/Pianino-Autoplay/commit/b064b10de240f94a02f046616e20f8f5d6cb39c4). [Windows/Portable 50580052730](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50580052730), [Rust 50580052764](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50580052764), [focused 50580052725](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50580052725) и отдельные проверки версий/доступности — **SUCCESS**. M: **31 наблюдение, 108 команд UIA, 9 штатных завершений, 8 архивов и 6 PNG**. Все шесть кадров просмотрены дважды; блокирующих перекрытий нет, ограничения компактных строк и 96 DPI записаны. Windows Debug/Release: по **2 083 passed**, Linux: по **1 870 passed**, во всех четырёх секциях **0 failed**. Целевые повторы не прибавлены к workspace totals.

Portable: **27 782 076 байт**, SHA-256 `e45893d2e1a70cb84bcd1656550caaad8dc4ea789f2f7663d4e7dbadf936a64f`; проверены 7 внутренних сумм и совпадение всех 8 файлов после повторной упаковки. [Setup 50582051520](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50582051520) на [`5e191189`](https://github.com/joker1228550/Pianino-Autoplay/commit/5e191189281872472871176053d82bad4645d1d9) проверил **L → M → L**, sequence 14 → 15 → 14, сохранив **7 файлов профиля во всех 8 снимках**. Канал остаётся **UNCONFIGURED**. [Итоговый readback M](rust/progress/Studio-3187-20261220-M-READBACK.json) связывает точные ZIP, исходники, Portable, setup и сохранённые журналы Windows без преобразования переводов строк.

Инженерный ориентир — **около 93%**; **43 основные строки / 42 действующих маршрута / 0 полностью принятых**. Статусы сквозной приёмки сохранены. На завершении M [план блока N](rust/progress/studio-3187-20261220-m/next-gap-review.md) определял следующий шаг — проекты нескольких архивов в отдельном профиле с корректным повторным открытием. Его результат приведён в текущем разделе N. Физические Windows 10/11, слышимый звук, игровой ввод, ручные Narrator/IME, полный пользовательский набор и производственный выпуск остаются открытыми.

### Подтверждённый предшественник · блок L

Подтверждён ограниченный программный [блок L: выбранная версия старой истории](rust/progress/Studio-3187-20261220-L.md).

Пользователь отдельно выбирает основной или резервный индекс, историческую запись и проект внутри проверенного архива. Список не открывает все документы заранее; смена выбора отзывает прежние команды. Архив и исходные JSON сохраняются побайтно, а редактирование происходит в отдельной рабочей копии.

Приложение и Portable — [`76db7892`](https://github.com/joker1228550/Pianino-Autoplay/commit/76db7892b7f1dbc75407989552b8834797809d31). [Windows/Portable 50562546520](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50562546520), [Rust 50562546457](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50562546457), [focused 50562546495](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50562546495), диагностика версий и доступности завершились успешно. Новый маршрут: **51 наблюдение, 156 команд UIA, 8 штатных завершений, 5 архивов и 8 просмотренных PNG**. Windows Debug/Release: по **2 065 passed**, Linux: по **1 860 passed**, во всех четырёх секциях **0 failed**. Повторные целевые проверки к этим числам не прибавлены.

Portable: **27 742 506 байт**, SHA-256 `c0b28d9187fa07e13276c572a57141cd22ab99bd3b1cd5d0a862dd3cf19fa0a4`; проверены 7 внутренних сумм и совпадение всех 8 членов после перепаковки. [Setup 50564713520](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50564713520) на `2c575e59` подтвердил **K → L → K**, сохранив 7 файлов профиля во всех 8 снимках. Канал остаётся **UNCONFIGURED**. [Итоговый readback L](rust/progress/Studio-3187-20261220-L-READBACK.json) связывает точные исходники, артефакты и проверки. Прежний неопубликованный JSON недоступен; пакет восстановлен из авторитетных артефактов с собственной описью. Тождество прежним 1 053 файлам не заявляется.

Инженерный ориентир остаётся **около 93%**; **43 основные строки / 42 действующих маршрута / 0 полностью принятых**. Статусы сквозной приёмки сохранены. Следующий самостоятельный шаг — повторное открытие сохранённого архива K/L без прежней папки; затем пакет нескольких архивов и отдельный жизненный цикл нового профиля. Физические Windows 10/11, слышимый звук, игровой ввод, полный пользовательский набор и производственный выпуск остаются открытыми.

### Подтверждённый предшественник · блок K

Подтверждён ограниченный программный [блок K: старые черновики в нативном мастере](rust/progress/Studio-3187-20261219-K.md).

В существующем окне «Перенос данных» пользователь выбирает прежнюю папку, видит состояние основной и резервной копий, подтверждает отдельный архив и явно открывает нужный проект в новой рабочей копии. Сохранение не меняет исходный черновик и архив; сырой текст не применяется автоматически.

Приложение [`1e92eae`](https://github.com/joker1228550/Pianino-Autoplay/commit/1e92eae8ba8ac8b7eebcc9f2a1f04304388fc68c), Rust CI, native/Portable, focused K и setup прошли проверку. Новые кадры просмотрены обоими проверяющими. [Итоговый readback K](rust/progress/Studio-3187-20261219-K-READBACK.json) связывает точные исходники, успешные Actions, Portable, setup и два просмотра новых кадров. Обычный канал установщика — **UNCONFIGURED**.

Инженерная оценка — **около 93%**; **43 основные строки / 42 действующих маршрута / 0 полностью принятых**. Статусы сохранены. Следующий [блок L](rust/progress/studio-3187-20261219-k/next-gap-review.md) — просмотр прежнего индекса истории и перенос одной явно выбранной версии. Физические Windows 10/11, звук, игровой ввод, полный пользовательский набор и производственный выпуск остаются открытыми.

### Подтверждённый предшественник · блок J

Подтверждён ограниченный программный [блок J: версионируемый перенос .NET-черновиков](rust/progress/Studio-3187-20261219-J.md). Явный архив `PIANINO-LEGACY-DRAFT-2` сохраняет `LegacyTextV1`, темп, паузы, подстановки и документные ручные пометки только для подтверждённого текстового Document. Raw-текст остаётся отдельным черновиком; неоднозначные данные получают review. Прежний v1 воспроизведён побайтно.

Приложение и Portable — [`2e48f6d`](https://github.com/joker1228550/Pianino-Autoplay/commit/2e48f6d96146f41fd4c9d7435051c623a3ed5b9b). [Rust CI 50532793282](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50532793282) и [native/Portable 50532793264](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50532793264) — **SUCCESS** на этом точном исходнике. Полные Debug/Release: **1 827/1 827 passed на Linux**, **2 015/2 015 passed на Windows**. Локальные 10 core + 4 integration и focused-повторы к этим totals не прибавлены.

Отдельный CLI/readback подтвердил **47 вызовов / 130 сохранённых файлов** и точное воспроизведение **6 файлов / 4 809 байт** эталона v1. Локально прошли **4 негативных контроля reader**. Native workflow повторил существующие Windows-проверки; новый GUI-маршрут переноса v2 в этом блоке не добавлен.

[Точный readback J](rust/progress/Studio-3187-20261219-J-READBACK.json) связывает Portable **27 672 588 байт**, SHA-256 **`622cd9228d04cc6e21125c185e620a0ad05daba62297c3be8e87106785d96198`**, **7 внутренних SHA-256** и **8/8 членов** повторной упаковки. Setup [`4c9eb9e`](https://github.com/joker1228550/Pianino-Autoplay/commit/4c9eb9e2b18afbf920477ceb22bc75db7daa14ba), [run 50534732047](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50534732047) — **SUCCESS**: A=`9a5e631` / sequence 11 → B=`2e48f6d` / sequence 12 → A; сохранены **7 файлов во всех 8 снимках** существующего синтетического профиля. Ordinary kit содержит **4 файла / 3 SHA-256**; обычный канал остаётся **UNCONFIGURED**.

Инженерная оценка остаётся **около 93%**; **43 основные строки / 42 действующих маршрута / 0 полностью принятых**. Статусы не повышены. Следующий [блок K](rust/progress/studio-3187-20261219-j/next-gap-review.md) — явный маршрут v2 в существующем окне «Перенос данных»: план, primary/backup и причины review, отдельный архив и явное открытие проверенной копии. Физические Windows 10/11, игровой ввод, слышимый звук, полный пользовательский набор и производственный выпуск остаются открытыми.

Пакет I из 499 документов и доказательств опубликован коммитом [`ed07e4b`](https://github.com/joker1228550/Pianino-Autoplay/commit/ed07e4bbe64ee2a88b39233dcd2ed6f65b05e5b7). Git-дерево совпало с зафиксированным пакетом; ссылки, размеры и SHA-256 проверены повторно. Инженерная оценка остаётся **около 93%**, формальная приёмка открыта.

### Подтверждённый предшественник · блок I

19.12.2026 подтверждён ограниченный программный [блок I: VP-карточка в открытый старый текст](rust/progress/Studio-3187-20261219-I.md). Приложение и Portable — [`9a5e631`](https://github.com/joker1228550/Pianino-Autoplay/commit/9a5e6316158607cd95200c7d0a14501c996e3bf2); [Rust CI 50527306075](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306075) и [native/Portable 50527306003](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50527306003) — **SUCCESS** на этом точном исходнике. Полные Debug/Release пересчитаны отдельно; focused-повторы к ним не прибавлены. Focused-запуски `8eeefa4` сохранены как историческая диагностика. Полный финальный native workflow заново проверяет settings, text и versions на текущем исходнике.

Подготовленная карточка Virtual Piano входит в уже открытый LegacyTextV1 через явный preview: «Заменить текст» или «Добавить к тексту». Preview показывает результирующий текст и предлагаемые правила. При добавлении к существующей музыке сохраняются её шаги и паузы; отсутствие timing metadata не подставляет defaults. Ручные пометки защищают паузы. Явный перенос создаёт одну составную text+rules правку Undo/Redo; Cancel оставляет документ прежним. Команда «Перенести в черновик» повторно проверяет исходный материал, его digest/generation, редактор и исходную партию. Перенос не запускает музыку и не заменяет последнее корректное исполнение; применение текста к партии остаётся отдельной командой.

I native: **30 наблюдений, 134 UIA-команд, 4 штатно завершённых процессов, 10 сохранённых проектов, 6 PNG и 102 связанных исходников**. Проверены Cancel, Replace/Append, manual/current и отсутствие timing metadata, единый Undo/Redo, stale refusal, Save/restart, invalid draft с прежним last-good и отсутствие входа для exact MIDI. Native stale-сценарий объединяет потерю material owner и изменение правил; изолированный rules-only guard проверен в core. Повторён oracle H: **216 CLR-векторов**. Использованы два собственных HTML fixture и программный вывод CI.

[Точный readback I](rust/progress/Studio-3187-20261219-I-READBACK.json) связывает Portable **27 645 469 байт**, SHA-256 **`fb1e86329844f8935fb6f1b23a820d2ee251375016ed227088a792bc0b51e97f`**, **7 внутренних SHA-256** и **8/8 членов** повторной упаковки. Тождество внешнего ZIP после перепаковки не заявляется.

[setup 50530102528](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50530102528), исходник [`c551cdf`](https://github.com/joker1228550/Pianino-Autoplay/commit/c551cdf3f3de03a93b92c749f3e41b4af1053a17), — **SUCCESS**. A=`bcb7f61` / sequence 10 → B=`9a5e631` / sequence 11 → A; сохранены **7 файлов во всех 8 снимках** синтетического профиля, включая legacy-timing-settings.v1. Явное подтверждение и возврат проверены программно. Откат сохраняет файлы, но не добавляет декодирование новых форматов прежнему приложению.

Два рецензента просмотрели **6 PNG приложения и 8 PNG setup**. Каждый кадр связан с фактическими байтами и SHA-256; оба обзора для каждой области завершены без блокирующих замечаний. Покадровые выводы и ограничения: [i-root-ui-review.json](rust/progress/studio-3187-20261219-i/visual/i-root-ui-review.json), [i-ui-review.json](rust/progress/studio-3187-20261219-i/visual/i-ui-review.json), [i-setup-root-ui-review.json](rust/progress/studio-3187-20261219-i/visual/i-setup-root-ui-review.json), [i-setup-ui-review.json](rust/progress/studio-3187-20261219-i/visual/i-setup-ui-review.json). Дополнительные неблокирующие замечания: [i-setup-root-ui-review.json](rust/progress/studio-3187-20261219-i/visual/i-setup-root-ui-review.json): Системные кнопки подтверждения отображаются как Yes/No в английском CI-окружении.; [i-setup-root-ui-review.json](rust/progress/studio-3187-20261219-i/visual/i-setup-root-ui-review.json): Реальные кадры сняты при 96 DPI; fixture-проверки шрифта 100/125/150/200% не являются переключением DPI монитора..

**Инженерная готовность к единому ручному тесту остаётся около 93%.** Это сопоставимая оценка программного объёма, не формальная приёмка. **43 основные строки / 42 действующих маршрута / 0 полностью принятых**; состояния не повышены. Доказательства I добавлены в **T05/T07/T14/T16/T21/T23/T32/T33**. Обычный канал — **UNCONFIGURED**. Физические Windows 10/11, игровой ввод, слышимый звук, Narrator/IME и физический DPI, полный пользовательский набор, публичная подпись и производственный выпуск остаются открытыми. 65 активных и 90 удалённых пользовательских записей этим блоком не менялись.

**План после I (исторический):** [версионируемый мост старых .NET raw draft](rust/progress/studio-3187-20261219-i/local/next-gap-review.md). Сохранить PIANINO-LEGACY-DRAFT-1 неизменным; отдельный v2 должен переносить notation-only LegacyTextV1 и документные CustomizedPauses/manual-биты. Текущая конвертация raw draft в StudioV1 этим блоком не заменена.

### История · блок H

На этой исторической точке сверенный блок — [блок H: старый текст, паузы и темп](rust/progress/Studio-3187-20261219-H.md). Явный `LegacyTextV1` сохраняет исходные Normal/Fast, удержание, подстановки и символьные паузы с ручными пометками. Нативная панель отделяет Apply/Cancel от применения текста к партии; текст и правила имеют общий хронологический Undo/Redo. PNPROJ07/08 сохраняют черновик отдельно от последнего корректного исполнения, включая ошибочный текст после перезапуска. StudioV1 и прежние PNPROJ05/06 сохраняют свою семантику.

Приложение и Portable [`bcb7f61`](https://github.com/joker1228550/Pianino-Autoplay/commit/bcb7f61cd9cde776f33062e0f567e02b490e537b) подтверждены [Rust CI 50511905256](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50511905256) на исходном H `693e3546` и [native/Portable 50512419467](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50512419467). Git-объекты кода, Cargo, baseline/scripts и Rust workflow между этими точками совпадают. Полные Debug/Release: по **1972 passed** на Windows и по **1788 passed** на Linux; focused-повторы не прибавлены. CLR oracle: **216 векторов**; H native: **28 наблюдений, 58 UIA-команд, 4 процесса и 6 PNG**. [Точный readback](rust/progress/Studio-3187-20261219-H-READBACK.json) связывает Portable размером **27 604 013 байт**, семь внутренних SHA-256 и восемь членов архива с проверенной сборкой.

[Setup 50514656995](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50514656995), исходник [`e2d43e4`](https://github.com/joker1228550/Pianino-Autoplay/commit/e2d43e445ff9bc0df8aa107e887cdee241d0b925), — **SUCCESS** на Windows и Linux: A=`081586f` / sequence 9 → B=`bcb7f61` / sequence 10 → A, **7 файлов во всех 8 снимках** синтетического профиля. Всего два рецензента просмотрели **14 PNG** приложения и setup; блокирующих перекрытий нет. Пониженный контраст отключённой строки и английские Yes/No/Accepted в setup остаются неблокирующими замечаниями. Откат сохраняет новые файлы, но прежняя сборка не получает декодер PNPROJ07/08.

Инженерная готовность к единому ручному тесту остаётся **около 93%** — сопоставимая оценка программного объёма, не формальная приёмка. **43 основные строки / 42 действующих маршрута / 0 полностью принятых**; статусы не повышены. Намеченный после H функциональный участок — [одна карточка Virtual Piano в открытый legacy-черновик с защищёнными рекомендациями и единым Undo](rust/progress/studio-3187-20261219-h/next-gap-review.md); версионируемый перенос старых .NET черновиков остаётся отдельной задачей. Физические Windows 10/11, игровой ввод и слышимый звук, полноразмерный пользовательский набор, производственный выпуск и публичная подпись не приняты. Обычный канал setup остаётся **UNCONFIGURED**. История проверок и остальные ограничения — в [журнале](RUST_PROGRESS_RU.md).

### История · блок G

Предыдущая сверенная программная точка — [блок G](rust/progress/Studio-3187-20261219-G.md): сохраняемый повтор обычного прослушивания композиции или выделенного фрагмента, по умолчанию выключенный. Черновик, Save/Cancel/Reset и явный legacy import отделены от нового Start; захваченные границы, естественное завершение прохода, Pause/Stop и отсутствие самозапуска проверены в ограниченном программном стенде. Приложение `081586f`, точный Portable и setup `75f1d7e` прошли обязательные CI и [повторную сверку артефактов](rust/progress/Studio-3187-20261219-G-READBACK.json); установка проверена как A=`68a1af1` / sequence 8 → B=`081586f` / sequence 9 → A, с сохранностью 6 файлов в 8 снимках профиля. Native: 71 наблюдений / 22 состояний панели / 77 исходников; лично и независимо просмотрены 14 PNG. На этой исторической точке инженерная готовность оценивалась **около 93%**. Это оценка программного объёма; 43 основные строки / 42 действующих маршрута / 0 полностью принятых. Политика фонового прослушивания главного окна сохранена; очередь, тренировки и P09 независимы. Старый .NET text bridge, игровая/физическая приёмка, полный выпуск, производственные Full/Update и доверие издателю оставались открытыми; обычный setup — **UNCONFIGURED**. [Записка перед H: паузы и темп](rust/progress/studio-3187-20261219-g/next-pause-gap-review.md); точные ограничения и история F сохранены в [журнале](RUST_PROGRESS_RU.md).

### История · Rust Full/Update и восстановление запуска

**Подтверждён крупный блок Rust Full/Update и восстановления запуска:** [реализация, проверенные виды и ограничения](rust/progress/RUST-CANDIDATE.md), [точный readback](rust/progress/RUST-CANDIDATE-READBACK.json). Новое приложение `4d6ca9e` исправляет перекрытие «Сеанс» и уведомлений. [Rust CI 50390247959](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50390247959) и [Windows / Portable 50390247911](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50390247911) — **SUCCESS**. Пакеты и контроллеры `2a2115f` прошли [50393044638](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50393044638), включая отдельный Linux delivery и независимое чтение скачанных артефактов. Full и Update содержат один точный новый Portable; переход и откат проверены с реальным ответом приложения, собственным Job и журналом. Внешние пакеты остаются неподписанными программными кандидатами, полный производственный T23 не закрыт.

**На этой исторической точке программная готовность оценивалась примерно в 85%.** Это инженерная оценка реализованных функций и оставшихся работ, не процент принятых требований. Следующие направления: T18, производственный установщик/обновлятор и состав поставки, реальная совместимость профилей/документов, оставшиеся UI-состояния, доступность и смешанная работа. Все 42 действующих маршрута ещё не приняты целиком; частные 65+90 записей этим блоком не мигрировались. После программной доводки владелец проводит единый ручной тест; промежуточный тест не назначается.

### История · сохранённая корзина и очередь

**Подтверждён крупный блок сохранённой корзины и очереди:** [реализация и проверки](rust/progress/LEGACY-RECOVERY.md), исходник приложения [`67ad31e`](https://github.com/joker1228550/Pianino-Autoplay/commit/67ad31ed6163c0b8be4cde6c3e751eabd0672965). [Windows / Portable 50375534500](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50375534500) — **SUCCESS**, [Portable readback](rust/progress/LEGACY-RECOVERY-READBACK.json) пройден. Обе Rust-матрицы и format прошли; численная сверка выполнена независимо по точным артефактам, поскольку удалённый job не смог завершить checkout GitHub. Общий Rust workflow успешным не объявляется. Восстановление сохраняет отдельные прежние ID, исходные байты и метаданные; перенос очереди требует подтверждения и не запускает музыку. Native: 31 наблюдение панели + 2 очереди, 21 инвентаризация, 8 просмотренных PNG, 2 штатных выхода. Семь SHA и 8/8 повторно упакованных членов Portable совпали. Исправление контроллера и сетевые отказы CI сохранены в истории.

**На этой исторической точке программная готовность оценивалась в 80–85%.** Это инженерная оценка, не доля принятых требований. Намеченный тогда единый Rust Full/Update-кандидат с реальным подтверждением запуска и восстановлением проверен последующим блоком выше. T18 и полнота совместимости/интерфейса остаются открытыми. Промежуточный ручной тест владельцу не назначался; полноразмерная миграция текущих 155 документов не выполнялась.

### История · фоновая загрузка и восстановление браузера

**Подтверждены следующие два блока:** [фоновая загрузка при запуске, из сохранённого каталога и при продолжении сеанса](rust/progress/DOCUMENT-LOADING.md), [отмена запуска и восстановление WebView2](rust/progress/T16-BROWSER-RECOVERY.md). Исходник [`2670d91`](https://github.com/joker1228550/Pianino-Autoplay/commit/2670d91fbe5db3ff18abe0ccd808af7310f23068); [Rust CI 50361634591](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50361634591) и [Windows / Portable 50361634536](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50361634536) — **SUCCESS**, [Portable readback](rust/progress/DOCUMENT-LOADING-READBACK.json) пройден. Новый loader: 19 наблюдений / 6 PNG / 18 UI roundtrips; браузер: 31 / 11 / 9 наблюдений браузера/Studio/PNG и 4 выхода. Проверены late callback, настоящий отказ browser process, cookies после полного перезапуска и отсутствие самозапуска композиции. Девять новых кадров просмотрены; 7 внутренних SHA и 8/8 повторно упакованных членов Portable совпали.

**Общий ориентир готовности к ручному тесту — около 80% (75–85%).** Это инженерная оценка реализации; 42 действующих маршрута ещё не приняты целиком. Основные оставшиеся программные направления: доступное восстановление старой корзины/очереди, T18, полнота совместимости и единый кандидат Full/Update. Промежуточные ручные проверки владельцу не назначаются. Полноразмерная миграция текущих 155 записей не выполнялась.

**Ранее подтверждён блок встроенного браузера, кэша каталогов и фонового открытия файлов:** [реализация и границы проверки](rust/progress/T16-BROWSER.md), итоговый исходник [`5896134`](https://github.com/joker1228550/Pianino-Autoplay/commit/5896134afe9acb3c9a58e322b67edb404b096966), дерево `cb52e34b9b47f524dbea60ea59f21736e3176394`. [Rust CI 50346585693](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50346585693) и [Windows / Portable 50346585440](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50346585440) — **SUCCESS**. В каждом Debug/Release Windows: 1668 passed / 0 failed / 32 ignored, Linux: 1488 / 0 / 28; форматирование и строгий Clippy пройдены. [WebView2 согласован владельцем 18.12.2026](rust/progress/T16-BROWSER-DECISION.md); используется установленная среда без автоматической установки, с отдельными профилями Online Sequencer и Virtual Piano.

Настоящий WebView2 `131.0.2903.86` прошёл 25 наблюдений браузера, 8 наблюдений основного окна, 6 нативных PNG и 3 штатных выхода; подтверждены отдельные профили и восстановление cookie OS после повторного открытия. Основной стенд: 295 клиентских кадров, 13 HUD, 153 штатных выхода; каталог: 107 native checks, включая переход через свежий кэш. Фоновое открытие файла проверено с отзывчивым UI, отменой и следующим успешным открытием. Это реальная работа WebView2 с локальными синтетическими страницами, а не подтверждение живых сайтов. Точный [Portable readback](rust/progress/T16-BROWSER-READBACK.json) принят: 7 внутренних SHA, повторная упаковка 8/8, визуально просмотрены 6 браузерных и 2 каталожных кадра итогового исходника. Первоначальный отказ сохранения cookie и его исправление сохранены в истории блока.

Готовность к общему ручному тесту ориентировочно **80% (75–85%)** — инженерная оценка, не доля принятых требований. T16, T18 и полное ТЗ остаются открытыми; текущие 155 записей ещё не мигрированы. Полноразмерная итоговая приёмка этим блоком не выполнялась.

**Ранее подтверждён блок данных:** [T22 · обслуживание](rust/progress/T22-DATA.md) и [сохранение корзины/очереди с обратным экспортом](rust/progress/PLAYLIST-PRESERVATION.md), исходник [`c8ffa7a`](https://github.com/joker1228550/Pianino-Autoplay/commit/c8ffa7adf1536f3ad63845d07884328a09adcff6). Rust CI [50331869734](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50331869734) и Windows / Portable [50331869668](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/50331869668) — SUCCESS; 107 native checks, 7 просмотренных кадров и точный [Portable readback](rust/progress/T22-DATA-READBACK.json).


**История подтверждённых блоков 18 декабря 2026 года.** Владелец продолжил реализацию крупными блоками на GitHub. [T16 · получение композиции, отдельный предпросмотр и импорт](rust/progress/T16-MATERIALS.md) подтверждён обоими CI, native Windows и readback Portable исходника `9bfee42`; [долговечная очередь скачивания](rust/progress/T16-DOWNLOADS.md) исходника `23797fb` подтверждена обоими CI, 184 native checks, семью просмотренными PNG и readback Portable. Очередь сохраняет выбранную подборку, работает при закрытом каталоге и восстанавливает незавершённые задания без автозапуска. [Материал Virtual Piano](rust/progress/T16-VIRTUAL-PIANO.md) исходника `d6e3587` подтверждён обоими CI, 95 native checks, настоящим C# ↔ Rust сравнением 24 случаев, шестью просмотренными VP PNG и полным readback Portable. Подтверждены независимый предпросмотр, сохранение в захваченную подборку, явное открытие Studio и точный HTML после повторного открытия проекта. [Долговечная очередь Virtual Piano](rust/progress/T16-VIRTUAL-DOWNLOADS.md) исходника `db35b57` подтверждена обоими CI, 218 native checks, семью просмотренными кадрами новой очереди и полным readback Portable. Реализованы раздельное хранение, общий исполнитель и восстановление подготовленного результата без повторного HTML fetch; исправлены согласованность pending Start и обработка частичной записи. Дополнительно просмотрены две VP material и две OS queue регрессии; текущий плейлист 65+90 этим блоком не затрагивается. Намеченный тогда встроенный браузер подтверждён последующим блоком выше; T16 целиком остаётся частичным. [Базовые каталоги](rust/progress/T16-CATALOGS.md) исходника 578f9ae также прошли оба CI и readback Portable. Для [T21 · уведомления и настройки](rust/progress/T21-NOTIFICATIONS.md) подтверждены CI, native Windows и readback Portable исходника `3658657`; полный выпуск остаётся открытым. Подтверждённая точка P09 — [B31–B36](rust/progress/P09-B31-B36.md); предыдущая [контрольная точка основного переноса](rust/progress/Studio-3187-20261216-J.md) сохранена. Рабочая ветка `implementation/neon-studio-20261207`. Цель сохраняется до полного выполнения ТЗ. Публикация финального выпуска требует отдельного разрешения владельца. Публикацию конкретных файлов владелец санкционирует отдельно.

[Полное ТЗ](RUST_MIGRATION_3.18.7_RU.md) · [Журнал и точка продолжения](RUST_PROGRESS_RU.md) · [Матрица приёмки](rust/progress/ACCEPTANCE_RU.md) · [Запуск](rust/README.md)

**Актуальные пользовательские данные:** [актуальный плейлист от 18.12.2026](rust/progress/CURRENT-PLAYLIST-20261218.md) — **65 активных композиций и 90 записей корзины**, всего 155 `.autoplay`. Архив `playlist.zip` с SHA-256 `27596b25842e1406963d5da12a59341a9a9cf54ab0af870fa74044bbace0ebec` заменяет прежний набор для текущего объёма и приёмки. Старые 128 записей учитываются только как исторический корпус совместимости. Инвентаризация и сверка 155 исходных хэшей завершены; миграция и воспроизведение нового плейлиста ещё не подтверждены.

## Ожидаемый результат

Довести все собственные компоненты 3.18.7 до единого выпуска на Rust. Сохранить прежние функции, авторские данные, доступность и совместимость. Завершить обновление всего интерфейса Neon, восемь улучшений P01–P06, P08 и [P09](RUST_MIGRATION_3.18.7_RU.md#p09), оба движка распознавания, музыкальное ядро, перенос, обслуживание и возврат к прежней версии. Объём определяют все 19 разделов действующего ТЗ, включая дополнение P09 от 17 декабря 2026 года с обязательным T43, и решения владельца. P07 и T31 сняты владельцем.

## Как продолжать

1. Сверять HEAD, последние результаты Actions, журнал и матрицу. Брать ближайший незавершённый функциональный блок, объединять небольшие задачи, параллельно вести независимые компоненты. Использовать уже проверенные части программы и общие прогоны Windows.
2. Исправлять обнаруженные ошибки в том же цикле. Проверять основной сценарий, отказы, прерывания, возврат и регрессии. Записывать в журнал коммит, стенд, команды или запуск, ожидаемый и фактический результат, дефекты и повторную проверку. Обновлять соответствующие строки матрицы.
3. Продолжать со следующего доступного блока. Если для отдельной проверки нужны оборудование, старый профиль или решение владельца, зафиксировать точное препятствие и выполнять остальные независимые задачи. Сохранять исходные критерии, отдельно отмечать синтетические стенды и пропуски.
4. При локальной работе использовать только диск D. Убирать проверенные временные файлы Pianino, сохраняя исходники, пользовательские данные, архивы восстановления и необходимые доказательства. Не публиковать в stable и не менять main без разрешения владельца.

## Что проверять до завершения

| Этапы | Результат для проверки |
|---|---|
| M0–M2 | Воспроизводимый эталон, соответствие команд, экранов, лицензий и зависимостей. Рискованные сценарии проверены, спорные решения согласованы. |
| M3–M4 | Все 65 активных композиций актуального плейлиста, сохранность 90 записей корзины и дополнительные образцы, сохранность исходников, редактирование и обратный экспорт, восстановление, звук, клавиатура, MIDI, Assist, история и аудиомодуль P09 с безопасным голосовым удержанием и синхронизацией. |
| M5–M6 | Все окна и состояния Neon, доступность, восемь улучшений, библиотека и каталоги, оба режима распознавания на исходных весах, качество отложенной выборки. |
| M7 | Чистая установка, настоящие профили 3.18.4–7, отказоустойчивый перенос, доверенная подпись, обновление A/B и проверенный откат без потери данных. |
| M8 | Единый кандидат, все действующие маршруты и прежние проверки, чистая Windows, физические устройства, смешанная нагрузка, восемь часов работы и русская документация. |

## Порядок итоговой проверки

Последнее уточнение владельца от 18 декабря 2026: «как будет доработано всё, я проведу ручные тесты». Ручную проверку готового кандидата в своей среде владелец выполняет после завершения программных доработок. Разработчик продолжает реализацию крупными блоками, автоматические проверки сборки, регрессии и необходимые короткие проверки; отсутствие игрового стенда не останавливает остальные программные направления. Промежуточные ручные проверки владельцу не назначать. Полноразмерную итоговую матрицу не запускать на каждом блоке. Синтетические стенды не заменяют физическую приёмку Windows, звука и игры. Отдельное разрешение владельца на финальную публикацию сохраняется.

## Условие закрытия

При постановке цели 40 маршрутов выполнены частично, T24 открыт. Дополнительно 17.12.2026 открыт T43 (46 сценариев P09); последующие программные блоки подтверждены в ограниченном стенде, полный T43 и физическая игровая приёмка не приняты. Точные статусы и доказательства ведутся в [матрице](rust/progress/ACCEPTANCE_RU.md). Считать цель достигнутой после подтверждения всех 18 пунктов раздела 19.2 на конкретном кандидате. Нужны 42 действующих маршрута T01–T30 и T32–T43, включая все T43.01–T43.46, результаты Rust по 65 прежним группам, отсутствие блокирующих дефектов и проверка владельцем. До публикации подготовить Full и Update, манифест, SHA-256, перечень зависимостей и лицензий, инструкции, журнал изменений и отчёт. После отдельного разрешения владельца проверить опубликованные файлы и возврат. Промежуточная Portable и результаты отдельных прогонов не закрывают цель.
