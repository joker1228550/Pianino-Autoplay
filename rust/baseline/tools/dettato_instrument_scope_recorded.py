"""Fixed recorded-development source-decision measurements, never acceptance.

Prepare all five already selected recordings before any inference. Each complete
staged WAV gets one independent whole-source upstream process and one native
scope process; Jupiter also gets one ordinary native control. Context features
are not whole-source features. A completed refusal is retained as a measurement
and fails every candidate gate. No result, missing evidence and bad readback are
incomplete measurements, never a smaller successful cohort.
"""
import argparse
from collections import Counter
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import wave

import dettato_corpus as corpus_tools
import dettato_eval as ev
import dettato_instrument_scope as scope
import dettato_musicnet_mirror as musicnet
import dettato_musicnet_verified as musicnet_verified
import dettato_recording_summary as recording_summary
import dettato_tuning_recordings as tuning
import dettato_urmp_sample as urmp

SCHEMA = "pianino-dettato-instrument-scope-recorded-evaluation-v1"
COHORT_SCHEMA = "pianino-dettato-instrument-scope-recorded-cohort-v1"
ORDINARY_CONTROL = "urmp-01-jupiter"
URMP = {
    "urmp-01-jupiter": dict(piece="01_Jupiter_vn_vc", notes=146, programs=(40, 42),
        sha256="9601d025768ef1e41c0eecc7492c82b93d276febe9f40f6270061ba1fad8c962"),
    "urmp-08-spring": dict(piece="08_Spring_fl_vn", notes=204, programs=(40, 73),
        sha256="c84afbc6b2c4c989229697844045a0eb202fabeff07b3ad9c92cf451917fec61"),
}
COHORT = {
    **{name: dict(spec, dataset="urmp", rate=48000, frames=None)
       for name, spec in URMP.items()},
    **{name: dict(sha256=sha, frames=frames, notes=notes, rate=44100,
                  dataset="musicnet", programs=None)
       for name, (sha, frames, notes) in tuning.FIXED.items()},
}
FLAGS = dict(accepted=False, promoted=False, heldout_confirmed=False,
             real_recordings_accepted=False, release_accepted=False, production_default_changed=False)
SHA = re.compile(r"[0-9a-f]{64}\Z")
REPORT_NAME = "instrument-scope-recorded-evaluation.json"
COHORT_NAME = "instrument-scope-recorded-cohort.json"
PLAN_NAME = "instrument-scope-recorded-plan.json"
THRESHOLDS = dict(pitch_onset_f1=.95, pitch_offset_f1=.90, program_onset_f1=.90,
                  program_nonregression_tolerance=1e-9,
                  observed_partition_requires_nonempty_unique_matches=True)
DEPENDENCIES = dict(torch="2.5.1+cpu", numpy="1.26.4", scipy="1.14.1", soundfile="0.13.1",
                    soxr="0.5.0.post1", pretty_midi="0.2.10", safetensors="0.5.3", mido="1.3.3")


def require(value, message):
    ev.require(value, message)


def truth_digest(truth):
    payload = json.dumps(truth, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
    return ev.sha256(payload).hexdigest()


def file_receipt(path, limit=32 * 1024 * 1024):
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= limit,
            "Missing, linked or oversized evidence: " + path.name)
    return dict(file=path.name, bytes=path.stat().st_size, sha256=ev.digest(path))


def false_flags(row):
    require(all(row.get(name) is False for name in FLAGS), "Recorded evidence claims acceptance or holdout")


def checked_case(case, path):
    """Bind source-WAV bytes, actual PCM geometry and complete annotation metadata."""
    require(isinstance(case, dict) and case.get("id") in COHORT, "Unknown recorded-development case")
    name = case["id"]
    expected = COHORT[name]
    scope.keys(case, ("id", "file", "source_sha256", "rate", "seconds", "kind", "provenance",
                      "annotation", "truth", "velocity_truth", "dataset", "training_exposure"),
               "fixed recorded case")
    require(case["file"] == name + ".wav" and case["source_sha256"] == expected["sha256"]
            and case["kind"] == "recorded" and case["dataset"] == expected["dataset"]
            and case["velocity_truth"] == "not-annotated"
            and case["training_exposure"] == ("known-dataset-overlap" if expected["dataset"] == "urmp"
                                                else "unverified"), "Changed recorded source identity or provenance")
    corpus_tools.description(case["provenance"], "recording provenance")
    corpus_tools.description(case["annotation"], "recording annotation provenance")
    require(type(case["rate"]) is int and case["rate"] == expected["rate"], "Changed recorded source rate")
    require(path.is_file() and not path.is_symlink()
            and 44 <= path.stat().st_size <= scope.LIMITS["seconds"] * expected["rate"] * 4 + 1048576
            and ev.digest(path) == expected["sha256"], "Changed pinned recorded source-WAV bytes")
    pcm = ev.sha256()
    with wave.open(str(path), "rb") as wav:
        channels, width, rate, frames, compression, _ = wav.getparams()
        require(channels in (1, 2) and width == 2 and rate == expected["rate"] and compression == "NONE"
                and 16 * rate < frames <= scope.LIMITS["seconds"] * rate
                and (expected["frames"] is None or frames == expected["frames"]),
                "Changed recorded PCM geometry")
        require(expected["dataset"] != "urmp" or channels == 1, "Changed URMP mono conversion")
        remaining = frames
        while remaining:
            count = min(8192, remaining)
            data = wav.readframes(count)
            require(len(data) == count * channels * width, "Truncated recorded PCM")
            pcm.update(data)
            remaining -= count
    require(type(case["seconds"]) in (int, float) and case["seconds"] == frames / rate,
            "Recorded duration differs from integer source frames")
    truth = case["truth"]
    corpus_tools.valid_truth(truth, frames / rate)
    require(len(truth) == expected["notes"] and all(not n["drum"] and n["velocity"] == 64 for n in truth),
            "Changed annotation count or invented annotation velocity")
    programs = sorted({n["program"] for n in truth})
    require(len(programs) >= 2 and (expected["programs"] is None or programs == list(expected["programs"])),
            "Changed annotated GM cohort")
    require(len(ev.source_geometry(frames, rate)) <= scope.LIMITS["contexts"], "Recorded context bound exceeded")
    return dict(case=name, source_sha256=expected["sha256"], pcm_sha256=pcm.hexdigest(),
                source_frames=frames, source_rate=rate, channels=channels, sample_width_bytes=width,
                source_seconds=frames / rate, annotation_notes=len(truth),
                annotation_truth_sha256=truth_digest(truth), annotation_programs=programs,
                velocity_truth="not-annotated", dataset=expected["dataset"],
                training_exposure=case["training_exposure"], heldout_confirmed=False)


