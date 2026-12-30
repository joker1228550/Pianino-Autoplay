"""Official YourMT3+ CPU research witness on exact C36 authorized full PCM. Aggregate only."""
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

if len(sys.argv)<2 or sys.argv[1] not in ("--worker","--offline-preflight"):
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



SPACE_REV="bd69fbac7da881df0dfb67d8f4068a3d473df347"
MODEL_REV="e45ebd70398682d54b7bb1901a5216e18f3b1824"
EXP="mc13_256_g4_all_v7_mt3f_sqr_rms_moe_wf4_n8k2_silu_rope_rp_b36_nops"
CKPT="logs/2024/"+EXP+"/checkpoints/last.ckpt"
CKPT_SIZE=561544628
CKPT_SHA="ae38e415c79efd5592dcb9b658cdb99ddb11d4c4e1eaa364cab04a052473fc25"
CPU_CAP=5400
MODEL_ARGS=[EXP+"@last.ckpt","-p","2024","-tk","mc13_full_plus_256","-dec","multi-t5",
 "-nl","26","-enc","perceiver-tf","-sqr","1","-ff","moe","-wf","4","-nmoe","8","-kmoe","2",
 "-act","silu","-epe","rope","-rp","1","-ac","spec","-hop","300","-atc","1","-pr","32","-wb","offline"]
# Only explicit code files needed to import the official helper; never clone Space or download examples/data.
CODE=["model_helper.py"]+["amt/src/config/"+x+".py" for x in ("config","data_presets","task","vocabulary")]+[
 "amt/src/model/"+x+".py" for x in ("RoPE/RoPE","conformer_helper","conformer_mod","conv_block","ff_layer","init_train","lm_head","lr_scheduler","ops","optimizers","perceiver_helper","perceiver_mod","pitchshift_layer","positional_encoding","projection_layer","spectrogram","t5mod","t5mod_helper","ymt3")]+[
 "amt/src/utils/"+x+".py" for x in ("audio","augment","data_modules","datasets_eval","datasets_helper","datasets_train","event2note","event_codec","metrics","metrics_helper","midi","note2event","note_event_dataclasses","task_manager","tokenizer","utils")]

def metadata(url):
    with urllib.request.urlopen(urllib.request.Request(url,headers={"User-Agent":"Pianino-private-CC0-diagnostic/1"}),timeout=120) as response:
        return json.loads(response.read(2*1024*1024))

def stage_model(root,report):
    api="https://huggingface.co/api/spaces/mimbres/YourMT3-cpu"
    # Immutable per-file Git blob identity and Apache author Space metadata.
    identity=metadata(api+"/revision/"+SPACE_REV+"?files_metadata=true")
    require(identity["sha"]==SPACE_REV and identity["cardData"]["license"]=="apache-2.0","Official CPU code revision/usage differs")
    siblings={}
    for folder in sorted({name.rpartition("/")[0] for name in CODE}|{"amt/"+CKPT.rpartition("/")[0]}):
        entries=metadata(api+"/tree/"+SPACE_REV+(("/"+folder) if folder else ""))
        siblings.update({x["path"]:x for x in entries if x["type"]=="file"})
    pins={}
    for name in CODE:
        item=siblings[name]
        require("oid" in item and item["size"]<=2*1024*1024 and not item.get("lfs"),"Unexpected official source object: "+name)
        dest=root/name
        dest.parent.mkdir(parents=True,exist_ok=True)
        with urllib.request.urlopen("https://huggingface.co/spaces/mimbres/YourMT3-cpu/resolve/"+SPACE_REV+"/"+name,timeout=120) as response:
            raw=response.read(item["size"]+1)
        require(len(raw)==item["size"] and git_blob(raw)==item["oid"],"Code source hash mismatch: "+name)
        dest.write_bytes(raw); pins[name]=sha(raw)
    model=metadata("https://huggingface.co/api/models/mimbres/YourMT3/revision/"+MODEL_REV+"?files_metadata=true")
    require(model["sha"]==MODEL_REV and model["cardData"]["license"]=="apache-2.0" and not model.get("gated"),"Published model identity/license differs")
    item=next(x for x in metadata("https://huggingface.co/api/models/mimbres/YourMT3/tree/"+MODEL_REV+"/"+CKPT.rpartition("/")[0]) if x["path"]==CKPT)
    require(item["size"]==CKPT_SIZE and item["lfs"]["oid"]==CKPT_SHA,"Published checkpoint LFS identity differs")
    space_item=siblings["amt/"+CKPT]
    require(space_item["size"]==CKPT_SIZE and space_item["lfs"]["oid"]==CKPT_SHA,"Official CPU Space checkpoint differs")
    checkpoint=root/"amt"/CKPT; checkpoint.parent.mkdir(parents=True,exist_ok=True)
    ev.fetch_file("https://huggingface.co/mimbres/YourMT3/resolve/"+MODEL_REV+"/"+CKPT,checkpoint,CKPT_SIZE,CKPT_SHA)
    report.update(space_revision=SPACE_REV,model_revision=MODEL_REV,checkpoint_path=CKPT,checkpoint_bytes=CKPT_SIZE,
                checkpoint_sha256=CKPT_SHA,checkpoint_license="Apache-2.0",space_card_license="Apache-2.0",
                source_files=len(pins),source_hashes=pins,no_examples_or_training_audio=True,
                model_name="YPTF.MoE+Multi (noPS)",model_args=MODEL_ARGS)
    return checkpoint

