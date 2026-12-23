#!/usr/bin/env python3
"""Separate lossless owner archive measurement; ordinary gate unchanged."""
import argparse
from pathlib import Path
import json
import re
import dettato_eval as ev
import dettato_musicnet_expanded as expanded
from dettato_fixed_lineage import identity
from dettato_musicnet_verified import bounded_read

require = ev.require


def finalize(root, work, full):
    _, cases = expanded.check_stage(root, work, full)
    evidence = work / "evidence"
    ordinary, _ = bounded_read(evidence / "fixed-lineage.json")
    require(ordinary["complete"] is True and ordinary["exact_baseline_reproduced"] is True
            and not ordinary["promoted"] and len(ordinary["rows"]) == len(cases) == 3,
            "Ordinary source-bound measurement must finish first")
    rows = []
    for case, previous in zip(cases, ordinary["rows"]):
        name = case["id"]
        require(previous["id"] == name, "Wrong ordinary case")
        trace = evidence / (name + ".long.stderr.txt")
        require(trace.is_file() and not trace.is_symlink() and trace.stat().st_size <= 32*1024*1024,
                "Invalid bounded native trace")
        raw = [json.loads(line) for line in trace.read_text(encoding="utf-8").splitlines()
               if line.startswith('{"lossless_lineage":')]
        require(len(raw) == 1, "Missing archive receipt")
        line = raw[0]
        require(set(line) == {"lossless_lineage","status","reason","notes","changed_notes","baseline_hex","candidate_hex"}
                and line["lossless_lineage"] == "fixed-owner-archive-v1"
                and line["status"] in ("candidate","refused")
                and type(line["notes"]) is int and 0 <= line["notes"] <= 65536
                and type(line["changed_notes"]) is int and 0 <= line["changed_notes"] <= line["notes"],
                "Malformed archive receipt")
        for key in ("baseline_hex","candidate_hex"):
            data = line[key]
            require(isinstance(data,str) and len(data)<=1024*1024 and len(data)%2==0
                    and re.fullmatch(r"[0-9a-f]*",data),"Malformed archive bytes")
        row = dict(id=name,status=line["status"],reason=line["reason"],changed=line["changed_notes"],
                   ordinary_status=previous["status"],ordinary_reason=previous["reason"],
                   ordinary_strict=previous["strict"],identity_exact=False,archive_strict=False)
        if line["status"]=="refused":
            require(isinstance(line["reason"],str) and re.fullmatch(r"[a-z-]{1,80}",line["reason"])
                    and line["notes"]==line["changed_notes"]==0 and not line["baseline_hex"] and not line["candidate_hex"],
                    "Refused archive must contain no output")
        else:
            require(line["reason"] is None and line["notes"]>0 and line["baseline_hex"] and line["candidate_hex"],
                    "Missing actual archive bytes")
            decoded = []
            for arm in ("baseline","candidate"):
                data = bytes.fromhex(line[arm+"_hex"])
                path = evidence / (name+".lossless-"+arm+".mid")
                with path.open("xb") as out:
                    out.write(data)
                decoded.append(ev.inspect_native_smf(data,case["seconds"],allow_repeated_programs=True)["notes"])
                row[arm+"_sha256"] = ev.digest(path)
            old, new = decoded
            require(len(old)==len(new)==line["notes"] and identity(old)==identity(new),
                    "Lossless relabeling changed musical intervals")
            reference,_ = bounded_read(evidence/(name+".reference.json"))
            require(reference["input_sha256"]==case["source_sha256"] and reference["source_commit"]==ev.SOURCE,
                    "Wrong source reference")
            quality = ev.partition_probe_quality(old,new,case["truth"],reference["notes"],
                                                case.get("velocity_truth")!="not-annotated")
            pitch = ev.compare(reference["notes"],new)
            program = ev.compare(reference["notes"],new,True)
            row.update(identity_exact=True,quality=quality,parity_pitch=pitch,parity_program=program,
                       archive_strict=pitch["onset_f1"]>=.95 and pitch["offset_f1"]>=.90
                       and program["onset_f1"]>=.90 and quality["accepted"])
        rows.append(row)
        print("PN_LOSSLESS_OWNER_CASE",json.dumps(row,allow_nan=False),flush=True)
    ev.write_json(evidence/"lossless-owner.json",dict(schema="pianino.lossless-owner.v1",rows=rows,
                  complete=True,ordinary_gate_unchanged=True,diagnostic_only=True,promoted=False,release_accepted=False))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("root","work","full"):
        p.add_argument("--"+name,type=Path,required=True)
    a=p.parse_args()
    finalize(a.root,a.work,a.full)
