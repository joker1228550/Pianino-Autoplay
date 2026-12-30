"""Independent offline readback of exact retained C37 M0 artifact; never run a PE."""
import hashlib,json,stat,sys,zipfile
from pathlib import Path,PurePosixPath
from browser_receipt import png_pixels,require
from portable_zip_receipt import verify,negative_controls,portable_input
COMMIT="67439cc93580345b33eae0310b2e44b0c9aeaaeb"
OUTER="39a615f7711dccbd3515d7c36d362be19fcdaff52d33531565ce29025f09ec45"
PORTABLE="6d9f237141156bb93d461f1b6ea279ba2ff4a313966bf261f6cd8cd6a3186e38"
EXE="8219e39b926fa49e350d28143b093f757e1fb2e739e2d86883fe42cc199fa66e"
INVENTORY="2946b1a1c2ce10d7e04ca0ef2d09a0b5f447e48265b207f626e1fda007038201"
def digest(raw):return hashlib.sha256(raw).hexdigest()
def sha(p):return digest(p.read_bytes())
def read(p):return json.loads(p.read_text(encoding="utf-8-sig"))
def one(root,pattern,parent=None):
    paths=[p for p in root.rglob(pattern) if p.is_file() and (parent is None or p.parent.name==parent)]
    require(len(paths)==1,"retained member not unique: "+pattern)
    return paths[0]
def member(root,path):
    require(isinstance(path,str) and path and "\\" not in path and ":" not in path,"relative member")
    rel=PurePosixPath(path)
    require(not rel.is_absolute() and all(x not in ("",".","..") for x in rel.parts),"relative member")
    p=root.joinpath(*rel.parts)
    require(p.is_file() and not p.is_symlink(),"retained member absent")
    return p
def manual(root):
    p=one(root,"check.json","manual-feedback");m=read(p);base=p.parent
    require(m["schema"]=="pianino.manual-feedback.native.v1" and m["passed"] is True and m["commit"]==COMMIT
        and m["portable_sha256"]==PORTABLE and m["exe_sha256"]==EXE
        and all(m[k] is False for k in ("physical_audio","physical_game","physical_input"))
        and m["modeless_selectors_verified"] is True and m["clean_exits"]>=2,"manual feedback binding/unsupported claim")
    captures=m["captures"]
    names={"ready-seek","compact-library","compact-library-handoff.png","compact-filtered-switch.png",
        "library-home-return.png","library-home-source.png","acapella-settings","acapella-window"}
    require(len(captures)==len(names) and {x["file"] for x in captures}==names,"manual expected capture set")
    requests={x["file"]:x for x in m["capture_requests"]}
    require(set(requests)==names and len(m["capture_requests"])==len(names),"manual capture requests")
    for c in captures:
        raw=member(base,c["file"]).read_bytes()
        require(digest(raw)==c["sha256"],"manual frame hash")
        require(400<=c["width"]<=4096 and 300<=c["height"]<=2160,"manual bounded frame")
        w,h,rgb=png_pixels(raw,(c["width"],c["height"]))
        require((w,h)==(c["width"],c["height"]) and c["dpi"]==96 and len(set(zip(rgb[0::3],rgb[1::3],rgb[2::3])))==c["colors"]>=8,"manual frame geometry/colors")
        r=requests[c["file"]]
        require(r["completed"] is True and r["native_result"]==1 and r["message"]==0x815a and r["requests"]==1
                and all(type(r[k]) is int and r[k]>0 for k in ("pid","hwnd","tid")),"manual native capture completion")
    for f in m["files"]:
        p=member(base,f["file"]);require(p.stat().st_size==f["bytes"] and sha(p)==f["sha256"],"manual retained file binding")
    subs={"seek_pointer":"seek-pointer","compact_library_handoff":"compact-library-handoff",
          "compact_filtered_switch":"compact-filtered-switch","library_entry_focus":"library-entry-focus",
          "compact_uia":"compact-uia"}
    # Sub-proof folders are located by the unique retained transcript digest,
    # not inferred from human-facing names.
    all_transcripts=list(base.rglob("accessibility-client-transcript.jsonl"))
    commands=0
    for key,folder in [(None,None),*subs.items()]:
        e=m if key is None else m[key]
        if key=="compact_uia":
            require(e["schema"]=="pianino.compact-uia.owner-barriers.v1" and len(e["barriers"])==12
                and e["library_before_sha256"]==e["library_after_cancel_sha256"]
                and e["saved_title"]=="Проверка A 🎹" and e["restored_title"]==e["original_title"]
                and e["final_state"][0]==e["final_state"][2]==0
                and e["final_state"][3]==e["selected_song"] and e["final_state"][4]==e["loaded_song"],"compact UIA actual owner barriers")
            for b in e["barriers"]:
                require(1<=b["command"]<=len(e["commands"]) and e["commands"][b["command"]-1]["label"]==b["label"]
                    and len(b["before"])==len(b["after"])==5 and b["before"][4]==b["after"][4]==e["loaded_song"],"compact barrier transcript binding")
        elif key is not None:require(e["passed"] is True,"manual subproof not passed: "+key)
        binding=e["transcript"]; paths=[p for p in all_transcripts if p.stat().st_size==binding["bytes"] and sha(p)==binding["sha256"]]
        require(len(paths)==1,"manual exact transcript absent/nonunique")
        lines=paths[0].read_bytes().splitlines(keepends=True)
        c=e["commands"]
        require(len(lines)==len(c)+1 and json.loads(lines[0]).get("ready") is True and e["client_exit"]==0,"manual client lifecycle")
        for i,(row,raw) in enumerate(zip(c,lines[1:]),1):
            require(row["ordinal"]==i and row["response_bytes"]==len(raw) and row["response_sha256"]==digest(raw),"manual actual command/reply identity")
            require(type(json.loads(raw).get("ok")) is bool,"manual reply shape")
        commands+=len(c)
    observations={x["step"] for x in m["observations"]}
    required={"ready seek","keyboard seek","keyboard seek back","Home seek","End seek","restore middle seek","paused seek",
        "right library switches songs","compact menu keyboard and click isolation","compact real UIA text, precise seek and modal isolation",
        "cancel direct P09 and ordinary same-song retry","mp3 start voice and target","UIA fractional seek","UIA exact end","UIA zero"}
    require(required<=observations,"manual required observation set")
    for o in m["observations"]:
        if o["step"]=="mp3 start voice and target":require(o["voice"]>0 and o["start"]>0 and o["voice"]!=o["start"],"manual voice/start key conflict")
    return dict(receipt_sha256=sha(one(root,"check.json","manual-feedback")),captures=len(captures),
        observations=len(m["observations"]),commands=commands,clean_exits=m["clean_exits"],
        physical_accepted=False)
