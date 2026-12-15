# Dettato · реальный диагностический URMP sample, параллельно MusicNet

15.12.2026 · кандидат от `90047a77`. Этап T18 открыт.

## Источник и ограничение

MusicNet [официальный Zenodo](https://zenodo.org/records/5120004) распространяет точные PCM WAV и CSV единым архивом 11.1 GB. Проверка доступных публичных зеркал не установила неизменяемую пофайловую пару с исходным 44.1 kHz clock; зеркало MusicNet-EM/16k не подменяет её. Сетевой запрос из рабочей Linux-среды не прошёл DNS. Вместо многогигабайтной загрузки добавлена отдельная параллельная диагностическая дорожка: [авторы URMP](https://labsites.rochester.edu/air/projects/URMP.html) публикуют небольшой отдельный sample ZIP `https://labsites.rochester.edu/air/datasets/URMP_sample.zip`. Это записи реальных музыкантов, но датасет пересекается с раскрытыми обучающими данными Dettato. Не объявлять holdout, независимый MusicNet или приёмку T18.

## Реализация

- Явный stage --download или caller-supplied --archive. Только HTTPS на официальном хосте при загрузке; без сетевого запроса по умолчанию. До 512 MiB на ZIP; до 10 000 записей каталога; не извлекать видео, stems, MIDI или произвольные пути. Отказ от неоднозначного/неполного набора, дублированных путей, traversal, symlink/encrypted выбранных файлов и превышений. Проверка размера/CRC штатным ZIP reader, SHA-256 архива и выбранных членов; штатный import_urmp и stage_corpus повторно проверяют PCM, часы, разметку, GM и хэши. Источник не имеет отдельно опубликованного проверенного hash, архивный hash является receipt, не доказательством аутентичности.
- После успешного staging — восемь исходных закреплённых файлов модели через существующие pinned_files/fetch_file/verify_models. Exact graph gate и тот же pinned upstream commit, CPU inference native + upstream с неизменёнными оценками GM, partitions, pitch, onset/offset. Нет подгонки тембра, изменения порогов, переобучения или продвижения classifier candidate.
- Новый Linux-only real-source run; восемь generated ZIP tests добавлены в существующую общую Linux/Windows матрицу, без отдельного Windows workflow. Оригинальные записи, аудио, MIDI и модельные веса не входят в артефакт; сохраняются только указанные diagnostic receipts. Скачивание оригинального ZIP не подтверждено на момент staging, CI должен проверить фактическую доступность. Если source gate не прошёл, не скачивать веса и не запускать inference.

## QA

На предыдущем exact `1d52652` в [49489293986](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49489293986) Linux unit/integration/Release/Clippy и format завершились SUCCESS; Windows MusicNet step и Debug/endpoint SUCCESS, Windows Release/Clippy ещё выполнялись при последнем чтении. Новые 8 ZIP tests не запускались в текущей среде, ожидают exact CI. Предыдущее original-weight GM failure сохранено без ослабления gate.

Следующий шаг: прочитать результат источника и обоих OS jobs; при реальном inference сохранить конкретные per-program и partition metrics, отдельно от synthetic и MusicNet. При отказе получения источника зафиксировать фактическую ошибку, не заменять real evidence сгенерированным. Main/stable/release untouched.

## Немедленная коррекция источника

Exact `f8dcd0e`: [real source 49490160589/job/152354599352](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490160589/job/152354599352) — 8/8 generated ZIP tests PASS, но официальный опубликованный sample URL реально вернул HTTP 404. Weight/graph/inference шаги корректно пропущены. Не утверждать, что записи получены. Предыдущая объединённая матрица [49489293986](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49489293986) теперь полностью SUCCESS на Linux и Windows, format, Release и Clippy; логи обоих подтверждают 20/20 новых Python tests. Exact `f8dcd0e` в [49490160835](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490160835) format/offline PASS и новый combined Python step SUCCESS на обеих ОС, полная Rust матрица ещё шла.

Вместо сломанного URL выбран **явный** альтернативный third-party mirror [Eredis02/URMP](https://huggingface.co/datasets/Eredis02/URMP/tree/6ee250182da43717feb9f8c053ef7ff2cd71cb9c/01_Jupiter_vn_vc), revision `6ee250182da43717feb9f8c053ef7ff2cd71cb9c`. Доступны три необходимые файла: Jupiter (скрипка/виолончель), WAV ~9.02 MB и две Notes аннотации. Для WAV опубликован SHA-256 `7c996b978c75c8761ea51e45be897cecc45619a1c2832653c9aa7db0720ae59b` ([pointer details](https://huggingface.co/datasets/Eredis02/URMP/blob/6ee250182da43717feb9f8c053ef7ff2cd71cb9c/01_Jupiter_vn_vc/AuMix_01_Jupiter_vn_vc.wav)); annotations pinned by revision, полученные bytes SHA-256 в receipt. Не считать зеркало подтверждённым побайтовым оригиналом архива авторов. Добавлен --mirror и явный выбор в diagnostic workflow: bounded HTTPS redirects, SHA pin WAV, local hashes, тот же import_urmp и original-weight gate. Нет подмены MusicNet, изменения threshold или скрытого fallback. Три новых offline tests (mirror allowlist, staging provenance, exact pin/size rejection). Новый exact CI pending.

## QA readback · exact c7c2e87

[Real-source run 49490474099/job 152355649115](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490474099/job/152355649115): checkout, all 11 offline source tests, and **Acquire the explicitly pinned three-file URMP mirror** SUCCESS. По статусу обязательного шага три файла фактически получены, опубликованный WAV SHA проверен, штатный importer/stager подтвердил геометрию PCM и Notes аннотацию; это больше не generated fixture. Обе Notes привязаны к pinned revision, не к independently published SHA. Raw logs and diagnostic artifact for the running job not yet read; sample receipt, note counts, native/upstream inference and final gate remain pending. Exact model acquisition/release build in progress at observation. [Combined OS run 49490474056](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490474056) Ubuntu Python step SUCCESS, Windows still running at observation. Do not equate source staging with recognition quality or official archive equivalence.

Первый 404 и его исправление сохранены в истории; реальный материал не загружается в репозиторий. Следующая точка readback: оригинальные graph weights, real-recorded native/upstream pitch and strict GM/partition evidence, затем только подтверждённые classifier hypotheses. Не закрывать MusicNet/holdout/T18.

## Первое завершённое распознавание реального материала · readback c7c2e87

[49490474099/job 152355649115](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49490474099/job/152355649115), original logs checked. Jupiter, violin (GM40) + cello (GM42), 62.662583 s, 48 kHz, 146 размеченных нот (92/54). Staged PCM SHA256 `9601d025768ef1e41c0eecc7492c82b93d276febe9f40f6270061ba1fad8c962`; native MIDI SHA256 `13c8d2f02c452be5fa7f08a79aaf8b7c6d8829fb118223ea0b37205bf92cdd0a`. Actual upstream and native processes exit 0, complete measurement; workflow FAILURE on unchanged strict diagnostic gate. Artifact 16857470268, Actions upload SHA256 `a919af76d74bfb48bdae31a517903fdc6d660aea56170e247418b2cf4286a311`, archive bytes not independently downloaded. Not independent holdout; URMP disclosed dataset overlap.

| Metric | Native | Original Dettato |
| --- | ---: | ---: |
| Published notes | 143 | 145 |
| Truth matched pitch/onset | 132/146 | 132/146 |
| Truth pitch/onset F1 | .913495 | .907216 |
| Truth pitch/offset F1 | .871972 | .879725 |
| Strict truth GM F1 | .588235 | .886598 |
| Violin truth GM F1 | .723404 | .916201 |
| Cello truth GM F1 | 0 | .839286 |
| Wall seconds | 807.859 | 328.956 |
| Peak RSS KiB | 529296 | 2111688 |

Native vs full upstream: pitch F1 .993056, offset F1 .979167, GM F1 .597222; original threshold GM >=.90 not met. Native produced all 143 notes as violin, including 47 pitch-matched cello notes; upstream produced 87 violin / 58 cello. Both labels supported. Unique partition coverage 132/146 (not complete); native 3995 wrongly merged pairs, upstream 141 merged / 246 split pairs. Existing linked-local posterior candidate changed zero notes, so it did not repair the error.

Four native contexts: rows 40/64/65/43; chain groups 3/3/3/2; global groups 2/2/3/2; **refine groups 1/1/1/1**, absorb and naming 1/1/1/1. The first observed collapse is refinement, not final label selection; min_notes=30 in all contexts. Note posterior cello mass .389/.414/.377/.367 before head blend on already collapsed tracks; no proof that changing classifier weights fixes it. Scope discrepancy remains plausible because native uses short context ownership while upstream baseline processes the whole piece. This establishes a specific testable defect, not a confirmed internal causal mechanism.

Performance: native transcriber intervals sum 766.592s (94.9% of process wall), inclusive lane_post_depthwise 418.531s, 925 calls. Inclusive layer timings overlap; do not sum them as exclusive CPU. This recording confirms the previous lane bottleneck, not a whole-process gain from Repairer indexing.

## Controlled next experiment · min-notes only + matched upstream scope

Reuse existing PARTITION_PROBE=1 (min_notes=1 only, global merge unchanged), explicit instrument-study path, same pinned weights, native baseline, full upstream and upstream exact native context geometry. Compare on the same runner/kernel, preserve transcriber, repair, source-clock and drum invariants. Existing strict full GM/partition and same-context router parity gates retained. No blanket global bypass, no production default change and no threshold tuning on this one recording. All four results are measured independently; timeout 90 min workflow / 1800 s per process. Previous real run not repeated merely to reproduce it: this is a new isolated hypothesis and scope control.

New dettato_partition_report.py validates exact baseline/probe MIDI SHA and both upstream source/clock receipts, compares GM grouping on the identical four-way mutually unique onset cohort. Report coverage, pair denominators and normalized merge/split errors, corrected/regressed/other transitions and per-GM counts, separate full strict source scores and musical identity (attacks/releases/pitch/velocity/drums). No score improvement may be inferred from dropping or excluding notes. Partial/ambiguous cohort is diagnostic only. Tool emits failure receipt for missing measurement; no acceptance or promotion. Reports generated even if the original diagnostic gate rejects measured results; failure still visible in Actions. Nine offline unit tests include 200 seeded unique-matching and pair-count oracles. Combined into existing Windows/Linux matrix. New CI and actual correction of cello separation still pending.

Next: read exact run and fixed-cohort data; if min-only restores cello without changing musical events, evaluate a bounded production policy on independent sources and synthetic negative controls; if both context variants collapse, address context scope before naming. MusicNet, T18 and release OPEN.

## Exact ac4d4295 · initial QA readback

[Combined development 49494880330](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49494880330): existing offline evaluator/corpus/queue step SUCCESS, rustfmt verification SUCCESS, combined Python test step SUCCESS on [Ubuntu 152370269403](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49494880330/job/152370269403) and [Windows 152370268814](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49494880330/job/152370268814). This covers 31 existing + 9 new diagnostic tests in the command; complete job logs and full new Rust matrix still pending at observation.

[Controlled real URMP 49494880261/job 152370267877](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/49494880261/job/152370267877): combined offline source/partition tests and real pinned source acquisition SUCCESS; model/build step running. Four-way inference and report not yet measured. No production changes to musical labels, no acceptance of cello fix or T18.


## Shared prediction replay
See [dedicated journal](M1-13-Dettato-shared-replay.md). No inference result yet; previous exact OS matrix SUCCESS, independent scope run still active at read.
