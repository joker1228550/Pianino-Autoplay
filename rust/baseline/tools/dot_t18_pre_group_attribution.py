"""Attribution only on the already admitted synthetic CC0 mix. No raw events exported."""
from dot_c36_oracle_stem_study import *
import statistics, math
from collections import Counter
def strict_unique(ref,guess):
    edges=[[j for j,g in enumerate(guess) if g["pitch"]==r["pitch"] and abs(g["on"]-r["on"])<=.05] for r in ref]
    reverse=Counter(j for row in edges for j in row)
    return [(None,"missing") if not js else (None,"ambiguous") if len(js)!=1 or reverse[js[0]]!=1 else (guess[js[0]],"unique") for js in edges]
def group_counts(values):
    return dict(sorted(Counter(map(str,values)).items()))
def audit(ref,pred,records):
    inputs=[x for x in records if x.get("instrument_context_input")]
    pre=[x for x in records if x.get("instrument_context_decode")]
    rowlabels=[x for x in records if x.get("instrument_row_labels")]
    naming=[x for x in records if x.get("instrument_naming")]
    require(0<len(inputs)<=8 and len(inputs)==len(pre)==len(rowlabels)==len(naming),"context trace alignment invalid")
    rows=[];ownership=[]
    for source,ctx,labels,names in zip(inputs,pre,rowlabels,naming):
        n=ctx["rows"];require(0<n<=4096 and n==labels["rows"]==names["rows"]==len(ctx["notes"])==len(labels["top"]),"context row count invalid")
        members=ctx["pre_merge_members"];groups=names["groups"]
        require(len(members)==len(groups) and sorted(i for ids in members for i in ids)==list(range(n)),"premerge membership invalid")
        assigned={}
        for ids,g in zip(members,groups):
            require(len(ids)==g["notes"],"group size differs")
            assigned.update((i,g["chosen"]) for i in ids)
        rate=source["rate"];left=source["context"][0]/rate;start,end=[x/rate for x in source["core"]]
        require(start<end and rate==RATE,"source clock differs")
        local=0
        for i,(note,top) in enumerate(zip(ctx["notes"],labels["top"])):
            on=left+note[0]*ctx["ratio"]
            require(len(top)==3 and 0<=top[0]<=127 and 0<=top[1]<=127 and math.isfinite(top[2]) and 0<=top[2]<=1,"invalid top label")
            if start<=on<end:
                rows.append(dict(on=on,pitch=int(note[2]),top=top[0],runnerup=top[1],gap=top[2],group=assigned[i]))
                local+=1
        ownership.append(dict(core=source["core"],rows=n,owned=local))
    truth=[x for x in ref if not x["drum"]]; final=[x for x in pred if not x["drum"]]
    stage=strict_unique(truth,rows);last=strict_unique(truth,final)
    report={}
    for program in sorted({x["program"] for x in truth}):
        picked=[i for i,x in enumerate(truth) if x["program"]==program]
        a=[stage[i][0] for i in picked if stage[i][1]=="unique"]
        z=[last[i][0] for i in picked if last[i][1]=="unique"]
        joint=[(stage[i][0],last[i][0]) for i in picked if stage[i][1]==last[i][1]=="unique"]
        report[str(program)]=dict(reference=len(picked),pre_status=group_counts(stage[i][1] for i in picked),final_status=group_counts(last[i][1] for i in picked),
            row_top_gm=group_counts(x["top"] for x in a),row_runnerup_gm=group_counts(x["runnerup"] for x in a),median_top_gap=statistics.median(x["gap"] for x in a) if a else None,
            premerge_group_gm=group_counts(x["group"] for x in a),final_gm=group_counts(x["program"] for x in z),
            jointly_unique=len(joint),transitions=group_counts(f'{x["top"]}>{x["group"]}>{y["program"]}' for x,y in joint),
            exact_gm_representable=program in GM_REPRESENTATIVES)
    drum_ref=[x for x in ref if x["drum"]];drum_pred=[x for x in pred if x["drum"]]
    return dict(owned_contexts=ownership,owned_rows=len(rows),per_reference_program=report,
        drum_only=prior.ev.compare(drum_ref,drum_pred,True),drum_reference=len(drum_ref),drum_predictions=len(drum_pred),
        pitched_reference=len(truth),pitched_predictions=len(final),pair_rule="same pitch +/- 50ms, mutual unique; ambiguous separate; no retime",
        row_scores="pre-group averaged per-note top two class representatives; noncalibrated score gap")
