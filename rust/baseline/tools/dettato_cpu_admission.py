"""Fail-closed offline admission review for the Dettato CPU package.

A diagnostic receipt is not a publisher signature. Even a fully verified
research cohort cannot authorize dispatch or publish an update. This module
never runs a worker, installs a package or touches a user's queue.
"""
import argparse
import math
from pathlib import Path
import re

from dettato_cpu_preflight import inventory
from dettato_cross_platform import REAL_CASE, checked_host, compare_frontends, review_hosts, valid_sha
from dettato_eval import LOCK, digest, pinned_files, require
from dettato_corpus import write_json
from dettato_recording_summary import read
from dettato_specialized_queue import compare_receipts

COMMIT = re.compile(r"[0-9a-f]{40}")
MANIFEST = "dettato-cpu-package.manifest"
WORKERS = ("pianino-profile.exe", "pianino-profile-avx2.exe")


def flags(row, positive=(), negative=()):
    require(all(row.get(k) is True for k in positive)
            and all(row.get(k) is False for k in negative),
            "Inconsistent required evidence flags")


def exact_number(x):
    return type(x) in (float, int) and math.isfinite(x) and x > 0


def verify_weights(row):
    expected = [dict(model=name, revision=rev, file=file, bytes=size, sha256=sha)
                for name,rev,file,size,sha in pinned_files()]
    require(row["verified"] is True and row["model_lock_sha256"] == LOCK
            and row["files"] == expected, "Original model inventory differs")


def verify_queue(windows, base, special, combined, dual, isolation, weights):
    """Bind actual Windows queue execution to the A/B direct host builds."""
    verify_weights(weights)
    a,b = (base[k] for k in ("worker_sha256","host_sha256"))
    c,d = (special[k] for k in ("worker_sha256","host_sha256"))
    expected = compare_receipts(base,special,a,b,c,d)
    require(windows["builds"] == {"generic":b,"avx2-no-fma":d},
            "Queue and host A/B tested different executable identities")
    require(combined["schema"] == "pianino-dettato-specialized-queue-v1"
            and all(combined[k] == v for k,v in expected.items()),
            "Combined queue receipt differs from raw evidence")
    flags(combined, ("passed","portable_resume_of_specialized_refused",
        "portable_queue_unchanged","actual_specialized_worker_executed"),
        ("automatic_dispatch_changed","promoted","real_recordings_accepted","release_accepted"))
    require(base["checkpoint_hashes"]["dettato-checkpoints.manifest"] !=
            special["checkpoint_hashes"]["dettato-checkpoints.manifest"],
            "CPU checkpoint identity was not isolated")
    require(dual["schema"] == "pianino-dettato-cpu-plan-probe-v1"
            and dual["worker_sha256"] == a and dual["selected_target"] == "avx2-no-fma"
            and valid_sha(dual["package_fixture_sha256"]),"Wrong dual inventory receipt")
    flags(dual, ("passed","missing_resume_refused","stale_attempt_refused",
        "bad_manifest_pin_refused","tampered_worker_refused","queue_bytes_unchanged",
        "cpu_avx2","optimized_worker_inventory_tested","optimized_worker_tamper_refused"),
        ("portable_selected","optimized_worker_executed","optimized_worker_tested",
         "activation","production_dispatch_changed","release_accepted"))
    pin=dual["package_fixture_sha256"]
    routes=combined["route_receipts"]
    require(isinstance(routes,list) and len(routes)==2,"Missing actual CPU route checks")
    for r,mode,attempt,segments in zip(routes,("checkpoint","resume"),(1,2),("0","1")):
        require(r["mode"]==mode and type(r["attempt"]) is int and r["attempt"]==attempt
                and r["receipt"]==dict(status="verified-plan", **{
                    "package.sha256":pin,"worker.file":WORKERS[1],"worker.sha256":c,
                    "cpu.target":"avx2-no-fma","cpu.avx2":"true","segments.available":segments,
                    "trust":"caller-pinned-sha256","writes":"none","activation":"none"}),
                "Actual route does not bind the verified specialized worker")
    require(isolation["schema"] == "pianino-dettato-cpu-checkpoint-isolation-v1"
            and isolation["generic_worker_sha256"] == a and isolation["special_worker_sha256"] == c,
            "Cross-target isolation tested different workers")
    flags(isolation, ("portable_verified","specialized_inventory_verified",
                       "specialized_resume_refused","checkpoint_bytes_unchanged"),
                      ("production_dispatch_changed","promoted"))
    return dict(passed=True,worker_hashes={WORKERS[0]:a,WORKERS[1]:c},
                direct_host_hashes=windows["builds"],model_lock_sha256=LOCK,
                tested_manifest_sha256=pin,restored_segments_each=1,computed_segments_each=1)