def main():
    outer=Path(sys.argv[1]);root=Path(sys.argv[2]);root.mkdir()
    require(outer.stat().st_size==88458966 and sha(outer)==OUTER,"outer artifact bytes")
    with zipfile.ZipFile(outer) as z:
        infos=z.infolist();names=[i.filename for i in infos]
        require(len(names)==len(set(names)) and sum(i.file_size for i in infos)<2**31,"ZIP count/expansion")
        for i in infos:
            p=PurePosixPath(i.filename)
            require(not p.is_absolute() and all(x not in ("",".","..") for x in p.parts)
              and "\\" not in i.filename and ":" not in i.filename and not i.flag_bits&1
              and not stat.S_ISLNK(i.external_attr>>16),"unsafe retained path")
        require(z.testzip() is None,"outer CRC")
        z.extractall(root)
    archive=one(root,"Pianino_Studio_3.18.7_Rust_Portable.zip")
    require(archive.stat().st_size==30850722 and sha(archive)==PORTABLE,"inner Portable bytes")
    with zipfile.ZipFile(archive) as z:
        require(z.testzip() is None and len(z.infolist())==15,"inner CRC/inventory")
        require(digest(z.read("Pianino_Studio.exe"))==EXE,"inner PE hash")
    value=portable_input(archive,COMMIT)
    require(value.inventory_sha256==INVENTORY,"manifest inventory hash")
    proof=one(root,"check.json","portable-zip")
    receipt=verify(proof,archive,COMMIT)
    require(receipt["passed"] and receipt["exe_sha256"]==EXE and receipt["native_processes"]==receipt["clean_exits"]==2,"retained native proof")
    stock=read(one(root,"portable-stock.json"))
    require(stock["commit"]==COMMIT and stock["portable_sha256"]==PORTABLE and stock["schema"]=="pianino.stock-import.v1"
        and stock["checked_zip"]==stock["checked_folder"]==stock["checked_rust_folder"]==128
        and stock["formats"]=={"3.2":98,"3.0":22,"2.2c":8}
        and stock["overwrite_refused"] is True and stock["tamper_refused"] is True
        and stock["music_redistributed"] is False and stock["physical_playback_verified"] is False and stock["release_accepted"] is False,"128 stock receipt")
    negative=negative_controls(proof,archive,COMMIT)
    print(json.dumps(dict(core_readback=True,outer_entries=len(infos),outer_sha256=OUTER,portable_sha256=PORTABLE,
      inner_entries=15,exe_sha256=EXE,inventory_sha256=INVENTORY,native_receipt=receipt["receipt_sha256"],
      negative_controls=len(negative),stock=128),sort_keys=True),flush=True)
    print(json.dumps(dict(commit=COMMIT,artifact_id=18265712678,outer_sha256=OUTER,outer_entries=len(infos),outer_crc=True,
      portable_sha256=PORTABLE,inner_crc=True,inner_entries=15,exe_sha256=EXE,inventory_sha256=INVENTORY,
      native_receipt=receipt["receipt_sha256"],native_processes=2,negative_controls=len(negative),
      stock=128,stock_formats=stock["formats"],manual=manual(root),production_acceptance=False),sort_keys=True))
if __name__=="__main__":main()
