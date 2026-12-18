"""Strict restart/recovery evidence. Synthetic helpers test this validator only."""
import copy
from hashlib import sha256

from browser_receipt import (
    CAPTURE_METHODS, COOKIE_OS, COOKIE_VP, FRAME_SIZE, SEQUENCE, VIEWPORT_COLORS,
    _read, digest_words, html_bytes, pixel_evidence, png_bytes, png_pixels, require, words_digest,
)

STAGES = ("restart_os", "startup_cancelled", "retry_ready", "process_failed", "recovered", "restart_vp")
MAIN_STAGES = ("restart_initial", "after_recovery", "restart_final")
FRAMES = {"browser-startup-cancelled.png": "startup_cancelled",
          "browser-process-failed.png": "process_failed", "browser-recovered.png": "recovered"}


def verify(receipt, requests, root, baseline):
    proof = receipt["lifecycle"]
    fields = {"schema", "previous_main_pid", "previous_browser_pids", "previous_browser_exited",
              "restart_main_pid", "terminated_browser_pid", "terminated_browser_exited",
              "observations", "main_observations", "captures"}
    require(type(proof) is dict and set(proof) == fields
            and proof["schema"] == "pianino.browser.lifecycle.v1", "browser lifecycle schema differs")
    require(proof["previous_browser_exited"] is True and proof["terminated_browser_exited"] is True,
            "browser process exit was not observed")
    for key in ("previous_main_pid", "restart_main_pid", "terminated_browser_pid"):
        require(type(proof[key]) is int and proof[key] > 0, "browser lifecycle process identity absent")
    pids = proof["previous_browser_pids"]
    require(type(pids) is list and len(pids) == 2 and len(set(pids)) == 2
            and all(type(pid) is int and pid > 0 and pid != proof["previous_main_pid"] for pid in pids),
            "separate previous browser process exits are absent")
    require(proof["previous_main_pid"] == receipt["launches"][0]["pid"]
            and proof["restart_main_pid"] == receipt["launches"][3]["pid"], "full app restart identity differs")
    rows = proof["observations"]
    require(type(rows) is list and len(rows) == len(STAGES), "browser lifecycle observations incomplete")
    expected_restarts, expected_parses = (0, 1, 2, 2, 3, 0), (1, 1, 2, 2, 3, 1)
    previous = receipt["observations"][-1]["requests"]
    seen = {}
    for index, (row, stage) in enumerate(zip(rows, STAGES)):
        require(type(row) is dict and set(row) == {"stage", "metrics", "address", "title", "requests", "hwnd", "retry_label", "retry_enabled"}
                and row["stage"] == stage and type(row["metrics"]) is list and len(row["metrics"]) == 43
                and all(type(n) is int for n in row["metrics"]), "browser lifecycle snapshot schema differs")
        m = row["metrics"]
        provider = 2 if stage == "restart_vp" else 1
        page = "/music-sheet/fixture/" if provider == 2 else "/318701"
        cookie = COOKIE_VP if provider == 2 else COOKIE_OS
        ready = stage not in ("startup_cancelled", "process_failed")
        require(type(row["hwnd"]) is int and row["hwnd"] > 0
                and row["retry_enabled"] is True and row["retry_label"] == ("Обновить" if ready else "Повторить"),
                "browser native retry action is unavailable")
        require(row["address"] == receipt["fixture_origin"] + page
                and row["title"] == ("Virtual Piano" if provider == 2 else "Online Sequencer") + " — Pianino Studio",
                "browser recovery changed provider or page")
        require(m[0] == (1 if ready else 4 if stage == "startup_cancelled" else 2)
                and m[1] == m[2] == m[11] == m[13] == 0 and m[3] == (provider if ready else 0)
                and m[4] == int(stage == "process_failed") and m[14] == provider
                and m[15] > 0 and m[16:20] == [int(n) for n in receipt["runtime_version"].split('.')]
                and m[36] == expected_parses[index] and m[37] == expected_restarts[index]
                and m[12] == int(stage in ("process_failed", "recovered")),
                "browser lifecycle state or stale material differs")
        require(all(m[n] in (0, 1) for n in (8, 9)) and all(m[n] >= 0 for n in (5, 6, 38, 39, 40, 42))
                and m[39] >= m[40], "browser lifecycle counters differ")
        require(type(row["requests"]) is int and previous <= row["requests"] <= len(requests),
                "browser lifecycle request chronology differs")
        incoming = [entry for entry in requests[previous:row["requests"]] if entry["path"] != "/favicon.ico"]
        if ready:
            body = html_bytes(page, cookie)
            expected = SEQUENCE if provider == 1 else body
            require(m[7] >= 0 and m[10] == 200 and m[38] > 0 and m[38] != proof["restart_main_pid"]
                    and m[39] == 2 and m[40] == 0 and m[41] in (-1, 4, 6)
                    and m[5] == len(body) and m[6] == (len(SEQUENCE) if provider == 1 else 0)
                    and words_digest(m[28:36]) == sha256(body).hexdigest()
                    and words_digest(m[20:28]) == sha256(expected).hexdigest(),
                    "browser recovery used wrong profile, bytes or process")
            documents = [entry for entry in incoming if entry["path"] == page]
            require(len(documents) == 1 and documents[0]["cookie"] == cookie
                    and documents[0]["sha256"] == sha256(body).hexdigest(),
                    "full app restart did not restore its own profile cookie")
        else:
            require(not incoming, "cancelled or failed browser made a material request")
            if stage == "startup_cancelled":
                require(m[5] == m[6] == m[38] == 0 and m[7] == -1 and m[10] == 0
                        and 1 <= m[40] <= m[39] <= 2 and m[41] == -1
                        and all(word == 0 for word in m[20:36]),
                        "late startup callback was not rejected")
            else:
                require(m[41] == 0 and m[38] == proof["terminated_browser_pid"],
                        "real browser-process failure was not identified")
        previous = row["requests"]
        seen[stage] = row
    require(len({seen[name]["hwnd"] for name in STAGES[:-1]}) == 1,
            "browser Retry replaced the native window")
    require(seen["startup_cancelled"]["metrics"][15] > seen["restart_os"]["metrics"][15]
            and seen["retry_ready"]["metrics"][15] > seen["startup_cancelled"]["metrics"][15]
            and seen["process_failed"]["metrics"][15] > seen["retry_ready"]["metrics"][15]
            and seen["recovered"]["metrics"][15] > seen["process_failed"]["metrics"][15]
            and proof["terminated_browser_pid"] == seen["retry_ready"]["metrics"][38],
            "browser replacement reused an old session or wrong process")
    main = proof["main_observations"]
    require(type(main) is list and len(main) == len(MAIN_STAGES), "lifecycle main evidence incomplete")
    expected_main = receipt["main_observations"][0]
    for row, stage in zip(main, MAIN_STAGES):
        require(type(row) is dict and set(row) == set(expected_main)
                and row["stage"] == stage, "lifecycle main schema differs")
        require((row["notes"], row["bytes"], row["sha256"]) == baseline
                and all(type(value) is int for key, value in row.items() if key not in ("stage", "sha256", "original_sha256"))
                and all(row[key] == 0 for key in ("dirty", "position", "audio", "save_count", "material_open", "material_loading", "material_ready", "material_error"))
                and row["library_count"] in (-1, 0) and row["original_bytes"] == -1
                and row["original_sha256"] is None and row["item_id"] == -1 and row["preview_position"] == -1,
                "browser recovery changed the main document or started a transfer")
    captures = proof["captures"]
    require(type(captures) is list and len(captures) == len(FRAMES), "lifecycle screenshots incomplete")
    hashes = {row.get("sha256") for row in captures if type(row) is dict}
    require(len(hashes) == len(FRAMES) and hashes.isdisjoint(row["sha256"] for row in receipt["captures"]),
            "lifecycle screenshots were reused across distinct states")
    for row, (name, stage) in zip(captures, FRAMES.items()):
        require(type(row) is dict and set(row) == {"file", "stage", "method", "width", "height", "dpi", "sha256", "pixels"}
                and row["file"] == name and row["stage"] == stage and row["method"] in CAPTURE_METHODS
                and type(row["width"]) is int and type(row["height"]) is int
                and (row["width"], row["height"]) == FRAME_SIZE and type(row["dpi"]) is int and row["dpi"] == 96,
                "lifecycle screenshot schema differs")
        data = _read(root, name)
        width, height, rgb = png_pixels(data)
        pixels = pixel_evidence(rgb, width, height)
        require(row["sha256"] == sha256(data).hexdigest() and row["pixels"] == pixels
                and all(type(v) is int for v in row["pixels"].values())
                and pixels["colors"] >= 4 and pixels["nonblack"] > pixels["sampled"] // 2,
                "lifecycle screenshot is blank or changed")
        if stage == "recovered":
            require(pixels["fixture_light"] > 200 and pixels["fixture_accent"] > 80,
                    "recovered browser did not render its real fixture")
    return dict(lifecycle_snapshots=len(STAGES), lifecycle_main_snapshots=len(MAIN_STAGES),
                lifecycle_frames=len(FRAMES), startup_stop_late_callback_verified=True,
                explicit_browser_recovery_verified=True, full_application_cookie_restart_verified=True)


