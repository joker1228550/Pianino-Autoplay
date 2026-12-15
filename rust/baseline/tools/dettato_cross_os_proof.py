"""Recheck the previous MusicNet proof exactly, across operating systems.

Do not normalize a hash, waive a source mismatch or alter annotations.
Only the producer's corpus JSON uses canonical LF bytes.
"""
import argparse
import json
from pathlib import Path

from dettato_eval import digest
from dettato_musicnet_mirror import checked_proof
from dettato_musicnet_verified import bounded_read
from dettato_recording_summary import require
from dettato_corpus import write_json

PRIOR_COMMIT = "0be664f707d70a8850ac9dd8a5e27d01c58f9b0d"
PRIOR_CORPUS = "64001825123e2c84c56325b23f75c57c0eae6614062948715d089720b61907e7"


def differences(a,b,path="$",limit=16):
    """Bounded field paths only, never an acceptance override."""
    require(type(limit) is int and limit>0,"Invalid proof difference budget")
    out=[]
    def walk(x,y,p):
        if len(out)>=limit:
            return
        if type(x) is not type(y):
            out.append(p)
        elif isinstance(x,dict):
            for k in sorted(set(x)|set(y)):
                if len(out)>=limit:
                    break
                if k not in x or k not in y:
                    out.append(p+"."+k)
                else:
                    walk(x[k],y[k],p+"."+k)
        elif isinstance(x,list):
            if len(x)!=len(y):
                out.append(p+".length")
            for i,(u,v) in enumerate(zip(x,y)):
                if len(out)>=limit:
                    break
                walk(u,v,p+f"[{i}]")
        elif x!=y:
            out.append(p)
    walk(a,b,path)
    return out


def verify(root,work,prior):
    require((prior/"commit.txt").read_text(encoding="utf-8-sig").strip()==PRIOR_COMMIT,
            "Wrong prior measured source commit")
    old,old_sha=bounded_read(prior/"musicnet-mirror-proof.json")
    current=checked_proof(root,work)
    corpus=work/"evidence"/"corpus.json"
    rows,corpus_sha=bounded_read(corpus)
    require(corpus.read_bytes()==(json.dumps(rows,indent=2,ensure_ascii=False,allow_nan=False)+"\n").encode("utf-8"),
            "Staged corpus not in canonical LF form")
    require(old["source_proof"]["corpus_json_sha256"]==PRIOR_CORPUS,
            "Unexpected historical corpus byte identity")
    diff=differences(old,current)
    require(not diff,"Exact source proof differs at "+", ".join(diff))
    require(corpus_sha==PRIOR_CORPUS and digest(corpus)==corpus_sha,
            "Corpus bytes differ from original measured source")
    require(digest(prior/"musicnet-mirror-proof.json")==old_sha,
            "Historical proof changed during verification")
    return dict(schema="pianino-dettato-cross-os-source-proof-v1",
                prior_commit=PRIOR_COMMIT,prior_proof_sha256=old_sha,
                corpus_json_sha256=corpus_sha,all_proof_fields_equal=True,
                original_pairs_and_pcm_reverified=True,source_records=current["source_proof"]["source_recordings"],
                windows=current["source_proof"]["excerpts"],
                heldout_confirmed=False,official_archive_equivalence_verified=False,
                real_recordings_accepted=False,release_accepted=False)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--root",type=Path,required=True)
    p.add_argument("--work",type=Path,required=True)
    p.add_argument("--prior",type=Path,required=True)
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    report=verify(a.root,a.work,a.prior)
    write_json(a.output,report)
    print("M1_MUSICNET_CROSS_OS_PROOF_PASS",json.dumps(report,separators=(",",":")),flush=True)


if __name__=="__main__":
    main()
