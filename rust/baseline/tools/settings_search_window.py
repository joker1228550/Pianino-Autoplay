#!/usr/bin/env python3
"""Bounded real-window settings discovery; all data belongs to an isolated fixture.

Usage: settings_search_window.py [--diagnostic-only] EXE BANK MIDI OUTPUTDIR COMMIT
UIA Invoke/Value opens the existing destinations. No physical audio/game/input.
"""
import argparse
import ctypes as C
from ctypes import wintypes as W
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from accessibility_window import Client
from accessibility_receipt import parse_json, require, tree
from browser_window import MAIN_CLASS, Win32
from desktop_settings_window import Proof as NativeProof
import recognition_window as native
from settings_search_receipt import (
    ABSENT, BINDINGS, DATA_KEYS, DESTINATIONS, DIAGNOSTIC_SCHEMA, DIRTY_MESSAGE, FIXTURES, GAME_KEYS,
    METRICS, ROOT, SCHEMA, SOURCE_FILES, SUBDIR, data_command_search, native_panel, owned_action, search_nodes, verify,
)

get_owner = native.api("GetWindow", W.HWND, W.HWND, W.UINT)


class Dialog(native.Window):
    def __init__(self, proof, key, hwnd):
        self.proof, self.key, self.hwnd = proof, key, hwnd
        self.process, self.spec = proof.process, DESTINATIONS[key]
        self.layout_dpi, self.clicks = None, 0

    def geometry(self):
        ui = self.proof.ui
        client, pid = W.RECT(), W.DWORD()
        require(ui.pid(self.hwnd, C.byref(pid)) and pid.value == self.process.pid,
                "native settings HWND is not owned")
        require(int(get_owner(self.hwnd, 4) or 0) == int(self.proof.hwnd), "native settings owner changed")
        require(ui.get_client(self.hwnd, C.byref(client))
                and [client.right, client.bottom] == self.spec["size"]
                and ui.get_dpi(self.hwnd) == 96, "native settings geometry differs")
        return dict(client=self.spec["size"], dpi=96)

    def read(self):
        ui = self.proof.ui
        geometry = self.geometry()
        labels, child_pids = {}, {}
        for ident in self.spec["labels"]:
            control = ui.child(self.hwnd, ident)
            pid = W.DWORD()
            require(control and ui.pid(control, C.byref(pid)) and pid.value == self.process.pid,
                    "settings control belongs to another process")
            labels[str(ident)] = ui.text(control)
            child_pids[str(ident)] = pid.value
        klass = C.create_unicode_buffer(128)
        require(ui.class_name(self.hwnd, klass, len(klass)), "settings class disappeared")
        return dict(hwnd=int(self.hwnd), pid=self.process.pid, owner_hwnd=int(get_owner(self.hwnd, 4) or 0),
            **{"class":klass.value}, caption=ui.text(self.hwnd), client=geometry["client"], dpi=96,
            visible=bool(ui.visible(self.hwnd)), values={str(k):ui.message(self.hwnd,self.spec["metric"],k) for k in self.spec["values"]},
            labels=labels, child_pids=child_pids, cancel_control_id=self.spec["cancel"],
            cancel_enabled=bool(ui.enabled(ui.child(self.hwnd,self.spec["cancel"]))))


