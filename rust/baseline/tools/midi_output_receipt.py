"""Independent native MIDI-output readback; never executes a Windows binary.

The four-note SMF and hand-authored channel messages are synthetic. The native
worker records real Session<TraceSink> deliveries; this is a software routing,
ownership and UI proof, never a claim about a physical MIDI synthesizer.
"""
import argparse
import copy
from hashlib import sha256
import json
from pathlib import Path
import re
import struct
import tempfile

from accessibility_receipt import parse_json, require, tree
from appearance_receipt import ROOT, checked, digest, origin, sources as appearance_sources
from browser_receipt import png_pixels
from draft_transfer_inputs import inventory as font_inventory

SCHEMA = "pianino.midi-output.native.v1"
TRACE_SCHEMA = "pianino.midi-output.trace.v1"
SUBDIR = "midi-output"
CI = 0x8169
RATE = 44100
SIZE = (880, 520)
PORTS = (0xfffffe00, 0xfffffe01)
FLAGS = ("physical_input", "physical_sound", "physical_midi", "physical_game",
         "physical_monitor_dpi", "narrator_manual", "os_settings_changed",
         "full_corpus", "user_playlist", "production_acceptance")
METRICS = (0, 30, 37, 38, 39, 42, 43, 70, 185, 186, 187, 188, 189,
           315, 316, 690, 695, 697, 717, 718, 740, 741, 742, 743, 744)
SOUND = (80, 81, 84, 85, 86, 89, 90, 94, 95, 96, 97, 98, 99)
STALE = "System.Windows.Automation.ElementNotAvailableException"
STALE_HRESULT = -2147220991  # UIA_E_ELEMENTNOTAVAILABLE
SNAPSHOT_ATTEMPTS = 20
NEGATIVE = {"stale_pcm_apply": STALE, "stale_port_channel": STALE,
            "disabled_channel": "System.Windows.Automation.ElementNotEnabledException",
            "stale_cancelled_apply": STALE}
STEPS = (
    "initial_studio", "pcm_ready", "port0_empty", "port0_channel", "port0_ready",
    "stale_apply_safe", "port1_reset", "stale_channel_safe", "unsupported_safe",
    "port1_ready", "picker_cancelled", "cancel_draft", "midi_cancelled",
    "stale_cancelled_safe", "port0_selected", "applied_no_start", "playing",
    "paused", "resumed", "stopped", "cue_ready", "cue_applied", "cue_playing",
    "cue_stopped", "second_ready", "second_applied", "second_playing",
    "second_stopped", "restart_pcm", "ordinary_home",
)
FRAMES = ("port0_empty", "port0_ready", "port1_reset", "cancel_draft",
          "port0_selected", "paused", "cue_ready", "second_ready", "restart_pcm")
TRACE_KINDS = {
    "playing": "initial", "paused": "paused", "resumed": "resumed",
    "stopped": "stopped", "cue_ready": "stopped", "cue_playing": "cue",
    "cue_stopped": "cue_stopped", "second_ready": "cue_stopped",
    "second_playing": "second", "second_stopped": "second_stopped",
}


def packed(*messages):
    return [status | first << 8 | value << 16 for status, first, value in messages]


# Explicit MIDI 1.0 state for one reserved channel, followed by exact source
# ordinals. CC7 100 at the 65% Studio default becomes 65; other values are raw.
DEFAULTS = packed((0xb0,121,0), (0xb0,0,0), (0xb0,32,0), (0xc0,0,0),
    (0xe0,0,64), (0xb0,7,65), (0xb0,10,64), (0xb0,11,127), (0xb0,1,0),
    (0xb0,64,0), (0xb0,66,0), (0xb0,67,0), (0xd0,0,0),
    (0xb0,101,0), (0xb0,100,0), (0xb0,6,2), (0xb0,38,0),
    (0xb0,101,127), (0xb0,100,127))
SOURCE0 = packed((0xb0,0,0), (0xb0,32,0), (0xc0,5,0), (0xb0,7,65),
    (0xb0,10,24), (0xb0,11,96), (0xb0,1,12), (0xe0,40,70),
    (0xd0,33,0), (0x90,60,96), (0xa0,60,21), (0xb0,64,127))
