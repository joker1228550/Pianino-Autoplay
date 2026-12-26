#!/usr/bin/env python3
"""Read actual owned native MIDI-import panel frames, not reconstructed UI."""
import hashlib
import json
from pathlib import Path
import re
import sys
from browser_receipt import png_pixels, require

SCHEMA = "pianino.neon-native-dropdown.v1"

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def read(root, commit, exe):
    e = json.loads((root / "dropdown.json").read_bytes())
    require(e["schema"] == SCHEMA and e["commit"] == commit and re.fullmatch("[0-9a-f]{40}", commit)
            and e["exe_sha256"] == digest(exe.read_bytes()) and e["passed"] is True
            and e["physical_input"] is False and e["physical_game"] is False
            and e["clean_exits"] == 1 and e["settings_unwritten"] is True, "Wrong native proof")
    require(e["selection_before"] + 1 == e["selection_after"] and e["draft_octave"] == e["selection_after"] - 3,
            "Native selection and actual draft differ")
    raw = (root / "accessibility-client-transcript.jsonl").read_bytes()
    require(e["client_exit"] == 0 and e["transcript"]["sha256"] == digest(raw)
            and e["transcript"]["bytes"] == len(raw), "Wrong native transcript")
    lines = raw.splitlines(keepends=True)
    commands = e["commands"]
    require(len(lines) == len(commands) + 1 and json.loads(lines[0])["ready"] is True,
            "Wrong transcript length")
    for i, (line, row) in enumerate(zip(lines[1:], commands), 1):
        reply = json.loads(line)
        require(row["ordinal"] == i and row["response_sha256"] == digest(line)
                and row["response_bytes"] == len(line) and reply["ok"] is True,
                "Native response changed")
        if row["label"] == "octave-native-node":
            node = reply["result"]
            require(node["control_type"] == 50003 and node["automation_id"] == "1002"
                    and 10005 in node["patterns"] and node["process_id"] == e["pid"],
                    "Actual Win32 ComboBox ExpandCollapse missing")
    require(any(row["label"] == "octave-native-node" for row in commands), "Native UIA node absent")
    expected = ("dropdown-initial.png", "dropdown-selected.png", "dropdown-disabled.png")
    require(tuple(row["file"] for row in e["captures"]) == expected, "Wrong actual capture inventory")
    summaries = []
    for row in e["captures"]:
        raw = (root / row["file"]).read_bytes()
        require(row["sha256"] == digest(raw) and row["theme"] == "neon", "Native image differs")
        w,h,rgb = png_pixels(raw, frame_size=(680,490))
        l,t,r,b = row["arrow"]
        require(0 <= l < r <= w and 0 <= t < b <= h and 6 <= r-l <= 40 and 6 <= b-t <= 40,
                "Wrong actual arrow rectangle")
        pixels = [tuple(rgb[3*(y*w+x):3*(y*w+x)+3]) for y in range(t,b) for x in range(l,r)]
        white = sum(min(v) >= 220 for v in pixels)
        cyan = sum(g >= 200 and b >= 165 and r <= 110 for r,g,b in pixels)
        muted = sum(130 <= r <= 185 and 140 <= g <= 190 and 165 <= b <= 225 for r,g,b in pixels)
        require(white == 0 and len(set(pixels)) > 4, "White or flat classic dropdown arrow")
        if row["file"].endswith("disabled.png"):
            require(cyan == 0 and muted > 0, "Disabled arrow appearance differs")
        else:
            require(cyan > 0, "Active Neon arrow absent")
        summaries.append(dict(file=row["file"],white_pixels=white,cyan_pixels=cyan,muted_pixels=muted))
    require(e["popup_open"] is True and e["popup_closed"] is True and e["popup_pid"] == e["pid"],
            "Native popup lifecycle not observed")
    return dict(commit=commit,frames=len(summaries),commands=len(commands),pixels=summaries,
                physical_dpi=False,system_popup_restyled=False,production_acceptance=False)

if __name__ == "__main__":
    print(json.dumps(read(Path(sys.argv[1]),sys.argv[2],Path(sys.argv[3])), sort_keys=True))
