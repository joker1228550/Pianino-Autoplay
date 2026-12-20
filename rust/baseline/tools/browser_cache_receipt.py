#!/usr/bin/env python3
"""Independent bounded reader for the native WebView2 DISK_CACHE proof."""
import argparse
import copy
from hashlib import sha256
from pathlib import Path
import re
from urllib.parse import parse_qs, urlsplit

from browser_receipt import (
    CAPTURE_METHODS, COOKIE_OS, COOKIE_VP, LOADER_SHA256, pixel_evidence,
    png_pixels, require, strict_json, SEQUENCE,
)

STAGES = ("os_seed", "os_warm", "vp_seed", "cancel_preview", "cancel_done",
          "busy_read", "busy_refused", "ready_after_busy", "clear_preview",
          "clear_done", "os_refetched", "vp_preserved", "restart_os", "restart_vp")
PROTECTED = {
    "Music/source.mid": bytes.fromhex("4d546864000000060000000101e04d54726b0000000400ff2f00"),
    "Music/song-metadata.json": b'{"title":"Synthetic saved metadata"}\n',
    "Profile/pn-covers/manual.pncover": b"Synthetic manual cover preference; preserve exactly.\n",
    "Profile/Projects/saved.pnproj": b"Synthetic saved project; preserve exactly.\n",
    "Profile/Versions/checkpoint.pnproj": b"Synthetic working checkpoint; preserve exactly.\n",
    "Profile/Recognition/source.wav": b"Synthetic recognition source; preserve exactly.\n",
    "Profile/Recognition/attempt.json": b'{"state":"kept"}\n',
    "Profile/Models/model.bin": b"Synthetic installed model; preserve exactly.\n",
    "Profile/Exports/result.mid": b"Synthetic exported material; preserve exactly.\n",
    "OtherProfile/Browser/online-sequencer/Cache/keep": b"Other installation; preserve exactly.\n",
}
CAPTURES = {"cache-before-minimum.png": (850, 520), "cache-completed.png": (1080, 720)}
RESOURCE = (b"Pianino synthetic HTTP cache; no musical material.\n" * 1400)
WORKER = b"self.addEventListener('install', e => self.skipWaiting());\n"


def read(path, limit=1024 * 1024):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= limit,
            "missing, linked or oversized cache proof member: " + path.name)
    return path.read_bytes()


