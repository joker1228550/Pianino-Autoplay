"""Independent bounded SMF-0 note inventory for the short native T08 fixture.

Count positive note-on events in actual source/export bytes, including channel
10. This does not use the product parser, chart telemetry or a playback clock.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.t08.midi-inventory.v1"
SOURCE_SHA256 = "4c4775e94fd44cb9913e4c7097d304d838d3a6fc8f9189647b73a61630873797"


def require(value, message):
    if not value:
        raise ValueError(message)


def inventory(raw):
    require(isinstance(raw, bytes) and 26 <= len(raw) <= 1024 * 1024, "T08 bounded MIDI size")
    require(raw[:12] == b"MThd\0\0\0\x06\0\0\0\x01" and raw[14:18] == b"MTrk"
            and 1 <= int.from_bytes(raw[12:14], "big") <= 32767
            and int.from_bytes(raw[18:22], "big") == len(raw) - 22, "T08 exact SMF-0 track/header")
    at, tick, running, ended = 22, 0, None, False
    channels, active = [0] * 16, {}

    def take(count):
        nonlocal at
        require(0 <= count <= len(raw) - at, "T08 MIDI event truncated")
        result = raw[at:at + count]; at += count
        return result

    def vlq():
        value = 0
        for _ in range(4):
            byte = take(1)[0]
            value = (value << 7) | (byte & 127)
            if byte < 128:
                return value
        raise ValueError("T08 MIDI variable length integer exceeds four bytes")

    while at < len(raw):
        tick += vlq()
        require(at < len(raw), "T08 missing MIDI status")
        if raw[at] >= 128:
            status = take(1)[0]
            running = status if status < 240 else None
        else:
            require(running is not None, "T08 missing running status")
            status = running
        if status == 255:
            kind, data = take(1)[0], take(vlq())
            if kind == 47:
                require(not data and at == len(raw), "T08 invalid end-of-track")
                ended = True
            continue
        if status in (240, 247):
            take(vlq())
            continue
        require(128 <= status <= 239, "T08 unsupported system event")
        kind, channel = status >> 4, status & 15
        data = take(1 if kind in (12, 13) else 2)
        require(all(byte < 128 for byte in data), "T08 channel data includes status byte")
        key = channel, data[0]
        if kind == 9 and data[1] > 0:
            channels[channel] += 1
            active[key] = active.get(key, 0) + 1
            require(sum(channels) <= 4096, "T08 note bound")
        elif kind == 8 or kind == 9:
            require(active.get(key, 0) > 0, "T08 unmatched note-off")
            active[key] -= 1
    require(ended and not any(active.values()), "T08 missing end or unfinished notes")
    return dict(schema=SCHEMA, bytes=len(raw), sha256=sha256(raw).hexdigest(),
                format=0, tracks=1, ppq=int.from_bytes(raw[12:14], "big"),
                notes=sum(channels), drums=channels[9], melodic=sum(channels)-channels[9],
                note_channels=channels, end_tick=tick)


def verify(raw, notes, drums):
    value = inventory(raw)
    require(value["notes"] == notes and value["drums"] == drums,
            f"T08 source/export note inventory differs: expected {notes}/{drums}, "
            f"observed {value['notes']}/{value['drums']}")
    return value


def self_test():
    source = (ROOT / "rust/fixtures/t08-majestic.mid").read_bytes()
    require(sha256(source).hexdigest() == SOURCE_SHA256, "T08 source fixture changed")
    original = verify(source, 25, 2)

    def midi(track):
        return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 500) + b"MTrk" + struct.pack(">I", len(track)) + track

    # Running status and zero-velocity note-ons must not invent attacks.
    track = b"\0\x90\x3c\x5a\x0a\x3c\0\0\x3c\x5b\x0a\x3c\0\0\x99\x24\x60\x0a\x89\x24\0\0\xff\x2f\0"
    verify(midi(track), 3, 1)
    arranged_track = b"".join(b"\0\x90\x3c\x50\x01\x80\x3c\0" for _ in range(28)) + b"\0\xff\x2f\0"
    arranged = midi(arranged_track)
    verify(arranged, 28, 0)
    bad = {
        "old_piano_only_source": (source, 23, 0),
        "missing_source_drums": (source, 25, 0),
        "arranged_count": (arranged, 27, 0),
        "arranged_contains_drums": (midi(arranged_track.replace(b"\x90\x3c", b"\x99\x3c").replace(b"\x80\x3c", b"\x89\x3c")), 28, 0),
        "truncated": (source[:-1], 25, 2),
        "trailing": (source + b"\0", 25, 2),
        "unfinished_note": (midi(b"\0\x90\x3c\x50\0\xff\x2f\0"), 1, 0),
        "invalid_running_status": (midi(b"\0\x3c\x50\0\xff\x2f\0"), 1, 0),
        "long_vlq": (midi(b"\x80\x80\x80\x80\0\xff\x2f\0"), 0, 0),
    }
    for name, (raw, notes, drums) in bad.items():
        try:
            verify(raw, notes, drums)
        except ValueError:
            pass
        else:
            raise ValueError("T08 inventory accepted negative control: " + name)
    return dict(schema=SCHEMA, self_test=True, passed=True, source=original,
                negative_controls=list(bad), native_window=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", nargs="?", type=Path)
    parser.add_argument("--notes", type=int)
    parser.add_argument("--drums", type=int)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        require(args.path is None, "T08 self-test takes no external file")
        result = self_test()
    else:
        require(args.path is not None and args.notes is not None and args.drums is not None,
                "usage: t08_source_contract.py MIDI --notes N --drums N")
        result = verify(args.path.read_bytes(), args.notes, args.drums)
    print(json.dumps(result, ensure_ascii=False))