SOURCE1 = packed((0xc0,9,0), (0xb0,10,100), (0x90,72,77))
LATER = packed((0xb0,10,96), (0x90,67,88))
CLEAR = packed((0xb0,64,0), (0xb0,66,0), (0xb0,67,0),
               (0xb0,121,0), (0xe0,0,64), (0xd0,0,0))
INITIAL = DEFAULTS + SOURCE0
CLEAN0 = packed((0x80,60,0)) + CLEAR
CLEAN2 = packed((0x80,60,0), (0x80,67,0)) + CLEAR
CLEAN1 = packed((0x80,72,0)) + CLEAR
MESSAGES = dict(initial=INITIAL, paused=INITIAL+CLEAN0,
    resumed=INITIAL+CLEAN0+INITIAL, stopped=INITIAL+CLEAN0+INITIAL+CLEAN0,
    cue=INITIAL+LATER, cue_stopped=INITIAL+LATER+CLEAN2,
    second=DEFAULTS+SOURCE1, second_stopped=DEFAULTS+SOURCE1+CLEAN1)


def vlq(value):
    result = [value & 127]
    while value > 127:
        value >>= 7
        result.insert(0, (value & 127) | 128)
    return bytes(result)


def fixture_bytes():
    def track(port, events, tempo=False):
        raw = b"\0\xff\x21\x01" + bytes((port,))
        if tempo: raw += b"\0\xff\x51\x03\x07\xa1\x20"
        previous = 0
        for tick, message in events:
            raw += vlq(tick-previous) + bytes(message)
            previous = tick
        raw += b"\0\xff\x2f\0"
        return b"MTrk" + struct.pack(">I",len(raw)) + raw
    initial = [(0,(0xb0,0,0)), (0,(0xb0,32,0)), (0,(0xc0,5)),
        (0,(0xb0,7,100)), (0,(0xb0,10,24)), (0,(0xb0,11,96)),
        (0,(0xb0,1,12)), (0,(0xe0,40,70)), (0,(0xd0,33)),
        (0,(0x90,60,96)), (0,(0xa0,60,21)), (0,(0xb0,64,127))]
    main = initial + [(11520,(0xb0,10,96)), (11520,(0x90,67,88)),
        (23040,(0x80,60,17)), (26880,(0x80,67,7)), (28800,(0xb0,64,0))]
    other_channel = [(0,(0xc1,11)), (0,(0x91,64,50)), (28800,(0x81,64,0))]
    other_port = [(0,(0xc0,9)), (0,(0xb0,10,100)),
                  (0,(0x90,72,77)), (28800,(0x80,72,0))]
    return b"MThd" + struct.pack(">IHHH",6,1,3,480) + track(0,main,True) + track(0,other_channel) + track(1,other_port)


def sources():
    return tuple(dict.fromkeys((*appearance_sources(),
        "rust/baseline/tools/midi_output_window.py", "rust/baseline/tools/midi_output_receipt.py")))


def snapshot_reply(reply):
    """Only a retired UIA element permits a fresh read; actions are never retried."""
    if reply.get("ok") is True:
        require(isinstance(reply.get("result"),dict),"MIDI snapshot result is missing")
        return True
    require(reply.get("ok") is False and reply.get("error")==STALE
            and reply.get("hresult")==STALE_HRESULT and "result" not in reply,
            "MIDI snapshot failed for a non-transient reason")
    return False


