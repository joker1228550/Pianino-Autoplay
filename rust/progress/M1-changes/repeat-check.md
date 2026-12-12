# Сверка подсказок об автоматических повторах

[Проверка](compare.rs) проходит 128 документов по порядку [каталога](../M1-sheets/catalog.csv) с проверкой SHA-256. Для каждой партии она перебирает две раскладки, две политики расчёта и два варианта разрешения замедления. На Linux x64 с Rust 1.88 получено 1 024 результата. По сравнению с M1.18 все отчёты, ноты, ссылки на источники, признаки автоповторов и SHA-256 доступных MIDI совпали.

| Раскладка | Расчёт | Исходный темп подходит | С разрешением замедлить |
|---|---|---:|---:|
| Virtual Piano | Сохранение темпа | 125 | 128 |
| Virtual Piano | Надёжный ввод | 124 | 128 |
| Studio | Сохранение темпа | 125 | 128 |
| Studio | Надёжный ввод | 125 | 128 |

В 1 011 случаях игровой MIDI доступен, в 13 случаях исходный темп не прошёл проверку и замедление было запрещено. Проверены [1 637 834 подсказки](reasons.txt) по всем выходным нотам, включая 1 734 добавленных нажатия. Варианты одной партии считаются отдельно. Физическая передача клавиш в игру в эту проверку не входит.

## Как повторить

Запускать из каталога rust. NOTES указывает на папку с 128 файлами, пронумерованными по каталогу с ведущими нулями и расширением txt. SRC указывает на путь к compare.rs в этой папке проекта. Для сравнения с M1.18 используйте прежний код с compare.rs на том же уровне вложенности. Уберите флаг `--cfg current` и последнюю команду cmp, так как в M1.18 подсказок ещё нет. В обоих случаях SHA-256 журнала должен быть `4c81996c6432311554f9e410217dc7e308c19321febdd97101afba3c30375a14`.

```bash
set -eu
out=$(mktemp -d)
target=${CARGO_TARGET_DIR:-target}/release
cargo build --release --frozen -p pianino-midi -p pianino-assist -p pianino-preview
rustc --edition 2024 -O --cfg test --cfg current -A unused "$SRC" \
    --extern pianino_midi="$target/libpianino_midi.rlib" \
    --extern pianino_preview="$target/libpianino_preview.rlib" \
    --extern pianino_assist="$target/libpianino_assist.rlib" \
    -L dependency="$target/deps" -o "$out/check"
"$out/check" "$NOTES"/*.txt > "$out/results.log" 2> "$out/reasons.txt"
sha256sum "$out/results.log"
cmp "$out/reasons.txt" "$(dirname "$SRC")/reasons.txt"
```
