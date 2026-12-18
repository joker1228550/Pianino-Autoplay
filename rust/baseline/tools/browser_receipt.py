#!/usr/bin/env python3
"""Strict installed-WebView2 proof. Loopback fixtures never certify live sites."""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile
from urllib.parse import parse_qs, urlsplit
import zlib


LOADER_SHA256 = "aab9cedc175f7c4173a864e4d8b5708ccde7a2bd5fd07ea7365e85944e6aaff3"
# Same pinned 195,424-byte SDK DLL with only its last byte XOR 1. Refused before
# LoadLibrary; this binds the negative case to a reproducible corrupt companion.
TAMPERED_LOADER_SHA256 = "9db58468e72ad22c782c53d57957b0381e3d7557c9ed90956504595a85ff4e36"
SEQUENCE = bytes.fromhex(
    "0a0208781213083015000000001d0000803f20002d0000803f"
    "1213083c15000080401d0000004020012d0000803f")
SEQUENCE_SHA256 = "6c975efab5714e6d49da2ef5c8f6b2eff2d6dc5fc9f573631fc4cd471cbb95f9"
OS_URL = "https://onlinesequencer.net/318701"
VP_URL = "https://virtualpiano.net/music-sheet/fixture/"
FOREIGN_URL = "https://example.invalid/pianino-browser-proof"
OS_IDS = (318701, 318702, 318703, 318704, 318705, 318706,
          318707, 318708, 318710, 318712, 318713)
HTTP_ERRORS = {318704: 403, 318705: 429, 318706: 503}
COOKIE_OS = "pianino_fixture=os"
COOKIE_VP = "pianino_fixture=vp"
CAPTURE_METHODS = ("PrintWindow/owned-client", "BitBlt/visible-owned-client")
VIEWPORT_COLORS = ((240, 244, 252), (21, 73, 87))
FRAME_SIZE = (1080, 720)
FRAMES = {
    "browser-online-sequencer.png": "os_ready",
    "browser-transferred.png": "os_transfer",
    "browser-challenge.png": "os_challenge",
    "browser-virtual-piano.png": "vp_ready",
    "browser-loader-missing.png": "loader_missing",
    "browser-loader-tampered.png": "loader_tampered",
}
# Every row is a real full CI_METRIC snapshot, in this exact order. Values that
# may vary with Chromium history are related below, never accepted as booleans.
STAGES = (
    ("os_ready", 1, "/318701", "ready"),
    ("os_explicit_capture", 1, "/318701", "ready"),
    ("os_focused", 1, "/318701", "ready"),
    ("os_second", 1, "/318702", "ready"),
    ("os_back", 1, "/318701", "ready"),
    ("os_forward", 1, "/318702", "ready"),
    ("os_reload", 1, "/318702", "ready"),
    ("os_transfer", 1, "/318702", "ready"),
    ("os_challenge", 1, "/318703", "error"),
    ("os_403", 1, "/318704", "error"),
    ("os_429", 1, "/318705", "error"),
    ("os_503", 1, "/318706", "error"),
    ("os_offsite", 1, "/318706", "offsite"),
    ("os_api_offsite", 1, "/318707", "error"),
    ("os_api_cross_id", 1, "/318708", "error"),
    ("os_wrong_id", 1, "/318710", "error"),
    ("os_popup", 1, "/318713", "ready"),
    ("os_slow_pending", 1, "/318712", "pending"),
    ("os_stopped", 1, "/318712", "stopped"),
    ("os_close_pending", 1, "/318712", "pending"),
    ("vp_ready", 2, "/music-sheet/fixture/", "ready"),
    ("vp_transfer", 2, "/music-sheet/fixture/", "ready"),
    ("os_cookie_restored", 1, "/318701", "ready"),
    ("loader_missing", 1, "/318701", "loader"),
    ("loader_tampered", 1, "/318701", "loader"),
)
PARSE_COUNTS = (1, 2, 2, 3, 4, 5, 6, 6, 7, 7, 7, 7, 7, 8, 9, 10, 11, 12, 12, 13, 1, 1, 1, 0, 0)
MAIN_STAGES = ("initial", "after_os_transfer", "after_rejections",
               "after_pending_close", "after_vp_transfer", "final",
               "loader_missing", "loader_tampered")
FILES = ("browser-fixtures.json", "browser-sequence.original", "browser-online-sequencer.html",
         "browser-virtual-piano.html", "browser-http.json")
MAX_FILE = 8 * 1024 * 1024


def require(condition, message):
    if not condition:
        raise ValueError(message)


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8")


def strict_json(data):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate browser JSON key")
            result[key] = value
        return result

    def constant(_):
        raise ValueError("non-finite browser JSON number")

    return json.loads(data.decode("utf-8"), object_pairs_hook=unique, parse_constant=constant)


def html_bytes(path, cookie):
    """Already serialized outerHTML: no doctype/implicit tags, quoted attrs."""
    require(cookie in ("", COOKIE_OS, COOKIE_VP), "foreign fixture cookie")
    virtual = path == "/music-sheet/fixture/"
    require(virtual or path in tuple(f"/{n}" for n in OS_IDS), "unknown browser fixture")
    number = 0 if virtual else int(path[1:])
    title = "Fixture Piano" if virtual else f"Fixture {number} - Online Sequencer"
    if number == 318703:
        title = "Just a moment..."
    status = HTTP_ERRORS.get(number, 200)
    if status != 200:
        title = f"Fixture HTTP {status}"
    # Entity spelling is the browser's stable attribute serialization.
    api_id = 318709 if number == 318710 else number
    api = f"/app/api/get_proto.php?v=2&amp;id={api_id}&amp;r=7"
    content = ('<div id="sheet-content"><p class="wp-block-paragraph">[as] d</p></div>'
               if virtual else f'<a href="{api}">Original sequence</a>')
    if number == 318703:
        content += '<div id="cf-chl-proof">Fixture visitor challenge</div>'
    if number == 318713:
        content += '<script>window.open("/popup", "_blank");</script>'
    page = (
        '<html><head><meta charset="utf-8"><title>' + title + '</title>'
        '<style>html,body{margin:0;min-height:100%;background:#f0f4fc;color:#154957;'
        'font:20px sans-serif}main{margin:32px;padding:28px;border:4px solid #154957}'
        'header{height:80px;background:#154957;color:white;padding:24px}a{color:#154957}'
        '</style></head><body><header>Pianino Studio / local WebView2 fixture</header>'
        '<main><h1>' + title + '</h1>' + content + '<p id="incoming-cookie">'
        + (cookie or "none") + '</p><p>Small synthetic material. No live provider.</p>'
        '</main></body></html>')
    return page.encode("utf-8")


