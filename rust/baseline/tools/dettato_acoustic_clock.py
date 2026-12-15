"""Independent acoustic timing contrast for already measured MusicNet excerpts.

Uses the exact staged PCM and pinned truth, not a neural transcription or
a correction to any source, MIDI or acceptance score. Harmonic energy
rise in a polyphonic mixture is evidence of activity, not source identity.
"""
import argparse
import math
from pathlib import Path
import wave

from dettato_clock_diagnostic import SHIFT_MS, DRIFT_PPM
from dettato_eval import LOCK, SOURCE, digest
from dettato_musicnet_verified import bounded_read
from dettato_musicnet_mirror import checked_proof
from dettato_recording_summary import require
from dettato_corpus import write_json

RATE = 44100
HOP = 220
FFT_SIZES = (2048,4096)
MAX_EVENTS = 4096
MAX_SECONDS = 128
# Fixed cohort margin accommodates every allowed shift/drift, FFT context,
# and contrast control. The event set never changes during the search.
MARGIN = 1.25


def pcm16(path, seconds):
    import numpy as np
    with wave.open(str(path),"rb") as w:
        require(w.getframerate()==RATE and w.getsampwidth()==2
                and w.getnchannels() in (1,2) and w.getcomptype()=="NONE"
                and 0<w.getnframes()<=MAX_SECONDS*RATE
                and w.getnframes()/RATE==seconds,"Unexpected staged PCM geometry")
        channels=w.getnchannels()
        frames=w.getnframes()
        raw=w.readframes(frames)
        require(len(raw)==frames*channels*2,"Truncated staged PCM")
    # Average energy across channels, NOT waveform, avoiding phase
    # cancellation between left and right. Keep original sample clock.
    return np.frombuffer(raw,dtype="<i2").reshape(frames,channels).astype(np.float64)/32768


def event_rows(rows, seconds):
    """Deduplicate exact pitch/attack pairs; expose exclusions explicitly."""
    require(isinstance(rows,list) and len(rows)<=MAX_EVENTS,"Too many acoustic diagnostic events")
    unique=set()
    for p,t in rows:
        require(type(p) is int and 0<=p<=127 and type(t) in (int,float)
                and math.isfinite(t) and 0<=t<seconds,"Invalid acoustic event")
        unique.add((p,t))
    cohort=sorted((p,t) for p,t in unique if MARGIN<=t<seconds-MARGIN)
    return cohort,dict(input_events=len(rows),exact_duplicate_events=len(rows)-len(unique),
                       boundary_excluded=len(unique)-len(cohort),cohort_events=len(cohort))


