#!/usr/bin/env python3
"""Strict T21 native-window evidence for the exact tested portable package."""
from hashlib import sha256
from pathlib import Path
import re
import struct
import tempfile
import zlib


EXPECTED = (
    ("Notifications startup profile accepted", 19, 0),
    ("Notifications startup history empty", 0, 0),
    ("Notifications default popup mask", 8, 7),
    ("Notifications default history mask", 9, 135),
    ("Notifications default sound off", 12, 0),
    ("Notifications default quiet on", 13, 1),
    ("Notifications idle timer absent", 14, 0),
    ("Notifications fifty loads and selections stay out of history", 0, 0),
    ("Notifications fifty loads and selections show no popup", 5, 0),
    ("Notifications repeated error has one entry", 0, 1),
    ("Notifications repeated error has one unread entry", 1, 1),
    ("Notifications repeated error increments count", 35, 2),
    ("Notifications error popup visible", 5, 1),
    ("Notifications fixture emits no physical beep", 17, 0),
    ("Notifications background context hides popup", 5, 0),
    ("Notifications owner focus is ready before center", 44, 1),
    ("Notifications bell opens center", 6, 1),
    ("Notifications center delivers owner focus loss", 44, 0),
    ("Notifications opening center marks entries read", 1, 0),
    ("Notifications center searches source and message", 29, 1),
    ("Notifications update joins ordinary history", 0, 2),
    ("Notifications update action pending", 30, 1),
    ("Notifications clear retains only update", 0, 1),
    ("Notifications clear retains update action", 30, 1),
    ("Notifications typed action opens settings", 7, 1),
    ("Notifications typed action closes center", 6, 0),
    ("Notifications typed action queue drains", 15, 0),
    ("Notifications edit changes only popup draft", 21, 6),
    ("Notifications applied popup mask unchanged during edit", 8, 7),
    ("Notifications reset restores popup defaults in draft", 21, 7),
    ("Notifications cancel closes settings", 7, 0),
    ("Notifications history capped at one hundred", 0, 100),
    ("Notifications bounded history preserves update", 30, 1),
    ("Notifications center exposes bounded history", 29, 100),
    ("Notifications settings reopened for save", 7, 1),
    ("Notifications all eight categories available", 28, 8),
)
EXPECTED += tuple(
    (f"Notifications popup category {i} toggles in draft", 21, value)
    for i, value in enumerate((6, 4, 0, 8, 24, 56, 120, 248))
)
EXPECTED += tuple(
    (f"Notifications history category {i} preserves update rule", 22, value)
    for i, value in enumerate((134, 134, 130, 138, 154, 186, 250, 122))
)
EXPECTED += (
    ("Notifications sound can be enabled in draft", 25, 1),
    ("Notifications quiet can be disabled in draft", 26, 0),
    ("Notifications corner cycles through all choices", 23, 3),
    ("Notifications duration accepts mouse and focused Enter", 24, 7),
    ("Notifications changed settings remain a draft", 27, 1),
    ("Notifications Save closes settings", 7, 0),
    ("Notifications one successful explicit Save", 32, 1),
    ("Notifications enabled sound still emits no physical beep in CI", 17, 0),
    ("Notifications restart restores popup mask", 8, 248),
    ("Notifications restart restores history mask", 9, 122),
    ("Notifications restart restores corner", 10, 3),
    ("Notifications restart restores duration", 11, 7),
    ("Notifications restart restores sound choice", 12, 1),
    ("Notifications restart restores quiet choice", 13, 0),
    ("Notifications restart emits no physical beep", 17, 0),
    ("Notifications corrupt source refuses stale draft Save", 33, 1),
    ("Notifications refused Save leaves settings open", 7, 1),
    ("Notifications refused Save records no success", 32, 0),
    ("Notifications reopening reports corrupt source", 19, 1),
    ("Notifications corrupt source disables Save", 34, 0),
)

FRAMES = {
    "notifications-toast.png": (368, 148),
    "notifications-center-compact.png": (560, 490),
    "notifications-center-bounded.png": (800, 620),
    "notifications-settings-compact.png": (560, 490),
    "notifications-settings-wide.png": (800, 620),
    "notifications-settings-refused.png": (560, 490),
}
FOREIGN = '{ "nested" : [ 1, true, {"label":"\\u0041"} ], "ratio":1.20e+2 }'
PNG = b"\x89PNG\r\n\x1a\n"


