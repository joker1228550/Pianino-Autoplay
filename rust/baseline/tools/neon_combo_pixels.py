"""Inspect the actual collapsed native MIDI dropdown, not a mock control."""
import json
import sys
from pathlib import Path
from browser_receipt import png_pixels, require


def read(path):
    width, height, rgb = png_pixels(path.read_bytes(), frame_size=(680, 490))
    points = [tuple(rgb[(y * width + x) * 3:(y * width + x) * 3 + 3])
              for y in range(249, 269) for x in range(638, 658)]
    # This region is the native arrow, not the label or another widget.
    # The original Windows face contains hundreds of near-white pixels.
    require(sum(min(p) >= 200 for p in points) == 0, "white native dropdown face")
    require(sum(p == (20, 22, 43) for p in points) > 120, "Neon surface missing")
    require(any(p[2] > 100 and p[0] >= 40 for p in points), "arrow missing")
    return dict(file=path.name, colors=len(set(points)), samples=len(points),
                light_face_pixels=sum(min(p) >= 200 for p in points))


if __name__ == "__main__":
    root = Path(sys.argv[1])
    rows = [read(root / name) for name in (
        "midi-import-settings-saved.png", "midi-import-settings-corrupt.png")]
    print(json.dumps(rows, sort_keys=True))
