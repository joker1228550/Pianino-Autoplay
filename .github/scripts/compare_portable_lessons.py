"""Compare the same 100 lessons across the two verified Portable builds."""
from pathlib import Path
from hashlib import sha256
import json
import math
import sys


def cases(root, file, slot):
    record = json.loads(file.read_bytes())
    exe = root / ("Студия " + slot) / "Pianino_Studio.exe"
    if not (record["slot"] == slot and record["exe"] == sha256(exe.read_bytes()).hexdigest()
            and record["physical_input"] is record["full_T35_accepted"] is False
            and record["synthetic"] is True and len(record["cases"]) == 100):
        raise ValueError("Unrelated lesson evidence")
    result, times = {}, []
    for row in record["cases"]:
        key = row["texture"], row["level"], row["speed"]
        if key in result or not 0 < row["human"] < row["notes"]:
            raise ValueError("Invalid assignment")
        result[key] = (row["notes"], row["human"], row["source"])
        times.append(row["start_to_probe_ms"])
    if not all(math.isfinite(t) and t > 0 for t in times):
        raise ValueError("Malformed start observation")
    times.sort()
    print("T35_LAUNCH_TO_PROBE_MS", slot, "n=100 p95", times[94], "p99", times[98])
    return result


if __name__ == "__main__":
    root, directory = map(Path, sys.argv[1:])
    previous = cases(root, directory / "lessons-a.json", "A")
    candidate = cases(root, directory / "lessons-b.json", "B")
    if previous != candidate:
        raise ValueError("Input or count changed between the two packages")
    print("T35_PACKAGES_PASS 100 distinct inputs, identical MIDI hashes and assignment counts")