def snapshot_attempts(commands, replies):
    """Bind each bounded retry to the same read, with a final successful reply.

    UIA enumeration and reading are separate calls. An asynchronous picker
    replacement can retire an element between them. Preserve that failure in
    the transcript; it cannot serve as an observation or cross a user action,
    a rebind, another read group, or the end of the transcript.
    """
    require(len(commands)==len(replies),"MIDI snapshot reply count")
    groups=set(); previous=None; transient=0
    for command,reply in zip(commands,replies):
        request=command.get("request",{})
        if request.get("op")!="snapshot":
            require(previous is None or previous[2],"MIDI snapshot retry abandoned before action")
            previous=None
            continue
        require(request=={"op":"snapshot"},"MIDI snapshot carried extra arguments")
        match=re.fullmatch(r"(.+)_snapshot_(0|[1-9][0-9]*)",command.get("label",""))
        require(match is not None,"MIDI snapshot retry label")
        group,attempt=match[1],int(match[2])
        require(attempt<SNAPSHOT_ATTEMPTS,"MIDI snapshot retry bound")
        if previous is not None and previous[0]==group:
            require(attempt==previous[1]+1,"MIDI snapshot retry sequence")
        else:
            require(previous is None or previous[2],"MIDI snapshot retry changed read group")
            require(attempt==0 and group not in groups,"MIDI snapshot read group reused")
            groups.add(group)
        complete=snapshot_reply(reply)
        transient+=not complete
        previous=(group,attempt,complete)
    require(previous is None or previous[2],"MIDI snapshot retry never completed")
    return transient


def actions():
    result = []
    def action(label, op, target): result.append((label,op,target))
    def picker(prefix, index):
        action(prefix+"_sound","invoke","studio.sound")
        action(prefix+"_output","invoke","sound.output")
        for at in range(index): action(f"{prefix}_next_{at}","invoke","sound.output.next")
    action("open_sound","invoke","studio.sound")
    action("keep_pcm_apply","keep","sound.apply")
    action("open_output","invoke","sound.output")
    for at in range(3): action(f"first_next_{at}","invoke","sound.output.next")
    action("reserve_before_source","toggle","sound.output.channel.1")
    action("choose_source_zero","invoke","sound.output.source-next")
    action("keep_port_channel","keep","sound.output.channel.1")
    action("stale_pcm_apply","retained-invoke","pcm-apply")
    action("second_same_name","invoke","sound.output.next")
    action("stale_port_channel","retained-toggle","port-channel")
    action("disabled_channel","toggle","sound.output.channel.9")
    action("choose_source_one","invoke","sound.output.source-previous")
    action("reserve_second","toggle","sound.output.channel.1")
    action("cancel_picker","invoke","sound.output.cancel")
    action("reopen_output","invoke","sound.output")
    for at in range(4): action(f"cancel_next_{at}","invoke","sound.output.next")
    action("cancel_source_one","invoke","sound.output.source-previous")
    action("cancel_reserve","toggle","sound.output.channel.1")
    action("cancel_choose","invoke","sound.output.select")
    action("keep_cancel_apply","keep","sound.apply")
    action("cancel_midi_draft","invoke","sound.cancel")
    action("stale_cancelled_apply","retained-invoke","cancel-apply")
    picker("actual",3)
    action("actual_source","invoke","sound.output.source-next")
    action("actual_reserve","toggle","sound.output.channel.1")
    action("actual_choose","invoke","sound.output.select")
    action("actual_apply","invoke","sound.apply")
    for label, target in (("start","play"),("pause","pause"),("resume","pause"),("stop","stop")):
        action(label,"invoke","studio."+target)
    action("cue_sound","invoke","studio.sound")
    action("cue_five","invoke","sound.later")
    action("cue_ten","invoke","sound.later")
    action("cue_apply","invoke","sound.apply")
    action("cue_start","invoke","studio.play")
    action("cue_stop","invoke","studio.stop")
    action("other_sound","invoke","studio.sound")
    action("other_output","invoke","sound.output")
    action("other_port","invoke","sound.output.next")
    action("other_source","invoke","sound.output.source-previous")
    action("other_reserve","toggle","sound.output.channel.1")
    action("other_choose","invoke","sound.output.select")
    action("other_apply","invoke","sound.apply")
    action("other_start","invoke","studio.play")
    action("other_stop","invoke","studio.stop")
    action("restart_sound","invoke","studio.sound")
    return tuple(result)


