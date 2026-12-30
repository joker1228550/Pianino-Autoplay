"""Test-only original synthetic MIDI/pedal exercise. Never consult or download external music."""
from collections import defaultdict, deque
import hashlib, json, math, os, sys, tempfile, time
from pathlib import Path
import numpy as np
from scipy.io import wavfile
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import maximum_bipartite_matching
import mido
from importlib import metadata
import dot_c36_full2303_piano as prior

RATE=44100
SECONDS=9
# Original basic exercise, deliberately repeated keys, held pedal, chord and dry control.
RAW=[(.40,.64,55,77),(.88,1.11,60,88),(1.28,1.50,60,71),
     (1.63,1.88,67,95),(2.10,2.42,62,80),(2.10,2.42,65,69),
     (3.25,3.66,57,86),(4.15,4.59,60,78),(4.75,5.10,60,90),
     (5.28,5.53,69,82),(5.79,6.07,65,69),(6.82,7.25,58,78)]
PED=[(.72,2.92),(4.00,6.48)]
WEIGHT="50a80010effc2a59ffcd068a95cd2b29bd7f23a27a3515bc3ccd209c89a3d44c"
CONF="d3d989214eb148230ee5df476d994dcde6af595904d3f968f1221d2e3bea5ac6"

def require(x,msg):
    if not x: raise AssertionError(msg)
def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def make_midi(path,ped):
    midi=mido.MidiFile(type=0,ticks_per_beat=1000)
    tr=mido.MidiTrack();midi.tracks.append(tr)
    events=[(0,0,mido.MetaMessage("set_tempo",tempo=500000))]
    for a,b,p,v in RAW:
        events += [(a,2,mido.Message("note_on",note=p,velocity=v)),
                   (b,1,mido.Message("note_off",note=p,velocity=0))]
    for a,b in ped:
        events += [(a,0,mido.Message("control_change",control=64,value=127)),
                   (b,0,mido.Message("control_change",control=64,value=0))]
    previous=0
    for t,_,msg in sorted(events,key=lambda e:e[:2]):
        ticks=round(t*2000);tr.append(msg.copy(time=ticks-previous));previous=ticks
    tr.append(mido.MetaMessage("end_of_track",time=round(SECONDS*2000)-previous))
    midi.save(path)

def read_midi(path):
    active=defaultdict(deque); notes=[]; controls=defaultdict(list); t=0.0
    mf=mido.MidiFile(path,clip=False)
    for msg in mf:
        t+=msg.time
        if msg.type=="note_on" and msg.velocity:
            require(msg.channel!=9,"Unexpected drum channel")
            active[msg.channel,msg.note].append((t,msg.velocity))
        if msg.type=="note_off" or (msg.type=="note_on" and not msg.velocity):
            q=active[msg.channel,msg.note];require(bool(q),"MIDI unmatched note-off")
            a,v=q.popleft();require(t>=a,"Reversed MIDI interval")
            notes.append((a,t,msg.note,v,msg.channel))
        elif msg.type=="control_change" and msg.control==64:
            controls[msg.channel].append((t,msg.value))
    require(not any(active.values()),"MIDI unclosed note events")
    episodes=defaultdict(list); open_count=0
    for c,events in controls.items():
        start=None
        for t,v in events:
            if v>=64 and start is None:start=t
            elif v<64 and start is not None:episodes[c].append((start,t));start=None
        if start is not None:open_count+=1;episodes[c].append((start,max(SECONDS,start)))
    return sorted(notes),episodes, sum(map(len,controls.values())),open_count

def extend(notes,ped):
    """Physical key-off proxy: keep note lit until pedal release, truncate at repeat."""
    out=[]
    for a,b,p,v,c in notes:
        end=b
        for start,stop in ped.get(c,[]):
            if start<=b<stop: end=max(end,stop);break
        next_on=min((on for on,off,pitch,velocity,ch in notes if ch==c and pitch==p and on>a),default=float("inf"))
        if next_on>=b:end=min(end,next_on)
        out.append((a,end,p,v,c))
    return sorted(out)

def calc(ref,est,offset):
    if not ref or not est:
        count=0
    else:
        matrix=np.asarray([[r[2]==e[2] and abs(r[0]-e[0])<=.05 and
            (not offset or abs(r[1]-e[1])<=max(.05,.2*(r[1]-r[0]))) for e in est] for r in ref],dtype=bool)
        count=int(np.sum(maximum_bipartite_matching(csr_matrix(matrix),perm_type="column")>=0))
    return dict(reference=len(ref),predicted=len(est),matches=count,precision=count/len(est) if est else None,
                recall=count/len(ref) if ref else None,f1=2*count/(len(ref)+len(est)) if ref or est else None)