def offline_environment(root):
    env=os.environ.copy()
    # The exact author CLI supports -wb offline. W&B 0.17.6 offline is a
    # normal local Run, unlike its disabled no-op Run (telemetry failure).
    # No credentials/sync; no external model services during the worker.
    env.pop("WANDB_DISABLED",None);env.pop("WANDB_API_KEY",None)
    env.update(HF_HUB_OFFLINE="1",TRANSFORMERS_OFFLINE="1",WANDB_MODE="offline",
               WANDB_ERROR_REPORTING="false",CUDA_VISIBLE_DEVICES="",HF_HUB_DISABLE_TELEMETRY="1")
    env.update(TEMP=str(root),TMP=str(root),HF_HOME=str(root/"hf"),WANDB_DIR=str(root/"wandb"))
    (root/"wandb").mkdir(exist_ok=True)
    return env

def verify_offline_run():
    import wandb
    require(os.environ.get("WANDB_MODE")=="offline" and not os.environ.get("WANDB_DISABLED")
            and not os.environ.get("WANDB_API_KEY"),"Offline logger environment differs")
    run=wandb.run
    require(run is not None and run.settings.mode=="offline" and run.settings._offline,
            "Actual local WandB Run is not offline")
    return run

def offline_preflight(root):
    # This is an isolated control of the precise prior failure path, no
    # checkpoint/audio/media loaded and no model code modified.
    from pytorch_lightning.loggers import WandbLogger
    import wandb
    logger=WandbLogger(log_model="all",project="pianino-local-diagnostic",id="offline-probe",
        allow_val_change=True,save_dir=str(root),resume="allow",anonymous="allow",mode="offline")
    logger.experiment.config.update({"private_probe":True},allow_val_change=True)
    verify_offline_run()
    require(wandb.run.config["private_probe"] is True,"Offline config control did not persist")
    wandb.finish()
    print("offline logger preflight passed",flush=True)

def model_process(args):
    # The exact author's original inference functions, no app.py/UI, no YouTube route.
    root=Path(args[0]).resolve(); inp=Path(args[1]).resolve(); dest=Path(args[2]).resolve()
    drive=Path(sys.executable).resolve().drive.casefold()
    require(all(p.drive.casefold()==drive for p in (root,inp,dest,Path(__file__).resolve(),Path.cwd())),
            "Worker script/CWD/model/input/report must use Python drive")
    os.chdir(root)
    sys.path[:0]=[str(root/"amt/src"),str(root)]
    import importlib.metadata as md
    import torch,torchaudio
    torch.set_num_threads(2); torch.set_num_interop_threads(1); torch.manual_seed(0)
    require(not torch.cuda.is_available(),"CPU-only diagnostic required")
    require(file_digest(root/"amt"/CKPT)==CKPT_SHA,"Official checkpoint changed")
    from model_helper import load_model_checkpoint,transcribe
    # Exact official helper, including its original checkpoint-loading policy.
    model=load_model_checkpoint(MODEL_ARGS)
    verify_offline_run()
    geometry=torchaudio.info(str(inp))
    require(geometry.sample_rate==RATE and geometry.num_frames==NATIVE_FRAMES and geometry.num_channels==CHANNELS,
            "Independent input PCM geometry differs")
    require(model.audio_cfg["sample_rate"]==16000 and model.audio_cfg["input_frames"]==32767
            and model.task_manager.num_decoding_channels==13,"Official architecture/config differs")
    started=time.monotonic()
    output=Path(transcribe(model,{"filepath":str(inp),"track_name":"private_author"}))
    inferred=time.monotonic()-started
    require(output.is_file() and output.name=="private_author.mid","Official native MIDI missing")
    info=dict(inference_with_pre_post_seconds=inferred,official_checkpoint_loader_unchanged=True,dtype=str(next(model.parameters()).dtype),
              threads=torch.get_num_threads(),official_offline_logger_verified=True,no_wandb_sync=True,audio_sample_rate=model.audio_cfg["sample_rate"],
              segment_samples=model.audio_cfg["input_frames"],decode_channels=model.task_manager.num_decoding_channels,
              input_frames=geometry.num_frames,input_rate=geometry.sample_rate,input_channels=geometry.num_channels,
              output_sha256=file_digest(output),output_bytes=output.stat().st_size,
              python=sys.version.split()[0],packages={p:md.version(p) for p in ("torch","torchaudio","transformers","pytorch-lightning","lightning","numpy","scipy","mir_eval","mido","wandb","librosa","soundfile")})
    import wandb
    verify_offline_run()
    wandb.finish()  # local only; never sync or upload
    dest.write_text(json.dumps(info,sort_keys=True,allow_nan=False),encoding="utf-8")

