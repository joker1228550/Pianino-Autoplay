"""Isolated official Kong note+pedal model diagnostic; no external protected music."""
import hashlib, json, os, sys, tempfile, time, urllib.request
from pathlib import Path
import dot_c36_full2303_piano as prior
MODEL_BYTES=171966578
MODEL_MD5="22b961b77c1878239fec963362097045"
MODEL_URL="https://zenodo.org/api/records/4034264/files/CRNN_note_F1=0.9677_pedal_F1=0.9186.pth/content"
METADATA_URL="https://api.datacite.org/dois/10.5281/zenodo.4034264"
MODEL_FILES="https://zenodo.org/api/records/4034264/files"
WHEEL_SHA="64348200b700a0ee792aa62386803fb2a638e378b3835b9a7ccff4701f0612f5"
def require(x,msg):
    if not x:raise AssertionError(msg)

def fetch_weights(target,report):
    headers={"User-Agent":"Pianino research diagnostic","Accept":"application/json"}
    def get(u):
        with urllib.request.urlopen(urllib.request.Request(u,headers=headers),timeout=45) as f:
            require(f.geturl().startswith("https://"),"Non-HTTPS metadata redirect")
            return json.load(f)
    license_doc=get(METADATA_URL)
    rights=license_doc["data"]["attributes"]["rightsList"]
    require(any(x.get("rightsIdentifier")=="cc-by-4.0" for x in rights),"Original license rights changed")
    listing=get(MODEL_FILES)["entries"]
    require(len(listing)==1 and listing[0]["key"]=="CRNN_note_F1=0.9677_pedal_F1=0.9186.pth" and
      listing[0]["size"]==MODEL_BYTES and listing[0]["checksum"]=="md5:"+MODEL_MD5 and
      listing[0]["links"]["content"]==MODEL_URL,"Official checkpoint provenance changed")
    md5=hashlib.md5(); sha=hashlib.sha256(); length=0
    with urllib.request.urlopen(urllib.request.Request(MODEL_URL,headers={"User-Agent":"Pianino research diagnostic"}),timeout=120) as f,target.open("xb") as dst:
        require(f.geturl().startswith("https://"),"Non-HTTPS checkpoint redirect")
        while True:
            buf=f.read(min(1024*1024,MODEL_BYTES-length+1))
            if not buf:break
            length+=len(buf);require(length<=MODEL_BYTES,"Checkpoint size exceeded")
            md5.update(buf);sha.update(buf);dst.write(buf)
    require(length==MODEL_BYTES and md5.hexdigest()==MODEL_MD5,"Official checkpoint identity mismatch")
    report.update(checkpoint_url=MODEL_URL,checkpoint_author_license="CC-BY-4.0",checkpoint_bytes=length,
      checkpoint_author_md5=md5.hexdigest(),checkpoint_sha256=sha.hexdigest(),inference_wheel_version="0.0.6",
      inference_wheel_sha256=WHEEL_SHA,inference_wheel_license="MIT")

def worker(args):
    source,output,receipt,weight,expected=map(str,args)
    import torch,librosa,numpy as np
    from scipy.io import wavfile
    from piano_transcription_inference import PianoTranscription,sample_rate
    from importlib import metadata
    from pathlib import Path
    torch.set_num_threads(2);torch.set_num_interop_threads(1);torch.manual_seed(0)
    require(not torch.cuda.is_available(),"CPU only")
    require(prior.file_digest(Path(weight))==expected,"Checkpoint changed before inference")
    rate,audio=wavfile.read(source)
    require(rate==44100 and audio.dtype==np.float32 and audio.ndim==1 and np.isfinite(audio).all() and sample_rate==16000,
       "Original PCM or model format differs")
    pcm_sha=prior.sha(audio.tobytes())
    x=librosa.resample(audio,orig_sr=rate,target_sr=sample_rate,res_type="soxr_hq")
    require(x.dtype==np.float32 and np.isfinite(x).all() and len(x)==int(np.ceil(len(audio)*sample_rate/rate)),"Resampled geometry differs")
    # Unmodified official API; independent strict verification of both model state dicts.
    # Torch2.6 safely defaults to weights-only deserialization; do not bypass.
    model=PianoTranscription(device="cpu",checkpoint_path=weight)
    state=torch.load(weight,map_location="cpu",weights_only=True)["model"]
    a=model.model.note_model.load_state_dict(state["note_model"],strict=True)
    b=model.model.pedal_model.load_state_dict(state["pedal_model"],strict=True)
    require(not a.missing_keys and not a.unexpected_keys and not b.missing_keys and not b.unexpected_keys,
       "Distinct note/pedal model state mismatch")
    del state
    t=time.monotonic()
    with torch.no_grad(): data=model.transcribe(x,output)
    duration=time.monotonic()-t
    require(Path(output).is_file() and prior.file_digest(Path(weight))==expected,"Inference output/weights changed")
    details=dict(version=metadata.version("piano-transcription-inference"),torch=metadata.version("torch"),
       librosa=metadata.version("librosa"),torchlibrosa=metadata.version("torchlibrosa"),checkpoint_sha256=expected,
       original_pcm_sha256=pcm_sha,original_wav_sha256=prior.file_digest(Path(source)),
       original_frames=len(audio),original_rate=rate,model_rate=sample_rate,model_frames=len(x),
       model_pcm_sha256=prior.sha(x.tobytes()),resampler="librosa soxr_hq",no_retime=True,
       strict_note_and_pedal_state=True,inference_seconds=duration,output_midi_sha256=prior.file_digest(Path(output)),
       thresholds=dict(onset=model.onset_threshold,offset=model.offset_threshod,frame=model.frame_threshold,
                       pedal_offset=model.pedal_offset_threshold),threads=torch.get_num_threads())
    Path(receipt).write_text(json.dumps(details,sort_keys=True),encoding="utf-8")

