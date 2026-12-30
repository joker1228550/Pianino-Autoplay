"""Full individually authorized CC0 MusicNet2303 pure piano development comparison. Aggregate only."""
from collections import Counter
import csv, hashlib, io, json, math, os, re, resource, signal, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path
SOURCE="89df769243d461f2d7b1928cc728b744a6946131"
MIRROR="https://raw.githubusercontent.com/brontosaurusJH/HPNN-multipitch-estimation/459f23609ce043ea9c5d53924823cda20123a9b0/Datasets/musicnet/"
AUDIO_BYTES=16344634
AUDIO_SHA="6c233b3641a84a1755c683a6205e720805a609beec0d70c9b5e33c5c823fda10"
AUDIO_BLOB="4096bc5d9c9450f48d116b85cdee2a489483fb26"
LABEL_BYTES=29496
LABEL_SHA="a4c8761603b9d2cb0295cdedd0ca2274dacdc3492b05226d4b5a4ffcdd9bf788"
LABEL_BLOB="47c7d9b26f22c79f59abaa276275949f492450a7"
LOCK_SHA="b0dddb44e5d9c0b42977a6cc36b51364ca49588a2c5fb82eff210c4b9123eb7c"
RATE=44100
BP_REV="9991303bba609a3b93089d13ec80d1d495083596"
BP_SHA="2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"
BP_URL="https://raw.githubusercontent.com/spotify/basic-pitch/"+BP_REV+"/basic_pitch/saved_models/icassp_2022/nmp.onnx"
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



def bounded_fetch(url,path,size,expected):
    require(url.startswith("https://"),"HTTPS required")
    digest=hashlib.sha256(); count=0
    with urllib.request.urlopen(urllib.request.Request(url,headers={"User-Agent":"Pianino-CC0-piano-research/1"}),timeout=120) as response,path.open("xb") as f:
        require(response.geturl().startswith("https://"),"Non-HTTPS redirect")
        while True:
            block=response.read(min(1024*1024,size-count+1))
            if not block:break
            count+=len(block);require(count<=size,"Transfer size exceeded")
            digest.update(block);f.write(block)
    require(count==size and digest.hexdigest()==expected,"Pinned file identity differs")

def install_lock(lock):
    require(file_digest(lock)==LOCK_SHA,"Original CPU lock bytes differ")
    pins=json.loads(lock.read_text(encoding="utf-8"))["packages"]
    require(len(pins)==47 and sum(p["bytes"] for p in pins)==361337994,"Incomplete original CPU wheels")
    with tempfile.TemporaryDirectory(prefix="pianino-piano-lock-") as tmp:
        folder=Path(tmp)
        wheels=[]
        for pin in pins:
            filename=pin["filename"]
            require(Path(filename).name==filename and filename.endswith(".whl"),"Unexpected wheel path")
            path=folder/filename
            bounded_fetch(pin["url"],path,pin["bytes"],pin["sha256"])
            wheels.append(path)
        subprocess.run([sys.executable,"-m","pip","install","--no-deps","--no-index",*map(str,wheels)],check=True,timeout=600)
        subprocess.run([sys.executable,"-m","pip","check"],check=True,timeout=60)
    print("Installed and verified original 47 CPU wheel pins.",flush=True)

def setup_imports():
    sys.path.insert(0,str(Path.cwd()/"rust/baseline/tools"))
    global ev,quality,scope,np,wav,mido,BASIC_DEFAULT,DETTATO_DEFAULT,parse_options
    import dettato_eval as ev
    import recognition_quality as quality
    import dettato_instrument_scope as scope
    import numpy as np
    from scipy.io import wavfile as wav
    import mido
    from recognition_options_receipt import BASIC_DEFAULT, DETTATO_DEFAULT, parse_options

