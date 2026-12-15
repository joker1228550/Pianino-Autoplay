"""Original-weight Grouper diagnostics. Contexts overlap, so never sum them."""
from dettato_cross_platform import valid_sha
from dettato_recording_summary import require

STAGES = ("chain", "global_merge", "refine", "absorb")
PROGRAMS = ("gm", "argmax", "note", "head")


def natural(value, maximum):
    return type(value) is int and 0 <= value <= maximum


def partition(row, n):
    require(type(row) is dict and set(row) == {"count", "sha"}
            and natural(row["count"], n) and row["count"] > 0
            and valid_sha(row["sha"]), "Invalid Grouper partition")


def validate(row, n):
    require(type(row) is dict and set(row) == {
        "windows", "stages", "groups", "rendered", "gm42", "duplicates"}
        and natural(n, 4096) and n > 0, "Wrong route context")
    windows = row["windows"]
    require(type(windows) is list and 1 <= len(windows) <= 1024,
            "Missing Grouper windows")
    covered = set()
    for w in windows:
        require(type(w) is dict and set(w) == {
            "start", "end", "prob", "embedding", "partition"}
            and natural(w["start"], n) and natural(w["end"], n)
            and w["start"] < w["end"]
            and valid_sha(w["prob"]) and valid_sha(w["embedding"]),
            "Invalid window geometry or model fingerprint")
        covered.update(range(w["start"], w["end"]))
        partition(w["partition"], w["end"] - w["start"])
    require(len(covered) == n, "Uncovered Grouper input")
    stages = row["stages"]
    require(type(stages) is list and len(stages) == len(STAGES), "Lost a stage")
    for stage in stages:
        partition(stage, n)
    groups = row["groups"]
    require(type(groups) is list and len(groups) == stages[-1]["count"],
            "Missing pre-merge decisions")
    for g in groups:
        require(type(g) is dict and set(g) == {"size", "sha", *PROGRAMS}
                and natural(g["size"], n) and g["size"] > 0
                and valid_sha(g["sha"]) and all(natural(g[k], 127) for k in PROGRAMS),
                "Invalid pre-merge instrument group")
    require(len({g["sha"] for g in groups}) == len(groups)
            and sum(g["size"] for g in groups) == n,
            "Repeated group or different input size")
    gm = sum(g["size"] for g in groups if g["gm"] == 42)
    require(natural(row["rendered"], n) and natural(row["duplicates"], n)
            and row["rendered"] + row["duplicates"] == n
            and natural(row["gm42"], min(gm, row["rendered"]))
            and gm - row["gm42"] <= row["duplicates"], "Impossible render counts")
    return gm


def compare(left, right, a, b):
    require(a["phase"] == b["phase"] == "grouper_input"
            and a["segment"] == b["segment"], "Wrong Grouper input")
    gm = [validate(row, batch["count"]) for row, batch in ((left, a), (right, b))]
    windows = [row["windows"] for row in (left, right)]
    diffs = {}
    for key in ("prob", "embedding", "partition"):
        x, y = [[(w["start"], w["end"], w[key]) for w in rows] for rows in windows]
        diffs[key] = next((i for i in range(max(len(x), len(y)))
                           if i >= min(len(x), len(y)) or x[i] != y[i]), None)
    same_input = a["count"] == b["count"] and a["lineage"] == b["lineage"]
    changed = [name for name, x, y in zip(STAGES, left["stages"], right["stages"])
               if x != y]
    x, y = [{g["sha"]: g for g in row["groups"]} for row in (left, right)]
    require((x.keys() == y.keys()) == ("absorb" not in changed),
            "Absorbed memberships disagree with group hashes")
    for key in x.keys() & y.keys():
        require(x[key]["size"] == y[key]["size"], "Membership size conflict")
    switches = None
    if same_input:
        switches = [[x[key]["size"], x[key]["gm"], y[key]["gm"]]
                    for key in sorted(x.keys() & y.keys()) if x[key]["gm"] != y[key]["gm"]]
    if not same_input:
        first = "input_lineage"
    elif diffs["partition"] is not None:
        first = "window_partition_or_geometry"
    elif changed:
        first = changed[0]
    elif switches:
        first = "instrument_selection"
    elif left["gm42"] != right["gm42"] or left["rendered"] != right["rendered"]:
        first = "render_counts"
    else:
        first = None
    return dict(segment=a["segment"], input_lineage_equal=same_input,
                input_differences=[k for k in ("count", "lineage", "onsets", "offsets",
                                               "confidence") if a[k] != b[k]],
                first_changed_window_zero_based=diffs, changed_partitions=changed,
                first_observed_structural_difference=first,
                unchanged_group_switches_size_linux_windows=switches,
                gm42_before_merge=gm, gm42_rendered=[left["gm42"], right["gm42"]],
                groups_linux=[[g["size"], *(g[k] for k in PROGRAMS)] for g in left["groups"]],
                groups_windows=[[g["size"], *(g[k] for k in PROGRAMS)] for g in right["groups"]])


def checked(report, tick):
    require(type(report) is dict and set(report) == {"commit", "platform", "cases"}
            and report["commit"] == tick["commit"] and report["platform"] == tick["platform"]
            and type(report["cases"]) is dict
            and set(report["cases"]) == {r["case"] for r in tick["results"]},
            "Wrong route source or scope")
    for item in tick["results"]:
        rows = report["cases"][item["case"]]
        trace = item["result"]["trace"][2::3]
        require(type(rows) is list and len(rows) == len(trace) > 0, "Missing route segment")
        for row, batch in zip(rows, trace):
            validate(row, batch["count"])
    return report["cases"]


def review(linux, windows, a, b):
    require(a["commit"] == b["commit"] and (a["platform"], b["platform"]) == ("linux", "windows"),
            "Mixed source or swapped platform")
    x, y = checked(linux, a), checked(windows, b)
    cases = []
    for lrow, wrow in zip(a["results"], b["results"], strict=True):
        name = lrow["case"]
        require(name == wrow["case"], "Different original source order")
        contexts = [compare(*pair) for pair in zip(
            x[name], y[name], lrow["result"]["trace"][2::3],
            wrow["result"]["trace"][2::3], strict=True)]
        final = [row["tick_risk"]["groups"][1]["notes"] for row in (lrow, wrow)]
        cases.append(dict(case=name, segments=contexts, stitched_gm42=final))
    return dict(schema="pianino-original-grouper-route-v1", commit=a["commit"], cases=cases,
                group_columns=["rows", *PROGRAMS], platform_order=["linux", "windows"],
                numerical_root_proven=False, full_T18_accepted=False, release_accepted=False)