def validate(data, http, commit, hashes):
    keys = {"schema", "commit", "exe_sha256", "bank_sha256", "midi_sha256", "loader_sha256",
            "scope", "data_kinds", "file_count", "freed_bytes", "runtime_version", "fixture_origin",
            "snapshots", "dialogs", "captures", "protected_before", "protected_after", "clean_exits",
            "process_ids", "passed"}
    require(type(data) is dict and set(data) == keys and data["schema"] == "pianino.browser-cache.native.v1",
            "unknown cache native evidence schema or fields")
    require(data["commit"] == commit and re.fullmatch(r"[0-9a-f]{40}", commit), "cache source commit differs")
    for key, expected in hashes.items():
        require(data[key] == expected, "cache input identity differs: " + key)
    require(data["loader_sha256"] == LOADER_SHA256, "pinned loader identity differs")
    require(data["scope"] == "selected-live-profile-disk-cache" and type(data["data_kinds"]) is int
            and data["data_kinds"] == 256, "clear scope widened beyond disk cache")
    require(data["file_count"] is None and data["freed_bytes"] is None, "unsupported disk accounting was invented")
    require(type(data["passed"]) is bool and data["passed"], "native cache probe failed")
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+", data["runtime_version"]), "runtime identity absent")
    require(re.fullmatch(r"http://127\.0\.0\.1:[1-9][0-9]{0,4}", data["fixture_origin"]), "non-loopback cache fixture")
    require(1 <= urlsplit(data["fixture_origin"]).port <= 65535, "fixture port out of bounds")
    pids = data["process_ids"]
    require(type(pids) is list and len(pids) == 2 and all(type(pid) is int and pid > 0 for pid in pids)
            and pids[0] != pids[1] and data["clean_exits"] == pids, "two separate clean native exits required")
    protected = {path: sha256(body).hexdigest() for path, body in PROTECTED.items()}
    require(data["protected_before"] == protected == data["protected_after"], "source/project/manual-cover/model or other installation changed")
    rows = data["snapshots"]
    require(type(rows) is list and [row.get("stage") for row in rows] == list(STAGES), "native cache stages missing, reordered or duplicated")
    expected_resources = [(1, 0), (1, 0), (1, 1), (1, 1), (1, 1), (1, 1), (1, 1),
                          (1, 1), (1, 1), (1, 1), (2, 1), (2, 1), (2, 1), (2, 1)]
    for index, row in enumerate(rows):
        require(set(row) == {"stage", "pid", "hwnd", "metrics", "resources", "state", "http_count"}, "unknown snapshot fields")
        require(row["pid"] == pids[int(index >= 12)] and type(row["hwnd"]) is int and row["hwnd"] > 0,
                "snapshot is not bound to its owned process")
        m = row["metrics"]
        require(type(m) is list and len(m) == 49 and all(type(n) is int for n in m), "malformed native cache metrics")
        provider = 2 if index in (2, 11, 13) else 1
        require(m[0] == 1 and m[14] == provider and m[38] > 0, "actual ready provider/runtime absent")
        require(".".join(map(str, m[16:20])) == data["runtime_version"], "runtime changed between observations")
        require(row["resources"] == dict(zip(("os", "vp"), expected_resources[index])), "real HTTP cache was not retained, cleared, or isolated")
        expected_requests = int(9 <= index <= 10)
        require(m[43] == 0 and m[44] == expected_requests and m[45] == expected_requests and m[46] == 0,
                "request/completion accounting differs")
        require(m[47] == (0 if expected_requests else -1), "completion HRESULT was absent or fabricated")
        require(m[48] == int(index in (3, 8)), "native confirmation lifetime differs")
        if index in (5, 6):
            require(m[2] == 1 and m[3] == 0, "busy rejection did not overlap real material work")
        else:
            require(m[1] == 0 and m[2] == 0 and m[3] == provider, "ready material was lost during maintenance")
        if index not in (6,):
            require(m[4] == 0, "unexpected browser operation error")
        state = row["state"]
        require(type(state) is dict and set(state) == {"site", "page", "local", "dom", "worker", "failed", "cookie"}, "storage probe absent")
        site = "os" if provider == 1 else "vp"
        require(state["site"] == site and state["failed"] == "0" and state["cookie"] == (COOKIE_OS if provider == 1 else COOKIE_VP),
                "cookies or selected provider changed")
        require(state["page"] in (("/318701", "/318702", "/318712") if provider == 1 else ("/music-sheet/fixture/",)), "state belongs to another document")
        expected_storage = "0" if index in (0, 2) else "1"
        require(all(state[key] == expected_storage for key in ("local", "dom", "worker")), "persistent site storage or service worker was cleared")
    require(rows[9]["hwnd"] == rows[8]["hwnd"] == rows[0]["hwnd"], "cleanup replaced its host")
    require(rows[9]["metrics"][15] == rows[8]["metrics"][15] and rows[9]["metrics"][7] == rows[8]["metrics"][7], "cleanup changed selected navigation")
    require(rows[10]["metrics"][8] == 1, "browser history was cleared")
    dialogs = data["dialogs"]
    require(type(dialogs) is list and len(dialogs) == 2, "two actual preview decisions required")
    for index, dialog in enumerate(dialogs):
        require(set(dialog) == {"stage", "title", "preview", "default_button", "choice", "close_guard"}, "unknown dialog evidence")
        require(dialog["stage"] == ("cancel_preview" if index == 0 else "clear_preview")
                and dialog["choice"] == (2 if index == 0 else 1) and dialog["default_button"] == 2,
                "confirmation was implicit or bypassed")
        preview = dialog["preview"]
        require(type(preview) is str and 200 <= len(preview) <= 4096
                and all(value in preview for value in ("Online Sequencer", "online-sequencer", "Cookies", "localStorage", "service workers", "байты"))
                and "virtual-piano" not in preview and "Очистка кэша" in dialog["title"], "selected scope not visible")
        require(type(dialog["close_guard"]) is bool and dialog["close_guard"] == (index == 0), "normal close lifetime guard unobserved")
    require(type(http) is dict and set(http) == {"schema", "origin", "requests", "forbidden_requests"}
            and http["schema"] == "pianino.browser.http.v1" and http["origin"] == data["fixture_origin"]
            and http["forbidden_requests"] == 0, "HTTP fixture provenance failed")
    requests = http["requests"]
    require(type(requests) is list and 15 <= len(requests) <= 100, "HTTP evidence missing or unbounded")
    resources, states, held = {"os": 0, "vp": 0}, [], 0
    pages = {"os": 0, "vp": 0}
    for ordinal, request in enumerate(requests, 1):
        require(set(request) == {"ordinal", "path", "cookie", "status", "bytes", "sha256", "capture_nonce_sha256", "location", "held"}
                and request["ordinal"] == ordinal and request["status"] == 200
                and request["cookie"] in ("", COOKIE_OS, COOKIE_VP)
                and type(request["bytes"]) is int and 0 < request["bytes"] <= 100_000
                and re.fullmatch(r"[0-9a-f]{64}", request["sha256"]), "invalid native HTTP request")
        parsed = urlsplit(request["path"])
        require(not parsed.scheme and not parsed.netloc and len(request["path"]) <= 512, "external or oversized fixture URL")
        if parsed.path == "/probe-cache":
            query = parse_qs(parsed.query)
            require(query in ({"site": ["os"]}, {"site": ["vp"]}), "cache resource outside provider")
            resources[query["site"][0]] += 1
            require(request["bytes"] == len(RESOURCE) and request["sha256"] == sha256(RESOURCE).hexdigest(), "HTTP cache resource bytes differ")
        elif parsed.path == "/probe-state":
            query = parse_qs(parsed.query)
            require(set(query) == {"site", "page", "local", "dom", "worker", "failed"} and all(len(v) == 1 for v in query.values()), "malformed HTTP storage observation")
            states.append({key: values[0] for key, values in query.items()} | {"cookie": request["cookie"]})
        elif parsed.path == "/app/api/get_proto.php":
            require(re.fullmatch(r"[0-9a-f]{64}", request["capture_nonce_sha256"]), "material capture was not real")
            require(request["bytes"] == len(SEQUENCE) and request["sha256"] == sha256(SEQUENCE).hexdigest(), "captured source bytes differ")
            held += int(request["held"] is True)
        else:
            require(parsed.path in ("/318701", "/318702", "/318712", "/music-sheet/fixture/", "/probe-sw"), "unknown HTTP probe route")
            if parsed.path == "/probe-sw":
                require(request["bytes"] == len(WORKER) and request["sha256"] == sha256(WORKER).hexdigest(), "service-worker bytes differ")
            else:
                site = "vp" if parsed.path == "/music-sheet/fixture/" else "os"
                expected = "" if pages[site] == 0 else COOKIE_OS if site == "os" else COOKIE_VP
                # Inspect the incoming document request, before Set-Cookie can
                # seed it again. A clear of COOKIES must not pass by reseeding.
                require(request["cookie"] == expected, "stored cookie was lost before document reload or process restart")
                pages[site] += 1
    require(resources == {"os": 2, "vp": 1} and held == 1, "HTTP cache/busy evidence differs")
    require(pages == {"os": 5, "vp": 3}, "expected actual document reloads and restarts are absent")
    require(all(row["state"] in states for row in rows), "native state has no supporting HTTP observation")
    previous = 0
    for row in rows:
        count = row["http_count"]
        require(type(count) is int and previous <= count <= len(requests), "snapshot HTTP boundary is absent or reversed")
        previous = count
        prefix = requests[:count]
        observed = {site: sum(item["path"] == "/probe-cache?site=" + site for item in prefix) for site in ("os", "vp")}
        require(row["resources"] == observed, "snapshot cache counts do not match the actual HTTP prefix")
        site = row["state"]["site"]
        observed = []
        for item in prefix:
            parsed = urlsplit(item["path"])
            if parsed.path == "/probe-state":
                query = parse_qs(parsed.query)
                if query["site"] == [site]:
                    observed.append({key: values[0] for key, values in query.items()} | {"cookie": item["cookie"]})
        require(observed and row["state"] == observed[-1], "snapshot uses a later or unrelated storage observation")
    require(type(data["captures"]) is list and [row.get("file") for row in data["captures"]] == list(CAPTURES), "minimum and result frames absent")
    return dict(passed=True, snapshots=len(rows), clean_exits=2, actual_api_completions=1,
                cleared_http_resources=1, protected_files=len(PROTECTED), freed_bytes=None,
                live_provider=False, physical_windows=False)