def acquire(root,report):
    # Individual CC0 artist track verified on artist's official page before acquisition.
    # No MusicNet bulk archive, no foreign protected recording, no external generated score.
    raw=root/"2303.wav"; labels=root/"2303.csv"
    bounded_fetch(MIRROR+"test_data/2303.wav",raw,AUDIO_BYTES,AUDIO_SHA)
    bounded_fetch(MIRROR+"test_labels/2303.csv",labels,LABEL_BYTES,LABEL_SHA)
    require(git_blob(raw.read_bytes())==AUDIO_BLOB and git_blob(labels.read_bytes())==LABEL_BLOB,"Mirror Git identity differs")
    rate,audio=wav.read(raw)
    require(rate==RATE and audio.ndim==1 and audio.dtype==np.float32 and np.isfinite(audio).all(),"Original PCM differs")
    seconds=len(audio)/rate
    require(92.5<seconds<93,"Unexpected original full source duration")
    truth=[]
    with labels.open(encoding="utf-8-sig",newline="") as f:
        rows=csv.DictReader(f)
        require(rows.fieldnames==["start_time","end_time","instrument","note","start_beat","end_beat","note_value"],"Label schema differs")
        for row in rows:
            on,off,pitch=int(row["start_time"]),int(row["end_time"]),int(row["note"])
            require(row["instrument"]=="1" and 0<=on<off<=len(audio) and 21<=pitch<=108,"Unlabelled or invalid source note")
            truth.append(ev.note(on/RATE,off/RATE,pitch,0,False,80)) # sentinel; never score velocity
    require(len(truth)==718,"Original full score-aligned label count differs")
    report.update(audio_sha256=AUDIO_SHA,audio_git_blob=AUDIO_BLOB,audio_bytes=AUDIO_BYTES,
                  recording="Kimiko Ishizaka, Bach BWV850 Prelude, 2015 CC0",recording_license="CC0-1.0",
                  artist_license_source="https://kimikoishizaka.bandcamp.com/track/prelude-no-5-in-d-major-bwv-850",
                  prior_verified_musicnet_metadata_md5="1caef62cee9c875235e62aac368b49d8",
                  reference_label_sha256=LABEL_SHA,reference_label_git_blob=LABEL_BLOB,
                  annotation_kind="MusicNet aligned score; not captured live key/pedal MIDI, known alignment error",
                  annotated_notes=len(truth),annotation_velocity=False,annotation_pedal=False,
                  source_rate=rate,source_frames=len(audio),source_seconds=seconds,source_pcm_sha256=sha(audio.tobytes()),
                  full_source_not_clipped=True,no_retime=True,source_mono=True)
    return raw,audio,truth

def prepare_audio(exe,queue,target,options,engine,source_audio):
    require(queue_state(exe,queue)=="empty","Nonempty queue before plan")
    lines=cmd(exe,"--recognition-options-plan",queue,target,"0","end",options).splitlines()
    require(lines[0]=="PIANINO-RECOGNITION-ADD-PLAN-4","Wrong full source plan version")
    plan=fields(lines[1:])
    expected={"engine":engine,"options":options,"source.bytes":str(AUDIO_BYTES),"source.sha256":AUDIO_SHA,
      "source.rate":str(RATE),"source.frames":str(len(source_audio)),
      "selection":"wav-frames","selection.start-us":"0","selection.end-us":"end",
      "selection.first-frame":"0","selection.end-frame":str(len(source_audio)),"writes":"none"}
    require(all(plan.get(k)==v for k,v in expected.items()) and not any(k in plan for k in ("source.codec","source.decoder","source.channels")),"Full piano WAV source plan identity differs")
    approval=plan["plan.sha256"]
    require(lines[-1]=="plan.sha256="+approval and approval==sha(("\n".join(lines[:-1])+"\n").encode("ascii")),"Native plan hash differs")
    require(queue_state(exe,queue)=="empty","Read-only plan started queue")
    job=approval[:32]
    cmd(exe,"--recognition-options-add",queue,job,target,approval,"0","end",options)
    queue_state(exe,queue,job,"queued")
    directory=queue/"jobs"/job
    attempt=directory/"attempts"/"00000001"
    require((attempt/"queued.manifest").is_file() and not (attempt/"started.manifest").exists(),"Add unexpectedly started")
    inp=directory/"input.wav"
    require(file_digest(directory/"source.wav")==AUDIO_SHA and file_digest(inp)==plan["input.sha256"],"Queued source bytes differ")
    rate,prepared=wav.read(inp)
    require(rate==RATE and prepared.dtype==np.float32 and prepared.shape==source_audio.shape
            and prepared.tobytes()==source_audio.tobytes(),"Native normalized PCM changed original sample bytes")
    return directory,attempt,plan

def fetch_model(root, engine):
    if engine == "basic-pitch":
        model = root / "basic-pitch.onnx"
        ev.fetch_file(BP_URL, model, 230444, BP_SHA)
        ev.verify_file(model, 230444, BP_SHA)
        return model, [dict(revision=BP_REV, bytes=230444, sha256=BP_SHA)]
    model = root / "dettato-models"
    model.mkdir()
    for name, _, _, _ in ev.PINS:
        (model / name).mkdir()
    for name, revision, filename, size, checksum in ev.pinned_files():
        ev.fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                      model / name / filename, size, checksum)
    return model, ev.verify_models(model)



