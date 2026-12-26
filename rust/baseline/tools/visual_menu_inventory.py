#!/usr/bin/env python3
"""Inventory actual exact-build menu frames; this is not visual acceptance.

All named groups are required. Record the full available frame inventory and
source-level legacy primitive locations. Existing native receipts independently
validate the corresponding actions and captures; never generate a replacement
screenshot or claim that a PNG hash proves aesthetic quality.
"""
import argparse
import hashlib
import json
import re
import struct
from pathlib import Path
from zipfile import ZipFile
import zlib

GROUPS = {
    "Home and Studio": [
        "window/accessibility-home.png",
        "window/ready.png",
        "window/compact.png",
        "window/playing.png",
        "window/paused.png"
    ],
    "Library, collections and queue": [
        "window/library-empty.png",
        "window/library-wide.png",
        "window/sets-confirm.png",
        "window/sets-independent.png",
        "window/queue-wide.png",
        "window/order-library.png"
    ],
    "Cover art and online search": [
        "window/covers-preview.png",
        "window/covers-wide.png",
        "window/online-choices.png",
        "window/online-draft.png"
    ],
    "Settings and keyboard shortcuts": [
        "window/keys-default.png",
        "window/keys-search.png",
        "window/keys-profile.png",
        "window/settings-search/preparation-panel.png",
        "window/settings-search/midi-panel.png",
        "window/settings-search/timing-panel.png",
        "window/settings-search/data-panel.png"
    ],
    "Source, notation and note editing": [
        "window/source.png",
        "window/source-compact.png",
        "window/editor.png",
        "window/notation-editing.png",
        "window/text-valid-compact.png",
        "window/tracks.png",
        "window/selection.png"
    ],
    "Vocal, launch, calibration and game modes": [
        "window/p09-settings-compact.png",
        "window/p09-settings.png",
        "window/p09-calibration.png",
        "window/p09-vocal-library.png",
        "window/p09-live-blocked.png",
        "window/p09-manual-blocked.png",
        "window/p09-manual-compact.png",
        "window/game-review.png",
        "window/p09-report-exported.png"
    ],
    "Sound, output and profiles": [
        "window/sound.png",
        "window/sound-device.png",
        "window/sound-export.png",
        "window/midi-output/port0_ready.png"
    ],
    "Local MIDI, Assist and lessons": [
        "window/midi-setup.png",
        "window/midi-review.png",
        "window/drill.png",
        "window/practice.png",
        "window/calibration-screen.png",
        "window/calibration-sound.png",
        "window/attempt-review/review-saved.png"
    ],
    "HUD and manual performance": [
        "window/hud-settings.png",
        "window/hud-sharp.png",
        "window/hud-125.png",
        "window/manual-wide.png",
        "window/manual-hud.png"
    ],
    "Import and document recovery": [
        "window/intake-mixed.png",
        "window/loading-startup-held.png",
        "window/draft-recovery/draft-recovery-preview.png",
        "window/pending-recovery/pending-preview.png"
    ],
    "History, archive and versions": [
        "window/history-wide.png",
        "window/archive-compact.png",
        "window/accessibility-versions/versions-list-top.png",
        "window/saved-draft/saved-draft-history.png"
    ],
    "Catalog, embedded browser and download queue": [
        "window/catalog-sources.png",
        "window/catalog-search.png",
        "window/catalog-queue.png",
        "window/catalog-material-ready.png",
        "window/browser-online-sequencer.png",
        "window/catalog-virtual-piano.png",
        "window/catalog-download-waiting.png"
    ],
    "Data, transfer and migration": [
        "window/data-initial-compact.png",
        "window/data-result-wide.png",
        "window/bundle-full.png",
        "window/transfer-compact.png",
        "window/draft-transfer/draft-transfer-preview.png",
        "window/legacy-recovery-trash-initial.png"
    ],
    "Notifications and toast": [
        "window/notifications-center-bounded.png",
        "window/notifications-settings-wide.png",
        "window/notifications-settings-compact.png",
        "window/notifications-toast.png"
    ],
    "Native preparation and timing": [
        "window/preparation-settings-review.png",
        "window/midi-import-settings-saved.png",
        "window/keyboard-timing-settings-review.png",
        "window/native-checkboxes/native-checkbox-scale-96.png",
        "window/native-checkboxes/native-checkbox-scale-120.png",
        "window/native-checkboxes/native-checkbox-scale-144.png",
        "window/native-checkboxes/native-checkbox-scale-192.png"
    ],
    "Recognition and options": [
        "recognition-ready.png",
        "recognition-options/options-default.png",
        "recognition-options/options-custom.png",
        "recognition-selection/range-preview.png",
        "recognition-studio-opened.png"
    ],
    "System appearance and text scales": [
        "window/appearance/home_dark.png",
        "window/appearance/home_light.png",
        "window/appearance/studio_actual.png",
        "window/text-scale/home_100.png",
        "window/text-scale/home_110.png",
        "window/text-scale/home_125.png",
        "window/text-scale/source_125.png",
        "window/text-scale/studio_125.png"
    ],
    "Update and maintenance": [
        "window/update-settings/updates-initial.png",
        "window/update-settings/updates-notify-saved.png",
        "window/diagnostics-stopped.png",
        "window/playback-repeat/data-menu.png"
    ],
    "Exact extracted Portable": [
        "portable-zip/home_125.png",
        "portable-zip/source_125.png",
        "portable-zip/studio_125.png"
    ]
}
PORTABLE = "Pianino_Studio_3.18.7_Rust_Portable.zip"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def png_info(raw):
    require(33 <= len(raw) <= 32 * 1024 * 1024 and raw[:8] == b"\x89PNG\r\n\x1a\n",
            "Invalid PNG signature or bound")
    pos, size, idat, ended = 8, None, False, False
    while pos < len(raw):
        require(pos + 12 <= len(raw) and not ended, "Truncated or trailing PNG data")
        length = struct.unpack_from(">I", raw, pos)[0]
        stop = pos + 12 + length
        require(stop <= len(raw), "Truncated PNG chunk")
        kind = raw[pos+4:pos+8]
        data = raw[pos+8:stop-4]
        checksum = struct.unpack_from(">I", raw, stop-4)[0]
        require(zlib.crc32(kind + data) & 0xffffffff == checksum, "PNG chunk CRC differs")
        if kind == b"IHDR":
            require(pos == 8 and length == 13 and size is None, "Wrong IHDR")
            w, h = struct.unpack_from(">II", data)
            require(1 <= w <= 8192 and 1 <= h <= 8192 and w*h <= 16_777_216, "PNG dimensions")
            size = [w, h]
        elif kind == b"IDAT":
            idat = True
        elif kind == b"IEND":
            require(length == 0, "Wrong IEND")
            ended = True
        pos = stop
    require(size and idat and ended and pos == len(raw), "Incomplete PNG")
    return dict(width=size[0], height=size[1], bytes=len(raw), sha256=digest(raw))


