"""Require the real 880x520 audio-picker CTA gradient outside its narrow focus core."""
import struct
import sys
import zlib
from pathlib import Path


def png_rgb(path):
    raw = path.read_bytes()
    assert raw[:8] == b"\x89PNG\r\n\x1a\n"
    pos, data = 8, bytearray()
    while pos < len(raw):
        size, kind = struct.unpack_from(">I4s", raw, pos)
        chunk = raw[pos + 8:pos + 8 + size]
        if kind == b"IHDR":
            w, h, depth, color, comp, filt, interlace = struct.unpack(">IIBBBBB", chunk)
            assert (w, h, depth, comp, filt, interlace) == (880, 520, 8, 0, 0, 0)
            assert color in (2, 6)
            stride = 3 if color == 2 else 4
        elif kind == b"IDAT":
            data.extend(chunk)
        pos += size + 12
    scan = zlib.decompress(data)
    assert len(scan) == h * (w * stride + 1)
    rows, prior = [], bytearray(w * stride)
    for y in range(h):
        offset = y * (w * stride + 1)
        kind = scan[offset]
        row = bytearray(scan[offset + 1:offset + 1 + w * stride])
        assert kind in range(5)
        for x in range(len(row)):
            a = row[x - stride] if x >= stride else 0
            b = prior[x]
            c = prior[x - stride] if x >= stride else 0
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            paeth = a if pa <= pb and pa <= pc else b if pb <= pc else c
            predictors = (0, a, b, (a + b) // 2, paeth)
            row[x] = (row[x] + predictors[kind]) & 255
        rows.append(row)
        prior = row
    return rows, stride


def main(path):
    rows, stride = png_rgb(path)
    for y in (485, 486, 489, 490):
        # The actual CTA center must retain its bright cyan gradient.
        # The previous opaque halo made all four rows nearly black.
        sample = rows[y][700 * stride:700 * stride + 3]
        assert sample[1] >= 180 and sample[2] >= 180, (y, list(sample))
    for y in (487, 488):
        sample = rows[y][700 * stride:700 * stride + 3]
        assert max(sample) < 40, (y, list(sample))
    print("NEON_FOCUS_ACTUAL_PIXELS_PASS")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
