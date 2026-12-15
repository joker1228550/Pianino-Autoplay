"""Independent forensic readback of the failed same-PCM precondition on 2382."""
import hashlib
import json
from pathlib import Path
import sys

from grouper_inputs import OS, COUNTS, PIN, validate, require
from grouper_projection_review import ARCHIVE, read as frozen

SOURCE = "a5d986709c91dcd3e596714daf4e9453dc224b7d"


def review(paths):
    tables = []
    report = dict(source=SOURCE, run=49656053490, case=PIN["case"], full_T18_accepted=False,
                  numerical_root_proven=False, release_accepted=False, origins={}, comparison={})
    for os, path in zip(OS, paths, strict=True):
        raw = path.read_bytes()
        result = json.loads(raw)
        table = validate(result, os, SOURCE)
        historic, _ = frozen(ARCHIVE / (os + ".json"), os)
        for index in (41,54,122):
            require(bytes(historic["taps"][str(index)]).hex() == table["raw"][index][1],
                    "Mismatch against original archived tap rows")
        report["origins"][os] = dict(sha256=hashlib.sha256(raw).hexdigest(),
                                     host=result["host"], midi=result["midi"])
        tables.append(table)
        for key, value in [("platform","other"), ("midi","0"*64), ("commit","0"*40),
                           ("release_accepted",True), ("full_T18_accepted",True), ("rows",{})]:
            try:
                validate(dict(result, **{key:value}), os, SOURCE)
            except ValueError:
                continue
            raise ValueError("Accepted invalid " + key)
    for tag in COUNTS:
        rows = list(zip(tables[0][tag], tables[1][tag], strict=True))
        require(all(a[0] == b[0] for a,b in rows), "Shape mismatch")
        changed = [i for i,(a,b) in enumerate(rows) if a[1] != b[1]]
        report["comparison"][tag] = dict(rows=len(rows), different=len(changed),
            first=changed[:12], focus=sorted(set(changed) & {41,54,122}))
    report["identical_window_pcm"] = tables[0]["pcm"] == tables[1]["pcm"]
    require(not report["identical_window_pcm"], "Expected failed common-input premise")
    print("INPUT_DIAGNOSIS", json.dumps(report, separators=(",", ":")))
    Path("input-report.json").write_text(json.dumps(report,indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    review([Path(p) for p in sys.argv[1:]])