def geometry(nodes):
    rx,ry,rw,rh = nodes["pianino.studio"]["bounds"]
    require((rw,rh)==SIZE,"MIDI actual client size")
    buttons=[]
    for key,node in nodes.items():
        if key=="pianino.studio" or node["offscreen"]: continue
        x,y,w,h=node["bounds"]
        require(w>0 and h>0 and rx<=x and ry<=y and x+w<=rx+rw+1 and y+h<=ry+rh+1,
                "MIDI control outside client: "+key)
        if node["control_type"] not in (50000,50002,50015,50007): continue
        for other,old in buttons:
            if node["parent"]!=old["parent"]: continue
            px,py,pw,ph=old["bounds"]
            require(x+w<=px or px+pw<=x or y+h<=py or py+ph<=y,
                    "MIDI sibling controls overlap: "+key+" / "+other)
        buttons.append((key,node))


def trace_contract(value, kind):
    messages = MESSAGES[kind]
    closed = int(kind.endswith("stopped"))
    source = int(kind.startswith("second"))
    remaining = 0 if closed or kind=="paused" else 2 if kind=="cue" else 1
    require(value.get("schema")==TRACE_SCHEMA and value.get("method")=="owned HWND readonly 0x8169"
            and value.get("diagnostic") is True and value.get("physical") is False,
            "MIDI trace provenance")
    require(value.get("values")=={"0":len(messages),"2":closed,"3":remaining,"4":0,
            "5":source,"6":1,"7":PORTS[source]},"MIDI trace owner/filter/cleanup state")
    require(value.get("messages")==messages and value.get("end_probe")==-1,
            "MIDI actual delivered messages differ")
    return len(messages)


def picker_contract(nodes, cursor, mask, source, count):
    require(nodes["sound.output.device"]["name"]=="MIDI · CI MIDI output"
            and nodes["sound.output.device"]["help"].startswith(f"Выход {cursor+1} из 5."),
            "MIDI exact picker ordinal/name")
    require(nodes["sound.output.source"]["name"]==("Выберите исходный MIDI-порт" if source is None
            else f"Исходный MIDI-порт {source} · {count} нот"),"MIDI source filter identity")
    require(nodes["sound.output.source"]["help"].startswith(f"Выбрано {count} нот."),"MIDI filtered note count")
    require(nodes["sound.output.select"]["enabled"]==bool(mask and source is not None and count),
            "MIDI selection requires explicit source/channel")
    for channel in range(1,17):
        row=nodes[f"sound.output.channel.{channel}"]
        require(row["control_type"]==50002 and 10015 in row["patterns"] and 10000 not in row["patterns"]
                and row.get("toggle")==int(bool(mask & 1<<(channel-1)))
                and row["enabled"]==(cursor==3 or channel<=8),"MIDI channel reservation state")
    require("sound.output.remember" not in nodes,"MIDI route must not reuse persistent audio choice")


