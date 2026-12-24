#!/usr/bin/env python3
"""Re-read five actual V3 archives without model inference or new MIDI.

A mutually unique reference match measures upstream parity, not ground-truth
accuracy. Do not use these development cases to fit acceptance thresholds.
Run with Python and mido 1.3.3: script.py <directory containing five ZIPs>.
"""
import argparse
from collections import Counter, defaultdict, deque
from hashlib import sha256
import io
import json
from pathlib import Path
import zipfile

import mido

SOURCE = "6207d374b9c50ae517c7c271e0cdbd17da56d184"
RUN = 51664317024
PINS = [
  [
    "1819",
    17800481725,
    "56cfbcf057490520319b0ccbc94c7d219bc457254bdc92a638b6254c410c9efb"
  ],
  [
    "2106",
    17799988415,
    "fa48ca750d381296413f496e9fad91b5271c43cc6235834e9a3d7260e2bcab11"
  ],
  [
    "2303",
    17799819517,
    "d0ea6c9bb1eaca556281a241783c2facef4d27b994465b92c75307ee770c770b"
  ],
  [
    "2382",
    17800457170,
    "737bc9fc33c4cbb8a9298df666edf093b3bf9c81aac4fedfdd5c59ab90d0672f"
  ],
  [
    "2416",
    17800826673,
    "21673af7487ea2406183881138a6dacb8ba5bae71196d14eb33a9f3295ee8632"
  ]
]
# Use exact original bytes rather than decoding or replacing the receipt.
def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def digest(raw):
    return sha256(raw).hexdigest()


def midi_rows(raw):
    midi = mido.MidiFile(file=io.BytesIO(raw), clip=False)
    require(midi.type == 1 and midi.ticks_per_beat == 4800, "native SMF clock differs")
    rows = []
    for track in midi.tracks:
        tick, program = 0, 0
        active = defaultdict(deque)
        for msg in track:
            tick += msg.time
            if msg.type == "program_change":
                program = msg.program
            elif msg.type == "note_on" and msg.velocity:
                active[msg.channel, msg.note].append((tick, msg.velocity, program))
            elif msg.type in ("note_on", "note_off"):
                require(bool(active[msg.channel, msg.note]), "unpaired note-off")
                start, velocity, original_program = active[msg.channel, msg.note].popleft()
                require(start < tick, "zero or negative duration")
                rows.append((start, tick, msg.note, msg.channel == 9, velocity, original_program))
        require(not any(active.values()), "unpaired note-on")
    return rows


def transitions(before, after, reference):
    a, b = defaultdict(list), defaultdict(list)
    for row in before:
        a[row[:5]].append(row[-1])
    for row in after:
        b[row[:5]].append(row[-1])
    require(Counter(row[:5] for row in before) == Counter(row[:5] for row in after),
            "serialized identity changed")
    require(Counter(row for row in before if row[3]) == Counter(row for row in after if row[3]),
            "drums changed")
    groups, attribution = Counter(), Counter()
    by_group = defaultdict(Counter)
    for key in a:
        if sorted(a[key]) == sorted(b[key]):
            continue
        require(len(a[key]) == len(b[key]) == 1, "ambiguous exact event identity")
        old, new = a[key][0], b[key][0]
        onset, _, pitch, drum, _ = key
        require(not drum, "drum relabel")
        matches = [r for r in reference if r["drum"] == drum and r["pitch"] == pitch
                   and abs(r["on"] - onset/9600) <= .05]
        if len(matches) != 1:
            state = "no_reference" if not matches else "ambiguous_reference"
        else:
            row = matches[0]
            back = sum(x[2] == pitch and x[3] == drum and abs(x[0]/9600-row["on"]) <= .05
                       for x in before)
            state = ("ambiguous_reference" if back != 1 else
                     "parity_lost" if old == row["program"] else
                     "parity_gained" if new == row["program"] else "other_label")
        groups[old,new] += 1
        attribution[state] += 1
        by_group[old,new][state] += 1
    return ([dict(old=k[0], new=k[1], count=count, attribution=dict(by_group[k]))
             for k,count in sorted(groups.items())], dict(attribution))


def read_case(folder, pin):
    track, ident, checksum = pin
    path = folder / f"github-actions-artifact-{ident}.zip"
    require(path.stat().st_size <= 1024*1024, "oversize retained archive")
    require(digest(path.read_bytes()) == checksum, "wrong retained archive")
    with zipfile.ZipFile(path) as z:
        require(z.testzip() is None and len(z.infolist()) == 8
                and all(x.file_size <= 2*1024*1024 for x in z.infolist()), "invalid retained ZIP")
        report = json.loads(z.read("report.json"))
        require(report["track"] == track and report["schema"] == "pianino.dettato.tracklet-head-split-replay.v3"
                and report["baseline_exact"] is True and report["full_T18_accepted"] is False
                and report["production_default_changed"] is False and report["heldout_confirmed"] is False,
                "wrong retained report")
        before = z.read("stage/evidence/baseline.mid")
        after = z.read("stage/evidence/candidate.mid")
        reference = z.read("stage/evidence/" + report["case"] + ".reference.json")
        require(digest(before) == report["baseline_midi_sha256"]
                and digest(after) == report["candidate_midi_sha256"]
                and digest(reference) == report["recreated_reference_sha256"], "receipt byte mismatch")
        ref = json.loads(reference)
        require(ref["input_sha256"] == report["source_sha256"]
                and ref["engine"] == "upstream-2.0.1" and ref["device"] == "cpu", "reference source mismatch")
        a,b = midi_rows(before), midi_rows(after)
        groups, attribution = transitions(a,b,ref["notes"])
        changed = sum(g["count"] for g in groups)
        require(changed == report["frozen_projection"]["changed"], "label count differs")
        return dict(track=track, artifact=ident, archive_sha256=checksum, notes=len(a),
                    changed=changed, transitions=groups, attribution=attribution)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--expected", type=Path)
    args = parser.parse_args()
    cases = [read_case(args.folder, pin) for pin in PINS]
    output = dict(schema="pianino.dettato.frozen-transition-readback.v1", source_commit=SOURCE,
                  run=RUN, reader="mido FIFO per native track, exact tick/pitch/drum/velocity identity, mutually unique reference onset within 50ms",
                  reference_is_annotation=False, full_T18_accepted=False, heldout_confirmed=False,
                  production_default_changed=False, cases=cases)
    if args.expected:
        require(output == json.loads(args.expected.read_text(encoding="utf-8")), "retained report differs")
    print(json.dumps(output, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
