#!/usr/bin/env python3
"""Unsigned staging packages from one pinned, successful native candidate.
Never sign, upload to Drive, change any feed, or apply an update on this host.
"""
import base64
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import zipfile

VERSION = "3.18.7.0"
REPO = "joker1228550/Pianino-Autoplay"
COMMIT = "f7ecca91c717f003b5c0638248eb210764de7540"
RUN = 48888743154
ARTIFACT = 16579116123
EVIDENCE_SHA = "2ce7ffb4e5f12fb402bd33a31384d8321aacdb5000b105316451fd48426aef21"
EVIDENCE_SIZE = 58484140
TREE = "0a8b1616f51b79963863b196d41e4084b274f76728786f52c0f69063b36b0909"
PREDECESSOR_TREE = "e891561c8d86f8bfa36eacbf51dcd4cf2b9ae5b30d126ccf055ecb886f2fa9df"
BASE_FULL_URL = "https://drive.google.com/uc?export=download&id=1jR-jTCelUInvaJo9OUTS3duIxOvyGM68"
BASE_FULL_SHA = "aa25b6fc747239fd2d80e59cf3b6782c5746bd342a48ceeab7c8f4ae0a685811"
BASE_FULL_SIZE = 28174596
BASE_APP = "706c5bc593980bcba7b4f47b2771e11ad33e211bed45bb9ee5c8a6aea9b7b0d1"
BASE_HELPER = "4634235bed608f79c614bd198fab1abbd91fa1be41fcf29004870303f4cb355f"
CHANNEL_SHA = "0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9"
APP = "Tower Unite Instrument Autoplayer.exe"
HELPER = "Pianino.Updater.exe"
PRODUCTION = {
    "DarkUI.dll", "DarkUI.pdb", "Melanchall.DryWetMidi.dll",
    "Melanchall_DryWetMidi_Native32.dll", "Melanchall_DryWetMidi_Native64.dll",
    "Microsoft.Web.WebView2.Core.dll", "Microsoft.Web.WebView2.WinForms.dll",
    "Microsoft.Web.WebView2.Wpf.dll", "System.Buffers.dll", "System.Memory.dll",
    "System.Numerics.Vectors.dll", "System.Resources.Extensions.dll",
    "System.Runtime.CompilerServices.Unsafe.dll", APP, APP+".config",
    "Tower Unite Instrument Autoplayer.pdb", "WindowsInput.dll",
    "runtimes/win-arm64/native/WebView2Loader.dll",
    "runtimes/win-x64/native/WebView2Loader.dll",
    "runtimes/win-x86/native/WebView2Loader.dll",
    HELPER, HELPER+".config", "Pianino.Updater.pdb", "update-channel.json",
}
TESTS = {"Pianino.RegressionTests.exe", "Pianino.RegressionTests.exe.config", "Pianino.RegressionTests.pdb"}
RUNTIME = (PRODUCTION - {"update-channel.json"}) | TESTS
NEON = {"neon-ui3180", "neon-overlay3180", "neon-catalog3180"}
FOCUSED = {
    "focused-pause31710","focused-pause-ui31710","focused-manual31710",
    "focused-overlay31710","focused-manual-ui31710","focused-overlay-ui31710",
    "focused-playback","focused-tempo-consent","focused-preparation-ui",
    "focused-compact-startup","focused-usability","focused-preview-volume",
}
RETAINED = set("""
core queue-maintenance3175 runtime-size3175 runtime-maintenance3176 queue-ui3175
storage-core3174 playback-fixes3175 recognition-storage3175 playback-ui3175 audio-core3173
core3162 core3161 recognition audio-ui3173 diagnostics-ui3174 song-ui
preview-concurrency-repeat3172 studio-layout-stability3124 tempo-ui game-ui startup-ui
diagnostics-ui button-text3151 visible-startup3150
full-ui-OnlineCatalogGuiRegressionTests full-ui-PlaybackUiRegressionTests
full-ui-InterfaceAuditRegressionTests full-ui-FullWorkflowRegressionTests
full-ui-OnlineCatalogPreviewRegressionTests full-ui-CatalogAutomationGuiRegressionTests
full-ui-CatalogBrowsing310GuiRegressionTests full-ui-StudioHotkeyRegressionTests
full-ui-StudioBackgroundHotkeyRegressionTests full-ui-PlaylistGuiRegressionTests
full-ui-StudioResponsivenessGuiRegressionTests full-ui-DraftHistoryGuiRegressionTests
full-ui-NotationEditorGuiRegressionTests full-ui-StudioDocumentTransitionGuiRegressionTests
full-ui-MusicWorkspaceGuiRegressionTests full-ui-CollectionCatalog38GuiRegressionTests
full-ui-Workbench38GuiRegressionTests full-ui-MetadataCollections39GuiRegressionTests
full-ui-StudioGuide39GuiRegressionTests sources-ui sources-core painting settings-preview
playlist-view usability
""".split())
GATES = RETAINED | FOCUSED | NEON | {"performance-ui3187"}
HERE = Path(__file__).resolve().parent


