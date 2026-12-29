#!/usr/bin/env python3
"""Offline diagnostic, not a changed quality gate or instrument relabeler.

Aggregate note/label attribution under exact upstream output vocabulary.
Reference taxonomy: KobiMusic Dettato commit 097b0bd, Apache-2.0,
src/dettato/grouper/instruments.py. See source verification; no upstream code executed.
"""
import argparse
import ast
from collections import Counter
from hashlib import sha1, sha256
import json
import math
from pathlib import Path

import dettato_eval as ev
import recognition_quality as quality
import recognition_corpus_freeze as freeze

SOURCE = "097b0bd3061ff367e36d4f9a1b9970aa0a62ae1a"
SOURCE_PATH = "src/dettato/grouper/instruments.py"
SOURCE_BLOB = "6258b00105ea23e12da1e87d7f5be933cf57aaea"
SCHEMA = "pianino-dettato-taxonomy-diagnostic-v1"
TABLE = (
    ("piano", [0,1,2,3], ["keys"]),
    ("electric_piano", [4,5], ["keys"]),
    ("harpsichord", [6], ["keys"]),
    ("clavinet", [7], ["keys"]),
    ("harp", [46], ["keys","plucked"]),
    ("celesta", [8], ["mallets","keys"]),
    ("glockenspiel", [9], ["mallets"]),
    ("music_box", [10], ["mallets"]),
    ("vibraphone", [11], ["mallets"]),
    ("marimba", [12], ["mallets"]),
    ("xylophone", [13], ["mallets"]),
    ("tubular_bells", [14], ["mallets"]),
    ("dulcimer", [15], ["plucked","mallets"]),
    ("kalimba", [108], ["mallets"]),
    ("tinkle_bell", [112], ["mallets"]),
    ("steel_drums", [114], ["mallets"]),
    ("organ", [16,17,18], ["organ"]),
    ("church_organ", [19], ["organ"]),
    ("reed_organ", [20], ["organ"]),
    ("accordion", [21,23], ["organ"]),
    ("harmonica", [22], ["organ","reeds"]),
    ("acoustic_guitar", [24,25], ["plucked"]),
    ("electric_guitar", [26,27,28,29,30,31], ["plucked"]),
    ("sitar", [104], ["plucked"]),
    ("banjo", [105], ["plucked"]),
    ("shamisen", [106], ["plucked"]),
    ("koto", [107], ["plucked"]),
    ("double_bass", [32,43], ["bass","strings"]),
    ("electric_bass", [33,34,35,36,37], ["bass"]),
    ("synth_bass", [38,39], ["bass","synth"]),
    ("violin", [40,110], ["strings"]),
    ("viola", [41], ["strings"]),
    ("cello", [42], ["strings"]),
    ("string_ensemble", [44,45,48,49], ["strings"]),
    ("synth_strings", [50,51], ["strings","synth"]),
    ("voice", [52,53], ["voice"]),
    ("synth_voice", [54], ["voice","synth"]),
    ("trumpet", [56,59], ["brass"]),
    ("trombone", [57], ["brass"]),
    ("tuba", [58], ["brass"]),
    ("french_horn", [60], ["brass"]),
    ("brass_section", [61], ["brass"]),
    ("synth_brass", [62,63], ["brass","synth"]),
    ("soprano_sax", [64], ["reeds"]),
    ("alto_sax", [65], ["reeds"]),
    ("tenor_sax", [66], ["reeds"]),
    ("baritone_sax", [67], ["reeds"]),
    ("oboe", [68], ["reeds"]),
    ("english_horn", [69], ["reeds"]),
    ("bassoon", [70], ["reeds"]),
    ("clarinet", [71], ["reeds"]),
    ("bagpipe", [109], ["reeds"]),
    ("shanai", [111], ["reeds"]),
    ("piccolo", [72], ["flutes"]),
    ("flute", [73], ["flutes"]),
    ("recorder", [74], ["flutes"]),
    ("pan_flute", [75], ["flutes"]),
    ("blown_bottle", [76], ["flutes"]),
    ("shakuhachi", [77], ["flutes"]),
    ("whistle", [78], ["flutes"]),
    ("ocarina", [79], ["flutes"]),
    ("orchestra_hit", [55], ["synth"]),
    ("synth_lead", [80,81,82,83,84,85,86,87], ["synth"]),
    ("synth_pad", [88,89,90,91,92,93,94,95], ["synth"]),
    ("synth_fx", [96,97,98,99,100,101,102,103], ["synth"]),
    ("timpani", [47], ["percussion"]),
    ("agogo", [113], ["percussion"]),
    ("woodblock", [115], ["percussion"]),
    ("taiko", [116], ["percussion"]),
    ("melodic_tom", [117], ["percussion"]),
    ("synth_drum", [118], ["percussion","synth"]),
    ("reverse_cymbal", [119], ["percussion"]),
    ("sound_effect", [120,121,122,123,124,125,126,127], ["sfx"]),
)
FAMILY_BITS = {"keys": 1, "plucked": 2, "mallets": 4, "organ": 8,
               "reeds": 16, "bass": 32, "strings": 64, "synth": 128,
               "voice": 256, "brass": 512, "flutes": 1024, "percussion": 2048,
               "sfx": 4096}
