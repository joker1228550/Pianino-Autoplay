"""Choose one additional real URMP performance before running inference.

The selection is bounded, pinned and based only on catalogue metadata:
distinct GM instruments, at least one non-string instrument, and a short
PCM mix. No recognition results or best-score search. URMP is not holdout.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import tempfile
import urllib.parse
import urllib.request

from dettato_corpus import URMP_PROGRAMS, require
from dettato_urmp_sample import (MIRROR_BASE, MIRROR_REVISION, MIRROR_PIECE,
    MIX_RE, MIX_MAX, NOTES_MAX, MirrorRedirect, mirror_url, download_mirror_member,
    stage_piece)

API = "https://huggingface.co/api/datasets/Eredis02/URMP/tree/" + MIRROR_REVISION
MAX_METADATA = 2*1024**2
MAX_DIRECTORY_QUERIES = 16
STRINGS = {"vn","va","vc","db"}
PCM_MIN = 16*48000*3+44
PCM_MAX = 65*48000*3+1024**2


def catalogue(piece=""):
    require(not piece or MIX_RE.fullmatch("AuMix_"+piece+".wav") is not None, "Invalid catalogue directory")
    url = API + ("/"+urllib.parse.quote(piece,safe="") if piece else "")
    url += "?recursive=false&expand=false"
    opener = urllib.request.build_opener(MirrorRedirect)
    request = urllib.request.Request(url,headers={"User-Agent":"Pianino-Diagnostic/1"})
    with opener.open(request,timeout=30) as response:
        require(mirror_url(response.geturl()),"Unexpected catalogue URL")
        require("rel=\"next\"" not in response.headers.get("Link",""),"Paged catalogue not supported")
        raw = response.read(MAX_METADATA+1)
    require(0<len(raw)<=MAX_METADATA,"Catalogue exceeds metadata budget")
    rows = json.loads(raw)
    require(isinstance(rows,list) and 0<len(rows)<=1000,"Invalid catalogue list")
    require(all(isinstance(r,dict) and isinstance(r.get("path"),str) for r in rows),
            "Invalid catalogue entry")
    require(len({r["path"] for r in rows})==len(rows),"Duplicate catalogue path")
    return rows


def candidates(rows):
    result = []
    for row in rows:
        piece = row["path"]
        if row.get("type")!="directory" or piece==MIRROR_PIECE or not MIX_RE.fullmatch("AuMix_"+piece+".wav"):
            continue
        codes = piece.split("_")[2:]
        if (all(c in URMP_PROGRAMS for c in codes) and len(set(codes))==len(codes)
                and len({URMP_PROGRAMS[c] for c in codes})==len(codes)
                and any(c not in STRINGS for c in codes)):
            result.append(piece)
    # Prefer three or more distinct timbres; then mixed strings/winds.
    # Stable lexical tie break, independent of musical/model output.
    return sorted(set(result),key=lambda p: (len(p.split("_")[2:])<3,
                  not any(c in STRINGS for c in p.split("_")[2:]),p))


def members_for(piece, rows):
    number,title,*codes = piece.split("_")
    names = ["AuMix_"+piece+".wav"]+[f"Notes_{i}_{c}_{number}_{title}.txt"
                                     for i,c in enumerate(codes,1)]
    lookup = {r["path"]:r for r in rows if r.get("type")=="file"}
    selected = []
    for i,name in enumerate(names):
        row = lookup.get(piece+"/"+name)
        if row is None:
            return None
        size = row.get("size")
        if type(size) is not int or not 0<size<=(PCM_MAX if i==0 else NOTES_MAX):
            return None
        lfs = row.get("lfs")
        if i==0:
            if size<=PCM_MIN or not isinstance(lfs,dict) or lfs.get("size")!=size:
                return None
            sha = lfs.get("oid")
            if not isinstance(sha,str) or not re.fullmatch(r"[0-9a-f]{64}",sha):
                return None
            selected.append(dict(file=name,size=size,sha256=sha,git_oid=None))
        else:
            oid = row.get("oid")
            if lfs is not None or not isinstance(oid,str) or not re.fullmatch(r"[0-9a-f]{40}",oid):
                return None
            selected.append(dict(file=name,size=size,sha256=None,git_oid=oid))
    return selected


def select_piece(listing):
    for piece in candidates(listing(""))[:MAX_DIRECTORY_QUERIES]:
        members = members_for(piece,listing(piece))
        if members is not None:
            return piece,members
    raise ValueError("No eligible diverse short URMP pair in bounded pinned catalogue")


def git_blob_hash(path):
    data = path.read_bytes()
    require(len(data)<=NOTES_MAX,"Annotation exceeds budget")
    return hashlib.sha1(b"blob "+str(len(data)).encode("ascii")+b"\0"+data).hexdigest()


def stage_diverse(work):
    require(not work.exists() and not work.is_symlink(),"Use a new isolated work directory")
    piece, expected = select_piece(catalogue)
    with tempfile.TemporaryDirectory(prefix="pianino-urmp-diverse-") as temp:
        root = Path(temp)
        folder = root/piece
        folder.mkdir()
        receipts = []
        for row in expected:
            target = folder/row["file"]
            received = download_mirror_member(target,row["size"],row["sha256"],piece=piece)
            require(received["bytes"]==row["size"],"Catalogue/member size differs")
            if row["git_oid"] is not None:
                require(git_blob_hash(target)==row["git_oid"],"Pinned annotation Git object differs")
            receipts.append(dict(**received, catalogue_git_oid=row["git_oid"],
                                 pinned_git_object_verified=row["git_oid"] is not None))
        proof = dict(source_kind="third-party-pinned-mirror",mirror_revision=MIRROR_REVISION,
                     members=receipts,archive_sha256=None,archive_bytes=None,
                     original_dataset_archive_equivalence_verified=False,
                     selection="metadata-only-nonstring-short-distinct-GM",
                     maximum_catalogue_directory_queries=MAX_DIRECTORY_QUERIES,
                     compared_recognition_scores=False)
        stage_piece(work,root,folder,proof,MIRROR_BASE)
    print("M1_DETTATO_URMP_DIVERSE_STAGED",piece,proof["corpus_sha256"],flush=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--work",type=Path,required=True)
    a=p.parse_args()
    stage_diverse(a.work)


if __name__=="__main__":
    main()