def annotation_names(name):
    number, title, *codes = URMP[name]["piece"].split("_")
    return [(f"Notes_{i}_{code}_{number}_{title}.txt", corpus_tools.URMP_PROGRAMS[code])
            for i, code in enumerate(codes, 1)]


def annotation_evidence_name(name, filename):
    return name + ".source-" + filename


def urmp_truth(paths, seconds):
    """Read original onset/Hz/duration text; velocity 64 is only an importer placeholder."""
    truth = []
    for path, program, expected_notes in paths:
        file_receipt(path, urmp.NOTES_MAX)
        previous, notes = -1., 0
        for line in path.read_text(encoding="ascii").splitlines():
            if not line.strip():
                continue
            fields = line.split()
            require(len(fields) == 3, "Invalid original URMP annotation columns")
            on, hz, length = map(float, fields)
            require(all(math.isfinite(v) for v in (on, hz, length)) and hz > 0 and length > 0
                    and previous <= on and 0 <= on < on + length <= seconds,
                    "Invalid original URMP annotation clock")
            pitch = round(69 + 12 * math.log2(hz / 440.))
            require(0 <= pitch <= 127, "Original URMP pitch outside MIDI")
            truth.append(ev.note(on, on + length, pitch, program, False, 64))
            previous, notes = on, notes + 1
        require(notes == expected_notes and notes > 0, "Original URMP annotation note count differs")
    return sorted(truth, key=lambda n: (n["on"], n["program"], n["pitch"], n["off"]))


def checked_urmp(case, binding, proof, receipt, labels, download=False):
    name = case["id"]
    piece = URMP[name]["piece"]
    require(proof.get("schema") == "pianino-dettato-urmp-sample-proof-v1"
            and proof.get("source_kind") == "third-party-pinned-mirror" and proof.get("piece") == piece
            and proof.get("mirror_revision") == urmp.MIRROR_REVISION and proof.get("source") == urmp.MIRROR_BASE
            and proof.get("archive_sha256") is None and proof.get("archive_bytes") is None
            and proof.get("original_dataset_archive_equivalence_verified") is False
            and proof.get("official_archive_hash_available") is False
            and proof.get("training_exposure") == "known-dataset-overlap"
            and all(proof.get(k) is False for k in ("heldout_confirmed", "real_recordings_accepted", "release_accepted")),
            "Changed URMP pinned-mirror source proof")
    require(receipt.get("schema") == corpus_tools.URMP_SCHEMA and receipt.get("source") == corpus_tools.URMP_SOURCE
            and receipt.get("source_sha256") == binding["source_sha256"]
            and type(receipt.get("frames")) is int and receipt["frames"] == binding["source_frames"]
            and type(receipt.get("rate")) is int and receipt["rate"] == binding["source_rate"]
            and receipt.get("conversion") == "pcm24-upper-16-bits" and receipt.get("resampled") is False
            and receipt.get("normalised") is False and receipt.get("velocity_truth") == "not-annotated"
            and type(receipt.get("velocity_placeholder")) is int and receipt["velocity_placeholder"] == 64
            and receipt.get("training_exposure") == "known-dataset-overlap"
            and receipt.get("heldout_confirmed") is False and receipt.get("real_recordings_accepted") is False,
            "Changed URMP import receipt")
    names = annotation_names(name)
    mix = "AuMix_" + piece + ".wav"
    members = proof.get("members")
    require(isinstance(members, list) and all(isinstance(row, dict) for row in members)
            and [row.get("file") for row in members] == [mix] + [n for n, _ in names],
            "Incomplete URMP mirror members")
    for member in members:
        require(member.get("url") == urmp.MIRROR_BASE + "/" + piece + "/" + member["file"]
                and type(member.get("bytes")) is int and 0 < member["bytes"] <= urmp.MIX_MAX
                and isinstance(member.get("sha256"), str) and SHA.fullmatch(member["sha256"]),
                "Invalid URMP mirror member binding")
    require(receipt.get("mixture") == dict(file=mix, sha256=members[0]["sha256"])
            and members[0].get("published_sha256") == members[0]["sha256"]
            and members[0].get("pinned_sha256_verified") is True, "URMP source mix pin differs")
    if name == ORDINARY_CONTROL:
        require(members[0]["sha256"] == urmp.MIRROR_FILES[0][2], "Jupiter original source mix pin differs")
    else:
        require(proof.get("selection") == "metadata-only-nonstring-short-distinct-GM"
                and proof.get("compared_recognition_scores") is False, "Spring was selected using recognition results")
    annotations = receipt.get("annotations")
    require(isinstance(annotations, list) and len(annotations) == len(names), "Incomplete URMP import annotations")
    paths = []
    for (filename, program), member, annotation in zip(names, members[1:], annotations):
        scope.keys(annotation, ("file", "sha256", "program", "notes"), "URMP annotation receipt")
        require(annotation["file"] == filename and annotation["sha256"] == member["sha256"]
                and type(annotation["program"]) is int and annotation["program"] == program
                and type(annotation["notes"]) is int and 0 < annotation["notes"] <= URMP[name]["notes"],
                "URMP annotation source binding differs")
        path = labels / annotation_evidence_name(name, filename)
        if download:
            # The existing downloader uses path.name for the remote member.
            with tempfile.TemporaryDirectory(prefix="pianino-urmp-notes-") as temp:
                target = Path(temp) / filename
                received = urmp.download_mirror_member(target, urmp.NOTES_MAX, member["sha256"], piece)
                require(received["bytes"] == member["bytes"], "Re-read URMP annotation size differs")
                corpus_tools.copy_exact(target, path, member["bytes"], member["sha256"])
        require(file_receipt(path, urmp.NOTES_MAX) == dict(file=path.name, bytes=member["bytes"], sha256=member["sha256"]),
                "Original URMP annotation evidence changed")
        if name != ORDINARY_CONTROL:
            data = path.read_bytes()
            oid = ev.sha1(b"blob " + str(len(data)).encode("ascii") + b"\0" + data).hexdigest()
            require(member.get("catalogue_git_oid") == oid and member.get("pinned_git_object_verified") is True,
                    "Spring annotation Git object pin differs")
        paths.append((path, program, annotation["notes"]))
    require(urmp_truth(paths, case["seconds"]) == case["truth"], "Original URMP Notes differ from staged truth")


