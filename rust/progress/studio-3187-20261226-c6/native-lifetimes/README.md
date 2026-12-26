# C6 · фактические native lifetime tests на Windows

[Run 51953762126](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/51953762126), job `160631266073`, artifact `17914476562`.
Точный исходник `8602965f45cd23f31a875b834364da2b1e20de17`, tree `ce4d1b8271827adbda984b68e6dcd03fd1892a04`.

Все **10 отдельных тестовых процессов** завершились с exit0, ровно одним нужным выполненным тестом, 1 passed / 0 failed / 0 ignored. Восемь ignored cases были явно запущены через --ignored. Timeout не зафиксирован. Намеренная паника worker в десятом case обработана тестом; он завершился успешно.

[Читаемое представление receipt с LF](readback.json), [неизменённые исходные байты receipt в gzip](readback.raw.json.gz), [независимая сверка](independent-review.json), [сохранённые файлы и SHA](manifest.json), [GitHub steps](job-steps.json). Сохранены все исходные case logs, Cargo JSONL/stderr и log job в gzip. PE-файлы остались в первоначальном GitHub artifact; их фактические размеры, hashes и AMD64/PE32+ проверены независимо.

ZIP: 14 365 478 байт; SHA-256 `3941a11aad5177caa90b096eb79218ac33c9e60f20b17d466016be39c44f896c`. Все 17 extracted files совпали с ZIP. Все 1109 исходных records, 13 938 018 байт, сверены с Git blobs указанного commit. Две сборки завершились успешно в новом отдельном target и дали единственные ожидаемые PE artifacts.

Эта проверка относится к закрытию окон, сохранению ресурсов, завершению принадлежащих приложению workers/processes и поздним ошибкам. Она не подтверждает обычный UI job, физический ввод/звук/игру, T34 целиком или полную приёмку ТЗ. В том же run обычный UI job завершился FAILURE; его исходные данные сохранены отдельно в ../native-ui-before/.

Исходный Windows receipt использует CRLF. Файл readback.raw.json.gz сохраняет эти байты в точности; readback.json отличается только нормализацией CRLF→LF для Git. Оба представления имеют отдельные размеры и SHA в manifest.