def fixture_pages():
    rows = []
    for number in OS_IDS:
        for cookie in ("", COOKIE_OS):
            body = html_bytes(f"/{number}", cookie)
            rows.append(dict(path=f"/{number}", cookie=cookie,
                             status=HTTP_ERRORS.get(number, 200), html=body.decode("utf-8"),
                             sha256=sha256(body).hexdigest(), bytes=len(body)))
    for cookie in ("", COOKIE_VP):
        body = html_bytes("/music-sheet/fixture/", cookie)
        rows.append(dict(path="/music-sheet/fixture/", cookie=cookie, status=200,
                         html=body.decode("utf-8"), sha256=sha256(body).hexdigest(), bytes=len(body)))
    return rows


def fixed_files():
    return {
        "browser-fixtures.json": json_bytes({"schema": "pianino.browser.fixtures.v1", "pages": fixture_pages()}),
        "browser-sequence.original": SEQUENCE,
        "browser-online-sequencer.html": html_bytes("/318701", ""),
        "browser-virtual-piano.html": html_bytes("/music-sheet/fixture/", ""),
    }


def digest_words(digest):
    return list(struct.unpack("<8I", bytes.fromhex(digest)))


def words_digest(words):
    require(len(words) == 8 and all(type(n) is int and 0 <= n < 2 ** 32 for n in words),
            "invalid browser SHA words")
    return struct.pack("<8I", *words).hex()


def png_bytes(width, height, rgb):
    require(len(rgb) == width * height * 3, "RGB size differs")
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)
    stride = width * 3
    raw = b"".join(b"\0" + rgb[i:i + stride] for i in range(0, len(rgb), stride))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 6)) + chunk(b"IEND", b""))


def png_pixels(data, frame_size=FRAME_SIZE):
    """Decode our bounded RGB/filter-0 screenshots; verify every chunk/scanline."""
    require(data.startswith(b"\x89PNG\r\n\x1a\n") and len(data) <= MAX_FILE, "invalid browser PNG")
    at, parts, width, height, ended = 8, [], 0, 0, False
    while at + 12 <= len(data):
        length = struct.unpack(">I", data[at:at + 4])[0]
        kind, body = data[at + 4:at + 8], data[at + 8:at + 8 + length]
        require(at + 12 + length <= len(data), "truncated browser PNG")
        crc = struct.unpack(">I", data[at + 8 + length:at + 12 + length])[0]
        require(zlib.crc32(kind + body) & 0xffffffff == crc, "browser PNG CRC differs")
        at += 12 + length
        if kind == b"IHDR":
            require(width == 0 and len(body) == 13, "browser PNG header differs")
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">IIBBBBB", body)
            require((width, height) == frame_size and (depth, color, compression, filtering, interlace) == (8, 2, 0, 0, 0),
                    "browser PNG format differs")
        elif kind == b"IDAT":
            require(width > 0 and not ended, "browser PNG data order differs")
            parts.append(body)
        elif kind == b"IEND":
            require(not body and at == len(data), "browser PNG trailing bytes")
            ended = True
            break
        else:
            raise ValueError("unexpected browser PNG chunk")
    require(ended and parts, "incomplete browser PNG")
    expected = (width * 3 + 1) * height
    inflater = zlib.decompressobj()
    raw = inflater.decompress(b"".join(parts), expected + 1)
    require(len(raw) == expected and inflater.eof and not inflater.unused_data and not inflater.unconsumed_tail,
            "browser PNG pixels differ")
    stride = width * 3 + 1
    require(all(raw[y * stride] == 0 for y in range(height)), "browser PNG filter differs")
    return width, height, b"".join(raw[y * stride + 1:(y + 1) * stride] for y in range(height))


def pixel_evidence(rgb, width, height):
    # Inset below the toolbar. These fixture colors cannot come from the dark
    # native frame; they require a rendered Chromium document in the image.
    pixels = [tuple(rgb[(y * width + x) * 3:(y * width + x) * 3 + 3])
              for y in range(110, height - 80, 7) for x in range(28, width - 28, 7)]
    return dict(sampled=len(pixels), colors=len(set(pixels)),
                nonblack=sum(max(p) > 12 for p in pixels),
                fixture_light=sum(p == VIEWPORT_COLORS[0] for p in pixels),
                fixture_accent=sum(p == VIEWPORT_COLORS[1] for p in pixels))


def _origin(value):
    require(type(value) is str and re.fullmatch(r"http://127\.0\.0\.1:[0-9]{1,5}", value), "browser fixture origin differs")
    port = urlsplit(value).port
    require(port is not None and 1 <= port <= 65535, "invalid fixture port")
    return value


def _hash(value):
    return type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def _read(root, name):
    path = root / name
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= MAX_FILE,
            f"missing or oversized browser evidence: {name}")
    return path.read_bytes()


