"""Exact 3.18.7 .NET-era Python worker, full authorized same-source A/B. No media artifacts."""
from collections import Counter
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request

sys.path.insert(0, str(Path.cwd() / "rust" / "baseline" / "tools"))
import dettato_eval as ev
import dettato_instrument_scope as scope
import recognition_quality as quality
import recognition_input_efficiency as counters
from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT, parse_options
import mido

SOURCE = "89df769243d461f2d7b1928cc728b744a6946131"
ROOT = "https://raw.githubusercontent.com/carf-coder/keynata-commons/v1.0.0/release/tracks/rock_standard_10001/"
TRACK = "rock_standard_10001"
META_BYTES = 3163
META_BLOB = "96bb31d99970db753802eabbef54fdb5318a2378"
MID_BYTES = 14236
MID_BLOB = "46f745a7b7336a89d14adab3078fa3a7853ca659"
MID_SHA = "8fd7047c4ed188d239d1b180fe84ca3b8303202aaeb335c2833d318fe3a8f733"
MP3_BYTES = 2806765
MP3_SHA = "ee72aba0c12284fd6b93c2c947ad4e012540330abcaf24375ea07ee2ca89052c"
NATIVE_PCM_BYTES = 48361388
NATIVE_PCM_SHA = "8466af12ecb31f932f6d2e9401e30511c945473a7664bc1be4c04c235832419d"
NATIVE_FRAMES = 6045168
FFMPEG_FRAMES = 6044032
RATE = 44100
CHANNELS = 2
BP_REV = "9991303bba609a3b93089d13ec80d1d495083596"
BP_SHA = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
BP_URL = ("https://raw.githubusercontent.com/spotify/basic-pitch/" + BP_REV +
          "/basic_pitch/saved_models/icassp_2022/nmp.onnx")
TIMEOUT = 7200  # 120-minute harness ceiling; product watchdog unchanged
CANCEL_GRACE = 180


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git_blob(data):
    return hashlib.sha1(("blob " + str(len(data)) + "\0").encode("ascii") + data).hexdigest()


def file_digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def fields(lines):
    result = {}
    for line in lines:
        key, sep, value = line.partition("=")
        require(sep and key not in result and key, "Invalid or duplicate receipt field")
        result[key] = value
    return result


def cmd(exe, *args, timeout=300):
    p = subprocess.run([str(exe), *map(str, args)], capture_output=True, timeout=timeout)
    require(p.returncode == 0, f"Native {args[0]} refused ({p.returncode}): " +
            p.stderr.decode("utf-8", errors="replace")[-400:])
    return p.stdout.decode("utf-8")


def queue_state(exe, root, job=None, status=None):
    lines = cmd(exe, "--recognition-list", root).splitlines()
    require(lines[0] == "PIANINO-NATIVE-RECOGNITION-QUEUE-1" and "startup=manual" in lines
            and lines[-1] == "writes=none", "Native queue listing differs")
    jobs = [line for line in lines if line.startswith("job=")]
    if job is None:
        require(not jobs, "Unexpected automatic queue activation")
        return "empty"
    require(jobs == [f"job={job};attempt=1;status={status};current=true"], "Unexpected native queue transition")
    return status


def acquire_reference(root):
    # Metadata is the official author's pinned CC0 declaration, not a music lookup.
    req = urllib.request.Request(ROOT + "metadata.json", headers={"User-Agent": "Pianino-CC0-probe/1"})
    with urllib.request.urlopen(req, timeout=90) as response:
        require(response.geturl() == ROOT + "metadata.json", "Metadata URL redirected")
        raw = response.read(META_BYTES + 1)
    require(len(raw) == META_BYTES and git_blob(raw) == META_BLOB, "Official metadata blob changed")
    metadata = json.loads(raw)
    require(metadata["track_id"] == TRACK and metadata["license"]["generated_content"] == "CC0-1.0",
            "Author does not declare this exact generated recording CC0")
    inventory = {x["name"]: x for x in metadata["files"]}
    for ext, size, digest in [("mid", MID_BYTES, MID_SHA), ("mp3", MP3_BYTES, MP3_SHA)]:
        item = inventory[TRACK + "." + ext]
        require(item["role"] == "main" and item["bytes"] == size and item["sha256"] == digest,
                "Official paired source/reference identity differs")
    reference = root / "author-reference.mid"
    ev.fetch_file(ROOT + TRACK + ".mid", reference, MID_BYTES, MID_SHA)
    midi = reference.read_bytes()
    require(git_blob(midi) == MID_BLOB, "Author MIDI Git identity differs")
    # Exact original tempo clock and all full-source note intervals, untouched.
    truth = quality.parse_midi(midi, NATIVE_FRAMES / RATE)
    mf = mido.MidiFile(file=io.BytesIO(midi), clip=False)
    controls = Counter(msg.control for track in mf.tracks for msg in track if msg.type == "control_change")
    return truth, dict(metadata_blob=META_BLOB, metadata_sha256=sha(raw),
                       midi_sha256=MID_SHA, midi_git_blob=MID_BLOB, midi_bytes=MID_BYTES,
                       license="CC0-1.0", author_track=TRACK,
                       declared_score_seconds=metadata["duration_seconds"],
                       truth_notes=len(truth), truth_program_counts=program_counts(truth),
                       sustain_cc64_messages=controls[64],
                       score_midi_unchanged=True, source_timing_retuned=False)


