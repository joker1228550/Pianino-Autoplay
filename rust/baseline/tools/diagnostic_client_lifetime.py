"""Independent validation of post-client-exit owned Studio observations."""
from diagnostic_slot_cohorts import validate_rows

TARGETS = (0, 250, 1000, 3000, 10000, 20000)
KEYS = {"private_bytes", "working_set_bytes", "handles", "gdi", "user_objects", "cpu_100ns"}


def validate_tail(report, cohorts, rows):
    phases = report["phases"]
    pid, owner = report["process"]["pid"], report["process"]["hwnd"]
    arm = report["arm"]
    if arm not in ("native", "full-uia") or len(rows) != 1 + len(TARGETS):
        raise ValueError("Incomplete lifetime control")
    client = report["uia"]["client_startup"]["pid"] if arm == "full-uia" else None
    if arm == "full-uia" and (type(client) is not int or client <= 0 or client == pid
                            or report["uia"]["client_exit"] != 0):
        raise ValueError("Unverified client termination")
    last_elapsed, last_cpu = phases[-1]["elapsed_ms"], phases[-1]["cpu_100ns"]
    augmented, cohort_rows = list(phases), list(cohorts)
    fields = KEYS | {"cycle", "phase", "pid", "owner", "client_pid", "client_exit",
                     "elapsed_ms", "target_ms", "after_ms", "handle_types", "counts"}
    for i, row in enumerate(rows):
        target = TARGETS[i-1] if i else None
        phase = "before-quit" if not i else f"after-{target}ms"
        if (set(row) != fields or row["phase"] != phase or row["cycle"] != phases[-1]["cycle"]+1
                or row["pid"] != pid or row["owner"] != owner or row["client_pid"] != client
                or row["target_ms"] != target
                or row["client_exit"] != (0 if i and client is not None else None)
                or (i == 0 and row["after_ms"] is not None)
                or (i and (type(row["after_ms"]) is not int
                           or not target <= row["after_ms"] <= target+5000))
                or type(row["elapsed_ms"]) is not int or row["elapsed_ms"] < last_elapsed
                or any(type(row[k]) is not int or row[k] < 0 for k in KEYS)
                or row["cpu_100ns"] < last_cpu or row["handles"] <= 0 or row["private_bytes"] <= 0):
            raise ValueError("Invalid lifetime boundary")
        hist = row["handle_types"]
        if (set(hist) != {"status", "count", "by_type"} or hist["status"] != "observed"
                or type(hist["count"]) is not int or not 0 < hist["count"] <= 16384
                or any(type(v) is not int or v <= 0 for v in hist["by_type"].values())
                or sum(hist["by_type"].values()) != hist["count"]):
            raise ValueError("Invalid lifetime histogram")
        last_elapsed, last_cpu = row["elapsed_ms"], row["cpu_100ns"]
        augmented.append(row)
        cohort_rows.append({k: row[k] for k in ("cycle", "phase", "pid", "counts")})
    validate_rows(cohort_rows, augmented)
    return True
