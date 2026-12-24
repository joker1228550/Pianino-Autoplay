# Рабочий цикл · UIA dispatch, T18 content/cluster, T34 API boundary · 24.12.2026

## 1. Завершение предыдущего combined M0

`369afaf9b8dd11cf6f7c27ef731816c75ac3f9dd`: все 15 push workflows SUCCESS, [Rust](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550229208) и [M0 verify](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51550229193) завершены. M0 dependent closure jobs — SKIPPED, не pass. Actual Windows 302 client + 13 HUD images, 161 clean exits, 128 stock imports, manual feedback. Скачан artifact 17754951863: 83658335 bytes, SHA-256 `a0e76ad515537749ec37cf18dc0fb56b4370796d7c1a666ceaebc337d8298097`. Outer CRC 2324 entries; exact inner Portable 30215615 bytes SHA-256 `bdf4f06714495dd097fb490d05998844847c7180fb857c31e51f2fa4497e424f`, 15 entries CRC, 14 SHA256SUMS, four binary hashes vs build.json, five selected native/stock/manual receipts. Это проверка архива и выбранных receipts, не независимое воспроизведение всех маршрутов. Новый product commit имеет отдельную упаковку и проверки.

## 2. Исправление исходников UIA

Early native message handler (appearance and guards) мог завершиться до accessibility::route, при этом post-dispatch capture использовал старый CapturePolicy.kind. Transient paint/hover мог скрыть актуальное изменение после клавиатуры/мыши. Ordinary kind мог вызвать лишнее обновление. Native catalog transfer и legacy timing dialog напрямую меняли состояние. Исправление: классифицировать фактическое сообщение на post-dispatch, явно initial capture и capture_after_mutation, сохранить generation checks, event semantics и старые лимиты. Добавлен regression early_consumed_native_input_uses_its_own_capture_kind. Первичная compilation/format ошибка исправлена: оставшиеся direct callers, затем точный rustfmt. [Dual OS](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555029600) 2/2 SUCCESS; [native focused](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555029587) SUCCESS: exact WAV 114660 stereo frames /44100, 26 UIA actions/48 commands, scoped MIDI 30 observations/126 commands, no physical sound/MIDI claim. Интегрировано пять source files, два workflows и журнал; `f3cfa2c2db34ee0cc010cbd790b47a9e9e15c927` tree `75af7743de2933fbf9a7737c516df6be8ab67dff` точно равен проверенному `f903db74f6a040ab07362de4822dc33c8120930a`. Current combined 15/19 success; остальные по реестру, не считать их pass. Причина T34 handle роста не доказана.

## 3. T18: отдельные оптимизации и реальные A/B

Кандидат `01a544bc602213203d169cd6634d4ce9809bdbdc`: content attention независимые полные строки параллельно с ограничением CPU, порядок FP внутри строки неизменен; one-sided connected component overlap — exact first maximum в старом порядке вместо общей матрицы. Общий алгоритм и defaults не изменены, включение только opt-in. [Core](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51554180935) 221 tests PASS/OS, 0 failed, 27 ignored; paired benchmarks exact, Clippy. Измерения компонентные, не end-to-end:

| Компонент | Windows, ms | Linux, ms |
|---|---:|---:|
| Content 1250 rows, 4 workers | 405.5443→151.2913 | 332.4420→123.5947 |
| Overlap 4096 edges, 10 repetitions | 32.7070→14.2078 | 22.7419→8.8148 |

[Original weights](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555244622) `b91731061bf8b922dd56660823258139a139d0ac`: gate SUCCESS, both OS actual comparison FAIL only at required coverage `No one-sided overlap exercised`. Не менять gate. Скачаны Windows artifact 17756186213 SHA-256 `228f28c06285483218f7d77644f912ce043708873b459bda6a197ab37af307f6` и Linux artifact 17755083505 SHA-256 `f142654d11f8653d96e262daf678903fac79d7e1fc89d20373492655b8547e6f`, оба CRC clean. Четыре сохранённые MIDI пары побайтово равны, SHA-256 совпадают; receipt/windows/segments/stitch exact. 7 actual content calls per arm/case, candidate 4 workers, shortcuts=0. Final aggregate check.json отсутствует из-за fail. Из сохранённых arm receipts:

| OS / track | Notes | Reference → candidate wall, s | CPU, s | Peak bytes |
|---|---:|---:|---:|---:|
| linux 1759 | 124 | 113.915→113.926 | 422.638→423.188 | 393904128→393945088 |
| linux 2628 | 177 | 114.032→113.989 | 422.998→423.835 | 397021184→397135872 |
| windows 1759 | 124 | 107.377→107.052 | 400.156→401.625 | 367841280→367296512 |
| windows 2628 | 177 | 107.989→107.321 | 403.453→402.656 | 370434048→370302976 |

Решение: реальный content exact на этих excerpts, но значимый общий выигрыш не доказан; shortcut в модели не проверен. Оба кандидата остаются изолированными, production default не меняется. Не повторять те же inference. Старые 1800s durable 5/5, MusicNet 26/30 strict, Jupiter остаются отдельными условиями, weights/thresholds прежние.

## 4. T34: измерение границ API без двойного учёта

CI-only outer calls ReturnRaw, Host, Disconnect, Listening, Structure, Automation, Property, WindowMap. Before/after process-wide GetProcessHandleCount; nested counted separately; никакие kernel object identities/stack ownership не выводятся. Первый [51554785793](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51554785793) actual 200 cycles, reader FAIL: отдельные messages читали разновременные counters (27 conservation violations each full UIA arm). Скачан artifact 17755069578 SHA-256 `2232c96ee7720b729fda58fe3896a77a62370135e0d975a86c1ccd0e60a37590`, CRC clean. Исправлено atomic freeze snapshot via metric 2000, последующие метрики читают immutable snapshot, refuse snapshot during outer call; regression covers nested attribution. После исправления rustfmt — `de469adbc7dbf13d0265c751e5c9500f01a3a1c2`, [51555728920](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51555728920) 2/2 diagnostic SUCCESS; actual four 50-cycle arms. Artifact 17756725038 SHA-256 `78e16d6bc48497d8880d90b3f197af79715974b7ea9c7a85ee6967cf28b9399b`, independently downloaded and CRC checked, all 96 snapshots conservation and monotonicity. Native 241→241/235→235 handles; full UIA 256→260/256→258, Event +4/+2, 1653/1653 disconnect+dropped, 0 failed. In both full UIA arms ReturnRaw observed startup +37, no later increments; window_map +1 first close only. Disconnect outer calls 1653 each: total added 12/10, removed 0/1, before first measured cycle added 9/9, later +3/+1 and 0/-1. No measured outer deltas in host/listening/structure/automation/property. These are process-wide samples, potentially include concurrent infrastructure; neither allocation type nor ownership nor causal origin proven. Original strict resource screens remain FAIL, no provider contract changes, no admission of diagnostic code.

## 5. Gates

Existing 21000s run 51529635541 left running, no restart. Current exact f3cfa2c2 combined status 15/19 success at checkpoint. 9 stages /42 active routes /46 P09 /65 historical groups /20 final conditions remain not finally accepted. Actual private/owner/physical inputs still required. No production signature or publishing; main/stable untouched.
