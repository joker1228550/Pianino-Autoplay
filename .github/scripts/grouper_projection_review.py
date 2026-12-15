"""Independent ordered float32 arithmetic over the pinned 2382 comparison."""
import hashlib
import json
import math
from pathlib import Path
import struct
import sys

from grouper_components import PIN, require, OS

SOURCE = "bc91c037a3bfb9398646c9d3e6f59c4e129a36aa"
GROUPS = PIN["component_review"]["groups"]
CENTER, A, B = ([str(x) for x in GROUPS[g]] for g in ("center", "a", "b"))
FOCUS = ["41", *CENTER]
ALL = CENTER + A + B


def cast(value, code="f"):
    return struct.unpack("<" + code, struct.pack("<" + code, value))[0]


def unpack(values):
    require(values and all(type(n) is int and 0 <= n <= 0xffffffff for n in values))
    result = [struct.unpack("<f", struct.pack("<I", n))[0] for n in values]
    require(all(map(math.isfinite, result)))
    return result


def dot(a, b):
    result = 0.
    for x, y in zip(a, b, strict=True):
        result = cast(result + cast(x*y))
    return result


def read(source, side):
    raw = source.read_bytes()
    require(len(raw) <= 2 << 20)
    item = json.loads(raw)
    other = OS[1-OS.index(side)]
    require(item["commit"] == SOURCE and item["platform"] == side and
            item["case"] == PIN["case"] and item["midi"] == PIN[other]["midi"] and
            item["full_T18_accepted"] is item["release_accepted"] is False)
    data = item["data"]
    tags = ["notes", "taps", "features", "readers", "lane", "tapped", "normal",
            *(f"layer{i}" for i in range(len(data)-9)), "embedding", "prob"]
    require(10 <= len(data) <= 40 and set(data) == set(tags))
    for tag in tags:
        require(set(data[tag]) == set(ALL if tag in ("embedding", "prob") else FOCUS))
        for row, v in data[tag].items():
            if tag == "taps":
                require(len(bytes(v)) == 32)
            else:
                data[tag][row] = unpack(v)
    for row in FOCUS:
        require(len(data["notes"][row]) == 12)
    return data, hashlib.sha256(raw).hexdigest()


def calculate(table, check_side=None):
    prob = {}
    for row, vector in table["prob"].items():
        norm = max(cast(math.sqrt(dot(vector, vector))), cast(1e-9))
        prob[row] = [cast(x/norm) for x in vector]
    emb = table["embedding"]
    distances = []
    for index, group in enumerate((A, B)):
        pairs = []
        for i in CENTER:
            for j in group:
                de = cast(1.-dot(emb[i], emb[j]))
                dp = cast(1.-dot(prob[i], prob[j]))
                if check_side:
                    ref = PIN["component_review"]["components"][check_side][index][len(pairs)]
                    require([de, dp, 0.5] == list(map(cast, ref)))
                pairs.append(max(cast(de + cast(0.5*dp)), 0.))
        distances.append(math.fsum(pairs)/len(pairs))
    if check_side:
        require(max(abs(x-y) for x, y in zip(distances, PIN[check_side]["distances"],
                                             strict=True)) < 1e-14)
    return distances[1] - distances[0]


def analyse(paths):
    data, digests = {}, {}
    for side, path in zip(OS, paths, strict=True):
        data[side], digests[side] = read(path, side)
    left, right = data.values()
    require(left.keys() == right.keys())
    result = dict(commit=SOURCE, case=PIN["case"], source_sha256=digests,
                  full_T18_accepted=False, numerical_root_proven=False, release_accepted=False)
    result["rows"] = rows = {}
    for row in FOCUS:
        diffs = {}
        for tag in left:
            pairs = list(zip(left[tag][row], right[tag][row], strict=True))
            if tag == "notes":
                diffs[tag] = [i for i, (x,y) in enumerate(pairs) if x != y]
                require(all(i >= 4 for i in diffs[tag]))
            elif tag == "taps":
                diffs[tag] = any(x != y for x,y in pairs)
            else:
                diffs[tag] = [sum(x != y for x,y in pairs), max(abs(x-y) for x,y in pairs)]
        rows[row] = diffs
    raw = {k: {tag: data[k][tag] for tag in ("embedding","prob")} for k in OS}
    packed = {k: {tag: {i: [cast(x,"e") for x in v] for i,v in vec.items()}
                  for tag,vec in raw[k].items()} for k in OS}
    result["native_margin"] = native = {k: calculate(packed[k], k) for k in OS}
    require(native["linux"] > 0 > native["windows"])
    # The unrounded simulation is not an executable change or a full linkage.
    result["without_half_margin"] = {k: calculate(raw[k]) for k in OS}
    result["changed_half"] = {}
    result["one_coordinate_flips"] = flips = []
    for row in ALL:
        changed = result["changed_half"][row] = {}
        for tag in ("embedding", "prob"):
            ids = [i for i,(a,b) in enumerate(zip(packed["linux"][tag][row],
                    packed["windows"][tag][row], strict=True)) if a != b]
            changed[tag] = ids
            for i in ids:
                gaps = []
                for k, donor in (OS, OS[::-1]):
                    v = packed[k][tag][row]
                    old = v[i]
                    v[i] = packed[donor][tag][row][i]
                    gaps.append(calculate(packed[k]))
                    v[i] = old
                if gaps[0] < 0 or gaps[1] > 0:
                    flips.append(dict(row=int(row), tag=tag, index=i, margins=gaps,
                                      fp32=[raw[k][tag][row][i] for k in OS],
                                      fp16=[packed[k][tag][row][i] for k in OS]))
    require({k: calculate(packed[k], k) for k in OS} == native)
    return result


if __name__ == "__main__":
    result = analyse([Path(p) for p in sys.argv[1:]])
    text = json.dumps(result, allow_nan=False, separators=(",", ":"))
    Path("projection-review.json").write_text(text + "\n", encoding="utf-8")
    print("PROJECTION_REVIEW", text)