def measure(args,root,report):
    start=time.monotonic(); peak=0; cpu=None
    with (root/"model.stdout").open("xb") as out,(root/"model.stderr").open("xb") as err:
        env=offline_environment(root)
        p=subprocess.Popen(list(map(str,args)),stdout=out,stderr=err,env=env,cwd=root)
        cap=False
        try:
            handle=int(p._handle)
            while p.poll() is None:
                peak=max(peak,counters.memory(handle))
                if time.monotonic()-start>CPU_CAP:
                    cap=True; subprocess.run(["taskkill","/PID",str(p.pid),"/T","/F"],capture_output=True,timeout=60)
                    p.wait(timeout=30);break
                time.sleep(.2)
            cpu=counters.cpu_time(handle)
        finally:
            if p.poll() is None:p.kill();p.wait(timeout=30)
    report.update(wall_seconds=time.monotonic()-start,cpu_seconds=None if cpu is None else cpu/1e9,
                  peak_working_set_bytes=peak,harness_cap_seconds=CPU_CAP,harness_cap_reached=cap,exit_code=p.returncode)
    if p.returncode!=0:
        lines=(root/"model.stderr").read_text(encoding="utf-8",errors="replace").splitlines()
        # Only exception class and tail of stack, no raw audio, token sequences or musical events.
        errors=[l for l in lines if re.match(r"^(?:[\w.]+Error|[\w.]+Exception): ",l)]
        report["diagnostic_exception"]=errors[-1][:500] if errors else "No Python exception receipt"
        report["diagnostic_stack_frames"]=[l.strip()[:350] for l in lines if re.match(r'^\s*File ".*", line \d+, in ',l)][-12:]
    require(p.returncode==0 and not cap and cpu is not None and peak>0,"Official CPU worker refused/failed/timed out")