def require(value, message):
    if not value:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read(data):
    return json.loads(data.decode("utf-8-sig"))


def json_bytes(data):
    return (json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True)+"\n").encode("utf-8")


def safe_name(name):
    parts = PurePosixPath(name).parts
    require(bool(parts) and not name.startswith("/") and not name.endswith("/")
            and "/".join(parts) == name and not any(p in (".", "..") for p in parts)
            and not any(c in name for c in ("\\",":","\0"))
            and all(not p.endswith((" ",".")) and not re.fullmatch(
                r"(?i)(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?",p) for p in parts),
            "Unsafe ZIP path")
    return name


def archive(data, count_limit, expanded_limit):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        items = z.infolist()
        require(0 < len(items) <= count_limit, "ZIP member limit")
        names = [safe_name(i.filename) for i in items]
        require(len(set(n.casefold() for n in names)) == len(names), "ZIP duplicate member")
        require(all(not i.is_dir() and not i.flag_bits & 1 and not stat.S_ISLNK(i.external_attr >> 16)
                    and i.file_size <= expanded_limit for i in items), "Unsafe ZIP member")
        require(sum(i.file_size for i in items) <= expanded_limit, "ZIP expansion limit")
        require(z.testzip() is None, "ZIP CRC")
        return {i.filename:z.read(i) for i in items}