def measure(argv,root,label,cap,cancel=None):
    start=time.monotonic(); timed_out=False; cancelled=False
    stdout=root/(label+".stdout"); stderr=root/(label+".stderr")
    with stdout.open("xb") as out,stderr.open("xb") as err:
        p=subprocess.Popen(list(map(str,argv)),stdout=out,stderr=err,start_new_session=True)
        end=None
        try:
            while True:
                pid,status,usage=os.wait4(p.pid,os.WNOHANG)
                if pid:
                    p.returncode=os.waitstatus_to_exitcode(status);break
                now=time.monotonic()
                if not timed_out and now-start>cap:
                    timed_out=True; end=now+180
                    if cancel:
                        try:cancelled=subprocess.run(list(map(str,cancel)),capture_output=True,timeout=20).returncode==0
                        except Exception:pass
                    else:os.killpg(p.pid,signal.SIGTERM)
                if end and now>end:
                    os.killpg(p.pid,signal.SIGKILL)
                    pid,status,usage=os.wait4(p.pid,0)
                    p.returncode=os.waitstatus_to_exitcode(status);break
                time.sleep(.2)
        finally:
            if p.returncode is None:
                os.killpg(p.pid,signal.SIGKILL)
                os.wait4(p.pid,0); p.returncode=-9
    return dict(wall_seconds=time.monotonic()-start,cpu_seconds=usage.ru_utime+usage.ru_stime,
                peak_working_set_bytes=usage.ru_maxrss*1024,exit_code=p.returncode,cap_seconds=cap,
                timed_out=timed_out,cooperative_cancel_requested=cancelled),stdout,stderr

def scores(truth,notes,seconds,engine):
    case=dict(truth=truth,seconds=seconds,velocity_truth="not-annotated",classes=["solo-piano"])
    result=quality.metrics(case,notes,"dettato" if engine=="dettato-native" else "basic-pitch")
    result["seams"].pop("boundaries")
    result["predicted_program_counts"]={f"{int(drum)}:{program}":n for (drum,program),n in sorted(Counter((x["drum"],x["program"]) for x in notes).items())}
    result["pedal_accuracy"]=None;result["velocity_accuracy"]=None
    if engine=="dettato-native":
        strict=scope.strict_scores(truth,notes)
        for row in strict.values():
            if isinstance(row,dict) and "velocity_mae" in row:row["velocity_mae"]=None
        result["strict_existing_thresholds"]=strict
    return result

def midi_read(raw,seconds,truth,engine,arm):
    fmt,tracks,ppq=quality.smf_chunks(raw)
    notes=quality.parse_midi(raw,seconds)
    mf=mido.MidiFile(file=io.BytesIO(raw),clip=False)
    controls=Counter(msg.control for track in mf.tracks for msg in track if msg.type=="control_change")
    arm.update(result_sha256=sha(raw),result_bytes=len(raw),result_notes=len(notes),midi_format=fmt,
               midi_tracks=tracks,midi_ppq=ppq,independent_midi_readback=True,
               sustain_cc64_events=controls[64],soft_cc67_events=controls[67],pedal_accuracy_unlabelled=True,
               velocity_distinct_values=len({n["velocity"] for n in notes}),velocity_accuracy_unlabelled=True,
               quality=scores(truth,notes,seconds,engine))
    if engine=="dettato-native":
        native=ev.inspect_native_smf(raw,seconds)
        key=lambda n:(n["drum"],n["program"],n["pitch"],round(n["on"]*9600),round(n["off"]*9600),n["velocity"])
        require(Counter(map(key,native["notes"]))==Counter(map(key,notes)),"Native independent parser disagreement")
        arm["canonical_native_readback"]=True
    elif engine=="basic-pitch":require(fmt==0 and tracks==1 and ppq==4800,"BP canonical clock differs")
    return notes