def verify(folder, exe, bank, midi, commit):
    folder = Path(folder)
    data = strict_json(read(folder / "check.json"))
    http = strict_json(read(folder / "http.json"))
    hashes = {key: sha256(Path(path).read_bytes()).hexdigest()
              for key, path in (("exe_sha256", exe), ("bank_sha256", bank), ("midi_sha256", midi))}
    result = validate(data, http, commit, hashes)
    for row in data["captures"]:
        require(set(row) == {"file", "sha256", "bytes", "size", "method", "pixels"}, "unknown screenshot fields")
        raw = read(folder / row["file"], 8 * 1024 * 1024)
        require(row["size"] == list(CAPTURES[row["file"]]) and row["method"] in CAPTURE_METHODS
                and row["bytes"] == len(raw) and row["sha256"] == sha256(raw).hexdigest(), "frame identity differs")
        width, height, rgb = png_pixels(raw, CAPTURES[row["file"]])
        pixels = pixel_evidence(rgb, width, height)
        require(row["pixels"] == pixels and pixels["fixture_light"] > 200 and pixels["fixture_accent"] > 80,
                "rendered Chromium fixture absent from native frame")
    return result


def negative_controls(folder, exe, bank, midi, commit):
    data = strict_json(read(Path(folder) / "check.json"))
    http = strict_json(read(Path(folder) / "http.json"))
    hashes = {key: sha256(Path(path).read_bytes()).hexdigest()
              for key, path in (("exe_sha256", exe), ("bank_sha256", bank), ("midi_sha256", midi))}
    changes = [lambda d: d.update(data_kinds=0x4000), lambda d: d.update(freed_bytes=123),
               lambda d: d["snapshots"][9]["metrics"].__setitem__(47, -1),
               lambda d: d["snapshots"][6]["metrics"].__setitem__(44, 1),
               lambda d: d["snapshots"][10]["resources"].update(os=1),
               lambda d: d["snapshots"][11]["resources"].update(vp=2),
               lambda d: d["snapshots"][12]["state"].update(local="0"),
               lambda d: d["snapshots"][12]["state"].update(worker="0"),
               lambda d: d["dialogs"][0].update(choice=1),
               lambda d: d["dialogs"][0].update(close_guard=False),
               lambda d: d["protected_after"].pop(next(iter(PROTECTED))),
               lambda d: d.update(clean_exits=[])]
    for change in changes:
        modified = copy.deepcopy(data)
        change(modified)
        try:
            validate(modified, http, commit, hashes)
        except (ValueError, TypeError, KeyError):
            continue
        raise ValueError("weakened browser-cache evidence was accepted")
    return len(changes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("folder", "exe", "bank", "midi", "commit"):
        parser.add_argument(name)
    parser.add_argument("--negative-controls", action="store_true")
    args = parser.parse_args()
    result = verify(args.folder, args.exe, args.bank, args.midi, args.commit)
    if args.negative_controls:
        result["rejected_negative_controls"] = negative_controls(args.folder, args.exe, args.bank, args.midi, args.commit)
    print(result)