def source_evidence_names():
    files = ["musicnet.corpus.json", "musicnet-mirror-proof.json"]
    for name in URMP:
        files += [name + suffix for suffix in (".corpus.json", ".urmp-sample-proof.json", ".urmp-receipt.json")]
    return sorted(files)


def source_label_names():
    return sorted(annotation_evidence_name(name, filename)
                  for name in URMP for filename, _ in annotation_names(name))


def prepare(work, jupiter, spring, musicnet_work, musicnet_root, models):
    require(not work.exists() and not work.is_symlink(), "Use a new recorded-development work directory")
    for path in (jupiter, spring, musicnet_work, musicnet_root, models):
        require(path.is_dir() and not path.is_symlink(), "Missing regular staged input directory")
    model_rows = ev.verify_models(models)
    originals, copied, bindings = [], [], []
    with tempfile.TemporaryDirectory(prefix="pianino-recorded-scope-") as temp:
        labels = Path(temp)
        for name, staged in zip(URMP, (jupiter, spring)):
            evidence = staged / "evidence"
            rows = scope.read_json(evidence / "corpus.json")
            require(isinstance(rows, list) and len(rows) == 1 and rows[0].get("id") == name,
                    "Wrong fixed URMP staging case")
            case = rows[0]
            binding = checked_case(case, staged / "corpus" / case["file"])
            proof = scope.read_json(evidence / "urmp-sample-proof.json")
            receipt = scope.read_json(evidence / "urmp-receipt.json")
            require(proof.get("corpus_sha256") == ev.digest(evidence / "corpus.json"), "URMP staged manifest differs")
            checked_urmp(case, binding, proof, receipt, labels, True)
            originals.append((staged / "corpus" / case["file"], case))
            bindings.append(binding)
            copied.extend((evidence / source, name + suffix) for source, suffix in
                          (("corpus.json", ".corpus.json"), ("urmp-sample-proof.json", ".urmp-sample-proof.json"),
                           ("urmp-receipt.json", ".urmp-receipt.json")))
        musicnet.checked_proof(musicnet_root, musicnet_work)
        musicnet_cases = tuning.source_corpus(musicnet_work)
        require([case["id"] for case in musicnet_cases] == list(tuning.FIXED), "Reordered fixed MusicNet cohort")
        for case in musicnet_cases:
            path = musicnet_work / "corpus" / case["file"]
            bindings.append(checked_case(case, path))
            originals.append((path, case))
        copied += [(musicnet_work / "evidence" / "corpus.json", "musicnet.corpus.json"),
                   (musicnet_work / "evidence" / "musicnet-mirror-proof.json", "musicnet-mirror-proof.json")]
        require([case["id"] for _, case in originals] == list(COHORT)
                and sorted(name for _, name in copied) == source_evidence_names()
                and sorted(path.name for path in labels.iterdir()) == source_label_names(),
                "Incomplete fixed recorded cohort")
        work.mkdir(parents=True)
        evidence = work / "evidence"
        evidence.mkdir()
        prepared = [(path, path.stat().st_size, case) for path, case in originals]
        corpus_tools.stage_corpus(work, prepared, True)
        for path, name in copied:
            receipt = file_receipt(path)
            corpus_tools.copy_exact(path, evidence / name, receipt["bytes"], receipt["sha256"])
        (work / "source-labels").mkdir()
        for name in source_label_names():
            path = labels / name
            receipt = file_receipt(path, urmp.NOTES_MAX)
            corpus_tools.copy_exact(path, work / "source-labels" / name, receipt["bytes"], receipt["sha256"])
        (work / "models").mkdir()
        for name, _, filename, size, checksum in ev.pinned_files():
            folder = work / "models" / name
            folder.mkdir(exist_ok=True)
            corpus_tools.copy_exact(models / name / filename, folder / filename, size, checksum)
        require(ev.verify_models(work / "models") == model_rows, "Recorded model copy differs")
        ev.write_json(evidence / "weights.json", dict(verified=True, lock_sha256=ev.LOCK,
                      files=model_rows, total_bytes=sum(row["bytes"] for row in model_rows),
                      acquired="local-verified-copy"))
        ev.write_json(evidence / COHORT_NAME, dict(schema=COHORT_SCHEMA, cases=bindings,
            corpus_sha256=ev.digest(evidence / "corpus.json"),
            source_evidence=[file_receipt(evidence / name) for name in source_evidence_names()],
            source_labels=[file_receipt(work / "source-labels" / name, urmp.NOTES_MAX) for name in source_label_names()],
            selection="all-five-existing-pinned-recorded-development-cases", frozen_before_inference=True,
            compared_recognition_scores=False, annotation_sources_reverified=True,
            model_lock_sha256=ev.LOCK, original_source_commit=ev.SOURCE, **FLAGS))
    checked_corpus(work)
    print("M1_DETTATO_RECORDED_SCOPE_PREPARED 5 fixed development recordings; no inference", flush=True)


