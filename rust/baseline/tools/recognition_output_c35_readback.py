#!/usr/bin/env python3
"""Read the exact failed C35 native observation; no execution or simulated UI."""
import json
from hashlib import sha256
from pathlib import Path
import sys

from recognition_output_receipt import (
    CONTROL_IDS, ENGINE_HELP, GUIDANCE_DETTATO, panel_contract, require,
)

C35 = "c93ead567b7360d22d45aea4da3d1199ad59de94"
CHECK_BYTES = 208173
CHECK_SHA256 = "0165cb8f1b36ffd4aba191725440236d190fe5c2a917920d25420a307a9bd31a"


def legacy_role(ident):
    return "edit" if ident in (101, 104, 105, 115, 125, 126) else "listbox" if ident == 108 else (
        "static" if ident in (117, 118, 119) or ident >= 201 else "button")


def audit(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 16 * 1024**2,
            "Missing bounded retained C35 check.json")
    raw = path.read_bytes()
    require(len(raw) == CHECK_BYTES and sha256(raw).hexdigest() == CHECK_SHA256,
            "Different bytes from retained failed run 52525542072, artifact 18146162703")
    evidence = json.loads(raw)
    require(evidence["commit"] == C35 and evidence["passed"] is False
            and evidence["error"] == "ValueError: recognition child native class",
            "Different failed run or exception")
    observations = evidence["observations"]
    require(len(observations) == 1 and observations[0]["stage"] == "multi_connected"
            and observations[0]["action_count"] == 2, "Different actual retained failure point")
    panel = observations[0]["panel"]
    controls = panel["controls"]
    require(set(controls) == set(map(str, CONTROL_IDS))
            and panel["child_inventory"] == list(CONTROL_IDS), "Native retained child closure differs")
    mismatches = [
        dict(id=i, legacy_expected=legacy_role(i), observed=controls[str(i)]["class"].lower())
        for i in CONTROL_IDS if controls[str(i)]["class"].lower() != legacy_role(i)]
    require(mismatches == [dict(id=ENGINE_HELP, legacy_expected="static", observed="button")],
            "Actual C35 mismatch is not the single intentional guidance change")
    guidance = controls[str(ENGINE_HELP)]
    require(guidance["text"] == GUIDANCE_DETTATO and guidance["enabled"] is True,
            "Actual retained guidance was not usable")
    # Re-run the corrected full panel contract on the exact saved native
    # observation, preserving all other role, identity, geometry and state checks.
    panel_contract(panel, "multi_connected", evidence["process"])
    print(json.dumps(dict(commit=C35, source="actual retained failed multi_connected observation",
                          mismatches=mismatches, guidance=guidance["text"],
                          actual_enabled=guidance["enabled"], current_full_panel_contract=True,
                          native_execution=False, historical_failure_preserved=True,
                          production_acceptance=False), ensure_ascii=False))


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
