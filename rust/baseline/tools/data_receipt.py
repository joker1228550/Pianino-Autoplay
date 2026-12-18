#!/usr/bin/env python3
"""Strict T22 UI/companion proof; logical file bytes are not reclaimed disk space."""
import base64
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import tempfile

from notifications_receipt import _fixture_png, _png_dimensions


def fixture_files(stale=False):
    settings, playlist = "APP:USERDATA", "APP:USERDATA/PLAYLIST"
    frame = f"pianino-cache-scope-1\n{len(settings)}:{settings}{len(playlist)}:{playlist}"
    scope = sha256(frame.encode("ascii")).hexdigest()[:32]
    area = f"Cache/profiles/{scope}"
    files = {f"{area}/catalog/.pianino-cache.lock": b"",
             f"{area}/covers/.pianino-cache.lock": b""}
    eligible = []
    for page in (1, 2):
        query = ("https://onlinesequencer.net/sequences?search=fixture"
                 f"&sort=1&date=1&type=1&page={page}")
        name = f"{area}/catalog/{sha256(query.encode('ascii')).hexdigest()}.page.json"
        ticks = 2 if stale and page == 1 else 1
        body = ('{"Version":1,"QueryUrl":"' + query + '","SavedUtcTicks":' + str(ticks)
                + ',"Page":{"Page":' + str(page) + ',"HasMore":false,"Items":['
                '{"Id":17,"Title":"Fixture","Author":"Owner","CoverUrl":null,'
                '"Duration":"","Notes":0,"Plays":12,"Downloads":3,"HasDuration":false,'
                '"HasNotes":false,"HasPlays":true,"HasDownloads":true}]}}')
        files[name] = body.encode("ascii")
        eligible.append(name)
    image = base64.b64decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7")
    cover = f"{area}/covers/auto-{'a' * 64}-{sha256(image).hexdigest()[:16]}.image"
    files[cover] = image
    eligible.append(cover)
    midi = bytes.fromhex("4d546864000000060000000100604d54726b0000000400ff2f00")
    files.update({
        "UserData/playlist/keep.mid": midi,
        "UserData/workspace/original-midi/source.mid": midi,
        "UserData/neon-ui3180.json": b'{"ForeignPanel":{"keep":[1,true,"sentinel"]}}\n',
        "models/protected.model": b"T22-protected-model\x00\x01",
        f"{area}/catalog/unknown.cache": b"T22-unknown-cache\n",
        f"{area}/catalog/{'c' * 64}.page.json": b'{"Version":99,"untrusted":true}\n',
        f"{area}/covers/user-{'d' * 64}.image": image,
        "Cache/profiles/other/catalog/keep.page.json": b"T22-other-profile\n",
    })
    return files, tuple(eligible)


FILES, ELIGIBLE = fixture_files()
LOGICAL_BYTES = sum(len(FILES[name]) for name in ELIGIBLE)
TOTAL_BYTES = sum(map(len, FILES.values()))


def check(step, metric, value, shortcut=False, index=0):
    return dict(step=step, metric=metric, index=index, value=value, shortcut=shortcut)


