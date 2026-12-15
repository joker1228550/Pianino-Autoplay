"""Factorial replay of two observed distances, without retraining or re-running the model."""
import hashlib
import json
import math
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
PIN = json.loads((ROOT / "rust/progress/M1-13-Dettato-2382-choice.json").read_bytes())
OS = ("linux", "windows")


def require(value):
    if not value:
        raise ValueError("Invalid Grouper intervention data")


def distances(left, right):
    result = []
    for n, embeddings, probabilities in zip((8, 10), left, right, strict=True):
        require(len(embeddings) == len(probabilities) == n)
        pairs = []
        for (de, _, lam), (_, dp, other) in zip(embeddings, probabilities, strict=True):
            require(lam == other and all(map(math.isfinite, (de, dp, lam))))
            pairs.append(max(de + dp * lam, 0.0))
        result.append(math.fsum(pairs) / n)
    return result


def by_note(data):
    from grouper_choice import frozen, replay as reconstruct
    groups = PIN["component_review"]["groups"]
    order = [groups[k] for k in ("center", "a", "b")]
    ids = [54, 20, 166]
    for side in OS:
        states = []
        reconstruct(frozen(side), states=states)
        (live, chain, _), center, partner = states[PIN["choice_zero_based"]]
        require(chain[-1] == 54 and sorted(center) == order[0])
        require([sorted(live[k]) for k in ids] == order)
        require(sorted(partner) == order[1 if side == "linux" else 2])
    # Each neighbouring row contributes one pair per centre member. Swap
    # those two de values only. Every other entry and all probabilities
    # stay on the receiving side. This is not a new forward pass.
    rows = []
    for idx, members in enumerate(order[1:]):
        for col, member in enumerate(members):
            gaps = {}
            for key, donor in (("linux", "windows"), ("windows", "linux")):
                emb = [list(group) for group in data[key]]
                for i in range(len(order[0])):
                    at = i*len(members) + col
                    emb[idx][at] = data[donor][idx][at]
                a, b = distances(emb, data[key])
                gaps[key] = b-a
                require(abs(b-a) > 2e-7)
            rows.append(dict(row=member, **gaps))
    flips = [r for r in rows if r["linux"] < 0 or r["windows"] > 0]
    require(len(rows) == 9 and len(flips) == 1 and flips[0]["linux"] < 0 < flips[0]["windows"])
    print("NEIGHBOURS", json.dumps(rows, allow_nan=False))


def replay(data):
    grid = []
    for emb in OS:
        for prob in OS:
            d = distances(data[emb], data[prob])
            if emb == prob:
                require(max(abs(a-b) for a, b in zip(d, PIN[emb]["distances"], strict=True)) < 1e-7)
            gap = d[1] - d[0]
            require(abs(gap) > 2e-7)
            grid.append(dict(embedding=emb, probability=prob, d20=d[0], d166=d[1],
                             margin=gap, nearer_of_two=20 if gap > 0 else 166))
    expected = PIN["component_review"]["grid"]
    require(len(expected) == 4 and [r["nearer_of_two"] for r in grid] == [20, 20, 166, 166])
    for row, ref in zip(grid, expected, strict=True):
        require(row.keys() == ref.keys())
        for k, v in row.items():
            require(abs(v-ref[k]) < 1e-14 if isinstance(v, float) else v == ref[k])
    require(PIN["release_accepted"] is False and PIN["full_T18_accepted"] is False
            and PIN["numerical_root_proven"] is False)
    print("GRID", json.dumps(grid, allow_nan=False))
    by_note(data)


def run(directory):
    data = {}
    for key, runner in zip(OS, ("ubuntu-24.04", "windows-2022"), strict=True):
        blob = (directory / f"choice-{runner}-1/decisions.json").read_bytes()
        row = json.loads(blob)
        other = PIN[OS[1 - OS.index(key)]]
        expected = PIN[key]
        require(row["platform"] == key and row["commit"] == PIN["commit"]
                and row["host"] == expected["host"] and row["original"] == other["midi"]
                and row["midi"] == expected["midi"] and row["same_nonprogram"] is True
                and row["gm42"] == expected["gm42"] and row["distances"] == expected["distances"]
                and row["before"]["gm42"] == expected["gm42_before"]
                and row["after"]["gm42"] == expected["gm42_after"])
        data[key] = row
        require(hashlib.sha256(blob).hexdigest() == PIN["component_review"]["source_sha256"][key])
    for key, other in (("linux", "windows"), ("windows", "linux")):
        before = data[other]["before"]
        after = data[key]["after"]
        require(all(after[k] == before[k] for k in ("groups", "stages"))
                and after["windows"][0]["partition"] == before["windows"][0]["partition"])
    require(sorted(k for k, v in data["linux"]["inputs"].items()
                   if v != data["windows"]["inputs"][k]) == PIN["changed_model_inputs"])
    components = {k: r["components"] for k, r in data.items()}
    require(components == PIN["component_review"]["components"])
    replay(components)


if __name__ == "__main__":
    if len(sys.argv) == 1:
        replay(PIN["component_review"]["components"])
    else:
        run(Path(sys.argv[1]))
