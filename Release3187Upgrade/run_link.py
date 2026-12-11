"""Exact 3.18.7 closed-stage upgrade/rollback or credential-free compile preflight.
No production publication, signing, key access, or stable feed writes.
"""
import base64, hashlib, json, os, re, shutil, ssl, subprocess, sys, urllib.request, urllib.error, zipfile
from pathlib import Path, PurePosixPath
import xml.etree.ElementTree as ET
ROOT=Path(os.environ["RUNNER_TEMP"])/"pianino3187-link-private"
SAFE=Path(os.environ["RUNNER_TEMP"])/"pianino3187-link-safe"
ROOT.mkdir()
SAFE.mkdir()
report={"schema":"pianino3187-direct-link-native-v1","passed":False,"phase":"STAGE_LINK_REQUIRED","scenarios":[],
        "native_upgrade_verified":False,"rollback_verified":False,"production_direct_stage_transport_verified":False,
        "production_url_readback_verified":False,"publication_ready":False}
APP="Tower Unite Instrument Autoplayer.exe"
OLD_APP="41439c7cce848509b4f7c18fdbcc1846ad5c17a6c312103c4673cfd3511082f1"
OLD_HELPER="b8232b0c2e7e69f9d0b1764e71c2cd19c7ff73340bbf19a74dd1153643b72501"
BASE5_APP="7e4d5c50e00a24b87ee0b0290320ca31c692fc1ac6363b1098e2f6022e8ac773"
BASE5_HELPER="195b536afe5a2b2868d2665b387e72ce898a981861f89d2df410453ffc41e3e0"
NEW_APP="80484544b3c9df1cbb534e0373d271e762882157368a99ee2f6f98fd991e619b"
NEW_HELPER="add199f18ca8b37d940a10905c86d2af348b8a7ae482b1dc2f23757dc6bc2203"
CHANNEL_SHA="0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9"
VERSION="3.18.7.0"
BASE6_APP="706c5bc593980bcba7b4f47b2771e11ad33e211bed45bb9ee5c8a6aea9b7b0d1"
BASE6_HELPER="4634235bed608f79c614bd198fab1abbd91fa1be41fcf29004870303f4cb355f"
UPDATE_SHA="88b6aedda1ba4d76d0f896d1af69cd243d1dce1912e9831064bc34ae26344e4c"
UPDATE_BYTES=25053095
FULL_SHA="454549d8fcc4e439da385dedcfa5b9a7633b8435a3eb041847b9579c1665b64f"
PACKAGING_ARTIFACT=16568399567
COMPILE_ONLY=sys.argv[1:]==["--compile-only"]
require_args=COMPILE_ONLY or not sys.argv[1:]
report.update(version=VERSION,candidate_update_sha256=UPDATE_SHA,candidate_full_sha256=FULL_SHA,
              packaging_artifact_id=PACKAGING_ARTIFACT,compile_only=COMPILE_ONLY,compiled_baselines=[])
def require(v,msg):
    if not v: raise ValueError(msg)