EXPECTED = (
    check("Data shortcut editor opened", 120, 1, True),
    check("Data append-only command catalog", 127, 73, True),
    check("Data search finds one command", 132, 1, True),
    check("Data search reveals its group", 134, 13, True),
    check("Data search does not capture a binding", 124, -1, True),
    check("Data command remains unassigned", 126, 0, True, 72),
    check("Data search does not open maintenance", 0, 0),
    check("Data explicit Open button opens panel", 0, 1),
    check("Data preserves the shortcut editor for Back", 120, 1, True),
    check("Data starts without a selected scope", 1, 0),
    check("Data starts without pages selected", 4, 0),
    check("Data starts without covers selected", 5, 0),
    check("Data starts without a plan", 6, 0),
    check("Data requires an explicit scope before Calculate", 36, 0),
    check("Data unmeasured removal is unknown", 18, -1),
    check("Data native scope chosen explicitly", 1, 1),
    check("Data native scope choice does not start a scan", 35, 0),
    check("Data native readonly inventory completes", 35, 1),
    check("Data native readonly worker has exited", 3, 0),
    check("Data native inventory is complete", 13, 1),
    check("Data native inventory creates no cleanup plan", 6, 0),
    check("Data native inventory offers no confirmation", 37, 0),
    check("Data legacy scope chosen explicitly", 1, 2),
    check("Data scope change clears pages selection", 4, 0),
    check("Data scope change clears covers selection", 5, 0),
    check("Data scope change clears old inventory", 35, 0),
    check("Data category search filters actual rows", 30, 1),
    check("Data category search can be cleared", 30, 2),
    check("Data pages selected explicitly", 4, 1),
    check("Data covers selected explicitly", 5, 1),
    check("Data first plan is ready for review", 2, 2),
    check("Data legacy inventory counts exact fixture files", 8, len(FILES)),
    check("Data legacy inventory counts logical fixture bytes", 9, TOTAL_BYTES),
    check("Data plan includes only three allowed cache files", 14, 3),
    check("Data plan records exact logical candidate bytes", 15, LOGICAL_BYTES),
    check("Data plan skips unknown invalid and user-owned cache", 16, 3),
    check("Data first review has no measured removal", 18, -1),
    check("Data review enters a separate confirmation", 2, 3),
    check("Data old primary is disabled during confirmation", 36, 0),
    check("Data distinct confirmation is enabled", 37, 1),
    check("Data confirmation initially focuses Cancel", 32, 8),
    check("Data repeated old primary keeps confirmation pending", 2, 3),
    check("Data repeated old primary starts no worker", 3, 0),
    check("Data repeated Enter cancels instead of deleting", 2, 2),
    check("Data confirmation can be reopened", 2, 3),
    check("Data explicit Cancel returns to unchanged review", 2, 2),
    check("Data selection change invalidates the old plan", 6, 0),
    check("Data selection change clears the confirmation", 37, 0),
    check("Data covers can be selected again", 5, 1),
    check("Data revised selection receives a fresh plan", 2, 2),
    check("Data stale plan still requires separate confirmation", 2, 3),
    check("Data changed cache makes the companion refuse the plan", 2, 6),
    check("Data refused writer has exited", 3, 0),
    check("Data refusal consumes the stale plan", 6, 0),
    check("Data refusal does not invent a measured result", 17, 0),
    check("Data refusal keeps removed files unknown", 18, -1),
    check("Data refusal is visible to the user", 26, 1),
    check("Data changed cache can be recalculated", 2, 2),
    check("Data recalculated plan has three eligible files", 14, 3),
    check("Data recalculated plan requires new confirmation", 2, 3),
    check("Data explicit confirmation completes actual cleanup", 2, 5),
    check("Data successful writer has exited", 3, 0),
    check("Data cleanup has a measured companion result", 17, 2),
    check("Data cleanup removes exactly three cache files", 18, 3),
    check("Data cleanup reports exact logical bytes", 19, LOGICAL_BYTES),
    check("Data result retains the three preflight skips", 20, 3),
    check("Data result has no changed-or-in-use skips", 21, 0),
    check("Data result has no removal errors", 22, 0),
    check("Data result has no unprocessed candidates", 23, 0),
    check("Data successful cleanup was not cancelled", 24, 0),
    check("Data successful cleanup was not interrupted", 25, 0),
    check("Data successful cleanup consumes its confirmation", 37, 0),
    check("Data post-cleanup inventory is ready", 2, 2),
    check("Data post-cleanup plan contains no candidates", 14, 0),
    check("Data post-cleanup plan contains no candidate bytes", 15, 0),
    check("Data post-cleanup plan retains protected skips", 16, 3),
    check("Data empty plan cannot be confirmed", 37, 0),
    check("Data partial scenario receives a fresh three-file plan", 2, 2),
    check("Data partial plan includes all three readable candidates", 14, 3),
    check("Data partial cleanup requires its own confirmation", 2, 3),
    check("Data locked candidate returns an actual partial result", 2, 5),
    check("Data partial writer has exited", 3, 0),
    check("Data partial result is measured", 17, 2),
    check("Data partial cleanup removes only the two pages", 18, 2),
    check("Data partial cleanup reports only page bytes", 19, LOGICAL_BYTES - len(FILES[ELIGIBLE[2]])),
    check("Data partial result retains protected preflight skips", 20, 3),
    check("Data partial result reports the one locked candidate", 21, 1),
    check("Data partial result has no deletion errors", 22, 0),
    check("Data partial result has no unprocessed candidates", 23, 0),
    check("Data partial result does not invent cancellation", 24, 0),
    check("Data partial result does not invent interruption", 25, 0),
    check("Data partial result consumes its confirmation", 37, 0),
    check("Data retry requires a new inventory after releasing the lock", 2, 2),
    check("Data retry plan contains only the remaining cover", 14, 1),
    check("Data retry plan contains only the remaining cover bytes", 15, len(FILES[ELIGIBLE[2]])),
    check("Data retry requires a new separate confirmation", 2, 3),
    check("Data retry completes through the real companion", 2, 5),
    check("Data retry worker has exited", 3, 0),
    check("Data retry removes exactly the remaining cover", 18, 1),
    check("Data retry reports exactly the remaining cover bytes", 19, len(FILES[ELIGIBLE[2]])),
    check("Data retry no longer has an in-use skip", 21, 0),
    check("Data retry has no removal error", 22, 0),
    check("Data retry has no unprocessed files", 23, 0),
    check("Data retry consumes its confirmation", 37, 0),
    check("Data Back closes the idle maintenance panel", 0, 0),
    check("Data Back returns to the same shortcut group", 134, 13, True),
    check("Data shortcut editor closes without saving a binding", 120, 0, True),
)