def checked_corpus(work):
    evidence = work / "evidence"
    require(all(path.is_dir() and not path.is_symlink() for path in
                (work, evidence, work / "corpus", work / "source-labels", work / "models")),
            "Missing or linked recorded work directory")
    frozen = scope.read_json(evidence / COHORT_NAME)
    require(frozen.get("schema") == COHORT_SCHEMA
            and frozen.get("selection") == "all-five-existing-pinned-recorded-development-cases"
            and frozen.get("frozen_before_inference") is True and frozen.get("compared_recognition_scores") is False
            and frozen.get("annotation_sources_reverified") is True
            and frozen.get("model_lock_sha256") == ev.LOCK and frozen.get("original_source_commit") == ev.SOURCE,
            "Invalid recorded cohort freeze")
    false_flags(frozen)
    cases = scope.read_json(evidence / "corpus.json")
    require(isinstance(cases, list) and all(isinstance(c, dict) for c in cases)
            and [c.get("id") for c in cases] == list(COHORT), "Incomplete or reordered fixed recorded cohort")
    require(frozen.get("corpus_sha256") == ev.digest(evidence / "corpus.json"), "Frozen recorded manifest changed")
    sources = frozen.get("source_evidence")
    require(isinstance(sources, list) and all(isinstance(r, dict) for r in sources)
            and [r.get("file") for r in sources] == source_evidence_names()
            and sources == [file_receipt(evidence / name) for name in source_evidence_names()],
            "Frozen recorded source evidence changed")
    labels = frozen.get("source_labels")
    require(isinstance(labels, list) and all(isinstance(r, dict) for r in labels)
            and [r.get("file") for r in labels] == source_label_names()
            and labels == [file_receipt(work / "source-labels" / name, urmp.NOTES_MAX) for name in source_label_names()],
            "Frozen original annotation bytes changed")
    bindings = [checked_case(case, work / "corpus" / case["file"]) for case in cases]
    require(isinstance(frozen.get("cases"), list) and len(frozen["cases"]) == len(bindings),
            "Frozen PCM, geometry or annotation binding differs")
    for actual, expected in zip(frozen["cases"], bindings):
        scope.same_constants(actual, expected, "frozen PCM/geometry/annotation binding")
    for case, binding in zip(cases, bindings):
        name = case["id"]
        if name in URMP:
            original = evidence / (name + ".corpus.json")
            require(scope.read_json(original) == [case], "Recorded URMP manifest differs from source manifest")
            proof = scope.read_json(evidence / (name + ".urmp-sample-proof.json"))
            require(proof.get("corpus_sha256") == ev.digest(original), "URMP proof no longer binds its manifest")
            checked_urmp(case, binding, proof, scope.read_json(evidence / (name + ".urmp-receipt.json")), work / "source-labels")
    require(ev.digest(evidence / "musicnet.corpus.json") == tuning.CORPUS
            and scope.read_json(evidence / "musicnet.corpus.json") == cases[len(URMP):],
            "Frozen original MusicNet annotation manifest changed")
    proof = scope.read_json(evidence / "musicnet-mirror-proof.json")
    require(proof.get("schema") == "pianino-dettato-musicnet-mirror-v1"
            and proof.get("mirror_revision") == musicnet.MIRROR_REVISION
            and proof.get("source_base") == musicnet.BASE
            and proof.get("source_proof", {}).get("corpus_json_sha256") == tuning.CORPUS
            and proof.get("official_archive_equivalence_verified") is False
            and all(proof.get(k) is False for k in ("heldout_confirmed", "real_recordings_accepted", "release_accepted")),
            "MusicNet pinned source proof differs")
    return cases, bindings, frozen