def test_fixture(receipt, requests, root, request):
    """Synthetic data for validator mutation tests; never native acceptance."""
    proof = dict(schema="pianino.browser.lifecycle.v1", previous_main_pid=1001,
                 previous_browser_pids=[2001, 2002], previous_browser_exited=True, restart_main_pid=1004,
                 terminated_browser_pid=3002, terminated_browser_exited=True, observations=[], main_observations=[], captures=[])
    receipt["lifecycle"] = proof
    for index, stage in enumerate(STAGES):
        ready = stage not in ("startup_cancelled", "process_failed")
        provider = 2 if stage == "restart_vp" else 1
        page, cookie = ("/318701", COOKIE_OS) if provider == 1 else ("/music-sheet/fixture/", COOKIE_VP)
        body = html_bytes(page, cookie)
        metrics = [0] * 43
        metrics[0] = 1 if ready else 4 if stage == "startup_cancelled" else 2
        metrics[3], metrics[4] = provider if ready else 0, int(stage == "process_failed")
        metrics[7], metrics[10] = (-1, 0) if stage == "startup_cancelled" else (1, 200)
        metrics[12] = int(stage in ("process_failed", "recovered"))
        metrics[14], metrics[15] = provider, index + 10
        metrics[16:20] = [int(n) for n in receipt["runtime_version"].split('.')]
        metrics[36], metrics[37] = (1, 1, 2, 2, 3, 1)[index], (0, 1, 2, 2, 3, 0)[index]
        metrics[38] = (3001, 0, 3002, 3002, 3003, 3004)[index]
        metrics[39], metrics[40], metrics[41] = (1, 1, -1) if stage == "startup_cancelled" else (2, 0, 0 if stage == "process_failed" else -1)
        if stage != "startup_cancelled":
            metrics[5], metrics[6] = len(body), len(SEQUENCE) if provider == 1 else 0
            metrics[20:28] = digest_words(sha256(SEQUENCE if provider == 1 else body).hexdigest())
            metrics[28:36] = digest_words(sha256(body).hexdigest())
        if ready:
            request(page, cookie, body)
            if provider == 1:
                request("/app/api/get_proto.php?v=2&id=318701&r=7", cookie, SEQUENCE,
                        nonce=sha256(str(len(requests)).encode()).hexdigest())
        proof["observations"].append(dict(stage=stage, metrics=metrics, address=receipt["fixture_origin"] + page,
                    title=("Virtual Piano" if provider == 2 else "Online Sequencer") + " — Pianino Studio",
                    requests=len(requests), hwnd=4002 if provider == 2 else 4001,
                    retry_label="Обновить" if ready else "Повторить", retry_enabled=True))
    for stage in MAIN_STAGES:
        row = copy.deepcopy(receipt["main_observations"][0])
        row["stage"] = stage
        proof["main_observations"].append(row)
    for index, (name, stage) in enumerate(FRAMES.items()):
        width, height = FRAME_SIZE
        palette = (VIEWPORT_COLORS[0], VIEWPORT_COLORS[1], (120 + index, 100, 120), (170, 180, 190))
        rgb = b"".join(bytes(palette[(x // 120) % 4]) for x in range(width)) * height
        data = png_bytes(width, height, rgb)
        (root / name).write_bytes(data)
        proof["captures"].append(dict(file=name, stage=stage, method=CAPTURE_METHODS[0], width=width, height=height,
                                     dpi=96, sha256=sha256(data).hexdigest(), pixels=pixel_evidence(rgb, width, height)))