def run(exe,report):
    require(os.name=="nt" and subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==SOURCE,"Exact C36 native source required")
    report.update(source=SOURCE,companion_sha256=file_digest(exe),full_source_not_clipped=True,
                  no_product_change=True,no_model_admission=True,no_media_or_midi_artifacts=True,
                  release_accepted=False,heldout=False,timing_retuned=False)
    python_drive=Path(sys.executable).resolve().drive.casefold()
    same_drive_temp=(Path(os.environ["LOCALAPPDATA"])/"Temp").resolve(strict=True)
    require(same_drive_temp.is_dir() and same_drive_temp.drive.casefold()==python_drive,
            "No private writable temporary root on Python installation drive")
    with tempfile.TemporaryDirectory(prefix="pianino-yourmt3-cpu-",dir=same_drive_temp) as tmp:
        root=Path(tmp).resolve(); modelroot=root/"official"; modelroot.mkdir()
        staged=root/"worker.py"
        original=Path(__file__).resolve().read_bytes()
        staged.write_bytes(original)
        require(staged.read_bytes()==original and root.drive.casefold()==python_drive,
                "Same-drive private worker staging failed")
        report["same_drive_staging"]={"python_drive":python_drive,"worker_sha256":sha(original),
                                      "private_temp_verified":True,"all_child_paths_same_drive":True}
        probe=root/"logger-preflight";probe.mkdir()
        result=subprocess.run([sys.executable,staged,"--offline-preflight",probe],
            cwd=probe,env=offline_environment(probe),capture_output=True,timeout=180)
        report["offline_logger_preflight"]={"exit_code":result.returncode,
            "passed":result.returncode==0 and b"offline logger preflight passed" in result.stdout,
            "mode":"offline","author_supported_argument":"-wb offline","network_sync":False}
        if not report["offline_logger_preflight"]["passed"]:
            lines=result.stderr.decode("utf-8",errors="replace").splitlines()
            errors=[l for l in lines if re.match(r"^(?:[\w.]+Error|[\w.]+Exception): ",l)]
            report["offline_logger_preflight"]["error"]=errors[-1][:350] if errors else "No Python exception receipt"
        require(report["offline_logger_preflight"]["passed"],"Documented local offline logger preflight failed")
        ckpt=stage_model(modelroot,report)
        truth,ref=acquire_reference(root);report["author_reference"]=ref
        source_dir=root/"original";source_dir.mkdir();target=source_dir/"author.mp3"
        queue=root/"Queue";cmd(exe,"--recognition-dettato-audio-init",queue)
        report["native_download"]=native_download(exe,queue,target)
        job,attempt,plan=prepare(exe,queue,target,DETTATO_DEFAULT,"dettato-native")
        inp=job/"input.wav";require(file_digest(inp)==NATIVE_PCM_SHA,"Exact prior native PCM differs")
        report["normalized_input_sha256"]=NATIVE_PCM_SHA
        worker_report=root/"worker.json"
        require(all(p.resolve().drive.casefold()==python_drive for p in (staged,modelroot,inp,worker_report)),
                "Staged child or model input/report crosses Python drive")
        measure([sys.executable,staged,"--worker",modelroot,inp,worker_report],root,report)
        worker=json.loads(worker_report.read_text(encoding="utf-8"));report["worker"]=worker
        midi=modelroot/"model_output/private_author.mid";raw=midi.read_bytes()
        require(file_digest(midi)==worker["output_sha256"] and len(raw)==worker["output_bytes"],"Native output identity differs")
        fmt,tracks,ppq=quality.smf_chunks(raw)
        report.update(result_sha256=sha(raw),result_bytes=len(raw),midi_format=fmt,midi_tracks=tracks,midi_ppq=ppq)
        notes=quality.parse_midi(raw,NATIVE_FRAMES/RATE)
        report["result_notes"]=len(notes)
        score=aggregate_scores(truth,notes,"dettato-native")
        # Official binary note velocities are placeholders, not acoustic velocity estimates.
        score["velocity_not_inferred"]=True
        score["native_velocity_values"]=sorted({x["velocity"] for x in notes})
        for key in ("pitch","drum_aware_pitch","gm"):
            score[key]["velocity_mae"]=None
        for val in score["strict_existing_thresholds"].values():
            if isinstance(val,dict) and "velocity_mae" in val:val["velocity_mae"]=None
        report["quality"]=score
        report["semantic_limits"]={"velocity_export_default":100,"velocity_tokens_binary":True,"drum_export_offset_ms":10,
              "default_output_vocab":"gm_ext_plus","distorted_gm29_canonical_output":30,
              "acoustic_clean_guitar_24_27_canonical_output":24,"no_inferred_cc64":True}
        report["prior_comparison"]={"rust_run":52645703223,"old_run":52652827347,
            "same_native_audio_sha256":NATIVE_PCM_SHA,"strict_gm_onset_f1_native":.600718,
            "strict_gm_onset_f1_legacy":.5851585485452762,"raw_pitch_onset_f1_native":.802481,
            "raw_pitch_onset_f1_legacy":.8035305655442956}
        require(file_digest(ckpt)==CKPT_SHA and file_digest(inp)==NATIVE_PCM_SHA,"Input/checkpoint mutated")
        report["status"]="measured"
if __name__=="__main__":
    if sys.argv[1]=="--offline-preflight":
        offline_preflight(Path(sys.argv[2]));sys.exit(0)
    if sys.argv[1]=="--worker":
        model_process(sys.argv[2:]);sys.exit(0)
    require(len(sys.argv)==3,"Expected exact native companion and report")
    report=dict(schema="pianino.c36.yourmt3-official-cpu-cc0-development-v1",status="failed")
    try:run(Path(sys.argv[1]).resolve(),report)
    except Exception as error:
        report["error_type"]=type(error).__name__;report["error"]=str(error)[:500];raise
    finally:Path(sys.argv[2]).write_text(json.dumps(report,sort_keys=True,indent=2,allow_nan=False),encoding="utf-8")
