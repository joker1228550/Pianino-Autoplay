#!/usr/bin/env python3
"""Independent actual update field readback; preserve existing preference proof."""
import copy
import json
from pathlib import Path
import sys

from browser_receipt import png_pixels
from update_settings_receipt import (
    FRAMES, MODE, SIZE, checked, negative_controls, parse_json, require, verify,
)


def rect_inside(inner, outer):
    return (isinstance(inner, list) and len(inner) == 4
            and all(type(x) is int for x in inner)
            and outer[0] <= inner[0] < inner[2] <= outer[2]
            and outer[1] <= inner[1] < inner[3] <= outer[3])


def field(row, observed):
    d = row["dropdown"]
    control = observed["panel"]["controls"][str(MODE)]
    require(d["control_hwnd"] == control["hwnd"]
            and d["list_pid"] == observed["panel"]["pid"]
            and type(d["list_hwnd"]) is int and d["list_hwnd"] > 0
            and d["list_hwnd"] != d["control_hwnd"]
            and d["enabled"] is control["enabled"]
            and d["selection"] == observed["panel"]["combo_selection"]
            and d["expanded"] is False, "update field ownership/state mismatch")
    require(rect_inside(d["client"], control["rect"])
            and rect_inside(d["arrow"], d["client"]), "update arrow escaped actual control")
    l, t, r, b = d["arrow"]
    require(6 <= r-l <= 48 and 6 <= b-t <= 48, "update arrow size out of bounds")
    return d


def pixels(raw, d):
    w, h, rgb = png_pixels(raw, SIZE)
    l, t, r, b = d["arrow"]
    require(rect_inside(d["arrow"], [0, 0, w, h]), "update arrow outside frame")
    values = [tuple(rgb[3*(y*w+x):3*(y*w+x)+3])
              for y in range(t, b) for x in range(l, r)]
    white = sum(min(v) >= 220 for v in values)
    cyan = sum(g >= 200 and b >= 165 and r <= 110 for r,g,b in values)
    muted = sum(130 <= r <= 185 and 140 <= g <= 190 and 165 <= b <= 225
                for r,g,b in values)
    require(white == 0 and len(set(values)) > 4, "classic/flat update arrow")
    require(cyan > 0 if d["enabled"] else cyan == 0 and muted > 0,
            "active/disabled Neon arrow differs")
    return dict(white=white, cyan=cyan, muted=muted, distinct=len(set(values)))


def read_fields(root, e):
    observed = {r["step"]: r for r in e["observations"]}
    require(tuple(r["file"] for r in e["captures"]) == tuple(FRAMES),
            "update screenshot inventory differs")
    summaries = []
    for row in e["captures"]:
        require(row["theme"] == "neon", "strict Neon visual proof requires actual Neon")
        d = field(row, observed[FRAMES[row["file"]]])
        summary = pixels(checked(root, row, 4 << 20), d)
        summaries.append(dict(file=row["file"], enabled=d["enabled"], **summary))
    p = e["dropdown_popup"]
    require(p["before"] == e["captures"][0]["dropdown"] == p["closed"]
            and p["opened"] == dict(p["before"], expanded=True)
            and p["before"]["enabled"] is True, "native popup state/ownership mismatch")
    require([row["enabled"] for row in summaries] == [True, True, True, False, False],
            "missing enabled/disabled native fields")
    return summaries


def reject(root, e, mutate):
    bad = copy.deepcopy(e)
    mutate(bad)
    try:
        read_fields(root, bad)
    except (ValueError, AssertionError, KeyError, TypeError):
        return
    raise AssertionError("accepted corrupted update arrow proof")


def read(root, exe, bank, commit):
    base = verify(root, exe, bank, commit)
    e = parse_json((root / "check.json").read_bytes())
    actual = read_fields(root, e)
    for change in (
        lambda r: r["captures"][0]["dropdown"].update(arrow=[0, 0, 6, 6]),
        lambda r: r["captures"][0]["dropdown"].update(enabled=False),
        lambda r: r["captures"][0]["dropdown"].update(list_pid=0),
        lambda r: r["captures"][0].update(sha256="0" * 64),
        lambda r: r["dropdown_popup"]["opened"].update(expanded=False),
    ):
        reject(root, e, change)
    return dict(base, dropdown_frames=actual, popup_open_close=True,
                arrow_negative_controls=5,
                original_negative_controls=negative_controls(root, exe, bank, commit),
                physical_dpi=False, system_popup_restyled=False,
                production_acceptance=False)


if __name__ == "__main__":
    print(json.dumps(read(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]),
                          sys.argv[4]), ensure_ascii=False, sort_keys=True))