def program_counts(notes):
    return {f"{int(drum)}:{program}": count for (drum, program), count
            in sorted(Counter((n["drum"], n["program"]) for n in notes).items())}


def native_download(exe, queue, target):
    inspect = fields(cmd(exe, "--recognition-link-inspect", ROOT + TRACK + ".mp3").splitlines())
    require(inspect == dict(status="direct-audio", format="mp3", **{"max-bytes": str(512 * 1024 * 1024),
                                                                  "writes": "none"}),
            "Native inspect did not classify direct MP3")
    raw = (ROOT + TRACK + ".mp3").encode("ascii")
    packet = b"S" + struct.pack("<H", len(raw)) + raw
    start = time.monotonic()
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        with subprocess.Popen([str(exe), "--recognition-link-download-stdin-info", str(queue), str(target)],
                              stdin=subprocess.PIPE, stdout=out, stderr=err) as p:
            try:
                p.stdin.write(packet)
                p.stdin.flush()  # EOF is cooperative cancellation; keep pipe open.
                p.wait(timeout=660)
                out.seek(0)
                err.seek(0)
                text = out.read().decode("utf-8")
                logs = err.read().decode("utf-8")
                require(p.returncode == 0, "Native public HTTPS acquisition/validation refused: " + logs[-400:])
            finally:
                if p.poll() is None:
                    p.kill()
                    p.wait(timeout=10)
    lines = text.splitlines()
    require(len(lines) == 13 and lines[6] == "PIANINO-DOWNLOADED-SOURCE-INFO-1", "Wrong private source receipt")
    require(fields(lines[:6]) == dict(status="downloaded", format="mp3", bytes=str(MP3_BYTES),
                                     sha256=MP3_SHA, readback="verified", activation="none"),
            "Native download original identity differs")
    require(fields(lines[7:]) == {"source.bytes": str(MP3_BYTES), "source.sha256": MP3_SHA,
                                  "source.rate": str(RATE), "source.channels": str(CHANNELS),
                                  "source.frames": str(NATIVE_FRAMES), "activation": "none"},
            "Native full source geometry differs from exact C36 accepted source")
    receives = []
    phases = []
    for line in logs.splitlines():
        row = re.fullmatch(r"link-progress=receive;bytes=(\d+);total=(\d+|unknown)", line)
        if row:
            count = int(row[1])
            require(not phases and (not receives or count > receives[-1])
                    and 0 <= count <= MP3_BYTES and row[2] in ("unknown", str(MP3_BYTES)),
                    "Invalid full-source receive progress")
            receives.append(count)
        elif line in (f"link-progress=validate;bytes={MP3_BYTES}", f"link-progress=publish;bytes={MP3_BYTES}"):
            phases.append(line.split("=")[1].split(";")[0])
        else:
            raise ValueError("Unexpected native download stderr")
    require(receives and receives[-1] == MP3_BYTES and phases == ["validate", "publish"],
            "Native download did not validate full source")
    require(target.stat().st_size == MP3_BYTES and file_digest(target) == MP3_SHA
            and list(target.parent.iterdir()) == [target], "Native download changed bytes or left partial")
    require(queue_state(exe, queue) == "empty", "Download automatically queued work")
    return dict(bytes=MP3_BYTES, sha256=MP3_SHA, rate=RATE, channels=CHANNELS,
                native_frames=NATIVE_FRAMES, native_seconds=NATIVE_FRAMES / RATE,
                ffmpeg_prior_frames=FFMPEG_FRAMES, native_minus_ffmpeg_frames=NATIVE_FRAMES-FFMPEG_FRAMES,
                source_alignment_shift_seconds=0, source_trimming=False,
                receive_events=len(receives), native_download_wall_seconds=time.monotonic()-start,
                private_stdin=True, no_partial=True, queue_unchanged=True)