def profile_fixtures():
    source = ('{"ForeignPanel":' + FOREIGN
              + ',"NoticePopupMask3187":263,"NoticeHistoryMask3187":647}\n')
    saved = ('{\n  "ForeignPanel": ' + FOREIGN + ',\n'
             '  "NoticePopupMask3187": 504,\n'
             '  "NoticeHistoryMask3187": 634,\n'
             '  "NoticeCorner3187": 3,\n'
             '  "NoticeSeconds3187": 7,\n'
             '  "NoticeSound3187": true,\n'
             '  "NoticeQuietDuringPlayback3187": false\n}\n')
    return {
        "notifications-source-profile.json": source.encode("ascii"),
        "notifications-saved-profile.json": saved.encode("ascii"),
        "notifications-corrupt-profile.json": b'{"NoticePopupMask3187":',
    }


def fixed_evidence():
    source, saved, corrupt = profile_fixtures().values()
    return {
        "schema": "pianino.notifications.native.v1", "synthetic_context": True,
        "physical_input": False, "physical_sound": False,
        "physical_game": False, "physical_audio": False,
        "source_profile_sha256": sha256(source).hexdigest(),
        "saved_profile_sha256": sha256(saved).hexdigest(),
        "corrupt_profile_sha256": sha256(corrupt).hexdigest(),
        "reset_cancel_preserved": True, "foreign_values_preserved": True,
        "upper_masks_preserved": True, "saved_and_restarted": True,
        "corrupt_source_preserved": True, "toast_focus_preserved": True,
        "typed_action_navigation_only": True, "clean_exits": 2, "passed": True,
    }


def _png_dimensions(data):
    """Reject truncation or corrupt chunks without an optional imaging library."""
    if not data.startswith(PNG) or len(data) > 16 * 1024 * 1024:
        raise ValueError("invalid notification PNG")
    at = 8
    dimensions = None
    has_pixels = False
    while at + 12 <= len(data):
        size = struct.unpack_from(">I", data, at)[0]
        end = at + 12 + size
        if end > len(data):
            raise ValueError("truncated notification PNG")
        kind = data[at + 4:at + 8]
        body = data[at + 8:end - 4]
        crc = struct.unpack_from(">I", data, end - 4)[0]
        if zlib.crc32(kind + body) & 0xffffffff != crc:
            raise ValueError("notification PNG checksum differs")
        if dimensions is None:
            if kind != b"IHDR" or size != 13:
                raise ValueError("missing notification PNG header")
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">IIBBBBB", body)
            if (width <= 0 or height <= 0 or depth != 8 or color not in (2, 6)
                    or compression != 0 or filtering != 0 or interlace != 0):
                raise ValueError("unexpected notification PNG format")
            dimensions = width, height
        elif kind == b"IHDR":
            raise ValueError("duplicate notification PNG header")
        if kind == b"IDAT":
            has_pixels |= size > 0
        if kind == b"IEND":
            if size != 0 or end != len(data) or not has_pixels:
                raise ValueError("incomplete notification PNG")
            return dimensions
        at = end
    raise ValueError("missing notification PNG end")


def verify_native_receipt(proof, frame_root):
    """Validate exact observations, fixture bytes and owned-window captures."""
    frame_root = Path(frame_root)
    if (proof.get("schema") != "pianino.m1.window.v1"
            or proof.get("passed") is not True
            or proof.get("closed_cleanly") is not True
            or proof.get("physical_input") is not False
            or proof.get("physical_sound") is not False
            or re.fullmatch(r"[0-9a-f]{40}", str(proof.get("commit", ""))) is None
            or re.fullmatch(r"[0-9a-f]{64}", str(proof.get("exe_sha256", ""))) is None):
        raise ValueError("missing successful exact-source native window receipt")
    notice = proof.get("notifications")
    fixed = fixed_evidence()
    if (not isinstance(notice, dict)
            or set(notice) != set(fixed) | {"checks", "captures"}
            or any(type(notice[key]) is not type(value) or notice[key] != value
                   for key, value in fixed.items())):
        raise ValueError("notification evidence is incomplete or overclaims acceptance")
    checks = notice["checks"]
    if not isinstance(checks, list) or len(checks) != len(EXPECTED):
        raise ValueError("incomplete notification native checks")
    for row, (step, metric, value) in zip(checks, EXPECTED):
        if (not isinstance(row, dict) or set(row) != {"step", "metric", "value"}
                or row["step"] != step or type(row["metric"]) is not int
                or row["metric"] != metric or type(row["value"]) is not int
                or row["value"] != value):
            raise ValueError(f"notification native check differs: {step}")
    for name, expected in profile_fixtures().items():
        if (frame_root / name).read_bytes() != expected:
            raise ValueError(f"notification profile bytes differ: {name}")
    captures = notice["captures"]
    fields = {"file", "width", "height", "dpi", "state", "capture", "sha256",
              "colors", "nonblack", "bright", "sampled"}
    if not isinstance(captures, list) or len(captures) != len(FRAMES):
        raise ValueError("incomplete notification window captures")
    for row, (name, dimensions) in zip(captures, FRAMES.items()):
        if not isinstance(row, dict) or set(row) != fields:
            raise ValueError("notification capture schema differs")
        if (row["file"] != name or row["state"] != "Ready"
                or row["capture"] != "PrintWindow/PW_CLIENTONLY"
                or any(type(row[key]) is not int for key in
                       ("width", "height", "dpi", "colors", "nonblack", "bright", "sampled"))
                or (row["width"], row["height"]) != dimensions or row["dpi"] != 96
                or row["colors"] < 8 or row["nonblack"] < 100 or row["bright"] < 10
                or row["colors"] > row["sampled"]
                or not row["bright"] <= row["nonblack"] <= row["sampled"]):
            raise ValueError(f"notification capture differs: {name}")
        data = (frame_root / name).read_bytes()
        if sha256(data).hexdigest() != row["sha256"] or _png_dimensions(data) != dimensions:
            raise ValueError(f"notification frame bytes differ: {name}")
    return {
        "native_ui_verified": True, "native_checks": len(EXPECTED),
        "rendered_windows": len(FRAMES), "profile_save_restart_verified": True,
        "legacy_values_preserved": True, "physical_input_verified": False,
        "physical_sound_verified": False,
    }