def view_contract(step, nodes, row):
    geometry(nodes)
    if step=="ordinary_home":
        require("home.controls" in nodes and row.get("values") is None and row.get("sound") is None
                and row.get("trace_probe")==dict.fromkeys(("0","2","3","4","5","6","7"),-1),
                "MIDI diagnostic protocol escaped ordinary process")
        return
    values,sound=row["values"],row["sound"]
    require(set(values)=={str(k) for k in METRICS} and set(sound)=={str(k) for k in SOUND}
            and all(type(v) is int for v in (*values.values(),*sound.values())),"MIDI telemetry format")
    require(values["43"]==0 and values["742"]==0 and values["743"]==0
            and values["695"]==3 and values["697"]==1 and values["690"]==0
            and values["70"]==4 and values["315"]==0
            and sound["86"]==65 and sound["90"]==0 and sound["97"]==0,
            "MIDI unexpected audition, repeat, output persistence or source")
    pickers={"port0_empty":(3,0,None,0),"port0_channel":(3,1,None,0),
        "port0_ready":(3,1,0,2),"stale_apply_safe":(3,1,0,2),
        "port1_reset":(4,0,None,0),"stale_channel_safe":(4,0,None,0),
        "unsupported_safe":(4,0,None,0),"port1_ready":(4,1,1,1)}
    if step in pickers:
        picker_contract(nodes,*pickers[step]); require(sound["95"]==pickers[step][0],"MIDI picker metric")
    midi={"cancel_draft":(1,1,0),"port0_selected":(0,2,0),
          "cue_ready":(0,2,10*RATE),"second_ready":(1,1,0)}
    if step in midi:
        source,count,anchor=midi[step]
        require(nodes["sound.midi-route"]["name"]==
            f"MIDI · CI MIDI output · исходный порт {source} · каналы 1"
            and nodes["sound.apply"]["enabled"] and not nodes["sound.export"]["enabled"]
            and "sound.variant-a" not in nodes and "sound.variant-b" not in nodes
            and sound["98"]==1 and sound["99"]==count and sound["84"]==anchor
            and sound["94"]==30*RATE and sound["81"]==0 and sound["89"]==0,
            "MIDI prepared route/cue differs")
    pcm={"pcm_ready","picker_cancelled","restart_pcm"}
    if step in pcm:
        require("sound.variant-a" in nodes and "sound.midi-route" not in nodes
                and nodes["sound.apply"]["enabled"] and sound["98"]==0
                and sound["81"]==0 and sound["89"]==0,"MIDI PCM default/cancellation differs")
    panel=step in pickers or step in midi or step in pcm
    require(sound["80"]==int(panel),"MIDI panel visibility")
    active={"playing":2,"paused":3,"resumed":2,"stopped":4,"cue_ready":4,
            "cue_playing":2,"cue_stopped":4,"second_ready":4,
            "second_playing":2,"second_stopped":4}
    phase=active.get(step,0)
    require(values["740"]==phase,"MIDI actual worker phase")
    if not panel:
        require("studio.play" in nodes,"MIDI transport surface absent")
        require(nodes["studio.play"]["enabled"]==(phase not in (2,3))
                and nodes["studio.pause"]["enabled"]==(phase in (2,3)),"MIDI visible transport state")
    if phase in (2,3):
        require(values["741"]>0 and values["0"]>0,"MIDI worker did not advance")
        if step=="cue_playing": require(12*RATE <= values["0"] < 24*RATE,"MIDI cue event position")
        else: require(values["0"]<12*RATE,"MIDI initial hold exceeded bounded scenario")
    else:
        require(values["0"]==(10*RATE if step=="cue_applied" else 0),"MIDI unexpected automatic position")
    if step not in TRACE_KINDS:
        require(row.get("trace_probe")==dict.fromkeys(("0","2","3","4","5","6","7"),-1)
                and row.get("trace") is None,"MIDI choice/Apply created a worker/device")