def write_archive(path, files):
    with zipfile.ZipFile(path, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name,data in sorted(files.items()):
            info = zipfile.ZipInfo(safe_name(name), (1980,1,1,0,0,0))
            info.create_system,info.external_attr,info.compress_type = 3,0o100644<<16,zipfile.ZIP_DEFLATED
            z.writestr(info,data,compress_type=zipfile.ZIP_DEFLATED,compresslevel=9)
    require(archive(path.read_bytes(),len(files),256*1024*1024)==files, "ZIP roundtrip differs")


def gh_json(endpoint):
    return json.loads(subprocess.check_output(["gh","api",endpoint],timeout=45))


def fetch_evidence(root):
    endpoint = "repos/"+REPO
    run = gh_json(endpoint+"/actions/runs/"+str(RUN))
    require(run["head_sha"]==COMMIT and run["status"]=="completed" and run["conclusion"]=="success"
            and run["run_attempt"]==1 and run["head_branch"]=="implementation/neon-studio-20261207",
            "Pinned native run not successful")
    meta = gh_json(endpoint+"/actions/artifacts/"+str(ARTIFACT))
    require(meta["name"]=="pianino-native3187-"+str(RUN)+"-1" and not meta["expired"]
            and meta["workflow_run"]["id"]==RUN and meta["size_in_bytes"]==EVIDENCE_SIZE
            and meta["digest"]=="sha256:"+EVIDENCE_SHA, "Pinned artifact metadata differs")
    path=root/"native.zip"
    with path.open("xb") as f:
        subprocess.run(["gh","api",endpoint+"/actions/artifacts/"+str(ARTIFACT)+"/zip"],
                       stdout=f,check=True,timeout=180)
    data=path.read_bytes()
    require(len(data)==EVIDENCE_SIZE and sha(data)==EVIDENCE_SHA,"Pinned native artifact bytes differ")
    return archive(data,4096,512*1024*1024)


def verified_runtime(evidence):
    source_data=evidence["Evidence/source-identity.json"]
    source=read(source_data)
    require(source["candidate_version"]==VERSION and source["candidate_tree_sha256"]==TREE
            and source["predecessor_source_tree_sha256"]==PREDECESSOR_TREE
            and source["candidate_file_count"]==1017 and len(source["source_files_sha256"])==1017,
            "Source identity differs")
    build_data=evidence["Evidence/Build/build-identity.json"]
    build=read(build_data)
    require(build["schema"]=="pianino-native-build3180-v1" and build["passed"] is True
            and build["candidate_version"]==VERSION and build["deterministic_outputs_identical"] is True
            and build["candidate_tree_sha256"]==TREE and build["source_identity_sha256"]==sha(source_data),
            "Deterministic build receipt differs")
    builds=build["builds"]
    require(len(builds)==2 and builds[0]["outputs_sha256"]==builds[1]["outputs_sha256"]
            and builds[0]["packages_sha512"]==builds[1]["packages_sha512"]
            and all(b["restore"]["exit_code"]==b["build"]["exit_code"]==0 and
                    not b["restore"]["timed_out"] and not b["build"]["timed_out"] for b in builds),
            "Independent build closure differs")
    runtime_data=evidence["Evidence/Build/runtime-identity.json"]
    identity=read(runtime_data)
    require(identity["version"]==VERSION and identity["build_identity_sha256"]==sha(build_data)
            and set(identity["files"])==RUNTIME,"Runtime receipt differs")
    expected={}
    for name in RUNTIME:
        group="Updater" if name.startswith("Pianino.Updater.") else "Tests"
        expected[name]=builds[0]["outputs_sha256"][group+"/bin/Release/net48/"+name]
    require(identity["files"]==expected,"Runtime not bound to deterministic outputs")
    bundle=evidence["Delivery/Pianino_Studio_3.18.7_Native_Candidate_Runtime.zip"]
    receipt=read(evidence["Delivery/runtime-archive-identity.json"])
    require(receipt["sha256"]==sha(bundle) and receipt["bytes"]==len(bundle)
            and receipt["files"]==expected and receipt["publication_ready"] is False,
            "Runtime archive receipt differs")
    raw=archive(bundle,26,160*1024*1024)
    require(set(raw)=={"Runtime/"+n for n in RUNTIME} and
            all(sha(raw["Runtime/"+n])==h for n,h in expected.items()),"Runtime bytes differ")
    candidate=read(evidence["Evidence/candidate-report.json"])
    require(candidate["passed"] is True and candidate["version"]==VERSION
            and candidate["deterministic_build"] is True and candidate["publication_ready"] is False,
            "Candidate report differs")
    results={}
    for name in GATES:
        prefix="Evidence/Gates/"+name+"/"
        gate=read(evidence[prefix+"identity.json"])
        require(gate["name"]==name and gate["passed"] is True and gate["native_windows"] is True
                and gate["source_unchanged"] is True and gate["runtime_unchanged"] is True
                and gate["runtime_identity_sha256"]==sha(runtime_data) and gate["checks"]>0
                and gate["failures"]==0 and gate["required_screenshots_complete"] is True
                and gate["process"]["exit_code"]==0 and gate["process"]["timed_out"] is False
                and gate["process"]["log_sha256"]==sha(evidence[prefix+"run.log"]),
                "Gate evidence differs: "+name)
        require(all(sha(evidence[prefix+"artifacts/"+safe_name(n)])==h
                    for n,h in gate["screenshots_sha256"].items()),"Screenshot evidence differs: "+name)
        results[name]=gate["checks"]
    require(len(GATES)==65 and sum(results[n] for n in RETAINED)==20148
            and sum(results[n] for n in FOCUSED)==14010 and sum(results[n] for n in NEON)==222
            and results["performance-ui3187"]==178,"Pinned regression check totals differ")
    performance=read(evidence["Evidence/Gates/performance-ui3187/identity.json"])
    ui=read(evidence["Evidence/performance-ui-report.json"])
    require(ui["passed"] is True and ui["version"]==VERSION and ui["gates"]==[performance]
            and len(performance["screenshots_sha256"])==28 and ui["physical_ui"] is True
            and ui["controlled_hook_delivery"] is True and ui["controlled_monotonic_clock"] is True,
            "Performance window tests do not match the pinned evidence")
    compact_data=evidence["Evidence/Integrations/dettato-runtime3175/identity.json"]
    compact=read(compact_data)
    require(compact["passed"] is True and compact["native_windows"] is True
            and compact["isolated_fresh_runtime"] is True and compact["installed_cleanup_verified"] is True
            and compact["note_count"]>0 and candidate["production_model_fixture_verified"] is True,
            "Native recognition runtime evidence missing")
    core=evidence["Evidence/performance3187.log"]
    # Windows PowerShell 5.1 Tee-Object emits BOM-marked UTF-16LE.
    # Preserve the original evidence bytes and strictly decode their actual format.
    encoding="utf-16" if core.startswith((b"\xff\xfe",b"\xfe\xff")) else "utf-8-sig"
    log=core.decode(encoding).splitlines()
    require(sum(line.startswith("PASS ") for line in log)==187
            and [line for line in log if line.startswith("PERFORMANCE3187_CORE_PASS ")]==["PERFORMANCE3187_CORE_PASS 187"],
            "Standalone core evidence incomplete")
    integrations={i["name"]:i for i in candidate["integrations"]}
    require(set(integrations)=={"model3173","capture3173"} and integrations["model3173"]["status"]=="PASS"
            and integrations["capture3173"]["status"] in ("PASS","UNAVAILABLE"),"Integration receipt differs")
    return {n:raw["Runtime/"+n] for n in RUNTIME-TESTS}, {
        "runtime_archive_sha256":sha(bundle),"source_identity_sha256":sha(source_data),
        "build_identity_sha256":sha(build_data),"runtime_identity_sha256":sha(runtime_data),
        "performance_screenshots":len(performance["screenshots_sha256"]),
        "compact_runtime_identity_sha256":sha(compact_data),"compact_fixture_notes":compact["note_count"],
        "gates":results,"core_assertions":187,"capture_status":integrations["capture3173"]["status"],
    }


def baseline(root):
    # The retained downloader accepts only the pinned public file, with normal
    # confirmation if needed. No private authorization or stable feed write.
    helper=HERE.parent/"Release3182Upgrade"/"download_public3182.py"
    require(sha(helper.read_bytes())=="229b881a2122606ffa937f548dbbb674e20df0aeba75f2eb60aaeb2e71c181fe",
            "Retained public downloader differs")
    sys.path.insert(0,str(helper.parent))
    from download_public3182 import download
    for secret in ("GH_TOKEN","GITHUB_TOKEN"):
        os.environ.pop(secret,None)
    path=root/"published-3186.zip"
    download(BASE_FULL_URL,BASE_FULL_SHA,BASE_FULL_SIZE,path,root/"public-full-receipt.json","zip",64*1024*1024)
    data=path.read_bytes()
    require(len(data)==BASE_FULL_SIZE and sha(data)==BASE_FULL_SHA,"Published Full identity differs")
    previous=archive(data,196,256*1024*1024)
    prefix="Pianino_Studio_3.18.6_Neon/"
    require(len(previous)==196 and all(n.startswith(prefix) for n in previous),"Published Full membership differs")
    files={n[len(prefix):]:b for n,b in previous.items()}
    info=read(files.pop("package-info.json"))
    require(set(info["files_sha256"])==set(files) and len(files)==195 and
            all(sha(files[n])==h for n,h in info["files_sha256"].items()),"Published Full member hashes differ")
    require(sha(files["App/"+APP])==BASE_APP and sha(files["App/"+HELPER])==BASE_HELPER
            and sha(files["App/update-channel.json"])==CHANNEL_SHA
            and files["App/portable.mode"]==b"", "Published runtime/trust anchor differs")
    require(sum(n.startswith("App/playlist/") for n in files)==128 and
            all("App/"+n in files for n in PRODUCTION),"Published Full runtime/library differs")
    return files


def verify_pe_versions(root,runtime):
    # Inspect the exact candidate managed assemblies with the real Framework
    # metadata API, without running Pianino or changing user settings.
    for name in (APP,HELPER):
        path=root/name
        path.write_bytes(runtime[name])
        literal=str(path).replace("'","''")
        command="[Console]::WriteLine([Reflection.AssemblyName]::GetAssemblyName('"+literal+"').Version.ToString())"
        result=subprocess.run(["powershell.exe","-NoProfile","-NonInteractive","-EncodedCommand",
            base64.b64encode(command.encode("utf-16-le")).decode("ascii")],
            capture_output=True,text=True,timeout=30)
        require(result.returncode==0 and result.stdout.strip()==VERSION,"Managed version differs: "+name)


def assemble(root,out):
    evidence=fetch_evidence(root)
    runtime,proof=verified_runtime(evidence)
    verify_pe_versions(root,runtime)
    files=baseline(root)
    runtime["update-channel.json"]=files["App/update-channel.json"]
    require(set(runtime)==PRODUCTION and sha(runtime["update-channel.json"])==CHANNEL_SHA,
            "Production allowlist/trust anchor differs")
    manifest={"SchemaVersion":1,"Product":"PianinoStudio","Version":VERSION,"EntryPoint":APP,
        "Files":[{"Path":n,"Length":len(b),"Sha256":sha(b)} for n,b in sorted(runtime.items())]}
    update={"App/"+n:b for n,b in runtime.items()}
    update["update-manifest.json"]=json_bytes(manifest)
    update_path=out/"Pianino_Studio_3.18.7_Neon_Update_UNSIGNED.zip"
    write_archive(update_path,update)
    require(len(update)==25 and len(manifest["Files"])==24,"Update allowlist")
    # Keep every previously published non-runtime asset, including all 128
    # songs and licenses. Historical docs remain under their existing names;
    # the root readme identifies the new development candidate explicitly.
    old=dict(files)
    for n,b in runtime.items():
        files["App/"+n]=b
    notes=(HERE/"RELEASE_NOTES_RU.md").read_bytes()
    require("README_3.18.7_RU.md" not in files,"Release notes collision")
    files["README_3.18.7_RU.md"]=notes
    files["README_RU.txt"]=("Pianino Studio 3.18.7 — Neon Performance Edition\r\n"
        "Тестовая сборка без цифровой подписи. Для проверки используйте отдельную папку.\r\n"
        "Смотрите README_3.18.7_RU.md. Старые версионные документы оставлены как архив.\r\n"
        "Обновление и откат с подписью, физическая клавиатура и работа в игре требуют отдельной проверки.\r\n").encode("utf-8-sig")
    require(all(files[n]==b for n,b in old.items()
                if n not in {"App/"+p for p in PRODUCTION}|{"README_RU.txt"}),"Inherited files changed")
    require(all(files["App/"+n]==b for n,b in runtime.items())
            and sum(n.startswith("App/playlist/") for n in files)==128
            and files["App/portable.mode"]==b"","Full/Update or playlist mismatch")
    info={"schema":"pianino-package3187-unsigned-v1","version":VERSION,
        "native_commit":COMMIT,"native_run_id":RUN,"native_artifact_id":ARTIFACT,
        "native_artifact_sha256":EVIDENCE_SHA,"source_tree_sha256":TREE,
        "baseline_full_sha256":BASE_FULL_SHA,"application_sha256":sha(runtime[APP]),
        "updater_sha256":sha(runtime[HELPER]),"update_sha256":sha(update_path.read_bytes()),
        "playlist_count":128,"signed":False,"published":False,"publication_ready":False,
        "files_sha256":{n:sha(b) for n,b in sorted(files.items())}}
    files["package-info.json"]=json_bytes(info)
    full_path=out/"Pianino_Studio_3.18.7_Neon_Full_UNSIGNED.zip"
    prefix="Pianino_Studio_3.18.7_Neon/"
    write_archive(full_path,{prefix+n:b for n,b in files.items()})
    receipt=dict(info)
    receipt.pop("files_sha256")
    receipt.update(proof,passed=True,full_sha256=sha(full_path.read_bytes()),
        full_bytes=full_path.stat().st_size,full_members=len(files),
        update_bytes=update_path.stat().st_size,update_members=25,
        runtime_sha256={n:sha(b) for n,b in sorted(runtime.items())},
        baseline_playlist_unchanged=True,official_channel_unchanged=True,
        native_upgrade_verified=False,rollback_verified=False,visual_review_complete=False,
        actual_system_dpi125_verified=False,real_game_verified=False)
    (out/"package-receipt3187.json").write_bytes(json_bytes(receipt))
    print("UNSIGNED_PACKAGES_VERIFIED_NOT_PUBLISHED",json.dumps(receipt,ensure_ascii=False))


def main():
    require(sys.platform=="win32","Native Windows PE metadata check required")
    root=Path(os.environ["RUNNER_TEMP"])/"pianino-package3187-private"
    out=Path(os.environ["RUNNER_TEMP"])/"pianino-package3187"
    root.mkdir()
    out.mkdir()
    assemble(root,out)


if __name__=="__main__":
    main()