def prepare(exe, queue, target, options, engine):
    require(queue_state(exe, queue) == "empty", "Nonempty queue before plan")
    lines = cmd(exe, "--recognition-options-plan", queue, target, "0", "end", options).splitlines()
    require(lines[0] == "PIANINO-RECOGNITION-ADD-PLAN-4", "Wrong full source plan version")
    plan = fields(lines[1:])
    expected = {"engine": engine, "options": options, "source.bytes": str(MP3_BYTES),
                "source.sha256": MP3_SHA, "source.rate": str(RATE), "source.channels": str(CHANNELS),
                "source.frames": str(NATIVE_FRAMES), "source.codec": "mp3",
                "source.decoder": "windows-mf-native-float-v1", "selection": "decoded-frames",
                "selection.start-us": "0", "selection.end-us": "end",
                "selection.first-frame": "0", "selection.end-frame": str(NATIVE_FRAMES),
                "input.bytes": str(NATIVE_PCM_BYTES), "input.sha256": NATIVE_PCM_SHA, "writes": "none"}
    require(all(plan.get(k) == v for k, v in expected.items()), "Full source plan input/options changed")
    approval = plan["plan.sha256"]
    require(lines[-1] == "plan.sha256=" + approval and
            approval == sha(("\n".join(lines[:-1]) + "\n").encode("ascii")), "Native plan hash differs")
    require(queue_state(exe, queue) == "empty", "Plan automatically started queue")
    job = approval[:32]
    cmd(exe, "--recognition-options-add", queue, job, target, approval, "0", "end", options)
    require(queue_state(exe, queue, job, "queued") == "queued", "Explicit Add did not queue")
    directory = queue / "jobs" / job
    attempt = directory / "attempts" / "00000001"
    require((attempt / "queued.manifest").is_file() and not (attempt / "started.manifest").exists(),
            "Explicit Add started inference")
    require((directory / "source.mp3").stat().st_size == MP3_BYTES
            and file_digest(directory / "source.mp3") == MP3_SHA
            and (directory / "input.wav").stat().st_size == NATIVE_PCM_BYTES
            and file_digest(directory / "input.wav") == NATIVE_PCM_SHA,
            "Queued original or normalized source differs")
    return directory, attempt, plan



def aggregate_scores(truth, notes, engine):
    case = dict(truth=truth, seconds=NATIVE_FRAMES / RATE, velocity_truth="annotated",
                classes=["mixed-orchestra", "drums"])
    scores = quality.metrics(case, notes, "basic-pitch" if engine == "basic-pitch" else "dettato")
    # Existing detailed seam reader includes raw musical events; never export them.
    scores["seams"].pop("boundaries")
    scores["predicted_program_counts"] = program_counts(notes)
    scores["false_attacks_after_author_last_note"] = sum(n["on"] > max(t["off"] for t in truth) for n in notes)
    scores["development_witness_only"] = True
    if engine == "dettato-native":
        scores["strict_existing_thresholds"] = scope.strict_scores(truth, notes)
    else:
        # No instrument-admission metric is attributed to Basic Pitch.
        pitched_truth = quality.pitch_only([n for n in truth if not n["drum"]])
        scores["pitched_reference_only_diagnostic"] = ev.compare(pitched_truth, quality.pitch_only(notes))
        scores["instrument_labels_applicable"] = False
    return scores