def verify(path,exe,bank,commit,*,require_main_window=False):
    path=Path(path)
    if path.name!="check.json": path/= "check.json"
    root=path.parent; report=parse_json(path.read_bytes())
    require(report.get("schema")==SCHEMA and re.fullmatch(r"[0-9a-f]{40}",commit)
            and report.get("commit")==commit and report.get("passed") is True
            and report.get("cleanup_errors")==[] and all(report.get(key) is False for key in FLAGS)
            and report.get("diagnostic_worker_only") is True,"MIDI proof scope/status")
    bound=origin(root,report,exe,bank,commit)
    require(not require_main_window or bound,"MIDI Portable requires main-window origin")
    require(report.get("worker_sha256")==digest(Path(exe).with_name("pianino-profile.exe").read_bytes())
            and report.get("fonts")==font_inventory(Path(exe).parent/"fonts")
            and report.get("loader_sha256")==digest((Path(exe).parent/"WebView2Loader.dll").read_bytes()),
            "MIDI exact companion/assets differ")
    if not bound:
        inputs=parse_json(checked(root,report["focused_inputs"]))
        require(inputs.get("fonts")==report["fonts"] and inputs.get("loader_sha256")==report["loader_sha256"],
                "MIDI focused prepared assets differ")
    require([r.get("file") for r in report.get("source_files",[])]==list(sources()),"MIDI source closure")
    for row in report["source_files"]:
        raw=(ROOT/row["file"]).read_bytes()
        require(len(raw)==row.get("bytes") and digest(raw)==row.get("sha256"),"MIDI source bytes: "+row["file"])
    require(checked(root,report.get("fixture",{}))==fixture_bytes()
            and report.get("fixture_after_sha256")==digest(fixture_bytes()),"MIDI synthetic source changed")
    owners=report.get("processes",[])
    require([r.get("label") for r in owners]==["document","restart","ordinary"]
            and [r.get("ci") for r in owners]==[True,True,False]
            and all(type(r.get("pid")) is int and r["pid"]>0 and type(r.get("hwnd")) is int and r["hwnd"]>0 for r in owners)
            and report.get("clean_exits")==3 and report.get("process_exits")==[
                dict(label=r["label"],pid=r["pid"],code=0) for r in owners],"MIDI owned process lifecycle")
    raw=checked(root,report.get("transcript",{})); lines=raw.splitlines(keepends=True)
    replies=[parse_json(line) for line in lines]; commands=report.get("commands",[])
    require(1<=len(commands)<=256 and len(replies)==len(commands)+1
            and replies[0]==dict(ready=True,apartment="MTA",api="System.Windows.Automation")
            and report.get("client")==replies[0] and report.get("client_exit")==0,"MIDI real UIA transcript")
    transient_snapshots=snapshot_attempts(commands,replies[1:])
    labels=set(); current=None; bindings=[]; command_owner={}; performed=[]; kept={}; label_index={}
    for index,row in enumerate(commands,1):
        label=row.get("label"); request=row.get("request",{}); reply=replies[index]; op=request.get("op")
        require(row.get("ordinal")==index and isinstance(label,str) and label not in labels
                and row.get("response_bytes")==len(lines[index]) and row.get("response_sha256")==digest(lines[index]),
                "MIDI UIA reply/ordinal binding")
        labels.add(label); label_index[label]=index
        require(op in {"bind","snapshot","invoke","toggle","keep","retained-invoke","retained-toggle","quit"},
                "MIDI unexpected action/injection")
        if label in NEGATIVE:
            require(reply.get("ok") is False and reply.get("error")==NEGATIVE[label],"MIDI stale/disabled action accepted")
        elif op=="snapshot": snapshot_reply(reply)
        else: require(reply.get("ok") is True,"MIDI action failed: "+label)
        if op=="bind":
            require(len(bindings)<3,"MIDI extra UIA binding")
            current=owners[len(bindings)]
            require(request.get("pid")==current["pid"] and request.get("hwnd")==current["hwnd"],"MIDI UIA owner binding")
            bindings.append(index)
        command_owner[index]=current
        if op=="snapshot":
            require(current is not None,"MIDI unbound snapshot")
            if reply.get("ok") is True: tree(reply["result"],current["pid"])
        elif op not in {"bind","quit"}:
            target=request.get("key") if op.startswith("retained-") else request.get("id")
            performed.append((label,op,target))
            if op=="keep":
                key=request.get("key"); value=reply["result"]
                require(key not in kept and value.get("automation_id")==target and value.get("process_id")==current["pid"],
                        "MIDI retained UIA owner")
                wanted="retained_toggle" if key=="port-channel" else "retained_invoke"
                require(value.get(wanted) is True,"MIDI live pattern was not captured")
                kept[key]=(index,value)
            if op.startswith("retained-"):
                require(target in kept and kept[target][0]<index,"MIDI action did not use a retained live pattern")
    require(tuple(performed)==actions() and len(bindings)==3 and commands[-1]["request"]=={"op":"quit"},
            "MIDI exact real action sequence")
    observations=report.get("observations",[])
    require([r.get("step") for r in observations]==list(STEPS),"MIDI observation coverage")
    captures=report.get("captures",[])
    require([r.get("step") for r in captures]==list(FRAMES),"MIDI frame coverage")
    by_capture={r["step"]:r for r in captures}; seen={}; traces={}; core=None
    for row in observations:
        step=row["step"]; owner=owners[2 if step=="ordinary_home" else 1 if step=="restart_pcm" else 0]
        command=row.get("command")
        require(type(command) is int and 1<=command<=len(commands) and command_owner[command]==owner
                and row.get("pid")==owner["pid"] and row.get("hwnd")==owner["hwnd"]
                and commands[command-1]["request"]=={"op":"snapshot"}
                and commands[command-1]["label"].startswith(step+"_snapshot_"),"MIDI observation snapshot/owner")
        nodes=tree(replies[command]["result"],owner["pid"]); view_contract(step,nodes,row); seen[step]=row
        require(row.get("settings")=={"exists":False},"MIDI route persisted as global audio setting")
        if step!="ordinary_home":
            state={k:row["values"][k] for k in ("37","38","39","42","70","695","697")}
            if core is None: core=state
            require(state==core,"MIDI output changed applied score/history")
        kind=TRACE_KINDS.get(step)
        if kind:
            trace=parse_json(checked(root,row.get("trace",{})))
            require(trace.get("step")==step and trace.get("command")==command
                    and trace.get("pid")==owner["pid"] and trace.get("hwnd")==owner["hwnd"]
                    and trace.get("values")==row.get("trace_probe"),"MIDI trace observation owner")
            traces[step]=trace_contract(trace,kind)
        if step in by_capture:
            capture=by_capture[step]
            require(capture.get("file")==step+".png" and capture.get("command")==command
                    and capture.get("pid")==owner["pid"] and capture.get("hwnd")==owner["hwnd"]
                    and (capture.get("width"),capture.get("height"))==SIZE and capture.get("dpi")==96
                    and capture.get("capture")=="WM_PRINTCLIENT/owned destination; exact submitted bytes",
                    "MIDI exact frame/state binding")
            _,_,rgb=png_pixels(checked(root,capture),SIZE)
            colors=len(set(zip(rgb[0::3],rgb[1::3],rgb[2::3])))
            require(colors>=8 and colors==capture.get("colors"),"MIDI blank frame")
    for before,after,action in (("port0_ready","stale_apply_safe","stale_pcm_apply"),
            ("port1_reset","stale_channel_safe","stale_port_channel"),
            ("stale_channel_safe","unsupported_safe","disabled_channel"),
            ("midi_cancelled","stale_cancelled_safe","stale_cancelled_apply")):
        left,right=seen[before],seen[after]
        require(left["command"]<label_index[action]<right["command"] and left["values"]==right["values"]
                and left["sound"]==right["sound"] and left["trace_probe"]==right["trace_probe"],
                "MIDI stale action mutated current work")
    for step, action in (("applied_no_start","actual_apply"),("playing","start"),("paused","pause"),
            ("resumed","resume"),("stopped","stop"),("cue_applied","cue_apply"),
            ("cue_playing","cue_start"),("cue_stopped","cue_stop"),("second_applied","other_apply"),
            ("second_playing","other_start"),("second_stopped","other_stop")):
        require(label_index[action]<seen[step]["command"],"MIDI state preceded explicit user action")
    run_ids={seen[step]["values"]["741"] for step in ("playing","paused","resumed","stopped")}
    require(len(run_ids)==1 and next(iter(run_ids))>0,"MIDI pause/resume replaced worker generation")
    require(seen["paused"]["values"]["0"]<=seen["resumed"]["values"]["0"],"MIDI resume lost source position")
    return dict(schema=SCHEMA,passed=True,commit=commit,exe_sha256=report["exe_sha256"],
        worker_sha256=report["worker_sha256"],bank_sha256=report["bank_sha256"],
        main_window_bound=bound,origin=report["origin"],observations=len(observations),
        commands=len(commands),frames=len(captures),clean_exits=3,trace_messages=traces,
        transient_snapshot_reads=transient_snapshots,
        diagnostic_worker_only=True,physical_midi=False,physical_sound=False,
        receipt_sha256=digest(path.read_bytes()))


