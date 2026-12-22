#!/usr/bin/env python3
"""Independent T24 readback: exact package, UIA, chained journal and counters.

This module never executes a Windows binary. The 600-second A/B and
21,000-second gate are explicitly separate. Neither accepts physical T24.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import statistics
import struct

from accessibility_receipt import require
from diagnostic_disk import records
from diagnostic_resource_receipt import verify_resources, PAYLOAD, HEADER, RECORD, LIMIT
from portable_soak_receipt import verify as verify_soak, read_file

SCHEMA = "pianino.t24.manual-journal-readback.v1"
ROUTES = (1 << 23) | (1 << 33)
JOURNAL_NAME = re.compile(r"session-[0-9a-f]{32}-[0-9a-f]{8}-[0-9a-f]{2}")
CONTINUATION = 116
RAW_LIMIT = 4 * 1024 * 1024
JOURNAL_RECORD = 96
PERIOD = 5000


def hash_bytes(data):
    return hashlib.sha256(data).digest()


def digest(data):
    return hash_bytes(data).hex()


def journal_chain(parts, commit):
    require(1 <= len(parts) <= 8, "T24 segment bound")
    head = parts[0][:73]
    require(len(head) == 73 and head[:8] == b"PNDIAG02"
            and head[8:28].hex() == commit and hash_bytes(head[:41]) == head[41:],
            "T24 exact journal build or header")
    identity = hash_bytes(head)
    chain = identity
    sequence = 0
    out = bytearray(head)
    for index, part in enumerate(parts):
        require(0 < len(part) <= RAW_LIMIT, "T24 raw segment size")
        if index == 0:
            body = part[73:]
        else:
            prefix = (b"PNDIAGC2" + identity + chain
                      + struct.pack("<IQ", index, sequence))
            wanted = prefix + hash_bytes(prefix)
            require(len(wanted) == CONTINUATION and part.startswith(wanted),
                    "T24 discontinuous, reordered or changed journal segment")
            chain = hash_bytes(wanted)
            body = part[CONTINUATION:]
        require(len(body) > 0 and len(body) % JOURNAL_RECORD == 0,
                "T24 torn or empty segment")
        for at in range(0, len(body), JOURNAL_RECORD):
            row = body[at:at+JOURNAL_RECORD]
            sequence += 1
            require(struct.unpack_from("<Q", row)[0] == sequence
                    and hash_bytes(row[:64]) == row[64:],
                    "T24 record sequence or checksum")
            chain = hash_bytes(chain + row)
        out.extend(body)
    result = bytes(out)
    events, tail = records(result)
    require(not tail and len(events) == sequence, "T24 record readback")
    return result


def verify_trace(journal, resource, cycles, seconds):
    # All per-record domains, typed routes, hashes and sequence were already
    # validated by the independent chain reader. Recheck workload semantics.
    rows = [journal[i:i+96] for i in range(73,len(journal),96)]
    require(rows and rows[0][16] == 1 and rows[-1][16] == 3
            and not any(r[16] in (4,5,6) for r in rows),
            "T24 unclean exit, lost journal events or startup failure")
    boundaries = [(i,r) for i,r in enumerate(rows) if r[16] in (7,8,9)]
    require([r[16] for _,r in boundaries] == [8,7,9],
            "T24 one explicit manual session and one unverified finding")
    (first, start), (marked, mark), (last, stop) = boundaries
    require(all(int.from_bytes(r[46:62],"little") == ROUTES for _,r in boundaries)
            and mark[62:64] == bytes((4,0)) and first < marked < last,
            "T24 route binding or false physical verdict")
    start_ms, stop_ms = (struct.unpack_from("<Q", r, 38)[0] for r in (start,stop))
    require(stop_ms - start_ms >= seconds*1000-1, "T24 manual recording ended early")
    phases = []
    for row in rows[first:last+1]:
        value = row[17]
        if value in (2,3,4) and (not phases or value != phases[-1]):
            phases.append(value)
    require(phases == [2,3,2,4]*len(cycles),
            "T24 actual journal transport cycles differ from owned workload")
    _, count = verify_resources(resource, journal)
    samples = [PAYLOAD.unpack_from(resource,i) for i in range(HEADER,len(resource),RECORD)]
    times = [s[2] for s in samples]
    require(count == len(samples) and count >= seconds//6+2
            and times[-1]-times[0] >= seconds*1000-1
            and all(0 <= b-a <= 15000 for a,b in zip(times,times[1:])),
            "T24 periodic counters have missing or discontinuous coverage")
    require(samples[0][5] <= cycles[0]["cpu_100ns"] <= cycles[-1]["cpu_100ns"] <= samples[-1][5],
            "T24 internal CPU clock differs from retained process handle")
    return dict(records=len(rows), resource_samples=count,
                manual_seconds=(stop_ms-start_ms)/1000,
                resource_seconds=(times[-1]-times[0])/1000,
                max_resource_gap_ms=max(b-a for a,b in zip(times,times[1:])),
                actual_transport_cycles=len(cycles),
                internal_cpu_seconds=(samples[-1][5]-samples[0][5])/10_000_000,
                peak_private_bytes=max(s[6] for s in samples),
                peak_working_set_bytes=max(s[7] for s in samples),
                peak_handles=max(s[8] for s in samples),
                journal_sha256=digest(journal), resource_sha256=digest(resource))


def verify_ui(folder, session, pid, owner, begin):
    require(session["pid"] == pid and session["owner"] == owner
            and type(session["panel"]) is int and session["panel"] not in (0,owner)
            and session["client_exit"] == 0,
            "T24 actual UIA owner")
    before, after = session["status_before"], session["status_after"]
    require(("Ручная запись не идёт" if begin else "Ручная запись идёт") in before
            and ("Ручная запись идёт" if begin else "Ручная запись не идёт") in after,
            "T24 actual UIA journal state")
    transcript = read_file(folder/"accessibility-client-transcript.jsonl",2*1024*1024)
    require(len(transcript) == session["transcript"]["bytes"]
            and digest(transcript) == session["transcript"]["sha256"],
            "T24 actual UIA transcript bytes")
    rows = transcript.splitlines(keepends=True)
    require(json.loads(rows[0])["ready"] is True, "T24 UIA bootstrap")
    actions = [("owner_bind","bind",None),("controls","invoke","studio.controls"),
               ("find","invoke","controls.find"),("query","set-value","controls.find"),
               ("open","invoke","controls.open-diagnostics"),("panel_bind","bind-native-settings",None)]
    actions += ([("routes","set-value","120"),("start","invoke","118")] if begin
                else [("physical_unverified","invoke","124"),("stop","invoke","119")])
    actions += [("close","invoke","114"),("return_bind","bind",None),
                ("leave_controls","invoke","controls.cancel"),("client_quit","quit",None)]
    commands = session["commands"]
    require(len(commands)==len(actions) and len(rows)==len(actions)+1,
            "T24 actual UIA action count")
    for n, (cmd,line,expected) in enumerate(zip(commands,rows[1:],actions),1):
        label, op, ident = expected
        request = cmd["request"]
        require(cmd["ordinal"]==n and cmd["label"]==label and request["op"]==op
                and request.get("id")==ident and cmd["response_bytes"]==len(line)
                and cmd["response_sha256"]==digest(line) and json.loads(line)["ok"] is True,
                "T24 UIA action or response changed")
        if op in ("bind","bind-native-settings"):
            require(request["pid"]==pid and request["hwnd"]==
                    (session["panel"] if op=="bind-native-settings" else owner),
                    "T24 UIA bind lost actual HWND/PID")
        if label=="query":
            require(request["text"]=="диагностика отчёт","T24 search query")
        if label=="routes":
            require(request["text"]=="T24,T34","T24 route selection")
    return digest(transcript)


def input_pin(archive, pin_file, commit, run_id, attempt):
    pin = json.loads(read_file(pin_file,4096))
    require(set(pin)=={"schema","source_commit","run_id","run_attempt","bytes","sha256"}
            and pin["schema"]=="pianino.t24.portable-input.v1"
            and pin["source_commit"]==commit and re.fullmatch("[0-9a-f]{40}",commit)
            and pin["run_id"]==run_id and pin["run_attempt"]==attempt
            and type(pin["bytes"]) is int and 0<pin["bytes"]<=256*1024*1024
            and re.fullmatch("[0-9a-f]{64}",pin["sha256"]),
            "T24 exact successful M0 artifact identity")
    raw = read_file(archive,256*1024*1024)
    require(len(raw)==pin["bytes"] and digest(raw)==pin["sha256"],
            "T24 Portable bytes differ from same-run M0 input")
    return pin


def continuous(report, seconds):
    rows=report["samples"]
    starts=[r["elapsed_ms"]-r["action_ms"] for r in rows]
    require(seconds//5-2<=len(rows)<=seconds//5+2 and 0<=starts[0]<=1000
            and all(0<b-a<=15000 for a,b in zip(starts,starts[1:]))
            and all(a["elapsed_ms"]<=b["elapsed_ms"]-b["action_ms"] for a,b in zip(rows,rows[1:]))
            and rows[-1]["elapsed_ms"]<=report["elapsed_ms"]<=seconds*1000+15000,
            "T24 continuous workload coverage")


def verify_retained_journal(evidence,report,commit,seconds):
    continuous(report,seconds)
    m=report["manual_journal"]
    require(m["schema"]=="pianino.t24.manual-journal.v1" and m["physical_acceptance"] is False
            and set(m["actions"])=={"begin","end"},"T24 explicit manual route")
    paths=sorted((evidence/"runtime").iterdir())
    require(2<=len(paths)<=9 and [p.name for p in paths]==[r["file"] for r in m["files"]],
            "T24 exact retained raw inventory")
    blobs={}
    for p,row in zip(paths,m["files"]):
        require(set(row)=={"file","bytes","sha256"} and p.suffix in (".pndiag",".pnresource"),
                "T24 unexpected retained file")
        raw=read_file(p,RAW_LIMIT)
        require(row["bytes"]==len(raw) and row["sha256"]==digest(raw),
                "T24 changed retained file")
        blobs[p.name]=raw
    primary=[n for n in blobs if n.endswith(".pndiag") and JOURNAL_NAME.fullmatch(n[:-7])]
    require(len(primary)==1,"T24 exactly one actual process journal")
    stem=primary[0][:-7]
    require(int(stem.split("-")[2],16)==report["pid"],"T24 filename process identity")
    resource_name=stem+".pnresource"
    require(resource_name in blobs,"T24 actual native counter sidecar")
    resource=blobs.pop(resource_name)
    parts=[blobs.pop(primary[0])]
    for n in range(1,8):
        name=f"{stem}-s{n:02x}.pndiag"
        if name not in blobs:
            break
        parts.append(blobs.pop(name))
    require(not blobs,"T24 foreign, missing or reordered segments")
    raw=journal_chain(parts,commit)
    trace=verify_trace(raw,resource,report["samples"],seconds)
    trace["segments"]=len(parts)
    trace["ui_transcripts"]={
        tag:verify_ui(evidence/("journal-uia-"+tag),m["actions"][tag],
                      report["pid"],report["hwnd"],tag=="begin")
        for tag in ("begin","end")}
    return trace


def verify(archive,pin,evidence,seconds,baseline=None):
    result=verify_soak(archive,evidence,source_commit=pin["source_commit"],
                       portable_sha256=pin["sha256"],candidate_seconds=seconds)
    report=json.loads(read_file(evidence/"result.json",8*1024*1024))
    trace=verify_retained_journal(evidence,report,pin["source_commit"],seconds)
    result.update(schema=SCHEMA,manual_recording_verified=True,trace=trace,
                  hosted_long_journal_verified=seconds==21000,
                  full_T24_accepted=False,physical_accepted=False,release_accepted=False)
    if baseline is not None:
        require(seconds==600,"T24 baseline comparison belongs to separate 600-second preflight")
        before=verify_soak(archive,baseline,source_commit=pin["source_commit"],
                           portable_sha256=pin["sha256"],candidate_seconds=seconds)
        old=json.loads(read_file(baseline/"result.json",8*1024*1024))
        continuous(old,seconds)
        require("manual_journal" not in old and not (baseline/"runtime").exists(),
                "T24 journal-off baseline recorded unexpectedly")
        def measure(r):
            return dict(cpu_seconds=r["resources"]["measured_process_cpu_seconds"],
                        peak_private=max(s["private_bytes"] for s in r["samples"]),
                        median_action_ms=statistics.median(s["action_ms"] for s in r["samples"]))
        result["paired_600s_observation"]={"off":measure(old),"on":measure(report),
            "same_archive":True,"one_pair_only":True,"production_performance_accepted":False,
            "baseline_report_sha256":before["report_sha256"]}
    return result


def self_test():
    # Construct synthetic bytes only for parser negative controls. They
    # cannot satisfy actual native evidence (commit, package, UIA and owner).
    commit="ab"*20
    head=b"PNDIAG02"+bytes.fromhex(commit)+bytes((3,18,7,1,1))+bytes(8)
    head+=hash_bytes(head)
    events=[(1,0,0,0),(8,0,ROUTES,0),(2,2,ROUTES,0),(2,3,ROUTES,0),
            (2,2,ROUTES,0),(2,4,ROUTES,0),(7,4,ROUTES,4),(9,4,ROUTES,0),(3,4,0,0)]
    rows=[]
    for n,(kind,phase,mask,finding) in enumerate(events,1):
        data=(struct.pack("<QQBBB",n,0,kind,phase,0)+bytes(19)
              +struct.pack("<Q",(n-1)*5000)+mask.to_bytes(16,"little")+bytes((finding,0)))
        require(len(data)==64,"fixture record")
        rows.append(data+hash_bytes(data))
    first=head+b"".join(rows[:4])
    chain=hash_bytes(head)
    for r in rows[:4]:chain=hash_bytes(chain+r)
    prefix=b"PNDIAGC2"+hash_bytes(head)+chain+struct.pack("<IQ",1,4)
    second=prefix+hash_bytes(prefix)+b"".join(rows[4:])
    require(journal_chain([first,second],commit)==head+b"".join(rows),"T24 exact positive chain")
    for bad in ([first,second[:-1]],[first,second[:44]+b"X"+second[45:]],
                [first,second,second],[second,first]):
        try:journal_chain(bad,commit)
        except (ValueError,AssertionError):pass
        else:raise ValueError("T24 invalid chain accepted")
    print("T24_JOURNAL_READER_CONTROLS_PASS",5)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--self-test",action="store_true")
    p.add_argument("--input-only",action="store_true")
    p.add_argument("--archive",type=Path)
    p.add_argument("--pin",type=Path)
    p.add_argument("--commit")
    p.add_argument("--run-id",type=int)
    p.add_argument("--run-attempt",type=int)
    p.add_argument("--evidence",type=Path)
    p.add_argument("--baseline",type=Path)
    p.add_argument("--seconds",type=int,choices=(600,21000))
    p.add_argument("--report",type=Path)
    a=p.parse_args()
    if a.self_test:
        self_test()
        return
    require(all(x is not None for x in (a.archive,a.pin,a.commit,a.run_id,a.run_attempt)),
            "T24 missing exact package identity")
    pin=input_pin(a.archive,a.pin,a.commit,a.run_id,a.run_attempt)
    if a.input_only:
        print(pin["sha256"],flush=True)
        return
    require(all(x is not None for x in (a.evidence,a.seconds,a.report)),
            "T24 missing evidence arguments")
    result=verify(a.archive,pin,a.evidence,a.seconds,a.baseline)
    with a.report.open("x",encoding="utf-8") as out:
        json.dump(result,out,indent=2,allow_nan=False)
        out.write("\n")
    print("T24_JOURNAL_INDEPENDENT_PASS",json.dumps(result),flush=True)


if __name__=="__main__":
    main()