FRAMES = {
    "data-initial-compact.png": (880, 520),
    "data-native-compact.png": (880, 520),
    "data-review-compact.png": (880, 520),
    "data-confirm-compact.png": (880, 520),
    "data-stale-refused.png": (880, 520),
    "data-result-wide.png": (1280, 720),
    "data-partial-compact.png": (880, 520),
}
STAGES = ("before", "stale", "after", "partial", "retried")
INVENTORIES = tuple(f"data-fixture-{stage}.json" for stage in STAGES)


def inventory(stage):
    files, eligible = fixture_files(stale=stage != "before")
    if stage in ("after", "retried"):
        files = {name: body for name, body in files.items() if name not in eligible}
    elif stage == "partial":
        files = {name: body for name, body in files.items() if name not in eligible or name == eligible[2]}
    elif stage not in ("before", "stale"):
        raise ValueError("unknown data fixture stage")
    return dict(schema="pianino.data.fixture.v1", stage=stage, files=[
        dict(path=name, length=len(body), sha256=sha256(body).hexdigest())
        for name, body in sorted(files.items())
    ])


def fixed_evidence():
    return {
        "schema": "pianino.data.native.v1", "synthetic_files": True,
        "physical_input": False, "physical_sound": False,
        "physical_game": False, "physical_audio": False,
        "allocation": "not-measured", "snapshot": "non-atomic",
        "native_profile_read_only": True, "protected_files_preserved": True,
        "confirmation_cancel_preserved": True, "repeated_primary_preserved": True,
        "stale_plan_refused": True, "only_selected_cache_removed": True,
        "shortcut_profile_untouched": True,
        "locked_candidate_preserved": True, "partial_result_verified": True,
        "fresh_retry_verified": True,
        "native_sentinel_sha256": sha256(FILES["UserData/playlist/keep.mid"]).hexdigest(),
        "clean_exits": 1, "passed": True,
    }