GM_REPRESENTATIVES=set()
def run(track,root,exe,lock,report,previous):
    prior.setup_imports()
    require(track=="rock_intense_10403","Fixed admitted fixture only")
    require(prior.file_digest(lock)==prior.LOCK_SHA,"CPU lock changed")
    report.update(source=subprocess.check_output(['git','rev-parse','HEAD'],text=True).strip(),companion_sha256=prior.file_digest(exe),source_interval_seconds=[0,SECONDS],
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
    # Exact previous rendered PCM and fixed original source metadata, not a new source.
    require(previous["track_id"]==track and previous["status"]=="measured","previous receipt mismatch")
    for key in ("float_pcm_mix_sha256","mix_wav_sha256","reference_program_counts","reference_note_count","stem_pcm_sha256"):
        require(previous[key]==report[key],"prior exact fixture differs: "+key)
    vocab=Path("rust/crates/recognition/src/dettato/instruments.rs").read_text()
    GM_REPRESENTATIVES.update(int(x) for x in re.findall(r'\("[^"]+",\s*(\d+),\s*\d+\)',vocab.split("pub const TABLE",1)[1].split("];",1)[0]))
    require(len(GM_REPRESENTATIVES)==73 and 26 in GM_REPRESENTATIVES and not {29,30}&GM_REPRESENTATIVES,"model vocabulary differs")
    impossible=sum(x["program"] not in GM_REPRESENTATIVES for x in ref if not x["drum"])
    report["strict_gm_ceiling"]=dict(unrepresentable_truth=impossible,optimistic_recall=(len(ref)-impossible)/len(ref),
        optimistic_f1=2*(len(ref)-impossible)/(len(ref)*2-impossible),diagnostic_only=True)
    model,pins=prior.fetch_model(root,"dettato-native");report["dettato_original_weights"]=pins
    target=root/"study.mid";cancel=root/"cancel.flag"
    os.environ["PIANINO_DETTATO_CONTEXT_TRACE"]="1"
    stats,out,err=prior.measure([exe,"--dettato-native-instrument-study",model,mixpath,target,"--cancel-file",cancel],
        root,"stage-local",600)
    report["process"]=stats
    require(stats["exit_code"]==0 and not stats["timed_out"] and target.is_file(),"single study pass failed")
    raw=target.read_bytes();pred=prior.quality.parse_midi(raw,SECONDS)
    report["quality"]=scores(ref,pred);report["result_sha256"]=prior.sha(raw)
    report["ordinary_output_sha_equal"]=report["result_sha256"]==previous["direct"]["result_sha256"]
    report["ordinary_metrics_equal"]=report["quality"]==previous["direct"]["quality"]
    # Only the aggregate attribution exits this private directory.
    records=[]
    for line in err.read_text(encoding="utf-8",errors="replace").splitlines():
        if line.startswith("{"):
            try: records.append(json.loads(line))
            except json.JSONDecodeError:pass
    report["attribution"]=audit(ref,pred,records)
    require(prior.ev.verify_models(model)==pins,"original weights changed")
    report["status"]="measured"
if __name__=="__main__":
    exe,lock,previous,out=sys.argv[1:];report={}
    try:
        with tempfile.TemporaryDirectory(prefix="pianino-stage-attribution-private-") as td:
            run("rock_intense_10403",Path(td),Path(exe).resolve(),Path(lock),report,json.loads(Path(previous).read_text()))
    except Exception as e:
        report["status"]="failed";report["error"]=str(e)[:400];raise
    finally:Path(out).write_text(json.dumps(report,sort_keys=True),encoding="utf-8")
