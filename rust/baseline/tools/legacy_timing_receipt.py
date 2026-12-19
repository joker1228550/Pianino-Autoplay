"""Read bounded native legacy-text timing evidence without executing the PE.

The reader independently checks the new envelope, rule/manual bits and the
last-good MIDI clock. Synthetic reader controls are never native acceptance.
"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import re
import struct

from accessibility_receipt import parse_json, require, tree
from browser_receipt import png_pixels
from preparation_settings_receipt import legacy_bytes

ROOT = Path(__file__).resolve().parents[3]
SCHEMA = "pianino.legacy-timing.native.v1"
SUBDIR = "legacy-timing"
PANEL_CLASS = "Pianino.Neon.Legacy.Timing"
PANEL_CAPTION = "Pianino Studio · Паузы и темп старого текста"
PROFILE_ON = b"PNTIME1\0\x01"
CORRUPT = b"future timing schema\n"
SENTINEL = b"owned legacy timing writer\n"
REVIEW_ON = legacy_bytes().replace(b"ApplyTempoToCustomization=absent\n",
                                  b"ApplyTempoToCustomization=review:true\n")
TEXT = "q;w,r:s"
SOURCE = ("Version: 3.0\nDELAYS\n5\n \n20\n,\n100\n:\n0\n;\n55\n@\n77\n"
          "CUSTOM NOTES\n0\nSPEEDS\n55\n95\nNOTES\n0\n" + TEXT).encode()
CHARACTERS = " ,:;?@"
OLD_PAUSES = {"32":[20,0], "44":[100,0], "58":[0,0], "59":[55,0], "63":[-1,-1], "64":[77,0]}
NUDGED_PAUSES = {**OLD_PAUSES, "44":[110,1], "58":[0,1], "59":[61,1]}
NEW_PAUSES = {**NUDGED_PAUSES, "63":[120,1]}
KEYS = (0,30,43,160,161,162,163,164,165,170,175,760,761,762,763,764,765,766,767,768,769,772,774,775)
LABELS = (*range(201,208), *range(1101,1121))
BUTTONS = tuple(range(1106,1117)) + (1120,)
BOUNDS = {1106:[344,314,316,34],1107:[344,360,154,34],1108:[508,360,152,34],
          1109:[20,126,148,34],1110:[178,126,148,34],1111:[344,126,154,34],1112:[508,126,152,34],
          1113:[20,172,640,28],1114:[20,484,176,38],1115:[508,484,152,38],1116:[344,484,154,38],1120:[206,484,128,38]}
BUTTON_TEXT = {1106:"Записать в таблицу",1107:"Удалить паузу",1108:"Удалить все",1109:"Темп ниже",
               1110:"Темп выше",1111:"Паузы длиннее",1112:"Паузы короче",
               1113:"Изменять паузы ; : , вместе с общим темпом",1114:"Прежний выбор",
               1115:"Применить",1116:"Отмена",1120:"Сброс выбора"}
STEPS = ("source_ready","legacy_open","cancel_ready","cancel_nudged","cancelled","invalid_ready",
         "invalid_normal","review_imported","rules_nudged","pause_added","save_refused","rules_applied",
         "panel_closed","text_appended","undo_text","undo_rules","redo_rules","redo_text","draft_saved",
         "text_applied","applied_saved","valid_restart","invalid_saved","invalid_restart",
         "corrupt_ready","corrupt_refused","corrupt_cancelled","midi_source")
FRAMES = {"legacy-editor.png":("legacy_open",880,520),"legacy-rules-draft.png":("pause_added",680,590),
          "legacy-rules-applied.png":("rules_applied",680,590),"legacy-editor-restored.png":("valid_restart",880,520),
          "legacy-invalid-draft.png":("invalid_restart",880,520),"legacy-corrupt-settings.png":("corrupt_ready",680,590)}
FILES = ("source.autoplay","review-on.v1","writer.v1","saved-on.v1","draft-save.pianino",
         "applied-save.pianino","invalid-save.pianino","corrupt-before.v1","corrupt-after.v1","source-after.autoplay")
SOURCE_FILES = (
    *("rust/crates/neon/src/" + name for name in (
        "main.rs","lib.rs","win.rs","legacy_timing_settings.rs","legacy_timing_settings/tests.rs",
        "desktop_settings/disk.rs","legacy_settings.rs","text_commands.rs","notes.rs","notes/loading.rs",
        "notes/pad.rs","notes/pad/history.rs","notes/pad/syntax.rs","notes/pad/accessibility.rs",
        "notes/writing.rs","notes/writing/timing.rs","notes/writing/timing/tests.rs",
        "notes/writing/composition.rs","notes/writing/recovery.rs","recovery.rs","recovery/preview.rs","session.rs",
        "win/legacy_timing.rs","win/native_checkboxes.rs","win/writing.rs","win/source.rs","win/document.rs",
        "win/document/loading.rs","win/versions.rs","win/accessibility.rs","win/accessibility/scene.rs",
        "win/accessibility/actions.rs","win/accessibility/provider.rs","win/accessibility/provider/text.rs",
        "canvas/source.rs","canvas/source/notation.rs","accessibility.rs","accessibility/text.rs")),
    *("rust/crates/midi/src/" + name for name in (
        "lib.rs","legacy.rs","legacy/text.rs","legacy/json.rs","legacy/timing.rs","legacy/timing/codec.rs",
        "notation.rs","legacy_stream.rs","project_file.rs","project_file/writing.rs","project_file/layers.rs")),
    *("rust/baseline/tools/" + name for name in (
        "legacy_timing_window.py","legacy_timing_receipt.py","legacy_timing_tests.py",
        "desktop_settings_window.py","desktop_settings_receipt.py","browser_window.py","browser_receipt.py",
        "recognition_window.py","accessibility_window.py","accessibility_receipt.py","accessibility_fixture.py",
        "accessibility_client.cs","accessibility_client.ps1","preparation_settings_receipt.py","check_window.ps1")),
    ".github/scripts/rust_candidate_receipt.py",
)


def checked(root, row, maximum=8*1024*1024):
    require(isinstance(row,dict),"timing file descriptor missing")
    name=row.get("file")
    require(isinstance(name,str) and re.fullmatch(r"[A-Za-z0-9_.-]+",name) and name not in (".",".."),"unsafe timing path")
    path=root/name
    require(path.is_file() and not path.is_symlink() and 0<path.stat().st_size<=maximum,"missing/large timing file: "+name)
    raw=path.read_bytes()
    require(type(row.get("bytes")) is int and row["bytes"]==len(raw) and row.get("sha256")==sha256(raw).hexdigest(),
            "timing file identity: "+name)
    return raw


def integer_map(value, keys, context):
    require(isinstance(value,dict) and set(value)=={str(k) for k in keys} and all(type(v) is int for v in value.values()),
            "timing integer shape: "+context)


def subset(value, expected, context):
    require(all(value.get(str(k))==v for k,v in expected.items()),"timing state differs: "+context)


def signed_payload(raw, minimum):
    require(minimum<=len(raw)<=8*1024*1024 and sha256(raw[:-32]).digest()==raw[-32:],"timing envelope checksum/length")
    return raw[:-32]


def rules_blob(raw):
    require(len(raw)>=24 and raw[:4]==b"LRT1","timing rule schema")
    normal,fast,hold,count,mappings=struct.unpack_from("<5I",raw,4)
    require(1<=normal<=3600000 and 1<=fast<=3600000 and 1<=hold<=10000 and count<=65536 and mappings<=512
            and len(raw)==24+7*count+4*mappings,"timing rule bounds")
    pauses=[]
    for index in range(count):
        code,ms,manual=struct.unpack_from("<HIB",raw,24+7*index)
        require(code not in (0,9,10,13,91,93,123,125) and not 0xd800<=code<=0xdfff
                and ms<=3600000 and manual<=1 and (not pauses or pauses[-1][0]<code),"timing rule entry")
        pauses.append([code,ms,manual])
    pairs=[]
    for index in range(mappings):
        source,target=struct.unpack_from("<HH",raw,24+7*count+4*index)
        require(not 0xd800<=source<=0xdfff and not 0xd800<=target<=0xdfff
                and (not pairs or pairs[-1][0]<source),"timing mapping entry")
        pairs.append([source,target])
    return dict(normal=normal,fast=fast,hold=hold,pauses=pauses,mappings=pairs)


def single_project(raw):
    payload=signed_payload(raw,92)
    require(payload[:8]==b"PNPROJ01" and payload[8:12] in (b"MIDI",b"NOTE"),"timing nested project schema")
    plan,name_len,source_len,edits=struct.unpack_from("<4I",payload,12)
    require(plan==1 and 0<name_len<=1024 and edits==0 and len(payload)==60+name_len+source_len,"timing nested project bounds")
    name=payload[60:60+name_len].decode("utf-8")
    source=payload[60+name_len:]
    require(name=="source.autoplay" and sha256(source).digest()==payload[28:60],"timing original source identity")
    return payload[8:12],source


def performance(raw):
    kind,data=single_project(raw)
    require(kind==b"MIDI" and len(data)>=22 and data[:14]==b"MThd\0\0\0\x06\0\0\0\x01\x61\xa8"
            and data[14:18]==b"MTrk" and struct.unpack_from(">I",data,18)[0]==len(data)-22,"timing PNTR track header")
    pos,tick,tempo,notes,tag,ended=22,0,None,[],False,False
    active={}
    def vlq():
        nonlocal pos
        value=0
        for _ in range(4):
            require(pos<len(data),"timing truncated MIDI delta")
            byte=data[pos]; pos+=1
            value=value*128+(byte&127)
            if byte<128:
                return value
        raise ValueError("timing MIDI delta too long")
    while pos<len(data):
        tick+=vlq()
        require(pos<len(data),"timing truncated MIDI event")
        status=data[pos]; pos+=1
        if status==255:
            require(pos<len(data),"timing MIDI meta missing")
            meta=data[pos]; pos+=1
            length=vlq()
            require(pos+length<=len(data),"timing MIDI meta length")
            value=data[pos:pos+length]; pos+=length
            if meta==0x51:
                require(tick==0 and value==b"\x07\xa1\x20" and tempo is None,"timing MIDI clock changed")
                tempo=500000
            elif meta==0x7f:
                require(tick==0 and value.startswith(b"\x7dPNTR01") and not tag,"timing PNTR identity")
                require(value[7:]==b"\0\x01"*10,"timing PNTR note track identities")
                tag=True
            elif meta==0x2f:
                require(length==0 and pos==len(data) and not active,"timing MIDI unfinished notes")
                ended=True
            else:
                raise ValueError("unexpected timing MIDI metadata")
        else:
            require(status>>4 in (8,9) and pos+2<=len(data),"timing MIDI channel event")
            pitch,velocity=data[pos:pos+2]; pos+=2
            require(pitch<128 and velocity<128,"timing MIDI note range")
            key=(status&15,pitch)
            if status>>4==9 and velocity:
                require(key not in active,"timing overlapping MIDI key")
                active[key]=tick
            else:
                require(key in active and tick>active[key],"timing MIDI release differs")
                notes.append((pitch,active.pop(key)*20,tick*20))
    require(ended and tag and tempo==500000,"timing active clock/PNTR missing")
    return dict(duration_us=tick*20,notes=notes)


def decode_project(raw):
    payload=signed_payload(raw,108)
    require(payload[:8]==b"PNPROJ07" and payload[8:12]==b"LTXT","timing editable dialect missing")
    flags,source_len,active_len,text_len=struct.unpack_from("<4I",payload,12)
    anchor,caret,top,rules_len=struct.unpack_from("<4I",payload,60)
    require(flags<=1 and 0<source_len<=4*1024*1024 and active_len<=4*1024*1024 and text_len<=2000000
            and len(payload)==76+source_len+active_len+text_len+rules_len,"timing draft bounds")
    source=payload[76:76+source_len]
    start=76+source_len
    active=payload[start:start+active_len]
    text=payload[start+active_len:start+active_len+text_len].decode("utf-8")
    require(anchor<=text_len and caret<=text_len and top<=len(text),"timing draft view bounds")
    text.encode()[:anchor].decode(); text.encode()[:caret].decode()
    require(payload[28:60]==source[28:60]==sha256(SOURCE).digest(),"timing immutable original digest lost")
    kind,original=single_project(source)
    require(kind==b"NOTE" and original==SOURCE,"timing original bytes changed")
    return dict(text=text,resume=flags==1,anchor=anchor,caret=caret,top=top,
                rules=rules_blob(payload[-rules_len:]),source=source,active=active)


def expected_rules():
    return dict(normal=60,fast=104,hold=25,mappings=[],
                pauses=[[int(code),*pair] for code,pair in NEW_PAUSES.items()])


def verify_files(root, files):
    require(isinstance(files,list) and [row.get("file") for row in files]==list(FILES),"timing retained file coverage")
    data={row["file"]:checked(root,row) for row in files}
    for name,raw in {"source.autoplay":SOURCE,"source-after.autoplay":SOURCE,"review-on.v1":REVIEW_ON,
                     "writer.v1":SENTINEL,"saved-on.v1":PROFILE_ON,"corrupt-before.v1":CORRUPT,"corrupt-after.v1":CORRUPT}.items():
        require(data[name]==raw,"timing retained bytes differ: "+name)
    draft,applied,invalid=(decode_project(data[name]) for name in ("draft-save.pianino","applied-save.pianino","invalid-save.pianino"))
    for value in (draft,applied,invalid):
        require(value["resume"] and value["rules"]==expected_rules(),"timing saved rules/manual bits lost")
    require(draft["text"]==applied["text"]==TEXT+"q" and invalid["text"]==TEXT+"q[","timing saved text differs")
    require(not draft["active"] and applied["active"] and invalid["active"]==applied["active"],"timing last-good performance replaced")
    require(draft["source"]==applied["source"]==invalid["source"],"timing immutable source changed")
    song=performance(applied["active"])
    require(song["duration_us"]==471000 and len(song["notes"])==5
            and [n[1] for n in song["notes"]]==[0,121000,291000,351000,411000]
            and all(end-start==25000 for _,start,end in song["notes"]),"timing active performance clock differs")
    return data


def panel_values(normal=55, fast=95, count=5, manual=0, draft=0, saved=0, dirty=0, error=0, applied=0, valid=1):
    return dict(zip(map(str,range(1,13)),(1,valid,normal,fast,count,manual,draft,saved,dirty,error,applied,96)))


PANELS = {
    "cancel_ready":(panel_values(),OLD_PAUSES),
    "cancel_nudged":(panel_values(60,104),OLD_PAUSES),
    "invalid_ready":(panel_values(),OLD_PAUSES),
    "invalid_normal":(panel_values(error=1),OLD_PAUSES),
    "review_imported":(panel_values(draft=1,dirty=1),OLD_PAUSES),
    "rules_nudged":(panel_values(60,104,5,3,1,0,1),NUDGED_PAUSES),
    "pause_added":(panel_values(60,104,6,4,1,0,1),NEW_PAUSES),
    "save_refused":(panel_values(60,104,6,4,1,0,1,error=1),NEW_PAUSES),
    "rules_applied":(panel_values(60,104,6,4,1,1,0,applied=1),NEW_PAUSES),
    "corrupt_ready":(panel_values(60,104,6,4,-1,-1,error=1,valid=0),NEW_PAUSES),
    "corrupt_refused":(panel_values(60,104,6,4,-1,-1,error=1,valid=0),NEW_PAUSES),
}


def expected_editor(step):
    none=step in ("source_ready","text_applied","midi_source")
    changed=STEPS.index(step)>=STEPS.index("rules_applied") and step!="undo_rules"
    pauses=NEW_PAUSES if changed else OLD_PAUSES
    textlen=9 if step in ("invalid_saved","invalid_restart","corrupt_ready","corrupt_refused","corrupt_cancelled") else (
        8 if step in ("text_appended","redo_text","draft_saved","applied_saved","valid_restart") else 7)
    history=step in ("rules_applied","panel_closed","text_appended","undo_text","redo_rules","redo_text","draft_saved","invalid_saved")
    redo=step in ("undo_text","undo_rules","redo_rules")
    saved=step not in ("rules_applied","panel_closed","text_appended","undo_text","redo_rules","redo_text")
    error=int(textlen==9)
    duration=471000 if STEPS.index(step)>=STEPS.index("applied_saved") else 375000
    profile=-1 if step.startswith("corrupt_") or step=="midi_source" else int(STEPS.index(step)>=STEPS.index("rules_applied"))
    expected={0:0,30:1,43:0,160:int(not none),760:int(none and step!="midi_source"),774:profile}
    if none:
        expected.update({key:-1 for key in (761,762,763,764,765,766,767,768,769,772,775)})
    else:
        expected.update({162:textlen,170:0,175:0,761:1,762:60 if changed else 55,763:104 if changed else 95,
                         764:25,765:6 if changed else 5,766:4 if changed else 0,767:int(history),768:int(redo),
                         769:int(saved),772:duration,775:error,164:8 if error else -1})
    return expected,({str(ord(c)):[-1,-1] for c in CHARACTERS} if none else pauses)


def verify_states(rows):
    for step in STEPS:
        row=rows[step]
        expected,pauses=expected_editor(step)
        subset(row["values"],expected,step)
        require(row.get("pauses")==pauses,"timing live pause rules differ: "+step)
        profile=(sha256(CORRUPT).hexdigest() if expected[774]==-1 else sha256(PROFILE_ON).hexdigest() if expected[774] else None)
        require(row.get("profile_sha256")==profile,"timing preference publication differs: "+step)
        require(row.get("source_sha256")==sha256(SOURCE).hexdigest(),"timing original file changed: "+step)
        require(row.get("writer_sha256")== (sha256(SENTINEL).hexdigest() if step=="save_refused" else None),
                "timing conflicting writer lost: "+step)
        if step in PANELS:
            values,pause_table=PANELS[step]
            require(row["panel"]["values"]==values and row["panel"]["pauses"]==pause_table,"timing candidate differs: "+step)
    require(rows["valid_restart"]["ms"]>rows["applied_saved"]["ms"] and rows["invalid_restart"]["ms"]>rows["invalid_saved"]["ms"],
            "timing restarts missing")


def panel_state(row, owner):
    panel=row.get("panel")
    values,_=PANELS[row["step"]]
    corrupt=values["2"]==0
    require(isinstance(panel,dict) and type(panel.get("hwnd")) is int and panel["hwnd"]>0 and panel["hwnd"]!=owner["hwnd"]
            and panel.get("pid")==owner["pid"] and panel.get("owner_hwnd")==owner["hwnd"],"timing native panel ownership")
    require(panel.get("class")==PANEL_CLASS and panel.get("caption")==PANEL_CAPTION and panel.get("client")==[680,590]
            and panel.get("dpi")==96 and panel.get("visible") is True and panel.get("owner_enabled") is False,"timing modal geometry")
    integer_map(panel.get("values"),range(1,13),"panel")
    labels=panel.get("labels")
    require(isinstance(labels,dict) and set(labels)==set(map(str,LABELS))
            and all(isinstance(v,str) and len(v)<=4096 for v in labels.values()),"timing native labels missing")
    require(all(labels[str(key)]==label for key,label in BUTTON_TEXT.items())
            and labels["1101"]==("0" if row["step"]=="invalid_normal" else str(values["3"]))
            and labels["1102"]==str(values["4"]) and "Удержание: 25 мс" in labels["1119"],"timing visible rules/labels differ")
    require(panel.get("child_pids")=={str(i):owner["pid"] for i in LABELS}
            and panel.get("bounds")=={str(i):value for i,value in BOUNDS.items()},"timing control ownership/placement")
    handles=panel.get("child_hwnds",{})
    require(set(handles)==set(map(str,LABELS)) and len(set(handles.values()))==len(LABELS)
            and all(type(v) is int and v>0 and v not in (owner["hwnd"],panel["hwnd"]) for v in handles.values()),"timing child handles missing")
    # Opening selects the first existing pause; after SET the new '?' row
    # is selected. All valid snapshots therefore have an enabled Remove.
    enabled={str(i):(i==1116 or not corrupt) for i in BUTTONS}
    require(panel.get("enabled")==enabled and panel.get("check")==max(0,values["7"])
            and panel.get("style",0)&15==3,"timing native control enabled/check state")
    if row["step"]=="save_refused":
        require("legacy-timing-settings.v1.writing" in labels["1117"],"timing writer refusal not visible")
    if corrupt:
        require("повреждён" in labels["1117"] and "оставлен без изменений" in labels["1118"],"timing corrupt profile refusal not visible")


def expected_actions(rows, owners):
    actions=[]
    def call(label,op,**args):
        request=dict(op=op,**args)
        if op in ("invoke","focus","set-value"):
            request.setdefault("text",""); request.setdefault("number",0)
        actions.append((label,request))
    def bind(label,process):
        call(label,"bind",hwnd=owners[process]["hwnd"],pid=owners[process]["pid"])
    def invoke(label,identity):
        call(label,"invoke",id=identity)
    def observe(step):
        call(step+"_checkbox","node",id="1113")
    def open_panel(step):
        invoke(step+"_open","source.text.timing")
        call(step+"_bind","bind-native-settings",hwnd=rows[step]["panel"]["hwnd"],pid=rows[step]["pid"])
        observe(step)
    def close_panel(label,process="ordinary"):
        invoke(label+"_cancel","1116"); bind(label+"_main",process)
    bind("bind_ordinary","ordinary")
    invoke("source_open","studio.source")
    call("legacy_entry","node",id="source.action.legacy-text")
    invoke("legacy_edit","source.action.legacy-text")
    call("timing_entry","node",id="source.text.timing")
    open_panel("cancel_ready")
    invoke("cancel_nudge","1109"); observe("cancel_nudged"); close_panel("cancel")
    open_panel("invalid_ready")
    call("invalid_zero","set-value",id="1101",text="0")
    invoke("invalid_apply","1115"); observe("invalid_normal")
    call("normal_restore","set-value",id="1101",text="55")
    invoke("review_import","1114"); observe("review_imported")
    invoke("rules_slower","1109"); observe("rules_nudged")
    call("pause_character","set-value",id="1104",text="?")
    call("pause_milliseconds","set-value",id="1105",text="120")
    invoke("pause_set","1106"); observe("pause_added")
    invoke("writer_apply","1115"); observe("save_refused")
    invoke("rules_commit","1115"); observe("rules_applied"); close_panel("applied")
    call("append_note_focus","focus",id="source.text")
    for label,ident in (("undo_text_action","undo"),("undo_rules_action","undo"),("redo_rules_action","redo"),
                        ("redo_text_action","redo"),("draft_save_as","save-as"),("text_apply","apply")):
        invoke(label,"source.text."+ident)
    invoke("active_save","source.action.save")
    invoke("active_reopen","source.action.legacy-text")
    invoke("active_resume_save","source.text.save")
    bind("bind_valid_restart","valid_restart")
    call("append_invalid_focus","focus",id="source.text")
    invoke("invalid_draft_save","source.text.save")
    bind("bind_invalid_restart","invalid_restart")
    open_panel("corrupt_ready")
    invoke("corrupt_apply_refused","1115"); observe("corrupt_refused"); close_panel("corrupt","invalid_restart")
    bind("bind_midi","midi")
    invoke("midi_source_open","studio.source")
    call("midi_source_tree","snapshot")
    call("client_quit","quit")
    return actions


def verify_transcript(root,report,rows,owners):
    raw=checked(root,report.get("transcript"))
    lines=raw.splitlines(keepends=True)
    replies=[parse_json(line) for line in lines]
    ready=dict(ready=True,apartment="MTA",api="System.Windows.Automation")
    require(replies and replies[0]==ready and report.get("client")==ready,"timing MTA client missing")
    commands=report.get("commands")
    expected=expected_actions(rows,owners)
    require(isinstance(commands,list) and len(commands)==len(expected)<=256 and len(lines)==len(commands)+1,"timing UIA command count")
    by_label={}
    for ordinal,(command,(label,request)) in enumerate(zip(commands,expected),1):
        require(command.get("ordinal")==ordinal and command.get("label")==label and command.get("request")==request
                and command.get("response_bytes")==len(lines[ordinal])
                and command.get("response_sha256")==sha256(lines[ordinal]).hexdigest(),"timing UIA action/transcript identity: "+label)
        response=replies[ordinal]
        if label=="corrupt_apply_refused":
            require(response.get("ok") is False and response.get("hresult")==-2147220992,"timing corrupt disabled Apply accepted")
        else:
            require(response.get("ok") is True,"timing UIA command failed: "+label)
        by_label[label]=(ordinal,response)
    require(report.get("client_exit")==0,"timing UIA client exit")
    for step in PANELS:
        row=rows[step]
        ordinal,response=by_label[step+"_checkbox"]
        node=response.get("result",{})
        panel=row["panel"]
        origin=panel.get("client_origin")
        require(type(row.get("uia_command")) is int and row["uia_command"]==ordinal
                and node.get("automation_id")=="1113" and node.get("process_id")==row["pid"]
                and node.get("framework")=="Win32" and node.get("control_type")==50002
                and node.get("name")==BUTTON_TEXT[1113] and node.get("toggle")==panel["check"]
                and node.get("enabled")==panel["enabled"]["1113"] and 10015 in node.get("patterns",[]),"timing UIA native checkbox binding")
        require(isinstance(origin,list) and len(origin)==2 and all(type(v) is int for v in origin)
                and node.get("bounds")==[origin[0]+20,origin[1]+172,640,28],"timing UIA checkbox geometry")
    for label,identity in (("legacy_entry","source.action.legacy-text"),("timing_entry","source.text.timing")):
        node=by_label[label][1].get("result",{})
        require(node.get("automation_id")==identity and node.get("process_id")==owners["ordinary"]["pid"]
                and node.get("enabled") is True and 10000 in node.get("patterns",[]),"timing explicit accessible entry missing")
    nodes=tree(by_label["midi_source_tree"][1].get("result"),owners["midi"]["pid"])
    require("source.action.legacy-text" not in nodes and "source.text.timing" not in nodes,"timing editor offered for MIDI")
    keyboard=report.get("keyboard")
    require(keyboard==[dict(label="append_note",process="ordinary",pid=owners["ordinary"]["pid"],hwnd=owners["ordinary"]["hwnd"],
                           messages=[[0x100,0x23],[0x101,0x23],[0x102,ord("q")]],physical=False),
                       dict(label="append_invalid",process="valid_restart",pid=owners["valid_restart"]["pid"],hwnd=owners["valid_restart"]["hwnd"],
                           messages=[[0x100,0x23],[0x101,0x23],[0x102,ord("[")]],physical=False)],"timing owned text input differs")


def verify(path,exe,commit):
    path=Path(path)
    root=path.parent if path.name=="check.json" else path if path.name==SUBDIR else path/SUBDIR
    receipt=root/"check.json"
    require(receipt.is_file() and not receipt.is_symlink() and receipt.stat().st_size<=1024*1024,"timing receipt missing/large")
    report=parse_json(receipt.read_bytes())
    require(report.get("schema")==SCHEMA and report.get("commit")==commit and re.fullmatch(r"[0-9a-f]{40}",commit),"timing source identity")
    require(report.get("exe_sha256")==sha256(Path(exe).read_bytes()).hexdigest(),"timing EXE identity")
    main_raw=(root.parent/"window-check.json").read_bytes()
    main=parse_json(main_raw)
    require(report.get("main_window_bound") is True and report.get("main_window_sha256")==sha256(main_raw).hexdigest()
            and main.get("schema")=="pianino.m1.window.v1" and main.get("passed") is True and main.get("closed_cleanly") is True
            and all(report.get(k)==main.get(k) for k in ("commit","exe_sha256","bank_sha256","midi_sha256")),"timing parent build/acceptance missing")
    require(report.get("passed") is True and report.get("clean_exits")==4 and report.get("fixture_clocked_output") is True,"timing scenario incomplete")
    for field in ("physical_input","physical_sound","physical_game","narrator_manual","production_acceptance","diagnostic_only","live_recommendation_claim"):
        require(report.get(field) is False,"timing claim exceeds bounded scope: "+field)
    sources=report.get("source_files")
    require(isinstance(sources,list) and [row.get("file") for row in sources]==list(SOURCE_FILES),"timing source closure differs")
    for row in sources:
        require(row.get("sha256")==sha256((ROOT/row["file"]).read_bytes()).hexdigest(),"timing frozen source changed: "+row["file"])
    processes=report.get("processes")
    require(isinstance(processes,list) and [p.get("label") for p in processes]==["ordinary","valid_restart","invalid_restart","midi"]
            and len({p.get("pid") for p in processes})==4 and all(type(p.get("pid")) is int and p["pid"]>0
            and type(p.get("hwnd")) is int and p["hwnd"]>0 for p in processes),"timing owned launches missing")
    require(report.get("process_exits")==[dict(label=p["label"],pid=p["pid"],code=0) for p in processes],"timing clean exit evidence")
    owners={p["label"]:p for p in processes}
    verify_files(root,report.get("files"))
    observations=report.get("observations")
    require(isinstance(observations,list) and [row.get("step") for row in observations]==list(STEPS),"timing observation order/coverage")
    rows={row["step"]:row for row in observations}
    previous=-1
    for row in observations:
        step=row["step"]
        label=("midi" if step=="midi_source" else "invalid_restart" if STEPS.index(step)>=STEPS.index("invalid_restart")
               else "valid_restart" if STEPS.index(step)>=STEPS.index("valid_restart") else "ordinary")
        owner=owners[label]
        require(row.get("process")==label and row.get("pid")==owner["pid"] and row.get("hwnd")==owner["hwnd"],"timing observation owner")
        require(type(row.get("ms")) is int and previous<=row["ms"]<180000,"timing observation clock")
        previous=row["ms"]
        integer_map(row.get("values"),KEYS,step)
        require(row.get("owner_enabled") is (step not in PANELS),"timing modal owner state")
        if step in PANELS:
            panel_state(row,owner)
        else:
            require(row.get("panel") is None,"unexpected timing panel")
    verify_states(rows)
    verify_transcript(root,report,rows,owners)
    captures=report.get("captures")
    require(isinstance(captures,list) and [row.get("file") for row in captures]==list(FRAMES),"timing capture coverage")
    for capture in captures:
        step,width,height=FRAMES[capture["file"]]
        row=rows[step]
        hwnd=row["panel"]["hwnd"] if row["panel"] else row["hwnd"]
        require(capture.get("step")==step and capture.get("pid")==row["pid"] and capture.get("hwnd")==hwnd
                and capture.get("width")==width and capture.get("height")==height and capture.get("dpi")==96,"timing frame provenance")
        method="PrintWindow/owned native legacy timing" if row["panel"] else "WM_PRINTCLIENT/owned destination; exact submitted bytes"
        require(capture.get("capture")==method,"timing capture method")
        _,_,rgb=png_pixels(checked(root,capture),frame_size=(width,height))
        colors=Counter(zip(rgb[0::3],rgb[1::3],rgb[2::3]))
        require(len(colors)>=16 and sum(v for c,v in colors.items() if max(c)>150)>=100,"timing native frame blank")
    require(len({row["sha256"] for row in captures})==len(FRAMES),"timing reused screenshot")
    return dict(passed=True,commit=commit,native_acceptance=True,main_window_bound=True,
                receipt_sha256=sha256(receipt.read_bytes()).hexdigest(),source_files=len(sources),observations=len(observations),
                commands=len(report["commands"]),captures=len(captures),clean_exits=4,original_duration_us=375000,active_duration_us=471000,
                chronological_undo=True,manual_markers=True,last_good_preserved=True,restart_no_autoplay=True,midi_excluded=True,
                fixture_clocked_output=True,physical_sound=False,physical_game=False,production_acceptance=False,live_recommendation_claim=False)