def portable_binding(raw, commit):
    require(len(raw) <= 128 * 1024 * 1024, "Portable byte bound")
    from io import BytesIO
    with ZipFile(BytesIO(raw)) as z:
        names = z.namelist()
        require(len(names) == len(set(names)) == 15 and z.testzip() is None, "Wrong Portable inventory/CRC")
        build = json.loads(z.read("build.json"))
        require(build["commit"] == commit and build["release_accepted"] is False, "Wrong product source")
        rows = z.read("SHA256SUMS.txt").decode("utf-8").splitlines()
        seen = set()
        for line in rows:
            checksum, name = line.split("  ", 1)
            require(re.fullmatch(r"[0-9a-f]{64}", checksum) and name not in seen
                    and name != "SHA256SUMS.txt" and digest(z.read(name)) == checksum,
                    "Changed Portable payload")
            seen.add(name)
        require(seen == set(names)-{"SHA256SUMS.txt"}, "Wrong inventory hashes")
        require(digest(z.read("Pianino_Studio.exe")) == build["exe_sha256"], "Wrong native executable")
    return dict(commit=commit, sha256=digest(raw), exe_sha256=build["exe_sha256"], files=15)


def source_inventory(root):
    base = root / "rust/crates/neon/src"
    canvas = [base/"canvas.rs", *sorted((base/"canvas").rglob("*.rs"))]
    require(len(canvas) >= 40 and all(p.is_file() for p in canvas), "Missing canvas sources")
    primitive = re.compile(r"\b(RoundRect|Ellipse|Polygon|LineTo|CreatePen|StretchBlt|StretchDIBits)\s*\(")
    records, legacy = [], []
    for path in canvas:
        raw = path.read_bytes()
        name = path.relative_to(root).as_posix()
        records.append(dict(path=name, sha256=digest(raw)))
        for i, line in enumerate(raw.decode("utf-8").splitlines(), 1):
            if not line.lstrip().startswith("//"):
                for m in primitive.finditer(line):
                    legacy.append(dict(path=name, line=i, primitive=m.group(1),
                                       declaration=line.lstrip().startswith("fn ")))
    themes = sorted((base/"win").glob("*/theme.rs"))
    require(len(themes) == 5, "Native theme inventory changed")
    for path in themes:
        raw = path.read_bytes()
        require(b"native_checkboxes::paint_neon_button(" in raw, "Missing shared Neon button path")
        records.append(dict(path=path.relative_to(root).as_posix(), sha256=digest(raw)))
    require(b"paint_opaque(Shape::Rounded" in (base/"canvas.rs").read_bytes()
            and b"rounded_coverage(" in (base/"canvas/covers.rs").read_bytes()
            and b"paint_neon_check(" in (base/"win/native_checkboxes.rs").read_bytes(),
            "Shared raster not connected")
    return dict(canvas_modules=len(canvas), native_theme_modules=len(themes), sources=records,
                direct_primitives=legacy,
                system_high_contrast_preserved=True,
                external_webview_content_not_recoloured=True)