def _fixture_png(width, height):
    def chunk(kind, body):
        return (struct.pack(">I", len(body)) + kind + body
                + struct.pack(">I", zlib.crc32(kind + body) & 0xffffffff))

    pixels = (b"\0" + b"\x10\x20\x30" * width) * height
    return (PNG + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def self_test():
    import copy

    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        # Synthetic validator inputs only; these are never presented as
        # production screenshots or a successful Windows execution.
        notice = fixed_evidence()
        notice["checks"] = [dict(step=s, metric=m, value=v) for s, m, v in EXPECTED]
        notice["captures"] = []
        proof = dict(schema="pianino.m1.window.v1", passed=True, closed_cleanly=True,
                     commit="a" * 40, exe_sha256="b" * 64,
                     physical_input=False, physical_sound=False, notifications=notice)
        for name, data in profile_fixtures().items():
            (root / name).write_bytes(data)
        for name, (width, height) in FRAMES.items():
            data = _fixture_png(width, height)
            (root / name).write_bytes(data)
            notice["captures"].append(dict(
                file=name, width=width, height=height, dpi=96, state="Ready",
                capture="PrintWindow/PW_CLIENTONLY", sha256=sha256(data).hexdigest(),
                colors=9, nonblack=101, bright=11, sampled=200,
            ))
        result = verify_native_receipt(proof, root)
        assert result["native_checks"] == 72
        assert result["physical_input_verified"] is False
        mutations = (
            lambda p: p.update(schema="pianino.p09.window.v1"),
            lambda p: p.update(commit=""),
            lambda p: p.update(physical_input=True),
            lambda p: p["notifications"].update(synthetic_context=False),
            lambda p: p["notifications"].update(physical_sound=True),
            lambda p: p["notifications"].update(clean_exits=1),
            lambda p: p["notifications"].update(saved_and_restarted=1),
            lambda p: p["notifications"].update(upper_masks_preserved=False),
            lambda p: p["notifications"].update(extra="untrusted field"),
            lambda p: p["notifications"].update(saved_profile_sha256="0" * 64),
            lambda p: p["notifications"]["checks"].pop(),
            lambda p: p["notifications"]["checks"][0].update(value=True),
            lambda p: p["notifications"]["checks"][1].update(value=123),
            lambda p: p["notifications"]["captures"].pop(),
            lambda p: p["notifications"]["captures"][1].update(file="notifications-toast.png"),
            lambda p: p["notifications"]["captures"][0].update(capture="desktop"),
            lambda p: p["notifications"]["captures"][0].update(dpi=120),
            lambda p: p["notifications"]["captures"][0].update(sha256="0" * 64),
        )
        for mutate in mutations:
            wrong = copy.deepcopy(proof)
            mutate(wrong)
            try:
                verify_native_receipt(wrong, root)
            except ValueError:
                pass
            else:
                raise AssertionError("accepted altered notification proof")
        for name, data in profile_fixtures().items():
            (root / name).write_bytes(data + b" ")
            try:
                verify_native_receipt(proof, root)
            except ValueError:
                pass
            else:
                raise AssertionError("accepted altered notification profile bytes")
            (root / name).write_bytes(data)
        name = next(iter(FRAMES))
        data = (root / name).read_bytes()[:-5]
        (root / name).write_bytes(data)
        notice["captures"][0]["sha256"] = sha256(data).hexdigest()
        try:
            verify_native_receipt(proof, root)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted truncated notification PNG with matching digest")
    print("NOTIFICATIONS_RECEIPT_SELF_TEST_PASS")


if __name__ == "__main__":
    self_test()
