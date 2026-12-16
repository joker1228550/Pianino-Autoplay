"""Use separate checkouts and Cargo targets. The application sources are not patched."""
from pathlib import Path
import os
import subprocess

test = Path(__file__).with_suffix(".rs").read_text("utf-8")
for name, root in [("before",Path("before/rust")),("after",Path("rust"))]:
    code=test
    if name=="before":
        code=code.replace("out.pump_guarded(&gate, id)","out.pump()").replace(
            "assert_eq!(stale, 0); // EXPECTATION",
            "assert_eq!(stale, 5 - chunk - mode % 2);")
    target=root/"crates/output/tests/cross_thread_stop.rs"
    with target.open("x", encoding="utf-8") as f:
        f.write(code)
    path=Path("stop-"+name+".csv").resolve()
    subprocess.run(["cargo","test","--frozen","--release","-p","pianino-output",
                    "--test","cross_thread_stop"], cwd=root, check=True,
                   env=dict(os.environ,STOP_FILE=str(path)))
    rows=[[int(n) for n in line.split(",")] for line in path.read_text().splitlines()]
    if len(rows)!=1000:
        raise ValueError("missing events")
    def summarize(seq):
        values=sorted(seq)
        return [values[(len(values)*p+99)//100-1] for p in (50,95,99,100)]
    for m in [-1,0,1,2,3]:
        group=[r for r in rows if m<0 or m==r[0]]
        if len(group)!=(1000 if m==-1 else 250):
            raise ValueError("wrong phase balance")
        print("STOP_RESULT",name,m,len(group),sum(r[-1] for r in group),
              sum(r[-1]>0 for r in group),summarize(r[2] for r in group),
              summarize(r[3] for r in group),flush=True)
    for i in range(0,len(rows),100):
        print("STOP_RAW",name,i,";".join(",".join(map(str,r)) for r in rows[i:i+100]),flush=True)
