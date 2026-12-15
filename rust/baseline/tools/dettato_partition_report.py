"""Compare a real-recording grouping probe on one fixed, unique truth cohort.

Consumes local diagnostic evidence from evaluate-long --compare-contexts
--compare-instruments --compare-partition-probe. Never changes MIDI or gates.
"""
import argparse
from bisect import bisect_left, bisect_right
from collections import Counter, defaultdict
import json
from pathlib import Path
import re

from dettato_eval import (LOCK, SOURCE, ONSET, annotation_comparison, digest,
                          instrument_candidate_metrics, match_notes, midi_events,
                          program_scope_report, require)
from dettato_recording_summary import read

VARIANTS = ("baseline", "probe", "upstream_full", "upstream_context")
MAX_EVENTS = 200000
MAX_MIDI_BYTES = 32 * 1024**2


def unique_pairs(truth, predicted):
    """Keep only mutually unique pitched onset matches from the existing matcher."""
    def index(rows):
        out = defaultdict(list)
        for n in rows:
            out[n["pitch"]].append(n["on"])
        return {k: sorted(v) for k,v in out.items()}

    def count(ix, row):
        times = ix.get(row["pitch"], ())
        delta = lambda t: t - row["on"]
        return (bisect_right(times, ONSET, key=delta)
                - bisect_left(times, -ONSET, key=delta))

    t, p = index(truth), index(predicted)
    return {i:j for i,j in match_notes(truth,predicted)
            if count(t,predicted[j]) == count(p,truth[i]) == 1}