def synth(path,notes,ped):
    # Deliberate synthetic envelope proxy, NOT a piano recording/sample bank.
    # Each partial decays while held; fast release after key/pedal release, including repeated keys.
    audible=extend(notes,ped); out=np.zeros(RATE*SECONDS,dtype=np.float64)
    for a,b,p,v,c in audible:
        first=round(a*RATE); last=min(len(out),round((b+.28)*RATE))
        t=np.arange(last-first,dtype=np.float64)/RATE
        f=440*2**((p-69)/12)
        envelope=(1-np.exp(-t/.004))*np.exp(-t/1.5)*np.exp(-np.maximum(t-(b-a),0)/.055)
        partial=np.zeros_like(t)
        for k,w in enumerate((1,.65,.38,.22,.10,.05),1):
            partial+=w*np.sin(2*np.pi*f*k*np.sqrt(1+.00015*k*k)*t)*np.exp(-t*.12*k)
        out[first:last]+=(v/127)**1.6*envelope*partial
    out=(out*0.72/max(abs(out))).astype(np.float32)
    wavfile.write(path,RATE,out)

def flat_ped(ped):
    return [(a,b,64,127,c) for c,intervals in ped.items() for a,b in intervals]

def run(root,lock,report):
    require(sha(lock)==prior.LOCK_SHA,"CPU lock mismatch")
    pins=json.loads(lock.read_text())["packages"]
    require(len(pins)==47 and all(metadata.version(p["name"])==p["version"] for p in pins),"Wheel versions differ")
    report.update(source_checkpoint=WEIGHT,source_config=CONF,cpu_lock_sha256=prior.LOCK_SHA,
      source_kind="original synthetic harmonic envelope proxy; not true piano or heldout quality",
      release_accepted=False,production_changed=False,quality_gate_changed=False,model_admission_changed=False,
      all_raw_media_private=True,fixture_cases={})
    for case,ped in (("held_repeated",PED),("dry_control",[])):
        ref_midi=root/(case+"-source.mid"); wav=root/(case+".wav")
        make_midi(ref_midi,ped)
        ref,ref_ped,ref_cc,ref_open=read_midi(ref_midi)
        require(len(ref)==len(RAW) and not ref_open,"Synthetic MIDI readback differs")
        require(all(abs(a-x)<1e-7 and abs(b-y)<1e-7 and p==z and v==w
            for (a,b,p,v,c),(x,y,z,w) in zip(ref,sorted(RAW))),"Reference MIDI clock/velocity differs")
        require(len(flat_ped(ref_ped))==len(ped),"Reference pedal pairing differs")
        extended=extend(ref,ref_ped)
        changed=sum(abs(r[1]-e[1])>1e-7 for r,e in zip(ref,extended))
        require((changed>0)==bool(ped),"Fixture does not distinguish raw and played offsets")
        if ped:
            a,b,p,v,c=next(n for n in extended if abs(n[0]-.88)<1e-7)
            require(abs(b-1.28)<1e-7,"Repeat-pitch clipping proxy inconsistent")
        synth(wav,ref,ref_ped)
        est_midi=root/(case+"-pred.mid"); rec=root/(case+"-worker.json")
        details={}
        report["fixture_cases"][case]=details
        t=time.monotonic()
        import subprocess
        p=subprocess.run([sys.executable,str(Path(prior.__file__).resolve()),"--transkun-worker",str(wav),str(est_midi),str(rec)],
                         capture_output=True,timeout=240)
        details.update(wall_seconds=time.monotonic()-t,exit_code=p.returncode)
        require(p.returncode==0,"CPU worker failed")
        worker=json.loads(rec.read_text())
        require(worker["version"]=="2.0.1" and worker["source_sha256"]==sha(wav)
            and worker["source_frames"]==RATE*SECONDS and worker["native_midi_sha256"]==sha(est_midi)
            and worker["wheel_checkpoint_sha256"]==WEIGHT and worker["wheel_conf_sha256"]==CONF
            and worker["missing_state_keys"]==worker["unexpected_state_keys"]==0,"Worker identity mismatch")
        est,est_ped,est_cc,est_open=read_midi(est_midi)
        est_ext=extend(est,est_ped)
        details.update(worker=worker,source_midi_sha256=sha(ref_midi),source_wav_sha256=sha(wav),
          source_note_count=len(ref),reference_pedal_extended_notes=changed,predicted_note_count=len(est),
          reference_cc64_events=ref_cc,predicted_cc64_events=est_cc,reference_pedal_intervals=len(flat_ped(ref_ped)),
          predicted_pedal_intervals=len(flat_ped(est_ped)),unclosed_predicted_pedal_intervals=est_open,
          pedal_onset=calc(flat_ped(ref_ped),flat_ped(est_ped),False),
          pedal_onset_offset=calc(flat_ped(ref_ped),flat_ped(est_ped),True),
          pitch_onset=calc(ref,est,False),raw_key_release=calc(ref,est,True),
          raw_prediction_against_extended_truth=calc(extended,est,True),
          pedal_extended_playback_proxy=calc(extended,est_ext,True))
        require(sha(wav)==worker["source_sha256"],"Source altered")
    report["status"]="measured"

if __name__=="__main__":
    lock,target=map(Path,sys.argv[1:]);report={}
    try:
        with tempfile.TemporaryDirectory(prefix="pianino-pedal-witness-private-") as td:run(Path(td),lock,report)
    except Exception as e:
        report["status"]="failed";report["error"]=str(e)[:300];raise
    finally:target.write_text(json.dumps(report,sort_keys=True),encoding="utf-8")