def sha(b): return hashlib.sha256(b).hexdigest()
def digest(p): return sha(p.read_bytes())
def read(p): return json.loads(p.read_bytes().decode("utf-8-sig"))
def url(id): return "https://drive.google.com/uc?export=download&id="+id
pins={
 "baseline":("1xyCYtTBrpuEvNodaEEP08Vg7htckiR4m","1263c6598da9ab0297422c6f70bf2db81475f4b11c467978051aff44254c6385",28362297,"zip"),
 "old-package":("1RX9zVbqa4fINDLrNKbgDuVB0X7o5LsJQ","bdd9d714b2e40e2e173c39b1912d0aa76b5beebd364328fc60b76a0690f4f930",24950164,"zip"),
 "old-feed":("1ARqD4BboUAPH9Rlzw4F1vAG-gLJavfzc","fab038b4fd46081ed7b5c9b6a07fb3111236499faf7d06f191a758d4706e7d84",5442,"json"),
 "candidate":("10UUomEYrltW6JBdLUeFb9wwRZOSsQkJI","b813be761bd8899aa0cf380475a8b5fb595cc288087d24d7a05438acf4195ad7",24956045,"zip"),
 "full":("1JwXNenPl3yMq3-fCNqVJmKdCULZ38nX_","4c1911f7e661ed6da3758f6bb1f6d2a17967e4a7d4b6884a60c11c719d978d9e",28371210,"zip"),
 "staged":("1soXISPeLFjNKyiq24k5wGDoC15VWkDjd","82a3e579c1c1d5d2328e436b428fcaa47d9a6343b6049f959c1f2a998bd64387",3730,"json"),
 "permanent":("17nH0L7jaLQwpOeMUFy121yC6oX8fObqR","82a3e579c1c1d5d2328e436b428fcaa47d9a6343b6049f959c1f2a998bd64387",3730,"json"),
 "neon-v2-test-channel":("1_J1-U740nQRAZ-cZjiU2DSMFUy8n0XVj","1f78e19811b3703bc75658e409e40c4056cda573229799fd94b34423b57dc41d",825,"json")
}

# Previously published baselines and channel are pinned. Current private IDs never enter source.
pins["baseline5"]=pins.pop("full")
pins["previous-update"]=pins.pop("candidate")
pins["previous-feed"]=pins.pop("staged")
pins["permanent"]=("17nH0L7jaLQwpOeMUFy121yC6oX8fObqR","ecce3d33a9944d7be33e6dc4dac20eb89bbbd022e1a157d4d6d9e8513b974bd4",3010,"json")
pins["current-update"]=("188GwZU2NNwJ7HubU_L15AJTm33JHykQm","ee267cef2ea5e737add5daae5fabcef9127b200fcd749799e5ada724a7a7abea",24966157,"zip")
pins["baseline6"]=("1jR-jTCelUInvaJo9OUTS3duIxOvyGM68","aa25b6fc747239fd2d80e59cf3b6782c5746bd342a48ceeab7c8f4ae0a685811",28174596,"zip")
PUBLIC_ROLES=tuple(pins)
def link_access():
    # Only the owner-authorized canonical staged feed link is accepted. No OAuth,
    # no broad account permission, no full-package download, no secret in arguments.
    raw=os.environ.pop("PIANINO_STAGE3187","")
    require(bool(raw) and len(raw)<=4096,"STAGE_LINK_REQUIRED")
    value=json.loads(raw)
    require(isinstance(value,dict) and set(value)=={"feed_url","feed_sha256","feed_bytes"},"STAGE_LINK_INVALID")
    match=re.fullmatch(r"https://drive\.google\.com/uc\?export=download&id=([A-Za-z0-9_-]{10,256})",value["feed_url"])
    require(match is not None and match.group(1) not in [pins[r][0] for r in PUBLIC_ROLES],"STAGE_LINK_INVALID_OR_PUBLIC_CHANNEL")
    require(re.fullmatch(r"[a-f0-9]{64}",value["feed_sha256"]) is not None and
        type(value["feed_bytes"]) is int and 0<value["feed_bytes"]<=200000,"STAGE_RECEIPT_INVALID")
    pins["staged"]=(match.group(1),value["feed_sha256"],value["feed_bytes"],"json")
    return {"feed_url":value["feed_url"]}

