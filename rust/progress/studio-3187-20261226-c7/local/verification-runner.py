import gzip,hashlib,json,os,re,subprocess,time
from pathlib import Path
ROOT=Path('/workspace/scratch/dbed44c6eef3/Pianino-Autoplay')
OUT=Path('/tmp/pianino-dbed-followup-verification')
OUT.mkdir(exist_ok=False)
commit=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip()
assert not subprocess.check_output(['git','status','--porcelain','--untracked-files=no'],cwd=ROOT),'tracked changes must be committed first'
env=os.environ.copy()
env.update(PATH='/home/agent/.cargo/bin:'+env['PATH'],CARGO_TARGET_DIR='/tmp/pianino-dbed-integrated-target',CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0',CARGO_PROFILE_TEST_DEBUG='0',PYTHONDONTWRITEBYTECODE='1')
checks=[
 ('format',['cargo','fmt','--all','--','--check'],'rust'),
 ('linux-debug',['cargo','test','--frozen','--offline','--workspace','-j','2'],'rust'),
 ('linux-release',['cargo','test','--frozen','--offline','--release','--workspace','-j','2'],'rust'),
 ('clippy-linux',['cargo','clippy','--frozen','--offline','--workspace','--all-targets','-j','2','--','-D','warnings'],'rust'),
 ('clippy-msvc',['cargo','clippy','--frozen','--offline','--workspace','--all-targets','--target','x86_64-pc-windows-msvc','-j','2','--','-D','warnings'],'rust'),
 ('reader-assist',['python3','-B','rust/baseline/tools/test_r2_personal_assist_receipt.py'],'.'),
 ('reader-settings',['python3','-B','rust/baseline/tools/test_r2_settings_receipt.py'],'.'),
 ('reader-lifetimes',['python3','-B','rust/baseline/tools/test_c6_native_lifetimes.py'],'.'),
 ('reader-import',['python3','-B','rust/baseline/tools/test_r2_import_receipt.py'],'.'),
 ('source-binding',['python3','-B','-c','import json,sys;sys.path.insert(0,"rust/baseline/tools");from r2_settings_receipt import source_binding as settings;from c6_native_lifetimes import source_binding as lifetimes;from r2_import_receipt import source_binding as imports;from r2_personal_assist_receipt import source_binding as personal;print(json.dumps({"personal_files":len(personal(sys.argv[1])),"settings_files":len(settings(sys.argv[1])),"import_files":len(imports(sys.argv[1])),"lifetime_build_inputs":len(lifetimes(sys.argv[1]))}))',commit],'.'),
]
result={'source_commit':commit,'source_tree':subprocess.check_output(['git','rev-parse','HEAD^{tree}'],cwd=ROOT,text=True).strip(),'date':'2026-12-26','timezone':'Europe/Moscow','scope':'Linux execution; MSVC cross-lint is not Windows execution','environment':{k:env[k] for k in ['CARGO_INCREMENTAL','CARGO_PROFILE_DEV_DEBUG','CARGO_PROFILE_TEST_DEBUG']},'checks':[],'completed':False,'windows_executed':False}
def h(b):return hashlib.sha256(b).hexdigest()
for name,cmd,rel in checks:
 print('START '+name,flush=True)
 t=time.monotonic()
 log=OUT/(name+'.log')
 with log.open('wb') as f:
  p=subprocess.run(cmd,cwd=ROOT/rel,env=env,stdout=f,stderr=subprocess.STDOUT,check=False)
 raw=log.read_bytes();comp=gzip.compress(raw,mtime=0);z=OUT/(name+'.log.gz');z.write_bytes(comp)
 row={'name':name,'command':cmd,'cwd':rel,'exit_code':p.returncode,'seconds':round(time.monotonic()-t,3),'file':z.name,'bytes':len(comp),'sha256':h(comp),'raw_bytes':len(raw),'raw_sha256':h(raw)}
 text=raw.decode('utf-8','replace');summaries=re.findall(r'test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored;',text)
 if summaries:row.update(test_summaries=len(summaries),passed=sum(int(x[1]) for x in summaries),failed=sum(int(x[2]) for x in summaries),ignored=sum(int(x[3]) for x in summaries))
 unit=re.search(r'Ran (\d+) tests? in',text)
 if unit:row['python_tests']=int(unit[1])
 result['checks'].append(row)
 (OUT/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
 print(json.dumps({k:v for k,v in row.items() if k in ['name','exit_code','seconds','passed','failed','ignored','python_tests']},ensure_ascii=False),flush=True)
 if p.returncode:
  print(text[-8000:],flush=True)
  break
result['completed']=len(result['checks'])==len(checks)
result['passed']=result['completed'] and all(r['exit_code']==0 for r in result['checks'])
result['source_unchanged']=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip()==commit and not subprocess.check_output(['git','status','--porcelain','--untracked-files=no'],cwd=ROOT)
(OUT/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
print(json.dumps({'completed':result['completed'],'passed':result['passed'],'source_unchanged':result['source_unchanged'],'source_commit':commit}),flush=True)
raise SystemExit(0 if result['passed'] and result['source_unchanged'] else 1)
