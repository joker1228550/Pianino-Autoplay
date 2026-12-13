"""Exercise cover requests using the original 10,000-row index and Neon page geometry."""
from hashlib import sha256
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
SCALE = HERE.parent / "scale"
SELECTION = HERE.parents[1] / "M1-selection"


def geometry():
    source = runpy.run_path(str(SELECTION / "geometry.py"))
    part = source["part"]
    panel = (SELECTION / "music.rs").read_text(encoding="utf8")
    # Only the button/confirmation state is stubbed. Use the real collection::View.
    return "\n".join([
        part("canvas.rs", "pub struct Layout", "// Reserve space"),
        part("canvas.rs", "impl Layout {", "    pub fn rehearsal_hit") + "}",
        source["controls"]("music", "const TOP:", "fn tail("),
        "use crate::collection::View;",
        panel[panel.index("pub struct Panel"):panel.index("pub fn check(")],
        "include!(\"rows.rs\"); }",
        "fn main() { music::run() }",
    ])


def run(tmp):
    # Running the earlier scenario creates the index and builds the exact Neon modules.
    scale = runpy.run_path(str(SCALE / "check.py"))["run"](tmp)
    reference = json.loads((SCALE / "results.json").read_bytes())
    assert scale["index_sha256"] == reference["index_sha256"]
    shutil.copyfile(HERE / "rows.rs", tmp / "rows.rs")
    shutil.copyfile(HERE.parents[2] / "crates/neon/src/thumbnails.rs", tmp / "cache.rs")
    code = "#![allow(dead_code)]\nmod cache; mod library; mod collection;\n" + geometry()
    (tmp / "main.rs").write_text(code, encoding="utf8")
    subprocess.run(["rustc", "--edition=2024", "-O", "-C", "overflow-checks=yes",
                    "--extern", "pianino_midi=target/release/libpianino_midi.rlib", "main.rs"],
                   cwd=tmp, check=True)
    subprocess.run([tmp / "main"], cwd=tmp, check=True)
    index = (tmp / "index/music.pnlib").read_bytes()
    assert sha256(index).hexdigest() == reference["index_sha256"]
    print(f"PASS index_bytes={len(index)} sha256={reference['index_sha256']}")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Enable assertions")
    with tempfile.TemporaryDirectory(prefix="pn-rows-") as folder:
        run(Path(folder).resolve())
