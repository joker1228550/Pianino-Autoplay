#!/usr/bin/env python3
"""Prepare the existing §13.4 freeze plan from local, human-aligned MIDI references.

No audio download, transcription, automatic alignment, model selection, inference
or quality acceptance. Use explicit hand annotations for acoustic/pedal offsets.
"""
import argparse
import io
import json
from pathlib import Path
import re
import tempfile

import recognition_corpus_freeze as freeze
import recognition_quality as quality

SCHEMA = "pianino-recognition-corpus-intake-v1"
REPORT = "pianino-recognition-corpus-intake-report-v1"
CLOCK = "human-confirmed-zero-origin-note-on-off"
ROW_FIELDS = freeze.FIELDS - {"truth"}
REF_FIELDS = {"file", "sha256", "clock"}
require = freeze.require


def reference_notes(raw, seconds):
    import mido
    quality.smf_chunks(raw)
    midi = mido.MidiFile(file=io.BytesIO(raw), clip=False)
    allowed_meta = {"set_tempo", "end_of_track", "track_name", "instrument_name", "text",
                    "copyright", "marker", "cue_marker", "lyrics", "time_signature",
                    "key_signature", "sequence_number", "midi_port", "channel_prefix"}
    for track in midi.tracks:
        active = set()
        port = 0
        for msg in track:
            if msg.is_meta:
                require(msg.type in allowed_meta, "Unsupported reference MIDI meta clock/semantics")
                if msg.type == "midi_port":
                    require(not active, "Reference changes port during active note")
                    port = msg.port
                continue
            # In particular, CC64/66/69 sustain, pitch bend, aftertouch and SysEx
            # cannot be silently interpreted as measured acoustic note offsets.
            require(msg.type in ("note_on", "note_off", "program_change"),
                    "Reference uses controllers or other non-note semantics; hand annotation required")
            if msg.type == "program_change":
                require(not any(p == port and c == msg.channel for p, c, _ in active),
                        "Reference program changes during active note")
                continue
            key = (port, msg.channel, msg.note)
            attack = msg.type == "note_on" and msg.velocity > 0
            if attack:
                require(key not in active, "Overlapping reference attacks: hand annotation required")
                active.add(key)
            else:
                require(key in active, "Unpaired reference note release")
                active.remove(key)
        require(not active, "Unpaired reference note attack")
    # The existing independent parser checks full SMF geometry, exact tempo
    # clock, GM programs, drums, conflicting tempo/routes and note pairing.
    notes = quality.parse_midi(raw, seconds)
    require(all(n["off"] <= seconds for n in notes), "Reference note extends beyond WAV clock")
    return notes


