"""Compile the new authorized transport against the exact two old binaries.
No credentials, no private download, no release side effects or upgrade claims."""
import ast, hashlib, json, os, re, shutil, subprocess, sys, zipfile
from pathlib import Path, PurePosixPath
root=Path(os.environ["RUNNER_TEMP"])/"pianino3186-transport-compile-private"
safe=Path(os.environ["RUNNER_TEMP"])/"pianino3186-transport-compile-safe"
root.mkdir();safe.mkdir()
report={"schema":"pianino3186-transport-compile-v1","passed":False,"phase":"INIT","baselines":[],
    "private_media_read_verified":False,"native_upgrade_verified":False,"publication_ready":False}
def sha(b): return hashlib.sha256(b).hexdigest()
def digest(p): return sha(p.read_bytes())
def require(value):
    if not value: raise ValueError("TRANSPORT_COMPILE_ASSERTION")
try:
    require(sys.platform=="win32")
    report["phase"]="PINNED_TRANSPORT_AND_BASELINES"
    helpers=Path.cwd()/"Release3182Upgrade"
    current=Path.cwd()/"Release3186Upgrade"
    probe=helpers/"VerifyNativeUpgrade3182.cs"
    require(digest(probe)=="48cc7db169b9e712fd7c0d9dc5a14a8f72316234542470ba75dfc3f9002bcdad")
    require(digest(helpers/"download_public3182.py")=="229b881a2122606ffa937f548dbbb674e20df0aeba75f2eb60aaeb2e71c181fe")
    source=(current/"run.py").read_text(encoding="utf-8-sig")
    tree=ast.parse(source)
    def assignment(name):
        return next(n for n in tree.body if isinstance(n,ast.Assign) and any(isinstance(t,ast.Name) and t.id==name for t in n.targets))
    pins=ast.literal_eval(assignment("pins").value)
    require(pins["baseline"][1:3]==("1263c6598da9ab0297422c6f70bf2db81475f4b11c467978051aff44254c6385",28362297))
    require(pins["full"][1:3]==("4c1911f7e661ed6da3758f6bb1f6d2a17967e4a7d4b6884a60c11c719d978d9e",28371210))
    # Execute only the audited pure source adaptation, not run.py's entrypoint.
    adapt=next(n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name=="adapt_probe")
    ns={"require":lambda b,m:require(b),"NEW_HELPER":ast.literal_eval(assignment("NEW_HELPER").value)}
    require(ns["NEW_HELPER"]=="4634235bed608f79c614bd198fab1abbd91fa1be41fcf29004870303f4cb355f")
    exec(compile(ast.Module(body=[adapt],type_ignores=[]),"retained-adapt-probe","exec"),ns)
    sys.path.insert(0,str(helpers))
    from download_public3182 import download
    compiler=Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    original=probe.read_text(encoding="utf-8-sig")
    app="Tower Unite Instrument Autoplayer.exe"
    authcs=current/"AuthorizedStage3186.cs"
    def compile_driver(files,dest,log,references):
        with log.open("xb") as f:
            p=subprocess.run([str(compiler),"/nologo","/langversion:5","/platform:anycpu","/target:exe",
                "/r:System.Core.dll","/r:System.Net.Http.dll"]+references+["/out:"+str(dest)]+[str(x) for x in files],
                stdout=f,stderr=subprocess.STDOUT,timeout=60)
        if p.returncode:
            report["compiler_codes"]=re.findall(r"\berror (CS\d{4})\b",log.read_text(encoding="utf-8",errors="replace"))[:50]
        require(p.returncode==0 and dest.is_file())
    for version,role,oldapp,oldhelper in [
        ("3.18.4","baseline","41439c7cce848509b4f7c18fdbcc1846ad5c17a6c312103c4673cfd3511082f1","b8232b0c2e7e69f9d0b1764e71c2cd19c7ff73340bbf19a74dd1153643b72501"),
        ("3.18.5","full","7e4d5c50e00a24b87ee0b0290320ca31c692fc1ac6363b1098e2f6022e8ac773","195b536afe5a2b2868d2665b387e72ce898a981861f89d2df410453ffc41e3e0")]:
        report["phase"]="COMPILE_AUTHORIZED_"+version.replace(".","_")
        row={"version":version,"compiled":False};report["baselines"].append(row)
        id,h,size,kind=pins[role];path=root/(version+".zip")
        download("https://drive.google.com/uc?export=download&id="+id,h,size,path,root/(version+"-receipt.json"),kind,64*1024*1024)
        require(digest(path)==h and path.stat().st_size==size)
        runtime=root/version;runtime.mkdir();prefix="Pianino_Studio_"+version+"_Neon/App/"
        with zipfile.ZipFile(path) as z:
            require(z.testzip() is None)
            names=z.namelist();require(len(names)==len(set(n.casefold() for n in names)))
            for n in names:
                p=PurePosixPath(n)
                require(not p.is_absolute() and ".." not in p.parts and "\\" not in n and ":" not in n)
                if not n.startswith(prefix) or n.endswith("/"):continue
                dest=runtime.joinpath(*PurePosixPath(n[len(prefix):]).parts)
                dest.parent.mkdir(parents=True,exist_ok=True);dest.write_bytes(z.read(n))
        require(digest(runtime/app)==oldapp and digest(runtime/"Pianino.Updater.exe")==oldhelper)
        require(digest(runtime/"update-channel.json")=="0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9")
        patched=ns["adapt_probe"](original,version,oldapp,oldhelper)
        source_path=root/("VerifyNativeUpgrade_"+version+".cs")
        source_path.write_text(patched,encoding="utf-8-sig")
        driver=runtime/"Pianino.RegressionTests.exe"
        require(not driver.exists())
        compile_driver([source_path,authcs],driver,root/(version+"-compile-private.log"),
            ["/r:System.Web.Extensions.dll","/r:System.Drawing.dll","/r:System.Configuration.dll","/r:"+str(runtime/app)])
        row.update(compiled=True,exact_baseline_verified=True,old_native_handler_overloads_compiled=True,probe_source_sha256=sha(patched.encode("utf-8-sig")))
    report["phase"]="FAIL_CLOSED_HANDLER_SMOKE"
    smoke=root/"HandlerSmoke.cs"
    smoke.write_text(r'''
using System;
using System.IO;
using System.Net.Http;
internal static class HandlerSmoke
{
    private static void Check(bool b) { if (!b) throw new InvalidOperationException("SMOKE_ASSERTION"); }
    private static void Set(string token, string feed, string update)
    {
        Environment.SetEnvironmentVariable("PIANINO_STAGE_TOKEN", token);
        Environment.SetEnvironmentVariable("PIANINO_STAGE_FEED", feed);
        Environment.SetEnvironmentVariable("PIANINO_STAGE_UPDATE", update);
    }
    private static bool Rejected(HttpMessageHandler handler, HttpMethod method, string uri)
    {
        using (var client = new HttpClient(handler, true))
        using (var req = new HttpRequestMessage(method, uri))
        {
            try { using (var resp = client.SendAsync(req).GetAwaiter().GetResult()) { return false; } }
            catch (InvalidDataException) { return true; }
        }
    }
    private static int Main()
    {
        Set(null, null, null);
        bool refused = false;
        try { AuthorizedStage3186.CaptureAndClear(); }
        catch (InvalidDataException) { refused = true; }
        Check(refused);
        Set("fake-no-access-token-for-negative-test", "exampleFeedId000000", "exampleUpdateId0000");
        var auth = AuthorizedStage3186.CaptureAndClear();
        Check(auth.EnvironmentCleared);
        Check(Rejected(auth.NewFeedHandler(), HttpMethod.Get, "https://example.invalid/"));
        Check(Rejected(auth.NewFeedHandler(), HttpMethod.Post, auth.FeedUrl));
        Check(Rejected(auth.NewPackageHandler(), HttpMethod.Get, auth.FeedUrl));
        Check(auth.FeedReads == 0 && auth.PackageReads == 0 && auth.LastHttpStatus == 0);
        auth.ForgetToken();
        Check(Rejected(auth.NewFeedHandler(), HttpMethod.Get, auth.FeedUrl));
        Console.WriteLine("PASS_NEGATIVE_HANDLER_CHECKS");
        return 0;
    }
}
''',encoding="utf-8-sig")
    exe=root/"HandlerSmoke.exe";log=root/"smoke-compile-private.log"
    compile_driver([smoke,authcs],exe,log,[])
    with (root/"smoke-private.log").open("xb") as f:
        p=subprocess.run([str(exe)],stdout=f,stderr=subprocess.STDOUT,timeout=30)
    require(p.returncode==0 and "PASS_NEGATIVE_HANDLER_CHECKS" in (root/"smoke-private.log").read_text(encoding="utf-8",errors="replace"))
    report.update(passed=True,phase="PASS_TRANSPORT_COMPILE_AND_NEGATIVE_TESTS",
        invalid_auth_rejected=True,credentials_removed_from_child_environment=True,non_allowlisted_requests_refused_before_network=True)
except Exception as error:
    report["failure_type"]=type(error).__name__
finally:
    try: shutil.rmtree(root)
    except Exception:report.update(passed=False,phase="PRIVATE_CLEANUP_FAILED")
    (safe/"transport-preflight.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print("New transport compile acceptance: "+report["phase"]+"; private native upgrade NOT executed")
sys.exit(0 if report["passed"] else 1)
