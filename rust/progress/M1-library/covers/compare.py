"""Compare the two original screenshots at 96 DPI with the same three songs. Requires Pillow."""
from pathlib import Path
from PIL import Image, ImageChops

HERE = Path(__file__).resolve().parent


def rgb(name, old=False):
    name = ("before-" if old else "") + name
    with Image.open(HERE / (name + ".png")) as img:
        return img.convert("RGB")


def check(value, label):
    if not value:
        raise ValueError(label)


def pair(name, size):
    before, after = rgb(name, True), rgb(name)
    check(before.size == after.size == size, name)
    w, h = size
    diff = ImageChops.difference(before, after)
    # The temporary folder GUID on the path line is different on every run.
    path = (289, h - 124, w - 36, h - 100)
    diff.paste((0, 0, 0), path)
    for i in range(3):
        y = 150 + i * 40
        tile = (78, y + 1, 117, y + 36)
        title = (117, y, w // 2, y + 37)
        check(diff.crop(tile).getbbox(), f"{name}: missing tile {i}")
        check(diff.crop(title).getbbox(), f"{name}: missing title shift {i}")
        diff.paste((0, 0, 0), (78, y, w // 2, y + 37))
    check(not diff.getbbox(), f"{name}: outside artwork/title/path {diff.getbbox()}")
    print("PASS", name, size, "unchanged checkbox, row boundaries, filenames and controls")


def same_list(a, b, allow_first_tile):
    left, right = rgb(a), rgb(b)
    check(left.size == right.size == (880, 520), a)
    diff = ImageChops.difference(left, right)
    if allow_first_tile:
        diff = diff.crop((36, 150, 844, 267))
        box = diff.getbbox()
        check(box and 78 <= box[0] + 36 and box[2] + 36 <= 117 and box[3] <= 37, (b, box))
    else:
        check(not diff.getbbox(), (b, diff.getbbox()))
    print("PASS", a, b, "only first tile" if allow_first_tile else "identical")


if __name__ == "__main__":
    pair("library-import", (880, 520))
    pair("library-wide", (1280, 720))
    same_list("covers-manual", "covers-repeat", False)
    for name in ("covers-manual", "covers-replaced"):
        same_list("covers-before", name, True)
    same_list("covers-replaced", "covers-hidden", True)

    same_list("covers-hidden", "covers-auto-empty", False)
    same_list("covers-reopened", "covers-cancelled", False)
    # The imported copy has different filenames and keyboard focus. Compare
    # every tile, then all rows at the same location within the new profile.
    for y in (150, 190, 230):
        box = (78, y, 117, y + 37)
        diff = ImageChops.difference(rgb("covers-manual").crop(box), rgb("covers-import").crop(box))
        check(not diff.getbbox(), ("imported pixels", y))
    diff = ImageChops.difference(rgb("covers-import"), rgb("covers-archive-auto"))
    check(not diff.crop((35, 149, 845, 268)).getbbox(), "restored ZIP rows")
    print("PASS exported and reimported tiles, restored ZIP rows")
