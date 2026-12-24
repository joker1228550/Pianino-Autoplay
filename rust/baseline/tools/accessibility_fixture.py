"""Small, deterministic owned list for native Scroll/ScrollItem proof.

Forty-eight tiny synthetic MIDI files exercise several viewports. No private
library, full-size corpus, physical instrument or external recording is used.
"""
from hashlib import sha256
import struct

COUNT = 48
# Search also matches SHA filenames, so a numeric suffix alone is ambiguous.
FILTER_QUERY = "Прокрутка завершающая"


def files(workspace=False):
    result = {}
    index = bytearray(b"PNMUSIC5PNMUSIC1" + struct.pack("<QII", COUNT + 1, COUNT, 0))
    for identity in range(1, COUNT + 1):
        tag = f"UIA scroll {identity:03}".encode("ascii")
        events = (b"\0\xff\x03" + bytes([len(tag)]) + tag
                  + b"\0\x90\x3c\x64\x83\x60\x80\x3c\0\0\xff\x2f\0")
        if workspace and identity == 1:
            # Independent playable chord fixture; keep the Scroll proof's
            # ordinary one-note corpus unchanged.
            chord = (48, 50, 52, 53, 55, 57, 59, 60)
            events = b"\0\xff\x03" + bytes([len(tag)]) + tag
            for _ in range(4):
                events += b"".join(bytes((0, 0x90, pitch, 100)) for pitch in chord)
                events += b"\x83\x60" + bytes((0x80, chord[0], 0))
                events += b"".join(bytes((0, 0x80, pitch, 0)) for pitch in chord[1:])
            events += b"\0\xff\x2f\0"
        elif workspace and identity == 2:
            # 32 seconds of actual notes leave time for independent UIA
            # operations during playback. The ordinary scroll corpus is
            # untouched; no artificial clock or playback phase is injected.
            events = b"\0\xff\x03" + bytes([len(tag)]) + tag
            events += b"\0\x90\x3c\x64\x83\x60\x80\x3c\0" * 64
            events += b"\0\xff\x2f\0"
        midi = (b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480)
                + b"MTrk" + struct.pack(">I", len(events)) + events)
        digest = sha256(midi).digest()
        title = (f"{FILTER_QUERY} {identity:03}" if identity == COUNT
                 else f"Прокрутка {identity:03}").encode("utf-8")
        path = f"pn-import-1-1-0/{digest.hex()}.mid"
        encoded = path.encode("ascii")
        index.extend(struct.pack("<QB", identity, 0) + digest
                     + struct.pack("<I", len(title)) + title
                     + struct.pack("<I", len(encoded)) + encoded)
        result[path] = midi
    result["music.pnlib"] = bytes(index) + sha256(index).digest()
    return result


def evidence_files():
    """Stable artifact names, mapped to the exact managed relative paths."""
    return [("accessibility-scroll-index.pnlib" if path == "music.pnlib"
             else f"accessibility-scroll-input-{i + 1:03}.mid", path, data)
            for i, (path, data) in enumerate(files().items())]