class Proof(NativeProof):
    def __init__(self, exe, bank, midi, output, commit, diagnostic_only=False):
        self.exe, self.bank, self.midi = (Path(p).resolve(strict=True) for p in (exe,bank,midi))
        parent = Path(output).resolve(strict=True)
        self.output = parent / SUBDIR
        require(not self.output.exists(), "settings-search output already exists")
        self.output.mkdir()
        require(re.fullmatch(r"[0-9a-f]{40}",commit), "exact source commit required")
        require(type(diagnostic_only) is bool, "diagnostic mode must be explicit")
        self.diagnostic_only = diagnostic_only
        self.ui, self.process, self.hwnd, self.client = Win32(), None, None, None
        self.waiting_for, self.expected, self.started = "initialization", {}, time.monotonic()
        self.evidence = dict(schema=DIAGNOSTIC_SCHEMA if diagnostic_only else SCHEMA, commit=commit,
            exe_sha256=sha256(self.exe.read_bytes()).hexdigest(), bank_sha256=sha256(self.bank.read_bytes()).hexdigest(),
            midi_sha256=sha256(self.midi.read_bytes()).hexdigest(), passed=False, clean_exits=0,
            physical_input=False, physical_sound=False, physical_game=False, narrator_manual=False,
            production_acceptance=False, source_files=[], commands=[], observations=[], captures=[], files=[],
            keyboard=[], clicks=[], exports=[], native_cancels=[], process_exits=[],
            diagnostic_only=diagnostic_only, main_window_bound=False)
        if diagnostic_only:
            self.evidence["native_acceptance"] = False
        else:
            main = parse_json((parent / "window-check.json").read_bytes())
            for field in ("commit","exe_sha256","bank_sha256","midi_sha256"):
                require(main.get(field) == self.evidence[field], "main/settings-search identity differs: " + field)
            self.evidence["main_window_bound"] = True
        for name in SOURCE_FILES:
            data = (ROOT/name).read_bytes()
            pinned = subprocess.check_output(["git","show",f"{commit}:{name}"],cwd=ROOT)
            require(data == pinned, "uncommitted settings-search source: " + name)
            self.evidence["source_files"].append(dict(file=name,sha256=sha256(data).hexdigest()))

    def launch(self, work):
        self.work = work
        self.profile = work / "LocalAppData/PianinoStudio/NeonPreview"
        self.profile.mkdir(parents=True)
        self.paths = {}
        for name,data in FIXTURES.items():
            path = (work if name in ("source.mid","ready.pianino") else self.profile)/name
            path.write_bytes(data)
            self.paths[name] = path
            self.retain(path,"before-"+name)
        self.evidence["absent_before"] = self.absent()
        env={k:v for k,v in os.environ.items() if not k.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(work/"LocalAppData"), PIANINO_LIBRARY_DIR=str(work/"Music"),
            PIANINO_RECOVERY_DIR=str(work/"Versions"), PIANINO_OFFLINE_METADATA="1",
            PIANINO_DESKTOP_PROFILE=str(self.paths["desktop-settings.v1"]),
            PIANINO_PREPARATION_PROFILE=str(self.paths["preparation-settings.v1"]),
            PIANINO_MIDI_IMPORT_PROFILE=str(self.paths["midi-import-settings.v1"]),
            PIANINO_KEYBOARD_TIMING_PROFILE=str(self.paths["keyboard-timing-settings.v1"]),
            PIANINO_DIRECT_CLIENT_FRAME=str(work/"direct.bgra"), PIANINO_CLIENT_FRAME=str(work/"submitted.bgra"))
        self.process=subprocess.Popen([str(self.exe),"--ci",str(self.bank),str(self.paths["ready.pianino"])],
            cwd=self.exe.parent,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.wait(lambda: bool(self.ui.find(self.process,MAIN_CLASS)),"settings-search window creation",20)
        windows=self.ui.find(self.process,MAIN_CLASS)
        require(len(windows)==1,"ambiguous owned settings-search window")
        self.hwnd=windows[0]
        self.evidence.update(pid=self.process.pid,hwnd=int(self.hwnd))
        self.wait(lambda:self.metric(695)==3 and self.metric(697)==1 and not self.metric(690),"prepared project startup",20)
        self.resize()
        self.ui.foreground(self.hwnd)
        self.client=Client(self.output,self.evidence)
        self.client.call("bind_main","bind",hwnd=int(self.hwnd),pid=self.process.pid)

    def absent(self):
        require(all(not (self.profile/name).exists() for name in ABSENT),"opening created a settings/lock file")
        return list(ABSENT)

    def owned(self):
        require(self.process.poll() is None and self.ui.find(self.process,MAIN_CLASS)==[self.hwnd],
                "settings-search left its owned main window")

    def native_windows(self):
        return {key:len(self.ui.find(self.process,spec["window_class"]))
                for key,spec in DESTINATIONS.items() if "window_class" in spec
                and self.ui.find(self.process,spec["window_class"])}

    def press(self,label,key):
        self.owned()
        self.ui.foreground(self.hwnd)
        self.evidence["keyboard"].append(dict(label=label,key=key,pid=self.process.pid,hwnd=int(self.hwnd),
            message="WM_KEYDOWN/WM_KEYUP",physical=False))
        super().key(key)

    def pointer(self,label,x,y):
        self.owned()
        self.evidence["clicks"].append(dict(label=label,x=x,y=y,pid=self.process.pid,hwnd=int(self.hwnd),physical=False))
        super().click(x,y)

    def call(self,label,op,**args):
        self.waiting_for=label
        return self.client.call(label,op,**args)

    def invoke(self,label,identity):
        def published():
            nodes=self.snapshot(label+"_before")
            if identity not in nodes:
                return False
            owned_action(nodes,identity)
            return True
        self.wait(published,"owned action "+identity)
        return self.call(label,"invoke",id=identity)

    def snapshot(self,step):
        response=self.call(step,"snapshot")
        return tree(response["result"],self.process.pid)

    def observe(self,step,expected=None,check=None,panel=None,data_open=False):
        expected=expected or {}
        native_expected={} if panel is None else {panel.key:1}
        self.wait(lambda:all(self.metric(k)==v for k,v in expected.items())
            and self.native_windows()==native_expected
            and self.ui.message(self.hwnd,0x8166,0)==int(data_open),step,12,expected)
        nodes=None
        if panel is None:
            def published():
                nonlocal nodes
                nodes=self.snapshot(step)
                return check is None or check(nodes)
            self.wait(published,step+" UIA",12)
        values={str(k):self.metric(k) for k in METRICS}
        require(values["0"]==values["43"]==0 and values["124"]==-1,"search started playback or key capture")
        require([self.metric(122,i) for i in range(73)]==BINDINGS,"search changed live bindings")
        row=dict(step=step,pid=self.process.pid,hwnd=int(self.hwnd),values=values,
            game={str(k):self.sound(k) for k in GAME_KEYS},
            data={str(k):self.ui.message(self.hwnd,0x8166,k) for k in DATA_KEYS},
            live_bindings=[self.metric(122,i) for i in range(73)],
            draft_bindings=[self.metric(126,i) for i in range(73)],
            native_windows=self.native_windows(),command=None if panel else len(self.evidence["commands"]))
        if panel:
            row["panel"]=panel.read()
            native_panel(row["panel"],panel.spec,self.process.pid,int(self.hwnd))
        self.evidence["observations"].append(row)
        return nodes

    def find(self,step,query=None,setting=None,count=1):
        # A live search field exposes ValuePattern, not InvokePattern. After
        # empty-query coverage it is already open, so replace its value only.
        if self.metric(133)!=1:
            self.invoke("find_"+step,"controls.find")
        self.wait(lambda:self.metric(133)==1,"search field activation")
        if query is not None:
            self.call("query_"+step,"set-value",id="controls.find",text=query)
        expected={133:1,136:73 if query is None else count,139:1 if step=="dirty_query" else 0}
        if setting:
            expected.update({132:0,135:count,137:setting["setting"]})
        def valid(nodes):
            search_nodes(nodes,query or "",setting)
            return True
        return self.observe(step,expected,valid)

    def open_dialog(self,key,by_enter=False):
        spec=DESTINATIONS[key]
        # Native settings retain the user's search, including its cursor and
        # the clean shortcut draft. Opening a result does not leave Find.
        retained={key:self.metric(key) for key in range(132,140)}
        require(retained[133]==1 and retained[139]==0,"native visit lacks a clean active search")
        if by_enter:
            self.press(key+"_enter",13)
        else:
            self.invoke("open_"+key,spec["identity"])
        self.wait(lambda:len(self.ui.find(self.process,spec["window_class"]))==1,"opened "+key)
        window=self.ui.find(self.process,spec["window_class"])[0]
        panel=Dialog(self,key,window)
        self.observe(key+"_open",{120:1,**retained},panel=panel)
        self.capture_panel(key+"-panel.png",key+"_open",panel)
        control=self.ui.child(window,spec["cancel"])
        require(control and self.ui.enabled(control),"native Cancel unavailable")
        self.ui.message(control,0xf5)
        self.wait(lambda:not self.ui.is_window(window),"native "+key+" Cancel")
        self.evidence["native_cancels"].append(dict(destination=key,hwnd=int(window),pid=self.process.pid,
            control_id=spec["cancel"],message="BM_CLICK",closed=not bool(self.ui.is_window(window))))
        self.ui.foreground(self.hwnd)
        def restored(nodes):
            search_nodes(nodes,spec["query"],spec)
            return True
        self.observe(key+"_return",{120:1,**retained},restored)

    def capture_main(self,name,step):
        require(self.evidence["observations"][-1]["step"]==step,"capture not attached to current observation")
        self.ui.foreground(self.hwnd)
        super().capture(name)
        row=self.evidence["captures"][-1]
        row.update(step=step,pid=self.process.pid,hwnd=int(self.hwnd),bytes=(self.output/name).stat().st_size)

    def capture_panel(self,name,step,panel):
        require(self.evidence["observations"][-1]["step"]==step,"native capture not attached to current observation")
        row=panel.capture(self.output/name)
        row.update(step=step,pid=self.process.pid,hwnd=int(panel.hwnd),dpi=96,
            bytes=(self.output/name).stat().st_size,capture="PrintWindow/owned native settings dialog")
        self.evidence["captures"].append(row)

    def retain(self,path,name):
        require(not (self.output/name).exists(),"duplicate settings-search retained file")
        super().retain(path,name)

    def prepare_export(self,phase):
        self.invoke(phase+"_more","workspace.more")
        self.invoke(phase+"_prepare","studio.game")
        self.wait(lambda:self.sound(100)==self.sound(101)==self.sound(104)==1
                  and self.sound(109)==0,"prepared MIDI review",20)
        saved=self.sound(110)
        self.invoke(phase+"_export","game.save")
        self.wait(lambda:self.sound(105)==0x53,"explicit MIDI export confirmation")
        confirm=self.sound(105)
        self.invoke(phase+"_confirm","game.confirm")
        self.wait(lambda:self.sound(110)==saved+1 and self.sound(105)==0,"MIDI export saved")
        target=self.paths["ready.pianino"].with_suffix(".majestic.mid" if phase=="before" else ".majestic-2.mid")
        require(target.is_file(),"explicit MIDI copy was not written")
        name="prepared-"+phase+".mid"
        self.retain(target,name)
        self.evidence["exports"].append(dict(file=name,pid=self.process.pid,hwnd=int(self.hwnd),
            confirm_before=confirm,saved_before=saved,saved_after=self.sound(110),sha256=sha256(target.read_bytes()).hexdigest()))
        if phase=="before":
            self.invoke("activate_prepared","game.apply")
        else:
            self.press("final_game_back",27)
        self.wait(lambda:self.sound(100)==0 and self.sound(106)==1,"idle ready arrangement")

    def run(self,work):
        self.launch(work)
        self.prepare_export("before")
        self.observe("ready_before",{120:0,121:3,127:73})
        self.invoke("open_controls","workspace.controls")
        self.observe("controls_open",{120:1,123:3,124:-1,139:0})
        self.find("empty_query")
        for key in ("midi","preparation","timing"):
            self.find(key+"_query",DESTINATIONS[key]["query"],DESTINATIONS[key])
            if key=="midi":
                self.capture_main("midi-search.png","midi_query")
            self.open_dialog(key,by_enter=key=="preparation")
        self.find("multi_query","прежние параметры",DESTINATIONS["preparation"],count=2)
        self.press("multi_previous",38)
        self.observe("multi_previous",{136:2,137:2,138:1},
            lambda nodes: bool(nodes.get("controls.open-midi-import")))
        self.press("multi_next",40)
        self.observe("multi_next",{136:2,137:1,138:0},
            lambda nodes: bool(nodes.get("controls.open-preparation")))
        self.call("query_no_results","set-value",id="controls.find",text="неттакой настройки")
        self.observe("no_results",{132:0,133:1,135:0,136:0,137:0})
        self.press("no_results_enter",13)
        self.observe("no_results_enter",{120:1,124:-1,133:1,136:0,139:0})
        self.press("search_escape",27)
        self.observe("search_closed",{120:1,133:0,139:0})
        self.invoke("empty_draft","controls.empty")
        self.observe("empty_confirmation",{120:1,123:3,125:1,139:0},
            lambda nodes:bool(nodes.get("controls.empty.confirm")))
        self.invoke("confirm_empty_draft","controls.empty.confirm")
        self.observe("dirty_draft",{120:1,123:0,139:1})
        self.find("dirty_query","импорт октава",DESTINATIONS["midi"])
        self.invoke("open_dirty","controls.open-midi-import")
        self.observe("dirty_refused",{120:1,123:0,124:-1,125:1,133:1,139:1},
            lambda nodes:nodes.get("screen.status",{}).get("name")==DIRTY_MESSAGE)
        self.capture_main("dirty-refusal.png","dirty_refused")
        self.press("dirty_search_escape",27)
        self.observe("dirty_search_closed",{120:1,123:0,124:-1,125:0,133:0,139:1})
        self.invoke("undo_dirty","controls.undo")
        self.observe("dirty_undone",{120:1,123:3,125:0,139:0})
        self.find("data_old_query","данные",count=2)
        retained={key:self.metric(key) for key in range(132,140)}
        def data_selected(nodes):
            data_command_search(nodes)
            return True
        self.observe("data_old_selected",{120:1,124:-1,**retained},data_selected)
        # K01 Enter opens the selected Data destination. The assignment
        # button remains separate, and Data retains the complete Find visit.
        self.press("data_old_enter",13)
        self.observe("data_old_open",{120:1,**retained},data_open=True)
        self.press("data_old_back",27)
        self.observe("data_old_return",{120:1,**retained},data_selected)
        self.find("data_query",DESTINATIONS["data"]["query"],DESTINATIONS["data"])
        retained={key:self.metric(key) for key in range(132,140)}
        self.invoke("open_data","controls.open-data")
        self.observe("data_open",{120:1,**retained},data_open=True)
        self.capture_main("data-panel.png","data_open")
        self.press("data_back",27)
        self.observe("data_return",{120:1,**retained})
        self.invoke("close_controls","controls.search.close")
        self.observe("controls_closed",{120:0,121:3})
        self.prepare_export("after")
        self.observe("ready_after",{120:0,121:3})
        require((self.output/"prepared-before.mid").read_bytes()==(self.output/"prepared-after.mid").read_bytes(),
                "search changed the actual prepared MIDI")
        self.close()
        for name,expected in FIXTURES.items():
            require(self.paths[name].read_bytes()==expected,"search changed protected bytes: "+name)
            self.retain(self.paths[name],"after-"+name)
        self.evidence["absent_after"]=self.absent()
        self.client.finish()
        self.evidence["passed"]=True

    def close(self):
        pid=self.process.pid
        super().close()
        self.evidence["process_exits"].append(dict(pid=pid,code=0))

    def failure_state(self):
        state=dict(step=self.waiting_for,expected=self.expected,
            child_exit_code=self.process.poll() if self.process else None,
            diagnostic_only=self.diagnostic_only, main_window_bound=self.evidence["main_window_bound"],
            native_acceptance=False)
        if self.process is not None and self.process.poll() is None and self.hwnd:
            try:
                state.update(values={str(k):self.metric(k) for k in METRICS},
                    game={str(k):self.sound(k) for k in GAME_KEYS},native_windows=self.native_windows())
            except Exception as error:
                state["inspection_error"]=f"{type(error).__name__}: {error}"
        return state


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--diagnostic-only", action="store_true",
                        help="isolated diagnosis; does not satisfy the packaged native gate")
    for name in ("exe","bank","midi","output","commit"):
        parser.add_argument(name)
    args=parser.parse_args()
    proof=Proof(args.exe,args.bank,args.midi,args.output,args.commit,args.diagnostic_only)
    with tempfile.TemporaryDirectory(prefix="pianino-settings-search-") as directory:
        try:
            proof.run(Path(directory))
        except BaseException as error:
            proof.evidence["failure"]=f"{type(error).__name__}: {error}"
            proof.evidence["failure_state"]=proof.failure_state()
            print("M1_SETTINGS_SEARCH_FAILURE "+json.dumps(proof.evidence["failure_state"],ensure_ascii=False),flush=True)
            raise
        finally:
            if proof.process is not None and proof.process.poll() is None:
                proof.process.kill()
                proof.process.wait(timeout=10)
            if proof.client is not None:
                proof.client.cleanup()
            proof.evidence["duration_ms"]=round((time.monotonic()-proof.started)*1000)
            (proof.output/"check.json").write_text(json.dumps(proof.evidence,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    summary=verify(proof.output,proof.exe,args.commit,allow_diagnostic=args.diagnostic_only)
    if args.diagnostic_only:
        print("M1_SETTINGS_SEARCH_DIAGNOSTIC "+json.dumps(dict(summary,
            schema=DIAGNOSTIC_SCHEMA, scenario_completed=proof.evidence["passed"]),sort_keys=True),flush=True)
    else:
        print("M1_SETTINGS_SEARCH_PASS "+json.dumps(summary,sort_keys=True))


if __name__=="__main__":
    main()
