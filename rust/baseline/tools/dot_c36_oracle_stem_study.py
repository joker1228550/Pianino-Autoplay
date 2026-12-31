"""One bounded original CC0 MIDI-derived oracle separation development test.
No author recording is reconstructed or claimed: independent fixed rendering.
Only aggregate evidence leaves the ephemeral job; no product/model admission.
"""
from collections import Counter, defaultdict
from fractions import Fraction
from pathlib import Path
import ctypes as C
import ctypes.util, io, json, os, re, sys, tempfile, time, urllib.request, subprocess
import numpy as np
from scipy.io import wavfile
import mido
import dot_c36_full2303_piano as prior
import dot_c36_native_pedal_witness as native
RATE=44100
SECONDS=32
FRAMES=RATE*SECONDS
BASE="https://raw.githubusercontent.com/carf-coder/keynata-commons/v1.0.0/"
PINS={
 "rock_intense_10403":(3163,"30eb9267cae9a55d629aa5ac8e1daadf4f95e377",16386,"c2e1b7496560203415fefd494e22a52382d148c3","66d2a057f569ff019978e290b4109774383e5e55e9ee873dd38721ae0f529fdc"),
 "classical_quartet_4601":(3423,"f337587d18e755ab611102bb1080e6ead95f4739",3105,"1a519ceabc3eb66cfe02482cd3c1733d13bed6b7","71d84a389b4c34bf097131bea642929ab044710fcf28afd6436f0a66ad24dba2")}
BANKS=(("GeneralUser-GS.sf2",32319396,"298b552d2e9d1307e03e5c5c99d2c046aaed9ec3"),
       ("040_Florestan_String_Quartet.sf2",3176318,"2979ccddd8d34588b949c8db0a4e428d821cf821"))
LICENSE=(16609,"0b4c8c27d125460757c48b87185387f47ffa03bd")
TRANSKUN="50a80010effc2a59ffcd068a95cd2b29bd7f23a27a3515bc3ccd209c89a3d44c"
TRANSKUN_CONF="d3d989214eb148230ee5df476d994dcde6af595904d3f968f1221d2e3bea5ac6"

def require(x,msg):
    if not x:raise AssertionError(msg)
def fetch(name,path,size,blob,expected=None):
    count=0
    with urllib.request.urlopen(urllib.request.Request(BASE+name,headers={"User-Agent":"Pianino original CC0 oracle research"}),timeout=120) as f,path.open("xb") as out:
        require(f.geturl().startswith("https://"),"Non-HTTPS redirect")
        while True:
            buf=f.read(min(1024*1024,size-count+1))
            if not buf:break
            count+=len(buf);require(count<=size,"Source size exceeded")
            out.write(buf)
    data=path.read_bytes()
    require(count==size and prior.git_blob(data)==blob and (expected is None or prior.sha(data)==expected),"Source Git/sha identity differs")
    return dict(bytes=count,git_blob=blob,sha256=prior.sha(data))

def acquire(track,root,report):
    msize,mblob,msmid,midblob,midsha=PINS[track];prefix="release/tracks/"+track+"/"
    meta=root/"metadata.json";mid=root/"author.mid";lic=root/"license.md"
    meta_pin=fetch(prefix+"metadata.json",meta,msize,mblob)
    d=json.loads(meta.read_text(encoding="utf-8"))
    require(d["track_id"]==track and d["license"]["generated_content"]=="CC0-1.0"
            and d["screening"]["passed"] is True,"Author CC0/source screening identity differs")
    entries=[x for x in d["files"] if x["name"]==track+".mid" and x["role"]=="main"]
    require(len(entries)==1 and entries[0]["bytes"]==msmid and entries[0]["sha256"]==midsha,"Author paired MIDI metadata differs")
    mid_pin=fetch(prefix+track+".mid",mid,msmid,midblob,midsha)
    lpin=fetch("LICENSE-3RD-PARTY.md",lic,*LICENSE)
    lt=lic.read_text(encoding="utf-8")
    require("same ones used to render the WAV and MP3 files" in lt and
            "without restriction for your own music creation" in lt and
            "private or commercial" in lt and "Florestan String Quartet — Public Domain" in lt,
            "Author bank license/provenance differs")
    banks=[];bank_pins=[]
    for file,size,blob in BANKS:
        path=root/file;banks.append(path);bank_pins.append(dict(name=file,**fetch("assets/"+file,path,size,blob)))
    report.update(track_id=track,metadata=meta_pin,reference_midi=mid_pin,
       generated_content_license="CC0-1.0",synthesis_bank_license_document=lpin,
       synthesis_banks=bank_pins,original_author_audio_not_fetched=True,original_author_render_not_reproduced=True,
       bank_licenses=["GeneralUser GS v2.0 (music creation permitted; sample-origin caveat)","Florestan Public Domain"])
    return mid,banks

