"""Exact C36 native recognition original synthetic note release and pedal diagnostic."""
from collections import Counter
import hashlib, io, json, os, re, sys, tempfile
from pathlib import Path
import numpy as np
from scipy.io import wavfile
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import maximum_bipartite_matching
import mido
import dot_c36_full2303_piano as prior
import dot_c36_transkun_pedal_witness as w

def require(x,msg):
    if not x:raise AssertionError(msg)

def plan(exe,queue,source,engine,original_pcm,options):
    expect_input=prior.file_digest(source)
    lines=prior.cmd(exe,"--recognition-options-plan",queue,source,"0","end",options).splitlines()
    require(lines[0]=="PIANINO-RECOGNITION-ADD-PLAN-4","Unexpected plan schema")
    data=prior.fields(lines[1:])
    expected={"engine":engine,"options":options,"source.bytes":str(source.stat().st_size),
      "source.sha256":expect_input,"source.rate":"44100","source.frames":str(len(original_pcm)),
      "selection":"wav-frames","selection.start-us":"0","selection.end-us":"end",
      "selection.first-frame":"0","selection.end-frame":str(len(original_pcm)),"writes":"none"}
    require(all(data.get(k)==v for k,v in expected.items()),"Fixture plan identity differs")
    approval=data["plan.sha256"]
    require(lines[-1]=="plan.sha256="+approval and approval==prior.sha(("\n".join(lines[:-1])+"\n").encode("ascii")),
        "Plan hash differs")
    prior.queue_state(exe,queue)
    job=approval[:32]
    prior.cmd(exe,"--recognition-options-add",queue,job,source,approval,"0","end",options)
    prior.queue_state(exe,queue,job,"queued")
    jobdir=queue/"jobs"/job; attempt=jobdir/"attempts"/"00000001"
    require((attempt/"queued.manifest").is_file() and not (attempt/"started.manifest").exists(),"Plan started automatically")
    require(prior.file_digest(jobdir/"source.wav")==expect_input and prior.file_digest(jobdir/"input.wav")==data["input.sha256"],
        "Queue source bytes differ")
    rate,prepared=wavfile.read(jobdir/"input.wav")
    require(rate==44100 and prepared.dtype==np.float32 and prepared.tobytes()==original_pcm.tobytes(),
        "Native normalized PCM changed source")
    return jobdir,attempt,data

def velocity_score(ref,est):
    matrix=np.asarray([[r[2]==e[2] and abs(r[0]-e[0])<=.05 for e in est] for r in ref],dtype=bool)
    pairs=maximum_bipartite_matching(csr_matrix(matrix),perm_type="column") if len(ref) and len(est) else [-1]*len(ref)
    diff=[abs(ref[i][3]-est[int(j)][3]) for i,j in enumerate(pairs) if j>=0]
    return dict(matched=len(diff),velocity_mae=(sum(diff)/len(diff)) if diff else None,
       velocity_exact_matches=sum(x==0 for x in diff),reference_velocity_unique=len(set(r[3] for r in ref)),
       predicted_velocity_unique=len(set(e[3] for e in est)))