def native_arm(exe,root,queue,directory,attempt,plan,truth,seconds,engine,arm):
    model,pins=fetch_model(root,engine);arm["weights"]=pins
    command="--recognition-run" if engine=="basic-pitch" else "--recognition-dettato-run-checkpoint"
    args=[exe,command,queue,directory.name,1,model]
    cap=300 if engine=="basic-pitch" else 3600
    stats,out,err=measure(args,root,engine,cap,[exe,"--recognition-cancel",queue,directory.name,1])
    arm["process"]=stats
    listing=cmd(exe,"--recognition-list",queue).splitlines()
    jobs=[line for line in listing if line.startswith("job=")]
    require(len(jobs)==1,"Unexpected queue terminal count")
    match=re.fullmatch(r"job="+directory.name+r";attempt=1;status=([a-z-]+);current=true",jobs[0])
    require(match is not None,"Malformed queue state")
    arm["queue_terminal"]=match[1]
    require(stats["exit_code"]==0 and not stats["timed_out"] and match[1]=="ready","Native recognition did not finish")
    if engine=="dettato-native":
        lines=out.read_text(encoding="utf-8",errors="replace").splitlines()
        progress=[re.fullmatch(r"stage=segment;done=(\d+);total=(\d+);source=computed",x) for x in lines if x.startswith("stage=segment;")]
        require(progress and all(m and int(m[1])==i+1 and int(m[2])==len(progress) for i,m in enumerate(progress)),"Native Dettato context sequence incomplete")
        cp=fields(cmd(exe,"--recognition-dettato-checkpoints",queue,directory.name,1).splitlines())
        require(cp["status"]=="checkpoint-verified" and int(cp["segments.completed"])==int(cp["segments.total"])==len(progress),"Native checkpoint readback incomplete")
        arm["computed_contexts"]=len(progress)
        arm["checkpoint_readback_verified"]=True
    checked=fields(cmd(exe,"--recognition-check-result",queue,directory.name,1).splitlines())
    raw=(attempt/"transcription.mid").read_bytes()
    require(checked["status"]=="verified" and checked["writes"]=="none" and checked["options"]==plan["options"]
        and int(checked["samples"])==int(plan["samples"]) and sha(raw)==checked["result.sha256"],"Native output bound incorrectly")
    notes=midi_read(raw,seconds,truth,engine,arm)
    require(len(notes)==int(checked["notes"]),"Native MIDI count mismatch")
    if engine=="dettato-native":require(ev.verify_models(model)==pins,"Original Dettato weights changed")
    else:ev.verify_file(model,230444,BP_SHA)
    arm["status"]="measured"

def transkun_worker(args):
    from importlib import resources,metadata
    import torch,numpy as np,moduleconf
    from scipy.io import wavfile
    from transkun.Data import writeMidi
    source,output,receipt=map(Path,args)
    torch.set_num_threads(2);torch.set_num_interop_threads(1);torch.manual_seed(0)
    require(not torch.cuda.is_available(),"CPU only")
    package=resources.files("transkun")
    weight=Path(str(package/"pretrained"/"2.0.pt")); conf_path=Path(str(package/"pretrained"/"2.0.conf"))
    conf=moduleconf.parseFromFile(str(conf_path))
    model=conf["Model"].module.TransKun(conf=conf["Model"].config).to("cpu")
    # Official package loader used pre-2.6's non-weights-only default; explicit equivalent here.
    checkpoint=torch.load(str(weight),map_location="cpu",weights_only=False)
    state=checkpoint["best_state_dict"] if "best_state_dict" in checkpoint else checkpoint["state_dict"]
    load=model.load_state_dict(state,strict=False)
    model.eval()
    rate,audio=wavfile.read(source)
    require(rate==model.fs==RATE and audio.dtype==np.float32 and audio.ndim==1,"Unexpected Transkun source PCM")
    x=torch.from_numpy(audio.reshape(-1,1)).to("cpu")
    started=time.monotonic()
    with torch.no_grad():
        notes=model.transcribe(x,stepInSecond=None,segmentSizeInSecond=None,discardSecondHalf=False)
    seconds=time.monotonic()-started
    writeMidi(notes).write(str(output))
    data=dict(version=metadata.version("transkun"),torch=metadata.version("torch"),wheel_checkpoint_sha256=file_digest(weight),
              wheel_conf_sha256=file_digest(conf_path),weight_bytes=weight.stat().st_size,conf_bytes=conf_path.stat().st_size,
              official_no_ext_checkpoint=True,model_rate=model.fs,source_frames=len(audio),threads=torch.get_num_threads(),
              missing_state_keys=len(load.missing_keys),unexpected_state_keys=len(load.unexpected_keys),
              source_sha256=file_digest(source),native_midi_sha256=file_digest(output),inference_seconds=seconds)
    receipt.write_text(json.dumps(data,sort_keys=True),encoding="utf-8")