def run(root,lock,report):
    import dot_c36_transkun_pedal_witness as w
    import numpy as np
    from importlib import metadata
    require(prior.file_digest(lock)==prior.LOCK_SHA,"Prior CPU lock changed")
    pins=json.loads(lock.read_text())["packages"]
    require(len(pins)==47 and all(metadata.version(p["name"])==p["version"] for p in pins),"Prior wheel lock drift")
    require(metadata.version("piano-transcription-inference")=="0.0.6","Wrong original API")
    report.update(release_accepted=False,production_changed=False,quality_gate_changed=False,
      model_admission_changed=False,no_raw_media_midi_artifacts=True,training_note_targets_pedal_extended=True,
      sustain_only_binary=True,training_sources_unavailable=False,heldout=False)
    path=root/"model.pth";fetch_weights(path,report)
    reference_sha={
      "held_repeated":("1df2496baa3a278fa38f1f776491252ac233647398ee18ecf469ad0b85496f23","8b2f2ab359daa7ad94de20690dea37cf14e691c4e28c63fa7469e411fd8c534f"),
      "dry_control":("926fa237ffb2de02fd0cf7e8481f83724654ad31809bb074c3d9454c8d212fac","72a90300aa542e5db2a8424f5b0a6ae419ced6be25d31ee045c851ac108421a7")}
    cases={};report["fixture_cases"]=cases
    def infer(case,wav):
        out=root/(case+"-pred.mid");rec=root/(case+"-worker.json")
        row=cases[case]={}
        stats,stdout,stderr=prior.measure([sys.executable,Path(__file__).resolve(),"--worker",wav,out,rec,path,
            report["checkpoint_sha256"]],root,case,1800)
        row["process"]=stats
        if stats["exit_code"]:
            import re
            row["error"]=next((x[:350] for x in reversed(stderr.read_text(encoding="utf-8",errors="replace").splitlines())
                                if re.match(r"^[\w.]+(?:Error|Exception): ",x)),"No model exception receipt")
        require(stats["exit_code"]==0 and not stats["timed_out"],"Official model worker failed")
        d=json.loads(rec.read_text());row["worker"]=d
        require(d["version"]=="0.0.6" and d["original_wav_sha256"]==w.sha(wav)
            and d["output_midi_sha256"]==w.sha(out) and d["strict_note_and_pedal_state"],"Output identity differs")
        return out,row
    for case,ped in (("held_repeated",w.PED),("dry_control",[])):
        midi=root/(case+"-source.mid");wav=root/(case+".wav")
        w.make_midi(midi,ped);ref,ref_ped,ref_cc,ref_open=w.read_midi(midi)
        require(not ref_open and len(ref)==len(w.RAW),"Synthetic source differs")
        ext=w.extend(ref,ref_ped);w.synth(wav,ref,ref_ped)
        require((w.sha(midi),w.sha(wav))==reference_sha[case],"Prior original synthetic fixture hash differs")
        out,row=infer(case,wav)
        est,ep,cc,opened=w.read_midi(out)
        changed=sum(abs(r[1]-e[1])>1e-7 for r,e in zip(ref,ext))
        row.update(source_midi_sha256=w.sha(midi),source_wav_sha256=w.sha(wav),source_note_count=len(ref),
           reference_pedal_extended_notes=changed,predicted_note_count=len(est),reference_cc64_events=ref_cc,
           predicted_cc64_events=cc,reference_pedal_intervals=len(w.flat_ped(ref_ped)),predicted_pedal_intervals=len(w.flat_ped(ep)),
           unclosed_predicted_pedal_intervals=opened,pedal_onset=w.calc(w.flat_ped(ref_ped),w.flat_ped(ep),False),
           pedal_onset_offset=w.calc(w.flat_ped(ref_ped),w.flat_ped(ep),True),pitch_onset=w.calc(ref,est,False),
           raw_key_release=w.calc(ref,est,True),raw_prediction_against_extended_truth=w.calc(ext,est,True),
           pedal_extended_playback_proxy=w.calc(ext,w.extend(est,ep),True))
    # Real piano CC0, individually verified artist source; not strict captured key/pedal/velocity truth.
    # Only old parser/metrics, do not run any prior engine or fetch any other recordings.
    prior.setup_imports()
    source_info={};report["real_piano_source"]=source_info
    raw,audio,truth=prior.acquire(root,source_info)
    out,row=infer("full2303",raw)
    require(row["worker"]["original_pcm_sha256"]==source_info["source_pcm_sha256"],"Actual source clock/PCM changed")
    prior.midi_read(out.read_bytes(),len(audio)/44100,truth,"kong",row)
    require(prior.file_digest(raw)==prior.AUDIO_SHA,"Actual source changed")
    report["status"]="measured"

if __name__=="__main__":
    if sys.argv[1]=="--worker":
        worker(sys.argv[2:]);sys.exit(0)
    lock,target=map(Path,sys.argv[1:]);report={}
    try:
        with tempfile.TemporaryDirectory(prefix="pianino-kong-private-") as td:run(Path(td),lock,report)
    except Exception as e:
        report["status"]="failed";report["error"]=str(e)[:350];raise
    finally:target.write_text(json.dumps(report,sort_keys=True),encoding="utf-8")
