# M1.19 · Проверка связей между нотами

[Программа](matrix.rs) проверяет [128 документов](../M1-sheets/catalog.csv) в восьми вариантах. Для каждой раскладки Virtual Piano и Studio проверены обе политики расчёта и оба режима темпа. В [CSV](matrix.csv) одна строка суммирует восемь проходов документа.

В 1 024 проходах сверены 1 736 520 исходных нот, 1 637 834 выходные атаки и 1 738 314 связей. Проверка строит обратную таблицу по спискам источников в черновике и сверяет с ней выбор атак, переходы между источниками одной атаки и обход 411 374 изменённых нот в обоих направлениях. Общая смена темпа сама по себе не меняет позицию в тиках. В этих документах программа добавила 1 734 повтора. Исключённых нот в выборке нет. Их проверяют отдельно [тесты T08](../../crates/neon/src/changes.rs).

В 13 расчётах на исходном темпе курсор открыл ноту, на которой модель зафиксировала перегрузку. В партиях № 090, 097 и 105 это произошло при обеих раскладках и политиках. В № 113 только при Virtual Piano с политикой Reliable. В поле `overloads` указаны раскладка, политика, режим темпа и после `@` индекс выходной атаки от нуля. Игра и физический ввод в проверке не участвовали.

## Повторить в Linux

Из каталога `rust` укажите путь к архиву Full 3.18.7. Нужны Rust 1.88 и Python 3. Команды сверяют SHA-256 архива и каждого исходного документа, затем сравнивают результат с сохранённым CSV побайтно.

~~~sh
set -eu
archive=/path/to/Pianino_Studio_3.18.7_Neon_Full_UNSIGNED.zip
cargo build --release --frozen -p pianino-midi -p pianino-assist -p pianino-preview
d=${CARGO_TARGET_DIR:-target}/release
rustc --edition 2024 --cfg test -A unused -O -C overflow-checks=yes progress/M1-changes/matrix.rs \
  --extern pianino_midi="$d/libpianino_midi.rlib" \
  --extern pianino_assist="$d/libpianino_assist.rlib" \
  --extern pianino_preview="$d/libpianino_preview.rlib" \
  -L dependency="$d/deps" -o "$d/check-changes"
python3 - "$archive" "$d/check-changes" <<'PY'
from pathlib import Path
from hashlib import sha256
import subprocess, sys, tempfile, zipfile

archive = Path(sys.argv[1])
assert sha256(archive.read_bytes()).hexdigest() == "3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5"
with zipfile.ZipFile(archive) as z, tempfile.TemporaryDirectory() as folder:
    names = sorted(p for p in z.namelist() if "/App/playlist/" in p)
    assert len(names) == 128
    for i, name in enumerate(names, 1):
        data = z.read(name)
        Path(folder, f"{i:03}-{sha256(data).hexdigest()}.txt").write_bytes(data)
    out = subprocess.check_output([sys.argv[2], folder])
    assert out == Path("progress/M1-changes/matrix.csv").read_bytes()
    print("OK, 128 × 8", sha256(out).hexdigest())
PY
~~~
