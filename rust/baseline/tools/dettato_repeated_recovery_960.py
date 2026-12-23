#!/usr/bin/env python3
"""Actual 960-second Dettato: two interrupted attempts and a fresh oracle.

Synthetic input at the original 44.1 kHz source clock with nonzero offset.
All 60 contexts actually run the pinned four graphs. Two independent
process interruptions and three numbered attempts exercise prefix durability.
This intermediate gate is NOT the maximum-duration continuous test.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import time
import wave

import dettato_eval as ev
from dettato_queue_acceptance import command, env, immutable_files, values

RATE, SECONDS, OFFSET = 44100, 960, 5
FRAMES = RATE * SECONDS
SEGMENTS = (SECONDS + 15) // 16
MAX_TOTAL = 192 * 1024 * 1024
MAX_BLOCK = 8 * 1024 * 1024
MANIFEST = "dettato-checkpoints.manifest"
HEADER = 108
LIMIT = 20_400  # Independent runner deadline; native six-hour cap is unchanged.
CUTS = (17, 39)
FINAL = len(CUTS) + 1
require = ev.require


def truth():
    result = []
    for start in range(0, SECONDS, 32):
        for on, off, pitch in ((.25, .75, 60), (7.5, 8.1, 64),
                               (15.25, 16.12, 67), (16.35, 16.85, 72),
                               (23.0, 23.6, 65), (29.0, 30.25, 69)):
            if start + off <= SECONDS:
                result.append(ev.note(start + on, start + off, pitch))
    return result


def make_sources(work):
    phrase = work / "phrase.wav"
    ev.fixture(phrase, RATE, 32, truth()[:6])
    with wave.open(str(phrase), "rb") as audio:
        raw = audio.readframes(32 * RATE)
    source, selected = work / "source.wav", work / "selected.wav"
    for path, full in ((source, True), (selected, False)):
        with path.open("xb") as stream, wave.open(stream, "wb") as out:
            out.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
            if full:
                out.writeframesraw(struct.pack("<h", 137) * (OFFSET * RATE))
            for start in range(0, SECONDS, 32):
                out.writeframesraw(raw[:min(32, SECONDS-start)*RATE*2])
            if full:
                out.writeframesraw(struct.pack("<h", -137) * RATE)
    return source, selected


def pcm_digest(path, frames):
    with wave.open(str(path), "rb") as audio:
        require((audio.getframerate(), audio.getnchannels(), audio.getsampwidth(),
                 audio.getnframes(), audio.getcomptype()) == (RATE, 1, 2, frames, "NONE"),
                "Unexpected native PCM geometry")
        digest = sha256()
        for block in iter(lambda: audio.readframes(65536), b""):
            digest.update(block)
        return digest.hexdigest()


def models_at(work, evidence):
    models = work / "models"
    models.mkdir()
    for name, revision, filename, size, digest in ev.pinned_files():
        folder = models / name
        folder.mkdir(exist_ok=True)
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      folder / filename, size, digest)
    rows = ev.verify_models(models)
    ev.write_json(evidence / "weights.json", rows)
    return models


def segments(log):
    rows = []
    for line in log.splitlines():
        if not line.startswith("stage=segment;"):
            continue
        m = re.fullmatch(r"stage=segment;done=(\d+);total=(\d+);source=(restored|computed)", line)
        require(m is not None, "Malformed native segment progress")
        index, total, kind = m.groups()
        require(int(index) == len(rows)+1 and int(total) == SEGMENTS and len(rows) < SEGMENTS,
                "Wrong native segment geometry or order")
        rows.append(kind)
    return rows


def block_record(raw, manifest, index):
    require(0 <= index < SEGMENTS and HEADER + 45 <= len(raw) <= MAX_BLOCK
            and raw[:8] == b"PNDTCHK1" and raw[8:40] == sha256(manifest).digest()
            and struct.unpack_from("<I", raw, 40)[0] == index
            and raw[76:108] == sha256(raw[HEADER:]).digest(),
            "Wrong Dettato block identity or digest")
    cursor = HEADER

    def take(n):
        nonlocal cursor
        require(0 <= n <= len(raw)-cursor, "Truncated Dettato context")
        data = raw[cursor:cursor+n]
        cursor += n
        return data

    def u32():
        return struct.unpack("<I", take(4))[0]

    def f64():
        value = struct.unpack("<d", take(8))[0]
        require(math.isfinite(value), "Nonfinite context value")
        return value

    tuning = f64()
    counts = [u32() for _ in range(7)]
    drum_kind = take(1)[0]
    router = f64()
    require(drum_kind in (0, 1, 2) and
            (0 <= router <= 1 if drum_kind else router == 0)
            and counts[6] <= 1024, "Invalid context metadata")
    notes = drums = 0
    for _ in range(counts[6]):
        program, drum, named = take(3)
        require(program <= 127 and drum in (0, 1) and named in (0, 1),
                "Invalid context track")
        if named:
            size = u32()
            require(size <= 1024, "Oversize context track name")
            take(size).decode("utf-8", errors="strict")
        count = u32()
        notes += count
        require(notes <= 200000 and count*32 <= len(raw)-cursor, "Context note limit")
        if drum:
            drums += count
        for _ in range(count):
            on, off, pitch, velocity = (f64() for _ in range(4))
            require(pitch.is_integer() and 0 <= pitch <= 127 and 1 <= velocity <= 127,
                    "Invalid context note")
    require(cursor == len(raw) and drums == counts[5] and (not drums or drum_kind != 0),
            "Context payload closure differs")
    return dict(index=index, bytes=len(raw), sha256=sha256(raw).hexdigest(),
                pcm_sha256=raw[44:76].hex(), payload_sha256=raw[76:108].hex(),
                tracks=counts[6], notes=notes, drum_hits=drums, drum_model=drum_kind,
                tuning_cents=tuning)


def inventory(cache):
    manifest = (cache / MANIFEST).read_bytes()
    require(0 < len(manifest) <= 4096, "Wrong Dettato manifest bound")
    entries = sorted(cache.glob("segment-*.pchk"))
    require(len(entries) <= SEGMENTS and len(list(cache.iterdir())) == len(entries)+1,
            "Unexpected cache members")
    rows = []
    for i, path in enumerate(entries):
        require(path.name == f"segment-{i:06}.pchk" and path.is_file() and not path.is_symlink(),
                "Noncontiguous or redirected checkpoint")
        require(path.stat().st_size <= MAX_BLOCK, "Oversize checkpoint")
        rows.append(block_record(path.read_bytes(), manifest, i))
    require(len(manifest) + sum(r["bytes"] for r in rows) <= MAX_TOTAL, "Checkpoint total limit")
    return manifest, rows


def owned(evidence, name, argv, deadline, interrupt=None):
    """Observe actual native Windows counters, kill only the child we own."""
    require(os.name == "nt", "Actual long gate is Windows only")
    from recognition_input_efficiency import memory, cpu_time
    out, err = evidence / (name+".stdout.txt"), evidence / (name+".stderr.txt")
    started = time.perf_counter_ns()
    peak, stopped = 0, False
    with out.open("xb") as stdout, err.open("xb") as stderr:
        child = subprocess.Popen([str(x) for x in argv], stdout=stdout, stderr=stderr, env=env())
        try:
            while child.poll() is None:
                peak = max(peak, memory(int(child._handle)))
                if time.monotonic() >= deadline:
                    log = out.read_text(encoding="utf-8", errors="replace")
                    ev.write_json(evidence/(name+".deadline.json"), dict(
                        elapsed_ns=time.perf_counter_ns()-started, peak_bytes=peak,
                        committed_progress=segments(log), deadline_expired=True))
                    raise ValueError("Bounded native intermediate gate expired")
                if interrupt is not None:
                    log = out.read_text(encoding="utf-8", errors="replace")
                    if interrupt(log):
                        require(child.poll() is None, "Worker completed before interruption")
                        child.kill()
                        stopped = True
                        break
                time.sleep(.10)
            code = child.wait(timeout=30)
            cpu = cpu_time(int(child._handle))
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=30)
    require(peak > 0 and cpu >= 0 and
            (code != 0 and stopped if interrupt else code == 0 and not stopped),
            f"Actual native process failed: {name}, exit={code}")
    row = dict(exit_code=code, forced_exit=stopped,
               wall_ns=time.perf_counter_ns()-started, cpu_ns=cpu, peak_bytes=peak)
    ev.write_json(evidence / (name+".measurement.json"), row)
    return row


def run(arm, worker, host, work, evidence, commit):
    require(re.fullmatch("[0-9a-f]{40}", commit) and
            subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == commit,
            "Wrong exact source")
    work.mkdir(parents=True, exist_ok=False)
    evidence.mkdir(parents=True, exist_ok=False)
    source, selected = make_sources(work)
    source_sha = ev.digest(source)
    selected_pcm = pcm_digest(selected, FRAMES)
    models = models_at(work, evidence)
    deadline = time.monotonic() + LIMIT
    stats = {}
    result_path = evidence / "result.mid"
    report = dict(schema="pianino.dettato.repeated-recovery-960s.v1", commit=commit, arm=arm,
                  model_lock_sha256=ev.LOCK, rate=RATE, frames=FRAMES, segments=SEGMENTS,
                  source_frames=RATE*(OFFSET+SECONDS+1), start_us=OFFSET*1000000,
                  end_us=(OFFSET+SECONDS)*1000000, source_sha256=source_sha,
                  pcm_sha256=selected_pcm, worker_sha256=ev.digest(worker),
                  host_sha256=ev.digest(host), actual_inference=True,
                  musical_quality_admission=False, release_accepted=False)
    if arm == "fresh":
        stats["fresh"] = owned(evidence, "fresh", [host, "--dettato-native", models,
                                                   selected, result_path], deadline)
        direct = json.loads((evidence/"fresh.stdout.txt").read_text(encoding="utf-8"))
        require(direct["status"] == "completed" and direct["engine"] == "dettato-native"
                and direct["segments"] == SEGMENTS and direct["source_rate"] == RATE,
                "Wrong independent native execution")
        report["notes"] = direct["notes"]
    else:
        root = work / "queue"

        def call(name, *args, code=0):
            return command(evidence, name, [worker, *args], code=code, timeout=300)[0]

        call("init", "--recognition-dettato-audio-init", root)
        start, end = OFFSET*1000000, (OFFSET+SECONDS)*1000000
        call("past-source", "--recognition-range-plan", root, source, start, end+2000000, code=3)
        plan = values(call("plan", "--recognition-range-plan", root, source, start, end))
        require(plan["engine"] == "dettato-native" and plan["source.sha256"] == source_sha
                and plan["samples"] == str(FRAMES) and plan["writes"] == "none"
                and plan["selection.first-frame"] == str(OFFSET*RATE)
                and plan["selection.end-frame"] == str((OFFSET+SECONDS)*RATE),
                "Wrong approved source range")
        job_id = plan["plan.sha256"][:32]
        call("add", "--recognition-range-add", root, job_id, source, plan["plan.sha256"], start, end)
        job = root / "jobs" / job_id
        require(ev.digest(job/"source.wav") == source_sha
                and ev.digest(job/"input.wav") == plan["input.sha256"]
                and pcm_digest(job/"input.wav", FRAMES) == selected_pcm, "Selected PCM differs")
        cache = job / "dettato-checkpoints"
        previous_blocks = []
        immutable_history = {}
        manifest = None
        for number, cutoff in enumerate(CUTS, 1):
            attempt = job / "attempts" / f"{number:08}"
            def interrupt(log):
                if (f"stage=segment;done={cutoff};total={SEGMENTS};source=computed" in log.splitlines()
                        and f"stage=Transcriber;segment={cutoff+1};total={SEGMENTS}" in log.splitlines()):
                    require((cache/f"segment-{cutoff-1:06}.pchk").is_file(), "No committed checkpoint")
                    call(f"live-recover-refused-{number}", "--recognition-recover", root, job_id, number, code=3)
                    return True
                return False
            verb = "--recognition-dettato-run-checkpoint" if number == 1 else "--recognition-dettato-resume"
            label = f"interrupted-{number}"
            stats[label] = owned(evidence, label, [worker, verb, root, job_id, number, models],
                                 deadline, interrupt)
            require(not (attempt/"transcription.mid").exists() and not (attempt/"outcome.manifest").exists(),
                    "Interrupted task published a final result")
            actual_manifest, prefix = inventory(cache)
            if manifest is None:
                manifest = actual_manifest
                shutil.copyfile(cache/MANIFEST, evidence/MANIFEST)
            require(actual_manifest == manifest and len(prefix) == cutoff
                    and prefix[:len(previous_blocks)] == previous_blocks,
                    "Repeated interruption changed the durable prefix")
            require(all(immutable_files(job/"attempts"/old) == history
                        for old, history in immutable_history.items()), "Older attempt changed")
            recovered = values(call(f"recover-{number}", "--recognition-recover", root, job_id, number))
            require(recovered["status"] == "interrupted", "Actual interruption not recovered")
            immutable_history[attempt.name] = immutable_files(attempt)
            ev.write_json(evidence/f"prefix-{number}.json", prefix)
            ev.write_json(evidence/f"history-{number}.json", immutable_history[attempt.name])
            call(f"retry-{number}", "--recognition-retry", root, job_id, number)
            inspected = values(call(f"inspect-prefix-{number}", "--recognition-dettato-checkpoints", root, job_id, number+1))
            require(inspected["segments.completed"] == str(cutoff) and inspected["segments.total"] == str(SEGMENTS)
                    and inspected["writes"] == "none" and inventory(cache) == (manifest, prefix),
                    "Retry or inspection changed checkpoint bytes")
            previous_blocks = prefix
        final_attempt = job/"attempts"/f"{FINAL:08}"
        stats["resumed"] = owned(evidence, "resumed",
            [worker, "--recognition-dettato-resume", root, job_id, FINAL, models], deadline)
        checked = values(call("inspect-complete", "--recognition-dettato-checkpoints", root, job_id, FINAL))
        final_manifest, blocks = inventory(cache)
        ev.write_json(evidence/"blocks.json", blocks)
        ev.write_json(evidence/"history-after.json", {old: immutable_files(job/"attempts"/old)
                                                       for old in immutable_history})
        terminal = values((evidence/"resumed.stdout.txt").read_text(encoding="utf-8"))
        require(terminal.get("status") == "ready",
                "Native repeated recovery ended: " + str(terminal.get("status")) +
                "; verified prefix " + str(len(blocks)) + "/" + str(SEGMENTS))
        require(checked["segments.completed"] == str(SEGMENTS) and checked["writes"] == "none"
                and final_manifest == manifest and len(blocks) == SEGMENTS
                and blocks[:len(previous_blocks)] == previous_blocks
                and all(immutable_files(job/"attempts"/old) == history
                        for old, history in immutable_history.items()), "Completed prefix or history changed")
        result = values(call("result", "--recognition-check-result", root, job_id, FINAL))
        require(result["status"] == "verified" and result["samples"] == str(FRAMES)
                and ev.digest(final_attempt/"transcription.mid") == result["result.sha256"],
                "Wrong verified MIDI result")
        shutil.copyfile(final_attempt/"transcription.mid", result_path)
        export = work/"export"
        receipt = values(call("export", "--recognition-export-result", root, job_id, FINAL,
                              result["result.sha256"], export, result["outcome.sha256"]))
        require(receipt["input-audio"] == "excluded" and not list(export.rglob("*.wav")),
                "Export leaked source")
        detached = work/"queue-offline"
        root.rename(detached)
        try:
            call("check-export", "--recognition-check-export", export, receipt["receipt.sha256"])
            shutil.copyfile(export/"transcription.mid", evidence/"exported.mid")
        finally:
            detached.rename(root)
        require((evidence/"exported.mid").read_bytes() == result_path.read_bytes()
                and all(immutable_files(job/"attempts"/old) == history
                        for old, history in immutable_history.items()) and inventory(cache) == (manifest, blocks)
                and ev.digest(job/"source.wav") == source_sha
                and pcm_digest(job/"input.wav", FRAMES) == selected_pcm, "Export mutated data")
        shutil.copytree(cache, evidence/"checkpoints")
        shutil.copyfile(job/"job.manifest", evidence/"job.manifest")
        shutil.copyfile(final_attempt/"outcome.manifest", evidence/"outcome.manifest")
        report.update(notes=int(result["notes"]), input_sha256=plan["input.sha256"],
                      outcome_sha256=result["outcome.sha256"], first_attempt_immutable=True,
                      input_audio_excluded=True, prefixes=list(CUTS), attempts=FINAL)
    require(ev.digest(source) == source_sha and pcm_digest(selected, FRAMES) == selected_pcm,
            "Original source changed")
    ev.verify_models(models)
    clock = ev.inspect_native_smf(result_path.read_bytes(), SECONDS)
    require(report["notes"] == len(clock["notes"]), "Native MIDI count differs")
    report.update(midi_sha256=ev.digest(result_path), processes=stats,
                  synthetic_metrics=ev.compare(truth(), clock["notes"]))
    ev.write_json(evidence/"check.json", report)
    print(json.dumps(report, sort_keys=True), flush=True)


def readback(folder, commit, arm):
    report = ev.read_json(folder/"check.json")
    require(report["schema"] == "pianino.dettato.repeated-recovery-960s.v1" and report["commit"] == commit
            and report["arm"] == arm and report["actual_inference"] is True
            and report["musical_quality_admission"] is False and report["release_accepted"] is False
            and (report["rate"], report["frames"], report["segments"]) == (RATE, FRAMES, SEGMENTS)
            and report["source_frames"] == RATE*(OFFSET+SECONDS+1)
            and report["start_us"] == OFFSET*1000000 and report["end_us"] == (OFFSET+SECONDS)*1000000
            and report["model_lock_sha256"] == ev.LOCK, "Invalid long gate identity")
    expected = [dict(model=n, revision=r, file=f, bytes=s, sha256=h)
                for n,r,f,s,h in ev.pinned_files()]
    require(ev.read_json(folder/"weights.json") == expected, "Model receipt differs")
    for key in ("source_sha256", "pcm_sha256", "worker_sha256", "host_sha256", "midi_sha256"):
        require(re.fullmatch("[0-9a-f]{64}", report[key]), "Invalid retained hash")
    result = (folder/"result.mid").read_bytes()
    clock = ev.inspect_native_smf(result, SECONDS)
    require(sha256(result).hexdigest() == report["midi_sha256"] and len(clock["notes"]) == report["notes"]
            and ev.compare(truth(), clock["notes"]) == report["synthetic_metrics"], "MIDI readback differs")
    wanted = ("fresh",) if arm == "fresh" else (*[f"interrupted-{n}" for n in range(1, FINAL)], "resumed")
    require(set(report["processes"]) == set(wanted), "Process measurement inventory")
    for name in wanted:
        stat = report["processes"][name]
        require(stat == ev.read_json(folder/(name+".measurement.json"))
                and stat["wall_ns"] > 0 and stat["cpu_ns"] >= 0 and stat["peak_bytes"] > 0
                and stat["forced_exit"] is name.startswith("interrupted-")
                and (stat["exit_code"] != 0) == name.startswith("interrupted-"), "Process receipt differs")
    if arm == "resume":
        manifest, blocks = inventory(folder/"checkpoints")
        meta = values(manifest.decode("ascii"))
        require(len(blocks) == SEGMENTS and blocks == ev.read_json(folder/"blocks.json")
                and report["prefixes"] == list(CUTS) and report["attempts"] == FINAL
                and all(blocks[:cutoff] == ev.read_json(folder/f"prefix-{n}.json")
                        for n, cutoff in enumerate(CUTS, 1))
                and meta["job.sha256"] == ev.digest(folder/"job.manifest")
                and meta["source.sha256"] == report["input_sha256"]
                and meta["models.lock.sha256"] == ev.LOCK and meta["rate"] == str(RATE)
                and meta["original.rate"] == str(RATE) and meta["samples"] == str(FRAMES)
                and meta["segments"] == str(SEGMENTS) and meta["profile"] == "release"
                and "cpu.target" not in meta, "Checkpoint identity mismatch")
        require(ev.read_json(folder/"history-after.json") ==
                {f"{n:08}": ev.read_json(folder/f"history-{n}.json") for n in range(1, FINAL)},
                "Historical attempt inventory differs")
        previous = 0
        for n, cutoff in enumerate(CUTS, 1):
            require(segments((folder/f"interrupted-{n}.stdout.txt").read_text(encoding="utf-8")) ==
                    ["restored"]*previous + ["computed"]*(cutoff-previous)
                    and values((folder/f"recover-{n}.stdout.txt").read_text(encoding="utf-8"))["status"] == "interrupted",
                    "Actual repeated recovery progress differs")
            previous = cutoff
        require(segments((folder/"resumed.stdout.txt").read_text(encoding="utf-8")) ==
                ["restored"]*previous + ["computed"]*(SEGMENTS-previous)
                and values((folder/"resumed.stdout.txt").read_text(encoding="utf-8"))["status"] == "ready"
                and ev.digest(folder/"outcome.manifest") == report["outcome_sha256"]
                and (folder/"exported.mid").read_bytes() == result
                and report["first_attempt_immutable"] is True and report["input_audio_excluded"] is True,
                "Native recovery or detached export differs")
    return report


def compare_arms(folder, commit):
    a, b = (readback(folder/arm, commit, arm) for arm in ("resume", "fresh"))
    require(a["source_sha256"] == b["source_sha256"] and a["pcm_sha256"] == b["pcm_sha256"]
            and a["midi_sha256"] == b["midi_sha256"] and a["notes"] == b["notes"]
            and (folder/"resume/result.mid").read_bytes() == (folder/"fresh/result.mid").read_bytes(),
            "Independent fresh and resumed MIDI differ")
    print(json.dumps(dict(seconds=SECONDS, rate=RATE, segments=SEGMENTS, restored=CUTS[-1],
                          computed=SEGMENTS-CUTS[-1], attempts=FINAL, interruptions=list(CUTS),
                          notes=a["notes"], midi_sha256=a["midi_sha256"],
                          exact_fresh_resume=True, musical_quality_admission=False,
                          release_accepted=False), sort_keys=True), flush=True)


def self_test():
    assert SEGMENTS == 60 and FRAMES == 42_336_000 and len(truth()) == 180 and CUTS == (17, 39)
    manifest = b"synthetic manifest"
    payload = struct.pack("<d7IBd", 0., 0, 0, 0, 0, 0, 0, 0, 0, 0.)
    raw = b"PNDTCHK1" + sha256(manifest).digest() + struct.pack("<I", 0) + bytes(32)
    raw += sha256(payload).digest() + payload
    assert block_record(raw, manifest, 0)["notes"] == 0
    for damaged in (raw[:-1], raw[:-1]+b"\x01", raw[:40]+struct.pack("<I", 1)+raw[44:]):
        try:
            block_record(damaged, manifest, 0)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted corrupt checkpoint")
    assert segments(f"stage=segment;done=1;total={SEGMENTS};source=computed") == ["computed"]
    for bad in ("stage=segment;done=2;total=60;source=computed",
                "stage=segment;done=1;total=59;source=computed"):
        try:
            segments(bad)
        except ValueError:
            pass
        else:
            raise AssertionError("Accepted incorrect progress")
    print("PN_DETTATO_LONG_READER_CONTROLS_PASS")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    sub.add_parser("self-test")
    native = sub.add_parser("run")
    native.add_argument("arm", choices=("resume", "fresh"))
    for name in ("worker", "host", "work", "evidence"):
        native.add_argument(name, type=lambda p: Path(p).resolve())
    native.add_argument("commit")
    reader = sub.add_parser("readback")
    reader.add_argument("folder", type=Path)
    reader.add_argument("commit")
    args = parser.parse_args()
    if args.mode == "self-test":
        self_test()
    elif args.mode == "run":
        run(args.arm, args.worker, args.host, args.work, args.evidence, args.commit)
    else:
        compare_arms(args.folder, args.commit)


if __name__ == "__main__":
    main()
