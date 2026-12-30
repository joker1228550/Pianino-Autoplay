"""Bounded Windows proof of C37's resolved profile root; all inputs synthetic."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import zipfile

from accessibility_window import Client
from accessibility_receipt import tree
from browser_window import MAIN_CLASS, Win32
from portable_stock import stage_portable
from profile_plan import fingerprint, keys_from, native_receipt, require, revision_receipt, settings, snapshot
from profile_disk import switch_report

COMMIT = "67439cc93580345b33eae0310b2e44b0c9aeaaeb"
SHA = sys.argv[3] if len(sys.argv) == 4 else ""
OLD_COMMIT = "f7ecca91c717f003b5c0638248eb210764de7540"
TITLE = "\u0412\u0442\u043e\u0440\u043e\u0439"
ZERO = "0" * 64

def digest(data):
    return sha256(data).hexdigest()

def command(args, expected):
    p = subprocess.run([str(x) for x in args], capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=35)
    require(p.returncode == expected, f"CLI exit {p.returncode}, expected {expected}\n{p.stdout[-2400:]}\n{p.stderr[-400:]}")
    return p.stdout

def portable_case(archive, output):
    require(digest(archive.read_bytes()) == SHA, "wrong C37 Portable archive")
    expected_blobs = {"t08-tail.autoplay":"bc87d73163cdfbc68bc8068e89b0554e3abb0fc2",
                      "t05-streams.autoplay":"15ad5c78d51a3567fe243e3e1b38e440fabfc4ac"}
    scores=[]
    for name, blob in expected_blobs.items():
        path=f"HEAD:rust/fixtures/{name}"
        require(subprocess.check_output(["git","rev-parse",path]).decode().strip()==blob,
                "fixture does not match the exact C37 source blob")
        scores.append(subprocess.check_output(["git","show",path]))
    A,B,C,D = (f"{n:032x}" for n in range(1,5))
    receipt = {"schema": "pianino.c37-active-profile-roots.v1", "commit": COMMIT,
               "portable_sha256": SHA, "passed": False, "commands": [],
               "normal_launch": False, "legacy_exact_exe_run": False,
               "legacy_source_commit": OLD_COMMIT, "legacy_launcher_contract": "App/UserData",
               "fixture": "exact C37 legacy_library.rs index(false), workspace() and synthetic t08-tail/t05-streams"}
    with tempfile.TemporaryDirectory(prefix="pnc37-") as slot:
        work = Path(slot).resolve()
        application = work / "Extracted C37"
        stage_portable(archive, application, COMMIT)
        second_application = work / "Re-extracted C37"
        stage_portable(archive, second_application, COMMIT)
        require("в %LOCALAPPDATA%\\PianinoStudio\\NeonPreview." in (application/"README_RU.txt").read_text(encoding="utf-8"),"shipped data-root contract is missing")
        cli = application / "pianino-profile.exe"
        exe = application / "Pianino_Studio.exe"
        receipt["exe_sha256"] = digest(exe.read_bytes())
        old = work / "Legacy package"
        app = old / "App"
        legacy = app / "UserData"
        library = legacy / "playlist"
        library.mkdir(parents=True)
        (app / "portable.mode").write_bytes(b"")
        for ident, data in zip((A,B), scores):
            (library / f"{ident}.autoplay").write_bytes(data)
        legacy_settings = legacy / "settings.json"
        history = {"StartHotkey":"F2","PauseHotkey":"F3","StopHotkey":"F4",
                   "PauseHotkeyMigrationVersion31710":"1"}
        legacy_settings.write_bytes(settings("3.18.7.0", history))
        # Exact existing C37 unit fixture from legacy_library.rs index(false)
        # and workspace(), with no changed identity, title, member, or data.
        index = {"Version":1,"LegacyImported":True,"Repeat":"None","Shuffle":False,"Entries":[
            {"Id":A,"FileName":A+".autoplay","Title":"Первый","ContentHash":digest(scores[0]),
             "Tags":["тема"],"IsFavourite":True,"HasCover":False,"Source":"C:/Music/private-path.mid"},
            {"Id":B,"FileName":B+".autoplay","Title":"Второй","ContentHash":digest(scores[1])}],"Trash":[]}
        workspace = {"Version":1,"Collections":[{"Id":C,"Name":"Сцена","EntryIds":[B,A]},
                     {"Id":D,"Name":"Пауза","EntryIds":[]}],"Queue":[A]}
        (library / "library.json").write_text(json.dumps(index,ensure_ascii=False),encoding="utf-8")
        (library / "workspace.json").write_text(json.dumps(workspace,ensure_ascii=False),encoding="utf-8")
        (legacy / "workspace/metadata/covers").mkdir(parents=True)
        local = work / "Legacy local"
        local.mkdir()
        (local / "PianinoAutoplay").mkdir()
        (local / "PianinoAutoplay" / "sentinel").write_bytes(b"older root")
        planned_root = work / "Unpublished profile"
        candidate = work / "Candidate"
        alternative = work / "Alternate"
        legacy_before = snapshot(old)
        historical_before = snapshot(local)
        args = [cli, app, local, "--profile", legacy, "--plan", planned_root]
        planned = command(args, 0)
        require(keys_from(planned) == [113,114,115], "legacy default transport diverged")
        plan = fingerprint(planned)
        old_marker = revision_receipt(command([*args,"--stage",candidate,plan],0),candidate)
        command([*args,"--stage",candidate,plan],3)
        require(snapshot(old) == legacy_before and snapshot(local) == historical_before and not planned_root.exists(),
                "stage touched the legacy or unpublished active root")
        history.update(StartHotkey="F6",PauseHotkey="F4",StopHotkey="F3")
        variant = work / "Synthetic variant only"
        variant.mkdir()
        variant_settings = variant / "settings.json"
        variant_settings.write_bytes(settings("3.18.7.0", history))
        args_b = [cli,app,local,"--profile",legacy,"--settings",variant,"--plan",planned_root]
        planned_b = command(args_b,0)
        require(keys_from(planned_b) == [117,115,114], "legacy custom transport diverged")
        rev_b = revision_receipt(command([*args_b,"--stage",alternative,fingerprint(planned_b)],0),alternative)
        score_a,score_b = scores
        for origin in [candidate,alternative]:
            with zipfile.ZipFile(origin / "library.pianino.zip") as z:
                scores = [z.read(n) for n in z.namelist() if n != "library.json"]
                require(z.read(f"songs/{A}.autoplay")==score_a and z.read(f"songs/{B}.autoplay")==score_b,
                        "publisher did not preserve exact synthetic music bytes")
        lab = work / "Switch lab"
        command([cli,"--init-switch-lab",lab],0)
        a,b = (lab/"revisions"/n for n in ("rev-a","rev-b"))
        ha = native_receipt(command([cli,"--materialize-library",candidate,old_marker,a],0),a)
        hb = native_receipt(command([cli,"--materialize-library",alternative,rev_b,b],0),b)
        a_tag,b_tag = "rev-a:"+ha,"rev-b:"+hb
        staged_before = snapshot(lab/"revisions")
        h1 = switch_report(command([cli,"--switch-lab",lab,"rev-a",ha,ZERO],0),1,a_tag,"-")
        h2 = switch_report(command([cli,"--switch-lab",lab,"rev-b",hb,h1],0),2,b_tag,a_tag)
        command([cli,"--switch-status",lab,h1],3)
        h3 = switch_report(command([cli,"--rollback-lab",lab,h2],0),3,a_tag,b_tag)
        read = work/"Immutable copy"
        prepared = work/"Active copy"
        for dest in (read,prepared):
            command([cli,"--prepare-selected-start",lab,h3,dest],0)
        root = prepared/"PianinoStudio/NeonPreview"
        control = read/"PianinoStudio/NeonPreview"
        require(snapshot(root).keys() == snapshot(control).keys(), "initial copy paths differ")
        portable_profile_before = snapshot(application)
        second_package_before = snapshot(second_application)
        historical = prepared/"PianinoAutoplay"
        historical.mkdir()
        (historical/"previous.txt").write_text("old independent root",encoding="utf-8")
        standard_legacy = prepared/"PianinoStudio/playlist"
        standard_legacy.mkdir()
        (standard_legacy/"previous.txt").write_text("legacy standard",encoding="utf-8")
        prior = {"reference":snapshot(read),"immutable":snapshot(lab/"revisions"),
                 "portable_package":portable_profile_before,"legacy_portable":legacy_before,
                 "legacy_local":historical_before,"legacy_classic":snapshot(historical),
                 "legacy_standard":snapshot(standard_legacy),"variant":snapshot(variant)}
        index_path = root/"Music/music.pnlib"
        previous_index = index_path.read_bytes()
        uia = Win32()
        env = {key:value for key,value in os.environ.items() if not key.upper().startswith("PIANINO_")}
        env.update(LOCALAPPDATA=str(prepared),APPDATA=str(prepared))
        process = subprocess.Popen([str(exe)],cwd=application,env=env)
        helper = None
        def wait(operation,description,seconds=15):
            due = time.monotonic()+seconds
            while time.monotonic()<due:
                require(process.poll() is None,"C37 exited before " + description)
                result=operation()
                if result:
                    return result
                time.sleep(.08)
            raise ValueError("C37 timed out: " + description)
        try:
            window, = wait(lambda:uia.find(process,MAIN_CLASS),"normal window")
            terminal = root/"Diagnostics/runtime"
            wait(lambda:list(terminal.glob("*.pndiag")),"actual default diagnostics root")
            # No synthetic CI metrics or location overrides; ordinary registered provider.
            helper=Client(output,receipt,startup_timeout=30)
            helper.call("bind owned C37", "bind", hwnd=int(window),pid=process.pid)
            def scene(label):
                return tree(helper.call(label,"snapshot")["result"],process.pid)
            require("home.music" in scene("ordinary home"),"prepared copy did not start empty")
            helper.call("open actual Music", "invoke",id="home.music")
            nodes=wait(lambda: (n if "library.action.favorite" in (n:=scene("migrated library")) else None),
                       "migrated library")
            song, = [k for k,n in nodes.items() if k.startswith("library.song.") and n.get("name")==TITLE]
            require(nodes[song]["help"].endswith("; Композиция"),"owned second song was already favorite")
            helper.call("select actual migrated row","select",id=song)
            nodes=scene("selected migrated row")
            require(nodes["library.action.favorite"].get("enabled") is True,"favorite edit not available")
            helper.call("write owned fixture favorite","invoke",id="library.action.favorite")
            wait(lambda:index_path.read_bytes()!=previous_index,"persistent index edit")
            require(index_path.read_bytes().startswith(b"PNMUSIC"),"active index not ordinary library")
            wait(lambda: scene("written favorite state").get(song,{}).get("help","").endswith("; Избранное"),"visible Favorite after commit")
            helper.finish()
            helper=None
            uia.message(window,0x0010)
            require(process.wait(timeout=15)==0,"C37 ordinary close failed")
            journals=list(terminal.glob("*.pndiag"))
            require(journals and journals[0].read_bytes()[:8] in (b"PNDIAG01",b"PNDIAG02"),
                    "invalid actual profile journal")
        finally:
            if helper is not None:
                helper.cleanup()
            if process.poll() is None:
                process.kill()
                process.wait(timeout=10)
        persisted = index_path.read_bytes()
        first_journals = {p.name for p in terminal.glob("*.pndiag")}
        first_pid = process.pid
        # The ordinary shipped launcher is the EXE, not a local-profile
        # wrapper. Re-extracting to a different EXE folder must still use
        # the same Windows user data root; do not claim folder isolation.
        second_exe = second_application / "Pianino_Studio.exe"
        require(digest(second_exe.read_bytes()) == receipt["exe_sha256"],"reopened EXE identity differs")
        process = subprocess.Popen([str(second_exe)],cwd=second_application,env=env)
        restart_proof = dict(commands=[], schema="pianino.restart-favorite.v1")
        reopen_dir = output/"restart"
        reopen_dir.mkdir()
        try:
            second_window, = wait(lambda:uia.find(process,MAIN_CLASS),"reopened normal window")
            wait(lambda:{p.name for p in terminal.glob("*.pndiag")} - first_journals,"new journal in same active root")
            helper=Client(reopen_dir,restart_proof,startup_timeout=30)
            helper.call("bind reopened C37","bind",hwnd=int(second_window),pid=process.pid)
            require("home.music" in scene("same-root ordinary home"),"reopen did not start idle")
            helper.call("reopen actual Music","invoke",id="home.music")
            nodes=wait(lambda:(n if song in (n:=scene("reopened migrated row")) else None),"same migrated song")
            require(nodes[song]["name"]==TITLE and nodes[song]["help"].endswith("; Избранное"),"Favorite did not survive real second process")
            require(index_path.read_bytes()==persisted,"readback modified persisted index")
            helper.finish()
            helper=None
            uia.message(second_window,0x0010)
            require(process.wait(timeout=15)==0,"C37 reopened close failed")
        finally:
            if helper is not None:
                helper.cleanup()
            if process.poll() is None:
                process.kill()
                process.wait(timeout=10)
        require(index_path.read_bytes()==persisted,"second exit changed persisted index")
        require(snapshot(second_application)==second_package_before,"reopened executable folder received writes")
        restart_proof.update(passed=True, first_pid=first_pid, second_pid=process.pid,
                             favorite_persisted=True, same_index_unchanged=True)
        receipt["restart"]=restart_proof
        receipt["launch_contract"]="direct EXE, same LOCALAPPDATA shares profile across extraction folders"
        receipt["folder_placement_isolation"]=False
        require(prior=={"reference":snapshot(read),"immutable":snapshot(lab/"revisions"),
                        "portable_package":snapshot(application),"legacy_portable":snapshot(old),
                        "legacy_local":snapshot(local),"legacy_classic":snapshot(historical),
                        "legacy_standard":snapshot(standard_legacy),"variant":snapshot(variant)},
                "normal write crossed a legacy or immutable root")
        require(snapshot(lab/"revisions")==staged_before,"switch or rollback rewrote revisions")
        receipt.update(passed=True, normal_launch=True, package_unchanged=True,
                       legacy_and_reference_roots_unchanged=True, migrated_library_row_seen=True,
                       application_index_written=True, init_and_restart_scope="two ordinary launches, different EXE directories, same isolated Windows profile",
                       current_root="LOCALAPPDATA/PianinoStudio/NeonPreview",
                       write_path="Music/music.pnlib", runtime_path="Diagnostics/runtime",
                       rollback_head=h3, legacy_variants=["F2/F3/F4","F6/F4/F3"],
                       original_project_hashes=[digest(score_a),digest(score_b)], active_index_before=digest(previous_index),
                       active_index_after=digest(index_path.read_bytes()))
    return receipt

if __name__=="__main__":
    archive,output=(Path(p).resolve() for p in sys.argv[1:3])
    require(len(sys.argv)==4 and len(SHA)==64 and all(c in "0123456789abcdef" for c in SHA),"externally pinned Portable hash required")
    output.mkdir()
    proof=portable_case(archive,output)
    (output/"check.json").write_text(json.dumps(proof,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print("C37_NATIVE_ACTIVE_ROOTS_PASS",proof["exe_sha256"])
