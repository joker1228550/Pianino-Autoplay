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
        print("ORIGINAL", key, hashlib.sha256(blob).hexdigest())
    for key, other in (("linux", "windows"), ("windows", "linux")):
        before = data[other]["before"]
        after = data[key]["after"]
        require(all(after[k] == before[k] for k in ("groups", "stages"))
                and after["windows"][0]["partition"] == before["windows"][0]["partition"])
    require(sorted(k for k, v in data["linux"]["inputs"].items()
                   if v != data["windows"]["inputs"][k]) == PIN["changed_model_inputs"])
    grid = []
    for emb in OS:
        for prob in OS:
            d = distances(data[emb]["components"], data[prob]["components"])
            if emb == prob:
                require(max(abs(a-b) for a, b in zip(d, PIN[emb]["distances"], strict=True)) < 1e-7)
            gap = d[1] - d[0]
            require(abs(gap) > 2e-7)
            grid.append(dict(embedding=emb, probability=prob, d20=d[0], d166=d[1],
                             margin=gap, nearer_of_two=20 if gap > 0 else 166))
    print("GRID", json.dumps(grid, allow_nan=False))
    print("SCORES", json.dumps({k: r["components"] for k, r in data.items()}, allow_nan=False))


if __name__ == "__main__":
    run(Path(sys.argv[1]))