def run(exe,lock,report):
    require(os.name=="posix" and subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==SOURCE,"Exact Linux C36 checkout required")
    require(file_digest(lock)==LOCK_SHA,"Original CPU lock differs")
    setup_imports()
    import importlib.metadata as md
    pins=json.loads(lock.read_text(encoding="utf-8"))["packages"]
    require(all(md.version(p["name"])==p["version"] for p in pins),"Installed CPU pin versions differ")
    report.update(source=SOURCE,companion_sha256=file_digest(exe),python=sys.version.split()[0],cpu_lock_sha256=LOCK_SHA,
                  original_wheels_verified=47,release_accepted=False,heldout=False,production_changed=False,
                  no_raw_media_midi_artifact=True,quality_gate_changed=False,model_admission_changed=False)
    with tempfile.TemporaryDirectory(prefix="pianino-full2303-private-") as td:
        root=Path(td); source,audio,truth=acquire(root,report); seconds=len(audio)/RATE
        queues={"basic-pitch":root/"BP-Queue","dettato-native":root/"D-Queue"}
        commands={"basic-pitch":"--recognition-audio-init","dettato-native":"--recognition-dettato-audio-init"}
        plans={}
        for engine in queues:
            cmd(exe,commands[engine],queues[engine])
            options=BASIC_DEFAULT if engine=="basic-pitch" else DETTATO_DEFAULT
            plans[engine]=prepare_audio(exe,queues[engine],source,options,engine,audio)
        b=plans["basic-pitch"][2];d=plans["dettato-native"][2]
        require(b["input.sha256"]==d["input.sha256"],"Common normalized PCM differs across native engines")
        report["common_normalized_pcm_sha256"]=b["input.sha256"];report["original_pcm_bits_preserved"]=True
        arms={};report["engines"]=arms
        for engine in ("transkun","basic-pitch","dettato-native"):
            arm={};arms[engine]=arm
            try:
                if engine=="transkun":
                    inp=plans["dettato-native"][0]/"input.wav"; midi=root/"transkun.mid"; rec=root/"transkun.json"
                    env=dict(os.environ);env["CUDA_VISIBLE_DEVICES"]=""
                    stats,out,err=measure([sys.executable,Path(__file__).resolve(),"--transkun-worker",inp,midi,rec],root,"transkun",1200)
                    arm["process"]=stats
                    if stats["exit_code"]!=0:
                        lines=err.read_text(encoding="utf-8",errors="replace").splitlines()
                        arm["diagnostic_exception"]=(next((x[:300] for x in reversed(lines) if re.match(r"^[\w.]+(?:Error|Exception): ",x)), "no exception receipt"))
                    require(stats["exit_code"]==0 and not stats["timed_out"],"Transkun CPU worker failed")
                    details=json.loads(rec.read_text());arm["worker"]=details
                    require(details["version"]=="2.0.1" and details["source_sha256"]==d["input.sha256"]
                            and file_digest(midi)==details["native_midi_sha256"],"Transkun output identity differs")
                    midi_read(midi.read_bytes(),seconds,truth,engine,arm);arm["status"]="measured"
                else:
                    directory,attempt,plan=plans[engine];arm["normalized_input_sha256"]=plan["input.sha256"]
                    arm["options"]=parse_options(plan["options"])
                    native_arm(exe,root,queues[engine],directory,attempt,plan,truth,seconds,engine,arm)
            except Exception as error:
                arm["status"]="failed";arm["error"]=str(error)[:400]
            require(file_digest(source)==AUDIO_SHA,"Source changed")
            for directory,attempt,plan in plans.values():
                require(file_digest(directory/"input.wav")==report["common_normalized_pcm_sha256"],"Common input mutated")
            print(engine+" "+arm["status"],flush=True)
        report["measurement_complete"]=all(x["status"]=="measured" for x in arms.values())
        report["status"]="measured" if report["measurement_complete"] else "partial"
        require(report["measurement_complete"],"One or more arms failed")
if __name__=="__main__":
    if sys.argv[1]=="--install-lock":install_lock(Path(sys.argv[2]));sys.exit(0)
    if sys.argv[1]=="--transkun-worker":transkun_worker(sys.argv[2:]);sys.exit(0)
    require(len(sys.argv)==4,"Expected exact companion, CPU lock and aggregate report")
    report=dict(schema="pianino.c36.full2303-piano-development-v1",status="failed")
    try:run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),report)
    except Exception as error:
        report["error"]=str(error)[:400];raise
    finally:Path(sys.argv[3]).write_text(json.dumps(report,sort_keys=True,indent=2,allow_nan=False),encoding="utf-8")
