"""Create a separate 10,000-row index and distinct MIDI files for the Windows window test."""
import hashlib
from pathlib import Path
import struct
import sys
import zlib


def png(n):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rgb = bytes((n & 255, n >> 8, 160))
    data = (b"\0" + rgb * 16) * 16
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 16, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(data)) + chunk(b"IEND", b""))


def generate(root):
    root = root.resolve(strict=True)
    library = root / "Index"
    source = root / "Music"
    library.mkdir()
    source.mkdir()
    covers = library / "pn-covers"
    covers.mkdir()
    index = bytearray(b"PNMUSIC1" + struct.pack("<QII", 10001, 10000, 0))
    for n in range(1, 10001):
        title = f"Партия {n:05d}"
        path = source / (title + ".mid")
        tag = str(n).encode("ascii")
        events = b"\0\xff\x03" + bytes([len(tag)]) + tag + b"\0\x90\x3c\x64\x83\x60\x80\x3c\0\0\xff\x2f\0"
        midi = b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480) + b"MTrk" + struct.pack(">I", len(events)) + events
        path.write_bytes(midi)
        digest = hashlib.sha256(midi).digest()
        index.extend(struct.pack("<QB", n, int(n % 5 == 0)) + digest)
        for text in (title, str(path)):
            data = text.encode("utf-8")
            index.extend(struct.pack("<I", len(data)) + data)
        if n <= 132 or n >= 9990:
            record = b"PNCOVER1" + struct.pack("<Q", n) + digest + b"\x01" + png(n)
            (covers / f"{n}-{digest.hex()}.pncover").write_bytes(record + hashlib.sha256(record).digest())
    (library / "music.pnlib").write_bytes(index + hashlib.sha256(index).digest())


if __name__ == "__main__":
    generate(Path(sys.argv[1]))