def negative_controls(path,exe,bank,commit):
    path=Path(path)
    if path.name!="check.json": path/="check.json"
    verify(path,exe,bank,commit); report=parse_json(path.read_bytes())
    files=[report["fixture"],report["transcript"],*report["captures"],
           report["parent_proof"] if report["main_window_bound"] else report["focused_inputs"]]
    files += [row["trace"] for row in report["observations"] if row.get("trace")]
    mutations=("physical_claim","wrong_owner","wrong_capture","wrong_worker")
    with tempfile.TemporaryDirectory(prefix="pianino-midi-negative-") as directory:
        root=Path(directory)
        for row in files: (root/row["file"]).write_bytes(checked(path.parent,row))
        for mode in mutations:
            changed=copy.deepcopy(report)
            if mode=="physical_claim": changed["physical_midi"]=True
            elif mode=="wrong_owner": changed["observations"][0]["hwnd"]+=1
            elif mode=="wrong_capture": changed["captures"][0]["step"]="port0_ready"
            else: changed["worker_sha256"]="0"*64
            (root/"check.json").write_text(json.dumps(changed),encoding="utf-8")
            try: verify(root,exe,bank,commit)
            except (ValueError,AssertionError,KeyError): pass
            else: raise ValueError("MIDI reader accepted negative control: "+mode)
    return list(mutations)