def schedule(mid):
    mf=mido.MidiFile(mid,clip=False)
    require(mf.type in (0,1) and mf.ticks_per_beat>0,"Unsupported author MIDI clock")
    tick=Fraction(0,1);tempo=500000;events=[];program=defaultdict(int);notes=defaultdict(list)
    changed=defaultdict(set);n=0
    allowed={"note_on","note_off","program_change","control_change","pitchwheel","polytouch","aftertouch"}
    for msg in mido.merge_tracks(mf.tracks):
        require(type(msg.time) is int and msg.time>=0,"Noninteger original tick")
        tick+=Fraction(tempo*msg.time,1000000*mf.ticks_per_beat)
        if msg.is_meta:
            if msg.type=="set_tempo":
                require(msg.tempo>0,"Invalid original tempo");tempo=msg.tempo
            elif msg.type=="midi_port":
                require(msg.port==0,"Multiport source requires independent rendering support")
            continue
        require(msg.type in allowed,"Unsupported original channel event: "+msg.type)
        c=msg.channel
        if msg.type=="program_change":
            program[c]=msg.program;changed[c].add(msg.program)
        if msg.type=="control_change" and msg.control in (0,32):
            require(msg.value==0,"Non-GM bank select is not supported")
        if msg.type=="note_on" and msg.velocity and tick<SECONDS:
            notes[c].append(0 if c==9 else program[c])
        frame=round(tick*RATE)
        if frame<FRAMES:events.append((frame,msg));n+=1
    groups=defaultdict(list)
    for c,v in notes.items():
        require(len(set(v))==1 and (c==9 or len(changed[c])<=1),"Source changes program within channel")
        groups[(c==9,v[0])].append(c)
    require(2<=len(groups)<=6,"Expected bounded independent source groups")
    require(mf.length>SECONDS,"Fixed source interval exceeds original")
    return events,dict(groups),mf.length,mf.ticks_per_beat,n