def reference_result(path, case, process):
    scope.process_succeeded(process, "Fresh whole-source upstream")
    row = scope.read_json(path)
    scope.keys(row, ("engine", "source_commit", "device", "threads", "dependencies", "input_sha256",
                     "seconds", "notes", "drums"), "whole-source upstream result")
    require(row["engine"] == "upstream-2.0.1" and row["source_commit"] == ev.SOURCE
            and row["input_sha256"] == case["source_sha256"] and row["device"] == "cpu"
            and type(row["threads"]) is int and row["threads"] == 2
            and type(row["seconds"]) in (int, float) and math.isfinite(row["seconds"])
            and abs(row["seconds"] - case["seconds"]) <= 1 / case["rate"],
            "Fresh whole-source upstream source binding differs")
    require(row["dependencies"] == DEPENDENCIES, "Changed pinned upstream dependency versions")
    corpus_tools.valid_truth(row["notes"], row["seconds"])
    return row


def annotation_scores(case, notes):
    return dict(pitch=ev.annotation_comparison(case, notes), program=ev.annotation_comparison(case, notes, True))


def partition_nonregression(partition):
    """Only the observed, mutually unique pitched-note subset; coverage is explicit."""
    scope.integer(partition["unique_matches"], 0, corpus_tools.MAX_NOTES, "unique annotation matches")
    for side in ("before", "after"):
        for field in ("groups", "merged_pairs", "split_pairs"):
            scope.integer(partition[side][field], 0, corpus_tools.MAX_NOTES ** 2, "observed partition " + field)
    return (partition["unique_matches"] > 0
            and partition["after"]["merged_pairs"] <= partition["before"]["merged_pairs"]
            and partition["after"]["split_pairs"] <= partition["before"]["split_pairs"])


def candidate_metrics(case, baseline, candidate, upstream):
    result = scope.compare_candidate(case, baseline, candidate, upstream)
    quality = ev.partition_probe_quality(baseline, candidate, case["truth"], upstream, velocity_known=False)
    require(quality["identity_exact"] is True, "Recorded candidate changed source musical events")
    # Keep the existing complete-coverage partition metric unchanged. Its
    # historical `accepted` field is not an acceptance decision for this study.
    result.update(annotation=annotation_scores(case, candidate),
                  annotation_program_change=quality["annotation"],
                  annotation_nonregression=quality["annotation_nonregression"],
                  upstream_nonregression=quality["upstream_nonregression"],
                  observed_partition_nonregression=partition_nonregression(result["annotation_partition"]),
                  annotation_partition_scope="mutually-unique-pitched-onsets; incomplete coverage remains explicit",
                  unchanged_annotation_match_set_verified=True,
                  annotation_velocity_error=None, accepted=False, heldout_confirmed=False,
                  promoted=False, real_recordings_accepted=False, release_accepted=False,
                  production_default_changed=False)
    return result


def candidate_gates(candidate):
    if candidate is None:
        return dict(strict=False, nonregression=False, observed_partition=False, quality=False)
    require(candidate.get("identity_exact") is True and candidate.get("drum_events_exact") is True
            and candidate.get("unchanged_annotation_match_set_verified") is True,
            "Candidate identity is not verified")
    false_flags(candidate)
    for key in ("annotation_nonregression", "upstream_nonregression", "observed_partition_nonregression"):
        require(type(candidate.get(key)) is bool, "Invalid recorded candidate gate")
    strict = candidate["strict"]
    strict_pass = (strict["pitch"]["onset_f1"] >= THRESHOLDS["pitch_onset_f1"]
                   and strict["pitch"]["offset_f1"] >= THRESHOLDS["pitch_offset_f1"]
                   and strict["program"]["onset_f1"] >= THRESHOLDS["program_onset_f1"])
    require(strict.get("passed") is strict_pass, "Contradictory recorded strict upstream gate")
    observed = partition_nonregression(candidate["annotation_partition"])
    require(candidate["observed_partition_nonregression"] is observed, "Contradictory observed partition gate")
    nonregression = candidate["annotation_nonregression"] and candidate["upstream_nonregression"]
    for change, known in ((candidate["annotation_program_change"], False), (candidate["upstream"], True)):
        before, after = change["before_program_parity"], change["after_program_parity"]
        expected = (change["worsened"] == change["ambiguous"] == change["other"] == 0
                    and after["onset_f1"] >= before["onset_f1"] - THRESHOLDS["program_nonregression_tolerance"]
                    and after["offset_f1"] >= before["offset_f1"] - THRESHOLDS["program_nonregression_tolerance"])
        field = "upstream_nonregression" if known else "annotation_nonregression"
        require(candidate[field] is expected, "Contradictory recorded program nonregression")
        if not known:
            require(before["velocity_mae"] is None and after["velocity_mae"] is None,
                    "Recorded annotation velocity error must be null")
    return dict(strict=strict_pass, nonregression=nonregression, observed_partition=observed,
                quality=strict_pass and nonregression and observed)


