"""Verify the saved 2382 sensitivity study without models or access to Actions."""
from copy import deepcopy
import json
from pathlib import Path
import struct

from grouper_projection_pairs import main as replay
from grouper_projection_review import ARCHIVE, OS, PIN, require

REPORT = ARCHIVE.parent / "M1-13-Dettato-2382-projection.json"
PROBE = "8f0ae71eda91b2177cfe2ed14ae35971f2fd5d1f"
HOSTS = {
    "linux": "07c689ca6eeca502e83256ba92dded759d9b50204ade8ab783b68e27a1c53832",
    "windows": "17b712cdfbd12085c69708daab02896d80ddfa37e03c715e7ea3ed79899e9757"
}
ARTIFACTS = [
    {
        "name": "swap-ubuntu-24.04-1",
        "id": 16928283737,
        "digest": "sha256:a24224881789778472bcef799d3d5e7364bed0587ba7fc6cebb65159981b3684"
    },
    {
        "name": "swap-windows-2022-1",
        "id": 16927938353,
        "digest": "sha256:6a6e896b129afef771c0e3d82963b02e53e354923f7282d7ac2bc90d65343b45"
    }
]
RUNS = {
    "measure": 49640208718,
    "independent": 49641762114,
    "subsets": 49641992809,
    "pairs": 49642196115,
    "exchange": 49642608269
}


def verify(study, actual):
    require(study["runs"] == RUNS and study["exchange_inputs"] == ARTIFACTS)
    saved = {k: v for k,v in study.items() if k not in {"exchange", "exchange_inputs", "runs"}}
    require(saved == actual)
    ex = study["exchange"]
    require(ex["commit"] == PROBE and ex["case"] == PIN["case"])
    for flag in ("full_T18_accepted", "numerical_root_proven", "release_accepted"):
        require(ex[flag] is saved[flag] is False)
    require(ex["forced_neighbour"] is False)
    swap, = saved["all_pairs"]["bidirectional"]
    expect = []
    for row, name, index in swap["coordinates"]:
        require((row, name) == ("41", "embedding"))
        point = saved["row41"]["coordinates"][str(index)]
        bits = [struct.unpack("<I", struct.pack("<f", point[s][1]))[0] for s in OS]
        expect.append([index, *bits])
    require(ex["changes"] == expect and [v[0] for v in expect] == [3,29])
    for side in OS:
        row = ex[side]
        require(row["host"] == HOSTS[side] and row["first_changed"] == PIN["choice_zero_based"]
                and row["steps"] == 761 and row["midi"] == PIN[side]["midi"]
                and row["source_window"] == PIN[side]["gm42_before"]
                and row["trial_window"] == PIN[side]["gm42_after"]
                and row["gm42"] == PIN[side]["gm42"])
        require(all(row["opposite_" + what] is True
                    for what in ("edge", "partition", "groups", "stages", "midi")))
        require(row["same_nonprogram"] is True)


if __name__ == "__main__":
    actual = json.loads(json.dumps(replay(), allow_nan=False))
    record = json.loads(REPORT.read_bytes())
    verify(record, actual)
    attacks = [
        ("exchange.forced_neighbour", True), ("exchange.release_accepted", True),
        ("exchange.numerical_root_proven", True), ("full_T18_accepted", True),
        ("exchange.linux.first_changed", 452), ("exchange.windows.gm42", 99),
        ("exchange.windows.midi", "0"*64), ("exchange.linux.same_nonprogram", False),
        ("exchange.changes", []), ("exchange_inputs", []), ("all_pairs.trials", 2144),
        ("exchange.linux.opposite_partition", False), ("runs.exchange", 0),
    ]
    for path, value in attacks:
        altered = deepcopy(record)
        keys = path.split(".")
        dst = altered
        for part in keys[:-1]:
            dst = dst[part]
        dst[keys[-1]] = value
        try:
            verify(altered, actual)
        except ValueError:
            continue
        raise ValueError("Accepted modified evidence: " + path)
    print("PROJECTION_ARCHIVE_PASS", len(attacks), "negative controls, T18 open")