class Fluid:
    def __init__(self):
        self.lib=C.CDLL(ctypes.util.find_library("fluidsynth") or "libfluidsynth.so.3")
        self.ptr=C.c_void_p;self.i=C.c_int;self.s=C.c_char_p
        self.fn("fluid_version_str",self.s)
        self.version=self.lib.fluid_version_str().decode()
        require(self.version=="2.3.4","Unpinned FluidSynth version")
        for name,rest,args in [
          ("new_fluid_settings",self.ptr,()),("delete_fluid_settings",None,(self.ptr,)),
          ("fluid_settings_setnum",self.i,(self.ptr,self.s,C.c_double)),
          ("fluid_settings_setint",self.i,(self.ptr,self.s,self.i)),
          ("new_fluid_synth",self.ptr,(self.ptr,)),("delete_fluid_synth",None,(self.ptr,)),
          ("fluid_synth_sfload",self.i,(self.ptr,self.s,self.i)),
          ("fluid_synth_program_select",self.i,(self.ptr,self.i,self.i,self.i,self.i)),
          ("fluid_synth_noteon",self.i,(self.ptr,self.i,self.i,self.i)),
          ("fluid_synth_noteoff",self.i,(self.ptr,self.i,self.i)),
          ("fluid_synth_cc",self.i,(self.ptr,self.i,self.i,self.i)),
          ("fluid_synth_pitch_bend",self.i,(self.ptr,self.i,self.i)),
          ("fluid_synth_key_pressure",self.i,(self.ptr,self.i,self.i,self.i)),
          ("fluid_synth_channel_pressure",self.i,(self.ptr,self.i,self.i)),
          ("fluid_synth_set_interp_method",self.i,(self.ptr,self.i,self.i)),
          ("fluid_synth_write_float",self.i,(self.ptr,self.i,self.ptr,self.i,self.i,self.ptr,self.i,self.i)),
          ("fluid_synth_get_internal_bufsize",self.i,(self.ptr,))]:
            self.fn(name,rest,*args)
    def fn(self,name,rest,*args):
        f=getattr(self.lib,name);f.restype=rest;f.argtypes=list(args)
    def render(self,group,channels,events,banks):
        drum,program=group
        cfg=self.lib.new_fluid_settings();require(bool(cfg),"FluidSynth settings unavailable")
        synth=None;voices_expired=0
        try:
            for key,val in ((b"synth.sample-rate",44100.),(b"synth.gain",0.2)):
                require(self.lib.fluid_settings_setnum(cfg,key,val)==0,"FluidSynth num setting failed: "+key.decode())
            for key,val in ((b"synth.reverb.active",0),(b"synth.chorus.active",0),(b"synth.polyphony",256),(b"synth.cpu-cores",1)):
                require(self.lib.fluid_settings_setint(cfg,key,val)==0,"FluidSynth int setting failed: "+key.decode())
            synth=self.lib.new_fluid_synth(cfg);require(bool(synth),"FluidSynth creation failed")
            block=self.lib.fluid_synth_get_internal_bufsize(synth);require(block==64,"Unexpected internal synth buffer")
            bank_ids=[self.lib.fluid_synth_sfload(synth,os.fsencode(p),0) for p in banks]
            require(all(x>=0 for x in bank_ids),"Exact bank load failed")
            target=bank_ids[1] if not drum and 40<=program<=43 else bank_ids[0]
            b=128 if drum else 0
            for c in channels:
                require(self.lib.fluid_synth_program_select(synth,c,target,b,program)==0,"Exact source GM preset unavailable")
            require(self.lib.fluid_synth_set_interp_method(synth,-1,4)==0,"Fixed interpolation failed")
            out=np.zeros((FRAMES,2),dtype=np.float32);pos=0;pointer=C.c_void_p(out.ctypes.data)
            def write(end):
                nonlocal pos
                require(pos<=end<=FRAMES,"Source scheduling frame reversed")
                if end>pos:
                    require(self.lib.fluid_synth_write_float(synth,end-pos,pointer,2*pos,2,pointer,2*pos+1,2)==0,
                            "FluidSynth bounded PCM write failed")
                pos=end
            for frame,msg in events:
                # Every source message advances the shared time; only the
                # selected physical source channels send tone/control events.
                if msg.channel not in channels:continue
                write(frame);c=msg.channel;typ=msg.type
                if typ=="note_on" and msg.velocity:
                    ret=self.lib.fluid_synth_noteon(synth,c,msg.note,msg.velocity)
                elif typ=="note_off" or (typ=="note_on" and not msg.velocity):
                    ret=self.lib.fluid_synth_noteoff(synth,c,msg.note)
                    # Percussion/short samples may already be silent at MIDI release.
                    if ret==-1:voices_expired+=1;ret=0
                elif typ=="program_change":
                    require(drum or msg.program==program,"Program identity changed")
                    ret=self.lib.fluid_synth_program_select(synth,c,target,b,program)
                elif typ=="control_change":
                    # GM bank select 0 messages are semantically redundant and
                    # would disable the explicit standard percussion bank.
                    ret=0 if msg.control in (0,32) else self.lib.fluid_synth_cc(synth,c,msg.control,msg.value)
                elif typ=="pitchwheel":ret=self.lib.fluid_synth_pitch_bend(synth,c,msg.pitch+8192)
                elif typ=="polytouch":ret=self.lib.fluid_synth_key_pressure(synth,c,msg.note,msg.value)
                elif typ=="aftertouch":ret=self.lib.fluid_synth_channel_pressure(synth,c,msg.value)
                else:raise AssertionError("Unexpected original source event")
                require(ret==0,"FluidSynth source event failed: "+typ)
            write(FRAMES)
            require(np.isfinite(out).all() and np.sqrt(np.mean(out.astype(np.float64)**2))>1e-6,"Source stem is silent or corrupt")
            return out,voices_expired
        finally:
            if synth:self.lib.delete_fluid_synth(synth)
            self.lib.delete_fluid_settings(cfg)

def counts(notes):return {f"{int(d)}:{p}":n for (d,p),n in sorted(Counter((x["drum"],x["program"]) for x in notes).items())}
def scores(ref,pred):
    v=prior.scope.strict_scores(ref,pred)
    return dict(drum_aware_pitch=v["pitch"],exact_gm=v["program"],existing_thresholds_diagnostic_pass=v["passed"],
      reference_notes=len(ref),predicted_notes=len(pred),reference_program_counts=counts(ref),predicted_program_counts=counts(pred))