def summarize(results):
    require(isinstance(results, list) and all(isinstance(r, dict) for r in results)
            and [r.get("case") for r in results] == list(COHORT), "Incomplete or reordered recorded results")
    measured, candidates, refusals = [], [], []
    for row in results:
        name = row["case"]
        require(type(row.get("measured")) is bool and row.get("source_sha256") == COHORT[name]["sha256"],
                "Invalid recorded result identity or measurement state")
        false_flags(row)
        receipt = row.get("scope")
        if isinstance(receipt, dict) and receipt.get("status") == "refused" and (
                row.get("scope_verified") is True or receipt.get("reason") in scope.REFUSALS | {"no-result"}):
            require(receipt.get("reason") in scope.REFUSALS | {"no-result"}
                    and row.get("candidate") is None, "Refused recorded case supplied a candidate")
            refusals.append(dict(case=name, reason=receipt["reason"], receipt_verified=row.get("scope_verified") is True,
                                 measured=row["measured"]))
        if not row["measured"]:
            require(row.get("candidate_quality_gate_pass") is False, "Incomplete case passed a candidate gate")
            continue
        scope.process_succeeded(row.get("reference"), "Recorded upstream")
        scope.process_succeeded(row.get("native"), "Recorded native")
        require(row.get("scope_verified") is True and isinstance(receipt, dict)
                and receipt.get("status") in ("candidate", "refused")
                and isinstance(row.get("baseline_midi_sha256"), str) and SHA.fullmatch(row["baseline_midi_sha256"])
                and row.get("source_geometry", {}).get("source_clock_verified") is True,
                "Measured recorded case lacks verified baseline/scope geometry")
        require(receipt["status"] != "refused" or receipt["reason"] != "no-result",
                "No-result cannot be a completed nonempty-baseline measurement")
        candidate = row.get("candidate")
        require((candidate is not None) == (receipt["status"] == "candidate"), "Recorded candidate availability contradicts scope")
        gates = candidate_gates(candidate)
        for gate, key in (("strict", "candidate_strict_gate_pass"), ("nonregression", "candidate_nonregression_gate_pass"),
                          ("observed_partition", "candidate_observed_partition_nonregression_gate_pass"),
                          ("quality", "candidate_quality_gate_pass")):
            require(row.get(key) is gates[gate], "Recorded result has a contradictory candidate gate")
        require(type(row.get("baseline_strict_gate_pass")) is bool
                and row["baseline_strict_gate_pass"] is row["baseline_strict"]["passed"],
                "Recorded baseline strict gate differs")
        measured.append(row)
        if candidate is not None:
            candidates.append(row)
    control = results[0].get("ordinary_control")
    ordinary = (isinstance(control, dict) and control.get("case") == ORDINARY_CONTROL and control.get("passed") is True)
    if ordinary:
        scope.process_succeeded(control.get("process"), "Ordinary Jupiter")
        require(control.get("midi_sha256") == results[0].get("baseline_midi_sha256"),
                "Ordinary Jupiter baseline bytes differ from scope baseline")
    complete = len(measured) == len(COHORT) and ordinary
    all_candidates = complete and len(candidates) == len(COHORT) and not refusals
    return dict(measurement_complete=complete, requested_cases=len(COHORT), measured_cases=len(measured),
                candidate_cases=len(candidates), candidate_refusals=refusals,
                unmeasured_cases=[r["case"] for r in results if not r["measured"]],
                ordinary_baseline_bytes_verified=ordinary,
                baseline_strict_gate_pass=complete and all(r["baseline_strict_gate_pass"] for r in measured),
                candidate_strict_gate_pass=all_candidates and all(r["candidate_strict_gate_pass"] for r in candidates),
                candidate_nonregression_gate_pass=all_candidates and all(r["candidate_nonregression_gate_pass"] for r in candidates),
                candidate_observed_partition_nonregression_gate_pass=all_candidates
                    and all(r["candidate_observed_partition_nonregression_gate_pass"] for r in candidates),
                candidate_quality_gate_pass=all_candidates and all(r["candidate_quality_gate_pass"] for r in candidates),
                **FLAGS)


def process_outputs(evidence, labels):
    outputs = []
    for label in labels:
        for suffix in (".stdout.txt", ".stderr.txt", ".time.txt", ".measurement.json"):
            path = evidence / (label + suffix)
            if path.is_file() and not path.is_symlink():
                # Empty stdout/stderr are meaningful evidence for failures.
                require(path.stat().st_size <= 32 * 1024 * 1024, "Oversized process evidence")
                outputs.append(dict(file=path.name, bytes=path.stat().st_size, sha256=ev.digest(path)))
    return outputs


def actual_processes(results):
    rows = dict(whole_source_reference=[], scope_native=[], ordinary_control=[])
    attempts = dict.fromkeys(rows, 0)
    for row in results:
        for kind, field in (("whole_source_reference", "reference"), ("scope_native", "native"),
                            ("ordinary_control", "ordinary_control")):
            attempts[kind] += kind in row.get("attempted_processes", [])
            value = row.get(field)
            if field == "ordinary_control" and isinstance(value, dict):
                value = value.get("process")
            if isinstance(value, dict):
                rows[kind].append(value)
    return {kind: dict(attempted=attempts[kind], measurement_receipts=len(values),
                      completed_exit_zero=sum(v.get("exit_code") == 0 and v.get("timeout") is False for v in values),
                      timed_out=sum(v.get("timeout") is True for v in values))
            for kind, values in rows.items()}