def prepare(recipe, destination):
    recipe, destination = Path(recipe).absolute(), Path(destination).absolute()
    require(recipe.parent.resolve(strict=True) == destination.parent.resolve(strict=True),
            "Recipe and output plan must be in the same local WAV directory")
    require(not destination.exists() and not destination.is_symlink(), "Output plan already exists")
    recipe_raw, data = freeze.read_json(recipe)
    require(isinstance(data, dict) and set(data) == {"schema", "cases"} and data["schema"] == SCHEMA,
            "Unknown intake recipe schema")
    require(isinstance(data["cases"], list) and 30 <= len(data["cases"]) <= 64,
            "Require 30–64 fragments")
    rows, references, sources, budget = [], [], {}, freeze.MAX_AUDIO
    for item in data["cases"]:
        require(isinstance(item, dict), "Invalid intake case")
        if set(item) == freeze.FIELDS:
            # Existing human-authored truth passes through exactly; the normal
            # freeze contract will independently validate it with all other rows.
            rows.append(item)
            continue
        require(set(item) == ROW_FIELDS | {"reference"}, "Invalid reference case fields")
        row = {key: item[key] for key in ROW_FIELDS}
        ref = item["reference"]
        require(isinstance(ref, dict) and set(ref) == REF_FIELDS and ref["clock"] == CLOCK,
                "A human must attest the zero-origin aligned MIDI note-on/off clock")
        require(isinstance(ref["file"], str) and re.fullmatch(r"[A-Za-z0-9_-]{1,64}\.mid(?:i)?", ref["file"])
                and isinstance(ref["sha256"], str) and freeze.HASH.fullmatch(ref["sha256"]),
                "Expected exact local reference MIDI basename/SHA-256")
        require(isinstance(row["file"], str) and re.fullmatch(r"[A-Za-z0-9_-]{1,64}\.wav", row["file"]),
                "Expected local WAV basename")
        require(isinstance(row["classes"], list) and all(isinstance(c, str) for c in row["classes"]),
                "Invalid reference labels")
        require(not set(row["classes"]) & {"pedal-chords", "silence"},
                "Pedal or silence reference requires explicit hand annotation")
        require(row["velocity_truth"] in ("annotation", "not-annotated"), "Explicit velocity policy required")
        require(freeze.describe(row["annotation"]), "Missing human annotation declaration")
        audio = freeze.audio_identity(recipe.parent / row["file"], budget)
        budget -= audio["bytes"]
        require(row["source_sha256"] == audio["wav_sha256"], "Reference's exact WAV SHA-256 differs")
        path = recipe.parent / ref["file"]
        raw = quality.read_regular(path, quality.MAX_MIDI)
        sha = freeze.digest(raw)
        require(sha == ref["sha256"], "Reference MIDI SHA-256 differs")
        require(sha not in sources or sources[sha] == row["split"], "Same reference MIDI crosses split")
        sources[sha] = row["split"]
        notes = reference_notes(raw, audio["frames"] / audio["rate"])
        if row["velocity_truth"] == "not-annotated":
            notes = [dict(n, velocity=64) for n in notes]
        freeze.check_truth(notes, audio["frames"] / audio["rate"], row["classes"], row["velocity_truth"])
        annotated = row["annotation"] + " | local MIDI note-on/off SHA-256 " + sha
        require(freeze.describe(annotated), "Reference annotation declaration exceeds bound")
        row.update(truth=notes, annotation=annotated)
        rows.append(row)
        references.append(dict(case=row["id"], file=ref["file"], midi_sha256=sha,
                               wav_sha256=audio["wav_sha256"], pcm_geometry_sha256=audio["pcm_geometry_sha256"],
                               note_count=len(notes), clock=CLOCK))
    require(references, "No reference rows; use the existing freeze tool for all-hand-annotated plans")
    plan_raw = (json.dumps(dict(schema=freeze.SCHEMA, cases=rows), ensure_ascii=False,
                           indent=2, sort_keys=True, allow_nan=False) + "\n").encode("utf-8")
    # Run the unchanged full freeze gate before publication. Same directory is
    # essential: the approved corpus uses local WAV basenames, not arbitrary paths.
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(dir=destination.parent, suffix=".json", delete=False) as stream:
            temporary = Path(stream.name)
            stream.write(plan_raw)
        verified = freeze.freeze(temporary)
        require(freeze.read_json(recipe)[0] == recipe_raw, "Recipe changed during intake")
        for reference in references:
            require(freeze.digest(quality.read_regular(recipe.parent / reference["file"], quality.MAX_MIDI))
                    == reference["midi_sha256"], "Reference MIDI changed during intake")
        with destination.open("xb") as stream:
            stream.write(plan_raw)
    finally:
        if temporary is not None:
            temporary.unlink()
    return dict(schema=REPORT, recipe_sha256=freeze.digest(recipe_raw), plan_sha256=freeze.digest(plan_raw),
                case_count=verified["case_count"], reference_cases=references,
                hand_annotated_cases=len(rows) - len(references), split_counts=verified["split_counts"],
                class_coverage=verified["class_coverage"], structure_verified=True,
                alignment_independently_verified=False, permission_independently_verified=False,
                independent_holdout_verified=False, recognition_measured=False, accepted=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recipe", type=Path, required=True)
    parser.add_argument("--plan", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(prepare(args.recipe, args.plan), ensure_ascii=False, sort_keys=True))