def pin_signed_update(path):
    # Raw feed identity is already pinned; verify RSA before downloading this URL.
    require(digest(path)==pins["staged"][1] and path.stat().st_size==pins["staged"][2],"EXACT_STAGED_FEED")
    payload=json.loads(base64.b64decode(read(path)["Payload"],validate=True))
    match=re.fullmatch(r"https://drive\.google\.com/uc\?export=download&id=([A-Za-z0-9_-]{10,256})",payload["PackageUrl"])
    require(match is not None and match.group(1)!=pins["staged"][0] and match.group(1) not in [pins[r][0] for r in PUBLIC_ROLES],"STAGE_PACKAGE_URL_INVALID")
    require(payload.get("GoogleDriveFileId") in (None,"") and payload.get("GoogleDriveResourceKey") in (None,""),"UNEXPECTED_API_MEDIA_TRANSPORT")
    pins["candidate"]=(match.group(1),UPDATE_SHA,UPDATE_BYTES,"zip")

def verify_feed(path, version, package, config):
    envelope=read(path)
    require(set(envelope)=={"Algorithm","Payload","Signature","SchemaVersion"} and envelope["Algorithm"]=="RSA-SHA256" and envelope["SchemaVersion"]==1,"feed envelope")
    public=ET.fromstring(config["PublicKeyXml"])
    n=int.from_bytes(base64.b64decode(public.findtext("Modulus"),validate=True),"big")
    e=int.from_bytes(base64.b64decode(public.findtext("Exponent"),validate=True),"big")
    require(n.bit_length()==3072,"key size")
    raw=base64.b64decode(envelope["Payload"],validate=True)
    sig=base64.b64decode(envelope["Signature"],validate=True)
    k=(n.bit_length()+7)//8
    require(len(sig)==k and int.from_bytes(sig,"big")<n,"signature size")
    info=bytes.fromhex("3031300d060960864801650304020105000420")+hashlib.sha256(raw).digest()
    encoded=b"\x00\x01"+b"\xff"*(k-len(info)-3)+b"\x00"+info
    require(pow(int.from_bytes(sig,"big"),e,n).to_bytes(k,"big")==encoded,"signature")
    payload=json.loads(raw)
    require(payload["Version"]==version and payload["Product"]=="PianinoStudio" and payload["SchemaVersion"]==1 and payload["Sha256"]==pins[package][1] and payload["Length"]==pins[package][2] and payload["PackageUrl"]==url(pins[package][0]),"signed identity")
def entries(path):
    with zipfile.ZipFile(path) as z:
        require(z.testzip() is None,"zip crc")
        names=z.namelist()
        require(len(names)==len(set(n.casefold() for n in names)),"duplicate zip paths")
        for n in names:
            p=PurePosixPath(n)
            require(not p.is_absolute() and ".." not in p.parts and "\\" not in n and ":" not in n,"unsafe zip path")
        return {n:z.read(n) for n in names if not n.endswith("/")}
def update(path,version,app,helper):
    data=entries(path); m=json.loads(data.pop("update-manifest.json"))
    require(m["Version"]==version and m["Product"]=="PianinoStudio" and m["EntryPoint"]==APP and m["SchemaVersion"]==1,"manifest")
    expected={f["Path"].replace("\\","/"):f for f in m["Files"]}
    require(len(m["Files"])==len(expected)==24 and set(data)=={"App/"+n for n in expected},"manifest membership")
    for n,f in expected.items():
        b=data["App/"+n]
        require(len(b)==f["Length"] and sha(b)==f["Sha256"],"manifest hash")
    require(sha(data["App/"+APP])==app and sha(data["App/Pianino.Updater.exe"])==helper and sha(data["App/update-channel.json"])==CHANNEL_SHA,"runtime identity")
    return {n[4:]:b for n,b in data.items()}