def verify_native_receipt(proof, frame_root):
    """Require exact UI observations and independently recomputable fixture inventories."""
    root = Path(frame_root)
    if (proof.get("schema") != "pianino.m1.window.v1" or proof.get("passed") is not True
            or proof.get("closed_cleanly") is not True or proof.get("physical_input") is not False
            or proof.get("physical_sound") is not False
            or type(proof.get("commit")) is not str or type(proof.get("exe_sha256")) is not str
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or re.fullmatch(r"[0-9a-f]{64}", str(proof.get("exe_sha256", ""))) is None):
        raise ValueError("missing successful exact-source native window receipt")
    data = proof.get("data")
    fixed = fixed_evidence()
    if (not isinstance(data, dict)
            or set(data) != set(fixed) | {"checks", "captures", "inventories", "companion_sha256", "owner_exe_sha256"}
            or any(type(data[key]) is not type(value) or data[key] != value
                   for key, value in fixed.items())
            or type(data["owner_exe_sha256"]) is not str
            or data["owner_exe_sha256"] != proof["exe_sha256"]
            or type(data["companion_sha256"]) is not str
            or re.fullmatch(r"[0-9a-f]{64}", str(data["companion_sha256"])) is None):
        raise ValueError("data evidence is incomplete or overclaims acceptance")
    rows = data["checks"]
    if not isinstance(rows, list) or len(rows) != len(EXPECTED):
        raise ValueError("incomplete data native checks")
    for actual, expected in zip(rows, EXPECTED):
        if (not isinstance(actual, dict) or set(actual) != set(expected)
                or any(type(actual[key]) is not type(value) or actual[key] != value
                       for key, value in expected.items())):
            raise ValueError(f"data native check differs: {expected['step']}")
    inventories = data["inventories"]
    if not isinstance(inventories, list) or len(inventories) != len(INVENTORIES):
        raise ValueError("incomplete data fixture inventories")
    for row, name, stage in zip(inventories, INVENTORIES, STAGES):
        if not isinstance(row, dict) or set(row) != {"file", "sha256"} or row["file"] != name:
            raise ValueError("data inventory schema differs")
        body = (root / name).read_bytes()
        if len(body) > 16384 or sha256(body).hexdigest() != row["sha256"]:
            raise ValueError(f"data inventory bytes differ: {name}")
        decoded = json.loads(body.decode("utf-8-sig"))
        expected = inventory(stage)
        # bool is an int subclass; canonical re-encoding keeps their wire
        # types distinct, including protected zero-byte lock files.
        if json.dumps(decoded, sort_keys=True) != json.dumps(expected, sort_keys=True):
            raise ValueError(f"data fixture inventory differs: {name}")
    captures = data["captures"]
    fields = {"file", "width", "height", "dpi", "state", "keys", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    if not isinstance(captures, list) or len(captures) != len(FRAMES):
        raise ValueError("incomplete data window captures")
    for row, (name, dimensions) in zip(captures, FRAMES.items()):
        if (not isinstance(row, dict) or set(row) != fields
                or row["file"] != name or row["state"] != "Ready" or row["keys"] != "F2,F3,F4"
                or any(type(row[key]) is not int for key in
                       ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"]) != dimensions or row["dpi"] != 96
                or row["colors"] < 8 or row["nonblack"] < 100 or row["bright"] < 10
                or row["colors"] > row["sampled"]
                or not row["bright"] <= row["nonblack"] <= row["sampled"]):
            raise ValueError(f"data capture differs: {name}")
        matching = [frame for frame in proof.get("captures", [])
                    if isinstance(frame, dict) and frame.get("file") == name]
        if matching != [row]:
            raise ValueError(f"data frame is not the unique recorded main-window capture: {name}")
        body = (root / name).read_bytes()
        if sha256(body).hexdigest() != row["sha256"] or _png_dimensions(body) != dimensions:
            raise ValueError(f"data frame bytes differ: {name}")
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED), "rendered_windows": len(FRAMES),
        "cache_plan_confirm_verified": True, "stale_plan_refusal_verified": True,
        "protected_files_preserved": True, "synthetic_cache_files_removed": len(ELIGIBLE),
        "partial_apply_verified": True, "locked_candidate_preserved": True, "fresh_retry_verified": True,
        "synthetic_removal_events": len(ELIGIBLE) * 2,
        "synthetic_logical_bytes_removed": LOGICAL_BYTES, "companion_sha256": data["companion_sha256"],
        "physical_input_verified": False, "physical_disk_reclaim_verified": False,
    }