def native_arm(exe,root,wav,label,pcm,model):
    queue=root/(label+"-queue");prior.cmd(exe,"--recognition-dettato-audio-init",queue)
    directory,attempt,plan=native.plan(exe,queue,wav,"dettato-native",pcm,prior.DETTATO_DEFAULT)
    stats,out,err=prior.measure([exe,"--recognition-dettato-run-checkpoint",queue,directory.name,1,model],
         root,label,600,[exe,"--recognition-cancel",queue,directory.name,1])
    require(stats["exit_code"]==0 and not stats["timed_out"],"Original native recognition failed: "+label)
    prior.queue_state(exe,queue,directory.name,"ready")
    progress=[re.fullmatch(r"stage=segment;done=(\d+);total=(\d+);source=computed",x)
             for x in out.read_text(encoding="utf-8",errors="replace").splitlines() if x.startswith("stage=segment;")]
    require(progress and all(m and int(m[1])==i+1 and int(m[2])==len(progress) for i,m in enumerate(progress)),"Context sequence differs")
    cp=prior.fields(prior.cmd(exe,"--recognition-dettato-checkpoints",queue,directory.name,1).splitlines())
    require(cp["status"]=="checkpoint-verified" and int(cp["segments.completed"])==int(cp["segments.total"])==len(progress),"Context readback differs")
    checked=prior.fields(prior.cmd(exe,"--recognition-check-result",queue,directory.name,1).splitlines())
    raw=(attempt/"transcription.mid").read_bytes()
    require(checked["status"]=="verified" and checked["writes"]=="none" and
       checked["options"]==prior.DETTATO_DEFAULT and checked["result.sha256"]==prior.sha(raw)
       and int(checked["samples"])==int(plan["samples"]),"Native verified result binding differs")
    notes=prior.quality.parse_midi(raw,SECONDS)
    require(len(notes)==int(checked["notes"]),"Independent MIDI count differs")
    native_result=prior.ev.inspect_native_smf(raw,SECONDS)
    key=lambda n:(n["drum"],n["program"],n["pitch"],round(n["on"]*9600),round(n["off"]*9600),n["velocity"])
    require(Counter(map(key,native_result["notes"]))==Counter(map(key,notes)),"Independent native canonical parser differs")
    return notes,dict(process=stats,normalized_input_sha256=plan["input.sha256"],result_sha256=prior.sha(raw),
      computed_contexts=len(progress),checkpoint_verified=True,queue_ready=True,independent_midi_readback=True)