require = freeze.require
GM = {program: programs[0] for _, programs, _ in TABLE for program in programs}
CANONICAL = {programs[0] for _, programs, _ in TABLE}
require(len(GM) == 128 and set(GM) == set(range(128)) and len(CANONICAL) == len(TABLE) == 73,
        "Incomplete pinned upstream taxonomy")


def upstream_rows(raw):
    # Bind exact raw Git blob; inspect AST literals only, never execute source.
    header = f"blob {len(raw)}\0".encode("ascii")
    require(sha1(header + raw).hexdigest() == SOURCE_BLOB, "Upstream instrument source blob differs")
    module = ast.parse(raw.decode("utf-8"))
    assignments = [v.value for v in module.body if isinstance(v, ast.Assign)
                   and len(v.targets) == 1 and isinstance(v.targets[0], ast.Name)
                   and v.targets[0].id == "_TABLE"]
    require(len(assignments) == 1 and isinstance(assignments[0], ast.List), "Unknown upstream table syntax")
    rows = []
    for item in assignments[0].elts:
        require(isinstance(item, ast.Tuple) and len(item.elts) == 3, "Unknown upstream row syntax")
        name, programs, families = item.elts
        if isinstance(programs, ast.Call):
            require(isinstance(programs.func, ast.Name) and programs.func.id == "list"
                    and len(programs.args) == 1 and not programs.keywords, "Unsupported upstream range")
            args = programs.args[0]
            require(isinstance(args, ast.Call) and isinstance(args.func, ast.Name) and args.func.id == "range"
                    and len(args.args) == 2 and not args.keywords, "Unsupported upstream range")
            start, end = map(ast.literal_eval, args.args)
            require(type(start) is int and type(end) is int and 0 <= start < end <= 128,
                    "Invalid upstream program range")
            programs = list(range(start, end))
        else:
            programs = ast.literal_eval(programs)
        rows.append((ast.literal_eval(name), programs, ast.literal_eval(families)))
    require(tuple(rows) == TABLE, "Offline taxonomy differs from immutable upstream")
    return rows


def verify_native(source, log):
    rows = upstream_rows(source)
    lines = [v.split("TAXONOMY_NATIVE_V1 ", 1)[1] for v in log.decode("utf-8", errors="strict").splitlines()
             if v.startswith("TAXONOMY_NATIVE_V1 ")]
    require(len(lines) == 1, "Expected single native taxonomy test receipt")
    native = json.loads(lines[0])
    wanted = [dict(index=i, name=name, program=programs[0],
                   family=sum(FAMILY_BITS[k] for k in families))
              for i, (name, programs, families) in enumerate(rows)]
    require(native == dict(rows=wanted, production_changed=False), "Compiled native taxonomy differs")
    return dict(schema="pianino-dettato-taxonomy-native-readback-v1", upstream_commit=SOURCE,
                upstream_git_blob=SOURCE_BLOB, upstream_source_sha256=sha256(source).hexdigest(),
                native_log_sha256=sha256(log).hexdigest(), classes=len(rows), programs=len(GM),
                all_native_names_order_programs_family_exact=True, production_changed=False,
                guitar_gm29_representable=False, electric_guitar_canonical=26,
                electric_bass_canonical=33)


def validate_notes(rows, seconds, dettato_output=False):
    require(isinstance(rows, list) and len(rows) <= quality.MAX_NOTES, "Invalid note count")
    for row in rows:
        require(isinstance(row, dict) and set(row) == freeze.NOTE_FIELDS, "Invalid exact note fields")
        require(type(row["drum"]) is bool and all(type(row[k]) is int and 0 <= row[k] <= 127
                    for k in ("pitch", "program")) and type(row["velocity"]) is int
                and 1 <= row["velocity"] <= 127, "Invalid MIDI event labels")
        require(all(type(row[k]) in (int, float) and math.isfinite(row[k]) for k in ("on", "off"))
                and 0 <= row["on"] < row["off"] <= seconds + 1 / 9600, "Invalid note clock")
        require(not row["drum"] or row["program"] == 0, "Drum program must be 0")
        require(not dettato_output or row["drum"] or row["program"] in CANONICAL,
                "Prediction not in native Dettato canonical vocabulary")


def mapped(rows):
    # Diagnostic comparison only; original inputs are never modified or written.
    return [dict(r, program=GM[r["program"]]) if not r["drum"] else dict(r) for r in rows]


