# C24 heap: первый фактический отказ standalone helper

[Run 52095387303](https://github.com/joker1228550/Pianino-Autoplay/actions/runs/52095387303)
на `77a6e8913c3aa2a30e638734eb7ba8986cc6d0e4`, attempt 1, завершился
**FAILURE**. Контроли, точная C22 authority, retained Portable inventory и
независимое чтение прежнего C22 resource FAIL прошли. Первый отказ произошёл
при компиляции standalone Rust helper, до его запуска, ETW и Studio probe.

Установленный Windows compiler — **rustc 1.100.1**, host
`x86_64-pc-windows-msvc`. Под `-Dwarnings` новый lint
`function-casts-as-integer` отклонил две строки `retained_allocation as usize`
и `released_allocation as usize` при получении runtime function extents.
Compiler непосредственно предлагает промежуточный `as *const ()`.

Исправлены только два преобразования функции в указатель и затем в `usize`.
Проверка `RtlLookupFunctionEntry`, allocating-function extents, trace options,
собственный PID, исходные C22 binaries, 50 циклов и ресурсные критерии прежние.
`-Dwarnings` сохранён; установленный compiler не подменяется старой версией.

README collector указывает фактическую отдельную branch
`implementation/autonomous-cycle-20261227-c24-heap`. Локальная копия workflow
синхронизирована с уже опубликованной branch; её bytes совпадают с workflow
точного `77a6e891` и не являются новым изменением фактической CI нагрузки.

## Сохранённое свидетельство

- `owned-heap-job.log.gz` — точный decoded log job 161083741379, включая
  исходный compiler error; gzip сохраняет CRLF и console escape sequences.
- `summary.zip` — точные **1137 bytes** artifact 17969818500,
  SHA-256 `0b8b57f2fb50d5002be0a0aec5eb7177b0d88637808cdd2bf996ab3445d805db`.
- `authority.json`, `retained-inputs.json`, `rustc-version.txt.gz` — исходные
  три файла из малого summary; большие raw artifacts не скачивались.
- `result.json` — окончательный run/job/step результат и metadata artifacts.
- `pins.json` — hashes сохранённых bytes, локального helper и native-check
  команды.

Исправленный helper прошёл локальную MSVC cross-compilation Rust 1.88.0
с `--emit=metadata -Dwarnings`. Независимый source review подтвердил,
что cast сохраняет адрес функции. Это не Windows исполнение helper и не
доказательство пригодности ETW. Нужен следующий native preflight на новом SHA;
исходный первый отказ и исходный C22 strict FAIL сохранены.
