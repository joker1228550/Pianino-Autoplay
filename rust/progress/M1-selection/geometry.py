"""Compile the actual layout and pointer functions with lightweight panel data."""
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
SRC = HERE.parents[1] / "crates/neon/src"


def part(name, first, stop):
    text = (SRC / name).read_text(encoding="utf-8")
    pos = text.index(first)
    return text[pos:text.index(stop, pos)]


def variants(source, kind):
    body = part("win/" + source + ".rs", "pub enum " + kind, "\n}\n")
    return "#[derive(Clone, Copy, Debug, PartialEq, Eq)]\n" + body + "\n}"


def controls(name, start, stop, source=None, action="Action"):
    actions = variants(source or name, action)
    methods = part("canvas/" + name + ".rs", start, stop)
    return f"mod {name} {{ use super::Layout; use {action}::*; " + actions + methods


def main():
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        generated = [
            part("canvas.rs", "pub struct Layout", "// Reserve space"),
            part("canvas.rs", "impl Layout {", "    pub fn rehearsal_hit") + "}",
            controls("music", "const TOP:", "fn tail("),
            "impl Layout {" + part("canvas/music.rs", "fn detail_buttons(", "impl Canvas"),
            (HERE / "music.rs").read_text(encoding="utf-8"),
            (HERE / "card.rs").read_text(encoding="utf-8"), "}",
            controls("resume", "const TOP:", "impl Canvas", "music/resume", "ResumeAction"),
            (HERE / "resume.rs").read_text(encoding="utf-8"), "}",
            controls("playlist", "const TOP:", "fn clock("),
            (HERE / "playlist.rs").read_text(encoding="utf-8"), "}",
            controls("sets", "const TOP:", "impl Canvas", "music/sets", "SetAction"),
            (HERE / "sets.rs").read_text(encoding="utf-8"), "}",
            controls("audit", "const TOP:", "impl Canvas", "music/transfer", "Command"),
            (HERE / "audit.rs").read_text(encoding="utf-8"), "}",
            controls("transfer", "const TOP:", "impl Canvas", "music/transfer", "Command"),
            variants("music/transfer", "Stage"),
            (HERE / "transfer.rs").read_text(encoding="utf-8"), "}",
            controls("versions", "const FIRST:", "impl Canvas"),
            "impl Panel {" + part("win/versions.rs", "    pub fn first(", "    fn notice(") + "}",
            (HERE / "versions.rs").read_text(encoding="utf-8"), "}",
            (HERE / "sizes.rs").read_text(encoding="utf-8"),
        ]
        (work / "geometry.rs").write_text("\n".join(generated), encoding="utf-8")
        subprocess.run(["rustc", "-O", "--edition", "2024", "-C", "overflow-checks=yes",
                        "geometry.rs"], cwd=work, check=True)
        subprocess.run([work / "geometry"], cwd=work, check=True)


if __name__ == "__main__":
    main()
