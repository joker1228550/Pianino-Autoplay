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
