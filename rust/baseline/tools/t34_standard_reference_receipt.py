"""Independent standard-control diagnostic reader, no native execution."""
import argparse,json
from pathlib import Path
from hashlib import sha256
from diagnostic_cycle_receipt import require, screen_summary, histogram_delta

def read(path,limit=4_000_000):
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=limit,"missing/bounded receipt")
    return path.read_bytes()
def parse(raw):
    def pairs(p):
        out={}
        for k,v in p:
            require(k not in out,"duplicate JSON field")
            out[k]=v
        return out
    def refuse(v):raise ValueError("nonfinite JSON")
    return json.loads(raw,object_pairs_hook=pairs,parse_constant=refuse)
def sha(raw):return sha256(raw).hexdigest()
def counters(row):
    for k in ("private_bytes","working_set_bytes","handles","gdi","user_objects","cpu_100ns"):
        require(type(row[k]) is int and row[k]>=0,"bad resource counter")
    require(row["private_bytes"]>0 and row["handles"]>0,"missing resource")
    h=row["handle_types"]
    require(h["status"]=="observed" and h["count"]==sum(h["by_type"].values())
            and all(k.isdecimal() and type(v) is int and v>0 for k,v in h["by_type"].items()),"unavailable handle types")
def verify(folder,mode,round_index,commit,expected):
    d=parse(read(folder/"receipt.json"))
    require(d["schema"]=="pianino.t34.standard-reference.v1" and d["commit"]==commit and d["mode"]==mode and d["round"]==round_index and d["exe_sha256"]==expected and d["process_exit"]==0 and d["measurement_complete"] is True and d["diagnostic_only"] is True and all(d[k] is False for k in ("custom_provider","studio_executed","full_T34_accepted","root_cause_proven")),"scope or identity")
    rows=d["rows"];pid=d["pid"];owner=d["owner"]
    require(type(pid) is int and pid>0 and type(owner) is int and owner>0 and len(rows)==50,"fixture identity or count")
    acks=[parse(line) for line in read(folder/"fixture-transcript.jsonl").splitlines()]
    require(acks==[dict(pid=pid,hwnd=owner)]+[dict(cycle=i,reply=1) for i in range(1,51)],"actual modal return transcript differs")
    for i,r in enumerate(rows,1):
        require(r["index"]==i and r["pid"]==pid and r["owner"]==owner and r["reply"]==1 and r["owner_enabled"] is True and r["modal_destroyed"] is True and all(type(r[k]) is int and r[k]>0 for k in ("modal","button")) and len({r["modal"],r["button"],owner})==3,"modal coverage or identity")
        counters(r)
    require(all(a["cpu_100ns"]<=b["cpu_100ns"] for a,b in zip(rows,rows[1:])),"cpu counter decreased")
    trans=d["transitions"];require([(r["cycle"],r["phase"]) for r in trans]==[(0,"baseline"),(25,"before_exit"),(25,"after_exit"),(25,"after_new_client"),(50,"before_final_exit"),(50,"after_final_exit")],"missing phase bounds")
    for r in trans:counters(r)
    require(d["calibration_before"]==d["calibration_after"] and d["calibration_before"]["status"]=="observed" and len(set(d["calibration_before"]["types"].values()))==len(d["calibration_before"]["types"]),"calibration mismatch")
    require(set(d["calibration_before"]["types"])=={"Event","Process","Thread","Mutant","Semaphore","Timer","Section","IoCompletion","Job","File"},"missing calibrated types")
    mapping={str(v):k for k,v in d["calibration_before"]["types"].items()}
    clients=d["clients"]
    require(len(clients)==(2 if mode=="uia-read" else 0),"bad client count")
    client_ids=[]
    for number,e in enumerate(clients,1):
        require(e["client_startup"]["ready"] is True and e["client_exit"]==0 and e["client"]==dict(ready=True,apartment="MTA",api="System.Windows.Automation"),"client lifecycle not observed")
        client_ids.append(e["client_startup"]["pid"])
        p=folder/f"client-{number}"/"accessibility-client-transcript.jsonl"
        raw=read(p);lines=raw.splitlines(keepends=True)
        require(e["transcript"]["sha256"]==sha(raw) and e["transcript"]["bytes"]==len(raw) and parse(lines[0])==e["client"],"client transcript bytes")
        expected=[]
        for cycle in range(1+(number-1)*25,1+number*25):
            hwnd=rows[cycle-1]["modal"]
            expected += [(f"bind-{cycle}",dict(op="bind-native-settings",hwnd=hwnd,pid=pid),dict(pid=pid,class_name="PianinoT34StandardModal",hwnd=hwnd)),
                         (f"inspect-{cycle}",dict(op="inspect",id="1"),dict(pid=pid,id="1",class_name="Button",hwnd=rows[cycle-1]["button"],enabled=True))]
        expected.append(("client_quit",dict(op="quit"),True))
        require(len(e["commands"])==len(expected) and len(lines)==len(expected)+1,"client route count")
        for index,(cmd,(label,req,result),line) in enumerate(zip(e["commands"],expected,lines[1:]),1):
            response=parse(line)
            if req["op"]=="inspect":
                observed=response.get("result",{})
                require(response.get("ok") is True and type(observed.get("patterns")) is list and
                        all(type(x) is int and x>0 for x in observed["patterns"]) and
                        len(set(observed["patterns"]))==len(observed["patterns"]) and
                        set(observed)==set(result)|{"patterns"} and
                        observed["class_name"].casefold()=="button" and
                        all(observed[k]==v for k,v in result.items() if k!="class_name"),"wrong actual native UIA read")
            else:
                require(response==dict(ok=True,result=result),"wrong native UIA lifecycle")
            require(cmd["ordinal"]==index and cmd["label"]==label and cmd["request"]==req and cmd["response_sha256"]==sha(line) and cmd["response_bytes"]==len(line),"wrong native UIA transcript")
    require(len(set(client_ids))==len(client_ids) and pid not in client_ids,"client generations not distinct")
    summary,screen=screen_summary(rows,d["resources"])
    delta=histogram_delta(rows[3],rows[-1])
    return dict(mode=mode,round=round_index,pid=pid,summary=summary,reference_screen_passed=screen,calibration=d["calibration_before"],named_delta={mapping.get(k,"unclassified:"+k):v for k,v in delta.items()},
        client_exit_deltas=[{k:trans[b][k]-trans[a][k] for k in ("handles","gdi","user_objects")} for a,b in ((1,2),(4,5))],diagnostic_only=True,full_T34_accepted=False,root_cause_proven=False)

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder",type=Path);p.add_argument("exe",type=Path);p.add_argument("commit");p.add_argument("out",type=Path)
    a=p.parse_args();expected=sha(read(a.exe))
    rows=[verify(a.folder/f"round-{rnd}-{mode}",mode,rnd,a.commit,expected) for rnd,order in ((1,("native","uia-read")),(2,("uia-read","native"))) for mode in order]
    require(len({r["pid"] for r in rows})==4 and all(r["calibration"]==rows[0]["calibration"] for r in rows),"fixture process or runner calibration reused/different")
    result=dict(commit=a.commit,exe_sha256=expected,routes=rows,cycles=200,diagnostic_only=True,root_cause_proven=False,full_T34_accepted=False,
        limitation="This standard Win32 BUTTON/modal read-only UIA/native-close comparison is not Studio or an equivalent custom provider; even similar resource growth is only an OS-control observation, not allocator attribution.")
    a.out.write_text(json.dumps(result,indent=2)+"\n")
    print(json.dumps(result,sort_keys=True))
