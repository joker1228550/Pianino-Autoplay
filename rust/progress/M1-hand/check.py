"""Exercise the editor, project file, legacy exporter and Majestic MIDI together."""
import codecs
import hashlib
import itertools
import json
from pathlib import Path
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parent.parent
ENCODINGS = {
    "utf8": (b"", "utf-8"),
    "bom": (codecs.BOM_UTF8, "utf-8"),
    "16le": (codecs.BOM_UTF16_LE, "utf-16-le"),
    "16be": (codecs.BOM_UTF16_BE, "utf-16-be"),
    "32le": (codecs.BOM_UTF32_LE, "utf-32-le"),
    "32be": (codecs.BOM_UTF32_BE, "utf-32-be"),
}
EXTRA = {"MajesticSustain": None, "Manual": "Сохранить 𝄞"}


def generate(root):
    seed = (RUST / "fixtures/t08-unmarked.autoplay").read_text(encoding="utf8").split("\n", 1)[1]
    cases = itertools.product(["3.1", "3.2"], range(6), ["velocity", "length", "timing", "manual"],
                              ["null", "escaped", "absent"], ENCODINGS)
    for version, i, kind, field, enc in cases:
        doc = json.loads(seed)
        doc["Format"] = version
        doc["Future"] = EXTRA
        note = doc["TimedNotes"][i]
        if kind == "velocity":
            note["Velocity"] = 82
        if kind == "length":
            note["DurationMs"] = 999.98
        if kind == "timing":
            note["StartMs"] += -0.02 if i else 0.02
        if field == "absent":
            del doc["MajesticSustain"]
        text = f"Version: {version}\r\n" + json.dumps(doc, ensure_ascii=False)
        if field == "escaped":
            text = text.replace("MajesticSustain", r"MajesticSusta\u0069n", 1)
        bom, encoding = ENCODINGS[enc]
        name = f"{version}_{i}_{kind}_{field}_{enc}.autoplay"
        (root / name).write_bytes(bom + text.encode(encoding))


def inspect(path):
    bom, encoding = ENCODINGS[path.stem.split("_")[-1]]
    raw = path.read_bytes()
    assert raw.startswith(bom)
    header, body = raw[len(bom):].decode(encoding).split("\n", 1)
    assert header.strip() == "Version: 3.2"
    doc = json.loads(body)
    assert doc["Future"] == EXTRA
    # The six note positions in this corpus are integral milliseconds.
    notes = doc["TimedNotes"]
    assert len(notes) == 6 and not doc["Mappings"]
    payload = bytearray(struct.pack("<i", len(notes)))
    for i, note in enumerate(notes):
        vals = [note[k] for k in ("StartMs", "DurationMs", "MidiNoteNumber", "Velocity", "Character")]
        assert vals == [1000*i, 1000, 60, 81, "t"]
        payload.extend(struct.pack("<ddiii", *vals[:4], ord(vals[4])))
    marker = doc["MajesticSustain"]
    assert marker["Version"] == 1 and marker["Spans"] == []
    assert marker["ProjectionSha256"].lower() == hashlib.sha256(payload).hexdigest()
    assert marker["MappingsSha256"].lower() == hashlib.sha256(bytes(4)).hexdigest()


def check():
    with tempfile.TemporaryDirectory() as scratch:
        work = Path(scratch)
        inputs = work / "matrix"
        inputs.mkdir()
        generate(inputs)
        out = work / "release"
        subprocess.run(["cargo", "build", "--manifest-path", RUST / "Cargo.toml",
                        "--target-dir", work, "--release", "--frozen",
                        "-p", "pianino-midi", "-p", "pianino-assist"], check=True)
        runner = work / "run"
        subprocess.run(["rustc", "--edition", "2024", "-D", "warnings", HERE / "matrix.rs",
                        "--extern", f"pianino_midi={out}/libpianino_midi.rlib",
                        "--extern", f"pianino_assist={out}/libpianino_assist.rlib",
                        "-L", f"dependency={out}/deps", "-o", runner], check=True)
        subprocess.run([runner], cwd=work, check=True)
        root, = work.glob("round-*")
        assert len(list(root.glob("*.pianino"))) == 864
        files = list(root.glob("*.autoplay"))
        assert len(files) == 432
        for path in files:
            inspect(path)
        print(f"Validated {len(files)} projections, encodings, unknown fields and digest pairs")


if __name__ == "__main__":
    check()