def run(track,root,exe,lock,report):
    prior.setup_imports()
    require(track in PINS and subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()==prior.SOURCE,"Exact source or track differs")
    require(prior.file_digest(lock)==prior.LOCK_SHA,"CPU lock changed")
    report.update(source=prior.SOURCE,companion_sha256=prior.file_digest(exe),source_interval_seconds=[0,SECONDS],
        renderer="FluidSynth 2.3.4; independent per-program channels, no reverb/chorus",render_rate=RATE,frames=FRAMES,
        render_clock="exact rational MIDI tempo; nearest integer samples; synth quantum <=64 frames; no retime",
        release_accepted=False,quality_gate_changed=False,model_admission_changed=False,production_changed=False,
        synthetic_development_not_real_acoustic=True,no_media_or_midi_artifact=True)
    mid,banks=acquire(track,root,report)
    events,groups,length,ppq,n=schedule(mid)
    all_ref=prior.quality.parse_midi(mid.read_bytes(),length+1.0)
    ref=[]
    for x in all_ref:
        if x["on"]<SECONDS:
            ref.append(dict(x,off=min(x["off"],SECONDS)))
    require(ref and all(0<=x["on"]<x["off"]<=SECONDS for x in ref),"Reference excerpt interval differs")
    require(set((x["drum"],x["program"]) for x in ref)==set(groups),"Reference instruments do not match scheduled stems")
    report.update(original_midi_ppq=ppq,original_channel_events_in_excerpt=n,original_duration_seconds=length,
        reference_note_count=len(ref),boundary_clipped_releases=sum(x["on"]<SECONDS<x["off"] for x in all_ref),
        reference_program_counts=counts(ref),synthesis_groups={f"{int(d)}:{p}":channels for (d,p),channels in groups.items()})
    fluid=Fluid();stem_audio={};expired={};start=time.monotonic()
    for group,chs in sorted(groups.items()):
        stem_audio[group],expired[group]=fluid.render(group,chs,events,banks)
    order=sorted(stem_audio)
    aggregate=np.sum(np.stack([stem_audio[g].astype(np.float64) for g in order]),axis=0,dtype=np.float64)
    max_peak=float(np.max(np.abs(aggregate)));require(max_peak>0,"No source signal")
    gain=min(1.0,0.8/max_peak)
    for g in order:stem_audio[g]=(stem_audio[g].astype(np.float64)*gain).astype(np.float32)
    mix=np.sum(np.stack([stem_audio[g].astype(np.float64) for g in order]),axis=0,dtype=np.float64).astype(np.float32)
    require(np.isfinite(mix).all() and float(np.max(np.abs(mix)))<=0.800001,"Exact sum clipping/nonfinite")
    paths={}
    for g in order:
        p=root/(f"source-{int(g[0])}-{g[1]}.wav");wavfile.write(p,RATE,stem_audio[g]);paths[g]=p
    mixpath=root/"direct-mix.wav";wavfile.write(mixpath,RATE,mix)
    reloaded=[]
    for g in order:
        rate,actual=wavfile.read(paths[g]);require(rate==RATE and actual.tobytes()==stem_audio[g].tobytes(),"Stem WAV readback differs")
        reloaded.append(actual.astype(np.float64))
    rate,mixread=wavfile.read(mixpath)
    require(rate==RATE and mixread.tobytes()==np.sum(np.stack(reloaded),axis=0,dtype=np.float64).astype(np.float32).tobytes(),"Mix not exact summed stem PCM")
    report.update(renderer_version=fluid.version,render_seconds=time.monotonic()-start,global_gain=gain,
        float_pcm_mix_sha256=prior.sha(mix.tobytes()),mix_wav_sha256=prior.file_digest(mixpath),
        exact_summed_float_pcm=True,per_stem_individual_normalization=False,expired_voice_release_calls=sum(expired.values()),
        stem_pcm_sha256={f"{int(g[0])}:{g[1]}":prior.sha(stem_audio[g].tobytes()) for g in order})
    # This preflight must pass before any model weights are fetched.
    model,pins=prior.fetch_model(root,"dettato-native");report["dettato_original_weights"]=pins
    direct,metric=native_arm(exe,root,mixpath,"direct",mix,model);report["direct"]=dict(**metric,quality=scores(ref,direct))
    all_pred=[];theory=[];arms={};report["oracle_stems"]=arms
    for g in order:
        name=f"source-{int(g[0])}-{g[1]}";truth=[x for x in ref if (x["drum"],x["program"])==g]
        notes,details=native_arm(exe,root,paths[g],name,stem_audio[g],model)
        arms[name]=dict(**details,quality=scores(truth,notes))
        all_pred.extend(notes)
        theory.extend(dict(x,drum=g[0],program=g[1]) for x in notes)
        if g==(False,0):
            mono=np.mean(stem_audio[g].astype(np.float64),axis=1).astype(np.float32)
            p=root/"piano-mono.wav";wavfile.write(p,RATE,mono)
            out=root/"transkun.mid";receipt=root/"transkun.json"
            stats,stdout,stderr=prior.measure([sys.executable,Path(prior.__file__).resolve(),"--transkun-worker",p,out,receipt],
                 root,"transkun-piano",600)
            require(stats["exit_code"]==0 and not stats["timed_out"],"Independent piano CPU worker failed")
            t=json.loads(receipt.read_text(encoding="utf-8"))
            require(t["version"]=="2.0.1" and t["wheel_checkpoint_sha256"]==TRANSKUN
              and t["wheel_conf_sha256"]==TRANSKUN_CONF and t["source_sha256"]==prior.file_digest(p)
              and t["native_midi_sha256"]==prior.file_digest(out) and t["missing_state_keys"]==t["unexpected_state_keys"]==0,
              "Transkun exact pinned worker differs")
            pred=prior.quality.parse_midi(out.read_bytes(),SECONDS)
            report["transkun_piano_only"]=dict(process=stats,worker=t,quality=scores(truth,pred),same_stem_clock=True,
              stereo_to_mono_explicit=True,no_other_stems_inferred=True)
    require(prior.ev.verify_models(model)==pins,"Native original weights changed")
    report["oracle_primary_unaltered_labels"]=scores(ref,all_pred)
    report["oracle_known_source_label_ceiling_only"]=scores(ref,theory)
    report["oracle_label_ceiling_changes_only_program_and_drum"]=True
    report["no_dedup_no_time_shift_no_tuning"]=True
    report["status"]="measured"

if __name__=="__main__":
    track,exe,lock,out=sys.argv[1:];report={}
    try:
        with tempfile.TemporaryDirectory(prefix="pianino-cc0-oracle-private-") as td:
            run(track,Path(td),Path(exe).resolve(),Path(lock),report)
    except Exception as e:
        report["status"]="failed";report["error"]=str(e)[:400];raise
    finally:Path(out).write_text(json.dumps(report,sort_keys=True),encoding="utf-8")