def self_test():
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        data = fixed_evidence()
        data.update(checks=copy.deepcopy(list(EXPECTED)), captures=[], inventories=[],
                    companion_sha256="c" * 64, owner_exe_sha256="b" * 64)
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     physical_input=False, physical_sound=False, commit="a" * 40,
                     exe_sha256="b" * 64, captures=[], data=data)
        for name, stage in zip(INVENTORIES, STAGES):
            body = (json.dumps(inventory(stage), indent=2) + "\n").encode()
            (root / name).write_bytes(body)
            data["inventories"].append(dict(file=name, sha256=sha256(body).hexdigest()))
        for name, (width, height) in FRAMES.items():
            # Validator inputs only: these are not native screenshots or
            # evidence of a Windows cleanup execution.
            body = _fixture_png(width, height)
            (root / name).write_bytes(body)
            row = dict(file=name, width=width, height=height, dpi=96, state="Ready", keys="F2,F3,F4",
                       sha256=sha256(body).hexdigest(), colors=9, nonblack=101, bright=11, sampled=200)
            data["captures"].append(row)
            proof["captures"].append(copy.deepcopy(row))
        assert verify_native_receipt(proof, root)["physical_disk_reclaim_verified"] is False
        mutations = (
            lambda p: p.update(commit=""), lambda p: p.update(physical_input=True),
            lambda p: p.update(exe_sha256="d" * 64),
            lambda p: p["data"].update(owner_exe_sha256="d" * 64),
            lambda p: p["data"].update(owner_exe_sha256=""),
            lambda p: p["data"].update(allocation="measured"),
            lambda p: p["data"].update(clean_exits=0),
            lambda p: p["data"].update(protected_files_preserved=1),
            lambda p: p["data"].update(companion_sha256=""),
            lambda p: p["data"].update(companion_sha256=int("1" * 64)),
            lambda p: p["data"].update(extra=True),
            lambda p: p["data"]["checks"].pop(),
            lambda p: p["data"]["checks"][0].update(value=True),
            lambda p: p["data"]["checks"][10].update(value=1),
            lambda p: p["data"]["inventories"].pop(),
            lambda p: p["data"]["inventories"][0].update(file="../elsewhere.json"),
            lambda p: p["data"]["captures"].pop(),
            lambda p: p["data"]["captures"][0].update(dpi=120),
            lambda p: p["captures"].pop(0),
            lambda p: p["captures"].append(copy.deepcopy(p["captures"][0])),
        )
        def mutate_check(index, key):
            def mutate(p):
                row = p["data"]["checks"][index]
                row[key] = not row[key] if type(row[key]) is bool else row[key] + 1
            return mutate

        mutations += tuple(mutate_check(index, key)
                           for index in range(len(EXPECTED))
                           for key in ("metric", "index", "value", "shortcut"))
        for mutate in mutations:
            wrong = copy.deepcopy(proof)
            mutate(wrong)
            try:
                verify_native_receipt(wrong, root)
            except ValueError:
                pass
            else:
                raise AssertionError("accepted altered data proof")
        name = INVENTORIES[-1]
        body = (root / name).read_bytes()
        altered = json.loads(body)
        altered["files"].pop()
        damaged = json.dumps(altered).encode()
        (root / name).write_bytes(damaged)
        data["inventories"][-1]["sha256"] = sha256(damaged).hexdigest()
        try:
            verify_native_receipt(proof, root)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted deletion of a protected sentinel with a matching inventory digest")
        (root / name).write_bytes(body)
        data["inventories"][-1]["sha256"] = sha256(body).hexdigest()
        name = next(iter(FRAMES))
        broken = (root / name).read_bytes()[:-5]
        (root / name).write_bytes(broken)
        for row in (data["captures"][0], proof["captures"][0]):
            row["sha256"] = sha256(broken).hexdigest()
        try:
            verify_native_receipt(proof, root)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted incomplete data PNG with matching digest")
    print(f"DATA_RECEIPT_SELF_TEST_PASS {len(EXPECTED)} checks; {len(mutations) + 2} mutations rejected; logical bytes only")


if __name__ == "__main__":
    self_test()
