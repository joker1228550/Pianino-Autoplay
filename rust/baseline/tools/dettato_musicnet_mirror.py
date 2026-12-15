"""Bounded MusicNet test-pair evaluation from a revision-pinned public mirror.

Only WAV and CSV assets are fetched, never executable source or model code
from that mirror. Git blob pins verify mirror bytes, not equivalence with
the authors' full Zenodo archive or independence of model training.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import math
from pathlib import Path
import tempfile
import urllib.parse
import urllib.request

from dettato_corpus import (plan_musicnet, import_musicnet, read_manifest,
                            stage_corpus, require, write_json)
from dettato_eval import LOCK, SOURCE, digest, fetch_file, pinned_files, verify_models, REPLAY_MIN_NOTES
from dettato_musicnet_verified import evaluate_verified, bounded_read
from dettato_recording_summary import counts, metrics, combine, SHA

MIRROR_REVISION = "459f23609ce043ea9c5d53924823cda20123a9b0"
BASE = ("https://raw.githubusercontent.com/brontosaurusJH/HPNN-multipitch-estimation/"
        + MIRROR_REVISION + "/Datasets/musicnet/")
# GitHub Contents API at the exact revision; no recognition scores used.
# Strings, winds, and piano+strings, one 28s target window each.
PAIRS = {
    "2382": ((20814394,"80c46cb220cbc8015873e1551a4eb46e4d84a318"),
             (104899,"5e6329da1d8be0c37825e99f6107af4e95d76058")),
    "2416": ((24542266,"ae4de6afa8d9dbf5c1ac95a5d9c385dcf65d0621"),
             (57813,"4f63a181aa6e48fb3bc4454cc88a56ca495939c7")),
    "2628": ((21994042,"17eae57ff7929b2e79e80f308a08aa867163c0b9"),
             (73570,"56608f9eae0b0623e5cc601d36edaf4dc507f855")),
}
TARGET_SECONDS = 28
TOTAL_MAX = 80*1024**2
CHUNK = 1024**2


def allowed_url(url):
    p = urllib.parse.urlsplit(url)
    return (p.scheme=="https" and p.netloc=="raw.githubusercontent.com"
            and url.startswith(BASE) and not p.query and not p.fragment)


class PinnedRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        require(newurl==req.full_url and allowed_url(newurl),"Unexpected MusicNet redirect")
        return super().redirect_request(req,fp,code,msg,headers,newurl)


def member_specs():
    rows = [(track,folder,f"{track}.{ext}",size,oid)
            for track,pair in sorted(PAIRS.items())
            for (folder,ext),(size,oid) in zip((("test_data","wav"),("test_labels","csv")),pair)]
    require(1<=len(PAIRS)<=3 and sum(r[3] for r in rows)<=TOTAL_MAX,"MusicNet transfer budget exceeded")
    return rows


def hashes(path,size):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size==size,
            "Pinned member size differs")
    git=hashlib.sha1(b"blob "+str(size).encode("ascii")+b"\0")
    sha=hashlib.sha256()
    count=0
    with path.open("rb") as stream:
        while True:
            data=stream.read(CHUNK)
            if not data:
                break
            count+=len(data)
            require(count<=size,"Member changed during verification")
            git.update(data); sha.update(data)
    require(count==size,"Truncated pinned member")
    return git.hexdigest(),sha.hexdigest()


def verify_member(root,spec):
    track,folder,name,size,oid=spec
    path=root/folder/name
    require(not path.parent.is_symlink(),"Unexpected source directory")
    git,sha=hashes(path,size)
    require(git==oid,"Pinned MusicNet Git blob differs")
    return dict(track=track,file=folder+"/"+name,bytes=size,git_oid=git,sha256=sha)


def download_member(root,spec):
    track,folder,name,size,oid=spec
    path=root/folder/name
    url=BASE+folder+"/"+name
    require(allowed_url(url),"Invalid mirror URL")
    opener=urllib.request.build_opener(PinnedRedirect)
    request=urllib.request.Request(url,headers={"User-Agent":"Pianino-Diagnostic/1","Accept-Encoding":"identity"})
    with opener.open(request,timeout=60) as response,path.open("xb") as stream:
        require(response.geturl()==url,"Unexpected MusicNet response URL")
        length=response.headers.get("Content-Length")
        require(length is None or length.isdecimal() and int(length)==size,"Wrong transfer length")
        count=0
        while True:
            data=response.read(min(CHUNK,size-count+1))
            if not data:
                break
            count+=len(data)
            require(count<=size,"MusicNet member exceeds pinned size")
            stream.write(data)
        require(count==size,"Incomplete MusicNet transfer")
    return verify_member(root,spec)


def verify_mirror(root):
    require(root.is_dir() and not root.is_symlink(),"Missing pinned source root")
    return [verify_member(root,spec) for spec in member_specs()]


def stage(root,work):
    require(not root.exists() and not root.is_symlink() and not work.exists() and not work.is_symlink(),
            "Use new source and work directories")
    require(root.resolve()!=work.resolve() and root.resolve() not in work.resolve().parents
            and work.resolve() not in root.resolve().parents,"Use separate sibling source and work directories")
    specs=member_specs()
    root.mkdir()
    (root/"test_data").mkdir(); (root/"test_labels").mkdir()
    # Independent downloads only; do not run competing inference processes.
    with ThreadPoolExecutor(max_workers=3) as pool:
        members=list(pool.map(lambda spec:download_member(root,spec),specs))
    require(members==verify_mirror(root),"Mirror changed after acquisition")
    plans=[]
    prepared=[]
    with tempfile.TemporaryDirectory(prefix="pianino-musicnet-") as temp:
        temp=Path(temp)
        for track in sorted(PAIRS):
            plan_dir=temp/("plan-"+track)
            plan_musicnet(root,plan_dir,track,TARGET_SECONDS,1)
            plan,_=bounded_read(plan_dir/"musicnet-plan.json")
            require(len(plan["windows"])==1,"No clean polyphonic window for pinned track "+track)
            window=plan["windows"][0]
            imported=temp/("import-"+track)
            import_musicnet(root,imported,track,window["first_frame"],window["last_frame"])
            rows=read_manifest(imported/"corpus.json",True)
            require(len(rows)==1,"Unexpected imported excerpt count")
            # Don't let the original importer's Zenodo source description
            # imply that these bytes were fetched from the authors' archive.
            rows[0][2]["provenance"] = ("MusicNet test mirror "+MIRROR_REVISION+
                "; track "+track+"; original archive equivalence not verified")
            prepared.extend(rows)
            receipt,_=bounded_read(imported/"musicnet-receipt.json")
            plans.append(dict(track=track,plan=plan,import_receipt=receipt))
        work.mkdir(); (work/"evidence").mkdir()
        stage_corpus(work,prepared,True)
    proof=evaluate_verified(root,work)
    require(members==verify_mirror(root),"Pinned pairs changed during staging")
    evidence=work/"evidence"
    write_json(evidence/"musicnet-mirror-proof.json",dict(
        schema="pianino-dettato-musicnet-mirror-v1",mirror_revision=MIRROR_REVISION,
        source_base=BASE,official_dataset="https://zenodo.org/records/5120004",
        members=members,plans=plans,source_proof=proof,
        selection="fixed-tracks-first-annotation-only-window-target-28s",
        compared_recognition_scores=False,official_archive_equivalence_verified=False,
        heldout_confirmed=False,real_recordings_accepted=False,release_accepted=False))
    print("M1_DETTATO_MUSICNET_MIRROR_STAGED",len(prepared),proof["corpus_json_sha256"],flush=True)


def checked_proof(root,work):
    proof,_=bounded_read(work/"evidence"/"musicnet-mirror-proof.json")
    require(proof["schema"]=="pianino-dettato-musicnet-mirror-v1"
            and proof["mirror_revision"]==MIRROR_REVISION
            and proof["members"]==verify_mirror(root),"MusicNet mirror proof changed")
    source=evaluate_verified(root,work)
    require(source==proof["source_proof"],"MusicNet staged corpus differs from preflight")
    return proof


def models(root,work):
    checked_proof(root,work)
    folder=work/"models"
    folder.mkdir()
    for name,revision,filename,size,checksum in pinned_files():
        target=folder/name/filename
        target.parent.mkdir(exist_ok=True)
        fetch_file(f"https://huggingface.co/kobimusic/{name}/resolve/{revision}/{filename}",
                   target,size,checksum)
    rows=verify_models(folder)
    write_json(work/"evidence"/"weights.json",dict(verified=True,lock_sha256=LOCK,files=rows,
                 total_bytes=sum(r["bytes"] for r in rows),acquired="pinned-official-assets"))


def aggregate_replay(corpus,evaluation):
    """One excerpt per recording: report a policy only on the full fixed cohort."""
    require(evaluation["schema"]=="pianino-dettato-long-evaluation-v1"
            and evaluation["model_lock_sha256"]==LOCK and evaluation["original_source_commit"]==SOURCE,
            "Wrong evaluation identity")
    rows=evaluation["results"]
    require(isinstance(corpus,list) and 1<=len(corpus)<=3 and len(rows)==len(corpus),
            "Incomplete replay corpus")
    lookup={r["case"]:r for r in rows}
    require(len(lookup)==len(rows) and set(lookup)=={c["id"] for c in corpus}
            and len({c["id"].split("-")[1] for c in corpus})==len(corpus),"Wrong replay cohort")
    require(evaluation["partition_replay_requested"] is True,"Replay was not requested")
    if any(r["measured"] is not True for r in rows):
        return dict(complete=False,missing_cases=sorted(r["case"] for r in rows if r["measured"] is not True),
                    policies=[],promoted=False,release_accepted=False)
    require(evaluation["partition_replay_complete"] is True,"Missing complete replay evidence")
    policy_rows={minimum:[] for minimum in REPLAY_MIN_NOTES}
    for case in corpus:
        r=lookup[case["id"]]
        require(r["source_sha256"]==case["source_sha256"] and r["source_seconds"]==case["seconds"]
                and r["kind"]==case["kind"] and case["dataset"]=="musicnet","Replay source differs")
        truth=len(case["truth"])
        base=r["source_instrument_quality"]["native"]["program_metrics"]
        original=r["reference_truth"]["predicted"]
        variants=r["partition_replay"]
        require(variants["schema"]=="pianino-dettato-partition-replay-v2" and variants["complete"] is True
                and tuple(v["min_notes"] for v in variants["variants"])==REPLAY_MIN_NOTES,
                "Incomplete or wrong replay policy receipt")
        for v in variants["variants"]:
            minimum=v["min_notes"]
            policy="distinct-evidence-v1" if minimum==30 else "fixed-minimum"
            require(v["policy"]==policy and v["shared_neural_predictions"] is True
                    and v["production_default_changed"] is False,"Wrong replay policy")
            for score in (v["source_pitch"],v["source_program"]):
                counts(score,truth)
                require(score["predicted"]==v["notes"] and score["velocity_mae"] is None,
                        "Replay source counts or velocity differ")
            counts(v["upstream_program"],original)
            require(v["upstream_program"]["predicted"]==v["notes"],"Replay upstream counts differ")
            q=v["quality"]
            require(type(q["identity_exact"]) is bool and type(q["accepted"]) is bool,"Wrong replay quality state")
            if q["identity_exact"]:
                require(v["notes"]==base["predicted"] and q["annotation"]["drum_events_exact"] is True,
                        "Replay identity receipt contradicts counts")
            h=v["midi_sha256"]
            require((v["notes"]==0 and h is None) or
                    (v["notes"]>0 and isinstance(h,str) and SHA.fullmatch(h)),"Invalid replay MIDI hash")
            policy_rows[minimum].append(dict(case=case["id"],base=counts(base,truth),
                source=counts(v["source_program"],truth),pitch=counts(v["source_pitch"],truth),
                upstream=counts(v["upstream_program"],original),identity=q["identity_exact"],
                unchanged=h==r["midi_sha256"],gate=q["accepted"]))
    policies=[]
    for minimum,items in policy_rows.items():
        def report(key):
            rows=[metrics(i[key]) for i in items]
            return dict(micro=metrics(combine([i[key] for i in items])),
                        recording_macro_f1=math.fsum(r["onset_f1"] for r in rows)/len(rows))
        policies.append(dict(min_notes=minimum,policy="distinct-evidence-v1" if minimum==30 else "fixed-minimum",
            baseline_program=report("base"),source_program=report("source"),source_pitch=report("pitch"),
            upstream_program=report("upstream"),
            musical_identity_all=all(i["identity"] for i in items),
            unchanged_recordings=sum(i["unchanged"] for i in items),
            existing_candidate_gate_all=all(i["gate"] for i in items),
            per_recording=[dict(case=i["case"],baseline_program=metrics(i["base"]),
                source_program=metrics(i["source"]),source_pitch=metrics(i["pitch"]),
                upstream_program=metrics(i["upstream"]),musical_identity=i["identity"],
                midi_unchanged=i["unchanged"],existing_candidate_gate=i["gate"]) for i in items]))
    return dict(complete=True,recordings=len(corpus),policies=policies,
                threshold_selected=False,promoted=False,release_accepted=False)


def finalize(root,work):
    proof=checked_proof(root,work)
    result=evaluate_verified(root,work,True)
    corpus,_=bounded_read(work/"evidence"/"corpus.json")
    evaluation,checksum=bounded_read(work/"evidence"/"long-evaluation.json")
    require(checksum==result["evaluation_json_sha256"],"Evaluation changed between summaries")
    replay=aggregate_replay(corpus,evaluation)
    require(digest(work/"evidence"/"long-evaluation.json")==checksum,"Replay evaluation changed")
    out=dict(schema="pianino-dettato-musicnet-mirror-report-v1",
             complete=result["complete"] and replay["complete"],source_mirror=proof,
             baseline=result,replay=replay,official_archive_equivalence_verified=False,
             heldout_confirmed=False,real_recordings_accepted=False,release_accepted=False)
    write_json(work/"evidence"/"musicnet-mirror-report.json",out)
    print("M1_DETTATO_MUSICNET_MIRROR_REPORT",out["complete"],"diagnostic only",flush=True)
    return out


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("action",choices=("stage","models","finalize"))
    p.add_argument("--root",type=Path,required=True)
    p.add_argument("--work",type=Path,required=True)
    a=p.parse_args()
    if a.action=="stage":
        stage(a.root,a.work)
    elif a.action=="models":
        models(a.root,a.work)
    elif not finalize(a.root,a.work)["complete"]:
        raise SystemExit(2)


if __name__=="__main__":
    main()
