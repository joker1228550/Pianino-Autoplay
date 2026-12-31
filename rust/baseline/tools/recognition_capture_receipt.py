#!/usr/bin/env python3
"""Optional local CC64/capture-clock evidence beside the unchanged note corpus.

No engine invocation or prediction alignment. A structurally valid receipt
does not establish recorder authenticity, permission, acoustic truth or T18.
"""
import argparse
from fractions import Fraction
import io
import json
from pathlib import Path
import re

import recognition_corpus_freeze as freeze
from recognition_quality import canonical, keys, read_regular, smf_chunks, MAX_MIDI, MAX_EVENTS

SCHEMA = "pianino-capture-plan-v1"
RECEIPT = "pianino-capture-receipt-v1"
MARKERS = ("EARLY", "MID", "LATE")
PREFIX = "PIANINO_SYNC_"
MIDPOINT_LIMIT = Fraction(5, 1000)  # independent capture QC, NOT recognition threshold
MAX_CC64 = 50000
MAX_TOTAL_CC64 = 100000
require = freeze.require


def checked_hash(value):
    return isinstance(value, str) and freeze.HASH.fullmatch(value) and value != "0" * 64


def bounded_int(value, low, high):
    return type(value) is int and low <= value <= high


def route(port, channel):
    require(bounded_int(port, 0, 127) and bounded_int(channel, 0, 15), "Invalid MIDI route")
    return (port, channel)


def midi_capture(raw):
    import mido
    fmt, count, ppq = smf_chunks(raw)
    midi = mido.MidiFile(file=io.BytesIO(raw), clip=False)
    require((midi.type, len(midi.tracks), midi.ticks_per_beat) == (fmt, count, ppq),
            "MIDI header disagrees")
    events = []
    for i, track in enumerate(midi.tracks):
        require(track and track[-1].type == "end_of_track"
                and sum(m.type == "end_of_track" for m in track) == 1, "Invalid End-of-Track")
        tick, port = 0, 0
        for j, msg in enumerate(track):
            require(bounded_int(msg.time, 0, 0x0fffffff), "Invalid delta")
            tick += msg.time
            require(tick <= 0x7fffffff and len(events) < MAX_EVENTS, "MIDI event bound")
            if msg.type == "midi_port":
                port = msg.port
            events.append((tick, i, j, port, msg))
    events.sort(key=lambda e: e[:3])
    tempo, prior, elapsed = 500000, 0, Fraction(0)
    markers, changes, owners, tempos = {}, [], {}, {}
    for tick, track, _, port, msg in events:
        elapsed += Fraction((tick - prior) * tempo, ppq * 1000000)
        prior = tick
        require(elapsed <= 1801, "MIDI capture clock bound")
        if msg.type == "set_tempo":
            require(0 < msg.tempo <= 0xffffff and tempos.get(tick, msg.tempo) == msg.tempo,
                    "Conflicting tempo events")
            tempos[tick] = msg.tempo
            tempo = msg.tempo
        elif msg.type == "marker" and msg.text.startswith(PREFIX):
            name = msg.text[len(PREFIX):]
            require(name in MARKERS and name not in markers, "Unknown/duplicate sync marker")
            markers[name] = (tick, elapsed)
        elif hasattr(msg, "channel"):
            key = route(port, msg.channel)
            require(owners.get(key, track) == track, "Ambiguous channel shared by tracks")
            owners[key] = track
            if msg.type == "control_change":
                require(msg.control != 121, "Reset controllers: explicit pedal truth unavailable")
                if msg.control == 64:
                    require(len(changes) < MAX_CC64, "Too many pedal events")
                    changes.append((key, tick, elapsed, msg.value))
    require(set(markers) == set(MARKERS), "Missing raw MIDI sync marker")
    require(markers["EARLY"][1] < markers["MID"][1] < markers["LATE"][1],
            "Nonmonotone MIDI sync markers")
    return markers, changes, set(owners)


def fraction(value):
    return [value.numerator, value.denominator]


