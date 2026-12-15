"""Exhaustive local sensitivity at the original linkage comparison, offline."""
from itertools import combinations
import json
from pathlib import Path
import tempfile

from grouper_projection_review import ARCHIVE, OS, analyse, calculate, cast, read, require


def check_sources(paths):
    # A single bit change and a platform swap must both be rejected.
    with tempfile.TemporaryDirectory() as tmp:
        broken = Path(tmp) / "broken.json"
        for side, path in zip(OS, paths, strict=True):
            raw = bytearray(path.read_bytes())
            raw[len(raw)//2] ^= 1
            broken.write_bytes(raw)
            for bad in (broken, paths[1-OS.index(side)]):
                try:
                    read(bad, side)
                except ValueError:
                    continue
                raise ValueError("Accepted changed projection")


def main():
    paths = [ARCHIVE / (side + ".json") for side in OS]
    check_sources(paths)
    result = analyse(paths)
    require(not result["one_coordinate_flips"])
    packed = {}
    for k, path in zip(OS, paths, strict=True):
        data = read(path, k)[0]
        packed[k] = {tag: {row: [cast(x, "e") for x in values]
                           for row, values in data[tag].items()} for tag in ("embedding", "prob")}
    changed = [(row, tag, i) for row, tags in result["changed_half"].items()
               for tag, ids in tags.items() for i in ids]
    require(len(changed) == len(set(changed)) == 66)
    trials, both = 0, []
    directions = [0, 0]
    for pair in combinations(changed, 2):
        gaps = []
        for side, donor in (OS, OS[::-1]):
            local = packed[side]
            saved = []
            for row, tag, i in pair:
                dst = local[tag][row]
                saved.append((dst, i, dst[i]))
                dst[i] = packed[donor][tag][row][i]
            gaps.append(calculate(local))
            for dst, i, previous in saved:
                dst[i] = previous
        trials += 1
        directions[0] += gaps[0] < 0
        directions[1] += gaps[1] > 0
        if gaps[0] < 0 < gaps[1]:
            both.append(dict(coordinates=pair, margins=gaps))
    require(trials == 2145 and all(calculate(packed[k], k) == result["native_margin"][k] for k in OS))
    require(any(item["coordinates"] == (("41","embedding",3), ("41","embedding",29))
                for item in both))
    result["all_pairs"] = dict(trials=trials, changed=len(changed), flipped=directions,
                               bidirectional=both, single_flips=0)
    print("PAIR_REPLAY", json.dumps(result["all_pairs"], allow_nan=False))
    return result


if __name__ == "__main__":
    main()
