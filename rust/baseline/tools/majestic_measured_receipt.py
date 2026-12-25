#!/usr/bin/env python3
"""Independent SMF and native measured Majestic preparation proof reader."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct

SCHEMA = "pianino.majestic.measured.native.v1"
SOURCE = [(60, 0, 3840), (64, 4000, 7200), (67, 7500, 7600)]
MEASURED = [(60, 0, 1280), (60, 1280, 2560), (60, 2560, 3840),
            (64, 4000, 5280), (64, 5280, 7200), (67, 7500, 7600)]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def vlq(value):
    result = [value & 127]
    value >>= 7
    while value:
        result.append(128 | (value & 127))
        value >>= 7
    return bytes(reversed(result))


def fixture():
    events = [(0, b"\xff\x51\x03\x0b\x71\xb0")]
    for pitch, start, stop in SOURCE:
        events += [(start, bytes((0x90, pitch, 90))), (stop, bytes((0x80, pitch, 0)))]
    data, previous = bytearray(), 0
    for tick, event in sorted(events):
        data.extend(vlq(tick - previous) + event)
        previous = tick
    data.extend(b"\0\xff\x2f\0")
    return b"MThd" + struct.pack(">IHHH", 6, 0, 1, 480) + b"MTrk" + struct.pack(">I", len(data)) + data


def decode(raw, measured=False):
    require(26 <= len(raw) < 65536 and raw[:18] == b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk"
            and int.from_bytes(raw[18:22], "big") == len(raw) - 22, "exact bounded SMF0")
    at, tick, tempo, marker, ended = 22, 0, [], None, False
    active, notes = {}, []
    def take(n):
        nonlocal at
        require(0 <= n <= len(raw) - at, "truncated MIDI")
        value = raw[at:at+n]
        at += n
        return value
    def variable():
        value = 0
        for _ in range(4):
            byte = take(1)[0]
            value = value * 128 + (byte & 127)
            if byte < 128:
                return value
        raise ValueError("overlong VLQ")
    while at < len(raw):
        tick += variable()
        status = take(1)[0]
        if status == 255:
            kind, length = take(1)[0], variable()
            start = at
            data = take(length)
            if kind == 0x51:
                tempo.append((tick, int.from_bytes(data, "big")))
            elif kind == 0x7f:
                require(measured and marker is None and tick == 0 and length == 40
                        and data[:7] == b"\x7dPNMS01", "invalid repeat provenance")
                check = bytearray(raw)
                check[start+7:start+39] = bytes(32)
                require(sha256(check).digest() == data[7:39], "repeat provenance changed")
                marker = data[-1]
            elif kind == 0x2f:
                require(length == 0 and at == len(raw), "trailing MIDI data")
                ended = True
            else:
                raise ValueError("unexpected meta event")
            continue
        require(status in (0x80, 0x90), "unexpected MIDI channel/event")
        pitch, velocity = take(2)
        if status == 0x90 and velocity:
            require(pitch not in active and velocity == 90, "overlap or changed attack")
            active[pitch] = tick
        else:
            require(pitch in active, "unmatched release")
            notes.append((pitch, active.pop(pitch), tick))
    require(ended and not active and tempo == [(0, 750000)] and tick == 7600,
            "tempo, release or duration changed")
    notes.sort(key=lambda row: (row[1], row[0]))
    require(notes == (MEASURED if measured else SOURCE), "actual MIDI attacks/releases differ")
    require(marker == (0b010110 if measured else None), "wrong generated-note bitmap")
    return notes


def verify(folder, commit, exe_sha256=None):
    e = json.loads((folder / "owner-workflow.json").read_text(encoding="utf-8"))
    require(e["schema"] == SCHEMA and e["commit"] == commit and e["passed"] is True
            and e["route"] == "measured" and e["clean_exits"] == 2
            and not any(e[k] for k in ("physical_game", "physical_input", "physical_sound", "user_acceptance")),
            "native measured route not passed")
    if exe_sha256:
        require(e["exe_sha256"] == exe_sha256, "wrong executable")
    require(e["measured_first"] == [1, 3, 1, 1, 1000000]
            and e["measured_restored"] == [1, 3, 1, 1, 1000000]
            and e["legacy"] == [0, 2], "wrong native observations")
    for row in e["files"]:
        raw = (folder / row["file"]).read_bytes()
        require(len(raw) == row["bytes"] and sha256(raw).hexdigest() == row["sha256"], "saved file changed")
    source = (folder / "measured-source.mid").read_bytes()
    copy = (folder / "measured-copy.mid").read_bytes()
    second = (folder / "measured-copy-again.mid").read_bytes()
    require(source == fixture(), "source fixture changed")
    decode(source)
    decode(copy, True)
    require(copy == second, "generated repetitions accumulated after restart")
    transcript = (folder / "accessibility-client-transcript.jsonl").read_bytes()
    lines = transcript.splitlines(keepends=True)
    require(len(lines) == len(e["commands"]) + 1, "raw transcript length")
    for row, line in zip(e["commands"], lines[1:]):
        require(len(line) == row["response_bytes"] and sha256(line).hexdigest() == row["response_sha256"],
                "raw command response changed")
    for row in e["captures"]:
        raw = (folder / row["file"]).read_bytes()
        require(raw[:8] == b"\x89PNG\r\n\x1a\n" and sha256(raw).hexdigest() == row["sha256"]
                and list(struct.unpack_from(">II", raw, 16)) == [row["width"], row["height"]],
                "native frame changed")
    return dict(commit=commit, exe_sha256=e["exe_sha256"], measured_notes=6,
                authored_notes=3, repeats=3, max_uncovered_us=1000000,
                source_sha256=sha256(source).hexdigest(), midi_sha256=sha256(copy).hexdigest(),
                commands=len(e["commands"]), frames=len(e["captures"]), clean_exits=2,
                full_game_accepted=False)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("folder", type=Path)
    p.add_argument("commit")
    p.add_argument("--exe-sha256")
    a = p.parse_args()
    print(json.dumps(verify(a.folder, a.commit, a.exe_sha256), sort_keys=True))