LEGACY_SOURCE = "f7ecca91c717f003b5c0638248eb210764de7540"
LEGACY_TREE = "0a8b1616f51b79963863b196d41e4084b274f76728786f52c0f69063b36b0909"
APP = "Tower Unite Instrument Autoplayer.exe"
def install_old(legacy, private, report):
    receipt = json.loads((legacy/"Evidence/source-identity.json").read_text(encoding="utf-8-sig"))
    require(receipt["candidate_version"] == "3.18.7.0" and receipt["candidate_tree_sha256"] == LEGACY_TREE
            and receipt["candidate_file_count"] == 1017 and receipt["recognition_worker_unchanged"],
            "Historical source tree mismatch")
    require(not (legacy/"playlist.zip").exists(), "This diagnostic must not download a playlist")
    location=legacy/"CandidateA/SongRecognitionWorker"
    worker=location/"dettato_worker.py"
    block={k:v for k,v in receipt["source_files_sha256"].items() if k.startswith("SongRecognitionWorker/")}
    require(block and all(file_digest(legacy/"CandidateA"/k)==v for k,v in block.items()),"Worker source identity mismatch")
    runtime=legacy/"Runtime"
    app=runtime/APP
    built=json.loads((legacy/"Evidence/Build/runtime-identity.json").read_text(encoding="utf-8-sig"))
    require(built["version"]=="3.18.7.0" and file_digest(app)==built["files"][APP],"Legacy runtime version or physical binary mismatched")
    helper=runtime/"InstallDettatoRuntime3175.exe"
    csc=Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([str(csc),"/nologo","/target:exe","/reference:System.Web.Extensions.dll",
                    "/out:"+str(helper),str((Path.cwd()/"Release3180/InstallDettatoRuntime3175.cs").resolve(strict=True))],check=True,timeout=60)
    import shutil
    shutil.copyfile(runtime/(APP+".config"),str(helper)+".config")
    paths_file=private/"paths.json"
    args=[helper, private/"workspace/song-recognition", location, paths_file]
    start=time.monotonic()
    with (private/"install.log").open("wb") as f:
        done=subprocess.run(list(map(str,args)),stdout=f,stderr=subprocess.STDOUT,timeout=1200)
    require(done.returncode==0,"Historical production runtime installer refused")
    paths=json.loads(paths_file.read_text(encoding="utf-8-sig"))
    report.update(legacy_source=LEGACY_SOURCE,legacy_source_tree=LEGACY_TREE,
                  legacy_source_files=1017,legacy_runtime_sha256=file_digest(app),
                  worker_sha256=file_digest(worker),worker_files=len(block),
                  worker_package_lock_sha256=file_digest(location/"advanced-runtime.lock.json"),
                  installation_seconds=time.monotonic()-start,python_sha256=file_digest(Path(paths["Python"])),
                  ffmpeg_sha256=file_digest(Path(paths["Ffmpeg"])),installer_used=True,playlist_fetched=False)
    component=Path(paths["Directory"])/"Lib/site-packages/torch"
    require((component/"lib/torch_cpu.dll").is_file() and not list((component/"lib").glob("*.lib")),
            "Old compact runtime DLL/build archive inventory differs")
    with (private/"probe.log").open("wb") as f:
        result=subprocess.run([paths["Python"],str(worker),"--probe","--model",paths["Model"],"--ffmpeg",paths["Ffmpeg"]],
                              stdout=f,stderr=subprocess.STDOUT,timeout=180)
    require(result.returncode==0,"Historical worker probe failed")
    return worker,paths

def legacy_measure(argv,private,report):
    start=time.monotonic()
    peak=0
    cpu=None
    with (private/"worker.stdout").open("xb") as out,(private/"worker.stderr").open("xb") as err:
        p=subprocess.Popen(list(map(str,argv)),stdout=out,stderr=err)
        interrupted=False
        try:
            handle=int(p._handle)
            while p.poll() is None:
                peak=max(peak,counters.memory(handle))
                if time.monotonic()-start>TIMEOUT:
                    interrupted=True
                    subprocess.run(["taskkill","/PID",str(p.pid),"/T","/F"],capture_output=True,timeout=60)
                    p.wait(timeout=30)
                    break
                time.sleep(.2)
            cpu=counters.cpu_time(handle)
        finally:
            if p.poll() is None:
                p.kill(); p.wait(timeout=30)
    report.update(wall_seconds=time.monotonic()-start,cpu_seconds=None if cpu is None else cpu/1e9,
                  peak_working_set_bytes=peak,harness_cap_seconds=TIMEOUT,
                  harness_cap_reached=interrupted,exit_code=p.returncode,
                  counters_scope="worker-process-only; no standalone FFmpeg child CPU/RSS aggregation")
    require(not interrupted and p.returncode==0 and cpu is not None and peak>0,"Legacy worker failed or exceeded harness ceiling")