def upper_bound(truth, predicted_count):
    representable = sum(r["drum"] or r["program"] in CANONICAL for r in truth)
    n = len(truth)
    # Allow all drum pitches notionally, thus this is an upper bound,
    # not a statement every drum/interval is attainable.
    return dict(reference_notes=n, exact_label_representable_upper_count=representable,
                exact_label_unrepresentable_count=n - representable,
                maximal_exact_recall_upper_bound=representable / n if n else 1.,
                fixed_prediction_count_exact_f1_upper_bound=
                    2 * min(representable, predicted_count) / (n + predicted_count)
                    if n + predicted_count else 1.,
                unconstrained_prediction_count_exact_f1_upper_bound=
                    2 * representable / (n + representable) if n + representable else 1.)


def attribution(truth, pred):
    # Reuse the unchanged strict mutual-uniqueness rule; no arbitrary forced
    # assignment of simultaneous unisons/rapid repeats to instruments.
    unique = ev.unique_program_attribution(truth, pred, [])
    confusions = unique["mutually_unique_confusion"]["native"]
    groups = {}
    for row in unique["by_truth_program"]:
        program = row["program"]
        states = Counter()
        for cell in row["joint"]:
            states[cell["native"]] += cell["count"]
        equivalent = sum(item["count"] for item in confusions
                         if item["truth"] == program and GM[item["predicted"]] == GM[program])
        require(equivalent >= states["correct"], "Impossible canonical subset")
        groups[program] = dict(truth_program=program, canonical_program=GM[program],
            exact_program_representable=program in CANONICAL, truth_notes=row["truth_notes"],
            mutually_unique_exact=states["correct"], mutually_unique_canonical_alias=equivalent - states["correct"],
            mutually_unique_wrong_class=states["wrong"] - (equivalent - states["correct"]),
            ambiguous=states["ambiguous"], missing_pitch_onset=states["absent"],
            predicted_programs=[dict(program=item["predicted"], count=item["count"])
                                for item in confusions if item["truth"] == program])
        require(sum(groups[program][k] for k in ("mutually_unique_exact", "mutually_unique_canonical_alias",
                    "mutually_unique_wrong_class", "ambiguous", "missing_pitch_onset")) == row["truth_notes"],
                "Attribution partition incomplete")
    return list(groups.values())


def compare(truth, output):
    return dict(strict_pitch_drum_aware=ev.compare(truth, output),
                strict_exact_gm=ev.compare(truth, output, True),
                canonical_class_diagnostic_only=ev.compare(mapped(truth), mapped(output), True),
                exact_label_ceiling=upper_bound(truth, len(output)),
                by_pitched_truth_program=attribution(truth, output),
                output_program_counts=[dict(program=k, notes=v) for k, v in sorted(
                    Counter(r["program"] for r in output if not r["drum"]).items())])


def diagnose(truth, native, seconds, upstream=None):
    require(type(seconds) in (int, float) and math.isfinite(seconds) and 0 < seconds <= 1800,
            "Expected exact bounded audio duration")
    validate_notes(truth, seconds)
    validate_notes(native, seconds, True)
    if upstream is not None:
        validate_notes(upstream, seconds, True)
    return dict(schema=SCHEMA, upstream_commit=SOURCE, upstream_git_blob=SOURCE_BLOB,
                classes=73, source_programs=128,
                native=compare(truth, native), upstream=compare(truth, upstream) if upstream is not None else None,
                exact_gm_gate_changed=False, relabelled_midi_written=False, model_admission=False,
                physical_source_identity_verified=False, heldout_confirmed=False, quality_accepted=False)


def read_notes(path, seconds):
    if path.suffix.lower() in (".mid", ".midi"):
        raw = quality.read_regular(path, quality.MAX_MIDI)
        rows = quality.parse_midi(raw, seconds)
    else:
        raw, value = freeze.read_json(path)
        rows = value["truth"] if isinstance(value, dict) else value
    return rows, sha256(raw).hexdigest()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--native-log", type=Path)
    parser.add_argument("--truth", type=Path)
    parser.add_argument("--native", type=Path)
    parser.add_argument("--upstream", type=Path)
    parser.add_argument("--seconds", type=float)
    args = parser.parse_args()
    if args.source is not None or args.native_log is not None:
        require(args.source is not None and args.native_log is not None
                and args.truth is args.native is args.upstream is args.seconds is None,
                "Separate native taxonomy verification from local music analysis")
        report = verify_native(args.source.read_bytes(), args.native_log.read_bytes())
    else:
        require(args.truth is not None and args.native is not None and args.seconds is not None,
                "Explicit local truth, native prediction, duration required")
        truth, truth_sha = read_notes(args.truth, args.seconds)
        native, native_sha = read_notes(args.native, args.seconds)
        upstream, upstream_sha = (read_notes(args.upstream, args.seconds) if args.upstream is not None
                                  else (None, None))
        report = diagnose(truth, native, args.seconds, upstream)
        report["local_inputs"] = dict(truth_sha256=truth_sha, native_sha256=native_sha,
                                      upstream_sha256=upstream_sha, seconds=args.seconds)
    print(json.dumps(report, sort_keys=True, allow_nan=False))