def host_geometry(row, case):
    rate,frames=(16000,24000) if case=="pitched-smoke" else (44100,1238528)
    chunks=[(start,min(start+16*rate,frames)) for start in range(0,frames,16*rate)]
    status=row["status"]
    require(status["source_rate"]==rate and status["segments"]==len(chunks)
            and type(status["notes"]) is int and 0<status["notes"]<=200000,
            "Wrong fixed host source geometry")
    if row["historical_midi_exact"]:
        require(status["notes"]==(2 if case=="pitched-smoke" else 407),
                "Historical MIDI and note count contradict each other")
    diag=row["diagnostics"]
    stitch=diag["stitch_receipt"]
    require(stitch["stitch_info"]=="source-samples-v1" and stitch["frames"]==frames
            and stitch["rate"]==rate and stitch["segments"]==len(chunks)
            and stitch["notes"]==status["notes"],"Wrong fixed host stitch geometry")
    segments=diag["segment_receipts"]
    require(len(segments)==len(chunks),"Incomplete segment geometry")
    for i,(r,(start,end)) in enumerate(zip(segments,chunks),1):
        require(r["segment_info"]==i and r["core"]==[start,end]
                and r["context"]==[max(0,start-4*rate),min(frames,end+4*rate)],
                "Wrong fixed host context")
    require(row["trace_sha256"] is None or valid_sha(row["trace_sha256"]),
            "Malformed trace SHA")


def host_gate(report, platform):
    cases=checked_host(report)
    result=[]
    for name,row in sorted(cases.items()):
        generic,special=(row["builds"][k] for k in ("generic","avx2-no-fma"))
        for build in (generic,special):
            host_geometry(build,name)
        a,b=(r["process"] for r in (generic,special))
        for p in (a,b):
            require(type(p["exit_code"]) is int and p["exit_code"]==0
                    and p["timeout"] is False and exact_number(p["wall_seconds"])
                    and type(p["peak_rss_kib"]) is int and p["peak_rss_kib"]>0,
                    "Invalid measured process")
        speed=a["wall_seconds"]/b["wall_seconds"]
        rss=b["peak_rss_kib"]/a["peak_rss_kib"]
        expected_metric=("windows-peak-working-set" if platform=="windows"
                         else "linux-gnu-time-max-rss")
        complete=all(p.get("peak_memory_final_read") is True
                     and p.get("peak_memory_metric")==expected_metric for p in (a,b))
        c=row["comparison"]
        require(exact_number(c["wall_speedup"]) and exact_number(c["rss_ratio"])
                and math.isclose(c["wall_speedup"],speed,rel_tol=1e-12)
                and math.isclose(c["rss_ratio"],rss,rel_tol=1e-12)
                and c["peak_memory_complete"] is complete,
                "Performance receipt contradicts measured processes")
        traced=valid_sha(generic["trace_sha256"]) and c["checks"]["exact_trace"]
        if report["schema"]=="pianino-dettato-host-build-comparison-v2":
            traced=traced and all(b["trace_kind"]=="raw-single-context-v1" for b in (generic,special))
        require(c["full_pre_midi_trace_verified"] is bool(traced),"Contradictory trace flag")
        same=all(v for k,v in c["checks"].items() if k!="historical_midi_exact")
        if "same_machine_exact" in c:
            require(c["same_machine_exact"] is same,"Contradictory same-machine receipt")
        result.append(dict(case=name,same_machine_exact=same,
            historical_midi_exact=c["checks"]["historical_midi_exact"],
            wall_speedup=speed,rss_ratio=rss,peak_memory_complete=complete,
            performance_pass=complete and speed>=1.03 and rss<=1.01,
            required_trace_pass=bool(traced) if name=="pitched-smoke"
                or report["schema"]=="pianino-dettato-host-build-comparison-v2" else True))
    front=report.get("frontend_proofs")
    exact_front=False
    if front is not None:
        require(isinstance(front,dict),"Malformed frontend receipt")
        if REAL_CASE in front:
            r=front[REAL_CASE]
            require(set(r)=={"generic","avx2-no-fma"},"Incomplete frontend pair")
            require(all(x["source_sha256"]==cases[REAL_CASE]["source_sha256"]
                        and x["proof"]["source_rate"]==44100
                        and x["proof"]["source_frames"]==1238528
                        and x["proof"]["config"]=="pinned-lanenet-context"
                        for x in r.values()),"Frontend measured a different source or configuration")
            proof=compare_frontends(r["generic"],r["avx2-no-fma"])
            require(report["frontend_comparison"]=={REAL_CASE:proof}
                    and report["frontend_complete"] is True
                    and report["frontend_same_machine_exact"] is proof["exact"],
                    "Contradictory frontend comparison")
            exact_front=proof["exact"]
    historical=all(r["historical_midi_exact"] for r in result)
    same_machine=all(r["same_machine_exact"] for r in result)
    performance=all(r["performance_pass"] for r in result)
    expected_exact=historical and same_machine and (exact_front if front is not None else True)
    ordinary_trace=all(r["required_trace_pass"] for r in result)
    candidate=expected_exact and performance and (
        report["schema"]=="pianino-dettato-host-build-comparison-v1" or ordinary_trace)
    require(report["exact"] is expected_exact
            and report["candidate_for_independent_replication"] is candidate,
            "Contradictory aggregate host gate")
    return dict(cases=result,frontend_exact=exact_front,historical_pass=historical,
                same_machine_pass=same_machine,performance_pass=performance,
                required_trace_pass=all(r["required_trace_pass"] for r in result))


