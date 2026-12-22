#!/usr/bin/env python3
"""Development comparison of pinned original Transkun V2 against the two
native engines, on exact MusicNet annotated PCM. No product integration.

Only source-derived metrics and identities are published. Never upload the
recordings, model weights, environment or MIDI as a distribution package.
MusicNet annotations do not include reference velocity or pedal. Source
training exposure is unverified; this is NOT an independent final holdout.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import time
import wave

import dettato_corpus as corpus
import dettato_eval as ev
import dettato_musicnet_mirror as mirror
from recognition_quality import parse_midi, read_regular, pitch_only

ROOT = Path(__file__).resolve().parents[2]
PLAN = ROOT / "fixtures" / "recognition" / "transkun-development-plan.json"
UPSTREAM = "c5cb8370e17b4a1650b5971ba87ee4b0d208e5b6"
BASIC_REV = "9991303bba609a3b93089d13ec80d1d495083596"
BASIC_SHA = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
MODEL_FILES = {
    "LICENSE": (1066, "c9b219d221b3b97cb706fb839c5c98bab6dc37fa"),
    "transkun/pretrained/2.0.conf": (782, "a55c47b5c7be42e4e2f2b9382fbc0ced6cf6c6b1"),
    "transkun/pretrained/2.0.pt": (56408978, "42183f2e0ce08017b74675a2ccf9f2e88732dfc9"),
}
ARMS = ("basic-pitch", "dettato-native", "transkun-v2-reference")
RATE = 44100
require = ev.require


def plan():
    raw = PLAN.read_bytes()
    value = json.loads(raw)
    require(value["schema"] == "pianino.transkun-comparison.plan.v1"
            and value["source_revision"] == UPSTREAM
            and value["mirror_revision"] == mirror.MIRROR_REVISION,
            "Wrong frozen research plan")
    rows = value["tracks"]
    require(len(rows) == 5 and len({x["id"] for x in rows}) == 5, "Invalid track count")
    for row in rows:
        require(row["class"] in ("solo-piano", "piano-mixed", "non-piano")
                and len(row["ranges"]) == 2, "Invalid frozen class/ranges")
        a, b = row["ranges"]
        require(0 <= a[0] < a[1] <= b[0] < b[1]
                and all(8 * RATE <= end - start <= 16 * RATE and 20 <= n <= 1000
                        for start, end, n in row["ranges"]), "Bad annotation boundaries")
    return value, hashlib.sha256(raw).hexdigest()


def stage_track(work, track):
    frozen, lock = plan()
    row = next(x for x in frozen["tracks"] if x["id"] == track)
    root = work / "source"
    root.mkdir()
    for folder, ext, pin in (("test_data", "wav", "wav"), ("test_labels", "csv", "csv")):
        (root / folder).mkdir()
        mirror.download_member(root, (track, folder, f"{track}.{ext}", *row[pin]))
    audio, labels = corpus.musicnet_source(root, track)
    original = dict(audio_sha256=ev.digest(audio), labels_sha256=ev.digest(labels))
    cases = []
    with corpus.musicnet_audio(audio) as (channels, total, conversion, read):
        notes = list(corpus.musicnet_notes(labels, total))
        for index, (first, last, expected) in enumerate(row["ranges"]):
            require(last <= total, "Frozen range outside audio")
            selected = [n for n in notes if n[0] < last and n[1] > first]
            require(len(selected) == expected and all(first <= n[0] < n[1] <= last
                                                      for n in selected), "Annotation drift")
            truth = [ev.note((a-first)/RATE, (b-first)/RATE, pitch, program,
                             False, 64) for a, b, program, pitch in selected]
            programs = {n["program"] for n in truth}
            require((row["class"] == "solo-piano" and programs == {0})
                    or (row["class"] == "piano-mixed" and 0 in programs and len(programs) > 1)
                    or (row["class"] == "non-piano" and 0 not in programs),
                    "Frozen instrumentation mismatch")
            name = f"{track}-{index+1}"
            wav = work / (name+".wav")
            with wave.open(str(wav), "wb") as out:
                out.setparams((channels, 2, RATE, last-first, "NONE", "not compressed"))
                for pos in range(first, last, 8192):
                    out.writeframesraw(read(pos, min(8192, last-pos)))
            cases.append(dict(id=name, file=wav.name, track=track, classification=row["class"],
                              first=first, end=last, seconds=(last-first)/RATE,
                              channels=channels, conversion=conversion,
                              source_sha256=ev.digest(wav),
                              truth_sha256=hashlib.sha256(json.dumps(truth, sort_keys=True,
                                  separators=(",", ":")).encode()).hexdigest(), truth=truth))
    require(original == dict(audio_sha256=ev.digest(audio), labels_sha256=ev.digest(labels)),
            "Source changed during staging")
    return lock, original, cases


def checked_transkun(source):
    # Trust only the explicit upstream commit and its original tracked data.
    git = lambda *args: subprocess.check_output(["git", "-C", str(source), *args],
                                                text=True).strip()
    require(git("rev-parse", "HEAD") == UPSTREAM, "Unexpected Transkun revision")
    require(not git("status", "--porcelain", "--untracked-files=no"), "Upstream source modified")
    result = []
    for name, (size, oid) in MODEL_FILES.items():
        path = source / name
        observed, digest = mirror.hashes(path, size)
        require(observed == oid, "Original Transkun file changed: "+name)
        result.append(dict(file=name, bytes=size, git_oid=oid, sha256=digest))
    return result


def models(work):
    basic = work / "basic-pitch.onnx"
    ev.fetch_file("https://raw.githubusercontent.com/spotify/basic-pitch/"+BASIC_REV+
                  "/basic_pitch/saved_models/icassp_2022/nmp.onnx", basic, 230444, BASIC_SHA)
    dettato = work / "dettato"
    dettato.mkdir()
    for name, rev, filename, size, checksum in ev.pinned_files():
        folder = dettato / name
        folder.mkdir(exist_ok=True)
        ev.fetch_file("https://huggingface.co/kobimusic/"+name+"/resolve/"+rev+"/"+filename,
                      folder/filename, size, checksum)
    return basic, dettato, ev.verify_models(dettato)


def transkun_worker(source, wav, output):
    checked_transkun(source)
    # Only this pinned official research checkout may supply the graph.
    # No user checkpoint, arbitrary plugin or product dependency is loaded.
    sys.path.insert(0, str(source))
    import numpy as np
    import torch
    from transkun.ModelTransformer import TransKun, Config
    from transkun.Data import writeMidi

    torch.set_num_threads(2)
    torch.set_num_interop_threads(1)
    torch.manual_seed(0)
    cfg = json.loads((source/"transkun/pretrained/2.0.conf").read_bytes())["Model"]
    require(cfg["module"] == "transkun.ModelTransformer"
            and cfg["configClassName"] == "Config", "Wrong upstream config")
    conf = Config()
    require(set(cfg["config"]) <= set(vars(conf)), "Unknown config fields")
    for key, value in cfg["config"].items():
        setattr(conf, key, value)
    # The exact byte-pinned author checkpoint is used in this isolated CI
    # research environment. Prefer restricted deserialization; never fall
    # back to unsafe pickle loading for arbitrary model paths.
    checkpoint = torch.load(source/"transkun/pretrained/2.0.pt",
                            map_location="cpu", weights_only=True)
    key = "best_state_dict" if "best_state_dict" in checkpoint else "state_dict"
    model = TransKun(conf=conf)
    state = model.load_state_dict(checkpoint[key], strict=False)
    require(not state.missing_keys and not state.unexpected_keys,
            "Checkpoint graph differs: "+str(state))
    model.eval()
    with wave.open(str(wav), "rb") as audio:
        require(audio.getframerate() == model.fs == RATE
                and audio.getsampwidth() == 2 and audio.getnchannels() in (1,2),
                "Unexpected shared PCM format")
        channels = audio.getnchannels()
        raw = audio.readframes(audio.getnframes())
    samples = np.frombuffer(raw, dtype="<i2").reshape(-1, channels).astype(np.float32)/32768.
    with torch.inference_mode():
        notes = model.transcribe(torch.from_numpy(samples), discardSecondHalf=False)
    require(not output.exists(), "Output exists")
    # Retain the author's MIDI writer, including the actual CC64/67 events.
    writeMidi(notes).write(str(output))
    print(json.dumps(dict(status="completed", notes=sum(n.pitch>0 for n in notes),
                          controls=sum(n.pitch<=0 for n in notes), weight_key=key)))


def evaluate_midi(case, midi, empty=False):
    if empty:
        predicted, pedal, raw_hash = [], [], None
    else:
        import mido
        raw = read_regular(midi, 16*1024**2)
        # Transkun may emit notes in its padded tail. Do not hide these by
        # truncating them: allow the documented context, count them separately.
        predicted = parse_midi(raw, case["seconds"]+16)
        raw_hash = hashlib.sha256(raw).hexdigest()
        file = mido.MidiFile(str(midi), clip=False)
        pedal = [m.value for track in file.tracks for m in track
                 if m.type == "control_change" and m.control == 64]
    truth = case["truth"]
    metrics = ev.compare(pitch_only(truth), pitch_only(predicted))
    metrics["velocity_mae"] = None
    piano = [n for n in truth if not n["drum"] and n["program"] == 0]
    piano_est = [n for n in predicted if not n["drum"] and n["program"] == 0]
    piano_score = ev.compare(piano, piano_est)
    piano_score["velocity_mae"] = None
    gm = ev.compare(truth, predicted, True)
    gm["velocity_mae"] = None
    return dict(midi_sha256=raw_hash, all_pitch=metrics, piano_pitch=piano_score, gm=gm,
                beyond_source_attacks=sum(n["on"] >= case["seconds"] for n in predicted),
                beyond_source_releases=sum(n["off"] > case["seconds"]+1/9600 for n in predicted),
                sustain_cc64_events=len(pedal), sustain_reference="not-annotated",
                velocity_reference="not-annotated")


def invoke(args, env, midi, case):
    # GNU time measures the individual inference process, not the staging
    # process or a fabricated duration. Each arm gets the same two CPU threads.
    stats = midi.with_suffix(".time")
    begin = time.perf_counter_ns()
    result = subprocess.run(["/usr/bin/time", "-f", "%e;%U;%S;%M", "-o", str(stats), *map(str,args)],
                            capture_output=True, env=env, timeout=900)
    wall_ns = time.perf_counter_ns()-begin
    # Native no_notes is a documented successful empty result, not a
    # suppressed crash. Never turn malformed MIDI or nonzero errors into zero.
    if result.returncode == 3:
        require(not midi.exists() and b'"status":"no_notes"' in result.stdout,
                "Unconfirmed no_notes")
        empty = True
    else:
        require(result.returncode == 0 and midi.is_file(),
                "Inference failed: "+result.stderr[-2000:].decode("utf-8",errors="replace"))
        empty = False
    fields = stats.read_text().strip().split(";")
    require(len(fields) == 4, "Missing actual GNU time counters")
    report = evaluate_midi(case, midi, empty)
    report.update(wall_ns=wall_ns, cpu_seconds=float(fields[1])+float(fields[2]),
                  peak_rss_bytes=int(fields[3])*1024, no_notes=empty)
    return report


def measure(args):
    work, source = args.work.resolve(), args.source.resolve()
    require(not work.exists(), "New isolated work directory required")
    work.mkdir(parents=True)
    lock, original, cases = stage_track(work, args.track)
    transkun_pins = checked_transkun(source)
    basic, dettato, pins = models(work)
    env = dict(os.environ, OMP_NUM_THREADS="2", MKL_NUM_THREADS="2",
               OPENBLAS_NUM_THREADS="2", NUMEXPR_NUM_THREADS="2", PYTHONDONTWRITEBYTECODE="1")
    # Explicit actual runtime build; not a new interpreter in the application.
    rows = []
    for index, case in enumerate(cases):
        wav = work/case["file"]
        outcomes = {}
        ordered = ARMS[index:]+ARMS[:index]
        for arm in ordered:
            midi = work/f"{case['id']}-{arm}.mid"
            cmd = ([args.host.resolve(), "--basic-pitch", basic, wav, midi] if arm == ARMS[0]
                   else [args.host.resolve(), "--dettato-native", dettato, wav, midi] if arm == ARMS[1]
                   else [sys.executable, "-B", Path(__file__).resolve(), "transkun",
                         "--source", source, "--wav", wav, "--output", midi])
            outcomes[arm] = invoke(cmd, env, midi, case)
            require(ev.digest(wav) == case["source_sha256"], "An engine modified shared audio")
        rows.append(dict(case={k:v for k,v in case.items() if k not in ("truth","file")},
                         truth_notes=len(case["truth"]), results=outcomes))
    require(checked_transkun(source) == transkun_pins and ev.verify_models(dettato) == pins
            and ev.digest(basic) == BASIC_SHA, "Model identity changed during evaluation")
    report = dict(schema="pianino.transkun-comparison.track.v1", track=args.track,
                  plan_sha256=lock, original=original, cases=rows,
                  transkun_revision=UPSTREAM, transkun_files=transkun_pins,
                  basic_pitch_sha256=BASIC_SHA, dettato_lock=ev.LOCK,
                  host_sha256=ev.digest(args.host.resolve()), native_rust_transkun=False,
                  heldout_confirmed=False, quality_admission=False)
    ev.write_json(work/"report.json",report)
    print(json.dumps(report))


def summarize(path, output):
    frozen, lock = plan()
    records = []
    for track in frozen["tracks"]:
        files = list(path.glob(f"transkun-{track['id']}/report.json"))
        require(len(files) == 1, "Missing exact track report: "+track["id"])
        report = ev.read_json(files[0])
        require(report["track"] == track["id"] and report["plan_sha256"] == lock
                and report["transkun_revision"] == UPSTREAM
                and report["basic_pitch_sha256"] == BASIC_SHA
                and report["dettato_lock"] == ev.LOCK and len(report["cases"]) == 2,
                "Report identity differs")
        for row, (first,last,notes) in zip(report["cases"],track["ranges"]):
            case = row["case"]
            require((case["first"],case["end"],row["truth_notes"],case["classification"])
                    == (first,last,notes,track["class"]) and set(row["results"]) == set(ARMS),
                    "Incomplete or changed frozen results")
            records.append(row)
    summary = {}
    for cls in ("solo-piano","piano-mixed","non-piano"):
        rows = [r for r in records if r["case"]["classification"] == cls]
        summary[cls] = {}
        for arm in ARMS:
            rr = [r["results"][arm] for r in rows]
            summary[cls][arm] = dict(cases=len(rr),
                mean_onset_f1=statistics.mean(v["all_pitch"]["onset_f1"] for v in rr),
                mean_offset_f1=statistics.mean(v["all_pitch"]["offset_f1"] for v in rr),
                mean_piano_onset_f1=statistics.mean(v["piano_pitch"]["onset_f1"] for v in rr),
                mean_gm_onset_f1=statistics.mean(v["gm"]["onset_f1"] for v in rr),
                min_onset_f1=min(v["all_pitch"]["onset_f1"] for v in rr),
                false_piano_notes=sum(v["piano_pitch"]["false_positive"] for v in rr),
                out_of_source_attacks=sum(v["beyond_source_attacks"] for v in rr),
                max_peak_rss_bytes=max(v["peak_rss_bytes"] for v in rr),
                mean_cpu_seconds=statistics.mean(v["cpu_seconds"] for v in rr),
                mean_wall_seconds=statistics.mean(v["wall_ns"]/1e9 for v in rr),
                cc64_events=sum(v["sustain_cc64_events"] for v in rr))
    result = dict(schema="pianino.transkun-comparison.summary.v1", plan_sha256=lock,
                  cases=len(records), inference_runs=len(records)*len(ARMS), classes=summary,
                  per_case=records, training_exposure="unverified", native_rust_transkun=False,
                  velocity_and_pedal_accuracy="not-measurable-from-MusicNet-labels",
                  independent_holdout=False, auto_admitted=False, quality_admission=False)
    ev.write_json(output,result)
    print(json.dumps(result))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest="action", required=True)
    p=sub.add_parser("measure")
    p.add_argument("--track", choices=[t["id"] for t in plan()[0]["tracks"]], required=True)
    for arg in ("work","source","host"):
        p.add_argument("--"+arg,type=Path,required=True)
    p=sub.add_parser("transkun")
    for arg in ("source","wav","output"):
        p.add_argument("--"+arg,type=Path,required=True)
    p=sub.add_parser("summarize")
    p.add_argument("--reports",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    if args.action=="measure":
        measure(args)
    elif args.action=="transkun":
        transkun_worker(args.source,args.wav,args.output)
    else:
        summarize(args.reports,args.output)


if __name__ == "__main__":
    main()