def _verify_http(log, origin):
    require(type(log) is dict and set(log) == {"schema", "origin", "requests", "forbidden_requests"}
            and log["schema"] == "pianino.browser.http.v1" and log["origin"] == origin
            and type(log["forbidden_requests"]) is int and log["forbidden_requests"] == 0,
            "browser server evidence differs")
    rows = log["requests"]
    require(type(rows) is list and 18 <= len(rows) <= 100, "browser request count differs")
    fields = {"ordinal", "path", "cookie", "status", "bytes", "sha256", "capture_nonce_sha256", "location", "held"}
    body_hashes, seen_os, seen_vp, api_ids, held = set(), [], [], [], []
    for index, row in enumerate(rows, 1):
        require(type(row) is dict and set(row) == fields and type(row["ordinal"]) is int
                and row["ordinal"] == index and type(row["status"]) is int
                and type(row["bytes"]) is int and type(row["held"]) is bool,
                "browser request schema differs")
        path, cookie = row["path"], row["cookie"]
        require(type(path) is str and cookie in ("", COOKIE_OS, COOKIE_VP), "foreign browser request")
        parsed = urlsplit(path)
        require(not parsed.scheme and not parsed.netloc and not parsed.fragment, "nonlocal browser request")
        expected_location, nonce, hold = "", "", False
        if parsed.path == "/favicon.ico":
            require(not parsed.query, "favicon query differs")
            expected, status = b"", 204
        elif parsed.path == "/app/api/get_proto.php":
            query = parse_qs(parsed.query, strict_parsing=True)
            require(set(query) == {"v", "id", "r"} and query["v"] == ["2"] and query["r"] == ["7"]
                    and len(query["id"]) == 1 and query["id"][0].isdigit(), "browser API query differs")
            number = int(query["id"][0])
            require(number in (318701, 318702, 318707, 318708, 318712, 318713)
                    and cookie == COOKIE_OS, "redirect, wrong ID or profile cookie reached API")
            require(_hash(row["capture_nonce_sha256"]), "browser API lacks capture nonce")
            nonce = row["capture_nonce_sha256"]
            api_ids.append(number)
            expected, status = SEQUENCE, 200
            if number in (318707, 318708):
                expected, status = b"", 302
                expected_location = (FOREIGN_URL if number == 318707 else
                                     origin + "/app/api/get_proto.php?v=2&id=318709&r=7")
            if number == 318712:
                hold = True
                held.append(row)
        else:
            require(not parsed.query and parsed.path in [f"/{n}" for n in OS_IDS] + ["/music-sheet/fixture/"],
                    "popup, redirect target or unexpected document was requested")
            if parsed.path == "/music-sheet/fixture/":
                require(cookie in ("", COOKIE_VP), "OS cookie entered the VP profile")
                seen_vp.append(cookie)
                status = 200
            else:
                require(cookie in ("", COOKIE_OS), "VP cookie entered the OS profile")
                seen_os.append((parsed.path, cookie))
                status = HTTP_ERRORS.get(int(parsed.path[1:]), 200)
            expected = html_bytes(parsed.path, cookie)
            body_hashes.add((parsed.path, sha256(expected).hexdigest()))
        require(row["status"] == status and row["bytes"] == len(expected)
                and row["sha256"] == sha256(expected).hexdigest()
                and row["capture_nonce_sha256"] == nonce
                and row["location"] == expected_location and row["held"] == hold,
                f"browser response evidence differs: {path}")
    require(seen_os[0] == ("/318701", "") and seen_os[-1] == ("/318701", COOKIE_OS)
            and all(cookie == COOKIE_OS for _, cookie in seen_os[1:]), "OS profile was not persisted privately")
    require(seen_vp and seen_vp[0] == "" and all(c == COOKIE_VP for c in seen_vp[1:]), "VP profile was not isolated")
    require(all(number in api_ids for number in (318701, 318702, 318707, 318708, 318713))
            and len(held) == 2, "missing browser transport, redirect or pending-close evidence")
    for number in OS_IDS:
        require(any(path == f"/{number}" for path, _ in seen_os), "missing browser document request")
    return rows, body_hashes