def adapt_probe(original,version,app,helper,feed_sha):
    require(re.fullmatch(r"[a-f0-9]{64}",feed_sha) is not None,"PROBE_FEED_SHA_INVALID")
    source=original.replace("3.18.1",version).replace("3.18.2","3.18.7").replace(
        "cf7c24598e343221a03ef3621e57c436d914393953939360b2c443f2bd56489f",app).replace(
        "4a4309d45ebf4d569704975a59cc1de21879f86d145f721df266343e89223b8f",helper)
    def replace_one(a,b):
        nonlocal source
        require(source.count(a)==1,"RETAINED_PROBE_ANCHOR")
        source=source.replace(a,b)
    replace_one("var channel = AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Automatic);",
        'var channel = AutomaticUpdateSettings.ImportChannel(Path.Combine(Path.GetDirectoryName(feedPath), "neon-v2-test-channel.json"), AutomaticUpdateMode.Automatic);')
    replace_one('var remotelyReceived = UpdateClient.CheckSignedAsync(args[5], channel.PublicKeyXml, CancellationToken.None).GetAwaiter().GetResult();',
        'string stageUrl = Environment.GetEnvironmentVariable("PIANINO_STAGE_FEED_URL");\n'
        '            Environment.SetEnvironmentVariable("PIANINO_STAGE_FEED_URL", null);\n'
        '            Check("temporary_stage_link_not_in_child_environment", Environment.GetEnvironmentVariable("PIANINO_STAGE_FEED_URL") == null);\n'
        '            Check("temporary_stage_link_present", !String.IsNullOrEmpty(stageUrl) && stageUrl.StartsWith("https://drive.google.com/uc?export=download&id=", StringComparison.Ordinal));\n'
        '            Check("exact_staged_feed_and_package_identity", Hash(feedPath) == "'+feed_sha+'" && feed.Length == 25053095L && feed.Sha256 == "88b6aedda1ba4d76d0f896d1af69cd243d1dce1912e9831064bc34ae26344e4c" && String.IsNullOrEmpty(feed.GoogleDriveFileId));\n'
        '            var remotelyReceived = UpdateClient.CheckSignedAsync(stageUrl, channel.PublicKeyXml, CancellationToken.None).GetAwaiter().GetResult();\n'
        '            stageUrl = null;')
    replace_one('result["original_feed_transport_executed"] = true; result["staged_feed_url"] = args[5]; result["signed_package_url"] = feed.PackageUrl;',
        'var stable = UpdatePackageService.ReadJsonFile<SignedUpdateFeed>(Path.Combine(Path.GetDirectoryName(feedPath), "permanent.json"));\n'
        '            var permanent = UpdateClient.CheckSignedAsync(channel.FeedUrl, channel.PublicKeyXml, CancellationToken.None).GetAwaiter().GetResult();\n'
        '            Check("original_client_reads_permanent_neon_v2", permanent.SchemaVersion == stable.SchemaVersion && permanent.Algorithm == stable.Algorithm && permanent.Payload == stable.Payload && permanent.Signature == stable.Signature && UpdateTrust.Verify(stable, channel.PublicKeyXml).Version == "3.18.6.0");\n'
        '            result["original_permanent_feed_transport_executed"] = true;\n'
        '            result["original_feed_transport_executed"] = true;')
    # Deliberately retain the original direct UpdateClient.DownloadAsync call.
    require(source.count('string pending = UpdateClient.DownloadAsync(feed, store.DownloadDirectory, CancellationToken.None).GetAwaiter().GetResult();')==1,"ORIGINAL_DIRECT_DOWNLOADER_REQUIRED")
    replace_one('result["original_package_transport_executed"] = true;',
        'result["original_package_transport_executed"] = true;\n'
        '            result["production_direct_stage_transport_verified"] = true;')
    for anchor,name in [('Check("original_channel_retained", Hash(Path.Combine(target, "update-channel.json")) == ChannelSha);',"after_install"),
        ('RunNativeRollback(target, output, localWork, recognitionFixture, preservationFixture, sentinels, originalPlaylist, migrationFixture, result);',"after_rollback")]:
        replace_one(anchor,anchor+'\n            var retained_'+name+' = AutomaticUpdateSettings.Load(target, work);\n'
            '            Check("custom_neon_v2_retained_'+name+'", retained_'+name+'.FeedUrl == channel.FeedUrl && retained_'+name+'.PublicKeyXml == channel.PublicKeyXml && retained_'+name+'.Mode == channel.Mode && retained_'+name+'.ChannelOrigin == channel.ChannelOrigin);')
    anchor='Check("original_channel_retained", Hash(Path.Combine(target, "update-channel.json")) == ChannelSha);'
    replace_one(anchor,anchor+'\n            Check("installed_target_helper_exact", Hash(Path.Combine(target, "Pianino.Updater.exe")) == "'+NEW_HELPER+'" && AssemblyName.GetAssemblyName(Path.Combine(target, "Pianino.Updater.exe")).Version.ToString() == Version);')
    replace_one('result["error"] = error.ToString(); Console.Error.WriteLine(error);',
        'result["error_type"] = error.GetType().Name; Console.Error.WriteLine(error.GetType().Name);')
    # The new files are created only after the actual updated app has closed.
    # This proves the old rollback keeps new workspace files as opaque data;
    # format/contents are separately tested in the native 3.18.7 regressions.
    anchor='RunNativeRollback(target, output, localWork, recognitionFixture, preservationFixture, sentinels, originalPlaylist, migrationFixture, result);'
    replace_one(anchor,
        'var newWorkspace = Path.Combine(profile, "workspace");\n'
        '            Directory.CreateDirectory(newWorkspace);\n'
        '            var newPerformanceFiles = new Dictionary<string, string>();\n'
        '            foreach (string name in new[] { "neon-performance3187.json", "neon-performance-results3187.json" }) {\n'
        '                string path = Path.Combine(newWorkspace, name);\n'
        '                Check("new_workspace_file_absent_before_rollback_fixture_"+name, !File.Exists(path));\n'
        '                File.WriteAllText(path, "{\\"syntheticRollbackFixture\\":true}", Utf8);\n'
        '                newPerformanceFiles.Add(path, Hash(path)); sentinels.Add(path, Hash(path));\n'
        '            }\n'
        '            '+anchor+'\n'
        '            Check("new_performance_workspace_files_preserved_on_rollback", newPerformanceFiles.All(pair => File.Exists(pair.Key) && Hash(pair.Key) == pair.Value));\n'
        '            result["new_performance_workspace_files_preserved_on_rollback"] = true;')
    require(source.count('Check("')>=original.count('Check("')+8,"RETAINED_ASSERTIONS")
    return source

