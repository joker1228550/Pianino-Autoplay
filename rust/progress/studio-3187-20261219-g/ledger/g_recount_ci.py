"""Recount complete workspace profiles from exact retained GitHub job logs."""
import argparse
import hashlib
import json
from pathlib import Path
import re


def main():
    p=argparse.ArgumentParser()
    p.add_argument('prefix',type=Path)
    p.add_argument('commit')
    p.add_argument('run_id',type=int)
    p.add_argument('output',type=Path)
    a=p.parse_args()
    profiles={}
    logs=[]
    for os_name in ('linux','windows'):
        path=Path(str(a.prefix)+'-'+os_name+'.log')
        data=path.read_bytes()
        lines=data.decode().splitlines()
        starts=[i for i,line in enumerate(lines) if '##[group]' in line]+[len(lines)]
        chunks=[(lo,hi,'\n'.join(lines[lo:hi])) for lo,hi in zip(starts,starts[1:])]
        for mode in ('debug','release'):
            found=[(lo,hi,text) for lo,hi,text in chunks if 'matrix-'+mode+'.csv' in text and 'cargo test --workspace' in text]
            assert len(found)==1, (os_name,mode,len(found))
            lo,hi,text=found[0]
            counts=[tuple(map(int,row)) for row in re.findall(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;',text)]
            assert len(counts)==48 and all(row[1]==0 for row in counts), (os_name,mode,counts)
            profiles[os_name+'_'+mode]=dict(groups=len(counts),passed=sum(row[0] for row in counts),failed=0,ignored=sum(row[2] for row in counts),first_line=lo+1,last_line=hi)
        assert all(profiles[os_name+'_debug'][k]==profiles[os_name+'_release'][k] for k in ('groups','passed','failed','ignored'))
        logs.append(dict(file=path.name,bytes=len(data),sha256=hashlib.sha256(data).hexdigest()))
    report=dict(schema='pianino.studio3187.block-g-root-ci-recount.v1',source_commit=a.commit,source_run_id=a.run_id,source_run_attempt=1,workspace_profiles=profiles,raw_logs=logs,focused_summaries_not_added=True,passed=True)
    a.output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps(profiles,ensure_ascii=False))

if __name__=='__main__':main()