def capture_row(row, pin, root):
    keys(row, ("id", "status", "wav_sha256", "midi_file", "midi_sha256",
               "recorder", "capture_route", "clock_basis", "audio_marker_method",
               "dropped_events", "initial_cc64", "markers"))
    require(row["status"] in ("declared-recorded", "synthetic"), "Invalid capture status")
    require((row["status"] == "declared-recorded") == (pin["kind"] == "recorded"),
            "Recorded vs synthetic provenance differs")
    require(row["wav_sha256"] == pin["wav_sha256"], "Capture WAV identity differs")
    require(all(freeze.describe(row[k]) for k in
                ("recorder", "capture_route", "clock_basis", "audio_marker_method")),
            "Missing recorder/clock declarations")
    require(type(row["dropped_events"]) is int and row["dropped_events"] == 0,
            "Capture reports dropped/unknown events")
    name = row["midi_file"]
    require(isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,64}\.mid", name),
            "Invalid raw MIDI basename")
    path = root / name
    raw = read_regular(path, MAX_MIDI)
    require(checked_hash(row["midi_sha256"]) and freeze.digest(raw) == row["midi_sha256"],
            "Raw MIDI SHA mismatch")
    marks, events, observed_routes = midi_capture(raw)
    require(isinstance(row["initial_cc64"], list) and 1 <= len(row["initial_cc64"]) <= 2048,
            "Missing initial pedal state")
    initial = {}
    for state in row["initial_cc64"]:
        keys(state, ("port", "channel", "value"))
        key = route(state["port"], state["channel"])
        require(key not in initial and bounded_int(state["value"], 0, 127),
                "Invalid/duplicate initial CC64 value")
        initial[key] = state["value"]
    require(observed_routes <= initial.keys(), "Missing initial channel state")
    require(isinstance(row["markers"], list) and len(row["markers"]) == 3,
            "Require early, midpoint and late independent audio marker observations")
    points = []
    for label, marker in zip(MARKERS, row["markers"]):
        keys(marker, ("name", "wav_frame", "midi_tick"))
        tick, seconds = marks[label]
        require(marker["name"] == label and type(marker["midi_tick"]) is int
                and marker["midi_tick"] == tick, "Incorrect raw MIDI marker")
        frame = marker["wav_frame"]
        require(bounded_int(frame, 0, pin["frames"]), "Invalid audio marker frame")
        points.append((seconds, Fraction(frame, pin["rate"]), frame))
    early, mid, late = points
    length = pin["frames"]
    require(early[2] < mid[2] < late[2] and early[2] * 10 <= length
            and 4 * length <= mid[2] * 10 <= 6 * length
            and late[2] * 10 >= 9 * length, "Audio markers do not span the take")
    slope = (late[1] - early[1]) / (late[0] - early[0])
    intercept = early[1] - early[0] * slope
    residual = abs(intercept + slope * mid[0] - mid[1])
    require(residual <= MIDPOINT_LIMIT, "Independent midpoint clock residual exceeds 5 ms")
    result_events = []
    for key, tick, seconds, value in events:
        aligned = intercept + slope * seconds
        require(0 <= aligned <= Fraction(length, pin["rate"]), "Pedal event outside WAV clock")
        result_events.append(dict(port=key[0], channel=key[1], value=value, tick=tick,
                                  wav_seconds=fraction(aligned), down=value >= 64))
    require(freeze.digest(read_regular(path, MAX_MIDI)) == row["midi_sha256"], "Raw MIDI changed")
    initial_rows = [dict(port=p, channel=c, value=v) for (p, c), v in sorted(initial.items())]
    return dict(id=row["id"], status=row["status"], wav_sha256=pin["wav_sha256"],
                midi_sha256=row["midi_sha256"], initial_cc64=initial_rows, cc64_events=result_events,
                recorder=row["recorder"], capture_route=row["capture_route"],
                clock_basis=row["clock_basis"], audio_marker_method=row["audio_marker_method"],
                dropped_events_declared=row["dropped_events"],
                controller_data="captured-empty" if not events else "captured-events",
                dry_by_declared_capture=all(v < 64 for v in initial.values())
                and all(e["value"] < 64 for e in result_events),
                clock=dict(slope=fraction(slope), offset_seconds=fraction(intercept),
                           midpoint_residual_seconds=fraction(residual), markers=row["markers"]),
                independent_capture_authenticity_verified=False)


def verify_inputs(manifest, note_receipt, sidecar):
    frozen = freeze.freeze(manifest)
    frozen_raw, stored = freeze.read_json(note_receipt)
    require(canonical(stored) == canonical(frozen), "Frozen note receipt differs")
    raw, plan = freeze.read_json(sidecar)
    keys(plan, ("schema", "freeze_sha256", "manifest_sha256", "cases"))
    require(plan["schema"] == SCHEMA and plan["freeze_sha256"] == freeze.digest(frozen_raw)
            and plan["manifest_sha256"] == frozen["manifest_sha256"], "Capture plan binding differs")
    rows = plan["cases"]
    require(isinstance(rows, list) and len(rows) == frozen["case_count"], "Missing capture declaration")
    result, seen_midi, total_cc64 = [], set(), 0
    for row, pin in zip(rows, frozen["cases"]):
        require(isinstance(row, dict) and row.get("id") == pin["id"], "Wrong/reordered capture ID")
        if row.get("status") == "unannotated":
            keys(row, ("id", "status"))
            result.append(dict(id=pin["id"], status="unannotated", controller_data=None,
                               dry_by_declared_capture=None, cc64_events=None))
        else:
            value = capture_row(row, pin, sidecar.parent)
            require(value["midi_sha256"] not in seen_midi, "Raw MIDI reused across cases")
            seen_midi.add(value["midi_sha256"])
            total_cc64 += len(value["cc64_events"])
            require(total_cc64 <= MAX_TOTAL_CC64, "Aggregate pedal event budget exceeded")
            result.append(value)
    require(freeze.read_json(sidecar)[0] == raw and freeze.read_json(note_receipt)[0] == frozen_raw
            and freeze.digest(freeze.read_json(manifest)[0]) == frozen["manifest_sha256"],
            "Capture inputs changed")
    return dict(schema=RECEIPT, capture_plan_sha256=freeze.digest(raw),
                freeze_sha256=freeze.digest(frozen_raw), manifest_sha256=frozen["manifest_sha256"],
                cases=result, capture_authenticity_verified=False, note_truth_verified=False,
                model_scoring_performed=False, accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("freeze", "verify"))
    for name in ("manifest", "note-receipt", "sidecar", "receipt"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    result = verify_inputs(args.manifest, args.note_receipt, args.sidecar)
    if args.action == "freeze":
        with args.receipt.open("x", encoding="utf-8", newline="\n") as out:
            json.dump(result, out, separators=(",", ":"), sort_keys=True, allow_nan=False)
            out.write("\n")
    else:
        require(canonical(freeze.read_json(args.receipt)[1]) == canonical(result),
                "Frozen capture receipt differs")
    print("CAPTURE_STRUCTURE_VERIFIED", len(result["cases"]), "T18 acceptance remains open")


if __name__ == "__main__":
    main()