def pairs(counter):
    return sum(n*(n-1)//2 for n in counter.values())


def partition(truth_labels, predicted_labels):
    require(len(truth_labels) == len(predicted_labels), "Cohort sizes differ")
    truth = Counter(truth_labels)
    pred = Counter(predicted_labels)
    overlap = Counter(zip(truth_labels,predicted_labels))
    same = pairs(overlap)
    positive = pairs(truth)
    negative = len(truth_labels)*(len(truth_labels)-1)//2-positive
    merged, split = pairs(pred)-same, positive-same
    return dict(notes=len(truth_labels), truth_groups=len(truth),
                predicted_groups=len(pred), correct_labels=sum(a==b for a,b in zip(truth_labels,predicted_labels)),
                merged_pairs=merged, split_pairs=split,
                merge_fraction=merged/negative if negative else None,
                split_fraction=split/positive if positive else None,
                same_truth_pairs=positive, different_truth_pairs=negative)


def validate_events(rows, seconds):
    require(isinstance(rows,list) and len(rows)<=MAX_EVENTS, "Invalid event count")
    import math
    for n in rows:
        require(isinstance(n,dict) and set(n)=={"on","off","pitch","program","drum","velocity"}
                and type(n["on"]) in (float,int) and type(n["off"]) in (float,int)
                and math.isfinite(n["on"]) and math.isfinite(n["off"])
                and 0<=n["on"]<n["off"]<=seconds+1/9600
                and type(n["pitch"]) is int and 0<=n["pitch"]<=127
                and type(n["program"]) is int and 0<=n["program"]<=127
                and type(n["velocity"]) is int and 1<=n["velocity"]<=127
                and type(n["drum"]) is bool, "Invalid diagnostic event")


def compare_cohort(case, variants):
    require(set(variants)==set(VARIANTS), "Incomplete scope/probe comparison")
    truth = case["truth"]
    validate_events(truth,case["seconds"])
    for rows in variants.values():
        validate_events(rows,case["seconds"])
    t = [n for n in truth if not n["drum"]]
    v = {k:[n for n in variants[k] if not n["drum"]] for k in VARIANTS}
    maps = {k:unique_pairs(t,v[k]) for k in VARIANTS}
    common = sorted(set.intersection(*(set(m) for m in maps.values())))
    labels = [t[i]["program"] for i in common]
    cohort_labels = {k:[v[k][maps[k][i]]["program"] for i in common] for k in VARIANTS}
    metrics = {k:partition(labels,cohort_labels[k]) for k in VARIANTS}
    # Keep the broader coverage visible: do not conflate a smaller common
    # cohort with a better partition, or silently score dropped notes.
    base, probe = maps["baseline"], maps["probe"]
    both = sorted(set(base)&set(probe))
    transitions = Counter()
    per_program = defaultdict(Counter)
    for i in both:
        actual = t[i]["program"]
        old = v["baseline"][base[i]]["program"]
        new = v["probe"][probe[i]]["program"]
        state = ("unchanged_correct" if old==new==actual else
                 "unchanged_wrong" if old==new else
                 "corrected" if new==actual else
                 "regressed" if old==actual else "wrong_to_other")
        transitions[state]+=1
        per_program[actual][state]+=1
    names = ("unchanged_correct","unchanged_wrong","corrected","regressed","wrong_to_other")
    def counts(c):
        return {k:c[k] for k in names}

    try:
        invariant = instrument_candidate_metrics(variants["baseline"],variants["probe"],truth,
                         case.get("velocity_truth")!="not-annotated")
        identity = dict(exact=True, drums_exact=True, changed_notes=invariant["changed_notes"])
    except ValueError as exc:
        identity = dict(exact=False, reason=str(exc))
    return dict(schema="pianino-dettato-real-scope-cohort-v1",
                truth_pitched_notes=len(t), unique_coverage={k:len(maps[k]) for k in VARIANTS},
                four_way_common_notes=len(common), four_way_truth_fraction=len(common)/len(t) if t else None,
                fixed_cohort=metrics,
                baseline_probe_common_notes=len(both),
                lost_unique_notes=len(set(base)-set(probe)), gained_unique_notes=len(set(probe)-set(base)),
                paired_transitions=counts(transitions),
                transitions_by_program=[dict(program=p, common_notes=sum(c.values()), transitions=counts(c))
                                        for p,c in sorted(per_program.items())],
                strict_source_metrics={k:annotation_comparison(case,variants[k],True) for k in VARIANTS},
                musical_identity=identity, scope_is_owned_attacks_only=True,
                context_release_stitch_verified=False, physical_source_identity_verified=False,
                diagnostic_only=True, promoted=False, real_recordings_accepted=False, release_accepted=False)


def checked_midi(path, expected, seconds):
    if expected is None:
        require(not path.exists() and not path.is_symlink(), "Unexpected empty-result MIDI")
        return []
    require(isinstance(expected,str) and re.fullmatch(r"[0-9a-f]{64}",expected)
            and path.is_file() and not path.is_symlink()
            and 0<path.stat().st_size<=MAX_MIDI_BYTES and digest(path)==expected,
            "MIDI receipt hash or size differs")
    rows = midi_events(path,seconds)
    require(digest(path)==expected,"MIDI changed during read")
    return rows


def evaluate_report(work):
    evidence = work/"evidence"
    corpus_path = evidence/"corpus.json"
    evaluation_path = evidence/"long-evaluation.json"
    corpus_hash, evaluation_hash = digest(corpus_path), digest(evaluation_path)
    corpus, evaluation = read(corpus_path), read(evaluation_path)
    require(isinstance(corpus,list) and 1<=len(corpus)<=64, "Invalid corpus")
    require(evaluation["schema"]=="pianino-dettato-long-evaluation-v1"
            and evaluation["model_lock_sha256"]==LOCK and evaluation["original_source_commit"]==SOURCE,
            "Wrong evaluation identity")
    rows = evaluation["results"]
    require(isinstance(rows,list) and len(rows)==len(corpus), "Incomplete evaluation")
    lookup = {r["case"]:r for r in rows}
    require(len(lookup)==len(rows) and len({c["id"] for c in corpus})==len(corpus)
            and set(lookup)=={c["id"] for c in corpus}, "Invalid case identities")
    results = []
    for case in corpus:
        name = case["id"]
        require(re.fullmatch(r"[a-z0-9][a-z0-9-]{0,63}",name)
                and case["kind"]=="recorded" and case["file"]==name+".wav"
                and case["dataset"] in ("urmp","musicnet")
                and 16<case["seconds"]<=128, "Expected a staged real-recorded case")
        r = lookup[name]
        require(r["measured"] is True and r["kind"]==case["kind"]
                and r["source_sha256"]==case["source_sha256"]
                and r["source_seconds"]==case["seconds"],"Missing measured case or wrong source receipt")
        wave_path = work/"corpus"/case["file"]
        require(wave_path.is_file() and not wave_path.is_symlink()
                and digest(wave_path)==case["source_sha256"], "Staged source hash differs")
        p = r["partition_probe"]
        require(p["isolated_min_notes"]==1 and p["global_merge_skipped"] is False
                and p["production_default_changed"] is False, "Wrong grouping hypothesis")
        baseline = checked_midi(evidence/(name+".long.mid"),r["midi_sha256"],case["seconds"])
        probe = checked_midi(evidence/(name+".partition-probe.mid"),p["midi_sha256"],case["seconds"])
        full_path = evidence/(name+".reference.json")
        context_path = evidence/(name+".reference-contexts.json")
        full_hash, context_hash = digest(full_path), digest(context_path)
        full, context = read(full_path), read(context_path)
        require(full["source_commit"]==context["source_commit"]==SOURCE
                and full["input_sha256"]==context["input_sha256"]==case["source_sha256"]
                and context["rate"]==case["rate"] and context["frames"]/case["rate"]==case["seconds"]
                and abs(full["seconds"]-case["seconds"])<=1/case["rate"],"Reference source/clock differs")
        # Existing scope validation also checks integer core ownership.
        scope = program_scope_report(baseline,full["notes"],context["contexts"],
                                     context["frames"],context["rate"])
        require(scope["context_reference_available"], "Missing upstream context evidence")
        owned = [n for row in context["contexts"] for n in row["owned_attacks"]]
        summary = compare_cohort(case,dict(baseline=baseline,probe=probe,
                                          upstream_full=full["notes"],upstream_context=owned))
        require(digest(full_path)==full_hash and digest(context_path)==context_hash
                and digest(wave_path)==case["source_sha256"],"Source/evidence changed during comparison")
        summary.update(case=name,source_sha256=case["source_sha256"],baseline_midi_sha256=r["midi_sha256"],
                       probe_midi_sha256=p["midi_sha256"],full_reference_sha256=full_hash,
                       context_reference_sha256=context_hash,
                       original_diagnostic_pass=r["diagnostic_parity_pass"] is True,
                       original_probe_accepted=p["quality"]["accepted"] is True)
        results.append(summary)
    require(digest(corpus_path)==corpus_hash and digest(evaluation_path)==evaluation_hash,
            "Evaluation changed during comparison")
    return dict(schema="pianino-dettato-real-scope-report-v1",complete=True,
                corpus_sha256=corpus_hash,evaluation_sha256=evaluation_hash,results=results,
                real_recordings_accepted=False,release_accepted=False)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a = p.parse_args()
    try:
        report = evaluate_report(a.work)
    except (ValueError,KeyError,TypeError,OSError) as exc:
        report = dict(schema="pianino-dettato-real-scope-report-v1",complete=False,
                      failure=str(exc),real_recordings_accepted=False,release_accepted=False)
    payload = json.dumps(report,indent=2,allow_nan=False,sort_keys=True)+"\n"
    with a.output.open("x",encoding="utf-8") as out:
        out.write(payload)
    if not report["complete"]:
        raise SystemExit(2)
    print("M1_DETTATO_REAL_SCOPE_REPORT",len(report["results"]),"diagnostic only",flush=True)


if __name__=="__main__":
    main()