def onset_bank(samples, pitches, fft):
    """Centered STFT, positive harmonic-band log-energy change.

    No resampling, tuning adjustment, model inference or per-track learned
    threshold. Two resolutions use the same absolute sample centers.
    Returns pitch-indexed, robustly scaled nonnegative contrast features.
    """
    import numpy as np
    require(samples.ndim==2 and samples.shape[1] in (1,2)
            and 0<len(samples)<=MAX_SECONDS*RATE and np.isfinite(samples).all()
            and fft in FFT_SIZES and pitches==sorted(set(pitches))
            and pitches and all(type(p) is int and 0<=p<=127 for p in pitches),
            "Invalid spectral input")
    centers=np.arange(0,len(samples),HOP,dtype=np.int64)
    require(len(centers)>=10,"Insufficient audio context")
    padded=np.pad(samples,((fft//2,fft//2),(0,0)))
    offsets=np.arange(fft,dtype=np.int64)
    win=np.hanning(fft)
    # The band index is fixed before inspecting audio. Use up to four
    # harmonics, a minimum one-bin half-width, and no Nyquist wraparound.
    bins=[]
    for pitch in pitches:
        f0=440*2**((pitch-69)/12)
        bands=[]
        for h in range(1,5):
            f=f0*h
            if f>=RATE/2:
                break
            center=int(round(f*fft/RATE))
            width=max(1,int(round(f*.025*fft/RATE)))
            low=max(1,center-width)
            high=min(fft//2,center+width+1)
            if low<high:
                bands.append((low,high))
        require(bands,"No harmonic band for pitch")
        bins.append(bands)
    energy=np.zeros((len(pitches),len(centers)),dtype=np.float64)
    for first in range(0,len(centers),128):
        at=centers[first:first+128]
        frames=padded[at[:,None]+offsets[None,:],:]*win[None,:,None]
        power=np.mean(np.abs(np.fft.rfft(frames,axis=1))**2,axis=2)/(fft*fft)
        for i,bands in enumerate(bins):
            # Sum power within each band and average log-energy across
            # harmonics. This is a proxy for pitched activity, not a stem.
            values=[np.log1p(1e6*power[:,lo:hi].sum(axis=1)) for lo,hi in bands]
            energy[i,first:first+len(at)]=np.mean(values,axis=0)
    flux=np.zeros_like(energy)
    flux[:,2:-2]=np.maximum(0,energy[:,4:]-energy[:,:-4])
    # Sparse attacks occupy much less than five percent of a recording.
    # Scale only positive rises, so silence does not set their scale to zero.
    scale=np.array([np.quantile(r[r>1e-12],.95) if (r>1e-12).any() else 0 for r in flux])
    active=scale>1e-12
    flux[active]=np.minimum(4,flux[active]/scale[active,None])
    flux[~active]=0
    require(np.isfinite(flux).all(),"Nonfinite harmonic contrast")
    return flux,dict(frames=len(centers),hop_samples=HOP,fft_samples=fft,
                     active_pitches=int(active.sum()),pitch_count=len(pitches))


def contrast(bank, pitch_ids, events, ms=0, ppm=0):
    """Linear interpolation on the original centered frame clock."""
    import numpy as np
    if not events:
        return None
    p=np.asarray([pitch_ids[n[0]] for n in events])
    t=np.asarray([n[1] for n in events],dtype=np.float64)
    x=(t+ms/1000+ppm/1e6*t)*RATE/HOP
    i=np.floor(x).astype(np.int64)
    require((i>=0).all() and (i+1<bank.shape[1]).all(),"Acoustic cohort leaves source")
    frac=x-i
    return float(np.mean(bank[p,i]*(1-frac)+bank[p,i+1]*frac))


def fit(bank, ids, events, affine):
    if not events:
        return None
    best=None
    for ms in SHIFT_MS:
        for ppm in DRIFT_PPM if affine else (0,):
            value=contrast(bank,ids,events,ms,ppm)
            key=(-value,abs(ppm),abs(ms),ms,ppm)
            if best is None or key<best[0]:
                best=(key,dict(shift_ms=ms,drift_ppm=ppm,contrast=value))
    return best[1]


def describe(bank, ids, events, seconds):
    if not events:
        return dict(cohort_events=0,measured=False)
    halves=[[n for n in events if (n[1]>=seconds/2)==bool(i)] for i in (0,1)]
    cross=[]
    for i in (0,1):
        train,test=halves[i],halves[1-i]
        f=fit(bank,ids,train,True)
        cross.append(dict(fit_half=i+1,fit_events=len(train),test_events=len(test),fit=f,
            test_unshifted=contrast(bank,ids,test),
            test_transformed=None if f is None else contrast(bank,ids,test,f["shift_ms"],f["drift_ppm"])))
    return dict(cohort_events=len(events),measured=True,
        unshifted=contrast(bank,ids,events),
        contrast_controls=dict(minus_250_ms=contrast(bank,ids,events,-250),
                               plus_250_ms=contrast(bank,ids,events,250)),
        constant_fit=fit(bank,ids,events,False),affine_fit=fit(bank,ids,events,True),
        cross_half_diagnostics=cross)


def analyze(samples, truth, native):
    seconds=len(samples)/RATE
    require(16<seconds<=MAX_SECONDS,"Expected bounded real-composition clock")
    t,tmeta=event_rows(truth,seconds)
    n,nmeta=event_rows(native,seconds)
    pitches=sorted({p for p,_ in t+n})
    require(pitches,"No interior acoustic cohort")
    ids={p:i for i,p in enumerate(pitches)}
    results=[]
    for fft in FFT_SIZES:
        bank,info=onset_bank(samples,pitches,fft)
        results.append(dict(**info,annotation=describe(bank,ids,t,seconds),
                            native=describe(bank,ids,n,seconds)))
    return dict(annotation_cohort=tmeta,native_cohort=nmeta,resolutions=results,
                centered_window_may_peak_before_attack=True,
                pitch_activity_not_physical_instrument_identity=True,
                fitted_contrast_not_acceptance_metric=True,
                source_alignment_error_proven=False,production_changed=False)


def review(root,work,prior):
    proof=checked_proof(root,work)
    previous,_=bounded_read(prior/"musicnet-mirror-proof.json")
    require(proof==previous,"Reproduced source proof differs from measured corpus")
    corpus,corpus_sha=bounded_read(work/"evidence"/"corpus.json")
    evaluation,eval_sha=bounded_read(prior/"long-evaluation.json")
    require(evaluation["schema"]=="pianino-dettato-long-evaluation-v1"
            and evaluation["model_lock_sha256"]==LOCK
            and evaluation["original_source_commit"]==SOURCE
            and evaluation["partition_replay_complete"] is True,
            "Wrong measured evaluation")
    rows=evaluation["results"]
    lookup={r["case"]:r for r in rows}
    require(len(lookup)==len(rows)==len(corpus)
            and set(lookup)=={c["id"] for c in corpus},"Incomplete fixed acoustic corpus")
    results=[]
    for c in corpus:
        r=lookup[c["id"]]
        require(r["measured"] is True and r["source_sha256"]==c["source_sha256"]
                and r["source_seconds"]==c["seconds"] and r["kind"]=="recorded"
                and c["dataset"]=="musicnet" and len(c["truth"])==r["native_truth"]["reference"],
                "Measured source identity differs")
        wav=work/"corpus"/c["file"]
        require(digest(wav)==c["source_sha256"],"Staged audio changed")
        truth=[(n["pitch"],n["on"]) for n in c["truth"] if not n["drum"]]
        scope=r["program_scope"]
        native=[(n["pitch"],n["on"]) for n in scope["notes"]]
        require(len(native)==sum(scope["native_program_counts"].values()),
                "Incomplete native onset receipt")
        result=analyze(pcm16(wav,c["seconds"]),truth,native)
        require(digest(wav)==c["source_sha256"],"Audio changed during analysis")
        result.update(case=c["id"],source_sha256=c["source_sha256"],
                      original_pitch_f1=r["native_truth"]["onset_f1"],
                      original_strict_gm_f1=r["source_instrument_quality"]["native"]["program_metrics"]["onset_f1"])
        results.append(result)
    require(checked_proof(root,work)==proof and digest(work/"evidence"/"corpus.json")==corpus_sha
            and digest(prior/"long-evaluation.json")==eval_sha,"Evidence changed during acoustic review")
    return dict(schema="pianino-dettato-acoustic-clock-v1",complete=True,
                original_pairs_and_staged_pcm_reverified=True,
                official_archive_equivalence_verified=False,heldout_confirmed=False,
                corpus_sha256=corpus_sha,evaluation_sha256=eval_sha,results=results,
                acceptance_metrics_changed=False,promoted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--root",type=Path,required=True)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--prior",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    report=review(a.root,a.work,a.prior)
    write_json(a.output,report)
    for row in report["results"]:
        import json
        print("M1_ACOUSTIC_CLOCK",json.dumps(row,allow_nan=False,separators=(",",":")),flush=True)


if __name__=="__main__":
    main()