def evaluate(work, host, source, case_timeout):
    scope.integer(case_timeout, 60, 1800, "recorded case timeout")
    cases, bindings, frozen = checked_corpus(work)
    evidence = work / "evidence"
    require(not (evidence / REPORT_NAME).exists() and not (evidence / PLAN_NAME).exists(),
            "Use a fresh cohort preparation; recorded inference is never resumed or repeated")
    model_rows = ev.verify_models(work / "models")
    require(scope.read_json(evidence / "graph-verification.json").get("passed") is True,
            "Original graph verification did not pass")
    require(host.is_file() and not host.is_symlink(), "Missing regular native executable")
    host_sha = ev.digest(host)
    require(subprocess.check_output(["git", "-C", str(source), "rev-parse", "HEAD"], text=True).strip() == ev.SOURCE
            and not subprocess.check_output(["git", "-C", str(source), "status", "--porcelain", "--untracked-files=no"],
                                            text=True).strip(), "Changed pinned upstream source")
    source_files = [Path(module.__file__).resolve() for module in
                    (ev, scope, corpus_tools, musicnet, musicnet_verified, recording_summary,
                     tuning, urmp, ev.dettato_context_parity)] + [Path(__file__).resolve()]
    helpers = {path.name: ev.digest(path) for path in source_files}
    env = scope.clean_environment(os.environ)
    plan = dict(whole_source_reference=5, scope_native=5, ordinary_control=1,
                reference_context=0, partition_probe=0, global_probe=0,
                case_timeout_seconds=case_timeout, maximum_inference_processes=11)
    ev.write_json(evidence / PLAN_NAME, dict(cases=list(COHORT), cohort_sha256=ev.digest(evidence / COHORT_NAME),
                  native_sha256=host_sha, evaluator_sources=helpers, execution_plan=plan,
                  thresholds=THRESHOLDS, environment=scope.environment_binding(env),
                  reference_scope="one-transcribe-call-on-complete-staged-WAV", **FLAGS))
    results = []
    for case, binding in zip(cases, bindings):
        name = case["id"]
        label = name + ".instrument-scope"
        midi = evidence / (label + ".baseline.mid")
        row = dict(binding, kind="recorded", measured=False, scope=None, scope_verified=False, candidate=None,
                   baseline_strict_gate_pass=False, candidate_strict_gate_pass=False,
                   candidate_nonregression_gate_pass=False, candidate_observed_partition_nonregression_gate_pass=False,
                   candidate_quality_gate_pass=False, attempted_processes=[], **FLAGS)
        failures, reference, native = [], None, None
        # The second process still executes when the first fails. No case is
        # selected or excluded using another case's recognition or refusal.
        try:
            row["attempted_processes"].append("whole_source_reference")
            process, _ = ev.measured([sys.executable, "-B", Path(ev.__file__).resolve(), "reference-child",
                "--work", work, "--source", source, "--case", name], evidence, name + ".reference", case_timeout, env)
            row["reference"] = process
            reference = reference_result(evidence / (name + ".reference.json"), case, process)
            row["reference_result"] = file_receipt(evidence / (name + ".reference.json"))
        except (ValueError, KeyError, OSError) as exc:
            failures.append("upstream: " + str(exc))
        try:
            row["attempted_processes"].append("scope_native")
            process, stdout = ev.measured([host, "--dettato-native-instrument-scope", work / "models",
                                          work / "corpus" / case["file"], midi], evidence, label, case_timeout, env)
            row["native"] = process
            raw_scope, scope_error = None, None
            try:
                raw_scope = scope.scope_receipt(evidence / (label + ".stderr.txt"))
                row["scope"] = {key: value for key, value in raw_scope.items() if key != "midi_hex"}
            except (ValueError, KeyError, OSError) as exc:
                scope_error = str(exc)
            notes, diagnostic, geometry = scope.native_result(evidence, label, stdout, midi, case, process,
                                                              frames=binding["source_frames"])
            row.update(baseline_midi_sha256=ev.digest(midi), baseline_midi=file_receipt(midi),
                       source_geometry=geometry, native_configuration=scope.configuration_binding(diagnostic))
            native = notes, diagnostic
            row["baseline_annotation"] = annotation_scores(case, notes)
            if reference is not None:
                upstream = reference["notes"]
                row.update(baseline_strict=scope.strict_scores(upstream, notes),
                           reference_annotation=annotation_scores(case, upstream),
                           baseline_source_quality=ev.source_instrument_quality(case, notes, upstream))
                row["baseline_strict_gate_pass"] = row["baseline_strict"]["passed"]
            require(raw_scope is not None, scope_error or "Missing native scope receipt")
            checked, data, candidate = scope.validate_scope(raw_scope, midi.read_bytes(), binding["source_frames"],
                                                            binding["source_rate"], diagnostic)
            row.update(scope=checked, scope_verified=True)
            if data is not None:
                target = evidence / (label + ".candidate.mid")
                with target.open("xb") as stream:
                    stream.write(data)
                require(ev.midi_events(target, case["seconds"]) == candidate, "Independent candidate SMF readers disagree")
                row["candidate_midi"] = file_receipt(target)
            if reference is not None:
                upstream = reference["notes"]
                if data is not None:
                    row["candidate"] = candidate_metrics(case, notes, candidate, upstream)
                    row["candidate"]["midi_sha256"] = ev.digest(target)
                    gates = candidate_gates(row["candidate"])
                    row.update(candidate_strict_gate_pass=gates["strict"], candidate_nonregression_gate_pass=gates["nonregression"],
                               candidate_observed_partition_nonregression_gate_pass=gates["observed_partition"],
                               candidate_quality_gate_pass=gates["quality"])
        except (ValueError, KeyError, OSError) as exc:
            failures.append("native/readback: " + str(exc))
        if name == ORDINARY_CONTROL and native is not None:
            try:
                row["attempted_processes"].append("ordinary_control")
                row["ordinary_control"] = scope.ordinary_control(work, host, case, env, midi, native[1], case_timeout,
                                                                  frames=binding["source_frames"])
            except (ValueError, KeyError, OSError) as exc:
                failures.append("ordinary Jupiter: " + str(exc))
                control = evidence / (name + ".ordinary.measurement.json")
                row["ordinary_control"] = dict(case=name, passed=False)
                if control.is_file() and not control.is_symlink():
                    try:
                        row["ordinary_control"]["process"] = scope.read_json(control)
                    except (ValueError, KeyError, OSError) as exc:
                        failures.append("ordinary process receipt: " + str(exc))
        try:
            require(ev.digest(host) == host_sha and checked_case(case, work / "corpus" / case["file"]) == binding,
                    "Recorded input or native host changed during measurement")
        except (ValueError, KeyError, OSError) as exc:
            failures.append("postflight: " + str(exc))
        labels = [name + ".reference", label] + ([name + ".ordinary"] if name == ORDINARY_CONTROL else [])
        try:
            row["process_outputs"] = process_outputs(evidence, labels)
        except (ValueError, KeyError, OSError) as exc:
            failures.append("process evidence: " + str(exc))
            row["process_outputs"] = []
        row["measured"] = not failures and reference is not None and row["scope_verified"]
        if failures:
            row.update(failures=failures, candidate_quality_gate_pass=False)
        results.append(row)
        ev.write_json(evidence / (label + ".json"), row)
        print("M1_DETTATO_RECORDED_SCOPE_CASE", name,
              "measured=" + str(row["measured"]), "scope=" + str((row["scope"] or {}).get("status")),
              "candidate_quality=" + str(row["candidate_quality_gate_pass"]), flush=True)
    postflight = []
    try:
        require(checked_corpus(work)[2] == frozen and ev.verify_models(work / "models") == model_rows
                and ev.digest(host) == host_sha and {path.name: ev.digest(path) for path in source_files} == helpers,
                "Recorded cohort, weights, native host or evaluator changed during execution")
    except (ValueError, KeyError, OSError) as exc:
        postflight.append(str(exc))
    summary = summarize(results)
    if postflight:
        summary.update(measurement_complete=False, candidate_quality_gate_pass=False,
                       candidate_strict_gate_pass=False, candidate_nonregression_gate_pass=False,
                       candidate_observed_partition_nonregression_gate_pass=False, baseline_strict_gate_pass=False)
    report = dict(schema=SCHEMA, scope=scope.SCOPE, **summary, results=results,
        model_lock_sha256=ev.LOCK, original_source_commit=ev.SOURCE, native_sha256=host_sha,
        corpus_sha256=ev.digest(evidence / "corpus.json"), cohort_sha256=ev.digest(evidence / COHORT_NAME),
        model_files=model_rows, evaluator_sources=helpers, environment=scope.environment_binding(env),
        execution_plan=plan, actual_processes=actual_processes(results), strict_thresholds=THRESHOLDS,
        postflight_failures=postflight,
        development_only=True, feature_scope="context", decision_scope="source",
        whole_source_feature_parity=False, whole_source_f64_parity=False, feature_tensor_values_verified=False,
        original_full_composition_gate_unchanged=True, synthetic_gate_changed=False,
        partition_gate_scope="nonempty fixed unique annotation matches; full coverage reported independently",
        performance=ev.performance_summary(results),
        performance_scope="combined-baseline-and-experimental-decision-process; ordinary-control reported separately",
        cooperative_cancellation_measured=False, process_timeout_is_cancellation_proof=False)
    ev.write_json(evidence / REPORT_NAME, report)
    print("M1_DETTATO_RECORDED_SCOPE_MEASUREMENT", "complete=" + str(report["measurement_complete"]),
          "candidate_quality=" + str(report["candidate_quality_gate_pass"]),
          "refusals=" + str(len(report["candidate_refusals"])), "development only", flush=True)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    stage = actions.add_parser("prepare")
    for option in ("work", "urmp-jupiter", "urmp-spring", "musicnet", "musicnet-root", "models"):
        stage.add_argument("--" + option, type=Path, required=True)
    run = actions.add_parser("evaluate")
    for option in ("work", "host", "source"):
        run.add_argument("--" + option, type=Path, required=True)
    run.add_argument("--case-timeout", type=int, default=1800)
    args = parser.parse_args()
    if args.action == "prepare":
        prepare(args.work, args.urmp_jupiter, args.urmp_spring, args.musicnet, args.musicnet_root, args.models)
    elif not evaluate(args.work, args.host, args.source, args.case_timeout)["measurement_complete"]:
        raise SystemExit(2)


if __name__ == "__main__":
    main()
