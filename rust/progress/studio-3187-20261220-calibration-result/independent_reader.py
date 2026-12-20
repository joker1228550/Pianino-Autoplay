from pathlib import Path
import ast, hashlib, json, re, struct, subprocess, zipfile
repo=Path('/workspace/scratch/18ee926994bb/Pianino-Autoplay')
base=Path('/workspace/scratch/18ee926994bb/calibration-c47')
commit='c47acb17599ba10c6fcd85afed6e8beac0735bfc'
raw=(base/'calibration-route.json').read_bytes()
v=json.loads(raw)
git=lambda p:subprocess.check_output(['git','show',commit+':'+p],cwd=repo)
source=git('.github/scripts/calibration_route_check.py')
defs={n.targets[0].id:ast.literal_eval(n.value) for n in ast.parse(source).body if isinstance(n,ast.Assign) and isinstance(n.targets[0],ast.Name) and n.targets[0].id in ('TESTS','SOURCES')}
assert v['commit']==commit and v['complete'] is True
assert v['capture']=='synchronous-subprocess-wait' and v['platform']=='windows-2022'
assert v['physical_audio_executed'] is False and v['physical_calibration_accepted'] is False
assert tuple(t['name'] for t in v['tests'])==defs['TESTS'] and len(v['tests'])==12
assert tuple(t['path'] for t in v['sources'])==defs['SOURCES'] and len(v['sources'])==17
source_bytes=0
for s in v['sources']:
 b=git(s['path']);source_bytes+=len(b);assert hashlib.sha256(b).hexdigest()==s['sha256']
for i,t in enumerate(v['tests']):
 assert t['exit_code']==0 and t['passed']==1 and 0<=t['elapsed_ms']<=20000
 for stream in ('stdout','stderr'):
  b=(base/f'logs/test-{i}.{stream}.log').read_bytes()
  assert len(b)==t[stream+'_bytes'] and hashlib.sha256(b).hexdigest()==t[stream+'_sha256']
 text=(base/f'logs/test-{i}.stdout.log').read_bytes().decode()
 assert len(re.findall(r'(?m)^test '+re.escape(t['name'])+r' \.\.\. ok\r?$',text))==1
 assert re.findall(r'(?m)^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out;',text)==['1']
binaries=[]
with zipfile.ZipFile(base.with_suffix('.zip')) as z:
 for name,field in [('bin/pianino-neon.exe','production_sha256'),('bin/pianino-calibration-tests.exe','test_executable_sha256')]:
  b=z.read(name);assert hashlib.sha256(b).hexdigest()==v[field]
  assert b[:2]==b'MZ';pe=struct.unpack_from('<I',b,0x3c)[0];assert b[pe:pe+4]==b'PE\0\0'
  optional=pe+24;assert struct.unpack_from('<H',b,optional)[0]==0x20b
  subsystem=struct.unpack_from('<H',b,optional+68)[0];assert subsystem==2
  binaries.append(dict(file=name,bytes=len(b),sha256=v[field],subsystem=subsystem))
result=dict(schema='pianino-calibration-route-independent-readback-v1',passed=True,commit=commit,receipt_sha256=hashlib.sha256(raw).hexdigest(),exact_named_native_tests=12,source_bindings=17,source_bytes=source_bytes,raw_log_files=24,exact_test_selection=True,complete_receipt=True,binaries=binaries,physical_audio_executed=False,physical_calibration_accepted=False)
(base/'independent-readback.json').write_text(json.dumps(result,indent=2)+'\n')
print(json.dumps(result,indent=2))