def run(exe,legacy,report):
    require(os.name=="nt" and subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==SOURCE,"Exact C36 native source required")
    report.update(source=SOURCE,companion_sha256=file_digest(exe),full_source_not_clipped=True,
                  production_changed=False,quality_gate_changed=False,model_admission_changed=False,
                  release_accepted=False,heldout=False,no_media_or_midi_artifacts=True,timing_retuned=False)
    with tempfile.TemporaryDirectory(prefix="pianino-old-full-cc0-") as tmp:
        root=Path(tmp)
        truth,ref=acquire_reference(root); report["author_reference"]=ref
        source_dir=root/"original"; source_dir.mkdir()
        target=source_dir/"author.mp3"; queue=root/"Queue"
        cmd(exe,"--recognition-dettato-audio-init",queue)
        report["native_download"]=native_download(exe,queue,target)
        directory,attempt,plan=prepare(exe,queue,target,DETTATO_DEFAULT,"dettato-native")
        input_file=directory/"input.wav"
        report.update(normalized_input_sha256=file_digest(input_file),normalized_input_bytes=input_file.stat().st_size,
                      rust_model_samples_planned=int(plan["samples"]),exact_prior_rust_input=True,
                      legacy_preprocessing_may_differ=True)
        worker,paths=install_old(legacy,root,report)
        result=root/"legacy-result.json"; midi=root/"legacy.mid"; studio=root/"legacy-studio.mid"
        request=root/"request.json"
        request.write_text(json.dumps(dict(schemaVersion=1,inputPath=str(input_file),outputMidiPath=str(midi),
                outputStudioMidiPath=str(studio),resultJsonPath=str(result),modelPath=paths["Model"],ffmpegPath=paths["Ffmpeg"],
                options=dict(threads=2))),encoding="utf-8")
        report["legacy_worker_options"]={"threads":2,"other_options":"unchanged historical worker defaults"}
        legacy_measure([paths["Python"],worker,"--request",request],root,report)
        payload=json.loads(result.read_text(encoding="utf-8-sig"))
        backend=payload["backend"]
        expected=json.loads((Path.cwd()/"rust/baseline/reference.json").read_text())["synthetic_benchmark"]["backend"]
        require(payload["status"]=="completed" and payload["modelStages"]==["transcriber","evidence","grouper","drums"],
                "Historical worker did not complete all graph stages")
        require(all(backend.get(k)==v for k,v in expected.items()),"Historical worker/model runtime fingerprint differs")
        report["backend"]={k:backend[k] for k in expected}
        report["legacy_result_status"]=payload["status"]
        report["legacy_reported_note_count"]=payload["noteCount"]
        report["legacy_model_stages"]=payload["modelStages"]
        raw=midi.read_bytes()
        fmt,tracks,ppq=quality.smf_chunks(raw)
        notes=quality.parse_midi(raw,NATIVE_FRAMES/RATE)
        report.update(result_sha256=sha(raw),result_bytes=len(raw),midi_format=fmt,midi_tracks=tracks,midi_ppq=ppq,
                      independent_midi_readback=True,result_notes=len(notes),quality=aggregate_scores(truth,notes,"dettato-native"))
        if studio.is_file():
            s=studio.read_bytes(); report["studio_result_sha256"]=sha(s); report["studio_equals_primary"]=s==raw
            sf,st,sp=quality.smf_chunks(s)
            report["studio_header"]={"format":sf,"tracks":st,"ppq":sp}
        require(file_digest(input_file)==NATIVE_PCM_SHA and file_digest(target)==MP3_SHA,"Input mutated by old worker")
        report["prior_native_rust"]={"run":52645703223,"normalized_input_sha256":NATIVE_PCM_SHA,
            "result_sha256":"6664ce0f367fe8b7c8b2e0912379d8276b8ab705eb3784c427c5e6129c961539",
            "notes":1467,"wall_seconds":1335.0727979,"cpu_seconds":2573.28125,"peak_working_set_bytes":490684416,
            "pitch_onset_f1":.802481,"pitch_offset_f1":.727391,"drum_aware_pitch_onset_f1":.799869,
            "drum_aware_pitch_offset_f1":.752204,"gm_onset_f1":.600718,"gm_offset_f1":.559582}
        report["status"]="measured"
if __name__=="__main__":
    require(len(sys.argv)==4,"Expected companion, restored historical root, aggregate report path")
    report=dict(schema="pianino.c36.legacy-full-source-development-v1",status="failed")
    try:
        run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),report)
    except Exception as e:
        report["error_type"]=type(e).__name__
        report["error"]=str(e)[:500]
        raise
    finally:
        Path(sys.argv[3]).write_text(json.dumps(report,sort_keys=True,indent=2,allow_nan=False),encoding="utf-8")