def package_gate(path, queue):
    """Compare actual bytes, not names, to the tested inventory.

    The caller's test artifact and manifest hash are not trust anchors.
    Never launch these files; publication requires an independent signer.
    """
    require(path.is_dir() and not path.is_symlink(),"Invalid package directory")
    manifest=path/MANIFEST
    require(manifest.is_file() and not manifest.is_symlink()
            and manifest.stat().st_size<=4096,"Invalid package manifest")
    before=manifest.read_bytes()
    files=[path/name for name in WORKERS]
    computed=inventory(*files)
    require(before==computed and digest(manifest)==queue["tested_manifest_sha256"]
            and all(digest(f)==queue["worker_hashes"][f.name] for f in files),
            "Package bytes differ from tested inventory")
    require(manifest.read_bytes()==before,"Manifest changed while reviewing")
    return dict(bytes_verified=True,manifest_sha256=digest(manifest),
                worker_hashes=queue["worker_hashes"],publisher_authenticated=False)


def review(linux_commit, windows_commit, linux, windows, linux_source, windows_source,
           base,special,combined,dual,isolation,weights,package=None):
    require(COMMIT.fullmatch(linux_commit) and COMMIT.fullmatch(windows_commit),"Invalid build commit")
    drift=review_hosts(linux,windows,linux_source,windows_source)
    q=verify_queue(windows,base,special,combined,dual,isolation,weights)
    l,w=host_gate(linux,"linux"),host_gate(windows,"windows")
    blockers=[]
    if linux_commit!=windows_commit:
        blockers.append("different_source_commits")
    for platform,gate in (("linux",l),("windows",w)):
        for key in ("historical_pass","same_machine_pass","performance_pass","frontend_exact","required_trace_pass"):
            if not gate[key]:
                blockers.append(platform+"_"+key+"_missing_or_failed")
    if not drift["cross_platform_midi_exact"]:
        blockers.append("cross_platform_midi_mismatch")
    verified=package_gate(package,q) if package is not None else None
    if verified is None:
        blockers.append("exact_package_bytes_not_supplied")
    return dict(schema="pianino-dettato-cpu-admission-v1",
        commits=dict(linux=linux_commit,windows=windows_commit),queue=q,linux=l,windows=w,
        cross_platform_midi_exact=drift["cross_platform_midi_exact"],
        package=verified,candidate_evidence_blockers=blockers,
        candidate_evidence_complete=not blockers,
        # These separate gates cannot be cleared by a diagnostic JSON file.
        release_blockers=["publisher_signature_not_verified","full_T18_not_accepted",
                          "explicit_release_authorization_required","runtime_launch_binding_not_verified"],
        publisher_authentication_verified=False,automatic_dispatch_allowed=False,
        production_dispatch_changed=False,promoted=False,release_accepted=False)


def read_bundle(root, paths):
    result={}
    hashes={}
    for key,relative in paths.items():
        path=root/relative
        require(path.is_file() and not path.is_symlink(),"Missing evidence: "+key)
        before=digest(path)
        value=read(path)
        require(digest(path)==before,"Evidence changed while reading: "+key)
        result[key]=value
        hashes[key]=before
    return result,hashes


def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ("linux","windows","output"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--linux-commit",required=True)
    p.add_argument("--windows-commit",required=True)
    p.add_argument("--package",type=Path)
    a=p.parse_args()
    lpath=a.linux/"research-report/commit.txt"
    wpath=a.windows/"dettato-queue-eval/evidence/commit.txt"
    for path,commit in ((lpath,a.linux_commit),(wpath,a.windows_commit)):
        require(path.is_file() and not path.is_symlink() and path.stat().st_size<=128
                and path.read_text(encoding="utf-8-sig").strip()==commit,
                "Artifact does not belong to pinned source commit")
    l,lh=read_bundle(a.linux,dict(host="research-report/avx2-comparison.json",
                               source="musicnet-eval/evidence/musicnet-mirror-proof.json"))
    w,wh=read_bundle(a.windows,dict(host="cpu-research/avx2-comparison.json",
        source="musicnet-eval/evidence/musicnet-mirror-proof.json",
        base="dettato-queue-eval/evidence/queue-acceptance.json",
        special="specialized-queue/evidence/queue-acceptance.json",
        combined="cpu-research/specialized-queue.json",dual="cpu-research/cpu-plan-dual.json",
        isolation="cpu-research/checkpoint-isolation.json",weights="dettato-queue-eval/evidence/weights.json"))
    report=review(a.linux_commit,a.windows_commit,l["host"],w["host"],l["source"],w["source"],
        w["base"],w["special"],w["combined"],w["dual"],w["isolation"],w["weights"],a.package)
    report["evidence_sha256"]=dict(linux=lh,windows=wh)
    write_json(a.output,report)
    print("M1_CPU_ADMISSION",report,flush=True)


if __name__=="__main__":
    main()
