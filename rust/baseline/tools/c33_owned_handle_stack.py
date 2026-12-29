"""T34 optional target-only open-stack attribution, not the strict acceptance run."""
import ctypes as C
import json, os, pathlib, re, shutil, subprocess, sys
from ctypes import wintypes as W
from diagnostic_close_cycles import Cycles
from diagnostic_handle_types import Entry, OwnedHandleTypes, MAX_BYTES, MAX_HANDLES, calibrate_known_types

ROOT=pathlib.Path
PHASES={("baseline",0),("cycle",4),("cycle",5),("cycle",6),("before_exit",25),("after_exit",25),("after_new_client",25),("cycle",48),("cycle",49),("cycle",50),("before_final_exit",50),("after_final_exit",50)}
def snapshot(handle):
    q=OwnedHandleTypes(handle).query
    size=32768
    while size<=MAX_BYTES:
        raw=C.create_string_buffer(size);needed=W.DWORD()
        status=q(handle,51,raw,size,C.byref(needed))
        if status==0:
            prefix=2*C.sizeof(C.c_size_t)
            count=C.c_size_t.from_buffer(raw).value
            assert 0<count<=MAX_HANDLES and prefix+count*C.sizeof(Entry)<=size and needed.value<=size
            entries={}
            for i in range(count):
                item=Entry.from_buffer(raw,prefix+i*C.sizeof(Entry))
                assert 0<item.type_index<=65535 and int(item.handle) not in entries
                entries[int(item.handle)]=int(item.type_index)
            return entries
        assert status&0xffffffff in (0xc0000004,0xc0000023,0x80000005)
        size=max(size*2,needed.value)
    raise ValueError("owned handle snapshot bound exceeded")

def debugger():
    fallback=ROOT(os.environ.get("ProgramFiles(x86)",r"C:\Program Files (x86)"))/"Windows Kits/10/Debuggers/x64/cdb.exe"
    found=shutil.which("cdb.exe")
    exe=ROOT(found) if found else fallback
    assert exe.is_file(),"debugger not available on this runner"
    return exe

class StackCycles(Cycles):
    def __init__(self,*args):
        super().__init__(*args)
        self.stack_root=self.output/"owned-stack"
        self.stack_root.mkdir()
        self.sym=self.stack_root/"symbols";self.sym.mkdir()
        self.cdb=debugger()
        self.rows={}
        self.calibration=calibrate_known_types()
        assert self.calibration["status"]=="observed"
        self.named={v:k for k,v in self.calibration["types"].items()}
        self.traces=[]
        self.stack_enabled=False

    def debug(self,label,commands):
        self.owned()
        pid=self.host.process.pid
        result=subprocess.run([str(self.cdb),"-y",str(self.sym),"-p",str(pid),"-c",commands+";qd"],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,encoding="utf-8",errors="replace",timeout=35)
        assert result.returncode==0 and self.host.process.poll() is None,"target-only debugger failed"
        self.owned()
        # Store only targeted OPEN/CLOSE trace lines with their stack modules.
        # No memory dump, global trace, environment data or object names.
        raw=result.stdout
        headers=list(re.finditer(r'(?im)^Handle\s*=\s*(0x[0-9a-f]+)\s*-\s*(OPEN|CLOSE|BAD REFERENCE)\s*$\nThread ID\s*=\s*(0x[0-9a-f]+),\s*Process ID\s*=\s*(0x[0-9a-f]+)',raw))
        entries=[]
        for ix,m in enumerate(headers):
            if int(m.group(4),16)!=pid:continue
            end=headers[ix+1].start() if ix+1<len(headers) else len(raw)
            frames=re.findall(r'(?im)^0x[0-9a-f]+:\s*([A-Za-z0-9_.!?+@:$-]+)\s*$',raw[m.end():end])
            entries.append(dict(handle=int(m.group(1),16),kind=m.group(2),thread=int(m.group(3),16),pid=pid,frames=frames))
        self.traces.append(dict(label=label,entries=entries,enabled="Handle tracing enabled." in raw,disabled="Handle tracing disabled." in raw))
        return raw

    def current(self):
        h=self.ui.open_process(0x00101410,False,self.host.process.pid)
        assert h and self.ui.process_id(h)==self.host.process.pid
        try:return snapshot(h)
        finally:self.ui.close_handle(h)

    def observe_resources(self,phase,index,sample):
        if (phase,index) not in PHASES:return
        label=f"{phase}-{index}"
        if phase=="baseline":
            assert "Handle tracing enabled." in self.debug("enable","!htrace -enable 0x10000")
            self.stack_enabled=True
        self.rows[label]=self.current()
        if phase in ("before_final_exit","after_final_exit"):
            # Compare actual live handle identities against the common stable
            # first-three settled samples, not debugger-local -diff snapshot.
            initial=self.rows["cycle-4"]
            prev={h:t for h,t in initial.items() if self.rows["cycle-5"].get(h)==t==self.rows["cycle-6"].get(h)}
            now=self.rows[label]
            names={"Event","Thread","Process","Mutant","Semaphore","Timer","IoCompletion","Section","Job","File"}
            keys=[h for h,t in now.items() if prev.get(h)!=t and self.named.get(t) in names]
            assert len(keys)<=128,"bounded handle stack query exceeded"
            commands=";".join("!htrace "+hex(h) for h in sorted(keys))
            if phase=="after_final_exit": commands=(commands+";" if commands else "")+"!htrace -disable"
            if commands:self.debug(label,commands)
            if phase=="after_final_exit":self.stack_enabled=False
        self.record()

    def record(self):
        # Raw integer handle identities are transient, only from our exact
        # owned test PID. No object pointers or names are queried.
        report=dict(diagnostic_only=True,strict_T34_accepted=False,debugger_affects_process=True,
                    pid=self.host.process.pid,calibration=self.calibration,
                    phases=self.rows,trace=self.traces)
        (self.stack_root/"owned-stacks.json").write_text(json.dumps(report,indent=2),encoding="utf-8")

if __name__=="__main__":
    run=StackCycles(*sys.argv[1:5])
    print(json.dumps(run.run_cycles(),sort_keys=True))