def verify_native_receipt(window_proof, receipt_dir):
    root = Path(receipt_dir)
    require(type(window_proof) is dict and window_proof.get("schema") == "pianino.m1.window.v1"
            and window_proof.get("passed") is True and window_proof.get("closed_cleanly") is True
            and window_proof.get("physical_input") is False and window_proof.get("physical_sound") is False,
            "browser proof requires the full successful main window proof")
    receipt = strict_json(_read(root, "browser-check.json"))
    fixed = {"schema": "pianino.browser.native.v2", "passed": True,
             "installed_runtime_verified": True, "runtime_auto_installed": False,
             "live_provider_verified": False, "physical_input": False,
             "physical_sound": False, "physical_game": False, "physical_audio": False,
             "clean_exits": 4, "library_unchanged": True, "owned_browser_close_verified": True,
             "canonical_urls": [OS_URL, VP_URL], "loader_sha256": LOADER_SHA256}
    fields = set(fixed) | {"commit", "exe_sha256", "bank_sha256", "midi_sha256", "fixture_origin",
                           "runtime_version", "duration_ms", "observations", "main_observations",
                           "launches", "profiles", "files", "captures", "lifecycle"}
    require(type(receipt) is dict and set(receipt) == fields, "browser receipt schema differs")
    require(all(type(receipt[k]) is type(v) and receipt[k] == v for k, v in fixed.items()),
            "browser receipt is incomplete or overclaims acceptance")
    require(type(receipt["commit"]) is str and re.fullmatch(r"[0-9a-f]{40}", receipt["commit"])
            and receipt["commit"] == window_proof.get("commit"), "browser source commit differs")
    for key in ("exe_sha256", "bank_sha256", "midi_sha256"):
        require(_hash(receipt[key]) and receipt[key] == window_proof.get(key), f"browser {key} differs")
    require(type(receipt["duration_ms"]) is int and 0 < receipt["duration_ms"] <= 210000, "unbounded browser proof")
    version = receipt["runtime_version"]
    require(type(version) is str and re.fullmatch(r"[1-9][0-9]{1,3}\.[0-9]{1,5}\.[0-9]{1,6}\.[0-9]{1,6}", version),
            "installed WebView2 version absent")
    components = [int(n) for n in version.split(".")]
    origin = _origin(receipt["fixture_origin"])
    require(receipt["profiles"] == ["Browser/online-sequencer", "Browser/virtual-piano"], "provider profiles differ")
    rows = receipt["files"]
    require(type(rows) is list and len(rows) == len(FILES), "browser file manifest incomplete")
    file_data = {}
    for row, name in zip(rows, FILES):
        require(type(row) is dict and set(row) == {"file", "bytes", "sha256"} and row["file"] == name
                and type(row["bytes"]) is int and _hash(row["sha256"]), "browser file manifest differs")
        data = _read(root, name)
        require(row["bytes"] == len(data) and row["sha256"] == sha256(data).hexdigest(), "browser artifact mutated")
        file_data[name] = data
    for name, data in fixed_files().items():
        require(file_data[name] == data, f"browser pinned fixture differs: {name}")
    requests, response_bodies = _verify_http(strict_json(file_data["browser-http.json"]), origin)
    launches = receipt["launches"]
    require(type(launches) is list and len(launches) == 4, "browser process evidence incomplete")
    for row, kind in zip(launches, ("normal", "missing", "tampered", "restart")):
        require(type(row) is dict and set(row) == {"kind", "exe_sha256", "loader_sha256", "exit_code", "main_alive_after_browser_close", "pid"}
                and row["kind"] == kind and row["exe_sha256"] == receipt["exe_sha256"]
                and type(row["exit_code"]) is int and row["exit_code"] == 0
                and type(row["pid"]) is int and row["pid"] > 0
                and row["main_alive_after_browser_close"] is True, "browser owned process did not exit cleanly")
        digest = row["loader_sha256"]
        require((kind in ("normal", "restart") and digest == LOADER_SHA256)
                or (kind == "missing" and digest is None)
                or (kind == "tampered" and digest == TAMPERED_LOADER_SHA256), "browser loader identity differs")
    observations = receipt["observations"]
    require(type(observations) is list and len(observations) == len(STAGES), "browser native snapshots incomplete")
    seen = {}
    request_counts = 0
    for row, (name, provider, path, kind), parses in zip(observations, STAGES, PARSE_COUNTS):
        require(type(row) is dict and set(row) == {"stage", "metrics", "address", "title", "requests"}
                and row["stage"] == name and type(row["metrics"]) is list and len(row["metrics"]) == 37
                and all(type(n) is int for n in row["metrics"]), f"browser snapshot schema differs: {name}")
        m = row["metrics"]
        require(all(m[n] in (0, 1) for n in (1, 2, 4, 8, 9))
                and all(m[n] >= 0 for n in (5, 6, 11, 12, 13, 15, 36))
                and m[14] == provider and m[3] in (0, 1, 2), f"browser state domain differs: {name}")
        require(m[36] == parses, f"browser parse count differs: {name}")
        require(type(row["requests"]) is int and request_counts <= row["requests"] <= len(requests), "browser request chronology differs")
        request_counts = row["requests"]
        title = ("Online Sequencer" if provider == 1 else "Virtual Piano") + " — Pianino Studio"
        require(row["title"] == title, f"browser native provider title differs: {name}")
        expected_address = ("https://onlinesequencer.net" + path if kind == "loader" else origin + path)
        if kind == "offsite":
            expected_address = FOREIGN_URL  # The refused typed address stays in EDIT.
        require(row["address"] == expected_address, f"browser observed address differs: {name}")
        if kind == "loader":
            require(m == [2, 0, 0, 0, 1, 0, 0, -1, 0, 0, 0, 0, 1, 0, 1, 0] + [0] * 21,
                    f"browser loader failure was not isolated: {name}")
        else:
            require(m[0] == 1 and m[1] == 0 and m[16:20] == components and m[7] > 0 and m[15] > 0,
                    f"browser installed runtime/navigation absent: {name}")
            require(m[10] == HTTP_ERRORS.get(int(path[1:]) if provider == 1 else 0, 200), f"browser HTTP result differs: {name}")
            if provider == 1:
                require(m[6] == 46 and words_digest(m[20:28]) == SEQUENCE_SHA256,
                        f"browser original sequence identity differs: {name}")
            if kind == "ready":
                require(m[2] == 0 and m[3] == provider and m[4] == 0 and m[36] > 0, f"browser material not ready: {name}")
            elif kind in ("error", "offsite"):
                require(m[2] == 0 and m[3] == 0 and m[4] == 1 and m[12] > 0, f"browser rejection not visible: {name}")
            elif kind == "pending":
                require(m[2] == 1 and m[3] == 0 and m[4] == 0, f"browser pending transfer absent: {name}")
            elif kind == "stopped":
                require(m[2] == 0 and m[3] == 0 and m[4] == 0, "browser Stop did not settle")
            # HTTP error/Stop snapshots retain the last successful byte counters;
            # no stale material may be Ready, but the counters are not reset.
            if kind == "ready" or (kind in ("error", "pending") and m[10] == 200):
                digest = words_digest(m[28:36])
                cookies = (("", COOKIE_OS) if name == "os_back" else
                           ("",) if provider == 2 or name in ("os_ready", "os_explicit_capture", "os_focused")
                           else (COOKIE_OS,))
                allowed = [(cookie, html_bytes(path, cookie)) for cookie in cookies]
                matched = [body for _, body in allowed if sha256(body).hexdigest() == digest]
                require(len(matched) == 1 and m[5] == len(matched[0]) and (path, digest) in response_bodies,
                        f"browser captured DOM was not the pinned document: {name}")
                require(any(r["path"] == path and r["sha256"] == digest for r in requests[:row["requests"]]),
                        f"browser DOM predates its observed HTTP response: {name}")
                if kind == "ready":
                    expected_original = SEQUENCE if provider == 1 else matched[0]
                    require(words_digest(m[20:28]) == sha256(expected_original).hexdigest()
                            and m[6] == (46 if provider == 1 else 0), f"browser original bytes differ: {name}")
        seen[name] = row
    metric = lambda name: seen[name]["metrics"]
    for before, after in (("os_ready", "os_explicit_capture"),):
        a, b = metric(before), metric(after)
        require(b[7] == a[7] and b[15] == a[15] and b[36] == a[36] + 1
                and b[20:36] == a[20:36], "explicit browser capture did not re-read immutable content")
    require(metric("os_focused") == metric("os_explicit_capture"), "browser focus changed material")
    for before, after in (("os_focused", "os_second"), ("os_second", "os_back"),
                          ("os_back", "os_forward"), ("os_forward", "os_reload")):
        a, b = metric(before), metric(after)
        require(b[7] != a[7] and b[15] > a[15] and b[36] == a[36] + 1, "browser history/reload was not executed")
    require(metric("os_second")[8] == 1 and metric("os_back")[9] == 1, "browser history controls were not enabled")
    require(seen["os_reload"]["requests"] > seen["os_forward"]["requests"], "browser reload did not reach fixture server")
    for before, after in (("os_reload", "os_transfer"), ("vp_ready", "vp_transfer")):
        a, b = metric(before), metric(after)
        require(b[:11] == a[:11] and b[11] == a[11] + 1 and b[12:] == a[12:], "browser explicit transfer differs")
    require(metric("os_reload")[11] == 0 and metric("vp_ready")[11] == 0
            and metric("os_cookie_restored")[11] == 0, "browser auto-transferred material")
    previous = metric("os_transfer")
    for name in ("os_challenge", "os_403", "os_429", "os_503", "os_offsite", "os_api_offsite", "os_api_cross_id", "os_wrong_id"):
        current = metric(name)
        require(current[11] == 1 and current[12] > previous[12], f"missing typed browser refusal: {name}")
        previous = current
    require(seen["os_offsite"]["requests"] == seen["os_503"]["requests"]
            and metric("os_offsite")[7] == metric("os_503")[7], "offsite typed URL was navigated")
    require(metric("os_popup")[13] >= 1 and metric("os_popup")[11] == 1, "page popup was not blocked")
    require(metric("os_stopped")[15] > metric("os_slow_pending")[15]
            and metric("os_stopped")[11] == 1 and metric("os_close_pending")[11] == 1,
            "browser Stop or pending close imported material")
    require(metric("os_cookie_restored")[12] == 0 and metric("os_cookie_restored")[36] == 1,
            "browser restart reused stale pending state")
    main = receipt["main_observations"]
    require(type(main) is list and len(main) == len(MAIN_STAGES), "main preservation evidence incomplete")
    main_fields = {"stage", "notes", "bytes", "sha256", "dirty", "position", "audio", "save_count", "library_count",
                   "material_open", "material_loading", "material_ready", "material_error", "native_notes", "keyboard_notes",
                   "original_bytes", "original_sha256", "provider", "item_id", "preview_position"}
    baseline = None
    for row, stage in zip(main, MAIN_STAGES):
        require(type(row) is dict and set(row) == main_fields and row["stage"] == stage, "main preservation schema differs")
        require(all(type(value) is int for key, value in row.items() if key not in ("stage", "sha256", "original_sha256")),
                "main metrics must be integers")
        require(1 <= row["notes"] <= 100000 and row["bytes"] > 0 and row["sha256"] == receipt["midi_sha256"]
                and all(row[key] == 0 for key in ("dirty", "position", "audio", "save_count"))
                and row["library_count"] in (-1, 0) and row["preview_position"] == -1, "browser changed music or started playback/save")
        identity = (row["notes"], row["bytes"], row["sha256"])
        if baseline is None:
            baseline = identity
        require(identity == baseline, "main document changed during browser operation")
        if stage in ("initial", "loader_missing", "loader_tampered"):
            require(row["material_open"] == 0 and row["material_ready"] == 0 and row["original_bytes"] == -1
                    and row["original_sha256"] is None and row["item_id"] == -1, "browser loaded material without transfer")
        else:
            provider = 2 if stage in ("after_vp_transfer", "final") else 1
            original = SEQUENCE if provider == 1 else html_bytes("/music-sheet/fixture/", "")
            require(row["material_open"] == 1 and row["material_loading"] == 0 and row["material_ready"] == 1
                    and row["material_error"] == 0 and row["library_count"] == 0
                    and row["provider"] == provider and row["original_bytes"] == len(original)
                    and row["item_id"] == (318702 if provider == 1 else -1)
                    and row["original_sha256"] == sha256(original).hexdigest(), "main accepted wrong browser material")
            require(row["native_notes"] == (2 if provider == 1 else 3)
                    and row["keyboard_notes"] == (2 if provider == 1 else 3), "prepared browser notes differ")
    from browser_lifecycle import verify as verify_lifecycle
    lifecycle = verify_lifecycle(receipt, requests, root, baseline)
    captures = receipt["captures"]
    require(type(captures) is list and len(captures) == len(FRAMES), "browser screenshots incomplete")
    require(len({row.get("sha256") for row in captures if type(row) is dict}) == len(FRAMES),
            "browser screenshots were reused across distinct states")
    for row, (name, stage) in zip(captures, FRAMES.items()):
        require(type(row) is dict and set(row) == {"file", "stage", "method", "width", "height", "dpi", "sha256", "pixels"}
                and row["file"] == name and row["stage"] == stage and row["method"] in CAPTURE_METHODS
                and type(row["width"]) is int and type(row["height"]) is int and (row["width"], row["height"]) == FRAME_SIZE
                and type(row["dpi"]) is int and row["dpi"] == 96, "browser screenshot schema differs")
        data = _read(root, name)
        width, height, rgb = png_pixels(data)
        pixels = pixel_evidence(rgb, width, height)
        require(row["sha256"] == sha256(data).hexdigest() and row["pixels"] == pixels
                and all(type(v) is int for v in row["pixels"].values()), "browser image evidence mutated")
        require(pixels["colors"] >= 4 and pixels["nonblack"] > pixels["sampled"] // 2, "browser image is blank")
        if not stage.startswith("loader_"):
            require(pixels["fixture_light"] > 200 and pixels["fixture_accent"] > 80,
                    "browser image lacks the actual rendered WebView2 fixture")
    return dict(native_ui_verified=True, native_snapshots=len(STAGES), main_snapshots=len(MAIN_STAGES),
                rendered_windows=len(FRAMES), receipt_files=len(FILES), clean_exits=4,
                installed_runtime_version=version, loader_sha256=LOADER_SHA256,
                loopback_navigation_verified=True, explicit_transfer_verified=True,
                cookie_profile_isolation_verified=True, challenge_http_redirect_refusal_verified=True,
                pending_stop_close_verified=True, loader_failure_isolated_verified=True,
                live_provider_verified=False, runtime_auto_installed=False,
                physical_input_verified=False, physical_sound_verified=False, **lifecycle)


def _self_test_fixture(root):
    """Synthetic validator inputs only; never emitted as Windows acceptance."""
    origin = "http://127.0.0.1:45678"
    proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                 physical_input=False, physical_sound=False, commit="a" * 40,
                 exe_sha256="b" * 64, midi_sha256="c" * 64, bank_sha256="d" * 64)
    receipt = dict(
        schema="pianino.browser.native.v2", passed=True, installed_runtime_verified=True,
        runtime_auto_installed=False, live_provider_verified=False, physical_input=False,
        physical_sound=False, physical_game=False, physical_audio=False, clean_exits=4,
        library_unchanged=True, owned_browser_close_verified=True,
        canonical_urls=[OS_URL, VP_URL], loader_sha256=LOADER_SHA256,
        commit=proof["commit"], exe_sha256=proof["exe_sha256"], midi_sha256=proof["midi_sha256"],
        bank_sha256="d" * 64, fixture_origin=origin, runtime_version="140.0.3485.54", duration_ms=24000,
        profiles=["Browser/online-sequencer", "Browser/virtual-piano"], observations=[], main_observations=[],
        launches=[dict(kind=kind, exe_sha256=proof["exe_sha256"], loader_sha256=digest, exit_code=0,
                       main_alive_after_browser_close=True, pid=1001 + index) for index, (kind, digest) in enumerate(
                  (("normal", LOADER_SHA256), ("missing", None), ("tampered", TAMPERED_LOADER_SHA256), ("restart", LOADER_SHA256)))],
        files=[], captures=[])
    requests = []
    def request(path, cookie, body, status=200, nonce="", location="", held=False):
        requests.append(dict(ordinal=len(requests) + 1, path=path, cookie=cookie, status=status,
                             bytes=len(body), sha256=sha256(body).hexdigest(),
                             capture_nonce_sha256=nonce, location=location, held=held))
    old = None
    unchanged = {"os_explicit_capture", "os_focused", "os_transfer", "os_offsite", "os_stopped", "vp_transfer"}
    for (stage, provider, path, kind), parses in zip(STAGES, PARSE_COUNTS):
        if kind == "loader":
            metrics = [2, 0, 0, 0, 1, 0, 0, -1, 0, 0, 0, 0, 1, 0, 1, 0] + [0] * 21
        else:
            fresh = stage in ("os_ready", "vp_ready", "os_cookie_restored")
            metrics = [0] * 37 if fresh else list(old)
            metrics[0], metrics[1], metrics[2] = 1, 0, int(kind == "pending")
            metrics[3], metrics[4] = (provider if kind == "ready" else 0), int(kind in ("error", "offsite"))
            metrics[14], metrics[16:20], metrics[36] = provider, [140, 0, 3485, 54], parses
            if fresh:
                metrics[7], metrics[15] = 1, 1
            elif stage not in unchanged:
                metrics[7] += 1
                metrics[15] += 1
            if stage == "os_stopped":
                metrics[15] += 1
            metrics[8] = int(not fresh)
            metrics[9] = int(stage == "os_back")
            if stage in unchanged:
                metrics[8:10] = old[8:10]
            metrics[10] = HTTP_ERRORS.get(int(path[1:]) if provider == 1 else 0, 200)
            if stage in ("os_transfer", "vp_transfer"):
                metrics[11] += 1
            if kind in ("error", "offsite"):
                metrics[12] += 1
            if stage == "os_popup":
                metrics[13] += 1
            if stage not in unchanged:
                cookie = "" if stage in ("os_ready", "vp_ready") else COOKIE_OS
                body = html_bytes(path, cookie)
                request(path, cookie, body, metrics[10])
                if metrics[10] == 200:
                    metrics[5] = len(body)
                    metrics[28:36] = digest_words(sha256(body).hexdigest())
            if provider == 1:
                metrics[6], metrics[20:28] = 46, digest_words(SEQUENCE_SHA256)
                if ((kind == "ready" and stage not in ("os_focused", "os_transfer"))
                        or stage in ("os_api_offsite", "os_api_cross_id") or kind == "pending"):
                    number = int(path[1:])
                    status, body, location = 200, SEQUENCE, ""
                    if number in (318707, 318708):
                        status, body = 302, b""
                        location = FOREIGN_URL if number == 318707 else origin + "/app/api/get_proto.php?v=2&id=318709&r=7"
                    request(f"/app/api/get_proto.php?v=2&id={number}&r=7", COOKIE_OS, body, status,
                            sha256(str(len(requests)).encode()).hexdigest(), location, kind == "pending")
            else:
                metrics[6] = 0
                metrics[20:28] = metrics[28:36]
        address = ("https://onlinesequencer.net" + path if kind == "loader" else
                   FOREIGN_URL if kind == "offsite" else origin + path)
        receipt["observations"].append(dict(stage=stage, metrics=metrics, address=address,
                                            title=("Online Sequencer" if provider == 1 else "Virtual Piano") + " — Pianino Studio",
                                            requests=len(requests)))
        old = metrics
    for stage in MAIN_STAGES:
        ready = stage not in ("initial", "loader_missing", "loader_tampered")
        provider = (2 if stage in ("after_vp_transfer", "final") else 1) if ready else 0
        original = SEQUENCE if provider == 1 else html_bytes("/music-sheet/fixture/", "")
        receipt["main_observations"].append(dict(
            stage=stage, notes=2, bytes=96, sha256=proof["midi_sha256"], dirty=0, position=0, audio=0,
            save_count=0, library_count=0 if ready else -1, material_open=int(ready), material_loading=0,
            material_ready=int(ready), material_error=0, native_notes=(2 if provider == 1 else 3) if ready else -1,
            keyboard_notes=(2 if provider == 1 else 3) if ready else -1, original_bytes=len(original) if ready else -1,
            original_sha256=sha256(original).hexdigest() if ready else None, provider=provider, preview_position=-1))
        receipt["main_observations"][-1]["item_id"] = 318702 if provider == 1 else -1
    from browser_lifecycle import test_fixture as lifecycle_test_fixture
    lifecycle_test_fixture(receipt, requests, root, request)
    files = fixed_files()
    files["browser-http.json"] = json_bytes(dict(schema="pianino.browser.http.v1", origin=origin,
                                                requests=requests, forbidden_requests=0))
    for name, data in files.items():
        (root / name).write_bytes(data)
        receipt["files"].append(dict(file=name, bytes=len(data), sha256=sha256(data).hexdigest()))
    for index, (name, stage) in enumerate(FRAMES.items()):
        width, height = FRAME_SIZE
        palette = (VIEWPORT_COLORS[0], VIEWPORT_COLORS[1], (90 + index, 100, 120), (170, 180, 190))
        line = b"".join(bytes(palette[(x // 120) % 4]) for x in range(width))
        rgb = line * height
        data = png_bytes(width, height, rgb)
        (root / name).write_bytes(data)
        receipt["captures"].append(dict(file=name, stage=stage, method=CAPTURE_METHODS[0], width=width, height=height,
                                         dpi=96, sha256=sha256(data).hexdigest(), pixels=pixel_evidence(rgb, width, height)))
    return proof, receipt


def self_test():
    require(len(SEQUENCE) == 46 and sha256(SEQUENCE).hexdigest() == SEQUENCE_SHA256, "sequence pin differs")
    require(len(STAGES) == 25 and len(PARSE_COUNTS) == 25, "browser stage count differs")
    mutations = 0
    with tempfile.TemporaryDirectory(prefix="browser-receipt-self-test-") as temporary:
        root = Path(temporary)
        proof, receipt = _self_test_fixture(root)
        def accept(value):
            (root / "browser-check.json").write_bytes(json_bytes(value))
            return verify_native_receipt(proof, root)
        result = accept(receipt)
        require(result["native_snapshots"] == 25 and result["rendered_windows"] == 6, "browser summary differs")
        # Environment creation may complete before Stop while its controller
        # completion is still queued. Either real late callback must be rejected.
        late_controller = copy.deepcopy(receipt)
        late_controller["lifecycle"]["observations"][1]["metrics"][39:41] = [2, 1]
        accept(late_controller)
        def reject(mutator, expected_error=None):
            nonlocal mutations
            wrong = copy.deepcopy(receipt)
            mutator(wrong)
            try:
                accept(wrong)
            except (ValueError, KeyError, TypeError) as error:
                if expected_error is not None:
                    require(expected_error in str(error), "browser mutation failed at the wrong independent gate")
                mutations += 1
                return
            raise AssertionError("altered browser evidence was accepted")
        for key in ("installed_runtime_verified", "runtime_auto_installed", "live_provider_verified", "physical_input",
                    "physical_sound", "physical_game", "physical_audio", "passed", "library_unchanged", "owned_browser_close_verified"):
            reject(lambda p, key=key: p.update({key: not p[key]}))
        for key in ("commit", "exe_sha256", "bank_sha256", "midi_sha256", "loader_sha256"):
            reject(lambda p, key=key: p.update({key: "f" * len(p[key])}))
        for mutation in (
            lambda p: p.update(runtime_version=""), lambda p: p.update(runtime_version="140.0.3485.55"),
            lambda p: p.update(fixture_origin="https://onlinesequencer.net"),
            lambda p: p.update(clean_exits=2), lambda p: p.update(clean_exits=True),
            lambda p: p.update(duration_ms=True), lambda p: p.update(profiles=["Browser/shared"]),
            lambda p: p["canonical_urls"].reverse(), lambda p: p["observations"].pop(),
            lambda p: p["observations"].reverse(), lambda p: p["main_observations"].pop(),
            lambda p: p["captures"].pop(), lambda p: p["files"].pop(), lambda p: p["launches"].pop(),
            lambda p: p["files"][0].update(file="../browser-fixtures.json"),
            lambda p: p["launches"][1].update(loader_sha256=LOADER_SHA256),
            lambda p: p["launches"][2].update(loader_sha256="0" * 64),
            lambda p: p["captures"][1].update(sha256=p["captures"][0]["sha256"]),
        ):
            reject(mutation)
        for index in range(len(STAGES)):
            reject(lambda p, i=index: p["observations"][i].update(stage="missing"))
            reject(lambda p, i=index: p["observations"][i].update(address=FOREIGN_URL + "/wrong"))
            for metric in range(37):
                reject(lambda p, i=index, m=metric: p["observations"][i]["metrics"].__setitem__(m, bool(p["observations"][i]["metrics"][m])))
            for metric in (0, 3, 14, 16, 20, 36):
                reject(lambda p, i=index, m=metric: p["observations"][i]["metrics"].__setitem__(m, p["observations"][i]["metrics"][m] + 3))
        for index in range(len(MAIN_STAGES)):
            for key in ("notes", "bytes", "dirty", "position", "audio", "save_count", "item_id"):
                reject(lambda p, i=index, k=key: p["main_observations"][i].update({k: p["main_observations"][i][k] + 1}))
            reject(lambda p, i=index: p["main_observations"][i].update(sha256="e" * 64))
        for key in ("previous_browser_exited", "terminated_browser_exited"):
            reject(lambda p, key=key: p["lifecycle"].update({key: False}))
        for key in ("previous_main_pid", "restart_main_pid", "terminated_browser_pid"):
            reject(lambda p, key=key: p["lifecycle"].update({key: p["lifecycle"][key] + 1}))
        reject(lambda p: p["lifecycle"].update(previous_browser_pids=[2001, 2001]))
        reject(lambda p: p["lifecycle"]["observations"].pop())
        reject(lambda p: p["lifecycle"]["captures"].pop())
        for index in range(6):
            reject(lambda p, i=index: p["lifecycle"]["observations"][i].update(address=FOREIGN_URL))
            reject(lambda p, i=index: p["lifecycle"]["observations"][i].update(retry_enabled=False))
            for metric in (0, 3, 11, 14, 37):
                reject(lambda p, i=index, m=metric: p["lifecycle"]["observations"][i]["metrics"].__setitem__(m, p["lifecycle"]["observations"][i]["metrics"][m] + 1))
        reject(lambda p: p["lifecycle"]["observations"][1]["metrics"].__setitem__(40, 0))
        reject(lambda p: p["lifecycle"]["observations"][3]["metrics"].__setitem__(41, 6))
        reject(lambda p: p["lifecycle"]["observations"][4].update(hwnd=9999))
        reject(lambda p: p["lifecycle"]["main_observations"][1].update(dirty=1))
        # Recomputing a manifest hash cannot turn changed fixtures/logs into
        # accepted evidence. These are independent semantic checks.
        for name in FILES:
            path = root / name
            original = path.read_bytes()
            changed = original + b" "
            path.write_bytes(changed)
            def change_manifest(p, name=name, changed=changed):
                row = next(row for row in p["files"] if row["file"] == name)
                row.update(bytes=len(changed), sha256=sha256(changed).hexdigest())
            if name != "browser-http.json":
                reject(change_manifest)
            path.write_bytes(original)
        path = root / "browser-http.json"
        original = path.read_bytes()
        http = strict_json(original)
        changes = [lambda p: p.update(forbidden_requests=1),
                   lambda p: p["requests"].pop(),
                   lambda p: p["requests"][0].update(cookie=COOKIE_OS),
                   lambda p: p["requests"][1].update(capture_nonce_sha256=""),
                   lambda p: next(row for row in p["requests"] if row["path"] == "/music-sheet/fixture/").update(cookie=COOKIE_OS),
                   lambda p: next(row for row in p["requests"] if row["status"] == 302).update(status=200),
                   lambda p: next(row for row in p["requests"] if row["held"]).update(held=False)]
        for mutation in changes:
            changed = copy.deepcopy(http)
            mutation(changed)
            data = json_bytes(changed)
            path.write_bytes(data)
            reject(lambda p, data=data: p["files"][-1].update(bytes=len(data), sha256=sha256(data).hexdigest()))
        # The first actual Runtime 131 proof lost the cookie after closing and
        # reopening OS. Keep this exact failure independent of body hashing:
        # the otherwise valid response really echoes an empty incoming cookie.
        changed = copy.deepcopy(http)
        reopened = next(row for row in reversed(changed["requests"]) if row["path"] == "/318701")
        empty_cookie_body = html_bytes("/318701", "")
        reopened.update(cookie="", bytes=len(empty_cookie_body), sha256=sha256(empty_cookie_body).hexdigest())
        data = json_bytes(changed)
        path.write_bytes(data)
        reject(lambda p: p["files"][-1].update(bytes=len(data), sha256=sha256(data).hexdigest()),
               "OS profile was not persisted privately")
        path.write_bytes(original)
        for name in FRAMES:
            path = root / name
            original = path.read_bytes()
            path.write_bytes(original[:-1])
            reject(lambda p: None)
            path.write_bytes(original)
        name = next(iter(FRAMES))
        path = root / name
        original = path.read_bytes()
        rgb = bytes(FRAME_SIZE[0] * FRAME_SIZE[1] * 3)
        black = png_bytes(*FRAME_SIZE, rgb)
        path.write_bytes(black)
        reject(lambda p: p["captures"][0].update(sha256=sha256(black).hexdigest(), pixels=pixel_evidence(rgb, *FRAME_SIZE)))
        path.write_bytes(original)
        accept(receipt)
    print(f"BROWSER_RECEIPT_SELF_TEST_PASS 25 base + 6 lifecycle snapshots, 8 + 3 main snapshots, 6 + 3 frames, 5 files; {mutations} rejected mutations; no native acceptance")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path, nargs="?")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
    elif args.receipt:
        path = args.receipt.resolve(strict=True)
        proof = strict_json(path.read_bytes())
        print(json.dumps(verify_native_receipt(proof, path.parent), ensure_ascii=False, indent=2))
    else:
        parser.error("provide window-check.json or use --self-test")


if __name__ == "__main__":
    main()