def self_test():
    value=dict(schema=TRACE_SCHEMA,method="owned HWND readonly 0x8169",diagnostic=True,
        physical=False,values={"0":len(MESSAGES["stopped"]),"2":1,"3":0,"4":0,"5":0,"6":1,"7":PORTS[0]},
        messages=MESSAGES["stopped"],end_probe=-1)
    trace_contract(value,"stopped")
    for mode in ("messages","source","cleanup","same_name_identity"):
        bad=copy.deepcopy(value)
        if mode=="messages": bad["messages"][19]=packed((0xb1,0,0))[0]
        elif mode=="source": bad["values"]["5"]=1
        elif mode=="cleanup": bad["values"]["3"]=1
        else: bad["values"]["7"]=PORTS[1]
        try: trace_contract(bad,"stopped")
        except (ValueError,AssertionError): pass
        else: raise ValueError("MIDI trace negative accepted: "+mode)
    def read(at,group="picker",**args):
        return dict(label=f"{group}_snapshot_{at}",request=dict(op="snapshot",**args))
    good=dict(ok=True,result={})
    retired=dict(ok=False,error=STALE,hresult=STALE_HRESULT)
    action=dict(label="choose",request=dict(op="invoke",id="sound.output.select"))
    require(snapshot_attempts([read(0),read(1),action],[retired,good,dict(ok=True)])==1,
            "MIDI bounded read retry positive control")
    require(snapshot_attempts([read(0),read(1)],[good,good])==0,
            "MIDI unsettled but successful read positive control")
    cases={
        "never_completed":([read(0)],[retired]),
        "crosses_action":([read(0),action],[retired,dict(ok=True)]),
        "crosses_read":([read(0),read(0,"other")],[retired,good]),
        "wrong_error":([read(0),read(1)],[dict(retired,error="System.InvalidOperationException"),good]),
        "wrong_hresult":([read(0),read(1)],[dict(retired,hresult=-1),good]),
        "failed_result":([read(0),read(1)],[dict(retired,result={}),good]),
        "missing_result":([read(0)],[dict(ok=True)]),
        "skipped_attempt":([read(0),read(2)],[retired,good]),
        "exceeds_bound":([read(at) for at in range(SNAPSHOT_ATTEMPTS+1)],
                         [retired]*SNAPSHOT_ATTEMPTS+[good]),
        "reused_group":([read(0),action,read(0)],[good,dict(ok=True),good]),
        "extra_arguments":([read(0,id="sound.output.next")],[good]),
    }
    for mode,(commands,replies) in cases.items():
        try: snapshot_attempts(commands,replies)
        except (ValueError,AssertionError): pass
        else: raise ValueError("MIDI snapshot negative accepted: "+mode)
    return dict(schema=SCHEMA,self_test=True,rejected=4+len(cases),
                snapshot_rejections=len(cases),fixture_bytes=len(fixture_bytes()))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths",nargs="*"); parser.add_argument("--self-test",action="store_true")
    parser.add_argument("--negative-controls",action="store_true")
    parser.add_argument("--require-main-window",action="store_true"); args=parser.parse_args()
    if args.self_test:
        require(not args.paths,"MIDI self-test takes no PE paths"); result=self_test()
    else:
        require(len(args.paths)==4,"usage: midi_output_receipt.py ROOTDIR EXE BANK COMMIT")
        result=verify(*args.paths,require_main_window=args.require_main_window)
        if args.negative_controls: result["negative_controls"]=negative_controls(*args.paths)
    print(json.dumps(result,ensure_ascii=False))


if __name__=="__main__": main()
