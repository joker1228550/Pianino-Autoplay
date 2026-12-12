# M1.21 · Проверка групповых правок в ядре

12 декабря 2026 · [Состояние проекта](../../../RUST_PROGRESS_RU.md) · [Проверка](selection.rs) · [Результаты](selection.csv) · [Код редактора](../../crates/midi/src/editor.rs)

Проверено поведение Project::set до подключения произвольного выделения в окне Windows. Доступное в M1.20 редактирование унисона сохраняется. Итоговая [проверка окна Windows](../M1-21.md) выполнена отдельно.

## Проверка на 128 партиях

В наборе 217 065 нот. Для каждого документа программа трижды строит новый проект. Сначала меняет силу нажатия одной ноты, затем сдвигает выбранные ноты вперёд примерно на десятую часть длительности. Группа фиксируется по исходным идентификаторам. После изменения порядка событий каждая нота сверяется с тем же идентификатором. Отдельно проверяются невыбранные ноты.

| Выделение | Партий | Выбрано нот | Изменили место в списке, включая соседей |
|---|---:|---:|---:|
| По времени от начала ноты на четверти списка до начала ноты на трёх четвертях, правая граница исключена | 128 | 108 547 | 62 259 |
| Каждая третья нота, начиная со второй | 128 | 72 355 | 216 890 |
| Вся партия | 128 | 217 065 | 0 |

В 384 проходах один Undo вернул состояние до сдвига, включая предыдущую правку силы нажатия. Redo восстановил сдвиг. Обратный порядок выделения дал побайтно идентичный проект. После сохранения и открытия сверены правки, все ноты и исходные байты. После сброса и экспорта оригинал совпал с исходным документом во всех 384 случаях. История отмены существует только в текущем сеансе.

Отдельно проверены 1 152 отклонённые операции. В конце выделения подставлялись недопустимая сила нажатия, повторный идентификатор или несуществующее событие. Ни в одном случае не изменились ноты, список правок или номер редакции. Сводки для библиотек debug и release совпали на Linux x64 с Rust 1.88.

## Повторить из каталога rust

Нужны Python 3 и полный архив 3.18.7 с указанной контрольной суммой. Программа извлекает документы и создаёт тестовые проекты только во временной папке. Для debug соберите библиотеку без --release и замените release на debug в пути target.

~~~bash
set -eu
archive=/path/to/Pianino_Studio_3.18.7_Neon_Full_UNSIGNED.zip
cargo build --release --frozen -p pianino-midi
target=${CARGO_TARGET_DIR:-target}/release
bin=$(mktemp -d)
rustc --edition 2024 -O -C overflow-checks=yes progress/M1-range/selection.rs --extern pianino_midi="$target/libpianino_midi.rlib" -L dependency="$target/deps" -o "$bin/check"
python3 - "$bin/check" "$archive" <<'PY'
import zipfile,subprocess,sys,tempfile,hashlib
from pathlib import Path
archive=Path(sys.argv[2])
assert hashlib.sha256(archive.read_bytes()).hexdigest()=='3c532b2b9b9389c502b44921d883938f0dd7cabeb89c25cf06d22156179000a5'
with zipfile.ZipFile(archive) as z, tempfile.TemporaryDirectory() as folder:
 names=sorted(f for f in z.namelist() if '/App/playlist/' in f)
 assert len(names)==128
 for i,name in enumerate(names,1):
  Path(folder,f'{i:03}.txt').write_bytes(z.read(name))
 out=subprocess.check_output([sys.argv[1],folder])
 assert out==Path('progress/M1-range/selection.csv').read_bytes()
 print('128 × 3 OK',hashlib.sha256(out).hexdigest())
PY
~~~