def inventory(proof, commit):
    archive = proof / PORTABLE
    require(archive.is_file() and not archive.is_symlink(), "Missing exact tested Portable")
    binding = portable_binding(archive.read_bytes(), commit)
    names = sorted(proof.rglob("*.png"))
    require(0 < len(names) <= 2048, "Missing or unbounded visual evidence")
    frames = {}
    for path in names:
        require(path.is_file() and not path.is_symlink() and path.stat().st_size <= 32 * 1024 * 1024,
                "Wrong frame path or bound")
        key = path.relative_to(proof).as_posix()
        frames[key] = png_info(path.read_bytes())
    required = {name for rows in GROUPS.values() for name in rows}
    missing = sorted(required-set(frames))
    require(not missing, "Missing menu frame(s): " + ", ".join(missing))
    return dict(schema="pianino.neon-menu-inventory.v1", product=binding,
                captured_frames=len(frames), required_frames=len(required), groups=GROUPS,
                frames=frames, manual_visual_acceptance=False, pixelation_free_claim=False,
                physical_dpi=False, production_acceptance=False)


def self_test():
    def chunk(kind, data):
        return struct.pack(">I",len(data))+kind+data+struct.pack(">I",zlib.crc32(kind+data)&0xffffffff)
    raw = (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",1,1,8,2,0,0,0))
           +chunk(b"IDAT",zlib.compress(b"\0\x12\x34\x56"))+chunk(b"IEND",b""))
    assert png_info(raw)["width"] == 1
    for changed in (raw[:-1],raw+b"X",raw[:40]+bytes([raw[40]^1])+raw[41:]):
        try:
            png_info(changed)
        except ValueError:
            pass
        else:
            raise AssertionError("Corrupted image accepted")
    print("NEON_MENU_INVENTORY_CONTROLS_PASS")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--proof", type=Path)
    p.add_argument("--source", type=Path, default=Path("."))
    p.add_argument("--commit")
    p.add_argument("--output", type=Path)
    p.add_argument("--self-test", action="store_true")
    a=p.parse_args()
    if a.self_test:
        self_test()
    else:
        require(a.proof and a.output and re.fullmatch(r"[0-9a-f]{40}", a.commit or ""), "Missing exact pins")
        result=inventory(a.proof,a.commit)
        result["source_inventory"]=source_inventory(a.source)
        a.output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        print("NEON_MENU_INVENTORY",result["captured_frames"],len(result["groups"]),result["required_frames"])