def safe_scenario(driver,runtime,paths,auth,version,scenario):
    report["phase"]="NATIVE_"+version.replace(".","_")+"_"+scenario.upper()
    dest=ROOT/("native-"+version+"-"+scenario)
    row={"baseline":version,"scenario":scenario,"passed":False};report["scenarios"].append(row)
    child_env=dict(os.environ)
    child_env.update(PIANINO_STAGE_FEED_URL=auth["feed_url"])
    with (ROOT/(version+"-"+scenario+"-private.log")).open("xb") as log:
        proc=subprocess.Popen([str(driver),str(runtime),str(paths["staged"]),str(paths["candidate"]),str(dest),
            NEW_APP,"PRIVATE_STAGE",scenario],cwd=runtime,env=child_env,stdout=log,stderr=subprocess.STDOUT,
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
        child_env.clear()
        try: code=proc.wait(timeout=720)
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill","/PID",str(proc.pid),"/T","/F"],stdout=log,stderr=subprocess.STDOUT,timeout=20);code=-1
    row["exit_code"]=code
    detail=read(dest/"native-upgrade3182.json")
    checks=detail["checks"]
    row.update(checks_count=len(checks),failed_checks=[c["name"] for c in checks if c["passed"] is not True and
        re.fullmatch(r"[a-z0-9_]+",c["name"])],failure_stage=detail.get("failure_stage") if
        re.fullmatch(r"[A-Z0-9_]+",str(detail.get("failure_stage"))) else "UNKNOWN")
    require(code==0 and detail["passed"] is True and detail["native_windows"] is True and detail["owned_processes_retired"] is True and
        detail["original_feed_transport_executed"] is True and detail["original_permanent_feed_transport_executed"] is True and
        detail["original_package_transport_executed"] is True and
        detail["production_direct_stage_transport_verified"] is True and detail["original_app_entrypoint_launched"] is True and
        detail["original_updater_helper_launched"] is True and detail["new_app_health_acknowledged"] is True and
        detail["user_data_preserved"] is True and detail["native_rollback_process"]=="PASS_ACTUAL_HELPER_AND_RESTORED_MAIN_WINDOW" and
        detail["signed_feed_sha256"]==pins["staged"][1] and detail["package_sha256"]==pins["candidate"][1] and
        all(c["passed"] is True for c in checks),"NATIVE_ACCEPTANCE_FAILED")
    require(detail.get("new_performance_workspace_files_preserved_on_rollback") is True,"NEW_PERFORMANCE_DATA_NOT_PRESERVED")
    row.update(passed=True,native_upgrade_rollback_and_user_data_verified=True,production_direct_stage_transport_verified=True,
               new_performance_workspace_files_preserved_on_rollback=True)

auth=None
try:
    require(require_args,"INVALID_ARGUMENTS")
    # Never accept a prior-version secret in this gate.
    require(not os.environ.pop("PIANINO_STAGE_FEED_URL",""),"STALE_STAGE_SECRET")
    if COMPILE_ONLY:
        require(not os.environ.pop("PIANINO_STAGE3187",""),"NO_STAGE_SECRET_ALLOWED_IN_PREFLIGHT")
    else:
        auth=link_access()
    report["phase"]="HOST_AND_RETAINED_INPUTS"
    require(sys.platform=="win32","WINDOWS_REQUIRED")
    helpers=Path.cwd()/"Release3182Upgrade";driver_helpers=Path.cwd()/"Release3186Upgrade"
    probe=helpers/"VerifyNativeUpgrade3182.cs"
    require(digest(probe)=="48cc7db169b9e712fd7c0d9dc5a14a8f72316234542470ba75dfc3f9002bcdad","RETAINED_PROBE_SHA")
    require(digest(helpers/"download_public3182.py")=="229b881a2122606ffa937f548dbbb674e20df0aeba75f2eb60aaeb2e71c181fe","RETAINED_DOWNLOADER_SHA")
    desktop=helpers/"WindowsEnvironment3182.ps1";data=desktop.read_bytes()
    require(hashlib.sha1(b"blob "+str(len(data)).encode("ascii")+b"\0"+data).hexdigest()=="94b4dd42a3086c36e7f4f14e1623c98a695d8fee","RETAINED_DESKTOP_SHA")
    report["phase"]="NATIVE_DESKTOP"
    with (ROOT/"desktop-private.log").open("xb") as log:
        proc=subprocess.run(["powershell.exe","-NoProfile","-File",str(desktop),"-OutputDirectory",str(ROOT/"Windows")],
            stdout=log,stderr=subprocess.STDOUT,timeout=180)
    require(proc.returncode==0,"NATIVE_DESKTOP_EXIT")
    env=read(ROOT/"Windows"/"environment.json")
    require(env["native_windows"] is True and env["interactive"] is True and env["mono"] is False and env["is_mono"] is False
        and env["framework_release"]>=528040 and env["status"]=="PASS_ENVIRONMENT_ONLY","NATIVE_DESKTOP_REQUIRED")
    require(all(digest(Path(n))==h for n,h in env["host_files"].items()),"HOST_IDENTITY")
    sys.path.insert(0,str(helpers))
    from download_public3182 import download
    paths={}
    # Owner must explicitly share exactly the signed feed and Update ZIP. Fail closed
    # if link permissions, exact raw bytes or the existing trusted signature differ.
    if not COMPILE_ONLY:
        report["phase"]="DIRECT_DOWNLOAD_STAGED"
        id,h,size,kind=pins["staged"]
        p=ROOT/"staged.json"
        download(auth["feed_url"],h,size,p,ROOT/"staged-receipt.json",kind,200000)
        paths["staged"]=p
        pin_signed_update(p)
    for role in PUBLIC_ROLES:
        id,h,size,kind=pins[role];report["phase"]="PUBLIC_DOWNLOAD_"+role.upper().replace("-","_")
        p=ROOT/(role+"."+kind)
        download(url(id),h,size,p,ROOT/(role+"-receipt.json"),kind,200000 if kind=="json" else 64*1024*1024)
        paths[role]=p
    report["phase"]="SIGNED_FEED_AND_PACKAGES"
    config=read(paths["neon-v2-test-channel"])
    require(config["FeedUrl"]==url(pins["permanent"][0]),"UNCHANGED_STABLE_URL")
    verify_feed(paths["old-feed"],"3.18.4.0","old-package",config)
    verify_feed(paths["previous-feed"],"3.18.5.0","previous-update",config)
    verify_feed(paths["permanent"],"3.18.6.0","current-update",config)
    old4=update(paths["old-package"],"3.18.4.0",OLD_APP,OLD_HELPER)
    old5=update(paths["previous-update"],"3.18.5.0",BASE5_APP,BASE5_HELPER)
    old6=update(paths["current-update"],"3.18.6.0",BASE6_APP,BASE6_HELPER)
    new={}
    report["published_predecessor_signatures_verified"]=True
    if not COMPILE_ONLY:
        verify_feed(paths["staged"],VERSION,"candidate",config)
        report["phase"]="DIRECT_DOWNLOAD_SIGNED_UPDATE"
        id,h,size,kind=pins["candidate"];p=ROOT/"candidate.zip"
        download(url(id),h,size,p,ROOT/"candidate-receipt.json",kind,64*1024*1024)
        paths["candidate"]=p
        require(digest(p)==h and p.stat().st_size==size,"EXACT_SIGNED_UPDATE")
        new=update(p,VERSION,NEW_APP,NEW_HELPER)
        require(set(new)==set(old6),"EXACT_PRODUCTION_ALLOWLIST")
        report["package_hashes_verified"]=True;report["rsa3072_and_all_feeds_verified"]=True
    report["full_archive_read_by_runner"]=False
    report["required_full_archive_sha256"]=FULL_SHA
    original=probe.read_text(encoding="utf-8-sig")
    compiler=Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    for version,role,oldapp,oldhelper,prior_update in [
        ("3.18.4","baseline",OLD_APP,OLD_HELPER,old4),("3.18.5","baseline5",BASE5_APP,BASE5_HELPER,old5),
        ("3.18.6","baseline6",BASE6_APP,BASE6_HELPER,old6)]:
        report["phase"]="BASELINE_"+version.replace(".","_")
        previous=entries(paths[role]);op="Pianino_Studio_"+version+"_Neon/App/"
        runtime={n[len(op):]:b for n,b in previous.items() if n.startswith(op)}
        require(all(runtime[n]==b for n,b in prior_update.items()),"BASELINE_FULL_UPDATE_MATCH")
        require(sha(runtime[APP])==oldapp and sha(runtime["Pianino.Updater.exe"])==oldhelper and
            sha(runtime["update-channel.json"])==CHANNEL_SHA,"BASELINE_RUNTIME_IDENTITY")
        require(runtime["portable.mode"]==b"" and len([n for n in runtime if n.startswith("playlist/")])==128,"BASELINE_PLAYLIST")
        require(all(n not in new for n in runtime if n.startswith("playlist/")),"NO_PLAYLIST_REPLACEMENT")
        runtime_dir=ROOT/("baseline-"+version);runtime_dir.mkdir()
        for n,b in runtime.items():
            dest=runtime_dir/n;dest.parent.mkdir(parents=True,exist_ok=True);dest.write_bytes(b)
        report["phase"]="COMPILE_"+version.replace(".","_")
        source=adapt_probe(original,version,oldapp,oldhelper,"0"*64 if COMPILE_ONLY else pins["staged"][1])
        source_path=ROOT/("VerifyNativeUpgrade_"+version+".cs");source_path.write_text(source,encoding="utf-8-sig")
        driver=runtime_dir/"Pianino.RegressionTests.exe"
        require(not driver.exists() and not (runtime_dir/(driver.name+".config")).exists(),"TEST_DRIVER_IDENTITY")
        shutil.copyfile(runtime_dir/(APP+".config"),runtime_dir/(driver.name+".config"))
        log=ROOT/("compile-"+version+"-private.log")
        with log.open("xb") as f:
            proc=subprocess.run([str(compiler),"/nologo","/langversion:5","/platform:anycpu","/target:exe",
                "/r:System.Core.dll","/r:System.Web.Extensions.dll","/r:System.Net.Http.dll","/r:System.Drawing.dll",
                "/r:System.Configuration.dll","/r:"+str(runtime_dir/APP),"/out:"+str(driver),str(source_path)],stdout=f,stderr=subprocess.STDOUT,timeout=60)
        if proc.returncode:
            report["compiler_codes"]=re.findall(r"\berror (CS\d{4})\b",log.read_text(encoding="utf-8",errors="replace"))[:50]
        require(proc.returncode==0 and driver.is_file(),"NATIVE_PROBE_COMPILE")
        inventory=lambda:{str(p.relative_to(runtime_dir)):digest(p) for p in runtime_dir.rglob("*") if p.is_file()}
        before=inventory()
        report["compiled_baselines"].append({"version":version,"compiled":True,"exact_published_runtime_verified":True})
        if not COMPILE_ONLY:
            for scenario in ("default","custom"):
                safe_scenario(driver,runtime_dir,paths,auth,version,scenario);require(inventory()==before,"ORIGINAL_RUNTIME_CHANGED")
    require(len(report["compiled_baselines"])==3,"THREE_COMPILED_BASELINES_REQUIRED")
    require(all(digest(paths[role])==pin[1] for role,pin in pins.items()),"EXACT_INPUT_CLOSURE")
    if COMPILE_ONLY:
        require(not report["scenarios"],"PREFLIGHT_MUST_NOT_INSTALL")
        report.update(passed=True,phase="PASS_COMPILE_ONLY_NOT_UPGRADE",native_windows=True,
            old_client_stable_3186_readback_verified=False,prepublication_native_gate_passed=False)
    else:
        require(len(report["scenarios"])==6 and all(s["passed"] for s in report["scenarios"]),"SIX_SCENARIOS_REQUIRED")
        report.update(passed=True,phase="PASS_DIRECT_LINK_PREPUBLICATION_NATIVE",native_windows=True,
            native_upgrade_verified=True,rollback_verified=True,old_client_stable_3186_readback_verified=True,
            retained_native_assertions_verified=True,prepublication_native_gate_passed=True,
            production_direct_stage_transport_verified=True,production_url_readback_verified=False,
            publication_ready=False,independent_full_archive_gate_required=True)
except urllib.error.HTTPError as error:
    report["failure_type"]="HTTPError";report["http_status"]=int(error.code)
except Exception as error:
    report["failure_type"]=type(error).__name__
finally:
    if auth is not None: auth.clear()
    # Only a fixed non-private summary is exported. No packages, source, logs, URLs or snapshots.
    try: shutil.rmtree(ROOT)
    except Exception: report.update(passed=False,phase="PRIVATE_CLEANUP_FAILED",publication_ready=False)
    (SAFE/"acceptance.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print("Pianino 3.18.7 direct-link native acceptance: "+report["phase"])
    if COMPILE_ONLY:
        print(json.dumps(report,ensure_ascii=False))
sys.exit(0 if report["passed"] else 1)