def run(root,exe,report):
    prior.setup_imports()
    import subprocess
    require(subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==prior.SOURCE,"Not exact C36")
    report.update(source=prior.SOURCE,companion_sha256=prior.file_digest(exe),release_accepted=False,
       production_changed=False,model_admission_changed=False,quality_gate_changed=False,
       source_kind="same original synthetic harmonic envelope; not acoustic or heldout",all_raw_media_private=True)
    reference_sha={
      "held_repeated":("1df2496baa3a278fa38f1f776491252ac233647398ee18ecf469ad0b85496f23","8b2f2ab359daa7ad94de20690dea37cf14e691c4e28c63fa7469e411fd8c534f"),
      "dry_control":("926fa237ffb2de02fd0cf7e8481f83724654ad31809bb074c3d9454c8d212fac","72a90300aa542e5db2a8424f5b0a6ae419ced6be25d31ee045c851ac108421a7")}
    report["engines"]={}
    models={}
    for engine in ("basic-pitch","dettato-native"):
        model,pins=prior.fetch_model(root,engine);models[engine]=(model,pins)
        report["engines"][engine]={"weights":pins,"fixtures":{}}
    for case,ped in (("held_repeated",w.PED),("dry_control",[])):
        midi=root/(case+"-source.mid");wav=root/(case+".wav")
        w.make_midi(midi,ped);ref,rp,rcc,ropen=w.read_midi(midi)
        require(not ropen and len(ref)==12,"Reference MIDI differs")
        ext=w.extend(ref,rp);w.synth(wav,ref,rp)
        require((w.sha(midi),w.sha(wav))==reference_sha[case],"Prior synthetic exact bytes differ")
        rate,pcm=wavfile.read(wav);require(rate==44100 and pcm.dtype==np.float32 and len(pcm)==396900,"PCM shape differs")
        common=None
        for engine in models:
            model,pins=models[engine]
            queue=root/(case+"-"+engine+"-queue")
            opt=prior.BASIC_DEFAULT if engine=="basic-pitch" else prior.DETTATO_DEFAULT
            prior.cmd(exe,"--recognition-audio-init" if engine=="basic-pitch" else "--recognition-dettato-audio-init",queue)
            jobdir,attempt,data=plan(exe,queue,wav,engine,pcm,opt)
            common=data["input.sha256"] if common is None else common
            require(data["input.sha256"]==common,"Engine input differs")
            row=report["engines"][engine]["fixtures"][case]={"normalized_input_sha256":common,
              "source_midi_sha256":w.sha(midi),"source_wav_sha256":w.sha(wav),"options":prior.parse_options(opt)}
            cmd="--recognition-run" if engine=="basic-pitch" else "--recognition-dettato-run-checkpoint"
            stats,out,err=prior.measure([exe,cmd,queue,jobdir.name,1,model],root,case+"-"+engine,600,
                 [exe,"--recognition-cancel",queue,jobdir.name,1])
            row["process"]=stats
            require(stats["exit_code"]==0 and not stats["timed_out"],"Native worker did not finish")
            prior.queue_state(exe,queue,jobdir.name,"ready");row["queue_ready"]=True
            if engine=="dettato-native":
                lines=out.read_text(encoding="utf-8",errors="replace").splitlines()
                progress=[re.fullmatch(r"stage=segment;done=(\d+);total=(\d+);source=computed",x) for x in lines if x.startswith("stage=segment;")]
                require(progress and all(m and int(m[1])==i+1 and int(m[2])==len(progress) for i,m in enumerate(progress)),"Context sequence incomplete")
                cp=prior.fields(prior.cmd(exe,"--recognition-dettato-checkpoints",queue,jobdir.name,1).splitlines())
                require(cp["status"]=="checkpoint-verified" and int(cp["segments.completed"])==int(cp["segments.total"])==len(progress),"Checkpoint readback differs")
                row["computed_contexts"]=len(progress);row["checkpoint_verified"]=True
            checked=prior.fields(prior.cmd(exe,"--recognition-check-result",queue,jobdir.name,1).splitlines())
            raw=(attempt/"transcription.mid").read_bytes()
            require(checked["status"]=="verified" and checked["writes"]=="none" and checked["options"]==opt and
                 int(checked["samples"])==int(data["samples"]) and checked["result.sha256"]==prior.sha(raw),"Native output not verified")
            notes=prior.quality.parse_midi(raw,w.SECONDS)
            require(len(notes)==int(checked["notes"]),"Independent MIDI count differs")
            if engine=="dettato-native":
                native=prior.ev.inspect_native_smf(raw,w.SECONDS)
                key=lambda x:(x["drum"],x["program"],x["pitch"],round(x["on"]*9600),round(x["off"]*9600),x["velocity"])
                require(Counter(map(key,native["notes"]))==Counter(map(key,notes)),"Independent native canonical parser differs")
            mf=mido.MidiFile(file=io.BytesIO(raw),clip=False)
            controls=Counter(msg.control for tr in mf.tracks for msg in tr if msg.type=="control_change")
            require(controls[64]==0,"Unexpected CC64 in current native note-only writer; inspect")
            est=[(n["on"],n["off"],n["pitch"],n["velocity"],0) for n in notes]
            drum_count=sum(n["drum"] for n in notes)
            row.update(result_midi_sha256=prior.sha(raw),result_midi_format=mf.type,notes=len(est),drums=drum_count,
              independent_midi_readback=True,reference_cc64_events=rcc,predicted_cc64_events=controls[64],
              all_control_change_events=sum(controls.values()),reference_pedal_intervals=len(w.flat_ped(rp)),predicted_pedal_intervals=0,
              pedal_onset=w.calc(w.flat_ped(rp),[],False),pedal_onset_offset=w.calc(w.flat_ped(rp),[],True),
              pitch_onset=w.calc(ref,est,False),raw_key_release=w.calc(ref,est,True),
              raw_prediction_against_extended_truth=w.calc(ext,est,True),pedal_extended_playback_proxy=w.calc(ext,est,True),
              velocity_proxy_comparison=velocity_score(ref,est))
            require(prior.file_digest(jobdir/"input.wav")==common and w.sha(wav)==reference_sha[case][1],"Input changed")
    require(prior.ev.verify_models(models["dettato-native"][0])==models["dettato-native"][1],"Dettato model changed")
    prior.ev.verify_file(models["basic-pitch"][0],230444,prior.BP_SHA)
    report["status"]="measured"

if __name__=="__main__":
    exe,target=map(Path,sys.argv[1:]);report={}
    try:
        with tempfile.TemporaryDirectory(prefix="pianino-native-pedal-private-") as td:run(Path(td),exe.resolve(),report)
    except Exception as e:
        report["status"]="failed";report["error"]=str(e)[:350];raise
    finally:target.write_text(json.dumps(report,sort_keys=True),encoding="utf-8")
