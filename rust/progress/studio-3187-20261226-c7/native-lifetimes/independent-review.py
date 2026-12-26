import ast, hashlib, json, pathlib, re, struct, subprocess, zipfile
BASE=pathlib.Path('/tmp/pianino-dbed-native')
ROOT=BASE/'c7-native-lifetimes-51957143574'
REPO=pathlib.Path('/workspace/scratch/dbed44c6eef3/Pianino-Autoplay')
COMMIT='277ac355ce84a5cb47f67508db4eb560b25af2fa'
TREE='28dfdf3fba4d6f300b2fa8ef2c18515ea6190f0d'
RUN=51957143574
ARTIFACT=17915182718
report={'review':'Independent read-only C7 actual Windows native lifetime artifact review','commit':COMMIT,'tree':TREE,'workflow_run':RUN,'artifact_id':ARTIFACT,'errors':[]}
def check(ok, why):
 if not ok: raise AssertionError(why)
def git(*args): return subprocess.check_output(['git',*args],cwd=REPO)
def digest(raw): return hashlib.sha256(raw).hexdigest()
def record(p):
 raw=p.read_bytes()
 return {'file':str(p),'bytes':len(raw),'sha256':digest(raw)}
try:
 check(git('rev-parse',COMMIT+'^{tree}').decode().strip()==TREE,'explicit source tree')
 script=git('show',COMMIT+':rust/baseline/tools/c6_native_lifetimes.py')
 constants={}
 for node in ast.parse(script).body:
  if isinstance(node,ast.Assign):
   for name in node.targets:
    if isinstance(name,ast.Name) and name.id in ['SCHEMA','CASES','SOURCE_ROOTS']:
     constants[name.id]=ast.literal_eval(node.value)
 receipt=json.loads((ROOT/'readback.json').read_bytes())
 check(receipt['commit']==COMMIT and receipt['tree']==TREE,'receipt source identity')
 check(receipt['schema']==constants['SCHEMA'],'receipt schema')
 check(receipt['completed'] is True and receipt['passed'] is True and receipt['errors']==[],'receipt outcome')
 check(receipt['platform'].startswith('Windows-'),'actual Windows platform')
 check('host: x86_64-pc-windows-msvc' in receipt['toolchain'] and 'release: 1.88.0' in receipt['toolchain'],'toolchain')
 for key in ['physical_input','physical_sound','owner_acceptance','full_tz_accepted']:
  check(receipt[key] is False,'receipt scope: '+key)
 metadata=json.loads((BASE/'c7-artifacts-51957143574.json').read_bytes())
 artifacts=[row for row in metadata['artifacts'] if row['id']==ARTIFACT]
 check(len(artifacts)==1,'unique API artifact')
 artifact=artifacts[0]
 check(artifact['workflow_run']['id']==RUN and artifact['workflow_run']['head_sha']==COMMIT,'API run binding')
 zippath=BASE/'c7-native-lifetimes-51957143574.zip'
 z=record(zippath)
 check(z['bytes']==artifact['size_in_bytes'],'ZIP API size')
 check('sha256:'+z['sha256']==artifact['digest'],'ZIP API SHA256')
 check(artifact['name']==f'pianino-c6-native-lifetimes-{COMMIT}-{RUN}-1','API artifact name')
 with zipfile.ZipFile(zippath) as archive:
  check(archive.testzip() is None,'ZIP CRC')
  members=[info.filename for info in archive.infolist() if not info.is_dir()]
  extracted=sorted(str(p.relative_to(ROOT)).replace('\\','/') for p in ROOT.rglob('*') if p.is_file())
  check(sorted(members)==extracted,'ZIP/extracted file inventory')
  for name in members:
   check(archive.read(name)==(ROOT/name).read_bytes(),'ZIP/extracted bytes: '+name)
 report['archive']={**z,'file_count':len(members),'api_digest_matches':True,'all_extracted_bytes_match':True}
 rows=git('ls-tree','-rz',COMMIT,'--',*constants['SOURCE_ROOTS']).split(b'\0')
 entries=[]
 for row in rows:
  if row:
   header,name=row.split(b'\t',1)
   mode,kind,oid=header.split()
   check(kind==b'blob' and mode in [b'100644',b'100755'],'nonfile explicit source')
   entries.append((name.decode(),oid.decode()))
 check(len(entries)==len(receipt['sources'])==1110,'source inventory count')
 check([(r['path'],r['git_blob']) for r in receipt['sources']]==entries,'source path/object inventory')
 process=subprocess.Popen(['git','cat-file','--batch'],cwd=REPO,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
 blobs,err=process.communicate(('\n'.join(oid for _,oid in entries)+'\n').encode())
 check(process.returncode==0, 'git cat-file failed: '+err.decode(errors='replace'))
 pos=0
 total=0
 for (name,oid),bound in zip(entries,receipt['sources']):
  end=blobs.index(b'\n',pos)
  got_oid,kind,size=blobs[pos:end].split()
  check(got_oid.decode()==oid and kind==b'blob','cat-file identity')
  n=int(size); data=blobs[end+1:end+1+n]; pos=end+1+n+1
  check(len(data)==bound['bytes']==n,'source size '+name)
  check(digest(data)==bound['sha256'],'source SHA256 '+name)
  total+=n
 check(pos==len(blobs),'cat-file exhaustion')
 report['source_binding']={'files':len(entries),'total_bytes':total,'exact_git_paths_objects_sizes_sha256_match':True,'against_explicit_commit':COMMIT}
 check(len(receipt['tests'])==len(constants['CASES'])==10,'test count')
 checked=[]
 for index,((name,ignored),case) in enumerate(zip(constants['CASES'],receipt['tests']),1):
  check(case['name']==name and case['ignored_selected']==ignored,'exact case identity')
  check(case['file']==f'case-{index:02d}.log','exact case log name')
  raw=(ROOT/case['file']).read_bytes()
  check(len(raw)==case['bytes'] and digest(raw)==case['sha256'],'case log size/digest '+name)
  check(case['exit_code']==0 and case['passed'] is True and 'termination' not in case and 'error' not in case,'case exit/timeout '+name)
  text=raw.decode('utf-8')
  lines=text.splitlines()
  check(lines.count('running 1 test')==1,'exact one selected test '+name)
  selected=[line for line in lines if line.startswith('test ') and not line.startswith('test result:')]
  check(len(selected)==1 and selected[0].startswith('test '+name+' ...'),'exact named test '+name)
  check(selected[0].endswith(' ... ok') or 'ok' in lines,'named test success '+name)
  terminal=[line for line in lines if line.startswith('test result:')]
  check(len(terminal)==1 and re.fullmatch(r'test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in [0-9.]+s',terminal[0]),'exact terminal count '+name)
  checked.append({'name':name,'ignored_selected':ignored,'exit_code':0,'raw_passed':1,'raw_failed':0,'raw_ignored':0,'seconds':case['seconds'],'sha256':digest(raw)})
 report['tests']={'count':len(checked),'passed':10,'failed':0,'ignored':0,'separate_process_ids':[r['pid'] for r in receipt['tests']],'cases':checked,'panic_fixture_expected':True}
 binaries=[]
 for binary in receipt['binaries']:
  raw=(ROOT/binary['file']).read_bytes()
  check(len(raw)==binary['bytes'] and digest(raw)==binary['sha256'],'binary digest '+binary['file'])
  check(raw[:2]==b'MZ','DOS header')
  pe=struct.unpack_from('<I',raw,0x3c)[0]
  check(raw[pe:pe+4]==b'PE\x00\x00','PE signature')
  machine=struct.unpack_from('<H',raw,pe+4)[0]
  magic=struct.unpack_from('<H',raw,pe+24)[0]
  check(machine==0x8664 and magic==0x20b,'native AMD64 PE32+')
  binaries.append({**binary,'machine':'AMD64','format':'PE32+'})
 check([r['file'] for r in binaries]==['bin/pianino-neon-lifetimes.exe','bin/pianino-profile.exe'],'binary inventory')
 report['binaries']=binaries
 builds=[]
 for label,expected,test in [('build-tests','pianino-neon',True),('build-companion','pianino-profile',False)]:
  events=[json.loads(line) for line in (ROOT/(label+'.jsonl')).read_text().splitlines() if line]
  finished=[r for r in events if r['reason']=='build-finished']
  check(len(finished)==1 and finished[0]['success'] is True,'build success '+label)
  matches=[r for r in events if r['reason']=='compiler-artifact' and r.get('executable') and r['target']['name']==expected and r['profile']['test']==test]
  check(len(matches)==1,'unique compiler artifact '+label)
  art=matches[0]
  check(art['fresh'] is False,'new target binary compilation '+label)
  check('c6-native-lifetimes-target' in art['executable'],'private target '+label)
  check(art['executable'].endswith('.exe'),'Windows executable '+label)
  builds.append({'name':label,'compiler_executable':art['executable'],'target':expected,'test':test,'fresh':art['fresh'],'build_finished_success':True,'jsonl':record(ROOT/(label+'.jsonl')),'stderr':record(ROOT/(label+'.stderr.log'))})
 report['builds']=builds
 job=BASE/'c7-native-lifetimes-160641927948.log'
 log=job.read_text()
 check(COMMIT in log and 'pianino.c6.native-lifetimes.v1' in log,'job source/schema')
 check('"completed": true, "passed": true, "errors": []' in log,'job runner outcome')
 check(str(ARTIFACT) in log and z['sha256'] in log,'job artifact binding')
 steps=json.loads((BASE/'c7-native-lifetimes-160641927948-steps.json').read_bytes())['structuredContent']['steps']
 check(len(steps)==6 and all(r['status']=='completed' and r['conclusion']=='success' for r in steps),'API job steps')
 report['job']={'job_id':160641927948,'successful_steps':len(steps),'log':record(job),'artifact_and_runner_binding':True}
 report['scope']={'actual_windows_native_tests':True,'physical_input':False,'physical_sound':False,'owner_acceptance':False,'full_tz_accepted':False,'native_ui_job_covered':False}
 report['passed']=True
except Exception as error:
 report['passed']=False
 report['errors'].append(type(error).__name__+': '+str(error))
out=BASE/'c7-native-lifetimes-independent-review.json'
out.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
print(json.dumps({k:v for k,v in report.items() if k not in ['tests','binaries','builds']},ensure_ascii=False,indent=2))
print('report:',out)
if not report['passed']: raise SystemExit(1)
